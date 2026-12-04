use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Div, MouseMoveEvent, ObjectFit, Pixels, SharedString, Size, Stateful,
    Task, Window, div, img, prelude::*, px, rgb,
};
use resonate_core::{AlbumId, ZoneId};
use resonate_engine::{Command, Tapped};

use crate::{
    Drawn, Notice,
    icons::Icon,
    keymap::{self, KeyAction},
    models::Picture,
    motion::{self, Handover},
    theme, toast,
    views::{
        chrome,
        kit::{self, Casts as _},
        root::{Magnified, RootView, cover_rounding},
        spoken::Spoken,
        transport::{Playing, between_songs, handed_over},
    },
    words,
};

const ROWS_OF_AN_ALBUM_AT_LEAST: usize = 2;

const ROWS_OF_AN_ALBUM_AT_MOST: usize = 200;

const STAGE_GAP: f32 = 56.0;

const STAGE_INSET: f32 = 64.0;

const WORDS_AT_MOST: f32 = 640.0;

const LYRICS_ABOVE: f32 = 28.0;

const STACKED_BELOW: f32 = 1.15;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stirred {
    since: Option<Instant>,
    at: Option<Instant>,
}

impl Stirred {
    pub(crate) fn stirred(self, now: Instant) -> Self {
        let since = match self.since {
            Some(since) if self.lingers(now) => since,
            _ => now,
        };

        Self {
            since: Some(since),
            at: Some(now),
        }
    }

    fn lingers(self, now: Instant) -> bool {
        self.at
            .is_some_and(|at| now.saturating_duration_since(at) < motion::STIRRED_LINGERS)
    }

    pub(crate) fn begins_to_leave_after(self, now: Instant) -> Option<Duration> {
        let at = self.at?;
        let leaves = at + motion::STIRRED_LINGERS.saturating_sub(motion::LEAVES_OVER);

        Some(leaves.saturating_duration_since(now))
    }

    pub(crate) fn presence(self, now: Instant, reduced: bool) -> f32 {
        let (Some(since), Some(at)) = (self.since, self.at) else {
            return 0.0;
        };

        if reduced {
            let still_shown = self
                .begins_to_leave_after(now)
                .is_some_and(|left| !left.is_zero());

            return if still_shown { 1.0 } else { 0.0 };
        }

        let arrived =
            now.saturating_duration_since(since).as_secs_f32() / motion::ARRIVES_OVER.as_secs_f32();
        let left = motion::STIRRED_LINGERS
            .saturating_sub(now.saturating_duration_since(at))
            .as_secs_f32()
            / motion::LEAVES_OVER.as_secs_f32();

        motion::settling(arrived.min(left).clamp(0.0, 1.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Weighed {
    pub(crate) zone: ZoneId,
    pub(crate) album: bool,
    pub(crate) shuffled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShuffleSet {
    pub(crate) zone: ZoneId,
    pub(crate) on: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OnePiece {
    holding: Option<ZoneId>,
    taken_from: Option<ZoneId>,
}

impl OnePiece {
    pub(crate) fn weigh(&mut self, open: bool, now: Weighed) -> Vec<ShuffleSet> {
        let holds = open && now.album;
        let mut set = Vec::new();

        if let Some(taken) = self.taken_from.filter(|taken| !holds || *taken != now.zone) {
            set.push(ShuffleSet {
                zone: taken,
                on: true,
            });
            self.taken_from = None;
        }
        if holds && now.shuffled {
            set.push(ShuffleSet {
                zone: now.zone,
                on: false,
            });
            self.taken_from = Some(now.zone);
        }
        self.holding = holds.then_some(now.zone);
        set
    }

    pub(crate) fn holds(self, zone: ZoneId) -> bool {
        self.holding == Some(zone)
    }

    const fn holds_anything(self) -> bool {
        self.holding.is_some() || self.taken_from.is_some()
    }
}

pub(crate) fn one_album(albums: impl IntoIterator<Item = Option<AlbumId>>) -> Option<AlbumId> {
    let mut albums = albums.into_iter();

    let first = albums.next()??;
    let mut rows = 1;

    for album in albums {
        if album != Some(first) {
            return None;
        }
        rows += 1;
    }

    (rows >= ROWS_OF_AN_ALBUM_AT_LEAST).then_some(first)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Screen {
    #[default]
    Untouched,
    Filled,
    FoundFull,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct QueueRead {
    zone: ZoneId,
    rows: u64,
    album: Option<AlbumId>,
}

#[derive(Clone, PartialEq)]
struct SongWords {
    title: SharedString,
    artist: SharedString,
    album: Option<SharedString>,
}

impl SongWords {
    fn of(playing: &Playing) -> Self {
        Self {
            title: playing.title.clone(),
            artist: playing.artist.clone(),
            album: playing.album.clone(),
        }
    }
}

#[derive(Default)]
pub(crate) struct ListeningView {
    open: bool,
    screen: Screen,
    stirred: Stirred,
    pointed: bool,
    resting: Option<Task<()>>,
    one_piece: OnePiece,
    read: Option<QueueRead>,
    covers: Handover<Option<Magnified>, Option<Picture>>,
    words: Handover<SongWords, SongWords>,
}

impl ListeningView {
    pub(crate) const fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn holds_the_shuffle_of(&self, zone: ZoneId) -> bool {
        self.one_piece.holds(zone)
    }

    fn opened(&mut self, now: Instant) {
        self.open = true;
        self.stirred = Stirred::default().stirred(now);
        self.pointed = false;
    }

    fn closed(&mut self) {
        self.open = false;
        self.pointed = false;
        self.resting = None;
    }

    fn screen_to_settle(&mut self, full: bool) -> bool {
        let (settled, toggles) = match (self.open, self.screen) {
            (true, Screen::Untouched) if full => (Screen::FoundFull, false),
            (true, Screen::Untouched) => (Screen::Filled, true),
            (false, Screen::Filled) => (Screen::Untouched, full),
            (false, Screen::FoundFull) => (Screen::Untouched, false),
            (_, held) => (held, false),
        };

        self.screen = settled;
        toggles
    }
}

impl RootView {
    pub(crate) fn toggle_the_listening_view(&mut self, cx: &mut Context<Self>) {
        if !self.close_the_listening_view(cx) {
            self.open_the_listening_view(cx);
        }
    }

    pub(crate) fn open_the_listening_view(&mut self, cx: &mut Context<Self>) {
        if self.listening_view.read(cx).is_open() {
            return;
        }

        let now = Instant::now();

        self.close_the_menu(cx);
        self.listening_view.update(cx, |view, _| view.opened(now));
        self.rest_the_transport_later(cx);
        self.hold_the_album_whole(cx);
        cx.notify();
    }

    pub(crate) fn close_the_listening_view(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.listening_view.read(cx).is_open() {
            return false;
        }

        self.listening_view.update(cx, |view, _| view.closed());
        self.hold_the_album_whole(cx);
        cx.notify();
        true
    }

    pub(crate) fn settle_the_screen(&mut self, window: &Window, cx: &mut Context<Self>) {
        let full = window.is_fullscreen();
        let toggles = self
            .listening_view
            .update(cx, |view, _| view.screen_to_settle(full));

        if toggles {
            window.toggle_fullscreen();
        }
    }

    pub(crate) fn hold_the_album_whole(&mut self, cx: &mut Context<Self>) {
        let (open, holds) = {
            let view = self.listening_view.read(cx);
            (view.is_open(), view.one_piece.holds_anything())
        };

        if !open && !holds {
            return;
        }

        let zone = self.switcher.selected();
        let (rows, shuffled) = {
            let model = self.player.read(cx);
            (model.queued().rows_revision, model.state().shuffle)
        };

        let album = self.album_of_the_queue(zone, rows, cx).is_some();

        let set = self.listening_view.update(cx, |view, _| {
            view.one_piece.weigh(
                open,
                Weighed {
                    zone,
                    album,
                    shuffled,
                },
            )
        });

        for shuffle in set {
            self.send_to(shuffle.zone, Command::SetShuffle(shuffle.on), cx);
        }
    }

    pub(crate) fn refuses_to_shuffle(&self, zone: ZoneId, cx: &mut Context<Self>) -> bool {
        if !self.listening_view.read(cx).holds_the_shuffle_of(zone) {
            return false;
        }

        toast::tell(
            Notice::Noted(words::listening_view::shuffle_held().to_owned()),
            cx,
        );
        true
    }

    fn album_of_the_queue(
        &mut self,
        zone: ZoneId,
        rows: u64,
        cx: &mut Context<Self>,
    ) -> Option<AlbumId> {
        if let Some(read) = self
            .listening_view
            .read(cx)
            .read
            .filter(|read| read.zone == zone && read.rows == rows)
        {
            return read.album;
        }

        let queue = self.player.read(cx).queue();
        let album = if (ROWS_OF_AN_ALBUM_AT_LEAST..=ROWS_OF_AN_ALBUM_AT_MOST).contains(&queue.len())
        {
            self.library.update(cx, |library, _| {
                one_album(
                    queue
                        .iter()
                        .map(|item| library.track_of(item).and_then(|track| track.album_id)),
                )
            })
        } else {
            None
        };

        self.listening_view.update(cx, |view, _| {
            view.read = Some(QueueRead { zone, rows, album });
        });
        album
    }

    fn stir_the_listening_view(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let was = self.listening_view.read(cx).stirred;

        self.listening_view
            .update(cx, |view, _| view.stirred = view.stirred.stirred(now));
        self.rest_the_transport_later(cx);
        if was.presence(now, cx.reduce_motion()) < 1.0 {
            cx.notify();
        }
    }

    fn rest_the_transport_later(&mut self, cx: &mut Context<Self>) {
        if self.listening_view.read(cx).resting.is_some() {
            return;
        }

        let resting = cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some(wait)) = this.update(cx, |this, cx| {
                    let view = this.listening_view.read(cx);
                    let wait = view
                        .stirred
                        .begins_to_leave_after(Instant::now())
                        .filter(|wait| !wait.is_zero() && view.is_open());

                    if wait.is_none() {
                        this.listening_view
                            .update(cx, |view, _| view.resting = None);
                        cx.notify();
                    }
                    wait
                }) else {
                    return;
                };

                cx.background_executor().timer(wait).await;
            }
        });

        self.listening_view
            .update(cx, |view, _| view.resting = Some(resting));
    }

    pub(crate) fn listening_view_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.listening_view.read(cx).is_open();
        let keys = keymap::hinted(KeyAction::ListeningView);

        let (icon, saying) = if open {
            (Icon::Shrink, words::listening_view::close_hint(keys))
        } else {
            (Icon::Expand, words::listening_view::open_hint(keys))
        };

        self.in_the_standing_ring(
            "listening-view",
            kit::icon_button("listening-view", icon, saying),
            |this, _, cx| this.toggle_the_listening_view(cx),
            cx,
        )
    }

    pub(crate) fn listening_view_drawn(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.look_for_lyrics(cx);

        let viewport = window.viewport_size();
        let now = Instant::now();
        let reduced = cx.reduce_motion();
        let right_to_left = resonate_words::spoken().is_right_to_left();

        let held = self.rails.grabbed.is_some()
            || self.menu.is_some()
            || self.listening_view.read(cx).pointed;

        if held {
            self.stir_the_listening_view(cx);
        }

        let presence = self.listening_view.read(cx).stirred.presence(now, reduced);

        if presence > 0.0 && presence < 1.0 && !reduced {
            window.request_animation_frame();
        }

        let (state, digest, tapped) = {
            let model = self.player.read(cx);
            (model.state().clone(), model.digest(), model.tap())
        };
        let idle = state.current.is_none() && !between_songs(&state);
        let marked = matches!(tapped, Tapped::Markers);

        let stage = if idle {
            kit::empty(
                Icon::Expand,
                words::listening_view::nothing_playing(),
                Some(words::listening_view::play_to_fill()),
            )
        } else {
            let playing = self.playing(&state, digest.as_deref(), cx);

            self.listening_stage(&playing, viewport, right_to_left, now, cx)
        };
        let band = (!idle && !marked).then(|| {
            div()
                .flex_none()
                .w_full()
                .h(theme::listening_band(viewport))
                .px(px(STAGE_INSET))
                .child(self.visualiser.clone())
        });
        let transport = (presence > 0.0).then(|| {
            div()
                .id("listening-transport")
                .debug_selector(|| "listening-transport".to_owned())
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .opacity(presence)
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    let hovered = *hovered;

                    this.listening_view
                        .update(cx, |view, _| view.pointed = hovered);
                    cx.notify();
                }))
                .child(self.transport(chrome::rounded_within_the_frame(window), cx))
        });

        div()
            .id("listening-stage")
            .debug_selector(|| "listening-stage".to_owned())
            .regioned(words::listening_view::the_view())
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .bg(rgb(theme::background()))
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                this.stir_the_listening_view(cx);
            }))
            .child(stage)
            .children(band)
            .children(transport)
            .into_any_element()
    }

    fn listening_stage(
        &mut self,
        playing: &Playing,
        viewport: Size<Pixels>,
        right_to_left: bool,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let side = theme::listening_cover(viewport);
        let stacked = f32::from(viewport.width) < f32::from(viewport.height) * STACKED_BELOW;

        let cover = self.listening_cover(playing, side, now, cx);
        let words = self.listening_words(playing, stacked, now, cx);

        div()
            .flex()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .items_center()
            .justify_center()
            .gap(px(STAGE_GAP))
            .p(px(STAGE_INSET))
            .when(stacked, Styled::flex_col)
            .when(!stacked && right_to_left, Styled::flex_row_reverse)
            .child(cover)
            .child(words)
            .into_any_element()
    }

    fn listening_cover(
        &mut self,
        playing: &Playing,
        side: Pixels,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> Div {
        let drawn = playing
            .cover
            .pictured()
            .and_then(|pictured| self.drawn_cover(pictured, Drawn::OnThePage, cx));
        let (face, key) = match drawn {
            Some((art, magnified)) => (
                self.magnified_art(&magnified, cx).or(Some(art)),
                Some(magnified),
            ),
            None => (None, None),
        };

        let (serial, leaving) = self.listening_view.update(cx, |view, _| {
            view.covers.show(key, face.clone(), now);
            (
                view.covers.serial(),
                view.covers.leaving().map(|leaving| leaving.what.clone()),
            )
        });
        let handing = leaving.is_some();

        div()
            .relative()
            .flex_none()
            .size(side)
            .rounded(px(cover_rounding(f32::from(side))))
            .overflow_hidden()
            .bg(rgb(theme::raised()))
            .casting(kit::Cast::Long)
            .when_some(leaving, |frame, left| {
                frame.child(listening_face(left, side).absolute().top_0().left_0())
            })
            .child(handed_over(
                listening_face(face, side),
                ("listening-cover", serial),
                handing,
                motion::arriving_opacity,
            ))
    }

    fn listening_words(
        &mut self,
        playing: &Playing,
        stacked: bool,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = SongWords::of(playing);
        let (serial, leaving) = self.listening_view.update(cx, |view, _| {
            view.words.show(shown.clone(), shown.clone(), now);
            (
                view.words.serial(),
                view.words.leaving().map(|leaving| leaving.what.clone()),
            )
        });
        let handing = leaving.is_some();
        let lyrics = self.lit_lyrics(cx);

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .max_w(px(WORDS_AT_MOST))
            .when(stacked, |words| words.items_center().text_center())
            .child(
                div()
                    .relative()
                    .when_some(leaving, |song, left| {
                        song.child(handed_over(
                            song_words(&left).absolute().top_0().left_0().right_0(),
                            ("listening-words-leaving", serial),
                            true,
                            motion::leaving_opacity,
                        ))
                    })
                    .child(handed_over(
                        song_words(&shown),
                        ("listening-words", serial),
                        handing,
                        motion::arriving_opacity,
                    )),
            )
            .when_some(lyrics, |words, lyrics| {
                words.child(div().pt(px(LYRICS_ABOVE)).child(lyrics))
            })
    }
}

fn listening_face(face: Option<Picture>, side: Pixels) -> Div {
    let drawn = div().size(side).flex().items_center().justify_center();

    match face {
        Some(art) => drawn.child(img(art).size(side).object_fit(ObjectFit::Cover)),
        None => drawn
            .bg(rgb(theme::raised()))
            .child(kit::uncovered_mark(f32::from(side))),
    }
}

fn song_words(song: &SongWords) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_size(px(theme::text_title()))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(theme::text()))
                .child(song.title.clone()),
        )
        .child(
            div()
                .text_size(px(theme::text_lg()))
                .text_color(rgb(theme::muted()))
                .child(song.artist.clone()),
        )
        .when_some(song.album.clone(), |words, album| {
            words.child(
                div()
                    .text_size(px(theme::text_base()))
                    .text_color(rgb(theme::faint()))
                    .child(album),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(id: u64) -> Option<AlbumId> {
        Some(AlbumId::new(id).expect("a non-zero id"))
    }

    #[test]
    fn a_queue_of_one_album_is_that_album_and_anything_else_is_none() {
        assert_eq!(one_album([album(3), album(3), album(3)]), album(3));
        assert_eq!(one_album([album(3), album(4)]), None);
        assert_eq!(one_album([album(3), None]), None);
        assert_eq!(one_album([None, None]), None);
        assert_eq!(one_album([album(3)]), None);
        assert_eq!(one_album([]), None);
    }

    fn weighed(zone: ZoneId, album: bool, shuffled: bool) -> Weighed {
        Weighed {
            zone,
            album,
            shuffled,
        }
    }

    #[test]
    fn opening_over_a_shuffled_album_takes_the_shuffle_and_closing_gives_it_back() {
        let zone = ZoneId::FIRST;
        let mut piece = OnePiece::default();

        let opened = piece.weigh(true, weighed(zone, true, true));

        assert_eq!(opened, [ShuffleSet { zone, on: false }]);
        assert!(piece.holds(zone));

        let unshuffled = piece.weigh(true, weighed(zone, true, false));

        assert!(unshuffled.is_empty());
        assert!(piece.holds(zone));

        let closed = piece.weigh(false, weighed(zone, true, false));

        assert_eq!(closed, [ShuffleSet { zone, on: true }]);
        assert!(!piece.holds(zone));
        assert!(!piece.holds_anything());
    }

    #[test]
    fn an_album_playing_in_order_is_held_whole_and_given_nothing_back() {
        let zone = ZoneId::FIRST;
        let mut piece = OnePiece::default();

        assert!(piece.weigh(true, weighed(zone, true, false)).is_empty());
        assert!(piece.holds(zone));
        assert!(piece.weigh(false, weighed(zone, true, false)).is_empty());
        assert!(!piece.holds(zone));
    }

    #[test]
    fn a_queue_that_is_no_album_is_neither_held_nor_unshuffled() {
        let zone = ZoneId::FIRST;
        let mut piece = OnePiece::default();

        assert!(piece.weigh(true, weighed(zone, false, true)).is_empty());
        assert!(!piece.holds(zone));
    }

    #[test]
    fn a_queue_that_stops_being_an_album_gets_its_shuffle_back_while_the_view_stays_open() {
        let zone = ZoneId::FIRST;
        let mut piece = OnePiece::default();

        piece.weigh(true, weighed(zone, true, true));

        let moved_on = piece.weigh(true, weighed(zone, false, false));

        assert_eq!(moved_on, [ShuffleSet { zone, on: true }]);
        assert!(!piece.holds(zone));
    }

    #[test]
    fn a_shuffle_turned_on_from_elsewhere_while_held_is_turned_off_again() {
        let zone = ZoneId::FIRST;
        let mut piece = OnePiece::default();

        piece.weigh(true, weighed(zone, true, false));

        let again = piece.weigh(true, weighed(zone, true, true));

        assert_eq!(again, [ShuffleSet { zone, on: false }]);

        let closed = piece.weigh(false, weighed(zone, true, false));

        assert_eq!(closed, [ShuffleSet { zone, on: true }]);
    }

    #[test]
    fn showing_another_zone_gives_the_first_its_shuffle_back_and_weighs_the_second() {
        let first = ZoneId::FIRST;
        let second = first.after().expect("a zone after the first");
        let mut piece = OnePiece::default();

        piece.weigh(true, weighed(first, true, true));

        let switched = piece.weigh(true, weighed(second, true, true));

        assert_eq!(
            switched,
            [
                ShuffleSet {
                    zone: first,
                    on: true
                },
                ShuffleSet {
                    zone: second,
                    on: false
                },
            ]
        );
        assert!(piece.holds(second));
        assert!(!piece.holds(first));
    }

    #[test]
    fn the_transport_arrives_lingers_and_leaves_at_the_motion_vocabularys_pace() {
        let start = Instant::now();
        let stirred = Stirred::default().stirred(start);

        assert!(stirred.presence(start, false).abs() < 1e-6);
        assert!((stirred.presence(start + motion::ARRIVES_OVER, false) - 1.0).abs() < 1e-6);

        let leaving_from = start + motion::STIRRED_LINGERS - motion::LEAVES_OVER;

        assert!((stirred.presence(leaving_from, false) - 1.0).abs() < 1e-6);

        let halfway = stirred.presence(leaving_from + motion::LEAVES_OVER / 2, false);

        assert!(halfway > 0.0 && halfway < 1.0, "{halfway}");
        assert!(
            stirred
                .presence(start + motion::STIRRED_LINGERS, false)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn a_pointer_moving_on_keeps_the_transport_and_does_not_fade_it_in_again() {
        let start = Instant::now();
        let stirred = Stirred::default().stirred(start);
        let later = start + motion::STIRRED_LINGERS / 2;

        let moved_on = stirred.stirred(later);

        assert!((moved_on.presence(later, false) - 1.0).abs() < 1e-6);
        assert!(
            (moved_on.presence(later + motion::STIRRED_LINGERS - motion::LEAVES_OVER, false) - 1.0)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn under_reduced_motion_the_transport_is_whole_until_it_would_leave_then_gone() {
        let start = Instant::now();
        let stirred = Stirred::default().stirred(start);
        let leaving_from = start + motion::STIRRED_LINGERS - motion::LEAVES_OVER;

        assert!((stirred.presence(start, true) - 1.0).abs() < 1e-6);
        assert!(stirred.presence(leaving_from, true).abs() < 1e-6);
        assert!(Stirred::default().presence(start, true).abs() < 1e-6);
    }
}
