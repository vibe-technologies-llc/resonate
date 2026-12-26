use gpui::{
    App, Context, Div, ElementId, SharedString, Stateful, Window, div, prelude::*, px, rgb,
};
use resonate_library::{Favoured, Track};

use super::{Chooses, Plays, ROW_CONTROLS, controls_width};
use crate::{
    held::Rows,
    theme,
    views::{kit, kit::Reading as _, playlists::ROW_GROUP, root::RootView},
    words,
};

pub(crate) const CONTROL_GAP: f32 = 2.0;

const ROW_CONTROLS_AT_REST: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StarSeen {
    Always,
    UnderThePointer,
}

impl StarSeen {
    pub(crate) fn of(favourite: bool, chooses: Option<Chooses>) -> Self {
        if favourite && !chooses.is_some_and(Chooses::is_among_the_favourites) {
            Self::Always
        } else {
            Self::UnderThePointer
        }
    }
}

impl RootView {
    pub(super) fn play_the_row(
        &mut self,
        plays: Plays,
        played: &Rows<Track>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match plays {
            Plays::TheseRows => self.play_rows(played, index, cx),

            Plays::AsTheListingIsDrawn { .. } => {
                let Some((drawn, start)) = self.library.read(cx).played_from_held(index) else {
                    return;
                };

                self.play_the_listing_from(&drawn, start, window, cx);
            }
        }
    }

    pub(crate) fn favour_mark(
        &self,
        id: impl Into<ElementId>,
        what: Favoured,
        already: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let saying = match already {
            true => words::browser::unfavour_hint(),
            false => words::browser::favour_hint(),
        };
        let mark = kit::star(id, already, SharedString::from(format!("{what:?}")), saying);

        self.in_the_pane_ring(
            mark,
            move |this, _, cx| {
                cx.stop_propagation();
                this.library
                    .update(cx, |library, cx| library.favour(what, !already, cx));
            },
            cx,
        )
    }

    pub(crate) fn row_controls(&self, id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
        let id = id.into();
        let within = self.controls.holding(id.to_string(), cx);

        div()
            .id(id)
            .track_focus(&within)
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .gap_0p5()
            .opacity(ROW_CONTROLS_AT_REST)
            .group_hover(ROW_GROUP, |controls| controls.opacity(1.0))
    }

    pub(crate) fn favour_mark_under(
        &self,
        id: impl Into<ElementId>,
        what: Favoured,
        already: bool,
        seen: StarSeen,
        group: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.favour_mark(id, what, already, cx)
            .when(seen == StarSeen::UnderThePointer, |mark| {
                mark.opacity(0.0)
                    .group_hover(group, |mark| mark.opacity(1.0))
            })
    }
}

pub(crate) fn controls_place() -> Div {
    controls_place_of(ROW_CONTROLS)
}

pub(crate) fn controls_place_of(controls: usize) -> Div {
    div()
        .flex_in_reading_order()
        .flex_none()
        .items_center()
        .justify_at_the_end()
        .w(px(controls_width(controls)))
}

pub(crate) fn reached_ring() -> Div {
    div()
        .absolute()
        .inset(px(-REACHED_RING - 1.0))
        .rounded(px(REACHED_ROUNDING))
        .border(px(REACHED_RING))
        .border_color(rgb(theme::accent()))
}

pub(crate) fn cursor_ring() -> Div {
    reached_ring().border_color(rgb(theme::focus_ring()))
}

const REACHED_ROUNDING: f32 = 10.0;

pub(super) const REACHED_RING: f32 = 2.0;

#[cfg(test)]
mod tests {
    use super::{Chooses, StarSeen};
    use crate::views::reorder::Listed;

    #[test]
    fn a_star_stands_on_a_favourite_everywhere_but_among_the_favourites() {
        let among = |listed| Some(Chooses::among(listed, 0));

        assert_eq!(StarSeen::of(true, None), StarSeen::Always);
        assert_eq!(StarSeen::of(true, among(Listed::Albums)), StarSeen::Always);
        assert_eq!(StarSeen::of(false, None), StarSeen::UnderThePointer);

        for listed in [
            Listed::Favourites,
            Listed::FavouriteArtists,
            Listed::FavouriteAlbums,
        ] {
            assert_eq!(StarSeen::of(true, among(listed)), StarSeen::UnderThePointer);
        }
    }
}
