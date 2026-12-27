//! What the running app tells whoever is watching: the console prints it, the desktop window shows it. One sink for
//! the process (set once by the front end); without one a line is only printed: the log file is the front end's to write.
use engineer_core::config::ConfigOptions;
use std::sync::{Arc, RwLock};

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A line for the log (what the console prints).
    Log(String),
    /// Looking for the game's RCON.
    Connecting,
    /// The game can't be reached at `target` (host:port) yet; `stale`: Factorio still listens on 127.0.0.1, not there.
    Waiting {
        target: String,
        /// What was found there.
        why: String,
        stale: Option<String>,
    },
    Connected {
        host: String,
        port: i64,
    },
    /// The game connection was lost (and will be tried again).
    Disconnected {
        why: String,
        no_mod: bool,
    },
    /// The code to type in Factorio to pair.
    PairingCode(String),
    /// The game let this app go (in game, or the owner's Unpair): no engineers; a new code follows by itself.
    Unpaired,
    Paired {
        owner: String,
        save: String,
    },
    /// What the engineer says it is doing.
    Doing(String),
    /// What each engineer is doing, when anything changed (empty: none are hosted).
    Engineers(Vec<EngineerRow>),
    /// The run can't go on without the owner (a rejected RCON password, a mod of another protocol).
    Fatal(String),
}

/// Where an engineer is in its work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineerState {
    /// Between turns.
    Idle,
    /// In a turn (the model is working or a tool is running).
    Busy,
    /// In a turn, its request waiting for the model server because another engineer's holds the slot.
    Waiting,
}

/// One engineer as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineerRow {
    pub id: i64,
    /// Its place in its owner's roster (#1 is the first).
    pub number: i64,
    pub name: String,
    pub state: EngineerState,
    /// What it says it is doing.
    pub doing: String,
    /// The model it runs on (its name in the app's list and its label), whether the choice is its own (else it follows the app's
    /// default) and the one it is switching to.
    pub model: String,
    pub model_label: String,
    pub own_model: bool,
    pub switching: Option<String>,
}

/// An engineer's name as the app's lines and rows carry it. The name is the owner's text from the game: whatever could be
/// taken for the label's own punctuation (parentheses, so no ` (id 9): ` can be written into a name), a line break or any control
/// character is dropped, spaces are collapsed and it is cut at 40 characters. Never empty.
pub fn clean_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '(' && *c != ')')
        .collect();
    let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let kept: String = kept.chars().take(40).collect();
    if kept.is_empty() {
        "Engineer".into()
    } else {
        kept
    }
}

/// The label a hosted engineer's lines carry when it has siblings: `#2 Beta (id 21): `. The name is cleaned (`clean_name`), so
/// the label has exactly one `(id N): ` and it is this engineer's.
pub fn label(number: i64, name: &str, id: i64) -> String {
    format!("#{number} {} (id {id}): ", clean_name(name))
}

/// A line without its engineer's label (the plain line the rest of the app knows how to read), and the label's `(number, id)`.
pub fn split_label(line: &str) -> (Option<(i64, i64)>, &str) {
    let Some(rest) = line.strip_prefix('#') else {
        return (None, line);
    };
    let Some((number, rest)) = rest.split_once(' ') else {
        return (None, line);
    };
    let Ok(number) = number.parse::<i64>() else {
        return (None, line);
    };
    // The id is read where `label` puts it: the first ` (id <digits>): ` (names can't hold a parenthesis).
    let Some((_, after)) = rest.split_once(" (id ") else {
        return (None, line);
    };
    let Some((id, tail)) = after.split_once("): ") else {
        return (None, line);
    };
    match id.parse::<i64>() {
        Ok(n) if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) => {
            (Some((number, n)), tail)
        }
        _ => (None, line),
    }
}

pub type Sink = Arc<dyn Fn(&Event) + Send + Sync>;

static SINK: RwLock<Option<Sink>> = RwLock::new(None);

pub fn set_sink(sink: Option<Sink>) {
    *SINK.write().unwrap() = sink;
}

pub fn emit(event: Event) {
    let sink = SINK.read().unwrap().clone();
    match sink {
        Some(s) => s(&event),
        None => print(&event),
    }
}

pub fn log(line: &str) {
    emit(Event::Log(line.to_string()));
}

/// `[hh:mm:ss] line`, as the console prints it and the log file keeps it.
pub fn stamped(line: &str) -> String {
    format!("[{}] {line}", chrono::Local::now().format("%H:%M:%S"))
}

/// The console's way: print, and keep the line in the log file (it holds nothing the owner doesn't see here).
pub fn console_sink(event: &Event) {
    if let Event::Log(line) = event {
        engineer_core::applog::append(&ConfigOptions::default(), &stamped(line));
    }
    print(event);
}

fn print(event: &Event) {
    match event {
        Event::Log(line) => println!("{}", stamped(line)),
        Event::PairingCode(code) => println!(
            "\n  In Factorio, type:   /ai-pair {code}   (the host can type just /ai-pair while alone in the game)\n"
        ),
        _ => {}
    }
}
