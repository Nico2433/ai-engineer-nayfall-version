//! What the window shows and asks for, as plain data: `ViewState` (everything a page draws, kept up to date by the core's
//! events and updates) and `Action` (what the owner asked; the core does it). No egui here, so the rules about state
//! are tested without a window.
use ai_engineer::commands::{Overview, ServerInput, WizardInput};
use ai_engineer::events::Event;
use engineer_core::credentials::Slot;
use engineer_core::settings::UpdatePolicy;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Status,
    Model,
    Settings,
    Logs,
}

/// Which lines of the log the Logs page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LogFilter {
    /// Everything, in order, each engineer's lines tagged.
    #[default]
    All,
    /// The app's own lines (model switches, pairing, updates): no engineer's.
    General,
    /// One engineer's lines, by id.
    Engineer(i64),
}

/// A log line taken apart: its `[hh:mm:ss] ` stamp, the engineer's `#n name (id n): ` label, and the rest.
#[derive(Debug, PartialEq)]
pub struct LineParts<'a> {
    pub stamp: &'a str,
    pub label: &'a str,
    pub engineer: Option<(i64, i64, &'a str)>,
    pub rest: &'a str,
}

pub fn parts_of(line: &str) -> LineParts<'_> {
    let (stamp, after) = match line.strip_prefix('[').and_then(|r| r.split_once("] ")) {
        Some((t, rest)) if t.len() <= 12 && t.chars().all(|c| c.is_ascii_digit() || c == ':') => {
            (&line[..t.len() + 3], rest)
        }
        _ => ("", line),
    };
    let (who, rest) = ai_engineer::events::split_label(after);
    match who {
        Some((number, id)) => {
            let label = &after[..after.len() - rest.len()];
            // `#n name (id n): `: the name is between the number and the `(id`.
            let name = label
                .split_once(' ')
                .and_then(|(_, r)| r.rsplit_once(" (id "))
                .map(|(n, _)| n)
                .unwrap_or("");
            LineParts {
                stamp,
                label,
                engineer: Some((number, id, name)),
                rest,
            }
        }
        None => LineParts {
            stamp,
            label: "",
            engineer: None,
            rest: after,
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RunState {
    Stopped,
    /// Started, not paired yet.
    Starting,
    Running,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GameLink {
    Disconnected,
    Waiting,
    Connected { host: String, port: i64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub time: String,
    pub text: String,
    /// It says the game has no mod: it stays while the app connects again and again, until a game has one.
    pub no_mod: bool,
}

/// One answer to something the owner did.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub ok: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Which of the wizard's cards it belongs to.
    pub kind: crate::wizard::BrainKind,
    pub label: String,
    pub present: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewState {
    pub version: String,
    pub run: RunState,
    pub game: GameLink,
    /// While the game can't be reached: the address tried, and what is known of why.
    pub waiting: Option<(String, String, Option<String>)>,
    pub paired: Option<String>,
    pub pairing_code: Option<String>,
    pub doing: Option<String>,
    /// Each hosted engineer: its id, name and whether it is busy, waiting for the model or idle.
    pub engineers: Vec<ai_engineer::events::EngineerRow>,
    pub error: Option<Banner>,
    /// The last five things that happened (newest last).
    pub activity: Vec<String>,
    pub overview: Overview,
    pub logs: Vec<String>,
    pub notice: Option<Notice>,
    /// A tray host is there: closing the window hides it instead of minimizing.
    pub tray_host: bool,
    /// What the machine has (Ollama, llama-server, the coding CLIs): shown as chips on Model & keys.
    pub found: Vec<Found>,
    /// Factorio's own RCON settings, found in its config.ini (host, port).
    pub factorio: Option<FactorioFound>,
    /// Something is being done (a key check, a save): said instead of freezing.
    pub busy: Option<String>,
    pub update: Option<String>,
    /// When the release check last ran (for "checked N min ago").
    pub update_checked: Option<std::time::Instant>,
    pub self_update: SelfUpdate,
    /// The Factorio mod in the mods folder against the one this app ships (None: not looked at yet).
    pub mod_status: Option<engineer_core::modinstall::Status>,
    /// OpenCode in its own home: installed, the providers signed in to there, whether a terminal can be opened for sign-in.
    pub opencode: OpenCodeInfo,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenCodeInfo {
    pub installed: bool,
    /// Signed in to in OpenCode's own home: (id, name).
    pub signed: Vec<(String, String)>,
    pub has_terminal: bool,
    /// What OpenCode can sign in to (asked on request: it takes a few seconds).
    pub integrations: Vec<ai_engineer::opencode_api::Integration>,
}

/// A secret on its way to the core: never shown, even by `{:?}`.
#[derive(Clone, PartialEq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret(..)")
    }
}

/// What the updater knows (Settings > App & updates).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelfUpdate {
    /// Why this copy can't update itself (not a one-file install, or no update key yet).
    pub off: Option<String>,
    /// The newer version GitHub offers.
    pub available: Option<String>,
    /// An AppImage update was saved here (the new file's path): offer to restart into it.
    pub restart: Option<std::path::PathBuf>,
}

#[derive(Clone, PartialEq)]
pub struct FactorioFound {
    pub source: String,
    pub path: String,
    pub host: String,
    pub port: i64,
    /// Factorio's own RCON password, kept only for the wizard's and Settings' "Use these" (never shown, never printed).
    pub password: String,
}

impl std::fmt::Debug for FactorioFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "FactorioFound({}, {}:{})",
            self.source, self.host, self.port
        )
    }
}

pub const ACTIVITY_SHOWN: usize = 5;
const ACTIVITY_KEPT: usize = 50;

impl ViewState {
    pub fn new(version: &str, overview: Overview) -> ViewState {
        ViewState {
            version: version.into(),
            run: RunState::Stopped,
            game: GameLink::Disconnected,
            waiting: None,
            paired: None,
            pairing_code: None,
            doing: None,
            engineers: vec![],
            error: None,
            activity: vec![],
            overview,
            logs: vec![],
            notice: None,
            tray_host: false,
            found: vec![],
            factorio: None,
            busy: None,
            update: None,
            update_checked: None,
            self_update: SelfUpdate::default(),
            mod_status: None,
            opencode: OpenCodeInfo::default(),
        }
    }

    /// What the core says as the app runs (one place decides what each event changes).
    pub fn apply(&mut self, event: &Event, now: &str) {
        match event {
            Event::Log(line) => {
                // What happened, for "Recent activity": the connection chatter and bookkeeping aren't actions. (A line of an
                // engineer with siblings carries its `#n name (id n):` label, which stays in the activity but isn't read.)
                let (_, plain) = ai_engineer::events::split_label(line);
                let quiet = plain.starts_with("Connected to")
                    || plain.starts_with("Waiting for Factorio")
                    || plain.starts_with("Lost the game")
                    || plain.starts_with("  turn took")
                    || plain.starts_with("  cost about")
                    || plain.starts_with("===");
                if !quiet && !line.trim().is_empty() {
                    self.activity.push(line.trim().to_string());
                    if self.activity.len() > ACTIVITY_KEPT {
                        self.activity.remove(0);
                    }
                }
                if let Some(rest) = plain.strip_prefix("error: ") {
                    self.error = Some(Banner {
                        time: now.into(),
                        text: rest.trim().to_string(),
                        no_mod: false,
                    });
                }
            }
            Event::Connecting => {
                self.game = GameLink::Waiting;
                self.nobody();
                if self.run == RunState::Stopped {
                    self.run = RunState::Starting;
                }
            }
            Event::Waiting { target, why, stale } => {
                self.waiting = Some((target.clone(), why.clone(), stale.clone()));
            }
            Event::Connected { host, port } => {
                self.waiting = None;
                self.game = GameLink::Connected {
                    host: host.clone(),
                    port: *port,
                };
                // (A game without the mod is connected to again every few seconds: its banner stays until the app is paired.)
                if !self.error.as_ref().is_some_and(|b| b.no_mod) {
                    self.error = None;
                }
            }
            Event::Disconnected { why, no_mod } => {
                self.game = GameLink::Waiting;
                self.nobody();
                self.error = Some(Banner {
                    time: now.into(),
                    text: if *no_mod {
                        format!("Connected to Factorio, but {why}.")
                    } else {
                        format!("Lost the game connection: {why}. Trying again.")
                    },
                    no_mod: *no_mod,
                });
            }
            Event::PairingCode(code) => {
                // (A code is only given by a game that has the mod.)
                if self.error.as_ref().is_some_and(|b| b.no_mod) {
                    self.error = None;
                }
                self.pairing_code = Some(code.clone());
            }
            Event::Unpaired => self.nobody(),
            Event::Paired { owner, .. } => {
                if self.error.as_ref().is_some_and(|b| b.no_mod) {
                    self.error = None;
                }
                self.paired = Some(owner.clone());
                self.pairing_code = None;
                self.run = RunState::Running;
            }
            Event::Engineers(rows) => self.engineers = rows.clone(),
            Event::Doing(what) => self.doing = (!what.is_empty()).then(|| what.clone()),
            Event::Fatal(why) => {
                self.error = Some(Banner {
                    time: now.into(),
                    text: why.clone(),
                    no_mod: false,
                });
                self.stopped();
            }
        }
    }

    /// The runner isn't running (stopped, or ended for a reason the owner has to fix).
    pub fn stopped(&mut self) {
        self.run = RunState::Stopped;
        self.game = GameLink::Disconnected;
        self.waiting = None;
        self.nobody();
    }

    /// No player is paired any more: none of what was theirs is shown.
    fn nobody(&mut self) {
        self.paired = None;
        self.pairing_code = None;
        self.engineers.clear();
        self.doing = None;
    }

    /// The core ended by a bug: nothing runs, and nothing the owner asks is done.
    pub fn core_gone(&mut self) {
        self.stopped();
        self.busy = None;
        self.error = Some(Banner {
            time: "now".into(),
            text: "The app had an internal error and does nothing more: quit it and start it again. The log has the details.".into(),
 no_mod: false,
});
    }

    /// The sentence under the state: the next thing to do, in words.
    pub fn next_step(&self) -> String {
        if let Some(why) = self.blocked() {
            return why;
        }
        match (&self.run, &self.game, &self.paired) {
            _ if self.overview.needs_setup => "Choose how your engineer thinks, then press Start.".into(),
            (RunState::Stopped, _, _) => "Press Start, then keep this window (or the tray icon) while you play.".into(),
            (_, GameLink::Waiting | GameLink::Disconnected, _) => match &self.waiting {
                Some((target, why, stale)) => format!(
                    "Waiting for Factorio at {target}: {why}. Host a multiplayer game (it can be private) so the app can connect. {}",
                    stale.as_deref().unwrap_or(engineer_core::rcon::RESTART_HINT)
                ),
                None => "Waiting for Factorio: host a multiplayer game (it can be private) so the app can connect.".into(),
            },
            (_, GameLink::Connected { .. }, None) => match &self.pairing_code {
                Some(c) => format!("Waiting for you to pair: type /ai-pair {c} in the game chat."),
                None => "Connected. Getting a pairing code from the game...".into(),
            },
            (_, GameLink::Connected { .. }, Some(_)) => "Your engineer is playing in your game. Say hi with /ai.".into(),
        }
    }

    /// Why Start can't work yet: the model in use needs a key (or is otherwise unavailable).
    pub fn blocked(&self) -> Option<String> {
        let o = &self.overview;
        if o.needs_setup {
            return None;
        }
        let p = o.providers.iter().find(|p| p.id == o.active_provider_id)?;
        p.unavailable.as_ref().map(|why| {
            format!(
                "{} {why}: set it in Model & keys, then press Start.",
                p.label
            )
        })
    }

    /// The provider picked in the dropdowns when it isn't the one in use (and why it can't be used yet).
    pub fn pending_choice(&self, picked: &str) -> Option<String> {
        let o = &self.overview;
        if picked.is_empty() || picked == o.active_provider_id {
            return None;
        }
        let p = o.providers.iter().find(|p| p.id == picked)?;
        Some(match &p.unavailable {
            Some(_) => format!("{}: key needed", p.label),
            None => format!("{}: pick a model", p.label),
        })
    }

    /// "checked N min ago" for the Settings version line.
    pub fn checked_text(&self) -> String {
        match self.update_checked {
            None => "not checked yet".into(),
            Some(t) => match t.elapsed().as_secs() / 60 {
                0 => "checked just now".into(),
                m => format!("checked {m} min ago"),
            },
        }
    }

    pub fn state_word(&self) -> &'static str {
        match self.run {
            RunState::Stopped => "Stopped",
            RunState::Starting => "Starting",
            RunState::Running => "Running",
        }
    }

    pub fn model_line(&self) -> String {
        let o = &self.overview;
        if o.active_model.is_empty() {
            "No model yet".into()
        } else {
            format!("{} · {}", o.active_provider, o.active_model)
        }
    }

    /// The model line for the narrow sidebar: a shorter provider name, so the model's name has room.
    pub fn sidebar_model_line(&self) -> String {
        let o = &self.overview;
        if o.active_model.is_empty() {
            "No model yet".into()
        } else {
            let provider = o
                .active_provider
                .replace("OpenAI-compatible API", "OpenAI API");
            format!("{provider} · {}", o.active_model)
        }
    }

    /// The engineers the logs and the rows know of, by number: (id, number, name).
    pub fn log_engineers(&self) -> Vec<(i64, i64, String)> {
        let mut out: Vec<(i64, i64, String)> = self
            .engineers
            .iter()
            .map(|r| (r.id, r.number, r.name.clone()))
            .collect();
        for line in self.logs.iter().chain(self.activity.iter()) {
            if let Some((number, id, name)) = parts_of(line).engineer
                && !out.iter().any(|(i, _, _)| *i == id)
            {
                out.push((id, number, name.to_string()));
            }
        }
        out.sort_by_key(|(id, number, _)| (*number, *id));
        out
    }

    /// The log lines a filter shows.
    pub fn filtered_logs(&self, filter: LogFilter) -> Vec<&String> {
        self.logs
            .iter()
            .filter(|l| {
                let who = parts_of(l).engineer;
                match filter {
                    LogFilter::All => true,
                    LogFilter::General => who.is_none(),
                    LogFilter::Engineer(id) => who.is_some_and(|(_, i, _)| i == id),
                }
            })
            .collect()
    }

    /// The last five actions, newest first.
    pub fn recent(&self) -> Vec<&str> {
        self.activity
            .iter()
            .rev()
            .take(ACTIVITY_SHOWN)
            .map(String::as_str)
            .collect()
    }
}

/// Which form asked for a model list, and gets the answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModelsTarget {
    Wizard,
    Page,
    LocalWizard(Option<engineer_core::config::LocalApi>),
    LocalPage(Option<engineer_core::config::LocalApi>),
}

/// What the owner asked. The core does it (`worker`) and answers with a new overview and a notice.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Start,
    Stop,
    DismissError,
    /// Let go of the player the app is paired with (it shows a new code by itself).
    Unpair,
    OpenLogFolder,
    ChooseModel(String),
    /// A model of its own for one engineer (`None`: none, it runs on the default again).
    SetEngineerModel {
        engineer: i64,
        name: Option<String>,
    },
    SetKey {
        slot: Slot,
        value: Option<String>,
    },
    SaveServer(ServerInput),
    /// Ask an OpenAI-compatible API for its models (`key` typed now; none: the one saved for that address).
    ListModels {
        url: String,
        key: Option<String>,
        target: ModelsTarget,
    },
    SaveGame {
        host: String,
        port: i64,
        password: Option<String>,
    },
    SetHumor(i64),
    /// A model's reasoning effort: a level it takes, or "default".
    SetModelEffort {
        name: String,
        value: String,
    },
    SetCheats(bool),
    SetThink(bool),
    SetStartWithOs(bool),
    SetUpdatePolicy(UpdatePolicy),
    CheckUpdates,
    /// Install or update the Factorio mod this version ships with, into the mods folder.
    InstallMod,
    /// Write the mod's zip for friends (a file dialog isn't available: to the Downloads folder).
    SaveModZip,
    InstallUpdate,
    /// Start the AppImage that was just saved and quit this one.
    RestartIntoUpdate,
    RefreshModels,
    /// OpenCode's own sign-in / sign-out, in a terminal; and a fresh look at what is signed in.
    OpenCodeLogin,
    OpenCodeRefresh,
    /// Ask OpenCode for the providers it can sign in to.
    OpenCodeLoadProviders,
    /// Sign in to a provider with an API key (the key goes to OpenCode's private server in a request body).
    OpenCodeConnect {
        integration: String,
        key: Secret,
    },
    OpenCodeSignOut {
        integration: String,
    },
    DetectGame,
    /// A change to the saved games.
    Games(GameOp),
    /// The wizard's last step; `start`: also start the app.
    Wizard {
        input: WizardInput,
        start: bool,
    },
    Quit,
}

#[derive(Clone, PartialEq)]
pub enum GameOp {
    Add {
        name: String,
        host: String,
        port: i64,
        password: String,
    },
    Rename {
        name: String,
        new: String,
    },
    Choose(String),
    Remove(String),
    /// Factorio's own settings on this computer, saved and put in use.
    UseFactorio {
        host: String,
        port: i64,
        password: String,
    },
}

impl std::fmt::Debug for GameOp {
    // (No password in a log or a panic message.)
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GameOp::Add {
                name, host, port, ..
            } => write!(f, "Add({name}, {host}:{port})"),
            GameOp::Rename { name, new } => write!(f, "Rename({name}, {new})"),
            GameOp::Choose(n) => write!(f, "Choose({n})"),
            GameOp::Remove(n) => write!(f, "Remove({n})"),
            GameOp::UseFactorio { host, port, .. } => write!(f, "UseFactorio({host}:{port})"),
        }
    }
}
