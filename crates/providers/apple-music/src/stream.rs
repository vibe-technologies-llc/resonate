use std::{
    collections::HashMap,
    io::{self, Read},
    sync::Arc,
    time::Duration,
};

use parking_lot::Mutex;
use resonate_core::SourceId;
use resonate_providers::{Error as SeamError, ProviderOp};
use url::Url;

use crate::{
    Error, Result,
    auth::fps::ContentKey,
    client::AppleClient,
    fetch::{self, PreparedPlaylist},
    key_source::KeySource,
    manifest::Segment,
    quality::{AudioFormat, SourceQuality},
    tagged::{self, Tagged},
};

struct SegmentCache {
    segments: Mutex<HashMap<usize, Arc<Vec<u8>>>>,
}

impl Default for SegmentCache {
    fn default() -> Self {
        Self {
            segments: Mutex::new(HashMap::new()),
        }
    }
}

impl SegmentCache {
    fn get(&self, index: usize) -> Option<Arc<Vec<u8>>> {
        self.segments.lock().get(&index).cloned()
    }

    fn insert(&self, index: usize, bytes: Arc<Vec<u8>>) {
        self.segments.lock().insert(index, bytes);
    }
}

const APPLE_MUSIC: &str = "apple-music";

fn source() -> SourceId {
    SourceId::new(APPLE_MUSIC).unwrap_or_else(|_| SourceId::local())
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

        Error::NoRendition(_) | Error::BadToken | Error::TokenNotFound => {
            resonate_providers::not_offered(provider, op)
        }

        Error::NoUserToken | Error::Session(_) => SeamError::Unwelcome {
            provider: provider.clone(),
            op,
            code: 401,
        },

        other => SeamError::Io {
            provider: provider.clone(),
            op,
            source: std::io::Error::other(other.to_string()),
        },
    }
}

pub struct StreamPlan {
    source: SourceId,
    http: crate::shim::Client,
    keys: Arc<dyn KeySource>,
    adam_id: String,
    media_base: Url,
    segments: Vec<Segment>,
    init: Vec<u8>,
    tencs: HashMap<u32, crate::fmp4::Tenc>,
    quality: SourceQuality,
    duration: Option<Duration>,
    starts: Vec<Duration>,
    key_cache: Mutex<HashMap<String, ContentKey>>,
    cache: Option<Arc<SegmentCache>>,
}

impl StreamPlan {
    pub(crate) fn from_resolved(
        http: crate::shim::Client,
        resolved: ResolvedPlaylist,
        cache_segments: bool,
    ) -> Arc<Self> {
        let PreparedPlaylist {
            quality,
            media,
            media_base,
            init,
            tencs,
            duration,
        } = resolved.prepared;
        let mut starts = Vec::with_capacity(media.segments.len());
        let mut elapsed = Duration::ZERO;

        for segment in &media.segments {
            starts.push(elapsed);
            elapsed += Duration::from_secs_f64(segment.duration.unwrap_or(0.0).max(0.0));
        }

        let total = duration.max(elapsed);
        Arc::new(Self {
            source: source(),
            http,
            keys: resolved.keys,
            adam_id: resolved.adam_id,
            media_base,
            segments: media.segments,
            init,
            tencs,
            quality,
            duration: Some(total),
            starts,
            key_cache: Mutex::new(HashMap::new()),
            cache: cache_segments.then(|| Arc::new(SegmentCache::default())),
        })
    }

    pub fn quality(&self) -> SourceQuality {
        self.quality
    }

    pub fn duration(&self) -> Option<Duration> {
        self.duration
    }

    pub fn seek_position(&self, to: Duration) -> (usize, Duration) {
        let mut index = 0usize;

        for (candidate, start) in self.starts.iter().enumerate() {
            if *start <= to {
                index = candidate;
            } else {
                break;
            }
        }

        let offset = to.saturating_sub(self.starts[index]);
        (index, offset)
    }

    fn key_for(&self, uri: &str) -> Result<ContentKey> {
        if let Some(key) = self.key_cache.lock().get(uri).cloned() {
            return Ok(key);
        }

        let key = self.keys.key(&self.adam_id, uri)?;

        self.key_cache.lock().insert(uri.to_string(), key.clone());
        Ok(key)
    }

    fn clear_segment(&self, index: usize) -> Result<Arc<Vec<u8>>> {
        if let Some(cache) = &self.cache {
            if let Some(cached) = cache.get(index) {
                return Ok(cached);
            }
        }

        let segment = self.segments.get(index).ok_or_else(|| {
            Error::Manifest(format!("segment {index} outside the media playlist"))
        })?;
        let raw = fetch::get_segment(&self.http, segment, &self.media_base)?;
        let key = match &segment.key {
            Some(uri) => Some(self.key_for(uri)?),
            None => None,
        };
        let clear = match key {
            Some(key) => Arc::new(fetch::decrypt_segment(&raw, &key, &self.tencs)?.bytes),
            None => Arc::new(raw.to_vec()),
        };

        if let Some(cache) = &self.cache {
            cache.insert(index, Arc::clone(&clear));
        }
        Ok(clear)
    }

    pub fn open_reader(self: &Arc<Self>) -> HlsReader {
        HlsReader {
            plan: Arc::clone(self),
            next_segment: 0,
            init_sent: false,
            pending: Vec::new(),
            offset: 0,
        }
    }

    pub fn open_at(self: &Arc<Self>, start_index: usize) -> HlsReader {
        HlsReader {
            plan: Arc::clone(self),
            next_segment: start_index,
            init_sent: false,
            pending: Vec::new(),
            offset: 0,
        }
    }
}

pub struct HlsReader {
    plan: Arc<StreamPlan>,
    next_segment: usize,
    init_sent: bool,
    pending: Vec<u8>,
    offset: usize,
}

impl Read for HlsReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        loop {
            if self.offset < self.pending.len() {
                let take = buffer.len().min(self.pending.len() - self.offset);

                buffer[..take].copy_from_slice(&self.pending[self.offset..self.offset + take]);
                self.offset += take;

                if self.offset >= self.pending.len() {
                    self.pending.clear();
                    self.offset = 0;
                }

                return Ok(take);
            }

            if !self.init_sent {
                self.pending = self.plan.init.clone();
                self.init_sent = true;

                if self.pending.is_empty() {
                    continue;
                }

                continue;
            }

            if self.next_segment >= self.plan.segments.len() {
                return Ok(0);
            }

            let index = self.next_segment;

            self.next_segment += 1;
            match self.plan.clear_segment(index) {
                Ok(bytes) => {
                    self.pending = bytes.as_ref().clone();
                    self.offset = 0;
                }

                Err(error) => {
                    return Err(io::Error::other(seam(
                        &self.plan.source,
                        ProviderOp::Download,
                        error,
                    )));
                }
            }
        }
    }
}

pub struct ResolvedPlaylist {
    pub prepared: PreparedPlaylist,
    pub adam_id: String,
    pub keys: Arc<dyn KeySource>,
}

struct PrimedKeys {
    ready: HashMap<String, ContentKey>,
    source: Arc<dyn KeySource>,
}

impl KeySource for PrimedKeys {
    fn key(&self, adam_id: &str, uri: &str) -> Result<ContentKey> {
        match self.ready.get(uri) {
            Some(key) => Ok(key.clone()),
            None => self.source.key(adam_id, uri),
        }
    }

    fn describe(&self) -> String {
        self.source.describe()
    }
}

fn prime_keys(
    source: Arc<dyn KeySource>,
    adam_id: &str,
    uris: &[String],
) -> Result<Arc<dyn KeySource>> {
    let mut ready = HashMap::new();
    let mut seen = std::collections::HashSet::new();

    for uri in uris {
        if !seen.insert(uri) {
            continue;
        }
        match source.key(adam_id, uri) {
            Ok(key) => {
                ready.insert(uri.clone(), key);
            }

            Err(refused @ (Error::KeyRefused(_) | Error::Busy { .. })) => return Err(refused),
            Err(_) => {}
        }
    }
    Ok(Arc::new(PrimedKeys { ready, source }))
}

pub fn resolve_playlist(
    client: &AppleClient,
    keys: Arc<dyn KeySource>,
    song_id: &str,
    preferred: Option<&SourceQuality>,
    format: AudioFormat,
) -> Result<ResolvedPlaylist> {
    let http = client.http_client();
    let song = client.song(song_id)?;
    let master_url = song
        .attributes
        .extended_asset_urls
        .as_ref()
        .and_then(|urls| urls.enhanced_hls.as_deref())
        .ok_or_else(|| Error::NoRendition(song_id.to_string()))?;

    let mut prepared = fetch::prepare_playlist(&http, master_url, preferred, format)?;

    prepared.init = tagged::with_tags(&prepared.init, &Tagged::of_a_song(&song))?;

    let keys = prime_keys(keys, song_id, &prepared.media.keys)?;
    Ok(ResolvedPlaylist {
        prepared,
        adam_id: song_id.to_string(),
        keys,
    })
}

pub fn open_stream(
    client: &AppleClient,
    keys: Arc<dyn KeySource>,
    song_id: &str,
    preferred: Option<SourceQuality>,
    format: AudioFormat,
    cache_segments: bool,
) -> Result<Arc<StreamPlan>> {
    let http = client.http_client();
    let resolved = resolve_playlist(client, keys, song_id, preferred.as_ref(), format)?;
    Ok(StreamPlan::from_resolved(http, resolved, cache_segments))
}

pub fn open_reader(
    client: &AppleClient,
    keys: Arc<dyn KeySource>,
    song_id: &str,
    preferred: Option<SourceQuality>,
    format: AudioFormat,
) -> Result<HlsReader> {
    Ok(open_stream(client, keys, song_id, preferred, format, true)?.open_reader())
}
