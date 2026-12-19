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

/// How often, and for how long, the window looks for the end of an OpenCode terminal sign-in.
const OPENCODE_POLL_EVERY: Duration = Duration::from_secs(5);
const OPENCODE_POLL_FOR: Duration = Duration::from_secs(5 * 60);

/// Looks (one look at a time, `every` apart) until `changed` says the value is new, or `limit` has passed in all (reads
/// included): the value that changed, or None.
async fn poll_until<T>(
    mut read: impl AsyncFnMut() -> T,
    changed: impl Fn(&T) -> bool,
    every: Duration,
    limit: Duration,
) -> Option<T> {
    tokio::time::timeout(limit, async {
        loop {
            tokio::time::sleep(every).await;
            let v = read().await;
            if changed(&v) {
                return v;
            }
        }
    })
    .await
    .ok()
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

/// OpenCode as the window shows it: installed, and the providers signed in to in its own home.
fn read_opencode() -> OpenCodeInfo {
    use ai_engineer::opencode as oc;
    let Some(path) = oc::find(None) else {
        return OpenCodeInfo::default();
    };
    OpenCodeInfo {
        installed: true,
        signed: oc::home(None)
            .map(|h| oc::signed_in(&path, &h))
            .unwrap_or_default(),
        has_terminal: oc::has_terminal(),
        integrations: vec![],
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

    async fn handle(self: &Rc<Self>, action: Action) {
        let opts = self.opts.clone();
        match action {
            Action::Start => self.start(),
            Action::Stop => self.stop(),
            Action::DismissError | Action::Quit => {}
            Action::Unpair => self.say_to_app("unpair"),
            Action::OpenLogFolder => {
                if let Some(dir) = applog::log_dir(&opts) {
                    let _ = std::fs::create_dir_all(&dir);
                    open_folder(&dir);
                }
            }
            Action::ChooseModel(name) => {
                let src: Rc<dyn DetectionSource> = Rc::new(self.catalog.borrow().clone());
                let result = commands::choose_model(&opts, src, &name);
                let ok = result.is_ok();
                self.notice(result);
                // (A running app makes it its default now: engineers without a model of their own follow.)
                if ok {
                    self.say_to_app(&format!("model ={name}"));
                }
                self.push_overview();
            }
            Action::SetEngineerModel { engineer, name } => {
                self.say_to_app(&format!(
                    "model set --engineer {engineer} {}",
                    name.map(|n| format!("={n}"))
                        .unwrap_or_else(|| "default".into())
                ));
            }
            Action::SetKey { slot, value } => {
                if let (Slot::Anthropic, Some(v)) = (slot, &value) {
                    self.send(Update::Busy(Some("Checking the key with Anthropic".into())));
                    let key = v.trim().to_string();
                    let checked = tokio::task::spawn_blocking(move || {
                        ConsoleHost::new().check_anthropic_key(&key)
                    })
                    .await;
                    self.send(Update::Busy(None));
                    if let Ok(Err(KeyCheck::Rejected)) = checked {
                        self.notice(Err("Anthropic didn't accept this key.".into()));
                        return;
                    }
                }
                self.notice(commands::set_key(&opts, slot, value.as_deref(), false));
                self.refresh_models();
                self.push_overview();
            }
            Action::SaveServer(input) => {
                self.send(Update::Busy(Some("Saving server settings".into())));
                let result = tokio::task::spawn_blocking(move || {
                    commands::save_server(&opts, &input, false)
                })
                .await
                .unwrap_or_else(|_| Err("The server settings couldn't be saved.".into()));
                self.send(Update::Busy(None));
                self.notice(result);
                self.refresh_models();
                self.push_overview();
            }
            Action::ListModels { url, key, target } => {
                self.send(Update::Busy(Some("Asking the API for its models".into())));
                let o = opts.clone();
                let address = url.clone();
                let result = tokio::task::spawn_blocking(move || match target {
                    ModelsTarget::LocalPage(api) | ModelsTarget::LocalWizard(api) => {
                        commands::list_local_models(
                            &o,
                            api.unwrap_or_default(),
                            &address,
                            key.as_deref(),
                        )
                    }
                    ModelsTarget::Page | ModelsTarget::Wizard => {
                        commands::list_openai_models(&o, &address, key.as_deref())
                    }
                })
                .await
                .unwrap_or_else(|_| Err("The model list couldn't be read.".into()));
                self.send(Update::Busy(None));
                self.send(Update::Models {
                    target,
                    url,
                    result,
                });
            }
            Action::SaveGame {
                host,
                port,
                password,
            } => {
                self.notice(commands::save_game(
                    &opts,
                    &host,
                    port,
                    password.as_deref(),
                    false,
                ));
                self.push_overview();
            }
            Action::SetHumor(h) => {
                self.edit(|c, _| set_humor(c, h).map(|_| "Humor saved.".to_string()))
            }
            Action::SetEffort(e) => {
                self.edit(|c, _| set_effort(c, &e).map(|_| "Effort saved.".to_string()))
            }
            Action::SetCheats(on) => self.edit(|c, env| {
                let name = active_name(c);
                set_profile_flag(c, env, &name, Flag::Cheats(on))
            }),
            Action::SetThink(on) => self.edit(|c, env| {
                let name = active_name(c);
                set_profile_flag(c, env, &name, Flag::Think(on))
            }),
            Action::SetStartWithOs(on) => {
                let r = set_start_with_os(&opts, on).and_then(|s| {
                    let mut app = load_app_settings(&opts);
                    app.start_with_os = s == Autostart::Enabled;
                    save_app_settings(&opts, &app).map(|_| {
                        format!(
                            "Start with the computer: {}.",
                            if on { "on" } else { "off" }
                        )
                    })
                });
                self.notice(r);
                self.push_overview();
            }
            Action::SetUpdatePolicy(p) => {
                let mut app = load_app_settings(&opts);
                app.updates = p;
                self.notice(
                    save_app_settings(&opts, &app).map(|_| "Update setting saved.".to_string()),
                );
                self.push_overview();
            }
            Action::InstallMod => {
                let r = modinstall::mods_dir()
                    .and_then(|dir| modinstall::install(&dir))
                    .map(|i| {
                        let warn = if modinstall::factorio_running() {
                            " Factorio is running: it keeps the old mod until restarted."
                        } else {
                            ""
                        };
                        format!(
                            "Mod {} installed ({}). Restart Factorio to load it.{warn}",
                            engineer_core::VERSION,
                            i.target.display()
                        )
                    });
                self.notice(r);
                self.push_mod();
            }
            Action::SaveModZip => {
                let dir = modinstall::downloads_dir();
                let r = dir
                    .clone()
                    .and_then(|dir| modinstall::write_zip(&dir))
                    .map(|p| {
                        format!(
                            "Saved {}: send it to anyone joining your game.",
                            p.display()
                        )
                    });
                if let (true, Ok(dir)) = (r.is_ok(), &dir) {
                    open_folder(dir);
                }
                self.notice(r);
            }
            Action::CheckUpdates => {
                let me = self.clone();
                tokio::task::spawn_local(async move { me.check_updates(false).await });
            }
            // Handled by the window (it quits first, then starts the new file).
            Action::RestartIntoUpdate => {}
            Action::InstallUpdate => {
                let me = self.clone();
                tokio::task::spawn_local(async move { me.install_update().await });
            }
            Action::Rollback => {
                let r = updating::layout(&opts).and_then(|l| updating::rollback(&l));
                self.notice(r.map(|v| {
                    format!("Going back to {v}: it is put in place when you quit the app.")
                }));
                self.push_self_update();
            }
            Action::RefreshModels => self.refresh_models(),
            Action::OpenCodeRefresh => self.refresh_models(),
            Action::OpenCodeLogin => self.opencode_terminal("login"),
            Action::OpenCodeLoadProviders => {
                self.send(Update::Busy(Some(
                    "Asking OpenCode for its providers (a few seconds)".into(),
                )));
                let r = tokio::task::spawn_blocking(|| {
                    use ai_engineer::{opencode as oc, opencode_api as api};
                    let path = oc::find(None).ok_or("OpenCode isn't installed.")?;
                    let home = oc::home(None)?;
                    api::Server::start(&path, &home)?.integrations()
                })
                .await
                .unwrap_or_else(|_| Err("OpenCode's provider list couldn't be read.".into()));
                self.send(Update::Busy(None));
                match r {
                    Ok(list) => self.send(Update::OpenCodeProviders(list)),
                    Err(e) => self.notice(Err(e)),
                }
            }
            Action::OpenCodeConnect { integration, key } => {
                self.send(Update::Busy(Some("Signing in for OpenCode".into())));
                let id = integration.clone();
                let r = tokio::task::spawn_blocking(move || {
                    use ai_engineer::{opencode as oc, opencode_api as api};
                    let path = oc::find(None).ok_or("OpenCode isn't installed.")?;
                    let home = oc::home(None)?;
                    api::Server::start(&path, &home)?.connect_key(&id, &key.0)
                })
                .await
                .unwrap_or_else(|_| Err("The sign-in couldn't be done.".into()));
                self.send(Update::Busy(None));
                let recorded = r.is_ok().then(|| ai_engineer::opencode::touch_signin(None));
                self.notice(r.map(|()| {
                    let mut text = format!("Signed in to {integration} for OpenCode (for the app only; your own OpenCode is not changed).");
                    if let Some(Err(why)) = recorded {
                        text.push(' ');
                        text.push_str(&why);
                    }
                    text
                }));
                self.refresh_models();
            }
            Action::OpenCodeSignOut { integration } => {
                self.send(Update::Busy(Some("Signing out for OpenCode".into())));
                let id = integration.clone();
                let r = tokio::task::spawn_blocking(move || {
                    use ai_engineer::{opencode as oc, opencode_api as api};
                    let path = oc::find(None).ok_or("OpenCode isn't installed.")?;
                    let home = oc::home(None)?;
                    api::sign_out(&path, &home, &id)
                })
                .await
                .unwrap_or_else(|_| Err("The sign-out couldn't be done.".into()));
                self.send(Update::Busy(None));
                let recorded = r.is_ok().then(|| ai_engineer::opencode::touch_signin(None));
                self.notice(r.map(|()| {
                    let mut text = format!("Signed out of {integration} for OpenCode.");
                    if let Some(Err(why)) = recorded {
                        text.push(' ');
                        text.push_str(&why);
                    }
                    text
                }));
                self.refresh_models();
            }
            Action::DetectGame => self.send(Update::Factorio(detect_factorio())),
            Action::Wizard { input, start } => {
                if let Brain::Claude { key, .. } = &input.brain {
                    self.send(Update::Busy(Some("Checking the key with Anthropic".into())));
                    let key = key.trim().to_string();
                    let checked = tokio::task::spawn_blocking(move || {
                        ConsoleHost::new().check_anthropic_key(&key)
                    })
                    .await;
                    self.send(Update::Busy(None));
                    if let Ok(Err(KeyCheck::Rejected)) = checked {
                        self.send(Update::WizardError(
                            "Anthropic didn't accept this key.".into(),
                        ));
                        return;
                    }
                }
                self.send(Update::Busy(Some("Saving settings".into())));
                let result = tokio::task::spawn_blocking(move || {
                    let saved = commands::load_plain(&opts).ok().flatten();
                    commands::wizard_finish(&opts, &input, saved.as_ref(), false)
                })
                .await
                .unwrap_or_else(|_| Err("The settings couldn't be saved.".into()));
                self.send(Update::Busy(None));
                match result {
                    Ok(_) => {
                        self.send(Update::WizardDone);
                        self.notice(Ok("Settings saved.".into()));
                        self.refresh_models();
                        self.push_overview();
                        if start {
                            self.start();
                        }
                    }
                    Err(e) => self.send(Update::WizardError(e)),
                }
            }
        }
    }

    /// OpenCode's own sign-in or sign-out in a terminal (interactive; its home is the app's, not the owner's), then a look every
    /// few seconds until what is signed in changes, so the provider picker follows.
    fn opencode_terminal(self: &Rc<Self>, verb: &'static str) {
        use ai_engineer::opencode as oc;
        let Some(path) = oc::find(None) else {
            return self.notice(Err("OpenCode isn't installed.".into()));
        };
        let home = match oc::home(None) {
            Ok(h) => h,
            Err(e) => return self.notice(Err(e)),
        };
        let before = oc::signed_in(&path, &home);
        match oc::open_terminal(&path, &home, &["auth", verb]) {
            Err(e) => self.notice(Err(e)),
            Ok(term) => {
                self.notice(Ok(format!(
                    "A terminal ({term}) opened for OpenCode's own {}. It is for the app only; your own OpenCode is not changed.",
                    if verb == "login" { "sign-in" } else { "sign-out" }
                )));
                // One look at a time, ending five minutes after the terminal opened; a new sign-in replaces it.
                if let Some(old) = self.oc_poll.borrow_mut().take() {
                    old.abort();
                }
                let me = self.clone();
                *self.oc_poll.borrow_mut() = Some(tokio::task::spawn_local(async move {
                    let changed = poll_until(
                        async || {
                            tokio::task::spawn_blocking(read_opencode)
                                .await
                                .map(|i| i.signed)
                                .ok()
                        },
                        |now| now.as_ref().is_some_and(|n| *n != before),
                        OPENCODE_POLL_EVERY,
                        OPENCODE_POLL_FOR,
                    )
                    .await;
                    if changed.is_some() {
                        if let Err(why) = ai_engineer::opencode::touch_signin(None) {
                            me.notice(Err(why));
                        }
                        me.refresh_models();
                    }
                }));
            }
        }
    }

    /// The mod in the mods folder, for Settings and the Status warning.
    fn push_mod(&self) {
        if let Ok(dir) = modinstall::mods_dir() {
            self.send(Update::Mod(modinstall::status(&dir)));
        }
    }

    /// What the updater knows, for Settings.
    fn push_self_update(&self) {
        let layout = updating::layout(&self.opts);
        let mut su = self.su.borrow_mut();
        if updater_appimage::running_single_file().is_some() {
            // A one-file install (AppImage, Windows .exe) updates by saving the new file next to itself; there is no staged bundle or rollback.
            su.off = updater::UPDATE_PUBLIC_KEY
                .trim()
                .is_empty()
                .then(|| updating::NO_KEY.to_string());
            su.previous = None;
            su.staged = None;
            self.send(Update::SelfUpdate(su.clone()));
            return;
        }
        match &layout {
            Err(why) => {
                su.off = Some(why.clone());
                su.previous = None;
                su.staged = None;
            }
            Ok(l) => {
                su.off = updater::UPDATE_PUBLIC_KEY
                    .trim()
                    .is_empty()
                    .then(|| updating::NO_KEY.to_string());
                su.previous = l.previous_version();
                su.staged = l.pending().map(|p| {
                    let what = match p.action {
                        updater::Action::Update => "update",
                        updater::Action::Rollback => "rollback",
                    };
                    format!("{what} {}", p.version)
                });
                su.interrupted = l.interrupted();
            }
        }
        self.send(Update::SelfUpdate(su.clone()));
    }

    /// Looks at GitHub; with the policy on auto it also downloads what it finds (it installs when the app is quit).
    async fn check_updates(self: &Rc<Self>, auto: bool) {
        let policy = load_app_settings(&self.opts).updates;
        if policy == UpdatePolicy::Off {
            if !auto {
                self.send(Update::Release(
                    "Updates are off: nothing is looked up.".into(),
                ));
            }
            return;
        }
        if !auto {
            self.send(Update::Busy(Some("Checking for updates".into())));
        }
        let looked = match updates::fetch_latest(updates::UPDATE_REPO).await {
            Ok(r) => updating::newer(&r).map(|i| (r, i)),
            Err(e) => Err(e),
        };
        let text = match looked {
            Ok((release, Some(i))) => {
                self.su.borrow_mut().available = Some(i.latest.clone());
                if policy == UpdatePolicy::Auto {
                    match self.stage(&release).await {
                        Ok(v) => staged_text(&v),
                        Err(e) => format!(
                            "Version {} is available. It can't be installed from here: {e}",
                            i.latest
                        ),
                    }
                } else {
                    format!("Version {} is available: {}", i.latest, i.url)
                }
            }
            Ok((_, None)) => {
                self.su.borrow_mut().available = None;
                format!("Up to date ({}).", engineer_core::VERSION)
            }
            Err(e) => format!("Couldn't check for updates: {e}"),
        };
        if !auto {
            self.send(Update::Busy(None));
        }
        self.send(Update::Release(text));
        self.push_self_update();
    }

    async fn stage(&self, release: &serde_json::Value) -> Result<String, String> {
        if let Some((running, kind)) = updater_appimage::running_single_file() {
            // Already downloaded and saved for this very version: don't fetch it again.
            let tag = release["tag_name"]
                .as_str()
                .map(|t| t.trim_start_matches('v'));
            if let (Some(v), Some(saved)) = (tag, self.su.borrow().restart.clone())
                && saved.is_file()
                && saved.file_name().and_then(|n| n.to_str()) == Some(kind.asset(v).as_str())
            {
                return Ok(v.to_string());
            }
            let (v, path) = updater_appimage::install_single(
                kind,
                &updater::HttpFetcher,
                updater::UPDATE_PUBLIC_KEY,
                release,
                updates::UPDATE_REPO,
                &running,
                engineer_core::VERSION,
            )
            .await?;
            self.su.borrow_mut().restart = Some(path);
            return Ok(v);
        }
        let layout = updating::layout(&self.opts)?;
        updating::stage_release(
            &updater::HttpFetcher,
            &layout,
            updater::UPDATE_PUBLIC_KEY,
            release,
            updater::current_target(),
        )
        .await
    }

    /// The "Install update" button: download and check the latest release now.
    async fn install_update(self: &Rc<Self>) {
        self.send(Update::Busy(Some("Downloading the update".into())));
        let r = match updates::fetch_latest(updates::UPDATE_REPO).await {
            Ok(release) => self.stage(&release).await,
            Err(e) => Err(format!("Couldn't check for updates: {e}")),
        };
        self.send(Update::Busy(None));
        self.notice(r.map(|v| staged_text(&v)));
        self.push_self_update();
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

/// What to tell after an update was downloaded and checked (a bundle installs on quit; an AppImage is saved beside the old one).
fn staged_text(v: &str) -> String {
    if let Some((_, kind)) = updater_appimage::running_single_file() {
        format!(
            "Version {v} is downloaded, signature-checked and saved next to this {} (the old file stays). Restart to use it.",
            kind.noun()
        )
    } else {
        format!(
            "Version {v} is downloaded and checked: it is installed when you quit the app. The version you have now is kept."
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn the_window_keeps_one_catalog_while_the_settings_are_the_same_and_watches_the_signin_marker()
    {
        let made = std::cell::Cell::new(0);
        let make = |_: Config| {
            made.set(made.get() + 1);
            ModelCatalog::with_clock(
                Config::default(),
                Rc::new(ai_engineer::opencode::real_deps(ConfigOptions::default())),
            )
        };
        let config = Config::default();
        let (c1, cat1) = reused_or_made(None, &config, make);
        assert_eq!(made.get(), 1);
        let current = (c1, cat1.clone());
        let (_, same) = reused_or_made(Some(&current), &config, make);
        assert!(
            Rc::ptr_eq(&cat1, &same),
            "unchanged settings: the same catalog"
        );
        assert_eq!(made.get(), 1);
        let changed = Config {
            effort: "high".into(),
            ..Default::default()
        };
        let (_, other) = reused_or_made(Some(&current), &changed, make);
        assert!(!Rc::ptr_eq(&cat1, &other), "changed settings: a new one");
        assert_eq!(made.get(), 2);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_catalog_the_window_makes_watches_the_signin_marker_like_the_games_list() {
        let dir = std::env::temp_dir().join(format!("aie-wk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let login = engineer_core::cli::driver::opencode_login(&dir.join("cli")).1;
        std::fs::create_dir_all(login.parent().unwrap()).unwrap();
        let opts = ConfigOptions {
            data_dir: Some(dir.clone()),
            // (No coding CLI is looked for: the look finds nothing and ends at once.)
            cli_path: Some(dir.join("none").to_string_lossy().into_owned()),
            ..Default::default()
        };
        let catalog = make_catalog(Config::default(), &opts);
        catalog.refresh().await;
        assert!(!catalog.stale(), "just looked");
        ai_engineer::opencode::touch_signin(ai_engineer::opencode::root_of(&opts).as_deref())
            .unwrap();
        assert!(
            catalog.stale(),
            "a sign-in made elsewhere makes the next look due"
        );
        catalog.refresh().await;
        assert!(!catalog.stale());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_sign_in_look_is_one_at_a_time_ends_at_its_deadline_and_stops_when_it_changed() {
        // Never changes: ends at the limit, and no two reads overlap.
        let (reading, overlaps, reads) = (Cell::new(false), Cell::new(0), Cell::new(0));
        let none = poll_until(
            async || {
                if reading.replace(true) {
                    overlaps.set(overlaps.get() + 1);
                }
                tokio::time::sleep(Duration::from_millis(3)).await;
                reads.set(reads.get() + 1);
                reading.set(false);
                0
            },
            |v| *v != 0,
            Duration::from_millis(10),
            Duration::from_millis(120),
        )
        .await;
        assert!(none.is_none());
        assert_eq!(overlaps.get(), 0);
        assert!(reads.get() >= 3 && reads.get() <= 12, "{}", reads.get());
        // Changes on the third look: returned at once, no more looks.
        let n = Cell::new(0);
        let got = poll_until(
            async || {
                n.set(n.get() + 1);
                n.get()
            },
            |v| *v == 3,
            Duration::from_millis(5),
            Duration::from_secs(5),
        )
        .await;
        assert_eq!(got, Some(3));
        assert_eq!(n.get(), 3);
        assert_eq!(OPENCODE_POLL_FOR, Duration::from_secs(300));
    }
}
