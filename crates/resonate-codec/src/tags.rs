use std::{fmt, io::Cursor, str, sync::Arc};

use resonate_core::{Decibels, MediaLocation};
use symphonia::{
    core::{
        formats::FormatReader,
        io::{MediaSourceStream, MediaSourceStreamOptions},
        meta::{
            Metadata, MetadataOptions, MetadataReader as _, MetadataRevision, RawValue,
            StandardTag, Tag,
        },
    },
    default::meta::Id3v2Reader,
};

use crate::{Pictured, Picturing, Result, mpa::FrameClock, prescan::Prescan, riff::InfoTag, sylt};

const SEGMENT_TITLE: &str = "SEGMENT@TITLE";
const CUE_SHEET: &str = "CUESHEET";
const UNIQUE_FILE_IDENTIFIER: &str = "UFID";
const MUSICIAN_CREDITS: &str = "TMCL";
const IDENTIFIER_OWNER: &str = "OWNER";
const COMMENT_DESCRIPTION: &str = "SHORT_DESCRIPTION";
const USER_TEXT_DESCRIPTION: &str = "DESCRIPTION";
const ITUNES_DESCRIPTIONS_BEGIN: &str = "itun";
const ITUNES_GAPLESS_NOTE: &str = "iTunSMPB";
pub(crate) const ITUNES_SOUND_CHECK: &str = "iTunNORM";
const SOUND_CHECK_FIELDS: usize = 10;
const SOUND_CHECK_UNITY: f32 = 1_000.0;
const SOUND_CHECK_PEAK_FULL_SCALE: f32 = 32_768.0;
const LEFT_GAIN: usize = 0;
const RIGHT_GAIN: usize = 1;
const LEFT_PEAK: usize = 6;
const RIGHT_PEAK: usize = 7;
const REPLAY_GAIN_REFERENCE_DB: f32 = 89.0;
const LUFS_BELOW_THE_REFERENCE_DB: f32 = 107.0;
const PLAUSIBLE_REFERENCE_DB: std::ops::RangeInclusive<f32> = 60.0..=120.0;
const PLAUSIBLE_GAIN_DB: std::ops::RangeInclusive<f32> = -64.0..=64.0;
const MUSICBRAINZ_OWNER: &str = "http://musicbrainz.org";
const R128_TRACK_GAIN: &str = "R128_TRACK_GAIN";
const KEY_NAMES: [&str; 3] = ["INITIALKEY", "INITIAL_KEY", "KEY"];
const R128_ALBUM_GAIN: &str = "R128_ALBUM_GAIN";
const R128_STEPS_PER_DB: f32 = 256.0;
const R128_BELOW_REPLAY_GAIN_DB: f32 = 5.0;
pub const LISTED_APART_BY: &str = "; ";

const VORBIS_COMMENT_ONLY: [&str; 32] = [
    "ALBUM",
    "ALBUMARTIST",
    "ALBUM_ARTIST",
    "ALBUM ARTIST",
    "TRACKNUMBER",
    "TRACKTOTAL",
    "TOTALTRACKS",
    "DISCNUMBER",
    "DISCTOTAL",
    "TOTALDISCS",
    "ORIGINALDATE",
    "ORIGINAL_DATE",
    "COMPILATION",
    "ORGANIZATION",
    "CONTENTGROUP",
    "MIXARTIST",
    "UNSYNCEDLYRICS",
    "UNSYNCED LYRICS",
    "MUSICBRAINZ_TRACKID",
    "MUSICBRAINZ_ALBUMID",
    "MUSICBRAINZ_ARTISTID",
    "MUSICBRAINZ_ALBUMARTISTID",
    "MUSICBRAINZ_RELEASEGROUPID",
    "MUSICBRAINZ_RELEASETRACKID",
    "REPLAYGAIN_TRACK_GAIN",
    "REPLAYGAIN_TRACK_PEAK",
    "REPLAYGAIN_ALBUM_GAIN",
    "REPLAYGAIN_ALBUM_PEAK",
    "ARTISTSORT",
    "ALBUMARTISTSORT",
    "TITLESORT",
    "ALBUMSORT",
];

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct TagName(Box<str>);

impl TagName {
    pub fn new(name: impl Into<Box<str>>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TagName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TagValue {
    Text(String),
    List(Vec<String>),
    Signed(i64),
    Unsigned(u64),
    Float(f64),
    Boolean(bool),
    Flag,
    Binary { bytes: usize },
    Unrepresentable,
}

impl fmt::Display for TagValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(value) => f.write_str(value),
            Self::List(values) => f.write_str(&values.join("; ")),
            Self::Signed(value) => write!(f, "{value}"),
            Self::Unsigned(value) => write!(f, "{value}"),
            Self::Float(value) => write!(f, "{value}"),
            Self::Boolean(value) => write!(f, "{value}"),
            Self::Flag => f.write_str("set"),
            Self::Binary { bytes } => write!(f, "<{bytes} bytes>"),
            Self::Unrepresentable => f.write_str("<unrepresentable>"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawTag {
    pub name: TagName,
    pub value: TagValue,
    pub fields: Vec<(TagName, TagValue)>,
}

impl RawTag {
    pub fn qualified_name(&self) -> String {
        let Some((_, discriminator)) = self.fields.first() else {
            return self.name.to_string();
        };
        format!("{}:{discriminator}", self.name)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplayGain {
    pub track_gain: Option<Decibels>,
    pub track_peak: Option<f32>,
    pub album_gain: Option<Decibels>,
    pub album_peak: Option<f32>,
}

impl ReplayGain {
    pub const fn names_a_gain(&self) -> bool {
        self.track_gain.is_some() || self.album_gain.is_some()
    }

    fn raised_by(self, by: f32) -> Self {
        let raised = |gain: Option<Decibels>| {
            gain.and_then(|gain| Decibels::new(gain.get() + by).ok())
                .or(gain)
        };
        Self {
            track_gain: raised(self.track_gain),
            album_gain: raised(self.album_gain),
            ..self
        }
    }

    fn beneath(self, declared: Self) -> Self {
        Self {
            track_peak: self.track_peak.or(declared.track_peak),
            album_peak: self.album_peak.or(declared.album_peak),
            ..self
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credits {
    pub composer: Option<String>,
    pub conductor: Option<String>,
    pub lyricist: Option<String>,
    pub performer: Option<String>,
    pub remixer: Option<String>,
    pub engineer: Option<String>,
    pub producer: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TagSet {
    pub explicit: Option<bool>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub artist_sort: Option<String>,
    pub album_artist_sort: Option<String>,
    pub title_sort: Option<String>,
    pub album_sort: Option<String>,
    pub track_number: Option<u32>,
    pub track_total: Option<u32>,
    pub disc_number: Option<u32>,
    pub disc_total: Option<u32>,
    pub date: Option<String>,
    pub genre: Option<String>,
    pub grouping: Option<String>,
    pub collection: Option<String>,
    pub edition: Option<String>,
    pub label: Option<String>,
    pub isrc: Option<String>,
    pub beats_per_minute: Option<u32>,
    pub initial_key: Option<String>,
    pub copyright: Option<String>,
    pub encoder: Option<String>,
    pub comment: Option<String>,
    pub musicbrainz_track_id: Option<String>,
    pub musicbrainz_album_id: Option<String>,
    pub musicbrainz_artist_id: Option<String>,
    pub musicbrainz_album_artist_id: Option<String>,
    pub musicbrainz_release_group_id: Option<String>,
    pub musicbrainz_release_track_id: Option<String>,
    pub barcode: Option<String>,
    pub catalog_number: Option<String>,
    pub compilation: bool,
    pub lyrics: Option<String>,
    pub credits: Credits,
    pub replay_gain: ReplayGain,
    pub replay_gain_reference: Option<Decibels>,
    pub sound_check: ReplayGain,
    pub encoder_gain: ReplayGain,
}

impl TagSet {
    pub fn heard_gain(&self) -> ReplayGain {
        let declared = self.replay_gain;

        if declared.names_a_gain() {
            let toward_ours = self
                .replay_gain_reference
                .map_or(0.0, |reference| REPLAY_GAIN_REFERENCE_DB - reference.get());

            return declared.raised_by(toward_ours);
        }
        [self.sound_check, self.encoder_gain]
            .into_iter()
            .find(ReplayGain::names_a_gain)
            .map_or(declared, |fallback| fallback.beneath(declared))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tagged {
    pub tags: TagSet,
    pub picture: Pictured,
}

pub trait TagSource: Send + Sync {
    fn read(&self, location: &MediaLocation, picturing: Picturing) -> Result<Tagged>;
}

pub(crate) struct Revisions(Vec<Revision>);

struct Revision {
    media: Vec<Tag>,
    per_track: Vec<TrackTags>,
}

struct TrackTags {
    track: u64,
    tags: Vec<Tag>,
}

impl Revisions {
    pub(crate) fn read(reader: &mut dyn FormatReader, chunk: Option<&MetadataRevision>) -> Self {
        let mut held = Self::of(reader.metadata());

        held.0.extend(chunk.map(Revision::of));
        held
    }

    fn of(mut metadata: Metadata<'_>) -> Self {
        let mut held = Vec::new();

        while let Some(earlier) = metadata.pop() {
            held.push(Revision::taken(earlier));
        }

        held.extend(metadata.current().map(Revision::of));
        Self(held)
    }

    fn sets(&self, track: u32) -> impl Iterator<Item = Vec<&Tag>> {
        self.0.iter().map(move |revision| revision.tags(track))
    }
}

impl Revision {
    fn taken(revision: MetadataRevision) -> Self {
        Self {
            media: revision.media.tags,
            per_track: revision
                .per_track
                .into_iter()
                .map(|per_track| TrackTags {
                    track: per_track.track_id,
                    tags: per_track.metadata.tags,
                })
                .collect(),
        }
    }

    fn of(revision: &MetadataRevision) -> Self {
        Self {
            media: revision.media.tags.clone(),
            per_track: revision
                .per_track
                .iter()
                .map(|per_track| TrackTags {
                    track: per_track.track_id,
                    tags: per_track.metadata.tags.clone(),
                })
                .collect(),
        }
    }

    fn tags(&self, track: u32) -> Vec<&Tag> {
        self.media
            .iter()
            .chain(
                self.per_track
                    .iter()
                    .filter(|per_track| per_track.track == u64::from(track))
                    .flat_map(|per_track| per_track.tags.iter()),
            )
            .collect()
    }
}

pub(crate) fn read_id3_chunk(bytes: Vec<u8>) -> Option<MetadataRevision> {
    let stream = MediaSourceStream::new(
        Box::new(Cursor::new(bytes)),
        MediaSourceStreamOptions::default(),
    );
    Id3v2Reader::try_new(stream, MetadataOptions::default())
        .and_then(|mut reader| reader.read_all())
        .map(|read| read.revision)
        .inspect_err(|source| tracing::debug!(%source, "an ID3 chunk could not be read"))
        .ok()
}

pub(crate) fn read_raw(revisions: &Revisions, track: u32, prescan: &Prescan) -> Vec<RawTag> {
    let mut raw: Vec<RawTag> = prescan
        .riff
        .info
        .iter()
        .map(|entry| RawTag {
            name: entry.name.clone(),
            value: TagValue::Text(entry.value.clone()),
            fields: Vec::new(),
        })
        .chain(prescan.segment.title.iter().map(|title| RawTag {
            name: TagName::new(SEGMENT_TITLE),
            value: TagValue::Text(title.clone()),
            fields: Vec::new(),
        }))
        .collect();

    for set in revisions.sets(track) {
        collect(&set, &mut raw);
    }
    raw
}

pub(crate) fn read_cue_sheet(revisions: &Revisions, track: u32) -> Option<String> {
    let mut newest = None;

    for set in revisions.sets(track) {
        for tag in set {
            if !tag.raw.key.as_str().eq_ignore_ascii_case(CUE_SHEET) {
                continue;
            }

            if let RawValue::String(text) = &tag.raw.value {
                newest = Some(text.to_string());
            }
        }
    }
    newest
}

pub(crate) fn itunes_gapless_note(revisions: &Revisions, track: u32) -> Option<String> {
    let mut newest = None;

    for set in revisions.sets(track) {
        for tag in set {
            if !described_as(tag, ITUNES_GAPLESS_NOTE) {
                continue;
            }

            if let RawValue::String(text) = &tag.raw.value {
                newest = Some(text.to_string());
            }
        }
    }
    newest
}

fn content_advisory(tag: &Tag) -> Option<Option<bool>> {
    let key = ["itunesadvisory", "itunesadvistory", "rtng", "explicit"]
        .into_iter()
        .find(|key| {
            tag.raw.key.eq_ignore_ascii_case(key)
                || (tag.raw.key.eq_ignore_ascii_case("TXXX")
                    && tag.raw.sub_fields.iter().flat_map(|fields| fields.iter()).any(|field| {
                        field.field.eq_ignore_ascii_case(USER_TEXT_DESCRIPTION)
                            && matches!(&field.value, RawValue::String(value) if value.trim().eq_ignore_ascii_case(key))
                    }))
        })?;
    let value = tag.raw.value.to_string();
    let value = value.trim().to_ascii_lowercase();
    match key {
        "itunesadvisory" | "itunesadvistory" | "rtng" => match value.as_str() {
            "1" | "4" => Some(Some(true)),
            "2" => Some(Some(false)),
            "0" => Some(None),
            _ => None,
        },
        "explicit" => match value.as_str() {
            "1" | "true" | "yes" | "explicit" => Some(Some(true)),
            "0" | "false" | "no" => Some(None),
            _ => None,
        },
        _ => None,
    }
}

fn described_as(tag: &Tag, description: &str) -> bool {
    tag.raw
        .sub_fields
        .iter()
        .flat_map(|fields| fields.iter())
        .filter(|field| field.field.eq_ignore_ascii_case(COMMENT_DESCRIPTION))
        .any(|field| match &field.value {
            RawValue::String(described) => described.trim().eq_ignore_ascii_case(description),
            _ => false,
        })
}

fn collect(tags: &[&Tag], into: &mut Vec<RawTag>) {
    into.extend(tags.iter().map(|tag| {
        RawTag {
            name: TagName::new(tag.raw.key.as_str()),
            value: value_of(&tag.raw.value),
            fields: tag
                .raw
                .sub_fields
                .iter()
                .flat_map(|fields| fields.iter())
                .map(|field| (TagName::new(field.field.as_str()), value_of(&field.value)))
                .collect(),
        }
    }));
}

fn value_of(value: &RawValue) -> TagValue {
    match value {
        RawValue::Binary(bytes) => TagValue::Binary { bytes: bytes.len() },
        RawValue::Boolean(value) => TagValue::Boolean(*value),
        RawValue::Flag => TagValue::Flag,
        RawValue::Float(value) => TagValue::Float(*value),
        RawValue::SignedInt(value) => TagValue::Signed(*value),
        RawValue::String(value) => TagValue::Text(value.to_string()),
        RawValue::StringList(values) => TagValue::List(values.to_vec()),
        RawValue::UnsignedInt(value) => TagValue::Unsigned(*value),
        _ => TagValue::Unrepresentable,
    }
}

pub(crate) fn from_revision(revision: &MetadataRevision) -> TagSet {
    let held = Revision::of(revision);
    let mut builder = Builder::default();

    builder.absorb(&held.media.iter().collect::<Vec<_>>());
    builder.finish()
}

pub(crate) fn read(
    revisions: &Revisions,
    track: u32,
    prescan: &Prescan,
    segment_title_names_the_track: bool,
    mpeg: Option<FrameClock>,
) -> TagSet {
    let mut builder = Builder {
        mpeg,
        ..Builder::default()
    };

    builder.absorb_info(&prescan.riff.info);

    for set in revisions.sets(track) {
        builder.absorb(&set);
    }

    let mut tags = builder.finish();

    if segment_title_names_the_track {
        tags.title = tags.title.or_else(|| prescan.segment.title.clone());
    }

    if !tags.sound_check.names_a_gain()
        && let Some(checked) = prescan.boxes.sound_check.as_deref().and_then(sound_check)
    {
        tags.sound_check = checked;
    }

    tags.encoder_gain = prescan.encoder_gain;
    tags
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DayAndMonth {
    day: u8,
    month: u8,
}

impl DayAndMonth {
    fn read(text: &str) -> Option<Self> {
        let text = text.trim();

        if text.len() != 4 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }

        let day: u8 = text[..2].parse().ok()?;
        let month: u8 = text[2..].parse().ok()?;
        ((1..=31).contains(&day) && (1..=12).contains(&month)).then_some(Self { day, month })
    }

    fn in_the_year(self, year: &str) -> String {
        format!("{year}-{:02}-{:02}", self.month, self.day)
    }
}

enum Id3DatePart {
    DayAndMonth(DayAndMonth),
    Clock,
}

impl Id3DatePart {
    const DAY_AND_MONTH: [&str; 2] = ["TDAT", "TDA"];
    const CLOCK: [&str; 2] = ["TIME", "TIM"];

    fn of(tag: &Tag) -> Option<Self> {
        let key = tag.raw.key.as_str();

        if Self::CLOCK.contains(&key) {
            return Some(Self::Clock);
        }

        if !Self::DAY_AND_MONTH.contains(&key) {
            return None;
        }

        let RawValue::String(text) = &tag.raw.value else {
            return Some(Self::Clock);
        };
        Some(DayAndMonth::read(text).map_or(Self::Clock, Self::DayAndMonth))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum DateRank {
    RecordingDate,
    RecordingTime,
    RecordingYear,
    ReleaseDate,
    ReleaseTime,
    ReleaseYear,
    OriginalReleaseDate,
}

#[derive(Default)]
struct Builder {
    tags: TagSet,
    date: Option<(DateRank, String)>,
    day_and_month: Option<DayAndMonth>,
    synced_lyrics: Option<String>,
    synced_in_this_revision: bool,
    mpeg: Option<FrameClock>,
    listed_in_this_revision: u16,
}

#[derive(Clone, Copy)]
enum Listed {
    Artist,
    AlbumArtist,
    Genre,
    Composer,
    Conductor,
    Lyricist,
    Performer,
    Remixer,
    Engineer,
    Producer,
}

impl Listed {
    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

impl Builder {
    fn absorb_info(&mut self, info: &[InfoTag]) {
        self.listed_in_this_revision = 0;

        for entry in info {
            if let Some(std) = standard_info(entry.name.as_str(), &entry.value) {
                self.absorb_one(&std);
            }

            if let Some(total) = info_total(entry.name.as_str(), &entry.value) {
                self.absorb_one(&total);
            }
        }
    }

    fn absorb(&mut self, tags: &[&Tag]) {
        self.listed_in_this_revision = 0;
        self.synced_in_this_revision = false;

        let naming = Naming::of(tags);

        for tag in tags {
            if let Some(explicit) = content_advisory(tag) {
                self.tags.explicit = explicit;
            }

            match Id3DatePart::of(tag) {
                Some(Id3DatePart::DayAndMonth(day)) => {
                    self.day_and_month = Some(day);
                    continue;
                }

                Some(Id3DatePart::Clock) => continue,
                None => {}
            }

            if is_an_itunes_note(tag) {
                if described_as(tag, ITUNES_SOUND_CHECK)
                    && let RawValue::String(text) = &tag.raw.value
                    && let Some(checked) = sound_check(text)
                {
                    self.tags.sound_check = checked;
                }

                continue;
            }

            for std in id3_list(tag) {
                self.absorb_one(&std);
            }

            if let Some(std) = naming
                .standard(tag)
                .or_else(|| musicbrainz_identifier(tag))
                .or_else(|| loudness_gain(tag))
                .or_else(|| initial_key(tag))
            {
                self.absorb_one(&std);
            }

            if let Some(total) = naming.total_beside(tag) {
                self.absorb_one(&total);
            }

            if let Some(sheet) = synchronised_lyrics(tag, self.mpeg) {
                if self.synced_in_this_revision {
                    tracing::debug!("a second timed-lyrics frame in one tag is passed over");
                } else {
                    self.synced_lyrics = Some(sheet);
                    self.synced_in_this_revision = true;
                }
            }
        }
    }

    fn absorb_one(&mut self, tag: &StandardTag) {
        use StandardTag as T;

        match tag {
            T::ContentAdvisory(value) => {
                use symphonia::core::meta::ContentAdvisory;

                self.tags.explicit = match value {
                    ContentAdvisory::Explicit => Some(true),
                    ContentAdvisory::Censored => Some(false),
                    ContentAdvisory::None => None,
                };
            }

            T::TrackTitle(value) => given(&mut self.tags.title, value),
            T::Artist(value) => self.listed(Listed::Artist, value),
            T::Album(value) => given(&mut self.tags.album, value),
            T::AlbumArtist(value) => self.listed(Listed::AlbumArtist, value),
            T::SortArtist(value) => given(&mut self.tags.artist_sort, value),
            T::SortAlbumArtist(value) => given(&mut self.tags.album_artist_sort, value),
            T::SortTrackTitle(value) => given(&mut self.tags.title_sort, value),
            T::SortAlbum(value) => given(&mut self.tags.album_sort, value),
            T::Genre(value) => self.listed(Listed::Genre, value),
            T::Grouping(value) => given(&mut self.tags.grouping, value),
            T::CollectionTitle(value) => given(&mut self.tags.collection, value),
            T::EditionTitle(value) => given(&mut self.tags.edition, value),
            T::Label(value) => given(&mut self.tags.label, value),
            T::IdentIsrc(value) => given(&mut self.tags.isrc, value),
            T::Copyright(value) => given(&mut self.tags.copyright, value),
            T::Encoder(value) => given(&mut self.tags.encoder, value),
            T::Comment(value) => given(&mut self.tags.comment, value),

            T::Composer(value) => self.listed(Listed::Composer, value),
            T::Conductor(value) => self.listed(Listed::Conductor, value),
            T::Lyricist(value) | T::Writer(value) => self.listed(Listed::Lyricist, value),
            T::Performer(value) => self.listed(Listed::Performer, value),
            T::Remixer(value) => self.listed(Listed::Remixer, value),
            T::Engineer(value) => self.listed(Listed::Engineer, value),
            T::Producer(value) => self.listed(Listed::Producer, value),

            T::Bpm(value) => parsed(&mut self.tags.beats_per_minute, count(*value)),
            T::InitialKey(value) => given(&mut self.tags.initial_key, value),
            T::TrackNumber(value) => parsed(&mut self.tags.track_number, count(*value)),
            T::TrackTotal(value) => parsed(&mut self.tags.track_total, count(*value)),
            T::DiscNumber(value) => parsed(&mut self.tags.disc_number, count(*value)),
            T::DiscTotal(value) => parsed(&mut self.tags.disc_total, count(*value)),

            T::MusicBrainzTrackId(value) | T::MusicBrainzRecordingId(value) => {
                given(&mut self.tags.musicbrainz_track_id, value);
            }

            T::MusicBrainzAlbumId(value) => {
                given(&mut self.tags.musicbrainz_album_id, value);
            }

            T::MusicBrainzArtistId(value) => {
                given(&mut self.tags.musicbrainz_artist_id, value);
            }

            T::MusicBrainzAlbumArtistId(value) => {
                given(&mut self.tags.musicbrainz_album_artist_id, value);
            }

            T::MusicBrainzReleaseGroupId(value) => {
                given(&mut self.tags.musicbrainz_release_group_id, value);
            }

            T::MusicBrainzReleaseTrackId(value) => {
                given(&mut self.tags.musicbrainz_release_track_id, value);
            }

            T::IdentBarcode(value) => given(&mut self.tags.barcode, value),
            T::IdentCatalogNumber(value) => given(&mut self.tags.catalog_number, value),
            T::CompilationFlag(value) => self.tags.compilation = *value,
            T::Lyrics(value) => given(&mut self.tags.lyrics, value),

            T::RecordingDate(value) => self.date(DateRank::RecordingDate, value),
            T::RecordingTime(value) => self.date(DateRank::RecordingTime, value),
            T::RecordingYear(value) => self.date(DateRank::RecordingYear, &value.to_string()),
            T::ReleaseDate(value) => self.date(DateRank::ReleaseDate, value),
            T::ReleaseTime(value) => self.date(DateRank::ReleaseTime, value),
            T::ReleaseYear(value) => self.date(DateRank::ReleaseYear, &value.to_string()),
            T::OriginalReleaseDate(value) => self.date(DateRank::OriginalReleaseDate, value),

            T::ReplayGainTrackGain(value) => {
                parsed(&mut self.tags.replay_gain.track_gain, decibels(value));
            }

            T::ReplayGainAlbumGain(value) => {
                parsed(&mut self.tags.replay_gain.album_gain, decibels(value));
            }

            T::ReplayGainTrackPeak(value) => {
                parsed(&mut self.tags.replay_gain.track_peak, peak(value));
            }

            T::ReplayGainAlbumPeak(value) => {
                parsed(&mut self.tags.replay_gain.album_peak, peak(value));
            }

            T::ReplayGainReferenceLoudness(value) => {
                parsed(
                    &mut self.tags.replay_gain_reference,
                    reference_loudness(value),
                );
            }

            _ => {}
        }
    }

    fn listed(&mut self, which: Listed, value: &str) {
        let value = value.trim();

        if value.is_empty() {
            return;
        }

        let first_here = self.listed_in_this_revision & which.bit() == 0;

        self.listed_in_this_revision |= which.bit();

        let credits = &mut self.tags.credits;
        let slot = match which {
            Listed::Artist => &mut self.tags.artist,
            Listed::AlbumArtist => &mut self.tags.album_artist,
            Listed::Genre => &mut self.tags.genre,
            Listed::Composer => &mut credits.composer,
            Listed::Conductor => &mut credits.conductor,
            Listed::Lyricist => &mut credits.lyricist,
            Listed::Performer => &mut credits.performer,
            Listed::Remixer => &mut credits.remixer,
            Listed::Engineer => &mut credits.engineer,
            Listed::Producer => &mut credits.producer,
        };
        match slot {
            Some(held) if !first_here => {
                if !held.split(LISTED_APART_BY).any(|named| named == value) {
                    held.push_str(LISTED_APART_BY);
                    held.push_str(value);
                }
            }

            _ => *slot = Some(value.to_owned()),
        }
    }

    fn date(&mut self, rank: DateRank, value: &str) {
        let value = value.trim();

        if value.is_empty() {
            return;
        }
        match &self.date {
            Some((held, _)) if *held < rank => {}
            _ => self.date = Some((rank, value.to_owned())),
        }
    }

    fn finish(mut self) -> TagSet {
        self.tags.date = self.date.map(|(rank, value)| match self.day_and_month {
            Some(day) if rank == DateRank::RecordingYear => day.in_the_year(&value),
            _ => value,
        });

        if let Some(sheet) = self.synced_lyrics {
            self.tags.lyrics = Some(sheet);
        }
        self.tags
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Naming {
    Container,
    VorbisComment,
}

impl Naming {
    fn of(tags: &[&Tag]) -> Self {
        let vorbis = tags
            .iter()
            .any(|tag| is_vorbis_comment_only(scoped_name(tag.raw.key.as_str())));

        if vorbis {
            Self::VorbisComment
        } else {
            Self::Container
        }
    }

    fn standard(self, tag: &Tag) -> Option<StandardTag> {
        let name = scoped_name(tag.raw.key.as_str());

        match (self, tag.std.as_ref()) {
            (Self::VorbisComment, Some(std)) => Some(as_vorbis_comment(std, name)),
            (Self::Container, Some(std)) => Some(std.clone()),
            (Self::VorbisComment, None) => vorbis_comment(name, &tag.raw.value),
            (Self::Container, None) => None,
        }
    }

    fn total_beside(self, tag: &Tag) -> Option<StandardTag> {
        let (Self::VorbisComment, None, RawValue::String(value)) =
            (self, tag.std.as_ref(), &tag.raw.value)
        else {
            return None;
        };
        let total = total_after_the_slash(value)?;
        match Uppercased::of(scoped_name(tag.raw.key.as_str()))?.as_str() {
            "TRACK" | "TRACKNUMBER" | "PART_NUMBER" => Some(StandardTag::TrackTotal(total)),
            "DISC" | "DISCNUMBER" => Some(StandardTag::DiscTotal(total)),
            _ => None,
        }
    }
}

fn id3_list(tag: &Tag) -> Vec<StandardTag> {
    let (None, RawValue::StringList(values)) = (&tag.std, &tag.raw.value) else {
        return Vec::new();
    };

    if tag.raw.key.as_str() == MUSICIAN_CREDITS {
        return values
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|[_, name]| !name.trim().is_empty())
            .map(|[_, name]| StandardTag::Performer(Arc::new(name.clone())))
            .collect();
    }

    let listed: fn(Arc<String>) -> StandardTag = match tag.raw.key.as_str() {
        "TPE1" => StandardTag::Artist,
        "TPE2" => StandardTag::AlbumArtist,
        "TCON" => StandardTag::Genre,
        "TCOM" => StandardTag::Composer,
        "TPE3" => StandardTag::Conductor,
        "TEXT" => StandardTag::Lyricist,
        "TPE4" => StandardTag::Remixer,
        _ => return Vec::new(),
    };
    values
        .iter()
        .map(|value| listed(Arc::new(value.clone())))
        .collect()
}

fn musicbrainz_identifier(tag: &Tag) -> Option<StandardTag> {
    if !tag
        .raw
        .key
        .as_str()
        .eq_ignore_ascii_case(UNIQUE_FILE_IDENTIFIER)
        || !owned_by_musicbrainz(tag)
    {
        return None;
    }

    let RawValue::Binary(identifier) = &tag.raw.value else {
        return None;
    };
    let recording = str::from_utf8(identifier).ok()?.trim();

    if recording.is_empty() {
        return None;
    }

    Some(StandardTag::MusicBrainzRecordingId(Arc::new(
        recording.to_owned(),
    )))
}

fn synchronised_lyrics(tag: &Tag, mpeg: Option<FrameClock>) -> Option<String> {
    let name = scoped_name(tag.raw.key.as_str());

    if !sylt::FRAME_IDS
        .iter()
        .any(|id| id.eq_ignore_ascii_case(name))
    {
        return None;
    }

    let RawValue::Binary(frame) = &tag.raw.value else {
        return None;
    };
    sylt::as_lrc(frame, mpeg)
}

fn initial_key(tag: &Tag) -> Option<StandardTag> {
    let (None, RawValue::String(value)) = (&tag.std, &tag.raw.value) else {
        return None;
    };
    let name = scoped_name(tag.raw.key.as_str());

    KEY_NAMES
        .iter()
        .any(|known| known.eq_ignore_ascii_case(name))
        .then(|| StandardTag::InitialKey(value.clone()))
}

fn loudness_gain(tag: &Tag) -> Option<StandardTag> {
    let name = scoped_name(tag.raw.key.as_str());
    let album = name.eq_ignore_ascii_case(R128_ALBUM_GAIN);

    if !album && !name.eq_ignore_ascii_case(R128_TRACK_GAIN) {
        return None;
    }

    let RawValue::String(value) = &tag.raw.value else {
        return None;
    };
    let Ok(steps) = value.trim().parse::<i16>() else {
        tracing::debug!(
            value = value.as_str(),
            "discarding an unparseable R128 gain"
        );
        return None;
    };

    let db = f32::from(steps) / R128_STEPS_PER_DB + R128_BELOW_REPLAY_GAIN_DB;
    let written = Arc::new(format!("{db:+.2} dB"));
    Some(if album {
        StandardTag::ReplayGainAlbumGain(written)
    } else {
        StandardTag::ReplayGainTrackGain(written)
    })
}

fn is_an_itunes_note(tag: &Tag) -> bool {
    tag.raw
        .sub_fields
        .iter()
        .flat_map(|fields| fields.iter())
        .filter(|field| field.field.eq_ignore_ascii_case(COMMENT_DESCRIPTION))
        .any(|field| match &field.value {
            RawValue::String(described) => described
                .trim()
                .get(..ITUNES_DESCRIPTIONS_BEGIN.len())
                .is_some_and(|begins| begins.eq_ignore_ascii_case(ITUNES_DESCRIPTIONS_BEGIN)),
            _ => false,
        })
}

fn owned_by_musicbrainz(tag: &Tag) -> bool {
    tag.raw
        .sub_fields
        .iter()
        .flat_map(|fields| fields.iter())
        .filter(|field| field.field.eq_ignore_ascii_case(IDENTIFIER_OWNER))
        .any(|field| match &field.value {
            RawValue::String(owner) => owner.trim().eq_ignore_ascii_case(MUSICBRAINZ_OWNER),
            _ => false,
        })
}

fn scoped_name(key: &str) -> &str {
    key.split_once('@').map_or(key, |(_, name)| name)
}

pub(crate) fn is_vorbis_comment_only(name: &str) -> bool {
    VORBIS_COMMENT_ONLY
        .iter()
        .any(|known| known.eq_ignore_ascii_case(name))
}

fn as_vorbis_comment(std: &StandardTag, name: &str) -> StandardTag {
    match std {
        StandardTag::AlbumArtist(value) if name.eq_ignore_ascii_case("ARTIST") => {
            StandardTag::Artist(value.clone())
        }

        StandardTag::Album(value) if name.eq_ignore_ascii_case("TITLE") => {
            StandardTag::TrackTitle(value.clone())
        }

        held => held.clone(),
    }
}

pub(crate) const LONGEST_NAME_MATCHED: usize = 32;

pub(crate) struct Uppercased {
    held: [u8; LONGEST_NAME_MATCHED],
    len: usize,
}

impl Uppercased {
    pub(crate) fn of(name: &str) -> Option<Self> {
        let bytes = name.as_bytes();
        let mut held = [0_u8; LONGEST_NAME_MATCHED];

        held.get_mut(..bytes.len())?.copy_from_slice(bytes);
        held.make_ascii_uppercase();

        Some(Self {
            held,
            len: bytes.len(),
        })
    }

    pub(crate) fn as_str(&self) -> &str {
        str::from_utf8(&self.held[..self.len]).unwrap_or_default()
    }
}

fn vorbis_comment(name: &str, value: &RawValue) -> Option<StandardTag> {
    let RawValue::String(value) = value else {
        return None;
    };
    let text = || value.clone();

    let std = match Uppercased::of(name)?.as_str() {
        "TITLE" => StandardTag::TrackTitle(text()),
        "ARTIST" => StandardTag::Artist(text()),
        "ALBUM" => StandardTag::Album(text()),
        "ALBUMARTIST" | "ALBUM_ARTIST" | "ALBUM ARTIST" => StandardTag::AlbumArtist(text()),
        "ARTISTSORT" => StandardTag::SortArtist(text()),
        "ALBUMARTISTSORT" => StandardTag::SortAlbumArtist(text()),
        "TITLESORT" => StandardTag::SortTrackTitle(text()),
        "ALBUMSORT" => StandardTag::SortAlbum(text()),
        "GENRE" => StandardTag::Genre(text()),
        "GROUPING" | "CONTENTGROUP" => StandardTag::Grouping(text()),
        "LABEL" | "ORGANIZATION" | "PUBLISHER" => StandardTag::Label(text()),
        "ISRC" => StandardTag::IdentIsrc(text()),
        "BPM" => StandardTag::Bpm(beats_per_minute(value)?),
        "COPYRIGHT" => StandardTag::Copyright(text()),
        "ENCODER" => StandardTag::Encoder(text()),
        "COMMENT" | "DESCRIPTION" => StandardTag::Comment(text()),
        "COMPOSER" => StandardTag::Composer(text()),
        "CONDUCTOR" => StandardTag::Conductor(text()),
        "LYRICIST" | "WRITER" => StandardTag::Lyricist(text()),
        "PERFORMER" => StandardTag::Performer(text()),
        "REMIXER" | "MIXARTIST" => StandardTag::Remixer(text()),
        "ENGINEER" => StandardTag::Engineer(text()),
        "PRODUCER" => StandardTag::Producer(text()),
        "DATE" => StandardTag::ReleaseDate(text()),
        "ORIGINALDATE" | "ORIGINAL_DATE" => StandardTag::OriginalReleaseDate(text()),
        "TRACK" | "TRACKNUMBER" | "PART_NUMBER" => StandardTag::TrackNumber(leading_number(value)?),
        "TRACKTOTAL" | "TOTALTRACKS" => StandardTag::TrackTotal(leading_number(value)?),
        "DISC" | "DISCNUMBER" => StandardTag::DiscNumber(leading_number(value)?),
        "DISCTOTAL" | "TOTALDISCS" => StandardTag::DiscTotal(leading_number(value)?),
        "COMPILATION" => StandardTag::CompilationFlag(is_set(value)),
        "LYRICS" | "UNSYNCEDLYRICS" | "UNSYNCED LYRICS" => StandardTag::Lyrics(text()),
        "MUSICBRAINZ_TRACKID" => StandardTag::MusicBrainzTrackId(text()),
        "MUSICBRAINZ_ALBUMID" => StandardTag::MusicBrainzAlbumId(text()),
        "MUSICBRAINZ_ARTISTID" => StandardTag::MusicBrainzArtistId(text()),
        "MUSICBRAINZ_ALBUMARTISTID" => StandardTag::MusicBrainzAlbumArtistId(text()),
        "MUSICBRAINZ_RELEASEGROUPID" => StandardTag::MusicBrainzReleaseGroupId(text()),
        "MUSICBRAINZ_RELEASETRACKID" => StandardTag::MusicBrainzReleaseTrackId(text()),
        "BARCODE" => StandardTag::IdentBarcode(text()),
        "CATALOGNUMBER" => StandardTag::IdentCatalogNumber(text()),
        "REPLAYGAIN_TRACK_GAIN" => StandardTag::ReplayGainTrackGain(text()),
        "REPLAYGAIN_TRACK_PEAK" => StandardTag::ReplayGainTrackPeak(text()),
        "REPLAYGAIN_ALBUM_GAIN" => StandardTag::ReplayGainAlbumGain(text()),
        "REPLAYGAIN_ALBUM_PEAK" => StandardTag::ReplayGainAlbumPeak(text()),
        "REPLAYGAIN_REFERENCE_LOUDNESS" => StandardTag::ReplayGainReferenceLoudness(text()),
        _ => return None,
    };
    Some(std)
}

fn is_set(value: &str) -> bool {
    let value = value.trim();
    value == "1" || value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("yes")
}

fn standard_info(name: &str, value: &str) -> Option<StandardTag> {
    let text = || Arc::new(value.to_owned());

    let std = match Uppercased::of(name)?.as_str() {
        "INAM" | "TITL" => StandardTag::TrackTitle(text()),
        "IART" => StandardTag::Artist(text()),
        "IPRD" => StandardTag::Album(text()),
        "IGNR" | "GENR" | "ISGN" => StandardTag::Genre(text()),
        "ICRD" => StandardTag::ReleaseDate(text()),
        "YEAR" => StandardTag::ReleaseYear(u16::try_from(leading_number(value)?).ok()?),
        "ITRK" | "IPRT" | "TRCK" => StandardTag::TrackNumber(leading_number(value)?),
        "IFRM" => StandardTag::TrackTotal(leading_number(value)?),
        "IMUS" => StandardTag::Composer(text()),
        "IWRI" => StandardTag::Lyricist(text()),
        "IENG" => StandardTag::Engineer(text()),
        "IPRO" => StandardTag::Producer(text()),
        "ICOP" => StandardTag::Copyright(text()),
        "ISFT" => StandardTag::Encoder(text()),
        "ICMT" => StandardTag::Comment(text()),
        _ => return None,
    };
    Some(std)
}

fn info_total(name: &str, value: &str) -> Option<StandardTag> {
    let total = total_after_the_slash(value)?;
    match Uppercased::of(name)?.as_str() {
        "ITRK" | "IPRT" | "TRCK" => Some(StandardTag::TrackTotal(total)),
        _ => None,
    }
}

fn total_after_the_slash(value: &str) -> Option<u64> {
    let (_, total) = value.split_once('/')?;
    total.trim().parse().ok()
}

fn beats_per_minute(value: &str) -> Option<u64> {
    let beats = value.trim().parse::<f64>().ok()?;
    (beats.is_finite() && (0.0..=f64::from(u32::MAX)).contains(&beats)).then_some(beats as u64)
}

fn leading_number(value: &str) -> Option<u64> {
    let head = value.split('/').next()?.trim();
    head.parse().ok()
}

fn given(slot: &mut Option<String>, value: &str) {
    let value = value.trim();

    if !value.is_empty() {
        *slot = Some(value.to_owned());
    }
}

fn parsed<T>(slot: &mut Option<T>, value: Option<T>) {
    if value.is_some() {
        *slot = value;
    }
}

fn count(value: u64) -> Option<u32> {
    u32::try_from(value).ok().filter(|value| *value > 0)
}

pub(crate) fn decibels(value: &str) -> Option<Decibels> {
    let Some(db) = gain_number(strip_db(value)) else {
        tracing::debug!(value, "discarding an unparseable ReplayGain gain");
        return None;
    };

    if !PLAUSIBLE_GAIN_DB.contains(&db) {
        tracing::debug!(value, "discarding a ReplayGain gain no tagger would write");
        return None;
    }
    Decibels::new(db).ok()
}

fn reference_loudness(value: &str) -> Option<Decibels> {
    let value = value.trim();
    let (number, below) = match value
        .get(value.len().saturating_sub(4)..)
        .filter(|unit| unit.eq_ignore_ascii_case("LUFS") || unit.eq_ignore_ascii_case("LKFS"))
    {
        Some(_) => (
            value.get(..value.len() - 4).unwrap_or_default(),
            LUFS_BELOW_THE_REFERENCE_DB,
        ),
        None => (strip_db(value), 0.0),
    };

    let db = gain_number(number.trim())? + below;

    if !PLAUSIBLE_REFERENCE_DB.contains(&db) {
        tracing::debug!(
            value,
            "discarding a ReplayGain reference loudness no tagger would write"
        );
        return None;
    }
    Decibels::new(db).ok()
}

pub(crate) fn sound_check(value: &str) -> Option<ReplayGain> {
    let fields: Vec<u32> = value
        .split_ascii_whitespace()
        .map(|field| u32::from_str_radix(field, 16).ok())
        .collect::<Option<_>>()?;

    if fields.len() < SOUND_CHECK_FIELDS {
        return None;
    }

    let loudest = (*fields.get(LEFT_GAIN)?).max(*fields.get(RIGHT_GAIN)?);

    if loudest == 0 {
        return None;
    }

    let gain = -10.0 * (loudest as f32 / SOUND_CHECK_UNITY).log10();
    let peak = (*fields.get(LEFT_PEAK)?).max(*fields.get(RIGHT_PEAK)?);

    Some(ReplayGain {
        track_gain: Decibels::new(gain).ok(),
        track_peak: (peak > 0).then_some(peak as f32 / SOUND_CHECK_PEAK_FULL_SCALE),
        ..ReplayGain::default()
    })
}

pub(crate) fn peak(value: &str) -> Option<f32> {
    let Some(peak) = gain_number(value.trim()) else {
        tracing::debug!(value, "discarding an unparseable ReplayGain peak");
        return None;
    };
    (peak.is_finite() && peak >= 0.0).then_some(peak)
}

fn gain_number(text: &str) -> Option<f32> {
    if let Ok(number) = text.parse::<f32>() {
        return Some(number);
    }

    let written_with_a_decimal_comma =
        !text.contains('.') && text.matches(DECIMAL_COMMA).count() == 1;
    written_with_a_decimal_comma
        .then(|| text.replacen(DECIMAL_COMMA, ".", 1).parse::<f32>().ok())
        .flatten()
}

fn strip_db(value: &str) -> &str {
    let text = value.trim();
    let Some(cut) = text.len().checked_sub(2) else {
        return text;
    };
    match (text.get(..cut), text.get(cut..)) {
        (Some(head), Some(suffix)) if suffix.eq_ignore_ascii_case("db") => head.trim_end(),
        _ => text,
    }
}

const DECIMAL_COMMA: char = ',';

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use symphonia::core::meta::{
        MetadataBuilder, MetadataInfo, MetadataLog, MetadataRevision, PerTrackMetadataBuilder,
        RawTag, RawTagSubField, well_known::METADATA_ID_ID3V2,
    };

    use super::*;

    const TEST_METADATA: MetadataInfo = MetadataInfo {
        metadata: METADATA_ID_ID3V2,
        short_name: "test",
        long_name: "test",
    };

    fn tag(std: StandardTag) -> Tag {
        Tag::new_std(RawTag::new("TEST", "test"), std)
    }

    fn keyed(key: &str, value: &str) -> Tag {
        Tag::new(RawTag::new(key, value))
    }

    fn mapped(key: &str, value: &str, std: StandardTag) -> Tag {
        Tag::new_std(RawTag::new(key, value), std)
    }

    fn identified(owner: &str, identifier: &[u8]) -> Tag {
        Tag::new(RawTag::new_with_sub_fields(
            UNIQUE_FILE_IDENTIFIER,
            identifier,
            vec![RawTagSubField::new(IDENTIFIER_OWNER, owner)].into_boxed_slice(),
        ))
    }

    fn text(value: &str) -> Arc<String> {
        Arc::new(value.to_owned())
    }

    fn absorb(tags: &[Tag]) -> TagSet {
        let mut builder = Builder::default();

        builder.absorb(&tags.iter().collect::<Vec<_>>());
        builder.finish()
    }

    #[test]
    fn content_advisories_are_read_without_guessing_that_unmarked_means_clean() {
        for (key, value, expected) in [
            ("ITUNESADVISORY", "1", Some(true)),
            ("ITUNESADVISORY", "4", Some(true)),
            ("ITUNESADVISORY", "2", Some(false)),
            ("ITUNESADVISORY", "0", None),
            ("EXPLICIT", "true", Some(true)),
            ("EXPLICIT", "false", None),
            ("EXPLICIT", "unknown", None),
            ("COMMENT", "explicit", None),
        ] {
            assert_eq!(absorb(&[keyed(key, value)]).explicit, expected);
        }

        use symphonia::core::meta::ContentAdvisory;

        assert_eq!(
            absorb(&[tag(StandardTag::ContentAdvisory(ContentAdvisory::Explicit))]).explicit,
            Some(true)
        );
        assert_eq!(
            absorb(&[tag(StandardTag::ContentAdvisory(ContentAdvisory::Censored))]).explicit,
            Some(false)
        );
    }

    fn info(name: &str, value: &str) -> InfoTag {
        InfoTag {
            name: TagName::new(name),
            value: value.to_owned(),
        }
    }

    fn absorb_info(entries: &[InfoTag]) -> TagSet {
        let mut builder = Builder::default();

        builder.absorb_info(entries);
        builder.finish()
    }

    #[test]
    fn an_info_id_written_under_another_of_its_names_is_read_the_same_way() {
        let set = absorb_info(&[
            info("titl", "Slow Water"),
            info("TRCK", "2/12"),
            info("GENR", "Progressive Rock"),
            info("YEAR", "1971"),
        ]);

        assert_eq!(set.title.as_deref(), Some("Slow Water"));
        assert_eq!(set.track_number, Some(2));
        assert_eq!(set.genre.as_deref(), Some("Progressive Rock"));
        assert_eq!(set.date.as_deref(), Some("1971"));
    }

    #[test]
    fn a_creation_date_outranks_the_bare_year_beside_it_whichever_came_first() {
        let dated = absorb_info(&[info("YEAR", "1971"), info("ICRD", "1971-10-30")]);
        let reversed = absorb_info(&[info("ICRD", "1971-10-30"), info("YEAR", "1971")]);

        assert_eq!(dated.date.as_deref(), Some("1971-10-30"));
        assert_eq!(reversed.date.as_deref(), Some("1971-10-30"));
    }

    #[test]
    fn a_later_date_of_the_same_kind_replaces_the_earlier_one() {
        let set = absorb(&[
            tag(StandardTag::RecordingDate(text("1971"))),
            tag(StandardTag::RecordingDate(text("2011"))),
        ]);

        assert_eq!(set.date.as_deref(), Some("2011"));

        let retagged = logged(vec![
            revision(vec![mapped(
                "TDRC",
                "1971",
                StandardTag::RecordingDate(text("1971")),
            )]),
            revision(vec![mapped(
                "TDRC",
                "2011",
                StandardTag::RecordingDate(text("2011")),
            )]),
        ]);

        assert_eq!(set_of(&retagged).date.as_deref(), Some("2011"));
    }

    fn described(description: &str, value: &str) -> Tag {
        Tag::new_std(
            RawTag::new_with_sub_fields(
                "COMM",
                value,
                vec![RawTagSubField::new(COMMENT_DESCRIPTION, description)].into_boxed_slice(),
            ),
            StandardTag::Comment(text(value)),
        )
    }

    fn heard_track_gain(set: &TagSet) -> Option<f32> {
        set.heard_gain()
            .track_gain
            .map(|gain| (gain.get() * 100.0).round() / 100.0)
    }

    #[test]
    fn a_gain_aimed_at_another_reference_is_heard_against_ours_and_kept_as_written() {
        let older = absorb(&[
            tag(StandardTag::ReplayGainTrackGain(text("-7.00 dB"))),
            tag(StandardTag::ReplayGainReferenceLoudness(text("83.0 dB"))),
        ]);

        assert_eq!(
            older.replay_gain.track_gain.map(Decibels::get),
            Some(-7.0),
            "the gain as written was rewritten"
        );
        assert_eq!(heard_track_gain(&older), Some(-1.0));

        let louder = absorb(&[
            tag(StandardTag::ReplayGainTrackGain(text("-7.00 dB"))),
            tag(StandardTag::ReplayGainReferenceLoudness(text(
                "-14.00 LUFS",
            ))),
        ]);

        assert_eq!(heard_track_gain(&louder), Some(-11.0));

        let ours = absorb(&[
            tag(StandardTag::ReplayGainTrackGain(text("-7.00 dB"))),
            tag(StandardTag::ReplayGainReferenceLoudness(text("-18 LUFS"))),
        ]);

        assert_eq!(heard_track_gain(&ours), Some(-7.0));

        let nonsense = absorb(&[
            tag(StandardTag::ReplayGainTrackGain(text("-7.00 dB"))),
            tag(StandardTag::ReplayGainReferenceLoudness(text("3 dB"))),
        ]);

        assert_eq!(nonsense.replay_gain_reference, None);
        assert_eq!(heard_track_gain(&nonsense), Some(-7.0));
    }

    const SOUND_CHECK_AT_2500: &str = " 000009C4 000009C4 00002710 00002710 00024CA8 00024CA8 \
                                      00004000 00002000 00024CA8 00024CA8";

    #[test]
    fn sound_check_levels_a_track_naming_no_replay_gain_and_never_one_that_does() {
        let checked = absorb(&[described(ITUNES_SOUND_CHECK, SOUND_CHECK_AT_2500)]);

        assert_eq!(heard_track_gain(&checked), Some(-3.98));
        assert_eq!(checked.heard_gain().track_peak, Some(0.5));
        assert_eq!(
            checked.comment, None,
            "the Sound Check note was taken for a comment"
        );
        assert_eq!(
            checked.replay_gain,
            ReplayGain::default(),
            "Sound Check was written into the ReplayGain the file declares"
        );

        let tagged = absorb(&[
            described(ITUNES_SOUND_CHECK, SOUND_CHECK_AT_2500),
            tag(StandardTag::ReplayGainTrackGain(text("-7.00 dB"))),
        ]);

        assert_eq!(heard_track_gain(&tagged), Some(-7.0));

        assert_eq!(sound_check("00000000 00000000"), None);
        assert_eq!(
            sound_check(&SOUND_CHECK_AT_2500.replace("000009C4", "00000000")),
            None
        );
    }

    #[test]
    fn the_encoders_gain_comes_after_sound_check_and_the_tags() {
        let set = TagSet {
            encoder_gain: ReplayGain {
                track_gain: Decibels::new(-2.0).ok(),
                ..ReplayGain::default()
            },
            ..TagSet::default()
        };

        assert_eq!(heard_track_gain(&set), Some(-2.0));

        let checked = TagSet {
            sound_check: sound_check(SOUND_CHECK_AT_2500).expect("a Sound Check note"),
            ..set
        };

        assert_eq!(heard_track_gain(&checked), Some(-3.98));
    }

    #[test]
    fn an_itunes_note_kept_in_a_comment_frame_is_not_the_tracks_comment() {
        let noted = logged(vec![revision(vec![
            mapped(
                "COMM",
                "ripped from vinyl",
                StandardTag::Comment(text("ripped from vinyl")),
            ),
            described("iTunNORM", " 00000A2B 00000B3C"),
            described("iTunSMPB", " 00000000 00000210"),
            described("iTunes_CDDB_1", "9F0B2C0C+180000"),
        ])]);

        assert_eq!(set_of(&noted).comment.as_deref(), Some("ripped from vinyl"));

        let alone = logged(vec![revision(vec![described("iTunNORM", " 00000A2B")])]);

        assert_eq!(set_of(&alone).comment, None);

        let named = logged(vec![revision(vec![described("Liner", "pressed in 1971")])]);

        assert_eq!(set_of(&named).comment.as_deref(), Some("pressed in 1971"));
    }

    #[test]
    fn the_newest_itunes_gapless_note_is_read_from_its_comment_frame() {
        let noted = logged(vec![
            revision(vec![described("iTunSMPB", " 00000000 00000210")]),
            revision(vec![
                described("iTunNORM", " 00000A2B 00000B3C"),
                described("itunsmpb", " 00000000 00000240 000001C0"),
            ]),
        ]);
        let none = logged(vec![revision(vec![described("iTunNORM", " 00000A2B")])]);

        assert_eq!(
            itunes_gapless_note(&noted, 0).as_deref(),
            Some(" 00000000 00000240 000001C0")
        );
        assert_eq!(itunes_gapless_note(&none, 0), None);
    }

    #[test]
    fn an_id3v2_3_day_and_month_joins_the_year_and_the_clock_is_no_date() {
        let joined = logged(vec![revision(vec![
            mapped("TYER", "1971", StandardTag::RecordingYear(1971)),
            mapped("TDAT", "3010", StandardTag::RecordingDate(text("3010"))),
            mapped("TIME", "1230", StandardTag::RecordingTime(text("1230"))),
        ])]);

        assert_eq!(set_of(&joined).date.as_deref(), Some("1971-10-30"));

        let clocked = logged(vec![revision(vec![
            mapped("TIME", "1230", StandardTag::RecordingTime(text("1230"))),
            mapped("TYER", "1971", StandardTag::RecordingYear(1971)),
        ])]);

        assert_eq!(set_of(&clocked).date.as_deref(), Some("1971"));

        let alone = logged(vec![revision(vec![mapped(
            "TDAT",
            "0503",
            StandardTag::RecordingDate(text("0503")),
        )])]);

        assert_eq!(set_of(&alone).date, None);

        let full = logged(vec![revision(vec![
            mapped(
                "TDRC",
                "1971-10-30",
                StandardTag::RecordingDate(text("1971-10-30")),
            ),
            mapped("TDAT", "0101", StandardTag::RecordingDate(text("0101"))),
        ])]);

        assert_eq!(set_of(&full).date.as_deref(), Some("1971-10-30"));
    }

    fn revision(tags: Vec<Tag>) -> MetadataRevision {
        let mut builder = MetadataBuilder::new(TEST_METADATA);

        for tag in tags {
            builder.add_tag(tag);
        }
        builder.build()
    }

    fn for_track(track: u64, tags: Vec<Tag>) -> MetadataRevision {
        let mut per_track = PerTrackMetadataBuilder::new(track);

        for tag in tags {
            per_track.add_tag(tag);
        }

        let mut builder = MetadataBuilder::new(TEST_METADATA);

        builder.add_track(per_track.build());
        builder.build()
    }

    fn logged(revisions: Vec<MetadataRevision>) -> Revisions {
        let mut log = MetadataLog::default();

        for revision in revisions {
            log.push(revision);
        }
        Revisions::of(log.metadata())
    }

    fn set_of(revisions: &Revisions) -> TagSet {
        read(revisions, 0, &Prescan::default(), true, None)
    }

    #[test]
    fn a_revision_the_newest_one_used_to_hide_is_read_beside_it() {
        let held = logged(vec![
            revision(vec![mapped(
                "TPE1",
                "Example Band",
                StandardTag::Artist(text("Example Band")),
            )]),
            revision(vec![mapped(
                "TIT2",
                "Slow Water",
                StandardTag::TrackTitle(text("Slow Water")),
            )]),
        ]);

        let set = set_of(&held);

        assert_eq!(set.artist.as_deref(), Some("Example Band"));
        assert_eq!(set.title.as_deref(), Some("Slow Water"));
    }

    #[test]
    fn the_newest_revision_still_wins_a_tag_an_earlier_one_also_names() {
        let held = logged(vec![
            revision(vec![mapped(
                "TIT2",
                "Untitled",
                StandardTag::TrackTitle(text("Untitled")),
            )]),
            revision(vec![mapped(
                "TIT2",
                "Slow Water",
                StandardTag::TrackTitle(text("Slow Water")),
            )]),
        ]);

        assert_eq!(set_of(&held).title.as_deref(), Some("Slow Water"));
    }

    #[test]
    fn a_number_carrying_its_total_after_a_slash_keeps_the_total() {
        let vorbis = absorb(&[
            keyed("TOTALTRACKS", "12"),
            keyed("TRACK", "3/14"),
            keyed("DISC", "2 / 3"),
        ]);

        assert_eq!(
            (
                vorbis.track_number,
                vorbis.track_total,
                vorbis.disc_number,
                vorbis.disc_total
            ),
            (Some(3), Some(14), Some(2), Some(3))
        );

        let mut builder = Builder::default();

        builder.absorb_info(&[info("ITRK", "3/12")]);

        let riff = builder.finish();

        assert_eq!((riff.track_number, riff.track_total), (Some(3), Some(12)));

        let bare = absorb(&[keyed("TOTALTRACKS", "12"), keyed("TRACK", "3")]);

        assert_eq!(bare.track_total, Some(12));
    }

    #[test]
    fn each_revision_is_read_under_the_naming_its_own_keys_declare() {
        let held = logged(vec![
            revision(vec![keyed("IENG", "Alan Parsons"), keyed("DATE", "1969")]),
            revision(vec![keyed("TRACKNUMBER", "2/12"), keyed("DATE", "1971")]),
        ]);

        let set = set_of(&held);

        assert_eq!(set.track_number, Some(2));
        assert_eq!(set.date.as_deref(), Some("1971"));
    }

    #[test]
    fn a_revisions_per_track_tags_reach_the_track_they_name_and_no_other() {
        let held = logged(vec![
            for_track(
                0,
                vec![mapped(
                    "TIT2",
                    "Slow Water",
                    StandardTag::TrackTitle(text("Slow Water")),
                )],
            ),
            for_track(
                1,
                vec![mapped(
                    "TIT2",
                    "Commentary",
                    StandardTag::TrackTitle(text("Commentary")),
                )],
            ),
        ]);

        assert_eq!(set_of(&held).title.as_deref(), Some("Slow Water"));
        assert_eq!(
            read(&held, 1, &Prescan::default(), true, None)
                .title
                .as_deref(),
            Some("Commentary")
        );
    }

    #[test]
    fn every_revision_names_its_tags_in_the_raw_listing() {
        let held = logged(vec![
            revision(vec![keyed("IENG", "Alan Parsons")]),
            revision(vec![keyed("ISFT", "Sound Forge")]),
        ]);

        let raw = read_raw(&held, 0, &Prescan::default());

        assert_eq!(
            raw.iter().map(|tag| tag.name.as_str()).collect::<Vec<_>>(),
            ["IENG", "ISFT"]
        );
    }

    #[test]
    fn a_writer_that_names_its_tags_as_vorbis_comments_is_read_that_way() {
        let set = absorb(&[
            mapped(
                "ALBUM@ARTIST",
                "Example Band",
                StandardTag::AlbumArtist(text("Example Band")),
            ),
            keyed("ALBUM@ALBUM", "Low Tide"),
            keyed("ALBUM@ALBUM_ARTIST", "Various Artists"),
            keyed("ALBUM@DATE", "1971"),
            keyed("ALBUM@PART_NUMBER", "2"),
        ]);

        assert_eq!(set.artist.as_deref(), Some("Example Band"));
        assert_eq!(set.album.as_deref(), Some("Low Tide"));
        assert_eq!(set.album_artist.as_deref(), Some("Various Artists"));
        assert_eq!(set.date.as_deref(), Some("1971"));
        assert_eq!(set.track_number, Some(2));
    }

    #[test]
    fn a_target_the_matroska_spec_names_keeps_the_meaning_that_spec_gives_it() {
        let set = absorb(&[
            mapped(
                "ALBUM@TITLE",
                "Low Tide",
                StandardTag::Album(text("Low Tide")),
            ),
            mapped(
                "ALBUM@ARTIST",
                "Example Band",
                StandardTag::AlbumArtist(text("Example Band")),
            ),
            mapped(
                "TRACK@TITLE",
                "Slow Water",
                StandardTag::TrackTitle(text("Slow Water")),
            ),
        ]);

        assert_eq!(set.album.as_deref(), Some("Low Tide"));
        assert_eq!(set.album_artist.as_deref(), Some("Example Band"));
        assert_eq!(set.title.as_deref(), Some("Slow Water"));
        assert_eq!(set.artist, None);
    }

    #[test]
    fn the_names_an_artist_is_sorted_under_are_read_however_the_tag_spells_them() {
        let mapped_by_the_container = absorb(&[
            mapped(
                "TSOP",
                "Bell Ringers, The",
                StandardTag::SortArtist(text("Bell Ringers, The")),
            ),
            mapped(
                "TSO2",
                "Various",
                StandardTag::SortAlbumArtist(text("Various")),
            ),
        ]);
        let named_as_vorbis_comments = absorb(&[
            keyed("ALBUMARTIST", "The Bell Ringers"),
            keyed("ARTISTSORT", "Bell Ringers, The"),
            keyed("ALBUMARTISTSORT", "  Bell Ringers, The  "),
        ]);

        assert_eq!(
            mapped_by_the_container.artist_sort.as_deref(),
            Some("Bell Ringers, The")
        );
        assert_eq!(
            mapped_by_the_container.album_artist_sort.as_deref(),
            Some("Various")
        );
        assert_eq!(
            named_as_vorbis_comments.artist_sort.as_deref(),
            Some("Bell Ringers, The")
        );
        assert_eq!(
            named_as_vorbis_comments.album_artist_sort.as_deref(),
            Some("Bell Ringers, The")
        );
    }

    #[test]
    fn the_names_a_title_and_an_album_are_sorted_under_are_read_however_the_tag_spells_them() {
        let mapped_by_the_container = absorb(&[
            mapped(
                "TSOT",
                "Paper Boats",
                StandardTag::SortTrackTitle(text("Paper Boats")),
            ),
            mapped(
                "TSOA",
                "White Album",
                StandardTag::SortAlbum(text("White Album")),
            ),
        ]);
        let named_as_vorbis_comments = absorb(&[
            keyed("ALBUM", "The White Album"),
            keyed("TITLESORT", "  Paper Boats  "),
            keyed("ALBUMSORT", "White Album, The"),
        ]);

        assert_eq!(
            mapped_by_the_container.title_sort.as_deref(),
            Some("Paper Boats")
        );
        assert_eq!(
            mapped_by_the_container.album_sort.as_deref(),
            Some("White Album")
        );
        assert_eq!(
            named_as_vorbis_comments.title_sort.as_deref(),
            Some("Paper Boats")
        );
        assert_eq!(
            named_as_vorbis_comments.album_sort.as_deref(),
            Some("White Album, The")
        );
    }

    #[test]
    fn a_key_the_container_could_not_map_is_left_alone_where_nothing_says_vorbis() {
        let set = absorb(&[keyed("IENG", "Alan Parsons"), keyed("DATE", "1971")]);

        assert_eq!(set.date, None);
    }

    #[test]
    fn one_vorbis_only_name_is_enough_to_read_the_rest_as_vorbis_comments() {
        let alone = absorb(&[keyed("PERFORMER", "Example Band"), keyed("DATE", "1971")]);

        assert_eq!(alone.credits.performer, None);
        assert_eq!(alone.date, None);

        let beside = absorb(&[
            keyed("ORIGINALDATE", "1971-10-30"),
            keyed("PERFORMER", "Example Band"),
            keyed("DATE", "1971"),
        ]);

        assert_eq!(beside.credits.performer.as_deref(), Some("Example Band"));
        assert_eq!(beside.date.as_deref(), Some("1971"));
    }

    #[test]
    fn a_name_two_vocabularies_define_is_not_on_its_own_a_vorbis_comment() {
        for ambiguous in [
            "DATE",
            "BPM",
            "ISRC",
            "LABEL",
            "PUBLISHER",
            "LYRICS",
            "DESCRIPTION",
        ] {
            assert!(
                !is_vorbis_comment_only(ambiguous),
                "{ambiguous} is a name a container spec defines too"
            );
        }
    }

    #[test]
    fn a_vorbis_comment_name_the_container_left_unmapped_still_reaches_the_set() {
        let set = absorb(&[
            keyed("TRACKNUMBER", "2/12"),
            keyed("DISCNUMBER", "1"),
            keyed("TOTALDISCS", "2"),
            keyed("COMPILATION", "1"),
            keyed("REPLAYGAIN_TRACK_GAIN", "-7.06 dB"),
        ]);

        assert_eq!(set.track_number, Some(2));
        assert_eq!(set.disc_number, Some(1));
        assert_eq!(set.disc_total, Some(2));
        assert!(set.compilation);
        assert_eq!(
            set.replay_gain.track_gain,
            Some(Decibels::new(-7.06).expect("finite"))
        );
    }

    #[test]
    fn the_rest_of_what_a_tagger_writes_about_a_release_reaches_its_own_field() {
        let set = absorb(&[
            keyed(
                "MUSICBRAINZ_ARTISTID",
                "83d91898-7763-47d7-b03b-b92132375c47",
            ),
            keyed(
                "MUSICBRAINZ_ALBUMARTISTID",
                "83d91898-7763-47d7-b03b-b92132375c47",
            ),
            keyed(
                "MUSICBRAINZ_RELEASEGROUPID",
                "f5093c06-23e3-404f-aeaa-40f72885ee3a",
            ),
            keyed(
                "MUSICBRAINZ_RELEASETRACKID",
                "3e7f0f5c-4d8a-4a7e-9b2a-0d3f6b6f9c11",
            ),
            keyed("BARCODE", "724382920021"),
            keyed("CATALOGNUMBER", "SHVL 795"),
        ]);

        assert_eq!(
            set.musicbrainz_artist_id.as_deref(),
            Some("83d91898-7763-47d7-b03b-b92132375c47")
        );
        assert_eq!(
            set.musicbrainz_album_artist_id.as_deref(),
            Some("83d91898-7763-47d7-b03b-b92132375c47")
        );
        assert_eq!(
            set.musicbrainz_release_group_id.as_deref(),
            Some("f5093c06-23e3-404f-aeaa-40f72885ee3a")
        );
        assert_eq!(
            set.musicbrainz_release_track_id.as_deref(),
            Some("3e7f0f5c-4d8a-4a7e-9b2a-0d3f6b6f9c11")
        );
        assert_eq!(set.barcode.as_deref(), Some("724382920021"));
        assert_eq!(set.catalog_number.as_deref(), Some("SHVL 795"));
    }

    #[test]
    fn a_recording_id_reaches_the_set_from_the_identifier_frame_musicbrainz_owns() {
        const RECORDING: &str = "83d91898-7763-47d7-b03b-b92132375c47";

        let tagged = absorb(&[identified(MUSICBRAINZ_OWNER, RECORDING.as_bytes())]);

        assert_eq!(tagged.musicbrainz_track_id.as_deref(), Some(RECORDING));

        let elsewhere = absorb(&[identified("http://www.cddb.com", RECORDING.as_bytes())]);

        assert_eq!(elsewhere.musicbrainz_track_id, None);

        let empty = absorb(&[identified(MUSICBRAINZ_OWNER, b"  ")]);

        assert_eq!(empty.musicbrainz_track_id, None);
    }

    #[test]
    fn replay_gain_survives_the_units_encoders_write() {
        let set = absorb(&[
            tag(StandardTag::ReplayGainTrackGain(text("-7.06 dB"))),
            tag(StandardTag::ReplayGainAlbumGain(text("+3.5DB"))),
            tag(StandardTag::ReplayGainTrackPeak(text("0.987654"))),
        ]);

        assert_eq!(
            set.replay_gain.track_gain,
            Some(Decibels::new(-7.06).expect("finite"))
        );
        assert_eq!(
            set.replay_gain.album_gain,
            Some(Decibels::new(3.5).expect("finite"))
        );
        assert_eq!(set.replay_gain.track_peak, Some(0.987_654));
    }

    #[test]
    fn a_replay_gain_written_with_a_decimal_comma_is_read() {
        let set = absorb(&[
            tag(StandardTag::ReplayGainTrackGain(text("-7,06 dB"))),
            tag(StandardTag::ReplayGainAlbumGain(text("1,000,5 dB"))),
            tag(StandardTag::ReplayGainTrackPeak(text("0,987654"))),
        ]);

        assert_eq!(
            set.replay_gain.track_gain,
            Some(Decibels::new(-7.06).expect("finite"))
        );
        assert_eq!(set.replay_gain.album_gain, None);
        assert_eq!(set.replay_gain.track_peak, Some(0.987_654));
    }

    #[test]
    fn a_replay_gain_past_any_a_tagger_would_write_is_dropped() {
        let set = absorb(&[
            tag(StandardTag::ReplayGainTrackGain(text("+300 dB"))),
            tag(StandardTag::ReplayGainAlbumGain(text("-800 dB"))),
        ]);

        assert_eq!(set.replay_gain.track_gain, None);
        assert_eq!(set.replay_gain.album_gain, None);
    }

    #[test]
    fn an_unparseable_replay_gain_value_is_dropped_rather_than_failing_the_read() {
        let set = absorb(&[
            tag(StandardTag::ReplayGainTrackGain(text("loud"))),
            tag(StandardTag::ReplayGainTrackPeak(text("-1.0"))),
        ]);

        assert_eq!(set.replay_gain.track_gain, None);
        assert_eq!(set.replay_gain.track_peak, None);
    }

    #[test]
    fn a_blank_replay_gain_after_a_real_one_leaves_the_real_one_standing() {
        let set = absorb(&[
            tag(StandardTag::ReplayGainTrackGain(text("-7.06 dB"))),
            tag(StandardTag::ReplayGainTrackPeak(text("0.987654"))),
            tag(StandardTag::ReplayGainTrackGain(text(""))),
            tag(StandardTag::ReplayGainTrackPeak(text("  "))),
        ]);

        assert_eq!(
            set.replay_gain.track_gain,
            Some(Decibels::new(-7.06).expect("finite"))
        );
        assert_eq!(set.replay_gain.track_peak, Some(0.987_654));
    }

    #[test]
    fn the_most_specific_date_tag_wins_whatever_order_it_arrives_in() {
        let set = absorb(&[
            tag(StandardTag::ReleaseYear(1969)),
            tag(StandardTag::RecordingDate(text("1969-04-11"))),
            tag(StandardTag::OriginalReleaseDate(text("1990-01-01"))),
        ]);

        assert_eq!(set.date.as_deref(), Some("1969-04-11"));
    }

    #[test]
    fn a_year_only_tag_is_kept_when_nothing_narrower_is_present() {
        let set = absorb(&[tag(StandardTag::ReleaseYear(1969))]);

        assert_eq!(set.date.as_deref(), Some("1969"));
    }

    #[test]
    fn a_blank_text_tag_is_no_tag_and_a_padded_one_is_stored_trimmed() {
        let blank = absorb(&[
            tag(StandardTag::TrackTitle(text(""))),
            tag(StandardTag::Artist(text("   "))),
            tag(StandardTag::Composer(text("\t\n"))),
        ]);

        assert_eq!(blank.title, None);
        assert_eq!(blank.artist, None);
        assert_eq!(blank.credits.composer, None);

        let padded = absorb(&[tag(StandardTag::TrackTitle(text("  Slow Water \n")))]);

        assert_eq!(padded.title.as_deref(), Some("Slow Water"));

        let blanked_after = absorb(&[
            tag(StandardTag::TrackTitle(text("Slow Water"))),
            tag(StandardTag::TrackTitle(text(" "))),
        ]);

        assert_eq!(blanked_after.title.as_deref(), Some("Slow Water"));

        let named_after = absorb(&[
            tag(StandardTag::TrackTitle(text(" "))),
            tag(StandardTag::TrackTitle(text("Slow Water"))),
            tag(StandardTag::TrackTitle(text("Paper Boats"))),
        ]);

        assert_eq!(named_after.title.as_deref(), Some("Paper Boats"));
    }

    #[test]
    fn a_name_a_revision_gives_twice_keeps_both_and_a_newer_revision_replaces_them() {
        let listed = absorb(&[
            tag(StandardTag::Artist(text("Another Band"))),
            tag(StandardTag::Genre(text("House"))),
            tag(StandardTag::Artist(text("Third Band"))),
            tag(StandardTag::Genre(text("Disco"))),
            tag(StandardTag::Genre(text("House"))),
            tag(StandardTag::Composer(text("Thomas Bangalter"))),
            tag(StandardTag::Composer(text("Nile Rodgers"))),
            tag(StandardTag::TrackTitle(text("Foxglove"))),
            tag(StandardTag::TrackTitle(text("Foxglove (Radio Edit)"))),
        ]);

        assert_eq!(listed.artist.as_deref(), Some("Another Band; Third Band"));
        assert_eq!(listed.genre.as_deref(), Some("House; Disco"));
        assert_eq!(
            listed.credits.composer.as_deref(),
            Some("Thomas Bangalter; Nile Rodgers")
        );
        assert_eq!(listed.title.as_deref(), Some("Foxglove (Radio Edit)"));

        let mut builder = Builder::default();
        let older = [
            tag(StandardTag::Artist(text("Another Band"))),
            tag(StandardTag::Artist(text("Third Band"))),
        ];
        let newer = [tag(StandardTag::Artist(text(
            "Another Band feat. Third Band",
        )))];

        builder.absorb(&older.iter().collect::<Vec<_>>());
        builder.absorb(&newer.iter().collect::<Vec<_>>());

        assert_eq!(
            builder.finish().artist.as_deref(),
            Some("Another Band feat. Third Band")
        );
    }

    #[test]
    fn an_id3_frame_holding_several_names_is_read_as_all_of_them() {
        let listed = absorb(&[Tag::new(RawTag::new(
            "TPE1",
            RawValue::StringList(Arc::new(vec![
                "Another Band".to_owned(),
                "Third Band".to_owned(),
            ])),
        ))]);

        assert_eq!(listed.artist.as_deref(), Some("Another Band; Third Band"));
    }

    #[test]
    fn the_compilation_flag_is_absent_until_a_tag_sets_it() {
        assert!(!absorb(&[tag(StandardTag::Album(text("Anything")))]).compilation);
        assert!(absorb(&[tag(StandardTag::CompilationFlag(true))]).compilation);
        assert!(!absorb(&[tag(StandardTag::CompilationFlag(false))]).compilation);
    }

    #[test]
    fn the_words_a_file_carries_reach_the_set_whichever_name_its_writer_used() {
        let carried = absorb(&[tag(StandardTag::Lyrics(text("every lamp you lit")))]);
        let vorbis = absorb(&[
            keyed("TRACKNUMBER", "2"),
            keyed("UNSYNCEDLYRICS", "each road I know"),
        ]);

        assert_eq!(carried.lyrics.as_deref(), Some("every lamp you lit"));
        assert_eq!(vorbis.lyrics.as_deref(), Some("each road I know"));
        assert_eq!(
            absorb(&[keyed("LYRICS", "nothing says vorbis")]).lyrics,
            None
        );
    }

    #[test]
    fn an_opus_loudness_gain_is_read_as_replay_gain_against_its_own_reference() {
        let set = absorb(&[
            keyed("R128_TRACK_GAIN", "-1792"),
            keyed("r128_album_gain", "256"),
        ]);

        assert_eq!(set.replay_gain.track_gain, Decibels::new(-2.0).ok());
        assert_eq!(set.replay_gain.album_gain, Decibels::new(6.0).ok());
        assert_eq!(
            absorb(&[keyed("R128_TRACK_GAIN", "-7 dB")])
                .replay_gain
                .track_gain,
            None
        );
    }

    #[test]
    fn a_synchronised_frame_outranks_the_plain_words_beside_it_as_a_timed_sheet() {
        let mut frame = vec![3, b'e', b'n', b'g', 2, 1, 0];

        frame.extend_from_slice(b"every lamp you lit\0");
        frame.extend_from_slice(&1_500_u32.to_be_bytes());

        let synced = Tag::new(RawTag::new("SYLT", frame.as_slice()));

        let set = absorb(&[synced, tag(StandardTag::Lyrics(text("every lamp you lit")))]);

        assert_eq!(
            set.lyrics.as_deref(),
            Some("[00:01.500]every lamp you lit\n")
        );
    }

    #[test]
    fn the_first_timed_lyrics_frame_of_a_tag_is_the_sheet_whatever_follows_it() {
        let synced = |language: &[u8; 3], words: &str| {
            let mut frame = vec![3];

            frame.extend_from_slice(language);
            frame.extend_from_slice(&[2, 1, 0]);
            frame.extend_from_slice(words.as_bytes());
            frame.push(0);
            frame.extend_from_slice(&1_500_u32.to_be_bytes());
            Tag::new(RawTag::new("SYLT", frame.as_slice()))
        };

        let set = absorb(&[
            synced(b"eng", "every lamp you lit"),
            synced(b"deu", "alles was du beruhrst"),
        ]);

        assert_eq!(
            set.lyrics.as_deref(),
            Some("[00:01.500]every lamp you lit\n")
        );
    }

    #[test]
    fn an_info_id_the_set_now_has_a_field_for_no_longer_stops_at_the_raw_listing() {
        let set = absorb_info(&[
            info("IENG", "Alan Parsons"),
            info("IMUS", "Sam Keeper"),
            info("IWRI", "Another Band"),
            info("IPRO", "Example Band"),
            info("ICOP", "(c) 1971 Harvest"),
            info("ISFT", "Exact Audio Copy"),
            info("ICMT", "ripped from the 1994 remaster"),
        ]);

        assert_eq!(set.credits.engineer.as_deref(), Some("Alan Parsons"));
        assert_eq!(set.credits.composer.as_deref(), Some("Sam Keeper"));
        assert_eq!(set.credits.lyricist.as_deref(), Some("Another Band"));
        assert_eq!(set.credits.producer.as_deref(), Some("Example Band"));
        assert_eq!(set.copyright.as_deref(), Some("(c) 1971 Harvest"));
        assert_eq!(set.encoder.as_deref(), Some("Exact Audio Copy"));
        assert_eq!(
            set.comment.as_deref(),
            Some("ripped from the 1994 remaster")
        );
    }

    #[test]
    fn a_matroska_target_above_the_album_names_the_set_it_belongs_to() {
        let set = absorb(&[
            mapped(
                "COLLECTION@TITLE",
                "The Early Years",
                StandardTag::CollectionTitle(text("The Early Years")),
            ),
            mapped(
                "EDITION@TITLE",
                "2016 Remaster",
                StandardTag::EditionTitle(text("2016 Remaster")),
            ),
            mapped(
                "ALBUM@TITLE",
                "Low Tide",
                StandardTag::Album(text("Low Tide")),
            ),
        ]);

        assert_eq!(set.collection.as_deref(), Some("The Early Years"));
        assert_eq!(set.edition.as_deref(), Some("2016 Remaster"));
        assert_eq!(set.album.as_deref(), Some("Low Tide"));
    }

    #[test]
    fn a_credit_the_container_could_not_map_still_reaches_the_set_under_vorbis_naming() {
        let set = absorb(&[
            keyed("TRACKNUMBER", "2/12"),
            keyed("COMPOSER", "Sam Keeper"),
            keyed("CONDUCTOR", "Ron Goodwin"),
            keyed("LYRICIST", "Another Band"),
            keyed("PERFORMER", "Third Band"),
            keyed("REMIXER", "James Guthrie"),
            keyed("ENGINEER", "Alan Parsons"),
            keyed("PRODUCER", "Example Band"),
        ]);

        assert_eq!(set.credits.composer.as_deref(), Some("Sam Keeper"));
        assert_eq!(set.credits.conductor.as_deref(), Some("Ron Goodwin"));
        assert_eq!(set.credits.lyricist.as_deref(), Some("Another Band"));
        assert_eq!(set.credits.performer.as_deref(), Some("Third Band"));
        assert_eq!(set.credits.remixer.as_deref(), Some("James Guthrie"));
        assert_eq!(set.credits.engineer.as_deref(), Some("Alan Parsons"));
        assert_eq!(set.credits.producer.as_deref(), Some("Example Band"));
    }

    #[test]
    fn a_publication_name_the_container_left_unmapped_reaches_the_set_the_same_way() {
        let set = absorb(&[
            keyed("TRACKNUMBER", "2/12"),
            keyed("ORGANIZATION", "Harvest"),
            keyed("ISRC", "GBAYE7100195"),
            keyed("BPM", "68.5"),
            keyed("COPYRIGHT", "(c) 1971 Harvest"),
            keyed("ENCODER", "libFLAC 1.4.3"),
            keyed("GROUPING", "Side One"),
            keyed("COMMENT", "ripped from the 1994 remaster"),
        ]);

        assert_eq!(set.label.as_deref(), Some("Harvest"));
        assert_eq!(set.isrc.as_deref(), Some("GBAYE7100195"));
        assert_eq!(set.beats_per_minute, Some(68));
        assert_eq!(set.copyright.as_deref(), Some("(c) 1971 Harvest"));
        assert_eq!(set.encoder.as_deref(), Some("libFLAC 1.4.3"));
        assert_eq!(set.grouping.as_deref(), Some("Side One"));
        assert_eq!(
            set.comment.as_deref(),
            Some("ripped from the 1994 remaster")
        );
    }

    #[test]
    fn a_key_is_read_under_each_name_a_tagger_writes_it_by() {
        let vorbis = absorb(&[keyed("TRACKNUMBER", "2"), keyed("INITIALKEY", "Am")]);
        let virtual_dj = absorb(&[keyed("KEY", "8A")]);
        let ape = absorb(&[keyed("Key", " F#m ")]);
        let framed = absorb(&[tag(StandardTag::InitialKey(Arc::new("Ebm".to_owned())))]);

        assert_eq!(vorbis.initial_key.as_deref(), Some("Am"));
        assert_eq!(virtual_dj.initial_key.as_deref(), Some("8A"));
        assert_eq!(ape.initial_key.as_deref(), Some("F#m"));
        assert_eq!(framed.initial_key.as_deref(), Some("Ebm"));
    }

    #[test]
    fn a_tempo_that_is_not_a_count_of_beats_is_dropped_rather_than_read_as_one() {
        for written in ["allegro", "-1", "NaN", "inf"] {
            let set = absorb(&[keyed("TRACKNUMBER", "2"), keyed("BPM", written)]);

            assert_eq!(set.beats_per_minute, None, "{written} was read as a tempo");
        }
    }

    #[test]
    fn a_zero_track_number_is_treated_as_absent() {
        let set = absorb(&[
            tag(StandardTag::TrackNumber(0)),
            tag(StandardTag::DiscNumber(1)),
        ]);

        assert_eq!(set.track_number, None);
        assert_eq!(set.disc_number, Some(1));
    }

    #[test]
    fn a_zero_or_unreadable_number_after_a_valid_one_leaves_the_valid_one_standing() {
        let set = absorb(&[
            tag(StandardTag::TrackNumber(3)),
            tag(StandardTag::TrackTotal(12)),
            tag(StandardTag::DiscNumber(2)),
            tag(StandardTag::DiscTotal(2)),
            tag(StandardTag::Bpm(120)),
            tag(StandardTag::TrackNumber(0)),
            tag(StandardTag::TrackTotal(u64::MAX)),
            tag(StandardTag::DiscNumber(0)),
            tag(StandardTag::DiscTotal(0)),
            tag(StandardTag::Bpm(0)),
        ]);

        assert_eq!(set.track_number, Some(3));
        assert_eq!(set.track_total, Some(12));
        assert_eq!(set.disc_number, Some(2));
        assert_eq!(set.disc_total, Some(2));
        assert_eq!(set.beats_per_minute, Some(120));
    }
}
