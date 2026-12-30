use std::{ops::Range, sync::Arc};

use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Pixels, Point, SharedString, Stateful,
    UniformListScrollHandle, Window, div, prelude::*, px, rgb, uniform_list,
};
use resonate_core::MediaLocation;
use resonate_engine::{Command, Placement, QueueItem, Unclaimed};

use crate::{
    ConnectAnswer, ConnectRefusal, Connecting, Drawn, Notice, Pane, ResonateApp, SettingsCategory,
    SoloistShown, format,
    icons::{self, Icon},
    served::{ServedSong, Serves},
    serving::{Failure, OwnList, Page, Place, Row, ServerModel, favourites_in},
    theme, toast,
    views::{
        browser::{controls_width, copy_names},
        field::{Field, Submitted},
        hint::Names,
        kit::{self, EndsInAnEllipsis as _, Reading as _, Tone},
        listing,
        menu::{self, Menu},
        root::{QueuePress, RootView, framed_cover, row},
        scrollbar::Scrollbars,
        spoken::{self, Spoken as _},
    },
    words,
};

const SEGMENTS_AT_MOST: usize = 3;

const SERVER_CONTROLS: usize = 4;

const LIST_NAME_ID: &str = "served-new-list";

const SEARCH_ID: &str = "served-search";

pub(crate) struct ServicesPane {
    pub(crate) search: Entity<Field>,
    pub(crate) list_name: Entity<Field>,
    pub(crate) adding: Option<ServedSong>,
    pub(crate) rows: UniformListScrollHandle,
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

        let list_name =
            cx.new(|cx| Field::new(words::served::new_playlist_placeholder, window, cx));

        cx.subscribe_in(&list_name, window, |this, _, _: &Submitted, window, cx| {
            this.make_the_list(window, cx);
        })
        .detach();

        Self {
            search,
            list_name,
            adding: None,
            rows: UniformListScrollHandle::new(),
            server,
            window_focus,
        }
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

    fn make_the_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.list_name.read(cx).text().trim().to_owned();
        let Some(song) = self.adding.clone() else {
            return;
        };
        let Some(serves) = self.server.read(cx).serves() else {
            return;
        };

        if name.is_empty() {
            return;
        }

        self.stop_naming_a_list(window, cx);

        let server = self.server.clone();
        let said = name.clone();

        cx.spawn(async move |_, cx| {
            let song = song.location;
            let added = cx
                .background_executor()
                .spawn(async move {
                    let list = serves.make_list(&name)?;

                    serves.add_to_list(&list, &[song])?;
                    Ok::<_, resonate_providers::Error>(list)
                })
                .await;

            cx.update(|cx| match added {
                Ok(list) => {
                    server.update(cx, |server, _| server.note_list_made(list, said.clone()));
                    toast::tell(
                        Notice::Done(words::served::added_to_playlist(said.as_str())),
                        cx,
                    );
                }

                Err(error) => {
                    tracing::warn!(%error, "the service did not make the playlist");
                    toast::tell(
                        Failure::of(&error).notice(words::served::could_not_edit_playlist),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(crate) fn stop_naming_a_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.adding = None;
        self.list_name.update(cx, |name, cx| name.clear(cx));
        window.focus(&self.window_focus, cx);
        cx.notify();
    }
}

impl RootView {
    pub(crate) fn server_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let model = self.server.read(cx);
        let place = model.place().clone();
        let page = model.page().clone();
        let way_back = model.way_back_name();
        let network = model.lists_the_network();

        let heading = self.server_heading(&place, &page, way_back, cx);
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
                Place::Artist { .. } | Place::Album { .. } | Place::Mix { .. } => kit::empty(
                    Icon::Server,
                    words::served::nothing_here(),
                    Some(words::served::nothing_here_more()),
                ),
            },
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

            (Place::Artists, Page::Read(rows)) if favourites_in(rows) => {
                words::served::favourites().to_owned()
            }

            _ => place.title(),
        };
        let away = place
            .location()
            .filter(|whole| self.server.read(cx).plays_away(whole))
            .cloned();
        let away_header = away
            .clone()
            .filter(|_| !matches!(place, Place::Artists | Place::Found { .. }));
        let playable = place
            .location()
            .filter(|whole| away.is_none() && self.server.read(cx).plays_songs(whole))
            .cloned();

        let mut actions = kit::actions();

        if let Some(whole) = away_header {
            actions = actions.child(self.play_away_button(whole, cx));
        }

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

        if let Some(star) = self.header_star(place, cx) {
            actions = actions.child(star);
        }

        if self.services.read(cx).adding.is_some() {
            actions = actions.child(self.list_name_field(cx));
        }

        actions = actions.child(self.server_search_field(cx));

        let model = self.server.read(cx);
        let titles = model.titles();
        let chosen = model.chosen();

        let chooser = (titles.len() > 1).then(|| self.service_chooser(&titles, chosen, cx));
        let eyebrow = match place {
            Place::Artists if chooser.is_some() => None,
            Place::Artists => Some(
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
            | Place::Found { .. } => Some(place.eyebrow().to_owned()),
        };

        let heading = kit::heading()
            .when_some(chooser, |heading, chooser| heading.child(chooser))
            .when_some(way_back, |heading, name| {
                heading.child(self.in_the_pane_ring(
                    kit::way_back("server-back", name, words::served::back_hint()),
                    |this, _, cx| {
                        this.server.update(cx, |server, cx| {
                            server.back(cx);
                        });
                        this.clear_the_services_search(cx);
                    },
                    cx,
                ))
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
        let context = match &place {
            Place::Album { location, .. } | Place::Mix { location, .. } => Some(location.clone()),
            Place::Artists | Place::Artist { .. } | Place::Found { .. } => None,
        };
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
                                    this.server_row(index, row, &rows, context.as_ref(), cx)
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
        context: Option<&MediaLocation>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(location) = row.location().cloned() else {
            return self.server_heading_row(row).into_any_element();
        };
        let cover = self.served_cover(&location, row, cx);
        let (title, by, figure) = describe(row);

        let said = spoken::joined([title.as_str(), by.as_deref().unwrap_or_default()]);

        let from = context.and_then(|_| songs_from(rows, index));
        let from_the_menu = from.clone();
        let pressed = row.clone();
        let menued = row.clone();
        let plays = self.server.read(cx).plays_songs(&location);
        let away = row.song().is_some() && self.server.read(cx).plays_away(&location);

        let press_does_nothing = row.song().is_some() && !plays && !away;
        let pressed_in = context.cloned();
        let song_number = row
            .song()
            .and_then(|song| song.track)
            .map(|track| SharedString::from(track.to_string()));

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
                Row::Song(_) if away => words::served::play_away_hint(),
                Row::Song(_) if !plays => words::served::not_played_here_hint(),
                Row::Song(_) => words::served::play_this_hint(),

                Row::Heading(_) | Row::Artist(_) | Row::Album(_) | Row::Mix(_) => {
                    words::served::open_hint()
                }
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
                if press_does_nothing {
                    return;
                }
                match (&pressed, away) {
                    (Row::Song(song), true) => {
                        this.play_a_song_away(song.location.clone(), pressed_in.clone(), cx);
                    }

                    _ => this.press_a_row_of_the_server(pressed.clone(), from.clone(), cx),
                }
            }));

        let framed = row_frame()
            .id(("server-row-frame", index))
            .group(crate::views::playlists::ROW_GROUP)
            .when(!press_does_nothing, |row| {
                row.hover(|row| row.bg(rgb(theme::hover())))
            })
            .child(open)
            .child(self.server_controls(index, row, context, cx))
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
        row: &Row,
        context: Option<&MediaLocation>,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(location) = row.location().cloned() else {
            return div();
        };
        let favourite = row.song().cloned();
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
        let away = self.server.read(cx).plays_away(&location);

        let plays = self.server.read(cx).plays_songs(&location) && !away;
        let playing = location.clone();
        let next = location.clone();
        let queued = location.clone();

        let listing = row
            .song()
            .filter(|song| self.server.read(cx).edits_lists(&song.location))
            .cloned()
            .map(|song| self.add_to_playlist_button(index, song, cx));
        let removing = row
            .song()
            .zip(context)
            .filter(|(_, list)| self.server.read(cx).is_an_own_list(list))
            .map(|(song, list)| (song.location.clone(), list.clone()))
            .map(|(song, list)| {
                self.in_the_pane_ring(
                    kit::icon_button(
                        ("server-row-remove", index),
                        Icon::Minus,
                        words::served::remove_from_playlist_hint(),
                    ),
                    move |this, _, cx| this.take_a_song_out_of(list.clone(), song.clone(), cx),
                    cx,
                )
            });

        let mut slots = usize::from(keep.is_some())
            + usize::from(listing.is_some())
            + usize::from(removing.is_some());

        let controls = self
            .row_controls(("server-controls", index), cx)
            .children(listing)
            .children(removing)
            .children(keep);

        let controls = if away {
            let is_a_song = row.song().is_some();
            let whole_row = matches!(row, Row::Album(_) | Row::Mix(_));
            let context = context.cloned();

            if !soloist_is_ready(cx) && (is_a_song || whole_row) {
                slots += 1;
                controls.child(self.in_the_pane_ring(
                    kit::icon_button(
                        ("server-row-set-up", index),
                        Icon::Settings,
                        words::served::set_up_soloist_hint(),
                    ),
                    |this, _, cx| this.open_the_spotify_settings(cx),
                    cx,
                ))
            } else if is_a_song {
                slots += 3;
                controls
                    .child(self.in_the_pane_ring(
                        kit::icon_button(
                            ("server-row-play", index),
                            Icon::Play,
                            words::served::play_away_hint(),
                        ),
                        move |this, _, cx| {
                            this.play_a_song_away(playing.clone(), context.clone(), cx);
                        },
                        cx,
                    ))
                    .child(self.in_the_pane_ring(
                        kit::icon_button(
                            ("server-row-next", index),
                            Icon::QueueNext,
                            words::served::play_next_away_hint(),
                        ),
                        move |this, _, cx| this.enqueue_away(next.clone(), cx),
                        cx,
                    ))
                    .child(self.in_the_pane_ring(
                        kit::icon_button(
                            ("server-row-queue", index),
                            Icon::QueueLast,
                            words::served::queue_away_hint(),
                        ),
                        move |this, _, cx| this.enqueue_away(queued.clone(), cx),
                        cx,
                    ))
            } else if whole_row {
                slots += 1;
                controls.child(self.in_the_pane_ring(
                    kit::icon_button(
                        ("server-row-play", index),
                        Icon::Play,
                        words::served::play_away_hint(),
                    ),
                    move |this, _, cx| this.play_away(playing.clone(), None, cx),
                    cx,
                ))
            } else {
                controls
            }
        } else if plays {
            slots += 3;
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
        } else {
            controls
        };

        div()
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .justify_at_the_end()
            .w(px(controls_width(SERVER_CONTROLS.max(slots))))
            .child(controls)
    }

    fn add_to_playlist_button(
        &self,
        index: usize,
        song: ServedSong,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.in_the_pane_ring_at(
            kit::icon_button(
                ("server-row-list", index),
                Icon::Playlists,
                words::served::add_to_playlist_hint(),
            ),
            move |this, at, cx| {
                let lists = this.server.read(cx).own_lists().to_vec();
                let menu = playlists_menu(at, &lists, &song);

                this.open_a_menu(menu, cx);
            },
            cx,
        )
    }

    fn play_away_button(&self, whole: MediaLocation, cx: &mut Context<Self>) -> Stateful<Div> {
        let ready = soloist_is_ready(cx);
        let (id, icon, label, saying) = if ready {
            (
                "server-play",
                Icon::Play,
                words::served::play(),
                words::served::play_away_hint(),
            )
        } else {
            (
                "server-set-up",
                Icon::Settings,
                words::served::set_up_soloist_to_play(),
                words::served::set_up_soloist_hint(),
            )
        };

        self.in_the_pane_ring(
            kit::button(id, Some(icon), label, saying, Tone::Primary),
            move |this, _, cx| this.play_away(whole.clone(), None, cx),
            cx,
        )
    }

    fn header_star(&self, place: &Place, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (Place::Album { location, .. } | Place::Artist { location, .. }) = place else {
            return None;
        };
        let model = self.server.read(cx);

        if !model.keeps_favourites(location) {
            return None;
        }

        let favoured = model.known_favourite(location)?;
        let saying = if favoured {
            words::browser::unfavour_hint()
        } else {
            words::browser::favour_hint()
        };
        let which = SharedString::from(location.to_uri());
        let location = location.clone();

        Some(self.in_the_pane_ring(
            kit::star("server-header-favourite", favoured, which, saying),
            move |this, _, cx| this.favour_a_served_header(location.clone(), cx),
            cx,
        ))
    }

    fn list_name_field(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        kit::framed_field(LIST_NAME_ID, false)
            .w(theme::width(theme::picker_width()))
            .child(self.services.read(cx).list_name.clone())
    }

    pub(crate) fn open_the_spotify_settings(&mut self, cx: &mut Context<Self>) {
        self.set_pane(Pane::Settings, cx);
        self.show_settings(SettingsCategory::Online, cx);
    }

    fn name_a_list_for(&mut self, song: ServedSong, window: &mut Window, cx: &mut Context<Self>) {
        self.services.update(cx, |pane, cx| {
            pane.adding = Some(song);
            pane.list_name.update(cx, |name, cx| {
                name.clear(cx);
                name.take_focus(window, cx);
            });
            cx.notify();
        });
        cx.notify();
    }

    fn play_a_song_away(
        &mut self,
        song: MediaLocation,
        context: Option<MediaLocation>,
        cx: &mut Context<Self>,
    ) {
        match context {
            Some(whole) => self.play_away(whole, Some(song), cx),
            None => self.play_away(song, None, cx),
        }
    }

    fn play_away(
        &mut self,
        what: MediaLocation,
        from: Option<MediaLocation>,
        cx: &mut Context<Self>,
    ) {
        self.ask_connect(move |connecting| connecting.play(&what, from.as_ref()), cx);
    }

    fn enqueue_away(&mut self, song: MediaLocation, cx: &mut Context<Self>) {
        self.ask_connect(move |connecting| connecting.enqueue(&song), cx);
    }

    fn ask_connect(
        &mut self,
        ask: impl FnOnce(&dyn Connecting) -> ConnectAnswer + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let connecting = cx.global::<ResonateApp>().connecting.clone();

        let Some(connecting) = connecting.filter(|_| soloist_is_ready(cx)) else {
            self.open_the_spotify_settings(cx);
            return;
        };

        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move { ask(connecting.as_ref()) })
                .await;
            let _ = this.update(cx, |this, cx| this.connect_answered(answer, cx));
        })
        .detach();
    }

    pub(crate) fn connect_answered(&mut self, answer: ConnectAnswer, cx: &mut Context<Self>) {
        match answer {
            Ok(()) => {}
            Err(ConnectRefusal::SignInAgain) => self.report(
                Notice::SignInAgain(words::served::sign_in_again().to_owned()),
                cx,
            ),
            Err(ConnectRefusal::NotPaired) => self.open_the_spotify_settings(cx),
            Err(ConnectRefusal::NotTaken) => self.report(
                Notice::Trouble(words::served::could_not_play_away().to_owned()),
                cx,
            ),
        }
    }

    fn add_a_song_to(&mut self, list: OwnList, song: MediaLocation, cx: &mut Context<Self>) {
        self.edit_a_list(
            list.location.clone(),
            song,
            true,
            Some(words::served::added_to_playlist(list.name.as_str())),
            cx,
        );
    }

    fn take_a_song_out_of(
        &mut self,
        list: MediaLocation,
        song: MediaLocation,
        cx: &mut Context<Self>,
    ) {
        self.edit_a_list(
            list,
            song,
            false,
            Some(words::served::removed_from_playlist().to_owned()),
            cx,
        );
    }

    fn edit_a_list(
        &mut self,
        list: MediaLocation,
        song: MediaLocation,
        adding: bool,
        told: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(serves) = self.server.read(cx).serves() else {
            return;
        };

        cx.spawn(async move |this, cx| {
            let edited = cx
                .background_executor()
                .spawn(async move {
                    if adding {
                        serves.add_to_list(&list, &[song])
                    } else {
                        serves.remove_from_list(&list, &[song])
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| match edited {
                Ok(()) => {
                    if let Some(told) = told {
                        this.report(Notice::Done(told), cx);
                    }

                    if !adding {
                        this.server.update(cx, |server, cx| server.read_again(cx));
                    }
                }

                Err(error) => {
                    tracing::warn!(%error, "the service did not change the playlist");
                    this.report(
                        Failure::of(&error).notice(words::served::could_not_edit_playlist),
                        cx,
                    );
                }
            });
        })
        .detach();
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
            Row::Song(song) => match from {
                Some((locations, start)) => self.play_served(locations, start, cx),
                None => self.play_served(vec![song.location], 0, cx),
            },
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

        let queued = (server.plays_songs(&location) && !server.plays_away(&location))
            .then(|| location.clone());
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
            Row::Heading(_) | Row::Mix(_) | Row::Song(_) => None,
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
        let favoured = !self.server.read(cx).is_favoured(&song);

        self.keep_a_favourite(
            song.location,
            favoured,
            |serves, location, favoured| serves.favour(location, favoured),
            cx,
        );
    }

    fn favour_a_served_header(&mut self, location: MediaLocation, cx: &mut Context<Self>) {
        let Some(known) = self.server.read(cx).known_favourite(&location) else {
            return;
        };
        let favoured = !known;

        self.keep_a_favourite(
            location,
            favoured,
            |serves, location, favoured| serves.favour_named(location, favoured),
            cx,
        );
    }

    fn keep_a_favourite(
        &mut self,
        location: MediaLocation,
        favoured: bool,
        ask: impl Fn(&dyn Serves, &MediaLocation, bool) -> resonate_providers::Result<()>
        + Send
        + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(serves) = self.server.read(cx).serves() else {
            return;
        };

        self.server.update(cx, |server, cx| {
            server.note_favoured(location.clone(), favoured);
            cx.notify();
        });
        cx.spawn(async move |this, cx| {
            let kept = {
                let location = location.clone();
                cx.background_executor()
                    .spawn(async move { ask(serves.as_ref(), &location, favoured) })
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
                    Failure::of(&error).notice(words::served::favourite_unchanged),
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

    pub(crate) fn play_what_the_server_holds(
        &mut self,
        named: MediaLocation,
        cx: &mut Context<Self>,
    ) {
        self.with_the_songs_of(QueuePress::Plays, named, cx, |this, songs, cx| {
            this.play_served(songs, 0, cx);
        });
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
        let Some(serves) = model.serves() else {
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
                    this.report(Failure::of(&error).notice(words::served::unread), cx);
                }
            },
        );
    }
}

fn soloist_is_ready(cx: &App) -> bool {
    cx.global::<ResonateApp>()
        .connecting
        .as_ref()
        .is_some_and(|connecting| matches!(connecting.shown().soloist, SoloistShown::Ready { .. }))
}

fn playlists_menu(at: Point<Pixels>, lists: &[OwnList], song: &ServedSong) -> Menu {
    let named = song.clone();

    lists
        .iter()
        .fold(Menu::at(at), |menu, list| {
            let list = list.clone();
            let adding = song.location.clone();

            menu.does(Icon::Playlists, list.name.clone(), move |this, _, cx| {
                this.add_a_song_to(list.clone(), adding.clone(), cx);
            })
        })
        .apart()
        .does(
            Icon::Plus,
            words::served::new_playlist(),
            move |this, window, cx| this.name_a_list_for(named.clone(), window, cx),
        )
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
        Row::Mix(mix) => (mix.name.clone(), mix.artist.clone(), None),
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
        Place::Album { .. } | Place::Mix { .. } | Place::Found { .. } => counted_in(rows, place),
    }
}

fn counted_in(rows: &[Row], place: &Place) -> String {
    let count = |matching: fn(&Row) -> bool| rows.iter().filter(|row| matching(row)).count();
    match place {
        Place::Artists if !favourites_in(rows) => {
            words::served::artists(count(|row| matches!(row, Row::Artist(_))))
        }

        Place::Artist { .. } => words::served::albums(count(|row| matches!(row, Row::Album(_)))),

        Place::Album { .. } | Place::Mix { .. } => {
            words::served::songs(count(|row| matches!(row, Row::Song(_))))
        }

        Place::Artists | Place::Found { .. } => format!(
            "{} · {} · {} · {}",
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

            Row::Heading(_) | Row::Artist(_) | Row::Album(_) | Row::Mix(_) => {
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
        Row::Mix(mix) => (Some(mix.name.clone()), None, None),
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
        served::{ServedAlbum, ServedArtist, ServedCover, ServedFound, Serves},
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

    type Log = Arc<parking_lot::Mutex<Vec<String>>>;

    fn spotify_uri(key: &str) -> MediaLocation {
        MediaLocation::from_uri(&format!("spotify:{key}")).expect("a location")
    }

    fn spotify_song(key: &str, title: &str) -> ServedSong {
        ServedSong {
            location: spotify_uri(key),
            favourite: Some(true),
            ..song("sp-1", title, 1)
        }
    }

    struct Away {
        log: Log,
        refuses: bool,
        known: Option<bool>,
    }

    impl Away {
        fn refusing(&self) -> Result<()> {
            if self.refuses {
                return Err(Error::NotGranted {
                    provider: self.scheme().clone(),
                    op: ProviderOp::List,
                    scope: "playlist-modify-private",
                });
            }
            Ok(())
        }
    }

    impl Serves for Away {
        fn scheme(&self) -> &SourceId {
            static SPOTIFY: std::sync::LazyLock<SourceId> =
                std::sync::LazyLock::new(|| SourceId::new("spotify").expect("a source"));
            &SPOTIFY
        }

        fn title(&self) -> &str {
            "Spotify"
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
                    location: spotify_uri("album/a1"),
                    name: "Low Tide".to_owned(),
                    artist: None,
                    year: None,
                    songs: None,
                    cover: None,
                }],
                mixes: vec![ServedAlbum {
                    location: spotify_uri("mix/playlist:p1"),
                    name: "Mine".to_owned(),
                    artist: None,
                    year: None,
                    songs: None,
                    cover: None,
                }],
                songs: vec![spotify_song("track/t9", "Liked")],
                ..ServedFound::default()
            })
        }

        fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
            Ok(Vec::new())
        }

        fn songs_of(&self, _: &MediaLocation) -> Result<Vec<ServedSong>> {
            Ok(vec![spotify_song("track/t1", "First")])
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

        fn plays_away(&self) -> bool {
            true
        }

        fn edits_lists(&self) -> bool {
            true
        }

        fn is_favoured(&self, _: &MediaLocation) -> Result<Option<bool>> {
            Ok(self.known)
        }

        fn favour_named(&self, named: &MediaLocation, favoured: bool) -> Result<()> {
            self.log
                .lock()
                .push(format!("favour {} {favoured}", named.to_uri()));
            Ok(())
        }

        fn make_list(&self, name: &str) -> Result<MediaLocation> {
            self.refusing()?;
            self.log.lock().push(format!("make {name}"));
            Ok(spotify_uri("mix/playlist:new"))
        }

        fn add_to_list(&self, list: &MediaLocation, songs: &[MediaLocation]) -> Result<()> {
            self.refusing()?;
            self.log
                .lock()
                .push(format!("add {} {}", list.to_uri(), songs[0].to_uri()));
            Ok(())
        }

        fn remove_from_list(&self, list: &MediaLocation, songs: &[MediaLocation]) -> Result<()> {
            self.log
                .lock()
                .push(format!("remove {} {}", list.to_uri(), songs[0].to_uri()));
            Ok(())
        }

        fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
            Err(Error::Unreadable {
                provider: self.scheme().clone(),
                op: ProviderOp::Cover,
            })
        }
    }

    struct Soloist {
        log: Log,
        ready: bool,
        refusal: Option<ConnectRefusal>,
    }

    impl Soloist {
        fn answer(&self) -> ConnectAnswer {
            self.refusal.map_or(Ok(()), Err)
        }
    }

    impl crate::Connecting for Soloist {
        fn shown(&self) -> crate::ConnectShown {
            crate::ConnectShown::resting(if self.ready {
                crate::SoloistShown::Ready {
                    build: None,
                    expires: None,
                }
            } else {
                crate::SoloistShown::Stopped
            })
        }

        fn press(&self, _: crate::ConnectKey) -> ConnectAnswer {
            Err(ConnectRefusal::NotTaken)
        }

        fn play(&self, what: &MediaLocation, from: Option<&MediaLocation>) -> ConnectAnswer {
            self.log.lock().push(format!(
                "play {} {:?}",
                what.to_uri(),
                from.map(MediaLocation::to_uri)
            ));
            self.answer()
        }

        fn enqueue(&self, song: &MediaLocation) -> ConnectAnswer {
            self.log.lock().push(format!("enqueue {}", song.to_uri()));
            self.answer()
        }

        fn fetch(&self) -> bool {
            false
        }

        fn start(&self) -> bool {
            false
        }
    }

    struct Setup {
        ready: bool,
        refuses: bool,
        refusal: Option<ConnectRefusal>,
        known: Option<bool>,
    }

    impl Default for Setup {
        fn default() -> Self {
            Self {
                ready: true,
                refuses: false,
                refusal: None,
                known: Some(false),
            }
        }
    }

    fn spotify_driven(cx: &mut TestAppContext, ready: bool, refuses: bool) -> (Driven, Log, Log) {
        spotify_driven_with(
            cx,
            Setup {
                ready,
                refuses,
                ..Setup::default()
            },
        )
    }

    fn spotify_driven_with(cx: &mut TestAppContext, setup: Setup) -> (Driven, Log, Log) {
        let service_log = Log::default();
        let connect_log = Log::default();
        let mut driven = Driven::serving(
            cx,
            vec![Arc::new(Away {
                log: Arc::clone(&service_log),
                refuses: setup.refuses,
                known: setup.known,
            })],
            an_account(),
        );
        let connecting: Arc<dyn crate::Connecting> = Arc::new(Soloist {
            log: Arc::clone(&connect_log),
            ready: setup.ready,
            refusal: setup.refusal,
        });

        driven.cx.update(|_, cx| {
            gpui::BorrowAppContext::update_global::<crate::ResonateApp, _>(cx, |global, _| {
                global.connecting = Some(connecting);
            });
        });
        open_the_server(&mut driven);
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 6),
        );
        driven.settle();
        (driven, service_log, connect_log)
    }

    fn the_album_opened(driven: &mut Driven) {
        driven.click("server-row-1");
        driven.until(|root, cx| {
            matches!(root.server.read(cx).place(), Place::Album { .. })
                && matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 1)
        });
        driven.settle();
    }

    #[gpui::test]
    fn playing_a_spotify_song_plays_its_album_from_that_song_on_spotify_and_leaves_the_queue_alone(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, _, played) = spotify_driven(cx, true, false);

        driven.click("server-row-play-5");
        driven.until(|_, _| played.lock().len() == 1);
        the_album_opened(&mut driven);
        driven.click("server-row-play-0");
        driven.until(|_, _| played.lock().len() == 2);
        driven.click("server-row-next-0");
        driven.until(|_, _| played.lock().len() == 3);
        driven.click("server-row-queue-0");
        driven.until(|_, _| played.lock().len() == 4);
        driven.click("server-play");
        driven.until(|_, _| played.lock().len() == 5);

        assert_eq!(
            *played.lock(),
            [
                "play spotify:track/t9 None",
                "play spotify:album/a1 Some(\"spotify:track/t1\")",
                "enqueue spotify:track/t1",
                "enqueue spotify:track/t1",
                "play spotify:album/a1 None",
            ]
        );
        assert!(driven.queue().is_empty());
        assert!(!driven.cx.debug_bounds("server-queue").is_some());
    }

    #[gpui::test]
    fn a_song_played_away_with_soloist_not_ready_offers_to_set_it_up(cx: &mut TestAppContext) {
        let (mut driven, _, played) = spotify_driven(cx, false, false);

        assert!(driven.cx.debug_bounds("server-row-set-up-5").is_some());
        assert!(driven.cx.debug_bounds("server-row-play-5").is_none());

        driven.click("server-row-set-up-5");
        driven.settle();

        assert!(played.lock().is_empty());
        assert_eq!(driven.read(|root, _| root.pane), crate::Pane::Settings);
    }

    #[gpui::test]
    fn an_album_header_heart_favours_the_album(cx: &mut TestAppContext) {
        let (mut driven, kept, _) = spotify_driven(cx, true, false);

        the_album_opened(&mut driven);
        driven.click("server-header-favourite");
        driven.until(|_, _| kept.lock().len() == 1);
        driven.settle();
        driven.click("server-header-favourite");
        driven.until(|_, _| kept.lock().len() == 2);

        assert_eq!(
            *kept.lock(),
            [
                "favour spotify:album/a1 true",
                "favour spotify:album/a1 false"
            ]
        );
    }

    #[gpui::test]
    fn a_song_is_added_to_a_new_playlist_named_by_the_listener(cx: &mut TestAppContext) {
        let (mut driven, kept, _) = spotify_driven(cx, true, false);

        driven.click("server-row-list-5");
        driven.settle();
        driven.click("menu-entry-2");
        driven.settle();
        driven.cx.simulate_input("Road");
        driven.cx.simulate_keystrokes("enter");
        driven.until(|_, _| kept.lock().len() == 2);

        assert_eq!(
            *kept.lock(),
            [
                "make Road",
                "add spotify:mix/playlist%3Anew spotify:track/t9"
            ]
        );
    }

    #[gpui::test]
    fn a_song_is_added_to_one_of_the_accounts_own_playlists_and_taken_out_of_one_opened(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, kept, _) = spotify_driven(cx, true, false);

        driven.click("server-row-list-5");
        driven.settle();
        driven.click("menu-entry-0");
        driven.until(|_, _| kept.lock().len() == 1);

        driven.click("server-row-3");
        driven.until(|root, cx| matches!(root.server.read(cx).place(), Place::Mix { .. }));
        driven.until(
            |root, cx| matches!(root.server.read(cx).page(), Page::Read(rows) if rows.len() == 1),
        );
        driven.settle();
        driven.click("server-row-remove-0");
        driven.until(|_, _| kept.lock().len() == 2);

        assert_eq!(
            *kept.lock(),
            [
                "add spotify:mix/playlist%3Ap1 spotify:track/t9",
                "remove spotify:mix/playlist%3Ap1 spotify:track/t1"
            ]
        );
    }

    #[test]
    fn a_metered_refusal_is_told_apart_from_a_server_that_could_not_be_read() {
        let metered = Error::Metered {
            provider: SourceId::new("spotify").expect("a source"),
            op: ProviderOp::Search,
        };

        assert_eq!(Failure::of(&metered), Failure::Metered);
        assert_ne!(Failure::Metered.says(), Failure::Unreadable.says());
        assert!(matches!(
            Failure::Metered.notice(words::served::unread),
            Notice::Trouble(_)
        ));
    }

    #[test]
    fn a_write_spotify_did_not_grant_is_told_apart_and_names_no_server_trouble() {
        let source = SourceId::new("spotify").expect("a source");
        let refused = Error::NotGranted {
            provider: source,
            op: ProviderOp::Favourite,
            scope: "user-library-modify",
        };

        assert_eq!(Failure::of(&refused), Failure::SignInAgain);
        assert!(matches!(
            Failure::of(&refused).notice(words::served::unread),
            Notice::SignInAgain(_)
        ));
    }

    #[gpui::test]
    fn a_write_spotify_did_not_grant_asks_to_sign_in_again(cx: &mut TestAppContext) {
        let (mut driven, _, _) = spotify_driven(cx, true, true);

        driven.click("server-row-list-5");
        driven.settle();
        driven.click("menu-entry-2");
        driven.settle();
        driven.cx.simulate_input("Road");
        driven.cx.simulate_keystrokes("enter");
        driven.until_said(|said| said.contains("Sign in to Spotify again"));
    }

    #[gpui::test]
    fn a_play_spotify_refuses_for_want_of_a_grant_asks_to_sign_in_again(cx: &mut TestAppContext) {
        let (mut driven, _, _) = spotify_driven_with(
            cx,
            Setup {
                refusal: Some(ConnectRefusal::SignInAgain),
                ..Setup::default()
            },
        );

        driven.click("server-row-play-5");
        driven.until_said(|said| said.contains("Sign in to Spotify again"));

        assert!(driven.cx.debug_bounds("toast-action").is_some());
    }

    #[gpui::test]
    fn a_play_refused_for_want_of_a_pairing_opens_the_settings_and_one_not_taken_is_told(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, _, _) = spotify_driven_with(
            cx,
            Setup {
                refusal: Some(ConnectRefusal::NotPaired),
                ..Setup::default()
            },
        );

        driven.click("server-row-play-5");
        driven.until(|root, _| root.pane == crate::Pane::Settings);

        let (mut driven, _, _) = spotify_driven_with(
            cx,
            Setup {
                refusal: Some(ConnectRefusal::NotTaken),
                ..Setup::default()
            },
        );

        driven.click("server-row-play-5");
        driven.until_said(|said| said.contains("did not take"));
    }

    #[gpui::test]
    fn a_saved_albums_heart_is_drawn_full_and_none_is_drawn_before_it_is_known(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, _, _) = spotify_driven_with(
            cx,
            Setup {
                known: Some(true),
                ..Setup::default()
            },
        );

        the_album_opened(&mut driven);
        driven.until(|root, cx| {
            let location = spotify_uri("album/a1");
            root.server.read(cx).known_favourite(&location) == Some(true)
        });
        driven.settle();

        assert!(driven.cx.debug_bounds("server-header-favourite").is_some());

        let (mut unknown, _, _) = spotify_driven_with(
            cx,
            Setup {
                known: None,
                ..Setup::default()
            },
        );

        the_album_opened(&mut unknown);
        unknown.settle();

        assert!(unknown.cx.debug_bounds("server-header-favourite").is_none());
    }

    #[test]
    fn the_sign_in_toast_names_its_action_aloud_and_a_plain_one_does_not() {
        let told = Notice::SignInAgain(words::served::sign_in_again().to_owned());
        let plain = Notice::Trouble("Nothing".to_owned());

        assert!(toast::said_aloud(&told, 1).contains(words::served::sign_in_again_action()));
        assert_eq!(toast::said_aloud(&plain, 1), "Nothing");
    }

    #[gpui::test]
    fn the_sign_in_toasts_button_opens_the_spotify_settings(cx: &mut TestAppContext) {
        let (mut driven, _, _) = spotify_driven(cx, true, true);

        driven.click("server-row-list-5");
        driven.settle();
        driven.click("menu-entry-2");
        driven.settle();
        driven.cx.simulate_input("Road");
        driven.cx.simulate_keystrokes("enter");
        driven.until_said(|said| said.contains("Sign in to Spotify again"));
        driven.until_drawn("toast-action");
        driven.click("toast-action");
        driven.until(|root, _| root.pane == crate::Pane::Settings);
    }
}
