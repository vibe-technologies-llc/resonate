use std::time::{Duration, SystemTime};

use gpui::{
    Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, prelude::*, px, rgb,
};
use resonate_core::{AlbumId, ArtistId};
use resonate_library::{ArtistDetail, ArtistTotals, Favoured, Measured, ReleaseDetail};
use smallvec::smallvec;

use super::{
    artists::portrait_frame,
    menus::{AlbumMenu, ArtistMenu, album_menu_of, artist_menu_of},
    pressings::pressings,
    record::{genre_names, heard_on, is_matched, record_of, service_names},
};
use crate::{
    Drawn, LibraryModel, Portrayed, ResonateApp, Selection, format,
    icons::Icon,
    theme,
    views::{
        hint::Names,
        kit,
        kit::{KeepsItsWidth, Reading as _, Tone},
        listing,
        listing::Pictured,
        menu,
        missing::MissingShows,
        playlists::Naming,
        root::{Magnified, Pane, RootView},
        sorting::Ordered,
        spoken::Spoken,
    },
    words,
};

const HERO_GENRES_SHOWN: usize = 4;

impl RootView {
    pub(super) fn heading(&self, cx: &mut Context<Self>) -> Div {
        if let Some(searched) = self.search_heading(cx) {
            return searched;
        }

        let heading = match self.library.read(cx).selection() {
            Selection::Everything => self.library_heading(cx),
            Selection::Album(id) => self.album_page_heading(id, cx),
            Selection::Artist(id) => self.artist_page_heading(id, cx),
        };

        self.under_the_heading(heading, cx)
    }

    fn under_the_heading(&self, heading: Div, cx: &mut Context<Self>) -> Div {
        let library = self.library.read(cx);
        let reads = match library.narrows_the_page() {
            true => library.search().reads(),
            false => Vec::new(),
        };
        let naming = self
            .sheets
            .read(cx)
            .naming()
            .filter(|naming| naming.is_a_search());
        let narrowing = self.narrowing_the_page(cx);

        heading
            .when(!reads.is_empty() || narrowing.is_some(), |heading| {
                heading.child(
                    div()
                        .flex_in_reading_order()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .when(!reads.is_empty(), |row| row.child(listing::reads(&reads)))
                        .when_some(narrowing, Div::child),
                )
            })
            .when_some(naming, |heading, naming| {
                heading.child(self.naming_row(naming, cx))
            })
    }

    fn narrowing_the_page(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let library = self.library.read(cx);

        if !library.words_wait_beside_the_page() {
            return None;
        }

        let narrows = library.narrows_the_page();
        let on_artist = matches!(library.selection(), Selection::Artist(_));
        let button = match narrows {
            true => kit::button(
                "show-the-whole-page",
                Some(Icon::Close),
                words::browser::show_the_whole_page(),
                words::browser::show_the_whole_page_hint(),
                Tone::Ghost,
            ),
            false => kit::button(
                "narrow-by-the-search",
                Some(Icon::Search),
                words::browser::narrow_by_the_search(library.query()),
                words::browser::narrow_by_the_search_hint(),
                Tone::Ghost,
            ),
        };

        Some(self.in_the_pane_ring(
            button,
            move |this, _, cx| {
                if on_artist && !narrows {
                    this.shows.artist = ArtistShows::Tracks;
                }

                this.library
                    .update(cx, |library, cx| library.narrow_the_page(!narrows, cx));
            },
            cx,
        ))
    }

    fn library_heading(&self, cx: &mut Context<Self>) -> Div {
        let library = self.library.read(cx);
        let searching = !library.query().is_empty();
        let naming = self
            .sheets
            .read(cx)
            .naming()
            .filter(|naming| naming.is_a_search());
        let adding_to = self.adding_songs_to;

        let target = adding_to.and_then(|id| library.saved_playlist(id));
        let title = target.map_or_else(
            || words::browser::all_tracks().to_owned(),
            |playlist| words::browser::add_songs_to(playlist.name.as_str()),
        );
        let under = target.map_or_else(
            || summary(library.listed(), None),
            |playlist| words::browser::choose_tracks_to_add_to(playlist.name.as_str()),
        );

        let sung = self.sung_offer(Tone::Ghost, cx);
        let actions = kit::actions()
            .when_some(adding_to, |bar, _| {
                bar.child(self.in_the_pane_ring(
                    kit::button(
                        "finish-adding-songs",
                        Some(Icon::Back),
                        words::browser::done(),
                        words::playlists::finish_adding_hint(),
                        Tone::Ghost,
                    ),
                    |this, _, cx| this.finish_adding_songs(cx),
                    cx,
                ))
            })
            .when(adding_to.is_none(), |bar| {
                bar.when_some(sung, |bar, sung| bar.child(sung))
                    .when(searching && naming.is_none(), |bar| {
                        bar.child(self.in_the_pane_ring(
                            kit::button(
                                "save-search",
                                Some(Icon::Search),
                                words::browser::save_this_search(),
                                words::playlists::save_search_hint(),
                                Tone::Ghost,
                            ),
                            |this, window, cx| {
                                this.name_a_playlist(Naming::Query(None), window, cx);
                            },
                            cx,
                        ))
                    })
                    .child(self.shuffle_all(cx))
                    .child(self.play_all(cx))
                    .child(self.orders_a_listing("order-tracks", Ordered::Tracks, cx))
            });

        kit::heading().child(
            kit::heading_row()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(theme::heading_name()))
                        .gap_1()
                        .when(adding_to.is_some(), |column| {
                            column.child(kit::eyebrow(words::browser::add_songs_label()))
                        })
                        .child(kit::title(title))
                        .child(kit::subtitle(under)),
                )
                .child(actions),
        )
    }

    fn album_page_heading(&self, id: AlbumId, cx: &mut Context<Self>) -> Div {
        let library = self.library.read(cx);
        let album = library.album_of(id);
        let release = library.release();
        let title = SharedString::from(album.map_or_else(
            || words::browser::unnamed_album(id.to_string()),
            |album| album.title.clone(),
        ));
        let owner = album.and_then(|album| {
            album
                .artist_id
                .zip(album.artist.clone().map(SharedString::from))
        });
        let listed = library.listed();
        let has_held_tracks = listed.rows > 0;
        let under = summary(listed, album.and_then(|album| album.year));
        let eyebrow = release
            .and_then(|release| release.kind.clone())
            .map(SharedString::from)
            .unwrap_or_else(|| SharedString::new_static(words::browser::album()));
        let disambiguation = release
            .and_then(|release| release.disambiguation.clone())
            .filter(|note| !note.trim().is_empty());
        let release_facts = release.and_then(album_facts_line);
        let services = release
            .map(|release| service_names(&release.links))
            .unwrap_or_default();
        let record = release.and_then(record_of);

        let findable = library.can_enrich() && !release.is_some_and(is_matched);

        let record = record.map(drop).or(findable.then_some(()));
        let favourite = library.favoured_album(id);
        let missing = album.map_or(0, |album| album.missing);
        let has_missing_tracks = missing > 0;
        let has_cover_art = album.is_some_and(|album| album.has_cover_art);
        let cover_artist = album
            .and_then(|album| album.artist.clone())
            .map(SharedString::from);
        let cover_owner = album.and_then(|album| album.artist_id);
        let words_within = self.hero_words_within();

        let cover = self.in_the_pane_ring(
            self.cover_sized(Pictured::Album(id), Drawn::OnThePage, kit::hero_side(), cx)
                .id("magnify-scoped-cover")
                .said_as(Role::Button, words::transport::cover_hint())
                .cursor_pointer()
                .hover(|cover| cover.opacity(kit::LIT))
                .names(words::transport::cover_hint()),
            move |this, _, cx| this.magnify(Magnified::Album(id), cx),
            cx,
        );
        let cover_title = title.clone();
        let worn = self
            .library
            .update(cx, |library, cx| library.cover(id, Drawn::OnThePage, cx));

        self.wears_the_ground_of(worn, cx);

        let cover = menu::opens_a_menu(
            cover,
            move |this, at, cx| {
                let fav = this.library.read(cx).favoured_album(id);
                let menu_album = AlbumMenu {
                    id,
                    title: cover_title.clone(),
                    artist: cover_artist.clone(),
                    owner: cover_owner,
                    favourite: fav,
                    missing,
                    has_cover_art,
                    on_its_page: true,
                };

                album_menu_of(at, &menu_album)
            },
            cx,
        );

        let actions = if !has_held_tracks && has_missing_tracks {
            kit::hero_actions()
                .flex_nowrap()
                .child(self.in_the_pane_ring(
                    kit::button(
                        "download-album-missing",
                        Some(Icon::Download),
                        words::browser::download_album(),
                        words::browser::download_album_hint(),
                        Tone::Primary,
                    ),
                    move |this, _, cx| {
                        this.library
                            .update(cx, |library, cx| library.want_missing_tracks(id, cx));
                    },
                    cx,
                ))
                .child(self.favour_mark("scope-favourite", Favoured::Album(id), favourite, cx))
                .when_some(record, |row, _| {
                    row.child(self.in_the_pane_ring_at(
                        kit::icon_button("album-record", Icon::Info, words::browser::record_hint()),
                        move |this, at, cx| this.show_the_record(id, at, cx),
                        cx,
                    ))
                })
        } else {
            self.page_actions(Favoured::Album(id), favourite, cx)
                .when(has_missing_tracks, |row| {
                    row.child(self.in_the_pane_ring(
                        kit::icon_button(
                            "download-album-missing",
                            Icon::Download,
                            words::browser::get_album_rest_hint(),
                        ),
                        move |this, _, cx| {
                            this.library
                                .update(cx, |library, cx| library.want_missing_tracks(id, cx));
                        },
                        cx,
                    ))
                })
                .when_some(record, |row, _| {
                    row.child(self.in_the_pane_ring_at(
                        kit::icon_button("album-record", Icon::Info, words::browser::record_hint()),
                        move |this, at, cx| this.show_the_record(id, at, cx),
                        cx,
                    ))
                })
                .child(div().flex_1())
                .child(self.orders_a_listing("order-tracks", Ordered::Tracks, cx))
        };

        let about = kit::hero_words()
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .gap_2()
                    .child(kit::eyebrow(eyebrow))
                    .when_some(disambiguation, |row, note| {
                        row.child(
                            div()
                                .text_size(px(theme::text_xs()))
                                .text_color(rgb(theme::muted()))
                                .truncate()
                                .child(SharedString::from(note)),
                        )
                    }),
            )
            .child(kit::hero_title(title, words_within))
            .when_some(owner, |column, (artist, name)| {
                column.child(
                    div()
                        .flex_in_reading_order()
                        .min_w(px(0.0))
                        .text_size(px(theme::text_base()))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(theme::text()))
                        .child(
                            self.opens(
                                "scoped-owner",
                                name,
                                words::browser::open_artist_hint(),
                                Some(Selection::Artist(artist)),
                                cx,
                            )
                            .keeps_its_width(),
                        ),
                )
            })
            .child(kit::subtitle(under))
            .when_some(release_facts, |column, facts| {
                column.child(
                    div()
                        .text_size(px(theme::text_xs()))
                        .text_color(rgb(theme::muted()))
                        .truncate()
                        .child(SharedString::from(facts)),
                )
            })
            .when_some(
                heard_on(self, "album-heard-on", services, words_within, cx),
                Div::child,
            );

        kit::hero_heading()
            .child(self.way_back(cx))
            .child(
                kit::hero(self.rooms.hero_row.clone())
                    .child(kit::hero_art(cover))
                    .child(about),
            )
            .child(actions)
    }

    fn artist_page_heading(&self, id: ArtistId, cx: &mut Context<Self>) -> Div {
        let library = self.library.read(cx);
        let around = self.around_the_rows(cx);

        let name = artist_named(library, around.artist.as_ref(), id);
        let totals = around.totals;
        let detail = around.artist.as_ref();
        let eyebrow = detail
            .and_then(|detail| detail.kind.clone())
            .map(SharedString::from)
            .unwrap_or_else(|| SharedString::new_static(words::browser::artist()));
        let disambiguation = detail
            .and_then(|detail| detail.disambiguation.clone())
            .filter(|note| !note.trim().is_empty());
        let profile = detail.and_then(profile_line);
        let genres = detail
            .map(|detail| genre_names(&detail.genres))
            .unwrap_or_default();
        let services = detail
            .map(|detail| service_names(&detail.links))
            .unwrap_or_default();
        let missing_shown = cx.global::<ResonateApp>().tabs.missing;
        let unheld = detail
            .map(|detail| {
                (
                    detail.releases_unheld as usize,
                    detail.releases_unread as usize,
                )
            })
            .filter(|(unheld, _)| missing_shown && *unheld > 0);
        let reads_further = library.can_enrich();
        let favourite = library.favoured_artist(id);
        let records = around.records.len();
        let covered = around
            .records
            .iter()
            .find(|album| album.has_cover_art)
            .map(|album| album.id);
        let unheld_albums = library.albums_not_held().len();

        let any_records = records + unheld_albums;
        let tracks = library.listed().rows as usize;
        let has_held_tracks = totals.tracks > 0;

        let shows = self.shows.artist.within(any_records, has_held_tracks);
        let under = if has_held_tracks {
            held_by_the_artist(totals, self.drawn_at())
        } else {
            words::browser::not_in_library_releases(unheld_albums)
        };

        let words_within = self.hero_words_within();
        let side = kit::hero_side();
        let art = self.library.update(cx, |library, cx| {
            library.portrait(id, Portrayed::OnThePage, cx)
        });
        let worn = art.clone().or_else(|| {
            covered.and_then(|album| {
                self.library
                    .update(cx, |library, cx| library.cover(album, Drawn::OnThePage, cx))
            })
        });

        self.wears_the_picture(worn, cx);

        let portrait_el = match art {
            Some(art) => portrait_frame(art, side).into_any_element(),
            None => kit::avatar(&name, true)
                .size(px(side))
                .text_size(px(theme::text_title() * 1.6))
                .into_any_element(),
        };
        let portrait_name = SharedString::from(name.clone());

        let portrait = menu::opens_a_menu(
            div().id("artist-hero-portrait").child(portrait_el),
            move |this, at, cx| {
                let fav = this.library.read(cx).favoured_artist(id);
                let menu_artist = ArtistMenu {
                    id,
                    name: portrait_name.clone(),
                    favourite: fav,
                    on_its_page: true,
                };

                artist_menu_of(at, &menu_artist)
            },
            cx,
        );

        let inline_genres = (!genres.is_empty()).then(|| {
            let mut tags = div()
                .flex_in_reading_order()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .pt_0p5();

            for genre in genres.iter().take(HERO_GENRES_SHOWN) {
                tags = tags.child(kit::tag(genre.clone()));
            }
            tags
        });

        let action_bar = if has_held_tracks {
            self.page_actions(Favoured::Artist(id), favourite, cx)
        } else {
            let named = SharedString::from(name.clone());

            kit::hero_actions()
                .flex_nowrap()
                .child(self.play_the_artist_served(named.clone(), cx))
                .child(self.shuffle_the_artist_served(named, cx))
                .child(self.favour_mark("scope-favourite", Favoured::Artist(id), favourite, cx))
        };
        let sorts = has_held_tracks && shows == ArtistShows::Tracks;

        let about = kit::hero_words()
            .child(
                div()
                    .flex_in_reading_order()
                    .items_center()
                    .gap_2()
                    .child(kit::eyebrow(eyebrow))
                    .when_some(disambiguation, |row, note| {
                        row.child(
                            div()
                                .text_size(px(theme::text_xs()))
                                .text_color(rgb(theme::muted()))
                                .truncate()
                                .child(SharedString::from(note)),
                        )
                    }),
            )
            .child(kit::hero_title(SharedString::from(name), words_within))
            .child(kit::subtitle(under))
            .when_some(profile, |column, profile| {
                column.child(kit::subtitle(profile))
            })
            .children(inline_genres)
            .when_some(
                heard_on(self, "artist-heard-on", services, words_within, cx),
                Div::child,
            );

        let actions = action_bar
            .when(!genres.is_empty(), |row| {
                row.child(self.in_the_pane_ring_at(
                    kit::icon_button("artist-genres", Icon::Info, words::browser::genres_hint()),
                    move |this, at, cx| this.show_the_artist(id, at, cx),
                    cx,
                ))
            })
            .when_some(unheld, |row, (unheld, unread)| {
                row.child(
                    self.in_the_pane_ring(
                        kit::button(
                            "unheld-releases",
                            Some(Icon::Missing),
                            match unread {
                                0 => words::browser::releases_not_held(unheld),
                                unread => words::browser::ReleasesNotHeldMoreUnread {
                                    count: unheld,
                                    unread,
                                }
                                .said(),
                            },
                            words::browser::unheld_hint(),
                            Tone::Ghost,
                        ),
                        |this, _, cx| {
                            this.show_what_is_missing(MissingShows::Releases, cx);
                            this.set_pane(Pane::Missing, cx);
                        },
                        cx,
                    ),
                )
                .when(unread > 0 && reads_further, |row| {
                    row.child(self.in_the_pane_ring(
                        kit::button(
                            "read-the-rest",
                            Some(Icon::Import),
                            words::browser::read_the_rest(),
                            words::browser::read_the_rest_hint(),
                            Tone::Ghost,
                        ),
                        move |this, _, cx| {
                            this.library
                                .update(cx, |library, cx| library.read_the_rest_of(id, cx));
                        },
                        cx,
                    ))
                })
            })
            .child(div().flex_1())
            .when(sorts, |row| {
                row.child(self.orders_a_listing("order-tracks", Ordered::Tracks, cx))
            })
            .child(self.artist_tabs(shows, any_records, tracks, cx));

        kit::hero_heading()
            .child(self.way_back(cx))
            .child(
                kit::hero(self.rooms.hero_row.clone())
                    .child(kit::hero_art(portrait))
                    .child(about),
            )
            .child(actions)
    }

    fn artist_tabs(
        &self,
        shows: ArtistShows,
        records: usize,
        tracks: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = |shown: ArtistShows,
                   label: &'static str,
                   count: Option<usize>,
                   cx: &mut Context<Self>| {
            self.in_the_pane_ring(
                kit::segment(("artist-shows", shown as usize), label, shows == shown)
                    .gap_2()
                    .when_some(count, |seg, count| {
                        seg.child(kit::figure(format::count(count)).text_color(rgb(theme::faint())))
                    }),
                move |this, _, cx| this.show_of_the_artist(shown, cx),
                cx,
            )
        };

        let mut tabs = kit::segmented().child(tab(
            ArtistShows::Overview,
            words::browser::overview(),
            None,
            cx,
        ));

        if records > 0 {
            tabs = tabs.child(tab(
                ArtistShows::Records,
                words::browser::discography(),
                Some(records),
                cx,
            ));
        }

        tabs.child(tab(
            ArtistShows::Tracks,
            words::browser::tracks(),
            Some(tracks),
            cx,
        ))
    }

    pub(super) fn show_of_the_artist(&mut self, shows: ArtistShows, cx: &mut Context<Self>) {
        self.shows.artist = shows;

        if shows != ArtistShows::Tracks {
            self.change_the_orders(cx, |orders| orders.ordering = None);
        }

        cx.notify();
    }

    fn way_back(&self, cx: &mut Context<Self>) -> Div {
        let label = self
            .way_back_to(cx)
            .unwrap_or_else(|| SharedString::new_static(self.in_front(cx).label()));

        div().flex_in_reading_order().child(self.in_the_pane_ring(
            kit::way_back(
                "way-back",
                label,
                words::browser::way_back_hint(key!(leave)),
            ),
            |this, _, cx| this.step_back(cx),
            cx,
        ))
    }

    fn page_actions(&self, what: Favoured, already: bool, cx: &mut Context<Self>) -> Div {
        kit::hero_actions()
            .flex_nowrap()
            .child(self.play_all(cx))
            .child(self.shuffle_all(cx))
            .child(self.favour_mark("scope-favourite", what, already, cx))
    }

    fn play_the_artist_served(
        &self,
        artist: SharedString,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.in_the_pane_ring(
            kit::leading_button(
                "play-artist-served",
                Icon::Play,
                words::browser::play(),
                words::browser::play_artist_hint(),
            ),
            move |this, _, cx| this.play_from_the_services(artist.clone(), false, cx),
            cx,
        )
    }

    fn shuffle_the_artist_served(
        &self,
        artist: SharedString,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.in_the_pane_ring(
            kit::round_button(
                "shuffle-artist-served",
                Icon::Shuffle,
                words::browser::shuffle(),
                words::browser::shuffle_artist_hint(),
            ),
            move |this, _, cx| this.play_from_the_services(artist.clone(), true, cx),
            cx,
        )
    }

    pub(crate) fn play_all(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.play_songs_button(
            |this, window, cx| {
                this.with_everything_listed(window, cx, |this, listing, _, cx| {
                    this.plays_in_order(cx);
                    this.play(&listing, 0, cx);
                });
            },
            cx,
        )
    }

    pub(crate) fn shuffle_all(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.shuffle_songs_button(
            |this, window, cx| {
                this.with_everything_listed(window, cx, |this, listing, _, cx| {
                    this.play_shuffled(&listing, cx);
                });
            },
            cx,
        )
    }

    pub(crate) fn play_songs_button(
        &self,
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.in_the_pane_ring(
            kit::leading_button(
                "play-all",
                Icon::Play,
                words::browser::play(),
                words::browser::play_all_hint(),
            ),
            press,
            cx,
        )
    }

    pub(crate) fn shuffle_songs_button(
        &self,
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.in_the_pane_ring(
            kit::round_button(
                "shuffle-all",
                Icon::Shuffle,
                words::browser::shuffle(),
                words::browser::shuffle_all_hint(),
            ),
            press,
            cx,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ArtistShows {
    #[default]
    Overview,
    Records,
    Tracks,
}

impl ArtistShows {
    pub(super) const fn within(self, records: usize, _has_held_tracks: bool) -> Self {
        match (self, records) {
            (Self::Records, 0) => Self::Overview,
            (shows, _) => shows,
        }
    }
}

fn album_facts_line(release: &ReleaseDetail) -> Option<String> {
    let mut parts: format::Parts<String> = format::Parts::new();

    if let Some(date) = release.date.as_deref() {
        parts.push(date.to_owned());
    }

    if let Some(label) = release.label.as_deref() {
        parts.push(label.to_owned());
    }

    if let Some(format) = pressings(&release.media) {
        parts.push(format);
    }

    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn profile_line(detail: &ArtistDetail) -> Option<String> {
    let mut parts: format::Parts<String> = format::Parts::new();

    if let Some(kind) = detail.kind.as_deref() {
        parts.push(kind.to_owned());
    }

    if let Some(place) = detail.area.as_deref().or(detail.country.as_deref()) {
        parts.push(place.to_owned());
    }

    if let Some(years) = years_of(detail.span.begin.as_deref(), detail.span.end.as_deref()) {
        parts.push(years);
    }

    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn years_of(begin: Option<&str>, end: Option<&str>) -> Option<String> {
    match (begin.map(year_of), end.map(year_of)) {
        (Some(begin), Some(end)) => Some(format!("{begin}–{end}")),
        (Some(begin), None) => Some(format!("{begin}–")),
        (None, Some(end)) => Some(format!("–{end}")),
        (None, None) => None,
    }
}

pub(crate) fn year_of(date: &str) -> &str {
    date.get(..4).unwrap_or(date)
}

pub(super) fn artist_named(
    library: &LibraryModel,
    opened: Option<&ArtistDetail>,
    id: ArtistId,
) -> String {
    opened
        .map(|detail| detail.name.clone())
        .or_else(|| {
            library
                .artists()
                .iter()
                .find(|artist| artist.id == id)
                .map(|artist| artist.name.clone())
        })
        .unwrap_or_else(|| words::browser::unnamed_artist(id.to_string()))
}

fn held_by_the_artist(totals: ArtistTotals, now: SystemTime) -> String {
    let mut parts: format::Parts<String> = smallvec![
        words::browser::albums_counted(totals.albums),
        words::browser::tracks_counted(totals.tracks),
    ];

    if let Some(length) = totals.length {
        parts.push(format::spanned(length));
    }

    if totals.plays > 0 {
        parts.push(words::browser::plays_counted(totals.plays));
    }

    if totals.listened > Duration::ZERO {
        parts.push(format::heard_for(totals.listened));
    }

    if let Some(played) = totals.played {
        parts.push(format::since(played, now));
    }

    parts.join(" · ")
}

fn summary(listed: Measured, year: Option<i32>) -> String {
    let rows = listed.rows as usize;
    let lossless = listed.lossless as usize;
    let mut parts: format::Parts<String> = smallvec![words::browser::tracks_counted(rows)];

    if let Some(year) = year {
        parts.insert(0, year.to_string());
    }

    if let Some(total) = listed.length {
        parts.push(format::spanned(total));
    }

    if lossless > 0 && lossless == rows {
        parts.push(words::browser::all_lossless().to_owned());
    } else if lossless > 0 {
        parts.push(words::browser::lossless(lossless));
    }

    parts.join(" · ")
}
