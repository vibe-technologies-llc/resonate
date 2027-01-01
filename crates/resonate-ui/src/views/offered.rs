use std::{slice, sync::Arc};

use gpui::{
    App, Context, Div, FontWeight, Pixels, Point, SharedString, Stateful, div, prelude::*, px, rgb,
};
use resonate_engine::Placement;
use resonate_library::{Column, ExploreOffer, Lit, OfferedAlbum, OfferedArtist};
use resonate_providers::Id;

use crate::{
    Drawn, ResonateApp, format,
    icons::Icon,
    models::Picture,
    served::ServedCover,
    serving::Place,
    settings::Asking,
    theme,
    views::{
        browser::{CELL_GROUP, controls_place_of, copy_names, portrait_frame},
        hint::Names as _,
        kit::{self, Casts as _, EndsInAnEllipsis as _, Press},
        listing,
        menu::{self, AtTheReach, Menu},
        pointed::{self, LitUnderThePointer as _},
        root::{RootView, framed_cover, row, tall_row},
        spoken::{self, Spoken as _},
    },
    words,
};

const AVATAR_LETTER: f32 = 0.36;

pub(crate) struct OfferDrawn {
    row: &'static str,
    queued: &'static str,
    download: &'static str,
    group: &'static str,
    numbered: bool,
    lit: bool,
    keeps: fn(&mut RootView, &ExploreOffer, &mut Context<RootView>),
}

pub(crate) const EXPLORED: OfferDrawn = OfferDrawn {
    row: "explore-song",
    queued: "explore-queued",
    download: "explore-download",
    group: "explore-row",
    numbered: true,
    lit: false,
    keeps: RootView::download_explored,
};

const SEARCHED: OfferDrawn = OfferDrawn {
    row: "offered-song",
    queued: "offered-queued",
    download: "offered-download",
    group: "offered-row",
    numbered: false,
    lit: true,
    keeps: RootView::download_offered,
};

fn known_cover(cover: Option<&Id>) -> Option<ServedCover> {
    cover.map(|cover| ServedCover(cover.as_str().to_owned()))
}

fn album_caption(offered: &OfferedAlbum) -> String {
    let album = &offered.album;

    match (album.artist.as_deref(), album.year) {
        (Some(artist), Some(year)) => format!("{artist} · {year}"),
        (Some(artist), None) => artist.to_owned(),
        (None, Some(year)) => year.to_string(),
        (None, None) => String::new(),
    }
}

fn place_of_album(offered: &OfferedAlbum) -> Place {
    Place::Album {
        location: offered.location.clone(),
        name: offered.album.name.clone(),
    }
}

fn place_of_artist(offered: &OfferedArtist) -> Place {
    Place::Artist {
        location: offered.location.clone(),
        name: offered.artist.name.clone(),
    }
}

struct Captioned {
    name: String,
    lit: Lit,
    caption: String,
    pointed: bool,
}

impl Captioned {
    fn drawn(self) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_0p5()
            .w_full()
            .child(
                div()
                    .text_size(px(theme::text_sm()))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if self.pointed {
                        theme::accent()
                    } else {
                        theme::text()
                    }))
                    .truncate()
                    .ends_in_an_ellipsis()
                    .child(listing::matched(SharedString::from(self.name), self.lit)),
            )
            .child(
                div()
                    .text_size(px(theme::text_xs()))
                    .text_color(rgb(theme::faint()))
                    .truncate()
                    .ends_in_an_ellipsis()
                    .child(SharedString::from(self.caption)),
            )
    }
}

impl RootView {
    pub(crate) fn plays_offer(&self, offer: &ExploreOffer, cx: &App) -> bool {
        let server = self.server.read(cx);

        server.names(&offer.location) && server.plays_songs(&offer.location)
    }

    pub(crate) fn can_download_offer(&self, offer: &ExploreOffer, cx: &App) -> bool {
        let app = cx.global::<ResonateApp>();

        app.online.enabled
            && app
                .sourcing
                .providers(&app.online, Asking::EveryProvider)
                .song_catalogs()
                .iter()
                .any(|catalog| {
                    catalog.keeps()
                        && catalog.namespace() == offer.catalog
                        && catalog.service().scheme() == offer.location.source()
                })
    }

    pub(crate) fn download_offered(&mut self, offer: &ExploreOffer, cx: &mut Context<Self>) {
        if self.can_download_offer(offer, cx) {
            self.library
                .update(cx, |library, cx| library.keep_explored(offer.clone(), cx));
        }
    }

    pub(crate) fn press_offered_song(&mut self, at: usize, cx: &mut Context<Self>) {
        let offers = Arc::clone(&self.library.read(cx).offered().songs);
        let Some(offer) = offers.get(at) else {
            return;
        };

        if self.plays_offer(offer, cx) {
            self.play_explored_playlist(&offers, at, false, cx);
        } else if !self.library.read(cx).is_explored_queued(&offer.location) {
            self.download_offered(offer, cx);
        }
    }

    pub(crate) fn press_offered_album(&mut self, at: usize, cx: &mut Context<Self>) {
        let place = self
            .library
            .read(cx)
            .offered()
            .albums
            .get(at)
            .map(place_of_album);

        if let Some(place) = place {
            self.open_beyond_the_search(place, cx);
        }
    }

    pub(crate) fn press_offered_artist(&mut self, at: usize, cx: &mut Context<Self>) {
        let place = self
            .library
            .read(cx)
            .offered()
            .artists
            .get(at)
            .map(place_of_artist);

        if let Some(place) = place {
            self.open_beyond_the_search(place, cx);
        }
    }

    pub(crate) fn offer_row(
        &self,
        drawn: &OfferDrawn,
        index: usize,
        offer: &ExploreOffer,
        presses: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let queued = self.library.read(cx).is_explored_queued(&offer.location);
        let art = self.server.update(cx, |server, cx| {
            server.cover_of_offer(offer, Drawn::InARow, cx)
        });
        let cover = framed_cover(art, theme::row_cover());
        let title = SharedString::from(offer.song.title.clone());
        let artist = SharedString::from(offer.song.artist_line().unwrap_or_default());
        let album = SharedString::from(offer.song.album.clone().unwrap_or_default());
        let source = SharedString::from(offer.service.clone());
        let length = offer.song.length.map(format::spanned).unwrap_or_default();
        let saving = offer.clone();
        let fitted = self.rooms.columns_fit.shown();
        let lit = |text: &str, column: Column| match drawn.lit {
            true => self.library.read(cx).search().lit(text, column),
            false => Lit::new(),
        };
        let number = match drawn.numbered {
            true => SharedString::from((index + 1).to_string()),
            false => SharedString::default(),
        };

        let lit_title = lit(&title, Column::Title);
        let lit_artist = lit(&artist, Column::Artist);
        let lit_album = lit(&album, Column::Album);
        let named = drawn.row;
        let keeps = drawn.keeps;

        row(false)
            .id((drawn.row, index))
            .debug_selector(move || format!("{named}-{index}"))
            .listed_as(|| spoken::song(&title, Some(&artist)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| presses(this, cx)))
            .hover(|entry| entry.bg(rgb(theme::hover())))
            .child(listing::number_cell(number))
            .child(cover)
            .child(listing::title_cell(title.clone(), lit_title, false))
            .child(listing::artist_cell(
                div()
                    .truncate()
                    .ends_in_an_ellipsis()
                    .child(listing::matched(artist, lit_artist)),
            ))
            .when(fitted.album, |entry| {
                entry.child(listing::album_cell(listing::matched(album, lit_album)))
            })
            .when(fitted.format, |entry| {
                entry.child(
                    div()
                        .w(px(theme::row_format()))
                        .flex_none()
                        .truncate()
                        .ends_in_an_ellipsis()
                        .child(kit::figure(source)),
                )
            })
            .child(
                controls_place_of(listing::ControlsRoom::A_TRACKS.before_the_length).when(
                    offer.keeps || queued,
                    |cell| {
                        cell.child(if queued {
                            kit::mark_when(
                                Press::Greyed,
                                (drawn.queued, index),
                                Icon::Check,
                                words::suggestions::explore_downloaded_song(title.as_str()),
                                drawn.group,
                            )
                        } else {
                            self.in_the_pane_ring(
                                kit::icon_button(
                                    (drawn.download, index),
                                    Icon::Download,
                                    words::suggestions::explore_download_song(title.as_str()),
                                ),
                                move |this, _, cx| {
                                    cx.stop_propagation();
                                    keeps(this, &saving, cx);
                                },
                                cx,
                            )
                        })
                    },
                ),
            )
            .child(listing::length_cell(SharedString::from(length)))
    }

    pub(crate) fn offered_row(
        &self,
        index: usize,
        offer: &ExploreOffer,
        reach: Option<AtTheReach>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let plays = self.plays_offer(offer, cx);
        let service = offer.service.as_str();

        let hint = match plays {
            true => words::search::play_offered_hint(service),
            false => words::search::download_offered_hint(service),
        };

        let row = self
            .offer_row(
                &SEARCHED,
                index,
                offer,
                move |this, cx| this.press_offered_song(index, cx),
                cx,
            )
            .names(hint);
        let offered = offer.clone();

        menu::opens_a_reachable_menu(
            row,
            reach,
            move |this, at, cx| this.offered_song_menu(at, index, &offered, cx),
            cx,
        )
    }

    pub(crate) fn offered_song_menu(
        &self,
        at: Point<Pixels>,
        index: usize,
        offer: &ExploreOffer,
        cx: &App,
    ) -> Menu {
        let plays = self.plays_offer(offer, cx);
        let keeps = offer.keeps && !self.library.read(cx).is_explored_queued(&offer.location);

        let mut menu = Menu::at(at);

        if plays {
            let next = offer.clone();
            let queued = offer.clone();

            menu = menu
                .does(Icon::Play, words::menu::play(), move |this, _, cx| {
                    this.press_offered_song(index, cx);
                })
                .does(
                    Icon::QueueNext,
                    words::menu::play_next(),
                    move |this, _, cx| {
                        let offers = slice::from_ref(&next);

                        this.queue_explored_playlist(offers, Placement::Next, cx);
                    },
                )
                .does(
                    Icon::QueueLast,
                    words::menu::add_to_queue(),
                    move |this, _, cx| {
                        let offers = slice::from_ref(&queued);

                        this.queue_explored_playlist(offers, Placement::Queued, cx);
                    },
                );
        }

        if keeps {
            let kept = offer.clone();

            menu = menu.apart().does(
                Icon::Download,
                words::menu::download(),
                move |this, _, cx| this.download_offered(&kept, cx),
            );
        }

        let song = &offer.song;
        let artist = song.artist_line().unwrap_or_default();
        let album = song.album.clone().unwrap_or_default();

        copy_names(
            menu,
            vec![
                (words::menu::copy_title(), song.title.clone().into()),
                (words::menu::copy_artist(), SharedString::from(artist)),
                (words::menu::copy_album(), SharedString::from(album)),
            ],
        )
    }

    pub(crate) fn offered_album_menu(
        &self,
        at: Point<Pixels>,
        offered: &OfferedAlbum,
        cx: &App,
    ) -> Menu {
        let opening = place_of_album(offered);

        let menu = self
            .offers_what_it_holds(Menu::at(at), &opening, cx)
            .apart()
            .does(
                Icon::Albums,
                words::menu::open_album(),
                move |this, _, cx| this.open_beyond_the_search(opening.clone(), cx),
            );
        let album = &offered.album;
        let artist = album.artist.clone().unwrap_or_default();

        copy_names(
            menu,
            vec![
                (words::menu::copy_album(), album.name.clone().into()),
                (words::menu::copy_artist(), SharedString::from(artist)),
            ],
        )
    }

    pub(crate) fn offered_artist_menu(
        &self,
        at: Point<Pixels>,
        offered: &OfferedArtist,
        cx: &App,
    ) -> Menu {
        let opening = place_of_artist(offered);

        let menu = self
            .offers_what_it_holds(Menu::at(at), &opening, cx)
            .apart()
            .does(
                Icon::Artists,
                words::menu::open_artist(),
                move |this, _, cx| this.open_beyond_the_search(opening.clone(), cx),
            );

        copy_names(
            menu,
            vec![(
                words::menu::copy_artist(),
                offered.artist.name.clone().into(),
            )],
        )
    }

    fn offers_what_it_holds(&self, menu: Menu, place: &Place, cx: &App) -> Menu {
        let Some(location) = place
            .location()
            .filter(|location| self.server.read(cx).plays_songs(location))
        else {
            return menu;
        };
        let playing = location.clone();
        let next = location.clone();
        let queued = location.clone();

        menu.does(Icon::Play, words::menu::play(), move |this, _, cx| {
            this.play_what_the_server_holds(playing.clone(), cx);
        })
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
                this.queue_what_the_server_holds(queued.clone(), Placement::Queued, cx);
            },
        )
    }

    pub(crate) fn offered_album_art(
        &self,
        offered: &OfferedAlbum,
        drawn: Drawn,
        cx: &mut Context<Self>,
    ) -> Option<Picture> {
        let known = known_cover(offered.album.cover.as_ref())?;

        self.server.update(cx, |server, cx| {
            server.cover(&offered.location, Some(&known), drawn, cx)
        })
    }

    pub(crate) fn offered_artist_art(
        &self,
        offered: &OfferedArtist,
        side: f32,
        drawn: Drawn,
        cx: &mut Context<Self>,
    ) -> Div {
        let art = known_cover(offered.artist.cover.as_ref()).and_then(|known| {
            self.server.update(cx, |server, cx| {
                server.cover(&offered.location, Some(&known), drawn, cx)
            })
        });

        match art {
            Some(art) => portrait_frame(art, side),
            None => kit::avatar_at(&offered.artist.name, false, side, side * AVATAR_LETTER),
        }
    }

    pub(crate) fn offered_album_cell(
        &self,
        at: usize,
        offered: &OfferedAlbum,
        side: f32,
        reach: Option<AtTheReach>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let art = self.offered_album_art(offered, Drawn::InAGrid, cx);
        let lit = self
            .library
            .read(cx)
            .search()
            .lit(&offered.album.name, Column::Album);
        let cell_id = listing::keyed_by("offered-album", &offered.location);

        let captioned = Captioned {
            name: offered.album.name.clone(),
            lit,
            caption: album_caption(offered),
            pointed: pointed::is_pointed_at(&cell_id),
        };
        let menu_offered = offered.clone();

        let cell = div()
            .id(cell_id.clone())
            .debug_selector(move || format!("offered-album-{at}"))
            .listed_as(|| spoken::song(&offered.album.name, offered.album.artist.as_deref()))
            .follows_the_pointer(cell_id)
            .group(CELL_GROUP)
            .flex()
            .flex_none()
            .flex_col()
            .gap_2p5()
            .w(px(side))
            .cursor_pointer()
            .names(words::search::open_offered_album_hint())
            .child(
                div()
                    .rounded(px(8.0))
                    .group_hover(CELL_GROUP, |frame| frame.casting(kit::Cast::Short))
                    .child(framed_cover(art, side)),
            )
            .child(captioned.drawn())
            .on_click(cx.listener(move |this, _, _, cx| this.press_offered_album(at, cx)));

        menu::opens_a_reachable_menu(
            cell,
            reach,
            move |this, at, cx| this.offered_album_menu(at, &menu_offered, cx),
            cx,
        )
    }

    pub(crate) fn offered_artist_cell(
        &self,
        at: usize,
        offered: &OfferedArtist,
        side: f32,
        reach: Option<AtTheReach>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let art = self.offered_artist_art(offered, side, Drawn::InAGrid, cx);
        let cell_id = listing::keyed_by("offered-artist", &offered.location);
        let captioned = Captioned {
            name: offered.artist.name.clone(),
            lit: self.lit_artist(offered, cx),
            caption: words::search::not_in_library_badge().to_owned(),
            pointed: pointed::is_pointed_at(&cell_id),
        };
        let menu_offered = offered.clone();

        let cell = div()
            .id(cell_id.clone())
            .debug_selector(move || format!("offered-artist-{at}"))
            .listed_as(|| SharedString::from(offered.artist.name.clone()))
            .follows_the_pointer(cell_id)
            .group(CELL_GROUP)
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .gap_2p5()
            .w(px(side))
            .cursor_pointer()
            .names(words::search::open_offered_artist_hint())
            .child(
                div()
                    .rounded(px(side / 2.0))
                    .group_hover(CELL_GROUP, |frame| frame.casting(kit::Cast::Short))
                    .child(art),
            )
            .child(captioned.drawn().text_center())
            .on_click(cx.listener(move |this, _, _, cx| this.press_offered_artist(at, cx)));

        menu::opens_a_reachable_menu(
            cell,
            reach,
            move |this, at, cx| this.offered_artist_menu(at, &menu_offered, cx),
            cx,
        )
    }

    pub(crate) fn offered_artist_row(
        &self,
        at: usize,
        offered: &OfferedArtist,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let art = self.offered_artist_art(offered, theme::avatar(), Drawn::InARow, cx);
        let lit = self.lit_artist(offered, cx);
        let menu_offered = offered.clone();

        let row = tall_row(false)
            .id(("offered-artist-row", at))
            .debug_selector(move || format!("offered-artist-{at}"))
            .listed_as(|| SharedString::from(offered.artist.name.clone()))
            .cursor_pointer()
            .hover(|entry| entry.bg(rgb(theme::hover())))
            .names(words::search::open_offered_artist_hint())
            .child(art)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .ends_in_an_ellipsis()
                    .font_weight(FontWeight::MEDIUM)
                    .child(listing::matched(
                        SharedString::from(offered.artist.name.clone()),
                        lit,
                    )),
            )
            .child(
                div()
                    .text_size(px(theme::text_xs()))
                    .text_color(rgb(theme::faint()))
                    .child(words::search::not_in_library_badge()),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.press_offered_artist(at, cx)));

        menu::opens_a_menu(
            row,
            move |this, at, cx| this.offered_artist_menu(at, &menu_offered, cx),
            cx,
        )
    }

    fn lit_artist(&self, offered: &OfferedArtist, cx: &App) -> Lit {
        self.library
            .read(cx)
            .search()
            .lit(&offered.artist.name, Column::Artist)
    }
}
