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
    // Out of its range goes to the mod, which takes the nearest and says the range.
    assert_eq!(c.validate("observe", &json!({"radius": 500})), None);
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

/// The catalog the mod sends today (`test game` compares the snapshot with it).
fn mods_catalog() -> Vec<Value> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../xtask/src/suites/mod_catalog.json"
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

/// A value the schema accepts.
fn sample(field: &Value) -> Value {
    if let Some(first) = field["enum"].as_array().and_then(|e| e.first()) {
        return first.clone();
    }
    match field["type"].as_str().unwrap() {
        "string" => json!("a"),
        "boolean" => json!(true),
        "array" => Value::Array(vec![sample(&field["items"])]),
        "object" => Value::Object(required(field)),
        _ => field.get("minimum").cloned().unwrap_or(json!(1)),
    }
}

/// The arguments a schema can't do without.
fn required(schema: &Value) -> serde_json::Map<String, Value> {
    let names = schema["required"].as_array();
    (names.into_iter().flatten().filter_map(Value::as_str))
        .map(|k| (k.to_string(), sample(&schema["properties"][k])))
        .collect()
}

#[test]
fn every_argument_in_the_mods_catalog_is_accepted_as_its_own_schema_says() {
    let c = Catalog::new(&mods_catalog());
    let mut refused = vec![];
    for tool in mods_catalog() {
        let name = tool["name"].as_str().unwrap();
        let schema = &tool["input_schema"];
        for (key, field) in schema["properties"].as_object().into_iter().flatten() {
            let mut input = required(schema);
            input.insert(key.clone(), sample(field));
            // (A queued tool is a job tool, not any text.)
            if name == "queue" && key == "tool" {
                input.insert(key.clone(), json!("walk_to"));
            }
            if let Some(why) = c.validate(name, &Value::Object(input)) {
                refused.push(format!("{name}.{key}: {why}"));
            }
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
    assert_eq!(
        c.validate("drive", &json!({"vehicles": ["Ana", 2]}))
            .as_deref(),
        Some("vehicles entry 2 must be a text")
    );
}

#[test]
fn the_tools_the_app_names_are_in_the_mods_catalog_as_the_app_expects_them() {
    let c = Catalog::new(&mods_catalog());
    let jobs = [
        "walk_to",
        "follow_me",
        "mine",
        "place",
        "insert",
        "take",
        "give",
        "steps",
        "fortify",
    ];
    let others = [
        "observe",
        "find",
        "marks",
        "recipes",
        "items",
        "inventory",
        "research",
        "plan",
        "goal",
        "mine_patch",
        "stop",
        "remind_me",
        "craft",
        "memory",
        "queue",
    ];
    for name in jobs {
        assert!(
            c.find(name).is_some() && c.job_names.contains(name),
            "{name}"
        );
    }
    for name in others {
        assert!(
            c.find(name).is_some() && !c.job_names.contains(name),
            "{name}"
        );
    }
    for name in ["cheat_items", "run_lua"] {
        assert!(c.cheat_names.contains(name), "{name}");
    }
}

#[test]
fn the_mod_says_which_tools_only_read_and_whose_newest_answer_replaces_the_older() {
    let c = Catalog::new(&mods_catalog());
    let sorted = |names: &std::collections::HashSet<String>| {
        let mut all: Vec<&str> = names.iter().map(String::as_str).collect();
        all.sort();
        all.join(" ")
    };
    assert_eq!(
        sorted(&c.reads),
        "find inventory items marks observe plan recipes remind_me research"
    );
    assert_eq!(sorted(&c.latest), "inventory observe");
}

#[test]
fn an_argument_whose_schema_names_no_type_the_app_knows_is_left_to_the_mod() {
    let c = Catalog::new(&[
        json!({"name": "later", "input_schema": {"type": "object", "properties": {
            "enum": {"enum": ["a", "b"]},
            "either": {"anyOf": [{"type": "string"}, {"type": "integer"}]},
            "list": {"type": "array"},
            "new": {"type": "null"},
            "count": {"type": "integer"},
        }}}),
    ]);
    let input = json!({"enum": "a", "either": "x", "list": ["x", 2, {}], "new": null});
    assert_eq!(c.validate("later", &input), None);
    assert_eq!(
        c.validate("later", &json!({"count": "x"})).as_deref(),
        Some("count must be a number")
    );
}
