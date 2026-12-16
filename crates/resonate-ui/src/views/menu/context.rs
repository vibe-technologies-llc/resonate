use std::{rc::Rc, sync::Arc, time::Duration};

use gpui::{Context, ElementId, Entity, EventEmitter, FocusHandle, Pixels, Point, Task};
use resonate_core::{PlaylistId, TrackId};

use super::{Awaited, Menu, MenuRead, Offers};
use crate::{
    LibraryModel, ResonateApp,
    serial::Serial,
    views::{looping::Marks, playlists::PlaylistSynced},
};

const STAYS_OPEN_FOR_THE_POINTER_CROSSING: Duration = Duration::from_millis(250);

pub(crate) struct HeldBack {
    pub(super) offers: Rc<Offers>,
    pub(super) at: Point<Pixels>,
    pub(super) owner: Option<ElementId>,
    pub(super) steps: isize,
    pub(super) pressed: Serial,
}

pub(crate) struct ReadForAMenu(pub(crate) HeldBack);

pub(crate) struct ContextMenu {
    opened: Option<Menu>,
    focus: FocusHandle,
    beneath_closes: Task<()>,
    synced_read: Option<(PlaylistId, PlaylistSynced)>,
    marks_read: Option<(TrackId, Arc<Marks>)>,
    library: Entity<LibraryModel>,
}

impl EventEmitter<ReadForAMenu> for ContextMenu {}

impl ContextMenu {
    pub(crate) fn new(library: Entity<LibraryModel>, cx: &mut Context<Self>) -> Self {
        Self {
            opened: None,
            focus: cx.focus_handle(),
            beneath_closes: Task::ready(()),
            synced_read: None,
            marks_read: None,
            library,
        }
    }

    pub(crate) const fn opened(&self) -> Option<&Menu> {
        self.opened.as_ref()
    }

    pub(crate) const fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    pub(crate) const fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub(crate) fn synced_of(&self, playlist: PlaylistId) -> Option<PlaylistSynced> {
        self.synced_read
            .as_ref()
            .filter(|(read, _)| *read == playlist)
            .map(|(_, synced)| synced.clone())
    }

    pub(crate) fn marks_of(&self, track: TrackId) -> Option<Arc<Marks>> {
        self.marks_read
            .as_ref()
            .filter(|(held, _)| *held == track)
            .map(|(_, marks)| Arc::clone(marks))
    }

    pub(super) fn open(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.opened = Some(menu);
        cx.notify();
    }

    pub(super) fn close(&mut self, cx: &mut Context<Self>) -> bool {
        let opened = self.opened.take().is_some();

        if opened {
            self.beneath_closes = Task::ready(());
            cx.notify();
        }
        opened
    }

    pub(super) fn put_away(&mut self, cx: &mut Context<Self>) {
        if self.opened.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn remade(&mut self, remake: impl FnOnce(Menu) -> Menu) {
        self.opened = self.opened.take().map(remake);
    }

    pub(super) fn steps(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.opened.as_mut() else {
            return false;
        };

        menu.steps(step);
        cx.notify();
        true
    }

    pub(super) fn steps_in(&mut self, cx: &mut Context<Self>) -> bool {
        let stepped_in = self.opened.as_mut().is_some_and(Menu::steps_in);

        if stepped_in {
            cx.notify();
        }
        stepped_in
    }

    pub(super) fn steps_out(&mut self, cx: &mut Context<Self>) -> bool {
        let stepped_out = self.opened.as_mut().is_some_and(Menu::steps_out);

        if stepped_out {
            cx.notify();
        }
        stepped_out
    }

    pub(super) fn opens_beneath(&mut self, at: usize, cx: &mut Context<Self>) {
        self.beneath_closes = Task::ready(());

        if self
            .opened
            .as_mut()
            .is_some_and(|menu| menu.opens_beneath(at))
        {
            cx.notify();
        }
    }

    pub(super) fn keeps_what_is_beneath(&mut self) {
        self.beneath_closes = Task::ready(());
    }

    pub(super) fn closes_beneath(&mut self, cx: &mut Context<Self>) {
        if self
            .opened
            .as_ref()
            .is_none_or(|menu| menu.beneath.is_none())
        {
            return;
        }

        self.beneath_closes = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(STAYS_OPEN_FOR_THE_POINTER_CROSSING)
                .await;

            let closed = this.update(cx, |this, cx| {
                if let Some(menu) = this.opened.as_mut() {
                    menu.beneath = None;
                    cx.notify();
                }
            });
            let _ = closed;
        });
    }

    pub(super) fn forget_what_was_read(&mut self, cx: &mut Context<Self>) {
        self.library
            .update(cx, |library, _| library.forget_the_copies());
        self.synced_read = None;
        self.marks_read = None;
    }

    pub(super) fn read_before_opening(
        &mut self,
        awaited: Awaited,
        opening: HeldBack,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.read(cx).catalog();
        let syncing = cx.global::<ResonateApp>().syncing.clone();

        let reading = cx
            .background_executor()
            .spawn(async move { awaited.read(&library, syncing.as_deref()) });

        cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.keep(read, cx);
                cx.emit(ReadForAMenu(opening));
            });
        })
        .detach();
    }

    fn keep(&mut self, read: MenuRead, cx: &mut Context<Self>) {
        match read {
            MenuRead::Copies(track, copies) => self
                .library
                .update(cx, |library, _| library.keep_the_copies(track, copies)),
            MenuRead::Variants(track, variants) => self.library.update(cx, |library, _| {
                library.keep_the_variants(track, variants.map(|variants| *variants));
            }),
            MenuRead::Synced(playlist, synced) => self.synced_read = Some((playlist, synced)),
            MenuRead::Marks(track, marks) => self.marks_read = Some((track, marks)),
        }
    }
}
