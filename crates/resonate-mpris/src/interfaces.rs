use std::{collections::HashMap, mem, sync::Arc, time::Duration};

use ahash::AHashSet;
use parking_lot::Mutex;
use resonate_core::{FrameSpan, Frames, MediaLocation, Span, Speed, TrackId, Volume, ZoneId};
use resonate_engine::{
    ArtRead, Command, Placement, Player, PlayerState, QueueItem, QueueRows, StreamDigest,
    TrackState, unclaimed_id,
};
use zbus::{ObjectPath, OwnedObjectPath, OwnedVariant, Variant, fdo, interface};

use crate::{
    HandedOver, Heard, Host, Opened, Reloadable, Reloaded, Tunable, Tuned,
    art::Pictures,
    pacing::Nudge,
    service,
    track::{
        PlaybackStatus, Sleep, SleepMode, frames, loop_status, metadata, micros, playing_digest,
        repeat_mode, sleep_status, track_path,
    },
    tracklist::TrackList,
};

pub(crate) const OWN_INTERFACE: &str = "org.resonate.Player1";
const STANDS_STILL: f64 = 0.0;
const FILE_SCHEME: &str = "file";
const SETTLE: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(crate) struct Owed {
    rows: Mutex<AHashSet<TrackId>>,
}

impl Owed {
    pub(crate) fn note(&self, track: TrackId) {
        self.rows.lock().insert(track);
    }

    pub(crate) fn is_owing(&self) -> bool {
        !self.rows.lock().is_empty()
    }

    pub(crate) fn taken(&self) -> Vec<TrackId> {
        mem::take(&mut *self.rows.lock()).into_iter().collect()
    }

    pub(crate) fn owed_again(&self, rows: impl IntoIterator<Item = TrackId>) {
        self.rows.lock().extend(rows);
    }
}

pub(crate) enum RowArt {
    Settled(Option<String>),
    NotYet,
}

impl RowArt {
    pub(crate) fn uri(self) -> Option<String> {
        match self {
            Self::Settled(uri) => uri,
            Self::NotYet => None,
        }
    }
}

pub(crate) struct Shared {
    pub(crate) player: Arc<Player>,
    pub(crate) host: Arc<dyn Host>,
    pub(crate) pictures: Pictures,
    pub(crate) owed: Owed,
    pub(crate) nudge: Nudge,
}

impl Shared {
    pub(crate) fn located(&self, uri: &str) -> fdo::Result<(MediaLocation, Option<FrameSpan>)> {
        let refused =
            || fdo::Error::NotSupported("that URI names no source this build can open".to_owned());
        let (location, span) = MediaLocation::from_uri_within(uri).ok_or_else(refused)?;

        if !self.host.sources().contains(location.source()) {
            return Err(refused());
        }
        Ok((location, span))
    }

    pub(crate) fn art(
        &self,
        state: &PlayerState,
        digest: Option<&Arc<StreamDigest>>,
    ) -> Option<String> {
        let current = state.current?;
        let digest = playing_digest(state, digest)?;
        let art = self.player.art(&digest.location)?;

        self.pictures.uri(current.id, &art)
    }

    pub(crate) fn row_art(
        &self,
        item: &QueueItem,
        state: &PlayerState,
        playing: Option<&String>,
    ) -> RowArt {
        if state.current.is_some_and(|current| current.id == item.id) {
            return RowArt::Settled(playing.cloned());
        }
        match self.player.art_read(&item.location) {
            ArtRead::Answered(art) => RowArt::Settled(self.pictures.queued_uri(item.id, &art)),
            ArtRead::Nothing | ArtRead::Failed => RowArt::Settled(None),
            ArtRead::NotYet => RowArt::NotYet,
        }
    }

    pub(crate) fn heard(&self, state: &PlayerState, queue: &QueueRows) -> Option<Heard> {
        let current = state.current?;
        let playing = queue.iter().find(|item| item.id == current.id)?;

        self.host.heard(&playing.location, playing.span)
    }

    pub(crate) fn settle(&self, command: Command) -> fdo::Result<()> {
        let kind = command.kind();
        let landing = self.player.settle(command).map_err(|error| {
            tracing::warn!(%error, "a command from the session bus did not reach the engine");
            fdo::Error::Failed("the engine is not accepting commands".to_owned())
        })?;

        if let Err(error) = landing.wait_for(SETTLE) {
            tracing::debug!(%error, ?kind, "the engine has not applied a command from the bus yet");
        }

        self.nudge.nudge();
        Ok(())
    }
}

pub(crate) struct Root {
    pub(crate) shared: Arc<Shared>,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        self.shared.host.raise();
    }

    fn quit(&self) {
        self.shared.host.quit();
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        self.shared.host.can_quit()
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        self.shared.host.can_raise()
    }

    #[zbus(property)]
    const fn has_track_list(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn identity(&self) -> String {
        self.shared.host.identity()
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        self.shared.host.desktop_entry().unwrap_or_default()
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        self.shared
            .host
            .sources()
            .iter()
            .map(|source| {
                if source.is_local() {
                    FILE_SCHEME.to_owned()
                } else {
                    source.to_string()
                }
            })
            .collect()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        self.shared.host.mime_types()
    }
}

pub(crate) struct PlayerInterface {
    pub(crate) shared: Arc<Shared>,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerInterface {
    pub(crate) fn next(&self) -> fdo::Result<()> {
        if !service::can_go_next(&self.shared.player.state()) {
            return Ok(());
        }
        self.shared.settle(Command::Next)
    }

    pub(crate) fn previous(&self) -> fdo::Result<()> {
        if !service::can_go_previous(&self.shared.player.state()) {
            return Ok(());
        }
        self.shared.settle(Command::Previous)
    }

    pub(crate) fn pause(&self) -> fdo::Result<()> {
        self.shared.settle(Command::Pause)
    }

    pub(crate) fn play_pause(&self) -> fdo::Result<()> {
        self.shared.settle(Command::TogglePlayPause)
    }

    pub(crate) fn stop(&self) -> fdo::Result<()> {
        self.shared.settle(Command::Stop)
    }

    pub(crate) fn play(&self) -> fdo::Result<()> {
        self.shared.settle(Command::Play)
    }

    pub(crate) fn seek(&self, offset: i64) -> fdo::Result<()> {
        let Some(current) = self.shared.player.state().current else {
            return Ok(());
        };

        if !self.can_seek() {
            return Ok(());
        }

        let delta = micros_to_frames_signed(offset, current.source.rate.hz());

        if reaches_past_the_end(&current, delta) {
            return self.shared.settle(Command::Next);
        }
        self.shared.settle(Command::SeekBy(delta))
    }

    pub(crate) fn set_position(&self, track_id: ObjectPath<'_>, position: i64) -> fdo::Result<()> {
        let state = self.shared.player.state();
        let Some(current) = state.current else {
            return Ok(());
        };

        if track_id.as_str() != track_path(current.id).as_str() || !self.can_seek() {
            return Ok(());
        }

        let Ok(position) = u64::try_from(position) else {
            return Ok(());
        };
        let wanted = frames(position, current.source.rate.hz());

        if current.duration.is_some_and(|duration| wanted > duration) {
            return Ok(());
        }
        self.shared.settle(Command::Seek(wanted))
    }

    fn open_uri(&self, uri: &str) -> fdo::Result<()> {
        if self.shared.host.invited(uri) {
            return Ok(());
        }

        let (location, span) = self.shared.located(uri)?;
        match self.shared.host.open(&location, span) {
            Opened::Accepted => Ok(()),
            Opened::Refused => Err(fdo::Error::NotSupported(
                "this front end does not open files from the bus".to_owned(),
            )),
        }
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        PlaybackStatus::from(self.shared.player.state().playback)
            .as_str()
            .to_owned()
    }

    #[zbus(property)]
    fn loop_status(&self) -> String {
        loop_status(self.shared.player.state().repeat).to_owned()
    }

    #[zbus(property)]
    pub(crate) fn set_loop_status(&self, status: &str) -> fdo::Result<()> {
        let Some(repeat) = repeat_mode(status) else {
            return Err(fdo::Error::InvalidArgs(
                "LoopStatus is one of None, Track or Playlist".to_owned(),
            ));
        };
        self.shared.settle(Command::SetRepeat(repeat))
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.shared.player.state().speed.heard.rate()
    }

    #[zbus(property)]
    fn set_rate(&self, rate: f64) -> fdo::Result<()> {
        if (rate - STANDS_STILL).abs() < f64::EPSILON {
            return self.shared.settle(Command::Pause);
        }

        let Some(speed) = Speed::from_rate(rate) else {
            return Err(fdo::Error::InvalidArgs(
                "Rate is 0 or between MinimumRate and MaximumRate".to_owned(),
            ));
        };
        self.shared.settle(Command::SetSpeed(speed))
    }

    #[zbus(property)]
    pub(crate) fn shuffle(&self) -> bool {
        self.shared.player.state().shuffle
    }

    #[zbus(property)]
    pub(crate) fn set_shuffle(&self, shuffle: bool) -> fdo::Result<()> {
        self.shared.settle(Command::SetShuffle(shuffle))
    }

    #[zbus(property)]
    pub(crate) fn metadata(&self) -> HashMap<String, OwnedVariant> {
        let state = self.shared.player.state();
        let digest = self.shared.player.digest();

        let art = self.shared.art(&state, digest.as_ref());
        let heard = self.shared.heard(&state, &self.shared.player.queue());

        metadata(&state, digest.as_ref(), art, heard)
    }

    #[zbus(property)]
    pub(crate) fn volume(&self) -> f64 {
        f64::from(self.shared.player.state().volume.get())
    }

    #[zbus(property)]
    pub(crate) fn set_volume(&self, volume: f64) -> fdo::Result<()> {
        let Ok(volume) = Volume::new(volume.clamp(0.0, 1.0) as f32) else {
            return Err(fdo::Error::InvalidArgs(
                "Volume is a fraction between 0 and 1".to_owned(),
            ));
        };
        self.shared.settle(Command::SetVolume(volume))
    }

    #[zbus(property(emits_changed_signal = "false"))]
    pub(crate) fn position(&self) -> i64 {
        let state = self.shared.player.state();
        state
            .current
            .map_or(0, |track| micros(track.position, track.source.rate.hz()))
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        Speed::SLOWEST.rate()
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        Speed::FASTEST.rate()
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        service::can_go_next(&self.shared.player.state())
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        service::can_go_previous(&self.shared.player.state())
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.shared.player.state().queue_len > 0
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.shared.player.state().current.is_some()
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        let state = self.shared.player.state();
        let Some(current) = state.current else {
            return false;
        };
        self.shared
            .player
            .digest()
            .is_some_and(|digest| digest.track == current.id && digest.info.is_seekable)
    }

    #[zbus(property)]
    const fn can_control(&self) -> bool {
        true
    }

    #[zbus(signal)]
    pub(crate) async fn seeked(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        position: i64,
    ) -> zbus::Result<()>;
}

impl PlayerInterface {
    pub(crate) fn as_registered(&self) -> HashMap<&'static str, Variant<'static>> {
        HashMap::from([
            ("Identity", Variant::from(self.shared.host.identity())),
            ("PlaybackStatus", Variant::from(self.playback_status())),
            ("LoopStatus", Variant::from(self.loop_status())),
            ("Shuffle", Variant::from(self.shuffle())),
            ("Position", Variant::from(self.position())),
            ("Metadata", Variant::from(self.metadata())),
            ("CanPlay", Variant::from(self.can_play())),
            ("CanPause", Variant::from(self.can_pause())),
            ("CanGoNext", Variant::from(self.can_go_next())),
            ("CanGoPrevious", Variant::from(self.can_go_previous())),
            ("CanControl", Variant::from(self.can_control())),
        ])
    }
}

pub(crate) struct OwnInterface {
    pub(crate) shared: Arc<Shared>,
}

#[interface(name = "org.resonate.Player1")]
impl OwnInterface {
    pub(crate) fn set_sleep(&self, mode: &str, seconds: u64) -> fdo::Result<()> {
        let Some(wanted) = SleepMode::read(mode) else {
            return Err(fdo::Error::InvalidArgs(format!(
                "{mode} is not one of {}",
                SleepMode::every_one()
            )));
        };
        self.shared
            .settle(Command::SleepUntil(wanted.until(seconds)))
    }

    pub(crate) fn add_tracks(
        &self,
        uris: Vec<String>,
        after_track: ObjectPath<'_>,
        play_the_first: bool,
    ) -> fdo::Result<()> {
        let queue = self.shared.player.queue();
        let at = TrackList::landing(&queue, &after_track)?;
        let mut items = Vec::with_capacity(uris.len());
        let mut refused = None;
        let mut invited = false;

        for uri in &uris {
            if self.shared.host.invited(uri) {
                invited = true;
                continue;
            }
            match self.shared.located(uri) {
                Ok((location, span)) => {
                    let id = self
                        .shared
                        .host
                        .held_as(&location, span)
                        .unwrap_or_else(|| unclaimed_id(queue.iter().map(Arc::as_ref)));

                    items.push(QueueItem { id, location, span });
                }

                Err(error) => {
                    tracing::warn!(%uri, %error, "a row asked to be queued was left out");
                    refused = Some(error);
                }
            }
        }

        if items.is_empty() {
            return match refused {
                Some(error) if !invited => Err(error),
                _ => Ok(()),
            };
        }

        self.shared.settle(Command::Insert {
            items,
            at: Placement::At(at),
            play: play_the_first,
        })
    }

    pub(crate) fn tune(&self, settings: Vec<(String, String)>) -> fdo::Result<()> {
        for (name, value) in &settings {
            let refused = || fdo::Error::InvalidArgs(format!("{name} cannot be set to {value}"));
            let setting = Tunable::named(name).ok_or_else(refused)?;

            if self.shared.host.tune(setting, value) == Tuned::Refused {
                return Err(refused());
            }
        }
        Ok(())
    }

    pub(crate) fn reload(&self, group: &str, settings: &str) -> fdo::Result<()> {
        let refused =
            || fdo::Error::InvalidArgs(format!("{group} cannot be reloaded from {settings}"));
        let group = Reloadable::named(group).ok_or_else(refused)?;
        match self.shared.host.reload(group, settings) {
            Reloaded::Applied => Ok(()),
            Reloaded::Refused => Err(refused()),
        }
    }

    pub(crate) fn hand_over(&self, zone: u32) -> fdo::Result<()> {
        let refused = || fdo::Error::InvalidArgs(format!("playback cannot move to zone {zone}"));
        let to = ZoneId::new(zone).ok_or_else(refused)?;
        match self.shared.host.hand_over(to) {
            HandedOver::Moving => Ok(()),
            HandedOver::Refused => Err(refused()),
        }
    }

    pub(crate) fn relocate(&self, moved: Vec<(String, String)>) -> fdo::Result<()> {
        let moved = moved
            .iter()
            .map(|(from, to)| Ok((moved_location(from)?, moved_location(to)?)))
            .collect::<fdo::Result<Vec<_>>>()?;

        if moved.is_empty() {
            return Ok(());
        }

        self.shared.settle(Command::Relocate(moved))
    }

    #[zbus(property)]
    pub(crate) fn sleep(&self) -> Sleep {
        sleep_status(self.shared.player.state().sleeping)
    }

    #[zbus(property(emits_changed_signal = "false"))]
    pub(crate) fn play_order(&self) -> Vec<OwnedObjectPath> {
        self.shared
            .player
            .queued()
            .rows
            .iter()
            .map(|item| track_path(item.id))
            .collect()
    }

    #[zbus(property)]
    pub(crate) fn zone(&self) -> String {
        self.shared.host.zone().as_str().to_owned()
    }

    #[zbus(property(emits_changed_signal = "false"))]
    pub(crate) fn device(&self) -> String {
        self.shared.host.device().unwrap_or_default()
    }

    #[zbus(property)]
    pub(crate) fn playing_next(&self) -> u32 {
        waiting_to_play(
            self.shared.player.queued().next,
            self.shared.player.state().queue_position,
        )
    }
}

fn moved_location(uri: &str) -> fdo::Result<MediaLocation> {
    MediaLocation::from_uri(uri)
        .ok_or_else(|| fdo::Error::InvalidArgs(format!("{uri} names no location")))
}

pub(crate) fn waiting_to_play(next: Option<Span>, playing: Option<usize>) -> u32 {
    let Some(next) = next else {
        return 0;
    };
    let waiting = playing.map_or(next.rows(), |at| {
        next.last().saturating_sub(at).min(next.rows())
    });
    u32::try_from(waiting).unwrap_or(u32::MAX)
}

fn micros_to_frames_signed(offset: i64, rate: u32) -> i64 {
    let magnitude = frames(offset.unsigned_abs(), rate).get();
    let magnitude = i64::try_from(magnitude).unwrap_or(i64::MAX);
    if offset < 0 { -magnitude } else { magnitude }
}

fn reaches_past_the_end(current: &TrackState, delta: i64) -> bool {
    let Some(duration) = current.duration else {
        return false;
    };

    delta > 0
        && current
            .position
            .saturating_add(Frames(delta.unsigned_abs()))
            > duration
}
