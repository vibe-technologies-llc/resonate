use std::{
    fmt,
    sync::{Arc, LazyLock},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use parking_lot::Mutex;
use rustls::crypto::CryptoProvider;
pub use ureq::http::Method;
use ureq::{
    Agent,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header::COOKIE},
    tls::{Certificate as UreqCertificate, RootCerts, TlsConfig},
};
pub use url::Url;

use crate::Error;

pub mod header {
    pub use ureq::http::{
        HeaderMap, HeaderName, HeaderValue,
        header::{
            ACCEPT, AUTHORIZATION, CONTENT_TYPE, COOKIE, ORIGIN, RANGE, REFERER, RETRY_AFTER,
            USER_AGENT,
        },
    };
}

pub mod cookie {
    pub use super::Jar;
}

pub type Certificate = CertificateBytes;

#[derive(Clone)]
pub struct CertificateBytes(Vec<u8>);

impl CertificateBytes {
    pub fn from_pem(pem: &[u8]) -> std::result::Result<Self, String> {
        let text = std::str::from_utf8(pem).map_err(|error| error.to_string())?;
        let body: String = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("-----"))
            .collect();
        STANDARD
            .decode(body)
            .map(Self)
            .map_err(|error| error.to_string())
    }
}

#[derive(Default)]
pub struct Jar {
    cookies: Mutex<Vec<StoredCookie>>,
}

#[derive(Clone)]
struct StoredCookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    secure: bool,
}

impl fmt::Debug for Jar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Jar").finish_non_exhaustive()
    }
}

impl Jar {
    pub fn add_cookie_str(&self, text: &str, uri: &Url) {
        let mut parts = text.split(';');

        let Some((name, value)) = parts.next().and_then(|first| first.split_once('=')) else {
            return;
        };
        let mut domain = uri.host_str().unwrap_or_default().to_owned();
        let mut path = "/".to_owned();
        let mut secure = uri.scheme() == "https";

        for attribute in parts {
            let attribute = attribute.trim();
            if let Some((key, value)) = attribute.split_once('=') {
                match key.trim().to_ascii_lowercase().as_str() {
                    "domain" => domain = value.trim().trim_start_matches('.').to_owned(),
                    "path" => path = value.trim().to_owned(),
                    _ => {}
                }
            } else if attribute.eq_ignore_ascii_case("secure") {
                secure = true;
            }
        }

        let given = StoredCookie {
            name: name.trim().to_owned(),
            value: value.trim().trim_matches('"').to_owned(),
            domain,
            path,
            secure,
        };
        let mut cookies = self.cookies.lock();

        cookies.retain(|held| {
            (&held.name, &held.domain, &held.path) != (&given.name, &given.domain, &given.path)
        });
        cookies.push(given);
    }

    pub fn cookies(&self, uri: &Url) -> Option<HeaderValue> {
        let host = uri.host_str()?;
        let path = uri.path();
        let secure = uri.scheme() == "https";
        let cookies = self.cookies.lock();

        let joined = cookies
            .iter()
            .filter(|cookie| {
                let domain_matches =
                    host == cookie.domain || host.ends_with(&format!(".{}", cookie.domain));
                let path_matches = path.starts_with(&cookie.path);
                domain_matches && path_matches && (!cookie.secure || secure)
            })
            .map(|cookie| format!("{}={}", cookie.name, cookie.value))
            .collect::<Vec<_>>()
            .join("; ");
        if joined.is_empty() {
            None
        } else {
            HeaderValue::from_str(&joined).ok()
        }
    }

    fn set_from_headers(&self, uri: &Url, headers: &HeaderMap) {
        for value in headers.get_all("set-cookie") {
            if let Ok(text) = value.to_str() {
                self.add_cookie_str(text, uri);
            }
        }
    }
}

static RING_PROVIDER: LazyLock<Arc<CryptoProvider>> = LazyLock::new(|| {
    #[expect(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    Arc::new(provider)
});

fn trusting(added: &[Vec<u8>]) -> TlsConfig {
    let public = webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .map(|der| UreqCertificate::from_der(der.as_ref()));
    let roots = public
        .chain(
            added
                .iter()
                .map(|der| UreqCertificate::from_der(der).to_owned()),
        )
        .collect();

    TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::clone(&RING_PROVIDER))
        .root_certs(RootCerts::Specific(Arc::new(roots)))
        .build()
}

pub struct ClientBuilder {
    user_agent: Option<String>,
    jar: Option<Arc<Jar>>,
    timeout: Option<Duration>,
    roots: Vec<Vec<u8>>,
    no_proxy: bool,
    idle_per_host: Option<usize>,
}

impl ClientBuilder {
    fn new() -> Self {
        Self {
            user_agent: None,
            jar: None,
            timeout: Some(Duration::from_secs(30)),
            roots: Vec::new(),
            no_proxy: false,
            idle_per_host: None,
        }
    }

    pub fn add_root_certificate(mut self, certificate: CertificateBytes) -> Self {
        self.roots.push(certificate.0);
        self
    }

    pub fn user_agent(mut self, agent: &str) -> Self {
        self.user_agent = Some(agent.to_owned());
        self
    }

    pub fn cookie_provider(mut self, jar: Arc<Jar>) -> Self {
        self.jar = Some(jar);
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn pool_max_idle_per_host(mut self, count: usize) -> Self {
        self.idle_per_host = Some(count);
        self
    }

    pub fn no_proxy(mut self) -> Self {
        self.no_proxy = true;
        self
    }

    pub fn build(self) -> std::result::Result<Client, Error> {
        let tls = trusting(&self.roots);
        let mut builder = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(10)
            .tls_config(tls);

        if let Some(agent) = self.user_agent {
            builder = builder.user_agent(agent);
        }

        if let Some(timeout) = self.timeout {
            builder = builder.timeout_global(Some(timeout));
        }

        if self.no_proxy {
            builder = builder.proxy(None);
        }

        if let Some(count) = self.idle_per_host {
            builder = builder.max_idle_connections_per_host(count);
        }
        Ok(Client {
            agent: builder.build().new_agent(),
            jar: self.jar,
        })
    }
}

#[derive(Clone)]
pub struct Client {
    agent: Agent,
    jar: Option<Arc<Jar>>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client").finish_non_exhaustive()
    }
}

impl Client {
    pub fn builder() -> ClientBuilder {
        ClientBuilder::new()
    }

    pub fn get(&self, url: impl Into<String>) -> RequestBuilder {
        self.request(Method::GET, url.into())
    }

    pub fn post(&self, url: impl Into<String>) -> RequestBuilder {
        self.request(Method::POST, url.into())
    }

    pub fn put(&self, url: impl Into<String>) -> RequestBuilder {
        self.request(Method::PUT, url.into())
    }

    pub fn delete(&self, url: impl Into<String>) -> RequestBuilder {
        self.request(Method::DELETE, url.into())
    }

    pub fn request(&self, method: Method, url: impl Into<String>) -> RequestBuilder {
        RequestBuilder {
            client: self.clone(),
            method,
            url: url.into(),
            headers: Vec::new(),
            query: Vec::new(),
            body: None,
        }
    }

    pub fn agent(&self) -> Agent {
        self.agent.clone()
    }

    fn execute(
        &self,
        method: Method,
        mut url: String,
        headers: Vec<(String, String)>,
        query: Vec<(String, String)>,
        body: Option<Vec<u8>>,
    ) -> std::result::Result<Response, Error> {
        if !query.is_empty() {
            let separator = if url.contains('?') { '&' } else { '?' };
            let encoded = query
                .iter()
                .map(|(key, value)| format!("{}={}", percent(key), percent(value)))
                .collect::<Vec<_>>()
                .join("&");

            url.push(separator);
            url.push_str(&encoded);
        }

        let parsed = Url::parse(&url).map_err(|error| Error::Transport(error.to_string()))?;
        let mut builder = ureq::http::Request::builder()
            .method(method)
            .uri(url.as_str());

        for (name, value) in headers {
            builder = builder.header(name.as_str(), value.as_str());
        }

        if let Some(jar) = &self.jar {
            if let Some(cookie) = jar.cookies(&parsed) {
                if let Ok(text) = cookie.to_str() {
                    if !builder
                        .headers_ref()
                        .is_some_and(|held| held.contains_key(COOKIE))
                    {
                        builder = builder.header(COOKIE.as_str(), text);
                    }
                }
            }
        }

        let mut response = match body {
            Some(body) => {
                let request = builder
                    .body(body)
                    .map_err(|error| Error::Transport(error.to_string()))?;
                self.agent
                    .run(request)
                    .map_err(|error| Error::Transport(error.to_string()))?
            }

            None => {
                let request = builder
                    .body(())
                    .map_err(|error| Error::Transport(error.to_string()))?;
                self.agent
                    .run(request)
                    .map_err(|error| Error::Transport(error.to_string()))?
            }
        };

        if let Some(jar) = &self.jar {
            jar.set_from_headers(&parsed, response.headers());
        }

        let status = response.status();
        let response_headers = response.headers().clone();
        let bytes = response
            .body_mut()
            .read_to_vec()
            .map_err(|error| Error::Transport(error.to_string()))?;
        Ok(Response {
            status,
            headers: response_headers,
            body: bytes,
        })
    }
}

fn percent(text: &str) -> String {
    let mut out = String::with_capacity(text.len());

    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }

            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub struct RequestBuilder {
    client: Client,
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    query: Vec<(String, String)>,
    body: Option<Vec<u8>>,
}

impl RequestBuilder {
    pub fn header(mut self, name: impl AsHeaderName, value: impl AsHeaderValue) -> Self {
        self.headers
            .push((name.header_name(), value.header_value()));
        self
    }

    pub fn headers(mut self, headers: HeaderMap) -> Self {
        for (name, value) in headers.iter() {
            if let Ok(value) = value.to_str() {
                self.headers
                    .push((name.as_str().to_owned(), value.to_owned()));
            }
        }
        self
    }

    pub fn query(mut self, pairs: &[(&str, &str)]) -> Self {
        for (key, value) in pairs {
            self.query.push(((*key).to_owned(), (*value).to_owned()));
        }
        self
    }

    pub fn body(mut self, body: impl IntoBody) -> Self {
        self.body = Some(body.into_body());
        self
    }

    pub fn json<T: serde::Serialize>(mut self, body: &T) -> Self {
        self.body = serde_json::to_vec(body).ok();
        self.headers
            .push(("content-type".to_owned(), "application/json".to_owned()));
        self
    }

    pub fn send(self) -> std::result::Result<Response, Error> {
        self.client
            .execute(self.method, self.url, self.headers, self.query, self.body)
    }

    pub fn call(self) -> std::result::Result<Response, Error> {
        self.send()
    }
}

pub trait AsHeaderValue {
    fn header_value(self) -> String;
}

impl AsHeaderValue for &str {
    fn header_value(self) -> String {
        self.to_owned()
    }
}

impl AsHeaderValue for String {
    fn header_value(self) -> String {
        self
    }
}

impl AsHeaderValue for &String {
    fn header_value(self) -> String {
        self.clone()
    }
}

impl AsHeaderValue for HeaderValue {
    fn header_value(self) -> String {
        self.to_str().unwrap_or_default().to_owned()
    }
}

impl AsHeaderValue for &HeaderValue {
    fn header_value(self) -> String {
        self.to_str().unwrap_or_default().to_owned()
    }
}

pub struct Response {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Response {
    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    pub fn bytes(&self) -> std::result::Result<Vec<u8>, Error> {
        Ok(self.body.clone())
    }

    pub fn text(&self) -> std::result::Result<String, Error> {
        Ok(String::from_utf8_lossy(&self.body).into_owned())
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self) -> std::result::Result<T, Error> {
        serde_json::from_slice(&self.body).map_err(Error::from)
    }
}

pub fn error_chain(error: impl fmt::Display) -> String {
    error.to_string()
}

pub trait IntoBody {
    fn into_body(self) -> Vec<u8>;
}

impl IntoBody for Vec<u8> {
    fn into_body(self) -> Vec<u8> {
        self
    }
}

impl IntoBody for String {
    fn into_body(self) -> Vec<u8> {
        self.into_bytes()
    }
}

impl IntoBody for &str {
    fn into_body(self) -> Vec<u8> {
        self.as_bytes().to_vec()
    }
}

impl IntoBody for &Vec<u8> {
    fn into_body(self) -> Vec<u8> {
        self.clone()
    }
}

pub trait AsHeaderName {
    fn header_name(self) -> String;
}

impl AsHeaderName for &str {
    fn header_name(self) -> String {
        self.to_owned()
    }
}

impl AsHeaderName for String {
    fn header_name(self) -> String {
        self
    }
}

impl AsHeaderName for HeaderName {
    fn header_name(self) -> String {
        self.as_str().to_owned()
    }
}

impl AsHeaderName for &HeaderName {
    fn header_name(self) -> String {
        self.as_str().to_owned()
    }
}

impl AsHeaderName for &String {
    fn header_name(self) -> String {
        self.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn an_https_request_gets_as_far_as_the_server() {
        let server = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("https://{}/", server.local_addr().expect("an address"));
        let serving = std::thread::spawn(move || server.accept().map(drop));

        let client = Client::builder().no_proxy().build().expect("a client");
        let error = client
            .get(url)
            .send()
            .map(drop)
            .expect_err("a server that hangs up")
            .to_string();

        assert!(!error.contains("CryptoProvider"), "{error}");

        serving.join().expect("served").expect("a connection");
    }

    fn connections_two_requests_open(client: &Client) -> usize {
        use std::io::{Read as _, Write as _};

        let server = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}/", server.local_addr().expect("an address"));
        let opened = Arc::new(Mutex::new(0));
        let counted = Arc::clone(&opened);

        std::thread::spawn(move || {
            for mut stream in server.incoming().flatten() {
                *counted.lock() += 1;
                std::thread::spawn(move || {
                    let mut request = [0u8; 4096];

                    while stream.read(&mut request).is_ok_and(|read| read > 0) {
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
                    }
                });
            }
        });

        for _ in 0..2 {
            client.get(url.as_str()).send().map(drop).expect("answered");
        }

        *opened.lock()
    }

    #[test]
    fn a_client_told_to_keep_no_connection_opens_one_a_request() {
        let keeping = Client::builder().no_proxy().build().expect("a client");
        let fresh = Client::builder()
            .no_proxy()
            .pool_max_idle_per_host(0)
            .build()
            .expect("a client");

        assert_eq!(connections_two_requests_open(&keeping), 1);
        assert_eq!(connections_two_requests_open(&fresh), 2);
    }

    #[test]
    fn a_root_added_stands_beside_the_public_ones() {
        let public = webpki_root_certs::TLS_SERVER_ROOT_CERTS.len();
        let tls = trusting(&[vec![1, 2, 3]]);

        let RootCerts::Specific(roots) = tls.root_certs() else {
            panic!("the roots are named");
        };

        assert!(public > 0);
        assert_eq!(roots.len(), public + 1);
    }

    #[test]
    fn a_cookie_set_again_replaces_the_one_held() {
        let jar = Jar::default();
        let url = Url::parse("https://music.apple.com/").expect("a url");

        jar.add_cookie_str("session=old; Path=/", &url);
        jar.add_cookie_str("session=new; Path=/", &url);

        assert_eq!(
            jar.cookies(&url).expect("a cookie").to_str().expect("text"),
            "session=new"
        );
    }
}
