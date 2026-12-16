use std::{
    env, fs,
    io::{self, Cursor, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{self, Command},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, SystemTime},
};

use resonate_codec::{
    CoverArt, DecodeStatus, Decoder, FormatHint, ImageFormat, Media, MediaProvider, Reading,
    Sources, probe,
};
use resonate_core::{AudioBuffer, MediaLocation, SampleData, SampleFormat, SourceId, StreamSpec};
use resonate_vault::{
    Compacting, Error, Form, Halt, Keeping, Kept, Reframing, Refusal, Replacing, Taking, Vault,
    VaultFiles, VaultKey,
};

const REQUIRED_BY: &str = "RESONATE_VAULT_TESTS";

macro_rules! passed_over {
    ($($why:tt)*) => {{
        let why = format!($($why)*);

        assert!(
            std::env::var(REQUIRED_BY).as_deref() != Ok("required"),
            "{why}, and {REQUIRED_BY} asks for it"
        );

        eprintln!("skipped: {why}");
    }};
}
const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const FRAMES: usize = 40_000;

static NEXT: AtomicU32 = AtomicU32::new(0);

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        let root = env::temp_dir().join(format!(
            "resonate-vault-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&root).expect("a scratch tree");
        Self { root }
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.join(name);

        fs::write(&path, bytes).expect("a written fixture");
        path
    }

    fn vault(&self) -> Vault {
        Vault::make(self.root.join("vault")).expect("a vault")
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct InMemory {
    source: SourceId,
    bytes: Vec<u8>,
}

impl MediaProvider for InMemory {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, _location: &MediaLocation) -> resonate_codec::Result<Media> {
        Ok(Media {
            stream: Box::new(Reading::new(Cursor::new(self.bytes.clone()))),
            hint: Some(FormatHint::Extension("wav".into())),
        })
    }
}

struct Dropping {
    held: Cursor<Vec<u8>>,
    drops_past: u64,
}

impl Read for Dropping {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.held.position() >= self.drops_past {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionReset,
                "the share went away",
            ));
        }

        let within = (self.drops_past - self.held.position()) as usize;
        let reach = into.len().min(within);
        self.held.read(&mut into[..reach])
    }
}

impl Seek for Dropping {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.held.seek(to)
    }
}

struct DropsFrom {
    source: SourceId,
    bytes: Vec<u8>,
    opened: AtomicU32,
    whole_for: u32,
}

impl MediaProvider for DropsFrom {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, _location: &MediaLocation) -> resonate_codec::Result<Media> {
        let opening = self.opened.fetch_add(1, Ordering::Relaxed);
        let drops_past = if opening < self.whole_for {
            u64::MAX
        } else {
            self.bytes.len() as u64 / 2
        };
        Ok(Media {
            stream: Box::new(Reading::new(Dropping {
                held: Cursor::new(self.bytes.clone()),
                drops_past,
            })),
            hint: Some(FormatHint::Extension("wav".into())),
        })
    }
}

struct Changing {
    source: SourceId,
    first: Vec<u8>,
    later: Vec<u8>,
    opened: AtomicU32,
}

impl MediaProvider for Changing {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, _location: &MediaLocation) -> resonate_codec::Result<Media> {
        let opening = self.opened.fetch_add(1, Ordering::Relaxed);
        let bytes = if opening == 0 {
            &self.first
        } else {
            &self.later
        };
        Ok(Media {
            stream: Box::new(Reading::new(Cursor::new(bytes.clone()))),
            hint: Some(FormatHint::Extension("wav".into())),
        })
    }
}

struct Flipping {
    held: Cursor<Vec<u8>>,
    flag: Arc<AtomicBool>,
    at_byte: u64,
    armed: bool,
}

impl Read for Flipping {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.armed && self.held.position() >= self.at_byte {
            self.flag.store(true, Ordering::Relaxed);
        }
        self.held.read(into)
    }
}

impl Seek for Flipping {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.held.seek(to)
    }
}

struct FlipsOnOpen {
    source: SourceId,
    bytes: Vec<u8>,
    flag: Arc<AtomicBool>,
    opened: AtomicU32,
    flips_from: u32,
}

impl MediaProvider for FlipsOnOpen {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, _location: &MediaLocation) -> resonate_codec::Result<Media> {
        let opening = self.opened.fetch_add(1, Ordering::Relaxed);
        Ok(Media {
            stream: Box::new(Reading::new(Flipping {
                held: Cursor::new(self.bytes.clone()),
                flag: Arc::clone(&self.flag),
                at_byte: self.bytes.len() as u64 / 2,
                armed: opening >= self.flips_from,
            })),
            hint: Some(FormatHint::Extension("wav".into())),
        })
    }
}

fn signal(frames: usize) -> Vec<i32> {
    let mut held = Vec::with_capacity(frames * usize::from(CHANNELS));
    let mut state = 0x1234_5678_u32;

    for at in 0..frames {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

        let noise = ((state >> 16) & 0x7ff) as i32 - 0x400;
        let tone = ((at as f64 * 0.05).sin() * 6000.0) as i32;

        held.push(tone + noise);
        held.push(tone - noise);
    }
    held
}

fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
    into.extend_from_slice(id);
    into.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    into.extend_from_slice(payload);

    if payload.len() % 2 == 1 {
        into.push(0);
    }
}

fn wave(bits: u16, float: bool, data: &[u8], extra: Option<&[u8]>) -> Vec<u8> {
    let block_align = CHANNELS * (bits / 8);
    let mut format = Vec::new();

    format.extend_from_slice(&(if float { 3_u16 } else { 1_u16 }).to_le_bytes());
    format.extend_from_slice(&CHANNELS.to_le_bytes());
    format.extend_from_slice(&RATE.to_le_bytes());
    format.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&bits.to_le_bytes());

    let mut body = Vec::new();

    body.extend_from_slice(b"WAVE");
    chunk(&mut body, b"fmt ", &format);

    if let Some(extra) = extra {
        chunk(&mut body, b"LIST", extra);
    }

    chunk(&mut body, b"data", data);

    let mut whole = Vec::new();

    whole.extend_from_slice(b"RIFF");
    whole.extend_from_slice(&(body.len() as u32).to_le_bytes());
    whole.extend_from_slice(&body);
    whole
}

fn pcm_wave(samples: &[i16], rate: u32, channels: u16) -> Vec<u8> {
    let block_align = channels * 2;
    let mut format = Vec::new();

    format.extend_from_slice(&1_u16.to_le_bytes());
    format.extend_from_slice(&channels.to_le_bytes());
    format.extend_from_slice(&rate.to_le_bytes());
    format.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&16_u16.to_le_bytes());

    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();

    let mut body = Vec::new();

    body.extend_from_slice(b"WAVE");
    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"data", &data);

    let mut whole = Vec::new();

    whole.extend_from_slice(b"RIFF");
    whole.extend_from_slice(&(body.len() as u32).to_le_bytes());
    whole.extend_from_slice(&body);
    whole
}

fn metaflac_digest(path: &Path) -> VaultKey {
    const DIGEST_AT: usize = 26;

    let held = fs::read(path).expect("a FLAC object");
    let digest: [u8; 16] = held[DIGEST_AT..DIGEST_AT + 16]
        .try_into()
        .expect("a STREAMINFO digest");
    VaultKey::of(digest)
}

fn sixteen_bit(samples: &[i32], extra: Option<&[u8]>) -> Vec<u8> {
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| (*sample as i16).to_le_bytes())
        .collect();
    wave(16, false, &data, extra)
}

fn twenty_four_bit(samples: &[i32]) -> Vec<u8> {
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| {
            let widened = sample << 8;
            widened.to_le_bytes()[..3].to_vec()
        })
        .collect();
    wave(24, false, &data, None)
}

fn floating(samples: &[i32]) -> Vec<u8> {
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| (f32::from(*sample as i16) / 32_768.0).to_le_bytes())
        .collect();
    wave(32, true, &data, None)
}

const PAST_A_SINGLE_FLOAT: f64 = 1.0 / (1_u64 << 40) as f64;

fn double_precision(samples: &[i32]) -> Vec<f64> {
    samples
        .iter()
        .map(|sample| f64::from(*sample as i16) / 32_768.0 + PAST_A_SINGLE_FLOAT)
        .collect()
}

fn sixty_four_bit_float(samples: &[f64]) -> Vec<u8> {
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    wave(64, true, &data, None)
}

fn heard_in_full(path: &Path) -> Vec<f64> {
    let sources = Sources::local();
    let location = MediaLocation::local(path);

    let (mut decoder, info) = Decoder::open(&sources, &location).expect("a readable object");

    decoder.hear_in_full();

    let mut block = AudioBuffer::empty(info.spec);
    let mut held = Vec::new();

    while decoder.next_block(&mut block).expect("a decoded block") == DecodeStatus::Decoded {
        held.extend_from_slice(decoder.heard_in_full());
    }
    held
}

fn decoded(path: &Path, format: SampleFormat) -> Vec<i32> {
    decoded_through(&Sources::local(), path, format)
}

fn decoded_through(sources: &Sources, path: &Path, format: SampleFormat) -> Vec<i32> {
    let location = MediaLocation::local(path);
    let (mut decoder, info) = Decoder::open(sources, &location).expect("a readable object");

    decoder.set_output_format(format);

    let spec = StreamSpec::new(info.spec.rate, info.spec.channels, format);
    let mut block = AudioBuffer::empty(spec);
    let mut held = Vec::new();

    while decoder.next_block(&mut block).expect("a decoded block") == DecodeStatus::Decoded {
        match block.data() {
            SampleData::S16(samples) => held.extend(samples.iter().map(|s| i32::from(*s))),
            SampleData::S24(samples) | SampleData::S32(samples) => held.extend_from_slice(samples),

            SampleData::F32(samples) => {
                held.extend(samples.iter().map(|s| s.to_bits().cast_signed()));
            }
        }
    }
    held
}

fn kept(vault: &Vault, sources: &Sources, location: &MediaLocation) -> Kept {
    match vault
        .keep(&Taking {
            sources,
            location,
            span: None,
            renewing: false,
            foretold: None,
            replacing: None,
            halt: Halt::NEVER,
        })
        .expect("a vault that kept it")
    {
        Keeping::Kept(kept) => kept,
        Keeping::Refused(refusal) => panic!("refused: {}", refusal.as_str()),
    }
}

fn picture(width: u32, height: u32) -> CoverArt {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);

    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[
                (x * 7 % 256) as u8,
                (y * 11 % 256) as u8,
                ((x + y) * 3 % 256) as u8,
                255,
            ]);
        }
    }

    let drawn = image::RgbaImage::from_raw(width, height, pixels).expect("a drawn picture");
    let mut written = Cursor::new(Vec::new());

    image::DynamicImage::ImageRgba8(drawn)
        .write_to(&mut written, image::ImageFormat::Png)
        .expect("a written picture");

    CoverArt {
        format: ImageFormat::Png,
        bytes: written.into_inner(),
    }
}

#[test]
fn a_sixteen_bit_source_is_kept_as_flac_and_decodes_back_sample_for_sample() {
    let tree = Tree::new();
    let samples = signal(FRAMES);

    let path = tree.write("sixteen.wav", &sixteen_bit(&samples, None));
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert_eq!(held.form, Form::Flac);
    assert!(!held.deduped);
    assert_eq!(held.frames.get(), FRAMES as u64);
    assert_eq!(held.path.extension().and_then(|e| e.to_str()), Some("flac"));
    assert_eq!(decoded(&held.path, SampleFormat::S16), samples);
    assert!(
        vault
            .verify(&held.path, Form::Flac)
            .expect("a verified object")
    );
}

#[test]
fn a_delivered_stream_is_kept_like_a_file_and_nothing_is_left_in_staging() {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let vault = tree.vault();
    let mut delivery = Cursor::new(sixteen_bit(&samples, None));

    let Keeping::Kept(held) = vault
        .keep_delivered(&mut delivery, "wav")
        .expect("a kept delivery")
    else {
        panic!("a delivery of plain PCM was refused");
    };

    assert_eq!(held.form, Form::Flac);
    assert_eq!(decoded(&held.path, SampleFormat::S16), samples);
    assert_eq!(
        fs::read_dir(vault.root().join("staging"))
            .expect("the staging folder")
            .count(),
        0
    );
}

#[test]
fn a_renewal_under_another_key_is_weighed_against_the_object_it_would_replace() {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let sources = Sources::local();
    let vault = tree.vault();

    let location = MediaLocation::local(tree.write("sixteen.wav", &sixteen_bit(&samples, None)));
    let first = kept(&vault, &sources, &location);
    let renewed = |replacing: Replacing| {
        vault.keep(&Taking {
            sources: &sources,
            location: &location,
            span: None,
            renewing: true,
            foretold: None,
            replacing: Some(replacing),
            halt: Halt::NEVER,
        })
    };
    let elsewhere = VaultKey::read("0123456789abcdef0123456789abcdef").expect("a key");

    assert!(matches!(
        renewed(Replacing {
            key: elsewhere,
            bytes: first.bytes,
            keyed_by_the_pcm_alone: false,
            path: first.path.clone(),
        }),
        Ok(Keeping::Refused(Refusal::NoSmaller))
    ));
    assert!(matches!(
        renewed(Replacing {
            key: elsewhere,
            bytes: first.bytes + 1,
            keyed_by_the_pcm_alone: false,
            path: first.path.clone(),
        }),
        Ok(Keeping::Kept(_))
    ));
    assert!(matches!(
        renewed(Replacing {
            key: first.key,
            bytes: 1,
            keyed_by_the_pcm_alone: false,
            path: first.path.clone(),
        }),
        Ok(Keeping::Kept(_))
    ));
}

#[test]
fn a_renewal_off_a_key_of_the_samples_alone_lands_under_the_sound_at_the_same_weight() {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let sources = Sources::local();
    let vault = tree.vault();

    let location = MediaLocation::local(tree.write("sixteen.wav", &sixteen_bit(&samples, None)));
    let first = kept(&vault, &sources, &location);
    let pcm_alone = metaflac_digest(&first.path);

    let renewed = vault
        .keep(&Taking {
            sources: &sources,
            location: &location,
            span: None,
            renewing: true,
            foretold: None,
            replacing: Some(Replacing {
                key: pcm_alone,
                bytes: first.bytes,
                keyed_by_the_pcm_alone: true,
                path: first.path.clone(),
            }),
            halt: Halt::NEVER,
        })
        .expect("a renewal");

    let Keeping::Kept(renewed) = renewed else {
        panic!("a renewal off a key of the samples alone was refused: {renewed:?}");
    };

    assert_eq!(renewed.key, first.key);
    assert_ne!(renewed.key, pcm_alone);
}

#[test]
fn the_same_samples_at_another_rate_or_count_land_as_objects_of_their_own() {
    let tree = Tree::new();
    let sources = Sources::local();
    let vault = tree.vault();
    let silence = vec![0_i16; FRAMES * usize::from(CHANNELS)];

    let stereo = tree.write("stereo.wav", &pcm_wave(&silence, RATE, CHANNELS));
    let faster = tree.write("faster.wav", &pcm_wave(&silence, RATE * 2, CHANNELS));
    let mono = tree.write("mono.wav", &pcm_wave(&silence, RATE, 1));

    let stereo = kept(&vault, &sources, &MediaLocation::local(&stereo));
    let faster = kept(&vault, &sources, &MediaLocation::local(&faster));
    let mono = kept(&vault, &sources, &MediaLocation::local(&mono));

    assert!(!faster.deduped && !mono.deduped);
    assert_ne!(stereo.key, faster.key);
    assert_ne!(stereo.key, mono.key);
    assert_eq!(
        probe(&sources, &MediaLocation::local(&mono.path))
            .expect("a mono object")
            .spec
            .channel_count()
            .get(),
        1
    );
    assert_eq!(
        probe(&sources, &MediaLocation::local(&faster.path))
            .expect("a faster object")
            .spec
            .rate
            .hz(),
        RATE * 2
    );
    assert!(
        vault
            .verify(&stereo.path, Form::Flac)
            .expect("a verified object")
    );
}

#[test]
fn an_object_under_the_key_that_holds_something_else_is_not_taken_for_it() {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let sources = Sources::local();
    let vault = tree.vault();

    let location = MediaLocation::local(tree.write("sixteen.wav", &sixteen_bit(&samples, None)));
    let first = kept(&vault, &sources, &location);
    let other = tree.write("other.wav", &sixteen_bit(&signal(FRAMES / 2), None));
    let other = kept(&vault, &sources, &MediaLocation::local(&other));

    fs::copy(&other.path, &first.path).expect("an object put where another stood");

    let again = kept(&vault, &sources, &location);

    assert_eq!(again.key, first.key);
    assert!(
        !again.deduped,
        "an object of the same size alone was taken as a dedup hit"
    );
    assert_eq!(decoded(&first.path, SampleFormat::S16), samples);
}

#[test]
fn a_keep_halted_mid_encode_lands_nothing_and_leaves_nothing_in_staging() {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let sources = Sources::local();
    let vault = tree.vault();
    let halted = AtomicBool::new(true);

    for (name, bytes) in [
        ("sixteen.wav", sixteen_bit(&samples, None)),
        ("float.wav", floating(&samples)),
    ] {
        let location = MediaLocation::local(tree.write(name, &bytes));
        let keeping = vault.keep(&Taking {
            sources: &sources,
            location: &location,
            span: None,
            renewing: false,
            foretold: None,
            replacing: None,
            halt: Halt::on(&halted),
        });

        assert!(matches!(keeping, Err(Error::Halted)), "{name}: {keeping:?}");
    }

    assert_eq!(
        fs::read_dir(vault.root().join("staging"))
            .expect("the staging folder")
            .count(),
        0
    );
    assert_eq!(
        fs::read_dir(vault.root().join("audio"))
            .expect("the audio folder")
            .count(),
        0
    );
}

#[test]
fn a_twenty_four_bit_source_is_kept_as_flac_and_decodes_back_sample_for_sample() {
    let tree = Tree::new();
    let samples = signal(FRAMES);

    let path = tree.write("twentyfour.wav", &twenty_four_bit(&samples));
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));
    let widened: Vec<i32> = samples.iter().map(|sample| sample << 8).collect();

    assert_eq!(held.form, Form::Flac);
    assert_eq!(decoded(&held.path, SampleFormat::S24), widened);
    assert!(
        vault
            .verify(&held.path, Form::Flac)
            .expect("a verified object")
    );
}

#[test]
fn an_object_the_vault_wrote_carries_no_tags_and_no_picture() {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let named = b"INFOINAM\x08\x00\x00\x00A title\0".to_vec();

    let path = tree.write("tagged.wav", &sixteen_bit(&samples, Some(&named)));
    let vault = tree.vault();

    let sources = Sources::local();
    let before = probe(&sources, &MediaLocation::local(&path)).expect("a readable source");

    assert_eq!(before.tags.title.as_deref(), Some("A title"));

    let held = kept(&vault, &sources, &MediaLocation::local(&path));
    let after = probe(&sources, &MediaLocation::local(&held.path)).expect("a readable object");

    assert_eq!(after.tags, resonate_codec::TagSet::default());
    assert!(
        resonate_codec::probe_cover_art(&sources, &MediaLocation::local(&held.path))
            .expect("a readable object")
            .is_none()
    );
}

#[test]
fn the_same_audio_in_two_containers_settles_on_one_object() {
    let tree = Tree::new();
    let samples = signal(FRAMES);

    let plain = tree.write("plain.wav", &sixteen_bit(&samples, None));
    let listed = tree.write(
        "listed.wav",
        &sixteen_bit(&samples, Some(b"INFOINAM\x06\x00\x00\x00Named\0")),
    );
    let vault = tree.vault();
    let sources = Sources::local();

    let first = kept(&vault, &sources, &MediaLocation::local(&plain));
    let second = kept(&vault, &sources, &MediaLocation::local(&listed));

    assert_ne!(fs::read(&plain).unwrap(), fs::read(&listed).unwrap());
    assert_eq!(first.key, second.key);
    assert_eq!(first.path, second.path);
    assert!(!first.deduped);
    assert!(second.deduped);
    assert_eq!(vault.holding().expect("a counted vault").objects, 1);
}

#[test]
fn a_float_source_is_kept_as_a_compressed_wave_and_reads_back_bit_for_bit() {
    let tree = Tree::new();
    let samples = signal(FRAMES);

    let path = tree.write("floating.wav", &floating(&samples));
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert_eq!(held.form, Form::Wave);
    assert!(held.path.to_string_lossy().ends_with(".wav.zst"));
    assert!(held.bytes < fs::metadata(&path).unwrap().len());
    assert!(
        vault
            .verify(&held.path, Form::Wave)
            .expect("a verified object")
    );

    let through = Sources::local().and(Arc::new(VaultFiles::over(&vault)));
    let (mut decoder, info) =
        Decoder::open(&through, &MediaLocation::local(&held.path)).expect("a readable object");

    decoder.set_output_format(SampleFormat::F32);

    let spec = StreamSpec::new(info.spec.rate, info.spec.channels, SampleFormat::F32);
    let mut block = AudioBuffer::empty(spec);
    let mut read = Vec::new();

    while decoder.next_block(&mut block).expect("a decoded block") == DecodeStatus::Decoded {
        if let SampleData::F32(held) = block.data() {
            read.extend_from_slice(held);
        }
    }

    let wanted: Vec<f32> = samples
        .iter()
        .map(|sample| f32::from(*sample as i16) / 32_768.0)
        .collect();

    assert_eq!(read, wanted);
}

#[test]
fn a_sixty_four_bit_float_master_is_kept_as_it_came_with_every_bit_of_every_sample() {
    let tree = Tree::new();
    let samples = double_precision(&signal(FRAMES));

    let path = tree.write("doubled.wav", &sixty_four_bit_float(&samples));
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert_eq!(held.form, Form::Kept);
    assert_eq!(held.bits, 64);
    assert!(
        vault
            .verify(&held.path, Form::Kept)
            .expect("a verified object")
    );
    assert_eq!(heard_in_full(&held.path), samples);
}

#[test]
fn a_sixty_four_bit_float_copy_differing_past_a_single_float_is_refused() {
    let tree = Tree::new();
    let vault = tree.vault();

    let mut first = double_precision(&signal(FRAMES));

    let mut later = first.clone();

    first[FRAMES] = 0.5 + PAST_A_SINGLE_FLOAT;
    later[FRAMES] = 0.5 + PAST_A_SINGLE_FLOAT / 2.0;

    let source = SourceId::new("share").expect("a lowercase name");
    let location = MediaLocation::new(source.clone(), "changing/doubled.wav");
    let sources = Sources::local().and(Arc::new(Changing {
        source,
        first: sixty_four_bit_float(&first),
        later: sixty_four_bit_float(&later),
        opened: AtomicU32::new(0),
    }));

    let keeping = vault.keep(&Taking {
        sources: &sources,
        location: &location,
        span: None,
        renewing: false,
        foretold: None,
        replacing: None,
        halt: Halt::NEVER,
    });

    assert_eq!(first[FRAMES] as f32, later[FRAMES] as f32);
    assert!(
        matches!(keeping, Ok(Keeping::Refused(Refusal::NotValidated))),
        "{keeping:?}"
    );
}

#[test]
fn a_kept_object_damaged_to_the_same_length_gives_way_to_the_verified_copy_of_a_second_import() {
    let tree = Tree::new();
    let samples = double_precision(&signal(FRAMES));
    let sources = Sources::local();
    let vault = tree.vault();

    let location = MediaLocation::local(tree.write("doubled.wav", &sixty_four_bit_float(&samples)));
    let first = kept(&vault, &sources, &location);
    let whole = fs::read(&first.path).expect("the kept object");

    let mut damaged = whole.clone();

    let middle = damaged.len() / 2;

    for byte in &mut damaged[middle..middle + 64] {
        *byte ^= 0x5a;
    }

    fs::write(&first.path, &damaged).expect("a damaged object");

    assert_eq!(first.form, Form::Kept);
    assert!(
        !vault
            .verify(&first.path, Form::Kept)
            .expect("a readable object")
    );

    let again = kept(&vault, &sources, &location);

    assert!(
        !again.deduped,
        "an object of the same length was taken as a dedup hit"
    );
    assert_eq!(again.key, first.key);
    assert_eq!(again.path, first.path);
    assert_eq!(fs::read(&again.path).expect("the kept object"), whole);
    assert!(
        vault
            .verify(&again.path, Form::Kept)
            .expect("a verified object")
    );
    assert_eq!(stagings(&vault), 0);

    let intact = kept(&vault, &sources, &location);

    assert!(intact.deduped);
    assert_eq!(intact.path, first.path);
}

fn head_of(vault: &Vault, path: &Path) -> Vec<u8> {
    const HEAD_BYTES: usize = 68;

    let mut head = vec![0; HEAD_BYTES];

    vault
        .offer(path)
        .expect("an offered object")
        .read_exact(&mut head)
        .expect("a readable head");
    head
}

fn damaged_behind_its_head(path: &Path) -> Vec<u8> {
    let whole = fs::read(path).expect("the kept object");

    let mut damaged = whole.clone();

    let at = damaged.len() * 3 / 4;

    for byte in &mut damaged[at..at + 16] {
        *byte ^= 0x5a;
    }

    fs::write(path, &damaged).expect("a damaged object");
    whole
}

fn padded_flac(flac: &[u8], padding: usize) -> Vec<u8> {
    const BLOCK_HEADER_AT: usize = 4;
    const STREAM_INFO_ENDS: usize = 42;
    const LAST_BLOCK: u8 = 0x80;
    const PADDING: u8 = 1;

    let mut held = flac[..STREAM_INFO_ENDS].to_vec();

    held[BLOCK_HEADER_AT] &= !LAST_BLOCK;
    held.push(LAST_BLOCK | PADDING);
    held.extend_from_slice(&(padding as u32).to_be_bytes()[1..]);
    held.resize(held.len() + padding, 0);
    held.extend_from_slice(&flac[STREAM_INFO_ENDS..]);
    held
}

fn restored_over_frames_damaged_behind_an_intact_head(
    vault: &Vault,
    location: &MediaLocation,
    form: Form,
) -> Kept {
    let sources = Sources::local();
    let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);

    let first = kept(vault, &sources, location);
    let head = head_of(vault, &first.path);
    let whole = damaged_behind_its_head(&first.path);

    assert_eq!(first.form, form);
    assert_eq!(head_of(vault, &first.path), head);
    assert!(!vault.verify(&first.path, form).unwrap_or(false));

    let again = kept(vault, &sources, location);

    assert!(
        !again.deduped,
        "an object whose head alone survived was taken as a dedup hit"
    );
    assert_eq!(again.key, first.key);
    assert_eq!(again.path, first.path);
    assert_eq!(fs::read(&again.path).expect("the kept object"), whole);
    assert!(vault.verify(&again.path, form).expect("a verified object"));
    assert_eq!(stagings(vault), 0);

    fs::OpenOptions::new()
        .write(true)
        .open(&again.path)
        .and_then(|file| file.set_modified(long_ago))
        .expect("an object dated long ago");

    let intact = kept(vault, &sources, location);

    assert!(intact.deduped);
    assert_eq!(intact.path, first.path);
    assert_eq!(
        fs::metadata(&intact.path)
            .and_then(|held| held.modified())
            .expect("a dated object"),
        long_ago,
        "an intact object was written again"
    );
    assert_eq!(stagings(vault), 0);
    intact
}

#[test]
fn a_flac_object_damaged_behind_an_intact_head_gives_way_to_the_verified_copy_of_a_second_import() {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let vault = tree.vault();

    let wave = MediaLocation::local(tree.write("sixteen.wav", &sixteen_bit(&samples, None)));
    let from_a_wave = restored_over_frames_damaged_behind_an_intact_head(&vault, &wave, Form::Flac);
    let flac = fs::read(&from_a_wave.path).expect("the kept object");
    let flac = MediaLocation::local(tree.write("padded.flac", &padded_flac(&flac, 4096)));
    let from_a_flac = restored_over_frames_damaged_behind_an_intact_head(&vault, &flac, Form::Flac);

    assert_eq!(from_a_flac.key, from_a_wave.key);
    assert_eq!(decoded(&from_a_flac.path, SampleFormat::S16), samples);
    assert_eq!(vault.holding().expect("a counted vault").objects, 1);
}

#[test]
fn a_packed_wave_damaged_behind_an_intact_head_gives_way_to_the_verified_copy_of_a_second_import() {
    let tree = Tree::new();
    let vault = tree.vault();

    let location = MediaLocation::local(tree.write("floating.wav", &floating(&signal(FRAMES))));
    let restored =
        restored_over_frames_damaged_behind_an_intact_head(&vault, &location, Form::Wave);

    assert!(
        vault
            .verify(&restored.path, Form::Wave)
            .expect("a verified object")
    );
    assert_eq!(vault.holding().expect("a counted vault").objects, 1);
}

#[test]
fn a_wave_already_in_the_vault_is_deduped_before_anything_is_staged() {
    let tree = Tree::new();
    let samples = signal(FRAMES);

    let first = tree.write("first.wav", &floating(&samples));
    let second = tree.write("second.wav", &floating(&samples));
    let vault = tree.vault();
    let staging = vault.root().join("staging");

    let landed = kept(&vault, &Sources::local(), &MediaLocation::local(&first));

    fs::remove_dir_all(&staging).expect("the staging folder goes");
    fs::write(&staging, b"").expect("a file where the staging folder stood");

    let again = vault.keep(&Taking {
        sources: &Sources::local(),
        location: &MediaLocation::local(&second),
        span: None,
        renewing: false,
        foretold: None,
        replacing: None,
        halt: Halt::NEVER,
    });

    let Ok(Keeping::Kept(again)) = again else {
        panic!("{again:?}");
    };

    assert!(again.deduped);
    assert_eq!(again.key, landed.key);
    assert_eq!(again.path, landed.path);
}

#[test]
fn a_wave_whose_source_changes_between_being_weighed_and_being_packed_is_refused_and_leaves_nothing()
 {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let vault = tree.vault();
    let source = SourceId::new("share").expect("a lowercase name");
    let location = MediaLocation::new(source.clone(), "changing/one");

    let sources = Sources::local().and(Arc::new(Changing {
        source,
        first: floating(&samples),
        later: floating(&samples[..samples.len() / 2]),
        opened: AtomicU32::new(0),
    }));

    let keeping = vault.keep(&Taking {
        sources: &sources,
        location: &location,
        span: None,
        renewing: false,
        foretold: None,
        replacing: None,
        halt: Halt::NEVER,
    });

    assert!(
        matches!(keeping, Ok(Keeping::Refused(Refusal::NotValidated))),
        "{keeping:?}"
    );

    for folder in ["staging", "audio"] {
        assert_eq!(
            fs::read_dir(vault.root().join(folder))
                .expect("a vault folder")
                .count(),
            0,
            "{folder}"
        );
    }
}

#[test]
fn a_location_served_out_of_memory_is_kept_like_any_other() {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let vault = tree.vault();

    let source = SourceId::new("memory").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: source.clone(),
        bytes: sixteen_bit(&samples, None),
    }));
    let location = MediaLocation::new(source, "offered/one");

    let held = kept(&vault, &sources, &location);

    assert_eq!(held.form, Form::Flac);
    assert_eq!(decoded(&held.path, SampleFormat::S16), samples);
}

fn photographed(width: u32, height: u32) -> CoverArt {
    let mut state = 0x9e37_79b9_u32;
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);

    for _ in 0..width * height * 3 {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        pixels.push((state >> 24) as u8);
    }

    let mut written = Vec::new();

    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut written, 60)
        .encode(&pixels, width, height, image::ExtendedColorType::Rgb8)
        .expect("a written photograph");

    CoverArt {
        format: ImageFormat::Jpeg,
        bytes: written,
    }
}

#[test]
fn a_cover_reads_back_until_its_bytes_are_damaged_whichever_way_it_was_kept() {
    let tree = Tree::new();
    let vault = tree.vault();

    for art in [photographed(96, 64), picture(33, 21)] {
        let held = vault.keep_cover(&art).expect("a kept cover");

        assert!(vault.verify_cover(&held.path).expect("a readable cover"));

        let mut bytes = fs::read(&held.path).expect("the kept cover");

        let middle = bytes.len() / 2;

        bytes.truncate(middle);
        fs::write(&held.path, &bytes).expect("a writable cover");

        assert!(
            !vault.verify_cover(&held.path).expect("a readable file"),
            "a cut cover read back: {}",
            held.path.display()
        );
    }
}

#[test]
fn a_cover_smaller_as_it_came_than_as_lossless_pixels_is_kept_as_it_came() {
    let tree = Tree::new();
    let vault = tree.vault();
    let art = photographed(16, 16);

    let held = vault.keep_cover(&art).expect("a kept cover");

    assert_eq!(held.path.extension().and_then(|e| e.to_str()), Some("jpg"));
    assert_eq!(held.bytes, art.bytes.len() as u64);
    assert_eq!((held.width, held.height), (16, 16));

    let drawn = vault.picture(&held.path).expect("a drawable cover");

    assert_eq!(
        drawn, art,
        "the picture came back otherwise than it went in"
    );

    let again = vault.keep_cover(&art).expect("a kept cover");

    assert!(again.deduped);
    assert_eq!((again.width, again.height), (16, 16));
    assert_eq!(vault.holding().expect("a counted vault").covers, 1);
}

fn landscape(width: u32, height: u32, quality: u8) -> CoverArt {
    let mut state = 0x9e37_79b9_u32;
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);

    for y in 0..height {
        for x in 0..width {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;

            let grain = (state >> 24) as f32 / 255.0 - 0.5;
            let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
            let sky = 0.55 + 0.35 * (fy * 3.1).cos();

            let hill = 0.5 + 0.4 * ((fx * 5.0).sin() * (fy * 4.0).cos());

            for sample in [
                sky * 0.9 + grain * 0.12,
                hill * 0.8 + grain * 0.12,
                sky + hill * 0.2 + grain * 0.12,
            ] {
                pixels.push((sample.clamp(0.0, 1.0) * 255.0) as u8);
            }
        }
    }

    let mut written = Vec::new();

    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut written, quality)
        .encode(&pixels, width, height, image::ExtendedColorType::Rgb8)
        .expect("a written landscape");

    CoverArt {
        format: ImageFormat::Jpeg,
        bytes: written,
    }
}

fn commented(art: &CoverArt) -> CoverArt {
    const BEHIND_THE_FIRST_SEGMENT: usize = 2 + 2 + 16;

    let comment = b"a cover comment";
    let mut bytes = art.bytes[..BEHIND_THE_FIRST_SEGMENT].to_vec();

    bytes.extend_from_slice(&[0xff, 0xfe]);
    bytes.extend_from_slice(&((comment.len() + 2) as u16).to_be_bytes());
    bytes.extend_from_slice(comment);
    bytes.extend_from_slice(&art.bytes[BEHIND_THE_FIRST_SEGMENT..]);

    CoverArt {
        format: ImageFormat::Jpeg,
        bytes,
    }
}

#[test]
fn a_jpeg_cover_is_kept_as_a_jxl_smaller_than_it_that_hands_back_the_very_jpeg() {
    let tree = Tree::new();
    let vault = tree.vault();
    let art = landscape(320, 240, 85);

    let held = vault.keep_cover(&art).expect("a kept cover");

    assert_eq!(held.path.extension().and_then(|e| e.to_str()), Some("jxl"));
    assert!(held.bytes < art.bytes.len() as u64);
    assert_eq!((held.width, held.height), (320, 240));
    assert!(!held.deduped);

    let drawn = vault.picture(&held.path).expect("a drawable cover");

    assert_eq!(drawn, art, "the JPEG came back otherwise than it went in");

    let again = vault.picture(&held.path).expect("a drawable cover");

    assert_eq!(again, art);

    let repeated = vault.keep_cover(&art).expect("a kept cover");

    assert!(repeated.deduped);
    assert_eq!((repeated.width, repeated.height), (320, 240));
    assert_eq!(repeated.path, held.path);
    assert_eq!(vault.holding().expect("a counted vault").covers, 1);
    assert!(vault.verify_cover(&held.path).expect("a readable cover"));
}

#[test]
fn a_transcoded_cover_with_one_bit_flipped_or_cut_short_no_longer_reads_back() {
    let tree = Tree::new();
    let vault = tree.vault();
    let art = landscape(200, 150, 80);

    let held = vault.keep_cover(&art).expect("a kept cover");
    let whole = fs::read(&held.path).expect("the kept cover");

    assert_eq!(held.path.extension().and_then(|e| e.to_str()), Some("jxl"));

    for at in [whole.len() / 5, whole.len() / 2, whole.len() - 3] {
        let mut flipped = whole.clone();

        flipped[at] ^= 0x10;
        fs::write(&held.path, &flipped).expect("a writable cover");

        assert!(
            !vault.verify_cover(&held.path).expect("a readable file"),
            "a cover with a bit flipped at {at} read back"
        );
        assert!(vault.picture(&held.path).is_err());
    }

    fs::write(&held.path, &whole[..whole.len() / 2]).expect("a writable cover");

    assert!(!vault.verify_cover(&held.path).expect("a readable file"));

    fs::write(&held.path, &whole).expect("a writable cover");

    assert!(vault.verify_cover(&held.path).expect("a readable file"));
    assert_eq!(vault.picture(&held.path).expect("a cover"), art);
}

fn sized_by_its_head(bytes: &[u8], extension: &str) -> (u32, u32) {
    if extension != "jxl" {
        return image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .expect("a guessed format")
            .into_dimensions()
            .expect("a readable head");
    }

    let mut reading = jxl_oxide::JxlImage::builder().build_uninit();

    reading.feed_bytes(bytes).expect("a readable head");
    match reading.try_init().expect("a readable head") {
        jxl_oxide::InitializeResult::Initialized(picture) => (picture.width(), picture.height()),
        jxl_oxide::InitializeResult::NeedMoreData(_) => panic!("a head cut short"),
    }
}

#[test]
fn a_stored_cover_damaged_behind_a_readable_head_is_kept_again_and_an_intact_one_is_left_alone() {
    let tree = Tree::new();
    let vault = tree.vault();
    let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);

    for (art, extension) in [
        (photographed(16, 16), "jpg"),
        (landscape(320, 240, 85), "jxl"),
        (picture(33, 21), "jxl"),
    ] {
        let held = vault.keep_cover(&art).expect("a kept cover");
        let whole = fs::read(&held.path).expect("the kept cover");

        let mut damaged = whole.clone();

        let at = damaged.len() * 3 / 4;

        damaged[at] ^= 0x10;
        fs::write(&held.path, &damaged).expect("a damaged cover");

        assert_eq!(
            held.path.extension().and_then(|held| held.to_str()),
            Some(extension)
        );
        assert_eq!(
            sized_by_its_head(&damaged, extension),
            (held.width, held.height)
        );

        let again = vault.keep_cover(&art).expect("a kept cover");

        assert!(
            !again.deduped,
            "a damaged cover was taken as a dedup hit: {}",
            held.path.display()
        );
        assert_eq!(again.path, held.path);
        assert_eq!((again.width, again.height), (held.width, held.height));
        assert_eq!(fs::read(&again.path).expect("the kept cover"), whole);
        assert!(vault.verify_cover(&again.path).expect("a readable cover"));

        fs::OpenOptions::new()
            .write(true)
            .open(&again.path)
            .and_then(|file| file.set_modified(long_ago))
            .expect("a cover dated long ago");

        let intact = vault.keep_cover(&art).expect("a kept cover");

        assert!(intact.deduped);
        assert_eq!(intact.path, held.path);
        assert_eq!((intact.width, intact.height), (held.width, held.height));
        assert_eq!(
            fs::metadata(&intact.path)
                .and_then(|held| held.modified())
                .expect("a dated cover"),
            long_ago,
            "an intact cover was written again"
        );
    }

    assert_eq!(vault.holding().expect("a counted vault").covers, 3);
    assert_eq!(stagings(&vault), 0);
}

#[test]
fn a_jpeg_the_transcoder_cannot_hand_back_byte_for_byte_stays_a_jpeg() {
    let tree = Tree::new();
    let vault = tree.vault();
    let art = commented(&landscape(320, 240, 85));

    let held = vault.keep_cover(&art).expect("a kept cover");

    assert_eq!(held.path.extension().and_then(|e| e.to_str()), Some("jpg"));
    assert_eq!(held.bytes, art.bytes.len() as u64);
    assert_eq!(vault.picture(&held.path).expect("a cover"), art);
    assert_eq!(
        fs::read_dir(vault.root().join("staging"))
            .expect("staging")
            .count(),
        0
    );
}

#[test]
fn a_cover_read_back_out_of_the_vault_is_the_picture_that_went_in() {
    let tree = Tree::new();
    let vault = tree.vault();
    let art = picture(61, 47);

    let held = vault.keep_cover(&art).expect("a kept cover");

    assert_eq!(held.width, 61);
    assert_eq!(held.height, 47);
    assert!(!held.deduped);
    assert_eq!(held.path.extension().and_then(|e| e.to_str()), Some("jxl"));

    let drawn = vault.picture(&held.path).expect("a drawable cover");

    assert_eq!(drawn.format, ImageFormat::Png);

    let went_in = image::load_from_memory(&art.bytes)
        .expect("a picture")
        .to_rgba8();
    let came_out = image::load_from_memory(&drawn.bytes)
        .expect("a picture")
        .to_rgba8();

    assert_eq!(went_in, came_out);

    let again = vault.keep_cover(&art).expect("a kept cover");

    assert!(again.deduped);
    assert_eq!(vault.holding().expect("a counted vault").covers, 1);
}

#[test]
fn a_cover_whose_bytes_are_not_the_format_it_was_labelled_is_kept_by_what_they_are() {
    let tree = Tree::new();
    let vault = tree.vault();
    let art = CoverArt {
        format: ImageFormat::Jpeg,
        ..picture(61, 47)
    };

    let held = vault.keep_cover(&art).expect("a kept cover");
    let drawn = vault.picture(&held.path).expect("a drawable cover");

    assert_eq!((held.width, held.height), (61, 47));
    assert_eq!(
        image::load_from_memory(&drawn.bytes)
            .expect("a picture")
            .to_rgba8(),
        image::load_from_memory(&art.bytes)
            .expect("a picture")
            .to_rgba8()
    );
}

#[test]
fn an_animated_cover_is_kept_as_it_came_with_every_frame() {
    let tree = Tree::new();
    let vault = tree.vault();
    let mut animated = Vec::new();

    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut animated);

        for shade in [10_u8, 120, 240] {
            let frame = image::RgbaImage::from_fn(40, 30, |x, y| {
                image::Rgba([shade, (x * 6) as u8, (y * 8) as u8, 255])
            });

            encoder
                .encode_frame(image::Frame::new(frame))
                .expect("a written frame");
        }
    }

    let art = CoverArt {
        format: ImageFormat::Gif,
        bytes: animated,
    };

    let held = vault.keep_cover(&art).expect("a kept cover");

    assert_eq!(held.path.extension().and_then(|e| e.to_str()), Some("gif"));
    assert_eq!((held.width, held.height), (40, 30));
    assert_eq!(fs::read(&held.path).expect("the kept cover"), art.bytes);
}

#[test]
fn a_sixteen_bit_cover_lands_as_a_jxl_holding_every_bit() {
    let tree = Tree::new();
    let vault = tree.vault();
    let picture = image::DynamicImage::ImageRgb16(image::ImageBuffer::from_fn(48, 32, |x, y| {
        let grain = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 27;
        image::Rgb([
            (x * 1_000 + grain) as u16,
            (y * 1_500 + grain) as u16,
            ((x + y) * 700 + grain) as u16,
        ])
    }));
    let mut written = Cursor::new(Vec::new());

    picture
        .write_to(&mut written, image::ImageFormat::Png)
        .expect("a written picture");

    let art = CoverArt {
        format: ImageFormat::Png,
        bytes: written.into_inner(),
    };

    let held = vault.keep_cover(&art).expect("a kept cover");

    assert_eq!(held.path.extension().and_then(|e| e.to_str()), Some("jxl"));
    assert!(vault.verify_cover(&held.path).expect("a readable cover"));
    assert!(held.bytes < art.bytes.len() as u64);
}

#[test]
fn a_cover_is_drawn_once_and_a_forgotten_one_is_not_drawn_again_from_memory() {
    let tree = Tree::new();
    let vault = tree.vault();
    let held = vault.keep_cover(&picture(33, 21)).expect("a kept cover");

    let first = vault.picture(&held.path).expect("a drawable cover");

    std::fs::write(&held.path, b"no longer a picture").expect("a meddled cover");

    let second = vault.picture(&held.path).expect("the drawn cover held");

    assert_eq!(first, second);

    assert!(vault.forget(&held.path).expect("a forgotten cover"));
    assert!(vault.picture(&held.path).is_err());
}

#[test]
fn a_renewal_replaces_the_object_standing_under_its_key_only_where_it_comes_out_smaller() {
    let tree = Tree::new();
    let samples = signal(FRAMES);

    let path = tree.write("renewed.wav", &sixteen_bit(&samples, None));
    let vault = tree.vault();
    let location = MediaLocation::local(&path);
    let sources = Sources::local();

    let renewed = || match vault
        .keep(&Taking {
            sources: &sources,
            location: &location,
            span: None,
            renewing: true,
            foretold: None,
            replacing: None,
            halt: Halt::NEVER,
        })
        .expect("a vault that weighed it again")
    {
        Keeping::Kept(kept) => kept,
        Keeping::Refused(refusal) => panic!("refused: {}", refusal.as_str()),
    };

    let first = kept(&vault, &sources, &location);
    let again = renewed();

    assert!(again.deduped);
    assert!(!again.replaced);
    assert_eq!(again.path, first.path);

    let mut padded = fs::read(&first.path).expect("a standing object");

    padded.extend_from_slice(&[0; 4096]);
    fs::write(&first.path, &padded).expect("a heavier standing object");

    let smaller = renewed();

    assert!(smaller.replaced);
    assert!(!smaller.deduped);
    assert_eq!(smaller.path, first.path);
    assert_eq!(smaller.bytes, first.bytes);
    assert_eq!(decoded(&smaller.path, SampleFormat::S16), samples);
}

#[test]
fn an_object_that_has_been_meddled_with_is_not_verified() {
    let tree = Tree::new();
    let samples = signal(FRAMES);

    let path = tree.write("meddled.wav", &sixteen_bit(&samples, None));
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert!(
        vault
            .verify(&held.path, Form::Flac)
            .expect("a verified object")
    );

    let mut bytes = fs::read(&held.path).expect("an object");

    let at = bytes.len() / 2;

    bytes[at] ^= 0xff;
    fs::write(&held.path, &bytes).expect("a meddled object");

    assert!(!vault.verify(&held.path, Form::Flac).unwrap_or(false));

    fs::remove_file(&held.path).expect("an object taken away");

    let gone = vault
        .verify(&held.path, Form::Flac)
        .expect_err("an object that is not there was weighed");

    assert!(
        vault.failed_itself(&gone),
        "an object the vault lost was blamed on what went in: {gone}"
    );
}

#[test]
fn a_packed_wave_that_has_been_meddled_with_is_not_verified() {
    let tree = Tree::new();
    let path = tree.write("meddled.wav", &floating(&signal(FRAMES)));
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert_eq!(held.form, Form::Wave);
    assert!(
        vault
            .verify(&held.path, Form::Wave)
            .expect("a verified object")
    );

    let mut bytes = fs::read(&held.path).expect("an object");

    let at = bytes.len() / 2;

    bytes[at] ^= 0xff;
    fs::write(&held.path, &bytes).expect("a meddled object");

    assert!(!vault.verify(&held.path, Form::Wave).unwrap_or(false));
}

#[test]
fn a_wave_packed_before_the_frames_is_repacked_in_frames_and_reads_back_the_same() {
    let tree = Tree::new();
    let path = tree.write("unframed.wav", &floating(&signal(FRAMES)));
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));
    let unpacked = zstd::decode_all(fs::read(&held.path).expect("an object").as_slice())
        .expect("an object that unpacks");

    fs::write(
        &held.path,
        zstd::encode_all(unpacked.as_slice(), 3).expect("packed as one frame"),
    )
    .expect("an object as an older build packed it");

    assert!(vault.packed_before_the_frames(&held.path).expect("a walk"));
    assert!(
        vault
            .verify(&held.path, Form::Wave)
            .expect("a verified object")
    );

    assert_eq!(
        vault.reframe(&held.path).expect("a repacking"),
        Reframing::Reframed
    );
    assert!(!vault.packed_before_the_frames(&held.path).expect("a walk"));
    assert!(
        vault
            .verify(&held.path, Form::Wave)
            .expect("a verified object")
    );
    assert_eq!(
        zstd::decode_all(fs::read(&held.path).expect("an object").as_slice())
            .expect("an object that unpacks"),
        unpacked
    );
    assert_eq!(
        vault.reframe(&held.path).expect("a repacking"),
        Reframing::AlreadyFramed
    );
    assert!(
        fs::read_dir(tree.root.join("vault").join("staging"))
            .map(|entries| entries.count() == 0)
            .unwrap_or(true),
        "a repacking left something in staging"
    );
}

fn past_what_a_wave_holds() -> Vec<u8> {
    const FAST: u32 = 192_000;
    const DECLARED_BYTES: u32 = 0xF000_0000;

    let block_align = CHANNELS * 2;
    let data = vec![0_u8; FRAMES * usize::from(block_align)];
    let mut format = Vec::new();

    format.extend_from_slice(&1_u16.to_le_bytes());
    format.extend_from_slice(&CHANNELS.to_le_bytes());
    format.extend_from_slice(&FAST.to_le_bytes());
    format.extend_from_slice(&(FAST * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&16_u16.to_le_bytes());

    let mut body = Vec::new();

    body.extend_from_slice(b"WAVE");
    chunk(&mut body, b"fmt ", &format);
    body.extend_from_slice(b"data");
    body.extend_from_slice(&DECLARED_BYTES.to_le_bytes());
    body.extend_from_slice(&data);

    let declared_body = body.len() as u32 - data.len() as u32 + DECLARED_BYTES;
    let mut whole = Vec::new();

    whole.extend_from_slice(b"RIFF");
    whole.extend_from_slice(&declared_body.to_le_bytes());
    whole.extend_from_slice(&body);
    whole
}

#[test]
fn a_source_past_what_a_wave_holds_is_kept_as_it_stands_without_being_staged() {
    let tree = Tree::new();
    let path = tree.write("long.wav", &past_what_a_wave_holds());
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert_eq!(held.form, Form::Kept);
    assert!(held.path.to_string_lossy().ends_with(".wav"));
}

#[test]
fn a_source_that_drops_partway_is_neither_refused_nor_blamed_on_the_vault() {
    let tree = Tree::new();
    let vault = tree.vault();
    let source = SourceId::new("share").expect("a lowercase name");
    let location = MediaLocation::new(source.clone(), "long/one");
    let dropping = |whole_for: u32| {
        let provider = Arc::new(DropsFrom {
            source: source.clone(),
            bytes: past_what_a_wave_holds(),
            opened: AtomicU32::new(0),
            whole_for,
        });
        let sources = Sources::local().and(Arc::clone(&provider) as Arc<dyn MediaProvider>);
        (provider, sources)
    };

    let taken = |sources: &Sources| {
        vault.keep(&Taking {
            sources,
            location: &location,
            span: None,
            renewing: false,
            foretold: None,
            replacing: None,
            halt: Halt::NEVER,
        })
    };

    let (whole, sources) = dropping(u32::MAX);
    let held = taken(&sources).expect("a source that never drops is kept");

    assert!(matches!(
        held,
        Keeping::Kept(Kept {
            form: Form::Kept,
            ..
        })
    ));

    let opened_to_keep = whole.opened.load(Ordering::Relaxed);

    let (_, sources) = dropping(0);
    let mid_decode = taken(&sources).expect_err("a source dropping while decoded is not refused");

    assert!(!vault.failed_itself(&mid_decode), "{mid_decode}");

    let (_, sources) = dropping(opened_to_keep - 1);
    let mid_copy = taken(&sources).expect_err("a source dropping while copied is not kept");

    assert!(
        matches!(&mid_copy, resonate_vault::Error::Source { location: named, .. } if *named == location),
        "{mid_copy:?}"
    );
    assert!(!vault.failed_itself(&mid_copy), "{mid_copy}");
}

#[test]
fn a_cancel_is_heard_while_a_source_is_decoded_for_its_digest_and_while_it_is_copied_as_it_came() {
    let tree = Tree::new();
    let vault = tree.vault();
    let source = SourceId::new("share").expect("a lowercase name");
    let location = MediaLocation::new(source.clone(), "long/one");
    let flag = Arc::new(AtomicBool::new(false));

    let flipping = |flips_from: u32| {
        flag.store(false, Ordering::Relaxed);

        let provider = Arc::new(FlipsOnOpen {
            source: source.clone(),
            bytes: past_what_a_wave_holds(),
            flag: Arc::clone(&flag),
            opened: AtomicU32::new(0),
            flips_from,
        });
        let sources = Sources::local().and(Arc::clone(&provider) as Arc<dyn MediaProvider>);
        (provider, sources)
    };
    let taken = |sources: &Sources| {
        vault.keep(&Taking {
            sources,
            location: &location,
            span: None,
            renewing: false,
            foretold: None,
            replacing: None,
            halt: Halt::on(&flag),
        })
    };

    let (never, sources) = flipping(u32::MAX);

    assert!(matches!(taken(&sources), Ok(Keeping::Kept(_))));

    let opened_to_keep = never.opened.load(Ordering::Relaxed);

    let (_, sources) = flipping(0);
    let mid_decode = taken(&sources);

    assert!(matches!(mid_decode, Err(Error::Halted)), "{mid_decode:?}");

    let (_, sources) = flipping(opened_to_keep - 1);
    let mid_copy = taken(&sources);

    assert!(matches!(mid_copy, Err(Error::Halted)), "{mid_copy:?}");

    assert_eq!(
        fs::read_dir(vault.root().join("staging"))
            .expect("the staging folder")
            .count(),
        0
    );
}

#[test]
fn the_file_the_vault_read_is_left_exactly_as_it_was() {
    let tree = Tree::new();
    let samples = signal(FRAMES);
    let bytes = sixteen_bit(&samples, Some(b"INFOINAM\x06\x00\x00\x00Named\0"));

    let path = tree.write("untouched.wav", &bytes);
    let before = fs::metadata(&path).expect("a source file");
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));
    let after = fs::metadata(&path).expect("a source file");

    assert!(held.path.starts_with(vault.root()));
    assert_eq!(fs::read(&path).expect("a source file"), bytes);
    assert_eq!(before.len(), after.len());
    assert_eq!(
        before.modified().expect("a stamp"),
        after.modified().expect("a stamp")
    );
}

#[test]
fn nothing_outside_the_vault_is_read_or_taken_away() {
    let tree = Tree::new();
    let outside = tree.write("outside.wav", b"not the vault's to touch");
    let vault = tree.vault();

    assert!(!vault.holds(&outside));
    assert!(vault.forget(&outside).is_err());
    assert!(vault.picture(&outside).is_err());
    assert!(vault.verify(&outside, Form::Flac).is_err());
    assert_eq!(
        fs::read(&outside).expect("a file left alone"),
        b"not the vault's to touch"
    );
}

fn reference_tools() -> bool {
    let found = Command::new("flac")
        .arg("--version")
        .output()
        .is_ok_and(|answered| answered.status.success());

    if !found {
        passed_over!("no flac to weigh what this build wrote");
    }
    found
}

#[test]
fn the_reference_decoder_reads_what_this_build_wrote_without_a_complaint() {
    if !reference_tools() {
        return;
    }

    let tree = Tree::new();
    let samples = signal(FRAMES);

    let path = tree.write("weighed.wav", &sixteen_bit(&samples, None));
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    let tested = Command::new("flac")
        .args(["--test", "--silent", "--warnings-as-errors"])
        .arg(&held.path)
        .output()
        .expect("a reference decoder");

    assert!(
        tested.status.success(),
        "{}",
        String::from_utf8_lossy(&tested.stderr)
    );

    let theirs = tree.root.join("theirs.flac");
    let encoded = Command::new("flac")
        .args(["--silent", "--force", "-8", "-o"])
        .arg(&theirs)
        .arg(&path)
        .output()
        .expect("a reference encoder");

    assert!(encoded.status.success());

    let ours = fs::metadata(&held.path).expect("an object").len();
    let reference = fs::metadata(&theirs).expect("a reference object").len();

    assert!(
        ours <= reference,
        "this build wrote {ours} bytes where flac -8 wrote {reference}"
    );
}

fn noise(frames: usize) -> Vec<i32> {
    let mut held = Vec::with_capacity(frames * usize::from(CHANNELS));
    let mut state = 0x9e37_79b9_u32;

    for _ in 0..frames * usize::from(CHANNELS) {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        held.push((state >> 8) as i32 - 0x0080_0000);
    }
    held
}

fn raw_twenty_four_bit(samples: &[i32]) -> Vec<u8> {
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes()[..3].to_vec())
        .collect();
    wave(24, false, &data, None)
}

#[test]
fn an_object_is_never_larger_than_the_file_it_came_from() {
    let tree = Tree::new();
    let bytes = raw_twenty_four_bit(&noise(FRAMES));

    let path = tree.write("incompressible.wav", &bytes);
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert_eq!(held.form, Form::Kept);
    assert!(
        held.bytes <= bytes.len() as u64,
        "the vault wrote {} bytes where the source held {}",
        held.bytes,
        bytes.len()
    );
    assert_eq!(fs::read(&held.path).expect("an object"), bytes);
    assert_eq!(decoded(&held.path, SampleFormat::S24), noise(FRAMES));
}

fn surround(channels: u16, mask: u32, rate: u32, frames: usize) -> Vec<u8> {
    const EXTENSIBLE: u16 = 0xFFFE;
    const EXTENSION_BYTES: u16 = 22;
    const PCM_SUBFORMAT: [u8; 16] = [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b,
        0x71,
    ];
    const BITS: u16 = 16;

    let block_align = channels * (BITS / 8);
    let mut format = Vec::new();

    format.extend_from_slice(&EXTENSIBLE.to_le_bytes());
    format.extend_from_slice(&channels.to_le_bytes());
    format.extend_from_slice(&rate.to_le_bytes());
    format.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&BITS.to_le_bytes());
    format.extend_from_slice(&EXTENSION_BYTES.to_le_bytes());
    format.extend_from_slice(&BITS.to_le_bytes());
    format.extend_from_slice(&mask.to_le_bytes());
    format.extend_from_slice(&PCM_SUBFORMAT);

    let mut data = Vec::with_capacity(frames * usize::from(block_align));

    for at in 0..frames {
        for lane in 0..channels {
            let tone = ((at as f64 * 0.01 * f64::from(lane + 1)).sin() * 4000.0) as i16;

            data.extend_from_slice(&tone.to_le_bytes());
        }
    }

    let mut body = Vec::new();

    body.extend_from_slice(b"WAVE");
    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"data", &data);

    let mut whole = Vec::new();

    whole.extend_from_slice(b"RIFF");
    whole.extend_from_slice(&(body.len() as u32).to_le_bytes());
    whole.extend_from_slice(&body);
    whole
}

fn thirty_two_bits_declaring_twenty_four(samples: &[i32]) -> Vec<u8> {
    const EXTENSIBLE: u16 = 0xFFFE;
    const EXTENSION_BYTES: u16 = 22;
    const STEREO: u32 = 0x3;
    const PCM_SUBFORMAT: [u8; 16] = [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b,
        0x71,
    ];
    const BITS: u16 = 32;
    const VALID_BITS: u16 = 24;

    let block_align = CHANNELS * (BITS / 8);
    let mut format = Vec::new();

    format.extend_from_slice(&EXTENSIBLE.to_le_bytes());
    format.extend_from_slice(&CHANNELS.to_le_bytes());
    format.extend_from_slice(&RATE.to_le_bytes());
    format.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&BITS.to_le_bytes());
    format.extend_from_slice(&EXTENSION_BYTES.to_le_bytes());
    format.extend_from_slice(&VALID_BITS.to_le_bytes());
    format.extend_from_slice(&STEREO.to_le_bytes());
    format.extend_from_slice(&PCM_SUBFORMAT);

    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();

    let mut body = Vec::new();

    body.extend_from_slice(b"WAVE");
    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"data", &data);

    let mut whole = Vec::new();

    whole.extend_from_slice(b"RIFF");
    whole.extend_from_slice(&(body.len() as u32).to_le_bytes());
    whole.extend_from_slice(&body);
    whole
}

#[test]
fn a_wider_source_declaring_fewer_bits_is_narrowed_only_where_every_bit_dropped_is_zero() {
    const LIVE_EVERY: usize = 997;

    let tree = Tree::new();
    let vault = tree.vault();

    let padded: Vec<i32> = signal(FRAMES).iter().map(|sample| sample << 16).collect();
    let mut live = padded.clone();

    for sample in live.iter_mut().step_by(LIVE_EVERY) {
        *sample |= 1;
    }

    let padded_at = tree.write(
        "padded.wav",
        &thirty_two_bits_declaring_twenty_four(&padded),
    );
    let live_at = tree.write("live.wav", &thirty_two_bits_declaring_twenty_four(&live));

    let narrowed = kept(&vault, &Sources::local(), &MediaLocation::local(&padded_at));
    let widened = vault.keep(&Taking {
        sources: &Sources::local(),
        location: &MediaLocation::local(&live_at),
        span: None,
        renewing: false,
        foretold: Some(narrowed.key),
        replacing: None,
        halt: Halt::NEVER,
    });
    let Ok(Keeping::Kept(widened)) = widened else {
        panic!("the live source was not kept: {widened:?}");
    };

    assert_eq!(narrowed.form, Form::Flac);
    assert_eq!(narrowed.bits, 24);
    assert_eq!(decoded(&narrowed.path, SampleFormat::S32), padded);
    assert_ne!(widened.form, Form::Flac);
    assert_eq!(widened.bits, 32);
    assert_eq!(
        decoded_through(
            &Sources::local().and(Arc::new(VaultFiles::over(&vault))),
            &widened.path,
            SampleFormat::S32
        ),
        live
    );
    assert!(
        vault
            .verify(&widened.path, widened.form)
            .expect("a verified object")
    );
}

#[test]
fn an_object_an_older_build_narrowed_past_live_bits_is_renewed_whole_while_its_source_stands() {
    const LIVE_EVERY: usize = 997;

    let tree = Tree::new();
    let vault = tree.vault();

    let mut state = 0x9e37_79b9_u32;

    let mut grain = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 24) as i32
    };

    let padded: Vec<i32> = signal(FRAMES)
        .iter()
        .map(|sample| ((sample << 8) | grain()) << 8)
        .collect();
    let mut live = padded.clone();

    for sample in live.iter_mut().step_by(LIVE_EVERY) {
        *sample |= 1;
    }

    let as_an_older_build_narrowed_it = tree.write(
        "narrowed.wav",
        &thirty_two_bits_declaring_twenty_four(&padded),
    );
    let live_at = tree.write("live.wav", &thirty_two_bits_declaring_twenty_four(&live));
    let location = MediaLocation::local(&live_at);
    let sources = Sources::local();

    let narrowed = kept(
        &vault,
        &sources,
        &MediaLocation::local(&as_an_older_build_narrowed_it),
    );
    let renewing = || {
        vault.keep(&Taking {
            sources: &sources,
            location: &location,
            span: None,
            renewing: true,
            foretold: None,
            replacing: Some(Replacing {
                key: narrowed.key,
                bytes: narrowed.bytes,
                keyed_by_the_pcm_alone: false,
                path: narrowed.path.clone(),
            }),
            halt: Halt::NEVER,
        })
    };

    let renewed = renewing();
    let Ok(Keeping::Kept(renewed)) = renewed else {
        panic!("the narrowed object was kept over its whole source: {renewed:?}");
    };

    assert_eq!(narrowed.form, Form::Flac);
    assert_eq!(decoded(&narrowed.path, SampleFormat::S32), padded);
    assert_ne!(renewed.key, narrowed.key);
    assert!(
        renewed.bytes > narrowed.bytes,
        "the renewal would have won on its size alone"
    );
    assert_eq!(renewed.bits, 32);
    assert_eq!(
        decoded_through(
            &Sources::local().and(Arc::new(VaultFiles::over(&vault))),
            &renewed.path,
            SampleFormat::S32
        ),
        live
    );

    fs::remove_file(&live_at).expect("the source goes");

    assert!(renewing().is_err());
    assert!(narrowed.path.is_file());
    assert_eq!(decoded(&narrowed.path, SampleFormat::S32), padded);
}

#[test]
fn a_surround_source_is_kept_with_the_speakers_it_names() {
    const QUAD: u32 = 0x33;
    const TWO_POINT_ONE: u32 = 0x0B;
    const SIDE_FIVE_POINT_ONE: u32 = 0x60F;
    const FIVE_POINT_ONE: u32 = 0x3F;
    const PAST_WHAT_FLAC_HOLDS: u32 = 192_000;

    let tree = Tree::new();
    let vault = tree.vault();
    let sources = Sources::local();

    for (name, channels, mask, rate, frames, carried_by_flac) in [
        ("quad.wav", 4, QUAD, RATE, FRAMES, true),
        ("two-one.wav", 3, TWO_POINT_ONE, RATE, FRAMES, false),
        ("side.wav", 6, SIDE_FIVE_POINT_ONE, RATE, FRAMES, false),
        (
            "five-one.wav",
            6,
            FIVE_POINT_ONE,
            PAST_WHAT_FLAC_HOLDS,
            FRAMES + 1,
            false,
        ),
    ] {
        let path = tree.write(name, &surround(channels, mask, rate, frames));
        let location = MediaLocation::local(&path);
        let went_in = probe(&sources, &location).expect("a readable source");

        let held = kept(&vault, &sources, &location);

        assert_eq!(
            held.form == Form::Flac,
            carried_by_flac,
            "{name} was kept as {:?}",
            held.form
        );

        let came_out = probe(
            &Sources::local().and(Arc::new(VaultFiles::over(&vault))),
            &MediaLocation::local(&held.path),
        )
        .expect("a readable object");

        assert_eq!(
            came_out.speakers, went_in.speakers,
            "{name} came back with other speakers than it went in with"
        );
        assert_eq!(came_out.spec.channels, went_in.spec.channels);
    }
}

#[test]
fn a_source_wider_than_flac_holds_is_kept_as_it_stands_and_heard_through_the_copy() {
    const TEN_CHANNELS: u16 = 10;
    const TEN_SPEAKERS: u32 = 0x3FF;

    let tree = Tree::new();
    let file = surround(TEN_CHANNELS, TEN_SPEAKERS, RATE, FRAMES);

    let path = tree.write("ten.wav", &file);
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert_eq!(held.form, Form::Kept);
    assert_eq!(fs::read(&held.path).expect("an object"), file);
    assert_eq!(
        decoded(&held.path, SampleFormat::S16),
        decoded(&path, SampleFormat::S16)
    );
}

#[test]
fn a_wave_that_would_come_out_no_smaller_is_given_up_on_and_the_source_kept() {
    const HIGH_RATE: u32 = 192_000;
    const RATE_AT: std::ops::Range<usize> = 24..28;
    const BYTES_A_SECOND_AT: std::ops::Range<usize> = 28..32;

    let tree = Tree::new();
    let mut state = 0x9e37_79b9_u32;

    let noise: Vec<i32> = (0..FRAMES * usize::from(CHANNELS))
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            i32::from(state as i16)
        })
        .collect();
    let mut file = sixteen_bit(&noise, None);

    file[RATE_AT].copy_from_slice(&HIGH_RATE.to_le_bytes());
    file[BYTES_A_SECOND_AT].copy_from_slice(&(HIGH_RATE * u32::from(CHANNELS) * 2).to_le_bytes());

    let path = tree.write("noise.wav", &file);
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert_eq!(held.form, Form::Kept);
    assert_eq!(fs::read(&held.path).expect("an object"), file);
    assert_eq!(
        fs::read_dir(vault.root().join("staging"))
            .expect("the staging folder")
            .count(),
        0,
        "a compression given up on left its staging behind"
    );
    assert!(
        fs::read_dir(vault.root().join("audio"))
            .expect("the audio folder")
            .flatten()
            .flat_map(|fanned| fs::read_dir(fanned.path()).expect("a fanned folder"))
            .flatten()
            .all(|object| object.path() == held.path),
        "a wave object was landed beside the kept source"
    );
}

#[test]
fn a_kept_wave_sheds_the_tags_its_chunks_carry_and_keeps_every_sample() {
    const HIGH_RATE: u32 = 192_000;
    const RATE_AT: std::ops::Range<usize> = 24..28;
    const BYTES_A_SECOND_AT: std::ops::Range<usize> = 28..32;
    const RIFF_SIZE_AT: std::ops::Range<usize> = 4..8;

    let tree = Tree::new();
    let mut state = 0x2545_f491_u32;

    let noise: Vec<i32> = (0..FRAMES * usize::from(CHANNELS))
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            i32::from(state as i16)
        })
        .collect();
    let mut file = sixteen_bit(&noise, None);

    file[RATE_AT].copy_from_slice(&HIGH_RATE.to_le_bytes());
    file[BYTES_A_SECOND_AT].copy_from_slice(&(HIGH_RATE * u32::from(CHANNELS) * 2).to_le_bytes());

    let bare = file.clone();
    let info = b"INFOINAM\x07\0\0\0Slow Water\0";

    file.extend_from_slice(b"LIST");
    file.extend_from_slice(&(info.len() as u32).to_le_bytes());
    file.extend_from_slice(info);

    let declared = (file.len() - 8) as u32;

    file[RIFF_SIZE_AT].copy_from_slice(&declared.to_le_bytes());

    let path = tree.write("tagged.wav", &file);
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    assert_eq!(held.form, Form::Kept);
    assert_eq!(fs::read(&held.path).expect("an object"), bare);
    assert_eq!(fs::read(&path).expect("the tagged file"), file);
    assert_eq!(
        decoded(&held.path, SampleFormat::S16),
        decoded(&path, SampleFormat::S16)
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

#[test]
fn a_source_with_a_packet_that_will_not_decode_is_not_kept() {
    const SPOILED: usize = 20;

    let tree = Tree::new();
    let source = tree.write("tone.wav", &sixteen_bit(&signal(FRAMES), None));
    let path = tree.root.join("spoiled.mp3");

    let encoded = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(&source)
        .args(["-c:a", "libmp3lame", "-b:a", "128k"])
        .args(["-write_xing", "0", "-id3v2_version", "0"])
        .arg(&path)
        .status();

    if !encoded.is_ok_and(|status| status.success()) {
        passed_over!("no ffmpeg with libmp3lame to write an MP3");
        return;
    }

    let mut bytes = fs::read(&path).expect("the encoded file");

    let Some(header) = frame_at(&bytes, SPOILED) else {
        passed_over!("ffmpeg wrote frames this walk does not read");
        return;
    };
    let protected = bytes[header + 1] & 1 == 0;

    let side = header + SIDE_INFO_AFTER + if protected { 2 } else { 0 };

    bytes[side + 4] = BIG_VALUES_PAST_THE_GREATEST;
    bytes[side + 5] |= 0x80;
    fs::write(&path, &bytes).expect("a writable temporary file");

    let vault = tree.vault();

    let keeping = vault.keep(&Taking {
        sources: &Sources::local(),
        location: &MediaLocation::local(&path),
        span: None,
        renewing: false,
        foretold: None,
        replacing: None,
        halt: Halt::NEVER,
    });

    assert!(
        matches!(
            keeping,
            Ok(Keeping::Refused(Refusal::NotValidated)) | Err(_)
        ),
        "a source with a hole in it was kept: {:?}",
        keeping.map(|kept| matches!(kept, Keeping::Kept(_)))
    );
}

#[test]
fn a_kept_mp3_sheds_its_tags_and_keeps_every_frame_it_decodes_to() {
    const ID3V1_BYTES: usize = 128;

    let tree = Tree::new();
    let source = tree.write("tone.wav", &sixteen_bit(&signal(FRAMES), None));
    let path = tree.root.join("tagged.mp3");

    let encoded = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(&source)
        .args(["-c:a", "libmp3lame", "-b:a", "128k", "-write_id3v1", "1"])
        .args([
            "-metadata",
            "title=Slow Water",
            "-metadata",
            "artist=Example Band",
        ])
        .arg(&path)
        .status();

    if !encoded.is_ok_and(|status| status.success()) {
        passed_over!("no ffmpeg with libmp3lame to write a tagged MP3");
        return;
    }

    let before = fs::read(&path).expect("the tagged file");

    assert!(before.starts_with(b"ID3"));
    assert!(before[before.len() - ID3V1_BYTES..].starts_with(b"TAG"));

    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    let object = fs::read(&held.path).expect("an object");

    assert_eq!(held.form, Form::Kept);
    assert!(!object.starts_with(b"ID3"), "the leading tag was kept");
    assert!(
        !object[object.len() - ID3V1_BYTES..].starts_with(b"TAG"),
        "the trailing tag was kept"
    );
    assert!(object.len() < before.len());
    assert_eq!(
        decoded(&held.path, SampleFormat::S16),
        decoded(&path, SampleFormat::S16)
    );
    assert_eq!(fs::read(&path).expect("the tagged file"), before);
    assert!(
        probe(&Sources::local(), &MediaLocation::local(&held.path))
            .expect("a probe of the object")
            .tags
            .title
            .is_none()
    );
}

fn a_tagged_ogg(tree: &Tree, codec: &str, named: &str) -> Option<PathBuf> {
    let source = tree.write("tone.wav", &sixteen_bit(&signal(FRAMES), None));
    let path = tree.root.join(named);
    let told = format!("comment={}", "a long note ".repeat(9_000));

    let encoded = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(&source)
        .args(["-c:a", codec, "-b:a", "96k"])
        .args([
            "-metadata",
            "title=Slow Water",
            "-metadata",
            "artist=Example Band",
        ])
        .args(["-metadata", &told])
        .arg(&path)
        .status();
    encoded.is_ok_and(|status| status.success()).then_some(path)
}

fn ogg_checksum(page: &[u8]) -> u32 {
    let mut held = 0_u32;

    for (at, byte) in page.iter().enumerate() {
        let byte = if (22..26).contains(&at) { 0 } else { *byte };

        held ^= u32::from(byte) << 24;

        for _ in 0..8 {
            held = if held & 0x8000_0000 == 0 {
                held << 1
            } else {
                (held << 1) ^ 0x04c1_1db7
            };
        }
    }
    held
}

fn ogg_sequences_and_checksums_hold(bytes: &[u8]) -> bool {
    let mut at = 0;
    let mut next = 0_u32;

    while at < bytes.len() {
        let Some(header) = bytes.get(at..at + 27) else {
            return false;
        };

        if !header.starts_with(b"OggS") {
            return false;
        }

        let segments = usize::from(header[26]);
        let Some(lacing) = bytes.get(at + 27..at + 27 + segments) else {
            return false;
        };

        let length = 27 + segments + lacing.iter().map(|lace| usize::from(*lace)).sum::<usize>();
        let sequence = u32::from_le_bytes(header[18..22].try_into().expect("four bytes"));
        let stamped = u32::from_le_bytes(header[22..26].try_into().expect("four bytes"));

        if sequence != next || ogg_checksum(&bytes[at..at + length]) != stamped {
            return false;
        }

        next += 1;
        at += length;
    }
    at == bytes.len()
}

fn sheds_its_comments_and_decodes_alike(codec: &str, named: &str) {
    let tree = Tree::new();
    let Some(path) = a_tagged_ogg(&tree, codec, named) else {
        passed_over!("no ffmpeg with {codec} to write a tagged Ogg stream");
        return;
    };
    let before = fs::read(&path).expect("the tagged file");
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    let object = fs::read(&held.path).expect("an object");

    assert_eq!(held.form, Form::Kept);
    assert!(
        object.len() + 90_000 < before.len(),
        "{} bytes kept of {}",
        object.len(),
        before.len()
    );
    assert!(
        !object.windows(6).any(|window| window == b"Slow Water"),
        "a comment was kept"
    );
    assert!(ogg_sequences_and_checksums_hold(&object));
    assert_eq!(
        decoded(&held.path, SampleFormat::F32),
        decoded(&path, SampleFormat::F32)
    );
    assert_eq!(fs::read(&path).expect("the tagged file"), before);

    let probed =
        probe(&Sources::local(), &MediaLocation::local(&held.path)).expect("a probe of the object");

    assert!(probed.tags.title.is_none());
    assert!(probed.tags.artist.is_none());
}

#[test]
fn a_kept_ogg_vorbis_sheds_its_comments_and_keeps_every_packet_it_decodes_to() {
    sheds_its_comments_and_decodes_alike("libvorbis", "tagged.ogg");
}

#[test]
fn a_kept_ogg_opus_sheds_its_tags_and_keeps_every_packet_it_decodes_to() {
    sheds_its_comments_and_decodes_alike("libopus", "tagged.opus");
}

fn blanks_its_tags_and_decodes_alike(codec: &str, named: &str) {
    let tree = Tree::new();
    let path = tree.root.join(named);
    let encoded = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg("sine=frequency=997:sample_rate=44100:duration=2")
        .args(["-ac", "2", "-c:a", codec, "-b:a", "96k"])
        .args([
            "-metadata",
            "title=Slow Water",
            "-metadata",
            "artist=Example Band",
            "-metadata:s:a:0",
            "title=Narration",
            "-metadata",
        ])
        .arg(format!("comment={}", "a long note ".repeat(4_000)))
        .arg(&path)
        .status();

    if !encoded.is_ok_and(|status| status.success()) {
        passed_over!("no ffmpeg with {codec} to write a tagged {named}");
        return;
    }

    let before = fs::read(&path).expect("the tagged file");
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    let object = fs::read(&held.path).expect("an object");

    assert_eq!(held.form, Form::Kept);
    assert!(object.len() <= before.len());
    assert!(
        !object.windows(6).any(|window| window == b"Slow Water"),
        "a tag was kept"
    );
    assert!(
        !object.windows(9).any(|window| window == b"Narration"),
        "a track's name was kept"
    );
    assert!(
        !object.windows(9).any(|window| window == b"long note"),
        "a comment was kept"
    );
    assert_eq!(
        decoded(&held.path, SampleFormat::F32),
        decoded(&path, SampleFormat::F32)
    );
    assert_eq!(fs::read(&path).expect("the tagged file"), before);

    let probed =
        probe(&Sources::local(), &MediaLocation::local(&held.path)).expect("a probe of the object");

    assert!(probed.tags.title.is_none());
    assert!(probed.tags.artist.is_none());
}

#[test]
fn a_kept_mp4_blanks_the_tags_its_movie_holds_and_keeps_every_sample_it_decodes_to() {
    blanks_its_tags_and_decodes_alike("aac", "tagged.m4a");
}

#[test]
fn a_kept_matroska_blanks_its_tags_and_keeps_every_sample_it_decodes_to() {
    blanks_its_tags_and_decodes_alike("libvorbis", "tagged.mka");
}

#[test]
fn a_kept_ogg_flac_sheds_its_comment_and_keeps_every_frame_it_decodes_to() {
    let tree = Tree::new();
    let path = tree.root.join("tagged.oga");
    let told = format!("comment={}", "a long note ".repeat(9_000));

    let encoded = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg("sine=frequency=997:sample_rate=192000:duration=1")
        .args(["-f", "lavfi", "-i"])
        .arg("anoisesrc=amplitude=0.0002:sample_rate=192000:duration=1:seed=7")
        .args(["-filter_complex", "amix=inputs=2:normalize=0"])
        .args(["-ac", "2", "-c:a", "flac", "-sample_fmt", "s32"])
        .args(["-metadata", "title=Slow Water", "-metadata", &told])
        .arg(&path)
        .status();

    if !encoded.is_ok_and(|status| status.success()) {
        passed_over!("no ffmpeg to write a tagged Ogg FLAC stream");
        return;
    }

    let before = fs::read(&path).expect("the tagged file");
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    let object = fs::read(&held.path).expect("an object");

    assert_eq!(held.form, Form::Kept);
    assert!(
        object.len() + 100_000 < before.len(),
        "{} bytes kept of {}",
        object.len(),
        before.len()
    );
    assert!(
        !object.windows(6).any(|window| window == b"Slow Water"),
        "a comment was kept"
    );
    assert!(ogg_sequences_and_checksums_hold(&object));
    assert_eq!(
        decoded(&held.path, SampleFormat::S32),
        decoded(&path, SampleFormat::S32)
    );
    assert_eq!(fs::read(&path).expect("the tagged file"), before);

    let probed =
        probe(&Sources::local(), &MediaLocation::local(&held.path)).expect("a probe of the object");

    assert!(probed.tags.title.is_none());
}

const RACERS: usize = 8;
const SWEEPS_WHILE_KEEPING: usize = 64;
const ROUNDS: usize = 40;
const RACED_FRAMES: usize = 4_000;

fn keeping(vault: &Vault, location: &MediaLocation, renewing: bool) -> Keeping {
    vault
        .keep(&Taking {
            sources: &Sources::local(),
            location,
            span: None,
            renewing,
            foretold: None,
            replacing: None,
            halt: Halt::NEVER,
        })
        .expect("a vault that kept it")
}

fn stagings(vault: &Vault) -> usize {
    fs::read_dir(vault.root().join("staging"))
        .expect("a staging folder")
        .count()
}

fn racing_copies(tree: &Tree, bytes: &[u8]) -> Vec<MediaLocation> {
    (0..RACERS)
        .map(|nth| MediaLocation::local(tree.write(&format!("copy-{nth}.wav"), bytes)))
        .collect()
}

fn landed_once(kept: Vec<Kept>) -> Kept {
    assert_eq!(kept.iter().filter(|kept| !kept.deduped).count(), 1);
    assert!(kept.iter().all(|other| other.key == kept[0].key));
    assert!(kept.iter().all(|other| other.path == kept[0].path));

    kept.into_iter().next().expect("a keep")
}

fn raced_to_the_same_key(bytes: &[u8], form: Form) {
    let tree = Tree::new();
    let vault = tree.vault();
    let locations = racing_copies(&tree, bytes);
    let barrier = std::sync::Barrier::new(RACERS);

    let kept: Vec<Kept> = std::thread::scope(|scope| {
        let racers: Vec<_> = locations
            .iter()
            .map(|location| {
                scope.spawn(|| {
                    barrier.wait();
                    match keeping(&vault, location, false) {
                        Keeping::Kept(kept) => kept,
                        Keeping::Refused(refusal) => panic!("refused: {}", refusal.as_str()),
                    }
                })
            })
            .collect();
        racers
            .into_iter()
            .map(|racer| racer.join().expect("a racer"))
            .collect()
    });

    assert_eq!(kept[0].form, form);

    let landed = landed_once(kept);

    assert_eq!(vault.objects().expect("objects").len(), 1);
    assert_eq!(stagings(&vault), 0);
    assert!(vault.verify(&landed.path, form).expect("a verified object"));
}

#[test]
fn imports_of_one_flac_key_racing_land_one_object_and_leave_nothing_staged() {
    let bytes = sixteen_bit(&signal(RACED_FRAMES), None);

    for _ in 0..ROUNDS {
        raced_to_the_same_key(&bytes, Form::Flac);
    }
}

#[test]
fn imports_of_one_wave_key_racing_land_one_object_and_leave_nothing_staged() {
    let bytes = floating(&signal(RACED_FRAMES));

    for _ in 0..ROUNDS {
        raced_to_the_same_key(&bytes, Form::Wave);
    }
}

#[test]
fn dedup_hits_and_renewals_racing_a_sweep_never_lose_the_object_or_trip_the_sweep() {
    let tree = Tree::new();
    let vault = tree.vault();
    let locations = racing_copies(&tree, &sixteen_bit(&signal(FRAMES), None));

    let standing = kept(&vault, &Sources::local(), &locations[0]);
    let barrier = std::sync::Barrier::new(RACERS + 1);

    let kept: Vec<Kept> = std::thread::scope(|scope| {
        let sweeper = scope.spawn(|| {
            barrier.wait();

            for _ in 0..SWEEPS_WHILE_KEEPING {
                vault.sweep_the_staging().expect("a sweep");

                assert!(standing.path.is_file());
            }
        });
        let racers: Vec<_> = locations
            .iter()
            .enumerate()
            .map(|(nth, location)| {
                let (vault, barrier) = (&vault, &barrier);
                scope.spawn(move || {
                    barrier.wait();
                    match keeping(vault, location, nth % 2 == 1) {
                        Keeping::Kept(kept) => kept,
                        Keeping::Refused(refusal) => panic!("refused: {}", refusal.as_str()),
                    }
                })
            })
            .collect();

        sweeper.join().expect("a sweeper");
        racers
            .into_iter()
            .map(|racer| racer.join().expect("a racer"))
            .collect()
    });

    assert!(kept.iter().all(|other| other.key == standing.key));
    assert!(kept.iter().all(|other| other.path == standing.path));
    assert!(kept.iter().all(|other| other.deduped || other.replaced));
    assert_eq!(vault.objects().expect("objects").len(), 1);
    assert_eq!(stagings(&vault), 0);
    assert!(vault.verify(&standing.path, Form::Flac).expect("verified"));
}

const MONO_AT_CD_RATE: (u32, &str) = (44_100, "anull");
const STEREO_AT_DAT_RATE: (u32, &str) = (48_000, "pan=stereo|c0=c0|c1=c0");

fn turning_ogg(tree: &Tree, name: &str, codec: &[&str]) -> Option<PathBuf> {
    let mut whole = Vec::new();

    for (index, (rate, filter)) in [MONO_AT_CD_RATE, STEREO_AT_DAT_RATE].iter().enumerate() {
        let part = tree.root.join(format!("{index}-{name}"));
        let tone = format!("sine=frequency=997:sample_rate={rate}:duration=1");

        let made = Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", &tone])
            .args(["-af", filter])
            .args(codec)
            .arg(&part)
            .status()
            .is_ok_and(|status| status.success());

        if !made {
            passed_over!("no ffmpeg to write a link of {name}");
            return None;
        }

        whole.extend_from_slice(&fs::read(&part).expect("a written link"));
    }
    Some(tree.write(name, &whole))
}

fn heard_across_turns(path: &Path) -> Vec<(u32, u8, Vec<i32>)> {
    let (mut decoder, info) =
        Decoder::open(&Sources::local(), &MediaLocation::local(path)).expect("a readable stream");

    decoder.follow_format_changes();
    decoder.set_output_format(SampleFormat::S16);

    let mut block = AudioBuffer::empty(StreamSpec::new(
        info.spec.rate,
        info.spec.channels,
        SampleFormat::S16,
    ));
    let mut runs = vec![(
        info.spec.rate.hz(),
        info.spec.channel_count().get(),
        Vec::new(),
    )];
    loop {
        match decoder.next_block(&mut block).expect("a decoded block") {
            DecodeStatus::EndOfStream => return runs,

            DecodeStatus::Reformatted(spec) => {
                runs.push((spec.rate.hz(), spec.channel_count().get(), Vec::new()));
            }

            DecodeStatus::Decoded => {
                if let (SampleData::S16(samples), Some((_, _, held))) =
                    (block.data(), runs.last_mut())
                {
                    held.extend(samples.iter().map(|sample| i32::from(*sample)));
                }
            }
        }
    }
}

fn a_turning_stream_is_kept_as_it_came(codec: &[&str], named: &str) {
    let tree = Tree::new();
    let Some(path) = turning_ogg(&tree, named, codec) else {
        return;
    };
    let vault = tree.vault();

    let held = kept(&vault, &Sources::local(), &MediaLocation::local(&path));

    let object = heard_across_turns(&held.path);

    assert_eq!(held.form, Form::Kept);
    assert_eq!(
        object
            .iter()
            .map(|(rate, channels, _)| (*rate, *channels))
            .collect::<Vec<_>>(),
        vec![(44_100, 1), (48_000, 2)]
    );
    assert_eq!(object, heard_across_turns(&path));
    assert!(vault.verify(&held.path, Form::Kept).expect("verified"));
}

#[test]
fn a_chained_ogg_vorbis_is_kept_with_every_link_it_decodes_to() {
    a_turning_stream_is_kept_as_it_came(
        &["-c:a", "libvorbis", "-q:a", "8", "-f", "ogg"],
        "turning.ogg",
    );
}

#[test]
fn a_lossless_stream_that_turns_is_kept_as_it_came_where_one_flac_cannot_hold_it() {
    a_turning_stream_is_kept_as_it_came(&["-c:a", "flac", "-f", "ogg"], "turning-flac.ogg");
}

fn kept_as_an_older_build_kept_it(vault: &Vault, art: &CoverArt) -> PathBuf {
    let held = vault.keep_cover(art).expect("a kept cover");
    let older = held.path.with_extension("jpg");

    if held.path != older {
        fs::remove_file(&held.path).expect("the newer form taken away");
        fs::write(&older, &art.bytes).expect("the JPEG an older build kept");
    }
    older
}

fn jpegs_an_older_build_kept(vault: &Vault) -> Vec<(CoverArt, PathBuf)> {
    [
        landscape(320, 240, 85),
        landscape(400, 300, 70),
        landscape(640, 480, 90),
    ]
    .into_iter()
    .map(|art| {
        let path = kept_as_an_older_build_kept_it(vault, &art);
        (art, path)
    })
    .collect()
}

#[test]
fn the_jpeg_covers_an_older_build_kept_are_swapped_for_smaller_forms_that_hand_back_the_same_jpegs()
{
    let tree = Tree::new();
    let vault = tree.vault();
    let small = photographed(16, 16);

    let kept_small = kept_as_an_older_build_kept_it(&vault, &small);
    let older = jpegs_an_older_build_kept(&vault);
    let before = vault.holding().expect("a counted vault");

    assert_eq!(before.covers, 4);

    let mut foretold = 0;

    for (_, path) in &older {
        match vault.foretell_compacting(path).expect("a foretold swap") {
            Compacting::Foretold { was, now } => {
                assert!(now < was);

                foretold += was - now;
            }

            other => panic!("a photographic JPEG was not foretold a smaller form: {other:?}"),
        }

        assert!(path.is_file(), "a foretelling took the JPEG away");
        assert!(!path.with_extension("jxl").exists(), "a foretelling landed");
    }

    assert_eq!(vault.holding().expect("a counted vault"), before);

    let mut saved = 0;

    for (art, path) in &older {
        let Compacting::Beside { jxl, was, now } =
            vault.compact_cover(path).expect("a compacted cover")
        else {
            panic!("a photographic JPEG was not compacted");
        };

        assert_eq!(jxl, path.with_extension("jxl"));
        assert_eq!(was, art.bytes.len() as u64);
        assert!(now < was);

        saved += was - now;

        assert_eq!(&vault.picture(&jxl).expect("the new form"), art);
        assert!(vault.verify_cover(&jxl).expect("a readable cover"));
        assert!(vault.forget(path).expect("the JPEG taken away"));
        assert_eq!(
            &vault.picture(path).expect("a path an album still names"),
            art
        );
        assert_eq!(&vault.picture(&jxl).expect("the new form"), art);
    }

    assert_eq!(saved, foretold);

    let after = vault.holding().expect("a counted vault");

    assert_eq!(after.covers, 4);
    assert_eq!(after.cover_bytes, before.cover_bytes - saved);
    assert_eq!(
        vault.compact_cover(&kept_small).expect("a weighed cover"),
        Compacting::NoSmaller
    );
    assert_eq!(
        fs::read(&kept_small).expect("a cover left alone"),
        small.bytes
    );
    assert_eq!(
        vault
            .staging_a_sweep_would_take()
            .expect("a counted staging"),
        0
    );
    assert_eq!(vault.covers().expect("listed covers").len(), 4);
}

#[test]
fn a_swap_stopped_after_the_smaller_form_landed_leaves_both_forms_reading_and_the_next_pass_finishes()
 {
    let tree = Tree::new();
    let vault = tree.vault();
    let art = landscape(320, 240, 85);

    let older = kept_as_an_older_build_kept_it(&vault, &art);

    let Compacting::Beside { jxl, .. } = vault.compact_cover(&older).expect("a compacted cover")
    else {
        panic!("a photographic JPEG was not compacted");
    };

    assert_eq!(vault.picture(&older).expect("the JPEG"), art);
    assert_eq!(vault.picture(&jxl).expect("the new form"), art);
    assert!(vault.verify_cover(&older).expect("a readable cover"));
    assert!(vault.verify_cover(&jxl).expect("a readable cover"));
    assert_eq!(vault.covers().expect("listed covers").len(), 2);

    let landed = fs::read(&jxl).expect("the landed form");
    let again = vault.compact_cover(&older).expect("a compacted cover");

    assert!(matches!(&again, Compacting::Beside { jxl: standing, .. } if *standing == jxl));
    assert_eq!(fs::read(&jxl).expect("the landed form"), landed);
    assert_eq!(
        vault
            .staging_a_sweep_would_take()
            .expect("a counted staging"),
        0
    );

    assert!(vault.forget(&older).expect("the JPEG taken away"));
    assert_eq!(vault.covers().expect("listed covers").len(), 1);
    assert_eq!(
        vault.picture(&older).expect("a path an album still names"),
        art
    );
}

#[test]
fn a_smaller_form_that_does_not_give_the_jpeg_back_is_replaced_and_never_left_standing_in_its_place()
 {
    let tree = Tree::new();
    let vault = tree.vault();
    let art = landscape(320, 240, 85);

    let older = kept_as_an_older_build_kept_it(&vault, &art);
    let Compacting::Beside { jxl, .. } = vault.compact_cover(&older).expect("a compacted cover")
    else {
        panic!("a photographic JPEG was not compacted");
    };

    let whole = fs::read(&jxl).expect("the landed form");
    let mut flipped = whole.clone();

    flipped[whole.len() / 2] ^= 0x10;
    fs::write(&jxl, &flipped).expect("a damaged form");

    assert!(!vault.verify_cover(&jxl).expect("a readable cover"));

    let Compacting::Beside { jxl: mended, .. } =
        vault.compact_cover(&older).expect("a compacted cover")
    else {
        panic!("a damaged form was not replaced");
    };

    assert_eq!(mended, jxl);
    assert_eq!(fs::read(&jxl).expect("the mended form"), whole);
    assert!(vault.verify_cover(&jxl).expect("a readable cover"));
}

#[test]
fn a_jpeg_cover_whose_bytes_are_not_its_name_or_which_no_transcode_beats_is_left_alone() {
    let tree = Tree::new();
    let vault = tree.vault();
    let art = landscape(320, 240, 85);

    let older = kept_as_an_older_build_kept_it(&vault, &art);

    let other = landscape(320, 240, 60);

    fs::write(&older, &other.bytes).expect("a JPEG under another's name");

    assert_eq!(
        vault.compact_cover(&older).expect("a weighed cover"),
        Compacting::NotHeld
    );
    assert_eq!(fs::read(&older).expect("a cover left alone"), other.bytes);
    assert!(!older.with_extension("jxl").exists());

    let png = picture(40, 40);
    let kept = vault.keep_cover(&png).expect("a kept cover");

    assert_eq!(
        vault.compact_cover(&kept.path).expect("a weighed cover"),
        Compacting::NotHeld
    );

    let outside = tree.write("outside.jpg", &art.bytes);

    assert!(matches!(
        vault.compact_cover(&outside),
        Err(Error::OutsideTheVault { .. })
    ));
}
