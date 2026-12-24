//! The game's tools as a local MCP server (streamable HTTP, JSON replies), for the coding CLIs (Claude Code, Codex,
//! OpenCode). One server serves one CLI run: bound to 127.0.0.1 on a random port, it answers only requests carrying the
//! run's bearer token, and it exists only while the run's future is being driven (when the run ends the port closes and
//! the token is worthless). Nothing is ever written into a CLI's own settings: each run is handed its address and token
//! through flags and environment (see backends.rs).
use crate::secret::Secret;
use crate::wire;
use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// What a tool call returns to the CLI.
#[derive(Clone, Debug, PartialEq)]
pub struct McpResult {
    pub text: String,
    pub is_error: bool,
}

impl McpResult {
    pub fn ok(text: impl Into<String>) -> McpResult {
        McpResult {
            text: text.into(),
            is_error: false,
        }
    }
    pub fn error(text: impl Into<String>) -> McpResult {
        McpResult {
            text: text.into(),
            is_error: true,
        }
    }
}

/// What one run serves: the tools it lists (`name`, `description`, `input_schema`) and what a call does.
#[async_trait(?Send)]
pub trait Tools {
    fn tools(&self) -> Vec<Value>;
    /// Err: the game didn't respond (the CLI gets an error result, the server carries on).
    async fn call(&self, name: &str, args: &Value) -> Result<McpResult, String>;
}

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_HEAD: usize = 32 * 1024;
const MAX_BODY: usize = 4 * 1024 * 1024;
const REQUEST_DEADLINE: Duration = Duration::from_secs(30);
const MAX_CONNECTIONS: usize = 4;

pub struct McpServer {
    listener: TcpListener,
    pub port: u16,
    /// The bearer token of this run (64 hex characters).
    pub token: Secret,
    /// The whole of one request (head and body) must arrive within this long.
    pub deadline: Duration,
    /// Connections served at once; more wait to be accepted.
    pub max_connections: usize,
}

fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    // Every byte is compared (no early exit on a prefix).
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

struct Reply {
    status: u16,
    headers: Vec<(&'static str, &'static str)>,
    body: Option<String>,
}

impl Reply {
    fn plain(status: u16, headers: Vec<(&'static str, &'static str)>, text: &str) -> Reply {
        Reply {
            status,
            headers,
            body: Some(text.into()),
        }
    }
    fn json(status: u16, v: &Value) -> Reply {
        Reply {
            status,
            headers: vec![("content-type", "application/json")],
            body: Some(wire::stringify(v)),
        }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Payload Too Large",
        _ => "Error",
    }
}

/// Reads more bytes into `buf` (the whole request is under one deadline, set by the caller).
async fn more(stream: &mut TcpStream, buf: &mut Vec<u8>) -> Result<(), Reply> {
    let mut chunk = [0u8; 4096];
    let n = stream
        .read(&mut chunk)
        .await
        .map_err(|_| Reply::plain(400, vec![], "Read error"))?;
    if n == 0 {
        return Err(Reply::plain(400, vec![], "Closed"));
    }
    buf.extend_from_slice(&chunk[..n]);
    Ok(())
}

/// The request line and headers; whatever followed them in the last read is returned beside it.
async fn read_head(stream: &mut TcpStream) -> Result<(Request, Vec<u8>), Reply> {
    let mut buf: Vec<u8> = vec![];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEAD {
            return Err(Reply::plain(413, vec![], "Headers too large"));
        }
        more(stream, &mut buf).await?;
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (
        first.next().unwrap_or("").to_string(),
        first.next().unwrap_or("").to_string(),
    );
    let path = target.split('?').next().unwrap_or("").to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    Ok((
        Request {
            method,
            path,
            headers,
            body: vec![],
        },
        buf[head_end + 4..].to_vec(),
    ))
}

/// The body, up to its declared length (which was capped before any byte of it was read).
async fn read_body(
    stream: &mut TcpStream,
    request: &Request,
    mut body: Vec<u8>,
) -> Result<Vec<u8>, Reply> {
    let length: usize = request
        .header("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    while body.len() < length {
        more(stream, &mut body).await?;
    }
    body.truncate(length);
    Ok(body)
}

async fn write_reply(stream: &mut TcpStream, reply: Reply) {
    let body = reply.body.unwrap_or_default();
    let mut text = format!(
        "HTTP/1.1 {} {}\r\ncontent-length: {}\r\nconnection: close\r\n",
        reply.status,
        reason(reply.status),
        body.len()
    );
    for (k, v) in reply.headers {
        text.push_str(&format!("{k}: {v}\r\n"));
    }
    text.push_str("\r\n");
    text.push_str(&body);
    let _ = stream.write_all(text.as_bytes()).await;
    let _ = stream.shutdown().await;
}

impl McpServer {
    /// Starts listening on 127.0.0.1, port chosen by the system, with a new token.
    pub async fn bind() -> std::io::Result<McpServer> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        Ok(McpServer {
            listener,
            port,
            token: Secret::new(token),
            deadline: REQUEST_DEADLINE,
            max_connections: MAX_CONNECTIONS,
        })
    }

    /// The address a CLI connects to (the token goes in an Authorization header, never in the URL).
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    /// Serves requests for as long as this future is polled; it never finishes on its own.
    pub async fn serve(&self, tools: &dyn Tools) {
        let mut connections = FuturesUnordered::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept(), if connections.len() < self.max_connections => {
                    match accepted {
                        Ok((stream, _)) => connections.push(self.connection(stream, tools)),
                        // (Out of file handles, say: asked again at once it would only spin.)
                        Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
                    }
                }
                Some(()) = connections.next(), if !connections.is_empty() => {}
            }
        }
    }

    async fn connection(&self, mut stream: TcpStream, tools: &dyn Tools) {
        // Host, Origin, path, token and method are judged from the headers alone, before a byte of the body is read; and
        // the whole request has one deadline (a slow trickle can't hold a slot).
        let received = tokio::time::timeout(self.deadline, async {
            let (mut request, rest) = read_head(&mut stream).await?;
            self.check(&request)?;
            if request.header("transfer-encoding").is_some() {
                return Err(Reply::plain(411, vec![], "Send a Content-Length"));
            }
            let length: usize = request
                .header("content-length")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            if length > MAX_BODY {
                return Err(Reply::plain(413, vec![], "Body too large"));
            }
            request.body = read_body(&mut stream, &request, rest).await?;
            Ok::<Request, Reply>(request)
        })
        .await;
        let reply = match received {
            Ok(Ok(request)) => self.handle(request, tools).await,
            Ok(Err(reply)) => reply,
            Err(_) => Reply::plain(400, vec![], "Timeout"),
        };
        write_reply(&mut stream, reply).await;
    }

    /// What the headers alone say about a request: a browser page can't reach this (only the exact local address is
    /// accepted, and nothing with an Origin), and only the run's token on a POST is served.
    fn check(&self, request: &Request) -> Result<(), Reply> {
        let host = request.header("host").unwrap_or("");
        if request.path != "/mcp"
            || (host != format!("127.0.0.1:{}", self.port)
                && host != format!("localhost:{}", self.port))
            || request.header("origin").is_some()
        {
            return Err(Reply::plain(404, vec![], "Not found"));
        }
        let token = request
            .header("authorization")
            .and_then(|v| v.strip_prefix("Bearer "));
        if !token.is_some_and(|t| same(t, self.token.expose())) {
            return Err(Reply::plain(
                401,
                vec![("www-authenticate", "Bearer")],
                "Unauthorized",
            ));
        }
        if request.method != "POST" {
            return Err(Reply::plain(
                405,
                vec![("allow", "POST")],
                "Method not allowed",
            ));
        }
        Ok(())
    }

    async fn handle(&self, request: Request, tools: &dyn Tools) -> Reply {
        let Ok(body) = wire::parse(&String::from_utf8_lossy(&request.body)) else {
            return Reply::json(
                400,
                &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}}),
            );
        };
        let batch = body.is_array();
        let messages: Vec<Value> = match body {
            Value::Array(a) => a,
            one => vec![one],
        };
        let mut replies = vec![];
        for m in &messages {
            // (Calls of one batch run one after the other: the game does one thing at a time.)
            if let Some(r) = answer(tools, m).await {
                replies.push(r);
            }
        }
        if replies.is_empty() {
            return Reply {
                status: 202,
                headers: vec![],
                body: None,
            };
        }
        Reply::json(
            200,
            &if batch {
                Value::Array(replies)
            } else {
                replies.remove(0)
            },
        )
    }
}

async fn answer(tools: &dyn Tools, message: &Value) -> Option<Value> {
    let id = &message["id"];
    // Notifications (no id) and stray responses get no reply.
    if id.is_null() || !message["method"].is_string() {
        return None;
    }
    let ok = |result: Value| Some(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    let fail = |code: i64, text: &str| {
        Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": text}}))
    };
    match message["method"].as_str().unwrap_or("") {
        "initialize" => {
            let asked = message["params"]["protocolVersion"]
                .as_str()
                .filter(|v| VERSIONS.contains(v))
                .unwrap_or(VERSIONS[0]);
            ok(
                json!({"protocolVersion": asked, "capabilities": {"tools": {"listChanged": false}}, "serverInfo": {"name": super::backends::SERVER, "version": "1"}}),
            )
        }
        "ping" => ok(json!({})),
        "tools/list" => {
            let listed: Vec<Value> = tools
                .tools()
                .iter()
                .map(|t| json!({"name": t["name"], "description": t["description"], "inputSchema": t["input_schema"]}))
                .collect();
            ok(json!({"tools": listed}))
        }
        "tools/call" => {
            let name = &message["params"]["name"];
            let args = message["params"]
                .get("arguments")
                .filter(|a| !a.is_null())
                .cloned()
                .unwrap_or(json!({}));
            let known = name
                .as_str()
                .filter(|n| tools.tools().iter().any(|t| t["name"] == *n));
            let Some(known) = known else {
                return fail(
                    -32602,
                    &crate::tools::unknown_tool(&wire::display(Some(name))),
                );
            };
            if !args.is_object() {
                return fail(-32602, "Arguments must be an object");
            }
            match tools.call(known, &args).await {
                Ok(r) => {
                    let mut result = json!({"content": [{"type": "text", "text": r.text}]});
                    if r.is_error {
                        result["isError"] = json!(true);
                    }
                    ok(result)
                }
                Err(e) => ok(
                    json!({"content": [{"type": "text", "text": crate::tools::no_answer(&e)}], "isError": true}),
                ),
            }
        }
        _ => fail(-32601, "Method not found"),
    }
}
