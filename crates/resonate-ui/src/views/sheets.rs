use gpui::{App, Context, FocusHandle, WeakFocusHandle, Window};

pub(crate) use self::asked::Sheets;
use crate::views::root::RootView;

mod asked;

const TAB_STOPS_AT_MOST: usize = 128;

const WELCOMING_TRIES: u8 = 3;

pub(crate) const DELETE_PANEL: &str = "delete-sheet-panel";

pub(crate) const LISTEN_PANEL: &str = "listen-sheet-panel";

pub(crate) const MATCHING_PANEL: &str = "matching-sheet-panel";

pub(crate) const PICKER_PANEL: &str = "playlist-picker-panel-focus";

pub(crate) const MAGNIFIER_PANEL: &str = "magnifier-panel";

pub(crate) const RECORD_PANEL: &str = "record-panel";

pub(crate) const WRAPPED_PANEL: &str = "wrapped-panel";

pub(crate) const SHARING_PANEL: &str = "sharing-panel";

pub(crate) const ORDER_PANEL: &str = "order-panel";

pub(crate) const PARTY_OFFER_PANEL: &str = "party-offer-panel";

pub(crate) const LIST_OFFER_PANEL: &str = "list-offer-panel";

pub(crate) const REPLACING_PANEL: &str = "replacing-panel";

pub(crate) const PALETTE_PANEL: &str = "command-palette-panel";

pub(crate) const SHORTCUTS_PANEL: &str = "shortcuts-panel";

pub(crate) const WELCOME_PANEL: &str = "welcome-panel";

pub(crate) const WELCOME_NEXT: &str = "welcome-next";

pub(crate) const KEEP_THE_TRACK: &str = "keep-the-track";

pub(crate) const KEEP_THE_LOSSY_SONGS: &str = "keep-the-lossy-songs";

pub(crate) const NOT_JOINING: &str = "not-joining-the-party";

pub(crate) const NOT_JOINING_THE_LIST: &str = "not-joining-the-list";

pub(crate) const LISTEN_CLOSE: &str = "listen-close";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sheet {
    Deleting,
    Replacing,
    Offering,
    OfferingAList,
    Listening,
    Magnifying,
    Naming,
    Typing,
    Recording,
    Wrapped,
    Sharing,
    Shortcuts,
    Ordering,
    CommandPalette,
    Welcome,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Welcome {
    Nowhere,
    Control(&'static str),
    Panel(&'static str),
}

impl Sheet {
    pub(crate) const fn panel(self) -> Option<&'static str> {
        match self {
            Self::Deleting => Some(DELETE_PANEL),
            Self::Replacing => Some(REPLACING_PANEL),
            Self::Offering => Some(PARTY_OFFER_PANEL),
            Self::OfferingAList => Some(LIST_OFFER_PANEL),
            Self::Listening => Some(LISTEN_PANEL),
            Self::Magnifying => Some(MAGNIFIER_PANEL),
            Self::Naming => Some(PICKER_PANEL),
            Self::Typing => Some(MATCHING_PANEL),
            Self::Recording => Some(RECORD_PANEL),
            Self::Wrapped => Some(WRAPPED_PANEL),
            Self::Sharing => Some(SHARING_PANEL),
            Self::Shortcuts => Some(SHORTCUTS_PANEL),
            Self::Ordering => Some(ORDER_PANEL),
            Self::CommandPalette => Some(PALETTE_PANEL),
            Self::Welcome => Some(WELCOME_PANEL),
            Self::Menu => None,
        }
    }

    pub(crate) const fn welcome(self) -> Welcome {
        match self {
            Self::Deleting => Welcome::Control(KEEP_THE_TRACK),
            Self::Replacing => Welcome::Control(KEEP_THE_LOSSY_SONGS),
            Self::Offering => Welcome::Control(NOT_JOINING),
            Self::OfferingAList => Welcome::Control(NOT_JOINING_THE_LIST),
            Self::Listening => Welcome::Control(LISTEN_CLOSE),
            Self::Magnifying => Welcome::Panel(MAGNIFIER_PANEL),
            Self::Recording => Welcome::Panel(RECORD_PANEL),
            Self::Wrapped => Welcome::Panel(WRAPPED_PANEL),
            Self::Sharing => Welcome::Panel(SHARING_PANEL),
            Self::Shortcuts => Welcome::Panel(SHORTCUTS_PANEL),
            Self::Ordering => Welcome::Panel(ORDER_PANEL),
            Self::Welcome => Welcome::Control(WELCOME_NEXT),
            Self::Naming | Self::Typing | Self::CommandPalette | Self::Menu => Welcome::Nowhere,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Unchanged,
    Opened,
    Replaced,
    Closed,
}

impl Change {
    pub(crate) const fn of(before: Option<Sheet>, now: Option<Sheet>) -> Self {
        match (before, now) {
            (None, None) => Self::Unchanged,
            (None, Some(_)) => Self::Opened,
            (Some(_), None) => Self::Closed,
            (Some(before), Some(now)) if before as u8 == now as u8 => Self::Unchanged,
            (Some(_), Some(_)) => Self::Replaced,
        }
    }
}

#[derive(Default)]
pub(crate) struct Standing {
    sheet: Option<Sheet>,
    opener: Option<WeakFocusHandle>,
    offered: Option<WeakFocusHandle>,
    welcomed: bool,
    tries: u8,
}

impl Standing {
    pub(crate) fn offer(&mut self, opener: Option<FocusHandle>) {
        self.offered = opener.map(|opener| opener.downgrade());
    }

    fn opened(&mut self, now: Option<FocusHandle>) {
        self.opener = self
            .offered
            .take()
            .or_else(|| now.map(|now| now.downgrade()));
        self.welcomed = false;
        self.tries = 0;
    }

    fn replaced(&mut self) {
        self.welcomed = false;
        self.tries = 0;
    }

    fn closed(&mut self) -> Option<FocusHandle> {
        self.welcomed = true;
        self.offered = None;
        self.opener.take().and_then(|opener| opener.upgrade())
    }

    fn changed(
        &mut self,
        change: Change,
        now: Option<Sheet>,
        focused: Option<FocusHandle>,
    ) -> Option<FocusHandle> {
        self.sheet = now;
        match change {
            Change::Unchanged => None,

            Change::Opened => {
                self.opened(focused);
                None
            }

            Change::Replaced => {
                self.replaced();
                None
            }

            Change::Closed => self.closed(),
        }
    }

    fn welcome_tried(&mut self, landed: bool) -> bool {
        let tries_again = !landed && self.tried_to_welcome();

        self.welcomed = !tries_again;
        tries_again
    }

    fn tried_to_welcome(&mut self) -> bool {
        self.tries += 1;
        self.tries <= WELCOMING_TRIES
    }
}

impl RootView {
    pub(crate) fn sheet_in_front(&self, cx: &App) -> Option<Sheet> {
        let asked = self.sheets.read(cx);

        if asked.deleting().is_some() {
            Some(Sheet::Deleting)
        } else if asked.replacing().is_some() {
            Some(Sheet::Replacing)
        } else if self.social.read(cx).party_offered.is_some() {
            Some(Sheet::Offering)
        } else if self.social.read(cx).list_offered.is_some() {
            Some(Sheet::OfferingAList)
        } else if self.listen.read(cx).is_open() {
            Some(Sheet::Listening)
        } else if self.magnified(cx).is_some() {
            Some(Sheet::Magnifying)
        } else if self.matching.read(cx).is_open() {
            Some(Sheet::Typing)
        } else if asked.adding().is_some() {
            Some(Sheet::Naming)
        } else if self.record(cx).is_some() {
            Some(Sheet::Recording)
        } else if self.social.read(cx).wrapped.is_some() {
            Some(Sheet::Wrapped)
        } else if self.social.read(cx).sharing.is_some() {
            Some(Sheet::Sharing)
        } else if asked.shortcuts_open() {
            Some(Sheet::Shortcuts)
        } else if self.command_palette.read(cx).is_open() {
            Some(Sheet::CommandPalette)
        } else if self.orders(cx).ordering.is_some() {
            Some(Sheet::Ordering)
        } else if asked.welcome().is_some() {
            Some(Sheet::Welcome)
        } else if self.menu_is_open(cx) {
            Some(Sheet::Menu)
        } else {
            None
        }
    }

    pub(crate) fn remember_the_opener(&mut self, window: &Window, cx: &mut Context<Self>) {
        let opener = window.focused(cx);

        self.sheets
            .update(cx, |sheets, _| sheets.standing.offer(opener));
    }

    pub(crate) fn keep_the_focus_with_the_sheets(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sheet_panels.opening();

        let now = self.sheet_in_front(cx);
        let change = Change::of(self.sheets.read(cx).standing.sheet, now);
        let focused = window.focused(cx);

        let opener = self.sheets.update(cx, |sheets, _| {
            sheets.standing.changed(change, now, focused)
        });

        if change == Change::Closed {
            match opener {
                Some(opener) => self.return_the_focus_to(&opener, window, cx),
                None if self.focus_is_adrift(window, cx) => window.focus(&self.focus, cx),
                None => {}
            }
        }

        let Some(sheet) = now else {
            return;
        };

        if self.sheets.read(cx).standing.welcomed {
            return;
        }

        self.welcome_into(sheet, window, cx);
    }

    fn welcome_into(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = match sheet.welcome() {
            Welcome::Nowhere => None,
            Welcome::Control(named) => self.controls.handle(named),
            Welcome::Panel(named) => self.sheet_panels.handle(named),
        };
        let landed = wanted.is_some() || sheet.welcome() == Welcome::Nowhere;

        if let Some(handle) = wanted {
            window.focus(&handle, cx);
        }

        if self
            .sheets
            .update(cx, |sheets, _| sheets.standing.welcome_tried(landed))
        {
            cx.notify();
        }
    }

    fn return_the_focus_to(
        &self,
        opener: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.focus_is_adrift(window, cx) {
            window.focus(opener, cx);
        }
    }

    fn focus_is_adrift(&self, window: &Window, cx: &Context<Self>) -> bool {
        match window.focused(cx) {
            None => true,

            Some(here) => {
                here == self.focus
                    || here == *self.menu.read(cx).focus()
                    || self.controls.owns(&here)
                    || self.standing_controls.owns(&here)
                    || self.settings_pane.read(cx).remotely.controls.owns(&here)
                    || self.sheet_panels.owns(&here)
            }
        }
    }

    pub(crate) fn front_panel(&self, cx: &App) -> Option<FocusHandle> {
        self.sheets
            .read(cx)
            .standing
            .sheet
            .and_then(Sheet::panel)
            .and_then(|named| self.sheet_panels.handle(named))
    }

    pub(crate) fn step_the_focus(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.front_panel(cx) else {
            match forward {
                true => window.focus_next(cx),
                false => window.focus_prev(cx),
            }

            return;
        };

        for _ in 0..TAB_STOPS_AT_MOST {
            match forward {
                true => window.focus_next(cx),
                false => window.focus_prev(cx),
            }

            if panel.contains_focused(window, cx) {
                return;
            }
        }

        window.focus(&panel, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{ScrollHandle, TestAppContext, px, size};
    use resonate_core::PlaylistId;
    use resonate_library::Library;

    use super::*;
    use crate::{
        driven::{Driven, WIDE},
        views::wrapped::tests::a_deck,
    };

    const A_SHORT_WINDOW: f32 = 120.0;

    const A_WINDOW_THE_SLIDE_FITS_BADLY: f32 = 250.0;

    const SCROLLED_PAST_ANY_END: f32 = 100_000.0;

    fn opened_short(cx: &mut TestAppContext) -> Driven {
        opened_this_tall(cx, A_SHORT_WINDOW)
    }

    fn opened_this_tall(cx: &mut TestAppContext, height: f32) -> Driven {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
        let mut driven = Driven::open(cx, library);

        driven.cx.simulate_resize(size(px(WIDE), px(height)));
        driven.settle();
        driven
    }

    fn through_root(driven: &mut Driven, act: impl FnOnce(&mut RootView, &mut Context<RootView>)) {
        let root = driven.root.clone();

        driven.cx.update(|window, cx| {
            root.update(cx, |root, cx| {
                act(root, cx);
                window.focus(&root.focus, cx);
            });
        });
        driven.settle();
    }

    fn scrolled_down(driven: &mut Driven, selector: &'static str) -> ScrollHandle {
        let handle = driven.scroll_handle_of(selector);

        assert_eq!(handle.offset().y, px(0.0), "{selector} opened scrolled");

        driven.scroll(selector, SCROLLED_PAST_ANY_END);

        assert!(
            handle.offset().y < px(0.0),
            "{selector} did not scroll in the window it opened in"
        );
        handle
    }

    fn scrolled_just_past(
        driven: &mut Driven,
        pane: &'static str,
        element: &'static str,
    ) -> String {
        let handle = driven.scroll_handle_of(pane);

        let centre = driven.centre_of(element).y;
        let by = centre - handle.bounds().top() + px(2.0);

        driven.scroll(pane, f32::from(by));

        driven.refusal_of_a_press_on(element)
    }

    fn a_deck_shown(root: &mut RootView, cx: &mut Context<RootView>) {
        root.social
            .update(cx, |social, _| social.show_the_deck(a_deck()));
    }

    #[gpui::test]
    fn a_press_on_a_control_the_shortcuts_sheet_scrolled_out_of_view_is_refused(
        cx: &mut TestAppContext,
    ) {
        let mut driven = opened_short(cx);

        through_root(&mut driven, RootView::open_the_shortcuts);

        let said = scrolled_just_past(&mut driven, "shortcuts-sheet", "shortcuts-close");

        assert!(said.contains("shortcuts-close"), "{said}");
        assert!(said.contains("scroll it into reach first"), "{said}");
    }

    #[gpui::test]
    fn a_press_on_the_welcomes_body_scrolled_out_of_view_is_refused(cx: &mut TestAppContext) {
        let mut driven = opened_short(cx);

        through_root(&mut driven, RootView::welcome);

        let said = scrolled_just_past(&mut driven, "welcome-body", "welcome-placed");

        assert!(said.contains("welcome-placed"), "{said}");
        assert!(said.contains("scroll it into reach first"), "{said}");
    }

    #[gpui::test]
    fn the_shortcuts_sheet_opens_at_its_top_after_it_was_closed_scrolled(cx: &mut TestAppContext) {
        let mut driven = opened_short(cx);

        through_root(&mut driven, RootView::open_the_shortcuts);

        let handle = scrolled_down(&mut driven, "shortcuts-sheet");

        through_root(&mut driven, RootView::close_the_shortcuts);

        assert_eq!(handle.offset().y, px(0.0));

        through_root(&mut driven, RootView::open_the_shortcuts);

        assert_eq!(
            driven.scroll_handle_of("shortcuts-sheet").offset().y,
            px(0.0)
        );
    }

    #[gpui::test]
    fn the_welcome_is_back_at_its_top_on_each_turn_and_each_time_it_opens(cx: &mut TestAppContext) {
        let mut driven = opened_short(cx);

        through_root(&mut driven, RootView::welcome);

        let handle = scrolled_down(&mut driven, "welcome-body");

        through_root(&mut driven, |root, cx| {
            root.turn_the_welcome(1, cx);
        });

        assert_eq!(handle.offset().y, px(0.0));

        driven.scroll("welcome-body", SCROLLED_PAST_ANY_END);

        through_root(&mut driven, RootView::leave_the_welcome);
        through_root(&mut driven, RootView::welcome);

        assert_eq!(driven.scroll_handle_of("welcome-body").offset().y, px(0.0));
    }

    #[gpui::test]
    fn wrapped_is_back_at_the_top_of_each_slide_and_each_time_it_opens(cx: &mut TestAppContext) {
        let mut driven = opened_this_tall(cx, A_WINDOW_THE_SLIDE_FITS_BADLY);

        through_root(&mut driven, a_deck_shown);

        let handle = scrolled_down(&mut driven, "wrapped-slide-body");

        through_root(&mut driven, |root, cx| {
            root.turn_the_slide(1, cx);
        });

        assert!(
            handle.max_offset().y.abs() > px(0.0),
            "the next slide fits, so a clamped offset would pass"
        );
        assert_eq!(handle.offset().y, px(0.0));

        driven.scroll("wrapped-slide-body", SCROLLED_PAST_ANY_END);

        through_root(&mut driven, RootView::close_wrapped);
        through_root(&mut driven, a_deck_shown);

        assert_eq!(
            driven.scroll_handle_of("wrapped-slide-body").offset().y,
            px(0.0)
        );
    }

    #[gpui::test]
    fn the_sharing_sheet_opens_at_its_top_after_it_was_closed_scrolled(cx: &mut TestAppContext) {
        let mut driven = opened_short(cx);

        let playlist = PlaylistId::new(1).expect("an id above zero");

        through_root(&mut driven, |root, cx| root.open_sharing(playlist, cx));

        let handle = scrolled_down(&mut driven, "sharing-sheet");

        through_root(&mut driven, RootView::close_sharing);

        assert_eq!(handle.offset().y, px(0.0));

        through_root(&mut driven, |root, cx| root.open_sharing(playlist, cx));

        assert_eq!(driven.scroll_handle_of("sharing-sheet").offset().y, px(0.0));
    }

    #[test]
    fn a_sheet_opening_replacing_or_closing_is_told_apart() {
        assert_eq!(Change::of(None, None), Change::Unchanged);
        assert_eq!(Change::of(None, Some(Sheet::Deleting)), Change::Opened);
        assert_eq!(
            Change::of(Some(Sheet::Deleting), Some(Sheet::Deleting)),
            Change::Unchanged
        );
        assert_eq!(
            Change::of(Some(Sheet::Menu), Some(Sheet::Deleting)),
            Change::Replaced
        );
        assert_eq!(Change::of(Some(Sheet::Naming), None), Change::Closed);
    }

    #[test]
    fn a_sheet_with_a_control_to_land_on_lands_on_the_safe_one() {
        assert_eq!(
            Sheet::Deleting.welcome(),
            Welcome::Control(KEEP_THE_TRACK),
            "no key may land on the control that deletes"
        );
        assert_eq!(
            Sheet::Offering.welcome(),
            Welcome::Control(NOT_JOINING),
            "no key may land on the control that joins"
        );
        assert_eq!(
            Sheet::OfferingAList.welcome(),
            Welcome::Control(NOT_JOINING_THE_LIST),
            "no key may land on the control that joins a stranger's server"
        );
        assert_eq!(
            Sheet::Replacing.welcome(),
            Welcome::Control(KEEP_THE_LOSSY_SONGS),
            "no key may land on the control that replaces"
        );
        assert_eq!(Sheet::Listening.welcome(), Welcome::Control(LISTEN_CLOSE));
        assert_eq!(Sheet::Magnifying.welcome(), Welcome::Panel(MAGNIFIER_PANEL));
        assert_eq!(Sheet::Ordering.welcome(), Welcome::Panel(ORDER_PANEL));
        assert_eq!(Sheet::Naming.welcome(), Welcome::Nowhere);
        assert_eq!(Sheet::Menu.panel(), None);
    }
}
