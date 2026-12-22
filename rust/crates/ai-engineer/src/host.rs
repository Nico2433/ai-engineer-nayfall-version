//! The terminal and network side of console setup (what `engineer_core::setup::Host` needs).
use engineer_core::config::{ANTHROPIC_ENDPOINT, CliKind, LocalApi};
use engineer_core::detect::models_url;
use engineer_core::setup::{Host, KeyCheck, ModelsError, factorio_config_path_default};
use serde_json::Value;
use std::io::IsTerminal;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

pub struct ConsoleHost {
    /// Where OpenCode's app-owned home and login live (default: `cli/` in the app's data folder; tests name another).
    pub opencode_root: Option<PathBuf>,
    eof: u32,
    agent: ureq::Agent,
}

impl Default for ConsoleHost {
    fn default() -> Self {
        ConsoleHost::new()
    }
}

impl ConsoleHost {
    pub fn new() -> ConsoleHost {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            // A key is sent only to the address it was typed for: no redirect is followed (a 3xx is just an answer).
            .max_redirects(0)
            .build()
            .into();
        ConsoleHost {
            opencode_root: None,
            eof: 0,
            agent,
        }
    }

    fn get(&self, url: &str, headers: &[(&str, String)]) -> Result<(u16, Option<Value>), String> {
        let mut req = self.agent.get(url);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let mut resp = req.call().map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        Ok((status, resp.body_mut().read_json::<Value>().ok()))
    }

    /// The models an OpenAI-compatible API lists at `<url>/models` (the address includes /v1), asked with `api_key`.
    /// Unlike the console setup's lenient listing, a refused key or an error answer says so (for the window).
    pub fn list_openai_models(
        &self,
        url: &str,
        api_key: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let list = self
            .models_at(&format!("{url}/models"), &bearer(api_key))
            .map_err(|e| e.to_string())?;
        if list.is_empty() {
            Err(ListError::NoList(true).to_string())
        } else {
            Ok(list)
        }
    }

    pub fn list_local_models(
        &self,
        api: LocalApi,
        url: &str,
        api_key: Option<&str>,
    ) -> Result<Vec<String>, String> {
        if api == LocalApi::Messages
            && let Some(list) = self.ollama_models(url, api_key)
        {
            return Ok(list);
        }
        self.models_at(&models_url(url), &bearer(api_key))
            .map_err(|e| e.to_string())
    }

    /// Ollama's own listing, when the server has it.
    fn ollama_models(&self, url: &str, api_key: Option<&str>) -> Option<Vec<String>> {
        match self.get(&format!("{url}/api/tags"), &key_headers(api_key)) {
            Ok((200..=299, Some(body))) if body["models"].is_array() => {
                Some(ids(&Some(body), "models", "name"))
            }
            _ => None,
        }
    }

    /// The one listing of an OpenAI-style `.../models`: what each caller makes of a failure is its own.
    fn models_at(&self, url: &str, headers: &[(&str, String)]) -> Result<Vec<String>, ListError> {
        let (status, body) = self.get(url, headers).map_err(|_| ListError::Unreachable)?;
        match status {
            200..=299 => {}
            401 | 403 => return Err(ListError::Key),
            300..=399 => return Err(ListError::Redirected),
            s => return Err(ListError::Status(s)),
        }
        let list = ids(&body, "data", "id");
        if !list.is_empty()
            || body
                .as_ref()
                .is_some_and(|v| v["data"].as_array().is_some_and(Vec::is_empty))
        {
            Ok(list)
        } else {
            Err(ListError::NoList(body.is_some()))
        }
    }
}

/// Why a model listing failed.
enum ListError {
    Unreachable,
    Key,
    Redirected,
    Status(u16),
    /// The answer has no list (whether it was JSON at all).
    NoList(bool),
}

impl std::fmt::Display for ListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ListError::Unreachable => f.write_str("The server didn't answer."),
            ListError::Key => f.write_str("The server didn't accept the key (or asks for one)."),
            ListError::Redirected => f.write_str("The server redirected the request; that isn't followed (a key goes only to the address it was typed for)."),
            ListError::Status(s) => write!(f, "The server answered {s}."),
            ListError::NoList(_) => f.write_str("The server's answer has no model list."),
        }
    }
}

fn bearer(api_key: Option<&str>) -> Vec<(&'static str, String)> {
    api_key
        .map(|k| vec![("authorization", format!("Bearer {k}"))])
        .unwrap_or_default()
}

fn key_headers(api_key: Option<&str>) -> Vec<(&'static str, String)> {
    match api_key {
        Some(k) => vec![
            ("authorization", format!("Bearer {k}")),
            ("x-api-key", k.to_string()),
        ],
        None => vec![],
    }
}

fn ids(v: &Option<Value>, list: &str, field: &str) -> Vec<String> {
    v.as_ref()
        .and_then(|v| v.get(list))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get(field).and_then(Value::as_str).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

impl ConsoleHost {
    #[cfg(all(test, unix))]
    fn opencode_signed_in_check(&self, path: &str) -> bool {
        let Ok((env, cwd, _)) = self.opencode_isolated() else {
            return false;
        };
        engineer_core::cli::resolve::opencode_logged_in(std::path::Path::new(path), &env, &cwd)
    }

    /// OpenCode's app-owned home and the variables and folder to run it with: never the owner's own login or settings.
    /// The folders that hold its login must be private to this user (made so, and checked): else an error, and OpenCode
    /// isn't run.
    #[allow(clippy::type_complexity)]
    fn opencode_isolated(
        &self,
    ) -> Result<(std::collections::BTreeMap<String, String>, PathBuf, PathBuf), String> {
        let h = crate::opencode::home(self.opencode_root.as_deref())?;
        Ok((h.env, h.cwd, h.home))
    }
}

/// How a secret is read: on a terminal only without echo (if that can't be done nothing is read: never a plain line);
/// piped input (scripts) as a line.
pub fn secret_input(
    is_terminal: bool,
    hidden: impl FnOnce() -> std::io::Result<String>,
    line: impl FnOnce() -> String,
) -> Result<String, String> {
    if is_terminal {
        hidden()
            .map_err(|e| format!("Couldn't read it without showing it ({e}); nothing was entered."))
    } else {
        Ok(line())
    }
}

impl Host for ConsoleHost {
    fn detect_local_api(&self, url: &str, api_key: Option<&str>) -> Result<LocalApi, String> {
        let base = url.strip_suffix("/v1").unwrap_or(url);
        let probe = |path: &str| {
            let mut req = self
                .agent
                .post(&format!("{base}{path}"))
                .config()
                .timeout_global(Some(Duration::from_secs(4)))
                .build()
                .header("content-type", "application/json");
            for (name, value) in key_headers(api_key) {
                req = req.header(name, value);
            }
            // Malformed JSON cannot describe a generation or select a model, even a gateway default.
            let status = req
                .send("{")
                .map_err(|_| "The server didn't answer.")?
                .status()
                .as_u16();
            match status {
                400 | 422 => Ok(true),
                404 | 405 | 501 => Ok(false),
                401 | 403 => Err("The server didn't accept the key (or asks for one)."),
                300..=399 => Err("The server redirected the request; that isn't followed."),
                _ => Err("The server didn't identify its API."),
            }
        };
        let detected = (|| {
            if probe("/v1/messages?beta=true")? {
                return Ok(LocalApi::Messages);
            }
            if probe("/v1/chat/completions")? {
                return Ok(LocalApi::ChatCompletions);
            }
            Err("The server didn't identify its API.")
        })();
        detected.map_err(|e| format!("{e} Select the Server API manually to continue."))
    }

    fn read_line(&mut self, question: &str) -> String {
        print!("{question}");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(0) | Err(_) => {
                // End of input answers every question with Enter; a question that loops forever on that gives up.
                self.eof += 1;
                if self.eof > 2000 {
                    eprintln!("\nNo more input; stopping.");
                    std::process::exit(1);
                }
                println!();
                String::new()
            }
            Ok(_) => line.trim_end_matches(['\r', '\n']).to_string(),
        }
    }

    fn read_secret(&mut self, question: &str) -> String {
        let tty = std::io::stdin().is_terminal();
        match secret_input(
            tty,
            || rpassword::prompt_password(question),
            || self.read_line(question),
        ) {
            Ok(s) => s,
            Err(e) => {
                // Never fall back to echoing what the owner types.
                eprintln!("\n{e}");
                std::process::exit(1);
            }
        }
    }

    fn say(&mut self, line: &str) {
        println!("{line}");
    }

    fn which(&self, command: &str) -> Option<String> {
        let path = std::env::var_os("PATH")?;
        let exts: Vec<String> = if cfg!(windows) {
            std::env::var("PATHEXT")
                .unwrap_or(".EXE;.CMD;.BAT".into())
                .split(';')
                .map(String::from)
                .collect()
        } else {
            vec![String::new()]
        };
        for dir in std::env::split_paths(&path) {
            for ext in &exts {
                let candidate = dir.join(format!("{command}{ext}"));
                if candidate.is_file() {
                    return Some(candidate.display().to_string());
                }
            }
        }
        None
    }

    fn factorio_config_path(&self) -> Option<PathBuf> {
        factorio_config_path_default()
    }

    fn factorio_running(&self) -> bool {
        let out = if cfg!(windows) {
            engineer_core::cli::proc::background("tasklist")
                .args(["/FI", "IMAGENAME eq factorio.exe", "/NH"])
                .output()
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .to_lowercase()
                        .contains("factorio.exe")
                })
        } else {
            std::process::Command::new("pgrep")
                .args(["-x", "factorio"])
                .output()
                .map(|o| o.status.success())
        };
        out.unwrap_or(false)
    }

    fn check_anthropic_key(&self, key: &str) -> Result<(), KeyCheck> {
        let headers = [
            ("x-api-key", key.to_string()),
            ("anthropic-version", "2023-06-01".to_string()),
        ];
        match self.get(&format!("{ANTHROPIC_ENDPOINT}/v1/models?limit=1"), &headers) {
            Ok((200..=299, _)) => Ok(()),
            Ok((401, _)) => Err(KeyCheck::Rejected),
            Ok((status, _)) => Err(KeyCheck::Other(format!("HTTP {status}"))),
            Err(e) => Err(KeyCheck::Other(e)),
        }
    }

    fn local_models(&self, url: &str, api_key: Option<&str>) -> Result<Vec<String>, ModelsError> {
        if let Some(list) = self.ollama_models(url, api_key) {
            return Ok(list);
        }
        let url = engineer_core::detect::models_url(url);
        match self.models_at(&url, &key_headers(api_key)) {
            Ok(list) => Ok(list),
            Err(ListError::Key) => Err(ModelsError::KeyNeeded),
            // (A server that answers without a list is there: the name is typed.)
            Err(ListError::Status(_) | ListError::NoList(true)) => Ok(vec![]),
            Err(e) => Err(ModelsError::Other(e.to_string())),
        }
    }

    fn openai_models(&self, url: &str, api_key: Option<&str>) -> Result<Vec<String>, String> {
        self.models_at(&format!("{url}/models"), &bearer(api_key))
            .map_err(|e| e.to_string())
    }

    /// `opencode models --standalone` in the app-owned home: its free models and the signed-in provider's.
    fn opencode_models(&self, path: &str) -> Vec<String> {
        let (env, cwd, _) = match self.opencode_isolated() {
            Ok(x) => x,
            Err(e) => {
                eprintln!("{e}");
                return vec![];
            }
        };
        let ran = engineer_core::cli::resolve::run_quiet(
            std::path::Path::new(path),
            &["models", "--standalone"],
            &env,
            &cwd,
            Duration::from_secs(60),
        );
        match ran {
            Some((0, text)) => engineer_core::opencode_model::parse_models(&text),
            _ => vec![],
        }
    }

    /// OpenCode's optional sign-in to a provider for this app: `opencode auth login` run interactively with its own home
    /// and database (never the owner's), so what it keeps is only the provider signed in to here. Whether it worked.
    fn opencode_signed_in(&self, path: &str) -> bool {
        let (env, cwd, home) = match self.opencode_isolated() {
            Ok(x) => x,
            Err(e) => {
                eprintln!("{e}");
                return false;
            }
        };
        let ran = std::process::Command::new(path)
            .args(["auth", "login", "--standalone"])
            .env_clear()
            .envs(&env)
            .current_dir(&home)
            .status();
        ran.is_ok_and(|s| s.success())
            && engineer_core::cli::resolve::opencode_logged_in(
                std::path::Path::new(path),
                &env,
                &cwd,
            )
    }

    fn cli_found(&self, kind: CliKind, path: &str) -> Vec<String> {
        vec![format!(
            "Found {} at {path} (its version and policy checks run when the runner starts).",
            kind.label()
        )]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_on_a_terminal_is_never_read_as_a_visible_line() {
        let line = || -> String { panic!("a terminal's secret was read as a plain line") };
        // The hidden prompt works: its value.
        assert_eq!(
            secret_input(true, || Ok("s3cret".into()), line),
            Ok("s3cret".to_string())
        );
        // It fails: an error, nothing read, and the plain-line reader is never called.
        let e = secret_input(true, || Err(std::io::Error::other("no tty")), line).unwrap_err();
        assert!(e.contains("nothing was entered"), "{e}");
        // Piped input is a line (scripts); the hidden prompt isn't touched.
        let hidden = || -> std::io::Result<String> { panic!("no terminal to prompt on") };
        assert_eq!(
            secret_input(false, hidden, || "from-a-pipe".into()),
            Ok("from-a-pipe".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn opencode_lists_models_and_signs_in_with_its_own_home_never_the_owners() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("aie-oc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("opencode");
        let seen = dir.join("seen");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"$1 $2 HOME=$HOME DB=$OPENCODE_DB OWNER=$AIE_OWNERS_SECRET\" >> {}\ncase \"$1 $2\" in\n  \"models --standalone\") printf 'opencode/free\\nnoise line\\nlocal/x\\n';;\n  \"auth login\") touch {}/signed;;\n  \"auth list\") [ -f {}/signed ] && echo '[{{\"name\":\"x\",\"connections\":[{{\"id\":\"c\"}}]}}]' || echo '[]';;\nesac\n",
                seen.display(), dir.display(), dir.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut host = ConsoleHost::new();
        host.opencode_root = Some(dir.join("cli"));
        let path = script.to_string_lossy().into_owned();
        assert_eq!(host.opencode_models(&path), ["opencode/free", "local/x"]);
        assert!(!host.opencode_signed_in_check(&path));
        assert!(host.opencode_signed_in(&path));
        let log = std::fs::read_to_string(&seen).unwrap();
        let home = dir.join("cli/login/opencode/home");
        assert!(
            log.lines()
                .all(|l| l.contains(&format!("HOME={}", home.display()))
                    && l.contains(&format!(
                        "DB={}",
                        dir.join("cli/login/opencode/opencode.db").display()
                    ))),
            "{log}"
        );
        assert!(log.contains("auth login"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    use engineer_core::setup::Host;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn setups_requests_follow_no_redirect_the_second_origin_gets_nothing() {
        let hits = Arc::new(AtomicUsize::new(0));
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        let target_url = format!("http://127.0.0.1:{}", target.local_addr().unwrap().port());
        let h = hits.clone();
        std::thread::spawn(move || {
            for _s in target.incoming().flatten() {
                h.fetch_add(1, Ordering::SeqCst);
            }
        });
        let first = TcpListener::bind("127.0.0.1:0").unwrap();
        let first_url = format!("http://127.0.0.1:{}", first.local_addr().unwrap().port());
        let loc = target_url.clone();
        std::thread::spawn(move || {
            for mut s in first.incoming().flatten() {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let _ = s.write_all(format!("HTTP/1.1 307 Temporary Redirect\r\nlocation: {loc}/api/tags\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").as_bytes());
            }
        });
        let host = ConsoleHost::new();
        assert!(host.local_models(&first_url, Some("TEST-key")).is_err());
        assert!(host.openai_models(&first_url, Some("TEST-key")).is_err());
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(hits.load(Ordering::SeqCst), 0, "a redirect was followed");
    }
}
