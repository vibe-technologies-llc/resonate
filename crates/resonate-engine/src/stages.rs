use resonate_core::{ChannelLayout, Volume};
use resonate_dsp::BalanceConfig;

use crate::OutputPlan;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Stage {
    Remix,
    Speed,
    Restoration,
    SingAlong,
    Resample,
    Convolution,
    Crossfeed,
    Equaliser,
    ReplayGain,
    Volume,
    Balance,
    TruePeak,
    Dither,
    Rounding,
}

impl Stage {
    pub const IN_ORDER: [Self; 14] = [
        Self::Remix,
        Self::Speed,
        Self::Restoration,
        Self::SingAlong,
        Self::Resample,
        Self::Convolution,
        Self::Crossfeed,
        Self::Equaliser,
        Self::ReplayGain,
        Self::Volume,
        Self::Balance,
        Self::TruePeak,
        Self::Dither,
        Self::Rounding,
    ];

    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Stages {
    running: u16,
    folded_through: Option<ChannelLayout>,
    balance: Option<BalanceConfig>,
}

impl Stages {
    pub const NONE: Self = Self {
        running: 0,
        folded_through: None,
        balance: None,
    };

    pub fn of(plan: &OutputPlan) -> Self {
        let gain = plan.gain.as_ref();
        let ran: Self = [
            (Stage::Remix, plan.remix.is_some()),
            (Stage::Speed, plan.speed.is_some()),
            (Stage::Restoration, plan.restoration.is_some()),
            (Stage::SingAlong, plan.sing_along),
            (Stage::Resample, plan.resample.is_some()),
            (Stage::Convolution, plan.convolution.is_some()),
            (Stage::Crossfeed, plan.crossfeed.is_some()),
            (Stage::Equaliser, plan.equalisation.is_some()),
            (
                Stage::ReplayGain,
                gain.is_some_and(|gain| gain.replay_gain.adjusts()),
            ),
            (
                Stage::Volume,
                gain.is_some_and(|gain| gain.volume != Volume::MAX),
            ),
            (Stage::Balance, plan.balance.is_some()),
            (Stage::TruePeak, plan.true_peak),
            (Stage::Dither, plan.dither_to.is_some()),
            (
                Stage::Rounding,
                plan.rounds && plan.stream.format.is_integer(),
            ),
        ]
        .into_iter()
        .filter_map(|(stage, runs)| runs.then_some(stage))
        .collect();

        Self {
            folded_through: plan.remix.and_then(|remixing| remixing.folded),
            balance: plan.balance,
            ..ran
        }
    }

    pub const fn runs(self, stage: Stage) -> bool {
        self.running & stage.bit() != 0
    }

    pub const fn folded_through(self) -> Option<ChannelLayout> {
        self.folded_through
    }

    pub const fn balance(self) -> Option<BalanceConfig> {
        self.balance
    }

    pub fn in_order(self) -> impl Iterator<Item = Stage> {
        Stage::IN_ORDER
            .into_iter()
            .filter(move |stage| self.runs(*stage))
    }
}

impl FromIterator<Stage> for Stages {
    fn from_iter<I: IntoIterator<Item = Stage>>(stages: I) -> Self {
        Self {
            running: stages.into_iter().fold(0, |held, stage| held | stage.bit()),
            folded_through: None,
            balance: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use resonate_audio::{NodeName, SinkFormats, SinkId, SinkInfo, Words};
    use resonate_core::{
        AppliedGain, ChannelFold, Decibels, SampleFormat, SampleRate, StreamSpec,
        eq::{Band, BandGain, BandKind, Frequency, Preamp, Profile, Q},
    };

    use super::*;
    use crate::{Decoded, EngineConfig, Equalisation, plan_output};

    fn dac(rate: SampleRate, format: SampleFormat) -> SinkInfo {
        SinkInfo {
            id: SinkId::new(1),
            name: NodeName::new("alsa_output.dac"),
            aliases: Vec::new(),
            description: "Test DAC".to_owned(),
            is_default: true,
            is_hardware: true,
            port: None,
            profile: None,
            formats: vec![SinkFormats {
                format,
                words: Words::offered_for(format),
                rates: vec![rate],
                channels: vec![ChannelLayout::Stereo],
            }],
            allowed_rates: vec![rate],
            current_rate: Some(rate),
        }
    }

    fn cd() -> StreamSpec {
        StreamSpec::new(
            SampleRate::HZ_44100,
            ChannelLayout::Stereo,
            SampleFormat::S16,
        )
    }

    fn boosting() -> Arc<Profile> {
        Arc::new(
            Profile::new(
                Preamp::NONE,
                vec![Band::new(
                    BandKind::Peaking,
                    Frequency::from_hertz(1_000.0).expect("in range"),
                    BandGain::from_decibels(6.0).expect("in range"),
                    Q::from_units(1.0).expect("in range"),
                )],
            )
            .expect("one band"),
        )
    }

    fn stages_of(sink: &SinkInfo, config: &EngineConfig, gain: AppliedGain) -> Vec<Stage> {
        Stages::of(&plan_output(Decoded::samples(cd()), sink, config, gain))
            .in_order()
            .collect()
    }

    #[test]
    fn a_plan_the_sink_takes_exactly_runs_no_stage() {
        let sink = dac(SampleRate::HZ_44100, SampleFormat::S16);

        assert_eq!(
            stages_of(&sink, &EngineConfig::default(), AppliedGain::default()),
            []
        );
    }

    #[test]
    fn a_resample_beside_the_equaliser_names_every_stage_in_the_order_the_chain_runs_them() {
        let sink = dac(SampleRate::HZ_48000, SampleFormat::S24);
        let config = EngineConfig {
            equaliser: Arc::new(Equalisation {
                enabled: true,
                fallback: Some(boosting()),
                ..Equalisation::default()
            }),
            ..EngineConfig::default()
        };

        assert_eq!(
            stages_of(&sink, &config, AppliedGain::default()),
            [
                Stage::Resample,
                Stage::Equaliser,
                Stage::TruePeak,
                Stage::Dither
            ]
        );
    }

    #[test]
    fn a_volume_below_full_and_a_replay_gain_are_each_a_stage_and_a_unity_gain_is_neither() {
        let sink = dac(SampleRate::HZ_44100, SampleFormat::S24);
        let quieter = EngineConfig {
            volume: resonate_core::Volume::new(0.5).expect("in range"),
            ..EngineConfig::default()
        };
        let lifted = AppliedGain {
            gain: Some(Decibels::new(-3.0).expect("a finite adjustment")),
            peak: None,
        };

        let turned = stages_of(&sink, &quieter, AppliedGain::default());
        let levelled = stages_of(&sink, &EngineConfig::default(), lifted);

        assert!(turned.contains(&Stage::Volume));
        assert!(!turned.contains(&Stage::ReplayGain));
        assert!(levelled.contains(&Stage::ReplayGain));
        assert!(!levelled.contains(&Stage::Volume));
    }

    #[test]
    fn a_narrowing_is_rounded_only_into_an_integer_word() {
        let undithered = EngineConfig {
            dither: resonate_dsp::DitherKind::None,
            ..EngineConfig::default()
        };

        let into_float = stages_of(
            &dac(SampleRate::HZ_48000, SampleFormat::F32),
            &undithered,
            AppliedGain::default(),
        );
        let into_sixteen_bits = Stages::of(&plan_output(
            Decoded::samples(StreamSpec::new(
                SampleRate::HZ_48000,
                ChannelLayout::Stereo,
                SampleFormat::S24,
            )),
            &dac(SampleRate::HZ_48000, SampleFormat::S16),
            &undithered,
            AppliedGain::default(),
        ));

        assert_eq!(into_float, [Stage::Resample, Stage::TruePeak]);
        assert!(into_sixteen_bits.runs(Stage::Rounding));
        assert!(!into_sixteen_bits.runs(Stage::Dither));
    }

    #[test]
    fn a_remix_through_a_fold_names_the_layout_it_folded_through_and_a_direct_one_names_none() {
        let sink = dac(SampleRate::HZ_44100, SampleFormat::S16);
        let folding = |fold| EngineConfig {
            channel_fold: fold,
            ..EngineConfig::default()
        };
        let surround = StreamSpec::new(
            SampleRate::HZ_44100,
            ChannelLayout::Surround51,
            SampleFormat::S16,
        );

        let through_mono = Stages::of(&plan_output(
            Decoded::samples(cd()),
            &sink,
            &folding(ChannelFold::Mono),
            AppliedGain::default(),
        ));
        let to_the_pair = Stages::of(&plan_output(
            Decoded::samples(surround),
            &sink,
            &folding(ChannelFold::Stereo),
            AppliedGain::default(),
        ));
        let unfolded = Stages::of(&plan_output(
            Decoded::samples(cd()),
            &sink,
            &folding(ChannelFold::Stereo),
            AppliedGain::default(),
        ));

        assert!(through_mono.runs(Stage::Remix));
        assert_eq!(through_mono.folded_through(), Some(ChannelLayout::Mono));
        assert!(to_the_pair.runs(Stage::Remix));
        assert_eq!(to_the_pair.folded_through(), None);
        assert!(!unfolded.runs(Stage::Remix));
        assert_eq!(unfolded.folded_through(), None);
    }

    #[test]
    fn stages_gathered_in_any_order_are_told_in_the_chains() {
        let gathered = [Stage::Dither, Stage::Remix, Stage::Equaliser]
            .into_iter()
            .collect::<Stages>();

        assert!(gathered.runs(Stage::Remix));
        assert!(!gathered.runs(Stage::Resample));
        assert_eq!(
            gathered.in_order().collect::<Vec<_>>(),
            [Stage::Remix, Stage::Equaliser, Stage::Dither]
        );
        assert_eq!(gathered.folded_through(), None);
        assert_eq!(Stages::NONE.in_order().count(), 0);
    }

    #[test]
    fn a_balanced_stream_names_the_stage_in_order_and_carries_what_is_in_force() {
        let sink = dac(SampleRate::HZ_44100, SampleFormat::S16);
        let config = EngineConfig {
            balance: resonate_core::Balance::clamped(-40),
            channel_swap: resonate_core::ChannelSwap::Swapped,
            polarity: resonate_core::Polarity::InvertRight,
            ..EngineConfig::default()
        };

        let stages = Stages::of(&plan_output(
            Decoded::samples(cd()),
            &sink,
            &config,
            AppliedGain::default(),
        ));

        assert!(stages.runs(Stage::Balance));
        assert_eq!(
            stages.balance(),
            Some(BalanceConfig {
                balance: config.balance,
                swap: config.channel_swap,
                polarity: config.polarity,
            })
        );
        assert_eq!(
            stages.in_order().collect::<Vec<_>>(),
            [Stage::Balance, Stage::TruePeak, Stage::Dither]
        );
    }
}
