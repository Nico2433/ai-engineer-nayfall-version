//! Parity with the TS app: scripted traces (fixtures made once by the TS runner and agent, now deleted: the fixtures are frozen) must
//! give the same ordered game effects, the same provider request bytes (prompt, tools, history), the same OpenAI
//! translation and the same persisted bytes (conversation, previous history, runner state).
//! One intentional difference: the system prompt was revised since (`common/revisions.rs`). The expected values are
//! adapted in memory, in the system prompt fields and the conversation's prompt fingerprint only.
//! (The conversation file also holds the turn records of rewound.rs, stamped from the clock: left out of the comparison.)
//! A second one, on disk: in `local_flow` the requests after the owner's third request carry the app's summary of what the
//! old window dropped without a word (src/compaction.rs, src/handoff.rs); only those `messages` were regenerated, with the
//! Rust agent, the day the summary was added and again when it said its requests are closed (done, failed or replaced).
mod common;
#[path = "common/revisions.rs"]
mod revisions;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::config::LocalModel;
use engineer_core::openai::to_chat;
use engineer_core::prompt::{WorldFacts, local_options};
use engineer_core::runner::*;
use engineer_core::tips::Tip;
use engineer_core::wire;
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::rc::Rc;

fn local_model(v: &Value) -> LocalModel {
    LocalModel {
        url: v["url"].as_str().map(String::from),
        model: v["model"].as_str().map(String::from),
        context: v["context"].as_i64(),
        think: v["think"].as_bool(),
        api_key: v["apiKey"]
            .as_str()
            .map(engineer_core::secret::Secret::from),
        cheats: v["cheats"].as_bool(),
        effort: v["effort"].as_str().map(String::from),
        ..Default::default()
    }
}

fn agent_config(v: &Value) -> AgentConfig {
    AgentConfig {
        provider: v["provider"].as_str().map(String::from),
        model: v["model"].as_str().unwrap_or("sonnet").into(),
        manner: engineer_core::config::Manner::new(
            v["effort"].as_str().unwrap_or("medium"),
            v["humor"].as_i64(),
        ),
        local: v.get("local").filter(|l| l.is_object()).map(local_model),
        openai: v.get("openai").filter(|l| l.is_object()).map(local_model),
        cheats: v["cheats"].as_bool(),
        // (As 0.2.79 sent it: the level in every Claude request.)
        effort: Some(v["effort"].as_str().unwrap_or("medium").into()),
    }
}

fn tips_of(v: &Value) -> Vec<Tip> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|t| Tip {
                    id: t["id"].as_str().unwrap().into(),
                    title: t["title"].as_str().unwrap().into(),
                    text: t["text"].as_str().unwrap().into(),
                    indent: t["indent"].as_i64().unwrap(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn set_game(game: &FakeGame, key: &str, v: &Value) {
    let mut s = game.s.borrow_mut();
    let string = || v.as_str().map(String::from);
    match key {
        "surface" => s.surface = string(),
        "brief" => s.brief = string(),
        "patches" => s.patches = v.as_bool(),
        "worldStatus" => s.world_status = string(),
        "worldRev" => s.world_rev = v.as_i64(),
        "tipList" => s.tip_list = tips_of(v),
        "cheatsAllowed" => s.cheats_allowed = v.as_bool().unwrap_or(false),
        "name" => s.name = string(),
        "keepBusy" => s.keep_busy = v.as_bool().unwrap_or(false),
        "autopilot" => s.autopilot = v.as_bool().unwrap_or(false),
        "busy" => s.busy = v.as_bool().unwrap_or(false),
        "tick" => s.tick = v.as_i64().unwrap_or(0),
        "keepBusyState" => s.keep_busy_state = string(),
        other => panic!("scenario sets an unknown game field {other}"),
    }
}

fn normalize(text: &str) -> String {
    let a = regex::Regex::new(r"\(\d+ tokens, \d+\.\d+/s\)")
        .unwrap()
        .replace_all(text, "(N tokens, R/s)")
        .into_owned();
    let b = regex::Regex::new(r"\d+\.\d+s")
        .unwrap()
        .replace_all(&a, "Ns")
        .into_owned();
    regex::Regex::new(r"toolu_text_\d+")
        .unwrap()
        .replace_all(&b, "toolu_text_N")
        .into_owned()
}

fn read(dir: &TempDir, f: &str) -> Value {
    std::fs::read_to_string(dir.join(f))
        // (The turn records and the line of rewound.rs hold stamps from the clock: not compared.)
        .map(|t| Value::String(without_turns(&t)))
        .unwrap_or(Value::Null)
}

fn without_turns(text: &str) -> String {
    let turns =
        regex::Regex::new(r#","turns":\[(?:\[[^\]]*\],?)*\],"line":-?\d+(?:,"notice":"[^"]*")?"#)
            .unwrap();
    turns.replace(text, "").into_owned()
}

async fn run(sc: &Value) -> Value {
    let dir = TempDir::new("parity");
    let game = FakeGame::new();
    for (k, v) in sc["game"].as_object().cloned().unwrap_or_default() {
        set_game(&game, &k, &v);
    }
    // Tool results: per tool, the results in order (the last repeats).
    for (name, list) in sc["tools"].as_object().cloned().unwrap_or_default() {
        let queue: Rc<RefCell<Vec<Value>>> =
            Rc::new(RefCell::new(list.as_array().unwrap().clone()));
        game.on_tool(&name, move |_| {
            let r = {
                let mut q = queue.borrow_mut();
                if q.len() > 1 {
                    q.remove(0)
                } else {
                    q[0].clone()
                }
            };
            Box::pin(async move {
                if r["ok"] == true {
                    ToolResult::Ok(r["result"].clone())
                } else {
                    ToolResult::Err(r["error"].as_str().unwrap().into())
                }
            })
        });
    }
    let start = FakeApi::new(sc["model"].as_array().unwrap().clone());
    let profiles = sc["profiles"].as_object().cloned();
    let switcher = profiles.as_ref().map(|p| {
        let sw = FakeSwitcher::new(
            p.iter()
                .map(|(k, v)| (k.as_str(), agent_config(&v["config"])))
                .collect(),
        );
        for (name, v) in p {
            sw.api(name)
                .responses
                .borrow_mut()
                .extend(v["model"].as_array().cloned().unwrap_or_default());
        }
        sw
    });
    let logs: Rc<RefCell<Vec<String>>> = Default::default();
    let world: Option<WorldFacts> = None;
    let mut active = agent_config(&sc["config"]);
    let make = |active: &AgentConfig, logs: &Rc<RefCell<Vec<String>>>| {
        let agent = Rc::new(
            Agent::new(
                start.clone(),
                active.clone(),
                dir.path(),
                "s",
                catalog(),
                world.clone(),
                None,
            )
            .unwrap(),
        );
        let l2 = logs.clone();

        Runner::new(
            game.clone(),
            agent,
            RunnerOptions {
                log: Some(Rc::new(move |l| l2.borrow_mut().push(l.to_string()))),
                store: Some(Box::new(FileStore(dir.join("s.state")))),
                profiles: switcher.clone().map(|s| s as Rc<dyn ProfileSwitcher>),
                on_status: None,
            },
        )
    };
    let mut runner = make(&active, &logs);
    // The traces switched inside the next tick, after its poll: the switch is made there.
    let mut switching: Option<String> = None;
    for step in sc["steps"].as_array().unwrap() {
        if step["tick"] == true {
            runner.tick().await.unwrap();
            if let Some(name) = switching.take() {
                switch(&runner, switcher.as_ref().unwrap(), &name)
                    .await
                    .unwrap();
            }
        } else if step["idle"] == true {
            runner.idle().await;
        } else if let Some(p) = step.get("push") {
            game.push(
                p["kind"].as_str().unwrap(),
                p.get("data").cloned().unwrap_or(json!({})),
            );
        } else if let Some(set) = step.get("set") {
            for (k, v) in set.as_object().unwrap() {
                set_game(&game, k, v);
            }
        } else if let Some(name) = step["switch"].as_str() {
            switching = Some(name.to_string());
            active = agent_config(&sc["profiles"][name]["config"]);
        } else if step["restart"] == true {
            runner.shutdown().await.unwrap();
            runner = make(&active, &logs);
        } else if step["close"] == true {
            runner.shutdown().await.unwrap();
        } else if let Some(ms) = step["sleep"].as_u64() {
            sleep(ms).await;
        }
    }
    let mut requests = Map::new();
    requests.insert(
        "start".into(),
        Value::Array(start.requests.borrow().clone()),
    );
    let mut bodies = Map::new();
    let mut openai = |name: &str, cfg: &AgentConfig, reqs: Vec<Value>| {
        if cfg.provider.as_deref() == Some("openai") {
            let effort = cfg.openai.as_ref().and_then(|o| o.effort.clone());
            bodies.insert(
                name.into(),
                Value::Array(reqs.iter().map(|r| to_chat(r, effort.as_deref())).collect()),
            );
        }
    };
    openai(
        "start",
        &agent_config(&sc["config"]),
        start.requests.borrow().clone(),
    );
    if let (Some(sw), Some(p)) = (&switcher, &profiles) {
        for name in p.keys() {
            let reqs = sw.api(name).requests.borrow().clone();
            requests.insert(name.clone(), Value::Array(reqs.clone()));
            openai(name, &agent_config(&p[name]["config"]), reqs);
        }
    }
    let s = game.s.borrow();
    let mut out = Map::new();
    out.insert(
        "said".into(),
        Value::Array(s.said.iter().map(|(t, p)| json!([t, p])).collect()),
    );
    out.insert("statuses".into(), json!(s.statuses));
    out.insert(
        "calls".into(),
        Value::Array(
            s.calls
                .iter()
                .map(|(n, a)| json!({"name": n, "args": a}))
                .collect(),
        ),
    );
    out.insert("logged".into(), json!(s.logged));
    out.insert("thinking".into(), json!(s.thinking));
    out.insert("cheatsSent".into(), json!(s.cheats_sent));
    out.insert("worldCalls".into(), json!(s.world_calls));
    out.insert("tipCalls".into(), json!(s.tip_calls));
    out.insert("requests".into(), Value::Object(requests));
    out.insert("openaiBodies".into(), Value::Object(bodies));
    out.insert("conversation".into(), read(&dir, "s.json"));
    out.insert("previous".into(), read(&dir, "s.prev.json"));
    out.insert("state".into(), read(&dir, "s.state"));
    wire::parse(&normalize(&wire::stringify(&Value::Object(out)))).unwrap()
}

/// The frozen expected values with the prompt revisions applied. The fingerprint is replaced only where the frozen one
/// is the digest of a frozen system prompt of the same trace, so any other change to it still fails.
fn revise_expected(expected: &mut Value) {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/prompt-parity.json"
    ))
    .unwrap();
    let parity = wire::parse(&text).unwrap();
    let baseline = parity["system"].as_str().unwrap();
    let tools = wire::stringify(&Value::Array(catalog().claude_tools(false)));
    // The fingerprint covers the prompt without the local options.
    let digest = |system: &str| {
        let options = local_options(true);
        let head = system.strip_suffix(&options).unwrap_or(system);
        wire::digest16(&[head, &tools])
    };
    let mut fingerprints = Vec::new();
    let mut system = |v: &mut Value| {
        let Some(old) = v.as_str() else { return };
        if let Some(new) = revisions::revise(baseline, old) {
            fingerprints.push((digest(old), digest(&new)));
            *v = Value::String(new);
        }
    };
    for list in expected["requests"].as_object_mut().unwrap().values_mut() {
        for request in list.as_array_mut().unwrap() {
            match request.get_mut("system") {
                Some(Value::Array(blocks)) => {
                    blocks
                        .iter_mut()
                        .filter_map(|b| b.get_mut("text"))
                        .for_each(&mut system);
                }
                Some(v) => system(v),
                None => {}
            }
        }
    }
    let bodies = expected["openaiBodies"].as_object_mut().unwrap();
    for list in bodies.values_mut() {
        for body in list.as_array_mut().unwrap() {
            let messages = body["messages"].as_array_mut().unwrap();
            for message in messages.iter_mut().filter(|m| m["role"] == "system") {
                system(&mut message["content"]);
            }
        }
    }
    if let Some(saved) = expected["conversation"].as_str() {
        let field = |f: &str| format!("\"fingerprint\":\"{f}\"");
        if let Some((old, new)) = fingerprints
            .iter()
            .find(|(old, _)| saved.contains(&field(old)))
        {
            expected["conversation"] = Value::String(saved.replacen(&field(old), &field(new), 1));
        }
    }
}

/// Records of finished jobs the frozen traces don't have: a job's name is words with spaces, which `completion` refused
/// until 0.2.80, so none was kept: (trace, the message the event came with, the record).
const DONE_SINCE: [(&str, u64, &str); 4] = [
    ("restart_state", 2, "job_done: mining iron-ore"),
    ("claude_events", 2, "job_done: mining coal"),
    ("local_flow", 5, "job_done: mining wood"),
    ("local_flow", 12, "job_done: mining wood"),
];

fn revise_done(name: &str, conversation: &mut Value) {
    let since: Vec<_> = DONE_SINCE.iter().filter(|d| d.0 == name).collect();
    if since.is_empty() {
        return;
    }
    let mut file = wire::parse(conversation.as_str().unwrap()).unwrap();
    for (_, at, text) in since {
        let kept = file.as_object_mut().unwrap();
        let done = kept.entry("done").or_insert_with(|| Value::Array(vec![]));
        let done = done.as_array_mut().unwrap();
        let before = done.partition_point(|d| d["at"].as_u64() <= Some(*at));
        done.insert(before, json!({"at": at, "text": text}));
    }
    *conversation = Value::String(wire::stringify(&file));
}

/// The same in what was sent: the summaries of the trace's shortened chat now name the last job that finished for "get coal", and list the jobs
/// that finished (one by the first summary, two once "hello" is in it too). Returns how many summaries were revised.
fn revise_summaries(value: &mut Value) -> usize {
    match value {
        Value::String(s) if s.starts_with("[Prior conversation]") && s.contains("get coal [") => {
            let twice = if s.contains("Your owner: hello") {
                " (x2)"
            } else {
                ""
            };
            let header = s.replace(
                "past: all closed, done, failed or replaced by a newer one;",
                "past: all closed;",
            );
            *s = header.replace(
                "get coal [replaced]",
                "get coal [last job finished: mining wood]",
            ) + &format!("\nFinished:\n- job_done: mining wood{twice}");
            1
        }
        Value::Array(a) => a.iter_mut().map(revise_summaries).sum(),
        Value::Object(o) => o.values_mut().map(revise_summaries).sum(),
        _ => 0,
    }
}

/// The same in the hand-off of the trace's model switch: the older request names its finished job, and the section of the
/// newer ones has a shorter title. Returns how many summaries were revised.
fn revise_handoffs(value: &mut Value) -> usize {
    match value {
        Value::String(s) if s.starts_with("[Prior conversation]") => {
            let before = s.clone();
            *s = s
                .replace(
                    "- Your owner: mine coal\n",
                    "- Your owner: mine coal [last job finished: mine]\n",
                )
                .replace(
                    "Asked after the last finished job (may still be open):",
                    "May still be open:",
                );
            usize::from(*s != before)
        }
        Value::Array(a) => a.iter_mut().map(revise_handoffs).sum(),
        Value::Object(o) => o.values_mut().map(revise_handoffs).sum(),
        _ => 0,
    }
}

/// Event sentences reworded since: what the window has said is now a note on the event, not a second text of it.
fn revise_events(v: &mut Value) {
    match v {
        Value::String(s) => {
            *s = s.replace(
                "Tell your owner in a sentence what it waits for; autopilot carries on by itself once that's done.",
                "It carries on by itself once that's done.",
            );
        }
        Value::Array(a) => a.iter_mut().for_each(revise_events),
        Value::Object(o) => o.values_mut().for_each(revise_events),
        _ => {}
    }
}

async fn check(name: &str) {
    let text = std::fs::read_to_string(format!(
        "{}/tests/fixtures/traces/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let mut fixture = wire::parse(&text).unwrap();
    revise_expected(&mut fixture["expected"]);
    revise_events(&mut fixture["expected"]);
    revisions::revise_said(&mut fixture["expected"]["said"]);
    revise_done(name, &mut fixture["expected"]["conversation"]);
    if name == "local_flow" {
        let revised = revise_summaries(&mut fixture["expected"]["requests"]);
        assert!(revised > 0, "the revision no longer applies");
    }
    if name == "switch_handoff" {
        let revised = revise_handoffs(&mut fixture["expected"]["requests"]);
        assert!(revised > 0, "the revision no longer applies");
    }
    let got = run(&fixture["scenario"]).await;
    let expected = &fixture["expected"];
    // Each part separately, as bytes (key order included), so a failure names what differs.
    for key in [
        "said",
        "statuses",
        "calls",
        "logged",
        "thinking",
        "cheatsSent",
        "worldCalls",
        "tipCalls",
        "state",
        "conversation",
        "previous",
        "openaiBodies",
        "requests",
    ] {
        let (g, e) = (wire::stringify(&got[key]), wire::stringify(&expected[key]));
        if g != e {
            let at = g
                .bytes()
                .zip(e.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(g.len().min(e.len()));
            let ctx = |s: &str| {
                wire::slice(
                    s,
                    at.saturating_sub(120) as isize,
                    Some((at + 160) as isize),
                )
            };
            panic!(
                "{name}: `{key}` differs at byte {at}\n rust: …{}\n  ts : …{}",
                ctx(&g),
                ctx(&e)
            );
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn trace_claude_basic() {
    local(check("claude_basic")).await;
}

#[tokio::test(flavor = "current_thread")]
async fn trace_claude_events() {
    local(check("claude_events")).await;
}

#[tokio::test(flavor = "current_thread")]
async fn trace_local_flow() {
    local(check("local_flow")).await;
}

#[tokio::test(flavor = "current_thread")]
async fn trace_openai_flow() {
    local(check("openai_flow")).await;
}

#[tokio::test(flavor = "current_thread")]
async fn trace_switch_handoff() {
    local(check("switch_handoff")).await;
}

#[tokio::test(flavor = "current_thread")]
async fn trace_restart_state() {
    local(check("restart_state")).await;
}
