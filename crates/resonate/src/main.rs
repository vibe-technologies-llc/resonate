#![deny(clippy::print_stderr, clippy::print_stdout)]
use resonate_core::Switch;

#[macro_use]
mod said;

mod abx;
mod analyse;
mod arguments;
#[cfg(any(windows, target_os = "macos"))]
mod awake;
mod catalog;
mod config;
mod connected;
mod discord;
mod engine_settings;
mod equaliser;
mod error;
mod explain;
mod favourites;
#[cfg(test)]
mod fixtures;
mod followed;
mod gaming;
mod history;
mod info;
mod input;
#[cfg(feature = "online")]
mod jellyfin;
mod kinship;
mod lastfm;
mod lasting;
#[cfg(all(feature = "ui", unix, not(target_os = "macos")))]
mod launcher;
#[cfg(all(feature = "ui", target_os = "macos"))]
#[path = "plain_launcher.rs"]
mod launcher;
#[cfg(all(feature = "ui", windows))]
#[path = "window_launcher.rs"]
mod launcher;
mod listen;
mod lossy;
mod mcp;
mod measuring;
mod metered;
mod missing;
mod mpris;
#[cfg(feature = "online")]
mod musicbrainz;
mod new_releases;
mod offer;
mod offering;
mod online;
mod organising;
#[cfg(feature = "sync")]
mod party;
#[cfg(all(feature = "sync", feature = "ui"))]
mod party_room;
#[cfg(feature = "sync")]
mod party_streamed;
mod passes;
mod playing;
mod playlist;
mod playlists;
mod providers;
mod readout;
mod recompressing;
mod reloading;
mod rendering;
mod resuming;
mod roots;
mod scanning;
mod served;
#[cfg(feature = "ui")]
mod settings;
mod share;
#[cfg(unix)]
mod signals;
#[cfg(windows)]
#[path = "interrupts.rs"]
mod signals;
#[cfg(feature = "online")]
mod signing_in;
mod sinks;
mod sleep;
mod spotify;
#[cfg(feature = "online")]
mod spotify_bearer;
#[cfg(feature = "ui")]
mod starting;
mod stats;
mod studies;
mod submitting;
mod suggest;
mod surveyed;
mod sync;
mod table;
mod tagging;
#[cfg(feature = "sync")]
mod together;
mod trashing;
#[cfg(feature = "online")]
mod updates;
mod vault;
mod versions;
mod vocabulary;
mod wanting;
#[cfg(feature = "ui")]
mod welcoming;
#[cfg(feature = "ui")]
mod window;
mod wrapped;
#[cfg(feature = "online")]
mod ytmusic;
#[cfg(feature = "ui")]
mod zoning;

#[cfg_attr(
    not(all(
        feature = "ui",
        feature = "online",
        feature = "sync",
        feature = "mcp",
        feature = "discord"
    )),
    allow(dead_code)
)]
mod words {
    include!(concat!(env!("OUT_DIR"), "/words.rs"));
}

use std::{
    env,
    io::{self},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};

use resonate_cli as cli;
use resonate_codec::{Hinting, Sources};
use resonate_engine::NodeName;
use resonate_library::{
    Aged, DeliveryFolder, EnrichOptions, HistoryKept, Library, StudyFilter, Upkeep, Vault,
    VaultFiles,
};
use resonate_mpris::Reloadable;
use tracing_subscriber::{
    EnvFilter, filter::ParseError, fmt, layer::SubscriberExt as _, util::SubscriberInitExt as _,
};

#[cfg(not(feature = "ui"))]
use crate::playing::launch;
#[cfg(feature = "ui")]
use crate::window::launch;
use crate::{
    arguments::{cut_of_argument, local_path},
    cli::{Cli, Sub},
    config::Config,
    connected::{party_asked, shared, synced},
    engine_settings::{engine_config, one_way_on_bit_perfect},
    error::{ConfigKey, Error, Result, ValueKind},
    explain::explain,
    missing::{brought_back, held_artist, missing, poll, read_the_rest_of},
    online::Asking,
    organising::{Organising, organise},
    playing::{play, players, queue_onto_a_running_player},
    playlist::{import, list_playlists, playlist},
    recompressing::{Recompressing, recompress, storage},
    roots::{forget, roots},
    scanning::{enrich, scan},
    served::Served,
    sinks::{Learning, learn_what_it_plays, list_sinks},
    tagging::{dedupe, lyrics_beside, lyrics_into_tags, tag, tempo_and_key_into_tags},
    vocabulary::Meaning,
};

const LOG_FILTER: &str = "RESONATE_LOG";

const DEFAULT_LOG: &str = "warn,resonate=info,symphonia=off,ureq=warn,ureq_proto=warn";

const HTTP_CLIENT_AT_WARN: &str = "ureq=warn,ureq_proto=warn";

const HTTP_CLIENT_TARGET: &str = "ureq";

fn main() -> ExitCode {
    gaming::watch();

    let ran = run().and_then(|()| match said::the_write_that_failed() {
        Some(error) => Err(Error::WriteStandardOutput(error)),
        None => Ok(()),
    });

    providers::stop_the_tools();
    match ran {
        Ok(()) => ExitCode::SUCCESS,

        Err(error) => {
            report(&error);
            ExitCode::FAILURE
        }
    }
}

fn report(error: &(dyn std::error::Error + 'static)) {
    told!("resonate: {error}");

    let mut source = error.source();

    while let Some(cause) = source {
        told!("  caused by: {cause}");
        source = cause.source();
    }
}

#[cfg(windows)]
fn name_the_process() {
    if let Err(error) = resonate_win32::name_the_process(resonate_mpris::APP_USER_MODEL_ID) {
        tracing::warn!(%error, "the process could not take the identity its toasts are raised under");
    }
}

#[cfg(all(windows, feature = "ui"))]
fn leave_a_console_of_its_own() {
    if let Err(error) = resonate_win32::leave_a_console_of_its_own() {
        told!("resonate: the console the window was started with stays open: {error}");
    }
}

fn init_logging() -> Result<()> {
    let (filter, refused) = wanted_filter();
    let written = fmt::layer().with_writer(io::stderr);
    #[cfg(windows)]
    let written = written.with_ansi(readout::understands_escapes());

    tracing_subscriber::registry()
        .with(filter)
        .with(written)
        .try_init()
        .map_err(|_| Error::LoggingAlreadyInstalled)?;

    if let Some(refused) = refused {
        tracing::warn!(
            %refused,
            filter = DEFAULT_LOG,
            "RESONATE_LOG is not a filter this reads; the default one is in force"
        );
    }
    Ok(())
}

fn wanted_filter() -> (EnvFilter, Option<ParseError>) {
    filter_of(env::var(LOG_FILTER).ok().as_deref())
}

fn filter_of(wanted: Option<&str>) -> (EnvFilter, Option<ParseError>) {
    let Some(wanted) = wanted else {
        return (EnvFilter::new(DEFAULT_LOG), None);
    };

    let kept_quiet = if wanted.contains(HTTP_CLIENT_TARGET) {
        wanted.to_owned()
    } else {
        format!("{wanted},{HTTP_CLIENT_AT_WARN}")
    };

    match EnvFilter::try_new(kept_quiet) {
        Ok(filter) => (filter, None),
        Err(refused) => (EnvFilter::new(DEFAULT_LOG), Some(refused)),
    }
}

fn run() -> Result<()> {
    let arguments: Vec<_> = env::args_os().collect();

    resonate_words::speak(config::spoken_before_the_grammar(&arguments));

    let cli = cli::parsed_from(arguments);

    one_way_on_bit_perfect(&cli)?;

    #[cfg(all(windows, feature = "ui"))]
    if cli.command.is_none() {
        leave_a_console_of_its_own();
    }

    init_logging()?;

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if let Err(error) = resonate_linux::map_large_blocks_alone() {
        tracing::warn!(%error, "freed pictures and analysis buffers stay in the allocator's arenas");
    }

    #[cfg(windows)]
    name_the_process();

    let config = config::load(cli.config.as_deref())?;

    resonate_words::speak(config.language_spoken());
    resonate_words::settle(&config.region().conventions());

    match &cli.command {
        Some(Sub::Sinks {
            renderers,
            renderers_at,
            cast_at,
            learn: Some(wanted),
        }) => learn_what_it_plays(
            &config,
            &Learning {
                settings: &settings_path(&cli)?,
                wanted: NodeName::new(wanted.trim()),
            },
            *renderers,
            renderers_at,
            cast_at,
        ),
        Some(Sub::Sinks {
            renderers,
            renderers_at,
            cast_at,
            learn: None,
        }) => list_sinks(&cli, &config, *renderers, renderers_at, cast_at),
        Some(Sub::Explain { path }) => explain(&cli, &config, &local_path(path)),
        Some(Sub::Info { path, graph }) => info::print(
            &local_path(path),
            &sources_over(vault_already_kept(&cli, &config).as_ref()),
            &engine_config(&cli, &config),
            *graph,
        ),
        Some(Sub::Listen {
            microphone,
            seconds,
            microphones,
        }) => listen::run(&config, microphone.as_deref(), *seconds, *microphones),

        Some(Sub::Analyse {
            file,
            track,
            recognise,
        }) => {
            let sources = sources_over(vault_already_kept(&cli, &config).as_ref());
            analyse::print(
                &analyse::Analysed::named(file, *track, &sources)?,
                &sources,
                (*recognise).then(|| {
                    online::fingerprinters(
                        &config,
                        sources_over(vault_already_kept(&cli, &config).as_ref()),
                        &online::by_sound(&config),
                        Asking::ForTheListener,
                    )
                }),
            )
        }

        Some(Sub::Studies {
            take: Some(file), ..
        }) => {
            let (location, span) = cut_of_argument(file, &sources_over(None))?;
            studies::take(&open_library(&cli, &config)?, &location, span)
        }

        Some(Sub::Studies {
            fakes,
            suspects,
            misnamed,
            take: None,
        }) => studies::print(
            &open_library(&cli, &config)?,
            StudyFilter {
                fakes: *fakes,
                suspects: *suspects,
                misnamed: *misnamed,
            },
        ),
        Some(Sub::Scan(wanted)) => scan(&open_library(&cli, &config)?, &config, wanted),
        Some(Sub::Roots) => roots(&open_library(&cli, &config)?),
        Some(Sub::Enrich { refresh, albums }) => enrich(
            &open_library(&cli, &config)?,
            &config,
            EnrichOptions {
                refresh: *refresh,
                at_most: *albums,
                studies: config.is_on(Switch::Study),
                lyrics: config.is_on(Switch::FetchLyrics),
                ..EnrichOptions::default()
            },
        ),
        Some(Sub::Wants(args)) => wanting::run(&open_library(&cli, &config)?, args),
        Some(Sub::New(args)) => new_releases::run(&open_library(&cli, &config)?, &config, args),
        Some(Sub::Sync(args)) => synced(&cli, &config, args),
        Some(Sub::Shared(args)) => shared(&cli, &config, args),
        Some(Sub::Party(wanted)) => party_asked(&cli, &config, wanted),

        Some(Sub::Missing {
            artist,
            read_the_rest,
            bring_back,
            dismiss,
            dismiss_release,
            album,
        }) => {
            let library = open_library(&cli, &config)?;

            if let Some(title) = dismiss {
                let narrowing = wanting::Narrowing {
                    artist: artist.as_deref(),
                    album: album.as_deref(),
                };

                return wanting::dismiss(&library, title, narrowing);
            }

            if let Some(title) = dismiss_release {
                return wanting::dismiss_release(&library, title, artist.as_deref());
            }

            if *bring_back {
                said!("{}", brought_back(library.bring_back_dismissed()?));
            }

            let held = match artist.as_deref() {
                Some(named) => Some((named, held_artist(&library, named)?)),
                None => None,
            };

            if *read_the_rest && let Some((named, id)) = held {
                read_the_rest_of(&library, &config, named, id)?;
            }
            missing(&library, artist.as_deref())
        }

        Some(Sub::Poll { again }) => {
            let held = vault_already_kept(&cli, &config);
            let (registered, keeping) =
                providers::registered_keeping(&config, settings_path(&cli).ok());
            poll(
                &open_library_with(&cli, &config, held.as_ref())?,
                registered,
                &keeping,
                *again,
            )
        }

        Some(Sub::Tidal) => {
            let settings = settings_path(&cli)?;
            reloading::delivering(&settings, Some(Reloadable::Tidal), || {
                providers::sign_in_to_tidal(&config, &settings)
            })
        }

        #[cfg(feature = "online")]
        Some(Sub::Jellyfin { forget }) => {
            jellyfin::sign_in(&config, &settings_path(&cli)?, *forget)
        }

        #[cfg(not(feature = "online"))]
        Some(Sub::Jellyfin { .. }) => Err(Error::NoSignIn),

        Some(Sub::Spotify(args)) => {
            let settings = settings_path(&cli)?;
            reloading::delivering(&settings, Some(Reloadable::Spotify), || {
                match (
                    args.follow,
                    args.move_once,
                    args.forget,
                    args.fetch_soloist,
                    args.pair,
                    args.play.as_deref(),
                    args.status,
                ) {
                    (true, ..) => {
                        spotify::follow(&open_library(&cli, &config)?, &config, Upkeep::InStep)
                    }

                    (_, true, ..) => {
                        spotify::follow(&open_library(&cli, &config)?, &config, Upkeep::Once)
                    }

                    (_, _, true, ..) => spotify::sign_out(&open_library(&cli, &config)?, &settings),
                    (.., true, _, None, false) => spotify::fetch_soloist(&config),
                    (.., true, None, false) => spotify::pair(&config),
                    (.., Some(uri), false) => spotify::play(&config, uri),
                    (.., true) => spotify::status(&config),
                    _ => spotify::sign_in(&config, &settings),
                }
            })
        }

        #[cfg(feature = "online")]
        Some(Sub::Ytmusic(wanted)) => {
            ytmusic::run(&config, settings_path(&cli).ok(), wanted, || {
                open_library(&cli, &config)
            })
        }

        #[cfg(not(feature = "online"))]
        Some(Sub::Ytmusic(_)) => Err(Error::NoServed),
        #[cfg(feature = "online")]
        Some(Sub::Musicbrainz {
            build,
            replicate,
            from,
            remove,
            search,
        }) => musicbrainz::run(
            &config,
            musicbrainz::Asked {
                build: *build,
                replicate: *replicate,
                from: from.as_deref(),
                remove: *remove,
                search: search.as_deref(),
            },
        ),
        #[cfg(not(feature = "online"))]
        Some(Sub::Musicbrainz { .. }) => Err(Error::NoMirror),

        Some(Sub::Lastfm { forget }) => {
            let settings = settings_path(&cli)?;
            reloading::delivering(&settings, Some(Reloadable::Submission), || {
                if *forget {
                    lastfm::sign_out(&open_library(&cli, &config)?, &settings)
                } else {
                    lastfm::sign_in(&config, &settings)
                }
            })
        }

        Some(Sub::Forget { roots }) => forget(&open_library(&cli, &config)?, roots),

        Some(Sub::Tag {
            tempo_and_key,
            apply,
            ..
        }) if !tempo_and_key.is_empty() => {
            tempo_and_key_into_tags(&open_library(&cli, &config)?, tempo_and_key, *apply)
        }

        Some(Sub::Tag {
            lyrics,
            apply,
            into_tags: true,
            ..
        }) if !lyrics.is_empty() => lyrics_into_tags(&open_library(&cli, &config)?, lyrics, *apply),

        Some(Sub::Tag {
            lyrics,
            apply,
            replace,
            ..
        }) if !lyrics.is_empty() => {
            lyrics_beside(&open_library(&cli, &config)?, lyrics, *apply, *replace)
        }

        Some(Sub::Tag {
            root, apply, undo, ..
        }) => tag(&open_library(&cli, &config)?, root, *apply, *undo),
        Some(Sub::Dedupe { apply }) => dedupe(&open_library(&cli, &config)?, *apply),
        Some(Sub::Recompress {
            files,
            all,
            to,
            apply,
        }) => recompress(
            &open_library(&cli, &config)?,
            Recompressing {
                files,
                all: *all,
                to: *to,
                apply: *apply,
            },
        ),
        Some(Sub::Storage { limit }) => storage(&open_library(&cli, &config)?, limit.get()),

        Some(Sub::Vault(args)) => {
            let held = vault_asked_for(&cli, &config)?;
            vault::run(&open_library_with(&cli, &config, Some(&held))?, &held, args)
        }

        Some(Sub::Organise {
            layout,
            root,
            apply,
            undo,
        }) => organise(
            &open_library(&cli, &config)?,
            &config,
            layout.as_deref(),
            root,
            Organising {
                apply: *apply,
                walk_back: *undo,
            },
        ),
        Some(Sub::Play {
            files,
            sleep,
            transport,
        }) => play(&cli, &config, files, sleep.as_deref(), transport),
        Some(Sub::Queue(wanted)) => queue_onto_a_running_player(&cli, &config, wanted),
        Some(Sub::Players) => players(),
        Some(Sub::Served(wanted)) => served::browse(
            &config,
            settings_path(&cli).ok(),
            wanted.service.as_deref(),
            &wanted.browsing,
        ),

        Some(Sub::Subsonic(wanted)) => {
            served::browse_subsonic(&config, settings_path(&cli).ok(), wanted)
        }

        Some(Sub::Playlists { refresh: true, .. }) => {
            followed::refresh_every_kept(&open_library(&cli, &config)?, &config)
        }

        Some(Sub::Playlists {
            order,
            reverse,
            named,
            refresh: false,
        }) => list_playlists(
            &open_library(&cli, &config)?,
            *order,
            *reverse,
            named.as_deref(),
        ),
        Some(Sub::Playlist(wanted)) => playlist(&cli, &config, wanted),
        Some(Sub::Eq(wanted)) => equaliser::run(&cli, &config, wanted),
        Some(Sub::Abx {
            file,
            trials,
            against,
        }) => abx::run(&cli, &config, file, *trials, *against),
        Some(Sub::Import {
            files,
            upkeep,
            name,
        }) => import(
            &open_library(&cli, &config)?,
            &config,
            files,
            name.as_deref(),
            upkeep.meaning(),
        ),

        Some(Sub::Sleep { spec, player, zone }) => {
            sleep::set(spec, player.as_deref(), zone.as_deref())
        }

        Some(Sub::Stats { window, top }) => {
            stats::print(&open_library(&cli, &config)?, *window, top.get())
        }

        #[cfg(feature = "online")]
        Some(Sub::Update) => updates::run(&config),
        #[cfg(not(feature = "online"))]
        Some(Sub::Update) => Err(Error::NoUpdates),

        Some(Sub::History(asked)) => {
            history::history(&open_library(&cli, &config)?, &config, asked)
        }

        Some(Sub::Wrapped { year, summary }) => wrapped::print(
            &open_library(&cli, &config)?,
            *year,
            *summary,
            config.history_kept(),
        ),
        Some(Sub::Favourites(wanted)) => favourites::run(&open_library(&cli, &config)?, wanted),

        Some(Sub::Suggest { save }) => {
            suggest::print(&open_library(&cli, &config)?, save.as_deref())
        }

        Some(Sub::Share { file }) => share::print(
            &open_library(&cli, &config)?,
            online::reference(&config, Asking::ForTheListener).as_deref(),
            file.as_deref().map(local_path).as_deref(),
        ),
        Some(Sub::Mcp { player }) => mcp::serve(&cli, &config, player.as_deref()),
        Some(Sub::Offer { name }) => offer::serve(&cli, &config, name.as_deref()),

        None => {
            let library = Arc::new(open_library(&cli, &config)?);
            launch(cli, config, library)
        }
    }
}

fn library_path(cli: &Cli, config: &Config) -> Result<PathBuf> {
    match cli.library.clone().or_else(|| config.library.clone()) {
        Some(path) => Ok(path),
        None => config::library_path(),
    }
}

fn settings_path(cli: &Cli) -> Result<PathBuf> {
    cli.config.clone().map_or_else(config::config_path, Ok)
}

fn vault_path(cli: &Cli, config: &Config) -> Result<PathBuf> {
    match cli.vault.clone().or_else(|| config.vault.clone()) {
        Some(path) => Ok(path),
        None => config::vault_dir(),
    }
}

fn vault_asked_for(cli: &Cli, config: &Config) -> Result<Arc<Vault>> {
    let path = vault_path(cli, config)?;
    Ok(Arc::new(if made_where_asked(cli, config) {
        Vault::make(path)?
    } else {
        Vault::open(path)?
    }))
}

const fn made_where_asked(cli: &Cli, config: &Config) -> bool {
    cli.vault.is_some() || config.vault.is_none()
}

fn vault_already_kept(cli: &Cli, config: &Config) -> Option<Arc<Vault>> {
    let path = vault_path(cli, config).ok()?;

    if !path.is_dir() && cli.vault.is_none() {
        if config.vault.is_some() {
            tracing::warn!(
                path = %path.display(),
                "the vault the settings name is not there, an unmounted drive perhaps; \
                 what it holds will not play until it is"
            );
        }

        return None;
    }

    let opened = if cli.vault.is_some() {
        Vault::make(path)
    } else {
        Vault::open(path)
    };
    match opened {
        Ok(vault) => Some(Arc::new(vault)),

        Err(error) => {
            tracing::warn!(%error, "the vault could not be opened; nothing will be kept in one");
            None
        }
    }
}

fn sources_over(vault: Option<&Arc<Vault>>) -> Arc<Sources> {
    Arc::new(held_over(vault))
}

fn held_over(vault: Option<&Arc<Vault>>) -> Sources {
    let mut sources = Sources::local();

    if let Some(vault) = vault {
        sources = sources.and(Arc::new(VaultFiles::over(vault)));
    }
    sources
}

fn playing_from(library: Option<&Library>, served: &Served) -> Arc<Sources> {
    let sources = served.sources(library.map_or_else(Sources::local, Library::sources));

    Arc::new(streamed_at_a_party(sources, library.map(Library::hinting)))
}

#[cfg(feature = "sync")]
fn streamed_at_a_party(sources: Sources, hinting: Option<Arc<dyn Hinting>>) -> Sources {
    sources
        .and(Arc::new(party_streamed::PartyStreamedFiles::new()))
        .hinted_by(Arc::new(party_streamed::PartyHinted::over(hinting)))
}

#[cfg(not(feature = "sync"))]
fn streamed_at_a_party(sources: Sources, hinting: Option<Arc<dyn Hinting>>) -> Sources {
    match hinting {
        Some(hinting) => sources.hinted_by(hinting),
        None => sources,
    }
}

fn open_library(cli: &Cli, config: &Config) -> Result<Library> {
    open_library_with(cli, config, vault_already_kept(cli, config).as_ref())
}

fn open_library_with(cli: &Cli, config: &Config, vault: Option<&Arc<Vault>>) -> Result<Library> {
    let path = library_path(cli, config)?;
    let library = match vault {
        Some(vault) => Library::open_with_vault(&path, Arc::clone(vault))?,
        None => Library::open(&path)?,
    };

    library.filter_music(config.music_filters());
    age_the_history(&library, config.history_kept());
    library.deliver_into(delivery_folder(config));
    library.stall_downloads_by(metered::for_downloads(config));
    library.trash_through(trashing::the_desktops());
    Ok(library)
}

fn delivery_folder(config: &Config) -> Option<DeliveryFolder> {
    Some(DeliveryFolder {
        path: config.music_folder.clone()?,
        layout: config.organise_as(),
    })
}

fn age_the_history(library: &Library, kept: HistoryKept) {
    match library.age_the_history(kept) {
        Ok(aged) if aged != Aged::default() => tracing::info!(
            listens = aged.listens,
            passes = aged.passes,
            "the history older than it is kept for was forgotten"
        ),
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "the history could not be aged"),
    }
}

fn catalog(cli: &Cli, config: &Config) -> Option<Arc<Library>> {
    match open_library(cli, config) {
        Ok(library) => Some(Arc::new(library)),

        Err(error) => {
            tracing::warn!(%error, "playlists are unavailable without a library");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use clap::Parser as _;
    use resonate_library::ListeningService;

    use super::*;
    use crate::fixtures::{parsed, scratch};

    #[test]
    fn a_run_whose_settings_hold_no_account_leaves_the_marks_another_run_submits_by() {
        let folder = scratch("marks-kept");
        let catalog = folder.join("library.db");
        let services = [ListeningService::ListenBrainz, ListeningService::LastFm];

        let window = Library::open(&catalog).expect("a catalog");

        for service in services {
            window.tell_earlier_listens(service).expect("a mark");
        }

        let cli = parsed(&["resonate", "--library", catalog.to_str().expect("a path")]);

        let unsigned = open_library_with(&cli, &Config::default(), None).expect("opened");

        for service in services {
            assert!(
                unsigned.earlier_listens_owed(service).expect("read"),
                "{service:?}'s mark was let go of by a run that never signed out"
            );
        }

        drop((window, unsigned));
        fs::remove_dir_all(folder).expect("cleaned");
    }

    #[test]
    fn the_http_client_stays_at_warn_unless_the_listener_names_it() {
        let spelt = |wanted| filter_of(wanted).0.to_string();

        assert!(spelt(None).contains("ureq=warn"));
        assert!(spelt(Some("trace")).contains("ureq=warn"));
        assert!(spelt(Some("trace")).contains("ureq_proto=warn"));
        assert!(spelt(Some("resonate=debug")).contains("ureq=warn"));
        assert!(!spelt(Some("ureq=trace")).contains("ureq=warn"));
        assert!(filter_of(Some("trace")).1.is_none());
        assert!(filter_of(Some("=[")).1.is_some());
    }

    #[test]
    fn a_length_to_listen_for_is_held_to_what_the_setting_takes() {
        let listened = |seconds: &str| {
            Cli::try_parse_from(["resonate", "listen", "--seconds", seconds]).map(|cli| {
                match cli.command {
                    Some(Sub::Listen { seconds, .. }) => seconds,
                    _ => None,
                }
            })
        };

        assert_eq!(listened("12").ok().flatten(), Some(12));
        assert_eq!(listened("4").ok().flatten(), Some(4));
        assert_eq!(listened("60").ok().flatten(), Some(60));
        assert!(listened("3").is_err());
        assert!(listened("61").is_err());
        assert!(listened("18446744073709551615").is_err());
    }
}
