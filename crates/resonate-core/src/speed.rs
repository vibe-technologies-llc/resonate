use crate::SampleRate;

const HUNDREDTHS_A_TIME: u16 = 100;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct Speed(u16);

impl Speed {
    pub const NORMAL: Self = Self(HUNDREDTHS_A_TIME);
    pub const SLOWEST: Self = Self(50);
    pub const FASTEST: Self = Self(200);
    pub const STEPS: [Self; 9] = [
        Self(50),
        Self(75),
        Self(90),
        Self(100),
        Self(110),
        Self(125),
        Self(150),
        Self(175),
        Self(200),
    ];
    pub const PRESETS: [Self; 7] = [
        Self(50),
        Self(75),
        Self(100),
        Self(125),
        Self(150),
        Self(175),
        Self(200),
    ];

    pub const fn from_hundredths(hundredths: u16) -> Option<Self> {
        if hundredths < Self::SLOWEST.0 || hundredths > Self::FASTEST.0 {
            return None;
        }
        Some(Self(hundredths))
    }

    pub const fn clamped(hundredths: u16) -> Self {
        if hundredths < Self::SLOWEST.0 {
            Self::SLOWEST
        } else if hundredths > Self::FASTEST.0 {
            Self::FASTEST
        } else {
            Self(hundredths)
        }
    }

    pub fn from_rate(rate: f64) -> Option<Self> {
        let hundredths = (rate * f64::from(HUNDREDTHS_A_TIME)).round();

        if !hundredths.is_finite() || hundredths < 0.0 || hundredths > f64::from(u16::MAX) {
            return None;
        }
        Self::from_hundredths(hundredths as u16)
    }

    pub const fn hundredths(self) -> u16 {
        self.0
    }

    pub fn rate(self) -> f64 {
        f64::from(self.0) / f64::from(HUNDREDTHS_A_TIME)
    }

    pub const fn is_normal(self) -> bool {
        self.0 == HUNDREDTHS_A_TIME
    }

    pub fn faster(self) -> Self {
        Self::STEPS
            .into_iter()
            .find(|step| *step > self)
            .unwrap_or(Self::FASTEST)
    }

    pub fn slower(self) -> Self {
        Self::STEPS
            .into_iter()
            .rev()
            .find(|step| *step < self)
            .unwrap_or(Self::SLOWEST)
    }

    pub fn applied_to(self, rate: SampleRate) -> Option<SampleRate> {
        let hz = u64::from(rate.hz()) * u64::from(self.0);
        let halfway = u64::from(HUNDREDTHS_A_TIME / 2);

        let paced = (hz + halfway) / u64::from(HUNDREDTHS_A_TIME);

        SampleRate::new(u32::try_from(paced).ok()?).ok()
    }
}

impl Default for Speed {
    fn default() -> Self {
        Self::NORMAL
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum SpeedPitch {
    #[default]
    Kept,
    Tape,
}

impl SpeedPitch {
    pub const ALL: [Self; 2] = [Self::Kept, Self::Tape];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Kept => "kept",
            Self::Tape => "tape",
        }
    }

    pub fn parse(spelt: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|pitch| pitch.as_str().eq_ignore_ascii_case(spelt.trim()))
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct PlaybackSpeed {
    pub speed: Speed,
    pub pitch: SpeedPitch,
}

impl PlaybackSpeed {
    pub const NORMAL: Self = Self {
        speed: Speed::NORMAL,
        pitch: SpeedPitch::Kept,
    };

    pub const fn is_normal(self) -> bool {
        self.speed.is_normal()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_presets_are_steps_and_a_hundredths_past_either_end_is_held_to_it() {
        assert!(
            Speed::PRESETS
                .iter()
                .all(|preset| Speed::STEPS.contains(preset))
        );
        assert!(Speed::PRESETS.contains(&Speed::NORMAL));
        assert_eq!(Speed::clamped(10), Speed::SLOWEST);
        assert_eq!(Speed::clamped(500), Speed::FASTEST);
        assert_eq!(Speed::clamped(135).hundredths(), 135);
    }

    #[test]
    fn a_speed_is_held_to_half_to_twice_and_read_to_the_hundredth() {
        assert_eq!(Speed::from_rate(1.0), Some(Speed::NORMAL));
        assert_eq!(Speed::from_rate(0.5), Some(Speed::SLOWEST));
        assert_eq!(Speed::from_rate(2.0), Some(Speed::FASTEST));
        assert_eq!(Speed::from_rate(1.254).map(Speed::hundredths), Some(125));
        assert_eq!(Speed::from_rate(0.49), None);
        assert_eq!(Speed::from_rate(2.01), None);
        assert_eq!(Speed::from_rate(f64::NAN), None);
        assert_eq!(Speed::from_rate(-1.0), None);
        assert_eq!(Speed::from_hundredths(201), None);
    }

    #[test]
    fn faster_and_slower_walk_the_steps_and_stop_at_either_end() {
        let between = Speed::from_hundredths(130).expect("in range");

        assert_eq!(Speed::NORMAL.faster().hundredths(), 110);
        assert_eq!(Speed::NORMAL.slower().hundredths(), 90);
        assert_eq!(between.faster().hundredths(), 150);
        assert_eq!(between.slower().hundredths(), 125);
        assert_eq!(Speed::FASTEST.faster(), Speed::FASTEST);
        assert_eq!(Speed::SLOWEST.slower(), Speed::SLOWEST);
    }

    #[test]
    fn a_speed_applied_to_a_rate_rounds_to_the_nearest_hertz_and_refuses_one_no_stream_holds() {
        let quicker = Speed::from_hundredths(110).expect("in range");

        assert_eq!(
            quicker.applied_to(SampleRate::HZ_44100).map(SampleRate::hz),
            Some(48_510)
        );
        assert_eq!(
            Speed::FASTEST
                .applied_to(SampleRate::HZ_22050)
                .map(SampleRate::hz),
            Some(44_100)
        );
        assert_eq!(Speed::SLOWEST.applied_to(SampleRate::HZ_8000), None);
    }

    #[test]
    fn the_pitch_reads_back_what_it_writes() {
        for pitch in SpeedPitch::ALL {
            assert_eq!(SpeedPitch::parse(pitch.as_str()), Some(pitch));
        }

        assert_eq!(SpeedPitch::parse(" Tape "), Some(SpeedPitch::Tape));
        assert_eq!(SpeedPitch::parse("chipmunk"), None);
    }
}
