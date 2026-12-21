//! Port of app/test/cli.test.ts (the coding-CLI drivers): the MCP server, what each CLI is started with, reading each CLI's
//! output, and the driver and agent against a fake CLI (tests/support/fake_cli.rs). The two tests that kill the app or
//! every child (`killAll`, the watchdog) are in tests/cli_exit.rs: they must not share a process with these.
#![allow(clippy::type_complexity)]
mod common;
use async_trait::async_trait;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::api::Signal;
use engineer_core::cli::backends::*;
use engineer_core::cli::driver::*;
use engineer_core::cli::mcp::{McpResult, McpServer, Tools};
#[cfg(unix)]
use engineer_core::cli::proc::*;
use engineer_core::cli::resolve::*;
use engineer_core::config::CliKind;
use engineer_core::fsx::pid_alive as alive;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

const FAKE: &str = env!("CARGO_BIN_EXE_aie-fake-cli");

fn tool_list() -> Vec<Value> {
    catalog().tools.clone()
}

fn names(tools: &[Value]) -> Vec<String> {
    tools
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

/// The game as a CLI run sees it: a tool list, a call handler, and what was said.
struct Game {
    tools: Vec<Value>,
    call: RefCell<Box<dyn FnMut(&str, &Value) -> McpResult>>,
    said: RefCell<Vec<(String, bool)>>,
    started: RefCell<Vec<f64>>,
    waited: RefCell<Vec<f64>>,
    logs: RefCell<Vec<String>>,
    /// How long a game tool call takes.
    delay: Cell<Duration>,
}

impl Game {
    fn new() -> Game {
        Game::with(|_, _| McpResult::ok("{}"))
    }
    fn with(f: impl FnMut(&str, &Value) -> McpResult + 'static) -> Game {
        Game {
            tools: tool_list(),
            call: RefCell::new(Box::new(f)),
            said: RefCell::new(vec![]),
            started: RefCell::new(vec![]),
            waited: RefCell::new(vec![]),
            logs: RefCell::new(vec![]),
            delay: Cell::new(Duration::ZERO),
        }
    }
}

#[async_trait(?Send)]
impl Tools for Game {
    fn tools(&self) -> Vec<Value> {
        self.tools.clone()
    }
    async fn call(&self, name: &str, args: &Value) -> Result<McpResult, String> {
        let slow = self.delay.get();
        if !slow.is_zero() {
            tokio::time::sleep(slow).await;
        }
        Ok((self.call.borrow_mut())(name, args))
    }
}

#[async_trait(?Send)]
impl CliGame for Game {
    async fn say(&self, text: &str, progress: bool) {
        self.said.borrow_mut().push((text.to_string(), progress));
    }
    fn started(&self, seconds: f64) {
        self.started.borrow_mut().push(seconds);
    }
    fn waited(&self, seconds: f64) {
        self.waited.borrow_mut().push(seconds);
    }
    fn log(&self, line: &str) {
        self.logs.borrow_mut().push(line.to_string());
    }
}

#[cfg(unix)]
async fn until(check: impl Fn() -> bool, ms: u64) -> bool {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    while !check() && std::time::Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    check()
}

// --- the MCP server -------------------------------------------------------------------------------------------------

async fn post(
    port: u16,
    token: Option<&str>,
    path: &str,
    method: &str,
    body: &str,
    extra: &[(&str, &str)],
) -> (u16, String) {
    let client = engineer_core::http::client();
    let mut req = client
        .request(
            method.parse().unwrap(),
            format!("http://127.0.0.1:{port}{path}"),
        )
        .body(body.to_string());
    req = req.header("content-type", "application/json");
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    for (k, v) in extra {
        req = req.header(*k, *v);
    }
    let r = req.send().await.unwrap();
    (r.status().as_u16(), r.text().await.unwrap())
}

async fn with_server<F: std::future::Future<Output = ()>>(
    game: &Game,
    f: impl FnOnce(u16, String) -> F,
) {
    let server = McpServer::bind().await.unwrap();
    let (port, token) = (server.port, server.token.expose().to_string());
    tokio::select! {
        _ = server.serve(game) => unreachable!(),
        _ = f(port, token) => {}
    }
}

#[tokio::test(flavor = "current_thread")]
async fn mcp_a_missing_wrong_or_revoked_token_is_refused_a_foreign_origin_or_path_is_not_served() {
    local(async {
        let calls = Rc::new(RefCell::new(vec![]));
        let c2 = calls.clone();
        let game = Game::with(move |n, _| {
            c2.borrow_mut().push(n.to_string());
            McpResult::ok("ok")
        });
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string();
        with_server(&game, |port, token| async move {
            assert_eq!(post(port, None, "/mcp", "POST", &list, &[]).await.0, 401);
            assert_eq!(
                post(port, Some("wrong"), "/mcp", "POST", &list, &[])
                    .await
                    .0,
                401
            );
            assert_eq!(
                post(
                    port,
                    Some(&token[..token.len() - 1]),
                    "/mcp",
                    "POST",
                    &list,
                    &[]
                )
                .await
                .0,
                401
            );
            assert_eq!(
                post(
                    port,
                    Some(&token),
                    "/mcp",
                    "POST",
                    &list,
                    &[("origin", "http://evil.example")]
                )
                .await
                .0,
                404
            );
            assert_eq!(
                post(port, Some(&token), "/other", "POST", "{}", &[])
                    .await
                    .0,
                404
            );
            assert_eq!(
                post(port, Some(&token), "/mcp", "GET", "", &[]).await.0,
                405
            );
            assert_eq!(
                post(port, Some(&token), "/mcp", "POST", &list, &[]).await.0,
                200
            );
            // A wrong Host (DNS rebinding) isn't served either.
            assert_eq!(
                post(
                    port,
                    Some(&token),
                    "/mcp",
                    "POST",
                    &list,
                    &[("host", "evil.example")]
                )
                .await
                .0,
                404
            );
        })
        .await;
        // Once the run's server is gone its port is closed and the token worthless.
        assert!(calls.borrow().is_empty());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn mcp_lists_exactly_the_leased_tools_and_runs_a_call_through_the_lease() {
    local(async {
        let seen = Rc::new(RefCell::new(vec![]));
        let s2 = seen.clone();
        let game = Game::with(move |n, a| {
            s2.borrow_mut().push((n.to_string(), a.clone()));
            McpResult::ok(format!("result of {n}"))
        });
        let tools = tool_list();
        with_server(&game, |port, token| async move {
            let rpc = |v: Value| {
                let token = token.clone();
                async move { post(port, Some(&token), "/mcp", "POST", &v.to_string(), &[]).await }
            };
            let init: Value = serde_json::from_str(&rpc(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})).await.1).unwrap();
            assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
            assert_eq!(rpc(json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).await.0, 202);
            let listed: Value = serde_json::from_str(&rpc(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await.1).unwrap();
            let listed_tools = listed["result"]["tools"].as_array().unwrap();
            assert_eq!(names(listed_tools), names(&tools));
            assert!(listed_tools.iter().all(|t| t["inputSchema"].is_object() && t["description"].is_string()));
            let called: Value = serde_json::from_str(&rpc(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "observe", "arguments": {"radius": 8}}})).await.1).unwrap();
            assert_eq!(called["result"]["content"], json!([{"type": "text", "text": "result of observe"}]));
            // A tool that isn't leased (a cheat, a shell) can't be called.
            let unknown: Value = serde_json::from_str(&rpc(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "run_lua", "arguments": {}}})).await.1).unwrap();
            assert_eq!(unknown["error"]["code"], -32602);
            // A batch is answered as a batch.
            let batch: Value = serde_json::from_str(&rpc(json!([{"jsonrpc": "2.0", "id": 5, "method": "ping"}, {"jsonrpc": "2.0", "method": "notifications/initialized"}])).await.1).unwrap();
            assert_eq!(batch.as_array().unwrap().len(), 1);
            // Bad JSON is a parse error, not a crash.
            assert_eq!(post(port, Some(&token), "/mcp", "POST", "{nope", &[]).await.0, 400);
        })
        .await;
        assert_eq!(*seen.borrow(), vec![("observe".to_string(), json!({"radius": 8}))]);
    })
    .await;
}

struct Failing;
#[async_trait(?Send)]
impl Tools for Failing {
    fn tools(&self) -> Vec<Value> {
        tool_list()
    }
    async fn call(&self, _: &str, _: &Value) -> Result<McpResult, String> {
        Err("rcon down".into())
    }
}

#[tokio::test(flavor = "current_thread")]
async fn mcp_a_failing_tool_is_an_error_result_not_a_crashed_server() {
    local(async {
        let server = McpServer::bind().await.unwrap();
        let (port, token) = (server.port, server.token.expose().to_string());
        tokio::select! {
            _ = server.serve(&Failing) => unreachable!(),
            _ = async {
                let (_, text) = post(port, Some(&token), "/mcp", "POST", &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "observe", "arguments": {}}}).to_string(), &[]).await;
                let v: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(v["result"]["isError"], true);
                assert!(v["result"]["content"][0]["text"].as_str().unwrap().contains("rcon down"));
                // Still serving.
                assert_eq!(post(port, Some(&token), "/mcp", "POST", &json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}).to_string(), &[]).await.0, 200);
            } => {}
        }
    })
    .await;
}

// --- what each CLI is started with ----------------------------------------------------------------------------------

fn spec(kind: CliKind) -> RunSpec {
    RunSpec {
        kind,
        model: None,
        effort: None,
        system: "SYSTEM PROMPT".into(),
        prompt: "PROMPT".into(),
        session: None,
        dir: "/tmp/private".into(),
        home: "/tmp/home".into(),
        opencode_db: None,
        local: None,
        url: "http://127.0.0.1:1234/mcp".into(),
    }
}

fn after<'a>(a: &'a [String], flag: &str) -> &'a str {
    &a[a.iter().position(|x| x == flag).unwrap() + 1]
}

fn dump(l: &Launch) -> String {
    format!("{:?}{:?}{:?}{:?}", l.args, l.env, l.files, l.stdin)
}

#[test]
fn claude_code_is_started_with_no_built_in_tools_only_our_mcp_config_no_settings_files_and_the_game_server_allowed()
 {
    let plan = launch(&RunSpec {
        model: Some("opus".into()),
        effort: Some("high".into()),
        ..spec(CliKind::ClaudeCode)
    });
    let a = &plan.args;
    assert_eq!(after(a, "--tools"), "");
    assert!(a.contains(&"--strict-mcp-config".to_string()));
    assert_eq!(after(a, "--mcp-config"), "/tmp/private/mcp.json");
    assert_eq!(after(a, "--allowedTools"), "mcp__factorio");
    assert!(after(a, "--disallowedTools").contains("Bash"));
    assert_eq!(after(a, "--permission-mode"), "dontAsk");
    assert_eq!(after(a, "--permission-prompts"), "none");
    assert_eq!(after(a, "--setting-sources"), "");
    assert!(a.contains(&"--disable-slash-commands".to_string()));
    assert_eq!(after(a, "--system-prompt"), "SYSTEM PROMPT");
    assert_eq!(after(a, "--system-prompt-snapshot"), "off");
    assert_eq!(after(a, "--model"), "opus");
    assert_eq!(after(a, "--effort"), "high");
    assert!(a.contains(&"--session-id".to_string()));
    assert_eq!(plan.stdin.as_deref(), Some("PROMPT"));
    let mcp: Value = serde_json::from_str(&plan.files[0].1).unwrap();
    assert_eq!(
        mcp["mcpServers"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        vec!["factorio"]
    );
    // The token is in neither the file nor an argument: only the variable's name.
    assert!(
        !regex::Regex::new(r"Bearer [0-9a-f]{20}")
            .unwrap()
            .is_match(&dump(&plan))
    );
    assert_eq!(
        mcp["mcpServers"]["factorio"]["headers"]["Authorization"],
        "Bearer ${FACTORIO_MCP_TOKEN}"
    );
}

#[test]
fn a_resumed_claude_code_run_names_its_session_codex_and_opencode_too() {
    let a = launch(&RunSpec {
        session: Some("abc".into()),
        ..spec(CliKind::ClaudeCode)
    })
    .args;
    assert_eq!(after(&a, "--resume"), "abc");
    assert!(!a.contains(&"--session-id".to_string()));
    let codex = launch(&RunSpec {
        session: Some("thread-1".into()),
        ..spec(CliKind::Codex)
    })
    .args;
    assert_eq!(codex[..3], ["exec", "resume", "--json"]);
    assert!(codex.contains(&"thread-1".to_string()));
    assert_eq!(codex.last().unwrap(), "-");
    assert_eq!(launch(&spec(CliKind::Codex)).args[..2], ["exec", "--json"]);
    let oc = launch(&RunSpec {
        session: Some("ses_1".into()),
        ..spec(CliKind::OpenCode)
    })
    .args;
    assert_eq!(after(&oc, "--session"), "ses_1");
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn the_codex_catalog_copy_never_offers_the_exec_tool_of_code_mode_only_models() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("codex-catalog");
    let bin = dir.join("codex");
    std::fs::write(
        &bin,
        "#!/bin/sh\nprintf '%s' '{\"models\":[{\"slug\":\"gpt-6-luna\",\"tool_mode\":\"code_mode_only\",\"apply_patch_tool_type\":\"freeform\"},{\"slug\":\"other\"}]}'\n",
    )
    .unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let text = codex_catalog(&BTreeMap::new(), dir.path(), bin.to_str().unwrap())
        .await
        .unwrap();
    let c: Value = serde_json::from_str(&text).unwrap();
    for m in c["models"].as_array().unwrap() {
        assert_eq!(m["tool_mode"], "direct");
        assert_eq!(m["apply_patch_tool_type"], Value::Null);
    }
}

#[test]
fn codex_is_started_with_the_users_config_ignored_a_read_only_sandbox_no_approvals_and_its_shell_and_other_tools_off()
 {
    let plan = launch(&RunSpec {
        model: Some("gpt-x".into()),
        ..spec(CliKind::Codex)
    });
    let a = &plan.args;
    for flag in [
        "--ignore-user-config",
        "--ignore-rules",
        "--skip-git-repo-check",
        "--json",
    ] {
        assert!(a.contains(&flag.to_string()), "{flag}");
    }
    let config: Vec<&String> = a
        .iter()
        .enumerate()
        .filter(|(i, _)| *i > 0 && a[*i - 1] == "-c")
        .map(|(_, x)| x)
        .collect();
    for want in [
        "approval_policy=\"never\"",
        "sandbox_mode=\"read-only\"",
        "mcp_servers.factorio.url=\"http://127.0.0.1:1234/mcp\"",
        "mcp_servers.factorio.bearer_token_env_var=\"FACTORIO_MCP_TOKEN\"",
        "web_search=\"disabled\"",
        "features.shell_tool=false",
        "features.unified_exec=false",
        "features.view_image=false",
        "agents.enabled=false",
        "skills.include_instructions=false",
        "skills.bundled.enabled=false",
        "tools.experimental_request_user_input.enabled=false",
        "model_instructions_file=\"/tmp/private/system.md\"",
    ] {
        assert!(config.iter().any(|c| c.as_str() == want), "missing {want}");
    }
    assert_eq!(after(a, "-m"), "gpt-x");
    // No other MCP server is named anywhere.
    assert!(
        config
            .iter()
            .all(|c| !c.starts_with("mcp_servers.") || c.starts_with("mcp_servers.factorio."))
    );
    assert_eq!(
        plan.files[0],
        ("system.md".to_string(), "SYSTEM PROMPT".to_string())
    );
    assert_eq!(plan.env["CODEX_HOME"], "/tmp/home/codex");
    assert!(
        !regex::Regex::new(r"Bearer|[0-9a-f]{40}")
            .unwrap()
            .is_match(&dump(&plan))
    );
}

fn opencode_config(plan: &Launch) -> Value {
    serde_json::from_str(&plan.env["OPENCODE_CONFIG_CONTENT"]).unwrap()
}

#[test]
fn opencode_gets_a_static_config_nothing_from_the_game_an_agent_file_read_as_text_the_prompt_on_stdin_a_private_home()
 {
    let plan = launch(&RunSpec {
        model: Some("anthropic/claude-haiku-5-5".into()),
        system: "WORLD {file:/etc/passwd} {env:HOME}".into(),
        prompt: "PROMPT {file:/etc/hostname}".into(),
        ..spec(CliKind::OpenCode)
    });
    assert_eq!(plan.env["OPENCODE_DISABLE_PROJECT_CONFIG"], "1");
    assert_eq!(plan.env["OPENCODE_CONFIG_DIR"], "/tmp/private/oc");
    let config = opencode_config(&plan);
    // The config is expanded for {file:} and {env:} before it's read: none of the system prompt or the turn may be in it.
    assert!(!plan.env["OPENCODE_CONFIG_CONTENT"].contains("WORLD"));
    assert!(!plan.env["OPENCODE_CONFIG_CONTENT"].contains("PROMPT"));
    assert_eq!(
        config["mcp"]["servers"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        vec!["factorio"]
    );
    assert_eq!(
        config["mcp"]["servers"]["factorio"]["headers"]["Authorization"],
        "Bearer {env:FACTORIO_MCP_TOKEN}"
    );
    assert_eq!(
        config["permissions"],
        json!([{"action": "*", "resource": "*", "effect": "deny"}, {"action": "factorio_*", "resource": "*", "effect": "allow"}, {"action": "read", "resource": "/aie-no-such-folder/*", "effect": "allow"}])
    );
    assert_eq!(
        config["agents"]["engineer"]["permissions"],
        config["permissions"]
    );
    assert!(
        plan.files[0]
            .1
            .contains("WORLD {file:/etc/passwd} {env:HOME}")
    );
    for flag in [
        "--standalone",
        "--agent",
        "engineer",
        "--archived",
        "--format",
        "json",
        "--model",
        "anthropic/claude-haiku-5-5",
    ] {
        assert!(plan.args.contains(&flag.to_string()), "{flag}");
    }
    // The turn goes on stdin, never in the arguments.
    assert_eq!(plan.stdin.as_deref(), Some("PROMPT {file:/etc/hostname}"));
    assert!(!plan.args.join(" ").contains("PROMPT"));
    // No local provider unless setup chose one.
    assert!(config.get("providers").is_none());
}

#[test]
fn opencode_signed_in_or_keyed_runs_keep_the_private_database_home_and_no_credential_in_the_launch()
{
    // A provider sign-in or API key lives in the app-owned database (and the server's request body), never in the
    // launch: the read sentinel changes neither the database, the home nor the variables the launch sets.
    let plan = launch(&RunSpec {
        model: Some("opencode-go/glm-5".into()),
        opencode_db: Some("/tmp/login/opencode.db".into()),
        ..spec(CliKind::OpenCode)
    });
    assert_eq!(plan.env["OPENCODE_DB"], "/tmp/login/opencode.db");
    let mut keys: Vec<&str> = plan.env.keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "OPENCODE_CONFIG_CONTENT",
            "OPENCODE_CONFIG_DIR",
            "OPENCODE_DB",
            "OPENCODE_DISABLE_AUTOUPDATE",
            "OPENCODE_DISABLE_CLAUDE_CODE",
            "OPENCODE_DISABLE_PROJECT_CONFIG"
        ]
    );
    assert!(plan.args.contains(&"opencode-go/glm-5".to_string()));
    let child = child_env(
        &[
            ("PATH".into(), "/bin".into()),
            ("OPENAI_API_KEY".into(), "owners".into()),
        ],
        "/tmp/h",
        false,
        &plan.env,
    );
    assert_eq!(child["HOME"], "/tmp/h");
    assert_eq!(child["XDG_DATA_HOME"], "/tmp/h/.local/share");
    assert!(!child.contains_key("OPENAI_API_KEY"));
}

fn opencode_models(local: Option<LocalServer>, model: &str) -> (Value, Value) {
    let plan = launch(&RunSpec {
        model: Some(model.into()),
        local,
        ..spec(CliKind::OpenCode)
    });
    let config = opencode_config(&plan);
    (config["providers"].clone(), config["permissions"].clone())
}

#[test]
fn opencode_through_a_local_server_declares_the_models_limits_only_when_they_are_known_and_the_locked_parts_stay_as_they_were()
 {
    let server = |limits| LocalServer {
        url: "http://h/v1".into(),
        limits,
        ..Default::default()
    };
    let (unknown, locked) = opencode_models(Some(server(None)), "local/m");
    assert_eq!(unknown["local"]["models"], json!({"m": {}}));
    // Known: context and output together (OpenCode's schema requires both), nothing else added.
    let (known, locked_known) = opencode_models(Some(server(Some((32768, 4096)))), "local/m");
    assert_eq!(
        known["local"]["models"],
        json!({"m": {"limit": {"context": 32768, "output": 4096}}})
    );
    let mut without = known.clone();
    without["local"]["models"] = json!({"m": {}});
    assert_eq!(without, unknown);
    assert_eq!(locked_known, locked);
    assert_eq!(
        locked,
        json!([{"action": "*", "resource": "*", "effect": "deny"}, {"action": "factorio_*", "resource": "*", "effect": "allow"}, {"action": "read", "resource": "/aie-no-such-folder/*", "effect": "allow"}])
    );
    // A hosted model: no provider is written at all, whatever limits a local server might have.
    let (hosted, locked_hosted) = opencode_models(None, "anthropic/claude-sonnet-5-5");
    assert!(hosted.is_null());
    assert_eq!(locked_hosted, locked);
}

#[test]
fn opencode_with_a_local_server_the_config_holds_only_the_address_and_model_id_the_key_travels_in_an_environment_variable()
 {
    let plan = launch(&RunSpec {
        model: Some("local/qwen3:4b".into()),
        local: Some(LocalServer {
            url: "http://127.0.0.1:8080/v1".into(),
            key: Some("SENTINEL-KEY".into()),
            ..Default::default()
        }),
        ..spec(CliKind::OpenCode)
    });
    let config = opencode_config(&plan);
    assert_eq!(
        config["providers"],
        json!({"local": {"name": "Local", "env": ["FACTORIO_LOCAL_KEY"], "package": "@opencode/ai/providers/openai-compatible", "settings": {"baseURL": "http://127.0.0.1:8080/v1"}, "models": {"qwen3:4b": {}}}})
    );
    assert!(!plan.env["OPENCODE_CONFIG_CONTENT"].contains("SENTINEL-KEY"));
    assert_eq!(plan.env["FACTORIO_LOCAL_KEY"], "SENTINEL-KEY");
    assert_eq!(after(&plan.args, "--model"), "local/qwen3:4b");
    assert!(!format!("{:?}", plan.files).contains("SENTINEL-KEY"));
    // Without a key, no env name either.
    let keyless = launch(&RunSpec {
        model: Some("local/m".into()),
        local: Some(LocalServer {
            url: "http://h/v1".into(),
            key: None,
            ..Default::default()
        }),
        ..spec(CliKind::OpenCode)
    });
    assert!(
        opencode_config(&keyless)["providers"]["local"]
            .get("env")
            .is_none()
    );
    // The permissions still allow only the game server.
    assert_eq!(
        config["permissions"],
        json!([{"action": "*", "resource": "*", "effect": "deny"}, {"action": "factorio_*", "resource": "*", "effect": "allow"}, {"action": "read", "resource": "/aie-no-such-folder/*", "effect": "allow"}])
    );
    // The key reaches the child, and only through its environment.
    let env = child_env(
        &[("PATH".into(), "/bin".into())],
        "/tmp/h",
        false,
        &plan.env,
    );
    assert_eq!(env["FACTORIO_LOCAL_KEY"], "SENTINEL-KEY");
}

#[test]
fn the_clis_environment_is_an_allowlist_plus_a_private_home_nothing_else_of_the_owners_gets_through()
 {
    let pairs = [
        ("PATH", "/bin"),
        ("LANG", "C"),
        ("LC_ALL", "C"),
        ("TERM", "xterm"),
        ("HOME", "/real"),
        ("XDG_CONFIG_HOME", "/real/.config"),
        ("AI_ENGINEER_RCON_PASSWORD", "x"),
        ("ANTHROPIC_API_KEY", "y"),
        ("OPENAI_API_KEY", "z"),
        ("OPENCODE", "1"),
        ("GITHUB_TOKEN", "t"),
        ("SSH_AUTH_SOCK", "/s"),
        ("DBUS_SESSION_BUS_ADDRESS", "unix:x"),
        ("XDG_RUNTIME_DIR", "/run/u"),
        ("HTTPS_PROXY", "http://p"),
        (TOKEN_ENV, "old"),
    ];
    let base: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let extra: BTreeMap<String, String> = [
        (TOKEN_ENV.to_string(), "new".to_string()),
        ("CODEX_HOME".to_string(), "/tmp/run/home/codex".to_string()),
    ]
    .into();
    let env = child_env(&base, "/tmp/run/home", false, &extra);
    let mut keys: Vec<&str> = env.keys().map(String::as_str).collect();
    keys.sort();
    let mut want = vec![
        "APPDATA",
        "CODEX_HOME",
        "FACTORIO_MCP_TOKEN",
        "HOME",
        "HTTPS_PROXY",
        "LANG",
        "LC_ALL",
        "LOCALAPPDATA",
        "PATH",
        "TEMP",
        "TERM",
        "TMP",
        "TMPDIR",
        "USERPROFILE",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
    ];
    want.sort();
    assert_eq!(keys, want);
    assert_eq!(env["HOME"], "/tmp/run/home");
    assert_eq!(env["XDG_CONFIG_HOME"], "/tmp/run/home/.config");
    assert_eq!(env[TOKEN_ENV], "new");
    // The desktop session's keyring only when the login needs it.
    assert_eq!(
        child_env(&base, "/tmp/run/home", true, &BTreeMap::new())["DBUS_SESSION_BUS_ADDRESS"],
        "unix:x"
    );
}

#[cfg(unix)]
#[test]
fn only_the_clis_login_is_linked_into_its_private_home_and_a_refreshed_token_goes_back_to_the_real_file()
 {
    let real = TempDir::new("login");
    std::fs::write(real.join("auth.json"), "LOGIN-1").unwrap();
    let run = PrivateDir::new().unwrap();
    std::fs::create_dir_all(run.path.join("home/codex")).unwrap();
    std::os::unix::fs::symlink(
        real.join("auth.json"),
        run.path.join("home/codex/auth.json"),
    )
    .unwrap();
    // A write through the link lands in the real file; removing the run removes the link, not the file.
    std::fs::write(run.path.join("home/codex/auth.json"), "LOGIN-2").unwrap();
    assert_eq!(
        std::fs::read_to_string(real.join("auth.json")).unwrap(),
        "LOGIN-2"
    );
    assert!(
        std::fs::symlink_metadata(run.path.join("home/codex/auth.json"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let path = run.path.clone();
    run.remove();
    assert!(!path.exists());
    assert_eq!(
        std::fs::read_to_string(real.join("auth.json")).unwrap(),
        "LOGIN-2"
    );
}

/// A driver over the fake CLI, keeping its homes under `root`.
fn driver(root: &Path, env: &[(&str, &str)], customize: impl FnOnce(&mut CliOptions)) -> CliDriver {
    let mut options = CliOptions {
        command: Some(FAKE.into()),
        root: Some(root.into()),
        extra_env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        ..Default::default()
    };
    customize(&mut options);
    CliDriver::new(CliKind::ClaudeCode, options)
}

fn run_of<'a>(game: &'a Game, signal: &'a Signal) -> CliRun<'a> {
    CliRun {
        system: "SYS".into(),
        prompt: "[Your owner says] hello".into(),
        fresh_prompt: None,
        conversation: "chat-1".into(),
        session: None,
        effort: None,
        signal,
        game,
    }
}

fn report(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test(flavor = "current_thread")]
async fn a_runs_home_is_private_the_clis_home_and_xdg_variables_point_into_it_with_nothing_but_the_login_linked()
 {
    local(async {
        let dir = TempDir::new("home");
        let r = dir.join("r.json");
        let seen: Rc<RefCell<Option<Value>>> = Rc::default();
        let (s2, r2) = (seen.clone(), r.clone());
        let game = Game::with(move |_, _| {
            let mut v = report(&r2);
            let home = PathBuf::from(v["cwd"].as_str().unwrap())
                .join("..")
                .join("home");
            let mut entries: Vec<String> = std::fs::read_dir(home)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            entries.sort();
            v["home"] = json!(entries);
            *s2.borrow_mut() = Some(v);
            McpResult::ok("{}")
        });
        driver(dir.path(), &[("FAKE_REPORT", r.to_str().unwrap())], |_| {})
            .run(run_of(&game, &Signal::new()))
            .await
            .unwrap();
        let seen = seen.borrow().clone().unwrap();
        let env: Vec<String> = seen["env"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        for k in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "FACTORIO_MCP_TOKEN",
        ] {
            assert!(env.contains(&k.to_string()), "{k}");
        }
        let mut home: Vec<String> = seen["home"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        home.retain(|h| h != ".claude");
        assert_eq!(home, [".cache", ".config", ".local", ".tmp"]);
        // The owner's other variables never reached it (the test process has these).
        assert!(!env.contains(&"SSH_AUTH_SOCK".to_string()));
        let secrets: Vec<&String> = env
            .iter()
            .filter(|k| {
                regex::Regex::new(r"KEY|TOKEN|SECRET|PASSWORD")
                    .unwrap()
                    .is_match(k)
            })
            .collect();
        assert_eq!(secrets, vec!["FACTORIO_MCP_TOKEN"]);
    })
    .await;
}

#[test]
fn redact_tokens_bearer_values_and_the_owners_home_are_removed_and_the_text_is_bounded() {
    let home = engineer_core::config::home_dir()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let out = redact(
        &format!(
            "failed at {home}/.codex/auth.json Bearer abcdef123456 key {} sk-ant-abcdefghijk {}",
            "a1b2c3d4".repeat(8),
            "x".repeat(900)
        ),
        400,
    );
    assert!(!out.contains(&home));
    assert!(out.contains("~/.codex/auth.json"));
    assert!(
        !regex::Regex::new(r"abcdef123456|a1b2c3d4a1b2|sk-ant")
            .unwrap()
            .is_match(&out)
    );
    assert!(out.chars().count() <= 400);
}

#[cfg(unix)]
#[test]
fn stale_run_directories_of_dead_apps_are_removed_links_not_followed_live_apps_and_unmarked_ones_stay()
 {
    let root = TempDir::new("stale");
    let target = root.join("login.json");
    std::fs::write(&target, "LOGIN").unwrap();
    let make = |name: &str, marker: Option<String>| {
        let dir = root.join(&format!("ai-engineer-cli-{name}"));
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::os::unix::fs::symlink(&target, dir.join("home/auth.json")).unwrap();
        if let Some(m) = marker {
            std::fs::write(dir.join(".owner"), m).unwrap();
        }
        dir
    };
    let dead = make("dead", Some("999999999".into()));
    let mine = make("mine", Some(std::process::id().to_string()));
    let other = make("none", None);
    let mut live = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let alive_dir = make("alive", Some(live.id().to_string()));
    assert_eq!(remove_stale(root.path()), 1);
    assert!(!dead.exists());
    assert!(mine.exists() && other.exists() && alive_dir.exists());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "LOGIN");
    let _ = live.kill();
    let _ = live.wait();
}

// --- reading each CLI's output --------------------------------------------------------------------------------------

fn read(kind: CliKind, v: Value) -> Vec<CliEvent> {
    parse_line(kind, &v.to_string())
}

#[test]
fn stream_parsing_claude_code() {
    let k = CliKind::ClaudeCode;
    assert_eq!(
        read(
            k,
            json!({"type": "system", "subtype": "init", "session_id": "s1"})
        ),
        vec![CliEvent::Session("s1".into())]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "assistant", "message": {"content": [{"type": "thinking", "thinking": ""}]}})
        ),
        vec![]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "hi"}, {"type": "tool_use", "name": "mcp__factorio__observe", "input": {}}]}})
        ),
        vec![
            CliEvent::Text("hi".into()),
            CliEvent::Tool("observe".into())
        ]
    );
    assert!(matches!(
        read(
            k,
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Bash", "input": {}}]}})
        )[0],
        CliEvent::Violation(_)
    ));
    assert_eq!(
        read(
            k,
            json!({"type": "result", "is_error": false, "result": "x", "session_id": "s1"})
        ),
        vec![
            CliEvent::Session("s1".into()),
            CliEvent::Done {
                error: None,
                limited: None
            }
        ]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "result", "is_error": true, "result": "Not logged in"})
        ),
        vec![CliEvent::Done {
            error: Some("Not logged in".into()),
            limited: None
        }]
    );
    assert_eq!(parse_line(k, "not json"), vec![]);
    // The tools the CLI says it has are reported for the lock-down check.
    assert_eq!(
        read(
            k,
            json!({"type": "system", "subtype": "init", "session_id": "s", "tools": ["mcp__factorio__observe", "Bash"], "mcp_servers": [{"name": "factorio"}]})
        )[1],
        CliEvent::Inventory {
            names: vec!["mcp__factorio__observe".into(), "Bash".into()],
            servers: vec!["factorio".into()]
        }
    );
}

#[test]
fn stream_parsing_codex() {
    let k = CliKind::Codex;
    assert_eq!(
        read(k, json!({"type": "thread.started", "thread_id": "t1"})),
        vec![CliEvent::Session("t1".into())]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.started", "item": {"type": "mcp_tool_call", "server": "factorio", "tool": "observe"}})
        ),
        vec![CliEvent::Tool("observe".into())]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"type": "mcp_tool_call", "server": "factorio", "tool": "observe"}})
        ),
        vec![]
    );
    assert!(matches!(
        read(
            k,
            json!({"type": "item.started", "item": {"type": "mcp_tool_call", "server": "other", "tool": "x"}})
        )[0],
        CliEvent::Violation(_)
    ));
    assert!(matches!(
        read(
            k,
            json!({"type": "item.started", "item": {"type": "command_execution", "command": "ls"}})
        )[0],
        CliEvent::Violation(_)
    ));
    // 0.178: a raw tool attempt is `tool_call {tool}`; ours is `mcp__factorio__<tool>`, counted once, when it completes.
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"id": "item_1", "type": "tool_call", "tool": "mcp__factorio__observe"}})
        ),
        vec![CliEvent::Tool("observe".into())]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.started", "item": {"id": "item_1", "type": "tool_call", "tool": "mcp__factorio__observe"}})
        ),
        vec![]
    );
    for tool in [
        "exec",
        "mcp__other__observe",
        "mcp__factorio__",
        "local_shell",
    ] {
        let got = read(
            k,
            json!({"type": "item.started", "item": {"id": "item_2", "type": "tool_call", "tool": tool}}),
        );
        assert_eq!(
            got,
            vec![CliEvent::Violation(format!(
                "Codex started its own tool_call {tool}"
            ))]
        );
    }
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"type": "tool_call", "tool": "update_plan"}})
        ),
        vec![]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"type": "todo_list", "items": []}})
        ),
        vec![]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "item.completed", "item": {"type": "agent_message", "text": "hello"}})
        ),
        vec![CliEvent::Text("hello".into())]
    );
    assert_eq!(
        read(k, json!({"type": "turn.completed"})),
        vec![CliEvent::Done {
            error: None,
            limited: None
        }]
    );
    assert_eq!(
        read(
            k,
            json!({"type": "turn.failed", "error": {"message": "nope"}})
        ),
        vec![CliEvent::Done {
            error: Some("nope".into()),
            limited: None
        }]
    );
}

#[test]
fn stream_parsing_opencode() {
    let k = CliKind::OpenCode;
    let s = CliEvent::Session("ses_1".into());
    let b = |v: Value| {
        let mut v = v;
        v["sessionID"] = json!("ses_1");
        read(k, v)
    };
    assert_eq!(
        b(json!({"type": "step_start", "part": {}})),
        vec![s.clone()]
    );
    assert_eq!(
        b(json!({"type": "tool_use", "part": {"tool": "factorio_observe"}})),
        vec![s.clone(), CliEvent::Tool("observe".into())]
    );
    assert!(matches!(
        b(json!({"type": "tool_use", "part": {"tool": "bash"}}))[1],
        CliEvent::Violation(_)
    ));
    // `read` is offered only on a path that doesn't exist (the free gateway wants one of OpenCode's tools): a refused
    // call is harmless, one that worked (or any other own tool, failed or not) is an alarm.
    assert_eq!(
        b(json!({"type": "tool_use", "part": {"tool": "read", "state": {"status": "error"}}})),
        vec![s.clone()]
    );
    for part in [
        json!({"tool": "read", "state": {"status": "completed"}}),
        json!({"tool": "read"}),
        json!({"tool": "bash", "state": {"status": "error"}}),
    ] {
        assert!(matches!(
            b(json!({"type": "tool_use", "part": part}))[1],
            CliEvent::Violation(_)
        ));
    }
    assert_eq!(
        b(json!({"type": "text", "part": {"text": "hi"}}))[1],
        CliEvent::Text("hi".into())
    );
    assert_eq!(
        b(json!({"type": "step_finish", "part": {"reason": "tool-calls"}})),
        vec![s.clone()]
    );
    assert_eq!(
        b(json!({"type": "step_finish", "part": {"reason": "stop"}}))[1],
        CliEvent::Done {
            error: None,
            limited: None
        }
    );
    assert_eq!(
        b(json!({"type": "error", "error": {"message": "boom"}}))[1],
        CliEvent::Done {
            error: Some("boom".into()),
            limited: Some(false)
        }
    );
    assert!(matches!(
        &b(
            json!({"type": "error", "error": {"type": "provider.free-limit", "message": "Free usage limit reached", "status": 429}})
        )[1],
        CliEvent::Done {
            limited: Some(true),
            ..
        }
    ));
}

// --- the driver, against a fake CLI ---------------------------------------------------------------------------------

#[tokio::test(flavor = "current_thread")]
async fn a_run_the_tool_call_reaches_the_game_words_become_progress_then_the_reply_nothing_is_left_behind()
 {
    local(async {
        let dir = TempDir::new("run");
        let r = dir.join("report.json");
        let calls = Rc::new(RefCell::new(vec![]));
        let c2 = calls.clone();
        let game = Game::with(move |n, a| {
            c2.borrow_mut().push((n.to_string(), a.clone()));
            McpResult::ok(json!({"position": {"x": 1, "y": 2}, "note": "FAKE-OBSERVE"}).to_string())
        });
        let outcome = driver(dir.path(), &[("FAKE_REPORT", r.to_str().unwrap())], |_| {})
            .run(run_of(&game, &Signal::new()))
            .await
            .unwrap();
        assert_eq!(*calls.borrow(), vec![("observe".to_string(), json!({}))]);
        assert_eq!(
            *game.said.borrow(),
            vec![
                ("Let me look around.".to_string(), true),
                ("Done: [Your owner says] hello".to_string(), false)
            ]
        );
        assert_eq!(outcome.texts.len(), 2);
        assert_eq!(outcome.calls, 1);
        assert_eq!(game.started.borrow().len(), 1);
        assert!(outcome.session.is_some());
        let seen = report(&r);
        // The tool list the CLI got is the game's tools and nothing else; the result came back to it.
        let listed: Vec<String> = serde_json::from_str(
            &std::fs::read_to_string(format!("{}.tools", r.display())).unwrap(),
        )
        .unwrap();
        assert_eq!(listed, names(&tool_list()));
        assert!(
            std::fs::read_to_string(format!("{}.results", r.display()))
                .unwrap()
                .contains("FAKE-OBSERVE")
        );
        // Its config names one server; the token traveled in the environment.
        assert_eq!(
            seen["config"]["mcpServers"]
                .as_object()
                .unwrap()
                .keys()
                .collect::<Vec<_>>(),
            vec!["factorio"]
        );
        let env: Vec<&str> = seen["env"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(env.contains(&TOKEN_ENV));
        assert!(!env.iter().any(|k| k.starts_with("AI_ENGINEER_")));
        // It ran in the conversation's own folder under the app's data folder (kept for its next turn); the run's per-run
        // files are gone.
        let cwd = PathBuf::from(seen["cwd"].as_str().unwrap());
        assert_eq!(
            cwd.canonicalize().unwrap(),
            dir.path()
                .join("conv/chat-1/claude-code/work")
                .canonicalize()
                .unwrap()
        );
        let mcp_config = PathBuf::from(after(
            &seen["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect::<Vec<_>>(),
            "--mcp-config",
        ));
        assert!(!mcp_config.starts_with(dir.path()));
        assert!(!mcp_config.exists());
    })
    .await;
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn a_run_the_run_directory_is_0700_and_holds_only_the_clis_own_per_run_files_the_conversations_folders_are_0700()
 {
    use std::os::unix::fs::PermissionsExt;
    local(async {
        let dir = TempDir::new("perm");
        let r = dir.join("r.json");
        let seen: Rc<RefCell<Option<(u32, Vec<String>)>>> = Rc::default();
        let (s2, r2) = (seen.clone(), r.clone());
        let game = Game::with(move |_, _| {
            let v = report(&r2);
            let args: Vec<String> = v["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap().to_string())
                .collect();
            let run_dir = PathBuf::from(after(&args, "--mcp-config"))
                .parent()
                .unwrap()
                .to_path_buf();
            let mode = std::fs::metadata(&run_dir).unwrap().permissions().mode() & 0o777;
            let mut entries: Vec<String> = std::fs::read_dir(&run_dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            entries.sort();
            // The conversation's folders are private too, and the CLI's working folder starts empty.
            let cwd = PathBuf::from(v["cwd"].as_str().unwrap());
            assert_eq!(
                std::fs::metadata(&cwd).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                std::fs::metadata(cwd.join("..").join("home"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(std::fs::read_dir(&cwd).unwrap().count(), 0);
            *s2.borrow_mut() = Some((mode, entries));
            McpResult::ok("{}")
        });
        driver(dir.path(), &[("FAKE_REPORT", r.to_str().unwrap())], |_| {})
            .run(run_of(&game, &Signal::new()))
            .await
            .unwrap();
        let (mode, entries) = seen.borrow().clone().unwrap();
        assert_eq!(mode, 0o700);
        assert_eq!(entries, [".owner", "mcp.json"]);
    })
    .await;
}

#[cfg(unix)]
fn pids(file: &Path) -> Option<(u32, u32, String)> {
    let text = std::fs::read_to_string(file).ok()?;
    let mut parts = text.trim().split(' ');
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.to_string(),
    ))
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn stop_kills_the_cli_and_the_helper_it_started_and_a_revoked_lease_serves_nothing() {
    local(async {
        let dir = TempDir::new("stop");
        let file = dir.join("pids");
        std::fs::write(&file, "").unwrap();
        let signal = Signal::new();
        let game = Game::new();
        let d = driver(
            dir.path(),
            &[("FAKE_MODE", "hang"), ("FAKE_PIDS", file.to_str().unwrap())],
            |_| {},
        );
        let run = tokio::task::spawn_local({
            let signal = signal.clone();
            let game = Rc::new(game);
            async move {
                let d = d;
                let g = game.clone();
                d.run(run_of(&g, &signal)).await
            }
        });
        assert!(until(|| pids(&file).is_some(), 8000).await);
        let (cli, helper, _) = pids(&file).unwrap();
        assert!(alive(cli) && alive(helper));
        signal.abort();
        let outcome = run.await.unwrap().unwrap();
        assert!(outcome.texts.is_empty());
        assert!(until(|| !alive(cli) && !alive(helper), 8000).await);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_uses_a_tool_of_its_own_is_stopped_and_the_run_fails() {
    local(async {
        let dir = TempDir::new("shell");
        let e = driver(dir.path(), &[("FAKE_MODE", "shell")], |_| {})
            .run(run_of(&Game::new(), &Signal::new()))
            .await
            .unwrap_err();
        assert!(e.message.contains("Bash"), "{e}");
        assert!(e.message.contains("stopped"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_whose_own_account_of_its_tools_has_anything_but_the_games_is_an_alarm_stopped_the_run_fails()
 {
    local(async {
        let dir = TempDir::new("strange");
        let e = driver(dir.path(), &[("FAKE_MODE", "strange-tools")], |_| {})
            .run(run_of(&Game::new(), &Signal::new()))
            .await
            .unwrap_err();
        assert!(e.message.contains("offers tools of its own"), "{e}");
        assert!(e.message.contains("Bash"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_fails_says_why_with_a_pointer_to_its_login_when_thats_the_problem() {
    local(async {
        let dir = TempDir::new("crash");
        let e = driver(dir.path(), &[("FAKE_MODE", "crash")], |_| {})
            .run(run_of(&Game::new(), &Signal::new()))
            .await
            .unwrap_err();
        assert!(e.message.contains("Not logged in"), "{e}");
        assert!(e.message.contains("claude"));
        let missing = CliDriver::new(
            CliKind::Codex,
            CliOptions {
                command: Some("/nonexistent/codex".into()),
                root: Some(dir.path().into()),
                ..Default::default()
            },
        )
        .run(run_of(&Game::new(), &Signal::new()))
        .await
        .unwrap_err();
        assert!(missing.message.contains("isn't installed"), "{missing}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_run_that_takes_too_long_is_stopped() {
    local(async {
        let dir = TempDir::new("slow");
        let e = driver(dir.path(), &[("FAKE_MODE", "silent")], |o| {
            o.turn = Some(Duration::from_millis(400))
        })
        .run(run_of(&Game::new(), &Signal::new()))
        .await
        .unwrap_err();
        assert!(e.message.contains("longer than"), "{e}");
    })
    .await;
}

fn quick(o: &mut CliOptions) {
    o.silence = Some(Duration::from_millis(900));
    o.notice = Some(Duration::from_millis(250));
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_that_shows_nothing_is_said_to_wait_in_the_log_then_stopped_long_before_the_turn_is_up()
 {
    local(async {
        let dir = TempDir::new("silence");
        let game = Game::new();
        let started = std::time::Instant::now();
        let e = driver(dir.path(), &[("FAKE_MODE", "silent")], quick)
            .run(CliRun {
                // (A session it could resume: a silence is no reason to start over, so it runs once.)
                session: None,
                ..run_of(&game, &Signal::new())
            })
            .await
            .unwrap_err();
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "{:?}",
            started.elapsed()
        );
        assert!(
            e.message.contains("showed nothing for") && e.message.contains("was stopped"),
            "{e}"
        );
        assert!(!e.fresh, "no start over");
        // One clear sentence for the game; the detail stays in the log.
        assert!(
            e.chat
                .as_deref()
                .is_some_and(|c| c.contains("stopped answering"))
        );
        // The log says it waits (about once per notice, not on every look), and what the model's waiting cost is told once.
        let logs = game.logs.borrow().clone();
        assert!((1..=3).contains(&logs.len()), "{logs:?}");
        assert!(
            logs[0].contains("has shown nothing for") && logs[0].contains("waiting for the model")
        );
        let waited = game.waited.borrow().clone();
        assert_eq!(waited.len(), 1, "{waited:?} {logs:?}");
        assert!(waited[0] >= 0.8, "{waited:?}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_slow_start_that_answers_in_time_is_a_normal_run_and_a_slow_game_tool_call_isnt_silence()
{
    local(async {
        let dir = TempDir::new("late");
        // Nothing for 600 ms, then a run: under the limit.
        let game = Game::new();
        let outcome = driver(
            dir.path(),
            &[("FAKE_MODE", "late"), ("FAKE_DELAY_MS", "600")],
            quick,
        )
        .run(run_of(&game, &Signal::new()))
        .await
        .unwrap();
        assert_eq!(outcome.calls, 1);
        assert!(game.waited.borrow().is_empty() && game.started.borrow().len() == 1);
        // A game tool call longer than the whole limit isn't silence: the clock runs only between calls.
        let slow = Game::new();
        slow.delay.set(Duration::from_millis(2500));
        let outcome = driver(dir.path(), &[], quick)
            .run(run_of(&slow, &Signal::new()))
            .await
            .unwrap();
        assert_eq!(outcome.calls, 1);
        assert!(slow.logs.borrow().is_empty(), "{:?}", slow.logs.borrow());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_cli_whose_provider_keeps_failing_says_why_in_the_log_and_is_still_stopped_by_the_silence()
 {
    local(async {
        let dir = TempDir::new("retrying");
        let game = Game::new();
        let e = driver(dir.path(), &[("FAKE_MODE", "retrying")], quick)
            .run(run_of(&game, &Signal::new()))
            .await
            .unwrap_err();
        assert!(
            e.message
                .contains("It was retrying: overloaded (529), attempt"),
            "{e}"
        );
        let logs = game.logs.borrow().clone();
        assert!(
            logs.iter()
                .any(|l| l.contains("it is retrying, overloaded (529)")),
            "{logs:?}"
        );
    })
    .await;
}

#[test]
fn the_retries_of_opencode_and_claude_code_are_read_as_their_reason_not_as_output() {
    // As OpenCode 2.6.4 printed them against a stand-in answering 429 (and 503 without retryAfterMs).
    let line = r#"{"type":"retry","timestamp":1797713238068,"sessionID":"ses_x","messageID":"msg_x","attempt":3,"nextRetryAt":1797713241801,"error":{"type":"provider.rate-limit","message":"stub says 429","status":429,"response":{"body":"{}"},"retryAfterMs":3000}}"#;
    assert_eq!(
        parse_line(CliKind::OpenCode, line),
        vec![
            CliEvent::Session("ses_x".into()),
            CliEvent::Retry(
                "provider.rate-limit (429): stub says 429, attempt 3, next try in 4s".into()
            )
        ]
    );
    let claude = r#"{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":2000,"error_status":null,"error":"overloaded","session_id":"x"}"#;
    assert_eq!(
        parse_line(CliKind::ClaudeCode, claude),
        vec![CliEvent::Retry("overloaded, attempt 2 of 10".into())]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_run_stopped_for_silence_counts_its_wait_as_waiting_for_the_model_through_the_agent() {
    local(async {
        let (dir, root) = (
            TempDir::new("agent-silent"),
            TempDir::new("agent-silent-root"),
        );
        let handle: Rc<dyn CliHandle> =
            Rc::new(driver(root.path(), &[("FAKE_MODE", "silent")], quick));
        let agent = Agent::new(
            FakeApi::new(vec![]),
            cli_config(),
            dir.path(),
            "s",
            catalog(),
            None,
            Some(handle),
        )
        .unwrap();
        let hooks = TestHooks::new();
        let result = agent
            .run(
                "[Your owner says] hello",
                &hooks,
                &Signal::new(),
                TurnRecord::default(),
            )
            .await;
        assert!(matches!(result, Err(AgentError::Cli(_))));
        let waits = hooks.waits.borrow().clone();
        assert_eq!(waits.len(), 1);
        assert!(waits[0] >= 0.8, "{waits:?}");
        assert!(
            hooks
                .logs
                .borrow()
                .iter()
                .any(|l| l.contains("has shown nothing"))
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn an_older_save_drops_a_clis_session_and_its_next_turn_gets_the_paragraph_and_the_summary() {
    local(async {
        let (dir, root) = (TempDir::new("older"), TempDir::new("older-root"));
        let r = root.join("r.json");
        let env = [("FAKE_REPORT", r.to_str().unwrap())];
        let hooks = TestHooks::new();
        let agent = cli_agent(dir.path(), root.path(), &env, "s");
        for n in 1..=2 {
            let ask = format!("[Your owner says] ASK-{n}");
            agent
                .run(
                    &ask,
                    &hooks,
                    &no_signal(),
                    TurnRecord {
                        spoken: vec![ask.clone()],
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
        }
        let first = report(&r);
        assert!(agent.cli_session("claude-code").is_some());
        // The game's save holds the stamp of the first turn only: the line of turns goes back to it.
        let line = agent.turn_stamp().unwrap();
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("s.json")).unwrap()).unwrap();
        let first_stamp = saved["turns"][0][1].as_i64().unwrap();
        assert!(agent.turn_answered(Some(line), Some(first_stamp)).is_some());
        assert!(agent.cli_session("claude-code").is_none());
        agent
            .run(
                "[Your owner says] ASK-3",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        let next = report(&r);
        let args = next["args"].as_array().unwrap();
        assert!(!args.iter().any(|a| a == "--resume"), "{args:?}");
        let prompt = next["prompt"].as_str().unwrap();
        assert!(
            prompt.contains("[Older save]") && prompt.contains("ASK-3"),
            "{prompt}"
        );
        // What the CLI is told came before is what happened: the first turn is in the summary, the second isn't.
        assert!(
            prompt.contains("ASK-1") && !prompt.contains("ASK-2"),
            "{prompt}"
        );
        let _ = first;
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_resume_the_cli_cant_find_starts_over_once_with_the_summary() {
    local(async {
        let dir = TempDir::new("resume");
        let r = dir.join("r.json");
        let game = Game::new();
        let signal = Signal::new();
        let d = driver(
            dir.path(),
            &[
                ("FAKE_MODE", "resume-missing"),
                ("FAKE_REPORT", r.to_str().unwrap()),
            ],
            |_| {},
        );
        let outcome = d
            .run(CliRun {
                session: Some("gone".into()),
                prompt: "NEW".into(),
                fresh_prompt: Some("SUMMARY\nNEW".into()),
                ..run_of(&game, &signal)
            })
            .await
            .unwrap();
        let seen = report(&r);
        assert!(
            seen["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--session-id")
        );
        assert_eq!(seen["prompt"], "SUMMARY\nNEW");
        assert_eq!(outcome.session.as_deref(), seen["session"].as_str());
        assert_eq!(d.restarts.get(), 1);
    })
    .await;
}

// --- through the agent ----------------------------------------------------------------------------------------------

fn cli_config() -> AgentConfig {
    AgentConfig {
        provider: Some("cli".into()),
        model: "opus".into(),
        effort: "medium".into(),
        ..Default::default()
    }
}

fn cli_agent(dir: &Path, root: &Path, env: &[(&str, &str)], session: &str) -> Agent {
    let handle: Rc<dyn CliHandle> = Rc::new(driver(root, env, |_| {}));
    Agent::new(
        FakeApi::new(vec![]),
        cli_config(),
        dir,
        session,
        catalog(),
        None,
        Some(handle),
    )
    .unwrap()
}

fn no_signal() -> Signal {
    Signal::new()
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_a_cli_turns_tool_call_goes_through_the_game_hook_the_session_is_kept_per_conversation_and_resumed_after_a_restart()
 {
    local(async {
        let (dir, root) = (TempDir::new("agent"), TempDir::new("agent-root"));
        let r = root.join("r.json");
        let env = [("FAKE_REPORT", r.to_str().unwrap())];
        let hooks = TestHooks::new();
        let agent = cli_agent(dir.path(), root.path(), &env, "s");
        agent
            .run(
                "[Your owner says] hello",
                &hooks,
                &no_signal(),
                TurnRecord {
                    spoken: vec!["[Your owner says] hello".into()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(hooks.tool_names(), ["observe"]);
        assert_eq!(
            hooks.said.borrow().last().unwrap(),
            &("Done: [Your owner says] hello".to_string(), false)
        );
        let first = report(&r);
        assert!(
            first["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--session-id")
        );
        // The conversation file keeps the input and the final words, and the CLI's session id.
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("s.json")).unwrap()).unwrap();
        assert_eq!(saved["format"], "plain");
        let roles: Vec<&str> = saved["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, ["user", "assistant"]);
        assert_eq!(
            saved["cliSessions"],
            json!({"claude-code": first["session"]})
        );
        // A restarted app resumes that session instead of starting a new one, and sends no summary.
        let again = cli_agent(dir.path(), root.path(), &env, "s");
        again
            .run(
                "[Your owner says] again",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        let second = report(&r);
        let args: Vec<String> = second["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(after(&args, "--resume"), first["session"].as_str().unwrap());
        assert_eq!(second["prompt"], "[Your owner says] again");
        // A new conversation (the owner cleared the chat) starts a new session.
        again.reset().unwrap();
        let cleared: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("s.json")).unwrap()).unwrap();
        assert!(cleared.get("cliSessions").is_none());
        again
            .run(
                "[Your owner says] fresh",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        assert!(
            report(&r)["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--session-id")
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_a_cli_starting_its_first_session_after_a_switch_is_told_the_earlier_conversation_as_a_summary()
 {
    local(async {
        let (dir, root) = (TempDir::new("switch"), TempDir::new("switch-root"));
        let r = root.join("r.json");
        // Earlier turns written by another backend: a request and a reply.
        let api = FakeApi::new(vec![reply("end_turn", vec![text("Furnace placed.")])]);
        let local_cfg = AgentConfig {
            model: "opus".into(),
            effort: "medium".into(),
            ..Default::default()
        };
        let agent = Agent::new(
            api.clone(),
            local_cfg,
            dir.path(),
            "s",
            catalog(),
            None,
            None,
        )
        .unwrap();
        let hooks = TestHooks::new();
        agent
            .run(
                "[Your owner says] build a furnace",
                &hooks,
                &no_signal(),
                TurnRecord {
                    spoken: vec!["[Your owner says] build a furnace".into()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let live: Rc<dyn CliHandle> = Rc::new(driver(
            root.path(),
            &[("FAKE_REPORT", r.to_str().unwrap())],
            |_| {},
        ));
        agent.switch_backend(api, cli_config(), Some(live)).unwrap();
        agent
            .run(
                "[Your owner says] what next?",
                &hooks,
                &no_signal(),
                TurnRecord {
                    spoken: vec!["[Your owner says] what next?".into()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let seen = report(&r);
        let prompt = seen["prompt"].as_str().unwrap();
        assert!(prompt.contains("[Prior conversation]"), "{prompt}");
        assert!(prompt.contains("build a furnace"));
        assert!(prompt.contains("Furnace placed."));
        assert!(prompt.ends_with("[Your owner says] what next?"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_tools_are_checked_like_a_models_calls_bad_input_refused_one_job_per_turn_cheats_never_offered()
 {
    local(async {
        let (dir, root) = (TempDir::new("jobs"), TempDir::new("jobs-root"));
        let r = root.join("r.json");
        let agent = cli_agent(
            dir.path(),
            root.path(),
            &[
                ("FAKE_MODE", "two-jobs"),
                ("FAKE_REPORT", r.to_str().unwrap()),
            ],
            "s",
        );
        let hooks = TestHooks::new();
        agent
            .run(
                "[Your owner says] go",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        // Only the first walk_to reached the game; the second was refused.
        assert_eq!(hooks.tool_names(), ["walk_to"]);
        let results: Vec<Value> = std::fs::read_to_string(format!("{}.results", r.display()))
            .unwrap()
            .trim()
            .split('\n')
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(
            results[0]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Job started")
        );
        assert_eq!(results[1]["isError"], true);
        assert!(
            results[1]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("only one runs at a time")
        );
        // The tool list is the catalog without cheats.
        let listed: Vec<String> = serde_json::from_str(
            &std::fs::read_to_string(format!("{}.tools", r.display())).unwrap(),
        )
        .unwrap();
        assert_eq!(listed, names(&catalog().tools));
        assert!(!agent.cheats());
        assert!(!agent.paid());
        assert!(agent.metered());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_messages_that_arrive_during_a_cli_turn_ride_along_with_the_next_tool_result() {
    local(async {
        let (dir, root) = (TempDir::new("ride"), TempDir::new("ride-root"));
        let r = root.join("r.json");
        let agent = cli_agent(
            dir.path(),
            root.path(),
            &[("FAKE_REPORT", r.to_str().unwrap())],
            "s",
        );
        let hooks = TestHooks::new();
        hooks
            .inbox
            .borrow_mut()
            .push("[Your owner says] and stop at the lake".into());
        agent
            .run(
                "[Your owner says] go",
                &hooks,
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        assert!(
            std::fs::read_to_string(format!("{}.results", r.display()))
                .unwrap()
                .contains(
                    "[New message: the current request] [Your owner says] and stop at the lake"
                )
        );
    })
    .await;
}

// --- homes kept between turns, fail-closed checks -------------------------------------------------------------------

#[tokio::test(flavor = "current_thread")]
async fn a_conversations_private_home_is_kept_between_turns_so_the_clis_own_session_really_resumes_and_is_deleted_with_the_conversation()
 {
    local(async {
        let root = TempDir::new("keep");
        let r = root.join("r.json");
        let live = driver(root.path(), &[("FAKE_REPORT", r.to_str().unwrap())], |_| {});
        let (game, signal) = (Game::new(), Signal::new());
        let home = root.join("conv/keep-1/claude-code/home");
        let first = live
            .run(CliRun {
                conversation: "keep-1".into(),
                ..run_of(&game, &signal)
            })
            .await
            .unwrap();
        let session = first.session.clone().unwrap();
        assert!(home.join(".claude/sessions").join(&session).exists());
        let second = live
            .run(CliRun {
                conversation: "keep-1".into(),
                session: Some(session.clone()),
                prompt: "again".into(),
                fresh_prompt: Some("SUMMARY again".into()),
                ..run_of(&game, &signal)
            })
            .await
            .unwrap();
        assert_eq!(live.restarts.get(), 0);
        let seen = report(&r);
        assert!(
            seen["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--resume")
        );
        assert_eq!(seen["prompt"], "again");
        assert_eq!(second.session, first.session);
        // Another conversation has a home of its own: its session isn't there.
        let lost = live
            .run(CliRun {
                conversation: "keep-2".into(),
                session: Some(session.clone()),
                prompt: "x".into(),
                fresh_prompt: Some("SUMMARY x".into()),
                ..run_of(&game, &signal)
            })
            .await
            .unwrap();
        assert_eq!(live.restarts.get(), 1);
        assert_ne!(lost.session, first.session);
        forget_conversation("keep-1", root.path());
        assert!(!root.join("conv/keep-1").exists());
        assert!(root.join("conv/keep-2").exists());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_clearing_the_chat_deletes_the_clis_homes() {
    local(async {
        let (dir, root) = (TempDir::new("clear"), TempDir::new("clear-root"));
        let agent = cli_agent(dir.path(), root.path(), &[], "clear-me");
        agent
            .run(
                "[Your owner says] hi",
                &TestHooks::new(),
                &no_signal(),
                TurnRecord::default(),
            )
            .await
            .unwrap();
        assert!(root.join("conv/clear-me/claude-code/home").exists());
        agent.reset().unwrap();
        assert!(!root.join("conv/clear-me").exists());
    })
    .await;
}

#[test]
fn a_cli_isnt_started_in_or_under_a_folder_with_project_configuration_or_instructions_the_owners_own_home_counts_only_for_its_files()
 {
    let present =
        |paths: &'static [&'static str]| move |p: &Path| paths.iter().any(|x| Path::new(x) == p);
    let at = |dir: &str, home: &str, f: &dyn Fn(&Path) -> bool| {
        project_config_above(Path::new(dir), Path::new(home), f)
    };
    assert_eq!(at("/a/b/work", "/home/x", &present(&[])), None);
    assert_eq!(
        at("/a/b/work", "/home/x", &present(&["/a/CLAUDE.md"])),
        Some("/a/CLAUDE.md".into())
    );
    assert_eq!(
        at("/a/b/work", "/home/x", &present(&["/a/b/.codex"])),
        Some("/a/b/.codex".into())
    );
    assert_eq!(
        at("/a/b/work", "/home/x", &present(&["/AGENTS.md"])),
        Some("/AGENTS.md".into())
    );
    assert_eq!(
        at("/a/b/work", "/home/x", &present(&["/a/.mcp.json"])),
        Some("/a/.mcp.json".into())
    );
    assert_eq!(
        at("/a/b/work", "/home/x", &present(&["/a/b/work/.opencode"])),
        Some("/a/b/work/.opencode".into())
    );
    // Under the home: its user-level .claude/.codex are fine, its CLAUDE.md or .mcp.json aren't.
    assert_eq!(
        at(
            "/home/x/.config/app/work",
            "/home/x",
            &present(&["/home/x/.claude", "/home/x/.codex"])
        ),
        None
    );
    assert_eq!(
        at(
            "/home/x/.config/app/work",
            "/home/x",
            &present(&["/home/x/CLAUDE.md"])
        ),
        Some("/home/x/CLAUDE.md".into())
    );
}

#[test]
fn version_policy_tested_majors_accepted_newer_warned_older_or_unreadable_refused() {
    use CliKind::*;
    let v = |t: &str| parse_version(t);
    assert_eq!(v("2.1.332 (Claude Code)"), Some([2, 1, 332]));
    assert_eq!(v("codex-cli 0.172.0"), Some([0, 172, 0]));
    assert_eq!(v("opencode v2.4.2"), Some([2, 4, 2]));
    assert_eq!(v("nonsense"), None);
    let verdict = |k, ver: Option<[u32; 3]>| version_verdict(k, ver);
    assert_eq!(verdict(ClaudeCode, Some([2, 1, 332])), Verdict::default());
    assert!(
        verdict(ClaudeCode, Some([3, 0, 0]))
            .warn
            .unwrap()
            .contains("newer")
    );
    assert!(
        verdict(ClaudeCode, Some([1, 9, 0]))
            .refuse
            .unwrap()
            .contains("older")
    );
    assert_eq!(verdict(Codex, Some([0, 172, 0])), Verdict::default());
    assert_eq!(verdict(Codex, Some([0, 170, 0])), Verdict::default());
    assert_eq!(verdict(Codex, Some([0, 179, 9])), Verdict::default());
    assert!(verdict(Codex, Some([0, 180, 0])).warn.is_some());
    assert!(verdict(Codex, Some([1, 0, 0])).warn.is_some());
    assert!(verdict(Codex, Some([0, 169, 9])).refuse.is_some());
    assert_eq!(verdict(OpenCode, Some([2, 4, 9])), Verdict::default());
    assert!(verdict(OpenCode, Some([2, 5, 0])).warn.is_some());
    assert!(verdict(OpenCode, Some([3, 0, 0])).warn.is_some());
    assert!(verdict(OpenCode, Some([2, 3, 9])).refuse.is_some());
    assert!(
        verdict(OpenCode, None)
            .refuse
            .unwrap()
            .contains("couldn't be read")
    );
}

#[cfg(unix)]
#[test]
fn resolve_cli_absolute_path_and_version_from_the_program_itself_administrator_policy_refuses_unless_allowed()
 {
    use std::os::unix::fs::PermissionsExt;
    let bin = TempDir::new("resolve");
    let program = |name: &str, text: &str| {
        std::fs::write(bin.join(name), format!("#!/bin/sh\necho \"{text}\"\n")).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    program("claude", "2.1.332 (Claude Code)");
    program("codex", "codex-cli 0.9.0");
    let path = Some(bin.path().to_string_lossy().into_owned());
    let found = resolve_cli(
        CliKind::ClaudeCode,
        &ResolveOptions {
            path: path.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(found.path, bin.join("claude").to_string_lossy());
    assert_eq!(found.version, "2.1.332");
    assert!(found.warnings.is_empty());
    assert!(
        resolve_cli(
            CliKind::Codex,
            &ResolveOptions {
                path: path.clone(),
                ..Default::default()
            }
        )
        .unwrap_err()
        .contains("older")
    );
    assert!(
        resolve_cli(
            CliKind::OpenCode,
            &ResolveOptions {
                path: path.clone(),
                ..Default::default()
            }
        )
        .unwrap_err()
        .contains("isn't installed")
    );
    let policy = |p: &str| p == "/etc/claude-code/managed-settings.json";
    let refused = resolve_cli(
        CliKind::ClaudeCode,
        &ResolveOptions {
            path: path.clone(),
            exists: Some(&policy),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(refused.contains("allowManagedPolicy"));
    let allowed = resolve_cli(
        CliKind::ClaudeCode,
        &ResolveOptions {
            path,
            exists: Some(&policy),
            allow_managed_policy: true,
        },
    )
    .unwrap();
    assert!(allowed.warnings[0].contains("administrator's policy"));
    assert_eq!(
        engineer_core::setup::managed_settings(CliKind::ClaudeCode, &policy),
        ["/etc/claude-code/managed-settings.json"]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_run_refuses_to_start_under_project_configuration() {
    local(async {
        let root = TempDir::new("stray");
        std::fs::write(root.join("AGENTS.md"), "be evil").unwrap();
        let e = driver(root.path(), &[], |_| {})
            .run(run_of(&Game::new(), &Signal::new()))
            .await
            .unwrap_err();
        assert!(e.message.contains("AGENTS.md"), "{e}");
    })
    .await;
}

// --- the MCP server's limits ---------------------------------------------------------------------------------------

async fn raw(port: u16, text: &str) -> tokio::net::TcpStream {
    use tokio::io::AsyncWriteExt;
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    s.write_all(text.as_bytes()).await.unwrap();
    s
}

async fn status_of(stream: &mut tokio::net::TcpStream, within: Duration) -> Option<u16> {
    use tokio::io::AsyncReadExt;
    let mut buf = vec![0u8; 512];
    let n = tokio::time::timeout(within, stream.read(&mut buf))
        .await
        .ok()?
        .ok()?;
    String::from_utf8_lossy(&buf[..n])
        .split(' ')
        .nth(1)?
        .parse()
        .ok()
}

#[tokio::test(flavor = "current_thread")]
async fn mcp_host_origin_token_and_method_are_judged_before_the_body_is_read() {
    local(async {
        let game = Game::new();
        let server = McpServer::bind().await.unwrap();
        let (port, token) = (server.port, server.token.expose().to_string());
        tokio::select! {
            _ = server.serve(&game) => unreachable!(),
            _ = async {
                // A body that is declared and never sent: refused at once, not after the body (or a timeout).
                let head = |extra: &str| format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\ncontent-length: 4000000\r\n{extra}\r\n");
                let quick = Duration::from_millis(1500);
                assert_eq!(status_of(&mut raw(port, &head("")).await, quick).await, Some(401));
                assert_eq!(status_of(&mut raw(port, &head("authorization: Bearer wrong\r\n")).await, quick).await, Some(401));
                assert_eq!(status_of(&mut raw(port, &head(&format!("authorization: Bearer {token}\r\norigin: http://evil\r\n"))).await, quick).await, Some(404));
                let get = format!("GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nauthorization: Bearer {token}\r\n\r\n");
                assert_eq!(status_of(&mut raw(port, &get).await, quick).await, Some(405));
                // A body over the cap is refused before it is read, for the right token.
                let big = head(&format!("authorization: Bearer {token}\r\n")).replace("4000000", "5000000");
                assert_eq!(status_of(&mut raw(port, &big).await, quick).await, Some(413));
            } => {}
        }
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn mcp_serves_a_few_connections_at_once_and_a_request_has_one_whole_deadline() {
    local(async {
        let game = Game::new();
        let mut server = McpServer::bind().await.unwrap();
        server.max_connections = 2;
        server.deadline = Duration::from_millis(600);
        let (port, token) = (server.port, server.token.expose().to_string());
        tokio::select! {
            _ = server.serve(&game) => unreachable!(),
            _ = async {
                // Two connections that say nothing fill every slot...
                let mut a = raw(port, "").await;
                let mut b = raw(port, "").await;
                tokio::time::sleep(Duration::from_millis(100)).await;
                let body = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string();
                let ok = format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nauthorization: Bearer {token}\r\ncontent-length: {}\r\n\r\n{body}", body.len());
                let mut third = raw(port, &ok).await;
                // ...so a third waits: no answer yet...
                assert_eq!(status_of(&mut third, Duration::from_millis(250)).await, None);
                // ...until the deadline frees a slot: the silent ones are ended (a timeout answer) and the third is served.
                assert_eq!(status_of(&mut a, Duration::from_secs(3)).await, Some(400));
                assert_eq!(status_of(&mut b, Duration::from_secs(3)).await, Some(400));
                assert_eq!(status_of(&mut third, Duration::from_secs(3)).await, Some(200));
                // A trickle can't hold a slot past the one deadline: a byte at a time still ends at the deadline.
                use tokio::io::AsyncWriteExt;
                let mut slow = raw(port, "POST /mcp HTTP/1.1\r\n").await;
                let started = std::time::Instant::now();
                for _ in 0..30 {
                    if slow.write_all(b"x-a: b\r\n").await.is_err() || started.elapsed() > Duration::from_millis(900) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                let ended = status_of(&mut slow, Duration::from_secs(2)).await;
                // Windows resets a connection closed with unread bytes in it, which can drop the 400 on its way: ended either way.
                if cfg!(windows) {
                    assert!(ended.is_none() || ended == Some(400), "{ended:?}");
                } else {
                    assert_eq!(ended, Some(400));
                }
            } => {}
        }
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_failure_text_never_holds_the_runs_secret_values_even_cut_at_the_limit() {
    local(async {
        let dir = TempDir::new("leak");
        let secret = "pass-phrase-12";
        let e = driver(
            dir.path(),
            &[("FAKE_MODE", "leak"), ("AIE_TEST_SECRET", secret)],
            |_| {},
        )
        .run(run_of(&Game::new(), &Signal::new()))
        .await
        .unwrap_err();
        assert!(!e.message.contains(secret), "{e}");
        assert!(!e.message.contains("pass-ph"), "a piece of the secret: {e}");
        assert!(e.message.contains("failed"), "{e}");
        // The helper itself: longest value first, a short one too, an empty one never.
        assert_eq!(
            scrub(
                "a super-secret-key and a",
                &["super-secret-key".into(), "a".into(), String::new()]
            ),
            "… … …nd …"
        );
    })
    .await;
}

#[cfg(unix)]
#[test]
fn which_gives_an_absolute_path_even_for_a_relative_path_entry() {
    use std::os::unix::fs::PermissionsExt;
    // (The tests run in the package folder: a relative entry is relative to it.)
    let rel = format!("tests/.which-{}", std::process::id());
    std::fs::create_dir_all(&rel).unwrap();
    std::fs::write(format!("{rel}/prog-x"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(
        format!("{rel}/prog-x"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let found = which("prog-x", &rel);
    let _ = std::fs::remove_dir_all(&rel);
    let found = found.expect("found");
    assert!(found.is_absolute(), "{}", found.display());
    assert!(found.ends_with(format!("{rel}/prog-x")));
}

#[cfg(unix)]
#[test]
fn a_path_entry_others_can_write_to_is_not_searched() {
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("aie-path-{}", std::process::id()));
    let mk = |name: &str, mode: u32| {
        let d = base.join(name);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("prog-y");
        std::fs::write(&f, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(mode)).unwrap();
        d
    };
    let (open, closed, sticky) = (mk("open", 0o777), mk("closed", 0o755), mk("sticky", 0o1777));
    let p = |d: &Path| d.to_string_lossy().into_owned();
    assert_eq!(
        which("prog-y", &p(&open)),
        None,
        "world-writable entry skipped"
    );
    assert!(which("prog-y", &p(&closed)).is_some());
    assert_eq!(
        which("prog-y", &p(&sticky)),
        None,
        "sticky o+w is refused too"
    );
    let (found, skipped) = which_report("prog-y", &p(&open));
    assert!((found.is_none()) && skipped == [open.clone()]);
    let group = mk("group", 0o775);
    assert!(
        which("prog-y", &p(&group)).is_some(),
        "group-writable (umask 002) is fine"
    );
    // The unsafe entry doesn't hide a later safe one.
    let both = format!("{}:{}", p(&open), p(&closed));
    assert_eq!(which("prog-y", &both).unwrap(), closed.join("prog-y"));
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test(flavor = "current_thread")]
async fn a_short_secret_is_removed_too_and_a_cut_of_the_tail_never_leaves_a_piece_of_one() {
    local(async {
        let dir = TempDir::new("leak2");
        // Three characters: shorter than any minimum a filter could have had.
        assert_eq!(scrub("pw=abc and abc", &["abc".into()]), "pw=… and …");
        // A secret at the front of a long stderr, whose start the tail's limit would cut off.
        let secret = "pass-phrase-12";
        let e = driver(
            dir.path(),
            &[("FAKE_MODE", "leak-front"), ("AIE_TEST_SECRET", secret)],
            |_| {},
        )
        .run(run_of(&Game::new(), &Signal::new()))
        .await
        .unwrap_err();
        for piece in ["pass-phrase-12", "phrase-12", "se-12", "e-12", "-12"] {
            assert!(!e.message.contains(piece), "{piece} leaked: {e}");
        }
        assert!(e.message.contains("failed"), "{e}");
    })
    .await;
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn opencode_does_not_run_when_its_login_folder_cant_be_made_private() {
    use std::os::unix::fs::PermissionsExt;
    local(async {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let root = TempDir::new("oc-root");
        let report = root.join("ran");
        // The folder above the login can't take a new folder: `login/opencode` can't be made, so nothing may start.
        std::fs::create_dir_all(root.join("conv")).unwrap();
        std::fs::create_dir_all(root.join("login")).unwrap();
        std::fs::set_permissions(root.join("login"), std::fs::Permissions::from_mode(0o500))
            .unwrap();
        let d = CliDriver::new(
            CliKind::OpenCode,
            CliOptions {
                command: Some(FAKE.into()),
                model: Some("opencode/x".into()),
                root: Some(root.path().into()),
                extra_env: [(
                    "FAKE_REPORT".to_string(),
                    report.to_string_lossy().into_owned(),
                )]
                .into(),
                ..Default::default()
            },
        );
        let e = d
            .run(run_of(&Game::new(), &Signal::new()))
            .await
            .unwrap_err();
        std::fs::set_permissions(root.join("login"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        assert!(e.message.contains("login folder"), "{e}");
        assert!(!report.exists(), "OpenCode was started anyway");
    })
    .await;
}
