use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use resonate_core::{MediaLocation, SourceId};
pub use resonate_fetch::Patience;
use resonate_fetch::{
    Seeking, Trusted, Unanswered, asking_agent, configured, downloading_agent, escaped, followed,
    is_a_document, retry_after_of, unreached,
};
use resonate_providers::{
    AlbumSongs, Artist, ArtistAlbums, Error, Found, Pacing, ProviderOp, Result, Song, Streamed,
    THE_SIGN_IN_LAPSED, THE_SUBSCRIPTION_LAPSED, is_a_page, not_offered,
};
pub use resonate_providers::{Id, Named, PlaysInPlace};
use serde::Deserialize;
use serde_json::Value;
use ureq::{Agent, Body, http};

use crate::listed::{Download, DownloadDoc, DownloadId, FileId, Shelf, Sought, readable};

mod listed;

const TORBOX: &str = "torbox";
const HOSTED_API: &str = "https://api.torbox.app";
const VERSION_ROUTE: &str = "/v1/api";
const DOWNLOADS_A_PAGE: usize = 250;
const PAGES_AT_MOST: usize = 20;
const FOUND_AT_MOST: usize = 50;
const A_LISTING_IS_KEPT_FOR: Duration = Duration::from_secs(30);
const ASKED_APART: Duration = Duration::from_millis(200);
const RETRIES_AT_MOST: u32 = 3;
const FIRST_RETRY_AFTER: Duration = Duration::from_secs(1);
const UNAUTHORIZED: u16 = 401;
const NOT_FOUND: u16 = 404;
const TOO_MANY_REQUESTS: u16 = 429;
const UNAVAILABLE: u16 = 503;
const LARGEST_ANSWER: u64 = 32 * 1024 * 1024;
const LARGEST_REFUSAL: u64 = 64 * 1024;
const KEY_REFUSALS: [&str; 2] = ["NO_AUTH", "BAD_TOKEN"];
const PLAN_REFUSALS: [&str; 2] = ["PLAN_RESTRICTED_FEATURE", "UPGRADE_REQUIRED"];
const ASKED_TOO_OFTEN: &str = "RATE_LIMIT_EXCEEDED";

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    data: Option<Value>,
}

impl Answer {
    fn is_one_of(&self, codes: &[&str]) -> bool {
        self.error
            .as_deref()
            .is_some_and(|error| codes.contains(&error))
    }
}

struct Listing {
    read: Instant,
    downloads: Arc<[Download]>,
}

fn downloading(patience: Patience) -> Agent {
    downloading_agent(
        configured(patience.answered_within, Trusted::BuiltInRoots),
        patience.broken_off_after,
    )
}

#[derive(Clone)]
pub struct Torbox {
    source: SourceId,
    api: String,
    key: String,
    asking: Agent,
    downloading: Agent,
    patience: Patience,
    pacing: Arc<Pacing>,
    listing: Arc<Mutex<Option<Listing>>>,
}

impl Torbox {
    pub fn with(key: &str) -> Self {
        Self::at(HOSTED_API, key)
    }

    pub fn at(api: &str, key: &str) -> Self {
        let patience = Patience::default();
        Self {
            source: SourceId::new(TORBOX).unwrap_or_else(|_| SourceId::local()),
            api: api.trim_end_matches('/').to_owned(),
            key: key.trim().to_owned(),
            asking: asking_agent(patience, Trusted::BuiltInRoots),
            downloading: downloading(patience),
            patience,
            pacing: Arc::new(Pacing::new(ASKED_APART)),
            listing: Arc::new(Mutex::new(None)),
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

    fn unreachable(&self, op: ProviderOp, error: impl Into<Unanswered>) -> Error {
        let error = error.into();
        let names_an_address = matches!(
            error,
            Unanswered::Failed(ureq::Error::BadUri(_) | ureq::Error::Http(_))
        );

        if names_an_address {
            tracing::debug!(?op, "an address TorBox named does not read as one");
        } else {
            tracing::debug!(%error, ?op, "TorBox could not be reached");
        }
        unreached(self.source.clone(), op, error)
    }

    fn unreadable(&self, op: ProviderOp) -> Error {
        Error::Unreadable {
            provider: self.source.clone(),
            op,
        }
    }

    fn refused(&self, op: ProviderOp, status: u16) -> Error {
        Error::Refused {
            provider: self.source.clone(),
            op,
            status,
        }
    }

    fn unwelcome(&self, op: ProviderOp, code: u16) -> Error {
        Error::Unwelcome {
            provider: self.source.clone(),
            op,
            code,
        }
    }

    fn read(&self, op: ProviderOp, response: http::Response<Body>) -> Result<Answer> {
        let bytes = response
            .into_body()
            .with_config()
            .limit(LARGEST_ANSWER)
            .read_to_vec()
            .map_err(|error| self.unreachable(op, error))?;

        serde_json::from_slice(&bytes).map_err(|error| {
            tracing::debug!(%error, "a TorBox answer was not the document expected");
            if is_a_page(&bytes) {
                Error::NotTheService {
                    provider: self.source.clone(),
                    op,
                }
            } else {
                self.unreadable(op)
            }
        })
    }

    fn asked(&self, op: ProviderOp, url: &str) -> Result<Option<Value>> {
        if !self.key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(self.unwelcome(op, THE_SIGN_IN_LAPSED));
        }

        let authorization = format!("Bearer {}", self.key);
        let mut retried = 0;
        loop {
            self.pacing.paced();

            let response = followed(url, |url| {
                self.asking
                    .get(url)
                    .header("Authorization", &authorization)
                    .call()
            })
            .map_err(|error| self.unreachable(op, error))?;

            let status = response.status().as_u16();

            if response.status().is_success() {
                let answer = self.read(op, response)?;

                if !answer.success {
                    return Err(self.unreadable(op));
                }

                return Ok(answer.data);
            }

            let wait = retry_after_of(&response)
                .unwrap_or(FIRST_RETRY_AFTER * (1 << retried))
                .min(self.patience.longest_retry_after);
            let answer = response
                .into_body()
                .with_config()
                .limit(LARGEST_REFUSAL)
                .read_to_vec()
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Answer>(&bytes).ok())
                .unwrap_or(Answer {
                    success: false,
                    error: None,
                    data: None,
                });

            if status == NOT_FOUND && answer.success {
                return Ok(None);
            }

            if status == UNAUTHORIZED || answer.is_one_of(&KEY_REFUSALS) {
                return Err(self.unwelcome(op, THE_SIGN_IN_LAPSED));
            }

            if answer.is_one_of(&PLAN_REFUSALS) {
                return Err(self.unwelcome(op, THE_SUBSCRIPTION_LAPSED));
            }

            let asks_to_be_asked_later = status == UNAVAILABLE
                || status == TOO_MANY_REQUESTS
                    && (answer.error.is_none() || answer.is_one_of(&[ASKED_TOO_OFTEN]));

            if retried < RETRIES_AT_MOST && asks_to_be_asked_later {
                tracing::debug!(status, ?wait, ?op, "TorBox asked to be asked later");
                self.pacing.cool_for(wait);
                retried += 1;
                continue;
            }

            tracing::debug!(status, ?op, code = answer.error, "TorBox refused");
            return Err(self.refused(op, status));
        }
    }

    fn listed_on(&self, shelf: Shelf, op: ProviderOp) -> Result<Vec<Download>> {
        let mut seen = BTreeSet::new();
        let mut downloads = Vec::new();

        for page in 0..PAGES_AT_MOST {
            let url = format!(
                "{}{VERSION_ROUTE}/{}/mylist?offset={}&limit={DOWNLOADS_A_PAGE}&files=true",
                self.api,
                shelf.route(),
                page * DOWNLOADS_A_PAGE,
            );
            let listed = match self.asked(op, &url)? {
                None => break,
                Some(Value::Array(listed)) => listed,
                Some(_) => return Err(self.unreadable(op)),
            };
            let is_the_last = listed.len() < DOWNLOADS_A_PAGE;

            downloads.extend(
                readable::<DownloadDoc>(listed)
                    .into_iter()
                    .filter(|download| seen.insert(download.id))
                    .filter_map(|download| download.read(shelf)),
            );

            if is_the_last {
                break;
            }
        }
        Ok(downloads)
    }

    fn downloads(&self, op: ProviderOp) -> Result<Arc<[Download]>> {
        if let Some(listing) = &*self.listing.lock()
            && listing.read.elapsed() < A_LISTING_IS_KEPT_FOR
        {
            return Ok(Arc::clone(&listing.downloads));
        }

        let mut downloads = Vec::new();
        let mut withheld_by_the_plan = None;
        let mut answered = false;

        for shelf in Shelf::ALL {
            match self.listed_on(shelf, op) {
                Ok(listed) => {
                    answered = true;
                    downloads.extend(listed);
                }

                Err(
                    error @ Error::Unwelcome {
                        code: THE_SUBSCRIPTION_LAPSED,
                        ..
                    },
                ) => withheld_by_the_plan = Some(error),

                Err(error) => return Err(error),
            }
        }

        if let Some(error) = withheld_by_the_plan
            && !answered
        {
            return Err(error);
        }

        let downloads: Arc<[Download]> = downloads.into();

        *self.listing.lock() = Some(Listing {
            read: Instant::now(),
            downloads: Arc::clone(&downloads),
        });
        Ok(downloads)
    }

    fn download(&self, id: &Id) -> Result<Download> {
        let op = ProviderOp::Browse;
        let DownloadId { shelf, number } =
            DownloadId::read(id).ok_or_else(|| self.unreadable(op))?;
        let url = format!(
            "{}{VERSION_ROUTE}/{}/myitem?id={number}&files=true",
            self.api,
            shelf.route(),
        );

        let item = self
            .asked(op, &url)?
            .ok_or_else(|| self.refused(op, NOT_FOUND))?;

        serde_json::from_value::<DownloadDoc>(item)
            .map_err(|error| {
                tracing::debug!(%error, "a TorBox download was not the document expected");
                self.unreadable(op)
            })?
            .read(shelf)
            .ok_or_else(|| self.refused(op, NOT_FOUND))
    }

    fn link_to(&self, file: FileId) -> Result<String> {
        let op = ProviderOp::Stream;
        let FileId { download, number } = file;
        let url = format!(
            "{}{VERSION_ROUTE}/{}/requestdl?token={}&{}={}&file_id={number}",
            self.api,
            download.shelf.route(),
            escaped(&self.key),
            download.shelf.names_its_download_by(),
            download.number,
        );

        let link = match self.asked(op, &url)? {
            Some(Value::String(link)) => link,
            Some(_) => return Err(self.unreadable(op)),
            None => return Err(self.refused(op, NOT_FOUND)),
        };

        if !self.may_be_fetched(&link) {
            return Err(Error::OffItsHosts {
                provider: self.source.clone(),
                op,
            });
        }
        Ok(link)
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

    fn opened(&self, id: &Id) -> Result<Streamed> {
        let op = ProviderOp::Stream;
        let file = FileId::read(id).ok_or_else(|| self.unreadable(op))?;
        let link = self.link_to(file)?;

        let response = followed(&link, |url| self.downloading.get(url).call())
            .map_err(|error| self.unreachable(op, error))?;

        if !response.status().is_success() {
            return Err(self.refused(op, response.status().as_u16()));
        }

        let media_type = response.body().mime_type().map(str::to_owned);

        if is_a_document(media_type.as_deref()) {
            return Err(self.unreadable(op));
        }

        let reader = Seeking::continuing(
            self.downloading.clone(),
            link,
            response,
            self.patience.resumed_after,
        );
        let length = reader.length();
        Ok(Streamed::seeking(reader, length, media_type))
    }
}

impl PlaysInPlace for Torbox {
    fn scheme(&self) -> &SourceId {
        &self.source
    }

    fn title(&self) -> &'static str {
        "TorBox"
    }

    fn artists(&self) -> Result<Vec<Artist>> {
        Ok(Vec::new())
    }

    fn artist(&self, _id: &Id) -> Result<ArtistAlbums> {
        Err(not_offered(&self.source, ProviderOp::Browse))
    }

    fn album(&self, id: &Id) -> Result<AlbumSongs> {
        let Download { album, songs } = self.download(id)?;
        Ok(AlbumSongs { album, songs })
    }

    fn delivers_songs(&self) -> bool {
        false
    }

    fn first_page(&self) -> Result<Found> {
        Ok(Found {
            albums: self
                .downloads(ProviderOp::Browse)?
                .iter()
                .map(|download| download.album.clone())
                .collect(),
            ..Found::default()
        })
    }

    fn search(&self, words: &str) -> Result<Found> {
        let Some(sought) = Sought::read(words) else {
            return Ok(Found::default());
        };
        let downloads = self.downloads(ProviderOp::Search)?;

        let albums = downloads
            .iter()
            .map(|download| &download.album)
            .filter(|album| sought.names(&[&album.name]))
            .take(FOUND_AT_MOST)
            .cloned()
            .collect();
        let songs: Vec<Song> = downloads
            .iter()
            .flat_map(|download| {
                download
                    .songs
                    .iter()
                    .filter(|song| sought.names(&[&song.title, &download.album.name]))
            })
            .take(FOUND_AT_MOST)
            .cloned()
            .collect();
        Ok(Found {
            albums,
            songs,
            ..Found::default()
        })
    }

    fn streamed(&self, song: &Id) -> Result<Streamed> {
        self.opened(song)
    }

    fn cover(&self, _cover: &Id, _side: u32) -> Result<Vec<u8>> {
        Err(not_offered(&self.source, ProviderOp::Cover))
    }

    fn cover_of(&self, _named: &Named) -> Result<Id> {
        Err(not_offered(&self.source, ProviderOp::Cover))
    }

    fn named_by(&self, location: &MediaLocation) -> Option<Named> {
        Named::read(location, &self.source)
            .filter(|named| matches!(named, Named::Song(_) | Named::Album(_)))
    }
}
