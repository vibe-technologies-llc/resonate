use gpui::{Context, Div, SharedString, div, prelude::*, px, rgb};

use super::{Deleting, RootView};
use crate::{
    icons::Icon,
    models::Reach,
    motion, theme,
    views::{
        browser::syncs_with_other_devices,
        kit::{self},
        sheets::{self},
        spoken::Spoken,
    },
    words,
};

impl RootView {
    pub(crate) fn ask_to_delete(&mut self, deleting: Deleting, cx: &mut Context<Self>) {
        self.close_the_menu(cx);
        self.sheets
            .update(cx, |sheets, cx| sheets.ask_to_delete(deleting, cx));
    }

    pub(super) fn keep_the_track(&mut self, cx: &mut Context<Self>) {
        self.sheets
            .update(cx, |sheets, cx| sheets.take_the_deletion(cx));
    }

    pub(super) fn delete_the_track(&mut self, cx: &mut Context<Self>) {
        let Some(Deleting {
            tracks,
            title,
            everywhere,
            ..
        }) = self
            .sheets
            .update(cx, |sheets, cx| sheets.take_the_deletion(cx))
        else {
            return;
        };
        let reach = if everywhere {
            Reach::EveryDevice
        } else {
            Reach::ThisDevice
        };

        self.library.update(cx, |library, cx| {
            library.delete_tracks(tracks, title, reach, cx)
        });
        cx.notify();
    }

    pub(super) fn deletion_sheet(&self, deleting: &Deleting, cx: &mut Context<Self>) -> Div {
        let card = kit::sheet()
            .id("delete-sheet")
            .debug_selector(|| "delete-sheet".to_owned())
            .dialog(&deleting.asking())
            .track_focus(&self.sheet_panels.holding(sheets::DELETE_PANEL, cx))
            .w(px(theme::confirm_width()))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.keep_the_track(cx)))
            .child(kit::sheet_heading(
                "delete-sheet-asking",
                Icon::Delete,
                theme::failure(),
                deleting.asking(),
            ))
            .child(
                div()
                    .id("delete-sheet-saying")
                    .read_plainly_as(|| SharedString::from(deleting.saying()))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_size(px(theme::text_sm()))
                    .text_color(rgb(theme::muted()))
                    .child(kit::paragraph(SharedString::from(deleting.saying())))
                    .when(deleting.a_cut, |body| {
                        body.child(kit::paragraph(words::root::a_cut_goes_whole()))
                    })
                    .when(deleting.everywhere, |body| {
                        body.child(told_on_every_device(syncs_with_other_devices(cx)))
                    })
                    .child(
                        div()
                            .text_color(rgb(theme::text()))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(kit::paragraph(words::root::moved_to_the_trash())),
                    ),
            )
            .child(
                kit::sheet_actions()
                    .child(self.in_the_pane_ring(
                        kit::button(
                            "keep-the-track",
                            None,
                            words::root::cancel(),
                            words::root::keep_the_track_hint(key!(leave)),
                            kit::Tone::Outlined,
                        ),
                        |this, _, cx| this.keep_the_track(cx),
                        cx,
                    ))
                    .child(self.in_the_pane_ring(
                        kit::button(
                            "delete-the-track",
                            Some(Icon::Delete),
                            words::root::delete(),
                            words::root::delete_the_track_hint(),
                            kit::Tone::Destructive,
                        ),
                        |this, _, cx| this.delete_the_track(cx),
                        cx,
                    )),
            );

        kit::over_a_scrim(motion::lifted_in(card, "delete-sheet-arrives"))
    }
}

fn told_on_every_device(syncing: bool) -> Div {
    if syncing {
        return div()
            .debug_selector(|| "delete-sheet-told-now".to_owned())
            .child(kit::paragraph(words::root::goes_from_every_device()));
    }
    div()
        .debug_selector(|| "delete-sheet-told-when-sync-runs".to_owned())
        .child(kit::paragraph(words::root::told_when_sync_next_runs()))
}
