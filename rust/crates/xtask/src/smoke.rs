//! `cargo xtask smoke-app`: end-to-end smoke test of the real app binary against a disposable test server.
//! `AIE_APP_BIN` or `RUST_APP_BIN`, default `rust/target/debug/ai-engineer` (build it first: `cargo build -p ai-engineer`). It needs
//! port 47613 free (one copy of the app per computer): if another copy is running the test is skipped.
//!
//! A temporary `AI_ENGINEER_HOME` holds a legacy config.json (plaintext local.apiKey and rcon.password, provider local);
//! `AI_ENGINEER_NO_KEYRING=1` keeps the real keyring out of it, so the start-up migration goes to the 0600 fallback
//! credentials.json there. The app runs under a pseudo-terminal (`script`) so its `model` command works. The engineer is paired as
//! the test owner, a message is sent with test_message, and the reply, the terminal's `model` list and the in-game `/ai model` list
//! are checked; then that config.json ended up secret-free and credentials.json is 0600.
//!
//! Then the pairing is lost and made again in the live session (0.2.79): the game releases the app (the mod's unpair as the owner),
//! and `unpair` typed on the terminal does it too (only that app: a second app paired to another owner stays); each time the app
//! stays up, says it is no longer paired and prints a new code by itself, the new code pairs again and the engineer is still
//! there; with `SMOKE_FAKE_MODEL=1` a turn in flight at that moment (the fake model holds its request) is stopped (the app drops the
//! connection). Before all that, an app whose game isn't up yet names the address it waits for.
//!
//! The local server is only sent requests, never started or reconfigured: `SMOKE_LOCAL_URL` (default http://127.0.0.1:8080). Its
//! key: `SMOKE_LOCAL_KEY_FROM`, a config.json read only for `local.url`/`local.apiKey` (default the owner's
//! ~/.config/ai-engineer/config.json; "none" for a server without a key), used only when that `local.url` is exactly the URL
//! contacted (else the model part is skipped). `SMOKE_FAKE_MODEL=1` serves a fixed reply from this process instead. The app's output
//! stays in memory: only fixed pass/fail lines are printed (no keys, server answers or profile names).
use crate::R;
use crate::cleanup::Cleanup;
use crate::harness::with_server;
use crate::server::{Server, StartOptions, exclusive_dir, root};
use regex::Regex;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// One copy of the app per computer: its port answers with a greeting while another copy runs.
async fn another_copy_running() -> bool {
    let look = async {
        let mut s = TcpStream::connect(("127.0.0.1", engineer_core::instance::PORT))
            .await
            .ok()?;
        let mut buf = [0u8; 256];
        let n = s.read(&mut buf).await.ok()?;
        Some(buf[..n].starts_with(b"ai-engineer"))
    };
    tokio::time::timeout(Duration::from_secs(1), look)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

fn app_binary() -> PathBuf {
    std::env::var_os("AIE_APP_BIN")
        .or_else(|| std::env::var_os("RUST_APP_BIN"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            root()
                .join("rust")
                .join("target")
                .join("debug")
                .join(if cfg!(windows) {
                    "ai-engineer.exe"
                } else {
                    "ai-engineer"
                })
        })
}

/// What the fake model is asked to do and has seen: `slow` holds a `/v1/messages` request open (a turn in flight) until it is
/// switched off; `started` counts such held requests, `aborted` those the app dropped before an answer.
struct Fake {
    slow: std::sync::atomic::AtomicBool,
    started: std::sync::atomic::AtomicUsize,
    aborted: std::sync::atomic::AtomicUsize,
}
/// The bodies of the requests the fake model got, newest last (the settings checks read what the app sent).
static REQUESTS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

static FAKE: Fake = Fake {
    slow: std::sync::atomic::AtomicBool::new(false),
    started: std::sync::atomic::AtomicUsize::new(0),
    aborted: std::sync::atomic::AtomicUsize::new(0),
};

/// The fake model's one answer, as a Messages API event stream.
fn fake_stream() -> String {
    let send = |data: Value| {
        format!(
            "event: {}\ndata: {data}\n\n",
            data["type"].as_str().unwrap_or("")
        )
    };
    [
        send(json!({"type": "message_start", "message": {"id": "msg_fake", "type": "message", "role": "assistant", "model": "fake-model", "content": [], "stop_reason": null, "stop_sequence": null, "usage": {"input_tokens": 10, "output_tokens": 1}}})),
        send(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})),
        send(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Hello from "}})),
        send(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "the fake model."}})),
        send(json!({"type": "content_block_stop", "index": 0})),
        send(json!({"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": null}, "usage": {"output_tokens": 6}})),
        send(json!({"type": "message_stop"})),
    ]
    .concat()
}

/// One request of the fake model server: the whole request is read, one answer sent, the connection closed.
async fn fake_answer(mut s: TcpStream) -> Option<()> {
    let mut got: Vec<u8> = vec![];
    let mut buf = [0u8; 8192];
    let head_end = loop {
        if let Some(i) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = s.read(&mut buf).await.ok().filter(|n| *n > 0)?;
        got.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&got[..head_end]).into_owned();
    let length: usize = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    while got.len() < head_end + length {
        let n = s.read(&mut buf).await.ok().filter(|n| *n > 0)?;
        got.extend_from_slice(&buf[..n]);
    }
    let target = head.split_whitespace().nth(1).unwrap_or("");
    use std::sync::atomic::Ordering::SeqCst;
    if target.starts_with("/v1/messages")
        && let Ok(body) = serde_json::from_slice::<Value>(&got[head_end..])
    {
        let mut all = REQUESTS.lock().unwrap();
        all.push(body);
        let extra = all.len().saturating_sub(200);
        all.drain(..extra);
    }
    if target.starts_with("/v1/messages") && FAKE.slow.load(SeqCst) {
        FAKE.started.fetch_add(1, SeqCst);
        // Held open: an app that drops the connection (its turn was stopped) reads as end of stream.
        for _ in 0..600 {
            if !FAKE.slow.load(SeqCst) {
                break;
            }
            match tokio::time::timeout(Duration::from_millis(100), s.read(&mut buf)).await {
                Ok(Ok(0)) | Ok(Err(_)) => {
                    FAKE.aborted.fetch_add(1, SeqCst);
                    return None;
                }
                _ => {}
            }
        }
    }
    let (status, kind, body) = match target.split('?').next().unwrap_or("") {
        "/v1/models" => (
            "200 OK",
            "application/json",
            json!({"data": [{"id": "fake-model"}]}).to_string(),
        ),
        "/v1/messages" => ("200 OK", "text/event-stream", fake_stream()),
        _ => ("404 Not Found", "text/plain", "not found".to_string()),
    };
    let reply = format!(
        "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(reply.as_bytes()).await.ok()?;
    s.shutdown().await.ok()
}

/// The fake model server on a free loopback port, until the runtime ends.
async fn fake_model() -> R<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    tokio::spawn(async move {
        while let Ok((s, _)) = listener.accept().await {
            tokio::spawn(fake_answer(s));
        }
    });
    Ok(port)
}

/// What the model part uses; `model` empty when it is skipped.
struct Model {
    url: String,
    key: String,
    context: Value,
    model: String,
    /// The fake model of this process (it can hold a turn open).
    fake: bool,
}

async fn find_model() -> R<Model> {
    let fake = std::env::var("SMOKE_FAKE_MODEL").is_ok_and(|v| v == "1");
    let url = if fake {
        format!("http://127.0.0.1:{}", fake_model().await?)
    } else {
        std::env::var("SMOKE_LOCAL_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:8080".into())
            .trim_end_matches('/')
            .to_string()
    };
    let key_from = if fake {
        "none".to_string()
    } else {
        std::env::var("SMOKE_LOCAL_KEY_FROM").unwrap_or_else(|_| {
            Path::new(&std::env::var("HOME").unwrap_or_default())
                .join(".config/ai-engineer/config.json")
                .to_string_lossy()
                .into_owned()
        })
    };
    let mut m = Model {
        url,
        key: String::new(),
        context: json!(32768),
        model: String::new(),
        fake,
    };
    // Whether the model part runs: the key file's server must be the one contacted (a key is never sent elsewhere).
    if key_from != "none" {
        let local = std::fs::read_to_string(&key_from)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| v["local"].clone())
            .unwrap_or_default();
        let configured = local["url"].as_str().unwrap_or("").trim_end_matches('/');
        if configured != m.url {
            println!(
                "(the key file's local server isn't the one contacted: the model part is skipped)"
            );
            return Ok(m);
        }
        m.key = local["apiKey"].as_str().unwrap_or("").to_string();
        if local["context"].as_f64().is_some_and(|c| c >= 8192.0) {
            m.context = local["context"].clone();
        }
    }
    // The model the server reports (a request only; its answer is never printed).
    let mut request = engineer_core::http::client()
        .get(format!("{}/v1/models", m.url))
        .timeout(Duration::from_secs(5));
    if !m.key.is_empty() {
        request = request.header("authorization", format!("Bearer {}", m.key));
    }
    let listed: Option<(u16, String)> = async {
        let r = request.send().await.ok()?;
        let status = r.status();
        if !status.is_success() {
            return Some((status.as_u16(), String::new()));
        }
        let body: Value = r.json().await.ok()?;
        let id = &body["data"][0]["id"];
        Some((
            status.as_u16(),
            match id {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                other => other.to_string(),
            },
        ))
    }
    .await;
    match listed {
        // (A 401/403: the server wants a key this script can't read, as when the owner's key binding is the environment's only;
        // the in-game and terminal lists don't depend on it, only the reply check does.)
        Some((status, id)) if id.is_empty() => println!(
            "(the local server listed no model{}: the model part is skipped)",
            if (200..300).contains(&status) {
                String::new()
            } else {
                format!(" (HTTP {status}: it may need a key this script can't read)")
            }
        ),
        Some((_, id)) => m.model = id,
        None => println!("(no local server reachable: the model part is skipped)"),
    }
    if m.model.is_empty() {
        m.key.clear();
    }
    Ok(m)
}

/// The app's output, kept in memory only (never printed or written): the last 200000 bytes, without carriage returns.
fn collect<T: AsyncRead + Unpin + Send + 'static>(
    mut from: T,
    to: Arc<Mutex<Vec<u8>>>,
    cleanup: &Cleanup,
) {
    cleanup.add_task(tokio::spawn(async move {
        let mut buf = [0u8; 8192];
        while let Ok(n @ 1..) = from.read(&mut buf).await {
            let mut o = to.lock().unwrap();
            o.extend(buf[..n].iter().copied().filter(|b| *b != b'\r'));
            let over = o.len().saturating_sub(200_000);
            o.drain(..over);
        }
    }));
}

#[derive(Default)]
struct Report {
    results: Vec<String>,
    /// The step running, named in a failure (fixed text only).
    step: &'static str,
}

impl Report {
    fn ok(&mut self, what: &str) {
        self.results.push(format!("ok: {what}"));
        println!("  ok: {what}");
    }
}

fn need(ok: bool) -> R<()> {
    // (The text is never shown: only the step is.)
    if ok { Ok(()) } else { Err("failed".into()) }
}

pub async fn run() -> R<()> {
    let bin = app_binary();
    if another_copy_running().await {
        println!(
            "SMOKE TEST SKIPPED: another copy of AI Engineer is running (port 47613 is taken); close it and run again."
        );
        return Ok(());
    }
    if !bin.exists() {
        println!(
            "SMOKE TEST SKIPPED: no Rust binary at {} (cargo build -p ai-engineer in rust/).",
            bin.display()
        );
        return Ok(());
    }
    let model = find_model().await?;
    let mut report = Report {
        step: "start",
        ..Default::default()
    };
    let mut failed = false;
    let outcome = with_server(
        "smoke-app",
        StartOptions::default(),
        async |server: &Server| {
            // (Not handed to the harness as an error: it would print the server's log and the error's text.)
            match body(server, &bin, &model, &mut report).await {
                Ok(()) => println!("\nSMOKE TEST PASSED"),
                Err(_) => {
                    println!("\nSMOKE TEST FAILED at: {}", report.step);
                    failed = true;
                }
            }
            Ok(())
        },
    )
    .await;
    for line in &report.results {
        println!("{line}");
    }
    outcome?;
    if failed {
        return Err("smoke test failed".into());
    }
    Ok(())
}

async fn body(server: &Server, bin: &Path, model: &Model, report: &mut Report) -> R<()> {
    // Owns the temporary home and the app: also when this future is dropped (an interruption).
    let cleanup = Cleanup::new();
    let home = exclusive_dir(&std::env::temp_dir(), "aie-smoke")?;
    cleanup.set_dir(home.clone());
    let result = checks(server, bin, model, &home, &cleanup, report).await;
    // The app first (`script` and, as its terminal closes, the app under it), then the home.
    let closed = cleanup.finish().await;
    result.and(closed)
}

/// Waits until `pattern` has been printed at least `n` times (the app's output is only ever read here, never shown).
async fn seen_count(
    pattern: &str,
    n: usize,
    what: &str,
    seconds: f64,
    server: &Server,
    output: &Arc<Mutex<Vec<u8>>>,
    app: &Arc<crate::cleanup::Owned>,
) -> R<()> {
    let re = Regex::new(pattern).map_err(|e| e.to_string())?;
    server
        .until_every(what, seconds, Duration::from_millis(250), async || {
            if re
                .find_iter(&String::from_utf8_lossy(&output.lock().unwrap()))
                .count()
                >= n
            {
                return Ok(Some(()));
            }
            if app.has_exited() {
                return Err("the app exited".into());
            }
            Ok(None)
        })
        .await
}

/// Writes `config` as the app's config.json in `home` and starts the real app under a pseudo-terminal, with its own environment:
/// no inherited app or provider variables (keys, tokens, headers, base URLs), the temporary home, no keyring. Gives the app, its
/// terminal input and its output (kept in memory only).
async fn launch(
    bin: &Path,
    home: &Path,
    config: &Value,
    cleanup: &Cleanup,
) -> R<(
    Arc<crate::cleanup::Owned>,
    tokio::process::ChildStdin,
    Arc<Mutex<Vec<u8>>>,
)> {
    let config_path = home.join("config.json");
    let mut file = std::fs::OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    file.open(&config_path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
        .map_err(|e| e.to_string())?;

    // The app's own environment: no inherited app or provider variables (keys, tokens, headers, base URLs), the temporary home,
    // no keyring.
    let inherited = std::env::vars_os().filter(|(k, _)| {
        let k = k.to_string_lossy();
        !["AI_ENGINEER_", "ANTHROPIC_", "OPENAI_", "LLAMA_", "OLLAMA_"]
            .iter()
            .any(|p| k.starts_with(p))
    });
    let quoted = format!("'{}'", bin.to_string_lossy().replace('\'', r"'\''"));
    let mut command = tokio::process::Command::new("script");
    command
        .args(["-qfec", &quoted, "/dev/null"])
        .env_clear()
        .envs(inherited)
        .env("AI_ENGINEER_HOME", home)
        .env("AI_ENGINEER_NO_KEYRING", "1")
        .current_dir(root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let output: Arc<Mutex<Vec<u8>>> = Arc::default();
    let stdin = child.stdin.take().ok_or("no stdin")?;
    collect(
        child.stdout.take().ok_or("no stdout")?,
        output.clone(),
        cleanup,
    );
    collect(
        child.stderr.take().ok_or("no stderr")?,
        output.clone(),
        cleanup,
    );
    let app = cleanup.adopt(child).ok_or("the app exited")?;
    Ok((app, stdin, output))
}

async fn checks(
    server: &Server,
    bin: &Path,
    model: &Model,
    home: &Path,
    cleanup: &Cleanup,
    report: &mut Report,
) -> R<()> {
    let app_id = format!("smoke-{}", uuid::Uuid::new_v4());
    let password = server.rcon_password();
    let secrets: Vec<&str> = [model.key.as_str(), password]
        .into_iter()
        .filter(|s| s.len() >= 4)
        .collect();
    let mut local = json!({
        "url": model.url,
        "model": if model.model.is_empty() { "smoke-model" } else { &model.model },
        "context": model.context,
        "think": false,
    });
    if !model.key.is_empty() {
        local["apiKey"] = json!(model.key);
    }
    let config = json!({
        "provider": "local",
        "local": local,
        "apiKey": "",
        "model": "sonnet",
        "effort": "medium",
        "humor": 1,
        "rcon": {"host": "127.0.0.1", "port": server.port, "password": password},
        "appId": app_id,
    });
    let config_path = home.join("config.json");

    // An app whose game isn't up yet names the address it waits for (and the hint about config.ini). It runs alone: one copy of the
    // app per computer, so it is ended (and its port given back) before the real one starts.
    report.step = "the waiting line";
    {
        let dead = {
            let l = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
            l.local_addr().map_err(|e| e.to_string())?.port()
        };
        let home2 = exclusive_dir(&std::env::temp_dir(), "aie-smoke")?;
        let mut waiting = config.clone();
        waiting["rcon"]["port"] = json!(dead);
        waiting["appId"] = json!(format!("smoke-{}", uuid::Uuid::new_v4()));
        let tried = async {
            let (app2, _input, out2) = launch(bin, &home2, &waiting, cleanup).await?;
            let re = Regex::new(&format!(
                r"Waiting for Factorio at 127\.0\.0\.1:{dead}\b[\s\S]*restart Factorio"
            ))
            .map_err(|e| e.to_string())?;
            server
                .until_every(
                    "the waiting line",
                    30.0,
                    Duration::from_millis(250),
                    async || {
                        if re.is_match(&String::from_utf8_lossy(&out2.lock().unwrap())) {
                            return Ok(Some(()));
                        }
                        if app2.has_exited() {
                            return Err("the app exited".into());
                        }
                        Ok(None)
                    },
                )
                .await?;
            app2.terminate(Duration::from_secs(5)).await?;
            server
                .until_every(
                    "the app's port back",
                    15.0,
                    Duration::from_millis(250),
                    async || Ok((!another_copy_running().await).then_some(())),
                )
                .await
        }
        .await;
        let _ = std::fs::remove_dir_all(&home2);
        tried?;
        report.ok("the waiting app names host:port and says to restart Factorio after a config.ini change");
    }

    let (app, mut stdin, output) = launch(bin, home, &config, cleanup).await?;

    let seen = async |re: &str, what: &str, seconds: f64| -> R<()> {
        let re = Regex::new(re).map_err(|e| e.to_string())?;
        server
            .until_every(what, seconds, Duration::from_millis(250), async || {
                if re.is_match(&String::from_utf8_lossy(&output.lock().unwrap())) {
                    return Ok(Some(()));
                }
                if app.has_exited() {
                    return Err("the app exited".into());
                }
                Ok(None)
            })
            .await
    };
    let aie = async |op: &str, payload: Value| server.raw(&app_id, op, payload).await;

    // Pairing: the app asks for a code; the test owner takes it (no player can type /ai-pair headless).
    report.step = "pairing";
    seen(r"/ai-pair \d{6}", "the pairing code", 60.0).await?;
    // (With the fake model: a conversation that had reached a tick the game is still before, as an older save looks to the app.)
    if model.fake {
        let session = server
            .mod_lua("rcon.print(storage.session)")
            .await?
            .trim()
            .to_string();
        crate::smoke_settings::seed(home, &session)?;
    }
    need(aie("test_spawn", json!({"position": {"x": 0, "y": 0}})).await?["ok"] == true)?;
    seen("Paired with", "pairing", 30.0).await?;
    report.ok("paired");

    // The models are published to the game: /ai model lists the profile.
    report.step = "the in-game model list";
    let listed = server
        .until("the in-game model list", 30.0, async || {
            let answer = aie("test_model", json!({"as": 0})).await?["answer"]
                .as_str()
                .unwrap_or("")
                .to_string();
            Ok(answer.contains("(active)").then_some(answer))
        })
        .await?;
    // Protocol 6: the list is grouped by provider ("Local server (local)", then "  <model>: <label> (active)"), the models shown by
    // their short id, never by profile name or address. The active entry sits under the local server's heading.
    let lines: Vec<&str> = listed.split('\n').collect();
    let active = Regex::new(r"^\s+(\S+): .*\(active\)").map_err(|e| e.to_string())?;
    let (at, profile) = lines
        .iter()
        .enumerate()
        .find_map(|(i, l)| active.captures(l).map(|c| (i, c[1].to_string())))
        .ok_or("no active model")?;
    let heading = lines[..at]
        .iter()
        .rev()
        .find(|l| l.starts_with(|c: char| !c.is_whitespace()));
    need(heading == Some(&"Local server (local)"))?;
    // No address in the game's list.
    need(
        !Regex::new(r"https?:|://|127\.0\.0\.1")
            .map_err(|e| e.to_string())?
            .is_match(&listed),
    )?;
    report.ok("/ai model in game: grouped by provider, the active model listed: yes (active)");

    // The terminal's `model` lists it too, under its provider, the active one starred.
    report.step = "the terminal's model list";
    stdin
        .write_all(b"model\n")
        .await
        .map_err(|e| e.to_string())?;
    seen(
        &format!(
            r"Local server\s+\(model local <model>\)[\s\S]*?\*\s+{}\b",
            regex::escape(&profile)
        ),
        "the terminal's model list",
        15.0,
    )
    .await?;
    report.ok("`model` on the terminal: grouped, the active model listed: yes (marked active)");

    // The pairing lost and made again in the live session.
    let codes = || -> Vec<String> {
        let re = Regex::new(r"/ai-pair (\d{6})").expect("a fixed pattern");
        re.captures_iter(&String::from_utf8_lossy(&output.lock().unwrap()))
            .map(|c| c[1].to_string())
            .collect()
    };
    let count = |pattern: &str| -> usize {
        Regex::new(pattern)
            .map(|re| {
                re.find_iter(&String::from_utf8_lossy(&output.lock().unwrap()))
                    .count()
            })
            .unwrap_or(0)
    };
    let owned = async || -> R<String> {
        // The engineers of the test owner (ids), as the mod holds them.
        Ok(server
            .mod_lua("local o = {} for id, r in pairs(storage.engineers) do if r.owner == 0 then o[#o + 1] = id end end table.sort(o) rcon.print(serpent.line(o, {comment = false}))")
            .await?
            .trim()
            .to_string())
    };
    need(aie("test_player", json!({"index": 0, "name": "Owner"})).await?["ok"] == true)?;
    need(
        server
            .raw("smoke-other", "test_pair", json!({"owner": 5}))
            .await?["ok"]
            == true,
    )?;
    let engineers = owned().await?;
    need(engineers.contains('{') && engineers != "{}")?;
    // (The app was paired as the test owner; what releases it, and what it does then, is the same each time.)
    let mut released = async |report: &mut Report, step: &'static str, how: &str| -> R<()> {
        report.step = step;
        let (codes_before, gone_before, paired_before) =
            (codes(), count("no longer paired"), count("Paired with"));
        match how {
            "game" => need(aie("test_unpair", json!({"as": 0})).await?["error"].is_null())?,
            _ => stdin
                .write_all(b"unpair\n")
                .await
                .map_err(|e| e.to_string())?,
        }
        seen_count(
            "no longer paired",
            gone_before + 1,
            "the app says it is no longer paired",
            20.0,
            server,
            &output,
            &app,
        )
        .await?;
        let fresh = server
            .until_every(
                "a new pairing code",
                20.0,
                Duration::from_millis(250),
                async || {
                    if app.has_exited() {
                        return Err("the app exited".into());
                    }
                    let now = codes();
                    Ok((now.len() > codes_before.len())
                        .then(|| now.last().cloned())
                        .flatten())
                },
            )
            .await?;
        need(Some(&fresh) != codes_before.last())?;
        // The game forgot this app (and only this one); the engineers stay with their owner.
        need(server.game(&app_id).hello().await?["paired"] != true)?;
        need(server.game("smoke-other").hello().await?["paired"] == true)?;
        need(owned().await? == engineers)?;
        // The new code pairs again: the app finds out by itself.
        need(aie("test_take_code", json!({"as": 0, "code": fresh})).await?["error"].is_null())?;
        seen_count(
            "Paired with",
            paired_before + 1,
            "paired again",
            30.0,
            server,
            &output,
            &app,
        )
        .await?;
        need(owned().await? == engineers)?;
        let roster = server.game(&app_id).roster().await?;
        need(
            roster["engineers"]
                .as_array()
                .is_some_and(|a| !a.is_empty()),
        )?;
        Ok(())
    };

    // (1) The game releases it, with a turn in flight when the fake model can hold one open.
    let held = model.fake;
    let (started, aborted) = (
        FAKE.started.load(std::sync::atomic::Ordering::SeqCst),
        FAKE.aborted.load(std::sync::atomic::Ordering::SeqCst),
    );
    if held {
        FAKE.slow.store(true, std::sync::atomic::Ordering::SeqCst);
        need(aie("test_message", json!({"text": "Say hello slowly."})).await?["ok"] == true)?;
        report.step = "a turn in flight";
        server
            .until_every(
                "the turn's request",
                30.0,
                Duration::from_millis(250),
                async || {
                    Ok(
                        (FAKE.started.load(std::sync::atomic::Ordering::SeqCst) > started)
                            .then_some(()),
                    )
                },
            )
            .await?;
    }
    let first = released(report, "the game releases the app", "game").await;
    FAKE.slow.store(false, std::sync::atomic::Ordering::SeqCst);
    first?;
    report.ok("the game released the app: it stayed up, said so, printed a new code, paired again with it, the engineer stayed (the other app untouched)");
    if held {
        report.step = "the turn in flight is stopped";
        server
            .until_every(
                "the dropped request",
                10.0,
                Duration::from_millis(250),
                async || {
                    Ok(
                        (FAKE.aborted.load(std::sync::atomic::Ordering::SeqCst) > aborted)
                            .then_some(()),
                    )
                },
            )
            .await?;
        report.ok("a turn in flight at the release was stopped (the app dropped its request)");
    } else {
        report
            .results
            .push("skipped: the turn in flight (needs SMOKE_FAKE_MODEL=1)".into());
    }

    // (2) `unpair` typed on the terminal does the same.
    released(report, "unpair on the terminal", "terminal").await?;
    report.ok("`unpair` typed on the terminal released this app only; a new code paired again");

    // A message, and the model's reply.
    if !model.model.is_empty() {
        report.step = "a reply from the local model";
        need(
            aie(
                "test_message",
                json!({"text": "Hi! Just say hello back in a few words; don't use any tools."}),
            )
            .await?["ok"]
                == true,
        )?;
        seen(r"engineer: \S", "the engineer's reply", 300.0).await?;
        report.ok("a message got a reply from the local model");
    } else {
        report
            .results
            .push("skipped: message and reply (no usable local model)".into());
    }

    if model.fake {
        settings_in_a_live_session(server, &config_path, home, &output, &app, &aie, report).await?;
        report.ok("a context saved while the app runs reached the session once, at a turn boundary, and a torn file changed nothing; an older save (the stamp the mod held) was found at the poll, its later turns weren't sent, and the newer save brought them back");
    }

    // Credentials: config.json secret-free, the fallback file private.
    report.step = "config.json secret-free";
    let config = std::fs::read_to_string(&config_path).map_err(|e| e.to_string())?;
    need(!secrets.iter().any(|s| config.contains(s)))?;
    // No populated key fields.
    need(
        !Regex::new(r#""(apiKey|password)"\s*:\s*"[^"]"#)
            .map_err(|e| e.to_string())?
            .is_match(&config),
    )?;
    report.ok("config.json is secret-free");
    report.step = "credentials.json 0600";
    let file = home.join("credentials.json");
    // (Keyring off.)
    let meta = std::fs::metadata(&file).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    need(std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777 == 0o600)?;
    #[cfg(not(unix))]
    let _ = meta;
    let stored = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    need(secrets.iter().all(|s| stored.contains(s)))?;
    report.ok("credentials.json is 0600 and holds the migrated credentials");
    Ok(())
}

/// (A) and (B) of smoke_settings.rs against the live app: the fake model's requests and the app's log are what is read.
async fn settings_in_a_live_session(
    server: &Server,
    config_path: &Path,
    home: &Path,
    output: &Arc<Mutex<Vec<u8>>>,
    app: &Arc<crate::cleanup::Owned>,
    aie: &impl AsyncFn(&str, Value) -> R<Value>,
    report: &mut Report,
) -> R<()> {
    use crate::smoke_settings::{
        EARLY, LATER, conversation, hold, mentioning, reserve, save_context,
    };
    let log = || String::from_utf8_lossy(&output.lock().unwrap()).into_owned();
    let count = |what: &str| log().matches(what).count();
    let last_reserve = || {
        // (Not the warm-up, which asks for one token.)
        REQUESTS
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|r| r["max_tokens"].as_i64().filter(|m| *m > 1))
    };
    report.step = "the reserve of the first context";
    // (A) Before: the reserve of the 32,768 the config was written with.
    need(last_reserve() == Some(reserve(32768)))?;
    report.step = "a torn config.json changes nothing";
    // A file torn in half (a writer that doesn't rename) changes nothing for longer than a look takes (5 s).
    let whole = std::fs::read_to_string(config_path).map_err(|e| e.to_string())?;
    std::fs::write(config_path, &whole[..whole.len() / 2]).map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_secs(12)).await;
    need(count("saved settings") == 0)?;
    std::fs::write(config_path, &whole).map_err(|e| e.to_string())?;
    report.step = "the saved context is taken";
    // Saved whole with another context while a session runs: said once, applied between turns, the room told.
    save_context(config_path, 65536)?;
    server
        .until_every(
            "the saved context taken",
            40.0,
            Duration::from_millis(500),
            async || {
                if app.has_exited() {
                    return Err("the app exited".into());
                }
                Ok((count("settings applied; about") >= 1).then_some(()))
            },
        )
        .await?;
    need(count("its saved settings") == 1)?;
    report.step = "the next request has the new reserve";
    let before = REQUESTS.lock().unwrap().len();
    need(aie("test_message", json!({"text": "Say hello once more."})).await?["ok"] == true)?;
    server
        .until_every(
            "the next request",
            60.0,
            Duration::from_millis(250),
            async || Ok((REQUESTS.lock().unwrap().len() > before).then_some(())),
        )
        .await?;
    need(last_reserve() == Some(reserve(65536)))?;
    report.step = "not applied again";
    // Not applied again: the app's own switch isn't read back as the owner's change.
    tokio::time::sleep(Duration::from_secs(12)).await;
    need(count("its saved settings") == 1 && count("settings applied; about") == 1)?;

    // (B) The save holds the first turn's stamp: an older save, as the mod answers it at the next poll (nothing needs to begin).
    report.step = "an older save is found at the poll";
    let newest = conversation(home)?["line"].as_i64().ok_or("no line")?;
    let first = conversation(home)?["turns"][0][1]
        .as_i64()
        .ok_or("no first turn")?;
    need(newest != first)?;
    let found = count("an older save was loaded");
    need(server.mod_lua(&hold(first)).await?.contains("held"))?;
    server
        .until_every(
            "the older save found",
            30.0,
            Duration::from_millis(500),
            async || Ok((count("an older save was loaded") > found).then_some(())),
        )
        .await?;
    report.step = "the next request says so and leaves the later turns out";
    let mark = REQUESTS.lock().unwrap().len();
    need(aie("test_message", json!({"text": "Where were we?"})).await?["ok"] == true)?;
    server
        .until_every(
            "the request after the older save",
            60.0,
            Duration::from_millis(250),
            async || Ok((REQUESTS.lock().unwrap().len() > mark).then_some(())),
        )
        .await?;
    let after: Vec<Value> = REQUESTS.lock().unwrap()[mark..].to_vec();
    need(!mentioning(&after, "[Older save]").is_empty())?;
    need(
        mentioning(&after, EARLY)
            .iter()
            .any(|r| r.to_string().contains("Where were we?")),
    )?;
    need(mentioning(&after, LATER).is_empty())?;
    need(mentioning(&after, "Say hello once more.").is_empty())?;
    // The newer save loaded again (the mod holds the stamp of the line's old end): its turns come back.
    report.step = "the newer save brings its turns back";
    let found = count("an older save was loaded");
    need(server.mod_lua(&hold(newest)).await?.contains("held"))?;
    server
        .until_every(
            "the newer save found",
            30.0,
            Duration::from_millis(500),
            async || Ok((count("an older save was loaded") > found).then_some(())),
        )
        .await?;
    let mark = REQUESTS.lock().unwrap().len();
    need(aie("test_message", json!({"text": "And now?"})).await?["ok"] == true)?;
    server
        .until_every(
            "the request after the newer save",
            60.0,
            Duration::from_millis(250),
            async || Ok((REQUESTS.lock().unwrap().len() > mark).then_some(())),
        )
        .await?;
    let back: Vec<Value> = REQUESTS.lock().unwrap()[mark..].to_vec();
    need(!mentioning(&back, "Say hello once more.").is_empty())?;
    need(mentioning(&back, "Where were we?").is_empty())?;
    Ok(())
}
