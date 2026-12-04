//! Signing in to a provider for OpenCode without a terminal and without a key on any command line: a private
//! `opencode serve` runs for the moment it is needed (in OpenCode's app-owned home, on 127.0.0.1, with the password it makes
//! up and prints), and its HTTP API (`integration.connect.key`, `credential.remove`) is called from here with the key in
//! the request body. `opencode api --data` and `auth login --answer` would put the key in the process list, so they are not
//! used. The server is started with the guarded launcher (process group + watchdog, a Job Object on Windows), takes the
//! port it binds itself and announces, and is the only peer ever talked to. OAuth sign-ins, and any provider whose key needs more answers, stay on the terminal (`opencode auth login`).
//! The credential list of that API shows keys in clear: it is never asked for. Nothing here prints or logs a key.
use crate::opencode::Home;
use engineer_core::cli::proc::{Group, SpawnOptions, spawn_group};
use serde_json::{Value, json};
use std::cell::RefCell;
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

/// The agent for the private server: loopback only, no proxy from the environment (a key must never be sent to one), no
/// redirects.
fn loopback_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .max_redirects(0)
        .proxy(None)
        .build()
        .into()
}

/// A private OpenCode server for the moment: stopped when dropped (its process tree goes with it, and with the app if the
/// app is killed: the same guarded launcher as the engineer's own CLI runs).
pub struct Server {
    // (Declared first: dropped first, the server ended before the runtime that drives its pipes.)
    group: RefCell<Group>,
    rt: tokio::runtime::Runtime,
    base: String,
    auth: String,
    agent: ureq::Agent,
}

/// The port in OpenCode's own announcement ("server listening on http://127.0.0.1:<port>"): only loopback is accepted.
fn announced_port(line: &str) -> Option<u16> {
    line.trim()
        .strip_prefix("server listening on http://127.0.0.1:")?
        .trim_end_matches('/')
        .parse()
        .ok()
}

impl Server {
    /// Starts `opencode serve` in the app-owned home and waits until it answers. The server picks its own port (0) and
    /// says which after it has bound it: the only address ever used, so no other process can be the one asked; and every
    /// request first checks the process is still the one that was started.
    pub fn start(opencode: &str, h: &Home) -> Result<Server, String> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let opts = SpawnOptions {
            cwd: h.cwd.clone(),
            env: h.env.clone(),
            ..Default::default()
        };
        let args: Vec<String> = ["serve", "--hostname", "127.0.0.1", "--port", "0"]
            .map(String::from)
            .into();
        let mut group = {
            let _in_rt = rt.enter();
            spawn_group(opencode, &args, &opts)
        }
        .map_err(|e| format!("Couldn't start OpenCode: {e}"))?;
        let stdout = group
            .child
            .stdout
            .take()
            .ok_or("OpenCode gave no output.")?;
        let (port, password) = rt.block_on(async {
            use tokio::io::{AsyncBufReadExt, BufReader};
            let mut lines = BufReader::new(stdout).lines();
            let (mut port, mut password) = (None, None);
            let until = tokio::time::Instant::now() + Duration::from_secs(20);
            while port.is_none() || password.is_none() {
                match tokio::time::timeout_at(until, lines.next_line()).await {
                    Ok(Ok(Some(line))) => {
                        if let Some(p) = announced_port(&line) {
                            port = Some(p);
                        } else if let Some(p) = line.trim().strip_prefix("server password ") {
                            password = Some(p.trim().to_string());
                        }
                    }
                    // The pipe closed: OpenCode ended before it was ready.
                    Ok(Ok(None)) | Ok(Err(_)) => return Err("OpenCode ended before it was ready."),
                    Err(_) => return Err("OpenCode didn't start in time."),
                }
            }
            // (The rest of what it prints is read and dropped, so it never blocks on a full pipe.)
            tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
            Ok((port.unwrap_or_default(), password.unwrap_or_default()))
        })?;
        let server = Server {
            group: RefCell::new(group),
            rt,
            base: format!("http://127.0.0.1:{port}"),
            auth: basic(&password),
            agent: loopback_agent(),
        };
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            match server.request("GET", "/api/info", None) {
                Ok(_) => return Ok(server),
                Err(e) if e == ENDED => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
        Err("OpenCode's server didn't answer.".into())
    }

    fn alive(&self) -> bool {
        matches!(self.group.borrow_mut().child.try_wait(), Ok(None))
    }

    /// One request: the JSON answer (Null when empty). A refusal is a fixed sentence by status: the server's own words are
    /// never passed on (they could echo what was sent). Never the key.
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        // The process that was started must still be there: nothing is ever sent to a replacement on that port.
        if !self.alive() {
            return Err(ENDED.into());
        }
        let _ = &self.rt;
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
        if (200..300).contains(&status) {
            return Ok(serde_json::from_str(&text).unwrap_or(Value::Null));
        }
        Err(refusal(status).into())
    }

    /// Waits (up to a minute) until OpenCode has loaded its catalog of providers (it does that after it starts).
    fn wait_catalog(&self, id: Option<&str>) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs(60);
        while Instant::now() < until {
            let ready = match id {
                Some(i) => self.request("GET", &format!("/api/integration/{i}"), None),
                None => self.request("GET", "/api/integration", None),
            };
            match ready {
                Ok(v)
                    if (id.is_some() && v["data"].is_object()
                        || id.is_none() && v["data"].as_array().is_some_and(|a| !a.is_empty())) =>
                {
                    return Ok(());
                }
                Err(e) if e == ENDED => return Err(e),
                _ => std::thread::sleep(Duration::from_millis(500)),
            }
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

const ENDED: &str = "OpenCode's server ended.";

/// What a refusal says, by status alone.
fn refusal(status: u16) -> &'static str {
    match status {
        401 | 403 => "OpenCode didn't accept the request.",
        404 => "OpenCode doesn't know that provider.",
        400 | 422 => "OpenCode refused that (is the key right for this provider?).",
        500..=599 => "OpenCode had an error.",
        _ => "OpenCode answered with an unexpected status.",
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

    /// A fake `opencode` for the tests: a shell script that records its arguments and runs a small HTTP server in Python
    /// (which binds port 0 and announces it, as OpenCode does). `announce` replaces the announcement lines.
    #[cfg(unix)]
    struct Fake {
        dir: std::path::PathBuf,
        script: std::path::PathBuf,
        home: Home,
    }

    #[cfg(unix)]
    fn fake(tag: &str, announce: Option<&str>) -> Option<Fake> {
        use std::os::unix::fs::PermissionsExt;
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return None;
        }
        let dir = std::env::temp_dir().join(format!("aie-ocapi-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let announce_code = match announce {
            Some(text) => format!("print({text:?}, flush=True)\nsys.exit(0)\n"),
            None => String::new(),
        };
        std::fs::write(
            dir.join("server.py"),
            format!(
                r#"
import base64, http.server, json, os, sys
out = os.getenv("FAKE_OUT")
{announce_code}
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def send(self, code, body):
        b = json.dumps(body).encode()
        self.send_response(code); self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def authed(self):
        return self.headers.get("authorization") == "Basic " + base64.b64encode(b"opencode:testpw").decode()
    def do_GET(self):
        if not self.authed(): return self.send(401, {{"message": "Authentication required"}})
        if self.path == "/api/info": return self.send(200, {{"version": "x"}})
        if self.path == "/api/integration":
            return self.send(200, {{"data": [{{"id": "openrouter", "name": "OpenRouter", "methods": [{{"type": "key"}}], "connections": []}}]}})
        if self.path == "/api/integration/die": os._exit(0)
        if self.path in ("/api/integration/openrouter", "/api/integration/echo"):
            return self.send(200, {{"data": {{"id": self.path.split("/")[-1]}}}})
        self.send(404, {{"message": "no"}})
    def do_POST(self):
        if not self.authed(): return self.send(401, {{"message": "Authentication required"}})
        n = int(self.headers.get("content-length", 0)); body = self.rfile.read(n).decode()
        open(out, "a").write("POST " + self.path + " " + body + "\n")
        if "/echo/" in self.path: return self.send(400, {{"message": "bad key: " + body}})
        self.send(200, {{}})
    def do_DELETE(self):
        if not self.authed(): return self.send(401, {{"message": "Authentication required"}})
        open(out, "a").write("DELETE " + self.path + "\n")
        self.send(200, {{}})
srv = http.server.HTTPServer(("127.0.0.1", 0), H)
print("server listening on http://127.0.0.1:%d" % srv.server_address[1], flush=True)
print("server password testpw", flush=True)
srv.serve_forever()
"#
            ),
        )
        .unwrap();
        let script = dir.join("opencode");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"$@\" > {argv}\nexec python3 {py}\n",
                argv = dir.join("argv").display(),
                py = dir.join("server.py").display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let home = Home {
            env: [
                (
                    "PATH".to_string(),
                    std::env::var("PATH").unwrap_or_default(),
                ),
                (
                    "FAKE_OUT".to_string(),
                    dir.join("got").to_string_lossy().into_owned(),
                ),
            ]
            .into(),
            cwd: dir.clone(),
            home: dir.clone(),
        };
        Some(Fake { dir, script, home })
    }

    #[cfg(unix)]
    #[test]
    fn a_key_is_sent_in_the_request_body_to_a_private_server_never_on_a_command_line() {
        let Some(f) = fake("body", None) else { return };
        let secret = "sk-TEST-never-on-a-command-line";
        {
            let server = Server::start(&f.script.to_string_lossy(), &f.home).expect("a server");
            let list = server.integrations().unwrap();
            assert_eq!(list.len(), 1);
            assert!(list[0].key_ok && list[0].id == "openrouter");
            assert!(server.connect_key("openrouter", "  ").is_err());
            assert!(server.connect_key("../etc", secret).is_err());
            server.connect_key("openrouter", secret).unwrap();
            server.remove_credential("cred_1").unwrap();
            assert!(server.remove_credential("../x").is_err());
        }
        let argv = std::fs::read_to_string(f.dir.join("argv")).unwrap();
        assert!(
            argv.starts_with("serve --hostname 127.0.0.1 --port 0"),
            "{argv}"
        );
        assert!(
            !argv.contains(secret),
            "the key was on the command line: {argv}"
        );
        let got = std::fs::read_to_string(f.dir.join("got")).unwrap();
        assert!(
            got.contains(&format!(
                "POST /api/integration/openrouter/connect/key {{\"key\":\"{secret}\""
            )),
            "{got}"
        );
        assert!(got.contains("DELETE /api/credential/cred_1"), "{got}");
        let _ = std::fs::remove_dir_all(&f.dir);
    }

    #[cfg(unix)]
    #[test]
    fn what_the_server_says_in_a_refusal_is_never_shown_only_a_fixed_sentence_by_status() {
        let Some(f) = fake("echo", None) else { return };
        let secret = "sk-TEST-echoed-by-the-server";
        let server = Server::start(&f.script.to_string_lossy(), &f.home).unwrap();
        // The fake answers 400 with a message that repeats the request body, key included.
        let e = server.connect_key("echo", secret).unwrap_err();
        assert!(!e.contains(secret) && !e.contains("bad key"), "{e}");
        assert_eq!(e, refusal(400));
        for (status, words) in [
            (401, "accept"),
            (403, "accept"),
            (404, "know"),
            (500, "error"),
            (418, "unexpected"),
        ] {
            assert!(refusal(status).contains(words), "{status}");
        }
        let _ = std::fs::remove_dir_all(&f.dir);
    }

    #[cfg(unix)]
    #[test]
    fn only_a_loopback_announcement_from_the_started_process_is_used_and_a_dead_server_is_never_asked_again()
     {
        // Announces an address that isn't loopback: refused, nothing is asked of it (the script exits, so the pipe closes).
        let Some(f) = fake(
            "remote",
            Some("server listening on http://192.0.2.1:9\nserver password x"),
        ) else {
            return;
        };
        let e = Server::start(&f.script.to_string_lossy(), &f.home)
            .err()
            .unwrap();
        assert!(e.contains("ended before it was ready"), "{e}");
        let _ = std::fs::remove_dir_all(&f.dir);
        // Exits before announcing anything.
        let Some(f) = fake("silent", Some("nothing useful")) else {
            return;
        };
        assert!(Server::start(&f.script.to_string_lossy(), &f.home).is_err());
        let _ = std::fs::remove_dir_all(&f.dir);
        // The server dies after it started: the next request says so at once and nothing reconnects.
        let Some(f) = fake("dies", None) else { return };
        let server = Server::start(&f.script.to_string_lossy(), &f.home).unwrap();
        let _ = server.request("GET", "/api/integration/die", None);
        let mut ended = false;
        for _ in 0..50 {
            if server.request("GET", "/api/info", None) == Err(ENDED.to_string()) {
                ended = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(ended, "a dead server is reported as ended");
        assert_eq!(
            server.connect_key("openrouter", "k"),
            Err(ENDED.to_string())
        );
        let _ = std::fs::remove_dir_all(&f.dir);
    }

    #[test]
    fn the_announcement_is_loopback_only() {
        assert_eq!(
            announced_port("server listening on http://127.0.0.1:41375"),
            Some(41375)
        );
        assert_eq!(
            announced_port("server listening on http://127.0.0.1:41375/"),
            Some(41375)
        );
        for bad in [
            "server listening on http://0.0.0.0:80",
            "server listening on http://192.0.2.1:9",
            "server listening on http://127.0.0.1.evil.com:9",
            "server listening on https://127.0.0.1:9",
            "server password x",
        ] {
            assert_eq!(announced_port(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_loopback_agent_ignores_proxies_from_the_environment() {
        // (Whatever HTTP_PROXY / ALL_PROXY say, the agent for the private server has none.)
        assert!(loopback_agent().config().proxy().is_none());
    }
}
