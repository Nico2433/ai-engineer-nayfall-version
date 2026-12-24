//! What ends the CLIs wholesale: `kill_all` (as the exit hooks do), and the system when the app itself is killed outright (the
//! watchdog on Linux and macOS, the Job Object on Windows).
mod common;
use async_trait::async_trait;
use common::fakes::*;
use common::{TempDir, alive};
use engineer_core::api::Signal;
use engineer_core::cli::driver::*;
use engineer_core::cli::mcp::{McpResult, Tools};
use engineer_core::cli::proc::*;
use engineer_core::config::CliKind;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

const FAKE: &str = env!("CARGO_BIN_EXE_aie-fake-cli");

/// `kill_all` ends every CLI of the program, a neighbour's too: the tests that start one here take turns.
#[cfg(unix)]
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Quiet;
#[async_trait(?Send)]
impl Tools for Quiet {
    fn tools(&self) -> Vec<Value> {
        vec![]
    }
    async fn call(&self, _: &str, _: &Value) -> Result<McpResult, String> {
        Ok(McpResult::ok(""))
    }
}
#[async_trait(?Send)]
impl CliGame for Quiet {
    async fn say(&self, _: &str, _: bool) {}
}

fn hanging(root: &Path, pids: &Path) -> CliDriver {
    CliDriver::new(
        CliKind::ClaudeCode,
        CliOptions {
            command: Some(FAKE.into()),
            root: Some(root.into()),
            extra_env: [
                ("FAKE_MODE".to_string(), "hang".to_string()),
                ("FAKE_PIDS".to_string(), pids.to_string_lossy().into_owned()),
            ]
            .into(),
            ..Default::default()
        },
    )
}

fn run_of<'a>(game: &'a Quiet, signal: &'a Signal, conversation: &str) -> CliRun<'a> {
    CliRun {
        system: "s".into(),
        prompt: "p".into(),
        fresh_prompt: None,
        conversation: conversation.into(),
        session: None,
        effort: None,
        signal,
        game,
    }
}

fn pids(file: &Path) -> Option<(u32, u32, String)> {
    let text = std::fs::read_to_string(file).ok()?;
    let mut parts = text.trim().splitn(3, ' ');
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.to_string(),
    ))
}

async fn until(check: impl Fn() -> bool, ms: u64) -> bool {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    while !check() && std::time::Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    check()
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn the_app_exiting_kills_the_clis_whole_group_kill_all_as_the_exit_hooks_do() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    local(async {
        let (dir, root) = (TempDir::new("exit"), TempDir::new("exit-root"));
        let file = dir.join("pids");
        std::fs::write(&file, "").unwrap();
        let run = tokio::task::spawn_local({
            let (root, file) = (root.path().to_path_buf(), file.clone());
            async move {
                let d = hanging(&root, &file);
                d.run(run_of(&Quiet, &Signal::new(), "exit-1")).await
            }
        });
        assert!(until(|| pids(&file).is_some(), 8000).await);
        let (cli, helper, _) = pids(&file).unwrap();
        assert!(alive(cli) && alive(helper));
        kill_all();
        assert!(until(|| !alive(cli) && !alive(helper), 8000).await);
        assert!(run.await.unwrap().is_err());
    })
    .await;
}

/// The "app" of the test below: started by it as a separate process (this same test binary), it starts a CLI and then
/// waits to be killed. When the test runs by itself it does nothing.
#[tokio::test(flavor = "current_thread")]
async fn watchdog_app() {
    let (Ok(root), Ok(pids)) = (
        std::env::var("AIE_WATCHDOG_ROOT"),
        std::env::var("AIE_WATCHDOG_PIDS"),
    ) else {
        return;
    };
    local(async {
        let d = hanging(Path::new(&root), Path::new(&pids));
        let _ = d.run(run_of(&Quiet, &Signal::new(), "app-kill")).await;
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_app_being_killed_outright_no_handler_can_run_still_ends_the_cli_and_its_helper() {
    let (dir, root) = (TempDir::new("dog"), TempDir::new("dog-root"));
    let file = dir.join("pids");
    std::fs::write(&file, "").unwrap();
    // An "app" of its own that starts a CLI and is then killed.
    let mut app = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "watchdog_app", "--nocapture", "--test-threads=1"])
        .env("AIE_WATCHDOG_ROOT", root.path())
        .env("AIE_WATCHDOG_PIDS", &file)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert!(until(|| pids(&file).is_some(), 15000).await);
    let (cli, helper, run_dir) = pids(&file).unwrap();
    assert!(alive(cli) && alive(helper) && Path::new(&run_dir).exists());
    app.kill().unwrap();
    // (Not waited for yet: whoever started the app may never do it, and a process nobody waited for still answers `kill 0`.)
    let ended = until(|| !alive(cli) && !alive(helper), 15000).await;
    // The watchdog also removes the run's directory; on Windows the next start of the app does.
    let removed = || {
        #[cfg(windows)]
        remove_stale(Path::new(&run_dir).parent().unwrap());
        !Path::new(&run_dir).exists()
    };
    let removed = until(removed, 15000).await;
    let _ = app.wait();
    if !ended {
        kill_group(cli, true);
    }
    assert!(ended, "the CLI goes on after its app was killed");
    assert!(removed);
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn a_descendant_holding_the_pipe_open_does_not_hold_the_turn_up() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    local(async {
        let (dir, root) = (TempDir::new("pipe"), TempDir::new("pipe-root"));
        let file = dir.join("pids");
        std::fs::write(&file, "").unwrap();
        let d = CliDriver::new(
            CliKind::ClaudeCode,
            CliOptions {
                command: Some(FAKE.into()),
                root: Some(root.path().into()),
                extra_env: [
                    ("FAKE_MODE".to_string(), "pipe-holder".to_string()),
                    ("FAKE_PIDS".to_string(), file.to_string_lossy().into_owned()),
                ]
                .into(),
                ..Default::default()
            },
        );
        let started = std::time::Instant::now();
        let out = d
            .run(run_of(&Quiet, &Signal::new(), "pipe-1"))
            .await
            .unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the turn waited for the pipe: {:?}",
            started.elapsed()
        );
        assert_eq!(out.texts, ["done"]);
        if let Some((_, helper, _)) = pids(&file) {
            kill_group(helper, true);
        }
    })
    .await;
}
