use std::{io::Cursor, path::Path, sync::Arc, time::Duration};

use base64::Engine as _;
use plist::{Dictionary, Value};
use rand::RngCore as _;
use sha1::Sha1;
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::{
    auth::{
        AuthError,
        adi_provisioning::{
            BodyEntropy, GrandSlamProvisioningSession, PROFILE_GRANDSLAM, PROFILE_STORE,
            StoreProvisioningSession,
        },
        identity::DeviceIdentity,
        token::utc_stamp,
    },
    shim::{
        Client, Method,
        header::{HeaderMap, HeaderName, HeaderValue},
    },
};

const GSA_LOOKUP: &str = "https://gsa.apple.com/grandslam/GsService2/lookup";
const STORE_BAG_URL: &str = "https://init.itunes.apple.com/bag.xml?ix=6";
const DEFAULT_STOREFRONT: &str = "143441-1,29";
const STORE_LOCALE: &str = "en_US";
const STORE_ACCEPT_LANGUAGE: &str = "en-US";
const STORE_TIMEZONE: &str = "America/New_York";
const STORE_CONTROL_AGENT: &str = "AppleMusic/6.0";
const WINDOWS_AGENT: &str = "iCloud/7.4";
const WINDOWS_CLIENT_INFO: &str =
    "<PC> <Windows;6.2(0,0);9200> <com.apple.AuthKitWin/1 (com.apple.iCloud/1)>";
const WINDOWS_APP_NAME: &str = "Setup";

#[derive(Clone, Debug, Default)]
pub struct ProvisioningReport {
    pub windows_provisioned: bool,
    pub store_provisioned: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct DeviceProfile {
    pub(crate) android_id: String,
    pub(crate) device_id: String,
    pub(crate) store_guid: String,
    pub(crate) guid: String,
    pub(crate) storefront: String,
    pub(crate) local_user_hash: String,
    pub(crate) routing_info: String,
    pub(crate) platform_name: String,
    pub(crate) user_agent: String,
    pub(crate) state: crate::auth::adi_provisioning::StateBody,
}

fn err(message: impl Into<String>) -> AuthError {
    AuthError::Unexpected(200, format!("provisioning ADI: {}", message.into()))
}

fn io_err(what: &str, error: std::io::Error) -> AuthError {
    AuthError::Unexpected(0, format!("{what}: {error}"))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut hasher = Sha1::new();

    hasher.update(data);
    hasher.finalize().into()
}

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();

    hasher.update(data);
    hasher.finalize().into()
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];

    rand::thread_rng().fill_bytes(&mut bytes);
    bytes
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn windows_machine_guid(hardware: &[u8; 20]) -> String {
    let raw = sha256(hardware);
    (0..7)
        .map(|index| hex(&raw[index * 4..index * 4 + 4]).to_ascii_uppercase())
        .collect::<Vec<_>>()
        .join(".")
}

fn put_header(
    map: &mut HeaderMap,
    name: &'static str,
    value: impl Into<String>,
) -> Result<(), AuthError> {
    let value = value.into();
    let name = HeaderName::from_static(name);
    let value =
        HeaderValue::from_str(&value).map_err(|error| err(format!("header {name}: {error}")))?;

    map.insert(name, value);
    Ok(())
}

fn windows_headers(
    device_id: &str,
    local_user_hash: &str,
    now: u64,
) -> Result<HeaderMap, AuthError> {
    let mut headers = HeaderMap::new();

    put_header(&mut headers, "user-agent", WINDOWS_AGENT)?;
    put_header(
        &mut headers,
        "content-type",
        "application/x-www-form-urlencoded",
    )?;
    put_header(&mut headers, "x-mme-device-id", device_id)?;
    put_header(&mut headers, "x-apple-i-md-lu", local_user_hash)?;
    put_header(&mut headers, "x-mme-client-info", WINDOWS_CLIENT_INFO)?;
    put_header(&mut headers, "x-apple-client-app-name", WINDOWS_APP_NAME)?;
    put_header(&mut headers, "x-apple-i-client-time", utc_stamp(now))?;
    put_header(&mut headers, "x-apple-i-timezone", "UTC")?;
    put_header(&mut headers, "x-apple-locale", "en_US")?;
    Ok(headers)
}

fn store_control_headers(
    device_id: &str,
    local_user_hash: &str,
    client_info: &str,
    now: u64,
) -> Result<HeaderMap, AuthError> {
    let mut headers = HeaderMap::new();

    put_header(&mut headers, "user-agent", STORE_CONTROL_AGENT)?;
    put_header(
        &mut headers,
        "content-type",
        "application/x-www-form-urlencoded",
    )?;
    put_header(&mut headers, "x-mme-device-id", device_id)?;
    put_header(&mut headers, "x-apple-i-md-lu", local_user_hash)?;
    put_header(&mut headers, "x-apple-client-app-name", "Music")?;
    put_header(&mut headers, "x-apple-i-client-time", utc_stamp(now))?;
    put_header(&mut headers, "x-apple-i-timezone", STORE_TIMEZONE)?;
    put_header(&mut headers, "x-apple-locale", STORE_LOCALE)?;
    put_header(&mut headers, "x-mme-client-info", client_info)?;
    Ok(headers)
}

fn store_adi_headers(agent: &str) -> Result<HeaderMap, AuthError> {
    let mut headers = HeaderMap::new();

    put_header(&mut headers, "user-agent", agent)?;
    put_header(&mut headers, "content-type", "application/x-apple-plist")?;
    put_header(&mut headers, "accept-language", STORE_ACCEPT_LANGUAGE)?;
    Ok(headers)
}

fn parse_plist(body: &[u8]) -> Result<Value, AuthError> {
    Value::from_reader(Cursor::new(body))
        .map_err(|error| err(format!("Apple's answer is not a plist: {error}")))
}

fn to_xml(value: &Value) -> Result<Vec<u8>, AuthError> {
    let mut body = Vec::new();

    value
        .to_writer_xml(&mut body)
        .map_err(|error| err(format!("writing the plist: {error}")))?;
    Ok(body)
}

fn empty_provisioning_body() -> Result<Vec<u8>, AuthError> {
    let mut root = Dictionary::new();

    root.insert("Header".into(), Value::Dictionary(Dictionary::new()));
    root.insert("Request".into(), Value::Dictionary(Dictionary::new()));
    to_xml(&Value::Dictionary(root))
}

#[cfg(not(test))]
const RETRY_AFTER: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(6),
    Duration::from_secs(12),
];
#[cfg(test)]
const RETRY_AFTER: [Duration; 4] = [Duration::from_millis(5); 4];

fn send(
    http: &Client,
    method: Method,
    url: &str,
    headers: &HeaderMap,
    body: Option<Vec<u8>>,
    what: &str,
) -> Result<Vec<u8>, AuthError> {
    let mut waits = RETRY_AFTER.iter();
    loop {
        let mut request = http.request(method.clone(), url).headers(headers.clone());

        if let Some(body) = &body {
            request = request.body(body.clone());
        }

        let response = request.send()?;
        let status = response.status().as_u16();
        let answer = response.bytes()?;

        if status == 200 {
            return Ok(answer.to_vec());
        }

        if !crate::auth::http::transient(status) {
            let answer = crate::auth::http::excerpt(&String::from_utf8_lossy(&answer));

            return Err(err(format!("{what}: HTTP {status} {answer}")));
        }

        tracing::warn!(what, status, "Apple's server is unavailable");
        match waits.next() {
            Some(wait) => std::thread::sleep(*wait),

            None => return Err(AuthError::Unavailable(status)),
        }
    }
}

fn response_dict(doc: &Value) -> Result<&Dictionary, AuthError> {
    doc.as_dictionary()
        .and_then(|root| root.get("Response"))
        .and_then(Value::as_dictionary)
        .ok_or_else(|| err("answer without Response"))
}

fn check_status(response: &Dictionary) -> Result<(), AuthError> {
    if let Some(status) = response.get("Status").and_then(Value::as_dictionary) {
        let code = status
            .get("ec")
            .and_then(|value| {
                value
                    .as_signed_integer()
                    .or_else(|| value.as_unsigned_integer().map(|value| value as i64))
            })
            .unwrap_or(0);

        if code != 0 {
            return Err(err(format!("provisioning refused (ec={code})")));
        }
    }
    Ok(())
}

fn decode_base64(text: &str) -> Result<Vec<u8>, AuthError> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let padding = (4 - compact.len() % 4) % 4;
    let padded = format!("{compact}{}", "=".repeat(padding));
    base64::engine::general_purpose::STANDARD
        .decode(padded.as_bytes())
        .map_err(|error| err(format!("base64: {error}")))
}

fn data_field(dictionary: &Dictionary, key: &str, what: &str) -> Result<Vec<u8>, AuthError> {
    let value = dictionary
        .get(key)
        .ok_or_else(|| err(format!("{what}: field {key} is missing")))?;
    match value {
        Value::Data(bytes) => Ok(bytes.clone()),
        Value::String(text) => decode_base64(text),
        _ => Err(err(format!("{what}: field {key} is not binary"))),
    }
}

fn routing_info_field(dictionary: &Dictionary) -> Option<String> {
    let value = dictionary.get("X-Apple-I-MD-RINFO")?;
    value
        .as_string()
        .map(str::to_string)
        .or_else(|| value.as_unsigned_integer().map(|value| value.to_string()))
        .or_else(|| value.as_signed_integer().map(|value| value.to_string()))
}

fn store_bag_finish_url(doc: &Value) -> Result<String, AuthError> {
    let root = doc
        .as_dictionary()
        .ok_or_else(|| err("the Store bag is not a dictionary"))?;
    let bag = root
        .get("urlBag")
        .and_then(Value::as_dictionary)
        .unwrap_or(root);
    bag.get("amd-finish-provisioning")
        .and_then(Value::as_string)
        .map(str::to_string)
        .ok_or_else(|| err("Store bag without amd-finish-provisioning"))
}

fn gsa_lookup(http: &Client, headers: &HeaderMap) -> Result<(String, String), AuthError> {
    let body = send(http, Method::GET, GSA_LOOKUP, headers, None, "GSA lookup")?;
    let doc = parse_plist(&body)?;
    let root = doc
        .as_dictionary()
        .ok_or_else(|| err("the GSA lookup is not a dictionary"))?;
    let urls = root
        .get("urls")
        .and_then(Value::as_dictionary)
        .ok_or_else(|| err("GSA lookup without urls"))?;
    let start = urls
        .get("midStartProvisioning")
        .and_then(Value::as_string)
        .ok_or_else(|| err("GSA lookup without midStartProvisioning"))?;
    let finish = urls
        .get("midFinishProvisioning")
        .and_then(Value::as_string)
        .ok_or_else(|| err("GSA lookup without midFinishProvisioning"))?;
    Ok((start.to_string(), finish.to_string()))
}

fn start_provisioning(
    http: &Client,
    url: &str,
    headers: &HeaderMap,
    what: &str,
) -> Result<Vec<u8>, AuthError> {
    let body = empty_provisioning_body()?;
    let response = send(http, Method::POST, url, headers, Some(body), what)?;
    let doc = parse_plist(&response)?;
    let response = response_dict(&doc)?;

    check_status(response)?;
    data_field(response, "spim", what)
}

fn windows_finish_body(cpim: &str) -> Result<Vec<u8>, AuthError> {
    let mut request = Dictionary::new();

    request.insert("cpim".into(), Value::String(cpim.to_string()));

    let mut root = Dictionary::new();

    root.insert("Header".into(), Value::Dictionary(Dictionary::new()));
    root.insert("Request".into(), Value::Dictionary(request));
    to_xml(&Value::Dictionary(root))
}

fn store_finish_body(packet: &[u8], store_guid: &str) -> Result<Vec<u8>, AuthError> {
    let mut root = Dictionary::new();

    root.insert(
        "clientData".into(),
        Value::String(base64::engine::general_purpose::STANDARD.encode(packet)),
    );
    root.insert("guid".into(), Value::String(store_guid.to_string()));
    to_xml(&Value::Dictionary(root))
}

fn provision_windows_profile(http: &Client, now: u64) -> Result<DeviceProfile, AuthError> {
    let device_id = Uuid::new_v4().to_string().to_ascii_uppercase();
    let local_user_hash = hex(&random_bytes::<32>()).to_ascii_uppercase();
    let hardware = sha1(format!("hiro:win-hardware:v1:{device_id}").as_bytes());
    let machine_guid = windows_machine_guid(&hardware);
    let selector_random = random_bytes::<64>();
    let entropy = BodyEntropy::random();
    let nonce = random_bytes::<16>();

    let headers = windows_headers(&device_id, &local_user_hash, now)?;
    let (start_url, finish_url) = gsa_lookup(http, &headers)?;

    let spim = start_provisioning(http, &start_url, &headers, "Windows start")?;
    let session = GrandSlamProvisioningSession::new(
        &spim,
        &selector_random,
        &hardware,
        &entropy,
        &nonce,
        now,
        2,
    )?;
    let cpim = base64::engine::general_purpose::STANDARD.encode(session.request());
    let finish_body = windows_finish_body(&cpim)?;
    let response = send(
        http,
        Method::POST,
        &finish_url,
        &headers,
        Some(finish_body),
        "Windows finish",
    )?;
    let doc = parse_plist(&response)?;
    let response = response_dict(&doc)?;

    check_status(response)?;

    let trust_bytes = data_field(response, "tk", "Windows finish")?;
    let trust_key: [u8; 16] = trust_bytes
        .try_into()
        .map_err(|_| err("Windows finish: wrong length of the transport key"))?;
    let ptm = data_field(response, "ptm", "Windows finish")?;
    let routing_info = routing_info_field(response)
        .ok_or_else(|| err("Windows finish without X-Apple-I-MD-RINFO"))?;

    let state = session.finish(&ptm, &trust_key)?;

    if state.profile != PROFILE_GRANDSLAM || state.secondary.len() != 208 {
        return Err(err("the Windows profile made is invalid"));
    }
    Ok(DeviceProfile {
        android_id: String::new(),
        device_id,
        store_guid: String::new(),
        guid: machine_guid,
        storefront: DEFAULT_STOREFRONT.to_string(),
        local_user_hash,
        routing_info,
        platform_name: "windows".to_string(),
        user_agent: String::new(),
        state,
    })
}

fn provision_store_profile(
    http: &Client,
    identity: &DeviceIdentity,
    now: u64,
) -> Result<DeviceProfile, AuthError> {
    let store_guid = identity.store_guid();
    let hardware = identity.hardware_hash();
    let hardware: [u8; 20] = hardware;
    let store_agent = identity.user_agent();
    let client_info = identity.client_info();
    let local_user_hash = hex(&sha256(identity.device_id.as_bytes()));
    let selector_random = random_bytes::<64>();
    let entropy = BodyEntropy::random();
    let nonce = random_bytes::<16>();

    let control = store_control_headers(&identity.device_id, &local_user_hash, &client_info, now)?;
    let adi = store_adi_headers(&store_agent)?;
    let (start_url, _finish_from_lookup) = gsa_lookup(http, &control)?;
    let bag_body = send(http, Method::GET, STORE_BAG_URL, &adi, None, "bag Store")?;
    let bag = parse_plist(&bag_body)?;
    let finish_url = store_bag_finish_url(&bag)?;

    let spim = start_provisioning(http, &start_url, &control, "Store start")?;
    let session =
        StoreProvisioningSession::new(&spim, &selector_random, &hardware, &entropy, &nonce, now)?;
    let finish_body = store_finish_body(session.request(), &store_guid)?;
    let response = send(
        http,
        Method::POST,
        &finish_url,
        &adi,
        Some(finish_body),
        "Store finish",
    )?;
    let doc = parse_plist(&response)?;
    let root = doc
        .as_dictionary()
        .ok_or_else(|| err("the Store finish is not a dictionary"))?;
    let trust_bytes = data_field(root, "transportKey", "Store finish")?;
    let trust_key: [u8; 16] = trust_bytes
        .try_into()
        .map_err(|_| err("Store finish: wrong length of the transport key"))?;
    let setting_info = data_field(root, "settingInfo", "Store finish")?;

    let state = session.finish(&setting_info, &trust_key)?;

    if state.profile != PROFILE_STORE || state.secondary.len() != 272 {
        return Err(err("the Store profile made is invalid"));
    }
    Ok(DeviceProfile {
        android_id: identity.android_id.clone(),
        device_id: identity.device_id.clone(),
        store_guid,
        guid: identity.guid.clone(),
        storefront: DEFAULT_STOREFRONT.to_string(),
        local_user_hash,
        routing_info: String::new(),
        platform_name: "store".to_string(),
        user_agent: store_agent,
        state,
    })
}

fn write_profile(path: &Path, profile: &DeviceProfile) -> Result<(), AuthError> {
    let text = serde_json::json!({
        "android_id": profile.android_id,
        "device_id": profile.device_id,
        "store_guid": profile.store_guid,
        "guid": profile.guid,
        "storefront": profile.storefront,
        "local_user_hash": profile.local_user_hash,
        "routing_info": profile.routing_info,
        "platform_name": profile.platform_name,
        "user_agent": profile.user_agent,
        "state": {
            "profile": profile.state.profile,
            "profile_data": hex(&profile.state.profile_data),
            "secondary": hex(&profile.state.secondary),
            "encrypted_seed": hex(&profile.state.encrypted_seed),
            "extra_data": hex(&profile.state.extra_data),
            "option": profile.state.option,
        },
    });
    std::fs::write(
        path,
        serde_json::to_string_pretty(&text).map_err(|e| err(e.to_string()))?,
    )
    .map_err(|error| io_err("writing the device profile", error))
}

fn load_or_create_identity(data_dir: &Path) -> Result<DeviceIdentity, AuthError> {
    let path = data_dir.join("identity.json");

    if path.exists() {
        let text = std::fs::read_to_string(&path)
            .map_err(|error| io_err("reading identity.json", error))?;

        return DeviceIdentity::from_json(&text);
    }

    let identity = DeviceIdentity::generate();

    std::fs::write(&path, identity.to_json())
        .map_err(|error| io_err("writing identity.json", error))?;
    Ok(identity)
}

pub fn provisioning_client() -> Result<Client, AuthError> {
    let jar = Arc::new(crate::shim::cookie::Jar::default());
    crate::auth::http::builder()
        .cookie_provider(jar)
        .timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(0)
        .build()
        .map_err(|error| AuthError::Transport(error.to_string()))
}

pub fn ensure_device_state(data_dir: &Path) -> Result<ProvisioningReport, AuthError> {
    std::fs::create_dir_all(data_dir).map_err(|error| io_err("creating the data folder", error))?;

    let client = provisioning_client()?;
    let now = now_seconds();
    let mut report = ProvisioningReport::default();
    let windows_path = data_dir.join("auth_device.json");

    if !windows_path.exists() {
        let profile = provision_windows_profile(&client, now)?;

        write_profile(&windows_path, &profile)?;
        report.windows_provisioned = true;
    }

    let store_path = data_dir.join("store_device.json");

    if !store_path.exists() {
        let identity = load_or_create_identity(data_dir)?;
        let profile = provision_store_profile(&client, &identity, now)?;

        write_profile(&store_path, &profile)?;
        report.store_provisioned = true;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};

    use super::*;

    fn answering(statuses: &'static [u16]) -> String {
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}", server.local_addr().expect("address"));

        std::thread::spawn(move || {
            for status in statuses {
                let (mut stream, _) = server.accept().expect("request");
                let mut request = [0u8; 4096];

                let _ = stream.read(&mut request);
                let body = "<html>spim</html>";
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        url
    }

    fn ask(url: &str) -> Result<Vec<u8>, AuthError> {
        let http = Client::builder().no_proxy().build().expect("client");
        send(&http, Method::GET, url, &HeaderMap::new(), None, "test")
    }

    #[test]
    fn a_server_that_is_briefly_down_is_asked_again() {
        let url = answering(&[503, 502, 503, 429, 200]);

        assert_eq!(ask(&url).expect("answer"), b"<html>spim</html>");
    }

    #[test]
    fn a_server_that_stays_down_is_reported_without_its_page() {
        let url = answering(&[503; 5]);
        let error = ask(&url).expect_err("refused");

        assert!(matches!(error, AuthError::Unavailable(503)), "{error:?}");

        let message = error.to_string();

        assert!(message.contains("HTTP 503"), "{message}");
        assert!(!message.contains("<html>"), "{message}");
    }

    #[test]
    fn other_refusals_are_not_repeated() {
        let url = answering(&[403]);
        let message = ask(&url).expect_err("refused").to_string();

        assert!(message.contains("HTTP 403"), "{message}");
        assert!(!message.contains("<html>"), "{message}");
    }

    #[test]
    #[ignore = "requires the network"]
    fn a_new_computer_is_registered() {
        let dir = std::env::temp_dir().join(format!("am-auth-new-{}", std::process::id()));
        let report = ensure_device_state(&dir);
        let again = ensure_device_state(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        let report = report.expect("registered");

        assert!(report.windows_provisioned && report.store_provisioned);

        let again = again.expect("already registered");

        assert!(!again.windows_provisioned && !again.store_provisioned);
    }
}
