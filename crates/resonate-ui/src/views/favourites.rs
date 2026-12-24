use std::{ops::Range, sync::Arc};

use gpui::{AnyElement, Context, Div, div, prelude::*, px, uniform_list};
use resonate_core::TrackId;
use resonate_library::{Album, Artist, Track};

use crate::{
    Favourited, LibraryModel,
    held::Rows,
    icons::Icon,
    theme,
    views::{
        browser::{Chooses, Plays, Rowed, SHELF_AT_MOST},
        kit, listing,
        reorder::{Listed, Shift, Step},
        root::{RootView, empty},
        scrollbar::Scrollbars,
        sorting::{self, Ordered},
    },
    words,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shelved {
    artists: usize,
    albums: usize,
    tracks: usize,
}

impl Shelved {
    const DRAWN: [Listed; 3] = [
        Listed::FavouriteArtists,
        Listed::FavouriteAlbums,
        Listed::Favourites,
    ];

    pub(crate) fn of(library: &LibraryModel) -> Self {
        Self {
            artists: library.favourite_artists().len().min(SHELF_AT_MOST),
            albums: library.favourite_albums().len().min(SHELF_AT_MOST),
            tracks: library.favourite_tracks().len(),
        }
    }

    pub(crate) const fn rows_of(self, listed: Listed) -> usize {
        match listed {
            Listed::FavouriteArtists => self.artists,
            Listed::FavouriteAlbums => self.albums,
            Listed::Favourites => self.tracks,
            _ => 0,
        }
    }

    pub(crate) fn opening(self) -> Option<Listed> {
        Self::DRAWN
            .into_iter()
            .rev()
            .find(|listed| self.rows_of(*listed) > 0)
    }

    pub(crate) fn beyond(self, from: Listed, step: Step) -> Option<Listed> {
        let at = Self::DRAWN.iter().position(|listed| *listed == from)?;
        let held = |listed: &Listed| self.rows_of(*listed) > 0;
        match step {
            Step::Above => Self::DRAWN[..at].iter().rev().copied().find(held),
            Step::Below => Self::DRAWN[at + 1..].iter().copied().find(held),
        }
    }

    pub(crate) const fn is_a_strip(listed: Listed) -> bool {
        matches!(listed, Listed::FavouriteArtists | Listed::FavouriteAlbums)
    }

    pub(crate) fn along_the_strip(
        self,
        listed: Listed,
        row: usize,
        step: Step,
    ) -> Option<Option<usize>> {
        if !Self::is_a_strip(listed) {
            return None;
        }
        Some(match step {
            Step::Below => (row + 1 < self.rows_of(listed)).then_some(row + 1),
            Step::Above => row.checked_sub(1),
        })
    }
}

impl RootView {
    pub(crate) fn favourites_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let library = self.library.read(cx);
        let held = library.favourited();
        let artists = library.favourite_artists();
        let albums = library.favourite_albums();
        let tracks = library.favourite_tracks();
        let narrowed = library.narrowing().is_some();
        let reads = library.search().reads();
        let playing = self.playing_now(cx).track;
        let nothing = held.is_empty();

        let actions = (held.tracks > 0).then(|| self.favourite_actions(&tracks, cx));

        let shelves = (!nothing).then(|| self.favourite_shelves(held, &artists, &albums, cx));
        let listed = (held.tracks > 0).then(|| self.favourite_rows(&tracks, playing, cx));

        kit::pane()
            .child(favourites_heading(held, &reads, actions))
            .when(nothing, |pane| {
                pane.child(if narrowed {
                    empty(
                        Icon::Favourite,
                        words::favourites::nothing_matches(),
                        Some(words::favourites::nothing_favoured_matches()),
                    )
                } else {
                    empty(
                        Icon::Favourite,
                        words::favourites::nothing_favourite(),
                        Some(words::favourites::how_to_favour()),
                    )
                })
            })
            .children(shelves)
            .children(listed)
            .into_any_element()
    }

    fn favourite_actions(&self, tracks: &Arc<[Track]>, cx: &mut Context<Self>) -> Div {
        let shuffled = Arc::clone(tracks);
        let ordered = Arc::clone(tracks);

        kit::actions()
            .child(
                self.shuffle_songs_button(move |this, _, cx| this.play_shuffled(&shuffled, cx), cx),
            )
            .child(self.play_songs_button(
                move |this, _, cx| {
                    this.plays_in_order(cx);
                    this.play(&ordered, 0, cx);
                },
                cx,
            ))
            .child(self.orders_a_listing("order-favourites", Ordered::Favourites, cx))
    }

    pub(crate) fn favourites_in_order(&self, cx: &mut Context<Self>) -> Div {
        let sorting = self.library.read(cx).sorting();

        self.order_choices(
            sorting.favourites,
            sorting.favourites_read,
            |this, order, cx| {
                this.library
                    .update(cx, |library, cx| library.order_favourites(order, cx));
            },
            |this, reading, cx| {
                this.library
                    .update(cx, |library, cx| library.read_favourites(reading, cx));
            },
            cx,
        )
    }

    fn favourite_shelves(
        &self,
        held: Favourited,
        artists: &[Artist],
        albums: &[Album],
        cx: &mut Context<Self>,
    ) -> Div {
        let mut stacked = div().flex().flex_col().flex_none();

        if held.artists > 0 {
            stacked = stacked.child(self.artist_shelf_of(
                "favourite-artists",
                words::favourites::artists(held.artists),
                artists,
                Listed::FavouriteArtists,
                cx,
            ));
        }

        if held.albums > 0 {
            stacked = stacked.child(self.album_shelf(
                "favourite-albums",
                words::favourites::albums(held.albums),
                albums,
                Listed::FavouriteAlbums,
                cx,
            ));
        }

        stacked
    }

    fn favourite_rows(
        &self,
        tracks: &Arc<[Track]>,
        playing: Option<TrackId>,
        cx: &mut Context<Self>,
    ) -> Div {
        let rows = Rows::from(Arc::clone(tracks));
        let held = rows.len();

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .child(listing::columns(
                "#",
                listing::Lists::ManyAlbums,
                listing::ControlsRoom::A_TRACKS,
                sorting::favourites_sorted(self, cx),
                &self.rooms.columns_fit,
                &self.controls,
                cx,
            ))
            .child(
                Scrollbars::of(cx).around(
                    "favourites-scrollbar",
                    self.scrolls(cx).favourite_rows.clone(),
                    uniform_list(
                        "favourite-tracks",
                        held,
                        cx.processor(move |this, range: Range<usize>, _, cx| {
                            let mut drawn = Vec::new();

                            for index in range {
                                let Some(track) = rows.get(index) else {
                                    continue;
                                };
                                let shift = Shift::Listing(Listed::Favourites);

                                let row = this.track_row(
                                    &rows,
                                    index,
                                    track,
                                    Rowed {
                                        playing: playing == Some(track.id),
                                        plays: Plays::TheseRows,
                                        reach: this.at_the_reach(shift, index, cx),
                                        chooses: Some(Chooses::among(Listed::Favourites, index)),
                                    },
                                    cx,
                                );

                                drawn.push(this.marked_where_reached(shift, index, row, cx));
                            }
                            drawn
                        }),
                    )
                    .track_scroll(&self.scrolls(cx).favourite_rows)
                    .h_full()
                    .w_full(),
                ),
            )
    }
}

fn favourites_heading(held: Favourited, reads: &[String], actions: Option<Div>) -> Div {
    let counted = held.counted();

    kit::heading()
        .child(
            kit::heading_row()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(theme::heading_name()))
                        .gap_1()
                        .child(kit::title(words::favourites::favourites()))
                        .when(!counted.is_empty(), |column| {
                            column.child(kit::subtitle(counted))
                        }),
                )
                .children(actions),
        )
        .when(!reads.is_empty(), |heading| {
            heading.child(listing::reads(reads))
        })
}

#[cfg(test)]
mod tests {
    use super::Shelved;
    use crate::views::reorder::{Listed, Step};

    fn shelved(artists: usize, albums: usize, tracks: usize) -> Shelved {
        Shelved {
            artists,
            albums,
            tracks,
        }
    }

    #[test]
    fn the_keys_open_on_the_songs_and_fall_back_to_the_shelves_nearest_them() {
        assert_eq!(shelved(2, 3, 4).opening(), Some(Listed::Favourites));
        assert_eq!(shelved(2, 3, 0).opening(), Some(Listed::FavouriteAlbums));
        assert_eq!(shelved(2, 0, 0).opening(), Some(Listed::FavouriteArtists));
        assert_eq!(shelved(0, 0, 0).opening(), None);
    }

    #[test]
    fn a_step_leaves_a_section_for_the_nearest_one_drawn_with_something_in_it() {
        let all = shelved(2, 3, 4);
        let no_albums = shelved(2, 0, 4);

        assert_eq!(
            all.beyond(Listed::FavouriteArtists, Step::Below),
            Some(Listed::FavouriteAlbums)
        );
        assert_eq!(
            all.beyond(Listed::Favourites, Step::Above),
            Some(Listed::FavouriteAlbums)
        );
        assert_eq!(
            no_albums.beyond(Listed::FavouriteArtists, Step::Below),
            Some(Listed::Favourites)
        );
        assert_eq!(
            no_albums.beyond(Listed::Favourites, Step::Above),
            Some(Listed::FavouriteArtists)
        );
        assert_eq!(all.beyond(Listed::FavouriteArtists, Step::Above), None);
        assert_eq!(all.beyond(Listed::Favourites, Step::Below), None);
        assert_eq!(all.beyond(Listed::Albums, Step::Below), None);
    }

    #[test]
    fn the_cells_of_a_shelf_are_stepped_along_and_the_songs_are_not_one() {
        let run = shelved(3, 2, 4);

        assert_eq!(
            run.along_the_strip(Listed::FavouriteArtists, 0, Step::Below),
            Some(Some(1))
        );
        assert_eq!(
            run.along_the_strip(Listed::FavouriteArtists, 2, Step::Below),
            Some(None)
        );
        assert_eq!(
            run.along_the_strip(Listed::FavouriteAlbums, 0, Step::Above),
            Some(None)
        );
        assert_eq!(
            run.along_the_strip(Listed::FavouriteAlbums, 1, Step::Above),
            Some(Some(0))
        );
        assert_eq!(
            run.along_the_strip(Listed::Favourites, 1, Step::Below),
            None
        );
    }
}
