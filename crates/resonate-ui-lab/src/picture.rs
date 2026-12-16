use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::Path,
};

use png::{BitDepth, ColorType, Compression, Decoder, Encoder, Transformations};

use crate::error::{Error, Result};

const RGB: usize = 3;
const RGBA: usize = 4;
const CHANGED: [u8; RGB] = [255, 0, 64];
const UNCHANGED_DIMMED_BY: u8 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tolerance {
    pub channel: u8,
    pub pixels: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Bounds {
    const fn at(column: u32, row: u32) -> Self {
        Self {
            left: column,
            top: row,
            right: column,
            bottom: row,
        }
    }

    fn take_in(&mut self, column: u32, row: u32) {
        self.left = self.left.min(column);
        self.top = self.top.min(row);
        self.right = self.right.max(column);
        self.bottom = self.bottom.max(row);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compared {
    Same,
    Within {
        pixels: u64,
    },
    Resized {
        reference: (u32, u32),
        shot: (u32, u32),
    },
    Differs {
        pixels: u64,
        bounds: Bounds,
        marked: Picture,
    },
}

impl Picture {
    pub fn new(width: u32, height: u32, rgb: Vec<u8>) -> Option<Self> {
        let expected = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?
            .checked_mul(RGB)?;

        (rgb.len() == expected).then_some(Self { width, height, rgb })
    }

    pub const fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn read(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(|source| Error::PictureUnopened {
            path: path.to_owned(),
            source,
        })?;
        let unread = |source| Error::PictureUnread {
            path: path.to_owned(),
            source: Box::new(source),
        };
        let mut decoder = Decoder::new(BufReader::new(file));

        decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);

        let mut reader = decoder.read_info().map_err(unread)?;

        let mut bytes = vec![0; reader.output_buffer_size().unwrap_or_default()];

        let info = reader.next_frame(&mut bytes).map_err(unread)?;

        bytes.truncate(info.buffer_size());

        let channels = match (info.color_type, info.bit_depth) {
            (ColorType::Rgb, BitDepth::Eight) => RGB,
            (ColorType::Rgba, BitDepth::Eight) => RGBA,

            (colour, depth) => {
                return Err(Error::PictureUnsupported {
                    path: path.to_owned(),
                    colour,
                    depth,
                });
            }
        };
        let rgb = if channels == RGB {
            bytes
        } else {
            bytes
                .as_chunks::<RGBA>()
                .0
                .iter()
                .flat_map(|[red, green, blue, _]| [*red, *green, *blue])
                .collect()
        };

        Self::new(info.width, info.height, rgb).ok_or_else(|| Error::PictureTruncated {
            path: path.to_owned(),
        })
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let file = File::create(path).map_err(|source| Error::PictureUncreated {
            path: path.to_owned(),
            source,
        })?;
        let unwritten = |source| Error::PictureUnwritten {
            path: path.to_owned(),
            source: Box::new(source),
        };
        let mut encoder = Encoder::new(BufWriter::new(file), self.width, self.height);

        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(BitDepth::Eight);
        encoder.set_compression(Compression::High);

        let mut writer = encoder.write_header().map_err(unwritten)?;

        writer.write_image_data(&self.rgb).map_err(unwritten)?;
        writer.finish().map_err(unwritten)
    }

    fn pixels(&self) -> impl Iterator<Item = &[u8; RGB]> {
        self.rgb.as_chunks::<RGB>().0.iter()
    }

    pub fn compared(&self, shot: &Self, tolerance: Tolerance) -> Compared {
        if self.size() != shot.size() {
            return Compared::Resized {
                reference: self.size(),
                shot: shot.size(),
            };
        }

        let mut pixels = 0;
        let mut bounds: Option<Bounds> = None;
        let mut marked = Vec::with_capacity(self.rgb.len());
        let width = self.width.max(1);

        for ((was, now), at) in self.pixels().zip(shot.pixels()).zip(0u32..) {
            let changed = was
                .iter()
                .zip(now)
                .any(|(was, now)| was.abs_diff(*now) > tolerance.channel);

            if changed {
                let (column, row) = (at % width, at / width);

                pixels += 1;

                match &mut bounds {
                    Some(bounds) => bounds.take_in(column, row),
                    None => bounds = Some(Bounds::at(column, row)),
                }

                marked.extend(CHANGED);
            } else {
                let grey = was.iter().map(|&channel| u16::from(channel)).sum::<u16>()
                    / RGB as u16
                    / u16::from(UNCHANGED_DIMMED_BY);

                marked.extend([u8::try_from(grey).unwrap_or(u8::MAX); RGB]);
            }
        }

        match bounds {
            None => Compared::Same,
            Some(_) if pixels <= tolerance.pixels => Compared::Within { pixels },
            Some(bounds) => Compared::Differs {
                pixels,
                bounds,
                marked: Self {
                    width: self.width,
                    height: self.height,
                    rgb: marked,
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use super::*;

    const EXACT: Tolerance = Tolerance {
        channel: 0,
        pixels: 0,
    };

    fn plain(width: u32, height: u32, colour: [u8; RGB]) -> Picture {
        let rgb = (0..width * height).flat_map(|_| colour).collect();

        Picture::new(width, height, rgb).expect("as many bytes as pixels")
    }

    fn painted(mut picture: Picture, column: u32, row: u32, colour: [u8; RGB]) -> Picture {
        let at = usize::try_from((row * picture.width + column) * RGB as u32).expect("a pixel");

        picture.rgb[at..at + RGB].copy_from_slice(&colour);
        picture
    }

    fn scratch(name: &str) -> PathBuf {
        env::temp_dir().join(format!("resonate-ui-lab-picture-{}-{name}", process::id()))
    }

    #[test]
    fn a_picture_is_as_many_bytes_as_its_pixels_hold() {
        assert!(Picture::new(2, 2, vec![0; 12]).is_some());
        assert!(Picture::new(2, 2, vec![0; 11]).is_none());
        assert!(Picture::new(2, 2, vec![0; 16]).is_none());
    }

    #[test]
    fn a_shot_the_same_as_its_reference_is_the_same() {
        let reference = plain(4, 3, [20, 30, 40]);

        assert_eq!(
            reference.compared(&reference.clone(), EXACT),
            Compared::Same
        );
    }

    #[test]
    fn a_change_within_the_channel_tolerance_is_no_change() {
        let reference = plain(4, 3, [20, 30, 40]);
        let shot = painted(reference.clone(), 1, 1, [22, 28, 40]);

        assert_eq!(
            reference.compared(
                &shot,
                Tolerance {
                    channel: 2,
                    ..EXACT
                }
            ),
            Compared::Same
        );
        assert!(matches!(
            reference.compared(&shot, EXACT),
            Compared::Differs { pixels: 1, .. }
        ));
    }

    #[test]
    fn as_many_changed_pixels_as_are_tolerated_pass_and_one_more_fails() {
        let reference = plain(4, 3, [20, 30, 40]);
        let shot = painted(
            painted(reference.clone(), 0, 0, [255, 255, 255]),
            3,
            2,
            [0, 0, 0],
        );

        assert_eq!(
            reference.compared(&shot, Tolerance { pixels: 2, ..EXACT }),
            Compared::Within { pixels: 2 }
        );
        assert!(matches!(
            reference.compared(&shot, Tolerance { pixels: 1, ..EXACT }),
            Compared::Differs { pixels: 2, .. }
        ));
    }

    #[test]
    fn a_difference_is_bounded_and_marked_where_the_pixels_changed() {
        let reference = plain(5, 4, [80, 80, 80]);
        let shot = painted(painted(reference.clone(), 1, 2, [0, 0, 0]), 3, 1, [0, 0, 0]);

        let Compared::Differs {
            pixels,
            bounds,
            marked,
        } = reference.compared(&shot, EXACT)
        else {
            panic!("two pixels changed");
        };

        assert_eq!(pixels, 2);
        assert_eq!(
            bounds,
            Bounds {
                left: 1,
                top: 1,
                right: 3,
                bottom: 2
            }
        );
        assert_eq!(marked.size(), reference.size());
        assert_eq!(marked.pixels().nth(5 * 2 + 1), Some(&CHANGED));
        assert_eq!(marked.pixels().nth(5 + 3), Some(&CHANGED));
        assert_eq!(marked.pixels().next(), Some(&[20, 20, 20]));
    }

    #[test]
    fn a_shot_of_another_size_is_resized_and_never_compared() {
        let reference = plain(4, 3, [0, 0, 0]);

        assert_eq!(
            reference.compared(&plain(3, 4, [0, 0, 0]), EXACT),
            Compared::Resized {
                reference: (4, 3),
                shot: (3, 4)
            }
        );
    }

    #[test]
    fn a_picture_written_is_read_back_pixel_for_pixel() {
        let path = scratch("written.png");
        let picture = painted(plain(7, 5, [10, 200, 30]), 6, 4, [1, 2, 3]);

        picture.write(&path).expect("the picture is written");

        let read = Picture::read(&path);

        fs::remove_file(&path).expect("the scratch picture is taken away");

        assert_eq!(read.expect("the picture is read"), picture);
    }

    #[test]
    fn a_picture_with_alpha_is_read_as_its_colours() {
        let path = scratch("alpha.png");
        let file = File::create(&path).expect("a scratch file");
        let mut encoder = Encoder::new(BufWriter::new(file), 2, 1);

        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);

        let mut writer = encoder.write_header().expect("a header");

        writer
            .write_image_data(&[1, 2, 3, 255, 4, 5, 6, 255])
            .expect("the pixels");
        writer.finish().expect("the end");

        let read = Picture::read(&path);

        fs::remove_file(&path).expect("the scratch picture is taken away");

        assert_eq!(
            read.expect("the picture is read"),
            Picture::new(2, 1, vec![1, 2, 3, 4, 5, 6]).expect("two pixels")
        );
    }

    #[test]
    fn a_grey_picture_is_refused_naming_its_colour_type() {
        let path = scratch("grey.png");
        let file = File::create(&path).expect("a scratch file");
        let mut encoder = Encoder::new(BufWriter::new(file), 1, 1);

        encoder.set_color(ColorType::Grayscale);
        encoder.set_depth(BitDepth::Eight);

        let mut writer = encoder.write_header().expect("a header");

        writer.write_image_data(&[9]).expect("the pixel");
        writer.finish().expect("the end");

        let read = Picture::read(&path);

        fs::remove_file(&path).expect("the scratch picture is taken away");

        assert!(matches!(
            read,
            Err(Error::PictureUnsupported {
                colour: ColorType::Grayscale,
                ..
            })
        ));
    }

    #[test]
    fn a_missing_picture_is_a_failure_naming_it() {
        let path = scratch("missing.png");

        assert!(matches!(
            Picture::read(&path),
            Err(Error::PictureUnopened { path: named, .. }) if named == path
        ));
    }
}
