use std::sync::LazyLock;

use resonate_core::Ground;

use crate::{motion, theme};

pub(crate) const ACROSS: usize = 320;

pub(crate) const DOWN: usize = 160;

pub(crate) const HEADING_TAKES: f32 = 0.56;

const PATCHES_ACROSS: usize = 12;

const PATCHES_DOWN: usize = 6;

const SEEN_ON_THE_DARK: f32 = 0.62;

const SEEN_ON_THE_LIGHT: f32 = 0.42;

const BAR_SEEN_ON_THE_LIGHT: f32 = 0.3;

const WASH_STANDS_OFF_THE_BAR_BY: f32 = 1.13;

const DARKEST: Colour = Colour([0.0; 3]);

const LIGHTEST: Colour = Colour([FULL; 3]);

const PICTURE_SEEN: f32 = 0.92;

const PICTURE_DISSOLVES_FROM: f32 = 0.3;

const VIVIDER_BY: f32 = 1.35;

const READS_AT: f32 = 4.5;

const SHARE_STEPS: u32 = 7;

const BRIGHTEST_PASSED_OVER: f32 = 0.08;

const FULL: f32 = 255.0;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct Tones {
    pub(crate) background: u32,
    pub(crate) raised: u32,
    pub(crate) headed_in: u32,
    pub(crate) listed_in: u32,
    pub(crate) ground: Ground,
}

impl Tones {
    pub(crate) fn of_the_theme() -> Self {
        Self {
            background: theme::background(),
            raised: theme::raised(),
            headed_in: theme::muted(),
            listed_in: theme::faint(),
            ground: theme::ground(),
        }
    }

    pub(crate) fn of_the_bar() -> Self {
        Self {
            background: theme::surface(),
            headed_in: theme::faint(),
            ..Self::of_the_theme()
        }
    }

    const fn seen_at_most(self) -> f32 {
        match self.ground {
            Ground::Dark => SEEN_ON_THE_DARK,
            Ground::Light => SEEN_ON_THE_LIGHT,
        }
    }

    const fn washed_toward(self) -> Colour {
        match self.ground {
            Ground::Dark => DARKEST,
            Ground::Light => LIGHTEST,
        }
    }

    fn under(self, ink: u32) -> Legible {
        let reads_at = READS_AT.min(theme::contrast(ink, self.raised));
        let lit = theme::luminance(ink) + DIMMEST;

        match self.ground {
            Ground::Dark => Legible::NoBrighterThan(lit / reads_at - DIMMEST),
            Ground::Light => Legible::NoDarkerThan(lit.mul_add(reads_at, -DIMMEST)),
        }
    }
}

const DIMMEST: f32 = 0.05;

#[derive(Clone, Copy)]
enum Legible {
    NoBrighterThan(f32),
    NoDarkerThan(f32),
}

impl Legible {
    fn and_no_brighter_than(self, most: f32) -> Self {
        match self {
            Self::NoBrighterThan(legible) => Self::NoBrighterThan(legible.min(most)),
            Self::NoDarkerThan(_) => self,
        }
    }

    fn under(self, colour: Colour) -> bool {
        let lit = colour.luminance();

        match self {
            Self::NoBrighterThan(most) => lit <= most,
            Self::NoDarkerThan(least) => lit >= least,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Colour([f32; 3]);

impl Colour {
    fn of(colour: u32) -> Self {
        Self([16, 8, 0].map(|shift| ((colour >> shift) & 0xff) as f32))
    }

    fn whole(self) -> u32 {
        self.0.into_iter().fold(0, |whole, channel| {
            (whole << 8) | channel.round().clamp(0.0, FULL) as u32
        })
    }

    fn toward(self, other: Self, share: f32) -> Self {
        let mut channels = self.0;

        for (channel, wanted) in channels.iter_mut().zip(other.0) {
            *channel += (wanted - *channel) * share;
        }
        Self(channels)
    }

    fn luminance(self) -> f32 {
        static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
            std::array::from_fn(|level| theme::luminance(level as u32 * 0x01_01_01))
        });

        let [red, green, blue] = self
            .0
            .map(|channel| LINEAR[channel.round().clamp(0.0, FULL) as usize]);

        0.0722f32.mul_add(blue, 0.2126f32.mul_add(red, 0.7152 * green))
    }

    fn vivider(self) -> Self {
        let grey = self.0.iter().sum::<f32>() / 3.0;

        Self(
            self.0
                .map(|channel| (channel - grey).mul_add(VIVIDER_BY, grey).clamp(0.0, FULL)),
        )
    }

    fn seen_through(self, background: Self, legible: Legible, at_most: f32) -> f32 {
        if legible.under(background.toward(self, at_most)) {
            return at_most;
        }

        let mut least = 0.0;
        let mut most = at_most;

        for _ in 0..SHARE_STEPS {
            let between = f32::midpoint(least, most);

            if legible.under(background.toward(self, between)) {
                least = between;
            } else {
                most = between;
            }
        }
        least
    }

    fn toned(self, background: Self, legible: Legible, at_most: f32) -> Self {
        background.toward(self, self.seen_through(background, legible, at_most))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Pixels<'a> {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) bgra: &'a [u8],
}

impl Pixels<'_> {
    fn is_whole(self) -> bool {
        self.width > 0 && self.height > 0 && self.bgra.len() >= self.width * self.height * 4
    }

    fn at(self, column: usize, row: usize) -> Colour {
        let at = (row * self.width + column) * 4;

        Colour([self.bgra[at + 2], self.bgra[at + 1], self.bgra[at]].map(f32::from))
    }

    fn mean(self, across: (f32, f32), down: (f32, f32)) -> Colour {
        let within = |(from, to): (f32, f32), side: usize| {
            let first = ((from * side as f32) as usize).min(side - 1);
            let last = ((to * side as f32).ceil() as usize).clamp(first + 1, side);

            first..last
        };
        let mut sum = [0.0; 3];
        let mut count = 0.0;

        for row in within(down, self.height) {
            for column in within(across, self.width) {
                for (sum, channel) in sum.iter_mut().zip(self.at(column, row).0) {
                    *sum += channel;
                }

                count += 1.0;
            }
        }
        Colour(sum.map(|sum| sum / count))
    }
}

type Patches = [[Colour; PATCHES_ACROSS]; PATCHES_DOWN];

fn patches(art: &[Pixels<'_>]) -> Patches {
    std::array::from_fn(|down| {
        let rows = (
            down as f32 / PATCHES_DOWN as f32,
            (down + 1) as f32 / PATCHES_DOWN as f32,
        );

        std::array::from_fn(|across| {
            let pictures = art.len();
            let place = across * pictures;
            let from = (place % PATCHES_ACROSS) as f32 / PATCHES_ACROSS as f32;

            let to = (from + pictures as f32 / PATCHES_ACROSS as f32).min(1.0);

            art[place / PATCHES_ACROSS].mean((from, to), rows).vivider()
        })
    })
}

fn spline(at: f32, patches: usize) -> [(usize, f32); 4] {
    let place = at.mul_add(patches as f32, -0.5);
    let first = place.floor();

    let along = place - first;
    let back = 1.0 - along;

    let weights = [
        back.powi(3) / 6.0,
        (3.0f32.mul_add(along.powi(3), -6.0 * along * along) + 4.0) / 6.0,
        (3.0f32.mul_add(back.powi(3), -6.0 * back * back) + 4.0) / 6.0,
        along.powi(3) / 6.0,
    ];

    std::array::from_fn(|nth| {
        let patch = (first + nth as f32 - 1.0).clamp(0.0, (patches - 1) as f32);

        (patch as usize, weights[nth])
    })
}

fn smoothed(patches: &Patches, across: [(usize, f32); 4], down: [(usize, f32); 4]) -> Colour {
    let mut sum = [0.0; 3];

    for (row, high) in down {
        for (column, wide) in across {
            for (sum, channel) in sum.iter_mut().zip(patches[row][column].0) {
                *sum += channel * high * wide;
            }
        }
    }
    Colour(sum)
}

fn along(from: f32, to: f32, at: f32) -> f32 {
    motion::smooth(((at - from) / (to - from)).clamp(0.0, 1.0))
}

fn listed(down: f32) -> f32 {
    along(0.0, HEADING_TAKES, down)
}

fn middle(nth: usize, side: usize) -> f32 {
    (nth as f32 + 0.5) / side as f32
}

struct Dither(u32);

impl Dither {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;

        (self.0 >> 8) as f32 / (1_u32 << 24) as f32 - 0.5
    }
}

const DITHERED_FROM: u32 = 0x5245_534f;

pub(crate) fn ground_bgra(art: &[Pixels<'_>], tones: Tones) -> Option<Vec<u8>> {
    if art.is_empty() || !art.iter().all(|art| art.is_whole()) {
        return None;
    }

    let background = Colour::of(tones.background);
    let toned = |ink| {
        let legible = tones.under(ink);

        patches(art)
            .map(|row| row.map(|patch| patch.toned(background, legible, tones.seen_at_most())))
    };
    let headed = toned(tones.headed_in);
    let below = toned(tones.listed_in);

    let across: Vec<_> = (0..ACROSS)
        .map(|column| spline(middle(column, ACROSS), PATCHES_ACROSS))
        .collect();
    let mut dither = Dither(DITHERED_FROM);
    let mut bgra = Vec::with_capacity(ACROSS * DOWN * 4);

    for row in 0..DOWN {
        let at = middle(row, DOWN);
        let down = spline(at, PATCHES_DOWN);
        let listed = listed(at);
        let seen = 1.0 - along(0.0, 1.0, at);

        for column in &across {
            let colour =
                smoothed(&headed, *column, down).toward(smoothed(&below, *column, down), listed);
            let Colour([red, green, blue]) = background.toward(colour, seen);

            bgra.extend(
                [blue, green, red]
                    .map(|channel| (channel + dither.next()).round().clamp(0.0, FULL) as u8),
            );
            bgra.push(u8::MAX);
        }
    }
    Some(bgra)
}

fn brightest_but_a_few(picture: Pixels<'_>, tones: Tones) -> Colour {
    let step = (picture.width.max(picture.height) / 64).max(1);
    let mut held: Vec<Colour> = (0..picture.height)
        .step_by(step)
        .flat_map(|row| {
            (0..picture.width)
                .step_by(step)
                .map(move |column| picture.at(column, row))
        })
        .collect();

    held.sort_by(|one, other| {
        let brighter = other.luminance().total_cmp(&one.luminance());

        match tones.ground {
            Ground::Dark => brighter,
            Ground::Light => brighter.reverse(),
        }
    });

    held[(held.len() as f32 * BRIGHTEST_PASSED_OVER) as usize]
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Edge {
    Left,
    Right,
}

pub(crate) fn picture_bgra(picture: Pixels<'_>, tones: Tones, against: Edge) -> Option<Vec<u8>> {
    if !picture.is_whole() {
        return None;
    }

    let washed = tones.washed_toward();
    let headed = tones.under(tones.headed_in);
    let below = tones.under(tones.listed_in);
    let brightest = brightest_but_a_few(picture, tones);

    let headed_share = brightest.seen_through(washed, headed, 1.0);
    let below_share = brightest.seen_through(washed, below, 1.0);
    let mut bgra = Vec::with_capacity(picture.width * picture.height * 4);

    for row in 0..picture.height {
        let down = middle(row, picture.height);
        let listed = listed(down);
        let sunk = 1.0 - along(PICTURE_DISSOLVES_FROM, 1.0, down);

        for column in 0..picture.width {
            let across = middle(column, picture.width);
            let from_the_page = match against {
                Edge::Right => across,
                Edge::Left => 1.0 - across,
            };
            let art = picture.at(column, row);
            let shown = |share: f32, legible: Legible| {
                let toned = washed.toward(art, share);

                if legible.under(toned) {
                    toned
                } else {
                    art.toned(washed, legible, 1.0)
                }
            };
            let Colour([red, green, blue]) =
                shown(headed_share, headed).toward(shown(below_share, below), listed);
            let seen =
                PICTURE_SEEN * sunk * along(0.0, 1.0 - PICTURE_DISSOLVES_FROM, from_the_page);

            bgra.extend([blue, green, red, seen * FULL].map(|channel| channel.round() as u8));
        }
    }
    Some(bgra)
}

pub(crate) fn tint(colour: u32, tones: Tones) -> u32 {
    let colour = Colour::of(colour);
    let bar = Colour::of(tones.background);
    let legible = tones.under(tones.headed_in);

    let washed = match tones.ground {
        Ground::Light => colour.toned(bar, legible, BAR_SEEN_ON_THE_LIGHT),

        Ground::Dark => {
            let quiet = legible.and_no_brighter_than(brightest_wash_over(bar));
            let glowing = colour.toned(LIGHTEST, Legible::NoDarkerThan(bar.luminance()), 1.0);

            if theme::is_grey(tones.background) {
                glowing.toned(DARKEST, quiet, 1.0)
            } else {
                glowing.toned(bar, quiet, tones.seen_at_most())
            }
        }
    };

    washed.whole()
}

fn brightest_wash_over(bar: Colour) -> f32 {
    (bar.luminance() + DIMMEST).mul_add(WASH_STANDS_OFF_THE_BAR_BY, -DIMMEST)
}

#[cfg(test)]
mod tests {
    use std::thread;

    use ahash::AHashSet;
    use resonate_core::{Appearance, Following, TextSize, Theme};

    use super::*;

    const SIDE: usize = 48;

    fn painted(colour_at: impl Fn(usize, usize) -> u32) -> Vec<u8> {
        let mut bgra = Vec::with_capacity(SIDE * SIDE * 4);

        for row in 0..SIDE {
            for column in 0..SIDE {
                let [_, red, green, blue] = colour_at(column, row).to_be_bytes();

                bgra.extend([blue, green, red, u8::MAX]);
            }
        }
        bgra
    }

    fn of(bgra: &[u8]) -> Pixels<'_> {
        Pixels {
            width: SIDE,
            height: SIDE,
            bgra,
        }
    }

    fn covers() -> Vec<Vec<u8>> {
        vec![
            painted(|_, _| 0xff_ff_ff),
            painted(|_, _| 0x00_00_00),
            painted(|_, _| 0xff_e0_10),
            painted(|_, _| 0x10_20_f0),
            painted(|column, row| {
                if (column / 6 + row / 6) % 2 == 0 {
                    0xff_ff_ff
                } else {
                    0
                }
            }),
            painted(|column, row| ((column * 5) as u32) << 16 | ((row * 5) as u32) << 8 | 0x80),
        ]
    }

    fn wearing(theme: Theme) -> Tones {
        theme::wear(Appearance {
            theme,
            accent: None,
            text_size: TextSize::Medium,
            follows: Following {
                scheme: false,
                text: false,
            },
        });
        Tones::of_the_theme()
    }

    fn pixel(bgra: &[u8], at: usize) -> u32 {
        u32::from_be_bytes([0, bgra[at * 4 + 2], bgra[at * 4 + 1], bgra[at * 4]])
    }

    const A_DITHERS_ROUNDING: f32 = 0.94;

    fn a_page_reads_over(cover: &[u8], tones: Tones, named: &str) {
        let ground = ground_bgra(&[of(cover)], tones).expect("a ground of a whole cover");
        let picture =
            picture_bgra(of(cover), tones, Edge::Right).expect("a picture of a whole cover");

        for (ink, rows) in [
            (tones.headed_in, 0.0..1.0),
            (tones.listed_in, HEADING_TAKES..1.0),
        ] {
            let bar = READS_AT.min(theme::contrast(ink, tones.raised)) * A_DITHERS_ROUNDING;
            let within = |row: usize, side: usize| rows.contains(&middle(row, side));

            let of_the_ground = (0..ACROSS * DOWN)
                .filter(|at| within(at / ACROSS, DOWN))
                .map(|at| pixel(&ground, at));
            let of_the_picture = (0..SIDE * SIDE)
                .filter(|at| within(at / SIDE, SIDE))
                .map(|at| pixel(&picture, at));

            let drawn: AHashSet<u32> = of_the_ground.chain(of_the_picture).collect();

            for under in drawn {
                assert!(
                    theme::contrast(ink, under) >= bar,
                    "{named}: {ink:06x} over {under:06x}"
                );
            }
        }
    }

    #[test]
    fn a_page_reads_over_the_ground_and_picture_of_any_cover_in_every_theme() {
        let _alone = theme::alone();
        let worn: Vec<_> = Theme::ALL
            .into_iter()
            .map(|theme| (theme, wearing(theme)))
            .collect();

        thread::scope(|scope| {
            for (nth, cover) in covers().into_iter().enumerate() {
                let worn = &worn;

                scope.spawn(move || {
                    for (theme, tones) in worn {
                        a_page_reads_over(&cover, *tones, &format!("{theme:?}, cover {nth}"));
                    }
                });
            }
        });
    }

    #[test]
    fn a_ground_opens_in_the_covers_colour_and_ends_in_the_panes_own() {
        let _alone = theme::alone();
        let tones = wearing(Theme::Resonate);
        let red = painted(|_, _| 0xd0_20_20);

        let ground = ground_bgra(&[of(&red)], tones).expect("a ground of a red cover");
        let [_, reds, greens, _] = pixel(&ground, ACROSS / 2).to_be_bytes();
        let last = pixel(&ground, ACROSS * DOWN - 1);

        assert!(
            reds > greens + 20,
            "it opens in {reds} red to {greens} green"
        );

        for (drawn, own) in last
            .to_be_bytes()
            .into_iter()
            .zip(tones.background.to_be_bytes())
        {
            assert!(drawn.abs_diff(own) <= 1, "{last:06x} at its foot");
        }
    }

    const A_TENTH_FALLS_AT_MOST: f32 = 0.25;

    #[test]
    fn a_ground_fades_a_little_at_a_time_and_never_drops_at_the_headings_foot() {
        let _alone = theme::alone();

        for theme in [Theme::Resonate, Theme::Charcoal, Theme::Amoled] {
            let tones = wearing(theme);
            let white = painted(|_, _| 0xff_ff_ff);

            let ground = ground_bgra(&[of(&white)], tones).expect("a ground of a white cover");

            let lit: Vec<f32> = (0..DOWN)
                .map(|row| {
                    let across = row * ACROSS..(row + 1) * ACROSS;

                    across.map(|at| f32::from(ground[at * 4 + 1])).sum::<f32>() / ACROSS as f32
                })
                .collect();
            let whole = lit[0] - lit[DOWN - 1];
            let steepest = lit
                .windows(DOWN / 10)
                .map(|tenth| tenth[0] - tenth[tenth.len() - 1])
                .fold(0.0, f32::max);

            assert!(
                steepest <= whole * A_TENTH_FALLS_AT_MOST,
                "{theme:?} falls {steepest} of {whole} in a tenth of its height"
            );
        }
    }

    #[test]
    fn several_covers_lie_side_by_side_across_one_ground() {
        let _alone = theme::alone();
        let tones = wearing(Theme::Resonate);
        let red = painted(|_, _| 0xd0_20_20);
        let blue = painted(|_, _| 0x20_20_d0);

        let ground = ground_bgra(&[of(&red), of(&blue)], tones).expect("a ground of two covers");
        let [_, reds, _, blues] = pixel(&ground, ACROSS / 8).to_be_bytes();
        let [_, reds_after, _, blues_after] = pixel(&ground, ACROSS - ACROSS / 8).to_be_bytes();

        assert!(reds > blues && blues_after > reds_after);
    }

    #[test]
    fn a_picture_dissolves_toward_the_page_and_its_foot_whichever_edge_it_stands_against() {
        let _alone = theme::alone();
        let tones = wearing(Theme::Resonate);
        let cover = painted(|_, _| 0x60_80_a0);

        let seen = |against, column: usize, row: usize| {
            picture_bgra(of(&cover), tones, against).expect("a picture")
                [(row * SIDE + column) * 4 + 3]
        };

        assert!(seen(Edge::Right, SIDE - 1, 0) > 220);
        assert!(seen(Edge::Right, 0, 0) < 4);
        assert!(seen(Edge::Right, SIDE - 1, SIDE - 1) < 4);
        assert!(seen(Edge::Left, 0, 0) > 220);
        assert!(seen(Edge::Left, SIDE - 1, 0) < 4);
    }

    #[test]
    fn a_picture_short_of_its_bytes_grounds_nothing() {
        let _alongside = theme::alongside();
        let tones = Tones::of_the_theme();
        let short = Pixels {
            width: 4,
            height: 4,
            bgra: &[0; 12],
        };

        assert_eq!(ground_bgra(&[short], tones), None);
        assert_eq!(ground_bgra(&[], tones), None);
        assert_eq!(picture_bgra(short, tones, Edge::Right), None);
    }

    const COVER_COLOURS: [u32; 6] = [
        0xff_ff_ff, 0xff_e0_10, 0x10_20_f0, 0x58_e0_70, 0x0a_10_30, 0x00_00_00,
    ];

    const A_CHANNELS_ROUNDING: f32 = 0.02;

    #[test]
    fn the_bars_tint_lifts_a_dark_bar_a_little_and_never_darkens_it() {
        let _alone = theme::alone();

        for theme in Theme::ALL
            .into_iter()
            .filter(|theme| theme.ground() == Ground::Dark)
        {
            wearing(theme);

            let tones = Tones::of_the_bar();
            let bar = theme::luminance(tones.background) + DIMMEST;

            for colour in COVER_COLOURS {
                let tinted = tint(colour, tones);
                let stands_off = (theme::luminance(tinted) + DIMMEST) / bar;

                assert!(
                    (1.0 - A_CHANNELS_ROUNDING..=WASH_STANDS_OFF_THE_BAR_BY + A_CHANNELS_ROUNDING)
                        .contains(&stands_off),
                    "{theme:?}: {colour:06x} washes the bar in {tinted:06x}, {stands_off:.3}"
                );
            }
        }
    }

    #[test]
    fn a_neutral_bar_is_tinted_in_the_covers_own_hue_with_no_grey_mixed_in() {
        let _alone = theme::alone();

        for theme in [
            Theme::Resonate,
            Theme::Graphite,
            Theme::Charcoal,
            Theme::Amoled,
        ] {
            wearing(theme);

            let [_, red, green, blue] = tint(0x00_e0_00, Tones::of_the_bar()).to_be_bytes();

            assert!(green > 0, "{theme:?} washes the bar in nothing");
            assert_eq!([red, blue], [0, 0], "{theme:?}");
        }
    }

    #[test]
    fn the_bars_tint_keeps_its_faintest_words_readable() {
        let _alone = theme::alone();

        for theme in Theme::ALL {
            wearing(theme);

            let tones = Tones::of_the_bar();
            let bar = READS_AT.min(theme::contrast(tones.headed_in, tones.raised));

            for colour in COVER_COLOURS {
                let tinted = tint(colour, tones);

                assert!(
                    theme::contrast(tones.headed_in, tinted) >= bar * A_DITHERS_ROUNDING,
                    "{theme:?}: {:06x} over {tinted:06x}",
                    tones.headed_in
                );
            }
        }
    }
}
