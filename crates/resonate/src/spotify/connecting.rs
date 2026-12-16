use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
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
    ConnectAnswer, ConnectKey, ConnectRefusal, ConnectRepeat, ConnectShown, ConnectSong,
    Connecting as ConnectingSeam, SoloistShown,
};

use crate::{
    config::{self, Config},
    providers, spotify,
    spotify::exclusive::Exclusive,
};

const VOLUME_AT_MOST: u16 = 100;

struct ConfigRead {
    modified: Option<SystemTime>,
    config: Config,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProgramStamp {
    program: PathBuf,
    modified: Option<SystemTime>,
    length: u64,
}

impl ProgramStamp {
    fn of(program: &Path) -> Option<Self> {
        let facts = program.metadata().ok()?;

        Some(Self {
            program: program.to_path_buf(),
            modified: facts.modified().ok(),
            length: facts.len(),
        })
    }
}

struct BuildRead {
    stamp: ProgramStamp,
    build: Option<Build>,
}

struct Fetching<'a>(&'a AtomicBool);

impl Drop for Fetching<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(super) struct Connecting {
    settings: Option<PathBuf>,
    fetching: AtomicBool,
    config: Mutex<Option<ConfigRead>>,
    build: Arc<Mutex<Option<BuildRead>>>,
    reading: Arc<AtomicBool>,
    exclusive: Option<Arc<Exclusive>>,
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

fn ready_with(build: Option<&Build>) -> SoloistShown {
    SoloistShown::Ready {
        build: build.map(|build| build.version.to_string()),
        expires: build.map(Build::expires),
    }
}

impl Connecting {
    pub(super) fn over(settings: Option<PathBuf>) -> Self {
        Self {
            settings,
            fetching: AtomicBool::new(false),
            config: Mutex::new(None),
            build: Arc::new(Mutex::new(None)),
            reading: Arc::new(AtomicBool::new(false)),
            exclusive: None,
        }
    }

    pub(super) fn exclusive(mut self, exclusive: Arc<Exclusive>) -> Self {
        self.exclusive = Some(exclusive);
        self
    }

    fn zones_paused(&self) {
        if let Some(exclusive) = self.exclusive.as_ref() {
            exclusive.zones_paused();
        }
    }

    fn spotify_sounds(&self) -> bool {
        self.exclusive
            .as_ref()
            .is_some_and(|exclusive| exclusive.sounding_away())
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

    fn read_build(held: &Mutex<Option<BuildRead>>, program: &Path) {
        let Some(stamp) = ProgramStamp::of(program) else {
            return;
        };

        if held.lock().as_ref().is_some_and(|read| read.stamp == stamp) {
            return;
        }

        let build = build_of(program).ok();

        *held.lock() = Some(BuildRead { stamp, build });
    }

    fn built(&self, program: &Path) -> Option<Build> {
        let stamp = ProgramStamp::of(program)?;
        let held = self.build.lock();

        match held.as_ref() {
            Some(read) if read.stamp == stamp => read.build.clone(),
            _ => {
                drop(held);
                self.read_in_the_background(program);
                None
            }
        }
    }

    fn read_in_the_background(&self, program: &Path) {
        if self.reading.swap(true, Ordering::AcqRel) {
            return;
        }

        let held = Arc::clone(&self.build);
        let reading = Arc::clone(&self.reading);
        let program = program.to_path_buf();
        let spawned = thread::Builder::new()
            .name("resonate-soloist-build".to_owned())
            .spawn(move || {
                Self::read_build(&held, &program);
                reading.store(false, Ordering::Release);
            });

        if let Err(error) = spawned {
            tracing::warn!(%error, "Soloist's build could not be read");
            self.reading.store(false, Ordering::Release);
        }
    }

    fn ready(&self) -> SoloistShown {
        ready_with(
            providers::spotify_program(self.settings.clone())
                .and_then(|program| self.built(&program))
                .as_ref(),
        )
    }

    pub(super) fn read_at_startup(&self) {
        if let Some(program) = self.program_when_stopped() {
            self.read_in_the_background(&program);
        }
    }

    fn expired(&self) -> SoloistShown {
        SoloistShown::Expired {
            expired: providers::spotify_program(self.settings.clone())
                .and_then(|program| self.built(&program))
                .map(|build| build.expires()),
        }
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
            Running::Expired => self.expired(),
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

fn answered<T>(asked: Asked, result: resonate_providers::Result<T>) -> ConnectAnswer {
    result.map(|_| ()).map_err(|error| {
        tracing::debug!(%error, ?asked, "Spotify did not take the window's request");
        refusal_of(&error)
    })
}

fn refusal_of(error: &resonate_providers::Error) -> ConnectRefusal {
    match error {
        resonate_providers::Error::NotGranted { .. } => ConnectRefusal::SignInAgain,
        resonate_providers::Error::NotPaired { .. } => ConnectRefusal::NotPaired,
        _ => ConnectRefusal::NotTaken,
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

    fn press(&self, key: ConnectKey) -> ConnectAnswer {
        let connect = self.connect().ok_or(ConnectRefusal::NotPaired)?;

        if key == ConnectKey::Toggle && !self.spotify_sounds() {
            self.zones_paused();
        }
        answered(Asked::Key, connect.press(key_pressed(key)))
    }

    fn play(&self, what: &MediaLocation, from: Option<&MediaLocation>) -> ConnectAnswer {
        let named = Named::read(what, &source()).ok_or(ConnectRefusal::NotTaken)?;
        let from = from.and_then(song_named);
        let spotify =
            providers::spotify_played(self.settings.clone()).ok_or(ConnectRefusal::NotPaired)?;

        self.zones_paused();
        answered(Asked::Play, spotify.played(&named, from.as_ref()))
    }

    fn enqueue(&self, song: &MediaLocation) -> ConnectAnswer {
        let id = song_named(song).ok_or(ConnectRefusal::NotTaken)?;
        let connect = self.connect().ok_or(ConnectRefusal::NotPaired)?;

        answered(Asked::Enqueue, connect.enqueue(&id))
    }

    fn fetch(&self) -> bool {
        if self.fetching.swap(true, Ordering::AcqRel) {
            return false;
        }

        let _fetching = Fetching(&self.fetching);

        match spotify::fetch_soloist_quietly(&self.config_now()) {
            Ok(()) => {
                *self.build.lock() = None;
                if let Some(program) = self.program_when_stopped() {
                    Self::read_build(&self.build, &program);
                }
                true
            }
            Err(error) => {
                tracing::warn!(%error, "Soloist was not fetched");
                false
            }
        }
    }

    fn start(&self) -> bool {
        if let Some(program) = providers::spotify_program(self.settings.clone()) {
            self.read_in_the_background(&program);
        }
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
    fn a_location_that_is_not_spotifys_is_not_taken_and_a_computer_with_no_soloist_is_not_paired() {
        let connecting = Connecting::over(None);
        let local = MediaLocation::local("/music/song.flac");
        let spotify = SpotifyUri::parse(A_TRACK)
            .expect("a track")
            .named()
            .location(&source());

        assert_eq!(connecting.play(&local, None), Err(ConnectRefusal::NotTaken));
        assert_eq!(
            connecting.play(&spotify, None),
            Err(ConnectRefusal::NotPaired)
        );
        assert_eq!(connecting.enqueue(&local), Err(ConnectRefusal::NotTaken));
        assert_eq!(connecting.enqueue(&spotify), Err(ConnectRefusal::NotPaired));
        assert_eq!(
            connecting.press(ConnectKey::Toggle),
            Err(ConnectRefusal::NotPaired)
        );
    }

    #[test]
    fn a_missing_grant_and_a_missing_pairing_are_told_apart_from_any_other_refusal() {
        let provider = source();

        assert_eq!(
            refusal_of(&resonate_providers::Error::NotGranted {
                provider: provider.clone(),
                op: resonate_providers::ProviderOp::Playback,
                scope: "user-modify-playback-state",
            }),
            ConnectRefusal::SignInAgain
        );
        assert_eq!(
            refusal_of(&resonate_providers::Error::NotPaired {
                provider: provider.clone()
            }),
            ConnectRefusal::NotPaired
        );
        assert_eq!(
            refusal_of(&resonate_providers::Error::Unreadable {
                provider,
                op: resonate_providers::ProviderOp::Playback
            }),
            ConnectRefusal::NotTaken
        );
    }

    #[cfg(unix)]
    fn program_saying(folder: &Path, line: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;

        let program = folder.join("soloist");

        std::fs::create_dir_all(folder).expect("a scratch folder");
        std::fs::write(&program, format!("#!/bin/sh\necho '{line}'\n")).expect("a program");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("a program that runs");
        program
    }

    #[cfg(unix)]
    #[test]
    fn fetching_again_shows_the_new_build_and_its_new_lapse() {
        let folder = std::env::temp_dir().join(format!("resonate-build-{}", std::process::id()));
        let held = Mutex::new(None);

        let program = program_saying(
            &folder,
            "soloist 1.3.7.296 build 1786989713 (20260817) (gb24005ef46) (linux/x86_64)",
        );
        Connecting::read_build(&held, &program);
        let first = held.lock().as_ref().and_then(|read| read.build.clone());

        let program = program_saying(
            &folder,
            "soloist 1.4.0.300 build 1790000000 (20261001) (gb24005ef46) (linux/x86_64) again",
        );
        Connecting::read_build(&held, &program);
        let second = held.lock().as_ref().and_then(|read| read.build.clone());

        let _ = std::fs::remove_dir_all(&folder);

        assert_eq!(first.expect("a build").version.as_ref(), "1.3.7.296");
        let second = second.expect("a build");

        assert_eq!(second.version.as_ref(), "1.4.0.300");
        assert_ne!(second.expires(), first_expiry());
    }

    #[cfg(unix)]
    fn first_expiry() -> resonate_core::CivilDate {
        Build::read("soloist 1.3.7.296 build 1786989713 (20260817) (x)")
            .expect("a build")
            .expires()
    }

    #[test]
    fn a_ready_soloist_whose_build_is_not_known_is_still_ready_with_no_build() {
        assert_eq!(
            ready_with(None),
            SoloistShown::Ready {
                build: None,
                expires: None
            }
        );

        let build =
            Build::read("soloist 1.3.7.296 build 1786989713 (20260817) (x)").expect("a build");

        assert_eq!(
            ready_with(Some(&build)),
            SoloistShown::Ready {
                build: Some("1.3.7.296".to_owned()),
                expires: Some(build.expires())
            }
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_build_is_cached_as_unknown_and_reads_as_ready_without_a_build() {
        let folder = std::env::temp_dir().join(format!("resonate-unread-{}", std::process::id()));
        let held = Mutex::new(None);
        let program = program_saying(&folder, "not a version line");

        Connecting::read_build(&held, &program);

        let read = held.lock().as_ref().map(|read| read.build.clone());
        let _ = std::fs::remove_dir_all(&folder);

        assert_eq!(read, Some(None));
        assert!(matches!(
            ready_with(None),
            SoloistShown::Ready { build: None, .. }
        ));
    }
}
