use gpui::{App, ScrollHandle};

use crate::RootView;

pub(super) fn known(root: &RootView, cx: &App) -> Vec<(&'static str, ScrollHandle)> {
    let settings = root.settings_pane.read(cx);
    let mut known = vec![
        ("settings", settings.shown.scroll.clone()),
        ("settings", settings.shown.rail_scroll.clone()),
        ("remote-devices", settings.remotely.scroll.clone()),
        ("analysis", root.analysis.read(cx).scroll()),
        ("lyric-sheet", root.lyrics.read(cx).scroll().clone()),
        (
            "replacing-rows",
            root.sheets.read(cx).replacing_rows().clone(),
        ),
    ];

    known.extend(root.sheets.read(cx).scrolling(cx));
    known.extend(root.social.read(cx).scrolling());
    known.extend(root.listen.read(cx).scrolling());
    known.extend(root.inspector.read(cx).scrolling());
    known.extend(root.statistics.read(cx).scrolling());
    known.extend(root.party.read(cx).scrolling());
    known.extend(root.suggestions.read(cx).scrolling());
    known.extend(root.services.read(cx).scrolling());
    known.extend(root.matching.read(cx).scrolling());
    known.extend(root.downloads_panel.read(cx).scrolling());
    known.extend(root.command_palette.read(cx).scrolling());
    known.extend(root.browsing.read(cx).scrolling());
    known.extend(root.window_scrolls.scrolling());
    known
}
