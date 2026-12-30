//! A small game for the app's tests: an RCON server on a free local port that speaks enough of the mod's `/aie` protocol for a
//! whole session (hello, pair, roster, models, poll, tools...), and a model server that answers only when told to. Both run on
//! threads of their own, so a test may drive them from any runtime. The other crates' tests take this file with `#[path]`.
#![allow(dead_code)]
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const PASSWORD: &str = "fake-rcon-password";

fn packet(id: i32, kind: i32, body: &str) -> Vec<u8> {
    engineer_core::rcon::encode(id, kind, body)
}

fn read_packet(s: &mut TcpStream) -> Option<(i32, i32, String)> {
    let mut size = [0u8; 4];
    s.read_exact(&mut size).ok()?;
    let mut rest = vec![0u8; i32::from_le_bytes(size) as usize];
    s.read_exact(&mut rest).ok()?;
    let body = String::from_utf8(rest[8..rest.len() - 2].to_vec()).ok()?;
    let int = |at: usize| i32::from_le_bytes(rest[at..at + 4].try_into().unwrap());
    Some((int(0), int(4), body))
}

/// What the game holds, and what it was asked. A test changes it through `FakeGame::with`.
pub struct State {
    pub password: String,
    /// Whether the mod is loaded (without it `/aie` is an unknown command).
    pub has_mod: bool,
    pub protocol: i64,
    pub paired: bool,
    pub pairing: i64,
    pub session: String,
    pub engineers: Vec<Value>,
    pub tools: Vec<Value>,
    /// What each engineer was told, in order (`id`, `kind`, `data`), as `poll` gives it.
    items: Vec<(i64, Value)>,
    seq: i64,
    models_known: bool,
    /// Every pairing code asked for.
    pub codes: Vec<String>,
    /// A mod that keeps the code that stands: an app asking to `keep` it is answered with it.
    pub keeps_code: bool,
    pub standing: Option<String>,
    /// Every request, in order.
    pub requests: Vec<Value>,
    /// How many times a password was right.
    pub logins: usize,
    /// How many connections were read to their end: the app closed them, and all it wrote on them is in `requests`.
    pub closed: usize,
    open: Vec<TcpStream>,
}

impl State {
    /// The requests of one operation.
    pub fn asked(&self, op: &str) -> Vec<Value> {
        self.requests
            .iter()
            .filter(|r| r["op"] == op)
            .cloned()
            .collect()
    }

    fn answer(&mut self, body: &str) -> String {
        let Some(text) = body.strip_prefix("/aie ").filter(|_| self.has_mod) else {
            return "Unknown command \"aie\". Type /help for a list of commands.".into();
        };
        let request: Value = serde_json::from_str(text).unwrap();
        self.requests.push(request.clone());
        let op = request["op"].as_str().unwrap_or("").to_string();
        if !self.paired && !matches!(op.as_str(), "hello" | "pair") {
            return json!({"ok": false, "error": "Not paired"}).to_string();
        }
        let mut reply = match op.as_str() {
            "hello" => json!({"protocol": self.protocol, "session": self.session, "tick": 1000,
                "paired": self.paired, "owner": self.paired.then_some("Tester"),
                "pairing": self.paired.then_some(self.pairing)}),
            "pair" => {
                let code: String = request["code"].as_str().unwrap().into();
                if self.keeps_code && request["keep"] == true {
                    let codes = &mut self.codes;
                    let standing = self.standing.get_or_insert_with(|| {
                        codes.push(code.clone());
                        code
                    });
                    json!({"waiting": true, "code": standing})
                } else {
                    self.codes.push(code);
                    json!({"waiting": true})
                }
            }
            "unpair" => {
                self.paired = false;
                json!({"released": true})
            }
            "roster" => {
                json!({"pairing": self.pairing, "owner_index": 1, "engineers": self.engineers,
                "session": self.session, "tick": 1000, "models_known": self.models_known})
            }
            "models" => {
                self.models_known = true;
                json!({})
            }
            "tools" => json!({"tools": self.tools}),
            "poll" => {
                let after = request["after"].as_i64().unwrap_or(0);
                let items: Vec<Value> = self
                    .items
                    .iter()
                    .filter(|(e, i)| request["engineer"] == *e && i["id"].as_i64() > Some(after))
                    .map(|(_, i)| i.clone())
                    .collect();
                json!({"paired": true, "pairing": self.pairing, "seq": self.seq, "tick": 1000,
                    "items": items, "alive": true, "clear_generation": 0})
            }
            "tool" => json!({"result": {"done": true}}),
            "world" => json!({"world": {"surface": "nauvis"}}),
            "say" | "log" | "status" | "model" | "tips" => json!({}),
            other => {
                return json!({"ok": false, "error": format!("Unknown request {other}")})
                    .to_string();
            }
        };
        reply["ok"] = json!(true);
        reply.to_string()
    }
}

#[derive(Clone)]
pub struct FakeGame {
    pub port: u16,
    state: Arc<Mutex<State>>,
}

impl FakeGame {
    /// A game with the mod, already paired, and one engineer (id 11).
    pub fn start() -> FakeGame {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(State {
            password: PASSWORD.into(),
            has_mod: true,
            protocol: engineer_core::game::PROTOCOL,
            paired: true,
            pairing: 1,
            session: "save1".into(),
            engineers: vec![json!({"id": 11, "number": 1, "name": "Alpha"})],
            tools: vec![json!({"name": "observe", "description": "Look around.",
                "input_schema": {"type": "object", "properties": {}}})],
            items: vec![],
            seq: 0,
            models_known: false,
            codes: vec![],
            keeps_code: false,
            standing: None,
            requests: vec![],
            logins: 0,
            closed: 0,
            open: vec![],
        }));
        let game = FakeGame { port, state };
        let me = game.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let game = me.clone();
                std::thread::spawn(move || game.serve(stream));
            }
        });
        game
    }

    fn serve(&self, mut s: TcpStream) {
        let copy = s.try_clone().unwrap();
        self.with(|st| st.open.push(copy));
        while let Some((id, kind, body)) = read_packet(&mut s) {
            let mut st = self.state.lock().unwrap();
            // (As Factorio does: an empty packet of type 0, then the answer to the password, -1 for a wrong one.)
            let out = if kind == 3 && body == st.password {
                st.logins += 1;
                [packet(id, 0, ""), packet(id, 2, "")].concat()
            } else if kind == 3 {
                packet(-1, 2, "")
            } else {
                packet(id, 0, &st.answer(&body))
            };
            drop(st);
            if s.write_all(&out).is_err() {
                // (The app is gone: what it wrote before is still read.)
                continue;
            }
        }
        self.with(|st| st.closed += 1);
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self.state.lock().unwrap())
    }

    /// Something for engineer `id`: a player's message (`message`, `{"text": ...}`) or an event.
    pub fn push(&self, id: i64, kind: &str, data: Value) {
        self.with(|st| {
            st.seq += 1;
            let item = json!({"id": st.seq, "kind": kind, "data": data, "tick": 1000});
            st.items.push((id, item));
        });
    }

    /// Closes every connection (the game was closed, or loads a save). It can be connected to again.
    pub fn drop_connections(&self) {
        for s in self.with(|st| std::mem::take(&mut st.open)) {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }

    /// Waits until `what` holds of the game, else fails naming it.
    pub async fn until(&self, what: &str, holds: impl Fn(&State) -> bool) {
        wait(what, || self.with(|st| holds(st))).await;
    }
}

/// Waits, without blocking the runtime, until `holds` does; fails after half a minute.
pub async fn wait(what: &str, holds: impl Fn() -> bool) {
    let start = Instant::now();
    while !holds() {
        assert!(start.elapsed() < Duration::from_secs(30), "never: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A server with the Messages API whose answers wait until the test gives them, one for each request.
#[derive(Clone)]
pub struct FakeModel {
    pub url: String,
    shared: Arc<(Mutex<ModelState>, Condvar)>,
}

#[derive(Default)]
struct ModelState {
    seen: Vec<Value>,
    answers: std::collections::VecDeque<Value>,
    always: Option<Value>,
    /// While set, every request is refused with this status.
    refuses: Option<u16>,
    /// The models it lists besides its own.
    listed: Vec<String>,
    /// While true, a list already made up isn't sent; how many wait so.
    held: bool,
    waiting: usize,
}

impl FakeModel {
    pub fn start() -> FakeModel {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let model = FakeModel {
            url: format!("http://{}", listener.local_addr().unwrap()),
            shared: Default::default(),
        };
        let me = model.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let model = me.clone();
                std::thread::spawn(move || model.serve(stream));
            }
        });
        model
    }

    fn serve(&self, mut s: TcpStream) -> Option<()> {
        let mut buf = vec![];
        let mut chunk = [0u8; 4096];
        let (head, length) = loop {
            let n = s.read(&mut chunk).ok().filter(|n| *n > 0)?;
            buf.extend_from_slice(&chunk[..n]);
            if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..p]).to_lowercase();
                let length = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse::<usize>().ok());
                break (p + 4, length.unwrap_or(0));
            }
        };
        while buf.len() < head + length {
            let n = s.read(&mut chunk).ok().filter(|n| *n > 0)?;
            buf.extend_from_slice(&chunk[..n]);
        }
        let mut status = 200;
        let answer = if buf.starts_with(b"GET ") {
            let (state, given) = &*self.shared;
            let mut st = state.lock().unwrap();
            let ids = ["fake-model"]
                .into_iter()
                .chain(st.listed.iter().map(String::as_str));
            let list = json!({"data": ids.map(|id| json!({"id": id})).collect::<Vec<_>>()});
            st.waiting += 1;
            let mut st = given.wait_while(st, |st| st.held).unwrap();
            st.waiting -= 1;
            list
        } else {
            let (state, given) = &*self.shared;
            let mut st = state.lock().unwrap();
            st.seen.push(serde_json::from_slice(&buf[head..]).ok()?);
            loop {
                if let Some(code) = st.refuses {
                    status = code;
                    break json!({"error": {"type": "refused", "message": "not now"}});
                }
                if let Some(a) = st.answers.pop_front().or_else(|| st.always.clone()) {
                    break a;
                }
                st = given.wait(st).unwrap();
            }
        };
        let body = answer.to_string();
        let _ = s.write_all(
            format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        );
        Some(())
    }

    /// The requests whose text has `part`, in order.
    pub fn seen(&self, part: &str) -> Vec<Value> {
        let st = self.shared.0.lock().unwrap();
        st.seen
            .iter()
            .filter(|r| r.to_string().contains(part))
            .cloned()
            .collect()
    }

    fn give(&self, f: impl FnOnce(&mut ModelState)) {
        f(&mut self.shared.0.lock().unwrap());
        self.shared.1.notify_all();
    }

    /// Lists this model too.
    pub fn lists(&self, id: &str) {
        self.give(|st| st.listed.push(id.into()));
    }

    /// Holds back the lists asked for from now on (as they are when asked), until false.
    pub fn holds_lists(&self, held: bool) {
        self.give(|st| st.held = held);
    }

    /// Whether a list is held back.
    pub fn holding(&self) -> bool {
        self.shared.0.lock().unwrap().waiting > 0
    }

    /// Answers the request that waits (or the next one) with a call of `tool`.
    pub fn calls(&self, tool: &str) {
        let block = json!({"type": "tool_use", "id": "t1", "name": tool, "input": {}});
        self.give(|st| st.answers.push_back(message("tool_use", block)));
    }

    /// Answers the request that waits (or the next one) with this text.
    pub fn answers(&self, text: &str) {
        let block = json!({"type": "text", "text": text});
        self.give(|st| st.answers.push_back(message("end_turn", block)));
    }

    /// Refuses every request with this status, until None.
    pub fn refuses(&self, status: Option<u16>) {
        self.give(|st| st.refuses = status);
    }

    /// From now on every request is answered with this text at once.
    pub fn always_says(&self, text: &str) {
        let block = json!({"type": "text", "text": text});
        self.give(|st| st.always = Some(message("end_turn", block)));
    }
}

fn message(stop: &str, block: Value) -> Value {
    json!({"id": "m", "type": "message", "role": "assistant", "model": "fake-model", "stop_reason": stop,
        "content": [block], "usage": {"input_tokens": 1, "output_tokens": 1}})
}
