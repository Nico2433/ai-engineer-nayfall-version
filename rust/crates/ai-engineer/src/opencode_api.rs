//! Signing in to a provider for OpenCode without a terminal and without a key on any command line: a private
//! `opencode serve` runs for the moment it is needed (in OpenCode's app-owned home, on 127.0.0.1, with the password it makes
//! up and prints), and its HTTP API (`integration.connect.key`, `credential.remove`) is called from here with the key in
//! the request body. `opencode api --data` and `auth login --answer` would put the key in the process list, so they are not
//! used. OAuth sign-ins, and any provider whose key needs more answers, stay on the terminal (`opencode auth login`).
//! The credential list of that API shows keys in clear: it is never asked for. Nothing here prints or logs a key.
use crate::opencode::Home;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// One provider OpenCode can sign in to.
#[derive(Clone, Debug, PartialEq)]
pub struct Integration {
    pub id: String,
    pub name: String,
    /// It takes just an API key (no other answers): can be connected from the window.
    pub key_ok: bool,
    pub connected: bool,
}

/// The providers offered first, in this order; the rest follow by name.
const FIRST: [&str; 6] = [
    "opencode",
    "opencode-go",
    "anthropic",
    "openai",
    "openrouter",
    "google",
];

/// The integrations in an `integration.list` answer: sorted (OpenCode's own first), with whether each takes a plain key.
pub fn parse_integrations(body: &Value) -> Vec<Integration> {
    let mut list: Vec<Integration> = body["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|i| {
                    let id = i["id"].as_str()?.to_string();
                    let key_ok = i["methods"].as_array().is_some_and(|ms| {
                        ms.iter().any(|m| {
                            m["type"] == "key" && m["form"].as_array().is_none_or(|f| f.is_empty())
                        })
                    });
                    Some(Integration {
                        name: i["name"].as_str().unwrap_or(&id).to_string(),
                        key_ok,
                        connected: i["connections"].as_array().is_some_and(|c| !c.is_empty()),
                        id,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    list.sort_by(|a, b| {
        let rank = |i: &Integration| FIRST.iter().position(|f| *f == i.id).unwrap_or(FIRST.len());
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

/// Standard base64 (padded), for the one header that needs it.
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |a, b| a << 8 | *b as u32) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `Basic opencode:<password>` as the private server wants it.
fn basic(password: &str) -> String {
    format!(
        "Basic {}",
        base64(format!("opencode:{password}").as_bytes())
    )
}

/// A private OpenCode server for the moment: stopped when dropped.
pub struct Server {
    child: Child,
    base: String,
    auth: String,
    agent: ureq::Agent,
}

impl Drop for Server {
    fn drop(&mut self) {
        engineer_core::cli::proc::kill_group(self.child.id(), true);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    /// Starts `opencode serve` in the app-owned home and waits until it answers.
    pub fn start(opencode: &str, h: &Home) -> Result<Server, String> {
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|l| l.local_addr())
            .map_err(|e| e.to_string())?
            .port();
        let mut cmd = Command::new(opencode);
        cmd.args([
            "serve",
            "--hostname",
            "127.0.0.1",
            "--port",
            &port.to_string(),
        ])
        .env_clear()
        .envs(&h.env)
        .current_dir(&h.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Couldn't start OpenCode: {e}"))?;
        let stdout = child.stdout.take().ok_or("OpenCode gave no output.")?;
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            let mut sent = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if !sent && let Some(p) = line.trim().strip_prefix("server password ") {
                    let _ = tx.send(p.trim().to_string());
                    sent = true;
                }
                // (Everything else is read and dropped, so the server never blocks on a full pipe.)
            }
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        let mut server = Server {
            child,
            base: format!("http://127.0.0.1:{port}"),
            auth: String::new(),
            agent,
        };
        let password = rx
            .recv_timeout(Duration::from_secs(20))
            .map_err(|_| "OpenCode didn't start in time.".to_string())?;
        server.auth = basic(&password);
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if server.request("GET", "/api/info", None).is_ok() {
                return Ok(server);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err("OpenCode's server didn't answer.".into())
    }

    /// One request: the JSON answer (Null when empty), or the server's own message for a refusal. Never the key.
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let url = format!("{}{path}", self.base);
        let mut resp = match (method, body) {
            ("GET", _) => self
                .agent
                .get(&url)
                .header("authorization", &self.auth)
                .call(),
            ("DELETE", _) => self
                .agent
                .delete(&url)
                .header("authorization", &self.auth)
                .call(),
            (_, b) => self
                .agent
                .post(&url)
                .header("authorization", &self.auth)
                .header("content-type", "application/json")
                .send(b.map(Value::to_string).unwrap_or_default()),
        }
        .map_err(|_| "OpenCode's server didn't answer.".to_string())?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if (200..300).contains(&status) {
            return Ok(value);
        }
        Err(value["message"]
            .as_str()
            .map(|m| m.chars().take(200).collect())
            .unwrap_or_else(|| format!("OpenCode answered {status}.")))
    }

    /// Waits (up to a minute) until OpenCode has loaded its catalog of providers (it does that after it starts).
    fn wait_catalog(&self, id: Option<&str>) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs(60);
        while Instant::now() < until {
            let ready = match id {
                Some(i) => self.request("GET", &format!("/api/integration/{i}"), None),
                None => self.request("GET", "/api/integration", None),
            };
            if let Ok(v) = ready
                && (id.is_some() && v["data"].is_object()
                    || id.is_none() && v["data"].as_array().is_some_and(|a| !a.is_empty()))
            {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        Err("OpenCode hasn't loaded its providers yet; try again in a moment.".into())
    }

    /// Every provider OpenCode offers.
    pub fn integrations(&self) -> Result<Vec<Integration>, String> {
        self.wait_catalog(None)?;
        Ok(parse_integrations(&self.request(
            "GET",
            "/api/integration",
            None,
        )?))
    }

    /// Signs in to `id` with an API key (the key goes in the request body only).
    pub fn connect_key(&self, id: &str, key: &str) -> Result<(), String> {
        if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err("That isn't a provider id.".into());
        }
        let key = key.trim();
        if key.is_empty() {
            return Err("No key was given; nothing changed.".into());
        }
        self.wait_catalog(Some(id))?;
        self.request(
            "POST",
            &format!("/api/integration/{id}/connect/key"),
            Some(&json!({"key": key, "label": "AI Engineer"})),
        )
        .map(|_| ())
    }

    /// Removes one saved credential (an id from `opencode auth list`, which never shows a key).
    pub fn remove_credential(&self, credential: &str) -> Result<(), String> {
        if !credential
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err("That isn't a credential id.".into());
        }
        self.request("DELETE", &format!("/api/credential/{credential}"), None)
            .map(|_| ())
    }
}

/// The credentials saved per provider, from `opencode auth list --format json` (ids and labels: no key): (provider id, name,
/// credential ids).
pub fn credentials_of(out: &str) -> Vec<(String, String, Vec<String>)> {
    serde_json::from_str::<Value>(out.trim())
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|i| {
            let id = i["id"].as_str()?.to_string();
            Some((
                id.clone(),
                i["name"].as_str().unwrap_or(&id).to_string(),
                i["connections"]
                    .as_array()
                    .map(|c| {
                        c.iter()
                            .filter_map(|x| x["id"].as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrations_are_sorted_with_opencodes_own_first_and_plain_key_ones_marked() {
        let body = json!({"data": [
            {"id": "zenmux", "name": "ZenMux", "methods": [{"type": "key"}], "connections": []},
            {"id": "openrouter", "name": "OpenRouter", "methods": [{"type": "key"}, {"type": "env", "names": ["X"]}], "connections": [{"id": "c1"}]},
            {"id": "opencode", "name": "OpenCode", "methods": [{"type": "key", "label": "API key"}, {"id": "device", "type": "oauth", "label": "OpenCode account"}], "connections": []},
            {"id": "needsform", "name": "Cloud X", "methods": [{"type": "key", "form": [{"key": "account"}]}], "connections": []},
            {"id": "opencode-go", "name": "OpenCode Go", "methods": [{"type": "key"}], "connections": []},
            {"id": "oauthonly", "name": "Only OAuth", "methods": [{"id": "d", "type": "oauth", "label": "x"}], "connections": []}
        ]});
        let l = parse_integrations(&body);
        let ids: Vec<&str> = l.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "opencode",
                "opencode-go",
                "openrouter",
                "needsform",
                "oauthonly",
                "zenmux"
            ]
        );
        let by = |id: &str| l.iter().find(|i| i.id == id).unwrap();
        assert!(by("opencode").key_ok && by("openrouter").key_ok && by("zenmux").key_ok);
        assert!(!by("needsform").key_ok && !by("oauthonly").key_ok);
        assert!(by("openrouter").connected && !by("opencode").connected);
        assert!(parse_integrations(&json!({})).is_empty());
    }

    #[test]
    fn credential_ids_come_from_the_auth_list_which_has_no_key() {
        let out = r#"[{"id":"openrouter","name":"OpenRouter","connections":[{"type":"credential","id":"cred_1","label":"AI Engineer","method":"key"},{"type":"credential","id":"cred_2","label":"x","method":"key"}]},{"id":"anthropic","name":"Anthropic","connections":[]}]"#;
        let c = credentials_of(out);
        assert_eq!(
            c,
            vec![
                (
                    "openrouter".into(),
                    "OpenRouter".into(),
                    vec!["cred_1".into(), "cred_2".into()]
                ),
                ("anthropic".into(), "Anthropic".into(), vec![]),
            ]
        );
        assert!(credentials_of("not json").is_empty());
    }

    #[test]
    fn the_server_is_asked_in_basic_auth_with_its_own_password() {
        assert_eq!(basic("pw"), "Basic b3BlbmNvZGU6cHc=");
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"abc"), "YWJj");
    }

    #[cfg(unix)]
    #[test]
    fn a_key_is_sent_in_the_request_body_to_a_private_server_never_on_a_command_line() {
        use std::os::unix::fs::PermissionsExt;
        if Command::new("python3").arg("--version").output().is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("aie-ocapi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (argv, got) = (dir.join("argv"), dir.join("got"));
        std::fs::write(
            dir.join("server.py"),
            r#"
import base64, http.server, json, os, sys
out = os.getenv("FAKE_OUT")
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def send(self, code, body):
        b = json.dumps(body).encode()
        self.send_response(code); self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def authed(self):
        return self.headers.get("authorization") == "Basic " + base64.b64encode(b"opencode:testpw").decode()
    def do_GET(self):
        if not self.authed(): return self.send(401, {"message": "Authentication required"})
        if self.path == "/api/info": return self.send(200, {"version": "x"})
        if self.path == "/api/integration":
            return self.send(200, {"data": [{"id": "openrouter", "name": "OpenRouter", "methods": [{"type": "key"}], "connections": []}]})
        if self.path == "/api/integration/openrouter":
            return self.send(200, {"data": {"id": "openrouter"}})
        self.send(404, {"message": "no"})
    def do_POST(self):
        if not self.authed(): return self.send(401, {"message": "Authentication required"})
        n = int(self.headers.get("content-length", 0)); body = self.rfile.read(n).decode()
        open(out, "a").write("POST " + self.path + " " + body + "\n")
        self.send(200, {})
    def do_DELETE(self):
        if not self.authed(): return self.send(401, {"message": "Authentication required"})
        open(out, "a").write("DELETE " + self.path + "\n")
        self.send(200, {})
print("server listening", flush=True)
print("server password testpw", flush=True)
http.server.HTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
"#,
        )
        .unwrap();
        let script = dir.join("opencode");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"$@\" > {argv}\nexec python3 {py} \"$5\"\n",
                argv = argv.display(),
                py = dir.join("server.py").display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let h = Home {
            env: [
                (
                    "PATH".to_string(),
                    std::env::var("PATH").unwrap_or_default(),
                ),
                ("FAKE_OUT".to_string(), got.to_string_lossy().into_owned()),
            ]
            .into(),
            cwd: dir.clone(),
            home: dir.clone(),
        };
        let secret = "sk-TEST-never-on-a-command-line";
        {
            let server = Server::start(&script.to_string_lossy(), &h).expect("a server");
            let list = server.integrations().unwrap();
            assert_eq!(list.len(), 1);
            assert!(list[0].key_ok && list[0].id == "openrouter");
            assert!(server.connect_key("openrouter", "  ").is_err());
            assert!(server.connect_key("../etc", secret).is_err());
            server.connect_key("openrouter", secret).unwrap();
            server.remove_credential("cred_1").unwrap();
            assert!(server.remove_credential("../x").is_err());
        }
        let argv = std::fs::read_to_string(&argv).unwrap();
        assert!(
            argv.starts_with("serve --hostname 127.0.0.1 --port "),
            "{argv}"
        );
        assert!(
            !argv.contains(secret),
            "the key was on the command line: {argv}"
        );
        let got = std::fs::read_to_string(&got).unwrap();
        assert!(
            got.contains(&format!(
                "POST /api/integration/openrouter/connect/key {{\"key\":\"{secret}\""
            )),
            "{got}"
        );
        assert!(got.contains("DELETE /api/credential/cred_1"), "{got}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
