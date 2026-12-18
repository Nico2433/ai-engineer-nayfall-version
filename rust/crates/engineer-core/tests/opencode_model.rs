//! OpenCode is given only an exact `provider/model`, and an effort (`#variant`) its model doesn't have is dropped once and the
//! turn runs again without it. A stand-in `opencode` records its arguments.
#![cfg(unix)]
mod common;
use async_trait::async_trait;
use common::TempDir;
use engineer_core::api::Signal;
use engineer_core::cli::driver::*;
use engineer_core::cli::mcp::{McpResult, Tools};
use engineer_core::config::CliKind;
use serde_json::Value;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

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

/// A stand-in `opencode run`: appends its arguments to `log`; a model with `#low` is refused as OpenCode refuses a variant
/// the model hasn't got, anything else answers.
fn fake(dir: &Path) -> String {
    let script = dir.join("opencode");
    let log = dir.join("args.log");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncat >/dev/null\necho \"$*\" >> {log}\ncase \"$*\" in\n  *'#low'*) echo '{{\"type\":\"error\",\"sessionID\":\"ses_1\",\"error\":{{\"type\":\"provider.no-route\",\"message\":\"Variant unavailable for opencode/x: low\"}}}}';;\n  *) echo '{{\"type\":\"text\",\"sessionID\":\"ses_1\",\"part\":{{\"text\":\"ok\"}}}}'; echo '{{\"type\":\"step_finish\",\"sessionID\":\"ses_1\",\"part\":{{\"reason\":\"stop\"}}}}';;\nesac\n",
            log = log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script.to_string_lossy().into_owned()
}

fn driver(dir: &TempDir, model: &str, effort: Option<&str>) -> CliDriver {
    CliDriver::new(
        CliKind::OpenCode,
        CliOptions {
            model: Some(model.into()),
            command: Some(fake(dir.path())),
            effort: effort.map(String::from),
            root: Some(dir.join("root")),
            ..Default::default()
        },
    )
}

fn run_of<'a>(game: &'a Quiet, signal: &'a Signal) -> CliRun<'a> {
    CliRun {
        system: "s".into(),
        prompt: "p".into(),
        fresh_prompt: None,
        conversation: "c".into(),
        session: None,
        effort: None,
        signal,
        game,
    }
}

fn args(dir: &TempDir) -> Vec<String> {
    std::fs::read_to_string(dir.join("args.log"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

#[tokio::test(flavor = "current_thread")]
async fn a_model_that_is_not_provider_slash_model_is_refused_and_nothing_is_started() {
    let dir = TempDir::new("ocmodel-bare");
    let (game, signal) = (Quiet, Signal::new());
    for bare in ["DeepSeekV4.1", "deepseek-v4.1-flash-free"] {
        let err = driver(&dir, bare, None)
            .run(run_of(&game, &signal))
            .await
            .unwrap_err();
        assert!(
            err.message.contains("provider/model") && err.message.contains(bare),
            "{}",
            err.message
        );
    }
    assert!(
        args(&dir).is_empty(),
        "OpenCode was started with a bare name"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn an_effort_the_model_has_no_variant_for_is_dropped_once_and_the_turn_runs_without_it() {
    let dir = TempDir::new("ocmodel-variant");
    let (game, signal) = (Quiet, Signal::new());
    let d = driver(&dir, "opencode/x", Some("low"));
    let out = d.run(run_of(&game, &signal)).await.unwrap();
    assert_eq!(out.texts, ["ok"]);
    let seen = args(&dir);
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(seen[0].contains("--model opencode/x#low"), "{seen:?}");
    assert!(
        seen[1].contains("--model opencode/x") && !seen[1].contains('#'),
        "{seen:?}"
    );
    // The next turn goes without it from the start.
    d.run(run_of(&game, &signal)).await.unwrap();
    let seen = args(&dir);
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!(!seen[2].contains('#'), "{seen:?}");
}

#[tokio::test(flavor = "current_thread")]
async fn a_variant_the_model_has_is_kept() {
    let dir = TempDir::new("ocmodel-keep");
    let (game, signal) = (Quiet, Signal::new());
    let d = driver(&dir, "opencode/x", Some("high"));
    d.run(run_of(&game, &signal)).await.unwrap();
    let seen = args(&dir);
    assert_eq!(seen.len(), 1);
    assert!(seen[0].contains("--model opencode/x#high"), "{seen:?}");
}
