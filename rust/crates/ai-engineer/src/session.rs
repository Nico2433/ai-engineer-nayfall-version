//! The running app: connect to Factorio over RCON, pair, and keep a runner polling. Terminal commands: `model` lists the models (the default's and each engineer's), `model <provider> <model>`
//! makes one the default (engineers without a model of their own follow it), `model set --engineer <id|#n> <provider> <model>`
//! and `model set --all <provider> <model>` give engineers a model of their own.
use crate::supervisor::{Env, SharedSwitcher, Supervisor, Who, choice_holds};
use engineer_core::agent::Agent;
use engineer_core::api::Signal;
use engineer_core::catalog::{Picked, ProfileSwitch, Profiles, listing, pick};
use engineer_core::config::{
    Binding, Config, ConfigError, ConfigOptions, RconSettings, config_path_text, resolve_credential,
};
use engineer_core::connections;
use engineer_core::credentials::Slot;
use engineer_core::detect::DetectionSource;
use engineer_core::failure::Front;
use engineer_core::game::{Bridge, RconGame, is_not_paired, new_pairing_code, protocol_mismatch};
use engineer_core::inference::{DEFAULT_SLOTS, QueueSet};
use engineer_core::rcon::{Rcon, RconError, stale_listener, waiting_line};
use engineer_core::runner::{Backend, ProfileSwitcher};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

pub use crate::events::log;
use crate::events::{Event, emit};

/// Why a session ended: the connection was lost (try again), or it can't go on without the owner.
#[derive(Debug)]
pub enum Ended {
    Lost(String),
    /// The game let this app go: a new code is asked for at once (nothing is wrong with the connection).
    Unpaired,
    /// Stop was pressed.
    Stopped,
    /// Another address or password for the game was saved: the session is opened again there.
    Moved,
    Fatal(String),
}

impl From<String> for Ended {
    fn from(e: String) -> Ended {
        Ended::Lost(e)
    }
}

/// A model switch waiting for a paired runner: name, the pairing it was chosen under, and the save's session.
type QueuedModel = (String, Option<i64>, Option<String>);

/// Where a game is, and the credential it is asked with (which one, not its value).
type GameAt = Option<(String, i64, Option<Binding>)>;

/// The state the terminal and the sessions share.
pub struct Shell {
    pub profiles: Rc<Profiles>,
    backend: RefCell<Backend>,
    supervisor: RefCell<Option<Rc<Supervisor>>>,
    /// The inference queues of the local endpoints: kept across reconnects (a request still queued or out when the connection
    /// dropped is cancelled by its own host; the endpoint's slots are never forgotten and handed out twice).
    queues: Rc<QueueSet>,
    /// A switch asked for while there was no paired runner; `pairing`: chosen in game under that pairing.
    queued_model: RefCell<Option<QueuedModel>>,
    /// The owner asked to let this app's pairing go (the window's Unpair, the terminal's `unpair`): the session does it.
    unpair_asked: Cell<bool>,
    /// The owner pressed Stop: whatever the run waits for is left, and its engineers are let go.
    stop_asked: Signal,
    /// The game the session is for.
    playing: RefCell<GameAt>,
}

impl Shell {
    /// The app's session. The providers and models found on this machine (the coding CLIs installed and accepted, the
    /// configured servers' models) appear beside the saved ones, in the terminal's `model` and in the game's list: the
    /// detection runs in the background (so this must be called where `spawn_local` works), the first answer a moment
    /// after the start, and the game's list follows it.
    pub fn new(config: Config, options: ConfigOptions, backend: Backend) -> Rc<Shell> {
        let found = Rc::new(crate::opencode::detection(config.clone(), &options));
        Shell::with_detection(config, options, backend, found)
    }

    pub fn with_detection(
        config: Config,
        options: ConfigOptions,
        backend: Backend,
        found: Rc<dyn DetectionSource>,
    ) -> Rc<Shell> {
        let profiles = Profiles::with_detection(config, options, found);
        Rc::new(Shell {
            profiles,
            backend: RefCell::new(backend),
            supervisor: RefCell::new(None),
            queues: QueueSet::new(DEFAULT_SLOTS),
            queued_model: RefCell::new(None),
            unpair_asked: Cell::new(false),
            stop_asked: Signal::new(),
            playing: RefCell::new(None),
        })
    }

    /// Ends the run (`run_until_fatal` returns once every engineer's turn is over).
    pub fn stop(&self) {
        self.stop_asked.abort();
    }

    /// The game's address as the settings in use have it.
    fn game_at(&self) -> GameAt {
        let config = self.profiles.config.borrow();
        let binding = config.credentials.as_ref().and_then(|c| c.get(&Slot::Rcon));
        let game = config.rcon.as_ref()?;
        Some((game.host.clone(), game.port, binding.cloned()))
    }

    /// The game to connect to from now on, its password read when it isn't in memory (another address was saved).
    async fn next_game(&self, options: &ConfigOptions) -> Result<RconSettings, Ended> {
        // (A game that follows Factorio's own settings here takes them as they are now.)
        let follows =
            connections::chosen(&self.profiles.config.borrow()).is_some_and(|c| c.factorio);
        if follows {
            let options = options.clone();
            let done = tokio::task::spawn_blocking(move || {
                crate::games::factorio_here().map_or(Ok(false), |ini| {
                    crate::games::follow_factorio(&options, &ini)
                })
            });
            match done.await {
                Ok(Ok(true)) => self.profiles.merge_saved(),
                Ok(Err(e)) => log(&format!("Couldn't take Factorio's RCON settings: {e}")),
                _ => {}
            }
        }
        *self.playing.borrow_mut() = self.game_at();
        let config = self.profiles.config.borrow().clone();
        let mut game = config.rcon.clone().expect("settings have RCON");
        if game.password.is_empty() {
            let (options, asked) = (options.clone(), config.clone());
            let found = tokio::task::spawn_blocking(move || {
                resolve_credential(&asked, Slot::Rcon, &options)
            });
            let found = found.await.unwrap_or_default();
            let Some(password) = found.value else {
                let why = found.missing.unwrap_or_else(|| "none was given".into());
                let port = config.rcon.as_ref().map_or(0, |r| r.port);
                let title = connections::title(&config, &game.host, port);
                return Err(Ended::Fatal(format!(
                    "{title}: {}",
                    ConfigError::credential(Slot::Rcon, &why)
                )));
            };
            game.password = password;
        }
        Ok(game)
    }

    /// Returns when another address or password for the game was saved.
    async fn game_moved(&self) {
        while self.game_at() == *self.playing.borrow() {
            tokio::time::sleep(Duration::from_millis(500)).await;
            self.profiles.merge_saved();
        }
    }

    /// `work`, or `Ended::Stopped` as soon as Stop is pressed, or `Ended::Moved` when it is about a game that is no longer the one.
    async fn while_wanted<T>(
        &self,
        work: impl Future<Output = Result<T, Ended>>,
    ) -> Result<T, Ended> {
        tokio::select! {
            biased;
            () = self.stop_asked.cancelled() => Err(Ended::Stopped),
            () = self.game_moved() => Err(Ended::Moved),
            done = work => done,
        }
    }

    /// Lets every engineer of the session go: their turns are aborted and drained (a late reply must not land in a history,
    /// act in the game or spend the next session's loads).
    pub async fn let_go(&self) {
        let Some(supervisor) = self.supervisor.borrow_mut().take() else {
            return;
        };
        supervisor.shutdown().await;
        // (The next session starts with the default as it is now: another model, or the same with other settings.)
        *self.backend.borrow_mut() = supervisor.default_backend();
        // A newer request typed meanwhile wins over the one the old supervisor held.
        if let Some(p) = supervisor.pending_request() {
            *self.queued_model.borrow_mut() = Some(p);
        }
    }

    /// Terminal commands while the app runs.
    pub fn command(&self, line: &str) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some((word, rest)) = words.split_first() else {
            return;
        };
        if *word == "unpair" {
            if self.supervisor.borrow().is_none() {
                log("This app isn't paired: nothing to let go of.");
            } else {
                self.unpair_asked.set(true);
            }
            return;
        }
        if *word != "model" {
            println!(
                "Commands: unpair (let this app go, to get a new pairing code), model (list the providers and models), model <provider> <model> (the default), model set --engineer <id|#n> <provider> <model>, model set --all <provider> <model>."
            );
            return;
        }
        let pending = self
            .supervisor
            .borrow()
            .as_ref()
            .and_then(|s| s.pending_model())
            .or_else(|| self.queued_model.borrow().as_ref().map(|q| q.0.clone()));
        let list = self.profiles.choices();
        if rest.is_empty() {
            for l in listing(&list, &self.profiles.active(), pending.as_deref()) {
                println!("{l}");
            }
            if let Some(s) = self.supervisor.borrow().as_ref() {
                for r in s.rows() {
                    println!(
                        "  #{} {} (id {}): {}{}{}",
                        r.number,
                        r.name,
                        r.id,
                        r.model_label,
                        if r.own_model { "" } else { " (the default)" },
                        r.switching
                            .as_ref()
                            .map(|n| format!(" -> {n}"))
                            .unwrap_or_default()
                    );
                }
            }
            println!(
                "Default for engineers without a model of their own: model <provider> <model>  (or model <name>)\nOne engineer: model set --engineer <id|#n> <provider> <model>   Every engineer: model set --all <provider> <model>"
            );
            return;
        }
        // `model set --engineer <id|#n> ...` / `model set --all ...`: a model of their own for some engineers.
        let (who, rest) = match rest {
            ["set", "--engineer", w, more @ ..] => match Who::parse(w) {
                Some(who) if who != Who::All => (Some(who), more),
                _ => {
                    log(&format!(
                        "No engineer is called \"{w}\": use its id, or #n for its number (`model` lists them)."
                    ));
                    return;
                }
            },
            ["set", "--all", more @ ..] => (Some(Who::All), more),
            ["set", more @ ..] => (None, more),
            _ => (None, rest),
        };
        if rest.is_empty() {
            log(
                "Say which model: model set --engineer <id|#n> <provider> <model>. `model` lists them.",
            );
            return;
        }
        // `model set --engineer <id|#n> default`: no model of its own, it runs on the default again.
        if let (Some(who), ["default"]) = (who, rest) {
            let sup = self.supervisor.borrow().clone();
            match sup.map(|s| s.follow_default(who)) {
                None => log("Not connected to a game yet: there are no engineers to change."),
                Some(Err(e)) => log(&e),
                Some(Ok(asked)) => {
                    for (id, number, engineer) in asked {
                        log(&format!(
                            "#{number} {engineer} (id {id}): back on the default model once its current turn ends."
                        ));
                    }
                }
            }
            return;
        }
        // `=name`: exactly that profile (what the window sends: a name is never taken for a provider).
        let exact = match rest {
            [w] => w.strip_prefix('=').map(str::to_string),
            _ => None,
        };
        let picked = match exact {
            Some(n) if list.iter().any(|c| c.profile.name() == n) => Picked::Name(n),
            Some(n) => Picked::Problem(format!("There's no model called \"{n}\".")),
            None => pick(&list, rest),
        };
        match picked {
            Picked::Problem(p) => log(&format!("{p} Type model to list them.")),
            Picked::Models { models, provider } => {
                for c in models {
                    println!("  {:<28} {}", c.model, c.model_label);
                }
                println!("Choose with: model {provider} <model>");
            }
            Picked::Name(name) => {
                if let Some(who) = who {
                    // (Engineers exist only while the app is paired with a game.)
                    let sup = self.supervisor.borrow().clone();
                    match sup.map(|s| s.request_engineer_model(who, &name)) {
                        None => log(
                            "Not connected to a game yet: there are no engineers to give a model.",
                        ),
                        Some(Err(e)) => log(&e),
                        Some(Ok(asked)) => {
                            for (id, number, engineer) in asked {
                                log(&format!(
                                    "#{number} {engineer} (id {id}): switching to {name} once its current turn ends."
                                ));
                            }
                        }
                    }
                    return;
                }
                let busy = match self.supervisor.borrow().as_ref() {
                    Some(s) => {
                        s.request_model(&name, None);
                        s.busy()
                    }
                    None => {
                        *self.queued_model.borrow_mut() = Some((name.clone(), None, None));
                        false
                    }
                };
                log(&format!(
                    "Making {name} the default model{}.",
                    if busy {
                        "; engineers without a model of their own switch as each turn ends"
                    } else {
                        ""
                    }
                ));
            }
        }
    }

    /// Gets a local model loaded and its prompt and tools cached once paired (or switched to), not on the owner's first message.
    /// The task belongs to the engineer's host: cancelled with it, and a request it waits with leaves the queue.
    fn warm(agent: &Rc<Agent>) -> Option<tokio::task::JoinHandle<()>> {
        agent.warm_up_request()?;
        let agent = agent.clone();
        Some(tokio::task::spawn_local(async move {
            let started = std::time::Instant::now();
            // (Ollama not running yet: the first request says so.)
            if let Some(Ok(())) = agent.warm_up().await {
                log(&format!(
                    "Local model ready ({:.1}s)",
                    started.elapsed().as_secs_f64()
                ));
            }
        }))
    }
}

/// Connects to the game's RCON, waiting for it to open (`quiet`: trying again a game that has no mod, already said). Err: the password was rejected (nothing to wait for).
async fn connect(r: &RconSettings, title: &str, quiet: bool) -> Result<Rcon, Ended> {
    let mut warned = false;
    let mut told_stale = false;
    emit(Event::Connecting);
    loop {
        let mut rcon = Rcon::new(r.options().map_err(Ended::Fatal)?);
        match rcon.connect().await {
            Ok(()) => {
                // (Said when the game had to be waited for too: a game that got the mod and was restarted is a new start.)
                if !quiet || warned {
                    log(&format!("Connected to Factorio at {}:{}", r.host, r.port));
                }
                emit(Event::Connected {
                    host: r.host.clone(),
                    port: r.port,
                });
                return Ok(rcon);
            }
            Err(e) => {
                // (The port players join by is given by mistake: the reason says so.)
                let why = connections::with_port_warning(e.to_string(), r.port);
                if let RconError::Password = e {
                    return Err(Ended::Fatal(format!(
                        "Factorio at {title} rejected the RCON password. Enter the right one {}.",
                        Front::current().key_settings(Slot::Rcon)
                    )));
                }
                if !warned {
                    log(&format!(
                        "Can't reach {title}: {}.",
                        why.trim_end_matches('.')
                    ));
                    log(&waiting_line(&r.host, r.port as u16));
                    emit(Event::Waiting {
                        target: title.to_string(),
                        why: why.trim_end_matches('.').to_string(),
                        stale: None,
                    });
                }
                warned = true;
                // (Factorio was started before config.ini named this address: say so once, precisely.)
                if !told_stale && let Some(line) = stale_listener(&r.host, r.port as u16).await {
                    log(&format!(
                        "Waiting for Factorio at {}:{}. {line}",
                        r.host, r.port
                    ));
                    emit(Event::Waiting {
                        target: title.to_string(),
                        why: why.trim_end_matches('.').to_string(),
                        stale: Some(line),
                    });
                    told_stale = true;
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}

/// Pairs with the game. Err(Fatal): a mod of another protocol (it won't fix itself by trying again).
async fn pair(game: &RconGame) -> Result<Value, Ended> {
    let mut issued: Option<tokio::time::Instant> = None;
    // The code the mod says stands (none: a mod of 0.2.79, which says nothing of it).
    let mut standing: Option<String> = None;
    loop {
        let hello = game.hello().await.map_err(Ended::Lost)?;
        // A mismatch won't fix itself by reconnecting: stop instead of retrying.
        if let Some(m) = protocol_mismatch(&hello) {
            return Err(Ended::Fatal(m));
        }
        if hello["paired"] == true {
            return Ok(hello);
        }
        // A mod that keeps the code is asked every time which one stands. An older one takes each code offered, so it is
        // offered a new one only before it forgets the last.
        if standing.is_some() || issued.is_none_or(|t| t.elapsed() > Duration::from_secs(9 * 60)) {
            let code = new_pairing_code();
            let answer = game.pair(&code).await.map_err(Ended::Lost)?;
            // (Paired meanwhile: the next hello says so.)
            if answer["paired"] != true {
                issued = Some(tokio::time::Instant::now());
                match answer["code"].as_str() {
                    Some(kept) if standing.as_deref() == Some(kept) => {}
                    Some(kept) => {
                        standing = Some(kept.into());
                        emit(Event::PairingCode(kept.into()));
                    }
                    None => emit(Event::PairingCode(code)),
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn session(shell: &Rc<Shell>, rcon: Rcon, options: &ConfigOptions) -> Result<(), Ended> {
    let app_id = shell.profiles.config.borrow().app_id.clone();
    let game = Rc::new(RconGame::new(rcon, &app_id));
    let hello = shell.while_wanted(pair(&game)).await?;
    let session_id = hello["session"].as_str().unwrap_or("session").to_string();
    log(&format!(
        "Paired with {} (save {session_id}). Say hi with /ai in game.",
        hello["owner"].as_str().unwrap_or("the owner")
    ));
    emit(Event::Paired {
        owner: hello["owner"].as_str().unwrap_or("the owner").to_string(),
        save: session_id.clone(),
    });
    // The tools come from the mod, so the model sees exactly what this mod version can do.
    let catalog = engineer_core::tools::Catalog::new(&game.tools().await?);
    let conversations = options.dir(true)?.join("conversations");
    let backend = shell.backend.borrow().clone();
    let inner: Rc<dyn ProfileSwitcher> = Rc::new(ProfileSwitch {
        profiles: shell.profiles.clone(),
        settings_path: config_path_text(options),
        // (Warming is the supervisor's: each host owns its warm-up.)
        after: Box::new(|_, _| {}),
        seen: Default::default(),
    });
    // One inference queue per local endpoint, shared by every engineer the owner has.
    let switcher = SharedSwitcher::new(inner, shell.queues.clone(), backend);
    let env = Env {
        conversations,
        session: session_id,
        catalog,
        log: Rc::new(log),
        on_status: Some(Rc::new(|s: &str| emit(Event::Doing(s.to_string())))),
        on_engineers: Some(Rc::new(|rows| emit(Event::Engineers(rows)))),
        warm: Some(Rc::new(|agent: &Rc<Agent>| Shell::warm(agent))),
        settings_path: config_path_text(options),
    };
    let bridge: Rc<dyn Bridge> = Rc::new(game.clone());
    let supervisor = Supervisor::new(bridge, env, switcher);
    // A switch asked for while disconnected, or not applied before the connection dropped. An in-game choice only under
    // the pairing it was made in; the terminal's always.
    if let Some((name, pairing, save)) = shell.queued_model.borrow_mut().take() {
        let holds = choice_holds(
            pairing,
            save.as_deref(),
            hello["pairing"].as_i64(),
            hello["session"].as_str(),
        );
        if !holds {
            log(&format!(
                "model: dropped {name}, chosen in game before the app was paired again or another save was loaded"
            ));
        } else {
            supervisor.restore_request(&name, pairing, save);
        }
    }
    *shell.supervisor.borrow_mut() = Some(supervisor.clone());
    shell.unpair_asked.set(false);
    // (Left while a turn is under way, for the console: it can't ask a running app.)
    let turn = crate::games::turn_marker(options);
    let rounds = async {
        loop {
            if shell.unpair_asked.take() {
                match game.unpair().await {
                    Ok(()) => return Err(Ended::Unpaired),
                    Err(e) => log(&format!("Couldn't let go of the pairing: {e}")),
                }
            }
            if let Err(e) = supervisor.tick().await {
                return Err(if is_not_paired(&e) {
                    Ended::Unpaired
                } else {
                    Ended::Lost(e)
                });
            }
            crate::games::mark_turn(turn.as_deref(), supervisor.busy());
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    };
    let ended = shell.while_wanted(rounds).await;
    // (Before the session is opened again, and before Stop is said to be done. No engineer's call reaches the game from here on.)
    shell.let_go().await;
    crate::games::mark_turn(turn.as_deref(), false);
    game.close().await;
    ended
}

/// Runs until it is stopped: connect, pair, poll; reconnect when the game connection drops. Returns a reason that needs the
/// owner (a rejected RCON password, a mod of another protocol), or None after `Shell::stop`.
pub async fn run_until_fatal(
    shell: Rc<Shell>,
    options: ConfigOptions,
    commands: Option<tokio::sync::mpsc::UnboundedReceiver<String>>,
) -> Option<String> {
    if let Some(mut rx) = commands {
        let s = shell.clone();
        tokio::task::spawn_local(async move {
            while let Some(line) = rx.recv().await {
                s.command(&line);
            }
        });
    }
    // (A game without the mod answers at once, every time: said once, then asked quietly until it has it or something else happens.)
    let mut no_mod = false;
    loop {
        let connected = match shell.next_game(&options).await {
            Ok(game) => {
                let title =
                    connections::title(&shell.profiles.config.borrow(), &game.host, game.port);
                shell.while_wanted(connect(&game, &title, no_mod)).await
            }
            Err(e) => Err(e),
        };
        let ended = match connected {
            Ok(rcon) => session(&shell, rcon, &options).await,
            Err(e) => Err(e),
        };
        match ended {
            Ok(()) => {}
            Err(Ended::Stopped) => return None,
            Err(Ended::Fatal(m)) => return Some(m),
            Err(Ended::Moved) => {
                no_mod = false;
                let config = shell.profiles.config.borrow();
                match connections::chosen(&config) {
                    Some(c) if connections::list(&config).len() > 1 => {
                        log(&format!("Now using the game \"{}\": connecting.", c.name))
                    }
                    _ => log("The game's address or password was changed: connecting again."),
                }
            }
            Err(Ended::Unpaired) => {
                log(
                    "This app is no longer paired (the game let it go): no engineer plays with its models now. Asking for a new pairing code.",
                );
                emit(Event::Unpaired);
            }
            Err(Ended::Lost(e)) => {
                let again = no_mod;
                no_mod = engineer_core::game::is_no_mod(&e);
                if no_mod && !again {
                    log(&format!("Connected, but {e}."));
                } else if !no_mod {
                    log(&format!("Lost the game connection: {e}"));
                }
                emit(Event::Disconnected { why: e, no_mod });
                let pause = tokio::time::sleep(Duration::from_secs(if no_mod { 5 } else { 2 }));
                tokio::select! { () = pause => {} () = shell.stop_asked.cancelled() => {} }
            }
        }
    }
}

/// The console's run: as `run_until_fatal`, and a fatal reason ends the process.
pub async fn run_forever(
    shell: Rc<Shell>,
    options: ConfigOptions,
    commands: Option<tokio::sync::mpsc::UnboundedReceiver<String>>,
) -> ! {
    if let Some(why) = run_until_fatal(shell, options, commands).await {
        log(&why);
    }
    std::process::exit(1);
}
