//! The core, on a thread of its own: it runs the app (the same session the console runs), does what the window asks
//! through the shared commands, and tells the window what happened (events and updates over a channel, with a repaint
//! each time). The window never waits for it and never touches a credential.
use crate::model::*;
use ai_engineer::commands::{self, Brain, Overview};
use ai_engineer::events::{self, Event};
use ai_engineer::host::ConsoleHost;
use ai_engineer::session::{Shell, run_until_fatal};
use ai_engineer::updating;
use eframe::egui;
use engineer_core::applog;
use engineer_core::catalog::Profiles;
use engineer_core::config::*;
use engineer_core::credentials::Slot;
use engineer_core::detect::{DetectionSource, ModelCatalog};
use engineer_core::modinstall;
use engineer_core::profiles::active_name;
use engineer_core::settings::*;
use engineer_core::setup::{Host, KeyCheck, read_rcon};
use engineer_core::updater;
use engineer_core::updater_appimage;
use engineer_core::updates;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

mod actions;
mod opencode;
mod self_update;
use opencode::*;

/// What the core tells the window.
#[derive(Debug)]
pub enum Update {
    Event(Event, String),
    Overview(Box<Overview>),
    Notice(Notice),
    Logs(Vec<String>),
    Found(Vec<crate::model::Found>),
    Factorio(Option<FactorioFound>),
    Busy(Option<String>),
    Release(String),
    SelfUpdate(crate::model::SelfUpdate),
    Mod(engineer_core::modinstall::Status),
    /// A banner for the status page.
    Error(String),
    Stopped,
    WizardDone,
    OpenCode(OpenCodeInfo),
    OpenCodeProviders(Vec<ai_engineer::opencode_api::Integration>),
    /// The answer to `Action::ListModels`.
    Models {
        target: ModelsTarget,
        url: String,
        result: Result<Vec<String>, String>,
    },
    WizardError(String),
}

/// The time of day, as the log's lines have it (`hh:mm:ss`).
fn now() -> String {
    events::stamped("")
        .trim()
        .trim_matches(['[', ']'])
        .to_string()
}

pub struct Worker {
    opts: ConfigOptions,
    tx: Sender<Update>,
    ctx: egui::Context,
    catalog: RefCell<Rc<ModelCatalog>>,
    /// The settings `catalog` was made for.
    catalog_config: RefCell<Config>,
    run: RefCell<Option<tokio::task::JoinHandle<()>>>,
    su: RefCell<crate::model::SelfUpdate>,
    /// Console lines for the running app (`model set --engineer ...`): the window's controls say them like the terminal does.
    commands: RefCell<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
    /// The one look-until-it-changes after an OpenCode terminal sign-in (replaced, never doubled; ended with the app).
    oc_poll: RefCell<Option<tokio::task::JoinHandle<()>>>,
}

pub fn spawn(
    ctx: egui::Context,
    opts: ConfigOptions,
) -> (UnboundedSender<Action>, Receiver<Update>) {
    let (action_tx, action_rx) = unbounded_channel::<Action>();
    let (update_tx, update_rx) = channel::<Update>();
    std::thread::Builder::new()
        .name("ai-engineer-core".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            let local = tokio::task::LocalSet::new();
            local.block_on(&rt, run(ctx, opts, action_rx, update_tx));
        })
        .expect("the core thread");
    (action_tx, update_rx)
}

/// The settings the detection is about, as the window reads them (no credential is read).
fn plain_config(opts: &ConfigOptions) -> Config {
    commands::load_plain(opts)
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn make_catalog(config: Config, opts: &ConfigOptions) -> Rc<ModelCatalog> {
    // (OpenCode's models are asked in its app-owned home: a provider signed in to there adds its models.)
    let deps = ai_engineer::opencode::real_deps(opts.clone());
    let catalog = ModelCatalog::with_clock(config, Rc::new(deps));
    // A sign-in made by another program of the app (the console, the game's session) makes the next look due, as in the game's list.
    let root = ai_engineer::opencode::root_of(opts);
    catalog.set_trigger(Box::new(move || {
        ai_engineer::opencode::signin_stamp(root.as_deref())
    }));
    catalog
}

/// The catalog for these settings: the one already made when they haven't changed (what it found, and what it keeps through a
/// look that failed, stays), else a new one.
fn reused_or_made(
    current: Option<&(Config, Rc<ModelCatalog>)>,
    config: &Config,
    make: impl FnOnce(Config) -> Rc<ModelCatalog>,
) -> (Config, Rc<ModelCatalog>) {
    match current {
        Some((c, catalog)) if c == config => (c.clone(), catalog.clone()),
        _ => (config.clone(), make(config.clone())),
    }
}

async fn run(
    ctx: egui::Context,
    opts: ConfigOptions,
    mut actions: UnboundedReceiver<Action>,
    tx: Sender<Update>,
) {
    let w = Rc::new(Worker {
        opts: opts.clone(),
        tx: tx.clone(),
        ctx: ctx.clone(),
        catalog_config: RefCell::new(plain_config(&opts)),
        catalog: RefCell::new(make_catalog(plain_config(&opts), &opts)),
        run: RefCell::new(None),
        commands: RefCell::new(None),
        su: RefCell::new(Default::default()),
        oc_poll: RefCell::new(None),
    });
    // What the running app says goes to the window (and to the log file, as the console does).
    let sink_tx = tx.clone();
    let sink_ctx = ctx.clone();
    events::set_sink(Some(std::sync::Arc::new(move |e: &Event| {
        if let Event::Log(line) = e {
            applog::append(&ConfigOptions::default(), &events::stamped(line));
        }
        let _ = sink_tx.send(Update::Event(e.clone(), now()));
        sink_ctx.request_repaint();
    })));
    applog::session_start(&opts);
    w.refresh_models();
    w.push_all();
    w.push_self_update();
    w.push_mod();
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    // With the policy on auto, the app looks (and downloads what it finds) a little after it starts and every 6 hours.
    let mut auto = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_secs(20),
        Duration::from_secs(6 * 3600),
    );
    loop {
        tokio::select! {
            action = actions.recv() => match action {
                Some(a) => w.handle(a).await,
                None => break,
            },
            _ = tick.tick() => {
                w.push_logs();
                // The next look is due (its time, or a sign-in made elsewhere): the window's pickers follow it.
                if w.catalog.borrow().stale() {
                    w.refresh_models();
                }
            }
            _ = auto.tick() => {
                if load_app_settings(&w.opts).updates == UpdatePolicy::Auto {
                    let me = w.clone();
                    tokio::task::spawn_local(async move { me.check_updates(true).await });
                }
            }
        }
    }
    if let Some(h) = w.oc_poll.borrow_mut().take() {
        h.abort();
    }
    if let Some(h) = w.run.borrow_mut().take() {
        h.abort();
    }
    engineer_core::cli::proc::kill_all();
}

impl Worker {
    fn send(&self, u: Update) {
        let _ = self.tx.send(u);
        self.ctx.request_repaint();
    }

    fn notice(&self, r: Result<String, String>) {
        self.send(Update::Notice(match r {
            Ok(text) => Notice { ok: true, text },
            Err(text) => Notice { ok: false, text },
        }));
    }

    fn push_overview(&self) {
        let found = self.catalog.borrow().snapshot();
        match commands::overview(&self.opts, &found) {
            Ok(o) => self.send(Update::Overview(Box::new(o))),
            Err(e) => self.send(Update::Error(format!("The settings couldn't be read: {e}"))),
        }
        let mut chips = vec![crate::model::Found {
            label: "Local server".into(),
            present: found.endpoints.keys().any(|k| k.starts_with("local ")),
        }];
        for kind in CLI_KINDS {
            chips.push(crate::model::Found {
                label: kind.label().into(),
                present: found.cli.contains_key(kind.as_str()),
            });
        }
        self.send(Update::Found(chips));
    }

    fn push_logs(&self) {
        self.send(Update::Logs(applog::tail(&self.opts, 200)));
    }

    fn push_all(&self) {
        self.push_overview();
        self.push_logs();
    }

    /// Looks at the machine again in the background; the overview follows when it ends.
    fn refresh_models(self: &Rc<Self>) {
        let me = self.clone();
        // (The same catalog while the settings are the same: a look that fails then leaves what the last one found.)
        {
            let current = (
                me.catalog_config.borrow().clone(),
                me.catalog.borrow().clone(),
            );
            let (config, catalog) = reused_or_made(Some(&current), &plain_config(&me.opts), |c| {
                make_catalog(c, &me.opts)
            });
            *me.catalog_config.borrow_mut() = config;
            *me.catalog.borrow_mut() = catalog;
        }
        tokio::task::spawn_local(async move {
            let catalog = me.catalog.borrow().clone();
            catalog.refresh().await;
            me.push_overview();
            if let Ok(info) = tokio::task::spawn_blocking(read_opencode).await {
                me.send(Update::OpenCode(info));
            }
        });
    }

    /// The mod in the mods folder, for Settings and the Status warning.
    fn push_mod(&self) {
        if let Ok(dir) = modinstall::mods_dir() {
            self.send(Update::Mod(modinstall::status(&dir)));
        }
    }

    fn edit(
        &self,
        f: impl FnOnce(&mut Config, &engineer_core::credentials::Env) -> Result<String, String>,
    ) {
        self.notice(commands::edit_config(&self.opts, f));
        self.push_overview();
    }

    /// A console line for the running app; said in the log when it isn't running.
    fn say_to_app(&self, line: &str) {
        let sent = self
            .commands
            .borrow()
            .as_ref()
            .is_some_and(|tx| tx.send(line.to_string()).is_ok());
        if !sent {
            events::log("The app isn't running: start it first, then choose the model again.");
        }
    }

    /// Starts the app: the same session the console runs, in this thread.
    fn start(self: &Rc<Self>) {
        if self.run.borrow().as_ref().is_some_and(|h| !h.is_finished()) {
            return;
        }
        let config = match load_config(&self.opts) {
            Ok(Some(c)) => c,
            Ok(None) => {
                return self.send(Update::Error(
                    "There are no settings yet: run the setup first.".into(),
                ));
            }
            Err(e) => return self.send(Update::Error(e.to_string())),
        };
        let backend = match Profiles::new(config.clone(), self.opts.clone()).current() {
            Ok(b) => b,
            Err(e) => return self.send(Update::Error(e)),
        };
        if let Some(n) = &backend.notice {
            events::log(&format!("warning: {n}"));
        }
        events::log(&format!(
            "AI Engineer {} (Rust) · {}",
            engineer_core::VERSION,
            backend.label
        ));
        let shell = Shell::new(config, self.opts.clone(), backend);
        let me = self.clone();
        let (line_tx, line_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        *self.commands.borrow_mut() = Some(line_tx);
        let handle = tokio::task::spawn_local(async move {
            let why = run_until_fatal(shell, me.opts.clone(), Some(line_rx)).await;
            events::log(&why);
            me.send(Update::Event(Event::Fatal(why), now()));
        });
        *self.run.borrow_mut() = Some(handle);
        self.send(Update::Event(Event::Connecting, now()));
    }

    fn stop(&self) {
        if let Some(h) = self.run.borrow_mut().take() {
            h.abort();
        }
        *self.commands.borrow_mut() = None;
        engineer_core::cli::proc::kill_all();
        events::log("Stopped.");
        self.send(Update::Stopped);
    }
}

/// Factorio's own RCON settings, from the config.ini it keeps for this user.
pub fn detect_factorio() -> Option<FactorioFound> {
    let host = ConsoleHost::new();
    let path = host.factorio_config_path()?;
    let ini = std::fs::read_to_string(&path).ok()?;
    let r = read_rcon(&ini)?;
    let shown = path.to_string_lossy().to_string();
    let source = if shown.contains("com.valvesoftware.Steam") {
        "Steam · Flatpak"
    } else if shown.contains("Steam") {
        "Steam"
    } else {
        "Factorio"
    };
    Some(FactorioFound {
        source: source.into(),
        path: shown,
        host: r.host,
        port: r.port,
        password: r.password.expose().to_string(),
    })
}

fn open_folder(dir: &std::path::Path) {
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(windows)]
    let program = "explorer";
    #[cfg(not(any(target_os = "linux", windows)))]
    let program = "open";
    let _ = std::process::Command::new(program)
        .arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests;
