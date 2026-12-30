use std::{
    env,
    time::{SystemTime, UNIX_EPOCH},
};

use resonate_engine::{Balance, ChannelSwap, Command, Crossfeed, Quality, ReplayGainMode};
use rusqlite::{Connection, functions::FunctionFlags};

use super::*;
use crate::{
    catalog::{
        Catalog, MIGRATIONS, OUTPUT_SETUPS_KEEP_THEIR_BALANCE_SWAP_AND_POLARITY,
        OUTPUT_SETUPS_KEEP_THEIR_CHANNELS, OUTPUTS_KEEP_NAMED_SETUPS, refolding_on,
    },
    equaliser::ten_band_curve,
    playlists::tests::player,
};

const HEADPHONE_JACK: &str = "wired-headset:3";

fn speakers() -> PlaybackPreferences {
    PlaybackPreferences {
        equaliser: EqualiserCurve {
            name: "Room".into(),
            ..ten_band_curve(
                -3.0,
                vec![2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -2.0, -2.0],
            )
        },
        quality: ResamplingQuality::VeryHigh,
        crossfeed: CrossfeedLevel::Off,
        ..PlaybackPreferences::default()
    }
}

#[test]
fn a_second_setup_kept_for_a_route_is_worn_over_the_standard_and_its_switch_sends_what_moved() {
    let player = player();
    let standard = PlaybackPreferences {
        crossfeed: CrossfeedLevel::Moderate,
        ..PlaybackPreferences::default()
    };

    *player.preferences.lock() = speakers();

    let kept = player
        .save_output_setup(HEADPHONE_JACK.into(), " Speakers ".into(), true)
        .expect("kept");
    let worn = player
        .worn_output_setup(Some(HEADPHONE_JACK.into()), standard.clone())
        .expect("worn");
    let elsewhere = player
        .worn_output_setup(Some("bluetooth:9".into()), standard.clone())
        .expect("the standard elsewhere");
    let commands = worn.preferences.commands(&standard).expect("commands");

    assert_eq!(
        kept,
        OutputSetupsHeld {
            names: vec!["Speakers".into()],
            chosen: Some("Speakers".into()),
        }
    );
    assert_eq!(worn.setup.as_deref(), Some("Speakers"));
    assert_eq!(worn.room_correction, Some(true));
    assert_eq!(worn.preferences.quality, ResamplingQuality::VeryHigh);
    assert_eq!(worn.preferences.crossfeed, CrossfeedLevel::Off);
    assert_eq!(worn.preferences.equaliser.name, "Room");
    assert_eq!(worn.preferences.buffer_ms, standard.buffer_ms);
    assert_eq!(elsewhere.preferences, standard);
    assert_eq!(elsewhere.room_correction, None);
    assert!(matches!(commands[0], Command::SetEqualisation(_)));
    assert_eq!(
        commands[1..],
        [
            Command::SetQuality(Quality::VeryHigh),
            Command::SetCrossfeed(Crossfeed::Off),
        ]
    );

    player
        .choose_output_setup(HEADPHONE_JACK.into(), None)
        .expect("the standard chosen");

    let back = player
        .worn_output_setup(Some(HEADPHONE_JACK.into()), standard.clone())
        .expect("worn");

    assert_eq!(back.preferences, standard);
    assert_eq!(back.setup, None);
}

#[test]
fn a_setting_changed_while_a_setup_is_chosen_is_kept_in_it_and_the_standard_keeps_its_own() {
    let player = player();
    let standard = PlaybackPreferences::default();

    *player.preferences.lock() = speakers();
    player
        .save_output_setup(HEADPHONE_JACK.into(), "Speakers".into(), false)
        .expect("kept");

    let changed = PlaybackPreferences {
        replay_gain: GainMode::Album,
        buffer_ms: 800,
        ..speakers()
    };
    let kept_in_it = player
        .keep_in_output_setup(Some(HEADPHONE_JACK.into()), changed.clone(), None)
        .expect("kept in the setup");
    let room_turned = player
        .keep_in_output_setup(Some(HEADPHONE_JACK.into()), changed.clone(), Some(true))
        .expect("kept in the setup");
    let unrouted = player
        .keep_in_output_setup(None, changed.clone(), Some(true))
        .expect("nowhere to keep it");
    let beside = standard_beside_a_setup(changed.clone(), standard.clone());
    let worn = player
        .worn_output_setup(Some(HEADPHONE_JACK.into()), standard.clone())
        .expect("worn");

    assert!(kept_in_it);
    assert!(room_turned);
    assert!(!unrouted);
    assert_eq!(beside.buffer_ms, 800);
    assert_eq!(beside.replay_gain, standard.replay_gain);
    assert_eq!(beside.quality, standard.quality);
    assert_eq!(beside.equaliser, standard.equaliser);
    assert_eq!(worn.preferences.replay_gain, GainMode::Album);
    assert_eq!(worn.room_correction, Some(true));
}

#[test]
fn the_automatic_gain_mode_is_kept_in_a_setup_and_reaches_the_engine_when_it_is_worn() {
    let player = player();
    let standard = PlaybackPreferences::default();

    *player.preferences.lock() = PlaybackPreferences {
        replay_gain: GainMode::Auto,
        ..PlaybackPreferences::default()
    };
    player
        .save_output_setup(HEADPHONE_JACK.into(), "Speakers".into(), false)
        .expect("kept");

    let worn = player
        .worn_output_setup(Some(HEADPHONE_JACK.into()), standard.clone())
        .expect("worn");

    assert_eq!(worn.preferences.replay_gain, GainMode::Auto);
    assert_eq!(
        worn.preferences.commands(&standard).expect("commands"),
        [Command::SetReplayGain(ReplayGainMode::Auto)]
    );
}

#[test]
fn a_setup_is_renamed_refused_a_clashing_name_and_forgotten() {
    let player = player();

    player
        .save_output_setup(HEADPHONE_JACK.into(), "Speakers".into(), false)
        .expect("kept");
    player
        .save_output_setup(HEADPHONE_JACK.into(), "Headphones".into(), false)
        .expect("kept");

    let renamed = player
        .rename_output_setup(HEADPHONE_JACK.into(), "Speakers".into(), "Desk".into())
        .expect("renamed");
    let clash = player.save_output_setup(HEADPHONE_JACK.into(), "desk".into(), false);
    let unnamed = player.save_output_setup(HEADPHONE_JACK.into(), "  ".into(), false);
    let forgotten = player
        .forget_output_setup(HEADPHONE_JACK.into(), "Headphones".into())
        .expect("forgotten");

    assert_eq!(
        renamed,
        OutputSetupsHeld {
            names: vec!["Desk".into(), "Headphones".into()],
            chosen: Some("Headphones".into()),
        }
    );
    assert!(matches!(
        clash,
        Err(Error::Domain(resonate_core::Error::SetupNameTaken))
    ));
    assert!(matches!(
        unnamed,
        Err(Error::Domain(resonate_core::Error::SetupUnnamed))
    ));
    assert_eq!(
        forgotten,
        OutputSetupsHeld {
            names: vec!["Desk".into()],
            chosen: None,
        }
    );
}

fn laid_before(step: &str) -> (std::path::PathBuf, Connection, usize) {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock")
        .as_nanos();
    let path = env::temp_dir().join(format!("resonate-mobile-setups-{unique}.sqlite"));
    let connection = Connection::open(&path).expect("a database");
    let before = MIGRATIONS
        .iter()
        .position(|laid| *laid == step)
        .expect("a step of the chain");

    connection
        .create_scalar_function(
            "folded",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
        )
        .expect("the fold");
    refolding_on(&connection).expect("the refolding function");

    for laid in &MIGRATIONS[..before] {
        connection.execute_batch(laid).expect("an earlier version");
    }
    (path, connection, before)
}

fn stamped(connection: Connection, before: usize) {
    connection
        .pragma_update(
            None,
            "user_version",
            u32::try_from(before).expect("a count"),
        )
        .expect("its stamp");
}

#[test]
fn a_catalog_laid_before_setups_opens_with_its_data_and_none_kept() {
    let (path, connection, before) = laid_before(OUTPUTS_KEEP_NAMED_SETUPS);

    connection
        .execute_batch("INSERT INTO new_releases_asked (artist, asked) VALUES ('ada', 20000);")
        .expect("kept before");
    stamped(connection, before);

    let opened = Catalog::open(&path).expect("migrated");
    let connection = opened.0.lock();
    let asked: i64 = connection
        .query_row(
            "SELECT asked FROM new_releases_asked WHERE artist = 'ada'",
            [],
            |row| row.get(0),
        )
        .expect("kept through the step");
    let setups = read_setups(&connection, HEADPHONE_JACK).expect("read");

    drop(connection);

    let _ = std::fs::remove_file(&path);

    assert_eq!(asked, 20000);
    assert!(setups.is_empty());
    assert_eq!(setups.chosen_name(), None);
}

#[test]
fn a_setup_kept_before_setups_held_their_channels_plays_the_files_own_and_keeps_the_rest() {
    let (path, connection, before) = laid_before(OUTPUT_SETUPS_KEEP_THEIR_CHANNELS);
    let curve = equaliser_text(speakers().equaliser).expect("a curve");

    connection
        .execute(
            "INSERT INTO output_setups
                 (route, name, curve, curve_name, replay_gain, quality, phase, restoration,
                  crossfeed, room_correction)
             VALUES (?1, 'Speakers', ?2, 'Room', 'album', 'very-high', 'minimum', 'repair',
                     'moderate', 1)",
            rusqlite::params![HEADPHONE_JACK, curve],
        )
        .expect("a setup of the older shape");
    connection
        .execute(
            "INSERT INTO output_setups_chosen (route, name) VALUES (?1, 'Speakers')",
            rusqlite::params![HEADPHONE_JACK],
        )
        .expect("chosen");
    stamped(connection, before);

    let opened = Catalog::open(&path).expect("migrated");
    let setups = read_setups(&opened.0.lock(), HEADPHONE_JACK).expect("read");

    drop(opened);

    let _ = std::fs::remove_file(&path);

    let name = SetupName::new("Speakers").expect("a name");
    let kept = setups.chosen().expect("the setup chosen before");

    assert_eq!(setups.chosen_name(), Some(&name));
    assert_eq!(kept.channel_fold, ChannelFold::Source);
    assert_eq!(kept.replay_gain, GainMode::Album);
    assert_eq!(kept.quality, ResamplingQuality::VeryHigh);
    assert_eq!(kept.phase, ResamplingPhase::Minimum);
    assert_eq!(kept.restoration, LossyRestoration::Repair);
    assert_eq!(kept.crossfeed, CrossfeedLevel::Moderate);
    assert_eq!(kept.equaliser.name, "Room");
    assert!(kept.room_correction);
}

#[test]
fn two_setups_apart_only_in_their_channels_switch_by_that_one_command() {
    let player = player();

    *player.preferences.lock() = speakers();
    player
        .save_output_setup(HEADPHONE_JACK.into(), "Speakers".into(), false)
        .expect("kept");
    *player.preferences.lock() = PlaybackPreferences {
        channel_fold: ChannelFold::Stereo,
        ..speakers()
    };
    player
        .save_output_setup(HEADPHONE_JACK.into(), "Headphones".into(), false)
        .expect("kept");

    let headphones = player
        .worn_output_setup(Some(HEADPHONE_JACK.into()), PlaybackPreferences::default())
        .expect("worn");

    player
        .choose_output_setup(HEADPHONE_JACK.into(), Some("Speakers".into()))
        .expect("chosen");

    let speakers_worn = player
        .worn_output_setup(Some(HEADPHONE_JACK.into()), PlaybackPreferences::default())
        .expect("worn");
    let to_speakers = speakers_worn
        .preferences
        .commands(&headphones.preferences)
        .expect("commands");
    let to_headphones = headphones
        .preferences
        .commands(&speakers_worn.preferences)
        .expect("commands");

    assert_eq!(headphones.preferences.channel_fold, ChannelFold::Stereo);
    assert_eq!(speakers_worn.preferences.channel_fold, ChannelFold::Source);
    assert_eq!(
        to_speakers,
        [Command::SetChannelFold(
            resonate_engine::ChannelFold::Source
        )]
    );
    assert_eq!(
        to_headphones,
        [Command::SetChannelFold(
            resonate_engine::ChannelFold::Stereo
        )]
    );
}

#[test]
fn a_setup_kept_before_setups_held_their_balance_swap_and_polarity_reads_neutral_and_keeps_the_rest()
 {
    let (path, connection, before) =
        laid_before(OUTPUT_SETUPS_KEEP_THEIR_BALANCE_SWAP_AND_POLARITY);
    let curve = equaliser_text(speakers().equaliser).expect("a curve");

    connection
        .execute(
            "INSERT INTO output_setups
                 (route, name, curve, curve_name, replay_gain, quality, phase, restoration,
                  crossfeed, room_correction, channels)
             VALUES (?1, 'Speakers', ?2, 'Room', 'album', 'very-high', 'minimum', 'repair',
                     'moderate', 1, 'stereo')",
            rusqlite::params![HEADPHONE_JACK, curve],
        )
        .expect("a setup of the older shape");
    connection
        .execute(
            "INSERT INTO output_setups_chosen (route, name) VALUES (?1, 'Speakers')",
            rusqlite::params![HEADPHONE_JACK],
        )
        .expect("chosen");
    stamped(connection, before);

    let opened = Catalog::open(&path).expect("migrated");
    let setups = read_setups(&opened.0.lock(), HEADPHONE_JACK).expect("read");

    drop(opened);

    let _ = std::fs::remove_file(&path);

    let name = SetupName::new("Speakers").expect("a name");
    let kept = setups.chosen().expect("the setup chosen before");

    assert_eq!(setups.chosen_name(), Some(&name));
    assert_eq!(kept.balance, 0);
    assert!(!kept.swap_channels);
    assert_eq!(kept.invert_polarity, Polarity::Normal);
    assert_eq!(kept.channel_fold, ChannelFold::Stereo);
    assert_eq!(kept.replay_gain, GainMode::Album);
    assert_eq!(kept.quality, ResamplingQuality::VeryHigh);
    assert_eq!(kept.phase, ResamplingPhase::Minimum);
    assert_eq!(kept.restoration, LossyRestoration::Repair);
    assert_eq!(kept.crossfeed, CrossfeedLevel::Moderate);
    assert_eq!(kept.equaliser.name, "Room");
    assert!(kept.room_correction);
}

#[test]
fn two_setups_apart_only_in_balance_swap_or_polarity_switch_by_only_those_commands() {
    let player = player();

    *player.preferences.lock() = speakers();
    player
        .save_output_setup(HEADPHONE_JACK.into(), "Speakers".into(), false)
        .expect("kept");
    *player.preferences.lock() = PlaybackPreferences {
        balance: -30,
        swap_channels: true,
        invert_polarity: Polarity::InvertRight,
        ..speakers()
    };
    player
        .save_output_setup(HEADPHONE_JACK.into(), "Headphones".into(), false)
        .expect("kept");

    let headphones = player
        .worn_output_setup(Some(HEADPHONE_JACK.into()), PlaybackPreferences::default())
        .expect("worn");

    player
        .choose_output_setup(HEADPHONE_JACK.into(), Some("Speakers".into()))
        .expect("chosen");

    let speakers_worn = player
        .worn_output_setup(Some(HEADPHONE_JACK.into()), PlaybackPreferences::default())
        .expect("worn");
    let to_speakers = speakers_worn
        .preferences
        .commands(&headphones.preferences)
        .expect("commands");
    let to_headphones = headphones
        .preferences
        .commands(&speakers_worn.preferences)
        .expect("commands");

    assert_eq!(headphones.preferences.balance, -30);
    assert!(headphones.preferences.swap_channels);
    assert_eq!(
        headphones.preferences.invert_polarity,
        Polarity::InvertRight
    );
    assert_eq!(speakers_worn.preferences.balance, 0);
    assert!(!speakers_worn.preferences.swap_channels);
    assert_eq!(speakers_worn.preferences.invert_polarity, Polarity::Normal);
    assert_eq!(
        to_speakers,
        [
            Command::SetBalance(Balance::CENTER),
            Command::SetChannelSwap(ChannelSwap::Normal),
            Command::SetPolarity(resonate_engine::Polarity::Normal),
        ]
    );
    assert_eq!(
        to_headphones,
        [
            Command::SetBalance(Balance::clamped(-30)),
            Command::SetChannelSwap(ChannelSwap::Swapped),
            Command::SetPolarity(resonate_engine::Polarity::InvertRight),
        ]
    );
}
