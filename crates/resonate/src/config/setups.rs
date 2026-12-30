use std::{collections::BTreeMap, path::PathBuf};

use resonate_core::{
    Balance, ChannelFold, ChannelSwap, ConfigKey, HeadYaw, Polarity, SpeakerAngle,
    SpeakerElevation, Speakers, Trim,
};
use resonate_engine::{
    Crossfeed, DitherKind, FilterPhase, Levelling, NodeName, NoiseShaping, OutputSetups,
    Processing, Quality, ReplayGainMode, Restoration, Room, Setup, Setups,
};
use resonate_eq::Binding;

use super::{Bindings, Config};

pub const SETUP_KEYS: [ConfigKey; 18] = [
    ConfigKey::EqualiserProfile,
    ConfigKey::Quality,
    ConfigKey::FilterPhase,
    ConfigKey::Dither,
    ConfigKey::NoiseShaping,
    ConfigKey::RestoreLossy,
    ConfigKey::Crossfeed,
    ConfigKey::Channels,
    ConfigKey::Balance,
    ConfigKey::SwapChannels,
    ConfigKey::InvertPolarity,
    ConfigKey::ReplayGain,
    ConfigKey::ReplayGainPreAmp,
    ConfigKey::ReplayGainUntagged,
    ConfigKey::Convolution,
    ConfigKey::SpeakerAngle,
    ConfigKey::SpeakerElevation,
    ConfigKey::HeadYaw,
];

pub const CHOSEN: &str = "chosen";

pub const SETUPS: &str = "setups";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetupSaid {
    pub equaliser: Option<Option<Binding>>,
    pub quality: Option<Quality>,
    pub filter_phase: Option<FilterPhase>,
    pub dither: Option<DitherKind>,
    pub noise_shaping: Option<NoiseShaping>,
    pub restoration: Option<Restoration>,
    pub crossfeed: Option<Crossfeed>,
    pub channel_fold: Option<ChannelFold>,
    pub balance: Option<Balance>,
    pub channel_swap: Option<ChannelSwap>,
    pub polarity: Option<Polarity>,
    pub replay_gain: Option<ReplayGainMode>,
    pub pre_amp: Option<Trim>,
    pub untagged: Option<Trim>,
    pub convolution: Option<Option<PathBuf>>,
    pub speaker_angle: Option<SpeakerAngle>,
    pub speaker_elevation: Option<SpeakerElevation>,
    pub head_yaw: Option<HeadYaw>,
}

impl SetupSaid {
    pub(super) fn heard(&mut self, said: &Config, key: ConfigKey) {
        match key {
            ConfigKey::EqualiserProfile => {
                self.equaliser = Some(
                    said.equaliser_for
                        .as_ref()
                        .and_then(|bindings| bindings.fallback().cloned()),
                );
            }

            ConfigKey::Quality => self.quality = said.quality,
            ConfigKey::FilterPhase => self.filter_phase = said.filter_phase,
            ConfigKey::Dither => self.dither = said.dither,
            ConfigKey::NoiseShaping => self.noise_shaping = said.noise_shaping,
            ConfigKey::RestoreLossy => self.restoration = said.restoration,
            ConfigKey::Crossfeed => self.crossfeed = said.crossfeed,
            ConfigKey::Channels => self.channel_fold = said.channel_fold,
            ConfigKey::Balance => self.balance = said.balance,
            ConfigKey::SwapChannels => self.channel_swap = said.channel_swap,
            ConfigKey::InvertPolarity => self.polarity = said.polarity,
            ConfigKey::ReplayGain => self.replay_gain = said.replay_gain,
            ConfigKey::ReplayGainPreAmp => self.pre_amp = said.pre_amp,
            ConfigKey::ReplayGainUntagged => self.untagged = said.untagged,
            ConfigKey::Convolution => self.convolution = Some(said.convolution.clone()),
            ConfigKey::SpeakerAngle => self.speaker_angle = said.speaker_angle,
            ConfigKey::SpeakerElevation => self.speaker_elevation = said.speaker_elevation,
            ConfigKey::HeadYaw => self.head_yaw = said.head_yaw,
            _ => {}
        }
    }

    pub fn over(&self, standard: &Setup<Binding>) -> Setup<Binding> {
        let processing = standard.processing;
        let speakers = standard.room.speakers;

        Setup {
            processing: Processing {
                quality: self.quality.unwrap_or(processing.quality),
                filter_phase: self.filter_phase.unwrap_or(processing.filter_phase),
                dither: self.dither.unwrap_or(processing.dither),
                noise_shaping: self.noise_shaping.unwrap_or(processing.noise_shaping),
                restoration: self.restoration.unwrap_or(processing.restoration),
                crossfeed: self.crossfeed.unwrap_or(processing.crossfeed),
                channel_fold: self.channel_fold.unwrap_or(processing.channel_fold),
                balance: self.balance.unwrap_or(processing.balance),
                channel_swap: self.channel_swap.unwrap_or(processing.channel_swap),
                polarity: self.polarity.unwrap_or(processing.polarity),
                replay_gain: self.replay_gain.unwrap_or(processing.replay_gain),
                levelling: Levelling {
                    pre_amp: self.pre_amp.unwrap_or(processing.levelling.pre_amp),
                    untagged: self.untagged.unwrap_or(processing.levelling.untagged),
                },
            },
            equaliser: self
                .equaliser
                .clone()
                .unwrap_or_else(|| standard.equaliser.clone()),
            room: Room {
                response: self
                    .convolution
                    .clone()
                    .unwrap_or_else(|| standard.room.response.clone()),
                speakers: Speakers {
                    angle: self.speaker_angle.unwrap_or(speakers.angle),
                    elevation: self.speaker_elevation.unwrap_or(speakers.elevation),
                    yaw: self.head_yaw.unwrap_or(speakers.yaw),
                },
            },
        }
    }
}

impl Bindings {
    pub fn worn_by(&self, setups: &OutputSetups<Binding>) -> Self {
        let mut by_sink = self.by_sink.clone();

        for (output, setup) in setups.chosen() {
            match &setup.equaliser {
                Some(binding) => {
                    by_sink.insert(output.clone(), binding.clone());
                }

                None => {
                    by_sink.remove(output);
                }
            }
        }
        Self {
            fallback: self.fallback.clone(),
            by_sink,
        }
    }
}

impl Config {
    pub fn standard_setup(&self, processing: Processing, output: &NodeName) -> Setup<Binding> {
        Setup {
            processing,
            equaliser: self
                .equaliser_for
                .as_ref()
                .and_then(|bindings| bindings.of(Some(output)).cloned()),
            room: Room {
                response: self.convolution.clone(),
                speakers: self.speakers(),
            },
        }
    }

    pub fn setups(&self, processing: Processing) -> OutputSetups<Binding> {
        OutputSetups::from_outputs(
            self.output_setups
                .iter()
                .map(|(output, said)| {
                    let standard = self.standard_setup(processing, output);
                    let named: BTreeMap<_, _> = said
                        .named()
                        .map(|(name, setup)| (name.clone(), setup.over(&standard)))
                        .collect();

                    (
                        output.clone(),
                        Setups::from_parts(named, said.chosen_name().cloned()),
                    )
                })
                .collect(),
        )
    }

    pub fn bindings_in_force(&self) -> Option<Bindings> {
        let setups = self.setups(Processing::default());

        if setups.chosen().next().is_none() {
            return self.equaliser_for.clone();
        }
        Some(
            self.equaliser_for
                .clone()
                .unwrap_or_default()
                .worn_by(&setups),
        )
    }
}
