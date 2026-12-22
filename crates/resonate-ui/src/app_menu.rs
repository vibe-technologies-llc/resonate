use gpui::{App, Menu, MenuItem, OsAction, SystemMenuType};

use crate::{
    app::{
        About, CloseTheWindow, CycleRepeat, FocusFilter, FocusSearch, Hide, HideOthers, Listen,
        Minimise, Next, OpenCommandPalette, Previous, Quit, ShowAll, ShowShortcuts, ShowTheWelcome,
        Stop, ToggleFullScreen, ToggleListeningView, ToggleMute, TogglePlayPause, ToggleQueue,
        ToggleShuffle, VolumeDown, VolumeUp, WINDOW_TITLE, Zoom,
    },
    views::field::{CopySelection, CutSelection, PasteClipboard, Redo, SelectEverything, Undo},
    words,
};

pub(crate) fn lay_out(cx: &mut App) {
    #[cfg(target_os = "macos")]
    hide_and_show_on_request(cx);

    say_the_menus(cx);
}

#[cfg(target_os = "macos")]
fn hide_and_show_on_request(cx: &mut App) {
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
}

pub(crate) fn say_the_menus(cx: &mut App) {
    cx.set_menus(menus());
}

fn menus() -> Vec<Menu> {
    vec![
        the_apps_own(),
        editing(),
        playback(),
        viewing(),
        the_windows(),
    ]
}

fn the_apps_own() -> Menu {
    Menu::new(WINDOW_TITLE).items([
        MenuItem::action(words::app_menu::about(), About),
        MenuItem::action(words::app_menu::welcome_tour(), ShowTheWelcome),
        MenuItem::separator(),
        MenuItem::action(words::app_menu::settings(), FocusFilter),
        MenuItem::separator(),
        MenuItem::os_submenu(words::app_menu::services(), SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action(words::app_menu::hide(), Hide),
        MenuItem::action(words::app_menu::hide_others(), HideOthers),
        MenuItem::action(words::app_menu::show_all(), ShowAll),
        MenuItem::separator(),
        MenuItem::action(words::app_menu::quit(), Quit),
    ])
}

fn editing() -> Menu {
    Menu::new(words::app_menu::edit()).items([
        MenuItem::os_action(words::app_menu::undo(), Undo, OsAction::Undo),
        MenuItem::os_action(words::app_menu::redo(), Redo, OsAction::Redo),
        MenuItem::separator(),
        MenuItem::os_action(words::app_menu::cut(), CutSelection, OsAction::Cut),
        MenuItem::os_action(words::app_menu::copy(), CopySelection, OsAction::Copy),
        MenuItem::os_action(words::app_menu::paste(), PasteClipboard, OsAction::Paste),
        MenuItem::os_action(
            words::app_menu::select_all(),
            SelectEverything,
            OsAction::SelectAll,
        ),
    ])
}

fn playback() -> Menu {
    Menu::new(words::app_menu::playback()).items([
        MenuItem::action(words::app_menu::play_or_pause(), TogglePlayPause),
        MenuItem::action(words::app_menu::stop(), Stop),
        MenuItem::separator(),
        MenuItem::action(words::app_menu::next(), Next),
        MenuItem::action(words::app_menu::previous(), Previous),
        MenuItem::separator(),
        MenuItem::action(words::app_menu::shuffle(), ToggleShuffle),
        MenuItem::action(words::app_menu::repeat(), CycleRepeat),
        MenuItem::separator(),
        MenuItem::action(words::app_menu::louder(), VolumeUp),
        MenuItem::action(words::app_menu::quieter(), VolumeDown),
        MenuItem::action(words::app_menu::mute(), ToggleMute),
    ])
}

fn viewing() -> Menu {
    Menu::new(words::app_menu::view()).items([
        MenuItem::action(words::app_menu::command_palette(), OpenCommandPalette),
        MenuItem::separator(),
        MenuItem::action(words::app_menu::queue(), ToggleQueue),
        MenuItem::action(words::app_menu::search(), FocusSearch),
        MenuItem::action(words::app_menu::listen(), Listen),
        MenuItem::separator(),
        MenuItem::action(words::app_menu::listening_view(), ToggleListeningView),
        MenuItem::action(words::app_menu::full_screen(), ToggleFullScreen),
        MenuItem::separator(),
        MenuItem::action(words::shortcuts::heading(), ShowShortcuts),
    ])
}

fn the_windows() -> Menu {
    Menu::new(words::app_menu::window()).items([
        MenuItem::action(words::app_menu::minimise(), Minimise),
        MenuItem::action(words::app_menu::zoom(), Zoom),
        MenuItem::separator(),
        MenuItem::action(words::app_menu::close(), CloseTheWindow),
    ])
}

#[cfg(test)]
mod tests {
    use gpui::{Action, KeyContext, Keymap, MenuItem, OperatingSystem};

    use super::menus;
    use crate::{
        app::{self, Next, ShowShortcuts, TogglePlayPause, WINDOW_CONTEXT},
        keymap::{self, KeyAction, Rebinding},
        words,
    };

    const THE_NAME_GPUI_LISTS_THE_WINDOWS_UNDER: &str = "Window";

    fn asked_of_the_window() -> Vec<Box<dyn Action>> {
        menus()
            .into_iter()
            .flat_map(|menu| menu.items)
            .filter_map(|item| match item {
                MenuItem::Action { action, .. } => Some(action),
                MenuItem::Separator | MenuItem::Submenu(_) | MenuItem::SystemMenu(_) => None,
            })
            .collect()
    }

    #[test]
    fn the_menu_a_mac_lists_its_windows_under_is_named_as_gpui_looks_for_it() {
        assert!(
            menus()
                .iter()
                .any(|menu| menu.name == THE_NAME_GPUI_LISTS_THE_WINDOWS_UNDER)
        );
    }

    #[test]
    fn no_item_of_the_menu_is_asked_twice() {
        let asked: Vec<&'static str> = asked_of_the_window()
            .iter()
            .map(|action| action.name())
            .collect();

        for (place, name) in asked.iter().enumerate() {
            assert!(
                !asked[..place].contains(name),
                "{name} stands in the menu twice"
            );
        }
    }

    #[test]
    fn every_item_of_the_playback_and_edit_menus_shows_a_key_on_a_mac() {
        let keymap = Keymap::new(app::bindings(OperatingSystem::Mac));

        for menu in menus().into_iter().filter(|menu| {
            menu.name == words::app_menu::playback() || menu.name == words::app_menu::edit()
        }) {
            for item in menu.items {
                if let MenuItem::Action { action, .. } = item {
                    assert!(
                        keymap.bindings_for_action(action.as_ref()).next().is_some(),
                        "{} stands in the menu with no key beside it",
                        action.name()
                    );
                }
            }
        }
    }

    #[test]
    fn a_key_the_menu_shows_beside_an_item_is_never_one_a_listener_types() {
        let keymap = Keymap::new(app::bindings(OperatingSystem::Mac));

        for action in asked_of_the_window() {
            for binding in keymap.bindings_for_action(action.as_ref()) {
                assert!(
                    binding.keystrokes().iter().all(|stroke| {
                        stroke.modifiers().platform || stroke.modifiers().control
                    }),
                    "{} is bound to a bare key, which the menu would take from a field being \
                     typed into",
                    action.name()
                );
            }
        }
    }

    fn rebound_on_a_mac(said: &[(&str, &[&str])]) -> Keymap {
        let mut rebinding = Rebinding::default();

        for (action, chords) in said {
            rebinding
                .bind(action, chords)
                .unwrap_or_else(|error| panic!("{action} would not bind: {error}"));
        }

        let merged = keymap::Keymap::merged(OperatingSystem::Mac, &rebinding)
            .unwrap_or_else(|error| panic!("the keys would not merge: {error}"));

        Keymap::new(merged.bindings())
    }

    fn shown_beside(keymap: &Keymap, action: &dyn Action) -> Option<String> {
        let window = [KeyContext::parse(WINDOW_CONTEXT).expect("the window names itself")];
        let mut bound = keymap.bindings_for_action(action).peekable();

        let first = bound.peek().copied();

        bound
            .find(|binding| {
                binding
                    .predicate()
                    .is_none_or(|predicate| predicate.depth_of(&window).is_some())
            })
            .or(first)
            .map(|binding| keymap::spelt(binding, OperatingSystem::Mac))
    }

    #[test]
    fn a_key_rebound_is_the_one_the_menu_shows_beside_its_item() {
        let as_built = Keymap::new(app::bindings(OperatingSystem::Mac));
        let rebound = rebound_on_a_mac(&[("play-pause", &["secondary-j"]), ("next", &["ctrl-n"])]);

        assert_eq!(
            shown_beside(&as_built, &TogglePlayPause).as_deref(),
            Some("cmd-enter")
        );
        assert_eq!(
            shown_beside(&rebound, &TogglePlayPause).as_deref(),
            Some("cmd-j")
        );
        assert_eq!(shown_beside(&rebound, &Next).as_deref(), Some("ctrl-n"));
        assert_eq!(
            shown_beside(
                &rebound_on_a_mac(&[("play-pause", &["none"])]),
                &TogglePlayPause
            ),
            None
        );
    }

    #[test]
    fn the_view_menu_lists_the_keys_and_shows_one_only_where_the_listener_gave_it_a_steering_key() {
        let view = menus()
            .into_iter()
            .find(|menu| menu.name == words::app_menu::view())
            .expect("a view menu");
        let asked: Vec<&'static str> = view
            .items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { action, .. } => Some(action.name()),
                MenuItem::Separator | MenuItem::Submenu(_) | MenuItem::SystemMenu(_) => None,
            })
            .collect();

        assert!(asked.contains(&ShowShortcuts.name()));

        let as_built = Keymap::new(app::bindings(OperatingSystem::Mac));
        let steering = rebound_on_a_mac(&[("shortcuts", &["secondary-/"])]);
        let bare = rebound_on_a_mac(&[("shortcuts", &["f1"])]);

        assert_eq!(shown_beside(&as_built, &ShowShortcuts), None);
        assert_eq!(
            shown_beside(&steering, &ShowShortcuts).as_deref(),
            Some("cmd-/")
        );
        assert_eq!(shown_beside(&bare, &ShowShortcuts), None);
    }

    #[test]
    fn a_key_rebound_bare_is_never_one_the_menu_takes_from_a_field() {
        let bare: Vec<String> = ('a'..='z')
            .chain('0'..='9')
            .map(String::from)
            .chain((1..=24).map(|number| format!("f{number}")))
            .collect();

        assert!(bare.len() >= KeyAction::ALL.len());

        let said: Vec<(&str, [&str; 1])> = KeyAction::ALL
            .into_iter()
            .zip(bare.iter())
            .map(|(action, chord)| (action.as_str(), [chord.as_str()]))
            .collect();
        let said: Vec<(&str, &[&str])> = said
            .iter()
            .map(|(action, chords)| (*action, &chords[..]))
            .collect();
        let keymap = rebound_on_a_mac(&said);

        for action in asked_of_the_window() {
            assert!(
                keymap.bindings_for_action(action.as_ref()).all(|binding| {
                    binding
                        .keystrokes()
                        .iter()
                        .all(|stroke| stroke.modifiers().platform || stroke.modifiers().control)
                }),
                "{} is bound to a bare key the listener chose",
                action.name()
            );
        }
    }
}
