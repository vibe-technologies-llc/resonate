use std::{
    borrow::Cow,
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use crate::{Error, FrameSpan, Frames, Result, ShareHosts, os_bytes};

const LOCAL: &str = "local";
const SOURCE_NAME_LIMIT: usize = 32;
const SOURCE_SEPARATOR: char = ':';
const KEY_SEPARATOR: char = '/';
const EXTENSION_SEPARATOR: char = '.';
const FILE_SCHEME: &str = "file://";
const FILE_SCHEME_WITHOUT_AUTHORITY: &str = "file:";
const FILE_LOCALHOST: &str = "localhost";
const PERCENT: u8 = b'%';
const NO_PATH_HOLDS: u8 = 0;
const PATH_ENDS: [char; 2] = ['?', '#'];
const SPAN_FRAGMENT: &str = "#frames=";
const SPAN_TO: char = '-';
#[cfg(unix)]
const DOT_SEGMENTS: [&[u8]; 2] = [b".", b".."];

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "aac", "aif", "aiff", "ape", "caf", "dff", "dsf", "flac", "m4a", "m4b", "mka", "mp3", "mp4",
    "oga", "ogg", "opus", "rf64", "w64", "wav", "wave", "wv",
];

pub const HRIR_EXTENSIONS: &[&str] = &["sofa"];

pub const PICTURE_EXTENSIONS: &[&str] = &[
    "avif", "bmp", "gif", "jpeg", "jpg", "jxl", "png", "tif", "tiff", "webp",
];

pub fn names_audio(path: &Path) -> bool {
    extended_by_one_of(path, AUDIO_EXTENSIONS)
}

pub fn names_a_picture(path: &Path) -> bool {
    extended_by_one_of(path, PICTURE_EXTENSIONS)
}

fn extended_by_one_of(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extensions
                .iter()
                .any(|held| held.eq_ignore_ascii_case(extension))
        })
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct SourceId(Arc<str>);

static THE_LOCAL_SOURCE: OnceLock<Arc<str>> = OnceLock::new();

impl SourceId {
    pub fn local() -> Self {
        Self(Arc::clone(
            THE_LOCAL_SOURCE.get_or_init(|| Arc::from(LOCAL)),
        ))
    }

    pub fn new(name: &str) -> Result<Self> {
        if !nameable(name) || name == LOCAL {
            return Err(Error::SourceNameNotUsable);
        }
        Ok(Self(Arc::from(name)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_local(&self) -> bool {
        self.as_str() == LOCAL
    }
}

fn nameable(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= SOURCE_NAME_LIMIT
        && name
            .chars()
            .all(|character| matches!(character, 'a'..='z' | '0'..='9' | '-' | '_'))
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum Locator {
    Path(PathBuf),
    Key(Box<str>),
}

impl Locator {
    pub fn as_path(&self) -> Option<&Path> {
        match self {
            Self::Path(path) => Some(path),
            Self::Key(_) => None,
        }
    }

    pub fn as_key(&self) -> Option<&str> {
        match self {
            Self::Key(key) => Some(key),
            Self::Path(_) => None,
        }
    }
}

impl fmt::Display for Locator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(path) => write!(f, "{}", path.display()),
            Self::Key(key) => f.write_str(key),
        }
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct MediaLocation {
    source: SourceId,
    locator: Locator,
}

impl MediaLocation {
    pub fn local(path: impl Into<PathBuf>) -> Self {
        Self {
            source: SourceId::local(),
            locator: Locator::Path(path.into()),
        }
    }

    pub fn new(source: SourceId, key: impl Into<Box<str>>) -> Self {
        Self {
            source,
            locator: Locator::Key(key.into()),
        }
    }

    pub const fn source(&self) -> &SourceId {
        &self.source
    }

    pub const fn locator(&self) -> &Locator {
        &self.locator
    }

    pub fn is_local(&self) -> bool {
        self.source.is_local()
    }

    pub fn as_path(&self) -> Option<&Path> {
        self.locator.as_path()
    }

    pub fn stem(&self) -> Option<Cow<'_, str>> {
        match &self.locator {
            Locator::Path(path) => path.file_stem().map(|stem| stem.to_string_lossy()),

            Locator::Key(key) => {
                let (stem, _) = stem_and_extension(leaf_of(key));
                (!stem.is_empty()).then_some(Cow::Borrowed(stem))
            }
        }
    }

    pub fn to_uri(&self) -> String {
        match &self.locator {
            Locator::Path(path) => {
                format!("{FILE_SCHEME}{}", uri_rest_of_path(path))
            }

            Locator::Key(key) => {
                format!(
                    "{}{SOURCE_SEPARATOR}{}",
                    self.source,
                    uri_escaped(key.as_bytes())
                )
            }
        }
    }

    pub fn to_uri_within(&self, span: Option<FrameSpan>) -> String {
        let uri = self.to_uri();
        let Some(span) = span else {
            return uri;
        };
        let end = span
            .end()
            .map_or_else(String::new, |end| end.get().to_string());
        format!("{uri}{SPAN_FRAGMENT}{}{SPAN_TO}{end}", span.start().get())
    }

    pub fn claims_a_span(uri: &str) -> bool {
        uri.contains(SPAN_FRAGMENT)
    }

    pub fn from_uri_within(uri: &str) -> Option<(Self, Option<FrameSpan>)> {
        Self::from_uri_within_among(uri, &ShareHosts::none())
    }

    pub fn from_uri_within_among(
        uri: &str,
        hosts: &ShareHosts,
    ) -> Option<(Self, Option<FrameSpan>)> {
        let Some((whole, fragment)) = uri.split_once(SPAN_FRAGMENT) else {
            return Some((Self::from_uri_among(uri, hosts)?, None));
        };
        let (start, end) = fragment.split_once(SPAN_TO)?;
        let start = Frames(start.parse().ok()?);
        let span = if end.is_empty() {
            FrameSpan::starting(start)
        } else {
            let end = Frames(end.parse().ok()?);

            if end <= start {
                return None;
            }
            FrameSpan::between(start, end)
        };
        Some((Self::from_uri_among(whole, hosts)?, Some(span)))
    }

    pub fn from_uri(uri: &str) -> Option<Self> {
        Self::from_uri_among(uri, &ShareHosts::none())
    }

    pub fn from_uri_among(uri: &str, hosts: &ShareHosts) -> Option<Self> {
        let local = without_prefix_in_any_case(uri, FILE_SCHEME).or_else(|| {
            without_prefix_in_any_case(uri, FILE_SCHEME_WITHOUT_AUTHORITY)
                .filter(|rest| rest.starts_with(KEY_SEPARATOR))
        });

        if let Some(encoded) = local {
            let encoded = encoded
                .split_once(PATH_ENDS)
                .map_or(encoded, |(path, _)| path);
            let encoded = without_prefix_in_any_case(encoded, FILE_LOCALHOST).unwrap_or(encoded);
            let path = local_path_of(uri_unescaped(encoded)?, hosts)?;

            if path.contains(&NO_PATH_HOLDS) {
                return None;
            }

            return Some(Self::local(os_bytes::os_string_from(path)));
        }

        let (scheme, key) = uri.split_once(SOURCE_SEPARATOR)?;
        let key = String::from_utf8(uri_unescaped(key)?).ok()?;
        Some(Self::new(
            SourceId::new(&scheme.to_ascii_lowercase()).ok()?,
            key,
        ))
    }

    pub fn extension(&self) -> Option<&str> {
        match &self.locator {
            Locator::Path(path) => path.extension().and_then(|extension| extension.to_str()),
            Locator::Key(key) => stem_and_extension(leaf_of(key))
                .1
                .filter(|extension| !extension.is_empty()),
        }
    }
}

fn without_prefix_in_any_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

#[cfg(unix)]
pub fn uri_rest_of_path(path: &Path) -> String {
    uri_escaped(&os_bytes::bytes_of(path.as_os_str()))
}

#[cfg(windows)]
pub fn uri_rest_of_path(path: &Path) -> String {
    crate::windows_uri::uri_rest_of(&os_bytes::bytes_of(path.as_os_str()))
}

#[cfg(unix)]
fn local_path_of(decoded: Vec<u8>, _hosts: &ShareHosts) -> Option<Vec<u8>> {
    let rooted = decoded
        .first()
        .is_some_and(|first| char::from(*first) == KEY_SEPARATOR);

    (rooted && !names_a_dot_segment(&decoded)).then_some(decoded)
}

#[cfg(windows)]
fn local_path_of(decoded: Vec<u8>, hosts: &ShareHosts) -> Option<Vec<u8>> {
    crate::windows_uri::path_of_uri_rest(&decoded, hosts).map(crate::windows_uri::verbatim)
}

#[cfg(unix)]
fn names_a_dot_segment(decoded: &[u8]) -> bool {
    decoded
        .split(|byte| char::from(*byte) == KEY_SEPARATOR)
        .any(|segment| DOT_SEGMENTS.contains(&segment))
}

pub fn uri_escaped(text: &[u8]) -> String {
    let mut escaped = String::with_capacity(text.len());

    for &byte in text {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                escaped.push(char::from(byte));
            }

            other => {
                escaped.push(char::from(PERCENT));
                escaped.push_str(&format!("{other:02X}"));
            }
        }
    }
    escaped
}

pub fn uri_unescaped(encoded: &str) -> Option<Vec<u8>> {
    let mut decoded = Vec::with_capacity(encoded.len());
    let mut bytes = encoded.bytes();

    while let Some(byte) = bytes.next() {
        if byte != PERCENT {
            decoded.push(byte);
            continue;
        }

        let high = hex(bytes.next()?)?;
        let low = hex(bytes.next()?)?;

        decoded.push(high << 4 | low);
    }
    Some(decoded)
}

const fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn leaf_of(key: &str) -> &str {
    key.rsplit_once(KEY_SEPARATOR).map_or(key, |(_, leaf)| leaf)
}

fn stem_and_extension(leaf: &str) -> (&str, Option<&str>) {
    match leaf.rsplit_once(EXTENSION_SEPARATOR) {
        Some((stem, extension)) if !stem.is_empty() => (stem, Some(extension)),
        Some(_) | None => (leaf, None),
    }
}

impl fmt::Display for MediaLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_local() {
            return write!(f, "{}", self.locator);
        }
        write!(f, "{}{SOURCE_SEPARATOR}{}", self.source, self.locator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_name_is_an_identifier_rather_than_a_sentence() {
        assert_eq!(
            SourceId::new("subsonic")
                .expect("a lowercase name")
                .as_str(),
            "subsonic"
        );
        assert!(SourceId::new("my_source-2").is_ok());
        assert!(SourceId::new("").is_err());
        assert!(SourceId::new("Subsonic").is_err());
        assert!(SourceId::new("sub sonic").is_err());
        assert!(SourceId::new("sub:sonic").is_err());
        assert!(SourceId::new(&"s".repeat(SOURCE_NAME_LIMIT + 1)).is_err());
        assert!(SourceId::new(LOCAL).is_err());
    }

    #[test]
    fn a_local_file_keeps_the_path_it_was_given() {
        let location = MediaLocation::local("/music/Example Band/Slow Water.flac");

        assert!(location.is_local());
        assert_eq!(
            location.as_path(),
            Some(Path::new("/music/Example Band/Slow Water.flac"))
        );
        assert_eq!(location.extension(), Some("flac"));
        assert_eq!(location.stem().as_deref(), Some("Slow Water"));
        assert_eq!(location.to_string(), "/music/Example Band/Slow Water.flac");
    }

    #[test]
    fn a_source_that_is_not_local_addresses_its_media_by_key() {
        let source = SourceId::new("subsonic").expect("a lowercase name");
        let location = MediaLocation::new(source, "library/42/Slow Water.flac");

        assert!(!location.is_local());
        assert_eq!(location.as_path(), None);
        assert_eq!(
            location.locator().as_key(),
            Some("library/42/Slow Water.flac")
        );
        assert_eq!(location.extension(), Some("flac"));
        assert_eq!(location.stem().as_deref(), Some("Slow Water"));
        assert_eq!(location.to_string(), "subsonic:library/42/Slow Water.flac");
    }

    #[test]
    fn a_key_that_names_no_extension_still_has_a_name_of_last_resort() {
        let source = SourceId::new("radio").expect("a lowercase name");
        let location = MediaLocation::new(source, "streams/bbc-6-music");

        assert_eq!(location.extension(), None);
        assert_eq!(location.stem().as_deref(), Some("bbc-6-music"));
    }

    #[test]
    fn a_key_named_by_a_leading_dot_is_split_the_way_a_path_of_that_name_is() {
        let source = SourceId::new("radio").expect("a lowercase name");

        for name in [
            ".hidden",
            "streams/.hidden",
            ".hidden.flac",
            "Slow Water.flac",
        ] {
            let key = MediaLocation::new(source.clone(), name);
            let path = MediaLocation::local(name);

            assert_eq!(key.stem(), path.stem(), "{name} stems apart");
            assert_eq!(key.extension(), path.extension(), "{name} extends apart");
        }
    }

    #[test]
    fn a_local_file_round_trips_through_the_uri_a_desktop_hands_over() {
        for path in [
            "/music/Example Band/Slow Water.flac",
            "/music/100% Live/a+b.mp3",
            "/music/Silvo Mór/Ágæt dögun.flac",
        ] {
            let location = MediaLocation::local(path);
            let uri = location.to_uri();

            assert!(uri.starts_with(FILE_SCHEME), "{uri} named no scheme");
            assert!(!uri.contains(' '), "{uri} was left unescaped");
            assert_eq!(MediaLocation::from_uri(&uri), Some(location));
        }
    }

    #[test]
    fn a_source_that_is_not_local_is_named_by_its_scheme_in_a_uri() {
        let location = MediaLocation::new(
            SourceId::new("subsonic").expect("a lowercase name"),
            "track/1 2",
        );
        let uri = location.to_uri();

        assert_eq!(uri, "subsonic:track/1%202");
        assert_eq!(MediaLocation::from_uri(&uri), Some(location));
    }

    #[test]
    fn a_cut_of_a_file_round_trips_through_a_uri_that_names_its_frames() {
        let file = MediaLocation::local("/music/Low Tide #1.flac");
        let closed = FrameSpan::between(Frames(588), Frames(44_100));
        let open = FrameSpan::starting(Frames(44_100));

        for span in [None, Some(closed), Some(open)] {
            let uri = file.to_uri_within(span);

            assert_eq!(
                MediaLocation::from_uri_within(&uri),
                Some((file.clone(), span)),
                "{uri}"
            );
        }

        assert_eq!(
            file.to_uri_within(Some(closed)),
            "file:///music/Low%20Tide%20%231.flac#frames=588-44100"
        );
    }

    #[test]
    fn a_cut_that_ends_before_it_starts_or_names_no_number_is_refused() {
        for uri in [
            "file:///music/a.flac#frames=100-50",
            "file:///music/a.flac#frames=100-100",
            "file:///music/a.flac#frames=x-",
            "file:///music/a.flac#frames=100",
        ] {
            assert_eq!(MediaLocation::from_uri_within(uri), None, "{uri}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_path_that_is_not_utf8_survives_the_uri_it_is_written_as() {
        let named = PathBuf::from(os_bytes::os_string_from(b"/music/caf\xe9.flac".to_vec()));
        let uri = MediaLocation::local(&named).to_uri();

        assert_eq!(uri, "file:///music/caf%E9.flac");
        assert_eq!(
            MediaLocation::from_uri(&uri)
                .as_ref()
                .and_then(MediaLocation::as_path),
            Some(named.as_path())
        );
    }

    #[test]
    fn a_uri_no_source_could_answer_for_is_refused() {
        assert_eq!(MediaLocation::from_uri("file://relative/../a.mp3"), None);
        assert_eq!(MediaLocation::from_uri("file:///music/a%2.mp3"), None);
        assert_eq!(MediaLocation::from_uri("nothing"), None);
        assert_eq!(MediaLocation::from_uri("local:music/a.mp3"), None);
        assert_eq!(
            MediaLocation::from_uri("/music/Example Band/a:b.flac"),
            None
        );
        assert_eq!(MediaLocation::from_uri("file:///music/a%00.mp3"), None);
        assert_eq!(
            MediaLocation::from_uri_within("file:///music/a%00b.mp3#frames=0-"),
            None
        );
        assert_eq!(
            MediaLocation::from_uri("file://localhost/music/a.mp3"),
            Some(MediaLocation::local("/music/a.mp3"))
        );
    }

    #[test]
    fn a_dot_segment_in_a_file_uri_is_refused_whatever_the_host() {
        for uri in [
            "file:///music/../etc/a.flac",
            "file:///music/./a.flac",
            "file:///music/%2e%2e/etc/a.flac",
            "file:/music/../etc/a.flac",
            "file://localhost/music/../a.flac",
            "file:///..",
        ] {
            assert_eq!(MediaLocation::from_uri(uri), None, "{uri}");
            assert_eq!(MediaLocation::from_uri_within(uri), None, "{uri}");
        }

        assert!(MediaLocation::from_uri("file:///music/a..flac").is_some());
        assert!(MediaLocation::from_uri("file:///music/.hidden/a.flac").is_some());
    }

    #[test]
    #[cfg(unix)]
    fn a_dot_segment_is_a_whole_segment_between_slashes() {
        assert!(names_a_dot_segment(b"/music/../a"));
        assert!(names_a_dot_segment(b"/music/."));
        assert!(!names_a_dot_segment(b"/music/a..b/.c/..d"));
        assert!(!names_a_dot_segment(b"/music\\..\\a"));
    }

    #[test]
    fn a_scheme_and_localhost_are_read_in_any_case() {
        let slow_water = Some(MediaLocation::local("/music/Slow Water.flac"));

        for uri in [
            "FILE:///music/Slow%20Water.flac",
            "File://LocalHost/music/Slow%20Water.flac",
            "file://LOCALHOST/music/Slow%20Water.flac",
        ] {
            assert_eq!(MediaLocation::from_uri(uri), slow_water, "{uri}");
        }

        assert_eq!(
            MediaLocation::from_uri("Subsonic:track/1"),
            MediaLocation::from_uri("subsonic:track/1")
        );
        assert_eq!(
            MediaLocation::from_uri("FILE:///music/Slów%20Water.flac"),
            Some(MediaLocation::local("/music/Slów Water.flac"))
        );
        assert_eq!(MediaLocation::from_uri("fil"), None);
    }

    #[test]
    fn a_file_uri_with_one_slash_and_no_authority_is_the_local_path_it_names() {
        assert_eq!(
            MediaLocation::from_uri("file:/music/a%20b.flac"),
            Some(MediaLocation::local("/music/a b.flac"))
        );
        assert_eq!(
            MediaLocation::from_uri("FILE:/music/a.flac"),
            Some(MediaLocation::local("/music/a.flac"))
        );
        assert_eq!(
            MediaLocation::from_uri("file:/music/a.flac#t=1"),
            Some(MediaLocation::local("/music/a.flac"))
        );
        assert_eq!(MediaLocation::from_uri("file:/music/a%00.flac"), None);
    }

    #[test]
    fn a_file_uri_with_a_name_after_the_scheme_and_no_slash_is_not_a_local_path() {
        let location = MediaLocation::from_uri("file:a.flac").expect("a key on a source");

        assert_eq!(location.as_path(), None);
    }

    #[test]
    fn a_file_uri_names_the_path_before_its_query_or_fragment() {
        let slow_water = Some(MediaLocation::local("/music/Slow Water.flac"));

        for uri in [
            "file:///music/Slow%20Water.flac#t=10",
            "file:///music/Slow%20Water.flac?at=10",
            "file:///music/Slow%20Water.flac?at=10#t=10",
        ] {
            assert_eq!(MediaLocation::from_uri(uri), slow_water, "{uri}");
        }

        assert_eq!(
            MediaLocation::from_uri("file:///music/100%23%3F.flac"),
            Some(MediaLocation::local("/music/100#?.flac"))
        );
        assert_eq!(
            MediaLocation::local("/music/100#?.flac").to_uri(),
            "file:///music/100%23%3F.flac"
        );
    }

    #[test]
    fn two_sources_holding_the_same_key_are_different_media() {
        let left = MediaLocation::new(
            SourceId::new("subsonic").expect("a lowercase name"),
            "track/1",
        );
        let right = MediaLocation::new(
            SourceId::new("jellyfin").expect("a lowercase name"),
            "track/1",
        );

        assert_ne!(left, right);
    }
}
