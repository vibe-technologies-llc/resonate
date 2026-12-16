use std::{
    env,
    fs::{self, File, FileTimes},
    path::{Path, PathBuf},
    process,
    time::{Duration, SystemTime},
};

use super::{
    Kind, Sweeping, bytes_named,
    choice::{self, Rule, Why},
    folders::{self, Folder},
    outside::{self, Environment},
    shown, swept, under_the_floor,
    units::{self, Unit},
};
use crate::error::Error;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const KIB: u64 = 1024;

struct Fixture {
    root: PathBuf,
    now: SystemTime,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = env::temp_dir().join(format!("xtask-sweep-{}-{name}", process::id()));

        if root.exists() {
            fs::remove_dir_all(&root).expect("an earlier fixture is removed");
        }

        fs::create_dir_all(&root).expect("the fixture's folder is made");

        Self {
            root,
            now: SystemTime::now(),
        }
    }

    fn file(&self, relative: &str, bytes: u64, age: Duration) -> PathBuf {
        let path = self.root.join(relative);

        fs::create_dir_all(path.parent().expect("a file has a folder"))
            .expect("the file's folder is made");
        fs::write(&path, vec![0_u8; bytes as usize]).expect("the file is written");
        aged(&path, self.now - age);
        path
    }

    fn text(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);

        fs::create_dir_all(path.parent().expect("a file has a folder"))
            .expect("the file's folder is made");
        fs::write(&path, text).expect("the file is written");
    }

    fn checkout(&self, relative: &str) -> PathBuf {
        let checkout = self.root.join(relative);

        fs::create_dir_all(&checkout).expect("the checkout is made");
        checkout
    }

    fn environment(&self) -> Environment {
        Environment {
            target_dir: None,
            cargo_home: Some(self.root.join("cargo-home")),
            working_dir: self.root.clone(),
        }
    }

    fn cargo_target(&self, relative: &str) -> PathBuf {
        let target = self.root.join(relative);

        self.file(&format!("{relative}/CACHEDIR.TAG"), 0, Duration::ZERO);
        target
    }

    fn profile(&self, relative: &str) {
        self.file(&format!("{relative}/.cargo-lock"), 0, Duration::ZERO);
    }

    fn unit(
        &self,
        profile: &str,
        package: &str,
        hash: &str,
        made: &str,
        bytes: u64,
        age: Duration,
    ) {
        let unit = format!("{profile}/build/{package}/{hash}");

        for name in [
            made.to_owned(),
            format!("{made}.json"),
            format!("dep-{made}"),
            "invoked.timestamp".to_owned(),
        ] {
            self.file(&format!("{unit}/fingerprint/{name}"), 1, age);
        }

        self.file(&format!("{unit}/out/lib{package}-{hash}.rlib"), bytes, age);
    }

    fn at(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn aged(path: &Path, when: SystemTime) {
    File::options()
        .write(true)
        .open(path)
        .expect("the file opens")
        .set_times(FileTimes::new().set_accessed(when).set_modified(when))
        .expect("the file's times are set");
}

fn folder(path: PathBuf, kind: Kind) -> Folder {
    Folder { path, kind }
}

fn the_whole_rule() -> Sweeping {
    Sweeping::default()
}

fn the_budget_alone(kind: Kind, budget: u64) -> Sweeping {
    Sweeping {
        budget_only: true,
        budgets: vec![(kind, budget)],
        ..Sweeping::default()
    }
}

#[test]
fn what_no_build_touched_within_the_window_goes_but_the_newest_of_each_output_stays() {
    let fixture = Fixture::new("window");
    let target = fixture.cargo_target("target");

    fixture.profile("target/debug");
    fixture.unit("target/debug", "core", "a1", "lib-core", KIB, 10 * DAY);
    fixture.unit("target/debug", "core", "b2", "lib-core", KIB, DAY);
    fixture.unit("target/debug", "lonely", "c3", "lib-lonely", KIB, 30 * DAY);
    fixture.file(
        "target/debug/incremental/core-old/s-1/query.bin",
        KIB,
        10 * DAY,
    );
    fixture.file("target/debug/incremental/core-new/s-2/query.bin", KIB, DAY);

    let outcome = swept(
        &folder(target, Kind::Target),
        &the_whole_rule(),
        fixture.now,
    )
    .unwrap();

    assert!(!fixture.at("target/debug/build/core/a1").exists());
    assert!(fixture.at("target/debug/build/core/b2").exists());
    assert!(fixture.at("target/debug/build/lonely/c3").exists());
    assert!(!fixture.at("target/debug/incremental/core-old").exists());
    assert!(fixture.at("target/debug/incremental/core-new").exists());
    assert_eq!(
        outcome
            .chosen
            .as_ref()
            .map(|chosen| chosen.counted(Why::Untouched)),
        Some(2)
    );
}

#[test]
fn past_the_budget_the_oldest_go_first_until_the_folder_fits() {
    let fixture = Fixture::new("budget");
    let target = fixture.cargo_target("target");

    fixture.profile("target/debug");

    for (hash, days) in [("h1", 4), ("h2", 3), ("h3", 2), ("h4", 1)] {
        fixture.unit(
            "target/debug",
            "core",
            hash,
            "lib-core",
            100 * KIB,
            days * DAY,
        );
    }

    let whole = units::bytes_of(&folder(target.clone(), Kind::Target)).unwrap();
    let outcome = swept(
        &folder(target, Kind::Target),
        &the_budget_alone(Kind::Target, whole - 150 * KIB),
        fixture.now,
    )
    .unwrap();

    assert!(!fixture.at("target/debug/build/core/h1").exists());
    assert!(!fixture.at("target/debug/build/core/h2").exists());
    assert!(fixture.at("target/debug/build/core/h3").exists());
    assert!(fixture.at("target/debug/build/core/h4").exists());
    assert!(outcome.left() <= whole - 150 * KIB);
    assert_eq!(
        outcome
            .chosen
            .as_ref()
            .map(|chosen| chosen.counted(Why::PastTheBudget)),
        Some(2)
    );
}

#[test]
fn under_its_budget_a_folder_is_left_whole_whatever_its_age() {
    let fixture = Fixture::new("under");
    let target = fixture.cargo_target("target");

    fixture.profile("target/debug");
    fixture.unit("target/debug", "core", "a1", "lib-core", KIB, 90 * DAY);
    fixture.unit("target/debug", "core", "b2", "lib-core", KIB, DAY);

    let outcome = swept(
        &folder(target, Kind::Target),
        &the_budget_alone(Kind::Target, u64::MAX),
        fixture.now,
    )
    .unwrap();

    assert!(fixture.at("target/debug/build/core/a1").exists());
    assert_eq!(outcome.going(), 0);
}

#[test]
fn the_newest_output_of_each_target_and_profile_stays_whatever_the_budget() {
    let fixture = Fixture::new("newest");
    let target = fixture.cargo_target("android/.cargo-target");

    for profile in [
        "android/.cargo-target/debug",
        "android/.cargo-target/release",
        "android/.cargo-target/aarch64-linux-android/debug",
    ] {
        fixture.profile(profile);
        fixture.unit(profile, "mobile", "old", "lib-mobile", KIB, 3 * DAY);
        fixture.unit(profile, "mobile", "new", "lib-mobile", KIB, DAY);
    }

    fixture.unit(
        "android/.cargo-target/debug",
        "mobile",
        "tested",
        "test-lib-mobile",
        KIB,
        5 * DAY,
    );

    swept(
        &folder(target, Kind::AndroidTarget),
        &the_budget_alone(Kind::AndroidTarget, 0),
        fixture.now,
    )
    .unwrap();

    for profile in [
        "android/.cargo-target/debug",
        "android/.cargo-target/release",
        "android/.cargo-target/aarch64-linux-android/debug",
    ] {
        assert!(!fixture.at(&format!("{profile}/build/mobile/old")).exists());
        assert!(fixture.at(&format!("{profile}/build/mobile/new")).exists());
    }

    assert!(
        fixture
            .at("android/.cargo-target/debug/build/mobile/tested")
            .exists()
    );
}

#[test]
fn the_last_ipa_stays_whatever_the_budget() {
    let fixture = Fixture::new("ipas");

    fixture.file("ios/resonate-0.21.0-ios.ipa", 10 * KIB, 9 * DAY);
    fixture.file("ios/resonate-0.22.0-ios.ipa", 10 * KIB, 5 * DAY);
    fixture.file("ios/resonate-0.23.0-ios.ipa", 10 * KIB, DAY);
    fixture.file("ios/Package.swift", 10 * KIB, 90 * DAY);

    let ipas = folder(fixture.at("ios"), Kind::Ipas);
    let outcome = swept(&ipas, &the_budget_alone(Kind::Ipas, 0), fixture.now).unwrap();

    assert!(!fixture.at("ios/resonate-0.21.0-ios.ipa").exists());
    assert!(!fixture.at("ios/resonate-0.22.0-ios.ipa").exists());
    assert!(fixture.at("ios/resonate-0.23.0-ios.ipa").exists());
    assert!(fixture.at("ios/Package.swift").exists());
    assert_eq!(outcome.bytes, 30 * KIB);
}

#[test]
fn the_last_apk_stays_while_the_oldest_of_gradle_s_build_goes() {
    let fixture = Fixture::new("gradle");

    fixture.file("android/app/build.gradle.kts", 1, DAY);
    fixture.file(
        "android/app/build/outputs/apk/debug/app-debug.apk",
        50 * KIB,
        4 * DAY,
    );
    fixture.file(
        "android/app/build/intermediates/dex/debug/classes.dex",
        50 * KIB,
        3 * DAY,
    );
    fixture.file(
        "android/app/build/intermediates/merged_native_libs/debug/lib.so",
        50 * KIB,
        2 * DAY,
    );
    fixture.file(
        "android/app/.cxx/Debug/abc/arm64-v8a/build.ninja",
        KIB,
        20 * DAY,
    );

    let found = folders::folders_of(&fixture.root);
    let gradle = found
        .iter()
        .find(|folder| folder.kind == Kind::Gradle)
        .expect("the app's build folder is found");

    swept(gradle, &the_budget_alone(Kind::Gradle, 0), fixture.now).unwrap();

    assert!(
        fixture
            .at("android/app/build/outputs/apk/debug/app-debug.apk")
            .exists()
    );
    assert!(!fixture.at("android/app/build/intermediates/dex").exists());
    assert!(
        !fixture
            .at("android/app/build/intermediates/merged_native_libs")
            .exists()
    );
    assert!(found.iter().any(|folder| folder.kind == Kind::Cxx));
}

#[test]
fn a_folder_a_running_build_holds_is_passed_over() {
    let fixture = Fixture::new("held");
    let target = fixture.cargo_target("target");

    fixture.profile("target/debug");
    fixture.unit("target/debug", "core", "a1", "lib-core", KIB, 10 * DAY);
    fixture.unit("target/debug", "core", "b2", "lib-core", KIB, DAY);

    let build = File::options()
        .read(true)
        .write(true)
        .open(fixture.at("target/debug/.cargo-lock"))
        .unwrap();

    build
        .try_lock()
        .expect("the fixture's build takes its lock");

    let held = swept(
        &folder(target.clone(), Kind::Target),
        &the_whole_rule(),
        fixture.now,
    )
    .unwrap();

    assert!(held.chosen.is_none());
    assert!(fixture.at("target/debug/build/core/a1").exists());

    drop(build);

    let free = swept(
        &folder(target, Kind::Target),
        &the_whole_rule(),
        fixture.now,
    )
    .unwrap();

    assert!(free.chosen.is_some());
    assert!(!fixture.at("target/debug/build/core/a1").exists());
}

#[test]
fn a_dry_run_counts_what_would_go_and_removes_nothing() {
    let fixture = Fixture::new("dry");
    let target = fixture.cargo_target("target");

    fixture.profile("target/debug");
    fixture.unit("target/debug", "core", "a1", "lib-core", 64 * KIB, 10 * DAY);
    fixture.unit("target/debug", "core", "b2", "lib-core", KIB, DAY);

    let dry = Sweeping {
        dry_run: true,
        ..Sweeping::default()
    };
    let outcome = swept(&folder(target, Kind::Target), &dry, fixture.now).unwrap();

    assert!(fixture.at("target/debug/build/core/a1").exists());
    assert!(outcome.going() >= 64 * KIB);
}

#[test]
fn an_older_cargo_s_fingerprint_takes_its_artifacts_with_it() {
    let fixture = Fixture::new("old-layout");
    let target = fixture.cargo_target("target");
    let stale = "0123456789abcdef";
    let fresh = "fedcba9876543210";

    fixture.profile("target/debug");

    for (hash, age) in [(stale, 10 * DAY), (fresh, DAY)] {
        fixture.file(
            &format!("target/debug/.fingerprint/core-{hash}/lib-core"),
            1,
            age,
        );
        fixture.file(&format!("target/debug/deps/libcore-{hash}.rlib"), KIB, age);
        fixture.file(&format!("target/debug/deps/core-{hash}.d"), 1, age);
        fixture.file(
            &format!("target/debug/build/core-{hash}/out/made.rs"),
            1,
            age,
        );
    }

    swept(
        &folder(target, Kind::Target),
        &the_whole_rule(),
        fixture.now,
    )
    .unwrap();

    assert!(
        !fixture
            .at(&format!("target/debug/.fingerprint/core-{stale}"))
            .exists()
    );
    assert!(
        !fixture
            .at(&format!("target/debug/deps/libcore-{stale}.rlib"))
            .exists()
    );
    assert!(
        !fixture
            .at(&format!("target/debug/deps/core-{stale}.d"))
            .exists()
    );
    assert!(
        !fixture
            .at(&format!("target/debug/build/core-{stale}"))
            .exists()
    );
    assert!(
        fixture
            .at(&format!("target/debug/.fingerprint/core-{fresh}"))
            .exists()
    );
    assert!(
        fixture
            .at(&format!("target/debug/deps/libcore-{fresh}.rlib"))
            .exists()
    );
    assert!(
        fixture
            .at(&format!("target/debug/build/core-{fresh}"))
            .exists()
    );
}

#[test]
fn a_target_folder_within_another_is_neither_measured_nor_swept_with_it() {
    let fixture = Fixture::new("nested");
    let target = fixture.cargo_target("target");

    fixture.cargo_target("target/fuzzing");
    fixture.profile("target/debug");
    fixture.profile("target/fuzzing/debug");
    fixture.unit("target/debug", "core", "a1", "lib-core", KIB, DAY);
    fixture.unit(
        "target/fuzzing/debug",
        "core",
        "f1",
        "lib-core",
        64 * KIB,
        30 * DAY,
    );
    fixture.unit(
        "target/fuzzing/debug",
        "core",
        "f2",
        "lib-core",
        64 * KIB,
        DAY,
    );

    let outcome = swept(
        &folder(target, Kind::Target),
        &the_whole_rule(),
        fixture.now,
    )
    .unwrap();

    assert!(fixture.at("target/fuzzing/debug/build/core/f1").exists());
    assert!(outcome.bytes < 64 * KIB);
}

#[cfg(unix)]
#[test]
fn a_file_linked_beside_its_unit_is_counted_once_and_freed_by_neither() {
    let fixture = Fixture::new("links");
    let target = fixture.cargo_target("target");

    fixture.profile("target/debug");
    fixture.unit("target/debug", "core", "a1", "lib-core", 64 * KIB, DAY);
    fs::hard_link(
        fixture.at("target/debug/build/core/a1/out/libcore-a1.rlib"),
        fixture.at("target/debug/libcore.rlib"),
    )
    .unwrap();

    let whole = units::bytes_of(&folder(target.clone(), Kind::Target)).unwrap();
    let unit: Vec<Unit> = units::units_of(&folder(target, Kind::Target)).unwrap();

    assert!((64 * KIB..128 * KIB).contains(&whole));
    assert!(unit.iter().all(|unit| unit.bytes < 64 * KIB));
}

#[test]
fn the_budget_rule_stops_as_soon_as_the_folder_fits() {
    let now = SystemTime::now();
    let unit = |name: &str, days: u32, group: Option<&str>| Unit {
        paths: vec![PathBuf::from(name)],
        bytes: 10,
        used: now - DAY * days,
        group: group.map(str::to_owned),
    };
    let units = [
        unit("oldest", 9, None),
        unit("older", 8, Some("core")),
        unit("newest core", 1, Some("core")),
        unit("old", 7, None),
        unit("new", 2, None),
    ];

    let chosen = choice::chosen(
        &units,
        50,
        &Rule {
            now,
            untouched_for: None,
            budget: 25,
        },
    );

    assert_eq!(
        chosen.going,
        vec![
            (0, Why::PastTheBudget),
            (1, Why::PastTheBudget),
            (3, Why::PastTheBudget)
        ]
    );
}

#[test]
fn every_checkout_git_lists_is_read_but_a_bare_one() {
    let listed = "worktree /work/resonate\nHEAD abc\nbranch refs/heads/master\n\n\
                  worktree /work/resonate.git\nbare\n\n\
                  worktree /work/trees/sweep\nHEAD abc\nbranch refs/heads/sprint/sweep\n\n\
                  worktree /work/trees/gone\nHEAD abc\ndetached\nprunable gitdir file points to non-existent location\n";

    assert_eq!(
        folders::worktrees_listed(listed),
        vec![
            PathBuf::from("/work/resonate"),
            PathBuf::from("/work/trees/sweep"),
            PathBuf::from("/work/trees/gone"),
        ]
    );
}

#[test]
fn a_size_is_read_in_binary_units_and_shown_back() {
    assert_eq!(bytes_named("40G"), Some(40 << 30));
    assert_eq!(bytes_named("512M"), Some(512 << 20));
    assert_eq!(bytes_named("1.5GiB"), Some(3 << 29));
    assert_eq!(bytes_named("2t"), Some(2 << 40));
    assert_eq!(bytes_named("4096"), Some(4096));
    assert_eq!(bytes_named("lots"), None);
    assert_eq!(bytes_named("12Q"), None);
    assert_eq!(bytes_named(""), None);
    assert_eq!(shown(40 << 30), "40.0 GiB");
    assert_eq!(shown(1536), "1.5 KiB");
    assert_eq!(shown(12), "12 B");
}

#[test]
fn a_disk_with_less_free_than_the_floor_is_refused() {
    let fixture = Fixture::new("floor");

    let low = Sweeping {
        floor: u64::MAX,
        ..Sweeping::default()
    };
    let room = Sweeping {
        floor: 0,
        ..Sweeping::default()
    };

    assert!(matches!(
        under_the_floor(&fixture.root, &[], &low),
        Err(Error::UnderTheFloor {
            floor: u64::MAX,
            ..
        })
    ));
    assert!(under_the_floor(&fixture.root, &[], &room).is_ok());
}

#[test]
fn every_folder_kind_is_named_by_its_word() {
    for kind in Kind::ALL {
        assert_eq!(Kind::named(kind.word()), Some(kind));
    }

    assert_eq!(Kind::named("targets"), None);
}

#[test]
fn the_detached_fuzz_and_dsp_lab_targets_are_swept_by_their_triple_folders_and_profiles() {
    let fixture = Fixture::new("detached");
    let checkout = fixture.checkout("repo");

    fixture.cargo_target("repo/fuzz/target");
    fixture.cargo_target("repo/dsp-lab/target");
    fixture.profile("repo/fuzz/target/x86_64-unknown-linux-gnu/release");
    fixture.profile("repo/dsp-lab/target/release");
    fixture.unit(
        "repo/fuzz/target/x86_64-unknown-linux-gnu/release",
        "core",
        "a1",
        "lib-core",
        64 * KIB,
        30 * DAY,
    );
    fixture.unit(
        "repo/fuzz/target/x86_64-unknown-linux-gnu/release",
        "core",
        "b2",
        "lib-core",
        64 * KIB,
        DAY,
    );
    fixture.unit(
        "repo/dsp-lab/target/release",
        "soxr",
        "c3",
        "lib-soxr",
        64 * KIB,
        DAY,
    );

    let found = folders::folders_of(&checkout);
    let fuzz = found
        .iter()
        .find(|folder| folder.kind == Kind::FuzzTarget)
        .expect("the fuzz target is found");
    let lab = found
        .iter()
        .find(|folder| folder.kind == Kind::DspLabTarget)
        .expect("the dsp lab's target is found");

    let outcome = swept(fuzz, &the_whole_rule(), fixture.now).unwrap();

    swept(lab, &the_budget_alone(Kind::DspLabTarget, 0), fixture.now).unwrap();

    assert_eq!(
        outcome
            .chosen
            .expect("the fuzz target is swept")
            .going
            .len(),
        1
    );
    assert!(
        !fixture
            .at("repo/fuzz/target/x86_64-unknown-linux-gnu/release/build/core/a1")
            .exists()
    );
    assert!(
        fixture
            .at("repo/fuzz/target/x86_64-unknown-linux-gnu/release/build/core/b2")
            .exists()
    );
    assert!(
        fixture
            .at("repo/dsp-lab/target/release/build/soxr/c3")
            .exists()
    );
}

#[test]
fn a_target_directory_named_by_the_environment_is_swept_once_for_every_checkout() {
    let fixture = Fixture::new("outside-env");
    let one = fixture.checkout("one");
    let two = fixture.checkout("two");

    fixture.cargo_target("shared");
    fixture.profile("shared/debug");

    let environment = Environment {
        target_dir: Some(PathBuf::from("shared")),
        ..fixture.environment()
    };

    let found = outside::folders_of(&[one, two], &environment, &[]);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, Kind::OutsideTarget);
    assert_eq!(
        found[0].path,
        fs::canonicalize(fixture.at("shared")).unwrap()
    );
}

#[test]
fn the_environment_outranks_a_config_and_the_closest_config_outranks_the_cargo_home() {
    let fixture = Fixture::new("outside-precedence");
    let checkout = fixture.checkout("work/repo");

    fixture.text(
        "cargo-home/config.toml",
        "[build]\ntarget-dir = \"from-home\"\n",
    );
    fixture.text(
        "work/.cargo/config.toml",
        "[build]\ntarget-dir = \"from-parent\"\n",
    );

    let from_parent = outside::target_dir_of(&checkout, &fixture.environment());

    fixture.text(
        "work/repo/.cargo/config.toml",
        "[build]\ntarget-dir = \"from-repo\"\n",
    );

    let from_repo = outside::target_dir_of(&checkout, &fixture.environment());

    let from_environment = outside::target_dir_of(
        &checkout,
        &Environment {
            target_dir: Some(PathBuf::from("from-environment")),
            ..fixture.environment()
        },
    );

    assert_eq!(from_parent, Some(fixture.at("work/from-parent")));
    assert_eq!(from_repo, Some(fixture.at("work/repo/from-repo")));
    assert_eq!(from_environment, Some(fixture.at("from-environment")));
}

#[test]
fn the_cargo_home_names_a_target_relative_to_its_parent_and_a_template_is_filled_or_refused() {
    let fixture = Fixture::new("outside-home");
    let checkout = fixture.checkout("repo");

    fixture.text(
        "cargo-home/config.toml",
        "[build]\ntarget-dir = \"shared\"\n",
    );

    let relative = outside::target_dir_of(&checkout, &fixture.environment());

    fixture.text(
        "repo/.cargo/config.toml",
        "[build]\ntarget-dir = \"{workspace-root}/out\"\n",
    );

    let in_the_workspace = outside::target_dir_of(&checkout, &fixture.environment());

    fixture.text(
        "repo/.cargo/config.toml",
        "[build]\ntarget-dir = \"{workspace-path-hash}\"\n",
    );

    let unknown = outside::target_dir_of(&checkout, &fixture.environment());

    assert_eq!(relative, Some(fixture.at("shared")));
    assert_eq!(in_the_workspace, Some(checkout.join("out")));
    assert_eq!(unknown, None);
}

#[test]
fn a_config_is_read_for_the_build_sections_target_dir_alone() {
    let section = "[net]\ntarget-dir = \"no\"\n\n[build]\nrustflags = []\ntarget-dir = \"yes\" \n";
    let dotted = "build.target-dir = 'literal'\n";
    let other = "[build]\njobs = 4\n[[bin]]\ntarget-dir = \"no\"\n";
    let escaped = "[ build ]\ntarget-dir = \"a\\\\b\\\"c\"\n";
    let unclosed = "[build]\ntarget-dir = \"open\n";

    assert_eq!(outside::target_dir_in(section), Some("yes".to_owned()));
    assert_eq!(outside::target_dir_in(dotted), Some("literal".to_owned()));
    assert_eq!(outside::target_dir_in(other), None);
    assert_eq!(outside::target_dir_in(escaped), Some("a\\b\"c".to_owned()));
    assert_eq!(outside::target_dir_in(unclosed), None);
}

#[test]
fn a_folder_that_is_no_cargo_target_or_holds_a_checkout_or_is_already_swept_is_left_out() {
    let fixture = Fixture::new("outside-refused");
    let checkout = fixture.checkout("repo");

    fixture.file("plain/notes.txt", 1, Duration::ZERO);
    fixture.cargo_target("repo/target");
    fixture.cargo_target("tagged-above");
    fixture.file("tagged-above/repo2/readme", 1, Duration::ZERO);

    let environment = |target: &str| Environment {
        target_dir: Some(PathBuf::from(target)),
        ..fixture.environment()
    };
    let known = [folder(checkout.join("target"), Kind::Target)];

    let plain = outside::folders_of(std::slice::from_ref(&checkout), &environment("plain"), &[]);
    let missing = outside::folders_of(
        std::slice::from_ref(&checkout),
        &environment("missing"),
        &[],
    );
    let swept_already = outside::folders_of(
        std::slice::from_ref(&checkout),
        &environment("repo/target"),
        &known,
    );
    let above = outside::folders_of(
        &[fixture.at("tagged-above/repo2")],
        &environment("tagged-above"),
        &[],
    );
    let whole = outside::folders_of(&[checkout], &environment("."), &[]);

    assert!(plain.is_empty());
    assert!(missing.is_empty());
    assert!(swept_already.is_empty());
    assert!(above.is_empty());
    assert!(whole.is_empty());
}

#[test]
fn a_target_with_a_profile_lock_and_no_mark_is_still_a_cargo_target() {
    let fixture = Fixture::new("outside-lock");
    let checkout = fixture.checkout("repo");

    fixture.profile("unmarked/debug");

    let environment = Environment {
        target_dir: Some(PathBuf::from("unmarked")),
        ..fixture.environment()
    };

    let found = outside::folders_of(&[checkout], &environment, &[]);

    assert_eq!(found.len(), 1);
}

#[test]
fn an_outside_target_is_swept_like_a_checkouts_and_named_by_its_whole_path() {
    let fixture = Fixture::new("outside-swept");
    let target = fixture.cargo_target("shared");

    fixture.profile("shared/debug");
    fixture.unit("shared/debug", "core", "a1", "lib-core", 64 * KIB, 30 * DAY);
    fixture.unit("shared/debug", "core", "b2", "lib-core", 64 * KIB, DAY);

    let outside = folder(target.clone(), Kind::OutsideTarget);
    let outcome = swept(&outside, &the_whole_rule(), fixture.now).unwrap();

    assert_eq!(outcome.chosen.expect("the folder is swept").going.len(), 1);
    assert!(!fixture.at("shared/debug/build/core/a1").exists());
    assert_eq!(
        outside.named_within(&fixture.at("repo")),
        target.display().to_string()
    );
}
