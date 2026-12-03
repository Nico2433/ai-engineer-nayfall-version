//! Fail closed before a coding CLI is used: which program exactly (an absolute path, run from there every turn), whether its
//! version is one the lock-down was tested with, whether the machine administrator's policy files exist (the app can't
//! remove those), and, for OpenCode, whether the app-owned login exists. Also where the CLI runs: never under a folder
//! that holds project configuration it would load.
use super::backends::{child_env, process_env};
use crate::config::{CliKind, home_dir};
use crate::setup::managed_settings;
use regex::Regex;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// Versions the flags were tested with: refused below, warned about above.
fn tested(kind: CliKind) -> ((u32, u32), &'static str) {
    match kind {
        CliKind::ClaudeCode => ((2, 0), "2.x"),
        CliKind::Codex => ((0, 170), "0.17x"),
        CliKind::OpenCode => ((2, 4), "2.4.x"),
    }
}

static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\.(\d+)\.(\d+)").unwrap());

/// `[major, minor, patch]` from a CLI's `--version` text.
pub fn parse_version(text: &str) -> Option<[u32; 3]> {
    let m = VERSION.captures(text)?;
    Some([m[1].parse().ok()?, m[2].parse().ok()?, m[3].parse().ok()?])
}

#[derive(Debug, Default, PartialEq)]
pub struct Verdict {
    pub refuse: Option<String>,
    pub warn: Option<String>,
}

/// What to do with a version: refuse (below the tested ones, or unreadable), warn (above them) or accept.
pub fn version_verdict(kind: CliKind, version: Option<[u32; 3]>) -> Verdict {
    let label = kind.label();
    let (min, tested) = tested(kind);
    let Some(v) = version else {
        return Verdict {
            refuse: Some(format!(
                "{label}'s version couldn't be read, and only {tested} was tested."
            )),
            warn: None,
        };
    };
    let (major, minor) = (v[0], v[1]);
    let text = format!("{}.{}.{}", v[0], v[1], v[2]);
    if major < min.0 || (major == min.0 && minor < min.1) {
        return Verdict {
            refuse: Some(format!(
                "{label} {text} is older than the ones tested ({tested}): update it."
            )),
            warn: None,
        };
    }
    let above = match kind {
        CliKind::ClaudeCode => major > min.0,
        CliKind::Codex => major > 0 || minor > 179,
        CliKind::OpenCode => major > min.0 || minor > min.1,
    };
    Verdict {
        refuse: None,
        warn: above.then(|| format!("{label} {text} is newer than the ones tested ({tested}); it may offer tools the app's lock-down doesn't know. Run `bun run test:cli` to check.")),
    }
}

#[derive(Debug, PartialEq)]
pub struct Resolved {
    pub path: String,
    pub version: String,
    pub warnings: Vec<String>,
}

#[derive(Default)]
pub struct ResolveOptions<'a> {
    pub allow_managed_policy: bool,
    pub exists: Option<&'a dyn Fn(&str) -> bool>,
    pub path: Option<String>,
}

/// A command on a PATH (the first executable file), as an absolute path.
pub fn which(command: &str, path: &str) -> Option<PathBuf> {
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .map(String::from)
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(path) {
        for ext in &exts {
            let candidate = dir.join(format!("{command}{ext}"));
            if is_executable(&candidate) {
                // Absolute before anything changes the working directory (a relative PATH entry would then point
                // somewhere else).
                return Some(std::path::absolute(&candidate).unwrap_or(candidate));
            }
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Runs a program to completion with a clean environment, returning its exit code and stdout+stderr; None when it
/// couldn't be started or took longer than `limit` (then it's killed).
pub fn run_quiet(
    program: &Path,
    args: &[&str],
    env: &BTreeMap<String, String>,
    cwd: &Path,
    limit: Duration,
) -> Option<(i32, String)> {
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .envs(env)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let a = drain(child.stdout.take()?);
    let b = drain(child.stderr.take()?);
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let text = format!(
        "{} {}",
        a.join().unwrap_or_default(),
        b.join().unwrap_or_default()
    );
    status.map(|s| (s.code().unwrap_or(-1), text))
}

fn drain<R: std::io::Read + Send + 'static>(mut r: R) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = r.read_to_string(&mut s);
        s
    })
}

/// The CLI's absolute path and version, or a message for the owner. The program found on the PATH is the one run from
/// then on (by its absolute path); its version is asked with a clean environment, in a throwaway home.
pub fn resolve_cli(kind: CliKind, o: &ResolveOptions) -> Result<Resolved, String> {
    let label = kind.label();
    let path = o
        .path
        .clone()
        .or_else(|| std::env::var("PATH").ok())
        .unwrap_or_default();
    let found = which(kind.command(), &path).ok_or_else(|| {
        format!(
            "{label} isn't installed, or {} isn't on the PATH.",
            kind.command()
        )
    })?;
    let scratch = std::env::temp_dir().join(format!("aie-ver-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let env = child_env(
        &process_env(),
        &scratch.to_string_lossy(),
        false,
        &BTreeMap::new(),
    );
    let ran = run_quiet(
        &found,
        &["--version"],
        &env,
        &scratch,
        Duration::from_secs(20),
    );
    let _ = std::fs::remove_dir_all(&scratch);
    let (code, output) = ran.clone().unwrap_or((-1, String::new()));
    let version = parse_version(&output);
    let verdict = version_verdict(kind, if code == 0 { version } else { None });
    if let Some(r) = verdict.refuse {
        return Err(format!("{r} ({})", found.display()));
    }
    let exists_default = |p: &str| Path::new(p).exists();
    let exists: &dyn Fn(&str) -> bool = o.exists.unwrap_or(&exists_default);
    let managed = managed_settings(kind, exists);
    if !managed.is_empty() && !o.allow_managed_policy {
        return Err(format!(
            "{label} has machine-wide settings ({}): your administrator's policy, which it reads whatever home it runs in and the app can't remove, and which may add tools, hooks or instructions to the engineer. Not used. If you accept that, set \"allowManagedPolicy\": true on its profile in config.json.",
            managed.join(", ")
        ));
    }
    let mut warnings: Vec<String> = verdict.warn.into_iter().collect();
    if !managed.is_empty() {
        warnings.push(format!(
            "{label} reads your administrator's policy ({}), as you allowed.",
            managed.join(", ")
        ));
    }
    let v = version.unwrap_or_default();
    Ok(Resolved {
        path: found.to_string_lossy().into_owned(),
        version: format!("{}.{}.{}", v[0], v[1], v[2]),
        warnings,
    })
}

/// Files and folders that a CLI loads as project configuration or instructions when they're in its folder or above it.
const PROJECT_FILES: [&str; 4] = ["AGENTS.md", "CLAUDE.md", "CLAUDE.local.md", ".mcp.json"];
const PROJECT_DIRS: [&str; 4] = [".claude", ".codex", ".opencode", ".agents"];

/// The first project configuration in `dir` or any folder above it. The owner's own home counts only for its files (its
/// `.claude`, `.codex`… are their user-level settings, which a private HOME keeps the CLI from reading).
pub fn project_config_above(
    dir: &Path,
    home: &Path,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let mut at = dir.to_path_buf();
    loop {
        for name in PROJECT_FILES {
            if exists(&at.join(name)) {
                return Some(at.join(name));
            }
        }
        if at != home {
            for name in PROJECT_DIRS {
                if exists(&at.join(name)) {
                    return Some(at.join(name));
                }
            }
        }
        match at.parent() {
            Some(p) if p != at => at = p.to_path_buf(),
            _ => return None,
        }
    }
}

/// `project_config_above` on the real file system, with the owner's real home.
pub fn project_config_here(dir: &Path) -> Option<PathBuf> {
    project_config_above(dir, &home_dir(), &|p: &Path| p.exists())
}

/// Whether the app-owned OpenCode login has a provider (`opencode auth list`, run with its own home and database).
pub fn opencode_logged_in(path: &Path, env: &BTreeMap<String, String>, cwd: &Path) -> bool {
    static NO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)no authenticated").unwrap());
    static YES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)stored|authenticated").unwrap());
    match run_quiet(
        path,
        &["auth", "list", "--standalone"],
        env,
        cwd,
        Duration::from_secs(30),
    ) {
        Some((0, out)) => YES.is_match(&out) && !NO.is_match(&out),
        _ => false,
    }
}
