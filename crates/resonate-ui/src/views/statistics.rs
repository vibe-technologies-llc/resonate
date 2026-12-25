use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui::{
    AnyElement, App, Context, Div, Entity, FontWeight, Pixels, Point, Role, ScrollHandle,
    SharedString, Stateful, Subscription, div, prelude::*, px, relative, rgb,
};
use resonate_core::{
    AlbumId, ArtistId, Calendar, CivilDate, TrackId,
    wrapped::{DAYS_IN_A_WEEK, FormatShares, Ranked, Rhythm},
};
use resonate_library::{
    Day, Favoured, Habits, Listened, MostListened, Statistics, Track, Window, songs_of_the_genre,
};
use resonate_words::{Brevity, weekday_name};

use crate::{
    LibraryModel, Pane, Selection, format,
    held::Rows,
    icons::Icon,
    models::{CountedOver, Portrayed, renewed},
    theme,
    views::{
        browser::{AlbumMenu, ArtistMenu, Plays, album_menu_of, artist_menu_of, portrait_frame},
        hint::Names,
        kit::{self, EndsInAnEllipsis as _, Reading as _},
        listing::{self, Pictured},
        menu::{self, Menu},
        reorder::{self, Listed, Shift},
        root::{RootView, empty, framed_cover, tall_row},
        scrollbar::Scrollbars,
        spoken::{self, Placed, Spoken as _},
    },
    words,
};

const HOURS_BETWEEN_NAMES: usize = 6;

const BARS_ALL_NAMED_AT_MOST: usize = 8;

const NAMES_ON_THE_AXIS: usize = 5;

const BARS_WIDER_THAN_THEIR_NAMES: usize = 16;

const SECONDS_A_MINUTE: u64 = 60;

const MINUTES_AN_HOUR: u64 = 60;

const CEILINGS_IN_MINUTES: [u64; 18] = [
    1, 2, 4, 6, 10, 20, 30, 40, 60, 120, 240, 360, 480, 600, 720, 960, 1_200, 1_440,
];

const MINUTES_BETWEEN_HIGHER_CEILINGS: u64 = 1_200;

type Said = fn() -> &'static str;

const WHOLE_SHARE: f32 = 1_000.0;

const WASH_OF_A_RAISED_BAR: u8 = 0x1f;

const WHOLE_STRENGTH: u8 = 0xff;

const AVATAR_LETTER_TO_SIDE: f32 = 0.42;

const HEADLINE_LEADING: f32 = 1.15;

const SCALE_LEADING: f32 = 1.4;

const COUNTS_ACROSS: usize = 4;

const COUNTS_ACROSS_WHEN_NARROW: usize = 2;

const NUMBER_ONES_ACROSS: usize = 3;

const NUMBER_ONE_REACHES_OUT: f32 = 8.0;

const GENRE_REACHES_OUT: f32 = 5.0;

const BODY_OF_A_BAR: u8 = 0x8c;

const GUIDE_LINE: u8 = 0x30;

const AVERAGE_LINE: u8 = 0xa0;

pub(crate) const BARS_AT_MOST: usize = 120;

#[derive(Clone, Copy)]
struct Kind {
    named: Said,
    row: &'static str,
    name: &'static str,
    maker: &'static str,
}

const MOST_LISTENED_TRACKS: Kind = Kind {
    named: words::statistics::most_listened_tracks,
    row: "heard-track",
    name: "most-listened-track",
    maker: "heard-track-artist",
};

const MOST_LISTENED_ALBUMS: Kind = Kind {
    named: words::statistics::most_listened_albums,
    row: "heard-album",
    name: "most-listened-album",
    maker: "heard-album-artist",
};

const MOST_LISTENED_ARTISTS: Kind = Kind {
    named: words::statistics::most_listened_artists,
    row: "heard-artist",
    name: "most-listened-artist",
    maker: "heard-artist-artist",
};

#[derive(Clone, Copy)]
enum HeardMost<'a> {
    Track(&'a Listened<TrackId>),
    Album(&'a Listened<AlbumId>),
    Artist(&'a Listened<ArtistId>),
}

impl<'a> HeardMost<'a> {
    fn at(listened: &'a MostListened, row: usize) -> Option<Self> {
        let albums_from = listened.tracks.len();
        let artists_from = albums_from + listened.albums.len();

        if row < albums_from {
            listened.tracks.get(row).map(Self::Track)
        } else if row < artists_from {
            listened.albums.get(row - albums_from).map(Self::Album)
        } else {
            listened.artists.get(row - artists_from).map(Self::Artist)
        }
    }

    const fn opens(self) -> Option<(Selection, Said)> {
        match self {
            Self::Track(_) => None,
            Self::Album(held) => Some((
                Selection::Album(held.id),
                words::statistics::open_album_hint,
            )),
            Self::Artist(held) => Some((
                Selection::Artist(held.id),
                words::statistics::open_artist_hint,
            )),
        }
    }

    fn pressed_hint(self) -> &'static str {
        self.opens()
            .map_or_else(words::statistics::play_ranked_hint, |(_, saying)| saying())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bar {
    first: Dated,
    last: Dated,
    plays: u64,
    listened: Duration,
    share: f32,
}

pub(crate) struct StatisticsPane {
    scroll: ScrollHandle,
    counted: CountedOver,
    most_listened: Arc<MostListened>,
    tracks: Rows<Track>,
    by_day: Arc<[Day]>,
    habits: Arc<Habits>,
    charted: Arc<Chart>,
    _landing: Subscription,
}

impl StatisticsPane {
    #[cfg(test)]
    pub(crate) fn scrolling(&self) -> Vec<(&'static str, ScrollHandle)> {
        vec![("statistics", self.scroll.clone())]
    }

    pub(crate) fn new(library: &Entity<LibraryModel>, cx: &mut Context<Self>) -> Self {
        let mut pane = Self {
            scroll: ScrollHandle::new(),
            counted: CountedOver::default(),
            most_listened: Arc::default(),
            tracks: Rows::default(),
            by_day: Arc::default(),
            habits: Arc::default(),
            charted: Arc::default(),
            _landing: cx.observe(library, |pane, library, cx| {
                pane.take_what_landed(&library, cx);
            }),
        };

        pane.take_what_landed(library, cx);

        pane
    }

    fn take_what_landed(&mut self, library: &Entity<LibraryModel>, cx: &mut Context<Self>) {
        let (counted, heard) = library.update(cx, |library, _| {
            (library.take_the_counts(), library.take_what_was_heard())
        });

        if counted.is_none() && heard.is_none() {
            return;
        }

        if let Some(counted) = counted {
            self.counted = counted;
        }

        if let Some(heard) = heard {
            self.most_listened = Arc::new(heard.most_listened);
            self.tracks = Rows::from(heard.tracks);

            if renewed(&mut self.by_day, heard.by_day) {
                self.charted = Arc::new(Chart::of(&self.by_day, SystemTime::now(), BARS_AT_MOST));
            }

            self.habits = Arc::new(heard.habits);
        }

        cx.notify();
    }

    pub(crate) const fn counts(&self) -> Statistics {
        self.counted.counts
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Chart {
    bars: Vec<Bar>,
    tallest: Duration,
    ceiling: Duration,
    average: Duration,
    average_share: f32,
    days_a_bar: usize,
    this_year: i64,
}

impl Chart {
    pub(crate) fn of(days: &[Day], now: SystemTime, at_most: usize) -> Self {
        Self::in_calendar(days, now, &Calendar::local(), at_most)
    }

    fn in_calendar(days: &[Day], now: SystemTime, calendar: &Calendar, at_most: usize) -> Self {
        let today = calendar.day_of(now);
        let this_year = CivilDate::of_day(today).year;

        let dated = |at: SystemTime| {
            let day = calendar.day_of(at);
            Dated {
                ago: u64::try_from(today.saturating_sub(day)).unwrap_or(0),
                date: CivilDate::of_day(day),
                this_year,
            }
        };
        let mut bars: Vec<Bar> = Vec::new();
        let days_a_bar = folded(days.len(), at_most);

        for run in days.chunks(days_a_bar) {
            let (Some(first), Some(last)) = (run.first(), run.last()) else {
                continue;
            };

            bars.push(Bar {
                first: dated(first.at),
                last: dated(last.at),
                plays: run
                    .iter()
                    .fold(0, |held, day| held.saturating_add(day.plays)),
                listened: run.iter().fold(Duration::ZERO, |held, day| {
                    held.saturating_add(day.listened)
                }),
                share: 0.0,
            });
        }

        let tallest = bars
            .iter()
            .map(|bar| bar.listened)
            .max()
            .unwrap_or(Duration::ZERO);
        let ceiling = a_round_ceiling_over(tallest);

        for bar in &mut bars {
            bar.share = share_of(bar.listened, ceiling);
        }

        let average = u32::try_from(bars.len())
            .ok()
            .filter(|drawn| *drawn > 0)
            .map_or(Duration::ZERO, |drawn| {
                bars.iter().fold(Duration::ZERO, |held, bar| {
                    held.saturating_add(bar.listened)
                }) / drawn
            });

        Self {
            bars,
            tallest,
            ceiling,
            average,
            average_share: share_of(average, ceiling),
            days_a_bar,
            this_year,
        }
    }

    fn says(&self) -> String {
        let readings = words::statistics::ChartSays {
            average: format::heard_for(self.average),
            peak: format::heard_for(self.tallest),
        }
        .said();

        match self.days_a_bar {
            0 | 1 => readings,
            days => words::statistics::ChartSaysFolded { days, readings }.said(),
        }
    }

    fn is_the_peak(&self, bar: Bar) -> bool {
        bar.plays > 0 && bar.listened == self.tallest
    }

    fn names_on_the_axis(&self) -> Vec<Option<String>> {
        let last = self.bars.len().saturating_sub(1);
        let apart = match self.bars.len() <= BARS_ALL_NAMED_AT_MOST {
            true => 1,
            false => self.bars.len().div_ceil(NAMES_ON_THE_AXIS),
        };

        self.bars
            .iter()
            .enumerate()
            .map(|(at, bar)| (last - at).is_multiple_of(apart).then(|| bar.last.named()))
            .collect()
    }
}

fn a_round_ceiling_over(tallest: Duration) -> Duration {
    let minutes = tallest.as_secs().div_ceil(SECONDS_A_MINUTE);

    let ceiling = match CEILINGS_IN_MINUTES
        .into_iter()
        .find(|ceiling| *ceiling >= minutes)
    {
        _ if tallest.is_zero() => 0,
        Some(ceiling) => ceiling,
        None => minutes.next_multiple_of(MINUTES_BETWEEN_HIGHER_CEILINGS),
    };

    Duration::from_secs(ceiling * SECONDS_A_MINUTE)
}

fn share_of(span: Duration, ceiling: Duration) -> f32 {
    match ceiling.is_zero() {
        true => 0.0,
        false => (span.as_secs_f32() / ceiling.as_secs_f32()).clamp(0.0, 1.0),
    }
}

fn on_the_scale(span: Duration) -> String {
    let minutes = span.as_secs() / SECONDS_A_MINUTE;

    match minutes / MINUTES_AN_HOUR {
        hours if hours > 0 && minutes.is_multiple_of(MINUTES_AN_HOUR) => {
            words::statistics::hours(hours)
        }

        _ => format::heard_for(span),
    }
}

const fn folded(days: usize, at_most: usize) -> usize {
    if at_most == 0 || days <= at_most {
        return 1;
    }

    days.div_ceil(at_most)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Dated {
    ago: u64,
    date: CivilDate,
    this_year: i64,
}

impl Dated {
    fn named(self) -> String {
        match self.ago {
            0 => words::statistics::today().to_owned(),
            1 => words::statistics::yesterday().to_owned(),
            _ => dated(self.date, self.this_year),
        }
    }
}

fn spanned(bar: Bar) -> String {
    if bar.first.ago == bar.last.ago {
        return bar.first.named();
    }

    words::statistics::Span {
        from: bar.first.named(),
        to: bar.last.named(),
    }
    .said()
}

fn said(bar: Bar) -> String {
    if bar.plays == 0 {
        return words::statistics::bar_unplayed(spanned(bar));
    }

    words::statistics::BarPlayed {
        count: bar.plays,
        listened: format::heard_for(bar.listened),
        span: spanned(bar),
    }
    .said()
}

fn dated(date: CivilDate, this_year: i64) -> String {
    format::opening_figures(match date.year == this_year {
        true => date.day_and_month(Brevity::Brief),
        false => date.day_month_and_year(),
    })
}

fn the_pace_of(listened: Duration, days_heard: u32, days_spanned: usize) -> String {
    let Some(a_day) = u32::try_from(days_spanned)
        .ok()
        .filter(|days| *days > 0)
        .map(|days| listened / days)
    else {
        return String::new();
    };

    words::statistics::Pace {
        daily: format::heard_for(a_day),
        heard: days_heard,
        spanned: days_spanned,
    }
    .said()
}

fn shares_of(spans: &[Duration]) -> Vec<f32> {
    let tallest = spans.iter().max().copied().unwrap_or(Duration::ZERO);

    spans.iter().map(|span| share_of(*span, tallest)).collect()
}

fn hour_named(hour: usize) -> String {
    format!("{hour:02}:00")
}

fn hour_said(hour: usize, listened: Duration) -> String {
    let hours = hour_named(hour);

    match listened.is_zero() {
        true => words::statistics::nothing_heard(hours),
        false => words::statistics::Heard {
            listened: format::heard_for(listened),
            when: hours,
        }
        .said(),
    }
}

fn weekday_said(named: &str, listened: Duration) -> String {
    match listened.is_zero() {
        true => words::statistics::nothing_heard(named),
        false => words::statistics::Heard {
            listened: format::heard_for(listened),
            when: named,
        }
        .said(),
    }
}

fn by_line(by: Option<&str>, plays: u64) -> String {
    match by {
        Some(by) => words::statistics::ByLine { by, count: plays }.said(),
        None => words::statistics::plays(plays),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SoundShares {
    high_resolution: f32,
    cd_quality: f32,
    lossy: f32,
}

impl SoundShares {
    fn of(shares: FormatShares) -> Self {
        let high = f32::from(shares.high_resolution_permille);
        let lossless = f32::from(shares.lossless_permille);

        Self {
            high_resolution: high / WHOLE_SHARE,
            cd_quality: (lossless - high).max(0.0) / WHOLE_SHARE,
            lossy: (WHOLE_SHARE - lossless).max(0.0) / WHOLE_SHARE,
        }
    }

    fn parts(self) -> [(&'static str, f32, u32); 3] {
        [
            (
                words::statistics::high_resolution(),
                self.high_resolution,
                theme::accent(),
            ),
            (
                words::statistics::cd_quality(),
                self.cd_quality,
                theme::lossless(),
            ),
            (words::statistics::lossy(), self.lossy, theme::lossy()),
        ]
    }
}

fn percent(share: f32) -> String {
    format!("{:.0}%", share * 100.0)
}

fn spelled(window: Window) -> &'static str {
    match window {
        Window::Week => words::statistics::last_week(),
        Window::Month => words::statistics::last_month(),
        Window::Year => words::statistics::last_year(),
        Window::Everything => words::statistics::all_time(),
    }
}

fn across(window: Window) -> &'static str {
    match window {
        Window::Week => words::statistics::over_the_last_week(),
        Window::Month => words::statistics::over_the_last_month(),
        Window::Year => words::statistics::over_the_last_year(),
        Window::Everything => words::statistics::all_told(),
    }
}

impl RootView {
    pub(crate) fn statistics_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let pane = self.statistics.read(cx);
        let counted = pane.counted;
        let counts = counted.counts;
        let listened = Arc::clone(&pane.most_listened);
        let chart = Arc::clone(&pane.charted);
        let habits = Arc::clone(&pane.habits);
        let days_spanned = pane.by_day.len();
        let scroll = pane.scroll.clone();
        let nothing = counts.plays == 0;

        let heard = Heard {
            counts,
            listened: &listened,
            chart: &chart,
            habits: &habits,
            days_spanned,
        };

        kit::pane()
            .child(self.statistics_heading(counted, cx))
            .when(nothing, |pane| {
                pane.child(match counted.window {
                    Window::Everything => empty(
                        Icon::Statistics,
                        words::statistics::nothing_played(),
                        Some(words::statistics::play_something()),
                    ),
                    Window::Week | Window::Month | Window::Year => empty(
                        Icon::Statistics,
                        words::statistics::nothing_in_this_window(),
                        Some(words::statistics::a_wider_window()),
                    ),
                })
            })
            .when(!nothing, |pane| {
                pane.child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .child(kit::measures_the_grid(self.rooms.grid_width.clone()))
                        .child(Scrollbars::of(cx).around(
                            "statistics-scrollbar",
                            scroll,
                            self.what_was_heard(&heard, cx),
                        )),
                )
            })
            .into_any_element()
    }

    fn statistics_heading(&self, counted: CountedOver, cx: &mut Context<Self>) -> Div {
        let chosen = self.library.read(cx).window();
        let mut windows = kit::segmented();

        for (index, offered) in Window::ALL.into_iter().enumerate() {
            windows = windows.child(
                self.in_the_pane_ring(
                    kit::segment(
                        ("statistics-window", index),
                        SharedString::new_static(spelled(offered)),
                        offered == chosen,
                    )
                    .names(words::statistics::window_hint()),
                    move |this, _, cx| {
                        this.let_go_of_the_reach_in(Shift::Listing(Listed::Heard), cx);
                        this.library
                            .update(cx, |library, cx| library.read_over(offered, cx));
                    },
                    cx,
                ),
            );
        }

        let wrapped = self.in_the_pane_ring(
            kit::button(
                "open-wrapped",
                Some(Icon::Statistics),
                words::statistics::open_wrapped(),
                words::statistics::open_wrapped_hint(),
                kit::Tone::Outlined,
            ),
            |this, _, cx| this.open_wrapped(cx),
            cx,
        );

        kit::heading().child(
            kit::heading_row()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(theme::heading_name()))
                        .gap_1()
                        .child(kit::title(words::statistics::statistics()))
                        .child(kit::subtitle(
                            words::statistics::PlaysAcross {
                                across: across(counted.window),
                                count: counted.counts.plays,
                            }
                            .said(),
                        )),
                )
                .child(wrapped)
                .child(windows),
        )
    }

    fn what_was_heard(&mut self, heard: &Heard<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let wide = f32::from(self.rooms.grid_width.get()) >= theme::statistics_two_columns();
        let scroll = self.statistics.read(cx).scroll.clone();
        let Heard {
            counts,
            listened,
            chart,
            habits,
            days_spanned,
        } = *heard;
        let tracks = listened.tracks.len();
        let albums = listened.albums.len();

        div()
            .id("statistics")
            .debug_selector(|| "statistics".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .gap_8()
            .px_6()
            .pt_5()
            .pb_8()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(the_headline(wide, counts, habits, days_spanned))
            .children(self.number_ones(wide, listened, cx))
            .child(charted(chart))
            .child(when_it_was_heard(wide, &habits.rhythm, chart.this_year))
            .children(self.the_sound_heard(wide, habits, cx))
            .child(self.most_listened_to(
                MOST_LISTENED_TRACKS,
                &listened.tracks,
                0,
                |this, held, cx| this.pictured_cover(held.album, cx),
                cx,
            ))
            .child(side_by_side(
                wide,
                self.most_listened_to(
                    MOST_LISTENED_ALBUMS,
                    &listened.albums,
                    tracks,
                    |this, held, cx| this.pictured_cover(held.album, cx),
                    cx,
                )
                .flex_1(),
                self.most_listened_to(
                    MOST_LISTENED_ARTISTS,
                    &listened.artists,
                    tracks + albums,
                    |this, held, cx| {
                        this.pictured_face(held, Portrayed::InARow, theme::row_cover(), cx)
                    },
                    cx,
                )
                .flex_1(),
            ))
    }

    fn pictured_cover(&self, album: Option<AlbumId>, cx: &mut Context<Self>) -> AnyElement {
        match album {
            Some(album) => self.cover(Pictured::Album(album), cx).into_any_element(),
            None => framed_cover(None, theme::row_cover()).into_any_element(),
        }
    }

    fn pictured_face(
        &self,
        held: &Listened<ArtistId>,
        portrayed: Portrayed,
        side: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let portrait = held
            .has_portrait
            .then(|| {
                self.library
                    .update(cx, |library, cx| library.portrait(held.id, portrayed, cx))
            })
            .flatten();

        match portrait {
            Some(art) => portrait_frame(art, side).into_any_element(),
            None => kit::avatar(&held.name, false)
                .size(px(side))
                .text_size(px(side * AVATAR_LETTER_TO_SIDE))
                .into_any_element(),
        }
    }

    fn number_ones(
        &self,
        wide: bool,
        listened: &MostListened,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let side = theme::number_one_art();
        let cover = |this: &Self, album: Option<AlbumId>, cx: &mut Context<Self>| match album {
            Some(album) => this
                .cover_sized(Pictured::Album(album), crate::Drawn::InAGrid, side, cx)
                .into_any_element(),
            None => framed_cover(None, side).into_any_element(),
        };
        let mut drawn: Vec<AnyElement> = Vec::new();

        if let Some(track) = listened.tracks.first() {
            let told = number_one(
                "top-track",
                words::statistics::top_track(),
                cover(self, track.album, cx),
                track,
                HeardMost::Track(track).pressed_hint(),
            );

            drawn.push(self.pressed_as_ranked(told, 0, cx));
        }

        if let Some(album) = listened.albums.first() {
            let told = number_one(
                "top-album",
                words::statistics::top_album(),
                cover(self, album.album, cx),
                album,
                HeardMost::Album(album).pressed_hint(),
            );

            drawn.push(self.pressed_as_ranked(told, listened.tracks.len(), cx));
        }

        if let Some(artist) = listened.artists.first() {
            let told = number_one(
                "top-artist",
                words::statistics::top_artist(),
                self.pictured_face(artist, Portrayed::InAGrid, side, cx),
                artist,
                HeardMost::Artist(artist).pressed_hint(),
            );
            let row = listened.tracks.len() + listened.albums.len();

            drawn.push(self.pressed_as_ranked(told, row, cx));
        }

        if drawn.is_empty() {
            return None;
        }

        let across = if wide { NUMBER_ONES_ACROSS } else { 1 };

        Some(kit::facts(across, drawn))
    }

    fn pressed_as_ranked(
        &self,
        told: Stateful<Div>,
        row: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pressed = self.in_the_pane_ring(
            told,
            move |this, _, cx| this.open_what_was_heard_at(row, cx),
            cx,
        );

        menu::opens_a_menu(
            pressed,
            move |this, at, cx| this.menu_of_what_was_heard_at(row, at, cx),
            cx,
        )
        .into_any_element()
    }

    fn most_listened_to<Id>(
        &self,
        kind: Kind,
        rows: &[Listened<Id>],
        reached_from: usize,
        pictured: impl Fn(&Self, &Listened<Id>, &mut Context<Self>) -> AnyElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let shares = shares_of(&rows.iter().map(|held| held.listened).collect::<Vec<_>>());
        let listened = Arc::clone(&self.statistics.read(cx).most_listened);
        let scroll = self.statistics.read(cx).scroll.clone();
        let mut listed = div().flex().flex_col().mx(px(-listing::ROW_INSET));

        for (rank, held) in rows.iter().enumerate() {
            let row = reached_from + rank;
            let Some(heard) = HeardMost::at(&listened, row) else {
                continue;
            };
            let reached = self.reaches(Shift::Listing(Listed::Heard), row, cx);
            let art = pictured(self, held, cx);

            let placed = Placing {
                rank,
                row,
                share: shares.get(rank).copied().unwrap_or(0.0),
                art,
            };
            let drawn = self.listened_row(kind, placed, held, heard, cx);

            listed = listed.child(reorder::marked(drawn, reached).when(reached, |row| {
                row.child(kit::brought_into_view(
                    scroll.clone(),
                    Rc::clone(&self.rooms.reached_unseen),
                ))
            }));
        }

        a_part((kind.named)()).gap_2().child(listed)
    }

    pub(crate) fn heard_rows(&self, cx: &App) -> usize {
        let pane = self.statistics.read(cx);

        if pane.counted.counts.plays == 0 {
            return 0;
        }

        let listened = &pane.most_listened;

        listened.tracks.len() + listened.albums.len() + listened.artists.len()
    }

    pub(crate) fn heard_a_page(&self, cx: &App) -> usize {
        let seen = f32::from(self.statistics.read(cx).scroll.bounds().size.height);

        ((seen / theme::tall_row_height()) as usize).max(1)
    }

    pub(crate) fn open_what_was_heard_at(&mut self, row: usize, cx: &mut Context<Self>) {
        let pane = self.statistics.read(cx);
        let listened = Arc::clone(&pane.most_listened);
        let Some(heard) = HeardMost::at(&listened, row) else {
            return;
        };

        match heard {
            HeardMost::Track(held) => {
                let tracks = pane.tracks.clone();
                let Some(start) = tracks.iter().position(|track| track.id == held.id) else {
                    return;
                };

                self.play_rows(&tracks, start, cx);
            }

            HeardMost::Album(held) => self.opened(Selection::Album(held.id), cx),
            HeardMost::Artist(held) => self.opened(Selection::Artist(held.id), cx),
        }
    }

    fn menu_of_what_was_heard_at(&self, row: usize, at: Point<Pixels>, cx: &App) -> Menu {
        let pane = self.statistics.read(cx);
        let library = self.library.read(cx);
        let Some(heard) = HeardMost::at(&pane.most_listened, row) else {
            return Menu::at(at);
        };

        match heard {
            HeardMost::Track(held) => {
                let Some(index) = pane.tracks.iter().position(|track| track.id == held.id) else {
                    return Menu::at(at);
                };

                self.track_row_menu(at, &pane.tracks, index, Plays::TheseRows, None, cx)
            }

            HeardMost::Album(held) => {
                let album = library.album_of(held.id);

                album_menu_of(
                    at,
                    &AlbumMenu {
                        id: held.id,
                        title: SharedString::from(held.name.clone()),
                        artist: held.by.clone().map(SharedString::from),
                        owner: album.and_then(|album| album.artist_id),
                        favourite: library
                            .favours(Favoured::Album(held.id), library.favoured_album(held.id)),
                        missing: album.map_or(0, |album| album.missing),
                        has_cover_art: album.is_some_and(|album| album.has_cover_art),
                        on_its_page: false,
                    },
                )
            }

            HeardMost::Artist(held) => artist_menu_of(
                at,
                &ArtistMenu {
                    id: held.id,
                    name: SharedString::from(held.name.clone()),
                    favourite: library.favoured_artist(held.id),
                    on_its_page: false,
                },
            ),
        }
    }

    fn maker_of(&self, heard: HeardMost<'_>, cx: &App) -> Option<ArtistId> {
        match heard {
            HeardMost::Track(held) => self
                .statistics
                .read(cx)
                .tracks
                .iter()
                .find(|track| track.id == held.id)
                .and_then(|track| track.artist_id),
            HeardMost::Album(held) => self
                .library
                .read(cx)
                .album_of(held.id)
                .and_then(|album| album.artist_id),
            HeardMost::Artist(_) => None,
        }
    }

    fn listened_row<Id>(
        &self,
        kind: Kind,
        placed: Placing,
        held: &Listened<Id>,
        heard: HeardMost<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Placing {
            rank,
            row,
            share,
            art,
        } = placed;
        let name = SharedString::from(held.name.clone());
        let listened = format::heard_for(held.listened);
        let said = by_line(held.by.as_deref(), held.plays);

        let label = spoken::joined([held.name.as_str(), &said, &listened]);

        let named = match heard.opens() {
            Some((selection, saying)) => div()
                .flex_in_reading_order()
                .min_w(px(0.0))
                .text_color(rgb(theme::text()))
                .child(self.opens((kind.name, rank), name, saying(), Some(selection), cx))
                .into_any_element(),
            None => a_name(name).into_any_element(),
        };
        let line = match (held.by.clone(), self.maker_of(heard, cx)) {
            (Some(by), Some(maker)) => div()
                .flex_in_reading_order()
                .min_w(px(0.0))
                .gap_1()
                .text_size(px(theme::text_xs()))
                .text_color(rgb(theme::faint()))
                .child(
                    self.opens(
                        (kind.maker, rank),
                        SharedString::from(by),
                        words::statistics::open_artist_hint(),
                        Some(Selection::Artist(maker)),
                        cx,
                    )
                    .debug_selector(move || format!("{}-{rank}", kind.maker)),
                )
                .child(
                    kit::figure(words::statistics::after_the_maker(held.plays))
                        .flex_none()
                        .text_color(rgb(theme::faint())),
                ),
            (Some(_) | None, _) => a_faint_line(said),
        };

        let drawn = tall_row(false)
            .id((kind.row, rank))
            .debug_selector(move || format!("{}-{rank}", kind.row))
            .listed_as(|| label)
            .cursor_pointer()
            .hover(|entry| entry.bg(rgb(theme::hover())))
            .child(listing::number_cell(SharedString::from(
                (rank + 1).to_string(),
            )))
            .child(art)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(named)
                    .child(line),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(theme::row_plays()))
                    .child(a_meter(share, rank == 0)),
            )
            .child(
                kit::figure(listened)
                    .flex_none()
                    .w(px(theme::row_length()))
                    .text_at_the_end(),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.open_what_was_heard_at(row, cx)));

        menu::opens_a_reachable_menu(
            drawn,
            self.at_the_reach(Shift::Listing(Listed::Heard), row, cx),
            move |this, at, cx| this.menu_of_what_was_heard_at(row, at, cx),
            cx,
        )
    }

    fn the_sound_heard(&self, wide: bool, habits: &Habits, cx: &mut Context<Self>) -> Option<Div> {
        let genres = (!habits.genres.is_empty()).then(|| self.genres_heard(&habits.genres, cx));
        let sound = habits.formats.map(sound_heard);

        match (genres, sound) {
            (Some(genres), Some(sound)) => Some(side_by_side(wide, genres, sound)),

            (Some(alone), None) | (None, Some(alone)) => Some(alone),

            (None, None) => None,
        }
    }

    fn genres_heard(&self, genres: &[Ranked], cx: &mut Context<Self>) -> Div {
        let shares = shares_of(
            &genres
                .iter()
                .map(|genre| genre.listened)
                .collect::<Vec<_>>(),
        );
        let of = genres.len();
        let mut listed = div()
            .flex()
            .flex_col()
            .id("genres-most-heard")
            .named_as(Role::List, words::statistics::genres_most_heard(), "")
            .gap_3();

        for (at, (genre, share)) in genres.iter().zip(shares).enumerate() {
            let drawn = a_genre(genre, share, Placed { at, of });

            listed = listed.child(match songs_of_the_genre(&genre.name) {
                Some(asked) => self.in_the_pane_ring(
                    pressable(drawn, GENRE_REACHES_OUT).names(words::statistics::open_genre_hint()),
                    move |this, window, cx| {
                        this.search_instead(asked.clone(), window, cx);
                        this.choose_pane(Pane::Tracks, cx);
                    },
                    cx,
                ),
                None => drawn,
            });
        }

        a_part(words::statistics::genres_most_heard()).child(listed)
    }
}

struct Placing {
    rank: usize,
    row: usize,
    share: f32,
    art: AnyElement,
}

#[derive(Clone, Copy)]
struct Heard<'a> {
    counts: Statistics,
    listened: &'a MostListened,
    chart: &'a Chart,
    habits: &'a Habits,
    days_spanned: usize,
}

fn a_name(name: SharedString) -> Div {
    div()
        .min_w(px(0.0))
        .text_color(rgb(theme::text()))
        .truncate()
        .ends_in_an_ellipsis()
        .child(name)
}

fn a_faint_line(text: String) -> Div {
    kit::figure(text)
        .text_color(rgb(theme::faint()))
        .truncate()
        .ends_in_an_ellipsis()
}

fn a_part(named: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .gap_4()
        .child(kit::shelf_name(named))
}

fn side_by_side(wide: bool, one: impl IntoElement, other: impl IntoElement) -> Div {
    let holder = |element: AnyElement| {
        div()
            .flex()
            .flex_col()
            .min_w(px(0.0))
            .when(wide, |holder| holder.flex_1())
            .when(!wide, |holder| holder.w_full())
            .child(element)
    };

    div()
        .flex_in_reading_order()
        .w_full()
        .gap_x_12()
        .gap_y_8()
        .when(!wide, |row| row.flex_col())
        .child(holder(one.into_any_element()))
        .child(holder(other.into_any_element()))
}

fn the_headline(wide: bool, counts: Statistics, habits: &Habits, days_spanned: usize) -> Div {
    let reading = format::heard_for(counts.listened);
    let pace = the_pace_of(counts.listened, habits.rhythm.days_heard, days_spanned);

    let listened = div()
        .id("statistics-headline")
        .read_plainly(
            &words::statistics::TimeListenedSaid {
                pace: &pace,
                reading: &reading,
            }
            .said(),
        )
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .child(kit::eyebrow(words::statistics::time_listened()))
        .child(
            kit::figure(reading)
                .font(theme::ui(FontWeight::SEMIBOLD))
                .text_size(px(theme::text_lyric()))
                .line_height(relative(HEADLINE_LEADING))
                .text_color(rgb(theme::text())),
        )
        .child(kit::figure(pace).text_color(rgb(theme::muted())));
    let across = if wide {
        COUNTS_ACROSS
    } else {
        COUNTS_ACROSS_WHEN_NARROW
    };

    div()
        .flex_in_reading_order()
        .w_full()
        .gap_6()
        .when(!wide, |band| band.flex_col())
        .child(listened)
        .child(
            div()
                .flex()
                .flex_col()
                .when(wide, |holder| holder.flex_1())
                .min_w(px(0.0))
                .child(kit::facts(across, counted(counts))),
        )
}

fn counted(counts: Statistics) -> Vec<AnyElement> {
    [
        ("plays", words::statistics::plays_tile(), counts.plays),
        (
            "tracks-heard",
            words::statistics::tracks_heard(),
            counts.tracks,
        ),
        (
            "albums-heard",
            words::statistics::albums_heard(),
            counts.albums,
        ),
        (
            "artists-heard",
            words::statistics::artists_heard(),
            counts.artists,
        ),
    ]
    .into_iter()
    .map(|(id, named, count)| a_count(id, named, format::count(count)).into_any_element())
    .collect()
}

fn a_count(id: &'static str, named: &'static str, reading: String) -> Stateful<Div> {
    div()
        .id(id)
        .read_plainly(&format!("{named}: {reading}"))
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .child(kit::eyebrow(named))
        .child(
            kit::figure(reading)
                .font(theme::ui(FontWeight::MEDIUM))
                .text_size(px(theme::text_xl()))
                .line_height(px(theme::text_lyric() * HEADLINE_LEADING))
                .text_color(rgb(theme::text())),
        )
}

fn moments(wide: bool, rhythm: &Rhythm, this_year: i64) -> Option<Div> {
    let mut drawn: Vec<AnyElement> = Vec::new();

    if let Some(busiest) = rhythm.busiest_day {
        drawn.push(moment(
            "busiest-day",
            words::statistics::busiest_day(),
            dated(busiest.date, this_year),
            words::statistics::listened(format::heard_for(busiest.listened)),
        ));
    }

    if let Some(streak) = rhythm.longest_streak {
        drawn.push(moment(
            "longest-run",
            words::statistics::longest_run(),
            words::statistics::days(streak.days),
            words::statistics::from(dated(streak.from, this_year)),
        ));
    }

    if let Some(hour) = rhythm.busiest_hour() {
        drawn.push(moment(
            "most-often-at",
            words::statistics::most_often_at(),
            hour_named(hour),
            words::statistics::listened(format::heard_for(rhythm.hours[hour])),
        ));
    }

    if let Some(day) = rhythm.busiest_weekday() {
        drawn.push(moment(
            "most-often-on",
            words::statistics::most_often_on(),
            weekday_name(Brevity::Full, day),
            words::statistics::listened(format::heard_for(rhythm.weekdays[day])),
        ));
    }

    let across = if wide {
        drawn.len()
    } else {
        COUNTS_ACROSS_WHEN_NARROW
    };

    (!drawn.is_empty()).then(|| kit::facts(across, drawn))
}

fn when_it_was_heard(wide: bool, rhythm: &Rhythm, this_year: i64) -> Div {
    a_part(words::statistics::when_you_listen())
        .gap_6()
        .children(moments(wide, rhythm, this_year))
        .child(side_by_side(
            wide,
            hours_heard(rhythm),
            weekdays_heard(rhythm),
        ))
}

fn moment(id: &'static str, named: &'static str, reading: String, note: String) -> AnyElement {
    div()
        .id(id)
        .read_plainly(&format!("{named}: {reading}, {note}"))
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .gap_0p5()
        .child(kit::eyebrow(named))
        .child(
            kit::figure(reading)
                .text_size(px(theme::text_lg()))
                .text_color(rgb(theme::text())),
        )
        .child(kit::figure(note).text_color(rgb(theme::faint())))
        .into_any_element()
}

fn listed_days(chart: &Chart) -> Stateful<Div> {
    let mut bars = div()
        .id("listening-by-day")
        .named_as(Role::List, words::statistics::listening_by_day(), "")
        .flex()
        .w_full()
        .flex_none()
        .items_end()
        .h(px(theme::chart_height()))
        .gap(px(theme::CHART_BAR_GAP));

    for (index, bar) in chart.bars.iter().copied().enumerate() {
        bars = bars.child(drawn_bar(
            index,
            bar,
            chart.bars.len(),
            chart.is_the_peak(bar),
        ));
    }

    bars
}

fn a_guide(from_the_top: f32, colour: gpui::Rgba) -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(relative(from_the_top))
        .h(px(theme::FRAME_BORDER))
        .bg(colour)
}

fn a_reading_of_the_scale(from_the_top: f32, reading: String) -> Div {
    let line = theme::text_xs() * SCALE_LEADING;

    kit::figure(reading)
        .absolute()
        .left_0()
        .top(px(theme::chart_height() * from_the_top - line / 2.0))
        .line_height(px(line))
}

fn named_beneath(names: Vec<Option<String>>) -> Div {
    let of = names.len();
    let crowded = of > BARS_WIDER_THAN_THEIR_NAMES;

    div()
        .flex()
        .w_full()
        .gap(px(theme::CHART_BAR_GAP))
        .children(names.into_iter().enumerate().map(|(at, name)| {
            div()
                .flex()
                .flex_1()
                .min_w(px(theme::CHART_BAR))
                .h(px(theme::text_xs() * SCALE_LEADING))
                .when_else(
                    crowded && at == 0,
                    |under| under.justify_start(),
                    |under| {
                        under.when_else(
                            crowded && at + 1 == of,
                            |under| under.justify_end(),
                            |under| under.justify_center(),
                        )
                    },
                )
                .children(name.map(|name| kit::figure(name).flex_none()))
        }))
}

fn charted(chart: &Chart) -> Div {
    let halfway = chart.ceiling / 2;
    let scale = [(0.0, chart.ceiling), (0.5, halfway), (1.0, Duration::ZERO)];
    let guide_colour = theme::tinted(theme::text(), GUIDE_LINE);

    let plot = div()
        .relative()
        .w_full()
        .children(scale.map(|(at, _)| a_guide(at, guide_colour)))
        .when(chart.average_share > 0.0, |plot| {
            plot.child(a_guide(
                1.0 - chart.average_share,
                theme::tinted(theme::accent(), AVERAGE_LINE),
            ))
        })
        .child(listed_days(chart));
    let readings = div()
        .relative()
        .flex_none()
        .w(px(theme::chart_axis()))
        .h(px(theme::chart_height()))
        .children(scale.map(|(at, span)| {
            let reading = match span.is_zero() {
                true => "0".to_owned(),
                false => on_the_scale(span),
            };

            a_reading_of_the_scale(at, reading)
        }));

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex_in_reading_order()
                .flex_wrap()
                .items_baseline()
                .justify_between()
                .gap_x_4()
                .gap_y_1()
                .child(kit::shelf_name(words::statistics::listening_by_day()))
                .child(kit::figure(chart.says())),
        )
        .child(
            div().flex().w_full().child(readings).child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_2()
                    .child(plot)
                    .child(named_beneath(chart.names_on_the_axis())),
            ),
        )
}

fn a_fill(heard: bool, lit: bool) -> gpui::Rgba {
    match (heard, lit) {
        (false, _) => theme::tinted(theme::soft_edge(), WHOLE_STRENGTH),
        (true, true) => theme::tinted(theme::accent(), WHOLE_STRENGTH),
        (true, false) => theme::tinted(theme::accent(), BODY_OF_A_BAR),
    }
}

struct Standing {
    said: SharedString,
    placed: Placed,
    share: f32,
    fill: gpui::Rgba,
    widest: f32,
}

fn a_standing_bar(id: (&'static str, usize), standing: Standing) -> Stateful<Div> {
    let Standing {
        said,
        placed,
        share,
        fill,
        widest,
    } = standing;
    let raised = said.clone();

    div()
        .id(id)
        .listed_as(|| said)
        .placed(placed)
        .flex()
        .flex_1()
        .flex_col()
        .items_center()
        .justify_end()
        .h_full()
        .min_w(px(theme::CHART_BAR))
        .rounded_t_sm()
        .hover(|column| column.bg(theme::tinted(theme::accent(), WASH_OF_A_RAISED_BAR)))
        .names_when_raised(move || raised.clone())
        .child(
            div()
                .w_full()
                .max_w(px(widest))
                .h(relative(share))
                .min_h(px(theme::CHART_BASELINE))
                .rounded_t_sm()
                .bg(fill),
        )
}

fn drawn_bar(index: usize, bar: Bar, of: usize, peak: bool) -> Stateful<Div> {
    a_standing_bar(
        ("listening-day", index),
        Standing {
            said: SharedString::from(said(bar)),
            placed: Placed { at: index, of },
            share: bar.share,
            fill: a_fill(bar.plays > 0, peak),
            widest: theme::chart_bar_widest(),
        },
    )
}

#[derive(Clone, Debug, PartialEq)]
struct Column {
    said: String,
    share: f32,
    lit: bool,
}

fn columns_of(spans: &[Duration], said: impl Fn(usize, Duration) -> String) -> Vec<Column> {
    let shares = shares_of(spans);

    spans
        .iter()
        .zip(shares)
        .enumerate()
        .map(|(at, (span, share))| Column {
            said: said(at, *span),
            share,
            lit: share >= 1.0,
        })
        .collect()
}

fn listed_columns(
    id: &'static str,
    named: &'static str,
    columns: Vec<Column>,
    bar_id: &'static str,
    widest: f32,
) -> Stateful<Div> {
    let of = columns.len();
    let mut bars = div()
        .id(id)
        .named_as(Role::List, named, "")
        .flex()
        .w_full()
        .flex_none()
        .items_end()
        .h(px(theme::rhythm_height()))
        .gap(px(theme::CHART_BAR_GAP));

    for (at, column) in columns.into_iter().enumerate() {
        bars = bars.child(a_standing_bar(
            (bar_id, at),
            Standing {
                said: SharedString::from(column.said),
                placed: Placed { at, of },
                share: column.share,
                fill: a_fill(column.share > 0.0, column.lit),
                widest,
            },
        ));
    }

    bars
}

fn a_rhythm(named: &'static str, columns: Stateful<Div>, names: Vec<Option<String>>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(kit::card_title(named))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(columns)
                .child(named_beneath(names)),
        )
}

fn hours_heard(rhythm: &Rhythm) -> Div {
    let names = (0..rhythm.hours.len())
        .map(|hour| {
            hour.is_multiple_of(HOURS_BETWEEN_NAMES)
                .then(|| hour_named(hour))
        })
        .collect();
    let columns = listed_columns(
        "listening-by-hour",
        words::statistics::listening_by_hour(),
        columns_of(&rhythm.hours, hour_said),
        "listening-hour",
        theme::hour_bar_widest(),
    );

    a_rhythm(words::statistics::when_in_the_day(), columns, names)
}

fn weekdays_heard(rhythm: &Rhythm) -> Div {
    let names = (0..DAYS_IN_A_WEEK)
        .map(|day| Some(weekday_name(Brevity::Brief, day)))
        .collect();
    let columns = listed_columns(
        "listening-by-weekday",
        words::statistics::listening_by_weekday(),
        columns_of(&rhythm.weekdays, |at, listened| {
            weekday_said(&weekday_name(Brevity::Full, at), listened)
        }),
        "listening-weekday",
        theme::chart_bar_widest(),
    );

    a_rhythm(words::statistics::when_in_the_week(), columns, names)
}

fn a_meter(share: f32, lit: bool) -> Div {
    div()
        .w_full()
        .h(px(theme::meter_height()))
        .rounded_full()
        .overflow_hidden()
        .bg(theme::tinted(theme::text(), GUIDE_LINE))
        .child(
            div()
                .h_full()
                .w(relative(share))
                .rounded_full()
                .bg(a_fill(true, lit)),
        )
}

fn pressable(told: Stateful<Div>, reaches_out: f32) -> Stateful<Div> {
    told.m(px(-reaches_out))
        .p(px(reaches_out))
        .rounded_md()
        .cursor_pointer()
        .hover(|told| told.bg(rgb(theme::hover())))
}

fn a_genre(genre: &Ranked, share: f32, placed: Placed) -> Stateful<Div> {
    let heard = format::heard_for(genre.listened);

    div()
        .id(("genre-heard", placed.at))
        .debug_selector(move || format!("genre-heard-{}", placed.at))
        .listed_as(|| {
            SharedString::from(
                words::statistics::GenreHeard {
                    genre: &genre.name,
                    listened: &heard,
                }
                .said(),
            )
        })
        .placed(placed)
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex_in_reading_order()
                .items_center()
                .gap_2()
                .text_size(px(theme::text_sm()))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(a_name(SharedString::from(genre.name.clone()))),
                )
                .child(kit::figure(heard).flex_none()),
        )
        .child(a_meter(share, placed.at == 0))
}

fn sound_heard(shares: FormatShares) -> Div {
    let parts = SoundShares::of(shares).parts();
    let lead = div()
        .flex_in_reading_order()
        .items_baseline()
        .gap_2()
        .child(
            kit::figure(percent(f32::from(shares.lossless_permille) / WHOLE_SHARE))
                .font(theme::ui(FontWeight::SEMIBOLD))
                .text_size(px(theme::text_title()))
                .text_color(rgb(theme::text())),
        )
        .child(kit::figure(words::statistics::of_it_lossless()).text_color(rgb(theme::muted())));
    let stacked =
        div()
            .flex_in_reading_order()
            .w_full()
            .h(px(theme::meter_height()))
            .gap(px(theme::CHART_BAR_GAP))
            .children(parts.iter().filter(|(_, share, _)| *share > 0.0).map(
                |(_, share, colour)| {
                    div()
                        .h_full()
                        .w(relative(*share))
                        .rounded_full()
                        .bg(rgb(*colour))
                },
            ));
    let legend = div().flex().flex_col().gap_2().children(
        parts
            .iter()
            .filter(|(_, share, _)| *share > 0.0)
            .enumerate()
            .map(|(at, (named, share, colour))| {
                let reading = percent(*share);

                div()
                    .id(("sound-heard", at))
                    .read_plainly(&format!("{named}: {reading}"))
                    .flex_in_reading_order()
                    .items_center()
                    .gap_2()
                    .text_size(px(theme::text_sm()))
                    .text_color(rgb(theme::text()))
                    .child(
                        div()
                            .flex_none()
                            .size(px(theme::legend_mark()))
                            .rounded_full()
                            .bg(rgb(*colour)),
                    )
                    .child(div().flex_1().min_w(px(0.0)).child(*named))
                    .child(kit::figure(reading).flex_none())
            }),
    );

    a_part(words::statistics::the_sound_you_hear()).child(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(lead)
            .child(stacked)
            .child(legend),
    )
}

fn number_one<Id>(
    id: &'static str,
    named: &'static str,
    art: AnyElement,
    held: &Listened<Id>,
    pressed_hint: &'static str,
) -> Stateful<Div> {
    let heard = format::heard_for(held.listened);
    let name = held.name.as_str();
    let line = by_line(held.by.as_deref(), held.plays);

    let told = div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .named_as(
            Role::Button,
            &format!("{named}: {name}, {line}, {heard}"),
            pressed_hint,
        )
        .names(pressed_hint)
        .flex_in_reading_order()
        .items_center()
        .gap_3()
        .min_w(px(0.0))
        .child(art)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap_0p5()
                .child(kit::eyebrow(named))
                .child(
                    a_name(SharedString::from(name.to_owned()))
                        .text_size(px(theme::text_base()))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(a_faint_line(line))
                .child(kit::figure(heard)),
        );

    pressable(told, NUMBER_ONE_REACHES_OUT)
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::UNIX_EPOCH};

    use gpui::TestAppContext;
    use resonate_core::TrackId;
    use resonate_library::{Library, TrackQuery};

    use super::*;
    use crate::{
        Pane,
        driven::{Driven, Folder},
        views::spoken::node_of,
    };

    fn heard_once(folder: &Folder) -> (Arc<Library>, TrackId) {
        for title in ["Slow Water", "Money", "Time"] {
            folder.tone(&format!("{title}.wav"), 1);
        }

        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, folder);

        let track = library
            .tracks(&TrackQuery::default())
            .expect("the scanned tracks")
            .remove(0);
        let counted = library
            .track_played(&track.location, track.span, Duration::ZERO)
            .expect("the catalog counts the play")
            .expect("the catalog holds the row");

        library
            .listened(counted.listen, Duration::from_secs(90))
            .expect("the catalog keeps the time");

        (library, track.id)
    }

    fn statistics_shown(cx: &mut TestAppContext, folder: &Folder) -> (Driven, TrackId) {
        let (library, track) = heard_once(folder);
        let mut driven = Driven::opened_in(cx, library, folder);

        driven.click("tab-statistics");
        driven.until(|root, cx| root.heard_rows(cx) == 1);

        (driven, track)
    }

    fn reached_at(driven: &mut Driven) -> Option<(Shift, usize)> {
        driven.read(|root, cx| root.reached(cx).map(|reach| (reach.shift, reach.row)))
    }

    fn tabbed_onto(driven: &mut Driven, named: &'static str) -> bool {
        const TAB_STOPS_AT_MOST: usize = 64;

        let root = driven.root.clone();
        (0..TAB_STOPS_AT_MOST).any(|_| {
            driven.cx.simulate_keystrokes("tab");
            driven
                .cx
                .update(|window, cx| root.read(cx).controls.at(named, cx).is_focused(window))
        })
    }

    #[gpui::test]
    fn what_was_heard_is_read_once_the_pane_is_shown_and_ranked_under_its_heading(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (library, _) = heard_once(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        assert_eq!(driven.read(|root, cx| root.heard_rows(cx)), 0);

        driven.click("tab-statistics");
        driven.until(|root, cx| root.heard_rows(cx) == 1);

        assert_eq!(driven.read(|root, _| root.pane), Pane::Statistics);
        assert!(driven.cx.debug_bounds("open-wrapped").is_some());

        for window in 0..Window::ALL.len() {
            assert!(
                driven
                    .cx
                    .debug_bounds(Box::leak(
                        format!("statistics-window-{window}").into_boxed_str()
                    ))
                    .is_some()
            );
        }
    }

    #[gpui::test]
    fn the_statistics_pane_reads_when_things_were_heard_and_keeps_the_one_run_the_keys_walk(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (library, _) = heard_once(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        let root = driven.root.clone();

        driven.settle();

        driven.read(|root, cx| {
            let statistics = root.statistics.read(cx);

            assert!(
                statistics.most_listened.tracks.is_empty(),
                "what was heard is read only once Statistics is shown"
            );
            assert_eq!(statistics.habits.rhythm.days_heard, 0);
        });

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.set_pane(Pane::Statistics, cx));
        });
        driven.settle();

        driven.read(|root, cx| {
            let statistics = root.statistics.read(cx);
            let habits = &statistics.habits;

            assert_eq!(habits.rhythm.days_heard, 1);
            assert_eq!(
                habits.rhythm.hours.iter().sum::<Duration>(),
                Duration::from_secs(90)
            );
            assert!(habits.formats.is_some(), "what was heard has a sound");
            assert_eq!(statistics.most_listened.tracks.len(), 1);
            assert_eq!(root.heard_rows(cx), 1, "a track of no album by nobody");
        });
    }

    #[gpui::test]
    fn a_window_pressed_reads_what_was_heard_over_it_and_names_the_last_one_until_it_lands(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, _) = statistics_shown(cx, &folder);

        let read_before = driven.read(|root, cx| root.statistics.read(cx).counted.window);

        let root = driven.root.clone();
        let named_while_reading = driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.library
                    .update(cx, |library, cx| library.read_over(Window::Week, cx));
                (
                    root.library.read(cx).window(),
                    root.statistics.read(cx).counted.window,
                )
            })
        });

        assert_ne!(read_before, Window::Week);
        assert_eq!(named_while_reading, (Window::Week, read_before));

        driven.until(|root, cx| root.statistics.read(cx).counted.window == Window::Week);

        driven.click("statistics-window-2");
        driven.until(|root, cx| root.library.read(cx).window() == Window::Year);
        driven.until(|root, cx| root.heard_rows(cx) == 1);

        driven.click("statistics-window-3");
        driven.until(|root, cx| root.library.read(cx).window() == Window::Everything);
        driven.until(|root, cx| root.heard_rows(cx) == 1);
    }

    #[gpui::test]
    fn the_arrows_reach_what_was_heard_most_and_enter_plays_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, track) = statistics_shown(cx, &folder);

        driven.cx.simulate_keystrokes("down");

        assert_eq!(
            reached_at(&mut driven),
            Some((Shift::Listing(Listed::Heard), 0))
        );

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| !root.player.read(cx).queue().is_empty());

        assert_eq!(driven.queue(), [track]);
    }

    const EVERY_KIND: [&str; 3] = ["one.wav", "two.wav", "three.wav"];

    fn ranked_of_every_kind(cx: &mut TestAppContext, folder: &Folder) -> (Driven, Arc<Library>) {
        for (file, title) in EVERY_KIND.into_iter().zip(["Reed", "Tide", "Marsh"]) {
            folder.tagged(
                file,
                2,
                &[
                    (b"INAM", title),
                    (b"IART", "Kestrel"),
                    (b"IPRD", "Salt Meadow"),
                    (b"IGNR", "Folk"),
                ],
            );
        }

        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, folder);

        let tracks = library
            .tracks(&TrackQuery::default())
            .expect("the scanned tracks");

        for (track, minutes) in tracks.iter().zip([3, 2]) {
            let counted = library
                .track_played(&track.location, track.span, Duration::ZERO)
                .expect("the catalog counts the play")
                .expect("the catalog holds the row");

            library
                .listened(counted.listen, Duration::from_secs(minutes * 60))
                .expect("the catalog keeps the time");
        }

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), folder);

        driven.click("tab-statistics");
        driven.until(|root, cx| root.heard_rows(cx) == 4);

        (driven, library)
    }

    fn ranked(driven: &mut Driven) -> Arc<MostListened> {
        driven.read(|root, cx| Arc::clone(&root.statistics.read(cx).most_listened))
    }

    fn scrolled_to(driven: &mut Driven, row: usize) {
        for _ in 0..=row {
            driven.cx.simulate_keystrokes("down");
            driven.settle();
        }
    }

    #[gpui::test]
    fn a_ranked_song_pressed_plays_the_ranking_from_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _) = ranked_of_every_kind(cx, &folder);
        let songs: Vec<TrackId> = ranked(&mut driven)
            .tracks
            .iter()
            .map(|held| held.id)
            .collect();

        scrolled_to(&mut driven, 1);
        driven.click("heard-track-1");
        driven.until(|root, cx| !root.player.read(cx).queue().is_empty());

        assert_eq!(driven.queue(), songs);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).state().queue_position),
            Some(1)
        );
    }

    #[gpui::test]
    fn a_ranked_album_and_artist_open_wherever_their_rows_are_pressed(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _) = ranked_of_every_kind(cx, &folder);
        let ranked = ranked(&mut driven);

        for (row, pressed, opens) in [
            (2, "heard-album-0", Selection::Album(ranked.albums[0].id)),
            (3, "heard-artist-0", Selection::Artist(ranked.artists[0].id)),
            (
                0,
                "heard-track-artist-0",
                Selection::Artist(ranked.artists[0].id),
            ),
        ] {
            scrolled_to(&mut driven, row);
            driven.click(pressed);

            assert_eq!(
                driven.read(|root, cx| (root.pane, root.library.read(cx).selection())),
                (Pane::Tracks, opens),
                "{pressed}"
            );
            assert!(driven.queue().is_empty(), "{pressed} played something");

            driven.click("tab-statistics");
            driven.until(|root, cx| root.heard_rows(cx) == 4);
            driven.cx.update(|_, cx| {
                driven.root.update(cx, |root, cx| {
                    root.let_go_of_the_reach_in(Shift::Listing(Listed::Heard), cx);
                });
            });
        }
    }

    #[gpui::test]
    fn the_number_ones_answer_a_press_as_their_rows_do(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _) = ranked_of_every_kind(cx, &folder);
        let ranked = ranked(&mut driven);

        driven.click("top-album");

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).selection()),
            Selection::Album(ranked.albums[0].id)
        );

        driven.click("tab-statistics");
        driven.until(|root, cx| root.heard_rows(cx) == 4);
        driven.click("top-artist");

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).selection()),
            Selection::Artist(ranked.artists[0].id)
        );

        driven.click("tab-statistics");
        driven.until(|root, cx| root.heard_rows(cx) == 4);

        assert!(
            tabbed_onto(&mut driven, "top-track"),
            "tab never reached the top song"
        );

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| !root.player.read(cx).queue().is_empty());

        assert_eq!(driven.queue()[0], ranked.tracks[0].id);
    }

    #[gpui::test]
    fn a_ranked_row_offers_the_menu_of_what_it_ranks(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _) = ranked_of_every_kind(cx, &folder);

        for (row, pressed, offered) in [
            (0, "heard-track-0", crate::words::menu::play_next()),
            (1, "heard-album-0", crate::words::menu::open_album()),
            (0, "heard-artist-0", crate::words::menu::open_artist()),
        ] {
            scrolled_to(&mut driven, row);
            driven.right_click(pressed);

            assert!(
                driven.read(|root, cx| {
                    root.menu
                        .read(cx)
                        .opened()
                        .is_some_and(|menu| menu.offering(offered).is_some())
                }),
                "{pressed} offers no {offered}"
            );

            driven.cx.simulate_keystrokes("escape");
            driven.settle();
        }
    }

    #[gpui::test]
    fn a_genre_pressed_lists_every_song_of_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _) = ranked_of_every_kind(cx, &folder);

        scrolled_to(&mut driven, 0);
        driven.click("genre-heard-0");
        driven.until(|root, cx| {
            root.pane == Pane::Tracks && root.library.read(cx).listing().len() == EVERY_KIND.len()
        });

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            "genre:=\"Folk\""
        );
    }

    #[gpui::test]
    fn tab_reaches_a_window_and_wrapped_and_enter_presses_them(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _) = statistics_shown(cx, &folder);

        assert!(
            tabbed_onto(&mut driven, "statistics-window-2"),
            "tab never reached the year's window"
        );

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| root.library.read(cx).window() == Window::Year);

        assert!(
            tabbed_onto(&mut driven, "open-wrapped"),
            "tab never reached Wrapped"
        );

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| {
            let social = root.social.read(cx);

            social.wrapped.is_some() || social.reading_wrapped.is_some()
        });
    }

    #[gpui::test]
    fn a_catalog_nothing_was_heard_from_ranks_nothing(cx: &mut TestAppContext) {
        let folder = Folder::new();

        folder.tone("Slow Water.wav", 1);

        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-statistics");
        driven.settle();

        assert_eq!(driven.read(|root, cx| root.heard_rows(cx)), 0);
        assert!(driven.cx.debug_bounds("open-wrapped").is_some());

        driven.cx.simulate_keystrokes("down");

        assert_eq!(reached_at(&mut driven), None);
    }

    const SECONDS_A_DAY: u64 = 24 * 60 * 60;
    const TODAY: u64 = 20_000;

    fn a_day(days_ago: u64, plays: u64, listened: Duration) -> Day {
        Day {
            at: UNIX_EPOCH + Duration::from_secs((TODAY - days_ago) * SECONDS_A_DAY),
            plays,
            listened,
        }
    }

    fn dated_ago(ago: u64) -> Dated {
        Dated {
            ago,
            date: CivilDate::of_day((TODAY - ago) as i64),
            this_year: 2024,
        }
    }

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(TODAY * SECONDS_A_DAY + 3_600)
    }

    #[test]
    fn a_bar_is_as_tall_a_share_of_the_chart_as_its_day_is_of_the_tallest() {
        let days = [
            a_day(2, 4, Duration::from_secs(600)),
            a_day(1, 20, Duration::from_secs(2_400)),
            a_day(0, 10, Duration::from_secs(1_200)),
        ];
        let chart = Chart::in_calendar(&days, now(), &Calendar::utc(), BARS_AT_MOST);

        assert_eq!(chart.tallest, Duration::from_secs(2_400));
        assert_eq!(
            chart
                .bars
                .iter()
                .map(|drawn| drawn.share)
                .collect::<Vec<f32>>(),
            vec![0.25, 1.0, 0.5]
        );
        assert_eq!(chart.ceiling, Duration::from_secs(2_400));
    }

    #[test]
    fn a_day_is_dated_in_the_listeners_calendar_rather_than_greenwichs() {
        const TWO_HOURS_EAST: i32 = 2 * 60 * 60;

        let east = Calendar::fixed(TWO_HOURS_EAST).expect("a fixed offset is a zone");
        let today = east.day_of(now());

        let days = [
            Day {
                at: east.midnight_of(today - 1),
                plays: 1,
                listened: Duration::from_secs(60),
            },
            Day {
                at: east.midnight_of(today),
                plays: 1,
                listened: Duration::from_secs(60),
            },
        ];
        let chart = Chart::in_calendar(&days, now(), &east, BARS_AT_MOST);

        assert_eq!(
            chart
                .bars
                .iter()
                .map(|drawn| drawn.first.ago)
                .collect::<Vec<u64>>(),
            vec![1, 0]
        );
    }

    #[test]
    fn a_window_in_which_nothing_was_played_draws_every_bar_at_its_baseline() {
        let days = [a_day(1, 0, Duration::ZERO), a_day(0, 0, Duration::ZERO)];
        let chart = Chart::in_calendar(&days, now(), &Calendar::utc(), BARS_AT_MOST);

        assert_eq!(chart.tallest, Duration::ZERO);
        assert!(chart.bars.iter().all(|drawn| drawn.share == 0.0));
    }

    #[test]
    fn a_chart_of_no_days_at_all_has_no_bars_and_no_axis() {
        let chart = Chart::in_calendar(&[], now(), &Calendar::utc(), BARS_AT_MOST);

        assert!(chart.bars.is_empty());
        assert_eq!(chart.tallest, Duration::ZERO);
        assert!(chart.names_on_the_axis().is_empty());
    }

    #[test]
    fn one_day_is_one_bar_named_today() {
        let days = [a_day(0, 3, Duration::from_secs(900))];
        let chart = Chart::in_calendar(&days, now(), &Calendar::utc(), BARS_AT_MOST);

        assert_eq!(chart.bars.len(), 1);
        assert_eq!(chart.bars[0].share, 0.75);
        assert_eq!(chart.names_on_the_axis(), [Some("today".to_owned())]);
    }

    #[test]
    fn a_window_longer_than_the_chart_folds_whole_days_into_each_bar() {
        let days: Vec<Day> = (0..250)
            .map(|index| a_day(249 - index, 1, Duration::from_secs(60)))
            .collect();
        let chart = Chart::in_calendar(&days, now(), &Calendar::utc(), 120);

        assert_eq!(folded(250, 120), 3);
        assert_eq!(chart.bars.len(), 84);
        assert_eq!(chart.bars[0].plays, 3);
        assert_eq!(chart.bars[0].listened, Duration::from_secs(180));
        assert_eq!(chart.bars[0].first.ago, 249);
        assert_eq!(chart.bars[0].last.ago, 247);
        assert!(chart.says().ends_with("· 3 days to a bar"));
        assert_eq!(spanned(chart.bars[0]), "Jan 29 to Jan 31".to_owned());
        assert_eq!(
            Dated {
                ago: 300,
                date: CivilDate::of_day(TODAY as i64 - 300),
                this_year: 2024,
            }
            .named(),
            "Dec 9, 2023"
        );
    }

    #[test]
    fn a_bar_says_how_long_ago_it_was_and_what_was_played_in_it() {
        assert_eq!(
            said(Bar {
                first: dated_ago(1),
                last: dated_ago(1),
                plays: 1,
                listened: Duration::from_secs(3_600),
                share: 1.0,
            }),
            "yesterday · 1 play · 1h 0m listened"
        );
        assert_eq!(
            said(Bar {
                first: dated_ago(0),
                last: dated_ago(0),
                plays: 0,
                listened: Duration::ZERO,
                share: 0.0,
            }),
            "today · nothing played"
        );
    }

    #[test]
    fn a_reader_hears_each_bar_as_a_place_in_the_list_of_days_saying_what_was_played() {
        let _worn = crate::theme::alongside();

        spoken::listened_to(true);

        let days = [
            a_day(1, 3, Duration::from_secs(3_600)),
            a_day(0, 0, Duration::ZERO),
        ];
        let chart = Chart::in_calendar(&days, now(), &Calendar::utc(), BARS_AT_MOST);

        let list = node_of(&listed_days(&chart)).expect("a heard list is a node");
        let yesterday = node_of(&drawn_bar(0, chart.bars[0], chart.bars.len(), true))
            .expect("a heard bar is a node");
        let today = node_of(&drawn_bar(1, chart.bars[1], chart.bars.len(), false))
            .expect("a heard bar is a node");

        assert_eq!(list.role(), Role::List);
        assert_eq!(list.label(), Some("Listening by day"));
        assert_eq!(yesterday.role(), Role::ListItem);
        assert_eq!(
            yesterday.label(),
            Some("yesterday · 3 plays · 1h 0m listened")
        );
        assert_eq!(yesterday.position_in_set(), Some(0));
        assert_eq!(yesterday.size_of_set(), Some(2));
        assert_eq!(today.label(), Some("today · nothing played"));
        assert_eq!(today.position_in_set(), Some(1));
    }

    #[test]
    fn the_line_of_averages_stands_as_high_as_the_mean_of_the_bars() {
        let days = [
            a_day(1, 1, Duration::from_secs(1_000)),
            a_day(0, 1, Duration::from_secs(3_000)),
        ];
        let chart = Chart::in_calendar(&days, now(), &Calendar::utc(), BARS_AT_MOST);

        assert_eq!(chart.ceiling, Duration::from_secs(3_600));
        assert!((chart.average_share - 2_000.0 / 3_600.0).abs() < 1e-5);
        assert_eq!(chart.average, Duration::from_secs(2_000));
        assert_eq!(chart.says(), "33m on average · 50m at the peak");
        assert!(chart.is_the_peak(chart.bars[1]));
        assert!(!chart.is_the_peak(chart.bars[0]));
    }

    #[test]
    fn the_scale_stands_on_a_round_figure_whose_half_is_round_too() {
        let read = |minutes: u64| {
            let ceiling = a_round_ceiling_over(Duration::from_secs(minutes * SECONDS_A_MINUTE));

            (on_the_scale(ceiling), on_the_scale(ceiling / 2))
        };

        assert_eq!(read(22), ("30m".to_owned(), "15m".to_owned()));
        assert_eq!(read(41), ("1h".to_owned(), "30m".to_owned()));
        assert_eq!(read(400), ("8h".to_owned(), "4h".to_owned()));
        assert_eq!(read(1_441), ("40h".to_owned(), "20h".to_owned()));
        assert_eq!(a_round_ceiling_over(Duration::ZERO), Duration::ZERO);
    }

    #[test]
    fn a_long_run_names_a_few_bars_evenly_back_from_the_last() {
        let days: Vec<Day> = (0..30)
            .map(|index| a_day(29 - index, 1, Duration::from_secs(60)))
            .collect();
        let chart = Chart::in_calendar(&days, now(), &Calendar::utc(), BARS_AT_MOST);

        let named: Vec<usize> = chart
            .names_on_the_axis()
            .iter()
            .enumerate()
            .filter_map(|(at, name)| name.as_ref().map(|_| at))
            .collect();

        assert_eq!(named, [5, 11, 17, 23, 29]);
    }

    #[test]
    fn a_day_with_nothing_played_is_never_the_peak() {
        let days = [a_day(0, 0, Duration::ZERO)];
        let chart = Chart::in_calendar(&days, now(), &Calendar::utc(), BARS_AT_MOST);

        assert!(!chart.is_the_peak(chart.bars[0]));
        assert_eq!(chart.average_share, 0.0);
    }

    #[test]
    fn the_pace_is_of_every_day_the_window_spans_rather_than_those_heard() {
        assert_eq!(
            the_pace_of(Duration::from_secs(36_000), 3, 10),
            "1h 0m a day · heard on 3 of 10 days"
        );
        assert_eq!(the_pace_of(Duration::from_secs(60), 1, 0), "");
    }

    #[test]
    fn the_share_of_each_sound_adds_up_to_what_was_heard() {
        let shares = SoundShares::of(FormatShares {
            lossless_permille: 800,
            high_resolution_permille: 300,
        });

        assert!((shares.high_resolution - 0.3).abs() < 1e-5);
        assert!((shares.cd_quality - 0.5).abs() < 1e-5);
        assert!((shares.lossy - 0.2).abs() < 1e-5);
        assert_eq!(percent(shares.cd_quality), "50%");
    }

    #[test]
    fn every_column_is_a_share_of_the_tallest_and_the_tallest_is_lit() {
        let columns = columns_of(
            &[
                Duration::ZERO,
                Duration::from_secs(30),
                Duration::from_secs(60),
            ],
            hour_said,
        );

        assert_eq!(
            columns
                .iter()
                .map(|column| column.share)
                .collect::<Vec<_>>(),
            [0.0, 0.5, 1.0]
        );
        assert_eq!(
            columns.iter().map(|column| column.lit).collect::<Vec<_>>(),
            [false, false, true]
        );
        assert_eq!(columns[0].said, "00:00 · nothing heard");
        assert_eq!(columns[2].said, "02:00 · 1m listened");
        assert!(
            columns_of(&[Duration::ZERO], hour_said)
                .iter()
                .all(|column| !column.lit)
        );
    }

    #[test]
    fn a_ranked_row_names_who_made_it_where_it_knows_and_always_how_often() {
        assert_eq!(by_line(Some("Example Band"), 2), "Example Band · 2 plays");
        assert_eq!(by_line(None, 1), "1 play");
    }

    #[test]
    fn a_date_this_year_leaves_the_year_out() {
        let date = CivilDate {
            year: 2024,
            month: 11,
            day: 3,
        };

        assert_eq!(dated(date, 2024), "Nov 3");
        assert_eq!(dated(date, 2025), "Nov 3, 2024");
    }

    #[test]
    fn no_two_windows_are_named_or_read_alike() {
        let mut named: Vec<&str> = Window::ALL.into_iter().map(spelled).collect();

        let held = named.len();

        named.sort_unstable();
        named.dedup();

        assert_eq!(held, named.len(), "two windows answer to one name");

        let mut read: Vec<&str> = Window::ALL.into_iter().map(across).collect();

        read.sort_unstable();
        read.dedup();

        assert_eq!(held, read.len(), "two windows read the same way");
    }
}
