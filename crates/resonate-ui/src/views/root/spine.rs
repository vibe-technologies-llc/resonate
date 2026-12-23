use gpui::{
    Context, CursorStyle, Div, MouseButton, MouseDownEvent, Pixels, Point, Stateful, div,
    prelude::*, px, rgb,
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

const EDGE_IS_WIDE: f32 = 8.0;

const EDGE_LINE: f32 = 2.0;

const A_DOUBLE_PRESS: usize = 2;

#[derive(Clone, Copy)]
pub(crate) struct SidebarGrip {
    pressed_at: Pixels,
    wide: Pixels,
    was: Sidebar,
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
        let held = self.sidebar_is_held();

        div()
            .id(EDGE)
            .debug_selector(|| EDGE.to_owned())
            .group(EDGE)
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
                    .when(held, |line| line.bg(rgb(theme::outline())))
                    .group_hover(EDGE, |line| line.bg(rgb(theme::outline()))),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();

                    if event.click_count == A_DOUBLE_PRESS {
                        this.keep_the_sidebar(Sidebar::default(), cx);
                        return;
                    }

                    this.rooms.sidebar_grip.set(Some(SidebarGrip {
                        pressed_at: event.position.x,
                        wide: px(theme::sidebar_width()),
                        was: theme::sidebar(),
                    }));
                    cx.notify();
                }),
            )
    }

    pub(crate) fn sidebar_is_held(&self) -> bool {
        self.rooms.sidebar_grip.get().is_some()
    }

    pub(crate) fn drag_the_sidebar(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(grip) = self.rooms.sidebar_grip.get() else {
            return;
        };
        let reached = grip.reaching(at.x);

        if reached != theme::sidebar() {
            theme::lay_the_sidebar(reached);
            cx.notify();
        }
    }

    pub(crate) fn let_the_sidebar_go(&mut self, cx: &mut Context<Self>) {
        let Some(grip) = self.rooms.sidebar_grip.take() else {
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
