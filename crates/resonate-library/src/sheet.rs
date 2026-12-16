use std::{
    borrow::Cow,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read as _, Write as _},
    path::{self, Component, Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use resonate_codec::carries_what_the_file_did;
use resonate_core::{
    FrameSpan, Frames, MediaLocation, SampleRate, ShareHosts, TextEncoding, file_facts, naming,
    os_bytes, path_text, text, uri_rest_of_path, writer::Held,
};

use crate::{
    Error, Library, PlaylistEntry, PlaylistFormat, Result, m3u,
    organise::{self, STAGED},
    pls, xspf,
};

const LARGEST_PLAYLIST_FILE: u64 = 64 * 1024 * 1024;

const LINKS_FOLLOWED_AT_MOST: usize = 40;

const HIDDEN_MARK: &str = ".";

const SCHEME_SEPARATOR: &str = "://";

const WINDOWS_SEPARATOR: char = '\\';

const FILE_SCHEME: &str = "file://";

const FILE_SCHEME_NAME: &str = "file";

const AUTHORITY_MARK: &str = "//";

const LOCAL_AUTHORITY: &str = "localhost";

const REFERENCE_PATH_ENDS: [char; 2] = ['?', '#'];

const BYTE_ORDER_MARK: char = '\u{feff}';

const NOTHING_TEXT_HOLDS: u8 = 0;

const A_COMMENT: char = '#';

const LINE_BREAKS: [char; 2] = ['\n', '\r'];

const UTF8_BY_DEFINITION: [&str; 2] = ["m3u8", "xspf"];

pub const START_TIME: &str = "start-time=";

pub const STOP_TIME: &str = "stop-time=";

const NANOS_A_SECOND: u128 = 1_000_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timed {
    pub from: Option<Duration>,
    pub to: Option<Duration>,
}

impl Timed {
    pub fn read(&mut self, option: &str) {
        let option = option.trim();
        if let Some(seconds) = option.strip_prefix(START_TIME) {
            self.from = seconds_in(seconds);
        } else if let Some(seconds) = option.strip_prefix(STOP_TIME) {
            self.to = seconds_in(seconds);
        }
    }

    pub const fn is_whole(self) -> bool {
        self.from.is_none() && self.to.is_none()
    }

    pub fn at(self, rate: SampleRate) -> Option<FrameSpan> {
        if self.is_whole() {
            return None;
        }

        let start = self
            .from
            .map_or(Frames::ZERO, |from| Frames::from_duration(from, rate));
        Some(match self.to {
            Some(to) => {
                let end = Frames::from_duration(to, rate);
                if end <= start {
                    FrameSpan::starting(start)
                } else {
                    FrameSpan::between(start, end)
                }
            }

            None => FrameSpan::starting(start),
        })
    }

    pub fn of(span: FrameSpan, rate: SampleRate) -> Self {
        Self {
            from: Some(exactly(span.start(), rate)),
            to: span.end().map(|end| exactly(end, rate)),
        }
    }
}

fn exactly(frames: Frames, rate: SampleRate) -> Duration {
    let hz = u128::from(rate.hz());
    let nanos = (u128::from(frames.get()) * NANOS_A_SECOND + hz / 2) / hz;
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

fn seconds_in(text: &str) -> Option<Duration> {
    let seconds: f64 = text.trim().parse().ok()?;
    Duration::try_from_secs_f64(seconds).ok()
}

pub fn written_seconds(duration: Duration) -> String {
    format!("{}.{:09}", duration.as_secs(), duration.subsec_nanos())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub location: MediaLocation,
    pub timed: Timed,
}

impl Listed {
    pub const fn whole(location: MediaLocation) -> Self {
        Self {
            location,
            timed: Timed {
                from: None,
                to: None,
            },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub declared: Option<String>,
    pub locations: Vec<Listed>,
    pub elsewhere: usize,
    pub promised: Option<usize>,
}

impl Sheet {
    pub fn short(&self) -> usize {
        let held = self.locations.len() + self.elsewhere;
        self.promised
            .map_or(0, |promised| promised.saturating_sub(held))
    }
}

pub struct Reading {
    pub sheet: Sheet,
    pub format: PlaylistFormat,
    pub encoding: TextEncoding,
}

pub struct Described {
    pub seconds: Option<u64>,
    pub artist: Option<String>,
    pub title: String,
}

pub fn read(path: &Path, hosts: &ShareHosts) -> Result<Reading> {
    let (text, encoding) = decoded(path)?;
    let beside = path.parent().unwrap_or_else(|| Path::new("."));

    let (sheet, format) = parse(&text, beside, hosts);

    Ok(Reading {
        sheet,
        format,
        encoding,
    })
}

pub fn parse(text: &str, beside: &Path, hosts: &ShareHosts) -> (Sheet, PlaylistFormat) {
    let format = sniffed(text);
    let sheet = match format {
        PlaylistFormat::M3u => m3u::read(text, beside, hosts),
        PlaylistFormat::Pls => pls::read(text, beside, hosts),
        PlaylistFormat::Xspf => xspf::read(text, beside, hosts),
    };

    (sheet, format)
}

pub struct SheetRow<'a> {
    pub file: &'a Path,
    pub described: Described,
    pub timed: Option<Timed>,
}

pub fn rows_of(entries: &[PlaylistEntry]) -> Vec<SheetRow<'_>> {
    entries
        .iter()
        .filter_map(|entry| {
            Some(SheetRow {
                file: entry.location().as_path()?,
                described: describe(entry),
                timed: timed(entry),
            })
        })
        .collect()
}

pub fn text_of(
    format: PlaylistFormat,
    name: &str,
    rows: &[SheetRow<'_>],
    beside: &Path,
) -> Result<String> {
    match format {
        PlaylistFormat::M3u => m3u::write(name, rows, beside),
        PlaylistFormat::Pls => pls::write(name, rows, beside),
        PlaylistFormat::Xspf => xspf::write(name, rows, beside),
    }
}

pub(crate) fn write(
    library: &Library,
    path: &Path,
    name: &str,
    entries: &[PlaylistEntry],
) -> Result<PlaylistFormat> {
    let beside = path.parent().unwrap_or_else(|| Path::new("."));
    let format = PlaylistFormat::named_by(path).ok_or_else(|| Error::NoPlaylistFormatNamed {
        path: path.to_path_buf(),
    })?;

    let text = text_of(format, name, &rows_of(entries), beside)?;

    read_back_within(path, &text, LARGEST_PLAYLIST_FILE)?;
    staged_over(library, &landing_of(path)?, &text)?;
    Ok(format)
}

fn landing_of(path: &Path) -> Result<PathBuf> {
    let mut landing = path.to_path_buf();

    for _ in 0..LINKS_FOLLOWED_AT_MOST {
        match fs::canonicalize(&landing) {
            Ok(found) => return Ok(found),

            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                match fs::read_link(&landing) {
                    Ok(named) => landing = folder_of(&landing).join(named),
                    Err(_) => return Ok(landing),
                }
            }

            Err(source) => {
                return Err(Error::Io {
                    path: path.to_path_buf(),
                    source,
                });
            }
        }
    }
    Err(Error::NotAPlaylistFile {
        path: path.to_path_buf(),
    })
}

fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new(""))
}

pub fn timed(entry: &PlaylistEntry) -> Option<Timed> {
    let span = entry.span()?;
    let rate = entry.track.as_ref()?.spec.rate;
    Some(Timed::of(span, rate))
}

pub fn describe(entry: &PlaylistEntry) -> Described {
    let Some(track) = entry.track.as_ref() else {
        return Described {
            seconds: None,
            artist: None,
            title: stem_of(entry.location()),
        };
    };

    Described {
        seconds: track
            .duration
            .map(|frames| frames.to_duration(track.spec.rate).as_secs()),
        artist: track.artist.clone(),
        title: track.title.clone(),
    }
}

pub fn located(named: &str, beside: &Path, hosts: &ShareHosts) -> Option<MediaLocation> {
    if named.is_empty() {
        return None;
    }
    match scheme_of(named) {
        None => Some(resolved(
            PathBuf::from(forward_separated(named).as_ref()),
            beside,
        )),
        Some(_) => from_uri(named, hosts),
    }
}

fn forward_separated(named: &str) -> Cow<'_, str> {
    if named.contains(WINDOWS_SEPARATOR) && !named.contains('/') {
        return Cow::Owned(named.replace(WINDOWS_SEPARATOR, "/"));
    }
    Cow::Borrowed(named)
}

pub fn from_uri(named: &str, hosts: &ShareHosts) -> Option<MediaLocation> {
    let file = local_file(named, hosts)?;
    Some(MediaLocation::local(settled(&file)))
}

pub fn resolved(file: PathBuf, beside: &Path) -> MediaLocation {
    let named = if file.is_absolute() {
        file
    } else {
        beside.join(file)
    };
    MediaLocation::local(path_text::verbatim(&settled(&path_text::plain(&named))))
}

pub(crate) fn settled(file: &Path) -> PathBuf {
    let held = path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    let mut whole = PathBuf::new();

    for part in held.components() {
        match part {
            Component::CurDir => {}

            Component::ParentDir => {
                whole.pop();
            }

            part => whole.push(part),
        }
    }
    whole
}

pub fn scheme_of(line: &str) -> Option<&str> {
    if let Some((scheme, rest)) = line.split_once(':')
        && scheme.eq_ignore_ascii_case(FILE_SCHEME_NAME)
        && rest.starts_with('/')
    {
        return Some(scheme);
    }

    let (scheme, _) = line.split_once(SCHEME_SEPARATOR)?;
    let named = scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        });

    named.then_some(scheme)
}

pub fn local_file(line: &str, hosts: &ShareHosts) -> Option<PathBuf> {
    let (scheme, rest) = line.split_once(':')?;

    if !scheme.eq_ignore_ascii_case(FILE_SCHEME_NAME) {
        return None;
    }

    let reference = path_of_reference(rest);
    let encoded = match reference.strip_prefix(AUTHORITY_MARK) {
        Some(named) => {
            let (authority, path) = named.split_at(named.find('/')?);

            if !authority.is_empty() && !authority.eq_ignore_ascii_case(LOCAL_AUTHORITY) {
                return path_on_a_share(&forward_escaped(named), hosts);
            }
            path
        }

        None => reference,
    };
    let encoded = forward_escaped(encoded);

    if !encoded.starts_with('/') {
        return None;
    }
    path_of_the_uri(&encoded, hosts)
}

fn path_of_the_uri(encoded: &str, hosts: &ShareHosts) -> Option<PathBuf> {
    MediaLocation::from_uri_among(&format!("{FILE_SCHEME_NAME}://{encoded}"), hosts)?
        .as_path()
        .map(Path::to_path_buf)
}

#[cfg(unix)]
const fn path_on_a_share(_: &str, _: &ShareHosts) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
fn path_on_a_share(shared: &str, hosts: &ShareHosts) -> Option<PathBuf> {
    path_of_the_uri(shared, hosts)
}

pub fn path_of_reference(reference: &str) -> &str {
    reference
        .find(REFERENCE_PATH_ENDS)
        .map_or(reference, |ends| &reference[..ends])
}

pub fn forward_escaped(encoded: &str) -> Cow<'_, str> {
    if encoded.contains(WINDOWS_SEPARATOR) {
        return Cow::Owned(encoded.replace(WINDOWS_SEPARATOR, "/"));
    }
    Cow::Borrowed(encoded)
}

pub fn unescaped(encoded: &str) -> Option<PathBuf> {
    let mut decoded = Vec::with_capacity(encoded.len());
    let mut bytes = encoded.bytes();

    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            decoded.push(byte);
            continue;
        }

        let high = hex(bytes.next()?)?;
        let low = hex(bytes.next()?)?;

        decoded.push(high << 4 | low);
    }

    if decoded.contains(&NOTHING_TEXT_HOLDS) {
        return None;
    }

    Some(PathBuf::from(os_bytes::os_string_from(decoded)))
}

pub fn escaped(path: &Path) -> String {
    uri_rest_of_path(path)
}

pub fn beside_or_absolute(file: &Path, beside: &Path) -> PathBuf {
    path_text::beneath(file, beside).unwrap_or_else(|| file.to_path_buf())
}

pub fn as_a_row(file: &Path, beside: &Path) -> Result<String> {
    let named = beside_or_absolute(file, beside);

    if let Some(row) = named.to_str()
        && reads_back_as_itself(row)
    {
        return Ok(row.to_owned());
    }

    Ok(format!("{FILE_SCHEME}{}", escaped(file)))
}

fn reads_back_as_itself(row: &str) -> bool {
    !row.is_empty()
        && row.trim() == row
        && !row.starts_with(A_COMMENT)
        && !row.contains(LINE_BREAKS)
        && scheme_of(row).is_none()
        && separated_as_read(row)
}

#[cfg(unix)]
fn separated_as_read(row: &str) -> bool {
    matches!(forward_separated(row), Cow::Borrowed(_))
}

#[cfg(windows)]
fn separated_as_read(row: &str) -> bool {
    Path::new(row)
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
}

pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn stem_of(location: &MediaLocation) -> String {
    location
        .stem()
        .map_or_else(|| location.to_string(), |stem| stem.into_owned())
}

pub(crate) fn lines_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(LINE_ENDS)
        .map(str::trim)
        .filter(|line| !line.is_empty())
}

const LINE_ENDS: [char; 2] = ['\n', '\r'];

fn sniffed(text: &str) -> PlaylistFormat {
    let Some(first) = lines_of(text).next() else {
        return PlaylistFormat::M3u;
    };

    if first.starts_with('<') {
        return PlaylistFormat::Xspf;
    }

    if first.eq_ignore_ascii_case(pls::HEADER) {
        return PlaylistFormat::Pls;
    }
    PlaylistFormat::M3u
}

fn decoded(path: &Path) -> Result<(String, TextEncoding)> {
    let bytes = within_the_limit(path)?;
    let encoding = text::detected(&bytes);

    let unreadable = match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => false,
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => bytes.len() % encoding.unit_bytes() != 0,
        TextEncoding::Legacy(_) => declares_utf8(path) || bytes.contains(&NOTHING_TEXT_HOLDS),
    };

    if unreadable {
        return Err(Error::UnreadablePlaylistFile {
            path: path.to_path_buf(),
        });
    }
    Ok((without_a_mark(text::decoded_as(&bytes, encoding)), encoding))
}

fn declares_utf8(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            UTF8_BY_DEFINITION
                .iter()
                .any(|named| named.eq_ignore_ascii_case(extension))
        })
}

fn without_a_mark(text: String) -> String {
    match text.strip_prefix(BYTE_ORDER_MARK) {
        Some(stripped) => stripped.to_owned(),
        None => text,
    }
}

fn within_the_limit(path: &Path) -> Result<Vec<u8>> {
    let declared = fs::metadata(path)
        .map_err(|source| Error::Io {
            path: path.to_path_buf(),
            source,
        })?
        .len();

    if declared > LARGEST_PLAYLIST_FILE {
        return Err(too_large(path, declared));
    }

    let mut taken = Vec::new();

    File::open(path)
        .and_then(|sheet| {
            sheet
                .take(LARGEST_PLAYLIST_FILE + 1)
                .read_to_end(&mut taken)
        })
        .map_err(|source| Error::Io {
            path: path.to_path_buf(),
            source,
        })?;

    let read = taken.len() as u64;

    if read > LARGEST_PLAYLIST_FILE {
        return Err(too_large(path, declared.max(read)));
    }
    Ok(taken)
}

fn read_back_within(path: &Path, text: &str, limit: u64) -> Result<()> {
    let held = text.len() as u64;

    if held > limit {
        return Err(Error::PlaylistFileTooLarge {
            path: path.to_path_buf(),
            held,
            limit,
        });
    }
    Ok(())
}

fn too_large(path: &Path, held: u64) -> Error {
    Error::PlaylistFileTooLarge {
        path: path.to_path_buf(),
        held,
        limit: LARGEST_PLAYLIST_FILE,
    }
}

fn staged_over(library: &Library, path: &Path, text: &str) -> Result<()> {
    let Some(name) = path.file_name() else {
        return Err(Error::NotAPlaylistFile {
            path: path.to_path_buf(),
        });
    };
    let staged = path.with_file_name(staging_name_for(name));

    library.staging(&staged)?;

    let landed = staged_into(path, &staged, text);

    organise::staged_left(library, &staged);
    landed
}

fn staged_into(path: &Path, staged: &Path, text: &str) -> Result<()> {
    let failed = |source| Error::Io {
        path: path.to_path_buf(),
        source,
    };

    let held = Held::made(staged).map_err(failed)?;
    let mut staging = held.file();
    staging
        .write_all(text.as_bytes())
        .and_then(|()| {
            if let Ok(standing) = fs::metadata(path) {
                carries_what_the_file_did(&standing, path, staged);
            }
            staging.sync_all()
        })
        .and_then(|()| fs::rename(staged, path))
        .and_then(|()| settled_folder_of(path))
        .map_err(failed)
}

fn settled_folder_of(path: &Path) -> io::Result<()> {
    match path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        Some(folder) => file_facts::sync_directory(folder),
        None => file_facts::sync_directory(Path::new(".")),
    }
}

fn staging_name_for(name: &OsStr) -> OsString {
    static STAGINGS_MADE: AtomicU64 = AtomicU64::new(0);

    let stamped = format!(
        ".{}-{}{STAGED}",
        process::id(),
        STAGINGS_MADE.fetch_add(1, Ordering::Relaxed)
    );
    naming::named_within(HIDDEN_MARK, name, stamped)
}

const fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::os::unix::ffi::OsStrExt as _;

    use super::*;

    #[test]
    fn a_sheet_whose_lines_end_in_a_carriage_return_alone_reads_every_row() {
        let beside = Path::new("/music");

        for ending in ["\r", "\r\n", "\n"] {
            let m3u = [
                "#EXTM3U",
                "#EXTINF:350,Example Band - Lantern",
                "a.flac",
                "b.flac",
                "",
            ]
            .join(ending);
            let pls = [
                "[playlist]",
                "File1=a.flac",
                "File2=b.flac",
                "NumberOfEntries=2",
                "",
            ]
            .join(ending);

            for (text, format) in [(m3u, PlaylistFormat::M3u), (pls, PlaylistFormat::Pls)] {
                let (sheet, read_as) = parse(&text, beside, &ShareHosts::none());

                assert_eq!(read_as, format, "{ending:?}");
                assert_eq!(sheet.locations.len(), 2, "{format:?} ended by {ending:?}");
            }
        }
    }

    #[test]
    #[cfg(unix)]
    fn an_exported_playlist_replacing_a_file_keeps_the_mode_the_file_had() {
        use std::os::unix::fs::PermissionsExt as _;

        let folder = std::env::temp_dir().join(format!("resonate-sheet-{}", process::id()));

        fs::create_dir_all(&folder).expect("a writable temporary directory");

        let path = folder.join("favourites.m3u");

        fs::write(&path, "#EXTM3U\n").expect("a playlist");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).expect("a mode");

        let staged = folder.join(staging_name_for(OsStr::new("favourites.m3u")));

        staged_into(&path, &staged, "#EXTM3U\na.flac\n").expect("the playlist is rewritten");

        assert_eq!(
            fs::read_to_string(&path).expect("the playlist"),
            "#EXTM3U\na.flac\n"
        );
        assert_eq!(
            fs::metadata(&path)
                .expect("the playlist")
                .permissions()
                .mode()
                & 0o777,
            0o640
        );

        fs::remove_dir_all(&folder).expect("the temporary folder goes away");
    }

    #[test]
    fn a_sheet_too_large_to_import_is_refused_rather_than_exported() {
        let path = Path::new("/music/everything.m3u");

        assert!(read_back_within(path, "#EXTM3U\n", 8).is_ok());
        assert!(matches!(
            read_back_within(path, "#EXTM3U\n/music/a.flac\n", 8),
            Err(Error::PlaylistFileTooLarge {
                held: 22,
                limit: 8,
                ..
            })
        ));
    }

    #[test]
    #[cfg(unix)]
    fn a_file_whose_name_holds_a_backslash_is_written_as_a_row_that_reads_back_as_it() {
        let beside = Path::new("/music");
        let file = Path::new("/music/AC\\DC.wav");

        let row = as_a_row(file, beside).expect("a row");

        assert!(
            row.starts_with(FILE_SCHEME),
            "{row} reads back as a Windows path"
        );
        assert_eq!(
            located(&row, beside, &ShareHosts::none())
                .and_then(|held| held.as_path().map(Path::to_path_buf)),
            Some(file.to_path_buf())
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_file_whose_name_is_not_text_is_written_as_a_uri_that_reads_back_byte_for_byte() {
        let beside = Path::new("/music");
        let file = Path::new(OsStr::from_bytes(b"/music/caf\xe9.wav"));

        let row = as_a_row(file, beside).expect("a row");

        assert_eq!(row, "file:///music/caf%E9.wav");
        assert_eq!(
            located(&row, beside, &ShareHosts::none())
                .and_then(|held| held.as_path().map(Path::to_path_buf)),
            Some(file.to_path_buf())
        );
    }

    #[cfg(unix)]
    fn read_at(row: &str) -> Option<PathBuf> {
        located(row, Path::new("/music"), &ShareHosts::none())
            .and_then(|held| held.as_path().map(Path::to_path_buf))
    }

    #[test]
    #[cfg(unix)]
    fn a_file_uri_is_read_whatever_the_case_of_its_scheme_and_host_and_with_one_slash() {
        let slow_water = Some(PathBuf::from("/tmp/a.wav"));

        assert_eq!(read_at("FILE:///tmp/a.wav"), slow_water);
        assert_eq!(read_at("File://LocalHost/tmp/a.wav"), slow_water);
        assert_eq!(read_at("file:/tmp/a.wav"), slow_water);
        assert_eq!(read_at("FILE:/tmp/a.wav"), slow_water);
        assert_eq!(read_at("file:/tmp/a.wav#t=30"), slow_water);
        assert_eq!(read_at("file:/tmp/a.wav?query"), slow_water);
        assert_eq!(
            read_at("file:track.flac"),
            Some(PathBuf::from("/music/file:track.flac"))
        );
        assert_eq!(read_at("file://elsewhere/tmp/a.wav"), None);
    }

    #[test]
    #[cfg(unix)]
    fn a_dot_segment_in_a_file_uri_reads_as_missing_instead_of_being_resolved() {
        assert_eq!(read_at("file:///music/../etc/a.flac"), None);
        assert_eq!(read_at("file:/music/./a.flac"), None);
        assert_eq!(read_at("file://localhost/music/%2E%2E/a.flac"), None);
        assert_eq!(
            read_at("file:///music/a..b/.c/a.flac"),
            Some(PathBuf::from("/music/a..b/.c/a.flac"))
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_file_uri_a_windows_player_wrote_reads_with_its_separators_turned_and_an_escaped_one_kept()
    {
        assert_eq!(
            read_at("file:///music\\Example Band\\Lantern.flac"),
            Some(PathBuf::from("/music/Example Band/Lantern.flac"))
        );
        assert_eq!(
            read_at("file:///music/AC%5CDC.wav"),
            Some(PathBuf::from("/music/AC\\DC.wav"))
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_file_uri_is_read_up_to_its_query_or_fragment_and_an_escaped_mark_stays_in_the_name() {
        let slow_water = Some(PathBuf::from("/music/Lantern.flac"));

        assert_eq!(read_at("file:///music/Lantern.flac#t=10"), slow_water);
        assert_eq!(read_at("file:///music/Lantern.flac?at=10"), slow_water);
        assert_eq!(read_at("file:///music/Lantern.flac?at=10#t=10"), slow_water);
        assert_eq!(
            read_at("file:///music/Lantern.flac#frames=0-44100"),
            slow_water
        );
        assert_eq!(
            read_at("file://localhost/music/Lantern.flac#t=10"),
            slow_water
        );
        assert_eq!(
            read_at("file:///music/Take%235%3F.flac"),
            Some(PathBuf::from("/music/Take#5?.flac"))
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_row_that_is_not_a_uri_keeps_a_mark_in_the_middle_of_its_name() {
        assert_eq!(
            read_at("/music/Take #5?.flac"),
            Some(PathBuf::from("/music/Take #5?.flac"))
        );
        assert_eq!(
            read_at("Take #5.flac"),
            Some(PathBuf::from("/music/Take #5.flac"))
        );
    }

    #[cfg(windows)]
    fn nas() -> ShareHosts {
        ShareHosts::rooting([Path::new(r"\\?\UNC\nas\music")])
    }

    #[cfg(windows)]
    fn read_back(row: &str, beside: &Path) -> Option<PathBuf> {
        located(row, beside, &nas()).and_then(|held| held.as_path().map(Path::to_path_buf))
    }

    #[test]
    #[cfg(windows)]
    fn a_row_naming_a_share_no_root_is_on_is_read_as_no_location() {
        let beside = Path::new(r"C:\Music");

        assert_eq!(
            located("file://elsewhere/share/a.flac", beside, &nas()),
            None
        );
        assert_eq!(
            located("file://elsewhere/share/a.flac", beside, &ShareHosts::none()),
            None
        );
        assert!(located("file://NAS/music/a.flac", beside, &nas()).is_some());
        assert!(located("file://nas/music/a.flac", beside, &ShareHosts::none()).is_none());
    }

    #[test]
    #[cfg(windows)]
    fn a_file_beneath_the_sheet_is_named_from_it_whichever_prefix_either_carries() {
        let file = Path::new(r"\\?\C:\Music\Example Band\Lantern.flac");

        for beside in [r"C:\Music", r"\\?\C:\Music", r"c:\Music\"] {
            let beside = Path::new(beside);
            let row = as_a_row(file, beside).expect("a row");

            assert_eq!(row, r"Example Band\Lantern.flac", "beside {beside:?}");
            assert_eq!(read_back(&row, beside), Some(file.to_path_buf()));
        }

        let plain = Path::new(r"C:\Music\Example Band\Lantern.flac");
        let beside = Path::new(r"\\?\C:\Music");

        assert_eq!(
            as_a_row(plain, beside).expect("a row"),
            r"Example Band\Lantern.flac"
        );
    }

    #[test]
    #[cfg(windows)]
    fn a_file_elsewhere_is_written_as_a_uri_naming_its_drive_or_share() {
        let beside = Path::new(r"C:\Music");

        for (file, uri) in [
            (
                r"\\?\D:\Elsewhere\Tideline #1.flac",
                "file:///D:/Elsewhere/Tideline%20%231.flac",
            ),
            (r"C:\Elsewhere\a.flac", "file:///C:/Elsewhere/a.flac"),
            (
                r"\\?\UNC\nas\music\Lantern.flac",
                "file://nas/music/Lantern.flac",
            ),
        ] {
            let file = Path::new(file);
            let row = as_a_row(file, beside).expect("a row");

            assert_eq!(row, uri);
            assert_eq!(
                read_back(&row, beside),
                Some(path_text::verbatim(file)),
                "{row}"
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn every_format_written_on_windows_reads_back_the_files_it_named() {
        let beside = Path::new(r"C:\Music");
        let files = [
            Path::new(r"\\?\C:\Music\Example Band\Lantern.flac"),
            Path::new(r"\\?\D:\Elsewhere\Tideline #1.flac"),
            Path::new(r"\\?\UNC\nas\music\Dogs.flac"),
        ];
        let rows: Vec<SheetRow<'_>> = files
            .iter()
            .map(|&file| SheetRow {
                file,
                described: Described {
                    seconds: None,
                    artist: None,
                    title: String::from("Lantern"),
                },
                timed: None,
            })
            .collect();

        for format in [
            PlaylistFormat::M3u,
            PlaylistFormat::Pls,
            PlaylistFormat::Xspf,
        ] {
            let text = text_of(format, "Evening", &rows, beside).expect("a sheet");
            let (sheet, read_as) = parse(&text, beside, &nas());

            assert_eq!(read_as, format);
            assert!(
                !text.contains("%3F"),
                "{format:?} wrote a verbatim prefix: {text}"
            );
            assert_eq!(
                sheet
                    .locations
                    .iter()
                    .map(|listed| listed.location.as_path().map(Path::to_path_buf))
                    .collect::<Vec<_>>(),
                files
                    .iter()
                    .map(|file| Some(file.to_path_buf()))
                    .collect::<Vec<_>>(),
                "{format:?} did not read back what it wrote: {text}"
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn a_row_another_windows_player_wrote_reads_as_the_spelling_the_scan_stores() {
        let slow_water = Some(PathBuf::from(r"\\?\C:\Music\Example Band\Lantern.flac"));

        for beside in [r"C:\Music", r"\\?\C:\Music"] {
            let beside = Path::new(beside);

            assert_eq!(read_back(r"Example Band\Lantern.flac", beside), slow_water);
            assert_eq!(read_back("Example Band/Lantern.flac", beside), slow_water);
            assert_eq!(
                read_back(r"..\Music\Example Band\Lantern.flac", beside),
                slow_water
            );
            assert_eq!(
                read_back(r"C:\Music\Example Band\Lantern.flac", beside),
                slow_water
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_row_a_windows_player_wrote_still_reads_with_its_separators_turned() {
        let beside = Path::new("/music");

        assert_eq!(
            located("Example Band\\Lantern.flac", beside, &ShareHosts::none())
                .and_then(|held| held.as_path().map(Path::to_path_buf)),
            Some(PathBuf::from("/music/Example Band/Lantern.flac"))
        );
    }
}
