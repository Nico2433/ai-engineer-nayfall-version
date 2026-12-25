//! An older save of the game loaded under a running conversation: the one place that finds it out and the one that says which
//! turns didn't happen.
//!
//! The save says which turn it is at. Each turn gets a stamp (an integer that only grows in a conversation); the app sends the
//! stamp of the line's end with every `poll` and the mod, which keeps it per engineer in the save, answers with the value it held
//! BEFORE writing the new one. The same save, a pause or an app restart answer what was sent; another answer is a save that is
//! somewhere else in the conversation. Each turn is recorded in the conversation file as (message it began at, stamp, parent
//! stamp): the line of turns that really happened is what the stamp the save holds leads to, following the parents; every other
//! turn is "voided" in what the model is sent and summarized, computed each time, so loading the newer save again brings its
//! turns back. The file never loses a message. A turn cut in half by the save stays. A clear starts the records again (a stamp
//! is never below the clock's seconds, so one the mod still holds from before the clear never names a new turn, and a save
//! that holds one is older than every turn here). A save from before the conversation's first turn answers 0 (`NO_TURN`): none
//! of its turns happened. An answer without a stamp (no record of the engineer in the mod) changes nothing.
//! An old mod that answers no stamp: nothing is found out (the app and the mod are installed together).
use crate::handoff::Spoken;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

/// Turn records kept in the conversation file (the newest).
const KEPT: usize = 4000;

/// What the mod answers for a save that holds no stamp: it is from before the first turn.
const NO_TURN: i64 = 0;

/// What stands in the place of what happened after an older save was loaded.
pub const DIDNT_HAPPEN: &str =
    "(this didn't happen: an older save of the game was loaded afterwards)";

/// What stands in the place of a turn the model declined.
const DECLINED: &str = "(left out: the model declined to answer this)";

/// What the turn after an older save was found says, once.
const PARAGRAPH: &str = "[Older save] An older save of the game was loaded: the game is back at an earlier point of this conversation. Everything you did, saw or were asked after that point didn't happen, and those turns are left out below. Trust only what you see now, and do what your owner asks from here.";

#[derive(Clone, Debug, PartialEq)]
struct Turn {
    /// The message the turn began at.
    at: usize,
    stamp: i64,
    /// The stamp of the turn before it on its line (None: the first).
    parent: Option<i64>,
    /// The model declined it: a request that still holds it is declined too (Anthropic's docs, streaming refusals).
    declined: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rewound {
    /// Oldest first.
    turns: Vec<Turn>,
    /// The stamp the line of turns that happened ends at (None: no turn of the conversation happened in the game as it is).
    head: Option<i64>,
    /// What the mod holds as far as this app knows (None after a restart: the first answer is judged by the head).
    holds: Option<i64>,
    /// What the next input says once.
    notice: Option<String>,
}

impl Rewound {
    /// A clear starts the records again; what the mod holds stays known (it is still what the save has).
    pub fn clear(&mut self) {
        *self = Rewound {
            holds: self.holds,
            ..Rewound::default()
        };
    }

    /// The stamp to send with a poll: where the line of turns ends (none of them happened: the save is told so too).
    pub fn stamp(&self) -> Option<i64> {
        self.head.or((!self.turns.is_empty()).then_some(NO_TURN))
    }

    fn parent_of(&self, stamp: i64) -> Option<i64> {
        self.turns
            .iter()
            .find(|t| t.stamp == stamp)
            .and_then(|t| t.parent)
    }

    /// A turn begins at message `at` (`clock`: the clock's seconds: a stamp is never below it, so one a save holds from before a
    /// clear names no new turn). Its parent is the line's end. What the next input is to say about an older save found since, once.
    pub fn begin(&mut self, at: usize, clock: i64) -> Option<String> {
        let stamp = self
            .turns
            .iter()
            .map(|t| t.stamp)
            .max()
            .map_or(clock, |m| clock.max(m + 1));
        self.turns.push(Turn {
            at,
            stamp,
            parent: self.head,
            declined: false,
        });
        self.head = Some(stamp);
        // Over the limit the oldest records go, but only while they are on the line: the record of a turn that didn't happen, or was
        // declined, is what keeps its messages out of what the model is sent.
        if self.turns.len() > KEPT {
            let line = self.on_line();
            let extra = self
                .turns
                .iter()
                .take(self.turns.len() - KEPT)
                .take_while(|t| line.contains(&t.stamp) && !t.declined)
                .count();
            self.turns.drain(..extra);
        }
        self.notice.take()
    }

    /// The answer to a poll that sent `sent`: `held` is what the mod held before it (`len`: the conversation's messages). A save that holds another turn of this
    /// conversation than the app expected puts the line's end there: the line's log line (the paragraph waits for the next
    /// input). A stamp that names no turn here (a conversation cleared since, another save of the mod) changes nothing.
    pub fn answered(&mut self, sent: Option<i64>, held: Option<i64>, len: usize) -> Option<String> {
        let expected = match (self.holds, held) {
            (_, None) => true,
            (Some(m), Some(h)) => h == m,
            // After a restart: the line's end, or the turn before it when the app stopped between beginning a turn (its input is the
            // last message) and its first poll. (The first turn has none before it: what the save holds is from before it, 0 or
            // a stamp of the chat that was cleared.)
            (None, Some(h)) => self.head.is_none_or(|head| {
                h == head
                    || (self.parent_of(head).map_or(h < head, |p| p == h)
                        && self
                            .turns
                            .iter()
                            .any(|t| t.stamp == head && t.at + 1 == len))
            }),
        };
        // (No stamp answered, as for an engineer the mod has no record of: it holds what it did. Nothing sent: what it answered.)
        if held.is_some() {
            self.holds = sent.or(held);
        }
        let held = held.filter(|_| !expected)?;
        let oldest = self.turns.iter().map(|t| t.stamp).min();
        let held = if held == NO_TURN || self.turns.iter().any(|t| t.stamp == held) {
            held
        } else if oldest.is_some_and(|o| held < o) {
            // Older than every turn here (a save from before a clear or a switch, or before the records kept): none of them happened.
            NO_TURN
        } else {
            return None;
        };
        // (Nothing new to say when the line already ends there.)
        if (held == NO_TURN && self.head.is_none()) || Some(held) == self.head {
            return None;
        }
        // The newer save again with no turn between: the head is where the last turn left it, and nothing was said.
        if self.notice.is_some() && self.turns.last().is_some_and(|t| t.stamp == held) {
            self.head = Some(held);
            self.notice = None;
            return Some("the newer save was loaded again: the game is at the last turn of this conversation".to_string());
        }
        self.head = (held != NO_TURN).then_some(held);
        self.notice = Some(PARAGRAPH.to_string());
        Some("an older save was loaded: the game is at an earlier turn of this conversation; the turns after it are left out of what the model is sent (the file keeps them)".to_string())
    }

    /// Message `i` left the conversation (a mend): the turns after it began one message earlier.
    pub fn removed(&mut self, i: usize) {
        for t in &mut self.turns {
            t.at -= usize::from(t.at > i);
        }
    }

    /// The model declined the turn that is running: it stays in the file and is left out of what is sent.
    pub fn declined(&mut self) {
        if let Some(t) = self.turns.last_mut() {
            t.declined = true;
        }
    }

    /// The stamps of the turns on the line that ends at the head.
    fn on_line(&self) -> HashSet<i64> {
        let parents: HashMap<i64, Option<i64>> =
            self.turns.iter().map(|t| (t.stamp, t.parent)).collect();
        let mut line = HashSet::new();
        let mut at = self.head;
        while let Some(s) = at.filter(|s| line.insert(*s)) {
            at = parents.get(&s).copied().flatten();
        }
        line
    }

    /// The message ranges of the turns that are not on the line or were declined, with what stands in their place.
    fn stretches(&self, len: usize) -> Vec<(usize, usize, &'static str)> {
        let line = self.on_line();
        let out = |t: &Turn| t.declined || !line.contains(&t.stamp);
        if !self.turns.iter().any(out) {
            return vec![];
        }
        self.turns
            .iter()
            .enumerate()
            .filter(|(_, t)| out(t))
            .map(|(i, t)| {
                let end = self.turns.get(i + 1).map_or(len, |n| n.at);
                let why = if line.contains(&t.stamp) {
                    DECLINED
                } else {
                    DIDNT_HAPPEN
                };
                (t.at, end, why)
            })
            .collect()
    }

    /// `messages` and the records of requests and finished jobs as the model is to see them: what didn't happen is a plain "didn't
    /// happen" (a call keeps its result and its id, so pairs stay exact; no result is an error; no look, memory, event, failure,
    /// request, reasoning or compaction of it is left; no message is empty) and its records are gone. The same input always
    /// gives the same bytes.
    pub fn view(
        &self,
        messages: &[Value],
        spoken: &[Spoken],
        done: &[Spoken],
    ) -> (Vec<Value>, Vec<Spoken>, Vec<Spoken>) {
        let stretches = self.stretches(messages.len());
        let outside = |records: &[Spoken]| -> Vec<Spoken> {
            records
                .iter()
                .filter(|r| !stretches.iter().any(|(a, b, _)| *a <= r.at && r.at < *b))
                .cloned()
                .collect()
        };
        (voided(messages, &stretches), outside(spoken), outside(done))
    }

    /// What goes into the conversation file, nothing for a conversation that never had a turn recorded.
    pub fn save_into(&self, saved: &mut Map<String, Value>) {
        if self.turns.is_empty() {
            return;
        }
        saved.insert(
            "turns".into(),
            Value::Array(
                self.turns
                    .iter()
                    .map(|t| match t.declined {
                        true => json!([t.at, t.stamp, t.parent, true]),
                        false => json!([t.at, t.stamp, t.parent]),
                    })
                    .collect(),
            ),
        );
        saved.insert("line".into(), json!(self.head));
        if let Some(n) = &self.notice {
            saved.insert("notice".into(), json!(n));
        }
    }

    /// What the file holds, for `len` messages (a record that doesn't fit them is ignored, and with it the line).
    pub fn load_from(object: Option<&Map<String, Value>>, len: usize) -> Rewound {
        let get = |k: &str| object.and_then(|o| o.get(k));
        let turns: Vec<Turn> = get("turns")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        let p = p.as_array()?;
                        let at = p.first()?.as_u64()? as usize;
                        let stamp = p.get(1)?.as_i64()?;
                        (at < len).then(|| Turn {
                            at,
                            stamp,
                            parent: p.get(2).and_then(Value::as_i64),
                            declined: p.get(3) == Some(&json!(true)),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let last = turns.last().map(|t| t.stamp);
        let head = match get("line") {
            // (Saved so: the game is at a save from before the first turn.)
            Some(Value::Null) => None,
            Some(v) => v
                .as_i64()
                .filter(|h| turns.iter().any(|t| t.stamp == *h))
                .or(last),
            None => last,
        };
        Rewound {
            head,
            turns,
            holds: None,
            notice: get("notice").and_then(Value::as_str).map(String::from),
        }
    }
}

/// `messages` with the stretches (message ranges) made empty of what they said happened.
fn voided(messages: &[Value], stretches: &[(usize, usize, &str)]) -> Vec<Value> {
    let mut out = messages.to_vec();
    for (from, to, why) in stretches {
        for m in out.iter_mut().take(*to).skip(*from) {
            if m["content"].is_string() {
                m["content"] = json!(why);
                continue;
            }
            let Some(blocks) = m["content"].as_array() else {
                continue;
            };
            let mut blocks: Vec<Value> = blocks
                .iter()
                .filter_map(|b| match b["type"].as_str() {
                    Some("text") => Some(json!({"type": "text", "text": why})),
                    Some("tool_result") => Some(
                        json!({"type": "tool_result", "tool_use_id": b["tool_use_id"], "content": why}),
                    ),
                    Some("tool_use") => Some(
                        json!({"type": "tool_use", "id": b["id"], "name": b["name"], "input": {}}),
                    ),
                    // Its own reasoning (signed or not) and the API's summary of it: neither is of a turn that didn't happen.
                    Some("thinking" | "redacted_thinking" | "compaction") => None,
                    _ => Some(b.clone()),
                })
                .collect();
            if blocks.is_empty() {
                blocks.push(json!({"type": "text", "text": why}));
            }
            m["content"] = Value::Array(blocks);
        }
    }
    out
}
