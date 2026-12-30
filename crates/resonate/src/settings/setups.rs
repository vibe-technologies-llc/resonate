use resonate_core::ConfigKey;
use resonate_engine::{NodeName, Setup, Setups};
use resonate_eq::Binding;
use toml_edit::{Item, Table, value};

use super::{decibels_of, dither_text, phase_text, quality_text, replay_gain_text, shaping_text};
use crate::config::{
    self, Editing,
    setups::{CHOSEN, SETUPS},
};

pub(super) fn put(
    editing: &mut Editing<'_>,
    sink: &NodeName,
    setups: &Setups<Setup<Binding>>,
) -> crate::Result<()> {
    editing.put_in_table(ConfigKey::OutputSetups, sink.as_str(), table_of(setups))
}

fn table_of(setups: &Setups<Setup<Binding>>) -> Option<Table> {
    if setups.is_empty() {
        return None;
    }

    let mut held = Table::new();
    let mut named = Table::new();

    if let Some(chosen) = setups.chosen_name() {
        held.insert(CHOSEN, value(chosen.as_str()));
    }

    named.set_implicit(true);

    for (name, setup) in setups.named() {
        named.insert(name.as_str(), Item::Table(setup_table(setup)));
    }

    held.insert(SETUPS, Item::Table(named));
    Some(held)
}

fn setup_table(setup: &Setup<Binding>) -> Table {
    let processing = setup.processing;
    let speakers = setup.room.speakers;
    let mut table = Table::new();

    let equaliser = setup
        .equaliser
        .as_ref()
        .map_or_else(|| "".into(), config::written);
    let response = setup
        .room
        .response
        .as_deref()
        .and_then(|path| path.to_str())
        .unwrap_or_default();

    for (key, written) in [
        (ConfigKey::EqualiserProfile, equaliser),
        (ConfigKey::Quality, quality_text(processing.quality).into()),
        (
            ConfigKey::FilterPhase,
            phase_text(processing.filter_phase).into(),
        ),
        (ConfigKey::Dither, dither_text(processing.dither).into()),
        (
            ConfigKey::NoiseShaping,
            shaping_text(processing.noise_shaping).into(),
        ),
        (
            ConfigKey::RestoreLossy,
            processing.restoration.as_str().into(),
        ),
        (ConfigKey::Crossfeed, processing.crossfeed.as_str().into()),
        (ConfigKey::Channels, processing.channel_fold.as_str().into()),
        (ConfigKey::Balance, processing.balance.fraction().into()),
        (
            ConfigKey::SwapChannels,
            processing.channel_swap.is_swapped().into(),
        ),
        (
            ConfigKey::InvertPolarity,
            processing.polarity.as_str().into(),
        ),
        (
            ConfigKey::ReplayGain,
            replay_gain_text(processing.replay_gain).into(),
        ),
        (
            ConfigKey::ReplayGainPreAmp,
            decibels_of(processing.levelling.pre_amp).into(),
        ),
        (
            ConfigKey::ReplayGainUntagged,
            decibels_of(processing.levelling.untagged).into(),
        ),
        (ConfigKey::Convolution, response.into()),
        (
            ConfigKey::SpeakerAngle,
            i64::from(speakers.angle.degrees()).into(),
        ),
        (
            ConfigKey::SpeakerElevation,
            i64::from(speakers.elevation.degrees()).into(),
        ),
        (ConfigKey::HeadYaw, i64::from(speakers.yaw.degrees()).into()),
    ] {
        table.insert(key.as_str(), value::<toml_edit::Value>(written));
    }
    table
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use resonate_core::{
        Balance, ChannelFold, ChannelSwap, Polarity, SetupName, SpeakerAngle, Speakers, Trim,
    };
    use resonate_engine::{
        Crossfeed, DitherKind, Levelling, Processing, Quality, ReplayGainMode, Room,
    };
    use resonate_eq::ProfileName;
    use resonate_ui::{Setting, SettingChange, Settings};

    use super::*;
    use crate::{config::Config, settings::File};

    const DAC: &str = "alsa_output.usb-Topping_E30-00.analog-stereo";

    fn named(name: &str) -> SetupName {
        SetupName::new(name).expect("a name")
    }

    fn folder(test: &str) -> PathBuf {
        env::temp_dir().join(format!("resonate-setups-{test}-{}", process::id()))
    }

    fn speakers() -> Setup<Binding> {
        Setup {
            processing: Processing {
                quality: Quality::VeryHigh,
                crossfeed: Crossfeed::Off,
                dither: DitherKind::None,
                replay_gain: ReplayGainMode::Album,
                levelling: Levelling {
                    pre_amp: Trim::from_millibels(-350).expect("a trim"),
                    untagged: Trim::from_millibels(-600).expect("a trim"),
                },
                ..Processing::default()
            },
            equaliser: Some(Binding::Profile(
                ProfileName::new("Room curve").expect("a name"),
            )),
            room: Room {
                response: Some(PathBuf::from("/music/room/left.wav")),
                speakers: Speakers::at(SpeakerAngle::from_degrees(45).expect("an angle")),
            },
        }
    }

    #[test]
    fn setups_the_pane_keeps_for_a_device_read_back_as_they_were_kept() {
        let folder = folder("round-trip");
        let path = folder.join("config.toml");
        let file = File::at(path.clone(), Config::default());
        let sink = NodeName::new(DAC);
        let mut setups = Setups::default();

        let headphones = Setup {
            processing: Processing {
                crossfeed: Crossfeed::Moderate,
                channel_fold: ChannelFold::Stereo,
                balance: Balance::clamped(-25),
                channel_swap: ChannelSwap::Swapped,
                polarity: Polarity::InvertLeft,
                replay_gain: ReplayGainMode::Auto,
                ..Processing::default()
            },
            equaliser: Some(Binding::Own),
            room: Room::default(),
        };

        setups.add(named("Speakers"), speakers()).expect("added");
        setups
            .add(named("Headphones"), headphones.clone())
            .expect("added");
        setups.choose(Some(&named("Speakers"))).expect("chosen");
        file.apply(&[SettingChange::Store(Setting::OutputSetupsFor {
            sink: sink.clone(),
            setups: setups.clone(),
        })])
        .expect("a writable temporary directory");

        let read = config::load(Some(&path)).expect("the file reads back");
        let resolved = read.setups(Processing::default());
        let held = resolved.of(&sink).expect("the device's setups");

        assert_eq!(held, &setups);
        assert_eq!(
            held.named()
                .map(|(_, setup)| setup.processing.channel_fold)
                .collect::<Vec<_>>(),
            [ChannelFold::Stereo, ChannelFold::Source]
        );
        assert_eq!(
            held.named()
                .map(|(_, setup)| (
                    setup.processing.balance,
                    setup.processing.channel_swap,
                    setup.processing.polarity
                ))
                .collect::<Vec<_>>(),
            [
                (
                    Balance::clamped(-25),
                    ChannelSwap::Swapped,
                    Polarity::InvertLeft
                ),
                (Balance::CENTER, ChannelSwap::Normal, Polarity::Normal),
            ]
        );
        assert_eq!(
            resolved.chosen_for(&sink).map(|(name, _)| name),
            Some(&named("Speakers"))
        );

        file.apply(&[SettingChange::Store(Setting::OutputSetupsFor {
            sink: sink.clone(),
            setups: Setups::default(),
        })])
        .expect("a writable temporary directory");

        let emptied = config::load(Some(&path)).expect("the file reads back");
        let text = fs::read_to_string(&path).expect("the file");
        let _ = fs::remove_dir_all(folder);

        assert!(emptied.output_setups.is_empty());
        assert!(!text.contains(ConfigKey::OutputSetups.as_str()));
    }

    #[test]
    fn a_file_written_before_setups_reads_as_it_did_and_plays_the_standard_setup() {
        let folder = folder("older");
        let path = folder.join("config.toml");

        fs::create_dir_all(&folder).expect("a folder");
        fs::write(
            &path,
            "quality = \"very-high\"\ncrossfeed = \"light\"\nequaliser = true\n\
             equaliser-profile = \"Every device\"\n\n[equaliser-for]\n\
             \"alsa_output.usb-Topping_E30-00.analog-stereo\" = \"HD 650\"\n",
        )
        .expect("an older file");

        let config = config::load(Some(&path)).expect("the older file reads");
        let _ = fs::remove_dir_all(folder);

        let setups = config.setups(Processing::default());
        let in_force = config.bindings_in_force();

        assert!(config.output_setups.is_empty());
        assert!(setups.is_empty());
        assert_eq!(in_force, config.equaliser_for);
        assert_eq!(config.quality, Some(Quality::VeryHigh));
        assert_eq!(config.crossfeed, Some(Crossfeed::Light));
        assert_eq!(config.channel_fold, None);
        assert_eq!(config.balance, None);
        assert_eq!(config.channel_swap, None);
        assert_eq!(config.polarity, None);

        let standard = crate::engine_settings::standard_engine_config(
            &crate::fixtures::parsed(&["resonate", "sinks"]),
            &config,
        );

        assert_eq!(standard.channel_fold, ChannelFold::Source);
        assert_eq!(standard.balance, Balance::CENTER);
        assert_eq!(standard.channel_swap, ChannelSwap::Normal);
        assert_eq!(standard.polarity, Polarity::Normal);
    }

    #[test]
    fn a_setup_naming_only_some_values_takes_the_rest_from_the_standard_setup() {
        let folder = folder("partial");
        let path = folder.join("config.toml");

        fs::create_dir_all(&folder).expect("a folder");
        fs::write(
            &path,
            "crossfeed = \"light\"\nconvolution = \"/music/room.wav\"\n\n[equaliser-for]\n\
             \"alsa_output.usb-Topping_E30-00.analog-stereo\" = \"HD 650\"\n\n\
             [output-setups.\"alsa_output.usb-Topping_E30-00.analog-stereo\"]\n\
             chosen = \"Speakers\"\n\n\
             [output-setups.\"alsa_output.usb-Topping_E30-00.analog-stereo\".setups.Speakers]\n\
             crossfeed = \"off\"\nquality = \"not a quality\"\nequaliser-profile = \"\"\n\
             channels = \"stereo\"\nbalance = -0.35\nswap-channels = true\n\
             invert-polarity = \"right\"\nvolume = 0.5\n",
        )
        .expect("a hand-written file");

        let config = config::load(Some(&path)).expect("the file reads");
        let _ = fs::remove_dir_all(folder);

        let sink = NodeName::new(DAC);
        let standard = Processing {
            crossfeed: Crossfeed::Light,
            ..Processing::default()
        };
        let setups = config.setups(standard);

        let (_, chosen) = setups.chosen_for(&sink).expect("a setup chosen");
        let in_force = config.bindings_in_force().expect("bindings");

        assert_eq!(chosen.processing.crossfeed, Crossfeed::Off);
        assert_eq!(chosen.processing.channel_fold, ChannelFold::Stereo);
        assert_eq!(chosen.processing.balance, Balance::clamped(-35));
        assert_eq!(chosen.processing.channel_swap, ChannelSwap::Swapped);
        assert_eq!(chosen.processing.polarity, Polarity::InvertRight);
        assert_eq!(config.channel_fold, None);
        assert_eq!(config.balance, None);
        assert_eq!(config.channel_swap, None);
        assert_eq!(config.polarity, None);
        assert_eq!(chosen.processing.quality, Quality::default());
        assert_eq!(chosen.equaliser, None);
        assert_eq!(chosen.room.response, Some(PathBuf::from("/music/room.wav")));
        assert_eq!(in_force.of(Some(&sink)), None);
    }
}
