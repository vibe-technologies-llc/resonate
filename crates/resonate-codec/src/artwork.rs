use std::{num::NonZeroU32, sync::LazyLock};

use image::{DynamicImage, RgbImage, RgbaImage};
use parking_lot::{Condvar, Mutex};

use crate::probe::{CoverArt, ImageFormat};

const CATMULL_ROM_SUPPORT: f32 = 2.0;
const CATMULL_ROM_B: f32 = 0.0;
const CATMULL_ROM_C: f32 = 0.5;

const SRGB_ENCODED_KNEE: f32 = 0.040_45;
const SRGB_LINEAR_KNEE: f32 = 0.003_130_8;
const SRGB_SLOPE: f32 = 12.92;
const SRGB_OFFSET: f32 = 0.055;
const SRGB_EXPONENT: f32 = 2.4;

const EIGHT_BIT_FULL_SCALE: f32 = 255.0;

const OPAQUE: f32 = 1.0;

const LARGEST_COVER_SIDE: u32 = 8_192;
const COVERS_DECODED_AT_ONCE: usize = 2;

const RGB: usize = 3;
const RGBA: usize = 4;

const LIKENESS_SIDE: u32 = 8;
const LIKENESS_CELLS: usize = (LIKENESS_SIDE * LIKENESS_SIDE) as usize;
const LIKENESS_BYTES: usize = LIKENESS_CELLS * RGB;
const ALIKE_WITHIN_A_ROOT_MEAN_SQUARE_OF: u32 = 12;
const ALIKE_WITHIN_SQUARED: u32 =
    ALIKE_WITHIN_A_ROOT_MEAN_SQUARE_OF * ALIKE_WITHIN_A_ROOT_MEAN_SQUARE_OF * LIKENESS_BYTES as u32;

static LINEAR_FROM_EIGHT_BIT: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|encoded| linear_from_srgb(encoded as f32 / EIGHT_BIT_FULL_SCALE))
});

const SRGB_TABLE_SIZE: usize = 4_096;
const SRGB_TABLE_MAX: f32 = (SRGB_TABLE_SIZE - 1) as f32;

struct SrgbTable {
    coarse: [u8; SRGB_TABLE_SIZE],
    boundaries: [f32; 255],
}

static EIGHT_BIT_FROM_LINEAR: LazyLock<SrgbTable> = LazyLock::new(|| {
    let coarse =
        std::array::from_fn(|slot| eight_bit(srgb_from_linear(slot as f32 / SRGB_TABLE_MAX)));
    let boundaries = std::array::from_fn(|step| {
        let target = step as u8;
        let mut boundary = linear_from_srgb((step as f32 + 0.5) / EIGHT_BIT_FULL_SCALE);

        while eight_bit(srgb_from_linear(boundary)) <= target {
            boundary = f32::from_bits(boundary.to_bits() + 1);
        }

        while boundary > 0.0 {
            let below = f32::from_bits(boundary.to_bits() - 1);

            if eight_bit(srgb_from_linear(below)) > target {
                boundary = below;
            } else {
                break;
            }
        }
        boundary
    });
    SrgbTable { coarse, boundaries }
});

#[inline]
fn eight_bit_srgb(linear: f32, table: &SrgbTable) -> u8 {
    let clamped = linear.clamp(0.0, 1.0);
    let slot = (clamped * SRGB_TABLE_MAX) as usize;
    let code = table.coarse[slot];

    if code < u8::MAX && clamped >= table.boundaries[usize::from(code)] {
        code + 1
    } else {
        code
    }
}

type Linear = [f32; RGBA];

pub struct Drawing(Decoded);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Raster {
    pub fn of(rgba: RgbaImage) -> Self {
        let (width, height) = rgba.dimensions();
        let mut bgra = rgba.into_raw();

        for pixel in bgra.as_chunks_mut::<RGBA>().0 {
            pixel.swap(0, 2);
        }
        Self {
            width,
            height,
            bgra,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Likeness([u8; LIKENESS_BYTES]);

impl Likeness {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        <[u8; LIKENESS_BYTES]>::try_from(bytes).ok().map(Self)
    }

    pub const fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn resembles(&self, other: &Self) -> bool {
        let squared: u32 = self
            .0
            .iter()
            .zip(&other.0)
            .map(|(one, another)| u32::from(one.abs_diff(*another)).pow(2))
            .sum();
        squared <= ALIKE_WITHIN_SQUARED
    }
}

enum Decoded {
    Rgb(RgbImage),
    Rgba(RgbaImage),
}

impl Drawing {
    pub fn of(art: &CoverArt) -> Option<Self> {
        read_art(art).map(|read| match read {
            DynamicImage::ImageRgb8(rgb) => Self(Decoded::Rgb(rgb)),
            other => Self(Decoded::Rgba(other.into_rgba8())),
        })
    }

    pub fn no_larger_than(&self, side: NonZeroU32) -> Option<Raster> {
        let plane = self.plane();

        if plane.width == 0 || plane.height == 0 {
            return None;
        }
        Some(match sides_within(plane.width, plane.height, side.get()) {
            Some((width, height)) => drawn_smaller_bgra(plane, width, height),
            None => plane.to_bgra(),
        })
    }

    pub fn squared(&self, side: NonZeroU32) -> Option<Raster> {
        let plane = self.plane();
        let square = plane.width.min(plane.height);

        if square == 0 {
            return None;
        }

        let cropped = plane.cropped(
            (plane.width - square) / 2,
            (plane.height - square) / 2,
            square,
        );
        Some(if square > side.get() {
            drawn_smaller_bgra(cropped, side.get(), side.get())
        } else {
            cropped.to_bgra()
        })
    }

    pub fn likeness(&self) -> Option<Likeness> {
        let plane = self.plane();

        if plane.width < LIKENESS_SIDE || plane.height < LIKENESS_SIDE {
            return None;
        }

        let mut summed = [[0.0_f32; RGB]; LIKENESS_CELLS];
        let mut counted = [0_u32; LIKENESS_CELLS];
        let mut row = vec![[0.0; RGBA]; plane.width as usize];

        for y in 0..plane.height {
            plane.linear(y, &mut row);

            let down = (y * LIKENESS_SIDE / plane.height) as usize;

            for (x, pixel) in (0_u32..).zip(&row) {
                let cell =
                    down * LIKENESS_SIDE as usize + (x * LIKENESS_SIDE / plane.width) as usize;
                let alpha = pixel[RGB];

                for (sum, channel) in summed[cell].iter_mut().zip(&pixel[..RGB]) {
                    *sum += channel * alpha;
                }

                counted[cell] += 1;
            }
        }

        let mut likeness = [0; LIKENESS_BYTES];

        for ((into, sums), count) in likeness
            .as_chunks_mut::<RGB>()
            .0
            .iter_mut()
            .zip(&summed)
            .zip(counted)
        {
            for (drawn, sum) in into.iter_mut().zip(sums) {
                *drawn = eight_bit(srgb_from_linear(sum / count as f32));
            }
        }
        Some(Likeness(likeness))
    }

    fn plane(&self) -> Plane<'_> {
        match &self.0 {
            Decoded::Rgb(rgb) => Plane::whole(rgb.as_raw(), RGB, rgb.width(), rgb.height()),
            Decoded::Rgba(rgba) => Plane::whole(rgba.as_raw(), RGBA, rgba.width(), rgba.height()),
        }
    }
}

#[derive(Clone, Copy)]
struct Plane<'a> {
    samples: &'a [u8],
    channels: usize,
    stride: usize,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
}

impl<'a> Plane<'a> {
    const fn whole(samples: &'a [u8], channels: usize, width: u32, height: u32) -> Self {
        Self {
            samples,
            channels,
            stride: width as usize * channels,
            left: 0,
            top: 0,
            width,
            height,
        }
    }

    const fn cropped(self, left: u32, top: u32, side: u32) -> Self {
        Self {
            left: self.left + left,
            top: self.top + top,
            width: side,
            height: side,
            ..self
        }
    }

    fn row_bytes(&self, y: u32) -> &'a [u8] {
        let start = (self.top + y) as usize * self.stride + self.left as usize * self.channels;
        let end = start + self.width as usize * self.channels;
        &self.samples[start..end]
    }

    fn linear(&self, y: u32, into: &mut [Linear]) {
        let linear = &*LINEAR_FROM_EIGHT_BIT;
        let bytes = self.row_bytes(y);

        if self.channels == RGB {
            for (held, pixel) in into.iter_mut().zip(bytes.as_chunks::<RGB>().0) {
                *held = [
                    linear[usize::from(pixel[0])],
                    linear[usize::from(pixel[1])],
                    linear[usize::from(pixel[2])],
                    OPAQUE,
                ];
            }
        } else {
            for (held, pixel) in into.iter_mut().zip(bytes.as_chunks::<RGBA>().0) {
                *held = [
                    linear[usize::from(pixel[0])],
                    linear[usize::from(pixel[1])],
                    linear[usize::from(pixel[2])],
                    f32::from(pixel[RGB]) / EIGHT_BIT_FULL_SCALE,
                ];
            }
        }
    }

    fn premultiplied(&self, y: u32, into: &mut [Linear]) {
        let linear = &*LINEAR_FROM_EIGHT_BIT;
        let bytes = self.row_bytes(y);

        if self.channels == RGB {
            for (held, pixel) in into.iter_mut().zip(bytes.as_chunks::<RGB>().0) {
                *held = [
                    linear[usize::from(pixel[0])],
                    linear[usize::from(pixel[1])],
                    linear[usize::from(pixel[2])],
                    OPAQUE,
                ];
            }
        } else {
            for (held, pixel) in into.iter_mut().zip(bytes.as_chunks::<RGBA>().0) {
                let alpha = f32::from(pixel[RGB]) / EIGHT_BIT_FULL_SCALE;

                *held = [
                    linear[usize::from(pixel[0])] * alpha,
                    linear[usize::from(pixel[1])] * alpha,
                    linear[usize::from(pixel[2])] * alpha,
                    alpha,
                ];
            }
        }
    }

    fn to_bgra(self) -> Raster {
        let mut bgra = vec![0; self.width as usize * self.height as usize * RGBA];
        let row_out = self.width as usize * RGBA;

        if self.channels == RGB {
            for (y, into) in (0..self.height).zip(bgra.chunks_exact_mut(row_out)) {
                for (drawn, pixel) in into
                    .as_chunks_mut::<RGBA>()
                    .0
                    .iter_mut()
                    .zip(self.row_bytes(y).as_chunks::<RGB>().0)
                {
                    drawn[0] = pixel[2];
                    drawn[1] = pixel[1];
                    drawn[2] = pixel[0];
                    drawn[3] = u8::MAX;
                }
            }
        } else {
            for (y, into) in (0..self.height).zip(bgra.chunks_exact_mut(row_out)) {
                for (drawn, pixel) in into
                    .as_chunks_mut::<RGBA>()
                    .0
                    .iter_mut()
                    .zip(self.row_bytes(y).as_chunks::<RGBA>().0)
                {
                    drawn[0] = pixel[2];
                    drawn[1] = pixel[1];
                    drawn[2] = pixel[0];
                    drawn[3] = pixel[3];
                }
            }
        }
        Raster {
            width: self.width,
            height: self.height,
            bgra,
        }
    }
}

struct TapSpan {
    first: u32,
    start: usize,
    len: usize,
}

struct TapsTable {
    spans: Vec<TapSpan>,
    weights: Vec<f32>,
    deepest: usize,
}

impl TapsTable {
    fn of(from: u32, to: u32) -> Self {
        let ratio = from as f32 / to as f32;
        let widened = if ratio < 1.0 { 1.0 } else { ratio };
        let reach = CATMULL_ROM_SUPPORT * widened;
        let approx_taps = ((2.0 * reach).ceil() as usize).saturating_add(2);
        let mut spans = Vec::with_capacity(to as usize);
        let mut weights = Vec::with_capacity(to as usize * approx_taps);
        let mut deepest = 0;

        for out in 0..to {
            let centre = (out as f32 + 0.5) * ratio;
            let first = ((centre - reach).floor() as i64).clamp(0, i64::from(from) - 1) as u32;

            let last = ((centre + reach).ceil() as i64).clamp(i64::from(first) + 1, i64::from(from))
                as u32;
            let centre = centre - 0.5;
            let start = weights.len();

            for at in first..last {
                weights.push(catmull_rom((at as f32 - centre) / widened));
            }

            let slice = &mut weights[start..];
            let sum: f32 = slice.iter().fold(0.0, |sum, weight| sum + weight);

            for weight in slice.iter_mut() {
                *weight /= sum;
            }

            let len = slice.len();

            deepest = deepest.max(len);
            spans.push(TapSpan { first, start, len });
        }
        Self {
            spans,
            weights,
            deepest,
        }
    }

    fn iter(&self) -> impl Iterator<Item = (u32, &[f32])> {
        self.spans
            .iter()
            .map(|span| (span.first, &self.weights[span.start..span.start + span.len]))
    }
}

fn unpremultiplied(value: f32, alpha: f32) -> f32 {
    if alpha > 0.0 {
        (value / alpha).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn catmull_rom(x: f32) -> f32 {
    let (b, c) = (CATMULL_ROM_B, CATMULL_ROM_C);
    let a = x.abs();

    let k = if a < 1.0 {
        (12.0 - 9.0 * b - 6.0 * c) * a.powi(3)
            + (-18.0 + 12.0 * b + 6.0 * c) * a.powi(2)
            + (6.0 - 2.0 * b)
    } else if a < 2.0 {
        (-b - 6.0 * c) * a.powi(3)
            + (6.0 * b + 30.0 * c) * a.powi(2)
            + (-12.0 * b - 48.0 * c) * a
            + (8.0 * b + 24.0 * c)
    } else {
        0.0
    };

    k / 6.0
}

struct Held {
    rows: Vec<Linear>,
    width: usize,
    slots: usize,
    reached: u32,
}

impl Held {
    fn over(plane: &Plane<'_>, down: &TapsTable) -> Self {
        let width = plane.width as usize;
        let slots = down.deepest.max(1);
        Self {
            rows: vec![[0.0; RGBA]; width * slots],
            width,
            slots,
            reached: 0,
        }
    }

    fn ensure_through(&mut self, plane: &Plane<'_>, last_y: u32) {
        while self.reached <= last_y {
            let y = self.reached;
            let start = (y as usize % self.slots) * self.width;

            plane.premultiplied(y, &mut self.rows[start..start + self.width]);
            self.reached = y + 1;
        }
    }

    #[inline]
    fn row(&self, y: u32) -> &[Linear] {
        let start = (y as usize % self.slots) * self.width;
        &self.rows[start..start + self.width]
    }
}

#[inline]
fn accumulate_row(column: &mut [Linear], src: &[Linear], weight: f32) {
    for (sum, value) in column.iter_mut().zip(src) {
        sum[0] += value[0] * weight;
        sum[1] += value[1] * weight;
        sum[2] += value[2] * weight;
        sum[3] += value[3] * weight;
    }
}

#[inline]
fn set_row(column: &mut [Linear], src: &[Linear], weight: f32) {
    for (sum, value) in column.iter_mut().zip(src) {
        sum[0] = value[0] * weight;
        sum[1] = value[1] * weight;
        sum[2] = value[2] * weight;
        sum[3] = value[3] * weight;
    }
}

fn drawn_smaller_into<const BLUE_FIRST: bool>(
    plane: Plane<'_>,
    width: u32,
    height: u32,
    out: &mut [u8],
) {
    let across = TapsTable::of(plane.width, width);
    let down = TapsTable::of(plane.height, height);
    let mut held = Held::over(&plane, &down);
    let mut column = vec![[0.0; RGBA]; plane.width as usize];
    let srgb = &*EIGHT_BIT_FROM_LINEAR;
    let row_bytes = width as usize * RGBA;

    for ((first_y, y_weights), into_row) in down.iter().zip(out.chunks_exact_mut(row_bytes)) {
        if let Some((&w0, rest)) = y_weights.split_first() {
            held.ensure_through(&plane, first_y + y_weights.len() as u32 - 1);
            set_row(&mut column, held.row(first_y), w0);

            for (offset, &weight) in rest.iter().enumerate() {
                accumulate_row(&mut column, held.row(first_y + 1 + offset as u32), weight);
            }
        } else {
            column.fill([0.0; RGBA]);
        }

        for ((first_x, x_weights), pixel) in across.iter().zip(into_row.as_chunks_mut::<RGBA>().0) {
            let mut s0 = 0.0_f32;
            let mut s1 = 0.0_f32;
            let mut s2 = 0.0_f32;
            let mut s3 = 0.0_f32;

            for (value, &weight) in column[first_x as usize..].iter().zip(x_weights) {
                s0 += value[0] * weight;
                s1 += value[1] * weight;
                s2 += value[2] * weight;
                s3 += value[3] * weight;
            }

            let alpha = s3.clamp(0.0, 1.0);
            let r = eight_bit_srgb(unpremultiplied(s0, alpha), srgb);
            let g = eight_bit_srgb(unpremultiplied(s1, alpha), srgb);
            let b = eight_bit_srgb(unpremultiplied(s2, alpha), srgb);
            let a = eight_bit(alpha);

            if BLUE_FIRST {
                pixel[0] = b;
                pixel[1] = g;
                pixel[2] = r;
                pixel[3] = a;
            } else {
                pixel[0] = r;
                pixel[1] = g;
                pixel[2] = b;
                pixel[3] = a;
            }
        }
    }
}

fn drawn_smaller_bgra(plane: Plane<'_>, width: u32, height: u32) -> Raster {
    let mut bgra = vec![0; width as usize * height as usize * RGBA];

    drawn_smaller_into::<true>(plane, width, height, &mut bgra);
    Raster {
        width,
        height,
        bgra,
    }
}

#[cfg(test)]
fn drawn_smaller(plane: Plane<'_>, width: u32, height: u32) -> RgbaImage {
    let mut rgba = vec![0; width as usize * height as usize * RGBA];

    drawn_smaller_into::<false>(plane, width, height, &mut rgba);
    RgbaImage::from_raw(width, height, rgba).expect("buffer matches dimensions")
}

impl CoverArt {
    pub fn shorter_side(&self) -> Option<u32> {
        let (width, height) = image::ImageReader::with_format(
            std::io::Cursor::new(&self.bytes),
            read_as(self.format_of_its_bytes()),
        )
        .into_dimensions()
        .inspect_err(|error| tracing::debug!(%error, "a picture's size could not be read"))
        .ok()?;
        Some(width.min(height))
    }
}

struct DecodeGate {
    running: Mutex<usize>,
    freed: Condvar,
}

static DECODE_GATE: DecodeGate = DecodeGate {
    running: Mutex::new(0),
    freed: Condvar::new(),
};

struct DecodePermit;

impl DecodeGate {
    fn enter(&'static self) -> DecodePermit {
        let mut running = self.running.lock();

        while *running >= COVERS_DECODED_AT_ONCE {
            self.freed.wait(&mut running);
        }

        *running += 1;
        DecodePermit
    }
}

impl Drop for DecodePermit {
    fn drop(&mut self) {
        *DECODE_GATE.running.lock() -= 1;
        DECODE_GATE.freed.notify_one();
    }
}

pub fn decode_cover(art: &CoverArt) -> image::ImageResult<DynamicImage> {
    let mut reader = image::ImageReader::with_format(
        std::io::Cursor::new(&art.bytes),
        read_as(art.format_of_its_bytes()),
    );
    let mut limits = image::Limits::default();

    limits.max_image_width = Some(LARGEST_COVER_SIDE);
    limits.max_image_height = Some(LARGEST_COVER_SIDE);
    reader.limits(limits);

    let _permit = DECODE_GATE.enter();
    reader.decode()
}

fn read_art(art: &CoverArt) -> Option<DynamicImage> {
    match decode_cover(art) {
        Ok(read) => Some(read),

        Err(error) => {
            tracing::warn!(%error, "cover art could not be read for drawing");
            None
        }
    }
}

const fn sides_within(width: u32, height: u32, side: u32) -> Option<(u32, u32)> {
    let longest = if width > height { width } else { height };

    if longest <= side || width == 0 || height == 0 {
        return None;
    }

    Some((
        shorter_side(width, side, longest),
        shorter_side(height, side, longest),
    ))
}

const fn shorter_side(length: u32, side: u32, longest: u32) -> u32 {
    match (length as u64 * side as u64).div_ceil(longest as u64) as u32 {
        0 => 1,
        shortened => shortened,
    }
}

fn linear_from_srgb(value: f32) -> f32 {
    if value <= SRGB_ENCODED_KNEE {
        value / SRGB_SLOPE
    } else {
        ((value + SRGB_OFFSET) / (1.0 + SRGB_OFFSET)).powf(SRGB_EXPONENT)
    }
}

fn srgb_from_linear(value: f32) -> f32 {
    if value <= SRGB_LINEAR_KNEE {
        value * SRGB_SLOPE
    } else {
        (1.0 + SRGB_OFFSET) * value.powf(1.0 / SRGB_EXPONENT) - SRGB_OFFSET
    }
}

fn eight_bit(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * EIGHT_BIT_FULL_SCALE).round() as u8
}

const fn read_as(format: ImageFormat) -> image::ImageFormat {
    match format {
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Webp => image::ImageFormat::WebP,
        ImageFormat::Gif => image::ImageFormat::Gif,
        ImageFormat::Bmp => image::ImageFormat::Bmp,
    }
}

#[cfg(test)]
mod tests {
    use std::{io::Cursor, num::NonZeroU32};

    use image::{RgbImage, Rgba, Rgba32FImage, RgbaImage, imageops::FilterType};

    use super::{
        COVERS_DECODED_AT_ONCE, CoverArt, Decoded, Drawing, EIGHT_BIT_FULL_SCALE, ImageFormat,
        LARGEST_COVER_SIDE, LINEAR_FROM_EIGHT_BIT, Likeness, RGB, decode_cover, drawn_smaller,
        eight_bit, linear_from_srgb, sides_within, srgb_from_linear,
    };

    fn written_as_png(drawn: &RgbaImage) -> Option<CoverArt> {
        let mut bytes = Vec::new();

        drawn
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .ok()?;
        Some(CoverArt {
            format: ImageFormat::Png,
            bytes,
        })
    }

    fn speckled(width: u32, height: u32) -> RgbaImage {
        let mut state = 0x2545_f491_u32;
        RgbaImage::from_fn(width, height, |_, _| {
            let mut next = || {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state.to_le_bytes()[0]
            };
            Rgba([next(), next(), next(), next()])
        })
    }

    fn drawn_by_the_image_crate(read: &RgbaImage, width: u32, height: u32) -> RgbaImage {
        let linear = &*LINEAR_FROM_EIGHT_BIT;
        let held = Rgba32FImage::from_fn(read.width(), read.height(), |x, y| {
            let Rgba([red, green, blue, alpha]) = *read.get_pixel(x, y);
            let alpha = f32::from(alpha) / EIGHT_BIT_FULL_SCALE;
            Rgba([
                linear[usize::from(red)] * alpha,
                linear[usize::from(green)] * alpha,
                linear[usize::from(blue)] * alpha,
                alpha,
            ])
        });
        let resized = image::imageops::resize(&held, width, height, FilterType::CatmullRom);
        RgbaImage::from_fn(width, height, |x, y| {
            let Rgba(from) = *resized.get_pixel(x, y);
            let alpha = from[RGB].clamp(0.0, 1.0);
            let mut into = [0; 4];

            for (drawn, value) in into.iter_mut().zip(&from[..RGB]) {
                let straight = if alpha > 0.0 {
                    (*value / alpha).clamp(0.0, 1.0)
                } else {
                    0.0
                };

                *drawn = eight_bit(srgb_from_linear(straight));
            }

            into[RGB] = eight_bit(alpha);
            Rgba(into)
        })
    }

    fn painted(width: u32, height: u32, shade: u8) -> CoverArt {
        let drawn = RgbaImage::from_pixel(width, height, image::Rgba([shade, shade, shade, 255]));

        written_as_png(&drawn).expect("a flat image is written as PNG")
    }

    #[test]
    fn a_cover_labelled_as_another_format_is_decoded_as_its_bytes_say() {
        let mislabelled = CoverArt {
            format: ImageFormat::Jpeg,
            ..painted(12, 9, 80)
        };

        let decoded = decode_cover(&mislabelled).expect("a picture its bytes name");

        assert_eq!((decoded.width(), decoded.height()), (12, 9));
        assert_eq!(mislabelled.shorter_side(), Some(9));
    }

    #[test]
    fn a_cover_already_small_enough_is_left_alone() {
        assert_eq!(sides_within(128, 96, 128), None);
        assert_eq!(sides_within(64, 64, 128), None);
        assert_eq!(sides_within(0, 10, 128), None);
    }

    #[test]
    fn a_cover_keeps_its_shape_as_it_shrinks() {
        assert_eq!(sides_within(1000, 1000, 128), Some((128, 128)));
        assert_eq!(sides_within(512, 256, 128), Some((128, 64)));
        assert_eq!(sides_within(256, 512, 128), Some((64, 128)));
        assert_eq!(sides_within(4000, 3, 128), Some((128, 1)));
    }

    #[test]
    fn a_drawn_cover_is_the_side_it_was_asked_for() {
        let side = NonZeroU32::new(128).expect("128 is not zero");
        let drawn = Drawing::of(&painted(512, 256, 200))
            .expect("a flat image reads back")
            .no_larger_than(side)
            .expect("the cover shrinks");

        assert_eq!((drawn.width, drawn.height), (128, 64));
        assert_eq!(drawn.bgra.len(), 128 * 64 * 4);
    }

    #[test]
    fn a_squared_picture_is_the_middle_of_the_longer_side_at_the_side_asked_for() {
        let side = NonZeroU32::new(64).expect("64 is not zero");
        let drawn = Drawing::of(&painted(512, 256, 200))
            .expect("a flat image reads back")
            .squared(side)
            .expect("the picture is cropped");

        assert_eq!((drawn.width, drawn.height), (64, 64));
    }

    #[test]
    fn a_squared_picture_already_small_enough_is_cropped_and_not_grown() {
        let side = NonZeroU32::new(128).expect("128 is not zero");
        let drawn = Drawing::of(&painted(40, 90, 200))
            .expect("a flat image reads back")
            .squared(side)
            .expect("the picture is cropped");

        assert_eq!((drawn.width, drawn.height), (40, 40));
    }

    #[test]
    fn a_flat_cover_keeps_its_shade_through_linear_light() {
        let side = NonZeroU32::new(64).expect("64 is not zero");
        let drawn = Drawing::of(&painted(400, 400, 137))
            .expect("a flat image reads back")
            .no_larger_than(side)
            .expect("the cover shrinks");

        for pixel in drawn.bgra.as_chunks::<4>().0 {
            assert_eq!(pixel, &[137, 137, 137, 255]);
        }
    }

    #[test]
    fn a_drawn_cover_is_handed_over_blue_first_as_the_atlas_holds_it() {
        let red = RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        let drawn = Drawing::of(&written_as_png(&red).expect("a red square is written"))
            .expect("a red square reads back")
            .no_larger_than(NonZeroU32::new(8).expect("8 is not zero"))
            .expect("a red square is drawn");

        assert!(
            drawn
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel == &[0, 0, 255, 255])
        );
    }

    #[test]
    fn the_transfer_function_is_its_own_inverse() {
        for step in 0..=255u16 {
            let value = f32::from(step) / 255.0;

            assert_eq!(
                eight_bit(srgb_from_linear(linear_from_srgb(value))),
                step as u8
            );
        }
    }

    #[test]
    fn the_srgb_table_matches_the_transfer_function_at_every_boundary_and_across_the_range() {
        let table = &*super::EIGHT_BIT_FROM_LINEAR;

        for &boundary in &table.boundaries {
            for bits in [
                boundary.to_bits().saturating_sub(1),
                boundary.to_bits(),
                boundary.to_bits().saturating_add(1),
            ] {
                let value = f32::from_bits(bits);

                assert_eq!(
                    super::eight_bit_srgb(value, table),
                    eight_bit(srgb_from_linear(value)),
                    "value={value:?}"
                );
            }
        }

        for step in 0..=100_000u32 {
            let value = step as f32 / 100_000.0;

            assert_eq!(
                super::eight_bit_srgb(value, table),
                eight_bit(srgb_from_linear(value)),
                "step={step}"
            );
        }
    }

    #[test]
    fn a_cover_is_drawn_exactly_as_the_image_crate_would_draw_it() {
        let read = speckled(203, 117);
        let drawing = Drawing(Decoded::Rgba(read.clone()));

        for (width, height) in [(52, 30), (128, 74), (17, 117), (203, 9)] {
            assert_eq!(
                drawn_smaller(drawing.plane(), width, height),
                drawn_by_the_image_crate(&read, width, height),
                "{width}x{height}"
            );
        }
    }

    #[test]
    fn a_cover_wider_than_any_sleeve_is_refused_rather_than_decoded() {
        let wide = RgbaImage::from_pixel(LARGEST_COVER_SIDE + 1, 1, image::Rgba([9, 9, 9, 255]));
        let art = written_as_png(&wide).expect("a wide strip is written");

        assert!(Drawing::of(&art).is_none());
        assert!(Drawing::of(&painted(LARGEST_COVER_SIDE, 1, 9)).is_some());
    }

    #[test]
    fn a_picture_in_a_format_the_vocabulary_does_not_name_is_never_drawn_as_one_it_does() {
        const QOI_HEADER: &[u8] = b"qoif\x00\x00\x00\x01\x00\x00\x00\x01\x03\x00";
        const QOI_ONE_RGB_PIXEL: &[u8] = &[0xfe, 0x10, 0x20, 0x30];
        const QOI_END: &[u8] = &[0, 0, 0, 0, 0, 0, 0, 1];

        let qoi = [QOI_HEADER, QOI_ONE_RGB_PIXEL, QOI_END].concat();

        for format in [
            ImageFormat::Jpeg,
            ImageFormat::Png,
            ImageFormat::Webp,
            ImageFormat::Gif,
            ImageFormat::Bmp,
        ] {
            let art = CoverArt {
                format,
                bytes: qoi.clone(),
            };

            assert!(Drawing::of(&art).is_none(), "{format:?}");
            assert!(art.shorter_side().is_none(), "{format:?}");
        }
    }

    #[test]
    fn what_is_transparent_does_not_tint_what_is_shrunk_with_it() {
        let checker = RgbaImage::from_fn(8, 8, |x, y| {
            if (x + y) % 2 == 0 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 0])
            }
        });
        let drawn = Drawing(Decoded::Rgba(checker))
            .no_larger_than(NonZeroU32::new(1).expect("1 is not zero"))
            .expect("the checker shrinks to a point");

        let [blue, green, red, alpha] = drawn.bgra[..4] else {
            panic!("a pixel holds four bytes");
        };

        assert!((100..=155).contains(&alpha), "alpha {alpha}");
        assert!(red >= 250, "red {red}");
        assert!(blue <= 5 && green <= 5, "blue {blue} green {green}");
    }

    #[test]
    fn an_opaque_cover_is_drawn_alike_with_or_without_its_alpha() {
        let read = speckled(160, 90);
        let opaque = RgbImage::from_fn(160, 90, |x, y| {
            let Rgba([red, green, blue, _]) = *read.get_pixel(x, y);
            image::Rgb([red, green, blue])
        });
        let side = NonZeroU32::new(64).expect("64 is not zero");
        let with_alpha = Drawing(Decoded::Rgba(
            image::DynamicImage::ImageRgb8(opaque.clone()).into_rgba8(),
        ));
        let without = Drawing(Decoded::Rgb(opaque));

        assert_eq!(
            with_alpha.no_larger_than(side),
            without.no_larger_than(side)
        );
        assert_eq!(with_alpha.squared(side), without.squared(side));
    }

    fn sleeve(side: u32, mirrored: bool) -> RgbImage {
        RgbImage::from_fn(side, side, |x, y| {
            let across = if mirrored { side - 1 - x } else { x };
            let (u, v) = (across as f32 / side as f32, y as f32 / side as f32);
            if (0.15..0.55).contains(&u) && (0.2..0.6).contains(&v) {
                image::Rgb([220, 40, 30])
            } else if (0.6..0.9).contains(&u) && (0.65..0.9).contains(&v) {
                image::Rgb([240, 230, 200])
            } else {
                image::Rgb([
                    (u * 60.0) as u8,
                    (v * 90.0) as u8,
                    (40.0 + u * v * 120.0) as u8,
                ])
            }
        })
    }

    fn drawn(picture: &RgbImage, format: image::ImageFormat) -> Drawing {
        let mut bytes = Vec::new();

        picture
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .expect("an in-memory encode");

        let art = CoverArt {
            format: if format == image::ImageFormat::Jpeg {
                ImageFormat::Jpeg
            } else {
                ImageFormat::Png
            },
            bytes,
        };
        Drawing::of(&art).expect("the cover reads back")
    }

    fn likeness_of(picture: &RgbImage, format: image::ImageFormat) -> Likeness {
        drawn(picture, format)
            .likeness()
            .expect("a cover wide enough to be weighed")
    }

    #[test]
    fn one_sleeve_saved_at_two_resolutions_is_alike() {
        let large = sleeve(1200, false);
        let small = image::imageops::resize(&large, 300, 300, FilterType::Triangle);

        assert!(
            likeness_of(&large, image::ImageFormat::Jpeg)
                .resembles(&likeness_of(&small, image::ImageFormat::Png))
        );
    }

    #[test]
    fn two_sleeves_that_differ_are_not_alike_however_alike_their_colours() {
        let one = likeness_of(&sleeve(600, false), image::ImageFormat::Png);
        let mirrored = likeness_of(&sleeve(600, true), image::ImageFormat::Png);
        let blank = likeness_of(
            &RgbImage::from_pixel(600, 600, image::Rgb([30, 45, 70])),
            image::ImageFormat::Png,
        );

        assert!(!one.resembles(&mirrored));
        assert!(!one.resembles(&blank));
        assert!(!mirrored.resembles(&blank));
    }

    #[test]
    fn a_likeness_reads_back_from_the_bytes_it_is_kept_as() {
        let likeness = likeness_of(&sleeve(64, false), image::ImageFormat::Png);

        assert_eq!(Likeness::from_bytes(likeness.as_bytes()), Some(likeness));
        assert_eq!(Likeness::from_bytes(&[0; 7]), None);
    }

    #[test]
    fn a_picture_narrower_than_the_likeness_has_none() {
        assert_eq!(
            drawn(
                &RgbImage::from_pixel(7, 600, image::Rgb([0, 0, 0])),
                image::ImageFormat::Png
            )
            .likeness(),
            None
        );
    }

    #[test]
    fn no_more_covers_decode_at_once_than_the_gate_lets_in() {
        const HELD_BACK_FOR: std::time::Duration = std::time::Duration::from_millis(150);
        const GIVEN_UP_AFTER: std::time::Duration = std::time::Duration::from_secs(10);

        let permits: Vec<_> = (0..COVERS_DECODED_AT_ONCE)
            .map(|_| super::DECODE_GATE.enter())
            .collect();
        let (entered, waiting) = std::sync::mpsc::channel();
        let late = std::thread::spawn(move || {
            let _permit = super::DECODE_GATE.enter();

            entered.send(()).expect("a listener");
        });

        assert!(waiting.recv_timeout(HELD_BACK_FOR).is_err());

        drop(permits);

        assert!(waiting.recv_timeout(GIVEN_UP_AFTER).is_ok());

        late.join().expect("a finished thread");
    }
}
