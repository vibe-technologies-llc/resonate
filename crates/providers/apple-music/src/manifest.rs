use regex::Regex;

use crate::{
    error::{AppleError, Result},
    quality::{AudioFormat, ChannelLayout, Codec, SampleKind, SourceQuality},
};

pub const PRESHARE_URI: &str = "skd://itunes.apple.com/P000000000/s1/e1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySuffix {
    Preshare,

    Aac,

    Alac,

    Spatial,
}

impl KeySuffix {
    pub fn parse(uri: &str) -> Option<Self> {
        let suffix = uri.rsplit_once(';')?.1;
        Some(match suffix {
            "c6" => KeySuffix::Preshare,
            "c22" => KeySuffix::Aac,
            "c23" => KeySuffix::Alac,
            "c24" => KeySuffix::Spatial,
            _ => return None,
        })
    }

    pub const fn text(self) -> &'static str {
        match self {
            KeySuffix::Preshare => "c6",
            KeySuffix::Aac => "c22",
            KeySuffix::Alac => "c23",
            KeySuffix::Spatial => "c24",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rendition {
    pub group_id: String,

    pub uri: String,

    pub bandwidth: Option<u32>,

    pub quality: SourceQuality,

    pub key_suffix: Option<KeySuffix>,
}

pub fn quality_from_group(group_id: &str) -> Option<SourceQuality> {
    if let Some(caps) = Regex::new(r"^audio-alac-(stereo|mono)-(\d{4,6})-(\d{1,2})$")
        .expect("static")
        .captures(group_id)
    {
        let channels = if &caps[1] == "mono" {
            ChannelLayout::Mono
        } else {
            ChannelLayout::Stereo
        };
        let rate: u32 = caps[2].parse().ok()?;
        let kind = match caps[3].parse::<u32>().ok()? {
            16 => SampleKind::S16,
            24 => SampleKind::S24,
            32 => SampleKind::S32,
            _ => return None,
        };

        return Some(SourceQuality::new(Codec::Alac, kind, rate, channels));
    }

    if let Some(caps) = Regex::new(r"^audio-(atmos|ec3)-(\d{3,4})$")
        .expect("static")
        .captures(group_id)
    {
        let bitrate: u32 = caps[2].parse().ok()?;
        let mut q = SourceQuality::new(Codec::Ec3, SampleKind::S16, 48_000, ChannelLayout::Stereo);

        q.bitrate = Some(bitrate);
        return Some(q);
    }

    if let Some(caps) = Regex::new(r"^audio-ac3-(\d{3})$")
        .expect("static")
        .captures(group_id)
    {
        let bitrate: u32 = caps[1].parse().ok()?;
        let mut q = SourceQuality::new(Codec::Ac3, SampleKind::S16, 48_000, ChannelLayout::Stereo);

        q.bitrate = Some(bitrate);
        return Some(q);
    }

    if let Some(caps) = Regex::new(r"^audio-(stereo|mono)-(\d{1,3})(-(binaural|downmix))?$")
        .expect("static")
        .captures(group_id)
    {
        let channels = if &caps[1] == "mono" {
            ChannelLayout::Mono
        } else {
            ChannelLayout::Stereo
        };
        let bitrate: u32 = caps[2].parse().ok()?;
        let mut q = SourceQuality::new(Codec::Aac, SampleKind::S16, 48_000, channels);

        q.bitrate = Some(bitrate * 1000);
        q.dolby = caps.get(4).is_some();
        return Some(q);
    }
    None
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MasterPlaylist {
    pub renditions: Vec<Rendition>,
}

pub fn parse_master(text: &str) -> MasterPlaylist {
    let mut out = MasterPlaylist::default();
    let mut pending_group: Option<String> = None;
    let mut pending_bandwidth: Option<u32> = None;

    for line in text.lines() {
        let line = line.trim();

        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA:") {
            pending_group = attribute(rest, "GROUP-ID");
            pending_bandwidth = attribute(rest, "BANDWIDTH").and_then(|v| v.parse().ok());
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let group_id = attribute(rest, "AUDIO")
                .or_else(|| pending_group.clone())
                .unwrap_or_default();

            out.renditions.push(Rendition {
                quality: quality_from_group(&group_id).unwrap_or(SourceQuality::new(
                    Codec::Aac,
                    SampleKind::S16,
                    48_000,
                    ChannelLayout::Stereo,
                )),
                group_id,
                uri: String::new(),
                bandwidth: attribute(rest, "BANDWIDTH").and_then(|v| v.parse().ok()),
                key_suffix: pending_group.as_deref().and_then(KeySuffix::parse),
            });
            pending_group = None;
            pending_bandwidth = None;
            continue;
        }

        if !line.starts_with('#') {
            if let Some(r) = out.renditions.last_mut() {
                r.uri = line.to_string();
            }
        }
    }

    let _ = pending_bandwidth;
    out
}

pub fn attribute(list: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=");
    let (named_at, _) = list.match_indices(&needle).find(|(at, _)| {
        let before = list[..*at].trim_end();
        before.is_empty() || before.ends_with([',', ':'])
    })?;

    let start = named_at + needle.len();
    let rest = &list[start..];

    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;

        return Some(stripped[..end].to_string());
    }

    let end = rest.find(',').unwrap_or(rest.len());
    Some(rest[..end].trim().to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub uri: String,

    pub range: Option<(u64, Option<u64>)>,
    pub duration: Option<f64>,

    pub key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaPlaylist {
    pub segments: Vec<Segment>,

    pub keys: Vec<String>,

    pub map: Option<String>,

    pub map_range: Option<(u64, Option<u64>)>,

    pub sequence: u64,

    pub ended: bool,
}

pub fn parse_media(text: &str) -> MediaPlaylist {
    let mut out = MediaPlaylist::default();
    let mut pending_range: Option<(u64, Option<u64>)> = None;
    let mut pending_duration: Option<f64> = None;
    let mut current_key: Option<String> = None;

    for line in text.lines() {
        let line = line.trim();

        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            if let Some(uri) = attribute(rest, "URI") {
                if uri.starts_with("skd://") {
                    out.keys.push(uri.clone());
                    current_key = Some(uri);
                }
            }

            continue;
        }

        if let Some(number) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            out.sequence = number.trim().parse().unwrap_or(0);
            continue;
        }

        if line == "#EXT-X-ENDLIST" || line == "#EXT-X-PLAYLIST-TYPE:VOD" {
            out.ended = true;
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            out.map = attribute(rest, "URI");
            out.map_range = attribute(rest, "BYTERANGE").and_then(|r| match r.split_once('@') {
                Some((len, off)) => Some((len.parse().ok()?, Some(off.parse().ok()?))),
                None => r.parse().ok().map(|len| (len, None)),
            });
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            let (len, off) = match rest.split_once('@') {
                Some((l, o)) => (l.parse().unwrap_or(0), Some(o.parse().unwrap_or(0))),
                None => (rest.parse().unwrap_or(0), None),
            };

            pending_range = Some((len, off));
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            pending_duration = rest.split(',').next().and_then(|v| v.parse().ok());
            continue;
        }

        if !line.starts_with('#') {
            out.segments.push(Segment {
                uri: line.to_string(),
                range: pending_range.take(),
                duration: pending_duration.take(),
                key: current_key.clone(),
            });
        }
    }
    out
}

pub fn select_rendition(master: &MasterPlaylist, format: AudioFormat) -> Option<&Rendition> {
    master
        .renditions
        .iter()
        .filter(|r| !r.uri.is_empty())
        .min_by_key(|r| {
            let quality = &r.quality;
            let bitrate = u32::MAX - quality.bitrate.unwrap_or(0);
            let highest = u32::MAX - quality.sample_rate;
            let depth = u32::MAX - quality.bit_depth().unwrap_or(0);
            let binaural = r.group_id.ends_with("-binaural");
            let rendered = binaural || r.group_id.ends_with("-downmix");

            let (rank, first, then) = match (quality.codec, format) {
                (Codec::Ec3 | Codec::Ac3, _) => (9, bitrate, 0),
                (Codec::Alac, AudioFormat::HiRes | AudioFormat::Dolby) => (1, highest, depth),

                (Codec::Alac, AudioFormat::Lossless) if quality.is_high_res() => {
                    (2, quality.sample_rate, depth)
                }

                (Codec::Alac, AudioFormat::Lossless) => (1, highest, depth),
                (Codec::Alac, AudioFormat::Normal) => (4, quality.sample_rate, depth),
                (_, AudioFormat::Dolby) if rendered => (0, u32::from(!binaural), bitrate),

                _ if rendered => (5, bitrate, 0),
                _ => (3, bitrate, 0),
            };
            (rank, first, then)
        })
}

pub fn all_qualities(master: &MasterPlaylist) -> Vec<SourceQuality> {
    let mut q: Vec<SourceQuality> = master
        .renditions
        .iter()
        .filter(|r| !r.uri.is_empty())
        .map(|r| r.quality)
        .collect();

    q.sort_by_key(|s| {
        std::cmp::Reverse((s.is_lossless(), s.sample_rate, s.bit_depth().unwrap_or(0)))
    });
    q.dedup();
    q
}

pub fn has_lossless(master: &MasterPlaylist) -> bool {
    master
        .renditions
        .iter()
        .any(|r| r.quality.is_lossless() && !r.uri.is_empty())
}

pub fn validate(master: &MasterPlaylist) -> Result<()> {
    if master.renditions.iter().all(|r| r.uri.is_empty()) {
        return Err(AppleError::Manifest("no rendition with a uri".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alac_group_carries_rate_and_depth() {
        let q = quality_from_group("audio-alac-stereo-192000-24").expect("quality");

        assert_eq!(q.codec, Codec::Alac);
        assert_eq!(q.sample_rate, 192_000);
        assert_eq!(q.sample_kind, SampleKind::S24);
        assert!(q.is_high_res());
        assert!(q.is_lossless());

        let cd = quality_from_group("audio-alac-stereo-44100-16").expect("quality");

        assert_eq!(cd.sample_rate, 44_100);
        assert!(!cd.is_high_res());
    }

    #[test]
    fn aac_group_is_lossy() {
        let q = quality_from_group("audio-stereo-256").expect("quality");

        assert_eq!(q.codec, Codec::Aac);
        assert!(!q.is_lossless());
        assert!(!q.is_high_res());
    }

    #[test]
    fn binaural_variant_is_recognised() {
        let q = quality_from_group("audio-stereo-256-downmix").expect("quality");

        assert_eq!(q.codec, Codec::Aac);
        assert_eq!(q.sample_rate, 48_000);
    }

    #[test]
    fn unknown_group_is_none() {
        assert_eq!(quality_from_group("audio-weird-1"), None);
    }

    #[test]
    fn key_suffix_round_trips() {
        for s in [
            KeySuffix::Preshare,
            KeySuffix::Aac,
            KeySuffix::Alac,
            KeySuffix::Spatial,
        ] {
            assert_eq!(
                KeySuffix::parse(&format!("skd://x/y;{}", s.text())),
                Some(s)
            );
        }
    }

    #[test]
    fn master_picks_media_uris() {
        let master = parse_master(
            "#EXTM3U\n\
             #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio-alac-stereo-96000-24\",NAME=\"ALAC\"\n\
             #EXT-X-STREAM-INF:BANDWIDTH=2304000,AUDIO=\"audio-alac-stereo-96000-24\"\n\
             https://cdn/variant.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=256000,AUDIO=\"audio-stereo-256\"\n\
             https://cdn/aac.m3u8\n",
        );

        assert_eq!(master.renditions.len(), 2);
        assert_eq!(master.renditions[0].uri, "https://cdn/variant.m3u8");

        let best = select_rendition(&master, AudioFormat::HiRes).expect("best");

        assert_eq!(best.group_id, "audio-alac-stereo-96000-24");
        assert_eq!(best.quality.codec, Codec::Alac);
    }

    #[test]
    fn hi_res_is_preferred_only_when_asked() {
        let master = parse_master(
            "#EXT-X-STREAM-INF:BANDWIDTH=6000000,AUDIO=\"audio-alac-stereo-192000-24\"\nhttps://cdn/hi.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=1200000,AUDIO=\"audio-alac-stereo-44100-16\"\nhttps://cdn/cd.m3u8\n",
        );

        assert_eq!(
            select_rendition(&master, AudioFormat::HiRes).map(|r| r.quality.sample_rate),
            Some(192_000)
        );
        assert_eq!(
            select_rendition(&master, AudioFormat::Lossless).map(|r| r.quality.sample_rate),
            Some(44_100)
        );
    }

    #[test]
    fn each_format_takes_its_own_rendition() {
        let groups = [
            "audio-ec3-768",
            "audio-stereo-64",
            "audio-stereo-256",
            "audio-stereo-256-downmix",
            "audio-stereo-256-binaural",
            "audio-alac-stereo-44100-16",
            "audio-alac-stereo-48000-24",
            "audio-alac-stereo-192000-24",
        ];
        let master = |groups: &[&str]| {
            let lines = groups.iter().map(|group| {
                format!("#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"{group}\"\nhttps://{group}\n")
            });
            parse_master(&lines.collect::<String>())
        };
        let chosen = |groups: &[&str], format| {
            let master = master(groups);
            select_rendition(&master, format)
                .expect("rendition")
                .group_id
                .clone()
        };

        assert_eq!(chosen(&groups, AudioFormat::Normal), "audio-stereo-256");
        assert_eq!(
            chosen(&groups, AudioFormat::Lossless),
            "audio-alac-stereo-48000-24"
        );
        assert_eq!(
            chosen(&groups, AudioFormat::HiRes),
            "audio-alac-stereo-192000-24"
        );
        assert_eq!(
            chosen(&groups, AudioFormat::Dolby),
            "audio-stereo-256-binaural"
        );

        assert_eq!(chosen(&groups[..3], AudioFormat::HiRes), "audio-stereo-256");
        assert_eq!(
            chosen(&groups[5..], AudioFormat::Dolby),
            "audio-alac-stereo-192000-24"
        );
        assert_eq!(
            chosen(&groups[7..], AudioFormat::Lossless),
            "audio-alac-stereo-192000-24"
        );
        assert_eq!(
            chosen(&groups[5..], AudioFormat::Normal),
            "audio-alac-stereo-44100-16"
        );
    }

    #[test]
    fn media_playlist_keeps_order_and_ranges() {
        let text = "#EXTM3U\n\
             #EXT-X-MAP:URI=\"https://cdn/init.mp4\"\n\
             #EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://itunes.apple.com/p1/c23\"\n\
             #EXTINF:4.0,\n\
             #EXT-X-BYTERANGE:1024@0\n\
             https://cdn/part1.mp4\n\
             #EXTINF:4.0,\n\
             #EXT-X-BYTERANGE:2048@1024\n\
             https://cdn/part2.mp4\n";
        let playlist = parse_media(text);

        assert_eq!(
            playlist.keys,
            vec!["skd://itunes.apple.com/p1/c23".to_string()]
        );
        assert_eq!(playlist.map.as_deref(), Some("https://cdn/init.mp4"));
        assert_eq!(playlist.segments.len(), 2);
        assert_eq!(playlist.segments[1].range, Some((2048, Some(1024))));
        assert_eq!(playlist.segments[1].duration, Some(4.0));
    }

    #[test]
    fn lossless_detection() {
        let master =
            parse_master("#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"audio-stereo-256\"\nhttps://x\n");

        assert!(!has_lossless(&master));

        let master = parse_master(
            "#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"audio-alac-stereo-48000-24\"\nhttps://x\n",
        );

        assert!(has_lossless(&master));
    }

    #[test]
    fn every_quality_sorted_best_first() {
        let master = parse_master(
            "#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"audio-stereo-256\"\nhttps://a\n\
             #EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"audio-alac-stereo-192000-24\"\nhttps://b\n\
             #EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"audio-alac-stereo-44100-16\"\nhttps://c\n",
        );
        let q = all_qualities(&master);

        assert_eq!(q[0].sample_rate, 192_000);
        assert_eq!(q[0].sample_kind, SampleKind::S24);
        assert_eq!(q[2].codec, Codec::Aac);
    }
}
