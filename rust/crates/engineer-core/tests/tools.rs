//! Port of app/test/tools.test.ts (the catalog is the TS test catalog as dumped once; the fixture is frozen).
use engineer_core::tools::Catalog;
use engineer_core::wire;
use serde_json::{Value, json};

pub fn defs() -> Vec<Value> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/tools.json"
    ))
    .unwrap();
    serde_json::from_str::<Vec<Value>>(&text).unwrap()
}

/// The same value with object keys in reverse order, as Lua's table iteration might give them.
fn reversed(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(reversed).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .rev()
                .map(|(k, v)| (k.clone(), reversed(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[test]
fn the_tools_sent_to_the_model_are_the_same_bytes_whatever_order_the_mods_json_keys_come_in() {
    let shuffled = Catalog::new(&defs().iter().map(reversed).collect::<Vec<_>>());
    assert_eq!(
        wire::stringify(&Value::Array(shuffled.claude_tools(false))),
        wire::stringify(&Value::Array(Catalog::new(&defs()).claude_tools(false)))
    );
}

#[test]
fn a_queued_tasks_arguments_are_checked_against_the_tool_it_will_run() {
    let c = Catalog::new(&defs());
    assert_eq!(
        c.validate(
            "queue",
            &json!({"tool": "mine", "args": {"name": "wood", "count": 5}, "title": "wood"})
        ),
        None
    );
    assert_eq!(
        c.validate("queue", &json!({"tool": "mine", "args": {"count": 5}}))
            .as_deref(),
        Some("args for mine: Missing name")
    );
    assert!(
        c.validate("queue", &json!({"tool": "follow_me"}))
            .unwrap()
            .contains("isn't a job tool that can be")
    );
    assert!(
        c.validate("queue", &json!({"tool": "observe"}))
            .unwrap()
            .contains("isn't a job tool")
    );
    assert_eq!(
        c.validate("queue", &json!({"args": "x"})).as_deref(),
        Some("args must be an object")
    );
    assert_eq!(c.validate("queue", &json!({"action": "list"})), None);
}

#[test]
fn job_and_cheat_flags_come_from_the_mods_catalog() {
    let c = Catalog::new(&defs());
    assert!(
        c.job_names.contains("steps")
            && c.job_names.contains("follow_me")
            && !c.job_names.contains("observe")
    );
    assert!(c.step_actions.iter().any(|s| s == "give"));
    let has = |v: Vec<Value>, n: &str| v.iter().any(|t| t["name"] == n);
    assert!(!has(c.claude_tools(false), "run_lua"));
    assert!(has(c.local_tools(true), "run_lua"));
    assert!(!has(c.local_tools(false), "run_lua"));
    // The model never sees the flags.
    assert!(!wire::stringify(&Value::Array(c.local_tools(true))).contains("\"job\""));
}

#[test]
fn a_call_starts_a_job_by_its_tool_or_by_its_action() {
    let tool = |name: &str, extra: Value| {
        let mut t = json!({"name": name, "description": "d", "input_schema": {"type": "object", "properties": {}}});
        t.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        t
    };
    let c = Catalog::new(&[
        tool("clear", json!({"job": true})),
        tool("blueprint", json!({"job_actions": ["build"]})),
        tool("defense", json!({"job_actions": ["arm", "artillery"]})),
        tool("observe", json!({})),
    ]);
    assert!(c.is_job("clear", &json!({})));
    assert!(!c.is_job("observe", &json!({"action": "build"})));
    assert!(!c.is_job("blueprint", &json!({"action": "list"})));
    assert!(!c.is_job("blueprint", &json!({})));
    assert!(c.is_job("blueprint", &json!({"action": "build", "name": "x"})));
    assert!(!c.is_job("defense", &json!({"action": "status"})));
    assert!(!c.is_job("defense", &json!({"action": "stow"})));
    assert!(c.is_job("defense", &json!({"action": "arm"})));
    assert!(c.is_job("defense", &json!({"action": "artillery"})));
    // The model never sees the flag.
    assert!(!wire::stringify(&Value::Array(c.local_tools(false))).contains("job_actions"));
}

#[test]
fn tool_input_validation() {
    let c = Catalog::new(&defs());
    assert_eq!(c.validate("walk_to", &json!({"x": 1, "y": 2})), None);
    assert!(
        c.validate("walk_to", &json!({"x": 1}))
            .unwrap()
            .contains("Missing y")
    );
    assert!(
        c.validate("mine", &json!({"name": "iron-ore", "count": 1.5}))
            .unwrap()
            .contains("whole number")
    );
    assert!(
        c.validate("observe", &json!({"radius": 500}))
            .unwrap()
            .contains("too large")
    );
    assert!(
        c.validate("observe", &json!({"other": 1}))
            .unwrap()
            .contains("Unknown argument")
    );
    assert!(
        c.validate("nope", &json!({}))
            .unwrap()
            .contains("Unknown tool")
    );
}
