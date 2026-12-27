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
use engineer_core::detect::{Detection, DetectionSource, ModelCatalog};
use engineer_core::modinstall;
use engineer_core::profiles::active_name;
use engineer_core::settings::*;
use engineer_core::setup::{Host, KeyCheck, read_rcon};
use engineer_core::updater;
use engineer_core::updater_appimage;
use engineer_core::updates;
use std::cell::{Cell, RefCell};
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
    /// The core ended by a bug: nothing the window asks is done any more.
    CoreGone,
    WizardDone,
    OpenCode(OpenCodeInfo),
    OpenCodeProviders(Vec<ai_engineer::opencode_api::Integration>),
    /// The answer to `Action::ListModels`.
    Models {
        target: ModelsTarget,
        url: String,
        result: Result<Vec<String>, String>,
        /// What the asking held back, to be said beside the list.
        note: Option<String>,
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
    catalog: Rc<ModelCatalog>,
    /// What of it the window shows.
    shown: RefCell<Rc<Detection>>,
    /// The run and its task. Start and Stop hold it while they work, so they take turns.
    run: tokio::sync::Mutex<Option<Running>>,
    /// How many times Stop was pressed: a Start still preparing when it was gives up.
    stops: Cell<u32>,
    /// The settings are changed one save at a time, in the order asked.
    saving: tokio::sync::Mutex<()>,
    /// The log as the window has it.
    logs: Cell<Option<applog::Stamp>>,
    /// What the window was last told of the mods folder.
    mods: RefCell<Option<modinstall::Status>>,
    /// What is being done now, the latest last (the window shows that one).
    doing: RefCell<Vec<Rc<str>>>,
    su: RefCell<crate::model::SelfUpdate>,
    /// Console lines for the running app (`model set --engineer ...`): the window's controls say them like the terminal does.
    commands: RefCell<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
    /// The one look-until-it-changes after an OpenCode terminal sign-in (replaced, never doubled; ended with the app).
    oc_poll: RefCell<Option<tokio::task::JoinHandle<()>>>,
}

/// How long Stop waits for the engineers' turns to end (longer than a call to the game may take). Quit waits as long.
pub(crate) const STOP_WAIT: Duration = Duration::from_secs(6);

/// What is said when the app itself failed (a bug: the details are in the log).
const INTERNAL: &str = "the app had an internal error; the log has the details";

struct Running {
    shell: Rc<Shell>,
    task: tokio::task::JoinHandle<()>,
}

impl Running {
    /// Lets the engineers go: their turns are aborted and waited for. (One that takes too long can't act in the game any more; it
    /// ends by itself, and its coding CLI now.)
    async fn end(self) {
        self.shell.stop();
        if tokio::time::timeout(STOP_WAIT, self.task).await.is_err() {
            engineer_core::cli::proc::kill_all();
        }
    }
}

/// Something the window shows as being done, until dropped.
struct Busy {
    worker: Rc<Worker>,
    what: Rc<str>,
}

impl Drop for Busy {
    fn drop(&mut self) {
        let mut doing = self.worker.doing.borrow_mut();
        doing.retain(|d| !Rc::ptr_eq(d, &self.what));
        let now = doing.last().map(|d| d.to_string());
        drop(doing);
        self.worker.send(Update::Busy(now));
    }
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
            let (gone, window) = (update_tx.clone(), ctx.clone());
            said_if_gone(&gone, &window, || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("a runtime");
                let local = tokio::task::LocalSet::new();
                local.block_on(&rt, run(ctx, opts, action_rx, update_tx));
            });
        })
        .expect("the core thread");
    (action_tx, update_rx)
}

/// Runs the core; the window is told when a bug ends it (it would show "Running" and take clicks for ever).
fn said_if_gone(tx: &Sender<Update>, ctx: &egui::Context, core: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(core)).is_err() {
        let _ = tx.send(Update::CoreGone);
        ctx.request_repaint();
    }
}

/// The settings the detection is about, as the window reads them (no credential is read).
fn plain_config(opts: &ConfigOptions) -> Config {
    commands::load_plain(opts)
        .ok()
        .flatten()
        .unwrap_or_default()
}

async fn run(
    ctx: egui::Context,
    mut opts: ConfigOptions,
    mut actions: UnboundedReceiver<Action>,
    tx: Sender<Update>,
) {
    // What the settings have to say goes to the log too, each thing once (they are read again and again).
    opts.warn.get_or_insert_with(|| {
        let said = std::sync::Mutex::new(std::collections::HashSet::new());
        std::sync::Arc::new(move |line: &str| {
            if said.lock().unwrap().insert(line.to_string()) {
                events::log(line);
            }
        })
    });
    let catalog = ai_engineer::opencode::detection(plain_config(&opts), &opts);
    let w = Rc::new(Worker {
        opts: opts.clone(),
        tx: tx.clone(),
        ctx: ctx.clone(),
        shown: RefCell::new(catalog.snapshot()),
        catalog,
        run: Default::default(),
        stops: Cell::new(0),
        saving: Default::default(),
        logs: Cell::new(None),
        mods: RefCell::new(None),
        doing: Default::default(),
        commands: RefCell::new(None),
        su: RefCell::new(Default::default()),
        oc_poll: RefCell::new(None),
    });
    // What the running app says goes to the window (and to the log file, as the console does).
    let sink_tx = tx.clone();
    let sink_ctx = ctx.clone();
    let log_opts = opts.clone();
    events::set_sink(Some(std::sync::Arc::new(move |e: &Event| {
        if let Event::Log(line) = e {
            applog::append(&log_opts, &events::stamped(line));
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
                Some(a) => w.begin(a),
                None => break,
            },
            _ = tick.tick() => {
                w.push_logs();
                // (Factorio opened or closed, or the mod changed by hand: the page follows.)
                w.push_mod();
                // The next look is due (its time, or a sign-in made elsewhere): the window's pickers follow it.
                if w.catalog.stale() {
                    w.refresh_models();
                } else {
                    let me = w.clone();
                    tokio::task::spawn_local(async move { me.show_found().await });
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
    w.stop().await;
    engineer_core::cli::proc::kill_all();
}

impl Worker {
    /// Starts what the window asked and goes on: a slow one (a key asked about, OpenCode's providers) holds nothing else up.
    fn begin(self: &Rc<Self>, action: Action) {
        let me = self.clone();
        tokio::task::spawn_local(async move {
            let worker = me.clone();
            let work = tokio::task::spawn_local(async move { worker.handle(action).await });
            if work.await.is_err_and(|e| e.is_panic()) {
                me.notice(Err(format!("That wasn't done: {INTERNAL}.")));
            }
        });
    }

    /// Runs `work` on a thread where it may take its time (files, the credential store, programs, a server).
    async fn off_thread<T: Send + 'static>(
        &self,
        work: impl FnOnce(&ConfigOptions) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let opts = self.opts.clone();
        tokio::task::spawn_blocking(move || work(&opts))
            .await
            .unwrap_or_else(|_| Err(format!("That wasn't done: {INTERNAL}.")))
    }

    /// Changes the settings with `change`, after the saves asked before it, and says how it went. True when it was saved.
    async fn save(
        &self,
        change: impl FnOnce(&ConfigOptions) -> Result<String, String> + Send + 'static,
    ) -> bool {
        let _turn = self.saving.lock().await;
        self.save_now(change).await
    }

    /// `save` for who already has the turn.
    async fn save_now(
        &self,
        change: impl FnOnce(&ConfigOptions) -> Result<String, String> + Send + 'static,
    ) -> bool {
        let result = self.off_thread(change).await;
        let saved = result.is_ok();
        self.notice(result);
        self.push_overview();
        saved
    }

    fn busy(self: &Rc<Self>, what: &str) -> Busy {
        let what: Rc<str> = what.into();
        self.doing.borrow_mut().push(what.clone());
        self.send(Update::Busy(Some(what.to_string())));
        Busy {
            worker: self.clone(),
            what,
        }
    }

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
        let found = self.catalog.snapshot();
        match commands::overview(&self.opts, &found) {
            Ok(o) => self.send(Update::Overview(Box::new(o))),
            Err(e) => self.send(Update::Error(format!("The settings couldn't be read: {e}"))),
        }
        let mut chips = vec![crate::model::Found {
            kind: crate::wizard::BrainKind::Local,
            label: "Local server".into(),
            present: found.endpoints.keys().any(|k| k.starts_with("local ")),
        }];
        for kind in CLI_KINDS {
            chips.push(crate::model::Found {
                kind: crate::wizard::BrainKind::Cli,
                label: kind.label().into(),
                present: found.cli.contains_key(kind.as_str()),
            });
        }
        self.send(Update::Found(chips));
    }

    /// The log's last lines, when it has new ones.
    fn push_logs(&self) {
        let now = applog::stamp(&self.opts);
        if now != self.logs.replace(now) {
            self.send(Update::Logs(applog::tail(&self.opts, 200)));
        }
    }

    fn push_all(&self) {
        self.push_overview();
        self.push_logs();
    }

    /// Looks at the machine again in the background, after the look under way if there is one; the overview follows when it ends.
    fn refresh_models(self: &Rc<Self>) {
        self.catalog.follow(&plain_config(&self.opts));
        self.catalog.look_again();
        let me = self.clone();
        tokio::task::spawn_local(async move {
            me.catalog.refresh().await;
            me.show_found().await;
        });
    }

    /// Shows what the last look at the machine found, once (the window's or the running session's look: they share it).
    async fn show_found(&self) {
        let found = self.catalog.snapshot();
        if Rc::ptr_eq(&found, &self.shown.replace(found.clone())) {
            return;
        }
        self.push_overview();
        if let Ok(info) = self.off_thread(|o| Ok(read_opencode(o))).await {
            self.send(Update::OpenCode(info));
        }
    }

    /// The mod in the mods folder, for Settings and the Status warning.
    fn push_mod(&self) {
        if let Ok(dir) = modinstall::mods_dir() {
            let now = modinstall::status(&dir);
            if self.mods.replace(Some(now.clone())).as_ref() != Some(&now) {
                self.send(Update::Mod(now));
            }
        }
    }

    async fn edit(
        &self,
        f: impl FnOnce(&mut Config, &engineer_core::credentials::Env) -> Result<String, String>
        + Send
        + 'static,
    ) {
        self.save(|opts| commands::edit_config(opts, f)).await;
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
    async fn start(self: &Rc<Self>) {
        let stops = self.stops.get();
        let loaded = {
            let _after_saves = self.saving.lock().await;
            self.off_thread(|opts| load_config(opts).map_err(|e| e.to_string()))
                .await
        };
        let mut run = self.run.lock().await;
        // (Stop was pressed meanwhile, or it runs already.)
        if self.stops.get() != stops || run.as_ref().is_some_and(|r| !r.task.is_finished()) {
            return;
        }
        let config = match loaded {
            // (They may have been put right by hand since the window last read them.)
            Ok(Some(c)) => {
                self.push_overview();
                c
            }
            Ok(None) => {
                return self.send(Update::Error(
                    "There are no settings yet: run the setup first.".into(),
                ));
            }
            Err(e) => return self.send(Update::Error(e)),
        };
        let profiles = Profiles::new(config.clone(), self.opts.clone());
        let backend = match profiles.prepare(&profiles.active()).await {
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
        let shell = Shell::with_detection(
            config,
            self.opts.clone(),
            backend,
            Rc::new(self.catalog.clone()),
        );
        let (line_tx, line_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        *self.commands.borrow_mut() = Some(line_tx);
        let (me, session) = (self.clone(), shell.clone());
        let task = tokio::task::spawn_local(async move {
            let ran = tokio::task::spawn_local(run_until_fatal(
                session.clone(),
                me.opts.clone(),
                Some(line_rx),
            ));
            let why = match ran.await {
                Ok(why) => why,
                Err(_) => {
                    // (A bug in it: its engineers would go on by themselves.)
                    session.let_go().await;
                    Some(format!("The app stopped: {INTERNAL}. Press Start again."))
                }
            };
            *me.commands.borrow_mut() = None;
            if let Some(why) = why {
                events::log(&why);
                me.send(Update::Event(Event::Fatal(why), now()));
            }
        });
        *run = Some(Running { shell, task });
        self.send(Update::Event(Event::Connecting, now()));
    }

    /// Ends the run: when it says so every engineer is let go, and none of them acts or asks its model any more.
    async fn stop(&self) {
        self.stops.set(self.stops.get() + 1);
        if let Some(running) = self.run.lock().await.take() {
            running.end().await;
            events::log("Stopped.");
        }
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
mod action_tests;
#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod saved_tests;
#[cfg(test)]
mod tests;
