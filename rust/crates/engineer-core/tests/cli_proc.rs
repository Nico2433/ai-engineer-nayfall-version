//! Process cleanup guarantees: the watchdog script runs under a plain POSIX shell, a missing watchdog means no CLI, and a
//! dropped group or private directory never leaves anything behind.
#![cfg(unix)]
mod common;
use common::{TempDir, alive};
use engineer_core::cli::proc::*;
use engineer_core::fsx::{ensure_private_dir, verify_private_dir};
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
    // The watchdog is started first: nothing is started at all, so it is what is missing even where the CLI is missing too.
    let e = spawn_group(
        "/nonexistent/cli",
        &[],
        &opts(dir.path(), Some("/nonexistent/sh")),
    )
    .err()
    .expect("must fail closed");
    assert!(e.to_string().contains("watchdog"), "{e}");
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

/// Runs the watchdog script under `shell`: it leaves the group alone while its input is held, and when that is closed kills
/// the group and removes the directory.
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
    let mut dog = std::process::Command::new(shell)
        .arg("-c")
        .arg(WATCHDOG)
        .arg("sh")
        .arg(&victim_dir)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = dog.stdin.take().unwrap();
    std::io::Write::write_all(&mut line, format!("{leader}\n").as_bytes()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(dog.try_wait().unwrap().is_none(), "{shell}: it didn't wait");
    assert!(alive(leader) && alive(helper) && victim_dir.exists());
    drop(line);
    assert!(dog.wait().unwrap().success());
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

/// Nothing is changed or made through a link, and a folder left open to others is closed.
#[test]
fn a_link_in_the_way_of_a_private_folder_is_refused_and_its_target_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let root = TempDir::new("link-root");
    let elsewhere = TempDir::new("link-target");
    std::fs::set_permissions(elsewhere.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    // The link as the folder asked for, and as one above it.
    std::os::unix::fs::symlink(elsewhere.path(), root.join("conv")).unwrap();
    assert!(ensure_private_dir(&root.join("conv"), root.path()).is_err());
    assert!(ensure_private_dir(&root.join("conv/chat/home"), root.path()).is_err());
    assert_eq!(mode(elsewhere.path()), 0o755);
    assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    // A folder of another mode is tightened, not refused.
    let open = root.join("login");
    std::fs::create_dir(&open).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
    ensure_private_dir(&open.join("home"), root.path()).unwrap();
    assert_eq!((mode(&open), mode(&open.join("home"))), (0o700, 0o700));
}

/// What Windows closes object by object: no link is listed, nor anything behind one.
#[test]
fn the_walk_of_a_private_tree_lists_no_link_and_goes_into_none() {
    let root = TempDir::new("walk");
    let elsewhere = TempDir::new("walk-target");
    std::fs::write(elsewhere.join("credentials"), "x").unwrap();
    std::fs::create_dir_all(root.join("conv/home")).unwrap();
    std::fs::write(root.join("conv/home/file"), "x").unwrap();
    std::os::unix::fs::symlink(elsewhere.join("credentials"), root.join("conv/home/login"))
        .unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), root.join("conv/folder")).unwrap();
    let found = engineer_core::fsx::below_without_links(root.path());
    // (What a folder holds comes before the folder.)
    assert_eq!(
        found,
        ["conv/home/file", "conv/home", "conv"].map(|p| root.join(p))
    );
}

/// The kernel refuses a mode change under /proc, as a disk with no permissions may.
#[cfg(target_os = "linux")]
#[test]
fn a_folder_of_ours_that_cant_be_closed_says_where_to_keep_the_data() {
    let me = std::path::PathBuf::from(format!("/proc/{}", std::process::id()));
    let e = ensure_private_dir(&me.join("fd"), &me)
        .unwrap_err()
        .to_string();
    assert!(e.contains("AI_ENGINEER_HOME"), "{e}");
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
// The helper must outlive this process: it is what holds the pipe. The test that started this kills its group.
#[allow(clippy::zombie_processes)]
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
    let still_running = alive(pid);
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
        wait_until(|| ids.iter().all(|p| !alive(*p))),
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
