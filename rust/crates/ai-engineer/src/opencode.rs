//! OpenCode inside the app: its own home and database (`login/opencode` under the app's data folder: never the owner's own
//! OpenCode login, database or settings), the providers signed in to there, and the sign-in itself, which is interactive:
//! the console runs it on its own terminal, the window opens a terminal emulator for it. Nothing here prints or keeps a
//! secret; the sign-in is typed into OpenCode itself.
use engineer_core::cli::backends::{child_env, process_env};
use engineer_core::cli::resolve::{run_quiet, which};
use engineer_core::detect::RealDeps;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// OpenCode's app-owned home: the variables and folder to run it with.
#[derive(Clone, Debug)]
pub struct Home {
    pub env: BTreeMap<String, String>,
    pub cwd: PathBuf,
    pub home: PathBuf,
}

/// Makes (private to this user, and checked) and describes the app-owned home under `root` (default: the app's own).
pub fn home(root: Option<&Path>) -> Result<Home, String> {
    let root = root
        .map(Path::to_path_buf)
        .unwrap_or_else(engineer_core::cli::driver::cli_root);
    let (home, db) = engineer_core::cli::driver::opencode_login(&root);
    engineer_core::cli::proc::ensure_private_dir(&home, &root)
        .map_err(|e| format!("OpenCode's login folder isn't private to this user: {e}"))?;
    let extra = [("OPENCODE_DB".to_string(), db.to_string_lossy().into_owned())].into();
    let env = child_env(&process_env(), &home.to_string_lossy(), false, &extra);
    Ok(Home {
        env,
        cwd: std::env::temp_dir(),
        home,
    })
}

/// Where `opencode` is: on `path` (default the process's).
pub fn find(path: Option<&str>) -> Option<String> {
    let p = path
        .map(String::from)
        .unwrap_or_else(|| std::env::var("PATH").unwrap_or_default());
    which("opencode", &p).map(|p| p.to_string_lossy().into_owned())
}

/// The names in `opencode auth list` (JSON or text). No secret is ever in either.
pub fn parse_providers(out: &str) -> Vec<String> {
    let name = |v: &serde_json::Value| -> Option<String> {
        ["name", "label", "integration", "provider", "id"]
            .iter()
            .find_map(|k| v.get(k).and_then(|x| x.as_str()))
            .map(String::from)
    };
    let mut names: Vec<String> = match serde_json::from_str::<serde_json::Value>(out.trim()) {
        Ok(serde_json::Value::Array(a)) => a.iter().filter_map(name).collect(),
        Ok(v @ serde_json::Value::Object(_)) => name(&v).into_iter().collect(),
        _ => out
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.to_lowercase().contains("no authenticated"))
            .map(String::from)
            .collect(),
    };
    names.dedup();
    names
}

/// The providers signed in to in OpenCode's app-owned home, as (id, name) (empty when none, or when it can't be asked).
pub fn signed_in(path: &str, h: &Home) -> Vec<(String, String)> {
    match run_quiet(
        Path::new(path),
        &["auth", "list", "--format", "json", "--standalone"],
        &h.env,
        &h.cwd,
        Duration::from_secs(30),
    ) {
        Some((0, out)) => crate::opencode_api::credentials_of(&out)
            .into_iter()
            .filter(|(_, _, creds)| !creds.is_empty())
            .map(|(id, name, _)| (id, name))
            .collect(),
        _ => vec![],
    }
}

/// The providers signed in to (names only).
pub fn providers(path: &str, h: &Home) -> Vec<String> {
    match run_quiet(
        Path::new(path),
        &["auth", "list", "--format", "json", "--standalone"],
        &h.env,
        &h.cwd,
        Duration::from_secs(30),
    ) {
        Some((0, out)) => parse_providers(&out),
        _ => vec![],
    }
}

/// The detection's dependencies with OpenCode's model list asked in the app-owned home, so a signed-in provider's models
/// are offered beside the free ones.
pub fn real_deps(options: engineer_core::config::ConfigOptions) -> RealDeps {
    RealDeps {
        options,
        opencode_env: Some(Box::new(|| {
            match home(None) {
                Ok(h) => (h.env, h.cwd),
                // (A folder that isn't private: nothing is asked of OpenCode there.)
                Err(_) => (BTreeMap::new(), std::env::temp_dir()),
            }
        })),
    }
}

/// `args` run on this terminal with OpenCode's own home (the console's `opencode login`): whether it ended well.
pub fn run_inline(path: &str, h: &Home, args: &[&str]) -> bool {
    std::process::Command::new(path)
        .args(args)
        .arg("--standalone")
        .env_clear()
        .envs(&h.env)
        .current_dir(&h.home)
        .status()
        .is_ok_and(|s| s.success())
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The text of the script a terminal runs: the same variables as `run_inline`, nothing else (no secret).
pub fn script_text(path: &str, h: &Home, args: &[&str]) -> String {
    let mut s = String::from("#!/bin/sh\ncd ");
    s.push_str(&sh_quote(&h.home.to_string_lossy()));
    s.push_str("\nenv -i");
    for (k, v) in &h.env {
        s.push_str(&format!(" {}={}", k, sh_quote(v)));
    }
    s.push(' ');
    s.push_str(&sh_quote(path));
    for a in args {
        s.push(' ');
        s.push_str(&sh_quote(a));
    }
    s.push_str(" --standalone\necho\necho 'Done. Press Enter to close this window.'\nread _\n");
    s
}

/// The terminal emulators tried, with the arguments that make each run a program.
const TERMINALS: [(&str, &[&str]); 9] = [
    ("konsole", &["-e"]),
    ("gnome-terminal", &["--"]),
    ("xfce4-terminal", &["-x"]),
    ("kitty", &[]),
    ("alacritty", &["-e"]),
    ("foot", &[]),
    ("wezterm", &["start", "--"]),
    ("xterm", &["-e"]),
    ("x-terminal-emulator", &["-e"]),
];

/// The command line (terminal, its arguments, then the script) for the first terminal found on `path`; `preferred` (the
/// `TERMINAL` variable) is tried first.
pub fn terminal_command(path: &str, preferred: Option<&str>, script: &Path) -> Option<Vec<String>> {
    let script = script.to_string_lossy().into_owned();
    let mut tries: Vec<(String, Vec<String>)> = vec![];
    if let Some(p) = preferred.filter(|p| !p.trim().is_empty()) {
        tries.push((p.trim().to_string(), vec!["-e".into()]));
    }
    tries.extend(
        TERMINALS
            .iter()
            .map(|(t, a)| (t.to_string(), a.iter().map(|x| x.to_string()).collect())),
    );
    tries.into_iter().find_map(|(t, args)| {
        let found = which(&t, path)?;
        let mut v = vec![found.to_string_lossy().into_owned()];
        v.extend(args);
        v.push(script.clone());
        Some(v)
    })
}

/// Opens a terminal running `opencode <args> --standalone` in the app-owned home. Returns the terminal's name.
pub fn open_terminal(opencode: &str, h: &Home, args: &[&str]) -> Result<String, String> {
    #[cfg(windows)]
    {
        let line = format!("\"{opencode}\" {} --standalone", args.join(" "));
        let mut cmd = std::process::Command::new("cmd");
        cmd.args(["/C", "start", "AI Engineer: OpenCode", "cmd", "/K", &line])
            .envs(&h.env)
            .current_dir(&h.home);
        cmd.spawn()
            .map(|_| "a console window".to_string())
            .map_err(|e| format!("Couldn't open a console window: {e}"))
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = h.home.join("sign-in.sh");
        std::fs::write(&script, script_text(opencode, h, args))
            .map_err(|e| format!("Couldn't prepare the sign-in: {e}"))?;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
        let path = std::env::var("PATH").unwrap_or_default();
        let preferred = std::env::var("TERMINAL").ok();
        let Some(cmd) = terminal_command(&path, preferred.as_deref(), &script) else {
            return Err(
                "No terminal program was found. In a terminal, run `ai-engineer opencode login`."
                    .into(),
            );
        };
        std::process::Command::new(&cmd[0])
            .args(&cmd[1..])
            .stdin(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("Couldn't open {}: {e}", cmd[0]))?;
        Ok(Path::new(&cmd[0])
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default())
    }
}

/// Whether some terminal could be opened from the window (shown as a hint beside the sign-in button).
pub fn has_terminal() -> bool {
    if cfg!(windows) {
        return true;
    }
    let path = std::env::var("PATH").unwrap_or_default();
    terminal_command(
        &path,
        std::env::var("TERMINAL").ok().as_deref(),
        Path::new("x"),
    )
    .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_provider_list_is_read_from_json_or_text_and_none_means_none() {
        assert_eq!(
            parse_providers(r#"[{"name":"OpenRouter","id":"x"},{"id":"anthropic"}]"#),
            ["OpenRouter", "anthropic"]
        );
        assert!(parse_providers("[]").is_empty());
        assert!(parse_providers("No authenticated integrations").is_empty());
        assert_eq!(
            parse_providers("OpenCode Go\nOpenRouter\n"),
            ["OpenCode Go", "OpenRouter"]
        );
    }

    #[test]
    fn the_sign_in_script_runs_opencode_in_its_own_home_with_nothing_else() {
        let h = Home {
            env: [
                ("HOME".to_string(), "/d/it's/home".to_string()),
                ("OPENCODE_DB".to_string(), "/d/o.db".to_string()),
            ]
            .into(),
            cwd: "/tmp".into(),
            home: "/d/it's/home".into(),
        };
        let s = script_text("/usr/bin/opencode", &h, &["auth", "login"]);
        assert!(s.contains("env -i HOME='/d/it'\\''s/home' OPENCODE_DB='/d/o.db' '/usr/bin/opencode' 'auth' 'login' --standalone"), "{s}");
        assert!(s.starts_with("#!/bin/sh\ncd '/d/it'\\''s/home'\n"), "{s}");
    }

    #[cfg(unix)]
    #[test]
    fn a_terminal_is_found_on_the_path_the_preferred_one_first() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("aie-term-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for t in ["xterm", "konsole", "mine"] {
            std::fs::write(dir.join(t), "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(dir.join(t), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = dir.to_string_lossy().into_owned();
        let script = Path::new("/h/sign-in.sh");
        let c = terminal_command(&path, None, script).unwrap();
        assert!(
            c[0].ends_with("/konsole") && c[1] == "-e" && c[2] == "/h/sign-in.sh",
            "{c:?}"
        );
        let c = terminal_command(&path, Some("mine"), script).unwrap();
        assert!(c[0].ends_with("/mine") && c[1] == "-e", "{c:?}");
        assert!(terminal_command("/nonexistent-dir", None, script).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
