use std::{
    env, fs,
    num::NonZeroUsize,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::Receiver;
use gpui::{
    Bounds, Entity, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent, ScrollHandle,
    ScrollSource, TestAppContext, TestBackgroundExecutorExt as _, TouchPhase, VisualTestContext,
    point, px, size,
};
use resonate_core::{
    Appearance, DesktopLook, Frames, Gate, Ground, MediaLocation, Metering, QueueStamp, Resumable,
    Resumption, TextSize, Theme, TrackId, ZoneId,
};
use resonate_engine::{Command, Player, SinkId, SinkInfo, Sources};
use resonate_eq::Corrected;
use resonate_lab::SceneName;
use resonate_library::{Fingerprinters, Library, Playing, Reference, ScanOptions};
use resonate_listen::Listening;
use resonate_lyrics::Lyricists;
use resonate_providers::Providers;

use crate::{
    Ephemeral, Online, Places, ResonateApp, RootView, SettingsCategory, Staged, app,
    drawing::Drawer,
    settings::{Registering, Supplying},
    staged::{self, Output, Parts, nobody_provides, player_over, zones_over},
    theme,
};

mod containers;
mod reach;

pub(crate) const WIDE: f32 = 1_400.0;
pub(crate) const TALL: f32 = 1_600.0;
const FRAME: Duration = Duration::from_millis(16);
const PATIENCE: Duration = Duration::from_secs(10);
const A_NOTICE_IS_WAITED_ON_IN_STEPS_OF: Duration = Duration::from_millis(500);
const HINT_SHOWN_BY: Duration = Duration::from_secs(2);
const VOLUME_SETTLED_BY: Duration = Duration::from_secs(1);
const WINDOW_SIZE_SETTLED_BY: Duration = Duration::from_secs(1);
const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const TESTS_LISTEN_AS: &str = "resonate-tests";

pub(crate) struct Reaching {
    pub(crate) reference: Arc<dyn Reference>,
    pub(crate) register: Registering,
}

pub(crate) struct Folder {
    root: PathBuf,
}

impl Folder {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let root = env::temp_dir().join(format!(
            "resonate-driven-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&root).expect("a writable temporary folder");
        Self { root }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.root
    }

    pub(crate) fn tone(&self, name: &str, seconds: u32) -> PathBuf {
        self.tagged(name, seconds, &[])
    }

    pub(crate) fn encoded_titled(
        &self,
        name: &str,
        codec: &[&str],
        title: &str,
    ) -> Option<PathBuf> {
        let source = Self::new();
        let tone = source.tone("tone.wav", 2);
        let target = self.root.join(name);

        let made = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-i"])
            .arg(&tone)
            .args(codec)
            .args(["-metadata", &format!("title={title}")])
            .args([
                "-metadata",
                "artist=Example Band",
                "-metadata",
                "album=Low Tide",
            ])
            .arg(&target)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();

        if !made.is_ok_and(|status| status.success()) || !target.exists() {
            eprintln!("skipped: ffmpeg would not encode {name}");
            return None;
        }
        Some(target)
    }

    pub(crate) fn tagged(&self, name: &str, seconds: u32, tags: &[(&[u8; 4], &str)]) -> PathBuf {
        let frames = RATE * seconds;
        let block = u32::from(CHANNELS) * 2;
        let mut bytes = Vec::new();

        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + frames * block).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&CHANNELS.to_le_bytes());
        bytes.extend_from_slice(&RATE.to_le_bytes());
        bytes.extend_from_slice(&(RATE * block).to_le_bytes());
        bytes.extend_from_slice(&(block as u16).to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(frames * block).to_le_bytes());

        for frame in 0..frames {
            let level = ((frame % 100) as i16 - 50) * 200;

            for _ in 0..CHANNELS {
                bytes.extend_from_slice(&level.to_le_bytes());
            }
        }

        if !tags.is_empty() {
            let mut listed = b"INFO".to_vec();

            for (id, text) in tags {
                let mut value = text.as_bytes().to_vec();

                value.push(0);

                if value.len() % 2 == 1 {
                    value.push(0);
                }

                listed.extend_from_slice(*id);
                listed.extend_from_slice(&(value.len() as u32).to_le_bytes());
                listed.extend_from_slice(&value);
            }

            bytes.extend_from_slice(b"LIST");
            bytes.extend_from_slice(&(listed.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&listed);

            let riff = (bytes.len() - 8) as u32;

            bytes[4..8].copy_from_slice(&riff.to_le_bytes());
        }

        let path = self.root.join(name);

        fs::write(&path, bytes).expect("a writable temporary file");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub(crate) fn unplugged_player() -> Arc<Player> {
    player_over(&Output::Refusing(Vec::new()), Arc::new(Sources::local()))
}

pub(crate) struct Driven {
    pub(crate) root: Entity<RootView>,
    pub(crate) cx: VisualTestContext,
    pub(crate) metering: Metering,
    worn_by: Wearers,
}

struct Wearers {
    _alongside: Option<theme::Alongside>,
    _alone: Option<theme::Alone>,
}

impl Wearers {
    fn alongside() -> Self {
        Self {
            _alongside: Some(theme::alongside()),
            _alone: None,
        }
    }

    fn alone() -> Self {
        Self {
            _alongside: None,
            _alone: Some(theme::alone()),
        }
    }
}

impl Drop for Driven {
    fn drop(&mut self) {
        if thread::panicking() {
            return;
        }

        self.cx.update(|window, _| window.remove_window());
        self.cx.run_until_parked_with_frame();
    }
}

impl Driven {
    pub(crate) fn open(cx: &mut TestAppContext, library: Arc<Library>) -> Self {
        Self::opened_in(cx, library, &Folder::new())
    }

    pub(crate) fn opened_in(
        cx: &mut TestAppContext,
        library: Arc<Library>,
        folder: &Folder,
    ) -> Self {
        Self::corrected_by(cx, library, folder, Corrected::uncorrected())
    }

    pub(crate) fn serving(
        cx: &mut TestAppContext,
        services: Vec<Arc<dyn crate::Serves>>,
        online: crate::Online,
    ) -> Self {
        let mut driven = Self::open(
            cx,
            Arc::new(Library::open_in_memory().expect("a catalog in memory")),
        );

        driven.cx.update(|_, cx| {
            gpui::GlobalContext::update_global::<ResonateApp, _>(cx, |app, _| {
                app.serving = crate::Serving::new(move |online| {
                    if online.enabled {
                        services.clone()
                    } else {
                        Vec::new()
                    }
                });
                app.online = online;
            });
        });
        driven.settle();
        driven
    }

    pub(crate) fn corrected_by(
        cx: &mut TestAppContext,
        library: Arc<Library>,
        folder: &Folder,
        corrections: Corrected,
    ) -> Self {
        Self::built(
            cx,
            library,
            folder,
            corrections,
            None,
            None,
            Lyricists::unsourced(),
        )
    }

    pub(crate) fn reaching(
        cx: &mut TestAppContext,
        library: Arc<Library>,
        folder: &Folder,
        reaching: Reaching,
    ) -> Self {
        Self::built(
            cx,
            library,
            folder,
            Corrected::uncorrected(),
            Some(reaching),
            None,
            Lyricists::unsourced(),
        )
    }

    pub(crate) fn singing(cx: &mut TestAppContext, library: Arc<Library>, folder: &Folder) -> Self {
        Self::built(
            cx,
            library,
            folder,
            Corrected::uncorrected(),
            None,
            None,
            Lyricists::local(),
        )
    }

    pub(crate) fn recognising(
        cx: &mut TestAppContext,
        library: Arc<Library>,
        folder: &Folder,
        fingerprinters: Fingerprinters,
    ) -> Self {
        Self::built(
            cx,
            library,
            folder,
            Corrected::uncorrected(),
            None,
            Some(Arc::new(fingerprinters)),
            Lyricists::unsourced(),
        )
    }

    pub(crate) fn hearing(
        cx: &mut TestAppContext,
        library: Arc<Library>,
        sinks: Vec<SinkInfo>,
    ) -> Self {
        Self::built_over(
            cx,
            library,
            &Folder::new(),
            Corrected::uncorrected(),
            (None, nobody_provides()),
            None,
            Lyricists::unsourced(),
            sinks,
        )
    }

    pub(crate) fn provided_by(
        cx: &mut TestAppContext,
        library: Arc<Library>,
        folder: &Folder,
        register: Registering,
    ) -> Self {
        Self::built_over(
            cx,
            library,
            folder,
            Corrected::uncorrected(),
            (None, register),
            None,
            Lyricists::unsourced(),
            Vec::new(),
        )
    }

    fn built(
        cx: &mut TestAppContext,
        library: Arc<Library>,
        folder: &Folder,
        corrections: Corrected,
        reaching: Option<Reaching>,
        recognising: Option<Arc<Fingerprinters>>,
        lyricists: Lyricists,
    ) -> Self {
        Self::built_over(
            cx,
            library,
            folder,
            corrections,
            match reaching {
                Some(Reaching {
                    reference,
                    register,
                }) => (Some(reference), register),
                None => (None, nobody_provides()),
            },
            recognising,
            lyricists,
            Vec::new(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn built_over(
        cx: &mut TestAppContext,
        library: Arc<Library>,
        folder: &Folder,
        corrections: Corrected,
        (reference, register): (Option<Arc<dyn Reference>>, Registering),
        recognising: Option<Arc<Fingerprinters>>,
        lyricists: Lyricists,
        sinks: Vec<SinkInfo>,
    ) -> Self {
        cx.background_executor().allow_parking();

        let online = Online {
            enabled: reference.is_some() || recognising.is_some(),
            ..Online::default()
        };
        let fingerprinters = recognising.unwrap_or_else(|| Arc::new(Fingerprinters::none()));
        let worn_by = Wearers::alongside();

        theme::wear(Appearance::default());

        let metering = Metering::new();
        let lookups = Gate::new(metering.clone(), true);

        cx.update(|cx| {
            cx.set_global(Drawer::new());
            cx.set_global(staged::app_over(Parts {
                zones: zones_over(Output::Refusing(sinks), Arc::new(library.sources())),
                library,
                lyricists,
                corrections,
                online,
                reference,
                register,
                fingerprinters,
                lookups,
                places: Places {
                    config: folder.path().join("config.toml"),
                    library: folder.path().join("library.db"),
                    equaliser: folder.path().join("equaliser"),
                },
                together: None,
                language: resonate_words::LanguageChoice::default(),
                listener: TESTS_LISTEN_AS,
            }));
            cx.bind_keys(app::bindings(cx.platform_info().os));
        });

        let (root, mut cx) = cx.add_window_view(RootView::new);

        cx.update(|window, _| window.activate_window());
        cx.simulate_resize(size(px(WIDE), px(TALL)));
        begins_on_the_tracks(&root, &mut cx);
        cx.run_until_parked_with_frame();
        Self {
            root,
            cx,
            metering,
            worn_by,
        }
    }

    pub(crate) fn staged(cx: &mut TestAppContext, name: SceneName) -> (Self, Staged) {
        cx.background_executor().allow_parking();

        let worn_by = Wearers::alongside();

        theme::wear(Appearance::default());

        let staged = cx
            .update(|cx| crate::stage(name, cx))
            .unwrap_or_else(|error| panic!("the {name} scene was not staged: {error}"));
        let (root, mut cx) = cx.add_window_view(RootView::new);

        cx.update(|window, _| window.activate_window());
        cx.simulate_resize(size(px(WIDE), px(TALL)));
        begins_on_the_tracks(&root, &mut cx);
        cx.run_until_parked_with_frame();
        (
            Self {
                root,
                cx,
                metering: Metering::new(),
                worn_by,
            },
            staged,
        )
    }

    pub(crate) fn wearing_alone(&mut self) {
        self.worn_by = Wearers {
            _alongside: None,
            _alone: None,
        };
        self.worn_by = Wearers::alone();
        theme::wear(Appearance::default());
    }

    pub(crate) fn queued_on(&mut self, zone: resonate_core::ZoneId) -> usize {
        self.read(|root, cx| {
            root.zones
                .read(cx)
                .player_of(zone)
                .map_or(0, |player| player.read(cx).queue().len())
        })
    }

    pub(crate) fn a_second_zone_behind_the_first(&mut self) -> resonate_core::ZoneId {
        let root = self.root.clone();

        self.cx
            .update(|_, cx| root.update(cx, |root, cx| root.add_a_zone(cx)));
        self.until(|root, cx| root.zones.read(cx).switcher().shown().len() == 2);

        let second = self.read(|root, cx| root.zone_shown(cx));

        self.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.show_zone(resonate_core::ZoneId::FIRST, cx);
            });
        });
        self.settle();
        second
    }

    pub(crate) fn settle(&mut self) {
        self.cx.run_until_parked_with_frame();
        self.cx.advance_clock(FRAME);
        self.cx.run_until_parked_with_frame();
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked_with_frame();
    }

    pub(crate) fn until(&mut self, holds: impl FnMut(&RootView, &gpui::App) -> bool) {
        self.until_ticking(Duration::ZERO, holds);
    }

    pub(crate) fn until_said(&mut self, heard: impl Fn(&str) -> bool) {
        self.until_ticking(A_NOTICE_IS_WAITED_ON_IN_STEPS_OF, |_, cx| {
            crate::toast::showing_text(cx).is_some_and(|said| heard(&said))
        });
    }

    pub(crate) fn until_ticking(
        &mut self,
        beyond_a_frame: Duration,
        mut holds: impl FnMut(&RootView, &gpui::App) -> bool,
    ) {
        let began = Instant::now();
        loop {
            self.settle();

            if self.read(&mut holds) {
                return;
            }

            assert!(
                began.elapsed() < PATIENCE,
                "the window never came to the state asked for"
            );

            self.cx.advance_clock(beyond_a_frame);
            thread::sleep(FRAME);
        }
    }

    pub(crate) fn until_drawn(&mut self, selector: &'static str) {
        let began = Instant::now();
        loop {
            self.settle();

            if self.cx.debug_bounds(selector).is_some() {
                return;
            }

            assert!(began.elapsed() < PATIENCE, "{selector} was never drawn");

            thread::sleep(FRAME);
        }
    }

    pub(crate) fn play(&mut self, files: &[PathBuf]) {
        let rows = files
            .iter()
            .map(|path| Resumable {
                location: MediaLocation::local(path),
                span: None,
                held: None,
            })
            .collect();
        let player = self
            .cx
            .update(|_, cx| cx.global::<ResonateApp>().zones.first().player);

        player
            .send(Command::Resume(Resumption {
                rows,
                order: (0..files.len()).collect(),
                row: 0,
                at: Frames::ZERO,
                shuffle: false,
                repeat: None,
                next: None,
            }))
            .expect("the engine takes a resumption");
        self.until(|root, cx| root.player.read(cx).state().current.is_some());
    }

    pub(crate) fn scroll(&mut self, selector: &'static str, down: f32) {
        let at = self.centre_of(selector);

        self.scroll_at(at, down);
    }

    pub(crate) fn scroll_at(&mut self, at: Point<Pixels>, down: f32) {
        self.cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(-down))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        });
        self.settle();
    }

    pub(crate) fn bounds_of(&mut self, selector: &'static str) -> gpui::Bounds<Pixels> {
        self.settle();
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("nothing drawn answers to {selector}"))
    }

    pub(crate) fn centre_of(&mut self, selector: &'static str) -> Point<Pixels> {
        self.bounds_of(selector).center()
    }

    fn pressed_at(&mut self, selector: &'static str) -> Point<Pixels> {
        let bounds = self.bounds_of(selector);
        let window = self
            .cx
            .update(|window, _| Bounds::new(Point::default(), window.viewport_size()));
        let scrolling = self.scrolling_over(selector, bounds);

        reach::pressed_at(selector, bounds, window, &scrolling)
            .unwrap_or_else(|refused| panic!("{refused}"))
    }

    fn scrolling_over(
        &mut self,
        selector: &'static str,
        bounds: Bounds<Pixels>,
    ) -> Vec<reach::Scrolling> {
        let at = bounds.center();
        let known = self.read(containers::known);

        let hiding: Vec<ScrollHandle> = known
            .into_iter()
            .filter(|(drawn, _)| self.cx.debug_bounds(drawn).is_some())
            .map(|(_, handle)| handle)
            .filter(|handle| reach::Scrolling::of(handle).hides(at))
            .collect();

        hiding
            .iter()
            .filter(|handle| self.is_carried_by(handle, selector, bounds))
            .map(reach::Scrolling::of)
            .collect()
    }

    fn is_carried_by(
        &mut self,
        handle: &ScrollHandle,
        selector: &'static str,
        bounds: Bounds<Pixels>,
    ) -> bool {
        let before = handle.offset();
        let nudge = reach::Scrolling::of(handle).nudge_towards(bounds.center());

        handle.set_offset(before + nudge);
        self.redraw();

        let carried = self.cx.debug_bounds(selector) != Some(bounds);

        handle.set_offset(before);
        self.redraw();

        carried
    }

    fn redraw(&mut self) {
        self.cx.update(|window, _| window.refresh());
        self.settle();
    }

    pub(crate) fn click(&mut self, selector: &'static str) {
        let at = self.pressed_at(selector);

        self.click_at(at);
    }

    pub(crate) fn refusal_of_a_press_on(&mut self, selector: &'static str) -> String {
        let refused = catch_unwind(AssertUnwindSafe(|| self.click(selector)))
            .expect_err("a press on an element out of view went through");

        refused
            .downcast_ref::<String>()
            .cloned()
            .expect("the refusal says why")
    }

    pub(crate) fn scroll_handle_of(&mut self, selector: &'static str) -> ScrollHandle {
        self.read(containers::known)
            .into_iter()
            .find(|(drawn, _)| *drawn == selector)
            .map(|(_, handle)| handle)
            .unwrap_or_else(|| panic!("no known scrolling pane is drawn as {selector}"))
    }

    pub(crate) fn click_with(&mut self, selector: &'static str, modifiers: Modifiers) {
        let at = self.pressed_at(selector);

        self.hover(at);
        self.cx.simulate_click(at, modifiers);
        self.settle();
    }

    pub(crate) fn click_at(&mut self, at: Point<Pixels>) {
        self.hover(at);
        self.cx.simulate_click(at, Modifiers::none());
        self.settle();
    }

    pub(crate) fn right_click(&mut self, selector: &'static str) {
        let at = self.pressed_at(selector);

        self.right_click_at(at);
    }

    pub(crate) fn right_click_at(&mut self, at: Point<Pixels>) {
        self.hover(at);
        self.cx
            .simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        self.cx
            .simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        self.settle();
    }

    pub(crate) fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.hover(from);
        self.cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        self.settle();

        let steps = 8;

        for step in 1..=steps {
            let along = step as f32 / steps as f32;
            let x = from.x + (to.x - from.x) * along;
            let y = from.y + (to.y - from.y) * along;

            self.cx
                .simulate_mouse_move(point(x, y), Some(MouseButton::Left), Modifiers::none());
            self.settle();
        }

        self.cx
            .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        self.settle();
    }

    pub(crate) fn hover(&mut self, at: Point<Pixels>) {
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.settle();
    }

    pub(crate) fn scanned(library: &Library, folder: &Folder) {
        library
            .scan(ScanOptions {
                roots: vec![folder.path().to_path_buf()],
                incremental: true,
                follow_symlinks: false,
                extract_cover_art: true,
                workers: NonZeroUsize::MIN,
            })
            .expect("a scan starts")
            .join()
            .expect("a scan ends");
    }

    pub(crate) fn queue(&mut self) -> Vec<TrackId> {
        self.settle();
        self.read(|root, cx| {
            root.player
                .read(cx)
                .queue()
                .iter()
                .map(|item| item.id)
                .collect()
        })
    }

    pub(crate) fn read<R>(&mut self, read: impl FnOnce(&RootView, &gpui::App) -> R) -> R {
        let root = self.root.clone();
        self.cx.update(|_, cx| read(root.read(cx), cx))
    }

    pub(crate) fn focus(
        &mut self,
        field: impl FnOnce(&RootView) -> &Entity<crate::views::field::Field>,
    ) {
        let root = self.root.clone();

        self.cx.update(|window, cx| {
            let focus = gpui::Focusable::focus_handle(field(root.read(cx)).read(cx), cx);

            focus.focus(window, cx);
        });
        self.settle();
    }

    pub(crate) fn focus_on(
        &mut self,
        field: impl FnOnce(&RootView, &gpui::App) -> Entity<crate::views::field::Field>,
    ) {
        let root = self.root.clone();

        self.cx.update(|window, cx| {
            let field = field(root.read(cx), cx);
            let focus = gpui::Focusable::focus_handle(field.read(cx), cx);

            focus.focus(window, cx);
        });
        self.settle();
    }
}

struct Recorded(Arc<parking_lot::Mutex<Vec<crate::settings::SettingChange>>>);

impl crate::settings::Settings for Recorded {
    fn apply(&self, changes: &[crate::settings::SettingChange]) -> crate::Result<()> {
        self.0.lock().extend_from_slice(changes);
        Ok(())
    }
}

fn begins_on_the_tracks(root: &Entity<RootView>, cx: &mut VisualTestContext) {
    root.update(cx, |root, cx| {
        root.set_pane(crate::Pane::Tracks, cx);
        root.shows.search = Default::default();
    });
}

pub(crate) fn recording_what_is_stored(
    driven: &mut Driven,
) -> Arc<parking_lot::Mutex<Vec<crate::settings::SettingChange>>> {
    let recorded = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let writer =
        crate::settings::SettingsWriter::in_place(Arc::new(Recorded(Arc::clone(&recorded))));

    driven.root.update(&mut driven.cx, |root, _| {
        root.settings_written = writer;
    });
    recorded
}

#[cfg(test)]
mod tests {
    use gpui::{ClipboardKind, GlobalContext as _, NavigationDirection};
    use resonate_core::Span;
    use resonate_engine::Placement;
    use resonate_library::{Direction, Maker, SortOrder};

    use super::*;
    use crate::{
        Pane, Selection,
        equaliser::{Cell as BandCell, Editing},
        views::{
            menu::{Menu, Offered},
            reorder::{Listed, Shift},
            settings::{Group, curve::Plot},
            slider,
            visualiser::Showing,
        },
        words,
    };

    fn catalog() -> Arc<Library> {
        Arc::new(Library::open_in_memory().expect("a catalog in memory"))
    }

    #[gpui::test]
    fn an_edit_a_model_made_beside_the_window_is_taken_onto_its_undo_and_put_back_there(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let database = folder.path().join("library.db");
        let window = Arc::new(Library::open(&database).expect("a catalog on disc"));
        let model = Library::open(&database).expect("a second handle on the catalog");

        model.offer_edits_as_a_model();

        let mut driven = Driven::opened_in(cx, window, &folder);

        let evening = model
            .create_playlist("Evening")
            .expect("the model starts a playlist");

        driven.root.update(&mut driven.cx, |root, cx| {
            root.library
                .update(cx, |library, cx| library.take_what_a_model_offered(cx));
        });
        driven.until(|root, cx| {
            root.library
                .read(cx)
                .undoable()
                .is_some_and(|step| step.made_by == Maker::AModel && step.playlist == evening)
        });

        driven
            .root
            .update(&mut driven.cx, |root, cx| root.undo_edit(cx));
        driven.until(|_, _| {
            model
                .playlist(evening)
                .is_ok_and(|standing| standing.is_none())
        });

        assert!(
            driven.read(|root, cx| root.library.read(cx).undoable().is_none()),
            "the model's edit was still offered once put back"
        );
    }

    #[gpui::test]
    fn a_press_on_a_sidebar_tab_opens_its_pane(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        assert_eq!(driven.read(|root, _| root.pane), Pane::Tracks);

        driven.click("tab-visualiser");

        assert_eq!(driven.read(|root, _| root.pane), Pane::Visualiser);
    }

    #[gpui::test]
    fn the_signal_path_is_as_wide_as_what_it_says_rather_than_the_panel(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let mut driven = Driven::open(cx, catalog());

        driven.play(&[folder.tone("tone.wav", 2)]);

        let path = driven.bounds_of("signal-path");
        let room = driven.read(|root, _| root.rooms.playing.get());

        assert!(path.size.width > px(0.0));
        assert!(
            path.size.width < room / 2.0,
            "the signal path took {:?} of {room:?}",
            path.size.width
        );
    }

    #[gpui::test]
    fn a_press_on_the_scope_segment_turns_the_visualiser_to_the_scope(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let mut driven = Driven::open(cx, catalog());

        driven.play(&[folder.tone("tone.wav", 2)]);
        driven.click("tab-visualiser");

        assert_eq!(
            driven.read(|root, cx| root.visualiser.read(cx).showing()),
            Showing::Spectrum
        );

        driven.click("visualiser-showing-1");

        assert_eq!(
            driven.read(|root, cx| root.visualiser.read(cx).showing()),
            Showing::Scope
        );
    }

    #[gpui::test]
    fn bindings_and_a_tidal_account_changed_from_the_command_line_are_followed_by_the_window(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);
        let bindings = crate::Bindings {
            enabled: true,
            fallback: Some(resonate_eq::Binding::Own),
            by_sink: Vec::new(),
        };
        let account = crate::TidalSignIn {
            client_id: "client".to_owned(),
            client_secret: "secret".to_owned(),
            refresh_token: "token".to_owned(),
        };

        driven.root.update(&mut driven.cx, |root, cx| {
            root.follow(crate::Followed::Bindings(bindings.clone()), cx);
            root.follow(crate::Followed::Tidal(account), cx);
        });
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.equaliser.read(cx).bindings().clone()),
            bindings
        );

        let online = driven.read(|_, cx| cx.global::<ResonateApp>().online.clone());

        assert_eq!(online.tidal_client_id, "client");
        assert_eq!(online.tidal_client_secret, "secret");
        assert_eq!(online.tidal_refresh_token, "token");
    }

    #[derive(Default)]
    struct Taught(parking_lot::Mutex<Vec<resonate_engine::Learnt>>);

    impl crate::Renderers for Taught {
        fn looking(&self) -> bool {
            false
        }

        fn look(&self, _on: bool) {}

        fn vouch(&self, _renderers: &std::collections::BTreeSet<resonate_engine::NodeName>) {}

        fn learn(
            &self,
            _sink: &resonate_engine::NodeName,
        ) -> std::result::Result<resonate_engine::Learning, resonate_engine::Unlearnt> {
            Err(resonate_engine::Unlearnt::NotListed)
        }

        fn teach(&self, learnt: &resonate_engine::Learnt) {
            self.0.lock().push(learnt.clone());
        }
    }

    #[gpui::test]
    fn what_a_renderer_was_learnt_to_play_at_the_command_line_is_taught_to_the_window_at_once(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);
        let taught = Arc::new(Taught::default());
        let learnt: resonate_engine::Learnt = [(
            resonate_engine::NodeName::new("upnp:uuid:a-renderer"),
            resonate_engine::Plays::from_iter([
                resonate_engine::Trial::FlacAt192kHz,
                resonate_engine::Trial::SixChannelsAt96kHz,
            ]),
        )]
        .into_iter()
        .collect();

        driven.cx.update(|_, cx| {
            cx.global_mut::<ResonateApp>().renderers =
                Some(Arc::clone(&taught) as Arc<dyn crate::Renderers>);
        });

        driven.root.update(&mut driven.cx, |root, cx| {
            root.follow(crate::Followed::Learnt(learnt.clone()), cx);
        });
        driven.settle();

        assert_eq!(
            driven.read(|_, cx| cx.global::<ResonateApp>().formats_learnt_for.clone()),
            learnt
        );
        assert_eq!(*taught.0.lock(), [learnt]);
    }

    #[gpui::test]
    fn a_press_on_the_equaliser_curve_adds_a_band_a_drag_moves_it_and_a_right_press_takes_it_out(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.click("tab-settings");
        driven.click("category-Equaliser");

        let curve = driven.bounds_of("equaliser-curve");
        let pressed = point(
            curve.origin.x + curve.size.width * 0.3,
            curve.origin.y + curve.size.height * 0.3,
        );

        driven.click_at(pressed);

        assert_eq!(
            driven.bounds_of("equaliser-curve"),
            curve,
            "the curve moved out from under the press that shaped it"
        );

        let added = driven.read(|root, cx| root.equaliser.read(cx).shown_bands());
        let dragged_to = point(
            curve.origin.x + curve.size.width * 0.6,
            curve.origin.y + curve.size.height * 0.7,
        );

        driven.drag(pressed, dragged_to);

        let moved = driven.read(|root, cx| root.equaliser.read(cx).shown_bands());

        assert_eq!(moved.len(), 1);
        assert!(
            moved[0].frequency > added[0].frequency && moved[0].gain < added[0].gain,
            "the drag did not carry the band right and down: {added:?} to {moved:?}"
        );

        let (x, y) =
            driven.read(|root, cx| Plot::of(root.curve_grip.read(cx).plotted()).handle(moved[0]));

        driven.right_click_at(point(px(x), px(y)));

        assert!(
            driven
                .read(|root, cx| root.equaliser.read(cx).shown_bands())
                .is_empty(),
            "a right press on the band left it standing"
        );
    }

    fn with_a_band_at(driven: &mut Driven, hertz: f64) {
        driven.click("tab-settings");
        driven.click("category-Equaliser");

        let curve = driven.bounds_of("equaliser-curve");

        driven.click_at(point(
            curve.origin.x + curve.size.width * 0.3,
            curve.origin.y + curve.size.height * 0.3,
        ));

        let taken = driven.root.update(&mut driven.cx, |root, cx| {
            let editing = Editing {
                row: 0,
                cell: BandCell::Frequency,
            };
            root.equaliser
                .update(cx, |model, cx| model.take(editing, &format!("{hertz}"), cx))
        });

        assert!(taken, "the band refused {hertz} Hz");

        driven.settle();
    }

    fn the_bands(driven: &mut Driven) -> Vec<resonate_core::eq::Band> {
        driven.read(|root, cx| root.equaliser.read(cx).shown_bands())
    }

    #[gpui::test]
    fn enter_on_an_equaliser_cell_nothing_was_typed_into_keeps_the_band_exactly(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        with_a_band_at(&mut driven, 1059.46);

        let before = the_bands(&mut driven);

        driven.click("band-frequency-0");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert_eq!(the_bands(&mut driven), before);
        assert!(driven.read(|root, cx| root.equaliser.read(cx).editing().is_none()));
    }

    #[gpui::test]
    fn undo_in_an_equaliser_cell_cannot_reach_the_value_of_the_cell_before(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        with_a_band_at(&mut driven, 1059.46);
        driven.click("band-frequency-0");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        driven.click("band-gain-0");
        driven.cx.simulate_keystrokes("secondary-z");
        driven.settle();

        let (held, written) = driven.read(|root, cx| {
            let editing = Editing {
                row: 0,
                cell: BandCell::Gain,
            };
            (
                root.settings_fields
                    .read(cx)
                    .figure
                    .read(cx)
                    .text()
                    .to_owned(),
                root.equaliser.read(cx).written(editing),
            )
        });

        assert_eq!(held, written);
    }

    #[gpui::test]
    fn tab_out_of_an_equaliser_cell_takes_what_was_typed_and_closes_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        with_a_band_at(&mut driven, 1059.46);

        driven.click("band-frequency-0");
        driven.cx.simulate_keystrokes("secondary-a");
        driven.cx.simulate_input("2000");
        driven.cx.simulate_keystrokes("tab");
        driven.settle();

        let frequency = the_bands(&mut driven)[0].frequency;

        assert_eq!(
            frequency,
            resonate_core::eq::Frequency::from_hertz(2000.0).expect("a frequency")
        );
        assert!(
            driven.read(|root, cx| root.equaliser.read(cx).editing().is_none()),
            "the cell stayed open after tab left it"
        );
    }

    #[gpui::test]
    fn a_letter_typed_over_everything_in_a_field_is_undone_to_the_text_it_replaced(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.focus(|root| &root.typed.search);
        driven.cx.simulate_input("dark");
        driven.cx.simulate_keystrokes("secondary-a");
        driven.cx.simulate_input("x");

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            "x"
        );

        driven.cx.simulate_keystrokes("secondary-z");

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            "dark"
        );
    }

    #[gpui::test]
    fn the_menus_undo_walks_the_field_back_while_it_holds_the_caret_and_the_queue_back_otherwise(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let one = folder.tone("one.wav", 1);
        let two = folder.tone("two.wav", 1);
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.play(&[one, two.clone()]);
        driven.cx.simulate_keystrokes("secondary-u");
        driven.settle();

        let root = driven.root.clone();

        let location = MediaLocation::local(&two);

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.take_out_of_the_queue(&location, None, cx);
            })
        });
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        driven.cx.dispatch_action(crate::views::field::Undo);
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);
        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.take_out_of_the_queue(&location, None, cx);
            })
        });
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        driven.focus(|root| &root.typed.search);
        driven.cx.simulate_input("dark");
        driven.cx.dispatch_action(crate::views::field::Undo);
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            ""
        );
        assert_eq!(driven.queue().len(), 1);
    }

    fn named_by(name: &str) -> &'static str {
        Box::leak(name.to_owned().into_boxed_str())
    }

    fn named(prefix: &str, id: impl std::fmt::Display) -> &'static str {
        Box::leak(format!("{prefix}-{id}").into_boxed_str())
    }

    fn scanned_catalog(folder: &Folder, titles: &[&str]) -> Arc<Library> {
        for title in titles {
            folder.tone(&format!("{title}.wav"), 1);
        }

        let library = catalog();

        Driven::scanned(&library, folder);
        library
    }

    #[gpui::test]
    fn the_sort_mark_opens_a_pop_up_under_itself_that_orders_the_tracks_and_leaves_by_every_way_out(
        cx: &mut TestAppContext,
    ) {
        use resonate_library::{Direction, SortOrder};

        use crate::views::sorting::Ordered;

        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Time"]);

        let mut driven = Driven::opened_in(cx, library, &folder);
        let ordering = |driven: &mut Driven| driven.read(|root, cx| root.orders(cx).ordering);
        let title = SortOrder::ALL
            .iter()
            .position(|order| *order == SortOrder::Title)
            .expect("the tracks offer their title");

        driven.click("order-tracks");

        assert_eq!(ordering(&mut driven), Some(Ordered::Tracks));
        assert!(driven.read(|root, cx| root.something_stands_over_the_pane(cx)));

        driven.click(named("order-choice", title));
        driven.click(named("order-reading", 1));

        let sorting = driven.read(|root, cx| root.library.read(cx).sorting());

        assert_eq!(sorting.tracks, SortOrder::Title);
        assert_eq!(sorting.tracks_read, Direction::Descending);
        assert_eq!(ordering(&mut driven), Some(Ordered::Tracks));

        let mark = driven.bounds_of("order-tracks");
        let popped = driven.bounds_of("order-sheet");

        assert!(mark.left() >= driven.bounds_of("play-all").right());
        assert!(
            popped.top() >= mark.bottom() && popped.top() <= mark.bottom() + px(16.0),
            "the sort pop-up stands under the mark that opened it"
        );
        assert!(popped.size.width < px(320.0), "the sort pop-up is small");

        driven.click_at(gpui::point(px(12.0), px(300.0)));

        assert_eq!(ordering(&mut driven), None);

        driven.click("order-tracks");
        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        assert_eq!(ordering(&mut driven), None);

        driven.click("order-tracks");
        driven.click_at(gpui::point(px(12.0), px(300.0)));

        assert_eq!(ordering(&mut driven), None);
    }

    #[gpui::test]
    fn the_sort_pop_up_is_walked_by_the_arrows_turned_round_by_left_and_right_and_typed_into(
        cx: &mut TestAppContext,
    ) {
        use resonate_library::{Direction, SortOrder};

        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Time"]);

        let mut driven = Driven::opened_in(cx, library, &folder);
        let order = |driven: &mut Driven| driven.read(|root, cx| root.library.read(cx).sorting());
        let pressed = |driven: &mut Driven, keys: &str| {
            driven.cx.simulate_keystrokes(keys);
            driven.settle();
        };

        driven.click("order-tracks");
        driven.settle();

        assert_eq!(order(&mut driven).tracks, SortOrder::DateAdded);

        pressed(&mut driven, "down");

        assert_eq!(order(&mut driven).tracks, SortOrder::Duration);

        pressed(&mut driven, "up");
        pressed(&mut driven, "up");

        assert_eq!(order(&mut driven).tracks, SortOrder::Artist);

        pressed(&mut driven, "end");

        assert_eq!(order(&mut driven).tracks, SortOrder::InTune);

        pressed(&mut driven, "down");

        assert_eq!(order(&mut driven).tracks, SortOrder::Relevance);

        pressed(&mut driven, "end");
        pressed(&mut driven, "home");

        assert_eq!(order(&mut driven).tracks, SortOrder::Relevance);

        pressed(&mut driven, "right");

        assert_eq!(order(&mut driven).tracks_read, Direction::Descending);

        pressed(&mut driven, "left");

        assert_eq!(order(&mut driven).tracks_read, Direction::Ascending);

        pressed(&mut driven, "a");

        assert_eq!(order(&mut driven).tracks, SortOrder::AlbumThenTrack);

        pressed(&mut driven, "a");

        assert_eq!(order(&mut driven).tracks, SortOrder::Album);

        pressed(&mut driven, "a");

        assert_eq!(order(&mut driven).tracks, SortOrder::Artist);

        pressed(&mut driven, "a");

        assert_eq!(order(&mut driven).tracks, SortOrder::DateAdded);
        assert!(driven.read(|root, cx| root.orders(cx).ordering.is_some()));

        pressed(&mut driven, "enter");

        assert_eq!(driven.read(|root, cx| root.orders(cx).ordering), None);

        driven.click("order-tracks");
        driven.settle();
        pressed(&mut driven, "l");
        pressed(&mut driven, "a");

        assert_eq!(order(&mut driven).tracks, SortOrder::Played);

        pressed(&mut driven, "escape");

        assert_eq!(driven.read(|root, cx| root.orders(cx).ordering), None);
    }

    fn albums_scanned_out_of_alphabetical_order(folder: &Folder) -> Arc<Library> {
        for (file, title, album) in [
            ("01.wav", "Slow Water", "Zulu"),
            ("02.wav", "Time", "alpha"),
            ("03.wav", "Dogs", "Mike"),
        ] {
            folder.tagged(
                file,
                1,
                &[
                    (b"INAM", title),
                    (b"IPRD", album),
                    (b"IART", "Example Band"),
                ],
            );
        }

        let library = catalog();

        Driven::scanned(&library, folder);
        library
    }

    #[gpui::test]
    fn the_album_header_reads_the_tracks_by_album_name_a_to_z_and_pressed_again_z_to_a(
        cx: &mut TestAppContext,
    ) {
        use resonate_library::{Direction, SortOrder};

        let folder = Folder::new();
        let library = albums_scanned_out_of_alphabetical_order(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);
        let sorting = |driven: &mut Driven| driven.read(|root, cx| root.library.read(cx).sorting());
        let listed = |driven: &mut Driven| {
            driven.read(|root, cx| {
                root.library
                    .read(cx)
                    .tracks()
                    .iter()
                    .map(|track| track.title.clone())
                    .collect::<Vec<_>>()
            })
        };

        driven.click("sort-by-title");

        assert_eq!(sorting(&mut driven).tracks, SortOrder::Title);

        driven.click("sort-by-album");

        assert_eq!(sorting(&mut driven).tracks, SortOrder::Album);
        assert_eq!(sorting(&mut driven).tracks_read, Direction::Ascending);
        assert_eq!(listed(&mut driven), ["Time", "Dogs", "Slow Water"]);

        driven.click("sort-by-album");

        assert_eq!(sorting(&mut driven).tracks, SortOrder::Album);
        assert_eq!(sorting(&mut driven).tracks_read, Direction::Descending);
        assert_eq!(listed(&mut driven), ["Slow Water", "Dogs", "Time"]);

        driven.click("sort-by-number");

        assert_eq!(sorting(&mut driven).tracks, SortOrder::AlbumThenTrack);
    }

    #[gpui::test]
    fn pressing_the_album_of_a_track_row_opens_that_album(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = albums_scanned_out_of_alphabetical_order(&folder);

        let tracks = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks");
        let first = tracks
            .iter()
            .find(|track| track.title == "Dogs")
            .expect("a track of the first album");
        let album = crate::Selection::Album(first.album_id.expect("an album the tags named"));

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("sort-by-title");
        driven.click("track-album-0");

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).selection()),
            album
        );
    }

    #[gpui::test]
    fn an_albums_own_page_draws_no_album_column_and_the_tracks_pane_still_does(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = albums_scanned_out_of_alphabetical_order(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        assert!(driven.cx.debug_bounds("sort-by-album").is_some());

        driven.click("track-album-0");

        assert!(driven.cx.debug_bounds("sort-by-title").is_some());
        assert!(driven.cx.debug_bounds("sort-by-album").is_none());
        assert!(driven.cx.debug_bounds("track-album-0").is_none());

        let title = driven
            .cx
            .debug_bounds("sort-by-title")
            .expect("the title's heading");
        let artist = driven
            .cx
            .debug_bounds("sort-by-artist")
            .expect("the artist's heading");

        assert!(title.size.width < artist.size.width * 1.3);
    }

    #[gpui::test]
    fn a_zone_added_is_shown_with_a_queue_of_its_own_and_switching_back_touches_neither(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        let root = driven.root.clone();
        let second = ZoneId::new(2).expect("a second zone");
        let row = resonate_engine::QueueItem {
            id: TrackId::new(7).expect("a track id"),
            location: MediaLocation::local(folder.path().join("elsewhere.flac")),
            span: None,
        };

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.add_a_zone(cx)));
        driven.until(|root, cx| zones_held(root, cx) == 2);

        let shown_second = driven.read(zone_selected);

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.send(
                    Command::Insert {
                        items: vec![row.clone()],
                        at: Placement::Queued,
                        play: false,
                    },
                    cx,
                );
            });
        });
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);
        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.show_zone(ZoneId::FIRST, cx)));
        driven.settle();

        let first_queue = driven.read(|root, cx| root.player.read(cx).queue().len());
        let label = driven.read(|root, cx| root.zones.read(cx).switcher().label());
        let menu = driven.read(|root, cx| root.zone_menu(Point::default(), cx).labels());

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.remove_the_zone(second, cx)));
        driven.until(|_, cx| cx.global::<ResonateApp>().zones.count() == 1);

        assert_eq!(shown_second, second);
        assert_eq!(first_queue, 0, "a row queued in one zone landed in another");
        assert_eq!(label.as_deref(), Some("Zone 1"));
        assert_eq!(
            menu,
            vec![
                "Zone 1",
                "Zone 2",
                "",
                "Move playback to Zone 2",
                "",
                "Add a zone",
                "Rename this zone…"
            ]
        );
        assert!(driven.read(
            |root, cx| zones_held(root, cx) == 1 && !root.zones.read(cx).switcher().several()
        ));
    }

    #[gpui::test]
    fn a_failed_move_returns_to_the_zone_it_came_from_only_where_the_listener_is_still_on_the_one_moved_to(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        let root = driven.root.clone();
        let second = with_a_second_zone(&mut driven);
        let third = ZoneId::new(3).expect("a third zone");

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.add_a_zone(cx)));
        driven.until(|root, cx| zones_held(root, cx) == 3);

        zone_shown(&mut driven, ZoneId::FIRST);
        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.move_playback_to(second, cx));
        });
        driven.until(|_, cx| crate::toast::showing_text(cx).is_some());
        driven.settle();

        let came_back = driven.read(zone_selected);

        driven.cx.update(|_, cx| crate::toast::dismiss(cx));
        driven.until(|_, cx| !crate::toast::is_showing(cx));
        zone_shown(&mut driven, ZoneId::FIRST);
        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.move_playback_to(second, cx);
                root.show_zone(third, cx);
            });
        });
        driven.until(|_, cx| crate::toast::showing_text(cx).is_some());
        driven.settle();

        let stayed = driven.read(zone_selected);

        assert_eq!(came_back, ZoneId::FIRST);
        assert_eq!(stayed, third);
    }

    fn zones_held(root: &RootView, cx: &gpui::App) -> usize {
        root.zones.read(cx).switcher().shown().len()
    }

    fn zone_selected(root: &RootView, cx: &gpui::App) -> ZoneId {
        root.zone_shown(cx)
    }

    fn zone_label(root: &RootView, cx: &gpui::App) -> Option<String> {
        root.zones
            .read(cx)
            .switcher()
            .label()
            .map(|label| label.to_string())
    }

    fn zone_saying(root: &RootView, cx: &gpui::App) -> String {
        root.zones.read(cx).switcher().saying()
    }

    fn zone_named_now(root: &RootView, cx: &gpui::App) -> Option<ZoneId> {
        root.zones.read(cx).naming()
    }

    fn shows_the_player_of(root: &RootView, cx: &gpui::App, zone: ZoneId) -> bool {
        root.zones
            .read(cx)
            .player_of(zone)
            .is_some_and(|player| player.entity_id() == root.player.entity_id())
    }

    fn zone_acted_on_now(root: &RootView, cx: &gpui::App) -> ZoneId {
        root.zone_acted_on(cx)
    }

    fn zone_menu_offered(root: &RootView, cx: &gpui::App) -> Vec<String> {
        root.zone_menu(Point::default(), cx).labels()
    }

    fn engine_zone_names(cx: &gpui::App) -> Vec<String> {
        cx.global::<ResonateApp>()
            .zones
            .listed()
            .iter()
            .map(|zone| zone.name.to_string())
            .collect()
    }

    fn acted_on_while_aimed_at(
        driven: &mut Driven,
        zone: ZoneId,
        row: &resonate_engine::QueueItem,
    ) -> Option<ZoneId> {
        driven.root.update(&mut driven.cx, |root, cx| {
            let mut acted = None;

            root.act_on_the_zone(zone, cx, |root, cx| {
                acted = Some(root.zone_acted_on(cx));
                root.send(
                    Command::Insert {
                        items: vec![row.clone()],
                        at: Placement::Queued,
                        play: false,
                    },
                    cx,
                );
            });
            acted
        })
    }

    fn a_row_in(folder: &Folder, id: u64) -> resonate_engine::QueueItem {
        resonate_engine::QueueItem {
            id: TrackId::new(id).expect("a track id"),
            location: MediaLocation::local(folder.path().join(format!("{id}.flac"))),
            span: None,
        }
    }

    fn queue_of(zone: ZoneId, cx: &gpui::App) -> usize {
        cx.global::<ResonateApp>()
            .zones
            .listed()
            .into_iter()
            .find(|held| held.id == zone)
            .map_or(0, |held| held.player.queue().len())
    }

    #[gpui::test]
    fn the_zone_switcher_adds_a_zone_from_its_menu_shows_it_and_shows_the_first_again(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        let second = ZoneId::new(2).expect("a second zone");
        let alone = driven.read(|root, cx| {
            (
                zones_held(root, cx),
                zone_selected(root, cx),
                zone_label(root, cx),
                zone_saying(root, cx),
                zone_menu_offered(root, cx),
            )
        });

        driven.click("zones");

        let opened_alone = driven.read(|root, cx| root.menu.read(cx).opened().map(Menu::labels));

        driven.click("menu-entry-2");
        driven.until(|root, cx| zones_held(root, cx) == 2);
        driven.until_said(|said| said == "Zone 2 added");

        let added = driven.read(|root, cx| {
            (
                zone_selected(root, cx),
                zone_label(root, cx),
                zone_saying(root, cx),
                shows_the_player_of(root, cx, second),
            )
        });

        driven.click("zones");

        let opened_with_two = driven.read(|root, cx| root.menu.read(cx).opened().map(Menu::labels));

        driven.click("menu-entry-0");

        let shown_first = driven.read(|root, cx| {
            (
                zone_selected(root, cx),
                zone_label(root, cx),
                shows_the_player_of(root, cx, ZoneId::FIRST),
                !root.menu_is_open(cx),
            )
        });

        assert_eq!(
            alone,
            (
                1,
                ZoneId::FIRST,
                None,
                "Zones: add one to play another queue to another device".to_owned(),
                vec![
                    "Zone 1".to_owned(),
                    String::new(),
                    "Add a zone".to_owned(),
                    "Rename this zone…".to_owned()
                ]
            )
        );
        assert_eq!(opened_alone, Some(alone.4.clone()));
        assert_eq!(
            added,
            (
                second,
                Some("Zone 2".to_owned()),
                "Zone: Zone 2, 2 of 2. Each zone plays its own queue to its own device".to_owned(),
                true
            )
        );
        assert_eq!(
            opened_with_two,
            Some(vec![
                "Zone 1".to_owned(),
                "Zone 2".to_owned(),
                String::new(),
                "Move playback to Zone 1".to_owned(),
                String::new(),
                "Add a zone".to_owned(),
                "Rename this zone…".to_owned(),
                String::new(),
                "Remove this zone".to_owned()
            ])
        );
        assert_eq!(
            shown_first,
            (ZoneId::FIRST, Some("Zone 1".to_owned()), true, true)
        );
    }

    #[gpui::test]
    fn a_zone_renamed_through_the_switcher_is_named_so_and_escape_leaves_the_name_as_it_was(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        let second = with_a_second_zone(&mut driven);

        driven.click("zones");
        driven.click("menu-entry-6");

        let naming = driven.read(zone_named_now);
        let field_drawn = driven.cx.debug_bounds("zone-naming").is_some();

        driven.cx.simulate_input("Kitchen");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        let named = driven.read(|root, cx| {
            (
                zone_named_now(root, cx),
                zone_label(root, cx),
                engine_zone_names(cx),
            )
        });
        let control_back = driven.cx.debug_bounds("zones").is_some();

        driven.click("zones");
        driven.click("menu-entry-6");

        let naming_again = driven.read(zone_named_now);

        driven.cx.simulate_input("Study");
        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        let left = driven.read(|root, cx| {
            (
                zone_named_now(root, cx),
                zone_label(root, cx),
                engine_zone_names(cx),
            )
        });

        assert_eq!(naming, Some(second));
        assert!(
            field_drawn,
            "the switcher was not swapped for the name's field"
        );
        assert_eq!(
            named,
            (
                None,
                Some("Kitchen".to_owned()),
                vec!["Zone 1".to_owned(), "Kitchen".to_owned()]
            )
        );
        assert!(
            control_back,
            "the switcher did not come back once the zone was named"
        );
        assert_eq!(naming_again, Some(second));
        assert_eq!(left, named);
    }

    #[gpui::test]
    fn a_zone_acted_on_takes_the_command_while_another_is_shown_and_one_taken_away_takes_none(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        let second = with_a_second_zone(&mut driven);

        zone_shown(&mut driven, ZoneId::FIRST);

        let acted = acted_on_while_aimed_at(&mut driven, second, &a_row_in(&folder, 7));

        driven.until(|_, cx| queue_of(second, cx) == 1);

        let after = driven.read(|root, cx| (zone_acted_on_now(root, cx), zone_selected(root, cx)));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.remove_the_zone(second, cx);
        });
        driven.until(|_, cx| cx.global::<ResonateApp>().zones.count() == 1);

        let gone = acted_on_while_aimed_at(&mut driven, second, &a_row_in(&folder, 8));

        driven.settle();

        assert_eq!(acted, Some(second));
        assert_eq!(after, (ZoneId::FIRST, ZoneId::FIRST));
        assert_eq!(driven.read(|_, cx| queue_of(ZoneId::FIRST, cx)), 0);
        assert_eq!(gone, None);
        assert_eq!(driven.read(zones_held), 1);
    }

    fn volumes_stored(
        recorded: &parking_lot::Mutex<Vec<crate::settings::SettingChange>>,
    ) -> Vec<resonate_core::Volume> {
        recorded
            .lock()
            .iter()
            .filter_map(|change| match change {
                crate::settings::SettingChange::Store(crate::settings::Setting::Volume(volume)) => {
                    Some(*volume)
                }

                _ => None,
            })
            .collect()
    }

    fn with_a_second_zone(driven: &mut Driven) -> ZoneId {
        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.add_a_zone(cx)));
        driven.until(|root, cx| zones_held(root, cx) == 2);
        driven.read(zone_selected)
    }

    fn volume_set(driven: &mut Driven, position: f32) {
        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.set_volume(position, cx)));
    }

    fn zone_shown(driven: &mut Driven, zone: ZoneId) {
        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.show_zone(zone, cx)));
        driven.settle();
    }

    fn stored_through_the_writer(
        driven: &mut Driven,
        recorded: &parking_lot::Mutex<Vec<crate::settings::SettingChange>>,
    ) {
        driven.root.update(&mut driven.cx, |root, cx| {
            root.store(&crate::settings::Setting::BitPerfect(true), cx);
        });

        let deadline = Instant::now() + PATIENCE;

        while !recorded.lock().iter().any(|change| {
            matches!(
                change,
                crate::settings::SettingChange::Store(crate::settings::Setting::BitPerfect(true))
            )
        }) {
            assert!(
                Instant::now() < deadline,
                "the settings never reached the writer"
            );

            driven.settle();
            thread::sleep(FRAME);
        }
    }

    #[derive(Default)]
    struct Offering {
        name: parking_lot::Mutex<String>,
    }

    impl crate::CatalogShared for Offering {
        fn shared(&self) -> bool {
            true
        }

        fn share(&self, _on: bool) {}

        fn name(&self) -> String {
            self.name.lock().clone()
        }

        fn rename(&self, typed: &str) {
            *self.name.lock() = typed.trim().chars().take(5).collect();
        }
    }

    #[gpui::test]
    fn a_name_typed_for_the_offered_catalog_is_given_to_the_server_kept_in_the_file_and_taken_back_with_the_group(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);
        let offering = Arc::new(Offering::default());

        driven.cx.update(|_, cx| {
            cx.global_mut::<ResonateApp>().catalog_shared =
                Some(Arc::clone(&offering) as Arc<dyn crate::CatalogShared>);
        });

        let root = driven.root.clone();
        let field = |driven: &mut Driven| {
            driven.read(|root, cx| {
                root.settings_fields
                    .read(cx)
                    .offer_name
                    .read(cx)
                    .text()
                    .to_owned()
            })
        };

        driven.cx.update(|_, cx| {
            let typed = root.read(cx).settings_fields.read(cx).offer_name.clone();

            typed.update(cx, |field, cx| field.hold("  Studio room  ".to_owned(), cx));
        });

        driven.cx.update(|window, cx| {
            root.update(cx, |root, cx| root.offer_name_given(window, cx));
        });
        stored_through_the_writer(&mut driven, &recorded);

        assert_eq!(crate::CatalogShared::name(&*offering), "Studi");
        assert_eq!(field(&mut driven), "Studi");
        assert!(
            recorded
                .lock()
                .contains(&crate::settings::SettingChange::Store(
                    crate::settings::Setting::OfferName("Studi".to_owned())
                ))
        );

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.put_back(crate::views::settings::Group::SharedCatalog, cx);
            });
        });
        driven.settle();

        assert_eq!(crate::CatalogShared::name(&*offering), "");
        assert_eq!(field(&mut driven), "");
    }

    #[gpui::test]
    fn a_volume_changed_in_one_zone_is_kept_when_another_zone_is_shown_before_it_settles(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);
        let second = with_a_second_zone(&mut driven);

        zone_shown(&mut driven, ZoneId::FIRST);

        volume_set(&mut driven, 0.25);
        zone_shown(&mut driven, second);
        stored_through_the_writer(&mut driven, &recorded);

        assert_eq!(
            volumes_stored(&recorded),
            vec![resonate_core::Volume::new(0.25).expect("a volume")]
        );
    }

    #[gpui::test]
    fn a_volume_changed_and_left_alone_is_kept_once_it_settles(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);

        volume_set(&mut driven, 0.25);
        driven.cx.advance_clock(VOLUME_SETTLED_BY);
        driven.settle();
        stored_through_the_writer(&mut driven, &recorded);

        assert_eq!(
            volumes_stored(&recorded),
            vec![resonate_core::Volume::new(0.25).expect("a volume")]
        );
    }

    #[gpui::test]
    fn a_volume_changed_in_a_second_zone_is_never_kept_as_the_first_zones(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);
        let second = with_a_second_zone(&mut driven);

        assert_eq!(second, ZoneId::new(2).expect("a second zone"));

        volume_set(&mut driven, 0.75);
        zone_shown(&mut driven, ZoneId::FIRST);
        driven.cx.advance_clock(VOLUME_SETTLED_BY);
        driven.settle();
        stored_through_the_writer(&mut driven, &recorded);

        assert_eq!(volumes_stored(&recorded), Vec::new());
    }

    #[gpui::test]
    fn a_volume_changed_just_before_the_window_leaves_is_kept(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);

        volume_set(&mut driven, 0.5);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.keep_the_volume_as_the_window_leaves(cx);
            root.settings_written = crate::settings::SettingsWriter::over(Arc::new(Ephemeral));
        });

        assert_eq!(
            volumes_stored(&recorded),
            vec![resonate_core::Volume::new(0.5).expect("a volume")]
        );
    }

    fn window_sizes_stored(
        recorded: &parking_lot::Mutex<Vec<crate::settings::SettingChange>>,
    ) -> Vec<crate::WindowSize> {
        recorded
            .lock()
            .iter()
            .filter_map(|change| match change {
                crate::settings::SettingChange::Store(crate::settings::Setting::WindowSize(
                    size,
                )) => Some(*size),
                _ => None,
            })
            .collect()
    }

    #[gpui::test]
    fn a_window_resized_just_before_it_leaves_keeps_its_size(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);
        let resized = gpui::size(gpui::px(WIDE), gpui::px(TALL - 40.0));
        let kept = crate::WindowSize::from_pixels(resized).expect("a size a window may keep");

        driven.root.update(&mut driven.cx, |root, cx| {
            root.remembered
                .update(cx, |remembered, _| remembered.remember_window_size(true));
        });
        driven.cx.simulate_resize(resized);
        driven.settle();

        assert_eq!(window_sizes_stored(&recorded), Vec::new());

        driven.root.update(&mut driven.cx, |root, cx| {
            root.keep_what_the_window_leaves(cx);
            root.settings_written = crate::settings::SettingsWriter::over(Arc::new(Ephemeral));
        });

        assert_eq!(window_sizes_stored(&recorded), vec![kept]);
    }

    #[gpui::test]
    fn a_window_size_already_kept_is_not_kept_again_as_the_window_leaves(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);
        let resized = gpui::size(gpui::px(WIDE), gpui::px(TALL - 40.0));
        let kept = crate::WindowSize::from_pixels(resized).expect("a size a window may keep");

        driven.root.update(&mut driven.cx, |root, cx| {
            root.remembered
                .update(cx, |remembered, _| remembered.remember_window_size(true));
        });
        driven.cx.simulate_resize(resized);
        driven.cx.advance_clock(WINDOW_SIZE_SETTLED_BY);
        driven.settle();
        stored_through_the_writer(&mut driven, &recorded);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.keep_what_the_window_leaves(cx);
            root.settings_written = crate::settings::SettingsWriter::over(Arc::new(Ephemeral));
        });

        assert_eq!(window_sizes_stored(&recorded), vec![kept]);
    }

    fn tab_remembered(driven: &mut Driven, remember: bool) {
        let root = driven.root.clone();

        driven.cx.update(|window, cx| {
            root.update(cx, |root, cx| root.remember_tab(remember, window, cx));
        });
        driven.settle();
    }

    #[gpui::test]
    fn a_tab_chosen_is_kept_while_tabs_are_remembered_and_forgotten_once_they_are_not(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);

        tab_remembered(&mut driven, true);
        driven.click("tab-albums");
        tab_remembered(&mut driven, false);
        driven.click("tab-artists");
        stored_through_the_writer(&mut driven, &recorded);

        let tabs: Vec<Option<Pane>> = recorded
            .lock()
            .iter()
            .filter_map(|change| match change {
                crate::settings::SettingChange::Store(crate::settings::Setting::LastTab(tab)) => {
                    Some(Some(*tab))
                }

                crate::settings::SettingChange::Forget(resonate_core::ConfigKey::LastTab) => {
                    Some(None)
                }

                _ => None,
            })
            .collect();

        assert_eq!(tabs, vec![Some(Pane::Tracks), Some(Pane::Albums), None]);
    }

    #[gpui::test]
    fn a_queue_selection_is_let_go_of_when_another_zone_is_shown(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let second = with_a_second_zone(&mut driven);

        zone_shown(&mut driven, ZoneId::FIRST);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_reach(Some(crate::views::reorder::Reach::at(Shift::Queue, 2)), cx);
            root.typed_ahead.update(cx, |typed, _| {
                typed.jumped_to(Some(crate::views::reorder::Reach::at(Shift::Queue, 2)));
            });
        });

        zone_shown(&mut driven, second);

        assert_eq!(driven.read(|root, cx| root.reach(cx).cloned()), None);
        assert_eq!(
            driven.read(|root, cx| root.typed_ahead.read(cx).landed_by_a_jump().cloned()),
            None
        );
    }

    #[gpui::test]
    fn a_pointer_at_rest_on_a_control_raises_its_hint(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let at = driven.centre_of("listen");

        driven.hover(at);
        driven.cx.advance_clock(HINT_SHOWN_BY);
        driven.settle();

        assert!(
            driven
                .cx
                .debug_bounds(crate::views::hint::HINT_PLATE)
                .is_some(),
            "the pointer at rest on a control raised no hint"
        );
    }

    #[gpui::test]
    fn a_hint_does_not_stand_over_the_sheet_its_own_control_opened(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let at = driven.centre_of("listen");

        driven.hover(at);
        driven.cx.simulate_click(at, Modifiers::none());
        driven.settle();
        driven.cx.advance_clock(HINT_SHOWN_BY);
        driven.settle();

        assert!(driven.read(|root, cx| root.listen.read(cx).is_open()));
        assert!(
            driven
                .cx
                .debug_bounds(crate::views::hint::HINT_PLATE)
                .is_none(),
            "a hint stands over the sheet its control opened"
        );
    }

    #[gpui::test]
    fn an_artist_cut_by_an_ellipsis_in_an_album_cell_leaves_no_gap_before_the_year(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged(
            "one.wav",
            1,
            &[
                (b"INAM", "Seabrook"),
                (b"IART", "Sölvi Ásgeirsdóttir Guðmundsdóttir Sveinsdóttir"),
                (b"IPRD", "Seabrook"),
                (b"ICRD", "1997"),
            ],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let album = library
            .albums(&resonate_library::AlbumQuery::default())
            .expect("the scanned albums")[0]
            .id;
        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-albums");
        driven.until(|root, cx| !root.library.read(cx).albums().is_empty());

        let link = driven.bounds_of(named("album-artist", album.get()));
        let artist = driven.read(|root, cx| {
            root.library.read(cx).albums()[0]
                .artist
                .clone()
                .expect("an album with an artist")
        });

        let drawn = driven.read(|_, cx| {
            crate::views::kit::cut_to_fit(
                gpui::SharedString::from(artist.clone()),
                link.size.width,
                crate::theme::ui(gpui::FontWeight::NORMAL),
                px(crate::theme::text_xs()),
                cx,
            )
        });
        let drawn_width = driven.read(|_, cx| {
            crate::views::kit::width_of(
                drawn.drawn(),
                &crate::theme::ui(gpui::FontWeight::NORMAL),
                px(crate::theme::text_xs()),
                cx,
            )
        });

        assert!(
            link.size.width - drawn_width < px(2.0),
            "the artist's link stands {:?} wide for text {:?} wide",
            link.size.width,
            drawn_width
        );
    }

    #[gpui::test]
    fn a_right_press_on_a_track_opens_its_menu_and_an_entry_does_what_it_says(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Time"]);
        let first = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .id;

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 2);

        driven.right_click(named("track", first.get()));

        assert!(
            driven.read(|root, cx| root.menu_is_open(cx)),
            "a right press opened no menu"
        );

        driven.click("menu-entry-2");

        assert!(
            driven.read(|root, cx| !root.menu_is_open(cx)),
            "the menu stayed open"
        );

        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);
    }

    #[gpui::test]
    fn a_right_or_shift_press_on_shuffle_opens_how_it_shuffles_and_a_plain_press_still_toggles(
        cx: &mut TestAppContext,
    ) {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
        let mut driven = Driven::open(cx, library);
        let smart = |driven: &mut Driven| {
            driven.read(|root, cx| root.player.read(cx).state().smart_shuffle)
        };
        let shuffled =
            |driven: &mut Driven| driven.read(|root, cx| root.player.read(cx).state().shuffle);

        driven.right_click("shuffle");

        assert!(
            driven.read(|root, cx| root.menu_is_open(cx)),
            "a right press opened no menu"
        );

        driven.click("menu-entry-4");
        driven.until(|root, cx| {
            root.player.read(cx).state().smart_shuffle.style
                == resonate_engine::ShuffleStyle::Albums
        });

        assert!(
            !shuffled(&mut driven),
            "choosing how it shuffles turned shuffle on"
        );

        driven.click_with(
            "shuffle",
            Modifiers {
                shift: true,
                ..Modifiers::none()
            },
        );

        assert!(
            driven.read(|root, cx| root.menu_is_open(cx)),
            "a shift press opened no menu"
        );

        driven.click("menu-entry-3");
        driven.until(|root, cx| {
            root.player.read(cx).state().smart_shuffle.style == resonate_engine::ShuffleStyle::Smart
        });

        assert!(smart(&mut driven).spreads_artists);
        assert!(!shuffled(&mut driven));

        driven.click("shuffle");
        driven.until(|root, cx| root.player.read(cx).state().shuffle);

        assert!(
            driven.read(|root, cx| !root.menu_is_open(cx)),
            "a plain press opened the menu"
        );
    }

    #[gpui::test]
    fn the_row_whose_menu_is_open_stays_lit_so_its_controls_do_not_vanish_under_the_scrim(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Time"]);
        let tracks = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks");
        let (first, second) = (tracks[0].id, tracks[1].id);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 2);

        let lit = |driven: &mut Driven, id: resonate_core::TrackId| {
            driven.read(|_, cx| crate::views::menu::lit_by_its_menu(("track", id.get()), cx))
        };

        let before = lit(&mut driven, first);

        driven.right_click(named("track", first.get()));

        let while_open = (lit(&mut driven, first), lit(&mut driven, second));

        driven.click("menu-entry-2");

        let after = lit(&mut driven, first);

        assert!(!before);
        assert_eq!(while_open, (true, false));
        assert!(!after);
    }

    #[gpui::test]
    fn the_play_in_a_tracks_menu_plays_the_listing_from_it_as_enter_does(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Time"]);
        let first = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .id;

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 2);

        driven.right_click(named("track", first.get()));
        driven.click("menu-entry-0");

        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);
    }

    #[gpui::test]
    fn the_play_in_a_playlists_menu_turns_shuffle_off_as_every_other_play_does(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);
        let playlist = library.create_playlist("Low Tide").expect("a playlist");

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.send(Command::SetShuffle(true), cx);
        });
        driven.until(|root, cx| root.player.read(cx).state().shuffle);

        driven.root.update(&mut driven.cx, |root, cx| {
            let menu = crate::views::playlists::playlist_menu(
                root,
                point(px(200.0), px(200.0)),
                playlist,
                false,
                cx,
            );

            root.open_a_menu(menu, cx);
        });
        driven.click("menu-entry-0");

        driven.until(|root, cx| !root.player.read(cx).state().shuffle);
    }

    #[derive(Default)]
    struct Ledger {
        asked: parking_lot::Mutex<usize>,
    }

    impl crate::Syncing for Ledger {
        fn shown(&self) -> crate::SyncShown {
            crate::SyncShown {
                devices: vec![crate::SyncedDevice {
                    id: "desk".to_owned(),
                    name: "Desk".to_owned(),
                    platform: crate::SyncedPlatform::Linux,
                    online: true,
                    nearby: false,
                    this: false,
                }],
                ..crate::SyncShown::default()
            }
        }

        fn force(&self) {}

        fn forget(&self, _: &str) -> bool {
            false
        }

        fn missing_from(&self, _: resonate_core::PlaylistId) -> usize {
            *self.asked.lock() += 1;
            2
        }

        fn fetch_missing(&self, _: resonate_core::PlaylistId, _: &str) {}

        fn keeps_songs_of(&self, _: resonate_core::PlaylistId) -> bool {
            *self.asked.lock() += 1;
            true
        }

        fn keep_songs_of(&self, _: resonate_core::PlaylistId, _: bool) {}

        fn handed_off(&self) -> Vec<crate::HandedOff> {
            Vec::new()
        }

        fn continue_from(&self, _: &str) -> crate::Continuing {
            crate::Continuing::default()
        }
    }

    #[gpui::test]
    fn a_playlists_menu_reads_the_ledger_off_the_windows_thread_and_opens_once_it_is_read(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = catalog();
        let playlist = library.create_playlist("Low Tide").expect("a playlist");

        let mut driven = Driven::opened_in(cx, library, &folder);
        let ledger = Arc::new(Ledger::default());
        let seam = Arc::clone(&ledger) as Arc<dyn crate::Syncing>;

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|app, _| app.syncing = Some(seam));
        });

        let asked_as_it_was_pressed = driven.root.update(&mut driven.cx, |root, cx| {
            let offers: std::rc::Rc<crate::views::menu::Offers> =
                std::rc::Rc::new(move |root, at, cx| {
                    crate::views::playlists::playlist_menu(root, at, playlist, false, cx)
                });

            root.open_what_is_offered(offers, point(px(200.0), px(200.0)), None, cx);
            (*ledger.asked.lock(), root.menu_is_open(cx))
        });

        driven.settle();

        let labels = driven.read(|root, cx| root.menu.read(cx).opened().map(Menu::labels));

        assert_eq!(asked_as_it_was_pressed, (0, false));
        assert_eq!(*ledger.asked.lock(), 2);

        let labels = labels.expect("the menu opened once the ledger was read");

        assert!(
            labels.iter().any(|label| label.contains("Desk")),
            "{labels:?}"
        );
        assert!(
            labels
                .iter()
                .any(|label| label == words::playlists::stop_keeping_its_songs()),
            "{labels:?}"
        );
    }

    fn the_menu<'a>(root: &'a RootView, cx: &'a gpui::App) -> Option<&'a Menu> {
        root.menu.read(cx).opened()
    }

    fn a_menu_stands(driven: &mut Driven) -> bool {
        driven.read(|root, cx| the_menu(root, cx).is_some())
    }

    fn the_menu_opened(driven: &mut Driven) -> Vec<String> {
        driven.read(|root, cx| {
            the_menu(root, cx)
                .map(Menu::labels)
                .unwrap_or_default()
                .into_iter()
                .filter(|label| !label.is_empty())
                .collect()
        })
    }

    fn the_panel_beneath_stands(driven: &mut Driven) -> bool {
        driven.settle();
        driven.cx.debug_bounds("menu-beneath-2-0").is_some()
    }

    fn going_somewhere(at: Point<Pixels>) -> Menu {
        Menu::at(at)
            .does(crate::icons::Icon::Albums, "Albums", |this, _, cx| {
                this.set_pane(Pane::Albums, cx);
            })
            .apart()
            .nests(crate::icons::Icon::Export, "Go", |menu| {
                menu.does(crate::icons::Icon::Queue, "Queue", |this, _, cx| {
                    this.set_pane(Pane::Queue, cx);
                })
                .does(
                    crate::icons::Icon::Inspector,
                    "Inspector",
                    |this, _, cx| {
                        this.set_pane(Pane::Inspector, cx);
                    },
                )
            })
    }

    fn opened_going_somewhere(driven: &mut Driven) {
        driven.root.update(&mut driven.cx, |root, cx| {
            root.open_a_menu(going_somewhere(point(px(200.0), px(200.0))), cx);
        });
        driven.settle();
    }

    fn two_copies_of_one_song(folder: &Folder) -> (Arc<Library>, TrackId) {
        for name in ["Slow Water.wav", "Slow Water again.wav"] {
            folder.tagged(
                name,
                1,
                &[
                    (b"INAM", "Slow Water"),
                    (b"IART", "Example Band"),
                    (b"IPRD", "Low Tide"),
                ],
            );
        }

        let library = catalog();

        Driven::scanned(&library, folder);

        let held = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
            .into_iter()
            .find(|track| track.alternatives > 0)
            .expect("one copy holds the other")
            .id;
        (library, held)
    }

    fn waiting_for_the_copies_of(track: TrackId) -> std::rc::Rc<crate::views::menu::Offers> {
        std::rc::Rc::new(
            move |root, at, cx| match root.library.read(cx).copies_held(track) {
                Some(copies) => Menu::at(at).does(
                    crate::icons::Icon::Tracks,
                    format!("{} copies", copies.len()),
                    |_, _, _| {},
                ),
                None => Menu::at(at).awaiting_the_copies_of(track),
            },
        )
    }

    #[gpui::test]
    fn a_tracks_menu_waits_for_its_other_copies_and_offers_them_once_read(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (library, held) = two_copies_of_one_song(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 1);

        driven.right_click(named("track", held.get()));

        let labels = the_menu_opened(&mut driven);
        let kept = driven.read(|root, cx| root.library.read(cx).copies_held(held).is_some());

        assert!(kept, "the copies read were not kept for the menu");
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Slow Water") && label.contains(".wav")),
            "{labels:?}"
        );
    }

    #[gpui::test]
    fn a_menu_held_back_opens_once_read_and_reads_again_at_the_next_opening(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (library, held) = two_copies_of_one_song(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        let at_the_press = driven.root.update(&mut driven.cx, |root, cx| {
            root.open_what_is_offered(
                waiting_for_the_copies_of(held),
                point(px(200.0), px(200.0)),
                None,
                cx,
            );
            (
                the_menu(root, cx).is_some(),
                root.library.read(cx).copies_held(held).is_some(),
            )
        });

        driven.settle();

        let once_read = the_menu_opened(&mut driven);

        driven.cx.simulate_keystrokes("escape");

        let closed = !a_menu_stands(&mut driven);
        let at_the_next_press = driven.root.update(&mut driven.cx, |root, cx| {
            root.open_what_is_offered(
                waiting_for_the_copies_of(held),
                point(px(200.0), px(200.0)),
                None,
                cx,
            );
            (
                the_menu(root, cx).is_some(),
                root.library.read(cx).copies_held(held).is_some(),
            )
        });

        driven.settle();

        assert_eq!(at_the_press, (false, false));
        assert_eq!(once_read, ["1 copies"]);
        assert!(closed);
        assert_eq!(at_the_next_press, (false, false));
        assert_eq!(the_menu_opened(&mut driven), ["1 copies"]);
    }

    #[gpui::test]
    fn a_menu_held_back_never_opens_over_a_pane_the_window_moved_to_while_it_was_read(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (library, held) = two_copies_of_one_song(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.open_what_is_offered(
                waiting_for_the_copies_of(held),
                point(px(200.0), px(200.0)),
                None,
                cx,
            );
            root.set_pane(Pane::Queue, cx);
        });
        driven.settle();

        let kept = driven.read(|root, cx| root.library.read(cx).copies_held(held).is_some());

        assert!(
            !a_menu_stands(&mut driven),
            "the menu opened over the queue"
        );
        assert!(kept, "what was read was not kept");
        assert_eq!(driven.read(|root, _| root.pane), Pane::Queue);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.open_what_is_offered(
                waiting_for_the_copies_of(held),
                point(px(200.0), px(200.0)),
                None,
                cx,
            );
            root.open_a_menu(going_somewhere(point(px(300.0), px(300.0))), cx);
        });
        driven.settle();

        assert_eq!(
            the_menu_opened(&mut driven),
            ["Albums", "Queue", "Inspector"],
            "a menu held back replaced the one opened after it"
        );
    }

    #[gpui::test]
    fn the_keys_walk_into_a_menu_beneath_and_back_out_and_escape_closes_it_last(
        cx: &mut TestAppContext,
    ) {
        let library = catalog();
        let mut driven = Driven::open(cx, library);

        opened_going_somewhere(&mut driven);
        driven.cx.simulate_keystrokes("down down right");

        let stepped_in = the_panel_beneath_stands(&mut driven);

        driven.cx.simulate_keystrokes("down left");

        let stepped_out = (
            the_panel_beneath_stands(&mut driven),
            a_menu_stands(&mut driven),
        );

        driven.cx.simulate_keystrokes("right escape");

        let backed_out = (
            the_panel_beneath_stands(&mut driven),
            a_menu_stands(&mut driven),
        );

        driven.cx.simulate_keystrokes("escape");

        let closed = a_menu_stands(&mut driven);

        assert!(stepped_in, "right opened nothing beneath");
        assert_eq!(stepped_out, (false, true));
        assert_eq!(backed_out, (false, true));
        assert!(!closed, "a second escape left the menu open");
        assert_eq!(driven.read(|root, _| root.pane), Pane::Tracks);

        opened_going_somewhere(&mut driven);
        driven.cx.simulate_keystrokes("down down right down enter");

        assert!(!a_menu_stands(&mut driven));
        assert_eq!(driven.read(|root, _| root.pane), Pane::Inspector);
    }

    #[gpui::test]
    fn a_menu_beneath_waits_for_the_pointer_crossing_to_it_before_closing(cx: &mut TestAppContext) {
        let library = catalog();
        let mut driven = Driven::open(cx, library);

        opened_going_somewhere(&mut driven);

        let nest = driven.centre_of("menu-entry-2");
        let plain = driven.centre_of("menu-entry-0");

        driven.hover(nest);

        let opened_by_resting = the_panel_beneath_stands(&mut driven);

        driven.hover(plain);

        let while_crossing = the_panel_beneath_stands(&mut driven);

        driven.cx.advance_clock(Duration::from_millis(300));

        let once_crossed = the_panel_beneath_stands(&mut driven);

        driven.hover(nest);
        driven.hover(plain);

        let beneath = driven.centre_of("menu-beneath-2-0");

        driven.hover(beneath);
        driven.cx.advance_clock(Duration::from_millis(300));

        let reached = the_panel_beneath_stands(&mut driven);

        driven.click("menu-beneath-2-1");

        assert!(opened_by_resting);
        assert!(
            while_crossing,
            "the panel closed before the pointer could reach it"
        );
        assert!(
            !once_crossed,
            "the panel stayed though the pointer rested elsewhere"
        );
        assert!(reached, "the panel closed under the pointer");
        assert!(!a_menu_stands(&mut driven));
        assert_eq!(driven.read(|root, _| root.pane), Pane::Inspector);
    }

    #[gpui::test]
    fn a_press_outside_an_open_menu_closes_it_and_does_nothing_else(cx: &mut TestAppContext) {
        let library = catalog();
        let mut driven = Driven::open(cx, library);

        opened_going_somewhere(&mut driven);

        let opened = a_menu_stands(&mut driven);

        driven.click_at(point(px(WIDE - 40.0), px(TALL / 2.0)));

        let after_a_press = a_menu_stands(&mut driven);

        opened_going_somewhere(&mut driven);
        driven.right_click_at(point(px(WIDE - 40.0), px(TALL / 2.0)));

        assert!(opened);
        assert!(!after_a_press, "a press outside left the menu open");
        assert!(
            !a_menu_stands(&mut driven),
            "a right press outside left the menu open"
        );
        assert_eq!(driven.read(|root, _| root.pane), Pane::Tracks);
    }

    fn playlist_holding_the_first_song(library: &Library) -> resonate_core::PlaylistId {
        let track = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
            .remove(0);
        let playlist = library.create_playlist("Low Tide").expect("a playlist");

        library
            .add_to_playlist(playlist, &[resonate_library::Cut::of(&track)])
            .expect("a row put in");
        playlist
    }

    #[gpui::test]
    fn the_play_in_a_playlists_menu_queues_what_the_playlist_holds(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);
        let playlist = playlist_holding_the_first_song(&library);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            let menu = crate::views::playlists::playlist_menu(
                root,
                point(px(200.0), px(200.0)),
                playlist,
                false,
                cx,
            );

            root.open_a_menu(menu, cx);
        });
        driven.click("menu-entry-0");

        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);
    }

    #[gpui::test]
    fn a_playlist_that_is_not_opened_is_read_off_the_windows_thread_and_an_opened_one_is_at_hand(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);
        let playlist = playlist_holding_the_first_song(&library);

        let mut driven = Driven::opened_in(cx, library, &folder);
        let seen = std::rc::Rc::new(std::cell::Cell::new(None));
        let ask = |driven: &mut Driven| {
            let seen = std::rc::Rc::clone(&seen);

            driven.root.update(&mut driven.cx, |root, cx| {
                root.with_playlist_entries(
                    crate::views::QueuePress::Adds,
                    playlist,
                    cx,
                    move |_, entries, _| {
                        seen.set(Some(entries.len()));
                    },
                );
            });
        };

        ask(&mut driven);

        assert_eq!(
            seen.get(),
            None,
            "the playlist was read on the window's thread"
        );

        let waiting = std::rc::Rc::clone(&seen);

        driven.until(move |_, _| waiting.get() == Some(1));

        seen.set(None);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Playlists, cx);
            root.show_playlist(Some(playlist), cx);
        });
        driven.until(|root, cx| root.library.read(cx).opened() == Some(playlist));
        ask(&mut driven);

        assert_eq!(seen.get(), Some(1), "an opened playlist was not at hand");
    }

    #[gpui::test]
    fn an_album_played_from_its_menu_is_queued_whole_whatever_the_search_listed(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[(b"INAM", "Slow Water"), (b"IPRD", "Low Tide")],
        );
        folder.tagged("one.wav", 1, &[(b"INAM", "One"), (b"IPRD", "Low Tide")]);

        let library = catalog();

        Driven::scanned(&library, &folder);

        let album = library
            .albums(&resonate_library::AlbumQuery::default())
            .expect("the albums read")[0]
            .id;
        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 2);
        driven.focus(|root| &root.typed.search);
        driven.cx.simulate_input("slow water");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 1);

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.plays_everything_in(Selection::Album(album), Placement::Queued, true, cx);
            });
        });

        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);
    }

    #[gpui::test]
    fn showing_another_playlist_forgets_the_order_kept_for_the_one_before(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);
        let kept = library.create_playlist("Kept").expect("a playlist");
        let other = library.create_playlist("Other").expect("a playlist");

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.show_playlist(Some(kept), cx);
            root.keep_in_order(kept, true, cx);
        });
        driven.settle();

        assert!(driven.read(|root, cx| root.orders(cx).keeping));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.show_playlist(Some(other), cx);
        });
        driven.settle();

        assert!(!driven.read(|root, cx| root.orders(cx).keeping));
    }

    #[gpui::test]
    fn the_menu_key_opens_the_reached_rows_menu_and_the_arrows_and_enter_press_an_entry(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Time"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 2);

        driven.cx.simulate_keystrokes("shift-f10");

        assert!(
            driven.read(|root, cx| !root.menu_is_open(cx)),
            "a menu opened with no row reached"
        );

        driven.cx.simulate_keystrokes("down menu");

        assert!(
            driven.read(|root, cx| root.menu_is_open(cx)),
            "the menu key opened no menu on the reached row"
        );

        driven.cx.simulate_keystrokes("down down enter");

        assert!(
            driven.read(|root, cx| !root.menu_is_open(cx)),
            "the menu stayed open"
        );

        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        driven.cx.simulate_keystrokes("shift-f10");

        assert!(
            driven.read(|root, cx| root.menu_is_open(cx)),
            "shift-f10 opened no menu on the reached row"
        );
    }

    fn tabbed_onto(driven: &mut Driven, named: &'static str) -> bool {
        const TAB_STOPS_AT_MOST: usize = 64;

        let root = driven.root.clone();
        let on_it = |driven: &mut Driven| {
            driven.cx.update(|window, cx| {
                root.read(cx)
                    .standing_controls
                    .at(named, cx)
                    .is_focused(window)
            })
        };
        (0..TAB_STOPS_AT_MOST).any(|_| {
            driven.cx.simulate_keystrokes("tab");
            on_it(driven)
        })
    }

    fn tabbed_onto_the_pane(driven: &mut Driven, named: &'static str) -> bool {
        const TAB_STOPS_AT_MOST: usize = 64;

        let root = driven.root.clone();
        let on_it = |driven: &mut Driven| {
            driven
                .cx
                .update(|window, cx| root.read(cx).controls.at(named, cx).is_focused(window))
        };
        (0..TAB_STOPS_AT_MOST).any(|_| {
            driven.cx.simulate_keystrokes("tab");
            on_it(driven)
        })
    }

    #[gpui::test]
    fn tab_reaches_a_headings_play_and_enter_presses_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 1);

        assert!(
            tabbed_onto_the_pane(&mut driven, "play-all"),
            "tab never reached the heading's Play"
        );

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);
    }

    #[gpui::test]
    fn a_track_is_favoured_from_its_menu_alone_and_its_star_is_no_button(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);
        let track = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .id;

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 1);

        let favoured = |root: &RootView, cx: &gpui::App| {
            let library = root.library.read(cx);
            library
                .tracks()
                .iter()
                .any(|row| library.favours_track(row))
        };
        let row = driven.bounds_of(named("track", track.get()));

        driven.hover(row.center());

        assert!(driven.cx.debug_bounds("track-favourite-0").is_none());

        driven.right_click(named("track", track.get()));

        let offered = driven
            .read(|root, cx| {
                root.menu
                    .read(cx)
                    .opened()?
                    .offering(crate::words::menu::favour())
            })
            .expect("the menu offers the favourite");
        let crate::views::menu::Offered::Here(at) = offered else {
            panic!("the favourite is an entry of its own");
        };

        driven.click(named("menu-entry", at));
        driven.until(favoured);
        driven.click("track-favourite-0");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        assert!(driven.read(favoured));
    }

    #[gpui::test]
    fn a_favourite_song_wears_its_star_among_the_tracks_and_not_among_the_favourites(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);
        let track = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .id;

        library
            .favour(resonate_library::Favoured::Track(track), true)
            .expect("a favourite kept");

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until_drawn("track-favourite-0");
        driven.click("tab-favourites");
        driven.until(|root, _| root.pane == Pane::Favourites);
        driven.until_drawn(named("track", track.get()));

        assert!(
            driven.cx.debug_bounds("track-favourite-0").is_none(),
            "a song among the favourites is starred as one"
        );
    }

    #[gpui::test]
    fn a_mark_opening_a_menu_where_pressed_opens_it_from_the_keyboard_too(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);
        let playlist = library.create_playlist("Low Tide").expect("a playlist");

        let mut driven = Driven::opened_in(cx, library, &folder);

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.set_pane(Pane::Playlists, cx);
                root.show_playlist(Some(playlist), cx);
            });
        });
        driven.until(|root, cx| root.library.read(cx).opened() == Some(playlist));

        assert!(
            tabbed_onto_the_pane(&mut driven, "more-of-the-playlist"),
            "tab never reached the playlist's menu mark"
        );

        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert!(
            driven.read(|root, cx| root.menu_is_open(cx)),
            "enter opened no menu"
        );
    }

    fn pressed_and_released(driven: &mut Driven, key: &'static str) {
        let keystroke = gpui::Keystroke::parse(key).expect("a key to press");

        driven.cx.simulate_keystrokes(key);
        driven.cx.simulate_event(gpui::KeyUpEvent { keystroke });
        driven.settle();
    }

    #[gpui::test]
    fn enter_pressed_and_released_on_next_skips_one_song_not_two(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let files = [
            folder.tone("one.wav", 5),
            folder.tone("two.wav", 5),
            folder.tone("three.wav", 5),
        ];
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.play(&files);

        let queue = driven.queue();

        assert!(
            tabbed_onto(&mut driven, "next"),
            "tab never reached the next button"
        );

        pressed_and_released(&mut driven, "enter");
        driven.until(|root, cx| {
            root.player
                .read(cx)
                .state()
                .current
                .is_some_and(|current| current.id != queue[0])
        });

        let current = driven.read(|root, cx| root.player.read(cx).state().current.map(|c| c.id));

        assert_eq!(current, Some(queue[1]), "one press of next skipped two");
    }

    #[gpui::test]
    fn a_rail_holding_the_caret_moves_with_the_arrows(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let file = folder.tone("tone.wav", 1);
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.play(&[file]);

        let before = driven.read(|root, cx| root.player.read(cx).state().volume);

        assert!(
            tabbed_onto(&mut driven, "volume"),
            "tab never reached the volume rail"
        );

        driven.cx.simulate_keystrokes("left");
        driven.until(|root, cx| root.player.read(cx).state().volume < before);
    }

    #[gpui::test]
    fn tab_reaches_the_transport_buttons_and_the_sidebar_and_enter_presses_them(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 1);

        assert!(
            tabbed_onto(&mut driven, "queue"),
            "tab never reached the queue button"
        );

        driven.cx.simulate_keystrokes("enter");

        assert!(
            driven.read(|root, _| root.pane == Pane::Queue),
            "enter on the queue button did not open the queue"
        );

        assert!(
            tabbed_onto(&mut driven, Pane::Albums.label()),
            "tab never reached the sidebar's albums"
        );

        driven.cx.simulate_keystrokes("enter");

        assert!(
            driven.read(|root, _| root.pane == Pane::Albums),
            "enter on the sidebar's albums did not open them"
        );
    }

    #[gpui::test]
    fn tab_reaches_the_sleep_timer_and_enter_opens_its_menu_and_sets_a_timer(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let files = [folder.tone("one.wav", 5)];
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.play(&files);

        assert!(
            tabbed_onto(&mut driven, "playback-options"),
            "tab never reached the sleep timer"
        );

        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert!(
            driven.read(|root, cx| root.menu_is_open(cx)),
            "enter opened no menu on the sleep timer"
        );

        driven.cx.simulate_keystrokes("up enter enter");
        driven.until(|root, cx| root.player.read(cx).state().sleeping.is_some());

        assert!(driven.read(|root, cx| !root.menu_is_open(cx)));
    }

    fn speeds_stored(
        recorded: &parking_lot::Mutex<Vec<crate::settings::SettingChange>>,
    ) -> Vec<resonate_core::Speed> {
        recorded
            .lock()
            .iter()
            .filter_map(|change| match change {
                crate::settings::SettingChange::Store(crate::settings::Setting::Speed(speed)) => {
                    Some(*speed)
                }

                _ => None,
            })
            .collect()
    }

    #[gpui::test]
    fn tab_reaches_the_speed_control_and_a_speed_chosen_plays_and_is_kept_as_the_first_zones(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let files = [folder.tone("one.wav", 5)];
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        let recorded = recording_what_is_stored(&mut driven);

        driven.play(&files);

        assert!(
            tabbed_onto(&mut driven, "playback-options"),
            "tab never reached the speed control"
        );

        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert!(
            driven.read(|root, cx| root.menu_is_open(cx)),
            "enter opened no menu on the speed control"
        );

        driven.cx.simulate_keystrokes("down enter enter");
        driven.until(|root, cx| !root.player.read(cx).state().speed.chosen.is_normal());
        stored_through_the_writer(&mut driven, &recorded);

        let chosen = driven.read(|root, cx| root.player.read(cx).state().speed.chosen.speed);

        assert!(driven.read(|root, cx| !root.menu_is_open(cx)));
        assert_eq!(speeds_stored(&recorded), vec![chosen]);
    }

    #[gpui::test]
    fn the_speed_menu_offers_the_basic_speeds_and_a_custom_rail_whose_speed_is_kept(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let files = [folder.tone("one.wav", 5)];
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        let recorded = recording_what_is_stored(&mut driven);

        driven.play(&files);

        assert!(tabbed_onto(&mut driven, "playback-options"));

        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        let presets: Vec<String> = resonate_core::Speed::PRESETS
            .into_iter()
            .map(crate::format::speed)
            .collect();
        let labels = driven.read(|root, cx| root.menu.read(cx).opened().map(Menu::labels));
        let labels = labels.expect("enter opened no menu on the speed control");

        let nested = labels
            .windows(presets.len())
            .any(|offered| offered == presets);

        assert_eq!(labels[0], words::transport::speed());
        assert!(nested, "{labels:?}");
        assert!(driven.read(|root, cx| root.menu.read(cx).opened().is_some_and(Menu::slides)));

        let custom = resonate_core::Speed::from_hundredths(135).expect("a speed in range");
        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.set_a_custom_speed(custom, cx));
        });
        driven.until(|root, cx| root.player.read(cx).state().speed.chosen.speed == custom);
        stored_through_the_writer(&mut driven, &recorded);

        assert!(
            driven.read(|root, cx| root.menu.read(cx).opened().is_some_and(Menu::slides)),
            "the speed menu closed under the custom rail"
        );
        assert_eq!(speeds_stored(&recorded), vec![custom]);
    }

    #[gpui::test]
    fn a_speed_chosen_in_a_second_zone_is_never_kept_as_the_first_zones(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);
        let second = with_a_second_zone(&mut driven);
        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.set_speed(resonate_core::Speed::FASTEST, cx)
            });
        });
        driven.until(|root, cx| !root.player.read(cx).state().speed.chosen.is_normal());
        stored_through_the_writer(&mut driven, &recorded);

        assert_eq!(driven.read(|root, cx| root.zone_shown(cx)), second);
        assert_eq!(speeds_stored(&recorded), Vec::new());
    }

    fn sing_alongs_stored(
        recorded: &parking_lot::Mutex<Vec<crate::settings::SettingChange>>,
    ) -> Vec<bool> {
        recorded
            .lock()
            .iter()
            .filter_map(|change| match change {
                crate::settings::SettingChange::Store(crate::settings::Setting::SingAlong(on)) => {
                    Some(*on)
                }

                _ => None,
            })
            .collect()
    }

    fn lyrics_shown(driven: &mut Driven) {
        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Lyrics, cx);
        });
    }

    #[gpui::test]
    fn the_lyrics_pane_switches_sing_along_on_and_keeps_it_as_the_first_zones(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let files = [folder.tone("one.wav", 5)];
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        let recorded = recording_what_is_stored(&mut driven);

        driven.play(&files);
        lyrics_shown(&mut driven);
        driven.until_drawn("sing-along");
        driven.click("sing-along");
        driven.until(|root, cx| root.player.read(cx).state().sing_along.chosen);
        stored_through_the_writer(&mut driven, &recorded);

        assert_eq!(sing_alongs_stored(&recorded), vec![true]);
        assert!(driven.cx.debug_bounds("sing-along-refused").is_none());

        driven.click("sing-along");
        driven.until(|root, cx| !root.player.read(cx).state().sing_along.chosen);
    }

    #[gpui::test]
    fn sing_along_switched_in_a_second_zone_is_never_kept_as_the_first_zones(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        let recorded = recording_what_is_stored(&mut driven);
        let second = with_a_second_zone(&mut driven);
        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.set_sing_along(true, cx));
        });
        driven.until(|root, cx| root.player.read(cx).state().sing_along.chosen);
        stored_through_the_writer(&mut driven, &recorded);

        assert_eq!(driven.read(|root, cx| root.zone_shown(cx)), second);
        assert!(sing_alongs_stored(&recorded).is_empty());
    }

    #[gpui::test]
    fn tab_reaches_a_lyric_line_and_enter_opens_a_menu_to_copy_it_or_play_from_it(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let files = [folder.tone("one.wav", 5)];

        std::fs::write(
            folder.path().join("one.lrc"),
            "[00:00.50]first words\n[00:03.00]second words\n",
        )
        .expect("a sidecar beside the track");

        let mut driven = Driven::singing(cx, catalog(), &folder);

        driven.play(&files);

        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.set_pane(Pane::Lyrics, cx)));
        driven.until(|root, cx| root.lyrics.read(cx).text().len() == 2);

        assert!(
            tabbed_onto_the_pane(&mut driven, "lyric-1"),
            "tab never reached the second lyric line"
        );

        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert!(
            driven.read(|root, cx| root.menu_is_open(cx)),
            "enter opened no menu on the lyric line"
        );

        let sought = driven.read(|root, cx| root.player.read(cx).state().seeks);

        driven.cx.simulate_keystrokes("down down down enter");
        driven.settle();

        assert!(driven.read(|root, cx| !root.menu_is_open(cx)));

        driven.until(|root, cx| root.player.read(cx).state().seeks != sought);
    }

    #[gpui::test]
    fn a_lyric_line_clicked_seeks_without_keeping_the_caret_that_would_hold_it_lit(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let files = [folder.tone("one.wav", 5)];

        std::fs::write(
            folder.path().join("one.lrc"),
            "[00:00.50]first words\n[00:03.00]second words\n",
        )
        .expect("a sidecar beside the track");

        let mut driven = Driven::singing(cx, catalog(), &folder);

        driven.play(&files);

        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.set_pane(Pane::Lyrics, cx)));
        driven.until(|root, cx| root.lyrics.read(cx).text().len() == 2);
        driven.settle();

        let sought = driven.read(|root, cx| root.player.read(cx).state().seeks);

        driven.click("lyric-0");
        driven.until(|root, cx| root.player.read(cx).state().seeks != sought);

        let held = driven.cx.update(|window, cx| {
            let root = root.read(cx);
            (0..2).any(|line| {
                root.controls
                    .at(format!("lyric-{line}"), cx)
                    .is_focused(window)
            })
        });

        assert!(
            !held,
            "a clicked lyric line kept the caret and stays lit once sung"
        );
    }

    #[gpui::test]
    fn tabbing_down_an_unsynced_sheet_keeps_the_line_reached_in_view(cx: &mut TestAppContext) {
        const LINES: usize = 40;
        const TABS: usize = 90;

        let folder = Folder::new();
        let files = [folder.tone("one.wav", 5)];
        let sheet: String = (0..LINES).map(|n| format!("words of line {n}\n")).collect();

        std::fs::write(folder.path().join("one.lrc"), sheet).expect("a sidecar beside the track");

        let mut driven = Driven::singing(cx, catalog(), &folder);

        driven.play(&files);

        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.set_pane(Pane::Lyrics, cx)));
        driven.until(|root, cx| root.lyrics.read(cx).text().len() == LINES);
        driven.settle();

        let mut deepest = 0;

        for _ in 0..TABS {
            driven.cx.simulate_keystrokes("tab");
            driven.settle();

            let reached = driven.cx.update(|window, cx| {
                let root = root.read(cx);
                (0..LINES).find(|line| {
                    root.controls
                        .at(format!("lyric-{line}"), cx)
                        .is_focused(window)
                })
            });
            let Some(line) = reached else {
                continue;
            };

            deepest = deepest.max(line);

            let (seen, drawn) = driven.read(|root, cx| {
                let model = root.lyrics.read(cx);
                let pane = model.scroll().bounds();
                let drawn = model
                    .scroll()
                    .bounds_for_item(line)
                    .expect("a line is drawn");

                let top = drawn.top() + model.scroll().offset().y;
                let bottom = drawn.bottom() + model.scroll().offset().y;
                (pane, (top, bottom))
            });

            assert!(
                drawn.0 >= seen.top() && drawn.1 <= seen.bottom(),
                "line {line} was reached by tab but stands outside the pane"
            );
        }

        assert!(
            deepest > LINES / 2,
            "tab only got as far as line {deepest} of {LINES}"
        );
    }

    fn first_lyric_line(root: &RootView, cx: &gpui::App) -> Option<gpui::SharedString> {
        root.lyrics.read(cx).text().first().cloned()
    }

    #[gpui::test]
    fn a_queue_replaced_by_another_whose_song_is_as_long_shows_the_new_songs_lyrics(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let old = [folder.tone("old.wav", 5)];
        let new = [folder.tone("new.wav", 5)];

        std::fs::write(folder.path().join("old.lrc"), "[00:00.50]the old words\n")
            .expect("a sidecar beside the old track");
        std::fs::write(folder.path().join("new.lrc"), "[00:00.50]the new words\n")
            .expect("a sidecar beside the new track");

        let mut driven = Driven::singing(cx, catalog(), &folder);

        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.set_pane(Pane::Lyrics, cx)));
        driven.play(&old);
        driven.until(|root, cx| first_lyric_line(root, cx).as_deref() == Some("the old words"));

        driven.play(&new);
        driven.until(|root, cx| first_lyric_line(root, cx).as_deref() == Some("the new words"));
    }

    #[gpui::test]
    fn a_track_can_be_taken_out_from_the_queue_menu_but_the_tracks_menu_has_no_remove_command(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Time"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 2);

        let root = driven.root.clone();
        let (kept, second) = driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                let listing = root.library.read(cx).listing();

                root.play_the_listing_from(&listing.whole(), 0, cx);
                (listing[0].id, listing[1].id)
            })
        });

        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        driven.right_click(named("track", second.get()));

        let labels = menu_labels(&mut driven);

        assert!(labels.iter().any(|label| label == words::menu::play()));
        assert!(!labels.iter().any(|label| label == words::menu::take_out()));

        driven.cx.simulate_keystrokes("escape");

        let queued = driven.read(|root, cx| root.player.read(cx).queue()[1].id);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(crate::Pane::Queue, cx);
        });
        driven.right_click(named("queued", queued.get()));
        pressed_in_the_menu(&mut driven, words::menu::take_out());
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        assert_eq!(driven.queue(), vec![kept]);
    }

    #[gpui::test]
    fn a_track_queued_twice_is_taken_out_of_both_places_at_once_and_put_back_in_two_steps(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let one = folder.tone("one.wav", 1);
        let two = folder.tone("two.wav", 1);
        let three = folder.tone("three.wav", 1);
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.play(&[one, two.clone(), three, two.clone()]);

        let before = driven.queue();

        assert_eq!(before.len(), 4);

        let root = driven.root.clone();
        let location = MediaLocation::local(&two);

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.take_out_of_the_queue(&location, None, cx);
            })
        });
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(driven.queue(), vec![before[0], before[2]]);

        for _ in 0..2 {
            let put = driven.cx.update(|_, cx| {
                root.update(cx, |root, cx| {
                    let queued = root.player.read(cx).queue().len();
                    root.put_the_queue_back(cx).then_some(queued)
                })
            });
            let queued = put.expect("a step was left to put back");

            driven.until(|root, cx| root.player.read(cx).queue().len() > queued);
        }

        let restored: Vec<TrackId> = driven.queue();

        assert_eq!(restored.len(), 4);
        assert_eq!(restored[0], before[0]);
        assert_eq!(restored[2], before[2]);
    }

    #[gpui::test]
    fn playing_a_track_row_takes_a_playlists_mark_off_the_queue(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Time"]);
        let playlist = library.create_playlist("Mix").expect("a playlist is made");

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 2);

        let root = driven.root.clone();
        let marked = QueueStamp::default();

        let held = driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.library.update(cx, |library, _| {
                    library.set_playing_playlist(Some(Playing {
                        playlist,
                        queue: marked,
                    }));
                });

                let before = root.library.read(cx).playing_playlist(marked);
                let listing = root.library.read(cx).listing();

                root.play_the_listing_from(&listing.whole(), 0, cx);
                (before, root.library.read(cx).playing_playlist(marked))
            })
        });

        assert_eq!(held, (Some(playlist), None));
    }

    #[gpui::test]
    fn a_row_played_from_a_listing_read_in_part_queues_the_whole_listing_from_that_row(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time"]);
        let mut every: Vec<TrackId> = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
            .iter()
            .map(|track| track.id)
            .collect();

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 3);

        let root = driven.root.clone();
        let first = driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                let listing = root.library.read(cx).listing();

                root.play_the_listing_from(&listing.whole()[1..2], 0, cx);
                listing[1].id
            })
        });

        driven.until(|root, cx| root.player.read(cx).queue().len() == 3);

        let mut queued = driven.queue();
        let at = driven.read(|root, cx| root.player.read(cx).state().queue_position);

        assert_eq!(at.and_then(|at| queued.get(at)), Some(&first));

        queued.sort_unstable();
        every.sort_unstable();

        assert_eq!(queued, every);
    }

    fn two_playlists_of_a_song_each(
        folder: &Folder,
    ) -> (Arc<Library>, [(resonate_core::PlaylistId, TrackId); 2]) {
        folder.tone("Slow Water.wav", 1);
        folder.tone("Money.wav", 1);

        let library = catalog();

        Driven::scanned(&library, folder);

        let tracks = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks");
        let held = [0, 1].map(|at| {
            let playlist = library
                .create_playlist(&format!("Playlist {at}"))
                .expect("a playlist");

            library
                .add_to_playlist(playlist, &[resonate_library::Cut::of(&tracks[at])])
                .expect("a row put in");

            (playlist, tracks[at].id)
        });

        (library, held)
    }

    fn landed(driven: &mut Driven) -> Vec<TrackId> {
        driven.until(|root, cx| {
            root.every_press_has_landed(cx) && !root.player.read(cx).queue().is_empty()
        });
        thread::sleep(PATIENCE / 100);
        driven.settle();

        driven.queue()
    }

    #[gpui::test(iterations = 6)]
    fn a_playlist_played_after_another_is_what_plays_however_their_reads_finish(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (library, [(first, _), (second, after)]) = two_playlists_of_a_song_each(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.play_the_playlist(first, cx);
            root.shuffle_the_playlist(second, cx);
        });

        assert_eq!(landed(&mut driven), [after]);
    }

    #[gpui::test(iterations = 6)]
    fn playlists_played_together_after_a_playlist_are_what_plays(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (library, [(first, _), (second, after)]) = two_playlists_of_a_song_each(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.play_the_playlist(first, cx);
            root.queue_the_playlists(vec![second], Placement::Queued, true, cx);
        });

        assert_eq!(landed(&mut driven), [after]);
    }

    #[gpui::test]
    fn an_opened_playlist_played_is_not_replaced_by_one_still_being_read(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (library, [(closed, _), (opened, after)]) = two_playlists_of_a_song_each(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Playlists, cx);
            root.show_playlist(Some(opened), cx);
        });
        driven.until(|root, cx| root.library.read(cx).opened() == Some(opened));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.play_the_playlist(closed, cx);
            root.play_the_playlist(opened, cx);
        });

        assert_eq!(landed(&mut driven), [after]);
    }

    #[gpui::test]
    fn playlists_added_to_the_queue_one_after_another_are_all_added(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (library, [(first, one), (second, other)]) = two_playlists_of_a_song_each(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.queue_the_playlist(first, Placement::Queued, cx);
            root.queue_the_playlists(vec![second], Placement::Queued, false, cx);
        });
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        let queued = driven.queue();

        assert!(queued.contains(&one) && queued.contains(&other));
    }

    fn two_albums_of_a_song_each(
        folder: &Folder,
    ) -> (Arc<Library>, [(crate::Selection, TrackId); 2]) {
        for (file, title, album) in [
            ("01.wav", "Slow Water", "Low Tide"),
            ("02.wav", "Money", "High Tide"),
        ] {
            folder.tagged(
                file,
                1,
                &[
                    (b"INAM", title),
                    (b"IPRD", album),
                    (b"IART", "Example Band"),
                ],
            );
        }

        let library = catalog();

        Driven::scanned(&library, folder);

        let tracks = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks");
        let held = ["Slow Water", "Money"].map(|title| {
            let track = tracks
                .iter()
                .find(|track| track.title == title)
                .expect("a scanned track of that title");

            (
                crate::Selection::Album(track.album_id.expect("an album the tags named")),
                track.id,
            )
        });

        (library, held)
    }

    fn all_landed(driven: &mut Driven, rows: usize) -> Vec<TrackId> {
        driven.until(|root, cx| {
            root.every_press_has_landed(cx) && root.player.read(cx).queue().len() == rows
        });
        thread::sleep(PATIENCE / 100);
        driven.settle();

        driven.queue()
    }

    #[gpui::test(iterations = 4)]
    fn two_albums_added_one_after_the_other_both_land_in_the_order_pressed(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (library, [(low, slow), (high, money)]) = two_albums_of_a_song_each(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.plays_everything_in(low, Placement::Queued, false, cx);
            root.plays_everything_in(high, Placement::Queued, false, cx);
        });

        assert_eq!(all_landed(&mut driven, 2), [slow, money]);
    }

    #[gpui::test(iterations = 4)]
    fn an_addition_pressed_while_a_play_is_being_read_lands_after_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (library, [(low, slow), (_, money)]) = two_albums_of_a_song_each(&folder);

        let in_hand = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
            .into_iter()
            .filter(|track| track.id == money)
            .collect::<Vec<_>>();

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.plays_everything_in(low, Placement::Queued, true, cx);
            root.queue(&crate::views::listed(&in_hand), Placement::Queued, cx);
        });

        assert_eq!(all_landed(&mut driven, 2), [slow, money]);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).state().queue_position),
            Some(0),
            "the addition took over from the play"
        );
    }

    #[gpui::test(iterations = 4)]
    fn a_song_played_at_once_is_not_replaced_by_a_play_still_being_read(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (library, [(low, _), (_, money)]) = two_albums_of_a_song_each(&folder);

        let in_hand = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
            .into_iter()
            .filter(|track| track.id == money)
            .collect::<Vec<_>>();

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.plays_everything_in(low, Placement::Queued, true, cx);
            root.play(&in_hand, 0, cx);
        });

        assert_eq!(all_landed(&mut driven, 1), [money]);
    }

    #[gpui::test]
    fn a_press_on_one_zone_leaves_what_another_is_still_reading(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (library, [(low, _), (high, _)]) = two_albums_of_a_song_each(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        let root = driven.root.clone();
        let second = driven.a_second_zone_behind_the_first();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.plays_everything_in(low, Placement::Queued, true, cx);
                root.show_zone(second, cx);
                root.plays_everything_in(high, Placement::Queued, true, cx);
            });
        });
        driven.until(|root, cx| root.every_press_has_landed(cx));
        thread::sleep(PATIENCE / 100);
        driven.settle();

        assert_eq!(driven.queued_on(resonate_core::ZoneId::FIRST), 1);
        assert_eq!(driven.queued_on(second), 1);
    }

    fn announced_to_a_reader(driven: &mut Driven) -> Option<String> {
        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                crate::views::spoken::listened_to(true);
                root.keep_the_announcements(cx);

                let said = root
                    .announcement(cx)
                    .as_ref()
                    .and_then(crate::views::spoken::node_of)
                    .and_then(|node| node.label().map(str::to_owned));

                crate::views::spoken::listened_to(false);
                said
            })
        })
    }

    #[gpui::test]
    fn a_reader_is_told_how_many_songs_a_search_matched_and_nothing_once_it_stops_listening(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.focus(|root| &root.typed.search);
        driven.cx.simulate_input("time");
        driven.until(|root, cx| !root.library.read(cx).is_reading_the_search());

        let matched = driven.read(|root, cx| root.matches_said(cx).map(|said| said.to_string()));
        let told = announced_to_a_reader(&mut driven);

        let root = driven.root.clone();
        let standing_unheard = driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.keep_the_announcements(cx);
                root.announcement(cx).is_some()
            })
        });

        assert!(matched.is_some(), "a search in front said no count");
        assert_eq!(told, matched);
        assert!(
            !standing_unheard,
            "an announcement stood once no reader listened"
        );
    }

    fn a_playlist_picked_for(root: &RootView, cx: &gpui::App) -> bool {
        root.sheets.read(cx).adding().is_some()
    }

    #[gpui::test]
    fn the_playlist_picker_puts_a_track_into_the_playlist_pressed(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);
        let track = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .id;
        let playlist = library.create_playlist("Low Tide").expect("a playlist");

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 1);

        driven.right_click(named("track", track.get()));
        pressed_in_the_menu(&mut driven, words::menu::add_to_playlist());

        assert!(
            driven.read(a_playlist_picked_for),
            "Add to playlist opened no picker"
        );

        driven.click(named("picker", playlist.get()));

        assert!(!driven.read(a_playlist_picked_for));

        let began = Instant::now();

        while library
            .playlist_entries(playlist, None)
            .expect("the playlist's rows")
            .is_empty()
        {
            assert!(began.elapsed() < PATIENCE, "the row never landed");

            driven.settle();
            thread::sleep(FRAME);
        }
    }

    #[gpui::test]
    fn a_track_dragged_onto_the_queue_button_is_queued_and_an_album_onto_a_pinned_playlist_fills_it(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[(b"INAM", "Slow Water"), (b"IPRD", "Low Tide")],
        );
        folder.tagged(
            "one.wav",
            1,
            &[(b"INAM", "Paper Boats"), (b"IPRD", "Low Tide")],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let tracks = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks");
        let album = library
            .albums(&resonate_library::AlbumQuery::default())
            .expect("the albums read")[0]
            .id;
        let playlist = library.create_playlist("Drives").expect("a playlist");

        library
            .pin_playlist(playlist, true)
            .expect("the playlist pinned");

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 2);

        let from = driven.centre_of(named("track", tracks[1].id.get()));
        let onto = driven.centre_of("queue");

        driven.drag(from, onto);
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue()[0].location.clone()),
            tracks[1].location
        );

        driven.click("tab-albums");

        let from = driven.centre_of(named("album", album.get()));
        let onto = driven.centre_of(named("pinned-playlist", playlist.get()));

        driven.drag(from, onto);

        let began = Instant::now();

        while library
            .playlist_entries(playlist, None)
            .expect("the playlist's rows")
            .len()
            < 2
        {
            assert!(began.elapsed() < PATIENCE, "the album never landed");

            driven.settle();
            thread::sleep(FRAME);
        }
    }

    #[gpui::test]
    fn a_track_dragged_out_of_the_reach_it_stands_in_carries_the_whole_reach(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 3);

        let listing = driven.read(|root, cx| root.library.read(cx).listing());

        driven.cx.simulate_keystrokes("down shift-down");
        driven.settle();

        let from = driven.centre_of(named("track", listing[0].id.get()));
        let onto = driven.centre_of("queue");

        driven.drag(from, onto);
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        let queued: Vec<_> = driven.read(|root, cx| {
            root.player
                .read(cx)
                .queue()
                .iter()
                .map(|item| item.location.clone())
                .collect()
        });

        assert_eq!(
            queued,
            [listing[0].location.clone(), listing[1].location.clone()]
        );
    }

    #[gpui::test]
    fn a_queued_row_dragged_below_another_is_played_after_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let files = [
            folder.tone("one.wav", 1),
            folder.tone("two.wav", 1),
            folder.tone("three.wav", 1),
        ];
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.play(&files);
        driven.click("queue");

        let before = driven.queue();

        assert_eq!(before.len(), 3);

        let from = driven.centre_of(named("queued", before[1].get()));
        let onto = driven.bounds_of(named("queued", before[2].get()));

        driven.drag(
            from,
            point(onto.center().x, onto.origin.y + onto.size.height * 0.75),
        );

        driven.until(|root, cx| {
            let now: Vec<TrackId> = root
                .player
                .read(cx)
                .queue()
                .iter()
                .map(|item| item.id)
                .collect();
            now == [before[0], before[2], before[1]]
        });
    }

    fn queue_scrolled(driven: &mut Driven) -> Pixels {
        driven.read(|root, cx| root.queue.read(cx).rows().0.borrow().base_handle.offset().y)
    }

    fn a_queue_row(driven: &mut Driven, queued: &[TrackId]) -> Pixels {
        let drawn: Vec<_> = queued
            .iter()
            .filter_map(|id| driven.cx.debug_bounds(named("queued", id.get())))
            .collect();

        let last = drawn.len() - 1;

        drawn[last].origin.y - drawn[last - 1].origin.y
    }

    fn the_queue_runs_past_its_room_by(driven: &mut Driven) -> Pixels {
        driven.read(|root, cx| {
            let rows = root.queue.read(cx).rows();
            let size = rows.0.borrow().last_item_size;
            let size = size.expect("a queue list that was drawn");

            size.contents.height - size.item.height
        })
    }

    const A_CREEPING_STEP: Duration = Duration::from_millis(60);

    fn held_for(driven: &mut Driven, steps: u32) {
        for _ in 0..steps {
            driven.cx.advance_clock(A_CREEPING_STEP);
            driven.settle();
        }
    }

    #[gpui::test]
    fn a_row_held_at_the_top_of_a_scrolled_queue_creeps_it_up_until_it_leaves_the_band(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let files: Vec<PathBuf> = (0..30)
            .map(|nth| folder.tone(&format!("song {nth}.wav"), 1))
            .collect();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.cx.simulate_resize(size(px(WIDE), px(600.0)));
        driven.play(&files);
        driven.click("queue");

        let queued = driven.queue();
        let listed =
            driven.read(|root, cx| root.queue.read(cx).rows().0.borrow().base_handle.bounds());
        let middle = listed.center();
        let move_to = |driven: &mut Driven, at: Point<Pixels>| {
            driven
                .cx
                .simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
            driven.settle();
        };

        driven.scroll_at(middle, 200.0);

        let scrolled = queue_scrolled(&mut driven);
        let held = queued
            .iter()
            .filter_map(|id| driven.cx.debug_bounds(named("queued", id.get())))
            .find(|bounds| bounds.contains(&middle))
            .expect("a queued row under the middle of the list")
            .center();

        assert!(scrolled < px(0.0), "the wheel never scrolled the queue");

        driven
            .cx
            .simulate_mouse_down(held, MouseButton::Left, Modifiers::none());
        driven.settle();
        move_to(&mut driven, point(held.x, held.y + px(8.0)));
        held_for(&mut driven, 4);

        assert_eq!(
            queue_scrolled(&mut driven),
            scrolled,
            "a row held away from either edge crept the queue"
        );

        let row = a_queue_row(&mut driven, &queued);

        move_to(&mut driven, point(held.x, listed.top() + px(4.0)));

        assert_eq!(
            queue_scrolled(&mut driven) - scrolled,
            row,
            "a row carried to the top edge never crept the queue up a row"
        );

        held_for(&mut driven, 2);

        let crept = queue_scrolled(&mut driven) - scrolled;

        assert!(
            crept >= row * 2.0 && crept <= row * 4.0,
            "a row held at the top did not creep the queue up a row a step: {crept:?} over {row:?} a row"
        );
        assert!(
            queue_scrolled(&mut driven) < px(0.0),
            "a row held at the top jumped the queue to its first row"
        );

        held_for(&mut driven, 60);

        assert_eq!(
            queue_scrolled(&mut driven),
            px(0.0),
            "a row held at the top never brought the queue to its first row"
        );

        move_to(&mut driven, middle);
        driven.scroll_at(middle, 200.0);

        let scrolled_again = queue_scrolled(&mut driven);

        held_for(&mut driven, 4);

        assert!(scrolled_again < px(0.0));
        assert_eq!(
            queue_scrolled(&mut driven),
            scrolled_again,
            "the queue crept on once the row left the band"
        );

        driven
            .cx
            .simulate_mouse_up(middle, MouseButton::Left, Modifiers::none());
        driven.settle();
    }

    #[gpui::test]
    fn a_row_held_at_the_bottom_of_a_queue_creeps_it_down_a_row_at_a_time_and_stops_at_the_last(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let files: Vec<PathBuf> = (0..30)
            .map(|nth| folder.tone(&format!("song {nth}.wav"), 1))
            .collect();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.cx.simulate_resize(size(px(WIDE), px(600.0)));
        driven.play(&files);
        driven.click("queue");

        let queued = driven.queue();
        let listed =
            driven.read(|root, cx| root.queue.read(cx).rows().0.borrow().base_handle.bounds());
        let middle = listed.center();
        let move_to = |driven: &mut Driven, at: Point<Pixels>| {
            driven
                .cx
                .simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
            driven.settle();
        };

        let held = queued
            .iter()
            .filter_map(|id| driven.cx.debug_bounds(named("queued", id.get())))
            .find(|bounds| bounds.contains(&middle))
            .expect("a queued row under the middle of the list")
            .center();
        let row = a_queue_row(&mut driven, &queued);
        let runs_past = the_queue_runs_past_its_room_by(&mut driven);

        assert_eq!(queue_scrolled(&mut driven), px(0.0));
        assert!(runs_past > row * 4.5, "a queue too short to creep");

        driven
            .cx
            .simulate_mouse_down(held, MouseButton::Left, Modifiers::none());
        driven.settle();
        move_to(&mut driven, point(held.x, held.y + px(8.0)));
        move_to(&mut driven, point(held.x, listed.bottom() - px(4.0)));

        assert_eq!(
            -queue_scrolled(&mut driven),
            row,
            "a row carried to the bottom edge never crept the queue a row"
        );

        held_for(&mut driven, 2);

        let crept = -queue_scrolled(&mut driven);

        assert!(
            crept >= row * 2.0 && crept <= row * 4.0,
            "a row held at the bottom did not creep the queue down a row a step: {crept:?} over {row:?} a row"
        );

        held_for(&mut driven, 60);

        assert_eq!(
            -queue_scrolled(&mut driven),
            runs_past,
            "a row held at the bottom never brought the last row into view"
        );

        held_for(&mut driven, 4);

        assert_eq!(
            -queue_scrolled(&mut driven),
            runs_past,
            "the queue crept past its last row"
        );

        driven
            .cx
            .simulate_mouse_up(middle, MouseButton::Left, Modifiers::none());
        driven.settle();
    }

    fn with_music_folder(driven: &mut Driven, folder: Option<PathBuf>) {
        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|global, _| global.music_folder = folder);
        });
    }

    #[gpui::test]
    fn songs_dropped_on_the_window_are_copied_into_the_music_folder_and_join_the_library(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let music = folder.path().join("music");

        fs::create_dir_all(&music).expect("a writable temporary folder");

        let music = music.canonicalize().expect("a folder that is there");
        let from = Folder::new();
        let song = from.tagged("dropped.wav", 1, &[(b"INAM", "Dropped Song")]);
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        with_music_folder(&mut driven, Some(music.clone()));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.dropped(vec![song.clone()], cx);
        });

        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 1);

        assert!(
            music.join("dropped.wav").is_file(),
            "the song was not copied"
        );
        assert!(song.is_file(), "the original was taken away");
        assert!(driven.read(|root, cx| !root.dropping.read(cx).is_taking_in()));
    }

    #[gpui::test]
    fn songs_dropped_with_filing_on_are_filed_by_the_layout_once_scanned(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let music = folder.path().join("music");

        fs::create_dir_all(&music).expect("a writable temporary folder");

        let music = music.canonicalize().expect("a folder that is there");
        let from = Folder::new();
        let song = from.tagged(
            "dropped.wav",
            1,
            &[
                (b"INAM", "Slow Water"),
                (b"IART", "Example Band"),
                (b"IPRD", "Low Tide"),
            ],
        );
        let cover = from.path().join("cover.jpg");

        fs::write(&cover, b"picture").expect("a writable temporary file");

        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        with_music_folder(&mut driven, Some(music.clone()));
        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|global, _| {
                global.organise_as = "{artist}/{album}/{title}".to_owned();
            });
        });

        driven.root.update(&mut driven.cx, |root, cx| {
            root.dropped(vec![song, cover], cx);
        });

        let filed = music.join("Example Band/Low Tide");

        driven.until(|_, _| filed.join("Slow Water.wav").is_file());
        driven.until(|root, cx| !root.library.read(cx).is_busy());

        assert!(!music.join("dropped.wav").exists());
        assert_eq!(
            fs::read(filed.join("cover.jpg")).expect("the cover followed its song"),
            b"picture"
        );
    }

    fn rescanned_with_a_song_arriving(cx: &mut TestAppContext, filed: bool) -> (Folder, PathBuf) {
        let folder = Folder::new();

        folder.tagged("First.wav", 1, &[(b"INAM", "First"), (b"IART", "Singer")]);

        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|global, _| {
                global.organise_as = "{artist}/{title}".to_owned();
                global.organise_new_songs = filed;
            });
        });

        let arriving = folder.tagged(
            "Downloaded.wav",
            1,
            &[(b"INAM", "Second"), (b"IART", "Singer")],
        );

        driven.root.update(&mut driven.cx, |root, cx| {
            root.library.update(cx, |model, cx| model.rescan(cx));
        });
        driven.until(|_, _| {
            library
                .tracks_counted(&resonate_library::TrackQuery::default())
                .is_ok_and(|counted| counted == 2)
        });
        driven.until(|root, cx| !root.library.read(cx).is_busy());

        if filed {
            driven.until(|_, _| folder.path().join("Singer/Second.wav").is_file());
            driven.until(|root, cx| !root.library.read(cx).is_busy());
        }
        (folder, arriving)
    }

    #[gpui::test]
    fn a_song_a_scan_finds_new_is_filed_by_the_layout_once_idle_while_organising_new_songs(
        cx: &mut TestAppContext,
    ) {
        let (folder, arriving) = rescanned_with_a_song_arriving(cx, true);

        assert!(!arriving.exists(), "the new song stayed where it arrived");
        assert!(
            folder.path().join("First.wav").is_file(),
            "the song the folder held before was moved"
        );
    }

    #[gpui::test]
    fn a_song_a_scan_finds_new_stays_where_it_arrived_while_organising_new_songs_is_off(
        cx: &mut TestAppContext,
    ) {
        let (folder, arriving) = rescanned_with_a_song_arriving(cx, false);

        assert!(arriving.is_file(), "the new song was moved");
        assert!(!folder.path().join("Singer").exists());
    }

    #[gpui::test]
    fn a_drop_with_no_music_folder_chosen_copies_nothing_and_opens_the_setting(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let from = Folder::new();
        let song = from.tone("dropped.wav", 1);
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.dropped(vec![song], cx);
        });
        driven.settle();

        assert_eq!(driven.read(|root, _| root.pane), Pane::Settings);
        assert_eq!(
            driven.read(|root, cx| root.settings_pane.read(cx).shown.category),
            SettingsCategory::Library
        );
        assert!(driven.read(|root, cx| !root.dropping.read(cx).is_taking_in()));
    }

    #[gpui::test]
    fn the_sidebar_scrolls_only_once_the_window_is_too_short_for_its_tabs(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        driven.settle();

        let roomy = driven.read(|root, _| root.window_scrolls.sidebar.max_offset().y);

        driven.cx.simulate_resize(size(px(WIDE), px(300.0)));
        driven.settle();

        let squeezed = driven.read(|root, _| root.window_scrolls.sidebar.max_offset().y);

        let settings = driven.bounds_of("tab-settings");

        assert_eq!(f32::from(roomy), 0.0);
        assert!(f32::from(squeezed) > 0.0);
        assert!(
            settings.bottom() <= px(300.0),
            "the Settings tab fell below the window: {settings:?}"
        );
    }

    #[gpui::test]
    fn a_drag_over_the_window_is_weighed_and_drawn_until_it_leaves(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let from = Folder::new();
        let song = from.tone("held.wav", 1);
        let note = from.path().join("notes.txt");

        fs::write(&note, b"words").expect("a writable temporary file");

        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        with_music_folder(&mut driven, Some(folder.path().to_path_buf()));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.dragged_over(&[song, note], cx);
        });
        driven.settle();

        assert!(driven.read(|root, cx| root.dropping.read(cx).is_weighing()));

        driven.until(|root, cx| !root.dropping.read(cx).is_weighing());
    }

    #[gpui::test]
    fn a_drag_over_the_window_draws_the_drop_card_until_it_leaves(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let from = Folder::new();
        let held = vec![from.tone("held.wav", 1)];
        let mut driven = Driven::opened_in(cx, catalog(), &folder);
        let card_drawn = |driven: &mut Driven| {
            driven
                .root
                .update(&mut driven.cx, |root, cx| root.drop_overlay(cx).is_some())
        };

        with_music_folder(&mut driven, Some(folder.path().to_path_buf()));

        assert!(!card_drawn(&mut driven));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.dragged_over(&held, cx);
        });

        assert!(card_drawn(&mut driven));
        assert!(driven.read(|root, cx| root.is_already_weighing(&held, cx)));

        driven.until(|root, cx| !root.is_already_weighing(&held, cx));

        assert!(!card_drawn(&mut driven));
    }

    #[gpui::test]
    fn a_press_on_a_suggestion_card_opens_the_rows_it_would_hold(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let titles: Vec<String> = (1..=12).map(|nth| format!("Track {nth}")).collect();
        let named: Vec<&str> = titles.iter().map(String::as_str).collect();

        let library = scanned_catalog(&folder, &named);
        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.until(|root, cx| !root.suggestions.read(cx).offered().is_empty());
        driven.click("tab-home");

        driven.click("suggestion-open-0");

        driven.until(|root, cx| {
            root.suggestions
                .read(cx)
                .opened()
                .is_some_and(|opened| !opened.tracks.is_empty())
        });
    }

    fn a_png() -> Vec<u8> {
        let mut bytes = Vec::new();

        image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 40, 40, 255]))
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("a picture in memory");
        bytes
    }

    #[gpui::test]
    fn a_cover_found_after_it_was_first_drawn_is_drawn_once_the_catalog_reloads(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[(b"INAM", "Slow Water"), (b"IPRD", "Low Tide")],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let album = library
            .albums(&resonate_library::AlbumQuery::default())
            .expect("the albums read")
            .first()
            .expect("the album scanned")
            .id;
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);
        let drawn = |driven: &mut Driven| {
            driven.root.update(&mut driven.cx, |root, cx| {
                root.library
                    .update(cx, |model, cx| {
                        model.cover(album, crate::Drawn::InAGrid, cx)
                    })
                    .is_some()
            })
        };

        assert!(!drawn(&mut driven));

        driven.until(|root, cx| !root.library.read(cx).is_drawing_covers());

        assert!(!drawn(&mut driven), "an album with no cover drew one");

        library
            .land_archive_cover(
                album,
                &resonate_library::CoverArt {
                    format: resonate_library::ImageFormat::Png,
                    bytes: a_png(),
                },
            )
            .expect("the cover lands");
        driven.root.update(&mut driven.cx, |root, cx| {
            root.library.update(cx, |model, cx| model.reload(cx));
        });
        drawn(&mut driven);
        driven.until(|root, cx| !root.library.read(cx).is_drawing_covers());

        assert!(
            drawn(&mut driven),
            "the miss drawn before the cover existed was kept for the run"
        );
    }

    #[gpui::test]
    fn a_queued_row_is_read_again_once_the_catalog_changes_under_it(cx: &mut TestAppContext) {
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[(b"INAM", "Slow Watr"), (b"IPRD", "Low Tide")],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let track = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the tracks read")
            .remove(0);
        let item = resonate_engine::QueueItem {
            id: track.id,
            location: track.location.clone(),
            span: track.span,
        };
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);
        let titled = |driven: &mut Driven| {
            driven.root.update(&mut driven.cx, |root, cx| {
                root.library
                    .update(cx, |model, _| model.track_of(&item))
                    .map(|track| track.title)
            })
        };

        assert_eq!(titled(&mut driven).as_deref(), Some("Slow Watr"));

        library
            .land_recording(
                track.id,
                &resonate_library::Recording {
                    id: resonate_library::Mbid::new("b1a9c0de-1111-4222-8333-444455556666")
                        .expect("an id"),
                    title: "Slow Water".to_owned(),
                    credit: Vec::new(),
                    length: None,
                    isrcs: Vec::new(),
                    releases: Vec::new(),
                },
                resonate_library::Certainty::Exactly,
                None,
            )
            .expect("the lookup lands");
        driven.root.update(&mut driven.cx, |root, cx| {
            root.library.update(cx, |model, cx| model.reload(cx));
        });

        let held = driven.read(|root, cx| root.library.read(cx).names_held());

        assert_eq!(held, 1, "a reload emptied the names the queue draws from");

        let began = Instant::now();

        while titled(&mut driven).as_deref() != Some("Slow Water") {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "the queue kept the row as it was first read"
            );

            driven.settle();
            thread::sleep(FRAME);
        }
    }

    #[gpui::test]
    fn the_playing_row_is_read_as_the_title_and_the_album_of_its_scanned_track(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[(b"INAM", "Slow Watr"), (b"IPRD", "Low Tide")],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let track = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the tracks read")
            .remove(0);
        let item = resonate_engine::QueueItem {
            id: track.id,
            location: track.location.clone(),
            span: track.span,
        };
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        for _ in 0..2 {
            let scanned = driven.root.update(&mut driven.cx, |root, cx| {
                root.library
                    .update(cx, |model, _| model.scanned_playing(&item))
            });
            let scanned = scanned.expect("the scanned track is read");

            assert_eq!(scanned.id, track.id);
            assert_eq!(scanned.title, "Slow Watr");
            assert_eq!(scanned.album.as_deref(), Some("Low Tide"));
        }
    }

    #[gpui::test]
    fn the_playing_row_is_stamped_alike_across_a_revision_that_left_it_and_apart_once_favoured(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[(b"INAM", "Slow Watr"), (b"IPRD", "Low Tide")],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let track = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the tracks read")
            .remove(0);
        let item = resonate_engine::QueueItem {
            id: track.id,
            location: track.location.clone(),
            span: track.span,
        };
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);
        let stamped = |driven: &mut Driven| {
            driven.root.update(&mut driven.cx, |root, cx| {
                root.library.update(cx, |model, _| {
                    (model.revision(), model.scanned_playing_stamp(&item))
                })
            })
        };

        let (revision, first) = stamped(&mut driven);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.library
                .update(cx, |model, cx| model.reload_playlists(cx));
        });
        driven.settle();

        let (moved, again) = stamped(&mut driven);

        assert!(first.is_some(), "the playing row is held");
        assert_ne!(moved, revision, "the catalog was read again");
        assert_eq!(again, first, "nothing the playing row shows moved");

        driven.root.update(&mut driven.cx, |root, cx| {
            root.library.update(cx, |model, cx| {
                model.favour(resonate_library::Favoured::Track(track.id), true, cx)
            });
        });

        let (_, favoured) = stamped(&mut driven);

        assert_ne!(favoured, first, "a favourite is shown on the playing row");
    }

    #[gpui::test]
    fn what_was_heard_most_is_read_back_in_the_order_it_is_listed(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time"]);
        let ids: Vec<_> = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
            .iter()
            .map(|track| track.id)
            .rev()
            .collect();

        let driven = Driven::opened_in(cx, library, &folder);

        let read: Vec<_> = driven
            .root
            .read_with(&driven.cx, |root, cx| {
                root.library.read(cx).held_tracks(&ids)
            })
            .iter()
            .map(|track| track.id)
            .collect();

        assert_eq!(read, ids);
    }

    #[gpui::test]
    fn typing_at_the_window_searches_with_every_letter_and_its_spaces_rather_than_steering(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        driven
            .cx
            .simulate_keystrokes("r->r u->u s->s h->h space o->o f->f");
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            "rush of"
        );
        assert!(
            !driven.read(|root, cx| root.player.read(cx).state().shuffle),
            "an h typed into a search shuffled the queue"
        );

        let search_focused = |driven: &mut Driven| {
            let root = driven.root.clone();
            driven
                .cx
                .update(|window, cx| root.read(cx).typed.search.read(cx).is_focused(window))
        };

        assert!(
            search_focused(&mut driven),
            "a search typed at the window left the field without the caret"
        );

        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            "",
            "escape left a search typed at the window standing"
        );
        assert!(
            !search_focused(&mut driven),
            "escape left the caret in the search"
        );
    }

    #[gpui::test]
    fn an_input_method_composing_at_the_window_begins_a_search_and_its_commit_lands_in_it(
        cx: &mut TestAppContext,
    ) {
        use gpui::InputHandler as _;

        use crate::views::field::Composing;

        let mut driven = Driven::open(cx, catalog());

        let search = driven.read(|root, _| root.typed.search.clone());
        let text = |driven: &mut Driven| {
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned())
        };

        driven.cx.update(|window, cx| {
            Composing::at_the_window(search.clone(), true)
                .replace_and_mark_text_in_range(None, "ka", None, window, cx);
        });
        driven.settle();

        assert_eq!(text(&mut driven), "ka");
        assert!(driven.read(|root, cx| root.typed.search.read(cx).holds_a_preedit()));

        driven.cx.update(|window, cx| {
            Composing::at_the_window(search.clone(), true)
                .replace_and_mark_text_in_range(None, "\u{304b}", None, window, cx);
        });

        assert_eq!(text(&mut driven), "\u{304b}");

        driven.cx.update(|window, cx| {
            Composing::at_the_window(search.clone(), true)
                .replace_text_in_range(None, "\u{304b}", window, cx);
        });
        driven.settle();

        assert_eq!(text(&mut driven), "\u{304b}");
        assert!(!driven.read(|root, cx| root.typed.search.read(cx).holds_a_preedit()));

        driven.cx.update(|window, cx| {
            Composing::at_the_window(search.clone(), true)
                .replace_text_in_range(None, "x", window, cx);
        });

        assert_eq!(
            text(&mut driven),
            "\u{304b}",
            "a key the window already heard was typed a second time"
        );
    }

    #[gpui::test]
    fn an_input_method_composing_over_a_sheet_is_not_taken_into_the_search(
        cx: &mut TestAppContext,
    ) {
        use gpui::InputHandler as _;

        use crate::views::field::Composing;

        let mut driven = Driven::open(cx, catalog());

        let search = driven.read(|root, _| root.typed.search.clone());

        driven.cx.update(|window, cx| {
            Composing::at_the_window(search, false)
                .replace_and_mark_text_in_range(None, "ka", None, window, cx);
        });
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            ""
        );
    }

    #[gpui::test]
    fn a_preedit_is_one_line_and_its_mark_stops_where_the_field_stops_holding_it(
        cx: &mut TestAppContext,
    ) {
        use gpui::EntityInputHandler as _;

        use crate::edit::LONGEST_CONTENT;

        let mut driven = Driven::open(cx, catalog());

        driven.focus(|root| &root.typed.search);

        let search = driven.read(|root, _| root.typed.search.clone());

        driven.cx.update(|window, cx| {
            search.update(cx, |field, cx| {
                field.replace_and_mark_text_in_range(None, "a\nb\rc", None, window, cx);
            });
        });

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            "a b c"
        );

        driven.cx.update(|window, cx| {
            search.update(cx, |field, cx| {
                field.replace_text_in_range(None, "", window, cx);
                field.hold("a".repeat(LONGEST_CONTENT - 2), cx);
                field.replace_and_mark_text_in_range(None, "xyz", None, window, cx);
            });
        });

        let marked = driven.cx.update(|window, cx| {
            search.update(cx, |field, cx| field.marked_text_range(window, cx))
        });

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().len()),
            LONGEST_CONTENT
        );
        assert_eq!(marked, Some(LONGEST_CONTENT - 2..LONGEST_CONTENT));
    }

    fn showing_settings(driven: &mut Driven, category: SettingsCategory) {
        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Settings, cx);
            root.settings_pane
                .update(cx, |pane, _| pane.shown.category = category);
            cx.notify();
        });
        driven.settle();
    }

    fn showing_settings_page(driven: &mut Driven, page: crate::views::settings::Page) {
        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Settings, cx);
            root.open_the_settings_page(page, cx);
        });
        driven.settle();
    }

    #[gpui::test]
    fn the_settings_filter_is_lit_while_it_holds_the_caret_and_not_once_it_lets_go(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Appearance);

        let lit_at_rest =
            driven.read(|root, cx| root.settings_pane.read(cx).shown.finding_holds_the_caret);

        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());

        let lit_holding_it =
            driven.read(|root, cx| root.settings_pane.read(cx).shown.finding_holds_the_caret);

        let root = driven.root.clone();

        driven.cx.update(|window, cx| {
            let focus = root.read(cx).focus.clone();

            window.focus(&focus, cx);
        });
        driven.settle();

        let lit_once_let_go =
            driven.read(|root, cx| root.settings_pane.read(cx).shown.finding_holds_the_caret);

        assert!(!lit_at_rest);
        assert!(lit_holding_it);
        assert!(!lit_once_let_go);
    }

    #[gpui::test]
    fn a_correction_opens_on_a_page_of_its_own_and_the_way_back_and_escape_return_to_the_equaliser(
        cx: &mut TestAppContext,
    ) {
        use crate::views::settings::Page;

        let mut driven = Driven::open(cx, catalog());
        let place = |driven: &mut Driven| {
            driven.read(|root, cx| {
                (
                    root.pane,
                    root.settings_pane.read(cx).shown.category,
                    root.settings_pane.read(cx).shown.page,
                )
            })
        };

        driven.click("tab-settings");
        driven.click("category-Equaliser");
        driven.scroll("settings", 6000.0);

        driven.click("settings-page-room-correction");

        assert_eq!(
            place(&mut driven),
            (
                Pane::Settings,
                SettingsCategory::Equaliser,
                Some(Page::RoomCorrection)
            )
        );

        driven.bounds_of("choose-a-response");

        driven.click("settings-way-back");

        assert_eq!(
            place(&mut driven),
            (Pane::Settings, SettingsCategory::Equaliser, None)
        );

        driven.scroll("settings", 6000.0);
        driven.click("settings-page-listening-test");

        assert_eq!(
            place(&mut driven).2,
            Some(Page::ListeningTest),
            "the listening test did not open"
        );

        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        assert_eq!(
            place(&mut driven),
            (Pane::Settings, SettingsCategory::Equaliser, None)
        );

        driven.scroll("settings", 6000.0);
        driven.click("settings-page-own-measurement");
        driven.click("category-Output");

        assert_eq!(
            place(&mut driven),
            (Pane::Settings, SettingsCategory::Output, None),
            "another category kept the page of the last"
        );
    }

    #[gpui::test]
    fn enter_opens_the_first_settings_result_and_leaves_the_search(cx: &mut TestAppContext) {
        use crate::views::settings::Page;

        let mut driven = Driven::open(cx, catalog());

        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("autoeq");
        driven.settle();

        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| (
                root.settings_pane.read(cx).shown.category,
                root.settings_pane.read(cx).shown.page,
                root.settings_fields
                    .read(cx)
                    .finding
                    .read(cx)
                    .text()
                    .to_owned()
            )),
            (
                SettingsCategory::Equaliser,
                Some(Page::HeadphoneCorrection),
                String::new()
            )
        );

        driven.bounds_of("measurer");
    }

    fn typed_into(
        driven: &mut Driven,
        field: fn(&RootView, &gpui::App) -> Entity<crate::views::field::Field>,
        text: &str,
    ) {
        driven.focus_on(field);

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            let field = field(root.read(cx), cx);

            field.update(cx, |field, cx| field.hold(text.to_owned(), cx));
        });
    }

    #[gpui::test]
    fn tab_out_of_an_online_field_gives_what_was_typed_without_taking_the_caret_back(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Recognition);

        typed_into(
            &mut driven,
            |root, cx| root.settings_fields.read(cx).acoustid.clone(),
            "a-key",
        );
        driven.cx.simulate_keystrokes("tab");
        driven.settle();

        assert_eq!(
            driven.read(|_, cx| cx.global::<ResonateApp>().online.acoustid_key.clone()),
            "a-key"
        );

        typed_into(
            &mut driven,
            |root, cx| root.settings_fields.read(cx).audd.clone(),
            "an-audd",
        );
        driven.cx.simulate_keystrokes("tab");
        driven.settle();

        assert_eq!(
            driven.read(|_, cx| cx.global::<ResonateApp>().online.audd_token.clone()),
            "an-audd"
        );

        showing_settings(&mut driven, SettingsCategory::Accounts);

        typed_into(
            &mut driven,
            |root, cx| root.settings_fields.read(cx).listenbrainz.clone(),
            "a-token",
        );
        driven.cx.simulate_keystrokes("tab");
        driven.settle();

        assert_eq!(
            driven.read(|_, cx| cx.global::<ResonateApp>().online.listenbrainz_token.clone()),
            "a-token"
        );
    }

    #[gpui::test]
    fn tab_out_of_the_filing_layout_keeps_a_valid_one_and_escape_puts_it_back(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Library);

        let filed_as = |driven: &mut Driven| {
            driven.read(|_, cx| cx.global::<ResonateApp>().organise_as.clone())
        };
        let before = filed_as(&mut driven);

        typed_into(
            &mut driven,
            |root, cx| root.settings_fields.read(cx).organising.clone(),
            "{artist}/{title}",
        );
        driven.cx.simulate_keystrokes("tab");
        driven.settle();

        assert_eq!(filed_as(&mut driven), "{artist}/{title}");

        typed_into(
            &mut driven,
            |root, cx| root.settings_fields.read(cx).organising.clone(),
            "{album}/{title}",
        );
        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        assert_eq!(filed_as(&mut driven), "{artist}/{title}");
        assert_ne!(before, "{artist}/{title}");
    }

    #[gpui::test]
    fn tab_out_of_the_typed_folder_adds_it_and_escape_discards_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let kept = Folder::new();
        let dropped = Folder::new();
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        showing_settings(&mut driven, SettingsCategory::Library);

        typed_into(
            &mut driven,
            |root, cx| root.settings_fields.read(cx).root.clone(),
            &dropped.path().display().to_string(),
        );
        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root
                .settings_fields
                .read(cx)
                .root
                .read(cx)
                .text()
                .to_owned()),
            ""
        );

        typed_into(
            &mut driven,
            |root, cx| root.settings_fields.read(cx).root.clone(),
            &kept.path().display().to_string(),
        );
        driven.cx.simulate_keystrokes("tab");
        driven.until(|root, cx| root.library.read(cx).roots().len() == 1);

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).roots().to_vec()),
            vec![kept.path().to_path_buf()]
        );
    }

    fn reached_in_the_tracks(driven: &mut Driven, row: usize) {
        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.reach_at(Shift::Listing(Listed::Tracks), row, false, cx);
            });
        });
        driven.settle();
    }

    fn reach_in_the_tracks(driven: &mut Driven) -> Option<Span> {
        driven.read(|root, cx| root.reaching(Shift::Listing(Listed::Tracks), cx))
    }

    const HELD_TO_CHOOSE_APART: Modifiers = Modifiers {
        control: !cfg!(target_os = "macos"),
        alt: false,
        shift: false,
        platform: cfg!(target_os = "macos"),
        function: false,
    };

    fn chosen_rows(driven: &mut Driven) -> Vec<usize> {
        driven.read(|root, cx| {
            root.reached(cx)
                .map(|reach| reach.selected().rows().collect())
                .unwrap_or_default()
        })
    }

    fn listed_ids(driven: &mut Driven) -> Vec<TrackId> {
        driven.read(|root, cx| {
            root.library
                .read(cx)
                .listing()
                .iter()
                .map(|track| track.id)
                .collect()
        })
    }

    #[gpui::test]
    fn a_control_click_chooses_a_track_apart_from_the_others_and_plays_nothing(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time", "Us"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 4);

        let ids = listed_ids(&mut driven);

        driven.click_with(named("track", ids[0].get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("track", ids[2].get()), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue().len()),
            0
        );

        driven.click_with(named("track", ids[0].get()), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [2]);
        assert_eq!(
            driven.read(|root, cx| root.reached(cx).map(|reach| reach.row)),
            Some(0)
        );
        assert!(!driven.read(|root, cx| root.stands_unchosen_on(
            Shift::Listing(Listed::Tracks),
            0,
            cx
        )));

        driven.click_with(named("track", ids[2].get()), HELD_TO_CHOOSE_APART);

        assert!(driven.read(|root, cx| root.reached(cx).is_none()));
    }

    #[gpui::test]
    fn a_shift_click_chooses_every_track_between_and_plays_nothing(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time", "Us"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 4);

        let ids = listed_ids(&mut driven);

        driven.click_with(named("track", ids[0].get()), HELD_TO_CHOOSE_APART);
        driven.click_with(
            named("track", ids[3].get()),
            Modifiers {
                shift: true,
                ..Modifiers::none()
            },
        );

        assert_eq!(chosen_rows(&mut driven), [0, 1, 2, 3]);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue().len()),
            0
        );
    }

    #[gpui::test]
    fn the_keys_hop_over_rows_and_choose_them_and_enter_plays_every_one_chosen_in_order(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time", "Us"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 4);

        let ids = listed_ids(&mut driven);

        driven
            .cx
            .simulate_keystrokes("down secondary-shift-down secondary-shift-down");

        assert_eq!(chosen_rows(&mut driven), [0]);
        assert_eq!(
            driven.read(|root, cx| root.reached(cx).map(|reach| reach.row)),
            Some(2)
        );

        driven.cx.simulate_keystrokes("ctrl-space");

        assert_eq!(chosen_rows(&mut driven), [0, 2]);

        driven.cx.simulate_keystrokes("ctrl-space");

        assert_eq!(chosen_rows(&mut driven), [0]);

        driven.cx.simulate_keystrokes("ctrl-space enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(driven.queue(), [ids[0], ids[2]]);
    }

    #[gpui::test]
    fn dragging_a_row_chosen_apart_carries_every_chosen_row_to_the_queue(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time", "Us"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 4);

        let ids = listed_ids(&mut driven);

        driven.click_with(named("track", ids[3].get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("track", ids[1].get()), HELD_TO_CHOOSE_APART);

        let from = driven.centre_of(named("track", ids[1].get()));
        let onto = driven.centre_of("queue");

        driven.drag(from, onto);
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(driven.queue(), [ids[1], ids[3]]);
    }

    #[gpui::test]
    fn dragging_a_row_that_is_not_chosen_carries_that_row_alone(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time", "Us"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 4);

        let ids = listed_ids(&mut driven);

        driven.click_with(named("track", ids[0].get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("track", ids[1].get()), HELD_TO_CHOOSE_APART);

        let from = driven.centre_of(named("track", ids[3].get()));
        let onto = driven.centre_of("queue");

        driven.drag(from, onto);
        driven.until(|root, cx| root.player.read(cx).queue().len() == 1);

        assert_eq!(driven.queue(), [ids[3]]);
    }

    #[gpui::test]
    fn an_arrow_gives_up_the_rows_chosen_apart(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time", "Us"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 4);

        driven
            .cx
            .simulate_keystrokes("down secondary-shift-down ctrl-space down");

        assert_eq!(chosen_rows(&mut driven), [2]);
    }

    #[gpui::test]
    fn the_menu_of_rows_chosen_apart_queues_every_one_of_them(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time", "Us"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 4);

        let ids = listed_ids(&mut driven);

        driven
            .cx
            .simulate_keystrokes("down secondary-shift-down secondary-shift-down ctrl-space menu");

        assert!(driven.read(|root, cx| root.menu_is_open(cx)));

        driven.cx.simulate_keystrokes("down down enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(driven.queue(), [ids[0], ids[2]]);
    }

    #[gpui::test]
    fn a_control_click_chooses_albums_apart_and_enter_plays_every_one_chosen(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged("one.wav", 1, &[(b"INAM", "One"), (b"IPRD", "Low Tide")]);
        folder.tagged("two.wav", 1, &[(b"INAM", "Two"), (b"IPRD", "Flocks")]);
        folder.tagged("three.wav", 1, &[(b"INAM", "Three"), (b"IPRD", "Hope")]);

        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.click("tab-albums");
        driven.until(|root, cx| root.library.read(cx).albums_listed() == 3);

        let albums = driven.read(|root, cx| root.library.read(cx).albums());

        driven.click_with(named("album", albums[0].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("album", albums[2].id.get()), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
        assert_eq!(driven.read(|root, _| root.pane), Pane::Albums);

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        let of_album = |album: resonate_core::AlbumId| -> TrackId {
            library
                .tracks(&resonate_library::TrackQuery {
                    album: Some(album),
                    ..resonate_library::TrackQuery::default()
                })
                .expect("the album's tracks")[0]
                .id
        };

        assert_eq!(
            driven.queue(),
            [of_album(albums[0].id), of_album(albums[2].id)]
        );
        assert_eq!(driven.read(|root, _| root.pane), Pane::Albums);
    }

    fn favourite_everything(library: &Library) {
        for track in library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
        {
            library
                .favour(resonate_library::Favoured::Track(track.id), true)
                .expect("a favourite kept");
        }
    }

    fn favourites_listed(driven: &mut Driven) -> Vec<TrackId> {
        driven.read(|root, cx| {
            root.library
                .read(cx)
                .favourite_tracks()
                .iter()
                .map(|track| track.id)
                .collect()
        })
    }

    fn menu_labels(driven: &mut Driven) -> Vec<String> {
        driven.read(|root, cx| {
            root.menu
                .read(cx)
                .opened()
                .map(Menu::labels)
                .unwrap_or_default()
        })
    }

    fn pressed_in_the_menu(driven: &mut Driven, label: &str) {
        let offered = driven
            .read(|root, cx| {
                root.menu
                    .read(cx)
                    .opened()
                    .and_then(|menu| menu.offering(label))
            })
            .unwrap_or_else(|| panic!("the menu offers no {label}"));
        match offered {
            Offered::Here(at) => driven.click(named("menu-entry", at)),

            Offered::Beneath(at, under) => {
                driven.click(named("menu-entry", at));
                driven.click(named(&format!("menu-beneath-{at}"), under));
            }
        }
    }

    fn deleting_asked_about(driven: &mut Driven) -> Option<Vec<TrackId>> {
        driven.read(|root, cx| {
            root.sheets
                .read(cx)
                .deleting()
                .map(|deleting| deleting.tracks.clone())
        })
    }

    fn favourites_open_with_two_chosen(
        cx: &mut TestAppContext,
        folder: &Folder,
    ) -> (Driven, Arc<Library>, Vec<TrackId>) {
        let library = scanned_catalog(folder, &["Slow Water", "Money", "Time", "Us"]);

        favourite_everything(&library);

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), folder);

        driven.click("tab-favourites");
        driven.until(|root, cx| root.library.read(cx).favourite_tracks().len() == 4);

        let ids = favourites_listed(&mut driven);

        driven.click_with(named("track", ids[3].get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("track", ids[1].get()), HELD_TO_CHOOSE_APART);

        (driven, library, ids)
    }

    #[gpui::test]
    fn a_control_click_chooses_favourites_apart_and_enter_plays_every_one_chosen(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, _library, ids) = favourites_open_with_two_chosen(cx, &folder);

        assert_eq!(chosen_rows(&mut driven), [1, 3]);
        assert_eq!(driven.read(|root, _| root.pane), Pane::Favourites);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue().len()),
            0
        );

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(driven.queue(), [ids[1], ids[3]]);
    }

    #[gpui::test]
    fn favourites_play_from_the_first_song_shown_in_order_and_shuffle_queues_them_all(
        cx: &mut TestAppContext,
    ) {
        use resonate_library::{Direction, SortOrder};

        use crate::views::sorting::Ordered;

        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Harbour Lights", "Money", "Time", "Us"]);

        favourite_everything(&library);

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.click("tab-favourites");
        driven.until(|root, cx| root.library.read(cx).favourite_tracks().len() == 4);

        let all_tracks = driven.read(|root, cx| root.library.read(cx).sorting());
        let title = SortOrder::ALL
            .iter()
            .position(|order| *order == SortOrder::Title)
            .expect("the favourites offer their title");

        assert!(
            driven.bounds_of("order-favourites").left() >= driven.bounds_of("play-all").right()
        );

        driven.click("order-favourites");

        assert_eq!(
            driven.read(|root, cx| root.orders(cx).ordering),
            Some(Ordered::Favourites)
        );

        driven.click(named("order-choice", title));
        driven.click(named("order-reading", 1));

        let sorting = driven.read(|root, cx| root.library.read(cx).sorting());

        assert_eq!(sorting.favourites, SortOrder::Title);
        assert_eq!(sorting.favourites_read, Direction::Descending);
        assert_eq!(sorting.tracks, all_tracks.tracks);
        assert_eq!(sorting.tracks_read, all_tracks.tracks_read);

        driven.cx.simulate_keystrokes("escape");
        driven.until(|root, cx| {
            root.library
                .read(cx)
                .favourite_tracks()
                .iter()
                .map(|track| track.title.as_str())
                .eq(["Us", "Time", "Money", "Harbour Lights"])
        });

        let shown = favourites_listed(&mut driven);

        driven.click("shuffle-all");
        driven.until(|root, cx| {
            root.player.read(cx).queue().len() == 4 && root.player.read(cx).state().shuffle
        });

        let mut shuffled = driven.queue();

        shuffled.sort();

        let mut expected = shown.clone();

        expected.sort();

        assert_eq!(shuffled, expected);

        driven.click("play-all");

        let first = shown[0];

        driven.until(move |root, cx| {
            let state = root.player.read(cx).state();
            !state.shuffle && state.current.as_ref().map(|current| current.id) == Some(first)
        });

        assert_eq!(driven.queue(), shown);
    }

    #[gpui::test]
    fn an_empty_favourites_offers_no_track_actions(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water"]);

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.click("tab-favourites");
        driven.settle();

        assert!(driven.cx.debug_bounds("order-favourites").is_none());
        assert!(driven.cx.debug_bounds("play-all").is_none());
        assert!(driven.cx.debug_bounds("shuffle-all").is_none());
    }

    #[gpui::test]
    fn the_keys_hop_over_favourites_and_choose_them(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time"]);

        favourite_everything(&library);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-favourites");
        driven.until(|root, cx| root.library.read(cx).favourite_tracks().len() == 3);

        driven
            .cx
            .simulate_keystrokes("down secondary-shift-down secondary-shift-down ctrl-space");

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
    }

    #[gpui::test]
    fn the_menu_of_favourites_chosen_apart_offers_to_hide_delete_copy_show_and_share_them(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, _library, ids) = favourites_open_with_two_chosen(cx, &folder);

        driven.right_click(named("track", ids[1].get()));

        let labels = menu_labels(&mut driven);

        for offered in [
            words::menu::hide_each(),
            words::menu::delete_from_disk(),
            words::menu::copy_paths(),
            words::menu::show_in_folder(),
            words::menu::share_each(),
            words::menu::play(),
            words::menu::unfavour(),
        ] {
            assert!(labels.iter().any(|label| label == offered), "{offered}");
        }

        for withheld in [words::menu::share(), words::menu::go_to_album()] {
            assert!(!labels.iter().any(|label| label == withheld), "{withheld}");
        }
    }

    #[gpui::test]
    fn hiding_the_rows_chosen_apart_hides_each_of_them_and_no_other(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, library, ids) = favourites_open_with_two_chosen(cx, &folder);

        driven.right_click(named("track", ids[1].get()));
        pressed_in_the_menu(&mut driven, words::menu::hide_each());
        driven.until(|root, cx| root.library.read(cx).favourite_tracks().len() == 2);

        let left: Vec<TrackId> = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the tracks still shown")
            .into_iter()
            .map(|track| track.id)
            .collect();

        assert_eq!(left.len(), 2);
        assert!(left.contains(&ids[0]) && left.contains(&ids[2]));
    }

    #[gpui::test]
    fn deleting_the_rows_chosen_apart_asks_once_for_all_of_them(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _library, ids) = favourites_open_with_two_chosen(cx, &folder);

        driven.right_click(named("track", ids[1].get()));
        pressed_in_the_menu(&mut driven, words::menu::delete_from_disk());

        assert_eq!(
            deleting_asked_about(&mut driven),
            Some(vec![ids[1], ids[3]])
        );
    }

    #[gpui::test]
    fn the_menu_of_tracks_chosen_apart_offers_to_hide_and_delete_them(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time", "Us"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 4);

        let ids = listed_ids(&mut driven);

        driven.click_with(named("track", ids[0].get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("track", ids[2].get()), HELD_TO_CHOOSE_APART);
        driven.right_click(named("track", ids[0].get()));

        let labels = menu_labels(&mut driven);

        for offered in [
            words::menu::hide_each(),
            words::menu::delete_from_disk(),
            words::menu::copy_paths(),
        ] {
            assert!(labels.iter().any(|label| label == offered), "{offered}");
        }

        pressed_in_the_menu(&mut driven, words::menu::delete_from_disk());

        assert_eq!(
            deleting_asked_about(&mut driven),
            Some(vec![ids[0], ids[2]])
        );
    }

    #[gpui::test]
    fn a_control_click_chooses_a_suggestions_rows_apart_and_enter_plays_them(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let titles: Vec<String> = (1..=12).map(|nth| format!("Track {nth}")).collect();
        let named_titles: Vec<&str> = titles.iter().map(String::as_str).collect();

        let library = scanned_catalog(&folder, &named_titles);
        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.until(|root, cx| !root.suggestions.read(cx).offered().is_empty());
        driven.click("tab-home");
        driven.click("suggestion-open-0");
        driven.until(|root, cx| {
            root.suggestions
                .read(cx)
                .opened()
                .is_some_and(|opened| opened.tracks.len() > 3)
        });

        let ids: Vec<TrackId> = driven.read(|root, cx| {
            root.suggestions
                .read(cx)
                .opened()
                .map(|opened| opened.tracks.iter().map(|track| track.id).collect())
                .unwrap_or_default()
        });

        driven.click_with(named("track", ids[2].get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("track", ids[0].get()), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
        assert_eq!(driven.read(|root, _| root.pane), Pane::Home);

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(driven.queue(), [ids[0], ids[2]]);
    }

    fn three_artists(folder: &Folder) -> Arc<Library> {
        for (file, title, artist) in [
            ("one.wav", "One", "Kestrel"),
            ("two.wav", "Two", "Brook Act"),
            ("three.wav", "Three", "Coral Act"),
        ] {
            folder.tagged(file, 1, &[(b"INAM", title), (b"IART", artist)]);
        }

        let library = catalog();

        Driven::scanned(&library, folder);
        library
    }

    #[gpui::test]
    fn a_control_click_chooses_artists_apart_and_enter_queues_every_one_chosen(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = three_artists(&folder);

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.click("tab-artists");
        driven.until(|root, cx| root.library.read(cx).artists_listed() == 3);

        let artists = driven.read(|root, cx| root.library.read(cx).artists());

        driven.click_with(named("artist", artists[0].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("artist", artists[2].id.get()), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
        assert_eq!(driven.read(|root, _| root.pane), Pane::Artists);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue().len()),
            0
        );

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        let of_artist = |artist: resonate_core::ArtistId| -> TrackId {
            library
                .tracks(&resonate_library::TrackQuery {
                    artist: Some(artist),
                    ..resonate_library::TrackQuery::default()
                })
                .expect("the artist's tracks")[0]
                .id
        };

        assert_eq!(
            driven.queue(),
            [of_artist(artists[0].id), of_artist(artists[2].id)]
        );
        assert_eq!(driven.read(|root, _| root.pane), Pane::Artists);
    }

    #[gpui::test]
    fn a_plain_click_on_an_artist_still_opens_it_and_chooses_nothing(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = three_artists(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-artists");
        driven.until(|root, cx| root.library.read(cx).artists_listed() == 3);

        let artists = driven.read(|root, cx| root.library.read(cx).artists());

        driven.click(named("artist", artists[1].id.get()));

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).selection()),
            Selection::Artist(artists[1].id)
        );
        assert!(chosen_rows(&mut driven).is_empty());
    }

    #[gpui::test]
    fn the_menu_of_artists_chosen_apart_plays_queues_and_favourites_them_all(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = three_artists(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-artists");
        driven.until(|root, cx| root.library.read(cx).artists_listed() == 3);

        let artists = driven.read(|root, cx| root.library.read(cx).artists());

        driven.click_with(named("artist", artists[0].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("artist", artists[1].id.get()), HELD_TO_CHOOSE_APART);
        driven.right_click(named("artist", artists[0].id.get()));

        assert_eq!(
            menu_labels(&mut driven),
            [
                words::menu::play(),
                words::menu::shuffle(),
                words::menu::play_next(),
                words::menu::add_to_queue(),
                "",
                words::menu::add_to_playlist(),
                words::menu::favour()
            ]
        );

        pressed_in_the_menu(&mut driven, words::menu::favour());
        driven.until(|root, cx| {
            let library = root.library.read(cx);
            library.favoured_artist(artists[0].id) && library.favoured_artist(artists[1].id)
        });

        assert!(!driven.read(|root, cx| root.library.read(cx).favoured_artist(artists[2].id)));
    }

    fn three_records_all_favourite(folder: &Folder) -> Arc<Library> {
        for (file, title, artist, album) in [
            ("one.wav", "One", "Kestrel", "Low Tide"),
            ("two.wav", "Two", "Brook Act", "Flocks"),
            ("three.wav", "Three", "Coral Act", "Hope"),
        ] {
            folder.tagged(
                file,
                1,
                &[(b"INAM", title), (b"IART", artist), (b"IPRD", album)],
            );
        }

        let library = catalog();

        Driven::scanned(&library, folder);
        favourite_everything(&library);

        for album in library
            .albums(&resonate_library::AlbumQuery::default())
            .expect("the scanned albums")
        {
            library
                .favour(resonate_library::Favoured::Album(album.id), true)
                .expect("a favourite kept");
        }

        for artist in library
            .artists(&resonate_library::ArtistQuery::default())
            .expect("the scanned artists")
        {
            library
                .favour(resonate_library::Favoured::Artist(artist.id), true)
                .expect("a favourite kept");
        }
        library
    }

    fn favourites_with_shelves(cx: &mut TestAppContext, folder: &Folder) -> (Driven, Arc<Library>) {
        let library = three_records_all_favourite(folder);
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), folder);

        driven.click("tab-favourites");
        driven.until(|root, cx| {
            let held = root.library.read(cx).favourited();
            held.artists == 3 && held.albums == 3
        });

        (driven, library)
    }

    fn the_tracks_of_an_artist(library: &Library, artist: resonate_core::ArtistId) -> TrackId {
        library
            .tracks(&resonate_library::TrackQuery {
                artist: Some(artist),
                ..resonate_library::TrackQuery::default()
            })
            .expect("the artist's tracks")[0]
            .id
    }

    fn the_tracks_of_an_album(library: &Library, album: resonate_core::AlbumId) -> TrackId {
        library
            .tracks(&resonate_library::TrackQuery {
                album: Some(album),
                ..resonate_library::TrackQuery::default()
            })
            .expect("the album's tracks")[0]
            .id
    }

    #[gpui::test]
    fn a_control_click_chooses_favourite_artists_apart_and_the_menu_queues_each_in_turn(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, library) = favourites_with_shelves(cx, &folder);
        let artists = driven.read(|root, cx| root.library.read(cx).favourite_artists());

        driven.click_with(named("artist", artists[2].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("artist", artists[0].id.get()), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
        assert_eq!(
            driven.read(|root, cx| root.reached(cx).map(|reach| reach.shift)),
            Some(Shift::Listing(Listed::FavouriteArtists))
        );
        assert_eq!(driven.read(|root, _| root.pane), Pane::Favourites);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue().len()),
            0
        );

        driven.right_click(named("artist", artists[0].id.get()));

        assert_eq!(
            menu_labels(&mut driven),
            [
                words::menu::play(),
                words::menu::shuffle(),
                words::menu::play_next(),
                words::menu::add_to_queue(),
                "",
                words::menu::add_to_playlist(),
                words::menu::unfavour()
            ]
        );

        pressed_in_the_menu(&mut driven, words::menu::add_to_queue());
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(
            driven.queue(),
            [
                the_tracks_of_an_artist(&library, artists[0].id),
                the_tracks_of_an_artist(&library, artists[2].id)
            ]
        );
    }

    #[gpui::test]
    fn a_control_click_chooses_favourite_albums_apart_and_the_menu_plays_each_in_turn(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, library) = favourites_with_shelves(cx, &folder);
        let albums = driven.read(|root, cx| root.library.read(cx).favourite_albums());

        driven.click_with(named("album", albums[1].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("album", albums[2].id.get()), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [1, 2]);
        assert_eq!(
            driven.read(|root, cx| root.reached(cx).map(|reach| reach.shift)),
            Some(Shift::Listing(Listed::FavouriteAlbums))
        );

        driven.right_click(named("album", albums[1].id.get()));
        pressed_in_the_menu(&mut driven, words::menu::play());
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(
            driven.queue(),
            [
                the_tracks_of_an_album(&library, albums[1].id),
                the_tracks_of_an_album(&library, albums[2].id)
            ]
        );
    }

    #[gpui::test]
    fn a_shift_click_widens_the_choice_along_a_favourites_shelf(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _library) = favourites_with_shelves(cx, &folder);
        let artists = driven.read(|root, cx| root.library.read(cx).favourite_artists());

        driven.click_with(named("artist", artists[0].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(
            named("artist", artists[2].id.get()),
            Modifiers {
                shift: true,
                ..Modifiers::none()
            },
        );

        assert_eq!(chosen_rows(&mut driven), [0, 1, 2]);
    }

    #[gpui::test]
    fn a_plain_click_on_a_favourite_artist_still_opens_it_and_chooses_nothing(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, _library) = favourites_with_shelves(cx, &folder);
        let artists = driven.read(|root, cx| root.library.read(cx).favourite_artists());

        driven.click(named("artist", artists[1].id.get()));

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).selection()),
            Selection::Artist(artists[1].id)
        );
        assert!(chosen_rows(&mut driven).is_empty());
    }

    fn reached_at(driven: &mut Driven) -> Option<(Shift, usize)> {
        driven.read(|root, cx| root.reached(cx).map(|reach| (reach.shift, reach.row)))
    }

    #[gpui::test]
    fn the_arrows_walk_the_favourites_from_the_tracks_up_into_the_shelves_and_back_down(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, _library) = favourites_with_shelves(cx, &folder);
        let tracks = Shift::Listing(Listed::Favourites);
        let albums = Shift::Listing(Listed::FavouriteAlbums);
        let artists = Shift::Listing(Listed::FavouriteArtists);

        driven.cx.simulate_keystrokes("down");

        assert_eq!(reached_at(&mut driven), Some((tracks, 0)));

        driven.cx.simulate_keystrokes("up");

        assert_eq!(reached_at(&mut driven), Some((albums, 0)));

        driven.cx.simulate_keystrokes("up");

        assert_eq!(reached_at(&mut driven), Some((artists, 0)));

        driven.cx.simulate_keystrokes("up");

        assert_eq!(reached_at(&mut driven), Some((artists, 0)));

        driven.cx.simulate_keystrokes("right right right");

        assert_eq!(reached_at(&mut driven), Some((artists, 2)));

        driven.cx.simulate_keystrokes("left");

        assert_eq!(reached_at(&mut driven), Some((artists, 1)));

        driven.cx.simulate_keystrokes("down");

        assert_eq!(reached_at(&mut driven), Some((albums, 0)));

        driven.cx.simulate_keystrokes("down");

        assert_eq!(reached_at(&mut driven), Some((tracks, 0)));

        driven.cx.simulate_keystrokes("down down down");

        assert_eq!(reached_at(&mut driven), Some((tracks, 2)));
    }

    #[gpui::test]
    fn the_arrows_in_the_favourites_pass_over_a_shelf_that_is_empty(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = three_records_all_favourite(&folder);

        for album in library
            .albums(&resonate_library::AlbumQuery::default())
            .expect("the scanned albums")
        {
            library
                .favour(resonate_library::Favoured::Album(album.id), false)
                .expect("a favourite taken back");
        }

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.click("tab-favourites");
        driven.until(|root, cx| {
            let held = root.library.read(cx).favourited();
            held.artists == 3 && held.albums == 0
        });

        driven.cx.simulate_keystrokes("down up");

        assert_eq!(
            reached_at(&mut driven),
            Some((Shift::Listing(Listed::FavouriteArtists), 0))
        );
    }

    #[gpui::test]
    fn a_shelf_alone_is_walked_by_the_arrows_where_no_song_is_a_favourite(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = three_records_all_favourite(&folder);

        for track in library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
        {
            library
                .favour(resonate_library::Favoured::Track(track.id), false)
                .expect("a favourite taken back");
        }

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.click("tab-favourites");
        driven.until(|root, cx| {
            let held = root.library.read(cx).favourited();
            held.artists == 3 && held.albums == 3 && held.tracks == 0
        });

        driven.cx.simulate_keystrokes("down down");

        assert_eq!(
            reached_at(&mut driven),
            Some((Shift::Listing(Listed::FavouriteAlbums), 0))
        );
    }

    #[gpui::test]
    fn ctrl_space_chooses_favourite_artists_apart_and_enter_queues_each_in_turn(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, library) = favourites_with_shelves(cx, &folder);
        let artists = driven.read(|root, cx| root.library.read(cx).favourite_artists());

        driven
            .cx
            .simulate_keystrokes("down up up secondary-shift-down secondary-shift-down ctrl-space");

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
        assert_eq!(
            driven.read(|root, cx| root.reached(cx).map(|reach| reach.shift)),
            Some(Shift::Listing(Listed::FavouriteArtists))
        );

        driven.cx.simulate_keystrokes("ctrl-space");

        assert_eq!(chosen_rows(&mut driven), [0]);

        driven.cx.simulate_keystrokes("ctrl-space enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(
            driven.queue(),
            [
                the_tracks_of_an_artist(&library, artists[0].id),
                the_tracks_of_an_artist(&library, artists[2].id)
            ]
        );
        assert_eq!(driven.read(|root, _| root.pane), Pane::Favourites);
    }

    #[gpui::test]
    fn the_menu_key_on_favourite_albums_chosen_apart_plays_each_in_turn(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, library) = favourites_with_shelves(cx, &folder);
        let albums = driven.read(|root, cx| root.library.read(cx).favourite_albums());

        driven
            .cx
            .simulate_keystrokes("down up secondary-shift-down ctrl-space menu");
        driven.settle();

        assert_eq!(chosen_rows(&mut driven), [0, 1]);
        assert!(driven.read(|root, cx| root.menu_is_open(cx)));

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(
            driven.queue(),
            [
                the_tracks_of_an_album(&library, albums[0].id),
                the_tracks_of_an_album(&library, albums[1].id)
            ]
        );
    }

    #[gpui::test]
    fn the_menu_key_on_one_favourite_artist_offers_that_artists_menu(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _library) = favourites_with_shelves(cx, &folder);

        driven.cx.simulate_keystrokes("down up up menu");
        driven.settle();

        assert_eq!(
            menu_labels(&mut driven)[..4],
            [
                words::menu::play(),
                words::menu::shuffle(),
                words::menu::play_next(),
                words::menu::add_to_queue()
            ]
        );
    }

    #[gpui::test]
    fn enter_on_one_favourite_artist_opens_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _library) = favourites_with_shelves(cx, &folder);
        let artists = driven.read(|root, cx| root.library.read(cx).favourite_artists());

        driven.cx.simulate_keystrokes("down up up right enter");
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).selection()),
            Selection::Artist(artists[1].id)
        );
    }

    #[gpui::test]
    fn enter_on_one_favourite_album_opens_it(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _library) = favourites_with_shelves(cx, &folder);
        let albums = driven.read(|root, cx| root.library.read(cx).favourite_albums());

        driven.cx.simulate_keystrokes("down up right right enter");
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).selection()),
            Selection::Album(albums[2].id)
        );
    }

    #[gpui::test]
    fn an_arrow_gives_up_the_artists_chosen_apart_on_a_shelf(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, _library) = favourites_with_shelves(cx, &folder);
        let artists = driven.read(|root, cx| root.library.read(cx).favourite_artists());

        driven.click_with(named("artist", artists[0].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("artist", artists[1].id.get()), HELD_TO_CHOOSE_APART);
        driven.cx.simulate_keystrokes("right");

        assert_eq!(chosen_rows(&mut driven), [2]);
    }

    #[gpui::test]
    fn unfavouriting_the_artists_chosen_on_the_shelf_lets_go_of_the_choice(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, _library) = favourites_with_shelves(cx, &folder);
        let artists = driven.read(|root, cx| root.library.read(cx).favourite_artists());

        driven.click_with(named("artist", artists[0].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("artist", artists[1].id.get()), HELD_TO_CHOOSE_APART);
        driven.right_click(named("artist", artists[0].id.get()));
        pressed_in_the_menu(&mut driven, words::menu::unfavour());
        driven.until(|root, cx| root.library.read(cx).favourited().artists == 1);

        assert!(chosen_rows(&mut driven).is_empty());
    }

    fn three_playlists_of_a_song_each(
        folder: &Folder,
    ) -> (Arc<Library>, Vec<(resonate_core::PlaylistId, TrackId)>) {
        let library = scanned_catalog(folder, &["Slow Water", "Money", "Time"]);
        let tracks = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks");

        let held = ["Aa", "Bb", "Cc"]
            .into_iter()
            .zip(&tracks)
            .map(|(name, track)| {
                let playlist = library.create_playlist(name).expect("a playlist");

                library
                    .add_to_playlist(playlist, &[resonate_library::Cut::of(track)])
                    .expect("a row put in");
                (playlist, track.id)
            })
            .collect();

        (library, held)
    }

    fn song_of(
        held: &[(resonate_core::PlaylistId, TrackId)],
        playlist: resonate_core::PlaylistId,
    ) -> TrackId {
        held.iter()
            .find(|(held, _)| *held == playlist)
            .map(|(_, track)| *track)
            .expect("a playlist that was made")
    }

    #[gpui::test]
    fn a_control_click_chooses_playlists_apart_and_enter_plays_every_one_chosen(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (library, held) = three_playlists_of_a_song_each(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-playlists");
        driven.until(|root, cx| root.library.read(cx).playlists().len() == 3);

        let listed = driven.read(|root, cx| root.library.read(cx).saved_playlists());

        driven.click_with(named("playlist", listed[0].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("playlist", listed[2].id.get()), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
        assert_eq!(driven.read(|root, cx| root.library.read(cx).opened()), None);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue().len()),
            0
        );

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(
            driven.queue(),
            [song_of(&held, listed[0].id), song_of(&held, listed[2].id)]
        );
    }

    #[gpui::test]
    fn a_plain_click_on_a_playlist_still_opens_it_and_chooses_nothing(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (library, _) = three_playlists_of_a_song_each(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-playlists");
        driven.until(|root, cx| root.library.read(cx).playlists().len() == 3);

        let listed = driven.read(|root, cx| root.library.read(cx).saved_playlists());

        driven.click(named("playlist", listed[1].id.get()));

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).opened()),
            Some(listed[1].id)
        );
        assert!(chosen_rows(&mut driven).is_empty());
    }

    fn a_playlist_of_five_songs_opened(
        cx: &mut TestAppContext,
        folder: &Folder,
    ) -> (Driven, Vec<TrackId>) {
        let library = scanned_catalog(folder, &["Aa", "Bb", "Cc", "Dd", "Ee"]);
        let tracks = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks");
        let playlist = library.create_playlist("Evening").expect("a playlist");
        let cuts: Vec<_> = tracks.iter().map(resonate_library::Cut::of).collect();

        library
            .add_to_playlist(playlist, &cuts)
            .expect("rows put in");

        let mut driven = Driven::opened_in(cx, library, folder);

        driven.click("tab-playlists");
        driven.until(|root, cx| root.library.read(cx).playlists().len() == 1);
        driven.click(named("playlist", playlist.get()));
        driven.until(|root, cx| root.library.read(cx).entries().len() == 5);

        (driven, tracks.iter().map(|track| track.id).collect())
    }

    fn entries_held(driven: &mut Driven) -> Vec<TrackId> {
        driven.read(|root, cx| {
            root.library
                .read(cx)
                .entries()
                .iter()
                .filter_map(|entry| entry.track.as_ref().map(|track| track.id))
                .collect()
        })
    }

    #[gpui::test]
    fn a_control_click_chooses_playlist_rows_apart_and_a_plain_click_still_plays(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);

        driven.click_with(named("entry", 0), HELD_TO_CHOOSE_APART);
        driven.click_with(named("entry", 2), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue().len()),
            0
        );

        driven.click_with(
            named("entry", 4),
            Modifiers {
                shift: true,
                ..Modifiers::none()
            },
        );

        assert_eq!(chosen_rows(&mut driven), [0, 2, 3, 4]);

        driven.click(named("entry", 1));
        driven.until(|root, cx| root.player.read(cx).queue().len() == 5);

        assert_eq!(driven.queue(), ids);
        assert_eq!(chosen_rows(&mut driven), [1]);
    }

    #[gpui::test]
    fn a_playlist_row_plays_the_version_chosen_for_its_song_until_its_own_copy_is_chosen_again(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);
        let song = ids[1];
        let model = driven.read(|root, _| root.library.clone());

        driven.cx.update(|_, cx| {
            model.update(cx, |library, cx| {
                library.choose_version(song, ids[4], String::new(), cx);
            });
        });
        driven.until(|root, cx| {
            let library = root.library.read(cx);
            library.has_a_version_chosen(song)
                && library.has_variants(song)
                && library.has_variants(ids[4])
        });

        driven.click(named("entry", 1));
        driven.until(|root, cx| root.player.read(cx).queue().len() == 5);

        assert_eq!(driven.queue()[..4], [ids[0], ids[4], ids[2], ids[3]]);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.choose_the_version(song, song, "", cx);
        });
        driven.until(|root, cx| !root.library.read(cx).has_a_version_chosen(song));

        assert!(driven.read(|root, cx| root.library.read(cx).has_variants(song)));

        driven.click(named("entry", 1));
        driven.until(|root, cx| {
            root.player
                .read(cx)
                .queue()
                .iter()
                .map(|item| item.id)
                .eq(ids.iter().copied())
        });

        assert_eq!(driven.queue(), ids);
    }

    #[gpui::test]
    fn a_row_menu_built_before_the_queue_moved_acts_on_nothing_of_the_queue_now(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let mut driven = queue_open_for_menus(cx, &folder);

        let drawn_at = driven.read(|root, cx| root.player.read(cx).queued().revision);

        assert!(driven.read(|root, cx| root.player.read(cx).is_queued_at(drawn_at)));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.drop_rows(Shift::Queue, Span::one(2), cx);
        });
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert!(!driven.read(|root, cx| root.player.read(cx).is_queued_at(drawn_at)));

        let before = driven.read(|root, cx| root.player.read(cx).state().queue_position);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.send_by_position_at(drawn_at, Command::JumpTo(1), cx);
        });
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).state().queue_position),
            before
        );
    }

    fn queue_open_for_menus(cx: &mut TestAppContext, folder: &Folder) -> Driven {
        let files: Vec<PathBuf> = ["one", "two", "three"]
            .iter()
            .map(|name| folder.tone(&format!("{name}.wav"), 1))
            .collect();
        let mut driven = Driven::opened_in(cx, catalog(), folder);

        driven.play(&files);
        driven
    }

    #[gpui::test]
    fn rows_held_in_several_chunks_are_queued_in_order_as_they_stand(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);

        let mut tracks = driven.read(|root, cx| root.library.read(cx).held_tracks(&ids));

        tracks.sort_by_key(|track| ids.iter().position(|id| *id == track.id));

        let later = tracks.split_off(2);
        let rows = crate::held::Rows::from(tracks).appended(later);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.play_rows(&rows, 3, cx);
        });
        driven.until(|root, cx| root.player.read(cx).queue().len() == 5);

        assert_eq!(driven.queue(), ids);
    }

    fn opened_playlist(driven: &mut Driven) -> resonate_core::PlaylistId {
        driven
            .read(|root, cx| root.library.read(cx).opened())
            .expect("a playlist is open")
    }

    fn moved_behind_the_window(
        root: &RootView,
        playlist: resonate_core::PlaylistId,
        cx: &gpui::App,
    ) {
        root.library
            .read(cx)
            .catalog()
            .move_in_playlist(playlist, Span::one(4), 0)
            .expect("another edit lands first");
    }

    fn refusal_told_and_the_other_edit_drawn(driven: &mut Driven, last: TrackId) {
        driven.until_said(|said| said.contains("changed first"));
        driven.until(|root, cx| {
            root.library
                .read(cx)
                .entries()
                .first()
                .and_then(|entry| entry.track.as_ref())
                .is_some_and(|track| track.id == last)
        });
    }

    #[gpui::test]
    fn a_playlist_row_taken_out_after_another_edit_landed_first_is_refused_and_said(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);
        let playlist = opened_playlist(&mut driven);

        driven.root.update(&mut driven.cx, |root, cx| {
            moved_behind_the_window(root, playlist, cx);
            root.drop_rows(Shift::Playlist(playlist), Span::one(0), cx);
        });
        refusal_told_and_the_other_edit_drawn(&mut driven, ids[4]);

        assert_eq!(
            entries_held(&mut driven),
            [ids[4], ids[0], ids[1], ids[2], ids[3]]
        );
    }

    #[gpui::test]
    fn a_playlist_row_moved_after_another_edit_landed_first_is_refused_and_said(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);
        let playlist = opened_playlist(&mut driven);

        driven.root.update(&mut driven.cx, |root, cx| {
            moved_behind_the_window(root, playlist, cx);
            root.shift_rows(Shift::Playlist(playlist), Span::one(0), 2, cx);
        });
        refusal_told_and_the_other_edit_drawn(&mut driven, ids[4]);

        assert_eq!(
            entries_held(&mut driven),
            [ids[4], ids[0], ids[1], ids[2], ids[3]]
        );
    }

    #[gpui::test]
    fn rows_dropped_into_a_playlist_after_another_edit_landed_first_are_refused_and_said(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);
        let playlist = opened_playlist(&mut driven);

        let dropped = driven.read(|root, cx| root.library.read(cx).held_tracks(&ids[..1]));

        driven.root.update(&mut driven.cx, |root, cx| {
            let drawn = root.library.read(cx).playlist_as_drawn();

            moved_behind_the_window(root, playlist, cx);
            root.landed(
                &dropped,
                crate::views::reorder::LiftedTo::PlaylistAt(playlist, 1),
                drawn,
                cx,
            );
        });
        refusal_told_and_the_other_edit_drawn(&mut driven, ids[4]);

        assert_eq!(
            entries_held(&mut driven),
            [ids[4], ids[0], ids[1], ids[2], ids[3]]
        );
    }

    #[gpui::test]
    fn rows_carried_over_a_playlist_that_has_since_moved_are_not_dropped(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);
        let playlist = opened_playlist(&mut driven);

        let carried = driven.read(|root, cx| crate::views::reorder::Carried {
            shift: Shift::Playlist(playlist),
            rows: crate::views::reorder::Chosen::of(Span::one(0)),
            title: "Aa".into(),
            over: crate::views::reorder::CarriedOver::Entries(root.library.read(cx).entries()),
        });

        assert!(driven.read(|root, cx| root.carried_over_what_is_drawn(&carried, cx)));

        driven.read(|root, cx| moved_behind_the_window(root, playlist, cx));
        driven.until(|root, cx| {
            root.library
                .read(cx)
                .entries()
                .first()
                .and_then(|entry| entry.track.as_ref())
                .is_some_and(|track| track.id == ids[4])
        });

        assert!(!driven.read(|root, cx| root.carried_over_what_is_drawn(&carried, cx)));
    }

    #[gpui::test]
    fn taking_out_playlist_rows_chosen_apart_is_one_edit_and_one_undo(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);

        driven.click_with(named("entry", 0), HELD_TO_CHOOSE_APART);
        driven.click_with(named("entry", 2), HELD_TO_CHOOSE_APART);
        driven.cx.simulate_keystrokes("delete");
        driven.until(|root, cx| root.library.read(cx).entries().len() == 3);

        assert_eq!(entries_held(&mut driven), [ids[1], ids[3], ids[4]]);
        assert_eq!(chosen_rows(&mut driven), [0]);

        driven
            .root
            .update(&mut driven.cx, |root, cx| root.undo_edit(cx));
        driven.until(|root, cx| root.library.read(cx).entries().len() == 5);

        assert_eq!(entries_held(&mut driven), ids);
    }

    #[gpui::test]
    fn dragging_a_playlist_row_chosen_apart_gathers_every_chosen_row_where_it_drops(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);

        driven.click_with(named("entry", 0), HELD_TO_CHOOSE_APART);
        driven.click_with(named("entry", 2), HELD_TO_CHOOSE_APART);

        let from = driven.centre_of(named("entry", 0));
        let onto = driven.centre_of(named("entry", 4));

        driven.drag(from, onto);
        driven.until(|root, cx| {
            root.library
                .read(cx)
                .entries()
                .first()
                .and_then(|entry| entry.track.as_ref())
                .is_some_and(|track| track.title != "Aa")
        });

        assert_eq!(
            entries_held(&mut driven),
            [ids[1], ids[3], ids[4], ids[0], ids[2]]
        );
        assert_eq!(chosen_rows(&mut driven), [3, 4]);

        driven
            .root
            .update(&mut driven.cx, |root, cx| root.undo_edit(cx));
        driven.until(|root, cx| {
            root.library
                .read(cx)
                .entries()
                .first()
                .and_then(|entry| entry.track.as_ref())
                .is_some_and(|track| track.title == "Aa")
        });

        assert_eq!(entries_held(&mut driven), ids);
    }

    #[gpui::test]
    fn the_move_keys_gather_playlist_rows_chosen_apart_one_place_down(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let (mut driven, ids) = a_playlist_of_five_songs_opened(cx, &folder);

        driven.click_with(named("entry", 0), HELD_TO_CHOOSE_APART);
        driven.click_with(named("entry", 2), HELD_TO_CHOOSE_APART);
        driven.cx.simulate_keystrokes("alt-down");
        driven.until(|root, cx| {
            root.library
                .read(cx)
                .entries()
                .first()
                .and_then(|entry| entry.track.as_ref())
                .is_some_and(|track| track.title != "Aa")
        });

        assert_eq!(
            entries_held(&mut driven),
            [ids[1], ids[3], ids[0], ids[2], ids[4]]
        );
        assert_eq!(chosen_rows(&mut driven), [2, 3]);
    }

    fn searched_for_slow_water(driven: &mut Driven) {
        driven.click("tab-tracks");

        let model = driven.read(|root, _| root.library.clone());

        driven.cx.update(|_, cx| {
            model.update(cx, |library, cx| {
                library.set_query("slow water".to_owned(), cx)
            });
        });
    }

    #[gpui::test]
    fn a_control_click_chooses_top_results_songs_apart_and_enter_plays_them(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        for title in ["Slow Water One", "Slow Water Two", "Slow Water Three"] {
            folder.tagged(&format!("{title}.wav"), 1, &[(b"INAM", title)]);
        }

        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        searched_for_slow_water(&mut driven);
        driven.until(|root, cx| root.library.read(cx).listing().len() == 3);

        let ids = listed_ids(&mut driven);

        driven.click_with(named("track", ids[0].get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("track", ids[2].get()), HELD_TO_CHOOSE_APART);

        assert_eq!(chosen_rows(&mut driven), [0, 2]);
        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).queue().len()),
            0
        );

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(driven.queue(), [ids[0], ids[2]]);
    }

    #[gpui::test]
    fn the_keys_choose_top_results_songs_and_never_an_artist_or_an_album(cx: &mut TestAppContext) {
        let folder = Folder::new();

        for title in ["Slow Water One", "Slow Water Two"] {
            folder.tagged(
                &format!("{title}.wav"),
                1,
                &[
                    (b"INAM", title),
                    (b"IART", "Slow Water"),
                    (b"IPRD", "Slow Water"),
                ],
            );
        }

        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        searched_for_slow_water(&mut driven);
        driven.until(|root, cx| {
            let library = root.library.read(cx);
            library.listing().len() == 2
                && !library.artists().is_empty()
                && !library.albums().is_empty()
        });

        driven.focus(|root| &root.typed.search);

        for key in [
            "down",
            "secondary-shift-down",
            "secondary-shift-down",
            "ctrl-space",
        ] {
            driven.cx.simulate_keystrokes(key);
            driven.settle();
        }

        assert_eq!(chosen_rows(&mut driven), [0, 1]);
        assert_eq!(
            driven.read(|root, cx| root.reached(cx).map(|reach| reach.row)),
            Some(1)
        );
    }

    #[gpui::test]
    fn the_menu_of_playlists_chosen_apart_queues_the_songs_of_each_and_nothing_else(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let (library, held) = three_playlists_of_a_song_each(&folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-playlists");
        driven.until(|root, cx| root.library.read(cx).playlists().len() == 3);

        let listed = driven.read(|root, cx| root.library.read(cx).saved_playlists());

        driven.click_with(named("playlist", listed[0].id.get()), HELD_TO_CHOOSE_APART);
        driven.click_with(named("playlist", listed[1].id.get()), HELD_TO_CHOOSE_APART);
        driven.right_click(named("playlist", listed[0].id.get()));

        assert_eq!(
            menu_labels(&mut driven),
            [
                words::menu::play(),
                words::menu::play_next(),
                words::menu::add_to_queue()
            ]
        );

        pressed_in_the_menu(&mut driven, words::menu::add_to_queue());
        driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

        assert_eq!(
            driven.queue(),
            [song_of(&held, listed[0].id), song_of(&held, listed[1].id)]
        );
    }

    #[gpui::test]
    fn opening_an_album_lets_go_of_the_row_reached_in_the_listing_before(cx: &mut TestAppContext) {
        let folder = Folder::new();

        folder.tagged("one.wav", 1, &[(b"INAM", "One"), (b"IPRD", "Low Tide")]);
        folder.tagged("two.wav", 1, &[(b"INAM", "Two"), (b"IPRD", "Low Tide")]);
        folder.tagged("three.wav", 1, &[(b"INAM", "Three"), (b"IPRD", "Other")]);

        let library = catalog();

        Driven::scanned(&library, &folder);

        let album = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
            .into_iter()
            .find_map(|track| track.album_id)
            .expect("an album the tags named");
        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 3);

        reached_in_the_tracks(&mut driven, 2);

        assert_eq!(reach_in_the_tracks(&mut driven), Some(Span::one(2)));

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.opened(Selection::Album(album), cx));
        });
        driven.settle();

        assert_eq!(reach_in_the_tracks(&mut driven), None);
    }

    #[gpui::test]
    fn an_order_or_reading_change_lets_go_of_the_row_reached_so_it_names_no_other_song(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time"]);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 3);

        reached_in_the_tracks(&mut driven, 1);

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.library
                    .update(cx, |library, cx| library.order_tracks(SortOrder::Title, cx));
            });
        });
        driven.settle();

        assert_eq!(reach_in_the_tracks(&mut driven), None);

        reached_in_the_tracks(&mut driven, 1);
        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.library.update(cx, |library, cx| {
                    library.read_tracks(Direction::Descending, cx)
                });
            });
        });
        driven.settle();

        assert_eq!(reach_in_the_tracks(&mut driven), None);

        reached_in_the_tracks(&mut driven, 1);
        driven.settle();

        assert_eq!(reach_in_the_tracks(&mut driven), Some(Span::one(1)));
    }

    #[gpui::test]
    fn a_queue_row_reached_is_kept_across_a_change_of_the_tracks_order(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Slow Water", "Money", "Time"]);
        let files: Vec<PathBuf> = ["Slow Water", "Money", "Time"]
            .iter()
            .map(|title| folder.path().join(format!("{title}.wav")))
            .collect();

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.play(&files);
        driven.click("queue");

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.reach_at(Shift::Queue, 1, false, cx));
        });
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.reaching(Shift::Queue, cx)),
            Some(Span::one(1))
        );

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.library
                    .update(cx, |library, cx| library.order_tracks(SortOrder::Title, cx));
            });
        });
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.reaching(Shift::Queue, cx)),
            Some(Span::one(1))
        );
    }

    #[gpui::test]
    fn pasting_at_the_window_puts_the_words_in_the_search(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        driven.cx.update(|_, cx| {
            cx.write_clipboard(
                ClipboardKind::Standard,
                gpui::ClipboardItem::new_string("rush of".to_owned()),
            );
        });
        driven.cx.simulate_keystrokes("secondary-v");
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
            "rush of"
        );
    }

    #[gpui::test]
    fn the_caret_blinks_as_the_desktop_says_and_holds_still_where_it_says_not_to(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        driven.cx.simulate_keystrokes("secondary-f");
        driven.settle();

        let lit =
            |driven: &mut Driven| driven.read(|root, cx| root.typed.search.read(cx).caret_is_lit());
        let mut seen_dark = false;

        for _ in 0..40 {
            driven.cx.advance_clock(FRAME * 4);
            driven.settle();
            seen_dark |= !lit(&mut driven);
        }

        assert!(seen_dark, "the caret never blinked");

        let caret = driven
            .cx
            .update(|_, cx| cx.global::<ResonateApp>().caret.clone());

        caret.steady();
        driven.cx.advance_clock(Duration::from_secs(2));
        driven.settle();

        for _ in 0..40 {
            driven.cx.advance_clock(FRAME * 4);
            driven.settle();

            assert!(
                lit(&mut driven),
                "a caret the desktop holds still went dark"
            );
        }
    }

    #[gpui::test]
    fn the_way_back_and_forward_crosses_from_one_category_to_another(cx: &mut TestAppContext) {
        let folder = Folder::new();

        folder.tagged(
            "01.wav",
            1,
            &[(b"INAM", "Slow Water"), (b"IPRD", "Low Tide")],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.click("tab-albums");
        driven.click("tab-artists");

        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.go_back(cx)));
        driven.settle();

        assert_eq!(driven.read(|root, _| root.pane), Pane::Albums);

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.go_back(cx)));
        driven.settle();

        assert_eq!(driven.read(|root, _| root.pane), Pane::Tracks);

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.go_forward(cx)));
        driven.settle();

        assert_eq!(driven.read(|root, _| root.pane), Pane::Albums);
        assert_eq!(
            driven.read(|root, _| root.titled.as_ref().map(ToString::to_string)),
            Some("Resonate".to_owned()),
            "a window playing nothing was not titled by the app"
        );
    }

    #[gpui::test]
    fn the_way_back_on_the_page_keeps_to_the_tab_pressed_and_follows_a_link_across(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged(
            "01.wav",
            1,
            &[
                (b"INAM", "Slow Water"),
                (b"IPRD", "Low Tide"),
                (b"IART", "Example Band"),
            ],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let track = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .clone();
        let album = crate::Selection::Album(track.album_id.expect("an album the tags named"));
        let artist = crate::Selection::Artist(track.artist_id.expect("an artist the tags named"));
        let mut driven = Driven::opened_in(cx, library, &folder);

        let root = driven.root.clone();
        let standing = |driven: &mut Driven| {
            driven.read(|root, cx| (root.in_front(cx), root.library.read(cx).selection()))
        };
        let stepped_back = |driven: &mut Driven| {
            driven
                .cx
                .update(|_, cx| root.update(cx, |root, cx| root.step_back(cx)));
            driven.settle();
        };

        driven.click("tab-albums");
        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.opened(album, cx));
        });
        driven.settle();
        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.opened(artist, cx));
        });
        driven.settle();

        stepped_back(&mut driven);

        let followed_back = standing(&mut driven);

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.opened(artist, cx));
        });
        driven.settle();
        driven.click("tab-albums");

        let pressed = standing(&mut driven);

        stepped_back(&mut driven);

        let within_the_tab = standing(&mut driven);

        stepped_back(&mut driven);

        let at_its_top = standing(&mut driven);

        stepped_back(&mut driven);

        let stays = standing(&mut driven);

        assert_eq!(
            followed_back,
            (Pane::Albums, album),
            "a link was not followed back"
        );
        assert_eq!(pressed.0, Pane::Albums);
        assert_eq!(within_the_tab, (Pane::Albums, album));
        assert_eq!(at_its_top, (Pane::Albums, crate::Selection::Everything));
        assert_eq!(stays.0, Pane::Albums, "the way back left the tab pressed");

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.go_back(cx)));
        driven.settle();

        assert_ne!(
            standing(&mut driven).0,
            Pane::Albums,
            "the mouse's back button no longer crosses to the tab left"
        );
    }

    fn standing_page(driven: &mut Driven) -> (Pane, crate::Selection) {
        driven.read(|root, cx| (root.pane, root.library.read(cx).selection()))
    }

    fn went_back(driven: &mut Driven) {
        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.go_back(cx)));
        driven.settle();
    }

    fn went_forward(driven: &mut Driven) {
        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.go_forward(cx)));
        driven.settle();
    }

    fn opened_the_page(driven: &mut Driven, selection: crate::Selection) {
        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.opened(selection, cx)));
        driven.settle();
    }

    fn pressed_the_mouse_to(driven: &mut Driven, direction: NavigationDirection) {
        let at = point(px(WIDE * 0.6), px(TALL * 0.5));

        driven.hover(at);
        driven
            .cx
            .simulate_mouse_down(at, MouseButton::Navigate(direction), Modifiers::none());
        driven
            .cx
            .simulate_mouse_up(at, MouseButton::Navigate(direction), Modifiers::none());
        driven.settle();
    }

    fn one_album_by_one_artist(
        cx: &mut TestAppContext,
    ) -> (Driven, crate::Selection, crate::Selection) {
        let folder = Folder::new();

        folder.tagged(
            "01.wav",
            1,
            &[
                (b"INAM", "Slow Water"),
                (b"IPRD", "Low Tide"),
                (b"IART", "Example Band"),
            ],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let track = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .clone();
        let album = crate::Selection::Album(track.album_id.expect("an album the tags named"));
        let artist = crate::Selection::Artist(track.artist_id.expect("an artist the tags named"));
        let driven = Driven::opened_in(cx, library, &folder);

        (driven, album, artist)
    }

    #[gpui::test]
    fn the_way_back_and_forward_crosses_a_page_opened_from_a_pane(cx: &mut TestAppContext) {
        let (mut driven, album, _) = one_album_by_one_artist(cx);

        let opened_on = standing_page(&mut driven);

        driven.click("tab-albums");
        opened_the_page(&mut driven, album);

        let on_the_page = standing_page(&mut driven);

        went_back(&mut driven);

        let back_on_the_pane = standing_page(&mut driven);

        went_forward(&mut driven);

        let forward_on_the_page = standing_page(&mut driven);

        went_forward(&mut driven);

        let nothing_further = standing_page(&mut driven);

        went_back(&mut driven);
        went_back(&mut driven);

        let back_where_it_opened = standing_page(&mut driven);

        went_back(&mut driven);

        let nothing_further_back = standing_page(&mut driven);

        assert_eq!(on_the_page, (Pane::Tracks, album));
        assert_eq!(
            back_on_the_pane,
            (Pane::Albums, crate::Selection::Everything)
        );
        assert_eq!(forward_on_the_page, on_the_page);
        assert_eq!(
            nothing_further, on_the_page,
            "a way forward went past the last page"
        );
        assert_eq!(back_where_it_opened, opened_on);
        assert_eq!(
            nothing_further_back, opened_on,
            "a way back went past the first page"
        );
    }

    #[gpui::test]
    fn a_step_taken_after_going_back_leaves_nothing_ahead(cx: &mut TestAppContext) {
        let (mut driven, album, artist) = one_album_by_one_artist(cx);

        driven.click("tab-tracks");
        driven.click("tab-albums");
        went_back(&mut driven);
        driven.click("tab-artists");
        went_forward(&mut driven);

        let after_a_tab = standing_page(&mut driven);

        driven.click("tab-albums");
        opened_the_page(&mut driven, artist);
        went_back(&mut driven);
        opened_the_page(&mut driven, album);
        went_forward(&mut driven);

        let after_a_page = standing_page(&mut driven);

        assert_eq!(
            after_a_tab,
            (Pane::Artists, crate::Selection::Everything),
            "a tab pressed after going back left the way forward standing"
        );
        assert_eq!(
            after_a_page,
            (Pane::Tracks, album),
            "a page opened after going back left the way forward standing"
        );
    }

    #[gpui::test]
    fn a_search_shown_over_everything_forgets_the_way_back_and_forward(cx: &mut TestAppContext) {
        let (mut driven, album, _) = one_album_by_one_artist(cx);

        driven.click("tab-tracks");
        driven.click("tab-albums");
        opened_the_page(&mut driven, album);
        driven.click("tab-artists");
        went_back(&mut driven);

        let root = driven.root.clone();

        driven.cx.update(|window, cx| {
            root.update(cx, |root, cx| {
                root.search_instead("Slow".to_owned(), window, cx);
            });
        });
        driven.settle();

        let searched_on = standing_page(&mut driven);

        went_back(&mut driven);

        let after_back = standing_page(&mut driven);

        went_forward(&mut driven);

        let after_forward = standing_page(&mut driven);

        assert_eq!(searched_on.1, crate::Selection::Everything);
        assert_eq!(after_back, searched_on, "a search left a way back standing");
        assert_eq!(
            after_forward, searched_on,
            "a search left a way forward standing"
        );
    }

    #[gpui::test]
    fn the_mouses_back_and_forward_buttons_walk_the_way_and_rest_when_turned_off(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, album, _) = one_album_by_one_artist(cx);

        driven.click("tab-tracks");
        driven.click("tab-albums");
        opened_the_page(&mut driven, album);
        pressed_the_mouse_to(&mut driven, NavigationDirection::Back);

        let back_once = standing_page(&mut driven);

        pressed_the_mouse_to(&mut driven, NavigationDirection::Back);

        let back_twice = standing_page(&mut driven);

        pressed_the_mouse_to(&mut driven, NavigationDirection::Forward);

        let forward_once = standing_page(&mut driven);

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|global, _| global.mouse_navigation = false);
        });

        let root = driven.root.clone();

        driven
            .cx
            .update(|_, cx| root.update(cx, |_, cx| cx.notify()));
        driven.settle();
        pressed_the_mouse_to(&mut driven, NavigationDirection::Back);

        let turned_off = standing_page(&mut driven);

        assert_eq!(back_once, (Pane::Albums, crate::Selection::Everything));
        assert_eq!(back_twice, (Pane::Tracks, crate::Selection::Everything));
        assert_eq!(forward_once, back_once);
        assert_eq!(
            turned_off, forward_once,
            "the mouse's back button walked with Mouse navigation off"
        );
    }

    fn track_rows(driven: &mut Driven) -> gpui::UniformListScrollHandle {
        driven.read(|root, cx| root.scrolls(cx).track_rows.clone())
    }

    fn playlist_rows(driven: &mut Driven) -> gpui::UniformListScrollHandle {
        driven.read(|root, cx| root.scrolls(cx).playlist_rows.clone())
    }

    fn offset_of(rows: &gpui::UniformListScrollHandle) -> Pixels {
        rows.0.borrow().base_handle.offset().y
    }

    fn track_rows_offset(driven: &mut Driven) -> Pixels {
        offset_of(&track_rows(driven))
    }

    fn opened_rows_order(driven: &mut Driven) -> (resonate_library::RowOrder, Direction, bool) {
        driven.read(|root, cx| {
            let orders = root.orders(cx);
            (orders.row_order, orders.row_reading, orders.keeping)
        })
    }

    fn eighty_tracks_scrolled(cx: &mut TestAppContext) -> (Driven, Pixels) {
        let folder = Folder::new();

        for nth in 0..80 {
            folder.tagged(
                &format!("{nth:02}.wav"),
                1,
                &[(b"INAM", &format!("Track {nth}")), (b"IPRD", "Low Tide")],
            );
        }

        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 80);

        let middle = point(px(WIDE * 0.6), px(TALL * 0.5));

        driven.scroll_at(middle, 1_000.0);
        driven.scroll_at(middle, 37.0);

        let left_at = track_rows_offset(&mut driven);

        assert!(left_at < px(-500.0), "the list did not scroll: {left_at:?}");

        (driven, left_at)
    }

    #[gpui::test]
    fn clearing_a_search_lands_the_tracks_where_they_were_scrolled(cx: &mut TestAppContext) {
        let (mut driven, left_at) = eighty_tracks_scrolled(cx);

        driven.focus(|root| &root.typed.search);
        driven.cx.simulate_input("track 7");
        driven.settle();
        driven.click("search-songs");

        let base = track_rows(&mut driven).0.borrow().base_handle.clone();

        base.set_offset(point(px(0.0), px(0.0)));
        driven.cx.simulate_keystrokes("escape");
        driven.until(|root, _| root.landing_on.is_none());
        driven.settle();

        let landed = track_rows_offset(&mut driven);

        assert!(
            (f32::from(landed) - f32::from(left_at)).abs() < 1.0,
            "clearing the search landed at {landed:?} where the list was left at {left_at:?}"
        );
    }

    #[gpui::test]
    fn the_tracks_are_drawn_where_they_were_scrolled_after_other_panes_were_shown(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, left_at) = eighty_tracks_scrolled(cx);

        driven.click("tab-albums");
        driven.click("tab-statistics");
        driven.click("tab-tracks");
        driven.settle();

        let landed = track_rows_offset(&mut driven);

        assert!(
            (f32::from(landed) - f32::from(left_at)).abs() < 1.0,
            "the tracks came back at {landed:?} where they were left at {left_at:?}"
        );
    }

    #[gpui::test]
    fn each_playlist_is_drawn_where_it_was_scrolled_when_it_is_opened_again(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        for nth in 0..80 {
            folder.tagged(
                &format!("{nth:02}.wav"),
                1,
                &[(b"INAM", &format!("Track {nth}")), (b"IPRD", "Low Tide")],
            );
        }

        let library = catalog();

        Driven::scanned(&library, &folder);

        let cuts: Vec<_> = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
            .iter()
            .map(resonate_library::Cut::of)
            .collect();
        let long = library.create_playlist("Long").expect("a playlist");

        library
            .add_to_playlist(long, &cuts)
            .expect("the rows put in");

        let other = library.create_playlist("Other").expect("a playlist");

        library
            .add_to_playlist(other, &cuts)
            .expect("the rows put in");

        let mut driven = Driven::opened_in(cx, library, &folder);
        let open = |driven: &mut Driven, playlist| {
            driven.root.update(&mut driven.cx, |root, cx| {
                root.show_playlist(Some(playlist), cx);
                root.set_pane(Pane::Playlists, cx);
            });
            driven.until(|root, cx| root.library.read(cx).entries().len() == 80);
            driven.settle();
        };

        open(&mut driven, long);

        let middle = point(px(WIDE * 0.6), px(TALL * 0.5));

        driven.scroll_at(middle, 1_000.0);
        driven.scroll_at(middle, 37.0);

        let left_at = offset_of(&playlist_rows(&mut driven));

        assert!(
            left_at < px(-500.0),
            "the playlist did not scroll: {left_at:?}"
        );

        open(&mut driven, other);

        assert_eq!(offset_of(&playlist_rows(&mut driven)), px(0.0));

        driven.click("tab-albums");
        open(&mut driven, long);

        let landed = offset_of(&playlist_rows(&mut driven));

        assert!(
            (f32::from(landed) - f32::from(left_at)).abs() < 1.0,
            "the playlist came back at {landed:?} where it was left at {left_at:?}"
        );
    }

    #[gpui::test]
    fn a_playlists_order_chosen_and_kept_is_drawn_again_after_another_pane_and_playlist(
        cx: &mut TestAppContext,
    ) {
        use resonate_library::RowOrder;

        let folder = Folder::new();
        let library = scanned_catalog(&folder, &["Harbour Lights", "Money", "Time"]);
        let cuts: Vec<_> = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")
            .iter()
            .map(resonate_library::Cut::of)
            .collect();
        let kept = library.create_playlist("Kept").expect("a playlist");

        library
            .add_to_playlist(kept, &cuts)
            .expect("the rows put in");

        let other = library.create_playlist("Other").expect("a playlist");
        let mut driven = Driven::opened_in(cx, library, &folder);
        let titles = |driven: &mut Driven| -> Vec<String> {
            driven.read(|root, cx| {
                root.library
                    .read(cx)
                    .entries()
                    .iter()
                    .filter_map(|entry| entry.track.as_ref().map(|track| track.title.clone()))
                    .collect()
            })
        };
        let show = |driven: &mut Driven, playlist| {
            driven.root.update(&mut driven.cx, |root, cx| {
                root.show_playlist(Some(playlist), cx);
                root.set_pane(Pane::Playlists, cx);
            });
            driven.settle();
        };

        show(&mut driven, kept);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.keep_in_order(kept, true, cx);
            root.put_in_order(kept, RowOrder::Title, Direction::Descending, cx);
        });
        driven.until(|root, cx| {
            root.library
                .read(cx)
                .saved_playlist(kept)
                .is_some_and(|playlist| playlist.kept.is_some())
        });
        driven.settle();

        assert_eq!(
            opened_rows_order(&mut driven),
            (RowOrder::Title, Direction::Descending, true)
        );
        assert_eq!(titles(&mut driven), ["Time", "Money", "Harbour Lights"]);

        driven.click("tab-albums");
        driven.click("tab-playlists");

        assert_eq!(
            opened_rows_order(&mut driven),
            (RowOrder::Title, Direction::Descending, true)
        );
        assert_eq!(titles(&mut driven), ["Time", "Money", "Harbour Lights"]);

        show(&mut driven, other);

        assert_eq!(
            opened_rows_order(&mut driven),
            (RowOrder::default(), Direction::default(), false)
        );

        show(&mut driven, kept);

        assert_eq!(
            opened_rows_order(&mut driven),
            (RowOrder::Title, Direction::Descending, true)
        );
        assert_eq!(titles(&mut driven), ["Time", "Money", "Harbour Lights"]);
    }

    #[gpui::test]
    fn a_row_reached_in_the_tracks_is_walked_widened_and_found_again_after_another_pane(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        for title in ["Slow Water", "Money", "Time"] {
            folder.tagged(
                &format!("{title}.wav"),
                1,
                &[(b"INAM", title), (b"IPRD", "Low Tide")],
            );
        }

        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);
        let tracks = Shift::Listing(Listed::Tracks);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 3);

        driven.cx.simulate_keystrokes("down");
        driven.settle();

        assert_eq!(reached_at(&mut driven), Some((tracks, 0)));

        driven.cx.simulate_keystrokes("down shift-down");
        driven.settle();

        assert_eq!(reach_in_the_tracks(&mut driven), Some(Span::between(1, 2)));

        driven.click("tab-albums");
        driven.click("tab-tracks");

        assert_eq!(reached_at(&mut driven), Some((tracks, 2)));
        assert_eq!(reach_in_the_tracks(&mut driven), Some(Span::between(1, 2)));

        driven.cx.simulate_keystrokes("up");
        driven.settle();

        assert_eq!(reached_at(&mut driven), Some((tracks, 0)));

        driven.click("tab-albums");
        driven.cx.simulate_keystrokes("down");
        driven.settle();

        assert_eq!(
            reached_at(&mut driven),
            Some((Shift::Listing(Listed::Albums), 0))
        );
        assert_eq!(reach_in_the_tracks(&mut driven), None);
    }

    #[gpui::test]
    fn the_way_back_lands_on_the_pixel_the_list_was_left_at(cx: &mut TestAppContext) {
        let folder = Folder::new();

        for nth in 0..80 {
            folder.tagged(
                &format!("{nth:02}.wav"),
                1,
                &[(b"INAM", &format!("Track {nth}")), (b"IPRD", "Low Tide")],
            );
        }

        let library = catalog();

        Driven::scanned(&library, &folder);

        let album = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .album_id
            .expect("an album the tags named");
        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.click("tab-tracks");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 80);

        let middle = point(px(WIDE * 0.6), px(TALL * 0.5));

        driven.scroll_at(middle, 1_000.0);
        driven.scroll_at(middle, 37.0);

        let left_at = track_rows_offset(&mut driven);

        assert!(left_at < px(-500.0), "the list did not scroll: {left_at:?}");

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.opened(crate::Selection::Album(album), cx);
            });
        });
        driven.settle();
        driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.go_back(cx)));
        driven.until(|root, _| root.landing_on.is_none());
        driven.settle();

        let landed = track_rows_offset(&mut driven);

        assert!(
            (f32::from(landed) - f32::from(left_at)).abs() < 1.0,
            "the way back landed at {landed:?} where the list was left at {left_at:?}"
        );
    }

    #[gpui::test]
    fn an_album_opened_and_then_forgotten_is_left_rather_than_headed_by_its_number(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged("one.wav", 1, &[(b"INAM", "One"), (b"IPRD", "Low Tide")]);

        let library = catalog();

        Driven::scanned(&library, &folder);

        let album = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .album_id
            .expect("an album the tags named");
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.opened(crate::Selection::Album(album), cx);
            });
        });
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).selection()),
            crate::Selection::Album(album)
        );

        let roots = library.roots().expect("the roots read");

        for held in roots {
            library.remove_root(&held).expect("the root is forgotten");
        }

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| {
                root.library.update(cx, |model, cx| model.reload(cx))
            });
        });
        driven.until(|root, cx| root.library.read(cx).selection() == crate::Selection::Everything);
    }

    #[derive(Debug, PartialEq, Eq)]
    struct ArtistShelf {
        name: String,
        records: Vec<String>,
        albums: u32,
        tracks: u32,
    }

    fn artist_shelf_of(root: &RootView, cx: &gpui::App) -> Option<ArtistShelf> {
        let around = root.around_the_rows(cx);
        let detail = around.artist.as_ref()?;
        let mut records: Vec<String> = around
            .records
            .iter()
            .map(|album| album.title.clone())
            .collect();

        records.sort();

        let totals = around.totals;

        Some(ArtistShelf {
            name: detail.name.clone(),
            records,
            albums: totals.albums,
            tracks: totals.tracks,
        })
    }

    fn artist_shelf(driven: &mut Driven) -> Option<ArtistShelf> {
        driven.read(artist_shelf_of)
    }

    fn instead_of(root: &RootView, cx: &gpui::App) -> Option<String> {
        root.around_the_rows(cx).instead.clone()
    }

    fn spelled_instead(driven: &mut Driven) -> Option<String> {
        driven.read(instead_of)
    }

    fn pressings_held(
        root: &RootView,
        cx: &gpui::App,
        album: resonate_core::AlbumId,
    ) -> Option<crate::Pressings> {
        root.pressings_of(album, cx).cloned()
    }

    fn pressings_of(
        driven: &mut Driven,
        album: resonate_core::AlbumId,
    ) -> Option<crate::Pressings> {
        driven.read(|root, cx| pressings_held(root, cx, album))
    }

    fn kestrel_and_third_band(folder: &Folder) {
        for (file, title, artist, album) in [
            ("one.wav", "La Mer d'Argent", "Kestrel", "Salt Meadow"),
            ("two.wav", "Marta Watch the Tide", "Kestrel", "Salt Meadow"),
            ("three.wav", "Drifter", "Brook Act", "Soft Brass"),
        ] {
            folder.tagged(
                file,
                1,
                &[(b"INAM", title), (b"IART", artist), (b"IPRD", album)],
            );
        }
    }

    fn the_artist_named(library: &Library, name: &str) -> resonate_core::ArtistId {
        library
            .artists(&resonate_library::ArtistQuery::default())
            .expect("the scanned artists")
            .into_iter()
            .find(|artist| artist.name == name)
            .expect("an artist the tags named")
            .id
    }

    fn open_the_artist(driven: &mut Driven, artist: resonate_core::ArtistId) {
        driven.root.update(&mut driven.cx, |root, cx| {
            root.opened(Selection::Artist(artist), cx);
        });
        driven.until(|root, cx| {
            root.library.read(cx).selection() == Selection::Artist(artist)
                && artist_shelf_of(root, cx).is_some()
        });
        driven.settle();
    }

    #[gpui::test]
    fn an_artist_opened_is_headed_by_its_name_and_shelves_each_record_it_holds(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        kestrel_and_third_band(&folder);
        folder.tagged(
            "four.wav",
            1,
            &[
                (b"INAM", "Venus"),
                (b"IART", "Kestrel"),
                (b"IPRD", "Tide Radio"),
            ],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let kestrel = the_artist_named(&library, "Kestrel");
        let mut driven = Driven::opened_in(cx, library, &folder);

        assert_eq!(artist_shelf(&mut driven), None);

        open_the_artist(&mut driven, kestrel);

        assert_eq!(
            artist_shelf(&mut driven),
            Some(ArtistShelf {
                name: "Kestrel".to_owned(),
                records: vec!["Salt Meadow".to_owned(), "Tide Radio".to_owned()],
                albums: 2,
                tracks: 3,
            })
        );

        driven.root.update(&mut driven.cx, |root, cx| {
            root.opened(Selection::Everything, cx);
        });
        driven.until(|root, cx| root.library.read(cx).selection() == Selection::Everything);
        driven.settle();

        assert_eq!(artist_shelf(&mut driven), None);
    }

    fn titles_listed(driven: &mut Driven) -> Vec<String> {
        driven.read(|root, cx| {
            root.library
                .read(cx)
                .listing()
                .iter()
                .map(|track| track.title.clone())
                .collect()
        })
    }

    fn played_with_the_words(driven: &mut Driven) -> Option<String> {
        driven.read(|root, cx| root.library.read(cx).listing_whole().1.text)
    }

    #[gpui::test]
    fn an_artist_opened_from_a_search_lists_every_song_until_the_words_are_asked_to_narrow_it(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        kestrel_and_third_band(&folder);

        let library = catalog();

        Driven::scanned(&library, &folder);

        let kestrel = the_artist_named(&library, "Kestrel");
        let mut driven = Driven::opened_in(cx, library, &folder);

        let model = driven.read(|root, _| root.library.clone());

        driven.cx.update(|_, cx| {
            model.update(cx, |library, cx| library.set_query("Marta".to_owned(), cx));
        });
        driven.until(|root, cx| root.library.read(cx).listing().len() == 1);

        open_the_artist(&mut driven, kestrel);

        assert_eq!(titles_listed(&mut driven).len(), 2);
        assert_eq!(played_with_the_words(&mut driven), None);

        driven.click("narrow-by-the-search");
        driven.until(|root, cx| root.library.read(cx).listing().len() == 1);

        assert_eq!(
            titles_listed(&mut driven),
            vec!["Marta Watch the Tide".to_owned()]
        );
        assert_eq!(played_with_the_words(&mut driven), Some("Marta".to_owned()));

        driven.click("show-the-whole-page");
        driven.until(|root, cx| root.library.read(cx).listing().len() == 2);

        assert_eq!(played_with_the_words(&mut driven), None);
        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).query().to_owned()),
            "Marta"
        );
    }

    #[gpui::test]
    fn an_artist_opened_is_drawn_again_with_its_shelf_after_other_panes_were_shown(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        kestrel_and_third_band(&folder);

        let library = catalog();

        Driven::scanned(&library, &folder);

        let kestrel = the_artist_named(&library, "Kestrel");
        let mut driven = Driven::opened_in(cx, library, &folder);

        open_the_artist(&mut driven, kestrel);

        let opened = artist_shelf(&mut driven);

        driven.click("tab-albums");
        driven.click("tab-statistics");
        driven.settle();
        driven.click("tab-artists");
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| (root.pane, root.library.read(cx).selection())),
            (Pane::Tracks, Selection::Artist(kestrel))
        );
        assert_eq!(artist_shelf(&mut driven), opened);
        assert!(opened.is_some());
    }

    #[gpui::test]
    fn a_record_scanned_under_an_open_artist_joins_its_shelf_once_the_catalog_reloads(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        kestrel_and_third_band(&folder);

        let library = catalog();

        Driven::scanned(&library, &folder);

        let kestrel = the_artist_named(&library, "Kestrel");
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        open_the_artist(&mut driven, kestrel);

        assert_eq!(
            artist_shelf(&mut driven).map(|shelf| (shelf.records, shelf.albums, shelf.tracks)),
            Some((vec!["Salt Meadow".to_owned()], 1, 2))
        );

        folder.tagged(
            "four.wav",
            1,
            &[
                (b"INAM", "Venus"),
                (b"IART", "Kestrel"),
                (b"IPRD", "Tide Radio"),
            ],
        );
        Driven::scanned(&library, &folder);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.library.update(cx, |model, cx| model.reload(cx));
        });
        driven.until(|root, cx| {
            artist_shelf_of(root, cx).is_some_and(|shelf| shelf.records.len() == 2)
        });
        driven.settle();

        assert_eq!(
            artist_shelf(&mut driven),
            Some(ArtistShelf {
                name: "Kestrel".to_owned(),
                records: vec!["Salt Meadow".to_owned(), "Tide Radio".to_owned()],
                albums: 2,
                tracks: 3,
            })
        );
    }

    #[gpui::test]
    fn a_search_finding_nothing_offers_the_spelling_the_catalog_holds_until_one_finds_something(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[
                (b"INAM", "Slow Water"),
                (b"IART", "Example Band"),
                (b"IPRD", "Low Tide"),
            ],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        let model = driven.read(|root, _| root.library.clone());
        let search = |driven: &mut Driven, typed: &str| {
            let typed = typed.to_owned();

            driven.cx.update(|_, cx| {
                model.update(cx, |library, cx| library.set_query(typed, cx));
            });
            driven.cx.advance_clock(Duration::from_secs(1));
            driven.settle();
        };

        driven.click("tab-tracks");

        search(&mut driven, "bund");
        driven.until(|root, cx| instead_of(root, cx).is_some());

        assert_eq!(spelled_instead(&mut driven), Some("Band".to_owned()));

        driven.until_drawn("search-instead");

        driven.click("tab-statistics");
        driven.settle();

        assert_eq!(spelled_instead(&mut driven), Some("Band".to_owned()));

        search(&mut driven, "band");
        driven.until(|root, cx| root.library.read(cx).tracks_counted() == 1);

        assert_eq!(spelled_instead(&mut driven), None);
    }

    #[gpui::test]
    fn an_albums_record_asks_for_the_releases_it_might_be_and_says_when_none_answered(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[
                (b"INAM", "Slow Water"),
                (b"IART", "Example Band"),
                (b"IPRD", "Low Tide"),
            ],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let album = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .album_id
            .expect("an album the tags named");
        let mut driven = Driven::reaching(
            cx,
            Arc::clone(&library),
            &folder,
            Reaching {
                reference: Arc::new(AccountOfOnePlaylist {
                    source: resonate_core::SourceId::new("metadata").expect("a source name"),
                    recordings: None,
                }),
                register: Arc::new(|_: &Supplying<'_>| Providers::none()),
            },
        );

        driven.root.update(&mut driven.cx, |root, cx| {
            root.opened(Selection::Album(album), cx);
        });
        driven.until(|root, cx| root.library.read(cx).selection() == Selection::Album(album));
        driven.settle();

        assert_eq!(pressings_of(&mut driven, album), None);

        driven.click("album-record");
        driven.click("other-pressings");
        driven.until(|root, cx| {
            pressings_held(root, cx, album) == Some(crate::Pressings::Unanswered)
        });

        assert_eq!(
            pressings_of(&mut driven, album),
            Some(crate::Pressings::Unanswered)
        );

        driven.root.update(&mut driven.cx, |root, cx| {
            root.close_the_record(cx);
            cx.notify();
        });
        driven.settle();
        driven.click("tab-statistics");
        driven.click("tab-albums");
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root.library.read(cx).selection()),
            Selection::Album(album)
        );
        assert_eq!(
            pressings_of(&mut driven, album),
            Some(crate::Pressings::Unanswered)
        );
    }

    fn an_album_opened_with_a_record(cx: &mut TestAppContext) -> (Driven, resonate_core::AlbumId) {
        let folder = Folder::new();

        folder.tagged(
            "slow water.wav",
            1,
            &[
                (b"INAM", "Slow Water"),
                (b"IART", "Example Band"),
                (b"IPRD", "Low Tide"),
            ],
        );

        let library = catalog();

        Driven::scanned(&library, &folder);

        let album = library
            .tracks(&resonate_library::TrackQuery::default())
            .expect("the scanned tracks")[0]
            .album_id
            .expect("an album the tags named");
        let mut driven = Driven::reaching(
            cx,
            Arc::clone(&library),
            &folder,
            Reaching {
                reference: Arc::new(AccountOfOnePlaylist {
                    source: resonate_core::SourceId::new("metadata").expect("a source name"),
                    recordings: None,
                }),
                register: Arc::new(|_: &Supplying<'_>| Providers::none()),
            },
        );

        driven.root.update(&mut driven.cx, |root, cx| {
            root.opened(Selection::Album(album), cx);
        });
        driven.until(|root, cx| root.library.read(cx).selection() == Selection::Album(album));
        driven.settle();
        (driven, album)
    }

    fn the_record_stands(driven: &mut Driven) -> bool {
        driven.settle();
        driven.read(|root, cx| root.something_stands_in_front(cx))
            && driven.cx.debug_bounds("other-pressings").is_some()
    }

    fn nothing_stands(driven: &mut Driven) -> bool {
        driven.settle();
        !driven.read(|root, cx| root.something_stands_in_front(cx))
            && driven.cx.debug_bounds("other-pressings").is_none()
    }

    #[gpui::test]
    fn the_record_card_opens_on_its_press_and_closes_on_a_press_beside_it_escape_or_a_tab(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, _) = an_album_opened_with_a_record(cx);

        assert!(nothing_stands(&mut driven));

        driven.click("album-record");

        assert!(the_record_stands(&mut driven));

        driven.click_at(point(px(WIDE - 8.0), px(8.0)));

        assert!(nothing_stands(&mut driven));

        driven.click("album-record");

        assert!(the_record_stands(&mut driven));

        driven.cx.simulate_keystrokes("escape");

        assert!(nothing_stands(&mut driven));

        driven.click("album-record");

        assert!(the_record_stands(&mut driven));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Statistics, cx);
        });

        assert!(nothing_stands(&mut driven));
    }

    struct Measuring {
        source: resonate_core::SourceId,
    }

    impl resonate_eq::Corrections for Measuring {
        fn source(&self) -> &resonate_core::SourceId {
            &self.source
        }

        fn catalogue(&self) -> resonate_eq::Result<Arc<resonate_eq::Catalogue>> {
            Ok(Arc::new(resonate_eq::Catalogue::empty()))
        }

        fn profile(
            &self,
            _: &resonate_eq::DeviceId,
        ) -> resonate_eq::Result<Option<resonate_core::eq::Profile>> {
            Ok(None)
        }
    }

    fn texts(driven: &mut Driven) -> (String, String, String) {
        driven.read(|root, cx| {
            (
                root.typed.search.read(cx).text().to_owned(),
                root.settings_fields
                    .read(cx)
                    .listenbrainz
                    .read(cx)
                    .text()
                    .to_owned(),
                root.settings_fields
                    .read(cx)
                    .looking
                    .read(cx)
                    .text()
                    .to_owned(),
            )
        })
    }

    #[gpui::test]
    fn what_is_typed_into_the_listenbrainz_token_stays_out_of_the_library_search(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        driven.click("tab-settings");
        driven.click("category-Accounts");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).listenbrainz.clone());

        driven.cx.simulate_input("token");
        driven.settle();

        let (searched, token, _) = texts(&mut driven);

        assert_eq!(token, "token");
        assert_eq!(searched, "", "the token was typed into the search as well");
    }

    struct AllowedOnLastfm;

    struct AllowedAtOnce;

    impl resonate_library::LastfmApproval for AllowedAtOnce {
        fn address(&self) -> &str {
            "https://www.last.fm/api/auth/?api_key=a%20key&token=t"
        }

        fn approved(
            &self,
            _: &dyn Fn() -> bool,
        ) -> resonate_library::Result<Option<resonate_library::LastfmSession>> {
            Ok(Some(resonate_library::LastfmSession {
                name: "listener".to_owned(),
                key: "a session key".to_owned(),
            }))
        }
    }

    impl resonate_library::Scrobblers for AllowedOnLastfm {
        fn under(&self, _: String) -> Arc<dyn resonate_library::Scrobbler> {
            unreachable!("no ListenBrainz token is given here")
        }

        fn lastfm_approval(
            &self,
            asked: &resonate_library::LastfmSignIn,
        ) -> resonate_library::Result<Box<dyn resonate_library::LastfmApproval>> {
            if asked.key != "a key" || asked.secret != "a secret" {
                return Err(resonate_library::Error::Refused {
                    op: resonate_library::LookupOp::Token,
                    status: 401,
                });
            }
            Ok(Box::new(AllowedAtOnce))
        }
    }

    fn type_into(driven: &mut Driven, nth: usize, typed: &str) {
        driven.focus_on(move |root, cx| root.settings_fields.read(cx).lastfm[nth].clone());
        driven.cx.simulate_input(typed);
        driven.settle();
    }

    #[gpui::test]
    fn last_fm_is_signed_in_to_by_allowing_it_on_its_own_page_and_no_password_is_asked(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|global, _| {
                global.scrobblers = Some(Arc::new(AllowedOnLastfm));
                global.online.enabled = true;
            });
        });

        let session =
            |_: &RootView, cx: &gpui::App| cx.global::<ResonateApp>().online.lastfm_session.clone();

        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("last.fm");
        driven.settle();

        type_into(&mut driven, 0, "a key");
        driven.cx.simulate_keystrokes("enter");
        type_into(&mut driven, 1, "a wrong secret");
        driven.cx.simulate_keystrokes("enter");
        driven.click("lastfm-sign-in");
        driven.until(|root, cx| !root.settings_pane.read(cx).accounts.lastfm.is_asking());

        assert_eq!(driven.read(session), "");

        driven.focus_on(|root, cx| root.settings_fields.read(cx).lastfm[1].clone());
        driven.cx.simulate_keystrokes("secondary-a backspace");
        type_into(&mut driven, 1, "a secret");
        driven.cx.simulate_keystrokes("enter");
        driven.click("lastfm-sign-in");
        driven.until(|root, cx| !session(root, cx).is_empty());

        assert_eq!(driven.read(session), "a session key");
        assert_eq!(
            driven.read(|_, cx| {
                let online = &cx.global::<ResonateApp>().online;
                (online.lastfm_key.clone(), online.lastfm_secret.clone())
            }),
            ("a key".to_owned(), "a secret".to_owned())
        );

        driven.click("lastfm-sign-out");

        assert_eq!(driven.read(session), "");
        assert_eq!(
            driven.read(|_, cx| cx.global::<ResonateApp>().online.lastfm_key.clone()),
            "a key"
        );
    }

    #[gpui::test]
    fn a_last_fm_sign_in_refused_is_told_and_can_be_asked_again_at_once(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|global, _| {
                global.scrobblers = Some(Arc::new(AllowedOnLastfm));
                global.online.enabled = true;
            });
        });

        let session =
            |_: &RootView, cx: &gpui::App| cx.global::<ResonateApp>().online.lastfm_session.clone();

        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("last.fm");
        driven.settle();
        type_into(&mut driven, 0, "a key");
        driven.cx.simulate_keystrokes("enter");
        type_into(&mut driven, 1, "a wrong secret");
        driven.cx.simulate_keystrokes("enter");

        driven.click("lastfm-sign-in");
        driven.until_said(|said| said.starts_with("Last.fm refused the sign-in"));

        assert_eq!(driven.read(session), "");
        assert!(driven.cx.debug_bounds("lastfm-stop").is_none());

        driven.focus_on(|root, cx| root.settings_fields.read(cx).lastfm[1].clone());
        driven.cx.simulate_keystrokes("secondary-a backspace");
        type_into(&mut driven, 1, "a secret");
        driven.cx.simulate_keystrokes("enter");
        driven.click("lastfm-sign-in");
        driven.until(|root, cx| !session(root, cx).is_empty());

        assert!(driven.cx.debug_bounds("lastfm-sign-out").is_some());
    }

    struct ApprovedAtOnce;

    impl resonate_library::SpotifyApproval for ApprovedAtOnce {
        fn address(&self) -> &str {
            "https://accounts.example/authorize"
        }

        fn approved(
            &self,
            _: &dyn Fn() -> bool,
        ) -> std::result::Result<Option<String>, resonate_library::SpotifySignInFailure> {
            Ok(Some("a refresh token".to_owned()))
        }
    }

    #[derive(Default)]
    struct SignsInOnce {
        asked: parking_lot::Mutex<Vec<String>>,
    }

    impl resonate_library::SignsInToSpotify for SignsInOnce {
        fn authorizing(
            &self,
            client_id: &str,
        ) -> std::result::Result<
            Box<dyn resonate_library::SpotifyApproval>,
            resonate_library::SpotifySignInFailure,
        > {
            self.asked.lock().push(client_id.to_owned());
            Ok(Box::new(ApprovedAtOnce))
        }
    }

    struct AccountOfOnePlaylist {
        source: resonate_core::SourceId,
        recordings: Option<Arc<PausedRecordings>>,
    }

    struct PausedRecordings {
        waiting: AtomicBool,
        resume: Receiver<()>,
    }

    #[gpui::test]
    fn a_song_scanned_during_a_lookup_gets_its_metadata_in_the_following_pass(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tagged("First.wav", 1, &[(b"INAM", "First"), (b"IART", "Singer")]);

        let library = catalog();

        Driven::scanned(&library, &folder);

        let (resume, resumed) = crossbeam_channel::bounded(1);
        let recordings = Arc::new(PausedRecordings {
            waiting: AtomicBool::new(false),
            resume: resumed,
        });
        let mut driven = Driven::reaching(
            cx,
            Arc::clone(&library),
            &folder,
            Reaching {
                reference: Arc::new(AccountOfOnePlaylist {
                    source: resonate_core::SourceId::new("metadata").expect("a source name"),
                    recordings: Some(Arc::clone(&recordings)),
                }),
                register: Arc::new(|_: &Supplying<'_>| Providers::none()),
            },
        );

        driven.root.update(&mut driven.cx, |root, cx| {
            root.library.update(cx, |model, cx| {
                model.set_after_scan(true, cx);
                model.enrich(false, cx);
            });
        });
        driven.until(|_, _| recordings.waiting.load(Ordering::SeqCst));

        let added = folder.tagged("Second.wav", 1, &[(b"INAM", "Second"), (b"IART", "Singer")]);

        driven.root.update(&mut driven.cx, |root, cx| {
            root.library.update(cx, |model, cx| model.rescan(cx));
        });
        driven.until(|root, cx| {
            !root.library.read(cx).is_busy()
                && library
                    .track_at(&added, None)
                    .is_ok_and(|track| track.is_some())
        });

        let track = library
            .track_at(&added, None)
            .expect("the new song")
            .expect("a row")
            .id;

        assert!(
            library
                .track_to_ask(track)
                .expect("the new song")
                .expect("a row")
                .mbid
                .is_none()
        );

        resume.send(()).expect("the lookup released");
        driven.until(|root, cx| {
            !root.library.read(cx).is_enriching()
                && library
                    .track_to_ask(track)
                    .is_ok_and(|track| track.is_some_and(|track| track.mbid.is_some()))
        });
    }

    impl Reference for AccountOfOnePlaylist {
        fn source(&self) -> &resonate_core::SourceId {
            &self.source
        }

        fn release(
            &self,
            _: &resonate_library::Mbid,
        ) -> resonate_library::Result<Option<resonate_library::Release>> {
            Ok(None)
        }

        fn find_release(
            &self,
            _: &resonate_library::ReleaseAsked,
        ) -> resonate_library::Result<Vec<resonate_library::ReleaseMatch>> {
            Ok(Vec::new())
        }

        fn releases_by_barcode(
            &self,
            _: &resonate_library::Barcode,
        ) -> resonate_library::Result<Vec<resonate_library::BarcodeMatch>> {
            Ok(Vec::new())
        }

        fn recording(
            &self,
            _: &resonate_library::Mbid,
        ) -> resonate_library::Result<Option<resonate_library::Recording>> {
            Ok(None)
        }

        fn recordings_of_isrc(
            &self,
            _: &resonate_library::Isrc,
        ) -> resonate_library::Result<Vec<resonate_library::Recording>> {
            Ok(Vec::new())
        }

        fn find_recording(
            &self,
            asked: &resonate_library::RecordingAsked,
        ) -> resonate_library::Result<Vec<resonate_library::RecordingMatch>> {
            let Some(recordings) = &self.recordings else {
                return Ok(Vec::new());
            };

            if !recordings.waiting.swap(true, Ordering::SeqCst) {
                recordings
                    .resume
                    .recv_timeout(PATIENCE)
                    .expect("the lookup released");
            }
            Ok(vec![resonate_library::RecordingMatch {
                recording: resonate_library::Mbid::new("00000001-0000-4000-8000-000000000000")
                    .expect("an mbid"),
                score: 100,
                title: asked.title.clone(),
                credit: vec![resonate_library::Credit {
                    name: asked.artist.clone().expect("a tagged artist"),
                    joined_by: String::new(),
                    mbid: None,
                }],
                length: asked.length,
                isrcs: Vec::new(),
                releases: Vec::new(),
            }])
        }

        fn find_songs(
            &self,
            _: &resonate_library::SongsAsked,
        ) -> resonate_library::Result<Vec<resonate_library::RecordingMatch>> {
            Ok(Vec::new())
        }

        fn release_group(
            &self,
            _: &resonate_library::Mbid,
        ) -> resonate_library::Result<Option<resonate_library::ReleaseGroup>> {
            Ok(None)
        }

        fn find_release_group(
            &self,
            _: &resonate_library::GroupAsked,
        ) -> resonate_library::Result<Vec<resonate_library::GroupMatch>> {
            Ok(Vec::new())
        }

        fn find_albums(
            &self,
            _: &str,
        ) -> resonate_library::Result<Vec<resonate_library::AlbumMatch>> {
            Ok(Vec::new())
        }

        fn group_cover(
            &self,
            _: &resonate_library::Mbid,
        ) -> resonate_library::Result<Option<resonate_library::CoverArt>> {
            Ok(None)
        }

        fn artist(
            &self,
            _: &resonate_library::Mbid,
        ) -> resonate_library::Result<Option<resonate_library::ArtistProfile>> {
            Ok(None)
        }

        fn find_artist(
            &self,
            _: &str,
        ) -> resonate_library::Result<Vec<resonate_library::ArtistMatch>> {
            Ok(Vec::new())
        }

        fn release_groups_of(
            &self,
            _: &resonate_library::Mbid,
            _: u32,
        ) -> resonate_library::Result<resonate_library::Discography> {
            Ok(resonate_library::Discography {
                releases: Vec::new(),
                unread: 0,
                read_to: 0,
            })
        }

        fn releases_of_group(
            &self,
            _: &resonate_library::Mbid,
        ) -> resonate_library::Result<Vec<resonate_library::Release>> {
            Ok(Vec::new())
        }

        fn releases_of_artist(
            &self,
            _: &resonate_library::Mbid,
            _: u32,
        ) -> resonate_library::Result<resonate_library::ArtistPressings> {
            Ok(resonate_library::ArtistPressings::default())
        }

        fn cover(
            &self,
            _: &resonate_library::Mbid,
            _: Option<&resonate_library::Mbid>,
        ) -> resonate_library::Result<Option<resonate_library::CoverArt>> {
            Ok(None)
        }

        fn portrait(
            &self,
            _: &[resonate_library::Link],
        ) -> resonate_library::Result<Option<resonate_library::CoverArt>> {
            Ok(None)
        }

        fn streamed_at(
            &self,
            _: &resonate_library::StreamAsked,
        ) -> resonate_library::Result<Option<resonate_library::Link>> {
            Ok(None)
        }

        fn lyrics(
            &self,
            _: &resonate_library::LyricsAsked,
        ) -> resonate_library::Result<Option<resonate_library::LyricText>> {
            Ok(None)
        }

        fn song_linked(
            &self,
            _: &resonate_library::SongLink,
        ) -> resonate_library::Result<Option<resonate_library::LinkNames>> {
            Ok(None)
        }

        fn album_linked(
            &self,
            _: &resonate_library::AlbumLink,
        ) -> resonate_library::Result<Option<resonate_library::AlbumNames>> {
            Ok(None)
        }

        fn artist_linked(
            &self,
            _: &resonate_library::ArtistLink,
        ) -> resonate_library::Result<Option<String>> {
            Ok(None)
        }

        fn playlist_linked(
            &self,
            link: &resonate_library::PlaylistLink,
        ) -> resonate_library::Result<Option<resonate_library::LinkedPlaylist>> {
            Ok(
                (*link == resonate_library::PlaylistLink::SpotifyLiked).then(|| {
                    resonate_library::LinkedPlaylist {
                        name: "Liked Songs".to_owned(),
                        songs: Vec::new(),
                    }
                }),
            )
        }

        fn profile_linked(
            &self,
            link: &resonate_library::ProfileLink,
        ) -> resonate_library::Result<Option<resonate_library::LinkedProfile>> {
            Ok(
                (*link == resonate_library::ProfileLink::SpotifyAccount).then(|| {
                    resonate_library::LinkedProfile {
                        name: "A Listener".to_owned(),
                        playlists: vec![resonate_library::ProfilePlaylist {
                            title: "Liked Songs".to_owned(),
                            link: resonate_library::PlaylistLink::SpotifyLiked,
                        }],
                    }
                }),
            )
        }

        fn artist_at(&self, _: &str) -> resonate_library::Result<Option<resonate_library::Mbid>> {
            Ok(None)
        }
    }

    #[gpui::test]
    fn youtube_music_is_checked_only_once_it_is_on_and_with_the_cookies_given(
        cx: &mut TestAppContext,
    ) {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
        let mut driven = Driven::open(cx, library);
        let asked: Arc<parking_lot::Mutex<Vec<String>>> = Arc::default();
        let hearing = Arc::clone(&asked);

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(move |global, _| {
                global.online.enabled = true;
                global.checks_youtube_music = Some(Arc::new(move |online: &crate::Online| {
                    hearing.lock().push(online.youtube_music_cookies.clone());
                    Some(crate::YoutubeMusicConnection::Premium)
                }));
            });
        });
        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("youtube music");
        driven.settle();

        driven.click("youtube-music-check");
        driven.settle();

        assert!(asked.lock().is_empty(), "while off nothing is asked");

        driven.click("youtube-music-track");
        driven.settle();
        driven.focus_on(|root, cx| root.settings_fields.read(cx).youtube_music[0].clone());
        driven.cx.simulate_input("firefox");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();
        driven.click("youtube-music-check");

        let heard = Arc::clone(&asked);

        driven.until(move |_, _| !heard.lock().is_empty());

        assert_eq!(*asked.lock(), ["firefox"]);

        driven.cx.update(|_, cx| {
            let online = &cx.global::<ResonateApp>().online;

            assert!(online.youtube_music);
            assert_eq!(online.youtube_music_cookies, "firefox");
        });
    }

    struct QuickConnectsOnce {
        begun: crate::JellyfinBegun,
        answer: crate::JellyfinSignIn,
        asked: parking_lot::Mutex<Vec<String>>,
        awaited: parking_lot::Mutex<Vec<String>>,
        left: parking_lot::Mutex<Vec<(String, String)>>,
    }

    impl QuickConnectsOnce {
        fn answering(begun: crate::JellyfinBegun, answer: crate::JellyfinSignIn) -> Arc<Self> {
            Arc::new(Self {
                begun,
                answer,
                asked: parking_lot::Mutex::default(),
                awaited: parking_lot::Mutex::default(),
                left: parking_lot::Mutex::default(),
            })
        }
    }

    impl crate::SignsInToJellyfin for QuickConnectsOnce {
        fn begun(&self, address: &str) -> crate::JellyfinBegun {
            self.asked.lock().push(address.to_owned());
            self.begun.clone()
        }

        fn approved(&self, code: &str, _: &AtomicBool) -> crate::JellyfinSignIn {
            self.awaited.lock().push(code.to_owned());
            self.answer.clone()
        }

        fn logged_out(&self, address: &str, session: &crate::JellyfinSession) {
            self.left
                .lock()
                .push((address.to_owned(), session.token.clone()));
        }
    }

    fn a_session() -> crate::JellyfinSession {
        crate::JellyfinSession {
            token: "token-1".to_owned(),
            user_id: "0a1b".to_owned(),
            device: "device-1".to_owned(),
            name: "listener".to_owned(),
        }
    }

    #[gpui::test]
    fn a_torbox_key_typed_in_settings_is_masked_kept_at_once_and_forgotten(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());
        let held = |driven: &mut Driven| {
            driven.read(|_, cx| cx.global::<ResonateApp>().online.torbox_key.clone())
        };

        showing_settings(&mut driven, SettingsCategory::Accounts);
        typed_into(
            &mut driven,
            |root, cx| root.settings_fields.read(cx).torbox.clone(),
            " a-key ",
        );
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert_eq!(held(&mut driven), "a-key");
        assert_eq!(
            driven.read(|root, cx| root
                .settings_fields
                .read(cx)
                .torbox
                .read(cx)
                .text()
                .to_owned()),
            "a-key"
        );

        let root = driven.root.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.forget_the_torbox_key(cx));
        });
        driven.settle();

        assert_eq!(held(&mut driven), "");
    }

    fn jellyfin_shown(cx: &mut TestAppContext, signs_in: Arc<QuickConnectsOnce>) -> Driven {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
        let mut driven = Driven::open(cx, library);

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(move |global, _| {
                global.online.enabled = true;
                global.signs_in_to_jellyfin = Some(signs_in as Arc<dyn crate::SignsInToJellyfin>);
            });
        });
        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("jellyfin");
        driven.settle();

        for (nth, typed) in [(0, "http://music.local:8096"), (2, "sesame")] {
            driven.focus_on(move |root, cx| root.settings_fields.read(cx).jellyfin[nth].clone());
            driven.cx.simulate_input(typed);
            driven.cx.simulate_keystrokes("enter");
            driven.settle();
        }
        driven
    }

    #[gpui::test]
    fn a_jellyfin_code_approved_elsewhere_signs_in_and_empties_the_password(
        cx: &mut TestAppContext,
    ) {
        let signs_in = QuickConnectsOnce::answering(
            crate::JellyfinBegun::Code("123456".to_owned()),
            crate::JellyfinSignIn::SignedIn(a_session()),
        );
        let mut driven = jellyfin_shown(cx, Arc::clone(&signs_in));

        driven.click("jellyfin-quick-connect");
        driven.until(|_, cx| cx.global::<ResonateApp>().online.jellyfin_token == "token-1");

        assert_eq!(*signs_in.asked.lock(), ["http://music.local:8096"]);
        assert_eq!(*signs_in.awaited.lock(), ["123456"]);

        driven.cx.update(|_, cx| {
            let online = &cx.global::<ResonateApp>().online;

            assert_eq!(online.jellyfin_user_id, "0a1b");
            assert_eq!(online.jellyfin_device, "device-1");
            assert_eq!(online.jellyfin_user, "listener");
            assert!(online.jellyfin_password.is_empty());
        });

        assert_eq!(
            driven.read(|root, cx| root.settings_fields.read(cx).jellyfin[2]
                .read(cx)
                .text()
                .to_owned()),
            ""
        );
        assert_eq!(
            driven.read(|root, cx| root.settings_fields.read(cx).jellyfin[1]
                .read(cx)
                .text()
                .to_owned()),
            "listener"
        );
    }

    #[gpui::test]
    fn a_jellyfin_code_that_lapsed_keeps_nothing(cx: &mut TestAppContext) {
        let signs_in = QuickConnectsOnce::answering(
            crate::JellyfinBegun::Code("123456".to_owned()),
            crate::JellyfinSignIn::Lapsed,
        );
        let mut driven = jellyfin_shown(cx, signs_in);

        driven.click("jellyfin-quick-connect");
        driven.until_said(|said| said.contains("lapsed"));

        driven.cx.update(|_, cx| {
            let online = &cx.global::<ResonateApp>().online;

            assert!(online.jellyfin_token.is_empty());
            assert_eq!(online.jellyfin_password, "sesame");
        });
    }

    #[gpui::test]
    fn a_server_without_quick_connect_says_so_and_keeps_the_password(cx: &mut TestAppContext) {
        let signs_in =
            QuickConnectsOnce::answering(crate::JellyfinBegun::Off, crate::JellyfinSignIn::Failed);
        let mut driven = jellyfin_shown(cx, signs_in);

        driven.click("jellyfin-quick-connect");
        driven.until_said(|said| said.contains("Quick Connect off"));

        driven.cx.update(|_, cx| {
            assert_eq!(
                cx.global::<ResonateApp>().online.jellyfin_password,
                "sesame"
            );
        });
    }

    #[gpui::test]
    fn a_code_waiting_is_shown_and_cancel_stops_the_wait(cx: &mut TestAppContext) {
        let signs_in = QuickConnectsOnce::answering(
            crate::JellyfinBegun::Code("123456".to_owned()),
            crate::JellyfinSignIn::Stopped,
        );
        let mut driven = jellyfin_shown(cx, signs_in);

        let stopped = driven.cx.update(|_, cx| {
            driven.root.update(cx, |root, cx| {
                let stopping = root.settings_pane.update(cx, |pane, _| {
                    pane.accounts
                        .jellyfin_quick
                        .shown_waiting("123456".to_owned());
                    pane.accounts.jellyfin_quick.stopping()
                });

                cx.notify();
                stopping
            })
        });

        driven.settle();

        assert!(
            driven
                .cx
                .debug_bounds("jellyfin-quick-connect-code")
                .is_some()
        );

        driven.click("jellyfin-quick-connect-cancel");

        assert!(stopped.load(std::sync::atomic::Ordering::SeqCst));
        assert!(
            driven
                .cx
                .debug_bounds("jellyfin-quick-connect-code")
                .is_none()
        );
    }

    #[gpui::test]
    fn a_password_typed_after_a_quick_connect_lets_the_kept_session_go(cx: &mut TestAppContext) {
        let signs_in = QuickConnectsOnce::answering(
            crate::JellyfinBegun::Code("123456".to_owned()),
            crate::JellyfinSignIn::SignedIn(a_session()),
        );
        let mut driven = jellyfin_shown(cx, Arc::clone(&signs_in));

        driven.click("jellyfin-quick-connect");
        driven.until(|_, cx| cx.global::<ResonateApp>().online.jellyfin_token == "token-1");

        driven.focus_on(|root, cx| root.settings_fields.read(cx).jellyfin[2].clone());
        driven.cx.simulate_input("another");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        driven.cx.update(|_, cx| {
            let online = &cx.global::<ResonateApp>().online;

            assert!(online.jellyfin_token.is_empty());
            assert!(online.jellyfin_device.is_empty());
            assert_eq!(online.jellyfin_password, "another");
        });

        let left = Arc::clone(&signs_in);

        driven.until(move |_, _| !left.left.lock().is_empty());

        assert_eq!(
            *signs_in.left.lock(),
            [("http://music.local:8096".to_owned(), "token-1".to_owned())]
        );
    }

    struct SignsInToYoutubeOnce {
        offered: bool,
        answer: crate::YoutubeMusicSignIn,
        jar: String,
        asked: std::sync::atomic::AtomicUsize,
        signed_out: std::sync::atomic::AtomicBool,
    }

    impl SignsInToYoutubeOnce {
        fn answering(answer: crate::YoutubeMusicSignIn) -> Arc<Self> {
            Arc::new(Self {
                offered: true,
                answer,
                jar: "/data/resonate/youtube-music-cookies.txt".to_owned(),
                asked: std::sync::atomic::AtomicUsize::new(0),
                signed_out: std::sync::atomic::AtomicBool::new(false),
            })
        }
    }

    impl crate::SignsInToYoutubeMusic for SignsInToYoutubeOnce {
        fn is_offered(&self) -> bool {
            self.offered
        }

        fn sign_in(&self) -> crate::YoutubeMusicSignIn {
            self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.answer.clone()
        }

        fn sign_out(&self) -> bool {
            self.signed_out
                .store(true, std::sync::atomic::Ordering::SeqCst);
            true
        }

        fn names_the_window_jar(&self, cookies: &str) -> bool {
            cookies.trim() == self.jar
        }
    }

    fn youtube_music_shown(
        cx: &mut TestAppContext,
        signs_in: Option<Arc<SignsInToYoutubeOnce>>,
        checked: Arc<parking_lot::Mutex<Vec<String>>>,
    ) -> Driven {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
        let mut driven = Driven::open(cx, library);

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(move |global, _| {
                global.online.enabled = true;
                global.signs_in_to_youtube_music =
                    signs_in.map(|signs_in| signs_in as Arc<dyn crate::SignsInToYoutubeMusic>);
                global.checks_youtube_music = Some(Arc::new(move |online: &crate::Online| {
                    checked.lock().push(online.youtube_music_cookies.clone());
                    Some(crate::YoutubeMusicConnection::Premium)
                }));
            });
        });
        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("youtube music");
        driven.settle();
        driven.click("youtube-music-track");
        driven.settle();
        driven
    }

    #[gpui::test]
    fn signing_in_to_youtube_music_names_the_jar_and_checks_the_account(cx: &mut TestAppContext) {
        let signs_in = SignsInToYoutubeOnce::answering(crate::YoutubeMusicSignIn::SignedIn {
            cookies: "/data/resonate/youtube-music-cookies.txt".to_owned(),
        });
        let checked: Arc<parking_lot::Mutex<Vec<String>>> = Arc::default();

        let mut driven = youtube_music_shown(cx, Some(Arc::clone(&signs_in)), Arc::clone(&checked));

        driven.click("youtube-music-sign-in");

        let heard = Arc::clone(&checked);

        driven.until(move |_, _| !heard.lock().is_empty());

        assert_eq!(signs_in.asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(
            *checked.lock(),
            ["/data/resonate/youtube-music-cookies.txt"]
        );

        driven.cx.update(|_, cx| {
            assert_eq!(
                cx.global::<ResonateApp>().online.youtube_music_cookies,
                "/data/resonate/youtube-music-cookies.txt"
            );
        });

        assert_eq!(
            driven.read(|root, cx| root.settings_fields.read(cx).youtube_music[0]
                .read(cx)
                .text()
                .to_owned()),
            "/data/resonate/youtube-music-cookies.txt"
        );
    }

    #[gpui::test]
    fn a_sign_in_closed_keeps_the_browser_the_settings_named(cx: &mut TestAppContext) {
        let signs_in = SignsInToYoutubeOnce::answering(crate::YoutubeMusicSignIn::Closed);
        let checked: Arc<parking_lot::Mutex<Vec<String>>> = Arc::default();

        let mut driven = youtube_music_shown(cx, Some(Arc::clone(&signs_in)), Arc::clone(&checked));

        driven.focus_on(|root, cx| root.settings_fields.read(cx).youtube_music[0].clone());
        driven.cx.simulate_input("firefox");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        driven.click("youtube-music-sign-in");
        driven.until_said(|said| said.contains("nothing kept"));

        assert!(checked.lock().is_empty());

        driven.cx.update(|_, cx| {
            assert_eq!(
                cx.global::<ResonateApp>().online.youtube_music_cookies,
                "firefox"
            );
        });
    }

    #[gpui::test]
    fn sign_out_is_offered_only_for_what_the_window_kept_and_clears_it(cx: &mut TestAppContext) {
        let signs_in = SignsInToYoutubeOnce::answering(crate::YoutubeMusicSignIn::SignedIn {
            cookies: "/data/resonate/youtube-music-cookies.txt".to_owned(),
        });
        let checked: Arc<parking_lot::Mutex<Vec<String>>> = Arc::default();

        let mut driven = youtube_music_shown(cx, Some(Arc::clone(&signs_in)), Arc::clone(&checked));

        driven.focus_on(|root, cx| root.settings_fields.read(cx).youtube_music[0].clone());
        driven.cx.simulate_input("firefox");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert!(driven.cx.debug_bounds("youtube-music-sign-out").is_none());

        driven.click("youtube-music-sign-in");

        let heard = Arc::clone(&checked);

        driven.until(move |_, _| !heard.lock().is_empty());
        driven.settle();
        driven.click("youtube-music-sign-out");
        driven.until(|_, cx| {
            cx.global::<ResonateApp>()
                .online
                .youtube_music_cookies
                .is_empty()
        });

        assert!(
            signs_in
                .signed_out
                .load(std::sync::atomic::Ordering::SeqCst)
        );

        driven.settle();

        assert!(driven.cx.debug_bounds("youtube-music-sign-out").is_none());
    }

    #[gpui::test]
    fn without_the_sign_in_program_the_pane_offers_no_sign_in(cx: &mut TestAppContext) {
        let missing = Arc::new(SignsInToYoutubeOnce {
            offered: false,
            ..Arc::try_unwrap(SignsInToYoutubeOnce::answering(
                crate::YoutubeMusicSignIn::ProgramMissing,
            ))
            .unwrap_or_else(|_| unreachable!())
        });
        let mut driven = youtube_music_shown(cx, Some(missing), Arc::default());

        assert!(driven.cx.debug_bounds("youtube-music-sign-in").is_none());
        assert!(driven.cx.debug_bounds("youtube-music-check").is_some());
    }

    #[gpui::test]
    fn a_spotify_account_is_signed_in_to_followed_and_let_go_from_its_group_and_offered_only_with_a_client(
        cx: &mut TestAppContext,
    ) {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
        let folder = Folder::new();
        let signs_in = Arc::new(SignsInOnce::default());

        let mut driven = Driven::reaching(
            cx,
            Arc::clone(&library),
            &folder,
            Reaching {
                reference: Arc::new(AccountOfOnePlaylist {
                    source: resonate_core::SourceId::new("account").expect("a source name"),
                    recordings: None,
                }),
                register: Arc::new(|_: &crate::Supplying<'_>| {
                    resonate_providers::Providers::none()
                }),
            },
        );

        driven.cx.update(|_, cx| {
            let given = Arc::clone(&signs_in);

            cx.update_global::<ResonateApp, _>(move |global, _| {
                global.spotify = Some(given);
                global.online.enabled = true;
            });
        });
        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("spotify client");
        driven.settle();

        driven.root.update(&mut driven.cx, |root, cx| {
            root.sign_in_to_spotify(cx);
        });
        driven.settle();

        assert!(
            signs_in.asked.lock().is_empty(),
            "with no client ID nothing is asked"
        );

        driven.focus_on(|root, cx| root.settings_fields.read(cx).spotify_client.clone());
        driven.cx.simulate_input("registered");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();
        driven.click("spotify-sign-in");
        driven.until(|_, cx| {
            !cx.global::<ResonateApp>()
                .online
                .spotify_refresh_token
                .is_empty()
        });

        assert_eq!(*signs_in.asked.lock(), ["registered"]);

        driven.click("spotify-follow");

        let followed = Arc::clone(&library);

        driven.until(move |_, _| {
            !followed
                .profiles_followed()
                .expect("the catalog reads")
                .is_empty()
        });
        driven.settle();

        let kept = library.playlists_kept_in_step().expect("the catalog reads");

        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].1.link, resonate_library::PlaylistLink::SpotifyLiked);

        driven.click("tab-settings");
        driven.settle();
        driven.click("spotify-sign-out");

        let let_go = Arc::clone(&library);

        driven.until(move |_, _| {
            let_go
                .profiles_followed()
                .expect("the catalog reads")
                .is_empty()
        });
        driven.settle();

        assert!(
            library
                .playlists_kept_in_step()
                .expect("the catalog reads")
                .is_empty()
        );
        assert_eq!(
            driven.read(|_, cx| cx
                .global::<ResonateApp>()
                .online
                .spotify_refresh_token
                .clone()),
            ""
        );
        assert_eq!(
            driven.read(|_, cx| cx.global::<ResonateApp>().online.spotify_client_id.clone()),
            "registered"
        );
    }

    #[gpui::test]
    fn a_spotify_sign_in_made_at_the_terminal_reaches_the_window(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        driven.root.update(&mut driven.cx, |root, cx| {
            root.follow(
                crate::Followed::Spotify(crate::SpotifySignIn {
                    client_id: "registered".to_owned(),
                    refresh_token: "a refresh token".to_owned(),
                }),
                cx,
            );
        });
        driven.settle();

        assert_eq!(
            driven.read(|root, cx| root
                .settings_fields
                .read(cx)
                .spotify_client
                .read(cx)
                .text()
                .to_owned()),
            "registered"
        );
        assert_eq!(
            driven.read(|_, cx| cx
                .global::<ResonateApp>()
                .online
                .spotify_refresh_token
                .clone()),
            "a refresh token"
        );
    }

    struct FakeConnecting {
        soloist: parking_lot::Mutex<crate::SoloistShown>,
        calls: parking_lot::Mutex<Vec<&'static str>>,
        playing: parking_lot::Mutex<Option<crate::ConnectShown>>,
        pressed: parking_lot::Mutex<Vec<crate::ConnectKey>>,
        fetched: bool,
    }

    impl FakeConnecting {
        fn showing(soloist: crate::SoloistShown) -> Arc<Self> {
            Arc::new(Self {
                soloist: parking_lot::Mutex::new(soloist),
                calls: parking_lot::Mutex::new(Vec::new()),
                playing: parking_lot::Mutex::new(None),
                pressed: parking_lot::Mutex::new(Vec::new()),
                fetched: true,
            })
        }

        fn pressed(&self) -> Vec<crate::ConnectKey> {
            self.pressed.lock().clone()
        }

        fn called(&self, call: &'static str) -> usize {
            self.calls
                .lock()
                .iter()
                .filter(|held| **held == call)
                .count()
        }
    }

    impl crate::Connecting for FakeConnecting {
        fn shown(&self) -> crate::ConnectShown {
            match self.playing.lock().clone() {
                Some(shown) => crate::ConnectShown {
                    soloist: self.soloist.lock().clone(),
                    ..shown
                },
                None => crate::ConnectShown::resting(self.soloist.lock().clone()),
            }
        }

        fn press(&self, key: crate::ConnectKey) -> crate::ConnectAnswer {
            self.pressed.lock().push(key);
            Ok(())
        }

        fn play(
            &self,
            _: &resonate_core::MediaLocation,
            _: Option<&resonate_core::MediaLocation>,
        ) -> crate::ConnectAnswer {
            Err(crate::ConnectRefusal::NotTaken)
        }

        fn enqueue(&self, _: &resonate_core::MediaLocation) -> crate::ConnectAnswer {
            Err(crate::ConnectRefusal::NotTaken)
        }

        fn fetch(&self) -> bool {
            self.calls.lock().push("fetch");
            self.fetched
        }

        fn start(&self) -> bool {
            self.calls.lock().push("start");
            true
        }
    }

    fn soloist_shown(
        cx: &mut TestAppContext,
        soloist: crate::SoloistShown,
    ) -> (Driven, Arc<FakeConnecting>) {
        let connecting = FakeConnecting::showing(soloist);
        let mut driven = Driven::open(cx, catalog());
        let given = Arc::clone(&connecting) as Arc<dyn crate::Connecting>;

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(move |global, _| {
                global.online.enabled = true;
                global.online.spotify_soloist = true;
                global.connecting = Some(given);
            });
        });
        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("spotify soloist");
        driven.settle();
        (driven, connecting)
    }

    #[gpui::test]
    fn choosing_lossless_writes_the_setting_and_relaunches_soloist(cx: &mut TestAppContext) {
        let (mut driven, connecting) = soloist_shown(cx, crate::SoloistShown::Stopped);
        let recorded = recording_what_is_stored(&mut driven);
        let lossless = resonate_core::SpotifyQuality::ALL
            .iter()
            .position(|quality| *quality == resonate_core::SpotifyQuality::Lossless)
            .expect("lossless offered");

        driven.click(named("spotify-quality", lossless));

        assert_eq!(
            driven.read(|_, cx| cx.global::<ResonateApp>().online.spotify_quality),
            resonate_core::SpotifyQuality::Lossless
        );
        assert_eq!(connecting.called("start"), 0);

        let deadline = Instant::now() + PATIENCE;

        while !recorded.lock().iter().any(|change| {
            *change
                == crate::settings::SettingChange::Store(crate::settings::Setting::SpotifyQuality(
                    resonate_core::SpotifyQuality::Lossless,
                ))
        }) {
            assert!(Instant::now() < deadline, "the quality was never kept");

            driven.settle();
            thread::sleep(FRAME);
        }
    }

    #[gpui::test]
    fn an_expired_soloist_offers_to_fetch_again_and_says_when_it_lapsed(cx: &mut TestAppContext) {
        let lapsed = resonate_core::CivilDate {
            year: 2020,
            month: 3,
            day: 4,
        };
        let (mut driven, connecting) = soloist_shown(
            cx,
            crate::SoloistShown::Expired {
                expired: Some(lapsed),
            },
        );
        let said: &'static str = Box::leak(
            crate::words::settings_spotify::soloist_lapsed_on(lapsed.day_month_and_year())
                .into_boxed_str(),
        );

        driven.bounds_of(said);
        driven.click("spotify-soloist-fetch");
        driven.until(|_, _| true);

        assert_eq!(connecting.called("fetch"), 1);
        assert_eq!(connecting.called("start"), 1);

        *connecting.soloist.lock() = crate::SoloistShown::Expired { expired: None };
        driven.root.update(&mut driven.cx, |_, cx| cx.notify());
        driven.settle();

        driven.bounds_of(crate::words::settings_spotify::soloist_expired());
        driven.bounds_of("spotify-soloist-fetch");
    }

    #[gpui::test]
    fn a_ready_soloist_whose_build_is_not_yet_read_is_still_ready(cx: &mut TestAppContext) {
        let (mut driven, _) = soloist_shown(
            cx,
            crate::SoloistShown::Ready {
                build: None,
                expires: None,
            },
        );

        driven.bounds_of(crate::words::settings_spotify::soloist_running());
        assert!(
            driven
                .cx
                .debug_bounds(crate::words::settings_spotify::soloist_stopped())
                .is_none()
        );
    }

    #[gpui::test]
    fn an_unreadable_build_leaves_soloist_ready_without_a_build_line(cx: &mut TestAppContext) {
        let (mut driven, _) = soloist_shown(
            cx,
            crate::SoloistShown::Ready {
                build: None,
                expires: None,
            },
        );

        for _ in 0..30 {
            driven.cx.executor().advance_clock(Duration::from_secs(1));
            driven.settle();
        }

        driven.bounds_of(crate::words::settings_spotify::soloist_running());
    }

    #[gpui::test]
    fn the_pane_shows_the_build_once_it_has_been_read(cx: &mut TestAppContext) {
        let lapses = resonate_core::CivilDate {
            year: 2026,
            month: 11,
            day: 15,
        };
        let (mut driven, connecting) = soloist_shown(
            cx,
            crate::SoloistShown::Ready {
                build: None,
                expires: None,
            },
        );

        *connecting.soloist.lock() = crate::SoloistShown::Ready {
            build: Some("1.3.7.296".to_owned()),
            expires: Some(lapses),
        };
        driven.cx.executor().advance_clock(Duration::from_secs(1));
        driven.settle();

        let said: &'static str = Box::leak(
            crate::words::settings_spotify::SoloistReady {
                build: "1.3.7.296",
                date: lapses.day_month_and_year(),
            }
            .said()
            .into_boxed_str(),
        );

        driven.bounds_of(said);
    }

    #[gpui::test]
    fn the_soloist_key_is_never_drawn_in_the_clear(cx: &mut TestAppContext) {
        let (mut driven, _) = soloist_shown(cx, crate::SoloistShown::Stopped);

        driven.focus_on(|root, cx| root.settings_fields.read(cx).spotify_soloist[0].clone());
        driven.cx.simulate_input("a-secret-key");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert!(driven.read(|root, cx| {
            root.settings_fields.read(cx).spotify_soloist[0]
                .read(cx)
                .is_masked()
        }));
        assert!(driven.read(|root, cx| {
            !root.settings_fields.read(cx).spotify_soloist[1]
                .read(cx)
                .is_masked()
        }));
        assert_eq!(
            driven.read(|_, cx| cx
                .global::<ResonateApp>()
                .online
                .spotify_soloist_key
                .clone()),
            "a-secret-key"
        );
        assert!(
            !format!(
                "{:?}",
                driven.read(|_, cx| cx.global::<ResonateApp>().online.clone())
            )
            .contains("a-secret-key")
        );
    }

    #[gpui::test]
    fn a_computer_spotify_offers_no_soloist_for_sees_only_the_note(cx: &mut TestAppContext) {
        let (mut driven, _) = soloist_shown(cx, crate::SoloistShown::Unoffered);

        driven.bounds_of(crate::words::settings_spotify::soloist_unoffered());

        for absent in [
            "spotify-soloist",
            "spotify-soloist-key",
            "spotify-soloist-fetch",
            "spotify-quality-0",
            "spotify-normalise",
            "spotify-device",
        ] {
            assert!(
                driven.cx.debug_bounds(absent).is_none(),
                "{absent} is drawn"
            );
        }
    }

    #[gpui::test]
    fn the_spotify_playing_settings_are_found_by_search(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("lossless soloist");
        driven.settle();

        assert!(driven.cx.debug_bounds("spotify-client-id").is_some());
    }

    #[gpui::test]
    fn the_earlier_plays_are_asked_for_by_the_second_press_alone(cx: &mut TestAppContext) {
        let library = catalog();
        let owed = |library: &Library| {
            library
                .earlier_listens_owed(resonate_library::ListeningService::ListenBrainz)
                .expect("the catalog reads")
        };
        let mut driven = Driven::open(cx, Arc::clone(&library));

        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("listenbrainz token");
        driven.settle();
        driven.focus_on(|root, cx| root.settings_fields.read(cx).listenbrainz.clone());
        driven.cx.simulate_input("token");
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        driven.click("send-the-earlier-plays");

        assert!(driven.read(|root, cx| {
            root.is_armed(&crate::views::settings::Armed::TellTheEarlierPlays, cx)
        }));
        assert!(!owed(&library), "the first press sent the earlier plays");

        driven.click("send-the-earlier-plays");

        assert!(owed(&library));
        assert!(driven.read(|root, cx| {
            !root.is_armed(&crate::views::settings::Armed::TellTheEarlierPlays, cx)
                && root.settings_pane.read(cx).shown.earlier_plays_asked
        }));
    }

    #[gpui::test]
    fn escape_in_the_autoeq_search_clears_it_and_leaves_the_pane_where_it_was(
        cx: &mut TestAppContext,
    ) {
        let measuring = Measuring {
            source: resonate_core::SourceId::new("measured").expect("a usable source name"),
        };
        let mut driven = Driven::corrected_by(
            cx,
            catalog(),
            &Folder::new(),
            Corrected::uncorrected().and(Arc::new(measuring)),
        );

        driven.click("tab-settings");
        driven.click("category-Equaliser");
        driven.scroll("settings", 6000.0);
        driven.click("settings-page-headphone-correction");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).looking.clone());
        driven.cx.simulate_input("hd 650");
        driven.settle();

        let before = texts(&mut driven);

        driven.cx.simulate_keystrokes("escape");
        driven.settle();

        let (searched, _, looked_for) = texts(&mut driven);
        let pane = driven.read(|root, _| root.pane);

        assert_eq!(before.2, "hd 650");
        assert_eq!(looked_for, "", "escape left the AutoEq search as it was");
        assert_eq!(searched, "");
        assert_eq!(
            pane,
            Pane::Settings,
            "escape stepped back out of the settings"
        );
    }

    #[gpui::test]
    fn a_preferred_measurer_is_chosen_from_the_equaliser_pane_and_worn_at_once(
        cx: &mut TestAppContext,
    ) {
        let worn = |driven: &mut Driven| {
            driven.read(|root, cx| {
                (
                    cx.global::<ResonateApp>().measurers.fallback.clone(),
                    root.equaliser
                        .read(cx)
                        .measurer_for(None)
                        .map(str::to_owned),
                )
            })
        };
        let mut driven = Driven::open(cx, catalog());

        driven.click("tab-settings");
        driven.click("category-Equaliser");
        driven.scroll("settings", 6000.0);
        driven.click("settings-page-headphone-correction");

        driven.click("measurer");
        pressed_in_the_menu(&mut driven, "rtings");

        assert_eq!(
            worn(&mut driven),
            (Some("rtings".to_owned()), Some("rtings".to_owned()))
        );

        driven.click("measurer");
        pressed_in_the_menu(&mut driven, "Best ranked");

        assert_eq!(worn(&mut driven), (None, None));
    }

    #[gpui::test]
    fn a_measurer_is_chosen_for_the_device_in_use_alone_and_worn_at_once(cx: &mut TestAppContext) {
        use resonate_engine::NodeName;

        let desk = NodeName::new("alsa_output.desk");
        let worn = |driven: &mut Driven| {
            let desk = desk.clone();
            driven.read(move |root, cx| {
                (
                    cx.global::<ResonateApp>().measurers.clone(),
                    root.equaliser
                        .read(cx)
                        .measurer_for(Some(&desk))
                        .map(str::to_owned),
                )
            })
        };
        let mut driven = Driven::hearing(
            cx,
            catalog(),
            vec![
                sink_named(1, "alsa_output.desk", "Desk speakers", true),
                sink_named(2, "alsa_output.usb", "USB DAC", false),
            ],
        );

        driven.until(|root, cx| root.player.read(cx).sinks().len() == 2);
        driven.click("tab-settings");
        driven.click("category-Equaliser");
        driven.scroll("settings", 6000.0);
        driven.click("settings-page-headphone-correction");

        driven.click("measurer");
        pressed_in_the_menu(&mut driven, "rtings");
        driven.click("device-measurer");
        pressed_in_the_menu(&mut driven, "crinacle");

        let (measurers, for_the_desk) = worn(&mut driven);

        assert_eq!(measurers.fallback.as_deref(), Some("rtings"));
        assert_eq!(measurers.of_the_device(&desk), Some("crinacle"));
        assert_eq!(measurers.by_sink.len(), 1);
        assert_eq!(for_the_desk.as_deref(), Some("crinacle"));

        driven.click("device-measurer");
        pressed_in_the_menu(&mut driven, "As for the rest");

        let (measurers, for_the_desk) = worn(&mut driven);

        assert_eq!(measurers.fallback.as_deref(), Some("rtings"));
        assert!(measurers.by_sink.is_empty());
        assert_eq!(for_the_desk.as_deref(), Some("rtings"));
    }

    #[gpui::test]
    fn a_shorter_history_is_armed_by_the_first_press_and_kept_by_the_second(
        cx: &mut TestAppContext,
    ) {
        let six_months = resonate_library::HistoryKept::for_days(182).expect("a span of days");
        let kept = |driven: &mut Driven| {
            driven.read(|root, cx| {
                (
                    cx.global::<ResonateApp>().history_kept,
                    root.history_armed(cx),
                )
            })
        };
        let mut driven = Driven::open(cx, catalog());

        driven.click("tab-settings");
        driven.focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
        driven.cx.simulate_input("listened");
        driven.settle();

        driven.click("history-kept-4");

        assert_eq!(
            kept(&mut driven),
            (resonate_library::HistoryKept::Forever, Some(six_months)),
            "the first press forgot listens rather than asking again"
        );

        driven.click("history-kept-4");

        assert_eq!(kept(&mut driven), (six_months, None));

        driven.click("history-kept-0");

        assert_eq!(
            kept(&mut driven),
            (resonate_library::HistoryKept::Forever, None),
            "keeping more was asked about twice"
        );
    }

    #[gpui::test]
    fn forgetting_a_folder_is_armed_by_the_first_press_and_done_by_the_second(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let library = catalog();
        let music = folder.path().join("music");

        fs::create_dir_all(&music).expect("a folder to forget");
        library.add_root(&music).expect("the root is added");

        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);
        let forget: &'static str =
            Box::leak(format!("{}-forget", music.display()).into_boxed_str());

        driven.click("tab-settings");
        driven.click("category-Library");

        driven.click(forget);

        assert_eq!(
            driven.read(|root, cx| root.folder_armed(cx).cloned()),
            Some(music.clone())
        );
        assert_eq!(
            library.roots().expect("the roots read"),
            vec![music.clone()]
        );

        driven.click(forget);

        driven.until(|_, _| library.roots().expect("the roots read").is_empty());

        assert_eq!(driven.read(|root, cx| root.folder_armed(cx).cloned()), None);
    }

    #[gpui::test]
    fn the_wheel_scrolls_the_settings_body(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        driven.click("tab-settings");

        let before = driven.read(|root, cx| root.settings_pane.read(cx).shown.scroll.offset().y);

        driven.scroll("settings", 400.0);

        let after = driven.read(|root, cx| root.settings_pane.read(cx).shown.scroll.offset().y);

        assert!(
            after < before,
            "the body did not scroll: {before:?} to {after:?}"
        );
    }

    #[gpui::test]
    fn the_reduce_motion_switch_reaches_gpui_and_the_app_global(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Appearance);

        assert!(!driven.read(|_, cx| cx.reduce_motion()));

        let track = named("reduce-motion", "track");

        driven.scroll("settings", 400.0);
        driven.click(track);
        driven.until(|_, cx| cx.reduce_motion());

        assert!(driven.read(|_, cx| cx.global::<ResonateApp>().reduced_motion));

        driven.click(track);
        driven.until(|_, cx| !cx.reduce_motion());

        assert!(!driven.read(|_, cx| cx.global::<ResonateApp>().reduced_motion));
    }

    #[gpui::test]
    fn a_language_chosen_in_the_pane_is_spoken_and_its_menus_laid_out_again_at_once(
        cx: &mut TestAppContext,
    ) {
        use resonate_words::{Language, LanguageChoice};

        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Appearance);
        driven.cx.update(|_, cx| cx.set_menus(Vec::new()));

        assert!(
            driven
                .read(|_, cx| cx.get_menus())
                .is_some_and(|menus| menus.is_empty())
        );

        driven.click(named("language", 2));
        driven.until(|_, cx| {
            cx.global::<ResonateApp>().language == LanguageChoice::Chosen(Language::French)
        });

        let menus = driven.read(|_, cx| cx.get_menus()).expect("a menu bar");
        let names: Vec<_> = menus.iter().map(|menu| menu.name.to_string()).collect();

        assert_eq!(resonate_words::spoken(), Language::French);
        assert!(names.contains(&"Lecture".to_owned()));
        assert!(names.contains(&"Édition".to_owned()));
    }

    #[gpui::test]
    fn a_region_chosen_in_the_pane_groups_the_figures_drawn_at_once_and_is_kept(
        cx: &mut TestAppContext,
    ) {
        use resonate_words::RegionChoice;

        let german = RegionChoice::parse("de-DE").expect("a region");
        let at = RegionChoice::ALL
            .iter()
            .position(|offered| *offered == german)
            .expect("Germany offered");

        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Appearance);

        let recorded = recording_what_is_stored(&mut driven);

        driven.click(named("region", at));
        driven.until(|_, cx| cx.global::<ResonateApp>().region == german);

        assert_eq!(crate::format::count(12_345_usize), "12.345");
        assert_eq!(
            resonate_words::day_month_and_year(2026, 11, 13),
            "13 Nov 2026"
        );

        let deadline = Instant::now() + PATIENCE;

        while !recorded.lock().iter().any(|change| {
            *change
                == crate::settings::SettingChange::Store(crate::settings::Setting::Region(german))
        }) {
            assert!(Instant::now() < deadline, "the region was never kept");

            driven.settle();
            thread::sleep(FRAME);
        }

        driven.root.update(&mut driven.cx, |root, cx| {
            root.settle_the_region(RegionChoice::System, cx);
        });
        driven.settle();

        assert_eq!(
            resonate_words::settled_conventions(),
            RegionChoice::System.conventions()
        );
    }

    #[gpui::test]
    fn putting_the_language_back_to_the_systems_is_spoken_at_once_too(cx: &mut TestAppContext) {
        use resonate_words::LanguageChoice;

        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Appearance);
        driven.cx.update(|_, cx| cx.set_menus(Vec::new()));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.speak(LanguageChoice::System, cx);
        });
        driven.settle();

        let menus = driven.read(|_, cx| cx.get_menus()).expect("a menu bar");

        assert_eq!(menus.len(), 5);
        assert_eq!(
            resonate_words::spoken(),
            LanguageChoice::System.language(&resonate_words::languages_the_listener_reads())
        );
    }

    #[gpui::test]
    fn ending_the_following_of_the_desktop_keeps_the_palette_and_size_worn_at_that_moment(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        driven.wearing_alone();

        let (kept, worn) = driven.root.update(&mut driven.cx, |root, cx| {
            theme::hear_the_desktop(DesktopLook {
                ground: Some(Ground::Light),
                text_scale: Some(1.5),
            });

            let worn = theme::worn();

            root.follow_the_desktop_scheme(false, cx);
            root.follow_the_desktop_text_size(false, cx);

            let kept = theme::chosen();

            theme::hear_the_desktop(DesktopLook::default());
            (kept, worn)
        });

        assert_eq!(worn.theme, Theme::Light);
        assert_eq!(worn.text_size, TextSize::Larger);
        assert_eq!(kept.theme, Theme::Light);
        assert_eq!(kept.text_size, TextSize::Larger);
        assert!(!kept.follows.scheme);
        assert!(!kept.follows.text);

        theme::wear(Appearance::default());
    }

    #[gpui::test]
    fn tabbing_onto_an_icon_only_control_names_it_where_a_pointer_would_have_shown_a_hint(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let files = [folder.tone("one.wav", 5)];
        let mut driven = Driven::opened_in(cx, catalog(), &folder);

        driven.play(&files);

        let root = driven.root.clone();
        let named_now = |driven: &mut Driven| {
            driven
                .cx
                .update(|window, cx| root.read(cx).focused_control_named(window, cx))
        };

        assert_eq!(named_now(&mut driven), None);
        assert!(
            tabbed_onto(&mut driven, "next"),
            "tab never reached the next button"
        );

        let caption = named_now(&mut driven).expect("the focused button is named");

        assert!(caption.contains("Next"), "the caption reads {caption:?}");

        driven.click("tab-tracks");
        driven.settle();

        assert_eq!(named_now(&mut driven), None);
    }

    #[gpui::test]
    fn a_press_on_the_listen_button_opens_the_sheet_and_its_rows_choose_a_microphone(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        assert!(!driven.read(|root, cx| root.listen.read(cx).is_open()));

        driven.click("listen");

        assert!(driven.read(|root, cx| root.listen.read(cx).is_open()));

        driven.click("listen-microphone");

        assert_eq!(
            driven.read(|root, cx| root.listen.read(cx).from().clone()),
            Listening::Microphone(None)
        );

        let listen = driven.read(|root, _| root.listen.clone());

        driven.cx.update(|_, cx| {
            listen.update(cx, |listen, cx| {
                listen.hearing_of(vec![
                    ("alsa_input.desk".to_owned(), "Desk microphone".to_owned()),
                    ("alsa_input.headset".to_owned(), "Headset".to_owned()),
                ]);
                cx.notify();
            });
        });
        driven.click("listen-microphone-choice-1");

        assert_eq!(
            driven.read(|root, cx| root.listen.read(cx).from().clone()),
            Listening::Microphone(Some(resonate_engine::NodeName::new("alsa_input.headset")))
        );

        if resonate_listen::desktop_is_heard() {
            driven.click("listen-desktop");

            assert_eq!(
                driven.read(|root, cx| root.listen.read(cx).from().clone()),
                Listening::Desktop
            );
        }

        driven.click("listen-keep-track");

        assert!(driven.read(|root, cx| root.listen.read(cx).keeps_listening()));

        driven.click("listen-keep-track");

        assert!(!driven.read(|root, cx| root.listen.read(cx).keeps_listening()));
    }

    fn pressed_until(
        driven: &mut Driven,
        id: &'static str,
        index: usize,
        holds: impl Fn(&resonate_engine::OutputSettings) -> bool,
    ) {
        driven.click(named(id, index));
        driven.until(|root, cx| holds(root.player.read(cx).output_settings()));
    }

    fn flipped_until(
        driven: &mut Driven,
        id: &'static str,
        read: impl Fn(&resonate_engine::OutputSettings) -> bool,
    ) {
        let before = driven.read(|root, cx| read(root.player.read(cx).output_settings()));

        let track = named(id, "track");

        driven.click(track);
        driven.until(|root, cx| read(root.player.read(cx).output_settings()) != before);
        driven.click(track);
        driven.until(|root, cx| read(root.player.read(cx).output_settings()) == before);
    }

    #[gpui::test]
    fn every_choice_and_switch_of_the_processing_category_reaches_the_engine(
        cx: &mut TestAppContext,
    ) {
        use resonate_core::Trim;
        use resonate_engine::{
            Crossfeed, DitherKind, FilterPhase, Levelling, NoiseShaping, Quality, ReplayGainMode,
            Restoration,
        };

        let trim = |millibels| Trim::from_millibels(millibels).expect("a trim");
        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Processing);

        for (index, held) in [
            Quality::LowLatency,
            Quality::Balanced,
            Quality::High,
            Quality::VeryHigh,
        ]
        .into_iter()
        .enumerate()
        {
            pressed_until(&mut driven, "quality", index, |settings| {
                settings.quality == held
            });
        }

        for (index, held) in [
            FilterPhase::Linear,
            FilterPhase::Intermediate,
            FilterPhase::Minimum,
        ]
        .into_iter()
        .enumerate()
        {
            pressed_until(&mut driven, "filter-phase", index, |settings| {
                settings.filter_phase == held
            });
        }

        driven.scroll("settings", 300.0);

        for (index, held) in [Restoration::Off, Restoration::Repair, Restoration::Extend]
            .into_iter()
            .enumerate()
        {
            pressed_until(&mut driven, "restore-lossy", index, |settings| {
                settings.restoration == held
            });
        }

        for (index, held) in [
            DitherKind::None,
            DitherKind::Rectangular,
            DitherKind::Triangular,
        ]
        .into_iter()
        .enumerate()
        {
            pressed_until(&mut driven, "dither", index, |settings| {
                settings.dither == held
            });
        }

        for (index, held) in [
            NoiseShaping::None,
            NoiseShaping::Lipshitz,
            NoiseShaping::Threshold,
        ]
        .into_iter()
        .enumerate()
        {
            pressed_until(&mut driven, "noise-shaping", index, |settings| {
                settings.noise_shaping == held
            });
        }

        for (index, held) in [
            ReplayGainMode::Off,
            ReplayGainMode::Track,
            ReplayGainMode::Album,
        ]
        .into_iter()
        .enumerate()
        {
            pressed_until(&mut driven, "replay-gain", index, |settings| {
                settings.replay_gain == held
            });
        }

        for (index, millibels) in [-600, -300, 0, 300, 600].into_iter().enumerate() {
            pressed_until(&mut driven, "pre-amp", index, |settings| {
                settings.levelling.pre_amp == trim(millibels)
            });
        }

        for (index, millibels) in [0, -300, -600, -900].into_iter().enumerate() {
            pressed_until(&mut driven, "untagged", index, |settings| {
                settings.levelling.untagged == trim(millibels)
            });
        }

        assert_eq!(
            driven.read(|root, cx| root.player.read(cx).output_settings().levelling),
            Levelling {
                pre_amp: trim(600),
                untagged: trim(-900),
            },
            "one level setting undid the other"
        );

        flipped_until(&mut driven, "true-peak", |settings| settings.true_peak);
        driven.scroll("settings", 600.0);

        for (index, held) in [
            Crossfeed::Off,
            Crossfeed::Light,
            Crossfeed::Moderate,
            Crossfeed::Strong,
        ]
        .into_iter()
        .enumerate()
        {
            pressed_until(&mut driven, "crossfeed", index, |settings| {
                settings.crossfeed == held
            });
        }
    }

    #[gpui::test]
    fn a_speaker_angle_chosen_in_the_room_correction_group_is_worn_at_once(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        showing_settings_page(&mut driven, crate::views::settings::Page::RoomCorrection);

        for _ in 0..60 {
            let in_reach = driven
                .cx
                .debug_bounds(named("speaker-angle", 45))
                .is_some_and(|bounds| {
                    bounds.center().y > px(150.0) && bounds.center().y < px(500.0)
                });

            if in_reach {
                break;
            }

            driven.scroll("settings", 200.0);
        }

        driven.click(named("speaker-angle", 45));

        driven.until(|_, cx| cx.global::<ResonateApp>().speaker_angle.degrees() == 45);
    }

    fn scrolled_to(driven: &mut Driven, id: &'static str) {
        for _ in 0..80 {
            let in_reach = driven.cx.debug_bounds(id).is_some_and(|bounds| {
                bounds.center().y > px(150.0) && bounds.center().y < px(500.0)
            });

            if in_reach {
                return;
            }

            driven.scroll("settings", 200.0);
        }
    }

    #[gpui::test]
    fn any_speaker_angle_elevation_and_head_turn_is_reached_by_stepping_from_the_room_correction_group(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        showing_settings_page(&mut driven, crate::views::settings::Page::RoomCorrection);
        scrolled_to(&mut driven, "speaker-angle-more");

        driven.click("speaker-angle-more");
        driven.until(|_, cx| cx.global::<ResonateApp>().speaker_angle.degrees() == 31);
        driven.click("speaker-angle-less");
        driven.click("speaker-angle-less");
        driven.until(|_, cx| cx.global::<ResonateApp>().speaker_angle.degrees() == 29);

        scrolled_to(&mut driven, "speaker-elevation-more");
        driven.click("speaker-elevation-more");
        driven.until(|_, cx| cx.global::<ResonateApp>().speaker_elevation.degrees() == 1);
        driven.click(named("speaker-elevation", 30));
        driven.until(|_, cx| cx.global::<ResonateApp>().speaker_elevation.degrees() == 30);
        driven.click("speaker-elevation-less");
        driven.until(|_, cx| cx.global::<ResonateApp>().speaker_elevation.degrees() == 29);

        scrolled_to(&mut driven, "head-yaw-more");
        driven.click("head-yaw-more");
        driven.until(|_, cx| cx.global::<ResonateApp>().head_yaw.degrees() == 1);
        driven.click(named("head-yaw", 20));
        driven.until(|_, cx| cx.global::<ResonateApp>().head_yaw.degrees() == 20);
        driven.click("head-yaw-less");
        driven.until(|_, cx| cx.global::<ResonateApp>().head_yaw.degrees() == 19);
    }

    #[gpui::test]
    fn measure_in_the_equaliser_pane_plays_the_sweep_and_keeps_the_fit_as_a_profile(
        cx: &mut TestAppContext,
    ) {
        struct Flat;

        impl crate::Measures for Flat {
            fn measure(
                &self,
                _through: Option<&resonate_engine::NodeName>,
                _from: &resonate_listen::Listening,
                _hearing: &resonate_listen::Hearing,
                _calibration: Option<&resonate_eq::Response>,
            ) -> std::result::Result<resonate_eq::Response, crate::Unmeasured> {
                let points = (0..60)
                    .map(|step| resonate_eq::Point {
                        hertz: 20.0 * 1.12_f64.powi(step),
                        decibels: if step < 20 { 6.0 } else { 0.0 },
                    })
                    .collect();
                Ok(resonate_eq::Response::from_points(points).expect("a response"))
            }
        }

        let mut driven = Driven::open(cx, catalog());

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|app, _| app.measures = Some(Arc::new(Flat)));
        });
        showing_settings_page(&mut driven, crate::views::settings::Page::RoomMeasurement);
        scrolled_to(&mut driven, "measure-the-room");

        driven.click("measure-the-room");

        driven.until(|root, cx| {
            root.equaliser
                .read(cx)
                .kept()
                .iter()
                .any(|name| name.as_str() == "measured")
        });
    }

    #[gpui::test]
    fn measure_in_the_equaliser_pane_keeps_the_name_typed_takes_off_the_calibration_chosen_and_lets_it_go(
        cx: &mut TestAppContext,
    ) {
        struct Remembers(Arc<std::sync::atomic::AtomicUsize>);

        impl crate::Measures for Remembers {
            fn measure(
                &self,
                _through: Option<&resonate_engine::NodeName>,
                _from: &resonate_listen::Listening,
                _hearing: &resonate_listen::Hearing,
                calibration: Option<&resonate_eq::Response>,
            ) -> std::result::Result<resonate_eq::Response, crate::Unmeasured> {
                self.0.store(
                    calibration.map_or(0, |response| response.points().len()),
                    std::sync::atomic::Ordering::Relaxed,
                );

                let points = (0..60)
                    .map(|step| resonate_eq::Point {
                        hertz: 20.0 * 1.12_f64.powi(step),
                        decibels: if step < 20 { 6.0 } else { 0.0 },
                    })
                    .collect();
                Ok(resonate_eq::Response::from_points(points).expect("a response"))
            }
        }

        let folder = std::env::temp_dir().join(format!(
            "resonate-ui-driven-calibration-{}",
            std::process::id()
        ));

        std::fs::create_dir_all(&folder).expect("a scratch folder");

        let microphone = folder.join("microphone.csv");
        let rows: String = (0..12)
            .map(|step| format!("{},0.5\n", 100 * (step + 1)))
            .collect();

        std::fs::write(&microphone, format!("frequency,raw\n{rows}")).expect("a calibration");

        let read = Arc::new(std::sync::atomic::AtomicUsize::new(0));

        let mut driven = Driven::open(cx, catalog());
        let rig = Arc::new(Remembers(read.clone()));

        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(|app, _| app.measures = Some(rig));
        });
        showing_settings_page(&mut driven, crate::views::settings::Page::RoomMeasurement);

        let root = driven.root.clone();
        let chosen = microphone.clone();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.calibrate_with(Some(chosen), cx));
        });
        typed_into(
            &mut driven,
            |root, cx| root.settings_fields.read(cx).measured_as.clone(),
            "Bedroom",
        );
        scrolled_to(&mut driven, "measure-the-room");

        driven.click("measure-the-room");

        driven.until(|root, cx| {
            root.equaliser
                .read(cx)
                .kept()
                .iter()
                .any(|name| name.as_str() == "Bedroom")
        });

        let held = read.load(std::sync::atomic::Ordering::Relaxed);

        scrolled_to(&mut driven, "measure-calibration-forget");
        driven.click("measure-calibration-forget");
        driven.until(|root, cx| root.equaliser.read(cx).calibration().is_none());

        let _ = std::fs::remove_dir_all(&folder);

        assert!(held >= 8, "{held}");
    }

    #[gpui::test]
    fn every_choice_and_switch_of_the_output_category_reaches_the_engine(cx: &mut TestAppContext) {
        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Output);

        pressed_until(&mut driven, "sample-rate", 1, |settings| {
            !settings.prefer_bit_perfect
        });
        pressed_until(&mut driven, "sample-rate", 0, |settings| {
            settings.prefer_bit_perfect
        });

        for (index, held) in resonate_core::ChannelFold::ALL
            .into_iter()
            .enumerate()
            .rev()
        {
            pressed_until(&mut driven, "channels", index, |settings| {
                settings.channel_fold == held
            });
        }

        if Group::GraphRate.is_offered() {
            pressed_until(&mut driven, "graph-rate", 0, |settings| {
                settings.force_graph_rate
            });
            pressed_until(&mut driven, "graph-rate", 1, |settings| {
                !settings.force_graph_rate
            });
        }

        for (index, millis) in [100, 250, 500, 1_000].into_iter().enumerate() {
            pressed_until(&mut driven, "buffer", index, |settings| {
                settings.buffer == Duration::from_millis(millis)
            });
        }

        flipped_until(&mut driven, "device-volume", |settings| {
            settings.device_volume
        });
        flipped_until(&mut driven, "dop", |settings| settings.dop);
        flipped_until(&mut driven, "dsd-like-pcm", |settings| {
            settings.dsd_like_pcm
        });
    }

    fn sink_named(id: u32, name: &str, description: &str, is_default: bool) -> SinkInfo {
        use resonate_core::{ChannelLayout, SampleFormat, SampleRate};
        use resonate_engine::{NodeName, SinkFormats, Words};

        SinkInfo {
            id: SinkId::new(id),
            name: NodeName::new(name),
            aliases: Vec::new(),
            description: description.to_owned(),
            is_default,
            is_hardware: true,
            port: None,
            profile: None,
            formats: vec![SinkFormats {
                format: SampleFormat::S32,
                words: Words::offered_for(SampleFormat::S32),
                rates: vec![SampleRate::HZ_48000],
                channels: vec![ChannelLayout::Stereo],
            }],
            allowed_rates: vec![SampleRate::HZ_48000],
            current_rate: Some(SampleRate::HZ_48000),
        }
    }

    #[gpui::test]
    fn every_device_row_is_pressed_to_choose_its_sink_and_the_default_row_lets_go(
        cx: &mut TestAppContext,
    ) {
        use resonate_engine::NodeName;

        let mut driven = Driven::hearing(
            cx,
            catalog(),
            vec![
                sink_named(1, "alsa_output.desk", "Desk speakers", true),
                sink_named(2, "alsa_output.usb", "USB DAC", false),
                sink_named(3, "bluez_output.buds", "Earbuds", false),
            ],
        );

        driven.until(|root, cx| root.player.read(cx).sinks().len() == 3);
        showing_settings(&mut driven, SettingsCategory::Output);

        let chosen = |driven: &mut Driven| {
            driven.read(|root, cx| root.player.read(cx).output_settings().sink.clone())
        };

        assert_eq!(chosen(&mut driven), None);

        for name in ["alsa_output.usb", "bluez_output.buds", "alsa_output.desk"] {
            driven.click(named_by(name));
            driven.until(|root, cx| {
                root.player.read(cx).output_settings().sink == Some(NodeName::new(name))
            });
        }

        driven.click("follow-the-default");
        driven.until(|root, cx| root.player.read(cx).output_settings().sink.is_none());
    }

    #[gpui::test]
    fn the_bluetooth_choices_appear_with_the_switch_and_each_reaches_the_engine(
        cx: &mut TestAppContext,
    ) {
        if !Group::Bluetooth.is_offered() {
            return;
        }

        let mut driven = Driven::open(cx, catalog());

        showing_settings(&mut driven, SettingsCategory::Output);

        let wake = |driven: &mut Driven| {
            driven.read(|root, cx| root.player.read(cx).output_settings().bluetooth)
        };

        assert!(!wake(&mut driven).on);

        scrolled_to(&mut driven, "bluetooth-wake-track");
        driven.click("bluetooth-wake-track");
        driven.until(|root, cx| root.player.read(cx).output_settings().bluetooth.on);

        for (index, millis) in [250, 500, 750, 1_000, 1_500].into_iter().enumerate() {
            pressed_until(&mut driven, "bluetooth-lead", index, |settings| {
                settings.bluetooth.lead == Duration::from_millis(millis)
            });
        }

        for (index, seconds) in [60, 300, 900, 3_600].into_iter().enumerate() {
            pressed_until(&mut driven, "bluetooth-awake", index, |settings| {
                settings.bluetooth.awake_for == Duration::from_secs(seconds)
            });
        }

        assert!(
            wake(&mut driven).on,
            "a choice under the switch turned it off"
        );
        assert_eq!(wake(&mut driven).lead, Duration::from_millis(1_500));

        driven.click("bluetooth-wake-track");
        driven.until(|root, cx| !root.player.read(cx).output_settings().bluetooth.on);
    }

    const A_READ: Duration = Duration::from_secs(1);

    fn a_spotify_song(title: &str) -> crate::ConnectSong {
        crate::ConnectSong {
            title: Some(title.to_owned()),
            artist: Some("An Artist".to_owned()),
            album: Some("An Album".to_owned()),
            ..crate::ConnectSong::default()
        }
    }

    fn spotify_playing(
        song: crate::ConnectSong,
        seekable: bool,
        skippable: bool,
    ) -> crate::ConnectShown {
        crate::ConnectShown {
            song: Some(song),
            playing: true,
            position: Duration::from_secs(20),
            length: Some(Duration::from_secs(200)),
            volume: 40,
            seekable,
            skippable,
            upcoming: vec![a_spotify_song("Coming Up")],
            ..crate::ConnectShown::resting(crate::SoloistShown::Ready {
                build: None,
                expires: None,
            })
        }
    }

    fn with_spotify_playing(
        cx: &mut TestAppContext,
        shown: crate::ConnectShown,
    ) -> (Driven, Arc<FakeConnecting>) {
        let connecting = FakeConnecting::showing(shown.soloist.clone());
        let mut driven = Driven::open(cx, catalog());
        let given = Arc::clone(&connecting) as Arc<dyn crate::Connecting>;

        *connecting.playing.lock() = Some(shown);
        driven.cx.update(|_, cx| {
            cx.update_global::<ResonateApp, _>(move |global, _| global.connecting = Some(given));
        });
        driven.until_ticking(A_READ, |root, cx| {
            root.zones.read(cx).switcher().spotify_offered()
        });
        driven
            .root
            .update(&mut driven.cx, |root, cx| root.show_spotify(cx));
        driven.settle();
        (driven, connecting)
    }

    #[gpui::test]
    fn the_spotify_entry_appears_once_soloist_runs_and_its_transport_drives_connect(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, connecting) = with_spotify_playing(
            cx,
            spotify_playing(a_spotify_song("Mirrored Song"), true, true),
        );

        assert!(driven.read(|root, cx| root.zones.read(cx).switcher().spotify_chosen()));
        assert_eq!(
            driven.read(|root, cx| root
                .zones
                .read(cx)
                .switcher()
                .label()
                .as_deref()
                .map(str::to_owned)),
            Some("Spotify".to_owned())
        );

        driven.bounds_of("Mirrored Song");
        driven.bounds_of("spotify-seek");
        driven.click("next");
        driven.until_ticking(A_READ, |_, _| {
            connecting.pressed() == [crate::ConnectKey::Next]
        });
        driven.click("play");
        driven.until_ticking(A_READ, |_, _| {
            connecting.pressed() == [crate::ConnectKey::Next, crate::ConnectKey::Toggle]
        });
    }

    #[gpui::test]
    fn a_zone_is_shown_again_from_the_spotify_entry_and_spotify_withdrawn_returns_to_the_zone(
        cx: &mut TestAppContext,
    ) {
        let (mut driven, connecting) = with_spotify_playing(
            cx,
            spotify_playing(a_spotify_song("Mirrored Song"), true, true),
        );

        driven.root.update(&mut driven.cx, |root, cx| {
            root.show_zone(ZoneId::FIRST, cx);
        });
        driven.settle();

        assert!(driven.read(|root, cx| {
            let switcher = root.zones.read(cx).switcher();

            !switcher.spotify_chosen() && switcher.spotify_offered()
        }));

        driven
            .root
            .update(&mut driven.cx, |root, cx| root.show_spotify(cx));
        *connecting.soloist.lock() = crate::SoloistShown::Stopped;
        driven.until_ticking(A_READ, |root, cx| {
            !root.zones.read(cx).switcher().spotify_offered()
        });

        assert!(driven.read(|root, cx| !root.zones.read(cx).switcher().spotify_chosen()));
    }

    #[gpui::test]
    fn an_advert_draws_no_seek_and_no_next(cx: &mut TestAppContext) {
        let advert = crate::ConnectSong {
            advert: true,
            title: Some("Buy Something".to_owned()),
            ..crate::ConnectSong::default()
        };
        let (mut driven, connecting) =
            with_spotify_playing(cx, spotify_playing(advert, false, false));

        driven.bounds_of(crate::words::transport::advertisement());

        assert!(driven.cx.debug_bounds("spotify-seek").is_none());
        assert!(driven.cx.debug_bounds("Buy Something").is_none());

        driven.click("next");
        driven.settle();

        assert_eq!(connecting.pressed(), Vec::new());
    }

    #[gpui::test]
    fn the_queue_pane_lists_what_spotify_has_up_next_read_only(cx: &mut TestAppContext) {
        let (mut driven, _) = with_spotify_playing(
            cx,
            spotify_playing(a_spotify_song("Mirrored Song"), true, true),
        );

        driven
            .root
            .update(&mut driven.cx, |root, cx| root.set_pane(Pane::Queue, cx));
        driven.until_drawn("spotify-up-next-0");
    }

    #[gpui::test]
    fn while_spotify_is_shown_a_play_command_never_starts_the_hidden_zone(cx: &mut TestAppContext) {
        let (mut driven, connecting) = with_spotify_playing(
            cx,
            spotify_playing(a_spotify_song("Mirrored Song"), true, true),
        );

        driven.root.update(&mut driven.cx, |root, cx| {
            root.send(resonate_engine::Command::Play, cx);
            root.send(resonate_engine::Command::Stop, cx);
            root.send(resonate_engine::Command::Next, cx);
        });
        driven.until_ticking(A_READ, |_, _| {
            connecting.pressed() == [crate::ConnectKey::Toggle, crate::ConnectKey::Next]
        });

        assert_eq!(
            driven.read(|root, cx| root
                .zones
                .read(cx)
                .player_of(resonate_core::ZoneId::FIRST)
                .expect("the first zone is held")
                .read(cx)
                .state()
                .playback),
            resonate_engine::PlaybackState::Idle
        );
    }

    fn an_album_of_three(folder: &Folder) -> Vec<PathBuf> {
        ["Slow Water", "Paper Boats", "Harbour Lights"]
            .into_iter()
            .map(|title| {
                folder.tagged(
                    &format!("{title}.wav"),
                    4,
                    &[(b"INAM", title), (b"IPRD", "Low Tide")],
                )
            })
            .collect()
    }

    fn listening(driven: &mut Driven) -> bool {
        driven.read(|root, cx| root.listening_view.read(cx).is_open())
    }

    fn shuffled(driven: &mut Driven) -> bool {
        driven.read(|root, cx| root.player.read(cx).state().shuffle)
    }

    fn full_screen(driven: &mut Driven) -> bool {
        driven.cx.update(|window, _| window.is_fullscreen())
    }

    #[gpui::test]
    fn the_listening_view_plays_an_album_through_in_its_order_and_gives_the_shuffle_back_on_leaving(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let album = an_album_of_three(&folder);
        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.play(&album);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.send(Command::SetShuffle(true), cx);
        });
        driven.until(|root, cx| root.player.read(cx).state().shuffle);

        driven.cx.simulate_keystrokes("secondary-shift-l");
        driven.until(|root, cx| {
            root.listening_view.read(cx).is_open() && !root.player.read(cx).state().shuffle
        });

        let played_in = driven.read(|root, cx| {
            root.player
                .read(cx)
                .queue()
                .iter()
                .map(|item| item.location.clone())
                .collect::<Vec<_>>()
        });
        let listed_in: Vec<MediaLocation> = album.iter().map(MediaLocation::local).collect();

        assert_eq!(played_in, listed_in, "the album does not play in its order");
        assert!(
            full_screen(&mut driven),
            "the window was not put full screen"
        );

        driven.cx.simulate_keystrokes("ctrl-h");
        driven.until_said(|said| said == words::listening_view::shuffle_held());

        assert!(
            !shuffled(&mut driven),
            "the shuffle key reordered the album"
        );

        driven.click("shuffle");

        assert!(
            !shuffled(&mut driven),
            "the view's own shuffle button reordered the album"
        );

        driven.cx.simulate_keystrokes("escape");
        driven.until(|root, cx| {
            !root.listening_view.read(cx).is_open() && root.player.read(cx).state().shuffle
        });

        assert!(!full_screen(&mut driven), "the window stayed full screen");
    }

    #[gpui::test]
    fn the_listening_view_takes_no_shuffle_from_a_queue_that_is_no_album(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let songs = [
            folder.tagged("one.wav", 2, &[(b"INAM", "One"), (b"IPRD", "Low Tide")]),
            folder.tagged("two.wav", 2, &[(b"INAM", "Two"), (b"IPRD", "High Water")]),
        ];
        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.play(&songs);
        driven.root.update(&mut driven.cx, |root, cx| {
            root.send(Command::SetShuffle(true), cx);
        });
        driven.until(|root, cx| root.player.read(cx).state().shuffle);

        driven.cx.simulate_keystrokes("secondary-shift-l");
        driven.until(|root, cx| root.listening_view.read(cx).is_open());

        assert!(shuffled(&mut driven), "a mixed queue lost its shuffle");

        driven.cx.simulate_keystrokes("secondary-shift-l");
        driven.until(|root, cx| !root.listening_view.read(cx).is_open());

        assert!(shuffled(&mut driven));
    }

    #[gpui::test]
    fn the_listening_view_opens_from_the_now_playing_panel_and_the_palette_and_hides_the_chrome(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let album = an_album_of_three(&folder);
        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.play(&album);
        driven.until_drawn("listening-view");
        driven.click("listening-view");

        assert!(listening(&mut driven));
        assert!(
            driven.cx.debug_bounds("tab-albums").is_none(),
            "the sidebar still stands beside the listening view"
        );
        assert!(
            driven.cx.debug_bounds("listening-controls").is_some(),
            "the controls did not arrive with the view"
        );

        driven.cx.advance_clock(Duration::from_secs(5));
        driven.settle();

        assert!(
            driven.cx.debug_bounds("listening-controls").is_some(),
            "the controls left the view while nothing moved"
        );

        driven.cx.simulate_keystrokes("secondary-k");
        driven.settle();
        driven.cx.simulate_input("listening view");
        driven.settle();
        driven.cx.simulate_keystrokes("enter");
        driven.settle();

        assert!(!listening(&mut driven), "the palette left the view open");
        assert!(driven.cx.debug_bounds("tab-albums").is_some());
    }

    #[gpui::test]
    fn a_press_on_a_palette_entry_scrolled_out_of_the_results_is_refused_naming_the_selector(
        cx: &mut TestAppContext,
    ) {
        let mut driven = Driven::open(cx, catalog());

        driven.cx.simulate_keystrokes("secondary-k");
        driven.settle();

        let results = driven.bounds_of("palette-results-scroll");
        let hidden = (0..200)
            .map(|index| named("palette-entry", index))
            .find(|entry| {
                driven
                    .cx
                    .debug_bounds(entry)
                    .is_some_and(|bounds| !results.contains(&bounds.center()))
            })
            .expect("the palette lists more than its results show");

        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            driven.click(hidden);
        }))
        .expect_err("a press on an entry out of view went through");
        let said = refused
            .downcast_ref::<String>()
            .expect("the refusal says why");

        assert!(said.contains(hidden), "{said}");
        assert!(said.contains("scroll it into reach first"), "{said}");

        driven.scroll("palette-results-scroll", 10_000.0);
        driven.settle();

        let reachable = (0..200)
            .map(|index| named("palette-entry", index))
            .filter(|entry| {
                driven
                    .cx
                    .debug_bounds(entry)
                    .is_some_and(|bounds| results.contains(&bounds.center()))
            })
            .count();

        assert!(reachable > 0, "scrolling the results showed no entry");
    }

    #[gpui::test]
    fn the_listening_views_controls_centre_play_and_end_on_their_volume_rail(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let album = an_album_of_three(&folder);
        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.play(&album);
        driven.until_drawn("listening-view");
        driven.click("listening-view");

        let controls = driven.bounds_of("listening-controls");
        let play = driven.bounds_of("play");
        let speaker = driven.bounds_of("volume-icon");
        let rail = driven.read(|root, cx| {
            root.rails
                .read(cx)
                .rail(slider::Handle::Volume)
                .painted_as()
                .get()
        });

        assert!(
            (f32::from(play.center().x) - f32::from(controls.center().x)).abs() <= 1.0,
            "play stands off the controls' middle: play {play:?}, controls {controls:?}"
        );
        assert!(
            (f32::from(rail.right()) - f32::from(controls.right())).abs() <= 1.0,
            "the volume rail stops short of the controls' end: rail {rail:?}, controls {controls:?}"
        );
        assert!(
            speaker.right() <= rail.left(),
            "the speaker stands over its rail: speaker {speaker:?}, rail {rail:?}"
        );
    }

    #[gpui::test]
    fn a_press_during_a_song_change_reaches_the_arriving_song_alone(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let album = an_album_of_three(&folder);
        let library = catalog();

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.play(&album);
        driven.until_drawn("listening-view");
        driven.root.update(&mut driven.cx, |root, cx| {
            root.send(Command::Next, cx);
        });
        driven.until(|root, cx| root.player.read(cx).state().queue_position == Some(1));
        driven.until_drawn("now-playing-leaving");
        driven.click("listening-view");

        assert!(
            listening(&mut driven),
            "the leaving song's button took the press too and closed the view again"
        );
    }
}
