use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::Arc,
};

use resonate_codec::{CoverArt, Covers, ImageFormat};
use resonate_core::{AlbumId, FrameSpan, MediaLocation};
use rusqlite::{OptionalExtension as _, params};

use crate::{Error, StoreOp, db::Inner, store};

const FOLDER_COVER_AT_MOST: usize = 8 * 1024 * 1024;

const FOLDER_COVER_NAMES: [&str; 12] = [
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "cover.webp",
    "folder.jpg",
    "folder.jpeg",
    "folder.png",
    "folder.webp",
    "front.jpg",
    "front.jpeg",
    "front.png",
    "front.webp",
];

pub(crate) struct Covered {
    inner: Arc<Inner>,
}

impl Covered {
    pub(crate) const fn over(inner: Arc<Inner>) -> Self {
        Self { inner }
    }
}

impl Covers for Covered {
    fn cover(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<CoverArt> {
        let path = store::path_text(location.as_path()?);
        let (start, _) = store::span_columns(span);

        let album = self.inner.read(|connection| {
            connection
                .query_row(
                    "SELECT album_id FROM tracks WHERE path = ?1 AND span_start = ?2",
                    params![path.as_ref(), start],
                    |row| row.get::<_, Option<i64>>(0),
                )
                .optional()
                .map_err(|source| Error::store(StoreOp::Query, source))
        });

        let album = match album {
            Ok(Some(Some(id))) => AlbumId::new(id.cast_unsigned()).ok()?,
            Ok(Some(None) | None) => return None,

            Err(error) => {
                tracing::debug!(%error, %location, "the catalog could not find a song's album for its cover");
                return None;
            }
        };

        match self.inner.cover_art(album) {
            Ok(art) => art,

            Err(error) => {
                tracing::debug!(%error, %location, "the catalog could not read a song's cover for what it plays to");
                None
            }
        }
    }

    fn fallback(&self, location: &MediaLocation, _span: Option<FrameSpan>) -> Option<CoverArt> {
        folder_cover_beside(location.as_path()?)
    }
}

pub struct FolderCovers;

impl Covers for FolderCovers {
    fn fallback(&self, location: &MediaLocation, _span: Option<FrameSpan>) -> Option<CoverArt> {
        folder_cover_beside(location.as_path()?)
    }
}

fn folder_cover_beside(file: &Path) -> Option<CoverArt> {
    let folder = file.parent()?;
    let entries = fs::read_dir(folder).ok()?;
    let mut candidates: Vec<(usize, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let Some(rank) = FOLDER_COVER_NAMES
            .iter()
            .position(|wanted| name.eq_ignore_ascii_case(wanted))
        else {
            continue;
        };

        candidates.push((rank, entry.path()));
    }

    candidates.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));

    for (_, candidate) in candidates {
        if let Some(art) = read_folder_picture(&candidate) {
            return Some(art);
        }
    }
    None
}

fn read_folder_picture(path: &Path) -> Option<CoverArt> {
    let file = open_nonblocking(path).ok()?;
    let metadata = file.metadata().ok()?;

    if !metadata.is_file() || metadata.len() > FOLDER_COVER_AT_MOST as u64 {
        return None;
    }

    let mut bytes = Vec::new();

    file.take(FOLDER_COVER_AT_MOST as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;

    if bytes.len() > FOLDER_COVER_AT_MOST {
        return None;
    }

    let format = ImageFormat::sniff(&bytes)?;

    Some(CoverArt { format, bytes })
}

#[cfg(unix)]
fn open_nonblocking(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;

    use rustix::fs::OFlags;

    OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NONBLOCK | OFlags::NOCTTY).bits().cast_signed())
        .open(path)
}

#[cfg(not(unix))]
fn open_nonblocking(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).open(path)
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        io::Cursor,
        num::NonZeroUsize,
        process,
        sync::atomic::{AtomicU64, Ordering},
    };

    use image::{ImageEncoder as _, RgbaImage, codecs::jpeg::JpegEncoder};
    use resonate_core::Frames;
    use resonate_vault::Vault;

    use super::*;
    use crate::{AlbumQuery, Library, ScanOptions};

    struct Scratch {
        root: PathBuf,
    }

    impl Scratch {
        fn new(label: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);

            let root = env::temp_dir().join(format!(
                "resonate-covered-{label}-{}-{}",
                process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));

            fs::create_dir_all(&root).expect("a scratch folder");

            Self {
                root: root.canonicalize().expect("a canonical scratch folder"),
            }
        }

        fn write(&self, relative: &str, bytes: &[u8]) -> PathBuf {
            let path = self.root.join(relative);

            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("a parent folder");
            }

            fs::write(&path, bytes).expect("a written file");
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn wave_with_album(title: &str, album: &str, artist: &str) -> Vec<u8> {
        let mut info = Vec::new();

        for (tag, value) in [(b"INAM", title), (b"IPRD", album), (b"IART", artist)] {
            info.extend_from_slice(tag);

            let mut text = value.as_bytes().to_vec();

            text.push(0);
            info.extend_from_slice(&(text.len() as u32).to_le_bytes());
            info.extend_from_slice(&text);

            if text.len() % 2 == 1 {
                info.push(0);
            }
        }

        let mut list = b"INFO".to_vec();

        list.extend_from_slice(&info);

        let pcm = vec![0_u8; 44_100 * 2 * 2 / 4];
        let mut riff = Vec::new();

        riff.extend_from_slice(b"RIFF");
        riff.extend_from_slice(&0_u32.to_le_bytes());
        riff.extend_from_slice(b"WAVE");
        riff.extend_from_slice(b"fmt ");
        riff.extend_from_slice(&16_u32.to_le_bytes());
        riff.extend_from_slice(&1_u16.to_le_bytes());
        riff.extend_from_slice(&2_u16.to_le_bytes());
        riff.extend_from_slice(&44_100_u32.to_le_bytes());
        riff.extend_from_slice(&(44_100_u32 * 4).to_le_bytes());
        riff.extend_from_slice(&4_u16.to_le_bytes());
        riff.extend_from_slice(&16_u16.to_le_bytes());
        riff.extend_from_slice(b"LIST");
        riff.extend_from_slice(&(list.len() as u32).to_le_bytes());
        riff.extend_from_slice(&list);
        riff.extend_from_slice(b"data");
        riff.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        riff.extend_from_slice(&pcm);

        let size = (riff.len() - 8) as u32;

        riff[4..8].copy_from_slice(&size.to_le_bytes());
        riff
    }

    fn png_cover(side: u32, shade: u8) -> CoverArt {
        let mut pixels = vec![0_u8; (side * side * 4) as usize];

        for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel[0] = shade.wrapping_add((index % 251) as u8);
            pixel[1] = shade.wrapping_add(((index / 7) % 251) as u8);
            pixel[2] = shade.wrapping_add(((index / 29) % 251) as u8);
            pixel[3] = 255;
        }

        let image = RgbaImage::from_raw(side, side, pixels).expect("a valid raster");
        let mut bytes = Vec::new();

        image
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("an encoded PNG");
        CoverArt {
            format: ImageFormat::Png,
            bytes,
        }
    }

    fn jpeg_cover(side: u32) -> CoverArt {
        let mut pixels = vec![0_u8; (side * side * 3) as usize];

        for y in 0..side {
            for x in 0..side {
                let offset = ((y * side + x) * 3) as usize;

                pixels[offset] = ((x * 255) / side.max(1)) as u8;
                pixels[offset + 1] = ((y * 255) / side.max(1)) as u8;
                pixels[offset + 2] = (((x + y) * 127) / side.max(1)) as u8;
            }
        }

        let mut bytes = Vec::new();

        JpegEncoder::new_with_quality(&mut bytes, 90)
            .write_image(&pixels, side, side, image::ExtendedColorType::Rgb8)
            .expect("an encoded JPEG");
        CoverArt {
            format: ImageFormat::Jpeg,
            bytes,
        }
    }

    fn scan_root(library: &Library, root: &Path) {
        library
            .scan(ScanOptions {
                roots: vec![root.to_path_buf()],
                incremental: false,
                follow_symlinks: false,
                extract_cover_art: true,
                workers: NonZeroUsize::MIN,
            })
            .expect("a scan starts")
            .join()
            .expect("the scan finishes");
    }

    #[test]
    fn a_fetched_cover_reaches_the_seam() {
        let scratch = Scratch::new("fetched");
        let track = scratch.write("Album/01.wav", &wave_with_album("First", "Harbour", "Wren"));
        let library = Library::open_in_memory().expect("a library");

        scan_root(&library, &scratch.root);

        let album = library
            .albums(&AlbumQuery::default())
            .expect("albums")
            .pop()
            .expect("one album");
        let fetched = png_cover(64, 40);

        assert!(
            library
                .land_archive_cover(album.id, &fetched)
                .expect("the cover lands")
        );

        let location = MediaLocation::local(&track);
        let covers = library.covers();

        assert_eq!(covers.cover(&location, None), Some(fetched));
    }

    #[test]
    fn a_vault_jxl_cover_reaches_the_seam_in_a_format_a_receiver_draws() {
        let scratch = Scratch::new("vault");
        let music = scratch.root.join("music");
        let vault_root = scratch.root.join("vault");
        let first = scratch.write(
            "music/Lossless/01.wav",
            &wave_with_album("First", "Lossless Sleeve", "Wren"),
        );
        let second = scratch.write(
            "music/Photo/01.wav",
            &wave_with_album("Second", "Photo Sleeve", "Wren"),
        );

        let vault = Arc::new(Vault::make(&vault_root).expect("a vault"));
        let library =
            Library::open_with_vault(&scratch.root.join("library.sqlite"), Arc::clone(&vault))
                .expect("a library with vault");

        scan_root(&library, &music);

        let albums = library.albums(&AlbumQuery::default()).expect("albums");
        let lossless_album = albums
            .iter()
            .find(|album| album.title == "Lossless Sleeve")
            .expect("the lossless album");
        let photo_album = albums
            .iter()
            .find(|album| album.title == "Photo Sleeve")
            .expect("the photo album");

        let lossless_source = png_cover(64, 90);

        assert!(
            library
                .land_archive_cover(lossless_album.id, &lossless_source)
                .expect("the lossless cover lands in the vault")
        );

        let photo_source = jpeg_cover(400);

        assert!(
            library
                .land_archive_cover(photo_album.id, &photo_source)
                .expect("the photo cover lands in the vault")
        );

        let vaulted = vault.covers().expect("vault covers");

        assert_eq!(vaulted.len(), 2);
        assert!(
            vaulted
                .iter()
                .all(|cover| cover.path.extension().and_then(|ext| ext.to_str()) == Some("jxl")),
            "expected both vault covers to be stored as JXL: {vaulted:?}"
        );

        let covers = library.covers();

        let lossless = covers
            .cover(&MediaLocation::local(&first), None)
            .expect("the lossless vault cover is read");
        let photo = covers
            .cover(&MediaLocation::local(&second), None)
            .expect("the transcoded vault cover is read");

        assert_eq!(lossless.format_of_its_bytes(), ImageFormat::Png);
        assert_eq!(ImageFormat::sniff(&lossless.bytes), Some(ImageFormat::Png));
        assert_eq!(photo.format_of_its_bytes(), ImageFormat::Jpeg);
        assert_eq!(photo.bytes, photo_source.bytes);
    }

    #[test]
    fn a_folder_picture_is_found_in_order_case_insensitively_and_skips_unusable_files() {
        let scratch = Scratch::new("folder");
        let track = scratch.write("Album/01.wav", &wave_with_album("First", "Drift", "Wren"));
        let front = png_cover(16, 10);
        let folder = jpeg_cover(32);
        let cover = png_cover(24, 140);

        scratch.write("Album/front.png", &front.bytes);
        scratch.write("Album/Cover.JPG", b"not actually a picture");

        let location = MediaLocation::local(&track);

        assert_eq!(FolderCovers.fallback(&location, None), Some(front));

        scratch.write("Album/FOLDER.JPG", &folder.bytes);

        assert_eq!(FolderCovers.fallback(&location, None), Some(folder));

        scratch.write("Album/Cover.JPG", &cover.bytes);

        assert_eq!(FolderCovers.fallback(&location, None), Some(cover));
    }

    #[test]
    fn a_cut_track_finds_its_albums_cover_by_its_span() {
        let scratch = Scratch::new("cue");
        let audio = scratch.write("Album/disc.wav", &wave_with_album("Disc", "Side A", "Wren"));

        scratch.write(
            "Album/disc.cue",
            b"PERFORMER \"Wren\"\nTITLE \"Side A\"\nFILE \"disc.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Two\"\n    INDEX 01 00:00:05\n",
        );

        let library = Library::open_in_memory().expect("a library");

        scan_root(&library, &scratch.root);

        let album = library
            .albums(&AlbumQuery::default())
            .expect("albums")
            .pop()
            .expect("one album");
        let fetched = png_cover(32, 70);

        library
            .land_archive_cover(album.id, &fetched)
            .expect("the cover lands");

        let second_start = Frames(44_100 * 5 / 75);
        let span = FrameSpan::starting(second_start);

        assert_eq!(
            library
                .covers()
                .cover(&MediaLocation::local(&audio), Some(span)),
            Some(fetched)
        );
    }
}
