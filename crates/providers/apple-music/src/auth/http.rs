use crate::{
    auth::AuthError,
    shim::{
        Certificate, Client, ClientBuilder,
        header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue, ORIGIN, REFERER, USER_AGENT},
    },
};

pub const SIGNIN_INIT: &str = "https://idmsa.apple.com/appleauth/auth/signin/init";
pub const SIGNIN_COMPLETE: &str = "https://idmsa.apple.com/appleauth/auth/signin/complete";
pub const VERIFY_CODE: &str =
    "https://idmsa.apple.com/appleauth/auth/verify/trusteddevice/securitycode";

const OAUTH_CLIENT: &str = "d0e2e4b7-9d1f-4f1d-9a3a-1f8d0c4b9e11";

const WIDGET_KEY: &str = "d39ba9916b7251055b22c7f910e2ea796ee65e98b2ddecea8f5dde8d9d1a815d";

const USER_AGENT_VALUE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

fn client_info() -> String {
    let fingerprint = format!(
        "{USER_AGENT_VALUE}|{}$$$|{}$$$|{}$$$|{}$$$|{}$$$|{}$$$|{}         |",
        "it-IT", "1920x1080", "Europe/Rome", "1.1", "false", "false", "true"
    );
    serde_json::json!({
        "U": USER_AGENT_VALUE,
        "L": "it-IT",
        "Z": "GMT+01:00",
        "V": "1.1",
        "F": fingerprint,
    })
    .to_string()
}

pub(crate) fn transient(status: u16) -> bool {
    matches!(status, 429 | 500 | 502..=504)
}

pub(crate) fn excerpt(body: &str) -> String {
    let start = body.trim_start().to_ascii_lowercase();

    if start.starts_with("<html") || start.starts_with("<!doctype html") {
        return String::new();
    }
    body.chars()
        .take(160)
        .collect::<String>()
        .replace('\n', " ")
}

const APPLE_ROOTS: [&[u8]; 2] = [
    include_bytes!("apple-root-ca.pem"),
    include_bytes!("apple-root-ca-g3.pem"),
];

pub fn builder() -> ClientBuilder {
    APPLE_ROOTS.iter().fold(Client::builder(), |client, root| {
        let root = Certificate::from_pem(root).expect("Apple's root certificate");
        client.add_root_certificate(root)
    })
}

pub fn client_with_jar() -> Result<(Client, std::sync::Arc<crate::shim::cookie::Jar>), AuthError> {
    let jar = std::sync::Arc::new(crate::shim::cookie::Jar::default());
    let client = builder()
        .user_agent(USER_AGENT_VALUE)
        .cookie_provider(jar.clone())
        .pool_max_idle_per_host(0)
        .build()
        .map_err(|error| AuthError::Transport(error.to_string()))?;
    Ok((client, jar))
}

pub fn client() -> Result<Client, AuthError> {
    let jar = std::sync::Arc::new(crate::shim::cookie::Jar::default());
    builder()
        .user_agent(USER_AGENT_VALUE)
        .cookie_provider(jar)
        .build()
        .map_err(|error| AuthError::Transport(error.to_string()))
}

pub fn headers() -> Result<HeaderMap, AuthError> {
    let mut headers = HeaderMap::new();

    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
    );
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));
    headers.insert(ORIGIN, HeaderValue::from_static("https://music.apple.com"));
    headers.insert(
        REFERER,
        HeaderValue::from_static("https://music.apple.com/"),
    );
    headers.insert(
        "X-Requested-With",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    headers.insert(
        "X-Apple-OAuth-Client-Id",
        HeaderValue::from_static(OAUTH_CLIENT),
    );
    headers.insert(
        "X-Apple-OAuth-Client-Type",
        HeaderValue::from_static("firstPartyAuth"),
    );
    headers.insert("X-Apple-Widget-Key", HeaderValue::from_static(WIDGET_KEY));
    headers.insert(
        "X-Apple-OAuth-Redirect-URI",
        HeaderValue::from_static("https://music.apple.com"),
    );
    headers.insert(
        "X-Apple-OAuth-Response-Type",
        HeaderValue::from_static("code"),
    );
    headers.insert(
        "X-Apple-OAuth-Response-Mode",
        HeaderValue::from_static("web_message"),
    );
    headers.insert(
        "X-Apple-I-FD-Client-Info",
        HeaderValue::from_str(&client_info())
            .map_err(|error| AuthError::Transport(error.to_string()))?,
    );
    headers.insert("X-Apple-Locale", HeaderValue::from_static("it_IT"));
    Ok(headers)
}
