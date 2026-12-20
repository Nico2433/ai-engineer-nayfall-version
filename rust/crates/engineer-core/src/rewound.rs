//! An older save of the game loaded under a running conversation. The conversation file never loses a message; what the
//! model is sent and what is summarized leave out the turns that came after the loaded save's game tick (they didn't happen),
//! and the turn that finds out says so once, plainly. Judged by the game tick each turn began at, kept in the conversation
//! file, so it works after a restart of the app too. A conversation is one save's (the file is named for the save): another game
//! or a new map has a conversation of its own, whose ticks are never compared with these; a clear starts the ticks again.
use crate::handoff::Spoken;
use crate::wire;
use serde_json::{Map, Value, json};

/// Game ticks a turn may begin before the last one's without that being an older save (a hiccup of the clock).
const SLACK: i64 = 30;
/// Turn ticks kept in the saved conversation (the newest).
const KEPT: usize = 600;

/// What stands in the place of what happened after an older save was loaded.
pub const DIDNT_HAPPEN: &str =
    "(this didn't happen: an older save of the game was loaded afterwards)";

/// A stretch of the conversation that didn't happen: messages `from..to`, the loaded save being at game tick `tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Older {
    pub from: usize,
    pub to: usize,
    pub tick: i64,
}

impl Older {
    pub fn to_value(self) -> Value {
        json!({"from": self.from, "to": self.to, "tick": self.tick})
    }

    pub fn from_value(v: &Value, len: usize) -> Option<Older> {
        let at = |k: &str| v.get(k).filter(|x| wire::is_integer(x))?.as_i64();
        let (from, to, tick) = (at("from")?, at("to")?, at("tick")?);
        (0 <= from && from <= to && to as usize <= len).then_some(Older {
            from: from as usize,
            to: to as usize,
            tick,
        })
    }
}

/// What the turn that found an older save out says, to the model and to the owner's log.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The paragraph put before the turn's input.
    pub paragraph: String,
    pub log: String,
}

/// The game tick each turn began at and the stretches that didn't happen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rewound {
    /// (the message a turn began at, the game tick it began at), oldest first.
    ticks: Vec<(usize, i64)>,
    older: Vec<Older>,
}

impl Rewound {
    pub fn clear(&mut self) {
        self.ticks.clear();
        self.older.clear();
    }

    /// A turn begins at message `turn_start` at game tick `now`. A tick below the last turn's means an older save was loaded: the
    /// turns after `now` didn't happen. Returns what to say when that is found out.
    pub fn begin(&mut self, turn_start: usize, now: i64) -> Option<Found> {
        let last = self.ticks.last().map(|(_, t)| *t);
        let mut found = None;
        if let Some(last) = last.filter(|l| now + SLACK < *l)
            && let Some(from) = self.ticks.iter().find(|(_, t)| *t > now).map(|(at, _)| *at)
        {
            self.older.push(Older {
                from,
                to: turn_start,
                tick: now,
            });
            // (The turns that came after it left no tick to compare with: the next older save is judged by the new ones.)
            self.ticks.retain(|(at, _)| *at < from);
            found = Some(Found {
                paragraph: format!(
                    "[Older save] An older save of the game was loaded (game tick {now}; you had reached tick {last}). Everything you did, saw or were asked after tick {now} didn't happen, and those turns are left out below. Trust only what you see now, and do what your owner asks from here."
                ),
                log: format!(
                    "an older save was loaded (tick {now}, the conversation had reached {last}): its later turns are left out of what the model is sent, the file keeps them"
                ),
            });
        }
        self.ticks.push((turn_start, now));
        found
    }

    /// `messages` and the records of requests and finished jobs as the model is to see them: what didn't happen is a plain "didn't
    /// happen" (a call keeps its result and its id, so pairs stay exact; no result is an error; no look, memory, event, failure
    /// or request of it is left) and its records are gone. The same input always gives the same bytes.
    pub fn view(
        &self,
        messages: &[Value],
        spoken: &[Spoken],
        done: &[Spoken],
    ) -> (Vec<Value>, Vec<Spoken>, Vec<Spoken>) {
        let outside = |records: &[Spoken]| -> Vec<Spoken> {
            records
                .iter()
                .filter(|r| !self.older.iter().any(|o| o.from <= r.at && r.at < o.to))
                .cloned()
                .collect()
        };
        (
            voided(messages, &self.older),
            outside(spoken),
            outside(done),
        )
    }

    /// What goes into the conversation file (`ticks`, `older`), nothing for a conversation that never had either.
    pub fn save_into(&self, saved: &mut Map<String, Value>) {
        if !self.ticks.is_empty() {
            let from = self.ticks.len().saturating_sub(KEPT);
            saved.insert(
                "ticks".into(),
                Value::Array(
                    self.ticks[from..]
                        .iter()
                        .map(|(a, t)| json!([a, t]))
                        .collect(),
                ),
            );
        }
        if !self.older.is_empty() {
            saved.insert(
                "older".into(),
                Value::Array(self.older.iter().map(|o| o.to_value()).collect()),
            );
        }
    }

    /// What the file holds, for `len` messages (a stretch that doesn't fit them is ignored).
    pub fn load_from(object: Option<&Map<String, Value>>, len: usize) -> Rewound {
        let list = |k: &str| object.and_then(|o| o.get(k)).and_then(Value::as_array);
        Rewound {
            ticks: list("ticks")
                .map(|a| {
                    a.iter()
                        .filter_map(|p| {
                            let p = p.as_array()?;
                            Some((p.first()?.as_u64()? as usize, p.get(1)?.as_i64()?))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            older: list("older")
                .map(|a| a.iter().filter_map(|v| Older::from_value(v, len)).collect())
                .unwrap_or_default(),
        }
    }
}

/// `messages` with the stretches in `older` made empty of what they said happened.
pub fn voided(messages: &[Value], older: &[Older]) -> Vec<Value> {
    let mut out = messages.to_vec();
    for o in older {
        for m in out.iter_mut().take(o.to).skip(o.from) {
            let Some(blocks) = m["content"].as_array() else {
                continue;
            };
            let blocks: Vec<Value> = blocks
                .iter()
                .map(|b| match b["type"].as_str() {
                    Some("text") => json!({"type": "text", "text": DIDNT_HAPPEN}),
                    Some("tool_result") => {
                        json!({"type": "tool_result", "tool_use_id": b["tool_use_id"], "content": DIDNT_HAPPEN})
                    }
                    Some("tool_use") => {
                        json!({"type": "tool_use", "id": b["id"], "name": b["name"], "input": {}})
                    }
                    _ => b.clone(),
                })
                .collect();
            m["content"] = Value::Array(blocks);
        }
    }
    out
}
