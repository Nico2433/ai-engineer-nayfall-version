//! The protocol 7 client against a fake RCON server standing in for the mod: what each call names, what a refusal looks like
//! and that a revoked engineer's calls never reach the wire.
use engineer_core::agent::ToolResult;
use engineer_core::game::{Game, PROTOCOL, PollOptions, RconGame, is_foreign_engineer, is_stale_pairing};
use engineer_core::rcon::{Rcon, RconOptions, encode};
use serde_json::{Value, json};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn read_packet(s: &mut TcpStream) -> Option<(i32, i32, String)> {
    let mut size = [0u8; 4];
    s.read_exact(&mut size).await.ok()?;
    let size = i32::from_le_bytes(size) as usize;
    let mut rest = vec![0u8; size];
    s.read_exact(&mut rest).await.ok()?;
    let id = i32::from_le_bytes(rest[0..4].try_into().unwrap());
    let kind = i32::from_le_bytes(rest[4..8].try_into().unwrap());
    assert_eq!(&rest[size - 2..], &[0, 0], "packets end with two NULs");
    Some((
        id,
        kind,
        String::from_utf8(rest[8..size - 2].to_vec()).unwrap(),
    ))
}

/// A server that authenticates with `password` the way Factorio does (an empty type-0 packet, then type 2) and then
/// answers each command through `answer(id, body) -> bytes to write`.
async fn server(
    password: &'static str,
    mut answer: impl FnMut(i32, &str) -> Vec<Vec<u8>> + Send + 'static,
) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        while let Some((id, kind, body)) = read_packet(&mut s).await {
            if kind == 3 {
                if body == password {
                    s.write_all(&encode(id, 0, "")).await.unwrap();
                    s.write_all(&encode(id, 2, "")).await.unwrap();
                } else {
                    s.write_all(&encode(-1, 2, "")).await.unwrap();
                }
            } else {
                for chunk in answer(id, &body) {
                    s.write_all(&chunk).await.unwrap();
                    s.flush().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
        }
    });
    port
}

fn rcon(port: u16, password: &str, timeout_ms: u64) -> Rcon {
    let mut o = RconOptions::new("127.0.0.1", port, password);
    o.timeout = Duration::from_millis(timeout_ms);
    Rcon::new(o)
}


/// A mod that answers like protocol 7: pairing generation 5, owner 7's engineers 11 and 12; refuses a foreign engineer or a
/// stale generation as the mod does. Every request body it saw is kept.
async fn fake_mod() -> (u16, Arc<Mutex<Vec<Value>>>) {
    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let log = seen.clone();
    let port = server("pw", move |id, body| {
        let req: Value = serde_json::from_str(body.trim_start_matches("/aie ")).unwrap();
        log.lock().unwrap().push(req.clone());
        let op = req["op"].as_str().unwrap_or("").to_string();
        let reply = match op.as_str() {
            "hello" => json!({"ok": true, "protocol": PROTOCOL, "paired": true, "pairing": 5, "owner_index": 7, "session": "s"}),
            "roster" => json!({"ok": true, "pairing": 5, "revision": 3, "owner_index": 7, "session": "s", "tick": 900,
                "engineers": [{"id": 11, "number": 1, "name": "Alpha"}, {"id": 12, "number": 2, "name": "Beta"}],
                "models_known": true, "model_request": {"id": 4, "name": "big"}}),
            _ if req["pairing"] != json!(5) => json!({"ok": false, "error": "Stale pairing: this app's pairing is generation 5"}),
            _ if matches!(op.as_str(), "poll" | "tool" | "say" | "world") && ![json!(11), json!(12)].contains(&req["engineer"]) => {
                json!({"ok": false, "error": format!("Not your engineer: {}", req["engineer"])})
            }
            "poll" => json!({"ok": true, "paired": true, "pairing": 5, "seq": 9, "tick": 900, "overflow": true, "items": [{"id": 8, "kind": "message", "tick": 1, "data": {"text": "hi"}}]}),
            "tool" => json!({"ok": true, "result": {"engineer": req["engineer"]}}),
            _ => json!({"ok": true}),
        };
        vec![encode(id, 0, &reply.to_string())]
    })
    .await;
    (port, seen)
}

fn local<F: std::future::Future>(f: F) -> F::Output {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    tokio::task::LocalSet::new().block_on(&rt, f)
}

#[test]
fn every_call_names_the_protocol_and_an_engineers_calls_name_it_and_the_pairing_generation() {
    local(async {
        let (port, seen) = fake_mod().await;
        let mut r = rcon(port, "pw", 2000);
        r.connect().await.unwrap();
        let game = Rc::new(RconGame::new(r, "app"));
        let hello = game.hello().await.unwrap();
        assert_eq!(hello["protocol"], PROTOCOL);
        assert_eq!(game.pairing(), 5, "hello tells the generation");
        let roster = game.roster().await.unwrap();
        assert_eq!((roster.pairing, roster.revision, roster.owner), (5, 3, 7));
        assert_eq!(roster.engineers.iter().map(|e| (e.id, e.number)).collect::<Vec<_>>(), vec![(11, 1), (12, 2)]);
        assert_eq!(roster.model_request, Some((4, "big".to_string())), "the model request is the roster's (app scope)");
        let beta = game.engineer(12, roster.pairing);
        let poll = beta.poll(0, PollOptions::default()).await.unwrap();
        assert!(poll.overflow && poll.items.len() == 1);
        let ToolResult::Ok(v) = beta.tool("observe", &json!({})).await.unwrap() else { panic!("a tool result") };
        assert_eq!(v["engineer"], 12);
        let sent = seen.lock().unwrap().clone();
        assert!(sent.iter().all(|r| r["protocol"] == PROTOCOL), "every request names the protocol: {sent:?}");
        let last = sent.last().unwrap();
        assert_eq!((last["op"].as_str(), last["engineer"].clone(), last["pairing"].clone()), (Some("tool"), json!(12), json!(5)));
        // The app-scope calls after hello carry the generation too; hello and pair don't.
        assert_eq!(sent[0]["op"], "hello");
        assert!(sent[0].get("pairing").is_none());
        assert_eq!(sent[1]["pairing"], 5);
    });
}

#[test]
fn a_refused_call_is_an_error_of_the_app_not_a_failed_tool_and_a_revoked_engineer_never_reaches_the_wire() {
    local(async {
        let (port, seen) = fake_mod().await;
        let mut r = rcon(port, "pw", 2000);
        r.connect().await.unwrap();
        let game = Rc::new(RconGame::new(r, "app"));
        game.hello().await.unwrap();
        // An engineer the owner doesn't have (removed): refused, as an error (never told to the AI as a tool failure).
        let gone = game.engineer(99, 5);
        let e = gone.tool("observe", &json!({})).await.unwrap_err();
        assert!(is_foreign_engineer(&e), "{e}");
        assert!(is_foreign_engineer(&gone.poll(0, PollOptions::default()).await.unwrap_err()));
        // A generation that isn't the app's current one.
        let old = game.engineer(11, 4);
        let e = old.say("hi", false).await.unwrap_err();
        assert!(is_stale_pairing(&e), "{e}");
        // Let go: nothing more is sent for it, whatever a late reply wants to say.
        let alpha = game.engineer(11, 5);
        alpha.say("before", false).await.unwrap();
        let before = seen.lock().unwrap().len();
        alpha.revoke();
        assert!(alpha.say("late reply", false).await.is_err());
        assert!(alpha.poll(0, PollOptions::default()).await.is_err());
        assert!(matches!(alpha.tool("observe", &json!({})).await, Err(_)));
        assert_eq!(seen.lock().unwrap().len(), before, "a revoked engineer's calls never reach the game");
    });
}
