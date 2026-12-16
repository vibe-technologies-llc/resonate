use std::time::Instant;

use gpui::{
    Action, App, Context, Div, ElementId, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point,
    Role, Size, Window, anchored, deferred, div, point, prelude::*, px, rgb,
};
use resonate_core::PlaylistId;
use resonate_library::{
    AlbumOrder, ArtistOrder, Direction, PlaylistOrder, RowOrder, SortOrder, folded_letters,
};

use crate::{
    app::{
        ORDER_CONTEXT, OrderAbove, OrderBelow, OrderFirst, OrderLast, ReadTheFirstWay,
        ReadTheOtherWay, TakeTheOrder,
    },
    icons::Icon,
    motion, theme,
    views::{
        kit,
        kit::Reading as _,
        listing::{Sortable, Sorted},
        root::RootView,
        scrollbar::Scrollbars,
        sheets,
        spoken::Spoken,
        typing::jumped,
    },
    words,
};

const BELOW_ITS_CONTROL: f32 = 4.0;

const KEPT_FROM_THE_WINDOW_EDGE: f32 = 8.0;

pub(crate) trait Ordering: Copy + PartialEq + 'static {
    const EVERY: &'static [Self];

    fn icon(self) -> Icon;

    fn named(self) -> &'static str;

    fn read(self, reading: Direction) -> &'static str;
}

const fn direction_icon(reading: Direction) -> Icon {
    match reading {
        Direction::Ascending => Icon::ArrowUp,
        Direction::Descending => Icon::ArrowDown,
    }
}

pub(crate) fn shape(label: &'static str) -> Div {
    div()
        .flex_in_reading_order()
        .flex_wrap()
        .items_center()
        .gap_1p5()
        .child(kit::eyebrow(label).w(theme::width(theme::field_label())))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ordered {
    Tracks,
    Favourites,
    Albums,
    Artists,
    Playlists,
    Rows(PlaylistId),
    Queue,
    SavedSearch,
}

impl Ordered {
    fn title(self) -> &'static str {
        match self {
            Self::Tracks | Self::Favourites => words::sorting::sort_songs(),
            Self::Albums => words::sorting::sort_albums(),
            Self::Artists => words::sorting::sort_artists(),
            Self::Playlists => words::sorting::sort_playlists(),
            Self::Rows(_) => words::sorting::sort_this_playlist(),
            Self::Queue => words::sorting::sort_the_queue(),
            Self::SavedSearch => words::sorting::sort_this_search(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stepped {
    Above,
    Below,
    First,
    Last,
}

const fn stepped_to(held: usize, every: usize, step: Stepped) -> usize {
    let last = every.saturating_sub(1);

    match step {
        Stepped::Above if held == 0 => last,
        Stepped::Above => held - 1,
        Stepped::Below if held >= last => 0,
        Stepped::Below => held + 1,
        Stepped::First => 0,
        Stepped::Last => last,
    }
}

fn typed_onto(named: &[&str], held: usize, typed: &str) -> Option<usize> {
    let folded: Vec<String> = named.iter().map(|name| folded_letters(name)).collect();
    let wanted = folded_letters(typed);
    let mut letters = wanted.chars();

    let first = letters.next()?;

    match letters.all(|letter| letter == first) {
        true => jumped(&folded, held + 1, first.encode_utf8(&mut [0; 4])),
        false => jumped(&folded, held, &wanted),
    }
}

fn typed_letter(event: &KeyDownEvent) -> Option<&str> {
    let modifiers = &event.keystroke.modifiers;

    if modifiers.control || modifiers.platform || modifiers.alt {
        return None;
    }

    event
        .keystroke
        .key_char
        .as_deref()
        .filter(|key| !key.trim().is_empty() && !key.contains(char::is_control))
}

fn order_row_id(at: usize) -> ElementId {
    ("order-choice", at).into()
}

fn reading_id(at: usize) -> ElementId {
    ("order-reading", at).into()
}

fn order_stepped<A: Action, O: Ordering>(
    step: Stepped,
    held_at: usize,
    order_by: impl Fn(&mut RootView, O, &mut Context<RootView>) + 'static,
    cx: &mut Context<RootView>,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &A, window, cx| {
        let at = stepped_to(held_at, O::EVERY.len(), step);

        this.hold_the_order_at(at, window, cx);
        order_by(this, O::EVERY[at], cx);
    })
}

fn read_by_key<A: Action>(
    direction: Direction,
    read_as: impl Fn(&mut RootView, Direction, &mut Context<RootView>) + 'static,
    cx: &mut Context<RootView>,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &A, window, cx| {
        this.carry_the_ring_onto(reading_id(usize::from(direction.code())), window, cx);
        read_as(this, direction, cx);
    })
}

fn order_typed<O: Ordering>(
    held_at: usize,
    order_by: impl Fn(&mut RootView, O, &mut Context<RootView>) + 'static,
    cx: &mut Context<RootView>,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, event: &KeyDownEvent, window, cx| {
        let Some(letter) = typed_letter(event) else {
            return;
        };

        cx.stop_propagation();

        let now = Instant::now();

        if this.orders(cx).ordering_typed.ran_out_by(now) {
            this.change_the_orders(cx, |orders| orders.ordering_typed.cleared());
        }

        this.change_the_orders(cx, |orders| orders.ordering_typed.took(letter, now));

        let named: Vec<&str> = O::EVERY.iter().map(|order| order.named()).collect();
        let Some(at) = this
            .orders(cx)
            .ordering_typed
            .typed()
            .and_then(|typed| typed_onto(&named, held_at, typed))
        else {
            return;
        };

        this.hold_the_order_at(at, window, cx);
        order_by(this, O::EVERY[at], cx);
    })
}

impl RootView {
    pub(crate) fn order_a_listing(
        &mut self,
        ordered: Ordered,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.change_the_orders(cx, |orders| {
            orders.ordering = Some(ordered);
            orders.ordering_at = at + point(px(0.0), px(BELOW_ITS_CONTROL));
            orders.ordering_typed.cleared();
        });
        cx.notify();
    }

    pub(crate) fn close_the_order(&mut self, cx: &mut Context<Self>) {
        self.change_the_orders(cx, |orders| orders.ordering = None);
        cx.notify();
    }

    pub(crate) fn order_sheet(
        &self,
        ordered: Ordered,
        room: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        let choices = match ordered {
            Ordered::Tracks => self.tracks_in_order(cx),
            Ordered::Favourites => self.favourites_in_order(cx),
            Ordered::Albums => self.albums_in_order(cx),
            Ordered::Artists => self.artists_in_order(cx),
            Ordered::Playlists => self.playlists_order(cx),
            Ordered::Rows(opened) => self.rows_in_order(opened, cx),
            Ordered::Queue => self.queue_in_order(cx),
            Ordered::SavedSearch => self.search_in_order(cx),
        };
        let title = ordered.title();

        let heading = div()
            .id("order-heading")
            .headed(2, title)
            .flex_none()
            .px_2p5()
            .pt_1p5()
            .pb_1()
            .text_size(px(theme::text_xs()))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(rgb(theme::faint()))
            .child(title);
        let card = kit::floating()
            .id("order-sheet")
            .debug_selector(|| "order-sheet".into())
            .dialog(title)
            .w(theme::width(theme::order_width()))
            .max_h(room.height - px(KEPT_FROM_THE_WINDOW_EDGE * 2.0))
            .child(heading)
            .child(choices);

        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_the_order(cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_the_order(cx)),
            )
            .child(
                deferred(
                    anchored()
                        .anchor(kit::opening_corner())
                        .position(self.orders(cx).ordering_at)
                        .snap_to_window_with_margin(px(KEPT_FROM_THE_WINDOW_EDGE))
                        .child(motion::lifted_in(card, "order-sheet-arrives")),
                )
                .with_priority(1),
            )
    }

    pub(crate) fn order_choices<O: Ordering>(
        &self,
        held: O,
        reading: Direction,
        order_by: impl Fn(&mut RootView, O, &mut Context<RootView>) + Clone + 'static,
        read_as: impl Fn(&mut RootView, Direction, &mut Context<RootView>) + Clone + 'static,
        cx: &mut Context<RootView>,
    ) -> Div {
        let held_at = O::EVERY
            .iter()
            .position(|order| *order == held)
            .unwrap_or_default();

        let orders = O::EVERY.iter().copied().enumerate().fold(
            div()
                .id("order-choices")
                .named_as(
                    Role::RadioGroup,
                    words::sorting::orders_label(),
                    &words::sorting::OrdersHint {
                        order_above: key!(order_above),
                        order_below: key!(order_below),
                    }
                    .said(),
                )
                .debug_selector(|| "order-choices".to_owned())
                .flex()
                .flex_col()
                .gap_0p5()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .track_scroll(&self.scrolls(cx).ordering),
            |orders, (at, order)| {
                let chosen = order_by.clone();
                orders.child(self.in_the_pane_ring(
                    kit::checked_row(order_row_id(at), order.icon(), order.named(), order == held),
                    move |this, _, cx| chosen(this, order, cx),
                    cx,
                ))
            },
        );
        let readings = Direction::ALL.into_iter().fold(
            kit::direction_well()
                .id("order-readings")
                .named_as(
                    Role::RadioGroup,
                    words::sorting::readings_label(),
                    &words::sorting::ReadingsHint {
                        read_the_first_way: key!(read_the_first_way),
                        read_the_other_way: key!(read_the_other_way),
                    }
                    .said(),
                )
                .w_full(),
            |readings, direction| {
                let taken = read_as.clone();
                readings.child(self.in_the_pane_ring(
                    kit::direction_row(
                        reading_id(usize::from(direction.code())),
                        direction_icon(direction),
                        held.read(direction),
                        direction == reading,
                    ),
                    move |this, _, cx| taken(this, direction, cx),
                    cx,
                ))
            },
        );
        let direction_heading = div()
            .px_1p5()
            .text_size(px(theme::text_xs()))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(rgb(theme::faint()))
            .child(words::sorting::readings_label());

        div()
            .track_focus(&self.sheet_panels.holding(sheets::ORDER_PANEL, cx))
            .key_context(ORDER_CONTEXT)
            .on_action(order_stepped::<OrderAbove, O>(
                Stepped::Above,
                held_at,
                order_by.clone(),
                cx,
            ))
            .on_action(order_stepped::<OrderBelow, O>(
                Stepped::Below,
                held_at,
                order_by.clone(),
                cx,
            ))
            .on_action(order_stepped::<OrderFirst, O>(
                Stepped::First,
                held_at,
                order_by.clone(),
                cx,
            ))
            .on_action(order_stepped::<OrderLast, O>(
                Stepped::Last,
                held_at,
                order_by.clone(),
                cx,
            ))
            .on_action(read_by_key::<ReadTheFirstWay>(
                Direction::Ascending,
                read_as.clone(),
                cx,
            ))
            .on_action(read_by_key::<ReadTheOtherWay>(
                Direction::Descending,
                read_as,
                cx,
            ))
            .on_action(cx.listener(|this, _: &TakeTheOrder, _, cx| this.close_the_order(cx)))
            .on_key_down(order_typed(held_at, order_by, cx))
            .flex()
            .flex_col()
            .gap_1p5()
            .min_h(px(0.0))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .min_h(px(0.0))
                    .child(orders)
                    .child(
                        Scrollbars::of(cx)
                            .vertical("order-scrollbar", self.scrolls(cx).ordering.clone()),
                    ),
            )
            .child(kit::rule().mx_2())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap_1()
                    .px_1()
                    .pb_1()
                    .child(direction_heading)
                    .child(readings),
            )
    }

    fn hold_the_order_at(&self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.scrolls(cx).ordering.scroll_to_item(at);
        self.carry_the_ring_onto(order_row_id(at), window, cx);
    }

    fn carry_the_ring_onto(&self, onto: ElementId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.sheet_panels.handle(sheets::ORDER_PANEL) else {
            return;
        };

        if panel.is_focused(window) {
            return;
        }

        if let Some(control) = self.controls.handle(&onto.to_string()) {
            window.focus(&control, cx);
        }
    }
}

impl Ordering for PlaylistOrder {
    const EVERY: &'static [Self] = &Self::ALL;

    fn icon(self) -> Icon {
        match self {
            Self::Name => Icon::Alphabet,
            Self::Created => Icon::Clock,
            Self::Modified => Icon::Rename,
            Self::Played => Icon::History,
            Self::Plays => Icon::Statistics,
            Self::PlaysThisMonth => Icon::Trending,
        }
    }

    fn named(self) -> &'static str {
        match self {
            Self::Name => words::sorting::playlist_name(),
            Self::Created => words::sorting::playlist_newest(),
            Self::Modified => words::sorting::playlist_last_changed(),
            Self::Played => words::sorting::playlist_last_played(),
            Self::Plays => words::sorting::playlist_most_played(),
            Self::PlaysThisMonth => words::sorting::playlist_most_played_this_month(),
        }
    }

    fn read(self, reading: Direction) -> &'static str {
        match (self, reading) {
            (Self::PlaysThisMonth, Direction::Descending) => {
                words::sorting::playlist_most_played_first()
            }

            (Self::PlaysThisMonth, Direction::Ascending) => {
                words::sorting::playlist_least_played_first()
            }

            (Self::Name, Direction::Ascending) => words::sorting::playlist_a_to_z(),
            (Self::Name, Direction::Descending) => words::sorting::playlist_z_to_a(),

            (Self::Created | Self::Modified, Direction::Descending) => {
                words::sorting::playlist_newest_first()
            }

            (Self::Created | Self::Modified, Direction::Ascending) => {
                words::sorting::playlist_oldest_first()
            }

            (Self::Played, Direction::Descending) => words::sorting::playlist_most_recent_first(),
            (Self::Played, Direction::Ascending) => words::sorting::playlist_longest_ago_first(),
            (Self::Plays, Direction::Descending) => words::sorting::playlist_most_played_first(),
            (Self::Plays, Direction::Ascending) => words::sorting::playlist_least_played_first(),
        }
    }
}

impl Ordering for RowOrder {
    const EVERY: &'static [Self] = &Self::ALL;

    fn icon(self) -> Icon {
        match self {
            Self::Album => Icon::Albums,
            Self::Artist => Icon::Artists,
            Self::Title => Icon::Alphabet,
            Self::Length => Icon::Timer,
            Self::File => Icon::Folder,
        }
    }

    fn named(self) -> &'static str {
        match self {
            Self::Album => words::sorting::row_album_order(),
            Self::Artist => words::sorting::row_artist(),
            Self::Title => words::sorting::row_title(),
            Self::Length => words::sorting::row_length(),
            Self::File => words::sorting::row_file_name(),
        }
    }

    fn read(self, reading: Direction) -> &'static str {
        match (self, reading) {
            (Self::Album, Direction::Ascending) => words::sorting::row_first_album_first(),
            (Self::Album, Direction::Descending) => words::sorting::row_last_album_first(),

            (Self::Artist | Self::Title | Self::File, Direction::Ascending) => {
                words::sorting::row_a_to_z()
            }

            (Self::Artist | Self::Title | Self::File, Direction::Descending) => {
                words::sorting::row_z_to_a()
            }

            (Self::Length, Direction::Ascending) => words::sorting::row_shortest_first(),
            (Self::Length, Direction::Descending) => words::sorting::row_longest_first(),
        }
    }
}

impl Ordering for SortOrder {
    const EVERY: &'static [Self] = &Self::ALL;

    fn icon(self) -> Icon {
        match self {
            Self::Relevance | Self::Later(_) => Icon::Search,
            Self::AlbumThenTrack => Icon::Albums,
            Self::Album => Icon::Disc,
            Self::Title => Icon::Alphabet,
            Self::Artist => Icon::Artists,
            Self::DateAdded => Icon::Clock,
            Self::Duration => Icon::Timer,
            Self::Format => Icon::Inspector,
            Self::Plays => Icon::Statistics,
            Self::Played => Icon::History,
            Self::Favourited => Icon::Favourite,
            Self::PlaysThisMonth => Icon::Trending,
            Self::InTune => Icon::Analysis,
        }
    }

    fn named(self) -> &'static str {
        match self {
            Self::Relevance | Self::Later(_) => words::sorting::song_best_match(),
            Self::AlbumThenTrack => words::sorting::song_album_order(),
            Self::Album => words::sorting::song_album(),
            Self::Title => words::sorting::song_title(),
            Self::Artist => words::sorting::song_artist(),
            Self::DateAdded => words::sorting::song_added(),
            Self::Duration => words::sorting::song_length(),
            Self::Format => words::sorting::song_format(),
            Self::Plays => words::sorting::song_most_played(),
            Self::Played => words::sorting::song_last_played(),
            Self::Favourited => words::sorting::song_favourited(),
            Self::PlaysThisMonth => words::sorting::song_most_played_this_month(),
            Self::InTune => words::sorting::song_in_tune(),
        }
    }

    fn read(self, reading: Direction) -> &'static str {
        match (self, reading) {
            (Self::Relevance | Self::Later(_), Direction::Ascending) => {
                words::sorting::song_best_first()
            }

            (Self::Relevance | Self::Later(_), Direction::Descending) => {
                words::sorting::song_worst_first()
            }

            (Self::InTune, Direction::Ascending) => words::sorting::song_nearest_first(),
            (Self::InTune, Direction::Descending) => words::sorting::song_farthest_first(),

            (Self::PlaysThisMonth, Direction::Descending) => {
                words::sorting::song_most_played_first()
            }

            (Self::PlaysThisMonth, Direction::Ascending) => {
                words::sorting::song_least_played_first()
            }

            (Self::AlbumThenTrack, Direction::Ascending) => {
                words::sorting::song_first_album_first()
            }

            (Self::AlbumThenTrack, Direction::Descending) => {
                words::sorting::song_last_album_first()
            }

            (Self::Title | Self::Artist | Self::Album, Direction::Ascending) => {
                words::sorting::song_a_to_z()
            }

            (Self::Title | Self::Artist | Self::Album, Direction::Descending) => {
                words::sorting::song_z_to_a()
            }

            (Self::DateAdded, Direction::Descending) => words::sorting::song_newest_first(),
            (Self::DateAdded, Direction::Ascending) => words::sorting::song_oldest_first(),
            (Self::Duration, Direction::Ascending) => words::sorting::song_shortest_first(),
            (Self::Duration, Direction::Descending) => words::sorting::song_longest_first(),
            (Self::Format, Direction::Descending) => words::sorting::song_best_quality_first(),
            (Self::Format, Direction::Ascending) => words::sorting::song_lossy_first(),
            (Self::Plays, Direction::Descending) => words::sorting::song_most_played_first(),
            (Self::Plays, Direction::Ascending) => words::sorting::song_least_played_first(),
            (Self::Played, Direction::Descending) => words::sorting::song_most_recent_first(),
            (Self::Played, Direction::Ascending) => words::sorting::song_longest_ago_first(),

            (Self::Favourited, Direction::Descending) => {
                words::sorting::song_just_favourited_first()
            }

            (Self::Favourited, Direction::Ascending) => {
                words::sorting::song_favourited_longest_ago_first()
            }
        }
    }
}

impl Ordering for AlbumOrder {
    const EVERY: &'static [Self] = &Self::ALL;

    fn icon(self) -> Icon {
        match self {
            Self::Relevance => Icon::Search,
            Self::Title => Icon::Alphabet,
            Self::Artist => Icon::Artists,
            Self::Year => Icon::Calendar,
            Self::Tracks => Icon::Tracks,
            Self::Added => Icon::Clock,
            Self::Favourited => Icon::Favourite,
        }
    }

    fn named(self) -> &'static str {
        match self {
            Self::Relevance => words::sorting::album_best_match(),
            Self::Title => words::sorting::album_title(),
            Self::Artist => words::sorting::album_artist(),
            Self::Year => words::sorting::album_year(),
            Self::Tracks => words::sorting::album_tracks(),
            Self::Added => words::sorting::album_added(),
            Self::Favourited => words::sorting::album_favourited(),
        }
    }

    fn read(self, reading: Direction) -> &'static str {
        match (self, reading) {
            (Self::Relevance, Direction::Ascending) => words::sorting::album_best_first(),
            (Self::Relevance, Direction::Descending) => words::sorting::album_worst_first(),
            (Self::Title | Self::Artist, Direction::Ascending) => words::sorting::album_a_to_z(),
            (Self::Title | Self::Artist, Direction::Descending) => words::sorting::album_z_to_a(),
            (Self::Year, Direction::Descending) => words::sorting::album_newest_first(),
            (Self::Year, Direction::Ascending) => words::sorting::album_oldest_first(),
            (Self::Tracks, Direction::Descending) => words::sorting::album_longest_first(),
            (Self::Tracks, Direction::Ascending) => words::sorting::album_shortest_first(),
            (Self::Added, Direction::Descending) => words::sorting::album_newest_first(),
            (Self::Added, Direction::Ascending) => words::sorting::album_oldest_first(),

            (Self::Favourited, Direction::Descending) => {
                words::sorting::album_just_favourited_first()
            }

            (Self::Favourited, Direction::Ascending) => {
                words::sorting::album_favourited_longest_ago_first()
            }
        }
    }
}

impl Ordering for ArtistOrder {
    const EVERY: &'static [Self] = &Self::ALL;

    fn icon(self) -> Icon {
        match self {
            Self::Relevance => Icon::Search,
            Self::Name => Icon::Alphabet,
            Self::Albums => Icon::Albums,
            Self::Tracks => Icon::Tracks,
            Self::Favourited => Icon::Favourite,
        }
    }

    fn named(self) -> &'static str {
        match self {
            Self::Relevance => words::sorting::artist_best_match(),
            Self::Name => words::sorting::artist_name(),
            Self::Albums => words::sorting::artist_albums(),
            Self::Tracks => words::sorting::artist_tracks(),
            Self::Favourited => words::sorting::artist_favourited(),
        }
    }

    fn read(self, reading: Direction) -> &'static str {
        match (self, reading) {
            (Self::Relevance, Direction::Ascending) => words::sorting::artist_best_first(),
            (Self::Relevance, Direction::Descending) => words::sorting::artist_worst_first(),
            (Self::Name, Direction::Ascending) => words::sorting::artist_a_to_z(),
            (Self::Name, Direction::Descending) => words::sorting::artist_z_to_a(),

            (Self::Albums | Self::Tracks, Direction::Descending) => {
                words::sorting::artist_most_first()
            }

            (Self::Albums | Self::Tracks, Direction::Ascending) => {
                words::sorting::artist_fewest_first()
            }

            (Self::Favourited, Direction::Descending) => {
                words::sorting::artist_just_favourited_first()
            }

            (Self::Favourited, Direction::Ascending) => {
                words::sorting::artist_favourited_longest_ago_first()
            }
        }
    }
}

const TRACK_COLUMNS: &[Sortable] = &[
    Sortable::Number,
    Sortable::Title,
    Sortable::Artist,
    Sortable::Album,
    Sortable::Format,
    Sortable::Length,
];

const FAVOURITE_COLUMNS: &[Sortable] = &[
    Sortable::Marked,
    Sortable::Title,
    Sortable::Artist,
    Sortable::Album,
    Sortable::Format,
    Sortable::Length,
];

const ROW_COLUMNS: &[Sortable] = &[
    Sortable::Number,
    Sortable::Title,
    Sortable::Artist,
    Sortable::Length,
];

const fn track_order(column: Sortable) -> SortOrder {
    match column {
        Sortable::Number => SortOrder::AlbumThenTrack,
        Sortable::Album => SortOrder::Album,
        Sortable::Marked => SortOrder::Favourited,
        Sortable::Title => SortOrder::Title,
        Sortable::Artist => SortOrder::Artist,
        Sortable::Format => SortOrder::Format,
        Sortable::Length => SortOrder::Duration,
    }
}

const fn row_order(column: Sortable) -> RowOrder {
    match column {
        Sortable::Number | Sortable::Marked | Sortable::Album | Sortable::Format => RowOrder::Album,
        Sortable::Title => RowOrder::Title,
        Sortable::Artist => RowOrder::Artist,
        Sortable::Length => RowOrder::Length,
    }
}

const fn track_column(sort: SortOrder) -> Option<Sortable> {
    match sort {
        SortOrder::Relevance
        | SortOrder::DateAdded
        | SortOrder::Played
        | SortOrder::Plays
        | SortOrder::Favourited
        | SortOrder::PlaysThisMonth
        | SortOrder::InTune
        | SortOrder::Later(_) => None,
        SortOrder::AlbumThenTrack => Some(Sortable::Number),
        SortOrder::Album => Some(Sortable::Album),
        SortOrder::Title => Some(Sortable::Title),
        SortOrder::Artist => Some(Sortable::Artist),
        SortOrder::Duration => Some(Sortable::Length),
        SortOrder::Format => Some(Sortable::Format),
    }
}

const fn favourite_column(sort: SortOrder) -> Option<Sortable> {
    match sort {
        SortOrder::Favourited => Some(Sortable::Marked),
        SortOrder::Title => Some(Sortable::Title),
        SortOrder::Artist => Some(Sortable::Artist),
        SortOrder::Album => Some(Sortable::Album),
        SortOrder::Duration => Some(Sortable::Length),
        SortOrder::Format => Some(Sortable::Format),
        SortOrder::Relevance
        | SortOrder::AlbumThenTrack
        | SortOrder::Plays
        | SortOrder::DateAdded
        | SortOrder::Played
        | SortOrder::PlaysThisMonth
        | SortOrder::InTune
        | SortOrder::Later(_) => None,
    }
}

const fn row_column(order: RowOrder) -> Option<Sortable> {
    match order {
        RowOrder::Album => Some(Sortable::Number),
        RowOrder::Artist => Some(Sortable::Artist),
        RowOrder::Title => Some(Sortable::Title),
        RowOrder::Length => Some(Sortable::Length),
        RowOrder::File => None,
    }
}

pub(crate) fn unsorted() -> Sorted {
    Sorted {
        number: Sortable::Number,
        by: None,
        reading: Direction::Ascending,
        offers: &[],
        saying: words::sorting::column_hint(),
        press: |_, _, _| {},
    }
}

pub(crate) fn tracks_sorted(this: &RootView, cx: &Context<RootView>) -> Sorted {
    let sorting = this.library.read(cx).sorting();

    Sorted {
        number: Sortable::Number,
        by: track_column(sorting.tracks),
        reading: sorting.tracks_read,
        offers: TRACK_COLUMNS,
        saying: words::sorting::column_hint(),
        press: |this, column, cx| {
            let wanted = track_order(column);

            this.library.update(cx, |library, cx| {
                if library.sorting().tracks == wanted {
                    library.read_tracks(library.sorting().tracks_read.flipped(), cx);
                } else {
                    library.order_tracks(wanted, cx);
                }
            });
        },
    }
}

pub(crate) fn favourites_sorted(this: &RootView, cx: &Context<RootView>) -> Sorted {
    let sorting = this.library.read(cx).sorting();

    Sorted {
        number: Sortable::Marked,
        by: favourite_column(sorting.favourites),
        reading: sorting.favourites_read,
        offers: FAVOURITE_COLUMNS,
        saying: words::sorting::column_hint(),
        press: |this, column, cx| {
            let wanted = track_order(column);

            this.library.update(cx, |library, cx| {
                if library.sorting().favourites == wanted {
                    library.read_favourites(library.sorting().favourites_read.flipped(), cx);
                } else {
                    library.order_favourites(wanted, cx);
                }
            });
        },
    }
}

pub(crate) fn playlist_sorted(this: &RootView, cx: &App) -> Sorted {
    Sorted {
        number: Sortable::Number,
        by: row_column(this.orders(cx).row_order),
        reading: this.orders(cx).row_reading,
        offers: ROW_COLUMNS,
        saying: words::sorting::column_hint(),
        press: |this, column, cx| {
            let Some(opened) = this.library.read(cx).opened() else {
                return;
            };
            let wanted = row_order(column);
            let reading = if this.orders(cx).row_order == wanted {
                this.orders(cx).row_reading.flipped()
            } else {
                Direction::Ascending
            };

            this.put_in_order(opened, wanted, reading, cx);
        },
    }
}

pub(crate) fn queue_sorted(this: &RootView, cx: &App) -> Sorted {
    let (order, reading) = this.queue.read(cx).order();
    Sorted {
        number: Sortable::Number,
        by: row_column(order),
        reading,
        offers: ROW_COLUMNS,
        saying: words::sorting::column_hint(),
        press: |this, column, cx| {
            let wanted = row_order(column);
            let (order, reading) = this.queue.read(cx).order();

            let reading = if order == wanted {
                reading.flipped()
            } else {
                Direction::Ascending
            };

            this.put_the_queue_in_order(wanted, reading, cx);
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_reading_is_named<O: Ordering>(kind: &str) {
        for order in O::EVERY {
            for reading in Direction::ALL {
                assert!(
                    !order.read(reading).is_empty(),
                    "{kind} names {} read {reading:?} nothing",
                    order.named()
                );
            }
        }

        for order in O::EVERY {
            let up = order.read(Direction::Ascending);
            let down = order.read(Direction::Descending);

            assert_ne!(
                up,
                down,
                "{kind} reads {} the same way round either way",
                order.named()
            );
        }
    }

    const ORDERS: [&str; 5] = ["Best match", "Title", "Artist", "Added", "Album order"];

    #[test]
    fn the_arrows_walk_the_orders_round_and_home_and_end_land_on_either_end() {
        assert_eq!(stepped_to(2, 5, Stepped::Above), 1);
        assert_eq!(stepped_to(2, 5, Stepped::Below), 3);
        assert_eq!(stepped_to(0, 5, Stepped::Above), 4);
        assert_eq!(stepped_to(4, 5, Stepped::Below), 0);
        assert_eq!(stepped_to(3, 5, Stepped::First), 0);
        assert_eq!(stepped_to(1, 5, Stepped::Last), 4);
    }

    #[test]
    fn a_letter_typed_again_walks_on_through_the_orders_it_begins() {
        assert_eq!(typed_onto(&ORDERS, 0, "a"), Some(2));
        assert_eq!(typed_onto(&ORDERS, 2, "aa"), Some(3));
        assert_eq!(typed_onto(&ORDERS, 3, "aaa"), Some(4));
        assert_eq!(typed_onto(&ORDERS, 4, "aaaa"), Some(2));
    }

    #[test]
    fn letters_typed_together_hold_the_order_they_already_name() {
        assert_eq!(typed_onto(&ORDERS, 2, "ar"), Some(2));
        assert_eq!(typed_onto(&ORDERS, 0, "AD"), Some(3));
        assert_eq!(typed_onto(&ORDERS, 0, "al"), Some(4));
    }

    #[test]
    fn letters_no_order_holds_leave_the_order_where_it_is() {
        assert_eq!(typed_onto(&ORDERS, 1, "zq"), None);
        assert_eq!(typed_onto(&ORDERS, 1, ""), None);
    }

    #[test]
    fn every_column_the_favourites_offer_is_held_by_the_order_it_puts_the_rows_in() {
        for column in FAVOURITE_COLUMNS {
            assert_eq!(favourite_column(track_order(*column)), Some(*column));
        }
    }

    #[test]
    fn favourites_open_in_the_order_they_were_marked_newest_first() {
        let sorting = crate::models::Sorting::default();

        assert_eq!(sorting.favourites, SortOrder::Favourited);
        assert_eq!(sorting.favourites_read, Direction::Descending);
        assert_eq!(favourite_column(sorting.favourites), Some(Sortable::Marked));
    }

    #[test]
    fn every_order_a_pane_offers_reads_differently_each_way_round() {
        every_reading_is_named::<PlaylistOrder>("a playlist listing");
        every_reading_is_named::<RowOrder>("a playlist's rows");
        every_reading_is_named::<SortOrder>("the tracks pane");
        every_reading_is_named::<AlbumOrder>("the albums pane");
        every_reading_is_named::<ArtistOrder>("the artists pane");
    }

    #[test]
    fn no_two_orders_in_one_pane_are_named_alike() {
        fn all_apart<O: Ordering>(kind: &str) {
            let mut named: Vec<&'static str> = O::EVERY.iter().map(|order| order.named()).collect();

            let offered = named.len();

            named.sort_unstable();
            named.dedup();

            assert_eq!(named.len(), offered, "{kind} names two orders alike");
        }

        all_apart::<PlaylistOrder>("a playlist listing");
        all_apart::<RowOrder>("a playlist's rows");
        all_apart::<SortOrder>("the tracks pane");
        all_apart::<AlbumOrder>("the albums pane");
        all_apart::<ArtistOrder>("the artists pane");
    }

    #[test]
    fn no_two_orders_in_one_pane_share_an_icon() {
        fn all_distinct<O: Ordering>(kind: &str) {
            let mut seen = ahash::AHashSet::new();

            for order in O::EVERY {
                assert!(
                    seen.insert(order.icon()),
                    "{kind} gives {} an icon already worn by another order",
                    order.named()
                );
            }
        }

        all_distinct::<PlaylistOrder>("a playlist listing");
        all_distinct::<RowOrder>("a playlist's rows");
        all_distinct::<SortOrder>("the tracks pane");
        all_distinct::<AlbumOrder>("the albums pane");
        all_distinct::<ArtistOrder>("the artists pane");
    }
}
