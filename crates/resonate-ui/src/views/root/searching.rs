use ahash::AHashSet;
use gpui::{App, Context, Entity, Focusable, Window, point, px};
use resonate_core::PlaylistId;

use super::{Pane, RootView, searched::SearchExit};
use crate::{
    LibraryModel, ResonateApp, Selection,
    models::ListedRow,
    views::{
        pointed::{self},
        reorder::{Listed, Shift, Step},
        search::{SearchShows, TopEntry},
    },
};

impl RootView {
    pub(crate) fn enter_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_the_listening_view(cx);
        self.typed
            .search
            .update(cx, |search, cx| search.take_focus_and_select(window, cx));
        cx.notify();
    }

    pub(super) fn go_to_the_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_the_search_results(SearchExit::Reach, window, cx);
    }

    pub(super) fn submit_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.library
            .update(cx, |library, cx| library.ask_elsewhere_now(cx));
        self.take_the_search_results(SearchExit::Open, window, cx);
    }

    fn take_the_search_results(
        &mut self,
        exit: SearchExit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.typed.search.read(cx).is_focused(window) {
            return;
        }

        if self.library.read(cx).is_reading_the_search() {
            self.searched
                .update(cx, |searched, _| searched.wait_for_the_results(exit));
            self.library
                .update(cx, |library, cx| library.read_the_search_now(cx));
            return;
        }

        self.finish_the_search_exit(exit, window, cx);
    }

    pub(super) fn take_the_results_waited_for(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.library.read(cx).is_reading_the_search()
            && let Some(exit) = self
                .searched
                .update(cx, |searched, _| searched.waited_for_the_results())
        {
            self.finish_the_search_exit(exit, window, cx);
        }
    }

    fn finish_the_search_exit(
        &mut self,
        exit: SearchExit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.typed.search.read(cx).is_focused(window) {
            return;
        }

        window.focus(&self.focus, cx);

        if matches!(exit, SearchExit::Open)
            && self.library.read(cx).page_narrowed_by().is_some()
            && !self.something_stands_over_the_pane(cx)
            && self.open_a_search_result(cx)
        {
            cx.notify();
            return;
        }

        self.set_reach(None, cx);
        self.reach_row(Step::Below, cx);
        cx.notify();
    }

    fn open_a_search_result(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some((shift, held)) = self.reachable(cx) {
            match shift {
                Shift::Listing(
                    Listed::Top
                    | Listed::Tracks
                    | Listed::Albums
                    | Listed::Artists
                    | Listed::Playlists
                    | Listed::Missing,
                )
                | Shift::Playlist(_) => {}
                _ => return false,
            }

            let library = self.library.read(cx);
            let mut row = self.reach_in(shift, held, cx).map_or(0, |reach| reach.row);

            if shift == Shift::Listing(Listed::Tracks) {
                let is_heading =
                    |row: &ListedRow| matches!(row, ListedRow::Disc(_) | ListedRow::NotHeld(_));
                let rows = library.rows();

                if rows.get(row).is_some_and(is_heading) {
                    let Some(first) = rows.iter().position(|row| !is_heading(row)) else {
                        return false;
                    };

                    row = first;
                }
            }

            self.play_reached_row(shift, row, cx);
            return true;
        }

        let library = self.library.read(cx);
        let entry = match self.search_in_front(cx) {
            Some(SearchShows::Albums) if !library.albums_found().is_empty() => {
                TopEntry::AlbumFound(0)
            }

            Some(SearchShows::Artists) if !library.artists_found().is_empty() => {
                TopEntry::ArtistFound(0)
            }

            Some(SearchShows::Albums) if !library.offered().albums.is_empty() => {
                TopEntry::AlbumOffered(0)
            }

            Some(SearchShows::Artists) if !library.offered().artists.is_empty() => {
                TopEntry::ArtistOffered(0)
            }

            _ => return false,
        };

        self.press_top_entry(entry, cx);
        true
    }

    pub(super) fn tab_onward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.typed.search.read(cx).is_focused(window) {
            self.go_to_the_results(window, cx);
        } else {
            self.step_the_focus(true, window, cx);
        }
    }

    pub(super) fn tab_past_the_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window) && !self.something_stands_over_the_pane(cx) {
            let search = self.typed.search.focus_handle(cx);

            search.focus(window, cx);
        }

        self.step_the_focus(true, window, cx);
    }

    pub(super) fn tab_back_to_the_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window) && !self.something_stands_over_the_pane(cx) {
            let search = self.typed.search.focus_handle(cx);

            search.focus(window, cx);
            return;
        }

        self.step_the_focus(false, window, cx);
    }

    pub(super) fn leave_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.typed.search.read(cx).is_focused(window) {
            return;
        }

        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn dismiss_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_the_menu(cx) {
            return;
        }

        if self.command_palette.read(cx).is_open() {
            self.escape_command_palette(window, cx);
            return;
        }

        if self.zones.read(cx).name.read(cx).is_focused(window) {
            self.stop_naming_the_zone(window, cx);
            return;
        }

        if self.typed.bookmark_name.read(cx).is_focused(window) {
            self.stop_naming_a_bookmark(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .finding
            .read(cx)
            .is_focused(window)
        {
            self.settings_fields
                .read(cx)
                .finding
                .clone()
                .update(cx, |finding, cx| finding.clear(cx));
            self.leave_filter(window, cx);
            return;
        }

        if self.services.read(cx).search.read(cx).is_focused(window) {
            self.clear_the_services_search(cx);
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .acoustid
            .read(cx)
            .is_focused(window)
        {
            self.put_back_acoustid(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .replication
            .read(cx)
            .is_focused(window)
        {
            self.put_back_replication_token(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .audd
            .read(cx)
            .is_focused(window)
        {
            self.put_back_audd(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .listenbrainz
            .read(cx)
            .is_focused(window)
        {
            self.put_back_listenbrainz(window, cx);
            return;
        }

        if self.an_account_field_is_focused(window, cx) {
            self.put_back_the_account(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .discord_app
            .read(cx)
            .is_focused(window)
        {
            self.leave_discord_app(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .discord_icon
            .read(cx)
            .is_focused(window)
        {
            self.leave_discord_icon(window, cx);
            return;
        }

        if [
            &self.settings_fields.read(cx).sync_server.clone(),
            &self.settings_fields.read(cx).sync_device.clone(),
            &self.settings_fields.read(cx).sync_code.clone(),
        ]
        .iter()
        .any(|field| field.read(cx).is_focused(window))
        {
            self.leave_sync_field(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .minimum_length
            .read(cx)
            .is_focused(window)
        {
            let length = cx
                .global::<ResonateApp>()
                .library
                .music_filters()
                .minimum_length;

            self.settings_fields
                .read(cx)
                .minimum_length
                .clone()
                .update(cx, |field, cx| field.hold(length.seconds().to_string(), cx));
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .organising
            .read(cx)
            .is_focused(window)
        {
            self.put_back_organising(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .root
            .read(cx)
            .is_focused(window)
        {
            self.settings_fields
                .read(cx)
                .root
                .clone()
                .update(cx, |typed, cx| typed.hold(String::new(), cx));
            self.leave_typed_root(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .figure
            .read(cx)
            .is_focused(window)
        {
            self.leave_figure(window, cx);
            return;
        }

        if self
            .settings_fields
            .read(cx)
            .looking
            .read(cx)
            .is_focused(window)
        {
            self.leave_looking(window, cx);
            return;
        }

        if self.matching.read(cx).is_open() {
            self.leave_the_matching(window, cx);
            return;
        }

        let asked = self.sheets.read(cx);

        if asked.naming().is_some() || asked.adding().is_some() {
            self.stop_naming(window, cx);
            return;
        }

        if self.adding_songs_to.is_some() {
            self.finish_adding_songs(cx);
            return;
        }

        if self.pane == Pane::Settings
            && self
                .settings_fields
                .read(cx)
                .finding
                .read(cx)
                .text()
                .is_empty()
            && self.leave_the_settings_page(cx)
        {
            window.focus(&self.focus, cx);
            return;
        }

        self.set_reach(None, cx);
        window.focus(&self.focus, cx);

        if self.typed.search.read(cx).text().is_empty() {
            let scoped = self.library.read(cx).selection() != Selection::Everything;

            if scoped || self.goes_back_to_a_scope(cx) {
                self.step_back(cx);
            }
        } else {
            self.typed.search.update(cx, |search, cx| search.clear(cx));
        }

        cx.notify();
    }

    pub(crate) fn show_everything(&mut self, cx: &mut Context<Self>) {
        self.footsteps.update(cx, |footsteps, _| footsteps.forget());
        self.leave_the_scope(cx);
    }

    pub(super) fn leave_the_scope(&mut self, cx: &mut Context<Self>) {
        pointed::forget();

        if self.library.read(cx).selection() == Selection::Everything {
            return;
        }

        self.attention.moved();
        self.read_from_the_top(cx);
        self.library
            .update(cx, |library, cx| library.select(Selection::Everything, cx));
    }

    pub(crate) fn search_instead(
        &mut self,
        instead: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_everything(cx);
        self.typed.search.update(cx, |search, cx| {
            search.take_focus(window, cx);
            search.set_text(instead, cx);
        });
    }

    pub(crate) fn let_go_of_the_reach_in(&self, shift: Shift, cx: &mut App) {
        self.browsing.update(cx, |browsing, _| {
            browsing.let_go_of_the_reach_where(|held| held == shift);
        });
    }

    pub(super) fn open_the_search(&mut self, cx: &mut Context<Self>) {
        let browsing = matches!(self.pane, Pane::Albums | Pane::Artists | Pane::Tracks);

        if !browsing {
            if self.library.read(cx).selection() != Selection::Everything {
                self.show_everything(cx);
            }

            self.set_pane(Pane::Tracks, cx);
        }

        self.shows.search = SearchShows::Top;
        self.change_the_orders(cx, |orders| orders.ordering = None);
    }

    pub(super) fn leave_the_scroll_for_the_search(&mut self, cx: &mut App) {
        let left = self
            .pane
            .lands_where_it_was_left()
            .then(|| (self.pane, self.top_row(cx)));

        self.searched
            .update(cx, |searched, _| searched.begun_over(left));
    }

    pub(super) fn land_where_the_search_began(&mut self, cx: &mut App) {
        let began = self
            .searched
            .update(cx, |searched, _| searched.where_it_began());

        self.landing_on = began
            .filter(|(pane, _)| *pane == self.pane)
            .map(|(_, at)| at)
            .or(self.landing_on);
    }

    pub(super) fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        let was = self
            .library
            .read(cx)
            .narrowing()
            .unwrap_or_default()
            .to_owned();

        if was == query {
            return;
        }

        self.attention.moved();

        if was.is_empty() {
            self.leave_the_scroll_for_the_search(cx);
            self.open_the_search(cx);
        }

        if query.is_empty() {
            self.land_where_the_search_began(cx);
        }

        self.scrolls(cx).search.set_offset(point(px(0.0), px(0.0)));
        self.read_from_the_top(cx);
        self.browsing.update(cx, |browsing, _| {
            browsing.let_go_of_the_reach_where(|shift| matches!(shift, Shift::Listing(_)));
        });
        self.library
            .update(cx, |library, cx| library.set_query(query, cx));
        cx.notify();
    }

    pub(crate) fn show_playlist(&mut self, opened: Option<PlaylistId>, cx: &mut Context<Self>) {
        if self.library.read(cx).opened() != opened {
            self.read_the_kept_order(opened, cx);
        }

        self.browsing
            .update(cx, |browsing, _| browsing.open_the_rows_of(opened));
        self.library
            .update(cx, |library, cx| library.open_playlist(opened, cx));
    }

    pub(super) fn forget_what_has_gone(&self, library: &Entity<LibraryModel>, cx: &mut App) {
        let listing = library.read(cx);

        if listing.narrowing().is_some() {
            return;
        }

        let held: AHashSet<PlaylistId> = listing
            .playlists()
            .iter()
            .map(|playlist| playlist.id)
            .collect();

        self.browsing
            .update(cx, |browsing, _| browsing.forget_playlists_gone(&held));
    }

    pub(super) fn read_from_the_top(&self, cx: &mut App) {
        let opened = self.library.read(cx).opened();

        self.browsing
            .update(cx, |browsing, _| browsing.read_from_the_top(opened));
    }
}
