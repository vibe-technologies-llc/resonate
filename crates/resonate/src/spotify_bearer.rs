use std::sync::Arc;

use resonate_library::LookupOp;
use resonate_online::{Client, Error, SpotifyAccount};
use resonate_providers::{Bearer, Bearing, Granted, Unbearing};

const REFUSED_THE_GRANT: u16 = 400;
const REFUSED_THE_TOKEN: u16 = 401;

pub struct SpotifyBearer(Arc<SpotifyAccount>, Arc<Client>);

impl SpotifyBearer {
    pub fn new(account: Arc<SpotifyAccount>, client: Arc<Client>) -> Self {
        Self(account, client)
    }
}

impl Bearer for SpotifyBearer {
    fn bearing(&self) -> Result<Bearing, Unbearing> {
        match self.0.bearing(&self.1) {
            Ok(Some((token, granted))) => Ok(Bearing {
                token,
                granted: Granted::of(&granted),
            }),
            Ok(None) => Err(Unbearing::SignedOut),

            Err(error) => {
                let unbearing = unbearing_of(&error);

                tracing::warn!(%error, ?unbearing, "a Spotify bearer was not had");

                Err(unbearing)
            }
        }
    }

    fn refused(&self, token: &str) {
        self.0.lapse(token);
    }
}

fn unbearing_of(error: &Error) -> Unbearing {
    match error {
        Error::Refused {
            op: LookupOp::SpotifyAccount,
            status: REFUSED_THE_GRANT | REFUSED_THE_TOKEN,
            ..
        } => Unbearing::Lapsed,
        _ => Unbearing::Unreached,
    }
}

#[cfg(test)]
mod tests {
    use resonate_online::{Host, SpotifyGrant, SpotifyGrants};

    use super::*;
    use crate::{config::Config, online};

    struct Nobody;

    impl SpotifyGrants for Nobody {
        fn grant(&self) -> Option<SpotifyGrant> {
            None
        }

        fn renewed(&self, _grant: &SpotifyGrant, _token: &str) {}
    }

    #[test]
    fn a_refused_refresh_is_a_lapsed_bearer_and_no_client_is_none() {
        let refused = Error::Refused {
            host: Host::SpotifyAccounts,
            op: LookupOp::SpotifyAccount,
            status: 400,
        };
        let unreached = Error::Unreadable {
            host: Host::SpotifyAccounts,
            op: LookupOp::SpotifyAccount,
        };
        let another_refusal = Error::Refused {
            host: Host::SpotifyApi,
            op: LookupOp::FollowLink,
            status: 403,
        };

        let rate_limited = Error::Refused {
            host: Host::SpotifyAccounts,
            op: LookupOp::SpotifyAccount,
            status: 429,
        };

        assert_eq!(unbearing_of(&refused), Unbearing::Lapsed);
        assert_eq!(unbearing_of(&rate_limited), Unbearing::Unreached);
        assert_eq!(unbearing_of(&unreached), Unbearing::Unreached);
        assert_eq!(unbearing_of(&another_refusal), Unbearing::Unreached);

        let signed_out = SpotifyBearer::new(
            Arc::new(SpotifyAccount::new(Arc::new(Nobody))),
            Arc::new(Client::default()),
        );

        assert_eq!(signed_out.bearing().unwrap_err(), Unbearing::SignedOut);
        assert!(online::spotify_bearer(&Config::default()).is_none());
    }
}
