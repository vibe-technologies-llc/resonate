use crate::{Cover, Error, Result};

pub const COVER_SIDE: u32 = 160;

const CHANNELS: usize = 3;
const BANDS: f32 = 14.0;
const TURN: f32 = 360.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Colour {
    red: f32,
    green: f32,
    blue: f32,
}

impl Colour {
    fn of_hue(hue: f32, saturation: f32, value: f32) -> Self {
        let sector = (hue.rem_euclid(TURN) / 60.0).floor();
        let within = hue.rem_euclid(TURN) / 60.0 - sector;
        let low = value * (1.0 - saturation);
        let falling = value * (1.0 - saturation * within);
        let rising = value * (1.0 - saturation * (1.0 - within));

        let (red, green, blue) = match sector as u8 {
            0 => (value, rising, low),
            1 => (falling, value, low),
            2 => (low, value, rising),
            3 => (low, falling, value),
            4 => (rising, low, value),
            _ => (value, low, falling),
        };

        Self { red, green, blue }
    }

    fn towards(self, other: Self, along: f32) -> Self {
        Self {
            red: self.red + (other.red - self.red) * along,
            green: self.green + (other.green - self.green) * along,
            blue: self.blue + (other.blue - self.blue) * along,
        }
    }

    fn bytes(self) -> [u8; CHANNELS] {
        [self.red, self.green, self.blue].map(|level| (level.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

fn pixels(cover: Cover) -> Vec<u8> {
    let hue = (cover.seed.wrapping_mul(0x9e37_79b9) % 360) as f32;
    let from = Colour::of_hue(hue, 0.65, 0.92);
    let to = Colour::of_hue(hue + 140.0, 0.75, 0.35);
    let ring = Colour::of_hue(hue + 40.0, 0.25, 0.98);
    let side = COVER_SIDE as f32;
    let centre = side * (0.3 + (cover.seed % 5) as f32 * 0.1);
    let radius = side * 0.22;
    let mut pixels = Vec::with_capacity(COVER_SIDE as usize * COVER_SIDE as usize * CHANNELS);

    for row in 0..COVER_SIDE {
        for column in 0..COVER_SIDE {
            let (x, y) = (column as f32, row as f32);

            let along = ((x + y) / (2.0 * side) * BANDS).floor() / BANDS;
            let distance = ((x - centre).powi(2) + (y - side * 0.5).powi(2)).sqrt();
            let shaded = from.towards(to, along);

            let colour = if (distance - radius).abs() < side * 0.03 {
                shaded.towards(ring, 0.7)
            } else {
                shaded
            };

            pixels.extend_from_slice(&colour.bytes());
        }
    }
    pixels
}

impl Cover {
    pub fn png(self) -> Result<Vec<u8>> {
        let failed = |source| Error::Cover {
            side: COVER_SIDE,
            source: Box::new(source),
        };
        let mut written = Vec::new();

        let mut encoder = png::Encoder::new(&mut written, COVER_SIDE, COVER_SIDE);

        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        encoder.set_filter(png::Filter::Adaptive);

        let mut writer = encoder.write_header().map_err(failed)?;

        writer.write_image_data(&pixels(self)).map_err(failed)?;
        writer.finish().map_err(failed)?;
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    const EXPORTED_COVER_BYTES_AT_MOST: usize = 4_096;

    #[test]
    fn a_cover_is_a_png_and_the_same_seed_draws_the_same_one() {
        let one = Cover { seed: 7 }.png().expect("a cover");
        let again = Cover { seed: 7 }.png().expect("a cover");
        let other = Cover { seed: 8 }.png().expect("a cover");

        assert!(one.starts_with(&PNG_SIGNATURE));
        assert_eq!(one, again);
        assert_ne!(one, other);
    }

    #[test]
    fn a_cover_stays_small_enough_to_check_in_beside_its_scene() {
        for seed in 0..32 {
            let cover = Cover { seed }.png().expect("a cover");

            assert!(
                cover.len() <= EXPORTED_COVER_BYTES_AT_MOST,
                "seed {seed} drew {} bytes",
                cover.len()
            );
        }
    }
}
