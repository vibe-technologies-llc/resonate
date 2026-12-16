use std::time::Duration;

use gpui::{AppContext as _, Context, Entity, EventEmitter, Task, Window};

use super::RootView;
use crate::{ResonateApp, WindowSize};

const WINDOW_SIZE_SETTLE: Duration = Duration::from_millis(400);

pub(crate) struct Remembered {
    tab: bool,
    window_size: bool,
    settings_category: bool,
    last_window_size: Option<WindowSize>,
    window_size_unkept: Option<WindowSize>,
    window_size_settled: Task<()>,
}

pub(crate) struct WindowSizeSettled;

impl EventEmitter<WindowSizeSettled> for Remembered {}

impl Remembered {
    pub(super) fn made_for(window: &Window, cx: &mut Context<RootView>) -> Entity<Self> {
        let global = cx.global::<ResonateApp>();
        let remembered = Self {
            tab: global.remember_tab,
            window_size: global.remember_window_size,
            settings_category: global.remember_settings_category,
            last_window_size: WindowSize::from_pixels(window.window_bounds().get_bounds().size),
            window_size_unkept: None,
            window_size_settled: Task::ready(()),
        };
        let remembered = cx.new(|_| remembered);

        cx.subscribe(&remembered, |root, _, _: &WindowSizeSettled, cx| {
            root.keep_the_window_size(cx);
        })
        .detach();
        remembered
    }

    pub(crate) const fn tab(&self) -> bool {
        self.tab
    }

    pub(crate) const fn window_size(&self) -> bool {
        self.window_size
    }

    pub(crate) const fn settings_category(&self) -> bool {
        self.settings_category
    }

    pub(crate) const fn remember_tab(&mut self, remember: bool) {
        self.tab = remember;
    }

    pub(crate) const fn remember_window_size(&mut self, remember: bool) {
        self.window_size = remember;
    }

    pub(crate) const fn remember_settings_category(&mut self, remember: bool) {
        self.settings_category = remember;
    }

    pub(super) fn resized(&mut self, size: WindowSize, cx: &mut Context<Self>) -> bool {
        if self.last_window_size == Some(size) {
            return false;
        }

        self.last_window_size = Some(size);

        if !self.window_size {
            return false;
        }

        self.window_size_unkept = Some(size);

        self.window_size_settled = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WINDOW_SIZE_SETTLE).await;

            let settled = this.update(cx, |_, cx| cx.emit(WindowSizeSettled));
            let _ = settled;
        });
        true
    }

    pub(super) const fn window_size_to_keep(&mut self) -> Option<WindowSize> {
        match self.window_size_unkept.take() {
            Some(size) if self.window_size => Some(size),
            Some(_) | None => None,
        }
    }

    pub(crate) const fn kept_the_window_size(&mut self, size: WindowSize) {
        self.last_window_size = Some(size);
        self.window_size_unkept = None;
    }

    pub(crate) const fn forget_the_window_size(&mut self) {
        self.last_window_size = None;
        self.window_size_unkept = None;
    }
}
