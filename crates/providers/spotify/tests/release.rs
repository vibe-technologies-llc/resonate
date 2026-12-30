use std::{fs, path::PathBuf, time::Duration};

use resonate_core::CivilDate;
use resonate_fetch::{Trusted, configured, downloading_agent};
use resonate_providers::Error;
#[cfg(unix)]
use resonate_spotify::soloist::build_of;
use resonate_spotify::soloist::{Build, PROGRAM_BYTES_AT_MOST, Target, fetched};

use crate::support::soloist::{Cdn, VERSION_LINE, archive_holding};
#[cfg(unix)]
use crate::support::soloist::{script_exiting, script_printing};

const TARGET: Target = Target::LinuxX86_64;

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("resonate-release-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);

    fs::create_dir_all(&folder).expect("a scratch folder");
    folder
}

fn agent() -> ureq::Agent {
    let config = configured(Duration::from_secs(5), Trusted::BuiltInRoots).https_only(false);
    downloading_agent(config, Duration::from_secs(5))
}

fn date(year: i64, month: i64, day: i64) -> CivilDate {
    CivilDate { year, month, day }
}

#[test]
fn a_version_line_names_its_build_date_and_the_build_lapses_ninety_days_later() {
    let build = Build::read(VERSION_LINE).expect("a build read");

    assert_eq!(&*build.version, "1.3.7.296");
    assert_eq!(build.built, date(2026, 8, 17));
    assert_eq!(build.expires(), date(2026, 11, 15));
    assert_eq!(Build::read("soloist 1.3.7.296"), None);
    assert_eq!(Build::read("soloist 1.3.7.296 build 17 (20261340)"), None);
}

#[test]
fn a_build_within_a_week_of_lapsing_is_fetched_again() {
    let build = Build::read(VERSION_LINE).expect("a build read");

    assert!(build.fetch_again(date(2026, 11, 8)));
    assert!(!build.fetch_again(date(2026, 11, 7)));
}

#[test]
fn each_machine_has_its_archive_and_program() {
    assert_eq!(TARGET.archive(), "soloist_release_x86_64.tar.gz");
    assert_eq!(TARGET.program(), "soloist");
    assert_eq!(
        Target::WindowsX86_64.archive(),
        "soloist_release_windows_x86_64.zip"
    );
    assert_eq!(Target::WindowsX86_64.program(), "soloist.exe");
}

#[cfg(unix)]
#[test]
fn the_archive_for_this_machine_is_fetched_and_only_its_program_kept_executable() {
    use std::os::unix::fs::PermissionsExt;

    let body = archive_holding(&[
        ("soloist_release/README", b"read me"),
        ("soloist_release/soloist", &script_printing(VERSION_LINE)),
    ]);
    let cdn = Cdn::serving(TARGET.archive(), body);
    let into = scratch("fetched");

    let program = fetched(&agent(), &cdn.url, TARGET, &into).expect("a program fetched");

    assert_eq!(program, into.join("soloist"));
    assert_eq!(
        fs::metadata(&program)
            .expect("a program")
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert_eq!(
        build_of(&program).expect("a build").built,
        date(2026, 8, 17)
    );

    let mut left: Vec<String> = fs::read_dir(&into)
        .expect("a folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();

    left.sort();

    assert_eq!(left, ["soloist"]);
}

#[test]
fn an_archive_entry_climbing_out_of_the_folder_or_past_the_size_bound_is_refused() {
    let climbing = archive_holding(&[("../soloist", b"x")]);
    let cdn = Cdn::serving(TARGET.archive(), climbing);
    let into = scratch("climbing");

    assert!(matches!(
        fetched(&agent(), &cdn.url, TARGET, &into),
        Err(Error::Unreadable { .. })
    ));
    assert!(!into.join("soloist").exists());

    let empty = archive_holding(&[("soloist_release/README", b"read me")]);
    let cdn = Cdn::serving(TARGET.archive(), empty);
    let into = scratch("without");

    assert!(matches!(
        fetched(&agent(), &cdn.url, TARGET, &into),
        Err(Error::Unreadable { .. })
    ));

    let oversized = vec![0_u8; usize::try_from(PROGRAM_BYTES_AT_MOST).unwrap_or(0) + 1];
    let cdn = Cdn::serving(
        TARGET.archive(),
        archive_holding(&[("soloist", &oversized)]),
    );
    let into = scratch("oversized");

    assert!(matches!(
        fetched(&agent(), &cdn.url, TARGET, &into),
        Err(Error::Unreadable { .. })
    ));
    assert!(!into.join("soloist").exists());
}

#[test]
fn an_archive_the_cdn_does_not_hold_is_refused_with_its_status() {
    let cdn = Cdn::serving("another.tar.gz", Vec::new());
    let into = scratch("missing");

    assert!(matches!(
        fetched(&agent(), &cdn.url, TARGET, &into),
        Err(Error::Refused { status: 404, .. })
    ));
}

#[cfg(unix)]
#[test]
fn a_program_that_exits_ten_on_its_version_is_an_expired_build() {
    let into = scratch("expired");
    let program = crate::support::soloist::written_script(&into, &script_exiting(10));

    assert!(matches!(build_of(&program), Err(Error::ToolExpired { .. })));

    let failing = crate::support::soloist::written_script(&scratch("failing"), &script_exiting(3));

    assert!(matches!(
        build_of(&failing),
        Err(Error::ToolFailed { code: Some(3), .. })
    ));
    assert!(matches!(
        build_of(&into.join("missing")),
        Err(Error::ToolNotRun { .. })
    ));
}

#[cfg(windows)]
#[test]
fn a_zip_holding_soloist_exe_is_unpacked() {
    use std::io::{Cursor, Write};

    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    writer
        .start_file("soloist_release/soloist.exe", stored)
        .expect("an entry started");
    writer.write_all(b"MZ").expect("an entry written");

    let body = writer.finish().expect("a zip finished").into_inner();
    let cdn = Cdn::serving(Target::WindowsX86_64.archive(), body);
    let into = scratch("zipped");

    let program =
        fetched(&agent(), &cdn.url, Target::WindowsX86_64, &into).expect("a program fetched");

    assert_eq!(program, into.join("soloist.exe"));
    assert_eq!(fs::read(&program).expect("a program"), b"MZ");
}

#[test]
fn a_partial_left_by_an_earlier_fetch_is_never_spliced_onto_a_new_archive() {
    let body = archive_holding(&[("soloist_release/soloist", b"#!/bin/sh\n")]);
    let cdn = Cdn::serving(TARGET.archive(), body);
    let into = scratch("stale");

    fs::write(
        into.join(format!("{}.partial", TARGET.archive())),
        b"left by a build long gone",
    )
    .expect("a partial seeded");

    let program = fetched(&agent(), &cdn.url, TARGET, &into).expect("a program fetched");

    assert_eq!(fs::read(&program).expect("a program"), b"#!/bin/sh\n");
    assert!(!into.join(format!("{}.partial", TARGET.archive())).exists());
}

#[cfg(unix)]
#[test]
fn a_second_fetch_while_one_holds_the_archive_is_refused_and_touches_nothing() {
    use std::io::Write;

    let body = archive_holding(&[("soloist_release/soloist", b"#!/bin/sh\n")]);
    let cdn = Cdn::serving(TARGET.archive(), body);
    let into = scratch("busy");
    let partial = into.join(format!("{}.partial", TARGET.archive()));

    let held = resonate_core::writer::Held::taken_over(&partial).expect("a partial held");

    let mut file = held.file();

    file.write_all(b"halfway").expect("a partial written");

    assert!(matches!(
        fetched(&agent(), &cdn.url, TARGET, &into),
        Err(Error::Busy { .. })
    ));
    assert_eq!(fs::read(&partial).expect("a partial"), b"halfway");
    assert!(!into.join("soloist").exists());
}
