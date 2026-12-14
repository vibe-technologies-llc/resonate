use std::cell::Cell;

use gpui::{ScrollHandle, point, px};

pub(crate) struct SheetScrolls {
    shortcuts: ScrollHandle,
    sharing: ScrollHandle,
    welcome: ScrollHandle,
    slide: ScrollHandle,
    welcome_turn: Cell<usize>,
    slide_at: Cell<usize>,
}

impl SheetScrolls {
    pub(super) fn new() -> Self {
        Self {
            shortcuts: ScrollHandle::new(),
            sharing: ScrollHandle::new(),
            welcome: ScrollHandle::new(),
            slide: ScrollHandle::new(),
            welcome_turn: Cell::new(0),
            slide_at: Cell::new(0),
        }
    }

    pub(crate) fn shortcuts(&self) -> ScrollHandle {
        self.shortcuts.clone()
    }

    pub(crate) fn sharing(&self) -> ScrollHandle {
        self.sharing.clone()
    }

    pub(crate) fn welcome_at(&self, turn: usize) -> ScrollHandle {
        if self.welcome_turn.replace(turn) != turn {
            rewind(&self.welcome);
        }
        self.welcome.clone()
    }

    pub(crate) fn slide_at(&self, at: usize) -> ScrollHandle {
        if self.slide_at.replace(at) != at {
            rewind(&self.slide);
        }
        self.slide.clone()
    }

    pub(super) fn rewind_what_is_closed(&self, open: Open) {
        let held = [
            (open.shortcuts, &self.shortcuts),
            (open.sharing, &self.sharing),
            (open.welcome, &self.welcome),
            (open.wrapped, &self.slide),
        ];

        for (_, handle) in held.iter().filter(|(open, _)| !open) {
            rewind(handle);
        }
    }

    #[cfg(test)]
    pub(crate) fn scrolling(&self) -> Vec<(&'static str, ScrollHandle)> {
        vec![
            ("shortcuts-sheet", self.shortcuts.clone()),
            ("sharing-sheet", self.sharing.clone()),
            ("welcome-body", self.welcome.clone()),
            ("wrapped-slide-body", self.slide.clone()),
        ]
    }
}

#[derive(Clone, Copy)]
pub(super) struct Open {
    pub(super) shortcuts: bool,
    pub(super) sharing: bool,
    pub(super) welcome: bool,
    pub(super) wrapped: bool,
}

fn rewind(handle: &ScrollHandle) {
    handle.set_offset(point(px(0.0), px(0.0)));
}
