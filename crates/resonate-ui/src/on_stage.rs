use gpui::{
    App, AppContext as _, AsyncApp, Bounds, Entity, SharedString, Task, WindowBounds, WindowHandle,
};
use resonate_core::Appearance;
use resonate_words::{Language, LanguageChoice, RegionChoice, RegionTag};

use crate::{
    Error, Pane, Result, RootView, WindowKind,
    app::{self, WINDOW_TITLE},
    fonts, theme,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placing {
    AsOpenedFirst,
    Maximised,
}

pub fn lab_application() -> gpui::Application {
    app::application()
}

pub fn carry_the_fonts(cx: &mut App) {
    app::carry_the_fonts(cx);
}

pub fn body_face() -> SharedString {
    fonts::body()
}

pub fn open_on_stage(placing: Placing, cx: &mut App) -> Task<Result<WindowHandle<RootView>>> {
    let bounds = Bounds::centered(None, app::as_opened_first(), cx);
    let options = app::main_window(match placing {
        Placing::AsOpenedFirst => WindowBounds::Windowed(bounds),
        Placing::Maximised => WindowBounds::Maximized(bounds),
    });
    let opening = cx.open_window(options, |window, cx| {
        window.set_window_title(WINDOW_TITLE);
        cx.new(|cx| RootView::new(window, cx))
    });

    cx.spawn(async move |_: &mut AsyncApp| {
        opening.await.map_err(|source| {
            tracing::error!(window = ?WindowKind::Main, error = ?source, "gpui failed to open a window");
            Error::WindowOpen {
                kind: WindowKind::Main,
            }
        })
    })
}

pub fn wear(appearance: Appearance, cx: &mut App) {
    theme::wear(appearance);
    cx.refresh_windows();
}

pub fn speak_in(root: &Entity<RootView>, language: Language, cx: &mut App) {
    root.update(cx, |root, cx| {
        root.speak(LanguageChoice::Chosen(language), cx);
    });
}

pub fn settle_in(root: &Entity<RootView>, region: RegionTag, cx: &mut App) {
    root.update(cx, |root, cx| {
        root.settle_the_region(RegionChoice::Chosen(region), cx);
    });
}

pub fn show_in(root: &Entity<RootView>, pane: Pane, cx: &mut App) {
    root.update(cx, |root, cx| root.choose_pane(pane, cx));
}
