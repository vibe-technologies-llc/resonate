mod radio;

use std::{ops::Range, sync::Arc};

use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Pixels, Point, ScrollHandle, SharedString,
    Stateful, UniformListScrollHandle, Window, div, prelude::*, px, rgb, uniform_list,
};
use resonate_core::MediaLocation;
use resonate_engine::{Command, Placement, QueueItem, Unclaimed};

use crate::{
    Drawn, Notice, format,
    icons::{self, Icon},
    served::ServedSong,
    serving::{Failure, Page, Place, Row, ServerModel, favourites_in, stations_in},
    theme,
    views::{
        browser::{controls_width, copy_names},
        field::{Field, Submitted},
        hint::Names,
        kit::{self, EndsInAnEllipsis as _, Reading as _, Tone},
        listing,
        menu::{self, Menu},
        root::{QueuePress, RootView, framed_cover, row, stations::Tuned},
        scrollbar::Scrollbars,
        spoken::{self, Spoken as _},
    },
    words,
};

const SEGMENTS_AT_MOST: usize = 3;

const SERVER_CONTROLS: usize = 4;

const SEARCH_ID: &str = "served-search";

pub(crate) struct ServicesPane {
    pub(crate) search: Entity<Field>,
    pub(crate) rows: UniformListScrollHandle,
    shelves: ScrollHandle,
    pub(crate) station: Option<Tuned>,
    server: Entity<ServerModel>,
    window_focus: FocusHandle,
}

impl ServicesPane {
    pub(crate) fn new(
        server: Entity<ServerModel>,
        window_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| Field::new(words::served::search_placeholder, window, cx));

        cx.subscribe_in(&search, window, |this, _, _: &Submitted, window, cx| {
            this.search_the_server(window, cx);
        })
        .detach();

        Self {
            search,
            rows: UniformListScrollHandle::new(),
            shelves: ScrollHandle::new(),
            station: None,
            server,
            window_focus,
        }
    }

    #[cfg(test)]
    pub(crate) fn scrolling(&self) -> Vec<(&'static str, ScrollHandle)> {
        vec![("radio-shelves", self.shelves.clone())]
    }

    fn search_the_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.search.read(cx).text().trim().to_owned();

        self.server.update(cx, |server, cx| {
            if words.is_empty() {
                server.leave_the_search(cx);
            } else {
                server.open(Place::Found { words }, cx);
            }
        });
        window.focus(&self.window_focus, cx);
        cx.notify();
    }
}

impl RootView {
    pub(crate) fn server_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let model = self.server.read(cx);
        let place = model.place().clone();
        let page = model.page().clone();
        let way_back = self
            .way_back_beyond_the_server(cx)
            .map(|name| name.to_string())
            .or_else(|| model.way_back_name());
        let network = model.lists_the_network();

        let heading = self
            .station_heading(&place, &page, way_back.clone(), cx)
            .unwrap_or_else(|| self.server_heading(&place, &page, way_back, cx));
        let body = match page {
            Page::Reading => kit::empty(
                Icon::Server,
                words::served::asking(),
                Some(words::served::asking_more()),
            ),
            Page::Failed(failure) => self.server_failed(failure, cx),
            Page::Read(rows) if rows.is_empty() => match place {
                Place::Found { .. } => kit::empty(
                    Icon::Server,
                    words::served::nothing_found(),
                    Some(words::served::nothing_found_more()),
                ),
                Place::Artists if network => self.no_server_answered(cx),
                Place::Artists => kit::empty(
                    Icon::Server,
                    words::served::nothing_listed(),
                    Some(words::served::search_first()),
                ),
                Place::Radio
                | Place::Artist { .. }
                | Place::Album { .. }
                | Place::Mix { .. }
                | Place::Station { .. } => kit::empty(
                    Icon::Server,
                    words::served::nothing_here(),
                    Some(words::served::nothing_here_more()),
                ),
            },
            Page::Read(rows) if place == Place::Radio => self.radio_shelves(&rows, cx),
            Page::Read(rows) => self.server_rows_listed(rows, place, cx),
        };

        kit::pane().child(heading).child(body).into_any_element()
    }

    fn no_server_answered(&self, cx: &mut Context<Self>) -> AnyElement {
        kit::trouble_offering(
            Icon::Server,
            words::served::no_server_answered(),
            Some(words::served::no_server_answered_more()),
            self.in_the_pane_ring(
                kit::button(
                    "server-search-again",
                    None,
                    words::served::search_again(),
                    words::served::search_again_hint(),
                    Tone::Outlined,
                ),
                |this, _, cx| this.server.update(cx, |server, cx| server.read_again(cx)),
                cx,
            ),
        )
    }

    fn server_failed(&self, failure: Failure, cx: &mut Context<Self>) -> AnyElement {
        let network = self.server.read(cx).lists_the_network();

        if failure.is_searched_again(network) {
            return kit::trouble_offering(
                Icon::Server,
                failure.says(),
                Some(failure.advises(network)),
                self.in_the_pane_ring(
                    kit::button(
                        "server-search-again",
                        None,
                        words::served::search_again(),
                        words::served::search_again_hint(),
                        Tone::Outlined,
                    ),
                    |this, _, cx| this.server.update(cx, |server, cx| server.search_again(cx)),
                    cx,
                ),
            );
        }
        kit::trouble_offering(
            Icon::Server,
            failure.says(),
            Some(failure.advises(network)),
            self.in_the_pane_ring(
                kit::button(
                    "server-ask-again",
                    None,
                    words::served::try_again(),
                    words::served::ask_again_hint(),
                    Tone::Outlined,
                ),
                |this, _, cx| this.server.update(cx, |server, cx| server.read_again(cx)),
                cx,
            ),
        )
    }

    fn server_heading(
        &self,
        place: &Place,
        page: &Page,
        way_back: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let network = self.server.read(cx).lists_the_network();
        let counted = match page {
            Page::Read(rows) if network => Some(counted_on_the_network(rows, place)),
            Page::Read(rows) => Some(counted_in(rows, place)),
            Page::Reading | Page::Failed(_) => None,
        };
        let title = match (place, page) {
            (Place::Artists, _) if network => words::served::media_servers().to_owned(),

            (Place::Artists, Page::Read(rows)) if stations_in(rows) => {
                self.server.read(cx).chosen_title().unwrap_or_default()
            }

            (Place::Artists, Page::Read(rows)) if favourites_in(rows) => {
                words::served::favourites().to_owned()
            }

            _ => place.title(),
        };
        let playable = place
            .location()
            .filter(|whole| self.server.read(cx).plays_songs(whole))
            .cloned();

        let mut actions = kit::actions();

        if let Some(whole) = playable {
            let playing = whole.clone();
            let queueing = whole;

            actions = actions
                .child(self.in_the_pane_ring(
                    kit::button(
                        "server-play",
                        Some(Icon::Play),
                        words::served::play(),
                        words::served::play_hint(),
                        Tone::Primary,
                    ),
                    move |this, _, cx| this.play_what_the_server_holds(playing.clone(), cx),
                    cx,
                ))
                .child(self.in_the_pane_ring(
                    kit::icon_button("server-queue", Icon::QueueLast, words::served::queue_hint()),
                    move |this, _, cx| {
                        this.queue_what_the_server_holds(queueing.clone(), Placement::Queued, cx);
                    },
                    cx,
                ));
        }

        let keepable = match (place, page) {
            (Place::Mix { location, name }, Page::Read(rows))
                if !rows.is_empty() && self.server.read(cx).keeps_songs(location) =>
            {
                Some((name.clone(), Arc::clone(rows)))
            }

            _ => None,
        };

        if let Some((name, rows)) = keepable {
            actions = actions.child(self.in_the_pane_ring(
                kit::button(
                    "server-keep",
                    Some(Icon::Download),
                    words::served::keep(),
                    words::served::keep_all_hint(),
                    Tone::Primary,
                ),
                move |this, _, cx| {
                    this.library.update(cx, |library, cx| {
                        library.keep_mix(name.clone(), &rows, cx);
                    });
                },
                cx,
            ));
        }

        actions = actions.child(self.server_search_field(cx));

        let model = self.server.read(cx);
        let titles = model.titles();
        let chosen = model.chosen();

        let chooser = (titles.len() > 1 && !model.is_at_the_radio())
            .then(|| self.service_chooser(&titles, chosen, cx));
        let eyebrow = match place {
            Place::Artists if chooser.is_some() => None,
            Place::Artists if matches!(page, Page::Read(rows) if stations_in(rows)) => None,
            Place::Artists | Place::Radio => Some(
                titles
                    .get(chosen)
                    .map_or_else(|| place.eyebrow().to_owned(), |title| title.clone()),
            ),
            Place::Artist { .. } if network => Some(words::served::media_server().to_owned()),

            Place::Album { .. } if network => {
                Some(words::served::folder_on_the_server().to_owned())
            }

            Place::Artist { .. }
            | Place::Album { .. }
            | Place::Mix { .. }
            | Place::Station { .. }
            | Place::Found { .. } => Some(place.eyebrow().to_owned()),
        };

        let heading = kit::heading()
            .when_some(chooser, |heading, chooser| heading.child(chooser))
            .when_some(way_back, |heading, name| {
                heading.child(self.way_back_from_the_server(name, cx))
            });

        heading.child(
            kit::heading_row()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(theme::width(theme::heading_name()))
                        .gap_1()
                        .when_some(eyebrow, |column, eyebrow| {
                            column.child(kit::eyebrow(eyebrow))
                        })
                        .child(kit::title(SharedString::from(title)))
                        .when_some(counted, |column, counted| {
                            column.child(kit::subtitle(SharedString::from(counted)))
                        }),
                )
                .child(actions),
        )
    }

    fn way_back_from_the_server(&self, name: String, cx: &mut Context<Self>) -> Stateful<Div> {
        self.in_the_pane_ring(
            kit::way_back("server-back", name, words::served::back_hint()),
            |this, _, cx| {
                this.clear_the_services_search(cx);

                if this.way_back_beyond_the_server(cx).is_some() {
                    this.step_back(cx);
                    return;
                }

                this.server.update(cx, |server, cx| {
                    server.back(cx);
                });
            },
            cx,
        )
    }

    fn service_chooser(&self, titles: &[String], chosen: usize, cx: &mut Context<Self>) -> Div {
        if titles.len() > SEGMENTS_AT_MOST {
            return self.service_pick(titles, chosen, cx);
        }

        titles
            .iter()
            .enumerate()
            .fold(kit::tab_strip(), |chooser, (index, title)| {
                chooser.child(
                    self.in_the_pane_ring(
                        kit::tab(("served-service", index), title.clone(), index == chosen)
                            .names(words::served::choose_hint()),
                        move |this, _, cx| this.choose_a_service(index, cx),
                        cx,
                    ),
                )
            })
    }

    fn service_pick(&self, titles: &[String], chosen: usize, cx: &mut Context<Self>) -> Div {
        let offered = titles.to_vec();
        let shown = titles.get(chosen).cloned().unwrap_or_default();

        div()
            .flex_in_reading_order()
            .flex_none()
            .child(self.in_the_pane_ring_at(
                kit::pick("served-service", shown, words::served::choose_among_hint()),
                move |this, at, cx| {
                    let menu = services_menu(at, &offered, chosen);

                    this.open_a_menu(menu, cx);
                },
                cx,
            ))
    }

    fn choose_a_service(&mut self, index: usize, cx: &mut Context<Self>) {
        self.server
            .update(cx, |server, cx| server.choose(index, cx));
        self.clear_the_services_search(cx);
    }

    pub(crate) fn clear_the_services_search(&self, cx: &mut App) {
        self.services
            .read(cx)
            .search
            .clone()
            .update(cx, |field, cx| {
                field.clear(cx);
            });
    }

    fn server_search_field(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        kit::framed_field(SEARCH_ID, false)
            .w(theme::width(theme::picker_width()))
            .child(icons::icon(
                Icon::Search,
                theme::search_icon(),
                theme::faint(),
            ))
            .child(self.services.read(cx).search.clone())
            .on_click(cx.listener(|this, _, window, cx| {
                let search = this.services.read(cx).search.clone();

                search.update(cx, |field, cx| field.take_focus(window, cx));
                cx.notify();
            }))
    }

    fn server_rows_listed(
        &mut self,
        rows: Arc<[Row]>,
        place: Place,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = rows.len();
        let songs_here = matches!(
            place,
            Place::Album { .. } | Place::Mix { .. } | Place::Station { .. }
        );
        let scroll = self.services.read(cx).rows.clone();

        Scrollbars::of(cx)
            .around(
                "server-scrollbar",
                scroll.clone(),
                uniform_list(
                    "server-rows",
                    shown,
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        range
                            .filter_map(|index| {
                                let row = rows.get(index)?;
                                Some(
                                    this.server_row(index, row, &rows, songs_here, cx)
                                        .into_any_element(),
                                )
                            })
                            .collect()
                    }),
                )
                .track_scroll(&scroll)
                .h_full()
                .w_full(),
            )
            .into_any_element()
    }

    fn server_row(
        &mut self,
        index: usize,
        row: &Row,
        rows: &Arc<[Row]>,
        songs_here: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(location) = row.location().cloned() else {
            return self.server_heading_row(row).into_any_element();
        };
        let cover = self.served_cover(&location, row, cx);
        let (title, by, figure) = describe(row);

        let said = spoken::joined([title.as_str(), by.as_deref().unwrap_or_default()]);

        let from = songs_here.then(|| songs_from(rows, index)).flatten();
        let from_the_menu = from.clone();
        let pressed = row.clone();
        let menued = row.clone();
        let plays = self.server.read(cx).plays_songs(&location);
        let press_does_nothing = row.song().is_some() && !plays;
        let song_number = row
            .song()
            .and_then(|song| match self.server.read(cx).place() {
                Place::Station { .. } => u32::try_from(index + 1).ok(),
                _ => song.track,
            })
            .map(|number| SharedString::from(number.to_string()));

        let favourite = row.song().cloned();
        let favoured = favourite.as_ref().is_some_and(|song| {
            let server = self.server.read(cx);

            server.keeps_favourites(&song.location) && server.is_favoured(song)
        });
        let star = favoured.then(|| kit::favourite_mark(("server-row-favourite", index)));
        let is_song = row.song().is_some();

        let open = div()
            .id(("server-row", index))
            .debug_selector(move || format!("server-row-{index}"))
            .flex_in_reading_order()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .items_center()
            .gap(px(listing::COLUMN_GAP))
            .when(!press_does_nothing, |open| open.cursor_pointer())
            .listed_as(move || said.clone())
            .names(match row {
                Row::Song(_) if !plays => words::served::not_played_here_hint(),
                Row::Song(_) => words::served::play_this_hint(),

                Row::Heading(_)
                | Row::Artist(_)
                | Row::Album(_)
                | Row::Mix(_)
                | Row::Station(_) => words::served::open_hint(),
                Row::Broadcast(_) => words::served::play_this_hint(),
            })
            .when_some(song_number, |open, number| {
                open.child(listing::number_cell(number))
            })
            .child(framed_cover(cover, theme::row_cover()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .flex_in_reading_order()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .ends_in_an_ellipsis()
                                    .text_color(rgb(theme::text()))
                                    .child(SharedString::from(title)),
                            )
                            .children(star),
                    )
                    .when_some(by, |column, by| {
                        column.child(
                            div()
                                .truncate()
                                .ends_in_an_ellipsis()
                                .text_size(px(theme::text_xs()))
                                .text_color(rgb(theme::muted()))
                                .child(SharedString::from(by)),
                        )
                    }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !press_does_nothing {
                    this.press_a_row_of_the_server(pressed.clone(), from.clone(), cx);
                }
            }));

        let framed = row_frame()
            .id(("server-row-frame", index))
            .group(crate::views::playlists::ROW_GROUP)
            .when(!press_does_nothing, |row| {
                row.hover(|row| row.bg(rgb(theme::hover())))
            })
            .child(open)
            .child(self.server_controls(index, location, favourite, cx))
            .when(is_song, |row| {
                row.child(listing::length_cell(SharedString::from(
                    figure.clone().unwrap_or_default(),
                )))
            })
            .when(!is_song, |row| {
                row.when_some(figure, |row, figure| {
                    row.child(kit::figure(figure).flex_none().text_at_the_end())
                })
            });

        menu::opens_a_menu(
            framed,
            move |this, at, cx| this.served_row_menu(at, &menued, from_the_menu.clone(), cx),
            cx,
        )
        .into_any_element()
    }

    fn server_heading_row(&self, row: &Row) -> Div {
        let Row::Heading(name) = row else {
            return div();
        };
        row_frame().items_end().child(kit::eyebrow(*name))
    }

    fn server_controls(
        &self,
        index: usize,
        location: MediaLocation,
        favourite: Option<ServedSong>,
        cx: &mut Context<Self>,
    ) -> Div {
        let keepable = favourite
            .clone()
            .filter(|song| self.server.read(cx).keeps_songs(&song.location));
        let keep = keepable.map(|song| {
            let row = Row::Song(song);
            self.in_the_pane_ring(
                kit::icon_button(
                    ("server-row-keep", index),
                    Icon::Download,
                    words::served::keep_hint(),
                ),
                move |this, _, cx| {
                    this.library
                        .update(cx, |library, cx| library.keep(&row, cx));
                },
                cx,
            )
        });
        let plays = self.server.read(cx).plays_songs(&location);
        let playing = location.clone();
        let next = location.clone();
        let queued = location;

        let controls = self
            .row_controls(("server-controls", index), cx)
            .children(keep);

        div()
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .justify_at_the_end()
            .w(px(controls_width(SERVER_CONTROLS)))
            .child(controls.when(plays, |controls| {
                controls
                    .child(self.in_the_pane_ring(
                        kit::icon_button(
                            ("server-row-play", index),
                            Icon::Play,
                            words::served::play_hint(),
                        ),
                        move |this, _, cx| this.play_what_the_server_holds(playing.clone(), cx),
                        cx,
                    ))
                    .child(self.in_the_pane_ring(
                        kit::icon_button(
                            ("server-row-next", index),
                            Icon::QueueNext,
                            words::served::next_hint(),
                        ),
                        move |this, _, cx| {
                            this.queue_what_the_server_holds(next.clone(), Placement::Next, cx);
                        },
                        cx,
                    ))
                    .child(self.in_the_pane_ring(
                        kit::icon_button(
                            ("server-row-queue", index),
                            Icon::QueueLast,
                            words::served::queue_hint(),
                        ),
                        move |this, _, cx| {
                            this.queue_what_the_server_holds(queued.clone(), Placement::Queued, cx);
                        },
                        cx,
                    ))
            }))
    }

    fn served_cover(
        &mut self,
        location: &MediaLocation,
        row: &Row,
        cx: &mut Context<Self>,
    ) -> Option<crate::models::Picture> {
        let known = row.cover().cloned();
        self.server.update(cx, |server, cx| {
            server.cover(location, known.as_ref(), Drawn::InARow, cx)
        })
    }

    fn press_a_row_of_the_server(
        &mut self,
        pressed: Row,
        from: Option<(Vec<MediaLocation>, usize)>,
        cx: &mut Context<Self>,
    ) {
        match pressed {
            Row::Artist(artist) => self.server.update(cx, |server, cx| {
                server.open(
                    Place::Artist {
                        location: artist.location,
                        name: artist.name,
                    },
                    cx,
                );
            }),
            Row::Album(album) => self.server.update(cx, |server, cx| {
                server.open(
                    Place::Album {
                        location: album.location,
                        name: album.name,
                    },
                    cx,
                );
            }),
            Row::Mix(mix) => self.server.update(cx, |server, cx| {
                server.open(
                    Place::Mix {
                        location: mix.location,
                        name: mix.name,
                    },
                    cx,
                );
            }),
            Row::Station(station) => self.server.update(cx, |server, cx| {
                server.open(
                    Place::Station {
                        location: station.location,
                        name: station.name,
                        about: station.artist,
                        cover: station.cover,
                    },
                    cx,
                );
            }),
            Row::Song(song) => match from {
                Some((locations, start)) => self.play_from_the_page(locations, start, cx),
                None => self.play_served(vec![song.location], 0, cx),
            },
            Row::Broadcast(channel) => self.play_what_the_server_holds(channel.location, cx),
            Row::Heading(_) => {}
        }
    }

    fn served_row_menu(
        &self,
        at: Point<Pixels>,
        row: &Row,
        from: Option<(Vec<MediaLocation>, usize)>,
        cx: &App,
    ) -> Menu {
        let menu = Menu::at(at);
        let Some(location) = row.location().cloned() else {
            return menu;
        };
        let server = self.server.read(cx);

        let seed = server
            .starts_a_station_from(&location)
            .then(|| location.clone());
        let queued = server.plays_songs(&location).then(|| location.clone());
        let kept = row
            .song()
            .filter(|_| server.keeps_songs(&location))
            .map(|_| row.clone());
        let favourable = row
            .song()
            .filter(|_| server.keeps_favourites(&location))
            .map(|song| (song.clone(), server.is_favoured(song)));

        let menu = menu
            .when_some(queued, |menu, location| {
                queues_what_is_served(menu, row.clone(), location, from)
            })
            .when_some(seed, Menu::starts_a_station)
            .apart()
            .when_some(favourable, |menu, (song, favoured)| {
                let (icon, label) = match favoured {
                    true => (Icon::Favourited, words::menu::unfavour()),
                    false => (Icon::Favourite, words::menu::favour()),
                };

                menu.does(icon, label, move |this, _, cx| {
                    this.favour_a_served_song(song.clone(), cx);
                })
            })
            .when_some(kept, |menu, row| {
                menu.does(
                    Icon::Download,
                    words::menu::download(),
                    move |this, _, cx| {
                        this.library
                            .update(cx, |library, cx| library.keep(&row, cx));
                    },
                )
            })
            .apart();

        let opened = match row {
            Row::Artist(_) => Some((Icon::Artists, words::menu::open_artist())),
            Row::Album(_) => Some((Icon::Albums, words::menu::open_album())),

            Row::Heading(_) | Row::Mix(_) | Row::Station(_) | Row::Broadcast(_) | Row::Song(_) => {
                None
            }
        };
        let pressed = row.clone();

        let menu = menu.when_some(opened, |menu, (icon, label)| {
            menu.does(icon, label, move |this, _, cx| {
                this.press_a_row_of_the_server(pressed.clone(), None, cx);
            })
        });

        copy_names(menu, names_served(row))
    }

    fn favour_a_served_song(&mut self, song: ServedSong, cx: &mut Context<Self>) {
        let Some(serves) = self.server.read(cx).serves() else {
            return;
        };
        let favoured = !self.server.read(cx).is_favoured(&song);
        let location = song.location;

        self.server.update(cx, |server, cx| {
            server.note_favoured(location.clone(), favoured);
            cx.notify();
        });
        cx.spawn(async move |this, cx| {
            let kept = {
                let location = location.clone();
                cx.background_executor()
                    .spawn(async move { serves.favour(&location, favoured) })
                    .await
            };
            let _ = this.update(cx, |this, cx| {
                let Err(error) = kept else {
                    return;
                };

                tracing::warn!(%error, "the service did not keep the favourite");
                this.server
                    .update(cx, |server, _| server.note_favoured(location, !favoured));
                this.report(
                    Notice::Trouble(words::served::favourite_unchanged(
                        Failure::of(&error).said_after(),
                    )),
                    cx,
                );
            });
        })
        .detach();
    }

    pub(crate) fn play_served(
        &mut self,
        locations: Vec<MediaLocation>,
        start_at: usize,
        cx: &mut Context<Self>,
    ) {
        let mut minting = Unclaimed::beside(&[]);

        let items: Vec<QueueItem> = locations
            .into_iter()
            .map(|location| QueueItem::whole(minting.mint(), location))
            .collect();

        if items.is_empty() {
            return;
        }

        self.plays_in_order(cx);
        self.library
            .update(cx, |library, _| library.set_playing_playlist(None));
        self.send(
            Command::Load {
                items,
                start_at,
                autoplay: true,
            },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn queue_served(
        &mut self,
        locations: Vec<MediaLocation>,
        at: Placement,
        cx: &mut Context<Self>,
    ) {
        if self.waits_behind_another_press(cx) {
            self.takes_its_turn(cx, move |this, cx| this.queue_served(locations, at, cx));
            return;
        }

        let queued = self.player_acted_on(cx).read(cx).queue();
        let mut minting = Unclaimed::beside(queued.iter().map(Arc::as_ref));

        let items: Vec<QueueItem> = locations
            .into_iter()
            .map(|location| QueueItem::whole(minting.mint(), location))
            .collect();
        let rows = items.len();

        if rows == 0 {
            return;
        }

        let play = self.nothing_is_playing_or_about_to(cx);

        self.send(Command::Insert { items, at, play }, cx);
        self.report(Notice::Done(queued_words(rows, at, play)), cx);
        cx.notify();
    }

    fn way_back_beyond_the_server(&self, cx: &App) -> Option<SharedString> {
        self.server
            .read(cx)
            .stands_where_it_was_opened_from_beyond()
            .then(|| self.way_back_to(cx))
            .flatten()
    }

    pub(crate) fn play_what_the_server_holds(
        &mut self,
        named: MediaLocation,
        cx: &mut Context<Self>,
    ) {
        let station = self
            .server
            .read(cx)
            .serving(&named)
            .filter(|serves| serves.goes_on(&named))
            .map(|_| named.clone());

        self.with_the_songs_of(
            QueuePress::Plays,
            named,
            cx,
            |this, songs, cx| match station {
                Some(station) => this.play_a_station(station, songs, 0, cx),
                None => this.play_served(songs, 0, cx),
            },
        );
    }

    pub(crate) fn queue_what_the_server_holds(
        &mut self,
        named: MediaLocation,
        at: Placement,
        cx: &mut Context<Self>,
    ) {
        self.with_the_songs_of(QueuePress::Adds, named, cx, move |this, songs, cx| {
            this.queue_served(songs, at, cx);
        });
    }

    fn with_the_songs_of(
        &mut self,
        press: QueuePress,
        named: MediaLocation,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Vec<MediaLocation>, &mut Context<Self>) + 'static,
    ) {
        let model = self.server.read(cx);
        let Some(serves) = model.serving(&named).or_else(|| model.serves()) else {
            return;
        };
        let leaving = model.leaving();

        self.read_in_turn(
            press,
            move || serves.expand(&named, &|| leaving.is_raised()),
            cx,
            |this, expanded, cx| match expanded {
                Ok(songs) => then(this, songs, cx),

                Err(error) => {
                    tracing::warn!(%error, "the Subsonic server did not list what was pressed");
                    this.report(
                        Notice::Trouble(words::served::unread(Failure::of(&error).said_after())),
                        cx,
                    );
                }
            },
        );
    }
}

fn row_frame() -> Div {
    row(false)
}

fn describe(row: &Row) -> (String, Option<String>, Option<String>) {
    match row {
        Row::Heading(name) => ((*name).to_owned(), None, None),
        Row::Artist(artist) => (
            artist.name.clone(),
            None,
            artist.albums.map(words::served::albums),
        ),
        Row::Album(album) => (
            album.name.clone(),
            album.artist.clone(),
            Some(
                [
                    album.year.map(|year| year.to_string()),
                    album.songs.map(words::served::songs),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
            )
            .filter(|said| !said.is_empty()),
        ),

        Row::Mix(mix) | Row::Station(mix) | Row::Broadcast(mix) => {
            (mix.name.clone(), mix.artist.clone(), None)
        }

        Row::Song(song) => (
            song.title.clone(),
            by_line(song),
            song.length.map(format::spanned),
        ),
    }
}

fn by_line(song: &ServedSong) -> Option<String> {
    let artist = song.artist_line();

    match (artist.as_deref(), song.album.as_deref()) {
        (Some(artist), Some(album)) => Some(format!("{artist} · {album}")),
        (Some(only), None) | (None, Some(only)) => Some(only.to_owned()),
        (None, None) => None,
    }
}

pub(crate) fn songs_from(rows: &[Row], index: usize) -> Option<(Vec<MediaLocation>, usize)> {
    let songs: Vec<(usize, MediaLocation)> = rows
        .iter()
        .enumerate()
        .filter_map(|(at, row)| row.song().map(|song| (at, song.location.clone())))
        .collect();
    let start = songs.iter().position(|(at, _)| *at == index)?;

    Some((
        songs.into_iter().map(|(_, location)| location).collect(),
        start,
    ))
}

fn counted_on_the_network(rows: &[Row], place: &Place) -> String {
    let count = |matching: fn(&Row) -> bool| rows.iter().filter(|row| matching(row)).count();
    let folders = count(|row| matches!(row, Row::Album(_)));
    let songs = count(|row| matches!(row, Row::Song(_)));
    match place {
        Place::Artists => words::served::servers(count(|row| matches!(row, Row::Artist(_)))),
        Place::Artist { .. } => words::served::folders(folders),
        Place::Album { .. } if folders > 0 => format!(
            "{} · {}",
            words::served::folders(folders),
            words::served::songs(songs)
        ),
        Place::Radio
        | Place::Album { .. }
        | Place::Mix { .. }
        | Place::Station { .. }
        | Place::Found { .. } => counted_in(rows, place),
    }
}

fn counted_in(rows: &[Row], place: &Place) -> String {
    let count = |matching: fn(&Row) -> bool| rows.iter().filter(|row| matching(row)).count();
    match place {
        Place::Artists if !favourites_in(rows) => {
            words::served::artists(count(|row| matches!(row, Row::Artist(_))))
        }

        Place::Artist { .. } => words::served::albums(count(|row| matches!(row, Row::Album(_)))),

        Place::Radio => words::served::stations(count(|row| {
            matches!(row, Row::Station(_) | Row::Broadcast(_))
        })),

        Place::Album { .. } | Place::Mix { .. } | Place::Station { .. } => {
            words::served::songs(count(|row| matches!(row, Row::Song(_))))
        }

        Place::Artists | Place::Found { .. } => format!(
            "{}{} · {} · {} · {}",
            match count(|row| matches!(row, Row::Station(_))) {
                0 => String::new(),
                stations => format!("{} · ", words::served::stations(stations)),
            },
            words::served::artists(count(|row| matches!(row, Row::Artist(_)))),
            words::served::albums(count(|row| matches!(row, Row::Album(_)))),
            words::served::mixes(count(|row| matches!(row, Row::Mix(_)))),
            words::served::songs(count(|row| matches!(row, Row::Song(_)))),
        ),
    }
}

fn queued_words(rows: usize, at: Placement, play: bool) -> String {
    match (play, at) {
        (true, _) => words::served::queued_and_playing(rows),
        (false, Placement::Next) => words::served::to_play_next(rows),
        (false, Placement::Queued | Placement::At(_)) => words::served::added_to_the_queue(rows),
    }
}

fn queues_what_is_served(
    menu: Menu,
    row: Row,
    location: MediaLocation,
    from: Option<(Vec<MediaLocation>, usize)>,
) -> Menu {
    let playing = location.clone();
    let next = location.clone();

    menu.does(
        Icon::Play,
        words::menu::play(),
        move |this, _, cx| match row {
            Row::Song(_) => this.press_a_row_of_the_server(row.clone(), from.clone(), cx),

            Row::Heading(_)
            | Row::Artist(_)
            | Row::Album(_)
            | Row::Mix(_)
            | Row::Station(_)
            | Row::Broadcast(_) => {
                this.play_what_the_server_holds(playing.clone(), cx);
            }
        },
    )
    .does(
        Icon::QueueNext,
        words::menu::play_next(),
        move |this, _, cx| {
            this.queue_what_the_server_holds(next.clone(), Placement::Next, cx);
        },
    )
    .does(
        Icon::QueueLast,
        words::menu::add_to_queue(),
        move |this, _, cx| {
            this.queue_what_the_server_holds(location.clone(), Placement::Queued, cx);
        },
    )
}

fn names_served(row: &Row) -> Vec<(&'static str, SharedString)> {
    let (title, artist, album) = match row {
        Row::Heading(_) => (None, None, None),
        Row::Artist(artist) => (None, Some(artist.name.clone()), None),
        Row::Album(album) => (None, album.artist.clone(), Some(album.name.clone())),

        Row::Mix(mix) | Row::Station(mix) | Row::Broadcast(mix) => {
            (Some(mix.name.clone()), None, None)
        }

        Row::Song(song) => (
            Some(song.title.clone()),
            song.artist_line(),
            song.album.clone(),
        ),
    };

    [
        (words::menu::copy_title(), title),
        (words::menu::copy_artist(), artist),
        (words::menu::copy_album(), album),
    ]
    .into_iter()
    .filter_map(|(label, name)| name.map(|name| (label, SharedString::from(name))))
    .collect()
}

fn services_menu(at: Point<Pixels>, titles: &[String], chosen: usize) -> Menu {
    titles
        .iter()
        .enumerate()
        .fold(Menu::at(at), |menu, (index, title)| {
            menu.chooses(title.clone(), index == chosen, move |this, _, cx| {
                this.choose_a_service(index, cx);
            })
        })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::TestAppContext;
    use resonate_core::SourceId;
    use resonate_providers::{Error, ProviderOp, Result};

    use super::*;
    use crate::{
        Online, Pane, ResonateApp,
        driven::Driven,
        served::{ServedAlbum, ServedArtist, ServedCover, ServedFound, ServedRadio, Serves},
        serving::{Failure, rows_of_found},
        views::remote,
    };

    const SCROLLED_PAST_EVERY_CATEGORY: f32 = 2_000.0;

    fn at(key: &str) -> MediaLocation {
        MediaLocation::from_uri(&format!("subsonic:{key}")).expect("a subsonic location")
    }

    fn subsonic() -> SourceId {
        SourceId::new("subsonic").expect("a source")
    }

    fn song(id: &str, title: &str, track: u32) -> ServedSong {
        ServedSong {
            rating: resonate_core::titles::Rating::Unmarked,
            location: at(&format!("track/{id}")),
            title: title.to_owned(),
            artists: resonate_providers::ArtistNames::one("Example Band"),
            album: Some("Low Tide".to_owned()),
            track: Some(track),
            length: Some(Duration::from_secs(357)),
            format: Some("flac".to_owned()),
            cover: None,
            favourite: None,
        }
    }

    struct Held;

    impl Serves for Held {
        fn scheme(&self) -> &SourceId {
            static SUBSONIC: std::sync::LazyLock<SourceId> = std::sync::LazyLock::new(subsonic);
            &SUBSONIC
        }

        fn title(&self) -> &str {
            "Subsonic"
        }

        fn names(&self, location: &MediaLocation) -> bool {
            location.to_uri().starts_with("subsonic:")
        }

        fn artists(&self) -> Result<Vec<ServedArtist>> {
            Ok(vec![ServedArtist {
                location: at("artist/ar-1"),
                name: "Example Band".to_owned(),
                albums: Some(1),
                cover: None,
            }])
        }

        fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            Ok(vec![ServedAlbum {
                location: at("album/al-1"),
                name: "Low Tide".to_owned(),
                artist: Some("Example Band".to_owned()),
                year: Some(1971),
                songs: Some(2),
                cover: Some(ServedCover("al-1".to_owned())),
            }])
        }

        fn songs_of(&self, _: &MediaLocation) -> Result<Vec<ServedSong>> {
            Ok(vec![
                song("so-1", "Paper Boats", 1),
                song("so-2", "Small Mercies", 2),
            ])
        }

        fn search(&self, _: &str) -> Result<ServedFound> {
            Ok(ServedFound {
                songs: vec![song("so-2", "Small Mercies", 2)],
                ..ServedFound::default()
            })
        }

        fn expand(
            &self,
            named: &MediaLocation,
            _: &(dyn Fn() -> bool + Sync),
        ) -> Result<Vec<MediaLocation>> {
            Ok(vec![named.clone()])
        }

        fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
            Err(Error::Unreadable {
                provider: resonate_core::SourceId::new("subsonic").expect("a source"),
                op: ProviderOp::Cover,
            })
        }
    }

    struct Searched;

    impl Serves for Searched {
        fn scheme(&self) -> &SourceId {
            static TIDAL: std::sync::LazyLock<SourceId> =
                std::sync::LazyLock::new(|| SourceId::new("tidal").expect("a source"));
            &TIDAL
        }

        fn title(&self) -> &str {
            "TIDAL"
        }

        fn names(&self, location: &MediaLocation) -> bool {
            location.source() == self.scheme()
        }

        fn artists(&self) -> Result<Vec<ServedArtist>> {
            Ok(Vec::new())
        }

        fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            Ok(Vec::new())
        }

        fn songs_of(&self, _: &MediaLocation) -> Result<Vec<ServedSong>> {
            Ok(Vec::new())
        }

        fn search(&self, _: &str) -> Result<ServedFound> {
            Ok(ServedFound {
                songs: vec![ServedSong {
                    location: MediaLocation::from_uri("tidal:track/11").expect("a location"),
                    ..song("so-1", "Paper Boats", 1)
                }],
                ..ServedFound::default()
            })
        }

        fn expand(
            &self,
            named: &MediaLocation,
            _: &(dyn Fn() -> bool + Sync),
        ) -> Result<Vec<MediaLocation>> {
            Ok(vec![named.clone()])
        }

        fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
            Err(Error::NotOffered {
                provider: self.scheme().clone(),
                op: ProviderOp::Cover,
            })
        }
    }

    struct Favoured;

    impl Serves for Favoured {
        fn scheme(&self) -> &SourceId {
            Searched.scheme()
        }

        fn title(&self) -> &str {
            "TIDAL"
        }

        fn names(&self, location: &MediaLocation) -> bool {
            location.source() == self.scheme()
        }

        fn artists(&self) -> Result<Vec<ServedArtist>> {
            Ok(Vec::new())
        }

        fn first_page(&self) -> Result<ServedFound> {
            Ok(ServedFound {
                albums: vec![ServedAlbum {
                    location: MediaLocation::from_uri("tidal:album/7").expect("a location"),
                    name: "Low Tide".to_owned(),
                    artist: Some("Example Band".to_owned()),
                    year: None,
                    songs: None,
                    cover: None,
                }],
                songs: vec![ServedSong {
                    location: MediaLocation::from_uri("tidal:track/12").expect("a location"),
                    ..song("so-2", "Slow Water", 6)
                }],
                ..ServedFound::default()
            })
        }

        fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            Ok(Vec::new())
        }

        fn songs_of(&self, _: &MediaLocation) -> Result<Vec<ServedSong>> {
            Ok(Vec::new())
        }

        fn search(&self, _: &str) -> Result<ServedFound> {
            Ok(ServedFound::default())
        }

        fn expand(
            &self,
            named: &MediaLocation,
            _: &(dyn Fn() -> bool + Sync),
        ) -> Result<Vec<MediaLocation>> {
            Ok(vec![named.clone()])
        }

        fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
            Searched.cover(&at("track/so-1"), None, 0)
        }
    }

    struct Kept {
        favoured: Arc<parking_lot::Mutex<Vec<(MediaLocation, bool)>>>,
    }

    impl Serves for Kept {
        fn scheme(&self) -> &SourceId {
            Searched.scheme()
        }

        fn title(&self) -> &str {
            "TIDAL"
        }

        fn names(&self, location: &MediaLocation) -> bool {
            location.source() == self.scheme()
        }

        fn artists(&self) -> Result<Vec<ServedArtist>> {
            Ok(Vec::new())
        }

        fn first_page(&self) -> Result<ServedFound> {
            Ok(ServedFound {
                mixes: vec![ServedAlbum {
                    location: MediaLocation::from_uri("tidal:mix/0a1b").expect("a location"),
                    name: "My Mix 1".to_owned(),
                    artist: Some("Example Band and more".to_owned()),
                    year: None,
                    songs: None,
                    cover: None,
                }],
                songs: vec![
                    ServedSong {
                        location: MediaLocation::from_uri("tidal:track/11").expect("a location"),
                        favourite: Some(true),
                        ..song("so-1", "Paper Boats", 1)
                    },
                    ServedSong {
                        location: MediaLocation::from_uri("tidal:track/12").expect("a location"),
                        ..song("so-2", "Slow Water", 6)
                    },
                ],
                ..ServedFound::default()
            })
        }

        fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            Ok(Vec::new())
        }

        fn songs_of(&self, location: &MediaLocation) -> Result<Vec<ServedSong>> {
            assert_eq!(location.to_uri(), "tidal:mix/0a1b");
            Ok(vec![ServedSong {
                location: MediaLocation::from_uri("tidal:track/13").expect("a location"),
                ..song("so-3", "Summer '68", 1)
            }])
        }

        fn search(&self, _: &str) -> Result<ServedFound> {
            Ok(ServedFound::default())
        }

        fn expand(
            &self,
            named: &MediaLocation,
            _: &(dyn Fn() -> bool + Sync),
        ) -> Result<Vec<MediaLocation>> {
            Ok(vec![named.clone()])
        }

        fn keeps_favourites(&self) -> bool {
            true
        }

        fn favour(&self, song: &MediaLocation, favoured: bool) -> Result<()> {
            self.favoured.lock().push((song.clone(), favoured));
            Ok(())
        }

        fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
            Searched.cover(&at("track/so-1"), None, 0)
        }
    }

    fn an_account() -> Online {
        Online {
            enabled: true,
            subsonic: "http://server.test".to_owned(),
            subsonic_user: "listener".to_owned(),
            subsonic_password: "sesame".to_owned(),
            ..Online::default()
        }
    }

    #[test]
    fn songs_pressed_on_an_album_queue_every_song_of_it_from_the_one_pressed() {
        let rows = vec![
            Row::Song(song("so-1", "One", 1)),
            Row::Song(song("so-2", "Two", 2)),
            Row::Song(song("so-3", "Three", 3)),
        ];

        let (locations, start) = songs_from(&rows, 1).expect("a song is pressed");

        assert_eq!(locations.len(), 3);
        assert_eq!(start, 1);
        assert_eq!(locations[start], at("track/so-2"));
        assert_eq!(songs_from(&[Row::Heading("Songs")], 0), None);
    }

    #[test]
    fn a_search_is_laid_out_under_a_heading_for_each_kind_it_found_and_none_for_the_rest() {
        let found = ServedFound {
            songs: vec![song("so-1", "One", 1)],
            ..ServedFound::default()
        };

        let rows = rows_of_found(found);

        assert!(matches!(rows[0], Row::Heading("Songs")));
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn a_server_that_turns_the_account_away_is_told_apart_from_one_that_cannot_be_reached() {
        let source = resonate_core::SourceId::new("subsonic").expect("a source");
        let unwelcome = Error::Unwelcome {
            provider: source.clone(),
            op: ProviderOp::Browse,
            code: 40,
        };
        let unreadable = Error::Unreadable {
            provider: source.clone(),
            op: ProviderOp::Browse,
        };
        let unreached = Error::Io {
            provider: source,
            op: ProviderOp::Browse,
            source: std::io::Error::from(std::io::ErrorKind::ConnectionRefused),
        };

        assert_eq!(Failure::of(&unwelcome), Failure::Unwelcome);
        assert_eq!(Failure::of(&unreached), Failure::Unreached);
        assert_eq!(Failure::of(&unreadable), Failure::Unreadable);
    }

    fn open_the_server(driven: &mut Driven) {
        driven.root.clone().update(&mut driven.cx, |root, cx| {
            root.choose_pane(Pane::Server, cx)
        });
        driven.settle();
    }

    #[gpui::test]
    fn the_server_is_a_pane_only_while_an_account_is_given_and_online_is_on(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::serving(cx, vec![Arc::new(Held)], Online::default());

        assert!(!driven.read(|root, cx| root.server.read(cx).is_open()));

        let mut driven = Driven::serving(cx, vec![Arc::new(Held)], an_account());

        assert!(driven.read(|root, cx| root.server.read(cx).is_open()));

        open_the_server(&mut driven);

        assert_eq!(driven.read(|root, _| root.pane), Pane::Server);
    }

    #[gpui::test]
    fn neither_the_services_nor_a_party_has_a_row_in_the_sidebar(cx: &mut TestAppContext) {
        let mut driven = Driven::serving(cx, vec![Arc::new(Held)], an_account());

        assert!(driven.cx.debug_bounds("tab-home").is_some());
        assert!(driven.cx.debug_bounds("tab-server").is_none());
        assert!(driven.cx.debug_bounds("tab-party").is_none());
        assert!(driven.cx.debug_bounds("tab-suggestions").is_none());
    }

    #[gpui::test]
    fn a_service_let_go_leaves_its_pane_for_the_first_tab(cx: &mut TestAppContext) {
        let mut driven = Driven::serving(cx, vec![Arc::new(Held)], an_account());

        open_the_server(&mut driven);

        let online_set_to = |driven: &mut Driven, enabled| {
            driven.cx.update(|_, cx| {
                cx.update_global::<ResonateApp, _>(|app, _| app.online.enabled = enabled);
            });
            driven.settle();
        };

        online_set_to(&mut driven, false);

        assert_eq!(driven.read(|root, _| root.pane), Pane::default());

        online_set_to(&mut driven, true);

        assert_eq!(driven.read(|root, _| root.pane), Pane::default());
    }

    #[gpui::test]
    fn the_smallest_window_scrolls_the_categories_to_the_last_row_and_keeps_settings_standing(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::serving(cx, vec![Arc::new(Held)], an_account());
        let shortest = px(theme::WINDOW_MIN_HEIGHT);

        driven
            .cx
            .simulate_resize(gpui::size(px(theme::WINDOW_MIN_WIDTH), shortest));
        driven.settle();

        assert!(driven.read(|root, _| root.window_scrolls.sidebar.max_offset().y) > px(0.0));

        let categories = driven.centre_of("tab-albums");

        driven.scroll_at(categories, SCROLLED_PAST_EVERY_CATEGORY);
        driven.click("tab-analysis");

        assert_eq!(driven.read(|root, _| root.pane), Pane::Analysis);
        assert!(driven.bounds_of("tab-settings").bottom() <= shortest);
    }

    #[gpui::test]
    fn other_devices_make_way_for_the_last_row_as_for_every_category(cx: &mut TestAppContext) {
        let mut driven = Driven::serving(cx, vec![Arc::new(Held)], an_account());

        driven.root.update(&mut driven.cx, |root, cx| {
            root.settings_pane.update(cx, |pane, _| {
                pane.remotely.songs = vec![remote::tests::song_on(1), remote::tests::song_on(2)];
            });
            cx.notify();
        });
        driven.settle();
        driven.settle();

        let cards = driven.bounds_of("remote-devices").size.height;
        let spare = driven.read(|root, _| {
            let categories = &root.window_scrolls.sidebar;

            categories.bounds().size.height
                - categories
                    .bounds_for_item(0)
                    .expect("the categories")
                    .size
                    .height
        });

        let too_short_for_the_cards =
            crate::driven::TALL - f32::from(spare) - f32::from(cards) / 4.0;

        driven.cx.simulate_resize(gpui::size(
            px(crate::driven::WIDE),
            px(too_short_for_the_cards),
        ));
        driven.settle();
        driven.settle();

        assert!(!driven.read(|root, cx| root.settings_pane.read(cx).remotely.collapsed));
        assert!(driven.bounds_of("remote-devices").size.height < cards);
        assert!(driven.read(|root, _| root.window_scrolls.sidebar.max_offset().y) <= px(1.0));

        driven.click("tab-analysis");

        assert_eq!(driven.read(|root, _| root.pane), Pane::Analysis);
    }

    #[gpui::test]
    fn an_artist_opens_to_its_albums_and_an_album_to_its_songs_and_a_song_plays_the_album_from_it(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::serving(cx, vec![Arc::new(Held)], an_account());

        open_the_server(&mut driven);
        driven.until(|root, cx| matches!(root.server.read(cx).page(), Page::Read(_)));

        driven.click("server-row-0");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Artist { .. })
                && matches!(root.server.read(cx).page(), Page::Read(_))
        });
        driven.click("server-row-0");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Album { .. })
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 2)
        });
        driven.click("server-row-1");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        let queued = driven.read(|root, cx| {
            root.player
                .read(cx)
                .queue()
                .iter()
                .map(|item| item.location.to_uri())
                .collect::<Vec<_>>()
        });

        assert_eq!(queued, ["subsonic:track/so-1", "subsonic:track/so-2"]);
    }

    #[derive(Default)]
    struct OnTheNetwork {
        first_pages_read: Arc<std::sync::atomic::AtomicUsize>,
        asleep: Arc<std::sync::atomic::AtomicBool>,
        garbled: Arc<std::sync::atomic::AtomicBool>,
    }

    fn on_the_network(key: &str) -> MediaLocation {
        MediaLocation::from_uri(&format!("dlna:{key}")).expect("a dlna location")
    }

    fn a_folder(key: &str, name: &str) -> ServedAlbum {
        ServedAlbum {
            location: on_the_network(&format!("album/uuid:shelf/{key}")),
            name: name.to_owned(),
            artist: None,
            year: None,
            songs: None,
            cover: None,
        }
    }

    impl Serves for OnTheNetwork {
        fn scheme(&self) -> &SourceId {
            static DLNA: std::sync::LazyLock<SourceId> =
                std::sync::LazyLock::new(|| SourceId::new("dlna").expect("a source"));
            &DLNA
        }

        fn title(&self) -> &str {
            "DLNA"
        }

        fn names(&self, location: &MediaLocation) -> bool {
            location.to_uri().starts_with("dlna:")
        }

        fn lists_the_network(&self) -> bool {
            true
        }

        fn artists(&self) -> Result<Vec<ServedArtist>> {
            self.first_pages_read
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(vec![ServedArtist {
                location: on_the_network("artist/uuid:shelf"),
                name: "Shelf".to_owned(),
                albums: None,
                cover: None,
            }])
        }

        fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            if self.asleep.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(Error::Io {
                    provider: SourceId::new("dlna").expect("a source"),
                    op: ProviderOp::Browse,
                    source: std::io::Error::from(std::io::ErrorKind::ConnectionRefused),
                });
            }

            if self.garbled.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(Error::Unreadable {
                    provider: SourceId::new("dlna").expect("a source"),
                    op: ProviderOp::Browse,
                });
            }
            Ok(vec![a_folder("1", "Music")])
        }

        fn albums_within(&self, album: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            Ok(if *album == a_folder("1", "Music").location {
                vec![a_folder("1$2", "Low Tide")]
            } else {
                Vec::new()
            })
        }

        fn songs_of(&self, album: &MediaLocation) -> Result<Vec<ServedSong>> {
            if *album != a_folder("1$2", "Low Tide").location {
                return Ok(Vec::new());
            }
            Ok(["Paper Boats", "Small Mercies"]
                .into_iter()
                .zip(1..)
                .map(|(title, track)| ServedSong {
                    location: on_the_network(&format!("track/uuid:shelf/1$2${track}")),
                    ..song("so", title, track)
                })
                .collect())
        }

        fn search(&self, _: &str) -> Result<ServedFound> {
            Ok(ServedFound::default())
        }

        fn expand(
            &self,
            named: &MediaLocation,
            _: &(dyn Fn() -> bool + Sync),
        ) -> Result<Vec<MediaLocation>> {
            Ok(vec![named.clone()])
        }

        fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
            Err(Error::NotOffered {
                provider: SourceId::new("dlna").expect("a source"),
                op: ProviderOp::Cover,
            })
        }
    }

    #[gpui::test]
    fn the_media_servers_are_looked_for_only_once_the_pane_opens_and_a_folder_opens_to_its_folders_and_songs(
        cx: &mut TestAppContext,
    ) {
        let network = Arc::new(OnTheNetwork::default());
        let read = Arc::clone(&network.first_pages_read);
        let times_read = || read.load(std::sync::atomic::Ordering::SeqCst);
        let mut driven = Driven::serving(cx, vec![network], an_account());

        assert_eq!(
            times_read(),
            0,
            "the network was searched before the pane opened"
        );

        open_the_server(&mut driven);
        driven.until(|root, cx| matches!(root.server.read(cx).page(), Page::Read(_)));

        let servers = driven.read(|root, cx| match root.server.read(cx).page() {
            Page::Read(rows) => counted_on_the_network(rows, &Place::Artists),
            Page::Reading | Page::Failed(_) => String::new(),
        });

        driven.click("server-row-0");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Artist { .. })
                && matches!(root.server.read(cx).page(), Page::Read(_))
        });
        driven.click("server-row-0");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Album { .. })
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 1)
        });
        driven.click("server-row-0");
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 2),
        );

        let songs = driven.read(|root, cx| match root.server.read(cx).page() {
            Page::Read(rows) => counted_on_the_network(rows, root.server.read(cx).place()),
            Page::Reading | Page::Failed(_) => String::new(),
        });

        driven.click("server-row-1");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        let queued = driven.read(|root, cx| root.player.read(cx).queue()[1].location.to_uri());

        assert_eq!(times_read(), 1);
        assert_eq!(servers, "1 server");
        assert_eq!(songs, "2 songs");
        assert_eq!(queued, "dlna:track/uuid%3Ashelf/1%242%242");
        assert_eq!(
            counted_on_the_network(
                &[
                    Row::Album(a_folder("1$2", "Low Tide")),
                    Row::Song(song("so-1", "One", 1))
                ],
                &Place::Album {
                    location: a_folder("1", "Music").location,
                    name: "Music".to_owned(),
                }
            ),
            "1 folder · 1 song"
        );
    }

    #[gpui::test]
    fn a_media_server_that_cannot_be_reached_is_said_to_be_away_and_the_network_searched_again(
        cx: &mut TestAppContext,
    ) {
        let network = Arc::new(OnTheNetwork::default());
        let read = Arc::clone(&network.first_pages_read);
        let asleep = Arc::clone(&network.asleep);
        let times_read = || read.load(std::sync::atomic::Ordering::SeqCst);
        let mut driven = Driven::serving(cx, vec![network], an_account());

        open_the_server(&mut driven);
        driven.until(|root, cx| matches!(root.server.read(cx).page(), Page::Read(_)));

        asleep.store(true, std::sync::atomic::Ordering::SeqCst);
        driven.click("server-row-0");
        driven.until(|root, cx| {
            matches!(
                root.server.read(cx).page(),
                Page::Failed(Failure::Unreached)
            )
        });
        driven.until_drawn("server-search-again");
        driven.click("server-search-again");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Artists)
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 1)
        });

        assert_eq!(times_read(), 2);
        assert_eq!(
            Failure::Unreached.advises(true),
            "It may be switched off, asleep or on another network."
        );
        assert_ne!(
            Failure::Unreached.advises(false),
            Failure::Unreached.advises(true)
        );
        assert!(!Failure::Unreached.is_searched_again(false));
        assert!(!Failure::Unwelcome.is_searched_again(true));
    }

    #[gpui::test]
    fn a_media_server_whose_answer_cannot_be_read_is_not_told_the_accounts_advice_and_the_network_is_searched_again(
        cx: &mut TestAppContext,
    ) {
        let network = Arc::new(OnTheNetwork::default());
        let read = Arc::clone(&network.first_pages_read);
        let garbled = Arc::clone(&network.garbled);
        let times_read = || read.load(std::sync::atomic::Ordering::SeqCst);
        let mut driven = Driven::serving(cx, vec![network], an_account());

        open_the_server(&mut driven);
        driven.until(|root, cx| matches!(root.server.read(cx).page(), Page::Read(_)));

        garbled.store(true, std::sync::atomic::Ordering::SeqCst);
        driven.click("server-row-0");
        driven.until(|root, cx| {
            matches!(
                root.server.read(cx).page(),
                Page::Failed(Failure::Unreadable)
            )
        });
        driven.until_drawn("server-search-again");
        driven.click("server-search-again");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Artists)
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 1)
        });

        assert_eq!(times_read(), 2);
        assert_eq!(
            Failure::Unreadable.advises(true),
            "Its folders may have changed since it was found, or it answers in a way this player does not read."
        );
        assert_eq!(
            Failure::Unreadable.advises(false),
            "The address may not be the service's."
        );
        assert!(!Failure::Unreadable.is_searched_again(false));
    }

    #[gpui::test]
    fn a_service_with_favourites_opens_on_them_and_a_favourite_song_plays_from_the_first_page(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::serving(cx, vec![Arc::new(Favoured)], an_account());

        open_the_server(&mut driven);
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 4),
        );

        let first = driven.read(|root, cx| match root.server.read(cx).page() {
            Page::Read(rows) => (favourites_in(rows), counted_in(rows, &Place::Artists)),
            Page::Reading | Page::Failed(_) => (false, String::new()),
        });

        driven.click("server-row-3");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        let queued = driven.read(|root, cx| root.player.read(cx).queue()[0].location.to_uri());

        assert_eq!(
            first,
            (true, "0 artists · 1 album · 0 mixes · 1 song".to_owned())
        );
        assert_eq!(queued, "tidal:track/12");
    }

    #[gpui::test]
    fn a_mix_on_the_first_page_opens_to_its_songs_and_a_song_of_it_plays(cx: &mut TestAppContext) {
        let kept = Kept {
            favoured: Arc::default(),
        };
        let mut driven = Driven::serving(cx, vec![Arc::new(kept)], an_account());

        open_the_server(&mut driven);
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 5),
        );

        driven.click("server-row-1");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Mix { .. })
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 1)
        });
        driven.click("server-row-0");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        let queued = driven.read(|root, cx| root.player.read(cx).queue()[0].location.to_uri());

        assert_eq!(queued, "tidal:track/13");
    }

    fn press(driven: &mut Driven, label: &str) {
        let offered = driven.read(|root, cx| root.menu.read(cx).opened()?.offering(label));

        match offered {
            Some(menu::Offered::Here(at)) => {
                driven.click(Box::leak(format!("menu-entry-{at}").into_boxed_str()));
            }

            Some(menu::Offered::Beneath(..)) | None => panic!("{label} is no entry of the menu"),
        }
    }

    #[gpui::test]
    fn a_served_songs_menu_favours_it_in_the_service_and_takes_a_favourite_one_out(
        cx: &mut TestAppContext,
    ) {
        let favoured = Arc::default();
        let kept = Kept {
            favoured: Arc::clone(&favoured),
        };
        let mut driven = Driven::serving(cx, vec![Arc::new(kept)], an_account());

        open_the_server(&mut driven);
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 5),
        );

        driven.right_click("server-row-4");
        press(&mut driven, words::menu::favour());
        driven.until(|_, _| favoured.lock().len() == 1);
        driven.right_click("server-row-3");
        press(&mut driven, words::menu::unfavour());
        driven.until(|_, _| favoured.lock().len() == 2);

        let stars = driven.read(|root, cx| {
            let server = root.server.read(cx);
            match server.page() {
                Page::Read(rows) => rows
                    .iter()
                    .filter_map(Row::song)
                    .map(|song| server.is_favoured(song))
                    .collect::<Vec<_>>(),
                Page::Reading | Page::Failed(_) => Vec::new(),
            }
        });

        assert_eq!(
            favoured
                .lock()
                .iter()
                .map(|(location, favoured)| (location.to_uri(), *favoured))
                .collect::<Vec<_>>(),
            [
                ("tidal:track/12".to_owned(), true),
                ("tidal:track/11".to_owned(), false)
            ]
        );
        assert_eq!(stars, [false, true]);
    }

    #[derive(Default)]
    struct NotPlayed {
        keeps: bool,
        first_pages_read: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Serves for NotPlayed {
        fn scheme(&self) -> &SourceId {
            Searched.scheme()
        }

        fn title(&self) -> &str {
            "YouTube Music"
        }

        fn names(&self, location: &MediaLocation) -> bool {
            location.source() == self.scheme()
        }

        fn artists(&self) -> Result<Vec<ServedArtist>> {
            Ok(Vec::new())
        }

        fn first_page(&self) -> Result<ServedFound> {
            self.first_pages_read
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(ServedFound {
                mixes: vec![ServedAlbum {
                    location: MediaLocation::from_uri("tidal:mix/LM").expect("a location"),
                    name: "Liked songs".to_owned(),
                    artist: None,
                    year: None,
                    songs: None,
                    cover: None,
                }],
                ..ServedFound::default()
            })
        }

        fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            Ok(Vec::new())
        }

        fn songs_of(&self, _: &MediaLocation) -> Result<Vec<ServedSong>> {
            Ok(vec![ServedSong {
                location: MediaLocation::from_uri("tidal:track/13").expect("a location"),
                ..song("so-3", "Summer '68", 1)
            }])
        }

        fn search(&self, _: &str) -> Result<ServedFound> {
            Ok(ServedFound::default())
        }

        fn expand(
            &self,
            named: &MediaLocation,
            _: &(dyn Fn() -> bool + Sync),
        ) -> Result<Vec<MediaLocation>> {
            Ok(vec![named.clone()])
        }

        fn plays_songs(&self) -> bool {
            false
        }

        fn keeps_songs(&self) -> bool {
            self.keeps
        }

        fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
            Searched.cover(&at("track/so-1"), None, 0)
        }
    }

    fn the_mix_opened(driven: &mut Driven) {
        open_the_server(driven);
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 2),
        );
        driven.settle();
        driven.click("server-row-1");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Mix { .. })
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 1)
        });
        driven.settle();
    }

    #[gpui::test]
    fn a_service_that_keeps_songs_is_asked_for_its_first_page_only_once_the_pane_is_shown(
        cx: &mut TestAppContext,
    ) {
        let service = Arc::new(NotPlayed {
            keeps: true,
            ..NotPlayed::default()
        });
        let read = Arc::clone(&service.first_pages_read);
        let times_read = || read.load(std::sync::atomic::Ordering::SeqCst);
        let mut driven = Driven::serving(cx, vec![service], an_account());

        driven.settle();

        assert_eq!(times_read(), 0, "the account was touched at launch");

        open_the_server(&mut driven);
        driven.until(|root, cx| matches!(root.server.read(cx).page(), Page::Read(_)));

        assert_eq!(times_read(), 1);

        driven.click("tab-albums");
        driven.settle();
        open_the_server(&mut driven);
        driven.settle();

        assert_eq!(driven.read(|root, _| root.pane), Pane::Server);
        assert_eq!(times_read(), 1, "a page read is not read again");

        open_the_server(&mut driven);
        driven.settle();

        assert_eq!(times_read(), 1, "the pane chosen again reads nothing");
    }

    #[gpui::test]
    fn a_service_that_keeps_no_songs_reads_its_first_page_at_once(cx: &mut TestAppContext) {
        let service = Arc::new(NotPlayed::default());
        let read = Arc::clone(&service.first_pages_read);
        let mut driven = Driven::serving(cx, vec![service], an_account());

        driven.until(|root, cx| matches!(root.server.read(cx).page(), Page::Read(_)));

        assert_eq!(read.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[gpui::test]
    fn a_service_that_keeps_songs_offers_a_keep_on_a_song_and_a_mix_and_a_press_queues_them(
        cx: &mut TestAppContext,
    ) {
        let folder = crate::driven::Folder::new();
        let mut driven = Driven::serving(
            cx,
            vec![Arc::new(NotPlayed {
                keeps: true,
                ..NotPlayed::default()
            })],
            an_account(),
        );
        let music = folder.path().to_path_buf();

        driven.cx.update(|_, cx| {
            gpui::GlobalContext::update_global::<crate::ResonateApp, _>(cx, |global, _| {
                global.music_folder = Some(music);
            });
        });
        the_mix_opened(&mut driven);

        assert!(driven.cx.debug_bounds("server-row-keep-0").is_some());

        driven.click("server-keep");

        let library = driven.read(|_, cx| Arc::clone(&cx.global::<crate::ResonateApp>().library));

        driven.until(|_, _| library.keeps_pending().is_ok_and(|queued| queued == 1));
        driven.until(|root, cx| root.library.read(cx).keeps_left().is_none());

        driven.click("server-row-keep-0");
        driven.settle();
        driven.until(|root, cx| root.library.read(cx).keeps_left().is_none());

        assert_eq!(library.keeps_pending().expect("a count"), 2);
    }

    #[gpui::test]
    fn a_mix_of_a_service_that_plays_no_song_opens_and_offers_nothing_to_play_or_queue(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::serving(cx, vec![Arc::new(NotPlayed::default())], an_account());

        open_the_server(&mut driven);
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 2),
        );
        driven.settle();

        assert!(driven.cx.debug_bounds("server-row-1").is_some());
        assert!(driven.cx.debug_bounds("server-row-play-1").is_none());

        driven.click("server-row-1");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Mix { .. })
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 1)
        });
        driven.settle();

        assert!(driven.cx.debug_bounds("server-row-0").is_some());

        for offered in [
            "server-play",
            "server-queue",
            "server-row-play-0",
            "server-row-next-0",
            "server-row-queue-0",
            "server-keep",
            "server-row-keep-0",
        ] {
            assert!(driven.cx.debug_bounds(offered).is_none(), "{offered}");
        }

        driven.click("server-row-0");
        driven.settle();

        assert!(driven.read(|root, cx| root.player.read(cx).queue().is_empty()));
    }

    const SONGS_A_STATION_GIVES: usize = 5;

    struct GoesOn {
        tones: Vec<std::path::PathBuf>,
        given: std::sync::atomic::AtomicUsize,
    }

    impl GoesOn {
        fn over(folder: &crate::driven::Folder, songs: usize) -> Self {
            Self {
                tones: (0..songs)
                    .map(|song| folder.tone(&format!("station-{song}.wav"), 1))
                    .collect(),
                given: std::sync::atomic::AtomicUsize::new(0),
            }
        }

        fn the_station() -> ServedAlbum {
            ServedAlbum {
                location: MediaLocation::from_uri("tidal:mix/ra.1").expect("a location"),
                name: "Jazz Station".to_owned(),
                artist: None,
                year: None,
                songs: None,
                cover: None,
            }
        }

        fn next_songs(&self) -> Vec<MediaLocation> {
            let from = self
                .given
                .fetch_add(SONGS_A_STATION_GIVES, std::sync::atomic::Ordering::SeqCst);
            self.tones
                .iter()
                .skip(from)
                .take(SONGS_A_STATION_GIVES)
                .map(MediaLocation::local)
                .collect()
        }
    }

    impl Serves for GoesOn {
        fn scheme(&self) -> &SourceId {
            Searched.scheme()
        }

        fn title(&self) -> &str {
            "Apple Music"
        }

        fn names(&self, location: &MediaLocation) -> bool {
            location.source() == self.scheme()
        }

        fn artists(&self) -> Result<Vec<ServedArtist>> {
            Ok(Vec::new())
        }

        fn first_page(&self) -> Result<ServedFound> {
            Ok(ServedFound {
                stations: vec![Self::the_station()],
                ..ServedFound::default()
            })
        }

        fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            Ok(Vec::new())
        }

        fn songs_of(&self, _: &MediaLocation) -> Result<Vec<ServedSong>> {
            Ok(self
                .next_songs()
                .into_iter()
                .map(|location| ServedSong {
                    location,
                    ..song("so-3", "Slow Water", 1)
                })
                .collect())
        }

        fn search(&self, _: &str) -> Result<ServedFound> {
            Ok(ServedFound::default())
        }

        fn expand(
            &self,
            _: &MediaLocation,
            _: &(dyn Fn() -> bool + Sync),
        ) -> Result<Vec<MediaLocation>> {
            Ok(self.next_songs())
        }

        fn goes_on(&self, _: &MediaLocation) -> bool {
            true
        }

        fn has_a_radio(&self) -> bool {
            true
        }

        fn radio(&self) -> Result<ServedRadio> {
            Ok(ServedRadio {
                live: vec![ServedAlbum {
                    location: MediaLocation::from_uri("tidal:mix/ra.9").expect("a location"),
                    name: "Apple Music 1".to_owned(),
                    ..Self::the_station()
                }],
                stations: vec![Self::the_station()],
                shows: Vec::new(),
            })
        }

        fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
            Searched.cover(&at("track/so-1"), None, 0)
        }
    }

    #[gpui::test]
    fn a_station_is_listed_apart_plays_what_its_page_lists_and_is_given_more_until_another_load(
        cx: &mut TestAppContext,
    ) {
        let folder = crate::driven::Folder::new();
        let station = GoesOn::over(&folder, 3 * SONGS_A_STATION_GIVES);
        let listed = station.tones[0].clone();
        let elsewhere = folder.tone("elsewhere.wav", 1);
        let mut driven = Driven::sounding(
            cx,
            Arc::new(resonate_engine::Sources::local()),
            vec![crate::driven::sink_named(
                1,
                "alsa_output.desk",
                "Desk speakers",
                true,
            )],
        );

        driven.served_by(vec![Arc::new(station)], an_account());
        open_the_server(&mut driven);
        driven.until(|root, cx| {
            matches!(
                root.server.read(cx).page(),
                Page::Read(rows)
                    if matches!(&rows[..], [Row::Heading("Stations"), Row::Station(_)])
            )
        });
        driven.settle();
        driven.click("server-row-1");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Station { .. })
                && matches!(
                    root.server.read(cx).page(),
                    Page::Read(rows) if rows.len() == SONGS_A_STATION_GIVES
                )
        });
        driven.settle();
        driven.click("server-play");
        driven.until(|root, cx| root.player.read(cx).state().queue_position == Some(0));

        let first = driven.read(|root, cx| root.player.read(cx).queue()[0].location.clone());

        assert_eq!(first, MediaLocation::local(&listed));

        driven.click("next");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2 * SONGS_A_STATION_GIVES);

        driven.play(&[elsewhere]);
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);
        driven.settle();
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue().len()),
            1
        );
    }

    #[gpui::test]
    fn radio_has_a_row_in_the_sidebar_where_a_service_has_one_and_a_live_channel_plays_at_a_press(
        cx: &mut TestAppContext,
    ) {
        let folder = crate::driven::Folder::new();
        let station = GoesOn::over(&folder, SONGS_A_STATION_GIVES);
        let mut driven = Driven::serving(cx, vec![Arc::new(Searched)], an_account());

        driven.settle();

        assert!(driven.cx.debug_bounds("tab-radio").is_none());

        driven.served_by(vec![Arc::new(Searched), Arc::new(station)], an_account());
        driven.settle();
        driven.click("tab-radio");
        driven.until(|root, cx| {
            root.pane == Pane::Server
                && *root.server.read(cx).place() == Place::Radio
                && matches!(
                    root.server.read(cx).page(),
                    Page::Read(rows) if matches!(
                        &rows[..],
                        [
                            Row::Heading("Stations"),
                            Row::Station(_),
                            Row::Heading("Live"),
                            Row::Broadcast(_),
                        ]
                    )
                )
        });
        driven.settle();
        driven.click("radio-cell-3");
        driven.until(|root, cx| !root.player.read(cx).queue().is_empty());

        assert!(driven.read(|root, cx| *root.server.read(cx).place() == Place::Radio));

        open_the_server(&mut driven);

        assert!(driven.read(|root, cx| *root.server.read(cx).place() == Place::Artists));
    }

    #[gpui::test]
    fn the_radio_stands_in_shelves_and_a_station_opens_as_a_page_under_its_cover(
        cx: &mut TestAppContext,
    ) {
        let folder = crate::driven::Folder::new();
        let station = GoesOn::over(&folder, SONGS_A_STATION_GIVES);
        let mut driven = Driven::serving(cx, vec![Arc::new(station)], an_account());

        driven.settle();
        driven.click("tab-radio");
        driven.until_drawn("radio-cell-3");

        let station = driven.bounds_of("radio-cell-1");
        let channel = driven.bounds_of("radio-cell-3");

        assert!(station.bottom() < channel.top());
        assert_eq!(station.left(), channel.left());

        driven.click("radio-cell-1");
        driven.until_drawn("server-row-1");

        let art = driven.bounds_of(kit::HERO_ART);
        let first = driven.bounds_of("server-row-0");

        assert!(
            driven.read(|root, cx| matches!(root.server.read(cx).place(), Place::Station { .. }))
        );
        assert!(art.bottom() <= first.top());
        assert!(driven.read(|root, cx| root.player.read(cx).queue().is_empty()));
    }

    #[gpui::test]
    fn play_on_a_stations_cover_plays_it_and_leaves_the_radio_open(cx: &mut TestAppContext) {
        let folder = crate::driven::Folder::new();
        let station = GoesOn::over(&folder, SONGS_A_STATION_GIVES);
        let mut driven = Driven::serving(cx, vec![Arc::new(station)], an_account());

        driven.settle();
        driven.click("tab-radio");
        driven.until_drawn("radio-play-1");
        driven.click("radio-play-1");
        driven.until(|root, cx| root.player.read(cx).queue().len() == SONGS_A_STATION_GIVES);

        assert!(driven.read(|root, cx| *root.server.read(cx).place() == Place::Radio));
    }

    #[gpui::test]
    fn two_services_are_chosen_between_in_the_pane_and_a_song_found_on_the_second_plays_from_it(
        cx: &mut TestAppContext,
    ) {
        let mut driven =
            Driven::serving(cx, vec![Arc::new(Held), Arc::new(Searched)], an_account());

        open_the_server(&mut driven);
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 1),
        );

        driven.click("served-service-1");
        driven.until(|root, cx| {
            root.server.read(cx).chosen() == 1
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.is_empty())
        });
        driven.root.update(&mut driven.cx, |root, cx| {
            root.server.update(cx, |server, cx| {
                server.open(
                    Place::Found {
                        words: "days".to_owned(),
                    },
                    cx,
                )
            });
        });
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 2),
        );
        driven.click("server-row-1");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        let queued = driven.read(|root, cx| root.player.read(cx).queue()[0].location.to_uri());
        let named = driven.read(|root, cx| {
            let server = root.server.read(cx);
            (
                server.names(&at("track/so-1")),
                server.names(&MediaLocation::from_uri("tidal:track/11").expect("a location")),
                server.titles(),
            )
        });

        assert_eq!(queued, "tidal:track/11");
        assert_eq!(
            named,
            (true, true, vec!["Subsonic".to_owned(), "TIDAL".to_owned()])
        );
    }

    #[gpui::test]
    fn more_services_than_fit_a_bar_are_chosen_from_a_menu(cx: &mut TestAppContext) {
        let mut driven = Driven::serving(
            cx,
            vec![
                Arc::new(Held),
                Arc::new(Searched),
                Arc::new(Favoured),
                Arc::new(NotPlayed::default()),
            ],
            an_account(),
        );

        open_the_server(&mut driven);
        driven.until(|root, cx| root.server.read(cx).titles().len() == 4);

        driven.click("served-service");
        driven.click("menu-entry-1");
        driven.until(|root, cx| root.server.read(cx).chosen() == 1);

        assert!(driven.read(|root, cx| !root.menu_is_open(cx)));
    }

    #[gpui::test]
    fn words_entered_in_the_services_search_are_asked_of_the_service_and_escape_clears_them(
        cx: &mut TestAppContext,
    ) {
        let mut driven =
            Driven::serving(cx, vec![Arc::new(Held), Arc::new(Searched)], an_account());

        open_the_server(&mut driven);
        driven.click("served-service-1");
        driven.until(|root, cx| root.server.read(cx).chosen() == 1);

        driven.click(SEARCH_ID);
        driven.cx.simulate_input("days");
        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Found { words } if words == "days")
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 2)
        });

        let left_the_field = driven.read(|root, cx| {
            let window_holds_it = root.focus.clone();
            (
                window_holds_it,
                root.services.read(cx).search.read(cx).text().to_owned(),
            )
        });
        let window_focused = driven
            .cx
            .update(|window, _| left_the_field.0.is_focused(window));

        driven.click(SEARCH_ID);
        driven.cx.simulate_input(" again");
        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        let cleared =
            driven.read(|root, cx| root.services.read(cx).search.read(cx).text().to_owned());

        assert_eq!(left_the_field.1, "days");
        assert!(window_focused);
        assert_eq!(cleared, "");
    }
}
