use std::{
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, RecvTimeoutError};
use parking_lot::Mutex;
use resonate_core::ZoneId;
use resonate_engine::{Event, PlaybackState, QueueRows, Sight};

use crate::{
    Error, MobilePlayer, Result,
    foreign::{Callback, answered},
    zoning::Zoned,
};

const COUNTED_EVERY_WHILE_PLAYING: Duration = Duration::from_secs(2);

static TOLD_WHILE_PLAYING: AtomicBool = AtomicBool::new(false);

#[uniffi::export]
pub fn tell_while_playing(told: bool) {
    TOLD_WHILE_PLAYING.store(told, Ordering::Release);

    if told { Sight::Away } else { Sight::InSight }.set();
}

fn told_while_playing() -> bool {
    TOLD_WHILE_PLAYING.load(Ordering::Acquire)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct WatchPace {
    told: Option<Instant>,
}

impl WatchPace {
    const fn told(&mut self, at: Instant) {
        self.told = Some(at);
    }

    fn owes(&mut self, at: Instant, was_playing: bool, playing: bool, telling: bool) -> bool {
        let due = self
            .told
            .is_none_or(|told| at.saturating_duration_since(told) >= COUNTED_EVERY_WHILE_PLAYING);
        let owed = telling && if playing { due } else { was_playing };

        if owed {
            self.told(at);
        }
        owed
    }
}

#[uniffi::export(callback_interface)]
pub trait PlayerWatch: Send + Sync {
    fn moved(&self);
}

#[derive(Default)]
pub(crate) struct Watching {
    watch: Mutex<Option<Arc<dyn PlayerWatch>>>,
}

impl Watching {
    pub(crate) fn tell(&self) {
        let watch = self.watch.lock().clone();

        if let Some(watch) = watch {
            answered(Callback::PlayerMoved, || watch.moved());
        }
    }
}

const fn changes_what_is_shown(event: &Event) -> bool {
    matches!(
        event,
        Event::TrackStarted(_)
            | Event::TrackFinished(_)
            | Event::QueueFinished
            | Event::OutputChanged(_)
            | Event::Failed { .. }
            | Event::Waiting { .. }
            | Event::CommandFailed { .. }
    )
}

const fn needs_queue_rows(event: &Event) -> bool {
    matches!(event, Event::Failed { .. })
}

#[uniffi::export]
impl MobilePlayer {
    pub fn watch_player(&self, watch: Box<dyn PlayerWatch>) {
        *self.services.watching.watch.lock() = Some(Arc::from(watch));
    }
}

impl MobilePlayer {
    pub(crate) fn take_in(&self, zoned: &Zoned, events: Vec<Event>, rows: Option<&QueueRows>) {
        for event in events {
            if let Some(told) = crate::failure::waiting_told(&event) {
                *zoned.waiting.lock() = Some(told);
            } else if let Some(told) = self.failure_told(rows, event) {
                *zoned.failure.lock() = Some(told);
            }
        }
    }

    pub(crate) fn absorbed(
        &self,
        zone: ZoneId,
        first: Event,
        rest: &Receiver<Event>,
    ) -> Result<bool> {
        let mut events = vec![first];

        events.extend(rest.try_iter());

        let moved = events.iter().any(changes_what_is_shown);
        let zoned = self.playing.zoned(zone)?;
        let rows = events
            .iter()
            .any(needs_queue_rows)
            .then(|| {
                self.playing
                    .player_of(zone)
                    .map(|player| player.queued().rows)
            })
            .transpose()?;

        self.take_in(&zoned, events, rows.as_ref());

        if moved {
            self.services.watching.tell();
        }
        Ok(moved)
    }

    pub(crate) fn counted_now(&self, zone: ZoneId) -> Result<PlaybackState> {
        let player = self.playing.player_of(zone)?;
        let (state, rows) = (player.state(), player.queued().rows);

        self.count_listening(zone, &state, &rows)?;
        Ok(state.playback)
    }
}

pub(crate) fn keep(player: &Arc<MobilePlayer>, zone: ZoneId) {
    let Ok(events) = player
        .playing
        .player_of(zone)
        .map(|held| held.events().clone())
    else {
        return;
    };
    let player = Arc::downgrade(player);

    let started = thread::Builder::new()
        .name("resonate-watch".into())
        .spawn(move || watch(&player, zone, &events));

    if let Err(error) = started {
        tracing::warn!(%error, "listening could not be counted in the background");
    }
}

pub(crate) fn watch(player: &Weak<MobilePlayer>, zone: ZoneId, events: &Receiver<Event>) {
    let mut playing = player.upgrade().is_some_and(|held| {
        held.playing
            .player_of(zone)
            .is_ok_and(|engine| engine.state().playback == PlaybackState::Playing)
    });
    let mut failing = false;
    let mut pacing = WatchPace::default();

    loop {
        let arrived = if playing {
            events.recv_timeout(COUNTED_EVERY_WHILE_PLAYING)
        } else {
            events.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let woke = Instant::now();
        let Some(player) = player.upgrade() else {
            return;
        };

        let absorbed = match arrived {
            Ok(first) => player.absorbed(zone, first, events),
            Err(RecvTimeoutError::Timeout) => Ok(false),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let was_playing = playing;

        if absorbed.as_ref().is_ok_and(|told| *told) {
            pacing.told(woke);
        }

        match absorbed.and_then(|_| player.counted_now(zone)) {
            Ok(playback) => {
                if let Err(error) = player.follow_the_station(zone) {
                    tracing::debug!(%error, "a station could not be followed");
                }

                failing = false;
                playing = playback == PlaybackState::Playing;
            }

            Err(Error::Closed | Error::NoZone { .. }) => return,

            Err(error) => {
                if !failing {
                    tracing::warn!(%error, "a listen could not be counted");
                }

                failing = true;
            }
        }

        if pacing.owes(woke, was_playing, playing, told_while_playing()) {
            player.services.watching.tell();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use resonate_engine::Sight;

    use super::{COUNTED_EVERY_WHILE_PLAYING, WatchPace, tell_while_playing, told_while_playing};

    #[test]
    fn a_front_end_resting_its_own_clock_is_told_once_each_count_period_while_a_zone_plays() {
        let mut pacing = WatchPace::default();
        let began = Instant::now();
        let sooner = COUNTED_EVERY_WHILE_PLAYING - Duration::from_millis(1);

        assert!(pacing.owes(began, true, true, true));
        assert!(!pacing.owes(began + sooner, true, true, true));
        assert!(pacing.owes(began + COUNTED_EVERY_WHILE_PLAYING, true, true, true));
    }

    #[test]
    fn a_zone_that_stops_playing_tells_once_and_then_rests() {
        let mut pacing = WatchPace::default();
        let began = Instant::now();
        let soon = Duration::from_millis(10);

        assert!(pacing.owes(began, true, true, true));
        assert!(pacing.owes(began + soon, true, false, true));
        assert!(!pacing.owes(began + COUNTED_EVERY_WHILE_PLAYING * 3, false, false, true));
    }

    #[test]
    fn an_event_the_watch_was_told_of_counts_as_the_periods_tell() {
        let mut pacing = WatchPace::default();
        let began = Instant::now();

        pacing.told(began);

        assert!(!pacing.owes(began + Duration::from_millis(1), true, true, true));
        assert!(pacing.owes(began + COUNTED_EVERY_WHILE_PLAYING, true, true, true));
    }

    #[test]
    fn a_front_end_keeping_its_own_clock_is_told_nothing_while_a_zone_plays_or_stops() {
        let mut pacing = WatchPace::default();
        let began = Instant::now();

        assert!(!pacing.owes(began, true, true, false));
        assert!(!pacing.owes(began + COUNTED_EVERY_WHILE_PLAYING, true, false, false));
    }

    #[test]
    fn the_watch_tells_while_playing_only_from_when_a_front_end_asks_until_it_stops_asking() {
        assert!(!told_while_playing());

        tell_while_playing(true);

        assert!(told_while_playing());
        assert_eq!(Sight::now(), Sight::Away);

        tell_while_playing(false);

        assert!(!told_while_playing());
        assert_eq!(Sight::now(), Sight::InSight);
    }
}
