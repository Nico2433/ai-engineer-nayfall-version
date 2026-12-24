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

/// Furnaces turned into assembling machines, as Krastorio 2 does: the same machine, but it takes nothing until its recipe is set. With
/// `RECIPE_FURNACES=1` every suite's server has it, so the whole base game's play can be run on them.
fn recipe_furnaces_mod() -> (String, Vec<(String, String)>) {
    let name = "aie-test-recipe-furnaces";
    (
        name.into(),
        vec![
            (
                "info.json".into(),
                serde_json::json!({"name": name, "version": "1.0.0", "title": name, "author": "test",
                    "factorio_version": "2.1", "dependencies": ["base"]})
                .to_string(),
            ),
            (
                "data-updates.lua".into(),
                r#"for name, f in pairs(table.deepcopy(data.raw.furnace)) do
  local smelts = false
  for _, c in pairs(f.crafting_categories or {}) do if c == "smelting" then smelts = true end end
  if smelts then
    f.type, f.source_inventory_size, f.result_inventory_size = "assembling-machine", nil, nil
    data.raw.furnace[name] = nil
    data:extend({f})
  end
end
"#
                .into(),
            ),
        ],
    )
}

/// `mod(n)`, the one finder of the mod's modules: the `package.loaded` key (`<mod>/scripts/<path>.lua` today; a dotted
/// `scripts.<path>` too) whose path under `scripts` ends with `/n` (`n` may be a path suffix, `combat.defense` or
/// `combat/defense`), exactly one, else a Lua error naming `n`. Never picks by `pairs` order.
pub const MOD_PRELUDE: &str = "local function mod(n) n = n:gsub('%.', '/') local hit, c for k, v in pairs(package.loaded) do if type(k) == 'string' then local p = k:gsub('%.lua$', ''):gsub('%.', '/') if p:find('scripts/', 1, true) and p:sub(-#n - 1) == '/' .. n then c = (c or 0) + 1 hit = v end end end if c ~= 1 then error('mod(' .. n .. '): ' .. (c or 0) .. ' modules match') end return hit end";

const MOD_MARK: &str = "/sc __ai-engineer-nayfall__ ";

/// A `/sc __ai-engineer-nayfall__ ...` command with `mod` defined in front of its code (unless the code defines its own).
fn with_mod_prelude(text: &str) -> String {
    match text.strip_prefix(MOD_MARK) {
        Some(code) if !code.contains("local function mod(") => {
            format!("{MOD_MARK}{MOD_PRELUDE} {code}")
        }
        _ => text.to_string(),
    }
}

/// Keeps the CPU busy a few ms. A server idle between commands runs on a clocked-down core, where the same work takes several
/// times longer than in a game that keeps it awake: every command that times something spins first, in the same command.
const WARM: &str = "do local x = 0 for i = 1, 5000000 do x = x + i % 7 end end ";

/// `text` with the CPU warmed in front of its code, when it is Lua that times something.
fn warmed(text: String) -> String {
    if !text.contains("helpers.create_profiler") {
        return text;
    }
    let mark = [MOD_MARK, "/sc "].into_iter().find(|m| text.starts_with(m));
    match mark {
        Some(mark) => format!("{mark}{WARM}{}", &text[mark.len()..]),
        None => text,
    }
}

/// The last `max` bytes (on a character boundary).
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
const SECRET_SHOWN: &str = "<rcon-password>";

/// What the game printed, bounded, with the RCON password redacted wherever it is read (also when it was split across chunks).
#[derive(Default)]
pub struct Log {
    text: StdMutex<String>,
    secret: StdMutex<Option<String>>,
    saves_finished: std::sync::atomic::AtomicU64,
}

impl Log {
    pub fn set_secret(&self, secret: &str) {
        *self.secret.lock().unwrap() = Some(secret.to_string());
    }

    pub fn push(&self, chunk: &str) {
        let mut l = self.text.lock().unwrap();
        const FINISHED: &[u8] = b"Saving finished";
        let start = l.len().saturating_sub(FINISHED.len() - 1);
        l.push_str(chunk);
        if l.as_bytes()[start..]
            .windows(FINISHED.len())
            .any(|w| w == FINISHED)
        {
            self.saves_finished.fetch_add(1, Ordering::SeqCst);
        }
        let cut = l.len().saturating_sub(LOG_KEEP);
        if cut > 0 {
            let mut i = cut;
            while !l.is_char_boundary(i) {
                i += 1;
            }
            l.drain(..i);
        }
    }

    pub fn get(&self) -> String {
        let text = self.text.lock().unwrap().clone();
        match self.secret.lock().unwrap().as_deref() {
            Some(s) if !s.is_empty() => text.replace(s, SECRET_SHOWN),
            _ => text,
        }
    }

    pub fn tail(&self, n: usize) -> String {
        tail_of(&self.get(), n).to_string()
    }
}

fn pump<T: tokio::io::AsyncRead + Unpin + Send + 'static>(mut from: T, log: Arc<Log>) {
    tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match from.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => log.push(&String::from_utf8_lossy(&buf[..n])),
            }
        }
    });
}

/// Starts Factorio with `args` under the game's limits (4G, no swap, low priority) in its own process group, registered with
/// `cleanup` before it can do anything.
fn spawn_factorio(
    binary: &Path,
    common: &[String],
    args: &[String],
    log: &Arc<Log>,
    cleanup: &Cleanup,
) -> R<Arc<Owned>> {
    let mut all: Vec<String> = vec![];
    all.extend(common.iter().cloned());
    all.extend(args.iter().cloned());
    let (program, full) = crate::limits::limited_parts("4G", &binary.to_string_lossy(), &all)?;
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
    cleanup
        .adopt(child)
        .ok_or_else(|| format!("{} ended before it could be followed", binary.display()))
}

/// `<repository>/<parts…>` as real, canonical directories (made when missing, never through a link): the base the harness puts
/// what it makes under.
pub fn private_dir(parts: &[&str]) -> R<PathBuf> {
    let mut base = root();
    for part in parts {
        base.push(part);
        match base.symlink_metadata() {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(format!(
                    "{} is a link: refusing to put anything under it",
                    base.display()
                ));
            }
            Ok(m) if !m.is_dir() => return Err(format!("{} is not a directory", base.display())),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&base).map_err(|e| format!("{}: {e}", base.display()))?;
            }
            Err(e) => return Err(format!("{}: {e}", base.display())),
        }
    }
    if base.canonicalize().map_err(|e| e.to_string())? != base {
        return Err(format!(
            "{} resolves elsewhere: refusing to use it",
            base.display()
        ));
    }
    Ok(base)
}

/// A new directory under `base` with a fresh name (`<prefix>-<ms>-<pid>-<n>`), made exclusively (`create_dir`, so an existing path
/// is never reused) and private to the user.
pub fn exclusive_dir(base: &Path, prefix: &str) -> R<PathBuf> {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    for _ in 0..100 {
        let name = format!(
            "{prefix}-{}-{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0),
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        let dir = base.join(name);
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
    }
    Err(format!(
        "couldn't find an unused name under {}",
        base.display()
    ))
}

/// The scratch folder for one server: exclusive, private, under `.local/test-server`. Only this folder is ever removed.
fn make_scratch() -> R<PathBuf> {
    // (Names start with the time: the lifecycle tests find their own by `-<pid>-`.)
    let base = private_dir(&[".local", "test-server"])?;
    let dir = exclusive_dir(&base, "w")?;
    Ok(dir)
}

/// The mod's folder the harness copies from: this tree's `mod/` when none is given.
fn tree_mod() -> PathBuf {
    root().join("mod")
}

/// Whether a server's early output says a port was taken (so the next pair is worth trying) rather than anything else.
fn bind_collision(log: &str) -> bool {
    let l = log.to_lowercase();
    [
        "already in use",
        "couldn't bind",
        "could not bind",
        "cannot bind",
        "failed to bind",
    ]
    .iter()
    .any(|p| l.contains(p))
}

enum Boot {
    Ready(Rcon),
    PortTaken,
    Failed(String),
}

/// Waits for the server's RCON to answer: connect every 300 ms until `timeout`, and give up at once when the process ends first.
async fn boot(child: &Owned, port: u16, password: &str, log: &Log, timeout: Duration) -> Boot {
    let mut rcon = Rcon::new(RconOptions::new("127.0.0.1", port, password));
    let deadline = Instant::now() + timeout;
    while !rcon.connected() {
        let gone = child.has_exited();
        if gone || Instant::now() > deadline {
            if gone {
                tokio::time::sleep(Duration::from_millis(200)).await; // (the output still being read)
            }
            let text = log.get();
            if gone && bind_collision(&text) {
                return Boot::PortTaken;
            }
            return Boot::Failed(format!("Factorio server didn't start:\n{text}"));
        }
        if rcon.connect().await.is_err() {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
    Boot::Ready(rcon)
}

pub struct Server {
    root: PathBuf,
    pub port: u16,
    rcon: Arc<Mutex<Rcon>>,
    log: Arc<Log>,
    owned: Arc<Owned>,
    watch: Arc<StdMutex<WatchState>>,
    stopped: Arc<AtomicBool>,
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

    async fn launch(
        options: &StartOptions,
        binary: &Path,
        root: &Path,
        cleanup: &Cleanup,
    ) -> R<Server> {
        let log = Arc::new(Log::default());
        let mods = root.join("mods");
        std::fs::create_dir(&mods).map_err(|e| format!("{}: {e}", mods.display()))?;
        let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        // The mod: the embedded zip (what a player installs), or a folder copy for historical versions.
        if let Some(from) = &options.mods_from {
            for e in std::fs::read_dir(from).map_err(|e| io(from, e))?.flatten() {
                let (src, name) = (e.path(), e.file_name());
                if name.to_string_lossy().starts_with("ai-engineer-nayfall") {
                    continue;
                }
                // (A zip the copy itself only links to is linked the same way: the game reads it, and they are gigabytes.)
                #[cfg(unix)]
                if name.to_string_lossy().ends_with(".zip")
                    && let Ok(to) = std::fs::read_link(&src)
                {
                    std::os::unix::fs::symlink(to, mods.join(&name)).map_err(|e| io(&src, e))?;
                    continue;
                }
                if src.is_dir() {
                    copy_dir(&src, &mods.join(&name))?;
                } else {
                    std::fs::copy(&src, mods.join(&name)).map_err(|e| io(&src, e))?;
                }
            }
            std::fs::write(
                mods.join(engineer_core::modinstall::zip_name()),
                engineer_core::modinstall::MOD_ZIP,
            )
            .map_err(|e| io(&mods, e))?;
        } else if options.mod_dir.is_some() || options.mod_version.is_some() {
            let from = options.mod_dir.clone().unwrap_or_else(tree_mod);
            copy_dir(&from, &mods.join("ai-engineer-nayfall"))?;
            if let Some(v) = &options.mod_version {
                let info = mods.join("ai-engineer-nayfall").join("info.json");
                let text = std::fs::read_to_string(&info).map_err(|e| io(&info, e))?;
                std::fs::write(&info, with_version(&text, v)?).map_err(|e| io(&info, e))?;
            }
        } else {
            std::fs::write(
                mods.join(engineer_core::modinstall::zip_name()),
                engineer_core::modinstall::MOD_ZIP,
            )
            .map_err(|e| io(&mods, e))?;
        }
        // (`mods_dir` honours FACTORIO_MODS itself.)
        let mods_dir = engineer_core::modinstall::mods_dir()?;
        let extra = if options.mods.is_empty() {
            vec![]
        } else {
            mod_zips(&options.mods, &mods_dir)?
        };
        // Copies, never links: the owner's zips are read, and what the game opens in the scratch folder is its own file.
        for (_, path) in &extra {
            let to = mods.join(path.file_name().expect("a file name"));
            std::fs::copy(path, &to).map_err(|e| format!("copying {}: {e}", path.display()))?;
        }
        for (name, files) in &options.fixture_mods {
            let dir = mods.join(name);
            std::fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
            for (file, text) in files {
                std::fs::write(dir.join(file), text).map_err(|e| io(&dir.join(file), e))?;
            }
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
            json!({"name": "ai-engineer-nayfall", "enabled": true}),
        ];
        list.extend(
            extra
                .iter()
                .map(|(n, _)| json!({"name": n, "enabled": true})),
        );
        list.extend(
            options
                .fixture_mods
                .iter()
                .map(|(n, _)| json!({"name": n, "enabled": true})),
        );
        if options.mods_from.is_none() {
            std::fs::write(
                mods.join("mod-list.json"),
                json!({"mods": list}).to_string(),
            )
            .map_err(|e| io(&mods, e))?;
        }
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
            let created = spawn_factorio(
                binary,
                &common,
                &[
                    "--create".into(),
                    save.to_string_lossy().into_owned(),
                    "--map-gen-seed".into(),
                    "424242".into(),
                ],
                &log,
                cleanup,
            )?;
            let limit = options.create_timeout.unwrap_or(Duration::from_secs(300));
            // (Whatever the creator leaves running in its group is ended with it, before its id is let go.)
            let Some(status) = created.wait_exit(limit).await? else {
                created.terminate(Duration::from_secs(5)).await?;
                return Err(format!(
                    "Creating the test map took over {} s and was stopped:\n{}",
                    limit.as_secs(),
                    log.get()
                ));
            };
            if !status.success() {
                return Err(format!("Creating the test map failed:\n{}", log.get()));
            }
        }
        let password = uuid::Uuid::new_v4().to_string();
        log.set_secret(&password);
        let mut attempt_log = log.clone();
        let settings = root.join("server-settings.json");
        std::fs::write(
            &settings,
            json!({"name": "ai-engineer test", "description": "Disposable test world", "require_user_verification": false,
                   "visibility": {"public": false, "lan": false}, "auto_pause": false, "autosave_interval": 0})
            .to_string(),
        )
        .map_err(|e| io(&settings, e))?;
        // The asked port, or the next free pair after it (another test, maybe one you're running yourself, may hold it): a pair
        // that was free when looked at can be taken before the game binds it, so a start that dies on a taken port tries the next.
        let mut from = options.port.unwrap_or(34398);
        let mut started = None;
        for _ in 0..6 {
            let port = free_ports(from)?;
            // (A fresh log for each launch: a collision is told from this launch's own output, never from an earlier one's.)
            attempt_log = Arc::new(Log::default());
            attempt_log.set_secret(&password);
            let child = spawn_factorio(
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
                &attempt_log,
                cleanup,
            )?;
            match boot(
                &child,
                port,
                &password,
                &attempt_log,
                options.ready_timeout.unwrap_or(Duration::from_secs(90)),
            )
            .await
            {
                Boot::Ready(rcon) => {
                    started = Some((port, rcon, child));
                    break;
                }
                Boot::PortTaken => {
                    child.terminate(Duration::from_secs(5)).await?;
                    from = port + 2;
                }
                Boot::Failed(e) => {
                    child.terminate(Duration::from_secs(5)).await?;
                    return Err(e);
                }
            }
        }
        let (port, mut rcon, child) = started.ok_or_else(|| {
            format!(
                "Factorio kept finding its ports taken:\n{}",
                attempt_log.get()
            )
        })?;
        let server = Server {
            root: root.to_path_buf(),
            port,
            rcon: Arc::new(Mutex::new(Rcon::new(RconOptions::new(
                "127.0.0.1",
                port,
                &password,
            )))),
            log: attempt_log.clone(),
            owned: child,
            watch: Arc::new(StdMutex::new(WatchState {
                wanted: 1.0,
                ..Default::default()
            })),
            stopped: Arc::new(AtomicBool::new(false)),
            cleanup: cleanup.clone(),
            password: password.clone(),
        };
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
                        log.tail(3000)
                    ));
                }
            }
        }
        // (The connection that read the settings back is the one the suites use.)
        *server.rcon.lock().await = rcon;
        if !options.unwatched {
            server.watch_in_background();
        }
        Ok(server)
    }

    /// Watching: you can join the test from your own Factorio (same mods: `ai-engineer mod install`). While a player is connected
    /// the game slows to WATCH_SPEED (default 1) so your client keeps up, and goes back to the test's speed when they leave; a
    /// test setting game.speed meanwhile is remembered for then. Joining players become spectators (a stray character would get
    /// in the tests' way). Time spent watching doesn't count against `until`'s wait. (Not exercised by a test: it needs a real
    /// client; check it by hand with a second Factorio.)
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
                    return; // (closed: the server is being stopped)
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
        self.cleanup.add_task(handle);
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

    /// What the game wrote with `helpers.write_file` to `name`, empty when it wrote nothing.
    pub fn script_output(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join("script-output").join(name)).unwrap_or_default()
    }

    pub fn log_tail(&self, n: usize) -> String {
        self.log.tail(n)
    }

    /// A raw RCON command (what you'd type in the console, `/sc …` included): the printed text, untrimmed.
    pub async fn command(&self, text: &str) -> R<String> {
        let text = warmed(with_mod_prelude(text));
        let text = text.as_str();
        self.rcon.lock().await.command(text).await.map_err(|e| e.0)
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
        poll_until(what, seconds, every, || self.watched(), check).await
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
        r.connect().await.map_err(|e| e.0)?;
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
    pub async fn stop(self) -> R<()> {
        self.stopped.store(true, Ordering::SeqCst);
        self.cleanup.abort_tasks().await; // (the watcher: aborted and joined before the connection closes)
        self.rcon.lock().await.close();
        let mut errors = vec![];
        if let Err(e) = self.owned.terminate(Duration::from_secs(15)).await {
            errors.push(e);
        }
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

    #[test]
    fn a_log_keeps_its_tail_on_a_character_boundary() {
        let s = "é".repeat(100);
        assert!(tail_of(&s, 51).chars().all(|c| c == 'é'));
        assert_eq!(tail_of("abc", 10), "abc");
    }

    #[test]
    fn the_rcon_password_never_shows_in_the_log() {
        let log = Log::default();
        log.set_secret("s3cret-pw");
        log.push("started with --rcon-password s3cret-pw ok\n");
        log.push("and s3cret");
        log.push("-pw split over two chunks");
        let all = log.get();
        assert!(!all.contains("s3cret"), "{all}");
        assert!(all.contains("<rcon-password>") && !log.tail(60).contains("s3cret"));
    }

    #[test]
    fn a_taken_port_is_told_from_other_failures() {
        assert!(bind_collision(
            "Error: Network error has occurred: Address already in use"
        ));
        assert!(bind_collision("Couldn't bind socket"));
        assert!(!bind_collision("Error: mod ai-engineer failed to load"));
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

    #[test]
    fn a_scratch_folder_is_new_private_and_under_the_repository() {
        let a = make_scratch().unwrap();
        let b = make_scratch().unwrap();
        assert_ne!(a, b);
        assert!(a.starts_with(root().join(".local").join("test-server")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(a.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        }
        // Only a real directory is removed: a link in its place is left alone.
        std::fs::remove_dir(&b).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&a, &b).unwrap();
            assert!(crate::cleanup::remove_scratch(&b).is_err());
            std::fs::remove_file(&b).unwrap();
        }
        crate::cleanup::remove_scratch(&a).unwrap();
        assert!(!a.exists());
    }
}
