use std::{io, path::PathBuf, result};

use resonate_core::SourceId;
use thiserror::Error;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum ProviderOp {
    ReadFolder,
    SignIn,
    Search,
    Playback,
    Download,
    Browse,
    Stream,
    Cover,
    Favourite,
    Control,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum Unfollowed {
    #[error("the redirect leads to another host, or to another port without moving to https")]
    ElsewhereThanAsked,
    #[error("the redirect leads from https to plain http")]
    Downgraded,
    #[error("the redirect names no place that reads as an address")]
    Unlocated,
    #[error("the redirects went on past the most followed")]
    Endless,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("{op:?} failed in the {provider} provider")]
    Io {
        provider: SourceId,
        op: ProviderOp,
        #[source]
        source: io::Error,
    },

    #[error("{op:?} was refused by the {provider} provider's server with status {status}")]
    Refused {
        provider: SourceId,
        op: ProviderOp,
        status: u16,
    },

    #[error("{op:?} was answered by the {provider} provider's server with something unreadable")]
    Unreadable { provider: SourceId, op: ProviderOp },

    #[error("{op:?} was turned away by the {provider} provider's server with its error {code}")]
    TurnedAway {
        provider: SourceId,
        op: ProviderOp,
        code: u16,
    },

    #[error(
        "{op:?} found the listener unwelcome at the {provider} provider's server, its error {code}"
    )]
    Unwelcome {
        provider: SourceId,
        op: ProviderOp,
        code: u16,
    },

    #[error("{op:?} was answered by the {provider} provider's server with media off its own hosts")]
    OffItsHosts { provider: SourceId, op: ProviderOp },

    #[error(
        "{op:?} was redirected by the {provider} provider's server where it is not followed: {redirect}"
    )]
    Redirected {
        provider: SourceId,
        op: ProviderOp,
        redirect: Unfollowed,
    },

    #[error("{op:?} was still queued at the {provider} provider's server when it was given up")]
    StillQueued { provider: SourceId, op: ProviderOp },

    #[error(
        "{op:?} reached the {provider} provider's server, whose certificate this build does not trust"
    )]
    Untrusted { provider: SourceId, op: ProviderOp },

    #[error(
        "{op:?} could not be sent: the {provider} provider's server address does not read as one"
    )]
    Unaddressable { provider: SourceId, op: ProviderOp },

    #[error("{op:?} was answered with a page rather than the {provider} provider's own answer")]
    NotTheService { provider: SourceId, op: ProviderOp },

    #[error(
        "{op:?} found the {provider} provider's server busy with another download when it was given up"
    )]
    Busy { provider: SourceId, op: ProviderOp },

    #[error("{op:?} was held back from the {provider} provider's server by a metered connection")]
    Metered { provider: SourceId, op: ProviderOp },

    #[error("{op:?} is not offered by the {provider} provider")]
    NotOffered { provider: SourceId, op: ProviderOp },

    #[error("{file:?} is still arriving in the {provider} provider and is asked for again later")]
    StillArriving { provider: SourceId, file: PathBuf },

    #[error("the sign-in to the {provider} provider lapsed before it was approved")]
    AuthorizationLapsed { provider: SourceId },

    #[error("the sign-in to the {provider} provider was turned down")]
    AuthorizationDenied { provider: SourceId },

    #[error("{op:?} ran the {provider} provider's tool, which failed with {code:?}")]
    ToolFailed {
        provider: SourceId,
        op: ProviderOp,
        code: Option<i32>,
    },

    #[error("{op:?} could not run the {provider} provider's tool")]
    ToolNotRun {
        provider: SourceId,
        op: ProviderOp,
        #[source]
        source: io::Error,
    },

    #[error(
        "{op:?} would ask the {provider} provider's server about {albums} albums, past the {at_most} it expands"
    )]
    TooManyAlbums {
        provider: SourceId,
        op: ProviderOp,
        albums: usize,
        at_most: usize,
    },

    #[error(
        "{op:?} gathered more songs from the {provider} provider's server than the {at_most} it expands"
    )]
    TooManySongs {
        provider: SourceId,
        op: ProviderOp,
        at_most: usize,
    },

    #[error("{op:?} was cancelled while the {provider} provider's server was being asked")]
    Cancelled { provider: SourceId, op: ProviderOp },

    #[error(
        "{op:?} needs the {scope} scope, which the {provider} provider's sign-in was not given"
    )]
    NotGranted {
        provider: SourceId,
        op: ProviderOp,
        scope: &'static str,
    },

    #[error("the {provider} provider's tool has expired and must be fetched again")]
    ToolExpired { provider: SourceId },

    #[error("the {provider} provider's tool is not yet paired with the listener's account")]
    NotPaired { provider: SourceId },

    #[error("a delivery's extension is one to eight ASCII letters and digits")]
    NotAnExtension,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhyAway {
    #[default]
    NotAnswering,
    SignInLapsed,
    SubscriptionLapsed,
    ToolMissing,
}

impl WhyAway {
    pub const fn says_nothing_of_the_song(self) -> bool {
        !matches!(self, Self::NotAnswering)
    }
}

pub const THE_SIGN_IN_LAPSED: u16 = 401;
pub const THE_SUBSCRIPTION_LAPSED: u16 = 402;
const SERVER_TROUBLE: u16 = 500;
const TURNED_AWAY_WHOEVER_ASKS: [u16; 3] = [401, 403, 429];

pub fn is_a_page(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().first() == Some(&b'<')
}

impl Error {
    pub fn cause(&self) -> Option<String> {
        std::error::Error::source(self).map(ToString::to_string)
    }

    pub fn why_away(&self) -> WhyAway {
        match self {
            Self::Unwelcome {
                code: THE_SIGN_IN_LAPSED,
                ..
            } => WhyAway::SignInLapsed,
            Self::Unwelcome {
                code: THE_SUBSCRIPTION_LAPSED,
                ..
            } => WhyAway::SubscriptionLapsed,
            Self::NotGranted { .. } => WhyAway::SignInLapsed,
            Self::ToolNotRun { .. } | Self::ToolExpired { .. } => WhyAway::ToolMissing,
            Self::Io { .. }
            | Self::Refused { .. }
            | Self::Unreadable { .. }
            | Self::TurnedAway { .. }
            | Self::Unwelcome { .. }
            | Self::OffItsHosts { .. }
            | Self::Redirected { .. }
            | Self::StillQueued { .. }
            | Self::Untrusted { .. }
            | Self::Unaddressable { .. }
            | Self::NotTheService { .. }
            | Self::Busy { .. }
            | Self::Metered { .. }
            | Self::NotOffered { .. }
            | Self::StillArriving { .. }
            | Self::AuthorizationLapsed { .. }
            | Self::AuthorizationDenied { .. }
            | Self::ToolFailed { .. }
            | Self::NotPaired { .. }
            | Self::TooManyAlbums { .. }
            | Self::TooManySongs { .. }
            | Self::Cancelled { .. }
            | Self::NotAnExtension => WhyAway::NotAnswering,
        }
    }

    pub fn is_the_provider_away(&self) -> bool {
        match self {
            Self::Io { .. }
            | Self::Unwelcome { .. }
            | Self::Redirected { .. }
            | Self::StillQueued { .. }
            | Self::Untrusted { .. }
            | Self::Unaddressable { .. }
            | Self::NotTheService { .. }
            | Self::ToolFailed { .. }
            | Self::ToolNotRun { .. }
            | Self::ToolExpired { .. } => true,

            Self::Refused { status, .. } => {
                *status >= SERVER_TROUBLE || TURNED_AWAY_WHOEVER_ASKS.contains(status)
            }

            Self::Unreadable { .. }
            | Self::TurnedAway { .. }
            | Self::OffItsHosts { .. }
            | Self::StillArriving { .. }
            | Self::Busy { .. }
            | Self::Metered { .. }
            | Self::NotOffered { .. }
            | Self::AuthorizationLapsed { .. }
            | Self::AuthorizationDenied { .. }
            | Self::NotGranted { .. }
            | Self::NotPaired { .. }
            | Self::TooManyAlbums { .. }
            | Self::TooManySongs { .. }
            | Self::Cancelled { .. }
            | Self::NotAnExtension => false,
        }
    }
}

pub type Result<T> = result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use super::*;

    #[test]
    fn a_provider_that_cannot_be_reached_or_whose_server_fails_is_away_and_one_refusing_a_want_is_not()
     {
        let provider = SourceId::new("shop").expect("a nameable source");
        let unreachable = Error::Io {
            provider: provider.clone(),
            op: ProviderOp::Search,
            source: io::Error::from(io::ErrorKind::ConnectionRefused),
        };
        let down = Error::Refused {
            provider: provider.clone(),
            op: ProviderOp::Search,
            status: 503,
        };
        let not_found = Error::Refused {
            provider: provider.clone(),
            op: ProviderOp::Download,
            status: 404,
        };
        let turned_away = Error::TurnedAway {
            provider: provider.clone(),
            op: ProviderOp::Search,
            code: 70,
        };
        let unwelcome = Error::Unwelcome {
            provider: provider.clone(),
            op: ProviderOp::Search,
            code: 40,
        };
        let queued = Error::StillQueued {
            provider: provider.clone(),
            op: ProviderOp::Playback,
        };
        let untrusted = Error::Untrusted {
            provider: provider.clone(),
            op: ProviderOp::Search,
        };
        let refused_whoever_asks = [401, 403, 429].map(|status| Error::Refused {
            provider: provider.clone(),
            op: ProviderOp::Search,
            status,
        });
        let unaddressable = Error::Unaddressable {
            provider: provider.clone(),
            op: ProviderOp::Search,
        };
        let a_page = Error::NotTheService {
            provider: provider.clone(),
            op: ProviderOp::Search,
        };
        let redirected = [
            Unfollowed::ElsewhereThanAsked,
            Unfollowed::Downgraded,
            Unfollowed::Unlocated,
            Unfollowed::Endless,
        ]
        .map(|redirect| Error::Redirected {
            provider: provider.clone(),
            op: ProviderOp::Download,
            redirect,
        });

        assert!(unreachable.is_the_provider_away());
        assert!(down.is_the_provider_away());
        assert!(!not_found.is_the_provider_away());
        assert!(!turned_away.is_the_provider_away());
        assert!(unwelcome.is_the_provider_away());
        assert!(queued.is_the_provider_away());
        assert!(untrusted.is_the_provider_away());
        assert!(refused_whoever_asks.iter().all(Error::is_the_provider_away));
        assert!(unaddressable.is_the_provider_away());
        assert!(a_page.is_the_provider_away());
        assert!(redirected.iter().all(Error::is_the_provider_away));
        assert!(
            redirected
                .iter()
                .all(|redirected| redirected.why_away() == WhyAway::NotAnswering)
        );
        assert!(is_a_page(b"\n  <!DOCTYPE html><html>"));
        assert!(!is_a_page(br#"{"subsonic-response":{}}"#));
    }

    #[test]
    fn a_tool_that_failed_is_the_provider_away_whether_or_not_it_left_a_code() {
        let provider = SourceId::new("youtube-music").expect("a nameable source");
        let crashed = Error::ToolFailed {
            provider: provider.clone(),
            op: ProviderOp::Download,
            code: Some(1),
        };
        let killed = Error::ToolFailed {
            provider,
            op: ProviderOp::Download,
            code: None,
        };

        assert!(crashed.is_the_provider_away());
        assert!(killed.is_the_provider_away());
    }

    #[test]
    fn an_error_says_why_its_provider_is_away_where_the_listener_can_mend_it() {
        let provider = SourceId::new("ytmusic").expect("a nameable source");
        let unwelcome = |code| Error::Unwelcome {
            provider: provider.clone(),
            op: ProviderOp::Search,
            code,
        };
        let run = |kind: ErrorKind| Error::ToolNotRun {
            provider: provider.clone(),
            op: ProviderOp::Search,
            source: kind.into(),
        };
        let io = |kind: ErrorKind| Error::Io {
            provider: provider.clone(),
            op: ProviderOp::Search,
            source: kind.into(),
        };

        assert_eq!(
            unwelcome(THE_SIGN_IN_LAPSED).why_away(),
            WhyAway::SignInLapsed
        );
        assert_eq!(
            unwelcome(THE_SUBSCRIPTION_LAPSED).why_away(),
            WhyAway::SubscriptionLapsed
        );
        assert_eq!(run(ErrorKind::NotFound).why_away(), WhyAway::ToolMissing);
        assert_eq!(
            run(ErrorKind::PermissionDenied).why_away(),
            WhyAway::ToolMissing
        );
        assert_eq!(run(ErrorKind::TimedOut).why_away(), WhyAway::ToolMissing);
        assert!(run(ErrorKind::NotFound).is_the_provider_away());
        assert_eq!(io(ErrorKind::NotFound).why_away(), WhyAway::NotAnswering);
        assert_eq!(
            io(ErrorKind::PermissionDenied).why_away(),
            WhyAway::NotAnswering
        );
        assert!(!WhyAway::NotAnswering.says_nothing_of_the_song());
        assert!(WhyAway::SignInLapsed.says_nothing_of_the_song());
    }

    #[test]
    fn a_file_still_arriving_is_about_the_want_and_never_the_provider_being_away() {
        let arriving = Error::StillArriving {
            provider: SourceId::new("inbox").expect("a nameable source"),
            file: PathBuf::from("/inbox/slow water.flac"),
        };

        assert!(!arriving.is_the_provider_away());
    }

    #[test]
    fn a_server_busy_with_another_download_is_about_the_want_and_never_the_provider_being_away() {
        let busy = Error::Busy {
            provider: SourceId::new("resonate").expect("a nameable source"),
            op: ProviderOp::Download,
        };

        assert!(!busy.is_the_provider_away());
    }

    #[test]
    fn a_missing_scope_reads_as_a_lapsed_sign_in_and_an_expired_tool_as_a_missing_one() {
        let provider = SourceId::new("spotify").expect("a nameable source");
        let not_granted = Error::NotGranted {
            provider: provider.clone(),
            op: ProviderOp::Favourite,
            scope: "user-library-modify",
        };
        let expired = Error::ToolExpired {
            provider: provider.clone(),
        };
        let not_paired = Error::NotPaired { provider };

        assert_eq!(not_granted.why_away(), WhyAway::SignInLapsed);
        assert_eq!(expired.why_away(), WhyAway::ToolMissing);
        assert_eq!(not_paired.why_away(), WhyAway::NotAnswering);
        assert!(!not_paired.is_the_provider_away());
    }

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
