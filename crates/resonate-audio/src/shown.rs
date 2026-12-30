use std::{
    fmt,
    sync::{Arc, OnceLock},
};

pub const COVER_BYTES_AT_MOST: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum CoverKind {
    Jpeg,
    Png,
    Gif,
    Webp,
    Bmp,
}

impl CoverKind {
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Bmp => "image/bmp",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverImage {
    pub kind: CoverKind,
    pub bytes: Vec<u8>,
}

struct Unread {
    read: Box<dyn Fn() -> Option<CoverImage> + Send + Sync>,
    image: OnceLock<Option<CoverImage>>,
}

#[derive(Clone)]
pub struct Cover(Arc<Unread>);

impl Cover {
    pub fn read_by(read: impl Fn() -> Option<CoverImage> + Send + Sync + 'static) -> Self {
        Self(Arc::new(Unread {
            read: Box::new(read),
            image: OnceLock::new(),
        }))
    }

    pub fn image(&self) -> Option<&CoverImage> {
        self.0
            .image
            .get_or_init(|| {
                (self.0.read)().filter(|image| image.bytes.len() <= COVER_BYTES_AT_MOST)
            })
            .as_ref()
    }

    pub fn image_if_read(&self) -> Option<Option<&CoverImage>> {
        self.0.image.get().map(Option::as_ref)
    }
}

impl fmt::Debug for Cover {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cover").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default)]
pub struct SongShown {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover: Option<Cover>,
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn counted(bytes: usize) -> (Cover, Arc<AtomicUsize>) {
        let reads = Arc::new(AtomicUsize::new(0));
        let counting = Arc::clone(&reads);

        let cover = Cover::read_by(move || {
            counting.fetch_add(1, Ordering::Relaxed);
            Some(CoverImage {
                kind: CoverKind::Png,
                bytes: vec![0; bytes],
            })
        });

        (cover, reads)
    }

    #[test]
    fn a_cover_is_read_once_and_only_when_its_picture_is_asked_for() {
        let (cover, reads) = counted(16);
        let shared = cover.clone();

        assert_eq!(reads.load(Ordering::Relaxed), 0);
        assert!(cover.image_if_read().is_none());

        assert_eq!(cover.image().map(|image| image.bytes.len()), Some(16));
        assert_eq!(shared.image().map(|image| image.bytes.len()), Some(16));
        assert!(shared.image_if_read().flatten().is_some());
        assert_eq!(reads.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_picture_larger_than_a_cover_is_shown_at_is_left_out() {
        let (at_most, _) = counted(COVER_BYTES_AT_MOST);
        let (past_it, _) = counted(COVER_BYTES_AT_MOST + 1);

        assert!(at_most.image().is_some());
        assert!(past_it.image().is_none());
        assert_eq!(past_it.image_if_read(), Some(None));
    }
}
