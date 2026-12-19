//! More console subcommands (parity with the desktop window): behaviour settings, start with the OS, updates, logs and
//! recent activity, pairing, and stopping a running copy. Same rules as `cmd`: an exit code and text, no secret printed.
use crate::cmd::{Out, fail, need_config, ok};
use crate::updating;
use async_trait::async_trait;
use engineer_core::applog;
use engineer_core::config::*;
use engineer_core::game::{RconGame, new_pairing_code, protocol_mismatch};
use engineer_core::instance;
use engineer_core::rcon::{Rcon, RconOptions};
use engineer_core::settings::*;
use engineer_core::updater;
use engineer_core::updates;
use serde_json::Value;
use std::time::Duration;

/// What the game answers to pairing: the mod's `hello` and `pair`.
#[async_trait(?Send)]
pub trait Pairing {
    async fn hello(&self) -> Result<Value, String>;
    async fn pair(&self, code: &str) -> Result<Value, String>;
    async fn unpair(&self) -> Result<(), String>;
}

#[async_trait(?Send)]
impl Pairing for RconGame {
    async fn hello(&self) -> Result<Value, String> {
        RconGame::hello(self).await
    }
    async fn pair(&self, code: &str) -> Result<Value, String> {
        RconGame::pair(self, code).await
    }
    async fn unpair(&self) -> Result<(), String> {
        RconGame::unpair(self).await
    }
}

/// What a test replaces: the network, the game and the instance port.
pub struct Hooks<'a> {
    /// GitHub's "latest release" answer (None: ask GitHub).
    pub release: Option<Result<Value, String>>,
    /// The game to pair with (None: connect over RCON as the settings say).
    pub pairing: Option<&'a dyn Pairing>,
    /// The port the running copy of the app holds.
    pub port: u16,
    /// How often pairing looks again while it waits.
    pub poll: Duration,
    /// Where the app is installed for updating (None: look at the running binary). A test gives a temp folder, and then no
    /// updater process is started.
    pub layout: Option<Result<updater::InstallLayout, String>>,
    /// The update public key (None: the one built in).
    pub key: Option<String>,
    /// The Factorio mods folder (None: where Factorio keeps it, or FACTORIO_MODS).
    pub mods: Option<std::path::PathBuf>,
}

impl Default for Hooks<'_> {
    fn default() -> Self {
        Hooks {
            release: None,
            pairing: None,
            port: instance::PORT,
            poll: Duration::from_secs(1),
            layout: None,
            key: None,
            mods: None,
        }
    }
}

pub const COMMANDS: [&str; 13] = [
    "mod",
    "settings",
    "autostart",
    "opencode",
    "integrate",
    "update",
    "logs",
    "activity",
    "pair",
    "unpair",
    "stop",
    "version",
    "run",
];

pub const USAGE: &str = "  ai-engineer run                      (the default: connect to Factorio, pair and play; Ctrl-C or `stop` ends it)
  ai-engineer stop                     (asks the running copy to stop)
  ai-engineer pair [--wait <seconds>]  (the pairing code to type in Factorio: /ai-pair <code>)
  ai-engineer unpair                   (lets this app go, so it shows a new code: for when someone else paired it)
  ai-engineer settings [show]
  ai-engineer settings humor <0-3> | effort <low|medium|high>
  ai-engineer settings cheats <model> <on|off> | think <model> <on|off> | model-effort <model> <low|medium|high>
  ai-engineer settings name           (the engineer's name is set in game: /ai name <name>)
  ai-engineer autostart [status|on|off]   (start with the OS)
  ai-engineer opencode [status|login|logout]   (OpenCode's own sign-in for this app, apart from yours)
  ai-engineer integrate [--remove]    (Linux: the launcher and icons the taskbar needs)
  ai-engineer update [check|apply|rollback|repair|secure|status|policy [auto|notify|off]]
  ai-engineer logs [path|tail [N]]
  ai-engineer activity [N]            (what happened since the latest run started)
  ai-engineer mod [status|install|zip <path>]   (the Factorio mod this version ships with: installed version, install/update it, or write the zip for friends)
  ai-engineer version";

fn count(text: Option<&&str>, default: usize) -> Result<usize, Out> {
    match text {
        None => Ok(default),
        Some(t) => t
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=5000).contains(n))
            .ok_or_else(|| fail("Give a number of lines from 1 to 5000.")),
    }
}

fn onoff(word: &str) -> Option<bool> {
    match word.to_lowercase().as_str() {
        "on" | "true" | "yes" => Some(true),
        "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn save(config: &mut Config, opts: &ConfigOptions) -> Result<(), Out> {
    let save = SaveOptions {
        config: opts.clone(),
        previous: Some(config.clone()),
        ..Default::default()
    };
    save_config(config, &save).map_err(|e| fail(e.to_string()))
}

pub fn settings(args: &[&str], opts: &ConfigOptions) -> Out {
    let mut config = match need_config(opts) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let env = opts.env();
    let outcome: Result<String, String> = match args {
        [] | ["show"] => {
            let app = load_app_settings(opts);
            let mut lines = behaviour_lines(&config, &env);
            lines.push(format!(
                "start with the OS: {}",
                if start_with_os_state(opts) == Autostart::Enabled {
                    "on"
                } else {
                    "off"
                }
            ));
            lines.push(format!("updates: {}", app.updates.as_str()));
            return ok(lines.join("\n"));
        }
        ["name"] => {
            return ok(
                "The engineer's name is set in game by its owner with /ai name <name>; it answers to it from its next turn.",
            );
        }
        ["humor", n] => match n.parse::<i64>() {
            Ok(n) => set_humor(&mut config, n).map(|_| format!("humor: {n}")),
            Err(_) => Err("Humor is a number from 0 (all business) to 3 (constant banter).".into()),
        },
        ["effort", v] => set_effort(&mut config, v).map(|_| format!("effort: {v}")),
        ["cheats", model, v] => match onoff(v) {
            Some(on) => set_profile_flag(&mut config, &env, model, Flag::Cheats(on)),
            None => Err("Say on or off.".into()),
        },
        ["think", model, v] => match onoff(v) {
            Some(on) => set_profile_flag(&mut config, &env, model, Flag::Think(on)),
            None => Err("Say on or off.".into()),
        },
        ["model-effort", model, v] => {
            set_profile_flag(&mut config, &env, model, Flag::Effort((*v).into()))
        }
        _ => return fail(format!("Usage:\n{USAGE}")),
    };
    match outcome {
        Ok(text) => match save(&mut config, opts) {
            Ok(()) => ok(text),
            Err(e) => e,
        },
        Err(e) => fail(e),
    }
}

pub fn autostart(args: &[&str], opts: &ConfigOptions) -> Out {
    let state = |s: Autostart| if s == Autostart::Enabled { "on" } else { "off" };
    match args {
        [] | ["status"] => ok(format!(
            "start with the OS: {}",
            state(start_with_os_state(opts))
        )),
        [word @ ("on" | "off")] => match set_start_with_os(opts, *word == "on") {
            Ok(s) => {
                let mut app = load_app_settings(opts);
                app.start_with_os = s == Autostart::Enabled;
                match save_app_settings(opts, &app) {
                    Ok(()) => ok(format!("start with the OS: {}", state(s))),
                    Err(e) => fail(e),
                }
            }
            Err(e) => fail(e),
        },
        _ => fail("Usage: ai-engineer autostart [status|on|off]"),
    }
}

/// OpenCode's providers signed in to for this app (in its own home, never the owner's OpenCode): `status`, `login`, `logout`.
pub fn opencode(args: &[&str], opts: &ConfigOptions) -> Out {
    use crate::opencode as oc;
    let Some(path) = oc::find(opts.cli_path.as_deref()) else {
        return fail("OpenCode isn't installed (no `opencode` on the PATH).");
    };
    let root = opts.data_dir.as_ref().map(|d| d.join("cli"));
    let home = match oc::home(root.as_deref()) {
        Ok(h) => h,
        Err(e) => return fail(e),
    };
    let status = |home: &oc::Home| {
        let p = oc::providers(&path, home);
        if p.is_empty() {
            "OpenCode for this app: no provider signed in (only its free models, which share a small quota).".to_string()
        } else {
            format!("OpenCode for this app: signed in to {}.", p.join(", "))
        }
    };
    match args {
        [] | ["status"] => ok(status(&home)),
        [verb @ ("login" | "logout")] => {
            println!(
                "(This is the app's own OpenCode sign-in; your own OpenCode is not changed. API keys you saved in your OpenCode are used without it.)"
            );
            let done = oc::run_inline(&path, &home, &["auth", verb]);
            // (A running app's model lists look again.)
            let recorded = oc::touch_signin(root.as_deref());
            if done {
                let mut text = status(&home);
                if let Err(why) = recorded {
                    text.push('\n');
                    text.push_str(&why);
                }
                ok(text)
            } else {
                fail(format!(
                    "`opencode auth {verb}` didn't finish. {}",
                    status(&home)
                ))
            }
        }
        _ => fail("Usage: ai-engineer opencode [status|login|logout]"),
    }
}

/// Linux: write (or `--remove`) the user-level launcher and icons the taskbar looks the app's icon up from.
pub fn integrate(args: &[&str], opts: &ConfigOptions) -> Out {
    #[cfg(target_os = "linux")]
    {
        let on = match args {
            [] => true,
            ["--remove"] => false,
            _ => return fail("Usage: ai-engineer integrate [--remove]"),
        };
        match engineer_core::integration::integrate(opts, on) {
            Ok(t) => ok(t),
            Err(e) => fail(e),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (args, opts);
        ok("Nothing to do here: Windows takes the icon from the program itself.")
    }
}

pub async fn update(args: &[&str], opts: &ConfigOptions, hooks: &Hooks<'_>) -> Out {
    let policy = load_app_settings(opts).updates;
    match args {
        [] | ["check"] => {
            if policy == UpdatePolicy::Off {
                return ok(
                    "Updates are off: nothing is looked up. `ai-engineer update policy notify` turns the look back on.",
                );
            }
            let release = match &hooks.release {
                Some(r) => r.clone(),
                None => updates::fetch_latest(updates::UPDATE_REPO).await,
            };
            match release.and_then(|r| updates::check(&r, engineer_core::VERSION)) {
                Ok(i) if i.newer => ok(format!(
                    "Version {} is available (you have {}): {}",
                    i.latest, i.current, i.url
                )),
                Ok(i) => ok(format!("Up to date ({}).", i.current)),
                Err(e) => fail(format!("Couldn't check for updates: {e}")),
            }
        }
        ["apply"] => apply_update(opts, hooks, policy).await,
        ["rollback"] => {
            let layout = match hooks
                .layout
                .clone()
                .unwrap_or_else(|| updating::layout(opts))
            {
                Ok(l) => l,
                Err(why) => return fail(format!("Can't roll back from here: {why}")),
            };
            let real = hooks.layout.is_none();
            if instance::running(hooks.port) {
                return fail(
                    "AI Engineer is running: stop it first (`ai-engineer stop`), then roll back.",
                );
            }
            match updating::rollback(&layout) {
                Ok(v) => {
                    if real && let Err(e) = updater::spawn_switch_for(&layout) {
                        return fail(e);
                    }
                    ok(format!(
                        "Going back to {v}: it is put in place as soon as this command ends. Start the app again in a few seconds."
                    ))
                }
                Err(e) => fail(e),
            }
        }
        ["repair"] => {
            let layout = match hooks
                .layout
                .clone()
                .unwrap_or_else(|| updating::layout(opts))
            {
                Ok(l) => l,
                Err(why) => return fail(format!("Can't repair from here: {why}")),
            };
            if instance::running(hooks.port) {
                return fail(
                    "AI Engineer is running: stop it first (`ai-engineer stop`), then repair.",
                );
            }
            if !layout.interrupted() {
                return ok("Nothing to repair.");
            }
            // The repair is done by a helper from the verified backup once this command has ended (the programs in the
            // install may be half replaced, and on Windows they can't be replaced while this one runs).
            if hooks.layout.is_none()
                && let Err(e) = updater::spawn_repair(&layout)
            {
                return fail(e);
            }
            ok(
                "An interrupted update was found: the previous version is put back as soon as this command ends. Start the app again in a few seconds.",
            )
        }
        ["secure"] => match std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        {
            Some(dir) => match updater::secure_bundle(&dir) {
                Ok(()) => ok(format!(
                    "{} is now yours alone to change; self-update can be used from there.",
                    dir.display()
                )),
                Err(e) => fail(e),
            },
            None => fail("Can't tell where the app is installed."),
        },
        ["status"] => {
            // Read only: it reports an interrupted update, it doesn't act on it (`update repair` does).
            let layout = hooks
                .layout
                .clone()
                .unwrap_or_else(|| updating::layout(opts));
            let mut lines = vec![format!("updates: {}", policy.as_str())];
            lines.extend(updating::status(&layout));
            ok(lines.join("\n"))
        }
        ["policy"] => ok(format!("updates: {}", policy.as_str())),
        ["policy", v] => match UpdatePolicy::parse(v) {
            Some(p) => {
                let mut app = load_app_settings(opts);
                app.updates = p;
                match save_app_settings(opts, &app) {
                    Ok(()) => ok(format!("updates: {}", p.as_str())),
                    Err(e) => fail(e),
                }
            }
            None => fail("The policy is auto, notify or off."),
        },
        _ => fail(
            "Usage: ai-engineer update [check|apply|rollback|repair|secure|status|policy [auto|notify|off]]",
        ),
    }
}

pub fn logs(args: &[&str], opts: &ConfigOptions) -> Out {
    match args {
        ["path"] => match applog::log_path(opts) {
            Some(p) => ok(p.display().to_string()),
            None => fail("The log folder can't be worked out (no home folder)."),
        },
        [] | ["tail"] | ["tail", ..] => match count(args.get(1), 50) {
            Ok(n) => ok(applog::tail(opts, n).join("\n")),
            Err(e) => e,
        },
        _ => fail("Usage: ai-engineer logs [path|tail [N]]"),
    }
}

pub fn activity(args: &[&str], opts: &ConfigOptions) -> Out {
    match count(args.first(), 20) {
        Ok(n) => {
            let lines = applog::activity(opts, n);
            ok(if lines.is_empty() {
                "Nothing yet in this run.".to_string()
            } else {
                lines.join("\n")
            })
        }
        Err(e) => e,
    }
}

pub fn stop(opts: &ConfigOptions, hooks: &Hooks<'_>) -> Out {
    let Some(token) = read_stop_token(opts) else {
        return if instance::running(hooks.port) {
            fail(
                "A copy of the app is running, but it didn't leave a stop token for this user (it was started by another user, or by the Bun app): stop it yourself.",
            )
        } else {
            ok("AI Engineer isn't running.")
        };
    };
    match instance::request_stop(hooks.port, &token) {
        Ok(true) => ok("Asked the running AI Engineer to stop."),
        Ok(false) => ok("AI Engineer isn't running."),
        Err(e) => fail(e),
    }
}

/// Pairs with the game, or tells the code to type in Factorio.
pub async fn pair_flow(
    game: &dyn Pairing,
    wait: Duration,
    poll: Duration,
    next_code: &mut dyn FnMut() -> String,
) -> Out {
    let hello = match game.hello().await {
        Ok(h) => h,
        Err(e) => return fail(format!("The game didn't answer: {e}")),
    };
    // A mismatch won't fix itself by pairing again.
    if let Some(m) = protocol_mismatch(&hello) {
        return fail(m);
    }
    let paired = |h: &Value| {
        format!(
            "Paired with {} (save {}).",
            h["owner"].as_str().unwrap_or("the owner"),
            h["session"].as_str().unwrap_or("session")
        )
    };
    if hello["paired"] == true {
        return ok(paired(&hello));
    }
    let code = next_code();
    if let Err(e) = game.pair(&code).await {
        return fail(format!("The game didn't take the pairing code: {e}"));
    }
    let say = format!(
        "Not paired yet. In Factorio, type:   /ai-pair {code}   (the host can type just /ai-pair while alone in the game)"
    );
    if wait.is_zero() {
        return ok(say);
    }
    println!("{say}");
    let end = std::time::Instant::now() + wait;
    while std::time::Instant::now() < end {
        tokio::time::sleep(poll).await;
        if let Ok(h) = game.hello().await
            && h["paired"] == true
        {
            return ok(paired(&h));
        }
    }
    fail(format!(
        "Still not paired after {} seconds: type /ai-pair {code} in Factorio.",
        wait.as_secs()
    ))
}

/// Lets this app's pairing go (whoever holds it), so the running app shows a new code by itself.
pub async fn unpair_flow(game: &dyn Pairing) -> Out {
    let hello = match game.hello().await {
        Ok(h) => h,
        Err(e) => return fail(format!("The game didn't answer: {e}")),
    };
    if let Some(m) = protocol_mismatch(&hello) {
        return fail(m);
    }
    if hello["paired"] != true {
        return ok("This app isn't paired with anyone.");
    }
    let owner = hello["owner"].as_str().unwrap_or("the owner").to_string();
    match game.unpair().await {
        Ok(()) => ok(format!(
            "Let go of {owner}. The running app shows a new pairing code in a moment (`ai-engineer pair` also gives one)."
        )),
        Err(e) => fail(e),
    }
}

/// Connects to the game's RCON as the settings say (the password is read from its credential only here).
async fn connect_game(opts: &ConfigOptions) -> Result<RconGame, Out> {
    let mut config = match load_config(&ConfigOptions {
        read_only: true,
        slots: Some(vec![Slot::Rcon]),
        ..opts.clone()
    }) {
        Ok(Some(c)) => c,
        Ok(None) => return Err(fail(format!("No settings in {}.", config_path_text(opts)))),
        Err(e) => return Err(fail(e.to_string())),
    };
    if let Err(e) = ensure_usable(
        &mut config,
        &ConfigOptions {
            slots: Some(vec![Slot::Rcon]),
            ..opts.clone()
        },
    ) {
        return Err(fail(e.to_string()));
    }
    let Some(r) = &config.rcon else {
        return Err(fail("No RCON settings. Run --setup."));
    };
    let mut rcon = Rcon::new(RconOptions::new(
        &r.host,
        r.port as u16,
        r.password.expose(),
    ));
    if let Err(e) = rcon.connect().await {
        return Err(fail(format!("RCON: {e}")));
    }
    Ok(RconGame::new(rcon, &config.app_id))
}

pub async fn pair(args: &[&str], opts: &ConfigOptions, hooks: &Hooks<'_>) -> Out {
    let wait = match args {
        [] => Duration::ZERO,
        ["--wait", n] => match n.parse::<u64>() {
            Ok(n) if n <= 3600 => Duration::from_secs(n),
            _ => return fail("--wait takes a number of seconds (up to 3600)."),
        },
        _ => return fail("Usage: ai-engineer pair [--wait <seconds>]"),
    };
    if let Some(game) = hooks.pairing {
        return pair_flow(game, wait, hooks.poll, &mut new_pairing_code).await;
    }
    match connect_game(opts).await {
        Ok(game) => pair_flow(&game, wait, hooks.poll, &mut new_pairing_code).await,
        Err(out) => out,
    }
}

pub async fn unpair(args: &[&str], opts: &ConfigOptions, hooks: &Hooks<'_>) -> Out {
    if !args.is_empty() {
        return fail("Usage: ai-engineer unpair");
    }
    if let Some(game) = hooks.pairing {
        return unpair_flow(game).await;
    }
    match connect_game(opts).await {
        Ok(game) => unpair_flow(&game).await,
        Err(out) => out,
    }
}

use engineer_core::credentials::Slot;

/// `update apply`: download the latest release, check it, stage it, and let the staged copy take over once this command ends.
async fn apply_update(opts: &ConfigOptions, hooks: &Hooks<'_>, policy: UpdatePolicy) -> Out {
    if policy == UpdatePolicy::Off {
        return fail(
            "Updates are off: nothing is downloaded. `ai-engineer update policy notify` turns them back on.",
        );
    }
    let layout = match hooks
        .layout
        .clone()
        .unwrap_or_else(|| updating::layout(opts))
    {
        Ok(l) => l,
        Err(why) => return fail(format!("Can't update from here: {why}")),
    };
    let key = hooks
        .key
        .clone()
        .unwrap_or_else(|| updater::UPDATE_PUBLIC_KEY.to_string());
    if key.trim().is_empty() {
        return fail(updating::NO_KEY);
    }
    let real = hooks.layout.is_none();
    if instance::running(hooks.port) {
        return fail("AI Engineer is running: stop it first (`ai-engineer stop`), then update.");
    }
    let release = match &hooks.release {
        Some(r) => r.clone(),
        None => updates::fetch_latest(updates::UPDATE_REPO).await,
    };
    let release = match release {
        Ok(r) => r,
        Err(e) => return fail(format!("Couldn't check for updates: {e}")),
    };
    match updating::newer(&release) {
        Ok(None) => return ok(format!("Up to date ({}).", engineer_core::VERSION)),
        Err(e) => return fail(format!("Couldn't check for updates: {e}")),
        Ok(Some(_)) => {}
    }
    match updating::stage_release(
        &updater::HttpFetcher,
        &layout,
        &key,
        &release,
        updater::current_target(),
    )
    .await
    {
        Ok(v) => {
            if real && !updater::spawn_pending_switch(opts) {
                return fail(
                    "The update is downloaded and checked but the updater couldn't be started.",
                );
            }
            ok(format!(
                "Version {v} is downloaded and checked. It is installed as soon as this command ends; start the app again in a few seconds. The version you have now is kept (`ai-engineer update rollback`)."
            ))
        }
        Err(e) => fail(e),
    }
}

/// `mod [status|install|zip <path>]`: the Factorio mod this app version embeds.
pub fn mod_cmd(rest: &[&str], hooks: &Hooks<'_>) -> Out {
    use engineer_core::modinstall as m;
    let dir = match hooks.mods.clone() {
        Some(d) => d,
        None => match m::mods_dir() {
            Ok(d) => d,
            Err(e) => return fail(e),
        },
    };
    match rest {
        [] | ["status"] => ok(m::status_text(&m::status(&dir))),
        ["install"] => match m::install(&dir) {
            Ok(i) => ok(m::install_text(&i)),
            Err(e) => fail(e),
        },
        ["zip", path] => match m::write_zip(std::path::Path::new(path)) {
            Ok(p) => ok(format!(
                "Wrote {}. Send this zip to anyone joining your game.",
                p.display()
            )),
            Err(e) => fail(e),
        },
        _ => fail(format!("Usage:\n{USAGE}")),
    }
}
