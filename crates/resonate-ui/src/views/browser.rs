mod albums;
mod artist_overview;
mod artists;
mod grid;
mod heading;
mod menus;
mod missing_albums;
mod missing_rows;
mod ordering;
mod pressings;
mod record;
mod rows;
mod shelf;
#[cfg(test)]
mod tests;
mod tracks;

pub(crate) use self::{
    artist_overview::DiscographyFilter,
    artists::portrait_frame,
    grid::CELL_GROUP,
    heading::{ArtistShows, year_of},
    menus::{
        AlbumMenu, ArtistMenu, album_menu_of, artist_found_menu, artist_menu_of, copy_names,
        found_menu, syncs_with_other_devices, unheld_album_menu,
    },
    missing_rows::{Unheld, fetching_colour},
    record::OpenedRecord,
    rows::{CONTROL_GAP, controls_place, controls_place_of, cursor_ring, reached_ring},
};
use crate::{
    theme,
    views::{
        menu::AtTheReach,
        reorder::{Listed, Shift},
    },
};

pub(crate) const ROW_CONTROLS: usize = 4;

pub(crate) fn controls_width(controls: usize) -> f32 {
    theme::row_control() * controls as f32 + CONTROL_GAP * controls.saturating_sub(1) as f32
}

pub(crate) const SHELF_AT_MOST: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rowed {
    pub(crate) playing: bool,
    pub(crate) plays: Plays,
    pub(crate) reach: Option<AtTheReach>,
    pub(crate) chooses: Option<Chooses>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chooses {
    pub(crate) shift: Shift,
    pub(crate) row: usize,
}

impl Chooses {
    pub(crate) const fn among(listed: Listed, row: usize) -> Self {
        Self {
            shift: Shift::Listing(listed),
            row,
        }
    }

    pub(crate) const fn is_among_the_favourites(self) -> bool {
        matches!(
            self.shift,
            Shift::Listing(Listed::Favourites | Listed::FavouriteArtists | Listed::FavouriteAlbums)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plays {
    TheseRows,
    AsTheListingIsDrawn { in_an_album: bool },
}
