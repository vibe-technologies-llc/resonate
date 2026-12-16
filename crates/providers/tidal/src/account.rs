use std::fmt;

pub use resonate_fetch::MediaHosts;

const AUTH: &str = "https://auth.tidal.com/v1/oauth2/token";
const DEVICE: &str = "https://auth.tidal.com/v1/oauth2/device_authorization";
const API: &str = "https://api.tidal.com/v1/";
const OPENAPI: &str = "https://openapi.tidal.com/v2/";
const MEDIA_SCHEME: &str = "https";
const MEDIA_DOMAIN: &str = "audio.tidal.com";

#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub refresh_token: String,
}

struct Withheld;

impl fmt::Debug for Withheld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<withheld>")
    }
}

impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Account")
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| Withheld),
            )
            .field("refresh_token", &Withheld)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub auth: String,
    pub device: String,
    pub api: String,
    pub openapi: String,
    pub images: String,
    pub media: MediaHosts,
}

impl Endpoints {
    pub fn tidal() -> Self {
        Self {
            auth: AUTH.to_owned(),
            device: DEVICE.to_owned(),
            api: API.to_owned(),
            openapi: OPENAPI.to_owned(),
            images: crate::catalog::IMAGES.to_owned(),
            media: tidal_media(),
        }
    }
}

pub fn tidal_media() -> MediaHosts {
    MediaHosts::new(MEDIA_SCHEME, MEDIA_DOMAIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_never_prints_its_secrets() {
        let account = Account {
            client_id: "client".to_owned(),
            client_secret: Some("hush".to_owned()),
            refresh_token: "sesame".to_owned(),
        };
        let printed = format!("{account:?}");

        assert!(printed.contains("client"));
        assert!(!printed.contains("hush"));
        assert!(!printed.contains("sesame"));
    }
}
