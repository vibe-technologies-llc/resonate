use std::{
    fmt,
    io::Write as _,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{Error, Result, auth::store::StoreSession, web_token};

#[derive(Clone, PartialEq, Deserialize, Serialize)]
pub struct Session {
    pub developer_token: String,
    pub expires_at: Option<u64>,
    pub user_token: String,
    pub storefront: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<StoreSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_windows: Option<StoreSession>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub web_only: bool,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("developer_token", &"[REDACTED]")
            .field("expires_at", &self.expires_at)
            .field("user_token", &"[REDACTED]")
            .field("storefront", &self.storefront)
            .field("store", &self.store)
            .field("store_windows", &self.store_windows)
            .field("web_only", &self.web_only)
            .finish()
    }
}

impl Session {
    pub fn new(user_token: impl Into<String>, developer_token: impl Into<String>) -> Self {
        let developer_token = developer_token.into();
        let expires_at = web_token::jwt_expiry(&developer_token)
            .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs());
        Self {
            developer_token,
            expires_at,
            user_token: user_token.into(),
            storefront: None,
            store: None,
            store_windows: None,
            web_only: false,
        }
    }

    pub fn expiry(&self) -> Option<SystemTime> {
        self.expires_at
            .map(|secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
    }

    pub fn needs_refresh(&self, skew: Duration) -> bool {
        match self.expiry() {
            None => true,
            Some(at) => SystemTime::now() + skew >= at,
        }
    }

    pub fn credentials(&self) -> web_token::Credentials {
        let mut credentials = web_token::Credentials::new(self.developer_token.clone());

        credentials.user_token = Some(self.user_token.clone());
        credentials.storefront = self.storefront.clone();
        credentials.expires_at = self.expiry();
        credentials
    }

    pub fn redacted(&self) -> String {
        format!(
            "user_token={}… dev_token={}… storefront={}",
            first(&self.user_token, 8),
            first(&self.developer_token, 8),
            self.storefront.as_deref().unwrap_or("-")
        )
    }
}

fn first(value: &str, count: usize) -> String {
    value.chars().take(count).collect()
}

static WRITING: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionStore {
    path: PathBuf,
}

impl SessionStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Option<Session> {
        let bytes = std::fs::read(&self.path).ok()?;
        serde_json::from_slice(&Zeroizing::new(bytes)).ok()
    }

    pub fn save(&self, session: &Session) -> Result<()> {
        let _writing = WRITING.lock();

        self.written(session)
    }

    pub fn refresh(&self, held: &Session, refreshed: &Session) -> Result<()> {
        let _writing = WRITING.lock();

        if self.load().as_ref() == Some(held) {
            self.written(refreshed)
        } else {
            Ok(())
        }
    }

    fn written(&self, session: &Session) -> Result<()> {
        let dir = self.path.parent().unwrap_or(Path::new("."));

        std::fs::create_dir_all(dir)?;

        let bytes = Zeroizing::new(serde_json::to_vec_pretty(session)?);
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;

        tmp.write_all(&bytes)?;
        tmp.flush()?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o600))?;
        }

        tmp.persist(&self.path).map_err(|error| error.error)?;
        Ok(())
    }

    pub fn clear(&self) -> Result<()> {
        let _writing = WRITING.lock();

        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),

            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(Error::Io(error)),
        }
    }
}
