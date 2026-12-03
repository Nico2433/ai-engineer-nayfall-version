//! What the running app tells whoever is watching: the console prints it, the desktop window shows it. One sink for
//! the process (set once by the front end); without one, the console's: print the line and keep it in the log file.
use engineer_core::config::ConfigOptions;
use std::sync::{Arc, RwLock};

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A line for the log (what the console prints).
    Log(String),
    /// Looking for the game's RCON.
    Connecting,
    Connected {
        host: String,
        port: i64,
    },
    /// The game connection was lost (and will be tried again).
    Disconnected(String),
    /// The code to type in Factorio to pair.
    PairingCode(String),
    Paired {
        owner: String,
        save: String,
    },
    /// What the engineer says it is doing.
    Doing(String),
    /// The run can't go on without the owner (a rejected RCON password, a mod of another protocol).
    Fatal(String),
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
        None => console_sink(&event),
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
    match event {
        Event::Log(line) => {
            let text = stamped(line);
            println!("{text}");
            engineer_core::applog::append(&ConfigOptions::default(), &text);
        }
        Event::PairingCode(code) => println!(
            "\n  In Factorio, type:   /ai-pair {code}   (an admin, like the game's host, can type just /ai-pair)\n"
        ),
        _ => {}
    }
}
