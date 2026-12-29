//! How a turn begins and how the conversation it is part of is seen (rewound.rs): the stamp of each turn, the older save found at a
//! poll, and the messages as the model is to see them.
use super::*;

/// A turn that has begun: its input is in the conversation.
#[derive(Clone, Debug)]
pub struct TurnStart {
    pub(super) input: String,
    /// What was appended to the conversation: the input, after the paragraph about an older save if one was due.
    pub(super) shown: String,
    pub(super) turn_start: usize,
}

impl TurnStart {
    /// The text of the turn's first message, as it stands in the conversation file.
    pub fn appended(&self) -> &str {
        &self.shown
    }
}

impl Agent {
    /// The synchronous start of a turn (what `run` does before its first await): the turn's records and its input
    /// appended to the conversation. The runner calls it, then notes that the conversation has the input.
    pub fn begin(&self, input: &str, record: TurnRecord) -> Result<TurnStart, String> {
        let turn_start = self.history_len();
        let before = {
            let s = self.st.borrow();
            (s.rewound.clone(), s.spoken.len(), s.done.len())
        };
        // (Each turn is stamped; one after an older save was found says so, once, before its input.)
        let first = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_secs() as i64);
        let mut shown = match self.st.borrow_mut().rewound.begin(turn_start, first) {
            Some(paragraph) => format!("{paragraph}\n\n{input}"),
            None => input.to_string(),
        };
        if let Some(calls) = self.unsaid_calls(turn_start) {
            shown = format!("{calls}\n\n{shown}");
        }
        // (The first input after a stop says it, whoever the model is.)
        let stopped = std::mem::take(&mut self.st.borrow_mut().stopped);
        if stopped {
            shown = format!("{STOP_NOTE}\n\n{shown}");
        }
        {
            let mut s = self.st.borrow_mut();
            // (Saved with the input: an app that stops now still knows it.)
            s.guest_open |= guests_words(input);
            s.jobs.again = record.again;
            for text in &record.spoken {
                s.spoken.push(Spoken {
                    at: turn_start,
                    text: text.clone(),
                });
            }
            for text in &record.done {
                s.done.push(Spoken {
                    at: turn_start,
                    text: text.clone(),
                });
            }
        }
        self.append(json!({"role": "user", "content": [{"type": "text", "text": shown}]}))
            .inspect_err(|_| {
                let mut s = self.st.borrow_mut();
                s.rewound = before.0;
                s.stopped = stopped;
                s.spoken.truncate(before.1);
                s.done.truncate(before.2);
            })?;
        Ok(TurnStart {
            input: input.to_string(),
            shown,
            turn_start,
        })
    }

    /// The model declined this turn: it isn't sent again.
    pub(super) fn leave_out(&self) {
        self.st.borrow_mut().rewound.declined();
        let _ = self.save();
    }

    /// The stamp of the turn the conversation's line of turns ends at, sent with every poll (rewound.rs).
    pub fn turn_stamp(&self) -> Option<i64> {
        self.st.borrow().rewound.stamp()
    }

    /// The answer to the poll that sent `sent`: `held` is what the save held. A save at another turn of this conversation than
    /// the app was at: the turns after it are left out from now on, a coding CLI's session (which saw them) is dropped, and the
    /// owner's log line is returned.
    pub fn turn_answered(&self, sent: Option<i64>, held: Option<i64>) -> Option<String> {
        let line = {
            let mut s = self.st.borrow_mut();
            let len = s.messages.len();
            s.rewound.answered(sent, held, len)?
        };
        self.st.borrow_mut().cli_sessions.clear();
        let _ = self.save();
        Some(line)
    }

    /// A coding CLI's sessions saw turns that didn't happen: none is resumed.
    pub fn forget_cli_sessions(&self) {
        self.st.borrow_mut().cli_sessions.clear();
        let _ = self.save();
    }

    /// The messages and the records of requests and finished jobs as the model is to see them (rewound.rs): what didn't happen
    /// because an older save was loaded is left out. Every request, summary and handoff is made from this, never from the file's.
    pub(super) fn seen(&self) -> (Vec<Value>, Vec<Spoken>, Vec<Spoken>) {
        let s = self.st.borrow();
        s.rewound.view(&s.messages, &s.spoken, &s.done)
    }
}
