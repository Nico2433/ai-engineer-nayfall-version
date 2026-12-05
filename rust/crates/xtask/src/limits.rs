//! Resources: the one lock every Factorio-running thing takes (Bun baseline runs, Rust suites, smoke, diag, eval, across
//! worktrees), and the limits cargo and Factorio run under. Limits live outside Cargo: `systemd-run --user --scope` with a memory
//! cap and no swap, at low priority. Not being able to enforce them is an error; only `XTASK_NO_LIMITS=1` runs without them.
use crate::R;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

/// Set (to anything) to run without limits on purpose; a failing enforcement is an error, never a silent drop.
pub const NO_LIMITS: &str = "XTASK_NO_LIMITS";
/// Set by the re-exec below: this process already runs inside its scope.
const LIMITED: &str = "XTASK_LIMITED";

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

/// The held lock; released when dropped (after the servers and watcher are gone). Take it here, never around `cargo xtask` with an
/// outer `flock`: a second lock on the same file from a child of the holder would wait for its parent for ever.
pub struct Lock {
    _file: std::fs::File,
}

/// Waits for the lock (an OS-backed `flock`, so a crashed holder frees it) and says so when it has to wait.
pub fn acquire() -> R<Lock> {
    acquire_at(&lock_path())
}

/// `acquire` on a given lock file (the lifecycle tests use their own).
#[cfg(unix)]
pub fn acquire_at(path: &std::path::Path) -> R<Lock> {
    use std::os::fd::AsRawFd;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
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
    Ok(Lock { _file: file })
}

#[cfg(not(unix))]
pub fn acquire_at(_: &std::path::Path) -> R<Lock> {
    Err("the shared Factorio test lock needs flock, which this platform doesn't have: the live suites run on Linux and macOS".into())
}

/// Whether limits are in force: `Ok(false)` only for the explicit opt-out; an error when they can't be enforced.
fn enforced() -> R<bool> {
    static PROBE: OnceLock<Result<bool, String>> = OnceLock::new();
    PROBE
        .get_or_init(|| {
            if std::env::var_os(NO_LIMITS).is_some() {
                return Ok(false);
            }
            if !cfg!(target_os = "linux") {
                return Err(format!("memory limits need Linux with a user systemd; set {NO_LIMITS}=1 to run without them on purpose"));
            }
            match Command::new("systemd-run")
                .args(["--user", "--scope", "-q", "true"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
            {
                Ok(s) if s.success() => Ok(true),
                other => Err(format!(
                    "can't start a limited scope (`systemd-run --user --scope` gave {other:?}); fix the user systemd, or set {NO_LIMITS}=1 to run without limits on purpose"
                )),
            }
        })
        .clone()
}

/// `program args` under a memory cap (`MemoryMax`, e.g. "2G"; swap off) at nice 19. The program replaces `systemd-run` and `nice`,
/// so a child's pid is the program's own.
pub fn limited_parts(memory_max: &str, program: &str, args: &[String]) -> R<(String, Vec<String>)> {
    if !enforced()? {
        return Ok((program.to_string(), args.to_vec()));
    }
    let mut full: Vec<String> = ["--user", "--scope", "-q", "-p"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    full.push(format!("MemoryMax={memory_max}"));
    full.extend(
        ["-p", "MemorySwapMax=0", "nice", "-n", "19", program]
            .iter()
            .map(|s| s.to_string()),
    );
    full.extend(args.iter().cloned());
    Ok(("systemd-run".to_string(), full))
}

pub fn limited(memory_max: &str, program: &str, args: &[String]) -> R<Command> {
    let (p, a) = limited_parts(memory_max, program, args)?;
    let mut c = Command::new(p);
    c.args(a);
    Ok(c)
}

/// Runs the rest of this process inside a limited scope (2G, no swap, nice 19) by replacing it: the live commands call this first,
/// so the harness itself is bounded and not only the game it starts. Returns when the process is already inside its scope, or when
/// limits are explicitly off; on failure to enforce them it is an error.
pub fn reexec_limited() -> R<()> {
    if std::env::var_os(LIMITED).is_some() || !enforced()? {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let args: Vec<String> = std::env::args().skip(1).collect();
        let mut c = limited("2G", &me.to_string_lossy(), &args)?;
        c.env(LIMITED, "1");
        let e = c.exec();
        Err(format!("couldn't restart inside a limited scope: {e}"))
    }
    #[cfg(not(unix))]
    Ok(())
}
