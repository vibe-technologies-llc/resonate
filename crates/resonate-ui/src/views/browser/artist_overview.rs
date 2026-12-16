use std::{sync::Arc, time::Duration};

use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, SharedString, Stateful, div,
    prelude::*, px, rgb,
};
use resonate_core::ArtistId;
use resonate_engine::Placement;
use resonate_library::{Album, AlbumNotHeld, ArtistDetail, ArtistTopTrack, ArtistTotals, Favoured};

use super::{
    Plays,
    albums::Caption,
    heading::{ArtistShows, year_of},
    record::{Fact, fact_row, genre_names, service_link, service_names},
    rows::trailing_controls,
};
use crate::{
    Selection, format,
    held::Rows,
    theme,
    views::{
        kit::{self, EndsInAnEllipsis, Reading as _, Tone},
        listing::{self, Pictured},
        menu,
        playlists::ROW_GROUP,
        root::RootView,
        scrollbar::{SHELF_INSET, Scrollbars},
        spoken::{self, Spoken},
    },
    words,
};

const TOP_TRACKS_COLLAPSED: usize = 5;

const TOP_TRACKS_EXPANDED: usize = 10;

const OVERVIEW_FOUND_SONGS: usize = 5;

const OVERVIEW_DISCOGRAPHY_AT_MOST: usize = 16;

const PLAY_BAR_WIDTH: f32 = 72.0;

const PLAY_BAR_HEIGHT: f32 = 4.0;

const SIMILAR_ARTIST_SIDE: f32 = 104.0;

const ABOUT_SIDE_BY_SIDE: f32 = 680.0;

const ABOUT_CARD_GAP: f32 = 16.0;

const ABOUT_CARD_PADDING: f32 = 20.0;

const LISTENING_CARD_WIDTH: f32 = 320.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DiscographyFilter {
    #[default]
    All,
    Albums,
    SinglesAndEps,
    Compilations,
    AppearsOn,
    NotHeld,
}

impl DiscographyFilter {
    pub(super) const ALL: [Self; 6] = [
        Self::All,
        Self::Albums,
        Self::SinglesAndEps,
        Self::Compilations,
        Self::AppearsOn,
        Self::NotHeld,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => words::browser::all_releases(),
            Self::Albums => words::browser::albums(),
            Self::SinglesAndEps => words::browser::singles_and_eps(),
            Self::Compilations => words::browser::compilations(),
            Self::AppearsOn => words::browser::appears_on(),
            Self::NotHeld => words::browser::not_in_library(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReleaseBucket {
    Album,
    SingleOrEp,
    Compilation,
    AppearsOn,
}

pub(super) fn bucket_of_held(album: &Album, artist: ArtistId) -> ReleaseBucket {
    if album.artist_id != Some(artist) {
        return ReleaseBucket::AppearsOn;
    }
    bucket_of_kind(album.kind.as_deref())
}

fn bucket_of_kind(kind: Option<&str>) -> ReleaseBucket {
    match kind.map(str::to_ascii_lowercase).as_deref() {
        Some("single" | "ep") => ReleaseBucket::SingleOrEp,

        Some("compilation" | "live" | "remix" | "soundtrack" | "dj-mix" | "mixtape/street") => {
            ReleaseBucket::Compilation
        }

        _ => ReleaseBucket::Album,
    }
}

pub(super) fn matches_filter(album: &Album, artist: ArtistId, filter: DiscographyFilter) -> bool {
    match filter {
        DiscographyFilter::All => true,
        DiscographyFilter::Albums => bucket_of_held(album, artist) == ReleaseBucket::Album,

        DiscographyFilter::SinglesAndEps => {
            bucket_of_held(album, artist) == ReleaseBucket::SingleOrEp
        }

        DiscographyFilter::Compilations => {
            bucket_of_held(album, artist) == ReleaseBucket::Compilation
        }

        DiscographyFilter::AppearsOn => bucket_of_held(album, artist) == ReleaseBucket::AppearsOn,
        DiscographyFilter::NotHeld => false,
    }
}

pub(super) fn unheld_matches_filter(album: &AlbumNotHeld, filter: DiscographyFilter) -> bool {
    match filter {
        DiscographyFilter::All | DiscographyFilter::NotHeld => true,

        DiscographyFilter::Albums => {
            bucket_of_kind(album.release.kind.as_deref()) == ReleaseBucket::Album
        }

        DiscographyFilter::SinglesAndEps => {
            bucket_of_kind(album.release.kind.as_deref()) == ReleaseBucket::SingleOrEp
        }

        DiscographyFilter::Compilations => {
            bucket_of_kind(album.release.kind.as_deref()) == ReleaseBucket::Compilation
        }

        DiscographyFilter::AppearsOn => false,
    }
}

pub(super) fn filter_count(
    records: &[Album],
    not_held: &[AlbumNotHeld],
    artist: ArtistId,
    filter: DiscographyFilter,
) -> usize {
    match filter {
        DiscographyFilter::All => records.len() + not_held.len(),
        DiscographyFilter::NotHeld => not_held.len(),

        filter => {
            records
                .iter()
                .filter(|album| matches_filter(album, artist, filter))
                .count()
                + not_held
                    .iter()
                    .filter(|album| unheld_matches_filter(album, filter))
                    .count()
        }
    }
}

impl RootView {
    pub(super) fn discography_filter_bar(
        &self,
        id_prefix: &'static str,
        artist: ArtistId,
        records: &[Album],
        not_held: &[AlbumNotHeld],
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let active = self.shows.discography;
        let categories: Vec<(DiscographyFilter, usize)> = DiscographyFilter::ALL
            .into_iter()
            .filter_map(|filter| {
                let count = filter_count(records, not_held, artist, filter);
                (count > 0).then_some((filter, count))
            })
            .collect();

        if categories.len() <= 2 {
            return None;
        }

        let mut bar = kit::segmented();

        for (filter, count) in categories {
            bar = bar.child(
                self.in_the_pane_ring(
                    kit::segment(
                        ElementId::NamedInteger(id_prefix.into(), filter as u64),
                        filter.label(),
                        active == filter,
                    )
                    .gap_1p5()
                    .child(kit::figure(format::count(count)).text_color(rgb(theme::faint()))),
                    move |this, _, cx| {
                        this.shows.discography = filter;
                        cx.notify();
                    },
                    cx,
                ),
            );
        }

        Some(bar)
    }

    pub(super) fn artist_overview(
        &mut self,
        artist: ArtistId,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let around = self.around_the_rows(cx);
        let detail = around.artist.clone();
        let records = Arc::clone(&around.records);
        let top_tracks = Arc::clone(&around.top_tracks);
        let similar = Arc::clone(&around.similar);
        let totals = around.totals;
        let not_held = self.library.read(cx).albums_not_held();
        let found_songs = self.library.read(cx).found();
        let biography = detail.as_ref().and_then(|detail| {
            self.library.update(cx, |library, cx| {
                library.artist_biography(artist, &detail.links, cx)
            })
        });

        let mut body = div()
            .id(("artist-overview", artist.get() as usize))
            .debug_selector(|| "artist-overview".to_owned())
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scrolls(cx).artist_overview);

        let mut column = div().flex().flex_col().gap_6().pt_4().pb_8();

        if !top_tracks.is_empty() {
            column =
                column.child(self.artist_most_listened(&top_tracks, totals.tracks as usize, cx));
        } else if !found_songs.is_empty() {
            column = column.child(self.artist_unheld_songs_preview(&found_songs, cx));
        }

        if !records.is_empty() || !not_held.is_empty() {
            column = column.child(self.artist_discography_preview(artist, &records, &not_held, cx));
        }

        if !similar.is_empty() {
            column = column.child(self.artist_similar_shelf(&similar, cx));
        }

        if let Some(about) = self.artist_about_section(detail.as_ref(), biography, totals, cx) {
            column = column.child(about);
        }

        body = body.child(column);
        body
    }

    fn artist_most_listened(
        &self,
        top_tracks: &[ArtistTopTrack],
        total_tracks: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let has_plays = top_tracks.iter().any(|item| item.track.plays > 0);
        let max_plays = top_tracks
            .iter()
            .map(|item| item.track.plays)
            .max()
            .unwrap_or(0);
        let expanded = self.shows.artist_top_expanded;
        let limit = if expanded {
            TOP_TRACKS_EXPANDED
        } else {
            TOP_TRACKS_COLLAPSED
        };
        let shown: Vec<&ArtistTopTrack> = top_tracks.iter().take(limit).collect();
        let playing = self.playing_now(cx).track;
        let tracks_rows = Rows::from(
            top_tracks
                .iter()
                .map(|item| item.track.clone())
                .collect::<Vec<_>>(),
        );
        let fitted = self.rooms.columns_fit.shown();

        let title = if has_plays {
            words::browser::most_listened()
        } else {
            words::browser::top_tracks()
        };
        let note = has_plays.then_some(words::browser::sorted_by_plays());

        let see_all = (total_tracks > shown.len()).then(|| {
            self.in_the_pane_ring(
                kit::button(
                    "artist-see-all-tracks",
                    None,
                    words::browser::see_all_tracks(total_tracks),
                    words::browser::see_all_tracks_hint(),
                    Tone::Ghost,
                ),
                |this, _, cx| this.show_of_the_artist(ArtistShows::Tracks, cx),
                cx,
            )
        });

        let mut list = div().flex().flex_col().px_2().gap_0p5();

        for (index, item) in shown.iter().enumerate() {
            let track = &item.track;
            let id = track.id;
            let is_playing = playing == Some(id);

            let favourite = self
                .library
                .read(cx)
                .favours(Favoured::Track(id), track.favourite.is_some());
            let menued_row = menu::lit_by_its_menu(("artist-top-track", id.get()), cx);
            let played_rows = tracks_rows.clone();
            let menu_rows = tracks_rows.clone();
            let play_share = if max_plays > 0 {
                (track.plays as f32 / max_plays as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };

            let row_el =
                div()
                    .flex_in_reading_order()
                    .w_full()
                    .items_center()
                    .gap(px(listing::COLUMN_GAP))
                    .px_4()
                    .h(px(theme::tall_row_height()))
                    .rounded_md()
                    .text_size(px(theme::text_sm()))
                    .when(is_playing, |row| row.bg(kit::chosen_wash()))
                    .id(("artist-top-track", id.get()))
                    .debug_selector(move || format!("artist-top-track-{index}"))
                    .listed_as(|| spoken::song(&track.title, track.artist.as_deref()))
                    .group(ROW_GROUP)
                    .cursor_pointer()
                    .hover(|entry| entry.bg(rgb(theme::hover())))
                    .child(if is_playing {
                        listing::playing_mark()
                    } else {
                        listing::number_cell(SharedString::from((index + 1).to_string()))
                    })
                    .child(self.cover(
                        Pictured::Track {
                            album: track.album_id,
                            file: &track.location,
                        },
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(theme::text_sm()))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(if is_playing {
                                        theme::accent()
                                    } else {
                                        theme::text()
                                    }))
                                    .truncate()
                                    .ends_in_an_ellipsis()
                                    .child(SharedString::from(track.title.clone())),
                            )
                            .when_some(item.album_title.clone(), |col, album_title| {
                                col.child(
                                    div()
                                        .flex_in_reading_order()
                                        .min_w(px(0.0))
                                        .text_size(px(theme::text_xs()))
                                        .text_color(rgb(theme::muted()))
                                        .child(self.opens(
                                            ("artist-top-album", id.get()),
                                            SharedString::from(album_title),
                                            words::browser::open_album_hint(),
                                            track.album_id.map(Selection::Album),
                                            cx,
                                        )),
                                )
                            }),
                    )
                    .when(has_plays, |row| {
                        row.child(
                            div()
                                .flex_in_reading_order()
                                .flex_none()
                                .items_center()
                                .gap_2p5()
                                .child(
                                    div()
                                        .w(px(PLAY_BAR_WIDTH))
                                        .h(px(PLAY_BAR_HEIGHT))
                                        .rounded_full()
                                        .bg(rgb(theme::raised()))
                                        .overflow_hidden()
                                        .when(track.plays > 0, |bar| {
                                            bar.child(
                                                div()
                                                    .h_full()
                                                    .w(px((PLAY_BAR_WIDTH * play_share).max(4.0)))
                                                    .rounded_full()
                                                    .bg(rgb(theme::accent())),
                                            )
                                        }),
                                )
                                .child(div().w(px(72.0)).text_at_the_end().child(kit::figure(
                                    words::browser::plays_counted(track.plays),
                                ))),
                        )
                    })
                    .when(fitted.format, |row| {
                        row.child(listing::format_cell(Some((track.codec, track.spec))))
                    })
                    .child(listing::length_cell(SharedString::from(
                        track
                            .duration
                            .map(|duration| format::clock(duration, track.spec.rate))
                            .unwrap_or_default(),
                    )))
                    .child(
                        trailing_controls()
                            .child(
                                self.favour_mark_under(
                                    ("artist-top-favourite", index),
                                    Favoured::Track(id),
                                    favourite,
                                    ROW_GROUP,
                                    cx,
                                )
                                .when(menued_row, |mark| mark.opacity(1.0)),
                            )
                            .child(
                                self.row_controls(("artist-top-controls", index), cx)
                                    .child(self.queue_track_control(
                                        ("artist-top-next", index),
                                        Placement::Next,
                                        &tracks_rows,
                                        index,
                                        None,
                                        cx,
                                    ))
                                    .child(self.queue_track_control(
                                        ("artist-top-last", index),
                                        Placement::Queued,
                                        &tracks_rows,
                                        index,
                                        None,
                                        cx,
                                    )),
                            ),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.play_the_row(Plays::TheseRows, &played_rows, index, window, cx);
                    }));

            let row_el = menu::opens_a_menu(
                row_el,
                move |this, at, cx| {
                    this.track_row_menu(at, &menu_rows, index, Plays::TheseRows, None, cx)
                },
                cx,
            );

            list = list.child(row_el);
        }

        let toggle = (top_tracks.len() > TOP_TRACKS_COLLAPSED).then(|| {
            let (label, hint) = match expanded {
                true => (
                    words::browser::show_less(),
                    words::browser::show_less_hint(),
                ),
                false => (
                    words::browser::show_more(),
                    words::browser::show_more_hint(),
                ),
            };

            div().px_6().pt_1().child(self.in_the_pane_ring(
                kit::button("artist-top-toggle", None, label, hint, Tone::Ghost),
                |this, _, cx| {
                    this.shows.artist_top_expanded = !this.shows.artist_top_expanded;
                    cx.notify();
                },
                cx,
            ))
        });

        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .gap_3()
                    .px_6()
                    .pb_2()
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(theme::text_base()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::text()))
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(theme::text_xs()))
                            .text_color(rgb(theme::faint()))
                            .children(note),
                    )
                    .children(see_all),
            )
            .child(list)
            .children(toggle)
    }

    fn artist_unheld_songs_preview(
        &self,
        found_songs: &[resonate_library::Found],
        cx: &mut Context<Self>,
    ) -> Div {
        let see_all = (found_songs.len() > OVERVIEW_FOUND_SONGS).then(|| {
            self.in_the_pane_ring(
                kit::button(
                    "artist-see-all-unheld-songs",
                    None,
                    words::browser::see_all_tracks(found_songs.len()),
                    words::browser::see_all_tracks_hint(),
                    Tone::Ghost,
                ),
                |this, _, cx| this.show_of_the_artist(ArtistShows::Tracks, cx),
                cx,
            )
        });

        let mut list = div().flex().flex_col();

        for (index, song) in found_songs.iter().enumerate().take(OVERVIEW_FOUND_SONGS) {
            list = list.child(self.found_row(index, song, None, cx));
        }

        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .gap_3()
                    .px_6()
                    .pb_2()
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(theme::text_base()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::text()))
                            .child(words::search::not_in_your_library()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(theme::text_xs()))
                            .text_color(rgb(theme::faint()))
                            .child(words::search::press_to_download()),
                    )
                    .children(see_all),
            )
            .child(list)
    }

    fn artist_discography_preview(
        &self,
        artist: ArtistId,
        records: &[Album],
        not_held: &[AlbumNotHeld],
        cx: &mut Context<Self>,
    ) -> Div {
        let filter = self.shows.discography;
        let filters = self.discography_filter_bar(
            "overview-discography-filter",
            artist,
            records,
            not_held,
            cx,
        );
        let side = theme::shelf_cover();
        let mut cells: Vec<AnyElement> = Vec::new();

        for album in records
            .iter()
            .filter(|album| matches_filter(album, artist, filter))
        {
            if cells.len() == OVERVIEW_DISCOGRAPHY_AT_MOST {
                break;
            }

            cells.push(
                self.album_cell_captioned(album, side, Caption::Beside(artist), None, None, cx)
                    .into_any_element(),
            );
        }

        for album in not_held
            .iter()
            .filter(|album| unheld_matches_filter(album, filter))
        {
            if cells.len() == OVERVIEW_DISCOGRAPHY_AT_MOST {
                break;
            }

            cells.push(self.album_not_held_cell(album, side, cx).into_any_element());
        }

        let scroll = self.browsing.read(cx).shelf("artist-overview-discography");

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex_in_reading_order()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .px_6()
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(theme::text_base()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::text()))
                            .child(words::browser::discography()),
                    )
                    .children(filters)
                    .child(div().flex_1())
                    .child(self.in_the_pane_ring(
                        kit::button(
                            "artist-see-all-discography",
                            None,
                            words::browser::see_all_discography(),
                            words::browser::see_all_discography_hint(),
                            Tone::Ghost,
                        ),
                        |this, _, cx| this.show_of_the_artist(ArtistShows::Records, cx),
                        cx,
                    )),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        div()
                            .id("artist-overview-discography")
                            .debug_selector(|| "artist-overview-discography".to_owned())
                            .flex()
                            .items_start()
                            .gap_4()
                            .px(px(SHELF_INSET))
                            .pb_3()
                            .overflow_x_scroll()
                            .restrict_scroll_to_axis()
                            .track_scroll(&scroll)
                            .children(cells),
                    )
                    .child(Scrollbars::of(cx).horizontal("artist-overview-discography", scroll)),
            )
    }

    fn artist_similar_shelf(
        &self,
        similar: &[resonate_library::Artist],
        cx: &mut Context<Self>,
    ) -> Div {
        let scroll = self.browsing.read(cx).shelf("artist-similar-strip");
        let cells: Vec<AnyElement> = similar
            .iter()
            .map(|artist| {
                self.artist_cell_at(artist, SIMILAR_ARTIST_SIDE, None, None, cx)
                    .into_any_element()
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .gap_3()
                    .px_6()
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(theme::text_base()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::text()))
                            .child(words::browser::similar_in_your_library()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(theme::text_xs()))
                            .text_color(rgb(theme::faint()))
                            .child(words::browser::based_on_shared_genres()),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        div()
                            .id("artist-similar-strip")
                            .debug_selector(|| "artist-similar-strip".to_owned())
                            .flex()
                            .items_start()
                            .gap_4()
                            .px(px(SHELF_INSET))
                            .pb_3()
                            .overflow_x_scroll()
                            .restrict_scroll_to_axis()
                            .track_scroll(&scroll)
                            .children(cells),
                    )
                    .child(Scrollbars::of(cx).horizontal("artist-similar-strip", scroll)),
            )
    }

    fn artist_about_section(
        &self,
        detail: Option<&ArtistDetail>,
        biography: Option<SharedString>,
        totals: ArtistTotals,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let row_width = self.rooms.hero_row.get();
        let side_by_side = row_width == px(0.0) || row_width >= px(ABOUT_SIDE_BY_SIDE);
        let has_listening = totals.tracks > 0;

        let about_inner_width = if row_width > px(0.0) {
            let card_width = if side_by_side && has_listening {
                (row_width - px(LISTENING_CARD_WIDTH + ABOUT_CARD_GAP)).max(px(0.0))
            } else {
                row_width
            };
            (card_width - px(ABOUT_CARD_PADDING * 2.0)).max(px(0.0))
        } else {
            px(0.0)
        };
        let about_card = detail.and_then(|detail| {
            self.artist_details_card(detail, biography, side_by_side, about_inner_width, cx)
        });
        let listening_card =
            has_listening.then(|| self.artist_listening_card(totals, side_by_side));

        if about_card.is_none() && listening_card.is_none() {
            return None;
        }

        let container = if side_by_side {
            div()
                .flex_in_reading_order()
                .flex_row()
                .items_start()
                .gap_4()
                .px_6()
        } else {
            div().flex().flex_col().gap_4().px_6()
        };

        Some(container.children(about_card).children(listening_card))
    }

    fn artist_details_card(
        &self,
        detail: &ArtistDetail,
        biography: Option<SharedString>,
        side_by_side: bool,
        inner_width: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let mut facts = Vec::new();

        if let Some(kind) = detail.kind.clone() {
            facts.push(Fact {
                label: words::browser::kind(),
                value: kind,
            });
        }

        if let Some(gender) = detail.gender.clone() {
            facts.push(Fact {
                label: words::browser::gender(),
                value: gender,
            });
        }

        if let Some(origin) = detail.began_in.clone() {
            facts.push(Fact {
                label: words::browser::origin(),
                value: origin,
            });
        }

        if let Some(area) = detail
            .area
            .clone()
            .or_else(|| detail.country.clone())
            .filter(|area| detail.began_in.as_deref() != Some(area.as_str()))
        {
            facts.push(Fact {
                label: words::browser::area(),
                value: area,
            });
        }

        if let Some(span) = span_of(detail) {
            facts.push(Fact {
                label: words::browser::active(),
                value: span,
            });
        }

        let genres = genre_names(&detail.genres);
        let services = service_names(&detail.links);
        let note = detail
            .disambiguation
            .clone()
            .filter(|note| !note.trim().is_empty());

        if biography.is_none()
            && facts.is_empty()
            && genres.is_empty()
            && services.is_empty()
            && note.is_none()
        {
            return None;
        }

        let mut card = div()
            .debug_selector(|| "artist-about-card".to_owned())
            .flex()
            .flex_col()
            .when(side_by_side, |card| card.flex_1().min_w(px(0.0)))
            .when(!side_by_side, |card| card.w_full())
            .gap_3()
            .p_5()
            .rounded_lg()
            .bg(rgb(theme::raised()))
            .border_1()
            .border_color(rgb(theme::border()))
            .child(
                div()
                    .text_size(px(theme::text_base()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::text()))
                    .child(kit::paragraph(words::browser::about_artist())),
            );

        if let Some(bio) = biography {
            card = card.child(
                div()
                    .min_w(px(0.0))
                    .when(inner_width > px(0.0), |el| el.w(inner_width))
                    .text_size(px(theme::text_sm()))
                    .line_height(px(theme::text_sm() * 1.55))
                    .text_color(rgb(theme::muted()))
                    .child(kit::paragraph(bio)),
            );
        }

        if let Some(note) = note {
            card = card.child(
                div()
                    .text_size(px(theme::text_xs()))
                    .text_color(rgb(theme::faint()))
                    .child(kit::paragraph(note)),
            );
        }

        if !facts.is_empty() {
            let mut rows = div().flex().flex_col().gap_1p5();

            for fact in &facts {
                rows = rows.child(fact_row(fact));
            }

            card = card.child(rows);
        }

        if !genres.is_empty() {
            let mut tags = kit::wraps_within(inner_width).gap_1p5();

            for genre in genres {
                tags = tags.child(kit::tag(genre));
            }

            card = card.child(tags);
        }

        if !services.is_empty() {
            let mut links = kit::wraps_within(inner_width)
                .items_center()
                .gap_x_3()
                .gap_y_1p5();

            for (at, heard) in services.into_iter().enumerate() {
                links = links.child(
                    div()
                        .text_size(px(theme::text_sm()))
                        .text_color(rgb(theme::muted()))
                        .child(service_link(
                            self,
                            ElementId::NamedInteger("artist-about-service".into(), at as u64),
                            heard,
                            cx,
                        )),
                );
            }

            card = card.child(links);
        }

        Some(card)
    }

    fn artist_listening_card(&self, totals: ArtistTotals, side_by_side: bool) -> Div {
        let now = self.drawn_at();
        let in_library = match totals.length {
            Some(length) => format!(
                "{} · {} · {}",
                words::browser::albums_counted(totals.albums),
                words::browser::tracks_counted(totals.tracks),
                format::spanned(length),
            ),
            None => format!(
                "{} · {}",
                words::browser::albums_counted(totals.albums),
                words::browser::tracks_counted(totals.tracks),
            ),
        };
        let listened = if totals.listened > Duration::ZERO {
            format::heard_for(totals.listened)
        } else {
            words::browser::never_played().to_owned()
        };
        let last_played = totals
            .played
            .map(|played| format::since(played, now))
            .unwrap_or_else(|| words::browser::never_played().to_owned());

        let stat = |label: &'static str, value: String| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap_0p5()
                .child(kit::eyebrow(label))
                .child(
                    div()
                        .text_size(px(theme::text_base()))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::text()))
                        .truncate()
                        .ends_in_an_ellipsis()
                        .child(SharedString::from(value)),
                )
        };

        div()
            .debug_selector(|| "artist-listening-card".to_owned())
            .flex()
            .flex_col()
            .when(side_by_side, |card| {
                card.flex_none().w(px(LISTENING_CARD_WIDTH))
            })
            .when(!side_by_side, |card| card.w_full())
            .gap_4()
            .p_5()
            .rounded_lg()
            .bg(rgb(theme::raised()))
            .border_1()
            .border_color(rgb(theme::border()))
            .child(
                div()
                    .text_size(px(theme::text_base()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::text()))
                    .child(kit::paragraph(words::browser::your_listening())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex_in_reading_order()
                            .gap_4()
                            .child(stat(
                                words::browser::total_plays(),
                                format::count(totals.plays as usize),
                            ))
                            .child(stat(words::browser::time_listened(), listened)),
                    )
                    .child(
                        div()
                            .flex_in_reading_order()
                            .gap_4()
                            .child(stat(
                                words::browser::favourites(),
                                format::count(totals.favourites as usize),
                            ))
                            .child(stat(words::browser::last_played(), last_played)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(theme::border()))
                    .child(kit::eyebrow(words::browser::in_library()))
                    .child(
                        div()
                            .text_size(px(theme::text_sm()))
                            .text_color(rgb(theme::muted()))
                            .child(kit::paragraph(SharedString::from(in_library))),
                    ),
            )
    }
}

fn span_of(detail: &ArtistDetail) -> Option<String> {
    match (
        detail.span.begin.as_deref().map(year_of),
        detail.span.end.as_deref().map(year_of),
    ) {
        (Some(begin), Some(end)) => Some(format!("{begin}–{end}")),
        (Some(begin), None) => Some(format!("{begin}–")),
        (None, Some(end)) => Some(format!("–{end}")),
        (None, None) => None,
    }
}
