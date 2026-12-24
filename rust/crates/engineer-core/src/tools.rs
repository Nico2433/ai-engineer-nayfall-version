//! The mod's tool catalog and input validation.
use crate::wire;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

pub type ToolOutcome = Result<ToolResult, String>;

#[derive(Clone, Debug, PartialEq)]
pub enum ToolResult {
    Ok(Value),
    Err(String),
}

pub(crate) fn unknown_tool(name: &str) -> String {
    format!("Unknown tool {name}")
}

/// The tools the mod offers, as it described them when the app connected.
#[derive(Clone, Debug)]
pub struct Catalog {
    /// Tools for every model (no cheats), in the mod's order.
    pub tools: Vec<Value>,
    pub cheats: Vec<Value>,
    /// Tools that start a job in the game. Only one job runs at a time.
    pub job_names: HashSet<String>,
    /// Tools that start a job only for some of their `action`s (blueprint build, defense arm).
    pub job_actions: HashMap<String, HashSet<String>>,
    pub cheat_names: HashSet<String>,
    /// Tools the mod marks `reads`: they change nothing, so a job that failed fails the same way after them.
    pub reads: HashSet<String>,
    /// Tools the mod marks `latest`: a newer call's answer replaces an older one.
    pub latest: HashSet<String>,
    /// Jobs a `steps` job can chain, from the steps schema.
    pub step_actions: Vec<String>,
}

fn for_model(t: &Value) -> Value {
    json!({"name": t["name"], "description": t["description"], "input_schema": t["input_schema"]})
}

/// Whether a tool's result says a job began: `started` as text (the mod says so for every job it starts; `false` or nothing
/// when none did). The one owner of "the turn ends and waits for the job's event".
pub fn started_job(result: &Value) -> bool {
    result["started"].is_string()
}

fn name_of(t: &Value) -> &str {
    t["name"].as_str().unwrap_or("")
}

impl Catalog {
    pub fn new(defs: &[Value]) -> Catalog {
        let all: Vec<Value> = defs.iter().map(wire::canonical).collect();
        let flag = |t: &Value, k: &str| {
            t.get(k)
                .is_some_and(|v| !v.is_null() && v != &Value::Bool(false))
        };
        let tools: Vec<Value> = all.iter().filter(|t| !flag(t, "cheat")).cloned().collect();
        let cheats: Vec<Value> = all.iter().filter(|t| flag(t, "cheat")).cloned().collect();
        let job_names = all
            .iter()
            .filter(|t| flag(t, "job"))
            .map(|t| name_of(t).to_string())
            .collect();
        let job_actions = all
            .iter()
            .filter_map(|t| {
                let actions: HashSet<String> = t["job_actions"]
                    .as_array()?
                    .iter()
                    .filter_map(|a| a.as_str().map(String::from))
                    .collect();
                Some((name_of(t).to_string(), actions))
            })
            .collect();
        let marked = |k: &str| -> HashSet<String> {
            all.iter()
                .filter(|t| flag(t, k))
                .map(|t| name_of(t).to_string())
                .collect()
        };
        let cheat_names = cheats.iter().map(|t| name_of(t).to_string()).collect();
        let step_actions = all
            .iter()
            .find(|t| name_of(t) == "steps")
            .and_then(|t| {
                t["input_schema"]["properties"]["steps"]["items"]["properties"]["action"]["enum"]
                    .as_array()
                    .cloned()
            })
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        Catalog {
            tools,
            cheats,
            job_names,
            job_actions,
            cheat_names,
            reads: marked("reads"),
            latest: marked("latest"),
            step_actions,
        }
    }

    /// Whether this call may start a job: a job tool, or a tool whose `action` is one of its job actions. Used to refuse a second
    /// job in one reply; whether one did start is the mod's to say (`started_job`).
    pub fn is_job(&self, name: &str, input: &Value) -> bool {
        self.job_names.contains(name)
            || input["action"].as_str().is_some_and(|action| {
                self.job_actions
                    .get(name)
                    .is_some_and(|actions| actions.contains(action))
            })
    }

    /// The non-cheat tools for Claude, with eager input streaming.
    pub fn claude_tools(&self, cheats: bool) -> Vec<Value> {
        self.offered(cheats)
            .map(|t| {
                let mut v = for_model(t);
                v["eager_input_streaming"] = Value::Bool(true);
                v
            })
            .collect()
    }

    /// The tools for a local model, with the cheats when the owner allowed them.
    pub fn local_tools(&self, cheats: bool) -> Vec<Value> {
        self.offered(cheats).map(for_model).collect()
    }

    fn offered(&self, cheats: bool) -> impl Iterator<Item = &Value> {
        self.tools.iter().chain(if cheats {
            self.cheats.iter()
        } else {
            [].iter()
        })
    }

    /// This catalog without the tools named (not offered to the model; the full one still validates a call).
    pub fn hiding(&self, names: &HashSet<String>) -> Catalog {
        if names.is_empty() {
            return self.clone();
        }
        let mut view = self.clone();
        view.tools.retain(|t| !names.contains(name_of(t)));
        view
    }

    pub fn find(&self, name: &str) -> Option<&Value> {
        self.tools
            .iter()
            .find(|t| name_of(t) == name)
            .or_else(|| self.cheats.iter().find(|t| name_of(t) == name))
    }

    /// Check tool input against its schema (types, required, bounds). Returns an error or None.
    pub fn validate(&self, name: &str, input: &Value) -> Option<String> {
        let Some(tool) = self.find(name) else {
            return Some(unknown_tool(name));
        };
        let Some(values) = input.as_object() else {
            return Some("Input must be an object".into());
        };
        let schema = &tool["input_schema"];
        if let Some(required) = schema["required"].as_array() {
            for key in required.iter().filter_map(Value::as_str) {
                if values.get(key).is_none() {
                    return Some(format!("Missing {key}"));
                }
            }
        }
        for (key, value) in values {
            let Some(field) = schema["properties"].get(key) else {
                return Some(format!("Unknown argument {key}"));
            };
            let invalid = if name == "steps" && key == "steps" {
                self.check_list(key, value, field)
                    .or_else(|| self.check_steps(value))
            } else {
                self.check_value(key, value, field)
            };
            if invalid.is_some() {
                return invalid;
            }
        }
        // A queued task's arguments are checked now against the tool it will run, not when its turn comes.
        if name == "queue"
            && let Some(tool) = values.get("tool").and_then(Value::as_str)
        {
            if !self.job_names.contains(tool) || tool == "follow_me" {
                return Some(format!("tool: {tool} isn't a job tool that can be queued"));
            }
            let args = values
                .get("args")
                .filter(|a| !a.is_null())
                .cloned()
                .unwrap_or_else(|| json!({}));
            if let Some(invalid) = self.validate(tool, &args) {
                return Some(format!("args for {tool}: {invalid}"));
            }
        }
        None
    }

    fn check_list(&self, key: &str, value: &Value, field: &Value) -> Option<String> {
        let Some(list) = value.as_array() else {
            return Some(format!("{key} must be a list"));
        };
        let (min, max) = (
            field.get("minItems").and_then(Value::as_f64),
            field.get("maxItems").and_then(Value::as_f64),
        );
        if min.is_some_and(|m| (list.len() as f64) < m)
            || max.is_some_and(|m| (list.len() as f64) > m)
        {
            return Some(format!(
                "{key} must have {} to {} entries",
                wire::show(field.get("minItems")),
                wire::show(field.get("maxItems"))
            ));
        }
        None
    }

    /// Each step is checked against the schema of the tool it names.
    fn check_steps(&self, value: &Value) -> Option<String> {
        let list = value.as_array()?;
        for (i, step) in list.iter().enumerate() {
            let Some(step) = step.as_object() else {
                return Some(format!("step {} must be an object", i + 1));
            };
            let action = step.get("action").and_then(Value::as_str);
            let listed = action.is_some_and(|a| self.step_actions.iter().any(|s| s == a));
            if !listed {
                return Some(format!(
                    "step {}: action must be one of {}",
                    i + 1,
                    self.step_actions.join(", ")
                ));
            }
            let action = action.unwrap();
            let rest: Map<String, Value> = step
                .iter()
                .filter(|(k, _)| *k != "action")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if let Some(invalid) = self.validate(action, &Value::Object(rest)) {
                return Some(format!("step {} ({action}): {invalid}", i + 1));
            }
        }
        None
    }

    /// One value against its schema. `key`: what a message calls it.
    fn check_value(&self, key: &str, value: &Value, field: &Value) -> Option<String> {
        match field["type"].as_str().unwrap_or("") {
            "array" => {
                if let Some(invalid) = self.check_list(key, value, field) {
                    return Some(invalid);
                }
                for (i, entry) in value.as_array()?.iter().enumerate() {
                    let label = format!("{key} entry {}", i + 1);
                    if let Some(invalid) = self.check_value(&label, entry, &field["items"]) {
                        return Some(invalid);
                    }
                }
            }
            "string" => {
                let max = field
                    .get("maxLength")
                    .and_then(Value::as_f64)
                    .unwrap_or(100.0);
                let Some(s) = value.as_str().filter(|s| wire::len(s) >= 1) else {
                    return Some(format!("{key} must be a text"));
                };
                if wire::len(s) as f64 > max {
                    return Some(format!(
                        "{key} must be at most {} characters",
                        wire::show(field.get("maxLength").or(Some(&json!(100))))
                    ));
                }
            }
            "object" => {
                if !value.is_object() {
                    return Some(format!("{key} must be an object"));
                }
            }
            "boolean" => {
                if !value.is_boolean() {
                    return Some(format!("{key} must be true or false"));
                }
            }
            kind @ ("number" | "integer") => {
                let Some(n) = value.as_f64().filter(|f| f.is_finite()) else {
                    return Some(format!("{key} must be a number"));
                };
                if kind == "integer" && !wire::is_integer(value) {
                    return Some(format!("{key} must be a whole number"));
                }
                if field
                    .get("minimum")
                    .and_then(Value::as_f64)
                    .is_some_and(|m| n < m)
                {
                    return Some(format!("{key} is too small"));
                }
                if field
                    .get("maximum")
                    .and_then(Value::as_f64)
                    .is_some_and(|m| n > m)
                {
                    return Some(format!("{key} is too large"));
                }
            }
            // No type, or one the app doesn't know: the mod checks it.
            _ => {}
        }
        None
    }
}

/// How the result of a tool call the game never answered begins.
pub(crate) const NO_ANSWER: &str = "The game didn't respond";

/// What a model is told when a tool call got no answer: the game may have run it.
pub(crate) fn no_answer(why: &str) -> String {
    format!(
        "{NO_ANSWER}: {why}. It may have run: check with observe or goal status before repeating it."
    )
}
