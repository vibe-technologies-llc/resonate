use std::collections::BTreeMap;

use resonate_core::{ConfigKey, SetupName, Setups, Speakers, ZoneId};
use resonate_engine::{
    EngineConfig, NodeName, OutputSettings, OutputSetups, Processing, Room, Setup, SinkInfo,
};
use resonate_eq::Binding;

use crate::{Bindings, Setting};

pub type OutputSetup = Setup<Binding>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standard {
    pub processing: Processing,
    pub room: Room,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wearing {
    pub output: Option<NodeName>,
    pub setup: Option<SetupName>,
    pub room: Room,
}

impl Wearing {
    pub fn is_of(&self, target: &Target) -> bool {
        self.output == target.wearing.output && self.setup == target.wearing.setup
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub wearing: Wearing,
    pub processing: Processing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupsHeld {
    by_output: OutputSetups<Binding>,
    standard: Standard,
    standard_bindings: Bindings,
    worn: BTreeMap<ZoneId, Wearing>,
}

pub fn processing_published(settings: &OutputSettings) -> Processing {
    Processing {
        quality: settings.quality,
        filter_phase: settings.filter_phase,
        dither: settings.dither,
        noise_shaping: settings.noise_shaping,
        restoration: settings.restoration,
        crossfeed: settings.crossfeed,
        channel_fold: settings.channel_fold,
        balance: settings.balance,
        channel_swap: settings.channel_swap,
        polarity: settings.polarity,
        replay_gain: settings.replay_gain,
        levelling: settings.levelling,
    }
}

fn holds(key: ConfigKey) -> bool {
    matches!(
        key,
        ConfigKey::Quality
            | ConfigKey::FilterPhase
            | ConfigKey::Dither
            | ConfigKey::NoiseShaping
            | ConfigKey::RestoreLossy
            | ConfigKey::Crossfeed
            | ConfigKey::Channels
            | ConfigKey::Balance
            | ConfigKey::SwapChannels
            | ConfigKey::InvertPolarity
            | ConfigKey::ReplayGain
            | ConfigKey::ReplayGainPreAmp
            | ConfigKey::ReplayGainUntagged
            | ConfigKey::Convolution
            | ConfigKey::SpeakerAngle
            | ConfigKey::SpeakerElevation
            | ConfigKey::HeadYaw
    )
}

fn worn_into(setup: &mut OutputSetup, setting: &Setting) -> bool {
    let processing = &mut setup.processing;
    let speakers = &mut setup.room.speakers;

    match setting {
        Setting::Quality(quality) => processing.quality = *quality,
        Setting::FilterPhase(phase) => processing.filter_phase = *phase,
        Setting::Dither(dither) => processing.dither = *dither,
        Setting::NoiseShaping(shaping) => processing.noise_shaping = *shaping,
        Setting::Restoration(restoration) => processing.restoration = *restoration,
        Setting::Crossfeed(crossfeed) => processing.crossfeed = *crossfeed,
        Setting::ChannelFold(fold) => processing.channel_fold = *fold,
        Setting::Balance(balance) => processing.balance = *balance,
        Setting::ChannelSwap(swap) => processing.channel_swap = *swap,
        Setting::Polarity(polarity) => processing.polarity = *polarity,
        Setting::ReplayGain(mode) => processing.replay_gain = *mode,
        Setting::PreAmp(trim) => processing.levelling.pre_amp = *trim,
        Setting::Untagged(trim) => processing.levelling.untagged = *trim,
        Setting::Convolution(response) => setup.room.response.clone_from(response),
        Setting::SpeakerAngle(angle) => speakers.angle = *angle,
        Setting::SpeakerElevation(elevation) => speakers.elevation = *elevation,
        Setting::HeadYaw(yaw) => speakers.yaw = *yaw,
        Setting::EqualiserFor { binding, .. } => setup.equaliser.clone_from(binding),
        _ => return false,
    }
    true
}

fn put_back(setup: &mut OutputSetup, key: ConfigKey) {
    let built = Processing::of(&EngineConfig::default());
    let speakers = Speakers::default();

    match key {
        ConfigKey::Quality => setup.processing.quality = built.quality,
        ConfigKey::FilterPhase => setup.processing.filter_phase = built.filter_phase,
        ConfigKey::Dither => setup.processing.dither = built.dither,
        ConfigKey::NoiseShaping => setup.processing.noise_shaping = built.noise_shaping,
        ConfigKey::RestoreLossy => setup.processing.restoration = built.restoration,
        ConfigKey::Crossfeed => setup.processing.crossfeed = built.crossfeed,
        ConfigKey::Channels => setup.processing.channel_fold = built.channel_fold,
        ConfigKey::Balance => setup.processing.balance = built.balance,
        ConfigKey::SwapChannels => setup.processing.channel_swap = built.channel_swap,
        ConfigKey::InvertPolarity => setup.processing.polarity = built.polarity,
        ConfigKey::ReplayGain => setup.processing.replay_gain = built.replay_gain,
        ConfigKey::ReplayGainPreAmp => setup.processing.levelling.pre_amp = built.levelling.pre_amp,

        ConfigKey::ReplayGainUntagged => {
            setup.processing.levelling.untagged = built.levelling.untagged;
        }

        ConfigKey::Convolution => setup.room.response = None,
        ConfigKey::SpeakerAngle => setup.room.speakers.angle = speakers.angle,
        ConfigKey::SpeakerElevation => setup.room.speakers.elevation = speakers.elevation,
        ConfigKey::HeadYaw => setup.room.speakers.yaw = speakers.yaw,
        _ => {}
    }
}

impl Standard {
    fn hears(&mut self, setting: &Setting) {
        let mut setup = Setup {
            processing: self.processing,
            equaliser: None,
            room: self.room.clone(),
        };

        if worn_into(&mut setup, setting) {
            self.processing = setup.processing;
            self.room = setup.room;
        }
    }

    fn forgets(&mut self, key: ConfigKey) {
        let mut setup = Setup {
            processing: self.processing,
            equaliser: None,
            room: self.room.clone(),
        };

        put_back(&mut setup, key);
        self.processing = setup.processing;
        self.room = setup.room;
    }
}

impl SetupsHeld {
    pub fn new(
        by_output: OutputSetups<Binding>,
        standard: Standard,
        standard_bindings: Bindings,
    ) -> Self {
        Self {
            by_output,
            standard,
            standard_bindings,
            worn: BTreeMap::new(),
        }
    }

    pub const fn standard(&self) -> &Standard {
        &self.standard
    }

    pub fn owner_of(&self, sink: &SinkInfo) -> NodeName {
        self.by_output.owner_of(sink).clone()
    }

    pub fn of(&self, output: &NodeName) -> Option<&Setups<OutputSetup>> {
        self.by_output.of(output)
    }

    pub fn chosen_for(&self, output: &NodeName) -> Option<&SetupName> {
        self.by_output.chosen_for(output).map(|(name, _)| name)
    }

    pub fn standard_of(&self, output: Option<&NodeName>) -> OutputSetup {
        Setup {
            processing: self.standard.processing,
            equaliser: self.standard_bindings.named(output).cloned(),
            room: self.standard.room.clone(),
        }
    }

    pub fn in_force_for(&self, output: &NodeName) -> OutputSetup {
        self.by_output.chosen_for(output).map_or_else(
            || self.standard_of(Some(output)),
            |(_, setup)| setup.clone(),
        )
    }

    pub fn target(&self, output: Option<&NodeName>) -> Target {
        let (setup, in_force) = match output {
            Some(output) => (self.chosen_for(output).cloned(), self.in_force_for(output)),
            None => (None, self.standard_of(None)),
        };

        Target {
            wearing: Wearing {
                output: output.cloned(),
                setup,
                room: in_force.room,
            },
            processing: in_force.processing,
        }
    }

    pub fn worn_by(&self, zone: ZoneId, started_on: Option<&NodeName>) -> Wearing {
        self.worn
            .get(&zone)
            .cloned()
            .unwrap_or_else(|| self.target(started_on).wearing)
    }

    pub fn wear(&mut self, zone: ZoneId, wearing: Wearing) {
        self.worn.insert(zone, wearing);
    }

    pub fn let_go_of(&mut self, zone: ZoneId) {
        self.worn.remove(&zone);
    }

    fn rooms_followed(&mut self) {
        let rooms: Vec<(ZoneId, Room)> = self
            .worn
            .iter()
            .filter_map(|(zone, wearing)| {
                let target = self.target(wearing.output.as_ref());

                wearing
                    .is_of(&target)
                    .then_some((*zone, target.wearing.room))
            })
            .collect();

        for (zone, room) in rooms {
            if let Some(wearing) = self.worn.get_mut(&zone) {
                wearing.room = room;
            }
        }
    }

    pub fn bindings_in_force(&self) -> Bindings {
        let mut in_force = self.standard_bindings.clone();

        for (output, setup) in self.by_output.chosen() {
            in_force.bind(Some(output), setup.equaliser.clone());
        }
        in_force
    }

    pub fn follow_the_bindings(&mut self, standard: Bindings) {
        self.standard_bindings = standard;
    }

    pub fn switch_the_equaliser(&mut self, on: bool) {
        self.standard_bindings.enabled = on;
    }

    fn setups_of(&self, output: &NodeName) -> Setups<OutputSetup> {
        self.by_output.of(output).cloned().unwrap_or_default()
    }

    fn written(&mut self, output: &NodeName, setups: Setups<OutputSetup>) -> Setting {
        self.by_output.put(output.clone(), setups.clone());
        Setting::OutputSetupsFor {
            sink: output.clone(),
            setups,
        }
    }

    pub fn keep_as_new(
        &mut self,
        output: &NodeName,
        name: SetupName,
        setup: OutputSetup,
    ) -> resonate_core::Result<Setting> {
        let mut setups = self.setups_of(output);

        setups.add(name.clone(), setup)?;
        setups.choose(Some(&name))?;
        Ok(self.written(output, setups))
    }

    pub fn rename(
        &mut self,
        output: &NodeName,
        from: &SetupName,
        to: SetupName,
    ) -> resonate_core::Result<Setting> {
        let mut setups = self.setups_of(output);

        setups.rename(from, to)?;
        Ok(self.written(output, setups))
    }

    pub fn forget(
        &mut self,
        output: &NodeName,
        name: &SetupName,
    ) -> resonate_core::Result<Setting> {
        let mut setups = self.setups_of(output);

        setups.forget(name)?;
        Ok(self.written(output, setups))
    }

    pub fn choose(
        &mut self,
        output: &NodeName,
        name: Option<&SetupName>,
    ) -> resonate_core::Result<Setting> {
        let mut setups = self.setups_of(output);

        setups.choose(name)?;
        Ok(self.written(output, setups))
    }

    pub fn stored(&mut self, in_use: Option<&NodeName>, setting: &Setting) -> Setting {
        let output = match setting {
            Setting::EqualiserFor { sink, .. } => Some(sink),
            other if holds(other.key()) => in_use,
            _ => None,
        };
        let chosen = output.and_then(|output| {
            let mut setups = self.by_output.of(output)?.clone();

            let setup = setups.chosen_mut()?;

            worn_into(setup, setting).then(|| (output.clone(), setups))
        });

        let written = match chosen {
            Some((output, setups)) => self.written(&output, setups),

            None => {
                match setting {
                    Setting::EqualiserFor { sink, binding } => {
                        self.standard_bindings.bind(Some(sink), binding.clone());
                    }

                    Setting::EqualiserProfile(binding) => {
                        self.standard_bindings.bind(None, binding.clone());
                    }

                    other => self.standard.hears(other),
                }
                setting.clone()
            }
        };

        self.rooms_followed();
        written
    }

    pub fn forgotten(&mut self, in_use: Option<&NodeName>, key: ConfigKey) -> Option<Setting> {
        if !holds(key) {
            return None;
        }

        let chosen = in_use.and_then(|output| {
            let mut setups = self.by_output.of(output)?.clone();

            put_back(setups.chosen_mut()?, key);
            Some((output.clone(), setups))
        });

        let written = match chosen {
            Some((output, setups)) => Some(self.written(&output, setups)),

            None => {
                self.standard.forgets(key);
                None
            }
        };

        self.rooms_followed();
        written
    }

    pub fn names_of(&self, output: &NodeName) -> Vec<SetupName> {
        self.by_output
            .of(output)
            .map(|setups| setups.names().cloned().collect())
            .unwrap_or_default()
    }

    pub fn chosen_names(&self) -> BTreeMap<NodeName, SetupName> {
        self.by_output
            .outputs()
            .filter_map(|(output, setups)| {
                setups
                    .chosen_name()
                    .map(|name| (output.clone(), name.clone()))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use resonate_core::Error;
    use resonate_engine::{Command, Crossfeed, DitherKind, Quality, ReplayGainMode};
    use resonate_eq::ProfileName;

    use super::*;

    const DAC: &str = "alsa_output.usb-dac";

    fn named(name: &str) -> SetupName {
        SetupName::new(name).expect("a name")
    }

    fn profile(name: &str) -> Binding {
        Binding::Profile(ProfileName::new(name).expect("a profile name"))
    }

    fn held() -> SetupsHeld {
        let mut standard_bindings = Bindings {
            enabled: true,
            ..Bindings::default()
        };

        standard_bindings.bind(Some(&NodeName::new(DAC)), Some(profile("HD 650")));
        SetupsHeld::new(
            OutputSetups::default(),
            Standard {
                processing: Processing {
                    crossfeed: Crossfeed::Moderate,
                    ..Processing::default()
                },
                room: Room::default(),
            },
            standard_bindings,
        )
    }

    fn speakers() -> OutputSetup {
        Setup {
            processing: Processing {
                quality: Quality::VeryHigh,
                crossfeed: Crossfeed::Off,
                replay_gain: ReplayGainMode::Album,
                ..Processing::default()
            },
            equaliser: Some(profile("Room curve")),
            room: Room {
                response: Some(PathBuf::from("/music/room.wav")),
                speakers: Speakers::default(),
            },
        }
    }

    #[test]
    fn a_second_setup_kept_for_a_device_is_chosen_and_worn_and_the_standard_one_is_kept_apart() {
        let mut held = held();
        let dac = NodeName::new(DAC);

        let before = held.target(Some(&dac));
        let written = held
            .keep_as_new(&dac, named("Speakers"), speakers())
            .expect("kept");
        let after = held.target(Some(&dac));
        let bindings = held.bindings_in_force();

        assert_eq!(before.wearing.setup, None);
        assert_eq!(before.processing.crossfeed, Crossfeed::Moderate);
        assert!(matches!(
            written,
            Setting::OutputSetupsFor { ref sink, ref setups }
                if *sink == dac && setups.chosen_name() == Some(&named("Speakers"))
        ));
        assert_eq!(after.wearing.setup, Some(named("Speakers")));
        assert_eq!(
            after.wearing.room.response,
            Some(PathBuf::from("/music/room.wav"))
        );
        assert_eq!(bindings.named(Some(&dac)), Some(&profile("Room curve")));
        assert_eq!(
            after.processing.commands_from(before.processing),
            [
                Command::SetQuality(Quality::VeryHigh),
                Command::SetCrossfeed(Crossfeed::Off),
                Command::SetReplayGain(ReplayGainMode::Album),
            ]
        );

        held.choose(&dac, None).expect("the standard one");

        let back = held.target(Some(&dac));

        assert_eq!(back, before);
        assert_eq!(
            held.bindings_in_force().named(Some(&dac)),
            Some(&profile("HD 650"))
        );
    }

    #[test]
    fn a_setting_changed_while_a_named_setup_is_chosen_is_kept_in_it_and_the_standard_is_left_alone()
     {
        let mut held = held();
        let dac = NodeName::new(DAC);
        let other = NodeName::new("alsa_output.speakers");

        held.keep_as_new(&dac, named("Speakers"), speakers())
            .expect("kept");

        let redirected = held.stored(Some(&dac), &Setting::Dither(DitherKind::None));
        let elsewhere = held.stored(Some(&other), &Setting::Dither(DitherKind::Rectangular));
        let unheld = held.stored(Some(&dac), &Setting::TruePeak(false));
        let bound = held.stored(
            Some(&other),
            &Setting::EqualiserFor {
                sink: dac.clone(),
                binding: Some(Binding::Own),
            },
        );
        let reset = held.forgotten(Some(&dac), ConfigKey::Dither);

        assert!(matches!(redirected, Setting::OutputSetupsFor { .. }));
        assert_eq!(elsewhere, Setting::Dither(DitherKind::Rectangular));
        assert_eq!(unheld, Setting::TruePeak(false));
        assert!(matches!(bound, Setting::OutputSetupsFor { ref sink, .. } if *sink == dac));
        assert!(matches!(reset, Some(Setting::OutputSetupsFor { .. })));
        assert_eq!(
            held.target(Some(&dac)).processing.dither,
            DitherKind::default()
        );
        assert_eq!(held.standard().processing.dither, DitherKind::Rectangular);
        assert_eq!(
            held.bindings_in_force().named(Some(&dac)),
            Some(&Binding::Own)
        );
        assert_eq!(
            held.standard_of(Some(&dac)).equaliser,
            Some(profile("HD 650"))
        );
        assert_eq!(held.forgotten(Some(&other), ConfigKey::Dither), None);
        assert_eq!(held.standard().processing.dither, DitherKind::default());
    }

    #[test]
    fn a_setup_renamed_stays_chosen_and_one_forgotten_leaves_the_standard_one_in_force() {
        let mut held = held();
        let dac = NodeName::new(DAC);

        held.keep_as_new(&dac, named("Speakers"), speakers())
            .expect("kept");
        held.rename(&dac, &named("Speakers"), named("Desk"))
            .expect("renamed");

        let refused = held.keep_as_new(&dac, named("desk"), speakers());

        assert_eq!(held.chosen_for(&dac), Some(&named("Desk")));
        assert_eq!(refused, Err(Error::SetupNameTaken));

        let written = held.forget(&dac, &named("Desk")).expect("forgotten");

        assert!(matches!(
            written,
            Setting::OutputSetupsFor { ref setups, .. } if setups.is_empty()
        ));
        assert_eq!(held.chosen_for(&dac), None);
        assert!(held.of(&dac).is_none());
        assert_eq!(
            held.target(Some(&dac)).processing,
            held.standard().processing
        );
    }
}
