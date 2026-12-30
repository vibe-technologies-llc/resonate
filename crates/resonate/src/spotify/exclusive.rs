use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, Weak},
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use resonate_core::ZoneId;
use resonate_engine::{Command, PlaybackState, Zone, Zones, holds_its_device};
use resonate_spotify::{Key, soloist::Status};

use crate::providers;

const RELEASED_WITHIN: Duration = Duration::from_secs(1);
const WATCHED_EVERY: Duration = Duration::from_millis(100);
const LOOKED_AGAIN_AFTER: Duration = Duration::from_millis(10);
const PAUSED_BY_US_FOR: Duration = Duration::from_millis(300);

pub(super) trait Away: Send + Sync {
    fn sounding(&self) -> bool;

    fn pause(&self);
}

pub(super) struct SoloistAway {
    settings: Option<PathBuf>,
}

impl SoloistAway {
    pub(super) const fn over(settings: Option<PathBuf>) -> Self {
        Self { settings }
    }
}

impl Away for SoloistAway {
    fn sounding(&self) -> bool {
        providers::spotify_connection(self.settings.clone()).is_some_and(|(_, connect)| {
            matches!(connect.mirror().status, Status::Playing | Status::Buffering)
        })
    }

    fn pause(&self) {
        let Some((_, connect)) = providers::spotify_connection(self.settings.clone()) else {
            return;
        };

        if let Err(error) = connect.press(Key::Pause) {
            tracing::warn!(%error, "Spotify was not paused for a zone that began to play");
        }
    }
}

pub(super) struct Exclusive {
    zones: Weak<Zones>,
    away: Arc<dyn Away>,
    paused: Mutex<Vec<(ZoneId, Instant)>>,
}

fn means_to_sound_here(zone: &Zone) -> bool {
    let state = zone.player.state();

    matches!(
        state.playback,
        PlaybackState::Playing | PlaybackState::Buffering
    ) && state
        .output
        .is_some_and(|output| output.sink.is_on_this_machine())
}

fn holds_its_device_now(zone: &Zone) -> bool {
    zone.player
        .state()
        .output
        .is_some_and(|output| holds_its_device(&output, &zone.player.output_settings()))
}

impl Exclusive {
    pub(super) fn over(zones: &Arc<Zones>, away: Arc<dyn Away>) -> Arc<Self> {
        Arc::new(Self {
            zones: Arc::downgrade(zones),
            away,
            paused: Mutex::new(Vec::new()),
        })
    }

    pub(super) fn sounding_away(&self) -> bool {
        self.away.sounding()
    }

    pub(super) fn zones_paused(&self) {
        let Some(zones) = self.zones.upgrade() else {
            return;
        };

        let sounding: Vec<Zone> = zones
            .listed()
            .into_iter()
            .filter(means_to_sound_here)
            .collect();
        let holding: Vec<&Zone> = sounding
            .iter()
            .filter(|zone| holds_its_device_now(zone))
            .collect();

        let now = Instant::now();

        for zone in &sounding {
            self.paused.lock().push((zone.id, now));

            if let Err(error) = zones.send(zone.id, Command::Pause) {
                tracing::warn!(%error, zone = %zone.id, "a zone was not paused for Spotify");
            }
        }

        for zone in &holding {
            if let Err(error) = zones.send(zone.id, Command::Release) {
                tracing::warn!(%error, zone = %zone.id, "a zone did not let go of its device for Spotify");
            }
        }

        let deadline = Instant::now() + RELEASED_WITHIN;

        while holding
            .iter()
            .any(|zone| zone.player.state().output.is_some())
            && Instant::now() < deadline
        {
            thread::sleep(LOOKED_AGAIN_AFTER);
        }
    }

    fn zones_that_began(&self, sounding: &mut BTreeSet<ZoneId>) -> bool {
        let Some(zones) = self.zones.upgrade() else {
            return false;
        };

        let now: BTreeSet<ZoneId> = zones
            .listed()
            .iter()
            .filter(|zone| means_to_sound_here(zone))
            .map(|zone| zone.id)
            .collect();

        let ours: BTreeSet<ZoneId> = {
            let mut paused = self.paused.lock();

            paused.retain(|(_, at)| at.elapsed() < PAUSED_BY_US_FOR);
            paused.iter().map(|(id, _)| *id).collect()
        };
        let began = now.difference(sounding).any(|zone| !ours.contains(zone));

        *sounding = now;
        began
    }

    pub(super) fn watch(self: &Arc<Self>) {
        let watched = Arc::downgrade(self);
        let spawned = thread::Builder::new()
            .name("resonate-spotify-exclusive".to_owned())
            .spawn(move || {
                let mut sounding: BTreeSet<ZoneId> = BTreeSet::new();

                loop {
                    thread::sleep(WATCHED_EVERY);

                    let Some(this) = watched.upgrade() else {
                        return;
                    };
                    let began = this.zones_that_began(&mut sounding);

                    if began && this.away.sounding() {
                        this.away.pause();
                    }
                }
            });

        if let Err(error) = spawned {
            tracing::warn!(%error, "zones starting while Spotify plays are not watched");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    };

    use crossbeam_channel::{Receiver, Sender, unbounded};
    use resonate_core::{
        ChannelLayout, Frames, Gain, MediaLocation, SampleFormat, SampleRate, TrackId,
    };
    use resonate_engine::{
        AudioSource, Backend, EngineConfig, NodeName, Opener, Opening, Opens, Player, QueueItem,
        RENDERER_IDS_FROM, SinkChange, SinkFormats, SinkId, SinkInfo, SinkResult, SinkStream,
        StreamClock, StreamCommand, StreamRequest, Surveyor, Words, ZoneName,
    };

    use super::*;

    const RATE: u32 = 44_100;
    const SECONDS_A_SONG: u32 = 30;
    const BYTES_A_FRAME: u32 = 4;
    const PULLED_AT_ONCE: usize = 4_096;
    const PULLED_EVERY: Duration = Duration::from_millis(5);
    const SETTLES_WITHIN: Duration = Duration::from_secs(20);

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);

            let folder = env::temp_dir().join(format!(
                "resonate-exclusive-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));

            fs::create_dir_all(&folder).expect("a test folder");
            Self(folder)
        }

        fn song(&self, id: u64) -> QueueItem {
            let path = self.0.join(format!("song-{id}.wav"));

            fs::write(&path, silence()).expect("a song");
            QueueItem::whole(
                TrackId::new(id).expect("an id"),
                MediaLocation::local(&path),
            )
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
        into.extend_from_slice(id);
        into.extend_from_slice(&u32::try_from(payload.len()).expect("a chunk").to_le_bytes());
        into.extend_from_slice(payload);
    }

    fn silence() -> Vec<u8> {
        let bytes = RATE * SECONDS_A_SONG * BYTES_A_FRAME;
        let mut fmt = Vec::new();

        fmt.extend_from_slice(&1_u16.to_le_bytes());
        fmt.extend_from_slice(&2_u16.to_le_bytes());
        fmt.extend_from_slice(&RATE.to_le_bytes());
        fmt.extend_from_slice(&(RATE * BYTES_A_FRAME).to_le_bytes());
        fmt.extend_from_slice(&4_u16.to_le_bytes());
        fmt.extend_from_slice(&16_u16.to_le_bytes());

        let mut body = b"WAVE".to_vec();

        chunk(&mut body, b"fmt ", &fmt);
        chunk(&mut body, b"data", &vec![0; bytes as usize]);

        let mut file = b"RIFF".to_vec();

        file.extend_from_slice(&u32::try_from(body.len()).expect("a file").to_le_bytes());
        file.extend_from_slice(&body);
        file
    }

    fn speakers(id: SinkId) -> SinkInfo {
        let rate = SampleRate::new(RATE).expect("a rate");
        SinkInfo {
            id,
            name: NodeName::new("test.speakers"),
            aliases: Vec::new(),
            description: "Test speakers".to_owned(),
            is_default: true,
            is_hardware: true,
            port: None,
            profile: None,
            formats: vec![SinkFormats {
                format: SampleFormat::S16,
                words: Words::offered_for(SampleFormat::S16),
                rates: vec![rate],
                channels: vec![ChannelLayout::Stereo],
            }],
            allowed_rates: vec![rate],
            current_rate: Some(rate),
        }
    }

    struct Pulled {
        closes: Arc<AtomicUsize>,
        sink: SinkId,
    }

    impl Surveyor for Pulled {
        fn enumerate_sinks(&self, _: Duration) -> SinkResult<Vec<SinkInfo>> {
            Ok(vec![speakers(self.sink)])
        }
    }

    impl Opener for Pulled {
        fn open(
            &self,
            _: &StreamRequest,
            mut source: Box<dyn AudioSource>,
        ) -> SinkResult<SinkStream> {
            let (announces, incoming) = unbounded();
            let active = Arc::new(AtomicBool::new(false));
            let closed = Arc::new(AtomicBool::new(false));

            let (pulling, ending) = (Arc::clone(&active), Arc::clone(&closed));
            let closes = Arc::clone(&self.closes);

            thread::spawn(move || {
                let _announces = announces;
                let mut block = vec![0_u8; PULLED_AT_ONCE];

                while !ending.load(Ordering::Acquire) {
                    if pulling.load(Ordering::Acquire) {
                        source.fill(&mut block);
                    }

                    thread::sleep(PULLED_EVERY);
                }
            });

            Ok(SinkStream::new(
                incoming,
                Arc::new(StreamClock::behind_by(Frames(0))),
                Box::new(move |command| {
                    match command {
                        StreamCommand::SetActive(on) => active.store(on, Ordering::Release),

                        StreamCommand::Close => {
                            closes.fetch_add(1, Ordering::AcqRel);
                            closed.store(true, Ordering::Release);
                        }

                        StreamCommand::Drain => {}
                    }
                    Ok(())
                }),
            ))
        }
    }

    struct Sink {
        closes: Arc<AtomicUsize>,
        sink: SinkId,
        _announces: Sender<SinkChange>,
        changes: Receiver<SinkChange>,
    }

    impl Backend for Sink {
        fn subscribe_sinks(&self) -> Receiver<SinkChange> {
            self.changes.clone()
        }

        fn surveyor(&self) -> Arc<dyn Surveyor> {
            Arc::new(Pulled {
                closes: Arc::clone(&self.closes),
                sink: self.sink,
            })
        }

        fn opener(&self) -> Arc<dyn Opener> {
            Arc::new(Pulled {
                closes: Arc::clone(&self.closes),
                sink: self.sink,
            })
        }

        fn set_device_volume(&self, _: SinkId, _: Gain) -> SinkResult<()> {
            Ok(())
        }

        fn set_device_mute(&self, _: SinkId, _: bool) -> SinkResult<()> {
            Ok(())
        }

        fn shutdown(self: Box<Self>) -> SinkResult<()> {
            Ok(())
        }
    }

    struct NoOpening;

    impl Opens for NoOpening {
        fn open(&self, _: &Opening, _: &Player) -> resonate_engine::Result<Arc<Player>> {
            Err(resonate_engine::Error::NoZoneLeft)
        }
    }

    struct Soloist {
        sounding: AtomicBool,
        pauses: AtomicUsize,
    }

    impl Away for Soloist {
        fn sounding(&self) -> bool {
            self.sounding.load(Ordering::Acquire)
        }

        fn pause(&self) {
            self.pauses.fetch_add(1, Ordering::AcqRel);
            self.sounding.store(false, Ordering::Release);
        }
    }

    fn a_zone_over_a_pulled_sink(sink: SinkId) -> (Arc<Player>, Arc<AtomicUsize>) {
        let (announces, changes) = unbounded();
        let closes = Arc::new(AtomicUsize::new(0));

        let backend = Sink {
            closes: Arc::clone(&closes),
            sink,
            _announces: announces,
            changes,
        };

        (
            Arc::new(
                Player::with_backend(EngineConfig::default(), move |_| Ok(Box::new(backend)))
                    .expect("a player over the fake backend"),
            ),
            closes,
        )
    }

    struct Rig {
        _folder: Folder,
        player: Arc<Player>,
        zones: Arc<Zones>,
        closes: Arc<AtomicUsize>,
        soloist: Arc<Soloist>,
        exclusive: Arc<Exclusive>,
    }

    fn rig_with_a_zone_playing() -> Rig {
        rig_over(SinkId::new(1))
    }

    fn rig_over(sink: SinkId) -> Rig {
        let folder = Folder::new();
        let (player, closes) = a_zone_over_a_pulled_sink(sink);
        let zones = Zones::start(
            Arc::clone(&player),
            ZoneName::first_given_to(ZoneId::FIRST),
            Arc::new(NoOpening),
        );
        let soloist = Arc::new(Soloist {
            sounding: AtomicBool::new(false),
            pauses: AtomicUsize::new(0),
        });

        let exclusive = Exclusive::over(&zones, Arc::clone(&soloist) as Arc<dyn Away>);

        player
            .settle(Command::Load {
                items: vec![folder.song(1)],
                start_at: 0,
                autoplay: true,
            })
            .expect("the queue loaded");
        eventually("the zone playing", || {
            player.state().playback == PlaybackState::Playing && player.state().output.is_some()
        });
        Rig {
            _folder: folder,
            player,
            zones,
            closes,
            soloist,
            exclusive,
        }
    }

    fn eventually(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + SETTLES_WITHIN;

        while !done() {
            assert!(Instant::now() < deadline, "{what} never happened");

            thread::sleep(LOOKED_AGAIN_AFTER);
        }
    }

    #[test]
    fn playing_on_spotify_pauses_the_zone_sounding_and_a_zone_started_pauses_spotify() {
        let Rig {
            player,
            zones,
            soloist,
            exclusive,
            ..
        } = rig_with_a_zone_playing();

        exclusive.watch();
        eventually("the watcher to have seen the zone sound", || {
            thread::sleep(WATCHED_EVERY * 3);
            true
        });

        assert_eq!(soloist.pauses.load(Ordering::Acquire), 0);

        soloist.sounding.store(true, Ordering::Release);
        exclusive.zones_paused();
        eventually("the zone paused", || {
            player.state().playback == PlaybackState::Paused
        });
        thread::sleep(PAUSED_BY_US_FOR * 2);

        assert!(exclusive.sounding_away());
        assert_eq!(soloist.pauses.load(Ordering::Acquire), 0);

        zones
            .send(ZoneId::FIRST, Command::Play)
            .expect("the zone started again");
        eventually("Spotify paused", || {
            soloist.pauses.load(Ordering::Acquire) == 1
        });

        assert!(!exclusive.sounding_away());

        eventually("the zone to play on", || {
            player.state().playback == PlaybackState::Playing
        });
        thread::sleep(WATCHED_EVERY * 4);

        assert_eq!(soloist.pauses.load(Ordering::Acquire), 1);
    }

    #[test]
    fn a_zone_on_a_network_renderer_is_neither_paused_by_spotify_nor_pauses_it() {
        let Rig {
            player,
            zones,
            soloist,
            exclusive,
            ..
        } = rig_over(SinkId::new(RENDERER_IDS_FROM));

        exclusive.watch();
        thread::sleep(WATCHED_EVERY * 3);
        soloist.sounding.store(true, Ordering::Release);
        exclusive.zones_paused();
        thread::sleep(WATCHED_EVERY * 3);

        assert_eq!(player.state().playback, PlaybackState::Playing);

        zones
            .send(ZoneId::FIRST, Command::Pause)
            .expect("the zone paused");
        eventually("the zone paused", || {
            player.state().playback == PlaybackState::Paused
        });
        zones
            .send(ZoneId::FIRST, Command::Play)
            .expect("the zone started again");
        eventually("the zone to play on", || {
            player.state().playback == PlaybackState::Playing
        });
        thread::sleep(WATCHED_EVERY * 4);

        assert_eq!(soloist.pauses.load(Ordering::Acquire), 0);
        assert!(exclusive.sounding_away());
    }

    #[test]
    fn a_zone_holding_its_device_lets_go_of_it_well_within_the_wait() {
        let rig = rig_with_a_zone_playing();

        assert!(holds_its_device_now(&rig.zones.first()));

        let began = Instant::now();

        rig.exclusive.zones_paused();

        assert!(
            began.elapsed() < RELEASED_WITHIN / 2,
            "{:?}",
            began.elapsed()
        );
        assert!(rig.player.state().output.is_none());

        eventually("the stream closed", || {
            rig.closes.load(Ordering::Acquire) == 1
        });

        rig.zones
            .send(ZoneId::FIRST, Command::Play)
            .expect("play again");
        eventually("the zone to play from where it was left", || {
            let state = rig.player.state();

            state.playback == PlaybackState::Playing && state.output.is_some()
        });
    }

    #[test]
    fn a_zone_spotifys_play_just_paused_never_counts_as_a_zone_that_began() {
        let rig = rig_with_a_zone_playing();
        let mut sounding = BTreeSet::new();

        rig.soloist.sounding.store(true, Ordering::Release);
        rig.exclusive.zones_paused();

        assert!(!rig.exclusive.zones_that_began(&mut sounding));

        thread::sleep(WATCHED_EVERY);

        assert!(!rig.exclusive.zones_that_began(&mut sounding));
        assert!(!rig.exclusive.zones_that_began(&mut sounding));

        thread::sleep(PAUSED_BY_US_FOR * 2);
        rig.zones
            .send(ZoneId::FIRST, Command::Play)
            .expect("a zone started");
        eventually("the zone to sound", || {
            rig.exclusive.zones_that_began(&mut sounding)
        });
    }
}
