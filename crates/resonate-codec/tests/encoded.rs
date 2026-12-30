#[cfg(unix)]
use std::os::unix::fs::MetadataExt as _;
use std::{
    env, fs,
    io::{self, Cursor, Read, Seek, SeekFrom},
    ops::Range,
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

use lofty::{
    ape::{ApeFile, ApeItem, ApeTag},
    config::{ParseOptions, WriteOptions},
    file::AudioFile as _,
    tag::{ItemValue, TagExt as _},
    wavpack::WavPackFile,
};
use resonate_codec::{
    Codec, Container, CoverArt, CueStamp, CueStart, DecodeStatus, Decoder, Error, Faststart,
    FileTags, Holes, ImageFormat, LocalFiles, Media, MediaProvider, Picturing, Popularity, Rated,
    Sources, TagEdit, TagField, TagSet, TagSink, TagSource, Writing, probe, probe_cover_art,
    probe_stream,
};
use resonate_core::{
    AudioBuffer, ChannelCount, ChannelLayout, ChannelPosition, FrameSpan, Frames, MediaLocation,
    Places, SampleFormat, SampleRate, SourceId, StreamSpec,
};
use rustfft::{FftPlanner, num_complex::Complex};

const REQUIRED_BY: &str = "RESONATE_CODEC_ENCODED_TESTS";
const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const SECONDS: usize = 2;

const PCM_EXTENSIBLE: u16 = 0xFFFE;
const PCM: u16 = 1;
const SURROUND_MASK: u32 = 0x3F;
const PCM_SUBFORMAT: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

const DSD64: u32 = 2_822_400;
const DSF_BLOCK: usize = 4_096;

const ADTS_HEADER_BYTES: usize = 7;
const ADTS_CRC_BYTES: usize = 2;
const ADTS_SYNC: u8 = 0xFF;
const ADTS_SYNC_TAIL: u8 = 0xF0;
const ADTS_PROTECTION_ABSENT: u8 = 0x1;

const AAC_FRAMES_PER_PACKET: u32 = 1_024;
const AAC_PRIMING: u32 = 1_024;
const CAF_VERSION: u16 = 1;
const CAF_MPEG4_AAC_LC: u32 = 2;
const CAF_VARIABLE_BYTES_PER_PACKET: u32 = 0;
const CAF_UNUSED_BITS_PER_CHANNEL: u32 = 0;
const CAF_NO_EDITS: u32 = 0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BitsPerSample {
    LeastFirst,
    MostFirst,
}

impl BitsPerSample {
    const fn declared(self) -> u32 {
        match self {
            Self::LeastFirst => 1,
            Self::MostFirst => 8,
        }
    }
}

fn dsf(rate: u32, channels: u16, hertz: f64, bits: BitsPerSample) -> Vec<u8> {
    let lanes = usize::from(channels);
    let blocks = 16;
    let per_channel = blocks * DSF_BLOCK;
    let total_bits = (per_channel * 8) as u64;

    let mut planes = vec![Vec::with_capacity(per_channel); lanes];

    for (lane, plane) in planes.iter_mut().enumerate() {
        let mut error = 0.0_f64;
        let tone = hertz * (lane as f64 + 1.0);
        let mut byte = 0_u8;

        for n in 0..per_channel * 8 {
            let wanted = 0.5 * (std::f64::consts::TAU * tone * n as f64 / f64::from(rate)).sin();

            error += wanted;

            let high = error > 0.0;

            error -= if high { 1.0 } else { -1.0 };

            let within = n % 8;
            let set = u8::from(high);

            byte |= match bits {
                BitsPerSample::LeastFirst => set << within,
                BitsPerSample::MostFirst => set << (7 - within),
            };

            if within == 7 {
                plane.push(byte);
                byte = 0;
            }
        }
    }

    let mut data = Vec::with_capacity(per_channel * lanes);

    for block in 0..blocks {
        for plane in &planes {
            data.extend_from_slice(&plane[block * DSF_BLOCK..(block + 1) * DSF_BLOCK]);
        }
    }

    let mut fmt = Vec::new();

    fmt.extend_from_slice(b"fmt ");
    fmt.extend_from_slice(&52_u64.to_le_bytes());
    fmt.extend_from_slice(&1_u32.to_le_bytes());
    fmt.extend_from_slice(&0_u32.to_le_bytes());
    fmt.extend_from_slice(&u32::from(channels).to_le_bytes());
    fmt.extend_from_slice(&u32::from(channels).to_le_bytes());
    fmt.extend_from_slice(&rate.to_le_bytes());
    fmt.extend_from_slice(&bits.declared().to_le_bytes());
    fmt.extend_from_slice(&total_bits.to_le_bytes());
    fmt.extend_from_slice(&(DSF_BLOCK as u32).to_le_bytes());
    fmt.extend_from_slice(&0_u32.to_le_bytes());

    let mut chunk = Vec::new();

    chunk.extend_from_slice(b"data");
    chunk.extend_from_slice(&((data.len() + 12) as u64).to_le_bytes());
    chunk.extend_from_slice(&data);

    let total = (28 + fmt.len() + chunk.len()) as u64;
    let mut file = Vec::with_capacity(total as usize);

    file.extend_from_slice(b"DSD ");
    file.extend_from_slice(&28_u64.to_le_bytes());
    file.extend_from_slice(&total.to_le_bytes());
    file.extend_from_slice(&0_u64.to_le_bytes());
    file.extend_from_slice(&fmt);
    file.extend_from_slice(&chunk);
    file
}

const REAL_FIXTURES: &str = "RESONATE_REAL_FIXTURES";

const READABLE_EXTENSIONS: [&str; 14] = [
    "aac", "aif", "aiff", "caf", "flac", "m4a", "m4b", "mka", "mp3", "mp4", "oga", "ogg", "opus",
    "wav",
];

const ONE_PIXEL_PNG: [u8; 69] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0xC9, 0xFE, 0x92, 0xEF, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

const FLAC_MAGIC: [u8; 4] = *b"fLaC";
const FLAC_LAST_BLOCK: u8 = 0x80;
const FLAC_BLOCK_HEADER: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FlacBlock {
    StreamInfo,
    Padding,
    SeekTable,
    VorbisComment,
    CueSheet,
    Picture,
    Other,
}

impl FlacBlock {
    fn of(kind: u8) -> Self {
        match kind {
            0 => Self::StreamInfo,
            1 => Self::Padding,
            3 => Self::SeekTable,
            4 => Self::VorbisComment,
            5 => Self::CueSheet,
            6 => Self::Picture,
            _ => Self::Other,
        }
    }
}

fn blocks(path: &Path) -> Vec<FlacBlock> {
    let held = fs::read(path).expect("a flac file reads back");

    assert!(held.starts_with(&FLAC_MAGIC), "not a flac file");

    let mut found = Vec::new();
    let mut at = FLAC_MAGIC.len();

    while let Some(header) = held.get(at..at + FLAC_BLOCK_HEADER) {
        let kind = header[0] & !FLAC_LAST_BLOCK;
        let size = u32::from_be_bytes([0, header[1], header[2], header[3]]) as usize;

        found.push(FlacBlock::of(kind));

        at += FLAC_BLOCK_HEADER + size;

        if header[0] & FLAC_LAST_BLOCK != 0 {
            break;
        }
    }
    found
}

#[derive(Clone, Copy)]
struct Shape {
    rate: u32,
    channels: u16,
    bits: u16,
}

const CD: Shape = Shape {
    rate: RATE,
    channels: CHANNELS,
    bits: 16,
};

const STUDIO: Shape = Shape {
    rate: 96_000,
    channels: 2,
    bits: 24,
};

const SURROUND: Shape = Shape {
    rate: 48_000,
    channels: 6,
    bits: 24,
};

const BROADCAST: Shape = Shape {
    rate: 48_000,
    channels: 2,
    bits: 16,
};

const SPOKEN: Shape = Shape {
    rate: 22_050,
    channels: 1,
    bits: 16,
};

impl Shape {
    const fn frames(self) -> usize {
        self.rate as usize * SECONDS
    }

    const fn bytes_per_sample(self) -> usize {
        self.bits as usize / 8
    }

    const fn block_align(self) -> u16 {
        self.channels * self.bits / 8
    }

    fn full_scale(self) -> f64 {
        f64::from(1_u32 << (self.bits - 1))
    }
}

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let root = env::temp_dir().join(format!(
            "resonate-encoded-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&root).expect("a writable temporary directory");
        Self { root }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn ffmpeg() -> bool {
    tool("ffmpeg", "-version")
}

fn tool(name: &str, ask: &str) -> bool {
    Command::new(name)
        .arg(ask)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn ran(name: &str, arguments: &[&str]) -> bool {
    Command::new(name)
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn tone(shape: Shape) -> Vec<i32> {
    let amplitude = shape.full_scale() * 0.9;
    let mut samples = Vec::with_capacity(shape.frames() * usize::from(shape.channels));

    for frame in 0..shape.frames() {
        let time = frame as f64 / f64::from(shape.rate);

        for channel in 0..shape.channels {
            let hz = 440.0 * 1.26_f64.powi(i32::from(channel));
            let wave = (2.0 * std::f64::consts::PI * hz * time).sin();

            samples.push((wave * amplitude) as i32);
        }
    }
    samples
}

fn wav(path: &Path, shape: Shape, samples: &[i32]) {
    let mut body = b"WAVE".to_vec();

    chunk(&mut body, b"fmt ", &wave_fmt(shape));
    chunk(&mut body, b"data", &wave_data(shape, samples));

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    fs::write(path, file).expect("a writable temporary file");
}

fn wave_data(shape: Shape, samples: &[i32]) -> Vec<u8> {
    let stride = shape.bytes_per_sample();
    let mut data = Vec::with_capacity(samples.len() * stride);

    for sample in samples {
        data.extend_from_slice(
            sample
                .to_le_bytes()
                .get(..stride)
                .expect("a sample is at most four bytes wide"),
        );
    }
    data
}

fn wave_fmt(shape: Shape) -> Vec<u8> {
    let extensible = shape.channels > 2;
    let align = shape.block_align();
    let mut fmt = Vec::new();

    fmt.extend_from_slice(&if extensible { PCM_EXTENSIBLE } else { PCM }.to_le_bytes());
    fmt.extend_from_slice(&shape.channels.to_le_bytes());
    fmt.extend_from_slice(&shape.rate.to_le_bytes());
    fmt.extend_from_slice(&(shape.rate * u32::from(align)).to_le_bytes());
    fmt.extend_from_slice(&align.to_le_bytes());
    fmt.extend_from_slice(&shape.bits.to_le_bytes());

    if extensible {
        fmt.extend_from_slice(&22_u16.to_le_bytes());
        fmt.extend_from_slice(&shape.bits.to_le_bytes());
        fmt.extend_from_slice(&SURROUND_MASK.to_le_bytes());
        fmt.extend_from_slice(&PCM_SUBFORMAT);
    }
    fmt
}

const WAVE64_RIFF: [u8; 16] = [
    0x72, 0x69, 0x66, 0x66, 0x2E, 0x91, 0xCF, 0x11, 0xA5, 0xD6, 0x28, 0xDB, 0x04, 0xC1, 0x00, 0x00,
];
const WAVE64_TAIL: [u8; 12] = [
    0xF3, 0xAC, 0xD3, 0x11, 0x8C, 0xD1, 0x00, 0xC0, 0x4F, 0x8E, 0xDB, 0x8A,
];
const WAVE64_HEADER: u64 = 24;
const UNSTATED: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
enum Wide {
    Rf64,
    Bw64,
    Wave64,
}

fn wide_wave(path: &Path, wide: Wide, shape: Shape, samples: &[i32]) {
    let fmt = wave_fmt(shape);
    let data = wave_data(shape, samples);

    let file = match wide {
        Wide::Rf64 | Wide::Bw64 => {
            let mut ds64 = Vec::new();

            ds64.extend_from_slice(&0_u64.to_le_bytes());
            ds64.extend_from_slice(&(data.len() as u64).to_le_bytes());
            ds64.extend_from_slice(
                &(samples.len() as u64 / u64::from(shape.channels)).to_le_bytes(),
            );
            ds64.extend_from_slice(&0_u32.to_le_bytes());

            let mut body = b"WAVE".to_vec();

            chunk(&mut body, b"ds64", &ds64);
            chunk(&mut body, b"fmt ", &fmt);
            body.extend_from_slice(b"data");
            body.extend_from_slice(&UNSTATED.to_le_bytes());
            body.extend_from_slice(&data);

            let mut file = match wide {
                Wide::Bw64 => b"BW64".to_vec(),
                Wide::Rf64 | Wide::Wave64 => b"RF64".to_vec(),
            };

            file.extend_from_slice(&UNSTATED.to_le_bytes());
            file.extend_from_slice(&body);
            file
        }

        Wide::Wave64 => {
            let mut body = Vec::new();

            wave64_chunk(&mut body, *b"fmt ", &fmt);
            wave64_chunk(&mut body, *b"data", &data);

            let mut file = WAVE64_RIFF.to_vec();

            file.extend_from_slice(&(body.len() as u64 + 40).to_le_bytes());
            file.extend_from_slice(b"wave");
            file.extend_from_slice(&WAVE64_TAIL);
            file.extend_from_slice(&body);
            file
        }
    };

    fs::write(path, file).expect("a writable temporary file");
}

fn wave64_chunk(into: &mut Vec<u8>, id: [u8; 4], payload: &[u8]) {
    into.extend_from_slice(&id);
    into.extend_from_slice(&WAVE64_TAIL);
    into.extend_from_slice(&(payload.len() as u64 + WAVE64_HEADER).to_le_bytes());
    into.extend_from_slice(payload);

    while !into.len().is_multiple_of(8) {
        into.push(0);
    }
}

fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
    into.extend_from_slice(id);
    into.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    into.extend_from_slice(payload);

    if payload.len() % 2 == 1 {
        into.push(0);
    }
}

fn encode(source: &Path, target: &Path, codec: &[&str]) -> bool {
    let mut command = Command::new("ffmpeg");

    command
        .args(["-y", "-v", "error", "-i"])
        .arg(source)
        .args(codec)
        .args(["-metadata", "title=Slow Water"])
        .args(["-metadata", "artist=Example Band"])
        .args(["-metadata", "album=Low Tide"])
        .args(["-metadata", "album_artist=Example Band"])
        .args(["-metadata", "date=1971"])
        .args(["-metadata", "track=2"])
        .arg(target)
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    command.status().is_ok_and(|status| status.success()) && target.exists()
}

fn adts_packets(stream: &[u8]) -> Option<Vec<&[u8]>> {
    let mut packets = Vec::new();
    let mut at = 0;

    while at < stream.len() {
        let header = stream.get(at..at + ADTS_HEADER_BYTES)?;

        if header[0] != ADTS_SYNC || header[1] & ADTS_SYNC_TAIL != ADTS_SYNC_TAIL {
            return None;
        }

        let head = if header[1] & ADTS_PROTECTION_ABSENT == 0 {
            ADTS_HEADER_BYTES + ADTS_CRC_BYTES
        } else {
            ADTS_HEADER_BYTES
        };
        let length = adts_frame_length(header);

        packets.push(stream.get(at + head..at + length)?);
        at += length;
    }

    (!packets.is_empty()).then_some(packets)
}

fn adts_frame_length(header: &[u8]) -> usize {
    (usize::from(header[3] & 0x3) << 11)
        | (usize::from(header[4]) << 3)
        | (usize::from(header[5]) >> 5)
}

fn caf_length(value: u64) -> Vec<u8> {
    let mut bytes = vec![(value & 0x7F) as u8];
    let mut left = value >> 7;

    while left > 0 {
        bytes.push(((left & 0x7F) as u8) | 0x80);
        left >>= 7;
    }

    bytes.reverse();
    bytes
}

fn caf(shape: Shape, packets: &[&[u8]], music: u64, priming: u32, remainder: u32) -> Vec<u8> {
    let mut description = Vec::new();

    description.extend_from_slice(&f64::from(shape.rate).to_be_bytes());
    description.extend_from_slice(b"aac ");
    description.extend_from_slice(&CAF_MPEG4_AAC_LC.to_be_bytes());
    description.extend_from_slice(&CAF_VARIABLE_BYTES_PER_PACKET.to_be_bytes());
    description.extend_from_slice(&AAC_FRAMES_PER_PACKET.to_be_bytes());
    description.extend_from_slice(&u32::from(shape.channels).to_be_bytes());
    description.extend_from_slice(&CAF_UNUSED_BITS_PER_CHANNEL.to_be_bytes());

    let mut table = Vec::new();

    table.extend_from_slice(&(packets.len() as i64).to_be_bytes());
    table.extend_from_slice(&(music as i64).to_be_bytes());
    table.extend_from_slice(&(priming as i32).to_be_bytes());
    table.extend_from_slice(&(remainder as i32).to_be_bytes());

    for packet in packets {
        table.extend_from_slice(&caf_length(packet.len() as u64));
    }

    let mut audio = Vec::new();

    audio.extend_from_slice(&CAF_NO_EDITS.to_be_bytes());

    for packet in packets {
        audio.extend_from_slice(packet);
    }

    let mut held = Vec::new();

    held.extend_from_slice(b"caff");
    held.extend_from_slice(&CAF_VERSION.to_be_bytes());
    held.extend_from_slice(&0_u16.to_be_bytes());

    for (kind, body) in [
        (b"desc", &description),
        (b"pakt", &table),
        (b"data", &audio),
    ] {
        held.extend_from_slice(kind);
        held.extend_from_slice(&(body.len() as i64).to_be_bytes());
        held.extend_from_slice(body);
    }
    held
}

struct Piped(Cursor<Vec<u8>>);

impl Read for Piped {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for Piped {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "a pipe"))
    }
}

struct Decoded {
    samples: Vec<i32>,
    spec: StreamSpec,
}

fn decode(path: &Path) -> Decoded {
    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(path))
        .expect("a well-formed file opens");

    Decoded {
        samples: drain(&mut decoder, info.spec),
        spec: info.spec,
    }
}

fn drain(decoder: &mut Decoder, spec: StreamSpec) -> Vec<i32> {
    decoder.set_output_format(SampleFormat::S32);

    let mut block = AudioBuffer::empty(spec);
    let mut samples = Vec::new();

    while decoder.next_block(&mut block).expect("a clean decode") == DecodeStatus::Decoded {
        match block.data() {
            resonate_core::SampleData::S32(store) => samples.extend_from_slice(store),
            other => panic!("the decoder ignored the requested output format: {other:?}"),
        }
    }
    samples
}

fn drift(decoded: &[i32], wanted: &[i32]) -> f64 {
    let apart = decoded
        .iter()
        .zip(wanted)
        .map(|(held, other)| held.saturating_sub(*other))
        .collect::<Vec<_>>();

    rms(&apart)
}

fn widened(samples: &[i32], bits: u16) -> Vec<i32> {
    samples.iter().map(|sample| sample << (32 - bits)).collect()
}

fn rms(samples: &[i32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }

    let sum: f64 = samples
        .iter()
        .map(|sample| {
            let scaled = f64::from(*sample) / f64::from(i32::MAX);
            scaled * scaled
        })
        .sum();
    (sum / samples.len() as f64).sqrt()
}

fn two_audio_tracks(tree: &Tree, name: &str) -> Option<PathBuf> {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build a {name} fixture");
        return None;
    }

    let source = tree.at("paired.wav");

    wav(&source, CD, &tone(CD));

    let target = tree.at(name);
    let encoded = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(&source)
        .arg("-i")
        .arg(&source)
        .args(["-map", "0:a", "-map", "1:a", "-c:a", "libvorbis"])
        .args(["-metadata", "title=Slow Water"])
        .arg(&target)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    if !encoded.is_ok_and(|status| status.success()) || !target.exists() {
        passed_over!("ffmpeg would not encode {name}");
        return None;
    }
    Some(target)
}

fn fixture(tree: &Tree, name: &str, codec: &[&str]) -> Option<(PathBuf, Vec<i32>)> {
    shaped(tree, CD, name, codec)
}

fn tagged(tree: &Tree, name: &str, codec: &[&str], tags: &[&str]) -> Option<PathBuf> {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build a {name} fixture");
        return None;
    }

    let source = tree.at("tagged.wav");

    wav(&source, CD, &tone(CD));

    let target = tree.at(name);
    let mut command = Command::new("ffmpeg");

    command.args(["-y", "-v", "error", "-i"]).arg(&source);
    command.args(codec);

    for tag in tags {
        command.args(["-metadata", tag]);
    }

    let encoded = command
        .arg(&target)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    if !encoded.is_ok_and(|status| status.success()) || !target.exists() {
        passed_over!("ffmpeg would not encode {name}");
        return None;
    }
    Some(target)
}

fn shaped(tree: &Tree, shape: Shape, name: &str, codec: &[&str]) -> Option<(PathBuf, Vec<i32>)> {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build a {name} fixture");
        return None;
    }

    let samples = tone(shape);
    let source = tree.at("source.wav");

    wav(&source, shape, &samples);

    let target = tree.at(name);

    if !encode(&source, &target, codec) {
        passed_over!("ffmpeg would not encode {name}");
        return None;
    }
    Some((target, samples))
}

#[test]
fn flac_decodes_to_exactly_the_samples_that_went_in() {
    let tree = Tree::new();
    let Some((path, samples)) = fixture(&tree, "tone.flac", &["-c:a", "flac"]) else {
        return;
    };

    let decoded = decode(&path);

    assert_eq!(decoded.spec.rate, SampleRate::HZ_44100);
    assert_eq!(decoded.spec.channels, ChannelLayout::Stereo);
    assert_eq!(decoded.spec.format, SampleFormat::S16);
    assert_eq!(
        decoded.samples,
        widened(&samples, 16),
        "flac is lossless and did not round-trip"
    );
}

#[test]
fn alac_decodes_to_exactly_the_samples_that_went_in() {
    let tree = Tree::new();
    let Some((path, samples)) = fixture(&tree, "tone.m4a", &["-c:a", "alac"]) else {
        return;
    };

    let decoded = decode(&path);

    assert_eq!(decoded.spec.rate, SampleRate::HZ_44100);
    assert_eq!(decoded.spec.channels, ChannelLayout::Stereo);
    assert_eq!(
        decoded.spec.format,
        SampleFormat::S16,
        "alac reported a depth its magic cookie does not declare"
    );
    assert_eq!(
        decoded.samples,
        widened(&samples, 16),
        "alac is lossless and did not round-trip"
    );
}

#[test]
fn a_wave_too_long_for_riff_decodes_to_exactly_the_samples_that_went_in() {
    let tree = Tree::new();
    let shapes = [
        (CD, ChannelLayout::Stereo),
        (STUDIO, ChannelLayout::Stereo),
        (SURROUND, ChannelLayout::Surround51),
        (SPOKEN, ChannelLayout::Mono),
    ];

    for wide in [Wide::Rf64, Wide::Bw64, Wide::Wave64] {
        for (shape, layout) in shapes {
            let samples = tone(shape);
            let path = tree.at(&format!("{wide:?}-{}.wav", shape.channels));

            wide_wave(&path, wide, shape, &samples);

            let info =
                probe(&Sources::local(), &MediaLocation::local(&path)).expect("a wide wave probes");
            let named = match wide {
                Wide::Rf64 | Wide::Bw64 => Container::Rf64,
                Wide::Wave64 => Container::Wave64,
            };

            assert_eq!(Container::from_id(info.container), named, "{wide:?}");
            assert_eq!(Codec::from_id(info.codec), Codec::Pcm, "{wide:?}");
            assert_eq!(
                info.duration,
                Some(Frames(shape.frames() as u64)),
                "{wide:?}"
            );

            let decoded = decode(&path);

            assert_eq!(decoded.spec.channels, layout, "{wide:?}");
            assert_eq!(decoded.spec.rate.hz(), shape.rate, "{wide:?}");
            assert_eq!(
                decoded.samples,
                widened(&samples, shape.bits),
                "{wide:?} at {} channels did not decode to what went in",
                shape.channels
            );
        }
    }
}

#[test]
fn a_wide_wave_cut_short_reports_the_frames_it_holds_and_decodes_them_to_the_end() {
    let tree = Tree::new();
    let samples = tone(STUDIO);
    let lost_frames = 10_000_u64;
    let lost_bytes = lost_frames * u64::from(STUDIO.block_align());

    for wide in [Wide::Rf64, Wide::Bw64, Wide::Wave64] {
        let path = tree.at(&format!("{wide:?}-cut.wav"));

        wide_wave(&path, wide, STUDIO, &samples);

        let whole = fs::metadata(&path).expect("a file just written").len();

        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("a writable temporary file")
            .set_len(whole - lost_bytes)
            .expect("a file that can be cut");

        let info = probe(&Sources::local(), &MediaLocation::local(&path))
            .expect("a cut wide wave still probes");
        let held = info.duration.expect("a duration").0;
        let full = STUDIO.frames() as u64;

        assert!(
            (full - lost_frames - 2..=full - lost_frames).contains(&held),
            "{wide:?} reported {held} of {full} frames"
        );
        assert_eq!(
            decode(&path).samples.len() as u64,
            held * u64::from(STUDIO.channels),
            "{wide:?} decoded other than what it reported"
        );
    }
}

#[test]
fn a_seek_into_a_wide_wave_lands_on_the_frame_asked_for() {
    let tree = Tree::new();
    let samples = tone(STUDIO);
    let lanes = usize::from(STUDIO.channels);

    for wide in [Wide::Rf64, Wide::Wave64] {
        let path = tree.at(&format!("{wide:?}.w64"));

        wide_wave(&path, wide, STUDIO, &samples);

        let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
            .expect("a wide wave opens");

        let wanted = Frames(70_001);
        let landed = decoder.seek(wanted).expect("a seek inside the file");
        let heard = drain(&mut decoder, info.spec);

        assert_eq!(landed, wanted, "{wide:?}");
        assert_eq!(
            heard.first(),
            widened(&samples, STUDIO.bits).get(70_001 * lanes),
            "{wide:?} did not land on the frame asked for"
        );
        assert_eq!(heard.len(), samples.len() - 70_001 * lanes, "{wide:?}");
    }
}

#[test]
fn a_wave_ffmpeg_writes_as_rf64_or_wave64_decodes_to_what_went_in_and_keeps_its_tags() {
    let tree = Tree::new();
    let cases: [(&str, &[&str], Container); 2] = [
        (
            "tone.wav",
            &[
                "-c:a",
                "pcm_s24le",
                "-rf64",
                "always",
                "-metadata",
                "title=Slow Water",
            ],
            Container::Rf64,
        ),
        (
            "tone.w64",
            &["-c:a", "pcm_s24le", "-metadata", "title=Slow Water"],
            Container::Wave64,
        ),
    ];

    for (name, codec, container) in cases {
        let Some((path, samples)) = shaped(&tree, STUDIO, name, codec) else {
            return;
        };

        let info = probe(&Sources::local(), &MediaLocation::local(&path))
            .expect("a wave ffmpeg wrote probes");

        assert_eq!(Container::from_id(info.container), container, "{name}");
        assert_eq!(
            info.duration,
            Some(Frames(STUDIO.frames() as u64)),
            "{name}"
        );

        if container == Container::Rf64 {
            assert_eq!(info.tags.title.as_deref(), Some("Slow Water"), "{name}");
        }

        assert_eq!(
            decode(&path).samples,
            widened(&samples, STUDIO.bits),
            "{name} did not decode to what went in"
        );
    }
}

#[test]
fn a_sixty_four_bit_float_wave_rf64_or_caf_decodes_as_thirty_two_bit_float_losing_nothing() {
    let tree = Tree::new();
    let cases: [(&str, &[&str]); 3] = [
        ("double.wav", &["-c:a", "pcm_f64le"]),
        ("double-rf64.wav", &["-c:a", "pcm_f64le", "-rf64", "always"]),
        ("double.caf", &["-c:a", "pcm_f64be"]),
    ];

    for (name, codec) in cases {
        let Some((path, samples)) = shaped(&tree, STUDIO, name, codec) else {
            return;
        };

        let decoded = decode(&path);

        assert_eq!(decoded.spec.format, SampleFormat::F32, "{name}");
        assert_eq!(decoded.samples.len(), samples.len(), "{name}");
        assert!(
            drift(&decoded.samples, &widened(&samples, STUDIO.bits)) < f64::from(f32::EPSILON),
            "{name} did not decode to what went in"
        );
    }
}

const CHAPTERS: &str = ";FFMETADATA1\ntitle=Low Tide\nartist=Example Band\n\
[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1000\ntitle=Small Hours\n\
[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=1500\ntitle=A Quilt of Winds\n\
[CHAPTER]\nTIMEBASE=1/1000\nSTART=1500\nEND=2000\ntitle=Paper Boats\n";

fn chaptered(tree: &Tree, name: &str, codec: &[&str]) -> Option<(PathBuf, Vec<i32>)> {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build a chaptered {name}");
        return None;
    }

    let samples = tone(CD);
    let source = tree.at("source.wav");

    wav(&source, CD, &samples);

    let chapters = tree.at("chapters.txt");

    fs::write(&chapters, CHAPTERS).expect("a writable temporary file");

    let target = tree.at(name);
    let made = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(&source)
        .arg("-i")
        .arg(&chapters)
        .args(["-map", "0:a", "-map_metadata", "1", "-map_chapters", "1"])
        .args(codec)
        .arg(&target)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());

    if !made {
        passed_over!("ffmpeg would not write a chaptered {name}");
        return None;
    }
    Some((target, samples))
}

#[test]
fn a_file_carrying_chapters_is_cut_where_they_start_and_named_by_them() {
    let cases: [(&str, &[&str]); 3] = [
        ("book.m4b", &["-c:a", "aac"]),
        ("book.mp3", &["-c:a", "libmp3lame"]),
        ("book.mka", &["-c:a", "flac"]),
    ];

    for (name, codec) in cases {
        let tree = Tree::new();
        let Some((path, samples)) = chaptered(&tree, name, codec) else {
            return;
        };
        let location = MediaLocation::local(&path);

        let info = probe(&Sources::local(), &location).expect("a chaptered file probes");
        let cut = info.cue.expect("the chapters cut the file");

        let rows: Vec<_> = cut
            .audio_tracks()
            .map(|(_, track)| (track.start.at(info.spec.rate), track.titled().title))
            .collect();

        assert_eq!(
            rows,
            vec![
                (Frames::ZERO, Some("Small Hours".to_owned())),
                (Frames(44_100), Some("A Quilt of Winds".to_owned())),
                (Frames(66_150), Some("Paper Boats".to_owned())),
            ],
            "{name}"
        );

        let second = cut
            .span_of(1, info.spec.rate, info.duration)
            .expect("a span");
        let heard = resonate_codec::probe_span(&Sources::local(), &location, second)
            .expect("a chapter probes as its own row");

        assert_eq!(
            heard.tags.title.as_deref(),
            Some("A Quilt of Winds"),
            "{name}"
        );
        assert_eq!(heard.tags.album.as_deref(), Some("Low Tide"), "{name}");
        assert_eq!(heard.duration, Some(Frames(22_050)), "{name}");

        if name.ends_with(".mka") {
            assert_eq!(
                decode(&path).samples,
                widened(&samples, CD.bits),
                "a Matroska file carrying chapters did not decode whole"
            );
        }
    }
}

#[test]
fn chapter_comments_cut_a_flac_or_an_ogg_where_they_start() {
    let comments = [
        "CHAPTER001=00:00:00.000",
        "CHAPTER001NAME=Small Hours",
        "CHAPTER002=00:00:01.250",
        "CHAPTER002NAME=A Quilt of Winds",
    ];

    for (name, codec) in [("book.flac", "flac"), ("book.ogg", "libvorbis")] {
        let tree = Tree::new();
        let mut arguments = vec!["-c:a", codec];

        for comment in comments {
            arguments.extend(["-metadata", comment]);
        }

        let Some((path, _)) = shaped(&tree, CD, name, &arguments) else {
            return;
        };

        let info = probe(&Sources::local(), &MediaLocation::local(&path))
            .expect("a file carrying chapter comments probes");
        let cut = info.cue.expect("the chapter comments cut the file");

        assert_eq!(
            cut.audio_tracks()
                .map(|(_, track)| (track.start.at(info.spec.rate), track.titled().title))
                .collect::<Vec<_>>(),
            vec![
                (Frames::ZERO, Some("Small Hours".to_owned())),
                (Frames(55_125), Some("A Quilt of Winds".to_owned())),
            ],
            "{name}"
        );
    }
}

#[test]
fn a_lossless_encoder_round_trips_the_shapes_past_the_cd_one() {
    let cases: [(&str, Shape, ChannelLayout, &[&str]); 5] = [
        (
            "studio.flac",
            STUDIO,
            ChannelLayout::Stereo,
            &["-c:a", "flac"],
        ),
        (
            "studio.m4a",
            STUDIO,
            ChannelLayout::Stereo,
            &["-c:a", "alac"],
        ),
        (
            "surround.flac",
            SURROUND,
            ChannelLayout::Surround51,
            &["-c:a", "flac"],
        ),
        (
            "studio.aiff",
            STUDIO,
            ChannelLayout::Stereo,
            &["-c:a", "pcm_s24be"],
        ),
        (
            "studio.caf",
            STUDIO,
            ChannelLayout::Stereo,
            &["-c:a", "pcm_s24le"],
        ),
    ];

    for (name, shape, layout, codec) in cases {
        let tree = Tree::new();
        let Some((path, samples)) = shaped(&tree, shape, name, codec) else {
            return;
        };

        let decoded = decode(&path);

        assert_eq!(
            decoded.spec.rate.hz(),
            shape.rate,
            "{name} changed its rate"
        );
        assert_eq!(decoded.spec.channels, layout, "{name} changed its layout");
        assert_eq!(
            decoded.spec.format,
            SampleFormat::S24,
            "{name} did not stay twenty-four bits deep"
        );
        assert_eq!(
            decoded.samples,
            widened(&samples, shape.bits),
            "{name} is lossless and did not round-trip"
        );
    }
}

#[test]
fn a_lossy_stream_decodes_to_the_same_signal_it_encoded() {
    let tree = Tree::new();
    let Some((path, samples)) = fixture(&tree, "tone.mp3", &["-c:a", "libmp3lame", "-b:a", "192k"])
    else {
        return;
    };

    let decoded = decode(&path);
    let skip = RATE as usize * usize::from(CHANNELS) / 10;

    let kept = decoded
        .samples
        .get(skip..skip + samples.len() / 2)
        .expect("a decoded span past the encoder delay");

    assert_eq!(decoded.spec.rate, SampleRate::HZ_44100);
    assert_eq!(decoded.spec.channels, ChannelLayout::Stereo);

    let expected = rms(&widened(&samples, 16));
    let actual = rms(kept);

    assert!(
        (actual - expected).abs() < expected * 0.1,
        "decoded loudness {actual:.4} is nothing like the source's {expected:.4}"
    );
}

const MPEG_ONE_LAYER_THREE_KBPS: [u32; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];
const MPEG_ONE_RATES: [u32; 3] = [44_100, 48_000, 32_000];
const SIDE_INFO_AFTER: usize = 4;
const BIG_VALUES_PAST_THE_GREATEST: u8 = 0xff;

fn mpeg_frame_length(header: &[u8]) -> Option<usize> {
    let kbps = *MPEG_ONE_LAYER_THREE_KBPS.get(usize::from(header.get(2)? >> 4))?;
    let rate = *MPEG_ONE_RATES.get(usize::from((header.get(2)? >> 2) & 0b11))?;
    let padding = usize::from((header.get(2)? >> 1) & 1);
    (kbps > 0).then(|| (144_000 * kbps / rate) as usize + padding)
}

fn frame_at(stream: &[u8], nth: usize) -> Option<usize> {
    let mut at = 0;

    for _ in 0..nth {
        at += mpeg_frame_length(stream.get(at..at + 4)?)?;
    }
    (stream.get(at) == Some(&0xff)).then_some(at)
}

fn frames_decoded(path: &Path) -> usize {
    let (mut decoder, info) =
        Decoder::open(&Sources::local(), &MediaLocation::local(path)).expect("the file opens");
    let mut block = AudioBuffer::empty(info.spec);
    let mut frames = 0;

    while decoder.next_block(&mut block).expect("a decode") == DecodeStatus::Decoded {
        frames += block.frames();
    }
    frames
}

fn spoil(bytes: &mut [u8], header: usize) {
    let protected = bytes[header + 1] & 1 == 0;
    let side = header + SIDE_INFO_AFTER + if protected { 2 } else { 0 };

    bytes[side + 4] = BIG_VALUES_PAST_THE_GREATEST;
    bytes[side + 5] |= 0x80;
}

const UNPADDED_MP3: [&str; 8] = [
    "-c:a",
    "libmp3lame",
    "-b:a",
    "128k",
    "-write_xing",
    "0",
    "-id3v2_version",
    "0",
];

fn decoded_with_holes(
    path: &Path,
    refusing: bool,
) -> (usize, Holes, Option<resonate_codec::Error>) {
    let (mut decoder, info) =
        Decoder::open(&Sources::local(), &MediaLocation::local(path)).expect("the file opens");

    if refusing {
        decoder.refuse_holes();
    }

    let mut block = AudioBuffer::empty(info.spec);
    let mut frames = 0;
    loop {
        match decoder.next_block(&mut block) {
            Ok(DecodeStatus::Decoded) => frames += block.frames(),
            Ok(DecodeStatus::Reformatted(_)) => {}
            Ok(DecodeStatus::EndOfStream) => return (frames, decoder.holes(), None),
            Err(error) => return (frames, decoder.holes(), Some(error)),
        }
    }
}

#[test]
fn an_undecodable_packet_is_played_as_the_silence_it_would_have_lasted_and_counted() {
    const SPOILED: usize = 20;

    let tree = Tree::new();
    let Some((pristine, _)) = fixture(&tree, "tone.mp3", &UNPADDED_MP3) else {
        return;
    };
    let mut bytes = fs::read(&pristine).expect("the encoded file");

    let Some(header) = frame_at(&bytes, SPOILED) else {
        passed_over!("ffmpeg wrote frames this walk does not read");
        return;
    };

    spoil(&mut bytes, header);

    let spoiled = tree.at("spoiled.mp3");

    fs::write(&spoiled, &bytes).expect("a writable temporary file");

    let (frames, holes, failed) = decoded_with_holes(&spoiled, false);
    let (_, _, refused) = decoded_with_holes(&spoiled, true);

    assert_eq!(
        frames,
        frames_decoded(&pristine),
        "a packet that would not decode left the stream short by its length"
    );
    assert!(
        failed.is_none(),
        "one hole failed the whole decode: {failed:?}"
    );
    assert_eq!(holes.packets, 1);
    assert!(holes.frames > Frames::ZERO);
    assert!(
        matches!(
            refused,
            Some(resonate_codec::Error::PacketUndecodable { holes: 1, .. })
        ),
        "a decoder refusing holes played one: {refused:?}"
    );
}

#[test]
fn a_variable_rate_mp3_naming_no_length_is_as_long_as_it_decodes_and_seeks_to_its_end() {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build a VBR fixture");
        return;
    }

    let tree = Tree::new();
    let silence = vec![0; CD.frames() * usize::from(CD.channels) * 3];
    let quiet_then_loud = [silence.clone(), tone(CD)].concat();
    let loud_then_quiet = [tone(CD), silence].concat();

    for (named, samples) in [
        ("quiet then loud", quiet_then_loud),
        ("loud then quiet", loud_then_quiet),
    ] {
        let source = tree.at(&format!("{named}.wav"));

        wav(&source, CD, &samples);

        let target = tree.at(&format!("{named}.mp3"));
        let vbr = [
            "-c:a",
            "libmp3lame",
            "-q:a",
            "0",
            "-write_xing",
            "0",
            "-id3v2_version",
            "0",
        ];

        if !encode(&source, &target, &vbr) {
            passed_over!("ffmpeg would not encode a VBR MP3");
            return;
        }

        let decoded = frames_decoded(&target);
        let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&target))
            .expect("the file opens");

        assert_eq!(
            info.duration,
            Some(Frames(decoded as u64)),
            "{named}: the length was guessed from the opening frames' bitrate"
        );

        let near_the_end = Frames(decoded as u64 - 4_410);

        assert_eq!(
            decoder.seek(near_the_end).expect("a seek near the end"),
            near_the_end,
            "{named}: a seek near the end did not land there"
        );
    }
}

#[test]
fn a_backward_seek_into_mpeg_audio_hears_what_a_seek_from_a_fresh_open_hears() {
    let tree = Tree::new();

    for (name, codec, exact) in [
        ("long.mp3", ["-c:a", "libmp3lame", "-q:a", "0"], true),
        ("long.aac", ["-c:a", "aac", "-b:a", "192k"], false),
    ] {
        let Some((path, _)) = fixture(&tree, name, &codec) else {
            return;
        };
        let location = MediaLocation::local(&path);
        let at = Frames(u64::from(RATE) / 2 + 77);

        let (mut fresh, info) = Decoder::open(&Sources::local(), &location).expect("it opens");

        assert_eq!(fresh.seek(at).expect("a seek from the start"), at);

        let from_a_fresh_open = drain(&mut fresh, info.spec);

        let (mut played, _) = Decoder::open(&Sources::local(), &location).expect("it opens");

        drain(&mut played, info.spec);

        assert_eq!(played.seek(at).expect("a seek back after playing"), at);

        let after_playing = drain(&mut played, info.spec);

        assert_eq!(after_playing.len(), from_a_fresh_open.len());

        if exact {
            assert!(
                after_playing == from_a_fresh_open,
                "{name}: a seek back after playing heard otherwise than one from a fresh open"
            );
        }

        let apart = drift(&after_playing, &from_a_fresh_open);

        assert!(
            apart < 1e-4,
            "{name}: a seek back after playing landed {apart:e} RMS of full scale away"
        );
    }
}

const MP3_DECODER_DELAY: u32 = 529;

fn id3v2_3_comment(description: &str, text: &str) -> Vec<u8> {
    let mut body = vec![0];

    body.extend_from_slice(b"eng");
    body.extend_from_slice(description.as_bytes());
    body.push(0);
    body.extend_from_slice(text.as_bytes());

    let mut frame = b"COMM".to_vec();

    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&body);

    let size = frame.len() as u32;
    let synchsafe = [
        ((size >> 21) & 0x7f) as u8,
        ((size >> 14) & 0x7f) as u8,
        ((size >> 7) & 0x7f) as u8,
        (size & 0x7f) as u8,
    ];
    let mut tag = b"ID3".to_vec();

    tag.extend_from_slice(&[3, 0, 0]);
    tag.extend_from_slice(&synchsafe);
    tag.extend_from_slice(&frame);
    tag
}

#[test]
fn an_mp3_whose_gapless_note_itunes_wrote_plays_without_its_delay_and_padding() {
    let tree = Tree::new();
    let Some((lame, _)) = fixture(&tree, "lame.mp3", &["-c:a", "libmp3lame", "-b:a", "128k"])
    else {
        return;
    };
    let Some((plain, _)) = fixture(&tree, "plain.mp3", &UNPADDED_MP3) else {
        return;
    };
    let told = probe(&Sources::local(), &MediaLocation::local(&lame)).expect("a LAME-tagged MP3");
    let heard = decode(&lame).samples;
    let music = heard.len() / usize::from(CHANNELS);

    if told.encoder_delay <= MP3_DECODER_DELAY {
        passed_over!("ffmpeg wrote no LAME tag to take the delay from");
        return;
    }

    let note = format!(
        " 00000000 {:08X} {:08X} {:016X}",
        told.encoder_delay - MP3_DECODER_DELAY,
        told.encoder_padding + MP3_DECODER_DELAY,
        music
    );
    let mut bytes = id3v2_3_comment("iTunSMPB", &note);

    bytes.extend_from_slice(&fs::read(&plain).expect("the encoded file"));

    let noted = tree.at("itunes.mp3");

    fs::write(&noted, &bytes).expect("a writable temporary file");

    let untold = decode(&plain).samples;
    let played = decode(&noted).samples;

    assert!(
        untold.len() > heard.len(),
        "the plain file has no delay to drop"
    );
    assert_eq!(
        played.len(),
        heard.len(),
        "the iTunes note did not cut the stream to its music"
    );
    assert_eq!(
        played, heard,
        "the iTunes note cut the stream somewhere else"
    );
}

#[test]
fn a_stream_none_of_whose_packets_decode_is_refused_rather_than_played_silent() {
    let tree = Tree::new();
    let Some((pristine, _)) = fixture(&tree, "tone.mp3", &UNPADDED_MP3) else {
        return;
    };
    let mut bytes = fs::read(&pristine).expect("the encoded file");
    let mut nth = 0;

    while let Some(header) = frame_at(&bytes, nth) {
        spoil(&mut bytes, header);
        nth += 1;
    }

    let spoiled = tree.at("silent.mp3");

    fs::write(&spoiled, &bytes).expect("a writable temporary file");

    let (_, holes, failed) = decoded_with_holes(&spoiled, false);

    assert!(nth > 64, "the fixture holds only {nth} frames");
    assert!(
        matches!(
            failed,
            Some(resonate_codec::Error::PacketUndecodable { .. })
        ),
        "a stream that never decoded was played: {failed:?}, {holes:?}"
    );
}

#[test]
fn a_lossy_stream_holds_its_signal_past_the_cd_shape() {
    let cases: [(&str, Shape, ChannelLayout, &[&str]); 4] = [
        (
            "broadcast.m4a",
            BROADCAST,
            ChannelLayout::Stereo,
            &["-c:a", "aac", "-b:a", "256k"],
        ),
        (
            "broadcast.ogg",
            BROADCAST,
            ChannelLayout::Stereo,
            &["-c:a", "libvorbis", "-b:a", "256k"],
        ),
        (
            "broadcast.mka",
            BROADCAST,
            ChannelLayout::Stereo,
            &["-c:a", "libvorbis", "-b:a", "256k"],
        ),
        (
            "spoken.mp3",
            SPOKEN,
            ChannelLayout::Mono,
            &["-c:a", "libmp3lame", "-b:a", "128k"],
        ),
    ];

    for (name, shape, layout, codec) in cases {
        let tree = Tree::new();
        let Some((path, samples)) = shaped(&tree, shape, name, codec) else {
            return;
        };

        let decoded = decode(&path);
        let skip = shape.rate as usize * usize::from(shape.channels) / 10;

        let kept = decoded
            .samples
            .get(skip..skip + samples.len() / 2)
            .expect("a decoded span past the encoder delay");

        assert_eq!(
            decoded.spec.rate.hz(),
            shape.rate,
            "{name} changed its rate"
        );
        assert_eq!(decoded.spec.channels, layout, "{name} changed its layout");

        let expected = rms(&widened(&samples, shape.bits));
        let actual = rms(kept);

        assert!(
            (actual - expected).abs() < expected * 0.1,
            "{name} decoded to a loudness of {actual:.4}, nothing like the source's {expected:.4}"
        );
    }
}

#[test]
fn a_bare_adts_stream_decodes_as_the_media_type_the_desktop_advertises_promises() {
    let tree = Tree::new();
    let Some((path, samples)) = fixture(&tree, "rip.aac", &["-c:a", "aac", "-b:a", "256k"]) else {
        return;
    };

    let probed =
        probe(&Sources::local(), &MediaLocation::local(&path)).expect("an adts stream probes");

    assert_eq!(Container::from_id(probed.container), Container::Adts);
    assert_eq!(Codec::from_id(probed.codec), Codec::Aac);

    let decoded = decode(&path);
    let skip = CD.rate as usize * usize::from(CD.channels) / 10;

    let kept = decoded
        .samples
        .get(skip..skip + samples.len() / 2)
        .expect("a decoded span past the encoder delay");

    assert_eq!(decoded.spec.rate.hz(), CD.rate);
    assert_eq!(decoded.spec.channels, ChannelLayout::Stereo);

    let expected = rms(&widened(&samples, CD.bits));
    let actual = rms(kept);

    assert!(
        (actual - expected).abs() < expected * 0.1,
        "an adts stream decoded to a loudness of {actual:.4}, nothing like the source's {expected:.4}"
    );
}

struct Unmeasured(Cursor<Vec<u8>>);

impl Read for Unmeasured {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for Unmeasured {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

impl resonate_codec::MediaStream for Unmeasured {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

struct ServedUnmeasured {
    source: resonate_core::SourceId,
    bytes: Vec<u8>,
}

impl resonate_codec::MediaProvider for ServedUnmeasured {
    fn source(&self) -> &resonate_core::SourceId {
        &self.source
    }

    fn open(&self, _: &MediaLocation) -> resonate_codec::Result<resonate_codec::Media> {
        Ok(resonate_codec::Media {
            stream: Box::new(Unmeasured(Cursor::new(self.bytes.clone()))),
            hint: None,
        })
    }
}

#[test]
fn a_stream_that_seeks_but_declares_no_length_seeks_all_the_same() {
    let tree = Tree::new();
    let Some((path, _)) = fixture(&tree, "rip.aac", &["-c:a", "aac", "-b:a", "128k"]) else {
        return;
    };
    let served = resonate_core::SourceId::new("served").expect("a nameable source");

    let sources = Sources::local().and(std::sync::Arc::new(ServedUnmeasured {
        source: served.clone(),
        bytes: fs::read(&path).expect("the stream reads"),
    }));
    let (mut decoder, info) = Decoder::open(&sources, &MediaLocation::new(served, "rip.aac"))
        .expect("an adts stream opens");

    assert!(info.is_seekable);
    assert_eq!(
        info.duration, None,
        "the stream declared a length after all"
    );

    let wanted = Frames(u64::from(CD.rate) / 2);
    let landed = decoder
        .seek(wanted)
        .expect("a seek inside the stream lands");

    assert_eq!(landed, wanted);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tagging {
    Everything,
    TitleAlone,
    Nothing,
}

struct Encoded {
    name: &'static str,
    arguments: &'static [&'static str],
    container: Container,
    codec: Codec,
    tagging: Tagging,
}

#[test]
fn every_encoder_the_workspace_claims_is_recognised_by_the_probe() {
    let tree = Tree::new();
    let cases = [
        Encoded {
            name: "tone.flac",
            arguments: &["-c:a", "flac"],
            container: Container::Flac,
            codec: Codec::Flac,
            tagging: Tagging::Everything,
        },
        Encoded {
            name: "tone.m4a",
            arguments: &["-c:a", "alac"],
            container: Container::IsoMp4,
            codec: Codec::Alac,
            tagging: Tagging::Everything,
        },
        Encoded {
            name: "tone.aac.m4a",
            arguments: &["-c:a", "aac", "-b:a", "192k"],
            container: Container::IsoMp4,
            codec: Codec::Aac,
            tagging: Tagging::Everything,
        },
        Encoded {
            name: "tone.mp3",
            arguments: &["-c:a", "libmp3lame", "-b:a", "192k"],
            container: Container::Mpeg,
            codec: Codec::Mp3,
            tagging: Tagging::Everything,
        },
        Encoded {
            name: "tone.ogg",
            arguments: &["-c:a", "libvorbis", "-b:a", "192k"],
            container: Container::Ogg,
            codec: Codec::Vorbis,
            tagging: Tagging::Everything,
        },
        Encoded {
            name: "tone.mka",
            arguments: &["-c:a", "libvorbis", "-b:a", "192k"],
            container: Container::Matroska,
            codec: Codec::Vorbis,
            tagging: Tagging::Everything,
        },
        Encoded {
            name: "tone.aiff",
            arguments: &["-c:a", "pcm_s16be"],
            container: Container::Aiff,
            codec: Codec::Pcm,
            tagging: Tagging::TitleAlone,
        },
        Encoded {
            name: "tone.caf",
            arguments: &["-c:a", "pcm_s16le"],
            container: Container::Caf,
            codec: Codec::Pcm,
            tagging: Tagging::Nothing,
        },
    ];

    for case in cases {
        let Some((path, _)) = fixture(&tree, case.name, case.arguments) else {
            return;
        };
        let name = case.name;

        let report = probe_stream(&Sources::local(), &MediaLocation::local(&path))
            .expect("a real file probes");

        assert_eq!(
            Container::from_id(report.info.container),
            case.container,
            "{name} was not recognised"
        );
        assert_eq!(
            Codec::from_id(report.info.codec),
            case.codec,
            "{name} decoded under the wrong codec"
        );
        assert_eq!(report.info.spec.rate, SampleRate::HZ_44100);
        assert_eq!(report.info.spec.channels, ChannelLayout::Stereo);

        if case.tagging == Tagging::Nothing {
            continue;
        }

        assert!(!report.tags.is_empty(), "{name} carried no raw tags at all");

        let tags = &report.info.tags;

        assert_eq!(
            tags.title.as_deref(),
            Some("Slow Water"),
            "{name} lost its title"
        );

        if case.tagging == Tagging::TitleAlone {
            continue;
        }

        assert_eq!(
            tags.artist.as_deref(),
            Some("Example Band"),
            "{name} lost its artist"
        );
        assert_eq!(
            tags.album.as_deref(),
            Some("Low Tide"),
            "{name} lost its album"
        );
        assert_eq!(
            tags.album_artist.as_deref(),
            Some("Example Band"),
            "{name} lost its album artist"
        );
        assert_eq!(tags.track_number, Some(2), "{name} lost its track number");
        assert_eq!(
            tags.date.as_deref(),
            Some("1971"),
            "{name} lost its release date"
        );

        let profile = report.profile.expect("a bitrate profile");

        assert!(
            profile.overall.kilobits() > 0.0,
            "{name} reported no bitrate"
        );
    }
}

#[test]
fn an_iso_container_reports_the_order_its_boxes_were_written_in() {
    let tree = Tree::new();
    let Some((trailing, _)) = fixture(&tree, "trailing.m4a", &["-c:a", "alac"]) else {
        return;
    };
    let Some((faststart, _)) = fixture(
        &tree,
        "faststart.m4a",
        &["-c:a", "alac", "-movflags", "+faststart"],
    ) else {
        return;
    };

    let trailing = probe_stream(&Sources::local(), &MediaLocation::local(&trailing))
        .expect("a real file probes");
    let faststart = probe_stream(&Sources::local(), &MediaLocation::local(&faststart))
        .expect("a real file probes");

    let trailing = trailing.layout.expect("an iso container has a box layout");
    let faststart = faststart.layout.expect("an iso container has a box layout");

    assert_eq!(trailing.faststart, Some(Faststart::Trailing));
    assert_eq!(faststart.faststart, Some(Faststart::Ready));
    assert!(
        trailing.boxes.len() > 1,
        "the box walk found nothing to order"
    );
}

struct CountingFiles {
    files: LocalFiles,
    opens: AtomicUsize,
}

impl MediaProvider for CountingFiles {
    fn source(&self) -> &SourceId {
        self.files.source()
    }

    fn open(&self, location: &MediaLocation) -> resonate_codec::Result<Media> {
        self.opens.fetch_add(1, Ordering::Relaxed);
        self.files.open(location)
    }
}

fn counting_sources() -> (Sources, Arc<CountingFiles>) {
    let counting = Arc::new(CountingFiles {
        files: LocalFiles::default(),
        opens: AtomicUsize::new(0),
    });
    (Sources::local().and(counting.clone()), counting)
}

#[test]
fn an_iso_container_is_opened_once_and_its_box_layout_comes_with_it() {
    let tree = Tree::new();
    let Some((path, _)) = fixture(&tree, "once.m4a", &["-c:a", "alac"]) else {
        return;
    };
    let location = MediaLocation::local(&path);

    let (sources, counting) = counting_sources();
    let (decoder, _) = Decoder::open(&sources, &location).expect("a real file opens");

    assert_eq!(counting.opens.load(Ordering::Relaxed), 1);
    assert!(
        decoder
            .layout()
            .is_some_and(|layout| layout.boxes.len() > 1)
    );

    let (sources, counting) = counting_sources();
    let report = probe_stream(&sources, &location).expect("a real file probes");

    assert_eq!(counting.opens.load(Ordering::Relaxed), 1);
    assert!(report.layout.is_some());
}

#[test]
fn a_matroska_segment_declares_the_length_its_track_does_not() {
    let tree = Tree::new();
    let Some((path, _)) = fixture(&tree, "tone.mka", &["-c:a", "libvorbis"]) else {
        return;
    };

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
        .expect("a well-formed file opens");
    let duration = info.duration.expect("the segment declares a duration");

    assert!(
        duration.get().abs_diff(u64::from(RATE) * SECONDS as u64) < u64::from(RATE) / 10,
        "the segment reported {duration}, nothing like the two seconds that went in"
    );

    let target = Frames(u64::from(RATE) / 2);
    let landed = decoder.seek(target).expect("a track with a length seeks");

    assert!(
        landed.get().abs_diff(target.get()) < u64::from(RATE) / 1_000,
        "a seek to {target} landed on {landed}, past the tick the container counts in"
    );
}

#[test]
fn a_flac_in_matroska_is_as_long_as_its_frames_whatever_the_segment_declares() {
    const SEGMENT_DURATION_AS_A_DOUBLE: [u8; 3] = [0x44, 0x89, 0x88];

    let tree = Tree::new();
    let Some((path, samples)) = fixture(&tree, "lossless.mka", &["-c:a", "flac"]) else {
        return;
    };
    let frames = Frames((samples.len() / usize::from(CD.channels)) as u64);

    let mut bytes = fs::read(&path).expect("the fixture reads back");

    let at = bytes
        .windows(SEGMENT_DURATION_AS_A_DOUBLE.len())
        .position(|window| window == SEGMENT_DURATION_AS_A_DOUBLE)
        .expect("ffmpeg declares the segment's duration as a double")
        + SEGMENT_DURATION_AS_A_DOUBLE.len();
    let declared = f64::from_be_bytes(bytes[at..at + 8].try_into().expect("eight bytes"));

    bytes[at..at + 8].copy_from_slice(&(declared * 3.0).to_be_bytes());

    let overlong = tree.at("overlong.mka");

    fs::write(&overlong, &bytes).expect("the patched fixture writes");

    for path in [path, overlong] {
        let info = probe(&Sources::local(), &MediaLocation::local(&path))
            .expect("a well-formed file probes");

        assert_eq!(
            info.duration,
            Some(frames),
            "{} was not counted to the frames that went in",
            path.display()
        );
    }
}

#[test]
fn a_vorbis_in_matroska_is_as_long_as_its_packets_whatever_the_segment_declares() {
    const SEGMENT_DURATION_AS_A_DOUBLE: [u8; 3] = [0x44, 0x89, 0x88];

    let tree = Tree::new();
    let Some((path, _)) = fixture(&tree, "lossy.mka", &["-c:a", "libvorbis"]) else {
        return;
    };
    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
        .expect("a well-formed file opens");

    let decoded = Frames((drain(&mut decoder, info.spec).len() / usize::from(CD.channels)) as u64);

    let mut bytes = fs::read(&path).expect("the fixture reads back");

    let at = bytes
        .windows(SEGMENT_DURATION_AS_A_DOUBLE.len())
        .position(|window| window == SEGMENT_DURATION_AS_A_DOUBLE)
        .expect("ffmpeg declares the segment's duration as a double")
        + SEGMENT_DURATION_AS_A_DOUBLE.len();
    let declared = f64::from_be_bytes(bytes[at..at + 8].try_into().expect("eight bytes"));

    bytes[at..at + 8].copy_from_slice(&(declared * 3.0).to_be_bytes());

    let overlong = tree.at("overlong.mka");

    fs::write(&overlong, &bytes).expect("the patched fixture writes");

    for path in [path, overlong] {
        let info = probe(&Sources::local(), &MediaLocation::local(&path))
            .expect("a well-formed file probes");

        assert_eq!(
            info.duration,
            Some(decoded),
            "{} was not counted to the frames its packets decode to",
            path.display()
        );
    }
}

#[test]
fn a_segment_title_names_a_track_only_where_it_is_the_only_one() {
    let tree = Tree::new();
    let Some((sole, _)) = fixture(&tree, "sole.mka", &["-c:a", "libvorbis"]) else {
        return;
    };
    let Some(paired) = two_audio_tracks(&tree, "paired.mka") else {
        return;
    };

    let sources = Sources::local();
    let one = probe(&sources, &MediaLocation::local(&sole)).expect("a well-formed file probes");
    let two = probe(&sources, &MediaLocation::local(&paired)).expect("a well-formed file probes");

    assert_eq!(
        one.tags.title.as_deref(),
        Some("Slow Water"),
        "the only audio track lost the name the segment gave it"
    );
    assert_eq!(
        two.tags.title, None,
        "a segment naming the file named one of its two audio tracks as well"
    );
}

#[test]
fn the_credits_a_matroska_carries_reach_the_set_rather_than_stopping_at_the_raw_listing() {
    let tree = Tree::new();
    let Some(path) = tagged(
        &tree,
        "credited.mka",
        &["-c:a", "libvorbis"],
        &[
            "title=Slow Water",
            "COMPOSER=Sam Keeper",
            "CONDUCTOR=Ron Goodwin",
            "LYRICIST=Another Band",
            "PRODUCER=Example Band",
            "SOUND_ENGINEER=Alan Parsons",
            "PUBLISHER=Harvest",
            "COPYRIGHT=(c) 1971 Harvest",
            "COMMENT=the 1994 remaster",
            "ISRC=GBAYE7100195",
            "BPM=68",
        ],
    ) else {
        return;
    };

    let probed =
        probe(&Sources::local(), &MediaLocation::local(&path)).expect("a well-formed file probes");
    let tags = &probed.tags;

    assert_eq!(tags.credits.composer.as_deref(), Some("Sam Keeper"));
    assert_eq!(tags.credits.conductor.as_deref(), Some("Ron Goodwin"));
    assert_eq!(tags.credits.lyricist.as_deref(), Some("Another Band"));
    assert_eq!(tags.credits.producer.as_deref(), Some("Example Band"));
    assert_eq!(tags.credits.engineer.as_deref(), Some("Alan Parsons"));
    assert_eq!(tags.label.as_deref(), Some("Harvest"));
    assert_eq!(tags.copyright.as_deref(), Some("(c) 1971 Harvest"));
    assert_eq!(tags.comment.as_deref(), Some("the 1994 remaster"));
    assert_eq!(tags.isrc.as_deref(), Some("GBAYE7100195"));
    assert_eq!(tags.beats_per_minute, Some(68));
}

fn synchsafe(length: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| ((length >> shift) & 0x7f) as u8)
}

fn id3v1_tag(title: &str) -> Vec<u8> {
    let mut tag = b"TAG".to_vec();
    let mut field = title.as_bytes().to_vec();

    field.resize(30, 0);
    tag.extend_from_slice(&field);
    tag.resize(127, 0);
    tag.push(255);
    tag
}

fn ape_tag(title: &str) -> Vec<u8> {
    let mut items = (title.len() as u32).to_le_bytes().to_vec();

    items.extend_from_slice(&0_u32.to_le_bytes());
    items.extend_from_slice(b"Title\0");
    items.extend_from_slice(title.as_bytes());

    let size = (items.len() + 32) as u32;
    let edge = |flags: u32| {
        let mut edge = b"APETAGEX".to_vec();

        edge.extend_from_slice(&2_000_u32.to_le_bytes());
        edge.extend_from_slice(&size.to_le_bytes());
        edge.extend_from_slice(&1_u32.to_le_bytes());
        edge.extend_from_slice(&flags.to_le_bytes());
        edge.extend_from_slice(&[0; 8]);
        edge
    };

    [edge(1 << 31 | 1 << 29), items, edge(1 << 31)].concat()
}

fn footed_id3v2_tag(title: &str) -> Vec<u8> {
    let text = [&[3_u8][..], title.as_bytes()].concat();
    let mut frame = b"TIT2".to_vec();

    frame.extend_from_slice(&synchsafe(text.len()));
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&text);

    let size = synchsafe(frame.len());

    [
        b"ID3\x04\x00\x10".to_vec(),
        size.to_vec(),
        frame,
        b"3DI\x04\x00\x10".to_vec(),
        size.to_vec(),
    ]
    .concat()
}

fn tagged_after(tree: &Tree, name: &str, after: &[u8]) -> Option<(PathBuf, Vec<i32>)> {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build a {name} fixture");
        return None;
    }

    let samples = tone(CD);
    let source = tree.at("untitled.wav");
    let path = tree.at(name);

    wav(&source, CD, &samples);

    if !ran(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-i",
            &source.to_string_lossy(),
            "-map_metadata",
            "-1",
            "-c:a",
            "flac",
            &path.to_string_lossy(),
        ],
    ) {
        passed_over!("ffmpeg would not encode {name}");
        return None;
    }

    let mut bytes = fs::read(&path).expect("the fixture reads back");

    bytes.extend_from_slice(after);
    fs::write(&path, bytes).expect("the tags are written after the frames");
    Some((path, samples))
}

#[test]
fn a_flac_with_tags_after_its_frames_decodes_every_frame_and_still_reads_them() {
    let id3v1 = id3v1_tag("Lantern");
    let ape = ape_tag("Lantern");
    let footed = footed_id3v2_tag("Lantern");

    for (name, after) in [
        ("id3v1.flac", id3v1.clone()),
        ("ape.flac", ape.clone()),
        ("both.flac", [ape.clone(), id3v1.clone()].concat()),
        ("footed.flac", [footed, ape, id3v1].concat()),
    ] {
        let tree = Tree::new();
        let Some((path, samples)) = tagged_after(&tree, name, &after) else {
            return;
        };
        let location = MediaLocation::local(&path);

        let decoded = decode(&path);
        let info = probe(&Sources::local(), &location).expect("a tagged flac probes");
        let (mut read, read_info) = Decoder::open_reader(
            Cursor::new(fs::read(&path).expect("the file reads back")),
            &location,
        )
        .expect("a tagged flac opens over a reader");

        assert_eq!(
            decoded.samples,
            widened(&samples, 16),
            "{name} did not decode every frame"
        );
        assert_eq!(info.duration, Some(Frames(CD.frames() as u64)), "{name}");
        assert_eq!(info.tags.title.as_deref(), Some("Lantern"), "{name}");
        assert_eq!(
            drain(&mut read, read_info.spec),
            widened(&samples, 16),
            "{name} did not decode every frame over a reader"
        );
    }
}

#[test]
fn a_seek_into_a_flac_with_tags_after_it_hears_its_last_frame() {
    let tree = Tree::new();
    let Some((path, samples)) = tagged_after(
        &tree,
        "tagged.flac",
        &[ape_tag("Lantern"), id3v1_tag("Lantern")].concat(),
    ) else {
        return;
    };
    let frames = CD.frames() as u64;
    let target = Frames(frames - u64::from(RATE) / 10);

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
        .expect("a tagged flac opens");
    let landed = decoder.seek(target).expect("a tagged flac seeks");

    let tail = drain(&mut decoder, info.spec);

    let from = target.get() as usize * usize::from(CHANNELS);

    assert_eq!(landed, target);
    assert_eq!(tail, widened(&samples[from..], 16));
}

#[test]
fn seeking_a_real_container_lands_where_it_was_asked_to() {
    let tree = Tree::new();
    let Some((path, _)) = fixture(&tree, "tone.flac", &["-c:a", "flac"]) else {
        return;
    };

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
        .expect("a well-formed file opens");

    assert!(info.is_seekable);

    for target in [
        Frames(0),
        Frames(u64::from(RATE)),
        Frames(u64::from(RATE) / 3),
    ] {
        let landed = decoder.seek(target).expect("a seekable stream seeks");

        assert_eq!(landed, target, "seek to {target} landed on {landed}");

        let mut block = AudioBuffer::empty(info.spec);

        assert_eq!(
            decoder.next_block(&mut block).expect("a clean decode"),
            DecodeStatus::Decoded
        );
        assert_eq!(
            decoder.position(),
            Frames(target.get() + block.frames() as u64)
        );
    }
}

#[test]
fn a_reference_flac_rip_keeps_its_samples_its_tags_and_its_cover() {
    if !ffmpeg() || !tool("flac", "--version") || !tool("metaflac", "--version") {
        passed_over!("no flac and metaflac to build a rip the way a ripper does");
        return;
    }

    let tree = Tree::new();
    let samples = tone(CD);
    let source = tree.at("rip.wav");

    wav(&source, CD, &samples);

    let target = tree.at("rip.flac");
    let picture = tree.at("cover.png");

    fs::write(&picture, ONE_PIXEL_PNG).expect("a cover to embed");

    let encoded = ran(
        "flac",
        &[
            "-s",
            "-f",
            "--best",
            "-o",
            &target.to_string_lossy(),
            &source.to_string_lossy(),
        ],
    );
    let described = ran(
        "metaflac",
        &[
            &format!("--import-picture-from={}", picture.to_string_lossy()),
            "--set-tag=TITLE=Slow Water",
            "--set-tag=ARTIST=Example Band",
            &target.to_string_lossy(),
        ],
    );

    if !encoded || !described {
        passed_over!("flac would not build the rip");
        return;
    }

    assert_eq!(
        blocks(&target),
        vec![
            FlacBlock::StreamInfo,
            FlacBlock::SeekTable,
            FlacBlock::VorbisComment,
            FlacBlock::Picture,
            FlacBlock::Padding,
        ],
        "the reference encoder stopped writing the blocks a rip carries"
    );

    let location = MediaLocation::local(&target);
    let info = probe(&Sources::local(), &location).expect("a rip probes");

    assert_eq!(info.bits_per_coded_sample, Some(16));
    assert_eq!(info.duration, Some(Frames(samples.len() as u64 / 2)));
    assert_eq!(info.tags.title.as_deref(), Some("Slow Water"));
    assert_eq!(info.tags.artist.as_deref(), Some("Example Band"));

    let cover = probe_cover_art(&Sources::local(), &location)
        .expect("a rip with a picture probes")
        .expect("the picture the ripper embedded");

    assert_eq!(cover.bytes, ONE_PIXEL_PNG);

    let decoded = decode(&target);

    assert_eq!(
        decoded.samples,
        widened(&samples, CD.bits),
        "a reference FLAC is lossless and did not round-trip"
    );
}

#[test]
fn a_lame_encoded_rip_declares_the_priming_its_xing_header_carries() {
    if !ffmpeg() || !tool("lame", "--version") {
        passed_over!("no lame to build an mp3 the way a ripper does");
        return;
    }

    let tree = Tree::new();
    let samples = tone(CD);
    let source = tree.at("rip.wav");

    wav(&source, CD, &samples);

    let target = tree.at("rip.mp3");
    let encoded = ran(
        "lame",
        &[
            "--quiet",
            "--preset",
            "standard",
            "--add-id3v2",
            "--tt",
            "Slow Water",
            "--ta",
            "Example Band",
            &source.to_string_lossy(),
            &target.to_string_lossy(),
        ],
    );

    if !encoded {
        passed_over!("lame would not build the rip");
        return;
    }

    let held = fs::read(&target).expect("the rip reads back");

    assert!(held.starts_with(b"ID3"), "lame wrote no id3v2 tag to skip");
    assert!(
        held.windows(4).any(|window| window == b"Xing"),
        "lame wrote no Xing header"
    );

    let info = probe(&Sources::local(), &MediaLocation::local(&target)).expect("a rip probes");

    let lanes = usize::from(CD.channels);
    let music = Frames((samples.len() / lanes) as u64);

    assert_eq!(info.tags.title.as_deref(), Some("Slow Water"));
    assert_eq!(info.tags.artist.as_deref(), Some("Example Band"));
    assert!(
        info.encoder_delay > 0,
        "the LAME tag's priming never reached the decoder"
    );
    assert_eq!(
        info.duration,
        Some(music),
        "the Xing frame count did not land on the sample the file holds"
    );

    let decoded = decode(&target);

    assert_eq!(
        (decoded.samples.len() / lanes) as u64,
        music.get(),
        "an mp3 rip decoded its priming and its padding as audio"
    );

    let wanted = widened(&samples, CD.bits);
    let primed =
        usize::try_from(info.encoder_delay).expect("a priming of a thousand frames") * lanes;

    assert!(
        drift(&decoded.samples, &wanted) < drift(&decoded.samples, &wanted[primed..]),
        "the priming came off twice, once inside the decoder and once here"
    );
}

#[test]
fn the_lowpass_a_lame_tag_declares_reaches_the_probe() {
    if !ffmpeg() || !tool("lame", "--version") {
        passed_over!("no lame to build an mp3 that declares its lowpass");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("cut.wav");

    wav(&source, CD, &tone(CD));

    let target = tree.at("cut.mp3");
    let encoded = ran(
        "lame",
        &[
            "--quiet",
            "-b",
            "128",
            "--lowpass",
            "17",
            &source.to_string_lossy(),
            &target.to_string_lossy(),
        ],
    );

    if !encoded {
        passed_over!("lame would not build the mp3");
        return;
    }

    let info = probe(&Sources::local(), &MediaLocation::local(&target)).expect("an mp3 probes");

    assert_eq!(
        info.declared_lowpass.map(|lowpass| lowpass.hertz()),
        Some(17_000.0),
        "the LAME tag's lowpass never reached the probe"
    );
}

#[test]
fn the_lowpass_libvorbis_keeps_for_its_nominal_bitrate_reaches_the_probe_and_flac_declares_none() {
    let tree = Tree::new();
    let Some((vorbis, _)) = fixture(&tree, "cut.ogg", &["-c:a", "libvorbis", "-b:a", "128k"])
    else {
        return;
    };
    let Some((flac, _)) = fixture(&tree, "whole.flac", &["-c:a", "flac"]) else {
        return;
    };

    let sources = Sources::local();
    let cut = probe(&sources, &MediaLocation::local(&vorbis)).expect("an ogg probes");
    let whole = probe(&sources, &MediaLocation::local(&flac)).expect("a flac probes");

    assert_eq!(
        cut.declared_lowpass.map(|lowpass| lowpass.hertz()),
        Some(18_900.0),
        "libvorbis's lowpass for 64 kbit/s a channel at 44.1 kHz was not inferred"
    );
    assert_eq!(whole.declared_lowpass, None);
}

const NOISE_SEED: u64 = 0x5265_736F_6E61_7465;
const NOISE_LEVEL: f64 = 0.4;
const SPECTRUM_WINDOW: usize = 1_024;
const REFERENCE_FROM_HZ: f64 = 1_000.0;
const REFERENCE_TO_HZ: f64 = 3_500.0;
const CUT_UNDER_REFERENCE_DB: f64 = 20.0;
const SILENT_POWER: f64 = 1e-30;
const TRIMMED_EDGE_DIVISOR: usize = 4;
const LARGE_OPUS_TAG_BYTES: usize = 32_768;

fn broadband_noise(shape: Shape) -> Vec<i32> {
    let mut state = NOISE_SEED;
    let amplitude = shape.full_scale() * NOISE_LEVEL;
    let mut samples = Vec::with_capacity(shape.frames() * usize::from(shape.channels));

    for _ in 0..shape.frames() * usize::from(shape.channels) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;

        let unit = ((state >> 11) as f64 / (1_u64 << 53) as f64) * 2.0 - 1.0;

        samples.push((unit * amplitude) as i32);
    }
    samples
}

fn measured_cutoff_hz(path: &Path) -> f64 {
    let decoded = decode(path);
    let channels = usize::from(decoded.spec.channels.count().get());
    let rate = f64::from(decoded.spec.rate.hz());

    let mono: Vec<f64> = decoded
        .samples
        .chunks_exact(channels)
        .map(|frame| f64::from(frame[0]))
        .collect();
    let edge = (decoded.spec.rate.hz() as usize) / TRIMMED_EDGE_DIVISOR;

    let body = mono
        .get(edge..mono.len().saturating_sub(edge))
        .unwrap_or(&mono);

    let mut planner = FftPlanner::<f64>::new();

    let fft = planner.plan_fft_forward(SPECTRUM_WINDOW);
    let hann: Vec<f64> = (0..SPECTRUM_WINDOW)
        .map(|n| 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / SPECTRUM_WINDOW as f64).cos())
        .collect();
    let mut psd = vec![0.0; SPECTRUM_WINDOW / 2 + 1];
    let mut windows = 0_usize;
    let mut at = 0;

    while at + SPECTRUM_WINDOW <= body.len() {
        let mut spectrum: Vec<Complex<f64>> = (0..SPECTRUM_WINDOW)
            .map(|n| Complex::new(body[at + n] * hann[n], 0.0))
            .collect();

        fft.process(&mut spectrum);

        for (sum, bin) in psd.iter_mut().zip(&spectrum) {
            *sum += bin.norm_sqr();
        }

        windows += 1;
        at += SPECTRUM_WINDOW / 2;
    }

    let bin_hz = rate / SPECTRUM_WINDOW as f64;
    let decibels: Vec<f64> = psd
        .iter()
        .map(|power| 10.0 * (power / windows.max(1) as f64).max(SILENT_POWER).log10())
        .collect();

    let mut reference_bins: Vec<f64> = decibels
        .iter()
        .enumerate()
        .filter(|(bin, _)| {
            let hz = *bin as f64 * bin_hz;
            (REFERENCE_FROM_HZ..=REFERENCE_TO_HZ).contains(&hz)
        })
        .map(|(_, level)| *level)
        .collect();

    reference_bins.sort_by(f64::total_cmp);

    let reference = reference_bins[reference_bins.len() / 2];
    let highest = decibels
        .iter()
        .enumerate()
        .rev()
        .find_map(|(bin, level)| (*level >= reference - CUT_UNDER_REFERENCE_DB).then_some(bin))
        .unwrap_or_default();
    highest as f64 * bin_hz
}

#[test]
fn ffmpegs_aac_lowpass_reaches_the_probe_and_matches_the_cut_it_makes() {
    if !ffmpeg() {
        passed_over!("no ffmpeg to encode AAC with");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("noise.wav");

    wav(&source, CD, &broadband_noise(CD));

    let sources = Sources::local();

    for bitrate in ["64k", "128k", "192k"] {
        let target = tree.at(&format!("ffmpeg-{bitrate}.m4a"));
        let encoded = ran(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-i",
                &source.to_string_lossy(),
                "-c:a",
                "aac",
                "-b:a",
                bitrate,
                &target.to_string_lossy(),
            ],
        );

        assert!(encoded, "ffmpeg failed to encode AAC at {bitrate}");

        let info = probe(&sources, &MediaLocation::local(&target)).expect("an m4a probes");
        let declared = info
            .declared_lowpass
            .unwrap_or_else(|| {
                panic!(
                    "ffmpeg AAC at {bitrate} ({:?}) declared no lowpass",
                    info.tags.encoder
                )
            })
            .hertz();
        let measured = measured_cutoff_hz(&target);

        assert!(
            (declared - 500.0..=declared + 1_500.0).contains(&measured),
            "ffmpeg AAC at {bitrate} declared {declared:.0} Hz but cut at {measured:.0} Hz"
        );
    }
}

#[test]
fn faacs_lowpass_reaches_the_probe_and_matches_the_cut_it_makes() {
    let tree = Tree::new();
    let source = tree.at("noise.wav");

    wav(&source, CD, &broadband_noise(CD));

    let sources = Sources::local();

    for bitrate in ["64", "96", "128", "256"] {
        let target = tree.at(&format!("faac-{bitrate}.m4a"));
        let status = Command::new("faac")
            .args(["-v0", "-b", bitrate, "-o"])
            .arg(&target)
            .arg(&source)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        let Ok(status) = status else {
            eprintln!("skipped: no faac to encode AAC with");
            return;
        };

        assert!(status.success(), "faac failed at {bitrate} kbit/s");

        let info = probe(&sources, &MediaLocation::local(&target)).expect("a faac m4a probes");
        let declared = info
            .declared_lowpass
            .unwrap_or_else(|| {
                panic!(
                    "FAAC at {bitrate} kbit/s ({:?}) declared no lowpass",
                    info.tags.encoder
                )
            })
            .hertz();
        let measured = measured_cutoff_hz(&target);

        assert!(
            (declared - 500.0..=declared + 2_500.0).contains(&measured),
            "FAAC at {bitrate} kbit/s declared {declared:.0} Hz but cut at {measured:.0} Hz"
        );
    }

    let vbr = tree.at("faac-q100.m4a");
    let encoded = ran(
        "faac",
        &[
            "-v0",
            "-q",
            "100",
            "-o",
            &vbr.to_string_lossy(),
            &source.to_string_lossy(),
        ],
    );

    assert!(encoded, "faac failed at -q 100");

    let info = probe(&sources, &MediaLocation::local(&vbr)).expect("a faac VBR m4a probes");
    let declared = info
        .declared_lowpass
        .expect("FAAC VBR declares a lowpass")
        .hertz();
    let measured = measured_cutoff_hz(&vbr);

    assert!(
        measured >= declared - 500.0,
        "FAAC VBR declared {declared:.0} Hz above its measured cut {measured:.0} Hz"
    );
}

#[test]
fn libopus_lowpass_reaches_the_probe_matches_its_bands_and_ignores_header_tags() {
    if !ffmpeg() {
        passed_over!("no ffmpeg to encode libopus with");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("noise48.wav");

    wav(&source, BROADCAST, &broadband_noise(BROADCAST));

    let sources = Sources::local();

    for (bitrate, expected_declared, expected_cut) in [
        ("6k", 4_000.0, 3_500.0..=5_000.0),
        ("12k", 8_000.0, 7_500.0..=9_500.0),
        ("64k", 20_000.0, 19_500.0..=21_000.0),
        ("128k", 20_000.0, 19_500.0..=21_000.0),
    ] {
        let target = tree.at(&format!("opus-{bitrate}.opus"));
        let encoded = ran(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-i",
                &source.to_string_lossy(),
                "-c:a",
                "libopus",
                "-b:a",
                bitrate,
                &target.to_string_lossy(),
            ],
        );

        assert!(encoded, "ffmpeg failed to encode libopus at {bitrate}");

        let info = probe(&sources, &MediaLocation::local(&target)).expect("an opus probes");
        let declared = info
            .declared_lowpass
            .map(resonate_core::eq::Frequency::hertz);

        assert_eq!(
            declared,
            Some(expected_declared),
            "libopus at {bitrate} did not declare {expected_declared} Hz"
        );

        let measured = measured_cutoff_hz(&target);

        assert!(
            expected_cut.contains(&measured),
            "libopus at {bitrate} cut at {measured:.0} Hz outside {expected_cut:?}"
        );
    }

    let heavy = tree.at("opus-6k-tagged.opus");
    let big_comment = format!("comment={}", "x".repeat(LARGE_OPUS_TAG_BYTES));

    let encoded = ran(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-i",
            &source.to_string_lossy(),
            "-c:a",
            "libopus",
            "-b:a",
            "6k",
            "-metadata",
            &big_comment,
            &heavy.to_string_lossy(),
        ],
    );

    assert!(encoded, "ffmpeg failed to encode a heavily tagged opus");

    let info = probe(&sources, &MediaLocation::local(&heavy)).expect("a tagged opus probes");

    assert_eq!(
        info.declared_lowpass
            .map(resonate_core::eq::Frequency::hertz),
        Some(4_000.0),
        "a large OpusTags header inflated the bitrate libopus was read at"
    );
}

#[test]
fn a_vorbis_rip_over_a_pipe_is_spooled_and_drops_the_priming_and_padding_its_pages_declare() {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build an ogg the way an encoder does");
        return;
    }

    let tree = Tree::new();
    let samples = tone(CD);
    let source = tree.at("rip.wav");

    wav(&source, CD, &samples);

    let target = tree.at("rip.ogg");
    let encoded = ran(
        "ffmpeg",
        &[
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-i",
            &source.to_string_lossy(),
            "-c:a",
            "libvorbis",
            "-b:a",
            "192k",
            &target.to_string_lossy(),
        ],
    );

    if !encoded {
        passed_over!("ffmpeg would not build the rip");
        return;
    }

    let lanes = usize::from(CD.channels);
    let music = Frames((samples.len() / lanes) as u64);
    let whole = decode(&target);

    assert_eq!(
        (whole.samples.len() / lanes) as u64,
        music.get(),
        "an ogg read as a file decoded its priming and its padding as audio"
    );

    let held = fs::read(&target).expect("the rip reads back");
    let (mut decoder, info) =
        Decoder::open_reader(Piped(Cursor::new(held)), &MediaLocation::local(&target))
            .expect("a well-formed ogg opens over a pipe");

    assert!(
        info.is_seekable,
        "a pipe short enough to spool was not read whole"
    );
    assert!(
        info.encoder_delay > 0,
        "the first page's discard never reached the decoder"
    );
    assert_eq!(
        info.playable.map(FrameSpan::start),
        Some(Frames(u64::from(info.encoder_delay))),
        "nothing told the decoder which frames are the music"
    );
    assert_eq!(
        info.playable.and_then(FrameSpan::frames),
        Some(music),
        "a spooled pipe reaches the last page, so its end bounds the music"
    );

    let decoded = drain(&mut decoder, info.spec);

    assert_eq!(
        (decoded.len() / lanes) as u64,
        music.get(),
        "an ogg over a pipe decoded its priming or its padding as audio"
    );
}

#[test]
fn a_caf_rip_drops_the_priming_and_the_remainder_its_packet_table_declares() {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build the aac a caf carries");
        return;
    }

    let tree = Tree::new();
    let samples = tone(CD);
    let source = tree.at("rip.wav");

    wav(&source, CD, &samples);

    let stream = tree.at("rip.aac");
    let encoded = ran(
        "ffmpeg",
        &[
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-i",
            &source.to_string_lossy(),
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            &stream.to_string_lossy(),
        ],
    );

    if !encoded {
        passed_over!("ffmpeg would not build the rip");
        return;
    }

    let held = fs::read(&stream).expect("the rip reads back");
    let Some(packets) = adts_packets(&held) else {
        passed_over!("ffmpeg wrote an adts stream this test cannot repack");
        return;
    };

    let lanes = usize::from(CD.channels);
    let music = (samples.len() / lanes) as u64;
    let block = packets.len() as u64 * u64::from(AAC_FRAMES_PER_PACKET);

    let Some(remainder) = block
        .checked_sub(u64::from(AAC_PRIMING))
        .and_then(|held| held.checked_sub(music))
        .and_then(|held| u32::try_from(held).ok())
    else {
        passed_over!("ffmpeg primed the rip by something other than one block");
        return;
    };

    let target = tree.at("rip.caf");

    fs::write(&target, caf(CD, &packets, music, AAC_PRIMING, remainder))
        .expect("a writable temporary directory");

    let info = probe(&Sources::local(), &MediaLocation::local(&target)).expect("a rip probes");

    assert_eq!(Container::from_id(info.container), Container::Caf);
    assert_eq!(Codec::from_id(info.codec), Codec::Aac);
    assert_eq!(
        info.encoder_delay, AAC_PRIMING,
        "the packet table's priming never reached the decoder"
    );
    assert_eq!(info.encoder_padding, remainder);
    assert_eq!(
        info.duration,
        Some(Frames(music)),
        "the priming was counted as music the file holds"
    );
    assert_eq!(
        info.playable.and_then(FrameSpan::frames),
        Some(Frames(music)),
        "nothing told the decoder which frames are the music"
    );

    let decoded = decode(&target);

    assert_eq!(
        (decoded.samples.len() / lanes) as u64,
        music,
        "a CAF rip decoded its priming and its remainder as audio"
    );

    let wanted = widened(&samples, CD.bits);
    let primed = AAC_PRIMING as usize * lanes;

    assert!(
        drift(&decoded.samples, &wanted) < drift(&decoded.samples[primed..], &wanted),
        "the decoded audio still lines up with the priming in front of it"
    );
}

#[test]
fn an_aac_rip_drops_the_priming_and_the_padding_its_edit_list_declares() {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build an m4a the way a store does");
        return;
    }

    let tree = Tree::new();
    let samples = tone(CD);
    let source = tree.at("rip.wav");

    wav(&source, CD, &samples);

    let target = tree.at("rip.m4a");
    let encoded = ran(
        "ffmpeg",
        &[
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-i",
            &source.to_string_lossy(),
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            &target.to_string_lossy(),
        ],
    );

    if !encoded {
        passed_over!("ffmpeg would not build the rip");
        return;
    }

    let lanes = usize::from(CHANNELS);
    let music = Frames((samples.len() / lanes) as u64);
    let info = probe(&Sources::local(), &MediaLocation::local(&target)).expect("a rip probes");

    assert!(
        info.encoder_delay > 0,
        "the edit list's priming never reached the decoder"
    );
    assert_eq!(
        info.duration,
        Some(music),
        "the priming was counted as music the file holds"
    );
    assert_eq!(
        info.playable.and_then(FrameSpan::frames),
        Some(music),
        "nothing told the decoder which frames are the music"
    );

    let decoded = decode(&target);

    assert_eq!(
        (decoded.samples.len() / lanes) as u64,
        music.get(),
        "an AAC rip decoded its priming and its padding as audio"
    );

    let wanted = widened(&samples, CD.bits);
    let primed =
        usize::try_from(info.encoder_delay).expect("a priming of a few thousand frames") * lanes;

    assert!(
        drift(&decoded.samples, &wanted) < drift(&decoded.samples[primed..], &wanted),
        "the decoded audio still lines up with the priming in front of it"
    );
}

const BOX_HEADER: usize = 8;
const MOVIE_TIMESCALE_AT: usize = 12;
const UNITY_RATE: u32 = 0x0001_0000;
const EMPTY_EDIT: i32 = -1;

struct Listed {
    frames: u32,
    media_time: i32,
}

fn boxes_within(bytes: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut found = Vec::new();
    let mut at = 0;

    while at + BOX_HEADER <= bytes.len() {
        let size = u32::from_be_bytes(bytes[at..at + 4].try_into().expect("four bytes")) as usize;

        assert!(
            size >= BOX_HEADER,
            "ffmpeg wrote a box this helper does not walk"
        );

        found.push((&bytes[at + 4..at + 8], &bytes[at + BOX_HEADER..at + size]));
        at += size;
    }
    found
}

fn boxed(kind: &[u8], body: &[u8]) -> Vec<u8> {
    let mut held = ((body.len() + BOX_HEADER) as u32).to_be_bytes().to_vec();

    held.extend_from_slice(kind);
    held.extend_from_slice(body);
    held
}

fn edit_list_box(listed: &[Listed], movie_timescale: u32) -> Vec<u8> {
    let mut elst = vec![0, 0, 0, 0];

    elst.extend_from_slice(&(listed.len() as u32).to_be_bytes());

    for edit in listed {
        let ticks = u64::from(edit.frames) * u64::from(movie_timescale);

        assert_eq!(
            ticks % u64::from(RATE),
            0,
            "an edit the movie's ticks cannot hold"
        );

        elst.extend_from_slice(&((ticks / u64::from(RATE)) as u32).to_be_bytes());
        elst.extend_from_slice(&edit.media_time.to_be_bytes());
        elst.extend_from_slice(&UNITY_RATE.to_be_bytes());
    }
    boxed(b"edts", &boxed(b"elst", &elst))
}

fn with_edit_list(file: &[u8], listed: &[Listed]) -> Vec<u8> {
    let top = boxes_within(file);
    let kinds = top.iter().map(|(kind, _)| *kind).collect::<Vec<_>>();

    assert_eq!(
        kinds.last(),
        Some(&b"moov".as_slice()),
        "the movie must trail the media so its sample offsets survive a longer edit list"
    );

    let (_, moov) = top.last().expect("a movie");
    let mut movie = Vec::new();
    let mut timescale = None;

    for (kind, body) in boxes_within(moov) {
        match kind {
            b"mvhd" => {
                timescale = Some(u32::from_be_bytes(
                    body[MOVIE_TIMESCALE_AT..MOVIE_TIMESCALE_AT + 4]
                        .try_into()
                        .expect("four bytes"),
                ));
                movie.extend(boxed(kind, body));
            }

            b"trak" => {
                let timescale = timescale.expect("the movie header ahead of its tracks");
                let mut track = Vec::new();

                for (inner, held) in boxes_within(body) {
                    match inner {
                        b"edts" => {}

                        b"tkhd" => {
                            track.extend(boxed(inner, held));
                            track.extend(edit_list_box(listed, timescale));
                        }

                        _ => track.extend(boxed(inner, held)),
                    }
                }

                movie.extend(boxed(kind, &track));
            }

            _ => movie.extend(boxed(kind, body)),
        }
    }

    let mut rewritten = Vec::new();

    for (kind, body) in &top[..top.len() - 1] {
        rewritten.extend(boxed(kind, body));
    }

    rewritten.extend(boxed(b"moov", &movie));
    rewritten
}

fn heard_through(decoded: &[i32], listed: &[Listed]) -> Vec<i32> {
    let lanes = usize::from(CHANNELS);
    let mut heard = Vec::new();

    for edit in listed {
        let frames = edit.frames as usize;
        match usize::try_from(edit.media_time) {
            Ok(from) => heard.extend_from_slice(&decoded[from * lanes..(from + frames) * lanes]),
            Err(_) => heard.extend(std::iter::repeat_n(0, frames * lanes)),
        }
    }
    heard
}

#[test]
fn a_spliced_m4a_plays_every_edit_in_the_order_its_list_names_them() {
    let tree = Tree::new();
    let Some((path, _)) = fixture(&tree, "whole.m4a", &["-c:a", "alac"]) else {
        return;
    };
    let whole = decode(&path).samples;
    let listed = [
        Listed {
            frames: 22_050,
            media_time: 44_100,
        },
        Listed {
            frames: 11_025,
            media_time: 4_410,
        },
        Listed {
            frames: 4_410,
            media_time: EMPTY_EDIT,
        },
        Listed {
            frames: 17_640,
            media_time: 66_150,
        },
    ];
    let spliced = tree.at("spliced.m4a");

    fs::write(
        &spliced,
        with_edit_list(&fs::read(&path).expect("the fixture reads"), &listed),
    )
    .expect("a writable temporary file");

    let lasting = Frames(listed.iter().map(|edit| u64::from(edit.frames)).sum());
    let heard = heard_through(&whole, &listed);
    let lanes = usize::from(CHANNELS);

    let info = probe(&Sources::local(), &MediaLocation::local(&spliced)).expect("a spliced m4a");

    assert_eq!(info.duration, Some(lasting), "the edits were not added up");
    assert_eq!(info.encoder_delay, 4_410);

    let decoded = decode(&spliced);

    assert_eq!(
        decoded.samples.len(),
        heard.len(),
        "the decoder did not play every edit"
    );
    assert!(
        decoded.samples == heard,
        "the edits were not played in the order the list names them"
    );

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&spliced))
        .expect("a spliced m4a opens");

    for target in [40_000_usize, 35_000, 10_000, 0] {
        assert_eq!(
            decoder.seek(Frames(target as u64)).expect("a seek inside"),
            Frames(target as u64)
        );

        let rest = drain(&mut decoder, info.spec);

        assert!(
            rest == heard[target * lanes..],
            "a seek to {target} heard something other than the edit it lands in"
        );
    }
}

const AAC_RESIDUE_AT_MOST: i64 = 1 << 26;

fn furthest_apart(heard: &[i32], wanted: &[i32]) -> i64 {
    assert_eq!(heard.len(), wanted.len(), "the two did not last as long");

    heard
        .iter()
        .zip(wanted)
        .map(|(played, expected)| (i64::from(*played) - i64::from(*expected)).abs())
        .max()
        .unwrap_or(0)
}

#[test]
fn a_seek_in_an_aac_m4a_hears_what_playing_through_to_there_hears() {
    let tree = Tree::new();
    let Some((path, _)) = fixture(&tree, "seek.m4a", &["-c:a", "aac", "-b:a", "192k"]) else {
        return;
    };
    let whole = decode(&path).samples;
    let lanes = usize::from(CHANNELS);

    let (mut decoder, info) =
        Decoder::open(&Sources::local(), &MediaLocation::local(&path)).expect("an aac m4a opens");

    for target in [20_000_usize, 20_480, 30_001, 5_000, 0] {
        assert_eq!(
            decoder.seek(Frames(target as u64)).expect("a seek inside"),
            Frames(target as u64)
        );

        let rest = drain(&mut decoder, info.spec);
        let apart = furthest_apart(&rest, &whole[target * lanes..]);

        assert!(
            apart <= AAC_RESIDUE_AT_MOST,
            "a seek to {target} landed on a packet with no lead-in, {apart} from what playing through hears"
        );
    }
}

#[test]
fn every_jump_of_a_spliced_aac_m4a_lands_with_the_lead_in_it_would_have_played_through() {
    let tree = Tree::new();
    let Some((path, _)) = fixture(&tree, "whole.m4a", &["-c:a", "aac", "-b:a", "192k"]) else {
        return;
    };
    let lanes = usize::from(CHANNELS);
    let mut media = vec![0; AAC_PRIMING as usize * lanes];

    media.extend(decode(&path).samples);

    let listed = [
        Listed {
            frames: 22_050,
            media_time: 44_100,
        },
        Listed {
            frames: 11_025,
            media_time: 4_410,
        },
        Listed {
            frames: 17_640,
            media_time: 26_150,
        },
    ];
    let spliced = tree.at("spliced.m4a");

    fs::write(
        &spliced,
        with_edit_list(&fs::read(&path).expect("the fixture reads"), &listed),
    )
    .expect("a writable temporary file");

    let heard = heard_through(&media, &listed);

    let decoded = decode(&spliced);
    let apart = furthest_apart(&decoded.samples, &heard);

    assert!(
        apart <= AAC_RESIDUE_AT_MOST,
        "a jump landed on a packet with no lead-in, {apart} from what playing through hears"
    );
}

#[test]
fn every_real_file_the_run_was_pointed_at_opens_and_decodes() {
    let Some(root) = env::var_os(REAL_FIXTURES) else {
        eprintln!("skipped: set {REAL_FIXTURES} to a folder of real files to read them");
        return;
    };

    let mut walked = Vec::new();

    collect(Path::new(&root), &mut walked);

    assert!(
        !walked.is_empty(),
        "{REAL_FIXTURES} names a folder holding no file this build claims to read"
    );

    let sources = Sources::local();
    let mut read = 0;

    for path in &walked {
        let location = MediaLocation::local(path);
        let named = path.display();

        let info = match probe(&sources, &location) {
            Ok(info) => info,
            Err(refused) => panic!("{named} did not probe: {refused}"),
        };

        assert_ne!(
            Container::from_id(info.container),
            Container::Unknown,
            "{named} probed under no container this build names"
        );
        assert_ne!(
            Codec::from_id(info.codec),
            Codec::Unknown,
            "{named} probed under no codec this build names"
        );
        assert!(info.duration.is_some(), "{named} reports no duration");

        let (mut decoder, info) = Decoder::open(&sources, &location)
            .unwrap_or_else(|refused| panic!("{named}: {refused}"));
        let mut out = AudioBuffer::empty(info.spec);

        let status = decoder
            .next_block(&mut out)
            .unwrap_or_else(|refused| panic!("{named} did not decode its first block: {refused}"));

        assert_eq!(status, DecodeStatus::Decoded, "{named} decoded nothing");

        read += 1;
    }

    eprintln!(
        "read {read} real files under {}",
        Path::new(&root).display()
    );
}

fn collect(at: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(at) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, into);
        } else if is_audio(&path) {
            into.push(path);
        }
    }
}

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            READABLE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

#[test]
fn a_span_of_a_real_container_decodes_exactly_the_slice_it_names() {
    let tree = Tree::new();
    let Some((path, samples)) = fixture(&tree, "album.flac", &["-c:a", "flac"]) else {
        return;
    };

    let channels = usize::from(CHANNELS);

    for (start, end) in [(0_u64, 9_000_u64), (9_000, 21_337), (21_337, 44_100)] {
        let span = FrameSpan::between(Frames(start), Frames(end));
        let (mut decoder, info) =
            Decoder::open_span(&Sources::local(), &MediaLocation::local(&path), span)
                .expect("a span of a real container opens");

        assert_eq!(
            info.duration,
            Some(Frames(end - start)),
            "the span reported a length that is not its own"
        );

        decoder.set_output_format(SampleFormat::S32);

        let mut out = AudioBuffer::empty(info.spec);
        let mut decoded = Vec::new();

        while decoder.next_block(&mut out).expect("a span decodes") == DecodeStatus::Decoded {
            match out.data() {
                resonate_core::SampleData::S32(store) => decoded.extend_from_slice(store),
                other => panic!("the decoder ignored the requested output format: {other:?}"),
            }
        }

        let wanted = widened(
            &samples[start as usize * channels..end as usize * channels],
            CD.bits,
        );

        assert_eq!(
            decoded, wanted,
            "the span {start}..{end} is not the slice the file holds"
        );
    }
}

#[test]
fn a_dsd_file_decodes_to_the_tone_its_bits_carry() {
    let tree = Tree::new();
    let path = tree.at("tone.dsf");

    fs::write(&path, dsf(DSD64, 2, 1_000.0, BitsPerSample::LeastFirst)).expect("a dsf fixture");

    let location = MediaLocation::local(&path);
    let info = probe(&Sources::local(), &location).expect("a dsf probes");

    assert_eq!(Container::from_id(info.container), Container::Dsf);
    assert_eq!(Codec::from_id(info.codec), Codec::Dsd);
    assert_eq!(info.spec.rate, SampleRate::HZ_176400);
    assert_eq!(info.spec.format, SampleFormat::S24);
    assert_eq!(info.bits_per_coded_sample, Some(1));

    let (mut decoder, info) = Decoder::open(&Sources::local(), &location).expect("a dsf opens");

    decoder.set_output_format(SampleFormat::F32);

    let mut out = AudioBuffer::empty(info.spec);
    let mut decoded: Vec<f32> = Vec::new();

    while decoder.next_block(&mut out).expect("a dsf decodes") == DecodeStatus::Decoded {
        match out.data() {
            resonate_core::SampleData::F32(store) => decoded.extend_from_slice(store),
            other => panic!("the decoder ignored the requested output format: {other:?}"),
        }
    }

    let settled: Vec<f32> = decoded.iter().skip(4_000).step_by(2).copied().collect();
    let loudest = settled.iter().fold(0.0_f32, |held, s| held.max(s.abs()));

    assert!(
        loudest > 0.2,
        "a decimated DSD tone came back near silence at {loudest}"
    );
    assert!(
        loudest <= 1.0,
        "a decimated DSD tone came back past full scale at {loudest}"
    );

    let rate = f64::from(SampleRate::HZ_176400.hz());
    let tone = energy_at(&settled, 1_000.0, rate);

    for elsewhere in [400.0, 2_500.0, 6_000.0, 15_000.0] {
        let other = energy_at(&settled, elsewhere, rate);

        assert!(
            tone > other * 8.0,
            "a 1 kHz DSD tone is no louder at 1 kHz ({tone}) than at {elsewhere} Hz ({other})"
        );
    }
}

fn energy_at(samples: &[f32], hertz: f64, rate: f64) -> f64 {
    let mut real = 0.0;
    let mut imaginary = 0.0;

    for (n, sample) in samples.iter().enumerate() {
        let angle = std::f64::consts::TAU * hertz * n as f64 / rate;

        real += f64::from(*sample) * angle.cos();
        imaginary += f64::from(*sample) * angle.sin();
    }
    real.hypot(imaginary) / samples.len() as f64
}

#[test]
fn a_dsd_file_asked_for_dop_carries_the_marker_a_dac_locks_onto() {
    let tree = Tree::new();
    let path = tree.at("marked.dsf");

    fs::write(&path, dsf(DSD64, 2, 1_000.0, BitsPerSample::LeastFirst)).expect("a dsf fixture");

    let (mut decoder, info) =
        Decoder::open(&Sources::local(), &MediaLocation::local(&path)).expect("a dsf opens");

    assert_eq!(info.spec.format, SampleFormat::S24);

    let mut out = AudioBuffer::empty(info.spec);

    assert_eq!(
        decoder.next_block(&mut out).expect("a dsf decodes"),
        DecodeStatus::Decoded
    );

    let resonate_core::SampleData::S24(samples) = out.data() else {
        panic!("a DoP stream is not twenty-four bits deep");
    };

    for (frame, pair) in samples.as_chunks::<2>().0.iter().enumerate().take(64) {
        let wanted = if frame % 2 == 0 { 0x05 } else { 0xFA };

        for sample in pair {
            let marker = (sample.to_le_bytes())[2];

            assert_eq!(
                marker, wanted,
                "frame {frame} carries {marker:#04x} where a DAC reads {wanted:#04x}"
            );
        }
    }
}

#[test]
fn a_dsf_declaring_the_other_bit_order_decodes_to_the_same_tone() {
    let tree = Tree::new();
    let mut held = Vec::new();

    for (name, bits) in [
        ("lsb.dsf", BitsPerSample::LeastFirst),
        ("msb.dsf", BitsPerSample::MostFirst),
    ] {
        let path = tree.at(name);

        fs::write(&path, dsf(DSD64, 2, 1_000.0, bits)).expect("a dsf fixture");

        let (mut decoder, info) =
            Decoder::open(&Sources::local(), &MediaLocation::local(&path)).expect("a dsf opens");

        decoder.set_output_format(SampleFormat::F32);

        let mut out = AudioBuffer::empty(info.spec);
        let mut decoded: Vec<f32> = Vec::new();

        while decoder.next_block(&mut out).expect("a dsf decodes") == DecodeStatus::Decoded {
            match out.data() {
                resonate_core::SampleData::F32(store) => decoded.extend_from_slice(store),
                other => panic!("the decoder ignored the requested output format: {other:?}"),
            }
        }

        held.push(decoded);
    }

    let rate = f64::from(SampleRate::HZ_176400.hz());

    for decoded in &held {
        let settled: Vec<f32> = decoded.iter().skip(4_000).step_by(2).copied().collect();
        let tone = energy_at(&settled, 1_000.0, rate);
        let elsewhere = energy_at(&settled, 6_000.0, rate);

        assert!(
            tone > elsewhere * 8.0,
            "a bit order was read the wrong way round: {tone} at 1 kHz against {elsewhere}"
        );
    }
}

const CUT_SHEET: &str = r#"PERFORMER "Example Band"
TITLE "Low Tide"
FILE "cut.flac" WAVE
  TRACK 01 AUDIO
    TITLE "Small Hours"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "A Quilt of Winds"
    INDEX 01 00:00:50
  TRACK 03 AUDIO
    TITLE "Slow Water"
    INDEX 01 00:01:25
"#;

const CUT_AT: [Frames; 4] = [Frames(0), Frames(29_400), Frames(58_800), Frames(88_200)];

fn cut_spans() -> Vec<FrameSpan> {
    CUT_AT
        .windows(2)
        .map(|pair| FrameSpan::between(pair[0], pair[1]))
        .collect()
}

fn embedded(path: &Path) -> resonate_codec::CueFile {
    probe(&Sources::local(), &MediaLocation::local(path))
        .expect("a cut rip probes")
        .cue
        .expect("the sheet the file carries")
}

fn spans_of(path: &Path) -> Vec<FrameSpan> {
    let info = probe(&Sources::local(), &MediaLocation::local(path)).expect("a cut rip probes");
    let cut = info.cue.as_ref().expect("the sheet the file carries");
    cut.audio_tracks()
        .filter_map(|(index, _)| cut.span_of(index, info.spec.rate, info.duration))
        .collect()
}

fn import_cuesheet(sheet: &Path, target: &Path) -> bool {
    ran(
        "metaflac",
        &[
            &format!("--import-cuesheet-from={}", sheet.to_string_lossy()),
            &target.to_string_lossy(),
        ],
    )
}

#[test]
fn a_cuesheet_block_a_ripper_embedded_cuts_the_file_into_the_tracks_it_names() {
    if !ffmpeg() || !tool("metaflac", "--version") {
        passed_over!("no metaflac to embed a cue sheet the way a ripper does");
        return;
    }

    let tree = Tree::new();
    let Some((target, _)) = fixture(&tree, "cut.flac", &["-c:a", "flac"]) else {
        return;
    };
    let sheet = tree.at("cut.cue");

    fs::write(&sheet, CUT_SHEET).expect("a writable temporary file");

    if !import_cuesheet(&sheet, &target) {
        passed_over!("metaflac would not embed the sheet");
        return;
    }

    assert!(
        blocks(&target).contains(&FlacBlock::CueSheet),
        "metaflac stopped writing the block it was asked to import"
    );

    let cut = embedded(&target);

    assert_eq!(cut.audio_tracks().count(), 3);
    assert_eq!(
        cut.tracks.len(),
        4,
        "the lead-out is kept so the last audio track has an end"
    );
    assert_eq!(
        cut.tracks
            .iter()
            .map(|track| track.start)
            .collect::<Vec<_>>(),
        CUT_AT.map(CueStart::Sampled).to_vec(),
        "a block counts in samples and is read as counting in samples"
    );
    assert_eq!(spans_of(&target), cut_spans());
    assert!(
        cut.tracks.iter().all(|track| track.tags.title.is_none()),
        "a CUESHEET block carries no titles to read"
    );
}

#[test]
fn a_cuesheet_comment_names_its_tracks_and_wins_over_the_block_beside_it() {
    let tree = Tree::new();
    let Some(target) = tagged(
        &tree,
        "cut.flac",
        &["-c:a", "flac"],
        &[&format!("CUESHEET={CUT_SHEET}")],
    ) else {
        return;
    };

    let cut = embedded(&target);

    assert_eq!(
        cut.audio_tracks()
            .map(|(_, track)| track.tags.title.clone().unwrap_or_default())
            .collect::<Vec<_>>(),
        vec!["Small Hours", "A Quilt of Winds", "Slow Water"]
    );
    assert_eq!(
        cut.tracks[0].start,
        CueStart::Written(CueStamp::new(0, 0, 0))
    );
    assert_eq!(spans_of(&target), cut_spans());

    if !tool("metaflac", "--version") {
        passed_over!("no metaflac to embed a block beside the comment");
        return;
    }

    let sheet = tree.at("cut.cue");

    fs::write(&sheet, CUT_SHEET).expect("a writable temporary file");

    if !import_cuesheet(&sheet, &target) {
        passed_over!("metaflac would not embed the sheet");
        return;
    }

    assert!(blocks(&target).contains(&FlacBlock::CueSheet));

    let both = embedded(&target);

    assert_eq!(
        both.tracks[0].tags.title.as_deref(),
        Some("Small Hours"),
        "the block was read where the comment carries the names"
    );
    assert_eq!(
        both.tracks[0].start,
        CueStart::Written(CueStamp::new(0, 0, 0))
    );
    assert_eq!(spans_of(&target), cut_spans());
}

fn id3_frame(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut frame = id.to_vec();

    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(body);
    frame
}

fn id3_tag(frames: &[Vec<u8>], padding: usize) -> Vec<u8> {
    let body: Vec<u8> = frames
        .iter()
        .flatten()
        .copied()
        .chain(std::iter::repeat_n(0, padding))
        .collect();
    let size = body.len() as u32;
    let mut tag = b"ID3\x03\x00\x00".to_vec();

    tag.extend_from_slice(&[
        ((size >> 21) & 0x7F) as u8,
        ((size >> 14) & 0x7F) as u8,
        ((size >> 7) & 0x7F) as u8,
        (size & 0x7F) as u8,
    ]);
    tag.extend_from_slice(&body);
    tag
}

fn tagged_dsf(tag: &[u8]) -> Vec<u8> {
    const METADATA_AT: usize = 20;
    const TOTAL_AT: usize = 12;

    let mut file = dsf(DSD64, 2, 1_000.0, BitsPerSample::LeastFirst);

    let at = file.len() as u64;

    file.extend_from_slice(tag);

    let total = file.len() as u64;

    file[METADATA_AT..METADATA_AT + 8].copy_from_slice(&at.to_le_bytes());
    file[TOTAL_AT..TOTAL_AT + 8].copy_from_slice(&total.to_le_bytes());
    file
}

#[test]
fn a_dsf_offers_the_cover_its_id3_tag_carries_however_large_the_tag() {
    const PAST_A_MEBIBYTE: usize = 3 << 20;

    let mut picture = vec![0];

    picture.extend_from_slice(b"image/png\0");
    picture.push(3);
    picture.push(0);
    picture.extend_from_slice(&ONE_PIXEL_PNG);

    let tag = id3_tag(
        &[id3_frame(b"APIC", &picture), id3_frame(b"TIT2", b"\0Pulse")],
        PAST_A_MEBIBYTE,
    );

    let tree = Tree::new();
    let path = tree.at("tagged.dsf");

    fs::write(&path, tagged_dsf(&tag)).expect("a dsf fixture");

    let location = MediaLocation::local(&path);

    let info = probe(&Sources::local(), &location).expect("a dsf probes");
    let cover = probe_cover_art(&Sources::local(), &location).expect("a dsf opens");

    assert_eq!(info.tags.title.as_deref(), Some("Pulse"));
    assert_eq!(
        cover.map(|art| art.bytes),
        Some(ONE_PIXEL_PNG.to_vec()),
        "the picture the DSF's tag carries was not offered"
    );
}

#[test]
fn a_dsf_places_its_channels_by_the_type_it_declares_rather_than_their_count() {
    const CHANNEL_TYPE_AT: usize = 48;

    let placed = |positions: &[ChannelPosition]| {
        ChannelLayout::placed(Places::of(positions.iter().copied())).expect("places")
    };
    let cases: [(u16, u32, ChannelLayout); 7] = [
        (2, 2, ChannelLayout::Stereo),
        (
            3,
            3,
            placed(&[
                ChannelPosition::FrontLeft,
                ChannelPosition::FrontRight,
                ChannelPosition::FrontCenter,
            ]),
        ),
        (4, 4, ChannelLayout::Quad),
        (
            4,
            5,
            placed(&[
                ChannelPosition::FrontLeft,
                ChannelPosition::FrontRight,
                ChannelPosition::FrontCenter,
                ChannelPosition::Lfe,
            ]),
        ),
        (5, 6, ChannelLayout::Surround50),
        (6, 7, ChannelLayout::Surround51),
        (
            4,
            9,
            ChannelLayout::Discrete(ChannelCount::new(4).expect("four")),
        ),
    ];

    let tree = Tree::new();

    for (channels, kind, layout) in cases {
        let path = tree.at(&format!("{channels}-{kind}.dsf"));
        let mut file = dsf(DSD64, channels, 1_000.0, BitsPerSample::LeastFirst);

        file[CHANNEL_TYPE_AT..CHANNEL_TYPE_AT + 4].copy_from_slice(&kind.to_le_bytes());
        fs::write(&path, file).expect("a dsf fixture");

        let info = probe(&Sources::local(), &MediaLocation::local(&path)).expect("a dsf probes");

        assert_eq!(info.spec.channels, layout, "channel type {kind}");
        assert_eq!(info.speakers.is_named(), kind != 9, "channel type {kind}");
    }
}

#[test]
fn a_dsf_whose_music_ends_inside_its_last_block_stops_where_the_music_does() {
    const SAMPLE_COUNT_AT: usize = 64;
    const BITS_PER_DOP_FRAME: u64 = 16;
    const FRAMES_SHORT: u64 = 1_000;

    let tree = Tree::new();
    let path = tree.at("short.dsf");
    let mut file = dsf(DSD64, 2, 1_000.0, BitsPerSample::LeastFirst);

    let field = &mut file[SAMPLE_COUNT_AT..SAMPLE_COUNT_AT + 8];
    let padded = u64::from_le_bytes(field.try_into().expect("eight bytes"));
    let declared = padded - FRAMES_SHORT * BITS_PER_DOP_FRAME;

    field.copy_from_slice(&declared.to_le_bytes());
    fs::write(&path, file).expect("a dsf fixture");

    let (mut decoder, info) =
        Decoder::open(&Sources::local(), &MediaLocation::local(&path)).expect("a dsf opens");
    let music = Frames(declared / BITS_PER_DOP_FRAME);

    assert_eq!(info.duration, Some(music));

    let mut out = AudioBuffer::empty(info.spec);
    let mut decoded = 0_u64;

    while decoder.next_block(&mut out).expect("a dsf decodes") == DecodeStatus::Decoded {
        decoded += out.frames() as u64;
    }

    assert_eq!(Frames(decoded), music);
    assert_eq!(decoder.position(), music);
}

fn decoded_by_libopus(path: &Path) -> Option<Vec<i32>> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-c:a", "libopus", "-i"])
        .arg(path)
        .args(["-f", "s32le", "-c:a", "pcm_s32le", "-"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then(|| {
        output
            .stdout
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| i32::from_le_bytes(*word))
            .collect()
    })
}

#[test]
fn opus_decodes_to_what_libopus_decodes_it_to_in_every_container_that_carries_it() {
    let cases: [(&str, Shape, ChannelLayout); 5] = [
        ("broadcast.opus", BROADCAST, ChannelLayout::Stereo),
        ("broadcast.mka", BROADCAST, ChannelLayout::Stereo),
        ("broadcast.mp4", BROADCAST, ChannelLayout::Stereo),
        ("surround.opus", SURROUND, ChannelLayout::Surround51),
        ("surround.mka", SURROUND, ChannelLayout::Surround51),
    ];

    for (name, shape, layout) in cases {
        let tree = Tree::new();
        let Some((path, samples)) =
            shaped(&tree, shape, name, &["-c:a", "libopus", "-b:a", "320k"])
        else {
            return;
        };
        let Some(reference) = decoded_by_libopus(&path) else {
            eprintln!("skipped: this ffmpeg has no libopus to decode {name} with");
            return;
        };

        assert!(
            reference.len() >= samples.len(),
            "libopus decoded {name} short of what went in"
        );

        let decoded = decode(&path);

        assert_eq!(decoded.spec.rate.hz(), 48_000, "{name} changed its rate");
        assert_eq!(decoded.spec.channels, layout, "{name} changed its layout");
        assert_eq!(
            decoded.samples.len(),
            samples.len(),
            "{name} decoded to another length than went in, its priming or its end unkept"
        );

        let (_, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
            .expect("a well-formed file opens");
        let decoded_frames = (samples.len() / usize::from(shape.channels)) as u64;

        assert_eq!(
            info.duration,
            Some(Frames(decoded_frames)),
            "{name} declares another length than it decodes to"
        );

        let kept = samples.len();
        let apart = drift(&decoded.samples[..kept], &reference[..kept]);

        assert!(
            apart < 1e-4,
            "{name} is {apart:e} RMS of full scale away from what libopus decodes it to"
        );
    }
}

#[test]
fn a_stereo_opus_stream_of_mono_packets_decodes_to_both_channels_at_libopus_s_level() {
    let tree = Tree::new();
    let Some((path, samples)) = shaped(
        &tree,
        BROADCAST,
        "folded.opus",
        &["-c:a", "libopus", "-b:a", "6k"],
    ) else {
        return;
    };
    let Some(reference) = decoded_by_libopus(&path) else {
        eprintln!("skipped: this ffmpeg has no libopus to decode folded.opus with");
        return;
    };

    let decoded = decode(&path);

    assert_eq!(decoded.spec.channels, ChannelLayout::Stereo);
    assert_eq!(decoded.samples.len(), samples.len());
    assert!(
        decoded
            .samples
            .as_chunks::<2>()
            .0
            .iter()
            .all(|[left, right]| left == right),
        "a mono packet was not handed to both channels alike"
    );

    let (ours, theirs) = (rms(&decoded.samples), rms(&reference[..samples.len()]));

    assert!(
        (ours - theirs).abs() < theirs * 0.01,
        "folded.opus decoded to a level of {ours:.4} where libopus reads {theirs:.4}"
    );
}

const OPUS_A_PACKET_A_PAGE: [&str; 13] = [
    "-c:a",
    "libopus",
    "-b:a",
    "64k",
    "-application",
    "lowdelay",
    "-bitexact",
    "-serial_offset",
    "7",
    "-page_duration",
    "20000",
    "-f",
    "ogg",
];
const OGG_PLACE: Range<usize> = 6..22;
const OGG_SEGMENTS_AT: usize = 26;
const OGG_LACING_AT: usize = 27;
const OGG_HEADER_PAGES: usize = 2;
const PACKETS_A_RUN: usize = 10;
const OPUS_STEREO_FLAG: u8 = 0b100;
const OPUS_WINDOW_FRAMES: usize = 960;
const A_SWITCH_AGREES_WITH_LIBOPUS_TO_DB: f64 = 25.0;
const STEEPEST_STEP_OVER_LIBOPUS_AT_MOST: f64 = 1.01;

fn ogg_pages(bytes: &[u8]) -> Vec<&[u8]> {
    let mut pages = Vec::new();
    let mut at = 0;

    while at < bytes.len() {
        let lacing_ends = at + OGG_LACING_AT + usize::from(bytes[at + OGG_SEGMENTS_AT]);
        let body: usize = bytes[at + OGG_LACING_AT..lacing_ends]
            .iter()
            .map(|length| usize::from(*length))
            .sum();

        pages.push(&bytes[at..lacing_ends + body]);
        at = lacing_ends + body;
    }
    pages
}

fn carries_stereo(page: &[u8]) -> bool {
    let lacing_ends = OGG_LACING_AT + usize::from(page[OGG_SEGMENTS_AT]);

    page[lacing_ends] & OPUS_STEREO_FLAG != 0
}

fn switching_between_mono_and_stereo_packets(tree: &Tree) -> Option<PathBuf> {
    let laid_out_with =
        |channels: &'static str| [&OPUS_A_PACKET_A_PAGE[..], &["-ac", channels]].concat();
    let (stereo, _) = shaped(tree, BROADCAST, "stereo.opus", &laid_out_with("2"))?;
    let mono = tree.at("mono.opus");

    if !encode(&tree.at("source.wav"), &mono, &laid_out_with("1")) {
        passed_over!("ffmpeg would not encode mono.opus");
        return None;
    }

    let stereo = fs::read(&stereo).expect("a written fixture");
    let mono = fs::read(&mono).expect("a written fixture");

    let (stereo_pages, mono_pages) = (ogg_pages(&stereo), ogg_pages(&mono));

    assert_eq!(stereo_pages.len(), mono_pages.len());
    assert!(
        stereo_pages
            .iter()
            .zip(&mono_pages)
            .all(|(stereo, mono)| stereo[OGG_PLACE] == mono[OGG_PLACE]),
        "the two encodes are not laid out page for page alike, so they cannot be spliced"
    );

    let spliced = stereo_pages
        .iter()
        .zip(&mono_pages)
        .enumerate()
        .map(|(at, (stereo, mono))| {
            let run = at
                .checked_sub(OGG_HEADER_PAGES)
                .map(|data| data / PACKETS_A_RUN);
            if run.is_some_and(|run| run % 2 == 1) {
                *mono
            } else {
                *stereo
            }
        })
        .collect::<Vec<_>>();
    let carried = spliced[OGG_HEADER_PAGES..]
        .iter()
        .map(|page| carries_stereo(page))
        .collect::<Vec<_>>();
    let switches = carried.windows(2).filter(|pair| pair[0] != pair[1]).count();

    assert!(
        switches >= 8,
        "the spliced stream switches only {switches} times"
    );

    let path = tree.at("switching.opus");

    fs::write(&path, spliced.concat()).expect("a writable fixture");
    Some(path)
}

fn steepest_step(samples: &[i32], channels: usize) -> f64 {
    samples
        .chunks_exact(channels)
        .zip(samples.chunks_exact(channels).skip(1))
        .flat_map(|(before, after)| before.iter().zip(after))
        .map(|(before, after)| (f64::from(*after) - f64::from(*before)).abs() / f64::from(i32::MAX))
        .fold(0.0, f64::max)
}

fn worst_window_agreement_db(ours: &[i32], theirs: &[i32], channels: usize) -> f64 {
    let window = OPUS_WINDOW_FRAMES * channels;

    ours.chunks_exact(window)
        .zip(theirs.chunks_exact(window))
        .flat_map(|(ours, theirs)| {
            (0..channels).map(move |channel| {
                let (signal, error) = ours
                    .iter()
                    .zip(theirs)
                    .skip(channel)
                    .step_by(channels)
                    .fold((0.0, 0.0), |(signal, error), (ours, theirs)| {
                        let theirs = f64::from(*theirs);
                        (
                            signal + theirs * theirs,
                            error + (f64::from(*ours) - theirs).powi(2),
                        )
                    });
                10.0 * (signal / error).log10()
            })
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn a_stereo_opus_stream_switching_to_mono_packets_and_back_plays_each_switch_as_libopus_does() {
    let tree = Tree::new();
    let Some(path) = switching_between_mono_and_stereo_packets(&tree) else {
        return;
    };
    let Some(reference) = decoded_by_libopus(&path) else {
        eprintln!("skipped: this ffmpeg has no libopus to decode switching.opus with");
        return;
    };

    let decoded = decode(&path);
    let kept = decoded.samples.len().min(reference.len());

    assert_eq!(decoded.spec.channels, ChannelLayout::Stereo);
    assert!(
        kept >= tone(BROADCAST).len(),
        "switching.opus decoded short"
    );

    let (ours, theirs) = (&decoded.samples[..kept], &reference[..kept]);

    let agreement = worst_window_agreement_db(ours, theirs, 2);
    let (our_step, their_step) = (steepest_step(ours, 2), steepest_step(theirs, 2));

    assert!(
        agreement > A_SWITCH_AGREES_WITH_LIBOPUS_TO_DB,
        "a 20 ms window of switching.opus agrees with libopus's decode to {agreement:.1} dB only"
    );
    assert!(
        our_step < their_step * STEEPEST_STEP_OVER_LIBOPUS_AT_MOST,
        "switching.opus steps {our_step:e} of full scale between two frames where libopus steps {their_step:e} at most"
    );
}

#[test]
fn an_opus_stream_starting_a_little_after_zero_seeks_back_to_its_start() {
    let tree = Tree::new();
    let Some((path, _)) = shaped(
        &tree,
        BROADCAST,
        "offset.opus",
        &[
            "-c:a",
            "libopus",
            "-b:a",
            "128k",
            "-output_ts_offset",
            "0.0005",
        ],
    ) else {
        return;
    };

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
        .expect("a well-formed file opens");
    let duration = info.duration.expect("an Opus file names its length");
    let mut block = AudioBuffer::empty(info.spec);

    assert_eq!(
        decoder.next_block(&mut block).expect("a first block"),
        DecodeStatus::Decoded
    );

    for target in [Frames(duration.get() / 2), Frames::ZERO, Frames(100)] {
        let landed = decoder.seek(target).expect("a seek inside the file");

        assert_eq!(landed, target);
        assert_eq!(
            decoder
                .next_block(&mut block)
                .expect("a block after the seek"),
            DecodeStatus::Decoded
        );
    }
}

#[test]
fn a_seek_into_opus_hears_what_decoding_from_the_start_hears_there() {
    let tree = Tree::new();
    let Some((path, _)) = shaped(
        &tree,
        BROADCAST,
        "broadcast.opus",
        &["-c:a", "libopus", "-b:a", "320k"],
    ) else {
        return;
    };
    let whole = decode(&path).samples;

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
        .expect("a well-formed file opens");
    let at = Frames(u64::from(BROADCAST.rate));

    assert_eq!(decoder.seek(at).expect("a seek inside the track"), at);

    let from_there = drain(&mut decoder, info.spec);

    let channels = usize::from(BROADCAST.channels);
    let skipped = at.get() as usize * channels;

    assert_eq!(from_there.len(), whole.len() - skipped);

    let apart = drift(&from_there, &whole[skipped..]);

    assert!(
        apart < 1e-6,
        "a seek landed {apart:e} RMS of full scale away from what the whole decode holds there"
    );
}

#[test]
fn a_seek_into_the_first_moments_of_opus_in_matroska_hears_what_decoding_from_the_start_hears() {
    let tree = Tree::new();
    let Some((path, _)) = shaped(
        &tree,
        BROADCAST,
        "broadcast.mka",
        &["-c:a", "libopus", "-b:a", "320k"],
    ) else {
        return;
    };
    let whole = decode(&path).samples;
    let channels = usize::from(BROADCAST.channels);

    for at in [
        Frames::ZERO,
        Frames(4_800),
        Frames(u64::from(BROADCAST.rate) / 4),
    ] {
        let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
            .expect("a well-formed file opens");

        assert!(
            info.priming() > Frames::ZERO,
            "the stream declared no priming"
        );

        decoder
            .seek(Frames(u64::from(BROADCAST.rate)))
            .expect("a seek into the track");

        assert_eq!(decoder.seek(at).expect("a seek back"), at);

        let from_there = drain(&mut decoder, info.spec);

        let skipped = at.get() as usize * channels;

        assert_eq!(
            from_there.len(),
            whole.len() - skipped,
            "a seek to {at} heard another length than the whole decode holds from there"
        );

        let apart = drift(&from_there, &whole[skipped..]);

        assert!(
            apart < 1e-6,
            "a seek to {at} landed {apart:e} RMS of full scale away from what the whole decode holds there"
        );
    }
}

#[test]
fn every_field_written_into_an_opus_file_reads_back_and_the_audio_is_left_alone() {
    let tree = Tree::new();
    let Some((path, _)) = shaped(
        &tree,
        BROADCAST,
        "written.opus",
        &["-c:a", "libopus", "-b:a", "128k"],
    ) else {
        return;
    };
    let before = decode(&path).samples;
    let location = MediaLocation::local(&path);
    let tags = FileTags::default();

    assert!(
        tags.writes(&location),
        "an Opus file was not offered for writing"
    );

    let edits: Vec<TagEdit> = TagField::ALL
        .into_iter()
        .map(|field| TagEdit {
            field,
            value: written_as(field),
        })
        .collect();

    tags.write(
        &location,
        Writing {
            edits: &edits,
            taken: &[],
            picture: None,
            unpictured: false,
            popularity: None,
        },
    )
    .expect("a written Opus file");

    let read = tags
        .read(&location, Picturing::Whether)
        .expect("a readable Opus file")
        .tags;

    for edit in &edits {
        assert_eq!(
            edit.field.read(&read).as_deref(),
            Some(edit.value.as_str()),
            "{} did not read back as it was written",
            edit.field
        );
    }

    assert_eq!(
        decode(&path).samples,
        before,
        "writing the tags moved the audio"
    );
}

fn titled_with(path: &Path, title: &str) {
    let location = MediaLocation::local(path);
    let edits = [TagEdit {
        field: TagField::Title,
        value: title.to_owned(),
    }];

    FileTags::default()
        .write(
            &location,
            Writing {
                edits: &edits,
                taken: &[],
                picture: None,
                unpictured: false,
                popularity: None,
            },
        )
        .expect("a written Ogg file");
}

fn read_by_ffmpeg_without_a_complaint(path: &Path) -> bool {
    Command::new("ffmpeg")
        .args(["-v", "warning", "-err_detect", "crccheck+explode", "-i"])
        .arg(path)
        .args(["-map_metadata:s", "-1", "-f", "null", "-"])
        .output()
        .is_ok_and(|output| {
            if !output.status.success() || !output.stderr.is_empty() {
                eprintln!("{}", String::from_utf8_lossy(&output.stderr));
                return false;
            }
            true
        })
}

#[cfg(unix)]
fn identity_of(path: &Path) -> (u64, u64) {
    let held = fs::metadata(path).expect("the file");
    (held.dev(), held.ino())
}

#[cfg(windows)]
fn identity_of(path: &Path) -> resonate_win32::FileIdentity {
    resonate_win32::file_identity(path).expect("the file's identity")
}

#[test]
fn an_ogg_comment_grown_and_shrunk_keeps_its_audio_and_lands_in_place_once_it_has_room() {
    for (name, codec) in [
        ("rewritten.opus", ["-c:a", "libopus"]),
        ("rewritten.ogg", ["-c:a", "libvorbis"]),
    ] {
        let tree = Tree::new();
        let Some((path, _)) = shaped(&tree, BROADCAST, name, &codec) else {
            return;
        };
        let location = MediaLocation::local(&path);
        let before = decode(&path).samples;
        let long = "Slow Water ".repeat(26);
        let long = long.trim_end();

        titled_with(&path, long);

        assert!(
            read_by_ffmpeg_without_a_complaint(&path),
            "{name} was read with complaints after its comment grew"
        );

        let grown = fs::metadata(&path).expect("the file").len();
        let grown_as = identity_of(&path);

        titled_with(&path, "Slow Water (Live)");

        let shrunk = fs::metadata(&path).expect("the file").len();

        assert_eq!(
            (shrunk, identity_of(&path)),
            (grown, grown_as),
            "{name} did not take a shorter comment into the room it had"
        );
        assert!(
            read_by_ffmpeg_without_a_complaint(&path),
            "{name} was read with complaints after its comment shrank"
        );

        let read = FileTags::default()
            .read(&location, Picturing::Whether)
            .expect("a readable Ogg file")
            .tags;

        assert_eq!(read.title.as_deref(), Some("Slow Water (Live)"));
        assert_eq!(read.album.as_deref(), Some("Low Tide"));
        assert_eq!(decode(&path).samples, before, "{name} had its audio moved");
    }
}

#[test]
fn a_cover_taken_away_is_gone_and_a_cover_written_replaces_the_one_there() {
    let cases: [(&str, &[&str]); 3] = [
        ("covered.m4a", &["-c:a", "aac"]),
        ("covered.mp3", &["-c:a", "libmp3lame"]),
        ("covered.flac", &["-c:a", "flac"]),
    ];
    let first = CoverArt {
        format: ImageFormat::Png,
        bytes: ONE_PIXEL_PNG.to_vec(),
    };
    let mut second = first.clone();

    second.bytes.extend_from_slice(b"another");

    for (name, codec) in cases {
        let tree = Tree::new();
        let Some((path, _)) = shaped(&tree, CD, name, codec) else {
            return;
        };
        let location = MediaLocation::local(&path);
        let tags = FileTags::default();

        let pictured = |picture: Option<&CoverArt>, unpictured: bool| {
            tags.write(
                &location,
                Writing {
                    edits: &[],
                    taken: &[],
                    picture,
                    unpictured,
                    popularity: None,
                },
            )
            .expect("a file whose picture was written");
        };
        let read = || {
            tags.read(&location, Picturing::Copied)
                .expect("a readable file")
                .picture
                .into_copied()
        };

        pictured(Some(&first), false);
        pictured(Some(&second), false);

        assert_eq!(read(), Some(second.clone()), "{name}");

        pictured(None, true);

        assert_eq!(read(), None, "{name} kept a cover taken away");
    }
}

fn read_back_from_an_ape_tag(read: &TagSet, edits: &[TagEdit]) {
    for edit in edits {
        assert_eq!(
            edit.field.read(read).as_deref(),
            Some(edit.value.as_str()),
            "{} did not read back as an APE tag holds it",
            edit.field
        );
    }
}

fn written_as(field: TagField) -> String {
    match field {
        TagField::TrackNumber | TagField::TrackTotal => "6".to_owned(),
        TagField::DiscNumber | TagField::DiscTotal | TagField::Compilation => "1".to_owned(),
        TagField::BeatsPerMinute => "120".to_owned(),
        TagField::ReplayGainTrackGain => "-6.50 dB".to_owned(),
        TagField::ReplayGainAlbumGain => "-7.25 dB".to_owned(),
        TagField::ReplayGainTrackPeak => "0.988547".to_owned(),
        TagField::ReplayGainAlbumPeak => "0.999969".to_owned(),
        _ => format!("{field}"),
    }
}

fn rated_as(popularity: Popularity) -> Writing<'static> {
    Writing {
        edits: &[],
        taken: &[],
        picture: None,
        unpictured: false,
        popularity: Some(popularity),
    }
}

fn counted_and_favoured_through(path: &Path) {
    let name = path.display();
    let before = decode(path).samples;
    let location = MediaLocation::local(path);
    let tags = FileTags::default();

    assert!(tags.writes(&location), "{name} was not offered for writing");

    let favoured = Popularity {
        favourite: true,
        plays: 5,
    };

    tags.write(&location, rated_as(favoured))
        .expect("a favoured file");

    assert_eq!(
        tags.rated(&location).expect("a readable file"),
        Rated::Favourite { plays: Some(5) },
        "{name}"
    );

    let heard = Popularity {
        favourite: false,
        plays: 6,
    };

    tags.write(&location, rated_as(heard))
        .expect("a counted file");

    let held = tags.rated(&location).expect("a readable file");

    assert_eq!(held, Rated::Unrated { plays: Some(6) }, "{name}");
    assert!(!held.differs_from(heard), "{name} did not read back");
    assert_eq!(
        decode(path).samples,
        before,
        "counting the plays of {name} moved the audio"
    );
}

#[test]
fn a_play_count_and_a_favourite_read_back_out_of_every_tag_this_build_writes() {
    for (name, codec) in [
        ("counted.mp3", &["-c:a", "libmp3lame"][..]),
        ("counted.m4a", &["-c:a", "aac", "-b:a", "128k"][..]),
        ("counted.ogg", &["-c:a", "libvorbis"][..]),
        ("counted.opus", &["-c:a", "libopus", "-b:a", "128k"][..]),
        ("counted.wv", &["-c:a", "wavpack"][..]),
    ] {
        let tree = Tree::new();
        let Some((path, _)) = fixture(&tree, name, codec) else {
            continue;
        };

        counted_and_favoured_through(&path);
    }
}

#[test]
fn a_favourite_reaches_a_monkeys_audio_file_as_its_ape_tag_says_one() {
    if !monkeys() {
        passed_over!("no mac to build the fixture");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("source.wav");

    wav(&source, CD, &tone(CD));

    let target = tree.at("counted.ape");

    assert!(
        monkeyed(&source, &target, "-c2000"),
        "mac would not write it"
    );

    counted_and_favoured_through(&target);
}

const FMPS_RATING: &str = "FMPS_RATING";
const FRACTIONAL_RATING: &str = "0.6";

fn rated_fractionally(path: &Path) {
    let mut tag = ApeTag::new();

    tag.insert(
        ApeItem::new(
            FMPS_RATING.to_owned(),
            ItemValue::Text(FRACTIONAL_RATING.to_owned()),
        )
        .expect("a rating item"),
    );
    tag.save_to_path(path, WriteOptions::default())
        .expect("a rating another player gave");
}

fn ape_rating(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).expect("a readable file");

    let options = ParseOptions::new().read_properties(false);
    let tag = match path.extension().and_then(|extension| extension.to_str()) {
        Some("wv") => WavPackFile::read_from(&mut file, options)
            .expect("a WavPack file")
            .ape()
            .cloned(),
        _ => ApeFile::read_from(&mut file, options)
            .expect("a Monkey's Audio file")
            .ape()
            .cloned(),
    };
    tag?.get(FMPS_RATING).and_then(|item| match item.value() {
        ItemValue::Text(text) => Some(text.clone()),
        _ => None,
    })
}

fn a_fractional_rating_outlasts_a_count_through(path: &Path) {
    let name = path.display();
    let location = MediaLocation::local(path);
    let tags = FileTags::default();

    rated_fractionally(path);

    let counted = Popularity {
        favourite: false,
        plays: 4,
    };

    tags.write(&location, rated_as(counted))
        .expect("a counted file");

    assert_eq!(
        ape_rating(path).as_deref(),
        Some(FRACTIONAL_RATING),
        "{name}"
    );
    assert_eq!(
        tags.rated(&location).expect("a readable file"),
        Rated::Unrated { plays: Some(4) },
        "{name}"
    );

    let favoured = Popularity {
        favourite: true,
        plays: 5,
    };

    tags.write(&location, rated_as(favoured))
        .expect("a favoured file");

    assert_eq!(ape_rating(path).as_deref(), Some("1.0"), "{name}");
    assert_eq!(
        tags.rated(&location).expect("a readable file"),
        Rated::Favourite { plays: Some(5) },
        "{name}"
    );

    let unfavoured = Popularity {
        favourite: false,
        plays: 6,
    };

    tags.write(&location, rated_as(unfavoured))
        .expect("an unfavoured file");

    assert_eq!(ape_rating(path), None, "{name}");
    assert_eq!(
        tags.rated(&location).expect("a readable file"),
        Rated::Unrated { plays: Some(6) },
        "{name}"
    );
}

#[test]
fn a_wavpack_files_fractional_rating_outlasts_a_count_and_still_takes_a_favourite() {
    let tree = Tree::new();
    let Some((path, _)) = fixture(&tree, "fractional.wv", &["-c:a", "wavpack"]) else {
        return;
    };

    a_fractional_rating_outlasts_a_count_through(&path);
}

#[test]
fn a_monkeys_audio_files_fractional_rating_outlasts_a_count_and_still_takes_a_favourite() {
    if !monkeys() {
        passed_over!("no mac to build the fixture");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("source.wav");

    wav(&source, CD, &tone(CD));

    let target = tree.at("fractional.ape");

    assert!(
        monkeyed(&source, &target, "-c2000"),
        "mac would not write it"
    );

    a_fractional_rating_outlasts_a_count_through(&target);
}

#[test]
fn a_seek_landing_ahead_of_the_music_does_not_hear_the_priming() {
    let lanes = usize::from(CHANNELS);

    for (name, codec) in [
        ("primed.mp3", &["-c:a", "libmp3lame"][..]),
        ("primed.ogg", &["-c:a", "libvorbis"][..]),
        ("primed.opus", &["-c:a", "libopus"][..]),
    ] {
        let tree = Tree::new();
        let Some((path, _)) = fixture(&tree, name, codec) else {
            return;
        };
        let whole = decode(&path).samples;

        for at in [Frames::ZERO, Frames(1_000)] {
            let (mut decoder, info) =
                Decoder::open(&Sources::local(), &MediaLocation::local(&path))
                    .expect("a well-formed file opens");

            assert!(info.priming() > Frames::ZERO, "{name} declared no priming");

            decoder
                .seek(Frames(u64::from(RATE)))
                .expect("a seek into the track");

            assert_eq!(decoder.seek(at).expect("a seek back"), at);

            let from_there = drain(&mut decoder, info.spec);

            let skipped = at.get() as usize * lanes;

            assert_eq!(from_there.len(), whole.len() - skipped);

            let apart = drift(&from_there, &whole[skipped..]);

            assert!(
                apart < 0.01,
                "a seek to {at} in {name} landed {apart:e} RMS of full scale away from the whole decode"
            );
        }
    }
}

const WIDEST: Shape = Shape {
    rate: 48_000,
    channels: 2,
    bits: 32,
};

const WIDEST_ALONE: Shape = Shape {
    rate: 48_000,
    channels: 1,
    bits: 32,
};

const LONE: Shape = Shape {
    rate: 44_100,
    channels: 1,
    bits: 16,
};

const IEEE_FLOAT: u16 = 3;
const FLOAT_BYTES: u16 = 4;

fn wavpack() -> bool {
    tool("wavpack", "--version")
}

fn packed(source: &Path, target: &Path, modes: &[&str]) -> bool {
    Command::new("wavpack")
        .args(["-q", "-y"])
        .args(modes)
        .arg(source)
        .arg("-o")
        .arg(target)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
        && target.exists()
}

fn float_wav(path: &Path, rate: u32, channels: u16, samples: &[f32]) {
    let align = channels * FLOAT_BYTES;
    let mut fmt = Vec::new();

    fmt.extend_from_slice(&IEEE_FLOAT.to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&rate.to_le_bytes());
    fmt.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    fmt.extend_from_slice(&align.to_le_bytes());
    fmt.extend_from_slice(&(FLOAT_BYTES * 8).to_le_bytes());

    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let mut body = b"WAVE".to_vec();

    chunk(&mut body, b"fmt ", &fmt);
    chunk(&mut body, b"data", &data);

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    fs::write(path, file).expect("a writable temporary file");
}

fn awkward_floats(frames: usize) -> Vec<f32> {
    let mut samples = Vec::with_capacity(frames * 2);
    let mut state = 0x2545_f491_u32;

    for frame in 0..frames {
        for _ in 0..2 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;

            let sample = match frame % 9 {
                0 => 0.0,
                1 => -0.0,
                2 => f32::from_bits(state & 0x007f_ffff),
                3 => f32::from_bits((state & 0x807f_ffff) | 0x0d00_0000),
                4 => 1.0,
                5 => -1.5,

                _ => {
                    let time = frame as f32 / 48_000.0;
                    0.8 * (std::f32::consts::TAU * 440.0 * time).sin()
                        * f32::from_bits((state >> 9) | 0x3f80_0000)
                        / 2.0
                }
            };

            samples.push(sample);
        }
    }
    samples
}

fn drain_floats(decoder: &mut Decoder, spec: StreamSpec) -> Vec<u32> {
    decoder.set_output_format(SampleFormat::F32);

    let mut block = AudioBuffer::empty(spec);
    let mut samples = Vec::new();

    while decoder.next_block(&mut block).expect("a clean decode") == DecodeStatus::Decoded {
        match block.data() {
            resonate_core::SampleData::F32(store) => {
                samples.extend(store.iter().map(|sample| sample.to_bits()));
            }

            other => panic!("the decoder ignored the requested output format: {other:?}"),
        }
    }
    samples
}

#[test]
fn wavpack_decodes_every_depth_and_layout_to_exactly_what_went_in() {
    if !wavpack() {
        passed_over!("no wavpack to build the fixtures");
        return;
    }

    let cases: [(&str, Shape, ChannelLayout, &[&str]); 6] = [
        ("cd.wv", CD, ChannelLayout::Stereo, &[]),
        ("cd.hh.wv", CD, ChannelLayout::Stereo, &["-hh", "-x6"]),
        ("studio.wv", STUDIO, ChannelLayout::Stereo, &["-f"]),
        ("widest.wv", WIDEST, ChannelLayout::Stereo, &["-h"]),
        ("surround.wv", SURROUND, ChannelLayout::Surround51, &[]),
        ("lone.wv", LONE, ChannelLayout::Mono, &["-x3"]),
    ];

    for (name, shape, layout, modes) in cases {
        let tree = Tree::new();
        let samples = tone(shape);
        let source = tree.at("source.wav");

        wav(&source, shape, &samples);

        let target = tree.at(name);

        assert!(
            packed(&source, &target, modes),
            "wavpack would not write {name}"
        );

        let report = probe_stream(&Sources::local(), &MediaLocation::local(&target))
            .expect("a WavPack file probes");

        assert_eq!(
            Container::from_id(report.info.container),
            Container::WavPack
        );
        assert_eq!(Codec::from_id(report.info.codec), Codec::WavPack);

        let decoded = decode(&target);

        assert_eq!(
            decoded.spec.rate.hz(),
            shape.rate,
            "{name} changed its rate"
        );
        assert_eq!(decoded.spec.channels, layout, "{name} changed its layout");

        let wanted = widened(&samples, shape.bits);

        assert_eq!(
            decoded.samples.len(),
            wanted.len(),
            "{name} changed its length"
        );
        assert_eq!(
            first_apart(&decoded.samples, &wanted),
            None,
            "{name} is lossless and did not round-trip"
        );
    }
}

#[test]
fn a_floating_wavpack_decodes_to_every_bit_that_went_in() {
    if !wavpack() {
        passed_over!("no wavpack to build the fixtures");
        return;
    }

    let tree = Tree::new();
    let samples = awkward_floats(48_000);
    let source = tree.at("floats.wav");

    float_wav(&source, 48_000, 2, &samples);

    for modes in [&[][..], &["-hh", "-x4"][..]] {
        let target = tree.at("floats.wv");

        assert!(
            packed(&source, &target, modes),
            "wavpack would not write floats"
        );

        let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&target))
            .expect("a floating WavPack file opens");

        assert_eq!(info.spec.format, SampleFormat::F32);

        let decoded = drain_floats(&mut decoder, info.spec);

        let wanted: Vec<u32> = samples.iter().map(|sample| sample.to_bits()).collect();

        assert_eq!(decoded.len(), wanted.len());
        assert_eq!(
            first_apart(&decoded, &wanted),
            None,
            "a floating WavPack under {modes:?} did not decode to the bits that went in"
        );
    }
}

#[test]
fn a_hybrid_wavpack_decodes_to_what_the_reference_decoder_makes_of_it() {
    if !wavpack() || !tool("wvunpack", "--version") {
        passed_over!("no wavpack and wvunpack to build the fixture");
        return;
    }

    let tree = Tree::new();
    let samples = tone(CD);
    let source = tree.at("source.wav");

    wav(&source, CD, &samples);

    let target = tree.at("hybrid.wv");

    assert!(
        packed(&source, &target, &["-b256"]),
        "wavpack would not write a hybrid file"
    );

    let unpacked = tree.at("unpacked.wav");

    assert!(
        ran(
            "wvunpack",
            &[
                "-q",
                "-y",
                target.to_str().expect("a UTF-8 path"),
                "-o",
                unpacked.to_str().expect("a UTF-8 path"),
            ]
        ),
        "wvunpack would not decode the hybrid file"
    );

    assert_eq!(
        decode(&target).samples,
        decode(&unpacked).samples,
        "a hybrid WavPack decoded to something the reference decoder does not"
    );

    let report = probe_stream(&Sources::local(), &MediaLocation::local(&target))
        .expect("a hybrid WavPack probes");

    assert_eq!(Codec::from_id(report.info.codec), Codec::WavPackHybrid);
    assert!(!Codec::from_id(report.info.codec).is_lossless());
}

#[test]
fn a_hybrid_wavpack_in_matroska_is_billed_as_hybrid_and_a_lossless_one_is_not() {
    if !wavpack() || !ffmpeg() {
        passed_over!("no wavpack and ffmpeg to build the fixture");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("source.wav");

    wav(&source, CD, &tone(CD));

    for (name, modes, billed) in [
        ("hybrid", &["-b256"][..], Codec::WavPackHybrid),
        ("lossless", &[][..], Codec::WavPack),
    ] {
        let native = tree.at(&format!("{name}.wv"));

        assert!(
            packed(&source, &native, modes),
            "wavpack would not write the {name} file"
        );

        let wrapped = tree.at(&format!("{name}.mka"));

        assert!(
            ran(
                "ffmpeg",
                &[
                    "-loglevel",
                    "error",
                    "-y",
                    "-i",
                    native.to_str().expect("a UTF-8 path"),
                    "-c:a",
                    "copy",
                    wrapped.to_str().expect("a UTF-8 path"),
                ]
            ),
            "ffmpeg would not put the {name} WavPack into Matroska"
        );

        let report = probe_stream(&Sources::local(), &MediaLocation::local(&wrapped))
            .expect("a WavPack in Matroska probes");

        assert_eq!(Codec::from_id(report.info.codec), billed, "{name}");
        assert_eq!(
            decode(&wrapped).samples,
            decode(&native).samples,
            "a {name} WavPack in Matroska decoded to something the native stream does not"
        );
    }
}

#[test]
fn a_wavpack_carries_its_ape_tags_into_the_set_and_seeks_where_asked() {
    if !wavpack() {
        passed_over!("no wavpack to build the fixture");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("source.wav");

    wav(&source, CD, &tone(CD));

    let target = tree.at("tagged.wv");

    assert!(
        packed(
            &source,
            &target,
            &[
                "-w",
                "Title=Slow Water",
                "-w",
                "Artist=Example Band",
                "-w",
                "Album=Low Tide",
                "-w",
                "Album Artist=Example Band",
                "-w",
                "Track=2/6",
                "-w",
                "Year=1971",
            ]
        ),
        "wavpack would not write a tagged file"
    );

    let report = probe_stream(&Sources::local(), &MediaLocation::local(&target))
        .expect("a tagged WavPack probes");
    let tags = &report.info.tags;

    assert_eq!(tags.title.as_deref(), Some("Slow Water"));
    assert_eq!(tags.artist.as_deref(), Some("Example Band"));
    assert_eq!(tags.album.as_deref(), Some("Low Tide"));
    assert_eq!(tags.album_artist.as_deref(), Some("Example Band"));
    assert_eq!(tags.track_number, Some(2));
    assert_eq!(tags.date.as_deref(), Some("1971"));

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&target))
        .expect("a tagged WavPack opens");

    assert!(info.is_seekable);

    let whole = decode(&target).samples;
    let lanes = usize::from(CHANNELS);

    for target in [
        Frames(u64::from(RATE)),
        Frames(u64::from(RATE) / 3),
        Frames(0),
    ] {
        let landed = decoder.seek(target).expect("a seekable stream seeks");

        assert_eq!(landed, target, "seek to {target} landed on {landed}");

        let from_there = drain(&mut decoder, info.spec);
        let skipped = target.get() as usize * lanes;

        assert_eq!(
            from_there,
            whole[skipped..],
            "a seek to {target} heard another stream"
        );
    }
}

#[test]
fn every_field_written_into_a_wavpack_file_reads_back_and_the_audio_is_left_alone() {
    if !wavpack() {
        passed_over!("no wavpack to build the fixture");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("source.wav");

    wav(&source, CD, &tone(CD));

    let path = tree.at("written.wv");

    assert!(
        packed(&source, &path, &[]),
        "wavpack would not write the fixture"
    );

    let before = decode(&path).samples;
    let location = MediaLocation::local(&path);
    let tags = FileTags::default();

    assert!(
        tags.writes(&location),
        "a WavPack file was not offered for writing"
    );

    let edits: Vec<TagEdit> = TagField::ALL
        .into_iter()
        .map(|field| TagEdit {
            field,
            value: written_as(field),
        })
        .collect();

    tags.write(
        &location,
        Writing {
            edits: &edits,
            taken: &[],
            picture: None,
            unpictured: false,
            popularity: None,
        },
    )
    .expect("a written WavPack file");

    let read = tags
        .read(&location, Picturing::Whether)
        .expect("a readable WavPack file")
        .tags;

    read_back_from_an_ape_tag(&read, &edits);

    assert_eq!(
        decode(&path).samples,
        before,
        "writing the tags moved the audio"
    );
}

fn first_apart<T: PartialEq>(decoded: &[T], wanted: &[T]) -> Option<usize> {
    decoded
        .iter()
        .zip(wanted)
        .position(|(held, sent)| held != sent)
}

fn monkeys() -> bool {
    Command::new("mac")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn monkeyed(source: &Path, target: &Path, level: &str) -> bool {
    ran(
        "mac",
        &[
            source.to_str().expect("a UTF-8 path"),
            target.to_str().expect("a UTF-8 path"),
            level,
        ],
    ) && target.exists()
}

#[test]
fn monkeys_audio_decodes_every_depth_and_layout_to_exactly_what_went_in() {
    if !monkeys() {
        passed_over!("no mac to build the fixtures");
        return;
    }

    let cases: [(&str, Shape, ChannelLayout, &str); 6] = [
        ("cd.ape", CD, ChannelLayout::Stereo, "-c2000"),
        ("cd.insane.ape", CD, ChannelLayout::Stereo, "-c5000"),
        ("studio.ape", STUDIO, ChannelLayout::Stereo, "-c1000"),
        ("widest.ape", WIDEST_ALONE, ChannelLayout::Mono, "-c3000"),
        (
            "surround.ape",
            SURROUND,
            ChannelLayout::Surround51,
            "-c4000",
        ),
        ("lone.ape", LONE, ChannelLayout::Mono, "-c2000"),
    ];

    for (name, shape, layout, level) in cases {
        let tree = Tree::new();
        let samples = tone(shape);
        let source = tree.at("source.wav");

        wav(&source, shape, &samples);

        let target = tree.at(name);

        assert!(
            monkeyed(&source, &target, level),
            "mac would not write {name}"
        );

        let report = probe_stream(&Sources::local(), &MediaLocation::local(&target))
            .expect("a Monkey's Audio file probes");

        assert_eq!(
            Container::from_id(report.info.container),
            Container::MonkeysAudio
        );
        assert_eq!(Codec::from_id(report.info.codec), Codec::MonkeysAudio);

        let decoded = decode(&target);

        assert_eq!(
            decoded.spec.rate.hz(),
            shape.rate,
            "{name} changed its rate"
        );
        assert_eq!(decoded.spec.channels, layout, "{name} changed its layout");

        let wanted = widened(&samples, shape.bits);

        assert_eq!(
            decoded.samples.len(),
            wanted.len(),
            "{name} changed its length"
        );
        assert_eq!(
            first_apart(&decoded.samples, &wanted),
            None,
            "{name} is lossless and did not round-trip"
        );
    }
}

#[test]
fn a_floating_monkeys_audio_decodes_to_every_bit_that_went_in() {
    if !monkeys() {
        passed_over!("no mac to build the fixture");
        return;
    }

    let tree = Tree::new();
    let frames = 96_000;
    let samples: Vec<f32> = (0..frames)
        .map(|frame| {
            let time = frame as f32 / 48_000.0;
            let fading = (-(frame as f32) / 3_000.0).exp();
            if frame % 997 == 0 {
                -0.0
            } else {
                0.8 * (std::f32::consts::TAU * 440.0 * time).sin() * fading
            }
        })
        .collect();
    let source = tree.at("floats.wav");

    float_wav(&source, 48_000, 1, &samples);

    let target = tree.at("floats.ape");

    assert!(
        monkeyed(&source, &target, "-c3000"),
        "mac would not write floats"
    );

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&target))
        .expect("a floating Monkey's Audio file opens");

    assert_eq!(info.spec.format, SampleFormat::F32);

    let decoded = drain_floats(&mut decoder, info.spec);
    let wanted: Vec<u32> = samples.iter().map(|sample| sample.to_bits()).collect();

    assert_eq!(decoded.len(), wanted.len());
    assert_eq!(
        first_apart(&decoded, &wanted),
        None,
        "a floating Monkey's Audio lost bits"
    );
}

#[test]
fn a_32_bit_stereo_monkeys_audio_is_refused_rather_than_heard_wrong() {
    if !monkeys() {
        passed_over!("no mac to build the fixture");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("source.wav");

    wav(&source, WIDEST, &tone(WIDEST));

    let target = tree.at("widest.ape");

    assert!(
        monkeyed(&source, &target, "-c2000"),
        "mac would not write the fixture"
    );

    assert!(
        probe(&Sources::local(), &MediaLocation::local(&target)).is_ok(),
        "a 32-bit stereo file did not even probe"
    );
    assert!(matches!(
        Decoder::open(&Sources::local(), &MediaLocation::local(&target)),
        Err(resonate_codec::Error::NoDecoder { .. })
    ));
}

#[test]
fn a_monkeys_audio_made_from_an_aiff_decodes_to_the_same_samples() {
    if !monkeys() || !ffmpeg() {
        passed_over!("no mac and ffmpeg to build the fixture");
        return;
    }

    let tree = Tree::new();
    let samples = tone(STUDIO);
    let source = tree.at("source.wav");

    wav(&source, STUDIO, &samples);

    let aiff = tree.at("source.aiff");

    assert!(
        encode(&source, &aiff, &["-c:a", "pcm_s24be"]),
        "ffmpeg would not write an AIFF"
    );

    let target = tree.at("from-aiff.ape");

    assert!(
        monkeyed(&aiff, &target, "-c2000"),
        "mac would not take an AIFF"
    );

    assert_eq!(decode(&target).samples, widened(&samples, STUDIO.bits));
}

#[test]
fn a_monkeys_audio_takes_its_tags_and_seeks_where_asked() {
    if !monkeys() {
        passed_over!("no mac to build the fixture");
        return;
    }

    let tree = Tree::new();
    let source = tree.at("source.wav");

    wav(&source, CD, &tone(CD));

    let path = tree.at("written.ape");

    assert!(
        monkeyed(&source, &path, "-c2000"),
        "mac would not write the fixture"
    );

    let before = decode(&path).samples;
    let location = MediaLocation::local(&path);
    let tags = FileTags::default();

    assert!(
        tags.writes(&location),
        "a Monkey's Audio file was not offered for writing"
    );

    let edits: Vec<TagEdit> = TagField::ALL
        .into_iter()
        .map(|field| TagEdit {
            field,
            value: written_as(field),
        })
        .collect();

    tags.write(
        &location,
        Writing {
            edits: &edits,
            taken: &[],
            picture: None,
            unpictured: false,
            popularity: None,
        },
    )
    .expect("a written Monkey's Audio file");

    let read = tags
        .read(&location, Picturing::Whether)
        .expect("a readable Monkey's Audio file")
        .tags;

    read_back_from_an_ape_tag(&read, &edits);

    assert_eq!(
        decode(&path).samples,
        before,
        "writing the tags moved the audio"
    );

    let (mut decoder, info) =
        Decoder::open(&Sources::local(), &location).expect("a tagged Monkey's Audio opens");

    assert!(info.is_seekable);

    let lanes = usize::from(CHANNELS);

    for target in [
        Frames(u64::from(RATE) * 2),
        Frames(u64::from(RATE) / 3),
        Frames(0),
    ] {
        let landed = decoder.seek(target).expect("a seekable stream seeks");

        assert_eq!(landed, target, "seek to {target} landed on {landed}");

        let from_there = drain(&mut decoder, info.spec);
        let skipped = target.get() as usize * lanes;

        assert_eq!(
            from_there,
            before[skipped..],
            "a seek to {target} heard another stream"
        );
    }
}

#[test]
fn an_adpcm_wave_opens_and_is_billed_as_the_lossy_codec_it_is() {
    for (name, codec) in [("ima.wav", "adpcm_ima_wav"), ("ms.wav", "adpcm_ms")] {
        let tree = Tree::new();
        let Some((path, samples)) = fixture(&tree, name, &["-c:a", codec]) else {
            return;
        };

        let info =
            probe(&Sources::local(), &MediaLocation::local(&path)).expect("an ADPCM WAVE probes");

        assert_eq!(Codec::from_id(info.codec), Codec::Adpcm, "{name}");
        assert!(!Codec::from_id(info.codec).is_lossless());

        let decoded = decode(&path);

        assert!(
            decoded.samples.len().abs_diff(samples.len()) < samples.len() / 10,
            "{name} decoded to {} samples where {} went in",
            decoded.samples.len(),
            samples.len()
        );
    }
}

const LINK_SECONDS: u32 = 1;
const A_TONE_AT_THE_LEAST: f32 = 0.05;

#[derive(Clone, Copy)]
struct Link {
    rate: SampleRate,
    layout: ChannelLayout,
    hertz: u32,
}

impl Link {
    const fn frames(self) -> u64 {
        self.rate.hz() as u64 * LINK_SECONDS as u64
    }
}

const MONO_AT_CD_RATE: Link = Link {
    rate: SampleRate::HZ_44100,
    layout: ChannelLayout::Mono,
    hertz: 440,
};

const STEREO_AT_DAT_RATE: Link = Link {
    rate: SampleRate::HZ_48000,
    layout: ChannelLayout::Stereo,
    hertz: 660,
};

const STEREO_AT_CD_RATE: Link = Link {
    rate: SampleRate::HZ_44100,
    layout: ChannelLayout::Stereo,
    hertz: 660,
};

const VORBIS_IN_OGG: [&str; 4] = ["-c:a", "libvorbis", "-f", "ogg"];
const BARE_MP3: [&str; 10] = [
    "-c:a",
    "libmp3lame",
    "-b:a",
    "128k",
    "-write_xing",
    "0",
    "-id3v2_version",
    "0",
    "-f",
    "mp3",
];

fn joined(tree: &Tree, name: &str, links: &[Link], codec: &[&str]) -> Option<PathBuf> {
    let coded: Vec<_> = links.iter().map(|link| (*link, codec)).collect();
    joined_coded(tree, name, &coded)
}

fn joined_coded(tree: &Tree, name: &str, links: &[(Link, &[&str])]) -> Option<PathBuf> {
    if !ffmpeg() {
        passed_over!("no ffmpeg to build {name}");
        return None;
    }

    let mut whole = Vec::new();

    for (index, (link, codec)) in links.iter().enumerate() {
        let part = tree.at(&format!("{index}-{name}"));
        let tone = format!(
            "sine=frequency={}:sample_rate={}:duration={LINK_SECONDS}",
            link.hertz,
            link.rate.hz()
        );
        let channels = link.layout.count().get().to_string();

        let made = Command::new("ffmpeg")
            .args([
                "-y", "-v", "error", "-f", "lavfi", "-i", &tone, "-ac", &channels,
            ])
            .args(*codec)
            .arg(&part)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        let Some(bytes) = made.then(|| fs::read(&part).ok()).flatten() else {
            passed_over!("ffmpeg would not encode a link of {name}");
            return None;
        };

        whole.extend_from_slice(&bytes);
    }

    let path = tree.at(name);

    fs::write(&path, whole).expect("a writable fixture");
    Some(path)
}

struct Run {
    spec: StreamSpec,
    samples: Vec<f32>,
}

impl Run {
    fn frames(&self) -> u64 {
        (self.samples.len() / usize::from(self.spec.channel_count().get())) as u64
    }
}

fn runs_of(decoder: &mut Decoder, spec: StreamSpec) -> Vec<Run> {
    decoder.set_output_format(SampleFormat::F32);

    let mut block = AudioBuffer::empty(spec);
    let mut runs = vec![Run {
        spec: decoder.sounding(),
        samples: Vec::new(),
    }];
    loop {
        match decoder.next_block(&mut block).expect("a clean decode") {
            DecodeStatus::Decoded => {
                let resonate_core::SampleData::F32(samples) = block.data() else {
                    panic!("the decoder ignored the requested output format");
                };
                let run = runs.last_mut().expect("a run is always open");

                assert_eq!(block.spec().channels, run.spec.channels);

                run.samples.extend_from_slice(samples);
            }

            DecodeStatus::Reformatted(spec) => runs.push(Run {
                spec,
                samples: Vec::new(),
            }),
            DecodeStatus::EndOfStream => return runs,
        }
    }
}

fn loudness(samples: &[f32]) -> f32 {
    let sum: f32 = samples.iter().map(|sample| sample * sample).sum();
    (sum / samples.len().max(1) as f32).sqrt()
}

fn followed(path: &Path) -> (Decoder, resonate_codec::MediaInfo) {
    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(path))
        .expect("a well-formed file opens");

    decoder.follow_format_changes();
    (decoder, info)
}

#[test]
fn a_chained_ogg_plays_every_link_at_its_own_rate_and_lasts_as_long_as_all_of_them() {
    let tree = Tree::new();
    let links = [MONO_AT_CD_RATE, STEREO_AT_DAT_RATE];

    let Some(path) = joined(&tree, "chained.ogg", &links, &VORBIS_IN_OGG) else {
        return;
    };

    let (mut decoder, info) = followed(&path);

    let runs = runs_of(&mut decoder, info.spec);

    let shapes: Vec<_> = runs
        .iter()
        .map(|run| (run.spec.rate, run.spec.channels, run.frames()))
        .collect();

    assert_eq!(
        shapes,
        links
            .iter()
            .map(|link| (link.rate, link.layout, link.frames()))
            .collect::<Vec<_>>()
    );
    assert!(
        runs.iter()
            .all(|run| loudness(&run.samples) > A_TONE_AT_THE_LEAST)
    );
    assert_eq!(info.spec.rate, SampleRate::HZ_44100);
    assert_eq!(info.duration, Some(Frames(2 * MONO_AT_CD_RATE.frames())));
    assert_eq!(decoder.position(), Frames(2 * MONO_AT_CD_RATE.frames()));
}

#[test]
fn a_reader_that_does_not_follow_a_change_is_told_where_the_stream_turns() {
    let tree = Tree::new();
    let links = [MONO_AT_CD_RATE, STEREO_AT_DAT_RATE];

    let Some(path) = joined(&tree, "chained.ogg", &links, &VORBIS_IN_OGG) else {
        return;
    };

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
        .expect("a chained ogg opens");
    let mut block = AudioBuffer::empty(info.spec);

    let turned = loop {
        match decoder.next_block(&mut block) {
            Ok(DecodeStatus::Decoded) => {}
            Ok(status) => panic!("the stream ran to {status:?} without turning"),
            Err(error) => break error,
        }
    };

    assert!(matches!(
        turned,
        resonate_codec::Error::FormatChanged { from, to, .. }
            if from.rate == SampleRate::HZ_44100
                && from.channels == ChannelLayout::Mono
                && to.rate == SampleRate::HZ_48000
                && to.channels == ChannelLayout::Stereo
    ));
    assert_eq!(decoder.position(), Frames(MONO_AT_CD_RATE.frames()));
}

#[test]
fn a_seek_into_a_later_link_lands_there_and_a_seek_back_rewinds_to_the_first() {
    let tree = Tree::new();
    let links = [MONO_AT_CD_RATE, STEREO_AT_DAT_RATE];

    let Some(path) = joined(&tree, "chained.ogg", &links, &VORBIS_IN_OGG) else {
        return;
    };
    let (mut decoder, info) = followed(&path);

    decoder.set_output_format(SampleFormat::F32);

    let mut block = AudioBuffer::empty(info.spec);
    let into_the_second = Frames(MONO_AT_CD_RATE.frames() * 3 / 2);
    let into_the_first = Frames(MONO_AT_CD_RATE.frames() / 2);

    let landed = decoder
        .seek(into_the_second)
        .expect("a chained ogg seeks forward");
    let turned = decoder
        .next_block(&mut block)
        .expect("a decode after the seek");
    let heard = decoder
        .next_block(&mut block)
        .expect("a decode after the turn");

    assert_eq!(landed, into_the_second);
    assert_eq!(
        turned,
        DecodeStatus::Reformatted(StreamSpec {
            format: info.spec.format,
            ..StreamSpec::new(
                SampleRate::HZ_48000,
                ChannelLayout::Stereo,
                info.spec.format
            )
        })
    );
    assert_eq!(heard, DecodeStatus::Decoded);
    assert_eq!(block.spec().channels, ChannelLayout::Stereo);

    let landed = decoder
        .seek(into_the_first)
        .expect("a chained ogg seeks back");
    let turned = decoder
        .next_block(&mut block)
        .expect("a decode after the seek back");
    let heard = decoder
        .next_block(&mut block)
        .expect("a decode after the turn back");

    assert_eq!(landed, into_the_first);
    assert_eq!(
        turned,
        DecodeStatus::Reformatted(StreamSpec::new(
            SampleRate::HZ_44100,
            ChannelLayout::Mono,
            info.spec.format
        ))
    );
    assert_eq!(heard, DecodeStatus::Decoded);
    assert_eq!(
        decoder.position(),
        into_the_first.saturating_add(Frames(block.frames() as u64))
    );

    let rest = runs_of(&mut decoder, info.spec);

    assert_eq!(
        rest.iter().map(|run| run.spec.channels).collect::<Vec<_>>(),
        [ChannelLayout::Mono, ChannelLayout::Stereo]
    );
    assert_eq!(decoder.position(), Frames(2 * MONO_AT_CD_RATE.frames()));
}

const OPUS_IN_OGG: [&str; 6] = ["-c:a", "libopus", "-b:a", "320k", "-f", "ogg"];

const STEREO_A_FIFTH_UP: Link = Link {
    hertz: 990,
    ..STEREO_AT_DAT_RATE
};

#[test]
fn a_seek_into_a_later_link_of_a_chained_opus_hears_what_decoding_through_hears_there() {
    let tree = Tree::new();
    let links = [STEREO_AT_DAT_RATE, STEREO_A_FIFTH_UP];

    let Some(path) = joined(&tree, "chained.opus", &links, &OPUS_IN_OGG) else {
        return;
    };
    let whole = decode(&path).samples;

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
        .expect("a chained ogg opus opens");
    let at = Frames(STEREO_AT_DAT_RATE.frames() + STEREO_A_FIFTH_UP.frames() / 2);

    assert_eq!(decoder.seek(at).expect("a seek into the second link"), at);

    let from_there = drain(&mut decoder, info.spec);

    let skipped = at.get() as usize * usize::from(info.spec.channel_count().get());

    assert_eq!(from_there.len(), whole.len() - skipped);

    let apart = drift(&from_there, &whole[skipped..]);

    assert!(
        apart < 1e-6,
        "a seek into the second link landed {apart:e} RMS of full scale away from what decoding through holds there"
    );
}

const OPUS_IN_OGG_STARTING_AFTER_ZERO: [&str; 8] = [
    "-c:a",
    "libopus",
    "-b:a",
    "320k",
    "-output_ts_offset",
    "0.0005",
    "-f",
    "ogg",
];

const VORBIS_IN_OGG_STARTING_AFTER_ZERO: [&str; 8] = [
    "-c:a",
    "libvorbis",
    "-output_ts_offset",
    "0.01",
    "-page_duration",
    "200000",
    "-f",
    "ogg",
];

const CHAINS: [(&str, &[&str]); 4] = [
    ("chained.opus", &OPUS_IN_OGG),
    ("offset.opus", &OPUS_IN_OGG_STARTING_AFTER_ZERO),
    ("chained.ogg", &VORBIS_IN_OGG),
    ("offset.ogg", &VORBIS_IN_OGG_STARTING_AFTER_ZERO),
];

const FROM_THE_HEAD_OF_A_LINK: [i64; 9] = [-100, 0, 1, 100, 312, 1_000, 2_880, 30_000, 47_900];

#[test]
fn every_link_of_a_chained_ogg_plays_as_it_does_decoded_alone() {
    let links = [STEREO_AT_DAT_RATE, STEREO_A_FIFTH_UP];

    for (name, codec) in CHAINS {
        let tree = Tree::new();
        let Some(path) = joined(&tree, name, &links, codec) else {
            return;
        };
        let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
            .expect("a chained ogg opens");
        let channels = usize::from(info.spec.channel_count().get());

        let whole = drain(&mut decoder, info.spec);
        let music = Frames(links.iter().map(|link| link.frames()).sum());

        assert_eq!(info.duration, Some(music), "{name} declares another length");
        assert_eq!(decoder.position(), music, "{name} ran to another position");
        assert_eq!(whole.len() as u64, music.get() * channels as u64, "{name}");

        let mut from = 0;

        for (index, link) in links.iter().enumerate() {
            let alone = decode(&tree.at(&format!("{index}-{name}"))).samples;
            let held = link.frames() as usize * channels;

            let apart = drift(&whole[from..from + held], &alone[..held]);

            assert!(
                apart < 1e-6,
                "link {index} of {name} plays {apart:e} RMS of full scale away from itself alone"
            );

            from += held;
        }
    }
}

#[test]
fn a_seek_to_the_head_of_a_later_link_of_a_chained_ogg_hears_every_frame_from_there() {
    let links = [STEREO_AT_DAT_RATE, STEREO_A_FIFTH_UP];

    for (name, codec) in CHAINS {
        let tree = Tree::new();
        let Some(path) = joined(&tree, name, &links, codec) else {
            return;
        };
        let whole = decode(&path).samples;

        for from_the_head in FROM_THE_HEAD_OF_A_LINK {
            let (mut decoder, info) =
                Decoder::open(&Sources::local(), &MediaLocation::local(&path))
                    .expect("a chained ogg opens");
            let channels = usize::from(info.spec.channel_count().get());
            let second = STEREO_AT_DAT_RATE.frames();
            let at = Frames(second.saturating_add_signed(from_the_head));

            let wanted = &whole[at.get() as usize * channels..];

            for time in ["first", "second"] {
                let landed = decoder.seek(at).expect("a seek about the second link");
                let heard = drain(&mut decoder, info.spec);

                assert_eq!(landed, at, "{name}, {from_the_head} from the head, {time}");
                assert_eq!(
                    heard.len(),
                    wanted.len(),
                    "{name}, {from_the_head} from the head of the second link lost or gained \
                     samples the {time} time"
                );

                let apart = drift(&heard, wanted);

                assert!(
                    apart < 1e-6,
                    "{name}, {from_the_head} from the head of the second link landed {apart:e} \
                     RMS of full scale away the {time} time"
                );
            }
        }
    }
}

#[test]
fn a_seek_into_a_vorbis_hears_what_decoding_from_the_start_hears_there() {
    let starting = [
        ("plain.ogg", &VORBIS_IN_OGG[..]),
        ("offset.ogg", &VORBIS_IN_OGG_STARTING_AFTER_ZERO[..]),
    ];

    for (name, codec) in starting {
        let tree = Tree::new();
        let Some(path) = joined(&tree, name, &[STEREO_AT_DAT_RATE], codec) else {
            return;
        };
        let whole = decode(&path).samples;

        for at in [0, 1, 312, 1_000, 2_880, 30_000, 47_900].map(Frames) {
            let (mut decoder, info) =
                Decoder::open(&Sources::local(), &MediaLocation::local(&path))
                    .expect("an ogg vorbis opens");
            let skipped = at.get() as usize * usize::from(info.spec.channel_count().get());

            let landed = decoder.seek(at).expect("a seek inside the file");
            let heard = drain(&mut decoder, info.spec);
            let wanted = &whole[skipped..];

            assert_eq!(landed, at, "{name}, {at:?}");
            assert_eq!(heard.len(), wanted.len(), "{name}, {at:?}");

            let apart = drift(&heard, wanted);

            assert!(
                apart < 1e-6,
                "{name}, a seek to {at:?} landed {apart:e} RMS of full scale away"
            );
        }
    }
}

#[test]
fn a_seek_to_the_head_of_a_later_link_starting_after_zero_lands_there() {
    let tree = Tree::new();
    let links = [STEREO_AT_DAT_RATE, STEREO_A_FIFTH_UP];

    let Some(path) = joined(
        &tree,
        "offset.opus",
        &links,
        &[
            "-c:a",
            "libopus",
            "-b:a",
            "128k",
            "-output_ts_offset",
            "0.0005",
            "-f",
            "ogg",
        ],
    ) else {
        return;
    };

    let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(&path))
        .expect("a chained ogg opus opens");
    let mut block = AudioBuffer::empty(info.spec);
    let second = STEREO_AT_DAT_RATE.frames();

    for target in [Frames(second + 100), Frames(second)] {
        assert_eq!(
            decoder.seek(target).expect("a seek inside the second link"),
            target
        );
        assert_eq!(
            decoder
                .next_block(&mut block)
                .expect("a block after the seek"),
            DecodeStatus::Decoded
        );
    }
}

#[test]
fn an_unchained_ogg_starting_after_zero_declares_and_plays_only_its_music() {
    let cases = [
        (
            "offset.opus",
            &OPUS_IN_OGG_STARTING_AFTER_ZERO[..],
            &OPUS_IN_OGG[..],
        ),
        (
            "offset.ogg",
            &VORBIS_IN_OGG_STARTING_AFTER_ZERO[..],
            &VORBIS_IN_OGG[..],
        ),
    ];

    for (name, offset_codec, plain_codec) in cases {
        let tree = Tree::new();
        let Some(offset_path) = joined(&tree, name, &[STEREO_AT_DAT_RATE], offset_codec) else {
            return;
        };
        let Some(plain_path) = joined(
            &tree,
            &format!("plain-{name}"),
            &[STEREO_AT_DAT_RATE],
            plain_codec,
        ) else {
            return;
        };

        let plain = decode(&plain_path).samples;
        let (mut decoder, info) =
            Decoder::open(&Sources::local(), &MediaLocation::local(&offset_path))
                .expect("an unchained offset ogg opens");
        let channels = usize::from(info.spec.channel_count().get());

        let whole = drain(&mut decoder, info.spec);
        let music = Frames(STEREO_AT_DAT_RATE.frames());

        assert_eq!(
            info.duration,
            Some(music),
            "{name} declared {:?} instead of {music:?}",
            info.duration
        );
        assert_eq!(
            whole.len() as u64,
            music.get() * channels as u64,
            "{name} decoded {} frames instead of {}",
            whole.len() / channels,
            music.get()
        );
        assert_eq!(
            whole.len(),
            plain.len(),
            "{name} length differed from plain"
        );
        assert_eq!(
            decoder.position(),
            music,
            "{name} ended at another position"
        );

        let apart = drift(&whole, &plain);

        assert!(
            apart < 1e-6,
            "{name} played {apart:e} RMS of full scale away from the same music without an offset"
        );

        for at in [0, 1, 312, 1_000, 2_880, 30_000, 47_900].map(Frames) {
            let (mut decoder, info) =
                Decoder::open(&Sources::local(), &MediaLocation::local(&offset_path))
                    .expect("an unchained offset ogg opens for seeking");
            let skipped = at.get() as usize * channels;
            let wanted = &whole[skipped..];

            let landed = decoder.seek(at).expect("a seek inside an offset ogg");
            let heard = drain(&mut decoder, info.spec);

            assert_eq!(landed, at, "{name}, {at:?}");
            assert_eq!(
                heard.len(),
                wanted.len(),
                "{name}, a seek to {at:?} decoded {} frames instead of {}",
                heard.len() / channels,
                wanted.len() / channels
            );

            let apart = drift(&heard, wanted);

            assert!(
                apart < 1e-6,
                "{name}, a seek to {at:?} landed {apart:e} RMS of full scale away"
            );
        }
    }
}

#[test]
fn a_seek_into_a_later_link_of_another_rate_lands_on_the_exact_link_frame() {
    let cases = [
        (
            "cd-to-dat-opus.ogg",
            (STEREO_AT_CD_RATE, &VORBIS_IN_OGG[..]),
            (STEREO_AT_DAT_RATE, &OPUS_IN_OGG[..]),
        ),
        (
            "cd-to-dat-vorbis.ogg",
            (STEREO_AT_CD_RATE, &VORBIS_IN_OGG[..]),
            (STEREO_AT_DAT_RATE, &VORBIS_IN_OGG[..]),
        ),
        (
            "dat-to-cd-vorbis.ogg",
            (STEREO_AT_DAT_RATE, &VORBIS_IN_OGG[..]),
            (STEREO_AT_CD_RATE, &VORBIS_IN_OGG[..]),
        ),
        (
            "dat-opus-to-cd-vorbis.ogg",
            (STEREO_AT_DAT_RATE, &OPUS_IN_OGG[..]),
            (STEREO_AT_CD_RATE, &VORBIS_IN_OGG[..]),
        ),
    ];

    for (name, first, second) in cases {
        let tree = Tree::new();
        let Some(path) = joined_coded(&tree, name, &[first, second]) else {
            return;
        };
        let alone = decode(&tree.at(&format!("1-{name}"))).samples;
        let channels = usize::from(second.0.layout.count().get());
        let origin = first.0.frames();
        let second_on_clock = Frames(second.0.frames())
            .rescaled(second.0.rate, first.0.rate)
            .get();
        let places = [
            0,
            1,
            10,
            312,
            second_on_clock / 2,
            second_on_clock - 100,
            second_on_clock - 1,
        ];

        for into_clock in places {
            let (mut decoder, info) = followed(&path);
            let at = Frames(origin + into_clock);
            let expected_frame = Frames(into_clock)
                .rescaled(first.0.rate, second.0.rate)
                .get() as usize;
            let wanted = &alone[expected_frame * channels..];

            let landed = decoder
                .seek(at)
                .expect("a seek into a later link of another rate");
            let heard = drain_following(&mut decoder, info.spec);

            assert_eq!(landed, at, "{name}, into {into_clock}");
            assert_eq!(
                heard.len(),
                wanted.len(),
                "{name}, into {into_clock} (link frame {expected_frame}): heard {} frames instead of {} (off by {})",
                heard.len() / channels,
                wanted.len() / channels,
                (heard.len() as isize - wanted.len() as isize) / channels as isize
            );

            let apart = drift(&heard, wanted);

            assert!(
                apart < 1e-6,
                "{name}, into {into_clock} (link frame {expected_frame}) landed {apart:e} RMS of full scale away"
            );
        }
    }
}

fn drain_following(decoder: &mut Decoder, spec: StreamSpec) -> Vec<i32> {
    decoder.set_output_format(SampleFormat::S32);

    let mut block = AudioBuffer::empty(spec);
    let mut samples = Vec::new();

    loop {
        match decoder.next_block(&mut block).expect("a clean decode") {
            DecodeStatus::Decoded => match block.data() {
                resonate_core::SampleData::S32(store) => samples.extend_from_slice(store),
                other => panic!("the decoder ignored the requested output format: {other:?}"),
            },
            DecodeStatus::Reformatted(_) => {}
            DecodeStatus::EndOfStream => return samples,
        }
    }
}

#[test]
fn an_mpeg_stream_turning_from_mono_to_stereo_decodes_the_stereo_rather_than_silence() {
    let tree = Tree::new();
    let links = [MONO_AT_CD_RATE, STEREO_AT_CD_RATE];

    let Some(path) = joined(&tree, "turning.mp3", &links, &BARE_MP3) else {
        return;
    };

    let (mut decoder, info) = followed(&path);

    let runs = runs_of(&mut decoder, info.spec);

    assert_eq!(
        runs.iter().map(|run| run.spec.channels).collect::<Vec<_>>(),
        [ChannelLayout::Mono, ChannelLayout::Stereo]
    );
    assert!(
        runs.iter()
            .all(|run| loudness(&run.samples) > A_TONE_AT_THE_LEAST)
    );
    assert!(decoder.holes().is_none(), "{:?}", decoder.holes());
    assert_eq!(
        decoder.position().get(),
        runs.iter().map(Run::frames).sum::<u64>()
    );
}

const EBML_SEGMENT: u32 = 0x1853_8067;
const EBML_SEEK_HEAD: u32 = 0x114D_9B74;
const EBML_SEEK: u32 = 0x4DBB;
const EBML_SEEK_ID: u32 = 0x53AB;
const EBML_SEEK_POSITION: u32 = 0x53AC;
const EBML_INFO: u32 = 0x1549_A966;
const EBML_TRACKS: u32 = 0x1654_AE6B;
const EBML_CUES: u32 = 0x1C53_BB6B;
const EBML_CUE_POINT: u32 = 0xBB;
const EBML_CUE_TRACK_POSITIONS: u32 = 0xB7;
const EBML_CUE_CLUSTER_POSITION: u32 = 0xF1;
const EBML_TAGS: u32 = 0x1254_C367;
const EBML_CLUSTER: u32 = 0x1F43_B675;
const EBML_SIMPLE_BLOCK: u32 = 0xA3;
const EBML_BLOCK_GROUP: u32 = 0xA0;
const EBML_VOID: u32 = 0xEC;
const EBML_TAG: u32 = 0x7373;
const EBML_TARGETS: u32 = 0x63C0;
const EBML_TARGET_TYPE_VALUE: u32 = 0x68CA;
const EBML_SIMPLE_TAG: u32 = 0x67C8;
const EBML_TAG_NAME: u32 = 0x45A3;
const EBML_TAG_STRING: u32 = 0x4487;
const EBML_TRACK_LEVEL: u8 = 30;
const EBML_ALBUM_LEVEL: u8 = 50;
const EBML_ONE_BYTE_SIZE_AT_MOST: usize = 126;
const EBML_TWO_BYTE_SIZE: u16 = 0x4000;
const EBML_NOTHING_ANY_READER_KNOWS: u32 = 0x1A00_0001;
const EBML_WIDEST_SIZE: u32 = 8;
const EBML_SIZE_UNKNOWN: [u8; 8] = [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
const CLUSTERS_LAST_MILLISECONDS: &str = "200";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ebml {
    id: u32,
    at: usize,
    body: usize,
    end: usize,
}

fn ebml_width(lead: u8) -> usize {
    lead.leading_zeros() as usize + 1
}

fn ebml_element(bytes: &[u8], at: usize) -> Ebml {
    let id_width = ebml_width(bytes[at]);
    let id = bytes[at..at + id_width]
        .iter()
        .fold(0_u32, |id, byte| (id << 8) | u32::from(*byte));
    let width = ebml_width(bytes[at + id_width]);

    let body = at + id_width + width;
    let marker = 1_u64 << (7 * width);

    let size = bytes[at + id_width..body]
        .iter()
        .fold(0_u64, |size, byte| (size << 8) | u64::from(*byte))
        & (marker - 1);
    Ebml {
        id,
        at,
        body,
        end: body + size as usize,
    }
}

fn ebml_within(bytes: &[u8], from: usize, to: usize) -> Vec<Ebml> {
    let mut found = Vec::new();
    let mut at = from;

    while at < to {
        let element = ebml_element(bytes, at);

        found.push(element);
        at = element.end;
    }
    found
}

fn ebml_segment(bytes: &[u8]) -> Ebml {
    ebml_element(bytes, ebml_element(bytes, 0).end)
}

fn ebml_top(bytes: &[u8]) -> Vec<Ebml> {
    let segment = ebml_segment(bytes);
    ebml_within(bytes, segment.body, segment.end)
}

fn ebml_one(bytes: &[u8], within: Ebml, id: u32) -> Ebml {
    ebml_within(bytes, within.body, within.end)
        .into_iter()
        .find(|child| child.id == id)
        .expect("an element the parent was written with")
}

fn ebml_number(bytes: &[u8], element: Ebml) -> usize {
    bytes[element.body..element.end]
        .iter()
        .fold(0_usize, |number, byte| (number << 8) | usize::from(*byte))
}

fn ebml_sized(id: u32, body: &[u8]) -> Vec<u8> {
    let mut bytes: Vec<u8> = id
        .to_be_bytes()
        .into_iter()
        .skip_while(|byte| *byte == 0)
        .collect();
    let marked = (1_u64 << (7 * EBML_WIDEST_SIZE)) | body.len() as u64;

    bytes.extend_from_slice(&marked.to_be_bytes());
    bytes.extend_from_slice(body);
    bytes
}

fn seek_entries(bytes: &[u8]) -> Vec<(u32, usize)> {
    let head = ebml_top(bytes)
        .into_iter()
        .find(|element| element.id == EBML_SEEK_HEAD)
        .expect("a seek head");
    ebml_within(bytes, head.body, head.end)
        .into_iter()
        .filter(|child| child.id == EBML_SEEK)
        .map(|seek| {
            let id = ebml_one(bytes, seek, EBML_SEEK_ID);
            let position = ebml_one(bytes, seek, EBML_SEEK_POSITION);
            (ebml_number(bytes, id) as u32, ebml_number(bytes, position))
        })
        .collect()
}

fn cue_positions(bytes: &[u8]) -> Vec<usize> {
    let cues = ebml_top(bytes)
        .into_iter()
        .find(|element| element.id == EBML_CUES)
        .expect("cues");
    ebml_within(bytes, cues.body, cues.end)
        .into_iter()
        .filter(|child| child.id == EBML_CUE_POINT)
        .map(|point| {
            let positions = ebml_one(bytes, point, EBML_CUE_TRACK_POSITIONS);
            let cluster = ebml_one(bytes, positions, EBML_CUE_CLUSTER_POSITION);
            ebml_number(bytes, cluster)
        })
        .collect()
}

fn clusters_of(bytes: &[u8]) -> Vec<Ebml> {
    ebml_top(bytes)
        .into_iter()
        .filter(|element| element.id == EBML_CLUSTER)
        .collect()
}

fn tags_elements(bytes: &[u8]) -> usize {
    ebml_top(bytes)
        .iter()
        .filter(|element| element.id == EBML_TAGS)
        .count()
}

fn packets_of(path: &Path) -> Vec<Vec<u8>> {
    let bytes = fs::read(path).expect("a Matroska file reads");
    clusters_of(&bytes)
        .into_iter()
        .flat_map(|cluster| ebml_within(&bytes, cluster.body, cluster.end))
        .filter(|child| matches!(child.id, EBML_SIMPLE_BLOCK | EBML_BLOCK_GROUP))
        .map(|block| bytes[block.body..block.end].to_vec())
        .collect()
}

fn opus_in_webm(tree: &Tree, name: &str) -> Option<PathBuf> {
    shaped(
        tree,
        BROADCAST,
        name,
        &[
            "-c:a",
            "libopus",
            "-f",
            "webm",
            "-cluster_time_limit",
            CLUSTERS_LAST_MILLISECONDS,
        ],
    )
    .map(|(path, _)| path)
}

fn laid_out_as_youtube_lays_it_out(bytes: &[u8]) -> Vec<u8> {
    let segment = ebml_segment(bytes);
    let top = ebml_top(bytes);
    let whole = |id: u32| {
        let element = top
            .iter()
            .find(|element| element.id == id)
            .expect("an element ffmpeg writes");
        &bytes[element.at..element.end]
    };
    let first_cluster = top
        .iter()
        .find(|element| element.id == EBML_CLUSTER)
        .expect("a cluster");
    let last_cluster = top
        .iter()
        .rfind(|element| element.id == EBML_CLUSTER)
        .expect("a cluster");
    let (info, tracks, cues) = (whole(EBML_INFO), whole(EBML_TRACKS), whole(EBML_CUES));

    let seek_head_bytes = 68;
    let tracks_at = seek_head_bytes + info.len();
    let cues_at = tracks_at + tracks.len();
    let mut seeks = Vec::new();

    for (id, position) in [
        (EBML_INFO, seek_head_bytes),
        (EBML_TRACKS, tracks_at),
        (EBML_CUES, cues_at),
    ] {
        let mut entry = Vec::new();

        entry.extend_from_slice(&[0x53, 0xAB, 0x84]);
        entry.extend_from_slice(&id.to_be_bytes());
        entry.extend_from_slice(&[0x53, 0xAC, 0x88]);
        entry.extend_from_slice(&(position as u64).to_be_bytes());
        seeks.extend_from_slice(&[0x4D, 0xBB, 0x80 | entry.len() as u8]);
        seeks.extend_from_slice(&entry);
    }

    let mut head = vec![0x11, 0x4D, 0x9B, 0x74, 0x80 | seeks.len() as u8];

    head.extend_from_slice(&seeks);

    assert_eq!(head.len(), seek_head_bytes);

    head.extend_from_slice(info);
    head.extend_from_slice(tracks);
    head.extend_from_slice(cues);

    let wanted = first_cluster.at - segment.body;
    let filler_header_bytes = 12;

    let filler = wanted - head.len() - filler_header_bytes;

    head.extend_from_slice(&ebml_sized(EBML_NOTHING_ANY_READER_KNOWS, &vec![0; filler]));

    assert_eq!(head.len(), wanted);

    head.extend_from_slice(&bytes[first_cluster.at..last_cluster.end]);

    let mut file = bytes[..segment.at].to_vec();

    file.extend_from_slice(&ebml_sized(EBML_SEGMENT, &head));
    file
}

fn opus_as_youtube_sends_it(tree: &Tree, name: &str) -> Option<PathBuf> {
    let path = opus_in_webm(tree, name)?;
    let bytes = fs::read(&path).expect("a Matroska file reads");

    fs::write(&path, laid_out_as_youtube_lays_it_out(&bytes)).expect("a writable fixture");
    Some(path)
}

fn with_its_tags_after_the_clusters(bytes: &[u8]) -> Vec<u8> {
    let segment = ebml_segment(bytes);
    let tags = ebml_top(bytes)
        .into_iter()
        .find(|element| element.id == EBML_TAGS)
        .expect("tags ffmpeg writes");
    let mut moved = bytes.to_vec();

    moved.extend_from_slice(&bytes[tags.at..tags.end]);

    let held = tags.end - tags.at;
    let void = ebml_sized(EBML_VOID, &vec![0; held - 9]);

    moved[tags.at..tags.end].copy_from_slice(&void);

    let size_at = segment.at + 4;
    let grown = (1_u64 << 56) | (segment.end - segment.body + held) as u64;

    moved[size_at..size_at + 8].copy_from_slice(&grown.to_be_bytes());

    let head = ebml_top(&moved)
        .into_iter()
        .find(|element| element.id == EBML_SEEK_HEAD)
        .expect("a seek head");
    let seek = ebml_within(&moved, head.body, head.end)
        .into_iter()
        .filter(|child| child.id == EBML_SEEK)
        .find(|seek| {
            ebml_number(&moved, ebml_one(&moved, *seek, EBML_SEEK_ID)) == EBML_TAGS as usize
        })
        .expect("ffmpeg indexes its tags");
    let position = ebml_one(&moved, seek, EBML_SEEK_POSITION);
    let moved_to = (segment.end - segment.body) as u64;
    let width = position.end - position.body;

    moved[position.body..position.end].copy_from_slice(&moved_to.to_be_bytes()[8 - width..]);
    moved
}

fn title_and_artist(title: &str, artist: &str) -> [TagEdit; 2] {
    [
        TagEdit {
            field: TagField::Title,
            value: title.to_owned(),
        },
        TagEdit {
            field: TagField::Artist,
            value: artist.to_owned(),
        },
    ]
}

fn only_edits(edits: &[TagEdit]) -> Writing<'_> {
    Writing {
        edits,
        taken: &[],
        picture: None,
        unpictured: false,
        popularity: None,
    }
}

fn tags_of(location: &MediaLocation) -> TagSet {
    FileTags::over(Sources::local())
        .read(location, Picturing::Whether)
        .expect("a readable Matroska file")
        .tags
}

#[test]
fn a_matroska_file_is_tagged_and_every_audio_packet_stays_as_it_was() {
    let tree = Tree::new();
    let Some(path) = opus_as_youtube_sends_it(&tree, "song.mka") else {
        return;
    };
    let location = MediaLocation::local(&path);
    let tags = FileTags::over(Sources::local());
    let before = packets_of(&path);
    let samples = decode(&path).samples;

    assert!(!before.is_empty(), "a song with no packets proves nothing");
    assert!(tags.writes(&location), "a .mka was not offered for writing");

    tags.write(
        &location,
        only_edits(&title_and_artist("Lantern", "Tideline")),
    )
    .expect("a written Matroska file");

    let read = tags_of(&location);

    assert_eq!(read.title.as_deref(), Some("Lantern"));
    assert_eq!(read.artist.as_deref(), Some("Tideline"));
    assert_eq!(read.album, None);
    assert_eq!(read.album_artist, None);
    assert_eq!(packets_of(&path), before);
    assert_eq!(decode(&path).samples, samples);
    assert!(matches!(tags.rated(&location), Ok(Rated::Unrateable)));
}

#[test]
fn artists_written_apart_into_a_matroska_or_an_m4a_file_read_back_as_listed_apart() {
    let tree = Tree::new();
    let edits = [
        TagEdit {
            field: TagField::Artist,
            value: "Tideline".to_owned(),
        },
        TagEdit {
            field: TagField::Artist,
            value: "Rain Paris".to_owned(),
        },
    ];
    let Some(mka) = opus_as_youtube_sends_it(&tree, "song.mka") else {
        return;
    };
    let Some((m4a, _)) = fixture(&tree, "song.m4a", &["-c:a", "aac"]) else {
        return;
    };

    for path in [mka, m4a] {
        let location = MediaLocation::local(&path);

        FileTags::over(Sources::local())
            .write(&location, only_edits(&edits))
            .expect("a written file");

        assert_eq!(
            tags_of(&location).artist.as_deref(),
            Some("Tideline; Rain Paris"),
            "{}",
            path.display()
        );
    }
}

#[test]
fn a_matroska_tag_written_twice_is_replaced_and_lands_in_the_room_left_for_it() {
    let tree = Tree::new();
    let Some(path) = opus_as_youtube_sends_it(&tree, "song.mka") else {
        return;
    };
    let location = MediaLocation::local(&path);
    let tags = FileTags::over(Sources::local());

    tags.write(
        &location,
        only_edits(&title_and_artist("Lantern", "Tideline")),
    )
    .expect("a first write");

    let first = fs::read(&path).expect("a written file");

    tags.write(
        &location,
        only_edits(&title_and_artist("Paper Boats", "Tideline")),
    )
    .expect("a second write");

    let second = fs::read(&path).expect("a written file");

    assert_eq!(tags_elements(&second), 1);
    assert_eq!(second.len(), first.len());
    assert_eq!(tags_of(&location).title.as_deref(), Some("Paper Boats"));
    assert!(
        !second.windows(5).any(|held| held == b"Lantern"),
        "the old title is still in the file"
    );
}

#[test]
fn a_matroska_seek_head_still_finds_every_element_after_a_write() {
    let tree = Tree::new();

    for (name, path) in [
        ("packed.mka", opus_as_youtube_sends_it(&tree, "packed.mka")),
        ("ffmpeg.mka", opus_in_webm(&tree, "ffmpeg.mka")),
    ] {
        let Some(path) = path else {
            return;
        };
        let location = MediaLocation::local(&path);

        FileTags::over(Sources::local())
            .write(
                &location,
                only_edits(&title_and_artist(
                    "A title long enough that ffmpeg's tags have no room for it",
                    "Tideline",
                )),
            )
            .expect("a written Matroska file");

        let bytes = fs::read(&path).expect("a written file");
        let segment = ebml_segment(&bytes);
        let entries = seek_entries(&bytes);

        assert!(
            entries.iter().any(|(id, _)| *id == EBML_TAGS),
            "{name} does not index its tags"
        );

        for (id, position) in entries {
            assert_eq!(
                ebml_element(&bytes, segment.body + position).id,
                id,
                "{name}'s seek head points at something else"
            );
        }
    }
}

const EBML_ATTACHMENTS: u32 = 0x1941_A469;

#[test]
fn a_cover_written_into_a_matroska_file_is_read_back_and_leaves_the_audio_and_the_index_whole() {
    let picture = CoverArt {
        format: ImageFormat::Png,
        bytes: ONE_PIXEL_PNG.to_vec(),
    };
    let tree = Tree::new();

    for (name, path) in [
        ("packed.mka", opus_as_youtube_sends_it(&tree, "packed.mka")),
        ("ffmpeg.mka", opus_in_webm(&tree, "ffmpeg.mka")),
    ] {
        let Some(path) = path else {
            return;
        };
        let location = MediaLocation::local(&path);
        let tags = FileTags::over(Sources::local());
        let before = packets_of(&path);
        let samples = decode(&path).samples;
        let edits = title_and_artist("Lantern", "Tideline");

        tags.write(
            &location,
            Writing {
                picture: Some(&picture),
                ..only_edits(&edits)
            },
        )
        .expect("a written Matroska file");

        let read = tags
            .read(&location, Picturing::Copied)
            .expect("a readable file");

        assert_eq!(read.picture.into_copied(), Some(picture.clone()), "{name}");
        assert_eq!(read.tags.title.as_deref(), Some("Lantern"), "{name}");
        assert_eq!(packets_of(&path), before, "{name} had its packets moved");
        assert_eq!(decode(&path).samples, samples, "{name} had its audio moved");

        let bytes = fs::read(&path).expect("a written file");
        let segment = ebml_segment(&bytes);
        let entries = seek_entries(&bytes);

        assert!(
            entries.iter().any(|(id, _)| *id == EBML_ATTACHMENTS),
            "{name} does not index its picture"
        );

        for (id, position) in entries {
            assert_eq!(
                ebml_element(&bytes, segment.body + position).id,
                id,
                "{name}'s seek head points at something else"
            );
        }

        assert!(
            read_by_ffmpeg_without_a_complaint(&path),
            "{name} was read with complaints after its picture was attached"
        );

        let again = title_and_artist("Paper Boats", "Tideline");

        tags.write(&location, only_edits(&again))
            .expect("a second write over a file holding a picture");

        let kept = tags
            .read(&location, Picturing::Copied)
            .expect("a readable file");

        assert_eq!(kept.picture.into_copied(), Some(picture.clone()), "{name}");
        assert_eq!(kept.tags.title.as_deref(), Some("Paper Boats"), "{name}");
    }
}

fn attached_files(bytes: &[u8]) -> usize {
    ebml_top(bytes)
        .into_iter()
        .filter(|element| element.id == EBML_ATTACHMENTS)
        .map(|attachments| ebml_within(bytes, attachments.body, attachments.end).len())
        .sum()
}

fn every_seek_lands_on_its_element(bytes: &[u8], name: &str) {
    let segment = ebml_segment(bytes);
    let entries = seek_entries(bytes);

    assert!(
        entries.iter().any(|(id, _)| *id == EBML_ATTACHMENTS),
        "{name} does not index its picture"
    );

    for (id, position) in entries {
        assert_eq!(
            ebml_element(bytes, segment.body + position).id,
            id,
            "{name}'s seek head points at something else"
        );
    }
}

fn with_the_attachments_sized_narrowly(bytes: &[u8]) -> Vec<u8> {
    let attachments = ebml_top(bytes)
        .into_iter()
        .find(|element| element.id == EBML_ATTACHMENTS)
        .expect("the attachments written");

    assert_eq!(attachments.end, bytes.len(), "the attachments are not last");

    let body = &bytes[attachments.body..attachments.end];
    let width = (1..=8)
        .find(|width| (body.len() as u64) < (1_u64 << (7 * width)) - 1)
        .expect("a width the body fits");

    let marked = ((1_u64 << (7 * width)) | body.len() as u64).to_be_bytes();

    let mut narrowed = bytes[..attachments.at].to_vec();

    narrowed.extend_from_slice(&EBML_ATTACHMENTS.to_be_bytes());
    narrowed.extend_from_slice(&marked[8 - width..]);
    narrowed.extend_from_slice(body);

    let segment = ebml_segment(bytes);
    let size_at = segment.at + 4;

    let segment_width = segment.body - size_at;
    let segment_marked =
        ((1_u64 << (7 * segment_width)) | (narrowed.len() - segment.body) as u64).to_be_bytes();

    narrowed[size_at..segment.body].copy_from_slice(&segment_marked[8 - segment_width..]);
    narrowed
}

fn replaced_once(bytes: &mut [u8], held: &[u8], with: &[u8]) {
    let at = bytes
        .windows(held.len())
        .position(|window| window == held)
        .expect("the bytes the file was written with");

    bytes[at..at + with.len()].copy_from_slice(with);
}

#[test]
fn a_matroska_file_whose_attachments_hold_no_cover_takes_the_picture_beside_them() {
    let picture = CoverArt {
        format: ImageFormat::Png,
        bytes: ONE_PIXEL_PNG.to_vec(),
    };
    let tree = Tree::new();

    for (name, path, narrowed) in [
        (
            "packed.mka",
            opus_as_youtube_sends_it(&tree, "packed.mka"),
            false,
        ),
        ("ffmpeg.mka", opus_in_webm(&tree, "ffmpeg.mka"), false),
        ("narrow.mka", opus_in_webm(&tree, "narrow.mka"), true),
    ] {
        let Some(path) = path else {
            return;
        };
        let location = MediaLocation::local(&path);
        let tags = FileTags::over(Sources::local());
        let writing = Writing {
            picture: Some(&picture),
            ..only_edits(&[])
        };

        tags.write(&location, writing).expect("a first attachment");

        let mut bytes = fs::read(&path).expect("a written file");

        replaced_once(&mut bytes, b"cover.png", b"fonts.png");
        replaced_once(
            &mut bytes,
            &[0x46, 0xAE, 0x81, 0x01],
            &[0x46, 0xAE, 0x81, 0x02],
        );

        if narrowed {
            bytes = with_the_attachments_sized_narrowly(&bytes);
        }

        fs::write(&path, &bytes).expect("the attachment renamed");

        let before = packets_of(&path);

        assert_eq!(
            tags.read(&location, Picturing::Copied)
                .expect("a readable file")
                .picture
                .into_copied(),
            None,
            "{name} still reads a cover"
        );

        tags.write(&location, writing)
            .expect("a picture beside the attachment standing");

        let read = tags
            .read(&location, Picturing::Copied)
            .expect("a readable file");

        assert_eq!(read.picture.into_copied(), Some(picture.clone()), "{name}");

        let bytes = fs::read(&path).expect("a written file");

        assert_eq!(attached_files(&bytes), 2, "{name}");
        assert_eq!(packets_of(&path), before, "{name} had its packets moved");

        every_seek_lands_on_its_element(&bytes, name);

        assert!(
            read_by_ffmpeg_without_a_complaint(&path),
            "{name} was read with complaints after its attachments grew"
        );
    }
}

#[test]
fn a_matroska_file_with_no_seek_head_is_given_one_in_the_room_before_its_clusters() {
    let picture = CoverArt {
        format: ImageFormat::Png,
        bytes: ONE_PIXEL_PNG.to_vec(),
    };
    let tree = Tree::new();

    for (name, path) in [
        ("packed.mka", opus_as_youtube_sends_it(&tree, "packed.mka")),
        ("ffmpeg.mka", opus_in_webm(&tree, "ffmpeg.mka")),
    ] {
        let Some(path) = path else {
            return;
        };
        let mut bytes = fs::read(&path).expect("a Matroska file");

        let head = ebml_top(&bytes)
            .into_iter()
            .find(|element| element.id == EBML_SEEK_HEAD)
            .expect("a seek head");
        let length = head.end - head.at;
        let mut void = vec![0xEC, 0x01];

        void.extend_from_slice(&((length - 9) as u64).to_be_bytes()[1..]);
        void.resize(length, 0);
        bytes[head.at..head.end].copy_from_slice(&void);
        fs::write(&path, &bytes).expect("the seek head taken out");

        let location = MediaLocation::local(&path);
        let tags = FileTags::over(Sources::local());
        let samples = decode(&path).samples;

        tags.write(
            &location,
            Writing {
                picture: Some(&picture),
                ..only_edits(&[])
            },
        )
        .expect("a picture with an index laid for it");

        let read = tags
            .read(&location, Picturing::Copied)
            .expect("a readable file");

        assert_eq!(read.picture.into_copied(), Some(picture.clone()), "{name}");
        assert_eq!(decode(&path).samples, samples, "{name} had its audio moved");

        every_seek_lands_on_its_element(&fs::read(&path).expect("a written file"), name);
    }
}

#[test]
fn a_second_picture_is_refused_by_a_matroska_file_that_holds_one() {
    let tree = Tree::new();
    let Some(path) = opus_as_youtube_sends_it(&tree, "song.mka") else {
        return;
    };
    let location = MediaLocation::local(&path);
    let tags = FileTags::over(Sources::local());
    let picture = CoverArt {
        format: ImageFormat::Png,
        bytes: ONE_PIXEL_PNG.to_vec(),
    };
    let writing = Writing {
        picture: Some(&picture),
        ..only_edits(&[])
    };

    tags.write(&location, writing).expect("a first picture");

    let held = fs::read(&path).expect("a written file");

    assert!(matches!(
        tags.write(&location, writing),
        Err(Error::Unwritable { .. })
    ));
    assert_eq!(fs::read(&path).expect("the file"), held);
}

#[test]
fn tags_written_with_a_picture_a_matroska_file_refuses_leave_the_file_as_it_stood() {
    let tree = Tree::new();
    let Some(path) = opus_as_youtube_sends_it(&tree, "song.mka") else {
        return;
    };
    let location = MediaLocation::local(&path);
    let tags = FileTags::over(Sources::local());
    let picture = CoverArt {
        format: ImageFormat::Png,
        bytes: ONE_PIXEL_PNG.to_vec(),
    };
    let edits = title_and_artist("Lantern", "Tideline");

    tags.write(
        &location,
        Writing {
            picture: Some(&picture),
            ..only_edits(&[])
        },
    )
    .expect("a first picture");

    let held = fs::read(&path).expect("a written file");
    let refused = tags.write(
        &location,
        Writing {
            picture: Some(&picture),
            ..only_edits(&edits)
        },
    );

    assert!(matches!(refused, Err(Error::Unwritable { .. })));
    assert_eq!(fs::read(&path).expect("the file"), held);

    tags.write(&location, only_edits(&edits))
        .expect("the tags alone over the file holding a picture");

    let read = tags
        .read(&location, Picturing::Copied)
        .expect("a readable file");

    assert_eq!(read.tags.title.as_deref(), Some("Lantern"));
    assert_eq!(read.picture.into_copied(), Some(picture));
}

#[test]
fn a_matroska_cue_still_points_at_its_cluster_after_a_write() {
    let tree = Tree::new();

    for path in [
        opus_as_youtube_sends_it(&tree, "packed.mka"),
        opus_in_webm(&tree, "ffmpeg.mka"),
    ] {
        let Some(path) = path else {
            return;
        };
        let location = MediaLocation::local(&path);
        let aimed_at = Frames(48_000);
        let heard = |path: &Path| {
            let (mut decoder, info) = Decoder::open(&Sources::local(), &MediaLocation::local(path))
                .expect("a well-formed file opens");
            let landed = decoder.seek(aimed_at).expect("a seekable stream seeks");
            let mut block = AudioBuffer::empty(info.spec);

            assert_eq!(
                decoder.next_block(&mut block).expect("a clean decode"),
                DecodeStatus::Decoded
            );
            (landed, block.frames())
        };

        let landed_before = heard(&path);
        let before = fs::read(&path).expect("a Matroska file reads");
        let clusters = clusters_of(&before);
        let cues = cue_positions(&before);

        assert!(cues.len() > 1, "one cue proves little about a seek");

        FileTags::over(Sources::local())
            .write(
                &location,
                only_edits(&title_and_artist("Lantern", "Tideline")),
            )
            .expect("a written Matroska file");

        let after = fs::read(&path).expect("a written file");
        let segment = ebml_segment(&after);

        assert_eq!(cue_positions(&after), cues);
        assert_eq!(clusters_of(&after), clusters);

        for position in cue_positions(&after) {
            assert_eq!(
                ebml_element(&after, segment.body + position).id,
                EBML_CLUSTER
            );
        }

        assert_eq!(heard(&path), landed_before);
    }
}

#[test]
fn a_matroska_tags_element_after_the_clusters_is_replaced_rather_than_shadowed() {
    let tree = Tree::new();
    let Some(path) = opus_in_webm(&tree, "song.mka") else {
        return;
    };
    let bytes = fs::read(&path).expect("a Matroska file reads");

    fs::write(&path, with_its_tags_after_the_clusters(&bytes)).expect("a writable fixture");

    let location = MediaLocation::local(&path);

    assert_eq!(tags_of(&location).artist.as_deref(), Some("Example Band"));

    let before = packets_of(&path);

    FileTags::over(Sources::local())
        .write(
            &location,
            only_edits(&title_and_artist("Lantern", "Tideline")),
        )
        .expect("a written Matroska file");

    let after = fs::read(&path).expect("a written file");
    let read = tags_of(&location);

    assert_eq!(tags_elements(&after), 1);
    assert_eq!(read.title.as_deref(), Some("Lantern"));
    assert_eq!(read.artist.as_deref(), Some("Tideline"));
    assert_eq!(read.album.as_deref(), Some("Low Tide"));
    assert_eq!(read.album_artist.as_deref(), Some("Example Band"));
    assert_eq!(packets_of(&path), before);
    assert_eq!(
        after
            .windows(12)
            .filter(|held| *held == b"Example Band")
            .count(),
        1,
        "the old artist is still in the file beside the album artist"
    );
}

#[test]
fn a_matroska_segment_of_unknown_size_is_refused_rather_than_guessed_at() {
    let tree = Tree::new();
    let Some(path) = opus_in_webm(&tree, "song.mka") else {
        return;
    };
    let mut bytes = fs::read(&path).expect("a Matroska file reads");

    let size_at = ebml_segment(&bytes).at + 4;

    bytes[size_at..size_at + 8].copy_from_slice(&EBML_SIZE_UNKNOWN);
    fs::write(&path, &bytes).expect("a writable fixture");

    let refused = FileTags::over(Sources::local()).write(
        &MediaLocation::local(&path),
        only_edits(&title_and_artist("Lantern", "Tideline")),
    );

    assert!(matches!(refused, Err(Error::Unwritable { .. })));
    assert_eq!(fs::read(&path).expect("the file"), bytes);
}

#[test]
fn every_field_written_alone_into_a_matroska_file_reads_back() {
    let tree = Tree::new();
    let Some(path) = opus_as_youtube_sends_it(&tree, "song.mka") else {
        return;
    };
    let untouched = fs::read(&path).expect("a Matroska file reads");
    let location = MediaLocation::local(&path);
    let tags = FileTags::over(Sources::local());

    for field in TagField::ALL {
        fs::write(&path, &untouched).expect("a writable fixture");

        let edit = [TagEdit {
            field,
            value: written_as(field),
        }];

        tags.write(&location, only_edits(&edit))
            .expect("a written Matroska file");

        assert_eq!(
            field.read(&tags_of(&location)).as_deref(),
            Some(edit[0].value.as_str()),
            "{field} did not read back"
        );
    }
}

fn ebml_narrow(id: u32, body: &[u8]) -> Vec<u8> {
    let mut bytes: Vec<u8> = id
        .to_be_bytes()
        .into_iter()
        .skip_while(|byte| *byte == 0)
        .collect();

    if body.len() <= EBML_ONE_BYTE_SIZE_AT_MOST {
        bytes.push(0x80 | body.len() as u8);
    } else {
        bytes.extend_from_slice(&(EBML_TWO_BYTE_SIZE | body.len() as u16).to_be_bytes());
    }

    bytes.extend_from_slice(body);
    bytes
}

fn simple_tag_holding(name: &str, value: &str, nested: &[u8]) -> Vec<u8> {
    let mut body = ebml_narrow(EBML_TAG_NAME, name.as_bytes());

    body.extend_from_slice(&ebml_narrow(EBML_TAG_STRING, value.as_bytes()));
    body.extend_from_slice(nested);
    ebml_narrow(EBML_SIMPLE_TAG, &body)
}

fn simple_tag_of(name: &str, value: &str) -> Vec<u8> {
    simple_tag_holding(name, value, &[])
}

fn sorted_under(name: &str, value: &str, sort: &str) -> Vec<u8> {
    simple_tag_holding(name, value, &simple_tag_of("SORT_WITH", sort))
}

fn tag_at(level: u8, simple: &[Vec<u8>]) -> Vec<u8> {
    let mut body = ebml_narrow(EBML_TARGETS, &ebml_narrow(EBML_TARGET_TYPE_VALUE, &[level]));

    body.extend_from_slice(&simple.concat());
    ebml_narrow(EBML_TAG, &body)
}

fn tags_of_tag(tags: &[Vec<u8>]) -> Vec<u8> {
    ebml_narrow(EBML_TAGS, &tags.concat())
}

fn opus_holding(tree: &Tree, name: &str, elements: &[Vec<u8>]) -> Option<(PathBuf, MediaLocation)> {
    let path = opus_in_webm(tree, name)?;
    let mut bytes = fs::read(&path).expect("a Matroska file reads");

    let held = ebml_top(&bytes)
        .into_iter()
        .find(|element| element.id == EBML_TAGS)
        .expect("tags ffmpeg writes");
    let laid = elements.concat();

    let filler = held.end - held.at - laid.len() - 9;
    let mut room = laid;

    room.extend_from_slice(&ebml_sized(EBML_VOID, &vec![0; filler]));
    bytes[held.at..held.end].copy_from_slice(&room);
    fs::write(&path, &bytes).expect("a writable fixture");

    let location = MediaLocation::local(&path);
    Some((path, location))
}

fn edit_of(field: TagField, value: &str) -> [TagEdit; 1] {
    [TagEdit {
        field,
        value: value.to_owned(),
    }]
}

#[test]
fn a_field_nobody_asked_to_change_reads_alike_once_several_tags_elements_are_one() {
    let tree = Tree::new();
    let Some((path, location)) = opus_holding(
        &tree,
        "song.mka",
        &[
            tags_of_tag(&[tag_at(
                EBML_TRACK_LEVEL,
                &[simple_tag_of("ARTIST", "Old Artist")],
            )]),
            tags_of_tag(&[tag_at(
                EBML_TRACK_LEVEL,
                &[simple_tag_of("ARTIST", "New Artist")],
            )]),
        ],
    ) else {
        return;
    };

    assert_eq!(tags_of(&location).artist.as_deref(), Some("New Artist"));

    FileTags::over(Sources::local())
        .write(&location, only_edits(&edit_of(TagField::Genre, "Rock")))
        .expect("a written Matroska file");

    let after = fs::read(&path).expect("a written file");
    let read = tags_of(&location);

    assert_eq!(tags_elements(&after), 1);
    assert_eq!(read.genre.as_deref(), Some("Rock"));
    assert_eq!(read.artist.as_deref(), Some("New Artist"));
}

#[test]
fn a_matroska_comment_written_leaves_a_description_the_reader_never_took_for_one() {
    let tree = Tree::new();
    let Some((path, location)) = opus_holding(
        &tree,
        "song.mka",
        &[tags_of_tag(&[tag_at(
            EBML_TRACK_LEVEL,
            &[simple_tag_of("DESCRIPTION", "Keep me")],
        )])],
    ) else {
        return;
    };

    FileTags::over(Sources::local())
        .write(
            &location,
            only_edits(&edit_of(TagField::Comment, "A remaster")),
        )
        .expect("a written Matroska file");

    let after = fs::read(&path).expect("a written file");

    assert_eq!(tags_of(&location).comment.as_deref(), Some("A remaster"));
    assert!(
        after.windows(7).any(|held| held == b"Keep me"),
        "a description was taken for a comment and lost"
    );
}

#[test]
fn a_matroska_tagged_by_its_targets_keeps_what_it_read_through_a_write_of_something_else() {
    let tree = Tree::new();
    let Some((_, location)) = opus_holding(
        &tree,
        "song.mka",
        &[tags_of_tag(&[
            tag_at(
                EBML_ALBUM_LEVEL,
                &[
                    simple_tag_of("TITLE", "Low Tide"),
                    sorted_under("ARTIST", "Band", "Band, The"),
                ],
            ),
            tag_at(
                EBML_TRACK_LEVEL,
                &[
                    simple_tag_of("TITLE", "Slow Water"),
                    sorted_under("ARTIST", "Singer", "Singer, The"),
                ],
            ),
        ])],
    ) else {
        return;
    };
    let tags = FileTags::over(Sources::local());
    let before = tags_of(&location);

    assert_eq!(before.album.as_deref(), Some("Low Tide"));
    assert_eq!(before.album_artist_sort.as_deref(), Some("Band, The"));
    assert_eq!(before.artist_sort.as_deref(), Some("Singer, The"));

    tags.write(&location, only_edits(&edit_of(TagField::TrackNumber, "4")))
        .expect("a written Matroska file");

    let read = tags_of(&location);

    assert_eq!(read.track_number, Some(4));
    assert_eq!(read.title.as_deref(), Some("Slow Water"));
    assert_eq!(read.album.as_deref(), Some("Low Tide"));
    assert_eq!(read.artist.as_deref(), Some("Singer"));
    assert_eq!(read.album_artist.as_deref(), Some("Band"));
    assert_eq!(read.album_artist_sort.as_deref(), Some("Band, The"));
    assert_eq!(read.artist_sort.as_deref(), Some("Singer, The"));
}

#[test]
fn a_matroska_artist_edited_keeps_the_sort_name_nested_under_it() {
    let tree = Tree::new();
    let Some((_, location)) = opus_holding(
        &tree,
        "song.mka",
        &[tags_of_tag(&[tag_at(
            EBML_TRACK_LEVEL,
            &[sorted_under("ARTIST", "Singer", "Singer, The")],
        )])],
    ) else {
        return;
    };

    FileTags::over(Sources::local())
        .write(
            &location,
            only_edits(&edit_of(TagField::Artist, "Vocalist")),
        )
        .expect("a written Matroska file");

    let read = tags_of(&location);

    assert_eq!(read.artist.as_deref(), Some("Vocalist"));
    assert_eq!(read.artist_sort.as_deref(), Some("Singer, The"));
}

#[test]
fn a_sort_name_written_over_one_nested_in_a_matroska_replaces_it() {
    let tree = Tree::new();
    let Some((_, location)) = opus_holding(
        &tree,
        "song.mka",
        &[tags_of_tag(&[tag_at(
            EBML_TRACK_LEVEL,
            &[sorted_under("ARTIST", "Singer", "Singer, The")],
        )])],
    ) else {
        return;
    };
    let tags = FileTags::over(Sources::local());

    tags.write(
        &location,
        Writing {
            edits: &[],
            taken: &[TagField::ArtistSort],
            picture: None,
            unpictured: false,
            popularity: None,
        },
    )
    .expect("a written Matroska file");

    let read = tags_of(&location);

    assert_eq!(read.artist.as_deref(), Some("Singer"));
    assert_eq!(read.artist_sort, None);
}
