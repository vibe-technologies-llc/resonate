use std::{
    fs,
    io::{self, Read, Write},
    num::NonZeroU32,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use resonate_codec::{
    Codec, CoverArt, DecodeStatus, Decoder, FileTags, Sources, TagEdit, TagField, TagSink as _,
    Writing,
};
use resonate_core::{
    AudioBuffer, Frames, Isrc, MediaLocation, SampleRate, WholeFile, naming, writer::Held,
};

use crate::{
    Error, Library, Want,
    organise::{self, Layout, Named, Refusal, Volume},
    scan, store, supply, take_in, unreplacing,
};

pub(crate) const STAGED_SUFFIX: &str = "resonate-delivery";
const LARGEST_FILED: u64 = 4 * 1024 * 1024 * 1024;

static STAGED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryFolder {
    pub path: PathBuf,
    pub layout: Layout,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AlbumToFile {
    pub(crate) title: String,
    pub(crate) owner: Option<String>,
    pub(crate) year: Option<i32>,
    pub(crate) discs: u32,
}

#[derive(Debug)]
pub(crate) enum Unfiled {
    NoFolder,
    Unnamed,
    OutOfReach,
    TooLarge,
    Undecodable,
    Lossy,
    NotAsLongAsWanted { heard: Duration },
    Io(io::Error),
    Catalog(Error),
}

impl From<io::Error> for Unfiled {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Filed {
    pub(crate) path: PathBuf,
    pub(crate) root: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ToFile<'a> {
    pub(crate) title: &'a str,
    pub(crate) artist: Option<&'a str>,
    pub(crate) album: Option<&'a AlbumToFile>,
    pub(crate) disc: Option<NonZeroU32>,
    pub(crate) position: Option<u32>,
    pub(crate) length: Option<Duration>,
    pub(crate) tags: Vec<TagEdit>,
    pub(crate) picture: Option<&'a CoverArt>,
}

impl<'a> ToFile<'a> {
    fn wanted(want: &'a Want, album: &'a AlbumToFile) -> Self {
        Self {
            title: &want.title,
            artist: want.artist.as_deref(),
            album: Some(album),
            disc: NonZeroU32::new(want.disc),
            position: Some(want.position),
            length: want.length,
            tags: edits(want, album),
            picture: None,
        }
    }
}

pub(crate) fn filed_for(
    library: &Library,
    into: &DeliveryFolder,
    want: &Want,
    reader: &mut dyn Read,
    extension: &str,
) -> std::result::Result<Filed, Unfiled> {
    let album = library
        .album_to_file(want.album)
        .map_err(Unfiled::Catalog)?;
    let filed = filed(
        library,
        into,
        &ToFile::wanted(want, &album),
        reader,
        extension,
    )?;

    if want.replacing.is_some()
        && let Err(unfiled) = lossless(&filed.path)
    {
        if let Err(error) = fs::remove_file(&filed.path) {
            tracing::warn!(%error, path = %filed.path.display(), "a lossy file filed for a replacement could not be taken away");
        }

        return Err(unfiled);
    }

    if let Err(error) = library.claim_album_keys(
        want.album,
        &keys_for(&filed.path, &filed.root, &album, want),
    ) {
        let _ = fs::remove_file(&filed.path);

        return Err(Unfiled::Catalog(error));
    }
    Ok(filed)
}

pub(crate) fn filed(
    library: &Library,
    into: &DeliveryFolder,
    song: &ToFile<'_>,
    reader: &mut dyn Read,
    extension: &str,
) -> std::result::Result<Filed, Unfiled> {
    let folder = into
        .path
        .canonicalize()
        .ok()
        .filter(|folder| folder.is_dir())
        .ok_or(Unfiled::NoFolder)?;
    let root = library
        .root_reaching(&folder)
        .map_err(Unfiled::Catalog)?
        .unwrap_or_else(|| folder.clone());

    let named = Named {
        album_artist: song.album.and_then(|album| album.owner.as_deref()),
        artist: song.artist,
        album: song.album.map(|album| album.title.as_str()),
        title: song.title,
        year: song.album.and_then(|album| album.year),
        disc: song.disc,
        discs: song.album.map_or(1, |album| album.discs),
        track: song.position,
        genre: None,
        composer: None,
        label: None,
        codec: None,
        extension: Some(extension),
    };
    let volume = Volume::of(&folder);

    let relative = into
        .layout
        .rendered_within(&named, volume.naming, &volume.reach)
        .map_err(|refusal| match refusal {
            Refusal::OutOfReach => Unfiled::OutOfReach,
            _ => Unfiled::Unnamed,
        })?;
    let whole = folder.join(relative);
    let parent = whole.parent().unwrap_or(&folder);

    fs::create_dir_all(parent)?;

    let staged = staged_beside(&whole);

    library.staging(&staged).map_err(Unfiled::Catalog)?;

    let landed = staged_from(reader, &staged).and_then(|held| {
        placed(&staged, &whole, Standing::PassedOver).map(|landed| (landed.path(), held))
    });

    staged_away(library, &staged);

    let path = landed.map(|(path, _)| path)?;

    if let Err(unfiled) = weighed(&path, song.length) {
        let _ = fs::remove_file(&path);

        return Err(unfiled);
    }

    tagged(&path, &song.tags, song.picture);

    Ok(Filed { path, root })
}

pub(crate) enum Beside {
    Standing(PathBuf),
    Placed {
        path: PathBuf,
        file: Option<WholeFile>,
    },
}

pub(crate) fn landed_beside(
    library: &Library,
    whole: &Path,
    reader: &mut dyn Read,
) -> std::result::Result<Beside, Unfiled> {
    let parent = whole.parent().ok_or(Unfiled::Unnamed)?;

    fs::create_dir_all(parent)?;

    let staged = staged_beside(whole);

    library.staging(&staged).map_err(Unfiled::Catalog)?;

    let landed =
        staged_from(reader, &staged).and_then(|_held| placed(&staged, whole, Standing::Weighed));

    staged_away(library, &staged);
    match landed? {
        Landed::Standing(path) => Ok(Beside::Standing(path)),

        Landed::Placed(path) => {
            let Ok(scanned) =
                resonate_codec::probe_scanned(&Sources::local(), &MediaLocation::local(&path))
            else {
                let _ = fs::remove_file(&path);

                return Err(Unfiled::Undecodable);
            };
            let file = scanned
                .packets
                .zip(scanned.info.duration)
                .map(|(packets, frames)| WholeFile {
                    packets: packets.0,
                    frames: frames.get(),
                    rate: scanned.info.spec.rate.hz(),
                });
            Ok(Beside::Placed { path, file })
        }
    }
}

fn weighed(path: &Path, listed: Option<Duration>) -> std::result::Result<(), Unfiled> {
    let location = MediaLocation::local(path);

    if listed.is_none() {
        return resonate_codec::probe(&Sources::local(), &location)
            .map(drop)
            .map_err(|_| Unfiled::Undecodable);
    }

    let (heard, rate) = heard_whole(&location).ok_or(Unfiled::Undecodable)?;
    if supply::lasts_as_long_as(listed, heard, rate) {
        Ok(())
    } else {
        Err(Unfiled::NotAsLongAsWanted {
            heard: heard.to_duration(rate),
        })
    }
}

pub(crate) fn lossless(path: &Path) -> std::result::Result<(), Unfiled> {
    let info = resonate_codec::probe(&Sources::local(), &MediaLocation::local(path))
        .map_err(|_| Unfiled::Undecodable)?;
    if Codec::from_id(info.codec).is_lossless() {
        Ok(())
    } else {
        Err(Unfiled::Lossy)
    }
}

fn heard_whole(location: &MediaLocation) -> Option<(Frames, SampleRate)> {
    let (mut decoder, info) = Decoder::open(&Sources::local(), location).ok()?;

    decoder.follow_format_changes();

    let mut block = AudioBuffer::empty(info.spec);

    loop {
        match decoder.next_block(&mut block).ok()? {
            DecodeStatus::Decoded | DecodeStatus::Reformatted(_) => {}
            DecodeStatus::EndOfStream => return Some((decoder.position(), info.spec.rate)),
        }
    }
}

fn staged_away(library: &Library, staged: &Path) {
    match organise::swept(staged) {
        Ok(()) => {
            if let Err(error) = library.staged_away(staged) {
                tracing::warn!(%error, "a delivery's staging file taken away is still noted as left behind");
            }
        }

        Err(error) => {
            tracing::warn!(%error, staged = %staged.display(), "a delivery's staging file could not be taken away");
        }
    }
}

fn staged_beside(whole: &Path) -> PathBuf {
    let stamped = format!(
        ".{}-{}.{STAGED_SUFFIX}",
        process::id(),
        STAGED.fetch_add(1, Ordering::Relaxed)
    );
    whole.with_file_name(naming::named_within(
        ".",
        whole.file_name().unwrap_or_default(),
        &stamped,
    ))
}

fn staged_from(reader: &mut dyn Read, staged: &Path) -> std::result::Result<Held, Unfiled> {
    let held = Held::made(staged)?;
    let mut file = held.file();

    let copied = io::copy(&mut reader.take(LARGEST_FILED + 1), &mut file)?;

    if copied > LARGEST_FILED {
        return Err(Unfiled::TooLarge);
    }

    file.flush()?;
    file.sync_all()?;
    Ok(held)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Standing {
    PassedOver,
    Weighed,
}

enum Landed {
    Placed(PathBuf),
    Standing(PathBuf),
}

impl Landed {
    fn path(self) -> PathBuf {
        match self {
            Self::Placed(path) | Self::Standing(path) => path,
        }
    }
}

fn placed(staged: &Path, whole: &Path, standing: Standing) -> std::result::Result<Landed, Unfiled> {
    for candidate in take_in::candidates(whole) {
        if fs::symlink_metadata(&candidate).is_ok() {
            if standing == Standing::Weighed && take_in::holds_the_same_bytes(staged, &candidate) {
                return Ok(Landed::Standing(candidate));
            }

            continue;
        }
        match fs::hard_link(staged, &candidate) {
            Ok(()) => return Ok(Landed::Placed(candidate)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) if candidate.exists() => {}
            Err(_) => match unreplacing::renamed_over_nothing(staged, &candidate) {
                Ok(()) => return Ok(Landed::Placed(candidate)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            },
        }
    }
    Err(Unfiled::Io(io::Error::from(io::ErrorKind::AlreadyExists)))
}

fn edits(want: &Want, album: &AlbumToFile) -> Vec<TagEdit> {
    let edit = |field, value: &str| {
        let value = value.trim();
        (!value.is_empty()).then(|| TagEdit {
            field,
            value: value.to_owned(),
        })
    };

    [
        edit(TagField::Title, &want.title),
        want.artist
            .as_deref()
            .and_then(|artist| edit(TagField::Artist, artist)),
        edit(TagField::Album, &album.title),
        album
            .owner
            .as_deref()
            .and_then(|owner| edit(TagField::AlbumArtist, owner)),
        edit(TagField::TrackNumber, &want.position.to_string()),
        edit(TagField::DiscNumber, &want.disc.to_string()),
        album
            .year
            .and_then(|year| edit(TagField::Date, &year.to_string())),
        want.recording
            .as_ref()
            .and_then(|recording| edit(TagField::MusicBrainzTrackId, recording.as_str())),
        want.track
            .as_ref()
            .and_then(|track| edit(TagField::MusicBrainzReleaseTrackId, track.as_str())),
        want.release
            .as_ref()
            .and_then(|release| edit(TagField::MusicBrainzAlbumId, release.as_str())),
        want.isrcs
            .first()
            .map(Isrc::as_str)
            .and_then(|isrc| edit(TagField::Isrc, isrc)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn tagged(path: &Path, edits: &[TagEdit], picture: Option<&CoverArt>) {
    let tags = FileTags::over(Sources::local());
    let location = MediaLocation::local(path);

    if !tags.writes(&location) {
        tracing::debug!(path = %path.display(), "a filed delivery is in a format this build writes no tags into");
        return;
    }

    let written = |picture| {
        tags.write(
            &location,
            Writing {
                edits,
                taken: &[],
                picture,
                unpictured: false,
                popularity: None,
            },
        )
    };
    match (written(picture), picture) {
        (Ok(()), _) => {}

        (Err(error), Some(_)) => {
            tracing::warn!(%error, path = %path.display(), "a filed delivery could not take its picture");

            if let Err(error) = written(None) {
                tracing::warn!(%error, path = %path.display(), "a filed delivery could not be tagged");
            }
        }

        (Err(error), None) => {
            tracing::warn!(%error, path = %path.display(), "a filed delivery could not be tagged");
        }
    }
}

fn keys_for(path: &Path, root: &Path, album: &AlbumToFile, want: &Want) -> Vec<String> {
    if let Some(release) = &want.release {
        return vec![store::release_key(release.as_str())];
    }

    let mut keys = Vec::new();

    if let Some(owner) = album.owner.as_deref() {
        keys.push(store::album_key(&album.title, Some(owner)));
    }

    if let Some(folder) = scan::sleeve(path, root) {
        keys.push(store::sleeve_key(&album.title, &folder));
    }

    if keys.is_empty() {
        keys.push(store::album_key(&album.title, want.artist.as_deref()));
    }
    keys
}

pub(crate) fn roots_of(filed: &[Filed]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = filed.iter().map(|filed| filed.root.clone()).collect();

    roots.sort();
    roots.dedup();
    roots
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use resonate_core::{AlbumId, Mbid, ReleaseTrackId, WantId};

    use super::*;

    fn want() -> Want {
        Want {
            id: WantId::new(1).expect("an id"),
            release_track: ReleaseTrackId::new(1).expect("an id"),
            album: AlbumId::new(1).expect("an id"),
            album_title: "Tideline".to_owned(),
            title: "Lantern".to_owned(),
            artist: Some("Example Band".to_owned()),
            recording: Some(Mbid::new("83d91898-7763-47d7-b03b-b92132375c47").expect("an mbid")),
            track: None,
            release: None,
            isrcs: vec![Isrc::new("GBN9Y1100089").expect("an isrc")],
            length: None,
            disc: 1,
            position: 6,
            wanted: SystemTime::UNIX_EPOCH,
            tried: None,
            offered: None,
            misses: 0,
            held: None,
            replacing: None,
            links: Vec::new(),
            release_links: Vec::new(),
        }
    }

    fn low_tide() -> AlbumToFile {
        AlbumToFile {
            title: "Tideline".to_owned(),
            owner: Some("Example Band".to_owned()),
            year: Some(1971),
            discs: 1,
        }
    }

    #[test]
    fn a_filed_delivery_is_tagged_with_everything_the_want_and_its_album_say() {
        let edits = edits(&want(), &low_tide());
        let said = |field| {
            edits
                .iter()
                .find(|edit| edit.field == field)
                .map(|edit| edit.value.as_str())
        };

        assert_eq!(said(TagField::Title), Some("Lantern"));
        assert_eq!(said(TagField::AlbumArtist), Some("Example Band"));
        assert_eq!(said(TagField::Album), Some("Tideline"));
        assert_eq!(said(TagField::TrackNumber), Some("6"));
        assert_eq!(said(TagField::Date), Some("1971"));
        assert_eq!(said(TagField::Isrc), Some("GBN9Y1100089"));
        assert_eq!(
            said(TagField::MusicBrainzTrackId),
            Some("83d91898-7763-47d7-b03b-b92132375c47")
        );
        assert_eq!(said(TagField::MusicBrainzAlbumId), None);
    }

    #[test]
    fn a_release_names_the_album_alone_and_otherwise_its_owner_and_folder_do() {
        let path = Path::new("/music/Example Band/Tideline/06 Lantern.flac");
        let root = Path::new("/music");

        let released = Want {
            release: Some(Mbid::new("b84ee12a-09ef-421b-82de-0441a926375b").expect("an mbid")),
            ..want()
        };

        assert_eq!(
            keys_for(path, root, &low_tide(), &released),
            vec![store::release_key("b84ee12a-09ef-421b-82de-0441a926375b")]
        );
        assert_eq!(
            keys_for(path, root, &low_tide(), &want()),
            vec![
                store::album_key("Tideline", Some("Example Band")),
                store::sleeve_key("Tideline", Path::new("/music/Example Band/Tideline")),
            ]
        );
    }
}
