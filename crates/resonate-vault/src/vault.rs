use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    ops::Deref,
    path::{Component, Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::SystemTime,
};

use parking_lot::Mutex;
use resonate_codec::{
    Codec, Container, CoverArt, DecodeStatus, Decoder, ImageFormat, MediaInfo, Sources, Speakers,
    TagSet, probe,
};
use resonate_core::{
    AudioBuffer, FrameSpan, Frames, MediaLocation, SampleFormat, StreamSpec, file_facts,
    writer::{self, Held, Writer},
};

use crate::{
    bare, blanks, chunks, cover,
    drawn::Drawings,
    error::{Error, Result, VaultOp},
    files::VaultFiles,
    flac,
    form::{Form, WIDEST_FLAC_BITS},
    key::{Sound, VaultKey},
    ogg,
    pcm::{self, Digest, Narrowing},
    standing, transcoded,
    unpacking::{self, Unpacking},
    wave, words,
};

pub(crate) const AUDIO: &str = "audio";
pub(crate) const COVERS: &str = "covers";
pub(crate) const STAGING: &str = "staging";
const MARKER: &str = ".resonate-vault";
pub(crate) const COVER_EXTENSION: &str = "jxl";
const PICTURE_EXTENSIONS: [&str; 6] = [COVER_EXTENSION, "jpg", "png", "webp", "gif", "bmp"];
const AS_IT_CAME: [ImageFormat; 5] = [
    ImageFormat::Jpeg,
    ImageFormat::Png,
    ImageFormat::Webp,
    ImageFormat::Gif,
    ImageFormat::Bmp,
];
pub(crate) const COMPRESSED_EXTENSION: &str = "zst";
const FLAC_EXTENSION: &str = "flac";
const WAVE_EXTENSION: &str = "wav";
const UNNAMED_EXTENSION: &str = "bin";
const LONGEST_EXTENSION: usize = 8;
const COPY_BYTES: usize = 1 << 20;
const SIXTEEN_BIT_CEILING: u8 = 16;
const LARGEST_DELIVERY: u64 = wave::LARGEST_PCM;
static STAGED: AtomicU64 = AtomicU64::new(0);

enum Offering {
    Whole(File),
    Unpacked(Unpacking),
}

pub struct Offered {
    pub size: u64,
    pub extension: String,
    stream: Offering,
}

impl Read for Offered {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        match &mut self.stream {
            Offering::Whole(file) => file.read(into),
            Offering::Unpacked(unpacking) => unpacking.read(into),
        }
    }
}

impl Seek for Offered {
    fn seek(&mut self, to: io::SeekFrom) -> io::Result<u64> {
        match &mut self.stream {
            Offering::Whole(file) => file.seek(to),
            Offering::Unpacked(unpacking) => unpacking.seek(to),
        }
    }
}

pub struct Vault {
    root: PathBuf,
    drawings: Drawings,
    landing: Mutex<()>,
}

struct Staged {
    path: PathBuf,
    _held: Held,
}

impl Deref for Staged {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for Staged {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        match fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}

            Err(error) => {
                tracing::warn!(path = %self.path.display(), %error, "a staging file could not be taken away");
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reframing {
    AlreadyFramed,
    Reframed,
    NotHeld,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compacting {
    Beside { jxl: PathBuf, was: u64, now: u64 },
    Foretold { was: u64, now: u64 },
    NoSmaller,
    Unproven,
    NotHeld,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Placing {
    Foretelling,
    Landing,
}

pub struct Taking<'a> {
    pub sources: &'a Sources,
    pub location: &'a MediaLocation,
    pub span: Option<FrameSpan>,
    pub renewing: bool,
    pub foretold: Option<VaultKey>,
    pub replacing: Option<Replacing>,
    pub halt: Halt<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacing {
    pub key: VaultKey,
    pub bytes: u64,
    pub keyed_by_the_pcm_alone: bool,
    pub path: PathBuf,
}

impl Replacing {
    const fn outweighed_by(&self, bytes: u64) -> bool {
        bytes > self.bytes || (bytes == self.bytes && !self.keyed_by_the_pcm_alone)
    }
}

#[derive(Clone, Copy)]
enum Expected<'a> {
    Sound(Form, &'a Heard),
    Bytes(VaultKey),
}

#[derive(Clone, Copy, Debug)]
struct Encoding {
    spec: StreamSpec,
    speakers: Speakers,
    bits: u8,
    codec: Codec,
}

#[derive(Clone, Copy, Debug)]
pub struct Halt<'a>(Option<&'a AtomicBool>);

impl<'a> Halt<'a> {
    pub const NEVER: Self = Self(None);

    pub const fn on(asked: &'a AtomicBool) -> Self {
        Self(Some(asked))
    }

    pub fn is_asked(self) -> bool {
        self.0.is_some_and(|asked| asked.load(Ordering::Relaxed))
    }

    pub(crate) fn heard(self) -> Result<()> {
        match self.is_asked() {
            true => Err(Error::Halted),
            false => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub key: VaultKey,
    pub form: Form,
    pub path: PathBuf,
    pub bytes: u64,
    pub was: u64,
    pub spec: StreamSpec,
    pub frames: Frames,
    pub codec: Codec,
    pub deduped: bool,
    pub replaced: bool,
    pub declared: Box<TagSet>,
    pub bits: u8,
}

#[derive(Clone, Copy)]
struct Weighing {
    renewing: bool,
    smaller_than: Option<u64>,
}

impl Weighing {
    const AS_IT_STANDS: Self = Self {
        renewing: false,
        smaller_than: None,
    };

    fn fits(self, bytes: u64) -> bool {
        self.smaller_than.is_none_or(|was| bytes < was)
    }

    fn hinges_on_the_standing(self, staged: u64, standing: u64) -> bool {
        let replaced_either_way = self.renewing && staged < standing && self.fits(staged);
        let refused_either_way = !self.fits(staged) && !self.fits(standing);

        !replaced_either_way && !refused_either_way
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    bytes: u64,
    modified: Option<SystemTime>,
}

impl Seen {
    fn of(path: &Path) -> Option<Self> {
        fs::metadata(path)
            .ok()
            .filter(fs::Metadata::is_file)
            .map(|held| Self {
                bytes: held.len(),
                modified: held.modified().ok(),
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Judged {
    Heard(bool),
    ByItsBytes(VaultKey),
}

enum Foretold {
    Settled(Keeping),
    Unforetold,
    Misdeclared,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bits {
    Declared,
    Widest,
}

enum AtDepth {
    Kept(Keeping),
    Wider,
}

enum Landing {
    Landed(u64),
    Deduped(u64),
    Replaced(u64),
    NoSmaller,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptCover {
    pub key: VaultKey,
    pub path: PathBuf,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub deduped: bool,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    TooLarge,
    NotValidated,
    CutFromAnother,
    NoSmaller,
}

impl Refusal {
    pub const ALL: [Self; 5] = [
        Self::Empty,
        Self::TooLarge,
        Self::NotValidated,
        Self::CutFromAnother,
        Self::NoSmaller,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => words::refusal::empty(),
            Self::TooLarge => words::refusal::too_large(),
            Self::NotValidated => words::refusal::not_validated(),
            Self::CutFromAnother => words::refusal::cut_from_another(),
            Self::NoSmaller => words::refusal::no_smaller(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Keeping {
    Kept(Kept),
    Refused(Refusal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldFile {
    pub key: VaultKey,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holdings {
    pub objects: u64,
    pub bytes: u64,
    pub covers: u64,
    pub cover_bytes: u64,
}

impl Vault {
    pub fn make(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();

        fs::create_dir_all(&root)
            .map_err(|source| Error::io(VaultOp::MakeFolder, &root, source))?;
        Self::marked(&root)?;
        Self::open(root)
    }

    fn marked(root: &Path) -> Result<()> {
        let marker = root.join(MARKER);
        fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&marker)
            .map(drop)
            .map_err(|source| Error::io(VaultOp::MakeFolder, &marker, source))
    }

    fn is_a_vault(root: &Path) -> bool {
        root.join(MARKER).is_file() || root.join(AUDIO).is_dir()
    }

    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();

        if !root.is_dir() || !Self::is_a_vault(&root) {
            return Err(Error::NotThere { path: root });
        }

        Self::marked(&root)?;

        for folder in [AUDIO, COVERS, STAGING] {
            let made = root.join(folder);

            fs::create_dir_all(&made)
                .map_err(|source| Error::io(VaultOp::MakeFolder, &made, source))?;
        }

        let root = root
            .canonicalize()
            .map_err(|source| Error::io(VaultOp::Resolve, &root, source))?;
        let vault = Self {
            root,
            drawings: Drawings::default(),
            landing: Mutex::new(()),
        };

        if let Err(error) = vault.swept(Sweeping::WhatCrashed, Sweep::Taking) {
            tracing::warn!(%error, "what a crashed import left in the vault's staging could not be swept");
        }
        Ok(vault)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn within(&self, path: &Path) -> Result<PathBuf> {
        path.strip_prefix(&self.root)
            .ok()
            .filter(|within| names_a_place_inside(within))
            .map(Path::to_path_buf)
            .ok_or_else(|| Error::OutsideTheVault {
                path: path.to_path_buf(),
            })
    }

    pub fn at(&self, within: &Path) -> Result<PathBuf> {
        if names_a_place_inside(within) {
            Ok(self.root.join(within))
        } else {
            Err(Error::OutsideTheVault {
                path: within.to_path_buf(),
            })
        }
    }

    pub fn holds(&self, path: &Path) -> bool {
        self.within(path).is_ok()
    }

    pub fn offer(&self, path: &Path) -> Result<Offered> {
        self.inside(path)?;

        let packed =
            path.extension().and_then(|extension| extension.to_str()) == Some(COMPRESSED_EXTENSION);
        let io = |source| Error::io(VaultOp::Read, path, source);

        if packed {
            let unpacking = Unpacking::open(path).map_err(io)?;
            let extension = path
                .file_stem()
                .map(Path::new)
                .and_then(Path::extension)
                .and_then(|extension| extension.to_str())
                .unwrap_or(UNNAMED_EXTENSION)
                .to_owned();

            return Ok(Offered {
                size: unpacking.len(),
                extension,
                stream: Offering::Unpacked(unpacking),
            });
        }

        let file = File::open(path).map_err(io)?;
        let size = file.metadata().map_err(io)?.len();
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or(UNNAMED_EXTENSION)
            .to_owned();
        Ok(Offered {
            size,
            extension,
            stream: Offering::Whole(file),
        })
    }

    pub fn failed_itself(&self, error: &Error) -> bool {
        match error {
            Error::Io { path, source, .. } => {
                path.starts_with(&self.root)
                    || matches!(
                        source.kind(),
                        io::ErrorKind::StorageFull
                            | io::ErrorKind::QuotaExceeded
                            | io::ErrorKind::ReadOnlyFilesystem
                    )
            }

            Error::OutsideTheVault { .. } | Error::NotThere { .. } | Error::ObjectGone { .. } => {
                true
            }

            Error::Source { .. }
            | Error::NotAKey
            | Error::Halted
            | Error::Codec { .. }
            | Error::Unencodable { .. }
            | Error::Encoding { .. }
            | Error::HeadResized { .. }
            | Error::Written { .. }
            | Error::Picture { .. }
            | Error::PictureWritten { .. }
            | Error::PictureUnsized { .. }
            | Error::PictureUnconfirmed { .. }
            | Error::PictureRead { .. }
            | Error::Domain(_) => false,
        }
    }

    pub fn keep_delivered(&self, reader: &mut dyn Read, extension: &str) -> Result<Keeping> {
        self.keep_delivered_under(reader, extension, LARGEST_DELIVERY)
    }

    pub(crate) fn keep_delivered_under(
        &self,
        reader: &mut dyn Read,
        extension: &str,
        largest: u64,
    ) -> Result<Keeping> {
        let staging = self.staged(&sanitised_extension(Some(extension)))?;
        let kept = self
            .staged_delivery(reader, &staging, largest)
            .and_then(|whole| {
                if whole {
                    self.keep(&Taking {
                        sources: &Sources::local(),
                        location: &MediaLocation::local(staging.to_path_buf()),
                        span: None,
                        renewing: false,
                        foretold: None,
                        replacing: None,
                        halt: Halt::NEVER,
                    })
                } else {
                    Ok(Keeping::Refused(Refusal::TooLarge))
                }
            });
        let discarded = self.discard(&staging);
        let kept = kept?;

        discarded?;
        Ok(kept)
    }

    fn staged_delivery(&self, reader: &mut dyn Read, staging: &Path, largest: u64) -> Result<bool> {
        self.inside(staging)?;

        let mut file =
            File::create(staging).map_err(|source| Error::io(VaultOp::Stage, staging, source))?;

        let copied = std::io::copy(&mut reader.take(largest.saturating_add(1)), &mut file)
            .map_err(|source| Error::io(VaultOp::Write, staging, source))?;

        file.sync_all()
            .map_err(|source| Error::io(VaultOp::Settle, staging, source))?;
        Ok(copied <= largest)
    }

    pub fn keep(&self, taking: &Taking<'_>) -> Result<Keeping> {
        match self.keep_as(taking, None, Bits::Declared) {
            Err(Error::Codec { source, .. })
                if matches!(*source, resonate_codec::Error::FormatChanged { .. }) =>
            {
                self.keep_as(taking, Some(Form::Kept), Bits::Declared)
            }

            kept => kept,
        }
    }

    fn keep_as(&self, taking: &Taking<'_>, forced: Option<Form>, held_at: Bits) -> Result<Keeping> {
        let opened = match taking.span {
            Some(span) => Decoder::open_span(taking.sources, taking.location, span),
            None => Decoder::open(taking.sources, taking.location),
        };
        let (mut decoder, info) = opened.map_err(|source| Error::codec(VaultOp::Read, source))?;

        decoder.refuse_holes();

        let codec = Codec::from_id(info.codec);
        let bits = match held_at {
            Bits::Declared => info
                .bits_per_coded_sample
                .unwrap_or_else(|| info.spec.format.valid_bits()),
            Bits::Widest => SampleFormat::S32.valid_bits(),
        };

        let whole = taking.span.is_none();
        let held = match taking.span {
            None => taking.location.as_path().and_then(sized_source),
            Some(span) => share_of(taking, span),
        };

        let speakers = info.speakers;
        let form = forced.unwrap_or_else(|| {
            Form::of(codec, info.spec, bits).placing(speakers, info.spec.channel_count())
        });
        let weighing = Weighing {
            renewing: taking.renewing,
            smaller_than: held,
        };
        let outgrows_a_wave = whole
            && info
                .duration
                .is_some_and(|frames| wave::outgrows_a_wave(frames, info.spec.channel_count()));

        let kept = match form {
            Form::Kept if !whole => return Ok(Keeping::Refused(Refusal::CutFromAnother)),
            Form::Kept => self.kept_whole(taking, codec, &info, Some(decoder))?,
            Form::Wave if outgrows_a_wave => Keeping::Refused(Refusal::TooLarge),
            Form::Wave => self.kept_as_wave(
                weighing,
                taking,
                &mut decoder,
                Encoding {
                    spec: info.spec,
                    speakers,
                    bits,
                    codec,
                },
            )?,

            Form::Flac => {
                let encoding = Encoding {
                    spec: info.spec,
                    speakers,
                    bits,
                    codec,
                };
                let at_depth =
                    match self.foretold_flac(taking, weighing, &mut decoder, &info, bits)? {
                        Foretold::Settled(kept) => AtDepth::Kept(kept),

                        Foretold::Unforetold => {
                            self.kept_as_flac(weighing, &mut decoder, encoding, taking.halt)?
                        }

                        Foretold::Misdeclared => {
                            let (mut again, _) = Decoder::open(taking.sources, taking.location)
                                .map_err(|source| Error::codec(VaultOp::Read, source))?;

                            again.refuse_holes();
                            self.kept_as_flac(weighing, &mut again, encoding, taking.halt)?
                        }
                    };
                match at_depth {
                    AtDepth::Kept(kept) => kept,

                    AtDepth::Wider if held_at == Bits::Declared => {
                        return self.keep_as(taking, forced, Bits::Widest);
                    }

                    AtDepth::Wider => Keeping::Refused(Refusal::NotValidated),
                }
            }
        };

        let kept = match kept {
            Keeping::Refused(Refusal::NoSmaller | Refusal::TooLarge) if whole => {
                self.kept_whole(taking, codec, &info, None)?
            }

            kept => kept,
        };
        let kept = match (kept, taking.replacing.as_ref()) {
            (Keeping::Kept(kept), Some(standing))
                if kept.key != standing.key && standing.outweighed_by(kept.bytes) =>
            {
                match self.holds_the_source_whole(standing, taking, &info)? {
                    true => Keeping::Refused(Refusal::NoSmaller),
                    false => Keeping::Kept(kept),
                }
            }

            (kept, _) => kept,
        };
        Ok(weighed(kept, held, Box::new(info.tags), bits))
    }

    fn holds_the_source_whole(
        &self,
        standing: &Replacing,
        taking: &Taking<'_>,
        info: &MediaInfo,
    ) -> Result<bool> {
        let heard_at = unnarrowed(info);
        let opened = match taking.span {
            Some(span) => Decoder::open_span(taking.sources, taking.location, span),
            None => Decoder::open(taking.sources, taking.location),
        };

        let went_in = opened
            .map_err(|source| Error::codec(VaultOp::Read, source))
            .and_then(|(mut decoder, info)| {
                pcm_of(&mut decoder, &info, Some(heard_at), taking.halt)
            });
        let went_in = match went_in {
            Ok(went_in) => went_in,
            Err(Error::Halted) => return Err(Error::Halted),

            Err(Error::Codec { source, op }) if source.is_out_of_reach() => {
                return Err(Error::Codec { op, source });
            }

            Err(_) => return Ok(true),
        };

        let held = self
            .inside(&standing.path)
            .and_then(|()| self.read_back_packed(&standing.path, Some(heard_at), taking.halt));
        match held {
            Ok(held) => Ok(held.pcm == went_in.pcm && held.frames == went_in.frames),
            Err(Error::Halted) => Err(Error::Halted),
            Err(_) => Ok(false),
        }
    }

    pub fn keep_cover(&self, art: &CoverArt) -> Result<KeptCover> {
        let mut digest = Digest::default();

        digest.note(&art.bytes);

        let key = digest.settled();

        if let Some((target, (width, height))) = self.standing_cover(key, art)? {
            return Ok(KeptCover {
                key,
                bytes: self.sized(&target)?,
                width,
                height,
                path: target,
                deduped: true,
            });
        }

        let drawing = cover::as_jxl(art)?;
        let size = drawing.size();
        let lossless = match drawing {
            cover::Drawing::Lossless(drawn) if drawn.bytes.len() < art.bytes.len() => Some(drawn),
            cover::Drawing::Lossless(_) | cover::Drawing::AsItCame { .. } => None,
        };
        let transcoded = self.transcoded_cover(key, art, lossless.as_ref())?;

        if let Some(kept) = transcoded {
            return Ok(kept);
        }

        let Some(drawn) = lossless else {
            return self.kept_as_it_came(key, art, size);
        };
        let target = self.cover_path(key, COVER_EXTENSION);
        let staging = self.staged(COVER_EXTENSION)?;

        self.written_inside(&staging, &drawn.bytes)?;

        let written = self.read_inside(&staging)?;

        if !drawn.held_by(&written).unwrap_or(false) {
            self.discard(&staging)?;
            return Err(Error::PictureUnconfirmed {
                width: drawn.width,
                height: drawn.height,
            });
        }

        let bytes = self.landed(&staging, &target)?;
        Ok(KeptCover {
            key,
            path: target,
            bytes,
            width: drawn.width,
            height: drawn.height,
            deduped: false,
        })
    }

    fn standing_cover(
        &self,
        key: VaultKey,
        art: &CoverArt,
    ) -> Result<Option<(PathBuf, (u32, u32))>> {
        for target in PICTURE_EXTENSIONS
            .into_iter()
            .map(|extension| self.cover_path(key, extension))
            .filter(|path| path.is_file())
        {
            self.inside(&target)?;

            match self.cover_holding(&target, art) {
                Some(size) => return Ok(Some((target, size))),
                None => tracing::warn!(
                    path = %target.display(),
                    "a cover under this key no longer holds the picture and is kept again"
                ),
            }
        }
        Ok(None)
    }

    fn cover_holding(&self, target: &Path, art: &CoverArt) -> Option<(u32, u32)> {
        let bytes = fs::read(target).ok()?;

        if let Some(format) = kept_as_it_came(target) {
            return (bytes == art.bytes)
                .then(|| cover::size_of(&bytes, Some(format)).ok())
                .flatten();
        }

        let opened = cover::opened_jxl(&bytes).ok()?;
        let size = (opened.width(), opened.height());

        match transcoded::reconstructed(&bytes, &opened).ok()? {
            Some(jpeg) => (jpeg == art.bytes).then_some(size),
            None => cover::drawn_as(&cover::lossless_of(&opened).ok()?, art).then_some(size),
        }
    }

    fn transcoded_cover(
        &self,
        key: VaultKey,
        art: &CoverArt,
        lossless: Option<&cover::Drawn>,
    ) -> Result<Option<KeptCover>> {
        if art.format_of_its_bytes() != ImageFormat::Jpeg {
            return Ok(None);
        }

        let Some(transcoded) = transcoded::of(&art.bytes).filter(|transcoded| {
            transcoded.bytes.len() < art.bytes.len()
                && lossless.is_none_or(|drawn| transcoded.bytes.len() <= drawn.bytes.len())
        }) else {
            return Ok(None);
        };

        let target = self.cover_path(key, COVER_EXTENSION);
        let staging = self.staged(COVER_EXTENSION)?;

        self.written_inside(&staging, &transcoded.bytes)?;

        let written = self.read_inside(&staging)?;

        if !transcoded::reconstructs(&written, &art.bytes) {
            tracing::warn!(
                width = transcoded.width,
                height = transcoded.height,
                "a transcoded JPEG cover did not reconstruct byte for byte and is kept another way"
            );
            self.discard(&staging)?;
            return Ok(None);
        }

        let bytes = self.landed(&staging, &target)?;
        Ok(Some(KeptCover {
            key,
            path: target,
            bytes,
            width: transcoded.width,
            height: transcoded.height,
            deduped: false,
        }))
    }

    fn kept_as_it_came(
        &self,
        key: VaultKey,
        art: &CoverArt,
        (width, height): (u32, u32),
    ) -> Result<KeptCover> {
        let extension = art.format_of_its_bytes().extension();
        let target = self.cover_path(key, extension);
        let staging = self.staged(extension)?;

        self.written_inside(&staging, &art.bytes)?;

        if self.read_inside(&staging)? != art.bytes {
            self.discard(&staging)?;
            return Err(Error::PictureUnconfirmed { width, height });
        }

        let bytes = self.landed(&staging, &target)?;
        Ok(KeptCover {
            key,
            path: target,
            bytes,
            width,
            height,
            deduped: false,
        })
    }

    fn standing_in_place_of(&self, path: &Path) -> Option<PathBuf> {
        if path.is_file() {
            return None;
        }
        self.held_cover(named(path)?)
    }

    fn held_cover(&self, key: VaultKey) -> Option<PathBuf> {
        PICTURE_EXTENSIONS
            .into_iter()
            .map(|extension| self.cover_path(key, extension))
            .find(|path| path.is_file())
    }

    pub fn foretell_compacting(&self, path: &Path) -> Result<Compacting> {
        self.compacting(path, Placing::Foretelling)
    }

    pub fn compact_cover(&self, path: &Path) -> Result<Compacting> {
        self.compacting(path, Placing::Landing)
    }

    fn compacting(&self, path: &Path, placing: Placing) -> Result<Compacting> {
        self.inside(path)?;

        let Some(key) = named(path) else {
            return Ok(Compacting::NotHeld);
        };

        if kept_as_it_came(path) != Some(ImageFormat::Jpeg) || !path.is_file() {
            return Ok(Compacting::NotHeld);
        }

        let jpeg = self.read_inside(path)?;
        let mut digest = Digest::default();

        digest.note(&jpeg);

        if digest.settled() != key {
            return Ok(Compacting::NotHeld);
        }

        let was = jpeg.len() as u64;
        let target = self.cover_path(key, COVER_EXTENSION);

        if target.is_file() {
            let standing = self.read_inside(&target)?;

            if transcoded::reconstructs(&standing, &jpeg) {
                return Ok(Compacting::Beside {
                    now: standing.len() as u64,
                    jxl: target,
                    was,
                });
            }
        }

        let Some(transcoded) = transcoded::of(&jpeg) else {
            return Ok(Compacting::Unproven);
        };
        let now = transcoded.bytes.len() as u64;

        if now >= was {
            return Ok(Compacting::NoSmaller);
        }

        if placing == Placing::Foretelling {
            return Ok(if transcoded::reconstructs(&transcoded.bytes, &jpeg) {
                Compacting::Foretold { was, now }
            } else {
                Compacting::Unproven
            });
        }

        let staging = self.staged(COVER_EXTENSION)?;

        self.written_inside(&staging, &transcoded.bytes)?;

        let written = self.read_inside(&staging)?;

        if !transcoded::reconstructs(&written, &jpeg) {
            tracing::warn!(
                path = %path.display(),
                "a transcoded JPEG cover did not reconstruct byte for byte and stays a JPEG"
            );
            self.discard(&staging)?;
            return Ok(Compacting::Unproven);
        }

        let now = self.landed(&staging, &target)?;
        Ok(Compacting::Beside {
            jxl: target,
            was,
            now,
        })
    }

    pub fn picture(&self, path: &Path) -> Result<CoverArt> {
        self.inside(path)?;

        let standing_in_place = self.standing_in_place_of(path);
        let path = standing_in_place.as_deref().unwrap_or(path);

        if let Some(format) = kept_as_it_came(path) {
            return Ok(CoverArt {
                format,
                bytes: self.read_inside(path)?,
            });
        }

        let key = named(path);

        if let Some(drawn) = key.and_then(|key| self.drawings.drawn(key)) {
            return Ok(drawn);
        }

        let drawn_after = self.drawings.forgetting();
        let drawn = cover::drawable(&self.read_inside(path)?)?;

        if let Some(key) = key {
            self.drawings.note(key, &drawn, drawn_after);
        }
        Ok(drawn)
    }

    pub fn verify(&self, path: &Path, form: Form) -> Result<bool> {
        self.inside(path)?;

        if !path.is_file() {
            return Err(Error::ObjectGone {
                path: path.to_owned(),
            });
        }

        let Some(key) = named(path) else {
            return Ok(false);
        };

        match form {
            Form::Kept => holds_the_bytes(path, key)
                .map_err(|source| Error::io(VaultOp::Verify, path, source)),
            Form::Flac => Ok(read_back(path, None, Halt::NEVER)?.answers_to(key, form)),
            Form::Wave => Ok(self
                .read_back_packed(path, None, Halt::NEVER)?
                .answers_to(key, form)),
        }
    }

    pub fn verify_cover(&self, path: &Path) -> Result<bool> {
        self.inside(path)?;

        if !path.is_file() {
            return Err(Error::ObjectGone {
                path: path.to_owned(),
            });
        }

        let Some(key) = named(path) else {
            return Ok(false);
        };
        let bytes = self.read_inside(path)?;

        Ok(match kept_as_it_came(path) {
            Some(format) => {
                let mut digest = Digest::default();

                digest.note(&bytes);
                digest.settled() == key && cover::size_of(&bytes, Some(format)).is_ok()
            }

            None => self.holds_the_cover(key, &bytes),
        })
    }

    fn holds_the_cover(&self, key: VaultKey, bytes: &[u8]) -> bool {
        let Ok(opened) = cover::opened_jxl(bytes) else {
            return false;
        };
        match transcoded::reconstructed(bytes, &opened) {
            Ok(Some(jpeg)) => {
                let mut digest = Digest::default();

                digest.note(&jpeg);
                digest.settled() == key
            }

            Ok(None) => cover::lossless_of(&opened).is_ok(),
            Err(_) => false,
        }
    }

    pub fn packed_before_the_frames(&self, path: &Path) -> Result<bool> {
        self.inside(path)?;
        Ok(unpacking::frames_of(path)
            .map_err(|source| Error::io(VaultOp::Walk, path, source))?
            .is_none())
    }

    pub fn reframe(&self, path: &Path) -> Result<Reframing> {
        if !self.packed_before_the_frames(path)? {
            return Ok(Reframing::AlreadyFramed);
        }

        let Some(key) = named(path) else {
            return Ok(Reframing::NotHeld);
        };
        let unpacking =
            Unpacking::open(path).map_err(|source| Error::io(VaultOp::Read, path, source))?;
        let length = unpacking.len();
        let staging = self.staged(&compressed_name(WAVE_EXTENSION))?;

        wave::packed_in_frames(
            wave::Unpacked {
                reading: unpacking,
                length,
                from: path,
            },
            &staging,
            None,
            wave::PACKED_FRAME_BYTES,
            Halt::NEVER,
        )?;

        if !self
            .read_back_packed(&staging, None, Halt::NEVER)?
            .answers_to(key, Form::Wave)
        {
            return Ok(Reframing::NotHeld);
        }

        self.landed(&staging, path)?;
        Ok(Reframing::Reframed)
    }

    pub fn forget(&self, path: &Path) -> Result<bool> {
        self.inside(path)?;

        if let Some(key) = named(path) {
            self.drawings.forget(key);
        }

        if !path.is_file() {
            return Ok(false);
        }
        fs::remove_file(path)
            .map(|()| true)
            .map_err(|source| Error::io(VaultOp::Discard, path, source))
    }

    pub fn walk(&self) -> Result<Vec<PathBuf>> {
        let mut held = Vec::new();

        for folder in [AUDIO, COVERS] {
            self.walked(&self.root.join(folder), &mut held)?;
        }

        held.sort();
        Ok(held)
    }

    pub fn covers(&self) -> Result<Vec<HeldFile>> {
        let mut held = Vec::new();

        self.walked(&self.root.join(COVERS), &mut held)?;
        held.sort();
        Ok(held
            .into_iter()
            .filter(|path| {
                path.extension()
                    .and_then(|held| held.to_str())
                    .is_some_and(|held| PICTURE_EXTENSIONS.contains(&held))
            })
            .filter_map(|path| named(&path).map(|key| HeldFile { key, path }))
            .collect())
    }

    pub fn objects(&self) -> Result<Vec<HeldFile>> {
        let mut held = Vec::new();

        self.walked(&self.root.join(AUDIO), &mut held)?;
        held.sort();
        Ok(held
            .into_iter()
            .filter_map(|path| named(&path).map(|key| HeldFile { key, path }))
            .collect())
    }

    pub fn holding(&self) -> Result<Holdings> {
        let mut holdings = Holdings::default();

        for path in self.walk()? {
            let bytes = self.sized(&path)?;
            if path.starts_with(self.root.join(COVERS)) {
                holdings.covers += 1;
                holdings.cover_bytes += bytes;
            } else {
                holdings.objects += 1;
                holdings.bytes += bytes;
            }
        }
        Ok(holdings)
    }

    pub fn sweep_the_staging(&self) -> Result<u64> {
        self.swept(Sweeping::AllButTheLiving, Sweep::Taking)
    }

    pub fn staging_a_sweep_would_take(&self) -> Result<u64> {
        self.swept(Sweeping::AllButTheLiving, Sweep::Counting)
    }

    fn swept(&self, sweeping: Sweeping, sweep: Sweep) -> Result<u64> {
        let folder = self.root.join(STAGING);
        let mut swept = 0;
        let reading =
            fs::read_dir(&folder).map_err(|source| Error::io(VaultOp::Walk, &folder, source))?;

        for entry in reading {
            let entry = entry.map_err(|source| Error::io(VaultOp::Walk, &folder, source))?;
            let path = entry.path();

            if !sweeping.takes(staged_by(&path)) {
                continue;
            }

            let taken = match sweep {
                Sweep::Taking => self.forget(&path)?,
                Sweep::Counting => true,
            };

            if taken {
                swept += 1;
            }
        }
        Ok(swept)
    }

    fn foretold_flac(
        &self,
        taking: &Taking<'_>,
        weighing: Weighing,
        decoder: &mut Decoder,
        info: &MediaInfo,
        bits: u8,
    ) -> Result<Foretold> {
        let (format, stored) = flac_depth(bits);

        if weighing.renewing || taking.span.is_some() {
            return Ok(Foretold::Unforetold);
        }

        let declares = bits == stored && Container::from_id(info.container) == Container::Flac;
        let declared = if declares {
            let mut media = taking
                .sources
                .open(taking.location)
                .map_err(|source| Error::codec(VaultOp::Read, source))?;
            bare::declared_digest(&mut media.stream)
        } else {
            None
        };
        let spec = StreamSpec::new(info.spec.rate, info.spec.channels, format);
        let sound = Sound::placed(spec, info.speakers, Form::Flac);

        let Some(foretold) = declared.map(|pcm| sound.keyed(pcm)).or(taking.foretold) else {
            return Ok(Foretold::Unforetold);
        };
        let target = self.object_path(foretold, FLAC_EXTENSION);

        if !target.is_file() {
            return Ok(Foretold::Unforetold);
        }

        let heard = pcm_of(decoder, info, Some(format), taking.halt)?;

        if heard.key(Form::Flac) != foretold {
            return Ok(Foretold::Misdeclared);
        }

        let Some(standing) = self.standing_holding(&target, Form::Flac, &heard, taking.halt)?
        else {
            return Ok(Foretold::Misdeclared);
        };

        if !weighing.fits(standing) {
            return Ok(Foretold::Settled(Keeping::Refused(Refusal::NoSmaller)));
        }
        Ok(Foretold::Settled(Landing::Deduped(standing).kept(Kept {
            key: foretold,
            form: Form::Flac,
            path: target,
            bytes: 0,
            was: 0,
            spec,
            frames: heard.frames,
            codec: Codec::from_id(info.codec),
            deduped: false,
            replaced: false,
            declared: Box::default(),
            bits: 0,
        })))
    }

    fn kept_as_flac(
        &self,
        weighing: Weighing,
        decoder: &mut Decoder,
        encoding: Encoding,
        halt: Halt<'_>,
    ) -> Result<AtDepth> {
        let Encoding {
            spec,
            speakers,
            bits,
            codec,
        } = encoding;
        let (format, stored) = flac_depth(bits);
        let narrowing = Narrowing::between(SampleFormat::S32, format);

        decoder.set_output_format(narrowing.decoded_as());

        let spec = StreamSpec::new(spec.rate, spec.channels, format);

        let staging = self.staged(FLAC_EXTENSION)?;
        let encoding = flac::encode(
            decoder,
            spec,
            stored,
            narrowing,
            &staging,
            weighing.smaller_than,
            halt,
        );

        let encoded = match encoding {
            Ok(flac::Encode::Encoded(encoded)) => encoded,

            Ok(flac::Encode::Wider) => {
                self.discard(&staging)?;
                return Ok(AtDepth::Wider);
            }

            Err(error) => {
                self.discard(&staging)?;
                return Err(error);
            }
        };

        if encoded.frames == Frames::ZERO {
            self.discard(&staging)?;
            return Ok(AtDepth::Kept(Keeping::Refused(Refusal::Empty)));
        }

        let went_in = Heard {
            pcm: encoded.key,
            frames: encoded.frames,
            spec,
            speakers,
        };
        let key = went_in.key(Form::Flac);
        let target = self.object_path(key, FLAC_EXTENSION);

        let standing = match encoded.outgrew || (!weighing.renewing && target.is_file()) {
            true => self.standing_holding(&target, Form::Flac, &went_in, halt)?,
            false => None,
        };

        if encoded.outgrew || standing.is_some() {
            self.discard(&staging)?;

            let Some(standing) = standing else {
                return Ok(AtDepth::Kept(Keeping::Refused(Refusal::NoSmaller)));
            };

            if !weighing.fits(standing) {
                return Ok(AtDepth::Kept(Keeping::Refused(Refusal::NoSmaller)));
            }

            return Ok(AtDepth::Kept(Landing::Deduped(standing).kept(Kept {
                key,
                form: Form::Flac,
                path: target,
                bytes: 0,
                was: 0,
                spec,
                frames: encoded.frames,
                codec,
                deduped: false,
                replaced: false,
                declared: Box::default(),
                bits: 0,
            })));
        }

        self.settled(
            weighing,
            &staging,
            went_in,
            FLAC_EXTENSION,
            Form::Flac,
            spec,
            codec,
            format,
            halt,
        )
        .map(AtDepth::Kept)
    }

    fn kept_as_wave(
        &self,
        weighing: Weighing,
        taking: &Taking<'_>,
        decoder: &mut Decoder,
        encoding: Encoding,
    ) -> Result<Keeping> {
        let Encoding {
            spec,
            speakers,
            codec,
            ..
        } = encoding;
        let format = if spec.format.is_float() {
            SampleFormat::F32
        } else {
            SampleFormat::S32
        };

        decoder.set_output_format(format);

        let spec = StreamSpec::new(spec.rate, spec.channels, format);

        let tallied = wave::tally(decoder, spec, taking.halt)?;

        if tallied.pcm_bytes > wave::LARGEST_PCM {
            return Ok(Keeping::Refused(Refusal::TooLarge));
        }

        if tallied.frames == Frames::ZERO {
            return Ok(Keeping::Refused(Refusal::Empty));
        }

        let went_in = Heard {
            pcm: tallied.key,
            frames: tallied.frames,
            spec,
            speakers,
        };
        let key = went_in.key(Form::Wave);
        let target = self.object_path(key, &compressed_name(WAVE_EXTENSION));

        let standing = match weighing.renewing {
            true => None,
            false => self.standing_holding(&target, Form::Wave, &went_in, taking.halt)?,
        };

        if let Some(bytes) = standing {
            if !weighing.fits(bytes) {
                return Ok(Keeping::Refused(Refusal::NoSmaller));
            }

            return Ok(Keeping::Kept(Kept {
                key,
                form: Form::Wave,
                bytes,
                was: bytes,
                path: target,
                spec,
                frames: tallied.frames,
                codec,
                deduped: true,
                replaced: false,
                declared: Box::default(),
                bits: 0,
            }));
        }

        if let Some(ceiling) = weighing.smaller_than
            && wave::hopeless(&tallied, ceiling)
        {
            return Ok(Keeping::Refused(Refusal::NoSmaller));
        }

        let mut again = reopened(taking, format)?;
        let packed = self.staged(&compressed_name(WAVE_EXTENSION))?;
        let packing = wave::Packing {
            spec,
            speakers,
            tallied: &tallied,
            into: &packed,
            smaller_than: weighing.smaller_than,
        };

        match wave::pack(&mut again, packing, taking.halt)? {
            wave::Packed::Within => {}
            wave::Packed::NoSmaller => return Ok(Keeping::Refused(Refusal::NoSmaller)),
            wave::Packed::Differed => return Ok(Keeping::Refused(Refusal::NotValidated)),
        }

        let holds = held_unless_halted(self.read_back_packed(&packed, Some(format), taking.halt))?
            .is_some_and(|read| went_in.held_by(read));

        if !holds {
            return Ok(Keeping::Refused(Refusal::NotValidated));
        }

        let landing = self.landed_or_standing(
            &packed,
            &target,
            weighing,
            Expected::Sound(Form::Wave, &went_in),
            taking.halt,
        )?;

        Ok(landing.kept(Kept {
            key,
            form: Form::Wave,
            path: target,
            bytes: 0,
            was: 0,
            spec,
            frames: tallied.frames,
            codec,
            deduped: false,
            replaced: false,
            declared: Box::default(),
            bits: 0,
        }))
    }

    fn kept_whole(
        &self,
        taking: &Taking<'_>,
        codec: Codec,
        info: &MediaInfo,
        unread: Option<Decoder>,
    ) -> Result<Keeping> {
        let unnarrowed = unnarrowed(info);
        let went_in = match unread {
            Some(mut decoder) => pcm_of(&mut decoder, info, Some(unnarrowed), taking.halt),
            None => Decoder::open(taking.sources, taking.location)
                .map_err(|source| Error::codec(VaultOp::Verify, source))
                .and_then(|(mut decoder, info)| {
                    pcm_of(&mut decoder, &info, Some(unnarrowed), taking.halt)
                }),
        };
        let went_in = match went_in {
            Ok(went_in) => went_in,
            Err(Error::Halted) => return Err(Error::Halted),

            Err(Error::Codec { source, op }) if source.is_out_of_reach() => {
                return Err(Error::Codec { op, source });
            }

            Err(_) => return Ok(Keeping::Refused(Refusal::NotValidated)),
        };

        let container = Container::from_id(info.container);
        let mut copied = self.copied(taking, Stripping::Bare(container), unnarrowed)?;

        if copied
            .as_ref()
            .is_some_and(|copied| copied.stripped && !copied.holds_what(went_in))
        {
            copied = self.copied(taking, Stripping::Whole, unnarrowed)?;
        }

        let Some(copied) = copied else {
            return Ok(Keeping::Refused(Refusal::Empty));
        };

        if !copied.holds_what(went_in) {
            return Ok(Keeping::Refused(Refusal::NotValidated));
        }

        let extension = named_extension(taking.location);
        let key = copied.key;

        let target = self.object_path(key, &extension);
        let landing = self.landed_or_standing(
            &copied.staging,
            &target,
            Weighing::AS_IT_STANDS,
            Expected::Bytes(key),
            taking.halt,
        )?;

        Ok(landing.kept(Kept {
            key,
            form: Form::Kept,
            path: target,
            bytes: 0,
            was: 0,
            spec: info.spec,
            frames: went_in.frames,
            codec,
            deduped: false,
            replaced: false,
            declared: Box::default(),
            bits: 0,
        }))
    }

    fn copied(
        &self,
        taking: &Taking<'_>,
        stripping: Stripping,
        heard_at: SampleFormat,
    ) -> Result<Option<Copied>> {
        let staging = self.staged(&named_extension(taking.location))?;
        let mut media = taking
            .sources
            .open(taking.location)
            .map_err(|source| Error::codec(VaultOp::Read, source))?;

        let mut file =
            File::create(&staging).map_err(|source| Error::io(VaultOp::Stage, &staging, source))?;
        let mut digest = Digest::default();
        let mut held = 0_u64;

        let bared = match stripping {
            Stripping::Bare(container) => {
                bare::bare(&mut media.stream, container, taking.location)?
            }

            Stripping::Whole => None,
        };
        let stripped = bared.is_some();
        let (head, until, renumbering, left_out, blanks) =
            bared.map_or((Vec::new(), None, None, Vec::new(), Vec::new()), |bared| {
                (
                    bared.head,
                    bared.until,
                    bared.renumbering,
                    bared.left_out,
                    bared.blanks,
                )
            });
        let start = media
            .stream
            .stream_position()
            .map_err(|source| Error::source(taking.location, source))?;

        if !head.is_empty() {
            digest.note(&head);
            file.write_all(&head)
                .map_err(|source| Error::io(VaultOp::Write, &staging, source))?;
            held += head.len() as u64;
        }

        let mut rest: Box<dyn Read> = match until {
            Some(until) => Box::new((&mut media.stream).take(until.saturating_sub(start))),

            None if !left_out.is_empty() => {
                Box::new(chunks::Passing::over(&mut media.stream, start, left_out))
            }

            None => Box::new(&mut media.stream),
        };

        if let Some(renumbering) = renumbering {
            rest = Box::new(ogg::Renumbered::over(rest, renumbering));
        }

        if !blanks.is_empty() {
            rest = Box::new(blanks::Blanked::over(rest, start, blanks));
        }

        let mut buffer = vec![0_u8; COPY_BYTES];

        loop {
            taking.halt.heard()?;

            let read = rest
                .read(&mut buffer)
                .map_err(|source| Error::source(taking.location, source))?;

            if read == 0 {
                break;
            }

            digest.note(&buffer[..read]);
            file.write_all(&buffer[..read])
                .map_err(|source| Error::io(VaultOp::Write, &staging, source))?;
            held += read as u64;
        }

        file.sync_all()
            .map_err(|source| Error::io(VaultOp::Settle, &staging, source))?;

        if held == 0 {
            return Ok(None);
        }

        let came_out = held_unless_halted(read_back(&staging, Some(heard_at), taking.halt))?;
        Ok(Some(Copied {
            staging,
            key: digest.settled(),
            came_out,
            stripped,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn settled(
        &self,
        weighing: Weighing,
        staging: &Path,
        went_in: Heard,
        extension: &str,
        form: Form,
        spec: StreamSpec,
        codec: Codec,
        format: SampleFormat,
        halt: Halt<'_>,
    ) -> Result<Keeping> {
        let key = went_in.key(form);
        let frames = went_in.frames;
        let holds = held_unless_halted(read_back(staging, Some(format), halt))?
            .is_some_and(|read| went_in.held_by(read));

        if !holds {
            self.discard(staging)?;
            return Ok(Keeping::Refused(Refusal::NotValidated));
        }

        let target = self.object_path(key, extension);
        let landing = self.landed_or_standing(
            staging,
            &target,
            weighing,
            Expected::Sound(form, &went_in),
            halt,
        )?;

        Ok(landing.kept(Kept {
            key,
            form,
            path: target,
            bytes: 0,
            was: 0,
            spec,
            frames,
            codec,
            deduped: false,
            replaced: false,
            declared: Box::default(),
            bits: 0,
        }))
    }

    fn landed_or_standing(
        &self,
        staging: &Path,
        target: &Path,
        weighing: Weighing,
        expected: Expected<'_>,
        halt: Halt<'_>,
    ) -> Result<Landing> {
        let staged = self.sized(staging)?;

        let landing = loop {
            let seen = Seen::of(target);
            let judged = match (seen, expected) {
                (_, Expected::Bytes(key)) => Judged::ByItsBytes(key),
                (None, Expected::Sound(..)) => Judged::Heard(false),

                (Some(standing), Expected::Sound(form, heard))
                    if weighing.hinges_on_the_standing(staged, standing.bytes) =>
                {
                    Judged::Heard(self.holds_every_frame(target, form, heard, halt)?)
                }

                (Some(_), Expected::Sound(form, heard)) => {
                    Judged::Heard(holds_the_sound(target, form, heard))
                }
            };

            let _landing = self.landing.lock();

            if Seen::of(target) != seen {
                continue;
            }

            let standing = seen
                .map(|seen| seen.bytes)
                .filter(|&standing| match judged {
                    Judged::Heard(sound) => sound,

                    Judged::ByItsBytes(key) => {
                        standing == staged && holds_the_bytes(target, key).unwrap_or(false)
                    }
                });

            if seen.is_some() && standing.is_none() {
                tracing::warn!(path = %target.display(), "an object under this key holds something else and is replaced");
            }

            break match standing {
                None if weighing.fits(staged) => Landing::Landed(self.landed(staging, target)?),
                None => Landing::NoSmaller,

                Some(standing)
                    if weighing.renewing && staged < standing && weighing.fits(staged) =>
                {
                    Landing::Replaced(self.landed(staging, target)?)
                }

                Some(standing) if weighing.fits(standing) => Landing::Deduped(standing),
                Some(_) => Landing::NoSmaller,
            };
        };

        if !matches!(landing, Landing::Landed(_) | Landing::Replaced(_)) {
            self.discard(staging)?;
        }
        Ok(landing)
    }

    fn standing_holding(
        &self,
        target: &Path,
        form: Form,
        heard: &Heard,
        halt: Halt<'_>,
    ) -> Result<Option<u64>> {
        loop {
            let Some(seen) = Seen::of(target) else {
                return Ok(None);
            };
            let holds = self.holds_every_frame(target, form, heard, halt)?;

            if Seen::of(target) == Some(seen) {
                return Ok(holds.then_some(seen.bytes));
            }
        }
    }

    fn holds_every_frame(
        &self,
        target: &Path,
        form: Form,
        heard: &Heard,
        halt: Halt<'_>,
    ) -> Result<bool> {
        if !holds_the_sound(target, form, heard) {
            return Ok(false);
        }

        let read = match form {
            Form::Flac => read_back(target, Some(heard.spec.format), halt),
            Form::Wave => self.read_back_packed(target, Some(heard.spec.format), halt),
            Form::Kept => return Ok(true),
        };
        Ok(held_unless_halted(read)?.is_some_and(|read| heard.held_by(read)))
    }

    fn read_back_packed(
        &self,
        path: &Path,
        format: Option<SampleFormat>,
        halt: Halt<'_>,
    ) -> Result<Heard> {
        let sources = Sources::local().and(Arc::new(VaultFiles::over(self)));
        read_back_through(&sources, path, format, halt)
    }

    fn object_path(&self, key: VaultKey, extension: &str) -> PathBuf {
        self.root
            .join(AUDIO)
            .join(key.fanout())
            .join(format!("{key}.{extension}"))
    }

    fn cover_path(&self, key: VaultKey, extension: &str) -> PathBuf {
        self.root
            .join(COVERS)
            .join(key.fanout())
            .join(format!("{key}.{extension}"))
    }

    fn staged(&self, extension: &str) -> Result<Staged> {
        let nth = STAGED.fetch_add(1, Ordering::Relaxed);
        let path = self
            .root
            .join(STAGING)
            .join(format!("{}-{nth}.{extension}", process::id()));
        let held = Held::made(&path).map_err(|source| Error::io(VaultOp::Stage, &path, source))?;
        Ok(Staged { path, _held: held })
    }

    fn landed(&self, staging: &Path, target: &Path) -> Result<u64> {
        self.inside(staging)?;
        self.inside(target)?;

        let folder = target.parent().ok_or_else(|| Error::OutsideTheVault {
            path: target.to_path_buf(),
        })?;
        let made = !folder.is_dir();

        fs::create_dir_all(folder)
            .map_err(|source| Error::io(VaultOp::MakeFolder, folder, source))?;
        fs::rename(staging, target).map_err(|source| Error::io(VaultOp::Settle, target, source))?;

        let landed = self.sized(target)?;

        settled_folder(folder);

        if made && let Some(above) = folder.parent() {
            settled_folder(above);
        }
        Ok(landed)
    }

    fn discard(&self, path: &Path) -> Result<()> {
        self.forget(path).map(|_| ())
    }

    fn inside(&self, path: &Path) -> Result<()> {
        if self.holds(path) {
            Ok(())
        } else {
            Err(Error::OutsideTheVault {
                path: path.to_path_buf(),
            })
        }
    }

    fn sized(&self, path: &Path) -> Result<u64> {
        fs::metadata(path)
            .map(|held| held.len())
            .map_err(|source| Error::io(VaultOp::Read, path, source))
    }

    fn read_inside(&self, path: &Path) -> Result<Vec<u8>> {
        self.inside(path)?;
        fs::read(path).map_err(|source| Error::io(VaultOp::Read, path, source))
    }

    fn written_inside(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        self.inside(path)?;

        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)
                .map_err(|source| Error::io(VaultOp::MakeFolder, folder, source))?;
        }

        let mut file =
            File::create(path).map_err(|source| Error::io(VaultOp::Stage, path, source))?;

        file.write_all(bytes)
            .map_err(|source| Error::io(VaultOp::Write, path, source))?;
        file.sync_all()
            .map_err(|source| Error::io(VaultOp::Settle, path, source))
    }

    fn walked(&self, folder: &Path, into: &mut Vec<PathBuf>) -> Result<()> {
        let reading = match fs::read_dir(folder) {
            Ok(reading) => reading,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(source) => return Err(Error::io(VaultOp::Walk, folder, source)),
        };

        for entry in reading {
            let entry = entry.map_err(|source| Error::io(VaultOp::Walk, folder, source))?;
            let path = entry.path();
            if path.is_dir() {
                self.walked(&path, into)?;
            } else if named(&path).is_some() {
                into.push(path);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sweep {
    Taking,
    Counting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sweeping {
    WhatCrashed,
    AllButTheLiving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StagedBy {
    Living,
    Gone,
    Unnamed,
}

impl Sweeping {
    const fn takes(self, staged: StagedBy) -> bool {
        match (self, staged) {
            (_, StagedBy::Living) | (Self::WhatCrashed, StagedBy::Unnamed) => false,
            (_, StagedBy::Gone) | (Self::AllButTheLiving, StagedBy::Unnamed) => true,
        }
    }
}

fn staged_by(path: &Path) -> StagedBy {
    let pid = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.split_once('-'))
        .and_then(|(pid, _)| pid.parse::<u32>().ok());
    match pid.map(|pid| writer::writer_of(path, pid)) {
        None => StagedBy::Unnamed,
        Some(Writer::Living) => StagedBy::Living,
        Some(Writer::Gone) => StagedBy::Gone,
    }
}

fn settled_folder(folder: &Path) {
    let settled = file_facts::sync_directory(folder);

    if let Err(error) = settled {
        tracing::warn!(folder = %folder.display(), %error, "an object landed but its folder could not be made durable");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stripping {
    Bare(Container),
    Whole,
}

struct Copied {
    staging: Staged,
    key: VaultKey,
    came_out: Option<Heard>,
    stripped: bool,
}

impl Copied {
    fn holds_what(&self, went_in: Heard) -> bool {
        self.came_out.is_some_and(|came_out| {
            went_in.pcm == came_out.pcm && went_in.frames == came_out.frames
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Heard {
    pcm: VaultKey,
    frames: Frames,
    spec: StreamSpec,
    speakers: Speakers,
}

impl Heard {
    fn key(&self, form: Form) -> VaultKey {
        Sound::placed(self.spec, self.speakers, form).keyed(self.pcm)
    }

    fn answers_to(&self, key: VaultKey, form: Form) -> bool {
        key == self.key(form) || key == self.pcm
    }

    fn held_by(self, read: Self) -> bool {
        self.pcm == read.pcm
            && self.frames == read.frames
            && self.spec.rate == read.spec.rate
            && self.spec.channel_count() == read.spec.channel_count()
            && self.speakers.held_by(read.speakers)
    }
}

fn holds_the_bytes(path: &Path, key: VaultKey) -> io::Result<bool> {
    let mut digest = Digest::default();
    let mut file = File::open(path)?;
    let mut buffer = vec![0_u8; COPY_BYTES];

    loop {
        let read = file.read(&mut buffer)?;

        if read == 0 {
            break;
        }

        digest.note(&buffer[..read]);
    }
    Ok(digest.settled() == key)
}

fn holds_the_sound(target: &Path, form: Form, heard: &Heard) -> bool {
    let declared = match form {
        Form::Flac => standing::of_a_flac(target),
        Form::Wave => standing::of_a_packed_wave(target),
        Form::Kept => return true,
    };
    declared.is_some_and(|declared| {
        declared.rate == heard.spec.rate.hz()
            && declared.channels == heard.spec.channel_count().get()
            && declared.frames == heard.frames
            && declared.digest.is_none_or(|digest| digest == heard.pcm)
    })
}

fn read_back(path: &Path, format: Option<SampleFormat>, halt: Halt<'_>) -> Result<Heard> {
    read_back_through(&Sources::local(), path, format, halt)
}

fn held_unless_halted(read: Result<Heard>) -> Result<Option<Heard>> {
    match read {
        Err(Error::Halted) => Err(Error::Halted),
        read => Ok(read.ok()),
    }
}

fn read_back_through(
    sources: &Sources,
    path: &Path,
    format: Option<SampleFormat>,
    halt: Halt<'_>,
) -> Result<Heard> {
    let location = MediaLocation::local(path);
    let (mut decoder, info) = Decoder::open(sources, &location)
        .map_err(|source| Error::codec(VaultOp::Verify, source))?;
    pcm_of(&mut decoder, &info, format, halt)
}

fn reopened(taking: &Taking<'_>, format: SampleFormat) -> Result<Decoder> {
    let opened = match taking.span {
        Some(span) => Decoder::open_span(taking.sources, taking.location, span),
        None => Decoder::open(taking.sources, taking.location),
    };
    let (mut decoder, _) = opened.map_err(|source| Error::codec(VaultOp::Read, source))?;

    decoder.refuse_holes();
    decoder.set_output_format(format);
    Ok(decoder)
}

const fn unnarrowed(info: &MediaInfo) -> SampleFormat {
    match info.spec.format.is_float() {
        true => SampleFormat::F32,
        false => SampleFormat::S32,
    }
}

const fn flac_depth(bits: u8) -> (SampleFormat, u8) {
    if bits <= SIXTEEN_BIT_CEILING {
        (SampleFormat::S16, SIXTEEN_BIT_CEILING)
    } else {
        (SampleFormat::S24, WIDEST_FLAC_BITS)
    }
}

fn pcm_of(
    decoder: &mut Decoder,
    info: &MediaInfo,
    format: Option<SampleFormat>,
    halt: Halt<'_>,
) -> Result<Heard> {
    let bits = info
        .bits_per_coded_sample
        .unwrap_or_else(|| info.spec.format.valid_bits());
    let format = format.unwrap_or(info.spec.format);

    let in_full = format.is_float() && Form::floats_wider_than_a_wave(info.spec, bits);
    let narrowing = match format.is_float() {
        true => Narrowing::between(format, format),
        false => Narrowing::between(SampleFormat::S32, format),
    };

    decoder.set_output_format(narrowing.decoded_as());
    decoder.refuse_holes();
    decoder.follow_format_changes();

    if in_full {
        decoder.hear_in_full();
    }

    let spec = StreamSpec::new(info.spec.rate, info.spec.channels, format);
    let mut block = AudioBuffer::empty(StreamSpec {
        format: narrowing.decoded_as(),
        ..spec
    });
    let mut bytes = Vec::new();
    let mut widened = Vec::new();
    let mut digest = Digest::default();
    let mut dropped_live_bits = false;
    let mut frames = 0_u64;

    loop {
        halt.heard()?;

        let status = decoder
            .next_block(&mut block)
            .map_err(|source| Error::codec(VaultOp::Verify, source))?;
        match status {
            DecodeStatus::EndOfStream => break,
            DecodeStatus::Reformatted(sounding) => digest.turned(sounding),

            DecodeStatus::Decoded => {
                if in_full {
                    pcm::in_full(decoder.heard_in_full(), &mut bytes);
                } else if narrowing.drops() {
                    pcm::widened(&block, &mut widened);

                    if !narrowing.narrowed(&mut widened) && !dropped_live_bits {
                        dropped_live_bits = true;
                        digest.dropped_live_bits();
                    }

                    pcm::packed(&widened, format, &mut bytes);
                } else {
                    pcm::little_endian(&block, &mut bytes);
                }

                digest.note(&bytes);
                frames += block.frames() as u64;
            }
        }
    }

    Ok(Heard {
        pcm: digest.settled(),
        frames: Frames(frames),
        spec,
        speakers: info.speakers,
    })
}

fn sized_source(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().map(|held| held.len())
}

fn share_of(taking: &Taking<'_>, span: FrameSpan) -> Option<u64> {
    let size = taking.location.as_path().and_then(sized_source)?;
    let whole = probe(taking.sources, taking.location).ok()?.duration?;
    let held = span.within(whole).frames()?;

    if whole == Frames::ZERO {
        return None;
    }

    let share = u128::from(size) * u128::from(held.get()) / u128::from(whole.get());
    u64::try_from(share).ok()
}

impl Landing {
    fn kept(self, landed: Kept) -> Keeping {
        let (bytes, deduped, replaced) = match self {
            Self::Landed(bytes) => (bytes, false, false),
            Self::Deduped(bytes) => (bytes, true, false),
            Self::Replaced(bytes) => (bytes, false, true),
            Self::NoSmaller => return Keeping::Refused(Refusal::NoSmaller),
        };
        Keeping::Kept(Kept {
            bytes,
            was: bytes,
            deduped,
            replaced,
            ..landed
        })
    }
}

fn weighed(kept: Keeping, was: Option<u64>, declared: Box<TagSet>, bits: u8) -> Keeping {
    match kept {
        Keeping::Kept(kept) => Keeping::Kept(Kept {
            was: was.unwrap_or(kept.bytes),
            declared,
            bits,
            ..kept
        }),
        refused @ Keeping::Refused(_) => refused,
    }
}

fn kept_as_it_came(path: &Path) -> Option<ImageFormat> {
    let extension = path.extension()?.to_str()?;
    AS_IT_CAME
        .into_iter()
        .find(|format| format.extension() == extension)
}

fn names_a_place_inside(within: &Path) -> bool {
    within.components().next().is_some()
        && within
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn named(path: &Path) -> Option<VaultKey> {
    let name = path.file_name()?.to_str()?;
    let stem = name.split('.').next()?;
    VaultKey::read(stem).ok()
}

fn named_extension(location: &MediaLocation) -> String {
    sanitised_extension(location.extension())
}

fn sanitised_extension(extension: Option<&str>) -> String {
    let named: String = extension
        .unwrap_or(UNNAMED_EXTENSION)
        .chars()
        .filter(|letter| letter.is_ascii_alphanumeric())
        .take(LONGEST_EXTENSION)
        .collect::<String>()
        .to_ascii_lowercase();

    if named.is_empty() {
        UNNAMED_EXTENSION.to_owned()
    } else {
        named
    }
}

fn compressed_name(extension: &str) -> String {
    format!("{extension}.{COMPRESSED_EXTENSION}")
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn a_delivery_past_the_cap_is_refused_and_leaves_nothing_in_staging() {
        let root = std::env::temp_dir().join(format!("resonate-vault-unit-{}", process::id()));
        let vault = Vault::make(&root).expect("a vault");
        let mut delivery = Cursor::new(vec![0_u8; 65]);

        let kept = vault
            .keep_delivered_under(&mut delivery, "wav", 64)
            .expect("a refusal rather than a failure");

        assert_eq!(kept, Keeping::Refused(Refusal::TooLarge));
        assert_eq!(
            fs::read_dir(root.join(STAGING))
                .expect("the staging folder")
                .count(),
            0
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn an_object_whose_folder_could_not_be_synced_after_the_rename_is_reported_landed() {
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(format!("resonate-vault-folder-{}", process::id()));
        let vault = Vault::make(&root).expect("a vault");
        let target = vault.object_path(VaultKey::of([7; 16]), FLAC_EXTENSION);
        let folder = target.parent().expect("a fanout folder");

        fs::create_dir_all(folder).expect("the folder");
        fs::set_permissions(folder, fs::Permissions::from_mode(0o300)).expect("write only");

        let unreadable = File::open(folder).is_err();

        let staging = vault.staged(FLAC_EXTENSION).expect("a staging file");

        fs::write(&staging, b"an object").expect("a staged write");

        let landed = vault.landed(&staging, &target);

        fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).expect("restored");

        if unreadable {
            assert_eq!(landed.expect("landed"), 9);
            assert_eq!(fs::read(&target).expect("the object"), b"an object");
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_staging_file_is_taken_away_whatever_came_of_the_write() {
        let root = std::env::temp_dir().join(format!("resonate-vault-staging-{}", process::id()));
        let vault = Vault::make(&root).expect("a vault");

        let failed: Result<()> = (|| {
            let staging = vault.staged(FLAC_EXTENSION)?;

            fs::write(&staging, b"half an object").expect("a staged write");
            Err(Error::io(
                VaultOp::Write,
                &staging,
                std::io::Error::other("the disc filled"),
            ))
        })();

        assert!(failed.is_err());
        assert_eq!(
            fs::read_dir(vault.root().join(STAGING))
                .expect("the staging folder")
                .count(),
            0
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_crashed_imports_staging_is_swept_when_the_vault_opens_and_a_living_ones_is_not() {
        const PAST_EVERY_PID: u32 = (1 << 22) + 1;

        let root = std::env::temp_dir().join(format!("resonate-vault-crashed-{}", process::id()));
        let _ = fs::remove_dir_all(&root);

        drop(Vault::make(&root).expect("a vault"));

        let staging = root.join(STAGING);
        let crashed = staging.join(format!("{PAST_EVERY_PID}-7.flac"));
        let living = staging.join(format!("{}-7.flac", process::id()));
        let unnamed = staging.join("stray.flac");

        for path in [&crashed, &living, &unnamed] {
            fs::write(path, b"half an object").expect("a staged write");
        }

        std::fs::File::options()
            .write(true)
            .open(&crashed)
            .and_then(|file| {
                file.set_modified(
                    std::time::SystemTime::now()
                        - resonate_core::writer::UNHELD_AND_UNTOUCHED_FOR * 2,
                )
            })
            .expect("a file left long ago");

        let sandboxed = staging.join(format!("{PAST_EVERY_PID}-8.flac"));
        let held = Held::made(&sandboxed).expect("a staged write another namespace holds");

        let vault = Vault::open(&root).expect("a vault");
        let sandboxed_after_opening = sandboxed.exists();
        let crashed_after_opening = crashed.exists();
        let living_after_opening = living.exists();
        let unnamed_after_opening = unnamed.exists();
        let pruned = vault.sweep_the_staging().expect("a sweep");
        let living_after_pruning = living.exists();
        let unnamed_after_pruning = unnamed.exists();

        drop(held);

        let _ = fs::remove_dir_all(&root);

        assert!(sandboxed_after_opening);
        assert!(!crashed_after_opening);
        assert!(living_after_opening);
        assert!(unnamed_after_opening);
        assert_eq!(pruned, 1);
        assert!(living_after_pruning);
        assert!(!unnamed_after_pruning);
    }

    fn toned(frames: u32, seed: u32) -> Vec<u8> {
        const RATE: u32 = 44_100;

        let mut state = seed;
        let mut data = Vec::with_capacity(frames as usize * 4);

        for at in 0..frames {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

            let noise = ((state >> 16) & 0xff) as i32 - 0x80;
            let tone = ((f64::from(at) * 0.05).sin() * 6000.0) as i32;

            for sample in [tone + noise, tone - noise] {
                data.extend_from_slice(&(sample as i16).to_le_bytes());
            }
        }

        let mut wave = b"RIFF".to_vec();

        wave.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wave.extend_from_slice(b"WAVEfmt ");
        wave.extend_from_slice(&16_u32.to_le_bytes());
        wave.extend_from_slice(&1_u16.to_le_bytes());
        wave.extend_from_slice(&2_u16.to_le_bytes());
        wave.extend_from_slice(&RATE.to_le_bytes());
        wave.extend_from_slice(&(RATE * 4).to_le_bytes());
        wave.extend_from_slice(&4_u16.to_le_bytes());
        wave.extend_from_slice(&16_u16.to_le_bytes());
        wave.extend_from_slice(b"data");
        wave.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wave.extend_from_slice(&data);
        wave
    }

    fn padded_declaring(object: &[u8], digest: VaultKey) -> Vec<u8> {
        const PADDING_LAST: u8 = 0x81;
        const PADDING_BYTES: u32 = 8 << 10;
        const STREAM_INFO_AT: usize = 4;
        const BLOCK_HEADER_BYTES: usize = 4;
        const STREAM_INFO_BYTES: usize = 34;
        const FRAMES_AT: usize = STREAM_INFO_AT + BLOCK_HEADER_BYTES + STREAM_INFO_BYTES;
        const DIGEST_AT: usize = FRAMES_AT - crate::key::KEY_BYTES;

        let mut copy = object[..FRAMES_AT].to_vec();

        copy[STREAM_INFO_AT] = 0;
        copy[DIGEST_AT..FRAMES_AT].copy_from_slice(digest.as_bytes());
        copy.push(PADDING_LAST);
        copy.extend_from_slice(&PADDING_BYTES.to_be_bytes()[1..]);
        copy.extend_from_slice(&[0; PADDING_BYTES as usize]);
        copy.extend_from_slice(&object[FRAMES_AT..]);
        copy
    }

    fn kept_from(vault: &Vault, path: &Path) -> Kept {
        match vault
            .keep(&Taking {
                sources: &Sources::local(),
                location: &MediaLocation::local(path),
                span: None,
                renewing: false,
                foretold: None,
                replacing: None,
                halt: Halt::NEVER,
            })
            .expect("a keeping")
        {
            Keeping::Kept(kept) => kept,
            Keeping::Refused(refusal) => panic!("refused as {refusal:?}"),
        }
    }

    fn encodes_begun() -> usize {
        flac::ENCODES_BEGUN.with(std::cell::Cell::get)
    }

    #[test]
    fn a_flac_declaring_the_digest_of_an_object_standing_is_deduped_without_an_encode() {
        let root = std::env::temp_dir().join(format!("resonate-vault-foretold-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        let vault = Vault::make(root.join("vault")).expect("a vault");
        let first = root.join("first.wav");
        let second = root.join("second.wav");

        fs::write(&first, toned(40_000, 0x1234_5678)).expect("a written source");
        fs::write(&second, toned(40_000, 0x0bad_f00d)).expect("a written source");

        let landed = kept_from(&vault, &first);
        let other = kept_from(&vault, &second);
        let object = fs::read(&landed.path).expect("the landed object");
        let other_object = fs::read(&other.path).expect("the other object");
        let copy = root.join("copy.flac");
        let lying = root.join("lying.flac");
        let samples_alone = crate::standing::of_a_flac(&landed.path)
            .and_then(|declared| declared.digest)
            .expect("the object's own digest");

        fs::write(&copy, padded_declaring(&object, samples_alone)).expect("a copy");
        fs::write(&lying, padded_declaring(&other_object, samples_alone)).expect("a lying copy");

        let before = encodes_begun();
        let deduped = kept_from(&vault, &copy);
        let after_the_copy = encodes_begun();
        let weighed = kept_from(&vault, &lying);
        let after_the_lie = encodes_begun();
        let _ = fs::remove_dir_all(&root);

        assert_eq!(landed.form, Form::Flac);
        assert_ne!(landed.key, samples_alone);
        assert!(!landed.deduped);
        assert!(deduped.deduped);
        assert_eq!(deduped.key, landed.key);
        assert_eq!(deduped.path, landed.path);
        assert_eq!(deduped.frames, landed.frames);
        assert_eq!(after_the_copy, before, "a duplicate was encoded again");
        assert_eq!(
            weighed.key, other.key,
            "a declared digest was taken on trust"
        );
        assert!(weighed.deduped);
        assert_eq!(after_the_lie, after_the_copy + 1);
    }

    #[test]
    fn a_wave_whose_key_the_catalog_foretells_is_deduped_without_an_encode() {
        let root = std::env::temp_dir().join(format!("resonate-vault-told-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        let vault = Vault::make(root.join("vault")).expect("a vault");
        let first = root.join("first.wav");
        let again = root.join("again.wav");
        let other = root.join("other.wav");

        fs::write(&first, toned(40_000, 0x1234_5678)).expect("a written source");
        fs::write(&again, toned(40_000, 0x1234_5678)).expect("a written source");
        fs::write(&other, toned(40_000, 0x0bad_f00d)).expect("a written source");

        let landed = kept_from(&vault, &first);
        let foretold = |path: &Path| match vault
            .keep(&Taking {
                sources: &Sources::local(),
                location: &MediaLocation::local(path),
                span: None,
                renewing: false,
                foretold: Some(landed.key),
                replacing: None,
                halt: Halt::NEVER,
            })
            .expect("a keeping")
        {
            Keeping::Kept(kept) => kept,
            Keeping::Refused(refusal) => panic!("refused as {refusal:?}"),
        };

        let before = encodes_begun();
        let deduped = foretold(&again);
        let after_the_copy = encodes_begun();
        let weighed = foretold(&other);
        let after_the_other = encodes_begun();
        let _ = fs::remove_dir_all(&root);

        assert!(deduped.deduped);
        assert_eq!(deduped.key, landed.key);
        assert_eq!(deduped.frames, landed.frames);
        assert_eq!(after_the_copy, before, "a foretold duplicate was encoded");
        assert!(!weighed.deduped);
        assert_ne!(weighed.key, landed.key, "a foretold key was taken on trust");
        assert_eq!(after_the_other, after_the_copy + 1);
    }

    #[test]
    fn a_path_within_the_vault_never_names_one_outside_it() {
        let root = std::env::temp_dir().join(format!("resonate-vault-within-{}", process::id()));
        let vault = Vault::make(&root).expect("a vault");

        assert!(vault.at(Path::new("../elsewhere")).is_err());
        assert!(vault.at(Path::new("/etc/passwd")).is_err());
        assert!(vault.at(Path::new("")).is_err());

        let inside = vault
            .at(Path::new("covers/ab/ab.jxl"))
            .expect("a place inside");

        assert_eq!(
            vault.within(&inside).expect("a place inside"),
            Path::new("covers/ab/ab.jxl")
        );
        assert!(vault.within(Path::new("/elsewhere/covers/ab.jxl")).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_vault_opened_where_none_is_makes_nothing_there_and_one_made_is_opened_after() {
        let mount =
            std::env::temp_dir().join(format!("resonate-vault-unmounted-{}", process::id()));
        let _ = fs::remove_dir_all(&mount);

        fs::create_dir_all(&mount).expect("an empty mount point");

        let root = mount.join("vault");

        let opened = Vault::open(&root);
        let mount_left_empty = Vault::open(&mount);
        let left_bare = fs::read_dir(&mount).map(|entries| entries.count()).ok();
        let made = Vault::make(&root).map(|vault| vault.root().to_path_buf());
        let reopened = Vault::open(&root).is_ok();
        let _ = fs::remove_dir_all(&mount);

        assert!(
            matches!(opened, Err(Error::NotThere { .. })),
            "{:?}",
            opened.err()
        );
        assert!(
            matches!(mount_left_empty, Err(Error::NotThere { .. })),
            "an empty folder was opened as a vault"
        );
        assert_eq!(
            left_bare,
            Some(0),
            "opening a vault that was not there made one"
        );
        assert!(made.is_ok());
        assert!(reopened);
    }

    #[test]
    fn a_failure_on_the_vaults_own_disc_is_told_from_one_of_the_source() {
        let root = std::env::temp_dir().join(format!("resonate-vault-failed-{}", process::id()));
        let vault = Vault::make(&root).expect("a vault");
        let root = root.canonicalize().expect("a canonical vault");
        let failed = |path: PathBuf, kind: io::ErrorKind| Error::Io {
            op: VaultOp::Write,
            path,
            source: io::Error::from(kind),
        };

        assert!(vault.failed_itself(&failed(
            root.join("staging").join("x"),
            io::ErrorKind::Other
        )));
        assert!(vault.failed_itself(&failed(
            PathBuf::from("/music/a.flac"),
            io::ErrorKind::StorageFull
        )));
        assert!(!vault.failed_itself(&failed(
            PathBuf::from("/music/a.flac"),
            io::ErrorKind::Other
        )));
        assert!(!vault.failed_itself(&Error::Unencodable {
            rate: 1,
            channels: 1,
            bits: 1
        }));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_path_climbing_out_of_the_vault_is_not_held_by_it() {
        let root = std::env::temp_dir().join(format!("resonate-vault-climbing-{}", process::id()));
        let vault = Vault::make(&root).expect("a vault");
        let root = root.canonicalize().expect("a canonical vault");

        let climbing = root.join("..").join("elsewhere.flac");
        let deeper = root.join("audio").join("..").join("..").join("etc");

        assert!(!vault.holds(&climbing));
        assert!(!vault.holds(&deeper));
        assert!(vault.read_inside(&climbing).is_err());
        assert!(vault.holds(&root.join("audio").join("ab.flac")));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_extension_that_could_name_a_path_is_written_as_its_letters_alone() {
        assert_eq!(sanitised_extension(Some("../FLAC")), "flac");
        assert_eq!(sanitised_extension(Some("/")), UNNAMED_EXTENSION);
        assert_eq!(sanitised_extension(None), UNNAMED_EXTENSION);
    }
}
