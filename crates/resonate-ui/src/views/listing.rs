use std::{
    cell::Cell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::SystemTime,
};

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, HighlightStyle, MouseButton, Pixels, Role,
    SharedString, Stateful, div, prelude::*, px, rems, rgb,
};
use resonate_core::{AlbumId, ArtistId, MediaLocation, StreamSpec, TrackId};
use resonate_engine::MediaInfo;
use resonate_library::{Codec, Direction, Lit, Track};

use crate::{
    Notice, Selection, Tone, format,
    icons::{self, Icon},
    theme,
    views::{
        browser,
        focus::Controls,
        hint::Names as _,
        kit::{self, EndsInAnEllipsis, Reading as _},
        menu::{self, Menu},
        pointed::LitUnderThePointer,
        root::RootView,
        spoken::{self, Spelt, Spoken as _, Urgency},
    },
    words,
};

pub(crate) fn keyed_by(name: &'static str, held: &impl Hash) -> ElementId {
    let mut hasher = DefaultHasher::new();

    held.hash(&mut hasher);

    ElementId::from((name, hasher.finish()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sortable {
    Number,
    Marked,
    Title,
    Artist,
    Album,
    Format,
    Length,
}

#[derive(Clone, Copy)]
pub(crate) struct Sorted {
    pub(crate) number: Sortable,
    pub(crate) by: Option<Sortable>,
    pub(crate) reading: Direction,
    pub(crate) offers: &'static [Sortable],
    pub(crate) saying: &'static str,
    pub(crate) press: fn(&mut RootView, Sortable, &mut Context<RootView>),
}

pub(crate) enum Pictured<'a> {
    Album(AlbumId),
    Track {
        album: Option<AlbumId>,
        file: &'a MediaLocation,
    },
}

impl Pictured<'_> {
    pub(crate) fn parts(&self) -> (Option<AlbumId>, Option<&MediaLocation>) {
        match self {
            Self::Album(album) => (Some(*album), None),
            Self::Track { album, file } => (*album, Some(file)),
        }
    }
}

pub(crate) struct Row {
    pub(crate) track: Option<TrackId>,
    pub(crate) favourite: bool,
    pub(crate) title: SharedString,
    pub(crate) artist: SharedString,
    pub(crate) artist_id: Option<ArtistId>,
    pub(crate) length: SharedString,
    pub(crate) album: Option<AlbumId>,
    pub(crate) album_title: SharedString,
    pub(crate) shape: Option<(Codec, StreamSpec)>,
}

pub(crate) fn scanned(track: Track, favourite: bool, album_title: SharedString) -> Row {
    Row {
        track: Some(track.id),
        favourite,
        title: SharedString::from(track.title),
        artist: SharedString::from(track.artist.unwrap_or_default()),
        artist_id: track.artist_id,
        length: SharedString::from(
            track
                .duration
                .map(|duration| format::clock(duration, track.spec.rate))
                .unwrap_or_default(),
        ),
        album: track.album_id,
        album_title,
        shape: Some((track.codec, track.spec)),
    }
}

pub(crate) fn read(info: &MediaInfo, location: &MediaLocation) -> Row {
    Row {
        track: None,
        favourite: false,
        title: SharedString::from(
            info.tags
                .title
                .clone()
                .unwrap_or_else(|| format::stem(location)),
        ),
        artist: SharedString::from(info.tags.artist.clone().unwrap_or_default()),
        artist_id: None,
        length: SharedString::from(
            info.duration
                .map(|duration| format::clock(duration, info.spec.rate))
                .unwrap_or_default(),
        ),
        album: None,
        album_title: SharedString::from(info.tags.album.clone().unwrap_or_default()),
        shape: Some((Codec::from_id(info.codec), info.spec)),
    }
}

pub(crate) fn unread(location: &MediaLocation) -> Row {
    Row {
        track: None,
        favourite: false,
        title: SharedString::from(format::stem(location)),
        artist: SharedString::new_static(""),
        artist_id: None,
        length: SharedString::new_static(""),
        album: None,
        album_title: SharedString::new_static(""),
        shape: None,
    }
}

const NOTICE_LINE: &str = "notice-line";

fn severity_word(tone: Tone) -> &'static str {
    match tone {
        Tone::Trouble => words::listing::problem(),
        Tone::Done => words::listing::done(),
        Tone::Noted => words::listing::note(),
    }
}

const fn urgency_of(tone: Tone) -> Urgency {
    match tone {
        Tone::Trouble => Urgency::Warned,
        Tone::Done | Tone::Noted => Urgency::Told,
    }
}

pub(crate) fn noticed(notice: &Notice) -> Stateful<Div> {
    let tone = notice.tone();
    let colour = match tone {
        Tone::Trouble => theme::failure(),
        Tone::Done => theme::done(),
        Tone::Noted => theme::muted(),
    };
    let word = severity_word(tone);

    div()
        .id(NOTICE_LINE)
        .told(spoken::joined([word, notice.text()]), urgency_of(tone))
        .flex_in_reading_order()
        .items_center()
        .gap_2()
        .child(kit::mode_dot(colour))
        .child(
            div()
                .text_size(px(theme::text_xs()))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::muted()))
                .child(word),
        )
        .child(
            div()
                .text_size(px(theme::text_sm()))
                .text_color(rgb(colour))
                .child(kit::paragraph(SharedString::from(notice.text().to_owned()))),
        )
}

pub(crate) fn reads(clauses: &[String]) -> Div {
    let mut row = div()
        .flex_in_reading_order()
        .flex_wrap()
        .items_center()
        .gap_1p5()
        .child(kit::eyebrow(words::listing::reads()).end_padding(rems(0.375)));

    for clause in clauses {
        row = row.child(
            div()
                .px_2()
                .py_0p5()
                .rounded_md()
                .bg(rgb(theme::raised()))
                .text_size(px(theme::text_xs()))
                .text_color(rgb(theme::text()))
                .child(SharedString::from(clause.clone())),
        );
    }

    row
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ControlsRoom {
    pub(crate) before_the_length: usize,
    pub(crate) after_the_length: usize,
}

impl ControlsRoom {
    pub(crate) const NONE: Self = Self {
        before_the_length: 0,
        after_the_length: 0,
    };

    pub(crate) const A_TRACKS: Self = Self {
        before_the_length: 1,
        after_the_length: 1,
    };

    fn widths(self) -> [Option<f32>; 2] {
        [self.before_the_length, self.after_the_length]
            .map(|controls| (controls > 0).then(|| browser::controls_width(controls)))
    }
}

pub(crate) const COLUMN_GAP: f32 = 12.0;

pub(crate) const ROW_INSET: f32 = 24.0;

pub(crate) const REACH_EDGE: f32 = 2.0;

const NAMES_AT_LEAST: f32 = 220.0;

const ALBUM_AT_LEAST: f32 = 110.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) format: bool,
    pub(crate) album: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lists {
    ManyAlbums,
    OneAlbum,
}

impl Shown {
    const EVERY_COLUMN: Self = Self {
        format: true,
        album: true,
    };

    const WITHOUT_FORMAT: Self = Self {
        format: false,
        album: true,
    };

    const NAMES_ALONE: Self = Self {
        format: false,
        album: false,
    };

    fn within(room: Pixels, lists: Lists, controls: ControlsRoom) -> Self {
        [Self::EVERY_COLUMN, Self::WITHOUT_FORMAT]
            .into_iter()
            .map(|shown| shown.of(lists))
            .find(|shown| room <= px(0.0) || shown.width(lists, controls) <= f32::from(room))
            .unwrap_or(Self::NAMES_ALONE)
    }

    const fn of(self, lists: Lists) -> Self {
        match lists {
            Lists::ManyAlbums => self,
            Lists::OneAlbum => Self {
                album: false,
                ..self
            },
        }
    }

    fn width(self, lists: Lists, controls: ControlsRoom) -> f32 {
        let scale = theme::worn().text_size.scale();
        let [before, after] = controls.widths();

        let beside_names = [
            Some(theme::row_number()),
            (lists == Lists::ManyAlbums).then(theme::row_cover),
            self.album.then_some(ALBUM_AT_LEAST * scale),
            self.format.then(theme::row_format),
            Some(theme::row_length()),
            before,
            after,
        ]
        .into_iter()
        .flatten()
        .map(|width| width + COLUMN_GAP)
        .sum::<f32>();

        NAMES_AT_LEAST * scale + COLUMN_GAP + beside_names + ROW_INSET * 2.0 + REACH_EDGE
    }
}

pub(crate) struct Fitting {
    room: Rc<Cell<Pixels>>,
    controls: Cell<ControlsRoom>,
}

impl Default for Fitting {
    fn default() -> Self {
        Self {
            room: Rc::new(Cell::new(px(0.0))),
            controls: Cell::new(ControlsRoom::A_TRACKS),
        }
    }
}

impl Fitting {
    pub(crate) fn shown(&self) -> Shown {
        self.shown_of(Lists::ManyAlbums)
    }

    pub(crate) fn shown_of(&self, lists: Lists) -> Shown {
        Shown::within(self.room.get(), lists, self.controls.get())
    }
}

pub(crate) fn heard(plays: u32, played: Option<SystemTime>, now: SystemTime) -> Div {
    heard_cell(how_often_and_how_lately(plays, played, now))
}

fn heard_cell(reading: SharedString) -> Div {
    kit::figure(reading)
        .w(px(theme::row_plays()))
        .text_color(rgb(theme::faint()))
        .truncate()
        .ends_in_an_ellipsis()
}

fn how_often_and_how_lately(
    plays: u32,
    played: Option<SystemTime>,
    now: SystemTime,
) -> SharedString {
    let counted = times(plays);
    match played.filter(|_| plays > 0) {
        None => counted,
        Some(when) => SharedString::from(format!("{counted} · {}", format::age(when, now))),
    }
}

pub(crate) fn times(plays: u32) -> SharedString {
    match plays {
        0 => SharedString::new_static(""),
        plays => SharedString::from(words::listing::plays(plays)),
    }
}

const TITLE_SHARE_OF_AN_ARTIST: f32 = 1.25;

fn title_room() -> Div {
    div()
        .flex_grow(TITLE_SHARE_OF_AN_ARTIST)
        .flex_shrink(1.0)
        .flex_basis(px(theme::row_artist() * TITLE_SHARE_OF_AN_ARTIST))
        .min_w(px(0.0))
        .overflow_hidden()
}

fn artist_room() -> Div {
    div()
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .flex_basis(px(theme::row_artist()))
        .min_w(px(0.0))
        .overflow_hidden()
}

pub(crate) const fn title_weight(playing: bool) -> FontWeight {
    if playing {
        FontWeight::BOLD
    } else {
        FontWeight::MEDIUM
    }
}

pub(crate) fn title_cell(title: SharedString, lit: Lit, playing: bool) -> Div {
    title_room()
        .flex_in_reading_order()
        .items_center()
        .child(titled(
            div().min_w(px(0.0)).truncate().ends_in_an_ellipsis(),
            title,
            lit,
            playing,
        ))
}

fn titled(cell: Div, title: SharedString, lit: Lit, playing: bool) -> Div {
    cell.text_color(rgb(theme::text()))
        .font_weight(title_weight(playing))
        .child(matched(title, lit))
}

pub(crate) struct Matched {
    text: SharedString,
    drawn: AnyElement,
}

impl IntoElement for Matched {
    type Element = AnyElement;

    fn into_element(self) -> AnyElement {
        self.drawn
    }
}

impl Spelt for Matched {
    fn spelt(&self) -> SharedString {
        self.text.clone()
    }
}

pub(crate) fn matched(text: SharedString, lit: Lit) -> Matched {
    let spelt = text.clone();

    if lit.is_empty() {
        return Matched {
            text: spelt,
            drawn: kit::paragraph(text),
        };
    }

    let struck = HighlightStyle {
        color: Some(rgb(theme::accent()).into()),
        font_weight: Some(FontWeight::MEDIUM),
        ..HighlightStyle::default()
    };

    Matched {
        text: spelt,
        drawn: kit::highlighted(text, lit.into_iter().map(|run| (run, struck))),
    }
}

pub(crate) fn matched_within(cut: kit::Cut, lit: Lit) -> Matched {
    let kept = cut.kept_bytes();
    let lit = lit
        .into_iter()
        .filter_map(|run| {
            let end = run.end.min(kept);
            (run.start < end).then_some(run.start..end)
        })
        .collect();
    let mut shown = matched(cut.drawn().clone(), lit);

    shown.text = cut.spelt();
    shown
}

pub(crate) fn artist_cell(artist: impl IntoElement) -> Div {
    artist_room()
        .flex_in_reading_order()
        .text_color(rgb(theme::muted()))
        .truncate()
        .ends_in_an_ellipsis()
        .child(artist)
}

fn album_room() -> Div {
    artist_room()
}

pub(crate) fn album_cell(album: impl IntoElement) -> Div {
    album_room()
        .flex_in_reading_order()
        .text_color(rgb(theme::muted()))
        .truncate()
        .ends_in_an_ellipsis()
        .child(album)
}

impl RootView {
    pub(crate) fn album_titled(
        &self,
        album: Option<AlbumId>,
        cx: &mut Context<RootView>,
    ) -> SharedString {
        album
            .and_then(|album| {
                self.library
                    .update(cx, |library, _| library.album_title(album))
            })
            .map(SharedString::from)
            .unwrap_or_default()
    }

    pub(crate) fn album_link(
        &self,
        name: &'static str,
        index: usize,
        album: Option<AlbumId>,
        title: SharedString,
        lit: Lit,
        cx: &mut Context<RootView>,
    ) -> Div {
        let selection = album.filter(|_| !title.is_empty()).map(Selection::Album);

        album_cell(
            self.opens(
                (name, index),
                matched(title, lit),
                words::browser::open_album_hint(),
                selection,
                cx,
            )
            .debug_selector(move || format!("{name}-{index}"))
            .flex_shrink(1.0)
            .ends_in_an_ellipsis(),
        )
    }
}

pub(crate) fn format_cell(shape: Option<(Codec, StreamSpec)>) -> Div {
    let cell = div().w(px(theme::row_format())).flex_none();
    match shape {
        Some((codec, spec)) => cell.child(kit::format_badge(codec, spec)),
        None => cell,
    }
}

pub(crate) fn length_cell(length: SharedString) -> Div {
    kit::figure(length)
        .w(px(theme::row_length()))
        .flex_none()
        .text_at_the_end()
}

pub(crate) fn number_cell(text: SharedString) -> Div {
    kit::figure(text)
        .w(px(theme::row_number()))
        .flex_none()
        .text_center()
        .text_color(rgb(theme::faint()))
}

pub(crate) fn playing_mark() -> Div {
    row_mark(Icon::Play)
}

pub(crate) fn playing_next_mark() -> Div {
    row_mark(Icon::QueueNext)
}

fn row_mark(icon: Icon) -> Div {
    div()
        .flex()
        .w(px(theme::row_number()))
        .flex_none()
        .items_center()
        .justify_center()
        .child(icons::icon(icon, theme::row_marker_icon(), theme::text()))
}

pub(crate) fn columns(
    numbered: &'static str,
    lists: Lists,
    room: ControlsRoom,
    sorted: Sorted,
    fitting: &Fitting,
    controls: &Controls,
    cx: &mut Context<RootView>,
) -> Div {
    fitting.controls.set(room);

    let shown = fitting.shown_of(lists);

    let number = heads(
        sorted.number,
        numbered,
        div()
            .w(px(theme::row_number()))
            .flex_none()
            .justify_center(),
        sorted,
        controls,
        cx,
    );
    let title = heads(
        Sortable::Title,
        words::listing::title(),
        title_room(),
        sorted,
        controls,
        cx,
    );
    let artist = heads(
        Sortable::Artist,
        words::listing::artist(),
        artist_room(),
        sorted,
        controls,
        cx,
    );
    let album = heads(
        Sortable::Album,
        words::listing::album(),
        album_room(),
        sorted,
        controls,
        cx,
    );
    let format = heads(
        Sortable::Format,
        words::listing::format(),
        div().w(px(theme::row_format())).flex_none(),
        sorted,
        controls,
        cx,
    );
    let length = heads(
        Sortable::Length,
        words::listing::length(),
        div()
            .w(px(theme::row_length()))
            .flex_none()
            .justify_at_the_end(),
        sorted,
        controls,
        cx,
    );

    let [before, after] = room.widths();

    kit::column_header()
        .relative()
        .child(kit::measures_its_width(Rc::clone(&fitting.room)))
        .child(number)
        .when(lists == Lists::ManyAlbums, |header| {
            header.child(div().w(px(theme::row_cover())).flex_none())
        })
        .child(title)
        .child(artist)
        .when(shown.album, |header| header.child(album))
        .when(shown.format, |header| header.child(format))
        .children(before.map(kept_for_controls))
        .child(length)
        .children(after.map(kept_for_controls))
}

fn kept_for_controls(width: f32) -> Div {
    div().w(px(width)).flex_none()
}

fn heads(
    column: Sortable,
    label: &'static str,
    cell: Div,
    sorted: Sorted,
    controls: &Controls,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let cell = cell.flex_in_reading_order().h_full().items_center().gap_1();

    if label.is_empty() || !sorted.offers.contains(&column) {
        return cell.child(label).into_any_element();
    }

    let offers = sorted.offers;
    let press = sorted.press;

    let held = sorted.by == Some(column);
    let mark = match sorted.reading {
        Direction::Ascending => Icon::ChevronUp,
        Direction::Descending => Icon::ChevronDown,
    };

    let mut head = cell
        .id(label)
        .debug_selector(move || key_of(column).to_owned())
        .named_as(Role::Button, label, sorted.saying)
        .cursor_pointer()
        .names(sorted.saying)
        .when_else(
            held,
            |head| head.text_color(rgb(theme::accent())),
            |head| head.lit_under_the_pointer(label, |head| head.text_color(rgb(theme::text()))),
        )
        .child(label)
        .when(held, |head| {
            head.child(icons::icon(mark, theme::column_mark(), theme::accent()))
        });

    let key = key_of(column);

    controls.captioned_by_its_name(key, &mut head);

    let handle = controls.at(key, cx);
    let head = RootView::ringed(
        &handle,
        head,
        move |this, _, cx| press(this, column, cx),
        cx,
    )
    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());

    menu::opens_a_menu(
        head,
        move |_, at, _| {
            let mut menu = Menu::at(at);

            for offered in offers {
                let by = *offered;

                menu = menu.does(Icon::Sort, sorts_by(by), move |this, _, cx| {
                    press(this, by, cx)
                });
            }

            menu
        },
        cx,
    )
    .into_any_element()
}

const fn key_of(column: Sortable) -> &'static str {
    match column {
        Sortable::Number => "sort-by-number",
        Sortable::Marked => "sort-by-marked",
        Sortable::Title => "sort-by-title",
        Sortable::Artist => "sort-by-artist",
        Sortable::Album => "sort-by-album",
        Sortable::Format => "sort-by-format",
        Sortable::Length => "sort-by-length",
    }
}

fn sorts_by(column: Sortable) -> &'static str {
    match column {
        Sortable::Number => words::listing::sort_by_number(),
        Sortable::Marked => words::listing::sort_by_marked(),
        Sortable::Title => words::listing::sort_by_title(),
        Sortable::Artist => words::listing::sort_by_artist(),
        Sortable::Album => words::listing::sort_by_album(),
        Sortable::Format => words::listing::sort_by_format(),
        Sortable::Length => words::listing::sort_by_length(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fitted_in(room: f32) -> Shown {
        Shown::within(px(room), Lists::ManyAlbums, ControlsRoom::A_TRACKS)
    }

    #[test]
    fn a_narrowing_listing_gives_up_the_format_then_the_album_before_the_names() {
        let _worn = crate::theme::alongside();

        let every = Shown::EVERY_COLUMN.width(Lists::ManyAlbums, ControlsRoom::A_TRACKS);
        let without_format = Shown::WITHOUT_FORMAT.width(Lists::ManyAlbums, ControlsRoom::A_TRACKS);

        assert_eq!(fitted_in(every), Shown::EVERY_COLUMN);
        assert_eq!(fitted_in(every - 1.0), Shown::WITHOUT_FORMAT);
        assert_eq!(fitted_in(without_format), Shown::WITHOUT_FORMAT);
        assert_eq!(fitted_in(without_format - 1.0), Shown::NAMES_ALONE);
        assert_eq!(fitted_in(1.0), Shown::NAMES_ALONE);
    }

    #[test]
    fn a_listing_not_yet_measured_draws_every_column() {
        assert_eq!(fitted_in(0.0), Shown::EVERY_COLUMN);
    }

    #[test]
    fn one_albums_songs_never_name_it_and_give_its_room_to_the_format() {
        let _worn = crate::theme::alongside();

        let within = |room: f32| Shown::within(px(room), Lists::OneAlbum, ControlsRoom::A_TRACKS);
        let too_narrow_among_many =
            Shown::EVERY_COLUMN.width(Lists::ManyAlbums, ControlsRoom::A_TRACKS) - 1.0;

        assert!([0.0, 1.0, 9_000.0].iter().all(|room| !within(*room).album));
        assert!(!fitted_in(too_narrow_among_many).format);
        assert!(within(too_narrow_among_many).format);
    }

    #[test]
    fn the_narrowest_window_draws_the_names_alone() {
        let _worn = crate::theme::alongside();

        let pane = theme::WINDOW_MIN_WIDTH - theme::sidebar_width();

        assert_eq!(fitted_in(pane), Shown::NAMES_ALONE);
    }

    #[cfg(not(target_os = "macos"))]
    mod drawn_text {
        use gpui::{Hsla, TestAppContext, TextAlign};
        use resonate_words::Language;

        use super::*;
        use crate::views::kit::drawn;

        #[gpui::test]
        fn a_hebrew_title_a_search_lit_breaks_within_its_row_its_lit_letters_struck(
            cx: &mut TestAppContext,
        ) {
            const TITLE: &str = "שירים ישנים מהלילה הארוך ביותר של השנה שעברה";

            let _worn = crate::theme::alongside();

            let found = TITLE.find("הלילה").expect("the word is there");
            let lit: Lit = std::iter::once(found..found + "הלילה".len()).collect();
            let held = lit.clone();
            let mut shaped = drawn::shaped_as_on_screen(cx);

            resonate_words::speak(Language::Hebrew);
            drawn::in_a_box(&mut shaped, px(140.0), move || {
                div()
                    .text_color(rgb(theme::text()))
                    .child(matched(SharedString::new_static(TITLE), held.clone()))
                    .into_any_element()
            });
            resonate_words::speak(Language::English);

            let drawn = drawn::last(TITLE).expect("the title was drawn");
            let struck = |at: usize| {
                drawn
                    .lines
                    .iter()
                    .find(|line| line.holds(at))
                    .and_then(|line| line.run_at(at))
                    .is_some_and(|run| {
                        run.color == Hsla::from(rgb(theme::accent()))
                            && run.font.weight == FontWeight::MEDIUM
                    })
            };

            assert!(drawn.lines.len() > 1, "{:?}", drawn.words());
            assert!(drawn.stays_within_its_box(), "{:?}", drawn.words());
            assert!(drawn.stands_as(TextAlign::Right));
            assert!(drawn.goes_down_a_line_at_a_time());
            assert!(
                drawn
                    .lines
                    .iter()
                    .all(drawn::DrawnLine::reads_from_the_right)
            );
            assert!(drawn.says(TITLE));
            assert!(
                TITLE
                    .char_indices()
                    .filter(|(_, letter)| !letter.is_whitespace())
                    .all(|(at, _)| struck(at) == lit.iter().any(|run| run.contains(&at)))
            );
        }
    }
}
