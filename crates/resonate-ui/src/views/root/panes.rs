use gpui::{App, Context, Point, Window};
use resonate_core::Span;
use resonate_engine::Command;

use super::{
    Landing, Pane, RootView,
    footsteps::{Leaving, Wayback},
    in_front_of, landing, stepped_pane,
};
use crate::{
    ResonateApp,
    views::{
        pointed::{self},
        reorder::{Carried, CarriedOver, Chosen, Reach, Shift, Step},
        search::SearchShows,
        settings::Category,
    },
};

impl RootView {
    pub(super) fn say_what_this_is(&mut self, cx: &mut Context<Self>) {
        self.set_pane(Pane::Settings, cx);
        self.show_settings(Category::About, cx);
    }

    pub(crate) fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_pane(Pane::Settings, cx);
        self.settings_fields
            .read(cx)
            .finding
            .clone()
            .update(cx, |finding, cx| finding.take_focus_and_select(window, cx));
        cx.notify();
    }

    pub(crate) fn leave_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .settings_fields
            .read(cx)
            .finding
            .read(cx)
            .is_focused(window)
        {
            return;
        }

        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn in_front(&self, cx: &App) -> Pane {
        in_front_of(self.pane, self.library.read(cx).selection())
    }

    pub(crate) fn choose_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        if pane == Pane::Server {
            self.server
                .update(cx, |server, cx| server.leave_the_radio(cx));
        }

        self.step_to_the_pane(pane, cx);
    }

    pub(super) fn step_to_the_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        let leaving = self.here_now(cx);
        let library = self.library.read(cx);
        let landing = landing(
            pane,
            self.in_front(cx),
            library.selection(),
            library.opened().is_some(),
        );

        match landing {
            Landing::On(pane) => self.set_pane(pane, cx),

            Landing::Unscoped(pane) => {
                self.footsteps
                    .update(cx, |footsteps, _| footsteps.forget_the_way_forward());
                self.leave_the_scope(cx);
                self.set_pane(pane, cx);
            }

            Landing::Scoped => self.set_pane(Pane::Tracks, cx),

            Landing::EveryPlaylist => {
                self.show_playlist(None, cx);
                self.set_pane(Pane::Playlists, cx);
            }

            Landing::TheWholeOfHome => {
                self.suggestions
                    .update(cx, |pane, cx| pane.show_the_shelves(cx));
                self.set_pane(Pane::Home, cx);
            }
        }

        let arrived = (self.pane, self.library.read(cx).selection());

        if arrived != (leaving.pane, leaving.selection) {
            let leaving = Wayback {
                left_by: Leaving::ByATab,
                ..leaving
            };

            self.footsteps
                .update(cx, |footsteps, _| footsteps.stepped_from(leaving));
        }
    }

    pub(crate) fn show_in_the_search(&mut self, shows: SearchShows, cx: &mut Context<Self>) {
        if let Some(pane) = shows.pane() {
            self.set_pane(pane, cx);
        }

        if self.shows.search != shows {
            self.change_the_orders(cx, |orders| orders.ordering = None);
            self.set_reach(None, cx);
        }

        self.shows.search = shows;
        cx.notify();
    }

    pub(crate) fn set_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        let serving = self.server.read(cx).is_open();
        let pane = if pane.is_there(cx.global::<ResonateApp>().tabs, serving) {
            pane
        } else {
            Pane::default()
        };

        if pane != Pane::Tracks {
            self.adding_songs_to = None;
        }

        self.close_the_listening_view(cx);
        pointed::forget();
        self.attention.moved();
        self.close_the_record(cx);
        self.stop_typing(cx);

        let opens_the_queue = pane == Pane::Queue && self.pane != Pane::Queue;

        if self.pane != pane {
            self.scrolls(cx).pane.set_offset(Default::default());
            self.change_the_orders(cx, |orders| orders.ordering = None);

            if let Some(shows) = SearchShows::in_place_of(pane) {
                self.shows.search = shows;
            }
        }

        self.pane = pane;
        self.server
            .update(cx, |server, cx| server.shown(pane == Pane::Server, cx));
        self.library.update(cx, |library, cx| {
            library.panes_shown(pane == Pane::Statistics, pane == Pane::Albums, cx);
        });

        if opens_the_queue {
            self.queue.update(cx, |queue, _| queue.follow_afresh());

            let player = self.player.clone();

            self.follow_the_playing_row(&player, cx);
        }

        self.landing_on = None;
        self.remember_current_tab(cx);
        cx.notify();
    }

    pub(crate) fn shift_rows(
        &mut self,
        shift: Shift,
        rows: Span,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        match shift {
            Shift::Listing(_) => {}

            Shift::Queue => {
                let drawn_at = self.player.read(cx).queued().revision;

                self.browsing
                    .update(cx, |browsing, _| browsing.queue_moved_at(drawn_at));
                self.send_by_position(Command::Move { rows, to }, cx);
            }

            Shift::Playlist(playlist) => self.library.update(cx, |library, cx| {
                let drawn = library.playlist_as_drawn();

                library.move_in_playlist(playlist, rows, to, drawn, cx);
            }),
        }
    }

    pub(crate) fn carried_over_what_is_drawn(&self, carried: &Carried, cx: &App) -> bool {
        match &carried.over {
            CarriedOver::Queue { drawn_at } => self.player.read(cx).is_queued_at(*drawn_at),
            CarriedOver::Entries(over) => self.library.read(cx).entries_are(over),
        }
    }

    pub(crate) fn shift_carried(&mut self, carried: &Carried, to: usize, cx: &mut Context<Self>) {
        self.shift_drawn(&carried.over, carried.shift, &carried.rows, to, cx);
    }

    pub(crate) fn shift_drawn(
        &mut self,
        over: &CarriedOver,
        shift: Shift,
        chosen: &Chosen,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        match (over, chosen.single()) {
            (&CarriedOver::Queue { drawn_at }, Some(rows)) => {
                self.move_queue_rows_at(drawn_at, rows, to, cx);
            }

            _ => self.shift_chosen(shift, chosen, to, cx),
        }
    }

    fn move_queue_rows_at(&self, revision: u64, rows: Span, to: usize, cx: &mut Context<Self>) {
        self.browsing
            .update(cx, |browsing, _| browsing.queue_moved_at(revision));
        self.send_by_position_at(revision, Command::Move { rows, to }, cx);
    }

    pub(crate) fn shift_chosen(
        &mut self,
        shift: Shift,
        chosen: &Chosen,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(rows) = chosen.single() {
            self.shift_rows(shift, rows, to, cx);
            return;
        }

        let Shift::Playlist(playlist) = shift else {
            return;
        };

        let held = self.library.read(cx).entries().len();
        let landed = chosen.gathered_by(to, held);
        let runs = chosen.runs().to_vec();

        self.library.update(cx, |library, cx| {
            let drawn = library.playlist_as_drawn();

            library.gather_in_playlist(playlist, runs, to, drawn, cx);
        });

        if let Some(landed) = landed {
            self.set_reach(
                Some(Reach::spanning(shift, landed.first(), landed.last())),
                cx,
            );
        }

        self.typed_ahead
            .update(cx, |typed, _| typed.forget_the_jump());
        cx.notify();
    }

    pub(super) fn step_pane(&mut self, step: Step, cx: &mut Context<Self>) {
        let tabs = cx.global::<ResonateApp>().tabs;
        let stepped = stepped_pane(self.in_front(cx), step, tabs);

        self.choose_pane(stepped, cx);
    }

    pub(crate) fn toggle_queue(&mut self, cx: &mut Context<Self>) {
        if self.pane == Pane::Queue {
            self.set_pane(self.behind_queue, cx);
            return;
        }

        self.behind_queue = self.pane;
        self.set_pane(Pane::Queue, cx);
    }

    pub(crate) fn show_settings(&mut self, category: Category, cx: &mut Context<Self>) {
        let (left_a_page, moved) = self.settings_pane.update(cx, |pane, _| {
            let left_a_page = pane.shown.page.take().is_some();
            let moved = pane.shown.category != category;

            pane.shown.category = category;
            (left_a_page, moved)
        });

        if moved {
            self.remember_current_settings_category(cx);
        }

        if moved || left_a_page {
            self.settings_pane
                .read(cx)
                .shown
                .scroll
                .set_offset(Point::default());
        }

        self.disarm(cx);
        cx.notify();
    }
}
