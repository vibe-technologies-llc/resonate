use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, Metadata},
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use super::folders::{Folder, Shape};
use crate::error::Error;

const CARGO_TARGET_MARK: &str = "CACHEDIR.TAG";
const CARGO_LOCK_PREFIX: &str = ".cargo-";
const CARGO_LOCK_SUFFIX: &str = "lock";
const UNIT_FINGERPRINT: &str = "fingerprint";
const OLD_FINGERPRINTS: &str = ".fingerprint";
const OLD_ARTIFACTS: [&str; 2] = ["deps", "build"];
const BUILT: &str = "build";
const INCREMENTAL: &str = "incremental";
const OLD_HASH_DIGITS: usize = 16;
const FINGERPRINT_NOT_NAMING_A_TARGET: [&str; 2] = ["dep-", "output-"];
const FINGERPRINT_STAMP: &str = "invoked.timestamp";
const FINGERPRINT_DETAIL: &str = ".json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
    pub used: SystemTime,
    pub group: Option<String>,
}

pub fn units_of(folder: &Folder) -> Result<Vec<Unit>, Error> {
    match folder.kind.shape() {
        Shape::Cargo => cargo_units(&folder.path),
        Shape::Plain {
            depth,
            aside,
            only,
            package,
        } => plain_units(&folder.path, depth, aside, only, package),
    }
}

pub fn bytes_of(folder: &Folder) -> Result<u64, Error> {
    let mut seen = HashSet::new();
    let mut measure = Measure::default();

    match folder.kind.shape() {
        Shape::Cargo => {
            for entry in entries_within(&folder.path) {
                if !entry.join(CARGO_TARGET_MARK).is_file() {
                    measured_into(&entry, Counting::Shared, &mut seen, &mut measure)?;
                }
            }
        }

        Shape::Plain {
            only: Some(extension),
            ..
        } => {
            for entry in entries_within(&folder.path) {
                if has_extension(&entry, extension) {
                    measured_into(&entry, Counting::Shared, &mut seen, &mut measure)?;
                }
            }
        }

        Shape::Plain { only: None, .. } => {
            measured_into(&folder.path, Counting::Shared, &mut seen, &mut measure)?;
        }
    }
    Ok(measure.bytes)
}

pub fn is_a_cargo_target(folder: &Path) -> bool {
    folder.join(CARGO_TARGET_MARK).is_file() || !profiles_of(folder).is_empty()
}

pub fn profiles_of(target: &Path) -> Vec<PathBuf> {
    let mut profiles = Vec::new();

    for child in folders_within(target) {
        if child.join(CARGO_TARGET_MARK).is_file() {
            continue;
        }

        if !locks_within(&child).is_empty() {
            profiles.push(child);
            continue;
        }

        profiles.extend(
            folders_within(&child)
                .into_iter()
                .filter(|grandchild| !locks_within(grandchild).is_empty()),
        );
    }

    profiles.sort();
    profiles
}

pub fn locks_within(profile: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(profile) else {
        return Vec::new();
    };

    let mut locks: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with(CARGO_LOCK_PREFIX) && name.ends_with(CARGO_LOCK_SUFFIX)
                })
        })
        .collect();

    locks.sort();
    locks
}

fn cargo_units(target: &Path) -> Result<Vec<Unit>, Error> {
    let mut units = Vec::new();

    for profile in profiles_of(target) {
        let named = profile
            .strip_prefix(target)
            .unwrap_or(&profile)
            .display()
            .to_string();

        units.extend(new_layout_units(&profile, &named)?);
        units.extend(old_layout_units(&profile, &named)?);
        units.extend(incremental_units(&profile, &named)?);
    }
    Ok(units)
}

fn new_layout_units(profile: &Path, named: &str) -> Result<Vec<Unit>, Error> {
    let mut units = Vec::new();

    for package in folders_within(&profile.join(BUILT)) {
        let Some(package_name) = file_name(&package) else {
            continue;
        };

        if old_hash_of(&package_name).is_some() {
            continue;
        }

        for unit in folders_within(&package) {
            let fingerprint = unit.join(UNIT_FINGERPRINT);

            units.push(Unit {
                bytes: unit_bytes(&unit)?,
                used: fingerprint_used(&fingerprint, &unit)?,
                group: Some(cargo_group(named, &package_name, &fingerprint)),
                paths: vec![unit],
            });
        }
    }
    Ok(units)
}

fn old_layout_units(profile: &Path, named: &str) -> Result<Vec<Unit>, Error> {
    let fingerprints = folders_within(&profile.join(OLD_FINGERPRINTS));

    if fingerprints.is_empty() {
        return Ok(Vec::new());
    }

    let mut artifacts: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();

    for folder in OLD_ARTIFACTS {
        for artifact in entries_within(&profile.join(folder)) {
            if let Some(hash) = file_name(&artifact).as_deref().and_then(old_hash_of) {
                artifacts.entry(hash).or_default().push(artifact);
            }
        }
    }

    let mut units = Vec::new();

    for fingerprint in fingerprints {
        let Some(name) = file_name(&fingerprint) else {
            continue;
        };
        let Some(hash) = old_hash_of(&name) else {
            continue;
        };

        let package = &name[..name.len() - hash.len() - 1];

        let mut paths = vec![fingerprint.clone()];

        paths.extend(artifacts.remove(&hash).unwrap_or_default());

        let mut bytes = 0;

        for path in &paths {
            bytes += unit_bytes(path)?;
        }

        units.push(Unit {
            bytes,
            used: fingerprint_used(&fingerprint, &fingerprint)?,
            group: Some(cargo_group(named, package, &fingerprint)),
            paths,
        });
    }
    Ok(units)
}

fn incremental_units(profile: &Path, named: &str) -> Result<Vec<Unit>, Error> {
    let mut units = Vec::new();

    for unit in folders_within(&profile.join(INCREMENTAL)) {
        let Some(name) = file_name(&unit) else {
            continue;
        };
        let crate_name = name
            .rsplit_once('-')
            .map_or(name.as_str(), |(crate_name, _)| crate_name);
        let measure = measured(&unit, Counting::Alone)?;

        units.push(Unit {
            bytes: measure.bytes,
            used: measure.newest.unwrap_or_else(|| own_used(&unit)),
            group: Some(format!("{named}/{INCREMENTAL}/{crate_name}")),
            paths: vec![unit],
        });
    }
    Ok(units)
}

fn cargo_group(profile: &str, package: &str, fingerprint: &Path) -> String {
    let mut targets: Vec<String> = entries_within(fingerprint)
        .iter()
        .filter_map(|entry| file_name(entry))
        .filter(|name| {
            name != FINGERPRINT_STAMP
                && !FINGERPRINT_NOT_NAMING_A_TARGET
                    .iter()
                    .any(|prefix| name.starts_with(prefix))
        })
        .map(|name| {
            name.strip_suffix(FINGERPRINT_DETAIL)
                .map_or(name.clone(), str::to_owned)
        })
        .collect();

    targets.sort();
    targets.dedup();
    format!("{profile}/{package}/{}", targets.join(","))
}

pub fn old_hash_of(name: &str) -> Option<String> {
    let stem = name.split('.').next()?;
    let (_, hash) = stem.rsplit_once('-')?;

    (hash.len() == OLD_HASH_DIGITS && hash.chars().all(|digit| digit.is_ascii_hexdigit()))
        .then(|| hash.to_owned())
}

fn fingerprint_used(fingerprint: &Path, otherwise: &Path) -> Result<SystemTime, Error> {
    let newest = entries_within(fingerprint)
        .iter()
        .filter_map(|entry| fs::symlink_metadata(entry).ok())
        .map(|metadata| used(&metadata))
        .max();

    Ok(newest.unwrap_or_else(|| own_used(otherwise)))
}

fn plain_units(
    folder: &Path,
    depth: usize,
    aside: &[&str],
    only: Option<&str>,
    package: Option<&str>,
) -> Result<Vec<Unit>, Error> {
    let mut units = Vec::new();

    for path in entries_at(folder, depth, aside) {
        if only.is_some_and(|extension| !has_extension(&path, extension)) {
            continue;
        }

        if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_symlink()) {
            continue;
        }

        let measure = measured(&path, Counting::Alone)?;
        let packaged = package.filter(|extension| holds_extension(&path, extension));

        units.push(Unit {
            bytes: measure.bytes,
            used: measure.newest.unwrap_or_else(|| own_used(&path)),
            group: packaged.map(str::to_owned),
            paths: vec![path],
        });
    }
    Ok(units)
}

fn entries_at(folder: &Path, depth: usize, aside: &[&str]) -> Vec<PathBuf> {
    let mut level = vec![folder.to_path_buf()];

    for step in 0..depth {
        let last = step + 1 == depth;

        level = level
            .iter()
            .flat_map(|parent| {
                if last {
                    entries_within(parent)
                } else {
                    folders_within(parent)
                }
            })
            .filter(|path| {
                step != 0 || file_name(path).is_none_or(|name| !aside.contains(&name.as_str()))
            })
            .collect();
    }

    level.sort();
    level
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .and_then(|found| found.to_str())
        .is_some_and(|found| found.eq_ignore_ascii_case(extension))
}

fn holds_extension(path: &Path, extension: &str) -> bool {
    let mut waiting = vec![path.to_path_buf()];

    while let Some(path) = waiting.pop() {
        if has_extension(&path, extension) {
            return true;
        }

        waiting.extend(folders_within(&path));
        waiting.extend(
            entries_within(&path)
                .into_iter()
                .filter(|entry| has_extension(entry, extension)),
        );
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Counting {
    Alone,
    Shared,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Measure {
    bytes: u64,
    newest: Option<SystemTime>,
}

fn unit_bytes(path: &Path) -> Result<u64, Error> {
    Ok(measured(path, Counting::Alone)?.bytes)
}

fn measured(path: &Path, counting: Counting) -> Result<Measure, Error> {
    let mut measure = Measure::default();

    measured_into(path, counting, &mut HashSet::new(), &mut measure)?;
    Ok(measure)
}

fn measured_into(
    path: &Path,
    counting: Counting,
    seen: &mut HashSet<(u64, u64)>,
    measure: &mut Measure,
) -> Result<(), Error> {
    let Some(metadata) = present(fs::symlink_metadata(path), path)? else {
        return Ok(());
    };

    if !metadata.is_dir() {
        counted(&metadata, counting, seen, measure);
        return Ok(());
    }

    let mut waiting = vec![path.to_path_buf()];

    while let Some(folder) = waiting.pop() {
        let Some(entries) = present(fs::read_dir(&folder), &folder)? else {
            continue;
        };

        for entry in entries {
            let read_error = |source| Error::Read {
                path: folder.clone(),
                source,
            };

            let entry = entry.map_err(read_error)?;
            let kind = entry.file_type().map_err(read_error)?;

            if kind.is_dir() {
                waiting.push(entry.path());
            } else if let Some(metadata) = present(entry.metadata(), &entry.path())? {
                counted(&metadata, counting, seen, measure);
            }
        }
    }
    Ok(())
}

fn counted(
    metadata: &Metadata,
    counting: Counting,
    seen: &mut HashSet<(u64, u64)>,
    measure: &mut Measure,
) {
    let counts = match (identity(metadata), counting) {
        (None, _) => true,
        (Some(_), Counting::Alone) => false,
        (Some(identity), Counting::Shared) => seen.insert(identity),
    };

    if counts {
        measure.bytes += metadata.len();
    }

    measure.newest = measure.newest.max(Some(used(metadata)));
}

fn present<T>(found: io::Result<T>, path: &Path) -> Result<Option<T>, Error> {
    match found {
        Ok(found) => Ok(Some(found)),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

#[cfg(unix)]
fn identity(metadata: &Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;

    (metadata.nlink() > 1).then(|| (metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn identity(_: &Metadata) -> Option<(u64, u64)> {
    None
}

pub fn used(metadata: &Metadata) -> SystemTime {
    let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);

    metadata
        .accessed()
        .map_or(modified, |accessed| accessed.max(modified))
}

fn own_used(path: &Path) -> SystemTime {
    fs::symlink_metadata(path).map_or(SystemTime::UNIX_EPOCH, |metadata| used(&metadata))
}

fn file_name(path: &Path) -> Option<String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
}

fn entries_within(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };

    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();

    found.sort();
    found
}

fn folders_within(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };

    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();

    found.sort();
    found
}
