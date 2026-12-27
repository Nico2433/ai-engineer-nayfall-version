//! Effort on a run: before any listing the saved level goes, a CLI that refuses it gets the turn without, a long think
//! isn't taken for a hung run, and the lines that show a CLI at work are counted.
#![cfg(unix)]
mod common;
use async_trait::async_trait;
use common::TempDir;
use engineer_core::api::Signal;
use engineer_core::cli::driver::*;
use engineer_core::cli::events::shows_life;
use engineer_core::cli::mcp::{McpResult, Tools};
use engineer_core::config::CliKind;
use serde_json::Value;
use std::os::unix::fs::PermissionsExt;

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

fn driver(dir: &TempDir, script: &str, effort: &str) -> CliDriver {
    let fake = dir.join("claude");
    std::fs::write(&fake, script).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    CliDriver::new(
        CliKind::ClaudeCode,
        CliOptions {
            model: Some("never-listed".into()),
            command: Some(fake.to_string_lossy().into_owned()),
            effort: Some(effort.into()),
            root: Some(dir.join("root")),
            ..Default::default()
        },
    )
}

#[tokio::test(flavor = "current_thread")]
async fn the_first_turn_before_any_listing_sends_what_was_saved_and_goes_without_if_the_cli_refuses()
 {
    let dir = TempDir::new("effort-early");
    let log = dir.join("args.log");
    let script = format!(
        r#"#!/bin/sh
cat >/dev/null
case "$*" in
  *'--effort xhigh'*) echo with >> {log}; echo "error: option '--effort <level>' argument 'xhigh' is invalid." >&2; exit 1;;
  *) echo without >> {log}; echo '{{"type":"result","session_id":"s","is_error":false}}';;
esac
"#,
        log = log.display()
    );
    let d = driver(&dir, &script, "xhigh");
    let (game, signal) = (Quiet, Signal::new());
    let run = || CliRun {
        system: "s".into(),
        prompt: "p".into(),
        fresh_prompt: None,
        conversation: "c".into(),
        session: None,
        signal: &signal,
        game: &game,
    };
    d.run(run()).await.unwrap();
    d.run(run()).await.unwrap();
    let seen = std::fs::read_to_string(&log).unwrap();
    assert_eq!(seen, "with\nwithout\nwithout\n");
}

#[test]
fn a_level_that_thinks_long_is_allowed_the_whole_turn_without_a_word() {
    let dir = TempDir::new("effort-silence");
    assert_eq!(driver(&dir, "", "xhigh").silence_allowed(), TURN);
    assert_eq!(driver(&dir, "", "medium").silence_allowed(), SILENCE);
}

#[test]
fn reasoning_and_steps_show_a_cli_at_work_and_a_retry_or_an_error_doesnt() {
    let alive = [
        (
            CliKind::ClaudeCode,
            r#"{"type":"stream_event","event":{"type":"content_block_delta"}}"#,
        ),
        (
            CliKind::ClaudeCode,
            r#"{"type":"system","subtype":"thinking_tokens"}"#,
        ),
        (CliKind::Codex, r#"{"type":"turn.started"}"#),
        (
            CliKind::Codex,
            r#"{"type":"item.completed","item":{"type":"reasoning","text":"t"}}"#,
        ),
        (CliKind::OpenCode, r#"{"type":"step_start","part":{}}"#),
        (
            CliKind::OpenCode,
            r#"{"type":"step_finish","part":{"reason":"tool-calls"}}"#,
        ),
    ];
    for (kind, line) in alive {
        assert!(shows_life(kind, line), "{line}");
    }
    let waiting = [
        (
            CliKind::ClaudeCode,
            r#"{"type":"system","subtype":"api_retry"}"#,
        ),
        (
            CliKind::Codex,
            r#"{"type":"item.completed","item":{"type":"error"}}"#,
        ),
        (CliKind::Codex, r#"{"type":"error","message":"x"}"#),
        (CliKind::OpenCode, r#"{"type":"retry","sessionID":"s"}"#),
    ];
    for (kind, line) in waiting {
        assert!(!shows_life(kind, line), "{line}");
    }
}
