#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Command,
};

use crate::{
    error::{Error, Query},
    plan::{Host, OFF_LINUX, WINDOW},
    run,
};

const REPEAT_MARK: &str = " (*)";
const TREE_FORMAT: &str = "{p}\t{f}";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PackageId {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Direct {
    pub external: BTreeMap<String, BTreeSet<PackageId>>,
    pub workspace: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unified {
    pub packages: BTreeSet<String>,
    pub features: BTreeMap<String, BTreeSet<String>>,
    pub transitive_only: BTreeMap<String, BTreeSet<String>>,
}

impl Unified {
    pub fn feature_count(&self) -> usize {
        self.features.values().map(BTreeSet::len).sum()
    }
}

pub fn resolved(root: &Path, locked: bool, host: Host) -> Result<Unified, Error> {
    let excluded: &[&str] = if host.linux { &[] } else { &OFF_LINUX };

    let full = run::asked(
        &mut tree_command(root, locked, excluded, false, false),
        "cargo",
        Query::FullFeatures,
    )?;
    let headless = run::asked(
        &mut tree_command(root, locked, excluded, true, false),
        "cargo",
        Query::HeadlessFeatures,
    )?;
    let direct = run::asked(
        &mut tree_command(root, locked, excluded, true, true),
        "cargo",
        Query::HeadlessDirect,
    )?;

    let full = features_listed(&full, root);
    let headless = features_listed(&headless, root);
    let direct = direct_listed(&direct, root);

    Ok(derived(&full, &headless, &direct))
}

fn tree_command(
    root: &Path,
    locked: bool,
    excluded: &[&str],
    headless: bool,
    direct: bool,
) -> Command {
    let mut command = Command::new("cargo");

    command.current_dir(root).arg("tree");

    if locked {
        command.arg("--locked");
    }

    command.arg("--workspace");

    if headless {
        command.args(["--exclude", WINDOW]);
    }

    for package in excluded {
        command.args(["--exclude", package]);
    }

    if headless {
        command.arg("--no-default-features");
    }

    if direct {
        command.args([
            "--prefix",
            "depth",
            "--depth",
            "1",
            "--no-dedupe",
            "--format",
            "{p}",
        ]);
    } else {
        command.args(["--prefix", "none", "--format", TREE_FORMAT]);
    }
    command
}

fn features_listed(listed: &str, root: &Path) -> BTreeMap<PackageId, BTreeSet<String>> {
    let within = workspace_marker(root);
    let mut found: BTreeMap<PackageId, BTreeSet<String>> = BTreeMap::new();

    for line in listed.lines() {
        let line = strip_repeat(line);
        let Some((left, right)) = line.split_once('\t') else {
            continue;
        };
        let left = left.trim();

        if left.contains(&within) {
            continue;
        }

        let Some(id) = package_id(left) else {
            continue;
        };

        let entry = found.entry(id).or_default();

        for feature in right.split(',') {
            let feature = feature.trim();

            if !feature.is_empty() {
                entry.insert(feature.to_owned());
            }
        }
    }
    found
}

fn direct_listed(listed: &str, root: &Path) -> Direct {
    let within = workspace_marker(root);
    let mut direct = Direct::default();
    let mut current: Option<String> = None;

    for line in listed.lines() {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();

        if digits == 0 {
            continue;
        }

        let Ok(depth) = line[..digits].parse::<usize>() else {
            continue;
        };
        let rest = strip_repeat(line[digits..].trim());

        match depth {
            0 => {
                if let Some(id) = package_id(rest) {
                    direct.external.entry(id.name.clone()).or_default();
                    direct.workspace.entry(id.name.clone()).or_default();
                    current = Some(id.name);
                } else {
                    current = None;
                }
            }

            1 => {
                let Some(member) = current.as_ref() else {
                    continue;
                };
                let Some(id) = package_id(rest) else {
                    continue;
                };

                if rest.contains(&within) {
                    direct
                        .workspace
                        .entry(member.clone())
                        .or_default()
                        .insert(id.name);
                } else {
                    direct
                        .external
                        .entry(member.clone())
                        .or_default()
                        .insert(id);
                }
            }

            _ => {}
        }
    }
    direct
}

fn derived(
    full: &BTreeMap<PackageId, BTreeSet<String>>,
    headless: &BTreeMap<PackageId, BTreeSet<String>>,
    direct: &Direct,
) -> Unified {
    let mut extra_by_id: BTreeMap<&PackageId, BTreeSet<String>> = BTreeMap::new();

    for (id, headless_features) in headless {
        let Some(full_features) = full.get(id) else {
            continue;
        };
        let extra: BTreeSet<String> = full_features
            .difference(headless_features)
            .cloned()
            .collect();

        if !extra.is_empty() {
            extra_by_id.insert(id, extra);
        }
    }

    let mut matched: BTreeSet<&PackageId> = BTreeSet::new();
    let mut packages: BTreeSet<String> = BTreeSet::new();
    let mut features: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (member, deps) in &direct.external {
        for dep in deps {
            let Some((id, extra)) = extra_by_id.get_key_value(dep) else {
                continue;
            };

            matched.insert(*id);
            packages.insert(member.clone());
            features
                .entry(dep.name.clone())
                .or_default()
                .extend(extra.iter().cloned());
        }
    }

    let mut transitive_only: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (id, extra) in &extra_by_id {
        if !matched.contains(id) {
            transitive_only
                .entry(id.name.clone())
                .or_default()
                .extend(extra.iter().cloned());
        }
    }

    expand_dependents(&mut packages, &direct.workspace);

    Unified {
        packages,
        features,
        transitive_only,
    }
}

fn expand_dependents(
    packages: &mut BTreeSet<String>,
    workspace_edges: &BTreeMap<String, BTreeSet<String>>,
) {
    loop {
        let mut added = false;

        for (member, deps) in workspace_edges {
            if !packages.contains(member) && deps.iter().any(|dep| packages.contains(dep)) {
                packages.insert(member.clone());
                added = true;
            }
        }

        if !added {
            break;
        }
    }
}

fn workspace_marker(root: &Path) -> String {
    format!("({}", root.display())
}

fn strip_repeat(line: &str) -> &str {
    line.strip_suffix(REPEAT_MARK).unwrap_or(line)
}

fn package_id(left: &str) -> Option<PackageId> {
    let mut parts = left.split_whitespace();

    let name = parts.next()?.to_owned();
    let version = parts.next()?;
    let version = version.strip_prefix('v').unwrap_or(version).to_owned();

    Some(PackageId { name, version })
}
