use std::sync::Arc;

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px,
    rems, rgb,
};
use resonate_core::MediaLocation;
use resonate_engine::Placement;
use resonate_library::Codec;

use crate::{
    Drawn,
    icons::Icon,
    served::ServedAlbum,
    serving::{Page, Place, Row},
    theme,
    views::{
        hint::Names as _,
        home::{SHELVES_PADDING, home_row},
        kit::{self, Casts as _, EndsInAnEllipsis as _, Reading as _},
        menu, mosaic,
        pointed::{self, LitUnderThePointer as _},
        root::{RootView, framed_cover},
        scrollbar::Scrollbars,
        spoken::{self, Spoken as _},
    },
    words,
};

const RADIO_CELL: &str = "radio-cell";

struct Shelf<'a> {
    name: &'static str,
    cells: Vec<(usize, &'a Row)>,
}

fn shelved(rows: &[Row]) -> Vec<Shelf<'_>> {
    let mut shelves: Vec<Shelf<'_>> = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        match (row, shelves.last_mut()) {
            (Row::Heading(name), _) => shelves.push(Shelf {
                name,
                cells: Vec::new(),
            }),
            (_, Some(shelf)) => shelf.cells.push((index, row)),
            (_, None) => {}
        }
    }
    shelves
}

fn sounds_as(row: &Row) -> Div {
    match row {
        Row::Station(_) => kit::badge(words::serving::lossless(), theme::lossless()),
        _ => kit::codec_badge(Codec::Aac),
    }
}

fn broadcast_in(row: &Row) -> Option<&ServedAlbum> {
    match row {
        Row::Station(broadcast) | Row::Broadcast(broadcast) => Some(broadcast),

        Row::Heading(_) | Row::Artist(_) | Row::Album(_) | Row::Mix(_) | Row::Song(_) => None,
    }
}

impl RootView {
    pub(super) fn radio_shelves(
        &mut self,
        rows: &Arc<[Row]>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scroll = self.services.read(cx).shelves.clone();
        let shelves: Vec<Div> = shelved(rows)
            .into_iter()
            .map(|shelf| self.radio_shelf(&shelf, cx))
            .collect();

        let listed = div()
            .id("radio-shelves")
            .debug_selector(|| "radio-shelves".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .gap_8()
            .px(px(SHELVES_PADDING))
            .pt_5()
            .pb(px(SHELVES_PADDING))
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&scroll)
            .children(shelves);

        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .child(kit::measures_the_grid(self.rooms.grid_width.clone()))
            .child(Scrollbars::of(cx).around("radio-scrollbar", scroll, listed))
            .into_any_element()
    }

    fn radio_shelf(&mut self, shelf: &Shelf<'_>, cx: &mut Context<Self>) -> Div {
        let sound = shelf.cells.first().map(|(_, row)| sounds_as(row));
        let cells: Vec<Stateful<Div>> = shelf
            .cells
            .iter()
            .filter_map(|(index, row)| Some((*index, *row, broadcast_in(row)?)))
            .map(|(index, row, broadcast)| self.radio_cell(index, row, broadcast, cx))
            .collect();

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex_in_reading_order()
                    .items_baseline()
                    .gap_2()
                    .child(kit::shelf_name(shelf.name))
                    .children(sound),
            )
            .child(home_row().children(cells))
    }

    fn radio_cell(
        &mut self,
        index: usize,
        row: &Row,
        broadcast: &ServedAlbum,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let side = self.grid_side();
        let art = self.server.update(cx, |server, cx| {
            server.cover(
                &broadcast.location,
                broadcast.cover.as_ref(),
                Drawn::InAGrid,
                cx,
            )
        });
        let cell_id = ElementId::from(("radio-cell", index));
        let pointed = pointed::is_pointed_at(&cell_id);
        let is_a_station = matches!(row, Row::Station(_));
        let (press_hint, play_hint) = if is_a_station {
            (
                words::served::open_station_hint(),
                words::served::play_station_hint(),
            )
        } else {
            (words::served::listen_hint(), words::served::listen_hint())
        };
        let about = broadcast.artist.clone().filter(|about| !about.is_empty());
        let said = spoken::joined([
            broadcast.name.as_str(),
            about.as_deref().unwrap_or_default(),
        ]);

        let playing = broadcast.location.clone();
        let pressed = row.clone();
        let menued = row.clone();

        let frame = div()
            .relative()
            .rounded(px(mosaic::ART_ROUNDING))
            .group_hover(RADIO_CELL, |frame| frame.casting(kit::Cast::Short))
            .child(framed_cover(art, side))
            .when(is_a_station, |frame| {
                frame.child(self.radio_queue_mark(index, broadcast.location.clone(), cx))
            })
            .child(
                kit::play_on_the_art(("radio-play", index), play_hint)
                    .debug_selector(move || format!("radio-play-{index}"))
                    .absolute()
                    .bottom_2()
                    .inset_at_the_end(rems(0.5))
                    .opacity(0.0)
                    .group_hover(RADIO_CELL, |mark| mark.opacity(1.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.play_what_the_server_holds(playing.clone(), cx);
                    })),
            );
        let named = div()
            .flex()
            .flex_col()
            .gap_0p5()
            .min_w(px(0.0))
            .child(
                div()
                    .text_size(px(theme::text_sm()))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if pointed {
                        theme::accent()
                    } else {
                        theme::text()
                    }))
                    .truncate()
                    .ends_in_an_ellipsis()
                    .child(SharedString::from(broadcast.name.clone())),
            )
            .when_some(about, |column, about| {
                column.child(
                    div()
                        .text_size(px(theme::text_xs()))
                        .text_color(rgb(theme::muted()))
                        .truncate()
                        .ends_in_an_ellipsis()
                        .child(SharedString::from(about)),
                )
            });

        let cell = div()
            .id(cell_id.clone())
            .debug_selector(move || format!("radio-cell-{index}"))
            .follows_the_pointer(cell_id)
            .group(RADIO_CELL)
            .listed_as(move || said.clone())
            .flex()
            .flex_none()
            .flex_col()
            .gap_2p5()
            .w(px(side))
            .rounded(px(mosaic::ART_ROUNDING))
            .cursor_pointer()
            .names(press_hint)
            .child(frame)
            .child(named);

        menu::opens_a_menu(
            self.in_the_pane_ring(
                cell,
                move |this, _, cx| this.press_a_row_of_the_server(pressed.clone(), None, cx),
                cx,
            ),
            move |this, at, cx| this.served_row_menu(at, &menued, None, cx),
            cx,
        )
    }

    fn radio_queue_mark(
        &self,
        index: usize,
        station: MediaLocation,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .absolute()
            .top_1()
            .inset_at_the_end(rems(0.25))
            .flex_in_reading_order()
            .rounded_md()
            .bg(kit::cover_veil())
            .opacity(0.0)
            .group_hover(RADIO_CELL, |marks| marks.opacity(1.0))
            .child(self.in_the_pane_ring(
                kit::icon_button(
                    ("radio-queue", index),
                    Icon::QueueLast,
                    words::served::queue_hint(),
                ),
                move |this, _, cx| {
                    cx.stop_propagation();
                    this.queue_what_the_server_holds(station.clone(), Placement::Queued, cx);
                },
                cx,
            ))
    }

    pub(super) fn station_heading(
        &mut self,
        place: &Place,
        page: &Page,
        way_back: Option<String>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let Place::Station {
            location,
            name,
            about,
            cover,
        } = place
        else {
            return None;
        };

        let art = self.server.update(cx, |server, cx| {
            server.cover(location, cover.as_ref(), Drawn::OnThePage, cx)
        });

        self.wears_the_ground_of(art.clone(), cx);

        let songs: Vec<MediaLocation> = match page {
            Page::Read(rows) => rows
                .iter()
                .filter_map(Row::song)
                .map(|song| song.location.clone())
                .collect(),
            Page::Reading | Page::Failed(_) => Vec::new(),
        };
        let playing = location.clone();
        let queueing = location.clone();
        let words_within = self.hero_words_within();

        let actions = kit::hero_actions(words_within)
            .child(self.in_the_pane_ring(
                kit::leading_button(
                    "server-play",
                    Icon::Play,
                    words::served::play(),
                    words::served::play_station_hint(),
                ),
                move |this, _, cx| {
                    if songs.is_empty() {
                        this.play_what_the_server_holds(playing.clone(), cx);
                    } else {
                        this.play_from_the_page(songs.clone(), 0, cx);
                    }
                },
                cx,
            ))
            .child(self.in_the_pane_ring(
                kit::icon_button("server-queue", Icon::QueueLast, words::served::queue_hint()),
                move |this, _, cx| {
                    this.queue_what_the_server_holds(queueing.clone(), Placement::Queued, cx);
                },
                cx,
            ));
        let about = about.clone().filter(|about| !about.is_empty());

        let told = kit::hero_words()
            .child(kit::eyebrow(place.eyebrow()))
            .child(kit::hero_title(
                SharedString::from(name.clone()),
                words_within,
            ))
            .when_some(about, |column, about| {
                column.child(kit::subtitle(SharedString::from(about)))
            })
            .child(actions);

        Some(
            kit::hero_heading()
                .when_some(way_back, |heading, name| {
                    heading.child(self.way_back_from_the_server(name, cx))
                })
                .child(
                    kit::hero(self.rooms.hero_row.clone())
                        .child(kit::hero_art(framed_cover(art, kit::hero_side())))
                        .child(told),
                ),
        )
    }
}
