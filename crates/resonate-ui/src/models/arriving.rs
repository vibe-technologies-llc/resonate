use std::{
    mem,
    time::{Duration, Instant},
};

use gpui::Context;
use resonate_core::{MediaLocation, ZoneId};
use resonate_library::{Arrived, Mbid};

use super::LibraryModel;
use crate::downloads::Fetcher;

const ARRIVALS_READ_EVERY: Duration = Duration::from_millis(25);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Streamed {
    Began {
        at: MediaLocation,
        zone: ZoneId,
    },
    Kept {
        from: MediaLocation,
        at: MediaLocation,
    },
    Stopped {
        from: MediaLocation,
        title: String,
        let_go: bool,
    },
}

impl LibraryModel {
    pub(super) fn hear_as_it_arrives(&self, recording: &Mbid, cx: &Context<Self>) {
        if self.fetched_by(cx) == Fetcher::AProvider {
            self.library.hear_as_it_arrives(recording);
        }
    }

    pub(super) fn watch_what_arrives(&mut self, cx: &mut Context<Self>) {
        self.running._arrivals = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(ARRIVALS_READ_EVERY).await;

                let awaited = this.update(cx, |this, cx| {
                    this.read_what_arrived(cx);
                    this.delivered.downloads.awaits_at(Instant::now())
                });

                if !matches!(awaited, Ok(true)) {
                    return;
                }
            }
        });
    }

    pub(super) fn read_what_arrived(&mut self, cx: &mut Context<Self>) {
        let arrived = self.library.take_what_arrived();

        if arrived.is_empty() {
            return;
        }

        for each in arrived {
            match each {
                Arrived::Began { recording, at } => {
                    if let Some(zone) = self.delivered.downloads.heard_arriving(&recording) {
                        self.streamed.push(Streamed::Began { at, zone });
                    }
                }

                Arrived::Kept { from, at } => self.streamed.push(Streamed::Kept { from, at }),
                Arrived::Stopped {
                    from,
                    title,
                    let_go,
                } => self.streamed.push(Streamed::Stopped {
                    from,
                    title,
                    let_go,
                }),
            }
        }

        cx.notify();
    }

    pub(crate) fn take_streamed(&mut self) -> Vec<Streamed> {
        mem::take(&mut self.streamed)
    }
}
