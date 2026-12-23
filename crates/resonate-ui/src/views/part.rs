use gpui::{
    AnyElement, AnyView, AppContext as _, Context, Entity, IntoElement, ParentElement, Render,
    StyleRefinement, Styled, WeakEntity, Window, div, px,
};

use crate::{
    theme,
    views::{kit::Reading as _, root::RootView, spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Region {
    Header,
    Sidebar,
    Pane,
    Transport,
    Backdrop,
    Stage,
}

impl Region {
    fn laid_out(self) -> StyleRefinement {
        let style = StyleRefinement::default();
        match self {
            Self::Header => style
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(theme::header_height())),
            Self::Sidebar => style.flex_none().h_full().w(px(theme::sidebar_width())),
            Self::Pane => style.size_full(),
            Self::Transport => style
                .flex_none()
                .w_full()
                .h(px(theme::transport_height() + TRANSPORT_RULE)),
            Self::Backdrop => style.absolute().inset_0(),
            Self::Stage => style.flex_1().min_h(px(0.0)).w_full(),
        }
    }

    fn holding(self, drawn: AnyElement) -> AnyElement {
        let holder = div().size_full();
        match self {
            Self::Header | Self::Transport | Self::Pane | Self::Backdrop | Self::Stage => {
                holder.flex().flex_col()
            }

            Self::Sidebar => holder.flex_in_reading_order(),
        }
        .child(drawn)
        .into_any_element()
    }
}

const TRANSPORT_RULE: f32 = 1.0;

pub(crate) struct Part {
    root: WeakEntity<RootView>,
    region: Region,
}

impl Render for Part {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let region = self.region;
        let drawn = self
            .root
            .update(cx, |root, cx| root.region(region, window, cx))
            .unwrap_or_else(|_| div().into_any_element());

        region.holding(drawn)
    }
}

pub(crate) struct Parts {
    header: Entity<Part>,
    sidebar: Entity<Part>,
    pane: Entity<Part>,
    transport: Entity<Part>,
    backdrop: Entity<Part>,
    stage: Entity<Part>,
}

impl Parts {
    pub(crate) fn of(root: &Entity<RootView>, cx: &mut Context<RootView>) -> Self {
        let mut part = |region| {
            cx.new(|cx| {
                cx.observe(root, |_, _, cx| cx.notify()).detach();
                Part {
                    root: root.downgrade(),
                    region,
                }
            })
        };

        Self {
            header: part(Region::Header),
            sidebar: part(Region::Sidebar),
            pane: part(Region::Pane),
            transport: part(Region::Transport),
            backdrop: part(Region::Backdrop),
            stage: part(Region::Stage),
        }
    }

    pub(crate) fn header(&self) -> impl IntoElement {
        cached(&self.header, Region::Header)
    }

    pub(crate) fn sidebar(&self) -> impl IntoElement {
        cached(&self.sidebar, Region::Sidebar)
    }

    pub(crate) fn pane(&self) -> impl IntoElement {
        cached(&self.pane, Region::Pane)
    }

    pub(crate) fn transport(&self) -> impl IntoElement {
        cached(&self.transport, Region::Transport)
    }

    pub(crate) fn backdrop(&self) -> impl IntoElement {
        cached(&self.backdrop, Region::Backdrop)
    }

    pub(crate) fn stage(&self) -> impl IntoElement {
        cached(&self.stage, Region::Stage)
    }

    #[cfg(test)]
    pub(crate) fn each(&self) -> [(Region, Entity<Part>); 4] {
        [
            (Region::Header, self.header.clone()),
            (Region::Sidebar, self.sidebar.clone()),
            (Region::Pane, self.pane.clone()),
            (Region::Transport, self.transport.clone()),
        ]
    }

    pub(crate) fn the_pane_moved(&self, cx: &mut Context<RootView>) {
        self.pane.update(cx, |_, cx| cx.notify());
    }

    pub(crate) fn the_backdrop_drifted(&self, cx: &mut Context<RootView>) {
        self.backdrop.update(cx, |_, cx| cx.notify());
    }

    pub(crate) fn the_stage_moved(&self, cx: &mut Context<RootView>) {
        self.stage.update(cx, |_, cx| cx.notify());
    }

    pub(crate) fn the_clock_moved(&self, pane_follows: bool, cx: &mut Context<RootView>) {
        self.transport.update(cx, |_, cx| cx.notify());

        if pane_follows {
            self.pane.update(cx, |_, cx| cx.notify());
        }
    }
}

fn cached(part: &Entity<Part>, region: Region) -> AnyElement {
    let holds_caption = cfg!(windows) && matches!(region, Region::Header | Region::Sidebar);

    if !spoken::listening() && !holds_caption {
        return AnyView::from(part.clone())
            .cached(region.laid_out())
            .into_any_element();
    }

    let mut drawn_whole = div();

    *drawn_whole.style() = region.laid_out();
    drawn_whole.child(part.clone()).into_any_element()
}
