mod accounts;
mod guide;
mod steps;
#[cfg(test)]
mod tests;

use gpui::{
    AppContext as _, Context, Div, Entity, FontWeight, KeyDownEvent, MouseButton, Pixels,
    ScrollHandle, SharedString, Stateful, Window, div, point, prelude::*, px, rgb,
};
use resonate_library::SearchOrder;

pub(crate) use self::accounts::Account;
use crate::{
    ResonateApp, Setting, keys, motion, theme,
    views::{
        chrome,
        kit::{self, Arrow, Reading as _, Tone},
        root::RootView,
        sheets::{WELCOME_NEXT, WELCOME_PANEL},
        spoken::Spoken as _,
    },
    words,
};

const DOT: f32 = 6.0;

const DOT_HELD: f32 = 22.0;

const BACK: &str = "welcome-back";

const SKIP: &str = "welcome-skip";

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Step {
    Greeting,
    Look,
    Library,
    Accounts,
    Guide,
    Done,
}

impl Step {
    pub(crate) const ALL: [Self; 6] = [
        Self::Greeting,
        Self::Look,
        Self::Library,
        Self::Accounts,
        Self::Guide,
        Self::Done,
    ];

    pub(crate) fn offered(accounts: bool) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|step| accounts || *step != Self::Accounts)
            .collect()
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Greeting => words::welcome::step_greeting(),
            Self::Look => words::welcome::step_look(),
            Self::Library => words::welcome::step_library(),
            Self::Accounts => words::welcome::step_accounts(),
            Self::Guide => words::welcome::step_guide(),
            Self::Done => words::welcome::step_done(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Travel {
    Onward,
    Back,
}

pub(crate) struct WelcomeTour {
    steps: Vec<Step>,
    at: usize,
    travel: Travel,
    turns: usize,
    opened: Option<Account>,
    main: Option<Account>,
    refocus: bool,
    scroll: ScrollHandle,
}

impl WelcomeTour {
    pub(crate) fn new(accounts: bool) -> Self {
        Self {
            steps: Step::offered(accounts),
            at: 0,
            travel: Travel::Onward,
            turns: 0,
            opened: None,
            main: None,
            refocus: false,
            scroll: ScrollHandle::new(),
        }
    }

    pub(crate) fn step(&self) -> Step {
        self.steps.get(self.at).copied().unwrap_or(Step::Done)
    }

    pub(crate) fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub(crate) const fn at(&self) -> usize {
        self.at
    }

    pub(crate) const fn turns(&self) -> usize {
        self.turns
    }

    pub(crate) const fn scroll(&self) -> &ScrollHandle {
        &self.scroll
    }

    pub(crate) fn is_last(&self) -> bool {
        self.at + 1 >= self.steps.len()
    }

    pub(crate) const fn is_first(&self) -> bool {
        self.at == 0
    }

    pub(crate) const fn opened(&self) -> Option<Account> {
        self.opened
    }

    pub(crate) const fn main(&self) -> Option<Account> {
        self.main
    }

    fn lead_with(&mut self, main: Option<Account>, linked: bool) {
        self.main = main;

        if main.is_some() && !linked {
            self.opened = main;
        }
    }

    pub(crate) fn turned_by(&mut self, by: i32) -> bool {
        let last = self.steps.len().saturating_sub(1);
        let Some(to) = self
            .at
            .checked_add_signed(by as isize)
            .map(|to| to.min(last))
        else {
            return false;
        };

        if to == self.at {
            return false;
        }

        self.travel = if to > self.at {
            Travel::Onward
        } else {
            Travel::Back
        };
        self.at = to;
        self.turns += 1;
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        self.opened = None;
        self.refocus = true;
        true
    }

    pub(crate) fn open(&mut self, account: Account) {
        self.opened = match self.opened {
            Some(opened) if opened == account => None,
            Some(_) | None => Some(account),
        };
    }

    fn take_the_refocus(&mut self) -> bool {
        std::mem::take(&mut self.refocus)
    }

    fn place_said(&self) -> String {
        words::welcome::StepPlace {
            at: self.at + 1,
            count: self.steps.len(),
            step: self.step().label(),
        }
        .said()
    }

    fn step_of(&self) -> String {
        words::welcome::StepOf {
            at: self.at + 1,
            count: self.steps.len(),
        }
        .said()
    }

    fn slides_from(&self) -> Pixels {
        let onward = self.travel == Travel::Onward;

        if onward != kit::right_to_left() {
            motion::SLIDES_BY
        } else {
            -motion::SLIDES_BY
        }
    }
}

fn back_hint() -> String {
    keys::keyed(words::welcome::back_hint(), &[key!(seek_back)])
}

fn next_hint() -> String {
    keys::keyed(words::welcome::next_hint(), &[key!(seek)])
}

fn leave_hint() -> String {
    keys::keyed(words::welcome::leave_hint(), &[key!(leave)])
}

impl RootView {
    pub(crate) fn welcome(&mut self, cx: &mut Context<Self>) {
        if self.sheets.read(cx).welcome().is_some() {
            return;
        }

        let accounts = !Account::offered_in(cx.global::<ResonateApp>()).is_empty();
        let tour = cx.new(|_| WelcomeTour::new(accounts));

        self.sheets
            .update(cx, |sheets, cx| sheets.welcome_with(tour, cx));
        cx.notify();
    }

    pub(crate) fn leave_the_welcome(&mut self, cx: &mut Context<Self>) {
        self.store(&Setting::Welcomed(true), cx);
        self.sheets
            .update(cx, |sheets, cx| sheets.let_the_welcome_go(cx));
        cx.notify();
    }

    pub(crate) fn turn_the_welcome(&mut self, by: i32, cx: &mut Context<Self>) -> bool {
        let Some(tour) = self.sheets.read(cx).welcome().cloned() else {
            return false;
        };

        if tour.update(cx, |tour, _| tour.turned_by(by)) {
            cx.notify();
        }
        true
    }

    pub(crate) fn onward_in_the_welcome(&mut self, cx: &mut Context<Self>) {
        let last = self
            .sheets
            .read(cx)
            .welcome()
            .is_some_and(|tour| tour.read(cx).is_last());

        if last {
            self.leave_the_welcome(cx);
        } else {
            self.turn_the_welcome(1, cx);
        }
    }

    pub(crate) fn open_the_account(&mut self, account: Account, cx: &mut Context<Self>) {
        let Some(tour) = self.sheets.read(cx).welcome().cloned() else {
            return;
        };

        tour.update(cx, |tour, _| tour.open(account));
        cx.notify();
    }

    pub(crate) fn lead_the_search_with(&mut self, main: Option<Account>, cx: &mut Context<Self>) {
        let Some(tour) = self.sheets.read(cx).welcome().cloned() else {
            return;
        };
        let linked = main.is_some_and(|main| main.is_linked_in(cx.global::<ResonateApp>()));

        tour.update(cx, |tour, _| tour.lead_with(main, linked));

        match main {
            Some(_) => self.follow_the_main_service(cx),
            None => self.search_in_this_order(SearchOrder::default(), cx),
        }

        cx.notify();
    }

    pub(crate) fn follow_the_main_service(&mut self, cx: &mut Context<Self>) {
        let main = self
            .sheets
            .read(cx)
            .welcome()
            .and_then(|tour| tour.read(cx).main());
        let order = main.and_then(|main| main.led_by_this_in(cx.global::<ResonateApp>()));

        if let Some(order) = order {
            self.search_in_this_order(order, cx);
        }
    }

    fn welcome_heard(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let arrow = match keystroke.key.as_str() {
            "left" => Arrow::Left,
            "right" => Arrow::Right,
            _ => return,
        };

        if keystroke.modifiers.modified() {
            return;
        }

        self.turn_the_welcome(arrow.step(), cx);
        cx.stop_propagation();
    }

    pub(crate) fn welcome_drawn(
        &mut self,
        tour: &Entity<WelcomeTour>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.controls.opening();

        let corners = chrome::rounded_within_the_frame(window);
        let held = tour.read(cx);
        let step = held.step();
        let placed = held.place_said();
        let turns = held.turns();
        let from = held.slides_from();
        let scroll = held.scroll().clone();

        let top = self.welcome_top(tour, window, cx);
        let shown = self.step_drawn(step, tour, cx);
        let foot = (step != Step::Greeting).then(|| self.welcome_foot(tour, cx));

        if tour.update(cx, |tour, _| tour.take_the_refocus()) {
            self.refocus_the_welcome(window, cx);
        }

        div()
            .id("welcome")
            .dialog(words::welcome::dialog())
            .track_focus(&self.sheet_panels.holding(WELCOME_PANEL, cx))
            .debug_selector(|| "welcome".to_owned())
            .on_key_down(cx.listener(Self::welcome_heard))
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .bg(rgb(theme::background()))
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
            .child(top)
            .child(
                div()
                    .id(("welcome-body", turns))
                    .debug_selector(|| "welcome-body".to_owned())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(
                        div()
                            .id("welcome-placed")
                            .debug_selector(|| "welcome-placed".to_owned())
                            .read_plainly(&placed)
                            .flex()
                            .flex_col()
                            .w_full()
                            .max_w(px(theme::welcome_column()))
                            .mx_auto()
                            .my_auto()
                            .px_6()
                            .py_8()
                            .child(motion::slid_in(shown, ("welcome-step", turns), from)),
                    ),
            )
            .when_some(foot, |welcome, foot| {
                welcome.child(
                    foot.rounded_bl(corners.bottom_left)
                        .rounded_br(corners.bottom_right),
                )
            })
    }

    fn refocus_the_welcome(&self, window: &mut Window, cx: &mut Context<Self>) {
        let on_a_turn = [BACK, WELCOME_NEXT]
            .into_iter()
            .filter_map(|named| self.controls.handle(named))
            .any(|handle| handle.is_focused(window));

        if on_a_turn {
            return;
        }

        if let Some(next) = self.controls.handle(WELCOME_NEXT) {
            window.focus(&next, cx);
        }
    }

    fn welcome_top(
        &self,
        tour: &Entity<WelcomeTour>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let held = tour.read(cx);
        let moves_the_window = chrome::the_header_moves_the_window(window);
        let controls_are_ours = chrome::the_window_controls_are_ours(window);
        let skips = !matches!(held.step(), Step::Greeting | Step::Done);
        let placed = held.place_said();
        let count = held.steps().len();
        let at = held.at();

        let mut dots = div()
            .id("welcome-progress")
            .read_plainly(&placed)
            .flex_in_reading_order()
            .items_center()
            .gap_1p5();

        for place in 0..count {
            let lit = place <= at;
            let current = place == at;
            let colour = if lit {
                theme::accent()
            } else {
                theme::soft_edge()
            };

            dots = dots.child(motion::flips(
                div().h(px(DOT)).rounded_full().bg(rgb(colour)),
                ("welcome-dot", place),
                current,
                |dot, from, to, share| {
                    dot.w(px(motion::between(
                        DOT,
                        DOT_HELD,
                        motion::turned(from, to, share),
                    )))
                },
            ));
        }

        div()
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .gap_4()
            .h(px(theme::header_height()))
            .px_4()
            .when(moves_the_window, chrome::titlebar)
            .child(self.wordmark(window))
            .child(
                div()
                    .flex_in_reading_order()
                    .flex_1()
                    .min_w(px(0.0))
                    .items_center()
                    .justify_center()
                    .child(dots),
            )
            .child(
                div()
                    .flex_in_reading_order()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .w(px(theme::sidebar_width() - 32.0))
                    .justify_at_the_end()
                    .when(kit::right_to_left(), |bar| {
                        bar.when_some(chrome::room_for_the_traffic_lights(window), |bar, room| {
                            bar.pl(room)
                        })
                    })
                    .when(skips, |bar| {
                        bar.child(
                            self.in_the_ring(
                                SKIP,
                                kit::button(
                                    SKIP,
                                    None,
                                    words::welcome::skip_setup(),
                                    words::welcome::skip_setup_hint(),
                                    Tone::Ghost,
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    |_, _, cx| {
                                        cx.stop_propagation();
                                    },
                                ),
                                |this, _, cx| this.leave_the_welcome(cx),
                                cx,
                            ),
                        )
                    })
                    .when(controls_are_ours, |bar| {
                        bar.child(self.window_controls(window, cx))
                    }),
            )
    }

    fn welcome_foot(&self, tour: &Entity<WelcomeTour>, cx: &mut Context<Self>) -> Div {
        let held = tour.read(cx);
        let first = held.is_first();
        let last = held.is_last();

        let back = if first {
            kit::button_when(
                kit::Press::Greyed,
                BACK,
                None,
                words::welcome::back(),
                back_hint(),
                Tone::Ghost,
            )
        } else {
            self.in_the_ring(
                BACK,
                kit::button(BACK, None, words::welcome::back(), back_hint(), Tone::Ghost),
                |this, _, cx| {
                    this.turn_the_welcome(-1, cx);
                },
                cx,
            )
        };
        let (label, saying) = if last {
            (
                words::welcome::start_listening(),
                words::welcome::start_listening_hint().to_owned(),
            )
        } else {
            (words::welcome::next(), next_hint())
        };

        div()
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .gap_3()
            .px_6()
            .py_3()
            .border_t_1()
            .border_color(rgb(theme::border()))
            .bg(rgb(theme::surface()))
            .child(back)
            .child(div().flex_1())
            .child(self.onward(label, saying, cx))
    }

    fn onward(
        &self,
        label: &'static str,
        saying: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.in_the_ring(
            WELCOME_NEXT,
            kit::button(WELCOME_NEXT, None, label, saying, Tone::Primary),
            |this, _, cx| this.onward_in_the_welcome(cx),
            cx,
        )
    }

    fn skip_quietly(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.in_the_ring(
            SKIP,
            kit::button(
                SKIP,
                None,
                words::welcome::skip_setup(),
                leave_hint(),
                Tone::Ghost,
            ),
            |this, _, cx| this.leave_the_welcome(cx),
            cx,
        )
    }
}

fn step_heading(title: &'static str, lead: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .id(title)
                .headed(1, title)
                .text_size(px(theme::text_title()))
                .line_height(px(theme::text_title() * 1.2))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(theme::text()))
                .child(kit::paragraph(title)),
        )
        .child(
            div()
                .id(lead)
                .read_plainly(lead)
                .text_size(px(theme::text_base()))
                .line_height(px(theme::text_base() * 1.5))
                .text_color(rgb(theme::muted()))
                .child(kit::paragraph(lead)),
        )
}

fn eyebrow_of(tour: &WelcomeTour) -> Stateful<Div> {
    kit::eyebrow(tour.step_of()).text_color(rgb(theme::accent()))
}
