use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const PIDFILE: &str = "resonate.pid";
const STAGED_PIDFILE: &str = "resonate.pid.staged";
const LOOKED_AT_EVERY: Duration = Duration::from_millis(10);

pub(super) fn pidfile_in(data: &Path) -> PathBuf {
    data.join(PIDFILE)
}

pub(super) fn written(data: &Path, pid: u32, program: &Path) {
    let text = format!("{pid} {}", program.display());

    let staged = data.join(STAGED_PIDFILE);
    let outcome = fs::write(&staged, text).and_then(|()| fs::rename(&staged, pidfile_in(data)));

    if let Err(error) = outcome {
        let _ = fs::remove_file(&staged);
        tracing::debug!(%error, "the soloist's pidfile could not be written");
    }
}

pub(super) fn forgotten(data: &Path) {
    let _ = fs::remove_file(pidfile_in(data));
}

fn pid_left_in(data: &Path) -> Option<u32> {
    let text = fs::read_to_string(pidfile_in(data)).ok()?;

    let (pid, program) = text.split_once(' ')?;

    if program.trim().is_empty() {
        return None;
    }
    pid.parse().ok().filter(|pid| *pid != 0)
}

pub fn running_in(data: &Path, program: &Path) -> bool {
    pid_left_in(data).is_some_and(|pid| lives(pid) && is_the_program(pid, program))
}

pub(super) fn ended(data: &Path, program: &Path, within: Duration) {
    let Some(pid) = pid_left_in(data) else {
        return;
    };

    if lives(pid) && is_the_program(pid, program) {
        tracing::debug!(pid, "a soloist left by an earlier run is ended");
        asked_to_end(pid);

        let began = Instant::now();

        while lives(pid) && began.elapsed() < within {
            thread::sleep(LOOKED_AT_EVERY);
        }
        if lives(pid) {
            killed(pid);
        }
    }

    forgotten(data);
}

#[cfg(unix)]
pub(super) fn asked_to_end(pid: u32) {
    signalled(pid, rustix::process::Signal::TERM);
}

#[cfg(unix)]
fn killed(pid: u32) {
    signalled(pid, rustix::process::Signal::KILL);
}

#[cfg(unix)]
fn signalled(pid: u32, signal: rustix::process::Signal) {
    let pid = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw);

    if let Some(pid) = pid {
        let _ = rustix::process::kill_process(pid, signal);
    }
}

#[cfg(windows)]
pub(super) fn asked_to_end(pid: u32) {
    taskkill(pid, false);
}

#[cfg(windows)]
fn killed(pid: u32) {
    taskkill(pid, true);
}

#[cfg(windows)]
fn taskkill(pid: u32, forced: bool) {
    use std::{os::windows::process::CommandExt, process::Command};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut command = Command::new("taskkill");

    command.args(["/PID", &pid.to_string()]);
    if forced {
        command.arg("/F");
    }
    command.creation_flags(CREATE_NO_WINDOW);
    let _ = command.output();
}

#[cfg(target_os = "linux")]
fn lives(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, rest)| !rest.trim_start().starts_with('Z'))
    })
}

#[cfg(all(unix, not(target_os = "linux")))]
fn lives(pid: u32) -> bool {
    i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok())
}

#[cfg(windows)]
fn lives(pid: u32) -> bool {
    image_of(pid).is_some()
}

#[cfg(target_os = "linux")]
fn is_the_program(pid: u32, program: &Path) -> bool {
    const A_REPLACED_FILE: &str = " (deleted)";

    let wanted = fs::canonicalize(program).unwrap_or_else(|_| program.to_owned());

    let by_exe = fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|exe| {
        let text = exe.to_string_lossy();
        let named = PathBuf::from(text.strip_suffix(A_REPLACED_FILE).unwrap_or(&text));

        named == wanted
    });

    by_exe || runs_as_a_script(pid, &wanted)
}

#[cfg(target_os = "linux")]
fn runs_as_a_script(pid: u32, wanted: &Path) -> bool {
    const SHELLS: [&str; 3] = ["sh", "bash", "dash"];

    let by_a_shell = fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|exe| {
        exe.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| SHELLS.contains(&name))
    });

    by_a_shell
        && fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|bytes| {
            let arguments: Vec<&[u8]> = bytes
                .strip_suffix(&[0])
                .unwrap_or(&bytes)
                .split(|byte| *byte == 0)
                .collect();

            matches!(arguments.as_slice(), [_, script]
                if std::str::from_utf8(script)
                    .is_ok_and(|script| fs::canonicalize(script).is_ok_and(|named| named == wanted)))
        })
}

#[cfg(target_os = "macos")]
fn is_the_program(pid: u32, program: &Path) -> bool {
    use std::process::Command;

    let wanted = fs::canonicalize(program).unwrap_or_else(|_| program.to_owned());

    Command::new("ps")
        .args(["-o", "comm=", "-p", &pid.to_string()])
        .output()
        .is_ok_and(|output| {
            let said = String::from_utf8_lossy(&output.stdout);
            let named = said.trim();

            !named.is_empty()
                && (Path::new(named) == wanted
                    || fs::canonicalize(named).is_ok_and(|named| named == wanted))
        })
}

#[cfg(windows)]
fn is_the_program(pid: u32, program: &Path) -> bool {
    image_of(pid).is_some_and(|image| {
        program
            .file_name()
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(&image))
    })
}

#[cfg(windows)]
fn image_of(pid: u32) -> Option<String> {
    use std::{os::windows::process::CommandExt, process::Command};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let listing = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;

    image_listed(&String::from_utf8_lossy(&listing.stdout), pid)
}

#[cfg(any(windows, test))]
fn image_listed(listing: &str, pid: u32) -> Option<String> {
    listing.lines().find_map(|line| {
        let mut fields = line.trim().trim_matches('"').split("\",\"");
        let image = fields.next()?;

        (fields.next()?.parse::<u32>().ok()? == pid).then(|| image.to_owned())
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn is_the_program(_pid: u32, _program: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::image_listed;

    #[test]
    fn a_tasklist_row_names_the_image_of_the_pid_asked_for_and_no_row_names_none() {
        let listing = "\"soloist.exe\",\"4321\",\"Console\",\"1\",\"25,000 K\"\r\n";

        assert_eq!(image_listed(listing, 4321).as_deref(), Some("soloist.exe"));
        assert_eq!(image_listed(listing, 4322), None);
        assert_eq!(
            image_listed(
                "INFO: No tasks are running which match the specified criteria.",
                4321
            ),
            None
        );
    }
}
