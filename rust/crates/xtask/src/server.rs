//! A disposable headless Factorio server with this mod, for the integration suites (port of scripts/factorio.ts): binary
//! discovery, isolated write and mod folders, a copied save or seed 424242, DLC and required mods, startup settings written
//! before the map is made and read back from the running game, loopback-only game and RCON ports, a random RCON password, a
//! readiness deadline, a bounded log tail, a spectator watcher, failure-save capture and an explicit close-and-wait that reaps
//! the process and removes the folder.
// (Helpers the suites to come use: tool, mod_lua_json, until, watched, log.)
#![allow(dead_code)]

use crate::{R, zipread};
use engineer_core::modsettings::{StartupValue, encode_mod_settings};
use engineer_core::rcon::{Rcon, RconOptions};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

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

/// Mods that ship with the game: never looked for as zips.
const BUILT_IN: [&str; 6] = [
    "base",
    "core",
    "space-age",
    "quality",
    "elevated-rails",
    "recycler",
];

/// The name a dependency string requires, or None for optional ("?", "(?)"), incompatible ("!") and prefixed ones.
pub fn required_name(dep: &str) -> Option<String> {
    let d = dep.trim();
    if d.is_empty() || d.starts_with(['!', '?', '(', '+']) {
        return None;
    }
    let d = d.strip_prefix('~').unwrap_or(d).trim_start();
    let name = d.split(['<', '>', '=']).next()?.trim();
    (!name.is_empty()
        && name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
    .then(|| name.to_string())
}

/// The zips in `dir` for `names` and every mod they require, by name (newest by sorted name). Throws when a required one is missing.
pub fn mod_zips(names: &[String], dir: &Path) -> R<Vec<(String, PathBuf)>> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|f| f.ends_with(".zip"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut found: Vec<(String, PathBuf)> = vec![];
    let mut wanted: std::collections::VecDeque<String> = names.iter().cloned().collect();
    while let Some(name) = wanted.pop_front() {
        if BUILT_IN.contains(&name.as_str()) || found.iter().any(|(n, _)| *n == name) {
            continue;
        }
        let file = files
            .iter()
            .rfind(|f| f.rfind('_').is_some_and(|i| f[..i] == name))
            .ok_or_else(|| {
                format!(
                    "Mod {name} isn't in {}: download it in game first",
                    dir.display()
                )
            })?;
        let path = dir.join(file);
        let mut f = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let info = zipread::info_json(&mut f).map_err(|e| format!("{}: {e}", path.display()))?;
        found.push((name, path));
        for dep in info["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if let Some(n) = required_name(dep) {
                wanted.push_back(n);
            }
        }
    }
    Ok(found)
}

/// A mod zip into a test's mods folder without copying it where it can (cr-commons is 244 MB, and ~/.factorio/mods is often on
/// another filesystem): a symlink, else a hard link, else a copy. Absolute, so the link still points at it from the test's folder.
fn link_zip(from: &Path, to: &Path) -> R<()> {
    let from = std::path::absolute(from).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    if std::os::unix::fs::symlink(&from, to).is_ok() {
        return Ok(());
    }
    if std::fs::hard_link(&from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(&from, to)
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", from.display()))
}

fn copy_dir(from: &Path, to: &Path) -> R<()> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in std::fs::read_dir(from)
        .map_err(|e| format!("{}: {e}", from.display()))?
        .flatten()
    {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if e.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        }
    }
    Ok(())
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

/// Whether the game's value of a startup setting is what was asked (numbers compared as numbers).
pub fn startup_matches(got: &str, want: &StartupValue) -> bool {
    match want {
        StartupValue::Number(n) => got.parse::<f64>().is_ok_and(|g| g == *n),
        StartupValue::Bool(b) => got == b.to_string(),
        StartupValue::Text(t) => got == t,
    }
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
    /// Replaces `version` in the copied mod's info.json, so loading an older save runs on_configuration_changed.
    pub mod_version: Option<String>,
}

impl StartOptions {
    pub fn port(port: u16) -> StartOptions {
        StartOptions {
            port: Some(port),
            ..Default::default()
        }
    }
}

/// The last 40000 characters.
fn tail_of(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut i = s.len() - max;
    while !s.is_char_boundary(i) {
        i += 1;
    }
    &s[i..]
}

const LOG_KEEP: usize = 40_000;

fn pump<T: tokio::io::AsyncRead + Unpin + Send + 'static>(mut from: T, log: Arc<StdMutex<String>>) {
    tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match from.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut l = log.lock().unwrap();
                    l.push_str(&String::from_utf8_lossy(&buf[..n]));
                    let cut = l.len().saturating_sub(LOG_KEEP);
                    if cut > 0 {
                        let mut i = cut;
                        while !l.is_char_boundary(i) {
                            i += 1;
                        }
                        l.drain(..i);
                    }
                }
            }
        }
    });
}

/// Starts Factorio with `args` under the game's limits (4G, low priority) in its own process group.
fn spawn_factorio(
    binary: &Path,
    common: &[String],
    args: &[String],
    log: &Arc<StdMutex<String>>,
) -> R<Child> {
    let mut all: Vec<String> = vec![];
    all.extend(common.iter().cloned());
    all.extend(args.iter().cloned());
    let (program, full) = if std::env::var_os("XTASK_NO_LIMITS").is_some() {
        (binary.to_string_lossy().into_owned(), all)
    } else {
        crate::limits::limited_parts("4G", &binary.to_string_lossy(), &all)
    };
    let mut cmd = Command::new(program);
    cmd.args(full)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{}: {e}", binary.display()))?;
    pump(child.stdout.take().expect("piped"), log.clone());
    pump(child.stderr.take().expect("piped"), log.clone());
    Ok(child)
}

/// Ends a child's whole group and waits for it: SIGTERM, then SIGKILL after fifteen seconds.
async fn killed(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        unsafe { libc::kill(-(pid as i32), libc::SIGTERM) };
        if tokio::time::timeout(Duration::from_secs(15), child.wait())
            .await
            .is_ok()
        {
            return;
        }
        unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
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
    watching: bool,
    wanted: f64,
    watched: Duration,
    since: Option<Instant>,
}

/// What `tool` answers: a failure is a result for the AI, not an error.
#[derive(Debug, Clone)]
pub struct ToolResult {
    pub ok: bool,
    pub result: Value,
    pub error: String,
}

#[derive(Clone, Debug)]
struct Scope {
    legacy: bool,
    pairing: Option<i64>,
    engineer: Option<i64>,
    session: Option<Value>,
}

const HARNESS_PROTOCOL: i64 = 8;
const ENGINEER_OPS: [&str; 8] = [
    "poll", "tool", "world", "tips", "say", "status", "log", "model",
];
const APP_OPS: [&str; 2] = ["roster", "models"];

pub struct Server {
    root: PathBuf,
    pub port: u16,
    rcon: Arc<Mutex<Rcon>>,
    log: Arc<StdMutex<String>>,
    child: Mutex<Option<Child>>,
    watch: Arc<StdMutex<WatchState>>,
    stopped: Arc<AtomicBool>,
    watcher: StdMutex<Option<tokio::task::JoinHandle<()>>>,
    scope: Mutex<Option<Scope>>,
    app: String,
}

/// What was started so far, so a failure can stop it.
#[derive(Default)]
struct Partial {
    child: Option<Child>,
}

impl Server {
    pub async fn start(options: StartOptions) -> R<Server> {
        Self::start_with(options, factorio_binary()?).await
    }

    pub async fn start_with(options: StartOptions, binary: PathBuf) -> R<Server> {
        let root = root().join(".local").join("test-server").join(format!(
            "{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0),
            std::process::id()
        ));
        std::fs::create_dir_all(root.join("mods"))
            .map_err(|e| format!("{}: {e}", root.display()))?;
        let log = Arc::new(StdMutex::new(String::new()));
        let mut partial = Partial::default();
        // Anything failing from here on (a missing mod, map creation, a server that never answers, a startup setting read back
        // wrong) stops the process it started and removes the test's folder, so no server holds the ports.
        match Self::launch(&options, &binary, &root, &log, &mut partial).await {
            Ok(server) => Ok(server),
            Err(error) => {
                if let Some(mut c) = partial.child.take() {
                    killed(&mut c).await;
                }
                let _ = std::fs::remove_dir_all(&root);
                Err(error)
            }
        }
    }

    async fn launch(
        options: &StartOptions,
        binary: &Path,
        root: &Path,
        log: &Arc<StdMutex<String>>,
        partial: &mut Partial,
    ) -> R<Server> {
        let mods = root.join("mods");
        let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        // The mod: the embedded zip (what a player installs), or a folder copy for historical versions.
        if options.mod_dir.is_some() || options.mod_version.is_some() {
            let from = options
                .mod_dir
                .clone()
                .unwrap_or_else(|| root_of(root).join("mod"));
            copy_dir(&from, &mods.join("ai-engineer"))?;
            if let Some(v) = &options.mod_version {
                let info = mods.join("ai-engineer").join("info.json");
                let text = std::fs::read_to_string(&info).map_err(|e| io(&info, e))?;
                let re = with_version(&text, v)?;
                std::fs::write(&info, re).map_err(|e| io(&info, e))?;
            }
        } else {
            std::fs::write(
                mods.join(engineer_core::modinstall::zip_name()),
                engineer_core::modinstall::MOD_ZIP,
            )
            .map_err(|e| io(&mods, e))?;
        }
        let mods_dir = std::env::var_os("FACTORIO_MODS")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(engineer_core::modinstall::mods_dir);
        let extra = if options.mods.is_empty() {
            vec![]
        } else {
            mod_zips(&options.mods, &mods_dir)?
        };
        for (_, path) in &extra {
            link_zip(path, &mods.join(path.file_name().expect("a file name")))?;
        }
        let dlc = options.space_age || !options.mods.is_empty();
        let data = binary
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .map(|p| p.join("data"))
            .ok_or("Factorio's data folder")?;
        if !options.startup.is_empty() {
            let info_path = data.join("base").join("info.json");
            let info: Value = serde_json::from_str(
                &std::fs::read_to_string(&info_path).map_err(|e| io(&info_path, e))?,
            )
            .map_err(|e| format!("{}: {e}", info_path.display()))?;
            let version = info["version"]
                .as_str()
                .ok_or("base info.json has no version")?;
            std::fs::write(
                mods.join("mod-settings.dat"),
                encode_mod_settings(version, &options.startup)?,
            )
            .map_err(|e| io(&mods, e))?;
        }
        let mut list = vec![
            json!({"name": "base", "enabled": true}),
            json!({"name": "elevated-rails", "enabled": dlc}),
            json!({"name": "quality", "enabled": dlc}),
            json!({"name": "space-age", "enabled": dlc}),
            json!({"name": "recycler", "enabled": dlc}),
            json!({"name": "ai-engineer", "enabled": true}),
        ];
        list.extend(
            extra
                .iter()
                .map(|(n, _)| json!({"name": n, "enabled": true})),
        );
        std::fs::write(
            mods.join("mod-list.json"),
            json!({"mods": list}).to_string(),
        )
        .map_err(|e| io(&mods, e))?;
        let config = root.join("config.ini");
        let slashes = |p: &Path| p.to_string_lossy().replace('\\', "/");
        std::fs::write(
            &config,
            format!(
                "[path]\nread-data={}\nwrite-data={}\n",
                slashes(&data),
                slashes(root)
            ),
        )
        .map_err(|e| io(&config, e))?;
        let common = vec![
            "--config".to_string(),
            config.to_string_lossy().into_owned(),
            "--mod-directory".into(),
            mods.to_string_lossy().into_owned(),
        ];
        let save = root.join("test.zip");
        if let Some(from) = &options.save {
            std::fs::copy(from, &save).map_err(|e| io(from, e))?;
        } else {
            let mut created = spawn_factorio(
                binary,
                &common,
                &[
                    "--create".into(),
                    save.to_string_lossy().into_owned(),
                    "--map-gen-seed".into(),
                    "424242".into(),
                ],
                log,
            )?;
            let status = created.wait().await.map_err(|e| e.to_string())?;
            if !status.success() {
                return Err(format!(
                    "Creating the test map failed:\n{}",
                    log.lock().unwrap()
                ));
            }
        }
        // The asked port, or the next free pair after it (another test, maybe one you're running yourself, may hold it).
        let port = free_ports(options.port.unwrap_or(34398))?;
        let password = uuid::Uuid::new_v4().to_string();
        let settings = root.join("server-settings.json");
        std::fs::write(
            &settings,
            json!({"name": "ai-engineer test", "description": "Disposable test world", "require_user_verification": false,
                   "visibility": {"public": false, "lan": false}, "auto_pause": false, "autosave_interval": 0})
            .to_string(),
        )
        .map_err(|e| io(&settings, e))?;
        partial.child = Some(spawn_factorio(
            binary,
            &common,
            &[
                "--start-server".into(),
                save.to_string_lossy().into_owned(),
                "--server-settings".into(),
                settings.to_string_lossy().into_owned(),
                // RCON on this computer only (--rcon-port alone listens on every network interface).
                "--rcon-bind".into(),
                format!("127.0.0.1:{port}"),
                "--rcon-password".into(),
                password.clone(),
                "--port".into(),
                (port - 1).to_string(),
                "--bind".into(),
                "127.0.0.1".into(),
            ],
            log,
        )?);
        let mut rcon = Rcon::new(RconOptions::new("127.0.0.1", port, &password));
        let deadline = Instant::now() + Duration::from_secs(90);
        while !rcon.connected() {
            let gone = partial
                .child
                .as_mut()
                .is_some_and(|c| matches!(c.try_wait(), Ok(Some(_))));
            if gone || Instant::now() > deadline {
                return Err(format!(
                    "Factorio server didn't start:\n{}",
                    log.lock().unwrap()
                ));
            }
            if rcon.connect().await.is_err() {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
        // The startup settings the game really has (a wrong mod-settings.dat would silently give the defaults).
        if !options.startup.is_empty() {
            rcon.command("/sc rcon.print(1)").await.map_err(|e| e.0)?; // the first Lua command only warns about achievements
            for (name, want) in &options.startup {
                let code = format!(
                    "/sc local s=settings.startup[{}] rcon.print(s and tostring(s.value) or \"(no such setting)\")",
                    Value::String(name.clone())
                );
                let got = rcon
                    .command(&code)
                    .await
                    .map_err(|e| e.0)?
                    .trim()
                    .to_string();
                if !startup_matches(&got, want) {
                    let shown = match want {
                        StartupValue::Text(t) => t.clone(),
                        StartupValue::Number(n) => n.to_string(),
                        StartupValue::Bool(b) => b.to_string(),
                    };
                    return Err(format!(
                        "Startup setting {name} is {got} in the game, not {shown}:\n{}",
                        tail_of(&log.lock().unwrap(), 3000)
                    ));
                }
            }
        }
        let server = Server {
            root: root.to_path_buf(),
            port,
            rcon: Arc::new(Mutex::new(rcon)),
            log: log.clone(),
            child: Mutex::new(partial.child.take()),
            watch: Arc::new(StdMutex::new(WatchState {
                wanted: 1.0,
                ..Default::default()
            })),
            stopped: Arc::new(AtomicBool::new(false)),
            watcher: StdMutex::new(None),
            scope: Mutex::new(None),
            app: "test-app".into(),
        };
        server.watch_in_background();
        Ok(server)
    }

    /// Watching: you can join the test from your own Factorio (same mods: `ai-engineer mod install`). While a player is connected
    /// the game slows to WATCH_SPEED (default 1) so your client keeps up, and goes back to the test's speed when they leave; a
    /// test setting game.speed meanwhile is remembered for then. Joining players become spectators (a stray character would get
    /// in the tests' way). Time spent watching doesn't count against `until`'s wait.
    fn watch_in_background(&self) {
        let watch_speed: f64 = std::env::var("WATCH_SPEED")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        println!(
            "  (to watch this test: Multiplayer > Connect to address 127.0.0.1:{}; same mods as the test)",
            self.port - 1
        );
        let (rcon, watch, stopped) = (self.rcon.clone(), self.watch.clone(), self.stopped.clone());
        let handle = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                // One check at a time, and never behind a long command: a busy server is asked again next second.
                let Ok(mut r) = rcon.try_lock() else { continue };
                if !r.connected() {
                    continue;
                }
                let text = r
                    .command(
                        "/sc local n=0 for _,p in pairs(game.connected_players) do n=n+1 \
                         if p.controller_type~=defines.controllers.spectator then local c=p.character \
                         p.set_controller{type=defines.controllers.spectator} if c and c.valid then c.destroy() end end end \
                         rcon.print(n..' '..game.speed)",
                    )
                    .await;
                let Ok(text) = text else { continue };
                let nums: Vec<f64> = text
                    .trim()
                    .split(' ')
                    .filter_map(|p| p.parse().ok())
                    .collect();
                let &[players, speed] = &nums[..] else {
                    continue;
                }; // the first /sc only warns about achievements
                let set = if players > 0.0 {
                    let mut w = watch.lock().unwrap();
                    if !w.watching {
                        w.watching = true;
                        w.since = Some(Instant::now());
                        w.wanted = speed;
                        println!(
                            "  (watcher joined: game slowed from x{} to x{watch_speed})",
                            w.wanted
                        );
                    } else if speed != watch_speed {
                        w.wanted = speed; // the test changed the speed while being watched
                    }
                    (speed != watch_speed).then_some(watch_speed)
                } else {
                    let mut w = watch.lock().unwrap();
                    if w.watching {
                        w.watching = false;
                        if let Some(s) = w.since.take() {
                            w.watched += s.elapsed();
                        }
                        println!("  (watcher left: back to x{})", w.wanted);
                        Some(w.wanted)
                    } else {
                        None
                    }
                };
                if let Some(s) = set {
                    let _ = r.command(&format!("/sc game.speed={s}")).await;
                }
            }
        });
        *self.watcher.lock().unwrap() = Some(handle);
    }

    /// Real time spent with a watcher connected (the game ran slower meanwhile).
    pub fn watched(&self) -> Duration {
        let w = self.watch.lock().unwrap();
        w.watched + w.since.map(|s| s.elapsed()).unwrap_or_default()
    }

    /// The server's output so far (the last 40000 characters).
    pub fn log(&self) -> String {
        self.log.lock().unwrap().clone()
    }

    pub fn log_tail(&self, n: usize) -> String {
        tail_of(&self.log.lock().unwrap(), n).to_string()
    }

    /// A raw RCON command (what you'd type in the console, `/sc …` included): the printed text, untrimmed.
    pub async fn command(&self, text: &str) -> R<String> {
        self.rcon.lock().await.command(text).await.map_err(|e| e.0)
    }

    /// `/sc <code>`: Lua in the game's own scenario context.
    pub async fn lua(&self, code: &str) -> R<String> {
        self.command(&format!("/sc {code}")).await
    }

    /// `/sc __ai-engineer__ <code>`: Lua inside the mod (its `package.loaded`, its `storage`).
    pub async fn mod_lua(&self, code: &str) -> R<String> {
        self.command(&format!("/sc __ai-engineer__ {code}")).await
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
        poll_until(what, seconds, every, || self.watched(), check).await
    }

    /// Saves the game and copies it to `to` (to load again with `save`, e.g. after a failure).
    pub async fn keep_save(&self, to: &Path) -> R<()> {
        // (Saved over the map it was started from.)
        let saved = self.root.join("test.zip");
        let mtime = || {
            std::fs::metadata(&saved)
                .and_then(|m| m.modified())
                .map_err(|e| e.to_string())
        };
        let before = mtime()?;
        self.lua("game.server_save() rcon.print(\"ok\")").await?;
        let deadline = Instant::now() + Duration::from_secs(60);
        while mtime()? == before && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::copy(&saved, to)
            .map(|_| ())
            .map_err(|e| format!("{}: {e}", to.display()))
    }

    // ---- the mod's /aie protocol, as the harness speaks it (scripts/lib/game.ts `Game`) ----

    async fn aie_raw(&self, op: &str, payload: &Map<String, Value>) -> R<Value> {
        let mut body = Map::new();
        body.insert("op".into(), json!(op));
        body.insert("app".into(), json!(self.app));
        for (k, v) in payload {
            body.insert(k.clone(), v.clone());
        }
        let text = self
            .command(&format!(
                "/aie {}",
                engineer_core::js::stringify(&Value::Object(body))
            ))
            .await?;
        engineer_core::js::parse(&text).map_err(|_| {
            if text.contains("Unknown command") {
                "The AI Engineer mod isn't enabled in this game".to_string()
            } else {
                format!(
                    "Unexpected reply from Factorio: {}",
                    text.chars().take(200).collect::<String>()
                )
            }
        })
    }

    async fn aie_scoped(&self, op: &str, payload: &Map<String, Value>) -> R<Map<String, Value>> {
        let mut slot = self.scope.lock().await;
        if slot.is_none() {
            let hello = self.aie_raw("hello", &Map::new()).await?;
            let legacy = hello["protocol"] != json!(HARNESS_PROTOCOL);
            let mut scope = Scope {
                legacy,
                pairing: hello["pairing"].as_i64(),
                engineer: None,
                session: hello.get("session").cloned(),
            };
            if !legacy && hello["paired"] == json!(true) {
                let mut ask = Map::new();
                ask.insert("protocol".into(), json!(HARNESS_PROTOCOL));
                ask.insert("pairing".into(), json!(scope.pairing));
                ask.insert(
                    "session".into(),
                    scope.session.clone().unwrap_or(Value::Null),
                );
                let roster = self.aie_raw("roster", &ask).await?;
                scope.engineer = roster["engineers"].get(0).and_then(|e| e["id"].as_i64());
            }
            *slot = Some(scope);
        }
        let scope = slot.clone().expect("just set");
        if scope.legacy || !(ENGINEER_OPS.contains(&op) || APP_OPS.contains(&op) || op == "tools") {
            return Ok(payload.clone());
        }
        let mut out = Map::new();
        out.insert("protocol".into(), json!(HARNESS_PROTOCOL));
        if let Some(s) = &scope.session {
            out.insert("session".into(), s.clone());
        }
        for (k, v) in payload {
            out.insert(k.clone(), v.clone());
        }
        if op == "tools" {
            return Ok(out);
        }
        if let Some(p) = scope.pairing {
            out.insert("pairing".into(), json!(p));
        }
        if ENGINEER_OPS.contains(&op) && !out.contains_key("engineer") {
            if let Some(e) = scope.engineer {
                out.insert("engineer".into(), json!(e));
            }
        }
        Ok(out)
    }

    async fn aie_request(&self, op: &str, payload: Map<String, Value>) -> R<Value> {
        let test = op.starts_with("test_");
        if test {
            *self.scope.lock().await = None;
        }
        let send = if op == "hello" || op == "pair" || test {
            payload.clone()
        } else {
            self.aie_scoped(op, &payload).await?
        };
        let response = self.aie_raw(op, &send).await?;
        if test || op == "pair" {
            *self.scope.lock().await = None;
        }
        // (A stale pairing or an engineer that changed: asked again once, with what the mod says now.)
        let error = response["error"].as_str().unwrap_or("");
        if response["ok"] != json!(true)
            && (error.starts_with("Stale pairing") || error.starts_with("Not your engineer"))
            && !test
        {
            *self.scope.lock().await = None;
            let send = self.aie_scoped(op, &payload).await?;
            return self.aie_raw(op, &send).await;
        }
        Ok(response)
    }

    async fn aie_call(&self, op: &str, payload: Map<String, Value>) -> R<Value> {
        let response = self.aie_request(op, payload).await?;
        if response["ok"] != json!(true) {
            return Err(response["error"]
                .as_str()
                .filter(|e| !e.is_empty())
                .unwrap_or("Request failed")
                .to_string());
        }
        Ok(response)
    }

    /// The mod's tool by name. Tool failures are results for the AI, not errors.
    pub async fn tool(&self, name: &str, args: Value) -> R<ToolResult> {
        let mut p = Map::new();
        p.insert("name".into(), json!(name));
        p.insert("args".into(), args);
        let response = self.aie_request("tool", p).await?;
        Ok(if response["ok"] == json!(true) {
            ToolResult {
                ok: true,
                result: response["result"].clone(),
                error: String::new(),
            }
        } else {
            ToolResult {
                ok: false,
                result: Value::Null,
                error: response["error"]
                    .as_str()
                    .filter(|e| !e.is_empty())
                    .unwrap_or("Tool failed")
                    .to_string(),
            }
        })
    }

    /// Test-only: a player-less engineer. Fails when `surface` doesn't exist; returns where it really is. `engineer_id` (the first
    /// spawn only): the engineer's id, 0 by default, which the suites' own Lua addresses it by (TEST_ENGINEER_ID sets another).
    pub async fn test_spawn(
        &self,
        position: Option<(f64, f64)>,
        surface: Option<&str>,
        engineer_id: Option<i64>,
    ) -> R<Value> {
        let from_env = std::env::var("TEST_ENGINEER_ID")
            .ok()
            .and_then(|v| v.parse::<i64>().ok());
        let mut p = Map::new();
        if let Some((x, y)) = position {
            p.insert("position".into(), json!({"x": x, "y": y}));
        }
        if let Some(s) = surface {
            p.insert("surface".into(), json!(s));
        }
        if let Some(id) = engineer_id.or(from_env) {
            p.insert("engineer_id".into(), json!(id));
        }
        self.aie_call("test_spawn", p).await
    }

    /// Test-only stand-in for the owner's keep-busy checkbox.
    pub async fn test_keep_busy(&self, on: bool) -> R<Value> {
        let mut p = Map::new();
        p.insert("on".into(), json!(on));
        self.aie_call("test_keep_busy", p).await
    }

    /// Closes the server and waits for it: stops the watcher, the RCON connection and the process (its whole group), then removes
    /// the folder. Safe after a failure.
    pub async fn stop(self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(w) = self.watcher.lock().unwrap().take() {
            w.abort();
            let _ = w.await;
        }
        self.rcon.lock().await.close();
        if let Some(mut c) = self.child.lock().await.take() {
            killed(&mut c).await;
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }

    /// Where the test world lives (it exists until `stop`).
    pub fn folder(&self) -> &Path {
        &self.root
    }
}

/// The repository root from a test folder `<root>/.local/test-server/<id>`.
fn root_of(folder: &Path) -> PathBuf {
    folder
        .ancestors()
        .nth(3)
        .map(Path::to_path_buf)
        .unwrap_or_else(root)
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
mod tests {
    use super::*;

    #[test]
    fn ports_skip_a_pair_something_holds() {
        let first = free_ports(36100).unwrap();
        // Holding the RCON port of the first pair moves the next start to the pair after it.
        let held = std::net::TcpListener::bind(("127.0.0.1", first)).unwrap();
        let second = free_ports(first).unwrap();
        assert_eq!(second, first + 2);
        // The game's UDP port counts too.
        let udp = std::net::UdpSocket::bind(("127.0.0.1", second - 1)).unwrap();
        assert_eq!(free_ports(first).unwrap(), first + 4);
        drop((held, udp));
    }

    #[test]
    fn startup_values_are_compared_as_the_game_prints_them() {
        assert!(startup_matches(
            "fulgora",
            &StartupValue::Text("fulgora".into())
        ));
        assert!(!startup_matches(
            "nauvis",
            &StartupValue::Text("fulgora".into())
        ));
        assert!(startup_matches("2.50", &StartupValue::Number(2.5)));
        assert!(!startup_matches(
            "(no such setting)",
            &StartupValue::Number(2.5)
        ));
        assert!(startup_matches("true", &StartupValue::Bool(true)));
    }

    #[test]
    fn dependencies_name_only_the_required_mods() {
        for (dep, want) in [
            ("flib >= 0.17.0", Some("flib")),
            ("base", Some("base")),
            ("~ cf-lib", Some("cf-lib")),
            ("? obsidiax", None),
            ("(?) hidden", None),
            ("! other", None),
            ("", None),
        ] {
            assert_eq!(required_name(dep).as_deref(), want, "{dep}");
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn until_returns_what_the_check_gives_and_times_out_with_its_label() {
        let mut n = 0;
        let got = poll_until(
            "three",
            5.0,
            Duration::from_millis(1),
            || Duration::ZERO,
            async || {
                n += 1;
                Ok((n == 3).then_some(n))
            },
        )
        .await;
        assert_eq!(got, Ok(3));
        let late: R<()> = poll_until(
            "never",
            0.05,
            Duration::from_millis(5),
            || Duration::ZERO,
            async || Ok(None),
        )
        .await;
        assert_eq!(late, Err("Timed out waiting for never".into()));
        let failed: R<()> = poll_until(
            "x",
            5.0,
            Duration::from_millis(5),
            || Duration::ZERO,
            async || Err("boom".to_string()),
        )
        .await;
        assert_eq!(failed, Err("boom".into()));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn time_spent_watching_is_not_waited_against() {
        // A clock that says half a second was watched after each look: a 0.3 s budget outlasts several looks.
        let looks = std::cell::Cell::new(0u32);
        let watched = || {
            looks.set(looks.get() + 1);
            Duration::from_millis(500) * (looks.get() / 2)
        };
        let mut n = 0;
        let got = poll_until(
            "late",
            0.3,
            Duration::from_millis(60),
            watched,
            async || {
                n += 1;
                Ok((n == 6).then_some(n))
            },
        )
        .await;
        assert_eq!(got, Ok(6));
    }

    /// A stand-in `factorio` (a shell script at `<dir>/bin/x64/factorio`): `body` is its code after the arguments are known.
    #[cfg(unix)]
    fn stub(name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("xtask-stub-{name}-{}", std::process::id()));
        let bin = dir.join("bin").join("x64");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let path = bin.join("factorio");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// The two lifecycle tests look at the same folder of leftovers, so they take turns.
    static TURNS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// The test folders this process made and didn't remove.
    fn leftovers() -> Vec<PathBuf> {
        let suffix = format!("-{}", std::process::id());
        std::fs::read_dir(root().join(".local").join("test-server"))
            .map(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.to_string_lossy().ends_with(&suffix))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "current_thread")]
    async fn a_failed_map_creation_is_an_error_with_the_log_and_leaves_nothing_behind() {
        let _turn = TURNS.lock().await;
        let binary = stub("create", "echo creating-failed-here; exit 3");
        let error = Server::start_with(StartOptions::port(36200), binary)
            .await
            .err()
            .expect("must fail");
        assert!(
            error.starts_with("Creating the test map failed:")
                && error.contains("creating-failed-here"),
            "{error}"
        );
        assert!(leftovers().is_empty(), "{:?}", leftovers());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "current_thread")]
    async fn a_server_that_ends_before_rcon_answers_fails_at_once_and_leaves_nothing_behind() {
        // Creates the map (touches the file after --create), then the server run ends by itself.
        let _turn = TURNS.lock().await;
        let binary = stub(
            "dies",
            r#"case "$*" in *--create*) while [ $# -gt 0 ]; do [ "$1" = --create ] && : > "$2"; shift; done;; *) echo server-died-early; exit 1;; esac"#,
        );
        let started = Instant::now();
        let error = Server::start_with(StartOptions::port(36210), binary)
            .await
            .err()
            .expect("must fail");
        assert!(
            error.starts_with("Factorio server didn't start:")
                && error.contains("server-died-early"),
            "{error}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "waited for the deadline"
        );
        assert!(leftovers().is_empty(), "{:?}", leftovers());
    }

    #[test]
    fn a_log_keeps_its_tail_on_a_character_boundary() {
        let s = "é".repeat(100);
        assert!(tail_of(&s, 51).chars().all(|c| c == 'é'));
        assert_eq!(tail_of("abc", 10), "abc");
    }

    #[test]
    fn a_version_is_replaced_in_info_json() {
        let out = with_version(
            "{\n  \"name\": \"x\",\n  \"version\": \"0.2.44\",\n  \"a\": 1\n}",
            "0.2.40",
        )
        .unwrap();
        assert_eq!(
            out,
            "{\n  \"name\": \"x\",\n  \"version\": \"0.2.40\",\n  \"a\": 1\n}"
        );
    }
}
