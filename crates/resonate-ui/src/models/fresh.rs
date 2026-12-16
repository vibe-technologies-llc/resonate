use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui::{App, Context, Task};
use resonate_library::{
    Library, Mbid, NewFrom, NewRelease, NewReleasesHandle, NewReleasesOptions, NewReleasesProgress,
    Reference,
};

use super::{LibraryModel, Notice, Wanted};
use crate::{ResonateApp, TellsOfNew, toast, words};

const LOOKED_FOR_FIRST_AFTER: Duration = Duration::from_secs(2 * 60);

const LOOKED_FOR_EVERY: Duration = Duration::from_secs(60 * 60);

const LOOK_POLLED_EVERY: Duration = Duration::from_secs(1);

pub(super) struct Fresh {
    pub(super) looking: Option<Arc<NewReleasesProgress>>,
    pub(super) _now_and_then: Task<()>,
    pub(super) _looking: Task<()>,
}

impl Fresh {
    pub(super) fn idle() -> Self {
        Self {
            looking: None,
            _now_and_then: Task::ready(()),
            _looking: Task::ready(()),
        }
    }
}

struct Look {
    library: Arc<Library>,
    reference: Arc<dyn Reference>,
    from: NewFrom,
    tell: TellsOfNew,
}

fn chosen(cx: &App) -> Option<NewFrom> {
    let online = &cx.try_global::<ResonateApp>()?.online;

    online
        .new_releases
        .then_some(match online.new_releases_favourites_only {
            true => NewFrom::Favourites,
            false => NewFrom::EveryArtist,
        })
}

impl LibraryModel {
    pub(super) fn look_for_new_releases_now_and_then(&mut self, cx: &mut Context<Self>) {
        self.fresh._now_and_then = cx.spawn(async move |this, cx| {
            let mut waiting = LOOKED_FOR_FIRST_AFTER;
            loop {
                cx.background_executor().timer(waiting).await;
                waiting = LOOKED_FOR_EVERY;

                if this
                    .update(cx, |this, cx| this.look_for_new_releases(cx))
                    .is_err()
                {
                    return;
                }
            }
        });
    }

    pub fn is_looking_for_new_releases(&self) -> bool {
        self.fresh.looking.is_some()
    }

    fn look(&self, cx: &App) -> Option<Look> {
        if !self.choices.online || self.for_the_pass.lookups.is_shut() {
            return None;
        }

        Some(Look {
            library: Arc::clone(&self.library),
            reference: self.for_the_pass.musicbrainz_itself.clone()?,
            from: chosen(cx)?,
            tell: Arc::clone(&self.for_the_pass.tell_of_new),
        })
    }

    pub fn look_for_new_releases(&mut self, cx: &mut Context<Self>) {
        if self.fresh.looking.is_some() {
            return;
        }

        let Some(look) = self.look(cx) else {
            return;
        };
        let handle = match look.library.look_for_new_releases(
            Arc::clone(&look.reference),
            NewReleasesOptions {
                from: look.from,
                asked_at: SystemTime::now(),
            },
        ) {
            Ok(handle) => handle,

            Err(error) => {
                tracing::error!(%error, "the look for new releases could not be started");
                return;
            }
        };

        self.fresh.looking = Some(Arc::clone(handle.progress()));
        self.fresh._looking = cx.spawn(async move |this, cx| {
            while !handle.is_finished() {
                cx.background_executor().timer(LOOK_POLLED_EVERY).await;

                if this.upgrade().is_none() {
                    handle.cancel();
                    return;
                }
            }

            let told = cx
                .background_executor()
                .spawn(async move { told_of_what_was_found(handle, &look) })
                .await;
            let _ = this.update(cx, |this, cx| this.took_in_the_new_releases(told, cx));
        });
    }

    pub(crate) fn stop_looking_for_new_releases(&mut self) {
        if let Some(looking) = &self.fresh.looking {
            looking.cancel();
        }
    }

    fn took_in_the_new_releases(&mut self, told: usize, cx: &mut Context<Self>) {
        self.fresh.looking = None;

        if told > 0 {
            toast::tell(Notice::Noted(words::models::new_releases_found(told)), cx);
            self.read(Wanted::Everything, cx);
        }

        cx.notify();
    }

    pub fn dismiss_new_release(&mut self, group: Mbid, cx: &mut Context<Self>) {
        let library = Arc::clone(&self.library);

        cx.spawn(async move |this, cx| {
            let dismissed = cx
                .background_executor()
                .spawn(async move { library.dismiss_new_release(&group) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = dismissed {
                    tracing::error!(%error, "a new release could not be dismissed");
                    toast::tell(
                        toast::could_not(words::models::dismiss_the_new_release(), &error),
                        cx,
                    );
                }

                this.read(Wanted::Everything, cx);
            });
        })
        .detach();
    }

    pub(crate) const fn take_the_new_releases(&mut self) -> Option<Arc<[NewRelease]>> {
        self.landed.fresh.take()
    }
}

fn told_of_what_was_found(handle: NewReleasesHandle, look: &Look) -> usize {
    match handle.join() {
        Ok(summary) => tracing::info!(
            due = summary.stats.due,
            asked = summary.stats.asked,
            found = summary.stats.found,
            stopped_by = ?summary.stopped_by,
            "looked for new releases"
        ),
        Err(error) => tracing::warn!(%error, "the look for new releases fell short"),
    }

    let untold = match look.library.new_releases_untold() {
        Ok(untold) => untold,

        Err(error) => {
            tracing::error!(%error, "the new releases found could not be read");
            return 0;
        }
    };

    if untold.is_empty() {
        return 0;
    }

    (look.tell)(&untold);

    let groups: Vec<Mbid> = untold.iter().map(|release| release.group.clone()).collect();

    if let Err(error) = look.library.tell_of_new_releases(&groups) {
        tracing::error!(%error, "the new releases told could not be marked");
    }
    untold.len()
}
