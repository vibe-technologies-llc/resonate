use std::path::Path;

use resonate_core::{folded_letters, names_audio};
use resonate_providers::{Album, Id, Rating, Song};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;

const MOST_DIGITS_OF_A_TRACK_NUMBER: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shelf {
    Torrents,
    Usenet,
    Web,
}

impl Shelf {
    pub(crate) const ALL: [Self; 3] = [Self::Torrents, Self::Usenet, Self::Web];

    pub(crate) const fn route(self) -> &'static str {
        match self {
            Self::Torrents => "torrents",
            Self::Usenet => "usenet",
            Self::Web => "webdl",
        }
    }

    pub(crate) const fn names_its_download_by(self) -> &'static str {
        match self {
            Self::Torrents => "torrent_id",
            Self::Usenet => "usenet_id",
            Self::Web => "web_id",
        }
    }

    fn of_route(route: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|shelf| shelf.route() == route)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DownloadId {
    pub(crate) shelf: Shelf,
    pub(crate) number: u64,
}

impl DownloadId {
    pub(crate) fn read(id: &Id) -> Option<Self> {
        let (route, number) = id.as_str().split_once('-')?;
        Some(Self {
            shelf: Shelf::of_route(route)?,
            number: number.parse().ok()?,
        })
    }

    fn id(self) -> Option<Id> {
        Id::new(&format!("{}-{}", self.shelf.route(), self.number))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileId {
    pub(crate) download: DownloadId,
    pub(crate) number: u64,
}

impl FileId {
    pub(crate) fn read(id: &Id) -> Option<Self> {
        let (download, number) = id.as_str().rsplit_once('-')?;
        Some(Self {
            download: DownloadId::read(&Id::new(download)?)?,
            number: number.parse().ok()?,
        })
    }

    fn id(self) -> Option<Id> {
        Id::new(&format!("{}-{}", self.download.id()?, self.number))
    }
}

pub(crate) fn readable<T: DeserializeOwned>(listed: Vec<Value>) -> Vec<T> {
    listed
        .into_iter()
        .filter_map(|item| {
            serde_json::from_value(item)
                .inspect_err(|error| {
                    tracing::debug!(%error, "a TorBox listing that does not read is passed over");
                })
                .ok()
        })
        .collect()
}

fn files_readable<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Vec<FileDoc>, D::Error> {
    Ok(readable(
        Option::<Vec<Value>>::deserialize(deserializer)?.unwrap_or_default(),
    ))
}

#[derive(Deserialize)]
pub(crate) struct DownloadDoc {
    pub(crate) id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    download_present: Option<bool>,
    #[serde(default, deserialize_with = "files_readable")]
    files: Vec<FileDoc>,
}

#[derive(Deserialize)]
struct FileDoc {
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    short_name: Option<String>,
    #[serde(default)]
    infected: Option<bool>,
}

impl FileDoc {
    fn path(&self) -> &str {
        self.name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .or(self.short_name.as_deref())
            .unwrap_or_default()
    }

    fn is_a_song(&self) -> bool {
        self.infected != Some(true) && names_audio(Path::new(self.path()))
    }

    fn folder_and_stem(&self) -> (&str, &str) {
        let (folder, name) = self.path().rsplit_once('/').unwrap_or(("", self.path()));
        (folder, name.rsplit_once('.').map_or(name, |(stem, _)| stem))
    }

    fn suffix(&self) -> Option<String> {
        Path::new(self.path())
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Spaced {
    NumbersATrack,
    IsPartOfTheTitle,
}

fn leading_digits(stem: &str) -> (&str, &str) {
    let digits = stem.bytes().take_while(u8::is_ascii_digit).count();
    stem.split_at(digits)
}

fn numbers_with_a_zero_and_a_space(stem: &str) -> bool {
    let (digits, rest) = leading_digits(stem);
    digits.len() > 1 && digits.starts_with('0') && rest.starts_with([' ', '_'])
}

fn numbered(stem: &str, spaced: Spaced) -> (Option<u32>, String) {
    let whole = || (None, stem.trim().to_owned());
    let (digits, rest) = leading_digits(stem);

    if digits.is_empty() || digits.len() > MOST_DIGITS_OF_A_TRACK_NUMBER {
        return whole();
    }

    let apart = rest.trim_start_matches([' ', '_']);
    let title = match apart.strip_prefix(['.', '-', ')']) {
        Some(title) if apart.len() < rest.len() || title.starts_with([' ', '_']) => title,
        Some(title) if apart.starts_with('.') => title,
        _ if apart.len() < rest.len() && spaced == Spaced::NumbersATrack => apart,
        _ => return whole(),
    };
    let title = title.trim_matches([' ', '_', '-']);

    if title.is_empty() {
        return whole();
    }
    (digits.parse().ok(), title.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Download {
    pub(crate) album: Album,
    pub(crate) songs: Vec<Song>,
}

impl DownloadDoc {
    pub(crate) fn read(self, shelf: Shelf) -> Option<Download> {
        if self.download_present == Some(false) {
            return None;
        }

        let download = DownloadId {
            shelf,
            number: self.id,
        };
        let mut files: Vec<FileDoc> = self.files.into_iter().filter(FileDoc::is_a_song).collect();

        let spaced = if files
            .iter()
            .any(|file| numbers_with_a_zero_and_a_space(file.folder_and_stem().1))
        {
            Spaced::NumbersATrack
        } else {
            Spaced::IsPartOfTheTitle
        };

        files.sort_by_cached_key(|file| {
            let (folder, stem) = file.folder_and_stem();
            let (track, title) = numbered(stem, spaced);
            (
                folder.to_lowercase(),
                track.unwrap_or(u32::MAX),
                title.to_lowercase(),
            )
        });

        let name = self
            .name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.id.to_string());

        let songs: Vec<Song> = files
            .iter()
            .filter_map(|file| {
                let (track, title) = numbered(file.folder_and_stem().1, spaced);
                let id = FileId {
                    download,
                    number: file.id,
                };
                Some(Song {
                    title,
                    track,
                    album: Some(name.clone()),
                    suffix: file.suffix(),
                    ..Song::only(id.id()?)
                })
            })
            .collect();

        if songs.is_empty() {
            return None;
        }
        Some(Download {
            album: Album {
                id: download.id()?,
                name,
                artist: None,
                year: None,
                songs: u32::try_from(songs.len()).ok(),
                cover: None,
                rating: Rating::Unmarked,
            },
            songs,
        })
    }
}

pub(crate) struct Sought(Vec<String>);

impl Sought {
    pub(crate) fn read(typed: &str) -> Option<Self> {
        let words: Vec<String> = typed
            .split_whitespace()
            .map(folded_letters)
            .filter(|word| !word.is_empty())
            .collect();
        (!words.is_empty()).then_some(Self(words))
    }

    pub(crate) fn names(&self, names: &[&str]) -> bool {
        let folded: Vec<String> = names.iter().map(|name| folded_letters(name)).collect();
        self.0
            .iter()
            .all(|word| folded.iter().any(|name| name.contains(word)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> Option<Download> {
        serde_json::from_str::<DownloadDoc>(json)
            .expect("a download")
            .read(Shelf::Torrents)
    }

    fn titled(download: &Download) -> Vec<(Option<u32>, &str)> {
        download
            .songs
            .iter()
            .map(|song| (song.track, song.title.as_str()))
            .collect()
    }

    #[test]
    fn an_id_reads_back_and_one_naming_no_shelf_or_number_is_none() {
        let download = DownloadId {
            shelf: Shelf::Web,
            number: 12,
        };
        let file = FileId {
            download,
            number: 3,
        };

        assert_eq!(download.id().as_ref().map(Id::as_str), Some("webdl-12"));
        assert_eq!(file.id().as_ref().map(Id::as_str), Some("webdl-12-3"));
        assert_eq!(FileId::read(&file.id().expect("an id")), Some(file));
        assert_eq!(
            DownloadId::read(&download.id().expect("an id")),
            Some(download)
        );

        for odd in ["12", "elsewhere-12", "torrents-x", "torrents-1&token=a"] {
            assert_eq!(DownloadId::read(&Id::new(odd).expect("an id")), None);
        }

        assert_eq!(FileId::read(&Id::new("torrents-12").expect("an id")), None);
    }

    #[test]
    fn a_track_number_is_told_from_a_title_that_begins_with_a_figure() {
        use Spaced::{IsPartOfTheTitle, NumbersATrack};

        for (stem, spaced, track, title) in [
            ("01 - Slow Water", IsPartOfTheTitle, Some(1), "Slow Water"),
            ("1. Slow Water", IsPartOfTheTitle, Some(1), "Slow Water"),
            ("01.Slow Water", IsPartOfTheTitle, Some(1), "Slow Water"),
            ("12_-_Slow Water", IsPartOfTheTitle, Some(12), "Slow Water"),
            ("10 Slow Water", NumbersATrack, Some(10), "Slow Water"),
            ("99 Balloons", IsPartOfTheTitle, None, "99 Balloons"),
            ("24-7", IsPartOfTheTitle, None, "24-7"),
            ("1979", NumbersATrack, None, "1979"),
            ("01", NumbersATrack, None, "01"),
            ("Slow Water", NumbersATrack, None, "Slow Water"),
        ] {
            assert_eq!(numbered(stem, spaced), (track, title.to_owned()), "{stem}");
        }
    }

    #[test]
    fn a_download_is_its_songs_in_order_with_what_is_no_song_left_out() {
        let download = read(
            r#"{"id": 7, "name": "Example Album", "download_present": true, "files": [
                {"id": 0, "name": "Example Album/10 Last.flac"},
                {"id": 1, "name": "Example Album/02 Second.FLAC"},
                {"id": 2, "name": "Example Album/cover.jpg"},
                {"id": 3, "name": "Example Album/01 First.flac"},
                {"id": 4, "name": "Example Album/03 Bad.flac", "infected": true},
                {"id": "odd"},
                {"id": 5, "short_name": "bonus.mp3"}
            ]}"#,
        )
        .expect("songs");

        assert_eq!(
            titled(&download),
            [
                (None, "bonus"),
                (Some(1), "First"),
                (Some(2), "Second"),
                (Some(10), "Last"),
            ]
        );
        assert_eq!(download.album.songs, Some(4));
        assert_eq!(download.songs[2].suffix.as_deref(), Some("flac"));
        assert_eq!(download.songs[1].id.as_str(), "torrents-7-3");
    }

    #[test]
    fn a_download_still_arriving_gone_or_holding_no_song_is_not_listed() {
        for json in [
            r#"{"id": 1, "name": "a", "files": null}"#,
            r#"{"id": 1, "name": "a", "download_present": false, "files": [{"id": 0, "name": "a.flac"}]}"#,
            r#"{"id": 1, "name": "a", "files": [{"id": 0, "name": "a.mkv"}]}"#,
        ] {
            assert_eq!(read(json), None, "{json}");
        }
    }

    #[test]
    fn words_are_sought_in_any_order_whatever_their_case_or_accents() {
        let sought = Sought::read("WATER bjork").expect("words");

        assert!(sought.names(&["Björk - Album", "Slow Water"]));
        assert!(!sought.names(&["Björk - Album"]));
        assert!(Sought::read("  ").is_none());
    }
}
