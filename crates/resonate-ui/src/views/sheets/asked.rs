use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use futures_channel::mpsc::unbounded;
use gpui::{Context, Entity, ScrollHandle, UniformListScrollHandle, point, px};
use resonate_core::{PlaylistId, TrackId};
use resonate_library::{BookmarkId, Looked, LookingFor, Replaceable};

use super::Standing;
use crate::{
    LibraryModel, toast,
    views::{
        playlists::{Held, Naming},
        replacing::ReplacingSheet,
        root::Deleting,
        welcome::WelcomeTour,
    },
    words,
};

pub(crate) struct Sheets {
    pub(super) standing: Standing,
    deleting: Option<Deleting>,
    replacing: Option<ReplacingSheet>,
    replacing_rows: ScrollHandle,
    naming: Option<Naming>,
    adding: Option<Held>,
    picker_rows: UniformListScrollHandle,
    naming_a_bookmark: Option<BookmarkId>,
    shortcuts: bool,
    shortcuts_scroll: ScrollHandle,
    welcome: Option<Entity<WelcomeTour>>,
    library: Entity<LibraryModel>,
}

impl Sheets {
    pub(crate) fn new(library: Entity<LibraryModel>) -> Self {
        Self {
            standing: Standing::default(),
            deleting: None,
            replacing: None,
            replacing_rows: ScrollHandle::new(),
            naming: None,
            adding: None,
            picker_rows: UniformListScrollHandle::default(),
            naming_a_bookmark: None,
            shortcuts: false,
            shortcuts_scroll: ScrollHandle::new(),
            welcome: None,
            library,
        }
    }

    pub(crate) const fn deleting(&self) -> Option<&Deleting> {
        self.deleting.as_ref()
    }

    pub(crate) const fn replacing(&self) -> Option<&ReplacingSheet> {
        self.replacing.as_ref()
    }

    pub(crate) const fn replacing_rows(&self) -> &ScrollHandle {
        &self.replacing_rows
    }

    pub(crate) const fn naming(&self) -> Option<Naming> {
        self.naming
    }

    pub(crate) const fn adding(&self) -> Option<&Held> {
        self.adding.as_ref()
    }

    pub(crate) const fn picker_rows(&self) -> &UniformListScrollHandle {
        &self.picker_rows
    }

    pub(crate) const fn naming_a_bookmark(&self) -> Option<BookmarkId> {
        self.naming_a_bookmark
    }

    pub(crate) const fn shortcuts_open(&self) -> bool {
        self.shortcuts
    }

    pub(crate) const fn shortcuts_scroll(&self) -> &ScrollHandle {
        &self.shortcuts_scroll
    }

    #[cfg(test)]
    pub(crate) fn scrolling(&self, cx: &gpui::App) -> Vec<(&'static str, ScrollHandle)> {
        let mut known = vec![("shortcuts-sheet", self.shortcuts_scroll.clone())];

        known.extend(
            self.welcome
                .as_ref()
                .map(|tour| ("welcome-body", tour.read(cx).scroll().clone())),
        );
        known
    }

    pub(crate) const fn welcome(&self) -> Option<&Entity<WelcomeTour>> {
        self.welcome.as_ref()
    }
}

impl Sheets {
    pub(crate) fn ask_to_delete(&mut self, deleting: Deleting, cx: &mut Context<Self>) {
        self.deleting = Some(deleting);
        cx.notify();
    }

    pub(crate) fn take_the_deletion(&mut self, cx: &mut Context<Self>) -> Option<Deleting> {
        cx.notify();
        self.deleting.take()
    }

    pub(crate) fn hold_for_a_playlist(&mut self, holding: Held, cx: &mut Context<Self>) {
        self.naming = None;
        self.adding = Some(holding);
        cx.notify();
    }

    pub(crate) fn name_a_playlist(&mut self, naming: Naming, cx: &mut Context<Self>) {
        self.adding = None;
        self.naming = Some(naming);
        cx.notify();
    }

    pub(crate) fn take_the_rows_held(&mut self, cx: &mut Context<Self>) -> Option<Held> {
        cx.notify();
        self.adding.take()
    }

    pub(crate) fn stop_naming(&mut self, cx: &mut Context<Self>) {
        self.naming = None;
        self.adding = None;
        cx.notify();
    }

    pub(crate) fn welcome_with(&mut self, tour: Entity<WelcomeTour>, cx: &mut Context<Self>) {
        self.welcome = Some(tour);
        cx.notify();
    }

    pub(crate) fn let_the_welcome_go(&mut self, cx: &mut Context<Self>) {
        self.welcome = None;
        cx.notify();
    }

    pub(crate) fn show_the_shortcuts(&mut self, shown: bool, cx: &mut Context<Self>) {
        if !shown {
            self.shortcuts_scroll.set_offset(point(px(0.0), px(0.0)));
        }

        self.shortcuts = shown;
        cx.notify();
    }

    pub(crate) fn turn_the_shortcuts_over(&mut self, cx: &mut Context<Self>) {
        self.show_the_shortcuts(!self.shortcuts, cx);
    }

    pub(crate) fn name_a_bookmark(&mut self, id: BookmarkId, cx: &mut Context<Self>) {
        self.naming_a_bookmark = Some(id);
        cx.notify();
    }

    pub(crate) fn stop_naming_a_bookmark(&mut self, cx: &mut Context<Self>) -> bool {
        let named = self.naming_a_bookmark.take().is_some();

        if named {
            cx.notify();
        }
        named
    }

    pub(crate) fn ask_to_replace(
        &mut self,
        playlist: PlaylistId,
        name: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(earlier) = self.replacing.as_mut() {
            earlier.stop_looking();
        }

        self.replacing = Some(ReplacingSheet::asking(playlist, name));
        cx.notify();
    }

    pub(crate) fn awaits_the_lossy_songs_of(&self, playlist: PlaylistId) -> bool {
        self.replacing
            .as_ref()
            .is_some_and(|sheet| sheet.playlist == playlist && sheet.rows.is_none())
    }

    pub(crate) fn the_lossy_songs_read(
        &mut self,
        read: resonate_library::Result<Vec<Replaceable>>,
        named: Option<String>,
        cx: &mut Context<Self>,
    ) {
        match read {
            Ok(rows) => {
                if let Some(sheet) = self.replacing.as_mut() {
                    sheet.arrived(rows);

                    if let Some(name) = named {
                        sheet.name = name;
                    }
                }
            }

            Err(error) => {
                tracing::warn!(%error, "the lossy songs of a playlist could not be read");
                self.replacing = None;
                toast::tell(
                    toast::could_not(words::root::read_that_playlist(), &error),
                    cx,
                );
            }
        }

        cx.notify();
    }

    pub(crate) fn keep_the_lossy_songs(&mut self, cx: &mut Context<Self>) {
        if let Some(mut sheet) = self.replacing.take() {
            sheet.stop_looking();
        }

        cx.notify();
    }

    pub(crate) fn take_the_ticked_songs(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Replaceable>> {
        let mut sheet = self.replacing.take()?;

        sheet.stop_looking();
        cx.notify();
        Some(sheet.ticked_rows())
    }

    pub(crate) fn tick_a_lossy_song(&mut self, track: TrackId, cx: &mut Context<Self>) {
        if let Some(sheet) = self.replacing.as_mut() {
            sheet.tick(track);
            cx.notify();
        }
    }

    pub(crate) fn tick_every_lossy_song(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = self.replacing.as_mut() {
            sheet.tick_all();
            cx.notify();
        }
    }

    pub(crate) fn look_for_lossless_copies(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = self.replacing.as_mut().filter(|sheet| sheet.is_looking()) {
            sheet.stop_looking();
            cx.notify();
            return;
        }

        let model = self.library.read(cx);
        let Some(providers) = model.providers_to_look_through(cx) else {
            return;
        };
        let catalog = model.catalog();
        let Some(sheet) = self.replacing.as_mut() else {
            return;
        };
        let rows = sheet.lookable_rows();

        if rows.is_empty() {
            return;
        }

        let stop = Arc::new(AtomicBool::new(false));

        sheet.begin_looking(Arc::clone(&stop), &rows);
        cx.notify();

        let (told, mut heard) = unbounded::<(TrackId, Looked)>();
        let stopped = Arc::clone(&stop);

        cx.spawn(async move |this, cx| {
            let looking = cx.background_executor().spawn(async move {
                let cancelled = || stopped.load(Ordering::Acquire);
                let tell = |track, looked| {
                    let _ = told.unbounded_send((track, looked));
                };
                catalog.look_for_replacements(
                    &providers,
                    &rows,
                    &LookingFor {
                        cancelled: &cancelled,
                        told: &tell,
                    },
                )
            });

            while let Ok(first) = heard.recv().await {
                let mut landed = vec![first];

                while let Ok(more) = heard.try_recv() {
                    landed.push(more);
                }

                let heard_by = this.update(cx, |this, cx| {
                    let Some(sheet) = this
                        .replacing
                        .as_mut()
                        .filter(|sheet| sheet.looks_with(&stop))
                    else {
                        return;
                    };

                    for (track, looked) in landed {
                        sheet.told(track, looked);
                    }

                    cx.notify();
                });

                if heard_by.is_err() {
                    return;
                }
            }

            let looked = looking.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = &looked {
                    tracing::warn!(%error, "the services could not be asked for lossless copies");
                    toast::tell(
                        toast::could_not(words::replacing::ask_the_services(), error),
                        cx,
                    );
                }

                if let Some(sheet) = this
                    .replacing
                    .as_mut()
                    .filter(|sheet| sheet.looks_with(&stop))
                {
                    sheet.done_looking();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
