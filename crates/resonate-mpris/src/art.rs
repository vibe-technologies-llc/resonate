use std::{
    collections::VecDeque,
    env,
    fmt::Write as _,
    fs::{self, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
    process,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
#[cfg(not(target_os = "linux"))]
use resonate_core::writer::{self, Writer};
use resonate_core::{MediaLocation, TrackId};
use resonate_engine::{CoverArt, QueueRows};
use sha2::{Digest as _, Sha256};

const FOLDER: &str = "resonate-art";

const COVER_BYTES_AT_MOST: usize = 8 * 1024 * 1024;

const COVERS_KEPT: usize = 8;

const QUEUED_COVERS_KEPT: usize = 32;

#[cfg(target_os = "linux")]
const RUNNING_PROCESSES: &str = "/proc";

const RUNTIME_FOLDER: &str = "XDG_RUNTIME_DIR";

#[cfg(unix)]
const OURS_ALONE: u32 = 0o700;

#[cfg(unix)]
const READ_BY_US_ALONE: u32 = 0o600;

const STAGED: &str = ".laying";

#[cfg(not(target_os = "linux"))]
const HELD_WHILE_LAID: &str = ".held";

#[derive(Default)]
pub(crate) struct Pictures {
    folder: Folder,
    drawn: Mutex<Laid>,
    laying: Mutex<()>,
}

#[derive(Default)]
struct Laid {
    made: Option<Marked>,
    drawn: VecDeque<Drawn>,
    queued: AHashMap<TrackId, Drawn>,
}

impl Laid {
    fn names(&self, path: &Path) -> bool {
        self.drawn.iter().any(|held| held.path == path)
            || self.queued.values().any(|held| held.path == path)
    }

    fn let_go_of(&self, path: &Path) {
        if !self.names(path) {
            let _ = fs::remove_file(path);
        }
    }

    fn room_for_queued(&self, path: &Path, track: TrackId) -> bool {
        let files: AHashSet<&Path> = self
            .queued
            .iter()
            .filter(|(row, _)| **row != track)
            .map(|(_, held)| held.path.as_path())
            .collect();
        files.contains(path) || files.len() < QUEUED_COVERS_KEPT
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kept {
    Playing,
    Queued,
}

struct Drawn {
    playing: Option<Playing>,
    path: PathBuf,
    uri: String,
}

struct Playing {
    track: TrackId,
    art: Weak<CoverArt>,
}

impl Playing {
    fn is(&self, other: &Self) -> bool {
        self.track == other.track && Weak::ptr_eq(&self.art, &other.art)
    }
}

impl Pictures {
    pub(crate) fn uri(&self, track: TrackId, art: &Arc<CoverArt>) -> Option<String> {
        let playing = Playing {
            track,
            art: Arc::downgrade(art),
        };
        self.laid_down(Some(playing), art, Kept::Playing)
    }

    pub(crate) fn queued_uri(&self, track: TrackId, art: &Arc<CoverArt>) -> Option<String> {
        let queued = Playing {
            track,
            art: Arc::downgrade(art),
        };
        self.laid_down(Some(queued), art, Kept::Queued)
    }

    pub(crate) fn uri_of(&self, art: &CoverArt) -> Option<String> {
        self.laid_down(None, art, Kept::Playing)
    }

    pub(crate) fn keep_rows(&self, queue: &QueueRows) {
        let mut laid = self.drawn.lock();

        if laid.queued.is_empty() {
            return;
        }

        let held: AHashSet<TrackId> = queue.iter().map(|item| item.id).collect();

        let mut gone = Vec::new();

        laid.queued.retain(|track, drawn| {
            let stays = held.contains(track);

            if !stays {
                gone.push(drawn.path.clone());
            }
            stays
        });

        for path in gone {
            laid.let_go_of(&path);
        }
    }

    fn laid_down(&self, playing: Option<Playing>, art: &CoverArt, kept: Kept) -> Option<String> {
        if art.bytes.len() > COVER_BYTES_AT_MOST {
            tracing::debug!(
                bytes = art.bytes.len(),
                "a cover too large to lay down for the bus to name"
            );
            return None;
        }

        let path = {
            let mut laid = self.drawn.lock();

            if laid.made.is_none() {
                match made_ours(&self.folder.0) {
                    Ok(marked) => laid.made = Some(marked),

                    Err(error) => {
                        tracing::debug!(
                            %error,
                            folder = %self.folder.0.display(),
                            "no folder of our own could be made for the covers the bus names"
                        );
                        return None;
                    }
                }
            }

            let drawn_for = |held: &&Drawn| {
                held.playing
                    .as_ref()
                    .zip(playing.as_ref())
                    .is_some_and(|(drawn_for, playing)| drawn_for.is(playing))
            };
            let held = match (kept, playing.as_ref()) {
                (Kept::Playing, _) => laid.drawn.iter().find(drawn_for),
                (Kept::Queued, Some(queued)) => laid.queued.get(&queued.track).filter(drawn_for),
                (Kept::Queued, None) => None,
            };

            if let Some(held) = held {
                return Some(held.uri.clone());
            }

            let path = self.folder.0.join(name_of(art));

            if let (Kept::Queued, Some(queued)) = (kept, playing.as_ref())
                && !laid.room_for_queued(&path, queued.track)
            {
                return None;
            }
            path
        };

        let laying = self.laying.lock();
        let written = lay_down(&path, &art.bytes);

        drop(laying);

        if let Err(error) = written {
            tracing::debug!(
                %error,
                path = %path.display(),
                "a cover could not be laid down for the bus to name"
            );
            return None;
        }

        let uri = MediaLocation::local(&path).to_uri();
        let mut laid = self.drawn.lock();

        if laid.made.is_none() {
            let _ = fs::remove_file(&path);

            return None;
        }

        let drawn = Drawn {
            playing,
            path,
            uri: uri.clone(),
        };

        match (kept, drawn.playing.as_ref().map(|queued| queued.track)) {
            (Kept::Queued, Some(track)) => {
                if let Some(replaced) = laid.queued.insert(track, drawn) {
                    laid.let_go_of(&replaced.path);
                }
            }

            (Kept::Queued, None) | (Kept::Playing, _) => {
                laid.drawn.push_back(drawn);

                while laid.drawn.len() > COVERS_KEPT {
                    let Some(gone) = laid.drawn.pop_front() else {
                        break;
                    };

                    laid.let_go_of(&gone.path);
                }
            }
        }
        Some(uri)
    }

    pub(crate) fn forget(&self) {
        let mut laid = self.drawn.lock();

        if laid.made.take().is_some() {
            let _ = fs::remove_dir_all(&self.folder.0);
        }

        laid.drawn.clear();
        laid.queued.clear();
    }
}

fn name_of(art: &CoverArt) -> String {
    let digest = Sha256::digest(&art.bytes);
    let mut name = String::with_capacity(digest.len() * 2 + 4);

    for byte in digest {
        let _ = write!(name, "{byte:02x}");
    }

    name.push('.');
    name.push_str(art.format.extension());
    name
}

struct Folder(PathBuf);

impl Default for Folder {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let held = NEXT.fetch_add(1, Ordering::Relaxed);
        let beneath = env::var_os(RUNTIME_FOLDER)
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute())
            .unwrap_or_else(env::temp_dir);

        if held == 0 {
            sweep_the_departed(&beneath);
        }

        Self(beneath.join(format!("{FOLDER}-{}-{held}", process::id())))
    }
}

#[cfg(not(target_os = "linux"))]
fn sweep_the_departed(temporary: &Path) {
    let Ok(entries) = fs::read_dir(temporary) else {
        return;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(laid_down_by) else {
            continue;
        };
        let marker = entry.path().join(HELD_WHILE_LAID);

        if pid != process::id()
            && marker.exists()
            && writer::writer_of(&marker, pid) == Writer::Gone
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(target_os = "linux")]
fn sweep_the_departed(temporary: &Path) {
    let Ok(entries) = fs::read_dir(temporary) else {
        return;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(laid_down_by) else {
            continue;
        };

        if pid != process::id() && !Path::new(RUNNING_PROCESSES).join(pid.to_string()).exists() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn laid_down_by(name: &str) -> Option<u32> {
    let rest = name.strip_prefix(FOLDER)?.strip_prefix('-')?;
    let (pid, count) = rest.split_once('-')?;

    count.parse::<u64>().ok()?;
    pid.parse().ok()
}

#[cfg(target_os = "linux")]
type Marked = ();

#[cfg(not(target_os = "linux"))]
type Marked = writer::Held;

#[cfg(target_os = "linux")]
fn made_ours(folder: &Path) -> io::Result<Marked> {
    made_for_us_alone(folder)
}

#[cfg(not(target_os = "linux"))]
fn made_ours(folder: &Path) -> io::Result<Marked> {
    made_for_us_alone(folder)?;
    writer::Held::made(&folder.join(HELD_WHILE_LAID))
}

#[cfg(unix)]
fn made_for_us_alone(folder: &Path) -> io::Result<()> {
    use std::{fs::DirBuilder, os::unix::fs::DirBuilderExt as _};

    DirBuilder::new().mode(OURS_ALONE).create(folder)
}

#[cfg(windows)]
fn made_for_us_alone(folder: &Path) -> io::Result<()> {
    fs::DirBuilder::new().create(folder)
}

fn lay_down(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if already_laid(path, bytes) {
        return Ok(());
    }

    let staged = staging_for(path);
    let laid = write_staged(&staged, bytes).and_then(|()| fs::rename(&staged, path));

    if laid.is_err() {
        let _ = fs::remove_file(&staged);
    }
    laid
}

fn already_laid(path: &Path, bytes: &[u8]) -> bool {
    fs::symlink_metadata(path).is_ok_and(|held| held.is_file() && held.len() == bytes.len() as u64)
        && fs::read(path).is_ok_and(|held| held == bytes)
}

fn staging_for(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();

    name.push(STAGED);
    path.with_file_name(name)
}

fn write_staged(staged: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();

    options.write(true).create(true).truncate(true);
    restrict_to_us(&mut options);

    let mut file = options.open(staged)?;
    file.write_all(bytes)
}

#[cfg(unix)]
fn restrict_to_us(options: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt as _;

    options.mode(READ_BY_US_ALONE);
}

#[cfg(windows)]
fn restrict_to_us(_: &mut OpenOptions) {}

#[cfg(test)]
mod tests {
    use resonate_engine::{ImageFormat, QueueItem};

    use super::*;

    fn art() -> Arc<CoverArt> {
        Arc::new(CoverArt {
            format: ImageFormat::Png,
            bytes: b"\x89PNG\r\n\x1a\nthe cover".to_vec(),
        })
    }

    fn track(id: u64) -> TrackId {
        TrackId::new(id).expect("a non-zero track id")
    }

    #[test]
    fn a_cover_is_laid_down_once_and_named_by_the_uri_that_reads_it_back() {
        let pictures = Pictures::default();
        let art = art();

        let uri = pictures.uri(track(1), &art).expect("a cover was laid down");

        assert_eq!(pictures.uri(track(1), &art).as_deref(), Some(uri.as_str()));

        let laid = MediaLocation::from_uri(&uri).expect("a local location");
        let path = laid.as_path().expect("a path");

        assert_eq!(fs::read(path).expect("the cover reads back"), art.bytes);
        assert_eq!(path.extension().and_then(|held| held.to_str()), Some("png"));

        pictures.forget();

        assert!(!path.exists(), "a cover outlived the service that laid it");
    }

    fn cover(number: u64) -> Arc<CoverArt> {
        Arc::new(CoverArt {
            format: ImageFormat::Png,
            bytes: format!("\u{89}PNG cover {number}").into_bytes(),
        })
    }

    fn laid(uri: &str) -> PathBuf {
        MediaLocation::from_uri(uri)
            .and_then(|location| location.as_path().map(Path::to_path_buf))
            .expect("a local path")
    }

    #[test]
    fn two_tracks_of_one_album_share_one_cover_and_two_albums_do_not() {
        let pictures = Pictures::default();

        let first = pictures.uri(track(1), &cover(1)).expect("the first cover");
        let again = pictures.uri(track(2), &cover(1)).expect("the same cover");
        let second = pictures.uri(track(3), &cover(2)).expect("the second cover");

        assert_eq!(first, again);
        assert_ne!(first, second);

        pictures.forget();
    }

    #[test]
    fn a_track_id_minted_again_for_another_file_is_drawn_with_that_files_cover() {
        let pictures = Pictures::default();

        let first = pictures.uri(track(u64::MAX), &cover(1)).expect("a cover");
        let next = pictures
            .uri(track(u64::MAX), &cover(2))
            .expect("another cover");

        assert_ne!(
            first, next,
            "a reused id was answered with the last picture"
        );
        assert_eq!(
            fs::read(laid(&next)).expect("the cover reads back"),
            cover(2).bytes
        );

        pictures.forget();
    }

    #[test]
    fn only_the_last_few_covers_are_kept_on_disc() {
        let pictures = Pictures::default();

        let oldest = pictures.uri(track(1), &cover(1)).expect("the first cover");

        for number in 2..=(COVERS_KEPT as u64 + 1) {
            pictures
                .uri(track(number), &cover(number))
                .expect("a cover");
        }

        assert!(!laid(&oldest).exists(), "a cover outlived the ones kept");

        let held = fs::read_dir(&pictures.folder.0)
            .expect("the folder")
            .flatten()
            .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
            .count();

        assert_eq!(held, COVERS_KEPT);

        pictures.forget();
    }

    fn queued(ids: &[u64]) -> QueueRows {
        ids.iter()
            .map(|id| QueueItem {
                id: track(*id),
                location: MediaLocation::local(format!("/music/{id}.flac")),
                span: None,
            })
            .collect()
    }

    #[test]
    fn a_queued_rows_cover_outlives_the_playing_ones_and_goes_with_its_row() {
        let pictures = Pictures::default();

        let next = pictures
            .queued_uri(track(100), &cover(100))
            .expect("the queued row's cover");

        for number in 1..=(COVERS_KEPT as u64 + 1) {
            pictures
                .uri(track(number), &cover(number))
                .expect("a cover");
        }

        assert!(
            laid(&next).exists(),
            "the playing covers turned over took a queued row's cover with them"
        );

        pictures.keep_rows(&queued(&[100]));

        assert!(laid(&next).exists(), "a row still queued lost its cover");

        pictures.keep_rows(&queued(&[1]));

        assert!(
            !laid(&next).exists(),
            "a cover outlived the row it was laid for"
        );

        pictures.forget();
    }

    #[test]
    fn a_queued_row_past_the_covers_kept_is_named_no_cover_rather_than_one_that_dies() {
        let pictures = Pictures::default();
        let album = cover(1);

        let mut named = Vec::new();

        for number in 1..=(QUEUED_COVERS_KEPT as u64) {
            named.push(
                pictures
                    .queued_uri(track(number), &cover(number))
                    .expect("room for this cover"),
            );
        }

        let same_album = pictures
            .queued_uri(track(1_000), &album)
            .expect("a cover already laid down costs no room");

        assert_eq!(same_album, named[0]);
        assert_eq!(pictures.queued_uri(track(2_000), &cover(2_000)), None);
        assert!(named.iter().all(|uri| laid(uri).exists()));

        pictures.forget();
    }

    #[test]
    fn a_folder_someone_else_made_first_is_never_laid_a_cover_in() {
        let pictures = Pictures::default();

        fs::create_dir_all(&pictures.folder.0).expect("a folder standing where ours would go");

        assert_eq!(pictures.uri(track(1), &art()), None);
        assert_eq!(
            fs::read_dir(&pictures.folder.0)
                .expect("the folder")
                .count(),
            0,
            "a cover was written into a folder this process did not make"
        );

        fs::remove_dir(&pictures.folder.0).expect("the folder taken away");
    }

    #[test]
    #[cfg(unix)]
    fn the_folder_a_cover_is_laid_in_is_readable_by_this_user_alone() {
        use std::os::unix::fs::PermissionsExt as _;

        let pictures = Pictures::default();

        pictures
            .uri(track(1), &art())
            .expect("a cover was laid down");

        let mode = fs::metadata(&pictures.folder.0)
            .expect("the folder")
            .permissions()
            .mode();

        assert_eq!(mode & 0o777, OURS_ALONE);

        pictures.forget();
    }

    fn laid_for(pictures: &Pictures, art: &CoverArt) -> PathBuf {
        pictures.folder.0.join(name_of(art))
    }

    #[test]
    fn a_cover_that_could_not_be_written_is_never_named_and_leaves_nothing_behind() {
        let pictures = Pictures::default();

        pictures.uri(track(1), &cover(1)).expect("the folder made");

        let unwritten = cover(2);
        let path = laid_for(&pictures, &unwritten);
        let staged = staging_for(&path);

        fs::create_dir(&staged).expect("something standing where the staging file goes");

        assert_eq!(pictures.uri(track(2), &unwritten), None);
        assert!(
            !path.exists(),
            "a cover that failed was left where the bus reads it"
        );

        fs::remove_dir(&staged).expect("the obstacle taken away");

        let uri = pictures
            .uri(track(2), &unwritten)
            .expect("the cover laid down the second time");

        assert_eq!(fs::read(laid(&uri)).expect("the cover"), unwritten.bytes);
        assert!(!staged.exists(), "the staging file outlived the rename");

        pictures.forget();
    }

    #[test]
    fn a_cover_cut_short_on_disc_is_written_again_rather_than_named() {
        let pictures = Pictures::default();

        pictures.uri(track(1), &cover(1)).expect("the folder made");

        let art = cover(2);
        let path = laid_for(&pictures, &art);

        fs::write(&path, &art.bytes[..3]).expect("a cover cut short");

        let uri = pictures.uri(track(2), &art).expect("the cover laid down");

        assert_eq!(fs::read(laid(&uri)).expect("the cover"), art.bytes);

        pictures.forget();
    }

    #[test]
    fn a_cover_is_named_by_the_hash_of_its_content() {
        let art = art();
        let name = name_of(&art);
        let (stem, extension) = name.split_once('.').expect("a stem and an extension");

        assert_eq!(extension, "png");
        assert_eq!(stem.len(), 64);
        assert!(stem.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(name_of(&art), name_of(&cover(1)));
        assert_eq!(name_of(&art), name_of(&self::art()));
    }

    #[test]
    fn a_cover_of_the_same_length_but_other_content_is_not_taken_as_laid() {
        let pictures = Pictures::default();

        pictures.uri(track(1), &cover(1)).expect("the folder made");

        let art = cover(2);
        let path = laid_for(&pictures, &art);
        let impostor = vec![b'x'; art.bytes.len()];

        fs::write(&path, &impostor).expect("a file of the same length standing in its place");

        let uri = pictures.uri(track(2), &art).expect("the cover laid down");

        assert_eq!(fs::read(laid(&uri)).expect("the cover"), art.bytes);

        pictures.forget();
    }

    #[test]
    fn a_cover_of_a_hundred_megabytes_is_not_laid_down() {
        let pictures = Pictures::default();

        pictures.uri(track(1), &cover(1)).expect("the folder made");

        let huge = Arc::new(CoverArt {
            format: ImageFormat::Png,
            bytes: vec![0; 100 * 1024 * 1024],
        });

        assert_eq!(pictures.uri(track(2), &huge), None);
        assert_eq!(pictures.queued_uri(track(3), &huge), None);
        assert_eq!(pictures.uri_of(&huge), None);
        assert!(!laid_for(&pictures, &huge).exists());
        assert!(!staging_for(&laid_for(&pictures, &huge)).exists());

        let just_fits = Arc::new(CoverArt {
            format: ImageFormat::Png,
            bytes: vec![0; COVER_BYTES_AT_MOST],
        });

        assert!(pictures.uri(track(4), &just_fits).is_some());

        pictures.forget();
    }

    #[test]
    fn a_folder_is_named_by_the_process_that_laid_it_down() {
        assert_eq!(laid_down_by("resonate-art-4242-0"), Some(4242));
        assert_eq!(laid_down_by("resonate-art-4242"), None);
        assert_eq!(laid_down_by("resonate-config-4242-0"), None);
    }
}
