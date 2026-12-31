use std::collections::{HashMap, HashSet};

use crate::fps::{
    Result, bad, read_u32_be, read_u64_be,
    rng::{ByteRng, rand_int},
    tables::*,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaddingBlockSpec {
    pub total: usize,
    pub vlen: usize,
    pub tag: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamLayout {
    pub semantic_totals: HashMap<u64, usize>,
    pub gaps_before: Vec<Vec<PaddingBlockSpec>>,
    pub tail_gap: Vec<PaddingBlockSpec>,
    pub return_request_decoy_count: usize,
    pub include_segment2: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TllvBlock {
    pub tag: u64,
    pub total: u32,
    pub vlen: u32,
    pub value: Vec<u8>,
}

fn align16_min(vlen: usize) -> usize {
    if vlen == 0 { 16 } else { (vlen + 15) & !15 }
}

fn rand_decoy_tag(rng: &mut dyn ByteRng, used: &mut HashSet<u64>) -> u64 {
    for attempt in 0..16u64 {
        let raw = rng.bytes(8);
        let mut tag = u64::from_be_bytes(raw.try_into().expect("8 bytes"));

        if attempt > 0 {
            tag ^= attempt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }

        if tag != 0 && !ALL_SEMANTIC_TAGS.contains(&tag) && !used.contains(&tag) {
            used.insert(tag);
            return tag;
        }
    }

    let mut tag = 0x5A5A_5A5A_5A5A_5A5A ^ used.len() as u64;

    while tag == 0 || ALL_SEMANTIC_TAGS.contains(&tag) || used.contains(&tag) {
        tag = tag.wrapping_add(1);
    }

    used.insert(tag);
    tag
}

pub fn pack_tllv(tag: u64, value: &[u8], total: usize, rng: &mut dyn ByteRng) -> Result<Vec<u8>> {
    if !total.is_multiple_of(16) || total < value.len() {
        return Err(bad("invalid TLLV geometry"));
    }

    let pad_len = total - value.len();
    let pad = if pad_len > 0 {
        rng.bytes(pad_len)
    } else {
        Vec::new()
    };
    let mut out = Vec::with_capacity(16 + total);

    out.extend_from_slice(&tag.to_be_bytes());
    out.extend_from_slice(&(total as u32).to_be_bytes());
    out.extend_from_slice(&(value.len() as u32).to_be_bytes());
    out.extend_from_slice(value);
    out.extend_from_slice(&pad);
    Ok(out)
}

fn generate_default_layout(
    rng: &mut dyn ByteRng,
    emitted_tags: &[u64],
    return_request_decoy_count: usize,
) -> StreamLayout {
    let mut gaps_before: Vec<Vec<PaddingBlockSpec>> = Vec::new();

    for (i, _tag) in emitted_tags.iter().enumerate() {
        if i == 0 {
            gaps_before.push(Vec::new());
            continue;
        }

        let count = if i <= 8 {
            rand_int(rng, 1, 3)
        } else {
            rand_int(rng, 0, 3)
        };
        let mut specs = Vec::new();

        for _ in 0..count {
            let vlen = rand_int(rng, 0, 80);
            let extra = rand_int(rng, 0, 6) * 16;

            specs.push(PaddingBlockSpec {
                total: align16_min(vlen) + extra,
                vlen,
                tag: None,
            });
        }

        gaps_before.push(specs);
    }

    if let Some(rr_idx) = emitted_tags.iter().position(|t| *t == TAG_RETURN_REQUEST) {
        if rr_idx > 0 {
            let mut preceding: usize = gaps_before[..=rr_idx].iter().map(Vec::len).sum();

            while preceding < return_request_decoy_count {
                let vlen = rand_int(rng, 4, 48);

                gaps_before[1].push(PaddingBlockSpec {
                    total: align16_min(vlen) + 16,
                    vlen,
                    tag: None,
                });
                preceding += 1;
            }
        }
    }

    let n_tail = rand_int(rng, 1, 3);
    let mut tail_specs = Vec::new();

    for _ in 0..n_tail {
        let vlen = rand_int(rng, 0, 64);
        let extra = rand_int(rng, 0, 4) * 16;

        tail_specs.push(PaddingBlockSpec {
            total: align16_min(vlen) + extra,
            vlen,
            tag: None,
        });
    }
    StreamLayout {
        semantic_totals: HashMap::new(),
        gaps_before,
        tail_gap: tail_specs,
        return_request_decoy_count,
        include_segment2: true,
    }
}

pub struct TllvParams<'a> {
    pub key_uri: &'a str,
    pub movie_id: u64,
    pub now: u64,
    pub layout: Option<StreamLayout>,
    pub return_request_decoy_count: usize,
    pub ext_device_auth_body: Option<&'a [u8]>,
    pub session_key_r1_integrity: Option<&'a [u8]>,
    pub session_key_r1: Option<&'a [u8]>,
    pub r2: Option<&'a [u8]>,
    pub include_segment2: bool,
}

pub fn build_tllv_stream(params: &TllvParams<'_>, rng: &mut dyn ByteRng) -> Result<Vec<u8>> {
    let layout = match &params.layout {
        Some(layout) => layout.clone(),
        None => generate_default_layout(rng, ALL_SEMANTIC_TAGS, params.return_request_decoy_count),
    };
    let emitted_tags: &[u64] = if layout.include_segment2 {
        ALL_SEMANTIC_TAGS
    } else {
        &ALL_SEMANTIC_TAGS[..16]
    };
    let rr_decoy_count = layout.return_request_decoy_count;
    let key_uri_bytes = params.key_uri.as_bytes();

    let mut used_tags: HashSet<u64> = ALL_SEMANTIC_TAGS.iter().copied().collect();
    let mut rendered_gaps: Vec<Vec<u8>> = Vec::new();
    let mut decoy_tags_before_rr: Vec<u64> = Vec::new();
    let rr_pos = emitted_tags
        .iter()
        .position(|t| *t == TAG_RETURN_REQUEST)
        .unwrap_or(emitted_tags.len());

    for (i, _tag) in emitted_tags.iter().enumerate() {
        let gap = layout.gaps_before.get(i).cloned().unwrap_or_default();
        let mut buf = Vec::new();

        for spec in gap {
            let dtag = match spec.tag {
                Some(tag) => tag,
                None => rand_decoy_tag(rng, &mut used_tags),
            };

            used_tags.insert(dtag);

            if i <= rr_pos {
                decoy_tags_before_rr.push(dtag);
            }

            let dval = if spec.vlen > 0 {
                rng.bytes(spec.vlen)
            } else {
                Vec::new()
            };

            buf.extend(pack_tllv(dtag, &dval, spec.total, rng)?);
        }

        rendered_gaps.push(buf);
    }

    let mut rr_decoys: Vec<u64> = Vec::new();
    let mut pool = decoy_tags_before_rr;

    while rr_decoys.len() < rr_decoy_count && !pool.is_empty() {
        let pick = rand_int(rng, 0, pool.len() - 1);

        rr_decoys.push(pool.remove(pick));
    }

    while rr_decoys.len() < rr_decoy_count {
        rr_decoys.push(rand_decoy_tag(rng, &mut used_tags));
    }

    let ext88_body = match params.ext_device_auth_body {
        Some(body) => body.to_vec(),
        None => rng.bytes(80),
    };

    if ext88_body.len() != 80 {
        return Err(bad("ext_device_auth_body must be 80 bytes"));
    }

    let r1_int_val = match params.session_key_r1_integrity {
        Some(value) => value.to_vec(),
        None => rng.bytes(16),
    };

    if r1_int_val.len() != 16 {
        return Err(bad("session_key_r1_integrity must be 16 bytes"));
    }

    let r1_val = match params.session_key_r1 {
        Some(value) => value.to_vec(),
        None => rng.bytes(112),
    };

    if r1_val.len() != 112 {
        return Err(bad("session_key_r1 must be 112 bytes"));
    }

    let r2_val = match params.r2 {
        Some(value) => value.to_vec(),
        None => rng.bytes(21),
    };

    if r2_val.len() != 21 {
        return Err(bad("r2 must be 21 bytes"));
    }

    let mut return_request = CONST_RETURN_REQUEST_FIXED_TAGS.to_vec();

    for tag in &rr_decoys {
        return_request.extend_from_slice(&tag.to_be_bytes());
    }

    let anti_replay = rng.bytes(16);
    let transaction = rng.bytes(8);
    let streaming = rng.bytes(8);
    let session_nonce = rng.bytes(8);
    let mut offline_sync = CONST_OFFLINE_SYNC_VERSION.to_vec();

    offline_sync.extend_from_slice(&rng.bytes(36));

    let mut ext_device = CONST_EXT_DEVICE_AUTH_HEADER.to_vec();

    ext_device.extend_from_slice(&ext88_body);

    let mut media = (params.now as u32).to_be_bytes().to_vec();

    media.extend_from_slice(&(CONST_PLAYBACK_STATE_READY_TO_START).to_be_bytes());
    media.extend_from_slice(&params.movie_id.to_be_bytes());

    let semantic: HashMap<u64, Vec<u8>> = HashMap::from([
        (
            TAG_SECURITY_LEVEL_REPORT,
            CONST_SECURITY_LEVEL_REPORT.to_vec(),
        ),
        (TAG_ANTI_REPLAY_SEED, anti_replay),
        (TAG_ASSET_ID, key_uri_bytes.to_vec()),
        (TAG_TRANSACTION_ID, transaction),
        (
            TAG_PROTOCOL_VERSION_USED,
            CONST_PROTOCOL_VERSION_USED.to_vec(),
        ),
        (
            TAG_PROTOCOL_VERSIONS_SUPPORTED,
            CONST_PROTOCOL_VERSIONS_SUPPORTED.to_vec(),
        ),
        (TAG_EXT_CLIENT_VERSION, CONST_EXT_CLIENT_VERSION.to_vec()),
        (TAG_EXT_DEVICE_AUTH_BLOCK, ext_device),
        (TAG_RETURN_REQUEST, return_request),
        (TAG_STREAMING_INDICATOR, streaming),
        (
            TAG_EXT_BUILD_CAPABILITY,
            CONST_EXT_BUILD_CAPABILITY.to_vec(),
        ),
        (TAG_MEDIA_PLAYBACK_STATE, media),
        (TAG_EXT_SESSION_NONCE, session_nonce),
        (TAG_OFFLINE_SYNC, offline_sync),
        (TAG_CLIENT_CAPABILITIES, CONST_CLIENT_CAPABILITIES.to_vec()),
        (TAG_DEVICE_INFO, CONST_DEVICE_INFO.to_vec()),
        (TAG_SESSION_KEY_R1_INTEGRITY, r1_int_val),
        (TAG_SESSION_KEY_R1, r1_val),
        (TAG_R2, r2_val),
    ]);

    let mut out = Vec::new();

    for (i, tag) in emitted_tags.iter().enumerate() {
        if let Some(gap) = rendered_gaps.get(i) {
            out.extend_from_slice(gap);
        }

        let value = semantic.get(tag).ok_or(bad("missing semantic tag"))?;
        let total = match layout.semantic_totals.get(tag) {
            Some(total) => *total,
            None => align16_min(value.len()) + rand_int(rng, 0, 10) * 16,
        };

        out.extend(pack_tllv(*tag, value, total, rng)?);
    }

    for spec in &layout.tail_gap {
        let dtag = match spec.tag {
            Some(tag) => tag,
            None => rand_decoy_tag(rng, &mut used_tags),
        };

        used_tags.insert(dtag);

        let dval = if spec.vlen > 0 {
            rng.bytes(spec.vlen)
        } else {
            Vec::new()
        };

        out.extend(pack_tllv(dtag, &dval, spec.total, rng)?);
    }
    Ok(out)
}

pub fn parse_tllv_stream(data: &[u8]) -> Result<Vec<TllvBlock>> {
    let mut blocks = Vec::new();
    let mut offset = 0usize;

    while offset < data.len() {
        if data.len() - offset < 16 {
            return Err(bad("truncated TLLV header"));
        }

        let tag = read_u64_be(data, offset, "truncated TLLV header")?;
        let total = read_u32_be(data, offset + 8, "truncated TLLV header")?;
        let vlen = read_u32_be(data, offset + 12, "truncated TLLV header")?;
        let body_start = offset.checked_add(16).ok_or(bad("invalid TLLV block"))?;

        let end = body_start
            .checked_add(total as usize)
            .ok_or(bad("invalid TLLV block"))?;

        if !total.is_multiple_of(16) || total < vlen || end > data.len() {
            return Err(bad("invalid TLLV block"));
        }

        let val_end = body_start
            .checked_add(vlen as usize)
            .ok_or(bad("invalid TLLV block"))?;
        let value = data
            .get(body_start..val_end)
            .ok_or(bad("invalid TLLV block"))?
            .to_vec();

        blocks.push(TllvBlock {
            tag,
            total,
            vlen,
            value,
        });
        offset = end;
    }
    Ok(blocks)
}

pub fn tag_value(blocks: &[TllvBlock], tag: u64) -> Option<&[u8]> {
    blocks
        .iter()
        .find(|b| b.tag == tag)
        .map(|b| b.value.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fps::rng::FixedRng;

    #[test]
    fn parse_round_trips_a_constant_stream() {
        let layout = StreamLayout {
            semantic_totals: HashMap::new(),
            gaps_before: vec![Vec::new(); ALL_SEMANTIC_TAGS.len()],
            tail_gap: Vec::new(),
            return_request_decoy_count: 0,
            include_segment2: true,
        };
        let mut rng = FixedRng { fill: 0 };
        let params = TllvParams {
            key_uri: "skd://test",
            movie_id: 0x0102030405060708,
            now: 1,
            layout: Some(layout),
            return_request_decoy_count: 0,
            ext_device_auth_body: Some(&[0u8; 80]),
            session_key_r1_integrity: Some(&[0u8; 16]),
            session_key_r1: Some(&[0u8; 112]),
            r2: Some(&[0u8; 21]),
            include_segment2: true,
        };

        let bytes = build_tllv_stream(&params, &mut rng).unwrap();
        let blocks = parse_tllv_stream(&bytes).unwrap();

        assert_eq!(tag_value(&blocks, TAG_R2).unwrap(), &[0u8; 21]);
        assert_eq!(tag_value(&blocks, TAG_ASSET_ID).unwrap(), b"skd://test");
    }

    #[test]
    fn full_stream_matches_reference_vector() {
        let key_uri = "skd://itunes.apple.com/1234567890;s1;e1;c23";
        let mut layout_rng = FixedRng { fill: 0xAA };

        let layout = crate::fps::fields::sample_default_layout(key_uri.len(), &mut layout_rng);
        let params = TllvParams {
            key_uri,
            movie_id: 0x9630_E345_AABC_16A5,
            now: 1_797_274_000,
            layout: Some(layout),
            return_request_decoy_count: 5,
            ext_device_auth_body: Some(&[0u8; 80]),
            session_key_r1_integrity: Some(&[0u8; 16]),
            session_key_r1: Some(&[0u8; 112]),
            r2: Some(&[0u8; 21]),
            include_segment2: true,
        };
        let mut rng = FixedRng { fill: 0xAA };

        let bytes = build_tllv_stream(&params, &mut rng).unwrap();
        let expected = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/testdata/fps_tllv_vector.bin"
        ));

        assert_eq!(bytes.len(), expected.len());
        assert_eq!(bytes, expected);
    }

    #[test]
    fn truncated_and_malformed_tllv_streams_return_errors() {
        assert!(parse_tllv_stream(&[0u8; 15]).is_err());

        let mut overrun = vec![0u8; 32];

        overrun[8..12].copy_from_slice(&32u32.to_be_bytes());
        overrun[12..16].copy_from_slice(&16u32.to_be_bytes());

        assert!(parse_tllv_stream(&overrun).is_err());

        let mut bad_vlen = vec![0u8; 32];

        bad_vlen[8..12].copy_from_slice(&16u32.to_be_bytes());
        bad_vlen[12..16].copy_from_slice(&32u32.to_be_bytes());

        assert!(parse_tllv_stream(&bad_vlen).is_err());
    }
}
