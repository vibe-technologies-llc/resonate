use std::{fmt, path::PathBuf, str::FromStr, time::Duration};

use resonate_core::{SampleRate, Speed};
use resonate_words::Language;

use crate::{Error, Result, scenes};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum SceneName {
    Empty,
    HugeLibrary,
    LongTitles,
    HebrewRtl,
    PlayingWithLyrics,
    Offline,
    Errors,
    PartyGuest,
}

impl SceneName {
    pub const ALL: [Self; 8] = [
        Self::Empty,
        Self::HugeLibrary,
        Self::LongTitles,
        Self::HebrewRtl,
        Self::PlayingWithLyrics,
        Self::Offline,
        Self::Errors,
        Self::PartyGuest,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::HugeLibrary => "huge-library",
            Self::LongTitles => "long-titles",
            Self::HebrewRtl => "hebrew-rtl",
            Self::PlayingWithLyrics => "playing-with-lyrics",
            Self::Offline => "offline",
            Self::Errors => "errors",
            Self::PartyGuest => "party-guest",
        }
    }

    pub fn scene(self) -> Scene {
        scenes::built(self)
    }
}

impl fmt::Display for SceneName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SceneName {
    type Err = Error;

    fn from_str(asked: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|name| name.as_str() == asked.trim())
            .ok_or_else(|| Error::NoSuchScene {
                asked: asked.to_owned(),
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Online {
    On,
    Off,
}

impl Online {
    pub const fn is_on(self) -> bool {
        matches!(self, Self::On)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Sound,
    Vanishes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    pub rate: SampleRate,
    pub bits: u16,
}

impl Sound {
    pub const CD: Self = Self {
        rate: SampleRate::HZ_44100,
        bits: 16,
    };
    pub const HI_RES: Self = Self {
        rate: SampleRate::HZ_96000,
        bits: 24,
    };

    pub const fn bytes_per_sample(self) -> u16 {
        self.bits / 8
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub number: u32,
    pub length: Duration,
    pub lyrics: Option<String>,
    pub body: Body,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cover {
    pub seed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Album {
    pub title: String,
    pub artist: String,
    pub year: u16,
    pub genre: String,
    pub cover: Cover,
    pub sound: Sound,
    pub songs: Vec<Song>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct SongId {
    pub album: usize,
    pub song: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queue {
    pub rows: Vec<SongId>,
    pub row: usize,
    pub at: Duration,
    pub playing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    Love,
    Fire,
    Laugh,
    Clap,
    Dance,
    Wow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saying {
    Words(String),
    Reaction(Reaction),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: [u8; 16],
    pub name: String,
    pub host: bool,
    pub me: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: u64,
    pub from: usize,
    pub saying: Saying,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Party {
    pub link: String,
    pub people: Vec<Person>,
    pub song: SongId,
    pub chat: Vec<Line>,
    pub round_trip: Duration,
}

impl Party {
    pub fn host(&self) -> Option<&Person> {
        self.people.iter().find(|person| person.host)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playlist {
    pub name: String,
    pub songs: Vec<SongId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listen {
    pub song: SongId,
    pub before: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub at: Duration,
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Passage {
    pub from: Duration,
    pub to: Option<Duration>,
}

#[derive(Clone, Copy, Debug)]
pub struct Placed<'a> {
    pub id: SongId,
    pub album: &'a Album,
    pub song: &'a Song,
}

impl Placed<'_> {
    pub fn file(&self) -> PathBuf {
        [
            self.album.artist.as_str(),
            self.album.title.as_str(),
            &format!("{}.{FILE_EXTENSION}", self.song.title),
        ]
        .iter()
        .collect()
    }

    pub fn file_name(&self) -> String {
        format!("{}.{FILE_EXTENSION}", self.song.title)
    }

    pub fn key(&self) -> String {
        format!("{:03}/{:02}.{FILE_EXTENSION}", self.id.album, self.id.song)
    }
}

pub const FILE_EXTENSION: &str = "wav";

pub const LAB_DAY: &str = "2026-06-15";

pub const LAB_MOMENT: Duration = Duration::from_secs(1_781_524_800);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    pub name: SceneName,
    pub language: Language,
    pub online: Online,
    pub albums: Vec<Album>,
    pub queue: Option<Queue>,
    pub party: Option<Party>,
    pub playlists: Vec<Playlist>,
    pub listens: Vec<Listen>,
    pub second_zone: Option<String>,
    pub bookmarks: Vec<Bookmark>,
    pub looped: Option<Passage>,
    pub speed: Speed,
}

impl Scene {
    pub fn songs(&self) -> impl Iterator<Item = Placed<'_>> {
        self.albums.iter().enumerate().flat_map(|(at, album)| {
            album
                .songs
                .iter()
                .enumerate()
                .map(move |(song_at, song)| Placed {
                    id: SongId {
                        album: at,
                        song: song_at,
                    },
                    album,
                    song,
                })
        })
    }

    pub fn placed(&self, id: SongId) -> Option<Placed<'_>> {
        let album = self.albums.get(id.album)?;
        let song = album.songs.get(id.song)?;

        Some(Placed { id, album, song })
    }

    pub fn song_count(&self) -> usize {
        self.albums.iter().map(|album| album.songs.len()).sum()
    }

    pub fn playing(&self) -> Option<Placed<'_>> {
        let queue = self.queue.as_ref()?;

        self.placed(*queue.rows.get(queue.row)?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::Body;

    const REFUSED_IN_A_FILE_NAME: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    const NAME_BYTES_AT_MOST: usize = 255;

    #[test]
    fn every_scene_is_named_once_and_read_back_from_its_name() {
        let names: BTreeSet<&str> = SceneName::ALL.iter().map(|name| name.as_str()).collect();

        assert_eq!(names.len(), SceneName::ALL.len());

        for name in SceneName::ALL {
            assert_eq!(name.as_str().parse::<SceneName>().expect("a scene"), name);
            assert_eq!(name.scene().name, name);
        }

        assert!(matches!(
            "nowhere".parse::<SceneName>(),
            Err(Error::NoSuchScene { asked }) if asked == "nowhere"
        ));
    }

    #[test]
    fn every_song_a_scene_holds_has_a_file_of_its_own_a_filesystem_would_take() {
        for name in SceneName::ALL {
            let scene = name.scene();
            let files: BTreeSet<PathBuf> = scene.songs().map(|placed| placed.file()).collect();
            let keys: BTreeSet<String> = scene.songs().map(|placed| placed.key()).collect();

            assert_eq!(files.len(), scene.song_count(), "{name}");
            assert_eq!(keys.len(), scene.song_count(), "{name}");

            for placed in scene.songs() {
                for piece in [
                    placed.album.artist.as_str(),
                    placed.album.title.as_str(),
                    &placed.file_name(),
                ] {
                    assert!(!piece.contains(REFUSED_IN_A_FILE_NAME), "{piece}");
                    assert!(piece.len() <= NAME_BYTES_AT_MOST, "{piece}");
                }
            }
        }
    }

    #[test]
    fn what_a_scene_queues_and_plays_at_the_party_is_a_song_it_holds() {
        for name in SceneName::ALL {
            let scene = name.scene();

            if let Some(queue) = &scene.queue {
                assert!(queue.row < queue.rows.len(), "{name}");

                for row in &queue.rows {
                    assert!(scene.placed(*row).is_some(), "{name}");
                }
            }

            if let Some(party) = &scene.party {
                assert!(scene.placed(party.song).is_some(), "{name}");
                assert_eq!(party.people.iter().filter(|person| person.me).count(), 1);
                assert!(party.host().is_some_and(|host| !host.me));

                for line in &party.chat {
                    assert!(line.from < party.people.len(), "{name}");
                }
            }
        }
    }

    #[test]
    fn what_a_scene_keeps_is_of_songs_it_holds_and_of_moments_in_the_one_playing() {
        for name in SceneName::ALL {
            let scene = name.scene();
            let length = scene.playing().map(|placed| placed.song.length);
            let within = |at: Duration| length.is_some_and(|length| at < length);

            for playlist in &scene.playlists {
                assert!(
                    !playlist.name.is_empty() && !playlist.songs.is_empty(),
                    "{name}"
                );

                for song in &playlist.songs {
                    assert!(scene.placed(*song).is_some(), "{name}");
                }
            }

            for listen in &scene.listens {
                assert!(scene.placed(listen.song).is_some(), "{name}");
                assert!(!listen.before.is_zero(), "{name}");
            }

            for bookmark in &scene.bookmarks {
                assert!(within(bookmark.at), "{name}");
            }

            if let Some(passage) = scene.looped {
                assert!(within(passage.from), "{name}");
                assert!(
                    passage.to.is_none_or(|to| to > passage.from && within(to)),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn each_scene_holds_the_state_it_is_named_for() {
        let huge = SceneName::HugeLibrary.scene();
        let hebrew = SceneName::HebrewRtl.scene();
        let lyrics = SceneName::PlayingWithLyrics.scene();
        let errors = SceneName::Errors.scene();

        assert_eq!(SceneName::Empty.scene().song_count(), 0);
        assert!(SceneName::Empty.scene().queue.is_none());
        assert_eq!(
            huge.song_count(),
            crate::HUGE_LIBRARY_ARTISTS
                * crate::HUGE_LIBRARY_ALBUMS_AN_ARTIST
                * crate::HUGE_LIBRARY_SONGS_AN_ALBUM
        );
        assert_eq!(hebrew.language, Language::Hebrew);
        assert!(
            lyrics
                .playing()
                .is_some_and(|placed| placed.song.lyrics.is_some())
        );
        assert!(lyrics.queue.as_ref().is_some_and(|queue| queue.playing));
        assert_eq!(SceneName::Offline.scene().online, Online::Off);
        assert_eq!(
            errors.playing().map(|placed| placed.song.body),
            Some(Body::Vanishes)
        );
        assert!(SceneName::PartyGuest.scene().party.is_some());
    }
}
