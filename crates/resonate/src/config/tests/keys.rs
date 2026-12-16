use super::*;

#[cfg(feature = "ui")]
fn rebound(said: &[(&str, &[&str])]) -> resonate_ui::Rebinding {
    let mut rebinding = resonate_ui::Rebinding::default();

    for (action, chords) in said {
        rebinding
            .bind(action, chords)
            .unwrap_or_else(|error| panic!("{action} would not bind: {error}"));
    }
    rebinding
}

#[cfg(feature = "ui")]
#[test]
fn a_table_of_keys_rebinds_adds_and_takes_away() {
    let config = read(
        "volume = 0.5\n\
         \n\
         [keys]\n\
         next = \"secondary-n\"\n\
         full-screen = [\"secondary-shift-f\", \"f11\"]\n\
         mute = \"none\"\n\
         queue = []\n",
    )
    .expect("the keys read");

    assert_eq!(
        config.keys,
        rebound(&[
            ("next", &["secondary-n"]),
            ("full-screen", &["secondary-shift-f", "f11"]),
            ("mute", &[]),
            ("queue", &[]),
        ])
    );
    assert_eq!(config.volume.map(Volume::get), Some(0.5));
}

#[cfg(feature = "ui")]
fn refused_as(text: &str) -> resonate_ui::Error {
    match read(text) {
        Err(Error::KeysRefused { path, source }) => {
            assert_eq!(path, Path::new("/config.toml"));
            *source
        }

        other => panic!("{text} was read as {other:?}"),
    }
}

#[cfg(feature = "ui")]
#[test]
fn an_action_no_key_can_be_bound_to_is_refused_by_its_name() {
    assert!(matches!(
        refused_as("[keys]\ndance = \"secondary-d\"\n"),
        resonate_ui::Error::KeyActionUnknown { action } if action.as_str() == "dance"
    ));
}

#[cfg(feature = "ui")]
#[test]
fn a_key_that_will_not_read_is_refused_with_its_action() {
    assert!(matches!(
        refused_as("[keys]\nnext = \"secondary-bogus\"\n"),
        resonate_ui::Error::ChordUnread {
            action: resonate_ui::KeyAction::Next,
            chord,
        } if chord.as_str() == "secondary-bogus"
    ));
}

#[cfg(feature = "ui")]
#[test]
fn two_actions_on_one_key_are_refused_naming_both() {
    assert!(matches!(
        refused_as("[keys]\nnext = \"secondary-u\"\n"),
        resonate_ui::Error::KeysCollide {
            one: resonate_ui::KeyAction::Next,
            other: resonate_ui::KeyHolder::Action(resonate_ui::KeyAction::Queue),
            ..
        }
    ));
    assert!(matches!(
        refused_as("[keys]\nnext = \"secondary-j\"\nprevious = [\"secondary-j\"]\n"),
        resonate_ui::Error::KeysCollide {
            one: resonate_ui::KeyAction::Next,
            other: resonate_ui::KeyHolder::Action(resonate_ui::KeyAction::Previous),
            ..
        } | resonate_ui::Error::KeysCollide {
            one: resonate_ui::KeyAction::Previous,
            other: resonate_ui::KeyHolder::Action(resonate_ui::KeyAction::Next),
            ..
        }
    ));
}

#[cfg(feature = "ui")]
#[test]
fn keys_refused_cost_the_table_alone_and_every_key_stays_as_built() {
    let mut refusals = Vec::new();

    let config = parse(
        Path::new("/config.toml"),
        "theme = \"midnight\"\n\n[keys]\nnext = \"secondary-u\"\n",
        |error| refusals.push(error),
    )
    .expect("the file is TOML");

    assert!(matches!(refusals[..], [Error::KeysRefused { .. }]));
    assert!(config.keys.is_empty());
    assert_eq!(config.theme, Some(Theme::Midnight));
}

#[test]
fn keys_given_as_anything_but_a_table_are_mistyped() {
    assert!(matches!(
        read("keys = \"secondary-n\""),
        Err(Error::ConfigType {
            key: ConfigKey::Keys,
            expected: ValueKind::Table,
            ..
        })
    ));
}

#[cfg(feature = "ui")]
#[test]
fn a_key_given_as_neither_a_string_nor_an_array_of_them_is_mistyped() {
    for text in [
        "[keys]\nnext = 3\n",
        "[keys]\nnext = [\"secondary-n\", 3]\n",
    ] {
        assert!(
            matches!(
                read(text),
                Err(Error::ConfigType {
                    key: ConfigKey::Keys,
                    expected: ValueKind::Text,
                    ..
                })
            ),
            "{text}"
        );
    }
}

#[test]
fn a_file_written_before_keys_were_read_loads_as_it_did() {
    let config = read(
        "theme = \"midnight\"\n\
         volume = 0.25\n\
         \n\
         [equaliser-for]\n\
         \"alsa_output.usb\" = \"Studio\"\n",
    )
    .expect("an older file reads");

    assert_eq!(config.keys, Config::default().keys);
    assert_eq!(config.theme, Some(Theme::Midnight));
    assert_eq!(config.volume.map(Volume::get), Some(0.25));
}

#[cfg(feature = "ui")]
fn keys_for(action: resonate_ui::KeyAction, chords: Option<&[&str]>) -> resonate_ui::SettingChange {
    resonate_ui::SettingChange::Store(resonate_ui::Setting::KeysFor {
        action,
        chords: chords.map(|chords| {
            chords
                .iter()
                .map(|chord| resonate_ui::ChordSpelling::from(*chord))
                .collect()
        }),
    })
}

#[cfg(feature = "ui")]
#[test]
fn the_keys_the_pane_writes_read_back_to_the_keymap_it_bound() {
    use resonate_ui::{KeyAction, Settings as _};

    let scratch = Scratch::new().seed("volume = 0.5\n\n[keys]\nqueue = \"secondary-shift-q\"\n");
    let file = crate::settings::File::at(scratch.path.clone(), Config::default());

    file.apply(&[
        keys_for(KeyAction::Next, Some(&["secondary-alt-n", "f5"])),
        keys_for(KeyAction::Mute, Some(&[])),
        keys_for(KeyAction::Scan, Some(&["secondary-alt-s"])),
        keys_for(KeyAction::ShowAlbums, Some(&["alt-1"])),
        keys_for(KeyAction::Queue, None),
    ])
    .expect("a writable config");

    let read = load(Some(&scratch.path)).expect("the keys written read");

    assert_eq!(
        read.keys,
        rebound(&[
            ("next", &["secondary-alt-n", "f5"]),
            ("mute", &[]),
            ("scan", &["secondary-alt-s"]),
            ("show-albums", &["alt-1"]),
        ])
    );
    assert_eq!(read.volume.map(Volume::get), Some(0.5));

    file.apply(&[
        keys_for(KeyAction::Next, None),
        keys_for(KeyAction::Mute, None),
        keys_for(KeyAction::Scan, None),
        keys_for(KeyAction::ShowAlbums, None),
    ])
    .expect("a writable config");

    let put_back = load(Some(&scratch.path)).expect("the keys put back read");

    assert!(put_back.keys.is_empty());
    assert!(!scratch.text().contains("[keys]"), "{}", scratch.text());
}
