use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct StoreSession {
    pub guid: String,

    pub dsid: String,

    pub password_token: String,

    pub storefront: String,

    #[serde(default)]
    pub cookie: Option<String>,

    #[serde(default)]
    pub windows: bool,

    #[serde(default)]
    pub pet: Option<String>,

    #[serde(default)]
    pub apple_id: Option<String>,
}

impl fmt::Debug for StoreSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoreSession")
            .field("guid", &"[REDACTED]")
            .field("dsid", &"[REDACTED]")
            .field("password_token", &"[REDACTED]")
            .field("storefront", &self.storefront)
            .field("cookie", &self.cookie.as_ref().map(|_| "[REDACTED]"))
            .field("windows", &self.windows)
            .field("pet", &self.pet.as_ref().map(|_| "[REDACTED]"))
            .field("apple_id", &self.apple_id.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

impl StoreSession {
    pub fn new(
        guid: impl Into<String>,
        dsid: impl Into<String>,
        password_token: impl Into<String>,
        storefront: impl Into<String>,
    ) -> Self {
        Self {
            guid: guid.into(),
            dsid: dsid.into(),
            password_token: password_token.into(),
            storefront: storefront.into(),
            cookie: None,
            windows: false,
            pet: None,
            apple_id: None,
        }
    }

    pub fn with_cookie(mut self, cookie: impl Into<String>) -> Self {
        let cookie = cookie.into();

        self.cookie = (!cookie.is_empty()).then_some(cookie);
        self
    }

    pub fn with_windows(mut self, windows: bool) -> Self {
        self.windows = windows;
        self
    }

    pub fn with_pet(mut self, pet: impl Into<String>) -> Self {
        let pet = pet.into();

        self.pet = (!pet.is_empty()).then_some(pet);
        self
    }

    pub fn with_apple_id(mut self, apple_id: impl Into<String>) -> Self {
        let apple_id = apple_id.into();

        self.apple_id = (!apple_id.is_empty()).then_some(apple_id);
        self
    }

    pub fn redacted(&self) -> String {
        format!(
            "guid={}… dsid={} storefront={} token={}…",
            self.guid.chars().take(8).collect::<String>(),
            self.dsid,
            self.storefront,
            self.password_token.chars().take(6).collect::<String>()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let session = StoreSession::new("guid", "123", "abcdef-s3cr3t-value", "143450-2,31")
            .with_cookie("X-Dsid=123; X-Token=abcdef-s3cr3t-value");
        let text = serde_json::to_string(&session).unwrap();
        let back: StoreSession = serde_json::from_str(&text).unwrap();

        assert_eq!(session, back);
        assert!(back.redacted().contains("143450-2,31"));
        assert!(!back.redacted().contains("s3cr3t"));
    }

    #[test]
    fn debug_redacts_secrets() {
        let session = StoreSession::new(
            "secret-guid-123",
            "secret-dsid-456",
            "secret-pw-789",
            "143441-1,29",
        )
        .with_cookie("secret-cookie")
        .with_pet("secret-pet")
        .with_apple_id("user@example.com");
        let dbg = format!("{session:?}");

        for secret in [
            "secret-guid-123",
            "secret-dsid-456",
            "secret-pw-789",
            "secret-cookie",
            "secret-pet",
            "user@example.com",
        ] {
            assert!(!dbg.contains(secret), "leaked {secret} in {dbg}");
        }

        assert!(dbg.contains("[REDACTED]"));
        assert!(dbg.contains("143441-1,29"));
    }
}
