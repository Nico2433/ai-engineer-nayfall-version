//! OpenCode inside the app: its own home and database (`login/opencode` under the app's data folder: never the owner's own
//! OpenCode login, database or settings), the providers signed in to there, and the sign-in itself, which is interactive:
//! the console runs it on its own terminal, the window opens a terminal emulator for it. Nothing here prints or keeps a
//! secret; the sign-in is typed into OpenCode itself.
use engineer_core::cli::resolve::{run_stdout, which};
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
/// Everything OpenCode is run for here (the model list, `auth`, the private server) runs with the same restrictions as the
/// engineer's own runs: no project config, no Claude config discovery, no self-update, and an absolute app-private folder as
/// its working directory (never a shared temp folder, where another process could have put a config for it to find).
pub fn home(root: Option<&Path>) -> Result<Home, String> {
    let root = root
        .map(Path::to_path_buf)
        .unwrap_or_else(engineer_core::cli::driver::cli_root);
    let (env, home) = engineer_core::cli::driver::opencode_isolated(&root)?;
    Ok(Home {
        env,
        cwd: home.clone(),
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

/// The names in `opencode auth list --format json`. Anything that isn't that JSON is no list at all (fail closed): a
/// message or an error is never read as a provider's name.
pub fn parse_providers(out: &str) -> Vec<String> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(out.trim())
    else {
        return vec![];
    };
    let mut names: Vec<String> = items
        .iter()
        .filter(|i| i["connections"].as_array().is_none_or(|c| !c.is_empty()))
        .filter_map(|i| {
            ["name", "id"]
                .iter()
                .find_map(|k| i.get(k).and_then(|x| x.as_str()))
                .map(String::from)
        })
        .collect();
    names.dedup();
    names
}

/// The providers signed in to in OpenCode's app-owned home, as (id, name) (empty when none, or when it can't be asked).
pub fn signed_in(path: &str, h: &Home) -> Vec<(String, String)> {
    match run_stdout(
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
    match run_stdout(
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

/// What OpenCode is run with for the model list: its app-owned home, or None when that couldn't be made private (then
/// OpenCode isn't run at all, rather than run in a shared or unchecked place).
pub fn detection_env(root: Option<&Path>) -> Option<(BTreeMap<String, String>, PathBuf)> {
    home(root).ok().map(|h| (h.env, h.cwd))
}

/// The detection's dependencies with OpenCode's model list asked in the app-owned home, so a signed-in provider's models
/// are offered beside the free ones.
pub fn real_deps(options: engineer_core::config::ConfigOptions) -> RealDeps {
    let root = root_of(&options);
    RealDeps {
        options,
        opencode_env: Some(Box::new(move || detection_env(root.as_deref()))),
    }
}

/// OpenCode's folder root under the settings' data folder when one is named (tests), else the app's own.
pub fn root_of(options: &engineer_core::config::ConfigOptions) -> Option<PathBuf> {
    options.data_dir.as_ref().map(|d| d.join("cli"))
}

/// A file that changes whenever the sign-in does (any program of the app writes it): the model lists of a running app look again
/// when they see it change, so a sign-in made in the console or the window shows in the game's list at once.
pub fn signin_marker(root: Option<&Path>) -> PathBuf {
    let root = root
        .map(Path::to_path_buf)
        .unwrap_or_else(engineer_core::cli::driver::cli_root);
    engineer_core::cli::driver::opencode_login(&root)
        .1
        .with_file_name("signin-changed")
}

/// Records that the sign-in changed: a fresh random value, written to a new file beside the marker and renamed over it (a reader
/// never sees half of one, and two changes in one clock tick never look alike). Err: why it couldn't be written (the lists then
/// only look again when their time is up).
pub fn touch_signin(root: Option<&Path>) -> Result<(), String> {
    let marker = signin_marker(root);
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let temp = marker.with_file_name(format!("signin-changed.{nonce}.tmp"));
    std::fs::write(&temp, &nonce)
        .and_then(|()| std::fs::rename(&temp, &marker))
        .map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            format!("The sign-in change couldn't be recorded ({e}); a running app looks again within ten minutes.")
        })
}

/// What `touch_signin` last wrote, as a number (0: never written, or unreadable).
pub fn signin_stamp(root: Option<&Path>) -> u64 {
    use std::hash::{Hash, Hasher};
    match std::fs::read_to_string(signin_marker(root)) {
        Ok(t) if !t.trim().is_empty() => {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            t.trim().hash(&mut h);
            h.finish() | 1
        }
        _ => 0,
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
    s.push_str(" || exit 1\nenv -i");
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
        use std::os::windows::process::CommandExt;
        // The resolved program itself in a console of its own (CREATE_NEW_CONSOLE): no shell in between, and exactly the
        // isolated environment.
        let mut cmd = std::process::Command::new(opencode);
        cmd.args(args)
            .arg("--standalone")
            .env_clear()
            .envs(&h.env)
            .current_dir(&h.home)
            .creation_flags(0x0000_0010);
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
    fn the_signin_marker_is_replaced_atomically_with_a_fresh_value_each_time_and_a_failure_is_reported()
     {
        let dir = std::env::temp_dir().join(format!("aie-marker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("cli");
        let login = engineer_core::cli::driver::opencode_login(&root).1;
        std::fs::create_dir_all(login.parent().unwrap()).unwrap();
        assert_eq!(signin_stamp(Some(&root)), 0, "never written");
        touch_signin(Some(&root)).unwrap();
        let a = signin_stamp(Some(&root));
        touch_signin(Some(&root)).unwrap();
        let b = signin_stamp(Some(&root));
        assert!(
            a != 0 && b != 0 && a != b,
            "two changes in one instant still differ"
        );
        let leftovers: Vec<_> = std::fs::read_dir(login.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "no temp file stays behind");
        // An unreadable marker is 0, never a panic; a folder that can't be written is an error to say.
        std::fs::write(signin_marker(Some(&root)), "").unwrap();
        assert_eq!(signin_stamp(Some(&root)), 0);
        let blocked = dir.join("blocked");
        std::fs::create_dir_all(&blocked).unwrap();
        std::fs::write(blocked.join("login"), "a file where the folder should be").unwrap();
        let e = touch_signin(Some(&blocked)).unwrap_err();
        assert!(e.contains("couldn't be recorded"), "{e}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_provider_list_is_json_only_and_anything_else_is_no_list() {
        assert_eq!(
            parse_providers(
                r#"[{"name":"OpenRouter","id":"x","connections":[{"id":"c"}]},{"id":"anthropic"}]"#
            ),
            ["OpenRouter", "anthropic"]
        );
        // (A provider with no saved credential isn't signed in to.)
        assert!(parse_providers(r#"[{"name":"A","connections":[]}]"#).is_empty());
        assert!(parse_providers("[]").is_empty());
        // Text, an error message or a half answer: never a provider's name.
        for not_json in [
            "No authenticated integrations",
            "OpenCode Go\nOpenRouter\n",
            "Error: boom",
            "[{\"name\":",
            "{\"name\":\"x\"}",
        ] {
            assert!(parse_providers(not_json).is_empty(), "{not_json}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_stdout_is_read_for_the_provider_list_what_is_printed_on_stderr_is_never_data() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("aie-ocerr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("opencode");
        std::fs::write(
            &script,
            "#!/bin/sh\necho '[]'\necho '[{\"name\":\"FromStderr\",\"connections\":[{\"id\":\"c\"}]}]' >&2\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let h = Home {
            env: [(
                "PATH".to_string(),
                std::env::var("PATH").unwrap_or_default(),
            )]
            .into(),
            cwd: dir.clone(),
            home: dir.clone(),
        };
        let p = script.to_string_lossy().into_owned();
        assert!(providers(&p, &h).is_empty());
        assert!(signed_in(&p, &h).is_empty());
        assert!(!engineer_core::cli::resolve::opencode_logged_in(
            &script, &h.env, &h.cwd
        ));
        // The mirror: data on stdout, noise on stderr.
        std::fs::write(
            &script,
            "#!/bin/sh\necho '[{\"id\":\"openrouter\",\"name\":\"OpenRouter\",\"connections\":[{\"id\":\"c\"}]}]'\necho 'No authenticated integrations' >&2\n",
        )
        .unwrap();
        assert_eq!(providers(&p, &h), ["OpenRouter"]);
        assert_eq!(
            signed_in(&p, &h),
            [("openrouter".to_string(), "OpenRouter".to_string())]
        );
        assert!(engineer_core::cli::resolve::opencode_logged_in(
            &script, &h.env, &h.cwd
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn opencode_runs_in_an_absolute_private_folder_with_the_cli_drivers_restrictions() {
        let dir = std::env::temp_dir().join(format!("aie-ochome-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let h = home(Some(&dir)).unwrap();
        assert!(h.cwd.is_absolute() && h.cwd == h.home, "{:?}", h.cwd);
        assert_ne!(h.cwd, std::env::temp_dir());
        for (k, v) in [
            ("OPENCODE_DISABLE_PROJECT_CONFIG", "1"),
            ("OPENCODE_DISABLE_CLAUDE_CODE", "1"),
            ("OPENCODE_DISABLE_AUTOUPDATE", "1"),
        ] {
            assert_eq!(h.env.get(k).map(String::as_str), Some(v), "{k}");
        }
        assert_eq!(
            h.env.get("HOME").map(String::as_str),
            Some(h.home.to_string_lossy().as_ref())
        );
        assert!(h.env["OPENCODE_DB"].starts_with(&*h.home.parent().unwrap().to_string_lossy()));
        assert!(Path::new(&h.env["OPENCODE_CONFIG_DIR"]).starts_with(&h.home));
        assert!(detection_env(Some(&dir)).is_some());
        // A folder that can't be made private: no environment at all, so the detection doesn't run OpenCode there.
        let file = dir.join("a-file");
        std::fs::write(&file, "x").unwrap();
        assert!(home(Some(&file)).is_err());
        assert!(detection_env(Some(&file)).is_none());
        let _ = std::fs::remove_dir_all(dir);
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
        assert!(
            s.starts_with("#!/bin/sh\ncd '/d/it'\\''s/home' || exit 1\nenv -i"),
            "{s}"
        );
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
