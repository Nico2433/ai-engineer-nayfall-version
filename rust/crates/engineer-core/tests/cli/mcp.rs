//! The MCP server: who it serves, what it lists and its limits.
use super::*;

// --- the MCP server -------------------------------------------------------------------------------------------------

pub(super) async fn post(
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

pub(super) async fn with_server<F: std::future::Future<Output = ()>>(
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

pub(super) struct Failing;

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

// --- the MCP server's limits ---------------------------------------------------------------------------------------

pub(super) async fn raw(port: u16, text: &str) -> tokio::net::TcpStream {
    use tokio::io::AsyncWriteExt;
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    s.write_all(text.as_bytes()).await.unwrap();
    s
}

pub(super) async fn status_of(stream: &mut tokio::net::TcpStream, within: Duration) -> Option<u16> {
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
