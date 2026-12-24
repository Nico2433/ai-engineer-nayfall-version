//! Resources: the one lock every Factorio-running thing takes (Rust suites, smoke, diag, eval, across
//! worktrees), and the limits cargo and Factorio run under. Limits live outside Cargo: `systemd-run --user --scope` with a memory
//! cap and no swap, at low priority. Not being able to enforce them is an error; only `XTASK_NO_LIMITS=1` runs without them.
use crate::R;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

/// Set (to anything) to run without limits on purpose; a failing enforcement is an error, never a silent drop.
pub const NO_LIMITS: &str = "XTASK_NO_LIMITS";
/// Set when this process was started by the re-exec below, so a scope that can't be verified is an error and not a loop.
const REEXEC: &str = "XTASK_REEXEC";

/// `FACTORIO_TESTS_LOCK`, else `/tmp/claude-<uid>/factorio-tests.lock` (the path every worktree shares).
pub fn lock_path() -> PathBuf {
    if let Some(p) = std::env::var_os("FACTORIO_TESTS_LOCK").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    shared_dir().join("factorio-tests.lock")
}

/// The folder every worktree of this user shares.
fn shared_dir() -> PathBuf {
    #[cfg(unix)]
    let uid = unsafe { libc::getuid() };
    #[cfg(not(unix))]
    let uid = 0;
    PathBuf::from(format!("/tmp/claude-{uid}"))
}

fn open_lock(path: &std::path::Path) -> R<std::fs::File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The lock on `name` among the shared ones if nothing holds it now, else `None`. It goes when the file is dropped or its
/// process ends.
pub fn try_shared_lock(name: &str) -> R<Option<std::fs::File>> {
    let file = open_lock(&shared_dir().join(name))?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Ok(None);
        }
    }
    Ok(Some(file))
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
    let file = open_lock(path)?;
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

/// The memory limits that actually apply to this process: the nearest `memory.max` and `memory.swap.max` that are set, walking up
/// from the cgroup `proc_cgroup` ("0::/path", the text of /proc/self/cgroup) under `fs_root` (/sys/fs/cgroup). `None` when the
/// cgroup files can't be read.
pub fn cgroup_limits(
    proc_cgroup: &str,
    fs_root: &std::path::Path,
) -> Option<(Option<u64>, Option<u64>)> {
    let path = proc_cgroup
        .lines()
        .find_map(|l| l.strip_prefix("0::"))?
        .trim();
    let mut dir = fs_root.join(path.trim_start_matches('/'));
    let (mut mem, mut swap) = (None, None);
    let mut readable = false;
    loop {
        for (file, slot) in [("memory.max", &mut mem), ("memory.swap.max", &mut swap)] {
            if slot.is_none() {
                if let Ok(t) = std::fs::read_to_string(dir.join(file)) {
                    readable = true;
                    if let Ok(n) = t.trim().parse::<u64>() {
                        *slot = Some(n);
                    }
                }
            }
        }
        if dir == fs_root || !dir.pop() || !dir.starts_with(fs_root) {
            break;
        }
    }
    readable.then_some((mem, swap))
}

/// Whether this process really is inside a memory-capped scope (at most `max_bytes`, no swap), as the kernel says, not as a
/// variable in the environment claims.
pub fn in_limited_scope(max_bytes: u64) -> Option<bool> {
    let text = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let (mem, swap) = cgroup_limits(&text, std::path::Path::new("/sys/fs/cgroup"))?;
    Some(mem.is_some_and(|m| m <= max_bytes) && swap == Some(0))
}

const HARNESS_MEMORY: u64 = 4 << 30;

/// Runs the rest of this process inside a limited scope (4G, no swap, nice 19) by replacing it, unless the kernel already shows it
/// inside one (started through `rust/tools/xtask.sh`, which also bounds the build). The live commands call this first, so the
/// harness itself is bounded and not only the game it starts. Returns when limits are explicitly off; an error when they can't be
/// enforced or verified.
pub fn reexec_limited() -> R<()> {
    if !enforced()? || in_limited_scope(HARNESS_MEMORY) == Some(true) {
        return Ok(());
    }
    if std::env::var_os(REEXEC).is_some() {
        return Err(format!(
            "restarted inside `systemd-run --user --scope` but the cgroup doesn't show memory.max <= 4G with no swap ({:?}): refusing to run unbounded; set {NO_LIMITS}=1 to run without limits on purpose",
            std::fs::read_to_string("/proc/self/cgroup")
                .unwrap_or_default()
                .trim()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let args: Vec<String> = std::env::args().skip(1).collect();
        let mut c = limited("4G", &me.to_string_lossy(), &args)?;
        c.env(REEXEC, "1");
        let e = c.exec();
        Err(format!("couldn't restart inside a limited scope: {e}"))
    }
    #[cfg(not(unix))]
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-cgroup-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("user.slice").join("run-x.scope")).unwrap();
        d
    }

    #[test]
    fn the_nearest_set_limits_are_the_ones_that_count() {
        let d = tree("a");
        let scope = d.join("user.slice").join("run-x.scope");
        std::fs::write(d.join("memory.max"), "max\n").unwrap();
        std::fs::write(d.join("user.slice").join("memory.max"), "4294967296\n").unwrap();
        std::fs::write(scope.join("memory.max"), "2147483648\n").unwrap();
        std::fs::write(scope.join("memory.swap.max"), "0\n").unwrap();
        let got = cgroup_limits("0::/user.slice/run-x.scope\n", &d).unwrap();
        assert_eq!(got, (Some(2 << 30), Some(0)));
        // A scope with no limit of its own inherits its parent's.
        std::fs::remove_file(scope.join("memory.max")).unwrap();
        assert_eq!(
            cgroup_limits("0::/user.slice/run-x.scope\n", &d).unwrap().0,
            Some(4 << 30)
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn unreadable_or_unlimited_is_not_limited() {
        let d = tree("b");
        assert_eq!(cgroup_limits("0::/user.slice/run-x.scope\n", &d), None);
        std::fs::write(d.join("memory.max"), "max\n").unwrap();
        assert_eq!(
            cgroup_limits("0::/user.slice/run-x.scope\n", &d),
            Some((None, None))
        );
        assert_eq!(cgroup_limits("no cgroup line", &d), None);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
