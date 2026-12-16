use std::{
    fs,
    io::ErrorKind,
    mem,
    path::{Path, PathBuf},
};

use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use resonate_core::file_facts;
use rusqlite::{Connection, Transaction, params};

use crate::{Error, Result, StoreOp, scan::walked_from, store};

pub fn device(path: &Path) -> Option<u64> {
    file_facts::volume_of(path)
}

#[derive(Default)]
pub(crate) struct MountPoints(AHashSet<PathBuf>);

impl MountPoints {
    pub(crate) fn read() -> Self {
        fs::read_to_string(MOUNT_TABLE)
            .map(|table| Self::of(&table))
            .unwrap_or_default()
    }

    fn of(table: &str) -> Self {
        Self(mount_points_in(table).map(|(point, _)| point).collect())
    }

    pub(crate) fn hold(&self, directory: &Path) -> bool {
        self.0.contains(directory)
    }
}

pub fn is_mounted(volume: &Path) -> bool {
    is_mounted_among(volume, &MountPoints::read())
}

pub(crate) fn is_mounted_among(volume: &Path, points: &MountPoints) -> bool {
    let inner = device(volume);
    let outer = volume.parent().and_then(device);
    inner.is_some() && outer.is_some() && (inner != outer || points.hold(volume))
}

pub fn held(connection: &Connection) -> Result<Vec<PathBuf>> {
    connection
        .prepare("SELECT path FROM volumes ORDER BY path")
        .and_then(|mut statement| {
            statement
                .query_map([], |row| {
                    row.get::<_, String>(0).map(|path| store::path_of(&path))
                })
                .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        })
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub fn absent(connection: &Connection) -> Result<Vec<PathBuf>> {
    let points = MountPoints::read();
    Ok(held(connection)?
        .into_iter()
        .filter(|volume| !is_mounted_among(volume, &points))
        .collect())
}

pub(crate) const MOUNT_TABLE: &str = "/proc/self/mounts";
const FILESYSTEM_TABLE: &str = "/etc/fstab";
const OCTAL_ESCAPE: char = '\\';
const COMMENT: char = '#';
const THE_ROOT: &str = "/";

pub(crate) fn mount_points_in(table: &str) -> impl Iterator<Item = (PathBuf, &str)> {
    table.lines().filter_map(|line| {
        if line.trim_start().starts_with(COMMENT) {
            return None;
        }

        let mut fields = line.split_whitespace();

        let _device = fields.next()?;
        let point = PathBuf::from(unescaped_mount(fields.next()?));
        let kind = fields.next()?;
        Some((point, kind))
    })
}

fn unescaped_mount(field: &str) -> String {
    let mut written = String::with_capacity(field.len());
    let mut characters = field.chars().peekable();

    while let Some(character) = characters.next() {
        if character != OCTAL_ESCAPE {
            written.push(character);
            continue;
        }

        let digits: String = (0..3).filter_map(|_| characters.next()).collect();
        match u8::from_str_radix(&digits, 8) {
            Ok(byte) => written.push(char::from(byte)),

            Err(_) => {
                written.push(character);
                written.push_str(&digits);
            }
        }
    }
    written
}

pub fn listed_and_not_mounted() -> Vec<PathBuf> {
    let (Ok(listed), Ok(mounted)) = (
        fs::read_to_string(FILESYSTEM_TABLE),
        fs::read_to_string(MOUNT_TABLE),
    ) else {
        return Vec::new();
    };
    not_mounted_of(&listed, &mounted)
}

fn not_mounted_of(listed: &str, mounted: &str) -> Vec<PathBuf> {
    let mounted = MountPoints::of(mounted);
    mount_points_in(listed)
        .map(|(point, _)| point)
        .filter(|point| point.is_absolute() && point != Path::new(THE_ROOT))
        .filter(|point| !mounted.hold(point))
        .collect()
}

#[cfg(not(target_os = "macos"))]
const WHERE_DESKTOPS_MOUNT: &[(&str, usize)] = &[("/run/media", 2), ("/media", 2), ("/mnt", 1)];

#[cfg(target_os = "macos")]
const WHERE_DESKTOPS_MOUNT: &[(&str, usize)] = &[("/Volumes", 1)];

pub fn is_under_a_mount_point_not_there(path: &Path) -> bool {
    WHERE_DESKTOPS_MOUNT
        .iter()
        .any(|(base, deepest)| under_a_mount_point_not_there_below(path, Path::new(base), *deepest))
}

fn under_a_mount_point_not_there_below(path: &Path, base: &Path, deepest: usize) -> bool {
    let Ok(below) = path.strip_prefix(base) else {
        return false;
    };
    let mut candidate = base.to_path_buf();

    for component in below.components().take(deepest) {
        candidate.push(component);

        if !candidate.exists() {
            return true;
        }

        if is_mounted(&candidate) {
            return false;
        }
    }
    false
}

pub fn is_on_an_absent_one(path: &Path, absent: &[PathBuf]) -> bool {
    absent.iter().any(|volume| path.starts_with(volume))
}

pub(crate) struct OutOfReach {
    volumes: Vec<PathBuf>,
    folders: AHashMap<PathBuf, bool>,
}

impl OutOfReach {
    pub(crate) fn of(held: Vec<PathBuf>, roots: Vec<PathBuf>) -> Self {
        let points = MountPoints::read();
        let mut volumes: Vec<PathBuf> = held
            .into_iter()
            .filter(|volume| !is_mounted_among(volume, &points))
            .collect();

        volumes.extend(roots.into_iter().filter(|root| !root.is_dir()));
        volumes.extend(listed_and_not_mounted());
        Self {
            volumes,
            folders: AHashMap::new(),
        }
    }

    pub(crate) fn has_gone(&mut self, path: &Path) -> bool {
        match fs::metadata(path) {
            Ok(metadata) => !metadata.is_file(),

            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                !is_on_an_absent_one(path, &self.volumes)
                    && !is_under_a_mount_point_not_there(path)
                    && path.parent().is_some_and(|folder| {
                        folder.is_dir() || self.nearest_standing_folder_holds_something(folder)
                    })
            }

            Err(error) => {
                tracing::debug!(%error, path = %path.display(), "a file that could not be asked about is not taken as gone");
                false
            }
        }
    }

    fn nearest_standing_folder_holds_something(&mut self, folder: &Path) -> bool {
        if let Some(verdict) = self.folders.get(folder) {
            return *verdict;
        }

        let verdict = if folder.is_dir() {
            fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some())
        } else {
            folder
                .parent()
                .is_some_and(|above| self.nearest_standing_folder_holds_something(above))
        };

        self.folders.insert(folder.to_path_buf(), verdict);
        verdict
    }
}

pub fn under(paths: impl IntoIterator<Item = impl AsRef<Path>>) -> Vec<PathBuf> {
    let mut by_folder = AHashMap::new();
    let mut found = AHashSet::new();

    for path in paths {
        let Some(folder) = path.as_ref().parent() else {
            continue;
        };
        let point = by_folder
            .entry(folder.to_path_buf())
            .or_insert_with(|| mount_point_above(folder, device));

        if let Some(point) = point {
            found.insert(point.clone());
        }
    }
    found.into_iter().collect()
}

fn mount_point_above(folder: &Path, device: impl Fn(&Path) -> Option<u64>) -> Option<PathBuf> {
    let (mut point, inner) = folder
        .ancestors()
        .find_map(|standing| device(standing).map(|inner| (standing, inner)))?;

    loop {
        let parent = point.parent()?;

        if device(parent)? != inner {
            return Some(point.to_path_buf());
        }

        point = parent;
    }
}

#[derive(Default)]
pub(crate) struct Mounting(Mutex<Seen>);

#[derive(Default)]
struct Seen {
    every: Vec<PathBuf>,
    unnoted: Vec<PathBuf>,
}

impl Mounting {
    pub(crate) fn seen_at(&self, volume: &Path) {
        let mut seen = self.0.lock();

        seen.every.push(volume.to_path_buf());
        seen.unnoted.push(volume.to_path_buf());
    }

    pub(crate) fn unnoted(&self) -> Vec<PathBuf> {
        mem::take(&mut self.0.lock().unnoted)
    }

    pub(crate) fn every(&self) -> Vec<PathBuf> {
        self.0.lock().every.clone()
    }
}

pub fn note(tx: &Transaction<'_>, volumes: &[PathBuf]) -> Result<()> {
    for volume in volumes {
        store::cached(
            tx,
            "INSERT OR IGNORE INTO volumes (path) VALUES (?1)",
            params![store::path_text(volume)],
        )
        .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }
    Ok(())
}

pub fn settle(tx: &Transaction<'_>, walked: &[PathBuf], mounted: &[PathBuf]) -> Result<()> {
    note(tx, mounted)?;

    for volume in held(tx)? {
        let unwalked = !walked.iter().any(|root| volume.starts_with(root));

        if unwalked
            || mounted.contains(&volume)
            || holds_a_track(tx, &volume)?
            || holds_a_listed_row(tx, &volume)?
        {
            continue;
        }

        forget(tx, &volume)?;
    }
    Ok(())
}

fn holds_a_track(connection: &Connection, volume: &Path) -> Result<bool> {
    holds_in(
        connection,
        volume,
        "SELECT EXISTS (SELECT 1 FROM tracks WHERE path >= ?1 AND path < ?2)",
    )
}

fn holds_a_listed_row(connection: &Connection, volume: &Path) -> Result<bool> {
    holds_in(
        connection,
        volume,
        "SELECT EXISTS (SELECT 1 FROM playlist_entries WHERE path >= ?1 AND path < ?2)",
    )
}

fn holds_in(connection: &Connection, volume: &Path, question: &str) -> Result<bool> {
    let (from, past) = walked_from(&store::path_text(volume));
    connection
        .query_row(question, params![from, past], |row| row.get(0))
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub fn retire_at_or_under(tx: &Transaction<'_>, folder: &Path) -> Result<()> {
    for volume in held(tx)? {
        if !volume.starts_with(folder) || holds_a_track(tx, &volume)? {
            continue;
        }

        forget(tx, &volume)?;
    }
    Ok(())
}

fn forget(tx: &Transaction<'_>, volume: &Path) -> Result<()> {
    tx.execute(
        "DELETE FROM volumes WHERE path = ?1",
        params![store::path_text(volume)],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Delete, source))
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use super::*;

    #[test]
    fn a_path_under_a_mount_point_nothing_is_mounted_at_is_out_of_reach_though_its_siblings_stand()
    {
        let base = env::temp_dir().join(format!("resonate-volumes-{}", process::id()));

        fs::create_dir_all(base.join("me/Other")).expect("a writable temporary folder");

        let music = base.join("me/Stick/Music/a.flac");
        let kept = base.join("me/Other/a.flac");

        assert!(under_a_mount_point_not_there_below(&music, &base, 2));
        assert!(!under_a_mount_point_not_there_below(&kept, &base, 2));
        assert!(!under_a_mount_point_not_there_below(
            Path::new("/elsewhere/me/Stick/a.flac"),
            &base,
            2
        ));
        assert!(under_a_mount_point_not_there_below(
            &base.join("Stick/a.flac"),
            &base,
            1
        ));

        fs::remove_dir_all(&base).expect("the temporary folder goes");
    }

    #[test]
    fn a_folder_is_on_the_volume_whose_mount_point_is_the_highest_folder_sharing_its_device() {
        let device = |path: &Path| match path.to_str()? {
            "/" | "/home" | "/home/me" => Some(1),
            "/data" | "/data/Album" => Some(2),
            _ => None,
        };

        assert_eq!(
            mount_point_above(Path::new("/data/Album/Disc 1"), device),
            Some(PathBuf::from("/data"))
        );
        assert_eq!(
            mount_point_above(Path::new("/data"), device),
            Some(PathBuf::from("/data"))
        );
        assert_eq!(mount_point_above(Path::new("/home/me"), device), None);
        assert_eq!(mount_point_above(Path::new("/"), device), None);
    }

    #[test]
    fn a_bind_mount_of_the_same_filesystem_is_mounted_where_the_table_lists_it_and_not_otherwise() {
        let base = env::temp_dir().join(format!("resonate-binds-{}", process::id()));
        let bound = base.join("Music");

        fs::create_dir_all(&bound).expect("a writable temporary folder");

        let listed = format!(
            "/dev/nvme0n1p2 / btrfs rw 0 0\n/dev/nvme0n1p2 {} btrfs rw 0 0\n",
            bound.display()
        );

        assert!(is_mounted_among(&bound, &MountPoints::of(&listed)));
        assert!(!is_mounted_among(
            &bound,
            &MountPoints::of("/dev/sda1 / ext4 rw 0 0\n")
        ));
        assert!(!is_mounted_among(
            &base.join("Gone"),
            &MountPoints::of(&listed)
        ));

        fs::remove_dir_all(&base).expect("the temporary folder goes");
    }

    #[test]
    #[cfg(unix)]
    fn a_mount_point_the_filesystem_table_lists_and_nothing_is_mounted_at_is_out_of_reach() {
        let listed = "# /etc/fstab\n\
                      UUID=1 / btrfs subvol=@ 0 0\n\
                      UUID=1 /home btrfs subvol=@home 0 0\n\
                      UUID=2 /data/Music\\040Drive ext4 noauto 0 2\n\
                      UUID=3 none swap sw 0 0\n\
                      \n\
                      //nas/media /srv/nas cifs noauto 0 0\n";
        let mounted = "/dev/nvme0n1p2 / btrfs rw 0 0\n\
                       /dev/nvme0n1p2 /home btrfs rw 0 0\n\
                       //nas/media /srv/nas cifs rw 0 0\n";

        assert_eq!(
            not_mounted_of(listed, mounted),
            vec![PathBuf::from("/data/Music Drive")]
        );
    }
}
