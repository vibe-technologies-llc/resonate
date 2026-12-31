use std::path::PathBuf;

use parking_lot::Mutex;

use crate::{
    Error, Result,
    auth::fps::{self, ContentKey},
    shim::Client,
    stored::SessionStore,
};

pub trait KeySource: Send + Sync {
    fn key(&self, adam_id: &str, uri: &str) -> Result<ContentKey>;

    fn describe(&self) -> String;
}

pub struct FpsKeySource {
    http: Client,
    session: SessionStore,
    cert_path: PathBuf,
    cert: Mutex<Option<Vec<u8>>>,
}

impl FpsKeySource {
    pub fn new(http: Client, session: SessionStore, cert_path: PathBuf) -> Self {
        Self {
            http,
            session,
            cert_path,
            cert: Mutex::new(None),
        }
    }

    fn certificate(&self) -> Result<Vec<u8>> {
        if let Some(cert) = self.cert.lock().clone() {
            return Ok(cert);
        }

        let bytes = match std::fs::read(&self.cert_path) {
            Ok(bytes) if !bytes.is_empty() => bytes,

            _ => {
                let bytes = fps::fetch_certificate(&self.http)
                    .map_err(|error| Error::KeySource(error.to_string()))?;

                if let Some(parent) = self.cert_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }

                let _ = std::fs::write(&self.cert_path, &bytes);
                bytes
            }
        };

        *self.cert.lock() = Some(bytes.clone());
        Ok(bytes)
    }

    pub fn check(&self) -> Result<()> {
        let session = self
            .session
            .load()
            .ok_or_else(|| Error::KeySource("no saved session: sign in".into()))?;

        if session.web_only {
            return Err(Error::KeyRefused("web access only".into()));
        }

        let store = session.store.as_ref().ok_or_else(|| {
            Error::KeySource("no Store session: sign in with email and password".into())
        })?;
        let data_dir = self
            .session
            .path()
            .parent()
            .ok_or_else(|| Error::KeySource("unknown data folder of the session".into()))?;
        let store_text = std::fs::read_to_string(data_dir.join("store_device.json"))
            .map_err(|_| Error::KeySource("the Store device state is missing: sign in".into()))?;
        let store_device = crate::auth::adi::State::from_json(&store_text)
            .map_err(|error| Error::KeySource(format!("invalid Store state: {error}")))?;
        let windows_device = std::fs::read_to_string(data_dir.join("auth_device.json"))
            .ok()
            .and_then(|text| crate::auth::adi::State::from_json(&text).ok());
        let cert = self.certificate()?;

        let _ = (store, store_device, windows_device, cert);
        Ok(())
    }
}

impl KeySource for FpsKeySource {
    fn key(&self, adam_id: &str, uri: &str) -> Result<ContentKey> {
        let session = self
            .session
            .load()
            .ok_or_else(|| Error::KeySource("no saved session: sign in".into()))?;

        if session.web_only {
            return Err(Error::KeyRefused("web access only".into()));
        }

        let store = session.store.as_ref().ok_or_else(|| {
            Error::KeySource("no Store session: sign in with email and password".into())
        })?;
        let data_dir = self
            .session
            .path()
            .parent()
            .ok_or_else(|| Error::KeySource("unknown data folder of the session".into()))?;
        let store_text = std::fs::read_to_string(data_dir.join("store_device.json"))
            .map_err(|_| Error::KeySource("the Store device state is missing: sign in".into()))?;
        let store_device = crate::auth::adi::State::from_json(&store_text)
            .map_err(|error| Error::KeySource(format!("invalid Store state: {error}")))?;
        let windows_device = std::fs::read_to_string(data_dir.join("auth_device.json"))
            .ok()
            .and_then(|text| crate::auth::adi::State::from_json(&text).ok());
        let cert = self.certificate()?;
        fps::fetch_content_key(
            &self.http,
            &store_device,
            windows_device.as_ref(),
            store,
            &cert,
            adam_id,
            uri,
        )
        .map_err(|error| match error {
            Error::KeyRefused(message) => Error::KeyRefused(message),
            Error::Throttled {
                status,
                retry_after,
            } => Error::Busy {
                reason: format!("HTTP {status}"),
                retry_after,
            },

            other => Error::KeySource(other.to_string()),
        })
    }

    fn describe(&self) -> String {
        "native FairPlay (SPC/CKC)".to_string()
    }
}
