use std::{slice, time::Instant};

use gpui::{
    AnimationElement, Context, Div, Role, ScrollHandle, SharedString, Stateful, div, prelude::*,
    px, rems, rgb,
};
use resonate_core::{TrackId, ZoneId};
use resonate_library::Track;

use super::{DOWNLOADS_PANEL_GAP, DOWNLOADS_TOGGLE_PRESS, RootView, gathering::QueuePress};
use crate::{
    Selection,
    downloads::{self, Download, Fetching},
    icons::{self, Icon},
    motion, theme,
    toast::{self},
    views::{
        browser::{self},
        hint::Names,
        kit::{self, Casts as _, EndsInAnEllipsis, Reading as _},
        listing::{self},
        scrollbar::Scrollbars,
        spoken::{self, Spoken},
    },
    words,
};

#[derive(Default)]
pub(crate) struct DownloadsPanel {
    open: bool,
    pressed_off: Option<Instant>,
    scroll: ScrollHandle,
}

impl DownloadsPanel {
    #[cfg(test)]
    pub(crate) fn scrolling(&self) -> Vec<(&'static str, ScrollHandle)> {
        vec![("download-list", self.scroll.clone())]
    }

    pub(crate) const fn is_open(&self) -> bool {
        self.open
    }

    fn opened(&mut self) {
        self.open = true;
    }

    fn closed(&mut self) {
        self.open = false;
    }

    fn pressed_off(&mut self) {
        self.pressed_off = Some(Instant::now());
        self.open = false;
    }

    fn its_row_pressed(&mut self) {
        let closed_by_this_press = self
            .pressed_off
            .take()
            .is_some_and(|pressed| pressed.elapsed() < DOWNLOADS_TOGGLE_PRESS);

        if !closed_by_this_press {
            self.open = !self.open;
        }
    }
}

impl RootView {
    pub(crate) fn open_the_downloads(&mut self, cx: &mut Context<Self>) {
        self.downloads_panel.update(cx, |panel, _| panel.opened());
        cx.notify();
    }

    pub(super) fn download_status(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let library = self.library.read(cx);
        let fetching: Vec<Fetching> = library
            .downloads()
            .iter()
            .map(|download| library.fetching(download))
            .collect();
        let keeping = library.keeps_left();

        let underway = keeping.is_some() || fetching.iter().copied().any(Fetching::is_underway);
        let arriving = library.downloads().iter().any(|download| {
            library
                .fetched(download)
                .is_some_and(|fetched| fetched.is_arriving())
        });
        let said = keeping.map_or_else(
            || downloads::summed_up(&fetching, arriving),
            downloads::keeping_said,
        );
        let open = self.downloads_panel.read(cx).is_open();
        let hint = if open {
            words::root::hide_downloads_hint()
        } else {
            words::root::show_downloads_hint()
        };
        let mark = if underway {
            theme::accent()
        } else {
            theme::faint()
        };

        let compact = theme::sidebar().compact;
        let row = div()
            .id("downloads")
            .debug_selector(|| "downloads".to_owned())
            .named_as(Role::Button, &said, hint)
            .thrown(open)
            .flex_in_reading_order()
            .items_center()
            .gap_2p5()
            .h(px(theme::sidebar_row()))
            .when_else(compact, |row| row.justify_center(), |row| row.px_3())
            .rounded_md()
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme::hover())))
            .names(hint)
            .text_size(px(theme::text_sm()))
            .child(kit::level_mark(
                icons::icon(Icon::Download, theme::pane_icon(), mark),
                theme::pane_icon(),
            ))
            .when(!compact, |row| {
                row.child(
                    kit::level(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(rgb(theme::muted()))
                            .truncate()
                            .ends_in_an_ellipsis()
                            .child(said),
                    )
                    .filling_the_row(),
                )
                .child(icons::icon(
                    if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronUp
                    },
                    theme::row_marker_icon(),
                    theme::faint(),
                ))
            });

        self.in_the_standing_ring(
            "downloads",
            row,
            |this, _, cx| {
                this.downloads_panel
                    .update(cx, |panel, _| panel.its_row_pressed());
                cx.notify();
            },
            cx,
        )
    }

    pub(super) fn downloads_over_the_app(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnimationElement<Stateful<Div>>> {
        let panel = self.downloads_panel.read(cx);
        let scroll = panel.scroll.clone();

        if !panel.is_open() {
            return None;
        }

        let library = self.library.read(cx);
        let keeping = library.keeps_left();

        if library.downloads().is_empty() && keeping.is_none() {
            return None;
        }

        let rows: Vec<(Download, Fetching)> = library
            .downloads()
            .iter()
            .map(|download| (download.clone(), library.fetching(download)))
            .collect();
        let finished = rows.iter().any(|(_, fetching)| !fetching.is_underway());

        let mut list = div()
            .id("download-list")
            .debug_selector(|| "download-list".to_owned())
            .flex()
            .flex_col()
            .gap_0p5()
            .max_h(px(theme::downloads_height()))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .when_some(keeping, |list, left| list.child(self.keep_row(left, cx)));

        for (at, (download, fetching)) in rows.into_iter().enumerate() {
            let row = self.download_row(at, &download, fetching, cx);

            list = if download.is_leaving() {
                let leaves = listing::keyed_by("download-leaves", &download.found.recording);

                list.child(motion::faded_out(row, leaves))
            } else {
                list.child(row)
            };
        }

        let resting = px(theme::transport_height() + DOWNLOADS_PANEL_GAP);

        Some(motion::risen_in(
            div()
                .id("downloads-panel")
                .named_as(Role::Dialog, words::root::downloads_panel_label(), "")
                .absolute()
                .inset_at_the_start(px(theme::sidebar_width() + DOWNLOADS_PANEL_GAP))
                .bottom(resting)
                .w(px(theme::downloads_width()))
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded_lg()
                .bg(rgb(theme::raised()))
                .border_1()
                .border_color(rgb(theme::soft_edge()))
                .casting(kit::Cast::Short)
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.downloads_panel
                        .update(cx, |panel, _| panel.pressed_off());
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_in_reading_order()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .start_padding(rems(0.5))
                        .child(kit::eyebrow(words::root::downloads()))
                        .child(
                            div()
                                .flex_in_reading_order()
                                .items_center()
                                .gap_1()
                                .when(finished, |actions| {
                                    actions.child(self.in_the_pane_ring(
                                        kit::button(
                                            "clear-downloads",
                                            None,
                                            words::root::clear_finished(),
                                            words::root::clear_downloads_hint(),
                                            kit::Tone::Ghost,
                                        ),
                                        |this, _, cx| {
                                            this.library.update(cx, |library, cx| {
                                                library.clear_finished_downloads(cx);
                                            });
                                        },
                                        cx,
                                    ))
                                })
                                .child(self.in_the_pane_ring(
                                    kit::icon_button(
                                        "close-downloads",
                                        Icon::Close,
                                        words::root::hide_downloads_hint(),
                                    ),
                                    |this, _, cx| {
                                        this.close_the_downloads(cx);
                                    },
                                    cx,
                                )),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .child(list)
                        .child(Scrollbars::of(cx).vertical("downloads-scrollbar", scroll)),
                ),
            "downloads-arrives",
            resting,
        ))
    }

    pub(super) fn close_the_downloads(&mut self, cx: &mut Context<Self>) {
        self.downloads_panel.update(cx, |panel, _| panel.closed());
        cx.notify();
    }

    pub(super) fn keep_row(&self, left: u64, cx: &mut Context<Self>) -> Div {
        let said = downloads::keeping_said(left);
        div()
            .flex_in_reading_order()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_size(px(theme::text_sm()))
                            .text_color(rgb(theme::text()))
                            .truncate()
                            .ends_in_an_ellipsis()
                            .child(words::root::keeping_songs()),
                    )
                    .child(
                        div()
                            .text_size(px(theme::text_xs()))
                            .text_color(rgb(theme::accent()))
                            .truncate()
                            .ends_in_an_ellipsis()
                            .child(said),
                    ),
            )
            .child(self.in_the_pane_ring(
                kit::icon_button("stop-keeping", Icon::Stop, words::root::stop_keeping_hint()),
                |this, _, cx| {
                    this.library
                        .update(cx, |library, cx| library.stop_keeping(cx));
                },
                cx,
            ))
    }

    pub(super) fn download_row(
        &self,
        at: usize,
        download: &Download,
        fetching: Fetching,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let recording = download.found.recording.clone();
        let again = download.found.clone();
        let state = browser::fetching_colour(fetching);
        let library = self.library.read(cx);
        let saying = downloads::saying_while(fetching, library.fetched(download).as_ref());
        let album = library.downloaded_album(download);
        let replacing = library
            .replaces_a_song(download)
            .then(words::downloads::replacing);
        let track = library
            .downloaded_track(download)
            .filter(|_| fetching == Fetching::Downloaded);

        let spoken_row = || {
            spoken::joined([
                download.found.title.as_str(),
                download.found.artist.as_str(),
                replacing.unwrap_or_default(),
                saying.as_ref(),
            ])
        };

        let text = div()
            .id(listing::keyed_by("open-download", &recording))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .text_size(px(theme::text_sm()))
                    .text_color(rgb(theme::text()))
                    .truncate()
                    .ends_in_an_ellipsis()
                    .child(SharedString::from(download.found.title.clone())),
            )
            .child(
                div()
                    .text_size(px(theme::text_xs()))
                    .text_color(rgb(theme::faint()))
                    .truncate()
                    .ends_in_an_ellipsis()
                    .child(SharedString::from(download.found.artist.clone())),
            )
            .when_some(replacing, |text, replacing| {
                text.child(
                    div()
                        .text_size(px(theme::text_xs()))
                        .text_color(rgb(theme::muted()))
                        .truncate()
                        .ends_in_an_ellipsis()
                        .child(replacing),
                )
            })
            .child(
                div()
                    .text_size(px(theme::text_xs()))
                    .text_color(rgb(state))
                    .truncate()
                    .ends_in_an_ellipsis()
                    .child(saying.clone()),
            );
        let text = match album {
            Some(album) => self.in_the_pane_ring(
                text.cursor_pointer()
                    .names(words::root::open_download_hint())
                    .named_as(
                        Role::Link,
                        &download.found.title,
                        words::root::open_download_hint(),
                    ),
                move |this, _, cx| {
                    this.close_the_downloads(cx);
                    this.opened(Selection::Album(album), cx);
                },
                cx,
            ),
            None => text,
        };

        let actions = div()
            .flex_in_reading_order()
            .flex_none()
            .items_center()
            .gap_0p5()
            .when_some(track, |actions, track| {
                actions.child(self.in_the_pane_ring(
                    kit::icon_button(
                        listing::keyed_by("play-download", &recording),
                        Icon::Play,
                        words::root::play_download_hint(),
                    ),
                    move |this, _, cx| {
                        this.play_the_download(track, cx);
                    },
                    cx,
                ))
            })
            .when(fetching.can_be_asked_again(), |actions| {
                actions.child(self.in_the_pane_ring(
                    kit::icon_button(
                        listing::keyed_by("ask-again", &recording),
                        Icon::Redo,
                        words::root::ask_again_hint(),
                    ),
                    move |this, _, cx| {
                        let wanted = again.clone();

                        this.library
                            .update(cx, |library, cx| library.want_found(wanted, cx));
                    },
                    cx,
                ))
            })
            .when(fetching.can_be_cancelled(), |actions| {
                let cancelled = recording.clone();
                actions.child(
                    self.in_the_pane_ring(
                        kit::icon_button(
                            listing::keyed_by("cancel-download", &recording),
                            Icon::Stop,
                            words::root::cancel_download_hint(),
                        )
                        .debug_selector(move || format!("cancel-download-{at}")),
                        move |this, _, cx| {
                            this.library.update(cx, |library, cx| {
                                library.cancel_download(&cancelled, cx);
                            });
                        },
                        cx,
                    ),
                )
            })
            .when(!fetching.is_underway(), |actions| {
                let dismissed = recording.clone();
                actions.child(self.in_the_pane_ring(
                    kit::icon_button(
                        listing::keyed_by("dismiss-download", &recording),
                        Icon::Close,
                        words::root::dismiss_download_hint(),
                    ),
                    move |this, _, cx| {
                        this.library.update(cx, |library, cx| {
                            library.dismiss_download(&dismissed, cx);
                        });
                    },
                    cx,
                ))
            });

        div()
            .id(listing::keyed_by("download", &recording))
            .debug_selector(move || format!("download-{at}"))
            .listed_as(spoken_row)
            .flex_in_reading_order()
            .items_center()
            .gap_2()
            .start_padding(rems(0.75))
            .end_padding(rems(0.25))
            .py_1p5()
            .rounded_md()
            .child(text)
            .child(actions)
    }

    fn play_the_download(&mut self, track: TrackId, cx: &mut Context<Self>) {
        let catalog = self.library.read(cx).catalog();

        self.read_in_turn(
            QueuePress::Plays,
            move || catalog.track(track),
            cx,
            Self::plays_the_downloaded,
        );
    }

    pub(super) fn play_what_was_downloaded(
        &mut self,
        track: TrackId,
        zone: ZoneId,
        cx: &mut Context<Self>,
    ) {
        let catalog = self.library.read(cx).catalog();

        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { catalog.track(track) })
                .await;
            let played = this.update(cx, |this, cx| {
                this.land_on(zone, cx, |this, cx| this.plays_the_downloaded(read, cx));
            });
            let _ = played;
        })
        .detach();
    }

    fn plays_the_downloaded(
        &mut self,
        read: resonate_library::Result<Option<Track>>,
        cx: &mut Context<Self>,
    ) {
        match read {
            Ok(Some(track)) => self.play(slice::from_ref(&track), 0, cx),

            Ok(None) => {}

            Err(error) => {
                tracing::warn!(%error, "a downloaded song could not be read to play");
                toast::tell(toast::could_not(words::root::play_that_song(), &error), cx);
            }
        }
    }
}
