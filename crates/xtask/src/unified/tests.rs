use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use super::{PackageId, derived, direct_listed, features_listed, resolved};
use crate::plan::{Host, WINDOW};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn id(name: &str, version: &str) -> PackageId {
    PackageId {
        name: name.to_owned(),
        version: version.to_owned(),
    }
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root")
}

#[test]
fn tree_features_skip_workspace_members_and_strip_repeat_marks() {
    let root = Path::new("/work/resonate");
    let listed = "\
resonate-codec v0.23.0 (/work/resonate/crates/resonate-codec)\t
image v0.25.10\tbmp,dds,png (*)
image v0.25.10\tbmp,jpeg
syn v2.0.119 (proc-macro)\tderive,visit
zbus v5.12.0\t (*)
";

    let found = features_listed(listed, root);

    assert_eq!(
        found,
        BTreeMap::from([
            (id("image", "0.25.10"), set(&["bmp", "dds", "jpeg", "png"])),
            (id("syn", "2.0.119"), set(&["derive", "visit"])),
            (id("zbus", "5.12.0"), BTreeSet::new()),
        ])
    );
}

#[test]
fn direct_dependencies_separate_external_and_workspace_edges() {
    let root = Path::new("/work/resonate");
    let listed = "\
0resonate-codec v0.23.0 (/work/resonate/crates/resonate-codec)
1image v0.25.10
1resonate-core v0.23.0 (/work/resonate/crates/resonate-core)
0resonate-engine v0.23.0 (/work/resonate/crates/resonate-engine)
1resonate-codec v0.23.0 (/work/resonate/crates/resonate-codec) (*)
0xtask v0.23.0 (/work/resonate/crates/xtask)
1thiserror v2.0.21
";

    let direct = direct_listed(listed, root);

    assert_eq!(
        direct.external.get("resonate-codec"),
        Some(&BTreeSet::from([id("image", "0.25.10")]))
    );
    assert_eq!(
        direct.workspace.get("resonate-codec"),
        Some(&set(&["resonate-core"]))
    );
    assert_eq!(
        direct.workspace.get("resonate-engine"),
        Some(&set(&["resonate-codec"]))
    );
    assert_eq!(
        direct.external.get("xtask"),
        Some(&BTreeSet::from([id("thiserror", "2.0.21")]))
    );
}

#[test]
fn unified_features_match_by_version_separate_transitive_deps_and_expand_workspace_dependents() {
    let root = Path::new("/work/resonate");
    let full = features_listed(
        "\
image v0.25.10\tbmp,dds,exr,png
zbus v5.12.0\tasync-io,tracing
zbus v6.6.0\tasync-io
hashbrown v0.16.1\tdefault,raw-entry
thiserror v2.0.21\tstd
",
        root,
    );
    let headless = features_listed(
        "\
image v0.25.10\tbmp,png
zbus v6.6.0\tasync-io
hashbrown v0.16.1\t
thiserror v2.0.21\tstd
",
        root,
    );
    let direct = direct_listed(
        "\
0resonate-codec v0.23.0 (/work/resonate/crates/resonate-codec)
1image v0.25.10
0resonate-engine v0.23.0 (/work/resonate/crates/resonate-engine)
1resonate-codec v0.23.0 (/work/resonate/crates/resonate-codec)
0resonate-mpris v0.23.0 (/work/resonate/crates/resonate-mpris)
1zbus v6.6.0
0xtask v0.23.0 (/work/resonate/crates/xtask)
1thiserror v2.0.21
",
        root,
    );

    let unified = derived(&full, &headless, &direct);

    assert_eq!(
        unified.features,
        BTreeMap::from([("image".to_owned(), set(&["dds", "exr"]))])
    );
    assert_eq!(
        unified.transitive_only,
        BTreeMap::from([("hashbrown".to_owned(), set(&["default", "raw-entry"]))])
    );
    assert_eq!(
        unified.packages,
        set(&["resonate-codec", "resonate-engine"])
    );
    assert_eq!(unified.feature_count(), 2);
}

#[test]
fn the_workspace_derives_the_features_gpui_unifies_in_without_naming_the_window() {
    let unified = resolved(&workspace(), false, Host::here()).expect("cargo tree resolves");

    assert!(!unified.packages.contains(WINDOW));
    assert!(
        unified
            .features
            .get("image")
            .is_some_and(|features| features.contains("dds") && features.contains("exr")),
        "{:?}",
        unified.features
    );
    assert!(
        unified
            .features
            .get("roxmltree")
            .is_some_and(|features| features.contains("positions")),
        "{:?}",
        unified.features
    );
    assert!(unified.packages.contains("resonate-codec"));
    assert!(unified.packages.contains("resonate-lyrics"));
}
