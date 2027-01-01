use std::{
    collections::HashMap,
    io::{self, Read},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::Value;
use url::Url;

use crate::{
    AppleClient, ChannelLayout, Codec, Error, KeySource, Result, SampleKind, SourceQuality,
    auth::fps::ContentKey,
    fetch::{self, PreparedPlaylist},
    fmp4::Tenc,
    manifest::{self, MediaPlaylist, Segment},
    model::StationResource,
    shim::{Client, Method},
    stream::{ResolvedPlaylist, StreamPlan},
    tagged::{self, Tagged},
    web_keys::{Licensed, WebKeys, may_pass},
};

const RADIO_AAC: SourceQuality = SourceQuality {
    codec: Codec::Aac,
    sample_kind: SampleKind::S16,
    sample_rate: 44_100,
    channels: ChannelLayout::Stereo,
    bitrate: Some(256_000),
    dolby: false,
};

const SEGMENTS_BEHIND_THE_NEWEST: u64 = 3;
const SEGMENTS_HELD_AHEAD: usize = 1;
const ASKED_AGAIN_AT_LEAST_AFTER: Duration = Duration::from_secs(1);
const ASKED_AGAIN_AT_MOST_AFTER: Duration = Duration::from_secs(4);
const OFF_THE_AIR_AFTER: Duration = Duration::from_secs(60);

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Assets {
    results: AssetList,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AssetList {
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    url: String,
    #[serde(rename = "keyServerUrl")]
    licence_url: String,
    #[serde(rename = "fairPlayKeyCertificateUrl")]
    certificate_url: String,
}

fn asset_of(client: &AppleClient, station: &StationResource) -> Result<Asset> {
    let mut query: Vec<(&str, String)> = station
        .attributes
        .play_params
        .iter()
        .map(|(name, value)| {
            let text = value
                .as_str()
                .map_or_else(|| Value::to_string(value), str::to_owned);
            (name.as_str(), text)
        })
        .collect();

    query.push(("keyFormat", "web".to_owned()));

    let found: Assets = client.request(Method::GET, "/v1/play/assets", &query, true, None)?;
    found
        .results
        .assets
        .into_iter()
        .next()
        .ok_or_else(|| Error::NoRendition(station.id.clone()))
}

fn best_variant(master: &str) -> Option<&str> {
    let mut best: Option<(u32, &str)> = None;
    let mut lines = master.lines().map(str::trim);

    while let Some(line) = lines.next() {
        let Some(described) = line.strip_prefix("#EXT-X-STREAM-INF:") else {
            continue;
        };
        let bandwidth = manifest::attribute(described, "BANDWIDTH")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let uri = lines.find(|line| !line.is_empty() && !line.starts_with('#'))?;

        if best.is_none_or(|(known, _)| bandwidth > known) {
            best = Some((bandwidth, uri));
        }
    }
    best.map(|(_, uri)| uri)
}

fn next_live(media: &MediaPlaylist, last: Option<u64>) -> Option<usize> {
    let count = media.segments.len() as u64;
    let last = last.filter(|last| *last < media.sequence + count + SEGMENTS_BEHIND_THE_NEWEST);
    let wanted = match last {
        Some(last) => (last + 1).max(media.sequence) - media.sequence,
        None => count.saturating_sub(SEGMENTS_BEHIND_THE_NEWEST),
    };
    (wanted < count).then_some(wanted as usize)
}

pub(crate) enum Radio {
    Show(Arc<StreamPlan>),
    Live(Box<LiveReader>),
}

pub(crate) fn open(client: &AppleClient, id: &str) -> Result<Radio> {
    let station = client.station(id)?;
    let asset = asset_of(client, &station)?;
    let http = client.http_client();

    let master = Url::parse(&asset.url)?;
    let listed = fetch::get_text(&http, master.as_str())?;
    let variant = best_variant(&listed).ok_or_else(|| Error::NoRendition(id.to_owned()))?;

    let playlist = master.join(variant)?;
    let mut prepared = fetch::prepare_media(&http, playlist.as_str(), RADIO_AAC)?;

    let is_live = !prepared.media.ended;
    let licensed = if is_live {
        Licensed::LiveChannel
    } else {
        Licensed::Show {
            station: id.to_owned(),
        }
    };
    let keys: Arc<dyn KeySource> = Arc::new(WebKeys::new(
        client,
        asset.licence_url,
        asset.certificate_url,
        licensed,
    ));

    prepared.init = tagged::with_tags(&prepared.init, &Tagged::of_a_station(&station))?;

    if is_live {
        let init = std::mem::take(&mut prepared.init);
        let mut channel = Channel::new(http, id, playlist, prepared, keys);

        return Ok(Radio::Live(Box::new(LiveReader::following(
            init,
            move |left| channel.next_segment(left),
        )?)));
    }
    Ok(Radio::Show(StreamPlan::from_resolved(
        http,
        ResolvedPlaylist {
            prepared,
            adam_id: id.to_owned(),
            keys,
        },
        false,
    )))
}

struct Channel {
    http: Client,
    station: Box<str>,
    playlist: Url,
    keys: Arc<dyn KeySource>,
    tencs: HashMap<u32, Tenc>,
    key_held: Option<(String, ContentKey)>,
    last: Option<u64>,
}

struct Step {
    sent: Option<Vec<u8>>,
    ask_again_after: Duration,
}

impl Channel {
    fn new(
        http: Client,
        station: &str,
        playlist: Url,
        prepared: PreparedPlaylist,
        keys: Arc<dyn KeySource>,
    ) -> Self {
        Self {
            http,
            station: Box::from(station),
            playlist,
            keys,
            tencs: prepared.tencs,
            key_held: None,
            last: None,
        }
    }

    fn key(&mut self, uri: &str) -> Result<ContentKey> {
        if let Some((held, key)) = &self.key_held
            && held == uri
        {
            return Ok(key.clone());
        }

        let key = self.keys.key(&self.station, uri)?;

        self.key_held = Some((uri.to_owned(), key.clone()));
        Ok(key)
    }

    fn clear(&mut self, segment: &Segment) -> Result<Vec<u8>> {
        let raw = fetch::get_segment(&self.http, segment, &self.playlist)?;
        let Some(uri) = &segment.key else {
            return Ok(raw);
        };
        let key = self.key(uri)?;
        Ok(fetch::decrypt_segment(&raw, &key, &self.tencs)?.bytes)
    }

    fn step(&mut self) -> Result<Step> {
        let listed = fetch::get_text(&self.http, self.playlist.as_str())?;
        let media = manifest::parse_media(&listed);
        let ask_again_after = media
            .segments
            .last()
            .and_then(|segment| segment.duration)
            .and_then(|seconds| Duration::try_from_secs_f64(seconds / 2.0).ok())
            .unwrap_or(ASKED_AGAIN_AT_LEAST_AFTER)
            .clamp(ASKED_AGAIN_AT_LEAST_AFTER, ASKED_AGAIN_AT_MOST_AFTER);

        let Some(index) = next_live(&media, self.last) else {
            return Ok(Step {
                sent: None,
                ask_again_after,
            });
        };
        let sent = self.clear(&media.segments[index])?;

        self.last = Some(media.sequence + index as u64);
        Ok(Step {
            sent: Some(sent),
            ask_again_after,
        })
    }

    fn next_segment(&mut self, left: &AtomicBool) -> Option<Result<Vec<u8>>> {
        let asked = Instant::now();

        while !left.load(Ordering::Acquire) {
            let wait = match self.step() {
                Ok(Step {
                    sent: Some(sent), ..
                }) => return Some(Ok(sent)),

                Ok(Step {
                    ask_again_after, ..
                }) => ask_again_after,

                Err(error) if may_pass(&error) => {
                    tracing::warn!(%error, station = %self.station, "asking a live channel again");
                    ASKED_AGAIN_AT_MOST_AFTER
                }

                Err(error) => return Some(Err(error)),
            };

            if asked.elapsed() > OFF_THE_AIR_AFTER {
                return Some(Err(Error::OffTheAir {
                    station: self.station.clone(),
                }));
            }

            thread::sleep(wait);
        }
        None
    }
}

pub(crate) struct LiveReader {
    segments: mpsc::Receiver<Result<Vec<u8>>>,
    ahead: io::Cursor<Vec<u8>>,
    left: Arc<AtomicBool>,
}

impl LiveReader {
    fn following(
        init: Vec<u8>,
        mut next: impl FnMut(&AtomicBool) -> Option<Result<Vec<u8>>> + Send + 'static,
    ) -> Result<Self> {
        let (sends, segments) = mpsc::sync_channel(SEGMENTS_HELD_AHEAD);
        let left = Arc::new(AtomicBool::new(false));
        let leaving = Arc::clone(&left);

        thread::Builder::new()
            .name("resonate-radio".to_owned())
            .spawn(move || {
                while let Some(segment) = next(&leaving) {
                    let over = segment.is_err();

                    if sends.send(segment).is_err() || over {
                        return;
                    }
                }
            })?;
        Ok(Self {
            segments,
            ahead: io::Cursor::new(init),
            left,
        })
    }
}

impl Drop for LiveReader {
    fn drop(&mut self) {
        self.left.store(true, Ordering::Release);
    }
}

impl Read for LiveReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        loop {
            let read = self.ahead.read(buffer)?;

            if read > 0 {
                return Ok(read);
            }

            match self.segments.recv() {
                Ok(sent) => self.ahead = io::Cursor::new(sent.map_err(io::Error::other)?),
                Err(mpsc::RecvError) => return Ok(0),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(first: u64) -> MediaPlaylist {
        let segments: String = (first..first + 10)
            .map(|number| format!("#EXTINF:16,\nsegment{number}.mp4\n"))
            .collect();
        manifest::parse_media(&format!(
            "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:{first}\n{segments}"
        ))
    }

    #[test]
    fn a_live_reader_fetches_a_little_ahead_and_no_further_and_lets_go_when_dropped() {
        const SETTLED_AFTER: Duration = Duration::from_millis(100);

        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let asking = Arc::clone(&asked);
        let counted = || asked.load(Ordering::Acquire);
        let mut reader = LiveReader::following(b"init".to_vec(), move |_| {
            let number = asking.fetch_add(1, Ordering::AcqRel);
            Some(Ok(format!("-{number}").into_bytes()))
        })
        .expect("a reader");

        thread::sleep(SETTLED_AFTER);

        let fetched_unheard = counted();
        let mut heard = [0; 8];

        reader.read_exact(&mut heard).expect("what was sent");
        thread::sleep(SETTLED_AFTER);

        let fetched_by_then = counted();

        drop(reader);
        thread::sleep(SETTLED_AFTER);

        assert_eq!(fetched_unheard, SEGMENTS_HELD_AHEAD + 1);
        assert_eq!(&heard, b"init-0-1");
        assert_eq!(fetched_by_then, SEGMENTS_HELD_AHEAD + 3);
        assert_eq!(counted(), fetched_by_then);
    }

    #[test]
    fn a_channel_that_failed_says_so_and_then_ends() {
        let mut reader = LiveReader::following(Vec::new(), |_| {
            Some(Err(Error::OffTheAir {
                station: Box::from("ra.9"),
            }))
        })
        .expect("a reader");
        let mut heard = [0; 4];

        assert!(reader.read(&mut heard).is_err());
        assert_eq!(reader.read(&mut heard).expect("an end"), 0);
    }

    #[test]
    fn the_best_variant_is_the_first_of_the_widest() {
        let master = "#EXTM3U\n\
             #EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=900000,BANDWIDTH=70400\nlow.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=281600,CODECS=\"mp4a.40.2\"\nhigh.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=281600\nbackup.m3u8\n";

        assert_eq!(best_variant(master), Some("high.m3u8"));
        assert_eq!(best_variant("#EXTM3U\n"), None);
    }

    #[test]
    fn a_live_channel_is_joined_near_its_newest_segment_and_followed_by_number() {
        let media = listed(100);

        assert_eq!(next_live(&media, None), Some(7));
        assert_eq!(next_live(&media, Some(107)), Some(8));
        assert_eq!(next_live(&media, Some(109)), None);
    }

    #[test]
    fn a_channel_left_behind_goes_on_from_the_oldest_and_one_counting_again_is_rejoined() {
        assert_eq!(next_live(&listed(200), Some(109)), Some(0));
        assert_eq!(next_live(&listed(0), Some(5_000)), Some(7));
    }
}
