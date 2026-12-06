use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use gpui::{
    Animation, AnimationElement, AnimationExt as _, AnyElement, App, Context, Corners, Div,
    ElementId, FontWeight, MouseButton, ObjectFit, Pixels, Point, Role, ScrollDelta, ScrollEvent,
    SharedString, Stateful, Svg, Window, div, img, prelude::*, px, rems, rgb,
};
use resonate_core::{
    AlbumId, ArtistId, Frames, MediaLocation, PlaybackSpeed, QueueStamp, SampleRate, Speed,
    SpeedPitch, StreamSpec, TrackId,
};
use resonate_engine::{
    Asleep, Command, Placement, PlaybackState, PlayerState, QueueItem, RepeatMode, ShuffleStyle,
    SmartShuffle, SpeedState, StreamDigest, Until,
};
use resonate_library::{Codec, Favoured};

use crate::{
    Drawn, ResonateApp, RootView, Selection, SettingsCategory,
    app::Grain,
    clipboard, format,
    icons::{self, Icon},
    keymap::{self, KeyAction},
    models::{Notice, Picture},
    motion::{self, HANDS_OVER, Handover},
    theme, toast,
    views::{
        Pane,
        gives_way::{SignalWidths, StatusWidths, signal_kept, status_kept},
        hint::Names,
        kit::{self, Found as _, KeepsItsWidth, Press, Reading as _},
        listing::Pictured,
        looping::LoopDrawn,
        menu::{self, Called, Menu},
        reorder::{self, LiftedTo},
        root::{Magnified, cover_rounding, share_of, speed_along},
        slider::{Handle, Pointed},
        spoken::{self, Reading, Spoken},
    },
    words,
};

const CONTROL_GROUP: &str = "transport-control";

const VOLUME_ICON_GROUP: &str = "volume-icon";

const TITLE_GAP: f32 = 4.0;

const SIDE_AT_LEAST: f32 = 180.0;

const CENTRE_AT_LEAST: f32 = 260.0;

const BY_LINE_SEPARATOR: &str = "·";

const SIGNAL_GROUP: &str = "signal-path";

const MINUS: char = '\u{2212}';

const TOGGLE_DOT: f32 = 4.0;

const RAIL_ROOM_UNDER_THE_TRACK: f32 = (theme::RAIL_HEIGHT - theme::RAIL_TRACK) / 2.0;

const TOGGLE_DOT_INSET: f32 = 2.0;

const BY_LINE_SEPARATOR_PADDING: f32 = 6.0;

const VOLUME_A_NOTCH: f32 = 0.05;

const PIXELS_A_NOTCH: f32 = 24.0;

const LINES_A_WHEEL_NOTCH: f32 = 3.0;

const SECONDS_A_MINUTE: u64 = 60;

const SLEEP_MINUTES: [u64; 5] = [15, 30, 45, 60, 90];

fn notches_turned(delta: ScrollDelta) -> f32 {
    match delta {
        ScrollDelta::Lines(lines) => lines.y / LINES_A_WHEEL_NOTCH,
        ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / PIXELS_A_NOTCH,
    }
}

fn inspects(sink: Option<&str>) -> SharedString {
    match sink {
        Some(sink) => SharedString::from(words::transport::playing_through(sink)),
        None => SharedString::new_static(words::transport::inspect_hint()),
    }
}

pub(crate) struct Playing {
    pub(crate) track: Option<TrackId>,
    pub(crate) favourite: bool,
    pub(crate) title: SharedString,
    pub(crate) artist: SharedString,
    pub(crate) artist_id: Option<ArtistId>,
    pub(crate) album: Option<SharedString>,
    codec: Option<Codec>,
    pub(crate) cover: Cover,
    pub(crate) heard: Option<Heard>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Resolving {
    track: TrackId,
    row: Option<usize>,
    queue: QueueStamp,
    reads: u64,
    catalog: u64,
    tagged: bool,
}

pub(crate) struct Resolved {
    at: Resolving,
    named: Option<u64>,
    playing: Rc<Playing>,
}

impl Resolving {
    fn differs_only_in_the_catalog_from(self, now: Self) -> bool {
        Self {
            catalog: now.catalog,
            ..self
        } == now
    }
}

pub(crate) struct ShownCover {
    art: Picture,
    magnified: Magnified,
    waiting_since: Option<Instant>,
}

const COVER_HELD_FOR: Duration = Duration::from_millis(400);

fn between_songs(state: &PlayerState) -> bool {
    state.current.is_none()
        && matches!(
            state.playback,
            PlaybackState::Buffering | PlaybackState::Paused
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clocks {
    Beside,
    Under,
}

#[derive(Clone, Copy)]
struct Stands {
    position: Frames,
    duration: Option<Frames>,
    rate: SampleRate,
    looped: Option<LoopDrawn>,
    playing: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Signal {
    source: Option<StreamSpec>,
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

type Face = Option<(Picture, Magnified)>;

#[derive(Default)]
pub(crate) struct Handovers {
    song: Handover<ShownSong, (Rc<Playing>, bool)>,
    cover: Handover<Option<Magnified>, Face>,
    signal: Option<Signal>,
}

pub(crate) fn handed_over<E: IntoElement + Styled + 'static>(
    element: E,
    key: (&'static str, u64),
    handing: bool,
    opacity: fn(f32) -> f32,
) -> AnimationElement<E> {
    element.with_animation(
        ElementId::NamedInteger(key.0.into(), key.1),
        Animation::new(HANDS_OVER),
        move |faded, share| faded.opacity(if handing { opacity(share) } else { 1.0 }),
    )
}

fn a_shield_over_the_presses() -> Div {
    div().absolute().inset_0().block_mouse_except_scroll()
}

fn face(face: Face) -> Div {
    let drawn = div()
        .size_full()
        .flex_in_reading_order()
        .items_center()
        .justify_center();
    match face {
        Some((art, _)) => drawn.child(
            img(art)
                .size(px(theme::now_playing_cover()))
                .object_fit(ObjectFit::Cover)
                .rounded_md(),
        ),
        None => drawn
            .bg(rgb(theme::raised()))
            .child(kit::uncovered_mark(theme::now_playing_cover())),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PlayingNow {
    pub(crate) album: Option<AlbumId>,
    pub(crate) artist: Option<ArtistId>,
    pub(crate) track: Option<TrackId>,
    pub(crate) favourite: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Heard {
    pub(crate) plays: u32,
    pub(crate) played: Option<SystemTime>,
    pub(crate) added: SystemTime,
}

#[derive(Default)]
pub(crate) struct Cover {
    pub(crate) album: Option<AlbumId>,
    file: Option<MediaLocation>,
}

impl Cover {
    pub(crate) fn pictured(&self) -> Option<Pictured<'_>> {
        match (self.album, self.file.as_ref()) {
            (album, Some(file)) => Some(Pictured::Track { album, file }),
            (Some(album), None) => Some(Pictured::Album(album)),
            (None, None) => None,
        }
    }
}

impl RootView {
    pub(crate) fn seek_by(&self, seconds: i64, cx: &mut Context<Self>) {
        let Some(track) = self.player.read(cx).state().current else {
            return;
        };
        let delta = seconds.saturating_mul(i64::from(track.source.rate.hz()));

        self.send(Command::SeekBy(delta), cx);
    }

    pub(crate) fn seek_to(&self, fraction: f32, cx: &mut Context<Self>) {
        let Some(duration) = self
            .player
            .read(cx)
            .state()
            .current
            .and_then(|track| track.duration)
        else {
            return;
        };

        self.player
            .update(cx, |player, cx| player.seek(along(duration, fraction), cx));
    }

    pub(crate) fn seek_to_moment(&self, at: Duration, cx: &mut Context<Self>) {
        let Some(track) = self.player.read(cx).state().current else {
            return;
        };
        let wanted = Frames::from_duration(at, track.source.rate);

        let landing = match track.duration {
            Some(duration) => wanted.min(duration),
            None => wanted,
        };

        self.send(Command::Seek(landing), cx);
    }

    pub(crate) fn grain(&self, window: &Window, cx: &App) -> Grain {
        if self.pane == Pane::Visualiser
            || self.listening_view.read(cx).is_open()
            || self.grabbed_fraction(Handle::Seek).is_some()
        {
            return Grain::EveryPoll;
        }

        let duration = self
            .player
            .read(cx)
            .state()
            .current
            .and_then(|track| Some(track.duration?.to_duration(track.source.rate)));
        Grain::across(
            f32::from(self.rails.seek.width()) * window.scale_factor(),
            duration,
        )
    }

    pub(crate) fn transport(&self, corners: Corners<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let model = self.player.read(cx);
        let state = model.state().clone();
        let shown_position = model.shown_position();
        let digest = model.digest();

        let sink = state
            .output
            .and_then(|output| model.sinks().iter().find(|sink| sink.id == output.sink))
            .map(|sink| SharedString::from(sink.description.clone()));

        let now_playing = self.now_playing_panel(&state, digest.as_deref(), sink, cx);
        let stands = self.where_the_song_stands(&state, shown_position);

        div()
            .id("playback-bar")
            .named_as(Role::Group, words::transport::playback(), "")
            .flex()
            .flex_col()
            .flex_none()
            .border_t_1()
            .border_color(rgb(theme::soft_edge()))
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
            .bg(rgb(theme::surface()))
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .gap_6()
                    .h(px(theme::transport_height()))
                    .px(px(bar_inset()))
                    .child(now_playing)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_basis(px(theme::transport_centre()))
                            .flex_shrink(1.0)
                            .min_w(px(CENTRE_AT_LEAST))
                            .items_center()
                            .gap_1()
                            .pt(px(RAIL_ROOM_UNDER_THE_TRACK))
                            .child(self.controls(stands.playing, cx))
                            .child(self.seek_bar(stands, Clocks::Beside, cx)),
                    )
                    .child(self.status(&state, cx)),
            )
            .into_any_element()
    }

    pub(crate) fn listening_controls(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let model = self.player.read(cx);
        let state = model.state().clone();

        let stands = self.where_the_song_stands(&state, model.shown_position());

        div()
            .id("listening-controls")
            .debug_selector(|| "listening-controls".to_owned())
            .named_as(Role::Group, words::transport::playback(), "")
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .gap_3()
            .child(self.seek_bar(stands, Clocks::Under, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(self.shuffle_button(state.shuffle, state.smart_shuffle, cx))
                    .child(self.controls(stands.playing, cx))
                    .child(self.repeat_button(state.repeat, cx)),
            )
            .child(
                div()
                    .flex_in_reading_order()
                    .justify_center()
                    .child(self.volume_bar(state.volume.get(), true, true, cx)),
            )
    }

    fn where_the_song_stands(&self, state: &PlayerState, shown: Option<Frames>) -> Stands {
        let (played, duration, rate) = match state.current {
            Some(track) => (
                shown.unwrap_or(track.position),
                track.duration,
                track.source.rate,
            ),
            None => (Frames::ZERO, None, SampleRate::HZ_44100),
        };
        let position = match (self.grabbed_fraction(Handle::Seek), duration) {
            (Some(fraction), Some(duration)) => along(duration, fraction),
            _ => played,
        };

        Stands {
            position,
            duration,
            rate,
            looped: state.current.as_ref().and_then(LoopDrawn::of),
            playing: matches!(
                state.playback,
                PlaybackState::Playing | PlaybackState::Buffering
            ),
        }
    }

    fn controls(&self, playing: bool, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .child(self.step(
                "previous",
                Icon::Previous,
                words::transport::previous_hint(keymap::hinted(KeyAction::Previous)),
                Command::Previous,
                cx,
            ))
            .child(self.play_button(playing, cx))
            .child(self.step(
                "next",
                Icon::Next,
                words::transport::next_hint(keymap::hinted(KeyAction::Next)),
                Command::Next,
                cx,
            ))
    }

    fn status(&self, state: &PlayerState, cx: &mut Context<Self>) -> Div {
        let shuffle = state.shuffle;
        let kept = status_kept(
            f32::from(self.rooms.status.get()),
            StatusWidths {
                toggle: theme::toggle_control(),
                icon: theme::toggle_icon(),
                sleep_reading: state.sleeping.map(|_| theme::sleep_reading()),
                speed_reading: (!state.speed.chosen.is_normal()).then(theme::speed_reading),
                rail: theme::volume_width() + theme::RAIL_THUMB,
                reading: theme::volume_reading(),
            },
        );

        div()
            .flex_in_reading_order()
            .relative()
            .flex_1()
            .flex_basis(px(0.0))
            .min_w(px(SIDE_AT_LEAST))
            .overflow_hidden()
            .items_center()
            .justify_at_the_end()
            .gap_1()
            .child(kit::measures_its_width(self.rooms.status.clone()))
            .child(self.queue_button(cx))
            .when(kept.shuffle, |cluster| {
                cluster.child(self.shuffle_button(shuffle, state.smart_shuffle, cx))
            })
            .when(kept.repeat, |cluster| {
                cluster.child(self.repeat_button(state.repeat, cx))
            })
            .when(kept.sleep, |cluster| {
                cluster.child(self.sleep_button(state.sleeping, cx))
            })
            .when(kept.speed, |cluster| {
                cluster.child(self.speed_button(state.speed, cx))
            })
            .child(self.volume_bar(state.volume.get(), kept.rail, kept.reading, cx))
    }

    fn repeat_button(&self, repeat: RepeatMode, cx: &mut Context<Self>) -> Stateful<Div> {
        let glyph = match repeat {
            RepeatMode::Off | RepeatMode::Queue => Icon::Repeat,
            RepeatMode::Track => Icon::RepeatTrack,
        };
        let cycled = match repeat {
            RepeatMode::Off => RepeatMode::Queue,
            RepeatMode::Queue => RepeatMode::Track,
            RepeatMode::Track => RepeatMode::Off,
        };

        self.in_the_standing_ring(
            "repeat",
            self.toggle(
                "repeat",
                words::transport::repeat(),
                glyph,
                repeating(repeat),
                repeat != RepeatMode::Off,
            ),
            move |this, _, cx| this.send(Command::SetRepeat(cycled), cx),
            cx,
        )
    }

    fn shuffle_button(
        &self,
        shuffle: bool,
        smart: SmartShuffle,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let control = self.in_the_standing_ring(
            "shuffle",
            self.toggle(
                "shuffle",
                words::transport::shuffle(),
                Icon::Shuffle,
                shuffling(shuffle),
                shuffle,
            ),
            move |this, window, cx| {
                if window.modifiers().shift {
                    let menu = shuffle_menu(window.mouse_position(), shuffle, smart)
                        .opened_on(Some(ElementId::from("shuffle")));

                    this.open_a_menu(menu, cx);
                    return;
                }
                this.send(Command::SetShuffle(!shuffle), cx);
            },
            cx,
        );

        menu::opens_a_menu(
            control,
            move |_, at, _| shuffle_menu(at, shuffle, smart),
            cx,
        )
    }

    fn sleep_button(&self, sleeping: Option<Asleep>, cx: &mut Context<Self>) -> Stateful<Div> {
        let colour = match sleeping {
            Some(_) => theme::accent(),
            None => theme::muted(),
        };
        let control = div()
            .id("sleep")
            .group(CONTROL_GROUP)
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_1p5()
            .h(px(theme::toggle_control()))
            .min_w(px(theme::toggle_control()))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme::hover())))
            .child(lit(Icon::Sleep, colour, sleeping.is_some()))
            .when_some(sleeping, |button, asleep| {
                button.child(
                    kit::figure(sleep_reading(asleep))
                        .w(px(theme::sleep_reading()))
                        .text_center()
                        .text_color(rgb(theme::accent())),
                )
            })
            .said_as(Role::Button, sleeping_says(sleeping))
            .names(sleeping_says(sleeping));

        let control = self.in_the_standing_ring_at(
            "sleep",
            control,
            move |this, at, cx| this.open_a_menu(sleep_menu(at, sleeping), cx),
            cx,
        );

        menu::opens_a_menu(control, move |_, at, _| sleep_menu(at, sleeping), cx)
    }

    fn speed_button(&self, speed: SpeedState, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = speed.chosen;
        let paced = !chosen.speed.is_normal();
        let colour = match (speed.held, paced) {
            (true, _) => theme::faint(),
            (false, true) => theme::accent(),
            (false, false) => theme::muted(),
        };
        let says = speed_says(speed);

        let control = div()
            .id("speed")
            .group(CONTROL_GROUP)
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_1p5()
            .h(px(theme::toggle_control()))
            .min_w(px(theme::toggle_control()))
            .px_2()
            .rounded_md()
            .child(lit(Icon::Speed, colour, paced && !speed.held))
            .when(paced, |button| {
                button.child(
                    kit::figure(format::speed(chosen.speed))
                        .w(px(theme::speed_reading()))
                        .text_center()
                        .text_color(rgb(colour)),
                )
            })
            .said_as(Role::Button, &says)
            .names(says);

        if speed.held {
            return control;
        }

        let control = self.in_the_standing_ring_at(
            "speed",
            control
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme::hover()))),
            move |this, at, cx| this.open_a_menu(speed_menu(at, chosen), cx),
            cx,
        );

        menu::opens_a_menu(control, move |_, at, _| speed_menu(at, chosen), cx)
    }

    pub(crate) fn custom_speed(&self, label: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.speed_now(cx).chosen.speed;
        let shown = self
            .grabbed_fraction(Handle::Speed)
            .map_or(chosen, speed_along);
        let reading = format::speed(shown);

        let said = spoken::listening().then(|| Reading {
            share: share_of(shown),
            said: SharedString::from(reading.clone()),
        });

        div()
            .flex()
            .flex_col()
            .px_2()
            .pt_1()
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .justify_between()
                    .text_size(px(theme::text_sm()))
                    .text_color(rgb(theme::muted()))
                    .child(label.clone())
                    .child(kit::figure(reading).text_color(rgb(theme::text()))),
            )
            .child(div().flex_in_reading_order().w_full().child(self.rail(
                Handle::Speed,
                share_of(shown),
                None,
                None,
                said,
                cx,
            )))
            .into_any_element()
    }

    pub(crate) fn queued_row(
        &self,
        state: &PlayerState,
        cx: &Context<Self>,
    ) -> Option<Arc<QueueItem>> {
        let current = state.current?;
        let queue = self.player.read(cx).queue();
        let item = queue.get(state.queue_position?)?;
        (item.id == current.id).then(|| item.clone())
    }

    fn now_playing_panel(
        &self,
        state: &PlayerState,
        digest: Option<&StreamDigest>,
        sink: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let playing = self.playing(state, digest, cx);
        let now = Instant::now();

        let cover = self.now_playing_cover(&playing.cover, now, cx);
        let idle = self.shows_nothing(state);
        let signal = self.held_signal(state, idle);
        let (serial, leaving) = {
            let mut handovers = self.handovers.borrow_mut();

            handovers
                .song
                .show(ShownSong::of(&playing), (Rc::clone(&playing), idle), now);
            (
                handovers.song.serial(),
                handovers
                    .song
                    .leaving()
                    .map(|leaving| (Rc::clone(&leaving.what.0), leaving.what.1)),
            )
        };
        let handing = leaving.is_some();

        let words = div()
            .relative()
            .flex()
            .flex_col()
            .min_w(px(0.0))
            .when_some(leaving, |words, (left, was_idle)| {
                words.child(handed_over(
                    div()
                        .id("now-playing-leaving")
                        .debug_selector(|| "now-playing-leaving".to_owned())
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .child(self.now_playing_words(&left, was_idle, cx))
                        .child(a_shield_over_the_presses()),
                    ("now-playing-leaving", serial),
                    true,
                    motion::leaving_opacity,
                ))
            })
            .child(handed_over(
                self.now_playing_words(&playing, idle, cx),
                ("now-playing-arriving", serial),
                handing,
                motion::arriving_opacity,
            ));

        let spoken_as = spoken::listening().then(|| {
            SharedString::from(words::transport::now_playing_saying(
                spoken::song(&playing.title, (!idle).then_some(&*playing.artist)).as_ref(),
            ))
        });

        div()
            .id("now-playing")
            .debug_selector(|| "now-playing".to_owned())
            .when_some(spoken_as, |panel, said| {
                panel.named_as(Role::Group, &said, "")
            })
            .flex_in_reading_order()
            .flex_1()
            .flex_basis(px(0.0))
            .min_w(px(SIDE_AT_LEAST))
            .overflow_hidden()
            .items_center()
            .gap_3()
            .child(cover)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .relative()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_0p5()
                    .child(kit::measures_its_width(self.rooms.playing.clone()))
                    .child(words)
                    .when_some(signal, |panel, signal| {
                        panel.child(self.signal_path(signal, &playing, sink, cx))
                    }),
            )
    }

    fn now_playing_words(&self, playing: &Playing, idle: bool, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .min_w(px(0.0))
            .gap_0p5()
            .child(self.played_title(playing, idle, cx))
            .child(self.by_line(
                "playing-artist",
                "playing-album",
                playing,
                self.rooms.playing.get(),
                cx,
            ))
    }

    fn held_signal(&self, state: &PlayerState, idle: bool) -> Option<Signal> {
        let mut handovers = self.handovers.borrow_mut();

        match state.current {
            Some(track) => {
                handovers.signal = Some(Signal {
                    source: Some(track.source),
                });
            }
            None if idle => handovers.signal = None,
            None => {}
        }

        handovers.signal
    }

    fn played_title(&self, playing: &Playing, idle: bool, cx: &mut Context<Self>) -> Div {
        let favouring = playing.track.map(Favoured::Track);
        let explored = playing
            .track
            .is_none()
            .then(|| {
                playing
                    .cover
                    .file
                    .as_ref()
                    .and_then(|file| self.server.read(cx).explored_offer(file).cloned())
            })
            .flatten();
        let explored_queued = explored
            .as_ref()
            .is_some_and(|offer| self.library.read(cx).is_explored_queued(&offer.location));
        let beside = if idle { 1.0 } else { 2.0 };

        div()
            .flex_in_reading_order()
            .items_center()
            .gap(px(TITLE_GAP))
            .min_w(px(0.0))
            .text_size(px(theme::text_base()))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(if idle { theme::muted() } else { theme::text() }))
            .child(
                opens_what_plays_menu(
                    self.opens(
                        "playing-title",
                        kit::cut_to_fit(
                            playing.title.clone(),
                            self.rooms.playing.get()
                                - px(beside * (theme::row_control() + TITLE_GAP)),
                            theme::ui(FontWeight::MEDIUM),
                            px(theme::text_base()),
                            cx,
                        ),
                        words::browser::open_album_hint(),
                        playing.cover.album.map(Selection::Album),
                        cx,
                    )
                    .found_as(&ElementId::from("playing-title")),
                    cx,
                )
                .keeps_its_width(),
            )
            .when_some(favouring, |line, what| {
                line.child(self.favour_mark("playing-favourite", what, playing.favourite, cx))
            })
            .when_some(explored, |line, offer| {
                line.child(if explored_queued {
                    kit::mark_when(
                        Press::Greyed,
                        "playing-downloaded",
                        Icon::Check,
                        words::transport::downloaded_playing_hint(),
                        CONTROL_GROUP,
                    )
                } else {
                    self.in_the_standing_ring(
                        "playing-download",
                        kit::icon_button(
                            "playing-download",
                            Icon::Download,
                            words::transport::download_playing_hint(),
                        ),
                        move |this, _, cx| this.download_explored(&offer, cx),
                        cx,
                    )
                })
            })
            .when(!idle, |line| line.child(self.listening_view_button(cx)))
    }

    pub(crate) fn playing_heading(
        &self,
        of_the_title: &'static str,
        of_the_artist: &'static str,
        playing: &Playing,
        cx: &mut Context<Self>,
    ) -> Div {
        let room = self.rooms.heading.get();
        let title = kit::cut_to_fit(
            playing.title.clone(),
            room,
            theme::ui(FontWeight::SEMIBOLD),
            px(theme::text_xl()),
            cx,
        );
        let artist = kit::cut_to_fit(
            playing.artist.clone(),
            room,
            theme::ui(FontWeight::NORMAL),
            px(theme::text_sm()),
            cx,
        );

        div()
            .flex()
            .flex_col()
            .relative()
            .flex_1()
            .min_w(px(theme::heading_name()))
            .gap_1()
            .child(kit::measures_its_width(self.rooms.heading.clone()))
            .child(kit::linked_title(self.opens(
                of_the_title,
                title,
                words::browser::open_album_hint(),
                playing.cover.album.map(Selection::Album),
                cx,
            )))
            .child(kit::linked_subtitle(self.opens(
                of_the_artist,
                artist,
                words::browser::open_artist_hint(),
                playing.artist_id.map(Selection::Artist),
                cx,
            )))
    }

    pub(crate) fn by_line(
        &self,
        of_the_artist: &'static str,
        of_the_album: &'static str,
        playing: &Playing,
        room: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let size = px(theme::text_sm());
        let font = theme::ui(FontWeight::NORMAL);

        let line = div()
            .flex_in_reading_order()
            .items_center()
            .min_w(px(0.0))
            .text_size(size)
            .text_color(rgb(theme::muted()))
            .child(
                opens_what_plays_menu(
                    self.opens(
                        of_the_artist,
                        kit::cut_to_fit(playing.artist.clone(), room, font.clone(), size, cx),
                        words::browser::open_artist_hint(),
                        playing.artist_id.map(Selection::Artist),
                        cx,
                    ),
                    cx,
                )
                .keeps_its_width(),
            );

        let Some(album) = playing.album.clone() else {
            return line;
        };
        let taken = kit::width_of(&playing.artist, &font, size, cx)
            + kit::width_of(BY_LINE_SEPARATOR, &font, size, cx)
            + px(BY_LINE_SEPARATOR_PADDING * 2.0);
        let album_room = room - taken;

        if album_room <= px(0.0) {
            return line;
        }

        line.child(
            div()
                .flex_none()
                .px(px(BY_LINE_SEPARATOR_PADDING))
                .child(BY_LINE_SEPARATOR),
        )
        .child(
            opens_what_plays_menu(
                self.opens(
                    of_the_album,
                    kit::cut_to_fit(album, album_room, font, size, cx),
                    words::browser::open_album_hint(),
                    playing.cover.album.map(Selection::Album),
                    cx,
                ),
                cx,
            )
            .keeps_its_width(),
        )
    }

    fn signal_path(
        &self,
        signal: Signal,
        playing: &Playing,
        sink: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let drawn = self.drawn_signal_path(signal, playing, sink, cx);

        self.in_the_standing_ring(
            "signal-path",
            drawn,
            |this, _, cx| this.set_pane(Pane::Inspector, cx),
            cx,
        )
    }

    fn drawn_signal_path(
        &self,
        signal: Signal,
        playing: &Playing,
        sink: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hint = inspects(sink.as_ref().map(SharedString::as_ref));
        let source = signal.source;
        let mut path = div()
            .id("signal-path")
            .debug_selector(|| "signal-path".to_owned())
            .group(SIGNAL_GROUP)
            .flex_in_reading_order()
            .self_at_the_start()
            .items_center()
            .gap_1p5()
            .mt_0p5()
            .min_w(px(0.0))
            .max_w_full()
            .overflow_hidden()
            .cursor_pointer()
            .said_as(Role::Button, &hint)
            .names(hint);

        let quality = source.map(format::quality);
        let size = px(theme::text_xs());
        let measured = |text: &str, weight: FontWeight| {
            f32::from(kit::width_of(text, &theme::ui(weight), size, cx))
        };
        let (lead, quality_width) = match (playing.codec, quality.as_deref()) {
            (Some(codec), quality) => (
                measured(codec.as_str(), FontWeight::MEDIUM),
                quality.map(|quality| measured(quality, FontWeight::NORMAL)),
            ),
            (None, Some(quality)) => (measured(quality, FontWeight::NORMAL), None),
            (None, None) => (0.0, None),
        };

        let kept = signal_kept(
            f32::from(self.rooms.playing.get()),
            SignalWidths {
                lead,
                quality: quality_width,
            },
        );

        let explored_service = playing
            .track
            .is_none()
            .then(|| {
                playing
                    .cover
                    .file
                    .as_ref()
                    .and_then(|file| self.server.read(cx).explored_offer(file))
                    .map(|offer| words::transport::suggested_from(offer.service.as_str()))
            })
            .flatten();

        if let Some(suggested) = explored_service {
            path = path.child(
                kit::figure(suggested)
                    .flex_none()
                    .text_color(rgb(theme::accent())),
            );
        }

        match (playing.codec, quality) {
            (Some(codec), quality) => {
                path = path.child(kit::codec_badge(codec));
                if let Some(quality) = quality.filter(|_| kept.quality) {
                    path = path.child(signal_quality(quality));
                }
            }
            (None, Some(quality)) => path = path.child(signal_quality(quality)),
            (None, None) => {}
        }

        path
    }

    pub(crate) fn art_of_what_plays(&self, side: f32, cx: &mut Context<Self>) -> Option<Div> {
        let model = self.player.read(cx);
        let state = model.state().clone();
        let digest = model.digest();

        let playing = self.playing(&state, digest.as_deref(), cx);
        let pictured = playing.cover.pictured()?;

        Some(self.cover_sized(pictured, Drawn::OnThePage, side, cx))
    }

    fn now_playing_cover(&self, cover: &Cover, now: Instant, cx: &mut Context<Self>) -> AnyElement {
        let frame = div()
            .relative()
            .flex_in_reading_order()
            .flex_none()
            .size(px(theme::now_playing_cover()))
            .rounded(px(cover_rounding(theme::now_playing_cover())))
            .overflow_hidden()
            .bg(rgb(theme::raised()))
            .border_1()
            .border_color(kit::cover_edge());

        let drawn = cover
            .pictured()
            .and_then(|pictured| self.drawn_cover(pictured, Drawn::NowPlaying, cx));
        let expected = cover
            .pictured()
            .is_some_and(|pictured| !self.is_pictureless(pictured, Drawn::NowPlaying, cx));

        let drawn = self.held_through_a_change(drawn, expected);
        let (serial, leaving) = {
            let mut handovers = self.handovers.borrow_mut();

            handovers.cover.show(
                drawn.as_ref().map(|(_, magnified)| magnified.clone()),
                drawn.clone(),
                now,
            );
            (
                handovers.cover.serial(),
                handovers
                    .cover
                    .leaving()
                    .map(|leaving| leaving.what.clone()),
            )
        };
        let handing = leaving.is_some();

        let faces = |frame: Div| {
            frame
                .when_some(leaving, |frame, left| {
                    frame.child(face(left).absolute().top_0().left_0())
                })
                .child(handed_over(
                    face(drawn.clone()),
                    ("now-playing-cover", serial),
                    handing,
                    motion::arriving_opacity,
                ))
        };
        let Some((_, magnified)) = drawn.clone() else {
            return faces(frame).into_any_element();
        };

        let opened = magnified.clone();
        let cover = self.in_the_standing_ring(
            "magnify-cover",
            faces(frame)
                .id("magnify-cover")
                .said_as(Role::Button, words::transport::cover_hint())
                .cursor_pointer()
                .hover(|cover| cover.opacity(kit::LIT))
                .names(words::transport::cover_hint()),
            move |this, _, cx| this.magnify(magnified.clone(), cx),
            cx,
        );

        menu::opens_a_menu(
            cover,
            move |this, at, cx| what_plays_menu(this, at, Some(opened.clone()), cx),
            cx,
        )
        .into_any_element()
    }

    fn held_through_a_change(
        &self,
        drawn: Option<(Picture, Magnified)>,
        expected: bool,
    ) -> Option<(Picture, Magnified)> {
        let mut shown = self.shown_cover.borrow_mut();

        if let Some((art, magnified)) = drawn {
            *shown = Some(ShownCover {
                art: art.clone(),
                magnified: magnified.clone(),
                waiting_since: None,
            });
            return Some((art, magnified));
        }
        if !expected {
            *shown = None;
            return None;
        }

        let held = shown.as_mut()?;
        let waiting_since = *held.waiting_since.get_or_insert_with(Instant::now);

        if waiting_since.elapsed() < COVER_HELD_FOR {
            return Some((held.art.clone(), held.magnified.clone()));
        }
        *shown = None;
        None
    }

    pub(crate) fn playing_now(&self, cx: &mut Context<Self>) -> PlayingNow {
        let model = self.player.read(cx);
        let state = model.state().clone();
        let digest = model.digest();

        let playing = self.playing(&state, digest.as_deref(), cx);

        PlayingNow {
            album: playing.cover.album,
            artist: playing.artist_id,
            track: playing.track,
            favourite: playing.favourite,
        }
    }

    fn playing_file(&self, cx: &mut Context<Self>) -> Option<(MediaLocation, Called)> {
        let model = self.player.read(cx);
        let state = model.state().clone();
        let digest = model.digest();

        let playing = self.playing(&state, digest.as_deref(), cx);
        let row = self.queued_row(&state, cx)?;

        Some((
            row.location.clone(),
            Called {
                title: playing.title.clone(),
                artist: playing.artist.clone(),
                album: playing.album.clone(),
            },
        ))
    }

    pub(crate) fn name_the_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.player.read(cx);
        let state = model.state().clone();

        let digest = model.digest();
        let title = if self.shows_nothing(&state) {
            SharedString::new_static(crate::app::WINDOW_TITLE)
        } else {
            let playing = self.playing(&state, digest.as_deref(), cx);
            titled_by(&playing.title, &playing.artist)
        };
        if self.titled.as_ref() != Some(&title) {
            window.set_window_title(&title);
            self.titled = Some(title);
        }
    }

    pub(crate) fn playing(
        &self,
        state: &PlayerState,
        digest: Option<&StreamDigest>,
        cx: &mut Context<Self>,
    ) -> Rc<Playing> {
        let Some(current) = state.current else {
            if let Some(held) = self.held_between_songs(state) {
                return held;
            }
            if !between_songs(state) {
                self.resolved.take();
            }
            return Rc::new(nothing_playing());
        };
        let at = Resolving {
            track: current.id,
            row: state.queue_position,
            queue: state.queue_stamp,
            reads: self.player.read(cx).reads(),
            catalog: self.library.read(cx).revision(),
            tagged: digest.is_some_and(|digest| digest.track == current.id),
        };

        let moved = match self.resolved.borrow().as_ref() {
            Some(resolved) if resolved.at == at => return Rc::clone(&resolved.playing),
            Some(resolved) => resolved
                .named
                .filter(|_| resolved.at.differs_only_in_the_catalog_from(at)),
            None => None,
        };
        let named = self.named_stamp(state, cx);

        if let Some(named) = named
            && moved == Some(named)
            && let Some(resolved) = self.resolved.borrow_mut().as_mut()
        {
            resolved.at = at;
            return Rc::clone(&resolved.playing);
        }

        let playing = Rc::new(self.resolve(state, digest, cx));

        *self.resolved.borrow_mut() = Some(Resolved {
            at,
            named,
            playing: Rc::clone(&playing),
        });

        playing
    }

    pub(crate) fn shows_nothing(&self, state: &PlayerState) -> bool {
        state.current.is_none() && self.held_between_songs(state).is_none()
    }

    fn held_between_songs(&self, state: &PlayerState) -> Option<Rc<Playing>> {
        if !between_songs(state) {
            return None;
        }
        self.resolved
            .borrow()
            .as_ref()
            .map(|held| Rc::clone(&held.playing))
    }

    fn named_stamp(&self, state: &PlayerState, cx: &mut Context<Self>) -> Option<u64> {
        let row = self.queued_row(state, cx)?;
        self.library
            .update(cx, |library, _| library.scanned_playing_stamp(&row))
    }

    fn resolve(
        &self,
        state: &PlayerState,
        digest: Option<&StreamDigest>,
        cx: &mut Context<Self>,
    ) -> Playing {
        let Some(current) = state.current else {
            return nothing_playing();
        };

        let row = self.queued_row(state, cx);
        let file = row.as_ref().map(|item| item.location.clone());
        let tags = digest
            .filter(|digest| digest.track == current.id)
            .map(|digest| &digest.info);
        let codec = tags.map(|info| Codec::from_id(info.codec));
        let scanned = row.as_ref().and_then(|item| {
            self.library
                .update(cx, |library, _| library.scanned_playing(item))
        });

        if let Some(track) = scanned {
            let heard = Some(Heard {
                plays: track.plays,
                played: track.played,
                added: track.added,
            });

            return Playing {
                track: Some(track.id),
                favourite: track.favourite,
                title: SharedString::from(track.title),
                artist: SharedString::from(
                    track
                        .artist
                        .unwrap_or_else(|| words::transport::unknown_artist().to_owned()),
                ),
                artist_id: track.artist_id,
                album: track.album.map(SharedString::from),
                codec: codec.or(Some(track.codec)),
                cover: Cover {
                    album: track.album_id,
                    file,
                },
                heard,
            };
        }

        let tags = tags.map(|info| &info.tags);
        let offered = file
            .as_ref()
            .and_then(|file| self.server.read(cx).explored(file));
        let stem = file.as_ref().map(format::stem);

        Playing {
            track: None,
            favourite: false,
            title: SharedString::from(
                offered
                    .map(|song| song.title.clone())
                    .or_else(|| tags.and_then(|tags| tags.title.clone()))
                    .or(stem)
                    .unwrap_or_else(|| words::transport::untitled_track(current.id.to_string())),
            ),
            artist: SharedString::from(
                offered
                    .and_then(|song| song.artist.clone())
                    .or_else(|| tags.and_then(|tags| tags.artist.clone()))
                    .unwrap_or_else(|| words::transport::unknown_artist().to_owned()),
            ),
            artist_id: None,
            album: offered
                .and_then(|song| song.album.clone())
                .or_else(|| tags.and_then(|tags| tags.album.clone()))
                .map(SharedString::from),
            codec,
            cover: Cover { album: None, file },
            heard: None,
        }
    }

    fn volume_bar(
        &self,
        level: f32,
        rail: bool,
        reading: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let level = self.grabbed_fraction(Handle::Volume).unwrap_or(level);
        let wheeled = cx.global::<ResonateApp>().scroll_volume;
        let muted = self.is_muted(cx);

        let hint = match (muted, wheeled) {
            (true, _) => words::transport::UnmuteHint {
                louder: keymap::hinted(KeyAction::Louder),
                mute: keymap::hinted(KeyAction::Mute),
            }
            .said(),
            (false, true) => words::transport::VolumeHintWheeled {
                louder: keymap::hinted(KeyAction::Louder),
                mute: keymap::hinted(KeyAction::Mute),
                quieter: keymap::hinted(KeyAction::Quieter),
            }
            .said(),
            (false, false) => words::transport::VolumeHint {
                louder: keymap::hinted(KeyAction::Louder),
                mute: keymap::hinted(KeyAction::Mute),
                quieter: keymap::hinted(KeyAction::Quieter),
            }
            .said(),
        };

        div()
            .id("volume-bar")
            .when(wheeled, |bar| {
                bar.on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                    cx.stop_propagation();
                    this.volume_by(notches_turned(event.delta) * VOLUME_A_NOTCH, cx);
                }))
            })
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .gap_2()
            .start_margin(rems(0.5))
            .child(
                self.in_the_standing_ring(
                    "volume-icon",
                    div()
                        .id("volume-icon")
                        .flex_in_reading_order()
                        .items_center()
                        .cursor_pointer()
                        .group(VOLUME_ICON_GROUP)
                        .child(motion::popped(
                            icons::lit_on_hover(
                                icons::icon(
                                    if muted { Icon::Muted } else { Icon::Volume },
                                    theme::toggle_icon(),
                                    if muted {
                                        theme::accent()
                                    } else {
                                        theme::muted()
                                    },
                                ),
                                VOLUME_ICON_GROUP,
                            ),
                            "glyph",
                            muted,
                        ))
                        .named_as(Role::Button, words::transport::mute(), &hint)
                        .thrown(muted)
                        .names(hint),
                    |this, _, cx| {
                        cx.stop_propagation();
                        this.toggle_mute(cx);
                    },
                    cx,
                ),
            )
            .when(rail, |bar| {
                bar.child(self.rail(
                    Handle::Volume,
                    level,
                    None,
                    None,
                    spoken::listening().then(|| Reading {
                        share: level,
                        said: volume_reading(level, muted),
                    }),
                    cx,
                ))
            })
            .when(reading, |bar| {
                bar.child(
                    kit::figure(volume_reading(level, muted))
                        .w(px(theme::volume_reading()))
                        .text_at_the_end(),
                )
            })
    }

    fn pointed_on_the_seek_rail(
        &self,
        duration: Option<Frames>,
        rate: SampleRate,
    ) -> Option<Pointed> {
        let duration = duration?;
        let fraction = self
            .grabbed_fraction(Handle::Seek)
            .or(self.rails.seek_pointed)?;
        Some(Pointed {
            fraction,
            reading: format::clock(along(duration, fraction), rate).into(),
        })
    }

    fn seek_bar(&self, stands: Stands, clocks: Clocks, cx: &mut Context<Self>) -> Div {
        let Stands {
            position,
            duration,
            rate,
            looped,
            ..
        } = stands;

        let elapsed = format::clock(position, rate);
        let showing_left = self.shows.time_left && duration.is_some();
        let far_end = match duration {
            Some(duration) if showing_left => {
                format!("{MINUS}{}", format::left(position, duration, rate))
            }
            Some(duration) => format::clock(duration, rate),
            None => "–:––".to_owned(),
        };

        let reading = spoken::listening().then(|| Reading {
            share: format::progress(position, duration),
            said: spoken_position(&elapsed, duration.map(|whole| format::clock(whole, rate))),
        });

        let rail = self.rail(
            Handle::Seek,
            format::progress(position, duration),
            self.pointed_on_the_seek_rail(duration, rate),
            looped,
            reading,
            cx,
        );
        let far_end = clock(far_end)
            .id("seek-far-end")
            .when(duration.is_some(), |end| {
                let hint = if showing_left {
                    words::transport::show_length_hint()
                } else {
                    words::transport::show_time_left_hint()
                };

                self.in_the_standing_ring(
                    "seek-far-end",
                    end.cursor_pointer().said_as(Role::Button, hint).names(hint),
                    |this, _, cx| {
                        this.shows.time_left = !this.shows.time_left;
                        cx.notify();
                    },
                    cx,
                )
            });

        match clocks {
            Clocks::Beside => div()
                .flex()
                .w_full()
                .items_center()
                .gap_3()
                .child(clock(elapsed).text_right())
                .child(rail)
                .child(far_end),
            Clocks::Under => div().flex().flex_col().w_full().child(rail).child(
                div()
                    .flex()
                    .w_full()
                    .justify_between()
                    .child(clock(elapsed))
                    .child(far_end.text_right()),
            ),
        }
    }

    fn step(
        &self,
        id: &'static str,
        glyph: Icon,
        saying: String,
        command: Command,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let stepped = div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .group(CONTROL_GROUP)
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(theme::transport_step()))
            .rounded_full()
            .cursor_pointer()
            .child(icons::lit_on_hover(
                icons::icon(glyph, theme::transport_step_icon(), theme::muted()),
                CONTROL_GROUP,
            ))
            .said_as(Role::Button, &saying)
            .names(saying);
        self.in_the_standing_ring(
            id,
            stepped,
            move |this, _, cx| this.send(command.clone(), cx),
            cx,
        )
    }

    fn play_button(&self, playing: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let glyph = if playing { Icon::Pause } else { Icon::Play };
        let saying = if playing {
            words::transport::pause_hint(keymap::hinted(KeyAction::PlayPause))
        } else {
            words::transport::play_hint(keymap::hinted(KeyAction::PlayPause))
        };

        let button = div()
            .id("play")
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(theme::transport_play()))
            .rounded_full()
            .bg(rgb(theme::text()))
            .cursor_pointer()
            .hover(|button| button.opacity(kit::LIT))
            .child(motion::popped(
                icons::icon(glyph, theme::transport_play_icon(), theme::background()),
                "glyph",
                playing,
            ))
            .said_as(Role::Button, &saying)
            .names(saying);
        self.in_the_standing_ring(
            "play",
            button,
            |this, _, cx| this.send(Command::TogglePlayPause, cx),
            cx,
        )
    }

    fn queue_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.pane == Pane::Queue;

        let toggle = self.toggle(
            "queue",
            words::transport::queue(),
            Icon::Queue,
            if open {
                words::transport::queue_open_hint(keymap::hinted(KeyAction::Queue))
            } else {
                words::transport::queue_hint(keymap::hinted(KeyAction::Queue))
            },
            open,
        );
        let toggle = reorder::takes_a_lift(toggle, LiftedTo::Queue(Placement::Queued), cx);
        self.in_the_standing_ring("queue", toggle, |this, _, cx| this.toggle_queue(cx), cx)
    }

    fn toggle(
        &self,
        id: &'static str,
        named: &'static str,
        glyph: Icon,
        saying: String,
        active: bool,
    ) -> Stateful<Div> {
        let colour = if active {
            theme::accent()
        } else {
            theme::muted()
        };

        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .group(CONTROL_GROUP)
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(theme::toggle_control()))
            .relative()
            .rounded_md()
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme::hover())))
            .child(motion::shown_while(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(TOGGLE_DOT_INSET))
                    .flex_in_reading_order()
                    .justify_center()
                    .child(
                        div()
                            .size(px(TOGGLE_DOT))
                            .rounded_full()
                            .bg(rgb(theme::accent())),
                    ),
                "tint",
                active,
            ))
            .child(motion::popped(
                lit(glyph, colour, active),
                "glyph",
                (glyph, active),
            ))
            .named_as(Role::Button, named, &saying)
            .thrown(active)
            .names(saying)
    }
}

fn volume_reading(level: f32, muted: bool) -> SharedString {
    if muted {
        return SharedString::new_static(words::transport::muted());
    }
    SharedString::from(format!("{:.0}%", level * 100.0))
}

fn spoken_position(elapsed: &str, length: Option<String>) -> SharedString {
    match length {
        Some(length) => SharedString::from(words::transport::Position { elapsed, length }.said()),
        None => SharedString::from(elapsed.to_owned()),
    }
}

fn shuffle_menu(at: Point<Pixels>, shuffle: bool, smart: SmartShuffle) -> Menu {
    let mut menu = Menu::at(at).chooses(
        words::transport::shuffle_on(),
        shuffle,
        move |this, _, cx| {
            this.send(Command::SetShuffle(!shuffle), cx);
        },
    );

    menu = menu.apart();
    for style in ShuffleStyle::ALL {
        menu = menu.chooses(
            shuffled_as(style),
            smart.style == style,
            move |this, _, cx| {
                this.shuffle_as(SmartShuffle { style, ..smart }, cx);
            },
        );
    }

    if smart.style == ShuffleStyle::Smart {
        menu = menu
            .apart()
            .chooses(
                words::transport::spread_artists(),
                smart.spreads_artists,
                move |this, _, cx| {
                    this.shuffle_as(
                        SmartShuffle {
                            spreads_artists: !smart.spreads_artists,
                            ..smart
                        },
                        cx,
                    );
                },
            )
            .chooses(
                words::transport::spread_albums(),
                smart.spreads_albums,
                move |this, _, cx| {
                    this.shuffle_as(
                        SmartShuffle {
                            spreads_albums: !smart.spreads_albums,
                            ..smart
                        },
                        cx,
                    );
                },
            )
            .chooses(
                words::transport::fresh_first(),
                smart.fresh_first,
                move |this, _, cx| {
                    this.shuffle_as(
                        SmartShuffle {
                            fresh_first: !smart.fresh_first,
                            ..smart
                        },
                        cx,
                    );
                },
            );
    }

    menu.apart().does(
        Icon::Settings,
        words::transport::shuffle_settings(),
        |this, _, cx| {
            this.set_pane(Pane::Settings, cx);
            this.show_settings(SettingsCategory::Playback, cx);
        },
    )
}

fn shuffled_as(style: ShuffleStyle) -> &'static str {
    match style {
        ShuffleStyle::Random => words::transport::random(),
        ShuffleStyle::Smart => words::transport::smart_shuffle(),
        ShuffleStyle::Albums => words::transport::album_by_album(),
    }
}

fn sleep_menu(at: Point<Pixels>, sleeping: Option<Asleep>) -> Menu {
    let mut menu = Menu::at(at);

    for minutes in SLEEP_MINUTES {
        menu = menu.does(
            Icon::Sleep,
            words::transport::minutes(minutes),
            move |this, _, cx| {
                this.send(
                    Command::SleepUntil(Some(Until::After(Duration::from_secs(
                        minutes * SECONDS_A_MINUTE,
                    )))),
                    cx,
                );
            },
        );
    }

    menu = menu
        .apart()
        .does(
            Icon::Tracks,
            words::transport::end_of_track(),
            |this, _, cx| {
                this.send(Command::SleepUntil(Some(Until::EndOfTrack)), cx);
            },
        )
        .does(
            Icon::Queue,
            words::transport::end_of_queue(),
            |this, _, cx| {
                this.send(Command::SleepUntil(Some(Until::EndOfQueue)), cx);
            },
        );

    if sleeping.is_none() {
        return menu;
    }

    menu.apart()
        .does(Icon::Close, words::transport::sleep_off(), |this, _, cx| {
            this.send(Command::SleepUntil(None), cx);
        })
}

pub(crate) fn speed_menu(at: Point<Pixels>, chosen: PlaybackSpeed) -> Menu {
    let mut menu = Menu::at(at);

    for preset in Speed::PRESETS {
        menu = menu.chooses(
            format::speed(preset),
            chosen.speed == preset,
            move |this, _, cx| this.set_speed(preset, cx),
        );
    }

    menu = menu
        .apart()
        .slides_the_speed(words::transport::custom_speed())
        .apart();
    for pitch in SpeedPitch::ALL {
        menu = menu.chooses(pitched(pitch), chosen.pitch == pitch, move |this, _, cx| {
            this.set_speed_pitch(pitch, cx);
        });
    }
    menu
}

fn pitched(pitch: SpeedPitch) -> &'static str {
    match pitch {
        SpeedPitch::Kept => words::transport::pitch_kept(),
        SpeedPitch::Tape => words::transport::pitch_tape(),
    }
}

fn speed_says(speed: SpeedState) -> SharedString {
    if speed.held {
        return SharedString::new_static(words::transport::speed_held());
    }
    if speed.chosen.speed.is_normal() {
        return SharedString::new_static(words::transport::speed_normal());
    }
    SharedString::from(words::transport::speed_at(format::speed(
        speed.chosen.speed,
    )))
}

fn sleep_reading(asleep: Asleep) -> SharedString {
    match asleep.until {
        Until::After(_) => {
            SharedString::from(format::counting_down(asleep.left.unwrap_or_default()))
        }
        Until::EndOfTrack => SharedString::new_static(words::transport::end_of_track_reading()),
        Until::EndOfQueue => SharedString::new_static(words::transport::end_of_queue_reading()),
    }
}

fn sleeping_says(sleeping: Option<Asleep>) -> &'static str {
    match sleeping {
        None => words::transport::set_a_sleep_timer(),
        Some(Asleep {
            until: Until::After(_),
            ..
        }) => words::transport::sleep_timer_running(),
        Some(Asleep {
            until: Until::EndOfTrack,
            ..
        }) => words::transport::stops_at_the_end_of_the_track(),
        Some(Asleep {
            until: Until::EndOfQueue,
            ..
        }) => words::transport::stops_at_the_end_of_the_queue(),
    }
}

fn shuffling(shuffle: bool) -> String {
    if shuffle {
        words::transport::shuffle_is_on(keymap::hinted(KeyAction::Shuffle))
    } else {
        words::transport::shuffle_is_off(keymap::hinted(KeyAction::Shuffle))
    }
}

fn repeating(repeat: RepeatMode) -> String {
    match repeat {
        RepeatMode::Off => words::transport::repeat_is_off(keymap::hinted(KeyAction::Repeat)),
        RepeatMode::Queue => {
            words::transport::repeating_the_queue(keymap::hinted(KeyAction::Repeat))
        }
        RepeatMode::Track => {
            words::transport::repeating_the_track(keymap::hinted(KeyAction::Repeat))
        }
    }
}

fn lit(glyph: Icon, colour: u32, active: bool) -> Svg {
    let drawn = icons::icon(glyph, theme::toggle_icon(), colour);
    if active {
        drawn
    } else {
        icons::lit_on_hover(drawn, CONTROL_GROUP)
    }
}

fn clock(reading: String) -> Div {
    kit::figure(reading)
        .flex_none()
        .min_w(px(theme::clock_width()))
        .text_color(rgb(theme::faint()))
}

fn bar_inset() -> f32 {
    (theme::transport_height() - theme::now_playing_cover()) / 2.0
}

fn signal_quality(quality: String) -> Div {
    kit::figure(quality)
        .text_color(rgb(theme::faint()))
        .group_hover(SIGNAL_GROUP, |quality| {
            quality.text_color(rgb(theme::muted()))
        })
}

pub(crate) fn along(duration: Frames, fraction: f32) -> Frames {
    let reached = (duration.get() as f64 * f64::from(fraction.clamp(0.0, 1.0))) as u64;
    Frames(reached.min(duration.get()))
}

fn titled_by(title: &str, artist: &str) -> SharedString {
    let app = crate::app::WINDOW_TITLE;
    match (title.trim(), artist.trim()) {
        ("", _) => SharedString::new_static(app),
        (title, "") => format!("{title} · {app}").into(),
        (title, artist) => format!("{title} — {artist} · {app}").into(),
    }
}

fn nothing_playing() -> Playing {
    Playing {
        track: None,
        favourite: false,
        title: SharedString::new_static(words::transport::nothing_playing()),
        artist: SharedString::new_static(words::transport::pick_a_track()),
        artist_id: None,
        album: None,
        codec: None,
        cover: Cover::default(),
        heard: None,
    }
}

fn what_plays_menu(
    root: &mut RootView,
    at: Point<Pixels>,
    cover: Option<Magnified>,
    cx: &mut Context<RootView>,
) -> Menu {
    let PlayingNow {
        album,
        artist,
        track,
        favourite,
    } = root.playing_now(cx);
    let file = root.playing_file(cx);
    let row = root.player.read(cx).state().current;
    let marks = match track {
        None => None,
        Some(track) => match root.marks_held(track, cx) {
            Some(marks) => Some((track, marks)),
            None => return Menu::at(at).awaiting_the_marks_of(track),
        },
    };

    let explored = track
        .is_none()
        .then(|| {
            file.as_ref()
                .and_then(|(location, _)| root.server.read(cx).explored_offer(location).cloned())
        })
        .flatten();

    Menu::at(at)
        .when_some(cover, |menu, seen| {
            menu.does(Icon::Albums, words::menu::magnify(), move |this, _, cx| {
                this.magnify(seen.clone(), cx);
            })
        })
        .does(Icon::Inspector, words::menu::inspect(), |this, _, cx| {
            this.set_pane(Pane::Inspector, cx);
        })
        .when_some(explored, |menu, offer| {
            menu.does(
                Icon::Download,
                words::transport::download_to_library(),
                move |this, _, cx| {
                    this.download_explored(&offer, cx);
                },
            )
        })
        .apart()
        .when_some(track, |menu, track| {
            menu.favours(Favoured::Track(track), favourite)
        })
        .when_some(marks.zip(row), |menu, ((track, marks), row)| {
            menu.apart().marks(track, &marks, &row)
        })
        .reaches(track, album, artist)
        .apart()
        .when_some(track, Menu::shares)
        .when_some(file, |menu, (location, names)| {
            menu.offers_the_file(&location, names)
        })
}

fn opens_what_plays_menu(named: Stateful<Div>, cx: &mut Context<RootView>) -> Stateful<Div> {
    menu::opens_a_menu(
        named,
        |this, at, cx| what_plays_menu(this, at, None, cx),
        cx,
    )
}

pub(crate) fn copied_on_a_right_click(named: Stateful<Div>, name: SharedString) -> Stateful<Div> {
    if name.trim().is_empty() {
        return named;
    }
    named.on_mouse_down(MouseButton::Right, move |_, _, cx| {
        cx.stop_propagation();
        clipboard::copy(name.to_string(), cx);
        toast::tell(
            Notice::Done(words::transport::on_the_clipboard(name.as_ref())),
            cx,
        );
    })
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, thread};

    use gpui::TestAppContext;
    use resonate_core::{ChannelLayout, SampleFormat, ZoneId};
    use resonate_engine::TrackState;
    use resonate_library::{Library, Raster};

    use super::*;
    use crate::{
        driven::{Driven, Folder},
        models::picture_of,
        views::spoken::node_of,
    };

    #[test]
    fn one_wheel_notch_is_one_step_of_the_volume_though_gpui_hands_it_over_as_three_lines() {
        let a_wheel_notch = ScrollDelta::Lines(gpui::point(0.0, LINES_A_WHEEL_NOTCH));
        let a_touchpad_notch = ScrollDelta::Pixels(gpui::point(px(0.0), px(PIXELS_A_NOTCH)));
        let down_a_notch = ScrollDelta::Lines(gpui::point(0.0, -LINES_A_WHEEL_NOTCH));

        assert_eq!(notches_turned(a_wheel_notch) * VOLUME_A_NOTCH, 0.05);
        assert_eq!(notches_turned(a_touchpad_notch) * VOLUME_A_NOTCH, 0.05);
        assert_eq!(notches_turned(down_a_notch) * VOLUME_A_NOTCH, -0.05);
    }

    #[gpui::test]
    fn the_playback_bar_names_its_buttons_and_says_which_are_on_to_a_reader(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        );

        let root = driven.root.clone();

        let spoken = driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                spoken::listened_to(true);
                [
                    node_of(&root.step(
                        "previous",
                        Icon::Previous,
                        words::transport::previous_hint(keymap::hinted(KeyAction::Previous)),
                        Command::Previous,
                        cx,
                    )),
                    node_of(&root.play_button(false, cx)),
                    node_of(&root.play_button(true, cx)),
                    node_of(&root.step(
                        "next",
                        Icon::Next,
                        words::transport::next_hint(keymap::hinted(KeyAction::Next)),
                        Command::Next,
                        cx,
                    )),
                    node_of(&root.toggle(
                        "shuffle",
                        words::transport::shuffle(),
                        Icon::Shuffle,
                        shuffling(true),
                        true,
                    )),
                    node_of(&root.queue_button(cx)),
                    node_of(&root.sleep_button(None, cx)),
                ]
            })
        });
        let named: Vec<_> = spoken
            .iter()
            .map(|node| {
                let node = node.as_ref().expect("every bar control is a node");

                assert_eq!(node.role(), Role::Button);
                node.label().map(str::to_owned)
            })
            .collect();

        assert_eq!(
            named,
            [
                "Previous track",
                "Play",
                "Pause",
                "Next track",
                "Shuffle",
                "Queue",
                "Set a sleep timer"
            ]
            .map(|label| Some(label.to_owned()))
        );
        assert_eq!(
            spoken[4].as_ref().and_then(|shuffle| shuffle.toggled()),
            Some(gpui::Toggled::True)
        );
        assert_eq!(
            spoken[5].as_ref().and_then(|queue| queue.toggled()),
            Some(gpui::Toggled::False)
        );
    }

    fn opening(playback: PlaybackState) -> PlayerState {
        PlayerState {
            playback,
            queue_position: Some(0),
            queue_len: 2,
            ..PlayerState::default()
        }
    }

    fn sounding(id: u64) -> PlayerState {
        let rate = SampleRate::HZ_44100;

        PlayerState {
            playback: PlaybackState::Playing,
            current: Some(TrackState {
                id: TrackId::new(id).expect("a track id is not zero"),
                source: StreamSpec::new(rate, ChannelLayout::Stereo, SampleFormat::S16),
                position: Frames::ZERO,
                duration: None,
                looped: None,
            }),
            ..opening(PlaybackState::Playing)
        }
    }

    struct Panel {
        shown: Option<(String, bool)>,
        leaving: Option<(String, bool)>,
        handed_over: u64,
        signal_held: bool,
    }

    impl Panel {
        fn title(&self) -> Option<&str> {
            self.shown.as_ref().map(|(title, _)| title.as_str())
        }

        fn leaving_title(&self) -> Option<&str> {
            self.leaving.as_ref().map(|(title, _)| title.as_str())
        }

        fn is_idle(&self) -> bool {
            self.shown.as_ref().is_some_and(|(_, idle)| *idle)
        }
    }

    fn the_panel(root: &RootView, _: &App) -> Panel {
        let handovers = root.handovers.borrow();
        let said = |(playing, idle): &(Rc<Playing>, bool)| (playing.title.to_string(), *idle);

        Panel {
            shown: handovers.song.shown().map(said),
            leaving: handovers.song.leaving().map(|leaving| said(&leaving.what)),
            handed_over: handovers.song.serial(),
            signal_held: handovers.signal.is_some(),
        }
    }

    fn cover_held(driven: &mut Driven, drawn: Face, expected: bool) -> Option<Magnified> {
        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, _| {
                root.held_through_a_change(drawn, expected)
                    .map(|(_, magnified)| magnified)
            })
        })
    }

    fn panels_over(driven: &mut Driven, states: &[PlayerState]) -> Vec<Panel> {
        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                states
                    .iter()
                    .map(|state| {
                        root.now_playing_panel(state, None, None, cx);
                        the_panel(root, cx)
                    })
                    .collect()
            })
        })
    }

    fn panel_drawn_over(driven: &mut Driven, states: &[PlayerState]) -> Vec<(bool, Option<bool>)> {
        panels_over(driven, states)
            .iter()
            .map(|panel| {
                (
                    panel.is_idle(),
                    panel.leaving.as_ref().map(|(_, idle)| *idle),
                )
            })
            .collect()
    }

    fn an_album_by_a_band(folder: &Folder) -> Vec<PathBuf> {
        ["Slow Water", "Paper Boats", "Harbour Lights"]
            .into_iter()
            .map(|title| {
                folder.tagged(
                    &format!("{title}.wav"),
                    4,
                    &[
                        (b"INAM", title),
                        (b"IART", "Example Band"),
                        (b"IPRD", "Low Tide"),
                    ],
                )
            })
            .collect()
    }

    fn opened_over(cx: &mut TestAppContext, folder: &Folder) -> Driven {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, folder);
        Driven::opened_in(cx, library, folder)
    }

    fn resolved_now(driven: &mut Driven) -> Rc<Playing> {
        driven.root.update(&mut driven.cx, |root, cx| {
            let model = root.player.read(cx);
            let state = model.state().clone();
            let digest = model.digest();

            root.playing(&state, digest.as_deref(), cx)
        })
    }

    #[gpui::test]
    fn a_skip_hands_the_panel_over_from_the_song_left_and_lets_it_go_once_the_handover_is_out(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let album = an_album_by_a_band(&folder);

        let mut driven = opened_over(cx, &folder);

        driven.play(&album);
        driven.until(|root, cx| the_panel(root, cx).title() == Some("Slow Water"));

        let before = driven.read(the_panel);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.send(Command::Next, cx);
        });
        driven.until(|root, cx| {
            let panel = the_panel(root, cx);
            panel.title() == Some("Paper Boats") && panel.leaving_title() == Some("Slow Water")
        });

        let during = driven.read(the_panel);

        driven.until(|root, cx| the_panel(root, cx).leaving.is_none());

        let after = driven.read(the_panel);

        assert_eq!(
            during.handed_over,
            before.handed_over + 1,
            "the skip was not one song change"
        );
        assert_eq!(during.leaving, Some(("Slow Water".to_owned(), false)));
        assert_eq!(after.shown, Some(("Paper Boats".to_owned(), false)));
        assert_eq!(after.handed_over, during.handed_over);
        assert!(after.signal_held);
        assert_eq!(
            driven.cx.window_title().as_deref(),
            Some("Paper Boats — Example Band · Resonate")
        );
    }

    #[gpui::test]
    fn a_zone_switch_hands_the_panel_over_and_titles_the_window_by_the_zone_shown(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let album = an_album_by_a_band(&folder);

        let mut driven = opened_over(cx, &folder);

        driven.play(&album);
        driven.until(|root, cx| the_panel(root, cx).title() == Some("Slow Water"));

        let playing = driven.read(the_panel);
        let titled_playing = driven.cx.window_title();

        driven
            .root
            .update(&mut driven.cx, |root, cx| root.add_a_zone(cx));
        driven.until(|root, cx| {
            root.zones.read(cx).switcher().shown().len() == 2 && the_panel(root, cx).is_idle()
        });

        let elsewhere = driven.read(the_panel);
        let titled_elsewhere = driven.cx.window_title();

        driven.root.update(&mut driven.cx, |root, cx| {
            root.show_zone(ZoneId::FIRST, cx);
        });
        driven.until(|root, cx| !the_panel(root, cx).is_idle());

        let back = driven.read(the_panel);
        let titled_back = driven.cx.window_title();

        assert_eq!(elsewhere.handed_over, playing.handed_over + 1);
        assert_eq!(
            elsewhere.leaving_title(),
            Some("Slow Water"),
            "the song shown before the switch did not leave the panel"
        );
        assert!(!elsewhere.signal_held);
        assert_eq!(back.handed_over, elsewhere.handed_over + 1);
        assert_eq!(back.title(), Some("Slow Water"));
        assert!(back.signal_held);
        assert_eq!(
            titled_playing.as_deref(),
            Some("Slow Water — Example Band · Resonate")
        );
        assert_eq!(titled_elsewhere.as_deref(), Some("Resonate"));
        assert_eq!(titled_back, titled_playing);
    }

    #[gpui::test]
    fn the_song_and_its_signal_path_are_held_while_the_next_opens_and_let_go_at_a_stop(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        );

        let panels = panels_over(
            &mut driven,
            &[
                opening(PlaybackState::Buffering),
                sounding(1),
                opening(PlaybackState::Buffering),
                opening(PlaybackState::Paused),
                opening(PlaybackState::Stopped),
            ],
        );
        let sounded = panels[1].shown.clone();

        assert!(panels[0].is_idle());
        assert!(
            !panels[0].signal_held,
            "a signal path was drawn before any song sounded"
        );
        assert!(sounded.as_ref().is_some_and(|(_, idle)| !idle));
        assert!(panels[1..4].iter().all(|panel| panel.signal_held));
        assert!(
            panels[2..4].iter().all(|panel| panel.shown == sounded),
            "the song was not held while the next opened"
        );
        assert_eq!(panels[3].handed_over, panels[1].handed_over);
        assert!(panels[4].is_idle());
        assert!(!panels[4].signal_held, "the signal path outlived the stop");
    }

    #[gpui::test]
    fn the_last_cover_is_held_while_the_next_is_unknown_until_it_is_known_absent_or_the_hold_is_out(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        );

        let art = picture_of(Raster {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
        })
        .expect("a pixel is a picture");
        let album = Magnified::Album(AlbumId::new(1).expect("an album id is not zero"));

        let drawn = || Some((Arc::clone(&art), album.clone()));

        let shown = cover_held(&mut driven, drawn(), true);
        let unknown = cover_held(&mut driven, None, true);
        let absent = cover_held(&mut driven, None, false);
        let after_absent = cover_held(&mut driven, None, true);

        assert_eq!(shown, Some(album.clone()));
        assert_eq!(unknown, Some(album.clone()), "the cover was let go at once");
        assert_eq!(absent, None, "a cover known absent was still held");
        assert_eq!(after_absent, None);

        cover_held(&mut driven, drawn(), true);
        cover_held(&mut driven, None, true);
        thread::sleep(COVER_HELD_FOR);

        assert_eq!(
            cover_held(&mut driven, None, true),
            None,
            "the cover was held past its hold"
        );
    }

    #[gpui::test]
    fn the_song_resolved_stands_across_a_read_that_left_it_and_is_resolved_again_once_favoured(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        an_album_by_a_band(&folder);

        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, &folder);

        let slow_water: Vec<_> = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the tracks read")
            .into_iter()
            .filter(|track| track.title == "Slow Water")
            .map(|track| QueueItem {
                id: track.id,
                location: track.location,
                span: track.span,
            })
            .collect();
        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.send(
                Command::Insert {
                    items: slow_water,
                    at: Placement::Queued,
                    play: true,
                },
                cx,
            );
        });
        driven.until(|root, cx| the_panel(root, cx).title() == Some("Slow Water"));

        let first = resolved_now(&mut driven);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.library
                .update(cx, |library, cx| library.reload_playlists(cx));
        });
        driven.settle();

        let again = resolved_now(&mut driven);
        let track = again.track.expect("the song playing is a catalog's");

        driven.root.update(&mut driven.cx, |root, cx| {
            root.library.update(cx, |library, cx| {
                library.favour(Favoured::Track(track), true, cx)
            });
        });
        driven.settle();

        let favoured = resolved_now(&mut driven);

        assert!(
            Rc::ptr_eq(&first, &again),
            "a read that left the song resolved it again"
        );
        assert!(!first.favourite);
        assert!(favoured.favourite, "a favourite was not shown");
    }

    #[gpui::test]
    fn a_queues_first_song_opening_leaves_the_panel_idle_and_arrives_as_from_idle(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        );

        let drawn = panel_drawn_over(
            &mut driven,
            &[
                opening(PlaybackState::Buffering),
                opening(PlaybackState::Paused),
                sounding(1),
            ],
        );

        assert_eq!(
            drawn[..2],
            [(true, None), (true, None)],
            "a first song opening drew the panel as a song"
        );
        assert_eq!(
            drawn[2],
            (false, Some(true)),
            "the first song arrived as from a song named Nothing playing"
        );
    }

    #[gpui::test]
    fn a_song_opening_after_another_holds_the_last_and_after_a_stop_opens_idle(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        );

        let drawn = panel_drawn_over(
            &mut driven,
            &[
                sounding(1),
                opening(PlaybackState::Buffering),
                sounding(2),
                opening(PlaybackState::Stopped),
                opening(PlaybackState::Buffering),
            ],
        );

        assert!(
            !drawn[1].0,
            "the last song was let go while the next opened"
        );
        assert_eq!(drawn[2], (false, Some(false)));
        assert!(drawn[3].0);
        assert!(
            drawn[4].0,
            "a song played before the stop was held as the next queue opened"
        );
    }

    #[test]
    fn the_window_is_titled_by_what_plays_and_by_the_app_where_nothing_does() {
        assert_eq!(
            titled_by("Slow Water", "Example Band"),
            "Slow Water — Example Band · Resonate"
        );
        assert_eq!(titled_by("Slow Water", " "), "Slow Water · Resonate");
        assert_eq!(titled_by("", "Example Band"), "Resonate");
    }

    #[test]
    fn a_release_at_the_rails_end_lands_on_the_length_however_long_the_track() {
        for length in [1, 44_100, 1 << 24, (1 << 24) + 1, 16_777_219, 400_000_000] {
            let duration = Frames(length);

            assert_eq!(along(duration, 1.0), duration);
            assert_eq!(along(duration, 1.5), duration);
            assert_eq!(along(duration, -0.5), Frames::ZERO);
            assert!(along(duration, 0.999_999_94) <= duration);
        }

        assert_eq!(along(Frames(1_000), 0.5), Frames(500));
    }
}
