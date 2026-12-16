use std::{
    env,
    ffi::OsString,
    fmt, fs,
    fs::File,
    io,
    path::{Path, PathBuf},
    process::{self, Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use resonate_ui::Settled;
use rustix::process::{Pid, Signal, getuid, kill_process};

use crate::{
    error::{Error, Result, Unsettled},
    grammar::Shooting,
    window::parse_readiness,
};

const SESSION_CONFIG: &str = r#"<!DOCTYPE busconfig PUBLIC
 "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

const SCRATCH_PREFIX: &str = "resonate-ui-lab-shot";
const SOCKET_PREFIX: &str = "resonate-ui-lab";
const SESSION_FILE: &str = "session.conf";
const READY_FILE: &str = "ready";
const XDG_FOLDERS: [(&str, &str); 4] = [
    ("XDG_CONFIG_HOME", "config"),
    ("XDG_DATA_HOME", "data"),
    ("XDG_CACHE_HOME", "cache"),
    ("XDG_STATE_HOME", "state"),
];
const RUNTIME_VARIABLE: &str = "XDG_RUNTIME_DIR";
const RUNTIME_UNDER: &str = "/run/user";
const DISPLAY_VARIABLES: [&str; 2] = ["WAYLAND_DISPLAY", "DISPLAY"];
const COMPOSITOR_UP_WITHIN: Duration = Duration::from_secs(20);
const WINDOW_UP_BEYOND_SETTLING: Duration = Duration::from_secs(30);
const LOOKED_AGAIN_EVERY: Duration = Duration::from_millis(50);
const ENDED_WITHIN: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    DbusRunSession,
    KWin,
    Window,
    Spectacle,
}

impl Tool {
    const fn program(self) -> &'static str {
        match self {
            Self::DbusRunSession => "dbus-run-session",
            Self::KWin => "kwin_wayland",
            Self::Window => "ui-lab",
            Self::Spectacle => "spectacle",
        }
    }

    const fn log(self) -> &'static str {
        match self {
            Self::DbusRunSession => "bus.log",
            Self::KWin => "kwin.log",
            Self::Window => "window.log",
            Self::Spectacle => "spectacle.log",
        }
    }
}

impl fmt::Display for Tool {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.program())
    }
}

pub fn shoot(shooting: &Shooting) -> Result<()> {
    match &shooting.hosted_in {
        Some(scratch) => hosted(shooting, scratch),
        None => on_a_bus_of_its_own(shooting),
    }
}

fn made(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder).map_err(|source| Error::ScratchUnmade {
        path: folder.to_owned(),
        source,
    })
}

fn started(tool: Tool, command: &mut Command) -> Result<Child> {
    command.spawn().map_err(|source| match source.kind() {
        io::ErrorKind::NotFound => Error::ToolMissing { tool },
        _ => Error::ToolUnstarted { tool, source },
    })
}

fn logged_in(tool: Tool, scratch: &Path) -> Result<(Stdio, Stdio)> {
    let path = scratch.join(tool.log());
    let log = File::create(&path).map_err(|source| Error::ScratchUnmade {
        path: path.clone(),
        source,
    })?;

    let again = log
        .try_clone()
        .map_err(|source| Error::ScratchUnmade { path, source })?;

    Ok((Stdio::from(log), Stdio::from(again)))
}

fn on_a_bus_of_its_own(shooting: &Shooting) -> Result<()> {
    let scratch = env::temp_dir().join(format!("{SCRATCH_PREFIX}-{}", process::id()));
    let session = scratch.join(SESSION_FILE);
    let myself = env::current_exe().map_err(|source| Error::ToolUnstarted {
        tool: Tool::Window,
        source,
    })?;

    made(&scratch)?;
    fs::write(&session, SESSION_CONFIG).map_err(|source| Error::ScratchUnmade {
        path: session.clone(),
        source,
    })?;

    let mut config = OsString::from("--config-file=");

    config.push(&session);

    let mut bus = started(
        Tool::DbusRunSession,
        Command::new(Tool::DbusRunSession.program())
            .arg(config)
            .arg("--")
            .arg(myself)
            .args(env::args_os().skip(1))
            .arg("--hosted-in")
            .arg(&scratch),
    )?;

    let ended = bus.wait().map_err(|source| Error::ToolUnwaited {
        tool: Tool::DbusRunSession,
        source,
    })?;

    if !ended.success() {
        return Err(Error::HostedShotFailed { scratch });
    }

    if let Err(error) = fs::remove_dir_all(&scratch) {
        tracing::warn!(%error, scratch = %scratch.display(), "the shot's scratch folder is left behind");
    }

    println!("{}", shooting.out.display());
    Ok(())
}

struct Hosted {
    children: Vec<(Tool, Child)>,
}

impl Hosted {
    fn alive(&mut self, tool: Tool, scratch: &Path) -> Result<()> {
        let Some((_, child)) = self.children.iter_mut().find(|(held, _)| *held == tool) else {
            return Ok(());
        };

        match child.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(_)) => Err(Error::ToolEnded {
                tool,
                log: scratch.join(tool.log()),
            }),
            Err(source) => Err(Error::ToolUnwaited { tool, source }),
        }
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        for (tool, child) in self.children.iter_mut().rev() {
            let Some(pid) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) else {
                continue;
            };

            if kill_process(pid, Signal::TERM).is_err() {
                continue;
            }

            let began = Instant::now();

            while began.elapsed() < ENDED_WITHIN {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    break;
                }

                thread::sleep(LOOKED_AGAIN_EVERY);
            }

            if matches!(child.try_wait(), Ok(None)) {
                tracing::warn!(%tool, "ended by force");

                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

fn runtime_folder() -> Result<PathBuf> {
    env::var_os(RUNTIME_VARIABLE)
        .map(PathBuf::from)
        .or_else(|| Some(Path::new(RUNTIME_UNDER).join(getuid().as_raw().to_string())))
        .filter(|folder| folder.is_dir())
        .ok_or(Error::NoRuntimeFolder)
}

fn hosted_environment(command: &mut Command, scratch: &Path, runtime: &Path) -> Result<()> {
    for variable in DISPLAY_VARIABLES {
        command.env_remove(variable);
    }

    command.env(RUNTIME_VARIABLE, runtime);

    for (variable, folder) in XDG_FOLDERS {
        let folder = scratch.join("xdg").join(folder);

        made(&folder)?;
        command.env(variable, folder);
    }
    Ok(())
}

fn until(
    hosted: &mut Hosted,
    tool: Tool,
    scratch: &Path,
    within: Duration,
    holds: impl Fn() -> bool,
) -> Result<()> {
    let began = Instant::now();

    while !holds() {
        hosted.alive(tool, scratch)?;

        if holds() {
            return Ok(());
        }

        if began.elapsed() > within {
            return Err(Error::ToolNotReady {
                tool,
                waited: within,
                log: scratch.join(tool.log()),
            });
        }

        thread::sleep(LOOKED_AGAIN_EVERY);
    }
    Ok(())
}

fn written_to(out: &Path) -> Result<PathBuf> {
    let unplaced = |source| Error::OutUnplaced {
        out: out.to_owned(),
        source,
    };
    let absolute = env::current_dir().map_err(unplaced)?.join(out);

    if let Some(folder) = absolute.parent() {
        fs::create_dir_all(folder).map_err(unplaced)?;
    }
    match fs::remove_file(&absolute) {
        Err(source) if source.kind() != io::ErrorKind::NotFound => Err(unplaced(source)),
        _ => Ok(absolute),
    }
}

fn hosted(shooting: &Shooting, scratch: &Path) -> Result<()> {
    let runtime = runtime_folder()?;
    let socket = format!("{SOCKET_PREFIX}-{}", process::id());
    let ready = scratch.join(READY_FILE);
    let out = written_to(&shooting.out)?;
    let myself = env::current_exe().map_err(|source| Error::ToolUnstarted {
        tool: Tool::Window,
        source,
    })?;
    let mut hosted = Hosted {
        children: Vec::new(),
    };

    let mut kwin = Command::new(Tool::KWin.program());
    let (out_log, error_log) = logged_in(Tool::KWin, scratch)?;

    hosted_environment(&mut kwin, scratch, &runtime)?;
    kwin.args(["--virtual", "--no-lockscreen", "--socket", &socket])
        .arg("--width")
        .arg(shooting.size.width.to_string())
        .arg("--height")
        .arg(shooting.size.height.to_string())
        .stdout(out_log)
        .stderr(error_log);
    hosted
        .children
        .push((Tool::KWin, started(Tool::KWin, &mut kwin)?));
    until(
        &mut hosted,
        Tool::KWin,
        scratch,
        COMPOSITOR_UP_WITHIN,
        || runtime.join(&socket).exists(),
    )?;

    let mut window = Command::new(myself);
    let (out_log, error_log) = logged_in(Tool::Window, scratch)?;

    let within = Duration::from_secs(shooting.settle_within);

    hosted_environment(&mut window, scratch, &runtime)?;
    window
        .env(DISPLAY_VARIABLES[0], &socket)
        .arg(shooting.scene.as_str())
        .arg("--fresh")
        .args(shooting.switched.spelled())
        .arg("--settle-within")
        .arg(shooting.settle_within.to_string())
        .arg("--ready")
        .arg(&ready)
        .stdout(out_log)
        .stderr(error_log);
    hosted
        .children
        .push((Tool::Window, started(Tool::Window, &mut window)?));
    until(
        &mut hosted,
        Tool::Window,
        scratch,
        within + WINDOW_UP_BEYOND_SETTLING,
        || ready.exists(),
    )?;

    let said = fs::read_to_string(&ready).map_err(|source| Error::ReadinessUnread {
        path: ready.clone(),
        source,
    })?;

    match parse_readiness(&said).ok_or_else(|| Error::ReadinessUnreadable { path: ready })? {
        Settled::Ready => {}

        Settled::TimedOut(because) => {
            return Err(Error::SceneUnsettled {
                scene: shooting.scene,
                because: Unsettled(because),
                waited: within,
                log: scratch.join(Tool::Window.log()),
            });
        }
    }

    let mut spectacle = Command::new(Tool::Spectacle.program());
    let (out_log, error_log) = logged_in(Tool::Spectacle, scratch)?;

    hosted_environment(&mut spectacle, scratch, &runtime)?;
    spectacle
        .env(DISPLAY_VARIABLES[0], &socket)
        .args(["--background", "--nonotify", "--fullscreen", "--output"])
        .arg(&out)
        .stdout(out_log)
        .stderr(error_log);

    let shot = started(Tool::Spectacle, &mut spectacle)?
        .wait()
        .map_err(|source| Error::ToolUnwaited {
            tool: Tool::Spectacle,
            source,
        })?;

    drop(hosted);

    let written = fs::metadata(&out).is_ok_and(|held| held.len() > 0);

    if !shot.success() || !written {
        return Err(Error::NoShot {
            out,
            scratch: scratch.to_owned(),
        });
    }
    Ok(())
}
