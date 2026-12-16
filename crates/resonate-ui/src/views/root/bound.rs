use gpui::{Context, Div, Window, prelude::*};
use resonate_core::Span;
use resonate_engine::{LoopEdit, LoopEnd, Nudged};

use super::RootView;
use crate::{
    ResonateApp,
    app::{
        BookmarkTheMoment, ChooseATheme, ClearTheLoop, ClearTheQueue, EndTheLoopEarlier,
        EndTheLoopLater, LoopFromHere, LoopToHere, ScanTheLibrary, SeekAStep, SeekAStepBack,
        SetTheSleepTimer, ShowThePane, StartTheLoopEarlier, StartTheLoopLater, SwitchTheEqualiser,
        seek_step,
    },
    views::{command_palette::Mode, reorder::Shift, root::Pane},
};

impl RootView {
    pub(super) fn answering_what_the_palette_offers(app: Div, cx: &mut Context<Self>) -> Div {
        app.on_action(cx.listener(|this, _: &SeekAStep, _, cx| this.seek_by(seek_step(), cx)))
            .on_action(cx.listener(|this, _: &SeekAStepBack, _, cx| {
                this.seek_by(-seek_step(), cx);
            }))
            .on_action(cx.listener(|this, _: &LoopFromHere, _, cx| this.loop_from_now(cx)))
            .on_action(cx.listener(|this, _: &LoopToHere, _, cx| this.loop_to_now(cx)))
            .on_action(cx.listener(|this, _: &StartTheLoopEarlier, _, cx| {
                this.nudge_the_loop(LoopEnd::A, Nudged::Earlier, cx);
            }))
            .on_action(cx.listener(|this, _: &StartTheLoopLater, _, cx| {
                this.nudge_the_loop(LoopEnd::A, Nudged::Later, cx);
            }))
            .on_action(cx.listener(|this, _: &EndTheLoopEarlier, _, cx| {
                this.nudge_the_loop(LoopEnd::B, Nudged::Earlier, cx);
            }))
            .on_action(cx.listener(|this, _: &EndTheLoopLater, _, cx| {
                this.nudge_the_loop(LoopEnd::B, Nudged::Later, cx);
            }))
            .on_action(cx.listener(|this, _: &ClearTheLoop, _, cx| {
                this.edit_the_loop(LoopEdit::Clear, cx);
            }))
            .on_action(cx.listener(|this, _: &BookmarkTheMoment, _, cx| this.bookmark_now(cx)))
            .on_action(cx.listener(|this, _: &ClearTheQueue, _, cx| this.clear_the_queue(cx)))
            .on_action(cx.listener(|this, _: &SwitchTheEqualiser, _, cx| {
                let on = this.equaliser.read(cx).bindings().enabled;

                this.switch_the_equaliser(!on, cx);
            }))
            .on_action(cx.listener(|this, _: &ChooseATheme, window, cx| {
                this.open_the_palette_at(Mode::Themes, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SetTheSleepTimer, window, cx| {
                this.open_the_palette_at(Mode::Sleep, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ScanTheLibrary, _, cx| {
                this.library.update(cx, |library, cx| library.rescan(cx));
            }))
            .on_action(cx.listener(|this, shown: &ShowThePane, _, cx| {
                this.show_the_pane_bound(shown.0, cx);
            }))
    }

    fn nudge_the_loop(&self, end: LoopEnd, nudged: Nudged, cx: &mut Context<Self>) {
        let looped = self
            .player
            .read(cx)
            .state()
            .current
            .and_then(|current| current.looped);
        let closed = looped.is_some_and(|looped| looped.b.is_some());

        if looped.is_none() || (end == LoopEnd::B && !closed) {
            return;
        }

        self.edit_the_loop(LoopEdit::Nudge(end, nudged), cx);
    }

    pub(crate) fn clear_the_queue(&mut self, cx: &mut Context<Self>) {
        let len = self.player.read(cx).queue().len();

        if let Some(last) = len.checked_sub(1) {
            self.drop_rows(Shift::Queue, Span::between(0, last), cx);
        }
    }

    fn show_the_pane_bound(&mut self, pane: Pane, cx: &mut Context<Self>) {
        let tabs = cx.global::<ResonateApp>().tabs;
        let serving = self.server.read(cx).is_open();

        if pane.is_there(tabs, serving) {
            self.choose_pane(pane, cx);
        }
    }

    pub(crate) fn open_the_palette_at(
        &mut self,
        mode: Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_command_palette(window, cx);
        self.enter_command_palette_mode(mode, window, cx);
    }
}
