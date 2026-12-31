#[allow(dead_code)]
use serde_json::json;

use crate::auth::{AuthError, srp};

pub const URL: &str = "https://gsa.apple.com/grandslam/GsService2";
pub const LOOKUP: &str = "https://gsa.apple.com/grandslam/GsService2/lookup";

const AGENT: &str = "AMPLibraryAgent/1.7 (Windows 10.0.26300 x64; x64) \
Chromium/158.0.4370.45 build/156 (dt:2)";

fn headers() -> crate::shim::header::HeaderMap {
    use crate::shim::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue, USER_AGENT};

    let mut headers = HeaderMap::new();

    headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/x-xml-plist"));
    headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
    headers.insert(USER_AGENT, HeaderValue::from_static(AGENT));
    headers.insert("X-Apple-Locale", HeaderValue::from_static("it_IT"));
    headers.insert(
        "X-Apple-I-TimeZone",
        HeaderValue::from_static("Europe/Rome"),
    );
    headers.insert(
        "X-Apple-I-Client-Time",
        HeaderValue::from_static("2026-01-01T00:00:00Z"),
    );
    headers
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn data(value: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(value)
}

fn frontend_refusal(status: u16, stage: &str, body: &str) -> AuthError {
    if crate::auth::http::transient(status) {
        tracing::warn!(stage, status, "Apple's server is unavailable");
        return AuthError::Unavailable(status);
    }

    if status == 403 {
        return AuthError::Unexpected(
            403,
            format!(
                "{stage}: Apple blocked the request before checking the account \
(new device or too many attempts in a row). Wait a few minutes and try again."
            ),
        );
    }
    AuthError::Unexpected(
        status,
        format!("{stage}: {}", crate::auth::http::excerpt(body)),
    )
}

pub fn bag_url(
    http: &crate::shim::Client,
    state: &crate::auth::adi::State,
    now: u64,
    key: &str,
) -> Result<String, AuthError> {
    let mut request = headers();

    anisette(&mut request, state, now);

    let (status, body) = send_with_retry(
        http,
        LOOKUP,
        |client| client.get(LOOKUP).headers(request.clone()),
        "bag",
    )?;

    if status != 200 {
        return Err(frontend_refusal(status, "bag", &body));
    }

    let answer = Answer::text(&body);
    answer
        .string(key)
        .ok_or_else(|| AuthError::Unexpected(200, format!("bag without {key}")))
}

const AUTH_PAGE: &str = "https://gsa.apple.com/auth";

const SMS_SEND: &str = "https://gsa.apple.com/auth/verify/phone";

const SMS_CODE: &str = "https://gsa.apple.com/auth/verify/phone/securitycode";

pub const AU_SMS: &str = "secondaryAuth";
pub const AU_DEVICE: &str = "trustedDeviceSecondaryAuth";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneNumber {
    pub id: u64,

    pub number: String,

    pub mode: String,
}

pub fn trusted_phones(page: &str) -> Vec<PhoneNumber> {
    let Some(list) = page
        .split_once("\"trustedPhoneNumbers\"")
        .and_then(|(_, rest)| rest.trim_start().strip_prefix(':'))
    else {
        return Vec::new();
    };
    let Some(Ok(serde_json::Value::Array(entries))) =
        serde_json::Deserializer::from_str(list).into_iter().next()
    else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let text = |key: &str| entry.get(key).and_then(|value| value.as_str());
            Some(PhoneNumber {
                id: entry.get("id")?.as_u64()?,
                number: text("numberWithDialCode")
                    .or_else(|| text("obfuscatedNumber"))
                    .unwrap_or_default()
                    .to_string(),
                mode: text("pushMode").unwrap_or("sms").to_string(),
            })
        })
        .collect()
}

fn second_factor_headers(
    state: &crate::auth::adi::State,
    now: u64,
    identity_token: &str,
) -> Result<crate::shim::header::HeaderMap, AuthError> {
    use crate::shim::header::{ACCEPT, CONTENT_TYPE, HeaderValue, USER_AGENT};

    let mut request = headers();

    anisette(&mut request, state, now);
    request.insert(
        "X-Apple-Identity-Token",
        HeaderValue::from_str(identity_token)
            .map_err(|_| AuthError::Unexpected(200, "identity token".into()))?,
    );
    request.insert(
        "X-Apple-App-Info",
        HeaderValue::from_static("com.apple.gs.xcode.auth"),
    );
    request.insert(USER_AGENT, HeaderValue::from_static("Xcode"));
    request.insert("X-Xcode-Version", HeaderValue::from_static("27.2 (27B52)"));
    request.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    request.insert(ACCEPT, HeaderValue::from_static("application/json"));
    Ok(request)
}

pub fn send_sms(
    http: &crate::shim::Client,
    state: &crate::auth::adi::State,
    now: u64,
    identity_token: &str,
) -> Result<PhoneNumber, AuthError> {
    let request = second_factor_headers(state, now, identity_token)?;
    let response = http.get(AUTH_PAGE).headers(request.clone()).send()?;
    let status = response.status().as_u16();
    let page = response.text()?;

    let phone = trusted_phones(&page).into_iter().next().unwrap_or_else(|| {
        tracing::warn!(status, "no trusted phone number in the answer");
        PhoneNumber {
            id: 1,
            number: String::new(),
            mode: "sms".to_string(),
        }
    });
    let body = json!({ "phoneNumber": { "id": phone.id }, "mode": phone.mode });
    let response = http
        .put(SMS_SEND)
        .headers(request)
        .body(body.to_string())
        .send()?;
    let status = response.status();

    if crate::auth::http::transient(status.as_u16()) {
        return Err(AuthError::Unavailable(status.as_u16()));
    }

    if !status.is_success() {
        let body = response.text().unwrap_or_default();

        return Err(AuthError::Unexpected(
            status.as_u16(),
            format!(
                "Apple did not send the SMS: {}",
                crate::auth::summary(&body)
            ),
        ));
    }
    Ok(phone)
}

pub fn submit_sms_code(
    http: &crate::shim::Client,
    state: &crate::auth::adi::State,
    now: u64,
    identity_token: &str,
    phone: &PhoneNumber,
    code: &str,
) -> Result<(), AuthError> {
    let request = second_factor_headers(state, now, identity_token)?;
    let body = json!({
        "phoneNumber": { "id": phone.id },
        "securityCode": { "code": code },
        "mode": phone.mode,
    });

    let response = http
        .post(SMS_CODE)
        .headers(request)
        .body(body.to_string())
        .send()?;
    let status = response.status();

    if status.is_success() {
        return Ok(());
    }

    if matches!(status.as_u16(), 400 | 401) {
        return Err(AuthError::BadTwoFactorCode);
    }

    if crate::auth::http::transient(status.as_u16()) {
        return Err(AuthError::Unavailable(status.as_u16()));
    }

    let body = response.text().unwrap_or_default();
    Err(AuthError::Unexpected(
        status.as_u16(),
        format!("code: {}", crate::auth::summary(&body)),
    ))
}

const NOT_NOW: i64 = -90010;

const OLD_CLIENT: i64 = -27952;

const LOCKED: i64 = -20209;

const NOT_NOW_PAUSES: [u64; 2] = [4, 10];

pub fn submit_code(
    http: &crate::shim::Client,
    state: &crate::auth::adi::State,
    now: u64,
    url: &str,
    identity_token: &str,
    code: &str,
) -> Result<(), AuthError> {
    let mut request = headers();

    anisette(&mut request, state, now);
    request.insert(
        "X-Apple-Identity-Token",
        crate::shim::header::HeaderValue::from_str(identity_token)
            .map_err(|_| AuthError::Unexpected(200, "identity token".into()))?,
    );
    request.insert(
        "X-Apple-App-Info",
        crate::shim::header::HeaderValue::from_static("com.apple.gs.xcode.auth"),
    );
    request.insert(
        crate::shim::header::USER_AGENT,
        crate::shim::header::HeaderValue::from_static("Xcode"),
    );
    request.insert(
        "X-Xcode-Version",
        crate::shim::header::HeaderValue::from_static("27.2 (27B52)"),
    );
    request.insert(
        "security-code",
        crate::shim::header::HeaderValue::from_str(code)
            .map_err(|_| AuthError::Unexpected(200, "code".into()))?,
    );
    request.insert(
        crate::shim::header::ACCEPT,
        crate::shim::header::HeaderValue::from_static("text/x-xml-plist"),
    );

    let response = http.get(url).headers(request).send()?;
    let status = response.status().as_u16();
    let body = response.text()?;

    if status != 200 {
        return Err(frontend_refusal(status, "code", &body));
    }

    let answer = Answer::text(&body);
    let verdict = answer.code().or_else(|| answer.hsc());

    if verdict.unwrap_or(0) != 0 {
        return Err(AuthError::Unexpected(
            200,
            format!("code not confirmed ({verdict:?})"),
        ));
    }
    Ok(())
}

pub fn session_from(
    answer: &Answer,
    session_key: &[u8],
) -> Result<crate::auth::session::Session, AuthError> {
    let blob = answer
        .bytes("spd")
        .ok_or_else(|| AuthError::Unexpected(200, "spd is missing".into()))?;
    crate::auth::session::open(&blob, session_key)
}

pub struct Complete {
    pub answer: Answer,
    pub session: crate::auth::session::Session,
}

fn send_with_retry(
    http: &crate::shim::Client,
    _url: &str,
    build: impl Fn(&crate::shim::Client) -> crate::shim::RequestBuilder,
    stage: &str,
) -> Result<(u16, String), AuthError> {
    let mut attempt = 0;
    loop {
        let response = build(http).send()?;
        let status = response.status().as_u16();
        let body = response.text()?;

        if !crate::auth::http::transient(status) {
            return Ok((status, body));
        }

        if attempt >= 3 {
            return Err(frontend_refusal(status, stage, &body));
        }

        let pause = std::time::Duration::from_secs(2u64.pow(attempt) * 3);

        std::thread::sleep(pause);
        attempt += 1;
    }
}

pub struct Cpd {
    pub client_time: String,
    pub md: String,
    pub md_lu: Option<String>,
    pub md_m: String,
    pub md_rinfo: Option<String>,
    pub locale: String,
    pub timezone: String,
    pub client_info: String,
    pub device_id: Option<String>,
}

fn cpd_plist(cpd: &Cpd) -> String {
    let mut out = String::from("<dict>");

    out.push_str(&format!(
        "<key>X-Apple-I-Client-Time</key><string>{}</string>",
        escape(&cpd.client_time)
    ));
    out.push_str(&format!(
        "<key>X-Apple-I-MD</key><string>{}</string>",
        escape(&cpd.md)
    ));

    if let Some(value) = &cpd.md_lu {
        out.push_str(&format!(
            "<key>X-Apple-I-MD-LU</key><string>{}</string>",
            escape(value)
        ));
    }

    out.push_str(&format!(
        "<key>X-Apple-I-MD-M</key><string>{}</string>",
        escape(&cpd.md_m)
    ));

    if let Some(value) = &cpd.md_rinfo {
        out.push_str(&format!(
            "<key>X-Apple-I-MD-RINFO</key><string>{}</string>",
            escape(value)
        ));
    }

    out.push_str(&format!(
        "<key>X-Apple-I-TimeZone</key><string>{}</string>",
        escape(&cpd.timezone)
    ));
    out.push_str(&format!(
        "<key>X-Apple-Locale</key><string>{}</string>",
        escape(&cpd.locale)
    ));
    out.push_str(&format!(
        "<key>X-MMe-Client-Info</key><string>{}</string>",
        escape(&cpd.client_info)
    ));

    if let Some(value) = &cpd.device_id {
        out.push_str(&format!(
            "<key>X-Mme-Device-Id</key><string>{}</string>",
            escape(value)
        ));
    }

    out.push_str(
        "<key>bootstrap</key><true/>\
<key>icscrec</key><true/>\
<key>pbe</key><false/>\
<key>prkgen</key><true/>\
<key>svct</key><string>iCloud</string>",
    );
    out.push_str("</dict>");
    out
}

pub fn init_body(email: &str, public: &[u8], cpd: &Cpd) -> String {
    envelope(&format!(
        "<key>A2k</key><data>{}</data>\
<key>cpd</key>{}\
<key>o</key><string>init</string>\
<key>ps</key><array><string>s2k</string><string>s2k_fo</string></array>\
<key>u</key><string>{}</string>",
        data(public),
        cpd_plist(cpd),
        escape(email)
    ))
}

pub fn complete_body(email: &str, proof: &[u8], challenge: &str, cpd: &Cpd) -> String {
    envelope(&format!(
        "<key>M1</key><data>{}</data>\
<key>c</key><string>{}</string>\
<key>cpd</key>{}\
<key>o</key><string>complete</string>\
<key>u</key><string>{}</string>",
        data(proof),
        escape(challenge),
        cpd_plist(cpd),
        escape(email)
    ))
}

fn envelope(request: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\"><dict>\
<key>Header</key><dict><key>Version</key><string>1.0.1</string></dict>\
<key>Request</key><dict>{request}</dict>\
</dict></plist>"
    )
}

pub struct Answer {
    body: String,
    #[allow(dead_code)]
    session_id: Option<String>,
    #[allow(dead_code)]
    scnt: Option<String>,
    status_code: Option<u16>,
}

impl Answer {
    #[allow(dead_code)]
    pub fn text(body: &str) -> Self {
        Self {
            body: body.to_string(),
            session_id: None,
            scnt: None,
            status_code: None,
        }
    }

    pub fn with_response(
        body: &str,
        headers: &crate::shim::header::HeaderMap,
        status: u16,
    ) -> Self {
        let read = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(|value| value.to_string())
        };
        Self {
            body: body.to_string(),
            session_id: read("x-apple-id-session-id"),
            scnt: read("scnt"),
            status_code: Some(status),
        }
    }

    #[allow(dead_code)]
    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    #[allow(dead_code)]
    pub fn scnt(&self) -> Option<&str> {
        self.scnt.as_deref()
    }

    #[allow(dead_code)]
    pub fn status_code(&self) -> Option<u16> {
        self.status_code
    }

    #[allow(dead_code)]
    pub fn au(&self) -> Option<String> {
        self.string("au")
    }

    pub fn hsc(&self) -> Option<i64> {
        let marker = "<key>hsc</key>";
        let rest = self.body.split(marker).nth(1)?;
        let start = rest.find("<integer>")? + 9;

        let end = rest[start..].find("</integer>")? + start;
        rest[start..end].trim().parse().ok()
    }

    #[allow(dead_code)]
    pub fn body(&self) -> &str {
        &self.body
    }

    fn raw(&self, key: &str) -> Option<&str> {
        let marker = format!("<key>{key}</key>");
        let rest = self.body.split(&marker).nth(1)?;
        let start = rest.find('<')?;

        let tail = &rest[start..];

        for (open, close) in [
            ("<string>", "</string>"),
            ("<data>", "</data>"),
            ("<integer>", "</integer>"),
        ] {
            if let Some(value) = tail.strip_prefix(open) {
                let end = value.find(close)?;

                return Some(&value[..end]);
            }
        }
        None
    }

    pub fn string(&self, key: &str) -> Option<String> {
        self.raw(key).map(|v| v.to_string())
    }

    pub fn integer(&self, key: &str) -> Option<u32> {
        self.raw(key)?.trim().parse().ok()
    }

    pub fn bytes(&self, key: &str) -> Option<Vec<u8>> {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(self.raw(key)?.trim())
            .ok()
    }

    pub fn code(&self) -> Option<i64> {
        let marker = "<key>Status</key>";
        let rest = self.body.split(marker).nth(1)?;
        let at = rest.find("<key>ec</key>")?;

        let tail = &rest[at + 13..];
        let start = tail.find("<integer>")? + 9;

        let end = tail[start..].find("</integer>")? + start;
        tail[start..end].trim().parse().ok()
    }

    pub fn message(&self) -> Option<String> {
        self.string("em")
    }

    fn refusal(&self, stage: &str) -> Option<AuthError> {
        let code = self.code().filter(|code| *code != 0)?;

        tracing::warn!(stage, code, message = ?self.message(), "GrandSlam refused");
        Some(match code {
            -20101 | -20970 | -22406 => AuthError::BadCredentials,
            NOT_NOW => AuthError::BusyAuth(code),
            LOCKED => AuthError::AccountLocked(format!(
                "{} (ec={code})",
                self.message().unwrap_or_else(|| "no reason given".into())
            )),
            OLD_CLIENT => AuthError::OldClient(format!(
                "{stage} refused: {} (ec={code})",
                self.message().unwrap_or_else(|| "no reason given".into())
            )),
            _ => AuthError::Unexpected(
                200,
                format!(
                    "{stage} refused: {} (ec={code})",
                    self.message().unwrap_or_else(|| "no reason given".into())
                ),
            ),
        })
    }

    #[allow(dead_code)]
    pub fn json(&self) -> serde_json::Value {
        json!({ "body": self.body })
    }
}

fn anisette(
    headers: &mut crate::shim::header::HeaderMap,
    state: &crate::auth::adi::State,
    now: u64,
) {
    use crate::shim::header::HeaderValue;

    if let Ok(value) = crate::auth::adi::otp_header(state, now) {
        if let Ok(value) = HeaderValue::from_str(&value) {
            headers.insert("X-Apple-I-MD", value);
        }
    }

    if let Ok(value) = HeaderValue::from_str(&crate::auth::adi::machine_header(state)) {
        headers.insert("X-Apple-I-MD-M", value);
    }

    let routing = state
        .routing_info
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("84215040");

    if let Ok(value) = HeaderValue::from_str(routing) {
        headers.insert("X-Apple-I-MD-RINFO", value);
    }

    if let Some(value) = state
        .local_user_hash
        .as_deref()
        .filter(|v| !v.is_empty())
        .and_then(|v| HeaderValue::from_str(v).ok())
    {
        headers.insert("X-Apple-I-MD-LU", value);
    }

    if let Some(value) = state
        .device_id
        .as_deref()
        .and_then(|v| HeaderValue::from_str(v).ok())
    {
        headers.insert("X-Mme-Device-Id", value);
    }

    let (client_info, app_name) = match state.secondary.len() {
        208 => (
            "<PC> <Windows;6.2(0,0);9200> <com.apple.AuthKitWin/1 (com.apple.iCloud/1)>",
            "Setup",
        ),
        _ => (
            "<Pixel 8> <Android;14;UQ1A.240205.004> \
<com.apple.AuthKit/1 (com.apple.android.music/4.9.6)>",
            "Music",
        ),
    };

    headers.insert("X-MMe-Client-Info", HeaderValue::from_static(client_info));
    headers.insert(
        "X-Apple-Client-App-Name",
        HeaderValue::from_static(app_name),
    );

    let agent = match state.secondary.len() {
        208 => "iCloud/7.4",
        _ => "AppleMusic/4.9.6",
    };

    headers.insert(
        crate::shim::header::USER_AGENT,
        HeaderValue::from_static(agent),
    );
    headers.insert("X-Apple-I-TimeZone", HeaderValue::from_static("UTC"));
    headers.insert("X-Apple-Locale", HeaderValue::from_static("en_US"));

    if let Ok(value) = HeaderValue::from_str(&utc_stamp(now)) {
        headers.insert("X-Apple-I-Client-Time", value);
    }
}

fn utc_stamp(seconds: u64) -> String {
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        (rest % 3600) / 60,
        rest % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;

    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;

    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;

    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

pub fn sign_in(
    http: &crate::shim::Client,
    email: &str,
    password: &str,
    state: &crate::auth::adi::State,
    now: u64,
) -> Result<Complete, AuthError> {
    asked_until_answered(
        state.secondary.len() == 208,
        |seconds| std::thread::sleep(std::time::Duration::from_secs(seconds)),
        |newer| exchange(http, email, password, state, now, newer),
    )
}

fn asked_until_answered<T>(
    has_a_newer_identity: bool,
    pause: impl Fn(u64),
    mut ask: impl FnMut(bool) -> Result<T, AuthError>,
) -> Result<T, AuthError> {
    let mut pauses = NOT_NOW_PAUSES.iter();
    let mut newer = false;
    loop {
        match ask(newer) {
            Err(AuthError::OldClient(_)) if !newer && has_a_newer_identity => {
                tracing::warn!("GrandSlam wants a newer client; asking again as one");
                newer = true;
            }

            Err(AuthError::OldClient(reason)) if newer => {
                return Err(AuthError::OldClient(format!(
                    "{reason}, also as the newer client"
                )));
            }

            Err(error @ (AuthError::BusyAuth(_) | AuthError::Unavailable(_))) => {
                let Some(&seconds) = pauses.next() else {
                    return Err(error);
                };

                if matches!(error, AuthError::Unavailable(_)) && has_a_newer_identity {
                    newer = !newer;
                }

                tracing::warn!(%error, seconds, newer, "GrandSlam cannot sign in right now; starting over");
                pause(seconds);
            }

            outcome => return outcome,
        }
    }
}

const NEWER_CLIENT_INFO: &str =
    "<PC> <Windows;6.2(0,0);9200> <com.apple.AuthKit/1 (com.apple.iTunes/12.12.4.1)>";
const NEWER_AGENT: &str = "akd/1.0 CFNetwork/808.1.4";

fn present_as_newer(headers: &mut crate::shim::header::HeaderMap) {
    use crate::shim::header::{HeaderValue, USER_AGENT};

    headers.insert(
        "X-MMe-Client-Info",
        HeaderValue::from_static(NEWER_CLIENT_INFO),
    );
    headers.insert(USER_AGENT, HeaderValue::from_static(NEWER_AGENT));
}

fn exchange(
    http: &crate::shim::Client,
    email: &str,
    password: &str,
    state: &crate::auth::adi::State,
    now: u64,
    newer: bool,
) -> Result<Complete, AuthError> {
    let client = srp::Client::new(email, password);
    let public = client.public_minimal();

    let mut attempt = 0u32;

    loop {
        let mut lookup_headers = headers();

        anisette(&mut lookup_headers, state, now);

        if newer {
            present_as_newer(&mut lookup_headers);
        }

        let lookup = http.get(LOOKUP).headers(lookup_headers).send()?;
        let lookup_status = lookup.status().as_u16();

        if lookup_status == 200 {
            break;
        }

        let body = lookup.text().unwrap_or_default();

        if matches!(lookup_status, 502..=504) && attempt < 4 {
            attempt += 1;
            tracing::warn!(
                lookup_status,
                attempt,
                "GrandSlam lookup unavailable; retrying"
            );
            std::thread::sleep(std::time::Duration::from_secs(1 << attempt));
            continue;
        }

        return Err(frontend_refusal(lookup_status, "lookup", &body));
    }

    let mut cpd = Cpd {
        client_time: utc_stamp(now),
        md: crate::auth::adi::otp_header(state, now).unwrap_or_default(),
        md_lu: state.local_user_hash.clone().filter(|v| !v.is_empty()),
        md_m: crate::auth::adi::machine_header(state),
        md_rinfo: Some(
            state
                .routing_info
                .clone()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "84215040".into()),
        ),
        locale: "en_US".into(),
        timezone: "UTC".into(),
        client_info: match state.secondary.len() {
            208 => "<PC> <Windows;6.2(0,0);9200> <com.apple.AuthKitWin/1 (com.apple.iCloud/1)>",

            _ => {
                "<Pixel 8> <Android;14;UQ1A.240205.004> \
<com.apple.AuthKit/1 (com.apple.android.music/4.9.6)>"
            }
        }
        .to_string(),
        device_id: state.device_id.clone().filter(|v| !v.is_empty()),
    };

    let mut first = headers();

    anisette(&mut first, state, now);

    if newer {
        cpd.client_info = NEWER_CLIENT_INFO.to_string();
        present_as_newer(&mut first);
    }

    let init_text = init_body(email, &public, &cpd);
    let response = http
        .post(URL)
        .headers(first.clone())
        .body(init_text)
        .send()?;
    let status = response.status().as_u16();
    let body = response.text()?;

    if status != 200 {
        return Err(frontend_refusal(status, "init", &body));
    }

    let init = Answer::with_response(&body, &first, status);

    if let Some(error) = init.refusal("init") {
        return Err(error);
    }

    let iterations = init
        .integer("i")
        .ok_or_else(|| AuthError::Unexpected(200, "i".into()))?;
    let salt = init
        .bytes("s")
        .ok_or_else(|| AuthError::Unexpected(200, "s".into()))?;
    let server = init
        .bytes("B")
        .ok_or_else(|| AuthError::Unexpected(200, "B".into()))?;
    let protocol = init.string("sp").unwrap_or_else(|| "s2k".into());
    let challenge = init.string("c").unwrap_or_default();

    let proof = client.proof(&salt, &server, iterations, &protocol, Some(&challenge))?;

    let mut second = headers();

    anisette(&mut second, state, now);

    if newer {
        present_as_newer(&mut second);
    }

    let complete_text = complete_body(email, &proof.client_proof_bytes(), &challenge, &cpd);
    let response = http.post(URL).headers(second).body(complete_text).send()?;
    let status = response.status().as_u16();
    let body = response.text()?;

    let answer = Answer::with_response(&body, &Default::default(), status);

    if status == 409 {
        tracing::info!(au = ?answer.au(), "GSA asks for two-factor verification");

        let session = session_from(&answer, &proof.session_key)?;

        return Ok(Complete { answer, session });
    }

    if status != 200 {
        return Err(frontend_refusal(status, "complete", &body));
    }

    if answer.bytes("spd").is_none() {
        if let Some(error) = answer.refusal("complete") {
            return Err(error);
        }
    }

    let session = session_from(&answer, &proof.session_key)?;
    Ok(Complete { answer, session })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_is_down_is_not_shown_as_a_web_page() {
        let page = "<html>\r\n<head><title>503 Service Temporarily Unavailable</title>";

        for status in [429, 500, 502, 503, 504] {
            let error = frontend_refusal(status, "lookup", page);

            assert!(
                matches!(error, AuthError::Unavailable(code) if code == status),
                "{error:?}"
            );
        }

        let error = frontend_refusal(404, "lookup", page).to_string();

        assert!(error.contains("404") && !error.contains('<'), "{error}");

        let error = frontend_refusal(400, "lookup", "no such thing").to_string();

        assert!(error.contains("no such thing"), "{error}");
    }

    #[test]
    fn an_exchange_that_finds_the_server_down_starts_over_as_the_other_client() {
        let mut asked = Vec::new();

        let answer = asked_until_answered(
            true,
            |_| {},
            |newer| {
                asked.push(newer);

                if newer {
                    Ok("signed in")
                } else {
                    Err(AuthError::Unavailable(503))
                }
            },
        );

        assert_eq!(answer.expect("answered"), "signed in");
        assert_eq!(asked, [false, true]);
    }

    #[test]
    fn a_server_down_for_every_exchange_is_reported_in_the_end() {
        let mut asked = Vec::new();

        let answer: Result<(), _> = asked_until_answered(
            false,
            |_| {},
            |newer| {
                asked.push(newer);
                Err(AuthError::Unavailable(503))
            },
        );

        assert!(matches!(answer, Err(AuthError::Unavailable(503))));
        assert_eq!(asked, [false; 3]);
    }

    #[test]
    fn a_refusal_says_why() {
        let answer = |code: i64| {
            Answer::text(&format!(
                "<key>Status</key><dict><key>ec</key><integer>{code}</integer>\
<key>em</key><string>Locked.</string></dict>"
            ))
        };

        assert!(answer(0).refusal("complete").is_none());
        assert!(matches!(
            answer(-22406).refusal("complete"),
            Some(AuthError::BadCredentials)
        ));
        assert!(matches!(
            answer(-20970).refusal("complete"),
            Some(AuthError::BadCredentials)
        ));
        assert!(matches!(
            answer(-90010).refusal("init"),
            Some(AuthError::BusyAuth(-90010))
        ));
        assert!(matches!(
            answer(-27952).refusal("complete"),
            Some(AuthError::OldClient(_))
        ));
        assert!(matches!(
            answer(-20209).refusal("complete"),
            Some(AuthError::AccountLocked(_))
        ));

        let other = answer(-1).refusal("complete").expect("refused");

        assert!(other.to_string().contains("Locked. (ec=-1)"), "{other}");
    }

    #[test]
    fn trusted_numbers_are_read_from_json_and_from_the_page() {
        let json = r#"{"trustedPhoneNumbers":[
            {"numberWithDialCode":"+39 ••• ••• ••42","pushMode":"sms","id":2},
            {"obfuscatedNumber":"••• 07","id":3}],"securityCode":{"length":6}}"#;
        let phones = trusted_phones(json);

        assert_eq!(phones.len(), 2);
        assert_eq!((phones[0].id, phones[0].mode.as_str()), (2, "sms"));
        assert_eq!(phones[0].number, "+39 ••• ••• ••42");
        assert_eq!(phones[1].number, "••• 07");

        let page = format!(
            r#"<script class="boot_args">{{"direct":{{"phoneNumberVerification":{json}}}}}</script>"#
        );

        assert_eq!(trusted_phones(&page), phones);
        assert!(trusted_phones("<html></html>").is_empty());
    }
}
