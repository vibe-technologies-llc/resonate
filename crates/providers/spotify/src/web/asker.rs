use std::{
    sync::{Arc, LazyLock},
    thread,
    time::Duration,
};

use resonate_core::{Gate, SourceId};
use resonate_fetch::{Patience, Trusted, asking_agent, escaped, retry_after_of, unreached};
use resonate_providers::{Bearer, Bearing, Error, Pacing, ProviderOp, Result, Unbearing};
use serde::de::DeserializeOwned;
use serde_json::Value;
use ureq::{
    Agent, Body,
    http::{
        self, Request, Response,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};

use crate::web::read::is_a_cover_name;

const SPOTIFY: &str = "spotify";
const API: &str = "https://api.spotify.com/v1/";
const IMAGES: &str = "https://i.scdn.co/image/";
const ASKED_APART: Duration = Duration::from_millis(100);
const WAITED_AT_MOST: Duration = Duration::from_secs(30);
const RETRIES_AT_MOST: u32 = 3;
const FIRST_RETRY_AFTER: Duration = Duration::from_secs(1);
const LARGEST_ANSWER: u64 = 8 * 1024 * 1024;
const BEARER: &str = "Bearer";
const JSON: &str = "application/json";
const UNAUTHORIZED: u16 = 401;
const NOT_FOUND: u16 = 404;
const NO_CONTENT: u16 = 204;
const TOO_MANY_REQUESTS: u16 = 429;
const UNAVAILABLE: u16 = 503;

static PACING: LazyLock<Pacing> = LazyLock::new(|| Pacing::new(ASKED_APART));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub api: String,
    pub images: String,
}

impl Endpoints {
    #[must_use]
    pub fn spotify() -> Self {
        Self {
            api: API.to_owned(),
            images: IMAGES.to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Post,
    Put,
    Delete,
}

impl Method {
    fn verb(self) -> http::Method {
        match self {
            Self::Post => http::Method::POST,
            Self::Put => http::Method::PUT,
            Self::Delete => http::Method::DELETE,
        }
    }
}

enum Asked {
    Answered(Response<Body>),
    TokenRefused,
}

pub struct WebAsker {
    source: SourceId,
    bearer: Arc<dyn Bearer>,
    agent: Agent,
    endpoints: Endpoints,
    reads: Gate,
}

impl WebAsker {
    #[must_use]
    pub fn new(bearer: Arc<dyn Bearer>, endpoints: Endpoints) -> Self {
        Self {
            source: SourceId::new(SPOTIFY).expect("a source name that is usable"),
            bearer,
            agent: asking_agent(Patience::default(), Trusted::BuiltInRoots),
            endpoints,
            reads: Gate::open(),
        }
    }

    #[must_use]
    pub fn gated(self, reads: Gate) -> Self {
        Self { reads, ..self }
    }

    fn held_by_the_meter(&self, op: ProviderOp) -> Result<()> {
        if self.reads.is_shut() {
            return Err(Error::Metered {
                provider: self.source.clone(),
                op,
            });
        }
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(
        &self,
        op: ProviderOp,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T> {
        self.held_by_the_meter(op)?;

        let bytes = self.asked(op, None, path, query, None)?;
        serde_json::from_slice(&bytes).map_err(|error| {
            tracing::debug!(%error, ?op, "Spotify's answer was not the document expected");
            self.unreadable(op)
        })
    }

    pub fn send(
        &self,
        op: ProviderOp,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
        scope: &'static str,
    ) -> Result<Option<Value>> {
        self.requiring(scope, op)?;

        let body = body.map(|body| body.to_string().into_bytes());
        let bytes = self.asked(op, Some(method), path, query, body.as_deref())?;

        if bytes.is_empty() {
            return Ok(None);
        }
        serde_json::from_slice(&bytes).map(Some).map_err(|error| {
            tracing::debug!(%error, ?op, "Spotify's answer was not the document expected");
            self.unreadable(op)
        })
    }

    pub fn picture(&self, cover: &str) -> Result<Vec<u8>> {
        let op = ProviderOp::Cover;

        if !is_a_cover_name(cover) {
            return Err(Error::Unreadable {
                provider: self.source.clone(),
                op,
            });
        }

        self.held_by_the_meter(op)?;

        let url = format!("{}{cover}", self.endpoints.images);

        PACING.paced();

        let response = self
            .agent
            .get(&url)
            .call()
            .map_err(|error| unreached(self.source.clone(), op, error))?;
        let status = response.status().as_u16();

        if !(200..=299).contains(&status) {
            return Err(Error::Refused {
                provider: self.source.clone(),
                op,
                status,
            });
        }
        response
            .into_body()
            .with_config()
            .limit(LARGEST_ANSWER)
            .read_to_vec()
            .map_err(|error| unreached(self.source.clone(), op, error))
    }

    pub fn requiring(&self, scope: &'static str, op: ProviderOp) -> Result<()> {
        if self.bearing(op)?.granted.allows(scope) {
            return Ok(());
        }
        Err(Error::NotGranted {
            provider: self.source.clone(),
            op,
            scope,
        })
    }

    fn bearing(&self, op: ProviderOp) -> Result<Bearing> {
        self.bearer.bearing().map_err(|unbearing| match unbearing {
            Unbearing::SignedOut | Unbearing::Lapsed => Error::AuthorizationLapsed {
                provider: self.source.clone(),
            },
            Unbearing::Unreached => Error::Busy {
                provider: self.source.clone(),
                op,
            },
        })
    }

    fn unreadable(&self, op: ProviderOp) -> Error {
        Error::Unreadable {
            provider: self.source.clone(),
            op,
        }
    }

    fn url(&self, path: &str, query: &[(&str, &str)]) -> String {
        let mut url = format!("{}{}", self.endpoints.api, path.trim_start_matches('/'));

        for (at, (name, value)) in query.iter().enumerate() {
            url.push(if at == 0 { '?' } else { '&' });
            url.push_str(&escaped(name));
            url.push('=');
            url.push_str(&escaped(value));
        }
        url
    }

    fn asked(
        &self,
        op: ProviderOp,
        method: Option<Method>,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<Vec<u8>> {
        let url = self.url(path, query);

        let response = match self.asked_once(op, method, &url, body)? {
            Asked::Answered(response) => response,
            Asked::TokenRefused => match self.asked_once(op, method, &url, body)? {
                Asked::Answered(response) => response,

                Asked::TokenRefused => {
                    return Err(Error::AuthorizationLapsed {
                        provider: self.source.clone(),
                    });
                }
            },
        };

        let status = response.status().as_u16();

        match status {
            NOT_FOUND => Err(Error::NotOffered {
                provider: self.source.clone(),
                op,
            }),
            NO_CONTENT => Ok(Vec::new()),
            200..=299 => response
                .into_body()
                .with_config()
                .limit(LARGEST_ANSWER)
                .read_to_vec()
                .map_err(|error| unreached(self.source.clone(), op, error)),
            TOO_MANY_REQUESTS | UNAVAILABLE => Err(Error::TurnedAway {
                provider: self.source.clone(),
                op,
                code: status,
            }),
            _ => Err(Error::Refused {
                provider: self.source.clone(),
                op,
                status,
            }),
        }
    }

    fn asked_once(
        &self,
        op: ProviderOp,
        method: Option<Method>,
        url: &str,
        body: Option<&[u8]>,
    ) -> Result<Asked> {
        let bearing = self.bearing(op)?;
        let mut retried = 0;

        loop {
            PACING.paced();

            let response = self
                .agent
                .run(self.request(method, url, &bearing.token, body))
                .map_err(|error| unreached(self.source.clone(), op, error))?;
            let status = response.status().as_u16();

            if status == UNAUTHORIZED {
                self.bearer.refused(&bearing.token);
                return Ok(Asked::TokenRefused);
            }

            if !matches!(status, TOO_MANY_REQUESTS | UNAVAILABLE) {
                return Ok(Asked::Answered(response));
            }

            let wait = retry_after_of(&response).unwrap_or(FIRST_RETRY_AFTER * (1 << retried));

            if retried == RETRIES_AT_MOST || wait > WAITED_AT_MOST {
                return Ok(Asked::Answered(response));
            }

            tracing::debug!(status, ?wait, ?op, "Spotify asked to be asked later");
            PACING.cool_for(wait);
            retried += 1;
            thread::yield_now();
        }
    }

    fn request(
        &self,
        method: Option<Method>,
        url: &str,
        token: &str,
        body: Option<&[u8]>,
    ) -> Request<Vec<u8>> {
        let request = Request::builder()
            .method(method.map_or(http::Method::GET, Method::verb))
            .uri(url)
            .header(AUTHORIZATION, format!("{BEARER} {token}"));

        let request = match body {
            Some(_) => request.header(CONTENT_TYPE, JSON),
            None => request,
        };
        request
            .body(body.map(<[u8]>::to_vec).unwrap_or_default())
            .expect("a request built from a url that parses")
    }
}
