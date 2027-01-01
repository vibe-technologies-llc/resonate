use std::sync::Arc;

use gpui::{GlobalContext as _, TestAppContext};
use resonate_library::{Library, SearchOrder, SearchSource, ServiceKind};
use resonate_words::{Language, RegionChoice};

use super::{Account, Step, Travel, WelcomeTour};
use crate::{
    AppleMusicAnswer, Online, ResonateApp, Setting, SettingChange, SignsInToAppleMusic,
    SignsInToYoutubeMusic, YoutubeMusicSignIn,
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

const YOUTUBE_JAR: &str = "/data/resonate/youtube-music-cookies.txt";

const APPLE: SearchSource = SearchSource::Service(ServiceKind::AppleMusic);

const YOUTUBE: SearchSource = SearchSource::Service(ServiceKind::YoutubeMusic);

const TALL_ENOUGH_TO_SCROLL_NOTHING: f32 = 3_000.0;

struct SignedInElsewhere;

impl SignsInToAppleMusic for SignedInElsewhere {
    fn begun(&self, _: &str, _: &str) -> AppleMusicAnswer {
        unreachable!("no Apple ID is typed here")
    }

    fn texted(&self) -> AppleMusicAnswer {
        unreachable!("no code is asked for here")
    }

    fn verified(&self, _: &str) -> AppleMusicAnswer {
        unreachable!("no code is typed here")
    }

    fn gave_up(&self) {}

    fn signed_out(&self, _: &str) -> bool {
        true
    }
}

struct SignsInAtOnce;

impl SignsInToYoutubeMusic for SignsInAtOnce {
    fn is_offered(&self) -> bool {
        true
    }

    fn sign_in(&self) -> YoutubeMusicSignIn {
        YoutubeMusicSignIn::SignedIn {
            cookies: YOUTUBE_JAR.to_owned(),
        }
    }

    fn sign_out(&self) -> bool {
        true
    }

    fn names_the_window_jar(&self, cookies: &str) -> bool {
        cookies == YOUTUBE_JAR
    }
}

fn at_the_accounts_with_apple_music_linked(cx: &mut TestAppContext) -> Driven {
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
    let mut driven = Driven::open(cx, library);

    driven.cx.update(|_, cx| {
        cx.update_global::<ResonateApp, _>(|app, _| {
            app.signs_in_to_apple_music = Some(Arc::new(SignedInElsewhere));
            app.signs_in_to_youtube_music = Some(Arc::new(SignsInAtOnce));
            app.online = Online {
                enabled: true,
                apple_music_session: "/data/resonate/apple-music-session.json".to_owned(),
                youtube_music: true,
                ..Online::default()
            };
        });
    });

    let root = driven.root.clone();

    driven.cx.update(|window, cx| {
        root.update(cx, |root, cx| {
            root.welcome(cx);
            window.focus(&root.focus, cx);
        });
    });
    driven.cx.simulate_resize(gpui::size(
        gpui::px(1_400.0),
        gpui::px(TALL_ENOUGH_TO_SCROLL_NOTHING),
    ));
    driven.settle();

    while shown(&mut driven) != Some(Step::Accounts) {
        driven.click("welcome-next");
        driven.settle();
    }
    driven
}

fn searched_in(driven: &mut Driven) -> Vec<SearchSource> {
    driven.read(|_, cx| {
        cx.global::<ResonateApp>()
            .online
            .search_order
            .sources()
            .to_vec()
    })
}

fn orders_kept(stored: &[SettingChange]) -> Vec<SearchOrder> {
    stored
        .iter()
        .filter_map(|change| match change {
            SettingChange::Store(Setting::SearchOrder(order)) => Some(order.clone()),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn the_main_service_chosen_leads_the_search_and_one_linked_after_it_falls_in_behind(
    cx: &mut TestAppContext,
) {
    let mut driven = at_the_accounts_with_apple_music_linked(cx);

    let stored = recording_what_is_stored(&mut driven);

    driven.click("welcome-main-apple-music");
    driven.settle();

    assert_eq!(searched_in(&mut driven), [APPLE, SearchSource::MusicBrainz]);

    driven.click("welcome-account-youtube-music");
    driven.settle();

    driven.click("youtube-music-sign-in");
    driven.until(|_, cx| {
        cx.global::<ResonateApp>()
            .online
            .search_order
            .sources()
            .contains(&YOUTUBE)
    });

    let behind = [APPLE, YOUTUBE, SearchSource::MusicBrainz];

    assert_eq!(searched_in(&mut driven), behind);
    assert_eq!(
        orders_kept(&stored.lock()).last(),
        Some(&SearchOrder::of(behind))
    );
}

#[gpui::test]
fn a_main_service_chosen_before_it_is_signed_in_opens_its_card_and_leads_once_it_is(
    cx: &mut TestAppContext,
) {
    let mut driven = at_the_accounts_with_apple_music_linked(cx);

    driven.click("welcome-main-youtube-music");
    driven.settle();

    let opened = driven.read(|root, cx| {
        root.sheets
            .read(cx)
            .welcome()
            .and_then(|tour| tour.read(cx).opened())
    });

    assert_eq!(opened, Some(Account::YoutubeMusic));
    assert_eq!(searched_in(&mut driven), [SearchSource::MusicBrainz]);

    driven.click("youtube-music-sign-in");
    driven.until(|_, cx| {
        cx.global::<ResonateApp>()
            .online
            .search_order
            .sources()
            .len()
            > 1
    });

    assert_eq!(
        searched_in(&mut driven),
        [YOUTUBE, APPLE, SearchSource::MusicBrainz]
    );

    driven.click("welcome-main-none");
    driven.settle();

    assert_eq!(searched_in(&mut driven), [SearchSource::MusicBrainz]);
}

#[gpui::test]
fn accounts_linked_with_no_main_service_chosen_leave_the_search_as_it_was(cx: &mut TestAppContext) {
    let mut driven = at_the_accounts_with_apple_music_linked(cx);

    driven.click("welcome-account-youtube-music");
    driven.settle();
    driven.click("youtube-music-sign-in");
    driven.until(|_, cx| cx.global::<ResonateApp>().online.youtube_music_cookies == YOUTUBE_JAR);
    driven.settle();

    assert_eq!(searched_in(&mut driven), [SearchSource::MusicBrainz]);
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
    fn the_main_services_offered_stay_within_the_column_in_every_language(cx: &mut TestAppContext) {
        const CHOICES: [&str; 3] = [
            "welcome-main-apple-music",
            "welcome-main-youtube-music",
            "welcome-main-none",
        ];

        let mut shaped = drawn::shaped_as_on_screen(cx);

        let mut driven = at_the_accounts_with_apple_music_linked(&mut shaped);

        driven.cx.update(|_, cx| cx.set_reduce_motion(true));
        driven.cx.simulate_resize(gpui::size(
            gpui::px(crate::theme::WINDOW_MIN_WIDTH),
            gpui::px(TALL_ENOUGH_TO_SCROLL_NOTHING),
        ));

        for language in Language::ALL {
            resonate_words::speak(language);
            driven.cx.update(|window, _| window.refresh());
            driven.settle();

            let column = driven.bounds_of("welcome-placed");

            for choice in CHOICES {
                let drawn = driven.bounds_of(choice);

                assert!(
                    drawn.left() >= column.left() && drawn.right() <= column.right(),
                    "{choice} leaves the column in {language:?}: {drawn:?} of {column:?}"
                );
            }
        }

        resonate_words::speak(Language::English);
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

#[gpui::test]
fn every_choice_on_the_look_step_stands_within_the_column(cx: &mut TestAppContext) {
    const ROUNDING: f32 = 0.5;

    let mut driven = opened(cx);

    driven.cx.update(|_, cx| cx.set_reduce_motion(true));
    driven.cx.simulate_keystrokes("right");
    driven.settle();

    let column = driven.bounds_of("welcome-placed");

    for (at, region) in RegionChoice::ALL.iter().enumerate() {
        let choice = driven.bounds_of(Box::leak(format!("region-{at}").into_boxed_str()));

        assert!(
            f32::from(choice.right() - column.right()) <= ROUNDING,
            "{region:?} ends at {:?}, past the column's {:?}",
            choice.right(),
            column.right()
        );
    }
}
