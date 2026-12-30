use std::{sync::Arc, time::Duration};

use resonate_core::eq::Profile;
use resonate_engine::{
    Balance, ChannelSwap, Command, Crossfeed, Equalisation, FilterPhase, PreviousRestarts, Quality,
    ReplayGainMode, Restoration, SkipUnderRepeat, SmartShuffle, Until,
};

use crate::{
    Error, Result,
    equaliser::{EqualiserCurve, lifts_within_the_bound},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum GainMode {
    #[default]
    Off,
    Track,
    Album,
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum ResamplingQuality {
    LowLatency,
    Balanced,
    #[default]
    High,
    VeryHigh,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum ResamplingPhase {
    #[default]
    Linear,
    Intermediate,
    Minimum,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum CrossfeedLevel {
    #[default]
    Off,
    Light,
    Moderate,
    Strong,
}

impl From<CrossfeedLevel> for Crossfeed {
    fn from(level: CrossfeedLevel) -> Self {
        match level {
            CrossfeedLevel::Off => Self::Off,
            CrossfeedLevel::Light => Self::Light,
            CrossfeedLevel::Moderate => Self::Moderate,
            CrossfeedLevel::Strong => Self::Strong,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum ChannelFold {
    #[default]
    Source,
    Stereo,
    Mono,
}

impl From<ChannelFold> for resonate_engine::ChannelFold {
    fn from(fold: ChannelFold) -> Self {
        match fold {
            ChannelFold::Source => Self::Source,
            ChannelFold::Stereo => Self::Stereo,
            ChannelFold::Mono => Self::Mono,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Polarity {
    #[default]
    Normal,
    InvertLeft,
    InvertRight,
    InvertBoth,
}

impl From<Polarity> for resonate_engine::Polarity {
    fn from(polarity: Polarity) -> Self {
        match polarity {
            Polarity::Normal => Self::Normal,
            Polarity::InvertLeft => Self::InvertLeft,
            Polarity::InvertRight => Self::InvertRight,
            Polarity::InvertBoth => Self::InvertBoth,
        }
    }
}

impl From<resonate_engine::Polarity> for Polarity {
    fn from(polarity: resonate_engine::Polarity) -> Self {
        match polarity {
            resonate_engine::Polarity::Normal => Self::Normal,
            resonate_engine::Polarity::InvertLeft => Self::InvertLeft,
            resonate_engine::Polarity::InvertRight => Self::InvertRight,
            resonate_engine::Polarity::InvertBoth => Self::InvertBoth,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum LossyRestoration {
    #[default]
    Off,
    Repair,
    Extend,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum ShuffleStyle {
    Random,
    #[default]
    Smart,
    Albums,
}

impl From<ShuffleStyle> for resonate_engine::ShuffleStyle {
    fn from(style: ShuffleStyle) -> Self {
        match style {
            ShuffleStyle::Random => Self::Random,
            ShuffleStyle::Smart => Self::Smart,
            ShuffleStyle::Albums => Self::Albums,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PlaybackPreferences {
    pub equaliser_enabled: bool,
    pub equaliser: EqualiserCurve,
    pub replay_gain: GainMode,
    pub quality: ResamplingQuality,
    pub phase: ResamplingPhase,
    pub true_peak: bool,
    pub restoration: LossyRestoration,
    pub buffer_ms: u32,
    pub dsd_like_pcm: bool,
    pub crossfeed: CrossfeedLevel,
    pub channel_fold: ChannelFold,
    pub balance: i8,
    pub swap_channels: bool,
    pub invert_polarity: Polarity,
    pub carries_the_queue_over: bool,
    pub skip_repeats_the_queue: bool,
    pub previous_restarts: bool,
    pub shuffle: ShuffleStyle,
    pub shuffle_spreads_artists: bool,
    pub shuffle_spreads_albums: bool,
    pub shuffle_fresh_first: bool,
}

impl Default for PlaybackPreferences {
    fn default() -> Self {
        Self {
            equaliser_enabled: false,
            equaliser: EqualiserCurve::default(),
            replay_gain: GainMode::default(),
            quality: ResamplingQuality::default(),
            phase: ResamplingPhase::default(),
            true_peak: true,
            restoration: LossyRestoration::default(),
            buffer_ms: 500,
            dsd_like_pcm: false,
            crossfeed: CrossfeedLevel::Off,
            channel_fold: ChannelFold::Source,
            balance: Balance::CENTER.hundredths(),
            swap_channels: false,
            invert_polarity: Polarity::Normal,
            carries_the_queue_over: true,
            skip_repeats_the_queue: true,
            previous_restarts: true,
            shuffle: ShuffleStyle::Smart,
            shuffle_spreads_artists: true,
            shuffle_spreads_albums: true,
            shuffle_fresh_first: true,
        }
    }
}

impl PlaybackPreferences {
    pub(crate) fn equalisation(&self, profile: Profile) -> Equalisation {
        Equalisation {
            enabled: self.equaliser_enabled,
            fallback: Some(Arc::new(profile)),
            ..Equalisation::default()
        }
    }

    fn skip_under_repeat(&self) -> SkipUnderRepeat {
        if self.skip_repeats_the_queue {
            SkipUnderRepeat::RepeatsTheQueue
        } else {
            SkipUnderRepeat::KeepsRepeatingTheTrack
        }
    }

    fn previous(&self) -> PreviousRestarts {
        if self.previous_restarts {
            PreviousRestarts::RestartsTheTrack
        } else {
            PreviousRestarts::AlwaysGoesBack
        }
    }

    fn smart_shuffle(&self) -> SmartShuffle {
        SmartShuffle {
            style: self.shuffle.into(),
            spreads_artists: self.shuffle_spreads_artists,
            spreads_albums: self.shuffle_spreads_albums,
            fresh_first: self.shuffle_fresh_first,
        }
    }

    pub(crate) fn behaviour(&self) -> [Command; 3] {
        [
            Command::SetSkipUnderRepeat(self.skip_under_repeat()),
            Command::SetPreviousRestarts(self.previous()),
            Command::SetSmartShuffle(self.smart_shuffle()),
        ]
    }

    pub(crate) fn commands(&self, previous: &Self) -> Result<Vec<Command>> {
        let profile = self.equaliser.profile()?;

        if self.equaliser.sounds_unlike(&previous.equaliser) {
            lifts_within_the_bound(&profile)?;
        }

        if !(50..=2000).contains(&self.buffer_ms) {
            return Err(Error::BufferRange {
                milliseconds: self.buffer_ms,
            });
        }

        let mut commands = Vec::new();

        if self.equaliser_enabled != previous.equaliser_enabled
            || self.equaliser.sounds_unlike(&previous.equaliser)
        {
            commands.push(Command::SetEqualisation(Arc::new(
                self.equalisation(profile),
            )));
        }

        if self.replay_gain != previous.replay_gain {
            commands.push(Command::SetReplayGain(match self.replay_gain {
                GainMode::Off => ReplayGainMode::Off,
                GainMode::Track => ReplayGainMode::Track,
                GainMode::Album => ReplayGainMode::Album,
                GainMode::Auto => ReplayGainMode::Auto,
            }));
        }

        if self.quality != previous.quality {
            commands.push(Command::SetQuality(match self.quality {
                ResamplingQuality::LowLatency => Quality::LowLatency,
                ResamplingQuality::Balanced => Quality::Balanced,
                ResamplingQuality::High => Quality::High,
                ResamplingQuality::VeryHigh => Quality::VeryHigh,
            }));
        }

        if self.phase != previous.phase {
            commands.push(Command::SetFilterPhase(match self.phase {
                ResamplingPhase::Linear => FilterPhase::Linear,
                ResamplingPhase::Intermediate => FilterPhase::Intermediate,
                ResamplingPhase::Minimum => FilterPhase::Minimum,
            }));
        }

        if self.true_peak != previous.true_peak {
            commands.push(Command::SetTruePeak(self.true_peak));
        }

        if self.restoration != previous.restoration {
            commands.push(Command::SetRestoration(match self.restoration {
                LossyRestoration::Off => Restoration::Off,
                LossyRestoration::Repair => Restoration::Repair,
                LossyRestoration::Extend => Restoration::Extend,
            }));
        }

        if self.buffer_ms != previous.buffer_ms {
            commands.push(Command::SetBuffer(Duration::from_millis(u64::from(
                self.buffer_ms,
            ))));
        }

        if self.dsd_like_pcm != previous.dsd_like_pcm {
            commands.push(Command::SetDsdLikePcm(self.dsd_like_pcm));
        }

        if self.crossfeed != previous.crossfeed {
            commands.push(Command::SetCrossfeed(self.crossfeed.into()));
        }

        if self.channel_fold != previous.channel_fold {
            commands.push(Command::SetChannelFold(self.channel_fold.into()));
        }

        let balance = Balance::clamped(self.balance);

        if balance != Balance::clamped(previous.balance) {
            commands.push(Command::SetBalance(balance));
        }

        if self.swap_channels != previous.swap_channels {
            commands.push(Command::SetChannelSwap(ChannelSwap::from_bool(
                self.swap_channels,
            )));
        }

        if self.invert_polarity != previous.invert_polarity {
            commands.push(Command::SetPolarity(self.invert_polarity.into()));
        }

        if self.skip_repeats_the_queue != previous.skip_repeats_the_queue {
            commands.push(Command::SetSkipUnderRepeat(self.skip_under_repeat()));
        }

        if self.previous_restarts != previous.previous_restarts {
            commands.push(Command::SetPreviousRestarts(self.previous()));
        }

        if self.smart_shuffle() != previous.smart_shuffle() {
            commands.push(Command::SetSmartShuffle(self.smart_shuffle()));
        }
        Ok(commands)
    }
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum SleepTimer {
    After { seconds: u32 },
    EndOfTrack,
    EndOfQueue,
}

impl From<SleepTimer> for Until {
    fn from(timer: SleepTimer) -> Self {
        match timer {
            SleepTimer::After { seconds } => Self::After(Duration::from_secs(u64::from(seconds))),
            SleepTimer::EndOfTrack => Self::EndOfTrack,
            SleepTimer::EndOfQueue => Self::EndOfQueue,
        }
    }
}

impl From<Until> for SleepTimer {
    fn from(until: Until) -> Self {
        match until {
            Until::After(delay) => Self::After {
                seconds: delay.as_secs().min(u64::from(u32::MAX)) as u32,
            },
            Until::EndOfTrack => Self::EndOfTrack,
            Until::EndOfQueue => Self::EndOfQueue,
        }
    }
}

#[uniffi::export]
pub fn default_playback_preferences() -> PlaybackPreferences {
    PlaybackPreferences::default()
}

#[cfg(test)]
mod tests {
    use resonate_core::{SampleRate, eq::BOOST_AT_MOST_DB};

    use super::*;
    use crate::equaliser::{EqualiserBand, EqualiserFilter, ten_band_curve};

    #[test]
    fn the_desktops_playback_choices_reach_the_engine_only_where_they_moved() {
        let previous = PlaybackPreferences::default();
        let mut preferences = previous.clone();

        preferences.previous_restarts = false;
        preferences.skip_repeats_the_queue = false;
        preferences.shuffle = ShuffleStyle::Albums;
        preferences.carries_the_queue_over = false;

        let unmoved = previous.commands(&previous).expect("no commands");
        let moved = preferences.commands(&previous).expect("commands");

        assert!(unmoved.is_empty());
        assert_eq!(
            moved,
            [
                Command::SetSkipUnderRepeat(SkipUnderRepeat::KeepsRepeatingTheTrack),
                Command::SetPreviousRestarts(PreviousRestarts::AlwaysGoesBack),
                Command::SetSmartShuffle(SmartShuffle {
                    style: resonate_engine::ShuffleStyle::Albums,
                    ..SmartShuffle::default()
                }),
            ]
        );
        assert_eq!(
            previous.behaviour()[2],
            Command::SetSmartShuffle(SmartShuffle::default())
        );
    }

    #[test]
    fn whether_the_queue_is_carried_over_is_kept_by_the_catalog_and_is_yes_until_said() {
        let catalog =
            crate::catalog::Catalog::open(std::path::Path::new(":memory:")).expect("a catalog");

        let at_first = catalog.carries_queues_over().expect("read");

        catalog.carry_queues_over(false).expect("kept");

        let after = catalog.carries_queues_over().expect("read");

        assert!(at_first);
        assert!(!after);
    }

    #[test]
    fn a_shaped_curve_reaches_the_engine_and_only_what_changed_is_sent() {
        let previous = PlaybackPreferences::default();
        let mut preferences = previous.clone();

        preferences.equaliser_enabled = true;
        preferences.equaliser = ten_band_curve(-6.0, vec![0.0, 0.0, 0.0, 0.0, 0.0, 6.0]);

        let profile = preferences.equaliser.profile().expect("a valid curve");

        assert!((profile.magnitude_db(1000.0, SampleRate::HZ_48000)).abs() < 0.01);
        assert!(profile.magnitude_db(100.0, SampleRate::HZ_48000) < -5.0);

        let commands = preferences.commands(&previous).expect("a curve edit");

        assert!(matches!(commands.as_slice(), [Command::SetEqualisation(_)]));
        assert!(
            preferences
                .commands(&preferences)
                .expect("an unchanged curve")
                .is_empty()
        );

        let mut renamed = preferences.clone();

        renamed.equaliser.name = "Renamed".into();

        assert!(
            renamed
                .commands(&preferences)
                .expect("a renamed curve")
                .is_empty()
        );
    }

    #[test]
    fn a_crossfeed_level_is_sent_once_and_survives_a_round_trip_of_every_level() {
        let previous = PlaybackPreferences::default();

        assert_eq!(previous.crossfeed, CrossfeedLevel::Off);

        for (level, engine) in [
            (CrossfeedLevel::Light, Crossfeed::Light),
            (CrossfeedLevel::Moderate, Crossfeed::Moderate),
            (CrossfeedLevel::Strong, Crossfeed::Strong),
        ] {
            let mut preferences = previous.clone();

            preferences.crossfeed = level;

            let commands = preferences.commands(&previous).expect("a level");

            assert!(matches!(
                commands.as_slice(),
                [Command::SetCrossfeed(sent)] if *sent == engine
            ));
            assert!(preferences.commands(&preferences).expect("same").is_empty());
            assert_eq!(preferences.clone(), preferences);
        }

        let mut back = previous.clone();

        back.crossfeed = CrossfeedLevel::Strong;

        let commands = previous.commands(&back).expect("switched off");

        assert!(matches!(
            commands.as_slice(),
            [Command::SetCrossfeed(Crossfeed::Off)]
        ));
    }

    #[test]
    fn a_channel_fold_is_sent_where_it_moved_and_reads_as_the_files_own_channels_until_chosen() {
        let previous = PlaybackPreferences::default();

        let unmoved = previous.commands(&previous).expect("no commands");

        assert_eq!(previous.channel_fold, ChannelFold::Source);
        assert!(unmoved.is_empty());

        for (fold, engine) in [
            (ChannelFold::Stereo, resonate_engine::ChannelFold::Stereo),
            (ChannelFold::Mono, resonate_engine::ChannelFold::Mono),
        ] {
            let preferences = PlaybackPreferences {
                channel_fold: fold,
                ..previous.clone()
            };

            let there = preferences.commands(&previous).expect("a fold");
            let back = previous.commands(&preferences).expect("unfolded");

            assert_eq!(there, [Command::SetChannelFold(engine)]);
            assert_eq!(
                back,
                [Command::SetChannelFold(
                    resonate_engine::ChannelFold::Source
                )]
            );
        }
    }

    #[test]
    fn balance_swap_and_polarity_are_sent_where_they_moved_and_read_neutral_until_chosen() {
        let previous = PlaybackPreferences::default();

        let unmoved = previous.commands(&previous).expect("no commands");

        assert_eq!(previous.balance, 0);
        assert!(!previous.swap_channels);
        assert_eq!(previous.invert_polarity, Polarity::Normal);
        assert!(unmoved.is_empty());

        let shifted = PlaybackPreferences {
            balance: -35,
            ..previous.clone()
        };

        assert_eq!(
            shifted.commands(&previous).expect("shifted"),
            [Command::SetBalance(Balance::clamped(-35))]
        );
        assert!(shifted.commands(&shifted).expect("same").is_empty());
        assert_eq!(
            previous.commands(&shifted).expect("centred"),
            [Command::SetBalance(Balance::CENTER)]
        );

        let past_edge = PlaybackPreferences {
            balance: 120,
            ..previous.clone()
        };
        let at_edge = PlaybackPreferences {
            balance: 100,
            ..previous.clone()
        };

        assert_eq!(
            past_edge.commands(&previous).expect("clamped"),
            [Command::SetBalance(Balance::RIGHT)]
        );
        assert!(past_edge.commands(&at_edge).expect("same edge").is_empty());

        let swapped = PlaybackPreferences {
            swap_channels: true,
            ..previous.clone()
        };

        assert_eq!(
            swapped.commands(&previous).expect("swapped"),
            [Command::SetChannelSwap(ChannelSwap::Swapped)]
        );
        assert!(swapped.commands(&swapped).expect("same").is_empty());
        assert_eq!(
            previous.commands(&swapped).expect("unswapped"),
            [Command::SetChannelSwap(ChannelSwap::Normal)]
        );

        for (polarity, engine) in [
            (Polarity::InvertLeft, resonate_engine::Polarity::InvertLeft),
            (
                Polarity::InvertRight,
                resonate_engine::Polarity::InvertRight,
            ),
            (Polarity::InvertBoth, resonate_engine::Polarity::InvertBoth),
        ] {
            let inverted = PlaybackPreferences {
                invert_polarity: polarity,
                ..previous.clone()
            };

            assert_eq!(
                inverted.commands(&previous).expect("inverted"),
                [Command::SetPolarity(engine)]
            );
            assert!(inverted.commands(&inverted).expect("same").is_empty());
            assert_eq!(
                previous.commands(&inverted).expect("restored"),
                [Command::SetPolarity(resonate_engine::Polarity::Normal)]
            );
        }
    }

    #[test]
    fn a_curve_of_any_shape_up_to_the_bound_is_sent_whole() {
        let previous = PlaybackPreferences::default();
        let mut preferences = previous.clone();

        preferences.equaliser.bands = (0..20)
            .map(|at| EqualiserBand {
                filter: EqualiserFilter::Peaking,
                frequency_hz: 40.0 * (at + 1) as f32,
                gain_db: 1.0,
                q: 2.0,
                channels: u8::MAX,
            })
            .collect();

        let commands = preferences.commands(&previous).expect("twenty bands");
        let [Command::SetEqualisation(equalisation)] = commands.as_slice() else {
            panic!("one equalisation command");
        };

        assert_eq!(
            equalisation
                .fallback
                .as_ref()
                .expect("one curve for every route")
                .bands()
                .len(),
            20
        );
    }

    #[test]
    fn an_edit_stacking_bands_past_the_lift_the_preamp_takes_back_is_refused() {
        let previous = PlaybackPreferences::default();
        let mut stacked = previous.clone();

        stacked.equaliser.bands = (0..4)
            .map(|_| EqualiserBand {
                filter: EqualiserFilter::Peaking,
                frequency_hz: 1000.0,
                gain_db: 24.0,
                q: 1.0,
                channels: u8::MAX,
            })
            .collect();

        let refused = stacked.commands(&previous);

        assert!(matches!(
            refused,
            Err(Error::ProfileTooLoud { peak_db }) if peak_db > f64::from(BOOST_AT_MOST_DB)
        ));

        stacked.equaliser.preamp_db = -24.0;
        stacked
            .equaliser
            .bands
            .iter_mut()
            .for_each(|band| band.gain_db = 6.0);

        assert!(stacked.commands(&previous).is_ok());
    }

    #[test]
    fn a_malformed_curve_is_refused_before_any_commands_are_sent() {
        let mut preferences = PlaybackPreferences::default();

        preferences.equaliser.bands.push(EqualiserBand {
            filter: EqualiserFilter::Peaking,
            frequency_hz: f32::NAN,
            gain_db: 0.0,
            q: 1.0,
            channels: u8::MAX,
        });
        preferences.buffer_ms = 100;

        assert!(matches!(
            preferences.commands(&PlaybackPreferences::default()),
            Err(Error::BandFrequency { band: 0, .. })
        ));

        preferences.equaliser.bands.clear();
        preferences.equaliser.preamp_db = f32::INFINITY;

        assert!(matches!(
            preferences.commands(&PlaybackPreferences::default()),
            Err(Error::PreampRange { .. })
        ));
    }
}
