use std::{sync::Arc, time::Duration};

use resonate_core::SourceId;
use resonate_fetch::{
    Patience, Trusted, Unanswered, asking_agent, configured, downloading_agent, followed,
    is_a_document, retry_after_of, unreached,
};
use resonate_providers::{Error, Id, Pacing, ProviderOp, Result};
use serde::Deserialize;
use ureq::{Agent, Body, http};

use crate::catalog::picture_at;

const ASKED_APART: Duration = Duration::from_millis(250);
const RETRIES_AT_MOST: u32 = 3;
const FIRST_RETRY_AFTER: Duration = Duration::from_secs(1);
const MEDIA_ANSWERED_WITHIN: Duration = Duration::from_secs(30);
const LARGEST_ANSWER: u64 = 4 * 1024 * 1024;
const TOO_MANY_REQUESTS: u16 = 429;
const UNAVAILABLE: u16 = 503;

#[derive(Deserialize)]
struct Complaint {
    #[serde(default, rename = "subStatus")]
    sub_status: Option<u32>,
}

pub(crate) enum Sent {
    Answered(http::Response<Body>),
    Refused { status: u16, complaint: Option<u16> },
}

pub(crate) struct Asker {
    pub(crate) source: SourceId,
    pub(crate) agent: Agent,
    pacing: Arc<Pacing>,
    longest_retry_after: Duration,
}

pub(crate) fn api_agent() -> Agent {
    asking_agent(Patience::default(), Trusted::BuiltInRoots)
}

fn listeners_server_agent() -> Agent {
    asking_agent(Patience::default(), Trusted::SystemStoreToo)
}

pub(crate) fn media_agent() -> Agent {
    downloading_agent(
        configured(MEDIA_ANSWERED_WITHIN, Trusted::BuiltInRoots),
        Patience::default().broken_off_after,
    )
}

impl Asker {
    pub(crate) fn new(source: SourceId) -> Self {
        Self {
            source,
            agent: api_agent(),
            pacing: Arc::new(Pacing::new(ASKED_APART)),
            longest_retry_after: Patience::default().longest_retry_after,
        }
    }

    pub(crate) fn retrying_after_at_most(self, longest_retry_after: Duration) -> Self {
        Self {
            longest_retry_after,
            ..self
        }
    }

    pub(crate) fn paced_apart(self, apart: Duration) -> Self {
        Self {
            pacing: Arc::new(Pacing::new(apart)),
            ..self
        }
    }

    pub(crate) fn for_source(self, source: SourceId) -> Self {
        Self {
            source,
            agent: listeners_server_agent(),
            ..self
        }
    }

    pub(crate) fn of_the_listeners_server(source: SourceId) -> Self {
        Self {
            agent: listeners_server_agent(),
            ..Self::new(source)
        }
    }

    pub(crate) fn unreachable(&self, op: ProviderOp, error: impl Into<Unanswered>) -> Error {
        let error = error.into();

        tracing::debug!(%error, ?op, provider = %self.source, "a provider's server could not be reached");
        unreached(self.source.clone(), op, error)
    }

    pub(crate) fn unreadable(&self, op: ProviderOp) -> Error {
        Error::Unreadable {
            provider: self.source.clone(),
            op,
        }
    }

    pub(crate) fn sent<E: Into<Unanswered>>(
        &self,
        op: ProviderOp,
        send: impl Fn() -> std::result::Result<http::Response<Body>, E>,
    ) -> Result<Sent> {
        let mut retried = 0;
        loop {
            self.pacing.paced();

            let response = send().map_err(|error| self.unreachable(op, error))?;

            if response.status().is_success() {
                return Ok(Sent::Answered(response));
            }

            let status = response.status().as_u16();

            if retried < RETRIES_AT_MOST && matches!(status, TOO_MANY_REQUESTS | UNAVAILABLE) {
                let wait = retry_after_of(&response)
                    .unwrap_or(FIRST_RETRY_AFTER * (1 << retried))
                    .min(self.longest_retry_after);

                tracing::debug!(status, ?wait, ?op, provider = %self.source, "a provider's server asked to be asked later");
                self.pacing.cool_for(wait);
                retried += 1;
                continue;
            }

            let complaint = self
                .read_whole(op, response)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Complaint>(&bytes).ok())
                .and_then(|complaint| complaint.sub_status)
                .and_then(|code| u16::try_from(code).ok());

            return Ok(Sent::Refused { status, complaint });
        }
    }

    pub(crate) fn read_whole(
        &self,
        op: ProviderOp,
        response: http::Response<Body>,
    ) -> Result<Vec<u8>> {
        response
            .into_body()
            .with_config()
            .limit(LARGEST_ANSWER)
            .read_to_vec()
            .map_err(|error| self.unreachable(op, error))
    }

    pub(crate) fn picture(&self, images: &str, cover: &Id, side: u32) -> Result<Vec<u8>> {
        let op = ProviderOp::Cover;
        let url = picture_at(images, cover, side).ok_or_else(|| self.unreadable(op))?;
        match self.sent(op, || followed(&url, |url| self.agent.get(url).call()))? {
            Sent::Answered(response) if is_a_document(response.body().mime_type()) => {
                Err(self.unreadable(op))
            }

            Sent::Answered(response) => self.read_whole(op, response),
            Sent::Refused { status, .. } => Err(Error::Refused {
                provider: self.source.clone(),
                op,
                status,
            }),
        }
    }

    pub(crate) fn parsed<T: for<'de> Deserialize<'de>>(
        &self,
        op: ProviderOp,
        bytes: &[u8],
    ) -> Result<T> {
        serde_json::from_slice(bytes).map_err(|error| {
            tracing::debug!(%error, ?op, provider = %self.source, "a provider's answer was not the document expected");
            self.unreadable(op)
        })
    }
}
