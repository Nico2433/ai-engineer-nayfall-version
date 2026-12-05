//! Resources: the one lock every Factorio-running thing takes (Bun baseline runs, Rust suites, smoke, diag, eval, across
//! worktrees), and the limits cargo and Factorio run under. Limits live outside Cargo: `systemd-run --user --scope` with a memory
//! cap and no swap, at low priority.
use std::path::PathBuf;
use std::process::Command;

/// Set to `1` when an outer `flock <lock> …` already holds the lock for this process (a second lock on the same file from a
/// child would wait for its parent forever).
pub const HELD_VAR: &str = "FACTORIO_TESTS_LOCK_HELD";

/// `FACTORIO_TESTS_LOCK`, else `/tmp/claude-<uid>/factorio-tests.lock` (the path every worktree and the Bun runs share).
pub fn lock_path() -> PathBuf {
    if let Some(p) = std::env::var_os("FACTORIO_TESTS_LOCK").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    #[cfg(unix)]
    let uid = unsafe { libc::getuid() };
    #[cfg(not(unix))]
    let uid = 0;
    PathBuf::from(format!("/tmp/claude-{uid}/factorio-tests.lock"))
}

/// The held lock; released when dropped (after the servers and watcher are gone).
pub struct Lock {
    _file: Option<std::fs::File>,
}

/// Waits for the lock (an OS-backed `flock`, so a crashed holder frees it). A no-op when an outer `flock` holds it.
pub fn acquire() -> Result<Lock, String> {
    if std::env::var(HELD_VAR).is_ok_and(|v| v == "1") {
        return Ok(Lock { _file: None });
    }
    let path = lock_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let fd = file.as_raw_fd();
        if unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            println!("  (waiting for the Factorio test lock {})", path.display());
            if unsafe { libc::flock(fd, libc::LOCK_EX) } != 0 {
                return Err(format!(
                    "{}: {}",
                    path.display(),
                    std::io::Error::last_os_error()
                ));
            }
        }
    }
    Ok(Lock { _file: Some(file) })
}

/// Whether a user systemd can start scopes here.
fn scopes() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("XTASK_NO_LIMITS").is_none()
        && Command::new("systemd-run")
            .args(["--user", "--scope", "-q", "true"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

/// `program args` under a memory cap (`MemoryMax`, e.g. "2G"; swap off) at nice 19, or plain when scopes aren't available
/// (`XTASK_NO_LIMITS=1` turns them off). The program replaces `systemd-run` and `nice`, so the child's pid is the program's own.
pub fn limited(memory_max: &str, program: &str, args: &[String]) -> Command {
    if scopes() {
        let mut c = Command::new("systemd-run");
        c.args(["--user", "--scope", "-q", "-p"])
            .arg(format!("MemoryMax={memory_max}"))
            .args(["-p", "MemorySwapMax=0", "nice", "-n", "19", program])
            .args(args);
        c
    } else {
        let mut c = Command::new(program);
        c.args(args);
        c
    }
}

/// The same for tokio: the program and arguments of `limited`.
pub fn limited_parts(memory_max: &str, program: &str, args: &[String]) -> (String, Vec<String>) {
    let c = limited(memory_max, program, args);
    (
        c.get_program().to_string_lossy().into_owned(),
        c.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect(),
    )
}
