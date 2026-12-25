use std::io;

use resonate_providers::Unfollowed;
use thiserror::Error;

use crate::download::{DownloadId, FileId};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    List,
    Look,
    Link,
    Fetch,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    ActiveDownloads,
    Monthly,
    CoolingDown,
    Bandwidth,
    HostOfTheLink,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("TorBox turned the API key away during {op:?}")]
    KeyRefused { op: Op },
    #[error("the TorBox plan does not cover {op:?}")]
    PlanRefused { op: Op },
    #[error("TorBox does not hold the download {download:?}")]
    NoSuchDownload { download: DownloadId },
    #[error("TorBox does not hold the file {file:?}")]
    NoSuchFile { file: FileId },
    #[error("TorBox does not hold what was asked for in its cache")]
    NotCached,
    #[error("TorBox does not allow what was asked for to be downloaded")]
    NotAllowed,
    #[error("what was asked for is larger than TorBox takes")]
    TooLarge,
    #[error("TorBox could not read the torrent, NZB or link given")]
    SourceUnread,
    #[error("a TorBox limit is reached: {limit:?}")]
    LimitReached { limit: Limit },
    #[error("TorBox refused {op:?} with status {status}")]
    Refused { op: Op, status: u16 },
    #[error("TorBox answered {op:?} in a way that does not read")]
    Unreadable { op: Op },
    #[error("TorBox named an address no download is taken from")]
    LinkRefused,
    #[error("TorBox redirected {op:?} where it is not followed")]
    Redirected {
        op: Op,
        #[source]
        redirect: Unfollowed,
    },
    #[error("TorBox could not be reached during {op:?}")]
    Unreached {
        op: Op,
        #[source]
        source: io::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128);
    }
}
