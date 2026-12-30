use std::{
    cell::OnceCell,
    cmp::Ordering as Ranking,
    ffi::OsStr,
    fmt, fs,
    io::{self, Read as _, Write as _},
    iter, mem,
    num::NonZeroU32,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::SystemTime,
};

use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use resonate_codec::{
    Codec, DEEPEST_FOLDER_A_SHEET_NAMES, LISTED_APART_BY, carries_what_the_file_did,
    the_folder_a_cue_names,
};
use resonate_core::{
    AlbumId, MediaLocation, TrackId, file_facts, names_a_picture, naming,
    writer::{self, Held, Writer},
};
use rusqlite::{Connection, OptionalExtension as _, Statement, Transaction, params};

use crate::{
    Library, StoreOp, copies,
    error::{Error, FieldName, LayoutFault, MoveOp, Result},
    filed,
    forgetting::{Forgetting, Rows, forget_rows},
    paged::{Paging, ROWS_A_PAGE},
    pass::{Cancelling, OrganiseHandle, PassHandle, PassKind},
    reach::{Part, Reach},
    scan, sheeted, store, unreplacing,
};

pub const DEFAULT_LAYOUT: &str = "{albumartist}/{album}/{disc}{track} {title}";

const MOVES_PER_BATCH: usize = 256;

const COMPONENT_BYTES: usize = 255;
const SHEET_EXTENSION: &str = "cue";
pub(crate) const STAGED: &str = ".resonate-staging";
const PARKED: &str = "resonate-parked";
const COMPARED_AT_ONCE: usize = 1 << 20;
const SEGMENT_SEPARATOR: char = '/';
const SEPARATOR_STANDS_IN: char = '-';
const OPTIONAL_OPENS: char = '[';
const OPTIONAL_CLOSES: char = ']';
const TOLD_WITH_OPTIONAL_PARTS: &str = "{optional-parts}";
const REFUSED_BY_A_PORTABLE_VOLUME: [char; 8] = ['\\', ':', '*', '?', '"', '<', '>', '|'];
#[cfg(not(windows))]
const PORTABLE_VOLUMES: [&str; 10] = [
    "vfat", "msdos", "exfat", "ntfs", "ntfs3", "fuseblk", "fat", "cifs", "smb3", "smbfs",
];
const RESERVED_DEVICE_NAMES: [&str; 30] = [
    "CON",
    "PRN",
    "AUX",
    "NUL",
    "CONIN$",
    "CONOUT$",
    "COM1",
    "COM2",
    "COM3",
    "COM4",
    "COM5",
    "COM6",
    "COM7",
    "COM8",
    "COM9",
    "COM\u{b9}",
    "COM\u{b2}",
    "COM\u{b3}",
    "LPT1",
    "LPT2",
    "LPT3",
    "LPT4",
    "LPT5",
    "LPT6",
    "LPT7",
    "LPT8",
    "LPT9",
    "LPT\u{b9}",
    "LPT\u{b2}",
    "LPT\u{b3}",
];
const DEVICE_NAME_STANDS_APART: char = '_';
const EXTENSION_SEPARATOR: char = '.';
const FIRST_PRINTABLE: char = ' ';
const DELETED_CHARACTER: char = '\u{7f}';

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Field {
    AlbumArtist,
    Artist,
    Album,
    Title,
    Year,
    Disc,
    Track,
    Genre,
    Composer,
    Label,
    Codec,
    Extension,
}

impl Field {
    pub const ALL: [Self; 12] = [
        Self::AlbumArtist,
        Self::Artist,
        Self::Album,
        Self::Title,
        Self::Year,
        Self::Disc,
        Self::Track,
        Self::Genre,
        Self::Composer,
        Self::Label,
        Self::Codec,
        Self::Extension,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AlbumArtist => "albumartist",
            Self::Artist => "artist",
            Self::Album => "album",
            Self::Title => "title",
            Self::Year => "year",
            Self::Disc => "disc",
            Self::Track => "track",
            Self::Genre => "genre",
            Self::Composer => "composer",
            Self::Label => "label",
            Self::Codec => "codec",
            Self::Extension => "ext",
        }
    }

    pub fn read(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.as_str() == text)
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Literal(Box<str>),
    Named(Field),
    Optional(Box<[Piece]>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Segment {
    pieces: Vec<Piece>,
}

impl Segment {
    fn is_a_step_of_the_path_itself(&self) -> bool {
        match self.pieces.as_slice() {
            [Piece::Literal(only)] => &**only == "." || &**only == "..",
            _ => false,
        }
    }

    fn held<'p>(&'p self, named: &Named<'_>) -> Vec<&'p Piece> {
        let mut held = Vec::with_capacity(self.pieces.len());

        for piece in &self.pieces {
            match piece {
                Piece::Optional(inner) => {
                    if inner.iter().all(|piece| piece.is_held(named)) {
                        held.extend(inner.iter());
                    }
                }

                Piece::Literal(_) | Piece::Named(_) => held.push(piece),
            }
        }
        held
    }
}

impl Piece {
    fn is_held(&self, named: &Named<'_>) -> bool {
        match self {
            Self::Named(field) => {
                let mut written = String::new();

                write_field(*field, named, &mut written);
                !written.is_empty()
            }

            Self::Literal(_) | Self::Optional(_) => true,
        }
    }
}

fn written_ahead_of_the_extension(held: &[&Piece], named: &Named<'_>) -> Option<String> {
    let [
        ahead @ ..,
        Piece::Literal(dotted),
        Piece::Named(Field::Extension),
    ] = held
    else {
        return None;
    };
    let before_the_dot = dotted.strip_suffix(EXTENSION_SEPARATOR)?;
    let mut text = written(ahead, named);

    text.push_str(before_the_dot);
    Some(text)
}

fn written(pieces: &[&Piece], named: &Named<'_>) -> String {
    let mut text = String::new();

    for piece in pieces {
        match piece {
            Piece::Literal(literal) => text.push_str(literal),
            Piece::Named(field) => write_field(*field, named, &mut text),
            Piece::Optional(_) => {}
        }
    }
    text
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    segments: Vec<Segment>,
}

impl Layout {
    pub fn read(template: &str) -> Result<Self> {
        if template.is_empty() {
            return Err(Error::LayoutSyntax {
                at: 0,
                fault: LayoutFault::Empty,
            });
        }

        let mut segments = Vec::new();
        let mut start = 0;

        for text in template.split(SEGMENT_SEPARATOR) {
            let at = start;

            start += text.len() + SEGMENT_SEPARATOR.len_utf8();

            if text.is_empty() {
                return Err(Error::LayoutSyntax {
                    at,
                    fault: LayoutFault::EmptySegment,
                });
            }

            segments.push(read_segment(text, at)?);
        }

        if let Some(segment) = segments
            .iter()
            .position(Segment::is_a_step_of_the_path_itself)
        {
            return Err(Error::LayoutEscapes { segment });
        }

        Ok(Self { segments })
    }

    pub fn brackets_as_letters(template: &str) -> String {
        template
            .replace(OPTIONAL_OPENS, "[[")
            .replace(OPTIONAL_CLOSES, "]]")
    }

    pub fn told(&self) -> String {
        let written = self.to_string();

        if written.contains([OPTIONAL_OPENS, OPTIONAL_CLOSES]) {
            format!("{TOLD_WITH_OPTIONAL_PARTS}{written}")
        } else {
            written
        }
    }

    pub fn read_told(told: &str) -> Result<Self> {
        match told.strip_prefix(TOLD_WITH_OPTIONAL_PARTS) {
            Some(template) => Self::read(template),
            None => Self::read(&Self::brackets_as_letters(told)),
        }
    }

    pub fn render(&self, named: &Named<'_>, naming: Naming) -> Option<PathBuf> {
        self.rendered_within(named, naming, &Reach::UNLIMITED).ok()
    }

    pub(crate) fn rendered_within(
        &self,
        named: &Named<'_>,
        naming: Naming,
        reach: &Reach,
    ) -> std::result::Result<PathBuf, Refusal> {
        let last = self
            .segments
            .len()
            .checked_sub(1)
            .ok_or(Refusal::Unidentified)?;
        let extension = named.extension.filter(|extension| !extension.is_empty());

        let held: Vec<Vec<&Piece>> = self
            .segments
            .iter()
            .map(|segment| segment.held(named))
            .collect();
        let names_the_extension = held
            .iter()
            .flatten()
            .any(|piece| matches!(piece, Piece::Named(Field::Extension)));

        let ahead_of_the_extension =
            extension.and_then(|_| written_ahead_of_the_extension(&held[last], named));
        let appended = if ahead_of_the_extension.is_some() {
            extension
        } else {
            extension.filter(|_| !names_the_extension)
        };
        let tail = appended.map_or(0, |extension| {
            extension.len() + EXTENSION_SEPARATOR.len_utf8()
        });

        let mut parts = Vec::with_capacity(self.segments.len());

        for (index, pieces) in held.iter().enumerate() {
            let budget = if index == last {
                COMPONENT_BYTES.saturating_sub(tail)
            } else {
                COMPONENT_BYTES
            };

            let text = match &ahead_of_the_extension {
                Some(ahead) if index == last => ahead.clone(),
                _ => written(pieces, named),
            };
            let component = as_one_component(&text, budget, naming);

            if component.is_empty() {
                if index == last {
                    return Err(Refusal::Unidentified);
                }

                continue;
            }

            let kept = match appended {
                Some(extension) if index == last => format!("{EXTENSION_SEPARATOR}{extension}"),
                _ => String::new(),
            };

            parts.push(Part::new(component, kept));
        }

        let weigh = |part: &Part| naming.clear_of_devices(part.whole()).encode_utf16().count();

        if !reach.fit(&mut parts, weigh) {
            return Err(Refusal::OutOfReach);
        }

        let mut path = PathBuf::new();

        for part in parts {
            path.push(naming.clear_of_devices(part.whole()));
        }
        Ok(path)
    }
}

impl Default for Layout {
    fn default() -> Self {
        Self::read(DEFAULT_LAYOUT).expect("the layout this build ships is one it can read")
    }
}

impl fmt::Display for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (at, segment) in self.segments.iter().enumerate() {
            if at > 0 {
                write!(f, "{SEGMENT_SEPARATOR}")?;
            }

            write!(f, "{segment}")?;
        }
        Ok(())
    }
}

impl fmt::Display for Segment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for piece in &self.pieces {
            write!(f, "{piece}")?;
        }
        Ok(())
    }
}

impl fmt::Display for Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Literal(text) => f.write_str(&escaped(text)),
            Self::Named(field) => write!(f, "{{{field}}}"),

            Self::Optional(inner) => {
                write!(f, "{OPTIONAL_OPENS}")?;

                for piece in inner {
                    write!(f, "{piece}")?;
                }
                write!(f, "{OPTIONAL_CLOSES}")
            }
        }
    }
}

fn escaped(literal: &str) -> String {
    let mut written = String::with_capacity(literal.len());

    for letter in literal.chars() {
        match letter {
            '{' => written.push_str("{{"),
            '}' => written.push_str("}}"),
            '[' => written.push_str("[["),
            ']' => written.push_str("]]"),
            _ => written.push(letter),
        }
    }
    written
}

fn read_segment(text: &str, start: usize) -> Result<Segment> {
    let mut pieces = Vec::new();
    let mut literal = String::new();
    let mut optional: Option<(usize, Vec<Piece>)> = None;
    let bytes = text.as_bytes();
    let mut at = 0;

    while at < bytes.len() {
        match bytes[at] {
            b'{' if bytes.get(at + 1) == Some(&b'{') => {
                literal.push('{');
                at += 2;
            }

            b'}' if bytes.get(at + 1) == Some(&b'}') => {
                literal.push('}');
                at += 2;
            }

            b'[' if bytes.get(at + 1) == Some(&b'[') => {
                literal.push(OPTIONAL_OPENS);
                at += 2;
            }

            b'[' => {
                if optional.is_some() {
                    return Err(Error::LayoutOptionalNested { at: start + at });
                }

                flush(&mut literal, &mut pieces);
                optional = Some((at, mem::take(&mut pieces)));
                at += 1;
            }

            b']' if optional.is_some() && run_of(&bytes[at..], b']') % 2 == 1 => {
                flush(&mut literal, &mut pieces);

                let Some((opened, outside)) = optional.take() else {
                    return Err(Error::LayoutBracketUnopened { at: start + at });
                };
                let inner = mem::replace(&mut pieces, outside);

                if !inner.iter().any(|piece| matches!(piece, Piece::Named(_))) {
                    return Err(Error::LayoutOptionalNamesNoField { at: start + opened });
                }

                pieces.push(Piece::Optional(inner.into_boxed_slice()));
                at += 1;
            }

            b']' if bytes.get(at + 1) == Some(&b']') => {
                literal.push(OPTIONAL_CLOSES);
                at += 2;
            }

            b']' => return Err(Error::LayoutBracketUnopened { at: start + at }),

            b'{' => {
                let Some(width) = text[at + 1..].find('}') else {
                    return Err(Error::LayoutSyntax {
                        at: start + at,
                        fault: LayoutFault::Unclosed,
                    });
                };
                let name = &text[at + 1..at + 1 + width];

                if name.is_empty() {
                    return Err(Error::LayoutSyntax {
                        at: start + at,
                        fault: LayoutFault::EmptyField,
                    });
                }

                let Some(field) = Field::read(name) else {
                    return Err(Error::UnknownLayoutField {
                        field: FieldName::new(name),
                    });
                };

                flush(&mut literal, &mut pieces);
                pieces.push(Piece::Named(field));
                at += width + 2;
            }

            b'}' => {
                return Err(Error::LayoutSyntax {
                    at: start + at,
                    fault: LayoutFault::Unopened,
                });
            }

            _ => {
                let next = text[at..]
                    .find(['{', '}', OPTIONAL_OPENS, OPTIONAL_CLOSES])
                    .map_or(bytes.len(), |offset| at + offset);

                literal.push_str(&text[at..next]);
                at = next;
            }
        }
    }

    if let Some((opened, _)) = optional {
        return Err(Error::LayoutBracketUnclosed { at: start + opened });
    }

    flush(&mut literal, &mut pieces);
    Ok(Segment { pieces })
}

fn run_of(bytes: &[u8], mark: u8) -> usize {
    bytes.iter().take_while(|byte| **byte == mark).count()
}

fn flush(literal: &mut String, pieces: &mut Vec<Piece>) {
    if !literal.is_empty() {
        pieces.push(Piece::Literal(mem::take(literal).into_boxed_str()));
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Named<'a> {
    pub album_artist: Option<&'a str>,
    pub artist: Option<&'a str>,
    pub album: Option<&'a str>,
    pub title: &'a str,
    pub year: Option<i32>,
    pub disc: Option<NonZeroU32>,
    pub discs: u32,
    pub track: Option<u32>,
    pub genre: Option<&'a str>,
    pub composer: Option<&'a str>,
    pub label: Option<&'a str>,
    pub codec: Option<&'a str>,
    pub extension: Option<&'a str>,
}

fn first_listed(listed: Option<&str>) -> &str {
    listed
        .into_iter()
        .flat_map(|listed| listed.split(LISTED_APART_BY))
        .map(str::trim)
        .find(|named| !named.is_empty())
        .unwrap_or_default()
}

fn write_field(field: Field, named: &Named<'_>, into: &mut String) {
    match field {
        Field::AlbumArtist => into.push_str(named.album_artist.unwrap_or_default()),
        Field::Artist => into.push_str(named.artist.unwrap_or_default()),
        Field::Album => into.push_str(named.album.unwrap_or_default()),
        Field::Title => into.push_str(named.title),

        Field::Year => {
            if let Some(year) = named.year {
                into.push_str(&format!("{year:04}"));
            }
        }

        Field::Disc => {
            if let Some(disc) = named.disc.filter(|_| named.discs > 1) {
                into.push_str(&format!("{disc}-"));
            }
        }

        Field::Track => {
            if let Some(track) = named.track {
                into.push_str(&format!("{track:02}"));
            }
        }

        Field::Genre => into.push_str(first_listed(named.genre)),
        Field::Composer => into.push_str(first_listed(named.composer)),
        Field::Label => into.push_str(named.label.unwrap_or_default().trim()),

        Field::Codec => {
            if let Some(codec) = named
                .codec
                .filter(|codec| *codec != Codec::Unknown.as_str())
            {
                into.push_str(codec);
            }
        }

        Field::Extension => into.push_str(named.extension.unwrap_or_default()),
    }
}

#[cfg(any(target_os = "macos", all(test, not(windows))))]
fn type_named_in(field: &[std::ffi::c_char]) -> String {
    field
        .iter()
        .take_while(|unit| **unit != 0)
        .map(|unit| {
            let [byte] = unit.to_ne_bytes();
            char::from(byte)
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Naming {
    #[default]
    Anything,
    Portable,
}

impl Naming {
    #[cfg(windows)]
    pub(crate) fn of(_: &Path) -> Self {
        Self::Portable
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    pub(crate) fn of(root: &Path) -> Self {
        match fs::read_to_string(crate::volumes::MOUNT_TABLE) {
            Ok(table) => Self::in_table(&table, root),

            Err(error) => {
                tracing::debug!(%error, "no mount table to say what a root's volume will take");
                Self::Anything
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn of(root: &Path) -> Self {
        match rustix::fs::statfs(root) {
            Ok(volume) => Self::of_a_volume_typed(&type_named_in(&volume.f_fstypename)),

            Err(error) => {
                tracing::debug!(%error, "the root's volume would not say what it will take");
                Self::Anything
            }
        }
    }

    #[cfg(all(not(windows), any(not(target_os = "macos"), test)))]
    fn in_table(table: &str, root: &Path) -> Self {
        crate::volumes::mount_points_in(table)
            .filter(|(point, _)| root.starts_with(point))
            .max_by_key(|(point, _)| point.components().count())
            .map_or(Self::Anything, |(_, kind)| Self::of_a_volume_typed(kind))
    }

    #[cfg(not(windows))]
    fn of_a_volume_typed(kind: &str) -> Self {
        if PORTABLE_VOLUMES.contains(&kind) {
            Self::Portable
        } else {
            Self::Anything
        }
    }

    fn refuses(self, character: char) -> bool {
        self == Self::Portable && REFUSED_BY_A_PORTABLE_VOLUME.contains(&character)
    }

    fn clear_of_devices(self, mut component: String) -> String {
        if self == Self::Portable
            && let Some(at) = device_name_ends_at(&component)
        {
            component.insert(at, DEVICE_NAME_STANDS_APART);
        }
        component
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Volume {
    pub(crate) naming: Naming,
    pub(crate) reach: Reach,
}

impl Volume {
    pub(crate) fn of(root: &Path) -> Self {
        Self {
            naming: Naming::of(root),
            reach: Reach::of(root),
        }
    }
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            naming: Naming::default(),
            reach: Reach::UNLIMITED,
        }
    }
}

fn as_one_component(text: &str, budget: usize, naming: Naming) -> String {
    let mut written = String::with_capacity(text.len());

    for character in text.chars() {
        match character {
            SEGMENT_SEPARATOR => written.push(SEPARATOR_STANDS_IN),
            refused if naming.refuses(refused) => written.push(SEPARATOR_STANDS_IN),
            control if control < FIRST_PRINTABLE || control == DELETED_CHARACTER => {}
            kept => written.push(kept),
        }
    }

    let trimmed = without_padding(&written);
    without_padding(largest_prefix_within(trimmed, budget)).to_owned()
}

fn device_name_ends_at(component: &str) -> Option<usize> {
    let stem = component
        .split(EXTENSION_SEPARATOR)
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    RESERVED_DEVICE_NAMES
        .iter()
        .any(|device| device.eq_ignore_ascii_case(stem))
        .then_some(stem.len())
}

pub(crate) fn without_padding(text: &str) -> &str {
    text.trim_matches(|character: char| character.is_whitespace() || character == '.')
}

fn largest_prefix_within(text: &str, budget: usize) -> &str {
    if text.len() <= budget {
        return text;
    }

    let end = (0..=budget)
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or_default();
    &text[..end]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sidecar {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Companion {
    pub from: PathBuf,
    pub to: PathBuf,
    pub rows: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
    pub rows: u32,
    pub companions: Vec<Companion>,
    pub sidecars: Vec<Sidecar>,
}

impl Move {
    pub fn parks(&self) -> bool {
        self.to
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.contains(&format!(".{PARKED}-")))
    }

    pub fn reversed(&self) -> Self {
        Self {
            from: self.to.clone(),
            to: self.from.clone(),
            rows: self.rows,
            companions: self
                .companions
                .iter()
                .map(|companion| Companion {
                    from: companion.to.clone(),
                    to: companion.from.clone(),
                    rows: companion.rows,
                })
                .collect(),
            sidecars: self
                .sidecars
                .iter()
                .map(|sidecar| Sidecar {
                    from: sidecar.to.clone(),
                    to: sidecar.from.clone(),
                })
                .collect(),
        }
    }

    pub fn files(&self) -> impl Iterator<Item = (&Path, &Path)> {
        iter::once((self.from.as_path(), self.to.as_path())).chain(
            self.companions
                .iter()
                .map(|companion| (companion.from.as_path(), companion.to.as_path())),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unidentified,
    Loose,
    Collided { with: PathBuf },
    SharesASheet { sheet: PathBuf },
    NamedFromAbove { sheet: PathBuf },
    SourceGone,
    OutOfReach,
    Unmoved { kind: io::ErrorKind },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub from: PathBuf,
    pub refusal: Refusal,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub moves: Vec<Move>,
    pub refused: Vec<Refused>,
    pub unchanged: u64,
    pub folders: Vec<PathBuf>,
}

impl Plan {
    pub fn files_moving(&self) -> usize {
        self.moves
            .iter()
            .filter(|planned| !planned.parks())
            .map(|planned| planned.files().count())
            .sum()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrganiseOptions {
    pub layout: Layout,
    pub roots: Vec<PathBuf>,
    pub only: Vec<PathBuf>,
    pub apply: bool,
    pub walk_back: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OrganiseStats {
    pub moved: u64,
    pub unchanged: u64,
    pub unidentified: u64,
    pub collided: u64,
    pub failed: u64,
    pub pruned: u64,
}

#[derive(Debug, Default)]
pub struct OrganiseProgress {
    moved: AtomicU64,
    unchanged: AtomicU64,
    unidentified: AtomicU64,
    collided: AtomicU64,
    failed: AtomicU64,
    pruned: AtomicU64,
    cancelled: AtomicBool,
}

impl OrganiseProgress {
    pub fn snapshot(&self) -> OrganiseStats {
        OrganiseStats {
            moved: self.moved.load(Ordering::Relaxed),
            unchanged: self.unchanged.load(Ordering::Relaxed),
            unidentified: self.unidentified.load(Ordering::Relaxed),
            collided: self.collided.load(Ordering::Relaxed),
            failed: self.failed.load(Ordering::Relaxed),
            pruned: self.pruned.load(Ordering::Relaxed),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

impl Cancelling for OrganiseProgress {
    fn cancel(&self) {
        OrganiseProgress::cancel(self);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrganiseSummary {
    pub stats: OrganiseStats,
    pub plan: Plan,
    pub cancelled: bool,
}

pub(crate) fn start(library: Library, options: OrganiseOptions) -> Result<OrganiseHandle> {
    let walking = library.walk_the_tree()?;
    let progress = Arc::new(OrganiseProgress::default());
    let owned = Arc::clone(&progress);

    walking.cancelled_by(Arc::clone(&progress) as Arc<dyn Cancelling>);

    let thread = thread::Builder::new()
        .name("resonate-organise".to_owned())
        .spawn(move || {
            let outcome = run(&library, &options, &progress);

            drop(walking);
            outcome
        })
        .map_err(|source| Error::ThreadSpawn { source })?;

    Ok(PassHandle::of(PassKind::Organise, owned, thread))
}

fn run(
    library: &Library,
    options: &OrganiseOptions,
    progress: &OrganiseProgress,
) -> Result<OrganiseSummary> {
    let known = library.roots()?;

    for root in &options.roots {
        if !known.contains(root) {
            return Err(Error::NotARoot { path: root.clone() });
        }
    }

    if options.apply {
        sweep_what_a_dead_writer_staged(library);
    }

    if options.walk_back {
        let noted = library.last_organised()?;
        let mut plan = Plan {
            moves: noted.iter().rev().map(Move::reversed).collect(),
            ..Plan::default()
        };

        if options.apply {
            let roots: AHashSet<PathBuf> = library.roots()?.into_iter().collect();

            apply(library, &mut plan, &roots, progress, Noting::Not);

            if let Err(error) = library.note_organised(&still_to_walk_back(noted, &plan.moves)) {
                tracing::warn!(%error, "what the walk back left to put back was not noted");
            }
        }

        return Ok(OrganiseSummary {
            stats: progress.snapshot(),
            plan,
            cancelled: progress.is_cancelled(),
        });
    }

    let discs = library.album_discs()?;
    let tracked = TracksInTheCatalog {
        library,
        roots: &options.roots,
    };
    let mut planner = Planner::new(&options.layout, progress, &tracked);

    library.each_file_to_file(&options.roots, |filing| planner.knows(&filing, &discs))?;

    let rows_of = |files: &[PathBuf]| library.tracks_to_file_at(&options.roots, files, &discs);

    if options.only.is_empty() {
        let mut paging = Paging::by(ROWS_A_PAGE);

        while !progress.is_cancelled() {
            let Some(page) = paging.next(
                |after, at_most| {
                    library.tracks_to_file_after(&options.roots, after, at_most, &discs)
                },
                |row| row.path.as_path(),
            )?
            else {
                break;
            };

            planner.plan(&page, rows_of)?;
        }
    } else {
        let mut named = AHashSet::with_capacity(options.only.len());

        let only: Vec<PathBuf> = options
            .only
            .iter()
            .filter(|path| named.insert(path.as_path()))
            .cloned()
            .collect();

        for files in only.chunks(ROWS_A_PAGE) {
            if progress.is_cancelled() {
                break;
            }

            planner.plan(&rows_of(files)?, rows_of)?;
        }
    }

    let roots: AHashSet<PathBuf> = planner.volumes.keys().cloned().collect();
    let mut plan = planner.settle()?;

    if options.apply {
        apply(library, &mut plan, &roots, progress, Noting::Afresh);
    }

    Ok(OrganiseSummary {
        stats: progress.snapshot(),
        plan,
        cancelled: progress.is_cancelled(),
    })
}

fn still_to_walk_back(noted: Vec<Move>, walked_back: &[Move]) -> Vec<Move> {
    if walked_back.len() == noted.len() {
        return walked_back.to_vec();
    }

    let put_back: AHashSet<(&Path, &Path)> = walked_back
        .iter()
        .map(|walked| (walked.to.as_path(), walked.from.as_path()))
        .collect();

    noted
        .into_iter()
        .filter(|planned| !put_back.contains(&(planned.from.as_path(), planned.to.as_path())))
        .collect()
}

#[derive(Clone, Debug)]
pub(crate) struct TrackToFile {
    pub id: TrackId,
    pub path: PathBuf,
    pub root: PathBuf,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_id: Option<AlbumId>,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub track: Option<u32>,
    pub disc: Option<NonZeroU32>,
    pub discs: u32,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub label: Option<String>,
    pub codec: Codec,
}

pub(crate) struct Filing {
    pub path: PathBuf,
    pub root: PathBuf,
    pub album: Option<AlbumId>,
    pub disc: Option<NonZeroU32>,
}

pub(crate) trait Tracked {
    fn among(&self, paths: &[&Path]) -> Result<AHashSet<PathBuf>>;
}

struct TracksInTheCatalog<'a> {
    library: &'a Library,
    roots: &'a [PathBuf],
}

impl Tracked for TracksInTheCatalog<'_> {
    fn among(&self, paths: &[&Path]) -> Result<AHashSet<PathBuf>> {
        self.library.tracks_among(self.roots, paths)
    }
}

struct Catalogued<'a> {
    catalog: &'a dyn Tracked,
    fault: Mutex<Option<Error>>,
}

impl<'a> Catalogued<'a> {
    fn new(catalog: &'a dyn Tracked) -> Self {
        Self {
            catalog,
            fault: Mutex::new(None),
        }
    }

    fn among(&self, paths: &[&Path]) -> AHashSet<PathBuf> {
        match self.catalog.among(paths) {
            Ok(tracked) => tracked,

            Err(error) => {
                self.fault.lock().get_or_insert(error);
                paths.iter().map(|path| path.to_path_buf()).collect()
            }
        }
    }

    fn holds(&self, path: &Path) -> bool {
        !self.among(&[path]).is_empty()
    }

    fn failed(&self) -> Result<()> {
        self.fault.lock().take().map_or(Ok(()), Err)
    }
}

struct Beside {
    files: Vec<PathBuf>,
    nothing_but_files: bool,
    tracked: OnceCell<AHashSet<PathBuf>>,
}

impl Beside {
    fn tracked(&self, catalog: &Catalogued<'_>) -> &AHashSet<PathBuf> {
        self.tracked.get_or_init(|| {
            let files: Vec<&Path> = self.files.iter().map(PathBuf::as_path).collect();
            catalog.among(&files)
        })
    }

    fn of(folder: &Path) -> Self {
        let Ok(listed) = fs::read_dir(folder) else {
            tracing::debug!(
                folder = %folder.display(),
                "the folder a track sits in could not be listed"
            );
            return Self {
                files: Vec::new(),
                nothing_but_files: false,
                tracked: OnceCell::new(),
            };
        };

        let mut files = Vec::new();
        let mut nothing_but_files = true;

        for entry in listed {
            match entry.as_ref().map(std::fs::DirEntry::file_type) {
                Ok(Ok(kind)) if !kind.is_dir() => {
                    files.push(entry.expect("an entry that answered its kind").path());
                }

                _ => nothing_but_files = false,
            }
        }

        files.sort();
        Self {
            files,
            nothing_but_files,
            tracked: OnceCell::new(),
        }
    }
}

enum FolderLanding {
    Into(PathBuf, usize),
    Scattered,
}

impl FolderLanding {
    fn meets(&mut self, landing: &Path, at: usize) {
        match self {
            Self::Into(into, last) if into.as_path() == landing => *last = at,
            _ => *self = Self::Scattered,
        }
    }
}

#[derive(Debug)]
enum InTheWay {
    Stands(Refusal),
    MayGo(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Unwalked,
    Walking,
    Ordered,
    Doomed,
}

struct Planned {
    planned: Move,
    waits_for: Vec<PathBuf>,
}

struct Planner<'a> {
    layout: &'a Layout,
    progress: &'a OrganiseProgress,
    tracks: Catalogued<'a>,
    volumes: AHashMap<PathBuf, Volume>,
    discs: AHashMap<AlbumId, u32>,
    filed: AHashSet<PathBuf>,
    claimed: Claims,
    going: AHashSet<PathBuf>,
    around: Option<PathBuf>,
    beside: AHashMap<PathBuf, Beside>,
    sheets: AHashMap<PathBuf, Vec<Claiming>>,
    emptying: AHashMap<PathBuf, PathBuf>,
    moves: Vec<Planned>,
    plan: Plan,
}

struct Claims {
    held: AHashMap<PathBuf, PathBuf>,
    blind: fn(&Path) -> bool,
    known: Mutex<AHashMap<PathBuf, bool>>,
}

impl Claims {
    fn new() -> Self {
        Self {
            held: AHashMap::new(),
            blind: case_blind_beside,
            known: Mutex::new(AHashMap::new()),
        }
    }

    fn insert(&mut self, destination: PathBuf, by: PathBuf) {
        let key = self.key(&destination);

        self.held.insert(key, by);
    }

    fn get(&self, destination: &Path) -> Option<&PathBuf> {
        self.held.get(&self.key(destination))
    }

    fn key(&self, destination: &Path) -> PathBuf {
        if self.is_blind_to_case(destination) {
            PathBuf::from(destination.to_string_lossy().to_lowercase())
        } else {
            destination.to_path_buf()
        }
    }

    fn is_blind_to_case(&self, destination: &Path) -> bool {
        let Some(standing) = destination
            .ancestors()
            .skip(1)
            .find(|folder| folder.is_dir())
        else {
            return false;
        };

        if let Some(known) = self.known.lock().get(standing) {
            return *known;
        }

        let blind = (self.blind)(standing);

        self.known.lock().insert(standing.to_path_buf(), blind);
        blind
    }
}

const ENTRIES_PROBED_FOR_CASE: usize = 64;

fn case_blind_beside(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };

    for entry in entries.flatten().take(ENTRIES_PROBED_FOR_CASE) {
        let Some(flipped) = entry.file_name().to_str().and_then(case_flipped) else {
            continue;
        };

        return names_one_file(&entry.path(), &folder.join(flipped));
    }

    let Some(flipped) = folder
        .file_name()
        .and_then(OsStr::to_str)
        .and_then(case_flipped)
    else {
        return false;
    };
    names_one_file(folder, &folder.with_file_name(flipped))
}

fn case_flipped(name: &str) -> Option<String> {
    let flipped: String = name
        .chars()
        .map(|letter| {
            if letter.is_ascii_lowercase() {
                letter.to_ascii_uppercase()
            } else {
                letter.to_ascii_lowercase()
            }
        })
        .collect();
    (flipped != name).then_some(flipped)
}

fn names_one_file(first: &Path, second: &Path) -> bool {
    file_facts::is_the_same_entry(first, second)
}

struct Claiming {
    sheet: PathBuf,
    files: Vec<PathBuf>,
}

#[derive(Default)]
struct Tied {
    sheets: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

impl<'a> Planner<'a> {
    fn new(layout: &'a Layout, progress: &'a OrganiseProgress, catalog: &'a dyn Tracked) -> Self {
        Self {
            layout,
            progress,
            tracks: Catalogued::new(catalog),
            volumes: AHashMap::new(),
            discs: AHashMap::new(),
            filed: AHashSet::new(),
            claimed: Claims::new(),
            going: AHashSet::new(),
            around: None,
            beside: AHashMap::new(),
            sheets: AHashMap::new(),
            emptying: AHashMap::new(),
            moves: Vec::new(),
            plan: Plan::default(),
        }
    }

    fn knows(&mut self, filing: &Filing, album_discs: &AHashMap<i64, u32>) {
        if !self.volumes.contains_key(&filing.root) {
            self.volumes
                .insert(filing.root.clone(), Volume::of(&filing.root));
        }

        if let Some(album) = filing.album {
            let declared = album_discs.get(&(album.get() as i64)).copied().unwrap_or(0);
            let counted = self.discs.entry(album).or_default();

            *counted = (*counted)
                .max(declared)
                .max(disc_in(&filing.path, filing.disc).map_or(0, NonZeroU32::get));
        }
    }

    fn plan(
        &mut self,
        rows: &[TrackToFile],
        rows_of: impl Fn(&[PathBuf]) -> Result<Vec<TrackToFile>>,
    ) -> Result<()> {
        let groups: Vec<&[TrackToFile]> =
            rows.chunk_by(|one, next| one.path == next.path).collect();
        let at: AHashMap<&Path, usize> = groups
            .iter()
            .enumerate()
            .filter_map(|(at, group)| Some((group.first()?.path.as_path(), at)))
            .collect();

        for group in &groups {
            if self.progress.is_cancelled() {
                break;
            }

            let Some(first) = group.first() else {
                continue;
            };

            if self.filed.remove(&first.path) {
                continue;
            }

            self.keep_listings_around(first.path.parent());

            if let Some(sheet) = self.sheet_above(first) {
                self.refuse(first, Refusal::NamedFromAbove { sheet });
                continue;
            }

            let tied = self.tied_by_sheets(&first.path);

            if tied.sheets.is_empty() {
                self.file(group);
                self.tracks.failed()?;
                continue;
            }

            let elsewhere: Vec<PathBuf> = tied
                .files
                .iter()
                .filter(|file| !at.contains_key(file.as_path()))
                .cloned()
                .collect();
            let fetched = rows_of(&elsewhere)?;
            let fetched: AHashMap<&Path, &[TrackToFile]> = fetched
                .chunk_by(|one, next| one.path == next.path)
                .filter_map(|group| Some((group.first()?.path.as_path(), group)))
                .collect();

            let members: Vec<Option<&[TrackToFile]>> = tied
                .files
                .iter()
                .map(|file| {
                    at.get(file.as_path())
                        .map(|at| groups[*at])
                        .or_else(|| fetched.get(file.as_path()).copied())
                })
                .collect();

            for file in tied.files.iter().filter(|file| **file != first.path) {
                self.filed.insert(file.clone());
            }

            let held: Vec<&[TrackToFile]> = members.iter().flatten().copied().collect();
            let folder = first.path.parent();
            let across_folders = tied.files.iter().any(|file| file.parent() != folder);

            if across_folders || members.iter().any(Option::is_none) {
                self.refuse_the_sheets(&held, &tied, None);
                continue;
            }

            self.file_together(&held, &tied);
            self.tracks.failed()?;
        }
        self.tracks.failed()
    }

    fn keep_listings_around(&mut self, folder: Option<&Path>) {
        if self.around.as_deref() == folder {
            return;
        }

        self.around = folder.map(Path::to_path_buf);

        let Some(folder) = folder else {
            self.beside.clear();
            self.sheets.clear();
            return;
        };

        self.beside.retain(|listed, _| folder.starts_with(listed));
        self.sheets.retain(|listed, _| folder.starts_with(listed));
    }

    fn file(&mut self, group: &[TrackToFile]) {
        let Some(first) = group.first() else {
            return;
        };
        let rendered = match self.rendered(group) {
            Ok(rendered) => rendered,

            Err(refusal) => {
                self.refuse(first, refusal);
                return;
            }
        };

        let destination = as_the_volume_names_it(&first.path, first.root.join(&rendered));

        if destination == first.path {
            self.plan.unchanged += 1;
            self.progress.unchanged.fetch_add(1, Ordering::Relaxed);
            return;
        }

        if rendered.components().count() < 2 {
            self.refuse(first, Refusal::Loose);
            return;
        }

        let waits_for = match self.in_the_way(&first.path, &destination) {
            Some(InTheWay::Stands(refusal)) => {
                self.refuse(first, refusal);
                return;
            }

            Some(InTheWay::MayGo(vacating)) => vec![vacating],
            None => Vec::new(),
        };

        let sheets = match self.sheets_travelling(&first.path, &destination) {
            Ok(sheets) => sheets,

            Err(refusal) => {
                self.refuse(first, refusal);
                return;
            }
        };

        self.claimed.insert(destination.clone(), first.path.clone());
        self.going.insert(first.path.clone());

        for sheet in &sheets {
            self.claimed.insert(sheet.to.clone(), sheet.from.clone());
            self.going.insert(sheet.from.clone());
        }

        let mut sidecars = sheets;

        sidecars.extend(self.sidecars(&first.path, &destination));
        self.note_the_folder(first);

        self.moves.push(Planned {
            planned: Move {
                from: first.path.clone(),
                to: destination,
                rows: group.len() as u32,
                companions: Vec::new(),
                sidecars,
            },
            waits_for,
        });
    }

    fn tied_by_sheets(&mut self, file: &Path) -> Tied {
        let mut tied = Tied {
            sheets: Vec::new(),
            files: vec![file.to_path_buf()],
        };
        let mut walked = 0;

        while let Some(next) = tied.files.get(walked).cloned() {
            walked += 1;

            let Some(folder) = next.parent() else {
                continue;
            };
            let claimed: Vec<(PathBuf, Vec<PathBuf>)> = self
                .sheets_in(folder)
                .iter()
                .filter(|claiming| claiming.files.len() > 1)
                .filter(|claiming| claiming.files.contains(&next))
                .map(|claiming| (claiming.sheet.clone(), claiming.files.clone()))
                .collect();

            for (sheet, files) in claimed {
                if !tied.sheets.contains(&sheet) {
                    tied.sheets.push(sheet);
                }

                for named in files {
                    if !tied.files.contains(&named) {
                        tied.files.push(named);
                    }
                }
            }
        }

        tied
    }

    fn refuse_the_sheets(
        &mut self,
        group: &[&[TrackToFile]],
        tied: &Tied,
        owned: Option<(&Path, Refusal)>,
    ) {
        let sheet = tied.sheets.first().cloned().unwrap_or_default();

        for member in group {
            let Some(first) = member.first() else {
                continue;
            };
            let refusal = match &owned {
                Some((failed, refusal)) if *failed == first.path.as_path() => refusal.clone(),
                Some(_) | None => Refusal::SharesASheet {
                    sheet: sheet.clone(),
                },
            };

            self.refuse(first, refusal);
        }
    }

    fn file_together(&mut self, group: &[&[TrackToFile]], tied: &Tied) {
        let mut landing: Option<PathBuf> = None;
        let mut destinations = Vec::with_capacity(group.len());

        for member in group {
            let Some(first) = member.first() else {
                continue;
            };
            let rendered = match self.rendered(member) {
                Ok(rendered) => rendered,

                Err(refusal) => {
                    self.refuse_the_sheets(group, tied, Some((&first.path, refusal)));
                    return;
                }
            };

            if rendered.components().count() < 2 {
                self.refuse_the_sheets(group, tied, Some((&first.path, Refusal::Loose)));
                return;
            }

            let destination = as_the_volume_names_it(&first.path, first.root.join(&rendered));
            let folder = destination.parent().map(Path::to_path_buf);

            if landing.is_some() && landing != folder {
                self.refuse_the_sheets(group, tied, None);
                return;
            }

            landing = folder;
            destinations.push((first, member.len() as u32, destination));
        }

        let Some(landing) = landing else {
            return;
        };

        let moving: Vec<(&TrackToFile, u32, PathBuf)> = destinations
            .into_iter()
            .filter(|(first, _, destination)| *destination != first.path)
            .collect();
        let unchanged = (group.len() - moving.len()) as u64;

        self.plan.unchanged += unchanged;
        self.progress
            .unchanged
            .fetch_add(unchanged, Ordering::Relaxed);

        if moving.is_empty() {
            return;
        }

        let mut waits_for = Vec::new();

        for (first, _, destination) in &moving {
            match self.in_the_way(&first.path, destination) {
                Some(InTheWay::Stands(refusal)) => {
                    self.refuse_the_sheets(group, tied, Some((&first.path, refusal)));
                    return;
                }

                Some(InTheWay::MayGo(vacating)) => waits_for.push(vacating),
                None => {}
            }
        }

        let sheets: Vec<Sidecar> = tied
            .sheets
            .iter()
            .filter_map(|sheet| {
                Some(Sidecar {
                    from: sheet.clone(),
                    to: landing.join(sheet.file_name()?),
                })
            })
            .collect();

        for sheet in &sheets {
            if self.in_the_way(&sheet.from, &sheet.to).is_some() {
                let with = sheet.to.clone();

                self.refuse_the_sheets(group, tied, None);
                tracing::debug!(
                    sheet = %sheet.from.display(),
                    standing = %with.display(),
                    "a sheet naming several files has another file where it would land"
                );
                return;
            }
        }

        for (first, _, destination) in &moving {
            self.claimed.insert(destination.clone(), first.path.clone());
            self.going.insert(first.path.clone());
        }

        for sheet in &sheets {
            self.claimed.insert(sheet.to.clone(), sheet.from.clone());
            self.going.insert(sheet.from.clone());
        }

        let mut sidecars = sheets;

        for (first, _, destination) in &moving {
            sidecars.extend(self.sidecars(&first.path, destination));
            self.note_the_folder(first);
        }

        let mut members = moving.into_iter();

        let Some((first, rows, to)) = members.next() else {
            return;
        };

        self.moves.push(Planned {
            planned: Move {
                from: first.path.clone(),
                to,
                rows,
                companions: members
                    .map(|(first, rows, to)| Companion {
                        from: first.path.clone(),
                        to,
                        rows,
                    })
                    .collect(),
                sidecars,
            },
            waits_for,
        });
    }

    fn volume(&self, row: &TrackToFile) -> Volume {
        self.volumes
            .get(row.root.as_path())
            .copied()
            .unwrap_or_default()
    }

    fn rendered(&self, group: &[TrackToFile]) -> std::result::Result<PathBuf, Refusal> {
        let first = group.first().ok_or(Refusal::Unidentified)?;

        if let [only] = group {
            return self.render_for(only);
        }

        let folder = self.one_folder(group)?;
        let name = first.path.file_name().ok_or(Refusal::Unidentified)?;

        let whole = folder.join(name);

        if !self.volume(first).reach.admits(&whole) {
            return Err(Refusal::OutOfReach);
        }
        Ok(whole)
    }

    fn render_for(&self, row: &TrackToFile) -> std::result::Result<PathBuf, Refusal> {
        let volume = self.volume(row);
        self.layout.rendered_within(
            &self.named(row, extension_of(row)),
            volume.naming,
            &volume.reach,
        )
    }

    fn one_folder(&self, group: &[TrackToFile]) -> std::result::Result<PathBuf, Refusal> {
        let mut agreed: Option<PathBuf> = None;

        for row in group {
            let written = self.render_for(row)?;
            let under = written.parent().ok_or(Refusal::Unidentified)?.to_path_buf();
            match agreed {
                None => agreed = Some(under),
                Some(ref held) if *held == under => {}

                Some(ref held) => {
                    tracing::debug!(
                        track = %row.id,
                        path = %row.path.display(),
                        one = %held.display(),
                        another = %under.display(),
                        "the rows cut out of one file name two folders"
                    );
                    return Err(Refusal::Unidentified);
                }
            }
        }

        agreed.ok_or(Refusal::Unidentified)
    }

    fn named<'n>(&self, row: &'n TrackToFile, extension: Option<&'n str>) -> Named<'n> {
        Named {
            album_artist: row.album_artist.as_deref(),
            artist: row.artist.as_deref(),
            album: row.album.as_deref(),
            title: &row.title,
            year: row.year,
            disc: disc_of(row),
            discs: self.discs_of(row),
            track: row.track,
            genre: row.genre.as_deref(),
            composer: row.composer.as_deref(),
            label: row.label.as_deref(),
            codec: Some(row.codec.as_str()),
            extension,
        }
    }

    fn discs_of(&self, row: &TrackToFile) -> u32 {
        row.album_id
            .and_then(|album| self.discs.get(&album).copied())
            .unwrap_or(row.discs)
    }

    fn in_the_way(&self, from: &Path, to: &Path) -> Option<InTheWay> {
        if to
            .file_name()
            .is_some_and(|name| name.len() > COMPONENT_BYTES)
        {
            return Some(InTheWay::Stands(Refusal::Collided {
                with: to.to_path_buf(),
            }));
        }

        if let Some(winner) = self.claimed.get(to) {
            return Some(InTheWay::Stands(Refusal::Collided {
                with: winner.clone(),
            }));
        }

        fs::symlink_metadata(to).ok()?;

        if fs::symlink_metadata(from).is_err() {
            return Some(InTheWay::Stands(Refusal::SourceGone));
        }

        if file_facts::is_the_same_entry(from, to) {
            return None;
        }

        if already_copied(from, to) {
            return None;
        }

        if self.tracks.holds(to) {
            return Some(InTheWay::MayGo(to.to_path_buf()));
        }

        Some(InTheWay::Stands(Refusal::Collided {
            with: to.to_path_buf(),
        }))
    }

    fn sheets_travelling(
        &mut self,
        from: &Path,
        to: &Path,
    ) -> std::result::Result<Vec<Sidecar>, Refusal> {
        let (Some(folder), Some(landing)) = (from.parent(), to.parent()) else {
            return Ok(Vec::new());
        };
        let stem = from.file_stem().and_then(OsStr::to_str);
        let renamed = to.file_stem().and_then(OsStr::to_str);

        let mut travelling = Vec::new();

        for claiming in self.sheets_in(folder) {
            if !claiming.files.iter().any(|file| file == from) {
                continue;
            }

            let destination = match (
                stem.and_then(|stem| trailing(&claiming.sheet, stem)),
                renamed,
            ) {
                (Some(suffix), Some(renamed)) => landing.join(format!("{renamed}{suffix}")),
                _ => landing.join(claiming.sheet.file_name().unwrap_or_default()),
            };

            travelling.push(Sidecar {
                from: claiming.sheet.clone(),
                to: destination,
            });
        }

        for sheet in &travelling {
            if travelling
                .iter()
                .filter(|other| other.to == sheet.to)
                .count()
                > 1
            {
                return Err(Refusal::Collided {
                    with: sheet.to.clone(),
                });
            }

            if let Some(standing) = self.in_the_way(&sheet.from, &sheet.to) {
                let with = match standing {
                    InTheWay::Stands(Refusal::Collided { with }) => with,
                    InTheWay::Stands(_) | InTheWay::MayGo(_) => sheet.to.clone(),
                };

                return Err(Refusal::Collided { with });
            }
        }
        Ok(travelling)
    }

    fn sheets_in(&mut self, folder: &Path) -> &[Claiming] {
        if !self.sheets.contains_key(folder) {
            let files = listing(&mut self.beside, folder).files.clone();
            let mut read = Vec::new();

            for sheet in files.iter().filter(|file| scan::is_a_sheet(file)) {
                let Some(held) = scan::read_sheet(sheet) else {
                    continue;
                };
                let mut claimed = Vec::new();

                for cut in &held.files {
                    let within = the_folder_a_cue_names(folder, &cut.named);
                    let candidates = if within == folder {
                        &files
                    } else {
                        &listing(&mut self.beside, &within).files
                    };

                    claimed.extend(scan::claimed_beside(&cut.named, candidates).cloned());
                }

                read.push(Claiming {
                    sheet: sheet.clone(),
                    files: claimed,
                });
            }

            self.sheets.insert(folder.to_path_buf(), read);
        }
        self.sheets.get(folder).map_or(&[], Vec::as_slice)
    }

    fn sheet_above(&mut self, row: &TrackToFile) -> Option<PathBuf> {
        let folder = row.path.parent()?;
        let above: Vec<PathBuf> = folder
            .ancestors()
            .skip(1)
            .take(DEEPEST_FOLDER_A_SHEET_NAMES)
            .filter(|above| above.starts_with(&row.root))
            .map(Path::to_path_buf)
            .collect();

        above.iter().find_map(|above| {
            self.sheets_in(above)
                .iter()
                .find(|claiming| claiming.files.contains(&row.path))
                .map(|claiming| claiming.sheet.clone())
        })
    }

    fn sidecars(&mut self, from: &Path, to: &Path) -> Vec<Sidecar> {
        let (Some(folder), Some(stem), Some(landing), Some(renamed)) = (
            from.parent(),
            from.file_stem().and_then(OsStr::to_str),
            to.parent(),
            to.file_stem().and_then(OsStr::to_str),
        ) else {
            return Vec::new();
        };

        let claiming_elsewhere: AHashSet<PathBuf> = self
            .sheets_in(folder)
            .iter()
            .filter(|claiming| !claiming.files.is_empty())
            .map(|claiming| claiming.sheet.clone())
            .collect();
        let beside = listing(&mut self.beside, folder);
        let tracked = beside.tracked(&self.tracks);
        let longer_stems: Vec<&str> = beside
            .files
            .iter()
            .filter(|file| names_audio(file))
            .filter_map(|file| file.file_stem().and_then(OsStr::to_str))
            .filter(|other| other.len() > stem.len() && other.starts_with(stem))
            .collect();

        let candidates: Vec<PathBuf> = beside
            .files
            .iter()
            .filter(|file| !tracked.contains(file.as_path()))
            .filter(|file| !claiming_elsewhere.contains(file.as_path()))
            .filter(|file| {
                !longer_stems
                    .iter()
                    .any(|longer| trailing(file, longer).is_some())
            })
            .cloned()
            .collect();

        let mut sidecars = Vec::new();

        for file in candidates {
            let Some(suffix) = trailing(&file, stem) else {
                continue;
            };

            if self.going.contains(&file) || names_audio(&file) {
                continue;
            }

            let destination = landing.join(format!("{renamed}{suffix}"));

            if let Some(standing) = self.in_the_way(&file, &destination) {
                tracing::debug!(
                    sidecar = %file.display(),
                    destination = %destination.display(),
                    ?standing,
                    "a sidecar was left where it stands"
                );
                continue;
            }

            self.claimed.insert(destination.clone(), file.clone());
            self.going.insert(file.clone());
            sidecars.push(Sidecar {
                from: file,
                to: destination,
            });
        }

        sidecars
    }

    fn note_the_folder(&mut self, row: &TrackToFile) {
        let Some(folder) = row.path.parent() else {
            return;
        };

        if folder == row.root {
            return;
        }

        self.emptying.insert(folder.to_path_buf(), row.root.clone());
    }

    fn refuse(&mut self, row: &TrackToFile, refusal: Refusal) {
        tracing::debug!(
            track = %row.id,
            path = %row.path.display(),
            ?refusal,
            "a track was left where it stands"
        );
        self.stands(row.path.clone(), refusal);
    }

    fn stands(&mut self, from: PathBuf, refusal: Refusal) {
        counted(self.progress, &refusal);
        self.plan.refused.push(Refused { from, refusal });
    }

    fn settle(mut self) -> Result<Plan> {
        self.order_the_chains();
        self.beside.clear();
        self.sheets.clear();
        self.pictures_follow_their_folders();

        let mut folders: Vec<PathBuf> = self
            .emptying
            .iter()
            .filter(|(folder, root)| folder.as_path() != root.as_path())
            .filter(|(folder, _)| self.empties(folder))
            .map(|(folder, _)| folder.clone())
            .collect();

        folders.sort_by(|one, other| deepest_first(one, other));
        self.plan.folders = folders;
        self.tracks.failed()?;
        Ok(self.plan)
    }

    fn order_the_chains(&mut self) {
        let Parked { asked, cycles } = parked_out_of_their_cycles(mem::take(&mut self.moves));
        let mut waits = Vec::with_capacity(asked.len());
        let mut state = vec![Step::Unwalked; asked.len()];

        {
            let mut by_source: AHashMap<&Path, usize> = AHashMap::with_capacity(asked.len());

            for (at, held) in asked.iter().enumerate() {
                for (from, _) in held.planned.files() {
                    by_source.insert(from, at);
                }
            }

            for (at, held) in asked.iter().enumerate() {
                let movers: Option<Vec<usize>> = held
                    .waits_for
                    .iter()
                    .map(|standing| by_source.get(standing.as_path()).copied())
                    .collect();
                match movers {
                    Some(movers) => waits.push(movers),

                    None => {
                        waits.push(Vec::new());
                        state[at] = Step::Doomed;
                    }
                }
            }
        }

        let order = each_cycle_together(&walked(&waits, &mut state), &cycles, asked.len());
        let mut held: Vec<Option<Planned>> = asked.into_iter().map(Some).collect();
        let mut moves = Vec::with_capacity(order.len());

        for at in order {
            let taken = held[at].take().expect("a move is ordered once");

            moves.push(taken.planned);
        }

        self.plan.moves = moves;

        for left in held.into_iter().flatten() {
            for (from, _) in left.planned.files() {
                self.going.remove(from);
            }

            for sidecar in &left.planned.sidecars {
                self.going.remove(&sidecar.from);
            }

            let with = left
                .waits_for
                .into_iter()
                .next()
                .expect("a move left out of the order is one waiting on a file that stays");

            tracing::debug!(
                path = %left.planned.from.display(),
                standing = %with.display(),
                "a move waiting on a file that never goes was left where it stands"
            );

            let members: Vec<PathBuf> = left
                .planned
                .files()
                .map(|(from, _)| from.to_path_buf())
                .collect();

            for member in members {
                self.stands(member, Refusal::Collided { with: with.clone() });
            }
        }
    }

    fn pictures_follow_their_folders(&mut self) {
        let mut landings: AHashMap<PathBuf, FolderLanding> = AHashMap::new();

        for (at, planned) in self.plan.moves.iter().enumerate() {
            for (from, to) in planned.files() {
                let (Some(folder), Some(landing)) = (from.parent(), to.parent()) else {
                    continue;
                };

                landings
                    .entry(folder.to_path_buf())
                    .and_modify(|held| held.meets(landing, at))
                    .or_insert_with(|| FolderLanding::Into(landing.to_path_buf(), at));
            }
        }

        let mut landings: Vec<(PathBuf, PathBuf, usize)> = landings
            .into_iter()
            .filter_map(|(folder, landing)| match landing {
                FolderLanding::Into(into, at) if into != folder => Some((folder, into, at)),
                _ => None,
            })
            .collect();

        landings.sort();

        for (folder, into, at) in landings {
            let beside = listing(&mut self.beside, &folder);
            let tracked = beside.tracked(&self.tracks);
            let files = beside.files.clone();

            let every_track_goes = files
                .iter()
                .filter(|file| tracked.contains(file.as_path()))
                .all(|file| self.going.contains(file));

            self.beside.remove(&folder);

            if !every_track_goes {
                continue;
            }

            for picture in files {
                if !names_a_picture(&picture) || self.going.contains(&picture) {
                    continue;
                }

                let Some(name) = picture.file_name() else {
                    continue;
                };
                let destination = into.join(name);

                if self.in_the_way(&picture, &destination).is_some() {
                    tracing::debug!(
                        picture = %picture.display(),
                        destination = %destination.display(),
                        "a folder's picture was left where it stands"
                    );
                    continue;
                }

                self.claimed.insert(destination.clone(), picture.clone());
                self.going.insert(picture.clone());
                self.plan.moves[at].sidecars.push(Sidecar {
                    from: picture,
                    to: destination,
                });
            }
        }
    }

    fn empties(&self, folder: &Path) -> bool {
        let beside = Beside::of(folder);
        beside.nothing_but_files && beside.files.iter().all(|file| self.going.contains(file))
    }
}

struct Parked {
    asked: Vec<Planned>,
    cycles: Vec<Vec<usize>>,
}

fn parked_out_of_their_cycles(mut asked: Vec<Planned>) -> Parked {
    let one_step: Vec<Option<usize>> = {
        let by_source: AHashMap<&Path, usize> = asked
            .iter()
            .enumerate()
            .flat_map(|(at, held)| held.planned.files().map(move |(from, _)| (from, at)))
            .collect();
        asked
            .iter()
            .map(|held| match held.waits_for.as_slice() {
                [standing] if held.planned.companions.is_empty() => {
                    by_source.get(standing.as_path()).copied().filter(|mover| {
                        asked[*mover].planned.companions.is_empty()
                            && asked[*mover].waits_for.len() == 1
                    })
                }

                _ => None,
            })
            .collect()
    };

    let mut seen = vec![0_usize; asked.len()];
    let mut broken = Vec::new();

    for start in 0..asked.len() {
        if seen[start] != 0 {
            continue;
        }

        let walk = start + 1;
        let mut at = start;
        loop {
            if seen[at] == walk {
                broken.push(at);
                break;
            }

            if seen[at] != 0 {
                break;
            }

            seen[at] = walk;
            match one_step[at] {
                Some(next) => at = next,
                None => break,
            }
        }
    }

    let mut cycles = Vec::with_capacity(broken.len());

    for at in broken {
        let Some(parking) = a_place_to_park(&asked[at].planned.from) else {
            continue;
        };

        let mut members = vec![at];
        let mut next = one_step[at];

        while let Some(member) = next.filter(|member| *member != at) {
            members.push(member);
            next = one_step[member];
        }

        members[1..].reverse();
        members.push(asked.len());
        cycles.push(members);

        let held = &mut asked[at];

        let landing = Planned {
            planned: Move {
                from: parking.clone(),
                to: held.planned.to.clone(),
                rows: held.planned.rows,
                companions: Vec::new(),
                sidecars: mem::take(&mut held.planned.sidecars),
            },
            waits_for: mem::take(&mut held.waits_for),
        };

        held.planned.to = parking;
        asked.push(landing);
    }

    Parked { asked, cycles }
}

fn each_cycle_together(order: &[usize], cycles: &[Vec<usize>], moves: usize) -> Vec<usize> {
    let mut is_ordered = vec![false; moves];

    for &at in order {
        is_ordered[at] = true;
    }

    let mut cycle_of = vec![None; moves];

    for (number, cycle) in cycles.iter().enumerate() {
        if cycle.iter().all(|member| is_ordered[*member]) {
            for &member in cycle {
                cycle_of[member] = Some(number);
            }
        }
    }

    let mut placed = vec![false; cycles.len()];
    let mut together = Vec::with_capacity(order.len());

    for &at in order {
        match cycle_of[at] {
            None => together.push(at),

            Some(number) if !placed[number] => {
                placed[number] = true;
                together.extend_from_slice(&cycles[number]);
            }

            Some(_) => {}
        }
    }

    together
}

fn a_place_to_park(from: &Path) -> Option<PathBuf> {
    let stem = from.file_stem()?.to_str()?;
    let extension = from.extension().and_then(OsStr::to_str);
    let tail = match extension {
        Some(extension) => format!(".{PARKED}-{}.{extension}", process::id()),
        None => format!(".{PARKED}-{}", process::id()),
    };

    let named = format!(
        "{}{tail}",
        largest_prefix_within(stem, COMPONENT_BYTES.saturating_sub(tail.len()))
    );
    let parking = from.with_file_name(named);
    fs::symlink_metadata(&parking).is_err().then_some(parking)
}

fn walked(waits: &[Vec<usize>], state: &mut [Step]) -> Vec<usize> {
    let mut order = Vec::with_capacity(waits.len());

    for start in 0..waits.len() {
        if state[start] != Step::Unwalked {
            continue;
        }

        state[start] = Step::Walking;

        let mut walking: Vec<(usize, usize)> = vec![(start, 0)];

        while let Some((at, next)) = walking.last_mut() {
            let at = *at;
            let Some(&vacating) = waits[at].get(*next) else {
                walking.pop();
                state[at] = Step::Ordered;
                order.push(at);
                continue;
            };

            *next += 1;

            match state[vacating] {
                Step::Unwalked => {
                    state[vacating] = Step::Walking;
                    walking.push((vacating, 0));
                }

                Step::Ordered => {}

                Step::Walking | Step::Doomed => {
                    for (waiting, _) in walking.drain(..) {
                        state[waiting] = Step::Doomed;
                    }
                }
            }
        }
    }

    order
}

fn listing<'b>(beside: &'b mut AHashMap<PathBuf, Beside>, folder: &Path) -> &'b Beside {
    if !beside.contains_key(folder) {
        beside.insert(folder.to_path_buf(), Beside::of(folder));
    }

    beside
        .get(folder)
        .expect("the folder was listed a moment ago")
}

fn disc_of(row: &TrackToFile) -> Option<NonZeroU32> {
    disc_in(&row.path, row.disc)
}

fn disc_in(path: &Path, disc: Option<NonZeroU32>) -> Option<NonZeroU32> {
    disc.or_else(|| {
        path.parent()
            .and_then(Path::file_name)
            .and_then(OsStr::to_str)
            .and_then(scan::disc_in_folder)
    })
}

fn extension_of(row: &TrackToFile) -> Option<&str> {
    row.path.extension().and_then(OsStr::to_str)
}

fn trailing<'f>(file: &'f Path, stem: &str) -> Option<&'f str> {
    let name = file.file_name()?.to_str()?;
    let rest = name.strip_prefix(stem)?;
    rest.starts_with(EXTENSION_SEPARATOR).then_some(rest)
}

fn counted(progress: &OrganiseProgress, refusal: &Refusal) {
    match refusal {
        Refusal::Unidentified | Refusal::Loose | Refusal::OutOfReach => {
            progress.unidentified.fetch_add(1, Ordering::Relaxed)
        }

        Refusal::Collided { .. }
        | Refusal::SharesASheet { .. }
        | Refusal::NamedFromAbove { .. } => progress.collided.fetch_add(1, Ordering::Relaxed),

        Refusal::SourceGone | Refusal::Unmoved { .. } => {
            progress.failed.fetch_add(1, Ordering::Relaxed)
        }
    };
}

fn deepest_first(one: &Path, other: &Path) -> Ranking {
    other
        .components()
        .count()
        .cmp(&one.components().count())
        .then_with(|| one.cmp(other))
}

fn names_audio(file: &Path) -> bool {
    file.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            scan::AUDIO_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Landing {
    Renamed,
    Copied,
    Linked,
}

struct Renamed {
    from: PathBuf,
    to: PathBuf,
    how: Landing,
}

struct Applied {
    landed: Vec<Move>,
    refused: Vec<Refused>,
}

enum Pruning {
    Went,
    WasNotThere,
    Holds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Noting {
    Not,
    Afresh,
    After(usize),
}

impl Noting {
    const fn past(self, landed: usize) -> Self {
        match self {
            Self::Not => Self::Not,
            Self::Afresh => Self::After(landed),
            Self::After(noted) => Self::After(noted + landed),
        }
    }
}

fn apply(
    library: &Library,
    plan: &mut Plan,
    roots: &AHashSet<PathBuf>,
    progress: &OrganiseProgress,
    noting: Noting,
) {
    let asked = mem::take(&mut plan.moves);
    let cancelled = || progress.is_cancelled();

    let applied = in_batches(
        library,
        &asked,
        MOVES_PER_BATCH,
        progress,
        &cancelled,
        noting,
    );
    let landed = applied.landed;

    plan.refused.extend(applied.refused);

    if !landed.is_empty()
        && let Err(error) = library.albums_re_keyed(&landed)
    {
        tracing::warn!(
            %error,
            "an album grouped by its folder still names the folder it came out of"
        );
    }

    prune(&landed, roots, progress);
    plan.moves = landed;
}

fn in_batches(
    library: &Library,
    asked: &[Move],
    at_most: usize,
    progress: &OrganiseProgress,
    cancelled: &dyn Fn() -> bool,
    mut noting: Noting,
) -> Applied {
    let mut landed = Vec::with_capacity(asked.len());
    let mut refused = Vec::new();

    for batch in batches(asked, at_most) {
        if cancelled() {
            break;
        }

        let applied = batch_moved(library, batch, progress, cancelled, noting);

        if !applied.landed.is_empty() {
            noting = noting.past(applied.landed.len());
        }

        landed.extend(applied.landed);
        refused.extend(applied.refused);
    }

    Applied { landed, refused }
}

fn unit_length(moves: &[Move]) -> usize {
    let Some(first) = moves.first() else {
        return 0;
    };

    if !first.parks() {
        return 1;
    }

    moves
        .iter()
        .position(|planned| planned.from == first.to)
        .map_or(1, |landing| landing + 1)
}

fn batches(moves: &[Move], at_most: usize) -> Vec<&[Move]> {
    let mut batches = Vec::new();
    let mut start = 0;
    let mut at = 0;

    while at < moves.len() {
        let next = at + unit_length(&moves[at..]);

        if at > start && next - start > at_most {
            batches.push(&moves[start..at]);
            start = at;
        }

        at = next;
    }

    if start < moves.len() {
        batches.push(&moves[start..]);
    }

    batches
}

fn batch_moved(
    library: &Library,
    batch: &[Move],
    progress: &OrganiseProgress,
    cancelled: &dyn Fn() -> bool,
    noting: Noting,
) -> Applied {
    let mut made: Vec<PathBuf> = Vec::new();

    let applied = batch_landing(library, batch, progress, cancelled, noting, &mut made);

    take_back_the_empty(&made);
    applied
}

fn batch_landing(
    library: &Library,
    batch: &[Move],
    progress: &OrganiseProgress,
    cancelled: &dyn Fn() -> bool,
    noting: Noting,
    made: &mut Vec<PathBuf>,
) -> Applied {
    let mut done: Vec<Renamed> = Vec::new();
    let mut landed: Vec<Move> = Vec::new();
    let mut refused: Vec<Refused> = Vec::new();
    let mut rest = batch;

    while !rest.is_empty() {
        if cancelled() {
            break;
        }

        let (unit, after) = rest.split_at(unit_length(rest));

        rest = after;

        let mark = done.len();
        match unit_landed(library, unit, &mut done, made) {
            Ok(moved) => landed.extend(moved),

            Err(stopped) => {
                let standing = taken_back(&mut done, mark, stopped.begun);

                refused.extend(unit_refused(
                    progress,
                    unit,
                    stopped.at,
                    stopped.refusal,
                    standing.len(),
                ));
                landed.extend(standing);
            }
        }
    }

    if landed.is_empty() {
        return Applied { landed, refused };
    }

    settle(&landed, made);

    if let Err(error) = library.files_moved(&landed, noting) {
        tracing::warn!(
            %error,
            "the catalog was not rewritten, so the files it names were put back"
        );
        put_back(&done);
        progress
            .failed
            .fetch_add(landed.len() as u64, Ordering::Relaxed);
        return Applied {
            landed: Vec::new(),
            refused,
        };
    }

    left_behind(&done);
    sheets_follow_their_audio(library, &landed);

    let files = landed
        .iter()
        .filter(|planned| !planned.parks())
        .map(|planned| planned.files().count())
        .sum::<usize>();

    progress.moved.fetch_add(files as u64, Ordering::Relaxed);
    Applied { landed, refused }
}

struct Begun {
    planned: Move,
    first_step: usize,
}

impl Begun {
    fn landed_up_to(self, steps_standing: usize) -> Option<Move> {
        let steps = steps_standing
            .checked_sub(self.first_step)
            .filter(|steps| *steps > 0)?;
        let mut planned = self.planned;

        let files = 1 + planned.companions.len();

        planned.companions.truncate(steps.min(files) - 1);
        planned.sidecars.truncate(steps.saturating_sub(files));
        Some(planned)
    }
}

struct Stopped {
    at: usize,
    refusal: Refusal,
    begun: Vec<Begun>,
}

fn unit_landed(
    library: &Library,
    unit: &[Move],
    done: &mut Vec<Renamed>,
    made: &mut Vec<PathBuf>,
) -> std::result::Result<Vec<Move>, Stopped> {
    let mut begun: Vec<Begun> = Vec::with_capacity(unit.len());

    for (at, planned) in unit.iter().enumerate() {
        if let Some(refusal) = standing(planned) {
            return Err(Stopped { at, refusal, begun });
        }

        let planned = with_the_sidecars_that_can_go(planned);
        let first_step = done.len();
        let renamed = renamed_onto(library, &planned, done, made);

        begun.push(Begun {
            planned,
            first_step,
        });

        if let Err(error) = renamed {
            tracing::warn!(%error, "a track could not be moved, so what its move began is put back");
            return Err(Stopped {
                at,
                refusal: Refusal::Unmoved {
                    kind: moved_how(&error),
                },
                begun,
            });
        }
    }

    Ok(begun.into_iter().map(|begun| begun.planned).collect())
}

fn taken_back(done: &mut Vec<Renamed>, mark: usize, begun: Vec<Begun>) -> Vec<Move> {
    let standing = mark + still_standing_after_putting_back(&done[mark..]);

    done.truncate(standing);
    begun
        .into_iter()
        .filter_map(|begun| begun.landed_up_to(standing))
        .collect()
}

fn unit_refused(
    progress: &OrganiseProgress,
    unit: &[Move],
    stopped_at: usize,
    refusal: Refusal,
    landed: usize,
) -> Vec<Refused> {
    let last = unit.len() - 1;
    let is_a_cycle = last > 0;

    let carrier = |member: usize| {
        if is_a_cycle && member == 0 {
            last
        } else {
            member
        }
    };
    let failed = if is_a_cycle && stopped_at == last {
        0
    } else {
        stopped_at
    };

    (0..last.max(1))
        .filter(|member| carrier(*member) >= landed)
        .map(|member| {
            let refusal = if member == failed {
                refusal.clone()
            } else {
                Refusal::Collided {
                    with: unit[carrier(member)].to.clone(),
                }
            };

            refused_now(progress, &unit[member], refusal)
        })
        .collect()
}

fn moved_how(error: &Error) -> io::ErrorKind {
    match error {
        Error::Move { source, .. } => source.kind(),
        _ => io::ErrorKind::Other,
    }
}

fn standing(planned: &Move) -> Option<Refusal> {
    planned.files().find_map(|(from, to)| {
        if fs::symlink_metadata(from).is_err() {
            return Some(Refusal::SourceGone);
        }

        (fs::symlink_metadata(to).is_ok()
            && !is_the_same_file(from, to)
            && !already_copied(from, to))
        .then(|| Refusal::Collided {
            with: to.to_path_buf(),
        })
    })
}

fn with_the_sidecars_that_can_go(planned: &Move) -> Move {
    let mut trimmed = planned.clone();

    trimmed.sidecars.retain(|sidecar| {
        if fs::symlink_metadata(&sidecar.from).is_err() {
            tracing::debug!(sidecar = %sidecar.from.display(), "a sidecar has gone, and its track moves without it");
            return false;
        }

        if fs::symlink_metadata(&sidecar.to).is_ok() {
            tracing::debug!(sidecar = %sidecar.from.display(), with = %sidecar.to.display(), "a sidecar was left where it stands rather than renamed over a file");
            return false;
        }
        true
    });
    trimmed
}

fn refused_now(progress: &OrganiseProgress, planned: &Move, refusal: Refusal) -> Refused {
    counted(progress, &refusal);
    tracing::debug!(
        path = %planned.from.display(),
        ?refusal,
        "a track was left where it stands"
    );

    Refused {
        from: planned.from.clone(),
        refusal,
    }
}

fn renamed_onto(
    library: &Library,
    planned: &Move,
    done: &mut Vec<Renamed>,
    made: &mut Vec<PathBuf>,
) -> Result<()> {
    if let Some(folder) = planned.to.parent() {
        let fresh = not_there_yet(folder);

        fs::create_dir_all(folder).map_err(|source| Error::Move {
            op: MoveOp::MakeFolder,
            path: folder.to_path_buf(),
            source,
        })?;
        made.extend(fresh);
    }

    for (from, to) in planned.files() {
        done.push(landed_onto(library, from, to)?);
    }

    for sidecar in &planned.sidecars {
        done.push(landed_onto(library, &sidecar.from, &sidecar.to)?);
    }

    Ok(())
}

fn landed_onto(library: &Library, from: &Path, to: &Path) -> Result<Renamed> {
    if another_link_of(from, to) {
        return Ok(Renamed {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            how: Landing::Linked,
        });
    }

    let renamed = if is_the_same_file(from, to) {
        fs::rename(from, to)
    } else {
        unreplacing::renamed_over_nothing(from, to)
    };
    let how = match renamed {
        Ok(()) => Landing::Renamed,

        Err(source) if source.kind() == io::ErrorKind::CrossesDevices => {
            if !already_copied(from, to) {
                copying(library, from, to)?;
            }
            Landing::Copied
        }

        Err(source) => {
            return Err(Error::Move {
                op: MoveOp::Rename,
                path: from.to_path_buf(),
                source,
            });
        }
    };

    Ok(Renamed {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        how,
    })
}

fn copying(library: &Library, from: &Path, to: &Path) -> Result<()> {
    let staged = noted_staging(library, to)?;
    let landed = copied_whole(from, &staged).and_then(|held| {
        unreplacing::renamed_over_nothing(&staged, to)
            .map(|()| held)
            .map_err(|source| Error::Move {
                op: MoveOp::Copy,
                path: to.to_path_buf(),
                source,
            })
    });

    staged_left(library, &staged);
    landed.map(drop)
}

fn noted_staging(library: &Library, landing: &Path) -> Result<PathBuf> {
    let name = landing.file_name().unwrap_or_default();
    let staged = landing.with_file_name(naming::named_within("", name, STAGED));

    library.staging(&staged)?;
    Ok(staged)
}

pub(crate) fn staged_left(library: &Library, staged: &Path) {
    match swept(staged) {
        Ok(()) => {
            if let Err(error) = library.staged_away(staged) {
                tracing::warn!(%error, "a staging file taken away is still noted as left behind");
            }
        }

        Err(source) => {
            let error = Error::Move {
                op: MoveOp::Sweep,
                path: staged.to_path_buf(),
                source,
            };

            tracing::warn!(%error, "a staging file is left for the next run to take away");
        }
    }
}

pub(crate) fn swept(staged: &Path) -> io::Result<()> {
    let names_a_staging_file = staged
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.ends_with(STAGED) || name.ends_with(filed::STAGED_SUFFIX));
    match fs::symlink_metadata(staged) {
        Ok(held) if held.is_file() && names_a_staging_file => fs::remove_file(staged),
        Ok(_) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(source),
    }
}

pub(crate) fn sweep_what_a_dead_writer_staged(library: &Library) {
    let left = match library.staged_writes() {
        Ok(left) => left,

        Err(error) => {
            tracing::warn!(%error, "what an earlier run staged went unread");
            return;
        }
    };

    for write in left {
        if writer::writer_of(&write.path, write.pid) == Writer::Living {
            continue;
        }

        tracing::info!(
            staged = %write.path.display(),
            "taking away what a run that did not finish staged"
        );
        staged_left(library, &write.path);
    }
}

pub(crate) struct StagedWrite {
    pub path: PathBuf,
    pub pid: u32,
}

pub(crate) fn staging(tx: &Transaction<'_>, staged: &Path) -> Result<()> {
    tx.execute(
        "INSERT INTO staged_writes (path, pid) VALUES (?1, ?2)
         ON CONFLICT (path) DO UPDATE SET pid = excluded.pid",
        params![store::path_text(staged), process::id()],
    )
    .map_err(|source| Error::store(StoreOp::Insert, source))?;
    Ok(())
}

pub(crate) fn staged_away(tx: &Transaction<'_>, staged: &Path) -> Result<()> {
    tx.execute(
        "DELETE FROM staged_writes WHERE path = ?1",
        params![store::path_text(staged)],
    )
    .map_err(|source| Error::store(StoreOp::Delete, source))?;
    Ok(())
}

const MOVED_ITSELF: i64 = 0;
const MOVED_BESIDE: i64 = 1;
const CARRIED_ALONG: i64 = 2;

pub(crate) fn noted(tx: &Transaction<'_>, landed: &[Move], noting: Noting) -> Result<()> {
    match noting {
        Noting::Not => Ok(()),
        Noting::Afresh => note_organised(tx, landed),
        Noting::After(noted) => noted_from(tx, landed, noted),
    }
}

pub(crate) fn note_organised(tx: &Transaction<'_>, landed: &[Move]) -> Result<()> {
    tx.execute("DELETE FROM organised", [])
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
    noted_from(tx, landed, 0)
}

fn noted_from(tx: &Transaction<'_>, landed: &[Move], first_unit: usize) -> Result<()> {
    let mut noted = prepared(
        tx,
        "INSERT INTO organised (unit, part, rows, moved_from, moved_to)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;

    for (unit, planned) in (first_unit..).zip(landed) {
        let parts =
            iter::once((MOVED_ITSELF, planned.rows, &planned.from, &planned.to))
                .chain(planned.companions.iter().map(|companion| {
                    (MOVED_BESIDE, companion.rows, &companion.from, &companion.to)
                }))
                .chain(
                    planned
                        .sidecars
                        .iter()
                        .map(|sidecar| (CARRIED_ALONG, 0, &sidecar.from, &sidecar.to)),
                );

        for (part, rows, from, to) in parts {
            noted
                .execute(params![
                    unit as i64,
                    part,
                    i64::from(rows),
                    store::path_text(from),
                    store::path_text(to)
                ])
                .map_err(|source| Error::store(StoreOp::Insert, source))?;
        }
    }
    Ok(())
}

pub(crate) fn last_organised(connection: &Connection) -> Result<Vec<Move>> {
    let mut statement = connection
        .prepare("SELECT unit, part, rows, moved_from, moved_to FROM organised ORDER BY position")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let parts = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                store::path_of(&row.get::<_, String>(3)?),
                store::path_of(&row.get::<_, String>(4)?),
            ))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    let mut moves: Vec<(i64, Move)> = Vec::new();

    for (unit, part, rows, from, to) in parts {
        let rows = u32::try_from(rows).unwrap_or_default();
        match (part, moves.last_mut()) {
            (MOVED_BESIDE, Some((held, planned))) if *held == unit => {
                planned.companions.push(Companion { from, to, rows });
            }

            (CARRIED_ALONG, Some((held, planned))) if *held == unit => {
                planned.sidecars.push(Sidecar { from, to });
            }

            _ => moves.push((
                unit,
                Move {
                    from,
                    to,
                    rows,
                    companions: Vec::new(),
                    sidecars: Vec::new(),
                },
            )),
        }
    }
    Ok(moves.into_iter().map(|(_, planned)| planned).collect())
}

pub(crate) fn staged_writes(connection: &Connection) -> Result<Vec<StagedWrite>> {
    let mut statement = connection
        .prepare("SELECT path, pid FROM staged_writes")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    statement
        .query_map([], |row| {
            Ok(StagedWrite {
                path: store::path_of(&row.get::<_, String>(0)?),
                pid: row.get(1)?,
            })
        })
        .and_then(Iterator::collect)
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn is_the_same_file(one: &Path, other: &Path) -> bool {
    file_facts::is_the_same_entry(one, other)
}

fn listed_as_named(path: &Path) -> bool {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    fs::read_dir(folder).is_ok_and(|listed| listed.flatten().any(|entry| entry.file_name() == name))
}

fn is_the_same_folder(one: &Path, other: &Path) -> bool {
    file_facts::is_the_same_folder(one, other)
}

fn another_link_of(from: &Path, to: &Path) -> bool {
    if from == to || !is_the_same_file(from, to) {
        return false;
    }

    let (Some(from_folder), Some(to_folder)) = (from.parent(), to.parent()) else {
        return false;
    };

    if !is_the_same_folder(from_folder, to_folder) {
        return true;
    }
    from.file_name() != to.file_name() && listed_as_named(from) && listed_as_named(to)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sameness {
    Apart,
    ItsOwnName,
    AnotherName,
}

fn sameness(from: &Path, to: &Path) -> Sameness {
    if !is_the_same_file(from, to) {
        Sameness::Apart
    } else if another_link_of(from, to) {
        Sameness::AnotherName
    } else {
        Sameness::ItsOwnName
    }
}

fn as_the_volume_names_it(from: &Path, to: PathBuf) -> PathBuf {
    if to == from {
        return to;
    }

    let sameness = sameness(from, &to);
    landing_named(from, to, sameness)
}

fn landing_named(from: &Path, to: PathBuf, sameness: Sameness) -> PathBuf {
    let renamed_only_in_case = match sameness {
        Sameness::Apart => false,
        Sameness::ItsOwnName => true,
        Sameness::AnotherName => differs_only_in_case(from, &to),
    };

    if to == from || !renamed_only_in_case {
        return to;
    }
    match (from.parent(), to.file_name()) {
        (Some(folder), Some(name)) => folder.join(name),
        _ => to,
    }
}

fn differs_only_in_case(one: &Path, other: &Path) -> bool {
    match (one.to_str(), other.to_str()) {
        (Some(one), Some(other)) => one.to_lowercase() == other.to_lowercase(),
        _ => one.as_os_str().eq_ignore_ascii_case(other.as_os_str()),
    }
}

fn already_copied(from: &Path, to: &Path) -> bool {
    let (Ok(source), Ok(copy)) = (fs::symlink_metadata(from), fs::symlink_metadata(to)) else {
        return false;
    };

    let alike = source.is_file()
        && copy.is_file()
        && file_facts::volume_of(from) != file_facts::volume_of(to)
        && source.len() == copy.len()
        && source
            .modified()
            .ok()
            .is_some_and(|stamp| copy.modified().ok() == Some(stamp));
    alike && same_bytes(from, to).unwrap_or(false)
}

fn same_bytes(one: &Path, other: &Path) -> io::Result<bool> {
    let mut one = fs::File::open(one)?;
    let mut other = fs::File::open(other)?;
    let mut ours = vec![0_u8; COMPARED_AT_ONCE];
    let mut theirs = vec![0_u8; COMPARED_AT_ONCE];
    loop {
        let read = one.read(&mut ours)?;

        if read == 0 {
            return Ok(other.read(&mut theirs)? == 0);
        }

        other.read_exact(&mut theirs[..read])?;

        if ours[..read] != theirs[..read] {
            return Ok(false);
        }
    }
}

fn copied_whole(from: &Path, to: &Path) -> Result<Held> {
    let copy_failed = |source| Error::Move {
        op: MoveOp::Copy,
        path: to.to_path_buf(),
        source,
    };
    let mut source = fs::File::open(from).map_err(|source| Error::Move {
        op: MoveOp::Copy,
        path: from.to_path_buf(),
        source,
    })?;
    let stood = source.metadata().map_err(|source| Error::Move {
        op: MoveOp::Copy,
        path: from.to_path_buf(),
        source,
    })?;
    let held = Held::taken_over_closed(to).map_err(copy_failed)?;
    let mut written = held.file();

    io::copy(&mut source, &mut written)
        .and_then(|_| written.set_permissions(stood.permissions()))
        .map_err(copy_failed)?;
    carries_what_the_file_did(&stood, from, to);

    if let Ok(stamp) = stood.modified()
        && let Err(source) = written.set_modified(stamp)
    {
        let error = Error::Move {
            op: MoveOp::Stamp,
            path: to.to_path_buf(),
            source,
        };

        tracing::debug!(%error, "a copied file carries the time it was copied at");
    }

    written.sync_all().map_err(copy_failed)?;
    Ok(held)
}

fn left_behind(done: &[Renamed]) {
    for step in done
        .iter()
        .filter(|step| matches!(step.how, Landing::Copied | Landing::Linked))
    {
        if let Err(source) = fs::remove_file(&step.from) {
            let error = Error::Move {
                op: MoveOp::Discard,
                path: step.from.clone(),
                source,
            };

            tracing::warn!(
                %error,
                "a file copied onto another filesystem is still standing where it was"
            );
        }
    }
}

fn sheets_follow_their_audio(library: &Library, landed: &[Move]) {
    for planned in landed {
        for (from, to) in planned.files() {
            let (Some(named), Some(naming)) = (file_name_of(from), file_name_of(to)) else {
                continue;
            };

            if named == naming {
                continue;
            }

            for sidecar in planned
                .sidecars
                .iter()
                .filter(|sidecar| names_a_sheet(&sidecar.to))
            {
                sheet_renamed(library, &sidecar.to, named, naming);
            }
        }
    }
}

fn sheet_renamed(library: &Library, sheet: &Path, named: &str, naming: &str) {
    let held = match fs::read(sheet) {
        Ok(held) => held,

        Err(source) => {
            let error = Error::Move {
                op: MoveOp::Rewrite,
                path: sheet.to_path_buf(),
                source,
            };

            tracing::warn!(%error, "a sheet beside a renamed file still names the name it had");
            return;
        }
    };

    let Some(written) = resonate_codec::renamed_cue(&held, named, naming) else {
        tracing::debug!(
            sheet = %sheet.display(),
            named,
            "a sheet that does not name its audio exactly once is left as it was"
        );
        return;
    };

    if let Err(error) = staged_over(library, sheet, &written) {
        tracing::warn!(%error, "a sheet beside a renamed file still names the name it had");
    }
}

fn staged_over(library: &Library, sheet: &Path, written: &[u8]) -> Result<()> {
    let staged = noted_staging(library, sheet)?;
    let landing = |source| Error::Move {
        op: MoveOp::Rewrite,
        path: staged.clone(),
        source,
    };

    let held = Held::taken_over(&staged).map_err(landing)?;
    let mut file = held.file();

    let landed = file
        .write_all(written)
        .and_then(|()| {
            if let Ok(standing) = fs::metadata(sheet) {
                carries_what_the_file_did(&standing, sheet, &staged);
            }
            file.sync_all()
        })
        .map_err(landing)
        .and_then(|()| {
            fs::rename(&staged, sheet).map_err(|source| Error::Move {
                op: MoveOp::Rewrite,
                path: sheet.to_path_buf(),
                source,
            })
        });

    drop(held);

    if landed.is_ok()
        && let Some(folder) = sheet.parent()
    {
        settled_folder(folder);
    }

    staged_left(library, &staged);
    landed
}

fn file_name_of(path: &Path) -> Option<&str> {
    path.file_name().and_then(OsStr::to_str)
}

fn names_a_sheet(file: &Path) -> bool {
    file.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case(SHEET_EXTENSION))
}

fn not_there_yet(folder: &Path) -> Vec<PathBuf> {
    let mut fresh = Vec::new();
    let mut at = Some(folder);

    while let Some(step) = at.filter(|step| !step.as_os_str().is_empty() && !step.exists()) {
        fresh.push(step.to_path_buf());
        at = step.parent();
    }

    fresh
}

fn take_back_the_empty(made: &[PathBuf]) {
    let mut folders: Vec<&Path> = made.iter().map(PathBuf::as_path).collect();

    folders.sort_by(|one, other| deepest_first(one, other));
    folders.dedup();

    for folder in folders {
        let _ = taken_away(folder);
    }
}

fn put_back(done: &[Renamed]) {
    for step in done.iter().rev() {
        let _ = put_back_one(step);
    }
}

fn still_standing_after_putting_back(done: &[Renamed]) -> usize {
    for (at, step) in done.iter().enumerate().rev() {
        if !put_back_one(step) {
            return at + 1;
        }
    }
    0
}

fn put_back_one(step: &Renamed) -> bool {
    let (op, taken) = match step.how {
        Landing::Renamed => (
            MoveOp::Rename,
            unreplacing::renamed_over_nothing(&step.to, &step.from),
        ),
        Landing::Copied => (MoveOp::Discard, fs::remove_file(&step.to)),
        Landing::Linked => return true,
    };
    let Err(source) = taken else {
        return true;
    };

    let error = Error::Move {
        op,
        path: step.to.clone(),
        source,
    };

    tracing::error!(
        %error,
        stood = %step.from.display(),
        "a file this run moved is not back where it stood"
    );
    false
}

fn settle(landed: &[Move], made: &[PathBuf]) {
    for folder in folders_to_settle(landed, made) {
        settled_folder(folder);
    }
}

fn folders_to_settle<'a>(landed: &'a [Move], made: &'a [PathBuf]) -> Vec<&'a Path> {
    let mut folders: Vec<&Path> = landed
        .iter()
        .flat_map(Move::files)
        .flat_map(|(from, to)| [from.parent(), to.parent()])
        .flatten()
        .chain(made.iter().filter_map(|folder| folder.parent()))
        .filter(|folder| !folder.as_os_str().is_empty())
        .collect();

    folders.sort_by(|one, other| deepest_first(one, other));
    folders.dedup();
    folders
}

pub(crate) fn settled_folder(folder: &Path) {
    if let Err(source) = file_facts::sync_directory(folder) {
        let error = Error::Move {
            op: MoveOp::Settle,
            path: folder.to_path_buf(),
            source,
        };

        tracing::warn!(%error, "a folder this run wrote is not settled onto the disk");
    }
}

pub(crate) fn files_moved(tx: &Transaction<'_>, landed: &[Move]) -> Result<()> {
    let mut stale_lyrics = prepared(tx, "DELETE FROM lyrics_kept WHERE path = ?1")?;
    let mut stale_offsets = prepared(tx, "DELETE FROM lyrics_ahead WHERE path = ?1")?;
    let mut stale_refusals = prepared(tx, "DELETE FROM lyrics_refused WHERE path = ?1")?;
    let mut stale_retags = prepared(tx, "DELETE FROM retagged WHERE path = ?1")?;
    let mut stale_retagged_fields = prepared(tx, "DELETE FROM retagged_fields WHERE path = ?1")?;
    let mut stale_received = prepared(tx, "DELETE FROM songs_received WHERE path = ?1")?;
    let mut lyrics = prepared(tx, "UPDATE lyrics_kept SET path = ?2 WHERE path = ?1")?;
    let mut offsets = prepared(tx, "UPDATE lyrics_ahead SET path = ?2 WHERE path = ?1")?;
    let mut refusals = prepared(tx, "UPDATE lyrics_refused SET path = ?2 WHERE path = ?1")?;
    let mut tracks = prepared(tx, "UPDATE tracks SET path = ?2 WHERE path = ?1")?;
    let mut retags = prepared(tx, "UPDATE retagged SET path = ?2 WHERE path = ?1")?;
    let mut retagged_fields = prepared(tx, "UPDATE retagged_fields SET path = ?2 WHERE path = ?1")?;
    let mut entries = prepared(tx, "UPDATE playlist_entries SET path = ?2 WHERE path = ?1")?;
    let mut offered_rows = prepared(tx, "UPDATE offered_step_rows SET path = ?2 WHERE path = ?1")?;
    let mut received = prepared(tx, "UPDATE songs_received SET path = ?2 WHERE path = ?1")?;
    let mut kept = prepared(tx, "UPDATE kept_songs SET landed = ?2 WHERE landed = ?1")?;
    let mut touched = prepared(
        tx,
        "UPDATE playlists SET modified = ?2
         WHERE id IN (SELECT playlist_id FROM playlist_entries WHERE path = ?1)",
    )?;
    let moved_at = store::to_nanos(SystemTime::now());
    let mut queued = prepared(tx, "UPDATE resume_rows SET uri = ?2 WHERE uri = ?1")?;

    for (from_path, to_path) in landed.iter().flat_map(Move::files) {
        let from = store::path_text(from_path);
        let to = store::path_text(to_path);

        if from_path != to_path && names_one_file(from_path, to_path) {
            history_follows_the_file(tx, &from, &to)?;
        }

        forget_rows(tx, Forgetting::Displaced, &[Rows::AtPath(&to)])?;

        for statement in [
            &mut stale_lyrics,
            &mut stale_offsets,
            &mut stale_refusals,
            &mut stale_retags,
            &mut stale_retagged_fields,
            &mut stale_received,
        ] {
            statement
                .execute(params![to])
                .map_err(|source| Error::store(StoreOp::Delete, source))?;
        }

        for statement in [
            &mut lyrics,
            &mut offsets,
            &mut refusals,
            &mut tracks,
            &mut retags,
            &mut retagged_fields,
            &mut received,
            &mut kept,
            &mut offered_rows,
        ] {
            statement
                .execute(params![from, to])
                .map_err(|source| Error::store(StoreOp::Update, source))?;
        }

        sheeted::notes_follow_the_file(tx, from_path, to_path)?;

        let renamed = entries
            .execute(params![from, to])
            .map_err(|source| Error::store(StoreOp::Update, source))?;

        if renamed > 0 {
            touched
                .execute(params![to, moved_at])
                .map_err(|source| Error::store(StoreOp::Update, source))?;
        }

        queued
            .execute(params![
                MediaLocation::local(from_path).to_uri(),
                MediaLocation::local(to_path).to_uri()
            ])
            .map_err(|source| Error::store(StoreOp::Update, source))?;
    }

    for sidecar in landed.iter().flat_map(|moved| &moved.sidecars) {
        sheeted::notes_follow_the_sheet(tx, &sidecar.from, &sidecar.to)?;
    }

    Ok(())
}

fn history_follows_the_file(tx: &Transaction<'_>, from: &str, to: &str) -> Result<()> {
    let paired = tx
        .prepare_cached(
            "SELECT moving.id, standing.id FROM tracks standing
               JOIN tracks moving ON moving.path = ?1 AND moving.span_start = standing.span_start
              WHERE standing.path = ?2",
        )
        .and_then(|mut statement| {
            statement
                .query_map(params![from, to], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    for (moving, standing) in paired {
        copies::history_handed_over(
            tx,
            TrackId::new(moving as u64)?,
            TrackId::new(standing as u64)?,
        )?;
    }

    tx.execute(
        "UPDATE songs_received SET path = ?1 WHERE path = ?2",
        params![from, to],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    Ok(())
}

fn prepared<'t>(tx: &'t Transaction<'_>, sql: &str) -> Result<Statement<'t>> {
    tx.prepare(sql)
        .map_err(|source| Error::store(StoreOp::Prepare, source))
}

struct Sleeved {
    id: i64,
    title: String,
    key: String,
}

pub(crate) fn re_key_the_sleeves(tx: &Transaction<'_>, landed: &[Move]) -> Result<()> {
    for album in sleeved_albums(tx, landed)? {
        let Some(folder) = the_one_folder_holding(tx, album.id)? else {
            tracing::debug!(
                album = album.id,
                "an album whose tracks do not share one folder keeps the key it had"
            );
            continue;
        };

        let named = store::sleeve_key(&album.title, &folder);

        if named == album.key {
            continue;
        }

        if already_held(tx, &named, album.id)? {
            tracing::debug!(
                album = album.id,
                folder = %folder.display(),
                "another album is already keyed by the folder this one moved into"
            );
            continue;
        }

        store::re_key_album(tx, &album.key, &named)?;
    }

    Ok(())
}

fn sleeved_albums(tx: &Transaction<'_>, landed: &[Move]) -> Result<Vec<Sleeved>> {
    let mut naming = prepared(
        tx,
        "SELECT DISTINCT album_id FROM tracks WHERE path = ?1 AND album_id IS NOT NULL",
    )?;

    let mut moved: Vec<i64> = Vec::new();
    let mut counted: AHashSet<i64> = AHashSet::new();

    for (_, to) in landed.iter().flat_map(Move::files) {
        let to = store::path_text(to);
        let found = naming
            .query_map(params![to], |row| row.get::<_, i64>(0))
            .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
            .map_err(|source| Error::store(StoreOp::Query, source))?;

        for album in found {
            if counted.insert(album) {
                moved.push(album);
            }
        }
    }

    let mut held = prepared(tx, "SELECT title FROM albums WHERE id = ?1")?;
    let mut sleeved = Vec::new();

    for id in moved {
        let title = held
            .query_row(params![id], |row| row.get::<_, String>(0))
            .optional()
            .map_err(|source| Error::store(StoreOp::Query, source))?;

        let keys = store::keys_of(tx, id)?;
        let [key] = keys.as_slice() else {
            tracing::debug!(
                album = id,
                keys = keys.len(),
                "an album more than one grouping names keeps the keys it had"
            );
            continue;
        };

        if let Some(title) = title
            && store::is_keyed_by_its_folder(key)
        {
            sleeved.push(Sleeved {
                id,
                title,
                key: key.clone(),
            });
        }
    }

    Ok(sleeved)
}

fn the_one_folder_holding(tx: &Transaction<'_>, album: i64) -> Result<Option<PathBuf>> {
    let mut statement = prepared(
        tx,
        "SELECT tracks.path, roots.path FROM tracks
           JOIN roots ON roots.id = tracks.root_id
          WHERE tracks.album_id = ?1",
    )?;

    let rows = statement
        .query_map(params![album], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    let mut agreed: Option<PathBuf> = None;

    for (path, root) in rows {
        let Some(sleeve) = scan::sleeve(&store::path_of(&path), &store::path_of(&root)) else {
            return Ok(None);
        };
        match agreed {
            None => agreed = Some(sleeve),
            Some(ref held) if *held == sleeve => {}
            Some(_) => return Ok(None),
        }
    }

    Ok(agreed)
}

fn already_held(tx: &Transaction<'_>, key: &str, album: i64) -> Result<bool> {
    Ok(store::album_keyed(tx, key)?.is_some_and(|other| other != album))
}

fn prune(landed: &[Move], roots: &AHashSet<PathBuf>, progress: &OrganiseProgress) {
    let mut folders: Vec<&Path> = Vec::new();
    let mut named: AHashSet<&Path> = AHashSet::new();

    for (from, _) in landed.iter().flat_map(Move::files) {
        if let Some(folder) = from.parent()
            && named.insert(folder)
        {
            folders.push(folder);
        }
    }

    folders.sort_by(|one, other| deepest_first(one, other));

    for folder in folders {
        climb_out_of(folder, roots, progress);
    }
}

pub(crate) fn prune_the_emptied(folders: &[PathBuf], roots: &AHashSet<PathBuf>) {
    let mut deepest_first_of_each: Vec<&PathBuf> = folders.iter().collect();

    deepest_first_of_each.sort_by(|one, other| deepest_first(one, other));
    deepest_first_of_each.dedup();

    let progress = OrganiseProgress::default();

    for folder in deepest_first_of_each {
        climb_out_of(folder, roots, &progress);
    }
}

fn climb_out_of(folder: &Path, roots: &AHashSet<PathBuf>, progress: &OrganiseProgress) {
    let mut at = folder;

    while under_a_root(at, roots) {
        match taken_away(at) {
            Pruning::Went => {
                progress.pruned.fetch_add(1, Ordering::Relaxed);
            }

            Pruning::WasNotThere => {}
            Pruning::Holds => return,
        }

        let Some(up) = at.parent() else {
            return;
        };

        at = up;
    }
}

fn under_a_root(folder: &Path, roots: &AHashSet<PathBuf>) -> bool {
    !roots.contains(folder) && roots.iter().any(|root| folder.starts_with(root))
}

fn taken_away(folder: &Path) -> Pruning {
    match fs::remove_dir(folder) {
        Ok(()) => Pruning::Went,
        Err(source) if source.kind() == io::ErrorKind::NotFound => Pruning::WasNotThere,
        Err(source) if source.kind() == io::ErrorKind::DirectoryNotEmpty => Pruning::Holds,

        Err(source) => {
            let error = Error::Move {
                op: MoveOp::Prune,
                path: folder.to_path_buf(),
                source,
            };

            tracing::warn!(%error, "a folder this run emptied is still there");
            Pruning::Holds
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    use std::{
        env, slice,
        sync::atomic::{AtomicU64, Ordering as Counting},
    };

    use resonate_core::{PlaylistId, Span};

    use super::*;
    use crate::{left_alone::left_long_ago, reach::LEGACY_UNITS_AT_MOST};

    #[test]
    fn a_run_is_noted_batch_by_batch_as_its_moves_land_and_a_new_run_starts_the_note_afresh() {
        let moved = |name: &str| Move {
            from: PathBuf::from(format!("/music/{name}.flac")),
            to: PathBuf::from(format!("/music/Filed/{name}.flac")),
            rows: 1,
            companions: Vec::new(),
            sidecars: Vec::new(),
        };
        let library = Library::open_in_memory().expect("an in-memory catalog");

        library
            .files_moved(&[moved("a")], Noting::Afresh)
            .expect("the first batch landed");
        library
            .files_moved(&[moved("b")], Noting::Afresh.past(1))
            .expect("the second batch landed");

        let after_two_batches = library.last_organised().expect("the note reads");

        library
            .files_moved(&[moved("c")], Noting::Afresh)
            .expect("another run's first batch landed");

        let after_another_run = library.last_organised().expect("the note reads");

        assert_eq!(after_two_batches, vec![moved("a"), moved("b")]);
        assert_eq!(after_another_run, vec![moved("c")]);
    }

    const NOWHERE: &str = "/nowhere/resonate";

    fn gently_adrift() -> Named<'static> {
        Named {
            album_artist: Some("Example Band"),
            artist: Some("Example Band"),
            album: Some("The Lighthouse"),
            title: "Gently Adrift",
            year: Some(1979),
            disc: NonZeroU32::new(2),
            discs: 2,
            track: Some(6),
            genre: Some("Folk; Rock"),
            composer: Some("Sam Writer; Alex Other"),
            label: Some("Tide Records"),
            codec: Some("FLAC"),
            extension: Some("flac"),
        }
    }

    fn read(template: &str) -> Layout {
        Layout::read(template).expect("a layout this build writes is a layout it reads")
    }

    fn fault(template: &str) -> (usize, LayoutFault) {
        match Layout::read(template) {
            Err(Error::LayoutSyntax { at, fault }) => (at, fault),
            otherwise => panic!("{template:?} was read as {otherwise:?}"),
        }
    }

    fn rendered(layout: &Layout, named: &Named<'_>) -> String {
        layout
            .render(named, Naming::Anything)
            .expect("this layout names a destination for this track")
            .components()
            .map(|component| {
                component
                    .as_os_str()
                    .to_str()
                    .expect("a rendered path is the text it was rendered from")
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    #[test]
    fn a_playlist_row_followed_to_its_new_path_ends_what_an_undo_could_put_back() {
        let library = Library::open_in_memory().expect("an in-memory catalog");
        let row = |path: &str| crate::Cut::whole(MediaLocation::local(Path::new(path)));

        let id = library
            .start_playlist("Evening", &[row("/music/a.flac")])
            .expect("a playlist");

        library
            .add_to_playlist(id, &[row("/music/b.flac")])
            .expect("a row appended");

        library
            .files_moved(
                &[Move {
                    from: PathBuf::from("/music/a.flac"),
                    to: PathBuf::from("/music/Artist/a.flac"),
                    rows: 1,
                    companions: Vec::new(),
                    sidecars: Vec::new(),
                }],
                Noting::Not,
            )
            .expect("a move followed");

        assert!(matches!(library.undo(), Err(Error::PlaylistChanged(changed)) if changed == id));

        let paths: Vec<_> = library
            .playlist_cuts(id)
            .expect("the playlist's rows")
            .into_iter()
            .filter_map(|cut| cut.location.as_path().map(Path::to_path_buf))
            .collect();

        assert_eq!(
            paths,
            [
                PathBuf::from("/music/Artist/a.flac"),
                PathBuf::from("/music/b.flac")
            ],
            "an undo put back a path that is no longer there"
        );
        assert!(matches!(library.undo(), Err(Error::PlaylistChanged(changed)) if changed == id));
        assert_eq!(
            library.undoable(),
            None,
            "a refused step stayed to be refused again"
        );
    }

    fn moving_a_to_the_artists_folder() -> Move {
        Move {
            from: PathBuf::from("/music/a.flac"),
            to: PathBuf::from("/music/Artist/a.flac"),
            rows: 1,
            companions: Vec::new(),
            sidecars: Vec::new(),
        }
    }

    fn paths_of(library: &Library, id: PlaylistId) -> Vec<PathBuf> {
        library
            .playlist_cuts(id)
            .expect("the playlist's rows")
            .into_iter()
            .filter_map(|cut| cut.location.as_path().map(Path::to_path_buf))
            .collect()
    }

    #[test]
    fn a_row_removed_and_then_followed_to_its_new_path_is_put_back_there_by_an_undo_and_a_redo() {
        let library = Library::open_in_memory().expect("an in-memory catalog");
        let row = |path: &str| crate::Cut::whole(MediaLocation::local(Path::new(path)));

        let id = library
            .start_playlist("Evening", &[row("/music/a.flac"), row("/music/b.flac")])
            .expect("a playlist");

        library
            .remove_from_playlist(id, Span::between(0, 1))
            .expect("a row removed");

        library
            .files_moved(&[moving_a_to_the_artists_folder()], Noting::Not)
            .expect("a move followed");
        library.undo().expect("the removal is undone");

        assert_eq!(
            paths_of(&library, id),
            [
                PathBuf::from("/music/Artist/a.flac"),
                PathBuf::from("/music/b.flac")
            ],
            "an undo put back a path that is no longer there"
        );

        library.redo().expect("the removal is done again");
        library.undo().expect("and undone once more");

        assert_eq!(
            paths_of(&library, id).first(),
            Some(&PathBuf::from("/music/Artist/a.flac"))
        );
    }

    #[test]
    fn a_row_a_model_removed_and_the_catalog_then_followed_is_put_back_at_its_new_path() {
        let folder = a_folder_of_its_own();
        let database = folder.join("library.db");
        let model = Library::open(&database).expect("the model's catalog");
        let ours = Library::open(&database).expect("our catalog");
        let row = |path: &str| crate::Cut::whole(MediaLocation::local(Path::new(path)));

        let id = ours
            .start_playlist("Evening", &[row("/music/a.flac"), row("/music/b.flac")])
            .expect("a playlist");

        model.offer_edits_as_a_model();
        model
            .remove_from_playlist(id, Span::between(0, 1))
            .expect("a row removed by a model");

        ours.files_moved(&[moving_a_to_the_artists_folder()], Noting::Not)
            .expect("a move followed");

        assert_eq!(ours.take_what_a_model_offered().expect("the offer"), 1);

        ours.undo().expect("the removal is undone");

        assert_eq!(
            paths_of(&ours, id),
            [
                PathBuf::from("/music/Artist/a.flac"),
                PathBuf::from("/music/b.flac")
            ],
            "an offered step kept the path a move had taken away"
        );

        drop((model, ours));
        fs::remove_dir_all(folder).expect("the scratch folder goes");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_volume_that_says_its_own_type_is_named_in_what_that_type_takes() {
        let typed = |kind: &str| {
            let mut field = [0; 16];

            for (unit, byte) in field.iter_mut().zip(kind.bytes()) {
                *unit = std::ffi::c_char::from_ne_bytes([byte]);
            }
            Naming::of_a_volume_typed(&type_named_in(&field))
        };

        for kind in ["msdos", "exfat", "ntfs", "smbfs"] {
            assert_eq!(
                typed(kind),
                Naming::Portable,
                "a {kind} volume was named as if it took anything"
            );
        }

        for kind in ["apfs", "hfs", "nfs", ""] {
            assert_eq!(typed(kind), Naming::Anything);
        }

        assert_eq!(
            type_named_in(&[std::ffi::c_char::from_ne_bytes(*b"x"); 16]),
            "x".repeat(16),
            "a type name filling its field was read past its end or cut short"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn a_root_on_a_windows_volume_is_named_in_what_that_volume_takes() {
        let table = "/dev/nvme0n1p2 / ext4 rw,relatime 0 0\n\
                     /dev/sdb1 /run/media/me/My\\040Stick vfat rw 0 0\n\
                     /dev/sdc1 /mnt/Shared ntfs3 rw 0 0\n\
                     /dev/sdc2 /mnt/Shared/inner btrfs rw 0 0\n\
                     //nas/media /mnt/nas cifs rw 0 0\n\
                     //nas/other /mnt/other smb3 rw 0 0\n\
                     //nas/old /mnt/old smbfs rw 0 0\n";

        assert_eq!(
            Naming::in_table(table, Path::new("/run/media/me/My Stick/Music")),
            Naming::Portable
        );
        assert_eq!(
            Naming::in_table(table, Path::new("/mnt/Shared/Media")),
            Naming::Portable
        );
        assert_eq!(
            Naming::in_table(table, Path::new("/mnt/Shared/inner/Music")),
            Naming::Anything,
            "a volume mounted inside a Windows one was named by the outer one"
        );
        assert_eq!(
            Naming::in_table(table, Path::new("/home/me/Music")),
            Naming::Anything
        );

        for share in ["/mnt/nas/Music", "/mnt/other/Music", "/mnt/old/Music"] {
            assert_eq!(
                Naming::in_table(table, Path::new(share)),
                Naming::Portable,
                "a share that refuses `?` and `:` was named as if it took anything"
            );
        }
    }

    #[test]
    fn a_portable_name_writes_what_a_windows_volume_refuses_as_a_dash() {
        let title = "What's Going On? <Live: Take 2> *\\|\"";

        assert_eq!(
            as_one_component(title, COMPONENT_BYTES, Naming::Portable),
            "What's Going On- -Live- Take 2- ----"
        );
        assert_eq!(
            as_one_component(title, COMPONENT_BYTES, Naming::Anything),
            title
        );
    }

    #[test]
    fn a_portable_name_never_is_one_of_the_devices_a_windows_volume_reserves() {
        let layout = read("{artist}/{title}");
        let by = |artist: &'static str, title: &'static str| Named {
            album_artist: None,
            artist: Some(artist),
            album: None,
            title,
            year: None,
            disc: None,
            discs: 1,
            track: None,
            genre: None,
            composer: None,
            label: None,
            codec: None,
            extension: Some("flac"),
        };

        assert_eq!(
            layout.render(&by("Con", "Nul"), Naming::Portable),
            Some(PathBuf::from("Con_/Nul_.flac"))
        );
        assert_eq!(
            layout.render(&by("Aux ", "com1"), Naming::Portable),
            Some(PathBuf::from("Aux_/com1_.flac"))
        );
        assert_eq!(
            layout.render(&by("Console", "Nul Nul"), Naming::Portable),
            Some(PathBuf::from("Console/Nul Nul.flac"))
        );
        assert_eq!(
            layout.render(&by("Con", "Nul"), Naming::Anything),
            Some(PathBuf::from("Con/Nul.flac"))
        );
    }

    fn a_long_track<'t>(title: &'t str, artist: &'t str, album: &'t str) -> Named<'t> {
        Named {
            album_artist: Some(artist),
            artist: Some(artist),
            album: Some(album),
            title,
            year: None,
            disc: None,
            discs: 1,
            track: Some(3),
            genre: None,
            composer: None,
            label: None,
            codec: None,
            extension: Some("flac"),
        }
    }

    #[test]
    fn a_destination_whose_whole_path_passes_the_windows_limit_is_cut_to_fit_it_with_its_extension()
    {
        let layout = read(DEFAULT_LAYOUT);
        let reach = Reach::legacy(Path::new(r"C:\Users\someone\Music"));
        let (artist, album, title) = ("a".repeat(120), "b".repeat(120), "c".repeat(120));

        let named = a_long_track(&title, &artist, &album);

        let uncut = layout
            .render(&named, Naming::Portable)
            .expect("a destination");
        let cut = layout
            .rendered_within(&named, Naming::Portable, &reach)
            .expect("a destination within reach");

        assert!(!reach.admits(&uncut));
        assert!(reach.admits(&cut));
        assert!(cut.to_str().expect("text").ends_with(".flac"));
        assert_eq!(cut.components().count(), 3);
    }

    #[test]
    fn a_destination_that_fits_is_the_one_an_unlimited_volume_gets() {
        let layout = read(DEFAULT_LAYOUT);
        let reach = Reach::legacy(Path::new(r"C:\Music"));
        let named = a_long_track("Lantern", "Example Band", "Tideline");

        assert_eq!(
            layout
                .rendered_within(&named, Naming::Portable, &reach)
                .ok(),
            layout.render(&named, Naming::Portable)
        );
    }

    #[test]
    fn a_cut_is_weighed_after_a_device_name_is_written_apart() {
        let layout = read("{title}");
        let root_units = LEGACY_UNITS_AT_MOST - r"\Con.flac".len();
        let root = format!(r"C:\{}", "r".repeat(root_units - r"C:\".len()));
        let reach = Reach::legacy(Path::new(&root));

        let cut = layout
            .rendered_within(&a_long_track("Console", "x", "y"), Naming::Portable, &reach)
            .expect("a destination within reach");

        assert_eq!(cut, PathBuf::from("Co.flac"));
        assert!(reach.admits(&cut));
    }

    #[test]
    fn a_root_too_deep_for_even_a_letter_a_folder_leaves_the_track_where_it_stands() {
        let layout = read(DEFAULT_LAYOUT);
        let root = format!(r"C:\{}", "r".repeat(LEGACY_UNITS_AT_MOST));
        let reach = Reach::legacy(Path::new(&root));

        assert_eq!(
            layout.rendered_within(
                &a_long_track("Lantern", "Example Band", "Tideline"),
                Naming::Portable,
                &reach
            ),
            Err(Refusal::OutOfReach)
        );
    }

    #[test]
    fn a_layout_is_segments_of_literals_and_fields_and_a_field_it_does_not_know_names_what_was_written()
     {
        let layout = read("{albumartist}/{disc}{track} {title}");

        assert_eq!(layout.segments.len(), 2);
        assert_eq!(
            layout.segments[0].pieces,
            vec![Piece::Named(Field::AlbumArtist)]
        );
        assert_eq!(
            layout.segments[1].pieces,
            vec![
                Piece::Named(Field::Disc),
                Piece::Named(Field::Track),
                Piece::Literal(" ".into()),
                Piece::Named(Field::Title),
            ]
        );

        let Err(Error::UnknownLayoutField { field }) = Layout::read("{album}/{mood}") else {
            panic!("a field no track carries was read as one it does");
        };

        assert_eq!(field.as_str(), "mood");
    }

    #[test]
    fn a_layout_that_would_leave_the_root_is_refused_at_the_moment_it_is_read() {
        assert_eq!(fault(""), (0, LayoutFault::Empty));
        assert_eq!(fault("/{album}"), (0, LayoutFault::EmptySegment));
        assert_eq!(fault("{album}/"), (8, LayoutFault::EmptySegment));
        assert_eq!(fault("{album}//{title}"), (8, LayoutFault::EmptySegment));

        assert!(matches!(
            Layout::read("../{album}"),
            Err(Error::LayoutEscapes { segment: 0 })
        ));
        assert!(matches!(
            Layout::read("{album}/."),
            Err(Error::LayoutEscapes { segment: 1 })
        ));
        assert!(matches!(
            Layout::read("{album}/.."),
            Err(Error::LayoutEscapes { segment: 1 })
        ));

        let layout = read("{albumartist}/{title}");
        let mut named = gently_adrift();

        named.album_artist = Some("/etc");
        named.title = "../../passwd";

        assert_eq!(rendered(&layout, &named), "-etc/-..-passwd.flac");
    }

    #[test]
    fn a_brace_is_written_by_doubling_it_and_an_unclosed_one_is_a_fault_at_its_own_offset() {
        let layout = read("{{{album}}}");

        assert_eq!(
            layout.segments[0].pieces,
            vec![
                Piece::Literal("{".into()),
                Piece::Named(Field::Album),
                Piece::Literal("}".into()),
            ]
        );
        assert_eq!(rendered(&layout, &gently_adrift()), "{The Lighthouse}.flac");

        assert_eq!(fault("{album}/{title"), (8, LayoutFault::Unclosed));
        assert_eq!(fault("{album}/a}b"), (9, LayoutFault::Unopened));
        assert_eq!(fault("{album}/{}"), (8, LayoutFault::EmptyField));
    }

    #[test]
    fn the_default_layout_reads_back_as_the_one_this_build_ships() {
        assert_eq!(Layout::default(), read(DEFAULT_LAYOUT));
        assert_eq!(
            rendered(&Layout::default(), &gently_adrift()),
            "Example Band/The Lighthouse/2-06 Gently Adrift.flac"
        );
    }

    #[test]
    fn a_layout_writes_itself_back_as_the_template_it_was_read_from() {
        for template in [
            DEFAULT_LAYOUT,
            "{artist}/{year} {album}/{track} {title}",
            "{albumartist}/{album}/{disc}{track} {title}.{ext}",
            "{{braced}}/{album}/{title}",
            "one/two/{title}",
        ] {
            assert_eq!(read(template).to_string(), template);
            assert_eq!(read(&read(template).to_string()), read(template));
        }
    }

    #[test]
    fn every_field_the_enum_names_is_a_field_the_reader_knows() {
        for field in Field::ALL {
            assert_eq!(Field::read(field.as_str()), Some(field));

            let sharing = Field::ALL
                .into_iter()
                .filter(|other| other.as_str() == field.as_str())
                .count();

            assert_eq!(sharing, 1, "{field} is written under a name another claims");
        }

        assert_eq!(Field::read("mood"), None);
        assert_eq!(Field::read(""), None);
    }

    #[test]
    fn genre_composer_label_and_codec_are_written_from_what_the_track_holds() {
        let layout = read("{genre}/{composer}/{label}/{title} {codec}");

        assert_eq!(
            rendered(&layout, &gently_adrift()),
            "Folk/Sam Writer/Tide Records/Gently Adrift FLAC.flac"
        );

        let bare = Named {
            genre: None,
            composer: Some("; "),
            label: Some(" "),
            codec: Some("Unknown"),
            ..gently_adrift()
        };

        assert_eq!(rendered(&layout, &bare), "Gently Adrift.flac");
    }

    #[test]
    fn a_slash_or_a_refused_letter_in_a_new_field_is_written_as_a_dash() {
        let named = Named {
            genre: Some("Rock/Pop"),
            label: Some("Who? Records"),
            ..gently_adrift()
        };

        assert_eq!(
            read("{genre}/{label}/{title}").render(&named, Naming::Portable),
            Some(PathBuf::from("Rock-Pop/Who- Records/Gently Adrift.flac"))
        );
    }

    #[test]
    fn a_long_genre_is_cut_to_the_length_a_name_may_have() {
        let long = "g".repeat(400);
        let named = Named {
            genre: Some(&long),
            ..gently_adrift()
        };

        let path = read("{genre}/{title}")
            .render(&named, Naming::Anything)
            .expect("a destination");

        assert!(
            path.components()
                .all(|part| part.as_os_str().len() <= COMPONENT_BYTES)
        );
    }

    #[test]
    fn an_optional_part_is_written_only_when_every_field_inside_it_is_held() {
        let layout = read("{album}[ ({label})]/{title}[ - {genre}, {composer}]");

        assert_eq!(
            rendered(&layout, &gently_adrift()),
            "The Lighthouse (Tide Records)/Gently Adrift - Folk, Sam Writer.flac"
        );

        let unlabelled = Named {
            label: None,
            composer: None,
            ..gently_adrift()
        };

        assert_eq!(
            rendered(&layout, &unlabelled),
            "The Lighthouse/Gently Adrift.flac"
        );
    }

    #[test]
    fn a_folder_of_nothing_but_a_missing_optional_part_is_not_made() {
        let layout = read("{album}/[{label}]/{title}");
        let unlabelled = Named {
            label: None,
            ..gently_adrift()
        };

        assert_eq!(
            rendered(&layout, &unlabelled),
            "The Lighthouse/Gently Adrift.flac"
        );
        assert_eq!(
            read("{album}/[{year}]").render(
                &Named {
                    year: None,
                    ..gently_adrift()
                },
                Naming::Anything
            ),
            None
        );
    }

    #[test]
    fn the_extension_inside_a_missing_optional_part_is_appended_after_all() {
        let layout = read("{title}[ {label}.{ext}]");
        let unlabelled = Named {
            label: None,
            ..gently_adrift()
        };

        assert_eq!(rendered(&layout, &unlabelled), "Gently Adrift.flac");
        assert_eq!(
            rendered(&layout, &gently_adrift()),
            "Gently Adrift Tide Records.flac"
        );
    }

    #[test]
    fn a_long_name_with_the_extension_in_an_optional_part_keeps_its_extension() {
        let long = "t".repeat(400);
        let named = Named {
            title: &long,
            ..gently_adrift()
        };

        let written = rendered(&read("{title}[.{ext}]"), &named);

        assert_eq!(written.len(), COMPONENT_BYTES);
        assert!(written.ends_with(".flac"));
    }

    #[test]
    fn a_bracket_is_written_by_doubling_it_and_one_beside_an_optional_part_stays_outside_it() {
        let layout = read("{title} [[{year}]] [[[{label}]]]");

        assert_eq!(
            rendered(&layout, &gently_adrift()),
            "Gently Adrift [1979] [Tide Records].flac"
        );
        assert_eq!(
            rendered(
                &layout,
                &Named {
                    label: None,
                    ..gently_adrift()
                }
            ),
            "Gently Adrift [1979] [].flac"
        );
        assert_eq!(layout.to_string(), "{title} [[{year}]] [[[{label}]]]");
        assert_eq!(read(&layout.to_string()), layout);
    }

    #[test]
    fn an_optional_part_that_cannot_be_read_is_refused_each_for_its_own_reason() {
        assert!(matches!(
            Layout::read("{album}[ ({label})"),
            Err(Error::LayoutBracketUnclosed { at: 7 })
        ));
        assert!(matches!(
            Layout::read("{album}/[{genre}/]{title}"),
            Err(Error::LayoutBracketUnclosed { at: 8 })
        ));
        assert!(matches!(
            Layout::read("{album}]"),
            Err(Error::LayoutBracketUnopened { at: 7 })
        ));
        assert!(matches!(
            Layout::read("{title}[{year}[{label}]]"),
            Err(Error::LayoutOptionalNested { at: 14 })
        ));
        assert!(matches!(
            Layout::read("{title}[ live]"),
            Err(Error::LayoutOptionalNamesNoField { at: 7 })
        ));
        assert!(matches!(
            Layout::read("{title}[]"),
            Err(Error::LayoutOptionalNamesNoField { at: 7 })
        ));
    }

    #[test]
    fn a_pattern_from_before_optional_parts_keeps_its_brackets_once_upgraded() {
        for stored in [
            "{album}/{title} [{ext}]",
            "[{year}] {album}/{title}",
            "{album} [[live]]/{title}",
            "]{title}[",
        ] {
            let upgraded = read(&Layout::brackets_as_letters(stored));

            assert_eq!(
                upgraded.to_string().replace("[[", "[").replace("]]", "]"),
                stored
            );
        }

        assert_eq!(
            rendered(
                &read(&Layout::brackets_as_letters("{title} [{ext}]")),
                &gently_adrift()
            ),
            "Gently Adrift [flac]"
        );
    }

    #[test]
    fn a_pattern_told_to_another_device_is_read_as_it_was_meant_and_an_older_ones_brackets_are_letters()
     {
        let optional = read("{album}[ ({label})]/{title}");
        let letters = read("{album} [[live]]/{title}");

        assert_eq!(
            Layout::read_told(&optional.told()).ok(),
            Some(optional.clone())
        );
        assert_eq!(
            Layout::read_told(&letters.told()).ok(),
            Some(letters.clone())
        );
        assert_eq!(
            Layout::read_told("{album} [live]/{title}").ok(),
            Some(letters)
        );
        assert_eq!(read(DEFAULT_LAYOUT).told(), DEFAULT_LAYOUT);
        assert!(
            Layout::read(&optional.told()).is_err(),
            "an older build would have filed by a marker as if it were text"
        );
    }

    #[test]
    fn a_segment_that_resolves_to_nothing_is_dropped_and_a_file_name_that_does_leaves_no_destination()
     {
        let layout = read(DEFAULT_LAYOUT);
        let mut named = gently_adrift();

        named.album_artist = None;

        assert_eq!(
            rendered(&layout, &named),
            "The Lighthouse/2-06 Gently Adrift.flac"
        );

        let ending_in_a_year = read("{album}/{year}");
        let mut undated = gently_adrift();

        undated.year = None;

        assert_eq!(ending_in_a_year.render(&undated, Naming::Anything), None);
        assert_eq!(
            rendered(&ending_in_a_year, &gently_adrift()),
            "The Lighthouse/1979.flac"
        );
    }

    #[test]
    fn a_track_number_is_two_digits_and_an_unknown_one_is_nothing() {
        let layout = read("{track} {title}");
        let mut named = gently_adrift();

        assert_eq!(rendered(&layout, &named), "06 Gently Adrift.flac");

        named.track = Some(112);

        assert_eq!(rendered(&layout, &named), "112 Gently Adrift.flac");

        named.track = None;

        assert_eq!(rendered(&layout, &named), "Gently Adrift.flac");
    }

    #[test]
    fn a_disc_is_written_only_where_the_release_has_more_than_one_of_them() {
        let layout = read("{disc}{track} {title}");
        let mut named = gently_adrift();

        assert_eq!(rendered(&layout, &named), "2-06 Gently Adrift.flac");

        named.discs = 1;
        named.disc = NonZeroU32::new(1);

        assert_eq!(rendered(&layout, &named), "06 Gently Adrift.flac");

        named.discs = 2;
        named.disc = None;

        assert_eq!(rendered(&layout, &named), "06 Gently Adrift.flac");
    }

    #[test]
    fn the_extension_is_appended_only_where_the_layout_does_not_name_it() {
        let named = gently_adrift();

        assert_eq!(rendered(&read("{title}"), &named), "Gently Adrift.flac");
        assert_eq!(
            rendered(&read("{title}.{ext}"), &named),
            "Gently Adrift.flac"
        );
        assert_eq!(
            rendered(&read("{track} {title} [[{ext}]]"), &named),
            "06 Gently Adrift [flac]"
        );

        let mut unlabelled = named;

        unlabelled.extension = None;

        assert_eq!(rendered(&read("{title}"), &unlabelled), "Gently Adrift");
    }

    #[test]
    fn a_long_name_cut_to_fit_keeps_the_extension_the_layout_names() {
        let chanted = "音".repeat(300);
        let mut named = gently_adrift();

        named.title = &chanted;

        let file = rendered(&read("{title}.{ext}"), &named);

        assert!(file.ends_with(".flac"), "{file} lost its extension");
        assert!(file.len() <= COMPONENT_BYTES);
        assert_eq!(
            rendered(&read("{title}.{ext}"), &gently_adrift()),
            "Gently Adrift.flac"
        );
        assert_eq!(
            rendered(&read("{track}.{title}.{ext}"), &gently_adrift()),
            "06.Gently Adrift.flac"
        );
    }

    #[test]
    fn a_compilation_has_no_owner_to_file_under_so_its_album_folder_sits_under_the_root() {
        let named = Named {
            album_artist: None,
            artist: Some("Kylie Minogue"),
            album: Some("Now That's What I Call Music! 50"),
            title: "Can't Get You Out of My Head",
            year: Some(2001),
            disc: NonZeroU32::new(1),
            discs: 2,
            track: Some(1),
            genre: None,
            composer: None,
            label: None,
            codec: None,
            extension: Some("flac"),
        };

        let destination = read(DEFAULT_LAYOUT)
            .render(&named, Naming::Anything)
            .expect("a compilation is still filed somewhere");

        assert_eq!(
            destination,
            PathBuf::from(
                "Now That's What I Call Music! 50/1-01 Can't Get You Out of My Head.flac"
            )
        );
        assert!(!destination.starts_with("Kylie Minogue"));
    }

    #[test]
    fn a_separator_in_a_name_is_replaced_and_a_control_character_is_dropped() {
        let layout = read("{artist}/{title}");
        let mut named = gently_adrift();

        named.artist = Some("AB/CD");
        named.title = "Ba\u{7}ck in Bla\u{7f}ck\nAgain";

        assert_eq!(rendered(&layout, &named), "AB-CD/Back in BlackAgain.flac");
    }

    #[test]
    fn a_component_is_cut_to_the_bytes_a_filesystem_holds_and_never_mid_character() {
        let chanted = "音".repeat(300);
        let layout = read("{album}/{title}");
        let mut named = gently_adrift();

        named.album = Some(&chanted);
        named.title = &chanted;

        let destination = layout
            .render(&named, Naming::Anything)
            .expect("a long name is cut rather than refused");
        let mut components = destination.components();

        let folder = components
            .next()
            .expect("the album folder is the first component")
            .as_os_str()
            .to_str()
            .expect("a rendered component is the text it was rendered from");

        assert_eq!(folder.len(), 255);
        assert_eq!(folder.chars().count(), 85);

        let file = components
            .next()
            .expect("the file name is the second component")
            .as_os_str()
            .to_str()
            .expect("a rendered component is the text it was rendered from");

        assert_eq!(file.len(), 254);
        assert_eq!(file.chars().count(), 88);
        assert!(file.ends_with(".flac"));

        let cut_on_a_space = format!("{}{}", "a".repeat(249), " bbbbbbbbbb");

        named.album = Some("The Lighthouse");
        named.title = &cut_on_a_space;

        assert_eq!(
            rendered(&layout, &named),
            format!("The Lighthouse/{}.flac", "a".repeat(249))
        );
    }

    #[test]
    fn the_names_derived_beside_a_longest_name_still_fit_a_component() {
        let folder = a_folder_of_its_own();
        let longest = format!("{}.flac", "a".repeat(COMPONENT_BYTES - ".flac".len()));

        let landing = folder.join(&longest);
        let library = Library::open_in_memory().expect("an in-memory library");

        let staged = noted_staging(&library, &landing).expect("a staging name");
        let parking = a_place_to_park(&landing).expect("a free place to park");

        for derived in [&staged, &parking] {
            let name = derived.file_name().expect("a name");

            assert!(name.len() <= COMPONENT_BYTES, "{derived:?}");
            assert_eq!(derived.parent(), landing.parent());
        }

        assert!(staged.to_string_lossy().ends_with(STAGED));
        assert!(parking.to_string_lossy().ends_with(".flac"));
        assert!(
            Move {
                from: landing.clone(),
                to: parking,
                rows: 1,
                companions: Vec::new(),
                sidecars: Vec::new(),
            }
            .parks()
        );

        let shorter = folder.join("01 Lantern.flac");

        assert_eq!(
            noted_staging(&library, &shorter).expect("a staging name"),
            folder.join(format!("01 Lantern.flac{STAGED}"))
        );

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_staging_name_beside_a_longest_name_of_multibyte_letters_is_cut_on_a_letter() {
        let folder = a_folder_of_its_own();
        let longest = format!("a{}.flac", "é".repeat(124));

        assert_eq!(longest.len(), COMPONENT_BYTES - 1);

        let landing = folder.join(&longest);
        let library = Library::open_in_memory().expect("an in-memory library");

        let staged = noted_staging(&library, &landing).expect("a staging name");

        let name = staged.file_name().expect("a name");

        assert!(name.len() <= COMPONENT_BYTES);

        let text = name.to_str().expect("a name made of whole letters");

        assert!(text.ends_with(STAGED));

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_component_is_never_hidden_and_one_that_is_only_dots_or_only_spaces_resolves_to_nothing() {
        let layout = read("{album}/{title}");
        let mut named = gently_adrift();

        for nothing in ["...", "   ", "..", ".", " . "] {
            named.album = Some(nothing);

            assert_eq!(
                rendered(&layout, &named),
                "Gently Adrift.flac",
                "{nothing:?} was kept as a folder"
            );
        }

        named.album = Some("...And Justice for All");

        assert_eq!(
            rendered(&layout, &named),
            "And Justice for All/Gently Adrift.flac"
        );

        named.title = "Alive.";

        assert_eq!(rendered(&layout, &named), "And Justice for All/Alive.flac");

        named.album = Some(".38 Special");
        named.title = ". . .Hold On Loosely";

        assert_eq!(rendered(&layout, &named), "38 Special/Hold On Loosely.flac");

        named.title = "..";

        assert_eq!(layout.render(&named, Naming::Anything), None);
    }

    struct Rows(AHashSet<PathBuf>);

    impl Rows {
        fn of(rows: &[TrackToFile]) -> Self {
            Self(rows.iter().map(|row| row.path.clone()).collect())
        }
    }

    impl Tracked for Rows {
        fn among(&self, paths: &[&Path]) -> Result<AHashSet<PathBuf>> {
            Ok(paths
                .iter()
                .filter(|path| self.0.contains(**path))
                .map(|path| path.to_path_buf())
                .collect())
        }
    }

    fn row(id: u64, path: &str) -> TrackToFile {
        TrackToFile {
            id: TrackId::new(id).expect("a non-zero id"),
            path: PathBuf::from(path),
            root: PathBuf::from(NOWHERE),
            title: "Lantern".to_owned(),
            artist: Some("Example Band".to_owned()),
            album: Some("Tideline".to_owned()),
            album_id: AlbumId::new(1).ok(),
            album_artist: Some("Example Band".to_owned()),
            year: Some(1971),
            track: Some(1),
            disc: None,
            discs: 0,
            genre: None,
            composer: None,
            label: None,
            codec: Codec::Flac,
        }
    }

    fn preview(rows: &[TrackToFile], template: &str) -> (Plan, OrganiseStats) {
        let progress = OrganiseProgress::default();
        let plan = planned(rows, &read(template), &progress);
        (plan, progress.snapshot())
    }

    fn planned(rows: &[TrackToFile], layout: &Layout, progress: &OrganiseProgress) -> Plan {
        let discs: AHashMap<i64, u32> = rows
            .iter()
            .filter_map(|row| Some((row.album_id?.get() as i64, row.discs)))
            .collect();
        let tracked = Rows::of(rows);
        let mut planner = Planner::new(layout, progress, &tracked);

        for row in rows {
            planner.knows(
                &Filing {
                    path: row.path.clone(),
                    root: row.root.clone(),
                    album: row.album_id,
                    disc: row.disc,
                },
                &discs,
            );
        }

        planner
            .plan(rows, |_| Ok(Vec::new()))
            .expect("a plan of rows held in memory");
        planner.settle().expect("a plan of rows held in memory")
    }

    fn a_folder_of_its_own() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let folder = env::temp_dir().join(format!(
            "resonate-organise-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Counting::Relaxed)
        ));

        fs::create_dir_all(&folder).expect("a writable temporary directory");
        folder
    }

    #[test]
    fn a_track_already_where_the_layout_puts_it_is_counted_unchanged_and_never_planned() {
        let row = row(
            1,
            &format!("{NOWHERE}/Example Band/Tideline/01 Lantern.wav"),
        );
        let (plan, stats) = preview(slice::from_ref(&row), DEFAULT_LAYOUT);

        assert_eq!(plan.unchanged, 1);
        assert_eq!(stats.unchanged, 1);
        assert!(plan.moves.is_empty());
        assert!(plan.refused.is_empty());
    }

    #[test]
    fn a_destination_with_no_folder_between_it_and_the_root_is_refused_as_loose() {
        let row = row(1, &format!("{NOWHERE}/somewhere/whatever.wav"));
        let (plan, stats) = preview(slice::from_ref(&row), "{title}");

        assert!(plan.moves.is_empty());
        assert_eq!(
            plan.refused,
            vec![Refused {
                from: row.path.clone(),
                refusal: Refusal::Loose,
            }]
        );
        assert_eq!(stats.unidentified, 1);
    }

    #[test]
    fn a_layout_that_names_no_destination_for_a_track_leaves_it_unidentified() {
        let mut row = row(1, &format!("{NOWHERE}/somewhere/whatever.wav"));

        row.year = None;

        let (plan, stats) = preview(slice::from_ref(&row), "{album}/{year}");

        assert!(plan.moves.is_empty());
        assert_eq!(
            plan.refused,
            vec![Refused {
                from: row.path.clone(),
                refusal: Refusal::Unidentified,
            }]
        );
        assert_eq!(stats.unidentified, 1);
    }

    #[test]
    fn the_first_of_two_tracks_naming_one_destination_moves_and_the_rest_collide_with_it() {
        let rows = vec![
            row(1, &format!("{NOWHERE}/a.wav")),
            row(2, &format!("{NOWHERE}/b.wav")),
            row(3, &format!("{NOWHERE}/c.wav")),
        ];
        let (plan, stats) = preview(&rows, DEFAULT_LAYOUT);

        assert_eq!(plan.moves.len(), 1);
        assert_eq!(plan.moves[0].from, rows[0].path);
        assert_eq!(
            plan.moves[0].to,
            PathBuf::from(format!("{NOWHERE}/Example Band/Tideline/01 Lantern.wav"))
        );
        assert_eq!(
            plan.refused,
            vec![
                Refused {
                    from: rows[1].path.clone(),
                    refusal: Refusal::Collided {
                        with: rows[0].path.clone()
                    },
                },
                Refused {
                    from: rows[2].path.clone(),
                    refusal: Refusal::Collided {
                        with: rows[0].path.clone()
                    },
                },
            ]
        );
        assert_eq!(stats.collided, 2);
    }

    fn planned_beside(
        rows: &[TrackToFile],
        blind: fn(&Path) -> bool,
        progress: &OrganiseProgress,
    ) -> Plan {
        let layout = read(DEFAULT_LAYOUT);
        let discs = AHashMap::new();
        let tracked = Rows::of(rows);

        let mut planner = Planner::new(&layout, progress, &tracked);

        planner.claimed.blind = blind;

        for row in rows {
            planner.knows(
                &Filing {
                    path: row.path.clone(),
                    root: row.root.clone(),
                    album: row.album_id,
                    disc: row.disc,
                },
                &discs,
            );
        }

        planner
            .plan(rows, |_| Ok(Vec::new()))
            .expect("a plan of rows held in memory");
        planner.settle().expect("a plan of rows held in memory")
    }

    #[test]
    fn a_planner_keeps_the_listings_of_the_folders_around_the_track_it_is_on_and_no_path_it_filed()
    {
        let folder = a_folder_of_its_own();

        for name in ["a", "b", "b/c", "d"] {
            fs::create_dir_all(folder.join(name)).expect("a folder");
        }

        let paths = ["a/one.wav", "b/c/two.wav", "b/three.wav", "d/four.wav"];
        let rows: Vec<TrackToFile> = paths
            .iter()
            .enumerate()
            .map(|(at, path)| {
                let path = folder.join(path);

                fs::write(&path, b"RIFF").expect("a file");
                TrackToFile {
                    root: folder.clone(),
                    track: Some(at as u32 + 1),
                    ..row(at as u64 + 1, &path.to_string_lossy())
                }
            })
            .collect();

        let layout = read(DEFAULT_LAYOUT);
        let progress = OrganiseProgress::default();
        let tracked = Rows::of(&rows);

        let mut planner = Planner::new(&layout, &progress, &tracked);

        planner
            .plan(&rows[..3], |_| Ok(Vec::new()))
            .expect("a page of rows held in memory");

        let listed: AHashSet<&Path> = planner.beside.keys().map(PathBuf::as_path).collect();

        assert!(listed.contains(folder.join("b").as_path()));
        assert!(!listed.contains(folder.join("a").as_path()));
        assert!(!listed.contains(folder.join("b/c").as_path()));

        planner
            .plan(&rows[3..], |_| Ok(Vec::new()))
            .expect("a last page of rows held in memory");

        let listed: AHashSet<&Path> = planner.beside.keys().map(PathBuf::as_path).collect();

        assert_eq!(
            listed,
            AHashSet::from_iter([folder.as_path(), folder.join("d").as_path()])
        );
        assert!(planner.filed.is_empty());

        let settled = planner.settle().expect("a plan of rows held in memory");

        assert_eq!(settled.moves.len(), 4);

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn two_destinations_differing_in_case_collide_in_the_preview_on_a_volume_blind_to_case() {
        let first = row(1, &format!("{NOWHERE}/a.wav"));
        let mut second = row(2, &format!("{NOWHERE}/b.wav"));

        second.title = "LANTERN".to_owned();

        let rows = [first, second];

        let blind = planned_beside(&rows, |_| true, &OrganiseProgress::default());
        let sensitive = planned_beside(&rows, |_| false, &OrganiseProgress::default());

        assert_eq!(blind.moves.len(), 1);
        assert_eq!(
            blind.refused,
            vec![Refused {
                from: rows[1].path.clone(),
                refusal: Refusal::Collided {
                    with: rows[0].path.clone()
                },
            }]
        );
        assert_eq!(sensitive.moves.len(), 2);
        assert!(sensitive.refused.is_empty());
    }

    #[test]
    fn a_folder_is_blind_to_case_when_its_flipped_name_is_the_same_file() {
        let folder = a_folder_of_its_own();

        fs::write(folder.join("Lantern.wav"), b"").expect("a file");

        let sensitive = !fs::exists(folder.join("lANTERN.WAV")).expect("the folder answers");

        assert_eq!(case_blind_beside(&folder), !sensitive);
        assert_eq!(case_flipped("Lantern.wav").as_deref(), Some("lANTERN.WAV"));
        assert_eq!(case_flipped("1234"), None);

        fs::remove_dir_all(&folder).expect("the folder goes");
    }

    const CASEFOLD_AT: &str = "RESONATE_CASEFOLD_AT";
    const NO_CASEFOLD_VOLUME: i32 = 77;
    const MOUNT_CASEFOLD_VOLUME: &str = "mount -t tmpfs -o casefold tmpfs \"$1\" \
        && mkdir \"$1/blind\" \"$1/plain\" \
        && chattr +F \"$1/blind\" \
        || exit 77; \
        export RESONATE_CASEFOLD_AT=\"$1\"; shift; exec \"$@\"";

    fn ran_on_a_casefold_volume() -> bool {
        if env::var_os(CASEFOLD_AT).is_some() {
            return false;
        }

        let this_test = std::thread::current()
            .name()
            .expect("a test runs on a thread named for it")
            .to_owned();

        let volume = a_folder_of_its_own();
        let ran = std::process::Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount", "sh", "-c"])
            .arg(MOUNT_CASEFOLD_VOLUME)
            .arg("sh")
            .arg(&volume)
            .arg(env::current_exe().expect("the test binary"))
            .args([this_test.as_str(), "--exact", "--nocapture"])
            .output();

        fs::remove_dir_all(&volume).expect("the mount point goes");
        match ran {
            Ok(ran) if ran.status.code() == Some(0) => {
                let said = String::from_utf8_lossy(&ran.stdout);

                print!("{said}");

                assert!(
                    said.contains(" 1 passed;"),
                    "{this_test} was not found to run on a casefold volume"
                );
                true
            }

            Ok(ran) if ran.status.code() == Some(NO_CASEFOLD_VOLUME) => {
                eprintln!("skipped: no casefold tmpfs to mount in a user namespace");
                true
            }

            Ok(ran) => {
                let status = ran.status;

                let refused = std::process::Command::new("unshare")
                    .args(["--user", "--map-root-user", "--mount", "true"])
                    .status()
                    .is_ok_and(|status| !status.success());

                assert!(refused, "the run on a casefold volume failed: {status}");

                eprintln!("skipped: no user namespace to mount a volume in");
                true
            }

            Err(_) => {
                eprintln!("skipped: no unshare to mount a casefold volume with");
                true
            }
        }
    }

    fn rows_colliding_in_case_under(root: &Path) -> Vec<TrackToFile> {
        let mut first = row(1, &format!("{}/a.wav", root.display()));

        first.root = root.to_path_buf();

        let mut second = row(2, &format!("{}/b.wav", root.display()));

        second.root = root.to_path_buf();
        second.title = "LANTERN".to_owned();
        vec![first, second]
    }

    #[test]
    fn a_casefold_folder_collides_names_differing_in_case_beside_one_that_does_not() {
        if ran_on_a_casefold_volume() {
            return;
        }

        let volume = PathBuf::from(env::var_os(CASEFOLD_AT).expect("the casefold volume"));
        let blind = volume.join("blind");
        let sensitive = volume.join("plain");

        for folder in [&blind, &sensitive] {
            fs::write(folder.join("Lantern.wav"), b"").expect("a file");
        }

        assert!(case_blind_beside(&blind));
        assert!(!case_blind_beside(&sensitive));

        let in_the_blind = planned(
            &rows_colliding_in_case_under(&blind),
            &read(DEFAULT_LAYOUT),
            &OrganiseProgress::default(),
        );
        let in_the_sensitive = planned(
            &rows_colliding_in_case_under(&sensitive),
            &read(DEFAULT_LAYOUT),
            &OrganiseProgress::default(),
        );

        assert_eq!(in_the_blind.moves.len(), 1);
        assert_eq!(in_the_blind.refused.len(), 1);
        assert!(matches!(
            in_the_blind.refused[0].refusal,
            Refusal::Collided { .. }
        ));
        assert_eq!(in_the_sensitive.moves.len(), 2);
        assert!(in_the_sensitive.refused.is_empty());
    }

    #[test]
    fn the_rows_cut_out_of_one_file_file_it_by_their_folder_and_leave_it_the_name_it_has() {
        let mut first = row(1, &format!("{NOWHERE}/rips/Tideline.wav"));

        first.title = "Small Mercies".to_owned();

        let mut second = row(2, &format!("{NOWHERE}/rips/Tideline.wav"));

        second.title = "Lantern".to_owned();
        second.track = Some(6);

        let (plan, stats) = preview(&[first, second], DEFAULT_LAYOUT);

        assert_eq!(stats.unidentified, 0);
        assert_eq!(plan.moves.len(), 1);
        assert_eq!(
            plan.moves[0].to,
            PathBuf::from(format!("{NOWHERE}/Example Band/Tideline/Tideline.wav"))
        );
        assert_eq!(plan.moves[0].rows, 2);
    }

    #[test]
    fn the_rows_cut_out_of_one_file_that_name_two_folders_leave_it_unidentified() {
        let first = row(1, &format!("{NOWHERE}/rips/Tideline.wav"));
        let mut second = row(2, &format!("{NOWHERE}/rips/Tideline.wav"));

        second.album = Some("Hidden by Fog".to_owned());

        let (plan, stats) = preview(&[first, second], DEFAULT_LAYOUT);

        assert!(plan.moves.is_empty());
        assert_eq!(plan.refused.len(), 1);
        assert_eq!(plan.refused[0].refusal, Refusal::Unidentified);
        assert_eq!(stats.unidentified, 1);
    }

    #[test]
    fn a_folder_spelling_a_disc_names_the_disc_where_no_tag_does() {
        let mut first = row(1, &format!("{NOWHERE}/The Lighthouse/CD1/a.wav"));

        first.title = "Open the Gate".to_owned();

        let mut second = row(2, &format!("{NOWHERE}/The Lighthouse/CD2/b.wav"));

        second.title = "Another Door".to_owned();

        let (plan, _) = preview(&[first, second], DEFAULT_LAYOUT);

        assert_eq!(
            plan.moves
                .iter()
                .map(|planned| planned.to.clone())
                .collect::<Vec<_>>(),
            vec![
                PathBuf::from(format!(
                    "{NOWHERE}/Example Band/Tideline/1-01 Open the Gate.wav"
                )),
                PathBuf::from(format!(
                    "{NOWHERE}/Example Band/Tideline/2-01 Another Door.wav"
                )),
            ]
        );
    }

    #[test]
    fn a_destination_another_file_already_holds_collides_and_a_source_that_has_gone_fails() {
        let folder = a_folder_of_its_own();

        fs::create_dir_all(folder.join("Tideline")).expect("a writable temporary directory");
        fs::write(folder.join("Tideline/Lantern.wav"), b"held").expect("a writable temporary file");
        fs::write(folder.join("here.wav"), b"standing").expect("a writable temporary file");

        let mut standing = row(1, "");

        standing.root = folder.clone();
        standing.path = folder.join("here.wav");

        let (plan, stats) = preview(slice::from_ref(&standing), "{album}/{title}");

        assert!(plan.moves.is_empty());
        assert_eq!(
            plan.refused,
            vec![Refused {
                from: standing.path.clone(),
                refusal: Refusal::Collided {
                    with: folder.join("Tideline/Lantern.wav")
                },
            }]
        );
        assert_eq!(stats.collided, 1);

        let mut gone = standing.clone();

        gone.path = folder.join("gone.wav");

        let (plan, stats) = preview(slice::from_ref(&gone), "{album}/{title}");

        assert!(plan.moves.is_empty());
        assert_eq!(
            plan.refused,
            vec![Refused {
                from: gone.path.clone(),
                refusal: Refusal::SourceGone,
            }]
        );
        assert_eq!(stats.failed, 1);

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_file_beside_a_track_that_shares_its_name_travels_with_it_and_empties_the_folder() {
        let folder = a_folder_of_its_own();
        let rips = folder.join("rips");

        fs::create_dir_all(&rips).expect("a writable temporary directory");
        fs::write(rips.join("Tideline.wav"), b"audio").expect("a writable temporary file");
        fs::write(rips.join("Tideline.cue"), b"sheet").expect("a writable temporary file");
        fs::write(rips.join("Tideline.wav.log"), b"rip").expect("a writable temporary file");
        fs::write(rips.join("Tidelinesome.txt"), b"another").expect("a writable temporary file");

        let mut track = row(1, "");

        track.root = folder.clone();
        track.path = rips.join("Tideline.wav");

        let (plan, _) = preview(slice::from_ref(&track), DEFAULT_LAYOUT);

        let landing = folder.join("Example Band/Tideline");

        assert_eq!(plan.moves.len(), 1);
        assert_eq!(
            plan.moves[0].sidecars,
            vec![
                Sidecar {
                    from: rips.join("Tideline.cue"),
                    to: landing.join("01 Lantern.cue"),
                },
                Sidecar {
                    from: rips.join("Tideline.wav.log"),
                    to: landing.join("01 Lantern.wav.log"),
                },
            ]
        );
        assert!(
            plan.folders.is_empty(),
            "a folder still holding a file nothing moves is not one the moves empty"
        );

        fs::remove_file(rips.join("Tidelinesome.txt")).expect("the odd file goes away");

        let (plan, _) = preview(slice::from_ref(&track), DEFAULT_LAYOUT);

        assert_eq!(plan.folders, vec![rips.clone()]);

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_track_moving_onto_a_file_that_is_itself_moving_is_ordered_behind_it() {
        let folder = a_folder_of_its_own();

        fs::create_dir_all(folder.join("Tideline")).expect("a writable temporary directory");
        fs::write(folder.join("Tideline/Lantern.wav"), b"held").expect("a writable temporary file");
        fs::write(folder.join("here.wav"), b"standing").expect("a writable temporary file");

        let mut arriving = row(1, "");

        arriving.root = folder.clone();
        arriving.path = folder.join("here.wav");

        let mut vacating = row(2, "");

        vacating.root = folder.clone();
        vacating.path = folder.join("Tideline/Lantern.wav");
        vacating.title = "Paper Boats".to_owned();

        let (plan, stats) = preview(&[arriving.clone(), vacating.clone()], "{album}/{title}");

        assert!(
            plan.refused.is_empty(),
            "a chain was refused rather than ordered"
        );
        assert_eq!(stats.collided, 0);
        assert_eq!(
            plan.moves
                .iter()
                .map(|planned| (planned.from.clone(), planned.to.clone()))
                .collect::<Vec<_>>(),
            vec![
                (
                    vacating.path.clone(),
                    folder.join("Tideline/Paper Boats.wav")
                ),
                (arriving.path.clone(), folder.join("Tideline/Lantern.wav")),
            ]
        );

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    fn unit(from: &str, to: &str, sidecars: &[(&str, &str)]) -> Move {
        Move {
            from: PathBuf::from(from),
            to: PathBuf::from(to),
            rows: 1,
            companions: Vec::new(),
            sidecars: sidecars
                .iter()
                .map(|(from, to)| Sidecar {
                    from: PathBuf::from(from),
                    to: PathBuf::from(to),
                })
                .collect(),
        }
    }

    #[test]
    fn a_unit_put_back_without_a_sidecar_that_had_gone_leaves_the_note() {
        let first = unit(
            "/a/one.flac",
            "/b/one.flac",
            &[("/a/one.lrc", "/b/one.lrc")],
        );
        let second = unit("/a/two.flac", "/b/two.flac", &[]);
        let trimmed = unit("/b/one.flac", "/a/one.flac", &[]);

        let left = still_to_walk_back(vec![first, second.clone()], &[trimmed]);

        assert_eq!(left, vec![second]);
    }

    fn ordered(waits: &[Vec<usize>]) -> (Vec<usize>, Vec<Step>) {
        let mut state = vec![Step::Unwalked; waits.len()];

        let order = walked(waits, &mut state);
        (order, state)
    }

    #[test]
    fn a_move_waiting_on_several_is_ordered_behind_every_one_of_them() {
        let (order, state) = ordered(&[vec![1, 2], vec![], vec![1]]);

        assert_eq!(order, vec![1, 2, 0]);
        assert!(state.iter().all(|step| *step == Step::Ordered));
    }

    #[test]
    fn a_move_waiting_on_a_cycle_is_left_out_with_every_move_in_it() {
        let (order, state) = ordered(&[vec![1], vec![2], vec![1], vec![]]);

        assert_eq!(order, vec![3]);
        assert_eq!(
            state,
            vec![Step::Doomed, Step::Doomed, Step::Doomed, Step::Ordered]
        );
    }

    #[test]
    fn a_move_waiting_on_one_the_walk_already_doomed_is_doomed_too() {
        let mut state = vec![Step::Doomed, Step::Unwalked, Step::Unwalked];

        let order = walked(&[vec![], vec![0], vec![]], &mut state);

        assert_eq!(order, vec![2]);
        assert_eq!(state[1], Step::Doomed);
    }

    #[test]
    fn two_tracks_moving_onto_each_other_trade_places_through_a_parked_name() {
        let folder = a_folder_of_its_own();

        fs::create_dir_all(folder.join("Tideline")).expect("a writable temporary directory");

        for named in ["Lantern", "Paper Boats"] {
            fs::write(folder.join(format!("Tideline/{named}.wav")), b"held")
                .expect("a writable temporary file");
        }

        let mut one = row(1, "");

        one.root = folder.clone();
        one.path = folder.join("Tideline/Lantern.wav");
        one.title = "Paper Boats".to_owned();

        let mut other = row(2, "");

        other.root = folder.clone();
        other.path = folder.join("Tideline/Paper Boats.wav");
        other.title = "Lantern".to_owned();

        let (plan, stats) = preview(&[one.clone(), other.clone()], "{album}/{title}");

        assert!(plan.refused.is_empty(), "{:?}", plan.refused);
        assert_eq!(stats.collided, 0);

        let parked = folder.join(format!("Tideline/Lantern.{PARKED}-{}.wav", process::id()));
        let steps: Vec<(PathBuf, PathBuf)> = plan
            .moves
            .iter()
            .map(|planned| (planned.from.clone(), planned.to.clone()))
            .collect();

        assert_eq!(
            steps,
            vec![
                (one.path.clone(), parked.clone()),
                (other.path.clone(), one.path.clone()),
                (parked, other.path.clone()),
            ]
        );

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_track_moving_onto_a_file_that_is_already_where_it_belongs_collides_with_it() {
        let folder = a_folder_of_its_own();

        fs::create_dir_all(folder.join("Tideline")).expect("a writable temporary directory");
        fs::write(folder.join("Tideline/Lantern.wav"), b"held").expect("a writable temporary file");
        fs::write(folder.join("here.wav"), b"standing").expect("a writable temporary file");

        let mut arriving = row(1, "");

        arriving.root = folder.clone();
        arriving.path = folder.join("here.wav");

        let mut standing = row(2, "");

        standing.root = folder.clone();
        standing.path = folder.join("Tideline/Lantern.wav");

        let (plan, stats) = preview(&[arriving.clone(), standing.clone()], "{album}/{title}");

        assert!(plan.moves.is_empty());
        assert_eq!(plan.unchanged, 1);
        assert_eq!(
            plan.refused,
            vec![Refused {
                from: arriving.path.clone(),
                refusal: Refusal::Collided {
                    with: standing.path.clone()
                },
            }]
        );
        assert_eq!(stats.collided, 1);

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    #[cfg(unix)]
    fn a_destination_that_is_the_track_itself_under_another_case_is_never_a_collision() {
        let folder = a_folder_of_its_own();

        fs::create_dir_all(folder.join("tideline")).expect("a writable temporary directory");
        fs::create_dir_all(folder.join("Tideline")).expect("a writable temporary directory");
        fs::write(folder.join("tideline/lantern.wav"), b"held").expect("a writable temporary file");
        fs::write(folder.join("tideline/Time.wav"), b"held").expect("a writable temporary file");

        for (spelled, as_the_layout_spells_it) in [
            ("tideline/lantern.wav", "Tideline/Lantern.wav"),
            ("tideline/Time.wav", "Tideline/Time.wav"),
        ] {
            let named_twice =
                fs::hard_link(folder.join(spelled), folder.join(as_the_layout_spells_it));

            assert!(
                named_twice
                    .as_ref()
                    .err()
                    .is_none_or(|error| error.kind() == std::io::ErrorKind::AlreadyExists),
                "a second name for a temporary file: {named_twice:?}"
            );
        }

        let mut slow_water = row(1, "");

        slow_water.root = folder.clone();
        slow_water.path = folder.join("tideline/lantern.wav");

        let mut time = row(2, "");

        time.root = folder.clone();
        time.path = folder.join("tideline/Time.wav");
        time.title = "Time".to_owned();
        time.album_id = AlbumId::new(2).ok();

        let (plan, stats) = preview(&[slow_water.clone(), time], "{album}/{title}");

        assert!(plan.refused.is_empty(), "{:?}", plan.refused);
        assert_eq!(stats.collided, 0);
        assert_eq!(
            plan.unchanged, 1,
            "a track named as the layout names it was moved"
        );
        assert_eq!(
            plan.moves
                .iter()
                .map(|planned| (planned.from.clone(), planned.to.clone()))
                .collect::<Vec<_>>(),
            vec![(slow_water.path.clone(), folder.join("tideline/Lantern.wav"))],
            "a folder differing only in case was moved into rather than kept"
        );

        let onto_itself = Move {
            from: slow_water.path.clone(),
            to: folder.join("Tideline/Lantern.wav"),
            rows: 1,
            companions: Vec::new(),
            sidecars: Vec::new(),
        };

        assert_eq!(standing(&onto_itself), None);

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn only_a_destination_the_volume_folds_onto_the_track_is_kept_in_the_tracks_own_folder() {
        let from = PathBuf::from(format!("{NOWHERE}/downloads/lantern.wav"));
        let filed = PathBuf::from(format!("{NOWHERE}/Example Band/Tideline/02 Lantern.wav"));
        let recased = PathBuf::from(format!("{NOWHERE}/Downloads/Lantern.wav"));
        let in_its_own_folder = PathBuf::from(format!("{NOWHERE}/downloads/Lantern.wav"));

        assert_eq!(
            landing_named(&from, filed.clone(), Sameness::AnotherName),
            filed,
            "a second name elsewhere was renamed in its own folder rather than filed"
        );
        assert_eq!(landing_named(&from, filed.clone(), Sameness::Apart), filed);
        assert_eq!(
            landing_named(&from, filed.clone(), Sameness::ItsOwnName),
            PathBuf::from(format!("{NOWHERE}/downloads/02 Lantern.wav")),
            "the track's own entry under another spelling left its folder"
        );
        assert_eq!(
            landing_named(&from, recased.clone(), Sameness::AnotherName),
            in_its_own_folder,
            "a destination differing only in case left the track's folder"
        );
        assert_eq!(
            landing_named(&from, recased.clone(), Sameness::ItsOwnName),
            in_its_own_folder
        );
        assert_eq!(
            landing_named(&from, recased.clone(), Sameness::Apart),
            recased
        );
        assert_eq!(
            landing_named(&from, from.clone(), Sameness::ItsOwnName),
            from
        );
    }

    #[test]
    fn a_casefold_folder_renames_a_track_only_in_case_in_place_and_files_a_second_name_elsewhere() {
        if ran_on_a_casefold_volume() {
            return;
        }

        let blind =
            PathBuf::from(env::var_os(CASEFOLD_AT).expect("the casefold volume")).join("blind");
        let spelled = blind.join("tideline/lantern.wav");
        let filed = blind.join("Tideline/Lantern.wav");
        let downloaded = blind.join("downloads/lantern.wav");

        fs::create_dir_all(blind.join("tideline")).expect("a folder on the volume");
        fs::create_dir_all(blind.join("downloads")).expect("a folder on the volume");
        fs::write(&spelled, b"held").expect("a file on the volume");
        fs::hard_link(&spelled, &downloaded).expect("a second name on the volume");

        assert_eq!(sameness(&spelled, &filed), Sameness::ItsOwnName);
        assert_eq!(sameness(&downloaded, &spelled), Sameness::AnotherName);
        assert_eq!(
            as_the_volume_names_it(&spelled, filed),
            blind.join("tideline/Lantern.wav")
        );
        assert_eq!(
            as_the_volume_names_it(&downloaded, spelled.clone()),
            spelled
        );
    }

    #[test]
    fn a_name_in_another_folder_is_another_name_of_the_file_and_a_copy_is_apart() {
        let folder = a_folder_of_its_own();
        let filed = folder.join("Tideline/02 Lantern.wav");
        let downloaded = folder.join("downloads/lantern.wav");
        let copied = folder.join("downloads/copy.wav");

        fs::create_dir_all(folder.join("Tideline")).expect("a writable temporary directory");
        fs::create_dir_all(folder.join("downloads")).expect("a writable temporary directory");
        fs::write(&filed, b"held").expect("a writable temporary file");
        fs::hard_link(&filed, &downloaded).expect("a second name for a temporary file");
        fs::write(&copied, b"held").expect("a writable temporary file");

        assert_eq!(sameness(&downloaded, &filed), Sameness::AnotherName);
        assert_eq!(sameness(&copied, &filed), Sameness::Apart);
        assert_eq!(as_the_volume_names_it(&downloaded, filed.clone()), filed);

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_track_landing_on_another_name_of_its_own_file_keeps_that_name_and_lets_the_old_one_go() {
        let folder = a_folder_of_its_own();
        let from = folder.join("old.wav");
        let to = folder.join("new.wav");

        fs::write(&from, b"held").expect("a writable temporary file");
        fs::hard_link(&from, &to).expect("a second name for a temporary file");

        let library = Library::open_in_memory().expect("a catalog in memory");

        let landed = landed_onto(&library, &from, &to).expect("the track lands");
        let linked = landed.how == Landing::Linked;

        left_behind(&[landed]);

        assert!(linked, "a second name of the same file was renamed onto");
        assert!(!from.exists(), "the old name was left standing");
        assert_eq!(fs::read(&to).expect("the new name stands"), b"held");

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_file_appearing_where_a_track_lands_is_never_renamed_over() {
        let folder = a_folder_of_its_own();
        let from = folder.join("moving.wav");
        let to = folder.join("appeared.wav");

        fs::write(&from, b"moving").expect("a writable temporary file");
        fs::write(&to, b"appeared").expect("a writable temporary file");

        let library = Library::open_in_memory().expect("a catalog in memory");

        let refused = landed_onto(&library, &from, &to);

        assert!(
            matches!(&refused, Err(Error::Move { source, .. }) if source.kind() == io::ErrorKind::AlreadyExists),
            "a file that appeared was renamed over"
        );
        assert_eq!(fs::read(&to).expect("still standing"), b"appeared");
        assert_eq!(fs::read(&from).expect("still standing"), b"moving");

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_preview_names_the_folders_it_would_empty_deepest_first() {
        let folder = a_folder_of_its_own();
        let set = folder.join("The Lighthouse");

        for disc in ["CD1", "CD2"] {
            fs::create_dir_all(set.join(disc)).expect("a writable temporary directory");
            fs::write(set.join(disc).join("a.wav"), b"audio").expect("a writable temporary file");
        }

        let mut rows = Vec::new();

        for (id, disc) in ["CD1", "CD2"].into_iter().enumerate() {
            let mut track = row(id as u64 + 1, "");

            track.root = folder.clone();
            track.path = set.join(disc).join("a.wav");
            track.title = format!("Track {disc}");
            rows.push(track);
        }

        let (plan, _) = preview(&rows, DEFAULT_LAYOUT);

        assert_eq!(plan.moves.len(), 2);
        assert_eq!(plan.folders, vec![set.join("CD1"), set.join("CD2")]);

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_sheet_rewritten_beside_a_moved_file_stands_back_from_a_stage_a_living_writer_holds() {
        let folder = a_folder_of_its_own();
        let library = Library::open_in_memory().expect("a catalog");
        let sheet = folder.join("Tideline.cue");
        let staged = folder.join(format!("Tideline.cue{STAGED}"));

        fs::write(&sheet, b"FILE \"old.wav\" WAVE\n").expect("a sheet");

        let living = Held::made(&staged).expect("a stage another run holds");
        let refused = staged_over(&library, &sheet, b"FILE \"Tideline.wav\" WAVE\n");
        let held_through = staged.exists();
        let unchanged = fs::read(&sheet).expect("the sheet");

        drop(living);

        staged_over(&library, &sheet, b"FILE \"Tideline.wav\" WAVE\n")
            .expect("the sheet is rewritten once the stage is let go");

        assert!(matches!(
            refused,
            Err(Error::Move {
                op: MoveOp::Rewrite,
                ..
            })
        ));
        assert!(held_through, "a living writer's stage was taken away");
        assert_eq!(unchanged, b"FILE \"old.wav\" WAVE\n");
        assert_eq!(
            fs::read(&sheet).expect("the sheet"),
            b"FILE \"Tideline.wav\" WAVE\n"
        );
        assert!(!staged.exists(), "the stage was left beside the sheet");
        assert!(library.staged_writes().expect("the notes").is_empty());

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn what_a_run_that_was_killed_staged_is_taken_away_by_the_next_run_that_applies() {
        let folder = a_folder_of_its_own();
        let catalog = folder.join("library.db");
        let library = Library::open(&catalog).expect("a catalog");

        let killed = folder.join(format!("01 Lantern.wav{STAGED}"));
        let still_writing = folder.join(format!("02 Paper Boats.wav{STAGED}"));
        let not_ours = folder.join("03 Harbour Lights.wav");
        let sandboxed = folder.join(format!("04 Small Mercies.wav{STAGED}"));

        for (left, bytes) in [
            (&killed, b"half a file".as_slice()),
            (&still_writing, b"a copy under way"),
            (&not_ours, b"a file a row names by mistake"),
        ] {
            fs::write(left, bytes).expect("a writable folder");
            library.staging(left).expect("it is noted");
        }

        left_long_ago(&killed);
        left_long_ago(&not_ours);

        let held = Held::made(&sandboxed).expect("a copy another namespace holds");

        library.staging(&sandboxed).expect("it is noted");

        let init = 1_u32;
        let gone = u32::MAX;
        let aside = Connection::open(&catalog).expect("the same catalog");

        for (left, pid) in [
            (&killed, gone),
            (&still_writing, init),
            (&not_ours, gone),
            (&sandboxed, gone),
        ] {
            aside
                .execute(
                    "UPDATE staged_writes SET pid = ?2 WHERE path = ?1",
                    params![store::path_text(left), pid],
                )
                .expect("the pid a run wrote under");
        }

        sweep_what_a_dead_writer_staged(&library);

        assert!(!killed.exists(), "what a killed run staged is still there");
        assert!(
            still_writing.exists(),
            "a run still writing lost its staging file"
        );
        assert!(
            sandboxed.exists(),
            "a run holding its staging file in another namespace lost it"
        );
        assert!(not_ours.exists(), "a file not named as staged was taken");

        let noted: Vec<PathBuf> = library
            .staged_writes()
            .expect("the journal reads")
            .into_iter()
            .map(|write| write.path)
            .collect();

        assert_eq!(noted, vec![still_writing, sandboxed]);

        drop(held);
        drop((aside, library));

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn what_a_killed_poll_staged_in_the_music_folder_is_taken_away_by_the_next_poll() {
        let folder = a_folder_of_its_own();
        let catalog = folder.join("library.db");
        let library = Library::open(&catalog).expect("a catalog");

        let killed = folder.join(format!(".01 Lantern.flac.7-0.{}", filed::STAGED_SUFFIX));
        let this_process =
            folder.join(format!(".02 Paper Boats.flac.8-0.{}", filed::STAGED_SUFFIX));

        for left in [&killed, &this_process] {
            fs::write(left, b"part of a stream").expect("a writable folder");
            library.staging(left).expect("it is noted");
        }

        Connection::open(&catalog)
            .expect("the same catalog")
            .execute(
                "UPDATE staged_writes SET pid = ?2 WHERE path = ?1",
                params![store::path_text(&killed), u32::MAX],
            )
            .expect("the pid a poll wrote under");
        left_long_ago(&killed);

        sweep_what_a_dead_writer_staged(&library);

        assert!(!killed.exists(), "what a killed poll staged is still there");
        assert!(
            this_process.exists(),
            "a delivery this process is still writing lost its staging file"
        );

        drop(library);

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_staging_file_is_noted_while_it_is_written_and_let_go_once_it_lands() {
        let folder = a_folder_of_its_own();
        let library = Library::open(&folder.join("library.db")).expect("a catalog");
        let sheet = folder.join("Tideline.cue");

        fs::write(&sheet, b"FILE \"old.wav\" WAVE\n").expect("a sheet");

        staged_over(&library, &sheet, b"FILE \"new.wav\" WAVE\n").expect("it is rewritten");

        assert_eq!(
            fs::read(&sheet).expect("the sheet"),
            b"FILE \"new.wav\" WAVE\n"
        );
        assert!(library.staged_writes().expect("it reads").is_empty());

        drop(library);

        assert_eq!(
            fs::read_dir(&folder)
                .expect("the folder")
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry.file_name().to_string_lossy().ends_with(STAGED))
                .count(),
            0
        );

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    #[cfg(unix)]
    fn a_rewritten_sheet_keeps_the_mode_and_attributes_of_the_one_it_replaced() {
        const NAME: &str = "user.resonate.kept";

        let folder = a_folder_of_its_own();
        let library = Library::open(&folder.join("library.db")).expect("a catalog");
        let sheet = folder.join("Tideline.cue");

        fs::write(&sheet, b"FILE \"old.wav\" WAVE\n").expect("a sheet");
        fs::set_permissions(&sheet, fs::Permissions::from_mode(0o640)).expect("a mode");

        let attributed =
            rustix::fs::setxattr(&sheet, NAME, b"yes", rustix::fs::XattrFlags::empty()).is_ok();

        staged_over(&library, &sheet, b"FILE \"new.wav\" WAVE\n").expect("it is rewritten");

        assert_eq!(
            fs::metadata(&sheet).expect("the sheet").mode() & 0o777,
            0o640
        );

        if attributed {
            let mut held = [0_u8; 8];

            let read = rustix::fs::getxattr(&sheet, NAME, &mut held[..])
                .expect("the attribute is still there");

            assert_eq!(held.get(..read), Some(b"yes".as_slice()));
        }

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    #[cfg(unix)]
    fn a_file_copied_whole_carries_its_time_mode_and_attributes() {
        const NAME: &str = "user.resonate.kept";

        let folder = a_folder_of_its_own();
        let from = folder.join("one.flac");
        let to = folder.join("two.flac");

        fs::write(&from, b"fLaC").expect("a file");
        fs::set_permissions(&from, fs::Permissions::from_mode(0o640)).expect("a mode");

        let attributed =
            rustix::fs::setxattr(&from, NAME, b"yes", rustix::fs::XattrFlags::empty()).is_ok();
        let stood = fs::metadata(&from)
            .expect("the file")
            .modified()
            .expect("a time");

        let held = copied_whole(&from, &to).expect("the copy lands");

        let copy = fs::metadata(&to).expect("the copy");

        assert_eq!(copy.mode() & 0o777, 0o640);
        assert_eq!(copy.modified().expect("a time"), stood);

        if attributed {
            let mut kept = [0_u8; 8];

            let read = rustix::fs::getxattr(&to, NAME, &mut kept[..])
                .expect("the attribute is on the copy");

            assert_eq!(kept.get(..read), Some(b"yes".as_slice()));
        }

        drop(held);
        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn every_folder_a_move_made_is_settled_into_its_parent_deepest_first_before_the_source_goes() {
        let folder = a_folder_of_its_own();
        let inbox = folder.join("Inbox");
        let archive = folder.join("Archive");

        let moved = Move {
            from: inbox.join("lantern.flac"),
            to: archive.join("Example Band/Tideline/lantern.flac"),
            rows: 1,
            companions: Vec::new(),
            sidecars: Vec::new(),
        };
        let made = not_there_yet(&archive.join("Example Band/Tideline"));

        let folders = folders_to_settle(slice::from_ref(&moved), &made);

        assert_eq!(
            folders,
            [
                archive.join("Example Band/Tideline").as_path(),
                archive.join("Example Band").as_path(),
                archive.as_path(),
                inbox.as_path(),
                folder.as_path(),
            ]
        );

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_copy_is_open_to_nobody_else_while_its_bytes_arrive() {
        use std::{
            io::Write as _,
            thread,
            time::{Duration, Instant},
        };

        const OURS_ALONE: u32 = 0o600;
        const SHARED_WITH_THE_GROUP: u32 = 0o640;
        const PATIENCE: Duration = Duration::from_secs(20);
        const POLL_EVERY: Duration = Duration::from_millis(5);

        let folder = a_folder_of_its_own();
        let from = folder.join("arriving.flac");
        let to = folder.join("copy.flac");

        let made = std::process::Command::new("mkfifo")
            .arg("-m")
            .arg(format!("{SHARED_WITH_THE_GROUP:o}"))
            .arg(&from)
            .status()
            .expect("mkfifo runs");

        assert!(made.success(), "a pipe to copy from");

        let copier = {
            let (from, to) = (from.clone(), to.clone());
            thread::spawn(move || copied_whole(&from, &to).map(drop))
        };
        let mut arriving = fs::OpenOptions::new()
            .write(true)
            .open(&from)
            .expect("the pipe opened");

        arriving.write_all(b"fLaC").expect("the first bytes");

        let deadline = Instant::now() + PATIENCE;

        while fs::metadata(&to).map_or(true, |copy| copy.len() < 4) {
            assert!(Instant::now() < deadline, "the first bytes never arrived");

            thread::sleep(POLL_EVERY);
        }

        let while_arriving = fs::metadata(&to).expect("the copy").mode() & 0o777;

        drop(arriving);

        let copied = copier.join().expect("the copier finishes");

        assert_eq!(while_arriving, OURS_ALONE);

        copied.expect("the copy lands");

        assert_eq!(
            fs::metadata(&to).expect("the copy").mode() & 0o777,
            SHARED_WITH_THE_GROUP
        );

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn files_one_sheet_names_are_filed_together_even_when_a_page_holds_only_one_of_them() {
        let folder = a_folder_of_its_own();
        let one = folder.join("rip/one.wav");
        let two = folder.join("rip/two.wav");

        fs::create_dir_all(folder.join("rip")).expect("a folder for the rip");
        fs::write(&one, b"RIFF").expect("a file");
        fs::write(&two, b"RIFF").expect("a file");
        fs::write(
            folder.join("rip/Tideline.cue"),
            b"FILE \"one.wav\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\nFILE \"two.wav\" WAVE\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n",
        )
        .expect("a sheet");

        let rooted = |id, path: &Path, track, title: &str| TrackToFile {
            root: folder.clone(),
            track: Some(track),
            title: title.to_owned(),
            ..row(id, &path.to_string_lossy())
        };
        let rows = [
            rooted(1, &one, 1, "Small Mercies"),
            rooted(2, &two, 2, "Lantern"),
        ];

        let layout = read(DEFAULT_LAYOUT);
        let whole = planned(&rows, &layout, &OrganiseProgress::default());

        let progress = OrganiseProgress::default();
        let tracked = Rows::of(&rows);

        let mut planner = Planner::new(&layout, &progress, &tracked);
        let discs = AHashMap::new();

        for row in &rows {
            planner.knows(
                &Filing {
                    path: row.path.clone(),
                    root: row.root.clone(),
                    album: row.album_id,
                    disc: row.disc,
                },
                &discs,
            );
        }

        let rest = |files: &[PathBuf]| {
            Ok(rows
                .iter()
                .filter(|row| files.contains(&row.path))
                .cloned()
                .collect())
        };

        planner.plan(&rows[..1], rest).expect("a first page");
        planner.plan(&rows[1..], rest).expect("a second page");

        let paged = planner.settle().expect("a plan of rows held in memory");

        assert_eq!(whole.moves.len(), 1, "{whole:?}");
        assert_eq!(whole.moves[0].companions.len(), 1, "{whole:?}");
        assert_eq!(paged.moves, whole.moves);
        assert_eq!(paged.refused, whole.refused);

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_cancel_is_heard_before_the_first_move_of_a_batch() {
        let folder = env::temp_dir().join(format!("resonate-cancelled-{}", std::process::id()));

        fs::create_dir_all(&folder).expect("a writable temporary folder");

        let from = folder.join("a.wav");

        fs::write(&from, b"audio").expect("a writable file");

        let batch = [Move {
            from: from.clone(),
            to: folder.join("b.wav"),
            rows: 1,
            companions: Vec::new(),
            sidecars: Vec::new(),
        }];
        let progress = OrganiseProgress::default();
        let library = Library::open_in_memory().expect("an in-memory catalog");

        progress.cancel();

        let applied = batch_moved(
            &library,
            &batch,
            &progress,
            &|| progress.is_cancelled(),
            Noting::Not,
        );

        assert!(applied.landed.is_empty());
        assert!(applied.refused.is_empty());
        assert!(from.exists(), "a move began after the run was cancelled");

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_swap_is_planned_as_one_run_of_moves_though_a_track_was_planned_between_its_halves() {
        let folder = a_folder_of_its_own();

        fs::create_dir_all(folder.join("Tideline")).expect("a writable temporary directory");

        for named in ["Lantern", "Paper Boats", "Marlow"] {
            fs::write(folder.join(format!("Tideline/{named}.wav")), b"held")
                .expect("a writable temporary file");
        }

        let mut one = row(1, "");

        one.root = folder.clone();
        one.path = folder.join("Tideline/Lantern.wav");
        one.title = "Paper Boats".to_owned();

        let mut other = row(2, "");

        other.root = folder.clone();
        other.path = folder.join("Tideline/Paper Boats.wav");
        other.title = "Lantern".to_owned();

        let mut third = row(3, "");

        third.root = folder.clone();
        third.path = folder.join("Tideline/Marlow.wav");
        third.title = "Harbour Lights".to_owned();

        let (plan, _) = preview(
            &[one.clone(), other.clone(), third.clone()],
            "{album}/{title}",
        );

        let parked = folder.join(format!("Tideline/Lantern.{PARKED}-{}.wav", process::id()));
        let steps: Vec<(PathBuf, PathBuf)> = plan
            .moves
            .iter()
            .map(|planned| (planned.from.clone(), planned.to.clone()))
            .collect();

        assert_eq!(
            steps,
            vec![
                (one.path.clone(), parked.clone()),
                (other.path.clone(), one.path.clone()),
                (parked, other.path.clone()),
                (
                    third.path.clone(),
                    folder.join("Tideline/Harbour Lights.wav")
                ),
            ]
        );
        assert_eq!(unit_length(&plan.moves), 3);
        assert_eq!(unit_length(&plan.moves[3..]), 1);

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    fn moving(from: &Path, to: &Path) -> Move {
        Move {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            rows: 1,
            companions: Vec::new(),
            sidecars: Vec::new(),
        }
    }

    struct Swap {
        one: PathBuf,
        other: PathBuf,
        parked: PathBuf,
        moves: Vec<Move>,
    }

    fn a_swap_in(folder: &Path) -> Swap {
        let one = folder.join("one.wav");
        let other = folder.join("other.wav");

        fs::write(&one, b"one").expect("a writable file");
        fs::write(&other, b"other").expect("a writable file");

        let parked = a_place_to_park(&one).expect("a free name to park under");
        let moves = vec![
            moving(&one, &parked),
            moving(&other, &one),
            moving(&parked, &other),
        ];

        Swap {
            one,
            other,
            parked,
            moves,
        }
    }

    fn listed(library: &Library, paths: &[&Path]) -> PlaylistId {
        let cuts: Vec<crate::Cut> = paths
            .iter()
            .map(|path| crate::Cut::whole(MediaLocation::local(path)))
            .collect();

        library
            .start_playlist("Evening", &cuts)
            .expect("a playlist naming the files")
    }

    fn holds(path: &Path) -> Vec<u8> {
        fs::read(path).unwrap_or_default()
    }

    #[test]
    fn a_swap_a_cancel_reaches_once_it_has_begun_lands_whole_and_the_catalog_follows_both_files() {
        let folder = a_folder_of_its_own();
        let swap = a_swap_in(&folder);
        let lone = folder.join("lone.wav");
        let filed = folder.join("Filed/lone.wav");

        fs::write(&lone, b"lone").expect("a writable file");

        let batch: Vec<Move> = swap
            .moves
            .iter()
            .cloned()
            .chain([moving(&lone, &filed)])
            .collect();
        let library = Library::open_in_memory().expect("an in-memory catalog");
        let id = listed(&library, &[&swap.one, &swap.other, &lone]);
        let progress = OrganiseProgress::default();
        let cancelled = || holds(&swap.one) != b"one";

        let applied = batch_moved(&library, &batch, &progress, &cancelled, Noting::Not);

        assert_eq!(applied.landed, swap.moves);
        assert!(applied.refused.is_empty(), "{:?}", applied.refused);
        assert_eq!(holds(&swap.one), b"other");
        assert_eq!(holds(&swap.other), b"one");
        assert!(!swap.parked.exists(), "the swap stopped at its parked name");
        assert!(lone.exists(), "a move began after the cancel was heard");
        assert!(!filed.exists());
        assert_eq!(
            paths_of(&library, id),
            [swap.other.clone(), swap.one.clone(), lone]
        );

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_swap_whose_landing_is_refused_puts_both_files_back_and_the_catalog_names_them_where_they_stood()
     {
        let folder = a_folder_of_its_own();
        let mut swap = a_swap_in(&folder);
        let lyrics = folder.join("one.lrc");

        fs::write(&lyrics, b"lyrics").expect("a writable file");
        swap.moves[2].sidecars.push(Sidecar {
            from: lyrics.clone(),
            to: folder.join("Nowhere/other.lrc"),
        });

        let library = Library::open_in_memory().expect("an in-memory catalog");
        let id = listed(&library, &[&swap.one, &swap.other]);
        let progress = OrganiseProgress::default();

        let applied = batch_moved(&library, &swap.moves, &progress, &|| false, Noting::Not);

        assert!(applied.landed.is_empty(), "{:?}", applied.landed);
        assert_eq!(
            applied.refused,
            vec![
                Refused {
                    from: swap.one.clone(),
                    refusal: Refusal::Unmoved {
                        kind: io::ErrorKind::NotFound
                    },
                },
                Refused {
                    from: swap.other.clone(),
                    refusal: Refusal::Collided {
                        with: swap.one.clone()
                    },
                },
            ]
        );
        assert_eq!(holds(&swap.one), b"one");
        assert_eq!(holds(&swap.other), b"other");
        assert_eq!(holds(&lyrics), b"lyrics");
        assert!(!swap.parked.exists(), "the parked name was left standing");
        assert_eq!(
            paths_of(&library, id),
            [swap.one.clone(), swap.other.clone()]
        );
        assert_eq!(progress.snapshot().failed, 1);
        assert_eq!(progress.snapshot().collided, 1);

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_unit_is_never_cut_by_a_batch_boundary_and_one_longer_than_a_batch_is_a_batch_alone() {
        let single = |name: &str| moving(Path::new(name), Path::new("/music/Filed/x.flac"));
        let swap = a_swap_in_name_only();

        let moves: Vec<Move> = [single("/music/a.flac"), single("/music/b.flac")]
            .into_iter()
            .chain(swap.iter().cloned())
            .chain([single("/music/c.flac")])
            .collect();

        let lengths = |at_most: usize| -> Vec<usize> {
            batches(&moves, at_most)
                .into_iter()
                .map(<[Move]>::len)
                .collect()
        };

        assert_eq!(lengths(3), vec![2, 3, 1]);
        assert_eq!(lengths(5), vec![5, 1]);
        assert_eq!(lengths(2), vec![2, 3, 1]);
        assert_eq!(lengths(1), vec![1, 1, 3, 1]);
        assert_eq!(lengths(256), vec![6]);
    }

    fn a_swap_in_name_only() -> Vec<Move> {
        let one = Path::new("/music/one.flac");
        let other = Path::new("/music/other.flac");
        let parked = PathBuf::from(format!("/music/one.{PARKED}-{}.flac", process::id()));

        vec![
            moving(one, &parked),
            moving(other, one),
            moving(&parked, other),
        ]
    }

    #[test]
    fn a_swap_beginning_at_a_batch_boundary_whose_catalog_write_is_refused_is_put_back_whole() {
        let folder = a_folder_of_its_own();
        let swap = a_swap_in(&folder);
        let lone = folder.join("lone.wav");
        let filed = folder.join("Filed/lone.wav");

        fs::write(&lone, b"lone").expect("a writable file");

        let asked: Vec<Move> = iter::once(moving(&lone, &filed))
            .chain(swap.moves.iter().cloned())
            .collect();
        let database = folder.join("library.db");
        let library = Library::open(&database).expect("a catalog on disk");
        let id = listed(&library, &[&swap.one, &swap.other, &lone]);

        Connection::open(&database)
            .expect("the catalog beside")
            .execute_batch(
                "CREATE TRIGGER landing_refused BEFORE UPDATE OF path ON playlist_entries
                 WHEN OLD.path LIKE '%resonate-parked%'
                 BEGIN SELECT RAISE(ABORT, 'the catalog refuses the landing'); END",
            )
            .expect("the catalog takes a trigger");

        let progress = OrganiseProgress::default();

        let applied = in_batches(&library, &asked, 2, &progress, &|| false, Noting::Not);

        assert_eq!(applied.landed, vec![moving(&lone, &filed)]);
        assert_eq!(holds(&swap.one), b"one");
        assert_eq!(holds(&swap.other), b"other");
        assert!(!swap.parked.exists(), "the parked name was left standing");
        assert_eq!(holds(&filed), b"lone");
        assert_eq!(
            paths_of(&library, id),
            [swap.one.clone(), swap.other.clone(), filed]
        );

        drop(library);
        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_swap_put_back_onto_a_name_a_stranger_took_keeps_what_stands_and_the_catalog_follows_it() {
        let folder = a_folder_of_its_own();
        let swap = a_swap_in(&folder);
        let library = Library::open_in_memory().expect("an in-memory catalog");

        let id = listed(&library, &[&swap.one, &swap.other]);
        let progress = OrganiseProgress::default();
        let mut done = Vec::new();
        let mut made = Vec::new();
        let mut begun = Vec::new();

        for planned in &swap.moves[..2] {
            begun.push(Begun {
                planned: planned.clone(),
                first_step: done.len(),
            });
            renamed_onto(&library, planned, &mut done, &mut made).expect("a step of the swap");
        }

        fs::write(&swap.other, b"stranger").expect("a stranger's file");

        let standing = taken_back(&mut done, 0, begun);
        let refused = unit_refused(
            &progress,
            &swap.moves,
            2,
            Refusal::Collided {
                with: swap.other.clone(),
            },
            standing.len(),
        );

        library
            .files_moved(&standing, Noting::Not)
            .expect("the catalog follows what stands");

        assert_eq!(standing, swap.moves[..2]);
        assert_eq!(done.len(), 2);
        assert_eq!(
            refused,
            vec![Refused {
                from: swap.one.clone(),
                refusal: Refusal::Collided {
                    with: swap.other.clone()
                },
            }]
        );
        assert_eq!(holds(&swap.parked), b"one");
        assert_eq!(holds(&swap.one), b"other");
        assert_eq!(holds(&swap.other), b"stranger");
        assert_eq!(
            paths_of(&library, id),
            [swap.parked.clone(), swap.one.clone()]
        );

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }
}
