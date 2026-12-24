//! Child processes of the coding-CLI backends: each runs in its own process group (so its helpers die with it), and every
//! one is killed when the app exits, crashes or is interrupted, and when a turn is stopped. Private temp directories are
//! removed the same way. Linux and macOS use process groups and a small watchdog for the case the app itself is killed
//! outright (SIGKILL: no handler can run). Windows puts each child in a kill-on-close Job Object, assigned while the
//! process is still suspended (so it can't start a child outside the job), then resumes it.
use crate::fsx::{create_private_dir, pid_alive, write_private};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

static GROUPS: Mutex<Option<HashSet<u32>>> = Mutex::new(None);
static DIRS: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

fn with_groups<R>(f: impl FnOnce(&mut HashSet<u32>) -> R) -> R {
    f(GROUPS.lock().unwrap().get_or_insert_with(HashSet::new))
}

fn with_dirs<R>(f: impl FnOnce(&mut HashSet<PathBuf>) -> R) -> R {
    f(DIRS.lock().unwrap().get_or_insert_with(HashSet::new))
}

/// Ends the process `pid` leads and everything it started. Safe to call twice, or after it has exited.
pub fn kill_group(pid: u32, hard: bool) {
    #[cfg(unix)]
    unsafe {
        // Never a group we don't lead: pid 0 would be our own group, and a wrapped value a stranger's.
        if pid > 1 && pid <= i32::MAX as u32 {
            libc::kill(
                -(pid as i32),
                if hard { libc::SIGKILL } else { libc::SIGTERM },
            );
        }
    }
    #[cfg(windows)]
    {
        let _ = hard;
        let _ = background("taskkill")
            .args(["/pid", &pid.to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// CREATE_NO_WINDOW: a console program started by the window app (which has no console to share) opens none of its own.
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

/// A background program whose output the app reads or ignores: on Windows it never opens a console window. (Interactive
/// ones, like a sign-in, are started with a plain `Command` on the person's console.)
pub fn background(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(NO_WINDOW);
    }
    cmd
}

/// Kills every child still running and removes the private directories (also what the exit hooks do).
pub fn kill_all() {
    for pid in with_groups(|g| g.drain().collect::<Vec<_>>()) {
        kill_group(pid, true);
    }
    for dir in with_dirs(|d| d.drain().collect::<Vec<_>>()) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Makes a panic anywhere end the CLIs too (the app's other exits call `kill_all` themselves) and leaves it in the log: the
/// window has no terminal to print it to.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        kill_all();
        crate::applog::append(
            &crate::config::ConfigOptions::default(),
            &format!("internal error: {info}"),
        );
        previous(info);
    }));
}

const PREFIX: &str = "ai-engineer-cli-";
/// Marks a run directory with the app that made it, so a later app can tell it's stale.
const MARKER: &str = ".owner";

/// Removes run directories (and what they hold: symlinks are removed, never followed) that an earlier app run left
/// behind: marked with a pid that no longer exists. Directories of other apps still running, or without a marker, stay.
pub fn remove_stale(root: &Path) -> usize {
    let mut removed = 0;
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(PREFIX) {
            continue;
        }
        let dir = entry.path();
        let Ok(text) = std::fs::read_to_string(dir.join(MARKER)) else {
            continue;
        };
        if let Ok(pid) = text.trim().parse::<u32>()
            && pid > 0
            && pid != std::process::id()
            && !pid_alive(pid)
        {
            let _ = std::fs::remove_dir_all(&dir);
            removed += 1;
        }
    }
    removed
}

/// A new private directory (mode 0700) that's removed when the app exits; `remove` removes it sooner.
pub struct PrivateDir {
    pub path: PathBuf,
}

impl PrivateDir {
    pub fn new() -> std::io::Result<PrivateDir> {
        PrivateDir::in_dir(&std::env::temp_dir())
    }

    pub fn in_dir(root: &Path) -> std::io::Result<PrivateDir> {
        let path = root.join(format!("{PREFIX}{}", uuid::Uuid::new_v4().simple()));
        create_private_dir(&path)?;
        with_dirs(|d| d.insert(path.clone()));
        let marker = path.join(MARKER);
        if let Err(e) = write_private(&marker, &std::process::id().to_string()) {
            with_dirs(|d| d.remove(&path));
            let _ = std::fs::remove_dir_all(&path);
            return Err(e);
        }
        Ok(PrivateDir { path })
    }

    pub fn remove(self) {
        // (Dropping does it.)
    }
}

impl Drop for PrivateDir {
    /// The directory goes with its owner on every path, an error included.
    fn drop(&mut self) {
        with_dirs(|d| d.remove(&self.path));
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The watchdog's script (plain POSIX `sh`; dash has no `kill --` shortcuts beyond the standard `-s SIG --`). The first line of
/// its input is the group; the input ends when the app that holds its other end is gone, however it went. Then the group is
/// killed and the run's directory (`$1`, or "") removed. (Never by asking whether the app's pid is there: a killed app that
/// nobody has waited for still answers, and the CLI would go on.)
#[cfg(unix)]
pub const WATCHDOG: &str = "read -r group; while read -r more; do :; done; if [ -n \"$group\" ]; then kill -s KILL -- \"-$group\" 2>/dev/null || /bin/kill -s KILL -- \"-$group\" 2>/dev/null; fi; if [ -n \"$1\" ]; then sleep 1; rm -rf -- \"$1\"; fi; exit 0";

/// Ends a CLI's group if this app is killed outright. Not on Windows (a job does it).
#[cfg(unix)]
struct Watchdog {
    child: Child,
    /// Its input: closed by the system when this app is gone. (No program the app starts inherits it.)
    line: std::fs::File,
}

#[cfg(unix)]
impl Watchdog {
    /// `Err`: it couldn't be started (the caller must not run the CLI without it).
    fn start(directory: Option<&Path>, shell: &str) -> std::io::Result<Watchdog> {
        // `rm -rf` removes symlinks, never what they point to.
        let mut child = Command::new(shell)
            .arg("-c")
            .arg(WATCHDOG)
            .arg("sh")
            .arg(directory.unwrap_or(Path::new("")))
            .process_group(0)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let input = child.stdin.take().expect("its input is a pipe");
        Ok(Watchdog {
            child,
            line: input.into_owned_fd()?.into(),
        })
    }

    fn guard(&mut self, group: u32) -> std::io::Result<()> {
        use std::io::Write;
        self.line.write_all(format!("{group}\n").as_bytes())
    }
}

#[cfg(unix)]
impl Drop for Watchdog {
    /// Ended before its input is closed: the group's id may be someone else's by then.
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

#[derive(Default)]
pub struct SpawnOptions {
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    /// Sent on stdin, then closed (None: no stdin).
    pub stdin: Option<String>,
    /// The run's private directory, removed by the watchdog if the app is killed.
    pub directory: Option<PathBuf>,
    /// The shell the watchdog runs under (default `sh`; tests name another, or a missing one).
    pub watchdog: Option<String>,
}

/// A running child that leads its own process group. stdout and stderr are piped.
pub struct Group {
    pub child: Child,
    pub pid: u32,
    #[cfg(unix)]
    dog: Option<Watchdog>,
    cleaned: bool,
    #[cfg(windows)]
    _job: super::job_windows::Job,
}

#[cfg(unix)]
fn no_watchdog(e: std::io::Error) -> std::io::Error {
    std::io::Error::other(format!(
        "couldn't start the watchdog that ends the CLI if this app is killed: {e}"
    ))
}

/// Starts `command` as the leader of a new process group, tracked for cleanup. The environment is exactly `env`.
pub fn spawn_group(command: &str, args: &[String], o: &SpawnOptions) -> std::io::Result<Group> {
    // Fail closed: without its watchdog (which ends it if this app is killed outright) the CLI isn't started at all.
    #[cfg(unix)]
    let mut dog = Watchdog::start(
        o.directory.as_deref(),
        o.watchdog.as_deref().unwrap_or("sh"),
    )
    .map_err(no_watchdog)?;
    let mut cmd = Command::new(command);
    cmd.args(args)
        .current_dir(&o.cwd)
        .env_clear()
        .envs(&o.env)
        .stdin(if o.stdin.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(false);
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    {
        // CREATE_SUSPENDED | CREATE_NO_WINDOW: it doesn't run a single instruction before it is in the job.
        cmd.creation_flags(0x0000_0004 | NO_WINDOW);
    }
    let mut child = cmd.spawn()?;
    let pid = child
        .id()
        .ok_or_else(|| std::io::Error::other("the child ended at once"))?;
    #[cfg(windows)]
    let job = match windows_job::assign_and_resume(&child, pid) {
        Ok(job) => job,
        Err(e) => {
            // Fail closed: a child that couldn't be put in its job doesn't run.
            kill_group(pid, true);
            return Err(std::io::Error::other(format!(
                "couldn't put the process in its Job Object: {e}"
            )));
        }
    };
    #[cfg(unix)]
    if let Err(e) = dog.guard(pid) {
        kill_group(pid, true);
        return Err(no_watchdog(e));
    }
    with_groups(|g| g.insert(pid));
    if let (Some(text), Some(mut stdin)) = (o.stdin.clone(), child.stdin.take()) {
        tokio::spawn(async move {
            let _ = stdin.write_all(text.as_bytes()).await;
            let _ = stdin.shutdown().await;
        });
    }
    Ok(Group {
        child,
        pid,
        #[cfg(unix)]
        dog: Some(dog),
        cleaned: false,
        #[cfg(windows)]
        _job: job,
    })
}

impl Drop for Group {
    /// A group that is dropped (an error path, a cancelled turn) never leaves its processes behind.
    fn drop(&mut self) {
        self.cleanup();
    }
}

impl Group {
    /// Waits for the process to end; what it left running goes too. None: killed by a signal.
    pub async fn exited(&mut self) -> Option<i32> {
        let code = self.child.wait().await.ok().and_then(|s| s.code());
        self.cleanup();
        code
    }

    fn cleanup(&mut self) {
        // Once: a group id that was freed may be someone else's by now.
        if std::mem::replace(&mut self.cleaned, true) {
            return;
        }
        with_groups(|g| g.remove(&self.pid));
        #[cfg(windows)]
        self._job.terminate();
        // Anything it left running goes too.
        kill_group(self.pid, true);
        #[cfg(unix)]
        drop(self.dog.take());
    }

    /// Stops it: SIGTERM to the group, SIGKILL after `grace` (at once when it is zero).
    pub fn stop(&self, grace: Duration) {
        stop_pid(self.pid, grace);
    }
}

/// Stops the group `pid` leads: SIGTERM, then SIGKILL after `grace` (at once when it is zero). Needs a LocalSet.
pub fn stop_pid(pid: u32, grace: Duration) {
    if grace.is_zero() {
        kill_group(pid, true);
        return;
    }
    kill_group(pid, false);
    tokio::task::spawn_local(async move {
        tokio::time::sleep(grace).await;
        if with_groups(|g| g.contains(&pid)) {
            kill_group(pid, true);
        }
    });
}

#[cfg(windows)]
mod windows_job {
    use super::*;
    use crate::cli::job_windows::Job;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

    /// Puts the suspended process in a new kill-on-close job, then resumes its threads.
    pub fn assign_and_resume(child: &Child, pid: u32) -> Result<Job, String> {
        let raw = child.raw_handle().ok_or("no process handle")?;
        let job = Job::kill_on_close().map_err(|e| e.to_string())?;
        job.assign(HANDLE(raw as _)).map_err(|e| e.to_string())?;
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).map_err(|e| e.to_string())?;
            let mut entry = THREADENTRY32 {
                dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
                ..Default::default()
            };
            let mut resumed = 0;
            let mut more = Thread32First(snap, &mut entry).is_ok();
            while more {
                if entry.th32OwnerProcessID == pid
                    && let Ok(t) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)
                {
                    if ResumeThread(t) != u32::MAX {
                        resumed += 1;
                    }
                    let _ = CloseHandle(t);
                }
                more = Thread32Next(snap, &mut entry).is_ok();
            }
            let _ = CloseHandle(snap);
            if resumed == 0 {
                return Err("no thread to resume".into());
            }
        }
        Ok(job)
    }
}
