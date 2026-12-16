use std::sync::Arc;

use gpui::{Context, Task};
use resonate_core::{Feel, TrackId};

use super::{FEELS_HELD, LibraryModel};
use crate::recent::Recent;

pub(super) struct Feeling {
    felt: Recent<TrackId, Option<Feel>>,
    asking: Option<TrackId>,
    _read: Task<()>,
}

impl Feeling {
    pub(super) fn new() -> Self {
        Self {
            felt: Recent::new(FEELS_HELD),
            asking: None,
            _read: Task::ready(()),
        }
    }

    pub(super) fn forget(&mut self) {
        self.felt.forget_where(|_| true);
        self.asking = None;
    }
}

impl LibraryModel {
    pub(crate) fn feel_of(&mut self, track: TrackId, cx: &mut Context<Self>) -> Option<Feel> {
        if let Some(felt) = self.feeling.felt.get(&track) {
            return *felt;
        }

        if self.feeling.asking == Some(track) {
            return None;
        }

        let library = Arc::clone(&self.library);
        let read = cx
            .background_executor()
            .spawn(async move { library.feel_of(track) });

        self.feeling.asking = Some(track);
        self.feeling._read = cx.spawn(async move |this, cx| {
            let felt = read.await.unwrap_or_else(|error| {
                tracing::debug!(%error, %track, "a study's tempo and key could not be read");
                None
            });
            let _ = this.update(cx, |this, cx| {
                let _ = this.feeling.felt.insert(track, felt);

                if this.feeling.asking == Some(track) {
                    this.feeling.asking = None;
                }

                cx.notify();
            });
        });
        None
    }
}
