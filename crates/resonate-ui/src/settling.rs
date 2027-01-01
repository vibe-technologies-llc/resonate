#[cfg(not(any(test, feature = "lab")))]
use std::time::Instant;

#[cfg(any(test, feature = "lab"))]
mod active {
    use std::{
        cell::RefCell,
        mem,
        time::{Duration, Instant},
    };

    use futures_channel::oneshot;
    use gpui::{App, AsyncApp, Task, WindowHandle};

    use crate::{
        Look, Pane, RootView, drawing::Drawer, lyrics::Asked, toast, views::transport::sounds,
    };

    const QUIET_FRAMES: usize = 3;
    const POLL_WAIT: Duration = Duration::from_millis(16);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Unsettled {
        Catalog,
        Player,
        Covers,
        Lyrics,
        Layout,
        Motion,
        Scrollbar,
    }

    impl Unsettled {
        pub const ALL: [Self; 7] = [
            Self::Catalog,
            Self::Player,
            Self::Covers,
            Self::Lyrics,
            Self::Layout,
            Self::Motion,
            Self::Scrollbar,
        ];

        pub const fn as_str(self) -> &'static str {
            match self {
                Self::Catalog => "catalog",
                Self::Player => "player",
                Self::Covers => "covers",
                Self::Lyrics => "lyrics",
                Self::Layout => "layout",
                Self::Motion => "motion",
                Self::Scrollbar => "scrollbar",
            }
        }

        pub fn parse(text: &str) -> Option<Self> {
            match text {
                "catalog" => Some(Self::Catalog),
                "player" => Some(Self::Player),
                "covers" => Some(Self::Covers),
                "lyrics" => Some(Self::Lyrics),
                "layout" => Some(Self::Layout),
                "motion" => Some(Self::Motion),
                "scrollbar" => Some(Self::Scrollbar),
                _ => None,
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Settled {
        Ready,
        TimedOut(Unsettled),
    }

    #[derive(Default)]
    struct FrameActivity {
        picture_pending: bool,
        layout_measuring: bool,
        motion_running: bool,
        scrollbar_fading: bool,
        scrollbar_until: Option<Instant>,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(super) struct SeenInFrame {
        picture_pending: bool,
        layout_measuring: bool,
        motion_running: bool,
        scrollbar_fading: bool,
    }

    thread_local! {
        static ACTIVITY: RefCell<FrameActivity> = const { RefCell::new(FrameActivity {
            picture_pending: false,
            layout_measuring: false,
            motion_running: false,
            scrollbar_fading: false,
            scrollbar_until: None,
        }) };
    }

    pub(crate) fn picture_pending() {
        ACTIVITY.with_borrow_mut(|activity| activity.picture_pending = true);
    }

    pub(crate) fn layout_measuring() {
        ACTIVITY.with_borrow_mut(|activity| activity.layout_measuring = true);
    }

    pub(crate) fn motion_running() {
        ACTIVITY.with_borrow_mut(|activity| activity.motion_running = true);
    }

    pub(crate) fn scrollbar_fading() {
        ACTIVITY.with_borrow_mut(|activity| activity.scrollbar_fading = true);
    }

    pub(crate) fn scrollbar_lingering_until(until: Instant) {
        ACTIVITY.with_borrow_mut(|activity| {
            activity.scrollbar_until = Some(match activity.scrollbar_until {
                Some(held) => held.max(until),
                None => until,
            });
        });
    }

    pub(crate) fn tracked<F: Fn(f32) -> f32 + 'static>(easing: F) -> impl Fn(f32) -> f32 + 'static {
        move |delta| {
            if delta < 1.0 {
                motion_running();
            }
            easing(delta)
        }
    }

    pub(crate) fn tracked_repeating<F: Fn(f32) -> f32 + 'static>(
        easing: F,
    ) -> impl Fn(f32) -> f32 + 'static {
        move |delta| {
            if delta > 0.0 {
                motion_running();
            }
            easing(delta)
        }
    }

    pub(crate) fn reset() {
        ACTIVITY.with_borrow_mut(|activity| *activity = FrameActivity::default());
    }

    fn clear_frame() {
        ACTIVITY.with_borrow_mut(|activity| {
            activity.picture_pending = false;
            activity.layout_measuring = false;
            activity.motion_running = false;
            activity.scrollbar_fading = false;
        });
    }

    pub(super) fn take_frame(now: Instant) -> SeenInFrame {
        ACTIVITY.with_borrow_mut(|activity| {
            let lingering = activity.scrollbar_until.is_some_and(|until| now < until);

            if !lingering {
                activity.scrollbar_until = None;
            }
            SeenInFrame {
                picture_pending: mem::take(&mut activity.picture_pending),
                layout_measuring: mem::take(&mut activity.layout_measuring),
                motion_running: mem::take(&mut activity.motion_running),
                scrollbar_fading: mem::take(&mut activity.scrollbar_fading) || lingering,
            }
        })
    }

    pub(super) fn unsettled_in(
        root: &RootView,
        cx: &App,
        now: Instant,
        seen: SeenInFrame,
    ) -> Option<Unsettled> {
        if root.library.read(cx).is_reading_catalog() || root.server.read(cx).is_reading_a_page() {
            return Some(Unsettled::Catalog);
        }

        if root.player.read(cx).is_catching_up() {
            return Some(Unsettled::Player);
        }

        let listening = root.listening_view.read(cx);
        let drawer_busy = cx
            .try_global::<Drawer>()
            .is_some_and(|drawer| !drawer.is_idle());

        if seen.picture_pending
            || drawer_busy
            || root.library.read(cx).is_decoding_pictures()
            || root.player.read(cx).is_decoding_pictures()
            || root.server.read(cx).is_fetching_covers()
            || listening.is_sampling()
            || root.browsing.read(cx).sleeves.is_drawing()
            || root.now_playing.read(cx).tint.is_sampling()
        {
            return Some(Unsettled::Covers);
        }

        let lyrics_shown = root.pane == Pane::Lyrics || listening.is_open();

        if lyrics_shown {
            let player = root.player.read(cx);
            let asked = Asked::of(player.state(), player.digest().as_deref());
            let lyrics = root.lyrics.read(cx);

            if lyrics.asks_again(asked)
                || matches!(lyrics.look(), Look::Searching)
                || lyrics.is_reading_ahead()
            {
                return Some(Unsettled::Lyrics);
            }

            if matches!(lyrics.look(), Look::Found(_)) && !lyrics.is_placed() {
                return Some(Unsettled::Layout);
            }
        }

        if seen.layout_measuring {
            return Some(Unsettled::Layout);
        }

        let lyrics_moving = lyrics_shown && {
            let lyrics = root.lyrics.read(cx);

            matches!(lyrics.look(), Look::Found(_)) && lyrics.is_moving(now)
        };
        let listening_moving =
            listening.is_open() && (!cx.reduce_motion() || listening.is_handing_over());
        let visualiser_moving =
            root.pane == Pane::Visualiser && sounds(root.player.read(cx).state().playback);

        if seen.motion_running
            || root.now_playing.read(cx).is_handing_over()
            || toast::is_leaving(cx)
            || lyrics_moving
            || listening_moving
            || visualiser_moving
        {
            return Some(Unsettled::Motion);
        }

        if seen.scrollbar_fading {
            return Some(Unsettled::Scrollbar);
        }
        None
    }

    fn needs_refresh(reason: Unsettled, seen: SeenInFrame, root: &RootView, cx: &App) -> bool {
        match reason {
            Unsettled::Covers => {
                seen.picture_pending
                    && cx.try_global::<Drawer>().is_none_or(Drawer::is_idle)
                    && !root.library.read(cx).is_decoding_pictures()
                    && !root.player.read(cx).is_decoding_pictures()
            }

            Unsettled::Lyrics => {
                let player = root.player.read(cx);
                let asked = Asked::of(player.state(), player.digest().as_deref());

                root.lyrics.read(cx).asks_again(asked)
            }

            Unsettled::Motion => !seen.motion_running,

            Unsettled::Catalog | Unsettled::Player | Unsettled::Layout | Unsettled::Scrollbar => {
                false
            }
        }
    }

    pub fn wait_until_settled(
        handle: WindowHandle<RootView>,
        within: Duration,
        cx: &mut App,
    ) -> Task<Option<Settled>> {
        reset();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let began = Instant::now();
            let mut quiet = 0usize;
            let mut refresh = true;

            loop {
                let (frame_done, waited) = oneshot::channel::<SeenInFrame>();
                let armed = handle.update(cx, |_, window, _| {
                    if refresh {
                        window.refresh();
                    }

                    window.on_next_frame(move |window, _| {
                        clear_frame();
                        window.on_next_frame(move |_, _| {
                            let _ = frame_done.send(take_frame(Instant::now()));
                        });
                    });
                });

                refresh = false;

                if armed.is_err() {
                    return None;
                }

                let Ok(seen) = waited.await else {
                    return None;
                };
                let now = Instant::now();

                let Ok((why, wake)) = handle.update(cx, |root, _, cx| {
                    let why = unsettled_in(root, cx, now, seen);
                    let wake = why.is_some_and(|reason| needs_refresh(reason, seen, root, cx));

                    (why, wake)
                }) else {
                    return None;
                };

                match why {
                    None => {
                        quiet += 1;

                        if quiet == 1 {
                            refresh = true;
                        }

                        if quiet >= QUIET_FRAMES {
                            return Some(Settled::Ready);
                        }
                    }

                    Some(reason) => {
                        quiet = 0;

                        if began.elapsed() >= within {
                            return Some(Settled::TimedOut(reason));
                        }

                        refresh = wake;

                        if !wake {
                            cx.background_executor().timer(POLL_WAIT).await;
                        }
                    }
                }
            }
        })
    }
}

#[cfg(any(test, feature = "lab"))]
pub use self::active::{Settled, Unsettled, wait_until_settled};
#[cfg(any(test, feature = "lab"))]
pub(crate) use self::active::{
    layout_measuring, motion_running, picture_pending, scrollbar_fading, scrollbar_lingering_until,
    tracked, tracked_repeating,
};

#[cfg(not(any(test, feature = "lab")))]
#[inline(always)]
pub(crate) fn picture_pending() {}

#[cfg(not(any(test, feature = "lab")))]
#[inline(always)]
pub(crate) fn layout_measuring() {}

#[cfg(not(any(test, feature = "lab")))]
#[inline(always)]
pub(crate) fn motion_running() {}

#[cfg(not(any(test, feature = "lab")))]
#[inline(always)]
pub(crate) fn scrollbar_fading() {}

#[cfg(not(any(test, feature = "lab")))]
#[inline(always)]
pub(crate) fn scrollbar_lingering_until(_: Instant) {}

#[cfg(not(any(test, feature = "lab")))]
#[inline(always)]
pub(crate) fn tracked<F>(easing: F) -> F {
    easing
}

#[cfg(not(any(test, feature = "lab")))]
#[inline(always)]
pub(crate) fn tracked_repeating<F>(easing: F) -> F {
    easing
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        rc::Rc,
        thread,
        time::{Duration, Instant},
    };

    use crossbeam_channel::bounded;
    use gpui::{AsyncApp, TestAppContext, WindowContext as _};
    use resonate_engine::Command;
    use resonate_lab::SceneName;

    use super::{
        Unsettled,
        active::{reset, scrollbar_lingering_until, take_frame, unsettled_in},
    };
    use crate::{Pane, drawing::Drawer, driven::Driven, motion};

    fn check(driven: &mut Driven) -> Option<Unsettled> {
        let now = Instant::now();
        let seen = take_frame(now);

        driven.read(|root, cx| unsettled_in(root, cx, now, seen))
    }

    fn redraw(driven: &mut Driven) {
        driven.cx.update(|window, _| window.refresh());
        driven.cx.run_until_parked_with_frame();
    }

    fn settle_for(driven: &mut Driven, span: Duration) {
        thread::sleep(span);
        driven.cx.advance_clock(span);
        driven.cx.run_until_parked();

        let _ = driven
            .cx
            .update(|window, cx| window.run_next_frame_callbacks(cx));

        driven.cx.run_until_parked_with_frame();
        redraw(driven);
    }

    fn until_settled(driven: &mut Driven) {
        let step = Duration::from_millis(40);
        let began = Instant::now();

        loop {
            let why = check(driven);

            if why.is_none() {
                redraw(driven);

                if check(driven).is_none() {
                    return;
                }
            }

            assert!(
                began.elapsed() < Duration::from_secs(10),
                "the staged window never settled: {why:?}"
            );

            settle_for(driven, step);
        }
    }

    #[test]
    fn every_unsettled_reason_round_trips_through_its_spelling() {
        for reason in Unsettled::ALL {
            assert_eq!(Unsettled::parse(reason.as_str()), Some(reason));
        }

        assert_eq!(Unsettled::parse("unknown"), None);
    }

    #[gpui::test]
    fn a_window_is_unsettled_while_a_cover_decodes_and_ready_once_it_finishes(
        cx: &mut TestAppContext,
    ) {
        reset();

        let (mut driven, _) = Driven::staged(cx, SceneName::LongTitles);

        until_settled(&mut driven);

        let (release, wait) = bounded::<()>(0);
        let drawing = driven.cx.update(|_, cx| {
            cx.global::<Drawer>().draw(move || {
                let _ = wait.recv();
            })
        });

        assert_eq!(check(&mut driven), Some(Unsettled::Covers));

        drop(release);
        drop(drawing);
        driven.until(|_, cx| cx.global::<Drawer>().is_idle());
        redraw(&mut driven);

        assert_eq!(check(&mut driven), None);
    }

    #[gpui::test]
    fn wait_until_settled_reports_timeout_when_a_drawer_job_never_finishes(
        cx: &mut TestAppContext,
    ) {
        reset();

        let (mut driven, _) = Driven::staged(cx, SceneName::Empty);

        until_settled(&mut driven);

        let (release, wait) = bounded::<()>(0);
        let _drawing = driven.cx.update(|_, cx| {
            cx.global::<Drawer>().draw(move || {
                let _ = wait.recv();
            })
        });
        let handle = driven.cx.window_handle().downcast().expect("a root window");
        let settled = Rc::new(Cell::new(None));
        let recorded = Rc::clone(&settled);

        driven.cx.update(|_, cx| {
            let waiting = super::wait_until_settled(handle, Duration::ZERO, cx);

            cx.spawn(async move |_: &mut AsyncApp| {
                recorded.set(waiting.await);
            })
            .detach();
        });

        for _ in 0..4 {
            let _ = driven
                .cx
                .update(|window, cx| window.run_next_frame_callbacks(cx));

            driven.cx.run_until_parked();
        }

        drop(release);

        assert_eq!(
            settled.get(),
            Some(super::Settled::TimedOut(Unsettled::Covers))
        );
    }

    #[gpui::test]
    fn a_window_is_unsettled_while_motion_or_a_handover_runs_and_ready_after(
        cx: &mut TestAppContext,
    ) {
        reset();

        let (mut driven, _) = Driven::staged(cx, SceneName::LongTitles);

        until_settled(&mut driven);

        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.choose_pane(Pane::Queue, cx)));
        driven.cx.run_until_parked_with_frame();

        let _ = take_frame(Instant::now());

        redraw(&mut driven);

        assert_eq!(check(&mut driven), Some(Unsettled::Motion));

        settle_for(
            &mut driven,
            motion::ARRIVES_OVER + Duration::from_millis(40),
        );

        assert_eq!(check(&mut driven), None);

        driven.cx.update(|_, cx| {
            root.read(cx).player.read(cx).send(Command::Next);
        });
        driven.until(|root, cx| root.now_playing.read(cx).is_handing_over());

        let while_handing_over = check(&mut driven);

        assert!(
            matches!(
                while_handing_over,
                Some(Unsettled::Player | Unsettled::Motion)
            ),
            "the window read as {while_handing_over:?} while a song handed over"
        );

        until_settled(&mut driven);

        assert_eq!(check(&mut driven), None);
    }

    #[gpui::test]
    fn a_window_is_unsettled_while_a_scrollbar_fades_and_ready_after(cx: &mut TestAppContext) {
        reset();

        let (mut driven, _) = Driven::staged(cx, SceneName::Empty);

        until_settled(&mut driven);

        let until = Instant::now() + Duration::from_millis(60);

        scrollbar_lingering_until(until);

        assert_eq!(check(&mut driven), Some(Unsettled::Scrollbar));

        thread::sleep(Duration::from_millis(80));
        redraw(&mut driven);

        assert_eq!(check(&mut driven), None);
    }
}
