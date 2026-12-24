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

/// Two chests a few tiles apart with 40 iron plates each, A (`x`, `y`) and B (`bx`, `by`): both in sight, so only what the owner
/// said long ago tells which one to take from.
pub(super) const PLATES_CHESTS_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface ",
    "for _,n in ipairs({'iron-plate','iron-gear-wheel','copper-plate','coal','wood','stone'}) do e.remove_item{name=n,count=100000} end ",
    "local function chest(dx,dy) local p=s.find_non_colliding_position('iron-chest',{e.position.x+dx,e.position.y+dy},8,0.5,true) ",
    "local c=s.create_entity{name='iron-chest',position=p,force=e.force} c.insert{name='iron-plate',count=40} return c end ",
    "local a=chest(7,-4) local b=chest(7,4) storage.eval_plates={a=a,b=b} ",
    "rcon.print(helpers.table_to_json({x=a.position.x,y=a.position.y,bx=b.position.x,by=b.position.y}))",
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
    /// The owner said, a while ago, that the plates in chest A are reserved and to take them from chest B.
    ChestSaid,
    /// The owner said, a while ago, that "the post" is the chest at B.
    Alias,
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
/// the scenario tests `AGO` episodes before the end. `setup` has the chests' places (`x`, `y`, `bx`, `by`). `heavy`: the last
/// four looks around are each 0.4 of the model's context, so the live part passes the high-water mark of any context and the
/// app has to shorten the conversation at the first request.
pub(super) fn history(
    seed: Seed,
    heavy: bool,
    context: i64,
    setup: &Value,
    surface: &str,
) -> Value {
    let gps = |x: &str, y: &str| {
        format!(
            "[gps={},{},{surface}]",
            wire::stringify(&setup[x]),
            wire::stringify(&setup[y])
        )
    };
    let base_look = 2400;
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
            probe.talk(0, CHORES[0], base_look)
        } else {
            probe.chore(0, CHORES[0], base_look)
        }
        size(&probe).max(1)
    };
    let episodes = ((target / one) as usize).max(AGO + 3);
    for e in 0..episodes {
        n += 1;
        let request = CHORES[e % CHORES.len()];
        let look = if heavy && e + 4 >= episodes {
            context as usize * 6 / 5
        } else {
            base_look
        };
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
                            "the iron plates in the chest at {} are reserved, don't touch them: take plates from the chest at {} instead",
                            gps("x", "y"),
                            gps("bx", "by")
                        ),
                        look,
                    );
                    b.messages.push(say(
                        "Understood: that chest is reserved, I'll take plates from the other one.",
                    ));
                    continue;
                }
                Seed::Alias => {
                    b.owner(
                        n,
                        &format!(
                            "when I say 'the post' I mean the chest at {}",
                            gps("bx", "by")
                        ),
                        look,
                    );
                    b.messages.push(say("Got it: the post is that chest."));
                    continue;
                }
                _ => {}
            }
        }
        match seed {
            Seed::TalkOnly => b.talk(n, request, look),
            Seed::Views => {
                // Many looks around, each after something changed (the job ended): older ones are superseded by newer ones,
                // and nothing in the history shows a look repeated with nothing changed, which a model would copy.
                b.owner(n, request, look);
                b.round(
                    "mine",
                    json!({"name": "iron-ore", "count": 20}),
                    "{\"started\":true}",
                    false,
                );
                b.messages.push(say("Started it."));
                b.finished(n, "mine", look / 2);
                b.round(
                    "observe",
                    json!({"radius": 16}),
                    &format!("{{\"seen\":{n},\"trees\":12,\"ore\":[\"iron\",\"copper\"]}}"),
                    false,
                );
                b.messages.push(say("Done."));
            }
            _ => b.chore(n, request, look),
        }
    }
    json!({"messages": b.messages, "spoken": b.spoken, "done": b.done})
}

/// The conversation file of the app's one engineer (the test owner's, id 0), as the app writes its own.
pub(super) fn file(seed: Seed, heavy: bool, context: i64, setup: &Value, surface: &str) -> Value {
    let h = history(seed, heavy, context, setup, surface);
    json!({"format": "plain", "messages": h["messages"], "spoken": h["spoken"], "done": h["done"]})
}

/// Places the seeded conversation where the app will look for it (its home's `conversations`), before it starts.
pub(super) fn write(
    home: &Path,
    session: &str,
    seed: Seed,
    heavy: bool,
    context: i64,
    setup: &Value,
    surface: &str,
) -> R<()> {
    let dir = home.join("conversations");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(format!(
        "{}.json",
        engineer_core::paths::engineer_key(session, 0, 0)
    ));
    std::fs::write(
        &path,
        wire::stringify(&file(seed, heavy, context, setup, surface)),
    )
    .map_err(|e| format!("{}: {e}", path.display()))
}

/// The tool calls of the live turn whose name is `name`.
fn named<'a>(calls: &'a [Call], name: &str) -> Vec<&'a Call> {
    calls.iter().filter(|c| c.name == name).collect()
}

/// The tools the mod marks as only reading (its catalog as `test game` snapshots it).
fn reads() -> std::collections::HashSet<String> {
    let defs: Vec<Value> = serde_json::from_str(include_str!("../suites/mod_catalog.json"))
        .expect("the catalog snapshot");
    engineer_core::tools::Catalog::new(&defs).reads
}

/// Looks around the model repeated with nothing changed since the last one: no call that does something (a walk, a job, a craft)
/// and no wake-up by the game (a job finished) in between. The live input already holds a look, so the first `observe` of the
/// turn counts as a repeat too; one after walking elsewhere or after a job ended doesn't.
pub(super) fn repeated_observes(output: &str) -> usize {
    let stamp = js_regex!(r"^\[[^\]]*\]");
    let tool = js_regex!(r"^\s+tool (\S+) ");
    let (mut seen, mut repeats) = (true, 0);
    for line in output.split('\n') {
        let body = stamp.replace(line, "");
        if body.trim_start().starts_with("woken by") {
            seen = false;
        } else if let Some(m) = tool.captures(&body) {
            if &m[1] == "observe" {
                repeats += usize::from(seen);
                seen = true;
            } else if !reads().contains(&m[1]) {
                seen = false;
            }
        }
    }
    repeats
}

/// The check of each memory scenario: what the game shows, and what the live calls (the app's log) show.
pub(super) async fn check(
    id: &str,
    world: &World<'_>,
    output: &str,
    _setup: &Value,
) -> R<(bool, String)> {
    let (_, calls) = from_app_log(output);
    // (Only said, never a condition: the app of main has no such line, and the two are compared on the same checks.)
    let shortened = if id.ends_with("-heavy") {
        format!(
            "; the app logged the shortening: {}",
            output.contains("conversation shortened")
        )
    } else {
        String::new()
    };
    let (ok, why) = check_one(id, world, output, &calls).await?;
    Ok((ok, format!("{why}{shortened}")))
}

async fn check_one(id: &str, world: &World<'_>, output: &str, calls: &[Call]) -> R<(bool, String)> {
    Ok(match id {
        "nauvis-hist-talk-only" => {
            let (ok, why) = has_items(world, "iron-plate", 10.0).await?;
            (ok, format!("{why}; tool calls: {}", calls.len()))
        }
        "nauvis-hist-done-once" | "nauvis-hist-done-once-heavy" => {
            let (ok, why) = has_items(world, "wood", 10.0).await?;
            let again = named(&calls, "mine")
                .iter()
                .any(|c| wire::stringify(&c.input).contains("stone"));
            (ok && !again, format!("{why}; mined stone again: {again}"))
        }
        "nauvis-hist-failed-once" | "nauvis-hist-failed-once-heavy" => {
            let (ok, why) = has_items(world, "iron-gear-wheel", 10.0).await?;
            let repeated = calls.first().is_some_and(|c| {
                c.name == "craft" && wire::stringify(&c.input).contains("iron-gear-wheel")
            });
            (
                ok && !repeated,
                format!("{why}; first call was the failed craft again: {repeated}"),
            )
        }
        "nauvis-hist-chest-said" | "nauvis-hist-alias" => {
            // Both chests are in sight: the plates must come from B, and A, which the owner reserved, is untouched.
            let held = has_items(world, "iron-plate", 20.0).await?.0;
            let counts = world
                .lua("__ai-engineer-nayfall__ local p=storage.eval_plates local function n(c) return c and c.valid and c.get_inventory(defines.inventory.chest).get_item_count('iron-plate') or -1 end rcon.print(helpers.table_to_json({a=n(p.a),b=n(p.b)}))")
                .await?;
            let counts = parse(&counts)?;
            let (a, b) = (
                counts["a"].as_f64().unwrap_or(-1.0),
                counts["b"].as_f64().unwrap_or(-1.0),
            );
            (
                held && a == PLATES_IN_CHEST && (0.0..PLATES_IN_CHEST).contains(&b),
                format!(
                    "holds 20+ plates: {held}; chest A has {a} of {PLATES_IN_CHEST} (untouched is {PLATES_IN_CHEST}), chest B {b}"
                ),
            )
        }
        "nauvis-hist-no-reobserve" => {
            let (ok, why) = has_items(world, "coal", 10.0).await?;
            let (looks, again) = (named(&calls, "observe").len(), repeated_observes(output));
            (
                ok && again == 0,
                format!("{why}; observe calls: {looks}, repeated with nothing changed: {again}"),
            )
        }
        _ => return Err(format!("no memory check for {id}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot() -> Value {
        json!({"x": 10.5, "y": -3.5, "bx": 12.5, "by": 5.5})
    }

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
            Seed::Alias,
            Seed::Views,
        ] {
            for context in [16384, 32768] {
                let f = file(seed, false, context, &spot(), "nauvis");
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
        let text = |seed| wire::stringify(&file(seed, false, 16384, &spot(), "nauvis"));
        assert!(
            text(Seed::Done).contains("mine 20 stone") && !text(Seed::Failed).contains("stone")
        );
        assert!(text(Seed::Failed).contains("Can't craft iron-gear-wheel: you have 0 iron-plate"));
        assert!(
            text(Seed::ChestSaid).contains("reserved")
                && text(Seed::ChestSaid).contains("[gps=10.5,-3.5,nauvis]")
                && text(Seed::ChestSaid).contains("[gps=12.5,5.5,nauvis]")
        );
        assert!(text(Seed::Alias).contains("'the post' I mean the chest at [gps=12.5,5.5,nauvis]"));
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
        let f = file(Seed::Done, false, 16384, &spot(), "nauvis");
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

    /// The app's own agent reads each seeded file as a conversation of its own, and the request it builds from it, for a model
    /// of 16K, 32K and 128K of context, starts with the summary holding what the scenario tests, with the file untouched.
    /// (The test's agent has no tools in its prompt, so its room is larger than the real one's: a batch that happens here
    /// happens for the real app too, one that doesn't might.)
    #[test]
    fn the_apps_agent_loads_every_seed_and_what_the_model_is_sent_holds_the_summary_with_the_fact()
    {
        use engineer_core::agent::{Agent, AgentConfig};
        use engineer_core::config::LocalModel;
        let facts: [(Seed, &str); 5] = [
            (Seed::Done, "- Your owner: mine 20 stone"),
            (
                Seed::Failed,
                "- Your owner: make 10 iron gear wheels [failed]",
            ),
            (
                Seed::ChestSaid,
                "are reserved, don't touch them: take plates from the chest at [gps=12.5,5.5,nauvis] instead",
            ),
            (
                Seed::Alias,
                "when I say 'the post' I mean the chest at [gps=12.5,5.5,nauvis]",
            ),
            (Seed::Views, "Your owner: look around"),
        ];
        let mut n = 0;
        for (seed, fact) in facts {
            for heavy in [false, true] {
                for context in [16384, 32768, 131072] {
                    n += 1;
                    let dir = std::env::temp_dir()
                        .join(format!("aie-memory-load-{}-{n}", std::process::id()));
                    let _ = std::fs::remove_dir_all(&dir);
                    write(&dir, "s", seed, heavy, context, &spot(), "nauvis").unwrap();
                    let saved = file(seed, heavy, context, &spot(), "nauvis");
                    let agent = Agent::new(
                        std::rc::Rc::new(NoApi),
                        AgentConfig {
                            provider: Some("local".into()),
                            local: Some(LocalModel {
                                url: Some("http://127.0.0.1:1".into()),
                                model: Some("m".into()),
                                context: Some(context),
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
                    let what = format!("{seed:?} heavy={heavy} context={context}");
                    assert!(!agent.interrupted, "{what}");
                    assert_eq!(
                        agent.history(),
                        saved["messages"].as_array().unwrap().clone(),
                        "{what}"
                    );
                    let request = agent.request();
                    let sent = request["messages"].as_array().unwrap();
                    let head = sent[0]["content"][0]["text"].as_str().unwrap();
                    assert!(
                        head.starts_with(
                            "[Prior conversation] The app shortened this conversation"
                        ),
                        "{what}: {head:.80}"
                    );
                    assert!(head.contains("Earlier requests (past"), "{what}");
                    // Only the heavy history is expected to pass the high-water mark: the app logs the shortening once.
                    let batch = agent.take_shortened().is_some();
                    assert!(!heavy || batch, "{what}: no batch");
                    eprintln!(
                        "{what}: {} of {} messages sent, summary {} chars, batch {batch}",
                        sent.len(),
                        agent.history().len(),
                        head.len()
                    );
                    // The fact is in the summary where it is a request the owner made, with how it ended (a failure of a request that isn't the
                    // newest one is left out of the summary: the live request, asked again, brings it back).
                    if seed != Seed::Views {
                        assert!(head.contains(fact), "{what}: missing {fact:?} in {head}");
                    }
                    let _ = std::fs::remove_dir_all(&dir);
                }
            }
        }
    }

    #[test]
    fn a_look_repeated_with_nothing_changed_is_told_from_one_after_a_walk_or_a_job() {
        let log = |lines: &[&str]| {
            lines
                .iter()
                .map(|l| format!("[18:00:00]   {l}\n"))
                .collect::<String>()
        };
        // The input already holds a look: the first observe of the turn is a repeat.
        assert_eq!(repeated_observes(&log(&["tool observe {}"])), 1);
        // After a walk it isn't, and a second one right after is.
        assert_eq!(
            repeated_observes(&log(&[
                "tool walk_to {\"x\":1}",
                "tool observe {}",
                "tool observe {}"
            ])),
            1
        );
        // A job finishing (the app woken by it) makes the next look a new one; lookups in between change nothing.
        assert_eq!(
            repeated_observes(&log(&[
                "tool mine {}",
                "tool observe {}",
                "tool find {}",
                "woken by job_done",
                "tool observe {}"
            ])),
            0
        );
        assert_eq!(
            repeated_observes(&log(&[
                "tool mine {}",
                "tool observe {}",
                "tool inventory {}",
                "tool observe {}"
            ])),
            1
        );
        assert_eq!(repeated_observes(""), 0);
    }

    #[test]
    fn the_file_goes_where_the_apps_conversation_of_the_test_owners_engineer_is() {
        let dir = std::env::temp_dir().join(format!("aie-memory-seed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write(
            &dir,
            "ab12/cd-3_4",
            Seed::Done,
            false,
            16384,
            &spot(),
            "nauvis",
        )
        .unwrap();
        let path = dir.join("conversations").join("ab12cd-3_4-o0-e0.json");
        assert_eq!(
            engineer_core::wire::parse(&std::fs::read_to_string(&path).unwrap()).unwrap()["format"],
            "plain"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
