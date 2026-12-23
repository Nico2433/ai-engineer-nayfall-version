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

/// The most a response may be (the provider catalog is a few hundred KB).
const MAX_RESPONSE: usize = 16 * 1024 * 1024;

/// One HTTP/1.1 exchange with the private server over a connection that was opened BEFORE `alive` is asked: if the process
/// that was started is still there once the connection exists, that connection is to its own listener (a process that
/// took the port after it died could only have been connected to before the check, and then `alive` says no and nothing is
/// written). No proxy, no redirect and no reconnect are possible: this is one `TcpStream` to 127.0.0.1.
/// Returns the status and the body.
fn send_over(
    addr: std::net::SocketAddr,
    alive: impl FnOnce() -> bool,
    auth: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<(u16, String), String> {
    send_over_for(addr, alive, auth, method, path, body, REQUEST_TIME)
}

fn send_over_for(
    addr: std::net::SocketAddr,
    alive: impl FnOnce() -> bool,
    auth: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
    limit: Duration,
) -> Result<(u16, String), String> {
    use std::io::{Read, Write};
    let connected = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(5));
    if !alive() {
        // (Nothing was written: whoever accepted this connection never sees the password or the key. And a refused
        // connection to a process that has ended is that, not "didn't answer".)
        return Err(ENDED.into());
    }
    let mut stream = connected.map_err(|_| "OpenCode's server didn't answer.".to_string())?;
    let _ = stream.set_write_timeout(Some(limit));
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: {auth}\r\nAccept: application/json\r\nConnection: close\r\n",
        addr.port()
    );
    match body {
        Some(b) => request.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{b}",
            b.len()
        )),
        None if method == "POST" => request.push_str("Content-Length: 0\r\n\r\n"),
        None => request.push_str("\r\n"),
    }
    let down = || "OpenCode's server didn't answer.".to_string();
    // One deadline for the whole exchange (the write and every read), not a timeout per read.
    let deadline = Instant::now() + limit;
    stream.write_all(request.as_bytes()).map_err(|_| down())?;
    let mut raw: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match parse_partial(&raw, false) {
            Parsed::Done(status, body) => return Ok((status, body)),
            Parsed::Bad => return Err(down()),
            Parsed::More => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(down());
        }
        let _ = stream.set_read_timeout(Some(left));
        match stream.read(&mut chunk) {
            Ok(0) => {
                // The end of the stream: the only way a body without a length ends.
                return match parse_partial(&raw, true) {
                    Parsed::Done(status, body) => Ok((status, body)),
                    _ => Err(down()),
                };
            }
            Ok(n) => {
                if raw.len() + n > MAX_RESPONSE {
                    return Err("OpenCode's answer was too big.".into());
                }
                raw.extend_from_slice(&chunk[..n]);
            }
            Err(_) => return Err(down()),
        }
    }
}

/// How long one request may take in all.
const REQUEST_TIME: Duration = Duration::from_secs(30);

/// What the bytes read so far say.
#[derive(Debug, PartialEq)]
enum Parsed {
    /// A whole response: its status and body.
    Done(u16, String),
    /// Not all of it yet.
    More,
    /// Not a response this app reads (malformed, or cut short at the end of the stream).
    Bad,
}

/// The first `\r\n` at or after `from`.
fn crlf_at(buf: &[u8], from: usize) -> Option<usize> {
    buf.get(from..)?
        .windows(2)
        .position(|w| w == b"\r\n")
        .map(|p| p + from)
}

/// Reads an HTTP/1.x response as far as `raw` goes: the head, then a body framed by chunks or by Content-Length, or (with no
/// framing) by the end of the stream (`eof`). Never indexes past what it has: a short or odd answer is `More` or `Bad`.
fn parse_partial(raw: &[u8], eof: bool) -> Parsed {
    let short = if eof { Parsed::Bad } else { Parsed::More };
    let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return short;
    };
    let Ok(head) = std::str::from_utf8(&raw[..split]) else {
        return Parsed::Bad;
    };
    let mut lines = head.split("\r\n");
    let Some(status) = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
    else {
        return Parsed::Bad;
    };
    let header = |name: &str| {
        lines
            .clone()
            .find_map(|l| {
                l.split_once(':')
                    .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            })
            .map(|(_, v)| v.trim().to_string())
    };
    let rest = &raw[split + 4..];
    let body: Vec<u8> =
        if header("transfer-encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked")) {
            let mut out = Vec::new();
            let mut at = 0usize;
            loop {
                let Some(eol) = crlf_at(rest, at) else {
                    return short;
                };
                let Some(size) = std::str::from_utf8(&rest[at..eol])
                    .ok()
                    .and_then(|l| l.split(';').next())
                    .and_then(|l| usize::from_str_radix(l.trim(), 16).ok())
                else {
                    return Parsed::Bad;
                };
                let data = eol + 2;
                if size == 0 {
                    // The last chunk: the blank line that ends the message (no trailers are taken).
                    return match rest.get(data..data + 2) {
                        Some(b"\r\n") => {
                            Parsed::Done(status, String::from_utf8_lossy(&out).into_owned())
                        }
                        Some(_) => Parsed::Bad,
                        None => short,
                    };
                }
                let Some(end) = data.checked_add(size) else {
                    return Parsed::Bad;
                };
                if out.len().saturating_add(size) > MAX_RESPONSE {
                    return Parsed::Bad;
                }
                let Some(piece) = rest.get(data..end) else {
                    return short;
                };
                match rest.get(end..end.saturating_add(2)) {
                    Some(b"\r\n") => {}
                    Some(_) => return Parsed::Bad,
                    None => return short,
                }
                out.extend_from_slice(piece);
                at = end + 2;
            }
        } else if let Some(v) = header("content-length") {
            let Ok(n) = v.parse::<usize>() else {
                return Parsed::Bad;
            };
            if n > MAX_RESPONSE {
                return Parsed::Bad;
            }
            match rest.get(..n) {
                Some(b) => b.to_vec(),
                None => return short,
            }
        } else if eof {
            rest.to_vec()
        } else {
            return Parsed::More;
        };
    Parsed::Done(status, String::from_utf8_lossy(&body).into_owned())
}

/// A private OpenCode server for the moment: stopped when dropped (its process tree goes with it, and with the app if the
/// app is killed: the same guarded launcher as the engineer's own CLI runs).
pub struct Server {
    // (Declared first: dropped first, the server ended before the runtime that drives its pipes.)
    group: RefCell<Group>,
    rt: tokio::runtime::Runtime,
    addr: std::net::SocketAddr,
    auth: String,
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
        // stderr is piped by the launcher: read at once and thrown away (never logged), so a chatty OpenCode can't fill the
        // pipe and stop.
        if let Some(mut err) = group.child.stderr.take() {
            rt.spawn(async move {
                let _ = tokio::io::copy(&mut err, &mut tokio::io::sink()).await;
            });
        }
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
            addr: std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            auth: basic(&password),
        };
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            match server.request_data("/api/info") {
                Ok(v) if v.is_object() => return Ok(server),
                Ok(_) => return Err("OpenCode's server gave an unexpected answer.".into()),
                Err(e) if e == ENDED => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
        Err("OpenCode's server didn't answer.".into())
    }

    fn alive(&self) -> bool {
        matches!(self.group.borrow_mut().child.try_wait(), Ok(None))
    }

    /// One request: the JSON answer (Null when empty). It goes over a connection opened before the process is checked (see
    /// `send_over`). A refusal is a fixed sentence by status: the server's own words are never passed on (they could echo
    /// what was sent). Never the key.
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let _ = &self.rt;
        let text = body.map(Value::to_string);
        let (status, answer) = send_over(
            self.addr,
            || self.alive(),
            &self.auth,
            method,
            path,
            text.as_deref(),
        )?;
        if (200..300).contains(&status) {
            // An empty answer is fine (a connect or a delete says nothing); anything else must be JSON.
            if answer.trim().is_empty() {
                return Ok(Value::Null);
            }
            return serde_json::from_str(&answer)
                .map_err(|_| "OpenCode's answer wasn't in a form this app reads.".to_string());
        }
        Err(refusal(status).into())
    }

    /// A request whose answer is data: an empty answer is an error too.
    fn request_data(&self, path: &str) -> Result<Value, String> {
        match self.request("GET", path, None)? {
            Value::Null => Err("OpenCode's answer was empty.".into()),
            v => Ok(v),
        }
    }

    /// Waits (up to a minute) until OpenCode has loaded its catalog of providers (it does that after it starts).
    fn wait_catalog(&self, id: Option<&str>) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs(60);
        while Instant::now() < until {
            let ready = match id {
                Some(i) => self.request_data(&format!("/api/integration/{i}")),
                None => self.request_data("/api/integration"),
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
        let list = self.request_data("/api/integration")?;
        if !list["data"].is_array() {
            return Err("OpenCode's provider list wasn't in a form this app reads.".into());
        }
        Ok(parse_integrations(&list))
    }

    /// Signs in to `id` with an API key (the key goes in the request body only).
    pub fn connect_key(&self, id: &str, key: &str) -> Result<(), String> {
        if !plain_id(id, true) {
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
        if !plain_id(credential, false) {
            return Err("That isn't a credential id.".into());
        }
        self.request("DELETE", &format!("/api/credential/{credential}"), None)
            .map(|_| ())
    }
}

/// An id that is safe in a URL path: letters, digits, `-` and `_` (and `.` when `dots`), not empty, and never only dots (`.`
/// and `..` are path steps).
fn plain_id(id: &str, dots: bool) -> bool {
    !id.is_empty()
        && !id.chars().all(|c| c == '.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || (dots && c == '.'))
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

/// The credentials saved per provider, from `opencode auth list --format json`: None when that isn't a JSON list (which is
/// not the same as an empty one).
pub fn parse_credentials(out: &str) -> Option<Vec<(String, String, Vec<String>)>> {
    let v = serde_json::from_str::<Value>(out.trim()).ok()?;
    let items = v.as_array()?;
    Some(
        items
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
            .collect(),
    )
}

/// What is saved per provider, as the app-owned OpenCode lists it (stdout only): an error says the list couldn't be read.
fn saved_credentials(path: &str, h: &Home) -> Result<Vec<(String, String, Vec<String>)>, String> {
    let out = engineer_core::cli::resolve::run_stdout(
        std::path::Path::new(path),
        &["auth", "list", "--format", "json", "--standalone"],
        &h.env,
        &h.cwd,
        Duration::from_secs(30),
    )
    .filter(|(code, _)| *code == 0)
    .map(|(_, o)| o)
    .ok_or("OpenCode's list of sign-ins couldn't be read.")?;
    parse_credentials(&out)
        .ok_or_else(|| "OpenCode's list of sign-ins wasn't in a form this app reads.".to_string())
}

/// Signs out of provider `id` for this app: removes its saved credentials through the private server, then lists again and
/// succeeds only when none of them is left.
pub fn sign_out(opencode: &str, h: &Home, id: &str) -> Result<(), String> {
    let creds: Vec<String> = saved_credentials(opencode, h)?
        .into_iter()
        .filter(|(i, _, _)| i == id)
        .flat_map(|(_, _, c)| c)
        .collect();
    if creds.is_empty() {
        return Err("There is no sign-in to remove for that provider.".into());
    }
    {
        let server = Server::start(opencode, h)?;
        for c in &creds {
            server.remove_credential(c)?;
        }
    }
    let left = saved_credentials(opencode, h)?
        .into_iter()
        .filter(|(i, _, _)| i == id)
        .flat_map(|(_, _, c)| c)
        .any(|c| creds.contains(&c));
    if left {
        return Err("OpenCode still lists that sign-in: it wasn't removed.".into());
    }
    Ok(())
}

/// The credentials saved per provider, from `opencode auth list --format json` (ids and labels: no key): (provider id, name,
/// credential ids).
pub fn credentials_of(out: &str) -> Vec<(String, String, Vec<String>)> {
    parse_credentials(out).unwrap_or_default()
}

#[cfg(test)]
mod tests;
