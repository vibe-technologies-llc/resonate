mod agents;
mod failed;
mod followed;
mod hosts;
mod ranged;
mod seeking;
mod stall;
#[cfg(test)]
mod testing;
mod trust;
mod waited;
mod words;

pub use crate::{
    agents::{
        CONNECTED_WITHIN, Patience, Trusted, USER_AGENT, asking_agent, configured,
        downloading_agent,
    },
    failed::{as_io, unreached},
    followed::{REDIRECTS_FOLLOWED_AT_MOST, Unanswered, followed},
    hosts::MediaHosts,
    ranged::{
        ASKED_LATER, Known, RESUMES_AT_MOST, Ranged, Unfetched, asking_to_resume, waited_before,
    },
    seeking::{SKIPPED_RATHER_THAN_ASKED, Seeking},
    stall::BrokenOffAfter,
    trust::{built_in_only, certificate_refused, ring_provider, system_and_built_in},
    waited::{retry_after, retry_after_of},
    words::{escaped, is_a_document},
};
