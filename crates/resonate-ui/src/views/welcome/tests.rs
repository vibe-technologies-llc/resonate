use std::sync::Arc;

use gpui::TestAppContext;
use resonate_library::Library;
use resonate_words::Language;

use super::{Account, Step, Travel, WelcomeTour};
use crate::{
    Setting, SettingChange,
    app::ShowTheWelcome,
    driven::{Driven, recording_what_is_stored},
    views::{settings::Category, sheets::Sheet},
};

fn opened(cx: &mut TestAppContext) -> Driven {
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
    let mut driven = Driven::open(cx, library);

    let root = driven.root.clone();

    driven.cx.update(|window, cx| {
        root.update(cx, |root, cx| {
            root.welcome(cx);
            window.focus(&root.focus, cx);
        });
    });
    driven.settle();
    driven
}

fn shown(driven: &mut Driven) -> Option<Step> {
    driven.read(|root, cx| {
        root.sheets
            .read(cx)
            .welcome()
            .map(|tour| tour.read(cx).step())
    })
}

fn welcomed(stored: &[SettingChange]) -> Vec<bool> {
    stored
        .iter()
        .filter_map(|change| match change {
            SettingChange::Store(Setting::Welcomed(welcomed)) => Some(*welcomed),
            _ => None,
        })
        .collect()
}

#[test]
fn the_accounts_are_a_step_only_where_one_is_offered() {
    assert_eq!(
        Step::offered(false),
        [
            Step::Greeting,
            Step::Look,
            Step::Library,
            Step::Guide,
            Step::Done
        ]
    );
    assert_eq!(Step::offered(true), Step::ALL);
}

#[test]
fn a_turn_stops_at_either_end_and_says_which_way_it_went() {
    let mut tour = WelcomeTour::new(true);

    assert!(!tour.turned_by(-1));
    assert!(tour.is_first());
    assert!(tour.turned_by(1));
    assert_eq!(tour.step(), Step::Look);
    assert_eq!(tour.travel, Travel::Onward);
    assert!(tour.turned_by(10));
    assert!(tour.is_last());
    assert_eq!(tour.step(), Step::Done);
    assert!(!tour.turned_by(1));
    assert!(tour.turned_by(-1));
    assert_eq!(tour.travel, Travel::Back);
    assert_eq!(tour.step(), Step::Guide);
    assert_eq!(tour.turns(), 3);
}

#[test]
fn a_service_opened_folds_away_when_pressed_again_or_when_the_step_turns() {
    let mut tour = WelcomeTour::new(true);

    tour.open(Account::Tidal);

    assert_eq!(tour.opened(), Some(Account::Tidal));

    tour.open(Account::Spotify);

    assert_eq!(tour.opened(), Some(Account::Spotify));

    tour.open(Account::Spotify);

    assert_eq!(tour.opened(), None);

    tour.open(Account::Devices);
    tour.turned_by(1);

    assert_eq!(tour.opened(), None);
}

#[test]
fn every_step_and_service_is_named_in_every_language() {
    for language in Language::ALL {
        resonate_words::speak(language);

        for step in Step::ALL {
            assert!(!step.label().is_empty(), "{step:?} in {language:?}");
        }

        for account in Account::ALL {
            assert!(!account.name().is_empty(), "{account:?} in {language:?}");
            assert!(!account.about().is_empty(), "{account:?} in {language:?}");
        }
    }

    resonate_words::speak(Language::English);
}

#[gpui::test]
fn the_welcome_stands_in_place_of_the_window_and_the_arrows_turn_its_steps(
    cx: &mut TestAppContext,
) {
    let mut driven = opened(cx);

    assert_eq!(shown(&mut driven), Some(Step::Greeting));
    assert_eq!(
        driven.read(|root, cx| root.sheet_in_front(cx)),
        Some(Sheet::Welcome)
    );
    assert!(driven.cx.debug_bounds("welcome").is_some());
    assert!(
        driven.cx.debug_bounds("tab-settings").is_none(),
        "the sidebar is not drawn beneath the welcome"
    );

    driven.cx.simulate_keystrokes("right");
    driven.settle();

    assert_eq!(shown(&mut driven), Some(Step::Look));

    for _ in 0..2 {
        driven.cx.simulate_keystrokes("right");
        driven.settle();
    }

    assert_eq!(shown(&mut driven), Some(Step::Guide));

    driven.cx.simulate_keystrokes("left");
    driven.settle();

    assert_eq!(shown(&mut driven), Some(Step::Library));

    driven.click("welcome-back");
    driven.settle();

    assert_eq!(shown(&mut driven), Some(Step::Look));

    driven.click("welcome-next");
    driven.settle();

    assert_eq!(shown(&mut driven), Some(Step::Library));
}

#[gpui::test]
fn skipping_the_setup_records_the_listener_as_welcomed_and_lets_the_window_back(
    cx: &mut TestAppContext,
) {
    let mut driven = opened(cx);

    let stored = recording_what_is_stored(&mut driven);

    driven.click("welcome-skip");
    driven.settle();

    assert_eq!(shown(&mut driven), None);
    assert_eq!(welcomed(&stored.lock()), [true]);
    assert!(driven.cx.debug_bounds("tab-settings").is_some());
}

#[gpui::test]
fn escape_leaves_the_welcome_as_skipping_does(cx: &mut TestAppContext) {
    let mut driven = opened(cx);

    let stored = recording_what_is_stored(&mut driven);

    driven.cx.simulate_keystrokes("right");
    driven.settle();
    driven.cx.simulate_keystrokes("escape");
    driven.settle();

    assert_eq!(shown(&mut driven), None);
    assert_eq!(welcomed(&stored.lock()), [true]);
}

#[gpui::test]
fn the_last_step_starts_listening_and_records_the_welcome_once(cx: &mut TestAppContext) {
    let mut driven = opened(cx);

    let stored = recording_what_is_stored(&mut driven);

    for _ in Step::offered(false) {
        driven.click("welcome-next");
        driven.settle();
    }

    assert_eq!(shown(&mut driven), None);
    assert_eq!(welcomed(&stored.lock()), [true]);
}

#[gpui::test]
fn a_build_reaching_no_service_skips_the_accounts(cx: &mut TestAppContext) {
    let mut driven = opened(cx);

    let steps = driven.read(|root, cx| {
        root.sheets
            .read(cx)
            .welcome()
            .map(|tour| tour.read(cx).steps().to_vec())
    });

    assert_eq!(steps, Some(Step::offered(false)));
}

#[gpui::test]
fn the_welcome_opens_again_from_the_menu_and_from_the_about_settings(cx: &mut TestAppContext) {
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
    let mut driven = Driven::open(cx, library);

    driven.cx.dispatch_action(ShowTheWelcome);
    driven.settle();

    assert_eq!(shown(&mut driven), Some(Step::Greeting));

    driven.click("welcome-skip");
    driven.settle();
    driven.click("tab-settings");

    let root = driven.root.clone();

    driven.cx.update(|_, cx| {
        root.update(cx, |root, cx| {
            root.open_the_place(Category::About, None, cx)
        });
    });
    driven.settle();
    driven.click("show-the-welcome-tour");
    driven.settle();

    assert_eq!(shown(&mut driven), Some(Step::Greeting));
}

#[gpui::test]
fn a_hebrew_welcome_mirrors_its_bar(cx: &mut TestAppContext) {
    let mut driven = opened(cx);

    driven.cx.simulate_keystrokes("right");
    driven.settle();

    let english = driven.bounds_of("welcome-skip");

    resonate_words::speak(Language::Hebrew);
    driven.cx.update(|window, _| window.refresh());
    driven.settle();

    let hebrew = driven.bounds_of("welcome-skip");

    resonate_words::speak(Language::English);

    assert!(hebrew.center().x < english.center().x);
}

#[cfg(not(target_os = "macos"))]
mod drawn_text {
    use gpui::TextAlign;

    use super::{super::guide::Lesson, *};
    use crate::{
        views::kit::drawn::{self, Drawn},
        words,
    };

    fn broken_within_its_box(text: &str, align: TextAlign) -> Drawn {
        let drawn = drawn::last(text).unwrap_or_else(|| panic!("{text} was not drawn"));

        assert!(drawn.stands_as(align), "{:?}", drawn.words());
        assert!(drawn.stays_within_its_box(), "{:?}", drawn.words());
        assert!(drawn.goes_down_a_line_at_a_time(), "{:?}", drawn.words());
        assert!(
            drawn
                .lines
                .iter()
                .all(drawn::DrawnLine::reads_from_the_right),
            "{:?}",
            drawn.words()
        );
        assert!(drawn.says(text), "{:?}", drawn.words());
        drawn
    }

    #[gpui::test]
    fn a_hebrew_welcome_breaks_its_lead_and_its_guide_cards_within_their_boxes(
        cx: &mut TestAppContext,
    ) {
        const TURNS_AT_MOST: usize = 8;

        let mut shaped = drawn::shaped_as_on_screen(cx);

        resonate_words::speak(Language::Hebrew);

        let mut driven = opened(&mut shaped);

        driven.cx.update(|_, cx| cx.set_reduce_motion(true));
        driven
            .cx
            .simulate_resize(gpui::size(gpui::px(900.0), gpui::px(1_100.0)));
        driven.settle();

        let lead = broken_within_its_box(words::welcome::greeting_lead(), TextAlign::Center);

        for _ in 0..TURNS_AT_MOST {
            if shown(&mut driven) == Some(Step::Guide) {
                break;
            }

            driven.cx.simulate_keystrokes("left");
            driven.settle();
        }

        let lessons =
            Lesson::ALL.map(|lesson| broken_within_its_box(lesson.about(), TextAlign::Right));

        resonate_words::speak(Language::English);

        assert_eq!(shown(&mut driven), Some(Step::Guide));
        assert!(lead.lines.len() > 1, "{:?}", lead.words());
        assert!(
            lessons.iter().all(|lesson| lesson.lines.len() > 1),
            "{:?}",
            lessons.iter().map(Drawn::words).collect::<Vec<_>>()
        );
    }
}

fn the_column_off_the_middle(driven: &mut Driven) -> f32 {
    let column = driven.bounds_of("welcome-placed");
    let window = driven.cx.update(|window, _| window.viewport_size());

    f32::from(column.center().x - window.width / 2.0).abs()
}

#[gpui::test]
fn the_welcome_column_stands_in_the_middle_of_the_window_in_either_language(
    cx: &mut TestAppContext,
) {
    const ROUNDING: f32 = 0.5;

    let mut driven = opened(cx);

    driven.cx.update(|_, cx| cx.set_reduce_motion(true));

    let english = the_column_off_the_middle(&mut driven);

    driven.cx.simulate_keystrokes("right");
    driven.settle();

    let english_further = the_column_off_the_middle(&mut driven);

    resonate_words::speak(Language::Hebrew);
    driven.cx.update(|window, _| window.refresh());
    driven.settle();

    let hebrew_further = the_column_off_the_middle(&mut driven);

    driven.cx.simulate_keystrokes("right");
    driven.settle();

    let hebrew = the_column_off_the_middle(&mut driven);

    resonate_words::speak(Language::English);

    assert!(english <= ROUNDING, "{english}");
    assert!(english_further <= ROUNDING, "{english_further}");
    assert!(hebrew_further <= ROUNDING, "{hebrew_further}");
    assert!(hebrew <= ROUNDING, "{hebrew}");
}
