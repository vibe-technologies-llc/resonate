use std::{io::Write as _, path::Path, time::Duration};

use url::Url;

use crate::{
    error::{AppleError, Result},
    fmp4,
    manifest::{self, MediaPlaylist, Segment},
    quality::{AudioFormat, SourceQuality},
    shim::{Client, header::RANGE},
};

#[derive(Clone, Debug, PartialEq)]
pub struct FetchReport {
    pub bytes: u64,
    pub fragments: usize,
    pub samples: usize,
    pub quality: SourceQuality,
    pub key_source: String,
}

pub struct FetchJob<'a> {
    pub http: Client,
    pub master_url: String,

    pub adam_id: String,

    pub quality: Option<SourceQuality>,
    pub keys: &'a dyn crate::key_source::KeySource,

    pub max_bytes: Option<u64>,
    pub format: AudioFormat,
}

pub struct PreparedPlaylist {
    pub quality: SourceQuality,
    pub media: MediaPlaylist,
    pub media_base: Url,

    pub init: Vec<u8>,
    pub tencs: std::collections::HashMap<u32, fmp4::Tenc>,
    pub duration: std::time::Duration,
}

pub fn prepare_playlist(
    http: &Client,
    master_url: &str,
    quality: Option<&SourceQuality>,
    format: AudioFormat,
) -> Result<PreparedPlaylist> {
    let master_text = get_text(http, master_url)?;
    let master = manifest::parse_master(&master_text);

    manifest::validate(&master)?;

    let chosen = match quality {
        Some(q) => master
            .renditions
            .iter()
            .find(|r| r.quality == *q)
            .cloned()
            .ok_or_else(|| {
                AppleError::NoRendition(format!("{} not in manifest", q.codec.as_str()))
            })?,
        None => manifest::select_rendition(&master, format)
            .cloned()
            .ok_or_else(|| AppleError::NoRendition("no rendition".into()))?,
    };
    let master_base = Url::parse(master_url)?;

    let rendition_url = resolve(&master_base, &chosen.uri)?;
    prepare_media(http, &rendition_url, chosen.quality)
}

pub fn prepare_media(
    http: &Client,
    media_url: &str,
    quality: SourceQuality,
) -> Result<PreparedPlaylist> {
    let media_text = get_text(http, media_url)?;
    let media_base = Url::parse(media_url)?;
    let media = manifest::parse_media(&media_text);

    if media.segments.is_empty() {
        return Err(AppleError::Manifest(
            "media playlist has no segments".into(),
        ));
    }

    let mut init = Vec::new();
    let mut tencs = std::collections::HashMap::new();

    if let Some(map) = &media.map {
        let raw = get_range(http, &resolve(&media_base, map)?, media.map_range)?;
        let entry = fmp4::parse_init(&raw)?;

        let target = match fmp4::original_format(&raw) {
            Some(format) if entry.encrypted => format,
            _ => alac_fourcc(entry.format)?,
        };

        if entry.encrypted {
            tencs = match fmp4::parse_tenc_entries(&raw) {
                Err(_) if target == *b"mp4a" => [(1, fmp4::Tenc::full_sample())].into(),
                parsed => parsed?,
            };
        }

        let retyped = fmp4::retype_init(&raw, target, true)?;
        let total_seconds: f64 = media.segments.iter().filter_map(|s| s.duration).sum();

        init = if media.ended {
            fmp4::patch_durations(&retyped, total_seconds)?
        } else {
            retyped
        };
    }

    let total_seconds: f64 = media.segments.iter().filter_map(|s| s.duration).sum();
    Ok(PreparedPlaylist {
        quality,
        media,
        media_base,
        init,
        tencs,
        duration: std::time::Duration::from_secs_f64(total_seconds.max(0.0)),
    })
}

pub(crate) fn plain_file(
    url: &str,
    duration_ms: u64,
    quality: SourceQuality,
) -> Result<PreparedPlaylist> {
    let duration = std::time::Duration::from_millis(duration_ms);
    let mut media = MediaPlaylist::default();

    media.segments.push(Segment {
        uri: url.to_string(),
        range: None,
        duration: Some(duration.as_secs_f64()),
        key: None,
    });
    Ok(PreparedPlaylist {
        quality,
        media,
        media_base: Url::parse(url)?,
        init: Vec::new(),
        tencs: Default::default(),
        duration,
    })
}

pub fn fetch_track(
    job: &FetchJob<'_>,
    out_path: &Path,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<FetchReport> {
    let prepared = prepare_playlist(&job.http, &job.master_url, job.quality.as_ref(), job.format)?;
    fetch_prepared(
        &job.http,
        job.keys,
        &job.adam_id,
        &prepared,
        job.max_bytes,
        out_path,
        on_progress,
    )
}

pub(crate) fn fetch_prepared(
    http: &Client,
    key_source: &dyn crate::key_source::KeySource,
    adam_id: &str,
    prepared: &PreparedPlaylist,
    max_bytes: Option<u64>,
    out_path: &Path,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<FetchReport> {
    let mut keys: std::collections::HashMap<String, crate::auth::fps::ContentKey> =
        std::collections::HashMap::new();
    let mut report = FetchReport {
        bytes: 0,
        fragments: 0,
        samples: 0,
        quality: prepared.quality,
        key_source: key_source.describe(),
    };
    let mut file = std::fs::File::create(out_path)?;

    file.write_all(&prepared.init)?;
    report.bytes += prepared.init.len() as u64;

    for segment in &prepared.media.segments {
        let raw = get_segment(http, segment, &prepared.media_base)?;
        let key = match &segment.key {
            Some(key) => {
                if !keys.contains_key(key) {
                    let content = key_source.key(adam_id, key)?;

                    keys.insert(key.clone(), content);
                }
                keys.get(key).cloned()
            }

            None => None,
        };
        let Some(key) = key else {
            let written = raw.len() as u64;

            file.write_all(&raw)?;
            report.bytes += written;
            report.fragments += 1;
            on_progress(report.bytes, max_bytes);

            if max_bytes.is_some_and(|m| report.bytes >= m) {
                break;
            }

            continue;
        };

        let decrypted = decrypt_segment(&raw, &key, &prepared.tencs)?;

        file.write_all(&decrypted.bytes)?;
        report.bytes += decrypted.bytes.len() as u64;
        report.fragments += decrypted.fragments;
        report.samples += decrypted.samples;

        on_progress(report.bytes, max_bytes);

        if max_bytes.is_some_and(|m| report.bytes >= m) {
            break;
        }

        tracing::debug!(
            segments = prepared.media.segments.len(),
            "segment decrypted"
        );
    }

    file.flush()?;
    Ok(report)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecryptedSegment {
    pub bytes: Vec<u8>,
    pub fragments: usize,
    pub samples: usize,
}

pub fn decrypt_segment(
    raw: &[u8],
    key: &crate::auth::fps::ContentKey,
    tencs: &std::collections::HashMap<u32, fmp4::Tenc>,
) -> Result<DecryptedSegment> {
    let mut out = Vec::with_capacity(raw.len());
    let mut cursor = 0usize;
    let mut fragments = 0usize;
    let mut samples = 0usize;

    loop {
        let Some((fragment, next)) = fmp4::parse_fragment(raw, cursor)? else {
            break;
        };
        let tenc = tencs
            .get(&fragment.sample_description_index)
            .or_else(|| tencs.values().next())
            .ok_or_else(|| AppleError::Manifest("missing tenc for encrypted segment".into()))?;

        let senc_entries = match fragment.senc {
            Some((start, len)) => fmp4::parse_senc_entries(raw, start, len, tenc.iv_size)?,
            None => Vec::new(),
        };

        let declared: u64 = fragment.sample_sizes.iter().map(|s| u64::from(*s)).sum();

        if declared != fragment.mdat_len as u64 {
            return Err(AppleError::Manifest(format!(
                "sample sizes cover {declared} of {} mdat bytes",
                fragment.mdat_len
            )));
        }

        let mut payload: Vec<u8> = Vec::with_capacity(fragment.mdat_len);
        let mut data_cursor = fragment.mdat_payload;

        for (sample_index, size) in fragment.sample_sizes.iter().enumerate() {
            let len = usize::try_from(*size)
                .map_err(|_| AppleError::Manifest("sample too large".into()))?;
            let sample = &raw[data_cursor..data_cursor + len];
            let senc = senc_entries.get(sample_index);
            let sample_iv: Vec<u8> = match senc {
                Some(entry) if !entry.iv.is_empty() => entry.iv.clone(),
                _ => key.iv.to_vec(),
            };
            let subsamples: Vec<(usize, usize)> = senc
                .map(|entry| {
                    entry
                        .subsamples
                        .iter()
                        .map(|(clear, encrypted)| (*clear as usize, *encrypted as usize))
                        .collect()
                })
                .unwrap_or_default();

            let plain = crate::fps::cbcs::decrypt_subsamples(
                sample,
                &key.key,
                &sample_iv,
                &subsamples,
                tenc.crypt_blocks,
                tenc.skip_blocks,
            )
            .map_err(|error| AppleError::FairPlay(error.to_string()))?;

            payload.extend_from_slice(&plain);
            data_cursor += len;
            samples += 1;
        }

        out.extend(rewrite_fragment(raw, &fragment, &payload)?);
        fragments += 1;

        if next <= cursor || next >= raw.len() {
            break;
        }

        cursor = next;
    }

    if fragments == 0 {
        return Err(AppleError::Manifest("segment has no fragment".into()));
    }
    Ok(DecryptedSegment {
        bytes: out,
        fragments,
        samples,
    })
}

fn alac_fourcc(entry: fmp4::FourCc) -> Result<fmp4::FourCc> {
    if &entry == b"enca" {
        Ok(*b"alac")
    } else {
        Ok(entry)
    }
}

fn resolve(base: &Url, uri: &str) -> Result<String> {
    if let Ok(absolute) = Url::parse(uri) {
        return Ok(absolute.to_string());
    }
    Ok(base.join(uri)?.to_string())
}

pub(crate) fn get_segment(http: &Client, segment: &Segment, base: &Url) -> Result<Vec<u8>> {
    let url = resolve(base, &segment.uri)?;
    get_range(http, &url, segment.range)
}

fn get_range(http: &Client, url: &str, range: Option<(u64, Option<u64>)>) -> Result<Vec<u8>> {
    let range = range.map(|(len, off)| {
        let off = off.unwrap_or(0);
        format!("bytes={off}-{}", off + len - 1)
    });
    get(http, url, range)
}

const RETRIES: [Duration; 5] = [
    Duration::from_millis(100),
    Duration::from_millis(400),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

fn get(http: &Client, url: &str, range: Option<String>) -> Result<Vec<u8>> {
    let mut waits = RETRIES.into_iter();
    loop {
        let error = match get_once(http, url, range.as_deref()) {
            Ok(bytes) => return Ok(bytes),
            Err(error) => error,
        };
        let passing = match &error {
            AppleError::Transport(_) => true,
            AppleError::Rejected { status, .. } => *status == 429 || *status >= 500,
            _ => false,
        };
        let Some(wait) = waits.next().filter(|_| passing) else {
            return Err(error);
        };

        tracing::warn!(%error, ?wait, "asking again");
        std::thread::sleep(wait);
    }
}

fn get_once(http: &Client, url: &str, range: Option<&str>) -> Result<Vec<u8>> {
    let mut request = http.get(url);

    if let Some(range) = range {
        request = request.header(RANGE, range);
    }

    let resp = request.send()?;

    if !resp.status().is_success() {
        return Err(AppleError::Rejected {
            status: resp.status().as_u16(),
            body: resp.text().unwrap_or_default(),
        });
    }
    Ok(resp.bytes()?)
}

pub fn rewrite_fragment(
    _original: &[u8],
    fragment: &fmp4::Fragment,
    payload: &[u8],
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(fragment.moof.len() + payload.len());

    if !fragment.moof.is_empty() {
        out.extend(rewrite_moof(&fragment.moof)?);
    }

    out.extend_from_slice(&((payload.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(b"mdat");
    out.extend_from_slice(payload);
    Ok(out)
}

fn rewrite_moof(moof: &[u8]) -> Result<Vec<u8>> {
    let top = fmp4::boxes(moof, 0, moof.len())?
        .into_iter()
        .next()
        .ok_or_else(|| AppleError::Manifest("empty moof".into()))?;
    let children = fmp4::boxes(moof, top.start + top.header_len, top.end())?;

    let mut removed: usize = 0;

    for child in &children {
        if is_encryption_box(&child.fourcc) {
            removed += child.header_len + child.body_len;
        } else if child.fourcc == *b"traf" {
            for inner in fmp4::boxes(moof, child.start + child.header_len, child.end())? {
                if is_encryption_box(&inner.fourcc) {
                    removed += inner.header_len + inner.body_len;
                }
            }
        }
    }

    let mut body = Vec::with_capacity(top.body_len);

    for child in &children {
        if is_encryption_box(&child.fourcc) {
            continue;
        }

        if child.fourcc != *b"traf" {
            body.extend_from_slice(&moof[child.start..child.end()]);
            continue;
        }

        let traf_body = retarget_description(child.body(moof))?;
        let mut traf = Vec::with_capacity(traf_body.len());

        for inner in fmp4::boxes(&traf_body, 0, traf_body.len())? {
            if is_encryption_box(&inner.fourcc) {
                continue;
            }
            if inner.fourcc == *b"trun" {
                let shifted = shift_trun_offsets(inner.body(&traf_body), removed)?;

                traf.extend_from_slice(&((8 + shifted.len()) as u32).to_be_bytes());
                traf.extend_from_slice(&inner.fourcc);
                traf.extend_from_slice(&shifted);
            } else {
                traf.extend_from_slice(&traf_body[inner.start..inner.end()]);
            }
        }

        body.extend_from_slice(&((8 + traf.len()) as u32).to_be_bytes());
        body.extend_from_slice(b"traf");
        body.extend_from_slice(&traf);
    }

    let mut out = Vec::with_capacity(8 + body.len());

    out.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
    out.extend_from_slice(b"moof");
    out.extend_from_slice(&body);
    Ok(out)
}

fn is_encryption_box(fourcc: &fmp4::FourCc) -> bool {
    matches!(
        fourcc,
        b"pssh" | b"senc" | b"saiz" | b"saio" | b"sbgp" | b"sgpd"
    )
}

fn retarget_description(traf_body: &[u8]) -> Result<Vec<u8>> {
    let mut out = traf_body.to_vec();

    for bar in fmp4::boxes(traf_body, 0, traf_body.len())? {
        if bar.fourcc != *b"tfhd" {
            continue;
        }

        let body = bar.body(traf_body);
        let truncated = || AppleError::Manifest("tfhd truncated".into());

        let flags = body.get(..4).ok_or_else(truncated)?;
        let flags = u32::from_be_bytes([flags[0], flags[1], flags[2], flags[3]]);

        if flags & 0x2 == 0 {
            continue;
        }

        let field = if flags & 0x1 != 0 { 16 } else { 8 };

        if body.len() < field + 4 {
            return Err(truncated());
        }

        let at = bar.start + bar.header_len + field;

        out[at..at + 4].copy_from_slice(&1u32.to_be_bytes());
    }
    Ok(out)
}

fn shift_trun_offsets(body: &[u8], removed: usize) -> Result<Vec<u8>> {
    if removed == 0 || body.len() < 8 {
        return Ok(body.to_vec());
    }

    let mut out = body.to_vec();

    let flags = u32::from_be_bytes([out[0], out[1], out[2], out[3]]);

    if flags & 0x1 == 0 {
        return Ok(out);
    }

    let Some(field) = out.get_mut(8..12) else {
        return Err(AppleError::Manifest("trun data_offset truncated".into()));
    };
    let value = i32::from_be_bytes([field[0], field[1], field[2], field[3]]);
    let shifted = i64::try_from(removed)
        .ok()
        .and_then(|removed| i64::from(value).checked_sub(removed))
        .and_then(|shifted| i32::try_from(shifted).ok())
        .ok_or_else(|| AppleError::Manifest("offset overflow".into()))?;

    field.copy_from_slice(&shifted.to_be_bytes());
    Ok(out)
}

pub(crate) fn get_text(http: &Client, url: &str) -> Result<String> {
    let bytes = get(http, url, None)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn read_fragment(data: &[u8], start: usize) -> Result<Option<(fmp4::Fragment, usize)>> {
    fmp4::parse_fragment(data, start)
}

pub fn playlist_bytes(media: &MediaPlaylist) -> std::time::Duration {
    let secs: f64 = media.segments.iter().filter_map(|s| s.duration).sum();
    std::time::Duration::from_secs_f64(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_closed_halfway_is_asked_for_again() {
        use std::io::{Read, Write};

        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("server");
        let url = format!("http://{}/song.mp4", server.local_addr().expect("address"));
        let asked = std::thread::spawn(move || {
            let answers = [
                "",
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 4\r\n\r\nab",
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 4\r\n\r\nabcd",
                "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n",
            ];
            answers.map(|answer| {
                let (mut client, _) = server.accept().expect("client");
                let mut request = [0; 1024];

                let length = client.read(&mut request).expect("request");

                client.write_all(answer.as_bytes()).expect("answer");
                String::from_utf8_lossy(&request[..length]).contains("bytes=8-11")
            })
        });
        let http = Client::builder().no_proxy().pool_max_idle_per_host(0);
        let http = http.build().expect("client");

        let bytes = get_range(&http, &url, Some((4, Some(8))));

        assert_eq!(&bytes.expect("bytes")[..], b"abcd");

        let refused = get_range(&http, &url, Some((4, Some(8))));

        assert!(matches!(
            refused,
            Err(AppleError::Rejected { status: 403, .. })
        ));
        assert_eq!(asked.join().expect("server"), [true; 4]);
    }

    #[test]
    fn retypes_enca_to_alac() {
        assert_eq!(alac_fourcc(*b"enca").expect("fourcc"), *b"alac");
        assert_eq!(alac_fourcc(*b"alac").expect("fourcc"), *b"alac");
        assert_eq!(alac_fourcc(*b"ec-3").expect("fourcc"), *b"ec-3");
    }

    #[test]
    fn trun_offset_is_shifted() {
        let mut body = Vec::new();

        body.extend_from_slice(&1u32.to_be_bytes());
        body.extend_from_slice(&0u32.to_be_bytes());
        body.extend_from_slice(&100u32.to_be_bytes());

        let shifted = shift_trun_offsets(&body, 20).expect("shift");

        assert_eq!(
            u32::from_be_bytes([shifted[8], shifted[9], shifted[10], shifted[11]]),
            80
        );
    }

    #[test]
    fn playlist_duration_sums() {
        let media = manifest::parse_media("#EXTINF:4.5,\nhttps://x\n#EXTINF:5.5,\nhttps://y\n");

        assert_eq!(playlist_bytes(&media), std::time::Duration::from_secs(10));
    }

    #[test]
    fn ignored_fragments_pass_through() {
        let fragment = fmp4::Fragment {
            moof: Vec::new(),
            data_offset: 0,
            sample_sizes: vec![],
            mdat_payload: 0,
            mdat_len: 0,
            senc: None,
            sample_description_index: 1,
        };
        let out = rewrite_fragment(&[], &fragment, &[1, 2, 3]).expect("rewrite");

        assert_eq!(out.len(), 8 + 3);
        assert_eq!(&out[4..8], b"mdat");
    }

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    fn traf_with_tfhd(fields: &[u32]) -> Vec<u8> {
        let body = words(fields);
        let mut out = (8 + body.len() as u32).to_be_bytes().to_vec();

        out.extend_from_slice(b"tfhd");
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn retargets_the_index_right_after_the_track_id() {
        let out = retarget_description(&traf_with_tfhd(&[0x2, 1, 2])).expect("retarget");

        assert_eq!(out, traf_with_tfhd(&[0x2, 1, 1]));
    }

    #[test]
    fn retargets_the_index_after_base_data_offset() {
        let out = retarget_description(&traf_with_tfhd(&[0x3, 1, 7, 9, 2])).expect("retarget");

        assert_eq!(out, traf_with_tfhd(&[0x3, 1, 7, 9, 1]));
    }

    #[test]
    fn retargets_only_the_index_when_defaults_follow() {
        let out =
            retarget_description(&traf_with_tfhd(&[0x1a, 1, 2, 4096, 100])).expect("retarget");

        assert_eq!(out, traf_with_tfhd(&[0x1a, 1, 1, 4096, 100]));
    }

    #[test]
    fn truncated_tfhd_is_an_error() {
        assert!(retarget_description(&traf_with_tfhd(&[0x2, 1])).is_err());
        assert!(retarget_description(&traf_with_tfhd(&[0x3, 1, 7])).is_err());
    }

    #[test]
    fn trun_offset_is_shifted_where_it_lives_not_after_the_entries() {
        let body = words(&[0x301, 2, 100, 4096, 11, 1640, 7]);
        let shifted = shift_trun_offsets(&body, 20).expect("shift");

        assert_eq!(shifted, words(&[0x301, 2, 80, 4096, 11, 1640, 7]));
    }

    #[test]
    fn negative_trun_offset_is_shifted() {
        let body = words(&[0x0100_0001, 0, (-8i32) as u32]);
        let shifted = shift_trun_offsets(&body, 20).expect("shift");

        assert_eq!(shifted, words(&[0x0100_0001, 0, (-28i32) as u32]));
    }

    #[test]
    fn rewritten_fragment_retargets_and_drops_encryption_boxes() {
        let boxed = |fourcc: &[u8; 4], body: &[u8]| {
            let mut out = (8 + body.len() as u32).to_be_bytes().to_vec();

            out.extend_from_slice(fourcc);
            out.extend_from_slice(body);
            out
        };

        let build = |data_offset: u32| {
            let traf = [
                boxed(b"tfhd", &words(&[0x02_001a, 1, 2, 4096, 4])),
                boxed(b"tfdt", &words(&[0x01_0000, 0, 0])),
                boxed(b"trun", &words(&[0x201, 1, data_offset, 4])),
                boxed(b"senc", &words(&[0, 1, 0])),
                boxed(b"saiz", &words(&[0, 0, 1])),
                boxed(b"saio", &words(&[0, 1, 0])),
            ]
            .concat();
            boxed(
                b"moof",
                &[boxed(b"mfhd", &words(&[0, 2])), boxed(b"traf", &traf)].concat(),
            )
        };
        let moof = build(0);

        let moof = build(moof.len() as u32 + 8);
        let fragment = fmp4::Fragment {
            moof,
            data_offset: 0,
            sample_sizes: vec![4],
            mdat_payload: 0,
            mdat_len: 4,
            senc: None,
            sample_description_index: 2,
        };
        let out = rewrite_fragment(&[], &fragment, &[1, 2, 3, 4]).expect("rewrite");

        for gone in [b"senc", b"saiz", b"saio"] {
            assert!(
                !out.windows(4).any(|w| w == gone),
                "{} survived the rewrite",
                String::from_utf8_lossy(gone)
            );
        }

        let parsed = fmp4::parse_fragment(&out, 0)
            .expect("parse")
            .expect("fragment");

        assert_eq!(parsed.0.sample_description_index, 1);

        assert_eq!(parsed.0.data_offset, parsed.0.mdat_payload);
        assert_eq!(
            &out[parsed.0.mdat_payload..parsed.0.mdat_payload + 4],
            &[1, 2, 3, 4]
        );
    }

    #[test]
    fn samples_that_do_not_cover_the_mdat_are_an_error() {
        let boxed = |fourcc: &[u8; 4], body: &[u8]| {
            let mut out = (8 + body.len() as u32).to_be_bytes().to_vec();

            out.extend_from_slice(fourcc);
            out.extend_from_slice(body);
            out
        };
        let traf = [
            boxed(b"tfhd", &words(&[0x02_0000, 1])),
            boxed(b"trun", &words(&[0x201, 1, 0, 16])),
        ]
        .concat();

        let raw = [
            boxed(b"moof", &boxed(b"traf", &traf)),
            boxed(b"mdat", &[0; 32]),
        ]
        .concat();
        let key = crate::auth::fps::ContentKey {
            key: [0; 16],
            iv: [0; 16],
        };
        let tenc = fmp4::Tenc {
            is_protected: true,
            iv_size: 0,
            kid: [0; 16],
            crypt_blocks: 0,
            skip_blocks: 0,
            constant_iv: Vec::new(),
        };
        let tencs = std::collections::HashMap::from([(1, tenc)]);

        let error = decrypt_segment(&raw, &key, &tencs).expect_err("16 of 32 bytes");

        assert!(error.to_string().contains("16 of 32"), "{error}");
    }
}
