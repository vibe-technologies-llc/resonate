use std::{fmt, num::NonZeroU8};

use crate::{Error, Result};

const fn count(n: u8) -> ChannelCount {
    match NonZeroU8::new(n) {
        Some(n) => ChannelCount(n),
        None => panic!("a ChannelCount constant must be non-zero"),
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChannelCount(NonZeroU8);

impl ChannelCount {
    pub const MONO: Self = count(1);
    pub const STEREO: Self = count(2);
    pub const MAX: Self = count(64);

    pub const fn new(n: u16) -> Result<Self> {
        if n == 0 || n > Self::MAX.get() as u16 {
            return Err(Error::ChannelCountOutOfRange(n));
        }
        match NonZeroU8::new(n as u8) {
            Some(n) => Ok(Self(n)),
            None => Err(Error::ChannelCountOutOfRange(n)),
        }
    }

    pub const fn get(self) -> u8 {
        self.0.get()
    }
}

impl fmt::Display for ChannelCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.get())
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum ChannelLayout {
    Mono,
    Stereo,
    Quad,
    Surround50,
    Surround51,
    Surround61,
    Surround71,
    Placed(Places),
    Discrete(ChannelCount),
}

impl ChannelLayout {
    pub const fn count(self) -> ChannelCount {
        match self {
            Self::Mono => ChannelCount::MONO,
            Self::Stereo => ChannelCount::STEREO,
            Self::Quad => count(4),
            Self::Surround50 => count(5),
            Self::Surround51 => count(6),
            Self::Surround61 => count(7),
            Self::Surround71 => count(8),
            Self::Placed(places) => places.count(),
            Self::Discrete(n) => n,
        }
    }

    pub const NAMED: [Self; 7] = [
        Self::Mono,
        Self::Stereo,
        Self::Quad,
        Self::Surround50,
        Self::Surround51,
        Self::Surround61,
        Self::Surround71,
    ];

    pub fn placed(places: Places) -> Option<Self> {
        if places.is_empty() {
            return None;
        }

        let named = Self::NAMED
            .into_iter()
            .find(|named| Places::of(named.positions().iter().copied()).stands_for(places));
        Some(match named {
            Some(named) => named,
            None if places.len() >= PLACED_FROM_CHANNELS => Self::Placed(places),
            None => Self::Discrete(places.count()),
        })
    }

    pub const fn positions(self) -> &'static [ChannelPosition] {
        use ChannelPosition::{
            FrontCenter, FrontLeft, FrontRight, Lfe, RearCenter, RearLeft, RearRight, SideLeft,
            SideRight,
        };
        match self {
            Self::Mono => &[FrontCenter],
            Self::Stereo => &[FrontLeft, FrontRight],
            Self::Quad => &[FrontLeft, FrontRight, RearLeft, RearRight],
            Self::Surround50 => &[FrontLeft, FrontRight, FrontCenter, RearLeft, RearRight],
            Self::Surround51 => &[FrontLeft, FrontRight, FrontCenter, Lfe, RearLeft, RearRight],
            Self::Surround61 => &[
                FrontLeft,
                FrontRight,
                FrontCenter,
                Lfe,
                RearCenter,
                SideLeft,
                SideRight,
            ],
            Self::Surround71 => &[
                FrontLeft,
                FrontRight,
                FrontCenter,
                Lfe,
                RearLeft,
                RearRight,
                SideLeft,
                SideRight,
            ],
            Self::Placed(places) => places.positions(),
            Self::Discrete(_) => &[],
        }
    }

    pub const fn from_count(n: ChannelCount) -> Self {
        match n.get() {
            1 => Self::Mono,
            2 => Self::Stereo,
            4 => Self::Quad,
            6 => Self::Surround51,
            8 => Self::Surround71,
            _ => Self::Discrete(n),
        }
    }
}

impl fmt::Display for ChannelLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mono => f.write_str("mono"),
            Self::Stereo => f.write_str("stereo"),
            Self::Quad => f.write_str("quad"),
            Self::Surround50 => f.write_str("5.0"),
            Self::Surround51 => f.write_str("5.1"),
            Self::Surround61 => f.write_str("6.1"),
            Self::Surround71 => f.write_str("7.1"),

            Self::Placed(places) => {
                let low = usize::from(places.holds(ChannelPosition::Lfe));
                write!(f, "{}.{low}", places.len() - low)
            }

            Self::Discrete(n) => write!(f, "{n}-channel"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum ChannelFold {
    #[default]
    Source,
    Stereo,
    Mono,
}

impl ChannelFold {
    pub const ALL: [Self; 3] = [Self::Source, Self::Stereo, Self::Mono];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Stereo => "stereo",
            Self::Mono => "mono",
        }
    }

    pub fn named(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|fold| fold.as_str() == text)
    }

    pub const fn layout(self) -> Option<ChannelLayout> {
        match self {
            Self::Source => None,
            Self::Stereo => Some(ChannelLayout::Stereo),
            Self::Mono => Some(ChannelLayout::Mono),
        }
    }

    pub const fn folds(self, source: ChannelLayout) -> Option<ChannelLayout> {
        match self.layout() {
            Some(folded) if source.count().get() > folded.count().get() => Some(folded),
            _ => None,
        }
    }

    pub const fn asked_of(self, source: ChannelLayout) -> ChannelLayout {
        match self.folds(source) {
            Some(folded) => folded,
            None => source,
        }
    }
}

const HUNDREDTHS_OF_BALANCE: i8 = 100;

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct Balance(i8);

impl Balance {
    pub const CENTER: Self = Self(0);
    pub const LEFT: Self = Self(-HUNDREDTHS_OF_BALANCE);
    pub const RIGHT: Self = Self(HUNDREDTHS_OF_BALANCE);

    pub const fn from_hundredths(hundredths: i8) -> Option<Self> {
        if hundredths < Self::LEFT.0 || hundredths > Self::RIGHT.0 {
            return None;
        }
        Some(Self(hundredths))
    }

    pub const fn clamped(hundredths: i8) -> Self {
        if hundredths < Self::LEFT.0 {
            Self::LEFT
        } else if hundredths > Self::RIGHT.0 {
            Self::RIGHT
        } else {
            Self(hundredths)
        }
    }

    pub fn from_fraction(fraction: f64) -> Option<Self> {
        if !fraction.is_finite() || !(-1.0..=1.0).contains(&fraction) {
            return None;
        }

        let hundredths = (fraction * f64::from(HUNDREDTHS_OF_BALANCE)).round();
        Self::from_hundredths(hundredths as i8)
    }

    pub const fn hundredths(self) -> i8 {
        self.0
    }

    pub fn fraction(self) -> f64 {
        f64::from(self.0) / f64::from(HUNDREDTHS_OF_BALANCE)
    }

    pub const fn is_center(self) -> bool {
        self.0 == 0
    }

    pub fn gains(self) -> (f64, f64) {
        let span = f64::from(HUNDREDTHS_OF_BALANCE);
        if self.0 < 0 {
            (
                1.0,
                f64::from(i32::from(HUNDREDTHS_OF_BALANCE) + i32::from(self.0)) / span,
            )
        } else if self.0 > 0 {
            (
                f64::from(i32::from(HUNDREDTHS_OF_BALANCE) - i32::from(self.0)) / span,
                1.0,
            )
        } else {
            (1.0, 1.0)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum ChannelSwap {
    #[default]
    Normal,
    Swapped,
}

impl ChannelSwap {
    pub const fn is_swapped(self) -> bool {
        matches!(self, Self::Swapped)
    }

    pub const fn from_bool(swapped: bool) -> Self {
        if swapped { Self::Swapped } else { Self::Normal }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Polarity {
    #[default]
    Normal,
    InvertLeft,
    InvertRight,
    InvertBoth,
}

impl Polarity {
    pub const ALL: [Self; 4] = [
        Self::Normal,
        Self::InvertLeft,
        Self::InvertRight,
        Self::InvertBoth,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "none",
            Self::InvertLeft => "left",
            Self::InvertRight => "right",
            Self::InvertBoth => "both",
        }
    }

    pub fn named(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|polarity| polarity.as_str() == text)
    }

    pub const fn is_normal(self) -> bool {
        matches!(self, Self::Normal)
    }

    pub const fn inverts_left(self) -> bool {
        matches!(self, Self::InvertLeft | Self::InvertBoth)
    }

    pub const fn inverts_right(self) -> bool {
        matches!(self, Self::InvertRight | Self::InvertBoth)
    }

    pub const fn left_sign(self) -> f64 {
        if self.inverts_left() { -1.0 } else { 1.0 }
    }

    pub const fn right_sign(self) -> f64 {
        if self.inverts_right() { -1.0 } else { 1.0 }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum ChannelPosition {
    FrontLeft,
    FrontRight,
    FrontCenter,
    Lfe,
    RearLeft,
    RearRight,
    RearCenter,
    SideLeft,
    SideRight,
}

impl ChannelPosition {
    pub const IN_WAVE_ORDER: [Self; 9] = [
        Self::FrontLeft,
        Self::FrontRight,
        Self::FrontCenter,
        Self::Lfe,
        Self::RearLeft,
        Self::RearRight,
        Self::RearCenter,
        Self::SideLeft,
        Self::SideRight,
    ];

    const fn bit(self) -> u16 {
        1 << self as u16
    }

    pub const fn opposite(self) -> Option<Self> {
        match self {
            Self::FrontLeft => Some(Self::FrontRight),
            Self::FrontRight => Some(Self::FrontLeft),
            Self::RearLeft => Some(Self::RearRight),
            Self::RearRight => Some(Self::RearLeft),
            Self::SideLeft => Some(Self::SideRight),
            Self::SideRight => Some(Self::SideLeft),
            Self::FrontCenter | Self::Lfe | Self::RearCenter => None,
        }
    }

    pub const fn is_left(self) -> bool {
        matches!(self, Self::FrontLeft | Self::RearLeft | Self::SideLeft)
    }

    pub const fn is_right(self) -> bool {
        matches!(self, Self::FrontRight | Self::RearRight | Self::SideRight)
    }
}

const PLACED_FROM_CHANNELS: usize = 3;
const EVERY_SET_OF_PLACES: usize = 1 << ChannelPosition::IN_WAVE_ORDER.len();
const REAR_PAIR: u16 = ChannelPosition::RearLeft.bit() | ChannelPosition::RearRight.bit();
const SIDE_PAIR: u16 = ChannelPosition::SideLeft.bit() | ChannelPosition::SideRight.bit();

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Places(u16);

impl Places {
    pub fn of(positions: impl IntoIterator<Item = ChannelPosition>) -> Self {
        Self(
            positions
                .into_iter()
                .fold(0, |held, position| held | position.bit()),
        )
    }

    pub fn in_order(positions: impl IntoIterator<Item = ChannelPosition>) -> Option<Self> {
        positions.into_iter().try_fold(Self(0), |held, position| {
            (position.bit() > held.0).then_some(Self(held.0 | position.bit()))
        })
    }

    pub const fn holds(self, position: ChannelPosition) -> bool {
        self.0 & position.bit() != 0
    }

    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    const fn count(self) -> ChannelCount {
        match NonZeroU8::new(self.0.count_ones() as u8) {
            Some(n) => ChannelCount(n),
            None => ChannelCount::MONO,
        }
    }

    const fn positions(self) -> &'static [ChannelPosition] {
        let laid = &LAID_IN_WAVE_ORDER[self.0 as usize % EVERY_SET_OF_PLACES];
        match laid.positions.split_at_checked(laid.len) {
            Some((held, _)) => held,
            None => &[],
        }
    }

    const fn stands_for(self, given: Self) -> bool {
        let sides_for_rears =
            self.0 & SIDE_PAIR == 0 && given.0 & REAR_PAIR == 0 && given.0 & SIDE_PAIR == SIDE_PAIR;
        let given = if sides_for_rears {
            given.0 & !SIDE_PAIR | REAR_PAIR
        } else {
            given.0
        };
        self.0 == given
    }
}

#[derive(Clone, Copy)]
struct Laid {
    positions: [ChannelPosition; ChannelPosition::IN_WAVE_ORDER.len()],
    len: usize,
}

static LAID_IN_WAVE_ORDER: [Laid; EVERY_SET_OF_PLACES] = laid_in_wave_order();

const fn laid_in_wave_order() -> [Laid; EVERY_SET_OF_PLACES] {
    let mut every = [Laid {
        positions: [ChannelPosition::FrontLeft; ChannelPosition::IN_WAVE_ORDER.len()],
        len: 0,
    }; EVERY_SET_OF_PLACES];
    let mut set = 0;

    while set < EVERY_SET_OF_PLACES {
        let mut place = 0;

        while place < ChannelPosition::IN_WAVE_ORDER.len() {
            if set & (1 << place) != 0 {
                every[set].positions[every[set].len] = ChannelPosition::IN_WAVE_ORDER[place];
                every[set].len += 1;
            }

            place += 1;
        }

        set += 1;
    }
    every
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fold_narrows_only_a_source_wider_than_it_and_reads_back_from_its_spelling() {
        assert_eq!(ChannelFold::Source.folds(ChannelLayout::Surround71), None);
        assert_eq!(
            ChannelFold::Stereo.folds(ChannelLayout::Surround51),
            Some(ChannelLayout::Stereo)
        );
        assert_eq!(ChannelFold::Stereo.folds(ChannelLayout::Stereo), None);
        assert_eq!(ChannelFold::Stereo.folds(ChannelLayout::Mono), None);
        assert_eq!(
            ChannelFold::Mono.asked_of(ChannelLayout::Stereo),
            ChannelLayout::Mono
        );
        assert_eq!(
            ChannelFold::Stereo.asked_of(ChannelLayout::Mono),
            ChannelLayout::Mono
        );
        assert_eq!(ChannelFold::default(), ChannelFold::Source);

        for fold in ChannelFold::ALL {
            assert_eq!(ChannelFold::named(fold.as_str()), Some(fold));
        }

        assert_eq!(ChannelFold::named("quad"), None);
    }

    #[test]
    fn named_layouts_declare_one_position_per_channel() {
        for layout in [
            ChannelLayout::Mono,
            ChannelLayout::Stereo,
            ChannelLayout::Quad,
            ChannelLayout::Surround50,
            ChannelLayout::Surround51,
            ChannelLayout::Surround61,
            ChannelLayout::Surround71,
        ] {
            assert_eq!(
                layout.positions().len(),
                layout.count().get() as usize,
                "{layout} disagrees with its own channel count"
            );
        }
    }

    #[test]
    fn from_count_round_trips_through_named_layouts() {
        let layout = ChannelLayout::from_count(ChannelCount::STEREO);

        assert_eq!(layout, ChannelLayout::Stereo);
        assert_eq!(layout.count(), ChannelCount::STEREO);
    }

    #[test]
    fn unusual_channel_counts_fall_back_to_discrete() {
        let three = ChannelCount::new(3).expect("3 is in range");

        assert_eq!(
            ChannelLayout::from_count(three),
            ChannelLayout::Discrete(three)
        );
    }

    fn placed(positions: &[ChannelPosition]) -> Option<ChannelLayout> {
        ChannelLayout::placed(Places::of(positions.iter().copied()))
    }

    #[test]
    fn a_placed_set_is_named_where_a_named_layout_holds_it_and_kept_placed_where_none_does() {
        use ChannelPosition::{
            FrontCenter, FrontLeft, FrontRight, Lfe, RearCenter, RearLeft, RearRight, SideLeft,
            SideRight,
        };

        assert_eq!(
            placed(&[FrontRight, FrontLeft, FrontCenter, Lfe, SideLeft, SideRight]),
            Some(ChannelLayout::Surround51),
            "a 5.1 with its surrounds on the sides was not read as 5.1"
        );
        assert_eq!(
            placed(&[FrontLeft, FrontRight, SideLeft, SideRight]),
            Some(ChannelLayout::Quad)
        );
        assert_eq!(placed(&[FrontCenter]), Some(ChannelLayout::Mono));

        let three = placed(&[FrontLeft, FrontRight, FrontCenter]).expect("three places");

        assert!(matches!(three, ChannelLayout::Placed(_)));
        assert_eq!(three.positions(), [FrontLeft, FrontRight, FrontCenter]);
        assert_eq!(three.to_string(), "3.0");

        let seven = placed(&[
            SideRight,
            SideLeft,
            RearRight,
            RearLeft,
            FrontCenter,
            FrontRight,
            FrontLeft,
        ])
        .expect("seven places");

        assert_eq!(seven.count().get(), 7);
        assert_eq!(
            seven.positions(),
            [
                FrontLeft,
                FrontRight,
                FrontCenter,
                RearLeft,
                RearRight,
                SideLeft,
                SideRight
            ],
            "a 7.0 was not laid out in the order its channels arrive"
        );
        assert_eq!(seven.to_string(), "7.0");

        let four_one =
            placed(&[FrontLeft, FrontRight, FrontCenter, Lfe, RearCenter]).expect("five places");

        assert_eq!(four_one.to_string(), "4.1");
        assert_eq!(
            four_one.positions(),
            [FrontLeft, FrontRight, FrontCenter, Lfe, RearCenter]
        );

        assert_eq!(
            placed(&[FrontLeft]),
            Some(ChannelLayout::Discrete(ChannelCount::MONO)),
            "one channel placed off the centre was named"
        );
        assert_eq!(placed(&[]), None);
    }

    #[test]
    fn places_in_order_refuse_a_set_laid_out_of_wave_order() {
        use ChannelPosition::{FrontCenter, FrontLeft, FrontRight, Lfe};

        assert_eq!(
            Places::in_order([FrontLeft, FrontRight, FrontCenter, Lfe]),
            Some(Places::of([Lfe, FrontCenter, FrontRight, FrontLeft]))
        );
        assert_eq!(Places::in_order([FrontLeft, FrontCenter, FrontRight]), None);
        assert_eq!(Places::in_order([FrontLeft, FrontLeft]), None);
    }

    #[test]
    fn every_named_layout_lays_its_positions_out_in_wave_order() {
        for layout in ChannelLayout::NAMED {
            assert_eq!(
                Places::in_order(layout.positions().iter().copied()),
                Some(Places::of(layout.positions().iter().copied())),
                "{layout} is not laid out in the order its channels arrive"
            );
        }
    }

    #[test]
    fn channel_counts_outside_the_spa_limit_are_rejected() {
        assert!(ChannelCount::new(0).is_err());
        assert!(ChannelCount::new(65).is_err());
        assert!(ChannelCount::new(64).is_ok());
    }

    #[test]
    fn balance_attenuates_only_the_opposite_side_and_keeps_centre_at_exact_unity() {
        assert_eq!(Balance::default(), Balance::CENTER);
        assert!(Balance::CENTER.is_center());
        assert_eq!(Balance::CENTER.gains(), (1.0, 1.0));
        assert_eq!(Balance::LEFT.gains(), (1.0, 0.0));
        assert_eq!(Balance::RIGHT.gains(), (0.0, 1.0));
        assert_eq!(
            Balance::from_hundredths(-50).expect("in range").gains(),
            (1.0, 0.5)
        );
        assert_eq!(
            Balance::from_hundredths(25).expect("in range").gains(),
            (0.75, 1.0)
        );
        assert_eq!(Balance::from_fraction(0.0), Some(Balance::CENTER));
        assert_eq!(Balance::from_fraction(-1.0), Some(Balance::LEFT));
        assert_eq!(Balance::from_fraction(1.0), Some(Balance::RIGHT));
        assert_eq!(Balance::from_fraction(-1.01), None);
        assert_eq!(Balance::from_fraction(1.01), None);
        assert_eq!(Balance::from_fraction(f64::NAN), None);
        assert_eq!(Balance::from_hundredths(-101), None);
        assert_eq!(Balance::from_hundredths(101), None);
        assert_eq!(Balance::clamped(-120), Balance::LEFT);
        assert_eq!(Balance::clamped(120), Balance::RIGHT);
    }

    #[test]
    fn channel_swap_and_polarity_round_trip_and_name_every_channel_pair() {
        assert_eq!(ChannelSwap::default(), ChannelSwap::Normal);
        assert!(!ChannelSwap::Normal.is_swapped());
        assert!(ChannelSwap::Swapped.is_swapped());
        assert_eq!(ChannelSwap::from_bool(false), ChannelSwap::Normal);
        assert_eq!(ChannelSwap::from_bool(true), ChannelSwap::Swapped);

        assert_eq!(Polarity::default(), Polarity::Normal);
        assert!(Polarity::Normal.is_normal());

        for polarity in Polarity::ALL {
            assert_eq!(Polarity::named(polarity.as_str()), Some(polarity));
        }

        assert_eq!(Polarity::named("inverted"), None);
        assert_eq!(
            (Polarity::Normal.left_sign(), Polarity::Normal.right_sign()),
            (1.0, 1.0)
        );
        assert_eq!(
            (
                Polarity::InvertLeft.left_sign(),
                Polarity::InvertLeft.right_sign()
            ),
            (-1.0, 1.0)
        );
        assert_eq!(
            (
                Polarity::InvertRight.left_sign(),
                Polarity::InvertRight.right_sign()
            ),
            (1.0, -1.0)
        );
        assert_eq!(
            (
                Polarity::InvertBoth.left_sign(),
                Polarity::InvertBoth.right_sign()
            ),
            (-1.0, -1.0)
        );

        for position in ChannelPosition::IN_WAVE_ORDER {
            match position.opposite() {
                Some(opposite) => {
                    assert_eq!(opposite.opposite(), Some(position));
                    assert_ne!(position.is_left(), opposite.is_left());
                    assert_ne!(position.is_right(), opposite.is_right());
                }

                None => {
                    assert!(!position.is_left() && !position.is_right());
                }
            }
        }
    }
}
