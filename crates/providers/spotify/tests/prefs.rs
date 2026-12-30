use std::{fs, path::PathBuf, thread, time::Duration};

use resonate_spotify::soloist::{Quality, prefs_written};

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("resonate-prefs-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);

    fs::create_dir_all(&folder).expect("a scratch folder");
    folder
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(path).expect("a prefs file")
}

#[test]
fn lossless_writes_level_five_to_both_bitrate_keys_in_every_users_prefs() {
    let data = scratch("lossless");
    let users = data.join("settings/Users");

    for user in ["alice-user", "bob-user"] {
        fs::create_dir_all(users.join(user)).expect("a user folder");
        fs::write(users.join(user).join("prefs"), "app.locale=\"en\"\n").expect("a prefs file");
    }

    fs::create_dir_all(users.join("no-prefs-here")).expect("a folder without prefs");

    prefs_written(&data, Quality::Lossless, false).expect("prefs written");

    let expected = "app.locale=\"en\"\n\
                    audio.play_bitrate_enumeration=5\n\
                    audio.play_bitrate_non_metered_enumeration=5\n\
                    audio.normalize_v2=false\n";

    assert_eq!(
        read(data.join("settings/prefs")),
        expected.replace("app.locale=\"en\"\n", "")
    );
    assert_eq!(read(users.join("alice-user/prefs")), expected);
    assert_eq!(read(users.join("bob-user/prefs")), expected);
    assert!(!users.join("no-prefs-here/prefs").exists());
}

#[test]
fn spotifys_own_quality_removes_both_bitrate_keys_and_keeps_every_other_line() {
    let data = scratch("default");

    fs::create_dir_all(data.join("settings")).expect("a settings folder");
    fs::write(
        data.join("settings/prefs"),
        "app.locale=\"en\"\n\
         audio.play_bitrate_enumeration=5\n\
         ui.zoom=2\n\
         audio.play_bitrate_non_metered_enumeration=4\n\
         audio.normalize_v2=false\n",
    )
    .expect("a prefs file");

    prefs_written(&data, Quality::Spotifys, true).expect("prefs written");

    assert_eq!(
        read(data.join("settings/prefs")),
        "app.locale=\"en\"\nui.zoom=2\naudio.normalize_v2=true\n"
    );
}

#[test]
fn every_quality_names_its_level() {
    let levels = [
        (Quality::Spotifys, None),
        (Quality::Normal, Some(2)),
        (Quality::High, Some(3)),
        (Quality::VeryHigh, Some(4)),
        (Quality::Lossless, Some(5)),
    ];

    for (quality, level) in levels {
        assert_eq!(quality.level(), level);
    }
}

#[test]
fn normalisation_is_always_written() {
    let data = scratch("normalise");

    prefs_written(&data, Quality::Spotifys, true).expect("prefs written");

    assert_eq!(
        read(data.join("settings/prefs")),
        "audio.normalize_v2=true\n"
    );

    prefs_written(&data, Quality::High, false).expect("prefs written");

    assert_eq!(
        read(data.join("settings/prefs")),
        "audio.play_bitrate_enumeration=3\n\
         audio.play_bitrate_non_metered_enumeration=3\n\
         audio.normalize_v2=false\n"
    );
}

#[test]
fn unchanged_prefs_are_not_written_again() {
    let data = scratch("unchanged");

    prefs_written(&data, Quality::VeryHigh, true).expect("prefs written");

    let prefs = data.join("settings/prefs");
    let first = fs::metadata(&prefs)
        .and_then(|meta| meta.modified())
        .expect("a modified time");

    thread::sleep(Duration::from_millis(30));
    prefs_written(&data, Quality::VeryHigh, true).expect("prefs written again");

    let second = fs::metadata(&prefs)
        .and_then(|meta| meta.modified())
        .expect("a modified time");

    assert_eq!(first, second);
    assert!(!data.join("settings/prefs.staged").exists());
}
