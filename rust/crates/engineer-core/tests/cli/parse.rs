//! Reading each CLI's output.
use super::*;

// --- reading each CLI's output --------------------------------------------------------------------------------------

pub(super) fn read(kind: CliKind, v: Value) -> Vec<CliEvent> {
    parse_line(kind, &v.to_string())
}

#[test]
fn stream_parsing_claude_code() {
    let k = CliKind::ClaudeCode;
    assert_eq!(
        read(
            k,
            json!({"type": "system", "subtype": "init", "session_id": "s1"})
        ),
        vec![CliEvent::Session("s1".into())]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "assistant", "message": {"content": [{"type": "thinking", "thinking": ""}]}})
        ),
        vec![]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "hi"}, {"type": "tool_use", "name": "mcp__factorio__observe", "input": {}}]}})
        ),
        vec![
            CliEvent::Text("hi".into()),
            CliEvent::Tool("observe".into())
        ]
    );
    assert!(matches!(
        read(
            k,
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Bash", "input": {}}]}})
        )[0],
        CliEvent::Violation(_)
    ));
    assert_eq!(
        read(
            k,
            json!({"type": "result", "is_error": false, "result": "x", "session_id": "s1"})
        ),
        vec![
            CliEvent::Session("s1".into()),
            CliEvent::Done {
                error: None,
                limited: None
            }
        ]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "result", "is_error": true, "result": "Not logged in"})
        ),
        vec![CliEvent::Done {
            error: Some("Not logged in".into()),
            limited: None
        }]
    );
    assert_eq!(parse_line(k, "not json"), vec![]);
    // The tools the CLI says it has are reported for the lock-down check.
    assert_eq!(
        read(
            k,
            json!({"type": "system", "subtype": "init", "session_id": "s", "tools": ["mcp__factorio__observe", "Bash"], "mcp_servers": [{"name": "factorio"}]})
        )[1],
        CliEvent::Inventory {
            names: vec!["mcp__factorio__observe".into(), "Bash".into()],
            servers: vec!["factorio".into()]
        }
    );
}

#[test]
fn stream_parsing_codex() {
    let k = CliKind::Codex;
    assert_eq!(
        read(k, json!({"type": "thread.started", "thread_id": "t1"})),
        vec![CliEvent::Session("t1".into())]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.started", "item": {"type": "mcp_tool_call", "server": "factorio", "tool": "observe"}})
        ),
        vec![CliEvent::Tool("observe".into())]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"type": "mcp_tool_call", "server": "factorio", "tool": "observe"}})
        ),
        vec![]
    );
    assert!(matches!(
        read(
            k,
            json!({"type": "item.started", "item": {"type": "mcp_tool_call", "server": "other", "tool": "x"}})
        )[0],
        CliEvent::Violation(_)
    ));
    assert!(matches!(
        read(
            k,
            json!({"type": "item.started", "item": {"type": "command_execution", "command": "ls"}})
        )[0],
        CliEvent::Violation(_)
    ));
    // 0.178: a raw tool attempt is `tool_call {tool}`; ours is `mcp__factorio__<tool>`, counted once, when it completes.
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"id": "item_1", "type": "tool_call", "tool": "mcp__factorio__observe"}})
        ),
        vec![CliEvent::Tool("observe".into())]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.started", "item": {"id": "item_1", "type": "tool_call", "tool": "mcp__factorio__observe"}})
        ),
        vec![]
    );
    for tool in [
        "exec",
        "mcp__other__observe",
        "mcp__factorio__",
        "local_shell",
    ] {
        let got = read(
            k,
            json!({"type": "item.started", "item": {"id": "item_2", "type": "tool_call", "tool": tool}}),
        );
        assert_eq!(
            got,
            vec![CliEvent::Violation(format!(
                "Codex started its own tool_call {tool}"
            ))]
        );
    }
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"type": "tool_call", "tool": "update_plan"}})
        ),
        vec![]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"type": "todo_list", "items": []}})
        ),
        vec![]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"type": "agent_message", "text": "hello"}})
        ),
        vec![CliEvent::Text("hello".into())]
    );
    assert_eq!(
        read(k, json!({"type": "turn.completed"})),
        vec![CliEvent::Done {
            error: None,
            limited: None
        }]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "turn.failed", "error": {"message": "nope"}})
        ),
        vec![CliEvent::Done {
            error: Some("nope".into()),
            limited: None
        }]
    );
}

#[test]
fn stream_parsing_opencode() {
    let k = CliKind::OpenCode;
    let s = CliEvent::Session("ses_1".into());
    let b = |v: Value| {
        let mut v = v;
        v["sessionID"] = json!("ses_1");
        read(k, v)
    };
    assert_eq!(
        b(json!({"type": "step_start", "part": {}})),
        vec![s.clone()]
    );
    assert_eq!(
        b(json!({"type": "tool_use", "part": {"tool": "factorio_observe"}})),
        vec![s.clone(), CliEvent::Tool("observe".into())]
    );
    assert!(matches!(
        b(json!({"type": "tool_use", "part": {"tool": "bash"}}))[1],
        CliEvent::Violation(_)
    ));
    // `read` is offered only on a path that doesn't exist (the free gateway wants one of OpenCode's tools): a refused
    // call is harmless, one that worked (or any other own tool, failed or not) is an alarm.
    assert_eq!(
        b(json!({"type": "tool_use", "part": {"tool": "read", "state": {"status": "error"}}})),
        vec![s.clone()]
    );
    for part in [
        json!({"tool": "read", "state": {"status": "completed"}}),
        json!({"tool": "read"}),
        json!({"tool": "bash", "state": {"status": "error"}}),
    ] {
        assert!(matches!(
            b(json!({"type": "tool_use", "part": part}))[1],
            CliEvent::Violation(_)
        ));
    }
    assert_eq!(
        b(json!({"type": "text", "part": {"text": "hi"}}))[1],
        CliEvent::Text("hi".into())
    );
    assert_eq!(
        b(json!({"type": "step_finish", "part": {"reason": "tool-calls"}})),
        vec![s.clone()]
    );
    assert_eq!(
        b(json!({"type": "step_finish", "part": {"reason": "stop"}}))[1],
        CliEvent::Done {
            error: None,
            limited: None
        }
    );
    assert_eq!(
        b(json!({"type": "error", "error": {"message": "boom"}}))[1],
        CliEvent::Done {
            error: Some("boom".into()),
            limited: Some(false)
        }
    );
    assert!(matches!(
        &b(
            json!({"type": "error", "error": {"type": "provider.free-limit", "message": "Free usage limit reached", "status": 429}})
        )[1],
        CliEvent::Done {
            limited: Some(true),
            ..
        }
    ));
}
