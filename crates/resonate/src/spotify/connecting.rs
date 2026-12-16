use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use parking_lot::Mutex;
use resonate_core::{MediaLocation, SourceId};
use resonate_providers::{Id, Named};
use resonate_spotify::{
    Connect, Key, SCHEME,
    soloist::{Build, EntityKind, Item, Repeat, Running, Soloist, Status, Target, build_of},
};
use resonate_ui::{
    ConnectKey, ConnectRepeat, ConnectShown, ConnectSong, Connecting as ConnectingSeam,
    SoloistShown,
};

use crate::{
    config::{self, Config},
    providers, spotify,
};

const VOLUME_AT_MOST: u16 = 100;

struct ConfigRead {
    modified: Option<SystemTime>,
    config: Config,
}

struct BuildRead {
    program: PathBuf,
    build: Option<Build>,
}

pub(super) struct Connecting {
    settings: Option<PathBuf>,
    fetching: AtomicBool,
    config: Mutex<Option<ConfigRead>>,
    build: Mutex<Option<BuildRead>>,
}

fn source() -> SourceId {
    SourceId::new(SCHEME).expect("a source name that is usable")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

const fn repeat_shown(repeat: Repeat) -> ConnectRepeat {
    match repeat {
        Repeat::Off => ConnectRepeat::Off,
        Repeat::Context => ConnectRepeat::Context,
        Repeat::Track => ConnectRepeat::Track,
    }
}

const fn repeat_pressed(repeat: ConnectRepeat) -> Repeat {
    match repeat {
        ConnectRepeat::Off => Repeat::Off,
        ConnectRepeat::Context => Repeat::Context,
        ConnectRepeat::Track => Repeat::Track,
    }
}

fn key_pressed(key: ConnectKey) -> Key {
    match key {
        ConnectKey::Toggle => Key::Toggle,
        ConnectKey::Next => Key::Next,
        ConnectKey::Previous => Key::Previous,
        ConnectKey::Seek(to) => Key::Seek(to),
        ConnectKey::Volume(volume) => {
            Key::Volume(u8::try_from(volume.min(VOLUME_AT_MOST)).unwrap_or(u8::MAX))
        }
        ConnectKey::Shuffle(on) => Key::Shuffle(on),
        ConnectKey::Repeat(repeat) => Key::Repeat(repeat_pressed(repeat)),
    }
}

fn song_of(item: &Item) -> ConnectSong {
    ConnectSong {
        title: item.name.clone(),
        artist: (!item.creators.is_empty()).then(|| item.creators.join(", ")),
        album: item.parent.clone(),
        cover: item.cover.clone(),
        advert: item.kind == EntityKind::Ad,
        location: item.uri.as_ref().map(|uri| uri.named().location(&source())),
    }
}

fn song_named(location: &MediaLocation) -> Option<Id> {
    match Named::read(location, &source())? {
        Named::Song(id) => Some(id),
        Named::Album(_) | Named::Artist(_) | Named::Mix(_) => None,
    }
}

impl Connecting {
    pub(super) const fn over(settings: Option<PathBuf>) -> Self {
        Self {
            settings,
            fetching: AtomicBool::new(false),
            config: Mutex::new(None),
            build: Mutex::new(None),
        }
    }

    fn config_now(&self) -> Config {
        *self.config.lock() = None;
        self.config()
    }

    fn config(&self) -> Config {
        let modified = self
            .settings
            .as_deref()
            .and_then(|path| path.metadata().ok())
            .and_then(|facts| facts.modified().ok());
        let mut held = self.config.lock();

        if let Some(read) = held.as_ref()
            && read.modified == modified
        {
            return read.config.clone();
        }

        let config = self
            .settings
            .as_deref()
            .and_then(|path| config::load(Some(path)).ok())
            .unwrap_or_default();

        *held = Some(ConfigRead {
            modified,
            config: config.clone(),
        });
        config
    }

    fn program_when_stopped(&self) -> Option<PathBuf> {
        let config = self.config();
        let folders = config::soloist_folders().ok()?;
        let setup = spotify::setup_of(
            config.spotify_soloist_key.as_deref().unwrap_or_default(),
            config.spotify_soloist_path.as_deref().unwrap_or_default(),
            config.spotify_device.as_deref().unwrap_or_default(),
            config.spotify_quality.unwrap_or_default(),
            false,
        );

        match setup {
            Some(setup) => spotify::program_of(&setup, &folders),
            None => {
                let fetched = folders.bin.join(Target::here()?.program());

                fetched.is_file().then_some(fetched)
            }
        }
    }

    fn build_of(&self, program: &Path) -> Option<Build> {
        let mut held = self.build.lock();

        if let Some(read) = held.as_ref()
            && read.program == program
        {
            return read.build.clone();
        }

        let build = build_of(program).ok();

        *held = Some(BuildRead {
            program: program.to_path_buf(),
            build: build.clone(),
        });
        build
    }

    fn ready(&self) -> SoloistShown {
        providers::spotify_program(self.settings.clone())
            .and_then(|program| self.build_of(&program))
            .map_or(SoloistShown::Failed, |build| SoloistShown::Ready {
                build: build.version.to_string(),
                expires: build.expires(),
            })
    }

    fn standing(&self, soloist: Option<&Soloist>) -> SoloistShown {
        if Target::here().is_none() {
            return SoloistShown::Unoffered;
        }
        if self.fetching.load(Ordering::Acquire) {
            return SoloistShown::Fetching;
        }

        let Some(soloist) = soloist else {
            return match self.program_when_stopped() {
                Some(_) => SoloistShown::Stopped,
                None => SoloistShown::Missing,
            };
        };

        match soloist.running() {
            Running::Stopped | Running::Starting => SoloistShown::Stopped,
            Running::Pairing => SoloistShown::Pairing {
                device: soloist.device(),
            },
            Running::Ready => self.ready(),
            Running::Expired => SoloistShown::Expired,
            Running::Failed => SoloistShown::Failed,
        }
    }

    fn connect(&self) -> Option<std::sync::Arc<Connect>> {
        providers::spotify_connection(self.settings.clone()).map(|(_, connect)| connect)
    }
}

#[derive(Clone, Copy, Debug)]
enum Asked {
    Key,
    Play,
    Enqueue,
}

fn answered<T>(asked: Asked, result: resonate_providers::Result<T>) -> bool {
    match result {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(%error, ?asked, "Spotify did not take the window's request");
            false
        }
    }
}

impl ConnectingSeam for Connecting {
    fn shown(&self) -> ConnectShown {
        let connection = providers::spotify_connection(self.settings.clone());
        let soloist = self.standing(connection.as_ref().map(|(soloist, _)| soloist));

        let Some((_, connect)) = connection else {
            return ConnectShown::resting(soloist);
        };

        let mirror = connect.mirror();
        let now = now_ms();

        ConnectShown {
            soloist,
            song: mirror.item.as_ref().map(song_of),
            playing: matches!(mirror.status, Status::Playing | Status::Buffering),
            position: mirror
                .position
                .map_or(Duration::ZERO, |position| position.now(now)),
            length: mirror.item.as_ref().and_then(|item| item.length),
            volume: u16::from(mirror.volume),
            shuffle: mirror.shuffle,
            repeat: repeat_shown(mirror.repeat),
            upcoming: mirror.upcoming.iter().map(song_of).collect(),
            seekable: mirror.seekable(),
            skippable: mirror.skippable(),
        }
    }

    fn press(&self, key: ConnectKey) -> bool {
        self.connect()
            .is_some_and(|connect| answered(Asked::Key, connect.press(key_pressed(key))))
    }

    fn play(&self, what: &MediaLocation, from: Option<&MediaLocation>) -> bool {
        let Some(named) = Named::read(what, &source()) else {
            return false;
        };
        let from = from.and_then(song_named);
        let Some(spotify) = providers::spotify_played(self.settings.clone()) else {
            return false;
        };

        answered(Asked::Play, spotify.played(&named, from.as_ref()))
    }

    fn enqueue(&self, song: &MediaLocation) -> bool {
        let (Some(id), Some(connect)) = (song_named(song), self.connect()) else {
            return false;
        };

        answered(Asked::Enqueue, connect.enqueue(&id))
    }

    fn fetch(&self) -> bool {
        if self.fetching.swap(true, Ordering::AcqRel) {
            return false;
        }

        let fetched = spotify::fetch_soloist_quietly(&self.config_now());

        self.fetching.store(false, Ordering::Release);
        match fetched {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "Soloist was not fetched");
                false
            }
        }
    }

    fn start(&self) -> bool {
        providers::spotify_restarted(self.settings.clone())
    }

    fn stop(&self) -> bool {
        providers::spotify_let_go(self.settings.clone());
        true
    }
}

#[cfg(test)]
mod tests {
    use resonate_spotify::SpotifyUri;

    use super::*;

    const A_TRACK: &str = "spotify:track:4uLU6hMCjMI75M1A2tKUQC";

    fn item(kind: EntityKind, uri: Option<&str>) -> Item {
        Item {
            uri: uri.and_then(SpotifyUri::parse),
            kind,
            name: Some("Title".to_owned()),
            creators: vec!["One".to_owned(), "Two".to_owned()],
            parent: Some("Record".to_owned()),
            length: Some(Duration::from_secs(200)),
            cover: Some("https://covers.example/a".to_owned()),
        }
    }

    #[test]
    fn a_song_is_shown_with_its_location_and_an_advert_with_none() {
        let song = song_of(&item(EntityKind::Track, Some(A_TRACK)));

        assert_eq!(song.title.as_deref(), Some("Title"));
        assert_eq!(song.artist.as_deref(), Some("One, Two"));
        assert_eq!(song.album.as_deref(), Some("Record"));
        assert!(!song.advert);
        assert_eq!(
            song.location,
            SpotifyUri::parse(A_TRACK).map(|uri| uri.named().location(&source()))
        );

        let advert = song_of(&item(EntityKind::Ad, None));

        assert!(advert.advert);
        assert_eq!(advert.location, None);
    }

    #[test]
    fn a_volume_beyond_a_hundred_is_pressed_as_a_hundred() {
        assert_eq!(key_pressed(ConnectKey::Volume(400)), Key::Volume(100));
        assert_eq!(key_pressed(ConnectKey::Volume(35)), Key::Volume(35));
        assert_eq!(
            key_pressed(ConnectKey::Repeat(ConnectRepeat::Track)),
            Key::Repeat(Repeat::Track)
        );
    }

    #[test]
    fn a_location_that_is_not_spotifys_or_a_computer_with_no_soloist_answers_false() {
        let connecting = Connecting::over(None);
        let local = MediaLocation::local("/music/song.flac");
        let spotify = SpotifyUri::parse(A_TRACK)
            .expect("a track")
            .named()
            .location(&source());

        assert!(!connecting.play(&local, None));
        assert!(!connecting.play(&spotify, None));
        assert!(!connecting.enqueue(&local));
        assert!(!connecting.enqueue(&spotify));
        assert!(!connecting.press(ConnectKey::Toggle));
    }
}
