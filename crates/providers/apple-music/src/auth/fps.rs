use std::{
    collections::BTreeSet,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use base64::Engine as _;
use serde_json::json;

use crate::auth::{AuthError, adi, sap, store::StoreSession};

const FPS_URL: &str = "https://play.itunes.apple.com/WebObjects/MZPlay.woa/music/fps";
const FPS_CERT_URL: &str = "https://s.mzstatic.com/skdtool_2021_certbundle.bin";
const SAP_CERT_URL: &str = "https://s.mzstatic.com/sap/setupCert.plist";
const SAP_SETUP_URL: &str = "https://fpinit.itunes.apple.com/v1/signSapSetup";
const DEFAULT_AGENT: &str = "Music/6.0 Android/14 model/Pixel 8 Pro build/UQ1A.240205.004 (dt:66)";

pub fn fetch_certificate(http: &crate::shim::Client) -> Result<Vec<u8>, AuthError> {
    let response = http.get(FPS_CERT_URL).send()?;
    let status = response.status().as_u16();

    if status != 200 {
        return Err(AuthError::Unexpected(status, "FPS certificate".to_string()));
    }

    let bytes = response.bytes()?;

    if bytes.is_empty() {
        return Err(AuthError::Unexpected(
            200,
            "empty FPS certificate".to_string(),
        ));
    }
    Ok(bytes.to_vec())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentKey {
    pub key: [u8; 16],
    pub iv: [u8; 16],
}

impl ContentKey {
    pub fn redacted(&self) -> String {
        let key: String = self
            .key
            .iter()
            .take(4)
            .map(|b| format!("{b:02x}"))
            .collect();
        format!("key={key}… iv={}…", self.iv[0])
    }
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

const NO_OFFLINE_SLOT: i64 = -1004;

fn reply_status(reply: &serde_json::Value) -> i64 {
    reply
        .get("status")
        .and_then(|value| value.as_i64())
        .unwrap_or(0)
}

static WITHOUT_SLOT: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

pub fn is_throttled(status: u16) -> bool {
    matches!(status, 429 | 503)
}

pub fn retry_after(headers: &crate::shim::header::HeaderMap) -> Option<Duration> {
    let value = headers
        .get(crate::shim::header::RETRY_AFTER)?
        .to_str()
        .ok()?;
    value.trim().parse().ok().map(Duration::from_secs)
}

fn offline_then_online<T>(
    without_slot: &Mutex<BTreeSet<String>>,
    account: &str,
    mut attempt: impl FnMut(bool) -> Result<(serde_json::Value, T), AuthError>,
) -> Result<(serde_json::Value, T), AuthError> {
    let known = || without_slot.lock().unwrap_or_else(PoisonError::into_inner);

    if known().contains(account) {
        let online = attempt(false)?;

        if reply_status(&online.0) == NO_OFFLINE_SLOT {
            known().remove(account);
        }

        return Ok(online);
    }

    let first = attempt(true)?;

    if reply_status(&first.0) != NO_OFFLINE_SLOT {
        return Ok(first);
    }

    tracing::info!("no offline slot for this account, asking for an online key");

    let online = attempt(false)?;

    if reply_status(&online.0) == 0 {
        known().insert(account.to_owned());
    }
    Ok(online)
}

pub fn fetch_content_key(
    http: &crate::shim::Client,
    store_state: &adi::State,
    windows_device: Option<&adi::State>,
    session: &StoreSession,
    cert_der: &[u8],
    adam_id: &str,
    key_uri: &str,
) -> Result<ContentKey, AuthError> {
    let now = now_seconds();
    let windows = session.windows;
    let windows_state = if windows {
        Some(windows_device.ok_or_else(|| {
            AuthError::Unexpected(200, "FPS: the Windows ADI state is missing".into())
        })?)
    } else {
        None
    };
    let agent = if windows {
        crate::auth::token::WINDOWS_AGENT.to_string()
    } else {
        store_state
            .user_agent
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_AGENT.to_string())
    };

    let sap_session = if windows {
        None
    } else {
        let sap_headers = vec![
            ("User-Agent".to_string(), agent.clone()),
            ("Accept-Language".to_string(), "en-US".to_string()),
        ];
        Some(sap::open_platform(
            http,
            SAP_CERT_URL,
            SAP_SETUP_URL,
            sap::Platform::Android,
            &sap_headers,
        )?)
    };

    let fps_guid = store_state
        .guid
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or(&session.guid);
    let attempt = |offline: bool| -> Result<
        (serde_json::Value, crate::fps::generator::SpcMaterials),
        AuthError,
    > {
        let (agent, sap_session) = (&agent, &sap_session);
        {
            let mut rng = crate::fps::rng::OsRng;

            let materials =
                crate::fps::generator::build_spc(cert_der, key_uri, &Default::default(), &mut rng)
                    .map_err(fps_error)?;
            let spc = base64::engine::general_purpose::STANDARD.encode(&materials.spc);
            let mut payload = json!({
                "guid": fps_guid,
                "adamId": adam_id,
                "spc": spc,
                "keyUri": key_uri,
            });

            if offline {
                payload["offline"] = "true".into();
            }

            let body = serde_json::to_vec(&payload)
                .map_err(|error| AuthError::Unexpected(200, format!("FPS payload: {error}")))?;
            let signature = match sap_session {
                Some(session) => Some(session.sign(&body)?),
                None => None,
            };

            let mut request = http
                .post(FPS_URL)
                .header("Content-Type", "application/json")
                .header("Accept-Language", "en-US")
                .header("X-Apple-Store-Front", &session.storefront)
                .header("X-Dsid", &session.dsid)
                .header("X-Token", &session.password_token)
                .header("User-Agent", agent.as_str())
                .header("X-Apple-AMD", adi::otp_header(store_state, now)?)
                .header("X-Apple-AMD-M", adi::machine_header(store_state));

            if let Some(state) = windows_state {
                request = request
                    .header("X-Apple-I-MD", adi::otp_header(state, now)?)
                    .header("X-Apple-I-MD-M", adi::machine_header(state))
                    .header("X-Apple-Tz", "28800")
                    .header("Cache-Control", "no-cache");

                if let Some(rinfo) = state
                    .routing_info
                    .as_deref()
                    .filter(|value| !value.is_empty())
                {
                    request = request.header("X-Apple-I-MD-RINFO", rinfo);
                }
            }

            if let Some(signature) = signature {
                request = request.header(
                    "X-Apple-ActionSignature",
                    base64::engine::general_purpose::STANDARD.encode(&signature),
                );
            }

            if let Some(cookie) = session.cookie.as_deref().filter(|value| !value.is_empty()) {
                request = request.header("Cookie", cookie);
            }

            let response = request.body(body).send()?;
            let status = response.status().as_u16();

            if is_throttled(status) {
                return Err(AuthError::Throttled {
                    status,
                    retry_after: retry_after(response.headers()),
                });
            }

            let text = response.text()?;

            if status != 200 {
                return Err(AuthError::Unexpected(
                    status,
                    format!("FPS: {}", text.chars().take(200).collect::<String>()),
                ));
            }

            let reply: serde_json::Value = serde_json::from_str(&text)
                .map_err(|error| AuthError::Unexpected(200, format!("FPS JSON: {error}")))?;
            Ok((reply, materials))
        }
    };
    let (reply, materials) = offline_then_online(&WITHOUT_SLOT, &session.dsid, attempt)?;
    let rejection = reply_status(&reply);

    if rejection != 0 {
        let code = reply.get("errorCode").map(|value| value.to_string());
        let code = code.as_deref().unwrap_or("-");

        tracing::warn!(
            adam_id,
            key_uri,
            rejection,
            code,
            "the store refused the key"
        );

        let message = format!("status={rejection} errorCode={code}");

        return Err(if rejection == NO_OFFLINE_SLOT {
            AuthError::KeyRefused(message)
        } else {
            AuthError::Unexpected(200, format!("FPS refused the SPC: {message}"))
        });
    }

    let ckc = reply
        .get("ckc")
        .and_then(|value| value.as_str())
        .ok_or_else(|| AuthError::Unexpected(200, "FPS without CKC".into()))?;
    let blob = base64::engine::general_purpose::STANDARD
        .decode(ckc.trim())
        .map_err(|error| AuthError::Unexpected(200, format!("CKC base64: {error}")))?;
    let message = crate::fps::ckc::parse_ckc(&blob).map_err(fps_error)?;
    let key = crate::fps::ckc::unwrap_ckc(
        &message,
        &materials.r1,
        &materials.anti_replay_seed,
        &materials.sk,
    )
    .map_err(fps_error)?;
    Ok(ContentKey {
        key: key.key,
        iv: key.iv,
    })
}

fn fps_error(error: crate::fps::FpsError) -> AuthError {
    AuthError::Unexpected(200, format!("FairPlay: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(statuses: &[i64]) -> (Vec<bool>, i64) {
        ask_again(&Mutex::default(), statuses)
    }

    fn ask_again(known: &Mutex<BTreeSet<String>>, statuses: &[i64]) -> (Vec<bool>, i64) {
        let mut asked = Vec::new();

        let (reply, ()) = offline_then_online(known, "me", |offline| {
            let status = statuses[asked.len()];

            asked.push(offline);
            Ok((json!({ "status": status }), ()))
        })
        .expect("reply");
        (asked, reply_status(&reply))
    }

    #[test]
    fn an_account_without_offline_slots_is_asked_again_for_an_online_key() {
        assert_eq!(ask(&[-1004, 0]), (vec![true, false], 0));
    }

    #[test]
    fn an_account_without_offline_slots_is_not_asked_twice_for_every_song() {
        let known = Mutex::default();

        assert_eq!(ask_again(&known, &[-1004, 0]).0, [true, false]);
        assert_eq!(ask_again(&known, &[0]), (vec![false], 0));

        assert_eq!(ask_again(&known, &[-1004]), (vec![false], -1004));
        assert_eq!(ask_again(&known, &[0]), (vec![true], 0));
    }

    #[test]
    fn the_wait_asked_by_the_service_is_read() {
        let mut headers = crate::shim::header::HeaderMap::new();

        assert_eq!(retry_after(&headers), None);

        headers.insert("retry-after", "120".parse().expect("header"));

        assert_eq!(retry_after(&headers), Some(Duration::from_secs(120)));
    }

    #[test]
    fn an_accepted_request_is_sent_once() {
        assert_eq!(ask(&[0]), (vec![true], 0));
    }

    #[test]
    fn another_refusal_is_not_retried() {
        assert_eq!(ask(&[-1002]), (vec![true], -1002));
    }

    #[test]
    fn a_second_refusal_is_final() {
        assert_eq!(ask(&[-1004, -1004]), (vec![true, false], -1004));
    }
}
