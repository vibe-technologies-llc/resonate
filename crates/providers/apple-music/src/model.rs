use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SongAttributes {
    #[serde(rename = "dateAdded", skip_serializing_if = "Option::is_none")]
    pub date_added: Option<String>,
    pub name: String,
    #[serde(rename = "artistName")]
    pub artist_name: String,
    #[serde(rename = "albumName")]
    pub album_name: String,
    #[serde(rename = "durationInMillis")]
    pub duration_in_millis: Option<u64>,
    #[serde(rename = "trackNumber")]
    pub track_number: Option<u32>,
    #[serde(rename = "discNumber")]
    pub disc_number: Option<u32>,
    #[serde(rename = "genreNames")]
    pub genre_names: Vec<String>,
    #[serde(rename = "releaseDate")]
    pub release_date: Option<String>,
    #[serde(rename = "hasLyrics")]
    pub has_lyrics: Option<bool>,
    pub isrc: Option<String>,
    pub artwork: Option<ArtworkUrl>,
    #[serde(rename = "extendedAssetUrls")]
    pub extended_asset_urls: Option<ExtendedAssetUrls>,
    #[serde(rename = "playParams")]
    pub play_params: Option<PlayParams>,
    pub url: Option<String>,
    #[serde(rename = "contentRating")]
    pub content_rating: Option<String>,
    #[serde(rename = "audioTraits")]
    pub audio_traits: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SongRelationships {
    pub catalog: ResourceList<SongResource>,
    pub albums: ResourceList<AlbumResource>,
    pub album: ResourceList<AlbumResource>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ExtendedAssetUrls {
    #[serde(rename = "enhancedHls")]
    pub enhanced_hls: Option<String>,
    pub plus: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PlayParams {
    pub id: Option<String>,
    pub kind: Option<String>,
    #[serde(rename = "catalogId")]
    pub catalog_id: Option<String>,
    #[serde(rename = "globalId")]
    pub global_id: Option<String>,
    #[serde(rename = "isLibrary")]
    pub is_library: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ArtworkUrl {
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(rename = "bgColor")]
    pub bg_color: Option<String>,
}

impl ArtworkUrl {
    pub fn sized(&self, width: u32, height: u32) -> String {
        self.url
            .replace("{w}", &width.to_string())
            .replace("{h}", &height.to_string())
            .replace("{c}", "bb")
            .replace("{f}", "jpg")
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SongResource {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub attributes: SongAttributes,
    #[serde(default)]
    pub relationships: SongRelationships,
}

impl SongResource {
    pub fn playback_id(&self) -> &str {
        let is_library = self.id.starts_with("i.")
            || self.kind.as_deref() == Some("library-songs")
            || self
                .attributes
                .play_params
                .as_ref()
                .and_then(|params| params.is_library)
                .unwrap_or(false);

        if is_library {
            if let Some(catalog_id) = self
                .attributes
                .play_params
                .as_ref()
                .and_then(|params| params.catalog_id.as_deref())
            {
                return catalog_id;
            }
        }
        &self.id
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct AlbumResource {
    pub id: String,
    #[serde(default)]
    pub attributes: AlbumAttributes,
    #[serde(default)]
    pub relationships: ResourceRelationships,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct AlbumAttributes {
    pub name: String,
    #[serde(rename = "artistName")]
    pub artist_name: String,
    #[serde(rename = "trackCount")]
    pub track_count: Option<u32>,
    #[serde(rename = "releaseDate")]
    pub release_date: Option<String>,
    #[serde(rename = "dateAdded")]
    pub date_added: Option<String>,
    pub artwork: Option<ArtworkUrl>,
    #[serde(default)]
    pub tracks: ResourceList<SongResource>,
    #[serde(rename = "genreNames")]
    pub genre_names: Vec<String>,
    #[serde(rename = "audioTraits")]
    pub audio_traits: Vec<String>,
    #[serde(rename = "editorialNotes")]
    pub editorial_notes: Option<Description>,
    pub copyright: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ArtistResource {
    pub id: String,
    #[serde(default)]
    pub attributes: ArtistAttributes,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ArtistAttributes {
    pub name: String,
    pub artwork: Option<ArtworkUrl>,
    #[serde(rename = "genreNames")]
    pub genre_names: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PlaylistResource {
    pub id: String,
    #[serde(default)]
    pub attributes: PlaylistAttributes,
    #[serde(default)]
    pub relationships: ResourceRelationships,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PlaylistAttributes {
    pub name: String,
    pub description: Option<Description>,
    pub artwork: Option<ArtworkUrl>,
    #[serde(rename = "trackCount")]
    pub track_count: Option<u32>,
    #[serde(default)]
    pub tracks: ResourceList<SongResource>,
    #[serde(rename = "curatorName")]
    pub curator_name: Option<String>,
    #[serde(rename = "lastModifiedDate")]
    pub last_modified_date: Option<String>,
    #[serde(rename = "dateAdded")]
    pub date_added: Option<String>,
    pub copyright: Option<String>,
    pub tags: Vec<String>,
    #[serde(rename = "canEdit")]
    pub can_edit: bool,
    #[serde(rename = "isPublic")]
    pub is_public: Option<bool>,
    #[serde(rename = "hasCatalog")]
    pub has_catalog: Option<bool>,
    #[serde(rename = "playParams")]
    pub play_params: Option<PlayParams>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Description {
    Plain(String),
    Structured {
        short: Option<String>,
        standard: Option<String>,
    },
}

impl Description {
    pub fn text(&self) -> &str {
        match self {
            Self::Plain(text) => text,

            Self::Structured { standard, short } => {
                standard.as_deref().or(short.as_deref()).unwrap_or_default()
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(bound(
    deserialize = "T: serde::Deserialize<'de>",
    serialize = "T: serde::Serialize"
))]
pub struct ResourceList<T> {
    #[serde(default)]
    pub data: Vec<T>,
    #[serde(default, deserialize_with = "a_path_or_nothing")]
    pub next: Option<String>,
    #[serde(default, deserialize_with = "a_path_or_nothing")]
    pub href: Option<String>,
}

fn a_path_or_nothing<'de, D: Deserializer<'de>>(
    reader: D,
) -> std::result::Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(reader)? {
        serde_json::Value::String(path) => Some(path),
        _ => None,
    })
}

impl<T> Default for ResourceList<T> {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            next: None,
            href: None,
        }
    }
}

impl<T> ResourceList<T> {
    pub fn next_offset(&self, offset: u32, limit: u32) -> Option<u32> {
        let Some(next) = &self.next else {
            let count = self.data.len() as u32;

            return (count >= limit).then(|| offset.saturating_add(count));
        };
        let (_, query) = next.split_once('?')?;
        query
            .split('&')
            .find_map(|pair| pair.strip_prefix("offset="))?
            .parse()
            .ok()
            .filter(|start| *start > offset)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ResourceRelationships {
    pub tracks: ResourceList<SongResource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog: Option<Box<ResourceList<CatalogReference>>>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CatalogReference {
    pub id: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SearchResponse {
    pub results: SearchResponseBody,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SearchResponseBody {
    pub songs: Option<ResourceList<SongResource>>,
    pub albums: Option<ResourceList<AlbumResource>>,
    pub artists: Option<ResourceList<ArtistResource>>,
    pub playlists: Option<ResourceList<PlaylistResource>>,
    pub stations: Option<ResourceList<StationResource>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StationFormat {
    Tracks,
    Stream,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct StationResource {
    pub id: String,
    #[serde(default)]
    pub attributes: StationAttributes,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct StationAttributes {
    pub name: String,
    #[serde(rename = "isLive")]
    pub is_live: bool,
    pub artwork: Option<ArtworkUrl>,
    #[serde(rename = "editorialNotes")]
    pub editorial_notes: StationNotes,
    #[serde(rename = "durationInMillis")]
    pub duration_in_millis: Option<u64>,
    #[serde(rename = "playParams")]
    pub play_params: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct StationNotes {
    pub tagline: Option<String>,
    pub short: Option<String>,
}

impl StationResource {
    pub fn format(&self) -> StationFormat {
        self.attributes
            .play_params
            .get("format")
            .and_then(|format| StationFormat::deserialize(format).ok())
            .unwrap_or(StationFormat::Unknown)
    }

    pub fn is_sent_by_apple(&self) -> bool {
        self.attributes.play_params.get("hasDrm") == Some(&serde_json::Value::Bool(true))
    }

    pub fn is_playable(&self) -> bool {
        match self.format() {
            StationFormat::Tracks => true,
            StationFormat::Stream => self.is_sent_by_apple(),
            StationFormat::Unknown => false,
        }
    }
}

impl AlbumResource {
    pub fn track_list(&self) -> &ResourceList<SongResource> {
        if self.relationships.tracks.data.is_empty() && !self.attributes.tracks.data.is_empty() {
            &self.attributes.tracks
        } else {
            &self.relationships.tracks
        }
    }
}

impl PlaylistResource {
    pub fn track_list(&self) -> &ResourceList<SongResource> {
        if self.relationships.tracks.data.is_empty() && !self.attributes.tracks.data.is_empty() {
            &self.attributes.tracks
        } else {
            &self.relationships.tracks
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct LyricsBody {
    pub ttml: Option<String>,
    pub language: Option<String>,
    #[serde(rename = "hasTimeSyncedLyrics")]
    pub has_time_synced_lyrics: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LyricsResponse {
    pub data: Vec<LyricsResource>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LyricsResource {
    pub attributes: LyricsBody,
}

impl LyricsResponse {
    pub fn into_body(self) -> LyricsBody {
        self.data
            .into_iter()
            .next()
            .map(|resource| resource.attributes)
            .unwrap_or_default()
    }
}
