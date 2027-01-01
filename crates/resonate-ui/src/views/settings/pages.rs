use std::{
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};

use gpui::{Action, Keystroke, OperatingSystem, TestAppContext};
use parking_lot::Mutex;
use resonate_core::{SuggestionAlgorithm, Switch};
use resonate_library::{
    Ceiling, Library, MusicExtensions, SearchOrder, SearchSource, ServiceKind, ServiceOrder,
};

use super::{Armed, Category, Group, Page, library::Looked};
use crate::{
    ConfigKey, KeyAction, ResonateApp, Setting, SettingChange,
    app::{Next, ScanTheLibrary, ToggleMute},
    driven::{Driven, Folder},
    keymap::{self, Where},
    keys,
    settings::{Settings, SettingsWriter},
    views::shortcuts,
    words,
};

const SCROLLED_PAST: f32 = 100_000.0;
const SCROLL_STEP: f32 = 300.0;
const SCROLLS_AT_MOST: usize = 60;
const FRAME: Duration = Duration::from_millis(16);
const PATIENCE: Duration = Duration::from_secs(10);

struct Recorded(Arc<Mutex<Vec<SettingChange>>>);

impl Settings for Recorded {
    fn apply(&self, changes: &[SettingChange]) -> crate::Result<()> {
        self.0.lock().extend_from_slice(changes);
        Ok(())
    }
}

struct Pane {
    driven: Driven,
    written: Arc<Mutex<Vec<SettingChange>>>,
}

fn leaked(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

impl Pane {
    fn open(cx: &mut TestAppContext) -> Self {
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
        Self::over(cx, library)
    }

    fn over(cx: &mut TestAppContext, library: Arc<Library>) -> Self {
        let mut driven = Driven::open(cx, library);
        let written = Arc::new(Mutex::new(Vec::new()));
        let writer = SettingsWriter::in_place(Arc::new(Recorded(Arc::clone(&written))));

        driven.root.update(&mut driven.cx, |root, _| {
            root.settings_written = writer;
        });
        driven.click("tab-settings");
        Self { driven, written }
    }

    fn category(&mut self, category: Category) {
        let root = self.driven.root.clone();

        self.driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.open_the_place(category, None, cx));
        });
        self.driven.settle();
    }

    fn remembering_the_category(&mut self) {
        let root = self.driven.root.clone();

        self.driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.remember_settings_category(true, cx));
        });
        self.written_through(&stored(Setting::Switched(
            Switch::RememberSettingsCategory,
            true,
        )));
    }

    fn written_through(&mut self, last: &SettingChange) {
        let began = Instant::now();
        loop {
            self.driven.settle();

            if self.written.lock().contains(last) {
                return;
            }

            assert!(
                began.elapsed() < PATIENCE,
                "{last:?} was awaited and never written"
            );

            thread::sleep(FRAME);
        }
    }

    fn reach(&mut self, selector: &'static str) {
        reach(&mut self.driven, selector);
    }

    fn not_drawn(&mut self, selector: &'static str) {
        self.driven.scroll("settings", -SCROLLED_PAST);

        for _ in 0..SCROLLS_AT_MOST {
            assert!(
                self.driven.cx.debug_bounds(selector).is_none(),
                "{selector} is drawn where its group is not offered"
            );

            self.driven.scroll("settings", SCROLL_STEP);
        }
    }

    fn forgetting_what_was_written(&mut self) {
        self.driven.settle();
        self.written.lock().clear();
    }

    fn written_after(&mut self, wanted: usize) -> Vec<SettingChange> {
        let began = Instant::now();
        loop {
            self.driven.settle();

            let written = self.written.lock().clone();

            if written.len() >= wanted {
                return written;
            }

            assert!(
                began.elapsed() < PATIENCE,
                "{wanted} settings were awaited and these came: {written:?}"
            );

            thread::sleep(FRAME);
        }
    }

    fn pressing(&mut self, selector: &'static str, wanted: usize) -> Vec<SettingChange> {
        self.reach(selector);
        self.forgetting_what_was_written();
        self.driven.click(selector);
        self.written_after(wanted)
    }

    fn typing_into(
        &mut self,
        field: impl FnOnce(
            &crate::views::root::RootView,
            &gpui::App,
        ) -> gpui::Entity<crate::views::field::Field>,
        text: &str,
        wanted: usize,
    ) -> Vec<SettingChange> {
        self.forgetting_what_was_written();
        self.driven.focus_on(field);
        self.driven.cx.simulate_input(text);
        self.driven.cx.simulate_keystrokes("enter");
        self.written_after(wanted)
    }

    fn app<R>(&mut self, read: impl FnOnce(&ResonateApp) -> R) -> R {
        self.driven.read(|_, cx| read(cx.global::<ResonateApp>()))
    }

    fn place(&mut self) -> (Category, Option<Page>) {
        self.driven.read(|root, cx| {
            (
                root.settings_pane.read(cx).shown.category,
                root.settings_pane.read(cx).shown.page,
            )
        })
    }

    fn page(&mut self, page: Page) {
        let root = self.driven.root.clone();

        self.driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.open_the_settings_page(page, cx)));
        self.driven.settle();
    }

    fn reset_everything_landed(&mut self) -> bool {
        self.driven
            .read(|root, cx| root.settings_pane.read(cx).shown.reset_everything_landed)
    }

    fn armed(&mut self, armed: &Armed) -> bool {
        self.driven.read(|root, cx| root.is_armed(armed, cx))
    }
}

pub(super) fn reach(driven: &mut Driven, selector: &'static str) {
    driven.scroll("settings", -SCROLLED_PAST);

    let body = driven.bounds_of("settings");

    for _ in 0..SCROLLS_AT_MOST {
        let reached = driven
            .cx
            .debug_bounds(selector)
            .is_some_and(|bounds| bounds.top() >= body.top() && bounds.bottom() <= body.bottom());

        if reached {
            return;
        }

        driven.scroll("settings", SCROLL_STEP);
    }

    panic!("{selector} could not be scrolled to");
}

pub(super) fn pressed(driven: &mut Driven, selector: &'static str) {
    reach(driven, selector);
    driven.click(selector);
}

fn stored(setting: Setting) -> SettingChange {
    SettingChange::Store(setting)
}

#[gpui::test]
fn each_category_opens_onto_the_controls_it_holds(cx: &mut TestAppContext) {
    const DRAWN: [(Category, &str); 14] = [
        (Category::Output, "follow-the-default"),
        (Category::Processing, "true-peak-track"),
        (Category::Equaliser, "equaliser-track"),
        (Category::Playback, "resume-the-queue-track"),
        (Category::Library, "choose-vault-folder"),
        (Category::Filters, "music-extension-aac"),
        (Category::Online, "reference-lookups-track"),
        (Category::Recognition, "studying-tracks-track"),
        (Category::Accounts, "subsonic-server"),
        (Category::Sync, "sync-on-track"),
        (Category::Desktop, "notify-on-a-track-change-track"),
        (Category::Appearance, "text-size-0"),
        (Category::Window, "wheel-the-volume-track"),
        (Category::About, "check-for-updates-track"),
    ];

    let mut pane = Pane::open(cx);

    for (category, control) in DRAWN {
        pane.category(category);

        let opened = pane
            .driven
            .read(|root, cx| root.settings_pane.read(cx).shown.category);

        assert_eq!(opened, category);

        pane.reach(control);
    }

    assert_eq!(
        DRAWN.map(|(category, _)| category),
        Category::ALL,
        "a category was added that no page here is opened onto"
    );
}

#[gpui::test]
fn every_page_opens_in_its_own_category_and_leaving_it_returns_to_the_category(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    for page in Page::ALL {
        let root = pane.driven.root.clone();

        pane.driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.open_the_settings_page(page, cx)));
        pane.driven.settle();

        let (category, shown) = pane.driven.read(|root, cx| {
            (
                root.settings_pane.read(cx).shown.category,
                root.settings_pane.read(cx).shown.page,
            )
        });

        assert_eq!((category, shown), (page.category(), Some(page)));

        let left = pane
            .driven
            .cx
            .update(|_, cx| root.update(cx, |root, cx| root.leave_the_settings_page(cx)));

        assert!(left);
        assert_eq!(
            pane.driven
                .read(|root, cx| root.settings_pane.read(cx).shown.page),
            None
        );
    }
}

#[gpui::test]
fn opening_a_category_remembers_it_unless_it_is_the_one_the_window_opens_on(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.remembering_the_category();

    pane.forgetting_what_was_written();
    pane.category(Category::Output);
    pane.category(Category::Online);

    let written = pane.written_after(1);

    assert_eq!(
        written,
        [stored(Setting::LastSettingsCategory(Category::Online))]
    );
}

#[gpui::test]
fn no_longer_remembering_the_category_forgets_the_one_kept(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.remembering_the_category();
    pane.category(Category::Online);
    pane.category(Category::Window);
    pane.written_through(&stored(Setting::LastSettingsCategory(Category::Window)));

    let written = pane.pressing("remember-the-settings-category-track", 2);

    assert_eq!(
        written,
        [
            stored(Setting::Switched(Switch::RememberSettingsCategory, false)),
            SettingChange::Forget(ConfigKey::LastSettingsCategory),
        ]
    );
}

#[gpui::test]
fn the_output_page_writes_a_switch_it_flips(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Output);

    let raised = pane
        .driven
        .read(|root, cx| root.player.read(cx).output_settings().dsd_like_pcm);

    let written = pane.pressing("dsd-like-pcm-track", 1);

    assert_eq!(written, [stored(Setting::DsdLikePcm(!raised))]);
}

#[gpui::test]
fn the_processing_page_writes_a_switch_it_flips(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Processing);

    let guarded = pane
        .driven
        .read(|root, cx| root.player.read(cx).output_settings().true_peak);

    let written = pane.pressing("true-peak-track", 1);

    assert_eq!(written, [stored(Setting::TruePeak(!guarded))]);
}

#[gpui::test]
fn the_equaliser_page_writes_the_switch_it_flips(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Equaliser);

    let on = pane
        .driven
        .read(|root, cx| root.equaliser.read(cx).bindings().enabled);

    let written = pane.pressing("equaliser-track", 1);

    assert_eq!(written, [stored(Setting::Switched(Switch::Equaliser, !on))]);
}

#[gpui::test]
fn the_playback_page_writes_the_resume_switch_and_the_shuffle_style(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Playback);

    let resumes = pane.driven.read(|root, cx| root.library.read(cx).resumes());

    let written = pane.pressing("resume-the-queue-track", 1);

    assert_eq!(
        written,
        [stored(Setting::Switched(Switch::Resume, !resumes))]
    );

    let written = pane.pressing("shuffle-style-0", 1);

    assert!(matches!(
        written.as_slice(),
        [SettingChange::Store(Setting::ShuffleStyle(_))]
    ));
}

#[gpui::test]
fn the_storage_page_writes_the_highest_quality_a_re_compression_keeps(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.page(Page::Storage);

    let written = pane.pressing("recompress-to-3", 1);

    assert_eq!(written, [stored(Setting::RecompressTo(Ceiling::Cd))]);
    assert_eq!(pane.app(|app| app.recompress_to), Ceiling::Cd);

    let written = pane.pressing("recompress-to-0", 1);

    assert_eq!(written, [stored(Setting::RecompressTo(Ceiling::Kept))]);
}

#[gpui::test]
fn the_library_page_writes_the_vault_a_folder_is_made_into(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Library);

    let folder = Folder::new();
    let named = folder.path().to_path_buf();

    pane.forgetting_what_was_written();

    let root = pane.driven.root.clone();

    pane.driven.cx.update(|_, cx| {
        root.update(cx, |root, cx| {
            root.name_the_vault(Looked::at(named.clone()), cx)
        });
    });

    let written = pane.written_after(1);

    assert_eq!(written, [stored(Setting::Vault(named.clone()))]);
    assert_eq!(
        pane.driven
            .read(|root, cx| root.settings_pane.read(cx).shown.vault_named.clone()),
        Some(named)
    );
}

#[gpui::test]
fn the_library_page_refuses_a_vault_inside_a_folder_the_library_scans(cx: &mut TestAppContext) {
    let music = Folder::new();
    let inside = music.path().join("vault");

    std::fs::create_dir_all(&inside).expect("a folder inside");

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &music);

    let mut pane = Pane::over(cx, library);

    pane.category(Category::Library);
    pane.forgetting_what_was_written();

    let root = pane.driven.root.clone();

    pane.driven.cx.update(|_, cx| {
        root.update(cx, |root, cx| {
            root.name_the_vault(Looked::at(inside.clone()), cx)
        });
    });
    pane.driven.settle();

    assert_eq!(*pane.written.lock(), Vec::new());
    assert_eq!(
        pane.driven
            .read(|root, cx| root.settings_pane.read(cx).shown.vault_named.clone()),
        None
    );
}

#[gpui::test]
fn the_filters_page_writes_the_extensions_left_after_one_is_dropped(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Filters);

    let written = pane.pressing("music-extension-aac", 1);

    let [SettingChange::Store(Setting::MusicExtensions(left))] = written.as_slice() else {
        panic!("one set of extensions was awaited, not {written:?}");
    };

    assert!(left.selected().all(|extension| extension != "aac"));
    assert_ne!(*left, MusicExtensions::default());
}

#[gpui::test]
fn the_online_page_writes_the_network_switch(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Online);

    let on = pane.app(|app| app.online.enabled);

    let written = pane.pressing("reference-lookups-track", 1);

    assert_eq!(written, [stored(Setting::Switched(Switch::Online, !on))]);
}

#[gpui::test]
fn the_recognition_page_writes_the_study_switch(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Recognition);

    let studies = pane.driven.read(|root, cx| root.library.read(cx).studies());

    let written = pane.pressing("studying-tracks-track", 1);

    assert_eq!(
        written,
        [stored(Setting::Switched(Switch::Study, !studies))]
    );
}

#[gpui::test]
fn the_accounts_page_writes_a_user_typed_and_refuses_a_server_that_is_not_one(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Accounts);

    let written = pane.typing_into(
        |root, cx| root.settings_fields.read(cx).subsonic[1].clone(),
        "alice",
        1,
    );

    assert_eq!(written, [stored(Setting::SubsonicUser("alice".to_owned()))]);

    pane.forgetting_what_was_written();
    pane.driven
        .focus_on(|root, cx| root.settings_fields.read(cx).subsonic[0].clone());
    pane.driven.cx.simulate_input("nonsense");
    pane.driven.cx.simulate_keystrokes("enter");
    pane.driven.settle();

    assert_eq!(*pane.written.lock(), Vec::new());
}

#[gpui::test]
fn the_sync_page_writes_the_switch_it_flips(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Sync);

    let on = pane.app(|app| app.synchronised.enabled);

    let written = pane.pressing("sync-on-track", 1);

    assert_eq!(written, [stored(Setting::Switched(Switch::Sync, !on))]);
}

#[gpui::test]
fn the_desktop_page_writes_the_notification_switch(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Desktop);

    let tells = pane.app(|app| app.notify.load(Ordering::Acquire));

    let written = pane.pressing("notify-on-a-track-change-track", 1);

    assert_eq!(written, [stored(Setting::Switched(Switch::Notify, !tells))]);
}

#[gpui::test]
fn the_appearance_page_writes_the_text_size_chosen_and_stops_following_the_desktop(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.driven.wearing_alone();
    pane.category(Category::Appearance);

    let written = pane.pressing("text-size-0", 2);

    assert!(matches!(
        written.as_slice(),
        [
            SettingChange::Store(Setting::TextSize(_)),
            SettingChange::Store(Setting::FollowDesktopTextSize(false)),
        ]
    ));
}

#[gpui::test]
fn the_window_page_writes_the_button_switch(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Window);

    if !Group::WindowButtons.is_offered() {
        pane.not_drawn("show-the-minimise-button-track");
        return;
    }

    let shown = pane.app(|app| app.window_buttons.minimise);

    let written = pane.pressing("show-the-minimise-button-track", 1);

    assert_eq!(written, [stored(Setting::MinimiseButton(!shown))]);
}

#[gpui::test]
fn the_about_page_writes_the_update_switch(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::About);

    let checks = pane.app(|app| app.check_for_updates);

    let written = pane.pressing("check-for-updates-track", 1);

    assert_eq!(
        written,
        [stored(Setting::Switched(Switch::CheckForUpdates, !checks))]
    );
}

#[gpui::test]
fn a_group_moved_off_its_default_offers_to_be_put_back_and_writes_the_default_when_asked(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Online);

    if !pane.app(|app| app.online.enabled) {
        pane.pressing("reference-lookups-track", 1);
    }

    pane.pressing("reference-lookups-track", 1);

    let written = pane.pressing(leaked(format!("revert-{}", Group::Lookups.title())), 1);

    assert!(written.contains(&stored(Setting::Switched(
        Switch::Online,
        Switch::Online.on_unless_said()
    ))));
}

#[gpui::test]
fn the_service_whose_algorithm_picks_the_suggestions_is_chosen_beside_explore_and_put_back(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);
    let chosen = |pane: &mut Pane| pane.app(|app| app.online.suggestion_algorithm);

    pane.category(Category::Online);

    let built = chosen(&mut pane);
    let written = pane.pressing("suggested-by-1", 1);
    let taken = chosen(&mut pane);
    let pressed_again = pane.pressing("suggested-by-1", 0);
    let reverted = pane.pressing(leaked(format!("revert-{}", Group::Lookups.title())), 1);

    assert_eq!(built, SuggestionAlgorithm::Resonate);
    assert_eq!(
        written,
        [stored(Setting::SuggestionAlgorithm(
            SuggestionAlgorithm::Tidal
        ))]
    );
    assert_eq!(taken, SuggestionAlgorithm::Tidal);
    assert!(pressed_again.is_empty());
    assert!(reverted.contains(&stored(Setting::SuggestionAlgorithm(
        SuggestionAlgorithm::Resonate
    ))));
    assert_eq!(chosen(&mut pane), SuggestionAlgorithm::Resonate);
}

#[gpui::test]
fn resetting_a_category_puts_each_of_its_groups_back(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Online);

    if !pane.app(|app| app.online.enabled) {
        pane.pressing("reference-lookups-track", 1);
    }

    pane.pressing("reference-lookups-track", 1);

    let written = pane.pressing("reset-the-category", 1);

    assert!(written.contains(&stored(Setting::Switched(
        Switch::Online,
        Switch::Online.on_unless_said()
    ))));
}

#[gpui::test]
fn leaving_the_category_lowers_a_press_armed_in_it(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::About);
    pane.reach("reset-everything");
    pane.driven.click("reset-everything");

    assert!(
        pane.driven
            .read(|root, cx| root.is_armed(&Armed::ResetEverything, cx))
    );

    pane.category(Category::Online);

    assert!(
        !pane
            .driven
            .read(|root, cx| root.is_armed(&Armed::ResetEverything, cx))
    );
}

#[gpui::test]
fn the_place_shown_is_kept_while_another_pane_is_shown_and_drawn_again_on_return(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.page(Page::RoomCorrection);

    pane.driven.click("tab-albums");
    pane.driven.click("tab-settings");

    assert_eq!(
        pane.place(),
        (Category::Equaliser, Some(Page::RoomCorrection))
    );

    pane.driven.bounds_of("settings-way-back");

    pane.driven.click("settings-way-back");
    pane.driven.click("tab-albums");
    pane.driven.click("tab-settings");

    assert_eq!(pane.place(), (Category::Equaliser, None));

    pane.reach("equaliser-track");
}

#[gpui::test]
fn reset_everything_asks_again_then_puts_every_group_back_and_says_so_until_pressed_anew(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.category(Category::About);

    pane.reach("reset-everything");
    pane.driven.click("reset-everything");

    assert!(pane.armed(&Armed::ResetEverything));
    assert!(!pane.reset_everything_landed());

    let written = pane.pressing("reset-everything", 1);

    assert!(!pane.armed(&Armed::ResetEverything));
    assert!(pane.reset_everything_landed());
    assert!(!written.is_empty());

    pane.driven.click("reset-everything");

    assert!(pane.armed(&Armed::ResetEverything));
    assert!(!pane.reset_everything_landed());

    pane.category(Category::Online);
    pane.category(Category::About);

    assert!(!pane.armed(&Armed::ResetEverything));
    assert!(!pane.reset_everything_landed());
}

fn keys_written(written: &[SettingChange]) -> Vec<(KeyAction, Option<Vec<String>>)> {
    written
        .iter()
        .filter_map(|change| match change {
            SettingChange::Store(Setting::KeysFor { action, chords }) => Some((
                *action,
                chords.as_ref().map(|chords| {
                    chords
                        .iter()
                        .map(|chord| chord.as_str().to_owned())
                        .collect()
                }),
            )),
            _ => None,
        })
        .collect()
}

impl Pane {
    fn system(&mut self) -> OperatingSystem {
        self.driven.read(|_, cx| cx.platform_info().os)
    }

    fn listening(&mut self) -> bool {
        self.driven
            .read(|root, cx| root.settings_pane.read(cx).shown.capturing.is_some())
    }

    fn first_key_of(&mut self, action: &dyn Action) -> Option<String> {
        let system = self.system();

        self.driven.read(|_, cx| {
            cx.key_bindings()
                .borrow()
                .bindings_for_action(action)
                .next()
                .map(|binding| keymap::spelt(binding, system))
        })
    }

    fn listed_under(&mut self, held: Where, what: &str) -> Vec<String> {
        let system = self.system();

        self.driven.read(|_, cx| {
            shortcuts::in_force(&cx.key_bindings().borrow(), system)
                .into_iter()
                .filter(|group| group.held == held)
                .flat_map(|group| group.rows)
                .filter(|row| row.what == what)
                .flat_map(|row| row.keys)
                .collect()
        })
    }

    fn pressing_a_key(&mut self, control: &'static str, keys: &str) {
        self.reach(control);
        self.forgetting_what_was_written();
        self.driven.click(control);

        assert!(self.listening(), "{control} did not listen for a key");

        self.driven.cx.simulate_keystrokes(keys);
        self.driven.settle();
    }
}

fn as_this_system_spells(keys: &str, system: OperatingSystem) -> String {
    Keystroke::parse_with_os(keys, system)
        .expect("a keystroke")
        .unparse(system)
}

#[gpui::test]
fn a_key_pressed_into_the_capture_is_bound_at_once_written_and_followed_by_the_menu_and_the_list(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.page(Page::Keys);

    let system = pane.system();
    let pressed = as_this_system_spells("ctrl-alt-n", system);

    pane.pressing_a_key("key-next-0", "ctrl-alt-n");

    let written = keys_written(&pane.written_after(1));
    let kept = pane.app(|app| app.keys.clone());

    assert!(!pane.listening());
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].0, KeyAction::Next);
    assert_eq!(
        written[0].1.as_ref().and_then(|chords| chords.first()),
        Some(
            &keymap::written(
                &Keystroke::parse_with_os("ctrl-alt-n", system).expect("a keystroke"),
                system
            )
            .as_str()
            .to_owned()
        )
    );
    assert!(kept.rebinds(KeyAction::Next));
    assert_eq!(pane.first_key_of(&Next).as_deref(), Some(pressed.as_str()));
    assert!(
        pane.listed_under(Where::AwayFromAField, words::shortcuts::next())
            .contains(&keys::named_on(&pressed, system))
    );
    assert!(
        pane.driven
            .read(|_, cx| cx.get_menus().is_some_and(|menus| !menus.is_empty()))
    );
}

#[gpui::test]
fn a_key_added_to_a_command_of_the_palette_fires_it_from_then_on(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.page(Page::Keys);

    let system = pane.system();
    let pressed = as_this_system_spells("ctrl-alt-a", system);

    pane.pressing_a_key("key-show-albums-add", "ctrl-alt-a");

    let written = keys_written(&pane.written_after(1));

    assert_eq!(written.len(), 1);
    assert_eq!(written[0].0, KeyAction::ShowAlbums);
    assert_eq!(
        keymap::shown(KeyAction::ShowAlbums),
        Some(keys::named_on(&pressed, system).as_str())
    );

    pane.driven.cx.simulate_keystrokes("ctrl-alt-a");
    pane.driven.settle();

    assert_eq!(
        pane.driven.read(|root, cx| root.in_front(cx)),
        crate::Pane::Albums
    );
}

#[gpui::test]
fn the_keys_page_opens_the_list_of_every_key_and_escape_puts_it_away(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.page(Page::Keys);
    pane.reach("keys-show-every-key");
    pane.driven.click("keys-show-every-key");
    pane.driven.settle();

    assert!(
        pane.driven
            .read(|root, cx| root.sheets.read(cx).shortcuts_open())
    );

    pane.driven.cx.simulate_keystrokes("escape");
    pane.driven.settle();

    assert!(
        pane.driven
            .read(|root, cx| !root.sheets.read(cx).shortcuts_open())
    );
}

#[gpui::test]
fn a_key_another_action_answers_to_is_refused_by_name_and_nothing_is_bound(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.page(Page::Keys);
    pane.pressing_a_key("key-scan-add", "secondary-u");
    pane.driven
        .until(|_, cx| crate::toast::showing_text(cx).is_some());

    let said = pane
        .driven
        .read(|_, cx| crate::toast::showing_text(cx))
        .unwrap_or_default();

    assert!(
        said.contains(words::shortcuts::scan_the_library()),
        "{said}"
    );
    assert!(said.contains(words::shortcuts::queue()), "{said}");
    assert!(keys_written(&pane.written.lock()).is_empty());
    assert!(pane.app(|app| app.keys.is_empty()));
    assert_eq!(pane.first_key_of(&ScanTheLibrary), None);
}

#[gpui::test]
fn escape_stops_listening_and_binds_nothing(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.page(Page::Keys);
    pane.pressing_a_key("key-scan-add", "escape");

    assert!(!pane.listening());
    assert!(keys_written(&pane.written.lock()).is_empty());
    assert_eq!(pane.first_key_of(&ScanTheLibrary), None);
    assert_eq!(
        pane.driven
            .read(|root, cx| (root.settings_pane.read(cx).shown.page, root.in_front(cx))),
        (Some(Page::Keys), crate::Pane::Settings)
    );
}

#[gpui::test]
fn a_key_taken_away_writes_what_is_left_and_putting_it_back_clears_the_entry(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.page(Page::Keys);

    let taken = keys_written(&pane.pressing("key-mute-0-away", 1));

    assert_eq!(taken, [(KeyAction::Mute, Some(Vec::new()))]);
    assert_eq!(pane.first_key_of(&ToggleMute), None);

    let put_back = keys_written(&pane.pressing("key-mute-built", 1));

    assert_eq!(put_back, [(KeyAction::Mute, None)]);
    assert!(pane.first_key_of(&ToggleMute).is_some());
    assert!(pane.app(|app| app.keys.is_empty()));
}

#[gpui::test]
fn a_provider_pressed_opens_its_choice_and_the_one_taken_is_written(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);
    let stream_only = resonate_providers::Roles {
        stream: true,
        download: false,
    };

    pane.category(Category::Accounts);

    for service in ServiceKind::ALL {
        pane.reach(leaked(format!("provider-{}", service.scheme())));
    }

    pane.not_drawn("provider-tidal-stream-only");
    pane.reach("provider-tidal");
    pane.driven.click("provider-tidal");

    let written = pane.pressing("provider-tidal-stream-only", 1);

    assert_eq!(
        written,
        [stored(Setting::Roles {
            scheme: "tidal".to_owned(),
            roles: stream_only,
        })]
    );
    assert_eq!(
        pane.app(|app| app.online.backends.chosen("tidal")),
        stream_only
    );
    assert_eq!(
        pane.app(|app| app.online.backends.chosen("jellyfin")),
        resonate_providers::Roles::BOTH
    );
}

#[gpui::test]
fn a_provider_dragged_onto_another_takes_its_place_in_the_order(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);
    let raised = ServiceOrder::default().moved(ServiceKind::Tidal, 0);

    pane.category(Category::Accounts);
    pane.reach("provider-tidal");
    pane.forgetting_what_was_written();

    let from = pane.driven.centre_of("provider-tidal");
    let onto = pane.driven.centre_of("provider-resonate");

    pane.driven.drag(from, onto);

    let written = pane.written_after(1);

    assert_eq!(written, [stored(Setting::ProviderOrder(raised.clone()))]);
    assert_eq!(pane.app(|app| app.online.provider_order.clone()), raised);
    assert!(
        pane.driven.centre_of("provider-tidal").y < pane.driven.centre_of("provider-resonate").y
    );
    assert_eq!(
        pane.driven
            .read(|root, cx| root.settings_pane.read(cx).shown.provider_opened),
        None
    );
}

#[gpui::test]
fn a_provider_is_moved_a_place_at_a_time_by_its_buttons(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);
    let built = ServiceOrder::default();

    pane.category(Category::Accounts);
    pane.reach("provider-subsonic");
    pane.driven.click("provider-subsonic");

    let raised = pane.pressing("provider-subsonic-up", 1);

    assert_eq!(
        raised,
        [stored(Setting::ProviderOrder(
            built.moved(ServiceKind::Subsonic, 0)
        ))]
    );

    let lowered = pane.pressing("provider-subsonic-down", 1);

    assert_eq!(lowered, [stored(Setting::ProviderOrder(built))]);
}

#[gpui::test]
fn putting_the_providers_back_restores_their_order_and_turns_every_role_on(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Accounts);
    pane.reach("provider-jellyfin");
    pane.driven.click("provider-jellyfin");
    pane.pressing("provider-jellyfin-off", 1);
    pane.pressing("provider-jellyfin-down", 1);
    pane.forgetting_what_was_written();

    let root = pane.driven.root.clone();

    pane.driven.cx.update(|_, cx| {
        root.update(cx, |root, cx| root.put_back(Group::Providers, cx));
    });

    assert_eq!(
        pane.written_after(2),
        [
            SettingChange::Forget(ConfigKey::ProviderOrder),
            SettingChange::Forget(ConfigKey::Backends),
        ]
    );
    assert_eq!(
        pane.app(|app| app.online.backends.chosen("jellyfin")),
        resonate_providers::Roles::BOTH
    );
    assert_eq!(
        pane.app(|app| app.online.provider_order.clone()),
        ServiceOrder::default()
    );
}

#[gpui::test]
fn the_providers_are_found_by_search(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.driven
        .focus_on(|root, cx| root.settings_fields.read(cx).finding.clone());
    pane.driven.cx.simulate_input("priority");
    pane.driven.settle();

    pane.reach("provider-tidal");
}

const TIDAL: SearchSource = SearchSource::Service(ServiceKind::Tidal);

#[gpui::test]
fn a_search_source_dragged_to_the_top_leads_and_dropped_below_is_asked_no_more(
    cx: &mut TestAppContext,
) {
    let mut pane = Pane::open(cx);
    let led = SearchOrder::of([TIDAL, SearchSource::MusicBrainz]);

    pane.category(Category::Accounts);
    pane.reach("search-source-ytmusic");
    pane.reach("search-source-tidal");
    pane.forgetting_what_was_written();

    let from = pane.driven.centre_of("search-source-tidal");
    let onto = pane.driven.centre_of("search-source-musicbrainz");

    pane.driven.drag(from, onto);

    assert_eq!(
        pane.written_after(1),
        [stored(Setting::SearchOrder(led.clone()))]
    );
    assert_eq!(pane.app(|app| app.online.search_order.clone()), led);

    pane.forgetting_what_was_written();

    let from = pane.driven.centre_of("search-source-musicbrainz");
    let onto = pane.driven.centre_of("search-source-subsonic");

    pane.driven.drag(from, onto);

    assert_eq!(
        pane.written_after(1),
        [stored(Setting::SearchOrder(SearchOrder::of([TIDAL])))]
    );
}

#[gpui::test]
fn a_search_source_pressed_is_made_the_primary_a_fallback_or_turned_off(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Accounts);
    pane.reach("search-source-tidal");
    pane.driven.click("search-source-tidal");

    let behind = pane.pressing("search-source-tidal-fallback", 1);

    assert_eq!(
        behind,
        [stored(Setting::SearchOrder(SearchOrder::of([
            SearchSource::MusicBrainz,
            TIDAL
        ])))]
    );

    let raised = pane.pressing("search-source-tidal-up", 1);
    let led = SearchOrder::of([TIDAL, SearchSource::MusicBrainz]);

    assert_eq!(raised, [stored(Setting::SearchOrder(led))]);

    let off = pane.pressing("search-source-tidal-off", 1);

    assert_eq!(off, [stored(Setting::SearchOrder(SearchOrder::default()))]);
}

#[gpui::test]
fn putting_the_search_back_asks_musicbrainz_alone(cx: &mut TestAppContext) {
    let mut pane = Pane::open(cx);

    pane.category(Category::Accounts);
    pane.reach("search-source-tidal");
    pane.driven.click("search-source-tidal");
    pane.pressing("search-source-tidal-first", 1);
    pane.forgetting_what_was_written();

    let root = pane.driven.root.clone();

    pane.driven.cx.update(|_, cx| {
        root.update(cx, |root, cx| root.put_back(Group::Searching, cx));
    });

    assert_eq!(
        pane.written_after(1),
        [SettingChange::Forget(ConfigKey::SearchOrder)]
    );
    assert_eq!(
        pane.app(|app| app.online.search_order.clone()),
        SearchOrder::default()
    );
}
