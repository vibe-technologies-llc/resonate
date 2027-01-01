use std::time::Duration;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("the request failed: {0}")]
    Transport(String),
    #[error("unexpected answer {0}: {1}")]
    Unexpected(u16, String),
    #[error("wrong email or password")]
    BadCredentials,
    #[error("the two-factor code is needed")]
    TwoFactorRequired,
    #[error("the two-factor code is wrong or has expired")]
    BadTwoFactorCode,
    #[error("Apple can't complete the sign-in right now (ec={0})")]
    BusyAuth(i64),
    #[error("Apple wants a newer client: {0}")]
    OldClient(String),
    #[error("the account is locked or must be verified: {0}")]
    AccountLocked(String),
    #[error("Apple's server is unavailable right now (HTTP {0})")]
    Unavailable(u16),
    #[error("FPS refused the SPC: {0}")]
    KeyRefused(String),
    #[error("the key service is busy (HTTP {status})")]
    Throttled {
        status: u16,
        retry_after: Option<Duration>,
    },
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("url: {0}")]
    Url(#[from] url::ParseError),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("bad FairPlay input: {0}")]
    FpsBad(&'static str),
    #[error("FairPlay reference mismatch: {0}")]
    FpsMismatch(&'static str),
    #[error("disallowed url: {0}")]
    DisallowedUrl(String),
    #[error("no developer token could be found in the web bundle")]
    TokenNotFound,
    #[error("developer token is malformed")]
    BadToken,
    #[error("the account has no Music-User-Token; sign in first")]
    NoUserToken,
    #[error("request rejected by Apple: {status} {body}")]
    Rejected { status: u16, body: String },
    #[error("storefront `{0}` is invalid")]
    Storefront(String),
    #[error("no playable rendition for this track ({0})")]
    NoRendition(String),
    #[error("the library item of {0} is not certain")]
    LibraryItemUnclear(String),
    #[error("cannot move a playlist track from {from} to {to}: the playlist has {count}")]
    BadMove {
        from: usize,
        to: usize,
        count: usize,
    },
    #[error("the folder still has something in it")]
    FolderNotEmpty,
    #[error("the list Apple sent is not complete")]
    IncompleteList,
    #[error("manifest: {0}")]
    Manifest(String),
    #[error("the station {station} sent nothing more")]
    OffTheAir { station: Box<str> },
    #[error("the licence server refused a key (status {status})")]
    LicenceRefused { status: i64 },
    #[error("byte range {start}+{len} is invalid for a {total} byte file")]
    BadRange { start: u64, len: u64, total: u64 },
    #[error("FairPlay: {0}")]
    FairPlay(String),
    #[error("key source: {0}")]
    KeySource(String),
    #[error("Apple Music is busy: {reason}")]
    Busy {
        reason: String,
        retry_after: Option<Duration>,
    },
    #[error("the saved session requires a fresh sign-in: {0}")]
    Session(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) type AppleError = Error;

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
