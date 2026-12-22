use std::time::Duration;

use gpui::{AppContext as _, Context, GlobalContext as _, Window};
use resonate_core::{
    Calendar, CivilDate,
    wrapped::{reminder_due, year_to_remind_of},
};

use crate::{
    ResonateApp, Setting,
    models::Notice,
    toast::{self, Offer},
    views::root::RootView,
    words,
};

const REMINDED_AFTER: Duration = Duration::from_secs(5);

const A_QUIET_MOMENT_IS_AWAITED_IN_STEPS_OF: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moment {
    Busy,
    Quiet,
    AlreadyOpen,
}

impl RootView {
    pub(crate) fn remind_of_wrapped(
        &mut self,
        today: CivilDate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reminded = cx.global::<ResonateApp>().wrapped_reminded;

        if reminder_due(today, reminded).is_none() {
            return;
        }

        let library = self.library.read(cx).catalog();

        let reminding = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REMINDED_AFTER).await;

            let heard = cx
                .background_spawn(async move { library.years_heard(&Calendar::local()) })
                .await;
            let year = match heard {
                Ok(years) => year_to_remind_of(&years, today, reminded),

                Err(error) => {
                    tracing::warn!(%error, "the years heard could not be read for the reminder");
                    None
                }
            };
            let Some(year) = year else {
                return;
            };

            loop {
                let Ok(moment) =
                    this.update_in(cx, |this, window, cx| this.moment(year, window, cx))
                else {
                    return;
                };

                match moment {
                    Moment::Busy => {
                        cx.background_executor()
                            .timer(A_QUIET_MOMENT_IS_AWAITED_IN_STEPS_OF)
                            .await;
                    }

                    Moment::Quiet | Moment::AlreadyOpen => {
                        let told = this.update(cx, |this, cx| this.reminded_of(year, moment, cx));
                        let _ = told;

                        return;
                    }
                }
            }
        });

        self.social
            .update(cx, |social, _| social.reminding = Some(reminding));
    }

    fn moment(&self, year: i64, window: &Window, cx: &Context<Self>) -> Moment {
        let shown = self
            .social
            .read(cx)
            .wrapped
            .as_ref()
            .map(|deck| deck.review.year);

        if shown == Some(year) {
            return Moment::AlreadyOpen;
        }

        let busy = !window.is_window_active()
            || toast::is_showing(cx)
            || self.sheet_in_front(cx).is_some();

        if busy { Moment::Busy } else { Moment::Quiet }
    }

    fn reminded_of(&mut self, year: i64, moment: Moment, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|app, _| app.wrapped_reminded = Some(year));
        self.store(&Setting::WrappedReminded(year), cx);

        if moment == Moment::Quiet {
            toast::offer(
                Notice::Noted(words::wrapped_reminder::ready(year)),
                Offer::Wrapped { year },
                cx,
            );
        }

        cx.notify();
    }

    pub(crate) fn take_the_offer(&mut self, offer: Offer, cx: &mut Context<Self>) {
        toast::dismiss(cx);
        match offer {
            Offer::Wrapped { year } => self.open_wrapped_on(year, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::Arc,
        time::{Duration, SystemTime},
    };

    use gpui::{TestAppContext, TestBackgroundExecutorExt as _};
    use resonate_library::{Library, TrackQuery};

    use super::*;
    use crate::{
        SettingChange,
        driven::{Driven, Folder, recording_what_is_stored},
    };

    fn heard_this_year(folder: &Folder) -> Arc<Library> {
        folder.tone("Slow Water.wav", 1);

        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, folder);

        let track = library
            .tracks(&TrackQuery::default())
            .expect("the scanned tracks")
            .remove(0);
        let counted = library
            .track_played(&track.location, track.span, Duration::ZERO)
            .expect("the catalog counts the play")
            .expect("the catalog holds the row");

        library
            .listened(counted.listen, Duration::from_secs(90))
            .expect("the catalog keeps the time");

        library
    }

    fn this_december() -> CivilDate {
        let today = Calendar::local().date_at(SystemTime::now());

        CivilDate {
            month: 12,
            day: 6,
            ..today
        }
    }

    fn reminded(driven: &mut Driven, today: CivilDate) {
        driven.cx.update(|window, cx| {
            driven
                .root
                .update(cx, |root, cx| root.remind_of_wrapped(today, window, cx));
        });
    }

    fn past_the_reminder(driven: &mut Driven) {
        for _ in 0..3 {
            driven.cx.executor().advance_clock(REMINDED_AFTER);
            driven.settle();
        }
    }

    fn the_year_stored(stored: &[SettingChange]) -> Vec<i64> {
        stored
            .iter()
            .filter_map(|change| match change {
                SettingChange::Store(Setting::WrappedReminded(year)) => Some(*year),
                _ => None,
            })
            .collect()
    }

    #[gpui::test]
    fn the_year_is_offered_once_in_december_and_its_offer_opens_the_deck_on_it(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, heard_this_year(&folder), &folder);

        let stored = recording_what_is_stored(&mut driven);
        let december = this_december();
        let ready = words::wrapped_reminder::ready(december.year);

        reminded(&mut driven, december);
        driven.until_said(|said| said == ready);

        assert_eq!(
            driven.read(|_, cx| toast::offers(cx)),
            Some(Offer::Wrapped {
                year: december.year
            })
        );
        assert_eq!(the_year_stored(&stored.lock()), [december.year]);
        assert_eq!(
            driven.read(|_, cx| cx.global::<ResonateApp>().wrapped_reminded),
            Some(december.year)
        );

        driven.click("toast-offer");
        driven.until(|root, cx| root.social.read(cx).wrapped.is_some());

        assert_eq!(
            driven.read(|root, cx| {
                root.social
                    .read(cx)
                    .wrapped
                    .as_ref()
                    .map(|deck| deck.review.year)
            }),
            Some(december.year)
        );
        assert!(!driven.read(|_, cx| toast::is_showing(cx)));

        driven
            .root
            .update(&mut driven.cx, |root, cx| root.close_wrapped(cx));
        reminded(&mut driven, december);
        past_the_reminder(&mut driven);

        assert!(!driven.read(|_, cx| toast::is_showing(cx)));
        assert_eq!(the_year_stored(&stored.lock()), [december.year]);
    }

    #[gpui::test]
    fn a_year_once_reminded_is_not_offered_again(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, heard_this_year(&folder), &folder);

        let stored = recording_what_is_stored(&mut driven);
        let december = this_december();

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|app, _| {
                app.wrapped_reminded = Some(december.year);
            });
        });
        reminded(&mut driven, december);
        past_the_reminder(&mut driven);

        assert!(driven.read(|root, cx| root.social.read(cx).reminding.is_none()));
        assert!(!driven.read(|_, cx| toast::is_showing(cx)));
        assert!(the_year_stored(&stored.lock()).is_empty());
    }

    #[gpui::test]
    fn nothing_is_offered_outside_december(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, heard_this_year(&folder), &folder);

        let stored = recording_what_is_stored(&mut driven);
        let in_june = CivilDate {
            month: 6,
            ..this_december()
        };

        reminded(&mut driven, in_june);
        past_the_reminder(&mut driven);

        assert!(driven.read(|root, cx| root.social.read(cx).reminding.is_none()));
        assert!(!driven.read(|_, cx| toast::is_showing(cx)));
        assert!(the_year_stored(&stored.lock()).is_empty());
    }

    #[gpui::test]
    fn a_catalog_with_nothing_heard_this_year_is_left_quiet_in_december(cx: &mut TestAppContext) {
        let mut driven = Driven::open(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        );

        let stored = recording_what_is_stored(&mut driven);

        reminded(&mut driven, this_december());

        assert!(driven.read(|root, cx| root.social.read(cx).reminding.is_some()));

        past_the_reminder(&mut driven);

        assert!(!driven.read(|_, cx| toast::is_showing(cx)));
        assert!(the_year_stored(&stored.lock()).is_empty());
        assert_eq!(
            driven.read(|_, cx| cx.global::<ResonateApp>().wrapped_reminded),
            None
        );
    }
}
