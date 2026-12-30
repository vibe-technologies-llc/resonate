use std::path::Path;
#[cfg(feature = "online")]
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[cfg(feature = "online")]
use resonate_core::SpotifyQuality;
#[cfg(feature = "online")]
use resonate_core::{CivilDate, Switch};
#[cfg(feature = "online")]
use resonate_engine::NodeName;
#[cfg(feature = "online")]
use resonate_library::SoloistSetup;
use resonate_library::{Library, ProfileLink, Upkeep};
#[cfg(feature = "online")]
use resonate_providers::{ProviderOp, Result as ProviderResult};
#[cfg(feature = "online")]
use resonate_spotify::{
    Connect, Endpoints, SCHEME, SpotifyUri,
    soloist::{
        Build, Launch, Quality, Running, SOLOIST_CDN, Soloist, SoloistKey, Target, build_of,
        device_name, fetched_by_default, running_in as soloist_running_in,
    },
};

#[cfg(feature = "online")]
use crate::config::SoloistFolders;
use crate::{Error, Result, config, config::Config, error::ConfigKey, followed, online, words};
#[cfg(feature = "online")]
use crate::{metered, signals};

#[cfg(all(feature = "ui", feature = "online"))]
mod connecting;
#[cfg(all(feature = "ui", feature = "online"))]
mod exclusive;

#[cfg(feature = "online")]
const A_PAIRING_LAPSES_AFTER: Duration = Duration::from_secs(10 * 60);
#[cfg(feature = "online")]
const WATCHED_EVERY: Duration = Duration::from_millis(500);
#[cfg(feature = "online")]
const PLAYBACK_SCOPE: &str = "user-modify-playback-state";

pub fn sign_in(config: &Config, settings: &Path) -> Result<()> {
    let token = online::signed_in_to_spotify(config)?;

    config::store(settings, ConfigKey::SpotifyRefreshToken, token)?;
    said!(
        "{}",
        words::spotify::signed_in(settings.display().to_string())
    );
    said!("{}", words::spotify::follow_or_move());
    Ok(())
}

pub fn follow(library: &Library, config: &Config, upkeep: Upkeep) -> Result<()> {
    if !config.spotify_signed_in() {
        return Err(Error::NotSignedInToSpotify);
    }
    followed::follow_profile(library, config, &ProfileLink::SpotifyAccount, upkeep)
}

pub fn sign_out(library: &Library, settings: &Path) -> Result<()> {
    config::clear(settings, ConfigKey::SpotifyRefreshToken)?;

    let let_go = library.let_go_of_the_profile(&ProfileLink::SpotifyAccount)?;

    said!("{}", words::spotify::signed_out(let_go));
    Ok(())
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn connecting(
    settings: Option<PathBuf>,
    zones: &std::sync::Arc<resonate_engine::Zones>,
) -> std::sync::Arc<dyn resonate_ui::Connecting> {
    let away = std::sync::Arc::new(exclusive::SoloistAway::over(settings.clone()));
    let exclusive = exclusive::Exclusive::over(zones, away);

    exclusive.watch();

    let connecting = connecting::Connecting::over(settings).exclusive(exclusive);

    connecting.read_at_startup();
    std::sync::Arc::new(connecting)
}

#[cfg(feature = "online")]
pub fn setup_of(
    key: &str,
    program: &str,
    device: &str,
    quality: SpotifyQuality,
    normalise: bool,
) -> Option<SoloistSetup> {
    let named = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());

    Some(SoloistSetup {
        key: named(key)?,
        program: named(program),
        device: named(device),
        quality,
        normalise,
    })
}

#[cfg(feature = "online")]
pub const fn soloist_quality(quality: SpotifyQuality) -> Quality {
    match quality {
        SpotifyQuality::Spotifys => Quality::Spotifys,
        SpotifyQuality::Normal => Quality::Normal,
        SpotifyQuality::High => Quality::High,
        SpotifyQuality::VeryHigh => Quality::VeryHigh,
        SpotifyQuality::Lossless => Quality::Lossless,
    }
}

#[cfg(feature = "online")]
pub fn program_of(setup: &SoloistSetup, folders: &SoloistFolders) -> Option<PathBuf> {
    let program = match setup.program.as_deref().and_then(config::a_path) {
        Some(program) => program,
        None => folders.bin.join(Target::here()?.program()),
    };

    program.is_file().then_some(program)
}

#[cfg(feature = "online")]
pub fn launch_of(
    setup: &SoloistSetup,
    folders: &SoloistFolders,
    output: Option<&NodeName>,
) -> Option<Launch> {
    Some(Launch {
        program: program_of(setup, folders)?,
        key: SoloistKey::new(setup.key.clone()),
        device: device_name(&folders.data, setup.device.as_deref().unwrap_or_default()),
        data: folders.data.clone(),
        cache: folders.cache.clone(),
        output: output.map(|node| node.as_str().to_owned()),
        quality: soloist_quality(setup.quality),
        normalise: setup.normalise,
    })
}

#[cfg(feature = "online")]
fn online_or_refused(config: &Config) -> Result<()> {
    if config.is_on(Switch::Online) {
        Ok(())
    } else {
        Err(Error::OnlineOff)
    }
}

#[cfg(feature = "online")]
fn source() -> resonate_core::SourceId {
    resonate_core::SourceId::new(SCHEME).expect("a source name that is usable")
}

#[cfg(feature = "online")]
pub fn fetch_soloist(config: &Config) -> Result<()> {
    fetching(config, &config::soloist_folders()?, fetched_by_default)
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn fetch_soloist_quietly(config: &Config) -> Result<()> {
    fetched_quietly(config, &config::soloist_folders()?, fetched_by_default).map(drop)
}

#[cfg(feature = "online")]
fn fetching(
    config: &Config,
    folders: &SoloistFolders,
    fetch: impl FnOnce(&str, Target, &Path) -> ProviderResult<PathBuf>,
) -> Result<()> {
    let build = fetched_quietly(config, folders, fetch)?;

    said!(
        "{}",
        words::spotify::SoloistFetched {
            build: build.version.to_string(),
            expires: build.expires().day_month_and_year(),
        }
        .said()
    );
    Ok(())
}

#[cfg(feature = "online")]
fn fetched_quietly(
    config: &Config,
    folders: &SoloistFolders,
    fetch: impl FnOnce(&str, Target, &Path) -> ProviderResult<PathBuf>,
) -> Result<Build> {
    online_or_refused(config)?;

    let target = Target::here().ok_or(Error::NoSoloistHere)?;

    if metered::for_downloads(config).is_shut() {
        return Err(resonate_providers::Error::Metered {
            provider: source(),
            op: ProviderOp::Download,
        }
        .into());
    }

    let program = fetch(SOLOIST_CDN, target, &folders.bin)?;

    Ok(build_of(&program)?)
}

#[cfg(feature = "online")]
fn ready_launch(config: &Config, folders: &SoloistFolders) -> Result<Launch> {
    online_or_refused(config)?;

    let setup = setup_of(
        config.spotify_soloist_key.as_deref().unwrap_or_default(),
        config.spotify_soloist_path.as_deref().unwrap_or_default(),
        config.spotify_device.as_deref().unwrap_or_default(),
        config.spotify_quality.unwrap_or_default(),
        config.is_on(Switch::SpotifyNormalise),
    )
    .ok_or(Error::NoSoloistKey)?;
    let program = program_of(&setup, folders).ok_or(Error::SoloistMissing)?;

    if build_of(&program)?.expires() < CivilDate::at(std::time::SystemTime::now()) {
        return Err(Error::SoloistExpired);
    }

    launch_of(&setup, folders, pipewire_node_of(config)).ok_or(Error::SoloistMissing)
}

#[cfg(all(feature = "online", target_os = "linux"))]
fn pipewire_node_of(config: &Config) -> Option<&NodeName> {
    config.sink.as_ref()
}

#[cfg(all(feature = "online", not(target_os = "linux")))]
const fn pipewire_node_of(_config: &Config) -> Option<&NodeName> {
    None
}

#[cfg(feature = "online")]
enum Waited {
    Ready,
    Expired,
    Gave,
}

#[cfg(feature = "online")]
fn waited_for(
    soloist: &Soloist,
    within: Duration,
    interrupted: &AtomicBool,
    mut asking_to_pair: impl FnMut(),
) -> Waited {
    let deadline = Instant::now() + within;
    let mut seen = 0;
    let mut asked = false;

    loop {
        match soloist.running() {
            Running::Ready => return Waited::Ready,
            Running::Expired => return Waited::Expired,
            Running::Failed | Running::Stopped => return Waited::Gave,

            Running::Pairing if !asked => {
                asking_to_pair();
                asked = true;
            }

            Running::Pairing | Running::Starting => {}
        }

        if interrupted.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return Waited::Gave;
        }

        seen = soloist.changed_since(seen, WATCHED_EVERY);
    }
}

#[cfg(feature = "online")]
fn paired(soloist: &Soloist, interrupted: &AtomicBool) -> Result<()> {
    let device = soloist.device();

    match waited_for(soloist, A_PAIRING_LAPSES_AFTER, interrupted, || {
        said!("{}", words::spotify::pair_in_spotify(device.clone()));
    }) {
        Waited::Ready => Ok(()),
        Waited::Expired => Err(Error::SoloistExpired),
        Waited::Gave => Err(Error::SoloistNotPaired),
    }
}

#[cfg(feature = "online")]
fn interruption() -> (Arc<AtomicBool>, Option<signals::Interrupting>) {
    let interrupted = Arc::new(AtomicBool::new(false));
    let told = Arc::clone(&interrupted);

    (
        interrupted,
        signals::cancel_when_told(move || told.store(true, Ordering::Relaxed)),
    )
}

#[cfg(feature = "online")]
pub fn pair(config: &Config) -> Result<()> {
    let launch = ready_launch(config, &config::soloist_folders()?)?;
    let soloist = Soloist::started(launch)?;
    let (interrupted, _listening) = interruption();

    let paired = paired(&soloist, &interrupted);

    soloist.stopped();
    paired?;
    said!("{}", words::spotify::soloist_paired());
    Ok(())
}

#[cfg(feature = "online")]
pub fn play(config: &Config, uri: &str) -> Result<()> {
    online_or_refused(config)?;

    let wanted = SpotifyUri::parse(uri).ok_or_else(|| Error::NotASpotifyUri {
        uri: uri.to_owned(),
    })?;

    if !config.spotify_signed_in() {
        return Err(Error::NotSignedInToSpotify);
    }

    let launch = ready_launch(config, &config::soloist_folders()?)?;
    let bearer = online::spotify_bearer(config).ok_or(Error::NoSpotifyClient)?;
    let soloist = Soloist::started(launch)?;
    let (interrupted, _listening) = interruption();

    let played = paired(&soloist, &interrupted).and_then(|()| {
        let connect = Connect::new(soloist.clone(), bearer, Endpoints::spotify());

        connect.play(&wanted.named(), None)?;
        followed_until(&soloist, &interrupted);
        Ok(())
    });

    soloist.stopped();
    played
}

#[cfg(feature = "online")]
fn followed_until(soloist: &Soloist, interrupted: &AtomicBool) {
    let mut seen = 0;
    let mut shown = None;

    while !interrupted.load(Ordering::Relaxed) {
        seen = soloist.changed_since(seen, WATCHED_EVERY);

        let item = soloist.mirror().item;
        let song = item.as_ref().and_then(|item| {
            item.name
                .clone()
                .map(|title| (title, item.creators.first().cloned()))
        });

        if song != shown {
            match &song {
                Some((title, Some(artist))) => said!(
                    "{}",
                    words::spotify::NowPlaying {
                        title: title.clone(),
                        artist: artist.clone(),
                    }
                    .said()
                ),

                Some((title, None)) => {
                    said!("{}", words::spotify::now_playing_alone(title.clone()))
                }

                None => {}
            }

            shown = song;
        }
    }
}

#[cfg(feature = "online")]
pub fn status(config: &Config) -> Result<()> {
    online_or_refused(config)?;
    status_in(config, &config::soloist_folders()?)
}

#[cfg(feature = "online")]
fn status_in(config: &Config, folders: &SoloistFolders) -> Result<()> {
    let setup = setup_of(
        config.spotify_soloist_key.as_deref().unwrap_or_default(),
        config.spotify_soloist_path.as_deref().unwrap_or_default(),
        config.spotify_device.as_deref().unwrap_or_default(),
        config.spotify_quality.unwrap_or_default(),
        config.is_on(Switch::SpotifyNormalise),
    );
    let program = setup
        .as_ref()
        .and_then(|setup| program_of(setup, folders))
        .or_else(|| {
            let fetched = folders.bin.join(Target::here()?.program());
            fetched.is_file().then_some(fetched)
        });

    match program.as_deref().map(build_of) {
        Some(Ok(build)) => said!(
            "{}",
            words::spotify::StatusBuild {
                build: build.version.to_string(),
                expires: build.expires().day_month_and_year(),
            }
            .said()
        ),
        Some(Err(error)) => return Err(error.into()),
        None => said!("{}", words::spotify::status_not_fetched()),
    }

    match &setup {
        Some(setup) => said!(
            "{}",
            words::spotify::status_device(device_name(
                &folders.data,
                setup.device.as_deref().unwrap_or_default()
            ))
        ),
        None => said!("{}", words::spotify::status_no_key()),
    }

    let running = program
        .as_deref()
        .is_some_and(|program| soloist_running_in(&folders.data, program));

    if running {
        said!("{}", words::spotify::status_running());
    } else {
        said!("{}", words::spotify::status_stopped());
    }

    let allowed = online::spotify_bearer(config)
        .and_then(|bearer| bearer.bearing().ok())
        .is_some_and(|bearing| bearing.granted.allows(PLAYBACK_SCOPE));

    if allowed {
        said!("{}", words::spotify::status_playback_granted());
    } else {
        said!("{}", words::spotify::status_playback_not_granted());
    }
    Ok(())
}

#[cfg(not(feature = "online"))]
pub fn fetch_soloist(_config: &Config) -> Result<()> {
    Err(Error::NoSignIn)
}

#[cfg(not(feature = "online"))]
pub fn pair(_config: &Config) -> Result<()> {
    Err(Error::NoSignIn)
}

#[cfg(not(feature = "online"))]
pub fn play(_config: &Config, _uri: &str) -> Result<()> {
    Err(Error::NoSignIn)
}

#[cfg(not(feature = "online"))]
pub fn status(_config: &Config) -> Result<()> {
    Err(Error::NoSignIn)
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "online")]
    use std::{fs, path::PathBuf};

    #[cfg(feature = "online")]
    use resonate_core::{Switch, Switches};

    use super::*;

    #[cfg(feature = "online")]
    #[test]
    fn a_sign_in_with_online_off_or_no_client_is_refused_before_anything_is_asked() {
        let nowhere = PathBuf::from("/nowhere/resonate/config.toml");
        let offline = Config {
            switches: Switches::UNSAID.with(Switch::Online, false),
            spotify_client_id: Some("registered".to_owned()),
            ..Config::default()
        };

        assert!(matches!(sign_in(&offline, &nowhere), Err(Error::OnlineOff)));

        for blank in [None, Some("  ".to_owned())] {
            let unregistered = Config {
                spotify_client_id: blank,
                ..Config::default()
            };

            assert!(matches!(
                sign_in(&unregistered, &nowhere),
                Err(Error::NoSpotifyClient)
            ));
        }
    }

    #[cfg(feature = "online")]
    fn soloist_folders_in(name: &str) -> SoloistFolders {
        let folder =
            std::env::temp_dir().join(format!("resonate-spotify-{name}-{}", std::process::id()));

        SoloistFolders {
            bin: folder.join("bin"),
            data: folder.join("data"),
            cache: folder.join("cache"),
        }
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_fetch_or_pairing_with_online_off_or_no_key_is_refused_before_anything_is_asked() {
        let offline = Config {
            switches: Switches::UNSAID.with(Switch::Online, false),
            spotify_soloist_key: Some("key".to_owned()),
            ..Config::default()
        };
        let folders = soloist_folders_in("refused");

        let fetched = fetching(&offline, &folders, |_, _, _| {
            panic!("a fetch was asked of an offline listener")
        });

        assert!(matches!(fetched, Err(Error::OnlineOff)));
        assert!(matches!(
            ready_launch(&offline, &folders),
            Err(Error::OnlineOff)
        ));
        assert!(matches!(pair(&offline), Err(Error::OnlineOff)));
        assert!(matches!(
            play(&offline, "spotify:album:abc"),
            Err(Error::OnlineOff)
        ));
        assert!(matches!(status(&offline), Err(Error::OnlineOff)));

        for blank in [None, Some("  ".to_owned())] {
            let keyless = Config {
                spotify_soloist_key: blank,
                ..Config::default()
            };

            assert!(matches!(
                ready_launch(&keyless, &folders),
                Err(Error::NoSoloistKey)
            ));
        }

        let keyed = Config {
            spotify_soloist_key: Some("key".to_owned()),
            ..Config::default()
        };

        assert!(matches!(
            ready_launch(&keyed, &folders),
            Err(Error::SoloistMissing)
        ));
        assert!(matches!(
            play(&keyed, "not a link"),
            Err(Error::NotASpotifyUri { .. })
        ));
        assert!(matches!(
            play(&keyed, "spotify:album:4uLU6hMCjMI75M1A2tKUQC"),
            Err(Error::NotSignedInToSpotify)
        ));
    }

    #[cfg(all(feature = "online", unix))]
    #[test]
    fn a_status_run_leaves_a_running_soloist_alone() {
        use std::{os::unix::fs::PermissionsExt as _, process::Command};

        let folders = soloist_folders_in("status");
        let program = folders.bin.join("soloist-program");

        fs::create_dir_all(&folders.bin).expect("a folder");
        fs::create_dir_all(&folders.data).expect("a folder");
        fs::write(
            &program,
            "#!/bin/sh\nif [ \"$1\" = --version ]; then\necho 'soloist 1.3.7.296 build 1786989713 (20260817) (gb24005ef46) (linux/x86_64)'\nexit 0\nfi\nsleep 60 &\nchild=$!\ntrap 'kill $child; exit 0' TERM\nwait\n",
        )
        .expect("a program");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("it runs");

        let mut running = Command::new(&program).spawn().expect("a running soloist");

        std::thread::sleep(Duration::from_millis(300));
        fs::write(
            folders.data.join("resonate.pid"),
            format!("{} {}", running.id(), program.display()),
        )
        .expect("a pidfile");

        let config = Config {
            spotify_soloist_key: Some("key".to_owned()),
            spotify_soloist_path: Some(program.display().to_string()),
            ..Config::default()
        };

        status_in(&config, &folders).expect("a status");

        assert!(running.try_wait().expect("a status").is_none());
        assert!(folders.data.join("resonate.pid").exists());

        Command::new("kill")
            .args(["-TERM", &running.id().to_string()])
            .status()
            .expect("asked to end");
        running.wait().expect("reaped");

        let _ = fs::remove_dir_all(folders.bin.parent().expect("a folder"));
    }

    #[cfg(all(feature = "online", unix))]
    #[test]
    fn the_soloist_is_fetched_from_spotifys_cdn_alone() {
        use std::{cell::RefCell, os::unix::fs::PermissionsExt as _};

        let Some(target) = Target::here() else {
            return;
        };
        let folders = soloist_folders_in("fetched");
        let asked = RefCell::new(Vec::new());

        let fetched = fetching(&Config::default(), &folders, |cdn, from, into| {
            asked
                .borrow_mut()
                .push((cdn.to_owned(), from, into.to_owned()));
            fs::create_dir_all(into).expect("a folder to fetch into");

            let program = into.join(from.program());

            fs::write(
                &program,
                "#!/bin/sh\necho 'soloist 1.3.7.296 build 1786989713 (20260817) (gb24005ef46) (linux/x86_64)'\n",
            )
            .expect("a program");
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755))
                .expect("a program that runs");
            Ok(program)
        });

        assert!(fetched.is_ok(), "{fetched:?}");
        assert_eq!(
            asked.into_inner(),
            [(SOLOIST_CDN.to_owned(), target, folders.bin.clone())]
        );
        assert_eq!(SOLOIST_CDN, "https://soloist-builds.spotifycdn.com/");

        let _ = fs::remove_dir_all(folders.bin.parent().expect("a folder"));
    }

    #[test]
    fn an_account_not_signed_in_is_refused_before_anything_is_asked() {
        let unregistered = Config::default();
        let library = Library::open_in_memory().expect("a catalog");

        assert!(matches!(
            follow(&library, &unregistered, Upkeep::InStep),
            Err(Error::NotSignedInToSpotify)
        ));

        let client_alone = Config {
            spotify_client_id: Some("registered".to_owned()),
            ..Config::default()
        };

        assert!(matches!(
            follow(&library, &client_alone, Upkeep::Once),
            Err(Error::NotSignedInToSpotify)
        ));
    }
}
