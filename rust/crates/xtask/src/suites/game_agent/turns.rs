//! What comes after a chat's first turn, on the same real path: the next owner message, a tool that answers with an error,
//! "stop" while the model is being waited for, and both compactions (the Claude API's own, and the app's for a local model).
use super::{ScriptedApi, call, text};
use crate::game::Game;
use crate::server::Server;
use crate::{R, check, check_eq, check_match};
use engineer_core::agent::{Agent, AgentConfig, COMPACT_AT};
use engineer_core::config::{LocalModel, Manner};
use engineer_core::game::ScopedGame;
use engineer_core::runner::{Runner, RunnerOptions};
use engineer_core::tools::Catalog;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(super) struct Chat<'a> {
    pub server: &'a Server,
    pub setup: &'a Game,
    pub api: Rc<ScriptedApi>,
    pub runner: Rc<Runner>,
    pub lines: Rc<RefCell<Vec<String>>>,
}

impl Chat<'_> {
    fn asked(&self) -> usize {
        self.api.requests.borrow().len()
    }

    fn request(&self, n: usize) -> Value {
        self.api.requests.borrow()[n].clone()
    }

    /// Ticks the runner until `done`, for a minute at most.
    async fn tick_until(&self, case: &str, what: &str, done: impl Fn() -> bool) -> R<()> {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done() {
            check!(
                case,
                Instant::now() < deadline,
                "{what}: not after a minute ({} requests)",
                self.asked()
            );
            self.runner.tick().await?;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }

    /// The owner says `message`, the model answers with `responses`, and the turn ends having used them all.
    async fn say(&self, case: &str, message: &str, responses: Vec<Value>) -> R<()> {
        let to = self.asked() + responses.len();
        self.api.responses.borrow_mut().extend(responses);
        self.setup.test_message(message).await?;
        self.tick_until(case, message, || self.asked() >= to && !self.runner.busy())
            .await?;
        check_eq!(case, self.asked(), to, "{message}: the requests made");
        Ok(())
    }
}

fn reply(t: &str) -> Value {
    json!({"stop_reason": "end_turn", "content": [text(t)]})
}

fn uses(id: &str, name: &str, input: Value) -> Value {
    json!({"stop_reason": "tool_use", "content": [call(id, name, input)]})
}

/// Without the prompt cache's marks, which move from request to request.
fn unmarked(v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.iter()
                .filter(|(k, _)| *k != "cache_control")
                .map(|(k, v)| (k.clone(), unmarked(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(unmarked).collect()),
        other => other.clone(),
    }
}

fn blocks<'v>(request: &'v Value, kind: &'v str) -> impl Iterator<Item = &'v Value> {
    request["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(move |b| b["type"] == kind)
}

/// Every call in the request has its result and every result its call: what every API demands.
fn paired(request: &Value) -> bool {
    let calls: HashSet<&str> = blocks(request, "tool_use")
        .filter_map(|b| b["id"].as_str())
        .collect();
    let results: HashSet<&str> = blocks(request, "tool_result")
        .filter_map(|b| b["tool_use_id"].as_str())
        .collect();
    calls == results
}

/// The same chat goes on. `chat` has made the end-to-end turn's two requests.
pub(super) async fn run(chat: &Chat<'_>) -> R<()> {
    // The next owner message: the same conversation, only longer.
    let case = "game-agent/second-turn";
    let summary = json!({"type": "compaction", "content": "The owner asked for 5 iron ore; they were mined."});
    chat.say(
        case,
        "how many did you mine?",
        vec![json!({"stop_reason": "end_turn", "content": [summary, text("Five.")]})],
    )
    .await?;
    let (before, now) = (unmarked(&chat.request(1)), unmarked(&chat.request(2)));
    let (old, new) = (
        before["messages"].as_array().cloned().unwrap_or_default(),
        now["messages"].as_array().cloned().unwrap_or_default(),
    );
    check!(
        case,
        new.len() == old.len() + 2 && new[..old.len()] == old[..],
        "what was sent before is sent again as it was, then the reply and the message: {} -> {} messages",
        old.len(),
        new.len()
    );
    check_match!(
        case,
        new.last().map(Value::to_string).unwrap_or_default(),
        "how many did you mine\\?",
        "the new message is last"
    );
    check_eq!(
        case,
        now["system"],
        before["system"],
        "the same system prompt"
    );

    // A tool that answers with an error: the model is told, and the turn goes on.
    let case = "game-agent/tool-error";
    chat.say(
        case,
        "craft me a frobnicator",
        vec![
            uses("e1", "craft", json!({"recipe": "frobnicator", "count": 1})),
            reply("I don't know that one."),
        ],
    )
    .await?;
    let after = chat.request(chat.asked() - 1);
    let result = blocks(&after, "tool_result")
        .find(|b| b["tool_use_id"] == "e1")
        .cloned()
        .unwrap_or_default();
    check!(
        case,
        result["is_error"] == json!(true) && result["content"].to_string().contains("frobnicator"),
        "the model gets the mod's error, marked as one: {result}"
    );

    // Claude compacts on its side: it is asked to, and the summary it sends is sent back to it as it was.
    let case = "game-agent/compaction";
    let request = chat.request(chat.asked() - 2);
    check_eq!(
        case,
        request["context_management"]["edits"][0]["trigger"]["value"],
        json!(COMPACT_AT),
        "compaction is asked for: {}",
        request["context_management"]
    );
    check_eq!(
        case,
        blocks(&request, "compaction").cloned().collect::<Vec<_>>(),
        vec![summary],
        "the summary goes back unchanged"
    );

    stop(chat).await
}

/// "stop" in the middle of a turn: the request in flight is dropped, nothing more is asked, and the chat still works.
async fn stop(chat: &Chat<'_>) -> R<()> {
    let case = "game-agent/stop";
    let before = chat.asked();
    chat.api
        .responses
        .borrow_mut()
        .extend([uses("s1", "inventory", json!({})), json!({"hold": true})]);
    chat.setup.test_message("what have you got?").await?;
    chat.tick_until(case, "the request that is waited for", || {
        chat.asked() == before + 2
    })
    .await?;
    check!(case, chat.runner.busy(), "the turn is under way");
    // (The owner's own word, as the chat hands it to the mod. The test engineer's owner has no player.)
    chat.server
        .mod_lua(
            "mod('bridge_chat').player_says({index = 0, name = 'Owner'}, 'stop') rcon.print(1)",
        )
        .await?;
    chat.tick_until(case, "the turn's end", || !chat.runner.busy())
        .await?;
    check!(
        case,
        chat.api.aborted.get(),
        "the request in flight is dropped"
    );
    check_eq!(case, chat.asked(), before + 2, "and nothing more is asked");
    check!(
        case,
        chat.lines
            .borrow()
            .iter()
            .any(|l| l == "engineer: Stopped."),
        "it says it stopped: {:?}",
        chat.lines.borrow()
    );
    chat.say(case, "and now?", vec![reply("Waiting.")]).await?;
    let next = chat.request(chat.asked() - 1);
    check!(
        case,
        paired(&next) && blocks(&next, "tool_result").any(|b| b["tool_use_id"] == "s1"),
        "the stopped turn is still whole in the chat: {}",
        next["messages"]
    );
    Ok(())
}

/// The app's own compaction, for a local model: a small context, turns until what is sent is shortened.
pub(super) async fn local(
    server: &Server,
    setup: &Game,
    game: Rc<ScopedGame>,
    catalog: Catalog,
    dir: &Path,
) -> R<()> {
    let case = "game-agent/compaction-local";
    let config = AgentConfig {
        provider: Some("local".into()),
        local: Some(LocalModel {
            url: Some("http://127.0.0.1:9".into()),
            model: Some("qwen".into()),
            context: Some(8_192),
            think: Some(false),
            ..Default::default()
        }),
        model: "opus".into(),
        manner: Manner::new("medium", None),
        ..Default::default()
    };
    let api = Rc::new(ScriptedApi::new(vec![]));
    let agent = Rc::new(Agent::new(
        api.clone(),
        config,
        dir,
        "e2e-local",
        catalog,
        None,
        None,
    )?);
    let lines: Rc<RefCell<Vec<String>>> = Rc::default();
    let sink = lines.clone();
    let runner = Runner::new(
        game,
        agent.clone(),
        RunnerOptions {
            log: Some(Rc::new(move |line: &str| {
                println!("  runner: {line}");
                sink.borrow_mut().push(line.to_string());
            })),
            ..Default::default()
        },
    );
    runner.tick().await?;
    let chat = Chat {
        server,
        setup,
        api,
        runner,
        lines,
    };
    let saved = || -> R<Value> {
        let text = std::fs::read_to_string(agent.file()).map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    };
    let result = |v: &Value, id: &str| {
        blocks(v, "tool_result")
            .find(|b| b["tool_use_id"] == id)
            .map_or(0, |b| b["content"].to_string().len())
    };

    // A request before the owner's last but one is only summed up: nothing of it is sent as it was, nothing saved is lost.
    for n in 0..3 {
        chat.say(
            case,
            &format!("look around, number {n}"),
            vec![
                uses(&format!("o{n}"), "observe", json!({})),
                reply("Looked."),
            ],
        )
        .await?;
    }
    let sent = chat.request(chat.asked() - 1);
    check_match!(
        case,
        sent["messages"][0]["content"][0]["text"]
            .as_str()
            .unwrap_or(""),
        "^\\[Prior conversation\\] The app shortened this conversation",
        "what is left out is summed up at the start"
    );
    check!(
        case,
        result(&sent, "o0") == 0
            && result(&sent, "o1") > 0
            && result(&saved()?, "o0") > 0
            && paired(&sent),
        "the first turn is saved and not sent, the one before this is: {}",
        sent["messages"]
    );

    // One turn with more looks than the room holds: the older looks are cut down, the newest stays whole.
    let looks = 10;
    let mut turn: Vec<Value> = (0..looks)
        .map(|n| uses(&format!("l{n}"), "observe", json!({"radius": 10 + n * 4})))
        .collect();
    turn.push(reply("Looked everywhere."));
    chat.say(case, "look everywhere", turn).await?;
    check!(
        case,
        chat.lines
            .borrow()
            .iter()
            .any(|l| l.starts_with("conversation shortened")),
        "{looks} looks in a turn pass the room: {:?}",
        chat.lines.borrow()
    );
    let (sent, saved) = (chat.request(chat.asked() - 1), saved()?);
    let newest = format!("l{}", looks - 1);
    check!(
        case,
        result(&sent, "l0") > 0 && result(&sent, "l0") < result(&saved, "l0") / 2,
        "the first look is a short line in what is sent, whole in the chat: {} of {}",
        result(&sent, "l0"),
        result(&saved, "l0")
    );
    check_eq!(
        case,
        result(&sent, &newest),
        result(&saved, &newest),
        "the newest look is sent whole"
    );
    check!(
        case,
        paired(&sent),
        "every call still has its result: {}",
        sent["messages"]
    );
    chat.runner.shutdown().await
}
