//! A disposable headless Factorio server with this mod, for the integration suites: binary
//! discovery, an exclusive private scratch folder, a copied save or seed 424242, DLC and required mods (copied, never linked),
//! startup settings written before the map is made and read back from the running game, loopback-only game and RCON ports (a taken
//! pair is retried), a random RCON password kept out of every log, a readiness deadline, a deadline on map creation, a bounded log
//! tail, a spectator watcher, and an explicit close-and-wait that ends the whole process group and removes the folder. Everything
//! it creates is registered with a `Cleanup` first, so interruption at any point still leaves nothing.
use crate::cleanup::{Cleanup, Owned};
use crate::{R, zipread};
use engineer_core::modsettings::{StartupValue, encode_mod_settings};
use engineer_core::rcon::{Rcon, RconOptions};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::Mutex;

mod atlas;
mod client;
mod launch;
mod mods;
mod process;
pub use client::{Client, client_missing};
pub use mods::*;
pub use process::*;

/// The repository root (this crate is `rust/crates/xtask`).
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("the repository root")
}

/// `FACTORIO_BINARY`, else the usual install places.
pub fn factorio_binary() -> R<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut candidates: Vec<PathBuf> = vec![];
    if let Some(p) = std::env::var_os("FACTORIO_BINARY").filter(|p| !p.is_empty()) {
        candidates.push(p.into());
    }
    for c in [
        "C:/Program Files (x86)/Steam/steamapps/common/Factorio/bin/x64/factorio.exe".to_string(),
        "C:/Program Files/Factorio/bin/x64/factorio.exe".to_string(),
        format!("{home}/.steam/steam/steamapps/common/Factorio/bin/x64/factorio"),
        format!(
            "{home}/.var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/common/Factorio/bin/x64/factorio"
        ),
        "/Applications/factorio.app/Contents/MacOS/factorio".to_string(),
    ] {
        candidates.push(c.into());
    }
    candidates
        .into_iter()
        .find(|p| p.exists())
        .ok_or_else(|| "Set FACTORIO_BINARY to your factorio executable".to_string())
}

/// `port` (RCON, TCP) and `port - 1` (game, UDP) if both are free on 127.0.0.1, else the next pair up.
pub fn free_ports(port: u16) -> R<u16> {
    for p in (port..port + 40).step_by(2) {
        let tcp = std::net::TcpListener::bind(("127.0.0.1", p)).is_ok();
        let udp = std::net::UdpSocket::bind(("127.0.0.1", p - 1)).is_ok();
        if tcp && udp {
            return Ok(p);
        }
    }
    Err(format!("No free port pair from {port}"))
}

/// A port pair held for this user's harnesses until it is dropped or its process ends.
pub struct PortPair {
    pub port: u16,
    _lock: std::fs::File,
}

/// The first pair from `from` that no harness holds and nothing has bound. The game binds well after the pair is looked at, so
/// looking alone (`free_ports`) gives starts that begin together the same pairs, and they collide again on each retry.
pub fn claim_ports(from: u16) -> R<PortPair> {
    for port in (from..from.saturating_add(200)).step_by(2) {
        let Some(_lock) = crate::limits::try_shared_lock(&format!("ports/{port}"))? else {
            continue;
        };
        if free_ports(port).is_ok_and(|free| free == port) {
            return Ok(PortPair { port, _lock });
        }
    }
    Err(format!("No free port pair from {from}"))
}

/// Whether the game's value of a startup setting is what was asked (numbers compared as numbers).
pub fn startup_matches(got: &str, want: &StartupValue) -> bool {
    match want {
        StartupValue::Number(n) => got.parse::<f64>().is_ok_and(|g| g == *n),
        StartupValue::Bool(b) => got == b.to_string(),
        StartupValue::Text(t) => got == t,
    }
}

/// The reply to `sent`, as an error when the game refused to run it (`Cannot execute command. Error: …`, on a line of its own
/// after anything the command had already printed).
fn lua_reply(sent: &str, reply: String) -> R<String> {
    if !reply
        .lines()
        .any(|l| l.starts_with("Cannot execute command"))
    {
        return Ok(reply);
    }
    let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    // (Without the module finder a suite may send ahead of its own code: it would be all that is quoted.)
    let sent = sent.replace(mods::MOD_PRELUDE, "mod(n)…");
    Err(format!(
        "Lua error: {} (sent: {})",
        cut(reply.trim_end(), 600),
        cut(sent.lines().next().unwrap_or_default(), 300)
    ))
}

/// Polls `check` until it gives something, for up to `seconds` of waiting that doesn't count the time `watched` grew meanwhile.
pub async fn poll_until<T>(
    what: &str,
    seconds: f64,
    every: Duration,
    watched: impl Fn() -> Duration,
    mut check: impl AsyncFnMut() -> R<Option<T>>,
) -> R<T> {
    let (start, before) = (Instant::now(), watched());
    while start
        .elapsed()
        .saturating_sub(watched().saturating_sub(before))
        < Duration::from_secs_f64(seconds)
    {
        if let Some(got) = check().await? {
            return Ok(got);
        }
        tokio::time::sleep(every).await;
    }
    Err(format!("Timed out waiting for {what}"))
}

#[derive(Default)]
struct WatchState {
    /// The watcher runs: it takes any player for a person watching.
    on: bool,
    watching: bool,
    wanted: f64,
    watched: Duration,
    since: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct StartOptions {
    pub space_age: bool,
    pub port: Option<u16>,
    pub save: Option<PathBuf>,
    pub mods: Vec<String>,
    pub startup: BTreeMap<String, StartupValue>,
    /// Another copy of the mod's folder than the embedded zip (an older release, to build a save with its code).
    pub mod_dir: Option<PathBuf>,
    /// No watcher polling the game (test join: nothing may be typed into the console between a save and the stop).
    pub unwatched: bool,
    /// A whole mods folder to copy (its mod-list.json and settings stand), with this tree's mod in place of its copy of ours: a real
    /// save's mods, from a private copy.
    pub mods_from: Option<PathBuf>,
    /// Replaces `version` in the copied mod's info.json, so loading an older save runs on_configuration_changed.
    pub mod_version: Option<String>,
    /// Another `factorio` than the discovered one (the lifecycle tests' stand-in).
    pub binary: Option<PathBuf>,
    /// How long the server may take to answer RCON (default 90 s) and the map to be made (default 300 s).
    pub ready_timeout: Option<Duration>,
    pub create_timeout: Option<Duration>,
    /// Another lock file than the shared one (the lifecycle tests).
    pub lock_file: Option<PathBuf>,
    /// Where a failed run's world is kept (default `.local/failed-saves`).
    pub failed_saves: Option<PathBuf>,
    /// Small mods the test writes itself: (name, files as (path, text)), put in the scratch mods folder and enabled (a prototype
    /// no installed mod has, like a narrow-arc turret with diagonal directions).
    pub fixture_mods: Vec<(String, Vec<(String, String)>)>,
}

impl StartOptions {
    pub fn port(port: u16) -> StartOptions {
        StartOptions {
            port: Some(port),
            ..Default::default()
        }
    }
}

pub struct Server {
    root: PathBuf,
    pub port: u16,
    /// `storage` is walked (not under the lifecycle tests' stand-in, which runs no Lua).
    net: bool,
    /// Holds `port` and `port - 1` while the server lives.
    _ports: PortPair,
    rcon: Arc<Mutex<Rcon>>,
    log: Arc<Log>,
    owned: Arc<Owned>,
    watch: Arc<StdMutex<WatchState>>,
    stopped: Arc<AtomicBool>,
    /// The game's having ended by itself is already reported.
    ended: AtomicBool,
    cleanup: Cleanup,
    password: String,
}

impl Server {
    /// Starts a server; everything it makes (the folder, the processes) is registered with `cleanup` before it exists, so the
    /// caller can finish the cleanup whatever happens here, including being interrupted at any await.
    pub async fn start(mut options: StartOptions, cleanup: &Cleanup) -> R<Server> {
        if std::env::var_os("RECIPE_FURNACES").is_some() {
            options.fixture_mods.push(recipe_furnaces_mod());
        }
        let binary = match &options.binary {
            Some(b) => b.clone(),
            None => factorio_binary()?,
        };
        let root = make_scratch()?;
        cleanup.set_dir(root.clone());
        Self::launch(&options, &binary, &root, cleanup).await
    }

    /// Looks inside the mod for what `storage` must not hold: a function (the game stops at the next save) or a metatable
    /// (dropped, so a joining player holds another table). `Err` names the path. A command and no handler of its own: a client
    /// is refused by a server whose mod registered one it didn't.
    async fn walk_storage(&self) -> R<()> {
        if !self.net {
            return Ok(());
        }
        match self.mod_lua(include_str!("server/net_storage.lua")).await {
            Ok(said) if said.starts_with("storage holds") => Err(said),
            // (A game that is gone, or has no mod: the caller's own look says so.)
            _ => Ok(()),
        }
    }

    /// Real time spent with a watcher connected (the game ran slower meanwhile).
    pub fn watched(&self) -> Duration {
        let w = self.watch.lock().unwrap();
        w.watched + w.since.map(|s| s.elapsed()).unwrap_or_default()
    }

    /// The server's output so far (the last 40000 characters, the RCON password redacted).
    pub fn log(&self) -> String {
        self.log.get()
    }

    /// A case provokes an error in the game on purpose: the log lines holding `text` from now on don't fail the run, all others
    /// still do. `text` names the fault, not only who has it: another one of theirs would pass with it.
    pub fn expect_fault(&self, text: &str) {
        self.log.expect_fault(text);
    }

    /// The last look at the game: `Err` carries what its log has gone wrong with since the last look, and says when it had
    /// ended by itself. An error of the ticks after a case's last call is a failure too.
    pub async fn faults(&self) -> R<()> {
        if !self.owned.has_exited() {
            // (A round trip after a moment: the game has run past the last call when it answers.)
            tokio::time::sleep(Duration::from_millis(100)).await;
            let look = self.command_raw("/sc rcon.print(game.tick)");
            let _ = tokio::time::timeout(Duration::from_secs(5), look).await;
        }
        // (What it said last may still be in the pipe, and whoever called this shows the log next.)
        if self.owned.has_exited() {
            self.log.drained(READ_OUT).await;
        }
        let ended = self.owned.has_exited() && !self.ended.swap(true, Ordering::SeqCst);
        let mut found: Vec<String> = ended
            .then(|| "the game had ended by itself before the run did".to_string())
            .into_iter()
            .collect();
        found.extend(self.walk_storage().await.err());
        found.extend(self.log.take_faults());
        if found.is_empty() {
            Ok(())
        } else {
            Err(found.join("\n"))
        }
    }

    /// What the game wrote with `helpers.write_file` to `name`, empty when it wrote nothing.
    pub fn script_output(&self, name: &str) -> String {
        std::fs::read_to_string(self.script_output_path(name)).unwrap_or_default()
    }

    pub fn script_output_path(&self, name: &str) -> PathBuf {
        self.root.join("script-output").join(name)
    }

    pub fn log_tail(&self, n: usize) -> String {
        self.log.tail(n)
    }

    /// A raw RCON command (what you'd type in the console, `/sc …` included): the printed text, untrimmed. A Lua error in it
    /// is an `Err`: a setup or probe that failed must not pass for one that ran.
    pub async fn command(&self, text: &str) -> R<String> {
        lua_reply(text, self.command_raw(text).await?)
    }

    /// `command` with the reply handed back whatever it says (a case that reads an error's text).
    pub async fn command_raw(&self, text: &str) -> R<String> {
        let text = warmed(with_mod_prelude(text));
        let text = text.as_str();
        self.rcon
            .lock()
            .await
            .command(text)
            .await
            .map_err(|e| e.to_string())
    }

    /// `/sc <code>`: Lua in the game's own scenario context.
    pub async fn lua(&self, code: &str) -> R<String> {
        self.command(&format!("/sc {code}")).await
    }

    /// `/sc __ai-engineer-nayfall__ <code>`: Lua inside the mod (its `package.loaded`, its `storage`).
    pub async fn mod_lua(&self, code: &str) -> R<String> {
        self.command(&format!("/sc __ai-engineer-nayfall__ {code}"))
            .await
    }

    fn json_of(text: &str) -> R<Value> {
        serde_json::from_str(text).map_err(|e| format!("not JSON ({e}): {}", tail_of(text, 300)))
    }

    /// `lua` whose output is JSON.
    pub async fn lua_json(&self, code: &str) -> R<Value> {
        Self::json_of(&self.lua(code).await?)
    }

    pub async fn mod_lua_json(&self, code: &str) -> R<Value> {
        Self::json_of(&self.mod_lua(code).await?)
    }

    /// Waits up to `seconds` (not counting time spent watching) for `check` to give something; every 300 ms.
    pub async fn until<T>(
        &self,
        what: &str,
        seconds: f64,
        check: impl AsyncFnMut() -> R<Option<T>>,
    ) -> R<T> {
        self.until_every(what, seconds, Duration::from_millis(300), check)
            .await
    }

    pub async fn until_every<T>(
        &self,
        what: &str,
        seconds: f64,
        every: Duration,
        check: impl AsyncFnMut() -> R<Option<T>>,
    ) -> R<T> {
        let mut check = check;
        let look = async || {
            self.walk_storage().await?;
            check().await
        };
        poll_until(what, seconds, every, || self.watched(), look).await
    }

    /// Saves the game and copies it to `to` (to load again with `save`, e.g. after a failure): an error when the server didn't
    /// write the save, and the copy appears at `to` only once it is complete.
    pub async fn keep_save(&self, to: &Path) -> R<()> {
        self.keep_save_within(to, Duration::from_secs(60), Duration::from_secs(3))
            .await
    }

    /// `keep_save` with its own wait for the save to be written and the pause for the writer to finish after it.
    pub async fn keep_save_within(&self, to: &Path, wait: Duration, settle: Duration) -> R<()> {
        // (Saved over the map it was started from.)
        let saved = self.root.join("test.zip");
        let mtime = || {
            std::fs::metadata(&saved)
                .and_then(|m| m.modified())
                .map_err(|e| format!("{}: {e}", saved.display()))
        };
        let before = mtime()?;
        let generation = self.log.saves_finished.load(Ordering::SeqCst);
        self.command("/server-save").await?;
        let deadline = Instant::now() + wait;
        while mtime()? == before {
            if Instant::now() >= deadline {
                return Err(format!(
                    "the server didn't write the save within {} s: nothing kept",
                    wait.as_secs_f64()
                ));
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        // Wait for a fresh completion, not a preceding save's line. Builds that
        // don't log it still have to pass the size and mtime stability check.
        while self.log.saves_finished.load(Ordering::SeqCst) == generation
            && Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let look = || -> R<(u64, std::time::SystemTime)> {
            let m = std::fs::metadata(&saved).map_err(|e| format!("{}: {e}", saved.display()))?;
            Ok((m.len(), m.modified().map_err(|e| e.to_string())?))
        };
        let mut last = look()?;
        let mut since = Instant::now();
        while since.elapsed() < settle {
            if Instant::now() >= deadline + wait {
                return Err(format!(
                    "the save was still being written {} s after it began: nothing kept",
                    (wait * 2).as_secs_f64()
                ));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            let now = look()?;
            if now != last {
                last = now;
                since = Instant::now();
            }
        }
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let partial = PathBuf::from(format!("{}.partial", to.display()));
        let copied = std::fs::copy(&saved, &partial)
            .map_err(|e| format!("{}: {e}", partial.display()))
            .and_then(|_| {
                std::fs::rename(&partial, to).map_err(|e| format!("{}: {e}", to.display()))
            });
        if copied.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        copied
    }

    /// A helper app's view of the mod's protocol (one per app name; they share the server's one RCON connection).
    pub fn game(&self, app: &str) -> crate::game::Game {
        crate::game::Game::new(self.rcon.clone(), app)
    }

    /// A request exactly as the console would carry it, with no scoping (`/aie {op, app, ...payload}`): the parsed answer.
    pub async fn raw(&self, app: &str, op: &str, payload: Value) -> R<Value> {
        self.game(app).raw_call(op, payload).await
    }

    /// A second RCON connection to this server (what the production client of an app-facing suite owns).
    pub async fn connect_rcon(&self) -> R<Rcon> {
        let mut r = Rcon::new(RconOptions::new("127.0.0.1", self.port, &self.password));
        r.connect().await.map_err(|e| e.to_string())?;
        Ok(r)
    }

    /// The RCON password, for an app the harness starts on this server (never printed).
    pub(crate) fn password(&self) -> &str {
        &self.password
    }

    /// The RCON password, for a program under test that connects by itself (never printed).
    pub fn rcon_password(&self) -> &str {
        &self.password
    }

    /// The game process's id (its group's, too).
    pub fn pid(&self) -> u32 {
        self.owned.pid()
    }

    /// Closes the server and waits for it: stops the watcher and the RCON connection, ends the process's whole group and waits
    /// until no member remains, then removes the folder. Everything that went wrong is reported.
    /// (The game saves as it is ended, so a function the mod or a suite left in `storage` always shows here, as `on_save()`.)
    pub async fn stop(self) -> R<()> {
        self.stopped.store(true, Ordering::SeqCst);
        self.cleanup.abort_tasks().await; // (the watcher: aborted and joined before the connection closes)
        let mut errors = vec![];
        errors.extend(self.faults().await.err());
        self.rcon.lock().await.close();
        if let Err(e) = self.owned.terminate(Duration::from_secs(15)).await {
            errors.push(e);
        }
        // (The pipes close with the group: read to their end, for what the game said last.)
        self.log.drained(READ_OUT).await;
        errors.extend(self.log.take_faults());
        if let Err(e) = self.cleanup.finish().await {
            errors.push(e);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    /// Where the test world lives (it exists until `stop`).
    pub fn folder(&self) -> &Path {
        &self.root
    }
}

/// `text` with the value of its `"version"` replaced (the rest, spacing included, untouched).
fn with_version(text: &str, version: &str) -> R<String> {
    let at = text.find("\"version\"").ok_or("info.json has no version")?;
    let colon = at + text[at..].find(':').ok_or("info.json: bad version")?;
    let open = colon + text[colon..].find('"').ok_or("info.json: bad version")?;
    let close = open + 1 + text[open + 1..].find('"').ok_or("info.json: bad version")?;
    Ok(format!(
        "{}{}{}",
        &text[..open + 1],
        version,
        &text[close..]
    ))
}

#[cfg(test)]
mod tests;
