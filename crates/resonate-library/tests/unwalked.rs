use std::{
    collections::BTreeMap,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

use resonate_codec::{FormatHint, Media, MediaProvider, Reading};
use resonate_core::{MediaLocation, SourceId};
use resonate_library::{AlbumQuery, Library, Result, Sources};

use crate::support::{ALBUM, ARTIST, TITLE, Wav, all, png, titles};

struct Held {
    source: SourceId,
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl MediaProvider for Held {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, location: &MediaLocation) -> resonate_codec::Result<Media> {
        let bytes = location
            .as_path()
            .and_then(|path| self.files.get(path))
            .ok_or_else(|| resonate_codec::Error::LocatorNotUsable {
                location: location.clone(),
            })?;

        Ok(Media {
            stream: Box::new(Reading::new(Cursor::new(bytes.clone()))),
            hint: Some(FormatHint::Extension(Box::from("wav"))),
        })
    }
}

fn song(title: &str, cover: &[u8]) -> Vec<u8> {
    Wav::new()
        .id3_in_a_chunk()
        .frames(4_410)
        .text(TITLE, title)
        .text(ARTIST, "Example Band")
        .text(ALBUM, "Tideline")
        .picture(cover)
        .build()
}

#[test]
fn songs_held_on_no_disk_are_read_into_the_catalog_through_the_sources_given() -> Result<()> {
    let root = Path::new("/resonate-unwalked/nowhere");
    let one = root.join("Example Band/Tideline/Lantern.wav");
    let two = root.join("Example Band/Tideline/Harbour.wav");
    let cover = png(8);

    let held = Held {
        source: SourceId::local(),
        files: BTreeMap::from([
            (one.clone(), song("Lantern", &cover)),
            (two.clone(), song("Harbour", &cover)),
        ]),
    };
    let sources = Sources::local().and(Arc::new(held));
    let library = Library::open_in_memory()?;

    let read = library.read_unwalked(root, &[one.clone(), two], &sources)?;
    let tracks = all(&library)?;
    let albums = library.albums(&AlbumQuery::default())?;

    assert!(!root.exists());
    assert_eq!(read, 2);
    assert_eq!(titles(&tracks), ["Harbour", "Lantern"]);
    assert_eq!(albums.len(), 1);
    assert_eq!(
        library.cover_art(albums[0].id)?.map(|art| art.bytes),
        Some(cover)
    );
    assert_eq!(library.roots()?, [root.to_path_buf()]);
    assert_eq!(library.read_unwalked(root, &[one], &sources)?, 1);
    assert_eq!(all(&library)?.len(), 2);
    Ok(())
}
