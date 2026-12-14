use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use resonate_core::{Frames, MediaLocation, Resumable, Resumption, SourceId, TrackId, ZoneId};
use resonate_engine::{Command, EngineConfig, Player, SinkId};
use resonate_lab::{Party, Reaction, Saying, Scene, SceneName, SongId, Unplugged, speakers};

use crate::{
    Documents, Error, LabScene, MobilePlayer, Result,
    documents::{DOCUMENT_REFUSED, location},
    launch::Launch,
    offering::Offered,
    rendering::Rendering,
    together::{
        ListeningParty, PartyChatLine, PartyConnection, PartyFollowing, PartyReactionKind,
        PartyRequest, PartySaying, TogetherPerson,
    },
};

const LAB_SCHEME: &str = "content";
const LAB_AUTHORITY: &str = "//resonate.lab";
const IN_MEMORY: &str = ":memory:";

pub(crate) fn scenes() -> Vec<LabScene> {
    SceneName::ALL
        .iter()
        .map(|name| {
            let scene = name.scene();

            LabScene {
                name: name.as_str().to_owned(),
                language: scene.language.tag().to_owned(),
                online: scene.online.is_on(),
            }
        })
        .collect()
}

struct Refused;

impl Documents for Refused {
    fn open_document(&self, _: String) -> i32 {
        DOCUMENT_REFUSED
    }
}

fn uri_of(name: SceneName, key: &str) -> String {
    format!("{LAB_SCHEME}:{LAB_AUTHORITY}/{name}/{key}")
}

const fn reaction_kind(reaction: Reaction) -> PartyReactionKind {
    match reaction {
        Reaction::Love => PartyReactionKind::Love,
        Reaction::Fire => PartyReactionKind::Fire,
        Reaction::Laugh => PartyReactionKind::Laugh,
        Reaction::Clap => PartyReactionKind::Clap,
        Reaction::Dance => PartyReactionKind::Dance,
        Reaction::Wow => PartyReactionKind::Wow,
    }
}

fn listening_party(scene: &Scene, party: &Party) -> ListeningParty {
    let request_of = |placed: resonate_lab::Placed<'_>| PartyRequest {
        id: u64::try_from(placed.id.song)
            .unwrap_or(u64::MAX)
            .to_be_bytes()
            .to_vec(),
        title: placed.song.title.clone(),
        artist: placed.song.artist.clone(),
    };

    ListeningParty {
        hosting: false,
        link: party.link.clone(),
        connection: PartyConnection::Here,
        people: party
            .people
            .iter()
            .map(|person| TogetherPerson {
                id: person.id.to_vec(),
                name: person.name.clone(),
                is_me: person.me,
                is_host: person.host,
            })
            .collect(),
        following: PartyFollowing::InStep,
        song: scene.placed(party.song).map(request_of),
        requests: Vec::new(),
        round_trip_ms: Some(u64::try_from(party.round_trip.as_millis()).unwrap_or(u64::MAX)),
        apart: None,
        chat: party
            .chat
            .iter()
            .map(|line| {
                let person = party.people.get(line.from);

                PartyChatLine {
                    id: line.id,
                    name: person.map(|person| person.name.clone()).unwrap_or_default(),
                    is_me: person.is_some_and(|person| person.me),
                    saying: match &line.saying {
                        Saying::Words(text) => PartySaying::Words { text: text.clone() },
                        Saying::Reaction(reaction) => PartySaying::Reaction {
                            reaction: reaction_kind(*reaction),
                        },
                    },
                }
            })
            .collect(),
        handing: None,
        streamed_by: None,
    }
}

fn lab_engine(
    zone: ZoneId,
    config: EngineConfig,
    sources: &Arc<resonate_codec::Sources>,
) -> resonate_engine::Result<Player> {
    let sink = speakers(SinkId::new(zone.get()));

    Player::with_sources_and_backend(config, Arc::clone(sources), move |_| {
        Ok(Box::new(Unplugged::sounding(vec![sink])))
    })
}

fn resumed(player: &MobilePlayer, scene: &Scene, indexed: &BTreeMap<SongId, u64>) -> Result<()> {
    let (Some(queue), Some(playing)) = (&scene.queue, scene.playing()) else {
        return Ok(());
    };
    let rows = queue
        .rows
        .iter()
        .filter_map(|row| indexed.get(row).copied())
        .map(|id| {
            let track = player.catalog.track(id)?;

            Ok(Resumable {
                location: location(&track.uri)?,
                span: None,
                held: Some(TrackId::new(id)?),
            })
        })
        .collect::<Result<Vec<_>>>()?;

    player.command_landed(Command::Resume(Resumption {
        order: (0..rows.len()).collect(),
        rows,
        row: queue.row,
        at: Frames::from_duration(queue.at, playing.album.sound.rate),
        ..Resumption::default()
    }))
}

pub(crate) fn staged(asked: &str, folder: &str) -> Result<Arc<MobilePlayer>> {
    let name: SceneName = asked.parse().map_err(|_| Error::NoSuchScene {
        asked: asked.to_owned(),
    })?;
    let scene = name.scene();

    let unbuilt = |error: resonate_lab::Error| {
        tracing::warn!(%error, scene = %name, "a lab scene could not be built");
        Error::SceneUnbuilt {
            scene: name.as_str().to_owned(),
        }
    };
    let source = SourceId::new(LAB_SCHEME)?;

    let files = Arc::new(
        scene
            .files(source.clone(), |placed| {
                MediaLocation::new(
                    source.clone(),
                    format!("{LAB_AUTHORITY}/{name}/{}", placed.key()),
                )
            })
            .map_err(unbuilt)?,
    );

    resonate_words::speak(scene.language);

    let player = MobilePlayer::launched(
        folder,
        Arc::new(Refused),
        Launch {
            rendering: Rendering::default(),
            offered: Offered::under(PathBuf::from(folder)),
            engine: Arc::new(|zone, config, sources, _, _| lab_engine(zone, config, sources)),
            catalog: PathBuf::from(IN_MEMORY),
            beside: Some(Arc::clone(&files) as Arc<_>),
        },
    )?;

    let mut indexed = BTreeMap::new();

    for placed in scene.songs() {
        let track = player.index_document(uri_of(name, &placed.key()), placed.file_name())?;

        indexed.insert(placed.id, track.id);
    }

    let stamped = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        });

    player.catalog.stamp_added_at(stamped)?;
    files.vanish();
    player.configure_online(false);

    if let Some(queue) = &scene.queue {
        resumed(&player, &scene, &indexed)?;
        if queue.playing {
            player.play()?;
        }
    }
    if let Some(party) = &scene.party {
        *player.together.staged.lock() = Some(listening_party(&scene, party));
    }
    Ok(player)
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeSet,
        env, fmt, fs,
        path::{Path, PathBuf},
        process, thread,
        time::{Duration, Instant},
    };

    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use resonate_core::Calendar;
    use serde_json::{Map, Value, json};

    use super::*;
    use crate::{
        PlaybackPreferences, Snapshot, Track, Transport,
        abx::{SettingKind, TestedSetting, listening_test_lengths, setting_test_by_default},
        bookmarks::Bookmark,
        collections::WantedSong,
        equaliser::{
            EqualiserCurve, equaliser_frequencies, equaliser_limits, equaliser_presets,
            response_curve,
        },
        features::{
            LibraryBreakdown, LibraryShare, LibraryStatistics, ListenedOnDay, ListenedTo,
            ListeningDetail, SearchSong, TrackFilter, TrackOrder,
        },
        history::tests::heard_here,
        lab_scenes,
        looping::LoopedPassage,
        lyrics::{LyricDetail, LyricSheet},
        measurement::measurement_offers,
        mixes::{SuggestedList, SuggestionShelf},
        pacing::speed_steps,
        playlists::MusicPlaylist,
        recompressing::SizedSong,
        room::speaker_limits,
        search::{
            AlbumHit, ArtistHit, CollectionOrder, LibrarySearch, SearchColumn, album_key,
            folded_text, highlights,
        },
        signal_path::{SignalPath, SignalStage},
        sync::sync_control_offered,
        together::PartyHandingOver,
        zoning::PlayerZone,
    };

    const SETTLED_WITHIN: Duration = Duration::from_secs(20);
    const LOOKED_AGAIN_AFTER: Duration = Duration::from_millis(10);
    const EXPORTED_PAGE: u32 = 100;
    const SHOWN_PRESET: usize = 8;
    const DRAWN_POINTS: u32 = 256;
    const DRAWN_STEPS_A_DECIBEL: f64 = 100.0;
    const OTHER_DEVICE: i32 = 7;
    const LISTED_A_PAGE_AT_A_TIME: u32 = 200;
    const HOME_SHELVED: u32 = 12;
    const MOST_LISTENED_SHOWN: u32 = 5;
    const LARGEST_EXPORTED: u32 = 12;
    const WANTED_EXPORTED: usize = 3;
    const JUMP_BACK_SONGS_READ: u32 = 100;
    const JUMP_BACK_ALBUMS_KEPT: usize = 8;
    const COMPLETIONS_SHOWN: usize = 5;
    const LAB_DAY: &str = "2026-06-15";
    const LAB_MOMENT_SECONDS: u64 = 1_781_524_800;
    const LISTENS_ON_EACH_DAY_BACK: [u64; 14] = [4, 2, 0, 5, 3, 1, 6, 2, 1, 0, 3, 2, 0, 1];
    const SONGS_HEARD_OF_AN_ALBUM: usize = 3;
    const HOUR_SECONDS: u64 = 3_600;
    const DAY_SECONDS: u64 = 24 * HOUR_SECONDS;
    const EXPORTED_TO: &str = "../../android/app/src/test/resources/lab";
    const EXPORT_WRITTEN_WHEN: &str = "RESONATE_LAB_EXPORT";
    const WRITTEN: &str = "write";
    const ENDED: &str = "<end of file>";
    const SHOWN_OF_A_LINE: usize = 200;

    struct Stage {
        folder: PathBuf,
        player: Arc<MobilePlayer>,
        scene: Scene,
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn staged_for_a_test(name: SceneName) -> Stage {
        let folder = env::temp_dir().join(format!("resonate-mobile-lab-{}-{name}", process::id()));
        let player = staged(name.as_str(), &folder.to_string_lossy())
            .unwrap_or_else(|error| panic!("the {name} scene was not staged: {error}"));

        Stage {
            folder,
            player,
            scene: name.scene(),
        }
    }

    impl Stage {
        fn settled(&self, until: impl Fn(&Snapshot) -> bool) -> Snapshot {
            let began = Instant::now();
            loop {
                let snapshot = self.player.snapshot().expect("a snapshot");

                if until(&snapshot) {
                    return snapshot;
                }

                assert!(
                    began.elapsed() < SETTLED_WITHIN,
                    "never settled: {snapshot:?}"
                );

                thread::sleep(LOOKED_AGAIN_AFTER);
            }
        }

        fn at_rest(&self) -> Snapshot {
            let Some(queue) = &self.scene.queue else {
                return self.player.snapshot().expect("a snapshot");
            };
            let playing = self.scene.playing().expect("a song queued");
            let at = u64::try_from(queue.at.as_millis()).expect("a moment in milliseconds");
            let transport = if queue.playing {
                Transport::Playing
            } else {
                Transport::Paused
            };

            if matches!(playing.song.body, resonate_lab::Body::Vanishes) {
                return self.settled(|snapshot| snapshot.failure.is_some());
            }
            self.settled(|snapshot| {
                snapshot.transport == transport
                    && snapshot.queue_index as usize == queue.row
                    && snapshot.position_ms.abs_diff(at) < 1_000
                    && snapshot
                        .current
                        .as_ref()
                        .is_some_and(|current| current.title == playing.song.title)
                    && (!queue.playing || snapshot.signal_path.is_some())
            })
        }

        fn library(&self) -> Vec<Track> {
            let mut listed = Vec::new();

            loop {
                let offset = u32::try_from(listed.len()).expect("an offset");
                let page = self
                    .player
                    .filtered_tracks(TrackFilter::default(), offset, LISTED_A_PAGE_AT_A_TIME)
                    .expect("the library listed");

                if page.is_empty() {
                    return listed;
                }
                listed.extend(page);
            }
        }

        fn sheet(&self) -> Option<LyricSheet> {
            let playing = self.scene.playing()?;

            playing.song.lyrics.as_ref()?;

            let current = self.at_rest().current?;

            Some(
                self.player
                    .lyrics(current.id, false)
                    .expect("a lyric sheet"),
            )
        }
    }

    #[test]
    fn every_scene_is_named_to_the_phones_with_its_language_and_its_reach() {
        let named = lab_scenes();

        assert_eq!(named.len(), SceneName::ALL.len());
        assert!(
            named
                .iter()
                .any(|scene| scene.name == "hebrew-rtl" && scene.language == "he")
        );
        assert!(
            named
                .iter()
                .any(|scene| scene.name == "offline" && !scene.online)
        );
    }

    #[test]
    fn a_scene_nobody_wrote_is_refused_by_name() {
        let folder = env::temp_dir().join(format!("resonate-mobile-lab-{}-none", process::id()));
        let refused =
            MobilePlayer::staged("no-such-scene".to_owned(), folder.to_string_lossy().into());

        assert!(matches!(refused, Err(Error::NoSuchScene { asked }) if asked == "no-such-scene"));
    }

    #[test]
    fn the_empty_scene_holds_nothing_and_plays_nothing() {
        let stage = staged_for_a_test(SceneName::Empty);

        assert!(stage.library().is_empty());
        assert!(stage.at_rest().current.is_none());
        assert!(stage.player.queue().expect("a queue").is_empty());
    }

    #[test]
    fn the_huge_library_scene_indexes_every_song() {
        let stage = staged_for_a_test(SceneName::HugeLibrary);

        assert_eq!(stage.library().len(), stage.scene.song_count());

        stage.at_rest();
    }

    #[test]
    fn the_long_titles_scene_plays_its_longest_title() {
        let stage = staged_for_a_test(SceneName::LongTitles);
        let playing = stage.scene.playing().expect("a song playing");

        assert_eq!(stage.library().len(), stage.scene.song_count());
        assert_eq!(
            stage.at_rest().current.expect("a song playing").artist,
            playing.song.artist
        );
    }

    #[test]
    fn the_hebrew_scene_speaks_hebrew_and_sings_its_lines() {
        let stage = staged_for_a_test(SceneName::HebrewRtl);
        let sheet = stage.sheet().expect("the song's lines");

        assert_eq!(resonate_words::spoken(), resonate_words::Language::Hebrew);
        assert_eq!(sheet.detail, LyricDetail::Lines);
        assert!(!sheet.lines.is_empty());
    }

    #[test]
    fn the_lyrics_scene_holds_its_cover_and_its_timed_lines() {
        let stage = staged_for_a_test(SceneName::PlayingWithLyrics);
        let sheet = stage.sheet().expect("the song's lines");
        let current = stage.at_rest().current.expect("a song playing");

        assert_eq!(sheet.detail, LyricDetail::Lines);
        assert!(sheet.lines.iter().any(|line| line.at_ms.is_some()));
        assert_eq!(current.bits, Some(24));
        assert!(
            stage
                .player
                .artwork(current.id)
                .expect("the artwork read")
                .is_some()
        );
    }

    #[test]
    fn the_offline_scene_says_it_is_offline_and_reaches_for_nothing() {
        let stage = staged_for_a_test(SceneName::Offline);

        assert!(!stage.scene.online.is_on());
        assert!(!stage.player.services.online.client().is_reaching());

        stage.at_rest();
    }

    #[test]
    fn the_errors_scene_tells_of_the_song_that_vanished() {
        let stage = staged_for_a_test(SceneName::Errors);
        let told = crate::failure::would_not_do(
            resonate_engine::CommandKind::Resume,
            resonate_engine::Cause::Unreadable,
        );

        assert_eq!(stage.at_rest().failure, Some(told));
        assert_eq!(stage.player.snapshot().expect("a snapshot").failure, None);
    }

    #[test]
    fn the_party_guest_scene_sits_at_the_party_with_everyone_in_it() {
        let stage = staged_for_a_test(SceneName::PartyGuest);
        let party = stage.player.party_shown().expect("a party");

        assert!(!party.hosting);
        assert_eq!(
            party.people.len(),
            stage.scene.party.as_ref().expect("a party").people.len()
        );
        assert!(party.people.iter().any(|person| person.is_me));
        assert!(party.song.is_some());

        stage.at_rest();
    }

    fn track_exported(track: &Track) -> Value {
        json!({
            "id": track.id,
            "uri": track.uri,
            "name": track.name,
            "title": track.title,
            "artist": track.artist,
            "album": track.album,
            "durationMs": track.duration_ms,
            "rate": track.rate,
            "codec": track.codec,
            "favourite": track.favourite,
            "albumArtist": track.album_artist,
            "genre": track.genre,
            "date": track.date,
            "trackNumber": track.track_number,
            "discNumber": track.disc_number,
            "bits": track.bits,
            "channels": track.channels,
            "recording": track.recording,
            "release": track.release,
            "artistMbid": track.artist_mbid,
            "artRevision": track.art_revision,
        })
    }

    fn sheet_exported(sheet: &LyricSheet) -> Value {
        json!({
            "detail": format!("{:?}", sheet.detail),
            "lines": sheet
                .lines
                .iter()
                .map(|line| json!({ "text": line.text, "atMs": line.at_ms }))
                .collect::<Vec<_>>(),
        })
    }

    fn party_exported(party: &ListeningParty) -> Value {
        let bytes = |id: &[u8]| STANDARD.encode(id);

        json!({
            "hosting": party.hosting,
            "link": party.link,
            "connection": format!("{:?}", party.connection),
            "following": format!("{:?}", party.following),
            "people": party
                .people
                .iter()
                .map(|person| json!({
                    "id": bytes(&person.id),
                    "name": person.name,
                    "isMe": person.is_me,
                    "isHost": person.is_host,
                }))
                .collect::<Vec<_>>(),
            "song": party.song.as_ref().map(|song| json!({
                "id": bytes(&song.id),
                "title": song.title,
                "artist": song.artist,
            })),
            "roundTripMs": party.round_trip_ms,
            "chat": party
                .chat
                .iter()
                .map(|line| json!({
                    "id": line.id,
                    "name": line.name,
                    "isMe": line.is_me,
                    "saying": match &line.saying {
                        PartySaying::Words { text } => json!({ "words": text }),
                        PartySaying::Reaction { reaction } => {
                            json!({ "reaction": format!("{reaction:?}") })
                        }
                    },
                }))
                .collect::<Vec<_>>(),
            "handing": party.handing.as_ref().map(|handing| match handing {
                PartyHandingOver::Handing { name } | PartyHandingOver::NotTaken { name } => {
                    name.clone()
                }
            }),
        })
    }

    fn album_exported(album: &AlbumHit) -> Value {
        json!({
            "key": album.key,
            "title": album.title,
            "artist": album.artist,
            "year": album.year,
            "songs": album.songs,
            "durationMs": album.duration_ms,
            "artworkTrack": album.artwork_track,
            "variousArtists": album.various_artists,
        })
    }

    fn artist_exported(artist: &ArtistHit) -> Value {
        json!({
            "name": artist.name,
            "songs": artist.songs,
            "albums": artist.albums,
            "artworkTrack": artist.artwork_track,
        })
    }

    fn playlist_exported(playlist: &MusicPlaylist) -> Value {
        json!({
            "id": playlist.id,
            "name": playlist.name,
            "songs": playlist.songs,
            "revision": playlist.revision,
            "covers": playlist.covers,
            "followed": playlist.followed,
            "shared": playlist.shared,
        })
    }

    fn curve_exported(curve: &EqualiserCurve) -> Value {
        json!({
            "name": curve.name,
            "preampDb": curve.preamp_db,
            "bands": curve
                .bands
                .iter()
                .map(|band| json!({
                    "filter": format!("{:?}", band.filter),
                    "frequencyHz": band.frequency_hz,
                    "gainDb": band.gain_db,
                    "q": band.q,
                    "channels": band.channels,
                }))
                .collect::<Vec<_>>(),
        })
    }

    fn equaliser_exported() -> Value {
        let limits = equaliser_limits();
        let presets = equaliser_presets();
        let response = response_curve(presets[SHOWN_PRESET].curve.clone(), DRAWN_POINTS, None)
            .expect("a preset inside the limits draws");

        json!({
            "bandsAtMost": limits.bands_at_most,
            "lowestHz": limits.lowest_hz,
            "highestHz": limits.highest_hz,
            "gainAtMostDb": limits.gain_at_most_db,
            "preampAtMostDb": limits.preamp_at_most_db,
            "qAtLeast": limits.q_at_least,
            "qAtMost": limits.q_at_most,
            "frequencies": equaliser_frequencies(),
            "presets": presets
                .iter()
                .map(|preset| json!({
                    "name": preset.name,
                    "detail": preset.detail,
                    "curve": curve_exported(&preset.curve),
                }))
                .collect::<Vec<_>>(),
            "shownPreset": SHOWN_PRESET,
            "response": response
                .iter()
                .map(|decibels| {
                    (f64::from(*decibels) * DRAWN_STEPS_A_DECIBEL).round() / DRAWN_STEPS_A_DECIBEL
                })
                .collect::<Vec<_>>(),
        })
    }

    fn measurement_offers_exported() -> Value {
        let offers = measurement_offers();

        json!({
            "targets": offers
                .targets
                .iter()
                .map(|target| json!({
                    "name": target.name,
                    "label": target.label,
                    "recommended": target.recommended,
                }))
                .collect::<Vec<_>>(),
            "bytesAtMost": offers.bytes_at_most,
        })
    }

    fn speaker_limits_exported() -> Value {
        let limits = speaker_limits();

        json!({
            "angleLeastDegrees": limits.angle_least_degrees,
            "angleMostDegrees": limits.angle_most_degrees,
            "angleStandardDegrees": limits.angle_standard_degrees,
            "elevationLeastDegrees": limits.elevation_least_degrees,
            "elevationMostDegrees": limits.elevation_most_degrees,
            "yawLeastDegrees": limits.yaw_least_degrees,
            "yawMostDegrees": limits.yaw_most_degrees,
        })
    }

    fn listening_test_exported(preferences: PlaybackPreferences) -> Value {
        let TestedSetting::Resampling {
            a_quality,
            a_phase,
            b_quality,
            b_phase,
        } = setting_test_by_default(SettingKind::Resampling, preferences)
        else {
            panic!("a resampling test compares two resamplers");
        };

        json!({
            "lengths": listening_test_lengths(),
            "resampling": {
                "aQuality": format!("{a_quality:?}"),
                "aPhase": format!("{a_phase:?}"),
                "bQuality": format!("{b_quality:?}"),
                "bPhase": format!("{b_phase:?}"),
            },
        })
    }

    fn preferences_exported(preferences: &PlaybackPreferences) -> Value {
        json!({
            "equaliserEnabled": preferences.equaliser_enabled,
            "equaliser": curve_exported(&preferences.equaliser),
            "replayGain": format!("{:?}", preferences.replay_gain),
            "quality": format!("{:?}", preferences.quality),
            "phase": format!("{:?}", preferences.phase),
            "truePeak": preferences.true_peak,
            "restoration": format!("{:?}", preferences.restoration),
            "bufferMs": preferences.buffer_ms,
            "dsdLikePcm": preferences.dsd_like_pcm,
            "crossfeed": format!("{:?}", preferences.crossfeed),
            "channelFold": format!("{:?}", preferences.channel_fold),
            "carriesTheQueueOver": preferences.carries_the_queue_over,
            "skipRepeatsTheQueue": preferences.skip_repeats_the_queue,
            "previousRestarts": preferences.previous_restarts,
            "shuffle": format!("{:?}", preferences.shuffle),
            "shuffleSpreadsArtists": preferences.shuffle_spreads_artists,
            "shuffleSpreadsAlbums": preferences.shuffle_spreads_albums,
            "shuffleFreshFirst": preferences.shuffle_fresh_first,
        })
    }

    struct CollectionPages {
        album: AlbumHit,
        album_tracks: Vec<Track>,
        artist: ArtistHit,
        artist_albums: Vec<AlbumHit>,
        artist_tracks: Vec<Track>,
        playlist: MusicPlaylist,
        playlist_tracks: Vec<Track>,
    }

    impl CollectionPages {
        fn exported(&self) -> Value {
            let tracks = |tracks: &[Track]| tracks.iter().map(track_exported).collect::<Vec<_>>();
            json!({
                "album": {
                    "album": album_exported(&self.album),
                    "tracks": tracks(&self.album_tracks),
                },
                "artist": {
                    "artist": artist_exported(&self.artist),
                    "albums": self.artist_albums.iter().map(album_exported).collect::<Vec<_>>(),
                    "tracks": tracks(&self.artist_tracks),
                },
                "playlist": {
                    "playlist": playlist_exported(&self.playlist),
                    "tracks": tracks(&self.playlist_tracks),
                },
            })
        }

        fn cover_ids(&self) -> impl Iterator<Item = u64> + '_ {
            self.album_tracks
                .iter()
                .chain(&self.artist_tracks)
                .chain(&self.playlist_tracks)
                .map(|track| track.id)
                .chain([self.album.artwork_track, self.artist.artwork_track])
                .chain(self.artist_albums.iter().map(|album| album.artwork_track))
        }
    }

    fn collection_pages(
        name: SceneName,
        player: &MobilePlayer,
        albums: &[AlbumHit],
        artists: &[ArtistHit],
        queued: &[Track],
    ) -> Option<CollectionPages> {
        let playlist_name = match name {
            SceneName::HebrewRtl => "שירים לדרך הביתה",
            SceneName::LongTitles => "Songs for Everyone Who Missed the Last Train Home",
            SceneName::HugeLibrary => "Harbour Lights",
            _ => return None,
        };
        let first = queued.first().expect("a queued song");
        let album_key = player
            .catalog
            .album_key_of(first.id)
            .expect("the queued song read")
            .expect("the queued song's album key");
        let album = player
            .album(album_key)
            .expect("the queued album read")
            .expect("the queued album");
        let artist = artists
            .iter()
            .find(|artist| artist.name == first.artist)
            .expect("the queued artist")
            .clone();
        let songs = queued
            .iter()
            .take(5)
            .map(|track| track.id)
            .chain(
                albums
                    .iter()
                    .filter(|other| other.key != album.key && other.artwork_track != 0)
                    .take(3)
                    .map(|other| other.artwork_track),
            )
            .collect();

        let id = player
            .make_playlist(playlist_name.to_owned(), songs)
            .expect("a playlist made from the scene's songs");
        let playlist = player
            .playlists()
            .expect("the playlists")
            .into_iter()
            .find(|playlist| playlist.id == id)
            .expect("the staged playlist");
        Some(CollectionPages {
            album_tracks: player
                .album_tracks(album.key.clone())
                .expect("the album tracks"),
            artist_albums: player
                .albums_by(artist.name.clone())
                .expect("the artist's albums"),
            artist_tracks: player
                .artist_tracks(artist.name.clone())
                .expect("the artist's tracks"),
            playlist_tracks: player
                .playlist_tracks(id, 0, EXPORTED_PAGE)
                .expect("the playlist tracks"),
            album,
            artist,
            playlist,
        })
    }

    struct Furnishing {
        other_zone: &'static str,
        speed: Option<f64>,
        looped: Option<(u64, Option<u64>)>,
        bookmarks: &'static [(u64, Option<&'static str>)],
    }

    const fn furnishing(name: SceneName) -> Option<Furnishing> {
        match name {
            SceneName::PlayingWithLyrics => Some(Furnishing {
                other_zone: "Kitchen",
                speed: Some(1.25),
                looped: Some((58_000, Some(79_000))),
                bookmarks: &[
                    (21_000, Some("Where the second voice comes in")),
                    (96_000, None),
                ],
            }),
            SceneName::HebrewRtl => Some(Furnishing {
                other_zone: "מטבח",
                speed: None,
                looped: Some((20_000, None)),
                bookmarks: &[(12_000, Some("הפזמון")), (48_000, None)],
            }),
            SceneName::LongTitles => Some(Furnishing {
                other_zone: "The Speaker in the Back Room by the Window",
                speed: None,
                looped: None,
                bookmarks: &[(
                    33_000,
                    Some("The part where everyone in the carriage starts to sing along"),
                )],
            }),
            _ => None,
        }
    }

    impl Stage {
        fn furnished(&self, rested: Snapshot) -> Snapshot {
            let (Some(furnishing), Some(current)) =
                (furnishing(self.scene.name), rested.current.as_ref())
            else {
                return rested;
            };

            Arc::clone(&self.player)
                .add_zone(
                    furnishing.other_zone.to_owned(),
                    OTHER_DEVICE,
                    String::new(),
                )
                .expect("a second zone");

            for (at_ms, name) in furnishing.bookmarks {
                let bookmark = self
                    .player
                    .catalog
                    .add_bookmark(current.id, *at_ms)
                    .expect("a bookmark kept")
                    .expect("the queued song is a document");

                if let Some(name) = name {
                    self.player
                        .rename_bookmark(bookmark.id, Some((*name).to_owned()))
                        .expect("a bookmark named");
                }
            }

            if let Some(speed) = furnishing.speed {
                self.player.set_speed(speed).expect("a speed");
            }
            if let Some((start, end)) = furnishing.looped {
                self.player.set_loop_start(Some(start)).expect("a start");
                if end.is_some() {
                    self.player.set_loop_end(end).expect("an end");
                }
            }

            let looped = furnishing
                .looped
                .map(|(start_ms, end_ms)| LoopedPassage { start_ms, end_ms });
            let speed = furnishing.speed.unwrap_or(rested.speed);

            self.settled(|snapshot| {
                snapshot.looped == looped
                    && snapshot.speed_heard == speed
                    && snapshot.signal_path.as_ref().is_some_and(|path| {
                        furnishing.speed.is_none() || path.stages.contains(&SignalStage::Speed)
                    })
            })
        }
    }

    fn zone_exported(zone: &PlayerZone) -> Value {
        json!({
            "id": zone.id,
            "name": zone.name,
            "route": zone.route,
            "device": zone.device,
            "shown": zone.shown,
            "volume": zone.volume,
            "transport": format!("{:?}", zone.transport),
            "playing": zone.playing,
            "renderer": zone.renderer,
            "rendererName": zone.renderer_name,
        })
    }

    fn speed_exported(snapshot: &Snapshot) -> Value {
        json!({
            "speed": snapshot.speed,
            "pitchFollowsSpeed": snapshot.pitch_follows_speed,
            "speedHeard": snapshot.speed_heard,
            "speedHeld": snapshot.speed_held.map(|hold| format!("{hold:?}")),
            "steps": speed_steps(),
        })
    }

    fn bookmark_exported(bookmark: &Bookmark) -> Value {
        json!({
            "id": bookmark.id,
            "track": bookmark.track,
            "atMs": bookmark.at_ms,
            "name": bookmark.name,
        })
    }

    fn looped_exported(looped: LoopedPassage) -> Value {
        json!({
            "startMs": looped.start_ms,
            "endMs": looped.end_ms,
        })
    }

    fn signal_path_exported(path: &SignalPath) -> Value {
        json!({
            "source": {
                "codec": path.source.codec,
                "lossless": path.source.lossless,
                "rate": path.source.rate,
                "bits": path.source.bits,
                "channels": path.source.channels,
            },
            "stages": path
                .stages
                .iter()
                .map(|stage| format!("{stage:?}"))
                .collect::<Vec<_>>(),
            "foldedThrough": path.folded_through,
            "mode": format!("{:?}", path.mode),
            "route": {
                "kind": path.route.kind.map(|kind| format!("{kind:?}")),
                "name": path.route.name,
                "format": {
                    "rate": path.route.format.rate,
                    "bits": path.route.format.bits,
                    "float": path.route.format.float,
                    "channels": path.route.format.channels,
                },
                "path": path.route.path.map(|way| format!("{way:?}")),
            },
        })
    }

    fn listened_up_to_the_lab_day(name: SceneName, player: &MobilePlayer, albums: &[AlbumHit]) {
        if !matches!(
            name,
            SceneName::HebrewRtl | SceneName::LongTitles | SceneName::HugeLibrary
        ) {
            return;
        }

        let shelved: Vec<Vec<Track>> = albums
            .iter()
            .take(JUMP_BACK_ALBUMS_KEPT)
            .map(|album| {
                player
                    .album_tracks(album.key.clone())
                    .expect("the album tracks")
            })
            .collect();
        let songs: Vec<&Track> = (0..SONGS_HEARD_OF_AN_ALBUM)
            .flat_map(|at| shelved.iter().filter_map(move |album| album.get(at)))
            .collect();
        let moments = (0u64..)
            .zip(LISTENS_ON_EACH_DAY_BACK)
            .flat_map(|(days_back, listens)| {
                (1..=listens).map(move |hours_back| {
                    LAB_MOMENT_SECONDS - days_back * DAY_SECONDS - hours_back * HOUR_SECONDS
                })
            });

        for (began, song) in moments.zip(songs.into_iter().cycle()) {
            heard_here(
                player,
                song.id.cast_signed(),
                began.cast_signed(),
                song.duration_ms.cast_signed(),
            );
        }
    }

    fn mix_exported(list: &SuggestedList) -> Value {
        json!({
            "id": list.id,
            "name": list.name,
            "detail": list.detail,
            "reason": format!("{:?}", list.reason),
            "shelf": format!("{:?}", list.shelf),
            "shelfName": list.shelf_name,
            "search": {
                "text": list.search.text,
                "order": format!("{:?}", list.search.order),
                "descending": list.search.descending,
                "rows": list.search.rows,
                "keptOrder": list.search.kept_order,
            },
            "songs": list.songs,
            "durationMs": list.duration_ms,
            "covers": list.covers,
            "accents": {
                "from": format!("{:?}", list.accents.from),
                "to": format!("{:?}", list.accents.to),
            },
        })
    }

    fn listened_day_exported(day: &ListenedOnDay) -> Value {
        json!({
            "starts": day.starts,
            "plays": day.plays,
            "listenedMs": day.listened_ms,
        })
    }

    struct JumpBackAlbum {
        key: String,
        title: String,
        artist: String,
        cover: u64,
    }

    fn jump_back_albums(heard: &[Track]) -> Vec<JumpBackAlbum> {
        let mut seen = BTreeSet::new();
        let mut tiles = Vec::new();

        for song in heard {
            if tiles.len() >= JUMP_BACK_ALBUMS_KEPT {
                break;
            }
            if song.album.is_empty() {
                continue;
            }

            let Some(key) = album_key(
                song.album.clone(),
                song.artist.clone(),
                song.album_artist.clone(),
            ) else {
                continue;
            };

            if !seen.insert(key.clone()) {
                continue;
            }

            let artist = if song.album_artist.is_empty() {
                song.artist.clone()
            } else {
                song.album_artist.clone()
            };

            tiles.push(JumpBackAlbum {
                key,
                title: song.album.clone(),
                artist,
                cover: song.id,
            });
        }
        tiles
    }

    const fn search_query(name: SceneName) -> Option<&'static str> {
        match name {
            SceneName::Empty => None,
            SceneName::HugeLibrary => Some("Mira Okafor"),
            SceneName::LongTitles => Some("Mira"),
            SceneName::HebrewRtl => Some("אור"),
            SceneName::PlayingWithLyrics
            | SceneName::Offline
            | SceneName::Errors
            | SceneName::PartyGuest => Some("Lanterns"),
        }
    }

    fn offered_completions(completions: &[String], query: &str) -> Vec<String> {
        let typed = folded_text(query.to_owned());
        let mut seen = BTreeSet::new();
        let mut offered = Vec::new();

        for completion in completions {
            let folded = folded_text(completion.clone());

            if folded == typed || !folded.starts_with(&typed) {
                continue;
            }
            if seen.insert(completion.clone()) {
                offered.push(completion.clone());
                if offered.len() >= COMPLETIONS_SHOWN {
                    break;
                }
            }
        }
        offered
    }

    fn search_lit(query: &str, found: &LibrarySearch) -> Vec<Value> {
        let mut asked: BTreeSet<(u8, String)> = BTreeSet::new();

        let mut ask = |column: SearchColumn, text: &str| {
            if !text.trim().is_empty() {
                let order = match column {
                    SearchColumn::Title => 0,
                    SearchColumn::Artist => 1,
                    SearchColumn::Album => 2,
                    SearchColumn::Genre => 3,
                    SearchColumn::Lyrics => 4,
                };

                asked.insert((order, text.to_owned()));
            }
        };

        for track in &found.tracks {
            ask(SearchColumn::Title, &track.title);
            ask(SearchColumn::Artist, &track.artist);
            ask(SearchColumn::Album, &track.album);
        }
        for album in &found.albums {
            ask(SearchColumn::Album, &album.title);
            ask(SearchColumn::Artist, &album.artist);
        }
        for artist in &found.artists {
            ask(SearchColumn::Artist, &artist.name);
        }

        let mut lit = Vec::new();

        for (order, text) in asked {
            let column = match order {
                0 => SearchColumn::Title,
                1 => SearchColumn::Artist,
                2 => SearchColumn::Album,
                3 => SearchColumn::Genre,
                _ => SearchColumn::Lyrics,
            };
            let ranges = highlights(query.to_owned(), text.clone(), column);

            if !ranges.is_empty() {
                lit.push(json!({
                    "column": format!("{column:?}"),
                    "text": text,
                    "ranges": ranges
                        .into_iter()
                        .map(|range| json!({ "start": range.start, "end": range.end }))
                        .collect::<Vec<_>>(),
                }));
            }
        }
        lit
    }

    fn search_exported(query: &str, found: &LibrarySearch) -> Value {
        json!({
            "query": query,
            "tracks": found.tracks.iter().map(track_exported).collect::<Vec<_>>(),
            "trackCount": found.track_count,
            "albums": found.albums.iter().map(album_exported).collect::<Vec<_>>(),
            "artists": found.artists.iter().map(artist_exported).collect::<Vec<_>>(),
            "reads": found.reads,
            "didYouMean": found.did_you_mean,
            "completions": offered_completions(&found.completions, query),
            "sung": found.sung.as_ref().map(|sung| json!({
                "query": sung.query,
                "songs": sung.songs,
            })),
            "lit": search_lit(query, found),
        })
    }

    fn pages_of_settings(player: &MobilePlayer) -> SettingsPagesRead {
        let detail = player
            .listening_detail(0, MOST_LISTENED_SHOWN, "UTC".to_owned(), 0)
            .expect("the listening detail");
        let statistics = player.statistics(0).expect("the statistics");
        let breakdown = player.library_breakdown().expect("the breakdown");
        let suggestions = player
            .suggested_lists_at(
                &Calendar::utc(),
                UNIX_EPOCH + Duration::from_secs(LAB_MOMENT_SECONDS),
            )
            .expect("the suggested lists");
        let largest = player
            .largest_songs(None, LARGEST_EXPORTED)
            .expect("the largest songs");

        SettingsPagesRead {
            statistics,
            detail,
            breakdown,
            suggestions,
            largest,
        }
    }

    struct SettingsPagesRead {
        statistics: LibraryStatistics,
        detail: ListeningDetail,
        breakdown: LibraryBreakdown,
        suggestions: Vec<SuggestedList>,
        largest: Vec<SizedSong>,
    }

    impl SettingsPagesRead {
        fn cover_ids(&self, library: &[Track]) -> Vec<u64> {
            let albums = self.detail.albums.iter().filter_map(|heard| {
                library
                    .iter()
                    .find(|track| track.album == heard.name && track.artist == heard.by)
                    .or_else(|| library.iter().find(|track| track.album == heard.name))
                    .map(|track| track.id)
            });
            let artists = self.detail.artists.iter().filter_map(|heard| {
                library
                    .iter()
                    .find(|track| track.artist == heard.name)
                    .map(|track| track.id)
            });

            self.statistics
                .top_tracks
                .iter()
                .map(|track| track.id)
                .chain(albums)
                .chain(artists)
                .chain(
                    self.suggestions
                        .iter()
                        .flat_map(|list| list.covers.iter().copied()),
                )
                .chain(self.largest.iter().map(|sized| sized.track.id))
                .collect()
        }

        fn statistics_exported(&self) -> Value {
            json!({
                "totals": {
                    "songs": self.statistics.songs,
                    "albums": self.statistics.albums,
                    "artists": self.statistics.artists,
                    "durationMs": self.statistics.duration_ms,
                    "plays": self.statistics.plays,
                    "listenedMs": self.statistics.listened_ms,
                    "topTracks": self.statistics.top_tracks.iter().map(track_exported).collect::<Vec<_>>(),
                },
                "detail": {
                    "albums": self.detail.albums.iter().map(listened_to_exported).collect::<Vec<_>>(),
                    "artists": self.detail.artists.iter().map(listened_to_exported).collect::<Vec<_>>(),
                    "days": self.detail.days.iter().map(listened_day_exported).collect::<Vec<_>>(),
                    "songsHeard": self.detail.songs_heard,
                    "firstHeard": self.detail.first_heard,
                },
                "breakdown": {
                    "formats": self.breakdown.formats.iter().map(share_exported).collect::<Vec<_>>(),
                    "rates": self.breakdown.rates.iter().map(share_exported).collect::<Vec<_>>(),
                    "genres": self.breakdown.genres.iter().map(share_exported).collect::<Vec<_>>(),
                    "decades": self.breakdown.decades.iter().map(share_exported).collect::<Vec<_>>(),
                },
            })
        }
    }

    fn listened_to_exported(heard: &ListenedTo) -> Value {
        json!({
            "key": heard.key,
            "name": heard.name,
            "by": heard.by,
            "plays": heard.plays,
            "listenedMs": heard.listened_ms,
        })
    }

    fn share_exported(share: &LibraryShare) -> Value {
        json!({
            "name": share.name,
            "songs": share.songs,
            "durationMs": share.duration_ms,
        })
    }

    fn sized_exported(sized: &SizedSong) -> Value {
        json!({
            "track": track_exported(&sized.track),
            "bytes": sized.bytes,
        })
    }

    fn wanted_saved_from(player: &MobilePlayer, library: &[Track]) -> Vec<WantedSong> {
        let Some(last) = library.last() else {
            return Vec::new();
        };
        let songs = library
            .iter()
            .take(WANTED_EXPORTED)
            .enumerate()
            .map(|(at, track)| SearchSong {
                recording: format!("lab-wanted-{at}"),
                title: track.title.clone(),
                artist: if at == 0 {
                    track.artist.clone()
                } else {
                    last.artist.clone()
                },
                album: track.album.clone(),
                duration_ms: Some(track.duration_ms),
                ..SearchSong::default()
            })
            .collect();

        player.save_wanted(songs).expect("the wants saved");
        player
            .wanted_songs(0, EXPORTED_PAGE)
            .expect("the wanted songs")
    }

    fn wanted_exported(wanted: &WantedSong) -> Value {
        json!({
            "id": wanted.id,
            "held": wanted.held,
            "song": {
                "recording": wanted.song.recording,
                "title": wanted.song.title,
                "artist": wanted.song.artist,
                "album": wanted.song.album,
                "durationMs": wanted.song.duration_ms,
            },
        })
    }

    fn sync_control_exported() -> Value {
        let offered = sync_control_offered();
        json!({
            "title": offered.title,
            "asked": offered.asked,
            "told": offered.told,
            "choices": offered
                .choices
                .iter()
                .map(|choice| json!({
                    "control": format!("{:?}", choice.control),
                    "label": choice.label,
                    "meaning": choice.meaning,
                }))
                .collect::<Vec<_>>(),
        })
    }

    fn exported(name: SceneName) -> Value {
        let stage = staged_for_a_test(name);
        let library = stage.library();
        let page: Vec<Track> = library
            .iter()
            .take(EXPORTED_PAGE as usize)
            .cloned()
            .collect();
        let albums = stage
            .player
            .albums(CollectionOrder::Alphabetical)
            .expect("the albums");
        let albums_page: Vec<AlbumHit> = albums
            .iter()
            .take(EXPORTED_PAGE as usize)
            .cloned()
            .collect();
        let artists = stage
            .player
            .artists(CollectionOrder::Alphabetical)
            .expect("the artists");
        let artists_page: Vec<ArtistHit> = artists
            .iter()
            .take(EXPORTED_PAGE as usize)
            .cloned()
            .collect();
        let playlists = stage.player.playlists().expect("the playlists");
        let favourites = library.iter().filter(|track| track.favourite).count();

        listened_up_to_the_lab_day(name, &stage.player, &albums);

        let heard_lately = stage
            .player
            .filtered_tracks(
                TrackFilter {
                    played: true,
                    order: TrackOrder::Played,
                    descending: true,
                    ..TrackFilter::default()
                },
                0,
                JUMP_BACK_SONGS_READ,
            )
            .expect("the played tracks");
        let played = jump_back_albums(&heard_lately);
        let recent: Vec<AlbumHit> = stage
            .player
            .albums(CollectionOrder::Added)
            .expect("the recent albums")
            .into_iter()
            .take(HOME_SHELVED as usize)
            .collect();
        let mixes: Vec<SuggestedList> = stage
            .player
            .suggested_lists_at(
                &Calendar::utc(),
                UNIX_EPOCH + Duration::from_secs(LAB_MOMENT_SECONDS),
            )
            .expect("the suggested lists")
            .into_iter()
            .filter(|list| {
                matches!(
                    list.shelf,
                    SuggestionShelf::ForYou
                        | SuggestionShelf::Rediscover
                        | SuggestionShelf::Listening
                )
            })
            .take(HOME_SHELVED as usize)
            .collect();
        let statistics = stage.player.statistics(0).expect("the statistics");
        let detail = stage
            .player
            .listening_detail(0, HOME_SHELVED, "UTC".to_owned(), 0)
            .expect("the listening detail");

        let home_artists: Vec<(String, u64, Option<u64>)> = detail
            .artists
            .iter()
            .map(|artist| {
                let cover = stage
                    .player
                    .most_played_by(artist.name.clone(), 1)
                    .expect("the artist cover")
                    .first()
                    .map(|track| track.id);
                (artist.name.clone(), artist.plays, cover)
            })
            .collect();
        let searched = search_query(name).map(|query| {
            let found = stage
                .player
                .search_library(query.to_owned(), EXPORTED_PAGE)
                .expect("the search results");
            (query, found)
        });
        let queued = stage.player.queue().expect("the queue");

        let pages = collection_pages(name, &stage.player, &albums, &artists, &queued);
        let rested = stage.at_rest();
        let failure = rested.failure.clone();
        let heard = stage.furnished(rested);
        let zones = stage.player.zones();

        let bookmarks = heard
            .current
            .as_ref()
            .map(|track| stage.player.bookmarks_of(track.id).expect("the bookmarks"))
            .unwrap_or_default();
        let settings_pages = pages_of_settings(&stage.player);
        let wanted = wanted_saved_from(&stage.player, &library);
        let mut covers: Vec<String> = Vec::new();
        let mut covered = Map::new();

        let cover_ids = page
            .iter()
            .chain(&queued)
            .map(|track| track.id)
            .chain(albums_page.iter().map(|album| album.artwork_track))
            .chain(artists_page.iter().map(|artist| artist.artwork_track))
            .chain(
                playlists
                    .iter()
                    .flat_map(|playlist| playlist.covers.iter().copied()),
            )
            .chain(played.iter().map(|tile| tile.cover))
            .chain(recent.iter().map(|album| album.artwork_track))
            .chain(mixes.iter().flat_map(|mix| mix.covers.iter().copied()))
            .chain(home_artists.iter().filter_map(|(_, _, cover)| *cover))
            .chain(searched.iter().flat_map(|(_, found)| {
                found
                    .tracks
                    .iter()
                    .map(|track| track.id)
                    .chain(found.albums.iter().map(|album| album.artwork_track))
                    .chain(found.artists.iter().map(|artist| artist.artwork_track))
            }))
            .chain(pages.iter().flat_map(CollectionPages::cover_ids))
            .chain(settings_pages.cover_ids(&library));

        for id in cover_ids {
            let key = id.to_string();

            if id == 0 || covered.contains_key(&key) {
                continue;
            }

            let Some(picture) = stage.player.artwork(id).expect("the artwork read") else {
                continue;
            };
            let encoded = STANDARD.encode(picture);
            let at = covers
                .iter()
                .position(|cover| *cover == encoded)
                .unwrap_or_else(|| {
                    covers.push(encoded);
                    covers.len() - 1
                });

            covered.insert(key, json!(at));
        }

        json!({
            "scene": name.as_str(),
            "language": stage.scene.language.tag(),
            "rightToLeft": stage.scene.language.is_right_to_left(),
            "online": stage.scene.online.is_on(),
            "songs": library.len(),
            "favourites": favourites,
            "library": page.iter().map(track_exported).collect::<Vec<_>>(),
            "albumCount": albums.len(),
            "albums": albums_page.iter().map(album_exported).collect::<Vec<_>>(),
            "artistCount": artists.len(),
            "artists": artists_page.iter().map(artist_exported).collect::<Vec<_>>(),
            "playlists": playlists.iter().map(playlist_exported).collect::<Vec<_>>(),
            "statistics": settings_pages.statistics_exported(),
            "suggestions": settings_pages.suggestions.iter().map(mix_exported).collect::<Vec<_>>(),
            "largest": settings_pages.largest.iter().map(sized_exported).collect::<Vec<_>>(),
            "wanted": wanted.iter().map(wanted_exported).collect::<Vec<_>>(),
            "collectionPages": pages.as_ref().map(CollectionPages::exported),
            "home": {
                "played": played
                    .iter()
                    .map(|tile| json!({
                        "key": tile.key,
                        "title": tile.title,
                        "artist": tile.artist,
                        "cover": tile.cover,
                    }))
                    .collect::<Vec<_>>(),
                "recent": recent.iter().map(album_exported).collect::<Vec<_>>(),
                "mixes": mixes.iter().map(mix_exported).collect::<Vec<_>>(),
                "artists": home_artists
                    .iter()
                    .map(|(name, plays, cover)| json!({
                        "name": name,
                        "plays": plays,
                        "cover": cover,
                    }))
                    .collect::<Vec<_>>(),
                "heard": {
                    "days": detail.days.iter().map(listened_day_exported).collect::<Vec<_>>(),
                    "firstHeard": detail.first_heard,
                    "plays": statistics.plays,
                    "listenedMs": statistics.listened_ms,
                    "songsHeard": detail.songs_heard,
                    "songs": statistics.songs,
                },
                "day": LAB_DAY,
            },
            "search": searched
                .as_ref()
                .map(|(query, found)| search_exported(query, found)),
            "queue": stage.scene.queue.as_ref().map(|queue| json!({
                "tracks": queued.iter().map(track_exported).collect::<Vec<_>>(),
                "row": queue.row,
                "positionMs": u64::try_from(queue.at.as_millis()).expect("a moment"),
                "playing": queue.playing,
            })),
            "failure": failure,
            "lyrics": stage.sheet().as_ref().map(sheet_exported),
            "party": stage.player.party_shown().as_ref().map(party_exported),
            "zones": zones.iter().map(zone_exported).collect::<Vec<_>>(),
            "speed": speed_exported(&heard),
            "looped": heard.looped.map(looped_exported),
            "bookmarks": bookmarks.iter().map(bookmark_exported).collect::<Vec<_>>(),
            "signalPath": heard.signal_path.as_ref().map(signal_path_exported),
            "covers": covers,
            "coverOf": covered,
            "preferences": preferences_exported(&stage.player.playback_preferences()),
            "equaliser": equaliser_exported(),
            "measurementOffers": measurement_offers_exported(),
            "speakerLimits": speaker_limits_exported(),
            "listeningTest": listening_test_exported(stage.player.playback_preferences()),
            "syncControl": sync_control_exported(),
        })
    }

    fn keyed_in_order(value: Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut entries: Vec<(String, Value)> = map.into_iter().collect();

                entries.sort_by(|(one, _), (other, _)| one.cmp(other));
                Value::Object(
                    entries
                        .into_iter()
                        .map(|(key, value)| (key, keyed_in_order(value)))
                        .collect(),
                )
            }
            Value::Array(values) => Value::Array(values.into_iter().map(keyed_in_order).collect()),
            other => other,
        }
    }

    fn written(value: Value) -> String {
        let mut text =
            serde_json::to_string_pretty(&keyed_in_order(value)).expect("the scene as JSON");

        text.push('\n');
        text
    }

    fn export_of(name: SceneName) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(EXPORTED_TO)
            .join(format!("{name}.json"))
    }

    #[test]
    fn an_export_is_written_with_its_keys_in_order_whatever_order_they_were_put_in() {
        let mut inner = Map::new();
        let mut outer = Map::new();

        inner.insert("later".to_owned(), json!(1));
        inner.insert("earlier".to_owned(), json!(2));
        outer.insert("songs".to_owned(), json!([Value::Object(inner)]));
        outer.insert("covers".to_owned(), json!([]));

        assert_eq!(
            written(Value::Object(outer)),
            "{\n  \"covers\": [],\n  \"songs\": [\n    {\n      \"earlier\": 2,\n      \"later\": 1\n    }\n  ]\n}\n"
        );
    }

    #[test]
    fn serde_json_keeps_keys_in_the_order_they_were_put_in_in_every_build() {
        let mut map = Map::new();

        map.insert("later".to_owned(), json!(1));
        map.insert("earlier".to_owned(), json!(2));

        let keys: Vec<&str> = map.keys().map(String::as_str).collect();

        assert_eq!(keys, ["later", "earlier"]);
    }

    #[test]
    fn the_scenes_exported_for_the_android_previews_are_what_the_scenes_load_to() {
        let writing = env::var(EXPORT_WRITTEN_WHEN).is_ok_and(|asked| asked == WRITTEN);
        let mut stale = Vec::new();

        for name in SceneName::ALL {
            let text = written(exported(name));
            let path = export_of(name);

            if writing {
                fs::create_dir_all(path.parent().expect("the export folder"))
                    .expect("the export folder made");
                fs::write(&path, &text).expect("the export written");
            } else {
                let committed = fs::read_to_string(&path).unwrap_or_default();

                if committed != text {
                    stale.push(Stale::between(&path, &committed, &text));
                }
            }
        }

        assert!(
            stale.is_empty(),
            "stale exports, written again by {EXPORT_WRITTEN_WHEN}={WRITTEN}:\n{}",
            stale
                .iter()
                .map(Stale::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    struct Stale {
        path: PathBuf,
        line: usize,
        committed: String,
        loaded: String,
    }

    impl Stale {
        fn between(path: &Path, committed: &str, loaded: &str) -> Self {
            let mut committed_lines = committed.lines();
            let mut loaded_lines = loaded.lines();
            let mut line = 1;

            loop {
                let (was, now) = (committed_lines.next(), loaded_lines.next());

                if was != now || (was.is_none() && now.is_none()) {
                    return Self {
                        path: path.to_owned(),
                        line,
                        committed: was.unwrap_or(ENDED).chars().take(SHOWN_OF_A_LINE).collect(),
                        loaded: now.unwrap_or(ENDED).chars().take(SHOWN_OF_A_LINE).collect(),
                    };
                }
                line += 1;
            }
        }
    }

    impl fmt::Display for Stale {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(
                f,
                "{} differs first at line {}: committed {:?}, loaded {:?}",
                self.path.display(),
                self.line,
                self.committed,
                self.loaded
            )
        }
    }
}
