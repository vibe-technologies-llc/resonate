use std::sync::Arc;

use resonate_audio::{Cover, CoverImage, CoverKind, SongShown};
use resonate_codec::{CoverArt, ImageFormat, Sources, probe_cover_art};
use resonate_core::{FrameSpan, MediaLocation};

use super::Track;

impl Track {
    pub(super) fn shown(&mut self, sources: &Arc<Sources>) -> SongShown {
        let cover = self
            .cover
            .get_or_insert_with(|| {
                let sources = Arc::clone(sources);
                let location = self.location.clone();
                let span = self.span;

                Cover::read_by(move || cover_of(&sources, &location, span))
            })
            .clone();

        SongShown {
            artist: self.info.tags.artist.clone(),
            album: self.info.tags.album.clone(),
            cover: Some(cover),
        }
    }
}

fn cover_of(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
) -> Option<CoverImage> {
    let art = sources
        .cover(location, span)
        .or_else(|| embedded_cover_of(sources, location))
        .or_else(|| sources.fallback_cover(location, span))?;

    Some(cover_image(art))
}

fn embedded_cover_of(sources: &Sources, location: &MediaLocation) -> Option<CoverArt> {
    probe_cover_art(sources, location)
        .inspect_err(|error| {
            tracing::debug!(%error, %location, "a song's cover would not be read for what it plays to");
        })
        .ok()?
}

fn cover_image(art: CoverArt) -> CoverImage {
    let kind = match art.format_of_its_bytes() {
        ImageFormat::Jpeg => CoverKind::Jpeg,
        ImageFormat::Png => CoverKind::Png,
        ImageFormat::Gif => CoverKind::Gif,
        ImageFormat::Webp => CoverKind::Webp,
        ImageFormat::Bmp => CoverKind::Bmp,
    };

    CoverImage {
        kind,
        bytes: art.bytes,
    }
}
