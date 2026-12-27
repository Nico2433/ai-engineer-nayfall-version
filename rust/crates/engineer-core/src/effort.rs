//! Reasoning effort: the levels are the ones each backend says for each of its models, and `decide` is the one place that
//! says what is sent. The driver, the API requests, the window and the console all ask it.
use crate::config::EFFORTS;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

/// The listing of Claude's API (a CLI's is filed under `CliKind::as_str`).
pub const CLAUDE_API: &str = "claude-api";

#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub id: String,
    /// The backend's own description, when it gives one.
    pub hint: Option<String>,
}

/// What one model takes, in its backend's order. No levels: it has no choice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Levels {
    pub levels: Vec<Level>,
    /// The level it runs at when none is sent, where the backend says.
    pub default: Option<String>,
}

/// One backend's answer: model id ("" for the CLI's own default model) to what it takes.
pub type Listing = HashMap<String, Levels>;

#[derive(Default)]
struct Board {
    listings: HashMap<&'static str, Listing>,
    /// The values a CLI's own help accepts, for a model it doesn't list.
    accepted: HashMap<&'static str, Vec<String>>,
}

static BOARD: Mutex<Option<Board>> = Mutex::new(None);

fn board<T>(f: impl FnOnce(&mut Board) -> T) -> T {
    let mut held = BOARD.lock().unwrap_or_else(|e| e.into_inner());
    f(held.get_or_insert_with(Board::default))
}

/// Files a backend's listing; None: it has none (too old, or it never answered).
pub fn publish(backend: &'static str, listing: Option<Listing>) {
    board(|b| match listing {
        Some(l) => {
            b.listings.insert(backend, l);
        }
        None => {
            b.listings.remove(backend);
        }
    });
}

pub fn publish_accepted(backend: &'static str, values: Vec<String>) {
    board(|b| {
        b.accepted.insert(backend, values);
    });
}

/// What the model takes, as its backend last said; None: it hasn't said.
pub fn levels(backend: &str, model: &str) -> Option<Levels> {
    board(|b| b.listings.get(backend)?.get(model).cloned())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    /// The level to send; None: nothing, so the model runs at its default.
    pub level: Option<String>,
    /// Said once when the model's saved level isn't sent.
    pub line: Option<String>,
}

/// What is sent for `model` whose own saved level is `own`.
pub fn decide(backend: &str, model: &str, own: Option<&str>) -> Sent {
    let Some(own) = own else {
        return Sent {
            level: None,
            line: None,
        };
    };
    let takes = match levels(backend, model) {
        Some(l) => l.levels.iter().any(|x| x.id == own),
        // (Not listed, right after the start or offline: what was saved goes, as it was picked from this model's own
        // list; a backend that refuses it gets the turn without. Only a CLI whose help says otherwise is believed.)
        None => board(|b| {
            b.accepted
                .get(backend)
                .is_none_or(|values| values.iter().any(|v| v == own))
        }),
    };
    let name = if model.is_empty() {
        "The default model"
    } else {
        model
    };
    Sent {
        level: takes.then(|| own.to_string()),
        line: (!takes)
            .then(|| format!("{name} doesn't take the effort \"{own}\": it runs at its default.")),
    }
}

/// Whether `level` makes a model think long: above the middle of its own list, by place. With no list to place it in,
/// anything but the two every list starts with.
pub fn runs_long(backend: &str, model: &str, level: &str) -> bool {
    let listed = levels(backend, model).and_then(|l| {
        let at = l.levels.iter().position(|x| x.id == level)?;
        Some(at * 2 > l.levels.len() - 1)
    });
    listed.unwrap_or_else(|| !EFFORTS[..2].contains(&level))
}

/// Whether a backend's error is its refusal of the effort it was sent (OpenCode calls it a variant).
pub fn refuses(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    m.contains("variant unavailable")
        || (m.contains("effort")
            && [
                "invalid",
                "unsupported",
                "not support",
                "unknown",
                "not allowed",
            ]
            .iter()
            .any(|w| m.contains(w)))
}

/// The line said when it did.
pub fn refused_line(model: &str, level: &str) -> String {
    let name = if model.is_empty() {
        "The default model"
    } else {
        model
    };
    format!("{name} refused the effort \"{level}\": it runs at its default.")
}

/// A level's name as a setting may hold it.
pub fn is_level(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn level(id: &str, hint: Option<&str>) -> Option<Level> {
    is_level(id).then(|| Level {
        id: id.into(),
        hint: hint.map(|h| h.chars().take(200).collect()),
    })
}

fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// `codex debug models`.
pub fn parse_codex(text: &str) -> Option<Listing> {
    let value: Value = serde_json::from_str(text).ok()?;
    let mut said = false;
    let listing = array(&value["models"])
        .iter()
        .filter_map(|m| {
            said |= m["supported_reasoning_levels"].is_array();
            let levels = array(&m["supported_reasoning_levels"])
                .iter()
                .filter_map(|l| level(l["effort"].as_str()?, l["description"].as_str()))
                .collect();
            let default = m["default_reasoning_level"].as_str().map(String::from);
            Some((m["slug"].as_str()?.to_string(), Levels { levels, default }))
        })
        .collect();
    said.then_some(listing)
}

/// Claude Code's answer to the `initialize` request of its stream-json mode.
pub fn parse_claude_code(text: &str) -> Option<Listing> {
    let mut listing = Listing::new();
    let mut said = false;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        for m in array(&v["response"]["response"]["models"]) {
            said |= !m["supportsEffort"].is_null() || !m["supportedEffortLevels"].is_null();
            let levels = Levels {
                levels: array(&m["supportedEffortLevels"])
                    .iter()
                    .filter_map(|l| level(l.as_str()?, None))
                    .collect(),
                default: None,
            };
            if let Some(value) = m["value"].as_str() {
                let key = if value == "default" { "" } else { value };
                listing.insert(key.into(), levels.clone());
            }
            if let Some(full) = m["resolvedModel"].as_str() {
                listing.entry(full.into()).or_insert(levels);
            }
        }
    }
    said.then_some(listing)
}

/// The values `claude --help` says `--effort` takes: the list in brackets after it.
pub fn parse_claude_help(text: &str) -> Vec<String> {
    let Some((_, after)) = text.split_once("--effort") else {
        return Vec::new();
    };
    let Some(list) = after
        .split_once('(')
        .and_then(|(_, r)| r.split_once(')'))
        .map(|(l, _)| l)
    else {
        return Vec::new();
    };
    list.split(',')
        .map(str::trim)
        .filter(|v| is_level(v))
        .map(String::from)
        .collect()
}

/// Anthropic's `/v1/models`. Its levels are the keys of an object, which says no order: they go from less to more.
pub fn parse_claude_api(body: &Value) -> Option<Listing> {
    let mut said = false;
    let listing = array(&body["data"])
        .iter()
        .filter_map(|m| {
            let effort = m["capabilities"]["effort"].as_object();
            said |= effort.is_some();
            let mut levels: Vec<Level> = effort
                .into_iter()
                .flatten()
                .filter(|(_, v)| v["supported"] == true)
                .filter_map(|(k, _)| level(k, None))
                .collect();
            let rank = |id: &str| {
                let mut order = EFFORTS.iter().chain(&["xhigh", "max"]);
                order.position(|r| *r == id).unwrap_or(usize::MAX)
            };
            levels.sort_by_key(|l| rank(&l.id));
            let levels = Levels {
                levels,
                default: None,
            };
            Some((m["id"].as_str()?.to_string(), levels))
        })
        .collect();
    said.then_some(listing)
}

/// OpenCode's `/api/model`: each model's variants.
pub fn parse_opencode(body: &Value) -> Option<Listing> {
    let data = array(&body["data"]);
    (!data.is_empty()).then(|| {
        data.iter()
            .filter_map(|m| {
                let id = format!("{}/{}", m["providerID"].as_str()?, m["id"].as_str()?);
                let levels = Levels {
                    levels: array(&m["variants"])
                        .iter()
                        .filter_map(|v| level(v["id"].as_str()?, None))
                        .collect(),
                    default: None,
                };
                Some((id, levels))
            })
            .collect()
    })
}

#[cfg(test)]
mod tests;
