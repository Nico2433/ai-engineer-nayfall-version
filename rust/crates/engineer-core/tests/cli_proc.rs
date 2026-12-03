//! Process cleanup guarantees: the watchdog script runs under a plain POSIX shell, a missing watchdog means no CLI, and a
//! dropped group or private directory never leaves anything behind.
#![cfg(unix)]
mod common;
use common::TempDir;
use engineer_core::cli::proc::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

fn wait_until(check: impl Fn() -> bool, ms: u64) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while !check() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    check()
}

fn env() -> BTreeMap<String, String> {
    [(
        "PATH".to_string(),
        std::env::var("PATH").unwrap_or_default(),
    )]
    .into()
}

fn opts(dir: &Path, watchdog: Option<&str>) -> SpawnOptions {
    SpawnOptions {
        cwd: dir.into(),
        env: env(),
        stdin: None,
        directory: None,
        watchdog: watchdog.map(String::from),
    }
}

fn sleeper_pid_file(dir: &Path) -> (Vec<String>, std::path::PathBuf) {
    let pids = dir.join("pid");
    (
        vec![
            "-c".into(),
            format!("echo $$ > {}; sleep 300", pids.display()),
        ],
        pids,
    )
}

#[tokio::test(flavor = "current_thread")]
async fn without_its_watchdog_the_cli_does_not_run() {
    let dir = TempDir::new("nodog");
    let (args, pids) = sleeper_pid_file(dir.path());
    let e = spawn_group("sh", &args, &opts(dir.path(), Some("/nonexistent/sh")))
        .err()
        .expect("must fail closed");
    assert!(e.to_string().contains("watchdog"), "{e}");
    std::thread::sleep(Duration::from_millis(300));
    // Whatever was started was killed at once.
    if let Ok(text) = std::fs::read_to_string(&pids) {
        let pid: u32 = text.trim().parse().unwrap();
        assert!(wait_until(|| !alive(pid), 3000));
    }
    assert_eq!(running(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn a_dropped_group_kills_its_processes_and_a_dropped_private_dir_is_removed() {
    let dir = TempDir::new("drop");
    let (args, pids) = sleeper_pid_file(dir.path());
    let group = spawn_group("sh", &args, &opts(dir.path(), None)).unwrap();
    assert!(wait_until(|| pids.exists(), 5000));
    let pid: u32 = std::fs::read_to_string(&pids)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(alive(pid));
    drop(group);
    // (Awaiting, so the runtime can reap the killed child: a zombie still answers `kill 0`.)
    let end = Instant::now() + Duration::from_secs(5);
    while alive(pid) && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!alive(pid), "the process outlived its group");
    let private = PrivateDir::in_dir(dir.path()).unwrap();
    let path = private.path.clone();
    assert!(path.exists());
    drop(private);
    assert!(!path.exists());
}

/// Runs the watchdog script under `shell` for a group whose parent is already gone: it must kill the group and remove the
/// directory.
fn watchdog_under(shell: &str) {
    let dir = TempDir::new("dog");
    let victim_dir = dir.join("victim");
    std::fs::create_dir_all(&victim_dir).unwrap();
    // The "group": a leader of its own process group with a helper.
    let pids = dir.join("pids");
    let mut group = {
        use std::os::unix::process::CommandExt;
        std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("sleep 300 & echo $$ $! > {}; wait", pids.display()))
            .process_group(0)
            .spawn()
            .unwrap()
    };
    assert!(wait_until(
        || std::fs::read_to_string(&pids).is_ok_and(|t| t.trim().contains(' ')),
        5000
    ));
    let leader = group.id();
    let helper: u32 = std::fs::read_to_string(&pids)
        .unwrap()
        .trim()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    // A parent that is already gone.
    let mut parent = std::process::Command::new("sh")
        .arg("-c")
        .arg("exit 0")
        .spawn()
        .unwrap();
    let parent_pid = parent.id();
    parent.wait().unwrap();
    let status = std::process::Command::new(shell)
        .arg("-c")
        .arg(WATCHDOG)
        .arg("sh")
        .arg(parent_pid.to_string())
        .arg(leader.to_string())
        .arg(victim_dir.to_string_lossy().into_owned())
        .status()
        .unwrap();
    assert!(status.success());
    let _ = group.wait();
    assert!(
        wait_until(|| !alive(helper), 5000),
        "{shell}: the helper outlived the watchdog"
    );
    assert!(!victim_dir.exists(), "{shell}: the directory stayed");
}

#[test]
fn the_watchdog_script_works_under_a_plain_posix_shell() {
    watchdog_under("sh");
    // `bash --posix` isn't a flag here: run the shells that exist, dash first, as Debian and Ubuntu's /bin/sh is dash.
    for shell in ["dash", "bash", "ash", "busybox"] {
        if std::process::Command::new(shell)
            .arg("-c")
            .arg("exit 0")
            .status()
            .is_ok()
        {
            if shell == "busybox" {
                continue;
            }
            watchdog_under(shell);
        }
    }
}

#[test]
fn a_login_folder_is_made_private_or_the_check_fails_closed() {
    use std::os::unix::fs::PermissionsExt;
    let root = TempDir::new("login-root");
    let login = root.join("login/opencode/home");
    // Made, with every folder above it private.
    ensure_private_dir(&login, root.path()).unwrap();
    for p in [
        root.join("login"),
        root.join("login/opencode"),
        login.clone(),
    ] {
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o700,
            "{}",
            p.display()
        );
    }
    // One that was left open is closed again.
    std::fs::set_permissions(
        root.join("login/opencode"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    assert!(verify_private_dir(&root.join("login/opencode")).is_err());
    ensure_private_dir(&login, root.path()).unwrap();
    assert!(verify_private_dir(&root.join("login/opencode")).is_ok());
    // A path that is a file, or a folder that isn't ours and can't be changed: an error, never a shrug.
    std::fs::write(root.join("file"), "x").unwrap();
    assert!(verify_private_dir(&root.join("file")).is_err());
    if unsafe { libc::geteuid() } != 0 {
        assert!(ensure_private_dir(Path::new("/usr/bin"), Path::new("/usr")).is_err());
        assert!(verify_private_dir(Path::new("/usr")).is_err());
    }
}

#[test]
fn a_probe_that_times_out_ends_its_whole_group_and_a_pipe_held_open_cant_hold_it_up() {
    use engineer_core::cli::resolve::run_quiet;
    let dir = TempDir::new("quiet");
    let env = env();
    // A timeout: the program and the helper it started both go.
    let pids = dir.join("pids");
    let script = format!(
        "sleep 300 & echo $! > {}; echo $$ >> {}; wait",
        pids.display(),
        pids.display()
    );
    let started = Instant::now();
    assert_eq!(
        run_quiet(
            Path::new("/bin/sh"),
            &["-c", &script],
            &env,
            dir.path(),
            Duration::from_millis(2500)
        ),
        None
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    let ids: Vec<u32> = std::fs::read_to_string(&pids)
        .unwrap()
        .lines()
        .map(|l| l.trim().parse().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(
        wait_until(|| ids.iter().all(|p| !alive(*p) || is_zombie(*p)), 5000),
        "a process outlived the probe"
    );
    // A normal exit with a descendant (in a group of its own) keeping stdout open: answered within the drain bound.
    let held = dir.join("held");
    let script = format!(
        "echo version-1.2.3; (set -m; sleep 20 & echo $! > {}) ; exit 0",
        held.display()
    );
    let started = Instant::now();
    let out = run_quiet(
        Path::new("/bin/sh"),
        &["-c", &script],
        &env,
        dir.path(),
        Duration::from_secs(10),
    );
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "waited for the pipe: {:?}",
        started.elapsed()
    );
    assert!(out.is_some_and(|(code, text)| code == 0 && text.contains("version-1.2.3")));
    if let Ok(t) = std::fs::read_to_string(&held)
        && let Ok(pid) = t.trim().parse::<u32>()
    {
        kill_group(pid, true);
        unsafe {
            libc::kill(pid as i32, libc::SIGKILL);
        }
    }
}

/// A killed child nobody has waited for yet still answers `kill 0`; this tells it from a live one.
fn is_zombie(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
        s.rsplit(')')
            .next()
            .is_some_and(|r| r.trim_start().starts_with('Z'))
    })
}
