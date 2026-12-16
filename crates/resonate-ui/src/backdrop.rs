use std::f32::consts::TAU;

use resonate_core::Ground;

use crate::{motion, theme};

pub(crate) const GLOWS: usize = 4;

pub(crate) const GRAIN_SIDE: usize = 256;

const GRAIN_MASK: usize = GRAIN_SIDE - 1;

const GRAIN_SEED: u64 = 0x5245_534f_4e41_5445;

const GRAIN_HIGH_PASS_ROUNDS: usize = 2;

const GRAIN_SIGMA_REACH: f32 = 3.0;

const GRAIN_BRIGHT_REACH: f32 = 2.0;

const GRAIN_DEEP_REACH: f32 = 7.0;

const SAMPLED_AT_MOST: usize = 4_096;

const BITS_KEPT: u32 = 3;

const OPAQUE_FROM: u8 = 0x80;

const PLAIN_WEIGHS: f32 = 0.25;

const APART_AT_LEAST: u32 = 64 * 64;

const SPREAD_TOWARD_WHITE: f32 = 0.22;

const DEEPENED_BY: f32 = 0.3;

const ACCENT_ON_THE_GROUND: f32 = 0.45;

const ACCENT_BESIDE_THE_GROUND: f32 = 0.7;

const ACROSS_TURNS_SLOWER_BY: f32 = 1.37;

const SWELLS_BY: f32 = 0.14;

const EDDIES_BY: f32 = 0.04;

const EDDIES_FASTER_BY: f32 = 2.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Backdrop {
    pub(crate) ground: u32,
    pub(crate) glows: [u32; GLOWS],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glow {
    pub(crate) across: f32,
    pub(crate) down: f32,
    pub(crate) radius: f32,
}

#[derive(Clone, Copy)]
struct Path {
    across: f32,
    down: f32,
    radius: f32,
    sway: f32,
    period_seconds: f32,
    phase: f32,
}

const PATHS: [Path; GLOWS] = [
    Path {
        across: 0.26,
        down: 0.28,
        radius: 0.34,
        sway: 0.16,
        period_seconds: 23.0,
        phase: 0.0,
    },
    Path {
        across: 0.75,
        down: 0.3,
        radius: 0.3,
        sway: 0.15,
        period_seconds: 31.0,
        phase: 1.9,
    },
    Path {
        across: 0.3,
        down: 0.74,
        radius: 0.32,
        sway: 0.16,
        period_seconds: 27.0,
        phase: 3.7,
    },
    Path {
        across: 0.73,
        down: 0.72,
        radius: 0.28,
        sway: 0.16,
        period_seconds: 37.0,
        phase: 5.1,
    },
];

#[derive(Clone, Copy, Default)]
struct Bin {
    red: u64,
    green: u64,
    blue: u64,
    count: u64,
}

impl Bin {
    fn colour(self) -> u32 {
        let mean = |sum: u64| u32::try_from(sum / self.count.max(1)).unwrap_or(0xff);

        (mean(self.red) << 16) | (mean(self.green) << 8) | mean(self.blue)
    }

    #[expect(clippy::cast_precision_loss, reason = "a weight only orders the bins")]
    fn weight(self) -> f32 {
        self.count as f32 * (PLAIN_WEIGHS + chroma(self.colour()))
    }
}

fn channels(colour: u32) -> [u32; 3] {
    [(colour >> 16) & 0xff, (colour >> 8) & 0xff, colour & 0xff]
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a channel is at most 255, exact in an f32"
)]
fn chroma(colour: u32) -> f32 {
    let [red, green, blue] = channels(colour);

    let most = red.max(green).max(blue);
    let least = red.min(green).min(blue);

    (most - least) as f32 / 255.0
}

fn apart(one: u32, other: u32) -> bool {
    let distance: u32 = channels(one)
        .into_iter()
        .zip(channels(other))
        .map(|(one, other)| one.abs_diff(other).pow(2))
        .sum();

    distance >= APART_AT_LEAST
}

fn bin_of(red: u8, green: u8, blue: u8) -> usize {
    let kept = |channel: u8| usize::from(channel >> (8 - BITS_KEPT));

    (kept(red) << (2 * BITS_KEPT)) | (kept(green) << BITS_KEPT) | kept(blue)
}

impl Backdrop {
    pub(crate) fn sampled(width: usize, height: usize, bgra: &[u8]) -> Option<Self> {
        let pixels = width.checked_mul(height)?;

        if pixels == 0 || bgra.len() < pixels * 4 {
            return None;
        }

        let stride = (pixels / SAMPLED_AT_MOST).isqrt().max(1);
        let mut bins = vec![Bin::default(); 1 << (3 * BITS_KEPT)];

        for row in (0..height).step_by(stride) {
            for column in (0..width).step_by(stride) {
                let at = (row * width + column) * 4;
                let [blue, green, red, alpha] =
                    [bgra[at], bgra[at + 1], bgra[at + 2], bgra[at + 3]];

                if alpha < OPAQUE_FROM {
                    continue;
                }

                let bin = &mut bins[bin_of(red, green, blue)];

                bin.red += u64::from(red);
                bin.green += u64::from(green);
                bin.blue += u64::from(blue);
                bin.count += 1;
            }
        }

        let mut held: Vec<Bin> = bins.into_iter().filter(|bin| bin.count > 0).collect();

        let ground = held.iter().max_by_key(|bin| bin.count)?.colour();

        held.sort_by(|one, other| other.weight().total_cmp(&one.weight()));

        let mut glows: Vec<u32> = Vec::with_capacity(GLOWS);

        for bin in held {
            let colour = bin.colour();

            if apart(ground, colour) && glows.iter().all(|glow| apart(*glow, colour)) {
                glows.push(colour);
            }

            if glows.len() == GLOWS {
                break;
            }
        }

        if glows.is_empty() {
            glows.push(ground);
        }

        let found = glows.len();

        while glows.len() < GLOWS {
            let from = glows[glows.len() - found];
            let spread = if glows.len() % 2 == 1 {
                theme::lifted(from, SPREAD_TOWARD_WHITE)
            } else {
                motion::blended(from, 0, DEEPENED_BY)
            };

            glows.push(spread);
        }

        Some(Self {
            ground,
            glows: glows.try_into().ok()?,
        })
    }

    pub(crate) fn of_the_accent(accent: u32, ground: u32) -> Self {
        Self {
            ground: motion::blended(ground, accent, ACCENT_ON_THE_GROUND),
            glows: [
                accent,
                theme::lifted(accent, SPREAD_TOWARD_WHITE),
                motion::blended(accent, 0, DEEPENED_BY),
                motion::blended(ground, accent, ACCENT_BESIDE_THE_GROUND),
            ],
        }
    }
}

pub(crate) fn glow(nth: usize, seconds: f32) -> Glow {
    let path = PATHS[nth % GLOWS];
    let turn = TAU * seconds / path.period_seconds + path.phase;

    let eddy = turn.mul_add(EDDIES_FASTER_BY, path.phase);

    Glow {
        across: EDDIES_BY.mul_add(
            eddy.sin(),
            path.sway
                .mul_add((turn / ACROSS_TURNS_SLOWER_BY).sin(), path.across),
        ),
        down: EDDIES_BY.mul_add(
            (eddy / ACROSS_TURNS_SLOWER_BY).cos(),
            path.sway.mul_add(turn.cos(), path.down),
        ),
        radius: path.radius * SWELLS_BY.mul_add((turn / 2.0).sin(), 1.0),
    }
}

pub(crate) fn grain_bgra(ground: Ground) -> Vec<u8> {
    let field = high_pass_grain();
    let mut bgra = Vec::with_capacity(GRAIN_SIDE * GRAIN_SIDE * 4);
    let (light_reach, dark_reach) = match ground {
        Ground::Dark => (GRAIN_BRIGHT_REACH, GRAIN_DEEP_REACH),
        Ground::Light => (GRAIN_DEEP_REACH, GRAIN_BRIGHT_REACH),
    };

    for sample in field {
        let (shade, alpha) = if sample >= 0.0 {
            (
                u8::MAX,
                (sample * light_reach).round().clamp(0.0, 255.0) as u8,
            )
        } else {
            (0_u8, (-sample * dark_reach).round().clamp(0.0, 255.0) as u8)
        };

        bgra.extend_from_slice(&[shade, shade, shade, alpha]);
    }
    bgra
}

fn high_pass_grain() -> Vec<f32> {
    let total = GRAIN_SIDE * GRAIN_SIDE;
    let mut state = GRAIN_SEED;
    let mut field = Vec::with_capacity(total);

    for _ in 0..total {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);

        let mut mixed = state;

        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^= mixed >> 31;

        let unit = ((mixed >> 40) as f32) * (1.0 / ((1_u32 << 24) as f32));

        field.push(unit.mul_add(2.0, -1.0));
    }

    let mut next = vec![0.0_f32; total];

    for _ in 0..GRAIN_HIGH_PASS_ROUNDS {
        for y in 0..GRAIN_SIDE {
            let up = ((y + GRAIN_MASK) & GRAIN_MASK) * GRAIN_SIDE;
            let row = y * GRAIN_SIDE;
            let down = ((y + 1) & GRAIN_MASK) * GRAIN_SIDE;

            for x in 0..GRAIN_SIDE {
                let left = (x + GRAIN_MASK) & GRAIN_MASK;
                let right = (x + 1) & GRAIN_MASK;

                let blurred = (field[up + left]
                    + field[up + x] * 2.0
                    + field[up + right]
                    + field[row + left] * 2.0
                    + field[row + x] * 4.0
                    + field[row + right] * 2.0
                    + field[down + left]
                    + field[down + x] * 2.0
                    + field[down + right])
                    * (1.0 / 16.0);

                next[row + x] = field[row + x] - blurred;
            }
        }

        std::mem::swap(&mut field, &mut next);
    }

    let variance = field.iter().map(|sample| sample * sample).sum::<f32>() / total as f32;
    let reach = (variance.sqrt() * GRAIN_SIGMA_REACH).max(f32::EPSILON);

    for sample in &mut field {
        *sample = (*sample / reach).clamp(-1.0, 1.0);
    }
    field
}

#[cfg(test)]
mod tests {
    use super::*;

    fn painted(width: usize, height: usize, colour_at: impl Fn(usize, usize) -> u32) -> Vec<u8> {
        let mut bgra = Vec::with_capacity(width * height * 4);

        for row in 0..height {
            for column in 0..width {
                let [red, green, blue] = channels(colour_at(column, row));
                let byte = |channel: u32| u8::try_from(channel).expect("a channel fits a byte");

                bgra.extend([byte(blue), byte(green), byte(red), 0xff]);
            }
        }
        bgra
    }

    #[test]
    fn a_cover_of_one_colour_grounds_the_backdrop_in_it_and_glows_in_its_shades() {
        let teal = 0x20_8c_8c;
        let bgra = painted(16, 16, |_, _| teal);

        let backdrop = Backdrop::sampled(16, 16, &bgra).expect("a backdrop of a whole cover");

        assert_eq!(backdrop.ground, teal);
        assert_eq!(backdrop.glows[0], teal);
        assert_eq!(backdrop.glows[1], theme::lifted(teal, SPREAD_TOWARD_WHITE));
        assert!(
            backdrop.glows.iter().all(|glow| chroma(*glow) > 0.0),
            "{backdrop:?}"
        );
    }

    #[test]
    fn the_bytes_are_read_as_gpui_keeps_them_blue_first() {
        let bgra = [0x00, 0x00, 0xff, 0xff].repeat(4);

        let backdrop = Backdrop::sampled(2, 2, &bgra).expect("a backdrop of four red pixels");

        assert_eq!(backdrop.ground, 0xff_00_00);
    }

    #[test]
    fn a_cover_of_two_colours_is_grounded_in_the_larger_and_glows_in_the_other() {
        let navy = 0x10_18_60;
        let amber = 0xe0_a0_10;

        let bgra = painted(30, 30, |column, _| if column < 20 { navy } else { amber });

        let backdrop = Backdrop::sampled(30, 30, &bgra).expect("a backdrop of a split cover");

        assert_eq!(backdrop.ground, navy);
        assert_eq!(backdrop.glows[0], amber);
        assert!(!backdrop.glows.contains(&navy), "{backdrop:?}");
    }

    #[test]
    fn a_vivid_patch_outranks_a_wider_grey_for_the_first_glow() {
        let grey = 0x60_60_60;
        let red = 0xe0_20_20;

        let bgra = painted(
            20,
            20,
            |column, row| {
                if column < 10 && row < 10 { red } else { grey }
            },
        );

        let backdrop = Backdrop::sampled(20, 20, &bgra).expect("a backdrop of a grey cover");

        assert_eq!(backdrop.ground, grey);
        assert_eq!(backdrop.glows[0], red);
    }

    #[test]
    fn a_large_cover_is_sampled_not_read_whole_and_still_finds_its_colours() {
        let green = 0x20_a0_40;
        let violet = 0x70_20_c0;

        let bgra = painted(512, 512, |_, row| if row < 300 { green } else { violet });

        let backdrop = Backdrop::sampled(512, 512, &bgra).expect("a backdrop of a large cover");

        assert_eq!(backdrop.ground, green);
        assert_eq!(backdrop.glows[0], violet);
    }

    #[test]
    fn transparent_pixels_are_passed_over() {
        let mut bgra = painted(4, 4, |_, _| 0x00_00_ff);

        bgra.chunks_mut(4).skip(1).for_each(|pixel| pixel[3] = 0);

        let backdrop = Backdrop::sampled(4, 4, &bgra).expect("one opaque pixel");

        assert_eq!(backdrop.ground, 0x00_00_ff);
    }

    #[test]
    fn too_few_bytes_or_no_pixel_at_all_is_no_backdrop() {
        assert_eq!(Backdrop::sampled(4, 4, &[0; 12]), None);
        assert_eq!(Backdrop::sampled(0, 4, &[]), None);
        assert_eq!(Backdrop::sampled(2, 1, &[0, 0, 0, 0, 0, 0, 0, 0]), None);
    }

    #[test]
    fn with_no_cover_the_backdrop_is_drawn_from_the_accent() {
        let accent = 0xc0_80_f0;
        let ground = 0x14_12_1c;

        let backdrop = Backdrop::of_the_accent(accent, ground);

        assert_eq!(backdrop.glows[0], accent);
        assert_eq!(
            backdrop.ground,
            motion::blended(ground, accent, ACCENT_ON_THE_GROUND)
        );
    }

    #[test]
    fn every_glow_flows_without_jumping_and_stays_over_the_stage() {
        let mut seconds = 0.0_f32;

        while seconds < 600.0 {
            for nth in 0..GLOWS {
                let now = glow(nth, seconds);
                let later = glow(nth, seconds + 1.0);

                assert!(
                    (0.0..=1.0).contains(&now.across),
                    "{nth} at {seconds}: {now:?}"
                );
                assert!(
                    (0.0..=1.0).contains(&now.down),
                    "{nth} at {seconds}: {now:?}"
                );
                assert!(
                    (later.across - now.across).abs() < 0.08
                        && (later.down - now.down).abs() < 0.08,
                    "{nth} at {seconds} moved too far in a second"
                );
            }

            seconds += 0.5;
        }
    }

    #[test]
    fn every_glow_crosses_the_stage_more_than_once_a_minute() {
        let travelled_over_a_minute = |nth: usize, from: f32| {
            (0..240)
                .map(|step| {
                    let at = (step as f32).mul_add(0.25, from);
                    let now = glow(nth, at);
                    let next = glow(nth, at + 0.25);

                    (next.across - now.across).hypot(next.down - now.down)
                })
                .sum::<f32>()
        };

        for nth in 0..GLOWS {
            for from in (0..600).step_by(30) {
                let travelled = travelled_over_a_minute(nth, from as f32);

                assert!(travelled > 1.2, "{nth} from {from}: {travelled}");
            }
        }
    }

    #[test]
    fn grain_tile_is_achromatic_zero_mean_and_mirrors_between_grounds() {
        for (ground, base) in [(Ground::Dark, 40.0_f32), (Ground::Light, 215.0_f32)] {
            let bgra = grain_bgra(ground);

            assert_eq!(bgra.len(), GRAIN_SIDE * GRAIN_SIDE * 4);

            let mut sum_delta = 0.0_f64;
            let mut lifted = 0_usize;
            let mut darkened = 0_usize;

            for pixel in bgra.as_chunks::<4>().0 {
                assert_eq!(pixel[0], pixel[1]);
                assert_eq!(pixel[1], pixel[2]);
                assert!(pixel[0] == 0 || pixel[0] == u8::MAX);
                assert!(pixel[3] <= GRAIN_DEEP_REACH as u8);

                let alpha = f32::from(pixel[3]) / 255.0;
                let blended = (f32::from(pixel[0]) - base).mul_add(alpha, base).round();
                let delta = blended - base;

                sum_delta += f64::from(delta);
                if delta > 0.0 {
                    lifted += 1;
                } else if delta < 0.0 {
                    darkened += 1;
                }
            }

            let mean = sum_delta / (GRAIN_SIDE * GRAIN_SIDE) as f64;

            assert!(mean.abs() < 0.5, "{ground:?} mean shift was {mean}");
            assert!(lifted > 1_000, "{ground:?} lifted only {lifted} pixels");
            assert!(
                darkened > 1_000,
                "{ground:?} darkened only {darkened} pixels"
            );
        }
    }
}
