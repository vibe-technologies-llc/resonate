use std::{io, sync::Arc, time::Duration};

use resonate_core::{MediaLocation, Service, SourceId, titles::Rating};
use resonate_providers::{
    Album, AlbumSongs, Artist, ArtistAlbums, ArtistNames, Choosing, Delivery, Error as SeamError,
    Extension, Found, Id, Identity, Listed, Named, Obtained, Opened, Opening, PlaysInPlace,
    Provider, ProviderOp, Result as SeamResult, Song, Streamed, not_offered,
};

use crate::{
    AppleClient, AudioFormat, ClientConfig, Error, KeySource, Result, SessionStore,
    link::AppleLink,
    model::{AlbumResource, ArtistResource, ArtworkUrl, SongResource},
    stream,
};

const APPLE_MUSIC: &str = "apple-music";
const DELIVERED_AS: &str = "m4a";
const STREAMED_AS: &str = "audio/mp4";
const SEARCH_AT_MOST: usize = 25;
const TRACKS_TRIED_AT_MOST: usize = 5;
const ARTWORK_SIDE: u32 = 600;

pub struct AppleMusic {
    source: SourceId,
    client: AppleClient,
    store: SessionStore,
    keys: Arc<dyn KeySource>,
    format: AudioFormat,
}

impl AppleMusic {
    pub fn from_session(store: SessionStore) -> Result<Self> {
        let session = store
            .load()
            .ok_or_else(|| Error::Session("no Apple Music session; sign in first".into()))?;
        let storefront = session_storefront(&session);
        let client = AppleClient::new(ClientConfig {
            storefront,
            ..ClientConfig::default()
        })?;

        client.set_credentials(session.credentials());

        let http = client.http_client();
        let cert_path = store
            .path()
            .parent()
            .map(|dir| dir.join("apple-music-cert.der"))
            .unwrap_or_else(|| std::path::PathBuf::from("apple-music-cert.der"));

        let keys = Arc::new(crate::FpsKeySource::new(http, store.clone(), cert_path));
        let source = SourceId::new(APPLE_MUSIC).unwrap_or_else(|_| SourceId::local());
        Ok(Self {
            source,
            client,
            store,
            keys,
            format: AudioFormat::HiRes,
        })
    }

    pub fn with_parts(
        client: AppleClient,
        store: SessionStore,
        keys: Arc<dyn KeySource>,
        format: AudioFormat,
    ) -> Self {
        let source = SourceId::new(APPLE_MUSIC).unwrap_or_else(|_| SourceId::local());
        Self {
            source,
            client,
            store,
            keys,
            format,
        }
    }

    pub fn unready(store: SessionStore) -> Self {
        let client = AppleClient::new(ClientConfig::default()).expect("apple client");
        let http = client.http_client();
        let cert_path = store
            .path()
            .parent()
            .map(|dir| dir.join("apple-music-cert.der"))
            .unwrap_or_else(|| std::path::PathBuf::from("apple-music-cert.der"));

        let keys = Arc::new(crate::FpsKeySource::new(http, store.clone(), cert_path));
        let source = SourceId::new(APPLE_MUSIC).unwrap_or_else(|_| SourceId::local());
        Self {
            source,
            client,
            store,
            keys,
            format: AudioFormat::HiRes,
        }
    }

    pub fn with_format(mut self, format: AudioFormat) -> Self {
        self.format = format;
        self
    }

    pub fn session(&self) -> Result<crate::Session> {
        self.store
            .load()
            .ok_or_else(|| Error::Session("no Apple Music session; sign in first".into()))
    }

    fn ready(&self) -> Result<()> {
        let session = self.session()?;

        self.client.set_credentials(session.credentials());
        self.client
            .ensure_token(crate::web_token::DEFAULT_REFRESH_SKEW)?;
        self.client.set_storefront(&session_storefront(&session));

        let credentials = self.client.credentials();

        if credentials.developer_token != session.developer_token
            && !credentials.developer_token.is_empty()
        {
            let mut updated = session;

            updated.developer_token = credentials.developer_token;
            updated.expires_at = credentials.expires_at.and_then(|time| {
                time.duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|duration| duration.as_secs())
            });
            self.store.save(&updated)?;
        }
        Ok(())
    }

    fn seam(&self, op: ProviderOp, error: Error) -> SeamError {
        seam(&self.source, op, error)
    }

    fn seam_find(&self, op: ProviderOp, error: Error) -> SeamError {
        if let Error::Rejected { status: 404, .. } = &error {
            return SeamError::TurnedAway {
                provider: self.source.clone(),
                op,
                code: 404,
            };
        }
        self.seam(op, error)
    }

    fn cover_url_for(&self, cover: &Id) -> Result<Option<String>> {
        let text = cover.as_str();
        let artwork = |artwork: Option<&ArtworkUrl>| {
            artwork.map(|artwork| artwork.sized(ARTWORK_SIDE, ARTWORK_SIDE))
        };

        if let Some(id) = text.strip_prefix("album:") {
            return Ok(artwork(self.client.album(id)?.attributes.artwork.as_ref()));
        }

        if let Some(id) = text.strip_prefix("artist:") {
            return Ok(artwork(self.client.artist(id)?.attributes.artwork.as_ref()));
        }

        if let Some(id) = text.strip_prefix("playlist:") {
            return Ok(artwork(
                self.client.playlist(id)?.attributes.artwork.as_ref(),
            ));
        }

        if let Some(id) = text.strip_prefix("song:") {
            let song = self.client.song(id)?;

            if let Some(album) = song
                .relationships
                .albums
                .data
                .first()
                .or_else(|| song.relationships.album.data.first())
            {
                if let Some(found) = artwork(album.attributes.artwork.as_ref()) {
                    return Ok(Some(found));
                }
            }

            return Ok(artwork(song.attributes.artwork.as_ref()));
        }
        Ok(None)
    }

    fn song_of(resource: SongResource) -> Option<Song> {
        let id = Id::new(resource.playback_id())?;
        let attributes = resource.attributes;
        let title = attributes.name;
        let artists = ArtistNames::of(attributes.artist_name.split(", "));

        let rating = Rating::of(
            match attributes.content_rating.as_deref() {
                Some("explicit") => Some(Rating::Explicit),
                Some("clean") => Some(Rating::Clean),
                _ => None,
            },
            &title,
            None,
        );
        let cover = resource
            .relationships
            .albums
            .data
            .first()
            .or_else(|| resource.relationships.album.data.first())
            .and_then(|album| Id::new(&album.id))
            .and_then(|id| Id::new(&format!("album:{id}")));
        Some(Song {
            id,
            title,
            artists,
            album: (!attributes.album_name.is_empty()).then_some(attributes.album_name),
            disc: attributes.disc_number,
            track: attributes.track_number,
            length: attributes.duration_in_millis.map(Duration::from_millis),
            suffix: Some(DELIVERED_AS.to_string()),
            cover,
            favourite: None,
            rating,
        })
    }

    fn album_of(resource: &AlbumResource) -> Option<Album> {
        let attributes = &resource.attributes;
        let rating = Rating::of(None, &attributes.name, None);
        Some(Album {
            id: Id::new(&resource.id)?,
            name: attributes.name.clone(),
            artist: (!attributes.artist_name.is_empty()).then(|| attributes.artist_name.clone()),
            year: attributes
                .release_date
                .as_deref()
                .and_then(|date| date.get(..4))
                .and_then(|year| year.parse().ok()),
            songs: attributes.track_count.or_else(|| {
                let count = resource.track_list().data.len() as u32;
                (count > 0).then_some(count)
            }),
            cover: Id::new(&format!("album:{}", resource.id)),
            rating,
        })
    }

    fn artist_of(resource: &ArtistResource) -> Option<Artist> {
        Some(Artist {
            id: Id::new(&resource.id)?,
            name: resource.attributes.name.clone(),
            albums: None,
            cover: Id::new(&format!("artist:{}", resource.id)),
        })
    }

    fn album_songs(&self, resource: AlbumResource) -> Result<AlbumSongs> {
        let album =
            Self::album_of(&resource).ok_or_else(|| Error::NoRendition(resource.id.clone()))?;
        let songs = resource
            .track_list()
            .data
            .iter()
            .cloned()
            .filter_map(Self::song_of)
            .collect();
        Ok(AlbumSongs { album, songs })
    }

    fn found_from_search(&self, body: crate::model::SearchResponseBody) -> Found {
        let albums = body.albums.map(|list| list.data).unwrap_or_default();
        let artists = body.artists.map(|list| list.data).unwrap_or_default();
        let songs = body.songs.map(|list| list.data).unwrap_or_default();
        let playlists = body.playlists.map(|list| list.data).unwrap_or_default();
        Found {
            artists: artists.iter().filter_map(Self::artist_of).collect(),
            albums: albums.iter().filter_map(Self::album_of).collect(),
            songs: songs.into_iter().filter_map(Self::song_of).collect(),
            mixes: playlists.into_iter().filter_map(Self::mix_of).collect(),
        }
    }

    fn mix_of(resource: crate::model::PlaylistResource) -> Option<resonate_providers::Mix> {
        use resonate_providers::Mix;
        Some(Mix {
            id: Id::new(&resource.id)?,
            name: resource.attributes.name.clone(),
            subtitle: resource
                .attributes
                .curator_name
                .or_else(|| {
                    resource
                        .attributes
                        .description
                        .as_ref()
                        .map(|text| text.text().to_owned())
                })
                .filter(|text| !text.trim().is_empty()),
        })
    }

    fn playlist_songs(&self, id: &Id, op: ProviderOp) -> SeamResult<resonate_providers::MixSongs> {
        self.ready().map_err(|error| self.seam(op, error))?;

        let playlist = self
            .client
            .playlist(id.as_str())
            .map_err(|error| self.seam(op, error))?;
        let mix = Self::mix_of(playlist.clone()).ok_or_else(|| not_offered(&self.source, op))?;
        let songs = playlist
            .track_list()
            .data
            .iter()
            .cloned()
            .filter_map(Self::song_of)
            .collect();
        Ok(resonate_providers::MixSongs { mix, songs })
    }

    fn tracks_for(&self, identity: &Identity) -> SeamResult<Vec<Id>> {
        let mut choosing = Choosing::default();
        let wordings = identity.wordings();

        for words in &wordings {
            let searched = self
                .client
                .search(words, "songs", SEARCH_AT_MOST as u32)
                .map_err(|error| self.seam_find(ProviderOp::Search, error))?;
            let songs = searched.songs.map(|list| list.data).unwrap_or_default();

            for song in songs {
                let Some(id) = Id::new(song.playback_id()) else {
                    continue;
                };
                let attributes = &song.attributes;
                let listed = Listed {
                    isrcs: attributes.isrc.as_deref().into_iter().collect(),
                    title: attributes.name.as_str(),
                    version: None,
                    artists: attributes.artist_name.split(", ").collect(),
                    length: attributes.duration_in_millis.map(Duration::from_millis),
                    stated: match attributes.content_rating.as_deref() {
                        Some("explicit") => Some(Rating::Explicit),
                        Some("clean") => Some(Rating::Clean),
                        _ => None,
                    },
                };

                choosing.weigh(identity, &listed, id);
            }

            if choosing.holds_a_taken_listing() {
                break;
            }
        }
        Ok(choosing
            .ranked()
            .into_iter()
            .map(|(id, _)| id)
            .take(TRACKS_TRIED_AT_MOST)
            .collect())
    }

    fn open_reader(&self, id: &str) -> Result<stream::HlsReader> {
        self.ready()?;
        Ok(stream::open_stream(
            &self.client,
            Arc::clone(&self.keys),
            id,
            None,
            self.format,
            true,
        )?
        .open_reader())
    }

    fn linked_id(identity: &Identity) -> Option<String> {
        let link = identity.track_on(Service::AppleMusic)?;
        match AppleLink::parse(link)? {
            AppleLink::Song(id) => Some(id),
            AppleLink::Album { song, id } => song.or(Some(id)),
            _ => None,
        }
    }

    fn delivered(&self, id: Id) -> SeamResult<Option<Delivery>> {
        let key = id.as_str().to_owned();
        let store = self.store.clone();
        let keys = Arc::clone(&self.keys);
        let format = self.format;
        let source = self.source.clone();
        Ok(Some(Delivery::Stream {
            key: format!("track/{}", id.as_str()).into_boxed_str(),
            extension: Extension::new(DELIVERED_AS)?,
            opening: Opening::new(move || {
                let reader = open_reader_from(&store, keys, format, &key)
                    .map_err(|error| seam(&source, ProviderOp::Download, error))?;
                Ok(Opened::Reading {
                    reader: Box::new(reader),
                    length: None,
                })
            }),
        }))
    }
}

fn session_storefront(session: &crate::Session) -> String {
    session
        .storefront
        .as_deref()
        .and_then(|value| crate::auth::catalog_storefront(Some(value)))
        .or_else(|| {
            session
                .storefront
                .clone()
                .filter(|value| value.len() == 2 && value.chars().all(|c| c.is_ascii_alphabetic()))
        })
        .unwrap_or_else(|| "us".to_string())
}

fn seam(provider: &SourceId, op: ProviderOp, error: Error) -> SeamError {
    match error {
        Error::Rejected { status: 401, .. } => SeamError::Unwelcome {
            provider: provider.clone(),
            op,
            code: 401,
        },

        Error::KeyRefused(_) => SeamError::Unwelcome {
            provider: provider.clone(),
            op,
            code: 402,
        },

        Error::Rejected { status, .. } => SeamError::Refused {
            provider: provider.clone(),
            op,
            status,
        },

        Error::NoRendition(_) | Error::BadToken | Error::TokenNotFound => not_offered(provider, op),

        Error::NoUserToken | Error::Session(_) => SeamError::Unwelcome {
            provider: provider.clone(),
            op,
            code: 401,
        },

        other => SeamError::Io {
            provider: provider.clone(),
            op,
            source: io::Error::other(other.to_string()),
        },
    }
}

fn open_reader_from(
    store: &SessionStore,
    keys: Arc<dyn KeySource>,
    format: AudioFormat,
    id: &str,
) -> Result<stream::HlsReader> {
    let session = store
        .load()
        .ok_or_else(|| Error::Session("no Apple Music session".into()))?;
    let client = AppleClient::new(ClientConfig {
        storefront: session_storefront(&session),
        ..ClientConfig::default()
    })?;

    client.set_credentials(session.credentials());
    client.ensure_token(crate::web_token::DEFAULT_REFRESH_SKEW)?;
    client.set_storefront(&session_storefront(&session));

    let credentials = client.credentials();

    if credentials.developer_token != session.developer_token
        && !credentials.developer_token.is_empty()
    {
        let mut updated = session;

        updated.developer_token = credentials.developer_token;
        updated.expires_at = credentials.expires_at.and_then(|time| {
            time.duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|duration| duration.as_secs())
        });
        store.save(&updated)?;
    }
    Ok(stream::open_stream(&client, keys, id, None, format, false)?.open_reader())
}

impl PlaysInPlace for AppleMusic {
    fn scheme(&self) -> &SourceId {
        &self.source
    }

    fn title(&self) -> &'static str {
        "Apple Music"
    }

    fn artists(&self) -> SeamResult<Vec<Artist>> {
        Ok(Vec::new())
    }

    fn artist(&self, id: &Id) -> SeamResult<ArtistAlbums> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;

        let resource = self
            .client
            .artist(id.as_str())
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;
        let artist = Self::artist_of(&resource)
            .ok_or_else(|| not_offered(&self.source, ProviderOp::Browse))?;
        let albums = self
            .client
            .artist_albums(id.as_str())
            .map_err(|error| self.seam(ProviderOp::Browse, error))?
            .iter()
            .filter_map(Self::album_of)
            .collect();
        Ok(ArtistAlbums { artist, albums })
    }

    fn album(&self, id: &Id) -> SeamResult<AlbumSongs> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;

        let album = self
            .client
            .album(id.as_str())
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;
        self.album_songs(album)
            .map_err(|error| self.seam(ProviderOp::Browse, error))
    }

    fn search(&self, words: &str) -> SeamResult<Found> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Search, error))?;

        let body = self
            .client
            .search(
                words,
                "songs,albums,artists,playlists",
                SEARCH_AT_MOST as u32,
            )
            .map_err(|error| self.seam(ProviderOp::Search, error))?;
        Ok(self.found_from_search(body).explicit_first())
    }

    fn mix(&self, id: &Id) -> SeamResult<resonate_providers::MixSongs> {
        self.playlist_songs(id, ProviderOp::Browse)
    }

    fn streamed(&self, song: &Id) -> SeamResult<Streamed> {
        let reader = self
            .open_reader(song.as_str())
            .map_err(|error| self.seam(ProviderOp::Stream, error))?;
        Ok(Streamed::onward(reader, Some(STREAMED_AS.to_string())))
    }

    fn cover(&self, cover: &Id, _side: u32) -> SeamResult<Vec<u8>> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Cover, error))?;

        let url = self
            .cover_url_for(cover)
            .map_err(|error| self.seam(ProviderOp::Cover, error))?
            .ok_or_else(|| not_offered(&self.source, ProviderOp::Cover))?;
        let response = self
            .client
            .http_client()
            .get(url)
            .send()
            .map_err(|error| self.seam(ProviderOp::Cover, error))?;

        if !response.status().is_success() {
            return Err(self.seam(
                ProviderOp::Cover,
                Error::Rejected {
                    status: response.status().as_u16(),
                    body: String::new(),
                },
            ));
        }
        response
            .bytes()
            .map_err(|error| self.seam(ProviderOp::Cover, error))
    }

    fn cover_of(&self, named: &Named) -> SeamResult<Id> {
        let text = match named {
            Named::Song(id) => format!("song:{}", id.as_str()),
            Named::Album(id) => format!("album:{}", id.as_str()),
            Named::Artist(id) => format!("artist:{}", id.as_str()),
            Named::Mix(id) => format!("playlist:{}", id.as_str()),
        };
        Id::new(&text).ok_or_else(|| not_offered(&self.source, ProviderOp::Cover))
    }

    fn favourites(&self) -> SeamResult<Found> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Browse, error))?;

        let songs = match self.client.all_library_songs() {
            Ok(songs) => songs,
            Err(Error::Rejected {
                status: 401 | 403 | 404,
                ..
            }) => Vec::new(),
            Err(error) => return Err(self.seam(ProviderOp::Browse, error)),
        };
        let playlists = match self.client.library_playlists(50) {
            Ok(playlists) => playlists,
            Err(Error::Rejected {
                status: 401 | 403 | 404,
                ..
            }) => Vec::new(),
            Err(error) => return Err(self.seam(ProviderOp::Browse, error)),
        };
        Ok(Found {
            songs: songs.into_iter().filter_map(Self::song_of).collect(),
            mixes: playlists.into_iter().filter_map(Self::mix_of).collect(),
            ..Found::default()
        })
    }

    fn keeps_favourites(&self) -> bool {
        true
    }

    fn keeps_songs(&self) -> bool {
        true
    }

    fn favour(&self, song: &Id, favoured: bool) -> SeamResult<()> {
        self.ready()
            .map_err(|error| self.seam(ProviderOp::Favourite, error))?;
        self.client
            .set_favourite(song.as_str(), favoured)
            .map_err(|error| self.seam(ProviderOp::Favourite, error))
    }

    fn named_by(&self, location: &MediaLocation) -> Option<Named> {
        Named::read(location, &self.source)
    }
}

impl Provider for AppleMusic {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn find(&self, identity: &Identity) -> SeamResult<Obtained> {
        let linked = Self::linked_id(identity)
            .and_then(|id| Id::new(&id))
            .filter(|id| {
                !identity.finds_gone(&MediaLocation::new(
                    self.source.clone(),
                    format!("track/{}", id.as_str()),
                ))
            });

        if let Some(id) = &linked {
            if let Some(delivery) = self.delivered(id.clone())? {
                return Ok(Obtained::Found(delivery));
            }
        }

        if !identity.may_be_listed() {
            return Ok(Obtained::Nothing);
        }

        self.ready()
            .map_err(|error| self.seam(ProviderOp::Search, error))?;

        for id in self.tracks_for(identity)? {
            if linked.as_ref().is_some_and(|linked| *linked == id) {
                continue;
            }

            if let Some(delivery) = self.delivered(id)? {
                return Ok(Obtained::Found(delivery));
            }
        }
        Ok(Obtained::Nothing)
    }
}
