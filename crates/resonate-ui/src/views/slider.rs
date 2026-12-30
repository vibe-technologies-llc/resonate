use std::{cell::Cell, rc::Rc};

use gpui::{
    AccessibleAction, AnyElement, App, Bounds, Context, CursorStyle, Div, ElementId, KeyContext,
    Length, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Rgba, SharedString, Task, canvas, div, prelude::*, px, relative, rgb,
};
use resonate_core::{Balance, TrackId, Volume, ZoneId};

use crate::{
    RootView,
    app::{CONTROL_CONTEXT, RAIL_CONTEXT, RailBack, RailLeft, RailOn, RailRight, seek_step},
    theme,
    views::{
        focus,
        kit::{self, Found as _, Reading as _, Side},
        looping::LoopDrawn,
        menu,
        root::{EdgePointed, SidebarGrip, VOLUME_STEP, share_of, speed_along, speed_stepped},
        spoken::{self, Reading, Spoken},
    },
    words,
};

const RAIL_GROUP: &str = "rail";

const LOOP_BAND_SEEN_THROUGH: f32 = 0.35;
const BALANCE_STEP: i8 = 5;
const BALANCE_CENTRE_MARK_WIDTH: f32 = 2.0;
const BALANCE_CENTRE_MARK_HEIGHT: f32 = 10.0;

pub(crate) fn balance_along(share: f32) -> Balance {
    let hundredths = ((share.clamp(0.0, 1.0) * 2.0 - 1.0) * 100.0).round() as i8;
    Balance::clamped(hundredths)
}

pub(crate) fn balance_share(balance: Balance) -> f32 {
    (f32::from(balance.hundredths()) + 100.0) / 200.0
}

fn balance_stepped(balance: Balance, toward_right: bool) -> Balance {
    let hundredths = balance.hundredths();
    Balance::clamped(if toward_right {
        hundredths.saturating_add(BALANCE_STEP)
    } else {
        hundredths.saturating_sub(BALANCE_STEP)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    Seek,
    Volume,
    Speed,
    Balance,
}

impl Handle {
    const fn id(self) -> &'static str {
        match self {
            Self::Seek => "seek",
            Self::Volume => "volume",
            Self::Speed => "custom-speed",
            Self::Balance => "balance",
        }
    }

    fn track_width(self, laid: Laid) -> Length {
        match self {
            Self::Seek | Self::Speed | Self::Balance => relative(1.0).into(),
            Self::Volume => theme::width(halves_on_whole_pixels(laid.volume_wide)).into(),
        }
    }

    fn spoken(self) -> &'static str {
        match self {
            Self::Seek => words::slider::position(),
            Self::Volume => words::slider::volume(),
            Self::Speed => words::slider::speed(),
            Self::Balance => words::slider::balance(),
        }
    }

    const fn fills_its_row(self) -> bool {
        matches!(self, Self::Seek | Self::Speed | Self::Balance)
    }

    fn runs_from(self) -> Side {
        match self {
            Self::Seek | Self::Balance => Side::Left,
            Self::Volume | Self::Speed => Side::start(),
        }
    }

    fn along(self, across: f32) -> f32 {
        match self.runs_from() {
            Side::Left => across,
            Side::Right => 1.0 - across,
        }
    }

    fn toward_the(self, arrow: Side) -> Toward {
        if arrow == self.runs_from() {
            Toward::Back
        } else {
            Toward::On
        }
    }
}

fn snapped_by(handle: Handle, snaps: bool, fraction: f32) -> f32 {
    match handle {
        Handle::Volume if snaps => snapped_to_steps(fraction, VOLUME_STEP),
        Handle::Speed => share_of(speed_along(fraction)),

        Handle::Balance if snaps => {
            let step = f32::from(BALANCE_STEP);
            let hundredths =
                (((fraction.clamp(0.0, 1.0) * 2.0 - 1.0) * 100.0) / step).round() * step;
            balance_share(Balance::clamped(hundredths as i8))
        }

        Handle::Balance => balance_share(balance_along(fraction)),
        Handle::Volume | Handle::Seek => fraction,
    }
}

fn snapped_to_steps(fraction: f32, step: f32) -> f32 {
    ((fraction / step).round() * step).clamp(0.0, 1.0)
}

fn halves_on_whole_pixels(wide: f32) -> f32 {
    (wide / 2.0).round() * 2.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toward {
    On,
    Back,
}

#[derive(Default)]
pub(crate) struct Marked {
    pub(crate) pointed: Option<Pointed>,
    pub(crate) looped: Option<LoopDrawn>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pointed {
    pub(crate) fraction: f32,
    pub(crate) reading: SharedString,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Grab {
    handle: Handle,
    fraction: f32,
    track: Option<TrackId>,
    snaps: bool,
}

impl Grab {
    fn seeks_still(self, playing: Option<TrackId>) -> bool {
        self.handle == Handle::Seek && self.track == playing
    }
}

#[derive(Clone, Default)]
pub(crate) struct Rail {
    painted: Rc<Cell<Bounds<Pixels>>>,
}

impl Rail {
    pub(crate) fn width(&self) -> Pixels {
        self.painted.get().size.width
    }

    pub(crate) fn painted_as(&self) -> Rc<Cell<Bounds<Pixels>>> {
        Rc::clone(&self.painted)
    }

    pub(crate) fn fraction_at(&self, at: Point<Pixels>) -> Option<f32> {
        let painted = self.painted.get();
        let width = f32::from(painted.size.width);
        (width > 0.0).then(|| (f32::from(at.x - painted.origin.x) / width).clamp(0.0, 1.0))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Laid {
    pub(crate) track: Rgba,
    pub(crate) filled: u32,
    pub(crate) volume_wide: f32,
}

pub(crate) struct Rails {
    seek: Rail,
    seek_pointed: Option<f32>,
    volume: Rail,
    speed: Rail,
    balance: Rail,
    grabbed: Option<Grab>,
    volume_settled: Task<()>,
    volume_unkept: Option<(ZoneId, Volume)>,
    volume_aimed: Option<f32>,
    balance_settled: Task<()>,
    balance_unkept: Option<Balance>,
    balance_aimed: Option<Balance>,
    muted_from: Option<Volume>,
    pub(crate) sidebar: Option<SidebarGrip>,
    pub(crate) sidebar_edge: EdgePointed,
}

impl Default for Rails {
    fn default() -> Self {
        Self {
            seek: Rail::default(),
            seek_pointed: None,
            volume: Rail::default(),
            speed: Rail::default(),
            balance: Rail::default(),
            grabbed: None,
            volume_settled: Task::ready(()),
            volume_unkept: None,
            volume_aimed: None,
            balance_settled: Task::ready(()),
            balance_unkept: None,
            balance_aimed: None,
            muted_from: None,
            sidebar: None,
            sidebar_edge: EdgePointed::Away,
        }
    }
}

impl Rails {
    pub(crate) const fn rail(&self, handle: Handle) -> &Rail {
        match handle {
            Handle::Seek => &self.seek,
            Handle::Volume => &self.volume,
            Handle::Speed => &self.speed,
            Handle::Balance => &self.balance,
        }
    }

    pub(crate) fn grabbed_fraction(&self, handle: Handle) -> Option<f32> {
        self.grabbed
            .filter(|grab| grab.handle == handle)
            .map(|grab| grab.fraction)
    }

    pub(crate) const fn is_held(&self) -> bool {
        self.grabbed.is_some()
    }

    const fn grab(&self) -> Option<Grab> {
        self.grabbed
    }

    const fn hold(&mut self, grab: Grab) {
        self.grabbed = Some(grab);
    }

    const fn let_go(&mut self) -> Option<Grab> {
        self.grabbed.take()
    }

    pub(crate) const fn seek_pointed(&self) -> Option<f32> {
        self.seek_pointed
    }

    fn point_along_the_seek(&mut self, fraction: Option<f32>) -> bool {
        let moved = self.seek_pointed != fraction;

        self.seek_pointed = fraction;
        moved
    }

    pub(crate) const fn forget_the_seek_pointed(&mut self) -> bool {
        self.seek_pointed.take().is_some()
    }

    pub(crate) const fn volume_aimed(&self) -> Option<f32> {
        self.volume_aimed
    }

    pub(crate) const fn muted_from(&self) -> Option<Volume> {
        self.muted_from
    }

    pub(crate) const fn muted(&mut self, heard_at: Volume) {
        self.volume_aimed = None;
        self.muted_from = Some(heard_at);
    }

    pub(crate) const fn unmuted(&mut self) {
        self.muted_from = None;
    }

    pub(crate) fn aimed_at(&mut self, zone: ZoneId, volume: Volume, settled: Task<()>) {
        self.volume_aimed = Some(volume.get());
        self.volume_unkept = Some((zone, volume));
        self.volume_settled = settled;
    }

    pub(crate) const fn settled(&mut self) {
        self.volume_aimed = None;
    }

    pub(crate) const fn volume_to_keep(&mut self) -> Option<(ZoneId, Volume)> {
        self.volume_unkept.take()
    }

    pub(crate) const fn balance_aimed(&self) -> Option<Balance> {
        self.balance_aimed
    }

    pub(crate) fn balance_aimed_at(&mut self, balance: Balance, settled: Task<()>) {
        self.balance_aimed = Some(balance);
        self.balance_unkept = Some(balance);
        self.balance_settled = settled;
    }

    pub(crate) const fn balance_settled(&mut self) {
        self.balance_aimed = None;
    }

    pub(crate) const fn balance_to_keep(&mut self) -> Option<Balance> {
        self.balance_unkept.take()
    }

    pub(crate) fn forget_the_aimed_balance(&mut self) {
        self.balance_aimed = None;
        self.balance_unkept = None;
        self.balance_settled = Task::ready(());
    }

    pub(crate) fn stop_settling(&mut self) {
        self.volume_settled = Task::ready(());
        self.balance_settled = Task::ready(());
    }

    pub(crate) const fn another_zone_shown(&mut self) {
        self.volume_aimed = None;
        self.muted_from = None;
        self.grabbed = None;
        self.seek_pointed = None;
    }
}

impl RootView {
    pub(crate) fn grabbed_fraction(&self, handle: Handle, cx: &App) -> Option<f32> {
        self.rails.read(cx).grabbed_fraction(handle)
    }

    fn grab(&mut self, handle: Handle, at: Point<Pixels>, snaps: bool, cx: &mut Context<Self>) {
        let Some(fraction) = self
            .rails
            .read(cx)
            .rail(handle)
            .fraction_at(at)
            .map(|across| snapped_by(handle, snaps, handle.along(across)))
        else {
            return;
        };
        let track = self.player.read(cx).state().current.map(|track| track.id);

        self.rails.update(cx, |rails, _| {
            rails.hold(Grab {
                handle,
                fraction,
                track,
                snaps,
            });
        });
        self.dragged(handle, fraction, cx);
    }

    pub(crate) fn drag(&mut self, at: Point<Pixels>, modifiers: Modifiers, cx: &mut Context<Self>) {
        let rails = self.rails.read(cx);
        let Some(grab) = rails.grab() else {
            return;
        };

        let Some(fraction) = rails.rail(grab.handle).fraction_at(at).map(|across| {
            snapped_by(
                grab.handle,
                grab.snaps || modifiers.shift,
                grab.handle.along(across),
            )
        }) else {
            return;
        };

        if fraction == grab.fraction {
            return;
        }

        self.rails
            .update(cx, |rails, _| rails.hold(Grab { fraction, ..grab }));
        self.dragged(grab.handle, fraction, cx);
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        let Some(grab) = self.rails.update(cx, |rails, _| rails.let_go()) else {
            return;
        };
        let playing = self.player.read(cx).state().current.map(|track| track.id);

        if grab.seeks_still(playing) {
            self.seek_to(grab.fraction, cx);
        }

        if grab.handle == Handle::Speed {
            self.set_a_custom_speed(speed_along(grab.fraction), cx);
        }

        if grab.handle == Handle::Balance {
            self.keep_the_balance(cx);
        }

        cx.notify();
    }

    fn let_everything_go(&mut self, cx: &mut Context<Self>) {
        self.release(cx);
        self.let_the_band_go(cx);
        self.let_the_sidebar_go(cx);
    }

    fn dragged(&mut self, handle: Handle, fraction: f32, cx: &mut Context<Self>) {
        match handle {
            Handle::Seek | Handle::Speed => {}
            Handle::Volume => self.set_volume(fraction, cx),
            Handle::Balance => self.set_balance(balance_along(fraction), cx),
        }

        cx.notify();
    }

    pub(crate) fn drag_surface(&self, cx: &mut Context<Self>) -> Div {
        let held = self.rails.read(cx).is_held() || self.curve_grip.read(cx).held().is_some();
        let resizes = self.sidebar_is_held(cx);

        div()
            .absolute()
            .inset_0()
            .when(held, |surface| surface.occlude().cursor_pointer())
            .when(resizes, |surface| {
                surface.occlude().cursor(CursorStyle::ResizeLeftRight)
            })
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                match event.pressed_button {
                    Some(MouseButton::Left) => {
                        this.drag(event.position, event.modifiers, cx);
                        this.drag_a_band(event.position, cx);
                        this.drag_the_sidebar(event.position, cx);
                    }

                    Some(MouseButton::Right) => this.drag(event.position, event.modifiers, cx),
                    _ => this.let_everything_go(cx),
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.let_everything_go(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.let_everything_go(cx)),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.let_everything_go(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Right,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.let_everything_go(cx)),
            )
    }

    fn pointed_along(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let fraction = self.rails.read(cx).rail(Handle::Seek).fraction_at(at);

        if self
            .rails
            .update(cx, |rails, _| rails.point_along_the_seek(fraction))
        {
            cx.notify();
        }
    }

    fn set_by_a_reader(&mut self, handle: Handle, share: f32, cx: &mut Context<Self>) {
        match handle {
            Handle::Seek => self.seek_to(share, cx),
            Handle::Volume => self.set_volume(share, cx),
            Handle::Speed => self.set_a_custom_speed(speed_along(share), cx),

            Handle::Balance => {
                self.set_balance(balance_along(share), cx);
                self.keep_the_balance(cx);
            }
        }

        cx.notify();
    }

    fn step_the_rail(&mut self, handle: Handle, toward: Toward, cx: &mut Context<Self>) {
        let sign = match toward {
            Toward::On => 1,
            Toward::Back => -1,
        };
        match handle {
            Handle::Seek => self.seek_by(sign * seek_step(), cx),
            Handle::Volume => self.volume_by(sign as f32 * VOLUME_STEP, cx),

            Handle::Speed => {
                let chosen = self.speed_now(cx).chosen.speed;

                self.set_a_custom_speed(speed_stepped(chosen, toward == Toward::On), cx);
            }

            Handle::Balance => {
                let now = self.balance_now(cx);
                let next = balance_stepped(now, toward == Toward::On);

                self.set_balance(next, cx);
                self.keep_the_balance(cx);
            }
        }
    }

    pub(crate) fn pointer_left_the_seek_rail(&mut self, cx: &mut Context<Self>) {
        if self
            .rails
            .update(cx, |rails, _| rails.forget_the_seek_pointed())
        {
            cx.notify();
        }
    }

    pub(crate) fn rail(
        &self,
        handle: Handle,
        filled: f32,
        marked: Marked,
        reading: Option<Reading>,
        laid: Laid,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let painted = self.rails.read(cx).rail(handle).painted.clone();
        let held = self.grabbed_fraction(handle, cx).is_some();
        let focus = self.standing_controls.at(handle.id(), cx);

        div()
            .id(handle.id())
            .found_as(&ElementId::from(handle.id()))
            .track_focus(&focus)
            .key_context(
                KeyContext::parse(&format!("{CONTROL_CONTEXT} {RAIL_CONTEXT}")).unwrap_or_default(),
            )
            .on_action(cx.listener(move |this, _: &RailOn, _, cx| {
                this.step_the_rail(handle, Toward::On, cx);
            }))
            .on_action(cx.listener(move |this, _: &RailBack, _, cx| {
                this.step_the_rail(handle, Toward::Back, cx);
            }))
            .on_action(cx.listener(move |this, _: &RailRight, _, cx| {
                this.step_the_rail(handle, handle.toward_the(Side::Right), cx);
            }))
            .on_action(cx.listener(move |this, _: &RailLeft, _, cx| {
                this.step_the_rail(handle, handle.toward_the(Side::Left), cx);
            }))
            .when_some(reading, |rail, reading| {
                let on = cx.entity().downgrade();
                let back = on.clone();
                let set = on.clone();
                rail.read_as(handle.spoken(), reading)
                    .on_a11y_action(AccessibleAction::SetValue, move |asked, _, cx| {
                        let Some(share) = spoken::share_asked(asked) else {
                            return;
                        };

                        set.update(cx, |this, cx| this.set_by_a_reader(handle, share, cx))
                            .ok();
                    })
                    .on_a11y_action(AccessibleAction::Increment, move |_, _, cx| {
                        on.update(cx, |this, cx| this.step_the_rail(handle, Toward::On, cx))
                            .ok();
                    })
                    .on_a11y_action(AccessibleAction::Decrement, move |_, _, cx| {
                        back.update(cx, |this, cx| this.step_the_rail(handle, Toward::Back, cx))
                            .ok();
                    })
            })
            .rounded_md()
            .focus_visible(focus::lit)
            .group(RAIL_GROUP)
            .flex()
            .when_else(
                handle.fills_its_row(),
                |rail| rail.flex_1().min_w(px(0.0)),
                |rail| rail.flex_none(),
            )
            .items_center()
            .h(theme::width(theme::RAIL_HEIGHT))
            .px(theme::width(theme::RAIL_THUMB / 2.0))
            .cursor_pointer()
            .when(handle == Handle::Seek, |rail| {
                rail.on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    this.pointed_along(event.position, cx);
                }))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if !hovered {
                        this.pointer_left_the_seek_rail(cx);
                    }
                }))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.grab(handle, event.position, event.modifiers.shift, cx);
                }),
            )
            .when(handle == Handle::Seek, |rail| {
                menu::opens_a_menu(rail, |this, at, cx| this.seek_rail_menu(at, cx), cx)
            })
            .when(matches!(handle, Handle::Volume | Handle::Balance), |rail| {
                rail.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        this.grab(handle, event.position, true, cx);
                    }),
                )
            })
            .child(
                div()
                    .relative()
                    .h(theme::width(theme::RAIL_TRACK))
                    .w(handle.track_width(laid))
                    .rounded_full()
                    .bg(laid.track)
                    .children(marked.looped.map(loop_band))
                    .when(handle == Handle::Balance, |track| {
                        track.child(centre_mark())
                    })
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .when_else(
                                handle == Handle::Balance,
                                |bar| {
                                    bar.left(relative(filled.min(0.5)))
                                        .w(relative((filled - 0.5).abs()))
                                },
                                |bar| {
                                    bar.inset_on(handle.runs_from(), px(0.0))
                                        .w(relative(filled))
                                },
                            )
                            .h_full()
                            .rounded_full()
                            .bg(rgb(laid.filled))
                            .group_hover(RAIL_GROUP, |filled| filled.bg(rgb(theme::accent())))
                            .when(held, |filled| filled.bg(rgb(theme::accent()))),
                    )
                    .child(thumb(
                        filled,
                        held || handle == Handle::Balance,
                        handle.runs_from(),
                    ))
                    .children(marked.pointed.as_ref().map(bubble))
                    .child(canvas(
                        move |bounds, _, _| painted.set(bounds),
                        |_, _, _, _| {},
                    )),
            )
            .into_any_element()
    }
}

fn centre_mark() -> Div {
    div()
        .absolute()
        .left(relative(0.5))
        .ml(theme::width(-BALANCE_CENTRE_MARK_WIDTH / 2.0))
        .top(theme::width(
            (theme::RAIL_TRACK - BALANCE_CENTRE_MARK_HEIGHT) / 2.0,
        ))
        .w(theme::width(BALANCE_CENTRE_MARK_WIDTH))
        .h(theme::width(BALANCE_CENTRE_MARK_HEIGHT))
        .rounded_full()
        .bg(rgb(theme::faint()))
}

fn loop_edge(at: f32) -> Div {
    div()
        .absolute()
        .left(relative(at))
        .ml(theme::width(-theme::RAIL_LOOP_EDGE / 2.0))
        .top(theme::width((theme::RAIL_TRACK - theme::RAIL_THUMB) / 2.0))
        .w(theme::width(theme::RAIL_LOOP_EDGE))
        .h(theme::width(theme::RAIL_THUMB))
        .rounded_full()
        .bg(rgb(theme::accent()))
}

fn loop_band(looped: LoopDrawn) -> Div {
    let band = looped.to.map(|to| {
        div()
            .absolute()
            .left(relative(looped.from))
            .w(relative((to - looped.from).max(0.0)))
            .top(theme::width(
                (theme::RAIL_TRACK - theme::RAIL_LOOP_BAND) / 2.0,
            ))
            .h(theme::width(theme::RAIL_LOOP_BAND))
            .rounded_sm()
            .bg(rgb(theme::accent()))
            .opacity(LOOP_BAND_SEEN_THROUGH)
    });

    div()
        .absolute()
        .inset_0()
        .children(band)
        .child(loop_edge(looped.from))
        .children(looped.to.map(loop_edge))
}

fn bubble(pointed: &Pointed) -> Div {
    div()
        .absolute()
        .left(relative(pointed.fraction))
        .ml(theme::width(-theme::RAIL_BUBBLE_WIDTH / 2.0))
        .bottom(theme::width(theme::RAIL_TRACK + theme::RAIL_BUBBLE_GAP))
        .w(theme::width(theme::RAIL_BUBBLE_WIDTH))
        .flex()
        .justify_center()
        .child(
            div()
                .flex_none()
                .px_2()
                .py_1()
                .rounded_md()
                .bg(rgb(theme::raised()))
                .border_1()
                .border_color(rgb(theme::soft_edge()))
                .child(kit::figure(pointed.reading.clone()).text_color(rgb(theme::text()))),
        )
}

fn thumb(filled: f32, held: bool, from: Side) -> Div {
    div()
        .absolute()
        .inset_on(from, relative(filled))
        .margin_on(from, theme::width(-theme::RAIL_THUMB / 2.0))
        .top(theme::width((theme::RAIL_TRACK - theme::RAIL_THUMB) / 2.0))
        .size(theme::width(theme::RAIL_THUMB))
        .rounded_full()
        .bg(rgb(theme::text()))
        .border_2()
        .border_color(rgb(theme::surface()))
        .when(!held, |thumb| {
            thumb
                .opacity(0.0)
                .group_hover(RAIL_GROUP, |thumb| thumb.opacity(1.0))
        })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::TestAppContext;
    use resonate_core::Frames;
    use resonate_engine::Command;
    use resonate_library::Library;

    use super::*;
    use crate::driven::{Driven, Folder};

    #[gpui::test]
    fn releasing_a_seek_keeps_its_preview_until_the_engine_answers(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let file = folder.tone("seek.wav", 10);
        let mut driven = Driven::opened_in(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog")),
            &folder,
        );

        driven.play(&[file]);

        let root = driven.root.clone();
        let (wanted, engine) = driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                let current = root
                    .player
                    .read(cx)
                    .state()
                    .current
                    .expect("a paused track");
                let wanted = Frames(current.duration.expect("a length").get() * 3 / 4);

                root.rails.update(cx, |rails, _| {
                    rails.hold(Grab {
                        handle: Handle::Seek,
                        fraction: 0.75,
                        track: Some(current.id),
                        snaps: false,
                    });
                });
                root.release(cx);

                let model = root.player.read(cx);

                assert_eq!(
                    model.state().current.expect("a track").position,
                    current.position
                );
                assert_eq!(model.shown_position(), Some(wanted));
                assert!(!root.rails.read(cx).is_held());
                (wanted, model.engine())
            })
        });

        driven.until(|root, cx| {
            root.player
                .read(cx)
                .state()
                .current
                .is_some_and(|track| track.position == wanted)
        });

        let newest = driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                let current = root
                    .player
                    .read(cx)
                    .state()
                    .current
                    .expect("a paused track");

                for fraction in [0.5, 0.25] {
                    root.rails.update(cx, |rails, _| {
                        rails.hold(Grab {
                            handle: Handle::Seek,
                            fraction,
                            track: Some(current.id),
                            snaps: false,
                        });
                    });
                    root.release(cx);
                }

                let newest = Frames(current.duration.expect("a length").get() / 4);

                assert_eq!(root.player.read(cx).shown_position(), Some(newest));
                newest
            })
        });

        driven.until(|root, cx| {
            root.player
                .read(cx)
                .state()
                .current
                .is_some_and(|track| track.position == newest)
        });

        let later = Frames::ZERO;

        engine.send(Command::Seek(later)).expect("a later seek");
        driven.until(|root, cx| {
            root.player
                .read(cx)
                .state()
                .current
                .is_some_and(|track| track.position == later)
        });

        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).shown_position()),
            Some(later)
        );
    }

    #[gpui::test]
    fn a_refused_seek_releases_the_preview_even_when_the_clock_did_not_move(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let file = folder.tone("seek.wav", 10);
        let mut driven = Driven::opened_in(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog")),
            &folder,
        );

        driven.play(&[file]);

        let model = driven.read(|root, _| root.player.clone());
        let before = driven.cx.update(|_, cx| {
            model.update(cx, |model, cx| {
                let current = model.state().current.expect("a paused track");
                let past_end = Frames(current.duration.expect("a length").get() + 1);

                model.seek(past_end, cx);

                assert_eq!(model.shown_position(), Some(past_end));
                current.position
            })
        });

        driven.until(|root, cx| root.player.read(cx).shown_position() == Some(before));

        assert_eq!(
            driven.read(|root, cx| root
                .player
                .read(cx)
                .state()
                .current
                .expect("a track")
                .position),
            before,
        );
        assert!(driven.read(|_, cx| crate::toast::is_showing(cx)));
    }

    fn track(id: u64) -> Option<TrackId> {
        Some(TrackId::new(id).expect("an id"))
    }

    #[test]
    fn a_seek_rail_released_after_the_track_changed_seeks_nothing() {
        let held = Grab {
            handle: Handle::Seek,
            fraction: 0.5,
            track: track(3),
            snaps: false,
        };

        assert!(held.seeks_still(track(3)));
        assert!(!held.seeks_still(track(4)));
        assert!(!held.seeks_still(None));
    }

    #[test]
    fn a_rail_halves_on_a_whole_pixel_at_every_text_size() {
        for wide in [79.2, 88.0, 96.8, 99.0, 117.3, 176.0] {
            let halved = halves_on_whole_pixels(wide);

            assert_eq!(halved % 2.0, 0.0, "{wide} is drawn at {halved}");
            assert!((halved - wide).abs() <= 1.0);
        }
    }

    #[test]
    fn a_volume_pressed_on_the_right_or_dragged_with_shift_lands_on_a_step_of_five() {
        for (at, lands) in [
            (0.0, 0.0),
            (0.02, 0.0),
            (0.03, 0.05),
            (0.52, 0.5),
            (0.98, 1.0),
        ] {
            let snapped = snapped_by(Handle::Volume, true, at);

            assert!((snapped - lands).abs() < 1e-6, "{at} landed on {snapped}");
        }
    }

    #[test]
    fn a_volume_dragged_freely_and_a_seek_asked_to_snap_stay_where_they_are() {
        assert_eq!(snapped_by(Handle::Volume, false, 0.337), 0.337);
        assert_eq!(snapped_by(Handle::Seek, true, 0.337), 0.337);
    }

    #[test]
    fn a_volume_rail_seeks_nothing_whatever_plays() {
        let held = Grab {
            handle: Handle::Volume,
            fraction: 0.5,
            track: track(3),
            snaps: false,
        };

        assert!(!held.seeks_still(track(3)));
    }
}
