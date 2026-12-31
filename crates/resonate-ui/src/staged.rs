use std::{
    collections::BTreeSet,
    env,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::App;
use resonate_core::{
    Calendar, Frames, Gate, HeadYaw, MediaLocation, PlaylistId, Recording, Resumable, Resumption,
    SourceId, SpeakerAngle, SpeakerElevation, ZoneId, ZoneName,
};
use resonate_engine::{
    Command, EngineConfig, LoopEdit, Opening, Opens, Player, SinkId, SinkInfo, Sources, Zones,
};
use resonate_eq::Corrected;
use resonate_lab::{
    Files, LAB_MOMENT, Party, Reaction, Saying, Scene, SceneName, SongId, Unplugged, speakers,
};
use resonate_library::{Cut, Fingerprinters, HeardElsewhere, Library, ListeningService, Reference};
use resonate_listen::{Listener, Listening, Recognisers};
use resonate_lyrics::Lyricists;
use resonate_providers::Providers;
use resonate_words::LanguageChoice;

use crate::{
    AppIcon, Bindings, Consulted, Ephemeral, Error, Launcher, Listens, Measurers, Online,
    PartyLineSeen, PartyReached, PartyReaction, PartyRequestId, PartySaying, PartySeen,
    PartyStanding, Places, Present, ResonateApp, Result, SettingsCategory, SharedPerson,
    SharedSeen, Sourcing, Tabs, Together, WindowButtons,
    drawing::Drawer,
    keymap::Keymap,
    settings::{Registering, Supplying},
    views::dropping::Copying,
};

const LAB_FOLDER: &str = "resonate-lab";
const LISTENED_FOR: Duration = Duration::from_secs(12);
const STAGE_SETTLES_WITHIN: Duration = Duration::from_secs(15);

pub(crate) fn nobody_provides() -> Registering {
    Arc::new(|_: &Supplying<'_>| Providers::none())
}

#[derive(Clone)]
pub(crate) enum Output {
    #[cfg(test)]
    Refusing(Vec<SinkInfo>),
    Sounding(Vec<SinkInfo>),
}

impl Output {
    fn backend(&self) -> Unplugged {
        match self {
            #[cfg(test)]
            Self::Refusing(sinks) => Unplugged::listing(sinks.clone()),
            Self::Sounding(sinks) => Unplugged::sounding(sinks.clone()),
        }
    }
}

pub(crate) fn player_over(output: &Output, sources: Arc<Sources>) -> Arc<Player> {
    let backend = output.backend();

    Arc::new(
        Player::with_sources_and_backend(EngineConfig::default(), sources, move |_| {
            Ok(Box::new(backend))
        })
        .expect("an engine over no graph starts"),
    )
}

struct OverTheSame {
    output: Output,
    sources: Arc<Sources>,
}

impl Opens for OverTheSame {
    fn open(&self, _: &Opening, _: &Player) -> resonate_engine::Result<Arc<Player>> {
        Ok(player_over(&self.output, Arc::clone(&self.sources)))
    }
}

pub(crate) fn zones_over(output: Output, sources: Arc<Sources>) -> Arc<Zones> {
    Zones::start(
        player_over(&output, Arc::clone(&sources)),
        ZoneName::first_given_to(ZoneId::FIRST),
        Arc::new(OverTheSame { output, sources }),
    )
}

pub(crate) struct Unseen;

impl Present for Unseen {
    fn follow(&self, _: &resonate_core::Presence) {}
}

impl Launcher for Unseen {
    fn show(&self, _: AppIcon) {}
}

pub(crate) struct Parts {
    pub(crate) library: Arc<Library>,
    pub(crate) zones: Arc<Zones>,
    pub(crate) lyricists: Lyricists,
    pub(crate) corrections: Corrected,
    pub(crate) online: Online,
    pub(crate) reference: Option<Arc<dyn Reference>>,
    pub(crate) register: Registering,
    pub(crate) fingerprinters: Arc<Fingerprinters>,
    pub(crate) lookups: Gate,
    pub(crate) places: Places,
    pub(crate) together: Option<Arc<dyn Together>>,
    pub(crate) language: LanguageChoice,
    pub(crate) listener: &'static str,
}

pub(crate) fn app_over(parts: Parts) -> ResonateApp {
    let Parts {
        library,
        zones,
        lyricists,
        corrections,
        online,
        reference,
        register,
        fingerprinters,
        lookups,
        places,
        together,
        language,
        listener,
    } = parts;
    let (attention, _) = crossbeam_channel::unbounded();
    let unseen = Arc::new(Unseen);

    ResonateApp {
        zones,
        library,
        lyricists: Arc::new(lyricists),
        fingerprinters: Arc::clone(&fingerprinters),
        corrections: Arc::new(corrections),
        settings: Arc::new(Ephemeral),
        online,
        bindings: Bindings::default(),
        measurers: Measurers::default(),
        measures: None,
        for_the_pass: Consulted {
            reference: reference.clone(),
            fingerprinters,
            lookups,
            musicbrainz_itself: reference.clone(),
            tell_of_new: Arc::new(|_| {}),
        },
        reference,
        scrobblers: None,
        signs_in: None,
        spotify: None,
        checks_youtube_music: None,
        reaches_services: None,
        signs_in_to_youtube_music: None,
        signs_in_to_jellyfin: None,
        signs_in_to_apple_music: None,
        attention,
        places,
        resume: false,
        history_kept: resonate_library::HistoryKept::Forever,
        organise_as: String::new(),
        recompress_to: resonate_library::Ceiling::Kept,
        notify: Arc::new(AtomicBool::new(false)),
        by_sound: Arc::new(AtomicBool::new(false)),
        lyrics_by_the_locale: Arc::new(AtomicBool::new(false)),
        flac_above_96k_for: BTreeSet::new(),
        formats_learnt_for: resonate_engine::Learnt::default(),
        convolution: None,
        setups: crate::SetupsHeld::default(),
        speaker_angle: SpeakerAngle::STANDARD,
        speaker_elevation: SpeakerElevation::LEVEL,
        head_yaw: HeadYaw::AHEAD,
        music_folder: None,
        file_dropped: true,
        organise_new_songs: false,
        window_buttons: WindowButtons::SHOWN,
        scroll_volume: true,
        mouse_navigation: true,
        reduced_motion: false,
        caret: crate::CaretBlink::as_built(),
        scrollbars: resonate_core::ScrollbarMode::default(),
        language,
        region: resonate_words::RegionChoice::default(),
        spectral: resonate_core::Spectral::default(),
        tabs: Tabs::AS_BUILT,
        remember_tab: false,
        last_tab: None,
        artists_drawn: resonate_core::ArtistsDrawn::default(),
        other_devices_folded: false,
        remember_window_size: false,
        window_size: None,
        remember_settings_category: false,
        last_settings_category: SettingsCategory::default(),
        presence: resonate_core::Presence::default(),
        present: unseen.clone(),
        renderers: None,
        catalog_shared: None,
        synchronised: crate::Synchronised::default(),
        syncing: None,
        together,
        reads_as_a_code: None,
        launcher: unseen,
        updates: None,
        check_for_updates: false,
        update_dismissed: None,
        wrapped_reminded: None,
        sourcing: Sourcing {
            inbox: None,
            register,
            unkept: Arc::new(|| false),
        },
        serving: crate::Serving::none(),
        listens: Listens {
            listener: Listener::new(listener),
            recognisers: Arc::new(Recognisers::none()),
            tell: Arc::new(|_| {}),
            from: Listening::Desktop,
            length: LISTENED_FOR,
        },
        mirroring: None,
        first_read: None,
        copying: Copying::default(),
        keys: crate::Rebinding::default(),
    }
}

pub struct Staged {
    scene: Scene,
    files: Arc<Files>,
}

impl Staged {
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn files(&self) -> &Arc<Files> {
        &self.files
    }
}

pub fn lab_root(name: SceneName) -> PathBuf {
    env::temp_dir().join(LAB_FOLDER).join(name.as_str())
}

fn reaction_of(reaction: Reaction) -> PartyReaction {
    match reaction {
        Reaction::Love => PartyReaction::Love,
        Reaction::Fire => PartyReaction::Fire,
        Reaction::Laugh => PartyReaction::Laugh,
        Reaction::Clap => PartyReaction::Clap,
        Reaction::Dance => PartyReaction::Dance,
        Reaction::Wow => PartyReaction::Wow,
    }
}

fn seen_at(scene: &Scene, party: &Party) -> PartySeen {
    let name_of = |at: usize| {
        party
            .people
            .get(at)
            .map(|person| (person.name.clone(), person.me))
            .unwrap_or_default()
    };

    PartySeen {
        zone: ZoneId::FIRST,
        hosting: false,
        link: party.link.clone(),
        reach: PartyReached::Here,
        people: party
            .people
            .iter()
            .map(|person| SharedPerson {
                id: person.id,
                name: person.name.clone(),
                me: person.me,
            })
            .collect(),
        standing: PartyStanding::InStep,
        song: scene
            .placed(party.song)
            .map(|placed| (placed.song.title.clone(), placed.song.artist.clone())),
        asked_for: Vec::new(),
        round_trip: Some(party.round_trip),
        apart: None,
        chat: party
            .chat
            .iter()
            .map(|line| {
                let (name, me) = name_of(line.from);

                PartyLineSeen {
                    id: line.id,
                    name,
                    me,
                    saying: match &line.saying {
                        Saying::Words(words) => PartySaying::Words(words.clone()),
                        Saying::Reaction(reaction) => PartySaying::Reaction(reaction_of(*reaction)),
                    },
                }
            })
            .collect(),
        handing: None,
    }
}

struct Seated(PartySeen);

impl Together for Seated {
    fn seen(&self, _: PlaylistId) -> Option<SharedSeen> {
        None
    }

    fn shared_playlists(&self) -> Vec<(PlaylistId, bool)> {
        Vec::new()
    }

    fn share(&self, _: PlaylistId) -> bool {
        false
    }

    fn watch(&self, _: Option<PlaylistId>) {}

    fn leave(&self, _: PlaylistId) -> bool {
        false
    }

    fn reset(&self, _: PlaylistId, _: Option<[u8; 16]>) -> bool {
        false
    }

    fn accept(&self, _: &str) -> bool {
        false
    }

    fn join_party(&self, _: &str, _: ZoneId) -> bool {
        false
    }

    fn named(&self, _: &str) {}

    fn party(&self) -> Option<PartySeen> {
        Some(self.0.clone())
    }

    fn begin_party(&self, _: ZoneId) -> bool {
        false
    }

    fn leave_party(&self) {}

    fn turn_out(&self, _: [u8; 16]) {}

    fn play_request_next(&self, _: PartyRequestId) -> bool {
        false
    }

    fn dismiss_request(&self, _: PartyRequestId) {}

    fn following(&self, zone: ZoneId) -> bool {
        zone == self.0.zone
    }

    fn say_in_party(&self, _: &str) {}

    fn react_in_party(&self, _: PartyReaction) {}

    fn hand_over(&self, _: [u8; 16]) {}
}

fn the_labs_day() -> i64 {
    Calendar::utc().day_of(UNIX_EPOCH + LAB_MOMENT)
}

fn catalogued(name: SceneName, scene: &Scene) -> Result<(Arc<Library>, Arc<Files>)> {
    let root = lab_root(name);
    let files = Arc::new(
        scene
            .files(SourceId::local(), |placed| {
                MediaLocation::local(root.join(placed.file()))
            })
            .map_err(|source| Error::Scene {
                scene: name,
                source,
            })?,
    );
    let library = Arc::new(Library::open_in_memory()?);
    let held: Vec<PathBuf> = scene
        .songs()
        .map(|placed| root.join(placed.file()))
        .collect();

    library.suggest_as_on(the_labs_day());

    if !held.is_empty() {
        library
            .read_unwalked(
                &root,
                &held,
                &Sources::local().and(Arc::clone(&files) as Arc<_>),
            )
            .map_err(|source| Error::SceneCatalog {
                scene: name,
                source: Box::new(source),
            })?;
    }

    kept_in(&library, scene, &root, SystemTime::now()).map_err(|source| Error::SceneCatalog {
        scene: name,
        source: Box::new(source),
    })?;
    files.vanish();
    Ok((library, files))
}

fn kept_in(
    library: &Library,
    scene: &Scene,
    root: &Path,
    now: SystemTime,
) -> resonate_library::Result<()> {
    let at = |song: SongId| {
        scene
            .placed(song)
            .map(|placed| MediaLocation::local(root.join(placed.file())))
    };

    for playlist in &scene.playlists {
        let songs: Vec<Cut> = playlist
            .songs
            .iter()
            .filter_map(|song| at(*song))
            .map(Cut::whole)
            .collect();
        let kept = library.create_playlist(&playlist.name)?;

        library.add_to_playlist(kept, &songs)?;
    }

    let heard: Vec<HeardElsewhere> = scene
        .listens
        .iter()
        .filter_map(|listen| {
            let placed = scene.placed(listen.song)?;

            Some(HeardElsewhere {
                at: now - listen.before,
                recording: Recording {
                    mbid: None,
                    title: placed.song.title.clone(),
                    artist: placed.song.artist.clone(),
                    album: placed.album.title.clone(),
                    length: Some(placed.song.length),
                },
            })
        })
        .collect();

    library.bring_in(ListeningService::ListenBrainz, &heard)?;

    let Some(playing) = scene.playing() else {
        return Ok(());
    };
    let Some(current) = library.track_at(&root.join(playing.file()), None)? else {
        return Ok(());
    };

    for bookmark in &scene.bookmarks {
        library.add_bookmark(current.id, bookmark.at, bookmark.name.as_deref())?;
    }
    Ok(())
}

fn steering(scene: &Scene) -> Vec<Command> {
    let Some(playing) = scene.playing() else {
        return Vec::new();
    };
    let frame = |at| Frames::from_duration(at, playing.album.sound.rate);

    let speed = (!scene.speed.is_normal()).then_some(Command::SetSpeed(scene.speed));
    let start = scene
        .looped
        .map(|passage| Command::Loop(LoopEdit::StartAt(frame(passage.from))));
    let end = scene
        .looped
        .and_then(|passage| passage.to)
        .map(|to| Command::Loop(LoopEdit::EndAt(frame(to))));

    speed.into_iter().chain(start).chain(end).collect()
}

fn resumed(scene: &Scene, root: &Path) -> Option<(Resumption, bool)> {
    let queue = scene.queue.as_ref()?;
    let playing = scene.playing()?;
    let rows: Vec<Resumable> = queue
        .rows
        .iter()
        .filter_map(|row| scene.placed(*row))
        .map(|placed| Resumable {
            location: MediaLocation::local(root.join(placed.file())),
            span: None,
            held: None,
        })
        .collect();

    Some((
        Resumption {
            order: (0..rows.len()).collect(),
            rows,
            row: queue.row,
            at: Frames::from_duration(queue.at, playing.album.sound.rate),
            shuffle: false,
            repeat: None,
            next: None,
        },
        queue.playing,
    ))
}

pub fn stage(name: SceneName, cx: &mut App) -> Result<Staged> {
    let scene = name.scene();
    let root = lab_root(name);
    let (library, files) = catalogued(name, &scene)?;

    let sources = Arc::new(library.sources().and(Arc::clone(&files) as Arc<_>));
    let zones = zones_over(
        Output::Sounding(vec![speakers(SinkId::new(ZoneId::FIRST.get()))]),
        sources,
    );
    let player = zones.first().player;

    if let Some(second) = scene.second_zone.as_deref().and_then(ZoneName::given) {
        let added = zones.add()?;

        zones.rename(added.id, second)?;
    }

    let together = scene
        .party
        .as_ref()
        .map(|party| Arc::new(Seated(seen_at(&scene, party))) as Arc<dyn Together>);
    let lookups = Gate::new(resonate_core::Metering::new(), true);

    resonate_words::speak(scene.language);
    cx.set_global(Drawer::new());
    cx.set_global(app_over(Parts {
        library,
        zones,
        lyricists: Lyricists::local(),
        corrections: Corrected::uncorrected(),
        online: Online {
            enabled: scene.online.is_on(),
            ..Online::default()
        },
        reference: None,
        register: nobody_provides(),
        fingerprinters: Arc::new(Fingerprinters::none()),
        lookups,
        places: Places {
            config: root.join("config.toml"),
            library: root.join("library.db"),
            equaliser: root.join("equaliser"),
        },
        together,
        language: LanguageChoice::Chosen(scene.language),
        listener: LAB_FOLDER,
    }));
    cx.bind_keys(Keymap::as_built(cx.platform_info().os).bindings());

    if let Some((resumption, playing)) = resumed(&scene, &root) {
        player
            .settle(Command::Resume(resumption))?
            .wait_for(STAGE_SETTLES_WITHIN)?;

        if playing {
            player
                .settle(Command::Play)?
                .wait_for(STAGE_SETTLES_WITHIN)?;
        }

        for command in steering(&scene) {
            player.settle(command)?.wait_for(STAGE_SETTLES_WITHIN)?;
        }
    }
    Ok(Staged { scene, files })
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use gpui::{App, TestAppContext, point, px, size};
    use resonate_core::{Appearance, Frames, TextSize};
    use resonate_engine::{Loop, PlaybackState};
    use resonate_lab::{Online, SceneName};
    use resonate_library::{Direction, PlaylistOrder, Window};
    use resonate_words::Language;

    use super::{catalogued, the_labs_day};
    use crate::{Pane, ResonateApp, RootView, driven::Driven, lab_root, theme, views::kit, words};

    #[test]
    fn a_staged_catalog_suggests_as_on_the_labs_day_whatever_the_calendar_says() {
        let name = SceneName::HugeLibrary;
        let (library, _files) = catalogued(name, &name.scene()).expect("the scene is catalogued");

        let staged = library.suggestions().expect("the catalog suggests");

        library.suggest_as_on(the_labs_day());

        let on_the_labs_day = library.suggestions().expect("the catalog suggests");

        assert!(!staged.is_empty());
        assert!(
            Arc::ptr_eq(&staged, &on_the_labs_day),
            "the scene was suggested to as on another day"
        );
    }

    fn heard_now(root: &RootView, cx: &App) -> Option<(String, PlaybackState)> {
        let player = root.player.read(cx);
        let row = player.state().queue_position?;

        let item = player.queue().get(row)?.clone();
        let title = player
            .media(&item.location, item.span)?
            .tags
            .title
            .clone()?;

        Some((title, player.state().playback))
    }

    fn until_heard(driven: &mut Driven, title: &str, playback: PlaybackState) {
        driven.until(|root, cx| {
            heard_now(root, cx).is_some_and(|(heard, now)| heard == title && now == playback)
        });
    }

    fn sung_in_time(root: &RootView, cx: &App) -> bool {
        let lyrics = root.lyrics.read(cx);

        !lyrics.text().is_empty() && lyrics.moments().iter().any(Option::is_some)
    }

    fn shown_on(driven: &mut Driven, pane: Pane) {
        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.set_pane(pane, cx)));
        driven.settle();
    }

    #[gpui::test]
    fn the_empty_scene_offers_to_add_songs(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::Empty);

        assert_eq!(staged.scene().song_count(), 0);

        driven.until_drawn("choose-the-primary-folder");
    }

    #[gpui::test]
    fn the_huge_library_scene_counts_every_song(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::HugeLibrary);
        let songs = u32::try_from(staged.scene().song_count()).expect("a count of songs");

        driven.until(|root, cx| root.library.read(cx).tracks_counted() == songs);
        until_heard(
            &mut driven,
            &staged.scene().albums[0].songs[0].title,
            PlaybackState::Paused,
        );
    }

    #[gpui::test]
    fn the_long_titles_scene_plays_its_longest_title(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::LongTitles);
        let playing = staged.scene().playing().expect("a song playing");

        until_heard(&mut driven, &playing.song.title, PlaybackState::Playing);
    }

    #[gpui::test]
    fn the_hebrew_scene_speaks_hebrew_right_to_left_and_sings_its_lines(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::HebrewRtl);
        let playing = staged.scene().playing().expect("a song playing");

        assert!(playing.song.lyrics.is_some());
        assert_eq!(resonate_words::spoken(), Language::Hebrew);
        assert!(kit::right_to_left());

        until_heard(&mut driven, &playing.song.title, PlaybackState::Playing);
        shown_on(&mut driven, Pane::Lyrics);
        driven.until(sung_in_time);
    }

    #[gpui::test]
    fn the_smallest_window_can_reach_the_listing_at_the_largest_size(cx: &mut TestAppContext) {
        let (mut driven, _stage) = Driven::staged(cx, SceneName::LongTitles);

        driven.wearing_alone();
        theme::wear(Appearance {
            text_size: TextSize::Largest,
            ..Appearance::default()
        });
        driven.cx.simulate_resize(size(
            px(theme::WINDOW_MIN_WIDTH),
            px(theme::WINDOW_MIN_HEIGHT),
        ));

        let room = driven.bounds_of("pane-scroll");
        let scroll = driven.scroll_handle_of("pane-scroll");
        let far = scroll.max_offset();

        assert!(far.x > px(0.0) && far.y > px(0.0));

        let sort = driven.centre_of("order-tracks");
        let across = (sort.x - room.center().x).min(far.x);

        assert!(across > px(0.0));

        scroll.set_offset(point(-across, px(0.0)));

        let reached = driven.centre_of("order-tracks");

        assert!(
            room.contains(&reached),
            "{sort:?} moved to {reached:?} in {room:?}"
        );

        driven.scroll("pane-scroll", 500.0);

        assert!(scroll.offset().y < px(0.0));

        shown_on(&mut driven, Pane::Albums);

        assert_eq!(scroll.offset(), point(px(0.0), px(0.0)));

        theme::wear(Appearance::default());
    }

    #[gpui::test]
    fn the_bar_centres_play_and_keeps_the_speed_at_the_size_of_a_shot(cx: &mut TestAppContext) {
        let (mut driven, _stage) = Driven::staged(cx, SceneName::PlayingWithLyrics);

        for width in [900.0, 1280.0] {
            driven.cx.simulate_resize(size(px(width), px(820.0)));

            let play = driven.centre_of("play");

            assert!((play.x - px(width / 2.0)).abs() <= px(1.0));
        }

        let speed = driven.bounds_of("playback-options");

        assert!(speed.size.width > px(theme::toggle_control()));
        assert!(speed.right() <= driven.bounds_of("volume-icon").left());
    }

    #[gpui::test]
    fn the_lyrics_scene_shows_the_lines_of_the_song_playing(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::PlayingWithLyrics);
        let playing = staged.scene().playing().expect("a song playing");

        assert!(playing.song.lyrics.is_some());

        until_heard(&mut driven, &playing.song.title, PlaybackState::Playing);
        shown_on(&mut driven, Pane::Lyrics);
        driven.until(sung_in_time);
        driven.until_drawn("lyric-1");
    }

    #[gpui::test]
    fn the_offline_scene_reaches_for_nothing(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::Offline);
        let playing = staged.scene().playing().expect("a song queued");

        assert_eq!(staged.scene().online, Online::Off);
        assert!(driven.read(|_, cx| !cx.global::<ResonateApp>().online.enabled));

        until_heard(&mut driven, &playing.song.title, PlaybackState::Paused);
    }

    #[gpui::test]
    fn the_errors_scene_says_its_song_could_not_be_opened(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::Errors);
        let gone = staged.scene().playing().expect("a song queued");

        assert!(matches!(gone.song.body, resonate_lab::Body::Vanishes));
        assert!(
            !staged
                .scene()
                .queue
                .as_ref()
                .is_some_and(|queue| queue.playing)
        );

        driven.until_said(|heard| heard == words::toast::could_not_open());
    }

    #[gpui::test]
    fn a_scene_holds_its_playlists_and_what_it_heard_of_late(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::HugeLibrary);
        let scene = staged.scene();
        let library = driven.read(|_, cx| Arc::clone(&cx.global::<ResonateApp>().library));

        let kept: Vec<(String, usize)> = library
            .playlists(PlaylistOrder::Name, Direction::Ascending, None)
            .expect("the playlists")
            .into_iter()
            .map(|playlist| (playlist.name, playlist.entries as usize))
            .collect();
        let held: Vec<(String, usize)> = scene
            .playlists
            .iter()
            .map(|playlist| (playlist.name.clone(), playlist.songs.len()))
            .collect();
        let heard = library.statistics(Window::Month).expect("the statistics");

        assert!(!held.is_empty());
        assert_eq!(kept, held);
        assert_eq!(heard.plays, scene.listens.len() as u64);
    }

    #[gpui::test]
    fn a_scene_holds_its_second_zone_its_places_its_loop_and_its_speed(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::PlayingWithLyrics);
        let scene = staged.scene();
        let playing = scene.playing().expect("a song playing");
        let rate = playing.album.sound.rate;

        let looped = scene.looped.map(|passage| Loop {
            a: Frames::from_duration(passage.from, rate),
            b: passage.to.map(|to| Frames::from_duration(to, rate)),
        });

        until_heard(&mut driven, &playing.song.title, PlaybackState::Playing);
        driven.until(|root, cx| {
            let state = root.player.read(cx).state();

            state.current.as_ref().and_then(|current| current.looped) == looped
                && state.speed.heard == scene.speed
        });

        let (zones, library) = driven.read(|_, cx| {
            let app = cx.global::<ResonateApp>();

            (app.zones.listed(), Arc::clone(&app.library))
        });
        let current = library
            .track_at(&lab_root(scene.name).join(playing.file()), None)
            .expect("the catalog read")
            .expect("the song playing");

        let places: Vec<(Duration, Option<String>)> = library
            .bookmarks_of(current.id)
            .expect("the bookmarks")
            .into_iter()
            .map(|bookmark| (bookmark.at, bookmark.name))
            .collect();
        let kept: Vec<(Duration, Option<String>)> = scene
            .bookmarks
            .iter()
            .map(|bookmark| (bookmark.at, bookmark.name.clone()))
            .collect();

        assert_eq!(zones.len(), 2);
        assert_eq!(Some(zones[1].name.as_str()), scene.second_zone.as_deref());
        assert!(!kept.is_empty());
        assert_eq!(places, kept);
    }

    #[gpui::test]
    fn the_party_guest_scene_sits_at_the_party_with_everyone_in_it(cx: &mut TestAppContext) {
        let (mut driven, staged) = Driven::staged(cx, SceneName::PartyGuest);
        let party = staged.scene().party.as_ref().expect("a party");
        let people = party.people.len();

        shown_on(&mut driven, Pane::Party);
        driven.until_drawn("party-leave");

        assert!(driven.read(|_, cx| {
            cx.global::<ResonateApp>()
                .together
                .as_ref()
                .and_then(|together| together.party())
                .is_some_and(|seen| seen.people.len() == people && !seen.hosting)
        }));
    }
}
