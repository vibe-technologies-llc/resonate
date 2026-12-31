use std::{
    collections::HashSet,
    time::{Duration, SystemTime},
};

use parking_lot::RwLock;
use serde::de::DeserializeOwned;
use url::Url;

use crate::{
    Error, Result,
    model::{
        AlbumResource, ArtistResource, LyricsBody, LyricsResponse, PlaylistResource, ResourceList,
        SearchResponse, SearchResponseBody, SongResource,
    },
    shim::{
        Client as HttpClient, Method,
        header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, COOKIE, ORIGIN, USER_AGENT},
    },
    web_token::{self, Credentials},
};

pub const AMP_HOST: &str = "https://amp-api.music.apple.com";
pub const PUBLIC_HOST: &str = "https://api.music.apple.com";
pub const BROWSER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

const MAX_PAGES: usize = 100;

#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub host: String,
    pub storefront: String,
    pub language: String,
    pub max_retries: u32,
    pub base_backoff: Duration,
    pub timeout: Duration,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            host: AMP_HOST.to_string(),
            storefront: "us".to_string(),
            language: "en-US".to_string(),
            max_retries: 3,
            base_backoff: Duration::from_millis(400),
            timeout: Duration::from_secs(30),
        }
    }
}

pub struct AppleClient {
    http: HttpClient,
    creds: RwLock<Credentials>,
    config: ClientConfig,
    storefront_override: RwLock<Option<String>>,
    web_origin: String,
}

impl std::fmt::Debug for AppleClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppleClient")
            .field("host", &self.config.host)
            .field("storefront", &self.config.storefront)
            .finish()
    }
}

impl AppleClient {
    pub fn new(mut config: ClientConfig) -> Result<Self> {
        if config.max_retries == 0 {
            config.max_retries = 1;
        }

        let roots = [
            include_bytes!("auth/apple-root-ca.pem").as_slice(),
            include_bytes!("auth/apple-root-ca-g3.pem").as_slice(),
        ];
        let builder = roots
            .into_iter()
            .fold(HttpClient::builder(), |builder, root| {
                let root = crate::shim::Certificate::from_pem(root).expect("Apple root");
                builder.add_root_certificate(root)
            })
            .user_agent(BROWSER_AGENT)
            .timeout(config.timeout);
        let http = builder
            .build()
            .map_err(|error| Error::Transport(error.to_string()))?;
        Ok(Self {
            http,
            creds: RwLock::new(Credentials::new("")),
            config,
            storefront_override: RwLock::new(None),
            web_origin: web_token::WEB_ORIGIN.to_string(),
        })
    }

    pub fn with_web_origin(mut self, origin: impl Into<String>) -> Self {
        self.web_origin = origin.into();
        self
    }

    pub fn with_http(mut self, http: HttpClient) -> Self {
        self.http = http;
        self
    }

    pub fn http_client(&self) -> HttpClient {
        self.http.clone()
    }

    pub fn language(&self) -> String {
        self.config.language.clone()
    }

    pub fn set_language(&mut self, language: &str) {
        self.config.language = language.to_string();
    }

    pub fn storefront(&self) -> String {
        self.storefront_override
            .read()
            .clone()
            .unwrap_or_else(|| self.config.storefront.clone())
    }

    pub fn set_storefront(&self, storefront: &str) {
        if storefront.len() == 2 && storefront.chars().all(|c| c.is_ascii_alphabetic()) {
            *self.storefront_override.write() = Some(storefront.to_ascii_lowercase());
        }
    }

    pub fn config(&self) -> &ClientConfig {
        &self.config
    }

    pub fn set_credentials(&self, creds: Credentials) {
        if let Some(storefront) = creds.storefront.as_deref() {
            self.set_storefront(storefront);
        }

        *self.creds.write() = creds;
    }

    pub fn credentials(&self) -> Credentials {
        self.creds.read().clone()
    }

    pub fn set_user_token(&self, user_token: impl Into<String>) {
        self.creds.write().user_token = Some(user_token.into());
    }

    pub fn import_cookies(&self, text: &str) -> Result<()> {
        let token = web_token::user_token_from_netscape(text)
            .or_else(|| web_token::user_token_from_cookie(text))
            .ok_or(Error::NoUserToken)?;

        self.set_user_token(token);
        Ok(())
    }

    pub fn sign_in(&self) -> Result<()> {
        let response = self
            .http
            .get(&self.web_origin)
            .header(USER_AGENT, BROWSER_AGENT)
            .send()?;

        if !response.status().is_success() {
            return Err(Error::Rejected {
                status: response.status().as_u16(),
                body: String::new(),
            });
        }

        let html = response.text()?;
        let path = web_token::find_bundle_path(&html).ok_or(Error::TokenNotFound)?;
        let bundle = Url::parse(&self.web_origin)?.join(&path)?.to_string();
        let response = self
            .http
            .get(&bundle)
            .header(USER_AGENT, BROWSER_AGENT)
            .send()?;

        if !response.status().is_success() {
            return Err(Error::Rejected {
                status: response.status().as_u16(),
                body: String::new(),
            });
        }

        let js = response.text()?;
        let token = web_token::find_jwt(&js).ok_or(Error::TokenNotFound)?;

        web_token::validate_token(&token)?;

        let mut creds = self.creds.write();

        creds.developer_token = token;
        creds.expires_at = web_token::jwt_expiry(&creds.developer_token);
        Ok(())
    }

    fn token_needs_refresh(&self, skew: Duration) -> bool {
        let creds = self.creds.read();
        creds.developer_token.is_empty() || creds.needs_refresh(skew)
    }

    pub fn ensure_token(&self, skew: Duration) -> Result<()> {
        if !self.token_needs_refresh(skew) {
            return Ok(());
        }
        self.sign_in()
    }

    fn cookie_header(&self) -> Option<String> {
        let creds = self.creds.read();
        let user = creds.user_token.as_deref()?;
        Some(format!(
            "media-user-token={user}; itcouid={}",
            self.config.storefront
        ))
    }

    pub fn url(&self, path: &str) -> Result<String> {
        let base = Url::parse(&self.config.host)?;
        let target = base.join(path)?;

        validate_target_url(&target, &base)?;
        Ok(target.into())
    }

    pub fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        needs_account: bool,
        body: Option<serde_json::Value>,
    ) -> Result<T> {
        let url = self.url(path)?;
        let mut attempt = 0u32;
        loop {
            attempt += 1;

            let bearer = {
                let creds = self.creds.read();
                format!("Bearer {}", creds.developer_token)
            };
            let query_pairs = query
                .iter()
                .map(|(key, value)| (*key, value.as_str()))
                .collect::<Vec<_>>();

            let mut request = self
                .http
                .request(method.clone(), url.clone())
                .header(ACCEPT, "application/json")
                .header(ORIGIN, web_token::WEB_ORIGIN)
                .header(USER_AGENT, BROWSER_AGENT)
                .header(AUTHORIZATION, bearer)
                .query(&query_pairs);

            if needs_account {
                let cookie = self.cookie_header().ok_or(Error::NoUserToken)?;

                request = request.header(COOKIE, cookie);
            }

            if let Some(body) = &body {
                request = request.header(CONTENT_TYPE, "application/json").json(body);
            }

            let response = match request.send() {
                Ok(response) => response,

                Err(_error) if method == Method::GET && attempt <= self.config.max_retries => {
                    std::thread::sleep(self.config.base_backoff * 2u32.pow(attempt - 1));
                    continue;
                }

                Err(error) => return Err(error),
            };
            let status = response.status();

            if status.is_success() {
                let bytes = response.bytes()?;
                let body: &[u8] = if bytes.is_empty() { b"null" } else { &bytes };

                return serde_json::from_slice(body).map_err(Error::from);
            }

            if status.as_u16() == 401 && attempt == 1 {
                self.sign_in()?;
                continue;
            }

            let retriable = status.as_u16() == 429 || status.is_server_error();

            if retriable && attempt <= self.config.max_retries {
                std::thread::sleep(self.config.base_backoff * 2u32.pow(attempt - 1));
                continue;
            }

            return Err(Error::Rejected {
                status: status.as_u16(),
                body: response.text().unwrap_or_default(),
            });
        }
    }

    pub fn get_text(&self, url: &str) -> Result<String> {
        let bearer = {
            let creds = self.creds.read();
            format!("Bearer {}", creds.developer_token)
        };
        let response = self
            .http
            .get(url)
            .header(ACCEPT, "application/json")
            .header(ORIGIN, web_token::WEB_ORIGIN)
            .header(USER_AGENT, BROWSER_AGENT)
            .header(AUTHORIZATION, bearer)
            .send()?;

        if !response.status().is_success() {
            return Err(Error::Rejected {
                status: response.status().as_u16(),
                body: response.text().unwrap_or_default(),
            });
        }
        response.text()
    }

    pub fn search_json(&self, term: &str, kinds: &str, limit: u32) -> Result<String> {
        let storefront = self.storefront();
        let url = self.url(&format!("/v1/catalog/{storefront}/search"))?;
        let limit_text = limit.to_string();
        let language = self.language();

        let response = self
            .http
            .get(url)
            .header(ACCEPT, "application/json")
            .header(ORIGIN, web_token::WEB_ORIGIN)
            .header(USER_AGENT, BROWSER_AGENT)
            .header(AUTHORIZATION, {
                let creds = self.creds.read();
                format!("Bearer {}", creds.developer_token)
            })
            .query(&[
                ("term", term),
                ("types", kinds),
                ("limit", limit_text.as_str()),
                ("l", language.as_str()),
            ])
            .send()?;
        response.text()
    }

    pub fn search(&self, term: &str, kinds: &str, limit: u32) -> Result<SearchResponseBody> {
        let storefront = self.storefront();
        let response: SearchResponse = self.request(
            Method::GET,
            &format!("/v1/catalog/{storefront}/search"),
            &[
                ("term", term.to_string()),
                ("types", kinds.to_string()),
                ("limit", limit.to_string()),
                ("l", self.language()),
            ],
            false,
            None,
        )?;
        Ok(response.results)
    }

    pub fn song(&self, id: &str) -> Result<SongResource> {
        let storefront = self.storefront();
        let mut list: ResourceList<SongResource> = self.request(
            Method::GET,
            &format!("/v1/catalog/{storefront}/songs/{id}"),
            &[
                ("extend", "extendedAssetUrls".to_string()),
                ("l", self.language()),
            ],
            false,
            None,
        )?;
        list.data
            .pop()
            .ok_or_else(|| Error::NoRendition(id.to_string()))
    }

    pub fn album(&self, id: &str) -> Result<AlbumResource> {
        let storefront = self.storefront();
        let mut list: ResourceList<AlbumResource> = self.request(
            Method::GET,
            &format!("/v1/catalog/{storefront}/albums/{id}"),
            &[
                ("include", "tracks".to_string()),
                ("limit[tracks]", "100".to_string()),
                ("extend", "editorialNotes".to_string()),
                ("l", self.language()),
            ],
            false,
            None,
        )?;

        let resource = list
            .data
            .pop()
            .ok_or_else(|| Error::NoRendition(id.to_string()))?;
        self.with_all_album_tracks(resource)
    }

    fn with_all_album_tracks(&self, mut album: AlbumResource) -> Result<AlbumResource> {
        let mut seen = HashSet::new();
        let mut tracks = album.track_list().clone();

        let mut next = tracks.next.clone();

        while let Some(path) = next {
            if !seen.insert(path.clone()) {
                break;
            }

            let page: ResourceList<SongResource> =
                self.request(Method::GET, &path, &[], false, None)?;

            tracks.data.extend(page.data);
            next = page.next;
        }

        album.relationships.tracks = tracks;

        if !album.relationships.tracks.data.is_empty() {
            album.attributes.track_count = Some(album.relationships.tracks.data.len() as u32);
        }
        Ok(album)
    }

    pub fn artist(&self, id: &str) -> Result<ArtistResource> {
        let storefront = self.storefront();
        let mut list: ResourceList<ArtistResource> = self.request(
            Method::GET,
            &format!("/v1/catalog/{storefront}/artists/{id}"),
            &[("l", self.language())],
            false,
            None,
        )?;
        list.data
            .pop()
            .ok_or_else(|| Error::NoRendition(id.to_string()))
    }

    pub fn artist_albums(&self, id: &str) -> Result<Vec<AlbumResource>> {
        let storefront = self.storefront();
        let path = format!("/v1/catalog/{storefront}/artists/{id}/albums");
        self.all_pages(&format!("{path}?limit=50&l={}", self.language()), false)
    }

    pub fn library_playlists(&self, limit: u32) -> Result<Vec<PlaylistResource>> {
        let query = [
            ("limit", limit.to_string()),
            ("extend", "trackCount".to_string()),
        ];
        let mut path = "/v1/me/library/playlists".to_string();
        let mut playlists = Vec::new();
        let mut seen = HashSet::new();

        while seen.insert(path.clone()) {
            let list: ResourceList<PlaylistResource> =
                self.request(Method::GET, &path, &query, true, None)?;

            playlists.extend(list.data);

            let Some(next) = list.next else { break };

            path = next;
        }

        let mut known = HashSet::new();

        playlists.retain(|playlist: &PlaylistResource| known.insert(playlist.id.clone()));
        Ok(playlists)
    }

    pub fn playlist(&self, id: &str) -> Result<PlaylistResource> {
        let resource = self.playlist_first_page(id)?;
        self.with_all_playlist_tracks(resource)
    }

    pub fn playlist_first_page(&self, id: &str) -> Result<PlaylistResource> {
        if id.starts_with("p.") {
            let mut list: ResourceList<PlaylistResource> = self.request(
                Method::GET,
                &format!("/v1/me/library/playlists/{id}"),
                &[
                    ("include", "tracks".to_string()),
                    ("limit[tracks]", "100".to_string()),
                    ("l", self.language()),
                ],
                true,
                None,
            )?;

            return list
                .data
                .pop()
                .ok_or_else(|| Error::NoRendition(id.to_string()));
        }

        let storefront = self.storefront();
        let mut list: ResourceList<PlaylistResource> = self.request(
            Method::GET,
            &format!("/v1/catalog/{storefront}/playlists/{id}"),
            &[
                ("include", "tracks".to_string()),
                ("limit[tracks]", "100".to_string()),
                ("l", self.language()),
            ],
            false,
            None,
        )?;
        list.data
            .pop()
            .ok_or_else(|| Error::NoRendition(id.to_string()))
    }

    fn with_all_playlist_tracks(&self, mut playlist: PlaylistResource) -> Result<PlaylistResource> {
        let mut seen = HashSet::new();
        let mut tracks = playlist.track_list().clone();

        let mut next = tracks.next.clone();

        while let Some(path) = next {
            if !seen.insert(path.clone()) || seen.len() > MAX_PAGES {
                break;
            }

            let page: ResourceList<SongResource> =
                self.request(Method::GET, &path, &[], true, None)?;

            tracks.data.extend(page.data);
            next = page.next;
        }

        playlist.relationships.tracks = tracks;

        if !playlist.relationships.tracks.data.is_empty() {
            playlist.attributes.track_count = Some(playlist.relationships.tracks.data.len() as u32);
        }
        Ok(playlist)
    }

    pub fn recommendations(&self) -> Result<serde_json::Value> {
        self.request(
            Method::GET,
            &format!("/v1/me/recommendations?l={}", self.language()),
            &[],
            true,
            None,
        )
        .map_err(|error| error)
    }

    pub fn recently_played(&self, limit: u32) -> Result<serde_json::Value> {
        self.request(
            Method::GET,
            &format!(
                "/v1/me/recent/played/tracks?limit={limit}&l={}",
                self.language()
            ),
            &[],
            true,
            None,
        )
    }

    pub fn library_songs(&self, limit: u32, offset: u32) -> Result<ResourceList<SongResource>> {
        self.request(
            Method::GET,
            "/v1/me/library/songs",
            &[("limit", limit.to_string()), ("offset", offset.to_string())],
            true,
            None,
        )
    }

    pub fn all_library_songs(&self) -> Result<Vec<SongResource>> {
        let mut songs = Vec::new();
        let mut offset = 0u32;
        let mut seen = HashSet::new();

        loop {
            let page = self.library_songs(100, offset)?;
            let count = page.data.len() as u32;
            let next = page.next_offset(offset, 100);

            songs.extend(page.data);

            let Some(next) = next else {
                break;
            };

            if !seen.insert(next) || seen.len() > MAX_PAGES || count == 0 {
                break;
            }

            offset = next;
        }
        Ok(songs)
    }

    pub fn library_albums(&self) -> Result<Vec<AlbumResource>> {
        let mut albums = Vec::new();
        let mut path = "/v1/me/library/albums?limit=100".to_string();
        let mut seen = HashSet::new();

        while seen.insert(path.clone()) && seen.len() <= MAX_PAGES {
            let page: ResourceList<AlbumResource> =
                self.request(Method::GET, &path, &[], true, None)?;

            albums.extend(page.data);

            let Some(next) = page.next else { break };

            path = next;
        }
        Ok(albums)
    }

    pub fn add_library_song(&self, id: &str) -> Result<serde_json::Value> {
        self.request(
            Method::POST,
            "/v1/me/library",
            &[("ids[songs]", id.to_string())],
            true,
            None,
        )
    }

    pub fn delete_library_song(&self, id: &str) -> Result<()> {
        let _: serde_json::Value = self.request(
            Method::DELETE,
            &format!("/v1/me/library/songs/{id}"),
            &[],
            true,
            None,
        )?;
        Ok(())
    }

    fn rate_song(&self, song_id: &str, rating: &str) -> Result<()> {
        let kind = if song_id.starts_with("i.") {
            "library-songs"
        } else {
            "songs"
        };
        let body = serde_json::json!({
            "type": "rating",
            "attributes": { "value": rating },
        });
        let _: serde_json::Value = self.request(
            Method::PUT,
            &format!("/v1/me/ratings/{kind}/{song_id}"),
            &[],
            true,
            Some(body),
        )?;
        Ok(())
    }

    pub fn set_favourite(&self, song_id: &str, favourite: bool) -> Result<()> {
        if favourite {
            return self.rate_song(song_id, "love");
        }

        let kind = if song_id.starts_with("i.") {
            "library-songs"
        } else {
            "songs"
        };
        let path = format!("/v1/me/ratings/{kind}/{song_id}");
        let removed: std::result::Result<serde_json::Value, Error> =
            self.request(Method::DELETE, &path, &[], true, None);

        match removed {
            Err(Error::Rejected { status: 404, .. }) => {}

            other => {
                other?;
            }
        }
        Ok(())
    }

    pub fn song_ratings(&self, ids: &[String]) -> Result<serde_json::Value> {
        let (catalog, library): (Vec<String>, Vec<String>) =
            ids.iter().cloned().partition(|id| !id.starts_with("i."));
        let mut data = Vec::new();

        if !catalog.is_empty() {
            let response: serde_json::Value = self.request(
                Method::GET,
                "/v1/me/ratings/songs",
                &[("ids", catalog.join(","))],
                true,
                None,
            )?;

            data.extend(response["data"].as_array().into_iter().flatten().cloned());
        }

        if !library.is_empty() {
            let response: serde_json::Value = self.request(
                Method::GET,
                "/v1/me/ratings/library-songs",
                &[("ids", library.join(","))],
                true,
                None,
            )?;

            data.extend(response["data"].as_array().into_iter().flatten().cloned());
        }
        Ok(serde_json::json!({ "data": data }))
    }

    pub fn favourite_songs_playlist(&self) -> Result<Option<String>> {
        let query = [
            ("limit", "100".to_string()),
            ("extend[library-playlists]", "tags".to_string()),
        ];
        let mut path = "/v1/me/library/playlists".to_string();
        let mut seen = HashSet::new();

        while seen.insert(path.clone()) {
            let list: ResourceList<PlaylistResource> =
                self.request(Method::GET, &path, &query, true, None)?;
            let tagged = list.data.into_iter().find(|playlist| {
                playlist
                    .attributes
                    .tags
                    .iter()
                    .any(|tag| tag == "favorited")
            });

            if let Some(playlist) = tagged {
                return Ok(Some(playlist.id));
            }

            let Some(next) = list.next else { break };

            path = next;
        }
        Ok(None)
    }

    pub fn lyrics(&self, song_id: &str) -> Result<LyricsBody> {
        match self.lyrics_from("syllable-lyrics", song_id) {
            Ok(body) if body.ttml.is_some() => Ok(body),
            _ => self.lines(song_id),
        }
    }

    pub fn line_lyrics(&self, song_id: &str) -> Result<LyricsBody> {
        self.lines(song_id)
    }

    fn lines(&self, song_id: &str) -> Result<LyricsBody> {
        match self.lyrics_from("lyrics", song_id) {
            Err(Error::Rejected { status: 404, .. }) => Ok(LyricsBody::default()),
            other => other,
        }
    }

    fn lyrics_from(&self, kind: &str, song_id: &str) -> Result<LyricsBody> {
        let storefront = self.storefront();
        let response: LyricsResponse = self.request(
            Method::GET,
            &format!("/v1/catalog/{storefront}/songs/{song_id}/{kind}"),
            &[("l", self.language())],
            true,
            None,
        )?;
        Ok(response.into_body())
    }

    fn all_pages<T: DeserializeOwned>(&self, first: &str, needs_account: bool) -> Result<Vec<T>> {
        let mut items = Vec::new();
        let mut path = first.to_string();
        let mut seen = HashSet::new();

        while seen.insert(path.clone()) && seen.len() <= MAX_PAGES {
            let page: ResourceList<T> =
                self.request(Method::GET, &path, &[], needs_account, None)?;

            items.extend(page.data);

            let Some(next) = page.next else { break };

            path = next;
        }
        Ok(items)
    }
}

fn is_loopback_host(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

fn is_allowed_apple_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "apple.com" || lower.ends_with(".apple.com")
}

fn validate_target_url(target: &Url, configured: &Url) -> Result<()> {
    if !target.username().is_empty() || target.password().is_some() {
        return Err(Error::DisallowedUrl(target.to_string()));
    }

    let configured_loopback = is_loopback_host(configured);
    let scheme_ok = match target.scheme() {
        "https" => true,
        "http" => configured_loopback && is_loopback_host(target),
        _ => false,
    };

    if !scheme_ok || target.host().is_none() {
        return Err(Error::DisallowedUrl(target.to_string()));
    }

    let same_configured_host =
        target.host() == configured.host() || (configured_loopback && is_loopback_host(target));
    let apple_https =
        target.scheme() == "https" && target.host_str().is_some_and(is_allowed_apple_host);
    if same_configured_host || apple_https {
        Ok(())
    } else {
        Err(Error::DisallowedUrl(target.to_string()))
    }
}

pub fn account_cookie(user_token: &str, storefront: &str) -> String {
    format!("media-user-token={user_token}; itcouid={storefront}")
}

pub fn token_expiry(token: &str) -> Option<SystemTime> {
    web_token::jwt_expiry(token)
}
