use std::{collections::BTreeSet, fmt, time::Duration};

pub use resonate_fetch::{Patience, Ranged};
use resonate_fetch::{
    Trusted, Unanswered, as_io, asking_agent, asking_to_resume, configured, downloading_agent,
    escaped, followed, retry_after_of,
};
use resonate_providers::Pacing;
pub use resonate_providers::{Held, Validators};
use serde::Deserialize;
use serde_json::{Map, Value};
use ureq::{
    Agent, Body,
    http::{
        self, Response,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};

use crate::download::{DownloadDoc, readable};
pub use crate::{
    adding::{Added, Adding, Source, Taking},
    download::{Download, DownloadId, File, FileId, Kind, State},
    error::{Error, Limit, Op, Result},
};

mod adding;
mod download;
mod error;

const HOSTED_API: &str = "https://api.torbox.app";
const VERSION_ROUTE: &str = "/v1/api";
const JSON: &str = "application/json";
const DOWNLOADS_A_PAGE: usize = 250;
const PAGES_AT_MOST: usize = 20;
const ASKED_APART: Duration = Duration::from_millis(200);
const RETRIES_AT_MOST: u32 = 3;
const FIRST_RETRY_AFTER: Duration = Duration::from_secs(1);
const UNAUTHORIZED: u16 = 401;
const NOT_FOUND: u16 = 404;
const TOO_MANY_REQUESTS: u16 = 429;
const UNAVAILABLE: u16 = 503;
const LARGEST_ANSWER: u64 = 32 * 1024 * 1024;
const LARGEST_REFUSAL: u64 = 64 * 1024;
const ASKED_TOO_OFTEN: &str = "RATE_LIMIT_EXCEEDED";

#[derive(Default, Deserialize)]
struct Answer {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    data: Option<Value>,
}

enum Request<'a> {
    Get,
    Post { media_type: &'a str, body: &'a [u8] },
}

#[derive(Clone, PartialEq, Eq)]
pub struct Link(String);

impl Link {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Link {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Link(<withheld>)")
    }
}

fn downloading(patience: Patience) -> Agent {
    downloading_agent(
        configured(patience.answered_within, Trusted::BuiltInRoots),
        patience.broken_off_after,
    )
}

fn unanswered(op: Op, error: impl Into<Unanswered>) -> Error {
    match error.into() {
        Unanswered::Redirected(redirect) => Error::Redirected { op, redirect },
        failed @ Unanswered::Failed(_) => Error::Unreached {
            op,
            source: as_io(failed),
        },
    }
}

fn refused(op: Op, status: u16, code: Option<&str>) -> Error {
    tracing::debug!(status, ?op, code, "TorBox refused");

    match code {
        Some("NO_AUTH" | "BAD_TOKEN") => Error::KeyRefused { op },
        _ if status == UNAUTHORIZED => Error::KeyRefused { op },
        Some("PLAN_RESTRICTED_FEATURE" | "UPGRADE_REQUIRED") => Error::PlanRefused { op },
        Some("DOWNLOAD_NOT_CACHED") => Error::NotCached,
        Some("ITEM_NOT_ALLOWED") => Error::NotAllowed,
        Some("DOWNLOAD_TOO_LARGE" | "TOO_MUCH_DATA") => Error::TooLarge,

        Some("BOZO_TORRENT" | "BOZO_NZB" | "UNSUPPORTED_SITE" | "URL_NOT_ALLOWED") => {
            Error::SourceUnread
        }

        Some("MISSING_REQUIRED_OPTION" | "INVALID_OPTION") if op == Op::Add => Error::SourceUnread,
        Some("ACTIVE_LIMIT") => Error::LimitReached {
            limit: Limit::ActiveDownloads,
        },
        Some("MONTHLY_LIMIT") => Error::LimitReached {
            limit: Limit::Monthly,
        },
        Some("COOLDOWN_LIMIT") => Error::LimitReached {
            limit: Limit::CoolingDown,
        },
        Some("DAILY_BANDWIDTH_LIMIT_EXCEEDED") => Error::LimitReached {
            limit: Limit::Bandwidth,
        },
        Some("DOWNLOAD_LIMIT_REACHED") => Error::LimitReached {
            limit: Limit::HostOfTheLink,
        },
        _ => Error::Refused { op, status },
    }
}

fn read(op: Op, response: Response<Body>) -> Result<Option<Value>> {
    let bytes = response
        .into_body()
        .with_config()
        .limit(LARGEST_ANSWER)
        .read_to_vec()
        .map_err(|error| unanswered(op, error))?;

    match serde_json::from_slice::<Answer>(&bytes) {
        Ok(answer) if answer.success => Ok(answer.data),
        Ok(_) => Err(Error::Unreadable { op }),

        Err(error) => {
            tracing::debug!(%error, ?op, "a TorBox answer was not the document expected");
            Err(Error::Unreadable { op })
        }
    }
}

fn refusal_of(response: Response<Body>) -> Answer {
    response
        .into_body()
        .with_config()
        .limit(LARGEST_REFUSAL)
        .read_to_vec()
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub struct Torbox {
    api: String,
    key: String,
    asking: Agent,
    downloading: Agent,
    patience: Patience,
    pacing: Pacing,
}

impl fmt::Debug for Torbox {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Torbox")
            .field("api", &self.api)
            .field("key", &"<withheld>")
            .finish_non_exhaustive()
    }
}

impl Torbox {
    pub fn with(key: &str) -> Self {
        Self::at(HOSTED_API, key)
    }

    pub fn at(api: &str, key: &str) -> Self {
        let patience = Patience::default();
        Self {
            api: api.trim_end_matches('/').to_owned(),
            key: key.trim().to_owned(),
            asking: asking_agent(patience, Trusted::BuiltInRoots),
            downloading: downloading(patience),
            patience,
            pacing: Pacing::new(ASKED_APART),
        }
    }

    #[must_use]
    pub fn waiting(self, patience: Patience) -> Self {
        Self {
            asking: asking_agent(patience, Trusted::BuiltInRoots),
            downloading: downloading(patience),
            patience,
            ..self
        }
    }

    fn sent(
        &self,
        op: Op,
        url: &str,
        authorization: &str,
        request: &Request<'_>,
    ) -> Result<Response<Body>> {
        match request {
            Request::Get => followed(url, |url| {
                self.asking
                    .get(url)
                    .header(AUTHORIZATION, authorization)
                    .call()
            })
            .map_err(|error| unanswered(op, error)),

            Request::Post { media_type, body } => self
                .asking
                .post(url)
                .header(AUTHORIZATION, authorization)
                .header(CONTENT_TYPE, *media_type)
                .send(*body)
                .map_err(|error| unanswered(op, error)),
        }
    }

    fn asked(&self, op: Op, route: &str, request: &Request<'_>) -> Result<Option<Value>> {
        if self.key.is_empty() || !self.key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(Error::KeyRefused { op });
        }

        let url = format!("{}{VERSION_ROUTE}/{route}", self.api);
        let authorization = format!("Bearer {}", self.key);
        let mut retried = 0;
        loop {
            self.pacing.paced();

            let response = self.sent(op, &url, &authorization, request)?;
            let status = response.status().as_u16();

            if response.status().is_success() {
                return read(op, response);
            }

            let wait = retry_after_of(&response)
                .unwrap_or(FIRST_RETRY_AFTER * (1 << retried))
                .min(self.patience.longest_retry_after);
            let Answer { success, error, .. } = refusal_of(response);

            if status == NOT_FOUND && success {
                return Ok(None);
            }

            let turned_away_untried = status == TOO_MANY_REQUESTS
                && error.as_deref().is_none_or(|code| code == ASKED_TOO_OFTEN);
            let may_be_asked_twice = status == UNAVAILABLE && matches!(request, Request::Get);

            if retried < RETRIES_AT_MOST && (turned_away_untried || may_be_asked_twice) {
                tracing::debug!(status, ?wait, ?op, "TorBox asked to be asked later");
                self.pacing.cool_for(wait);
                retried += 1;
                continue;
            }

            return Err(refused(op, status, error.as_deref()));
        }
    }

    pub fn add(&self, adding: &Adding) -> Result<Added> {
        let op = Op::Add;
        let kind = adding.kind();
        let form = adding.form();

        let answered = self
            .asked(
                op,
                &format!("{}/{}", kind.route(), kind.adding_route()),
                &Request::Post {
                    media_type: &form.media_type,
                    body: &form.body,
                },
            )?
            .ok_or(Error::Unreadable { op })?;

        if let Some(number) = answered.get(kind.id_when_added()).and_then(Value::as_u64) {
            return Ok(Added::Held(DownloadId { kind, number }));
        }

        let is_queued = answered.get("queued_id").is_some_and(Value::is_u64);

        answered
            .get("hash")
            .and_then(Value::as_str)
            .filter(|hash| is_queued && !hash.is_empty())
            .map(|hash| Added::Queued {
                hash: hash.to_owned(),
            })
            .ok_or(Error::Unreadable { op })
    }

    pub fn downloads(&self, kind: Kind) -> Result<Vec<Download>> {
        let op = Op::List;
        let mut seen = BTreeSet::new();
        let mut downloads = Vec::new();

        for page in 0..PAGES_AT_MOST {
            let route = format!(
                "{}/mylist?bypass_cache=true&offset={}&limit={DOWNLOADS_A_PAGE}&files=true",
                kind.route(),
                page * DOWNLOADS_A_PAGE,
            );
            let listed = match self.asked(op, &route, &Request::Get)? {
                None => break,
                Some(Value::Array(listed)) => listed,
                Some(_) => return Err(Error::Unreadable { op }),
            };
            let is_the_last = listed.len() < DOWNLOADS_A_PAGE;

            downloads.extend(
                readable::<DownloadDoc>(listed)
                    .into_iter()
                    .filter(|download| seen.insert(download.id))
                    .map(|download| download.read(kind)),
            );

            if is_the_last {
                break;
            }
        }
        Ok(downloads)
    }

    pub fn download(&self, id: DownloadId) -> Result<Download> {
        let op = Op::Look;
        let route = format!(
            "{}/myitem?bypass_cache=true&id={}&files=true",
            id.kind.route(),
            id.number,
        );

        let item = self
            .asked(op, &route, &Request::Get)?
            .ok_or(Error::NoSuchDownload { download: id })?;

        serde_json::from_value::<DownloadDoc>(item)
            .map(|download| download.read(id.kind))
            .map_err(|error| {
                tracing::debug!(%error, "a TorBox download was not the document expected");
                Error::Unreadable { op }
            })
    }

    pub fn delete(&self, id: DownloadId) -> Result<()> {
        let request = Value::Object(Map::from_iter([
            ("operation".to_owned(), Value::from("delete")),
            (
                id.kind.id_when_controlled().to_owned(),
                Value::from(id.number),
            ),
        ]));

        self.asked(
            Op::Delete,
            &format!("{}/{}", id.kind.route(), id.kind.controlling_route()),
            &Request::Post {
                media_type: JSON,
                body: request.to_string().as_bytes(),
            },
        )
        .map(drop)
    }

    pub fn link_to(&self, file: FileId) -> Result<Link> {
        let op = Op::Link;
        let FileId { download, number } = file;
        let route = format!(
            "{}/requestdl?token={}&{}={}&file_id={number}",
            download.kind.route(),
            escaped(&self.key),
            download.kind.id_when_linked(),
            download.number,
        );

        match self.asked(op, &route, &Request::Get)? {
            Some(Value::String(link)) if self.may_be_fetched(&link) => Ok(Link(link)),
            Some(Value::String(_)) => Err(Error::LinkRefused),
            Some(_) => Err(Error::Unreadable { op }),
            None => Err(Error::NoSuchFile { file }),
        }
    }

    fn may_be_fetched(&self, link: &str) -> bool {
        let Ok(uri) = link.parse::<http::Uri>() else {
            return false;
        };
        let names_no_user = uri
            .authority()
            .is_some_and(|authority| !authority.as_str().contains('@'));
        let is_as_safe_as_the_api = match uri.scheme_str() {
            Some("https") => true,
            Some("http") => self.api.starts_with("http://"),
            _ => false,
        };
        names_no_user && is_as_safe_as_the_api
    }

    pub fn fetch(&self, file: FileId, held: Option<&Held>) -> Result<Ranged> {
        let Link(link) = self.link_to(file)?;

        if let Some(held) = held.filter(|held| held.can_be_checked()) {
            let response = self.fetched(&link, Some(held))?;
            let continuing = Ranged::continuing_held(
                self.downloading.clone(),
                link.clone(),
                response,
                held,
                self.patience.resumed_after,
            );

            if let Some(continuing) = continuing {
                return Ok(continuing);
            }
        }

        let response = self.fetched(&link, None)?;

        if !response.status().is_success() {
            return Err(Error::Refused {
                op: Op::Fetch,
                status: response.status().as_u16(),
            });
        }
        Ok(Ranged::continuing(
            self.downloading.clone(),
            link,
            response,
            self.patience.resumed_after,
        ))
    }

    fn fetched(&self, link: &str, held: Option<&Held>) -> Result<Response<Body>> {
        followed(link, |url| {
            asking_to_resume(self.downloading.get(url), held).call()
        })
        .map_err(|error| unanswered(Op::Fetch, error))
    }
}
