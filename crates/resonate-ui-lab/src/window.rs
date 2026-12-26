use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gpui::{
    App, AppContext as _, AsyncApp, Bounds, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, TitlebarOptions,
    Window, WindowBounds, WindowHandle, WindowOptions, div, px, rgb, size,
};
use resonate_ui::{LabView, Placing, RootView, Settled, Unsettled};
use resonate_words::Language;

use crate::{
    error::{Error, Result},
    state::{self, Opened},
    switches::{Step, Switch},
};

const SWITCHBOARD_TITLE: &str = "ui-lab";
const SWITCHBOARD_APP_ID: &str = "resonate-ui-lab";
const SWITCHBOARD_WIDTH: f32 = 380.0;
const SWITCHBOARD_HEIGHT: f32 = 368.0;
const GROUND: u32 = 0x1b1a1f;
const BUTTON: u32 = 0x2d2b33;
const BUTTON_PRESSED: u32 = 0x45414f;
const INK: u32 = 0xe9e6ef;
const MUTED_INK: u32 = 0x9d98a8;
const TEXT_SIZE: f32 = 14.0;
const LABEL_WIDTH: f32 = 96.0;
const VALUE_WIDTH: f32 = 170.0;
const BUTTON_SIDE: f32 = 26.0;
const READY_ANSWER: &str = "ready";
const UNSETTLED_PREFIX: &str = "unsettled:";

#[derive(Clone, Debug)]
pub enum Shown {
    Switchable { kept: PathBuf },
    Shot { ready: PathBuf, within: Duration },
}

pub fn format_readiness(settled: Settled) -> String {
    match settled {
        Settled::Ready => READY_ANSWER.to_owned(),
        Settled::TimedOut(because) => format!("{UNSETTLED_PREFIX}{}", because.as_str()),
    }
}

#[cfg(any(target_os = "linux", test))]
pub fn parse_readiness(text: &str) -> Option<Settled> {
    let trimmed = text.trim();

    if trimmed == READY_ANSWER {
        return Some(Settled::Ready);
    }
    trimmed
        .strip_prefix(UNSETTLED_PREFIX)
        .and_then(Unsettled::parse)
        .map(Settled::TimedOut)
}

struct Stage {
    opened: Opened,
    in_the_scene: Language,
    root: Entity<RootView>,
}

impl Stage {
    fn apply(&self, switch: Switch, cx: &mut App) {
        let switches = &self.opened.switches;

        match switch {
            Switch::Pane => resonate_ui::show_in(&self.root, switches.pane, cx),

            Switch::Page => {
                resonate_ui::show_in(&self.root, switches.pane, cx);
                resonate_ui::open_in(&self.root, switches.page, cx);
            }

            Switch::View => resonate_ui::view_in(&self.root, switches.view, cx),

            Switch::Theme | Switch::Accent | Switch::TextSize => {
                resonate_ui::wear(switches.appearance(), cx);
            }

            Switch::Language => {
                resonate_ui::speak_in(&self.root, switches.spoken(self.in_the_scene), cx);
            }

            Switch::Region => resonate_ui::settle_in(&self.root, switches.region, cx),
        }
    }

    fn apply_every_switch(&self, cx: &mut App) {
        for switch in Switch::ALL {
            self.apply(switch, cx);
        }
    }
}

struct Switchboard {
    stage: Stage,
    kept: PathBuf,
}

impl Switchboard {
    fn stepped(&mut self, switch: Switch, step: Step, cx: &mut Context<Self>) {
        self.stage.opened.switches.step(switch, step);
        self.stage.apply(switch, cx);

        if let Err(error) = state::keep(&self.kept, &self.stage.opened) {
            tracing::warn!(%error, "the switches shown are not kept for the next run");
        }

        cx.notify();
    }

    fn button(
        &self,
        switch: Switch,
        step: Step,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (id, mark) = match step {
            Step::Back => ((switch.key(), 0usize), "‹"),
            Step::On => ((switch.key(), 1usize), "›"),
        };

        div()
            .id(id)
            .w(px(BUTTON_SIDE))
            .h(px(BUTTON_SIDE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.0))
            .bg(rgb(BUTTON))
            .active(|button| button.bg(rgb(BUTTON_PRESSED)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.stepped(switch, step, cx)))
            .child(mark)
    }

    fn row(&self, switch: Switch, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(LABEL_WIDTH))
                    .text_color(rgb(MUTED_INK))
                    .child(switch.key()),
            )
            .child(self.button(switch, Step::Back, cx))
            .child(
                div()
                    .w(px(VALUE_WIDTH))
                    .flex()
                    .justify_center()
                    .child(self.stage.opened.switches.spelled(switch)),
            )
            .child(self.button(switch, Step::On, cx))
    }
}

impl Render for Switchboard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = Switch::ALL
            .into_iter()
            .map(|switch| self.row(switch, cx))
            .collect();

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(14.0))
            .bg(rgb(GROUND))
            .text_color(rgb(INK))
            .text_size(px(TEXT_SIZE))
            .font_family(resonate_ui::body_face())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(LABEL_WIDTH))
                            .text_color(rgb(MUTED_INK))
                            .child("scene"),
                    )
                    .child(self.stage.opened.scene.as_str()),
            )
            .children(rows)
    }
}

fn switchboard_options(cx: &App) -> WindowOptions {
    WindowOptions {
        app_id: Some(SWITCHBOARD_APP_ID.to_owned()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(SWITCHBOARD_WIDTH), px(SWITCHBOARD_HEIGHT)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(SWITCHBOARD_TITLE.into()),
            ..TitlebarOptions::default()
        }),
        ..WindowOptions::default()
    }
}

fn write_readiness(ready: &Path, settled: Settled) -> Result<()> {
    let staged = ready.with_extension("staging");
    let map_err = |source| Error::ReadinessUntold {
        path: ready.to_owned(),
        source,
    };

    fs::write(&staged, format_readiness(settled)).map_err(map_err)?;
    fs::rename(&staged, ready).map_err(map_err)
}

fn told_ready(ready: PathBuf, within: Duration, handle: WindowHandle<RootView>, cx: &mut App) {
    let settling = resonate_ui::wait_until_settled(handle, within, cx);

    cx.spawn(async move |_: &mut AsyncApp| match settling.await {
        Some(settled) => {
            if let Err(error) = write_readiness(&ready, settled) {
                tracing::error!(%error, "the shot will wait in vain");
            }
        }

        None => {
            tracing::error!("the window over the scene was gone before it settled");
        }
    })
    .detach();
}

fn shown(
    handle: WindowHandle<RootView>,
    opened: Opened,
    in_the_scene: Language,
    shown: Shown,
    cx: &mut App,
) -> Result<()> {
    let root = handle.entity(cx).map_err(|error| {
        tracing::error!(%error, "the window over the scene has no root");
        Error::RootGone
    })?;
    let stage = Stage {
        opened,
        in_the_scene,
        root,
    };

    stage.apply_every_switch(cx);

    match shown {
        Shown::Shot { ready, within } => told_ready(ready, within, handle, cx),

        Shown::Switchable { kept } => {
            let options = switchboard_options(cx);
            let opening = cx.open_window(options, move |_, cx| {
                cx.new(|_| Switchboard { stage, kept })
            });

            cx.spawn(async move |_: &mut AsyncApp| {
                if let Err(error) = opening.await {
                    tracing::error!(%error, "the switchboard could not be opened");
                }
            })
            .detach();
        }
    }
    Ok(())
}

type Failure = Rc<RefCell<Option<Error>>>;

fn failed(failure: &Failure, error: Error, cx: &mut App) {
    *failure.borrow_mut() = Some(error);
    cx.quit();
}

pub fn run(opened: Opened, shown_as: Shown) -> Result<()> {
    let failure: Failure = Rc::new(RefCell::new(None));
    let recorded = Rc::clone(&failure);

    resonate_ui::lab_application().run(move |cx: &mut App| {
        resonate_ui::carry_the_fonts(cx);

        let in_the_scene = match resonate_ui::stage(opened.scene, cx) {
            Ok(staged) => staged.scene().language,
            Err(error) => return failed(&recorded, Error::Staged(Box::new(error)), cx),
        };
        let placing = match shown_as {
            Shown::Switchable { .. } => Placing::AsOpenedFirst,
            Shown::Shot { .. } => Placing::Maximised,
        };

        let holds_still =
            placing == Placing::Maximised && opened.switches.view == LabView::Listening;

        resonate_ui::wear(opened.switches.appearance(), cx);

        if holds_still {
            cx.set_reduce_motion(true);
        }

        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);

        let opening = resonate_ui::open_on_stage(placing, cx);

        cx.spawn(async move |cx: &mut AsyncApp| {
            let opened_or_not = opening.await;

            cx.update(|cx| {
                let shown_or_not = opened_or_not
                    .map_err(|error| Error::WindowUnopened(Box::new(error)))
                    .and_then(|handle| shown(handle, opened, in_the_scene, shown_as, cx));

                if let Err(error) = shown_or_not {
                    failed(&recorded, error, cx);
                }
            });
        })
        .detach();
    });

    failure.borrow_mut().take().map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_settled_outcome_round_trips_through_the_ready_file() {
        assert_eq!(
            parse_readiness(&format_readiness(Settled::Ready)),
            Some(Settled::Ready)
        );

        for because in Unsettled::ALL {
            assert_eq!(
                parse_readiness(&format_readiness(Settled::TimedOut(because))),
                Some(Settled::TimedOut(because))
            );
        }

        assert_eq!(parse_readiness("unsettled:bogus"), None);
        assert_eq!(parse_readiness(""), None);
    }
}
