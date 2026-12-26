use std::{
    iter,
    num::NonZeroUsize,
    rc::Rc,
    sync::{Arc, LazyLock},
    time::Instant,
};

use gpui::{
    AnyElement, App, Bounds, Context, Corners, Div, FontWeight, ObjectFit, Pixels, Role,
    SharedString, Size, Stateful, Task, Window, canvas, div, img, point, prelude::*, px, relative,
    rgb,
};
use resonate_core::{AlbumId, Ground, ZoneId};
use resonate_engine::Command;
use resonate_library::Raster;

use crate::{
    Drawn, Look, Notice,
    backdrop::{self, Backdrop},
    icons::{self, Icon},
    keymap::{self, KeyAction},
    models::{Picture, picture_of},
    motion::{self, Handover},
    recent::Recent,
    theme::{self, Inks},
    toast,
    views::{
        hint::Names as _,
        kit::{self, Casts as _, Reading as _},
        lyrics::{Followed, Presented},
        root::{Magnified, RootView},
        spoken::Spoken,
        transport::{ControlsStand, Playing, handed_over, sounds},
    },
    words,
};

const ROWS_OF_AN_ALBUM_AT_LEAST: usize = 2;

const ROWS_OF_AN_ALBUM_AT_MOST: usize = 200;

const STAGE_INSET: f32 = theme::LISTENING_INSET;

const DOCK_ABOVE: f32 = 40.0;

const DOCK_BELOW: f32 = 36.0;

const COLUMN_ABOVE_AT_LEAST: f32 = 36.0;

const COLUMN_ABOVE_SHARE: f32 = 0.06;

const COLUMN_STANDS_IN: f32 = 0.42;

const COLUMN_ASIDE_AT_MOST: f32 = 140.0;

const WORDS_ABOVE: f32 = 28.0;

const CONTROLS_ABOVE: f32 = 24.0;

const WORDS_BESIDE_A_POSTER: f32 = 72.0;

const WORDS_BESIDE_A_HEADER: f32 = 32.0;

const LYRICS_BESIDE: f32 = 40.0;

const LYRICS_UNDER: f32 = 24.0;

const STACKED_BELOW: f32 = 1.15;

const HEADER_COVER_WIDE: f32 = 0.36;

const POSTER_WORDS_WIDE_AT_MOST: f32 = 760.0;

const POSTER_TITLE_LETTERS: f32 = 26.0;

const POSTER_TITLE_SHRINKS_TO: f32 = 0.6;

const POSTER_TITLE_LINES: usize = 3;

const WORDS_GROW_FROM: f32 = 420.0;

const WORDS_GROW_AT_MOST: f32 = 2.0;

const POSTER_GROWS_FROM: f32 = 270.0;

const POSTER_GROWS_AT_MOST: f32 = 3.2;

const HEADER_GROWS_FROM: f32 = 200.0;

const BY_LINE_GROWS_BY: f32 = 0.5;

const BACKDROPS_KEPT: NonZeroUsize = NonZeroUsize::new(32).expect("thirty-two is not zero");

const GLOW_SEEN: u8 = 0xff;

const GLOW_BLURRED_BY: f32 = 0.6;

const VIVID_BY: f32 = 1.35;

const SCRIM_OVER_A_DARK_GROUND: u8 = 0xa8;

const SCRIM_OVER_A_LIGHT_GROUND: u8 = 0xa0;

const COVER_ROUNDED_BY: f32 = 0.035;

const TITLE_LEADING: f32 = 1.15;

const TITLE_LINES_AT_MOST: usize = 2;

const COLUMN_TITLE_LINES_KEPT: f32 = 1.25;

const COLUMN_TITLE_SHRINKS_TO: f32 = COLUMN_TITLE_LINES_KEPT / TITLE_LINES_AT_MOST as f32;

const WORDS_LEADING: f32 = 1.3;

const TITLE_ABOVE_THE_BY_LINE: f32 = 6.0;

const BY_LINE_GAP: f32 = 2.0;

const CLOSE_INSET: f32 = 16.0;

const CLOSE_REACH: f32 = 160.0;

const CLOSE_GROUP: &str = "listening-close-control";

#[derive(Clone, Copy, Debug, PartialEq)]
struct WordsRoom {
    title: f32,
    by_line: f32,
}

impl WordsRoom {
    fn tall(self, grown: f32) -> f32 {
        self.title
            .mul_add(grown, self.by_line * by_line_grown(grown))
    }

    fn held(self) -> f32 {
        self.by_line * (1.0 - BY_LINE_GROWS_BY)
    }

    fn growing(self) -> f32 {
        self.by_line.mul_add(BY_LINE_GROWS_BY, self.title)
    }

    fn tallest_cover(self, down: f32) -> f32 {
        tallest_cover_over(down - WORDS_ABOVE - self.held(), self.growing())
    }

    fn grown_within(self, down: f32) -> f32 {
        ((down - self.held()) / self.growing()).max(1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    title_line: f32,
    by_line: f32,
    controls: f32,
    column_at_least: f32,
    cover_at_least: f32,
}

impl Room {
    fn of_the_theme() -> Self {
        let artist = theme::text_lg() * WORDS_LEADING;
        let album = theme::text_base() * WORDS_LEADING;

        Self {
            title_line: theme::text_title() * TITLE_LEADING,
            by_line: TITLE_ABOVE_THE_BY_LINE + artist + BY_LINE_GAP + album,
            controls: theme::listening_controls(),
            column_at_least: theme::listening_column(),
            cover_at_least: theme::now_playing_cover(),
        }
    }

    fn words(self, arrangement: Arrangement) -> WordsRoom {
        let lines = if arrangement.stands_in_a_column() {
            COLUMN_TITLE_LINES_KEPT
        } else {
            TITLE_LINES_AT_MOST as f32
        };

        WordsRoom {
            title: self.title_line * lines,
            by_line: self.by_line,
        }
    }

    fn over_the_controls(self, height: f32) -> f32 {
        (height - column_above(height) * 2.0 - CONTROLS_ABOVE - self.controls).max(0.0)
    }
}

fn column_above(height: f32) -> f32 {
    (height * COLUMN_ABOVE_SHARE).clamp(COLUMN_ABOVE_AT_LEAST, STAGE_INSET)
}

fn by_line_grown(grown: f32) -> f32 {
    BY_LINE_GROWS_BY.mul_add(grown - 1.0, 1.0)
}

fn grown_under(side: f32) -> f32 {
    (side / WORDS_GROW_FROM).clamp(1.0, WORDS_GROW_AT_MOST)
}

fn tallest_cover_over(room: f32, words: f32) -> f32 {
    let over_resting_words = room - words;
    let over_words_grown_whole = WORDS_GROW_AT_MOST.mul_add(-words, room);

    if over_resting_words <= WORDS_GROW_FROM {
        over_resting_words
    } else if over_words_grown_whole >= WORDS_GROW_FROM * WORDS_GROW_AT_MOST {
        over_words_grown_whole
    } else {
        room / (1.0 + words / WORDS_GROW_FROM)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arrangement {
    Idle,
    Poster,
    Tall,
    Beside,
    Header,
}

impl Arrangement {
    const fn of(sung: bool, stacked: bool) -> Self {
        match (sung, stacked) {
            (false, false) => Self::Poster,
            (false, true) => Self::Tall,
            (true, false) => Self::Beside,
            (true, true) => Self::Header,
        }
    }

    const fn stands_in_a_column(self) -> bool {
        matches!(self, Self::Beside | Self::Tall | Self::Idle)
    }

    const fn words_stand(self) -> WordsStand {
        match self {
            Self::Poster => WordsStand::OnTheirFoot,
            Self::Header => WordsStand::Midway,
            Self::Beside | Self::Tall | Self::Idle => WordsStand::AtTheirTop,
        }
    }

    const fn controls_stand(self) -> ControlsStand {
        match self {
            Self::Header => ControlsStand::AcrossTheFoot,
            Self::Poster | Self::Beside | Self::Tall | Self::Idle => ControlsStand::UnderTheSong,
        }
    }

    const fn arrives_as(self) -> &'static str {
        match self {
            Self::Idle => "listening-stage-idle",
            Self::Poster => "listening-stage-poster",
            Self::Tall => "listening-stage-tall",
            Self::Beside => "listening-stage-beside",
            Self::Header => "listening-stage-header",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WordsStand {
    AtTheirTop,
    Midway,
    OnTheirFoot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stage {
    arrangement: Arrangement,
    side: f32,
    aside: f32,
    grown: f32,
    words_wide: f32,
    words_tall: f32,
}

impl Stage {
    fn of(width: f32, height: f32, sung: bool, room: Room) -> Self {
        let arrangement = Arrangement::of(sung, width < height * STACKED_BELOW);
        let across = STAGE_INSET.mul_add(-2.0, width).max(0.0);
        let down = room.over_the_controls(height);
        let words = room.words(arrangement);

        let fitting = match arrangement {
            Arrangement::Beside => words
                .tallest_cover(down)
                .min(width * theme::LISTENING_COVER_WIDE),
            Arrangement::Tall | Arrangement::Idle => words.tallest_cover(down).min(across),
            Arrangement::Poster => column_above(height)
                .mul_add(-2.0, height)
                .min(across * theme::LISTENING_COVER_ALONE),

            Arrangement::Header => {
                (height * theme::LISTENING_COVER_STACKED).min(across * HEADER_COVER_WIDE)
            }
        };
        let side = fitting
            .min(theme::LISTENING_COVER_MAX)
            .max(room.cover_at_least);

        let grown = match arrangement {
            Arrangement::Beside | Arrangement::Tall | Arrangement::Idle => grown_under(side),
            Arrangement::Poster => (side / POSTER_GROWS_FROM)
                .clamp(1.0, POSTER_GROWS_AT_MOST)
                .min(words.grown_within(down)),
            Arrangement::Header => (side / HEADER_GROWS_FROM).clamp(1.0, WORDS_GROW_AT_MOST),
        };
        let words_wide = match arrangement {
            Arrangement::Beside | Arrangement::Tall | Arrangement::Idle => {
                side.max(room.column_at_least.min(across))
            }

            Arrangement::Poster => {
                (across - side - WORDS_BESIDE_A_POSTER).clamp(0.0, POSTER_WORDS_WIDE_AT_MOST)
            }

            Arrangement::Header => (across - side - WORDS_BESIDE_A_HEADER).max(0.0),
        };
        let aside = match arrangement {
            Arrangement::Beside => (width.mul_add(COLUMN_STANDS_IN, -words_wide) / 2.0)
                .clamp(STAGE_INSET, COLUMN_ASIDE_AT_MOST),

            Arrangement::Poster | Arrangement::Tall | Arrangement::Idle | Arrangement::Header => {
                STAGE_INSET
            }
        };

        Self {
            arrangement,
            side,
            aside,
            grown,
            words_wide,
            words_tall: words.tall(grown),
        }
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
enum LyricsShown {
    Sheet,
    Looking,
    Quiet,
    Left,
}

impl LyricsShown {
    const fn of(sought: Sought, sung: bool) -> Self {
        match sought {
            Sought::Found => Self::Sheet,
            Sought::Looking if sung => Self::Looking,
            Sought::LookingQuietly | Sought::Between if sung => Self::Quiet,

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
    near_the_close: bool,
    screen: Screen,
    one_piece: OnePiece,
    read: Option<QueueRead>,
    sung: bool,
    drifting: Option<Task<()>>,
    drifting_since: Option<Instant>,
    sampling: Option<Magnified>,
    inked: Option<Inks>,
    sampled: Recent<Magnified, Option<Backdrop>>,
    backdrops: Handover<Option<Magnified>, Backdrop>,
    covers: Handover<Option<Magnified>, Option<Picture>>,
    words: Handover<SongWords, SongWords>,
}

impl Default for ListeningView {
    fn default() -> Self {
        Self {
            open: false,
            near_the_close: false,
            screen: Screen::default(),
            one_piece: OnePiece::default(),
            read: None,
            sung: true,
            drifting: None,
            drifting_since: None,
            sampling: None,
            inked: None,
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

    #[cfg(any(test, feature = "lab"))]
    pub(crate) const fn is_sampling(&self) -> bool {
        self.sampling.is_some()
    }

    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn is_handing_over(&self) -> bool {
        self.backdrops.leaving().is_some()
            || self.covers.leaving().is_some()
            || self.words.leaving().is_some()
    }

    pub(crate) fn holds_the_shuffle_of(&self, zone: ZoneId) -> bool {
        self.one_piece.holds(zone)
    }

    fn opened(&mut self, now: Instant) {
        self.open = true;
        self.sung = true;
        self.drifting_since.get_or_insert(now);
    }

    fn closed(&mut self) {
        self.open = false;
        self.near_the_close = false;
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

    pub(crate) fn pointer_neared_the_close(&mut self, near: bool, cx: &mut Context<Self>) {
        let moved = self.listening_view.update(cx, |view, _| {
            std::mem::replace(&mut view.near_the_close, near) != near
        });

        if moved {
            self.parts.the_stage_moved(cx);
        }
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

        let zone = self.zone_shown(cx);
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
                        this.parts.the_backdrop_drifted(cx);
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

    pub(crate) fn listening_view_drawn(&self) -> AnyElement {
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
            .child(self.parts.backdrop())
            .child(self.parts.stage())
            .into_any_element()
    }

    fn listening_close(
        &self,
        inks: Inks,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let reached_by_key = window.last_input_was_keyboard()
            && self
                .standing_controls
                .at("listening-close", cx)
                .is_focused(window);
        let shown = reached_by_key || self.listening_view.read(cx).near_the_close;
        let saying = words::listening_view::close_hint(keymap::hinted(KeyAction::ListeningView));

        let closer = div()
            .id("listening-close")
            .debug_selector(|| "listening-close".to_owned())
            .group(CLOSE_GROUP)
            .absolute()
            .top(px(CLOSE_INSET))
            .inset_at_the_end(px(CLOSE_INSET))
            .flex_in_reading_order()
            .items_center()
            .justify_center()
            .size(px(theme::row_control()))
            .rounded_md()
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme::hover())))
            .child(icons::lit_on_hover(
                icons::icon(Icon::Shrink, theme::row_control_icon(), inks.quiet),
                CLOSE_GROUP,
            ))
            .said_as(Role::Button, &saying)
            .names(saying);

        let closer = self.in_the_standing_ring(
            "listening-close",
            closer,
            |this, _, cx| {
                this.close_the_listening_view(cx);
            },
            cx,
        );

        div()
            .id("listening-close-reach")
            .debug_selector(|| "listening-close-reach".to_owned())
            .absolute()
            .top_0()
            .inset_at_the_end(px(0.0))
            .size(px(CLOSE_REACH))
            .on_hover(cx.listener(|this, near: &bool, _, cx| {
                this.pointer_neared_the_close(*near, cx);
            }))
            .child(motion::shown_while(closer, "listening-close-shown", shown))
    }

    fn on_stage(&mut self, cx: &mut Context<Self>) -> Option<WhatPlays> {
        let (state, digest) = {
            let model = self.player.read(cx);
            (model.state().clone(), model.digest())
        };

        if self.shows_nothing(&state, cx) {
            return None;
        }

        let playing = self.playing(&state, digest.as_deref(), cx);
        let drawn = playing
            .cover
            .pictured()
            .and_then(|pictured| self.drawn_cover(pictured, Drawn::OnThePage, cx));
        Some(WhatPlays { playing, drawn })
    }

    pub(crate) fn listening_backdrop(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let viewport = window.viewport_size();
        let now = Instant::now();
        let reduced = cx.reduce_motion();

        self.drift_later(reduced, cx);

        let backdrop = self.on_stage(cx).and_then(|WhatPlays { playing, drawn }| {
            let pictureless = playing
                .cover
                .pictured()
                .is_none_or(|pictured| self.is_pictureless(pictured, Drawn::OnThePage, cx));

            self.backdrop_of(drawn.as_ref(), pictureless, cx)
        });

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

        let inks = Inks::legible_over(&under_the_scrim(shown, leaving));
        let inked_anew = self
            .listening_view
            .update(cx, |view, _| view.inked.replace(inks) != Some(inks));

        if inked_anew {
            self.parts.the_stage_moved(cx);
        }

        motion::faded_in(
            div()
                .absolute()
                .inset_0()
                .when_some(leaving, |backdrops, left| {
                    backdrops.child(backdrop_drawn(scrimmed(left), viewport, seconds))
                })
                .child(handed_over(
                    backdrop_drawn(scrimmed(shown), viewport, seconds),
                    ("listening-backdrop", serial),
                    handing,
                    motion::arriving_opacity,
                ))
                .child(backdrop_grain()),
            "listening-backdrop-arrives",
            motion::ARRIVES_OVER,
        )
        .into_any_element()
    }

    pub(crate) fn listening_stage_drawn(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.look_for_lyrics(cx);

        let viewport = window.viewport_size();
        let now = Instant::now();

        let raised = sounds(self.player.read(cx).state().playback);
        let inks = self
            .listening_view
            .read(cx)
            .inked
            .unwrap_or_else(Inks::of_the_theme);

        let (stage, arrangement) = match self.on_stage(cx) {
            None => {
                let stage = kit::empty(
                    Icon::Expand,
                    words::listening_view::nothing_playing(),
                    Some(words::listening_view::play_to_fill()),
                );

                (stage, Arrangement::Idle)
            }

            Some(WhatPlays { playing, drawn }) => {
                let on_stage = OnStage {
                    playing: &playing,
                    drawn,
                    raised,
                };

                self.listening_stage(on_stage, viewport, now, inks, cx)
            }
        };

        motion::lifted_in(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(stage)
                .child(self.listening_close(inks, window, cx)),
            arrangement.arrives_as(),
        )
        .into_any_element()
    }

    fn listening_stage(
        &mut self,
        on_stage: OnStage<'_>,
        viewport: Size<Pixels>,
        now: Instant,
        inks: Inks,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Arrangement) {
        self.lyrics.update(cx, |model, _| model.fill_its_room(true));

        let followed = self.follow_the_words(cx);
        let sung = self.listening_view.read(cx).sung;

        let lyric = LyricsShown::of(Sought::of(followed.as_ref()), sung);

        self.listening_view
            .update(cx, |view, _| view.sung = lyric.stands());

        let stage = Stage::of(
            f32::from(viewport.width),
            f32::from(viewport.height),
            lyric.stands(),
            Room::of_the_theme(),
        );

        let stands = stage.arrangement.controls_stand();
        let controls = self.listening_controls(on_stage.playing, stands, inks, cx);

        let (under_the_song, across_the_foot) = match stands {
            ControlsStand::UnderTheSong => (Some(controls), None),
            ControlsStand::AcrossTheFoot => (None, Some(controls)),
        };

        let song = self.song_on_stage(on_stage, stage, under_the_song, now, inks, cx);
        let lyrics = lyric
            .stands()
            .then(|| self.lyrics_on_stage(lyric, followed.as_ref(), stage, inks, cx));

        let performed = div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex_in_reading_order()
            .items_center()
            .map(|performed| match stage.arrangement {
                Arrangement::Header => performed.flex_col(),
                Arrangement::Beside => performed,

                Arrangement::Poster | Arrangement::Tall | Arrangement::Idle => {
                    performed.justify_center()
                }
            })
            .child(song)
            .children(lyrics);
        let drawn = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .child(performed)
            .children(across_the_foot.map(|controls| {
                div()
                    .flex_none()
                    .w_full()
                    .px(px(STAGE_INSET))
                    .pt(px(DOCK_ABOVE))
                    .pb(px(DOCK_BELOW))
                    .child(controls)
            }))
            .into_any_element();

        (drawn, stage.arrangement)
    }

    fn song_on_stage(
        &mut self,
        on_stage: OnStage<'_>,
        stage: Stage,
        controls: Option<Stateful<Div>>,
        now: Instant,
        inks: Inks,
        cx: &mut Context<Self>,
    ) -> Div {
        let OnStage {
            playing,
            drawn,
            raised,
        } = on_stage;

        let cover = self.listening_cover(drawn, px(stage.side), raised, now, cx);
        let words = self.listening_words(playing, stage, now, inks, cx);

        let said = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(stage.words_wide))
            .gap(px(CONTROLS_ABOVE))
            .child(words)
            .children(controls);
        let song = div()
            .debug_selector(|| "listening-song".to_owned())
            .flex_none()
            .child(cover)
            .child(said);

        match stage.arrangement {
            Arrangement::Poster => song
                .flex_in_reading_order()
                .items_center()
                .gap(px(WORDS_BESIDE_A_POSTER)),
            Arrangement::Header => song
                .flex_in_reading_order()
                .items_center()
                .pt(px(STAGE_INSET))
                .gap(px(WORDS_BESIDE_A_HEADER)),
            Arrangement::Beside => song
                .flex()
                .flex_col()
                .items_on(kit::Side::start())
                .start_margin(px(stage.aside))
                .gap(px(WORDS_ABOVE)),

            Arrangement::Tall | Arrangement::Idle => {
                song.flex().flex_col().items_center().gap(px(WORDS_ABOVE))
            }
        }
    }

    fn lyrics_on_stage(
        &self,
        lyric: LyricsShown,
        followed: Option<&Followed>,
        stage: Stage,
        inks: Inks,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let body = match (lyric, followed) {
            (LyricsShown::Sheet, Some(followed)) => {
                self.lyric_sheet(followed, Presented::OnTheStage(inks), cx)
            }

            (LyricsShown::Looking, _) => motion::faded_in(
                div()
                    .flex_in_reading_order()
                    .flex_1()
                    .items_center()
                    .px(px(STAGE_INSET))
                    .text_size(px(theme::text_title()))
                    .text_color(rgb(inks.quiet))
                    .child(words::listening_view::looking_for_lyrics()),
                "listening-looking-arrives",
                motion::ARRIVES_OVER,
            )
            .into_any_element(),

            (LyricsShown::Sheet | LyricsShown::Quiet | LyricsShown::Left, _) => {
                div().flex_1().into_any_element()
            }
        };

        div()
            .id("listening-lyrics")
            .debug_selector(|| "listening-lyrics".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .overflow_hidden()
            .map(|lyrics| match stage.arrangement {
                Arrangement::Header => lyrics.w_full().pt(px(LYRICS_UNDER)),
                _ => lyrics
                    .h_full()
                    .start_padding(px(LYRICS_BESIDE + stage.aside - STAGE_INSET)),
            })
            .child(body)
    }

    fn listening_cover(
        &mut self,
        drawn: Option<(Picture, Magnified)>,
        side: Pixels,
        raised: bool,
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
        let held = div()
            .debug_selector(|| "listening-cover-room".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side);

        div().flex_none().child(motion::raised_while(
            held,
            "listening-cover-raised",
            raised,
            move |held, raised_to| {
                held.child(cover_drawn(
                    Faces {
                        shown: face,
                        leaving,
                        serial,
                    },
                    side * raised_to,
                ))
            },
        ))
    }

    fn listening_words(
        &mut self,
        playing: &Playing,
        stage: Stage,
        now: Instant,
        inks: Inks,
        cx: &mut Context<Self>,
    ) -> Div {
        let stand = stage.arrangement.words_stand();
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
            .debug_selector(|| "listening-words".to_owned())
            .relative()
            .flex_none()
            .w(px(stage.words_wide))
            .h(px(stage.words_tall))
            .when_some(leaving, |song, left| {
                song.child(handed_over(
                    standing(song_words(&left, stage, inks, cx), stand)
                        .absolute()
                        .inset_0(),
                    ("listening-words-leaving", serial),
                    true,
                    motion::leaving_opacity,
                ))
            })
            .child(handed_over(
                standing(song_words(&shown, stage, inks, cx), stand).size_full(),
                ("listening-words", serial),
                handing,
                motion::arriving_opacity,
            ))
    }
}

struct WhatPlays {
    playing: Rc<Playing>,
    drawn: Option<(Picture, Magnified)>,
}

struct OnStage<'a> {
    playing: &'a Playing,
    drawn: Option<(Picture, Magnified)>,
    raised: bool,
}

fn standing(words: Div, stand: WordsStand) -> Div {
    div()
        .flex()
        .flex_col()
        .map(|block| match stand {
            WordsStand::AtTheirTop => block,
            WordsStand::Midway => block.justify_center(),
            WordsStand::OnTheirFoot => block.justify_end(),
        })
        .child(words)
}

struct Faces {
    shown: Option<Picture>,
    leaving: Option<Option<Picture>>,
    serial: u64,
}

fn cover_drawn(faces: Faces, side: Pixels) -> Div {
    let handing = faces.leaving.is_some();

    div()
        .debug_selector(|| "listening-cover".to_owned())
        .relative()
        .flex_none()
        .size(side)
        .rounded(listening_rounding(side))
        .overflow_hidden()
        .bg(rgb(theme::raised()))
        .casting(kit::Cast::Long)
        .when_some(faces.leaving, |frame, left| {
            frame.child(listening_face(left, side).absolute().top_0().left_0())
        })
        .child(handed_over(
            listening_face(faces.shown, side),
            ("listening-cover", faces.serial),
            handing,
            motion::arriving_opacity,
        ))
}

fn scrim() -> u8 {
    match theme::ground() {
        Ground::Dark => SCRIM_OVER_A_DARK_GROUND,
        Ground::Light => SCRIM_OVER_A_LIGHT_GROUND,
    }
}

fn vivid(colour: u32) -> u32 {
    let [_, red, green, blue] = colour.to_be_bytes().map(f32::from);

    let grey = (red + green + blue) / 3.0;
    let lifted = [red, green, blue]
        .map(|channel| (channel - grey).mul_add(VIVID_BY, grey).clamp(0.0, 255.0) as u8);

    u32::from_be_bytes([0, lifted[0], lifted[1], lifted[2]])
}

fn scrimmed(backdrop: Backdrop) -> Backdrop {
    let veil = theme::background();
    let share = f32::from(scrim()) / f32::from(u8::MAX);

    Backdrop {
        ground: motion::blended(vivid(backdrop.ground), veil, share),
        glows: backdrop
            .glows
            .map(|colour| motion::blended(vivid(colour), veil, share)),
    }
}

fn under_the_scrim(shown: Backdrop, leaving: Option<Backdrop>) -> Vec<u32> {
    iter::once(scrimmed(shown))
        .chain(leaving.map(scrimmed))
        .flat_map(|backdrop| iter::once(backdrop.ground).chain(backdrop.glows))
        .collect()
}

fn grain_tile(ground: Ground) -> Option<Picture> {
    static DARK: LazyLock<Option<Picture>> = LazyLock::new(|| make_grain_tile(Ground::Dark));
    static LIGHT: LazyLock<Option<Picture>> = LazyLock::new(|| make_grain_tile(Ground::Light));

    match ground {
        Ground::Dark => DARK.clone(),
        Ground::Light => LIGHT.clone(),
    }
}

fn make_grain_tile(ground: Ground) -> Option<Picture> {
    let side = backdrop::GRAIN_SIDE as u32;
    picture_of(Raster {
        width: side,
        height: side,
        bgra: backdrop::grain_bgra(ground),
    })
}

fn backdrop_grain() -> AnyElement {
    let ground = theme::ground();

    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let Some(tile) = grain_tile(ground) else {
                return;
            };
            let scale = window.scale_factor();

            if !scale.is_finite() || scale <= 0.0 {
                return;
            }

            let step = backdrop::GRAIN_SIDE as f32;
            let origin_x = (f32::from(bounds.origin.x) * scale).floor();
            let origin_y = (f32::from(bounds.origin.y) * scale).floor();
            let right_px = (f32::from(bounds.right()) * scale).ceil();
            let bottom_px = (f32::from(bounds.bottom()) * scale).ceil();

            let cols = ((right_px - origin_x).max(0.0) / step).ceil() as u32;
            let rows = ((bottom_px - origin_y).max(0.0) / step).ceil() as u32;

            for row in 0..rows {
                let y0 = px((row as f32).mul_add(step, origin_y) / scale);
                let y1 = px(((row + 1) as f32).mul_add(step, origin_y) / scale);

                for col in 0..cols {
                    let x0 = px((col as f32).mul_add(step, origin_x) / scale);
                    let x1 = px(((col + 1) as f32).mul_add(step, origin_x) / scale);

                    let tile_bounds = Bounds::from_corners(point(x0, y0), point(x1, y1));
                    let _ = window.paint_image(
                        bounds,
                        tile_bounds,
                        Corners::default(),
                        Arc::clone(&tile),
                        0,
                        false,
                    );
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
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
        .flex_in_reading_order()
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

fn poster_title_grown(title: &str, grown: f32) -> f32 {
    let letters = title.chars().count() as f32;
    let share = (POSTER_TITLE_LETTERS / letters)
        .sqrt()
        .clamp(POSTER_TITLE_SHRINKS_TO, 1.0);

    (grown * share).max(1.0)
}

fn column_title_grown(title_wide: f32, column_wide: f32, grown: f32) -> f32 {
    if title_wide * grown <= column_wide {
        grown
    } else {
        grown * COLUMN_TITLE_SHRINKS_TO
    }
}

fn title_width(title: &str, cx: &App) -> f32 {
    let font = theme::ui(FontWeight::BOLD);

    f32::from(kit::width_of(title, &font, px(theme::text_title()), cx))
}

fn song_words(song: &SongWords, stage: Stage, inks: Inks, cx: &App) -> Div {
    let grown = stage.grown;
    let poster = stage.arrangement == Arrangement::Poster;

    let title_grown = match stage.arrangement {
        Arrangement::Poster => poster_title_grown(&song.title, grown),
        Arrangement::Header => grown,

        Arrangement::Beside | Arrangement::Tall | Arrangement::Idle => {
            column_title_grown(title_width(&song.title, cx), stage.words_wide, grown)
        }
    };
    let title_lines = if poster
        && TITLE_LINES_AT_MOST as f32 * grown >= POSTER_TITLE_LINES as f32 * title_grown
    {
        POSTER_TITLE_LINES
    } else {
        TITLE_LINES_AT_MOST
    };
    let by_grown = by_line_grown(grown);

    let by_line = div()
        .flex()
        .flex_col()
        .gap(px(BY_LINE_GAP * by_grown))
        .w_full()
        .child(
            div()
                .truncate()
                .text_size(px(theme::text_lg() * by_grown))
                .line_height(relative(WORDS_LEADING))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(inks.quiet))
                .child(song.artist.clone()),
        )
        .when_some(song.album.clone(), |by_line, album| {
            by_line.child(
                div()
                    .truncate()
                    .text_size(px(theme::text_base() * by_grown))
                    .line_height(relative(WORDS_LEADING))
                    .text_color(rgb(inks.quiet))
                    .child(album),
            )
        });

    div()
        .flex()
        .flex_col()
        .gap(px(TITLE_ABOVE_THE_BY_LINE * by_grown))
        .w_full()
        .child(
            div()
                .debug_selector(|| "listening-title".to_owned())
                .line_clamp(title_lines)
                .text_ellipsis()
                .text_size(px(theme::text_title() * title_grown))
                .line_height(relative(TITLE_LEADING))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(inks.loud))
                .child(song.title.clone()),
        )
        .child(by_line)
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::PathBuf, sync::Arc};

    use gpui::{TestAppContext, size};
    use resonate_library::Library;
    use resonate_words::Language;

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
            title_line: 28.5,
            by_line: 45.0,
            controls: 132.0,
            column_at_least: 320.0,
            cover_at_least: 56.0,
        }
    }

    fn down(height: f32) -> f32 {
        room().over_the_controls(height)
    }

    fn filled(stage: Stage) -> f32 {
        stage.side + WORDS_ABOVE + stage.words_tall
    }

    #[test]
    fn a_wide_window_with_lyrics_fills_its_height_with_the_cover_its_words_and_the_controls() {
        let stage = Stage::of(1920.0, 1080.0, true, room());

        assert_eq!(stage.arrangement, Arrangement::Beside);
        assert!((filled(stage) - down(1080.0)).abs() < 1e-2, "{stage:?}");
        assert!((stage.words_wide - stage.side).abs() < 1e-3, "{stage:?}");
    }

    #[test]
    fn whatever_the_window_the_song_and_its_controls_stand_within_its_height() {
        for (width, height) in [
            (1280.0, 720.0),
            (1600.0, 700.0),
            (1920.0, 1200.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
            (3840.0, 2160.0),
        ] {
            let beside = Stage::of(width, height, true, room());
            let poster = Stage::of(width, height, false, room());

            assert_eq!(beside.arrangement, Arrangement::Beside);
            assert_eq!(poster.arrangement, Arrangement::Poster);
            assert!(filled(beside) <= down(height) + 1e-2, "{beside:?}");
            assert!(poster.words_tall <= down(height) + 1e-2, "{poster:?}");
            assert!(
                poster.side <= column_above(height).mul_add(-2.0, height) + 1e-2,
                "{poster:?}"
            );
        }
    }

    #[test]
    fn the_words_grow_with_the_cover_from_their_resting_size_to_their_largest() {
        assert!((grown_under(300.0) - 1.0).abs() < 1e-6);
        assert!((grown_under(WORDS_GROW_FROM) - 1.0).abs() < 1e-6);
        assert!((grown_under(WORDS_GROW_FROM * 1.3) - 1.3).abs() < 1e-6);
        assert!((grown_under(4000.0) - WORDS_GROW_AT_MOST).abs() < 1e-6);
    }

    #[test]
    fn the_by_line_grows_half_as_fast_as_the_title() {
        assert!((by_line_grown(1.0) - 1.0).abs() < 1e-6);
        assert!((by_line_grown(3.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn the_tallest_cover_fills_the_room_its_grown_words_leave() {
        let words = room().words(Arrangement::Beside).growing();

        for room in [200.0, 480.0, 640.0, 760.0, 900.0, 971.2, 1117.0, 2400.0] {
            let side = tallest_cover_over(room, words);

            assert!(
                (words.mul_add(grown_under(side), side) - room).abs() < 1e-2,
                "{room} {side}"
            );
        }
    }

    #[test]
    fn a_title_too_long_for_the_columns_line_is_set_on_two_in_the_same_room() {
        let whole = column_title_grown(300.0, 640.0, 1.5);
        let shrunk = column_title_grown(500.0, 640.0, 1.5);

        assert!((whole - 1.5).abs() < 1e-6);
        assert!(
            (TITLE_LINES_AT_MOST as f32)
                .mul_add(shrunk, -(COLUMN_TITLE_LINES_KEPT * 1.5))
                .abs()
                < 1e-6,
            "{shrunk}"
        );
    }

    #[test]
    fn a_poster_shrinks_a_long_title_to_a_floor_and_leaves_a_short_one_whole() {
        let short = poster_title_grown("Hollow Orchard", 3.0);
        let long = poster_title_grown(&"a word ".repeat(9), 3.0);
        let endless = poster_title_grown(&"a word ".repeat(80), 3.0);

        assert!((short - 3.0).abs() < 1e-6);
        assert!(long < short && endless <= long, "{long} {endless}");
        assert!((endless - 3.0 * POSTER_TITLE_SHRINKS_TO).abs() < 1e-6);
        assert!((poster_title_grown(&"a word ".repeat(80), 1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn each_arrangement_of_the_stage_arrives_under_a_key_of_its_own() {
        let arranged = |width, height, sung| Stage::of(width, height, sung, room()).arrangement;

        assert_eq!(arranged(1920.0, 1080.0, true), Arrangement::Beside);
        assert_eq!(arranged(1920.0, 1080.0, false), Arrangement::Poster);
        assert_eq!(arranged(800.0, 1000.0, true), Arrangement::Header);
        assert_eq!(arranged(800.0, 1000.0, false), Arrangement::Tall);

        let keys: BTreeSet<&str> = [
            Arrangement::Idle,
            Arrangement::Poster,
            Arrangement::Tall,
            Arrangement::Beside,
            Arrangement::Header,
        ]
        .into_iter()
        .map(Arrangement::arrives_as)
        .collect();

        assert_eq!(keys.len(), 5);
    }

    #[test]
    fn a_stacked_window_heads_the_lyrics_with_a_small_cover_and_the_words_beside_it() {
        let stage = Stage::of(800.0, 1000.0, true, room());
        let across = STAGE_INSET.mul_add(-2.0, 800.0);

        assert!(
            stage.side <= 1000.0 * theme::LISTENING_COVER_STACKED + 1e-3,
            "{stage:?}"
        );
        assert!(
            (stage.side + WORDS_BESIDE_A_HEADER + stage.words_wide - across).abs() < 1e-3,
            "{stage:?}"
        );
    }

    #[test]
    fn with_no_lyrics_the_cover_and_the_words_grow_into_the_room_the_lyrics_left() {
        let sung = Stage::of(1920.0, 1080.0, true, room());
        let alone = Stage::of(1920.0, 1080.0, false, room());

        assert!(alone.side > sung.side, "{sung:?} {alone:?}");
        assert!(alone.grown > sung.grown, "{sung:?} {alone:?}");
    }

    #[test]
    fn a_colour_made_vivid_moves_away_from_grey_and_a_grey_stays_as_it_is() {
        assert_eq!(vivid(0x0080_8080), 0x0080_8080);

        let [_, red, green, blue] = vivid(0x0060_9040).to_be_bytes();

        assert!(red < 0x60 && green > 0x90 && blue < 0x40);
    }

    #[test]
    fn the_cover_is_held_to_its_largest_and_never_shrinks_below_the_bars() {
        let vast = Stage::of(5120.0, 2880.0, false, room());
        let tiny = Stage::of(300.0, 200.0, true, room());

        assert!((vast.side - theme::LISTENING_COVER_MAX).abs() < 1e-3);
        assert!((tiny.side - room().cover_at_least).abs() < 1e-3);
    }

    #[test]
    fn lyrics_found_stand_whatever_stood_before() {
        assert_eq!(LyricsShown::of(Sought::Found, true), LyricsShown::Sheet);
        assert_eq!(LyricsShown::of(Sought::Found, false), LyricsShown::Sheet);
    }

    #[test]
    fn lyrics_left_standing_keep_their_place_while_the_next_are_looked_for() {
        assert_eq!(
            LyricsShown::of(Sought::LookingQuietly, true),
            LyricsShown::Quiet
        );
        assert_eq!(LyricsShown::of(Sought::Looking, true), LyricsShown::Looking);
        assert_eq!(LyricsShown::of(Sought::Between, true), LyricsShown::Quiet);
    }

    #[test]
    fn a_song_without_lyrics_makes_no_room_while_the_next_are_looked_for() {
        assert_eq!(
            LyricsShown::of(Sought::LookingQuietly, false),
            LyricsShown::Left
        );
        assert_eq!(LyricsShown::of(Sought::Looking, false), LyricsShown::Left);
        assert_eq!(LyricsShown::of(Sought::Between, false), LyricsShown::Left);
    }

    #[test]
    fn lyrics_missing_or_refused_leave_no_room_for_themselves() {
        assert_eq!(LyricsShown::of(Sought::Absent, true), LyricsShown::Left);
        assert!(!LyricsShown::Left.stands());
        assert!(LyricsShown::Quiet.stands());
    }

    fn sung_in(folder: &Folder) -> PathBuf {
        let sung = folder.tone("one.wav", 5);

        fs::write(
            folder.path().join("one.lrc"),
            "[00:00.50]first words\n[00:03.00]second words\n",
        )
        .expect("a sidecar beside the track");
        sung
    }

    fn listening_to(cx: &mut TestAppContext, folder: &Folder, songs: &[PathBuf]) -> Driven {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, folder);

        let mut driven = Driven::singing(cx, library, folder);

        driven.cx.update(|_, cx| cx.set_reduce_motion(true));
        driven.play(songs);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.open_the_listening_view(cx);
        });
        driven
    }

    fn close(one: Pixels, other: Pixels) -> bool {
        (one - other).abs() < px(1.0)
    }

    #[gpui::test]
    fn beside_the_lyrics_the_words_and_the_controls_stand_under_the_cover_as_wide_as_it(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let sung = sung_in(&folder);

        let mut driven = listening_to(cx, &folder, &[sung]);

        driven.cx.simulate_resize(size(px(1600.0), px(900.0)));
        driven.until_drawn("lyric-0");

        let lyrics = driven.bounds_of("listening-lyrics");
        let line = driven.bounds_of("lyric-0");
        let cover = driven.bounds_of("listening-cover-room");
        let words = driven.bounds_of("listening-words");
        let controls = driven.bounds_of("listening-controls");
        let format = driven.bounds_of("listening-format");

        let over = cover.top();
        let under = px(900.0) - controls.bottom();

        assert!(cover.left() >= px(STAGE_INSET), "{cover:?}");
        assert!((over - under).abs() <= px(6.0), "{cover:?} {controls:?}");
        assert!(close(words.left(), cover.left()), "{words:?} {cover:?}");
        assert!(close(controls.left(), cover.left()), "{controls:?}");
        assert!(close(controls.right(), cover.right()), "{controls:?}");
        assert!(close(format.left(), cover.left()), "{format:?} {cover:?}");
        assert!(close(lyrics.top(), px(0.0)), "{lyrics:?}");
        assert!(line.left() > cover.right(), "{line:?} {cover:?}");
        assert!(close(lyrics.right(), px(1600.0)), "{lyrics:?}");
        assert!(
            cover.bottom() < words.top() && words.bottom() < controls.top(),
            "{cover:?} {words:?} {controls:?}"
        );
        assert!(close(lyrics.bottom(), px(900.0)), "{lyrics:?}");
    }

    #[gpui::test]
    fn a_song_without_lyrics_stands_as_a_poster_its_words_and_controls_beside_the_cover(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let unsung = folder.tone("one.wav", 5);

        let mut driven = listening_to(cx, &folder, &[unsung]);

        driven.cx.simulate_resize(size(px(1600.0), px(900.0)));
        driven.until(|root, cx| matches!(root.lyrics.read(cx).look(), Look::Missing));
        driven.until_drawn("listening-words");
        driven.settle();

        let cover = driven.bounds_of("listening-cover-room");
        let words = driven.bounds_of("listening-words");

        let controls = driven.bounds_of("listening-controls");
        let beside = (words.top() + controls.bottom()) / 2.0;

        assert!(words.left() > cover.right(), "{words:?} {cover:?}");
        assert!(close(controls.left(), words.left()), "{controls:?}");
        assert!(close(controls.right(), words.right()), "{controls:?}");
        assert!(words.bottom() < controls.top(), "{words:?} {controls:?}");
        assert!(
            close(beside, cover.center().y),
            "{words:?} {controls:?} {cover:?}"
        );
        assert!(
            close(cover.left(), px(1600.0) - controls.right()),
            "the song stands off the window's middle: {cover:?} {controls:?}"
        );
    }

    #[gpui::test]
    fn the_room_kept_for_the_controls_holds_the_controls_drawn(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let sung = sung_in(&folder);

        let mut driven = listening_to(cx, &folder, &[sung]);

        driven.cx.simulate_resize(size(px(1600.0), px(900.0)));
        driven.until_drawn("lyric-0");

        let controls = driven.bounds_of("listening-controls");

        assert!(
            controls.size.height <= px(theme::listening_controls()),
            "{controls:?}"
        );
        assert!(
            controls.size.height > px(theme::listening_controls() - 8.0),
            "{controls:?}"
        );
    }

    #[gpui::test]
    fn over_the_lyrics_the_words_stand_beside_the_cover(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let sung = sung_in(&folder);

        let mut driven = listening_to(cx, &folder, &[sung]);

        driven.cx.simulate_resize(size(px(900.0), px(1100.0)));
        driven.until_drawn("lyric-0");

        let line = driven.bounds_of("lyric-0");
        let cover = driven.bounds_of("listening-cover-room");
        let words = driven.bounds_of("listening-words");

        assert!(close(cover.left(), px(STAGE_INSET)), "{cover:?}");
        assert!(words.left() > cover.right(), "{words:?} {cover:?}");
        assert!(close(words.right(), px(900.0 - STAGE_INSET)), "{words:?}");
        assert!(cover.bottom() < line.top(), "{cover:?} {line:?}");
    }

    const A_TITLE_OF_TWO_LINES: &str = "A Much Longer Title That Runs Past The Width Of The Column \
                                        And Has To Be Cut Somewhere Along Its Second Line";

    fn titled(folder: &Folder, name: &str, title: &str) -> PathBuf {
        folder.tagged(name, 4, &[(b"INAM", title), (b"IART", "Example Band")])
    }

    #[gpui::test]
    fn the_words_keep_one_height_whether_the_title_takes_one_line_or_two(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let short = titled(&folder, "short.wav", "Slow Water");
        let long = titled(&folder, "long.wav", A_TITLE_OF_TWO_LINES);

        let mut driven = listening_to(cx, &folder, &[short, long]);

        driven.cx.simulate_resize(size(px(1600.0), px(900.0)));
        driven.until_drawn("listening-title");

        let one_line = driven.bounds_of("listening-title");
        let words = driven.bounds_of("listening-words");
        let cover = driven.bounds_of("listening-cover-room");
        let controls = driven.bounds_of("listening-controls");

        driven.root.update(&mut driven.cx, |root, cx| {
            root.send(Command::Next, cx);
        });
        driven.until(|root, cx| {
            let view = root.listening_view.read(cx);

            view.words.leaving().is_none()
                && view
                    .words
                    .shown()
                    .is_some_and(|song| song.title.as_ref() == A_TITLE_OF_TWO_LINES)
        });

        let two_lines = driven.bounds_of("listening-title");

        assert!(
            two_lines.size.height > one_line.size.height,
            "{one_line:?} {two_lines:?}"
        );
        assert_eq!(driven.bounds_of("listening-words"), words);
        assert_eq!(driven.bounds_of("listening-cover-room"), cover);
        assert_eq!(driven.bounds_of("listening-controls"), controls);
        assert!(
            words.top() <= two_lines.top() && two_lines.bottom() <= words.bottom(),
            "{words:?} {two_lines:?}"
        );
    }

    #[gpui::test]
    fn a_song_that_does_not_sound_rests_its_cover_in_the_room_it_keeps(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let sung = sung_in(&folder);

        let mut driven = listening_to(cx, &folder, &[sung]);

        driven.until_drawn("listening-cover");

        let sounding = driven.read(|root, cx| sounds(root.player.read(cx).state().playback));
        let room = driven.bounds_of("listening-cover-room");
        let cover = driven.bounds_of("listening-cover");

        assert!(!sounding, "a player over no graph sounded");
        assert!(
            close(
                cover.size.width,
                room.size.width * motion::raised(false, false, 1.0)
            ),
            "{cover:?} {room:?}"
        );
        assert!(close(cover.size.height, cover.size.width), "{cover:?}");
        assert!(
            close(cover.center().x, room.center().x),
            "{cover:?} {room:?}"
        );
        assert!(
            close(cover.center().y, room.center().y),
            "{cover:?} {room:?}"
        );
    }

    #[gpui::test]
    fn the_lyrics_hold_the_whole_sheet_and_leave_for_a_song_without_words(cx: &mut TestAppContext) {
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
            "a song without words kept room for lyrics"
        );
        assert!(driven.cx.debug_bounds("listening-controls").is_some());
    }

    fn idle_listening_view(cx: &mut TestAppContext, folder: &Folder) -> Driven {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        let mut driven = Driven::opened_in(cx, library, folder);

        driven.cx.update(|_, cx| cx.set_reduce_motion(true));
        driven.root.update(&mut driven.cx, |root, cx| {
            root.open_the_listening_view(cx);
        });
        driven
    }

    fn is_open(driven: &mut Driven) -> bool {
        driven.read(|root, cx| root.listening_view.read(cx).is_open())
    }

    fn spoken_in(driven: &mut Driven, language: Language) {
        resonate_words::speak(language);
        driven.cx.update(|window, _| window.refresh());
        driven.settle();
    }

    #[gpui::test]
    fn a_close_button_stands_on_the_listening_view_while_a_song_plays_and_closes_it(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let sung = sung_in(&folder);

        let mut driven = listening_to(cx, &folder, &[sung]);

        driven.until_drawn("listening-close");

        assert!(driven.cx.debug_bounds("listening-controls").is_some());
        assert!(is_open(&mut driven));

        driven.click("listening-close");
        driven.until(|root, cx| !root.listening_view.read(cx).is_open());

        assert!(driven.cx.debug_bounds("listening-close").is_none());
    }

    #[gpui::test]
    fn a_close_button_stands_on_the_idle_listening_view_and_closes_it(cx: &mut TestAppContext) {
        let folder = Folder::new();

        let mut driven = idle_listening_view(cx, &folder);

        driven.until_drawn("listening-close");

        assert!(driven.cx.debug_bounds("listening-controls").is_none());

        driven.click("listening-close");
        driven.until(|root, cx| !root.listening_view.read(cx).is_open());

        assert!(driven.cx.debug_bounds("listening-close").is_none());
    }

    #[gpui::test]
    fn the_close_button_shows_only_while_the_pointer_is_near_it(cx: &mut TestAppContext) {
        let near = |driven: &mut Driven| {
            driven.read(|root, cx| root.listening_view.read(cx).near_the_close)
        };

        let folder = Folder::new();
        let mut driven = idle_listening_view(cx, &folder);

        driven.until_drawn("listening-close");

        let reach = driven.bounds_of("listening-close-reach");
        let button = driven.bounds_of("listening-close");
        let beside = point(button.left() - px(40.0), button.bottom() + px(40.0));
        let away = point(reach.left() - px(40.0), reach.bottom() + px(40.0));

        driven.hover(away);

        let at_rest = near(&mut driven);

        driven.hover(beside);

        let closing_in = near(&mut driven);

        driven.hover(button.center());

        let over_it = near(&mut driven);

        driven.hover(away);

        let gone_again = near(&mut driven);

        assert!(reach.contains(&beside) && !button.contains(&beside));
        assert_eq!(
            (at_rest, closing_in, over_it, gone_again),
            (false, true, true, false)
        );

        driven.hover(beside);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.close_the_listening_view(cx);
            root.open_the_listening_view(cx);
        });

        assert!(
            !near(&mut driven),
            "a view opened again began with its button shown"
        );
    }

    #[gpui::test]
    fn the_close_button_stands_at_the_end_corner_right_in_english_and_left_in_hebrew(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let sung = sung_in(&folder);

        let mut driven = listening_to(cx, &folder, &[sung]);

        driven.cx.simulate_resize(size(px(1600.0), px(900.0)));
        driven.until_drawn("listening-close");
        spoken_in(&mut driven, Language::English);

        let width = driven.cx.update(|window, _| window.viewport_size().width);
        let english = driven.bounds_of("listening-close");

        spoken_in(&mut driven, Language::Hebrew);

        let hebrew = driven.bounds_of("listening-close");

        assert!(
            close(width - english.right(), px(CLOSE_INSET)),
            "{english:?}"
        );
        assert!(close(hebrew.left(), px(CLOSE_INSET)), "{hebrew:?}");
        assert!(close(english.top(), px(CLOSE_INSET)), "{english:?}");
        assert!(close(hebrew.top(), px(CLOSE_INSET)), "{hebrew:?}");

        driven.click("listening-close");
        driven.until(|root, cx| !root.listening_view.read(cx).is_open());
    }

    #[gpui::test]
    fn tab_reaches_the_close_button_and_enter_closes_the_listening_view(cx: &mut TestAppContext) {
        const TAB_STOPS_AT_MOST: usize = 64;

        let folder = Folder::new();

        let mut driven = idle_listening_view(cx, &folder);

        driven.until_drawn("listening-close");

        let root = driven.root.clone();
        let reached = (0..TAB_STOPS_AT_MOST).any(|_| {
            driven.cx.simulate_keystrokes("tab");
            driven.cx.update(|window, cx| {
                root.read(cx)
                    .standing_controls
                    .at("listening-close", cx)
                    .is_focused(window)
            })
        });

        assert!(reached, "tab never reached the close button");

        driven.cx.simulate_keystrokes("enter");

        assert!(
            !is_open(&mut driven),
            "enter on the close button left the view open"
        );
    }
}
