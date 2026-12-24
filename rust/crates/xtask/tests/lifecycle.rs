//! The server lifecycle against a stand-in for the game (`xtask __fake-factorio`, see src/fake.rs): failed creation, a creation
//! that hangs, a server that dies or never answers, a wrong startup value read back from the running game, taken ports, a
//! descendant that outlives its leader, repeated start and stop, a source save left unchanged, a save that wasn't written, the
//! RCON password kept out of the log, and interruption during creation, readiness and the body. After each: no process of ours,
//! no scratch folder, no held port.
#![cfg(unix)]
use engineer_core::modsettings::StartupValue;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use xtask::cleanup::Cleanup;
use xtask::harness::with_server_until;
use xtask::limits::{self, Lock};
use xtask::server::{Server, StartOptions, free_ports, root};

/// The tests share the scratch folder's listing and the process table, so they take turns: among themselves, and with another
/// tree's run of them (a second `check` at once), by a lock file.
static TURNS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn turn() -> (tokio::sync::MutexGuard<'static, ()>, Lock) {
    let own = TURNS.lock().await;
    let path = std::env::temp_dir().join("xtask-lifecycle-tests.lock");
    (own, limits::acquire_at(&path).expect("the tests' lock"))
}

/// A pair free now (what else holds ports on this machine isn't known): each test compares with what it got.
fn port() -> u16 {
    free_ports(22300).expect("a free port pair")
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("xtask-lifecycle-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A `factorio` (at `<dir>/bin/x64/factorio`, with `<dir>/data/base/info.json`) that runs the stand-in with `flags`; `before` is
/// shell code run first (it sees Factorio's arguments in `$*`).
fn stub(name: &str, flags: &str, before: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp(name);
    let bin = dir.join("bin").join("x64");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(dir.join("data").join("base")).unwrap();
    std::fs::write(
        dir.join("data").join("base").join("info.json"),
        r#"{"version":"2.1.25"}"#,
    )
    .unwrap();
    let path = bin.join("factorio");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\n{before}\nexec \"{}\" __fake-factorio {flags} \"$@\"\n",
            env!("CARGO_BIN_EXE_xtask")
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Shell for a stub: a writer in a session of its own (the harness's group kill doesn't reach it) holds the game's pipes, does
/// `until` ("$1": the stub's folder, "$2": the game's pid), then writes its last words late and in two pieces, and goes on
/// holding the pipes. `end_writer` ends it.
fn last_words(until: &str) -> String {
    format!(
        "d=${{0%/*}}; setsid sh -c 'echo $$ > \"$1/writer\"; {until}; printf \"the last \"; sleep 0.1; echo words; exec sleep 30' x \"$d\" $$ & \
         while [ ! -s \"$d/writer\" ]; do sleep 0.01; done"
    )
}

fn end_writer(binary: &std::path::Path) {
    let file = binary.with_file_name("writer");
    let pid = std::fs::read_to_string(file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    unsafe { libc::kill(pid, libc::SIGKILL) };
}

fn options(binary: PathBuf, port: u16) -> StartOptions {
    StartOptions {
        port: Some(port),
        binary: Some(binary),
        ready_timeout: Some(Duration::from_secs(20)),
        create_timeout: Some(Duration::from_secs(20)),
        lock_file: Some(temp("lock").join("lock")),
        failed_saves: Some(temp("failed-saves")),
        ..Default::default()
    }
}

fn scratch_dirs() -> Vec<PathBuf> {
    let suffix = format!("-{}-", std::process::id());
    std::fs::read_dir(root().join(".local").join("test-server"))
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.to_string_lossy().contains(&suffix))
                .collect()
        })
        .unwrap_or_default()
}

/// Command lines of the processes this test run started (they carry a scratch folder named with the test's pid).
fn our_processes() -> Vec<String> {
    let needle = format!("-{}-", std::process::id());
    let mut found = vec![];
    for e in std::fs::read_dir("/proc").unwrap().flatten() {
        if let Ok(raw) = std::fs::read(e.path().join("cmdline")) {
            let line = raw
                .split(|b| *b == 0)
                .map(|p| String::from_utf8_lossy(p).into_owned())
                .collect::<Vec<_>>()
                .join(" ");
            if line.contains("test-server/") && line.contains(&needle) {
                found.push(line);
            }
        }
    }
    found
}

/// Nothing of ours is left: no scratch folder, no process, and the ports can be bound again.
/// (The tests' ports are below the range the system gives to outgoing connections, 32768 and up: another suite's client could hold one.)
async fn nothing_left(ports: &[u16]) {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end && (!scratch_dirs().is_empty() || !our_processes().is_empty()) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        scratch_dirs().is_empty(),
        "scratch folders left: {:?}",
        scratch_dirs()
    );
    assert!(
        our_processes().is_empty(),
        "processes left: {:?}",
        our_processes()
    );
    for p in ports {
        std::net::TcpListener::bind(("127.0.0.1", *p))
            .unwrap_or_else(|e| panic!("port {p} still held: {e}"));
    }
}

async fn start(o: StartOptions) -> (Cleanup, Result<Server, String>) {
    let cleanup = Cleanup::new();
    let r = Server::start(o, &cleanup).await;
    (cleanup, r)
}

#[tokio::test(flavor = "current_thread")]
async fn a_failed_map_creation_is_an_error_with_the_log_and_leaves_nothing_behind() {
    let _t = turn().await;
    let port = port();
    let (cleanup, r) = start(options(stub("create-fail", "--create-fail", ""), port)).await;
    let e = r.err().expect("must fail");
    assert!(
        e.starts_with("Creating the test map failed:")
            && e.contains("creating the map failed on purpose"),
        "{e}"
    );
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_process_that_ended_is_reported_with_the_last_it_said() {
    let _t = turn().await;
    for (name, when, said) in [
        ("late-create", "--create", "Creating the test map failed:"),
        (
            "late-boot",
            "--start-server",
            "Factorio server didn't start:",
        ),
    ] {
        let port = port();
        let words = last_words("sleep 0.5");
        let before = format!(r#"case "$*" in *{when}*) {words}; exit 3;; esac"#);
        let binary = stub(name, "", &before);
        let started = Instant::now();
        let (cleanup, r) = start(options(binary.clone(), port)).await;
        end_writer(&binary);
        let e = r.err().expect("must fail");
        assert!(e.starts_with(said) && e.contains("the last words"), "{e}");
        // (The writer still held the pipes: the wait for their end is a short one.)
        assert!(started.elapsed() < Duration::from_secs(20), "{name}");
        cleanup.finish().await.unwrap();
        nothing_left(&[port]).await;
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_server_that_dies_under_a_suite_leaves_its_last_lines_in_the_log() {
    let _t = turn().await;
    let port = port();
    let words =
        last_words(r#"while [ ! -e "$1/die" ]; do sleep 0.05; done; kill -KILL "$2"; sleep 1"#);
    let before = format!(r#"case "$*" in *--start-server*) {words};; esac"#);
    let binary = stub("late-death", "", &before);
    let (cleanup, r) = start(options(binary.clone(), port)).await;
    let server = r.expect("starts");
    std::fs::write(binary.with_file_name("die"), "").unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while server.command_raw("/sc rcon.print(1)").await.is_ok() {
        assert!(Instant::now() < end, "the server didn't die");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // (What the harness does when a suite fails: it asks for the faults, then shows the log's tail.)
    let e = server.faults().await.expect_err("it ended by itself");
    let tail = server.log_tail(3000);
    end_writer(&binary);
    assert!(e.contains("ended by itself"), "{e}");
    assert!(tail.contains("the last words"), "{tail}");
    server.stop().await.unwrap();
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_map_creation_that_hangs_is_stopped_at_its_deadline() {
    let _t = turn().await;
    let port = port();
    let mut o = options(stub("create-hang", "--create-hang", ""), port);
    o.create_timeout = Some(Duration::from_secs(1));
    let started = Instant::now();
    let (cleanup, r) = start(o).await;
    let e = r.err().expect("must fail");
    assert!(e.starts_with("Creating the test map took over 1 s"), "{e}");
    assert!(started.elapsed() < Duration::from_secs(30));
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_server_that_ends_before_rcon_answers_fails_at_once() {
    let _t = turn().await;
    let port = port();
    // Makes the map, then the server run ends by itself.
    let before = r#"case "$*" in *--start-server*) echo server-died-early; exit 1;; esac"#;
    let started = Instant::now();
    let (cleanup, r) = start(options(stub("dies", "", before), port)).await;
    let e = r.err().expect("must fail");
    assert!(
        e.starts_with("Factorio server didn't start:") && e.contains("server-died-early"),
        "{e}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "waited for the deadline"
    );
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_server_that_never_answers_is_stopped_at_the_readiness_deadline() {
    let _t = turn().await;
    let port = port();
    let before = r#"case "$*" in *--start-server*) sleep 600;; esac"#;
    let mut o = options(stub("silent", "", before), port);
    o.ready_timeout = Some(Duration::from_secs(2));
    let (cleanup, r) = start(o).await;
    assert!(
        r.err()
            .expect("must fail")
            .starts_with("Factorio server didn't start:")
    );
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_startup_setting_the_running_game_reports_wrongly_is_an_error_and_cleans_up() {
    let _t = turn().await;
    let port = port();
    let mut o = options(stub("wrong", "--startup-value nauvis", ""), port);
    o.startup
        .insert("aps-planet".into(), StartupValue::Text("fulgora".into()));
    let (cleanup, r) = start(o).await;
    let e = r.err().expect("must fail");
    assert!(
        e.starts_with("Startup setting aps-planet is nauvis in the game, not fulgora"),
        "{e}"
    );
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
    // The right value is accepted.
    let mut o = options(stub("right", "--startup-value fulgora", ""), port);
    o.startup
        .insert("aps-planet".into(), StartupValue::Text("fulgora".into()));
    let (cleanup, r) = start(o).await;
    r.unwrap().stop().await.unwrap();
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_taken_port_is_retried_on_the_next_pair() {
    let _t = turn().await;
    // The game fails to bind the first pair (as if something took it after it was looked at).
    let first = port();
    let before = format!(
        r#"case "$*" in *127.0.0.1:{first}*) echo "Network error has occurred: Address already in use"; exit 1;; esac"#
    );
    let (cleanup, r) = start(options(stub("taken", "", &before), first)).await;
    let server = r.unwrap();
    let next = server.port;
    assert!(
        next > first,
        "moved past the taken pair: {first} then {next}"
    );
    server.stop().await.unwrap();
    cleanup.finish().await.unwrap();
    nothing_left(&[first, next]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn repeated_start_and_stop_leave_nothing_and_a_descendant_does_not_outlive_its_leader() {
    let _t = turn().await;
    let port = port();
    let binary = stub("repeat", "--leave-descendant", "");
    for round in 0..3 {
        let (cleanup, r) = start(options(binary.clone(), port)).await;
        let server = r.unwrap_or_else(|e| panic!("round {round}: {e}"));
        assert!(
            server
                .command("/sc rcon.print(1)")
                .await
                .unwrap()
                .contains('1')
        );
        let group = server.pid() as i32;
        // The leader exits on SIGTERM, its helper doesn't: the group must still be emptied.
        server.stop().await.unwrap();
        assert_ne!(
            unsafe { libc::kill(-group, 0) },
            0,
            "round {round}: a member of group {group} is left"
        );
        cleanup.finish().await.unwrap();
        nothing_left(&[port]).await;
    }
}

#[tokio::test(flavor = "current_thread")]
async fn the_source_save_is_never_touched_and_a_kept_save_is_complete_or_an_error() {
    let _t = turn().await;
    let port = port();
    let source = temp("source").join("source.zip");
    std::fs::write(&source, b"SOURCE").unwrap();
    let mut o = options(stub("saves", "", ""), port);
    o.save = Some(source.clone());
    let (cleanup, r) = start(o).await;
    let server = r.unwrap();
    let kept = temp("kept").join("world.zip");
    server
        .keep_save_within(&kept, Duration::from_secs(10), Duration::from_millis(100))
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(&source).unwrap(),
        b"SOURCE",
        "the source save changed"
    );
    assert_eq!(
        std::fs::read(&kept).unwrap(),
        b"SOURCEsaved",
        "the copy is the world the server saved"
    );
    assert!(!kept.with_extension("zip.partial").exists());
    server.stop().await.unwrap();
    cleanup.finish().await.unwrap();
    // A server that never writes the save: an error, and nothing published.
    let mut o = options(stub("nosave", "--no-save", ""), port);
    o.save = Some(source.clone());
    let (cleanup, r) = start(o).await;
    let server = r.unwrap();
    let never = temp("never").join("world.zip");
    let e = server
        .keep_save_within(&never, Duration::from_secs(1), Duration::ZERO)
        .await
        .unwrap_err();
    assert!(e.contains("didn't write the save"), "{e}");
    assert!(
        !never.exists() && !PathBuf::from(format!("{}.partial", never.display())).exists(),
        "an artifact was published"
    );
    assert_eq!(std::fs::read(&source).unwrap(), b"SOURCE");
    server.stop().await.unwrap();
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_save_still_being_written_is_waited_for_not_copied_half_done() {
    let _t = turn().await;
    let port = port();
    let source = temp("slow-source").join("source.zip");
    std::fs::write(&source, b"SOURCE").unwrap();
    let mut o = options(stub("slow", "--slow-save", ""), port);
    o.save = Some(source);
    let (cleanup, r) = start(o).await;
    let server = r.unwrap();
    let kept = temp("slow-kept").join("world.zip");
    server
        .keep_save_within(&kept, Duration::from_secs(10), Duration::from_millis(100))
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(&kept).unwrap(),
        b"SOURCEsaved",
        "a half-written save was copied"
    );
    server.stop().await.unwrap();
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_rcon_password_never_shows_in_the_retained_output() {
    let _t = turn().await;
    let port = port();
    let (cleanup, r) = start(options(stub("secret", "--echo-password", ""), port)).await;
    let server = r.unwrap();
    // (The stand-in printed it; the arguments carried it.)
    tokio::time::sleep(Duration::from_millis(500)).await;
    let log = server.log();
    assert!(log.contains("rcon password is <rcon-password>"), "{log}");
    server.stop().await.unwrap();
    cleanup.finish().await.unwrap();
    nothing_left(&[port]).await;
}

async fn interrupted_after(
    binary: PathBuf,
    port: u16,
    after: Duration,
    mut o: StartOptions,
    hang_body: bool,
) {
    o.binary = Some(binary);
    o.port = Some(port);
    o.lock_file = Some(temp("lock-int").join("lock"));
    o.failed_saves = Some(temp("failed-int"));
    let started = Instant::now();
    let r = with_server_until(
        "lifecycle",
        o,
        tokio::time::sleep(after),
        async |server: &Server| {
            if hang_body {
                let _ = server.command("/sc rcon.print(1)").await;
                tokio::time::sleep(Duration::from_secs(600)).await;
            }
            Ok(())
        },
    )
    .await;
    assert_eq!(r, Err("interrupted".to_string()));
    assert!(started.elapsed() < Duration::from_secs(60));
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn interruption_during_map_creation_readiness_and_the_body_leaves_nothing() {
    let _t = turn().await;
    // Creation.
    interrupted_after(
        stub("int-create", "--create-hang", ""),
        port(),
        Duration::from_millis(800),
        StartOptions::default(),
        false,
    )
    .await;
    // Readiness (the server never answers; its deadline is far).
    let o = StartOptions {
        ready_timeout: Some(Duration::from_secs(300)),
        ..StartOptions::default()
    };
    let before = r#"case "$*" in *--start-server*) sleep 600;; esac"#;
    interrupted_after(
        stub("int-ready", "", before),
        port(),
        Duration::from_secs(2),
        o,
        false,
    )
    .await;
    // The body (a long wait inside a suite).
    interrupted_after(
        stub("int-body", "", ""),
        port(),
        Duration::from_secs(3),
        StartOptions::default(),
        true,
    )
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_panic_in_the_body_is_an_error_and_cleans_up_and_a_good_run_returns_ok() {
    let _t = turn().await;
    let port = port();
    let mut o = options(stub("panic", "", ""), port);
    let r = with_server_until(
        "lifecycle",
        o.clone(),
        std::future::pending::<()>(),
        async |_: &Server| -> Result<(), String> { panic!("boom in the body") },
    )
    .await;
    let e = r.unwrap_err();
    assert!(e.contains("panicked: boom in the body"), "{e}");
    nothing_left(&[port]).await;
    o.binary = Some(stub("good", "", ""));
    let r = with_server_until(
        "lifecycle",
        o,
        std::future::pending::<()>(),
        async |s: &Server| {
            assert_eq!(s.command("/sc rcon.print(1)").await.unwrap().trim(), "1");
            Ok(())
        },
    )
    .await;
    assert_eq!(r, Ok(()));
    nothing_left(&[port]).await;
}

#[tokio::test(flavor = "current_thread")]
async fn sigterm_ends_the_run_and_an_app_started_in_its_own_group_does_not_outlive_it() {
    use xtask::harness::{shutdown_signal, with_session_until};
    let _t = turn().await;
    let marker = format!("xtask-sigterm-{}", std::process::id());
    let group = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
    let g = group.clone();
    let m = marker.clone();
    let r = with_session_until(
        "lifecycle",
        Some(temp("lock-term").join("lock")),
        None,
        async {
            // (The handlers exist once `shutdown_signal` has been polled; the sender comes second.)
            tokio::select! {
                _ = shutdown_signal() => {},
                _ = async {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    unsafe { libc::kill(libc::getpid(), libc::SIGTERM) };
                    std::future::pending::<()>().await
                } => {},
            }
        },
        async |_: &xtask::harness::Session| {
            // As eval does: the app is adopted by a Cleanup the body holds, in a group of its own, with a helper under it.
            let cleanup = Cleanup::new();
            let mut c = tokio::process::Command::new("/bin/sh");
            c.args(["-c", &format!("sleep 600 & exec sleep 601 # {m}")])
                .process_group(0)
                .kill_on_drop(true);
            let owned = cleanup.adopt(c.spawn().unwrap()).unwrap();
            g.store(owned.pid() as i32, std::sync::atomic::Ordering::SeqCst);
            tokio::time::sleep(Duration::from_secs(600)).await;
            Ok(())
        },
    )
    .await;
    assert_eq!(r, Err("interrupted".to_string()));
    let pgid = group.load(std::sync::atomic::Ordering::SeqCst);
    assert!(pgid > 0);
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end && unsafe { libc::kill(-pgid, 0) } == 0 {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_ne!(
        unsafe { libc::kill(-pgid, 0) },
        0,
        "the app's group {pgid} survived"
    );
}
