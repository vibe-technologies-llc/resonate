use std::{num::NonZeroUsize, time::Instant};

use gpui::{
    AnyElement, Context, Div, FontWeight, ObjectFit, Pixels, SharedString, Size, Stateful, Task,
    Window, div, img, prelude::*, px, relative, rgb,
};
use resonate_core::{AlbumId, Ground, ZoneId};
use resonate_engine::Command;

use crate::{
    Drawn, Look, Notice,
    backdrop::{self, Backdrop},
    icons::Icon,
    keymap::{self, KeyAction},
    models::Picture,
    motion::{self, Handover},
    recent::Recent,
    theme, toast,
    views::{
        kit::{self, Casts as _},
        lyrics::{Followed, Presented},
        root::{Magnified, RootView},
        spoken::Spoken,
        transport::{Playing, between_songs, handed_over},
    },
    words,
};

const ROWS_OF_AN_ALBUM_AT_LEAST: usize = 2;

const ROWS_OF_AN_ALBUM_AT_MOST: usize = 200;

const STAGE_GAP: f32 = 56.0;

const STAGE_INSET: f32 = 64.0;

const WORDS_ABOVE: f32 = 32.0;

const CONTROLS_ABOVE: f32 = 28.0;

const STACKED_BELOW: f32 = 1.15;

const BACKDROPS_KEPT: NonZeroUsize = NonZeroUsize::new(32).expect("thirty-two is not zero");

const GLOW_SEEN: u8 = 0xff;

const GLOW_BLURRED_BY: f32 = 0.6;

const SCRIM_OVER_A_DARK_GROUND: u8 = 0x70;

const SCRIM_OVER_A_LIGHT_GROUND: u8 = 0x90;

const COVER_ROUNDED_BY: f32 = 0.035;

const TITLE_LEADING: f32 = 1.15;

const WORDS_LEADING: f32 = 1.3;

const TITLE_ABOVE_THE_BY_LINE: f32 = 6.0;

const BY_LINE_GAP: f32 = 2.0;

const CARD_FILL: u8 = 0x5c;

const CARD_EDGE: u8 = 0x16;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    below: f32,
    column_at_least: f32,
    cover_at_least: f32,
}

impl Room {
    fn of_the_theme() -> Self {
        Self {
            below: theme::listening_below_the_cover(),
            column_at_least: theme::listening_column(),
            cover_at_least: theme::now_playing_cover(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stage {
    stacked: bool,
    carded: bool,
    side: f32,
    column: f32,
}

impl Stage {
    fn of(width: f32, height: f32, carded: bool, room: Room) -> Self {
        let stacked = width < height * STACKED_BELOW;
        let across = STAGE_INSET.mul_add(-2.0, width).max(0.0);
        let down = STAGE_INSET.mul_add(-2.0, height).max(0.0);

        let by_width = if carded && !stacked {
            width * theme::LISTENING_COVER_WIDE
        } else {
            across
        };
        let by_height = if carded && stacked {
            height * theme::LISTENING_COVER_STACKED
        } else {
            down - room.below
        };

        let side = by_width
            .min(by_height)
            .min(theme::LISTENING_COVER_MAX)
            .max(room.cover_at_least);

        Self {
            stacked,
            carded,
            side,
            column: side.max(room.column_at_least.min(across)),
        }
    }

    const fn lyrics_beside(self) -> bool {
        self.carded && !self.stacked
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sought {
    Found,
    Looking,
    LookingQuietly,
    Between,
    Absent,
}

impl Sought {
    const fn of(followed: Option<&Followed>) -> Self {
        let Some(followed) = followed else {
            return Self::Between;
        };

        match followed.look() {
            Look::Found(_) => Self::Found,
            Look::Searching if followed.looks_quietly() => Self::LookingQuietly,
            Look::Searching => Self::Looking,
            Look::Nothing | Look::Missing | Look::Refused => Self::Absent,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Card {
    Sheet,
    Looking,
    Quiet,
    Left,
}

impl Card {
    const fn of(sought: Sought, carded: bool) -> Self {
        match sought {
            Sought::Found => Self::Sheet,
            Sought::Looking if carded => Self::Looking,
            Sought::LookingQuietly | Sought::Between if carded => Self::Quiet,
            Sought::Looking | Sought::LookingQuietly | Sought::Between | Sought::Absent => {
                Self::Left
            }
        }
    }

    const fn stands(self) -> bool {
        !matches!(self, Self::Left)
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

pub(crate) struct ListeningView {
    open: bool,
    screen: Screen,
    one_piece: OnePiece,
    read: Option<QueueRead>,
    carded: bool,
    drifting: Option<Task<()>>,
    drifting_since: Option<Instant>,
    sampling: Option<Magnified>,
    sampled: Recent<Magnified, Option<Backdrop>>,
    backdrops: Handover<Option<Magnified>, Backdrop>,
    covers: Handover<Option<Magnified>, Option<Picture>>,
    words: Handover<SongWords, SongWords>,
}

impl Default for ListeningView {
    fn default() -> Self {
        Self {
            open: false,
            screen: Screen::default(),
            one_piece: OnePiece::default(),
            read: None,
            carded: true,
            drifting: None,
            drifting_since: None,
            sampling: None,
            sampled: Recent::new(BACKDROPS_KEPT),
            backdrops: Handover::default(),
            covers: Handover::default(),
            words: Handover::default(),
        }
    }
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
        self.carded = true;
        self.drifting_since.get_or_insert(now);
    }

    fn closed(&mut self) {
        self.open = false;
        self.drifting = None;
    }

    fn drifted_for(&self, now: Instant, reduced: bool) -> f32 {
        match self.drifting_since {
            Some(since) if !reduced => now.saturating_duration_since(since).as_secs_f32(),
            _ => 0.0,
        }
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

    fn drift_later(&mut self, reduced: bool, cx: &mut Context<Self>) {
        if reduced || self.listening_view.read(cx).drifting.is_some() {
            return;
        }

        let drifting = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(motion::DRIFTS_EVERY).await;

                let Ok(true) = this.update(cx, |this, cx| {
                    let drifts = this.listening_view.read(cx).is_open() && !cx.reduce_motion();

                    if drifts {
                        cx.notify();
                    } else {
                        this.listening_view
                            .update(cx, |view, _| view.drifting = None);
                    }
                    drifts
                }) else {
                    return;
                };
            }
        });

        self.listening_view
            .update(cx, |view, _| view.drifting = Some(drifting));
    }

    fn sample_the_cover(&mut self, key: &Magnified, art: &Picture, cx: &mut Context<Self>) {
        if self.listening_view.read(cx).sampling.as_ref() == Some(key) {
            return;
        }

        let picture = art.clone();
        let sampling = cx.background_executor().spawn(async move {
            let size = picture.size(0);
            let width = usize::try_from(size.width.0).ok()?;
            let height = usize::try_from(size.height.0).ok()?;

            Backdrop::sampled(width, height, picture.as_bytes(0)?)
        });
        let sampled = key.clone();

        self.listening_view
            .update(cx, |view, _| view.sampling = Some(key.clone()));
        cx.spawn(async move |this, cx| {
            let backdrop = sampling.await;
            let landed = this.update(cx, |this, cx| {
                this.listening_view.update(cx, |view, _| {
                    if view.sampling.as_ref() == Some(&sampled) {
                        view.sampling = None;
                    }

                    let _evicted = view.sampled.insert(sampled, backdrop);
                });
                cx.notify();
            });
            let _ = landed;
        })
        .detach();
    }

    fn backdrop_of(
        &mut self,
        drawn: Option<&(Picture, Magnified)>,
        pictureless: bool,
        cx: &mut Context<Self>,
    ) -> Option<(Option<Magnified>, Backdrop)> {
        let accent = Backdrop::of_the_accent(theme::accent(), theme::background());

        let Some((art, key)) = drawn else {
            return pictureless.then_some((None, accent));
        };

        let kept = self
            .listening_view
            .update(cx, |view, _| view.sampled.get(key).copied());

        match kept {
            Some(sampled) => Some((Some(key.clone()), sampled.unwrap_or(accent))),
            None => {
                self.sample_the_cover(key, art, cx);
                None
            }
        }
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

        self.drift_later(reduced, cx);

        let (state, digest) = {
            let model = self.player.read(cx);
            (model.state().clone(), model.digest())
        };
        let idle = state.current.is_none() && !between_songs(&state);

        let (stage, backdrop) = if idle {
            let stage = kit::empty(
                Icon::Expand,
                words::listening_view::nothing_playing(),
                Some(words::listening_view::play_to_fill()),
            );

            (stage, None)
        } else {
            let playing = self.playing(&state, digest.as_deref(), cx);
            let drawn = playing
                .cover
                .pictured()
                .and_then(|pictured| self.drawn_cover(pictured, Drawn::OnThePage, cx));
            let pictureless = playing
                .cover
                .pictured()
                .is_none_or(|pictured| self.is_pictureless(pictured, Drawn::OnThePage, cx));

            let backdrop = self.backdrop_of(drawn.as_ref(), pictureless, cx);
            let stage = self.listening_stage(&playing, drawn, viewport, right_to_left, now, cx);

            (stage, backdrop)
        };

        let seconds = self.listening_view.read(cx).drifted_for(now, reduced);
        let (shown, leaving, serial) = self.listening_view.update(cx, |view, _| {
            if let Some((key, backdrop)) = backdrop {
                view.backdrops.show(key, backdrop, now);
            }
            (
                view.backdrops.shown().copied(),
                view.backdrops.leaving().map(|leaving| leaving.what),
                view.backdrops.serial(),
            )
        });
        let shown =
            shown.unwrap_or_else(|| Backdrop::of_the_accent(theme::accent(), theme::background()));
        let handing = leaving.is_some();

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
            .overflow_hidden()
            .bg(rgb(theme::background()))
            .when_some(leaving, |backdrops, left| {
                backdrops.child(backdrop_drawn(left, viewport, seconds))
            })
            .child(handed_over(
                backdrop_drawn(shown, viewport, seconds),
                ("listening-backdrop", serial),
                handing,
                motion::arriving_opacity,
            ))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(theme::tinted(theme::background(), scrim())),
            )
            .child(stage)
            .into_any_element()
    }

    fn listening_stage(
        &mut self,
        playing: &Playing,
        drawn: Option<(Picture, Magnified)>,
        viewport: Size<Pixels>,
        right_to_left: bool,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let followed = self.follow_the_words(cx);
        let carded = self.listening_view.read(cx).carded;

        let card = Card::of(Sought::of(followed.as_ref()), carded);

        self.listening_view
            .update(cx, |view, _| view.carded = card.stands());

        let stage = Stage::of(
            f32::from(viewport.width),
            f32::from(viewport.height),
            card.stands(),
            Room::of_the_theme(),
        );

        let column = self.song_column(playing, drawn, stage, now, cx);
        let lyrics = card
            .stands()
            .then(|| self.lyrics_card(card, followed.as_ref(), stage, cx));

        div()
            .relative()
            .flex()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .p(px(STAGE_INSET))
            .gap(px(STAGE_GAP))
            .when(stage.stacked, Styled::flex_col)
            .when(
                stage.lyrics_beside() && right_to_left,
                Styled::flex_row_reverse,
            )
            .when(!stage.carded, |alone| alone.items_center().justify_center())
            .when(stage.stacked, Styled::items_center)
            .child(column)
            .children(lyrics)
            .into_any_element()
    }

    fn song_column(
        &mut self,
        playing: &Playing,
        drawn: Option<(Picture, Magnified)>,
        stage: Stage,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> Div {
        let cover = self.listening_cover(drawn, px(stage.side), now, cx);
        let words = self.listening_words(playing, !stage.lyrics_beside(), now, cx);
        let controls = self.listening_controls(cx);

        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w(px(stage.column))
            .when(stage.lyrics_beside(), |column| column.h_full())
            .child(cover)
            .when(stage.lyrics_beside(), |column| {
                column.child(div().flex_1().min_h(px(WORDS_ABOVE)))
            })
            .when(!stage.lyrics_beside(), |column| {
                column.child(div().flex_none().h(px(WORDS_ABOVE)))
            })
            .child(words)
            .child(div().pt(px(CONTROLS_ABOVE)).w_full().child(controls))
    }

    fn lyrics_card(
        &self,
        card: Card,
        followed: Option<&Followed>,
        stage: Stage,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let body = match (card, followed) {
            (Card::Sheet, Some(followed)) => self.lyric_sheet(followed, Presented::OnACard, cx),
            (Card::Looking, _) => div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_size(px(theme::text_lg()))
                .text_color(rgb(theme::muted()))
                .child(words::listening_view::looking_for_lyrics())
                .into_any_element(),
            (Card::Sheet | Card::Quiet | Card::Left, _) => div().flex_1().into_any_element(),
        };

        div()
            .id("listening-lyrics")
            .debug_selector(|| "listening-lyrics".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .when(stage.stacked, |card| card.w_full())
            .when(!stage.stacked, |card| card.h_full())
            .rounded_3xl()
            .overflow_hidden()
            .bg(theme::tinted(theme::surface(), CARD_FILL))
            .border_1()
            .border_color(theme::tinted(theme::text(), CARD_EDGE))
            .child(body)
    }

    fn listening_cover(
        &mut self,
        drawn: Option<(Picture, Magnified)>,
        side: Pixels,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> Div {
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
            .rounded(listening_rounding(side))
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
        centred: bool,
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

        div()
            .relative()
            .flex_none()
            .w_full()
            .when(centred, Styled::text_center)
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
            ))
    }
}

fn scrim() -> u8 {
    match theme::ground() {
        Ground::Dark => SCRIM_OVER_A_DARK_GROUND,
        Ground::Light => SCRIM_OVER_A_LIGHT_GROUND,
    }
}

fn backdrop_drawn(backdrop: Backdrop, viewport: Size<Pixels>, seconds: f32) -> Div {
    let width = f32::from(viewport.width);
    let height = f32::from(viewport.height);

    let longer = width.max(height);

    div()
        .absolute()
        .inset_0()
        .bg(rgb(backdrop.ground))
        .children(backdrop.glows.into_iter().enumerate().map(|(nth, colour)| {
            let glow = backdrop::glow(nth, seconds);
            let radius = glow.radius * longer;

            div()
                .absolute()
                .left(px(glow.across.mul_add(width, -radius)))
                .top(px(glow.down.mul_add(height, -radius)))
                .size(px(radius * 2.0))
                .rounded_full()
                .glowing(
                    theme::tinted(colour, GLOW_SEEN),
                    px(radius * GLOW_BLURRED_BY),
                )
        }))
}

fn listening_rounding(side: Pixels) -> Pixels {
    px(f32::from(side) * COVER_ROUNDED_BY)
}

fn listening_face(face: Option<Picture>, side: Pixels) -> Div {
    let rounding = listening_rounding(side);
    let drawn = div()
        .size(side)
        .rounded(rounding)
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center();

    match face {
        Some(art) => drawn.child(
            img(art)
                .size(side)
                .object_fit(ObjectFit::Cover)
                .rounded(rounding),
        ),
        None => drawn
            .bg(rgb(theme::raised()))
            .child(kit::uncovered_mark(f32::from(side))),
    }
}

fn song_words(song: &SongWords) -> Div {
    let by_line = div()
        .flex()
        .flex_col()
        .gap(px(BY_LINE_GAP))
        .w_full()
        .child(
            div()
                .truncate()
                .text_size(px(theme::text_lg()))
                .line_height(relative(WORDS_LEADING))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(theme::muted()))
                .child(song.artist.clone()),
        )
        .when_some(song.album.clone(), |by_line, album| {
            by_line.child(
                div()
                    .truncate()
                    .text_size(px(theme::text_base()))
                    .line_height(relative(WORDS_LEADING))
                    .text_color(rgb(theme::muted()))
                    .child(album),
            )
        });

    div()
        .flex()
        .flex_col()
        .gap(px(TITLE_ABOVE_THE_BY_LINE))
        .w_full()
        .child(
            div()
                .truncate()
                .text_size(px(theme::text_title()))
                .line_height(relative(TITLE_LEADING))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(theme::text()))
                .child(song.title.clone()),
        )
        .child(by_line)
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc};

    use gpui::TestAppContext;
    use resonate_library::Library;

    use super::*;
    use crate::driven::{Driven, Folder};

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

    fn room() -> Room {
        Room {
            below: 272.0,
            column_at_least: 320.0,
            cover_at_least: 56.0,
        }
    }

    #[test]
    fn a_wide_window_sets_the_lyrics_beside_a_column_as_wide_as_the_cover() {
        let stage = Stage::of(1920.0, 1080.0, true, room());

        assert!(!stage.stacked);
        assert!(stage.lyrics_beside());
        assert!((stage.side - 680.0).abs() < 1e-3, "{stage:?}");
        assert!((stage.column - stage.side).abs() < 1e-3, "{stage:?}");
    }

    #[test]
    fn the_cover_leaves_room_under_it_for_the_words_and_the_controls() {
        let stage = Stage::of(1600.0, 700.0, true, room());

        assert!(!stage.stacked);
        assert!(
            stage.side + room().below <= STAGE_INSET.mul_add(-2.0, 700.0) + 1e-3,
            "{stage:?}"
        );
    }

    #[test]
    fn a_window_narrower_than_its_stacking_share_stacks_the_lyrics_under_the_song() {
        let stage = Stage::of(800.0, 1000.0, true, room());

        assert!(stage.stacked);
        assert!(!stage.lyrics_beside());
        assert!(
            stage.side <= 1000.0 * theme::LISTENING_COVER_STACKED + 1e-3,
            "{stage:?}"
        );
        assert!(
            (stage.column - room().column_at_least).abs() < 1e-3,
            "{stage:?}"
        );
    }

    #[test]
    fn with_no_lyrics_the_cover_grows_into_the_room_the_card_left() {
        let carded = Stage::of(1280.0, 900.0, true, room());
        let alone = Stage::of(1280.0, 900.0, false, room());

        assert!(alone.side > carded.side, "{carded:?} {alone:?}");
        assert!(!alone.lyrics_beside());
    }

    #[test]
    fn the_cover_is_held_to_its_largest_and_never_shrinks_below_the_bars() {
        let vast = Stage::of(5120.0, 2880.0, false, room());
        let tiny = Stage::of(300.0, 200.0, true, room());

        assert!((vast.side - theme::LISTENING_COVER_MAX).abs() < 1e-3);
        assert!((tiny.side - room().cover_at_least).abs() < 1e-3);
    }

    #[test]
    fn lyrics_found_stand_on_the_card_whatever_stood_before() {
        assert_eq!(Card::of(Sought::Found, true), Card::Sheet);
        assert_eq!(Card::of(Sought::Found, false), Card::Sheet);
    }

    #[test]
    fn a_card_left_standing_keeps_its_place_while_the_next_lyrics_are_looked_for() {
        assert_eq!(Card::of(Sought::LookingQuietly, true), Card::Quiet);
        assert_eq!(Card::of(Sought::Looking, true), Card::Looking);
        assert_eq!(Card::of(Sought::Between, true), Card::Quiet);
    }

    #[test]
    fn a_song_with_no_card_does_not_raise_one_while_the_next_is_looked_for() {
        assert_eq!(Card::of(Sought::LookingQuietly, false), Card::Left);
        assert_eq!(Card::of(Sought::Looking, false), Card::Left);
        assert_eq!(Card::of(Sought::Between, false), Card::Left);
    }

    #[test]
    fn lyrics_missing_or_refused_leave_the_card_out() {
        assert_eq!(Card::of(Sought::Absent, true), Card::Left);
        assert!(!Card::Left.stands());
        assert!(Card::Quiet.stands());
    }

    #[gpui::test]
    fn the_card_holds_the_whole_sheet_and_leaves_for_a_song_without_words(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let sung = folder.tone("one.wav", 5);
        let unsung = folder.tone("two.wav", 6);

        fs::write(
            folder.path().join("one.lrc"),
            "[00:00.50]first words\n[00:03.00]second words\n",
        )
        .expect("a sidecar beside the track");

        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, &folder);

        let mut driven = Driven::singing(cx, library, &folder);

        driven.play(&[sung]);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.open_the_listening_view(cx);
        });
        driven.until_drawn("lyric-0");
        driven.until_drawn("lyric-1");

        assert!(driven.cx.debug_bounds("listening-lyrics").is_some());
        assert!(driven.cx.debug_bounds("listening-controls").is_some());

        driven.play(&[unsung]);
        driven.until(|root, cx| matches!(root.lyrics.read(cx).look(), Look::Missing));
        driven.settle();

        assert!(
            driven.cx.debug_bounds("listening-lyrics").is_none(),
            "a song without words kept the card"
        );
        assert!(driven.cx.debug_bounds("listening-controls").is_some());
    }
}
