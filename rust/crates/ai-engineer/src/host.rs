//! The terminal and network side of console setup (what `engineer_core::setup::Host` needs).
use engineer_core::config::{ANTHROPIC_ENDPOINT, CliKind};
use engineer_core::setup::{Host, KeyCheck, ModelsError, factorio_config_path_default};
use serde_json::Value;
use std::io::IsTerminal;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

pub struct ConsoleHost {
    eof: u32,
    agent: ureq::Agent,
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
        ConsoleHost { eof: 0, agent }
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

impl Host for ConsoleHost {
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
        // On a terminal the key is read without echo; piped input (scripts) is read as a line.
        if std::io::stdin().is_terminal()
            && let Ok(secret) = rpassword::prompt_password(question)
        {
            return secret;
        }
        self.read_line(question)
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
            std::process::Command::new("tasklist")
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
        let headers = key_headers(api_key);
        let (status, body) = self
            .get(&format!("{url}/api/tags"), &headers)
            .map_err(ModelsError::Other)?;
        if (200..300).contains(&status) {
            return Ok(ids(&body, "models", "name"));
        }
        let (status, body) = self
            .get(&format!("{url}/v1/models"), &headers)
            .map_err(ModelsError::Other)?;
        if status == 401 {
            return Err(ModelsError::KeyNeeded);
        }
        if body.is_none() {
            return Err(ModelsError::Other("the answer isn't JSON".into()));
        }
        Ok(ids(&body, "data", "id"))
    }

    fn openai_models(&self, url: &str, api_key: Option<&str>) -> Result<Vec<String>, String> {
        let headers: Vec<(&str, String)> = api_key
            .map(|k| vec![("authorization", format!("Bearer {k}"))])
            .unwrap_or_default();
        let (_, body) = self.get(&format!("{url}/models"), &headers)?;
        body.map(|b| ids(&Some(b), "data", "id"))
            .ok_or_else(|| "the answer isn't JSON".into())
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
