use std::time::Instant;

use gpui::Rgba;

use crate::motion::{self, GLIDES_OVER};

const KNEE_ENCODED: f32 = 0.040_45;

const KNEE_LINEAR: f32 = 0.003_130_8;

fn linear(encoded: f32) -> f32 {
    if encoded <= KNEE_ENCODED {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    }
}

fn encoded(linear: f32) -> f32 {
    if linear <= KNEE_LINEAR {
        linear * 12.92
    } else {
        1.055f32.mul_add(linear.powf(1.0 / 2.4), -0.055)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Wash {
    light: [f32; 3],
    strength: f32,
}

impl Wash {
    pub(crate) const NONE: Self = Self {
        light: [0.0; 3],
        strength: 0.0,
    };

    pub(crate) fn of(shade: Option<u32>) -> Self {
        shade.map_or(Self::NONE, |shade| Self {
            light: [16, 8, 0].map(|shift| linear(((shade >> shift) & 0xff) as f32 / 255.0)),
            strength: 1.0,
        })
    }

    pub(crate) fn is_none(self) -> bool {
        self.strength <= 0.0
    }

    pub(crate) fn toward(self, other: Self, share: f32) -> Self {
        let strength = motion::between(self.strength, other.strength, share);

        if strength <= 0.0 {
            return Self::NONE;
        }

        let weighed = |nth: usize| {
            motion::between(
                self.light[nth] * self.strength,
                other.light[nth] * other.strength,
                share,
            ) / strength
        };

        Self {
            light: [weighed(0), weighed(1), weighed(2)],
            strength,
        }
    }

    pub(crate) fn seen(self, alpha: f32) -> Rgba {
        let [r, g, b] = self.light.map(encoded);

        Rgba {
            r,
            g,
            b,
            a: self.strength * alpha,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Glide {
    from: Wash,
    to: Wash,
    began: Option<Instant>,
    serial: u64,
}

impl Default for Glide {
    fn default() -> Self {
        Self {
            from: Wash::NONE,
            to: Wash::NONE,
            began: None,
            serial: 0,
        }
    }
}

impl Glide {
    pub(crate) fn toward(&mut self, wash: Wash, now: Instant) {
        if wash == self.to {
            return;
        }

        self.from = self.drawn(now);
        self.to = wash;
        self.began = Some(now);
        self.serial += 1;
    }

    pub(crate) fn lands_on(&mut self, wash: Wash) {
        self.from = wash;
        self.to = wash;
        self.began = None;
    }

    pub(crate) fn is_gliding(&self, now: Instant) -> bool {
        self.share(now) < 1.0
    }

    pub(crate) fn ends(&self) -> (Wash, Wash) {
        (self.from, self.to)
    }

    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    fn drawn(&self, now: Instant) -> Wash {
        self.from.toward(self.to, motion::smooth(self.share(now)))
    }

    fn share(&self, now: Instant) -> f32 {
        self.began.map_or(1.0, |began| {
            let gone = now.saturating_duration_since(began);

            (gone.as_secs_f32() / GLIDES_OVER.as_secs_f32()).min(1.0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEAL: u32 = 0x10_30_30;
    const PLUM: u32 = 0x38_10_38;

    fn lit(wash: Wash) -> f32 {
        let [red, green, blue] = wash.light;

        (0.2126 * red + 0.7152 * green + 0.0722 * blue) * wash.strength
    }

    fn furthest_apart(one: Wash, other: Wash) -> f32 {
        let one = one.seen(1.0);
        let other = other.seen(1.0);

        [
            one.r - other.r,
            one.g - other.g,
            one.b - other.b,
            one.a - other.a,
        ]
        .into_iter()
        .map(f32::abs)
        .fold(0.0, f32::max)
    }

    #[test]
    fn a_wash_never_dips_below_both_songs_on_its_way_between_them() {
        let (from, to) = (Wash::of(Some(TEAL)), Wash::of(Some(PLUM)));

        let dimmest = lit(from).min(lit(to));

        for step in 0..=20u8 {
            let between = from.toward(to, f32::from(step) / 20.0);

            assert!(lit(between) >= dimmest - 1e-6, "{step}: {between:?}");
            assert!((between.strength - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn a_skip_midway_glides_on_from_the_colour_drawn() {
        let start = Instant::now();
        let midway = start + GLIDES_OVER / 2;
        let mut glide = Glide::default();

        glide.lands_on(Wash::of(Some(TEAL)));
        glide.toward(Wash::of(Some(PLUM)), start);

        let before = glide.drawn(midway);

        glide.toward(Wash::of(Some(TEAL)), midway);

        let after = glide.drawn(midway);

        assert!(furthest_apart(before, after) < 1e-3);
        assert!(glide.is_gliding(midway));
        assert!(!glide.is_gliding(midway + GLIDES_OVER));
    }

    #[test]
    fn a_wash_with_nothing_beside_it_keeps_its_hue_as_it_fades() {
        let teal = Wash::of(Some(TEAL));
        let fading = teal.toward(Wash::NONE, 0.5);

        assert!((fading.strength - 0.5).abs() < 1e-6);
        assert!(
            furthest_apart(
                Wash {
                    strength: 1.0,
                    ..fading
                },
                teal
            ) < 1e-3
        );
        assert!(teal.toward(Wash::NONE, 1.0).is_none());
    }

    #[test]
    fn a_shade_is_drawn_as_it_was_given() {
        let shown = Wash::of(Some(PLUM)).seen(1.0);
        let given = gpui::rgb(PLUM);

        assert!((shown.r - given.r).abs() < 1e-3);
        assert!((shown.g - given.g).abs() < 1e-3);
        assert!((shown.b - given.b).abs() < 1e-3);
    }
}
