use std::collections::HashMap;

use crate::error::{AppleError, Result};

const MOST_SAMPLES: usize = 1 << 20;

pub type FourCc = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxRef {
    pub fourcc: FourCc,

    pub start: usize,

    pub header_len: usize,

    pub body_len: usize,
}

impl BoxRef {
    pub fn body<'a>(&self, data: &'a [u8]) -> &'a [u8] {
        &data[self.start + self.header_len..self.start + self.header_len + self.body_len]
    }

    pub fn end(&self) -> usize {
        self.start + self.header_len + self.body_len
    }
}

pub fn boxes(data: &[u8], start: usize, end: usize) -> Result<Vec<BoxRef>> {
    if end > data.len() || start > end {
        return Err(AppleError::Manifest(format!(
            "range {start}..{end} outside {} bytes",
            data.len()
        )));
    }

    let mut out = Vec::new();
    let mut off = start;

    while off + 8 <= end {
        let size =
            u32::from_be_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]) as usize;
        let fourcc: FourCc = [data[off + 4], data[off + 5], data[off + 6], data[off + 7]];
        let (header_len, body_len) = match size {
            0 => (8, end - off - 8),

            1 => {
                if off + 16 > end {
                    return Err(AppleError::Manifest("truncated 64-bit box header".into()));
                }

                let large = u64::from_be_bytes([
                    data[off + 8],
                    data[off + 9],
                    data[off + 10],
                    data[off + 11],
                    data[off + 12],
                    data[off + 13],
                    data[off + 14],
                    data[off + 15],
                ]);
                let large = usize::try_from(large)
                    .map_err(|_| AppleError::Manifest("box too large".into()))?;

                if large < 16 {
                    return Err(AppleError::Manifest("bad 64-bit box size".into()));
                }
                (16, large - 16)
            }

            n if n < 8 => return Err(AppleError::Manifest(format!("box size {n} < 8"))),
            n => (8, n - 8),
        };

        if body_len > end - off - header_len {
            return Err(AppleError::Manifest(format!(
                "box {fourcc:?} overruns the stream"
            )));
        }

        out.push(BoxRef {
            fourcc,
            start: off,
            header_len,
            body_len,
        });
        off += header_len + body_len;
    }
    Ok(out)
}

pub fn descend(data: &[u8], parent: &BoxRef, fourcc: FourCc) -> Option<BoxRef> {
    boxes(data, parent.start + parent.header_len, parent.end())
        .ok()?
        .into_iter()
        .find(|b| b.fourcc == fourcc)
}

#[allow(dead_code)]
fn children(data: &[u8], parent: &BoxRef, fourcc: FourCc) -> Vec<BoxRef> {
    boxes(data, parent.start + parent.header_len, parent.end())
        .unwrap_or_default()
        .into_iter()
        .filter(|b| b.fourcc == fourcc)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleEntry {
    pub format: FourCc,
    pub channels: u16,
    pub sample_size: u16,
    pub sample_rate: u32,

    pub alac_cookie: Option<Vec<u8>>,

    pub encrypted: bool,
}

pub fn parse_init(data: &[u8]) -> Result<SampleEntry> {
    let moov = boxes(data, 0, data.len())?
        .into_iter()
        .find(|b| b.fourcc == *b"moov")
        .ok_or_else(|| AppleError::Manifest("no moov box".into()))?;
    let trak =
        descend(data, &moov, *b"trak").ok_or_else(|| AppleError::Manifest("no trak".into()))?;
    let mdia =
        descend(data, &trak, *b"mdia").ok_or_else(|| AppleError::Manifest("no mdia".into()))?;
    let minf =
        descend(data, &mdia, *b"minf").ok_or_else(|| AppleError::Manifest("no minf".into()))?;
    let stbl =
        descend(data, &minf, *b"stbl").ok_or_else(|| AppleError::Manifest("no stbl".into()))?;
    let stsd =
        descend(data, &stbl, *b"stsd").ok_or_else(|| AppleError::Manifest("no stsd".into()))?;

    let stsd_body = stsd.body(data);

    if stsd_body.len() < 8 {
        return Err(AppleError::Manifest("stsd too short".into()));
    }

    let entry = boxes(stsd_body, 8, stsd_body.len())?
        .into_iter()
        .next()
        .ok_or_else(|| AppleError::Manifest("stsd has no entries".into()))?;

    if entry.body_len < 28 {
        return Err(AppleError::Manifest("sample entry too short".into()));
    }

    let body = entry.body(stsd_body);

    let format: FourCc = entry.fourcc;
    let channels = u16::from_be_bytes([body[16], body[17]]);
    let sample_size = u16::from_be_bytes([body[18], body[19]]);
    let sample_rate = u32::from_be_bytes([body[24], body[25], body[26], body[27]]) >> 16;

    let alac_cookie = alac_child(body, 28);

    Ok(SampleEntry {
        format,
        channels,
        sample_size,
        sample_rate,
        alac_cookie,
        encrypted: &format == b"enca",
    })
}

pub fn original_format(data: &[u8]) -> Option<FourCc> {
    let top = |from: &[u8], name: FourCc| {
        boxes(from, 0, from.len())
            .ok()?
            .into_iter()
            .find(|b| b.fourcc == name)
    };
    let moov = top(data, *b"moov")?;
    let trak = descend(data, &moov, *b"trak")?;
    let mdia = descend(data, &trak, *b"mdia")?;
    let minf = descend(data, &mdia, *b"minf")?;
    let stbl = descend(data, &minf, *b"stbl")?;
    let stsd = descend(data, &stbl, *b"stsd")?.body(data);
    let entry = boxes(stsd, 8, stsd.len()).ok()?.into_iter().next()?;

    let body = entry.body(stsd);
    let sinf = boxes(body, 28, body.len())
        .ok()?
        .into_iter()
        .find(|b| b.fourcc == *b"sinf")?;

    let sinf = sinf.body(body);
    top(sinf, *b"frma")?.body(sinf).try_into().ok()
}

fn clear_children(body: &[u8]) -> Result<Vec<u8>> {
    Ok(boxes(body, 28, body.len())?
        .into_iter()
        .filter(|b| b.fourcc != *b"sinf")
        .flat_map(|b| body[b.start..b.end()].to_vec())
        .collect())
}

fn alac_child(body: &[u8], from: usize) -> Option<Vec<u8>> {
    boxes(body, from, body.len())
        .ok()?
        .into_iter()
        .find(|b| b.fourcc == *b"alac")
        .map(|b| body[b.start..b.end()].to_vec())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tenc {
    pub is_protected: bool,
    pub iv_size: u8,
    pub kid: [u8; 16],
    pub crypt_blocks: u8,
    pub skip_blocks: u8,
    pub constant_iv: Vec<u8>,
}

impl Tenc {
    pub(crate) fn full_sample() -> Self {
        Self {
            is_protected: true,
            iv_size: 0,
            kid: [0; 16],
            crypt_blocks: 0,
            skip_blocks: 0,
            constant_iv: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SencEntry {
    pub iv: Vec<u8>,
    pub subsamples: Vec<(u16, u32)>,
}

fn boxes_fill_exactly(data: &[u8], start: usize, end: usize) -> bool {
    if start + 8 > end {
        return false;
    }

    let mut offset = start;
    let mut count = 0usize;

    while offset + 8 <= end {
        let size = u32::from_be_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]) as usize;
        let (header, size) = if size == 1 {
            if offset + 16 > end {
                return false;
            }
            (
                16,
                u64::from_be_bytes([
                    data[offset + 8],
                    data[offset + 9],
                    data[offset + 10],
                    data[offset + 11],
                    data[offset + 12],
                    data[offset + 13],
                    data[offset + 14],
                    data[offset + 15],
                ]) as usize,
            )
        } else if size == 0 {
            return false;
        } else {
            (8, size)
        };

        if size < header || size > end - offset {
            return false;
        }

        let fourcc = &data[offset + 4..offset + 8];

        if !fourcc.iter().all(|byte| (0x20..=0x7e).contains(byte)) {
            return false;
        }

        count += 1;
        offset += size;
    }
    offset == end && count > 0
}

fn sample_entry_child_start(data: &[u8], fourcc: FourCc, payload: usize, end: usize) -> usize {
    let video = fourcc == *b"encv" || fourcc == *b"avc1";
    let candidates: &[usize] = if video { &[78, 8] } else { &[28, 44, 64, 8] };

    for skip in candidates {
        let position = payload + skip;

        if position + 8 > end {
            continue;
        }

        if boxes_fill_exactly(data, position, end) {
            return position;
        }
    }

    let start = payload + 8;

    if end > 7 {
        for position in start..(end - 7) {
            if boxes_fill_exactly(data, position, end) {
                return position;
            }
        }
    }
    payload + if video { 78 } else { 28 }
}

fn decode_tenc(payload: &[u8]) -> Result<Tenc> {
    if payload.len() < 24 {
        return Err(AppleError::Manifest("tenc too short".into()));
    }

    let version = payload[0];
    let pattern = if version > 0 { payload[5] } else { 0 };
    let is_protected = payload[6] != 0;
    let iv_size = payload[7];
    let mut kid = [0u8; 16];

    kid.copy_from_slice(&payload[8..24]);

    let mut constant_iv = Vec::new();

    if is_protected && iv_size == 0 && payload.len() > 24 {
        let length = payload[24] as usize;

        if payload.len() < 25 + length {
            return Err(AppleError::Manifest("tenc constant IV truncated".into()));
        }

        constant_iv.extend_from_slice(&payload[25..25 + length]);
    }
    Ok(Tenc {
        is_protected,
        iv_size,
        kid,
        crypt_blocks: (pattern >> 4) & 0x0f,
        skip_blocks: pattern & 0x0f,
        constant_iv,
    })
}

pub fn parse_tenc_entries(init: &[u8]) -> Result<HashMap<u32, Tenc>> {
    let moov = boxes(init, 0, init.len())?
        .into_iter()
        .find(|b| b.fourcc == *b"moov")
        .ok_or_else(|| AppleError::Manifest("no moov box".into()))?;
    let trak =
        descend(init, &moov, *b"trak").ok_or_else(|| AppleError::Manifest("no trak".into()))?;
    let mdia =
        descend(init, &trak, *b"mdia").ok_or_else(|| AppleError::Manifest("no mdia".into()))?;
    let minf =
        descend(init, &mdia, *b"minf").ok_or_else(|| AppleError::Manifest("no minf".into()))?;
    let stbl =
        descend(init, &minf, *b"stbl").ok_or_else(|| AppleError::Manifest("no stbl".into()))?;
    let stsd =
        descend(init, &stbl, *b"stsd").ok_or_else(|| AppleError::Manifest("no stsd".into()))?;

    if stsd.body_len < 8 {
        return Err(AppleError::Manifest("stsd too short".into()));
    }

    let entries = boxes(init, stsd.start + stsd.header_len + 8, stsd.end())?;
    let mut found = HashMap::new();

    for (index, entry) in entries.into_iter().enumerate() {
        let child_start = sample_entry_child_start(
            init,
            entry.fourcc,
            entry.start + entry.header_len,
            entry.end(),
        );
        let children = boxes(init, child_start, entry.end())?;

        for sinf in children.iter().filter(|b| b.fourcc == *b"sinf") {
            let sinf_children = boxes(init, sinf.start + sinf.header_len, sinf.end())?;

            for schi in sinf_children.iter().filter(|b| b.fourcc == *b"schi") {
                let schi_children = boxes(init, schi.start + schi.header_len, schi.end())?;

                for tenc in schi_children.iter().filter(|b| b.fourcc == *b"tenc") {
                    found.insert((index + 1) as u32, decode_tenc(tenc.body(init))?);
                }
            }
        }
    }

    if found.is_empty() {
        return Err(AppleError::Manifest("no tenc box".into()));
    }
    Ok(found)
}

pub fn parse_senc_entries(
    data: &[u8],
    start: usize,
    len: usize,
    iv_size: u8,
) -> Result<Vec<SencEntry>> {
    if start + len > data.len() {
        return Err(AppleError::Manifest("senc outside segment".into()));
    }

    let payload = &data[start..start + len];

    if payload.len() < 8 {
        return Ok(Vec::new());
    }

    let flags = u32::from_be_bytes([0, payload[1], payload[2], payload[3]]);
    let count = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
    let mut position = 8usize;

    if count > MOST_SAMPLES {
        return Err(AppleError::Manifest("too many senc entries".into()));
    }

    let mut entries = Vec::with_capacity(count);

    for _ in 0..count {
        let mut iv = Vec::new();

        if iv_size > 0 {
            let size = usize::from(iv_size);

            if position + size > payload.len() {
                return Err(AppleError::Manifest("senc IV truncated".into()));
            }

            iv.extend_from_slice(&payload[position..position + size]);
            position += size;
        }

        let mut subsamples = Vec::new();

        if flags & 0x2 != 0 {
            if position + 2 > payload.len() {
                return Err(AppleError::Manifest(
                    "senc subsample count truncated".into(),
                ));
            }

            let count = u16::from_be_bytes([payload[position], payload[position + 1]]) as usize;

            position += 2;

            for _ in 0..count {
                if position + 6 > payload.len() {
                    return Err(AppleError::Manifest("senc subsample truncated".into()));
                }

                let clear = u16::from_be_bytes([payload[position], payload[position + 1]]);
                let encrypted = u32::from_be_bytes([
                    payload[position + 2],
                    payload[position + 3],
                    payload[position + 4],
                    payload[position + 5],
                ]);

                position += 6;
                subsamples.push((clear, encrypted));
            }
        }

        entries.push(SencEntry { iv, subsamples });
    }
    Ok(entries)
}

pub fn retype_init(data: &[u8], target: FourCc, keep_cookie: bool) -> Result<Vec<u8>> {
    let out = data.to_vec();
    let moov = boxes(&out, 0, out.len())?
        .into_iter()
        .find(|b| b.fourcc == *b"moov")
        .ok_or_else(|| AppleError::Manifest("no moov box".into()))?;

    let trak =
        descend(&out, &moov, *b"trak").ok_or_else(|| AppleError::Manifest("no trak".into()))?;
    let mdia =
        descend(&out, &trak, *b"mdia").ok_or_else(|| AppleError::Manifest("no mdia".into()))?;
    let minf =
        descend(&out, &mdia, *b"minf").ok_or_else(|| AppleError::Manifest("no minf".into()))?;
    let stbl =
        descend(&out, &minf, *b"stbl").ok_or_else(|| AppleError::Manifest("no stbl".into()))?;
    let stsd =
        descend(&out, &stbl, *b"stsd").ok_or_else(|| AppleError::Manifest("no stsd".into()))?;

    if stsd.body(&out).len() < 8 {
        return Err(AppleError::Manifest("stsd too short".into()));
    }

    let entries = boxes(&out, stsd.start + stsd.header_len + 8, stsd.end())?;
    let entry = entries
        .into_iter()
        .next()
        .ok_or_else(|| AppleError::Manifest("no sample entry".into()))?;

    if entry.body_len < 28 {
        return Err(AppleError::Manifest("sample entry too short".into()));
    }

    let body = entry.body(&out);

    let cookie = if target != *b"alac" {
        clear_children(body)?
    } else if keep_cookie {
        alac_child(body, 28).unwrap_or_else(|| synth_alac_box(body))
    } else {
        synth_alac_box(body)
    };

    let mut new_entry = Vec::with_capacity(8 + 28 + cookie.len());

    new_entry.extend_from_slice(&((8 + 28 + cookie.len()) as u32).to_be_bytes());
    new_entry.extend_from_slice(&target);
    new_entry.extend_from_slice(&body[..28]);
    new_entry.extend_from_slice(&cookie);

    let mut new_stsd_body = Vec::with_capacity(8 + new_entry.len());

    new_stsd_body.extend_from_slice(&stsd.body(&out)[..4]);
    new_stsd_body.extend_from_slice(&1u32.to_be_bytes());
    new_stsd_body.extend_from_slice(&new_entry);

    let delta = new_stsd_body.len() as i64 - stsd.body_len as i64;
    let mut patched = out.clone();

    for ancestor in [&moov, &trak, &mdia, &minf, &stbl, &stsd] {
        let old = u32::from_be_bytes([
            patched[ancestor.start],
            patched[ancestor.start + 1],
            patched[ancestor.start + 2],
            patched[ancestor.start + 3],
        ]);
        let updated = i64::from(old) + delta;
        let updated =
            u32::try_from(updated).map_err(|_| AppleError::Manifest("box size overflow".into()))?;

        patched[ancestor.start..ancestor.start + 4].copy_from_slice(&updated.to_be_bytes());
    }

    let mut rebuilt = Vec::with_capacity(patched.len() + delta.max(0) as usize);

    rebuilt.extend_from_slice(&patched[..stsd.start + stsd.header_len]);
    rebuilt.extend_from_slice(&new_stsd_body);
    rebuilt.extend_from_slice(&patched[stsd.end()..]);
    Ok(rebuilt)
}

fn synth_alac_box(body: &[u8]) -> Vec<u8> {
    let channels = u16::from_be_bytes([body[16], body[17]]);
    let depth = u16::from_be_bytes([body[18], body[19]]);
    let rate = u32::from_be_bytes([body[24], body[25], body[26], body[27]]) >> 16;
    let depth = if depth == 0 || depth > 32 { 16 } else { depth } as u8;

    let mut out = Vec::with_capacity(36);

    out.extend_from_slice(&36u32.to_be_bytes());
    out.extend_from_slice(b"alac");
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&4096u32.to_be_bytes());
    out.push(0);
    out.push(depth);
    out.push(40);
    out.push(10);
    out.push(14);
    out.push(channels.min(8) as u8);
    out.extend_from_slice(&255u16.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&rate.to_be_bytes());
    out
}

pub fn patch_durations(init: &[u8], total_seconds: f64) -> Result<Vec<u8>> {
    let mut out = init.to_vec();

    let moov = boxes(&out, 0, out.len())?
        .into_iter()
        .find(|b| b.fourcc == *b"moov")
        .ok_or_else(|| AppleError::Manifest("no moov box".into()))?;

    let mut targets: Vec<BoxRef> = boxes(&out, moov.start + moov.header_len, moov.end())?
        .into_iter()
        .filter(|b| b.fourcc == *b"mvhd")
        .collect();

    if let Some(trak) = descend(&out, &moov, *b"trak") {
        if let Some(mdia) = descend(&out, &trak, *b"mdia") {
            targets.extend(
                boxes(&out, mdia.start + mdia.header_len, mdia.end())?
                    .into_iter()
                    .filter(|b| b.fourcc == *b"mdhd"),
            );
        }
    }

    for target in targets {
        let body = target.body(&out);

        if body.len() < 4 {
            continue;
        }

        let version = body[0];

        let (timescale_at, duration_at, wide) = if version == 1 {
            (20, 24, true)
        } else {
            (12, 16, false)
        };

        if body.len() < duration_at + if wide { 8 } else { 4 } {
            continue;
        }

        let timescale = u32::from_be_bytes([
            body[timescale_at],
            body[timescale_at + 1],
            body[timescale_at + 2],
            body[timescale_at + 3],
        ]);

        if timescale == 0 {
            continue;
        }

        let duration = (total_seconds * f64::from(timescale)).round().max(0.0) as u64;
        let at = target.start + target.header_len + duration_at;
        if wide {
            out[at..at + 8].copy_from_slice(&duration.to_be_bytes());
        } else {
            out[at..at + 4]
                .copy_from_slice(&(duration.min(u64::from(u32::MAX)) as u32).to_be_bytes());
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fragment {
    pub moof: Vec<u8>,

    pub data_offset: usize,

    pub sample_sizes: Vec<u32>,

    pub mdat_payload: usize,
    pub mdat_len: usize,

    pub senc: Option<(usize, usize)>,

    pub sample_description_index: u32,
}

pub fn parse_fragment(data: &[u8], start: usize) -> Result<Option<(Fragment, usize)>> {
    let moof = boxes(data, start, data.len())?
        .into_iter()
        .find(|b| b.fourcc == *b"moof");
    let Some(moof) = moof else { return Ok(None) };
    let traf = descend(data, &moof, *b"traf")
        .ok_or_else(|| AppleError::Manifest("moof without traf".into()))?;
    let tfhd =
        descend(data, &traf, *b"tfhd").ok_or_else(|| AppleError::Manifest("no tfhd".into()))?;

    let mut truns = boxes(data, traf.start + traf.header_len, traf.end())?
        .into_iter()
        .filter(|b| b.fourcc == *b"trun");

    let first = truns
        .next()
        .ok_or_else(|| AppleError::Manifest("no trun".into()))?;
    let (mut sample_sizes, data_offset) = parse_trun(first.body(data))?;

    for trun in truns {
        sample_sizes.extend(parse_trun(trun.body(data))?.0);
    }

    let tfhd_body = tfhd.body(data);
    let (base_data_offset, default_sample_size, sample_description_index) = parse_tfhd(tfhd_body);

    if default_sample_size != 0 {
        for size in &mut sample_sizes {
            if *size == 0 {
                *size = default_sample_size;
            }
        }
    }

    let senc = descend(data, &traf, *b"senc").map(|b| (b.start + b.header_len, b.body_len));

    let moof_end = moof.end();
    let mdat_box = boxes(data, moof_end, data.len())?
        .into_iter()
        .next()
        .filter(|b| b.fourcc == *b"mdat")
        .ok_or_else(|| AppleError::Manifest("missing mdat".into()))?;

    let base = base_data_offset.unwrap_or(moof.start);
    let payload = base
        .checked_add(data_offset)
        .ok_or_else(|| AppleError::Manifest("data offset too large".into()))?;
    let _ = default_sample_size;

    Ok(Some((
        Fragment {
            moof: data[moof.start..moof.end()].to_vec(),
            data_offset: payload,
            sample_sizes,
            mdat_payload: mdat_box.start + mdat_box.header_len,
            mdat_len: mdat_box.body_len,
            senc,
            sample_description_index,
        },
        mdat_box.end(),
    )))
}

fn parse_trun(body: &[u8]) -> Result<(Vec<u32>, usize)> {
    if body.len() < 8 {
        return Err(AppleError::Manifest("trun too short".into()));
    }

    let flags = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
    let count = u32::from_be_bytes([body[4], body[5], body[6], body[7]]) as usize;

    if count > MOST_SAMPLES {
        return Err(AppleError::Manifest("too many trun samples".into()));
    }

    let mut sizes = Vec::new();
    let mut off = 8;

    let data_offset = if flags & 0x1 != 0 {
        if off + 4 > body.len() {
            return Err(AppleError::Manifest("trun data_offset truncated".into()));
        }

        let value =
            u32::from_be_bytes([body[off], body[off + 1], body[off + 2], body[off + 3]]) as usize;

        off += 4;
        value
    } else {
        0
    };

    if flags & 0x4 != 0 {
        off += 4;
    }

    for _ in 0..count {
        if flags & 0x100 != 0 {
            off += 4;
        }

        let size = if flags & 0x200 != 0 {
            if off + 4 > body.len() {
                return Err(AppleError::Manifest("trun entry truncated".into()));
            }

            let v = u32::from_be_bytes([body[off], body[off + 1], body[off + 2], body[off + 3]]);

            off += 4;
            v
        } else {
            0
        };

        sizes.push(size);

        if flags & 0x400 != 0 {
            off += 4;
        }

        if flags & 0x800 != 0 {
            off += 4;
        }
    }
    Ok((sizes, data_offset))
}

fn parse_tfhd(body: &[u8]) -> (Option<usize>, u32, u32) {
    if body.len() < 8 {
        return (None, 0, 1);
    }

    let flags = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
    let mut off = 8;

    let base = if flags & 0x1 != 0 {
        if off + 8 > body.len() {
            return (None, 0, 1);
        }

        let value = u64::from_be_bytes([
            body[off],
            body[off + 1],
            body[off + 2],
            body[off + 3],
            body[off + 4],
            body[off + 5],
            body[off + 6],
            body[off + 7],
        ]);

        off += 8;
        Some(value as usize)
    } else {
        None
    };
    let mut description_index = 1;

    if flags & 0x2 != 0 {
        if off + 4 <= body.len() {
            description_index =
                u32::from_be_bytes([body[off], body[off + 1], body[off + 2], body[off + 3]]);
        }

        off += 4;
    }

    if flags & 0x8 != 0 {
        off += 4;
    }

    let default_size = if flags & 0x10 != 0 && off + 4 <= body.len() {
        u32::from_be_bytes([body[off], body[off + 1], body[off + 2], body[off + 3]])
    } else {
        0
    };
    (base, default_size, description_index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iterates_simple_boxes() {
        let mut data = Vec::new();

        data.extend_from_slice(&12u32.to_be_bytes());
        data.extend_from_slice(b"ftyp");
        data.extend_from_slice(b"isom");
        data.extend_from_slice(&8u32.to_be_bytes());
        data.extend_from_slice(b"free");

        let found = boxes(&data, 0, data.len()).expect("boxes");

        assert_eq!(found.len(), 2);
        assert_eq!(found[0].fourcc, *b"ftyp");
        assert_eq!(found[1].fourcc, *b"free");
    }

    #[test]
    fn rejects_short_size() {
        let mut data = Vec::new();

        data.extend_from_slice(&4u32.to_be_bytes());
        data.extend_from_slice(b"junk");

        assert!(boxes(&data, 0, data.len()).is_err());
    }

    #[test]
    fn rejects_overrun() {
        let mut data = Vec::new();

        data.extend_from_slice(&64u32.to_be_bytes());
        data.extend_from_slice(b"mdat");
        data.extend_from_slice(b"xx");

        assert!(boxes(&data, 0, data.len()).is_err());
    }

    #[test]
    fn handles_zero_size_to_end() {
        let mut data = Vec::new();

        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(b"mdat");
        data.extend_from_slice(b"payload!");

        let found = boxes(&data, 0, data.len()).expect("boxes");

        assert_eq!(found[0].body_len, 8);
    }

    #[test]
    fn handles_64bit_size() {
        let mut data = Vec::new();

        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(b"mdat");
        data.extend_from_slice(&20u64.to_be_bytes());
        data.extend_from_slice(b"0123");

        let found = boxes(&data, 0, data.len()).expect("boxes");

        assert_eq!(found[0].header_len, 16);
        assert_eq!(found[0].body_len, 4);
    }

    #[test]
    fn rejects_a_64bit_size_that_wraps_around() {
        let mut data = mp4_box(b"free", &[]);

        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(b"evil");
        data.extend_from_slice(&(u64::MAX - 7).to_be_bytes());

        assert!(boxes(&data, 0, data.len()).is_err());
        assert!(!boxes_fill_exactly(&data, 0, data.len()));
    }

    #[test]
    fn rejects_more_samples_than_a_segment_has() {
        let body = words(&[0, u32::MAX]);

        assert!(parse_senc_entries(&body, 0, body.len(), 0).is_err());
        assert!(parse_trun(&body).is_err());
    }

    fn mp4_box(fourcc: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = (8 + body.len() as u32).to_be_bytes().to_vec();

        out.extend_from_slice(fourcc);
        out.extend_from_slice(body);
        out
    }

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    #[test]
    fn trun_with_sample_duration_reads_sizes() {
        let body = words(&[0x301, 2, 100, 4096, 11, 1640, 7]);
        let (sizes, data_offset) = parse_trun(&body).expect("trun");

        assert_eq!(sizes, [11, 7]);
        assert_eq!(data_offset, 100);
    }

    #[test]
    fn trun_with_duration_and_size_without_data_offset() {
        let body = words(&[0x300, 2, 4096, 11, 4096, 7]);

        assert_eq!(parse_trun(&body).expect("trun").0, [11, 7]);
    }

    #[test]
    fn trun_with_size_only() {
        let body = words(&[0x201, 2, 100, 11, 7]);

        assert_eq!(parse_trun(&body).expect("trun").0, [11, 7]);
    }

    #[test]
    fn senc_inside_traf_does_not_disturb_the_fragment() {
        let traf = [
            mp4_box(b"tfhd", &words(&[0x02_0002, 1, 2])),
            mp4_box(b"senc", &words(&[0, 0])),
            mp4_box(b"trun", &words(&[0x301, 1, 0, 1640, 3])),
        ]
        .concat();
        let moof = mp4_box(b"moof", &mp4_box(b"traf", &traf));
        let data = [moof, mp4_box(b"mdat", &[1, 2, 3])].concat();
        let (fragment, next) = parse_fragment(&data, 0).expect("parse").expect("fragment");

        assert_eq!(fragment.sample_sizes, [3]);
        assert_eq!(fragment.mdat_len, 3);
        assert_eq!(fragment.sample_description_index, 2);
        assert_eq!(fragment.senc.map(|(_, len)| len), Some(8));
        assert_eq!(next, data.len());
    }

    #[test]
    fn every_trun_of_the_traf_contributes_samples() {
        let traf = [
            mp4_box(b"tfhd", &words(&[0x02_0000, 1])),
            mp4_box(b"trun", &words(&[0x201, 2, 0, 3, 2])),
            mp4_box(b"trun", &words(&[0x201, 1, 5, 4])),
        ]
        .concat();
        let moof = mp4_box(b"moof", &mp4_box(b"traf", &traf));
        let data = [moof, mp4_box(b"mdat", &[0; 9])].concat();
        let (fragment, _) = parse_fragment(&data, 0).expect("parse").expect("fragment");

        assert_eq!(fragment.sample_sizes, [3, 2, 4]);
    }
}
