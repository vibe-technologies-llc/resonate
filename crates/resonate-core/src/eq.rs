use std::{
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
    sync::{Arc, OnceLock},
};

use crate::{ChannelLayout, ChannelPosition, Error, Result, SampleRate, words};

pub const MAX_BANDS: usize = 32;
pub const BOOST_AT_MOST_DB: f32 = 24.0;

const CENTIHERTZ_PER_HERTZ: f64 = 100.0;
const MILLI_DECIBELS_PER_DECIBEL: f64 = 1_000.0;
const MILLI_PER_UNIT: f64 = 1_000.0;

pub const RESPONSE_FROM_HZ: f64 = 20.0;
pub const RESPONSE_TO_HZ: f64 = 20_000.0;

const WEIGHED_POINTS: usize = 512;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct Frequency(u32);

impl Frequency {
    pub const LOWEST_CENTIHERTZ: u32 = 100;
    pub const HIGHEST_CENTIHERTZ: u32 = 4_000_000;

    pub const LOWEST: Self = Self(Self::LOWEST_CENTIHERTZ);
    pub const HIGHEST: Self = Self(Self::HIGHEST_CENTIHERTZ);

    pub const fn from_centihertz(centihertz: u32) -> Result<Self> {
        if centihertz < Self::LOWEST_CENTIHERTZ || centihertz > Self::HIGHEST_CENTIHERTZ {
            return Err(Error::BandFrequencyOutOfRange(centihertz));
        }
        Ok(Self(centihertz))
    }

    pub fn from_hertz(hertz: f64) -> Result<Self> {
        if !hertz.is_finite() || hertz < 0.0 {
            return Err(Error::BandFrequencyOutOfRange(0));
        }

        let centihertz = (hertz * CENTIHERTZ_PER_HERTZ).round();

        if centihertz > f64::from(Self::HIGHEST_CENTIHERTZ) {
            return Err(Error::BandFrequencyOutOfRange(Self::HIGHEST_CENTIHERTZ + 1));
        }
        Self::from_centihertz(centihertz as u32)
    }

    pub const fn centihertz(self) -> u32 {
        self.0
    }

    pub fn hertz(self) -> f64 {
        f64::from(self.0) / CENTIHERTZ_PER_HERTZ
    }

    pub fn is_under_nyquist(self, rate: SampleRate) -> bool {
        self.hertz() * 2.0 < f64::from(rate.hz())
    }

    fn angle_at(self, rate: SampleRate) -> f64 {
        std::f64::consts::TAU * self.hertz() / f64::from(rate.hz())
    }
}

impl fmt::Display for Frequency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hertz = if self.0.is_multiple_of(100) {
            (self.0 / 100).to_string()
        } else {
            format!("{:.2}", self.hertz())
        };

        f.write_str(&words::eq::hertz(hertz))
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct BandGain(i32);

impl BandGain {
    pub const FLAT: Self = Self(0);
    pub const WIDEST_MILLI_DECIBELS: i32 = 40_000;

    pub const fn from_milli_decibels(milli_decibels: i32) -> Result<Self> {
        if milli_decibels < -Self::WIDEST_MILLI_DECIBELS
            || milli_decibels > Self::WIDEST_MILLI_DECIBELS
        {
            return Err(Error::BandGainOutOfRange(milli_decibels));
        }
        Ok(Self(milli_decibels))
    }

    pub fn from_decibels(decibels: f64) -> Result<Self> {
        if !decibels.is_finite() {
            return Err(Error::BandGainOutOfRange(Self::WIDEST_MILLI_DECIBELS + 1));
        }

        let milli_decibels = (decibels * MILLI_DECIBELS_PER_DECIBEL).round();

        if milli_decibels.abs() > f64::from(Self::WIDEST_MILLI_DECIBELS) {
            return Err(Error::BandGainOutOfRange(Self::WIDEST_MILLI_DECIBELS + 1));
        }
        Self::from_milli_decibels(milli_decibels as i32)
    }

    pub fn clamped(decibels: f64) -> Self {
        if decibels.is_nan() {
            return Self::FLAT;
        }

        let widest = f64::from(Self::WIDEST_MILLI_DECIBELS);
        Self(
            (decibels * MILLI_DECIBELS_PER_DECIBEL)
                .round()
                .clamp(-widest, widest) as i32,
        )
    }

    pub const fn milli_decibels(self) -> i32 {
        self.0
    }

    pub fn decibels(self) -> f64 {
        f64::from(self.0) / MILLI_DECIBELS_PER_DECIBEL
    }

    pub fn widest_decibels() -> f64 {
        f64::from(Self::WIDEST_MILLI_DECIBELS) / MILLI_DECIBELS_PER_DECIBEL
    }

    pub const fn is_flat(self) -> bool {
        self.0 == 0
    }
}

impl fmt::Display for BandGain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&words::eq::decibels(format!("{:+.1}", self.decibels())))
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct Q(u32);

impl Q {
    pub const NARROWEST_MILLI: u32 = 40_000;
    pub const WIDEST_MILLI: u32 = 100;

    pub const BUTTERWORTH: Self = Self(707);
    pub const THIRD_OCTAVE: Self = Self(4_318);

    pub const fn from_milli(milli: u32) -> Result<Self> {
        if milli < Self::WIDEST_MILLI || milli > Self::NARROWEST_MILLI {
            return Err(Error::BandQOutOfRange(milli));
        }
        Ok(Self(milli))
    }

    pub fn from_units(units: f64) -> Result<Self> {
        if !units.is_finite() || units < 0.0 {
            return Err(Error::BandQOutOfRange(0));
        }

        let milli = (units * MILLI_PER_UNIT).round();

        if milli > f64::from(Self::NARROWEST_MILLI) {
            return Err(Error::BandQOutOfRange(Self::NARROWEST_MILLI + 1));
        }
        Self::from_milli(milli as u32)
    }

    pub const fn milli(self) -> u32 {
        self.0
    }

    pub fn units(self) -> f64 {
        f64::from(self.0) / MILLI_PER_UNIT
    }
}

impl Default for Q {
    fn default() -> Self {
        Self::BUTTERWORTH
    }
}

impl fmt::Display for Q {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.2}", self.units())
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct SpeakerAngle(u8);

impl SpeakerAngle {
    pub const NARROWEST_DEGREES: u8 = 5;
    pub const WIDEST_DEGREES: u8 = 90;

    pub const STANDARD: Self = Self(30);

    pub const fn from_degrees(degrees: u8) -> Result<Self> {
        if degrees < Self::NARROWEST_DEGREES || degrees > Self::WIDEST_DEGREES {
            return Err(Error::SpeakerAngleOutOfRange(degrees as u16));
        }
        Ok(Self(degrees))
    }

    pub const fn degrees(self) -> u8 {
        self.0
    }
}

impl Default for SpeakerAngle {
    fn default() -> Self {
        Self::STANDARD
    }
}

impl fmt::Display for SpeakerAngle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct SpeakerElevation(i8);

impl SpeakerElevation {
    pub const LOWEST_DEGREES: i8 = -30;
    pub const HIGHEST_DEGREES: i8 = 60;

    pub const LEVEL: Self = Self(0);

    pub const fn from_degrees(degrees: i16) -> Result<Self> {
        if degrees < Self::LOWEST_DEGREES as i16 || degrees > Self::HIGHEST_DEGREES as i16 {
            return Err(Error::SpeakerElevationOutOfRange(degrees));
        }
        Ok(Self(degrees as i8))
    }

    pub const fn degrees(self) -> i8 {
        self.0
    }
}

impl Default for SpeakerElevation {
    fn default() -> Self {
        Self::LEVEL
    }
}

impl fmt::Display for SpeakerElevation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct HeadYaw(i8);

impl HeadYaw {
    pub const RIGHTMOST_DEGREES: i8 = -90;
    pub const LEFTMOST_DEGREES: i8 = 90;

    pub const AHEAD: Self = Self(0);

    pub const fn from_degrees(degrees: i16) -> Result<Self> {
        if degrees < Self::RIGHTMOST_DEGREES as i16 || degrees > Self::LEFTMOST_DEGREES as i16 {
            return Err(Error::HeadYawOutOfRange(degrees));
        }
        Ok(Self(degrees as i8))
    }

    pub const fn degrees(self) -> i8 {
        self.0
    }
}

impl Default for HeadYaw {
    fn default() -> Self {
        Self::AHEAD
    }
}

impl fmt::Display for HeadYaw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Speakers {
    pub angle: SpeakerAngle,
    pub elevation: SpeakerElevation,
    pub yaw: HeadYaw,
}

impl Speakers {
    pub const STANDARD: Self = Self {
        angle: SpeakerAngle::STANDARD,
        elevation: SpeakerElevation::LEVEL,
        yaw: HeadYaw::AHEAD,
    };

    pub const fn at(angle: SpeakerAngle) -> Self {
        Self {
            angle,
            elevation: SpeakerElevation::LEVEL,
            yaw: HeadYaw::AHEAD,
        }
    }

    pub const fn raised_to(self, elevation: SpeakerElevation) -> Self {
        Self { elevation, ..self }
    }

    pub const fn turned_to(self, yaw: HeadYaw) -> Self {
        Self { yaw, ..self }
    }
}

impl From<SpeakerAngle> for Speakers {
    fn from(angle: SpeakerAngle) -> Self {
        Self::at(angle)
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct Preamp(i32);

impl Preamp {
    pub const NONE: Self = Self(0);

    pub const fn from_milli_decibels(milli_decibels: i32) -> Result<Self> {
        if milli_decibels < -BandGain::WIDEST_MILLI_DECIBELS
            || milli_decibels > BandGain::WIDEST_MILLI_DECIBELS
        {
            return Err(Error::PreampOutOfRange(milli_decibels));
        }
        Ok(Self(milli_decibels))
    }

    pub fn from_decibels(decibels: f64) -> Result<Self> {
        Self::from_milli_decibels(BandGain::from_decibels(decibels)?.milli_decibels())
    }

    pub const fn milli_decibels(self) -> i32 {
        self.0
    }

    pub fn decibels(self) -> f64 {
        f64::from(self.0) / MILLI_DECIBELS_PER_DECIBEL
    }

    pub const fn is_none(self) -> bool {
        self.0 == 0
    }

    pub fn amplitude(self) -> f64 {
        10.0_f64.powf(self.decibels() / 20.0)
    }

    pub fn holding_under_full_scale(peak_db: f64) -> Self {
        if !peak_db.is_finite() || peak_db <= 0.0 {
            return Self::NONE;
        }

        let deepest = -f64::from(BandGain::WIDEST_MILLI_DECIBELS) / MILLI_DECIBELS_PER_DECIBEL;
        Self::from_decibels((-peak_db).max(deepest)).unwrap_or(Self::NONE)
    }
}

impl fmt::Display for Preamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&words::eq::decibels(format!("{:+.1}", self.decibels())))
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum BandKind {
    #[default]
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    Notch,
    BandPass,
    AllPass,
}

impl BandKind {
    pub const ALL: [Self; 8] = [
        Self::Peaking,
        Self::LowShelf,
        Self::HighShelf,
        Self::LowPass,
        Self::HighPass,
        Self::Notch,
        Self::BandPass,
        Self::AllPass,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Peaking => "peaking",
            Self::LowShelf => "low-shelf",
            Self::HighShelf => "high-shelf",
            Self::LowPass => "low-pass",
            Self::HighPass => "high-pass",
            Self::Notch => "notch",
            Self::BandPass => "band-pass",
            Self::AllPass => "all-pass",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Peaking => words::eq::peak(),
            Self::LowShelf => words::eq::low_shelf(),
            Self::HighShelf => words::eq::high_shelf(),
            Self::LowPass => words::eq::low_pass(),
            Self::HighPass => words::eq::high_pass(),
            Self::Notch => words::eq::notch(),
            Self::BandPass => words::eq::band_pass(),
            Self::AllPass => words::eq::all_pass(),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    pub const fn uses_gain(self) -> bool {
        matches!(self, Self::Peaking | Self::LowShelf | Self::HighShelf)
    }
}

impl fmt::Display for BandKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChannelSet(u8);

impl ChannelSet {
    pub const EVERY: Self = Self(u8::MAX);
    pub const NAMED_AT_MOST: usize = 8;

    pub const fn of(channels: &[usize]) -> Option<Self> {
        let mut held = 0_u8;
        let mut at = 0;

        while at < channels.len() {
            let channel = channels[at];

            if channel >= Self::NAMED_AT_MOST {
                return None;
            }

            held |= 1 << channel;
            at += 1;
        }
        if held == 0 { None } else { Some(Self(held)) }
    }

    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits == 0 { None } else { Some(Self(bits)) }
    }

    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn is_every(self) -> bool {
        self.0 == u8::MAX
    }

    pub const fn holds(self, channel: usize) -> bool {
        if channel >= Self::NAMED_AT_MOST {
            return self.is_every();
        }
        self.0 & (1 << channel) != 0
    }

    pub fn held(self) -> impl Iterator<Item = usize> {
        (0..Self::NAMED_AT_MOST).filter(move |channel| self.holds(*channel))
    }

    pub fn slot_of(layout: ChannelLayout, channel: usize) -> usize {
        use ChannelPosition::{
            FrontCenter, FrontLeft, FrontRight, Lfe, RearCenter, RearLeft, RearRight, SideLeft,
            SideRight,
        };
        match layout.positions().get(channel) {
            None => channel,
            Some(FrontLeft) => 0,
            Some(FrontRight) => 1,
            Some(FrontCenter) => 2,
            Some(Lfe) => 3,
            Some(RearLeft) => 4,
            Some(RearRight) => 5,
            Some(SideLeft) => 6,
            Some(SideRight) => 7,
            Some(RearCenter) => Self::NAMED_AT_MOST,
        }
    }
}

impl Default for ChannelSet {
    fn default() -> Self {
        Self::EVERY
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Band {
    pub kind: BandKind,
    pub frequency: Frequency,
    pub gain: BandGain,
    pub q: Q,
    pub on: bool,
    pub channels: ChannelSet,
}

impl Band {
    pub const fn new(kind: BandKind, frequency: Frequency, gain: BandGain, q: Q) -> Self {
        Self {
            kind,
            frequency,
            gain,
            q,
            on: true,
            channels: ChannelSet::EVERY,
        }
        .normalised()
    }

    pub const fn normalised(self) -> Self {
        if self.kind.uses_gain() {
            return self;
        }
        Self {
            gain: BandGain::FLAT,
            ..self
        }
    }

    pub const fn peaking(frequency: Frequency, gain: BandGain, q: Q) -> Self {
        Self::new(BandKind::Peaking, frequency, gain, q)
    }

    pub fn shapes(self) -> bool {
        self.on && !(self.kind.uses_gain() && self.gain.is_flat())
    }

    pub fn applies_at(self, rate: SampleRate) -> bool {
        self.shapes() && self.frequency.is_under_nyquist(rate)
    }

    pub fn design_for(self, rate: SampleRate, channel: usize) -> Biquad {
        if !self.channels.holds(channel) {
            return Biquad::IDENTITY;
        }
        self.design(rate)
    }

    pub fn design(self, rate: SampleRate) -> Biquad {
        if !self.applies_at(rate) {
            return Biquad::IDENTITY;
        }
        Biquad::of(self, rate)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

struct Shaping {
    cosine: f64,
    alpha: f64,
    amplitude: f64,
}

impl Shaping {
    fn of(band: Band, rate: SampleRate) -> Self {
        let angle = band.frequency.angle_at(rate);
        Self {
            cosine: angle.cos(),
            alpha: angle.sin() / (2.0 * band.q.units()),
            amplitude: 10.0_f64.powf(band.gain.decibels() / 40.0),
        }
    }
}

impl Biquad {
    pub const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    fn of(band: Band, rate: SampleRate) -> Self {
        let shaping = Shaping::of(band, rate);
        match band.kind {
            BandKind::Peaking => Self::peaking(&shaping),
            BandKind::LowShelf => Self::low_shelf(&shaping),
            BandKind::HighShelf => Self::high_shelf(&shaping),
            BandKind::LowPass => Self::low_pass(&shaping),
            BandKind::HighPass => Self::high_pass(&shaping),
            BandKind::Notch => Self::notch(&shaping),
            BandKind::BandPass => Self::band_pass(&shaping),
            BandKind::AllPass => Self::all_pass(&shaping),
        }
    }

    fn normalised(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        if a0 == 0.0 || !a0.is_finite() {
            return Self::IDENTITY;
        }
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    fn peaking(shaping: &Shaping) -> Self {
        let Shaping {
            cosine,
            alpha,
            amplitude,
        } = *shaping;
        Self::normalised(
            1.0 + alpha * amplitude,
            -2.0 * cosine,
            1.0 - alpha * amplitude,
            1.0 + alpha / amplitude,
            -2.0 * cosine,
            1.0 - alpha / amplitude,
        )
    }

    fn low_shelf(shaping: &Shaping) -> Self {
        let Shaping {
            cosine,
            alpha,
            amplitude,
        } = *shaping;

        let skirt = 2.0 * amplitude.sqrt() * alpha;
        let (up, down) = (amplitude + 1.0, amplitude - 1.0);
        Self::normalised(
            amplitude * (up - down * cosine + skirt),
            2.0 * amplitude * (down - up * cosine),
            amplitude * (up - down * cosine - skirt),
            up + down * cosine + skirt,
            -2.0 * (down + up * cosine),
            up + down * cosine - skirt,
        )
    }

    fn high_shelf(shaping: &Shaping) -> Self {
        let Shaping {
            cosine,
            alpha,
            amplitude,
        } = *shaping;

        let skirt = 2.0 * amplitude.sqrt() * alpha;
        let (up, down) = (amplitude + 1.0, amplitude - 1.0);
        Self::normalised(
            amplitude * (up + down * cosine + skirt),
            -2.0 * amplitude * (down + up * cosine),
            amplitude * (up + down * cosine - skirt),
            up - down * cosine + skirt,
            2.0 * (down - up * cosine),
            up - down * cosine - skirt,
        )
    }

    fn low_pass(shaping: &Shaping) -> Self {
        let Shaping { cosine, alpha, .. } = *shaping;
        let shoulder = 1.0 - cosine;
        Self::normalised(
            shoulder / 2.0,
            shoulder,
            shoulder / 2.0,
            1.0 + alpha,
            -2.0 * cosine,
            1.0 - alpha,
        )
    }

    fn high_pass(shaping: &Shaping) -> Self {
        let Shaping { cosine, alpha, .. } = *shaping;
        let shoulder = 1.0 + cosine;
        Self::normalised(
            shoulder / 2.0,
            -shoulder,
            shoulder / 2.0,
            1.0 + alpha,
            -2.0 * cosine,
            1.0 - alpha,
        )
    }

    fn notch(shaping: &Shaping) -> Self {
        let Shaping { cosine, alpha, .. } = *shaping;
        Self::normalised(
            1.0,
            -2.0 * cosine,
            1.0,
            1.0 + alpha,
            -2.0 * cosine,
            1.0 - alpha,
        )
    }

    fn band_pass(shaping: &Shaping) -> Self {
        let Shaping { cosine, alpha, .. } = *shaping;
        Self::normalised(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cosine, 1.0 - alpha)
    }

    fn all_pass(shaping: &Shaping) -> Self {
        let Shaping { cosine, alpha, .. } = *shaping;
        Self::normalised(
            1.0 - alpha,
            -2.0 * cosine,
            1.0 + alpha,
            1.0 + alpha,
            -2.0 * cosine,
            1.0 - alpha,
        )
    }

    pub fn magnitude_db(self, hertz: f64, rate: SampleRate) -> f64 {
        self.magnitude_db_at(Turned::at(hertz, rate))
    }

    fn response_at(self, turned: Turned) -> (f64, f64) {
        let (above_real, above_imaginary) = turned.parts(self.b0, self.b1, self.b2);
        let (below_real, below_imaginary) = turned.parts(1.0, self.a1, self.a2);

        let below = below_real * below_real + below_imaginary * below_imaginary;

        if below <= 0.0 {
            return (0.0, 0.0);
        }
        (
            (above_real * below_real + above_imaginary * below_imaginary) / below,
            (above_imaginary * below_real - above_real * below_imaginary) / below,
        )
    }

    fn magnitude_db_at(self, turned: Turned) -> f64 {
        let above = turned.squared_modulus(self.b0, self.b1, self.b2);
        let below = turned.squared_modulus(1.0, self.a1, self.a2);

        if above <= 0.0 || below <= 0.0 {
            return SILENT_DB;
        }
        10.0 * (above / below).log10()
    }
}

const SILENT_DB: f64 = -400.0;

#[derive(Clone, Copy)]
struct Turned {
    cos: f64,
    sin: f64,
    cos_twice: f64,
    sin_twice: f64,
}

impl Turned {
    fn at(hertz: f64, rate: SampleRate) -> Self {
        let angle = std::f64::consts::TAU * hertz / f64::from(rate.hz());
        let (sin, cos) = angle.sin_cos();
        let (sin_twice, cos_twice) = (2.0 * angle).sin_cos();
        Self {
            cos,
            sin,
            cos_twice,
            sin_twice,
        }
    }

    fn parts(self, zeroth: f64, first: f64, second: f64) -> (f64, f64) {
        (
            zeroth + first * self.cos + second * self.cos_twice,
            first * self.sin + second * self.sin_twice,
        )
    }

    fn squared_modulus(self, zeroth: f64, first: f64, second: f64) -> f64 {
        let (real, imaginary) = self.parts(zeroth, first, second);
        real * real + imaginary * imaginary
    }
}

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct Profile {
    preamp: Preamp,
    bands: Vec<Band>,
    curve: Option<Curve>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Curve {
    target: Arc<Target>,
    fitted_at: SampleRate,
}

impl Profile {
    pub fn new(preamp: Preamp, bands: Vec<Band>) -> Result<Self> {
        if bands.len() > MAX_BANDS {
            return Err(Error::TooManyBands(bands.len()));
        }
        Ok(Self {
            preamp,
            bands,
            curve: None,
        })
    }

    pub fn fitted_to(target: Target) -> Self {
        let target = Arc::new(target);
        let fit = target.fit_at(FITTED_AT);
        Self {
            preamp: fit.preamp,
            bands: fit.bands.to_vec(),
            curve: Some(Curve {
                target,
                fitted_at: FITTED_AT,
            }),
        }
    }

    pub fn target(&self) -> Option<&Target> {
        self.curve.as_ref().map(|curve| &*curve.target)
    }

    pub fn at_rate(self: &Arc<Self>, rate: SampleRate) -> Arc<Self> {
        let fitted = self.fitted_at(rate);
        match fitted.held_to_the_lift(rate) {
            Some(held) => Arc::new(held),
            None => fitted,
        }
    }

    fn fitted_at(self: &Arc<Self>, rate: SampleRate) -> Arc<Self> {
        let Some(curve) = self.curve.as_ref() else {
            return Arc::clone(self);
        };

        if rate == curve.fitted_at {
            return Arc::clone(self);
        }

        let beyond_the_fit = self.preamp.milli_decibels()
            - curve.target.fit_at(curve.fitted_at).preamp.milli_decibels();
        let fit = curve.target.fit_at(rate);
        Arc::new(Self {
            preamp: Preamp::from_milli_decibels(fit.preamp.milli_decibels() + beyond_the_fit)
                .unwrap_or(fit.preamp),
            bands: fit.bands.to_vec(),
            curve: Some(Curve {
                target: Arc::clone(&curve.target),
                fitted_at: rate,
            }),
        })
    }

    pub fn flat() -> Self {
        Self::default()
    }

    pub const fn preamp(&self) -> Preamp {
        self.preamp
    }

    pub const fn set_preamp(&mut self, preamp: Preamp) {
        self.preamp = preamp;
    }

    pub fn bands(&self) -> &[Band] {
        &self.bands
    }

    pub fn band_mut(&mut self, at: usize) -> Option<&mut Band> {
        let band = self.bands.get_mut(at)?;

        self.curve = None;
        Some(band)
    }

    pub fn push(&mut self, band: Band) -> Result<()> {
        if self.bands.len() >= MAX_BANDS {
            return Err(Error::TooManyBands(self.bands.len() + 1));
        }

        self.bands.push(band);
        self.curve = None;
        Ok(())
    }

    pub fn remove(&mut self, at: usize) -> bool {
        if at >= self.bands.len() {
            return false;
        }

        self.bands.remove(at);
        self.curve = None;
        true
    }

    pub fn is_transparent(&self) -> bool {
        self.bands.is_empty() && self.preamp.is_none()
    }

    pub fn designed(&self, rate: SampleRate) -> impl Iterator<Item = Biquad> + '_ {
        self.bands.iter().map(move |band| band.design(rate))
    }

    pub fn applied(&self, rate: SampleRate) -> usize {
        self.bands
            .iter()
            .filter(|band| band.applies_at(rate))
            .count()
    }

    pub fn passed_over(&self, rate: SampleRate) -> usize {
        self.bands
            .iter()
            .filter(|band| band.shapes() && !band.frequency.is_under_nyquist(rate))
            .count()
    }

    pub fn designed_on(
        &self,
        rate: SampleRate,
        channel: usize,
    ) -> impl Iterator<Item = Biquad> + '_ {
        self.bands
            .iter()
            .map(move |band| band.design_for(rate, channel))
    }

    pub fn channels_apart(&self) -> Vec<usize> {
        let mut apart: Vec<usize> = self
            .bands
            .iter()
            .filter(|band| !band.channels.is_every())
            .flat_map(|band| band.channels.held())
            .collect();

        apart.sort_unstable();
        apart.dedup();
        apart
    }

    fn heard_apart(&self, rate: SampleRate) -> Vec<Vec<Biquad>> {
        self.channels_apart()
            .into_iter()
            .chain([EVERY_CHANNEL_NOT_NAMED])
            .map(|channel| self.designed_on(rate, channel).collect())
            .collect()
    }

    pub fn magnitude_db_on(&self, hertz: f64, rate: SampleRate, channel: usize) -> f64 {
        let sections: Vec<Biquad> = self.designed_on(rate, channel).collect();
        self.preamp.decibels() + shaped_db(&sections, hertz, rate)
    }

    pub fn response_on(&self, rate: SampleRate, points: usize, channel: usize) -> Vec<f64> {
        let sections: Vec<Biquad> = self.designed_on(rate, channel).collect();
        sweep(points)
            .map(|hertz| self.preamp.decibels() + shaped_db(&sections, hertz, rate))
            .collect()
    }

    pub fn responses(&self, rate: SampleRate, points: usize) -> Vec<Traced> {
        let apart = self.channels_apart();

        if apart.is_empty() {
            return vec![Traced {
                on: TracedOn::EveryChannel,
                decibels: self.response_on(rate, points, EVERY_CHANNEL_NOT_NAMED),
            }];
        }

        apart
            .into_iter()
            .map(|channel| Traced {
                on: TracedOn::Channel(channel),
                decibels: self.response_on(rate, points, channel),
            })
            .chain([Traced {
                on: TracedOn::EveryOtherChannel,
                decibels: self.response_on(rate, points, EVERY_CHANNEL_NOT_NAMED),
            }])
            .collect()
    }

    pub fn magnitude_db(&self, hertz: f64, rate: SampleRate) -> f64 {
        self.preamp.decibels() + loudest_db(&self.heard_apart(rate), hertz, rate)
    }

    pub fn response(&self, rate: SampleRate, points: usize) -> Vec<f64> {
        let heard = self.heard_apart(rate);
        sweep(points)
            .map(|hertz| self.preamp.decibels() + loudest_db(&heard, hertz, rate))
            .collect()
    }

    pub fn weighed_hertz(&self, rate: SampleRate) -> Vec<f64> {
        let centres = self
            .bands()
            .iter()
            .filter(|band| band.applies_at(rate))
            .map(|band| band.frequency.hertz());
        sweep_to_nyquist(rate).chain(centres).collect()
    }

    pub fn peak_db(&self, rate: SampleRate) -> f64 {
        let heard = self.heard_apart(rate);
        self.weighed_hertz(rate)
            .into_iter()
            .fold(f64::NEG_INFINITY, |highest, hertz| {
                highest.max(loudest_db(&heard, hertz, rate))
            })
    }

    pub fn loudest_lift_db(&self, rate: SampleRate) -> f64 {
        self.preamp.decibels() + self.peak_db(rate)
    }

    pub fn lifts_within_the_bound(&self, rate: SampleRate) -> bool {
        self.loudest_lift_db(rate) <= lift_at_most_db()
    }

    pub fn take_back_the_lift(&mut self, rate: SampleRate) -> bool {
        let peak_db = self.peak_db(rate);
        let lifts_within = |preamp: Preamp| preamp.decibels() + peak_db <= lift_at_most_db();

        if lifts_within(self.preamp) {
            return true;
        }

        let deepest = -f64::from(BandGain::WIDEST_MILLI_DECIBELS);
        let mut milli_decibels = ((lift_at_most_db() - peak_db) * MILLI_DECIBELS_PER_DECIBEL)
            .floor()
            .max(deepest - 1.0) as i32;

        while let Ok(preamp) = Preamp::from_milli_decibels(milli_decibels) {
            if lifts_within(preamp) {
                self.preamp = preamp;
                return true;
            }

            milli_decibels -= 1;
        }
        false
    }

    pub fn held_to_the_lift(&self, rate: SampleRate) -> Option<Self> {
        if self.lifts_within_the_bound(rate) {
            return None;
        }

        let mut held = self.clone();
        let mut switched_off = 0;

        while !held.take_back_the_lift(rate) {
            let Some(last) = held
                .bands
                .iter_mut()
                .rev()
                .find(|band| band.applies_at(rate))
            else {
                break;
            };

            last.on = false;
            held.curve = None;
            switched_off += 1;
        }

        tracing::debug!(
            lift_db = self.loudest_lift_db(rate),
            preamp = %held.preamp,
            switched_off,
            "a profile lifting past the bound is held to it"
        );
        Some(held)
    }

    fn points_across(&self, from_hz: f64, to_hz: f64, rate: SampleRate) -> Vec<f64> {
        let nyquist = f64::from(rate.hz()) / 2.0;
        let to_hz = to_hz.min(nyquist);

        if from_hz.partial_cmp(&to_hz) != Some(Ordering::Less) {
            return Vec::new();
        }

        let last = (POINTS_ACROSS_A_SPAN - 1) as f64;
        let ratio = to_hz / from_hz;
        let centres = self
            .bands()
            .iter()
            .filter(|band| band.applies_at(rate))
            .map(|band| band.frequency.hertz())
            .filter(|hertz| (from_hz..=to_hz).contains(hertz));
        (0..POINTS_ACROSS_A_SPAN)
            .map(|point| from_hz * ratio.powf(point as f64 / last))
            .chain(centres)
            .collect()
    }

    pub fn peak_db_between(&self, from_hz: f64, to_hz: f64, rate: SampleRate) -> f64 {
        let heard = self.heard_apart(rate);
        self.points_across(from_hz, to_hz, rate)
            .into_iter()
            .fold(f64::NEG_INFINITY, |highest, hertz| {
                highest.max(loudest_db(&heard, hertz, rate))
            })
    }

    pub fn heard_at(&self, hertz: &[f64], rate: SampleRate) -> Vec<Vec<(f64, f64)>> {
        let heard = self.heard_apart(rate);
        hertz
            .iter()
            .map(|hertz| responses_at(&heard, *hertz, rate))
            .collect()
    }

    pub fn impulse_responses(&self, frames: usize, rate: SampleRate) -> Vec<Vec<f64>> {
        let mut impulse = vec![0.0; frames];

        if let Some(first) = impulse.first_mut() {
            *first = 1.0;
        }
        self.filtered(&impulse, rate)
    }

    pub fn filtered(&self, input: &[f64], rate: SampleRate) -> Vec<Vec<f64>> {
        self.heard_apart(rate)
            .iter()
            .map(|sections| filtered_through(sections, input))
            .collect()
    }

    pub fn fitted_preamp(&self, rate: SampleRate) -> Preamp {
        Preamp::holding_under_full_scale(self.peak_db(rate))
    }
}

const EVERY_CHANNEL_NOT_NAMED: usize = ChannelSet::NAMED_AT_MOST;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum TracedOn {
    EveryChannel,
    Channel(usize),
    EveryOtherChannel,
}

impl TracedOn {
    pub const fn is_one_channel(self) -> bool {
        matches!(self, Self::Channel(_))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Traced {
    pub on: TracedOn,
    pub decibels: Vec<f64>,
}

fn loudest_db(heard: &[Vec<Biquad>], hertz: f64, rate: SampleRate) -> f64 {
    heard
        .iter()
        .map(|sections| shaped_db(sections, hertz, rate))
        .fold(f64::NEG_INFINITY, f64::max)
}

fn responses_at(heard: &[Vec<Biquad>], hertz: f64, rate: SampleRate) -> Vec<(f64, f64)> {
    let turned = Turned::at(hertz, rate);
    heard
        .iter()
        .map(|sections| {
            sections
                .iter()
                .fold((1.0, 0.0), |(real, imaginary), section| {
                    let (next_real, next_imaginary) = section.response_at(turned);
                    (
                        real * next_real - imaginary * next_imaginary,
                        real * next_imaginary + imaginary * next_real,
                    )
                })
        })
        .collect()
}

fn filtered_through(sections: &[Biquad], input: &[f64]) -> Vec<f64> {
    let mut held = vec![(0.0, 0.0); sections.len()];
    input
        .iter()
        .map(|input| {
            let mut sample = *input;

            for (section, (first, second)) in sections.iter().zip(held.iter_mut()) {
                let output = section.b0 * sample + *first;

                *first = section.b1 * sample - section.a1 * output + *second;
                *second = section.b2 * sample - section.a2 * output;
                sample = output;
            }
            sample
        })
        .collect()
}

fn shaped_db(sections: &[Biquad], hertz: f64, rate: SampleRate) -> f64 {
    let turned = Turned::at(hertz, rate);
    sections
        .iter()
        .map(|section| section.magnitude_db_at(turned))
        .sum()
}

pub const RESPONSE_POINTS: usize = 256;

const POINTS_ACROSS_A_SPAN: usize = 24;

pub const FITTED_AT: SampleRate = SampleRate::HZ_48000;
pub const TARGET_POINTS_AT_LEAST: usize = 2;
pub const TARGET_POINTS_AT_MOST: usize = 1_024;

const FITTING_PASSES: usize = 12;
const WORTH_A_BAND_MILLI_DECIBELS: i32 = 200;

pub const THIRD_OCTAVE_CENTRES: [u32; 31] = [
    2_000, 2_500, 3_150, 4_000, 5_000, 6_300, 8_000, 10_000, 12_500, 16_000, 20_000, 25_000,
    31_500, 40_000, 50_000, 63_000, 80_000, 100_000, 125_000, 160_000, 200_000, 250_000, 315_000,
    400_000, 500_000, 630_000, 800_000, 1_000_000, 1_250_000, 1_600_000, 2_000_000,
];

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct TargetPoint {
    pub frequency: Frequency,
    pub gain: BandGain,
}

pub const FITS_KEPT_FOR: [SampleRate; 8] = [
    SampleRate::HZ_44100,
    SampleRate::HZ_48000,
    SampleRate::HZ_88200,
    SampleRate::HZ_96000,
    SampleRate::HZ_176400,
    SampleRate::HZ_192000,
    SampleRate::HZ_352800,
    SampleRate::HZ_384000,
];

fn thinned(points: Vec<TargetPoint>) -> Vec<TargetPoint> {
    let held = points.len();

    if held <= TARGET_POINTS_AT_MOST {
        return points;
    }

    (0..TARGET_POINTS_AT_MOST)
        .map(|slot| points[slot * (held - 1) / (TARGET_POINTS_AT_MOST - 1)])
        .collect()
}

#[derive(Clone, Debug)]
struct Fit {
    preamp: Preamp,
    bands: Arc<[Band]>,
}

#[derive(Clone, Debug)]
pub struct Target {
    points: Box<[TargetPoint]>,
    fits: [OnceLock<Fit>; FITS_KEPT_FOR.len()],
}

impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        self.points == other.points
    }
}

impl Eq for Target {}

impl Hash for Target {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.points.hash(state);
    }
}

impl Target {
    pub fn new(mut points: Vec<TargetPoint>) -> Option<Self> {
        points.sort();
        points.dedup_by_key(|point| point.frequency);

        let points = thinned(points);
        (points.len() >= TARGET_POINTS_AT_LEAST).then(|| Self {
            points: points.into_boxed_slice(),
            fits: Default::default(),
        })
    }

    fn fit_at(&self, rate: SampleRate) -> Fit {
        let kept = FITS_KEPT_FOR
            .iter()
            .position(|kept| *kept == rate)
            .and_then(|at| self.fits.get(at));
        match kept {
            Some(kept) => kept.get_or_init(|| self.fitted_at(rate)).clone(),
            None => self.fitted_at(rate),
        }
    }

    fn fitted_at(&self, rate: SampleRate) -> Fit {
        let bank = self.bands_at(rate);
        Fit {
            preamp: bank.fitted_preamp(rate),
            bands: bank.bands.into(),
        }
    }

    pub fn points(&self) -> &[TargetPoint] {
        &self.points
    }

    pub fn at(&self, hertz: f64) -> f64 {
        let (Some(first), Some(last)) = (self.points.first(), self.points.last()) else {
            return 0.0;
        };

        if hertz <= first.frequency.hertz() {
            return first.gain.decibels();
        }

        if hertz >= last.frequency.hertz() {
            return last.gain.decibels();
        }

        let above = self
            .points
            .partition_point(|point| point.frequency.hertz() < hertz);
        let (Some(below), Some(above)) = (
            above.checked_sub(1).and_then(|at| self.points.get(at)),
            self.points.get(above),
        ) else {
            return last.gain.decibels();
        };

        let (from, to) = (below.frequency.hertz(), above.frequency.hertz());

        let along = (hertz / from).ln() / (to / from).ln();
        below.gain.decibels() + along * (above.gain.decibels() - below.gain.decibels())
    }

    fn bands_at(&self, rate: SampleRate) -> Profile {
        let mut centres: Vec<Frequency> = THIRD_OCTAVE_CENTRES
            .into_iter()
            .filter_map(|centihertz| Frequency::from_centihertz(centihertz).ok())
            .filter(|centre| centre.is_under_nyquist(rate))
            .collect();

        let mut gains = self.fitted(&centres, rate);

        let worth_it: Vec<bool> = gains
            .iter()
            .map(|gain| {
                BandGain::clamped(*gain).milli_decibels().abs() >= WORTH_A_BAND_MILLI_DECIBELS
            })
            .collect();

        if worth_it.contains(&false) {
            let mut kept = worth_it.iter();

            centres.retain(|_| kept.next().copied().unwrap_or_default());
            gains = self.fitted(&centres, rate);
        }

        third_octave_bank(&centres, &gains)
    }

    fn fitted(&self, centres: &[Frequency], rate: SampleRate) -> Vec<f64> {
        let wanted: Vec<f64> = centres
            .iter()
            .map(|centre| self.at(centre.hertz()))
            .collect();
        let mut gains = wanted.clone();

        for _ in 0..FITTING_PASSES {
            let realised = third_octave_bank(centres, &gains);

            for ((gain, centre), target) in gains.iter_mut().zip(centres).zip(&wanted) {
                *gain = (*gain - (realised.magnitude_db(centre.hertz(), rate) - target))
                    .clamp(-BandGain::widest_decibels(), BandGain::widest_decibels());
            }
        }
        gains
    }
}

fn third_octave_bank(centres: &[Frequency], gains: &[f64]) -> Profile {
    let bands = centres
        .iter()
        .zip(gains)
        .map(|(centre, gain)| Band::peaking(*centre, BandGain::clamped(*gain), Q::THIRD_OCTAVE))
        .collect();
    Profile::new(Preamp::NONE, bands).unwrap_or_default()
}

fn lift_at_most_db() -> f64 {
    f64::from(BOOST_AT_MOST_DB)
}

fn sweep_to_nyquist(rate: SampleRate) -> impl Iterator<Item = f64> {
    let last = (WEIGHED_POINTS - 1) as f64;
    let ratio = f64::from(rate.hz()) / 2.0 / RESPONSE_FROM_HZ;
    (0..WEIGHED_POINTS).map(move |point| RESPONSE_FROM_HZ * ratio.powf(point as f64 / last))
}

pub fn sweep(points: usize) -> impl Iterator<Item = f64> {
    let last = points.saturating_sub(1).max(1) as f64;
    let decades = (RESPONSE_TO_HZ / RESPONSE_FROM_HZ).log10();
    (0..points).map(move |point| RESPONSE_FROM_HZ * 10.0_f64.powf(decades * point as f64 / last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speaker_elevation_holds_whole_degrees_from_below_the_ears_to_well_above_them() {
        for held in [-30, -1, 0, 1, 45, 60] {
            let elevation = SpeakerElevation::from_degrees(held).expect("an elevation");

            assert_eq!(i16::from(elevation.degrees()), held);
        }

        for refused in [-31, 61, i16::MIN, i16::MAX] {
            assert_eq!(
                SpeakerElevation::from_degrees(refused),
                Err(Error::SpeakerElevationOutOfRange(refused))
            );
        }

        assert_eq!(SpeakerElevation::default(), SpeakerElevation::LEVEL);
        assert_eq!(Speakers::default(), Speakers::STANDARD);
    }

    #[test]
    fn a_head_yaw_holds_whole_degrees_a_quarter_turn_either_way() {
        for held in [-90, -1, 0, 1, 45, 90] {
            let yaw = HeadYaw::from_degrees(held).expect("a yaw");

            assert_eq!(i16::from(yaw.degrees()), held);
        }

        for refused in [-91, 91, i16::MIN, i16::MAX] {
            assert_eq!(
                HeadYaw::from_degrees(refused),
                Err(Error::HeadYawOutOfRange(refused))
            );
        }

        assert_eq!(HeadYaw::default(), HeadYaw::AHEAD);
        assert_eq!(Speakers::STANDARD.yaw, HeadYaw::AHEAD);
    }

    #[test]
    fn a_gainless_band_given_a_gain_is_normalised_to_the_one_made_without() {
        let made = Band::new(
            BandKind::Notch,
            Frequency::from_hertz(1_000.0).expect("in range"),
            BandGain::FLAT,
            Q::BUTTERWORTH,
        );
        let given = Band {
            gain: BandGain::from_decibels(4.5).expect("in range"),
            ..made
        };

        assert_ne!(given, made);
        assert_eq!(given.normalised(), made);
        assert_eq!(made.normalised(), made);
    }

    #[test]
    fn a_narrow_boost_between_the_drawn_points_is_fitted_under_whole() {
        let rate = SampleRate::HZ_48000;
        let narrow = Band::peaking(
            Frequency::from_hertz(1_013.0).expect("in range"),
            BandGain::from_decibels(12.0).expect("in range"),
            Q::from_units(40.0).expect("in range"),
        );
        let profile = Profile::new(Preamp::NONE, vec![narrow]).expect("a profile");

        assert!(
            (profile.peak_db(rate) - 12.0).abs() < 0.05,
            "{}",
            profile.peak_db(rate)
        );
        assert_eq!(profile.fitted_preamp(rate).milli_decibels(), -12_000);
    }

    #[test]
    fn a_stack_past_the_deepest_preamp_is_fitted_the_deepest_one() {
        let rate = SampleRate::HZ_48000;
        let boost = Band::peaking(
            Frequency::from_hertz(1_000.0).expect("in range"),
            BandGain::from_milli_decibels(BandGain::WIDEST_MILLI_DECIBELS).expect("in range"),
            Q::from_units(1.0).expect("in range"),
        );
        let profile = Profile::new(Preamp::NONE, vec![boost; 3]).expect("a profile");

        assert_eq!(
            profile.fitted_preamp(rate).milli_decibels(),
            -BandGain::WIDEST_MILLI_DECIBELS
        );
    }

    fn loudest_of(impulses: &[Vec<f64>], preamp: Preamp) -> f64 {
        impulses
            .iter()
            .flatten()
            .fold(0.0_f64, |loudest, sample| loudest.max(sample.abs()))
            * preamp.amplitude()
    }

    #[test]
    fn a_shelf_above_hearing_at_a_hi_res_rate_is_fitted_under_full_scale() {
        let rate = SampleRate::HZ_192000;
        let shelf = Profile::new(
            Preamp::NONE,
            vec![Band::new(
                BandKind::HighShelf,
                Frequency::from_hertz(20_000.0).expect("in range"),
                BandGain::from_decibels(24.0).expect("in range"),
                Q::BUTTERWORTH,
            )],
        )
        .expect("one band");

        let fitted = shelf.fitted_preamp(rate);
        let impulses = shelf.impulse_responses(4_096, rate);
        let heard_to_twenty_kilohertz = shelf.magnitude_db(RESPONSE_TO_HZ, rate);

        assert!(
            heard_to_twenty_kilohertz < 20.0,
            "{heard_to_twenty_kilohertz}"
        );
        assert!(fitted.decibels() < -23.9, "{fitted}");
        assert!(
            loudest_of(&impulses, fitted) <= 1.0,
            "{}",
            loudest_of(&impulses, fitted)
        );
        assert!(
            loudest_of(
                &impulses,
                Preamp::holding_under_full_scale(heard_to_twenty_kilohertz)
            ) > 1.0
        );
    }

    fn boosts_at_one_centre(preamp_db: f64, count: usize) -> Profile {
        let boost = band(BandKind::Peaking, 1_000.0, 40.0, 1.0);
        Profile::new(
            Preamp::from_decibels(preamp_db).expect("in range"),
            vec![boost; count],
        )
        .expect("a profile")
    }

    #[test]
    fn a_lift_past_the_bound_is_taken_back_by_lowering_the_preamp_alone() {
        let rate = SampleRate::HZ_48000;
        let mut lifted = boosts_at_one_centre(0.0, 1);

        let peak = lifted.peak_db(rate);

        assert!(lifted.take_back_the_lift(rate));
        assert!(lifted.lifts_within_the_bound(rate));
        assert!(
            (lifted.preamp().decibels() - (f64::from(BOOST_AT_MOST_DB) - peak)).abs() < 0.002,
            "{}",
            lifted.preamp()
        );
        assert_eq!(lifted.bands(), boosts_at_one_centre(0.0, 1).bands());

        let mut within = boosts_at_one_centre(-30.0, 1);

        assert!(within.take_back_the_lift(rate));
        assert_eq!(within, boosts_at_one_centre(-30.0, 1));
        assert_eq!(within.held_to_the_lift(rate), None);
    }

    #[test]
    fn stacked_boosts_the_deepest_preamp_cannot_take_back_are_refused_and_held_by_switching_the_last_off()
     {
        let rate = SampleRate::HZ_48000;
        let stacked = boosts_at_one_centre(0.0, MAX_BANDS);
        let mut taken = stacked.clone();

        let held = stacked
            .held_to_the_lift(rate)
            .expect("a profile past the bound");
        let switched_on: Vec<bool> = held.bands().iter().map(|band| band.on).collect();

        assert!(!taken.take_back_the_lift(rate));
        assert_eq!(taken, stacked);
        assert!(held.lifts_within_the_bound(rate));
        assert!(switched_on[0]);
        assert!(switched_on[1..].iter().all(|on| !on));
        assert_eq!(held.held_to_the_lift(rate), None);
    }

    #[test]
    fn a_profile_played_at_a_rate_lifts_no_further_than_the_bound() {
        let within = Arc::new(boosts_at_one_centre(-20.0, 1));
        let stacked = Arc::new(boosts_at_one_centre(-40.0, MAX_BANDS));

        for rate in RATES {
            let played = stacked.at_rate(rate);
            let heard = loudest_of(&played.impulse_responses(4_096, rate), played.preamp());

            assert!(Arc::ptr_eq(&within.at_rate(rate), &within));
            assert!(played.lifts_within_the_bound(rate));
            assert!(played.bands().iter().any(|band| band.on));
            assert!(
                heard <= 10.0_f64.powf(f64::from(BOOST_AT_MOST_DB) / 20.0),
                "{heard}"
            );
        }
    }

    #[test]
    fn a_channel_a_profile_names_is_the_speaker_of_that_name_whatever_the_layout() {
        let centre = ChannelSet::of(&[2]).expect("the centre");

        assert_eq!(ChannelSet::slot_of(ChannelLayout::Stereo, 1), 1);
        assert_eq!(ChannelSet::slot_of(ChannelLayout::Quad, 2), 4);
        assert_eq!(ChannelSet::slot_of(ChannelLayout::Surround50, 3), 4);
        assert_eq!(ChannelSet::slot_of(ChannelLayout::Surround61, 5), 6);
        assert_eq!(
            ChannelSet::slot_of(ChannelLayout::Surround61, 4),
            ChannelSet::NAMED_AT_MOST
        );
        assert!(!centre.holds(ChannelSet::slot_of(ChannelLayout::Quad, 2)));
        assert!(centre.holds(ChannelSet::slot_of(ChannelLayout::Surround50, 2)));
    }

    const RATES: [SampleRate; 4] = [
        SampleRate::HZ_44100,
        SampleRate::HZ_48000,
        SampleRate::HZ_96000,
        SampleRate::HZ_192000,
    ];

    fn hertz(hertz: f64) -> Frequency {
        Frequency::from_hertz(hertz).expect("a frequency in range")
    }

    fn decibels(decibels: f64) -> BandGain {
        BandGain::from_decibels(decibels).expect("a gain in range")
    }

    fn quality(units: f64) -> Q {
        Q::from_units(units).expect("a Q in range")
    }

    fn band(kind: BandKind, at: f64, gain: f64, q: f64) -> Band {
        Band::new(kind, hertz(at), decibels(gain), quality(q))
    }

    #[test]
    fn a_curve_of_more_points_than_a_target_holds_is_thinned_across_its_whole_range() {
        let points: Vec<TargetPoint> = (0..3_000)
            .map(|step| TargetPoint {
                frequency: hertz(20.0 + f64::from(step) * 6.0),
                gain: decibels(f64::from(step % 7)),
            })
            .collect();
        let first = points[0];
        let last = points[2_999];

        let target = Target::new(points).expect("a curve");

        assert_eq!(target.points().len(), TARGET_POINTS_AT_MOST);
        assert_eq!(target.points().first(), Some(&first));
        assert_eq!(target.points().last(), Some(&last));
        assert!(target.points().windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_fit_past_the_gain_range_holds_every_band_at_its_bound() {
        let bound = BandGain::WIDEST_MILLI_DECIBELS;

        for depth in [40.0, 55.0, 90.0] {
            let points: Vec<TargetPoint> = THIRD_OCTAVE_CENTRES
                .into_iter()
                .enumerate()
                .map(|(at, centihertz)| TargetPoint {
                    frequency: Frequency::from_centihertz(centihertz).expect("in range"),
                    gain: BandGain::clamped(if at % 2 == 0 { depth } else { -depth }),
                })
                .collect();
            let target = Target::new(points).expect("a curve");

            let fitted = target.bands_at(SampleRate::HZ_96000);

            assert!(fitted.bands().len() > 20, "{depth} dB");
            assert!(
                fitted
                    .bands()
                    .iter()
                    .all(|band| band.gain.milli_decibels().abs() <= bound),
                "{depth} dB"
            );
            assert!(
                fitted
                    .bands()
                    .iter()
                    .any(|band| band.gain.milli_decibels().abs() == bound),
                "{depth} dB"
            );
        }
    }

    #[test]
    fn a_gain_past_the_range_is_clamped_and_one_that_is_not_a_number_is_flat() {
        assert_eq!(BandGain::clamped(63.0).milli_decibels(), 40_000);
        assert_eq!(BandGain::clamped(-63.0).milli_decibels(), -40_000);
        assert_eq!(BandGain::clamped(f64::INFINITY).milli_decibels(), 40_000);
        assert_eq!(BandGain::clamped(f64::NAN), BandGain::FLAT);
        assert_eq!(BandGain::clamped(-2.5).milli_decibels(), -2_500);
    }

    #[test]
    fn a_band_with_no_gain_designs_to_the_identity_filter() {
        for rate in RATES {
            for kind in [BandKind::Peaking, BandKind::LowShelf, BandKind::HighShelf] {
                let designed = band(kind, 1_000.0, 0.0, 1.0).design(rate);

                assert_eq!(designed, Biquad::IDENTITY, "{kind} at {rate}");
            }
        }
    }

    #[test]
    fn a_peaking_band_lifts_its_own_centre_by_exactly_its_gain() {
        for rate in RATES {
            for centre in [30.0, 250.0, 1_000.0, 8_800.0] {
                for gain in [-12.0, -3.0, 0.7, 6.4, 18.0] {
                    for q in [0.5, 1.41, 3.9, 10.0] {
                        let designed = band(BandKind::Peaking, centre, gain, q).design(rate);
                        let measured = designed.magnitude_db(centre, rate);

                        assert!(
                            (measured - gain).abs() < 1e-9,
                            "{gain} dB at {centre} Hz, Q {q}, {rate} measured {measured}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_shelf_reaches_its_gain_at_one_end_and_half_of_it_at_its_corner() {
        let rate = SampleRate::HZ_48000;

        let low = band(BandKind::LowShelf, 105.0, 6.4, 0.7).design(rate);

        assert!((low.magnitude_db(0.001, rate) - 6.4).abs() < 1e-9);
        assert!((low.magnitude_db(105.0, rate) - 3.2).abs() < 1e-9);
        assert!(low.magnitude_db(10_000.0, rate).abs() < 1e-3);

        let high = band(BandKind::HighShelf, 10_000.0, -2.1, 0.7).design(rate);

        assert!(high.magnitude_db(0.001, rate).abs() < 1e-9);
        assert!((high.magnitude_db(10_000.0, rate) + 1.05).abs() < 1e-9);
        assert!((high.magnitude_db(20_000.0, rate) + 2.1).abs() < 0.02);
    }

    #[test]
    fn an_all_pass_holds_unity_at_every_frequency_and_a_notch_is_silent_at_its_centre() {
        let rate = SampleRate::HZ_48000;

        let all_pass = band(BandKind::AllPass, 1_000.0, 0.0, 1.0).design(rate);

        for point in sweep(64) {
            assert!(
                all_pass.magnitude_db(point, rate).abs() < 1e-9,
                "an all-pass moved the level at {point} Hz"
            );
        }

        let notch = band(BandKind::Notch, 1_000.0, 0.0, 4.0).design(rate);

        assert!(notch.magnitude_db(1_000.0, rate) <= SILENT_DB);

        let band_pass = band(BandKind::BandPass, 1_000.0, 0.0, 4.0).design(rate);

        assert!(band_pass.magnitude_db(1_000.0, rate).abs() < 1e-9);
    }

    #[test]
    fn a_low_pass_is_three_decibels_down_at_its_corner() {
        let rate = SampleRate::HZ_48000;
        let designed = band(BandKind::LowPass, 1_000.0, 0.0, 0.707).design(rate);

        let measured = designed.magnitude_db(1_000.0, rate);

        assert!((measured + 3.0103).abs() < 0.01, "got {measured}");
    }

    #[test]
    fn a_band_at_or_above_nyquist_is_passed_over_rather_than_folded_back_into_the_band() {
        let rate = SampleRate::HZ_44100;
        let above = band(BandKind::Peaking, 30_000.0, 12.0, 1.0);

        assert!(!above.applies_at(rate));
        assert_eq!(above.design(rate), Biquad::IDENTITY);
        assert!(above.applies_at(SampleRate::HZ_96000));

        let folded_to = 44_100.0 - 30_000.0;

        assert!(
            above.design(rate).magnitude_db(folded_to, rate).abs() < 1e-12,
            "a band above Nyquist reached {folded_to} Hz"
        );
    }

    #[test]
    fn a_kind_that_reads_no_gain_is_never_built_carrying_one() {
        let carried = band(BandKind::Notch, 1_000.0, 9.0, 4.0);

        assert_eq!(carried.gain, BandGain::FLAT);
        assert!(carried.shapes());

        let peaking = band(BandKind::Peaking, 1_000.0, 9.0, 4.0);

        assert_eq!(peaking.gain.milli_decibels(), 9_000);
    }

    #[test]
    fn a_disabled_band_is_still_a_band_but_shapes_nothing() {
        let rate = SampleRate::HZ_48000;
        let mut quiet = band(BandKind::Peaking, 1_000.0, 6.0, 1.0);

        quiet.on = false;

        assert!(!quiet.shapes());
        assert_eq!(quiet.design(rate), Biquad::IDENTITY);

        let profile = Profile::new(Preamp::NONE, vec![quiet]).expect("one band");

        assert!(!profile.is_transparent());
    }

    #[test]
    fn an_empty_profile_is_transparent_and_a_profile_of_flat_bands_is_not() {
        assert!(Profile::flat().is_transparent());

        let flat = Profile::new(
            Preamp::NONE,
            vec![band(BandKind::Peaking, 1_000.0, 0.0, 1.0)],
        )
        .expect("one band");

        assert!(
            !flat.is_transparent(),
            "a profile holding a band must keep its stage so a change reaches it"
        );
        assert!(flat.bands().iter().all(|band| !band.shapes()));
    }

    #[test]
    fn the_values_a_band_stores_round_trip_the_text_it_is_written_in() {
        for tenth in -400..=400 {
            let written = f64::from(tenth) / 10.0;
            let read = decibels(written).decibels();

            assert_eq!(format!("{read:.1}"), format!("{written:.1}"));
        }

        for hundredth in 100..=4_000 {
            let written = f64::from(hundredth) / 100.0;
            let read = quality(written).units();

            assert_eq!(format!("{read:.2}"), format!("{written:.2}"));
        }

        for whole in [1_u32, 20, 105, 1_227, 8_800, 20_000] {
            let read = hertz(f64::from(whole)).hertz();

            assert_eq!(format!("{read:.0}"), format!("{whole}"));
        }
    }

    #[test]
    fn a_band_outside_what_the_vocabulary_allows_is_refused() {
        assert!(Frequency::from_hertz(0.5).is_err());
        assert!(Frequency::from_hertz(48_000.0).is_err());
        assert!(BandGain::from_decibels(41.0).is_err());
        assert!(BandGain::from_decibels(f64::NAN).is_err());
        assert!(Q::from_units(0.05).is_err());
        assert!(Q::from_units(41.0).is_err());
        assert!(Preamp::from_decibels(-41.0).is_err());

        let too_many = vec![band(BandKind::Peaking, 1_000.0, 1.0, 1.0); MAX_BANDS + 1];

        assert!(matches!(
            Profile::new(Preamp::NONE, too_many),
            Err(Error::TooManyBands(_))
        ));
    }

    fn sennheiser_hd_650() -> Profile {
        let bands = vec![
            band(BandKind::LowShelf, 105.0, 6.4, 0.70),
            band(BandKind::Peaking, 8_800.0, 5.1, 1.42),
            band(BandKind::Peaking, 118.0, -3.1, 0.50),
            band(BandKind::Peaking, 37.0, 0.7, 3.96),
            band(BandKind::Peaking, 3_169.0, -1.7, 3.89),
            band(BandKind::HighShelf, 10_000.0, -2.1, 0.70),
            band(BandKind::Peaking, 1_227.0, -1.2, 2.53),
            band(BandKind::Peaking, 2_055.0, 1.2, 3.23),
            band(BandKind::Peaking, 587.0, 0.4, 1.19),
            band(BandKind::Peaking, 5_332.0, -1.1, 5.75),
        ];
        Profile::new(Preamp::from_decibels(-6.1).expect("in range"), bands).expect("ten bands")
    }

    #[test]
    fn the_preamp_a_measurement_declares_is_the_peak_this_design_computes() {
        let profile = sennheiser_hd_650();
        let rate = SampleRate::HZ_48000;

        let peak = profile.peak_db(rate);
        let declared = -profile.preamp().decibels();

        assert!(
            (peak - declared).abs() < 0.1,
            "AutoEq declared a preamp of {declared} dB against a computed peak of {peak} dB"
        );
        assert_eq!(profile.applied(rate), 10);
        assert_eq!(profile.passed_over(rate), 0);
    }

    #[test]
    fn a_suggested_preamp_holds_the_response_at_or_below_full_scale() {
        let rate = SampleRate::HZ_48000;
        let boosting = Profile::new(
            Preamp::NONE,
            vec![
                band(BandKind::LowShelf, 105.0, 9.0, 0.7),
                band(BandKind::Peaking, 120.0, 6.0, 1.0),
            ],
        )
        .expect("two bands");

        let fitted = boosting.fitted_preamp(rate);

        assert!(fitted.decibels() < -9.0, "{fitted}");

        let held = Profile::new(fitted, boosting.bands().to_vec()).expect("two bands");

        for point in sweep(RESPONSE_POINTS) {
            let level = held.magnitude_db(point, rate);

            assert!(level <= 0.01, "{level} dB at {point} Hz");
        }

        assert_eq!(Profile::flat().fitted_preamp(rate), Preamp::NONE);
    }

    #[test]
    fn the_loudest_point_of_a_span_is_where_a_boost_inside_it_peaks_and_a_span_beside_it_is_flat() {
        let rate = SampleRate::HZ_48000;
        let boosting = Profile::new(
            Preamp::from_decibels(-4.0).expect("in range"),
            vec![band(BandKind::Peaking, 100.0, 6.0, 2.0)],
        )
        .expect("one band");

        let across = boosting.peak_db_between(80.0, 125.0, rate);
        let above = boosting.peak_db_between(1_000.0, 2_000.0, rate);

        assert!((across - 6.0).abs() < 0.05, "{across}");
        assert!(above.abs() < 0.2, "{above}");
        assert_eq!(
            boosting.peak_db_between(30_000.0, 40_000.0, rate),
            f64::NEG_INFINITY
        );
        assert_eq!(
            boosting.peak_db_between(200.0, 100.0, rate),
            f64::NEG_INFINITY
        );
    }

    #[test]
    fn the_response_heard_at_a_frequency_is_complex_and_counts_every_channel_apart() {
        let rate = SampleRate::HZ_48000;
        let boosting = Profile::new(
            Preamp::from_decibels(-4.0).expect("in range"),
            vec![band(BandKind::Peaking, 100.0, 6.0, 2.0)],
        )
        .expect("one band");
        let left_alone = Profile::new(
            Preamp::NONE,
            vec![Band {
                channels: ChannelSet::of(&[0]).expect("left"),
                ..band(BandKind::Peaking, 100.0, 6.0, 2.0)
            }],
        )
        .expect("one band on the left");

        let heard = boosting.heard_at(&[100.0, 6_000.0], rate);
        let apart = left_alone.heard_at(&[100.0], rate);

        let boosted = 10_f64.powf(6.0 / 20.0);
        let (real, imaginary) = heard[0][0];

        assert!((real.hypot(imaginary) - boosted).abs() < 1e-6, "{heard:?}");

        let (real, imaginary) = heard[1][0];

        assert!((real.hypot(imaginary) - 1.0).abs() < 0.01, "{heard:?}");
        assert_eq!(apart[0].len(), 2);
        assert!((apart[0][1].0 - 1.0).abs() < 1e-12 && apart[0][1].1.abs() < 1e-12);
    }

    #[test]
    fn the_impulse_response_of_a_curve_sums_to_its_gain_at_rest_and_rings_where_it_is_narrow() {
        let rate = SampleRate::HZ_48000;
        let shelf = Profile::new(
            Preamp::NONE,
            vec![band(BandKind::LowShelf, 200.0, 6.0, 0.7)],
        )
        .expect("one band");
        let narrow = Profile::new(
            Preamp::NONE,
            vec![band(BandKind::Peaking, 25.0, 12.0, 20.0)],
        )
        .expect("one band");

        let shelved = shelf.impulse_responses(48_000, rate);
        let ringing = narrow.impulse_responses(48_000, rate);

        let at_rest: f64 = shelved[0].iter().sum();

        assert!(
            (at_rest - 10_f64.powf(6.0 / 20.0)).abs() < 1e-3,
            "{at_rest}"
        );

        let late: f64 = ringing[0][24_000..].iter().map(|sample| sample.abs()).sum();

        assert!(late > 0.1, "{late}");
        assert_eq!(
            Profile::flat().impulse_responses(3, rate),
            vec![vec![1.0, 0.0, 0.0]]
        );
    }

    #[test]
    fn a_curve_filters_any_input_as_its_impulse_response_convolves_with_it() {
        let rate = SampleRate::HZ_48000;
        let peaking = Profile::new(Preamp::NONE, vec![band(BandKind::Peaking, 300.0, 6.0, 2.0)])
            .expect("one band");
        let input = [
            0.5, -0.25, 0.0, 1.0, 0.125, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ];

        let filtered = peaking.filtered(&input, rate);
        let impulse = peaking.impulse_responses(input.len(), rate);

        assert_eq!(filtered.len(), impulse.len());

        for (at, heard) in filtered[0].iter().enumerate() {
            let convolved: f64 = input
                .iter()
                .enumerate()
                .filter(|(lag, _)| *lag <= at)
                .map(|(lag, sample)| sample * impulse[0][at - lag])
                .sum();

            assert!((heard - convolved).abs() < 1e-12, "frame {at}");
        }

        assert_eq!(Profile::flat().filtered(&input, rate), vec![input.to_vec()]);
    }

    #[test]
    fn a_peak_is_held_under_full_scale_by_its_own_height_and_no_further_than_the_deepest_preamp() {
        assert_eq!(Preamp::holding_under_full_scale(-3.0), Preamp::NONE);
        assert_eq!(Preamp::holding_under_full_scale(0.0), Preamp::NONE);
        assert_eq!(Preamp::holding_under_full_scale(f64::NAN), Preamp::NONE);
        assert_eq!(
            Preamp::holding_under_full_scale(f64::NEG_INFINITY),
            Preamp::NONE
        );
        assert_eq!(
            Preamp::holding_under_full_scale(6.5).milli_decibels(),
            -6_500
        );
        assert_eq!(
            Preamp::holding_under_full_scale(60.0).milli_decibels(),
            -BandGain::WIDEST_MILLI_DECIBELS
        );
    }

    #[test]
    fn a_band_shaping_one_channel_is_heard_on_that_channel_alone() {
        let rate = SampleRate::HZ_48000;
        let mut left = band(BandKind::Peaking, 1_000.0, 6.0, 1.0);

        left.channels = ChannelSet::of(&[0]).expect("a named channel");

        let mut right = band(BandKind::Peaking, 1_000.0, 6.0, 1.0);

        right.channels = ChannelSet::of(&[1]).expect("a named channel");

        let every = band(BandKind::Peaking, 60.0, -3.0, 4.0);
        let apart = Profile::new(Preamp::NONE, vec![left, right, every]).expect("three bands");

        assert_eq!(apart.channels_apart(), vec![0, 1]);
        assert!((apart.magnitude_db_on(1_000.0, rate, 0) - 6.0).abs() < 0.01);
        assert!((apart.magnitude_db_on(1_000.0, rate, 1) - 6.0).abs() < 0.01);
        assert!(apart.magnitude_db_on(1_000.0, rate, 2).abs() < 0.2);
        assert!((apart.magnitude_db_on(60.0, rate, 0) + 3.0).abs() < 0.2);
        assert!(
            (apart.magnitude_db(1_000.0, rate) - 6.0).abs() < 0.01,
            "two channels' bands were summed onto one curve"
        );
        assert!(
            (apart.peak_db(rate) - 6.0).abs() < 0.05,
            "{}",
            apart.peak_db(rate)
        );

        let drawn = apart.response_on(rate, RESPONSE_POINTS, 2);
        let every_alone = Profile::new(Preamp::NONE, vec![every])
            .expect("one band")
            .response(rate, RESPONSE_POINTS);

        assert_eq!(drawn, every_alone);

        let traced = apart.responses(rate, RESPONSE_POINTS);
        let on: Vec<TracedOn> = traced.iter().map(|traced| traced.on).collect();

        assert_eq!(
            on,
            [
                TracedOn::Channel(0),
                TracedOn::Channel(1),
                TracedOn::EveryOtherChannel
            ]
        );
        assert_eq!(
            traced[0].decibels,
            apart.response_on(rate, RESPONSE_POINTS, 0)
        );
        assert_eq!(traced[2].decibels, every_alone);

        let alone = Profile::new(Preamp::NONE, vec![every])
            .expect("one band")
            .responses(rate, RESPONSE_POINTS);

        assert_eq!(alone.len(), 1);
        assert_eq!(alone[0].on, TracedOn::EveryChannel);
        assert_eq!(alone[0].decibels, every_alone);
        assert!(
            Profile::new(Preamp::NONE, vec![every])
                .expect("one band")
                .channels_apart()
                .is_empty()
        );
    }

    #[test]
    fn a_response_runs_from_the_bottom_of_the_band_to_the_top_of_it() {
        let points: Vec<f64> = sweep(RESPONSE_POINTS).collect();

        assert_eq!(points.len(), RESPONSE_POINTS);
        assert!((points[0] - RESPONSE_FROM_HZ).abs() < 1e-9);
        assert!((points[RESPONSE_POINTS - 1] - RESPONSE_TO_HZ).abs() < 1e-6);
        assert!(points.windows(2).all(|pair| pair[1] > pair[0]));

        let drawn = sennheiser_hd_650().response(SampleRate::HZ_48000, RESPONSE_POINTS);

        assert_eq!(drawn.len(), RESPONSE_POINTS);
        assert!(drawn.iter().all(|level| level.is_finite()));
    }

    #[test]
    fn two_profiles_a_hundredth_of_a_decibel_apart_are_not_equal() {
        let one = Profile::new(
            Preamp::NONE,
            vec![band(BandKind::Peaking, 1_000.0, 3.0, 1.0)],
        )
        .expect("one band");
        let other = Profile::new(
            Preamp::NONE,
            vec![band(BandKind::Peaking, 1_000.0, 3.01, 1.0)],
        )
        .expect("one band");

        assert_ne!(one, other);
        assert_eq!(one, one.clone());
    }

    #[test]
    fn every_kind_the_vocabulary_names_reads_back_as_itself() {
        for kind in BandKind::ALL {
            assert_eq!(BandKind::parse(kind.as_str()), Some(kind));
        }

        assert_eq!(BandKind::parse("shelving"), None);
    }
}
