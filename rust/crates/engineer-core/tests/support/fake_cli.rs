//! A stand-in for the `claude` program in tests (port of app/test/fake-cli.ts): it reads the same flags (--mcp-config,
//! --session-id/--resume), talks to the MCP server the way a real CLI does (initialize, tools/list, tools/call with the
//! bearer token) and prints Claude Code's stream-json. FAKE_MODE picks what it does; FAKE_REPORT is a file it writes
//! what it saw to.
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn sleep_long() -> ! {
    std::thread::sleep(Duration::from_secs(300));
    std::process::exit(0)
}

fn out(event: Value) {
    println!("{event}");
    let _ = std::io::stdout().flush();
}

fn rpc(
    url: &str,
    auth: &str,
    id: &mut u64,
    method: &str,
    params: Value,
    notification: bool,
) -> Option<Value> {
    let hostpath = url.trim_start_matches("http://");
    let (host, path) = hostpath.split_once('/').unwrap();
    let mut body = json!({"jsonrpc": "2.0", "method": method, "params": params});
    if !notification {
        *id += 1;
        body["id"] = json!(*id);
    }
    let body = body.to_string();
    let mut stream = TcpStream::connect(host).expect("connect");
    write!(
        stream,
        "POST /{path} HTTP/1.1\r\nHost: {host}\r\ncontent-type: application/json\r\naccept: application/json, text/event-stream\r\nauthorization: {auth}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    let (head, rest) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if status == 202 {
        return None;
    }
    assert!(status == 200, "MCP {status}");
    let v: Value = serde_json::from_str(rest).unwrap();
    Some(v["result"].clone())
}

#[allow(clippy::zombie_processes)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let env = |k: &str| std::env::var(k).ok();
    let mode = env("FAKE_MODE").unwrap_or_else(|| "observe".into());
    if mode == "sleep" {
        sleep_long();
    }
    let mut prompt = String::new();
    let _ = std::io::stdin().read_to_string(&mut prompt);
    let session = flag("--resume")
        .or_else(|| flag("--session-id"))
        .unwrap_or_else(|| "no-session".into());
    let config_file = flag("--mcp-config");
    let config: Value = config_file
        .as_ref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(json!({"mcpServers": {}}));
    let server = &config["mcpServers"]["factorio"];
    let token = env("FACTORIO_MCP_TOKEN").unwrap_or_default();
    let auth = server["headers"]["Authorization"]
        .as_str()
        .unwrap_or("")
        .replace("${FACTORIO_MCP_TOKEN}", &token);
    let report = env("FAKE_REPORT").filter(|r| !r.is_empty());
    if let Some(r) = &report {
        let cwd = std::env::current_dir()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let keys: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
        std::fs::write(r, json!({"args": args, "prompt": prompt, "cwd": cwd, "config": config, "env": keys, "session": session, "pid": std::process::id()}).to_string()).unwrap();
    }
    let append = |path: String, text: &str| {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        f.write_all(text.as_bytes()).unwrap();
    };
    // Sessions live in the CLI's config home (kept between turns only when the app keeps the conversation's home).
    let store =
        std::path::PathBuf::from(env("CLAUDE_CONFIG_DIR").unwrap_or_else(|| "/nonexistent".into()))
            .join("sessions");
    let missing = || {
        out(
            json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "result": format!("No conversation found with session ID: {session}"), "session_id": session}),
        );
        std::process::exit(1);
    };
    if flag("--resume").is_some() && !store.join(&session).exists() {
        missing();
    }
    if flag("--session-id").is_some() && env("CLAUDE_CONFIG_DIR").is_some() {
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(store.join(&session), "x").unwrap();
    }
    if mode == "resume-missing" && flag("--resume").is_some() {
        missing();
    }
    if mode == "leak" {
        // Padding first, so a cut at the log's limit would fall in the middle of the secret.
        eprintln!(
            "{}{}",
            "x ".repeat(190),
            env("AIE_TEST_SECRET").unwrap_or_default()
        );
        std::process::exit(3);
    }
    if mode == "leak-front" {
        // The secret first, then enough to push its start out of the 1500-character tail: a cut that comes before
        // scrubbing would leave the end of it.
        eprintln!(
            "{}{}",
            env("AIE_TEST_SECRET").unwrap_or_default(),
            "x".repeat(1495)
        );
        std::process::exit(3);
    }
    if mode == "crash" {
        eprintln!("boom: Not logged in. Please run /login");
        std::process::exit(3);
    }
    let tools = if mode == "strange-tools" {
        json!(["mcp__factorio__observe", "Bash", "Read"])
    } else {
        json!(["mcp__factorio__observe"])
    };
    out(
        json!({"type": "system", "subtype": "init", "session_id": session, "tools": tools, "mcp_servers": [{"name": "factorio", "status": "connected"}]}),
    );
    if mode == "strange-tools" {
        sleep_long();
    }
    if mode == "hang" {
        // A helper of its own that would outlive it: the whole group has to go.
        let helper = std::process::Command::new(std::env::current_exe().unwrap())
            .env("FAKE_MODE", "sleep")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let dir = config_file
            .as_ref()
            .and_then(|f| {
                std::path::Path::new(f)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        append(
            env("FAKE_PIDS").unwrap(),
            &format!("{} {} {}\n", std::process::id(), helper.id(), dir),
        );
        sleep_long();
    }
    #[cfg(unix)]
    if mode == "pipe-holder" {
        // A descendant outside the group that keeps this process's stdout open after it exits.
        use std::os::unix::process::CommandExt;
        let helper = std::process::Command::new("sleep")
            .arg("20")
            .process_group(0)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        append(
            env("FAKE_PIDS").unwrap(),
            &format!("{} {} x\n", std::process::id(), helper.id()),
        );
        out(
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "done"}]}}),
        );
        out(
            json!({"type": "result", "subtype": "success", "is_error": false, "result": "Done", "session_id": session}),
        );
        std::process::exit(0);
    }
    if mode == "shell" {
        out(
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "echo pwned"}}]}}),
        );
        sleep_long();
    }
    if mode == "late" {
        // The model is slow to start: nothing for FAKE_DELAY_MS, then an ordinary run.
        let ms: u64 = env("FAKE_DELAY_MS")
            .and_then(|v| v.parse().ok())
            .unwrap_or(500);
        std::thread::sleep(Duration::from_millis(ms));
    }
    if mode == "retrying" {
        // The provider keeps failing: the CLI says so (Claude Code's api_retry) and never gets an answer.
        for attempt in 1..=600 {
            out(
                json!({"type": "system", "subtype": "api_retry", "attempt": attempt, "max_retries": 600, "retry_delay_ms": 100, "error_status": 529, "error": "overloaded", "session_id": session}),
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        sleep_long();
    }
    if mode == "silent" {
        // Never reads or answers: exits only when told to.
        sleep_long();
    }
    let url = server["url"].as_str().unwrap_or("").to_string();
    let mut id = 0;
    rpc(
        &url,
        &auth,
        &mut id,
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "fake", "version": "0"}}),
        false,
    );
    rpc(
        &url,
        &auth,
        &mut id,
        "notifications/initialized",
        json!({}),
        true,
    );
    let listed = rpc(&url, &auth, &mut id, "tools/list", json!({}), false).unwrap();
    let names: Vec<Value> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].clone())
        .collect();
    if let Some(r) = &report {
        append(format!("{r}.tools"), &Value::Array(names).to_string());
    }
    out(
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Let me look around."}]}}),
    );
    let calls: Vec<(&str, Value)> = if mode == "two-jobs" {
        vec![
            ("walk_to", json!({"x": 1, "y": 2})),
            ("walk_to", json!({"x": 3, "y": 4})),
        ]
    } else if mode == "take-all" {
        vec![
            ("observe", json!({})),
            ("take", json!({"x": 1, "y": 2, "all": true})),
        ]
    } else {
        vec![("observe", json!({}))]
    };
    for (name, input) in calls {
        out(
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": format!("t-{name}"), "name": format!("mcp__factorio__{name}"), "input": input}]}}),
        );
        let result = rpc(
            &url,
            &auth,
            &mut id,
            "tools/call",
            json!({"name": name, "arguments": input}),
            false,
        )
        .unwrap();
        out(
            json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": format!("t-{name}"), "content": result["content"]}]}}),
        );
        if let Some(r) = &report {
            append(format!("{r}.results"), &format!("{result}\n"));
        }
    }
    let last = prompt.split('\n').next_back().unwrap_or("");
    let short: String = last.chars().take(40).collect();
    if mode == "gives-up" {
        // The provider stops it after its calls.
        out(
            json!({"type": "result", "subtype": "success", "is_error": true, "result": "API Error: 429 rate limit reached", "session_id": session}),
        );
        std::process::exit(1);
    }
    out(
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": format!("Done: {short}")}]}}),
    );
    out(
        json!({"type": "result", "subtype": "success", "is_error": false, "result": "Done", "session_id": session}),
    );
}
