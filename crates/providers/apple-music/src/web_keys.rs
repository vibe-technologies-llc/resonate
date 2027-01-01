use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::{
    AppleClient, Error, KeySource, Result,
    auth::fps::{self, ContentKey},
    fps::{ckc, generator, rng},
    shim::Client,
    web_token::{self, Credentials},
};

const ASKED_TOO_OFTEN: i64 = -1002;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Licensed {
    LiveChannel,
    Show { station: String },
}

impl Licensed {
    fn request(&self) -> Value {
        match self {
            Self::LiveChannel => json!({ "event": "beats1" }),

            Self::Show { station } => {
                json!({ "adamId": station, "isLibrary": false, "user-initiated": true })
            }
        }
    }
}

pub(crate) struct WebKeys {
    http: Client,
    credentials: Credentials,
    licence_url: String,
    certificate_url: String,
    licensed: Licensed,
}

impl WebKeys {
    pub(crate) fn new(
        client: &AppleClient,
        licence_url: String,
        certificate_url: String,
        licensed: Licensed,
    ) -> Self {
        Self {
            http: client.http_client(),
            credentials: client.credentials(),
            licence_url,
            certificate_url,
            licensed,
        }
    }

    fn certificate(&self) -> Result<Vec<u8>> {
        let response = self.http.get(&self.certificate_url).send()?;
        let status = response.status();

        if !status.is_success() {
            return Err(Error::Rejected {
                status: status.as_u16(),
                body: String::new(),
            });
        }
        response.bytes()
    }

    fn licence(&self, request: &Value) -> Result<String> {
        let user = self
            .credentials
            .user_token
            .as_deref()
            .ok_or(Error::NoUserToken)?;
        let response = self
            .http
            .post(&self.licence_url)
            .header(
                "authorization",
                format!("Bearer {}", self.credentials.developer_token),
            )
            .header("media-user-token", user)
            .header("origin", web_token::WEB_ORIGIN)
            .json(request)
            .send()?;
        let status = response.status();

        if fps::is_throttled(status.as_u16()) {
            return Err(Error::Throttled {
                status: status.as_u16(),
                retry_after: fps::retry_after(response.headers()),
            });
        }

        if !status.is_success() {
            return Err(Error::Rejected {
                status: status.as_u16(),
                body: String::new(),
            });
        }
        read_licence(&response.json()?)
    }
}

fn read_licence(reply: &Value) -> Result<String> {
    reply["license"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::LicenceRefused {
            status: reply["status"].as_i64().unwrap_or_default(),
        })
}

pub(crate) fn may_pass(error: &Error) -> bool {
    match error {
        Error::LicenceRefused { status } => *status == ASKED_TOO_OFTEN,
        Error::Transport(_) | Error::Throttled { .. } | Error::Io(_) => true,
        Error::Rejected { status, .. } => *status == 404 || *status == 429 || *status >= 500,
        _ => false,
    }
}

impl KeySource for WebKeys {
    fn key(&self, _adam_id: &str, uri: &str) -> Result<ContentKey> {
        let certificate = self.certificate()?;
        let materials =
            generator::build_spc(&certificate, uri, &Default::default(), &mut rng::OsRng)?;
        let mut request = self.licensed.request();

        request["challenge"] = STANDARD.encode(&materials.spc).into();
        request["key-system"] = "com.apple.fps".into();
        request["uri"] = uri.into();

        let licence = self.licence(&request)?;
        let answer = STANDARD
            .decode(licence.trim())
            .map_err(|error| Error::FairPlay(error.to_string()))?;
        let message = ckc::parse_ckc(&answer)?;
        let key = ckc::unwrap_ckc(
            &message,
            &materials.r1,
            &materials.anti_replay_seed,
            &materials.sk,
        )?;
        Ok(ContentKey {
            key: key.key,
            iv: key.iv,
        })
    }

    fn describe(&self) -> String {
        "FairPlay web".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_licence_is_read_and_a_refusal_keeps_its_status() {
        let refused = read_licence(&json!({ "status": -1002, "errorCode": 0 }))
            .expect_err("a refusal carries no licence");

        assert_eq!(
            read_licence(&json!({ "license": "abc", "status": 0 })).expect("a licence"),
            "abc"
        );
        assert!(matches!(refused, Error::LicenceRefused { status: -1002 }));
        assert!(may_pass(&refused));
        assert!(!may_pass(&Error::LicenceRefused { status: -1003 }));
    }
}
