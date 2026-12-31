pub mod adi;
mod adi_provisioning;
mod adi_provisioning_adjust;
mod adi_provisioning_tables;
pub mod adi_tables;
pub mod adi_windows_tables;
mod fastauth;
pub mod fps;
mod gsa;
pub mod http;
pub mod identity;
pub mod provision;
pub mod sap;
mod sap_tables;
pub mod session;
pub mod srp;
pub mod store;
pub mod token;

use std::time::Duration;

use base64::Engine as _;
pub use gsa::PhoneNumber;
use serde::Deserialize;

pub use crate::error::Error as AuthError;
use crate::shim::Client;

#[derive(Clone, Debug)]
pub struct PendingTwoFactor {
    pub identity_token: String,
    pub validate_url: String,
    pub code_sent: bool,
    pub sms: Option<PhoneNumber>,
}

#[derive(Clone, Debug)]
pub struct SignedIn {
    pub media_user_token: String,
    pub storefront: Option<String>,
    pub display_name: Option<String>,
    pub store: Option<crate::auth::store::StoreSession>,
    pub store_windows: Option<crate::auth::store::StoreSession>,
    pub store_warning: Option<String>,
}

pub fn catalog_storefront(storefront: Option<&str>) -> Option<String> {
    const REGIONS: &[(&str, &str)] = &[
        ("143441", "us"),
        ("143442", "fr"),
        ("143443", "de"),
        ("143444", "gb"),
        ("143445", "at"),
        ("143446", "be"),
        ("143447", "fi"),
        ("143448", "gr"),
        ("143449", "ie"),
        ("143450", "it"),
        ("143451", "lu"),
        ("143452", "nl"),
        ("143453", "pt"),
        ("143454", "es"),
        ("143455", "ca"),
        ("143456", "se"),
        ("143457", "no"),
        ("143458", "dk"),
        ("143459", "ch"),
        ("143460", "au"),
        ("143461", "nz"),
        ("143462", "jp"),
        ("143463", "hk"),
        ("143464", "sg"),
        ("143465", "cn"),
        ("143466", "kr"),
        ("143467", "in"),
        ("143468", "mx"),
        ("143469", "ru"),
        ("143470", "tw"),
        ("143471", "vn"),
        ("143472", "za"),
        ("143473", "my"),
        ("143474", "ph"),
        ("143475", "th"),
        ("143476", "id"),
        ("143478", "pl"),
        ("143479", "sa"),
        ("143480", "tr"),
        ("143481", "ae"),
        ("143482", "hu"),
        ("143483", "cl"),
        ("143489", "cz"),
        ("143491", "il"),
        ("143492", "ua"),
        ("143501", "co"),
        ("143503", "br"),
        ("143505", "ar"),
        ("143507", "pe"),
        ("143515", "mo"),
        ("143516", "eg"),
        ("143561", "ng"),
    ];

    let raw = storefront?.trim();

    if raw.len() == 2 && raw.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(raw.to_ascii_lowercase());
    }

    let id: String = raw.chars().take_while(|c| c.is_ascii_digit()).collect();
    REGIONS
        .iter()
        .find(|(region, _)| *region == id)
        .map(|(_, country)| (*country).to_string())
}

pub struct SignIn {
    email: String,
    password: String,
    http: Client,
    device: Option<crate::auth::adi::State>,
    store_device: Option<crate::auth::adi::State>,
    assertion: Option<String>,
    store_session: Option<crate::auth::store::StoreSession>,
}

#[derive(Debug, Deserialize)]
struct InitResponse {
    iteration: u32,
    salt: String,
    b: String,
    #[serde(default)]
    c: Option<String>,
    #[serde(default)]
    protocol: Option<String>,
}

impl SignIn {
    pub fn with_store_session(mut self, session: crate::auth::store::StoreSession) -> Self {
        self.store_session = Some(session);
        self
    }

    pub fn with_store_device(mut self, store: crate::auth::adi::State) -> Self {
        self.store_device = Some(store);
        self
    }

    pub fn with_assertion(mut self, assertion: impl Into<String>) -> Self {
        self.assertion = Some(assertion.into());
        self
    }

    pub fn with_device(mut self, device: crate::auth::adi::State) -> Self {
        self.device = Some(device);
        self
    }

    pub fn new(email: impl Into<String>, password: impl Into<String>) -> Result<Self, AuthError> {
        let (http, _jar) = http::client_with_jar()?;
        Ok(Self {
            email: email.into(),
            password: password.into(),
            http,
            device: None,
            store_device: None,
            assertion: None,
            store_session: None,
        })
    }

    pub fn begin(&self) -> Result<Outcome, AuthError> {
        match self.password_step()? {
            (Outcome::TwoFactor(pending), true) => Ok(Outcome::TwoFactor(self.send_sms(pending)?)),
            (outcome, _) => Ok(outcome),
        }
    }

    pub fn send_sms(&self, pending: PendingTwoFactor) -> Result<PendingTwoFactor, AuthError> {
        let device = self
            .device
            .clone()
            .ok_or_else(|| AuthError::Unexpected(0, "the device state is missing".into()))?;
        let phone = gsa::send_sms(&self.http, &device, now_seconds(), &pending.identity_token)?;

        tracing::info!("two-factor code sent by SMS");
        Ok(PendingTwoFactor {
            sms: Some(phone),
            ..pending
        })
    }

    fn password_step(&self) -> Result<(Outcome, bool), AuthError> {
        let device = self
            .device
            .clone()
            .ok_or_else(|| AuthError::Unexpected(0, "the device state is missing".into()))?;
        let now = now_seconds();

        let complete = gsa::sign_in(&self.http, &self.email, &self.password, &device, now)?;
        let answer = complete.answer;
        let session = complete.session;
        let au = answer.au();
        let au = au.as_deref();

        if session.status_code == Some(409)
            || answer.hsc() == Some(409)
            || matches!(au, Some(gsa::AU_SMS | gsa::AU_DEVICE))
        {
            tracing::info!(?au, "two-factor verification needed");

            let adsid = session
                .adsid
                .clone()
                .ok_or_else(|| AuthError::Unexpected(200, "session without adsid".into()))?;
            let idms = session
                .gs_idms_token
                .clone()
                .ok_or_else(|| AuthError::Unexpected(200, "session without token".into()))?;
            let identity_token =
                base64::engine::general_purpose::STANDARD.encode(format!("{adsid}:{idms}"));
            let validate_url = gsa::bag_url(&self.http, &device, now, "validateCode")?;
            let sms_only = au == Some(gsa::AU_SMS);

            let pending = PendingTwoFactor {
                identity_token,
                validate_url,
                code_sent: !sms_only,
                sms: None,
            };

            return Ok((Outcome::TwoFactor(pending), sms_only));
        }

        let dsid = session
            .dsid
            .clone()
            .ok_or_else(|| AuthError::Unexpected(200, "session without dsid".into()))?;
        let pet = session
            .pet
            .clone()
            .ok_or_else(|| AuthError::Unexpected(200, "session without PET".into()))?;
        let guid = self
            .device
            .as_ref()
            .and_then(|device| device.guid.clone())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                self.store_device
                    .as_ref()
                    .and_then(|store| store.guid.clone())
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string().to_uppercase());

        let signed = self.finish(pet, dsid, guid, answer.string("fn"))?;
        Ok((Outcome::Done(signed), false))
    }

    fn finish(
        &self,
        pet: String,
        dsid: String,
        guid: String,
        display_name: Option<String>,
    ) -> Result<SignedIn, AuthError> {
        let device = self
            .device
            .clone()
            .ok_or_else(|| AuthError::Unexpected(0, "the device state is missing".into()))?;
        let assertion = self.assertion.clone().unwrap_or_default();
        let store_state = self.store_device.as_ref().unwrap_or(&device);
        let now = now_seconds();
        let store_jar = std::sync::Arc::new(crate::shim::cookie::Jar::default());
        let store_http = http::builder().cookie_provider(store_jar.clone()).build()?;
        let store_guid = store_state
            .guid
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| guid.clone());

        let store_windows = match token::windows_store_login(
            &store_http,
            &store_jar,
            &self.email,
            &store_guid,
            &pet,
            &dsid,
            &device,
            store_state,
            now,
        ) {
            Ok(mut windows) => {
                if windows.pet.is_none() {
                    windows.pet = Some(pet.clone());
                }

                if windows.apple_id.is_none() {
                    windows.apple_id = Some(self.email.clone());
                }
                Some(windows)
            }

            Err(error) => {
                tracing::warn!(%error, "Windows Store session not made at sign-in");
                None
            }
        };
        let (token, store, store_warning) = match token::pet_android_exchange_with_jar(
            &store_http,
            &store_jar,
            &self.email,
            &store_guid,
            &pet,
            &dsid,
            &assertion,
            &device,
            store_state,
            now,
        ) {
            Ok(login) => (login.token, Some(login.store), None),

            Err(pet_error) => {
                let pet_note = pet_error.to_string();
                match token::fast_exchange_with_jar(
                    &store_http,
                    &store_jar,
                    &self.email,
                    &guid,
                    &pet,
                    &dsid,
                    &assertion,
                    &device,
                    store_state,
                    now,
                ) {
                    Ok(login) => (login.token, Some(login.store), None),

                    Err(fast_error) => {
                        let fast_note = fast_error.to_string();
                        match self.store_session.clone() {
                            Some(session) => {
                                let token = token::media_from_store_credentials(
                                    &store_http,
                                    &store_jar,
                                    &session,
                                    &assertion,
                                    &device,
                                    store_state,
                                    now,
                                )
                                .map_err(|fallback_error| {
                                    AuthError::Unexpected(
                                        200,
                                        format!(
                                            "Store sign-in failed: pet={pet_note}; fast={fast_note}; saved session={fallback_error}"
                                        ),
                                    )
                                })?;
                                (
                                    token,
                                    Some(session),
                                    Some(format!(
                                        "Store sign-in failed, using the saved session: pet={pet_note}; fast={fast_note}"
                                    )),
                                )
                            }

                            None => {
                                return Err(AuthError::Unexpected(
                                    200,
                                    format!("login Store: pet={pet_note}; veloce={fast_note}"),
                                ));
                            }
                        }
                    }
                }
            }
        };
        let mut store = store;

        let store_windows =
            store_windows.or_else(|| store.clone().filter(|session| session.windows));

        if let Some(session) = store.as_mut() {
            if session.pet.is_none() {
                session.pet = Some(pet.clone());
            }

            if session.apple_id.is_none() {
                session.apple_id = Some(self.email.clone());
            }
        }
        Ok(SignedIn {
            media_user_token: token.token,
            storefront: token.storefront,
            display_name,
            store,
            store_windows,
            store_warning,
        })
    }

    pub fn verify(&self, pending: PendingTwoFactor, code: &str) -> Result<SignedIn, AuthError> {
        let device = self
            .device
            .clone()
            .ok_or_else(|| AuthError::Unexpected(0, "the device state is missing".into()))?;
        let now = now_seconds();

        match &pending.sms {
            Some(phone) => {
                gsa::submit_sms_code(
                    &self.http,
                    &device,
                    now,
                    &pending.identity_token,
                    phone,
                    code,
                )?;
            }

            None => {
                gsa::submit_code(
                    &self.http,
                    &device,
                    now,
                    &pending.validate_url,
                    &pending.identity_token,
                    code,
                )?;
            }
        }

        std::thread::sleep(Duration::from_secs(3));
        match self.password_step()?.0 {
            Outcome::Done(signed) => Ok(signed),
            Outcome::TwoFactor(_) => Err(AuthError::BadTwoFactorCode),
            Outcome::NeedsSetup(step) => Err(AuthError::AccountLocked(step)),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Outcome {
    TwoFactor(PendingTwoFactor),
    NeedsSetup(String),
    Done(SignedIn),
}

fn summary(body: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    value
        .pointer("/serviceErrors/0/message")
        .and_then(|v| v.as_str())
        .unwrap_or("verification needed")
        .to_string()
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
