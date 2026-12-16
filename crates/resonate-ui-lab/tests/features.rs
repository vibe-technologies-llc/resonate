use std::{
    collections::{BTreeMap, BTreeSet},
    process::Command,
};

fn cargo_tree(package: &str, extra_args: &[&str]) -> String {
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "tree",
            "--locked",
            "--color",
            "never",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p}\t{f}",
            "--package",
            package,
        ])
        .args(extra_args)
        .output()
        .expect("run cargo tree");

    assert!(
        output.status.success(),
        "cargo tree for {package} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("cargo tree output is UTF-8")
}

fn feature_sets(tree: &str) -> BTreeMap<&str, BTreeSet<&str>> {
    let mut packages = BTreeMap::<_, BTreeSet<_>>::new();

    for line in tree
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('['))
    {
        let line = line.strip_suffix(" (*)").unwrap_or(line);
        let (package, features) = line
            .split_once('\t')
            .expect("cargo tree package and features");

        packages.entry(package).or_default().insert(features);
    }
    packages
}

fn expected_difference(package: &str, binary: &BTreeSet<&str>, lab: &BTreeSet<&str>) -> bool {
    match package.split_whitespace().next() {
        Some("resonate-ui") => binary.iter().copied().eq([""]) && lab.iter().copied().eq(["lab"]),

        Some("toml_edit") => {
            binary.iter().copied().eq(["display,parse", "parse"])
                && lab.iter().copied().eq(["parse"])
        }

        _ => false,
    }
}

#[test]
fn shared_dependencies_use_the_same_feature_sets() {
    let binary = cargo_tree("resonate", &[]);
    let lab = cargo_tree("resonate-ui-lab", &["--features", "window"]);
    let binary = feature_sets(&binary);
    let lab = feature_sets(&lab);
    let differences: Vec<_> = binary
        .iter()
        .filter_map(|(&package, binary)| {
            let lab = lab.get(package)?;
            (binary != lab && !expected_difference(package, binary, lab))
                .then(|| format!("{package}: resonate {binary:?}, resonate-ui-lab {lab:?}"))
        })
        .collect();

    assert!(
        differences.is_empty(),
        "shared dependencies resolve different features:\n{}",
        differences.join("\n")
    );
}
