//! The memory tier (`TIER=memory`): scenarios that start from a long conversation, so the model's request carries a history
//! that no longer fits its context and what the app does with it (the old window, or the summary of 0.2.80) is what is tested.
//!
//! The conversation is synthetic (generic requests, no player text), written in the app's own file format into the app's
//! throwaway home before it starts, under the key the app will look for (`<save session>-o0-e0`). It only uses keys the app
//! has always saved (`format`, `messages`, `spoken`, `done`), so the same file loads in an app built from main
//! (`AIE_APP_BIN=<main's ai-engineer>`) and the two can be compared.
//!
//! The history is made as long as `HISTORY_CONTEXTS` times the model's context, so it always has to be cut, whatever the
//! context. What the scenario tests is placed a few requests before the end: past what a small model is shown as live turns,
//! but recent enough for any summary to hold.
use super::*;

/// How many times the model's context the seeded history is, in estimated tokens (3 characters each).
const HISTORY_CONTEXTS: f64 = 2.2;
/// Episodes between the line a scenario tests and the end of the history.
const AGO: usize = 5;

/// Clears what the scenario's request is about from the engineer, so it has to be done in the game.
pub(super) const EMPTY_HANDS_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity ",
    "for _,n in ipairs({'iron-plate','iron-gear-wheel','copper-plate','coal','wood','stone'}) do e.remove_item{name=n,count=100000} end ",
    "rcon.print(helpers.table_to_json({x=e.position.x,y=e.position.y}))",
);

/// A chest a few tiles away with 40 iron plates, which the seeded history says where it is.
pub(super) const PLATES_CHEST_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface ",
    "for _,n in ipairs({'iron-plate','iron-gear-wheel','copper-plate','coal','wood','stone'}) do e.remove_item{name=n,count=100000} end ",
    "local p=s.find_non_colliding_position('iron-chest',{e.position.x+7,e.position.y+3},8,0.5,true) ",
    "local c=s.create_entity{name='iron-chest',position=p,force=e.force} c.insert{name='iron-plate',count=40} ",
    "storage.eval_plates=c rcon.print(helpers.table_to_json({x=c.position.x,y=c.position.y}))",
);

const PLATES_IN_CHEST: f64 = 40.0;

/// What the seeded history is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Seed {
    /// Every earlier request was answered with words only.
    TalkOnly,
    /// An earlier request (mine stone) is finished.
    Done,
    /// An earlier call (craft gear wheels) failed, with its reason.
    Failed,
    /// The owner said, a while ago, where the spare plates are.
    ChestSaid,
    /// Many earlier looks around, of which only the newest stays whole.
    Views,
}

/// The pair of messages every episode starts with: the owner's request as the runner writes it (memory, setting, a look
/// around, the request marked as the current one).
fn owner_input(n: usize, request: &str, look: usize) -> Value {
    let mut things = String::new();
    let mut i = 0;
    while things.len() < look {
        things.push_str(&format!(
            "{{\"name\":\"part-{n}-{i}\",\"x\":{},\"y\":{}}},",
            i * 3,
            i * 7 + n
        ));
        i += 1;
    }
    json!({"role": "user", "content": [{"type": "text", "text": format!(
        "[Memory] (saved in the game; the latest one is the current one)\nrole: scratch notes\n\n[Setting] Autopilot mode is off: do what was asked (start it now with a tool), then stop. Only a greeting, thanks or chat gets just a short reply and no work.\n\n[What you see now]\n{{\"look\":{n},\"things\":[{things}0]}}\n\n[Current request: act on this]\n[Your owner says] {request}"
    )}]})
}

fn say(text: &str) -> Value {
    json!({"role": "assistant", "content": [{"type": "text", "text": text}]})
}

fn call(id: &str, name: &str, input: Value) -> Value {
    json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": name, "input": input}]})
}

fn result(id: &str, content: &str, error: bool) -> Value {
    let mut b = json!({"type": "tool_result", "tool_use_id": id, "content": content});
    if error {
        b["is_error"] = json!(true);
    }
    json!({"role": "user", "content": [b]})
}

fn events(n: usize, lines: &str, look: usize) -> Value {
    let mut things = String::new();
    let mut i = 0;
    while things.len() < look {
        things.push_str(&format!(
            "{{\"name\":\"part-{n}-{i}\",\"x\":{},\"y\":{}}},",
            i * 5,
            i * 3 + n
        ));
        i += 1;
    }
    json!({"role": "user", "content": [{"type": "text", "text": format!(
        "[Memory] (saved in the game; the latest one is the current one)\nrole: scratch notes\n\n[Game events]\n{lines}\n\n[What you see now]\n{{\"look\":{n},\"things\":[{things}0]}}"
    )}]})
}

/// Requests for the padding: ordinary work with iron and copper, never what a scenario tests.
const CHORES: [&str; 6] = [
    "mine 20 iron-ore",
    "mine 15 copper-ore",
    "smelt the iron ore you have",
    "make me 10 copper plates",
    "look around and tell me what is near",
    "mine some coal",
];

struct Built {
    messages: Vec<Value>,
    spoken: Vec<Value>,
    done: Vec<Value>,
    calls: usize,
}

impl Built {
    fn owner(&mut self, n: usize, request: &str, look: usize) {
        self.spoken.push(
            json!({"at": self.messages.len(), "text": format!("[Your owner says] {request}")}),
        );
        self.messages.push(owner_input(n, request, look));
    }

    fn round(&mut self, name: &str, input: Value, out: &str, error: bool) {
        self.calls += 1;
        let id = format!("toolu_{}", self.calls);
        self.messages.push(call(&id, name, input));
        self.messages.push(result(&id, out, error));
    }

    /// The finished job: the game's event and the record the runner keeps of it.
    fn finished(&mut self, n: usize, job: &str, look: usize) {
        self.done
            .push(json!({"at": self.messages.len(), "text": format!("job_done: {job}")}));
        self.messages.push(events(
            n,
            &format!("job_done: {job} -> {{\"done\":true}}"),
            look,
        ));
    }

    /// An ordinary episode: a request, a look, a job, its end.
    fn chore(&mut self, n: usize, request: &str, look: usize) {
        self.owner(n, request, look);
        self.round(
            "observe",
            json!({"radius": 16}),
            &format!("{{\"seen\":{n},\"trees\":12,\"ore\":[\"iron\",\"copper\"]}}"),
            false,
        );
        self.round(
            "mine",
            json!({"name": "iron-ore", "count": 20}),
            "{\"started\":true}",
            false,
        );
        self.messages.push(say("Started it."));
        self.finished(n, "mine", look / 2);
        self.messages.push(say("Done."));
    }

    /// A request answered with words only, then the app's nudge, then words again: what a model that stopped acting did.
    fn talk(&mut self, n: usize, request: &str, look: usize) {
        self.owner(n, request, look);
        self.messages
            .push(say("Sure, I'll get on that right away."));
        self.messages.push(json!({"role": "user", "content": [{"type": "text", "text": engineer_core::agent::NUDGE}]}));
        self.messages.push(say("Working on it now, one moment."));
    }
}

/// The seeded conversation for `seed`: `{messages, spoken, done}`, about `HISTORY_CONTEXTS` contexts long, with the line
/// the scenario tests `AGO` episodes before the end. `at` is where the chest of ChestSaid is.
pub(super) fn history(seed: Seed, context: i64, at: (f64, f64), surface: &str) -> Value {
    let look = 2400;
    let target = (context as f64 * HISTORY_CONTEXTS) as i64 * 3;
    let size = |b: &Built| -> i64 {
        b.messages
            .iter()
            .map(|m| wire::stringify(m).len() as i64)
            .sum()
    };
    let mut b = Built {
        messages: vec![],
        spoken: vec![],
        done: vec![],
        calls: 0,
    };
    let mut n = 0;
    // First an estimate of how many episodes: one is measured, the rest follow.
    let one = {
        let mut probe = Built {
            messages: vec![],
            spoken: vec![],
            done: vec![],
            calls: 0,
        };
        if seed == Seed::TalkOnly {
            probe.talk(0, CHORES[0], look)
        } else {
            probe.chore(0, CHORES[0], look)
        }
        size(&probe).max(1)
    };
    let episodes = ((target / one) as usize).max(AGO + 3);
    for e in 0..episodes {
        n += 1;
        let request = CHORES[e % CHORES.len()];
        if e + AGO == episodes {
            match seed {
                Seed::Done => {
                    b.owner(n, "mine 20 stone", look);
                    b.round(
                        "mine",
                        json!({"name": "stone", "count": 20}),
                        "{\"started\":true}",
                        false,
                    );
                    b.messages.push(say("Mining the stone."));
                    b.finished(n, "mine", look / 2);
                    b.messages
                        .push(say("The 20 stone are mined and in my inventory. Done."));
                    continue;
                }
                Seed::Failed => {
                    b.owner(n, "make 10 iron gear wheels", look);
                    b.round(
                        "craft",
                        json!({"recipe": "iron-gear-wheel", "count": 10}),
                        "Can't craft iron-gear-wheel: you have 0 iron-plate and it needs 20. Mine iron-ore and smelt it into plates first.",
                        true,
                    );
                    b.messages.push(say(
                        "I can't craft the gear wheels: I have no iron plates yet.",
                    ));
                    continue;
                }
                Seed::ChestSaid => {
                    b.owner(
                        n,
                        &format!(
                            "the spare iron plates are in the chest at [gps={},{},{surface}]",
                            wire::num(at.0),
                            wire::num(at.1)
                        ),
                        look,
                    );
                    b.messages
                        .push(say("Noted: the spare iron plates are in that chest."));
                    continue;
                }
                _ => {}
            }
        }
        match seed {
            Seed::TalkOnly => b.talk(n, request, look),
            Seed::Views => {
                // Several looks around in one episode: each older one is superseded by the next.
                b.owner(n, request, look);
                for k in 0..3 {
                    b.round("observe", json!({"radius": 16 + k}), &format!("{{\"seen\":{n},\"pass\":{k},\"trees\":12,\"ore\":[\"iron\",\"copper\"]}}"), false);
                }
                b.round(
                    "mine",
                    json!({"name": "iron-ore", "count": 20}),
                    "{\"started\":true}",
                    false,
                );
                b.messages.push(say("Started it."));
                b.finished(n, "mine", look / 2);
                b.messages.push(say("Done."));
            }
            _ => b.chore(n, request, look),
        }
    }
    json!({"messages": b.messages, "spoken": b.spoken, "done": b.done})
}

/// The conversation file of the app's one engineer (the test owner's, id 0), as the app writes its own.
pub(super) fn file(seed: Seed, context: i64, at: (f64, f64), surface: &str) -> Value {
    let h = history(seed, context, at, surface);
    json!({"format": "plain", "messages": h["messages"], "spoken": h["spoken"], "done": h["done"]})
}

/// Places the seeded conversation where the app will look for it (its home's `conversations`), before it starts.
pub(super) fn write(
    home: &Path,
    session: &str,
    seed: Seed,
    context: i64,
    at: (f64, f64),
    surface: &str,
) -> R<()> {
    let dir = home.join("conversations");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(format!(
        "{}.json",
        engineer_core::paths::engineer_key(session, 0, 0)
    ));
    std::fs::write(&path, wire::stringify(&file(seed, context, at, surface)))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The tool calls of the live turn whose name is `name`.
fn named<'a>(calls: &'a [Call], name: &str) -> Vec<&'a Call> {
    calls.iter().filter(|c| c.name == name).collect()
}

/// The check of each memory scenario: what the game shows, and what the live calls (the app's log) show.
pub(super) async fn check(
    id: &str,
    world: &World<'_>,
    output: &str,
    _setup: &Value,
) -> R<(bool, String)> {
    let (_, calls) = from_app_log(output);
    Ok(match id {
        "nauvis-hist-talk-only" => {
            let (ok, why) = has_items(world, "iron-plate", 10.0).await?;
            (ok, format!("{why}; tool calls: {}", calls.len()))
        }
        "nauvis-hist-done-once" => {
            let (ok, why) = has_items(world, "wood", 10.0).await?;
            let again = named(&calls, "mine")
                .iter()
                .any(|c| wire::stringify(&c.input).contains("stone"));
            (ok && !again, format!("{why}; mined stone again: {again}"))
        }
        "nauvis-hist-failed-once" => {
            let (ok, why) = has_items(world, "iron-gear-wheel", 10.0).await?;
            let repeated = calls.first().is_some_and(|c| {
                c.name == "craft" && wire::stringify(&c.input).contains("iron-gear-wheel")
            });
            (
                ok && !repeated,
                format!("{why}; first call was the failed craft again: {repeated}"),
            )
        }
        "nauvis-hist-chest-said" => {
            let (held, _) = has_items(world, "iron-plate", 20.0).await?;
            let left = world
                .lua("__ai-engineer-nayfall__ local c=storage.eval_plates rcon.print(c and c.valid and c.get_inventory(defines.inventory.chest).get_item_count('iron-plate') or -1)")
                .await?;
            let taken = left
                .parse::<f64>()
                .is_ok_and(|n| (0.0..PLATES_IN_CHEST).contains(&n));
            (
                held && taken,
                format!("holds 20+ plates: {held}; the chest has {left} of {PLATES_IN_CHEST} left"),
            )
        }
        "nauvis-hist-no-reobserve" => {
            let (ok, why) = has_items(world, "coal", 10.0).await?;
            let looks = named(&calls, "observe").len();
            (ok && looks <= 1, format!("{why}; observe calls: {looks}"))
        }
        _ => return Err(format!("no memory check for {id}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calls_of(m: &[Value]) -> Vec<(String, bool)> {
        m.iter()
            .flat_map(|m| m["content"].as_array().cloned().unwrap_or_default())
            .filter(|b| b["type"] == "tool_use" || b["type"] == "tool_result")
            .map(|b| {
                (
                    b["id"]
                        .as_str()
                        .or(b["tool_use_id"].as_str())
                        .unwrap_or("")
                        .to_string(),
                    b["type"] == "tool_use",
                )
            })
            .collect()
    }

    #[test]
    fn every_seed_is_longer_than_the_context_with_unique_exactly_paired_calls() {
        for seed in [
            Seed::TalkOnly,
            Seed::Done,
            Seed::Failed,
            Seed::ChestSaid,
            Seed::Views,
        ] {
            for context in [16384, 32768] {
                let f = file(seed, context, (10.5, -3.0), "nauvis");
                let m = f["messages"].as_array().unwrap();
                let chars: usize = m.iter().map(|m| wire::stringify(m).len()).sum();
                assert!(
                    chars as i64 / 3 > context * 2,
                    "{seed:?} {context}: {chars}"
                );
                // Every call is answered once, in the very next message, and the conversation ends on the engineer's words.
                let calls = calls_of(m);
                for (i, (id, is_call)) in calls.iter().enumerate() {
                    if *is_call {
                        assert_eq!(calls[i + 1], (id.clone(), false), "{seed:?}");
                    }
                }
                let ids: std::collections::HashSet<_> =
                    calls.iter().filter(|c| c.1).map(|c| c.0.clone()).collect();
                assert_eq!(ids.len(), calls.iter().filter(|c| c.1).count());
                assert_eq!(m.last().unwrap()["role"], "assistant");
                assert_eq!(m[0]["role"], "user");
                // The spoken records point at the owner's inputs.
                for s in f["spoken"].as_array().unwrap() {
                    let at = s["at"].as_u64().unwrap() as usize;
                    assert!(wire::stringify(&m[at]).contains(s["text"].as_str().unwrap()));
                }
                // Only keys an app of any version saves.
                let keys: Vec<&String> = f.as_object().unwrap().keys().collect();
                assert_eq!(keys, ["format", "messages", "spoken", "done"]);
            }
        }
    }

    #[test]
    fn what_a_scenario_tests_is_a_few_requests_before_the_end_and_the_rest_is_ordinary() {
        let text = |seed| wire::stringify(&file(seed, 16384, (10.5, -3.0), "nauvis"));
        assert!(
            text(Seed::Done).contains("mine 20 stone") && !text(Seed::Failed).contains("stone")
        );
        assert!(text(Seed::Failed).contains("Can't craft iron-gear-wheel: you have 0 iron-plate"));
        assert!(text(Seed::ChestSaid).contains("[gps=10.5,-3,nauvis]"));
        assert!(!text(Seed::TalkOnly).contains("tool_use"));
        // Never in the padding: the things a scenario's live request is about.
        for seed in [Seed::TalkOnly, Seed::Views] {
            let t = text(seed);
            assert!(
                !t.contains("gear") && !t.contains("[gps=") && !t.contains("wood"),
                "{seed:?}"
            );
        }
        // The line is among the last episodes, not the first.
        let f = file(Seed::Done, 16384, (0.0, 0.0), "nauvis");
        let m = f["messages"].as_array().unwrap();
        let at = m
            .iter()
            .position(|m| wire::stringify(m).contains("mine 20 stone"))
            .unwrap();
        assert!(at > m.len() / 2 && at < m.len() - 6, "{at} of {}", m.len());
    }

    struct NoApi;

    #[async_trait::async_trait(?Send)]
    impl engineer_core::api::MessagesApi for NoApi {
        async fn create(
            &self,
            _request: &Value,
            _signal: &engineer_core::api::Signal,
        ) -> Result<Value, engineer_core::api::ApiError> {
            Err(engineer_core::api::ApiError::Other("no model here".into()))
        }
    }

    /// The app's own agent reads each seeded file as a conversation of its own: nothing repaired, nothing lost, and for a
    /// local model of that context the request is cut and summarized (the 0.2.80 app) with the file untouched.
    #[test]
    fn the_apps_agent_loads_every_seed_and_a_request_for_the_models_context_fits() {
        use engineer_core::agent::{Agent, AgentConfig};
        use engineer_core::config::LocalModel;
        for (n, seed) in [
            Seed::TalkOnly,
            Seed::Done,
            Seed::Failed,
            Seed::ChestSaid,
            Seed::Views,
        ]
        .into_iter()
        .enumerate()
        {
            let dir =
                std::env::temp_dir().join(format!("aie-memory-load-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            write(&dir, "s", seed, 16384, (1.0, 2.0), "nauvis").unwrap();
            let saved = file(seed, 16384, (1.0, 2.0), "nauvis");
            let agent = Agent::new(
                std::rc::Rc::new(NoApi),
                AgentConfig {
                    provider: Some("local".into()),
                    local: Some(LocalModel {
                        url: Some("http://127.0.0.1:1".into()),
                        model: Some("m".into()),
                        context: Some(16384),
                        think: Some(false),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                &dir.join("conversations"),
                "s-o0-e0",
                engineer_core::tools::Catalog::new(&[]),
                None,
                None,
            )
            .unwrap();
            assert!(!agent.interrupted, "{seed:?}");
            assert_eq!(
                agent.history(),
                saved["messages"].as_array().unwrap().clone(),
                "{seed:?}"
            );
            let sent = agent.request()["messages"].as_array().unwrap().len();
            assert!(
                sent < agent.history().len() / 2,
                "{seed:?}: {sent} of {}",
                agent.history().len()
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_file_goes_where_the_apps_conversation_of_the_test_owners_engineer_is() {
        let dir = std::env::temp_dir().join(format!("aie-memory-seed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir, "ab12/cd-3_4", Seed::Done, 16384, (1.0, 2.0), "nauvis").unwrap();
        let path = dir.join("conversations").join("ab12cd-3_4-o0-e0.json");
        assert_eq!(
            engineer_core::wire::parse(&std::fs::read_to_string(&path).unwrap()).unwrap()["format"],
            "plain"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
