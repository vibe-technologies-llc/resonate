#[cfg(target_os = "macos")]
use std::time::Duration;
use std::{
    ffi::OsString,
    sync::{Arc, atomic::AtomicBool},
    thread,
};

use crossbeam_channel::bounded;
use resonate_core::{FrameSpan, MediaLocation, Resumption, Switch};
use resonate_engine::{Command, Opens, Placement, Player, QueueItem, Zones};
use resonate_library::Library;
use resonate_mpris::{Queueing, Running};

use crate::{
    arguments::queue_items_served,
    cli::Cli,
    config,
    config::Config,
    discord,
    engine_settings::engine_config,
    equaliser,
    error::Result,
    kinship, library_path, listen, measuring, metered, mpris, online,
    online::Asking,
    playing_from, providers,
    rendering::Rendering,
    resuming::resuming,
    served::Served,
    settings_path,
    sinks::{confirm_sink_once_the_window_is_open, wanted_sink},
    submitting, sync, versions, words,
};

#[cfg(feature = "online")]
fn connecting_for_the_window(
    settings: Option<std::path::PathBuf>,
    zones: &Arc<Zones>,
) -> Option<Arc<dyn resonate_ui::Connecting>> {
    Some(crate::spotify::connecting(settings, zones))
}

#[cfg(not(feature = "online"))]
fn connecting_for_the_window(
    _settings: Option<std::path::PathBuf>,
    _zones: &Arc<Zones>,
) -> Option<Arc<dyn resonate_ui::Connecting>> {
    None
}

#[cfg(feature = "online")]
fn mirroring(config: &Config) -> Option<Arc<dyn resonate_ui::Mirroring>> {
    Some(crate::musicbrainz::Mirroring::of(config))
}

#[cfg(feature = "online")]
fn updates_checked(config: &Config) -> Option<Arc<dyn resonate_ui::Updates>> {
    crate::updates::checking(config)
}

#[cfg(not(feature = "online"))]
const fn updates_checked(_config: &Config) -> Option<Arc<dyn resonate_ui::Updates>> {
    None
}

#[cfg(not(feature = "online"))]
const fn mirroring(_config: &Config) -> Option<Arc<dyn resonate_ui::Mirroring>> {
    None
}

pub(crate) fn launch(cli: Cli, config: Config, library: Arc<Library>) -> Result<()> {
    let starting = crate::starting::one_window_at_a_time();

    if settings_of_its_own(&cli).is_empty()
        && let Some(window) = Running::a_window().ok().flatten()
    {
        return handed_to(
            &window,
            &cli.files,
            &mpris::tuning_of(&cli),
            &library,
            &Served::of(&config, settings_path(&cli).ok()),
        );
    }

    let places = resonate_ui::Places {
        config: settings_path(&cli)?,
        library: library_path(&cli, &config)?,
        equaliser: config::equaliser_dir()?,
    };
    let welcome = crate::welcoming::at_launch(&config, &places.config, &library);
    let settings =
        crate::settings::File::at(places.config.clone(), config.clone()).signing_out_in(&library);
    let served = Served::for_the_window(&config, settings_path(&cli).ok());
    let sources = playing_from(Some(&library), &served);
    let rendering = Rendering::for_the_window(&config, wanted_sink(&cli, &config).as_ref());
    let renderers = rendering.switch();
    let offered = crate::offering::Offered::for_the_window(&config, &library);

    let engine = kinship::kin_from(engine_config(&cli, &config), Some(&library));
    let setups = crate::engine_settings::setups_held(&cli, &config);

    let player = rendering.player(engine.clone(), Arc::clone(&sources))?;
    let player = Arc::new(match config::analyses_dir() {
        Some(dir) => player.keeping_analyses(resonate_engine::KeptAnalyses::at(dir)),
        None => player,
    });

    confirm_sink_once_the_window_is_open(&player, wanted_sink(&cli, &config));

    let keeps = resuming(&config, Some(&library));
    #[cfg(feature = "sync")]
    let (files, arrivals) = crate::together::invitations_among(&cli.files);
    #[cfg(not(feature = "sync"))]
    let files = cli.files.clone();

    queue(&player, &files, &library, keeps, &served)?;

    let (asked_to_quit, quitting) = bounded(1);
    let (attending, attention) = crossbeam_channel::unbounded();
    let (asked_to_raise, raising) = bounded(1);
    let (follow, followed) = crossbeam_channel::unbounded();
    let notify = Arc::new(AtomicBool::new(config.is_on(Switch::Notify)));
    let by_sound = online::by_sound(&config);
    let lyrics_by_the_locale = online::lyrics_by_the_locale(&config);

    let opener = crate::zoning::Opener::new(
        engine,
        &sources,
        rendering,
        mpris::Serving::new(
            &sources,
            Some(&library),
            Some(places.config.clone()),
            Some(asked_to_quit.clone()),
            Some(mpris::Window {
                attention,
                raise: asked_to_raise,
                followed: follow.clone(),
            }),
            &notify,
        ),
    );
    let kept_zones = crate::zoning::kept_zones(&library, keeps);

    let zones = Zones::start(
        Arc::clone(&player),
        crate::zoning::first_named(&kept_zones),
        Arc::clone(&opener) as Arc<dyn Opens>,
    );
    let silenced = Arc::downgrade(&zones);

    crate::signals::quit_when_told(
        asked_to_quit,
        crate::signals::silencing(move || {
            silenced.upgrade().map_or_else(Vec::new, |zones| {
                zones.listed().into_iter().map(|zone| zone.player).collect()
            })
        }),
    );
    drop(starting);
    crate::zoning::restore(&zones, &library, &kept_zones);

    let listens = listen::in_the_window(&config, opener.teller());
    let desktop = the_desktop_asks(&config);
    let (hears, heard) = crossbeam_channel::unbounded();

    watch_the_desktop(hears);

    let presenter = Arc::new(discord::start(&player, Some(&library), &config));
    #[cfg(any(windows, target_os = "macos"))]
    let _awake = {
        let zones = Arc::downgrade(&zones);
        crate::awake::start(move || {
            zones.upgrade().map_or_else(Vec::new, |zones| {
                zones.listed().into_iter().map(|zone| zone.player).collect()
            })
        })
    };
    let submitting = submitting::start(&config, &library, &player);

    #[cfg(feature = "online")]
    crate::musicbrainz::keep_fresh(&config);

    #[cfg(feature = "sync")]
    let together = crate::together::started_in_the_window(&config, &library, arrivals);

    #[cfg(feature = "sync")]
    crate::party_room::in_the_window(crate::party_room::Seats {
        zones: Arc::clone(&zones),
        library: Arc::clone(&library),
        served: served.clone(),
        sources: Arc::clone(&sources),
        server: sync::server_of(&config),
        trusted: config.sync_server_certificate.clone(),
        name: config.shared_name.clone().unwrap_or_default(),
        time_server: config.party_time_server(),
        stun: config.sync_stun.clone(),
        told: follow,
    });

    let syncing = sync::start(&config, Some(&places.config), &library);

    #[cfg(feature = "sync")]
    syncing.drive(resonate_driven::Driven::zones(
        &zones,
        resonate_driven::ByTheirTags,
    ));

    let syncing_for_the_window = syncing.for_the_window();
    #[cfg(feature = "sync")]
    let together_for_the_window = together
        .as_ref()
        .map(|_| crate::together::for_the_window(&library));
    #[cfg(not(feature = "sync"))]
    let together_for_the_window = None;
    let (opening, opened) = crossbeam_channel::unbounded();

    #[cfg(target_os = "macos")]
    queue_what_the_system_opens(opened, Arc::clone(&library), served.clone());
    #[cfg(not(target_os = "macos"))]
    drop(opened);

    let present = Arc::clone(&presenter) as Arc<dyn resonate_ui::Present>;
    let leaving: resonate_ui::Leaving = {
        let zones = Arc::clone(&zones);
        let offered = Arc::clone(&offered);
        Box::new(move || {
            offered.leave();
            providers::stop_the_tools();
            drop(presenter);
            syncing.leave();
            #[cfg(feature = "sync")]
            crate::party_room::out_of_the_window();
            #[cfg(feature = "sync")]
            drop(together);
            submitting.leave();
            zones.leave();

            for zone in zones.listed() {
                zone.player.stop_engine();
            }
        })
    };

    let outcome = resonate_ui::run(
        Arc::clone(&zones),
        Arc::clone(&library),
        resonate_ui::Lookups {
            lyricists: Arc::new(online::lyricists(
                &config,
                Some(Arc::clone(&library)),
                &lyrics_by_the_locale,
            )),
            fingerprinters: Arc::new(online::fingerprinters(
                &config,
                Arc::new(library.sources()),
                &by_sound,
                Asking::ForTheListener,
            )),
            reference: online::reference(&config, Asking::ForTheListener),
            for_the_pass: resonate_ui::Consulted {
                reference: online::reference(&config, Asking::InTheBackground),
                fingerprinters: Arc::new(online::fingerprinters(
                    &config,
                    Arc::new(library.sources()),
                    &by_sound,
                    Asking::InTheBackground,
                )),
                lookups: metered::for_lookups(&config),
                musicbrainz_itself: online::musicbrainz_itself(&config, Asking::InTheBackground),
                tell_of_new: crate::new_releases::told_in_the_window(opener.teller()),
            },
            scrobblers: online::scrobblers(&config),
            signs_in: providers::signs_in(),
            spotify: online::signs_in_to_spotify(&config),
            checks_youtube_music: providers::checks_youtube_music(settings_path(&cli).ok()),
            reaches_services: providers::reaches_services(),
            signs_in_to_youtube_music: providers::signs_in_to_youtube_music(),
            signs_in_to_jellyfin: providers::signs_in_to_jellyfin(),
            corrections: Arc::new(online::corrections(&config, Some(Arc::clone(&library)))),
            bindings: setups.bindings_in_force(),
            measurers: equaliser::measured_by(&config),
            measures: Some(Arc::new(measuring::Sweeping)),
            online: resonate_ui::Online {
                enabled: config.is_on(Switch::Online),
                explore_disabled: !config.is_on(Switch::Explore),
                suggestion_algorithm: config.suggestion_algorithm(),
                after_scan: config.is_on(Switch::EnrichAfterScan),
                enrich_on_metered: config.is_on(Switch::EnrichOnMetered),
                musicbrainz_mirror: config.is_on(Switch::MusicbrainzMirror),
                musicbrainz_replication_token: config
                    .musicbrainz_replication_token
                    .clone()
                    .unwrap_or_default(),
                offer_musicbrainz_copy: config.is_on(Switch::OfferMusicbrainzCopy),
                download_on_metered: config.is_on(Switch::DownloadOnMetered),
                studies: config.is_on(Switch::Study),
                lyrics: config.is_on(Switch::FetchLyrics),
                new_releases: config.is_on(Switch::NewReleases),
                new_releases_favourites_only: config.is_on(Switch::NewReleasesFavouritesOnly),
                acoustid_key: config.acoustid_key.clone().unwrap_or_default(),
                audd_token: config.audd_token.clone().unwrap_or_default(),
                listenbrainz_token: config.listenbrainz_token.clone().unwrap_or_default(),
                lastfm_key: config.lastfm_key.clone().unwrap_or_default(),
                lastfm_secret: config.lastfm_secret.clone().unwrap_or_default(),
                lastfm_session: config.lastfm_session.clone().unwrap_or_default(),
                subsonic: config.subsonic.clone().unwrap_or_default(),
                subsonic_user: config.subsonic_user.clone().unwrap_or_default(),
                subsonic_password: config.subsonic_password.clone().unwrap_or_default(),
                jellyfin: config.jellyfin.clone().unwrap_or_default(),
                jellyfin_user: config.jellyfin_user.clone().unwrap_or_default(),
                jellyfin_password: config.jellyfin_password.clone().unwrap_or_default(),
                jellyfin_token: config.jellyfin_token.clone().unwrap_or_default(),
                jellyfin_user_id: config.jellyfin_user_id.clone().unwrap_or_default(),
                jellyfin_device: config.jellyfin_device.clone().unwrap_or_default(),
                tidal_client_id: config.tidal_client_id.clone().unwrap_or_default(),
                tidal_client_secret: config.tidal_client_secret.clone().unwrap_or_default(),
                tidal_refresh_token: config.tidal_refresh_token.clone().unwrap_or_default(),
                spotify_client_id: config.spotify_client_id.clone().unwrap_or_default(),
                spotify_refresh_token: config.spotify_refresh_token.clone().unwrap_or_default(),
                spotify_soloist: config.is_on(Switch::SpotifySoloist),
                spotify_soloist_key: config.spotify_soloist_key.clone().unwrap_or_default(),
                spotify_soloist_path: config.spotify_soloist_path.clone().unwrap_or_default(),
                spotify_quality: config.spotify_quality.unwrap_or_default(),
                spotify_normalise: config.is_on(Switch::SpotifyNormalise),
                spotify_device: config.spotify_device.clone().unwrap_or_default(),
                hifi_api: config.hifi_api.clone().unwrap_or_default(),
                hifi_secret: config.hifi_secret.clone().unwrap_or_default(),
                torbox_key: config.torbox_key.clone().unwrap_or_default(),
                monochrome: config.monochrome.clone().unwrap_or_default(),
                hosted_services: config.is_on(Switch::HostedServices),
                youtube_music: config.is_on(Switch::YoutubeMusic),
                youtube_music_cookies: config.youtube_music_cookies.clone().unwrap_or_default(),
                yt_dlp: config.yt_dlp.clone().unwrap_or_default(),
                youtube_music_keep_order: config.is_on(Switch::YoutubeMusicKeepOrder),
                backends: config.backends.clone(),
            },
            serving: served.serving(),
            sourcing: {
                let (register, unkept) = providers::sourced(settings_path(&cli).ok());
                resonate_ui::Sourcing {
                    inbox: config.inbox.clone(),
                    register,
                    unkept,
                }
            },
            listens,
            mirroring: mirroring(&config),
        },
        resonate_ui::Stored {
            settings: Arc::new(settings),
            caret: caret_as_the_desktop_blinks(),
            places,
            resume: keeps,
            history_kept: config.history_kept(),
            organise_as: config.organise_as().to_string(),
            recompress_to: config.recompress_to(),
            notify,
            by_sound,
            lyrics_by_the_locale,
            flac_above_96k_for: config.flac_above_96k_for.clone(),
            formats_learnt_for: config.formats_learnt_for().clone(),
            convolution: config.convolution.clone(),
            setups,
            speaker_angle: config.speaker_angle(),
            speaker_elevation: config.speaker_elevation(),
            head_yaw: config.head_yaw(),
            music_folder: config.music_folder.clone(),
            file_dropped: config.is_on(Switch::FileDropped),
            organise_new_songs: config.is_on(Switch::OrganiseNewSongs),
            window_buttons: config.window_buttons(),
            scroll_volume: config.is_on(Switch::ScrollVolume),
            mouse_navigation: config.is_on(Switch::MouseNavigation),
            reduced_motion: config.reduces_motion_where_the_desktop_asks(desktop.reduces_motion),
            scrollbars: config.scrollbars(),
            language: config.language(),
            region: config.region(),
            spectral: config.spectral(),
            tabs: config.tabs(),
            remember_tab: config.is_on(Switch::RememberTab),
            last_tab: config.remembered_tab(),
            artists_drawn: config.artists_drawn(),
            other_devices_folded: config.other_devices_folded(),
            sidebar: config.sidebar(),
            remember_window_size: config.is_on(Switch::RememberWindowSize),
            window_size: config.window_size(),
            remember_settings_category: config.is_on(Switch::RememberSettingsCategory),
            last_settings_category: config.remembered_settings_category(),
            presence: config.presence(),
            present,
            renderers,
            catalog_shared: Some(offered as Arc<dyn resonate_ui::CatalogShared>),
            synchronised: resonate_ui::Synchronised {
                enabled: config.is_on(Switch::Sync),
                nearby_only: config.is_on(Switch::SyncNearbyOnly),
                server: config.sync_server.clone().unwrap_or_default(),
                device: config.sync_device.clone().unwrap_or_default(),
                shared_name: config.shared_name.clone().unwrap_or_default(),
                songs: config.sync_songs.unwrap_or_default(),
                control: config.sync_control.unwrap_or_default(),
                takes_deletions: config.is_on(Switch::SyncDeletionsFromOthers),
            },
            syncing: syncing_for_the_window,
            connecting: connecting_for_the_window(settings_path(&cli).ok(), &zones),
            together: together_for_the_window,
            reads_as_a_code: sync::code_reader(),
            launcher: Arc::new(crate::launcher::Icons::start()),
            updates: updates_checked(&config),
            check_for_updates: config.is_on(Switch::CheckForUpdates),
            update_dismissed: config.update_dismissed.clone(),
            wrapped_reminded: config.wrapped_reminded,
            welcome,
            keys: config.keys.clone(),
        },
        config.appearance_where_the_desktop_asks(desktop.more_contrast),
        resonate_ui::Bus {
            look: desktop.look,
            desktop: heard,
            quit: quitting,
            raise: raising,
            attention: attending,
            followed,
            opened: opening,
        },
        leaving,
    );

    outcome?;
    Ok(())
}

#[cfg(target_os = "macos")]
const WHAT_IS_OPENED_WAITS_FOR_THE_WINDOW: Duration = Duration::from_secs(15);

#[cfg(target_os = "macos")]
const THE_WINDOW_IS_LOOKED_FOR_EVERY: Duration = Duration::from_millis(100);

#[cfg(target_os = "macos")]
fn queue_what_the_system_opens(
    opened: crossbeam_channel::Receiver<Vec<String>>,
    library: Arc<Library>,
    served: Served,
) {
    let spawned = thread::Builder::new()
        .name("resonate-opened".to_owned())
        .spawn(move || {
            for links in opened {
                let arguments: Vec<OsString> = links.into_iter().map(OsString::from).collect();
                let Some(window) = the_window_once_it_answers() else {
                    tracing::warn!("no window answered for what the system opened");
                    continue;
                };

                if let Err(error) = queued_in(&window, &arguments, &library, &served) {
                    tracing::warn!(%error, "what the system opened was not queued");
                }
            }
        });

    if let Err(error) = spawned {
        tracing::warn!(%error, "nothing listens for what the system opens");
    }
}

#[cfg(target_os = "macos")]
fn the_window_once_it_answers() -> Option<Running> {
    let deadline = std::time::Instant::now() + WHAT_IS_OPENED_WAITS_FOR_THE_WINDOW;
    loop {
        if let Some(window) = Running::a_window().ok().flatten() {
            return Some(window);
        }

        if std::time::Instant::now() >= deadline {
            return None;
        }

        thread::sleep(THE_WINDOW_IS_LOOKED_FOR_EVERY);
    }
}

#[derive(Clone, Copy, Default)]
struct DesktopAsks {
    more_contrast: bool,
    reduces_motion: bool,
    look: resonate_core::DesktopLook,
}

fn the_desktop_asks(config: &Config) -> DesktopAsks {
    let follows = config.appearance_where_the_desktop_asks(false).follows;

    if config.theme.is_some() && config.reduced_motion.is_some() && !follows.scheme && !follows.text
    {
        return DesktopAsks::default();
    }

    let preferences = resonate_mpris::desktop_preferences();

    DesktopAsks {
        more_contrast: preferences.contrast == resonate_mpris::Contrast::More,
        reduces_motion: preferences.motion == resonate_mpris::Motion::Reduced,
        look: look_of(preferences),
    }
}

fn look_of(preferences: resonate_mpris::Preferences) -> resonate_core::DesktopLook {
    resonate_core::DesktopLook {
        ground: match preferences.scheme {
            resonate_mpris::Scheme::Dark => Some(resonate_core::Ground::Dark),
            resonate_mpris::Scheme::Light => Some(resonate_core::Ground::Light),
            resonate_mpris::Scheme::Unsaid => None,
        },
        text_scale: preferences.text_scale,
    }
}

fn watch_the_desktop(told: crossbeam_channel::Sender<resonate_core::DesktopLook>) {
    let watching = resonate_mpris::watch_the_desktop(move |preferences| {
        let _ = told.send(look_of(preferences));
    });

    if let Err(error) = watching {
        tracing::debug!(%error, "the desktop's colour scheme and text scale are read once, at start");
    }
}

fn caret_as_the_desktop_blinks() -> resonate_ui::CaretBlink {
    let caret = resonate_ui::CaretBlink::as_built();
    let told = caret.clone();
    let asked = thread::Builder::new()
        .name("resonate-caret".to_owned())
        .spawn(move || match resonate_mpris::caret_blinking() {
            resonate_mpris::Blinking::Steady => told.steady(),
            resonate_mpris::Blinking::Every(half) => told.every(half),
            resonate_mpris::Blinking::Unsaid => {}
        });

    if let Err(error) = asked {
        tracing::debug!(%error, "the desktop was not asked how its caret blinks");
    }
    caret
}

fn settings_of_its_own(cli: &Cli) -> Vec<&'static str> {
    [
        ("--config", cli.config.is_some()),
        ("--library", cli.library.is_some()),
        ("--vault", cli.vault.is_some()),
    ]
    .into_iter()
    .filter_map(|(flag, given)| given.then_some(flag))
    .collect()
}

fn handed_to(
    window: &Running,
    arguments: &[OsString],
    tuning: &[(resonate_mpris::Tunable, String)],
    library: &Library,
    served: &Served,
) -> Result<()> {
    if let Err(error) = window.tune(tuning) {
        tracing::warn!(%error, "the window already open did not take the settings given");
        told!("{}", words::main::untuned());
    }

    queued_in(window, arguments, library, served)?;
    said!("{}", words::main::handed(window.name().to_string()));
    Ok(())
}

fn queued_in(
    window: &Running,
    arguments: &[OsString],
    library: &Library,
    served: &Served,
) -> Result<()> {
    let (invitations, arguments) = invitations_among(arguments);

    window.invite(&invitations)?;

    let rows = handed_rows(&arguments, library, served);

    if !rows.is_empty() {
        window.queue(
            &rows,
            Queueing {
                at: Placement::Next,
                play: true,
            },
        )?;
    }

    window.raise()?;
    Ok(())
}

fn invitations_among(arguments: &[OsString]) -> (Vec<String>, Vec<OsString>) {
    let (invitations, files): (Vec<&OsString>, Vec<&OsString>) = arguments
        .iter()
        .partition(|argument| names_an_invitation(argument));

    (
        invitations
            .into_iter()
            .map(|invitation| invitation.to_string_lossy().into_owned())
            .collect(),
        files.into_iter().cloned().collect(),
    )
}

#[cfg(feature = "sync")]
fn names_an_invitation(argument: &OsString) -> bool {
    resonate_sync::shared::invitation_in(&argument.to_string_lossy()).is_some()
}

#[cfg(not(feature = "sync"))]
fn names_an_invitation(_argument: &OsString) -> bool {
    false
}

fn handed_rows(
    arguments: &[OsString],
    library: &Library,
    served: &Served,
) -> Vec<(MediaLocation, Option<FrameSpan>)> {
    opened_as_chosen(arguments, library, served)
        .into_iter()
        .map(|item| (item.location, item.span))
        .collect()
}

fn opened_as_chosen(arguments: &[OsString], library: &Library, served: &Served) -> Vec<QueueItem> {
    versions::played_as_chosen(
        Some(library),
        mpris::claimed_by(Some(library), queue_items_served(arguments, served)),
    )
}

fn queue(
    player: &Player,
    arguments: &[OsString],
    library: &Library,
    resumes: bool,
    served: &Served,
) -> Result<()> {
    if let Some(opening) = opening(arguments, library, resumes, served) {
        player.send(opening)?;
    }
    Ok(())
}

fn opening(
    arguments: &[OsString],
    library: &Library,
    resumes: bool,
    served: &Served,
) -> Option<Command> {
    if !arguments.is_empty() {
        return Some(Command::Load {
            items: opened_as_chosen(arguments, library, served),
            start_at: 0,
            autoplay: true,
        });
    }

    resumes
        .then(|| resumed(library))
        .flatten()
        .map(Command::Resume)
}

fn resumed(library: &Library) -> Option<Resumption> {
    match library.resumption() {
        Ok(resumption) => resumption,

        Err(error) => {
            tracing::warn!(%error, "the queue kept from the last run could not be read");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use clap::Parser as _;
    use resonate_core::TrackId;

    use super::*;
    use crate::fixtures::{self, ARTIST, TITLE, tagged_wave};

    #[test]
    fn a_file_the_window_opens_or_is_handed_with_resume_off_is_queued_as_the_version_chosen() {
        let root = fixtures::scratch("window-versions-chosen")
            .canonicalize()
            .expect("the scratch folder as the scan stores it");
        let song = root.join("slow water.wav");
        let copy = root.join("elsewhere.wav");

        fs::write(
            &song,
            tagged_wave(&[(TITLE, "Slow Water"), (ARTIST, "Ada")]),
        )
        .expect("a song");
        fs::write(
            &copy,
            tagged_wave(&[(TITLE, "Slow Water"), (ARTIST, "Ada")]),
        )
        .expect("a copy");

        let library = fixtures::scanned(&root);
        let held = |path| {
            library
                .track_at(path, None)
                .expect("the catalog read")
                .expect("the file is held")
                .id
        };
        let (song_id, copy_id) = (held(&song), held(&copy));

        library
            .choose_version(song_id, copy_id)
            .expect("a version chosen");

        let opened = [song.clone().into_os_string()];

        let loaded = match opening(&opened, &library, false, &Served::default()) {
            Some(Command::Load { items, .. }) => items,
            _ => Vec::new(),
        };
        let handed = handed_rows(&opened, &library, &Served::default());
        let nothing_opened = opening(&[], &library, false, &Served::default());

        fs::remove_dir_all(&root).expect("the scratch folder removed");

        let ids: Vec<TrackId> = loaded.iter().map(|item| item.id).collect();
        let locations: Vec<&MediaLocation> = loaded.iter().map(|item| &item.location).collect();

        assert_eq!(ids, [copy_id]);
        assert_eq!(locations, [&MediaLocation::local(&copy)]);
        assert_eq!(handed, [(MediaLocation::local(&copy), None)]);
        assert!(
            nothing_opened.is_none(),
            "a queue was resumed with resume off"
        );
    }

    #[cfg(feature = "sync")]
    #[test]
    fn an_invitation_given_beside_files_is_handed_to_the_window_as_it_was_given() {
        use resonate_sync::shared::{Invited, invitation_in, link_to, web_link_to};

        let code = "E-ABCDE-12345";
        let server = "wss://music.example.org:8443/";

        let link = link_to(Invited::Playlist, code, Some(server));
        let page =
            web_link_to(Invited::Playlist, code, server).expect("a server a browser reaches");

        let given: Vec<OsString> = ["a.flac", link.as_str(), page.as_str(), "b.flac"]
            .into_iter()
            .map(OsString::from)
            .collect();

        let (invitations, files) = invitations_among(&given);

        assert_eq!(invitations, [link, page]);
        assert_eq!(files, [OsString::from("a.flac"), OsString::from("b.flac")]);

        for invitation in &invitations {
            let read = invitation_in(invitation).expect("the window reads an invitation");

            assert_eq!(read.code, code, "{invitation}");
            assert_eq!(read.server.as_deref(), Some(server), "{invitation}");
        }
    }

    #[test]
    fn a_launch_naming_a_settings_file_catalog_or_vault_opens_a_window_of_its_own() {
        let own_settings = |arguments: &[&str]| {
            let cli = Cli::try_parse_from(arguments.iter().copied()).expect("a launch");
            settings_of_its_own(&cli)
        };

        assert!(own_settings(&["resonate", "a.flac"]).is_empty());
        assert!(own_settings(&["resonate", "--sink", "alsa_output.usb", "a.flac"]).is_empty());
        assert_eq!(
            own_settings(&[
                "resonate",
                "--config",
                "c.toml",
                "--library",
                "l.db",
                "--vault",
                "v"
            ]),
            ["--config", "--library", "--vault"]
        );
    }

    #[test]
    fn a_launch_handed_to_a_window_carries_the_settings_the_window_can_take() {
        use resonate_mpris::Tunable;

        let tuning = |arguments: &[&str]| {
            let cli = Cli::try_parse_from(arguments.iter().copied()).expect("a launch");
            mpris::tuning_of(&cli)
        };

        assert!(tuning(&["resonate", "a.flac"]).is_empty());
        assert_eq!(
            tuning(&[
                "resonate",
                "--sink",
                "alsa_output.usb",
                "--quality",
                "very-high",
                "--filter-phase",
                "minimum",
                "--dither",
                "none",
                "--noise-shaping",
                "lipshitz",
                "--no-bit-perfect",
                "a.flac"
            ]),
            [
                (Tunable::Sink, "alsa_output.usb".to_owned()),
                (Tunable::Quality, "very-high".to_owned()),
                (Tunable::FilterPhase, "minimum".to_owned()),
                (Tunable::Dither, "none".to_owned()),
                (Tunable::NoiseShaping, "lipshitz".to_owned()),
                (Tunable::BitPerfect, "false".to_owned()),
            ]
        );
        assert_eq!(
            tuning(&["resonate", "--bit-perfect"]),
            [(Tunable::BitPerfect, "true".to_owned())]
        );
    }
}
