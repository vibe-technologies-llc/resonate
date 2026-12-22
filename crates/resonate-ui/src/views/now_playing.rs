use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::SharedString;
use resonate_core::{QueueStamp, StreamSpec, TrackId};
use resonate_engine::{PlaybackState, PlayerState};

use crate::{
    models::Picture,
    motion::Handover,
    views::{root::Magnified, sleeve::BarTint, transport::Playing},
};

pub(super) const COVER_HELD_FOR: Duration = Duration::from_millis(400);

pub(super) type Face = Option<(Picture, Magnified)>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Resolving {
    pub(super) track: TrackId,
    pub(super) row: Option<usize>,
    pub(super) queue: QueueStamp,
    pub(super) reads: u64,
    pub(super) catalog: u64,
    pub(super) tagged: bool,
}

impl Resolving {
    fn differs_only_in_the_catalog_from(self, now: Self) -> bool {
        Self {
            catalog: now.catalog,
            ..self
        } == now
    }
}

pub(super) enum Kept {
    Standing(Rc<Playing>),
    NamedAs(u64),
    Nothing,
}

struct Resolved {
    at: Resolving,
    named: Option<u64>,
    playing: Rc<Playing>,
}

struct ShownCover {
    art: Picture,
    magnified: Magnified,
    waiting_since: Option<Instant>,
}

#[derive(PartialEq)]
struct ShownSong {
    title: SharedString,
    artist: SharedString,
    album: Option<SharedString>,
}

impl ShownSong {
    fn of(playing: &Playing) -> Self {
        Self {
            title: playing.title.clone(),
            artist: playing.artist.clone(),
            album: playing.album.clone(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Signal {
    pub(super) source: Option<StreamSpec>,
}

pub(super) struct Handing<T> {
    pub(super) serial: u64,
    pub(super) leaving: Option<T>,
}

fn between_songs(state: &PlayerState) -> bool {
    state.current.is_none()
        && matches!(
            state.playback,
            PlaybackState::Buffering | PlaybackState::Paused
        )
}

#[derive(Default)]
pub(crate) struct NowPlaying {
    resolved: Option<Resolved>,
    shown_cover: Option<ShownCover>,
    song: Handover<ShownSong, (Rc<Playing>, bool)>,
    cover: Handover<Option<Magnified>, Face>,
    signal: Option<Signal>,
    pub(crate) tint: BarTint,
}

impl NowPlaying {
    pub(super) fn kept(&self, at: Resolving) -> Kept {
        match &self.resolved {
            Some(resolved) if resolved.at == at => Kept::Standing(Rc::clone(&resolved.playing)),
            Some(resolved) => resolved
                .named
                .filter(|_| resolved.at.differs_only_in_the_catalog_from(at))
                .map_or(Kept::Nothing, Kept::NamedAs),
            None => Kept::Nothing,
        }
    }

    pub(super) fn restamped(&mut self, at: Resolving) -> Option<Rc<Playing>> {
        let resolved = self.resolved.as_mut()?;

        resolved.at = at;
        Some(Rc::clone(&resolved.playing))
    }

    pub(super) fn resolved(&mut self, at: Resolving, named: Option<u64>, playing: Rc<Playing>) {
        self.resolved = Some(Resolved { at, named, playing });
    }

    pub(super) fn held_between_songs(&self, state: &PlayerState) -> Option<Rc<Playing>> {
        if !between_songs(state) {
            return None;
        }
        self.resolved.as_ref().map(|held| Rc::clone(&held.playing))
    }

    pub(super) fn held_or_let_go(&mut self, state: &PlayerState) -> Option<Rc<Playing>> {
        if between_songs(state) {
            return self.held_between_songs(state);
        }

        self.resolved = None;
        None
    }

    pub(super) fn held_signal(&mut self, state: &PlayerState, idle: bool) -> Option<Signal> {
        match state.current {
            Some(track) => {
                self.signal = Some(Signal {
                    source: Some(track.source),
                });
            }

            None if idle => self.signal = None,
            None => {}
        }

        self.signal
    }

    pub(super) fn hand_over_the_song(
        &mut self,
        playing: &Rc<Playing>,
        idle: bool,
        now: Instant,
    ) -> Handing<(Rc<Playing>, bool)> {
        self.song
            .show(ShownSong::of(playing), (Rc::clone(playing), idle), now);

        Handing {
            serial: self.song.serial(),
            leaving: self
                .song
                .leaving()
                .map(|leaving| (Rc::clone(&leaving.what.0), leaving.what.1)),
        }
    }

    pub(super) fn hand_over_the_cover(&mut self, drawn: Face, now: Instant) -> Handing<Face> {
        self.cover.show(
            drawn.as_ref().map(|(_, magnified)| magnified.clone()),
            drawn,
            now,
        );

        Handing {
            serial: self.cover.serial(),
            leaving: self.cover.leaving().map(|leaving| leaving.what.clone()),
        }
    }

    pub(super) fn held_through_a_change(&mut self, drawn: Face, expected: bool) -> Face {
        if let Some((art, magnified)) = drawn {
            self.shown_cover = Some(ShownCover {
                art: art.clone(),
                magnified: magnified.clone(),
                waiting_since: None,
            });
            return Some((art, magnified));
        }

        if !expected {
            self.shown_cover = None;
            return None;
        }

        let held = self.shown_cover.as_mut()?;
        let waiting_since = *held.waiting_since.get_or_insert_with(Instant::now);

        if waiting_since.elapsed() < COVER_HELD_FOR {
            return Some((held.art.clone(), held.magnified.clone()));
        }

        self.shown_cover = None;
        None
    }

    pub(super) fn cover_shown(&self) -> Option<&Picture> {
        self.cover
            .shown()
            .and_then(Option::as_ref)
            .map(|(art, _)| art)
    }

    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn is_handing_over(&self) -> bool {
        self.song.leaving().is_some()
            || self.cover.leaving().is_some()
            || self.tint.is_handing_over()
    }

    #[cfg(test)]
    pub(super) fn song_shown(&self) -> Option<&(Rc<Playing>, bool)> {
        self.song.shown()
    }

    #[cfg(test)]
    pub(super) fn song_leaving(&self) -> Option<&(Rc<Playing>, bool)> {
        self.song.leaving().map(|leaving| &leaving.what)
    }

    #[cfg(test)]
    pub(super) fn songs_handed_over(&self) -> u64 {
        self.song.serial()
    }

    #[cfg(test)]
    pub(super) const fn holds_a_signal(&self) -> bool {
        self.signal.is_some()
    }
}
