//! The terminal and network side of console setup (what `engineer_core::setup::Host` needs).
use engineer_core::config::{ANTHROPIC_ENDPOINT, CliKind};
use engineer_core::setup::{Host, KeyCheck, ModelsError, factorio_config_path_default};
use serde_json::Value;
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
