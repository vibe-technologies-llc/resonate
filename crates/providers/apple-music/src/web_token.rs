use std::{
    fmt,
    time::{Duration, SystemTime},
};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{Error, Result};

pub const WEB_ORIGIN: &str = "https://music.apple.com";
pub const DEFAULT_REFRESH_SKEW: Duration = Duration::from_secs(600);

#[derive(Clone, PartialEq, Deserialize, Serialize)]
pub struct Credentials {
    pub developer_token: String,
    pub user_token: Option<String>,
    pub storefront: Option<String>,
    pub expires_at: Option<SystemTime>,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("developer_token", &"[REDACTED]")
            .field(
                "user_token",
                &self.user_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("storefront", &self.storefront)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl Credentials {
    pub fn new(developer_token: impl Into<String>) -> Self {
        Self {
            developer_token: developer_token.into(),
            user_token: None,
            storefront: None,
            expires_at: None,
        }
    }

    pub fn needs_refresh(&self, skew: Duration) -> bool {
        match self.expires_at {
            None => false,
            Some(at) => SystemTime::now() + skew >= at,
        }
    }

    pub fn can_use_account(&self) -> bool {
        self.user_token
            .as_deref()
            .is_some_and(|token| !token.is_empty())
    }
}

pub fn find_bundle_path(html: &str) -> Option<String> {
    let re = regex::Regex::new(r#"/assets/index~[^"'\s]+\.js"#).expect("static regex");
    re.find(html).map(|m| m.as_str().to_string())
}

pub fn find_jwt(js: &str) -> Option<String> {
    let re = regex::Regex::new(r"eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+")
        .expect("static regex");
    re.find(js).map(|m| m.as_str().to_string())
}

pub fn jwt_expiry(token: &str) -> Option<SystemTime> {
    let payload = token.split('.').nth(1)?;
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    let json: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    let exp = json.get("exp")?.as_u64()?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(exp))
}

pub fn bundle_url(path: &str) -> Result<String> {
    let joined = Url::parse(WEB_ORIGIN)?.join(path)?;
    Ok(joined.to_string())
}

pub fn user_token_from_cookie(cookie: &str) -> Option<String> {
    for part in cookie.split(';') {
        let part = part.trim();

        if let Some(rest) = part.strip_prefix("media-user-token=") {
            let value = rest.trim_matches('"').trim();

            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

pub fn user_token_from_netscape(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();

        if line.starts_with('#') || line.is_empty() {
            continue;
        }

        let mut fields = line.split('\t');

        let _domain = fields.next()?;
        let _flag = fields.next()?;
        let _path = fields.next()?;
        let _secure = fields.next()?;
        let _expiry = fields.next()?;
        let name = fields.next()?;
        let value = fields.next()?;

        if name == "media-user-token" && !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

pub fn storefront_from_path(path: &str) -> Option<String> {
    let seg = path.trim_start_matches('/').split('/').next()?;
    (seg.len() == 2 && seg.chars().all(|c| c.is_ascii_alphabetic()))
        .then(|| seg.to_ascii_lowercase())
}

pub fn validate_token(token: &str) -> Result<()> {
    if token.split('.').count() != 3 {
        return Err(Error::BadToken);
    }
    Ok(())
}
