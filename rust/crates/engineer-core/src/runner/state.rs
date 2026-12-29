//! What a runner keeps across restarts: the store and the queued, awaited and in-flight work.
use super::*;

pub trait StateStore {
    fn load(&self) -> Option<Value>;
    fn save(&self, state: &Value) -> Result<(), String>;
}

pub struct FileStore(pub std::path::PathBuf);

impl FileStore {
    /// A saved state, if `text` is one.
    pub fn read(text: &str) -> Option<Value> {
        let state = wire::parse(text).ok()?;
        (state["after"].is_number() && state["autoTurns"].is_number()).then_some(state)
    }
}

impl StateStore for FileStore {
    fn load(&self) -> Option<Value> {
        FileStore::read(&crate::fsx::read_kept(&self.0).ok()??)
    }
    fn save(&self, state: &Value) -> Result<(), String> {
        crate::fsx::write_atomic(
            &self.0,
            wire::stringify(state).as_bytes(),
            crate::fsx::Mode::Private,
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct QueuedEvent {
    pub(super) text: String,
    /// Whether the event starts a turn on its own (others wait for the next turn).
    pub(super) wake: bool,
    pub(super) routine: bool,
    /// A finished job or goal, by name.
    pub(super) done: Option<String>,
    /// A failed job that is still under way in the game (the mod's `again`).
    pub(super) again: bool,
}

impl QueuedEvent {
    pub(super) fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("text".into(), json!(self.text));
        m.insert("wake".into(), json!(self.wake));
        m.insert("routine".into(), json!(self.routine));
        if let Some(d) = &self.done {
            m.insert("done".into(), json!(d));
        }
        if self.again {
            m.insert("again".into(), json!(true));
        }
        Value::Object(m)
    }
    pub(super) fn from_value(v: &Value) -> Option<QueuedEvent> {
        Some(QueuedEvent {
            text: v["text"].as_str()?.into(),
            wake: v["wake"] == true,
            routine: v["routine"] == true,
            done: v["done"].as_str().map(String::from),
            again: v["again"] == true,
        })
    }
}

/// Events kept while no turn takes them; the older ones are only counted.
const EVENTS_KEPT: usize = 40;

/// The words of a turn cut by the app, not by a player: the model is told and looks again.
pub(super) fn cut_off_event(text: &str) -> QueuedEvent {
    QueuedEvent {
        text: text.into(),
        wake: true,
        routine: false,
        done: None,
        again: false,
    }
}

/// One more event in the queue.
pub(super) fn queue_event(events: &mut Vec<QueuedEvent>, event: QueuedEvent) {
    const LEFT_OUT: &str = "left_out: ";
    events.push(event);
    // Hours of keep-busy research between owner messages: only the latest few are news.
    let research = |e: &QueuedEvent| e.text.starts_with("research_finished");
    if events.iter().filter(|e| research(e)).count() > 3
        && let Some(oldest) = events.iter().position(research)
    {
        events.remove(oldest);
    }
    let counted = events[0].text.strip_prefix(LEFT_OUT).map(|t| {
        let n = t.split(' ').next().and_then(|n| n.parse::<usize>().ok());
        n.unwrap_or(0)
    });
    let head = usize::from(counted.is_some());
    let over = events.len().saturating_sub(EVENTS_KEPT + head);
    if over == 0 {
        return;
    }
    let wake = events[..head + over].iter().any(|e| e.wake);
    let line = QueuedEvent {
        text: format!(
            "{LEFT_OUT}{} older events (nothing took them for a while; look before you rely on what came before)",
            counted.unwrap_or(0) + over
        ),
        wake,
        routine: false,
        done: None,
        again: false,
    };
    events.splice(..head + over, [line]);
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Awaiting {
    pub(super) at: usize,
    pub(super) hash: String,
    pub(super) tick: i64,
    pub(super) resumed: bool,
}

impl Awaiting {
    pub(super) fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("at".into(), json!(self.at));
        m.insert("hash".into(), json!(self.hash));
        m.insert("tick".into(), json!(self.tick));
        if self.resumed {
            m.insert("resumed".into(), json!(true));
        }
        Value::Object(m)
    }
}

pub(super) struct InFlight {
    pub(super) messages: Vec<String>,
    pub(super) events: Vec<QueuedEvent>,
}

impl Runner {
    pub(super) fn state_value(&self) -> Value {
        let i = self.inner.borrow();
        let mut messages: Vec<String> = i
            .in_flight
            .as_ref()
            .map(|f| f.messages.clone())
            .unwrap_or_default();
        messages.extend(i.messages.iter().cloned());
        let mut events: Vec<QueuedEvent> = i
            .in_flight
            .as_ref()
            .map(|f| f.events.clone())
            .unwrap_or_default();
        events.extend(i.events.iter().cloned());
        let mut m = Map::new();
        m.insert("after".into(), json!(i.after));
        m.insert("autoTurns".into(), json!(i.auto_turns));
        m.insert("spent".into(), wire::num(i.spent));
        m.insert("keepBusy".into(), json!(i.keep_busy));
        if let Some(g) = i.clear_gen {
            m.insert("clearGen".into(), json!(g));
        }
        // (Asked for and not written yet: the next run makes it.)
        if i.reset_pending {
            m.insert("clearing".into(), json!(true));
        }
        if let Some(n) = &i.name {
            m.insert("name".into(), json!(n));
        }
        if let Some(w) = &i.world_told {
            m.insert("world".into(), json!(w));
        }
        if i.owner_asked_last {
            m.insert("ownerAsked".into(), json!(true));
        }
        if let Some(a) = &i.awaiting {
            m.insert("awaiting".into(), a.to_value());
        }
        if !i.unsaid.is_empty() {
            m.insert("unsaid".into(), json!(i.unsaid));
        }
        if !messages.is_empty() || !events.is_empty() {
            m.insert("queued".into(), json!({"messages": messages, "events": events.iter().map(QueuedEvent::to_value).collect::<Vec<_>>(), "tick": i.last_tick}));
        }
        Value::Object(m)
    }

    pub(super) fn save_state(&self) -> Result<(), String> {
        let state = self.state_value();
        let text = wire::stringify(&state);
        if text == self.inner.borrow().saved_state {
            return Ok(());
        }
        if let Some(s) = &self.store {
            s.save(&state)?;
        }
        self.inner.borrow_mut().saved_state = text;
        Ok(())
    }
}
