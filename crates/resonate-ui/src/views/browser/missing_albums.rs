use gpui::{
    ClickEvent, Context, Div, FontWeight, SharedString, Stateful, Task, div, prelude::*, px, rems,
    rgb,
};
use resonate_core::AlbumId;
use resonate_library::{AlbumFound, AlbumNotHeld, Column, Lit, Mbid, NewRelease};

use super::{
    grid::CELL_GROUP,
    menus::unheld_album_menu,
    missing_rows::{UNHELD_COVER, fetching_colour, unheld_cover},
};
use crate::{
    Drawn, Selection,
    icons::Icon,
    serial::Serial,
    theme,
    views::{
        hint::Names,
        kit,
        kit::{Casts as _, EndsInAnEllipsis, Reading as _},
        listing, menu,
        menu::AtTheReach,
        pointed,
        pointed::LitUnderThePointer,
        root::{RootView, framed_cover},
        spoken,
        spoken::Spoken,
    },
    words,
};

impl RootView {
    pub(super) fn album_not_held_cell(
        &self,
        album: &AlbumNotHeld,
        side: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.unheld_album_cell(
            UnheldAlbum {
                group: &album.release.mbid,
                pressing: album.pressing.as_ref(),
                title: &album.release.title,
                artist: None,
                caption: described(&album.release.kind, album.release.first_released.as_deref()),
                highlight: false,
            },
            side,
            None,
            cx,
        )
    }

    pub(crate) fn album_found_cell(
        &self,
        album: &AlbumFound,
        side: f32,
        reach: Option<AtTheReach>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let by = SharedString::from(album.artist.clone());
        let described = described(&album.kind, album.first_released.as_deref());

        let caption = match described.is_empty() {
            true => by.to_string(),
            false => format!("{by} · {described}"),
        };

        let selector = format!("album-found-{}", album.group);

        self.unheld_album_cell(
            UnheldAlbum {
                group: &album.group,
                pressing: None,
                title: &album.title,
                artist: Some(album.artist.as_str()),
                caption,
                highlight: true,
            },
            side,
            reach,
            cx,
        )
        .debug_selector(move || selector.clone())
    }

    pub(crate) fn new_release_cell(
        &self,
        release: &NewRelease,
        side: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let group = release.group.clone();
        let when = release.released_on().map_or_else(
            || {
                release
                    .first_released
                    .get(..4)
                    .unwrap_or_default()
                    .to_owned()
            },
            |day| day.day_month_and_year(),
        );
        let caption = [
            Some(release.artist_name.clone()),
            release.kind.clone(),
            (!when.is_empty()).then_some(when),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let selector = format!("new-release-{}", release.group);
        let dismissing = format!("dismiss-new-release-{}", release.group);

        self.unheld_album_cell(
            UnheldAlbum {
                group: &release.group,
                pressing: None,
                title: &release.title,
                artist: Some(release.artist_name.as_str()),
                caption,
                highlight: false,
            },
            side,
            None,
            cx,
        )
        .relative()
        .child(
            kit::icon_button(
                listing::keyed_by("dismiss-new-release", &group),
                Icon::Close,
                words::browser::dismiss_new_release_hint(),
            )
            .absolute()
            .top_1()
            .inset_at_the_end(rems(0.25))
            .rounded_md()
            .bg(kit::cover_veil())
            .opacity(0.0)
            .group_hover(CELL_GROUP, |mark| mark.opacity(1.0))
            .debug_selector(move || dismissing.clone())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.library.update(cx, |library, cx| {
                    library.dismiss_new_release(group.clone(), cx);
                });
            })),
        )
        .debug_selector(move || selector.clone())
    }

    fn unheld_album_cell(
        &self,
        album: UnheldAlbum<'_>,
        side: f32,
        reach: Option<AtTheReach>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let group = album.group.clone();
        let pressing = album.pressing.cloned();
        let fetching = self.library.read(cx).fetching_album(&group);
        let told = self.library.read(cx).told_album(&group);
        let opening = self.library.read(cx).is_opening_album(&group);
        let can_ask = self.library.read(cx).can_enrich();
        let lit_title = match album.highlight {
            true => self
                .library
                .read(cx)
                .search()
                .lit(album.title, Column::Album),
            false => Lit::new(),
        };
        let art = self.library.update(cx, |library, cx| {
            library.released_cover_with_group(
                album.pressing.unwrap_or(&group),
                Some(&group),
                Drawn::InAGrid,
                cx,
            )
        });
        let cover = match art {
            Some(art) => framed_cover(Some(art), side).opacity(UNHELD_COVER),
            None => unheld_cover(side),
        };

        let under = match fetching {
            Some(fetching) => div()
                .text_color(rgb(fetching_colour(fetching)))
                .child(kit::paragraph(told.unwrap_or_else(|| fetching.saying()))),
            None if opening => div()
                .text_color(rgb(theme::accent()))
                .child(kit::paragraph(words::browser::opening())),
            None => div()
                .text_color(rgb(theme::faint()))
                .child(kit::paragraph(SharedString::from(album.caption))),
        };
        let pressable = can_ask;
        let cell_id = listing::keyed_by("album-not-held", &group);
        let pointed = pointed::is_pointed_at(&cell_id);
        let quick_download = (pressable && fetching.is_none()).then(|| {
            let group = group.clone();
            let pressing = pressing.clone();

            kit::icon_button(
                listing::keyed_by("want-album", &group),
                Icon::Download,
                words::browser::download_album_hint(),
            )
            .absolute()
            .bottom_1()
            .inset_at_the_end(rems(0.25))
            .rounded_md()
            .bg(kit::cover_veil())
            .opacity(0.0)
            .group_hover(CELL_GROUP, |mark| mark.opacity(1.0))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.library.update(cx, |library, cx| {
                    library.want_album(group.clone(), pressing.clone(), cx);
                });
            }))
        });

        let cell = div()
            .id(cell_id.clone())
            .listed_as(|| spoken::song(album.title, Some(words::browser::not_in_the_library())))
            .follows_the_pointer(cell_id)
            .group(CELL_GROUP)
            .flex()
            .flex_none()
            .flex_col()
            .gap_2p5()
            .w(px(side))
            .child(
                div()
                    .relative()
                    .rounded(px(8.0))
                    .when(pressable, |frame| {
                        frame.group_hover(CELL_GROUP, |frame| frame.casting(kit::Cast::Short))
                    })
                    .child(cover)
                    .children(quick_download),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .text_size(px(theme::text_sm()))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if pointed && pressable {
                                theme::accent()
                            } else {
                                theme::muted()
                            }))
                            .truncate()
                            .ends_in_an_ellipsis()
                            .child(listing::matched(
                                SharedString::from(album.title.to_owned()),
                                lit_title,
                            )),
                    )
                    .child(
                        under
                            .text_size(px(theme::text_xs()))
                            .truncate()
                            .ends_in_an_ellipsis(),
                    ),
            );

        let menu_group = group.clone();
        let menu_pressing = pressing;
        let menu_title = SharedString::from(album.title.to_owned());
        let menu_artist = album.artist.map(|name| SharedString::from(name.to_owned()));
        let is_fetching = fetching.is_some();

        let cell = if pressable {
            cell.cursor_pointer()
                .names(words::browser::open_album_not_held_hint())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_album_not_held(group.clone(), cx);
                }))
        } else {
            cell
        };

        menu::opens_a_reachable_menu(
            cell,
            reach,
            move |_, at, _| {
                unheld_album_menu(
                    at,
                    menu_group.clone(),
                    menu_pressing.clone(),
                    menu_title.clone(),
                    menu_artist.clone(),
                    is_fetching,
                    can_ask,
                )
            },
            cx,
        )
    }

    pub(crate) fn open_album_not_held(&mut self, group: Mbid, cx: &mut Context<Self>) {
        let pressed = self.press_a_lookup();
        let landed = self
            .library
            .update(cx, |library, cx| library.land_album_not_held(group, cx));

        self.open_once_landed(pressed, landed, cx);
    }

    pub(crate) fn open_release_not_held(&mut self, release: Mbid, cx: &mut Context<Self>) {
        let pressed = self.press_a_lookup();
        let landed = self
            .library
            .update(cx, |library, cx| library.land_release_not_held(release, cx));

        self.open_once_landed(pressed, landed, cx);
    }

    fn open_once_landed(
        &mut self,
        pressed: Serial,
        landed: Task<Option<AlbumId>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let Some(album) = landed.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if !this.window_has_moved_on_from(pressed, cx) {
                    this.opened(Selection::Album(album), cx);
                }
            });
        })
        .detach();
    }
}

pub(super) fn not_held_heading(albums: usize, under_the_held: bool) -> Div {
    div()
        .w_full()
        .when(under_the_held, |heading| heading.pt_4())
        .text_size(px(theme::text_xs()))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(theme::faint()))
        .child(SharedString::from(
            words::browser::releases_not_in_your_library(albums),
        ))
}

struct UnheldAlbum<'a> {
    group: &'a Mbid,
    pressing: Option<&'a Mbid>,
    title: &'a str,
    artist: Option<&'a str>,
    caption: String,
    highlight: bool,
}

fn described(kind: &Option<String>, first_released: Option<&str>) -> String {
    [
        kind.clone(),
        first_released
            .and_then(|date| date.get(..4))
            .map(str::to_owned),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}
