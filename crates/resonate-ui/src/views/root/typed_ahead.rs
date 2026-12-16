use std::time::Instant;

use gpui::{AppContext as _, Context, Entity, Task};

use super::RootView;
use crate::views::{
    reorder::Reach,
    typing::{self, TypeAhead},
};

pub(crate) struct TypedAhead {
    ahead: TypeAhead,
    stops: Task<()>,
    last_typed: Option<Instant>,
    landed_by_a_jump: Option<Reach>,
}

impl Default for TypedAhead {
    fn default() -> Self {
        Self {
            ahead: TypeAhead::default(),
            stops: Task::ready(()),
            last_typed: None,
            landed_by_a_jump: None,
        }
    }
}

impl TypedAhead {
    pub(super) fn made_for(cx: &mut Context<RootView>) -> Entity<Self> {
        let typed_ahead = cx.new(|_| Self::default());

        cx.observe(&typed_ahead, |_, _, cx| cx.notify()).detach();
        typed_ahead
    }

    pub(crate) fn is_live(&self) -> bool {
        self.ahead.is_live()
    }

    pub(crate) fn typed(&self) -> Option<&str> {
        self.ahead.typed()
    }

    pub(super) const fn found(&self) -> bool {
        self.ahead.found()
    }

    pub(super) fn is_typing(&self) -> bool {
        self.ahead.is_live()
            || self
                .last_typed
                .is_some_and(|typed| typed.elapsed() < typing::HELD_FOR)
    }

    pub(super) fn typed_now(&mut self) {
        self.last_typed = Some(Instant::now());
    }

    pub(super) fn took(&mut self, letter: &str, cx: &mut Context<Self>) {
        self.ahead.took(letter, Instant::now());
        self.stops_soon(cx);
    }

    pub(super) fn dropped_a_letter(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.ahead.is_live() {
            return false;
        }

        self.ahead.dropped_a_letter(Instant::now());
        self.stops_soon(cx);
        true
    }

    pub(super) fn landed(&mut self, found: bool) {
        self.ahead.landed(found);
    }

    pub(super) fn stop(&mut self) -> bool {
        if !self.ahead.cleared() {
            return false;
        }

        self.stops = Task::ready(());
        true
    }

    fn stops_soon(&mut self, cx: &mut Context<Self>) {
        self.stops = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(typing::HELD_FOR).await;

            let stopped = this.update(cx, |typed, cx| {
                if typed.ahead.ran_out_by(Instant::now()) && typed.stop() {
                    cx.notify();
                }
            });
            let _ = stopped;
        });
    }

    pub(crate) const fn landed_by_a_jump(&self) -> Option<&Reach> {
        self.landed_by_a_jump.as_ref()
    }

    pub(crate) fn jumped_to(&mut self, landed: Option<Reach>) {
        self.landed_by_a_jump = landed;
    }

    pub(crate) fn forget_the_jump(&mut self) {
        self.landed_by_a_jump = None;
    }
}
