use std::time::Duration;

use gpui::{
    App, Context, CursorStyle, Div, MouseButton, MouseDownEvent, Pixels, Point, Stateful, Task,
    div, prelude::*, px, rgb,
};
use resonate_core::Sidebar;

use super::RootView;
use crate::{
    Setting,
    icons::Icon,
    theme,
    views::kit::{self, Reading as _, Side},
    words,
};

const EDGE: &str = "sidebar-edge";

const EDGE_REACHES_INTO_THE_SIDEBAR: f32 = 2.0;

const EDGE_IS_WIDE: f32 = 5.0;

const EDGE_LIGHTS_AFTER: Duration = Duration::from_millis(250);

const EDGE_LINE: f32 = 2.0;

const A_DOUBLE_PRESS: usize = 2;

#[derive(Clone, Copy)]
pub(crate) struct SidebarGrip {
    pressed_at: Pixels,
    wide: Pixels,
    was: Sidebar,
}

pub(crate) enum EdgePointed {
    Away,
    Settling(#[expect(dead_code, reason = "dropped to call the lighting off")] Task<()>),
    Lit,
}

impl SidebarGrip {
    fn reaching(self, at: Pixels) -> Sidebar {
        let moved = match Side::end() {
            Side::Right => at - self.pressed_at,
            Side::Left => self.pressed_at - at,
        };

        theme::sidebar_reaching(f32::from(self.wide + moved), self.was)
    }
}

impl RootView {
    pub(super) fn sidebar_edge(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let lit = self.sidebar_is_held(cx) || self.sidebar_edge_is_lit(cx);

        div()
            .id(EDGE)
            .debug_selector(|| EDGE.to_owned())
            .absolute()
            .top_0()
            .bottom_0()
            .inset_at_the_start(px(theme::sidebar_width() - EDGE_REACHES_INTO_THE_SIDEBAR))
            .w(px(EDGE_IS_WIDE))
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .inset_at_the_start(px(0.0))
                    .w(px(EDGE_LINE))
                    .when(lit, |line| line.bg(rgb(theme::outline()))),
            )
            .on_hover(cx.listener(|this, over: &bool, _, cx| this.point_at_the_edge(*over, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();

                    if event.click_count == A_DOUBLE_PRESS {
                        this.keep_the_sidebar(Sidebar::default(), cx);
                        return;
                    }

                    let grip = SidebarGrip {
                        pressed_at: event.position.x,
                        wide: px(theme::sidebar_width()),
                        was: theme::sidebar(),
                    };

                    this.rails.update(cx, |rails, _| rails.sidebar = Some(grip));
                    cx.notify();
                }),
            )
    }

    fn sidebar_edge_is_lit(&self, cx: &App) -> bool {
        matches!(self.rails.read(cx).sidebar_edge, EdgePointed::Lit)
    }

    fn point_at_the_edge(&self, over: bool, cx: &mut Context<Self>) {
        let pointed = if over {
            EdgePointed::Settling(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(EDGE_LIGHTS_AFTER).await;

                let _ = this.update(cx, |this, cx| {
                    this.rails
                        .update(cx, |rails, _| rails.sidebar_edge = EdgePointed::Lit);
                    cx.notify();
                });
            }))
        } else {
            EdgePointed::Away
        };

        self.rails
            .update(cx, |rails, _| rails.sidebar_edge = pointed);
        cx.notify();
    }

    pub(crate) fn sidebar_is_held(&self, cx: &App) -> bool {
        self.rails.read(cx).sidebar.is_some()
    }

    pub(crate) fn drag_the_sidebar(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(grip) = self.rails.read(cx).sidebar else {
            return;
        };
        let reached = grip.reaching(at.x);

        if reached != theme::sidebar() {
            theme::lay_the_sidebar(reached);
            cx.notify();
        }
    }

    pub(crate) fn let_the_sidebar_go(&mut self, cx: &mut Context<Self>) {
        let Some(grip) = self.rails.update(cx, |rails, _| rails.sidebar.take()) else {
            return;
        };
        let laid = theme::sidebar();

        if laid != grip.was {
            self.store_the_sidebar(laid, cx);
        }

        cx.notify();
    }

    pub(crate) fn keep_the_sidebar(&mut self, sidebar: Sidebar, cx: &mut Context<Self>) {
        theme::lay_the_sidebar(sidebar);
        self.store_the_sidebar(sidebar, cx);
        cx.notify();
    }

    fn store_the_sidebar(&mut self, sidebar: Sidebar, cx: &mut Context<Self>) {
        self.store(&Setting::SidebarWidth(sidebar.width), cx);
        self.store(&Setting::CompactSidebar(sidebar.compact), cx);
    }

    pub(crate) fn turn_the_sidebar(&mut self, cx: &mut Context<Self>) {
        let sidebar = theme::sidebar();

        self.keep_the_sidebar(
            Sidebar {
                compact: !sidebar.compact,
                ..sidebar
            },
            cx,
        );
    }

    pub(super) fn sidebar_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let saying = if theme::sidebar().compact {
            words::root::whole_sidebar_hint()
        } else {
            words::root::compact_sidebar_hint()
        };

        self.in_the_standing_ring(
            "turn-the-sidebar",
            kit::icon_button("turn-the-sidebar", Icon::Sidebar, saying)
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
            |this, _, cx| this.turn_the_sidebar(cx),
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, MouseExitEvent, TestAppContext, point};
    use resonate_core::SidebarWidth;
    use resonate_lab::SceneName;

    use super::*;
    use crate::{
        driven::{Driven, recording_what_is_stored},
        settings::SettingChange,
    };

    fn edge_is_lit(driven: &mut Driven) -> bool {
        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.read(cx).sidebar_edge_is_lit(cx))
    }

    fn rested(driven: &mut Driven) {
        driven.cx.executor().advance_clock(EDGE_LIGHTS_AFTER);
        driven.settle();
    }

    fn carried_to(driven: &mut Driven, across: f32) -> Sidebar {
        let edge = driven.bounds_of(EDGE).center();

        driven.drag(edge, point(px(across), edge.y));

        theme::sidebar()
    }

    #[gpui::test]
    fn the_edge_carries_the_sidebar_no_further_than_its_range_and_folds_it_to_marks(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, _staged) = Driven::staged(cx, SceneName::HugeLibrary);

        driven.wearing_alone();
        theme::lay_the_sidebar(Sidebar::default());

        let widest = carried_to(&mut driven, 5_000.0);
        let narrowest = carried_to(&mut driven, 170.0);
        let folded = carried_to(&mut driven, 20.0);
        let opened = carried_to(&mut driven, 260.0);

        assert_eq!(widest.width, SidebarWidth::WIDEST);
        assert_eq!(narrowest.width, SidebarWidth::NARROWEST);
        assert!(!narrowest.compact);
        assert!(folded.compact);
        assert_eq!(folded.width, SidebarWidth::NARROWEST);
        assert!(!opened.compact);
        assert!(opened.width > SidebarWidth::AS_BUILT);

        theme::lay_the_sidebar(Sidebar::default());
    }

    #[gpui::test]
    fn the_edge_lights_under_a_resting_pointer_alone_and_goes_dark_as_it_leaves(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, _staged) = Driven::staged(cx, SceneName::HugeLibrary);

        driven.wearing_alone();
        theme::lay_the_sidebar(Sidebar::default());

        let edge = driven.bounds_of(EDGE).center();
        let in_the_pane = point(edge.x + px(120.0), edge.y);

        driven.hover(edge);

        let passing = edge_is_lit(&mut driven);

        driven.hover(in_the_pane);
        rested(&mut driven);

        let passed = edge_is_lit(&mut driven);

        driven.hover(edge);
        rested(&mut driven);

        let resting = edge_is_lit(&mut driven);

        driven.cx.simulate_event(MouseExitEvent {
            position: edge,
            pressed_button: None,
            modifiers: Modifiers::none(),
        });
        rested(&mut driven);

        let left_the_window = edge_is_lit(&mut driven);

        assert!(!passing);
        assert!(!passed);
        assert!(resting);
        assert!(!left_the_window);

        theme::lay_the_sidebar(Sidebar::default());
    }

    #[gpui::test]
    fn a_dragged_width_is_kept_once_as_the_edge_is_let_go(cx: &mut TestAppContext) {
        let (mut driven, _staged) = Driven::staged(cx, SceneName::HugeLibrary);

        driven.wearing_alone();
        theme::lay_the_sidebar(Sidebar::default());

        let recorded = recording_what_is_stored(&mut driven);
        let laid = carried_to(&mut driven, 300.0);

        driven.until(|_, _| {
            recorded.lock().iter().any(|change| {
                matches!(change, SettingChange::Store(Setting::CompactSidebar(false)))
            })
        });

        let widths: Vec<SidebarWidth> = recorded
            .lock()
            .iter()
            .filter_map(|change| match change {
                SettingChange::Store(Setting::SidebarWidth(width)) => Some(*width),
                _ => None,
            })
            .collect();

        assert_eq!(widths, [laid.width]);

        theme::lay_the_sidebar(Sidebar::default());
    }

    #[gpui::test]
    fn a_wide_sidebar_gives_way_until_the_pane_has_its_room(cx: &mut TestAppContext) {
        let (mut driven, _staged) = Driven::staged(cx, SceneName::HugeLibrary);

        driven.wearing_alone();
        theme::lay_the_sidebar(Sidebar {
            width: SidebarWidth::WIDEST,
            compact: false,
        });

        theme::fit_the_sidebar_beside_the_pane(2_000.0);

        let roomy = theme::sidebar_width();

        theme::fit_the_sidebar_beside_the_pane(640.0);

        let tight = theme::sidebar_width();

        theme::fit_the_sidebar_beside_the_pane(100.0);

        let tightest = theme::sidebar_width();

        assert_eq!(roomy, f32::from(SidebarWidth::WIDEST.get()));
        assert_eq!(tight, 640.0 - theme::pane_min_width());
        assert_eq!(tightest, f32::from(SidebarWidth::AS_BUILT.get()));

        theme::lay_the_sidebar(Sidebar::default());
    }
}
