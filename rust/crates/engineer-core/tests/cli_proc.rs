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
