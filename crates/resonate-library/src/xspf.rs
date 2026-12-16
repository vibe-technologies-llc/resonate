use std::{
    mem,
    path::{Path, PathBuf},
};

use resonate_core::{MediaLocation, ShareHosts};

use crate::{
    Result,
    sheet::{self, Listed, Sheet, SheetRow, Timed},
};

const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

const NAMESPACE: &str = "http://xspf.org/ns/0/";

const VLC_NAMESPACE: &str = "http://www.videolan.org/vlc/playlist/ns/0/";

const VLC_APPLICATION: &str = "http://www.videolan.org/vlc/playlist/0";

const EXTENSION: &str = "extension";

const VLC_OPTION: &str = "vlc:option";

const OPTION: &str = "option";

const XSPF_VERSION: u32 = 1;

const PLAYLIST: &str = "playlist";

const TRACK_LIST: &str = "trackList";

const TRACK: &str = "track";

const LOCATION: &str = "location";

const TITLE: &str = "title";

const CREATOR: &str = "creator";

const DURATION: &str = "duration";

const MILLISECONDS: u64 = 1_000;

const UNDER_THE_PLAYLIST: usize = 1;

const UNDER_A_TRACK: usize = 3;

const COMMENT_OPENS: &str = "!--";

const COMMENT_CLOSES: &str = "-->";

const CDATA_OPENS: &str = "![CDATA[";

const CDATA_CLOSES: &str = "]]>";

const INSTRUCTION: char = '?';

const MARKUP_DECLARATION: char = '!';

const XML_BASE: &str = "xml:base";

const PATH_SEPARATOR: char = '/';

const THE_SHEETS_OWN_FOLDER: usize = 1;

const QUOTES: [char; 2] = ['"', '\''];

const WHITESPACE: [char; 4] = [' ', '\t', '\r', '\n'];

const TAG_BREAKS: [char; 5] = [' ', '\t', '\r', '\n', '/'];

const ENTITIES: [(&str, char); 5] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
];

const HEXADECIMAL: [char; 2] = ['x', 'X'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Depth {
    Playlist,
    TrackList,
    Track,
}

enum Token<'a> {
    Opens(&'a str),
    Closes(&'a str),
    Empty,
    Text(&'a str),
}

#[derive(Clone, Debug)]
enum Base {
    Beside(PathBuf),
    Elsewhere,
}

impl Base {
    fn under(&self, declared: &str, hosts: &ShareHosts) -> Self {
        let Self::Beside(beside) = self else {
            return Self::Elsewhere;
        };
        let declared = sheet::forward_escaped(declared.trim());
        let folder = folder_of(&declared);

        match sheet::scheme_of(folder) {
            Some(_) => match sheet::local_file(folder, hosts) {
                Some(named) => Self::Beside(named),
                None => Self::Elsewhere,
            },
            None => match sheet::unescaped(folder) {
                Some(relative) => Self::Beside(beside.join(relative)),
                None => Self::Elsewhere,
            },
        }
    }

    fn beside(&self) -> Option<&Path> {
        match self {
            Self::Beside(beside) => Some(beside),
            Self::Elsewhere => None,
        }
    }
}

#[derive(Debug, Default)]
struct Offered {
    chosen: Option<MediaLocation>,
    alternates: usize,
    timed: Timed,
}

impl Offered {
    fn offer(&mut self, resolved: Option<MediaLocation>) {
        self.alternates += 1;

        if self.chosen.is_none() {
            self.chosen = resolved;
        }
    }

    fn count(self, sheet: &mut Sheet) {
        match self.chosen {
            Some(location) => sheet.locations.push(Listed {
                location,
                timed: self.timed,
            }),
            None if self.alternates > 0 => sheet.elsewhere += 1,
            None => {}
        }
    }
}

pub fn read(text: &str, beside: &Path, hosts: &ShareHosts) -> Sheet {
    let mut sheet = Sheet::default();
    let mut depth = Depth::Playlist;
    let mut bases = vec![Base::Beside(beside.to_path_buf())];
    let mut offered = Offered::default();
    let mut written = String::new();

    for token in Tokens::over(text) {
        match token {
            Token::Opens(tag) => {
                written.clear();

                let inner = inherited(&bases, tag, hosts);

                bases.push(inner);

                let element = element_of(tag);
                if element.eq_ignore_ascii_case(TRACK_LIST) {
                    depth = Depth::TrackList;
                } else if element.eq_ignore_ascii_case(TRACK) && depth == Depth::TrackList {
                    depth = Depth::Track;
                    offered = Offered::default();
                }
            }

            Token::Text(run) => written.push_str(run),
            Token::Empty => written.clear(),

            Token::Closes(tag) => {
                let base = closed(&mut bases);
                let element = element_of(tag);

                if element.eq_ignore_ascii_case(TRACK_LIST) {
                    depth = Depth::Playlist;
                } else if element.eq_ignore_ascii_case(TRACK) && depth == Depth::Track {
                    depth = Depth::TrackList;
                    mem::take(&mut offered).count(&mut sheet);
                } else if element.eq_ignore_ascii_case(LOCATION) && depth == Depth::Track {
                    offered.offer(referenced(&plain_text(&written), &base, hosts));
                } else if element.eq_ignore_ascii_case(OPTION) && depth == Depth::Track {
                    offered.timed.read(&plain_text(&written));
                } else if element.eq_ignore_ascii_case(TITLE) && depth == Depth::Playlist {
                    let named = plain_text(&written).trim().to_owned();

                    if !named.is_empty() {
                        sheet.declared = Some(named);
                    }
                }

                written.clear();
            }
        }
    }

    sheet
}

pub fn write(name: &str, rows: &[SheetRow<'_>], beside: &Path) -> Result<String> {
    let mut text = format!(
        "{DECLARATION}\n<{PLAYLIST} version=\"{XSPF_VERSION}\" xmlns=\"{NAMESPACE}\" \
         xmlns:vlc=\"{VLC_NAMESPACE}\">\n"
    );

    text.push_str(&element(
        UNDER_THE_PLAYLIST,
        TITLE,
        &marked_up(&sheet::one_line(name)),
    ));
    text.push_str(&format!("  <{TRACK_LIST}>\n"));

    for row in rows {
        let named = sheet::beside_or_absolute(row.file, beside);
        let described = &row.described;

        text.push_str(&format!("    <{TRACK}>\n"));
        text.push_str(&element(UNDER_A_TRACK, LOCATION, &uri(&named)?));
        text.push_str(&element(UNDER_A_TRACK, TITLE, &marked_up(&described.title)));

        if let Some(artist) = described.artist.as_deref() {
            text.push_str(&element(UNDER_A_TRACK, CREATOR, &marked_up(artist)));
        }

        if let Some(seconds) = described.seconds {
            text.push_str(&element(
                UNDER_A_TRACK,
                DURATION,
                &(seconds * MILLISECONDS).to_string(),
            ));
        }

        if let Some(timed) = row.timed {
            text.push_str(&options(timed));
        }

        text.push_str(&format!("    </{TRACK}>\n"));
    }

    text.push_str(&format!("  </{TRACK_LIST}>\n</{PLAYLIST}>\n"));
    Ok(text)
}

fn options(timed: Timed) -> String {
    let mut written = format!("      <{EXTENSION} application=\"{VLC_APPLICATION}\">\n");

    for (option, at) in [
        (sheet::START_TIME, timed.from),
        (sheet::STOP_TIME, timed.to),
    ] {
        if let Some(at) = at {
            written.push_str(&format!(
                "        <{VLC_OPTION}>{option}{}</{VLC_OPTION}>\n",
                sheet::written_seconds(at)
            ));
        }
    }

    written.push_str(&format!("      </{EXTENSION}>\n"));
    written
}

struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    const fn over(text: &'a str) -> Self {
        Self { rest: text }
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let Some(inside) = self.rest.strip_prefix('<') else {
            if self.rest.is_empty() {
                return None;
            }

            let ends = self.rest.find('<').unwrap_or(self.rest.len());
            let (run, rest) = self.rest.split_at(ends);

            self.rest = rest;
            return Some(Token::Text(run));
        };

        if let Some(comment) = inside.strip_prefix(COMMENT_OPENS) {
            self.rest = past(comment, COMMENT_CLOSES);
            return Some(Token::Empty);
        }

        if let Some(character_data) = inside.strip_prefix(CDATA_OPENS) {
            let ends = character_data.find(CDATA_CLOSES)?;

            self.rest = &character_data[ends + CDATA_CLOSES.len()..];
            return Some(Token::Text(&character_data[..ends]));
        }

        let ends = tag_ends(inside)?;
        let tag = &inside[..ends];

        self.rest = &inside[ends + 1..];

        if tag.starts_with([INSTRUCTION, MARKUP_DECLARATION]) {
            return Some(Token::Empty);
        }
        match tag.strip_prefix('/') {
            Some(closing) => Some(Token::Closes(closing)),
            None if tag.ends_with('/') => Some(Token::Empty),
            None => Some(Token::Opens(tag)),
        }
    }
}

struct Attributes<'a> {
    rest: &'a str,
}

impl<'a> Attributes<'a> {
    const fn of(tag: &'a str) -> Self {
        Self { rest: tag }
    }
}

impl<'a> Iterator for Attributes<'a> {
    type Item = (&'a str, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        let (before, rest) = self.rest.split_once('=')?;
        let name = before.trim_end().rsplit(WHITESPACE).next()?;
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|first| QUOTES.contains(first))?;

        let (value, rest) = rest[quote.len_utf8()..].split_once(quote)?;

        self.rest = rest;
        Some((name, value))
    }
}

fn tag_ends(inside: &str) -> Option<usize> {
    let mut quoted: Option<char> = None;

    for (at, character) in inside.char_indices() {
        match (quoted, character) {
            (None, '>') => return Some(at),
            (None, _) if QUOTES.contains(&character) => quoted = Some(character),
            (Some(opened), _) if opened == character => quoted = None,
            _ => {}
        }
    }
    None
}

fn attribute<'a>(tag: &'a str, named: &str) -> Option<&'a str> {
    Attributes::of(tag)
        .find(|(name, _)| name.eq_ignore_ascii_case(named))
        .map(|(_, value)| value)
}

fn inherited(bases: &[Base], tag: &str, hosts: &ShareHosts) -> Base {
    let outer = current(bases);

    match attribute(tag, XML_BASE) {
        Some(declared) => outer.under(&plain_text(declared), hosts),
        None => outer,
    }
}

fn closed(bases: &mut Vec<Base>) -> Base {
    let base = current(bases);

    if bases.len() > THE_SHEETS_OWN_FOLDER {
        bases.pop();
    }
    base
}

fn current(bases: &[Base]) -> Base {
    bases.last().cloned().unwrap_or(Base::Elsewhere)
}

fn folder_of(reference: &str) -> &str {
    match reference.rfind(PATH_SEPARATOR) {
        Some(at) => &reference[..=at],
        None => "",
    }
}

fn past<'a>(text: &'a str, closing: &str) -> &'a str {
    match text.find(closing) {
        Some(ends) => &text[ends + closing.len()..],
        None => "",
    }
}

fn referenced(reference: &str, base: &Base, hosts: &ShareHosts) -> Option<MediaLocation> {
    let reference = reference.trim();

    if reference.is_empty() {
        return None;
    }

    if sheet::scheme_of(reference).is_some() {
        return sheet::from_uri(reference, hosts);
    }

    Some(sheet::resolved(
        sheet::unescaped(&sheet::forward_escaped(sheet::path_of_reference(reference)))?,
        base.beside()?,
    ))
}

fn uri(named: &Path) -> Result<String> {
    let escaped = sheet::escaped(named);

    if named.is_absolute() {
        return Ok(format!("file://{escaped}"));
    }
    Ok(escaped)
}

fn element(indent: usize, name: &str, content: &str) -> String {
    format!(
        "{:indent$}<{name}>{content}</{name}>\n",
        "",
        indent = indent * 2
    )
}

fn element_of(tag: &str) -> &str {
    let name = tag.split(TAG_BREAKS).next().unwrap_or(tag);

    match name.split_once(':') {
        Some((_, local)) => local,
        None => name,
    }
}

fn marked_up(text: &str) -> String {
    let mut written = String::with_capacity(text.len());

    for character in text
        .chars()
        .filter(|character| is_an_xml_character(*character))
    {
        match ENTITIES.iter().find(|(_, marked)| *marked == character) {
            Some((named, _)) => written.push_str(&format!("&{named};")),
            None => written.push(character),
        }
    }
    written
}

const fn is_an_xml_character(character: char) -> bool {
    matches!(
        character,
        '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..
    )
}

const LONGEST_ENTITY: usize = 16;

fn plain_text(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }

    let mut written = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(at) = rest.find('&') {
        written.push_str(&rest[..at]);
        rest = &rest[at..];

        let reach = rest.floor_char_boundary(LONGEST_ENTITY + 2);
        let Some(ends) = rest[..reach].find(';') else {
            written.push('&');
            rest = &rest[1..];
            continue;
        };
        match entity(&rest[1..ends]) {
            Some(character) => {
                written.push(character);
                rest = &rest[ends + 1..];
            }

            None => {
                written.push('&');
                rest = &rest[1..];
            }
        }
    }

    written.push_str(rest);
    written
}

fn entity(named: &str) -> Option<char> {
    if let Some(numbered) = named.strip_prefix('#') {
        let code = match numbered.strip_prefix(HEXADECIMAL) {
            Some(hexadecimal) => u32::from_str_radix(hexadecimal, 16).ok()?,
            None => numbered.parse().ok()?,
        };

        return char::from_u32(code);
    }

    ENTITIES
        .iter()
        .find(|(name, _)| *name == named)
        .map(|(_, character)| *character)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_of_ampersands_never_closed_is_read_in_one_pass() {
        let opened = "&".repeat(512 * 1024);
        let started = std::time::Instant::now();

        let read = plain_text(&format!("{opened}&amp;&#x41;"));

        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(read, format!("{opened}&A"));
    }

    #[cfg(unix)]
    fn read_at(location: &str) -> Vec<PathBuf> {
        let text = format!(
            "<playlist><trackList><track><location>{location}</location></track></trackList></playlist>"
        );
        read(&text, Path::new("/music"), &ShareHosts::none())
            .locations
            .iter()
            .filter_map(|held| held.location.as_path().map(Path::to_path_buf))
            .collect()
    }

    #[test]
    fn a_character_xml_forbids_is_left_out_of_the_text_written_and_every_other_is_kept() {
        let written = marked_up("Bell\u{1}s & \u{8}Whistles\u{FFFE}\u{FFFF}\t\u{7F}\u{1F3B5}");

        assert_eq!(written, "Bells &amp; Whistles\t\u{7F}\u{1F3B5}");
    }

    #[test]
    #[cfg(unix)]
    fn a_location_is_read_up_to_its_query_or_fragment_whether_it_is_a_uri_or_relative() {
        let slow_water = vec![PathBuf::from("/music/Lantern.flac")];

        assert_eq!(read_at("file:///music/Lantern.flac#t=10"), slow_water);
        assert_eq!(read_at("file:///music/Lantern.flac?at=10"), slow_water);
        assert_eq!(read_at("Lantern.flac#t=10"), slow_water);
        assert_eq!(read_at("Lantern.flac?at=10"), slow_water);
        assert_eq!(
            read_at("Take%235.flac"),
            vec![PathBuf::from("/music/Take#5.flac")]
        );
    }
}
