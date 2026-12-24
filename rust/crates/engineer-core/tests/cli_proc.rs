//! Process cleanup guarantees: the watchdog script runs under a plain POSIX shell, a missing watchdog means no CLI, and a
//! dropped group or private directory never leaves anything behind.
#![cfg(unix)]
mod common;
use common::TempDir;
use engineer_core::cli::proc::*;
use engineer_core::fsx::{ensure_private_dir, pid_alive as alive, verify_private_dir};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long a loaded machine may take over what is nearly instant: waiting ends as soon as it is true.
const PATIENCE: Duration = Duration::from_secs(30);

fn wait_until(check: impl Fn() -> bool) -> bool {
    let end = Instant::now() + PATIENCE;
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
    // Whatever was started was killed at once (the file may be there still empty: killed before `echo` wrote the pid).
    let text = std::fs::read_to_string(&pids).unwrap_or_default();
    if let Ok(pid) = text.trim().parse::<u32>() {
        assert!(wait_until(|| !alive(pid)));
    }
    assert_eq!(running(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn a_dropped_group_kills_its_processes_and_a_dropped_private_dir_is_removed() {
    let dir = TempDir::new("drop");
    let (args, pids) = sleeper_pid_file(dir.path());
    let group = spawn_group("sh", &args, &opts(dir.path(), None)).unwrap();
    // The shell creates the file (redirection) before `echo` writes the pid: wait for the content, not for the file.
    assert!(wait_until(
        || std::fs::read_to_string(&pids).is_ok_and(|t| !t.trim().is_empty())
    ));
    let pid: u32 = std::fs::read_to_string(&pids)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(alive(pid));
    drop(group);
    // (Awaiting, so the runtime can reap the killed child: a zombie still answers `kill 0`.)
    let end = Instant::now() + PATIENCE;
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
        || std::fs::read_to_string(&pids).is_ok_and(|t| t.trim().contains(' '))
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
        wait_until(|| !alive(helper)),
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

/// This leader's Child is never waited on before Drop: its group id stays pinned.
struct Reaper(std::process::Child);

impl Drop for Reaper {
    fn drop(&mut self) {
        kill_group(self.0.id(), true);
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "launched as the probe command; its helper inherits the pipe"]
fn spawn_pipe_holder() {
    use std::os::unix::process::CommandExt;
    let pgid = std::env::var("AIE_TEST_PGID").unwrap().parse().unwrap();
    let child = std::process::Command::new("sleep")
        .arg("300")
        .process_group(pgid)
        .spawn()
        .unwrap();
    std::fs::write("held", child.id().to_string()).unwrap();
    println!("version-1.2.3");
}

/// The scenarios of the test below, run in a process of their own (the parent supervises it with a hard deadline): started only
/// by the parent, with `AIE_PROBE_DIR` set.
#[test]
#[ignore = "run by the parent test in a supervised child process"]
fn probe_scenarios_child() {
    use engineer_core::cli::resolve::run_quiet;
    let Some(dir) = std::env::var_os("AIE_PROBE_DIR").map(std::path::PathBuf::from) else {
        return;
    };
    let mut vars = env();
    // The timeout must stop both processes. If the assertion fails, removing
    // the scratch directory lets even a leaked helper exit without signalling it.
    let pids = dir.join("pids");
    let script = format!(
        "(while test -d \"$PWD\"; do sleep 1; done) & echo $! > {}; echo $$ >> {}; wait",
        pids.display(),
        pids.display()
    );
    let limit = Duration::from_secs(3);
    let started = Instant::now();
    let out = run_quiet(Path::new("/bin/sh"), &["-c", &script], &vars, &dir, limit);
    let timed_out = out.is_none() && started.elapsed() >= limit;
    // A normal exit with a descendant (in a group of its own) keeping stdout open: answered although that process is still
    // running (it sleeps five minutes), so the call can't have waited for the pipe.
    let held = dir.join("held");
    vars.insert(
        "AIE_TEST_PGID".into(),
        std::env::var("AIE_TEST_PGID").unwrap(),
    );
    let out = run_quiet(
        &std::env::current_exe().unwrap(),
        &["--ignored", "--exact", "spawn_pipe_holder", "--nocapture"],
        &vars,
        &dir,
        Duration::from_secs(60),
    );
    let answered = out.is_some_and(|(code, text)| code == 0 && text.contains("version-1.2.3"));
    let pid: u32 = std::fs::read_to_string(&held)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let still_running = alive(pid) && !is_zombie(pid);
    std::fs::write(
        dir.join("result"),
        format!("timed_out={timed_out}\nanswered={answered}\nheld_running={still_running}\n"),
    )
    .unwrap();
}

#[test]
fn a_probe_that_times_out_ends_its_whole_group_and_a_pipe_held_open_cant_hold_it_up() {
    use std::os::unix::process::CommandExt;
    let dir = TempDir::new("quiet");
    let anchor = Reaper(
        std::process::Command::new("sleep")
            .arg("300")
            .process_group(0)
            .spawn()
            .unwrap(),
    );
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "probe_scenarios_child",
            "--test-threads=1",
        ])
        .env("AIE_PROBE_DIR", dir.path())
        .env("AIE_TEST_PGID", anchor.0.id().to_string())
        .process_group(anchor.0.id() as i32)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    // A hard deadline, whatever the probe does: the child is killed with its group when it passes.
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        assert!(
            Instant::now() < deadline,
            "the probe scenarios never ended (killed with their group)"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "the probe scenarios failed: {status}");
    let result = std::fs::read_to_string(dir.join("result")).unwrap();
    assert!(
        result.contains("timed_out=true"),
        "ended before its timeout: {result}"
    );
    let ids: Vec<u32> = std::fs::read_to_string(dir.join("pids"))
        .unwrap()
        .lines()
        .map(|l| l.trim().parse().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(
        wait_until(|| ids.iter().all(|p| !alive(*p) || is_zombie(*p))),
        "a process outlived the probe"
    );
    assert!(
        result.contains("answered=true"),
        "no answer with a pipe held open: {result}"
    );
    assert!(
        result.contains("held_running=true"),
        "the call waited for the held pipe's process: {result}"
    );
}

/// A killed child nobody has waited for yet still answers `kill 0`; this tells it from a live one.
fn is_zombie(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
        s.rsplit(')')
            .next()
            .is_some_and(|r| r.trim_start().starts_with('Z'))
    })
}
