use std::{collections::BTreeMap, path::PathBuf};

use resonate_audio::{NodeName, SinkInfo};
use resonate_core::{Balance, ChannelFold, ChannelSwap, Polarity, SetupName, Setups, Speakers};
use resonate_dsp::{
    Crossfeed, DitherKind, FilterPhase, NoiseShaping, Quality, ReplayGainMode, Restoration,
};

use crate::{Command, EngineConfig, Levelling};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Processing {
    pub quality: Quality,
    pub filter_phase: FilterPhase,
    pub dither: DitherKind,
    pub noise_shaping: NoiseShaping,
    pub restoration: Restoration,
    pub crossfeed: Crossfeed,
    pub channel_fold: ChannelFold,
    pub balance: Balance,
    pub channel_swap: ChannelSwap,
    pub polarity: Polarity,
    pub replay_gain: ReplayGainMode,
    pub levelling: Levelling,
}

impl Processing {
    pub const fn of(config: &EngineConfig) -> Self {
        Self {
            quality: config.quality,
            filter_phase: config.filter_phase,
            dither: config.dither,
            noise_shaping: config.noise_shaping,
            restoration: config.restoration,
            crossfeed: config.crossfeed,
            channel_fold: config.channel_fold,
            balance: config.balance,
            channel_swap: config.channel_swap,
            polarity: config.polarity,
            replay_gain: config.replay_gain,
            levelling: config.levelling,
        }
    }

    pub const fn worn_by(self, config: &mut EngineConfig) {
        config.quality = self.quality;
        config.filter_phase = self.filter_phase;
        config.dither = self.dither;
        config.noise_shaping = self.noise_shaping;
        config.restoration = self.restoration;
        config.crossfeed = self.crossfeed;
        config.channel_fold = self.channel_fold;
        config.balance = self.balance;
        config.channel_swap = self.channel_swap;
        config.polarity = self.polarity;
        config.replay_gain = self.replay_gain;
        config.levelling = self.levelling;
    }

    pub fn commands_from(self, standing: Self) -> Vec<Command> {
        let moved = [
            (self.quality != standing.quality).then_some(Command::SetQuality(self.quality)),
            (self.filter_phase != standing.filter_phase)
                .then_some(Command::SetFilterPhase(self.filter_phase)),
            (self.restoration != standing.restoration)
                .then_some(Command::SetRestoration(self.restoration)),
            (self.crossfeed != standing.crossfeed).then_some(Command::SetCrossfeed(self.crossfeed)),
            (self.channel_fold != standing.channel_fold)
                .then_some(Command::SetChannelFold(self.channel_fold)),
            (self.balance != standing.balance).then_some(Command::SetBalance(self.balance)),
            (self.channel_swap != standing.channel_swap)
                .then_some(Command::SetChannelSwap(self.channel_swap)),
            (self.polarity != standing.polarity).then_some(Command::SetPolarity(self.polarity)),
            (self.dither != standing.dither).then_some(Command::SetDither(self.dither)),
            (self.noise_shaping != standing.noise_shaping)
                .then_some(Command::SetNoiseShaping(self.noise_shaping)),
            (self.replay_gain != standing.replay_gain)
                .then_some(Command::SetReplayGain(self.replay_gain)),
            (self.levelling != standing.levelling).then_some(Command::SetLevelling(self.levelling)),
        ];
        moved.into_iter().flatten().collect()
    }
}

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct Room {
    pub response: Option<PathBuf>,
    pub speakers: Speakers,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Setup<E> {
    pub processing: Processing,
    pub equaliser: Option<E>,
    pub room: Room,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputSetups<E> {
    by_output: BTreeMap<NodeName, Setups<Setup<E>>>,
}

impl<E> Default for OutputSetups<E> {
    fn default() -> Self {
        Self {
            by_output: BTreeMap::new(),
        }
    }
}

impl<E> OutputSetups<E> {
    pub fn from_outputs(by_output: BTreeMap<NodeName, Setups<Setup<E>>>) -> Self {
        Self {
            by_output: by_output
                .into_iter()
                .filter(|(_, setups)| !setups.is_empty())
                .collect(),
        }
    }

    pub fn outputs(&self) -> impl Iterator<Item = (&NodeName, &Setups<Setup<E>>)> {
        self.by_output.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.by_output.is_empty()
    }

    pub fn of(&self, output: &NodeName) -> Option<&Setups<Setup<E>>> {
        self.by_output.get(output)
    }

    pub fn owner_of<'s>(&self, sink: &'s SinkInfo) -> &'s NodeName {
        sink.names()
            .find(|name| self.by_output.contains_key(*name))
            .unwrap_or(&sink.name)
    }

    pub fn for_sink(&self, sink: &SinkInfo) -> Option<&Setups<Setup<E>>> {
        self.of(self.owner_of(sink))
    }

    pub fn chosen_for(&self, output: &NodeName) -> Option<(&SetupName, &Setup<E>)> {
        let setups = self.of(output)?;
        setups.chosen_name().zip(setups.chosen())
    }

    pub fn chosen_for_sink(&self, sink: &SinkInfo) -> Option<(&SetupName, &Setup<E>)> {
        self.chosen_for(self.owner_of(sink))
    }

    pub fn chosen(&self) -> impl Iterator<Item = (&NodeName, &Setup<E>)> {
        self.by_output
            .iter()
            .filter_map(|(output, setups)| setups.chosen().map(|setup| (output, setup)))
    }

    pub fn put(&mut self, output: NodeName, setups: Setups<Setup<E>>) {
        if setups.is_empty() {
            self.by_output.remove(&output);
        } else {
            self.by_output.insert(output, setups);
        }
    }
}

#[cfg(test)]
mod tests {
    use resonate_audio::SinkId;
    use resonate_core::Trim;

    use super::*;

    fn a_dac() -> SinkInfo {
        SinkInfo {
            id: SinkId::new(1),
            name: NodeName::new("alsa_output.dac"),
            aliases: vec![NodeName::new("the-dac")],
            description: String::new(),
            is_default: false,
            is_hardware: true,
            port: None,
            profile: None,
            formats: Vec::new(),
            allowed_rates: Vec::new(),
            current_rate: None,
        }
    }

    fn speakers() -> Processing {
        Processing {
            quality: Quality::VeryHigh,
            crossfeed: Crossfeed::Off,
            channel_fold: ChannelFold::Mono,
            replay_gain: ReplayGainMode::Album,
            levelling: Levelling {
                pre_amp: Trim::from_millibels(-300).expect("a trim"),
                untagged: Trim::NONE,
            },
            ..Processing::default()
        }
    }

    fn headphones() -> Processing {
        Processing {
            crossfeed: Crossfeed::Moderate,
            dither: DitherKind::None,
            ..Processing::default()
        }
    }

    #[test]
    fn a_setup_switched_to_sends_the_command_of_every_setting_it_moves_and_no_other() {
        let from_headphones = speakers().commands_from(headphones());
        let back = headphones().commands_from(speakers());
        let unmoved = speakers().commands_from(speakers());

        assert_eq!(
            from_headphones,
            [
                Command::SetQuality(Quality::VeryHigh),
                Command::SetCrossfeed(Crossfeed::Off),
                Command::SetChannelFold(ChannelFold::Mono),
                Command::SetDither(DitherKind::default()),
                Command::SetReplayGain(ReplayGainMode::Album),
                Command::SetLevelling(speakers().levelling),
            ]
        );
        assert_eq!(
            back,
            [
                Command::SetQuality(Quality::default()),
                Command::SetCrossfeed(Crossfeed::Moderate),
                Command::SetChannelFold(ChannelFold::Source),
                Command::SetDither(DitherKind::None),
                Command::SetReplayGain(ReplayGainMode::default()),
                Command::SetLevelling(Levelling::default()),
            ]
        );
        assert!(unmoved.is_empty());
    }

    #[test]
    fn two_setups_apart_only_in_their_channels_switch_by_that_one_command() {
        let folded = Processing {
            channel_fold: ChannelFold::Stereo,
            ..headphones()
        };

        assert_eq!(
            folded.commands_from(headphones()),
            [Command::SetChannelFold(ChannelFold::Stereo)]
        );
        assert_eq!(
            headphones().commands_from(folded),
            [Command::SetChannelFold(ChannelFold::Source)]
        );
    }

    #[test]
    fn two_setups_apart_only_in_balance_swap_or_polarity_switch_by_only_those_commands() {
        let balanced = Processing {
            balance: Balance::clamped(-20),
            channel_swap: ChannelSwap::Swapped,
            polarity: Polarity::InvertLeft,
            ..headphones()
        };

        assert_eq!(
            balanced.commands_from(headphones()),
            [
                Command::SetBalance(Balance::clamped(-20)),
                Command::SetChannelSwap(ChannelSwap::Swapped),
                Command::SetPolarity(Polarity::InvertLeft),
            ]
        );
        assert_eq!(
            headphones().commands_from(balanced),
            [
                Command::SetBalance(Balance::CENTER),
                Command::SetChannelSwap(ChannelSwap::Normal),
                Command::SetPolarity(Polarity::Normal),
            ]
        );

        let only_balance = Processing {
            balance: Balance::clamped(15),
            ..headphones()
        };

        assert_eq!(
            only_balance.commands_from(headphones()),
            [Command::SetBalance(Balance::clamped(15))]
        );
    }

    #[test]
    fn processing_worn_by_a_config_reads_back_as_itself() {
        let mut config = EngineConfig::default();

        speakers().worn_by(&mut config);

        assert_eq!(Processing::of(&config), speakers());
        assert_eq!(config.sink, None);
    }

    #[test]
    fn a_setup_kept_under_an_alias_is_the_sinks_and_one_under_its_name_outranks_it() {
        let mut setups: OutputSetups<()> = OutputSetups::default();
        let mut aliased = Setups::default();
        let mut named = Setups::default();
        let sink = a_dac();

        let speakers_name = SetupName::new("Speakers").expect("a name");
        let room = Setup {
            processing: speakers(),
            equaliser: None,
            room: Room::default(),
        };

        aliased
            .add(speakers_name.clone(), room.clone())
            .expect("added");
        aliased.choose(Some(&speakers_name)).expect("chosen");
        setups.put(NodeName::new("the-dac"), aliased);

        assert_eq!(setups.owner_of(&sink).as_str(), "the-dac");
        assert_eq!(
            setups.chosen_for_sink(&sink).map(|(name, _)| name),
            Some(&speakers_name)
        );

        named.add(speakers_name, room).expect("added");
        setups.put(NodeName::new("alsa_output.dac"), named);

        assert_eq!(setups.owner_of(&sink).as_str(), "alsa_output.dac");
        assert_eq!(setups.chosen_for_sink(&sink), None);

        setups.put(NodeName::new("alsa_output.dac"), Setups::default());

        assert_eq!(setups.owner_of(&sink).as_str(), "the-dac");
    }
}
