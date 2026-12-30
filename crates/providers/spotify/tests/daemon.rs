#![cfg(unix)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use resonate_providers::Error;
use resonate_spotify::soloist::{
    Command as Order, Launch, Quality, Running, Soloist, SoloistKey, Timings, device_name,
    running_in, stop_soloist,
};

use crate::support::{fake_ws::Fake, soloist::FakeSoloist};

const KEY: &str = "feedface-not-a-real-key";
const PLAYBACK_STATE: &str = include_str!("fixtures/soloist/playback_state.json");
const TRACK_CHANGED: &str = r#"{"type":"track_changed","item":{"uri":"spotify:track:4uLU6hMCjMI75M1A2tKUQC","entity_type":"track","decorations":{"identity":{"name":"Another One"}}}}"#;
const LOGGED_OUT: &str = r#"{"type":"auth_state","logged_in":false,"is_active":false}"#;
const LOGGED_IN: &str = r#"{"type":"auth_state","logged_in":true,"is_active":false}"#;
const WITHIN: Duration = Duration::from_secs(8);

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("resonate-daemon-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);

    fs::create_dir_all(&folder).expect("a scratch folder");
    folder
}

fn quick() -> Timings {
    Timings {
        ended_within: Duration::from_millis(300),
        port_written_within: Duration::from_secs(4),
        restarted_after: Duration::from_millis(40),
        ..Timings::default()
    }
}

fn launch(fake: &FakeSoloist, data: &Path) -> Launch {
    Launch {
        program: fake.program.clone(),
        key: SoloistKey::new(KEY),
        device: "Resonate Test".to_owned(),
        data: data.to_owned(),
        cache: data.join("cache"),
        output: None,
        quality: Quality::Lossless,
        normalise: true,
    }
}

fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let began = Instant::now();

    while !holds() {
        assert!(began.elapsed() < WITHIN, "waited too long for {what}");

        thread::sleep(Duration::from_millis(10));
    }
}

fn until_running(soloist: &Soloist, wanted: Running) {
    let mut seen = 0;
    let began = Instant::now();

    while soloist.running() != wanted {
        assert!(
            began.elapsed() < WITHIN,
            "waited too long for {wanted:?}, found {:?}",
            soloist.running()
        );

        seen = soloist.changed_since(seen, Duration::from_millis(50));
    }
}

fn pid_in(data: &Path) -> u32 {
    fs::read_to_string(data.join("resonate.pid"))
        .expect("a pidfile")
        .split_whitespace()
        .next()
        .and_then(|pid| pid.parse().ok())
        .expect("a pid")
}

fn alive(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit(')')
            .next()
            .is_some_and(|rest| !rest.trim_start().starts_with('Z'))
    })
}

fn setup(name: &str) -> (PathBuf, PathBuf) {
    let folder = scratch(name);
    let data = folder.join("data");

    fs::create_dir_all(&data).expect("a data folder");
    (folder, data)
}

#[test]
fn a_soloist_waits_to_be_paired_then_is_ready_and_mirrors_what_plays() {
    let (folder, data) = setup("paired");
    let server = Fake::open();

    let fake = FakeSoloist::lingering(&folder, &data).writing_its_port(server.addr().port(), 50);

    let soloist = Soloist::started_with(launch(&fake, &data), quick()).expect("started");

    until_running(&soloist, Running::Pairing);

    let early = soloist.send(Order::Pause);

    assert!(matches!(early, Err(Error::NotPaired { .. })), "{early:?}");

    let frames = server.frames_after(2);

    assert_eq!(
        frames[..2],
        [
            r#"{"type":"command","command":"get_auth_state"}"#,
            r#"{"type":"command","command":"get_state"}"#,
        ]
    );

    server.say(LOGGED_OUT);
    server.say(LOGGED_IN);
    until_running(&soloist, Running::Ready);

    server.say(PLAYBACK_STATE);
    until("the mirror to show the song", || {
        soloist
            .mirror()
            .item
            .is_some_and(|item| item.name.as_deref() == Some("Never Gonna Give You Up"))
    });

    assert_eq!(soloist.mirror().volume, 64);

    soloist.send(Order::Pause).expect("sent while ready");

    assert!(
        server
            .frames_after(4)
            .iter()
            .any(|frame| frame == r#"{"type":"command","command":"pause"}"#)
    );

    soloist.stopped();

    assert_eq!(soloist.running(), Running::Stopped);
}

#[test]
fn a_track_or_a_status_is_followed_by_asking_for_the_state_and_a_track_for_the_queue() {
    let (folder, data) = setup("resync");
    let server = Fake::open();

    let fake = FakeSoloist::lingering(&folder, &data).writing_its_port(server.addr().port(), 20);

    let soloist = Soloist::started_with(launch(&fake, &data), quick()).expect("started");

    until_running(&soloist, Running::Pairing);
    server.say(LOGGED_IN);
    until_running(&soloist, Running::Ready);

    let before = server.frames_after(3).len();

    server.say(r#"{"type":"playback_changed","status":"playing"}"#);

    let after_status = server.frames_after(before + 1);

    assert_eq!(
        after_status.last().map(String::as_str),
        Some(r#"{"type":"command","command":"get_state"}"#)
    );

    let before = after_status.len();

    server.say(TRACK_CHANGED);

    let after_track = server.frames_after(before + 2);

    assert_eq!(
        after_track[before..before + 2],
        [
            r#"{"type":"command","command":"get_state"}"#,
            r#"{"type":"command","command":"get_queue","limit":10}"#,
        ]
    );
}

#[test]
fn an_expired_build_is_not_restarted_and_says_so() {
    let (folder, data) = setup("expired");

    let fake = FakeSoloist::lingering(&folder, &data).exiting(10);

    let soloist = Soloist::started_with(launch(&fake, &data), quick()).expect("started");

    until_running(&soloist, Running::Expired);
    thread::sleep(Duration::from_millis(300));

    assert_eq!(soloist.running(), Running::Expired);
    assert_eq!(fake.starts(), 1);
    assert!(matches!(
        soloist.send(Order::Pause),
        Err(Error::NotPaired { .. })
    ));
}

#[cfg(unix)]
#[test]
fn the_folders_soloist_keeps_its_session_in_are_the_listeners_alone() {
    use std::os::unix::fs::PermissionsExt as _;

    let (folder, data) = setup("private");
    let fresh = data.join("fresh");

    let fake = FakeSoloist::lingering(&folder, &fresh);
    let soloist = Soloist::started_with(launch(&fake, &fresh), quick()).expect("started");

    until("the folder to be made", || fresh.is_dir());

    let mode = std::fs::metadata(&fresh)
        .expect("a folder")
        .permissions()
        .mode();

    assert_eq!(mode & 0o077, 0);

    drop(soloist);
}

#[test]
fn a_soloist_that_keeps_failing_is_given_up_after_three_restarts() {
    let (folder, data) = setup("failing");

    let fake = FakeSoloist::lingering(&folder, &data).exiting(1);

    let soloist = Soloist::started_with(launch(&fake, &data), quick()).expect("started");

    until_running(&soloist, Running::Failed);
    thread::sleep(Duration::from_millis(300));

    assert_eq!(soloist.running(), Running::Failed);
    assert_eq!(fake.starts(), 4);
}

#[test]
fn a_soloist_left_by_a_run_that_was_killed_is_ended_before_a_new_one_starts() {
    let (folder, data) = setup("swept");
    let server = Fake::open();

    let fake = FakeSoloist::lingering(&folder, &data).writing_its_port(server.addr().port(), 20);

    let mut left: Child = Command::new(&fake.program).spawn().expect("a left soloist");

    until("the left soloist to start", || fake.starts() == 1);

    fs::write(
        data.join("resonate.pid"),
        format!("{} {}", left.id(), fake.program.display()),
    )
    .expect("a pidfile");

    let soloist = Soloist::started_with(launch(&fake, &data), quick()).expect("started");

    until_running(&soloist, Running::Pairing);

    assert!(left.try_wait().expect("a status").is_some());
    assert_eq!(fake.starts(), 2);
    assert_ne!(pid_in(&data), left.id());
    assert!(alive(pid_in(&data)));
}

#[test]
fn a_pidfile_naming_another_program_is_left_alone() {
    let (folder, data) = setup("other");
    let server = Fake::open();

    let fake = FakeSoloist::lingering(&folder, &data).writing_its_port(server.addr().port(), 20);

    let mut other = Command::new("sleep")
        .arg("30")
        .spawn()
        .expect("another program");

    fs::write(
        data.join("resonate.pid"),
        format!("{} {}", other.id(), fake.program.display()),
    )
    .expect("a pidfile");

    let soloist = Soloist::started_with(launch(&fake, &data), quick()).expect("started");

    until_running(&soloist, Running::Pairing);

    assert!(other.try_wait().expect("a status").is_none());
    assert_eq!(fake.starts(), 1);

    other.kill().expect("another program ended");
    other.wait().expect("another program reaped");
}

#[test]
fn changing_the_quality_restarts_soloist_with_the_prefs_written_first() {
    let (folder, data) = setup("quality");
    let server = Fake::open();

    let fake = FakeSoloist::lingering(&folder, &data)
        .writing_its_port(server.addr().port(), 20)
        .ignoring_term();

    let first = launch(&fake, &data);
    let soloist = Soloist::started_with(first.clone(), quick()).expect("started");

    until_running(&soloist, Running::Pairing);

    let before = pid_in(&data);

    soloist.relaunched(first.clone());
    thread::sleep(Duration::from_millis(300));

    assert_eq!(fake.starts(), 1);

    soloist.relaunched(Launch {
        quality: Quality::High,
        ..first
    });
    until("the second start", || fake.prefs_seen().len() == 2);

    let seen = fake.prefs_seen();

    assert!(
        seen[0].contains("audio.play_bitrate_enumeration=5"),
        "{seen:?}"
    );
    assert!(
        seen[1].contains("audio.play_bitrate_enumeration=3"),
        "{seen:?}"
    );
    assert!(!seen[1].contains("=5"), "{seen:?}");

    until("the first to be gone", || !alive(before));
}

#[test]
fn the_arguments_are_given_in_the_documented_order_and_name_the_pipewire_node_only_where_one_is_chosen()
 {
    let (folder, data) = setup("arguments");

    let fake = FakeSoloist::lingering(&folder, &data);
    let plain = launch(&fake, &data);

    let soloist = Soloist::started_with(plain.clone(), quick()).expect("started");

    until("the first start", || fake.arguments().len() == 1);

    soloist.relaunched(Launch {
        output: Some("alsa_output.pci".to_owned()),
        ..plain
    });
    until("the second start", || fake.arguments().len() == 2);

    let runs = fake.arguments();
    let cache = data.join("cache").display().to_string();
    let data_dir = data.display().to_string();

    assert_eq!(
        runs[0],
        [
            "--device-name",
            "Resonate Test",
            "--api-key",
            KEY,
            "--ws",
            "127.0.0.1:0",
            "--cache-size",
            "512",
            "--data-dir",
            &data_dir,
            "--cache-dir",
            &cache,
            "--verbose",
        ]
    );
    assert_eq!(
        runs[1],
        [
            "--device-name",
            "Resonate Test",
            "--api-key",
            KEY,
            "--ws",
            "127.0.0.1:0",
            "--cache-size",
            "512",
            "--data-dir",
            &data_dir,
            "--cache-dir",
            &cache,
            "--pipewire-device",
            "alsa_output.pci",
            "--verbose",
        ]
    );
}

#[test]
fn stop_soloist_ends_every_running_one() {
    let (folder, data) = setup("stopping");
    let (other_folder, other_data) = setup("stopping-other");

    let fake = FakeSoloist::lingering(&folder, &data);
    let other = FakeSoloist::lingering(&other_folder, &other_data);

    let first = Soloist::started_with(launch(&fake, &data), quick()).expect("started");
    let second = Soloist::started_with(launch(&other, &other_data), quick()).expect("started");

    until("both to start", || {
        data.join("resonate.pid").exists() && other_data.join("resonate.pid").exists()
    });

    let pids = [pid_in(&data), pid_in(&other_data)];

    assert!(pids.iter().all(|pid| alive(*pid)));

    stop_soloist();

    until("both to be gone", || pids.iter().all(|pid| !alive(*pid)));
    until_running(&first, Running::Stopped);
    until_running(&second, Running::Stopped);
}

#[test]
fn a_device_with_no_name_chosen_keeps_one_name_across_runs() {
    let (_, data) = setup("device");

    let first = device_name(&data, "");
    let again = device_name(&data, "   ");

    assert_eq!(first, again);
    assert!(first.starts_with("Resonate ("), "{first}");
    assert!(first.ends_with(')'));

    let hex = &first["Resonate (".len()..first.len() - 1];

    assert_eq!(hex.len(), 6);
    assert!(hex.bytes().all(|byte| byte.is_ascii_hexdigit()));

    assert_eq!(device_name(&data, "Living room"), "Living room");
    assert_eq!(device_name(&data, ""), first);
}

#[test]
fn a_pager_or_editor_opened_on_the_program_is_never_swept() {
    for (index, shape) in ["tail", "shell-c", "shell-more"].into_iter().enumerate() {
        let (folder, data) = setup(&format!("pager-{index}"));
        let server = Fake::open();

        let fake =
            FakeSoloist::lingering(&folder, &data).writing_its_port(server.addr().port(), 20);
        let program = fake.program.display().to_string();

        let mut naming = match shape {
            "tail" => {
                let mut tail = Command::new("tail");

                tail.args(["-f", &program]);
                tail
            }

            "shell-c" => {
                let mut shell = Command::new("sh");

                shell.args(["-c", "sleep 30", &program]);
                shell
            }

            _ => {
                let mut shell = Command::new("sh");

                shell.args(["-c", "sleep 30; :", "--", &program]);
                shell
            }
        };

        let mut other = naming
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("a process naming the program");

        fs::write(
            data.join("resonate.pid"),
            format!("{} {program}", other.id()),
        )
        .expect("a pidfile");

        let soloist = Soloist::started_with(launch(&fake, &data), quick()).expect("started");

        until_running(&soloist, Running::Pairing);

        assert!(other.try_wait().expect("a status").is_none(), "{shape}");

        soloist.stopped();
        other.kill().expect("ended");
        other.wait().expect("reaped");
    }
}

#[test]
fn a_pidfile_cut_short_is_ignored_and_left_in_place_of_nothing() {
    let (folder, data) = setup("cut");
    let server = Fake::open();

    let fake = FakeSoloist::lingering(&folder, &data).writing_its_port(server.addr().port(), 20);

    let mut other = Command::new("sleep")
        .arg("30")
        .spawn()
        .expect("another program");

    fs::write(data.join("resonate.pid"), other.id().to_string()).expect("a cut pidfile");

    let soloist = Soloist::started_with(launch(&fake, &data), quick()).expect("started");

    until_running(&soloist, Running::Pairing);

    assert!(other.try_wait().expect("a status").is_none());
    assert!(!data.join("resonate.pid.staged").exists());

    other.kill().expect("ended");
    other.wait().expect("reaped");
}

#[test]
fn a_running_soloist_is_read_from_the_pidfile_without_being_touched() {
    let (folder, data) = setup("read");
    let server = Fake::open();

    let fake = FakeSoloist::lingering(&folder, &data).writing_its_port(server.addr().port(), 20);

    assert!(!running_in(&data, &fake.program));

    let mut left: Child = Command::new(&fake.program).spawn().expect("a left soloist");

    until("the left soloist to start", || fake.starts() == 1);

    fs::write(
        data.join("resonate.pid"),
        format!("{} {}", left.id(), fake.program.display()),
    )
    .expect("a pidfile");

    assert!(running_in(&data, &fake.program));
    assert!(!running_in(&data, Path::new("/bin/sleep")));
    assert!(left.try_wait().expect("a status").is_none());
    assert!(data.join("resonate.pid").exists());

    left.kill().expect("ended");
    left.wait().expect("reaped");

    assert!(!running_in(&data, &fake.program));
}
