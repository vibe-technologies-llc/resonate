use std::{path::Path, sync::Arc};

use resonate_codec::Sources;
use resonate_core::{MediaLocation, PlaybackSpeed, Speakers};
use resonate_engine::{BluetoothWake, EngineConfig, Impulse, Levelling, Processing, read_impulse};

use crate::{
    cli::Cli,
    config::Config,
    equaliser,
    error::{Error, Result},
    sinks::wanted_sink,
    vocabulary::Meaning,
};

fn impulse_at(path: &Path, speakers: Speakers) -> Option<Arc<Impulse>> {
    match read_impulse(&Sources::local(), &MediaLocation::local(path), speakers) {
        Ok(Some(impulse)) => Some(Arc::new(impulse)),

        Ok(None) => {
            tracing::warn!(path = %path.display(), "the room's response holds no taps, so nothing is corrected");
            None
        }

        Err(error) => {
            tracing::warn!(%error, "the room's response could not be read, so nothing is corrected");
            None
        }
    }
}

pub(crate) const fn one_way_on_bit_perfect(cli: &Cli) -> Result<()> {
    if cli.bit_perfect && cli.no_bit_perfect {
        Err(Error::BitPerfectBothWays)
    } else {
        Ok(())
    }
}

const fn bit_perfect_asked(cli: &Cli) -> Option<bool> {
    match (cli.bit_perfect, cli.no_bit_perfect) {
        (true, _) => Some(true),
        (_, true) => Some(false),
        (false, false) => None,
    }
}

pub(crate) fn engine_config(cli: &Cli, config: &Config) -> EngineConfig {
    let mut standard = standard_engine_config(cli, config);

    wear_the_chosen_setup(cli, config, &mut standard);
    standard
}

fn wear_the_chosen_setup(cli: &Cli, config: &Config, engine: &mut EngineConfig) {
    let setups = config.setups(Processing::of(engine));
    let Some((name, setup)) = engine
        .sink
        .as_ref()
        .and_then(|sink| setups.chosen_for(sink))
    else {
        return;
    };
    let mut processing = setup.processing;

    if let Some(quality) = cli.quality {
        processing.quality = quality.meaning();
    }

    if let Some(phase) = cli.filter_phase {
        processing.filter_phase = phase.meaning();
    }

    if let Some(dither) = cli.dither {
        processing.dither = dither.meaning();
    }

    if let Some(shaping) = cli.noise_shaping {
        processing.noise_shaping = shaping.meaning();
    }

    tracing::debug!(setup = %name, "the device named plays the setup chosen for it");
    processing.worn_by(engine);
    engine.convolution = setup
        .room
        .response
        .as_deref()
        .and_then(|path| impulse_at(path, setup.room.speakers));
}

#[cfg(feature = "ui")]
pub(crate) fn setups_held(cli: &Cli, config: &Config) -> resonate_ui::SetupsHeld {
    let processing = Processing::of(&standard_engine_config(cli, config));

    resonate_ui::SetupsHeld::new(
        config.setups(processing),
        resonate_ui::Standard {
            processing,
            room: resonate_engine::Room {
                response: config.convolution.clone(),
                speakers: config.speakers(),
            },
        },
        crate::equaliser::bound(config),
    )
}

pub(crate) fn standard_engine_config(cli: &Cli, config: &Config) -> EngineConfig {
    let defaults = EngineConfig::default();
    EngineConfig {
        sink: wanted_sink(cli, config),
        quality: cli
            .quality
            .map(Meaning::meaning)
            .or(config.quality)
            .unwrap_or(defaults.quality),
        filter_phase: cli
            .filter_phase
            .map(Meaning::meaning)
            .or(config.filter_phase)
            .unwrap_or(defaults.filter_phase),
        dither: cli
            .dither
            .map(Meaning::meaning)
            .or(config.dither)
            .unwrap_or(defaults.dither),
        noise_shaping: cli
            .noise_shaping
            .map(Meaning::meaning)
            .or(config.noise_shaping)
            .unwrap_or(defaults.noise_shaping),
        replay_gain: config.replay_gain.unwrap_or(defaults.replay_gain),
        levelling: Levelling {
            pre_amp: config.pre_amp.unwrap_or(defaults.levelling.pre_amp),
            untagged: config.untagged.unwrap_or(defaults.levelling.untagged),
        },
        prefer_bit_perfect: bit_perfect_asked(cli)
            .or(config.bit_perfect)
            .unwrap_or(defaults.prefer_bit_perfect),
        dop: config.dop.unwrap_or(defaults.dop),
        dsd_like_pcm: config.dsd_like_pcm.unwrap_or(defaults.dsd_like_pcm),
        device_volume: config.device_volume.unwrap_or(defaults.device_volume),
        true_peak: config.true_peak.unwrap_or(defaults.true_peak),
        restoration: config.restoration.unwrap_or(defaults.restoration),
        crossfeed: config.crossfeed.unwrap_or(defaults.crossfeed),
        channel_fold: config.channel_fold.unwrap_or(defaults.channel_fold),
        balance: config.balance.unwrap_or(defaults.balance),
        channel_swap: config.channel_swap.unwrap_or(defaults.channel_swap),
        polarity: config.polarity.unwrap_or(defaults.polarity),
        force_graph_rate: config.force_graph_rate.unwrap_or(defaults.force_graph_rate),
        bluetooth: BluetoothWake {
            on: config.bluetooth_wake.unwrap_or(defaults.bluetooth.on),
            lead: config.bluetooth_lead.unwrap_or(defaults.bluetooth.lead),
            awake_for: config
                .bluetooth_awake
                .unwrap_or(defaults.bluetooth.awake_for),
        },
        volume: config.volume.unwrap_or(defaults.volume),
        speed: PlaybackSpeed {
            speed: config.speed.unwrap_or(defaults.speed.speed),
            pitch: config.speed_pitch.unwrap_or(defaults.speed.pitch),
        },
        sing_along: config.sing_along.unwrap_or(defaults.sing_along),
        buffer: config.buffer.unwrap_or(defaults.buffer),
        equaliser: Arc::new(equaliser::resolved(config)),
        convolution: config
            .convolution
            .as_deref()
            .and_then(|path| impulse_at(path, config.speakers())),
        skip_under_repeat: config.skip_under_repeat(),
        previous_restarts: config.previous_restarts(),
        smart_shuffle: config.smart_shuffle(),
        ..defaults
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::fixtures::parsed;

    #[test]
    fn bit_perfect_is_asked_for_or_refused_for_one_run_and_never_both() {
        let asked = |arguments: &[&str]| bit_perfect_asked(&parsed(arguments));
        let refused = |arguments: &[&str]| {
            matches!(
                one_way_on_bit_perfect(&parsed(arguments)),
                Err(Error::BitPerfectBothWays)
            )
        };

        assert_eq!(asked(&["resonate", "sinks"]), None);
        assert_eq!(asked(&["resonate", "--bit-perfect", "sinks"]), Some(true));
        assert_eq!(asked(&["resonate", "sinks", "--bit-perfect"]), Some(true));
        assert_eq!(
            asked(&["resonate", "sinks", "--no-bit-perfect"]),
            Some(false)
        );
        assert!(!refused(&["resonate", "sinks", "--bit-perfect"]));
        assert!(refused(&[
            "resonate",
            "--no-bit-perfect",
            "--bit-perfect",
            "sinks"
        ]));
        assert!(refused(&[
            "resonate",
            "--no-bit-perfect",
            "sinks",
            "--bit-perfect"
        ]));
        assert!(refused(&[
            "resonate",
            "--bit-perfect",
            "sinks",
            "--no-bit-perfect"
        ]));
    }
}
