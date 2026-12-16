use std::{
    borrow::Cow,
    ffi::{OsStr, OsString},
    fmt,
    fs::{self, File, Metadata, OpenOptions},
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
};

use lofty::{
    TextEncoding,
    ape::{ApeItem, ApeTag},
    config::{ParseOptions, WriteOptions},
    error::{FileEncodingError, TagEncodingError},
    file::{FileType, TaggedFileExt as _},
    id3::v2::{BinaryFrame, Frame, FrameId, Id3v2Tag, KeyValueFrame, UnsynchronizedTextFrame},
    io::FileLike,
    picture::{MimeType, Picture, PictureType},
    probe::Probe,
    tag::{ItemKey, ItemValue, Tag, TagExt as _, TagItem, TagType},
};
use resonate_core::{
    Decibels, MediaLocation,
    file_facts::{self, FileStamp},
    naming, os_bytes,
    positioned::FileExt as _,
    writer::{self, Held, Writer},
};

use crate::{
    CoverArt, Error, Picturing, Result, TagSet,
    counted::{Counted, counts},
    dsd,
    insert::{Fallocate, Shifting, lengthened},
    journal::{
        Torn, Unsettled, WholeCopy, mend_what_a_dead_writer_left, mend_what_was_left_in,
        staged_elsewhere_name,
    },
    matroska_tags::{self, Attached, Rewrite},
    ogg,
    overlay::{Landing, MOST_BYTES_WRITTEN_IN_PLACE, Overlay},
    padded::{Head, Rebuilt, Room},
    probe::probe_pictured_from,
    probe_pictured,
    riff::MAX_ID3_CHUNK_BYTES,
    source::{FormatHint, Media, Reading, Sources},
    sylt::{self, Voiced},
    tags::{TagSource, Tagged},
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum TagField {
    Title,
    Artist,
    Album,
    AlbumArtist,
    TrackNumber,
    TrackTotal,
    DiscNumber,
    DiscTotal,
    Date,
    Label,
    CatalogNumber,
    Barcode,
    Isrc,
    MusicBrainzTrackId,
    MusicBrainzReleaseTrackId,
    MusicBrainzAlbumId,
    MusicBrainzArtistId,
    MusicBrainzAlbumArtistId,
    MusicBrainzReleaseGroupId,
    Genre,
    Composer,
    Conductor,
    Lyricist,
    Performer,
    Remixer,
    Engineer,
    Producer,
    Comment,
    BeatsPerMinute,
    InitialKey,
    Compilation,
    Grouping,
    Copyright,
    ReplayGainTrackGain,
    ReplayGainTrackPeak,
    ReplayGainAlbumGain,
    ReplayGainAlbumPeak,
    ArtistSort,
    AlbumArtistSort,
    TitleSort,
    AlbumSort,
    Lyrics,
}

const COMPILED: &str = "1";
const MATROSKA_AUDIO_EXTENSION: &str = "mka";
const COVER_FILE_STEM: &str = "cover";
const MUSICIAN_CREDITS: &str = "TMCL";
const TIMED_LYRICS: &str = "SYLT";
const LISTED_APART: &str = "; ";
const APE_BEATS: &str = "BPM";
const APE_KEY: &str = "Key";

impl TagField {
    pub const ALL: [Self; 42] = [
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::AlbumArtist,
        Self::TrackNumber,
        Self::TrackTotal,
        Self::DiscNumber,
        Self::DiscTotal,
        Self::Date,
        Self::Label,
        Self::CatalogNumber,
        Self::Barcode,
        Self::Isrc,
        Self::MusicBrainzTrackId,
        Self::MusicBrainzReleaseTrackId,
        Self::MusicBrainzAlbumId,
        Self::MusicBrainzArtistId,
        Self::MusicBrainzAlbumArtistId,
        Self::MusicBrainzReleaseGroupId,
        Self::Genre,
        Self::Composer,
        Self::Conductor,
        Self::Lyricist,
        Self::Performer,
        Self::Remixer,
        Self::Engineer,
        Self::Producer,
        Self::Comment,
        Self::BeatsPerMinute,
        Self::InitialKey,
        Self::Compilation,
        Self::Grouping,
        Self::Copyright,
        Self::ReplayGainTrackGain,
        Self::ReplayGainTrackPeak,
        Self::ReplayGainAlbumGain,
        Self::ReplayGainAlbumPeak,
        Self::ArtistSort,
        Self::AlbumArtistSort,
        Self::TitleSort,
        Self::AlbumSort,
        Self::Lyrics,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Album => "album",
            Self::AlbumArtist => "album artist",
            Self::TrackNumber => "track number",
            Self::TrackTotal => "track total",
            Self::DiscNumber => "disc number",
            Self::DiscTotal => "disc total",
            Self::Date => "date",
            Self::Label => "label",
            Self::CatalogNumber => "catalogue number",
            Self::Barcode => "barcode",
            Self::Isrc => "ISRC",
            Self::MusicBrainzTrackId => "musicbrainz track id",
            Self::MusicBrainzReleaseTrackId => "musicbrainz release track id",
            Self::MusicBrainzAlbumId => "musicbrainz album id",
            Self::MusicBrainzArtistId => "musicbrainz artist id",
            Self::MusicBrainzAlbumArtistId => "musicbrainz album artist id",
            Self::MusicBrainzReleaseGroupId => "musicbrainz release group id",
            Self::Genre => "genre",
            Self::Composer => "composer",
            Self::Conductor => "conductor",
            Self::Lyricist => "lyricist",
            Self::Performer => "performer",
            Self::Remixer => "remixer",
            Self::Engineer => "engineer",
            Self::Producer => "producer",
            Self::Comment => "comment",
            Self::BeatsPerMinute => "bpm",
            Self::InitialKey => "initial key",
            Self::Compilation => "compilation",
            Self::Grouping => "grouping",
            Self::Copyright => "copyright",
            Self::ReplayGainTrackGain => "replaygain track gain",
            Self::ReplayGainTrackPeak => "replaygain track peak",
            Self::ReplayGainAlbumGain => "replaygain album gain",
            Self::ReplayGainAlbumPeak => "replaygain album peak",
            Self::ArtistSort => "artist sort",
            Self::AlbumArtistSort => "album artist sort",
            Self::TitleSort => "title sort",
            Self::AlbumSort => "album sort",
            Self::Lyrics => "lyrics",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.as_str() == name)
    }

    pub fn read(self, tags: &TagSet) -> Option<String> {
        match self {
            Self::Title => tags.title.clone(),
            Self::Artist => tags.artist.clone(),
            Self::Album => tags.album.clone(),
            Self::AlbumArtist => tags.album_artist.clone(),
            Self::TrackNumber => tags.track_number.map(|number| number.to_string()),
            Self::TrackTotal => tags.track_total.map(|total| total.to_string()),
            Self::DiscNumber => tags.disc_number.map(|number| number.to_string()),
            Self::DiscTotal => tags.disc_total.map(|total| total.to_string()),
            Self::Date => tags.date.clone(),
            Self::Label => tags.label.clone(),
            Self::CatalogNumber => tags.catalog_number.clone(),
            Self::Barcode => tags.barcode.clone(),
            Self::Isrc => tags.isrc.clone(),
            Self::MusicBrainzTrackId => tags.musicbrainz_track_id.clone(),
            Self::MusicBrainzReleaseTrackId => tags.musicbrainz_release_track_id.clone(),
            Self::MusicBrainzAlbumId => tags.musicbrainz_album_id.clone(),
            Self::MusicBrainzArtistId => tags.musicbrainz_artist_id.clone(),
            Self::MusicBrainzAlbumArtistId => tags.musicbrainz_album_artist_id.clone(),
            Self::MusicBrainzReleaseGroupId => tags.musicbrainz_release_group_id.clone(),
            Self::Genre => tags.genre.clone(),
            Self::Composer => tags.credits.composer.clone(),
            Self::Conductor => tags.credits.conductor.clone(),
            Self::Lyricist => tags.credits.lyricist.clone(),
            Self::Performer => tags.credits.performer.clone(),
            Self::Remixer => tags.credits.remixer.clone(),
            Self::Engineer => tags.credits.engineer.clone(),
            Self::Producer => tags.credits.producer.clone(),
            Self::Comment => tags.comment.clone(),
            Self::BeatsPerMinute => tags.beats_per_minute.map(|beats| beats.to_string()),
            Self::InitialKey => tags.initial_key.clone(),
            Self::Compilation => tags.compilation.then(|| COMPILED.to_owned()),
            Self::Grouping => tags.grouping.clone(),
            Self::Copyright => tags.copyright.clone(),
            Self::ReplayGainTrackGain => tags.replay_gain.track_gain.map(spelled_gain),
            Self::ReplayGainTrackPeak => tags.replay_gain.track_peak.map(spelled_peak),
            Self::ReplayGainAlbumGain => tags.replay_gain.album_gain.map(spelled_gain),
            Self::ReplayGainAlbumPeak => tags.replay_gain.album_peak.map(spelled_peak),
            Self::ArtistSort => tags.artist_sort.clone(),
            Self::AlbumArtistSort => tags.album_artist_sort.clone(),
            Self::TitleSort => tags.title_sort.clone(),
            Self::AlbumSort => tags.album_sort.clone(),
            Self::Lyrics => tags.lyrics.clone(),
        }
    }

    pub fn set(self, tags: &mut TagSet, value: &str) {
        let text = Some(value.to_owned());
        let number = value.parse::<u32>().ok();
        match self {
            Self::Title => tags.title = text,
            Self::Artist => tags.artist = text,
            Self::Album => tags.album = text,
            Self::AlbumArtist => tags.album_artist = text,
            Self::TrackNumber => tags.track_number = number,
            Self::TrackTotal => tags.track_total = number,
            Self::DiscNumber => tags.disc_number = number,
            Self::DiscTotal => tags.disc_total = number,
            Self::Date => tags.date = text,
            Self::Label => tags.label = text,
            Self::CatalogNumber => tags.catalog_number = text,
            Self::Barcode => tags.barcode = text,
            Self::Isrc => tags.isrc = text,
            Self::MusicBrainzTrackId => tags.musicbrainz_track_id = text,
            Self::MusicBrainzReleaseTrackId => tags.musicbrainz_release_track_id = text,
            Self::MusicBrainzAlbumId => tags.musicbrainz_album_id = text,
            Self::MusicBrainzArtistId => tags.musicbrainz_artist_id = text,
            Self::MusicBrainzAlbumArtistId => tags.musicbrainz_album_artist_id = text,
            Self::MusicBrainzReleaseGroupId => tags.musicbrainz_release_group_id = text,
            Self::Genre => tags.genre = text,
            Self::Composer => tags.credits.composer = text,
            Self::Conductor => tags.credits.conductor = text,
            Self::Lyricist => tags.credits.lyricist = text,
            Self::Performer => tags.credits.performer = text,
            Self::Remixer => tags.credits.remixer = text,
            Self::Engineer => tags.credits.engineer = text,
            Self::Producer => tags.credits.producer = text,
            Self::Comment => tags.comment = text,
            Self::BeatsPerMinute => tags.beats_per_minute = number,
            Self::InitialKey => tags.initial_key = text,
            Self::Compilation => tags.compilation = value == COMPILED,
            Self::Grouping => tags.grouping = text,
            Self::Copyright => tags.copyright = text,
            Self::ReplayGainTrackGain => tags.replay_gain.track_gain = crate::tags::decibels(value),
            Self::ReplayGainTrackPeak => tags.replay_gain.track_peak = crate::tags::peak(value),
            Self::ReplayGainAlbumGain => tags.replay_gain.album_gain = crate::tags::decibels(value),
            Self::ReplayGainAlbumPeak => tags.replay_gain.album_peak = crate::tags::peak(value),
            Self::ArtistSort => tags.artist_sort = text,
            Self::AlbumArtistSort => tags.album_artist_sort = text,
            Self::TitleSort => tags.title_sort = text,
            Self::AlbumSort => tags.album_sort = text,
            Self::Lyrics => tags.lyrics = text,
        }
    }

    fn key_in(self, kind: TagType) -> Option<ItemKey> {
        match (self, kind) {
            (Self::BeatsPerMinute, TagType::VorbisComments) => Some(ItemKey::Bpm),
            (Self::BeatsPerMinute | Self::InitialKey, TagType::Ape)
            | (Self::Performer, TagType::Id3v2)
            | (Self::Lyrics, TagType::Id3v2) => None,
            (field, _) => Some(field.key()),
        }
    }

    const fn unkeyed_in(self, kind: TagType) -> bool {
        matches!(
            (self, kind),
            (Self::BeatsPerMinute | Self::InitialKey, TagType::Ape)
                | (Self::Performer, TagType::Id3v2)
                | (Self::Lyrics, TagType::Id3v2)
        )
    }

    const fn key(self) -> ItemKey {
        match self {
            Self::Title => ItemKey::TrackTitle,
            Self::Artist => ItemKey::TrackArtist,
            Self::Album => ItemKey::AlbumTitle,
            Self::AlbumArtist => ItemKey::AlbumArtist,
            Self::TrackNumber => ItemKey::TrackNumber,
            Self::TrackTotal => ItemKey::TrackTotal,
            Self::DiscNumber => ItemKey::DiscNumber,
            Self::DiscTotal => ItemKey::DiscTotal,
            Self::Date => ItemKey::RecordingDate,
            Self::Label => ItemKey::Label,
            Self::CatalogNumber => ItemKey::CatalogNumber,
            Self::Barcode => ItemKey::Barcode,
            Self::Isrc => ItemKey::Isrc,
            Self::MusicBrainzTrackId => ItemKey::MusicBrainzRecordingId,
            Self::MusicBrainzReleaseTrackId => ItemKey::MusicBrainzTrackId,
            Self::MusicBrainzAlbumId => ItemKey::MusicBrainzReleaseId,
            Self::MusicBrainzArtistId => ItemKey::MusicBrainzArtistId,
            Self::MusicBrainzAlbumArtistId => ItemKey::MusicBrainzReleaseArtistId,
            Self::MusicBrainzReleaseGroupId => ItemKey::MusicBrainzReleaseGroupId,
            Self::Genre => ItemKey::Genre,
            Self::Composer => ItemKey::Composer,
            Self::Conductor => ItemKey::Conductor,
            Self::Lyricist => ItemKey::Lyricist,
            Self::Performer => ItemKey::Performer,
            Self::Remixer => ItemKey::Remixer,
            Self::Engineer => ItemKey::Engineer,
            Self::Producer => ItemKey::Producer,
            Self::Comment => ItemKey::Comment,
            Self::BeatsPerMinute => ItemKey::IntegerBpm,
            Self::InitialKey => ItemKey::InitialKey,
            Self::Compilation => ItemKey::FlagCompilation,
            Self::Grouping => ItemKey::ContentGroup,
            Self::Copyright => ItemKey::CopyrightMessage,
            Self::ReplayGainTrackGain => ItemKey::ReplayGainTrackGain,
            Self::ReplayGainTrackPeak => ItemKey::ReplayGainTrackPeak,
            Self::ReplayGainAlbumGain => ItemKey::ReplayGainAlbumGain,
            Self::ReplayGainAlbumPeak => ItemKey::ReplayGainAlbumPeak,
            Self::ArtistSort => ItemKey::TrackArtistSortOrder,
            Self::AlbumArtistSort => ItemKey::AlbumArtistSortOrder,
            Self::TitleSort => ItemKey::TrackTitleSortOrder,
            Self::AlbumSort => ItemKey::AlbumTitleSortOrder,
            Self::Lyrics => ItemKey::Lyrics,
        }
    }
}

fn spelled_gain(gain: Decibels) -> String {
    format!("{:+.2} dB", gain.get())
}

fn spelled_peak(peak: f32) -> String {
    format!("{peak:.6}")
}

impl fmt::Display for TagField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagEdit {
    pub field: TagField,
    pub value: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Writing<'a> {
    pub edits: &'a [TagEdit],
    pub taken: &'a [TagField],
    pub picture: Option<&'a CoverArt>,
    pub unpictured: bool,
    pub popularity: Option<Popularity>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Popularity {
    pub favourite: bool,
    pub plays: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rated {
    #[default]
    Unrateable,
    Unrated {
        plays: Option<u64>,
    },
    Favourite {
        plays: Option<u64>,
    },
}

impl Rated {
    pub fn differs_from(self, wanted: Popularity) -> bool {
        let counted_otherwise =
            |plays: Option<u64>| plays.is_some_and(|plays| plays != wanted.plays);
        match self {
            Self::Unrateable => false,
            Self::Unrated { plays } => wanted.favourite || counted_otherwise(plays),
            Self::Favourite { plays } => !wanted.favourite || counted_otherwise(plays),
        }
    }
}

pub const RATED_BY: &str = "resonate";

const FAVOURITE_STARS: u8 = 5;

pub trait TagSink: TagSource {
    fn writes(&self, location: &MediaLocation) -> bool;
    fn write(&self, location: &MediaLocation, writing: Writing<'_>) -> Result<()>;
    fn rated(&self, location: &MediaLocation) -> Result<Rated>;

    fn holds_pictures(&self, _: &MediaLocation) -> bool {
        true
    }

    fn standing(&self, location: &MediaLocation, picturing: Picturing) -> Result<Standing> {
        Ok(Standing {
            tagged: self.read(location, picturing)?,
            rated: self.rated(location),
        })
    }
}

pub struct Standing {
    pub tagged: Tagged,
    pub rated: Result<Rated>,
}

pub struct FileTags {
    sources: Sources,
}

impl FileTags {
    pub const fn over(sources: Sources) -> Self {
        Self { sources }
    }

    fn writable<'a>(&self, location: &'a MediaLocation) -> Result<&'a Path> {
        let path = location.as_path().ok_or_else(|| Error::LocatorNotUsable {
            location: location.clone(),
        })?;

        if !self.writes(location) {
            return Err(Error::Unwritable {
                location: location.clone(),
            });
        }
        Ok(path)
    }
}

impl Default for FileTags {
    fn default() -> Self {
        Self::over(Sources::local())
    }
}

impl TagSource for FileTags {
    fn read(&self, location: &MediaLocation, picturing: Picturing) -> Result<Tagged> {
        let (info, picture) = probe_pictured(&self.sources, location, picturing)?;
        Ok(Tagged {
            tags: info.tags,
            picture,
        })
    }
}

impl TagSink for FileTags {
    fn writes(&self, location: &MediaLocation) -> bool {
        location.as_path().is_some_and(|path| {
            names_a_matroska(path) || FileType::from_path(path).is_some_and(read_back_here)
        })
    }

    fn write(&self, location: &MediaLocation, writing: Writing<'_>) -> Result<()> {
        let named = self.writable(location)?;
        let linked = fs::symlink_metadata(named).is_ok_and(|held| held.is_symlink());

        let resolved = match linked {
            true => fs::canonicalize(named).map_err(|source| Error::Io {
                location: location.clone(),
                source,
            })?,
            false => named.to_path_buf(),
        };
        let path = resolved.as_path();

        mend_what_dead_writers_left(path);

        let taken = Taken::of(path).map_err(|source| Error::Io {
            location: location.clone(),
            source,
        })?;

        if names_a_matroska(named) {
            return written_into_a_matroska(path, location, writing, taken);
        }

        let unstaged = |source| Error::Io {
            location: location.clone(),
            source,
        };
        let rechunked = match tag_in_front_of_a_riff(path).map_err(unstaged)? {
            Some(riff_at) => {
                held_by_an_id3_chunk(riff_at, location)?;
                Some(Rechunked::of(path, riff_at).map_err(unstaged)?)
            }

            None => None,
        };
        let written = self.written(path, rechunked.as_ref(), location, writing, taken);

        if written.is_err()
            && let Some(rechunked) = &rechunked
        {
            let _ = fs::remove_file(&rechunked.staged().path);
        }
        written
    }

    fn rated(&self, location: &MediaLocation) -> Result<Rated> {
        self.rating_of(location)
    }

    fn holds_pictures(&self, location: &MediaLocation) -> bool {
        !location.as_path().is_some_and(names_a_matroska)
    }

    fn standing(&self, location: &MediaLocation, picturing: Picturing) -> Result<Standing> {
        let opened_once = self
            .sources
            .stood_in(location, None)
            .is_none()
            .then(|| self.writable(location).ok())
            .flatten();
        let Some(path) = opened_once else {
            return Ok(Standing {
                tagged: self.read(location, picturing)?,
                rated: self.rating_of(location),
            });
        };

        let io = |source| Error::Io {
            location: location.clone(),
            source,
        };
        let file = File::open(path).map_err(io)?;

        let media = Media {
            stream: Box::new(Reading::new(file.try_clone().map_err(io)?)),
            hint: FormatHint::of(location),
        };
        let (info, picture) = probe_pictured_from(&self.sources, media, location, picturing)?;

        Ok(Standing {
            tagged: Tagged {
                tags: info.tags,
                picture,
            },
            rated: rating_in(file, location),
        })
    }
}

const RIFF: &[u8; 4] = b"RIFF";
const WAVE: &[u8; 4] = b"WAVE";
const ID3_CHUNK: &[u8; 4] = b"id3 ";
const RIFF_HEADER_BYTES: u64 = 12;
const CHUNK_HEADER_BYTES: u32 = 8;
const PAD: [u8; 1] = [0];

fn held_by_an_id3_chunk(bytes: u64, location: &MediaLocation) -> Result<()> {
    match bytes > MAX_ID3_CHUNK_BYTES {
        true => Err(Error::Id3ChunkTooLarge {
            location: location.clone(),
            bytes,
            most: MAX_ID3_CHUNK_BYTES,
        }),
        false => Ok(()),
    }
}

const fn chunks_its_id3(kind: FileType) -> bool {
    matches!(
        kind,
        FileType::Wav | FileType::Aiff | FileType::Dsf | FileType::Dff
    )
}

fn lands_clear_of_the_sound(kind: FileType, file: File, location: &MediaLocation) -> Result<()> {
    let mut stream = Reading::new(file);

    let room = match kind {
        FileType::Dsf => dsd::dsf::tag_room(&mut stream, location)?,
        FileType::Dff => dsd::dff::tag_room(&mut stream, location)?,
        _ => return Ok(()),
    };
    match room.lands_at < room.held_to {
        true => Err(Error::TagWouldLandInside {
            location: location.clone(),
            at: room.lands_at,
            held_to: room.held_to,
        }),
        false => Ok(()),
    }
}

fn tag_in_front_of_a_riff(path: &Path) -> io::Result<Option<u64>> {
    let mut file = File::open(path)?;

    let Some(riff_at) = crate::prescan::past_id3(&mut file).filter(|at| *at > 0) else {
        return Ok(None);
    };

    file.seek(SeekFrom::Start(riff_at))?;

    let mut header = [0_u8; RIFF_HEADER_BYTES as usize];

    if file.read_exact(&mut header).is_err() {
        return Ok(None);
    }
    Ok((header.starts_with(RIFF) && header[8..] == *WAVE).then_some(riff_at))
}

enum Rechunked {
    Beside(Staged),
    Elsewhere(Staged),
}

impl Rechunked {
    fn of(path: &Path, riff_at: u64) -> io::Result<Self> {
        match Staged::beside(path) {
            Ok(staged) => chunked_into(path, staged, riff_at).map(Self::Beside),

            Err(refused) if refused.kind() == io::ErrorKind::PermissionDenied => {
                Self::elsewhere(path, riff_at, refused)
            }

            Err(refused) => Err(refused),
        }
    }

    fn elsewhere(path: &Path, riff_at: u64, mut refused: io::Error) -> io::Result<Self> {
        for folder in crate::spool::kept_under() {
            match Staged::elsewhere(&folder, path) {
                Ok(staged) => return chunked_into(path, staged, riff_at).map(Self::Elsewhere),
                Err(source) => refused = source,
            }
        }
        Err(refused)
    }

    const fn staged(&self) -> &Staged {
        match self {
            Self::Beside(staged) | Self::Elsewhere(staged) => staged,
        }
    }
}

fn chunked_into(path: &Path, staged: Staged, riff_at: u64) -> io::Result<Staged> {
    match chunked(path, staged.held.file(), riff_at) {
        Ok(()) => Ok(staged),

        Err(refused) => {
            let _ = fs::remove_file(&staged.path);
            Err(refused)
        }
    }
}

fn chunked(path: &Path, staged: &File, riff_at: u64) -> io::Result<()> {
    let mut file = File::open(path)?;
    let mut tag = vec![0_u8; usize::try_from(riff_at).unwrap_or(usize::MAX)];

    file.read_exact(&mut tag)?;

    let mut header = [0_u8; RIFF_HEADER_BYTES as usize];

    file.read_exact(&mut header)?;

    let declared = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    let tag_bytes =
        u32::try_from(tag.len()).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    let padded = tag_bytes + tag_bytes % 2;
    let to_a_word = declared % 2;

    let grown = declared
        .checked_add(to_a_word + CHUNK_HEADER_BYTES + padded)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;

    let mut written = io::BufWriter::new(staged);

    written.write_all(RIFF)?;
    written.write_all(&grown.to_le_bytes())?;
    written.write_all(WAVE)?;

    let within = u64::from(declared).saturating_sub(WAVE.len() as u64);
    let standing = file
        .metadata()?
        .len()
        .saturating_sub(riff_at + RIFF_HEADER_BYTES);

    if standing < within {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }

    io::copy(&mut (&mut file).take(within), &mut written)?;

    if to_a_word > 0 {
        written.write_all(&PAD)?;
        passed_over_an_uncounted_pad(&mut file)?;
    }

    written.write_all(ID3_CHUNK)?;
    written.write_all(&tag_bytes.to_le_bytes())?;
    written.write_all(&tag)?;

    if padded > tag_bytes {
        written.write_all(&PAD)?;
    }

    io::copy(&mut file, &mut written)?;
    written
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?
        .sync_all()
}

fn passed_over_an_uncounted_pad(file: &mut File) -> io::Result<()> {
    let at = file.stream_position()?;
    let mut next = [0_u8; PAD.len()];
    match file.read(&mut next)? {
        read if read == next.len() && next == PAD => Ok(()),
        _ => file.seek(SeekFrom::Start(at)).map(drop),
    }
}

fn names_a_matroska(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(MATROSKA_AUDIO_EXTENSION))
}

fn written_into_a_matroska(
    path: &Path,
    location: &MediaLocation,
    writing: Writing<'_>,
    taken: Taken,
) -> Result<()> {
    let unwritable = || Error::Unwritable {
        location: location.clone(),
    };

    if writing.unpictured {
        return Err(unwritable());
    }

    let edits: Vec<(TagField, String)> = writing
        .edits
        .iter()
        .map(|edit| (edit.field, edit.value.clone()))
        .collect();
    let name = writing
        .picture
        .map(|picture| format!("{COVER_FILE_STEM}.{}", picture.format.extension()));
    let attached = writing
        .picture
        .zip(name.as_deref())
        .map(|(picture, name)| Attached {
            name,
            media_type: picture.format.media_type(),
            bytes: &picture.bytes,
        });
    let file = File::open(path).map_err(|source| Error::Io {
        location: location.clone(),
        source,
    })?;

    let rewrite = matroska_tags::tagged_and_pictured(
        &mut BufReader::new(file),
        &edits,
        writing.taken,
        attached.as_ref(),
    )
    .map_err(|refused| {
        tracing::debug!(?refused, path = %path.display(), "a Matroska file its tags or picture could not be placed in is left as it stood");
        unwritable()
    })?;

    if rewrite.is_empty() {
        return Ok(());
    }
    landed(path, location, &Rewriting { rewrite, taken })
}

impl FileTags {
    fn written(
        &self,
        path: &Path,
        rechunked: Option<&Rechunked>,
        location: &MediaLocation,
        writing: Writing<'_>,
        taken: Taken,
    ) -> Result<()> {
        let staged = rechunked.map(Rechunked::staged);
        let mut tagged = opened_in(read_of(staged, path, location)?, location)?;

        let kind = tagged.file_type();

        lands_clear_of_the_sound(kind, read_of(staged, path, location)?, location)?;

        let options = WriteOptions::default().use_id3v23(Counted::holds_id3v2_3(
            &mut read_of(staged, path, location)?,
            kind,
        ));
        let others = cleared_elsewhere(&tagged, writing.taken);

        if tagged.primary_tag().is_none() {
            let kind = tagged.primary_tag_type();

            tagged.insert_tag(Tag::new(kind));
        }

        let tag = tagged
            .primary_tag_mut()
            .expect("a primary tag this call has just put there");

        let mut written: Vec<TagField> = Vec::new();

        for edit in writing.edits {
            let Some(key) = edit.field.key_in(tag.tag_type()) else {
                continue;
            };

            if written.contains(&edit.field) {
                tag.push(TagItem::new(key, ItemValue::Text(edit.value.clone())));
            } else {
                tag.insert_text(key, edit.value.clone());
                written.push(edit.field);
            }
        }

        for field in writing.taken {
            if let Some(key) = field.key_in(tag.tag_type()) {
                tag.remove_key(key);
            }
        }

        if writing.unpictured || writing.picture.is_some() {
            uncovered(tag);
        }

        if let Some(picture) = writing.picture {
            tag.push_picture(front_cover(picture));
        }

        let counting = writing.popularity.filter(|_| counts(tag.tag_type()));

        if let Some(popularity) = writing.popularity
            && keeps_popularimeters(tag.tag_type())
        {
            rate(tag, popularity);
        }

        let unkeyed: Vec<(TagField, Option<&str>)> = writing
            .edits
            .iter()
            .map(|edit| (edit.field, Some(edit.value.as_str())))
            .chain(writing.taken.iter().map(|field| (*field, None)))
            .filter(|(field, _)| field.unkeyed_in(tag.tag_type()))
            .collect();
        let saving = Saving {
            kind,
            tag,
            counting,
            unkeyed: &unkeyed,
            others: &others,
            taken,
            options,
        };

        if chunks_its_id3(kind) && saving.tag.tag_type() == TagType::Id3v2 {
            let bytes = saving.id3_bytes().map_err(|source| Error::TagsUnwritten {
                location: location.clone(),
                source: source.into(),
            })?;

            held_by_an_id3_chunk(bytes, location)?;
        }
        match rechunked {
            Some(Rechunked::Beside(staged)) => landed_through(staged, path, location, &saving),

            Some(Rechunked::Elsewhere(staged)) => {
                landed_by(staged, path, location, &saving, written_back_from_elsewhere)
            }

            None => landed(path, location, &saving),
        }
    }

    fn rating_of(&self, location: &MediaLocation) -> Result<Rated> {
        let path = self.writable(location)?;
        let file = File::open(path).map_err(|source| Error::TagsUnread {
            location: location.clone(),
            source: source.into(),
        })?;
        rating_in(file, location)
    }
}

pub(crate) fn rating_in(mut file: File, location: &MediaLocation) -> Result<Rated> {
    if location.as_path().is_some_and(names_a_matroska) {
        return Ok(Rated::Unrateable);
    }

    let unread = |source| Error::TagsUnread {
        location: location.clone(),
        source,
    };

    file.rewind().map_err(|source| unread(source.into()))?;

    let reading = file.try_clone().map_err(|source| unread(source.into()))?;
    let probed = guessed_for_its_tags(reading, location)?;
    let file_type = probed.file_type().ok_or_else(|| Error::Unwritable {
        location: location.clone(),
    })?;
    let kind = file_type.primary_tag_type();

    if !rates(kind) {
        return Ok(Rated::Unrateable);
    }

    let (counted, primary) = if counts(kind) {
        file.rewind().map_err(|source| unread(source.into()))?;

        let counted = Counted::read_in(&mut file, file_type).map_err(unread)?;
        let primary = counted.as_ref().map(Counted::tag);
        (counted, primary)
    } else {
        let tagged = probed.read().map_err(unread)?;
        (None, tagged.primary_tag().cloned())
    };
    let ours = primary.and_then(|tag| {
        tag.get_strings(ItemKey::Popularimeter)
            .filter_map(Popularimeter::read)
            .find(|popularimeter| popularimeter.is_ours(kind))
            .map(|popularimeter| (popularimeter.stars, popularimeter.plays))
    });

    let favourite = match counted.as_ref().and_then(Counted::favoured_in_ape) {
        Some(favoured) => favoured,
        None => ours.is_some_and(|(stars, _)| stars == FAVOURITE_STARS),
    };
    let popularimeter_plays = ours
        .filter(|_| kind == TagType::Id3v2 && favourite)
        .map(|(_, plays)| plays);
    let plays = counts(kind).then(|| {
        counted
            .as_ref()
            .and_then(Counted::plays)
            .or(popularimeter_plays)
            .unwrap_or(0)
    });
    Ok(if favourite {
        Rated::Favourite { plays }
    } else {
        Rated::Unrated { plays }
    })
}

struct Popularimeter<'a> {
    by: &'a str,
    stars: u8,
    plays: u64,
}

impl<'a> Popularimeter<'a> {
    fn read(text: &'a str) -> Option<Self> {
        let mut parts = text.splitn(3, '|');

        let by = parts.next()?;
        let stars = parts.next()?.parse().ok()?;
        let plays = parts.next()?.parse().ok()?;
        Some(Self { by, stars, plays })
    }

    fn is_ours(&self, kind: TagType) -> bool {
        !names_who_rated(kind) || self.by == RATED_BY
    }
}

fn uncovered(tag: &mut Tag) {
    let mut at = tag.pictures().len();

    while let Some(before) = at.checked_sub(1) {
        at = before;

        let kind = tag.pictures().get(at).map(Picture::pic_type);

        if kind.is_some_and(read_as_the_cover) {
            tag.remove_picture(at);
        }
    }
}

const fn read_as_the_cover(kind: PictureType) -> bool {
    matches!(
        kind,
        PictureType::CoverFront | PictureType::Other | PictureType::Undefined(_)
    )
}

fn cleared_elsewhere(tagged: &lofty::file::TaggedFile, taken: &[TagField]) -> Vec<Tag> {
    let primary = tagged.primary_tag_type();
    tagged
        .tags()
        .iter()
        .filter(|held| held.tag_type() != primary)
        .filter(|held| {
            taken
                .iter()
                .filter_map(|field| field.key_in(held.tag_type()))
                .any(|key| held.get(key).is_some())
        })
        .map(|held| {
            let mut cleared = held.clone();

            for key in taken
                .iter()
                .filter_map(|field| field.key_in(held.tag_type()))
            {
                cleared.remove_key(key);
            }
            cleared
        })
        .collect()
}

const fn rates(kind: TagType) -> bool {
    keeps_popularimeters(kind) || counts(kind)
}

const fn keeps_popularimeters(kind: TagType) -> bool {
    matches!(
        kind,
        TagType::Id3v2 | TagType::VorbisComments | TagType::Mp4Ilst | TagType::RiffInfo
    )
}

#[derive(Default)]
struct Tally(u64);

impl Write for Tally {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len() as u64;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn saved<F: FileLike>(
    tag: &Tag,
    counting: Option<Popularity>,
    unkeyed: &[(TagField, Option<&str>)],
    file: &mut F,
    options: WriteOptions,
) -> std::result::Result<(), FileEncodingError> {
    match concrete(tag, counting, unkeyed) {
        Some(counted) => counted.save(file, options),
        None => tag.save_to(file, options),
    }
}

fn concrete(
    tag: &Tag,
    counting: Option<Popularity>,
    unkeyed: &[(TagField, Option<&str>)],
) -> Option<Counted> {
    let mut counted = (counting.is_some() || !unkeyed.is_empty())
        .then(|| Counted::of(tag.clone()))
        .flatten()?;

    if let Some(popularity) = counting {
        counted.count(popularity.plays);
        counted.favour_in_ape(popularity.favourite);
    }

    for (field, value) in unkeyed {
        match (field, &mut counted) {
            (TagField::Performer, Counted::Framed(frames)) => credit_performers(frames, *value),
            (TagField::Lyrics, Counted::Framed(frames)) => sung_into(frames, *value),
            (TagField::BeatsPerMinute, Counted::Ape(items)) => ape_text(items, APE_BEATS, *value),
            (TagField::InitialKey, Counted::Ape(items)) => ape_text(items, APE_KEY, *value),
            _ => {}
        }
    }
    Some(counted)
}

fn credit_performers(frames: &mut Id3v2Tag, performers: Option<&str>) {
    let id = FrameId::Valid(MUSICIAN_CREDITS.into());
    let named: Vec<&str> = performers
        .into_iter()
        .flat_map(|held| held.split(LISTED_APART))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    let standing: Vec<(String, String)> = frames
        .remove(&id)
        .filter_map(|frame| match frame {
            Frame::KeyValue(credits) => Some(credits.key_value_pairs.into_owned()),
            _ => None,
        })
        .flatten()
        .map(|(role, name)| (role.into_owned(), name.into_owned()))
        .collect();

    let mut credited: Vec<(Cow<'static, str>, Cow<'static, str>)> = Vec::new();

    for name in named {
        if credited.iter().any(|(_, held)| held == name) {
            continue;
        }

        let role = standing
            .iter()
            .find(|(_, held)| held == name)
            .map_or_else(String::new, |(role, _)| role.clone());

        credited.push((role.into(), name.to_owned().into()));
    }

    if credited.is_empty() {
        return;
    }

    frames.insert(Frame::KeyValue(KeyValueFrame::new(
        id,
        TextEncoding::UTF8,
        credited,
    )));
}

fn timed_words<'a>(frame: &'a Frame<'_>) -> Option<&'a [u8]> {
    match frame {
        Frame::Binary(timed)
            if timed.id().as_str() == TIMED_LYRICS && sylt::holds_words(&timed.data) =>
        {
            Some(&timed.data)
        }

        _ => None,
    }
}

fn voiced_by(frames: &Id3v2Tag) -> Option<Voiced> {
    let timed = frames
        .into_iter()
        .filter_map(timed_words)
        .find_map(Voiced::of_a_frame);
    timed.or_else(|| {
        frames
            .unsync_text()
            .find_map(|untimed| Voiced::new(untimed.language, untimed.encoding as u8))
    })
}

fn sung_into(frames: &mut Id3v2Tag, lyrics: Option<&str>) {
    let voiced = voiced_by(frames);

    frames.retain(|frame| {
        timed_words(frame).is_none() && !matches!(frame, Frame::UnsynchronizedText(_))
    });

    let Some(lyrics) = lyrics else {
        return;
    };
    let language = voiced.map_or(sylt::UNKNOWN_LANGUAGE, |voiced| voiced.language);
    let words = match sylt::timed(lyrics, voiced.unwrap_or(Voiced::UNSPOKEN)) {
        Some(timed) => {
            frames.insert(Frame::Binary(BinaryFrame::new(
                FrameId::Valid(TIMED_LYRICS.into()),
                timed.frame,
            )));
            timed.words
        }

        None => lyrics.to_owned(),
    };

    frames.insert(Frame::UnsynchronizedText(UnsynchronizedTextFrame::new(
        TextEncoding::UTF8,
        language,
        String::new(),
        words,
    )));
}

fn ape_text(items: &mut ApeTag, name: &str, value: Option<&str>) {
    items.remove(name);

    let Some(value) = value else {
        return;
    };
    match ApeItem::new(name.to_owned(), ItemValue::Text(value.to_owned())) {
        Ok(item) => items.insert(item),
        Err(error) => tracing::debug!(%error, name, "a value could not be an APE item"),
    }
}

const fn names_who_rated(kind: TagType) -> bool {
    matches!(kind, TagType::Id3v2 | TagType::VorbisComments)
}

fn rate(tag: &mut Tag, popularity: Popularity) {
    let kind = tag.tag_type();

    tag.retain(|item| {
        item.key() != ItemKey::Popularimeter
            || !item
                .value()
                .text()
                .and_then(Popularimeter::read)
                .is_some_and(|popularimeter| popularimeter.is_ours(kind))
    });

    if popularity.favourite {
        tag.push(TagItem::new(
            ItemKey::Popularimeter,
            ItemValue::Text(format!("{RATED_BY}|{FAVOURITE_STARS}|{}", popularity.plays)),
        ));
    }
}

const MOVED_AT_ONCE_BYTES: usize = 1 << 20;

trait Lands {
    fn taken(&self) -> Taken;
    fn staged_into(&self, file: &mut File) -> std::result::Result<(), FileEncodingError>;
    fn outgrown_head(&self, path: &Path) -> Option<(Head, Rebuilt)>;
    fn in_place(&self, path: &Path, location: &MediaLocation) -> Result<bool>;
}

struct Saving<'a> {
    kind: FileType,
    tag: &'a Tag,
    counting: Option<Popularity>,
    unkeyed: &'a [(TagField, Option<&'a str>)],
    others: &'a [Tag],
    taken: Taken,
    options: WriteOptions,
}

impl Lands for Saving<'_> {
    fn taken(&self) -> Taken {
        self.taken
    }

    fn staged_into(&self, file: &mut File) -> std::result::Result<(), FileEncodingError> {
        Saving::staged_into(self, file)
    }

    fn outgrown_head(&self, path: &Path) -> Option<(Head, Rebuilt)> {
        outgrown_head(path, self)
    }

    fn in_place(&self, path: &Path, location: &MediaLocation) -> Result<bool> {
        landed_in_place(path, location, self, &Fallocate)
    }
}

struct Rewriting {
    rewrite: Rewrite,
    taken: Taken,
}

impl Lands for Rewriting {
    fn taken(&self) -> Taken {
        self.taken
    }

    fn staged_into(&self, file: &mut File) -> std::result::Result<(), FileEncodingError> {
        self.rewrite.laid_on(file).map_err(FileEncodingError::from)
    }

    fn outgrown_head(&self, _: &Path) -> Option<(Head, Rebuilt)> {
        None
    }

    fn in_place(&self, path: &Path, location: &MediaLocation) -> Result<bool> {
        let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
            return Ok(false);
        };
        let unread = |source| Error::Io {
            location: location.clone(),
            source,
        };

        let mut overlay = Overlay::over(&file).map_err(unread)?;

        match self.rewrite.laid_on(&mut overlay) {
            Ok(()) => {}
            Err(_) if overlay.outgrown() => return Ok(false),

            Err(source) => {
                return Err(Error::TagsUnwritten {
                    location: location.clone(),
                    source: source.into(),
                });
            }
        }

        if !self.taken.still_stands(path) {
            return Err(Error::ChangedWhileWritten {
                location: location.clone(),
            });
        }
        Ok(match overlay.land(path).map_err(unread)? {
            Landing::InPlace | Landing::Unchanged => true,
            Landing::TooWide => false,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Taken(FileStamp);

impl Taken {
    fn of(path: &Path) -> io::Result<Self> {
        ensure_writable(path)?;
        FileStamp::at(path).map(Self)
    }

    fn still_stands(self, path: &Path) -> bool {
        FileStamp::at(path).is_ok_and(|held| held == self.0)
    }
}

#[cfg(unix)]
fn ensure_writable(path: &Path) -> io::Result<()> {
    rustix::fs::access(path, rustix::fs::Access::WRITE_OK)?;
    Ok(())
}

#[cfg(windows)]
fn ensure_writable(path: &Path) -> io::Result<()> {
    match fs::metadata(path)?.permissions().readonly() {
        true => Err(io::ErrorKind::PermissionDenied.into()),
        false => Ok(()),
    }
}

impl Saving<'_> {
    fn options(&self) -> WriteOptions {
        match self.kind {
            FileType::Opus | FileType::Vorbis | FileType::Speex => {
                self.options.preferred_padding(0)
            }

            _ => self.options,
        }
    }

    fn id3_bytes(&self) -> std::result::Result<u64, TagEncodingError> {
        let mut tally = Tally::default();

        match concrete(self.tag, self.counting, self.unkeyed) {
            Some(Counted::Framed(frames)) => frames.dump_to(&mut tally, self.options())?,
            _ => self.tag.dump_to(&mut tally, self.options())?,
        }
        Ok(tally.0)
    }

    fn written_into<F: FileLike>(
        &self,
        file: &mut F,
    ) -> std::result::Result<(), FileEncodingError> {
        file.rewind()?;
        saved(self.tag, self.counting, self.unkeyed, file, self.options())?;
        self.others_written_into(file)
    }

    fn others_written_into<F: FileLike>(
        &self,
        file: &mut F,
    ) -> std::result::Result<(), FileEncodingError> {
        for other in self.others {
            file.rewind()?;
            other.save_to(file, self.options())?;
        }
        Ok(())
    }

    fn head_written<F: FileLike>(
        &self,
        head: Head,
        file: &mut F,
    ) -> std::result::Result<Option<Vec<u8>>, FileEncodingError> {
        let stood = file.len()?;
        let Some(tail) = head.tail_read(stood) else {
            return Ok(None);
        };

        let length = usize::try_from(head.length + tail)
            .map_err(|_| io::Error::from(io::ErrorKind::FileTooLarge))?;
        let mut held = vec![0_u8; length];

        file.rewind()?;
        file.read_exact(&mut held)?;

        let past = held[usize::try_from(head.length).unwrap_or(length)..].to_vec();

        let mut copy = io::Cursor::new(held);

        saved(
            self.tag,
            self.counting,
            self.unkeyed,
            &mut copy,
            self.options(),
        )?;

        let written = copy.into_inner();
        Ok(written.strip_suffix(past.as_slice()).map(<[u8]>::to_vec))
    }

    fn staged_into(&self, file: &mut File) -> std::result::Result<(), FileEncodingError> {
        let Some(head) = Head::of(self.kind, &mut &*file) else {
            return self.written_into(file);
        };
        let Some(written) = self.head_written(head, file)? else {
            return self.written_into(file);
        };

        let Some(rebuilt) = head
            .rebuilt(&written, Room::Held)
            .or_else(|| head.rebuilt(&written, Room::Generous))
        else {
            return self.written_into(file);
        };

        laid_head(file, head.length, &rebuilt)?;
        self.others_written_into(file)
    }

    fn lengthened_in_place(
        &self,
        path: &Path,
        location: &MediaLocation,
        file: &File,
        head: Head,
        written: &[u8],
        shifting: &dyn Shifting,
    ) -> Result<bool> {
        let Some(block) = self
            .others
            .is_empty()
            .then(|| shifting.block_of(file))
            .flatten()
        else {
            return Ok(false);
        };
        let Some(rebuilt) = head.rebuilt(written, Room::Blocks(block)) else {
            return Ok(false);
        };

        if head.length > MOST_BYTES_WRITTEN_IN_PLACE || rebuilt.renumbered_from.is_some() {
            return Ok(false);
        }

        if !self.taken.still_stands(path) {
            return Err(Error::ChangedWhileWritten {
                location: location.clone(),
            });
        }

        let stood = file.metadata().map_err(|source| Error::Io {
            location: location.clone(),
            source,
        })?;
        let Some(landed) = shifting.while_alone(file, &mut || {
            lengthened(
                shifting,
                file,
                path,
                stood.len(),
                head.length,
                &rebuilt.head,
            )
        }) else {
            tracing::debug!(path = %path.display(), "a track another reader holds open is not lengthened under it, so its tags land on a copy");
            return Ok(false);
        };
        landed.map_err(|source| Error::Io {
            location: location.clone(),
            source,
        })
    }
}

fn laid_head(file: &mut File, standing: u64, rebuilt: &Rebuilt) -> io::Result<()> {
    let lands = rebuilt.head.len() as u64;

    if lands != standing {
        moved(file, standing, lands)?;
    }

    if let Some(first) = rebuilt.renumbered_from {
        renumbered_where_it_stands(file, lands, first)?;
    }
    file.write_all_at(&rebuilt.head, 0)
}

fn renumbered_where_it_stands(
    file: &File,
    at: u64,
    renumbering: ogg::Renumbering,
) -> io::Result<()> {
    let mut reading = ReadAt { file, at };
    let mut writing = at;
    ogg::renumbered(&mut reading, renumbering, |page| {
        file.write_all_at(page, writing)?;
        writing += page.len() as u64;
        Ok(())
    })
}

struct ReadAt<'a> {
    file: &'a File,
    at: u64,
}

impl Read for ReadAt<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.file.read_at(into, self.at)?;

        self.at += read as u64;
        Ok(read)
    }
}

fn moved(file: &File, from: u64, to: u64) -> io::Result<()> {
    let length = file.metadata()?.len();
    let mut chunk = vec![0_u8; MOVED_AT_ONCE_BYTES];

    if to > from {
        let mut end = length;

        while end > from {
            let start = end.saturating_sub(MOVED_AT_ONCE_BYTES as u64).max(from);
            let bytes = usize::try_from(end - start).unwrap_or(MOVED_AT_ONCE_BYTES);

            file.read_exact_at(&mut chunk[..bytes], start)?;
            file.write_all_at(&chunk[..bytes], start + (to - from))?;
            end = start;
        }

        return Ok(());
    }

    let mut at = from;

    while at < length {
        let bytes = usize::try_from(length - at)
            .map_or(MOVED_AT_ONCE_BYTES, |left| left.min(MOVED_AT_ONCE_BYTES));

        file.read_exact_at(&mut chunk[..bytes], at)?;
        file.write_all_at(&chunk[..bytes], at - (from - to))?;
        at += bytes as u64;
    }
    file.set_len(length - (from - to))
}

fn mend_what_dead_writers_left(path: &Path) {
    mend_what_a_dead_writer_left(path);
    mend_what_was_left_in(&crate::spool::mended_under());
    sweep_what_a_dead_writer_staged(path);
}

fn landed<L: Lands>(path: &Path, location: &MediaLocation, saving: &L) -> Result<()> {
    let unread = |source| Error::Io {
        location: location.clone(),
        source,
    };

    match cloned_beside(path) {
        Ok(Some(staged)) => return landed_through(&staged, path, location, saving),
        Ok(None) => {}
        Err(source) if source.kind() == io::ErrorKind::PermissionDenied => {}
        Err(source) => return Err(unread(source)),
    }

    if saving.in_place(path, location)? {
        return Ok(());
    }

    match copied_beside(path, folder_of(path), saving) {
        Ok(staged) => landed_through(&staged, path, location, saving),

        Err(source) if source.kind() == io::ErrorKind::PermissionDenied => {
            landed_from_elsewhere(path, location, saving)
        }

        Err(source) => Err(unread(source)),
    }
}

fn landed_from_elsewhere<L: Lands>(
    path: &Path,
    location: &MediaLocation,
    saving: &L,
) -> Result<()> {
    let mut refused = io::Error::from(io::ErrorKind::PermissionDenied);

    for folder in crate::spool::kept_under() {
        match Staged::elsewhere(&folder, path).and_then(|staged| copied_into(path, staged, saving))
        {
            Ok(staged) => {
                return landed_by(&staged, path, location, saving, written_back_from_elsewhere);
            }

            Err(source) => refused = source,
        }
    }
    Err(Error::Io {
        location: location.clone(),
        source: refused,
    })
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn cloned_beside(path: &Path) -> io::Result<Option<Staged>> {
    let file = File::open(path)?;
    let staged = Staged::beside(path)?;

    if let Err(error) = rustix::fs::ioctl_ficlone(staged.held.file(), &file) {
        tracing::trace!(path = %path.display(), %error, "the file cannot be cloned");
        fs::remove_file(&staged.path)?;
        return Ok(None);
    }
    Ok(Some(staged))
}

#[cfg(target_os = "macos")]
fn cloned_beside(path: &Path) -> io::Result<Option<Staged>> {
    let staged = staged_in(folder_of(path), path);

    if let Err(error) = resonate_apple::clone_file(path, &staged) {
        tracing::trace!(path = %path.display(), %error, "the file cannot be cloned");
        return Ok(None);
    }
    match Held::resumed(&staged) {
        Ok(held) => Ok(Some(Staged { path: staged, held })),

        Err(error) => {
            let _ = fs::remove_file(&staged);
            Err(error)
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn cloned_beside(_: &Path) -> io::Result<Option<Staged>> {
    Ok(None)
}

fn copied_beside<L: Lands>(path: &Path, folder: &Path, saving: &L) -> io::Result<Staged> {
    copied_into(path, Staged::within(folder, path)?, saving)
}

fn outgrown_head(path: &Path, saving: &Saving<'_>) -> Option<(Head, Rebuilt)> {
    let mut file = File::open(path).ok()?;

    let head = Head::of(saving.kind, &mut file)?;
    let written = saving.head_written(head, &mut file).ok()??;

    if head.rebuilt(&written, Room::Held).is_some() {
        return None;
    }

    let rebuilt = head.rebuilt(&written, Room::Generous)?;
    Some((head, rebuilt))
}

fn copied_with_head(
    from: &mut File,
    into: &mut &File,
    head: Head,
    rebuilt: &Rebuilt,
) -> io::Result<()> {
    from.seek(SeekFrom::Start(head.length))?;
    into.write_all(&rebuilt.head)?;

    if let Some(first) = rebuilt.renumbered_from {
        ogg::renumbered(from, first, |page| into.write_all(page))?;
    }
    io::copy(from, into).map(drop)
}

fn copied_into<L: Lands>(path: &Path, staged: Staged, saving: &L) -> io::Result<Staged> {
    let outgrown = saving.outgrown_head(path);
    let copied = File::open(path).and_then(|mut from| {
        let permissions = from.metadata()?.permissions();
        let mut into = staged.held.file();

        match &outgrown {
            Some((head, rebuilt)) => copied_with_head(&mut from, &mut into, *head, rebuilt)?,

            None => {
                io::copy(&mut from, &mut into)?;
            }
        }
        into.set_permissions(permissions)
    });
    match copied {
        Ok(()) => Ok(staged),

        Err(error) => {
            let _ = fs::remove_file(&staged.path);
            Err(error)
        }
    }
}

fn landed_in_place(
    path: &Path,
    location: &MediaLocation,
    saving: &Saving<'_>,
    shifting: &dyn Shifting,
) -> Result<bool> {
    let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
        return Ok(false);
    };
    let unread = |source| Error::Io {
        location: location.clone(),
        source,
    };

    let mut overlay = Overlay::over(&file).map_err(unread)?;
    let head = Head::of(saving.kind, &mut &file);
    let mut outgrown = None;

    let fitted = match head {
        Some(head) => match saving.head_written(head, &mut overlay) {
            Ok(Some(written)) => match head.rebuilt(&written, Room::Held) {
                Some(rebuilt) => overlay
                    .rewind()
                    .and_then(|()| overlay.write_all(&rebuilt.head))
                    .map_err(FileEncodingError::from)
                    .and_then(|()| saving.others_written_into(&mut overlay))
                    .map(|()| true),

                None => {
                    outgrown = Some((head, written));
                    Ok(false)
                }
            },
            Ok(None) => Ok(false),
            Err(error) => Err(error),
        },
        None => saving.written_into(&mut overlay).map(|()| true),
    };

    match fitted {
        Ok(true) => {}

        Ok(false) => {
            return match outgrown {
                Some((head, written)) => {
                    saving.lengthened_in_place(path, location, &file, head, &written, shifting)
                }

                None => Ok(false),
            };
        }

        Err(_) if overlay.outgrown() => return Ok(false),

        Err(source) => {
            return Err(Error::TagsUnwritten {
                location: location.clone(),
                source,
            });
        }
    }

    if !saving.taken.still_stands(path) {
        return Err(Error::ChangedWhileWritten {
            location: location.clone(),
        });
    }

    Ok(match overlay.land(path).map_err(unread)? {
        Landing::InPlace | Landing::Unchanged => true,
        Landing::TooWide => false,
    })
}

fn landed_through<L: Lands>(
    staged: &Staged,
    path: &Path,
    location: &MediaLocation,
    saving: &L,
) -> Result<()> {
    landed_by(staged, path, location, saving, settled_over)
}

fn landed_by<L: Lands>(
    staged: &Staged,
    path: &Path,
    location: &MediaLocation,
    saving: &L,
    settle: fn(&Staged, &Path) -> std::result::Result<(), Unsettled>,
) -> Result<()> {
    let written = staged
        .handle()
        .map_err(|source| Error::Io {
            location: location.clone(),
            source,
        })
        .and_then(|mut file| {
            saving
                .staged_into(&mut file)
                .map_err(|source| Error::TagsUnwritten {
                    location: location.clone(),
                    source,
                })
        })
        .and_then(|()| {
            #[cfg(test)]
            crate::faults::staged();

            if saving.taken().still_stands(path) {
                return Ok(());
            }
            Err(Error::ChangedWhileWritten {
                location: location.clone(),
            })
        })
        .and_then(|()| match settle(staged, path) {
            Ok(()) => Ok(()),
            Err(Unsettled::Untouched(source)) => Err(Error::Io {
                location: location.clone(),
                source,
            }),
            Err(Unsettled::HeldOpen) => Err(Error::HeldOpenElsewhere {
                location: location.clone(),
            }),
            Err(Unsettled::Torn(Torn { whole, source })) => Err(Error::WrittenBackPartway {
                location: location.clone(),
                whole,
                source,
            }),
        });

    if let Err(error) = &written
        && !matches!(error, Error::WrittenBackPartway { .. })
    {
        let _ = fs::remove_file(&staged.path);
    }
    written
}

static STAGED: AtomicU64 = AtomicU64::new(0);
#[cfg(unix)]
const ATTRIBUTE_READS_AT_MOST: usize = 4;
const STAGED_BY_AND_COUNTED: char = '-';
const LONGEST_LETTER_BYTES: usize = 4;

struct Staged {
    path: PathBuf,
    held: Held,
}

impl Staged {
    fn beside(path: &Path) -> io::Result<Self> {
        Self::within(folder_of(path), path)
    }

    fn within(folder: &Path, path: &Path) -> io::Result<Self> {
        Self::named(staged_in(folder, path))
    }

    fn elsewhere(folder: &Path, path: &Path) -> io::Result<Self> {
        Self::named(folder.join(staged_elsewhere_name(path)?))
    }

    fn named(staged: PathBuf) -> io::Result<Self> {
        let held = Held::made_closed(&staged)?;
        Ok(Self { path: staged, held })
    }

    fn handle(&self) -> io::Result<File> {
        let mut file = self.held.file().try_clone()?;

        file.rewind()?;
        Ok(file)
    }
}

fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

fn staged_in(folder: &Path, path: &Path) -> PathBuf {
    let mut stamped = OsString::from(format!(
        ".{}{STAGED_BY_AND_COUNTED}{}.",
        process::id(),
        STAGED.fetch_add(1, Ordering::Relaxed)
    ));

    stamped.push(path.extension().unwrap_or_default());
    folder.join(naming::named_within(
        ".",
        path.file_stem().unwrap_or_default(),
        stamped,
    ))
}

fn staged_by(path: &Path, staged: &OsStr) -> Option<u32> {
    let stem = os_bytes::bytes_of(path.file_stem()?);
    let stem = stem.as_ref();
    let extension = path.extension().map(os_bytes::bytes_of).unwrap_or_default();
    let staged_bytes = os_bytes::bytes_of(staged);

    let unsuffixed = staged_bytes
        .strip_prefix(b".")?
        .strip_suffix(extension.as_ref())?
        .strip_suffix(b".")?;
    let dot = unsuffixed.iter().rposition(|byte| *byte == b'.')?;

    let (kept, stamp) = (&unsuffixed[..dot], &unsuffixed[dot + 1..]);
    let cut = staged.len() + LONGEST_LETTER_BYTES > naming::NAME_BYTES_AT_MOST;

    if kept != stem && !(cut && !kept.is_empty() && stem.starts_with(kept)) {
        return None;
    }

    let (writer, counted) = str::from_utf8(stamp)
        .ok()?
        .split_once(STAGED_BY_AND_COUNTED)?;

    counted.parse::<u64>().ok()?;
    writer.parse().ok()
}

fn sweep_what_a_dead_writer_staged(path: &Path) {
    let Some(folder) = path.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };

    for entry in entries.flatten() {
        let Some(writer) = staged_by(path, &entry.file_name()) else {
            continue;
        };
        let left = entry.path();

        if writer::writer_of(&left, writer) == Writer::Living {
            continue;
        }
        match fs::remove_file(&left) {
            Ok(()) => {
                tracing::info!(path = %left.display(), "swept a copy a tag write cut short left behind")
            }

            Err(error) => {
                tracing::debug!(%error, path = %left.display(), "a copy a tag write cut short left behind could not be swept")
            }
        }
    }
}

fn settled_over(staged: &Staged, path: &Path) -> std::result::Result<(), Unsettled> {
    settled_over_asking(staged, path, &Fallocate)
}

fn settled_over_asking(
    staged: &Staged,
    path: &Path,
    readers: &dyn Shifting,
) -> std::result::Result<(), Unsettled> {
    let standing = fs::metadata(path)?;

    file_facts::sync_file(&staged.path)?;

    if has_other_names(&standing) || !carries_what_the_file_did(&standing, path, &staged.path) {
        return WholeCopy::named_beside(&staged.path, &staged.held, path)?.written_back(readers);
    }

    fs::rename(&staged.path, path)?;

    if let Some(folder) = path.parent() {
        file_facts::sync_directory(folder)?;
    }
    Ok(())
}

#[cfg(unix)]
fn has_other_names(standing: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    standing.nlink() > 1
}

#[cfg(windows)]
fn has_other_names(_: &Metadata) -> bool {
    false
}

#[cfg(windows)]
pub fn carries_what_the_file_did(standing: &Metadata, path: &Path, staged: &Path) -> bool {
    let streamed = resonate_win32::carry_alternate_streams(path, staged);
    let secured = resonate_win32::carry_security(path, staged);
    let moded = fs::set_permissions(staged, standing.permissions());

    match (streamed, secured, moded) {
        (Ok(()), Ok(()), Ok(())) => true,

        (streamed, secured, moded) => {
            tracing::debug!(
                path = %path.display(),
                streamed = ?streamed.err(),
                secured = ?secured.err(),
                moded = ?moded.err(),
                "a copy cannot carry the alternate streams, security and attributes the file held"
            );
            false
        }
    }
}

#[cfg(unix)]
pub fn carries_what_the_file_did(standing: &Metadata, path: &Path, staged: &Path) -> bool {
    use std::os::unix::fs::{self as unix_fs, MetadataExt as _};

    use rustix::fs::XattrFlags;

    let owned = unix_fs::chown(staged, Some(standing.uid()), Some(standing.gid()));
    let moded = fs::set_permissions(staged, standing.permissions());
    let attributed = attributes_of(path).and_then(|attributes| {
        attributes.iter().try_for_each(|(name, value)| {
            rustix::fs::setxattr(staged, name.as_os_str(), value, XattrFlags::empty())
                .map_err(io::Error::from)
        })
    });

    match (owned, moded, attributed) {
        (Ok(()), Ok(()), Ok(())) => true,

        (owned, moded, attributed) => {
            tracing::debug!(
                path = %path.display(),
                owned = ?owned.err(),
                moded = ?moded.err(),
                attributed = ?attributed.err(),
                "a copy cannot carry the owner, mode and extended attributes the file held"
            );
            false
        }
    }
}

#[cfg(unix)]
fn attributes_of(path: &Path) -> io::Result<Vec<(OsString, Vec<u8>)>> {
    use std::os::unix::ffi::OsStrExt as _;

    let listed = match read_sized(
        || rustix::fs::listxattr_query(path),
        |buffer| rustix::fs::listxattr(path, buffer),
    ) {
        Ok(listed) => listed,
        Err(error) if unsupported(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    listed
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| {
            let name = OsStr::from_bytes(name);
            let value = read_sized(
                || rustix::fs::getxattr_query(path, name),
                |buffer| rustix::fs::getxattr(path, name, buffer),
            )?;
            Ok((name.to_os_string(), value))
        })
        .collect()
}

#[cfg(unix)]
fn read_sized(
    sized: impl Fn() -> rustix::io::Result<usize>,
    read: impl Fn(&mut [u8]) -> rustix::io::Result<usize>,
) -> io::Result<Vec<u8>> {
    for _ in 0..ATTRIBUTE_READS_AT_MOST {
        let wanted = sized()?;
        let mut held = vec![0_u8; wanted];
        match read(&mut held) {
            Ok(read) => {
                held.truncate(read);
                return Ok(held);
            }

            Err(rustix::io::Errno::RANGE) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(rustix::io::Errno::RANGE.into())
}

#[cfg(unix)]
fn unsupported(error: &io::Error) -> bool {
    error.raw_os_error() == Some(rustix::io::Errno::NOTSUP.raw_os_error())
}

fn written_back_from_elsewhere(staged: &Staged, path: &Path) -> std::result::Result<(), Unsettled> {
    file_facts::sync_file(&staged.path)?;
    WholeCopy::kept_elsewhere(&staged.path, &staged.held, path)?.written_back(&Fallocate)
}

fn front_cover(picture: &CoverArt) -> Picture {
    Picture::unchecked(picture.bytes.clone())
        .pic_type(PictureType::CoverFront)
        .mime_type(MimeType::from_str(picture.format.media_type()))
        .build()
}

const fn read_back_here(kind: FileType) -> bool {
    matches!(
        kind,
        FileType::Aac
            | FileType::Aiff
            | FileType::Ape
            | FileType::Dff
            | FileType::Dsf
            | FileType::Flac
            | FileType::Mp4
            | FileType::Mpeg
            | FileType::Opus
            | FileType::Vorbis
            | FileType::Wav
            | FileType::WavPack
    )
}

fn opened_in(file: File, location: &MediaLocation) -> Result<lofty::file::TaggedFile> {
    read_tagged(guessed_in(file, location, ParseOptions::new())?, location)
}

fn read_of(staged: Option<&Staged>, path: &Path, location: &MediaLocation) -> Result<File> {
    match staged {
        Some(staged) => staged.handle(),
        None => File::open(path),
    }
    .map_err(|source| Error::TagsUnread {
        location: location.clone(),
        source: source.into(),
    })
}

fn read_tagged(
    probed: Probe<BufReader<File>>,
    location: &MediaLocation,
) -> Result<lofty::file::TaggedFile> {
    probed.read().map_err(|source| Error::TagsUnread {
        location: location.clone(),
        source,
    })
}

fn guessed_for_its_tags(file: File, location: &MediaLocation) -> Result<Probe<BufReader<File>>> {
    guessed_in(
        file,
        location,
        ParseOptions::new()
            .read_properties(false)
            .read_cover_art(false),
    )
}

fn guessed_in(
    file: File,
    location: &MediaLocation,
    options: ParseOptions,
) -> Result<Probe<BufReader<File>>> {
    let opened = Probe::new(BufReader::new(file)).options(options);
    let probed = opened.guess_file_type().map_err(|source| Error::Io {
        location: location.clone(),
        source,
    })?;

    if !probed.file_type().is_some_and(read_back_here) {
        return Err(Error::Unwritable {
            location: location.clone(),
        });
    }

    Ok(probed)
}

#[cfg(test)]
mod tests {
    #[cfg(all(unix, not(target_os = "macos")))]
    use std::os::unix::ffi::OsStrExt as _;
    #[cfg(unix)]
    use std::os::unix::{fs as unix_fs, fs::MetadataExt as _};
    use std::{
        cell::Cell,
        env, fs,
        io::Cursor,
        path::PathBuf,
        process,
        rc::Rc,
        sync::atomic::{AtomicU64, Ordering},
        time::{Duration, SystemTime},
    };

    use lofty::{ogg::tag::VorbisComments, tag::Accessor as _};
    #[cfg(unix)]
    use rustix::fs::XattrFlags;

    use super::*;
    use crate::{
        ImageFormat, Pictured,
        insert::{Copying, Refusing},
        journal::{Change, Undo, WHOLE_SUFFIX, recorded_against},
        left_alone::left_long_ago,
        riff,
    };

    const RATE: u32 = 44_100;
    const CHANNELS: u16 = 2;
    const BITS: u16 = 16;
    const FRAMES: u32 = 4_410;
    const FLAC_BLOCK: u32 = 192;
    const STREAMINFO: u8 = 0x80;
    const CRC8_POLYNOMIAL: u8 = 0x07;
    const CRC16_POLYNOMIAL: u16 = 0x8005;
    const FLAC_44100: u8 = 0b1001;
    const FLAC_192_SAMPLES: u8 = 0b0001;
    const FLAC_16_BIT: u8 = 0b100;
    const FLAC_CONSTANT_SUBFRAME: u8 = 0x00;

    struct Folder {
        root: PathBuf,
    }

    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);

            let root = env::temp_dir().join(format!(
                "resonate-writing-{}-{}",
                process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));

            fs::create_dir_all(&root).expect("a writable temporary directory");
            Self { root }
        }

        fn holding(&self, name: &str, bytes: &[u8]) -> MediaLocation {
            let path = self.root.join(name);

            fs::write(&path, bytes).expect("a writable temporary file");
            MediaLocation::local(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn a_wave_behind_an_id3_tag(truncated_by: usize) -> Vec<u8> {
        let mut tag = b"ID3\x04\x00\x00\x00\x00\x00\x0a".to_vec();

        tag.extend_from_slice(&[0; 10]);

        let mut bytes = tag;

        bytes.extend_from_slice(&wave());
        bytes.truncate(bytes.len() - truncated_by);
        bytes
    }

    #[test]
    fn a_wave_cut_short_behind_an_id3_tag_is_refused_and_never_gets_its_chunk_inside_the_audio() {
        let folder = Folder::new();
        let whole = folder.holding("whole.wav", &a_wave_behind_an_id3_tag(0));
        let cut = folder.holding("cut.wav", &a_wave_behind_an_id3_tag(4));
        let whole_path = whole.as_path().expect("a local file").to_path_buf();
        let cut_path = cut.as_path().expect("a local file").to_path_buf();
        let riff_at = |path: &Path| {
            tag_in_front_of_a_riff(path)
                .expect("a readable file")
                .expect("a tag before the RIFF")
        };

        let rechunked = |path: &Path| {
            let staged = folder.root.join(format!(
                "{}.staged",
                path.file_name().expect("a name").to_string_lossy()
            ));
            let file = File::create(&staged).expect("a staging file");
            chunked(path, &file, riff_at(path))
                .map(|()| fs::read(&staged).expect("what was staged"))
        };

        let chunked_whole = rechunked(&whole_path).expect("a whole file is chunked");
        let refused = rechunked(&cut_path).expect_err("a cut file is refused");

        assert!(chunked_whole.windows(4).any(|window| window == ID3_CHUNK));
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_copy_a_dead_writer_staged_beside_the_track_is_swept_and_no_other() {
        const NEVER_A_PROCESS: u32 = 999_999_999;

        let folder = Folder::new();
        let track = folder.root.join("Slow Water.flac");
        let left = folder
            .root
            .join(format!(".Slow Water.{NEVER_A_PROCESS}-3.flac"));
        let ours = folder
            .root
            .join(format!(".Slow Water.{}-0.flac", process::id()));
        let another = folder.root.join(format!(".Time.{NEVER_A_PROCESS}-0.flac"));
        let hidden = folder.root.join(".Slow Water.live.flac");

        for path in [&track, &left, &ours, &another, &hidden] {
            fs::write(path, b"fLaC").expect("a writable temporary file");
        }

        left_long_ago(&left);

        let sandboxed = folder
            .root
            .join(format!(".Slow Water.{NEVER_A_PROCESS}-4.flac"));
        let held = Held::made(&sandboxed).expect("a copy a writer in another namespace holds");

        sweep_what_a_dead_writer_staged(&track);

        assert!(!left.exists(), "a dead writer's copy was left");
        assert!(sandboxed.exists(), "a held copy was swept");

        drop(held);

        for kept in [&track, &ours, &another, &hidden] {
            assert!(kept.exists(), "{} was swept", kept.display());
        }
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn a_copy_a_dead_writer_staged_beside_a_track_whose_name_is_not_text_is_swept() {
        const NEVER_A_PROCESS: u32 = 999_999_999;

        let folder = Folder::new();
        let track = folder.root.join(OsStr::from_bytes(b"Br\xe9the.flac"));
        let left = folder.root.join(OsStr::from_bytes(
            &[
                b".Br\xe9the.".as_slice(),
                format!("{NEVER_A_PROCESS}-3.flac").as_bytes(),
            ]
            .concat(),
        ));

        for path in [&track, &left] {
            fs::write(path, b"fLaC").expect("a writable temporary file");
        }

        sweep_what_a_dead_writer_staged(&track);

        assert!(!left.exists(), "a dead writer's copy was left");
        assert!(track.exists(), "the track was swept");
    }

    fn left_whole_by_a_dead_writer(track: &Path, whole: &[u8]) -> PathBuf {
        const NEVER_A_PROCESS: u32 = 999_999_999;

        let name = track.file_name().expect("a named track").to_string_lossy();
        let copy = track.with_file_name(format!(".{name}.{NEVER_A_PROCESS}-0{WHOLE_SUFFIX}"));

        fs::write(&copy, recorded_against(track, whole)).expect("a whole copy");
        left_long_ago(&copy);
        copy
    }

    #[test]
    fn the_first_write_after_a_crash_finishes_what_the_dead_writer_left_and_then_lands() {
        let folder = Folder::new();
        let location = folder.holding("slow water.wav", &wave_with(&[(b"INAM", "Ech")]));
        let path = location.as_path().expect("a local file").to_path_buf();
        let copy = left_whole_by_a_dead_writer(&path, &wave());
        let tags = FileTags::default();

        let written = tags.write(&location, just(&[edited(TagField::Artist, "Example Band")]));
        let read = tags
            .read(&location, Picturing::Whether)
            .expect("a readable WAVE")
            .tags;

        written.expect("the track mended and then written");

        assert!(!copy.exists(), "the dead writer's whole copy was left");
        assert_eq!(
            TagField::Artist.read(&read).as_deref(),
            Some("Example Band")
        );
        assert_eq!(TagField::Title.read(&read), None);
    }

    #[test]
    fn the_first_write_after_a_crash_finishes_a_wave_behind_an_id3_tag_before_moving_the_tag_in() {
        const TORN: u8 = 0xa5;
        const TORN_RUN: usize = 64;

        let folder = Folder::new();
        let whole = a_wave_behind_an_id3_tag(0);
        let mut torn = whole.clone();

        torn.extend_from_slice(&[TORN; TORN_RUN]);

        let location = folder.holding("slow water.wav", &torn);
        let path = location.as_path().expect("a local file").to_path_buf();
        let copy = left_whole_by_a_dead_writer(&path, &whole);
        let tags = FileTags::default();

        let written = tags.write(&location, just(&[edited(TagField::Title, "Slow Water")]));
        let rewritten = fs::read(&path).expect("the file");
        let read = tags
            .read(&location, Picturing::Whether)
            .expect("a readable WAVE")
            .tags;

        written.expect("the track mended and then written");

        assert!(!copy.exists(), "the dead writer's whole copy was left");
        assert!(
            !rewritten
                .windows(TORN_RUN)
                .any(|window| window.iter().all(|byte| *byte == TORN)),
            "the bytes the dead writer tore were kept"
        );
        assert_eq!(TagField::Title.read(&read).as_deref(), Some("Slow Water"));
    }

    const ID3_HEADER_BYTES: u64 = 10;

    fn a_padded_id3_tag_of(bytes: u64) -> Vec<u8> {
        let body = u32::try_from(bytes - ID3_HEADER_BYTES).expect("a tag a header can declare");
        let syncsafe =
            [21, 14, 7, 0].map(|shift| u8::try_from((body >> shift) & 0x7f).expect("seven bits"));
        let mut tag = b"ID3\x04\x00\x00".to_vec();

        tag.extend_from_slice(&syncsafe);
        tag.resize(usize::try_from(bytes).expect("a tag held in memory"), 0);
        tag
    }

    fn staged_beside(folder: &Folder) -> Vec<PathBuf> {
        fs::read_dir(&folder.root)
            .expect("the folder")
            .map(|entry| entry.expect("an entry").path())
            .collect()
    }

    #[test]
    fn a_leading_id3_tag_past_what_its_chunk_is_read_at_is_refused_by_its_size_before_anything_is_staged()
     {
        let folder = Folder::new();
        let mut bytes = a_padded_id3_tag_of(MAX_ID3_CHUNK_BYTES + 1);

        bytes.extend_from_slice(&wave());

        let location = folder.holding("slow water.wav", &bytes);
        let path = location.as_path().expect("a local file").to_path_buf();

        let written =
            FileTags::default().write(&location, just(&[edited(TagField::Title, "Slow Water")]));

        let Err(Error::Id3ChunkTooLarge {
            bytes: held, most, ..
        }) = written
        else {
            panic!("a leading tag past the bound was not refused by its size: {written:?}");
        };

        assert_eq!(held, MAX_ID3_CHUNK_BYTES + 1);
        assert_eq!(most, MAX_ID3_CHUNK_BYTES);
        assert_eq!(staged_beside(&folder), std::slice::from_ref(&path));
        assert!(
            fs::read(&path).expect("the file") == bytes,
            "the refused file was changed"
        );
    }

    #[test]
    fn a_picture_that_would_grow_a_waves_id3_chunk_past_what_it_is_read_at_is_refused_before_anything_is_staged()
     {
        let folder = Folder::new();
        let location = folder.holding("slow water.wav", &wave());
        let path = location.as_path().expect("a local file").to_path_buf();
        let picture = CoverArt {
            format: ImageFormat::Png,
            bytes: vec![0; usize::try_from(MAX_ID3_CHUNK_BYTES).expect("a picture held in memory")],
        };

        let written = FileTags::default().write(&location, only(&picture));

        let Err(Error::Id3ChunkTooLarge {
            bytes: held, most, ..
        }) = written
        else {
            panic!("a picture past the bound was not refused by its size: {written:?}");
        };

        assert!(held > MAX_ID3_CHUNK_BYTES);
        assert_eq!(most, MAX_ID3_CHUNK_BYTES);
        assert_eq!(staged_beside(&folder), std::slice::from_ref(&path));
        assert!(
            fs::read(&path).expect("the file") == wave(),
            "the refused file was changed"
        );
    }

    #[test]
    fn a_waves_id3_chunk_is_read_up_to_the_bound_its_writer_keeps_to_and_passed_over_past_it() {
        let wave_holding = |tag: Vec<u8>| {
            let mut body = wave();
            let tag_bytes = u32::try_from(tag.len()).expect("a chunk a RIFF can hold");

            body.extend_from_slice(ID3_CHUNK);
            body.extend_from_slice(&tag_bytes.to_le_bytes());
            body.extend_from_slice(&tag);

            let riff =
                u32::try_from(body.len() - CHUNK_HEADER_BYTES as usize).expect("a RIFF size");

            body[4..8].copy_from_slice(&riff.to_le_bytes());
            body
        };

        let at_the_bound = wave_holding(a_padded_id3_tag_of(MAX_ID3_CHUNK_BYTES));
        let past_it = wave_holding(a_padded_id3_tag_of(MAX_ID3_CHUNK_BYTES + 1));

        assert!(riff::read(&mut Cursor::new(&at_the_bound)).id3.is_some());
        assert!(riff::read(&mut Cursor::new(&past_it)).id3.is_none());
        assert!(
            MAX_ID3_CHUNK_BYTES <= lofty::config::GlobalOptions::DEFAULT_ALLOCATION_LIMIT as u64
        );
    }

    fn an_id3_tag_naming(artist: &str) -> Vec<u8> {
        const UTF8: u8 = 3;

        let syncsafe = |bytes: usize| {
            let bytes = u32::try_from(bytes).expect("a small tag");
            [21, 14, 7, 0].map(|shift| u8::try_from((bytes >> shift) & 0x7f).expect("seven bits"))
        };
        let mut text = vec![UTF8];

        text.extend_from_slice(artist.as_bytes());

        let mut frame = b"TPE1".to_vec();

        frame.extend_from_slice(&syncsafe(text.len()));
        frame.extend_from_slice(&[0, 0]);
        frame.extend_from_slice(&text);

        let mut tag = b"ID3\x04\x00\x00".to_vec();

        tag.extend_from_slice(&syncsafe(frame.len()));
        tag.extend_from_slice(&frame);
        tag
    }

    fn a_wave_of_odd_length(uncounted_pad: bool) -> Vec<u8> {
        const ODD_FRAMES: usize = 4_411;
        const MONO: u16 = 1;
        const EIGHT_BITS: u16 = 8;
        const SILENT: u8 = 0x80;

        let mut format = Vec::new();

        format.extend_from_slice(&1_u16.to_le_bytes());
        format.extend_from_slice(&MONO.to_le_bytes());
        format.extend_from_slice(&RATE.to_le_bytes());
        format.extend_from_slice(&RATE.to_le_bytes());
        format.extend_from_slice(&MONO.to_le_bytes());
        format.extend_from_slice(&EIGHT_BITS.to_le_bytes());

        let mut body = b"WAVE".to_vec();

        riff_chunk(&mut body, b"fmt ", &format);
        body.extend_from_slice(b"data");
        body.extend_from_slice(
            &u32::try_from(ODD_FRAMES)
                .expect("a small chunk")
                .to_le_bytes(),
        );
        body.extend_from_slice(&[SILENT; ODD_FRAMES]);

        let mut file = b"RIFF".to_vec();

        file.extend_from_slice(
            &u32::try_from(body.len())
                .expect("a small file")
                .to_le_bytes(),
        );
        file.extend_from_slice(&body);

        if uncounted_pad {
            file.push(0);
        }
        file
    }

    fn riff_size(bytes: &[u8]) -> u64 {
        u64::from(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]))
    }

    #[test]
    fn a_tag_moved_in_from_before_a_riff_of_odd_size_lands_on_a_word_the_riff_counts() {
        let folder = Folder::new();

        for uncounted_pad in [false, true] {
            let mut bytes = an_id3_tag_naming("Example Band");

            bytes.extend_from_slice(&a_wave_of_odd_length(uncounted_pad));

            let location = folder.holding("slow water.wav", &bytes);
            let path = location.as_path().expect("a local file");
            let riff_at = tag_in_front_of_a_riff(path)
                .expect("a readable file")
                .expect("a tag before the RIFF");
            let staged = folder.root.join("slow water.staged");
            let file = File::create(&staged).expect("a staging file");

            chunked(path, &file, riff_at).expect("a wave of odd length is chunked");

            let chunked = fs::read(&staged).expect("what was staged");
            let id3_at = chunked
                .windows(ID3_CHUNK.len())
                .position(|window| window == ID3_CHUNK)
                .expect("an id3 chunk");

            assert_eq!(id3_at % 2, 0, "the id3 chunk stands at an odd offset");
            assert_eq!(
                riff_size(&chunked) + RIFF_HEADER_BYTES - WAVE.len() as u64,
                chunked.len() as u64,
                "the RIFF does not count exactly what the copy holds"
            );
            assert_eq!(
                riff::read(&mut Cursor::new(&chunked)).id3.as_deref(),
                Some(&bytes[..usize::try_from(riff_at).expect("a small tag")])
            );
        }
    }

    #[test]
    fn a_wave_of_odd_size_behind_an_id3_tag_keeps_its_tags_when_one_is_written() {
        let folder = Folder::new();
        let mut bytes = an_id3_tag_naming("Example Band");

        bytes.extend_from_slice(&a_wave_of_odd_length(false));

        let location = folder.holding("slow water.wav", &bytes);
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();

        tags.write(&location, just(&[edited(TagField::Title, "Slow Water")]))
            .expect("a written WAVE");

        let rewritten = fs::read(&path).expect("the file");
        let found = riff::read(&mut Cursor::new(&rewritten));
        let tagged = opened(&path, &location).expect("a WAVE lofty reads");
        let id3 = tagged
            .tag(TagType::Id3v2)
            .expect("an ID3v2 tag lofty finds");
        let read = tags
            .read(&location, Picturing::Whether)
            .expect("a readable WAVE")
            .tags;

        assert!(
            rewritten.starts_with(RIFF),
            "the tag still stands before the RIFF"
        );
        assert!(found.id3.is_some(), "riff.rs finds no id3 chunk");
        assert_eq!(id3.artist().as_deref(), Some("Example Band"));
        assert_eq!(id3.title().as_deref(), Some("Slow Water"));
        assert_eq!(
            TagField::Artist.read(&read).as_deref(),
            Some("Example Band")
        );
        assert_eq!(TagField::Title.read(&read).as_deref(), Some("Slow Water"));
    }

    fn aiff() -> Vec<u8> {
        let mut common = Vec::new();

        common.extend_from_slice(&CHANNELS.to_be_bytes());
        common.extend_from_slice(&FRAMES.to_be_bytes());
        common.extend_from_slice(&BITS.to_be_bytes());

        let leading = RATE.leading_zeros();
        let exponent = u16::try_from(16_383 + 31 - leading).expect("a rate inside the exponent");

        common.extend_from_slice(&exponent.to_be_bytes());
        common.extend_from_slice(&(u64::from(RATE) << (leading + 32)).to_be_bytes());

        let stride = usize::from(CHANNELS) * usize::from(BITS / 8);
        let mut sound = vec![0_u8; 8];

        sound.resize(sound.len() + FRAMES as usize * stride, 0);

        let mut body = b"AIFF".to_vec();

        chunk(&mut body, b"COMM", &common);
        chunk(&mut body, b"SSND", &sound);

        let mut file = b"FORM".to_vec();

        file.extend_from_slice(
            &u32::try_from(body.len())
                .expect("a small file")
                .to_be_bytes(),
        );
        file.extend_from_slice(&body);
        file
    }

    fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
        into.extend_from_slice(id);
        into.extend_from_slice(
            &u32::try_from(payload.len())
                .expect("a small chunk")
                .to_be_bytes(),
        );
        into.extend_from_slice(payload);

        if payload.len() % 2 == 1 {
            into.push(0);
        }
    }

    fn flac() -> Vec<u8> {
        let mut info = Vec::new();

        info.extend_from_slice(
            &u16::try_from(FLAC_BLOCK)
                .expect("a small block")
                .to_be_bytes(),
        );
        info.extend_from_slice(
            &u16::try_from(FLAC_BLOCK)
                .expect("a small block")
                .to_be_bytes(),
        );
        info.extend_from_slice(&[0; 6]);

        let packed = (u64::from(RATE) << 44)
            | (u64::from(CHANNELS - 1) << 41)
            | (u64::from(BITS - 1) << 36)
            | u64::from(FLAC_BLOCK);

        info.extend_from_slice(&packed.to_be_bytes());
        info.extend_from_slice(&[0; 16]);

        let mut file = b"fLaC".to_vec();

        file.push(STREAMINFO);
        file.extend_from_slice(
            &u32::try_from(info.len())
                .expect("a small block")
                .to_be_bytes()[1..],
        );
        file.extend_from_slice(&info);
        file.extend_from_slice(&flac_frame());
        file
    }

    fn flac_frame() -> Vec<u8> {
        let channels = u8::try_from(CHANNELS).expect("a small channel count");
        let mut frame = vec![
            0xFF,
            0xF8,
            FLAC_192_SAMPLES << 4 | FLAC_44100,
            (channels - 1) << 4 | FLAC_16_BIT << 1,
            0x00,
        ];

        frame.push(crc8(&frame));

        for _ in 0..channels {
            frame.push(FLAC_CONSTANT_SUBFRAME);
            frame.extend_from_slice(&[0; 2]);
        }

        frame.extend_from_slice(&crc16(&frame).to_be_bytes());
        frame
    }

    fn crc8(bytes: &[u8]) -> u8 {
        bytes.iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ byte, |crc, _| {
                (crc << 1) ^ (if crc & 0x80 == 0 { 0 } else { CRC8_POLYNOMIAL })
            })
        })
    }

    fn crc16(bytes: &[u8]) -> u16 {
        bytes.iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ (u16::from(*byte) << 8), |crc, _| {
                (crc << 1)
                    ^ (if crc & 0x8000 == 0 {
                        0
                    } else {
                        CRC16_POLYNOMIAL
                    })
            })
        })
    }

    fn riff_chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
        into.extend_from_slice(id);
        into.extend_from_slice(
            &u32::try_from(payload.len())
                .expect("a small chunk")
                .to_le_bytes(),
        );
        into.extend_from_slice(payload);

        if payload.len() % 2 == 1 {
            into.push(0);
        }
    }

    fn wave() -> Vec<u8> {
        wave_with(&[])
    }

    fn wave_with(info: &[(&[u8; 4], &str)]) -> Vec<u8> {
        let mut format = Vec::new();

        format.extend_from_slice(&1_u16.to_le_bytes());
        format.extend_from_slice(&CHANNELS.to_le_bytes());
        format.extend_from_slice(&RATE.to_le_bytes());

        let align = CHANNELS * BITS / 8;

        format.extend_from_slice(&(RATE * u32::from(align)).to_le_bytes());
        format.extend_from_slice(&align.to_le_bytes());
        format.extend_from_slice(&BITS.to_le_bytes());

        let mut body = b"WAVE".to_vec();

        riff_chunk(&mut body, b"fmt ", &format);

        if !info.is_empty() {
            let mut list = b"INFO".to_vec();

            for (id, value) in info {
                let mut terminated = value.as_bytes().to_vec();

                terminated.push(0);
                riff_chunk(&mut list, id, &terminated);
            }

            riff_chunk(&mut body, b"LIST", &list);
        }

        riff_chunk(
            &mut body,
            b"data",
            &vec![0; FRAMES as usize * usize::from(align)],
        );

        let mut file = b"RIFF".to_vec();

        file.extend_from_slice(
            &u32::try_from(body.len())
                .expect("a small file")
                .to_le_bytes(),
        );
        file.extend_from_slice(&body);
        file
    }

    fn edited(field: TagField, value: &str) -> TagEdit {
        TagEdit {
            field,
            value: value.to_owned(),
        }
    }

    fn named_and_identified() -> Vec<TagEdit> {
        vec![
            edited(TagField::Title, "Slow Water"),
            edited(TagField::Artist, "Example Band"),
            edited(TagField::Album, "Low Tide"),
            edited(TagField::AlbumArtist, "Example Band"),
            edited(TagField::TrackNumber, "6"),
            edited(TagField::TrackTotal, "6"),
            edited(TagField::DiscNumber, "1"),
            edited(TagField::DiscTotal, "2"),
            edited(TagField::Date, "1971-10-30"),
            edited(TagField::Label, "Harvest"),
            edited(TagField::CatalogNumber, "SHVL 795"),
            edited(TagField::Barcode, "5099902893525"),
            edited(TagField::Isrc, "GBAYE7100195"),
            edited(
                TagField::MusicBrainzTrackId,
                "b1a9c0de-1111-4222-8333-444455556666",
            ),
            edited(
                TagField::MusicBrainzReleaseTrackId,
                "3e7f0f5c-4d8a-4a7e-9b2a-0d3f6b6f9c11",
            ),
            edited(
                TagField::MusicBrainzAlbumId,
                "1c2d3e4f-5a6b-7c8d-9e0f-1a2b3c4d5e6f",
            ),
            edited(
                TagField::MusicBrainzArtistId,
                "83d91898-7763-47d7-b03b-b92132375c47",
            ),
            edited(
                TagField::MusicBrainzAlbumArtistId,
                "83d91898-7763-47d7-b03b-b92132375c47",
            ),
            edited(
                TagField::MusicBrainzReleaseGroupId,
                "f5093c06-23e3-404f-aeaa-40f72885ee3a",
            ),
            edited(TagField::Genre, "Progressive Rock"),
            edited(TagField::Composer, "Another Band"),
            edited(TagField::Conductor, "Ron Geesin"),
            edited(TagField::Lyricist, "Another Band"),
            edited(TagField::Performer, "Third Band"),
            edited(TagField::Remixer, "James Guthrie"),
            edited(TagField::Engineer, "John Leckie"),
            edited(TagField::Producer, "Example Band"),
            edited(TagField::Comment, "Side two, whole"),
            edited(TagField::BeatsPerMinute, "68"),
            edited(TagField::InitialKey, "F#m"),
            edited(TagField::Compilation, "1"),
            edited(TagField::Grouping, "Low Tide sessions"),
            edited(TagField::Copyright, "1971 Example Band Music Ltd"),
            edited(TagField::ReplayGainTrackGain, "-6.50 dB"),
            edited(TagField::ReplayGainTrackPeak, "0.988547"),
            edited(TagField::ReplayGainAlbumGain, "-7.25 dB"),
            edited(TagField::ReplayGainAlbumPeak, "0.999969"),
            edited(TagField::ArtistSort, "Band, Example"),
            edited(TagField::AlbumArtistSort, "Example Band"),
            edited(TagField::TitleSort, "Slow Water"),
            edited(TagField::AlbumSort, "Low Tide"),
            edited(
                TagField::Lyrics,
                "[00:01.00]Sunlight the fireflies\n[00:05.00]Sways in silence over the bay",
            ),
        ]
    }

    fn assert_read_back(tags: &TagSet, edits: &[TagEdit], unheld: &[TagField]) {
        assert_eq!(
            edits.len(),
            TagField::ALL.len(),
            "a field was added to the vocabulary without a round trip to hold it"
        );

        for edit in edits {
            let wanted = match unheld.contains(&edit.field) {
                true => None,
                false => Some(edit.value.as_str()),
            };

            assert_eq!(
                edit.field.read(tags).as_deref(),
                wanted,
                "{} did not read back as it was written",
                edit.field
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_write_lands_through_a_staged_copy_and_a_failed_one_leaves_the_file_as_it_was() {
        use std::os::unix::fs::MetadataExt as _;

        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let before = fs::metadata(&path).expect("a file").ino();
        let lengthens_in_place = Fallocate
            .block_of(&File::open(&path).expect("a file"))
            .is_some();
        let tags = FileTags::default();

        tags.write(&location, just(&named_and_identified()))
            .expect("a written FLAC");

        assert_eq!(
            fs::metadata(&path).expect("a file").ino() == before,
            lengthens_in_place,
            "the tags were not landed the way this filesystem lands a head that outgrew its room"
        );

        let broken = folder.holding("broken.flac", b"fLaC but nothing after it");

        assert!(tags.write(&broken, just(&named_and_identified())).is_err());
        assert_eq!(
            fs::read(broken.as_path().expect("a local file")).expect("the file"),
            b"fLaC but nothing after it"
        );

        let left: Vec<_> = fs::read_dir(&folder.root)
            .expect("the folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name())
            .filter(|name| name.to_string_lossy().starts_with('.'))
            .collect();

        assert!(left.is_empty(), "a staged copy was left behind: {left:?}");
    }

    #[test]
    fn every_field_set_into_a_tag_set_reads_back_as_it_was_spelled() {
        let edits = named_and_identified();
        let mut tags = TagSet::default();

        for edit in &edits {
            edit.field.set(&mut tags, &edit.value);
        }

        assert_read_back(&tags, &edits, &[]);
    }

    #[test]
    fn every_field_written_into_a_vorbis_comment_reads_back() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let tags = FileTags::default();
        let edits = named_and_identified();

        tags.write(&location, just(&edits)).expect("a written FLAC");
        assert_read_back(
            &tags
                .read(&location, Picturing::Whether)
                .expect("a readable FLAC")
                .tags,
            &edits,
            &[],
        );
    }

    fn retitled(path: &Path, location: &MediaLocation, title: &str) -> Result<bool> {
        retitled_through(path, location, title, &Refusing)
    }

    fn retitled_through(
        path: &Path,
        location: &MediaLocation,
        title: &str,
        shifting: &dyn Shifting,
    ) -> Result<bool> {
        retitled_after(
            path,
            location,
            title,
            Taken::of(path).expect("a writable file"),
            shifting,
        )
    }

    fn retitled_after(
        path: &Path,
        location: &MediaLocation,
        title: &str,
        taken: Taken,
        shifting: &dyn Shifting,
    ) -> Result<bool> {
        let mut tagged = opened(path, location)?;

        let kind = tagged.file_type();

        if tagged.primary_tag().is_none() {
            tagged.insert_tag(Tag::new(tagged.primary_tag_type()));
        }

        let tag = tagged.primary_tag_mut().expect("a primary tag");

        tag.insert_text(ItemKey::TrackTitle, title.to_owned());
        landed_in_place(
            path,
            location,
            &Saving {
                kind,
                tag,
                counting: None,
                unkeyed: &[],
                others: &[],
                taken,
                options: WriteOptions::default(),
            },
            shifting,
        )
    }

    #[test]
    fn a_file_nobody_may_write_is_refused_rather_than_replaced() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let mut permissions = fs::metadata(&path).expect("a file").permissions();

        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).expect("a file made read-only");

        if OpenOptions::new().write(true).open(&path).is_ok() {
            eprintln!("skipped: this user writes a read-only file regardless");
            return;
        }

        let before = fs::read(&path).expect("the file");

        let written = FileTags::default().write(&location, just(&named_and_identified()));

        assert!(
            matches!(&written, Err(Error::Io { source, .. }) if source.kind() == io::ErrorKind::PermissionDenied),
            "a read-only file was written: {written:?}"
        );
        assert_eq!(fs::read(&path).expect("the file"), before);
    }

    #[test]
    #[cfg(unix)]
    fn a_file_in_a_folder_nothing_may_be_created_in_is_written_all_the_same() {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let before = fs::metadata(&path).expect("a file").ino();

        fs::set_permissions(&folder.root, fs::Permissions::from_mode(0o555))
            .expect("a folder made unwritable");

        let probe = folder.root.join("probe");

        if File::create_new(&probe).is_ok() {
            let _ = fs::remove_file(&probe);
            let _ = fs::set_permissions(&folder.root, fs::Permissions::from_mode(0o755));

            eprintln!("skipped: this user creates files in an unwritable folder regardless");
            return;
        }

        let tags = FileTags::default();
        let edits = named_and_identified();

        let written = tags.write(&location, just(&edits));
        let _ = fs::set_permissions(&folder.root, fs::Permissions::from_mode(0o755));

        let ours = format!(".slow water.flac.{}-", process::id());
        let left: Vec<PathBuf> = crate::spool::mended_under()
            .iter()
            .filter_map(|spool| fs::read_dir(spool).ok())
            .flat_map(|entries| entries.flatten())
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&ours))
            .map(|entry| entry.path())
            .collect();

        written.expect("a file in an unwritable folder written");

        assert_eq!(fs::metadata(&path).expect("a file").ino(), before);
        assert!(left.is_empty(), "copies left in the spool: {left:?}");

        assert_read_back(
            &tags
                .read(&location, Picturing::Whether)
                .expect("a readable FLAC")
                .tags,
            &edits,
            &[],
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_wave_behind_an_id3_tag_in_a_folder_nothing_may_be_created_in_is_written_all_the_same() {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

        let folder = Folder::new();
        let location = folder.holding("slow water.wav", &a_wave_behind_an_id3_tag(0));
        let path = location.as_path().expect("a local file").to_path_buf();
        let before = fs::metadata(&path).expect("a file").ino();

        fs::set_permissions(&folder.root, fs::Permissions::from_mode(0o555))
            .expect("a folder made unwritable");

        let probe = folder.root.join("probe");

        if File::create_new(&probe).is_ok() {
            let _ = fs::remove_file(&probe);
            let _ = fs::set_permissions(&folder.root, fs::Permissions::from_mode(0o755));

            eprintln!("skipped: this user creates files in an unwritable folder regardless");
            return;
        }

        let tags = FileTags::default();
        let edits = [edited(TagField::Title, "Slow Water")];

        let written = tags.write(&location, just(&edits));
        let _ = fs::set_permissions(&folder.root, fs::Permissions::from_mode(0o755));

        let ours = format!(".slow water.wav.{}-", process::id());
        let left: Vec<PathBuf> = crate::spool::mended_under()
            .iter()
            .filter_map(|spool| fs::read_dir(spool).ok())
            .flat_map(|entries| entries.flatten())
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&ours))
            .map(|entry| entry.path())
            .collect();
        let rewritten = fs::read(&path).expect("the file");

        written.expect("a wave in an unwritable folder written");

        assert_eq!(fs::metadata(&path).expect("a file").ino(), before);
        assert!(left.is_empty(), "copies left in the spool: {left:?}");
        assert!(
            rewritten.starts_with(RIFF),
            "the tag still stands before the RIFF"
        );
        assert_eq!(
            TagField::Title
                .read(
                    &tags
                        .read(&location, Picturing::Whether)
                        .expect("a readable WAVE")
                        .tags
                )
                .as_deref(),
            Some("Slow Water")
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_staged_copy_is_open_to_nobody_else_until_it_carries_the_files_own_mode() {
        use std::os::unix::fs::PermissionsExt as _;

        const OURS_ALONE: u32 = 0o600;
        const SHARED_WITH_THE_GROUP: u32 = 0o640;

        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();

        fs::set_permissions(&path, fs::Permissions::from_mode(SHARED_WITH_THE_GROUP))
            .expect("a file shared with the group");

        let mode_of =
            |path: &Path| fs::metadata(path).expect("a file").permissions().mode() & 0o777;
        let tags = FileTags::default();
        let edits = [edited(TagField::Title, &"Slow Water ".repeat(2606))];

        let staged = Staged::beside(&path).expect("a staged copy");
        let staged_mode = mode_of(&staged.path);

        fs::remove_file(&staged.path).expect("the stage taken away");
        drop(staged);

        let written = tags.write(&location, just(&edits));

        written.expect("a file written");

        assert_eq!(staged_mode, OURS_ALONE);
        assert_eq!(mode_of(&path), SHARED_WITH_THE_GROUP);
    }

    #[test]
    fn a_file_another_program_changed_meanwhile_no_longer_stands_as_taken() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let taken = Taken::of(&path).expect("a writable file");

        assert!(taken.still_stands(&path));

        let mut grown = fs::read(&path).expect("the file");

        grown.push(0);
        fs::write(&path, &grown).expect("a writable file");

        assert!(
            !taken.still_stands(&path),
            "an edit made meanwhile went unseen"
        );
    }

    #[test]
    fn an_edit_in_place_is_refused_where_another_program_changed_the_file_meanwhile() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();

        FileTags::default()
            .write(&location, just(&named_and_identified()))
            .expect("a written FLAC");

        let taken = Taken::of(&path).expect("a writable file");

        let later = SystemTime::now() + Duration::from_secs(3_600);

        File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(later))
            .expect("a file touched by another program");

        let before = fs::read(&path).expect("the file");

        let landed = retitled_after(&path, &location, "Slow Water (Live)", taken, &Refusing);

        assert!(
            matches!(landed, Err(Error::ChangedWhileWritten { .. })),
            "an edit landed over a file changed meanwhile: {landed:?}"
        );
        assert_eq!(fs::read(&path).expect("the file"), before);
    }

    #[test]
    #[cfg(unix)]
    fn an_edit_the_padding_holds_lands_in_the_file_itself_rather_than_a_copy() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();

        tags.write(&location, just(&named_and_identified()))
            .expect("a written FLAC");

        let standing = fs::metadata(&path).expect("the file");

        assert!(
            retitled(&path, &location, "Slow Water (Live)").expect("an edit in place"),
            "an edit the padding holds was not landed in place"
        );

        let landed = fs::metadata(&path).expect("the file");

        assert_eq!(landed.ino(), standing.ino());
        assert_eq!(landed.len(), standing.len());
        assert_eq!(
            tags.read(&location, Picturing::Whether)
                .expect("a readable FLAC")
                .tags
                .title
                .as_deref(),
            Some("Slow Water (Live)")
        );
        assert_eq!(
            fs::read_dir(&folder.root).expect("the folder").count(),
            1,
            "an edit in place left a copy beside the file"
        );
    }

    #[cfg(unix)]
    fn wave_long_with_a_title_after_the_audio(title: &str) -> Vec<u8> {
        const AUDIO_BYTES: usize = 40 << 20;

        let mut format = Vec::new();

        format.extend_from_slice(&1_u16.to_le_bytes());
        format.extend_from_slice(&CHANNELS.to_le_bytes());
        format.extend_from_slice(&RATE.to_le_bytes());

        let align = CHANNELS * BITS / 8;

        format.extend_from_slice(&(RATE * u32::from(align)).to_le_bytes());
        format.extend_from_slice(&align.to_le_bytes());
        format.extend_from_slice(&BITS.to_le_bytes());

        let mut list = b"INFO".to_vec();
        let mut terminated = title.as_bytes().to_vec();

        terminated.push(0);
        riff_chunk(&mut list, b"INAM", &terminated);

        let mut body = b"WAVE".to_vec();

        riff_chunk(&mut body, b"fmt ", &format);
        riff_chunk(&mut body, b"data", &vec![0; AUDIO_BYTES]);
        riff_chunk(&mut body, b"LIST", &list);

        let mut file = b"RIFF".to_vec();

        file.extend_from_slice(
            &u32::try_from(body.len())
                .expect("a file under four gigabytes")
                .to_le_bytes(),
        );
        file.extend_from_slice(&body);
        file
    }

    #[test]
    #[cfg(unix)]
    fn a_tag_after_the_audio_of_a_wave_file_is_rewritten_in_place_whatever_the_size_of_the_file() {
        let folder = Folder::new();
        let location = folder.holding(
            "slow water.wav",
            &wave_long_with_a_title_after_the_audio("Slow Water"),
        );
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();
        let standing = fs::metadata(&path).expect("the file");

        let longer = "Slow Water (Live at the Quarry, the director's cut)";

        assert!(
            retitled(&path, &location, longer).expect("an edit in place"),
            "a tag after the audio grew the file and was not landed in place"
        );

        let grown = fs::metadata(&path).expect("the file");

        assert_eq!(grown.ino(), standing.ino());
        assert!(grown.len() > standing.len());
        assert_eq!(titled(&tags, &location).as_deref(), Some(longer));

        assert!(
            retitled(&path, &location, "Echo").expect("an edit in place"),
            "a tag after the audio shrank the file and was not landed in place"
        );

        let shrunk = fs::metadata(&path).expect("the file");

        assert_eq!(shrunk.ino(), standing.ino());
        assert!(shrunk.len() < grown.len());
        assert_eq!(titled(&tags, &location).as_deref(), Some("Echo"));

        assert_eq!(
            fs::read_dir(&folder.root).expect("the folder").count(),
            1,
            "an edit in place left a copy or a journal beside the file"
        );
    }

    fn mp3() -> Vec<u8> {
        const FRAME_BYTES: usize = 417;
        const FRAMES_HELD: usize = 8;

        let mut file = Vec::with_capacity(FRAME_BYTES * FRAMES_HELD);

        for _ in 0..FRAMES_HELD {
            let mut frame = vec![0xFF, 0xFB, 0x90, 0x64];

            frame.resize(FRAME_BYTES, 0);
            file.extend_from_slice(&frame);
        }
        file
    }

    #[test]
    #[cfg(unix)]
    fn an_edit_a_leading_id3_tag_has_room_for_lands_in_the_file_itself() {
        let folder = Folder::new();
        let location = folder.holding("slow water.mp3", &mp3());
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();

        tags.write(&location, just(&named_and_identified()))
            .expect("a written MP3");

        let standing = fs::metadata(&path).expect("the file");

        assert!(
            retitled(&path, &location, "Slow Water (Live)").expect("an edit in place"),
            "an edit the tag's padding holds was not landed in place"
        );

        let landed = fs::metadata(&path).expect("the file");

        assert_eq!(landed.ino(), standing.ino());
        assert_eq!(landed.len(), standing.len());

        let read = tags
            .read(&location, Picturing::Whether)
            .expect("a readable MP3")
            .tags;

        assert_eq!(read.title.as_deref(), Some("Slow Water (Live)"));
        assert_eq!(read.album.as_deref(), Some("Low Tide"));
    }

    #[test]
    fn an_edit_that_moves_the_audio_is_left_to_a_whole_copy() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let before = fs::read(&path).expect("the file");

        assert!(
            !retitled(&path, &location, &"Slow Water ".repeat(2606)).expect("a refusal"),
            "an edit that moved the audio was landed in place"
        );
        assert_eq!(fs::read(&path).expect("the file"), before);
    }

    const BLOCK: u64 = 4096;

    fn opened(path: &Path, location: &MediaLocation) -> Result<lofty::file::TaggedFile> {
        opened_in(File::open(path).expect("a file"), location)
    }

    fn read_through(staged: &Staged) -> Vec<u8> {
        let mut bytes = Vec::new();

        staged
            .handle()
            .expect("a handle on the copy")
            .read_to_end(&mut bytes)
            .expect("the copy");
        bytes
    }

    #[test]
    fn a_staged_copy_is_read_and_written_through_its_held_handle_whatever_its_name_now_names() {
        let folder = Folder::new();
        let staged = Staged::beside(&folder.root.join("slow water.flac")).expect("a staged copy");

        staged
            .held
            .file()
            .write_all(b"the staged bytes")
            .expect("a copy");

        fs::remove_file(&staged.path).expect("the name taken away");
        fs::write(&staged.path, b"a decoy").expect("a decoy under the name");

        let mut handle = staged.handle().expect("a handle");

        handle
            .write_all(b"THE")
            .expect("a write through the handle");

        assert_eq!(read_through(&staged), b"THE staged bytes");
        assert_eq!(fs::read(&staged.path).expect("the decoy"), b"a decoy");
    }

    #[test]
    fn a_handle_on_a_staged_copy_starts_at_its_head_wherever_the_copy_was_left() {
        let folder = Folder::new();
        let staged = Staged::beside(&folder.root.join("slow water.flac")).expect("a staged copy");

        staged.held.file().write_all(b"0123456789").expect("a copy");

        let mut first = Vec::new();

        staged
            .handle()
            .expect("a handle")
            .read_to_end(&mut first)
            .expect("a read");

        let mut again = Vec::new();

        staged
            .handle()
            .expect("a handle")
            .read_to_end(&mut again)
            .expect("a read");

        assert_eq!(first, b"0123456789");
        assert_eq!(again, first);
    }

    fn head_length(kind: FileType, path: &Path) -> usize {
        Head::of(kind, &mut File::open(path).expect("a file"))
            .expect("a head")
            .length as usize
    }

    #[test]
    #[cfg(unix)]
    fn a_head_outgrowing_its_room_is_given_room_at_the_head_and_lands_in_the_file_itself() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();
        let standing = fs::read(&path).expect("the file");
        let old_head = head_length(FileType::Flac, &path);
        let inode = fs::metadata(&path).expect("the file").ino();
        let title = "Slow Water ".repeat(2606).trim_end().to_owned();

        assert!(
            retitled_through(&path, &location, &title, &Copying { block: BLOCK })
                .expect("an edit in place"),
            "a head that outgrew its room was not given more"
        );

        let landed = fs::read(&path).expect("the file");
        let grown = (landed.len() - standing.len()) as u64;

        assert!(
            grown > 0 && grown.is_multiple_of(BLOCK),
            "the head grew by {grown}"
        );
        assert_eq!(fs::metadata(&path).expect("the file").ino(), inode);
        assert_eq!(
            landed[head_length(FileType::Flac, &path)..],
            standing[old_head..],
            "the audio behind the head moved or changed"
        );
        assert_eq!(titled(&tags, &location).as_deref(), Some(title.as_str()));
        assert_eq!(
            fs::read_dir(&folder.root).expect("the folder").count(),
            1,
            "a copy or a journal was left beside the file"
        );

        assert!(
            retitled(&path, &location, &format!("{title}!")).expect("an edit in place"),
            "the padding left by the growth did not hold the next edit"
        );
    }

    #[test]
    fn a_head_the_filesystem_cannot_lengthen_is_left_to_a_whole_copy() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let standing = fs::read(&path).expect("the file");

        assert!(
            !retitled_through(&path, &location, &"Slow Water ".repeat(2606), &Refusing)
                .expect("a refusal"),
        );
        assert_eq!(fs::read(&path).expect("the file"), standing);
        assert_eq!(
            fs::read_dir(&folder.root).expect("the folder").count(),
            1,
            "a refused lengthening left a journal beside the file"
        );
    }

    #[test]
    fn a_copy_of_a_head_that_outgrew_its_room_is_made_with_the_grown_head_and_the_audio_whole() {
        for (name, bytes, kind) in [
            ("slow water.flac", flac(), FileType::Flac),
            ("slow water.mp3", mp3(), FileType::Mpeg),
            ("slow water.opus", opus(), FileType::Opus),
        ] {
            let folder = Folder::new();
            let location = folder.holding(name, &bytes);
            let path = location.as_path().expect("a local file").to_path_buf();
            let standing = fs::read(&path).expect("the file");
            let old_head = head_length(kind, &path);

            let mut tagged = opened(&path, &location).expect("a tagged file");

            if tagged.primary_tag().is_none() {
                tagged.insert_tag(Tag::new(tagged.primary_tag_type()));
            }

            let tag = tagged.primary_tag_mut().expect("a primary tag");

            tag.insert_text(ItemKey::TrackTitle, "Slow Water ".repeat(2606));

            let saving = Saving {
                kind,
                tag,
                counting: None,
                unkeyed: &[],
                others: &[],
                taken: Taken::of(&path).expect("a writable file"),
                options: WriteOptions::default(),
            };

            let staged = copied_beside(&path, &folder.root, &saving).expect("a copy");

            let copy = read_through(&staged);
            let head = Head::of(kind, &mut staged.handle().expect("the copy"))
                .expect("a head")
                .length as usize;

            assert!(head > old_head, "{name} was copied with the head it had");

            match kind {
                FileType::Opus => {
                    assert!(ogg::pages_are_whole(&copy), "{name}'s pages were torn");
                    assert_eq!(copy[head..].len(), standing[old_head..].len());
                }

                _ => assert!(
                    copy[head..] == standing[old_head..],
                    "{name} lost audio in the copy"
                ),
            }

            let mut file = staged.handle().expect("the copy");

            let grown = Head::of(kind, &mut file).expect("a head");
            let written = saving
                .head_written(grown, &mut file)
                .expect("a head written")
                .expect("a head with a tail");

            assert!(
                grown.rebuilt(&written, Room::Held).is_some(),
                "{name}'s copy still has to move its audio"
            );
        }
    }

    #[test]
    fn an_untagged_mp3_is_given_a_tag_and_room_for_the_next_edit_at_its_head() {
        let folder = Folder::new();
        let location = folder.holding("slow water.mp3", &mp3());
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();

        assert!(
            retitled_through(&path, &location, "Slow Water", &Copying { block: BLOCK })
                .expect("an edit in place"),
            "a tag grown from nothing was not given room at the head"
        );

        let landed = fs::read(&path).expect("the file");
        let head = head_length(FileType::Mpeg, &path);

        assert!(
            head > 0 && (head as u64).is_multiple_of(BLOCK),
            "a head of {head}"
        );
        assert_eq!(landed[head..], mp3());
        assert_eq!(titled(&tags, &location).as_deref(), Some("Slow Water"));
        assert!(
            retitled(&path, &location, &"Slow Water ".repeat(318)).expect("an edit in place"),
            "the padding left at the head did not hold the next edit"
        );
    }

    #[test]
    fn a_write_through_a_copy_leaves_padding_enough_for_the_next_edit_to_land_in_place() {
        for (name, bytes) in [("slow water.flac", flac()), ("slow water.mp3", mp3())] {
            let folder = Folder::new();
            let location = folder.holding(name, &bytes);
            let path = location.as_path().expect("a local file").to_path_buf();
            let tags = FileTags::default();

            tags.write(&location, just(&named_and_identified()))
                .expect("a written file");

            let standing = fs::metadata(&path).expect("the file");

            assert!(
                retitled(&path, &location, &"Slow Water ".repeat(382)).expect("an edit in place"),
                "{name} was left without the padding for an edit of four kilobytes"
            );
            assert_eq!(fs::metadata(&path).expect("the file").len(), standing.len());
        }
    }

    const OPUS_SERIAL: u32 = 0x4F50_5553;
    const OPUS_PACKET_BYTES: usize = 120;
    const OPUS_PAGES: u32 = 24;

    fn opus() -> Vec<u8> {
        opus_vendored("test")
    }

    fn opus_head_vendored(vendor: &str) -> Vec<u8> {
        let mut identification = b"OpusHead".to_vec();

        identification.extend_from_slice(&[1, 2, 0x38, 0x01]);
        identification.extend_from_slice(&48_000_u32.to_le_bytes());
        identification.extend_from_slice(&[0, 0, 0]);

        let mut comments = b"OpusTags".to_vec();

        comments.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        comments.extend_from_slice(vendor.as_bytes());
        comments.extend_from_slice(&0_u32.to_le_bytes());
        ogg::paginated(OPUS_SERIAL, &[&identification, &comments])
    }

    fn opus_vendored(vendor: &str) -> Vec<u8> {
        let mut file = opus_head_vendored(vendor);

        for page in 0..OPUS_PAGES {
            let mut packet = vec![page as u8; OPUS_PACKET_BYTES];

            packet[0] = 0xFC;

            let last = page + 1 == OPUS_PAGES;

            file.extend_from_slice(&ogg::page(
                if last { 0x04 } else { 0 },
                960 * u64::from(page + 1),
                OPUS_SERIAL,
                2 + page,
                &[OPUS_PACKET_BYTES as u8],
                &packet,
            ));
        }
        file
    }

    fn audio_of(bytes: &[u8]) -> Vec<u8> {
        let head = Head::of(FileType::Opus, &mut Cursor::new(bytes)).expect("an Opus head");
        bytes[head.length as usize..].to_vec()
    }

    #[test]
    fn an_opus_comment_is_written_through_a_copy_with_room_left_and_its_audio_pages_whole() {
        let folder = Folder::new();
        let location = folder.holding("slow water.opus", &opus());
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();
        let edits = named_and_identified();

        tags.write(&location, just(&edits)).expect("a written Opus");

        let written = fs::read(&path).expect("the file");

        assert!(
            ogg::pages_are_whole(&written),
            "the pages were not a whole stream"
        );
        assert_eq!(
            audio_of(&written).len(),
            audio_of(&opus()).len(),
            "the audio pages changed in size"
        );

        assert_read_back(
            &tags
                .read(&location, Picturing::Whether)
                .expect("a readable Opus")
                .tags,
            &edits,
            &[],
        );
    }

    #[test]
    #[cfg(unix)]
    fn an_opus_edit_the_comment_has_room_for_lands_in_its_header_pages_alone() {
        let folder = Folder::new();
        let location = folder.holding("slow water.opus", &opus());
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();

        tags.write(&location, just(&named_and_identified()))
            .expect("a written Opus");

        let standing = fs::read(&path).expect("the file");
        let inode = fs::metadata(&path).expect("the file").ino();

        assert!(
            retitled(&path, &location, "Slow Water (Live)").expect("an edit in place"),
            "an edit the comment's padding holds was not landed in place"
        );

        let landed = fs::read(&path).expect("the file");

        assert_eq!(landed.len(), standing.len());
        assert_eq!(fs::metadata(&path).expect("the file").ino(), inode);
        assert!(ogg::pages_are_whole(&landed));
        assert_eq!(audio_of(&landed), audio_of(&standing));
        assert_ne!(landed, standing);
        assert_eq!(
            titled(&tags, &location).as_deref(),
            Some("Slow Water (Live)")
        );
        assert_eq!(
            fs::read_dir(&folder.root).expect("the folder").count(),
            1,
            "an edit in place left a copy or a journal beside the file"
        );
    }

    #[test]
    fn an_opus_comment_that_outgrew_its_room_is_given_more_at_the_head_without_moving_its_pages() {
        let folder = Folder::new();
        let location = folder.holding("slow water.opus", &opus());
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();
        let standing = fs::read(&path).expect("the file");
        let title = "Slow Water ".repeat(318).trim_end().to_owned();

        assert!(
            retitled_through(&path, &location, &title, &Copying { block: BLOCK })
                .expect("an edit in place"),
            "a comment that outgrew its room was not given more"
        );

        let landed = fs::read(&path).expect("the file");

        assert!(((landed.len() - standing.len()) as u64).is_multiple_of(BLOCK));
        assert!(ogg::pages_are_whole(&landed));
        assert_eq!(audio_of(&landed), audio_of(&standing));
        assert_eq!(titled(&tags, &location).as_deref(), Some(title.as_str()));
    }

    #[test]
    fn a_head_that_changes_its_page_count_lands_its_audio_renumbered_as_a_whole_tail_was() {
        let pages_of = |head: &[u8]| {
            ogg::headers(ogg::Codec::Opus, &mut Cursor::new(head))
                .expect("an Opus head")
                .pages
        };
        let short = "test".to_owned();
        let long = "Slow Water ".repeat(1_909);
        let longer = "Slow Water ".repeat(3_818);

        for (standing_vendor, landing_vendor) in [
            (&short, &long),
            (&long, &short),
            (&long, &longer),
            (&longer, &long),
        ] {
            let folder = Folder::new();
            let standing_head = opus_head_vendored(standing_vendor);
            let landing_head = opus_head_vendored(landing_vendor);
            let mut audio = audio_of(&opus());

            ogg::renumbered_whole(
                &mut audio,
                ogg::Renumbering {
                    serial: OPUS_SERIAL,
                    from: pages_of(&standing_head),
                },
            );

            let standing = [standing_head.as_slice(), &audio].concat();
            let rebuilt = Rebuilt {
                head: landing_head.clone(),
                renumbered_from: Some(ogg::Renumbering {
                    serial: OPUS_SERIAL,
                    from: pages_of(&landing_head),
                }),
            };
            let mut tail = audio.clone();

            ogg::renumbered_whole(&mut tail, rebuilt.renumbered_from.expect("a renumbering"));

            let expected = [landing_head.as_slice(), &tail].concat();
            let head = Head::of(FileType::Opus, &mut Cursor::new(&standing)).expect("a head");

            let laid = folder.root.join("laid.opus");

            fs::write(&laid, &standing).expect("a writable folder");

            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&laid)
                .expect("the file opens");

            laid_head(&mut file, head.length, &rebuilt).expect("the head is laid");
            drop(file);

            let source = folder.root.join("source.opus");

            fs::write(&source, &standing).expect("a writable folder");

            let copied = folder.root.join("copied.opus");
            let into = File::create_new(&copied).expect("a copy");
            let mut from = File::open(&source).expect("the source opens");

            copied_with_head(&mut from, &mut &into, head, &rebuilt).expect("the copy lands");
            drop(into);

            assert_ne!(pages_of(&standing_head), pages_of(&landing_head));
            assert!(ogg::pages_are_whole(&expected));
            assert_eq!(fs::read(&laid).expect("the laid file"), expected);
            assert_eq!(fs::read(&copied).expect("the copy"), expected);
        }
    }

    #[test]
    fn an_opus_comment_that_needs_another_page_is_renumbered_through_a_copy() {
        let folder = Folder::new();
        let location = folder.holding("slow water.opus", &opus());
        let path = location.as_path().expect("a local file").to_path_buf();
        let tags = FileTags::default();
        let standing = fs::read(&path).expect("the file");
        let title = "Slow Water ".repeat(1909).trim_end().to_owned();

        assert!(
            !retitled_through(&path, &location, &title, &Copying { block: BLOCK })
                .expect("a refusal"),
            "a comment on another page was landed without renumbering the audio"
        );
        assert_eq!(fs::read(&path).expect("the file"), standing);

        let edits = [edited(TagField::Title, &title)];

        tags.write(&location, just(&edits)).expect("a written Opus");

        let written = fs::read(&path).expect("the file");

        assert!(
            ogg::pages_are_whole(&written),
            "the audio pages were left unnumbered"
        );
        assert_eq!(titled(&tags, &location).as_deref(), Some(title.as_str()));
    }

    #[test]
    fn a_filesystem_that_inserts_ranges_lengthens_a_head_where_it_stands() {
        for (name, bytes, kind) in [
            ("slow water.flac", flac(), FileType::Flac),
            ("slow water.opus", opus(), FileType::Opus),
            ("slow water.mp3", mp3(), FileType::Mpeg),
        ] {
            let folder = Folder::new();
            let location = folder.holding(name, &bytes);
            let path = location.as_path().expect("a local file").to_path_buf();
            let file = File::open(&path).expect("a file");

            if Fallocate.block_of(&file).is_none() {
                eprintln!("skipped: the temporary folder cannot insert a range into a file");
                return;
            }

            let standing = fs::read(&path).expect("the file");
            let old_head = head_length(kind, &path);
            let tags = FileTags::default();
            let title = "Slow Water ".repeat(if kind == FileType::Opus { 318 } else { 2606 });
            let title = title.trim_end();

            assert!(
                retitled_through(&path, &location, title, &Fallocate).expect("an edit in place"),
                "{name} was not lengthened where it stood"
            );

            let landed = fs::read(&path).expect("the file");

            assert_eq!(landed[head_length(kind, &path)..], standing[old_head..]);
            assert_eq!(titled(&tags, &location).as_deref(), Some(title));
            assert_eq!(fs::read_dir(&folder.root).expect("the folder").count(), 1);
        }
    }

    #[test]
    fn a_field_edited_twice_holds_each_value_and_reads_back_as_listed_apart() {
        let folder = Folder::new();
        let tags = FileTags::default();
        let edits = [
            edited(TagField::Title, "Slow Water"),
            edited(TagField::Artist, "Ada"),
            edited(TagField::Artist, "Grace"),
        ];

        for (name, bytes) in [
            ("slow water.flac", flac()),
            ("slow water.aiff", aiff()),
            ("slow water.wav", wave()),
            ("slow water.mp3", mp3()),
            ("slow water.opus", opus()),
            ("slow water.dsf", dsf()),
            ("slow water.dff", dsdiff()),
        ] {
            let location = folder.holding(name, &bytes);

            tags.write(&location, just(&edits)).expect(name);

            let read = tags.read(&location, Picturing::Whether).expect(name).tags;

            assert_eq!(read.artist.as_deref(), Some("Ada; Grace"), "{name}");
            assert_eq!(read.title.as_deref(), Some("Slow Water"), "{name}");
        }
    }

    #[test]
    fn every_field_written_into_an_id3_tag_reads_back() {
        let folder = Folder::new();
        let location = folder.holding("slow water.aiff", &aiff());
        let tags = FileTags::default();
        let edits = named_and_identified();

        tags.write(&location, just(&edits)).expect("a written AIFF");
        assert_read_back(
            &tags
                .read(&location, Picturing::Whether)
                .expect("a readable AIFF")
                .tags,
            &edits,
            &[],
        );
    }

    #[test]
    fn a_file_named_at_the_limit_is_written_through_a_copy_named_within_it() {
        let folder = Folder::new();
        let name = format!("{}.aiff", "ö".repeat(125));

        assert_eq!(name.len(), 255);

        let location = folder.holding(&name, &aiff());
        let tags = FileTags::default();
        let edits = named_and_identified();

        tags.write(&location, just(&edits))
            .expect("a written AIFF under the longest name");
        assert_read_back(
            &tags
                .read(&location, Picturing::Whether)
                .expect("a readable AIFF")
                .tags,
            &edits,
            &[],
        );

        let path = location.as_path().expect("a local file");
        let left: Vec<_> = fs::read_dir(path.parent().expect("a folder"))
            .expect("the folder")
            .flatten()
            .map(|entry| entry.file_name())
            .filter(|named| os_bytes::bytes_of(named).starts_with(b"."))
            .collect();

        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn writing_leaves_the_tags_it_was_not_asked_about_where_they_stood() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let tags = FileTags::default();

        tags.write(&location, just(&named_and_identified()))
            .expect("a written FLAC");
        tags.write(
            &location,
            just(&[edited(TagField::Title, "Slow Water (2011 Remaster)")]),
        )
        .expect("a rewritten FLAC");

        let read = tags
            .read(&location, Picturing::Whether)
            .expect("a readable FLAC")
            .tags;

        assert_eq!(read.title.as_deref(), Some("Slow Water (2011 Remaster)"));
        assert_eq!(read.album.as_deref(), Some("Low Tide"));
        assert_eq!(
            read.musicbrainz_album_id.as_deref(),
            Some("1c2d3e4f-5a6b-7c8d-9e0f-1a2b3c4d5e6f")
        );
    }

    fn painted(shade: u8) -> CoverArt {
        const SIDE: u32 = 8;

        let drawn =
            image::RgbaImage::from_pixel(SIDE, SIDE, image::Rgba([shade, shade, shade, 255]));
        let mut bytes = Vec::new();

        drawn
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("a flat image is written as PNG");

        CoverArt {
            format: ImageFormat::Png,
            bytes,
        }
    }

    fn just(edits: &[TagEdit]) -> Writing<'_> {
        Writing {
            edits,
            taken: &[],
            picture: None,
            unpictured: false,
            popularity: None,
        }
    }

    fn only(picture: &CoverArt) -> Writing<'_> {
        Writing {
            edits: &[],
            taken: &[],
            picture: Some(picture),
            unpictured: false,
            popularity: None,
        }
    }

    fn rating(popularity: Popularity) -> Writing<'static> {
        Writing {
            edits: &[],
            taken: &[],
            picture: None,
            unpictured: false,
            popularity: Some(popularity),
        }
    }

    #[test]
    fn a_favourite_is_written_as_our_rating_and_taken_away_again() {
        let folder = Folder::new();
        let tags = FileTags::default();

        for (name, bytes) in [
            ("slow water.flac", flac()),
            ("slow water.aiff", aiff()),
            ("slow water.wav", wave()),
            ("slow water.dsf", dsf()),
            ("slow water.dff", dsdiff()),
        ] {
            let location = folder.holding(name, &bytes);

            assert_eq!(
                tags.rated(&location).expect("a readable file"),
                Rated::Unrated { plays: Some(0) },
                "{name}"
            );

            let favoured = Popularity {
                favourite: true,
                plays: 12,
            };

            tags.write(&location, rating(favoured))
                .expect("a rated file");

            let held = tags.rated(&location).expect("a readable file");

            assert_eq!(held, Rated::Favourite { plays: Some(12) }, "{name}");
            assert!(!held.differs_from(favoured), "{name} did not read back");
            assert!(
                held.differs_from(Popularity {
                    favourite: false,
                    plays: 12
                }),
                "{name}"
            );

            tags.write(
                &location,
                rating(Popularity {
                    favourite: false,
                    plays: 12,
                }),
            )
            .expect("a file unrated");

            assert_eq!(
                tags.rated(&location).expect("a readable file"),
                Rated::Unrated { plays: Some(12) },
                "{name} kept the rating it was unfavoured of"
            );
        }
    }

    #[test]
    fn what_stands_in_a_file_is_read_with_its_rating_in_one_open_and_agrees_with_two() {
        let folder = Folder::new();
        let tags = FileTags::default();

        for (name, bytes) in [
            ("slow water.flac", flac()),
            ("slow water.aiff", aiff()),
            ("slow water.wav", wave()),
        ] {
            let location = folder.holding(name, &bytes);

            tags.write(
                &location,
                rating(Popularity {
                    favourite: true,
                    plays: 3,
                }),
            )
            .expect("a rated file");

            let standing = tags
                .standing(&location, Picturing::Whether)
                .expect("a readable file");

            assert_eq!(
                standing.tagged,
                tags.read(&location, Picturing::Whether)
                    .expect("a readable file"),
                "{name}"
            );
            assert_eq!(
                standing.rated.expect("a readable rating"),
                Rated::Favourite { plays: Some(3) },
                "{name}"
            );
        }
    }

    #[test]
    fn a_play_count_reaches_a_file_nobody_marked_a_favourite() {
        let folder = Folder::new();
        let tags = FileTags::default();

        for (name, bytes) in [
            ("slow water.flac", flac()),
            ("slow water.aiff", aiff()),
            ("slow water.wav", wave()),
            ("slow water.dsf", dsf()),
            ("slow water.dff", dsdiff()),
        ] {
            let location = folder.holding(name, &bytes);
            let heard = Popularity {
                favourite: false,
                plays: 3,
            };

            assert!(
                tags.rated(&location)
                    .expect("a readable file")
                    .differs_from(heard),
                "{name} read as already counted"
            );

            tags.write(&location, rating(heard))
                .expect("a counted file");

            let held = tags.rated(&location).expect("a readable file");

            assert_eq!(held, Rated::Unrated { plays: Some(3) }, "{name}");
            assert!(!held.differs_from(heard), "{name} did not read back");

            tags.write(&location, rating(Popularity::default()))
                .expect("a count taken away");

            assert_eq!(
                tags.rated(&location).expect("a readable file"),
                Rated::Unrated { plays: Some(0) },
                "{name} kept a count of nothing"
            );
        }
    }

    #[test]
    fn a_count_another_player_wrote_is_read_as_the_files_own() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let mut comments = VorbisComments::default();

        comments.insert("FMPS_PLAYCOUNT".to_owned(), "9.0".to_owned());
        comments
            .save_to_path(&path, WriteOptions::default())
            .expect("a counted FLAC");

        assert_eq!(
            FileTags::default()
                .rated(&location)
                .expect("a readable FLAC"),
            Rated::Unrated { plays: Some(9) }
        );
    }

    #[test]
    fn a_write_keeps_the_comments_it_has_no_name_for() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let mut comments = VorbisComments::default();

        comments.insert("MOOD".to_owned(), "calm".to_owned());
        comments.insert("ACOUSTID_ID".to_owned(), "abc".to_owned());
        comments
            .save_to_path(&path, WriteOptions::default())
            .expect("a commented FLAC");

        FileTags::default()
            .write(&location, just(&[edited(TagField::Title, "Slow Water")]))
            .expect("a written FLAC");

        let kept = Counted::read_in(&mut File::open(&path).expect("a file"), FileType::Flac)
            .expect("a readable FLAC")
            .expect("comments");
        let Counted::Commented(kept) = kept else {
            panic!("a FLAC read as something other than comments");
        };

        assert_eq!(kept.get("MOOD"), Some("calm"));
        assert_eq!(kept.get("ACOUSTID_ID"), Some("abc"));
    }

    #[test]
    fn an_id3v2_3_tag_is_written_back_as_the_version_it_was() {
        const MAJOR_VERSION_AT: usize = 3;

        let folder = Folder::new();

        for (name, three) in [("three.mp3", true), ("four.mp3", false)] {
            let location = folder.holding(name, &mp3());
            let path = location.as_path().expect("a local file").to_path_buf();
            let mut frames = Id3v2Tag::new();

            frames.insert_user_text("MOOD".to_owned(), "calm".to_owned());
            frames
                .save_to_path(&path, WriteOptions::default().use_id3v23(three))
                .expect("a framed MP3");

            FileTags::default()
                .write(
                    &location,
                    just(&[
                        edited(TagField::Title, "Slow Water"),
                        edited(TagField::Date, "1971-10-30"),
                    ]),
                )
                .expect("a written MP3");

            let written = fs::read(&path).expect("the file");

            assert!(written.starts_with(b"ID3"), "{name}");
            assert_eq!(
                written[MAJOR_VERSION_AT],
                if three { 3 } else { 4 },
                "{name} changed its tag's version"
            );
            assert_eq!(
                titled(&FileTags::default(), &location).as_deref(),
                Some("Slow Water")
            );
        }
    }

    #[test]
    fn a_write_keeps_the_frames_it_has_no_name_for() {
        use lofty::id3::v2::PrivateFrame;

        let folder = Folder::new();
        let location = folder.holding("slow water.mp3", &mp3());
        let path = location.as_path().expect("a local file").to_path_buf();
        let mut frames = Id3v2Tag::new();

        frames.insert_user_text("MOOD".to_owned(), "calm".to_owned());
        frames.insert(Frame::Private(PrivateFrame::new("resonate", vec![1, 2, 3])));
        frames
            .save_to_path(&path, WriteOptions::default())
            .expect("a framed MP3");

        FileTags::default()
            .write(&location, just(&[edited(TagField::Title, "Slow Water")]))
            .expect("a written MP3");
        FileTags::default()
            .write(
                &location,
                rating(Popularity {
                    favourite: true,
                    plays: 3,
                }),
            )
            .expect("a counted MP3");

        let Some(Counted::Framed(kept)) =
            Counted::read_in(&mut File::open(&path).expect("a file"), FileType::Mpeg)
                .expect("a readable MP3")
        else {
            panic!("an MP3 read with no ID3v2 tag");
        };

        assert_eq!(kept.get_user_text("MOOD"), Some("calm"));
        assert!(
            kept.get(&FrameId::Valid("PRIV".into())).is_some(),
            "a private frame was lost"
        );
    }

    #[test]
    fn a_performer_written_into_an_id3_tag_keeps_the_instrument_it_was_credited_with() {
        let folder = Folder::new();
        let location = folder.holding("slow water.mp3", &mp3());
        let path = location.as_path().expect("a local file").to_path_buf();
        let mut frames = Id3v2Tag::new();

        frames.insert(Frame::KeyValue(KeyValueFrame::new(
            FrameId::Valid(MUSICIAN_CREDITS.into()),
            TextEncoding::UTF8,
            vec![
                (Cow::from("guitar"), Cow::from("Third Band")),
                (Cow::from("bass"), Cow::from("Another Band")),
            ],
        )));
        frames
            .save_to_path(&path, WriteOptions::default())
            .expect("a credited MP3");

        let tags = FileTags::default();

        tags.write(
            &location,
            just(&[edited(TagField::Performer, "Third Band; Alex Drummer")]),
        )
        .expect("a written MP3");

        let Some(Counted::Framed(kept)) =
            Counted::read_in(&mut File::open(&path).expect("a file"), FileType::Mpeg)
                .expect("a readable MP3")
        else {
            panic!("an MP3 read with no ID3v2 tag");
        };
        let Some(Frame::KeyValue(credits)) = kept.get(&FrameId::Valid(MUSICIAN_CREDITS.into()))
        else {
            panic!("no musician credits were written");
        };

        assert_eq!(
            credits.key_value_pairs.as_ref(),
            [
                (Cow::from("guitar"), Cow::from("Third Band")),
                (Cow::from(""), Cow::from("Alex Drummer")),
            ]
        );
        assert_eq!(
            tags.read(&location, Picturing::Whether)
                .expect("a readable MP3")
                .tags
                .credits
                .performer
                .as_deref(),
            Some("Third Band; Alex Drummer")
        );

        tags.write(
            &location,
            Writing {
                taken: &[TagField::Performer],
                ..just(&[])
            },
        )
        .expect("a cleared MP3");

        assert_eq!(
            tags.read(&location, Picturing::Whether)
                .expect("a readable MP3")
                .tags
                .credits
                .performer,
            None
        );
    }

    #[test]
    fn a_rating_another_player_wrote_is_left_where_it_stands() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();
        let mut tagged = lofty::read_from_path(&path).expect("a readable FLAC");

        if tagged.primary_tag().is_none() {
            let kind = tagged.primary_tag_type();

            tagged.insert_tag(Tag::new(kind));
        }

        let tag = tagged.primary_tag_mut().expect("a primary tag");

        tag.push(TagItem::new(
            ItemKey::Popularimeter,
            ItemValue::Text("MusicBee|3|0".to_owned()),
        ));
        tag.save_to_path(&path, WriteOptions::default())
            .expect("a rated FLAC");

        let tags = FileTags::default();

        tags.write(
            &location,
            rating(Popularity {
                favourite: true,
                plays: 1,
            }),
        )
        .expect("a rated FLAC");

        let tagged = lofty::read_from_path(&path).expect("a readable FLAC");
        let ratings: Vec<String> = tagged
            .primary_tag()
            .expect("a primary tag")
            .get_strings(ItemKey::Popularimeter)
            .map(str::to_owned)
            .collect();

        assert!(
            ratings
                .iter()
                .any(|rating| rating.starts_with("MusicBee|3")),
            "another player's rating was taken away: {ratings:?}"
        );
        assert!(
            ratings
                .iter()
                .any(|rating| rating.starts_with("resonate|5")),
            "the favourite was not written: {ratings:?}"
        );
    }

    #[test]
    fn a_picture_written_into_a_vorbis_comment_reads_back() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let tags = FileTags::default();
        let cover = painted(200);

        tags.write(&location, only(&cover)).expect("a written FLAC");

        assert_eq!(
            tags.read(&location, Picturing::Copied)
                .expect("a readable FLAC")
                .picture
                .into_copied(),
            Some(cover)
        );
    }

    #[test]
    fn a_picture_written_into_an_id3_tag_reads_back() {
        let folder = Folder::new();
        let location = folder.holding("slow water.aiff", &aiff());
        let tags = FileTags::default();
        let cover = painted(137);

        tags.write(&location, only(&cover)).expect("a written AIFF");

        assert_eq!(
            tags.read(&location, Picturing::Copied)
                .expect("a readable AIFF")
                .picture
                .into_copied(),
            Some(cover)
        );
    }

    #[test]
    fn a_picture_takes_the_place_of_the_front_cover_rather_than_standing_beside_it() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let tags = FileTags::default();
        let first = painted(40);
        let second = painted(210);

        tags.write(&location, only(&first)).expect("a written FLAC");
        tags.write(&location, only(&second))
            .expect("a rewritten FLAC");

        assert_eq!(
            tags.read(&location, Picturing::Copied)
                .expect("a readable FLAC")
                .picture
                .into_copied(),
            Some(second)
        );
    }

    #[test]
    fn a_file_with_no_picture_in_it_answers_with_none() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let tags = FileTags::default();

        tags.write(&location, just(&named_and_identified()))
            .expect("a written FLAC");

        assert_eq!(
            tags.read(&location, Picturing::Copied)
                .expect("a readable FLAC")
                .picture
                .into_copied(),
            None
        );
        assert_eq!(
            tags.read(&location, Picturing::Whether)
                .expect("a readable FLAC")
                .picture,
            Pictured::Bare
        );
    }

    #[test]
    fn one_read_answers_the_fields_and_whether_a_picture_is_there_without_copying_it() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let tags = FileTags::default();
        let picture = painted(0x40);
        let edits = named_and_identified();

        tags.write(
            &location,
            Writing {
                edits: &edits,
                taken: &[],
                picture: Some(&picture),
                unpictured: false,
                popularity: None,
            },
        )
        .expect("a written FLAC");

        let weighed = tags
            .read(&location, Picturing::Whether)
            .expect("a readable FLAC");

        assert_read_back(&weighed.tags, &edits, &[]);

        assert_eq!(weighed.picture, Pictured::Carried);

        let copied = tags
            .read(&location, Picturing::Copied)
            .expect("a readable FLAC");

        assert_read_back(&copied.tags, &edits, &[]);

        assert_eq!(copied.picture, Pictured::Copied(picture));
    }

    #[test]
    fn a_picture_rides_beside_the_fields_in_one_write() {
        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let tags = FileTags::default();
        let edits = named_and_identified();
        let cover = painted(90);

        tags.write(
            &location,
            Writing {
                edits: &edits,
                taken: &[],
                picture: Some(&cover),
                unpictured: false,
                popularity: None,
            },
        )
        .expect("a written FLAC");

        assert_read_back(
            &tags
                .read(&location, Picturing::Whether)
                .expect("a readable FLAC")
                .tags,
            &edits,
            &[],
        );

        assert_eq!(
            tags.read(&location, Picturing::Copied)
                .expect("a readable FLAC")
                .picture
                .into_copied(),
            Some(cover)
        );
    }

    #[test]
    fn every_field_and_the_picture_written_into_a_wave_file_read_back() {
        let folder = Folder::new();
        let location = folder.holding("slow water.wav", &wave());
        let tags = FileTags::default();
        let edits = named_and_identified();
        let cover = painted(77);

        assert!(tags.writes(&location), "a WAV was refused for writing");

        tags.write(
            &location,
            Writing {
                edits: &edits,
                taken: &[],
                picture: Some(&cover),
                unpictured: false,
                popularity: None,
            },
        )
        .expect("a written WAV");

        let read = tags
            .read(&location, Picturing::Copied)
            .expect("a readable WAV");

        assert_read_back(&read.tags, &edits, &[]);

        assert_eq!(read.picture, Pictured::Copied(cover));
    }

    fn titled(tags: &FileTags, location: &MediaLocation) -> Option<String> {
        tags.read(location, Picturing::Whether)
            .expect("a readable file")
            .tags
            .title
    }

    #[test]
    #[cfg(unix)]
    fn a_track_reached_through_a_link_is_written_where_the_link_points_and_stays_a_link() {
        let folder = Folder::new();
        let target = folder.holding("slow water.flac", &flac());
        let link = folder.root.join("linked.flac");

        unix_fs::symlink(target.as_path().expect("a local file"), &link).expect("a link");

        let linked = MediaLocation::local(&link);
        let tags = FileTags::default();

        tags.write(&linked, just(&[edited(TagField::Title, "Slow Water")]))
            .expect("a file written through its link");

        assert!(
            fs::symlink_metadata(&link).is_ok_and(|held| held.is_symlink()),
            "the link became a file of its own"
        );
        assert_eq!(titled(&tags, &target).as_deref(), Some("Slow Water"));
    }

    #[test]
    #[cfg(unix)]
    fn a_track_with_two_names_keeps_both_and_both_read_the_write() {
        let folder = Folder::new();
        let first = folder.holding("slow water.flac", &flac());
        let second = folder.root.join("also.flac");

        fs::hard_link(first.as_path().expect("a local file"), &second).expect("a hard link");

        let tags = FileTags::default();

        tags.write(&first, just(&[edited(TagField::Title, "Slow Water")]))
            .expect("a hard-linked file written");

        let also = MediaLocation::local(&second);

        assert_eq!(titled(&tags, &also).as_deref(), Some("Slow Water"));
        assert_eq!(
            fs::metadata(&second).expect("the second name").nlink(),
            2,
            "the write split the two names apart"
        );
        assert!(
            fs::read_dir(&folder.root)
                .expect("the folder")
                .flatten()
                .all(|entry| !entry.file_name().to_string_lossy().starts_with('.')),
            "a staged copy was left behind"
        );
    }

    #[cfg(unix)]
    fn nothing_staged_is_left_in(folder: &Folder) -> bool {
        fs::read_dir(&folder.root)
            .expect("the folder")
            .flatten()
            .all(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn a_track_with_two_names_a_reader_holds_is_not_shifted_under_it() {
        let folder = Folder::new();
        let first = folder.holding("slow water.flac", &flac());
        let path = first.as_path().expect("a local file").to_path_buf();
        let second = folder.root.join("also.flac");

        fs::hard_link(&path, &second).expect("a hard link");

        let reader = File::open(&second).expect("a reader of the second name");
        let tags = FileTags::default();

        let written = tags.write(&first, just(&[edited(TagField::Title, "Slow Water")]));

        assert!(
            matches!(written, Err(Error::HeldOpenElsewhere { .. })),
            "the head was grown under a reader: {written:?}"
        );
        assert_eq!(fs::read(&path).expect("the track"), flac());
        assert_eq!(fs::metadata(&second).expect("the second name").nlink(), 2);
        assert!(
            nothing_staged_is_left_in(&folder),
            "a staged copy was left behind"
        );

        drop(reader);
        tags.write(&first, just(&[edited(TagField::Title, "Slow Water")]))
            .expect("the write once the reader let go");

        assert_eq!(titled(&tags, &first).as_deref(), Some("Slow Water"));
    }

    #[test]
    #[cfg(unix)]
    fn a_hard_linked_track_written_back_at_another_length_waits_for_its_readers() {
        use crate::insert::HeldElsewhere;

        let folder = Folder::new();
        let first = folder.holding("slow water.flac", &flac());
        let path = first.as_path().expect("a local file").to_path_buf();

        fs::hard_link(&path, folder.root.join("also.flac")).expect("a hard link");

        let staged = Staged::beside(&path).expect("a staged copy");
        let mut grown = flac();

        grown.extend_from_slice(&flac_frame());
        staged.held.file().write_all(&grown).expect("a grown copy");

        let settled = settled_over_asking(&staged, &path, &HeldElsewhere);

        assert!(matches!(settled, Err(Unsettled::HeldOpen)));
        assert_eq!(fs::read(&path).expect("the track"), flac());
        assert!(
            nothing_staged_is_left_in(&folder),
            "a staged copy was left behind"
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_tracks_extended_attributes_survive_a_write() {
        const NAME: &str = "user.resonate.kept";

        let folder = Folder::new();
        let location = folder.holding("slow water.flac", &flac());
        let path = location.as_path().expect("a local file").to_path_buf();

        if rustix::fs::setxattr(&path, NAME, b"yes", XattrFlags::empty()).is_err() {
            eprintln!("skipped: the temporary folder holds no extended attributes");
            return;
        }

        let tags = FileTags::default();

        tags.write(&location, just(&[edited(TagField::Title, "Slow Water")]))
            .expect("a written file");

        let mut held = [0_u8; 8];

        let read =
            rustix::fs::getxattr(&path, NAME, &mut held[..]).expect("the attribute is there");

        assert_eq!(held.get(..read), Some(b"yes".as_slice()));
        assert_eq!(titled(&tags, &location).as_deref(), Some("Slow Water"));
    }

    #[test]
    fn a_field_cleared_from_a_wave_file_is_gone_from_its_info_list_too() {
        let folder = Folder::new();
        let listed = wave_with(&[(b"INAM", "Untitled"), (b"IART", "Example Band")]);

        let location = folder.holding("slow water.wav", &listed);
        let tags = FileTags::default();

        tags.write(&location, just(&[edited(TagField::Album, "Low Tide")]))
            .expect("a written WAV");
        tags.write(
            &location,
            Writing {
                edits: &[],
                taken: &[TagField::Title],
                picture: None,
                unpictured: false,
                popularity: None,
            },
        )
        .expect("a WAV with a field cleared");

        let read = tags
            .read(&location, Picturing::Whether)
            .expect("a readable WAV")
            .tags;

        assert_eq!(read.title, None, "the INFO list's title came back");
        assert_eq!(read.artist.as_deref(), Some("Example Band"));
        assert_eq!(read.album.as_deref(), Some("Low Tide"));
    }

    #[test]
    fn a_title_written_into_a_wave_file_outranks_the_info_list_beside_it() {
        let folder = Folder::new();
        let listed = wave_with(&[(b"INAM", "Untitled"), (b"IART", "Example Band")]);

        let location = folder.holding("slow water.wav", &listed);
        let tags = FileTags::default();

        tags.write(&location, just(&[edited(TagField::Title, "Slow Water")]))
            .expect("a written WAV");

        let read = tags
            .read(&location, Picturing::Whether)
            .expect("a readable WAV")
            .tags;

        assert_eq!(read.title.as_deref(), Some("Slow Water"));
        assert_eq!(read.artist.as_deref(), Some("Example Band"));
    }

    #[test]
    fn a_format_whose_tags_this_build_would_not_read_back_is_refused() {
        let folder = Folder::new();
        let location = folder.holding("slow water.mpc", b"MPCK");
        let tags = FileTags::default();

        assert!(
            !tags.writes(&location),
            "a Musepack was offered for writing"
        );
        assert!(
            matches!(
                tags.write(&location, just(&[edited(TagField::Title, "Slow Water")])),
                Err(Error::Unwritable { .. })
            ),
            "a Musepack was written rather than refused"
        );
    }

    #[test]
    fn a_location_with_no_path_behind_it_is_refused() {
        let location = MediaLocation::new(
            resonate_core::SourceId::new("elsewhere").expect("a nameable source"),
            "slow water.flac",
        );
        let tags = FileTags::default();

        assert!(!tags.writes(&location));
        assert!(matches!(
            tags.write(&location, just(&[edited(TagField::Title, "Slow Water")])),
            Err(Error::LocatorNotUsable { .. })
        ));
    }

    #[test]
    fn a_file_whose_bytes_disagree_with_its_extension_is_refused() {
        let folder = Folder::new();
        let mut musepack = b"MPCK".to_vec();

        musepack.resize(64, 0);

        let location = folder.holding("slow water.flac", &musepack);
        let tags = FileTags::default();

        assert!(
            tags.writes(&location),
            "the extension alone reads as a FLAC"
        );
        assert!(
            matches!(
                tags.write(&location, just(&[edited(TagField::Title, "Slow Water")])),
                Err(Error::Unwritable { .. })
            ),
            "a Musepack named .flac was written rather than refused"
        );
    }

    #[test]
    fn a_field_names_itself_once() {
        let mut named: Vec<&str> = TagField::ALL.iter().map(|field| field.as_str()).collect();

        named.sort_unstable();

        let held = named.len();

        named.dedup();

        assert_eq!(named.len(), held, "two fields answer to one name");
    }

    const PAGE: usize = 4096;

    fn staged_under(root: &Path) -> usize {
        fs::read_dir(root)
            .expect("the folder")
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
            .count()
    }

    fn staged_in(folder: &Folder) -> usize {
        staged_under(&folder.root)
    }

    fn four_pages_and_a_tail() -> Vec<u8> {
        vec![7; 4 * PAGE + 100]
    }

    type Filling = fn(&mut File) -> std::result::Result<(), FileEncodingError>;

    struct Staging<'a> {
        taken: Taken,
        folder: &'a Folder,
        staged_seen: Cell<usize>,
        fill: Filling,
    }

    impl<'a> Staging<'a> {
        fn over(path: &Path, folder: &'a Folder, fill: Filling) -> Self {
            Self {
                taken: Taken::of(path).expect("a writable file"),
                folder,
                staged_seen: Cell::new(0),
                fill,
            }
        }
    }

    impl Lands for Staging<'_> {
        fn taken(&self) -> Taken {
            self.taken
        }

        fn staged_into(&self, file: &mut File) -> std::result::Result<(), FileEncodingError> {
            self.staged_seen.set(staged_in(self.folder));
            (self.fill)(file)
        }

        fn outgrown_head(&self, _: &Path) -> Option<(Head, Rebuilt)> {
            None
        }

        fn in_place(&self, _: &Path, _: &MediaLocation) -> Result<bool> {
            Ok(false)
        }
    }

    fn left_cut_short(file: &mut File) -> std::result::Result<(), FileEncodingError> {
        file.write_all(&[0xee; 64]).expect("a writable staged copy");
        Err(FileEncodingError::from(io::Error::from(
            io::ErrorKind::StorageFull,
        )))
    }

    fn left_as_it_is(_: &mut File) -> std::result::Result<(), FileEncodingError> {
        Ok(())
    }

    #[cfg(unix)]
    fn with_two_pages_changed(file: &mut File) -> std::result::Result<(), FileEncodingError> {
        for page in [0, 3] {
            file.seek(SeekFrom::Start((page * PAGE) as u64))
                .and_then(|_| file.write_all(&[0xff]))
                .expect("a writable staged copy");
        }
        Ok(())
    }

    #[cfg(unix)]
    fn settled_refusing_to_shift(
        staged: &Staged,
        path: &Path,
    ) -> std::result::Result<(), Unsettled> {
        settled_over_asking(staged, path, &Refusing)
    }

    #[test]
    fn a_write_that_fails_once_its_copy_is_staged_leaves_the_file_whole_and_discards_the_copy() {
        let folder = Folder::new();
        let original = four_pages_and_a_tail();

        let location = folder.holding("slow water.bin", &original);
        let path = location.as_path().expect("a local file").to_path_buf();
        let saving = Staging::over(&path, &folder, left_cut_short);

        let landed = landed(&path, &location, &saving);

        assert!(
            matches!(landed, Err(Error::TagsUnwritten { .. })),
            "{landed:?}"
        );
        assert!(saving.staged_seen.get() > 0, "no copy was staged first");
        assert_eq!(fs::read(&path).expect("the file"), original);
        assert_eq!(staged_in(&folder), 0, "the staged copy was left behind");
    }

    #[test]
    fn a_file_whose_bytes_change_while_a_copy_is_staged_is_left_as_changed_and_the_copy_discarded()
    {
        let folder = Folder::new();
        let original = four_pages_and_a_tail();

        let location = folder.holding("slow water.bin", &original);
        let path = location.as_path().expect("a local file").to_path_buf();
        let saving = Staging::over(&path, &folder, left_as_it_is);
        let staged_when_changed = Rc::new(Cell::new(0));

        crate::faults::once_staged_do({
            let path = path.clone();
            let root = folder.root.clone();
            let seen = Rc::clone(&staged_when_changed);

            move || {
                let mut grown = fs::read(&path).expect("the file");

                grown.push(0xaa);
                fs::write(&path, grown).expect("a file another program changed");
                seen.set(staged_under(&root));
            }
        });

        let landed = landed(&path, &location, &saving);
        let mut changed = original.clone();

        changed.push(0xaa);

        assert!(
            matches!(landed, Err(Error::ChangedWhileWritten { .. })),
            "{landed:?}"
        );
        assert!(staged_when_changed.get() > 0, "no copy was staged first");
        assert_eq!(fs::read(&path).expect("the file"), changed);
        assert_eq!(staged_in(&folder), 0, "the staged copy was left behind");
    }

    #[test]
    fn a_file_touched_while_a_copy_is_staged_is_left_as_it_is_and_the_copy_discarded() {
        let folder = Folder::new();
        let original = four_pages_and_a_tail();

        let location = folder.holding("slow water.bin", &original);
        let path = location.as_path().expect("a local file").to_path_buf();
        let saving = Staging::over(&path, &folder, left_as_it_is);

        crate::faults::once_staged_do({
            let path = path.clone();

            move || {
                File::options()
                    .write(true)
                    .open(&path)
                    .and_then(|file| {
                        file.set_modified(SystemTime::now() + Duration::from_secs(3_600))
                    })
                    .expect("a file touched by another program");
            }
        });

        let landed = landed(&path, &location, &saving);

        assert!(
            matches!(landed, Err(Error::ChangedWhileWritten { .. })),
            "{landed:?}"
        );
        assert_eq!(fs::read(&path).expect("the file"), original);
        assert_eq!(staged_in(&folder), 0, "the staged copy was left behind");
    }

    #[test]
    fn a_wave_whose_rechunked_copy_cannot_be_filled_is_refused_with_the_file_whole_and_no_copy_left()
     {
        let folder = Folder::new();
        let cut = a_wave_behind_an_id3_tag(4);

        let location = folder.holding("cut.wav", &cut);
        let path = location.as_path().expect("a local file").to_path_buf();

        let written =
            FileTags::default().write(&location, just(&[edited(TagField::Title, "Slow Water")]));

        assert!(
            matches!(&written, Err(Error::Io { source, .. }) if source.kind() == io::ErrorKind::InvalidData),
            "{written:?}"
        );
        assert_eq!(fs::read(&path).expect("the file"), cut);
        assert_eq!(staged_in(&folder), 0, "the rechunked copy was left behind");
    }

    #[test]
    fn a_wave_changed_after_its_rechunked_copy_is_staged_is_left_as_changed_and_the_copy_discarded()
    {
        let folder = Folder::new();
        let whole = a_wave_behind_an_id3_tag(0);

        let location = folder.holding("slow water.wav", &whole);
        let path = location.as_path().expect("a local file").to_path_buf();
        let staged_when_changed = Rc::new(Cell::new(0));

        crate::faults::once_staged_do({
            let path = path.clone();
            let root = folder.root.clone();
            let seen = Rc::clone(&staged_when_changed);

            move || {
                let mut grown = fs::read(&path).expect("the file");

                grown.push(0xaa);
                fs::write(&path, grown).expect("a file another program changed");
                seen.set(staged_under(&root));
            }
        });

        let written =
            FileTags::default().write(&location, just(&[edited(TagField::Title, "Slow Water")]));
        let mut changed = whole.clone();

        changed.push(0xaa);

        assert!(
            matches!(written, Err(Error::ChangedWhileWritten { .. })),
            "{written:?}"
        );
        assert!(staged_when_changed.get() > 0, "no copy was staged first");
        assert_eq!(fs::read(&path).expect("the file"), changed);
        assert_eq!(staged_in(&folder), 0, "the rechunked copy was left behind");
    }

    #[test]
    #[cfg(unix)]
    fn a_write_back_torn_partway_keeps_a_whole_copy_the_next_write_finishes_over_the_track() {
        let folder = Folder::new();
        let original = four_pages_and_a_tail();

        let location = folder.holding("slow water.bin", &original);
        let path = location.as_path().expect("a local file").to_path_buf();

        fs::hard_link(&path, folder.root.join("also.bin")).expect("a hard link");

        let saving = Staging::over(&path, &folder, with_two_pages_changed);
        let staged = copied_beside(&path, folder_of(&path), &saving).expect("a staged copy");
        let mut tagged = original.clone();

        tagged[0] = 0xff;
        tagged[3 * PAGE] = 0xff;

        crate::faults::laying_fails_after(1);

        let landed = landed_by(
            &staged,
            &path,
            &location,
            &saving,
            settled_refusing_to_shift,
        );
        let torn = fs::read(&path).expect("the track");

        let Err(Error::WrittenBackPartway { whole, .. }) = landed else {
            panic!("a torn write back was not reported: {landed:?}");
        };

        assert!(crate::journal::names_a_cut_short_write(&whole));
        assert!(!staged.path.exists(), "the staged copy was left as well");
        assert!(
            fs::read(&whole)
                .expect("the whole copy")
                .starts_with(&tagged)
        );
        assert_ne!(torn, original);
        assert_ne!(torn, tagged);
        assert_eq!(torn[0], 0xff);
        assert_eq!(torn[3 * PAGE], 7);

        drop(staged);
        mend_what_a_dead_writer_left(&path);

        assert_eq!(fs::read(&path).expect("the track"), tagged);
        assert!(!whole.exists(), "the whole copy was left after the mend");
    }

    const DSD64: u32 = 2_822_400;
    const DSF_BLOCK: usize = 4_096;
    const DSF_BLOCKS: usize = 3;
    const DSF_SOUND_AT: usize = 92;
    const DSF_DATA_CHUNK_AT: usize = 80;
    const DSD_LANES: usize = 2;
    const DSDIFF_SOUND_BYTES: usize = 8_192;
    const DST_FRAMES: u32 = 2;
    const DST_FRAMES_A_SECOND: u16 = 75;
    const DSDIFF_FORM_AT: usize = 16;
    const DSDIFF_CHUNK_HEADER: usize = 12;

    fn sound(bytes: usize) -> Vec<u8> {
        (0..bytes).map(|at| (at * 37 % 251) as u8).collect()
    }

    fn le_u64(bytes: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
    }

    fn be_u64(bytes: &[u8], at: usize) -> u64 {
        u64::from_be_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
    }

    fn dsf() -> Vec<u8> {
        let data = sound(DSD_LANES * DSF_BLOCKS * DSF_BLOCK);
        let samples = (DSF_BLOCKS * DSF_BLOCK * 8) as u64;
        let total = (DSF_SOUND_AT + data.len()) as u64;

        let mut file = b"DSD ".to_vec();

        file.extend_from_slice(&28_u64.to_le_bytes());
        file.extend_from_slice(&total.to_le_bytes());
        file.extend_from_slice(&0_u64.to_le_bytes());
        file.extend_from_slice(b"fmt ");
        file.extend_from_slice(&52_u64.to_le_bytes());
        file.extend_from_slice(&1_u32.to_le_bytes());
        file.extend_from_slice(&0_u32.to_le_bytes());
        file.extend_from_slice(&2_u32.to_le_bytes());
        file.extend_from_slice(&(DSD_LANES as u32).to_le_bytes());
        file.extend_from_slice(&DSD64.to_le_bytes());
        file.extend_from_slice(&1_u32.to_le_bytes());
        file.extend_from_slice(&samples.to_le_bytes());
        file.extend_from_slice(&(DSF_BLOCK as u32).to_le_bytes());
        file.extend_from_slice(&0_u32.to_le_bytes());
        file.extend_from_slice(b"data");
        file.extend_from_slice(&((data.len() + 12) as u64).to_le_bytes());
        file.extend_from_slice(&data);
        file
    }

    fn dsdiff_chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut held = id.to_vec();

        held.extend_from_slice(&(body.len() as u64).to_be_bytes());
        held.extend_from_slice(body);

        if body.len() % 2 == 1 {
            held.push(0);
        }
        held
    }

    fn dsdiff_of(compression: &[u8; 4], chunks: &[Vec<u8>]) -> Vec<u8> {
        let mut named = compression.to_vec();

        named.extend_from_slice(&[0, 0]);

        let mut sound = b"SND ".to_vec();

        sound.extend(dsdiff_chunk(b"FS  ", &DSD64.to_be_bytes()));
        sound.extend(dsdiff_chunk(b"CHNL", b"\x00\x02SLFTSRGT"));
        sound.extend(dsdiff_chunk(b"CMPR", &named));

        let mut form = b"DSD ".to_vec();

        form.extend(dsdiff_chunk(b"FVER", &[1, 5, 0, 0]));
        form.extend(dsdiff_chunk(b"PROP", &sound));

        for chunk in chunks {
            form.extend_from_slice(chunk);
        }
        dsdiff_chunk(b"FRM8", &form)
    }

    fn dsdiff() -> Vec<u8> {
        dsdiff_of(
            b"DSD ",
            &[dsdiff_chunk(b"DSD ", &sound(DSDIFF_SOUND_BYTES))],
        )
    }

    fn dst_dsdiff() -> Vec<u8> {
        let frame_bytes = (DSD64 / u32::from(DST_FRAMES_A_SECOND) / 8) as usize * DSD_LANES;
        let raw = sound(frame_bytes * DST_FRAMES as usize);

        let mut counted = DST_FRAMES.to_be_bytes().to_vec();

        counted.extend_from_slice(&DST_FRAMES_A_SECOND.to_be_bytes());

        let mut packed = dsdiff_chunk(b"FRTE", &counted);

        for frame in raw.chunks(frame_bytes) {
            let mut plain = vec![0_u8];

            plain.extend_from_slice(frame);
            packed.extend(dsdiff_chunk(b"DSTF", &plain));
        }
        dsdiff_of(b"DST ", &[dsdiff_chunk(b"DST ", &packed)])
    }

    fn edited_master(artist: &str, title: &str) -> Vec<u8> {
        let counted = |text: &str| {
            let mut held = (text.len() as u32).to_be_bytes().to_vec();

            held.extend_from_slice(text.as_bytes());
            held
        };

        let mut named = dsdiff_chunk(b"DIAR", &counted(artist));

        named.extend(dsdiff_chunk(b"DITI", &counted(title)));
        dsdiff_chunk(b"DIIN", &named)
    }

    fn dsdiff_chunks(bytes: &[u8]) -> Vec<([u8; 4], usize, usize)> {
        let ends = DSDIFF_CHUNK_HEADER + be_u64(bytes, 4) as usize;
        let mut at = DSDIFF_FORM_AT;
        let mut chunks = Vec::new();

        while at < ends {
            let id: [u8; 4] = bytes[at..at + 4].try_into().expect("an id");
            let size = be_u64(bytes, at + 4) as usize;
            let body = at + DSDIFF_CHUNK_HEADER;

            chunks.push((id, body, size));
            at = body + size + size % 2;
        }

        assert_eq!(at, ends, "a chunk runs past the form");
        chunks
    }

    fn sound_in(bytes: &[u8]) -> &[u8] {
        if bytes.starts_with(b"DSD ") {
            let declared = le_u64(bytes, DSF_DATA_CHUNK_AT + 4) as usize;

            return &bytes[DSF_SOUND_AT..DSF_DATA_CHUNK_AT + declared];
        }

        let (_, body, size) = dsdiff_chunks(bytes)
            .into_iter()
            .find(|(id, ..)| id == b"DSD " || id == b"DST ")
            .expect("a sound chunk");
        &bytes[body..body + size]
    }

    fn assert_headed_as_it_lies(bytes: &[u8]) {
        let length = bytes.len() as u64;

        if bytes.starts_with(b"DSD ") {
            let tag_at = le_u64(bytes, 20);
            let sound_ends = (DSF_DATA_CHUNK_AT as u64) + le_u64(bytes, DSF_DATA_CHUNK_AT + 4);

            assert_eq!(
                le_u64(bytes, 12),
                length,
                "the total size is not the file's"
            );
            assert!(
                tag_at == 0 || tag_at == sound_ends,
                "the tag is not where the sound ends"
            );
            assert!(tag_at == 0 || bytes[tag_at as usize..].starts_with(b"ID3"));

            return;
        }

        assert_eq!(
            be_u64(bytes, 4) + DSDIFF_CHUNK_HEADER as u64,
            length,
            "the form is not the file's length"
        );
        assert!(
            dsdiff_chunks(bytes)
                .iter()
                .filter(|(id, ..)| id == b"ID3 ")
                .count()
                <= 1
        );
    }

    #[test]
    fn every_field_two_artists_and_a_cover_written_into_a_dsd_file_read_back_with_its_sound_whole()
    {
        let folder = Folder::new();
        let tags = FileTags::default();
        let edits = named_and_identified();
        let cover = painted(91);
        let artists = [
            edited(TagField::Artist, "Ada"),
            edited(TagField::Artist, "Grace"),
        ];

        for (name, bytes) in [
            ("slow water.dsf", dsf()),
            ("slow water.dff", dsdiff()),
            ("slow water packed.dff", dst_dsdiff()),
        ] {
            let location = folder.holding(name, &bytes);
            let path = location.as_path().expect("a local file").to_path_buf();

            assert!(tags.writes(&location), "{name} was not offered for writing");

            tags.write(
                &location,
                Writing {
                    picture: Some(&cover),
                    ..just(&edits)
                },
            )
            .expect(name);

            let read = tags.read(&location, Picturing::Copied).expect(name);
            let landed = fs::read(&path).expect(name);

            assert_read_back(&read.tags, &edits, &[]);

            assert_eq!(read.picture.into_copied(), Some(cover.clone()), "{name}");
            assert_eq!(sound_in(&landed), sound_in(&bytes), "{name}");

            assert_headed_as_it_lies(&landed);

            tags.write(&location, just(&artists)).expect(name);

            let again = fs::read(&path).expect(name);
            let read = tags.read(&location, Picturing::Whether).expect(name).tags;

            assert_eq!(read.artist.as_deref(), Some("Ada; Grace"), "{name}");
            assert_eq!(read.title.as_deref(), Some("Slow Water"), "{name}");
            assert_eq!(sound_in(&again), sound_in(&bytes), "{name}");

            assert_headed_as_it_lies(&again);

            assert!(
                opened(&path, &location).is_ok(),
                "lofty could not read {name} back"
            );
        }
    }

    #[test]
    fn a_dsd_files_tag_grows_and_shrinks_where_it_stands_with_its_sound_whole() {
        let folder = Folder::new();
        let tags = FileTags::default();
        let cover = painted(23);
        let longer = "Slow Water ".repeat(300);

        for (name, bytes) in [("echo.dsf", dsf()), ("echo.dff", dsdiff())] {
            let location = folder.holding(name, &bytes);
            let path = location.as_path().expect("a local file").to_path_buf();

            tags.write(&location, just(&[edited(TagField::Title, "Echo")]))
                .expect(name);

            let small = fs::read(&path).expect(name);

            tags.write(
                &location,
                Writing {
                    picture: Some(&cover),
                    ..just(&[edited(TagField::Title, &longer)])
                },
            )
            .expect(name);

            let grown = fs::read(&path).expect(name);
            let read = tags.read(&location, Picturing::Copied).expect(name);

            assert!(grown.len() > small.len(), "{name} did not grow");
            assert_eq!(read.tags.title.as_deref(), Some(longer.trim()), "{name}");
            assert_eq!(read.picture.into_copied(), Some(cover.clone()), "{name}");
            assert_eq!(sound_in(&grown), sound_in(&bytes), "{name}");

            assert_headed_as_it_lies(&grown);

            tags.write(
                &location,
                Writing {
                    unpictured: true,
                    ..just(&[edited(TagField::Title, "Echo")])
                },
            )
            .expect(name);

            let shrunk = fs::read(&path).expect(name);
            let read = tags.read(&location, Picturing::Copied).expect(name);

            assert!(shrunk.len() < grown.len(), "{name} did not shrink");
            assert_eq!(read.tags.title.as_deref(), Some("Echo"), "{name}");
            assert_eq!(read.picture.into_copied(), None, "{name}");
            assert_eq!(sound_in(&shrunk), sound_in(&bytes), "{name}");

            assert_headed_as_it_lies(&shrunk);
        }
    }

    #[test]
    fn a_title_edited_in_a_dsdiff_file_its_edited_master_names_reads_back_as_the_edit() {
        let folder = Folder::new();
        let tags = FileTags::default();
        let bytes = dsdiff_of(
            b"DSD ",
            &[
                edited_master("The Master", "Master Take"),
                dsdiff_chunk(b"DSD ", &sound(DSDIFF_SOUND_BYTES)),
            ],
        );

        let location = folder.holding("master.dff", &bytes);
        let path = location.as_path().expect("a local file").to_path_buf();
        let standing = tags.read(&location, Picturing::Whether).expect("a DSDIFF");

        assert_eq!(standing.tags.title.as_deref(), Some("Master Take"));
        assert_eq!(standing.tags.artist.as_deref(), Some("The Master"));

        tags.write(&location, just(&[edited(TagField::Title, "Slow Water")]))
            .expect("a retitled DSDIFF");

        let retitled = fs::read(&path).expect("the file");
        let read = tags.read(&location, Picturing::Whether).expect("a DSDIFF");

        assert_eq!(read.tags.title.as_deref(), Some("Slow Water"));
        assert_eq!(read.tags.artist.as_deref(), Some("The Master"));
        assert_eq!(sound_in(&retitled), sound_in(&bytes));

        assert_headed_as_it_lies(&retitled);

        tags.write(
            &location,
            Writing {
                taken: &[TagField::Title],
                ..just(&[])
            },
        )
        .expect("a DSDIFF whose title was taken away");

        let untitled = fs::read(&path).expect("the file");
        let read = tags.read(&location, Picturing::Whether).expect("a DSDIFF");

        assert_eq!(read.tags.title, None);
        assert_eq!(read.tags.artist.as_deref(), Some("The Master"));
        assert_eq!(sound_in(&untitled), sound_in(&bytes));

        assert_headed_as_it_lies(&untitled);

        assert!(opened(&path, &location).is_ok());
    }

    #[test]
    fn a_dsd_file_whose_header_would_put_its_tag_inside_what_it_holds_is_refused_and_left_whole() {
        let folder = Folder::new();
        let tags = FileTags::default();

        let mut short_of_its_sound = dsf();

        short_of_its_sound[12..20].copy_from_slice(&200_u64.to_le_bytes());

        let mut pointing_into_its_sound = dsf();

        let length = pointing_into_its_sound.len() as u64;

        pointing_into_its_sound[20..28].copy_from_slice(&(length / 2).to_le_bytes());

        let mut overrun = dsdiff_of(
            b"DSD ",
            &[
                dsdiff_chunk(b"DSD ", &sound(DSDIFF_SOUND_BYTES)),
                dsdiff_chunk(b"MANF", &[7; 100]),
            ],
        );

        let shortened = be_u64(&overrun, 4) - 50;

        overrun[4..12].copy_from_slice(&shortened.to_be_bytes());

        for (name, bytes) in [
            ("short.dsf", short_of_its_sound),
            ("pointing.dsf", pointing_into_its_sound),
            ("overrun.dff", overrun),
        ] {
            let location = folder.holding(name, &bytes);

            let refused = tags.write(&location, just(&[edited(TagField::Title, "Slow Water")]));

            assert!(
                matches!(refused, Err(Error::TagWouldLandInside { .. })),
                "{name}: {refused:?}"
            );
            assert_eq!(
                fs::read(location.as_path().expect("a local file")).expect(name),
                bytes,
                "{name}"
            );
        }

        assert_eq!(staged_in(&folder), 0, "a copy was left behind");
    }

    #[test]
    fn a_picture_that_would_grow_a_dsd_files_tag_past_what_it_is_read_at_is_refused_before_anything_is_staged()
     {
        let folder = Folder::new();
        let picture = CoverArt {
            format: ImageFormat::Png,
            bytes: vec![0; usize::try_from(MAX_ID3_CHUNK_BYTES).expect("a picture held in memory")],
        };

        for (name, bytes) in [("slow water.dsf", dsf()), ("slow water.dff", dsdiff())] {
            let location = folder.holding(name, &bytes);

            let written = FileTags::default().write(&location, only(&picture));

            assert!(
                matches!(written, Err(Error::Id3ChunkTooLarge { .. })),
                "{name}: {written:?}"
            );
            assert!(
                fs::read(location.as_path().expect("a local file")).expect(name) == bytes,
                "{name} was changed"
            );
        }

        assert_eq!(staged_in(&folder), 0, "a copy was left behind");
    }

    fn pages_changed(stood: &[u8], landed: &[u8]) -> Vec<(u64, Vec<u8>, Vec<u8>)> {
        let pages = stood.len().max(landed.len()).div_ceil(PAGE);

        (0..pages)
            .filter_map(|page| {
                let start = page * PAGE;
                let before =
                    stood[start.min(stood.len())..(start + PAGE).min(stood.len())].to_vec();
                let after =
                    landed[start.min(landed.len())..(start + PAGE).min(landed.len())].to_vec();

                (before != after).then_some((start as u64, before, after))
            })
            .collect()
    }

    #[test]
    fn a_dsd_write_cut_short_where_it_stands_is_rolled_back_by_its_undo_to_the_bytes_it_had() {
        let tags = FileTags::default();
        let edits = [
            edited(TagField::Title, "Slow Water"),
            edited(TagField::Artist, "Example Band"),
        ];

        for (name, bytes) in [("torn.dsf", dsf()), ("torn.dff", dsdiff())] {
            let elsewhere = Folder::new();
            let reference = elsewhere.holding(name, &bytes);

            tags.write(&reference, just(&edits)).expect(name);

            let tagged =
                fs::read(reference.as_path().expect("a local file")).expect("the tagged file");

            let folder = Folder::new();
            let location = folder.holding(name, &bytes);
            let path = location.as_path().expect("a local file").to_path_buf();
            let pages = pages_changed(&bytes, &tagged);
            let changes: Vec<Change<'_>> = pages
                .iter()
                .map(|(start, before, after)| Change {
                    start: *start,
                    before: before.clone(),
                    after,
                })
                .collect();

            assert!(changes.len() > 1, "{name} changed in one page alone");

            let undo = Undo::kept_beside(&path, bytes.len() as u64, tagged.len() as u64, &changes)
                .expect("an undo kept beside the track");

            OpenOptions::new()
                .write(true)
                .open(&path)
                .and_then(|track| track.write_all_at(changes[0].after, changes[0].start))
                .expect("the first page laid");
            drop(undo);

            let journals = staged_beside(&folder)
                .into_iter()
                .filter(|left| *left != path)
                .collect::<Vec<_>>();

            assert_eq!(journals.len(), 1, "{name}: {journals:?}");
            assert_ne!(fs::read(&path).expect(name), bytes, "{name} was not torn");

            left_long_ago(&journals[0]);
            mend_what_a_dead_writer_left(&path);

            assert_eq!(
                fs::read(&path).expect(name),
                bytes,
                "{name} was not rolled back"
            );
            assert!(!journals[0].exists(), "the undo of {name} was left");

            tags.write(&location, just(&edits)).expect(name);

            let read = tags.read(&location, Picturing::Whether).expect(name).tags;

            assert_eq!(read.title.as_deref(), Some("Slow Water"), "{name}");
            assert_eq!(read.artist.as_deref(), Some("Example Band"), "{name}");
            assert_eq!(fs::read(&path).expect(name).len(), tagged.len(), "{name}");
        }
    }
}
