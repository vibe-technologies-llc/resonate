use std::path::{Path, PathBuf};

use crate::{
    AppleClient, ClientConfig, Error, Outcome, Result, Session, SessionStore, SignIn, SignedIn,
    auth::{
        adi, catalog_storefront,
        provision::{ProvisioningReport, ensure_device_state},
    },
    web_token::DEFAULT_REFRESH_SKEW,
};

pub fn provision_device_state(data_dir: &Path) -> Result<ProvisioningReport> {
    ensure_device_state(data_dir)
}

pub struct PasswordSignIn {
    sign_in: SignIn,
    outcome: Outcome,
}

impl PasswordSignIn {
    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }

    pub fn text_a_code(&self, pending: crate::PendingTwoFactor) -> Result<crate::PendingTwoFactor> {
        self.sign_in.send_sms(pending)
    }

    pub fn verify(&self, pending: crate::PendingTwoFactor, code: &str) -> Result<SignedIn> {
        self.sign_in.verify(pending, code)
    }
}

pub fn begin_password_sign_in(
    data_dir: &Path,
    email: &str,
    password: &str,
) -> Result<PasswordSignIn> {
    let report = ensure_device_state(data_dir)?;

    tracing::debug!(
        windows = report.windows_provisioned,
        store = report.store_provisioned,
        "Apple device state ready"
    );

    let state_path = data_dir.join("auth_device.json");
    let state_text = std::fs::read_to_string(&state_path)
        .map_err(|_| Error::Session(format!("missing {}", state_path.display())))?;
    let device = adi::State::from_json(&state_text)?;
    let assertion = {
        let client = AppleClient::new(ClientConfig::default())?;
        let _ = client.sign_in();
        client.credentials().developer_token
    };

    let mut sign_in = SignIn::new(email, password)
        .map_err(|error| Error::Session(error.to_string()))?
        .with_device(device)
        .with_assertion(assertion);
    let store_path = data_dir.join("store_device.json");

    if let Ok(text) = std::fs::read_to_string(&store_path) {
        if let Ok(store) = adi::State::from_json(&text) {
            sign_in = sign_in.with_store_device(store);
        }
    }

    let store = SessionStore::new(data_dir.join("session.json"));

    if let Some(session) = store.load() {
        if let Some(store_session) = session.store {
            sign_in = sign_in.with_store_session(store_session);
        }
    }

    let outcome = sign_in.begin()?;
    Ok(PasswordSignIn { sign_in, outcome })
}

pub fn finish_password_sign_in(
    store: &SessionStore,
    client: &AppleClient,
    signed: SignedIn,
) -> Result<Session> {
    let session = signed_session(store, client, signed);

    store.save(&session)?;
    Ok(session)
}

pub fn signed_session(store: &SessionStore, client: &AppleClient, signed: SignedIn) -> Session {
    let previous_store = store.load().and_then(|session| session.store);
    let mut session = Session::new(signed.media_user_token, "pending");

    session.storefront = signed
        .storefront
        .as_deref()
        .and_then(|value| catalog_storefront(Some(value)))
        .or_else(|| signed.storefront.clone());
    session.store = signed.store.or(previous_store);
    session.store_windows = signed.store_windows;
    session.web_only = session.store.is_none();
    client.set_credentials(session.credentials());

    if let Err(error) = client.sign_in() {
        tracing::warn!(%error, "the developer token was not obtained at sign-in");
    }

    let credentials = client.credentials();

    session.developer_token = credentials.developer_token;
    session.expires_at = credentials.expires_at.and_then(|time| {
        time.duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|duration| duration.as_secs())
    });

    if let Some(storefront) = session.storefront.as_deref() {
        client.set_storefront(storefront);
    }
    session
}

pub fn sign_in_with_cookie(store: &SessionStore, cookie: &str) -> Result<Session> {
    let existing = store.load();
    let client = AppleClient::new(ClientConfig {
        storefront: existing
            .as_ref()
            .and_then(|session| session.storefront.as_deref())
            .and_then(|value| catalog_storefront(Some(value)))
            .unwrap_or_else(|| "us".to_string()),
        ..ClientConfig::default()
    })?;

    client.import_cookies(cookie)?;
    client.sign_in()?;

    let credentials = client.credentials();
    let user_token = credentials.user_token.ok_or(Error::NoUserToken)?;
    let previous = existing.unwrap_or_else(|| Session::new(user_token.clone(), ""));

    let mut session = Session::new(user_token, credentials.developer_token);

    session.storefront = previous.storefront;
    session.store = previous.store;
    session.store_windows = previous.store_windows;
    session.web_only = session.store.is_none();
    store.save(&session)?;
    Ok(session)
}

pub fn refresh_session(store: &SessionStore) -> Result<Session> {
    let mut session = store
        .load()
        .ok_or_else(|| Error::Session("no saved Apple Music session".into()))?;

    let storedfront = session
        .storefront
        .as_deref()
        .and_then(|value| catalog_storefront(Some(value)))
        .unwrap_or_else(|| "us".to_string());
    let client = AppleClient::new(ClientConfig {
        storefront: storedfront,
        ..ClientConfig::default()
    })?;

    client.set_credentials(session.credentials());

    if session.needs_refresh(DEFAULT_REFRESH_SKEW) {
        let held = session.clone();

        client.sign_in()?;

        let credentials = client.credentials();

        session.developer_token = credentials.developer_token;
        session.expires_at = credentials.expires_at.and_then(|time| {
            time.duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|duration| duration.as_secs())
        });
        store.refresh(&held, &session)?;
    }
    Ok(session)
}

pub fn default_session_path(data_dir: &Path) -> PathBuf {
    data_dir.join("apple-music-session.json")
}
