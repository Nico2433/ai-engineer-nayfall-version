//! The running app: connect to Factorio over RCON, pair, and keep a runner polling (port of the bottom half of
//! app/src/main.ts). Terminal commands: `model` lists the models, `model <provider> <model>` switches.
use engineer_core::agent::Agent;
use engineer_core::catalog::{Picked, ProfileSwitch, Profiles, listing, pick};
use engineer_core::config::{Config, ConfigOptions, config_path, data_dir};
use engineer_core::detect::{DetectionSource, ModelCatalog, RealDeps};
use engineer_core::game::{RconGame, protocol_mismatch};
use engineer_core::prompt::WorldFacts;
use engineer_core::rcon::{Rcon, RconOptions};
use engineer_core::runner::{
    Backend, FileStore, ProfileSwitcher, Runner, RunnerOptions, room_warning,
};
use engineer_core::tips::{TIP_MAX, TIPS_MAX, fit_tips};
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

pub use crate::events::log;
use crate::events::{Event, emit};

/// The state the terminal and the sessions share.
/// Why a session ended: the connection was lost (try again), or it can't go on without the owner.
#[derive(Debug)]
pub enum Ended {
    Lost(String),
    Fatal(String),
}

impl From<String> for Ended {
    fn from(e: String) -> Ended {
        Ended::Lost(e)
    }
}

pub struct Shell {
    pub config: Config,
    pub profiles: Rc<Profiles>,
    backend: RefCell<Backend>,
    runner: RefCell<Option<Rc<Runner>>>,
    /// A switch asked for while there was no paired runner; `pairing`: chosen in game under that pairing.
    queued_model: RefCell<Option<(String, Option<i64>)>>,
}

impl Shell {
    /// The app's session. The providers and models found on this machine (the coding CLIs installed and accepted, the
    /// configured servers' models) appear beside the saved ones, in the terminal's `model` and in the game's list: the
    /// detection runs in the background (so this must be called where `spawn_local` works), the first answer a moment
    /// after the start, and the game's list follows it.
    pub fn new(config: Config, options: ConfigOptions, backend: Backend) -> Rc<Shell> {
        let deps = RealDeps {
            options: options.clone(),
            opencode_env: None,
        };
        let found: Rc<dyn DetectionSource> =
            Rc::new(ModelCatalog::with_clock(config.clone(), Rc::new(deps)));
        Shell::with_detection(config, options, backend, found)
    }

    pub fn with_detection(
        config: Config,
        options: ConfigOptions,
        backend: Backend,
        found: Rc<dyn DetectionSource>,
    ) -> Rc<Shell> {
        let profiles = Profiles::with_detection(config.clone(), options, found);
        Rc::new(Shell {
            config,
            profiles,
            backend: RefCell::new(backend),
            runner: RefCell::new(None),
            queued_model: RefCell::new(None),
        })
    }

    /// Terminal commands while the app runs.
    pub fn command(&self, line: &str) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some((word, rest)) = words.split_first() else {
            return;
        };
        if *word != "model" {
            println!(
                "Commands: model (list the providers and models), model <provider> <model> (switch)."
            );
            return;
        }
        let pending = self
            .runner
            .borrow()
            .as_ref()
            .and_then(|r| r.pending_model())
            .or_else(|| self.queued_model.borrow().as_ref().map(|q| q.0.clone()));
        let list = self.profiles.choices();
        if rest.is_empty() {
            for l in listing(&list, &self.profiles.active(), pending.as_deref()) {
                println!("{l}");
            }
            println!("Switch with: model <provider> <model>  (or model <name>)");
            return;
        }
        match pick(&list, rest) {
            Picked::Problem(p) => log(&format!("{p} Type model to list them.")),
            Picked::Models { models, provider } => {
                for c in models {
                    println!("  {:<28} {}", c.model, c.model_label);
                }
                println!("Choose with: model {provider} <model>");
            }
            Picked::Name(name) => {
                let busy = match self.runner.borrow().as_ref() {
                    Some(r) => {
                        r.request_profile(&name, None);
                        r.busy()
                    }
                    None => {
                        *self.queued_model.borrow_mut() = Some((name.clone(), None));
                        false
                    }
                };
                log(&format!(
                    "Switching to {name}{}.",
                    if busy {
                        " once the engineer's current turn ends"
                    } else {
                        ""
                    }
                ));
            }
        }
    }

    /// Gets a local model loaded and its prompt and tools cached once paired (or switched to), not on the owner's first message.
    fn warm(agent: &Rc<Agent>) {
        if agent.warm_up_request().is_none() {
            return;
        }
        let agent = agent.clone();
        tokio::task::spawn_local(async move {
            let started = std::time::Instant::now();
            // (Ollama not running yet: the first request says so.)
            if let Some(Ok(())) = agent.warm_up().await {
                log(&format!(
                    "Local model ready ({:.1}s)",
                    started.elapsed().as_secs_f64()
                ));
            }
        });
    }
}

/// Connects to the game's RCON, waiting for it to open. Err: the password was rejected (nothing to wait for).
async fn connect(config: &Config) -> Result<Rcon, String> {
    let r = config.rcon.as_ref().expect("settings have RCON");
    let mut warned = false;
    emit(Event::Connecting);
    loop {
        let mut rcon = Rcon::new(RconOptions::new(&r.host, r.port as u16, &r.password));
        match rcon.connect().await {
            Ok(()) => {
                log(&format!("Connected to Factorio at {}:{}", r.host, r.port));
                emit(Event::Connected {
                    host: r.host.clone(),
                    port: r.port,
                });
                return Ok(rcon);
            }
            Err(e) => {
                if e.0.to_lowercase().contains("password") {
                    return Err("Factorio rejected the RCON password. Restart the app with --setup and enter the right one.".into());
                }
                if !warned {
                    log(
                        "Waiting for Factorio... host a multiplayer game (it can be private) so RCON is open.",
                    );
                }
                warned = true;
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}

/// Pairs with the game. Err(Fatal): a mod of another protocol (it won't fix itself by trying again).
async fn pair(game: &RconGame) -> Result<Value, Ended> {
    let mut issued: Option<std::time::Instant> = None;
    loop {
        let hello = game.hello().await.map_err(Ended::Lost)?;
        // A mismatch won't fix itself by reconnecting: stop instead of retrying.
        if let Some(m) = protocol_mismatch(&hello) {
            return Err(Ended::Fatal(m));
        }
        if hello["paired"] == true {
            return Ok(hello);
        }
        if issued.is_none_or(|t| t.elapsed() > Duration::from_secs(9 * 60)) {
            let code = 100000
                + (std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.subsec_nanos())
                    .unwrap_or(0) as u64
                    * 7919
                    + std::process::id() as u64)
                    % 900000;
            game.pair(&code.to_string()).await.map_err(Ended::Lost)?;
            issued = Some(std::time::Instant::now());
            emit(Event::PairingCode(code.to_string()));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn session(shell: &Rc<Shell>, rcon: Rcon, options: &ConfigOptions) -> Result<(), Ended> {
    let config = &shell.config;
    let game = Rc::new(RconGame::new(rcon, &config.app_id));
    let hello = pair(&game).await?;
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
    // The engineer's planet: its advice pack, what this world offers and the game's tips for it.
    let here = engineer_core::game::Game::world(&*game).await.ok();
    let world: Option<WorldFacts> = match &here {
        Some(w) => {
            let tips = engineer_core::game::Game::tips(&*game)
                .await
                .unwrap_or_default();
            Some(WorldFacts {
                planet: w.world["planet"]
                    .as_str()
                    .or_else(|| w.world["surface"].as_str())
                    .map(String::from),
                brief: w.brief.clone(),
                tips: Some(fit_tips(&tips, TIP_MAX, TIPS_MAX)),
                patches: None,
                unavailable: None,
            })
        }
        None => None,
    };
    let conversations = data_dir(true).join("conversations");
    let backend = shell.backend.borrow().clone();
    let agent = Rc::new(Agent::new(
        backend.api.clone(),
        backend.settings.clone(),
        &conversations,
        &session_id,
        catalog,
        world,
        backend.cli.clone(),
    )?);
    agent.set_map_cheats(hello["cheats_allowed"] == true);
    Shell::warm(&agent);
    // A small context with thinking on leaves no room for the conversation once the instructions and tools are in.
    if let Some(w) = room_warning(&agent, &config_path(options).display().to_string()) {
        log(&w);
        let _ = engineer_core::game::Game::log(&*game, &w).await;
    }
    let state = conversations.join(format!(
        "{}.state",
        session_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect::<String>()
    ));
    let me = shell.clone();
    let switcher: Rc<dyn ProfileSwitcher> = Rc::new(ProfileSwitch {
        profiles: shell.profiles.clone(),
        settings_path: config_path(options).display().to_string(),
        after: Box::new(|_, agent| Shell::warm(agent)),
        committed: Box::new(move |b| *me.backend.borrow_mut() = b.clone()), // a reconnect keeps it
        seen: Default::default(),
    });
    let runner = Runner::new(
        game.clone(),
        agent.clone(),
        RunnerOptions {
            log: Some(Rc::new(log)),
            on_status: Some(Rc::new(|s: &str| emit(Event::Doing(s.to_string())))),
            store: Some(Box::new(FileStore(state))),
            profiles: Some(switcher),
        },
    );
    if let Some(w) = &here {
        runner.seed_world(
            w.world["surface"].as_str().map(String::from),
            w.world_rev,
            w.status.clone(),
        );
    }
    // A switch asked for while disconnected, or not applied before the connection dropped. An in-game choice only under
    // the pairing it was made in; the terminal's always.
    if let Some((name, pairing)) = shell.queued_model.borrow_mut().take() {
        if pairing.is_some() && pairing != hello["pairing"].as_i64() {
            log(&format!(
                "model: dropped {name}, chosen in game before the app was paired again"
            ));
        } else {
            runner.request_profile(&name, pairing);
        }
    }
    *shell.runner.borrow_mut() = Some(runner.clone());
    let result = loop {
        if let Err(e) = runner.tick().await {
            break Err(e);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    // The connection dropped: the old runner's turn is aborted and drained (a late reply must not land in the history
    // or spend the next session loads) and a clear it already took is applied, before the session is opened again.
    game.close().await;
    let _ = runner.shutdown().await;
    // A newer request typed meanwhile wins over the one the old runner held.
    if let Some(p) = runner.pending_request() {
        *shell.queued_model.borrow_mut() = Some(p);
    }
    *shell.runner.borrow_mut() = None;
    result.map_err(Ended::Lost)
}

/// Runs until the process is stopped: connect, pair, poll; reconnect when the game connection drops. Returns only for a
/// reason that needs the owner (the message): a rejected RCON password, a mod of another protocol.
pub async fn run_until_fatal(
    shell: Rc<Shell>,
    options: ConfigOptions,
    commands: Option<tokio::sync::mpsc::UnboundedReceiver<String>>,
) -> String {
    if let Some(mut rx) = commands {
        let s = shell.clone();
        tokio::task::spawn_local(async move {
            while let Some(line) = rx.recv().await {
                s.command(&line);
            }
        });
    }
    loop {
        let rcon = match connect(&shell.config).await {
            Ok(r) => r,
            Err(fatal) => return fatal,
        };
        match session(&shell, rcon, &options).await {
            Ok(()) => {}
            Err(Ended::Fatal(m)) => return m,
            Err(Ended::Lost(e)) => {
                log(&format!("Lost the game connection: {e}"));
                emit(Event::Disconnected(e));
                tokio::time::sleep(Duration::from_secs(2)).await;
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
    let why = run_until_fatal(shell, options, commands).await;
    log(&why);
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use engineer_core::detect::Detection;

    /// The game's list and the terminal's `model` come from `Shell.profiles`: with what the detection found, a coding CLI
    /// installed on the machine is offered even though no profile for it was ever saved.
    #[test]
    fn the_sessions_model_list_includes_what_the_detection_found() {
        let dir = std::env::temp_dir().join(format!("aie-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options = ConfigOptions {
            store: Some(std::sync::Arc::new(
                engineer_core::store::MemStore::default(),
            )),
            env: Some(engineer_core::credentials::Env::default()),
            warn: Some(std::sync::Arc::new(|_| {})),
            data_dir: Some(dir.clone()),
            ..Default::default()
        };
        let config: Config = serde_json::from_str(
            r#"{"provider":"local","model":"sonnet","effort":"high","humor":2,"appId":"app","local":{"url":"http://127.0.0.1:11434","model":"qwen3:4b","context":16384}}"#,
        )
        .unwrap();
        let backend = Profiles::new(config.clone(), options.clone())
            .current()
            .expect("a local backend needs no key");
        let mut found = Detection::default();
        found
            .cli
            .insert("claude-code".into(), vec!["sonnet".into()]);
        found.cli.insert("codex".into(), vec!["gpt-5.5".into()]);
        let shell = Shell::with_detection(config, options, backend, Rc::new(found));
        let providers: Vec<String> = shell
            .profiles
            .choices()
            .into_iter()
            .map(|c| c.provider)
            .collect();
        for want in ["local", "claude-code", "codex"] {
            assert!(
                providers.iter().any(|p| p == want),
                "{want} in {providers:?}"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
