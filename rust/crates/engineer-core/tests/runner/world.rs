//! The world's notes and the memory in a turn.
use super::*;

#[tokio::test(flavor = "current_thread")]
async fn the_worlds_notes_are_in_the_system_prompt_and_follow_the_engineer_to_another_planet() {
    local(async {
        let t = setup(vec![end("Hi!"), end("Sure.")]);
        {
            let mut s = t.game.s.borrow_mut();
            s.surface = Some("lignumis".into());
            s.brief = Some("This world (lignumis) isn't the standard start: there is no iron here at all".into());
        }
        t.tick().await;
        t.say("hi").await;
        assert!(t.system(0).contains("This world:\n- This world (lignumis) isn't the standard start: there is no iron here at all\n- Planet: lignumis."));
        assert!(!t.system(0).contains("On Nauvis:"));
        assert!(!t.input(0).contains("This world"));
        // Off to Nauvis: its pack instead, no brief (a vanilla world has none).
        {
            let mut s = t.game.s.borrow_mut();
            s.surface = Some("nauvis".into());
            s.brief = None;
        }
        t.say("we landed").await;
        assert!(t.system(1).contains("On Nauvis:"));
        assert!(t.system(1).contains("This world:\n- Planet: nauvis."));
        assert!(!t.system(1).contains("This world (lignumis)"));
    })
    .await;
}

// The model only sees the planet it is on (docs/decisions.md): on Obsidiax nothing in the request tells it to build
// drills, coal loops, chop trees for wood or lay out steam power; on Nauvis its pack still does.
#[tokio::test(flavor = "current_thread")]
async fn off_nauvis_the_request_carries_no_nauvis_playbook_on_nauvis_the_pack_has_it() {
    local(async {
        async fn run(surface: &str, brief: &str, patches: bool) -> String {
            let t = setup_with(
                vec![end("I've put the stone into the chest."), end("ok"), end("Mined 5 stone."), end("ok"), end("Here you go."), end("ok")],
                AgentConfig { manner: engineer_core::config::Manner::new("medium", Some(3)), ..local_cfg("qwen3:4b-instruct", 32768, false, false) },
            );
            {
                let mut s = t.game.s.borrow_mut();
                s.surface = Some(surface.into());
                s.brief = Some(brief.into());
                s.patches = Some(patches);
                s.keep_busy = true;
            }
            t.tick().await;
            for words in ["put 10 stone in the chest at 1,1", "give me 5 stone", "bring me 3 stone"] {
                t.say(words).await;
            }
            Value::Array(t.api.requests.borrow().clone()).to_string()
        }
        // Claude with keep-busy on, woken idle (the idle notice).
        async fn idle(surface: &str, brief: &str, patches: bool) -> String {
            let t = setup_with(vec![end("ok")], AgentConfig { manner: engineer_core::config::Manner::new("medium", Some(3)), ..claude() });
            {
                let mut s = t.game.s.borrow_mut();
                s.surface = Some(surface.into());
                s.brief = Some(brief.into());
                s.patches = Some(patches);
            }
            t.tick().await;
            {
                let mut s = t.game.s.borrow_mut();
                s.keep_busy = true;
                s.autopilot = false;
            }
            for tick in [10, 10 + IDLE_NUDGE_TICKS] {
                t.game.s.borrow_mut().tick = tick;
                t.turn().await;
            }
            assert_eq!(t.api.request_count(), 1);
            // (Claude is always offered the whole catalog, so the tool list, with its drills, says nothing of the world: the text of the prompt and
            // the messages is what is checked.)
            let mut requests = t.api.requests.borrow().clone();
            for r in requests.iter_mut() {
                if let Some(o) = r.as_object_mut() {
                    o.remove("tools");
                }
            }
            Value::Array(requests).to_string()
        }
        let brief = "No resource patches: harvest mature rock plants for materials and grow more from seeds.";
        // (No ore patches here: mine_patch isn't offered, so the request has no drills in it.)
        let obsidiax = run("obsidiax", brief, false).await;
        let obsidiax_idle = idle("obsidiax", brief, false).await;
        for nudge in [INSERT_NUDGE, HAND_OVER_NUDGE, GIVE_NUDGE, "Autopilot is on.", "Your personality"] {
            let escaped = serde_json::to_string(nudge).unwrap();
            assert!(obsidiax.contains(&escaped[1..escaped.len() - 1]), "{nudge}");
        }
        assert!(obsidiax_idle.contains("idle: autopilot mode is on"));
        assert!(obsidiax_idle.contains("Your personality"));
        let banned = regex::Regex::new(r"(?i)build (a |the )?drills?|drill|coal|steam|boiler|offshore|chop|trees? for wood|wood from trees|biter|furnace|\blab\b|\bore\b|-ore\b|iron|keep_clear|power plant").unwrap();
        for request in [&obsidiax, &obsidiax_idle] {
            assert!(!request.contains("On Nauvis:"));
            assert!(!banned.is_match(request), "{:?}", banned.find(request).map(|m| &request[m.start().saturating_sub(40)..m.end() + 40]));
        }
        let nauvis = run("nauvis", "Standard start: mine iron-ore, copper-ore, coal and stone from patches.", true).await;
        assert!(nauvis.contains("On Nauvis:"));
        assert!(nauvis.contains("mine_patch"));
        assert!(!obsidiax.contains("mine_patch"));
        assert!(nauvis.contains("Free coal loop"));
        assert!(nauvis.contains("offshore_pump, boiler and steam_engine"));
    })
    .await;
}

pub(super) fn gleba_tips() -> Vec<Tip> {
    vec![
        Tip {
            id: "gleba-briefing".into(),
            title: "Gleba".into(),
            text: "A swampy planet where everything spoils.".into(),
            indent: 0,
        },
        Tip {
            id: "spoilables".into(),
            title: "Spoilage".into(),
            text: "Spoiled items become [item=spoilage].".into(),
            indent: 1,
        },
    ]
}

#[tokio::test(flavor = "current_thread")]
async fn research_keeps_the_world_notes_a_new_status_is_a_world_line_once_per_change_on_the_first_turn_and_after_a_new_chat()
 {
    local(async {
        let thought = json!({"type": "thinking", "thinking": "plan", "signature": "sig"});
        let t = setup(vec![reply("end_turn", vec![thought, text("Hi!")]), end("Okay."), end("Noted."), end("Hello again.")]);
        let fingerprint = || serde_json::from_str::<Value>(&std::fs::read_to_string(t.dir.join("s.json")).unwrap()).unwrap()["fingerprint"].as_str().unwrap().to_string();
        {
            let mut s = t.game.s.borrow_mut();
            s.surface = Some("gleba".into());
            s.brief = Some("Planet gleba, not the standard start. Ground: stone -> stone.".into());
            s.world_status = Some("Makeable now: furnace stone-furnace. Fuels: wood 2 MJ.".into());
            s.tip_list = gleba_tips();
            s.world_rev = Some(1);
        }
        t.tick().await; // the first poll only records where to start
        t.tick().await;
        assert_eq!(t.api.request_count(), 0); // the world alone doesn't wake the AI
        t.say("hi").await;
        assert!(t.system(0).contains("This world:\n- Planet gleba, not the standard start."));
        assert!(t.system(0).contains("Tips for this planet:\n- Gleba: A swampy planet where everything spoils.\n- Spoilage: Spoiled items become spoilage."));
        assert!(regex::Regex::new(r"(^|\n\n)\[World\] Makeable now: furnace stone-furnace\.").unwrap().is_match(&t.input(0)));
        let print = fingerprint();
        // Research: world_rev moves, the brief and status stay. Nothing is told, the prompt and its thinking are kept.
        t.game.s.borrow_mut().world_rev = Some(2);
        t.say("mine wood").await;
        assert_eq!(t.game.s.borrow().world_calls, 2);
        assert_eq!(t.game.s.borrow().tip_calls, 1);
        assert_eq!(t.system(1), t.system(0));
        assert!(!t.input(1).contains("[World]"));
        assert!(t.req(1)["messages"].to_string().contains("\"thinking\":\"plan\""));
        // A new status: told on the next turn without starting one; the prompt's fingerprint doesn't change.
        t.game.s.borrow_mut().world_rev = Some(3);
        t.game.s.borrow_mut().world_status = Some("Makeable now: furnace stone-furnace; assembler assembling-machine-1. Fuels: wood 2 MJ.".into());
        t.tick().await;
        assert!(!t.runner.busy());
        assert_eq!(t.api.request_count(), 2);
        t.say("what can we build?").await;
        assert!(t.input(2).contains("[World] Makeable now: furnace stone-furnace; assembler assembling-machine-1."));
        assert_eq!(t.input(2).matches("[World]").count(), 1);
        assert_eq!(t.system(2), t.system(0));
        assert_eq!(fingerprint(), print);
        // A new chat hears it again on its first turn.
        t.game.push("reset", json!(null));
        t.tick().await;
        t.say("hello").await;
        assert_eq!(t.req(3)["messages"].as_array().unwrap().len(), 1);
        assert!(t.input(3).contains("[World] Makeable now: furnace stone-furnace; assembler assembling-machine-1."));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_restarted_app_tells_the_worlds_status_again_only_when_it_changed_meanwhile() {
    local(async {
        let dir = TempDir::new("runner");
        let api = FakeApi::new(vec![end("Hi!"), end("Okay."), end("Okay.")]);
        let game = FakeGame::new();
        let store = MemoryStore::new();
        let start = || {
            Runner::new(
                game.clone(),
                Rc::new(
                    Agent::new(
                        api.clone(),
                        claude(),
                        dir.path(),
                        "s",
                        catalog(),
                        None,
                        None,
                    )
                    .unwrap(),
                ),
                RunnerOptions {
                    store: Some(Box::new(SharedStore(store.clone()))),
                    ..Default::default()
                },
            )
        };
        let say = |runner: Rc<Runner>, words: &'static str| {
            let game = game.clone();
            async move {
                game.push("message", json!({"text": words}));
                runner.tick().await.unwrap();
                runner.idle().await;
            }
        };
        let last = |i: usize| {
            api.request(i)["messages"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()["content"][0]["text"]
                .as_str()
                .unwrap()
                .to_string()
        };
        {
            let mut s = game.s.borrow_mut();
            s.surface = Some("nauvis".into());
            s.brief = Some("Planet nauvis: a standard start.".into());
            s.world_status = Some("Fuels: coal 4 MJ.".into());
            s.world_rev = Some(1);
        }
        let first = start();
        first.tick().await.unwrap();
        say(first, "hi").await;
        assert!(last(0).contains("[World] Fuels: coal 4 MJ."));
        say(start(), "hi again").await;
        assert!(!last(1).contains("[World]"));
        game.s.borrow_mut().world_status = Some("Fuels: coal 4 MJ, wood 2 MJ.".into());
        say(start(), "and now?").await;
        assert!(last(2).contains("[World] Fuels: coal 4 MJ, wood 2 MJ."));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_model_sent_plain_requests_with_little_room_drops_the_tips_first_last_ones_first_the_brief_stays()
 {
    local(async {
        let dir = TempDir::new("runner");
        let tips: Vec<Tip> = (1..=3)
            .map(|n| Tip {
                id: format!("t{n}"),
                title: format!("Tip {n}"),
                text: "x".repeat(380),
                indent: 0,
            })
            .collect();
        let world = WorldFacts {
            planet: Some("lignumis".into()),
            brief: Some(format!(
                "Planet lignumis, not the standard start. {}",
                "y".repeat(800)
            )),
            tips: Some(tips.clone()),
            patches: None,
            unavailable: None,
        };
        let n = std::cell::Cell::new(0);
        let make = |provider: &str, context: i64, facts: Option<&WorldFacts>, api: Rc<FakeApi>| {
            let model = LocalModel {
                url: Some("http://example.test/v1".into()),
                model: Some("m".into()),
                context: Some(context),
                think: Some(false),
                ..Default::default()
            };
            let mut cfg = claude();
            cfg.provider = Some(provider.into());
            if provider == "local" {
                cfg.local = Some(model);
            } else {
                cfg.openai = Some(model);
            }
            n.set(n.get() + 1);
            Agent::new(
                api,
                cfg,
                dir.path(),
                &format!("a{}", n.get()),
                catalog(),
                facts.cloned(),
                None,
            )
            .unwrap()
        };
        for provider in ["local", "openai"] {
            // What the notes take from the conversation's room, measured with plenty of context.
            let big = 60000;
            let bare = make(provider, big, None, FakeApi::new(vec![])).local_room();
            let with = |k: usize| WorldFacts {
                tips: Some(tips[..k].to_vec()),
                ..world.clone()
            };
            let one = bare - make(provider, big, Some(&with(1)), FakeApi::new(vec![])).local_room();
            let two = bare - make(provider, big, Some(&with(2)), FakeApi::new(vec![])).local_room();
            assert!(
                make(provider, big, Some(&world), FakeApi::new(vec![]))
                    .world_text()
                    .contains("- Tip 3: ")
            );
            // The smallest context leaving MIN_ROOM after the brief and one tip (with a few tokens to spare), not two.
            let (mut lo, mut hi) = (1000i64, big);
            let target = MIN_ROOM + one + (two - one) / 2;
            while lo < hi {
                let mid = (lo + hi) / 2;
                if make(provider, mid, None, FakeApi::new(vec![])).local_room() >= target {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            let tight = make(provider, lo, Some(&world), FakeApi::new(vec![]));
            assert!(
                tight
                    .world_text()
                    .contains("This world:\n- Planet lignumis")
            );
            assert!(tight.world_text().contains("- Tip 1: "));
            assert!(!tight.world_text().contains("- Tip 2: "));
            assert!(tight.local_room() >= MIN_ROOM);
            // No room at all: no tips, the brief still there (the app warns at start).
            let none = make(provider, 8000, Some(&world), FakeApi::new(vec![]));
            assert!(!none.world_text().contains("Tips for this planet"));
            assert!(none.world_text().contains("This world:\n- Planet lignumis"));
        }
        // Both providers send the same notes in the system prompt.
        let mut systems = vec![];
        for provider in ["local", "openai"] {
            let api = FakeApi::new(vec![end("Hi!")]);
            let agent = make(provider, 32768, Some(&world), api.clone());
            let hooks = TestHooks::new();
            agent
                .run(
                    "[Your owner says] hi",
                    &hooks,
                    &engineer_core::api::Signal::new(),
                    TurnRecord::default(),
                )
                .await
                .unwrap();
            let system = api.request(0)["system"].as_str().unwrap().to_string();
            assert!(system.contains(&agent.world_text()));
            systems.push(system);
        }
        assert_eq!(systems[0], systems[1]);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn new_world_notes_found_during_a_turn_wait_for_it_to_end_the_turns_prompt_and_thinking_are_kept()
 {
    local(async {
        let thought = json!({"type": "thinking", "thinking": "plan", "signature": "sig"});
        let t = setup(vec![
            reply("tool_use", vec![thought, call("t1", "observe", json!({}))]),
            end("Done."),
            end("We moved."),
        ]);
        {
            let mut s = t.game.s.borrow_mut();
            s.surface = Some("nauvis".into());
            s.brief = Some("Planet nauvis: a standard start.".into());
            s.world_status = Some("Fuels: coal 4 MJ.".into());
            s.world_rev = Some(1);
        }
        // The turn's own observe call (the second one) waits until released.
        let calls = Rc::new(std::cell::Cell::new(0));
        let gate: Rc<RefCell<Option<tokio::sync::oneshot::Sender<()>>>> =
            Rc::new(RefCell::new(None));
        let (c2, g2) = (calls.clone(), gate.clone());
        t.game.on_tool("observe", move |_| {
            let n = c2.get();
            c2.set(n + 1);
            let g = g2.clone();
            Box::pin(async move {
                if n == 1 {
                    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
                    *g.borrow_mut() = Some(tx);
                    let _ = rx.await;
                }
                engineer_core::agent::ToolResult::Ok(json!({}))
            })
        });
        t.tick().await;
        t.msg("look around");
        t.tick().await;
        until(|| gate.borrow().is_some()).await; // the turn waits on its own observe call
        // The mods changed under it: a new brief.
        {
            let mut s = t.game.s.borrow_mut();
            s.brief = Some("Planet nauvis, not the standard start. Ground: stone -> stone.".into());
            s.world_rev = Some(2);
        }
        t.tick().await;
        assert!(t.runner.busy());
        if let Some(tx) = gate.borrow_mut().take() {
            let _ = tx.send(());
        }
        t.runner.idle().await;
        assert_eq!(t.system(1), t.system(0)); // same prompt inside the turn's tool loop
        assert!(
            t.system(1)
                .contains("This world:\n- Planet nauvis: a standard start.")
        );
        assert!(
            t.req(1)["messages"]
                .to_string()
                .contains("\"thinking\":\"plan\"")
        );
        t.say("anything new?").await;
        assert!(
            t.system(2)
                .contains("This world:\n- Planet nauvis, not the standard start.")
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_failed_world_fetch_is_tried_again_on_the_next_poll_and_its_status_still_told() {
    local(async {
        let t = setup(vec![end("Hi!")]);
        {
            let mut s = t.game.s.borrow_mut();
            s.surface = Some("nauvis".into());
            s.brief = Some("Planet nauvis: a standard start.".into());
            s.world_status = Some("Fuels: coal 4 MJ.".into());
            s.world_rev = Some(1);
            s.world_fails = 1;
        }
        t.tick().await; // the first poll only records where to start
        t.tick().await; // the world op fails
        t.tick().await; // same revision: asked again
        assert_eq!(t.game.s.borrow().world_calls, 2);
        t.say("hi").await;
        assert_eq!(t.game.s.borrow().world_calls, 2);
        assert!(t.input(0).contains("[World] Fuels: coal 4 MJ."));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_stop_before_the_turns_first_request_doesnt_lose_the_world_line_an_emptied_status_is_noted_not_told()
 {
    local(async {
        let t = setup(vec![end("Okay."), end("Okay."), end("Okay.")]);
        {
            let mut s = t.game.s.borrow_mut();
            s.surface = Some("nauvis".into());
            s.brief = Some("Planet nauvis: a standard start.".into());
            s.world_status = Some("Fuels: coal 4 MJ.".into());
            s.world_rev = Some(1);
        }
        let held = t.game.hold("observe");
        t.tick().await;
        t.msg("hi");
        t.tick().await;
        held.started().await; // the turn's automatic observe, before any request
        t.game.push("stop", json!(null));
        t.tick().await;
        held.release();
        t.runner.idle().await;
        assert_eq!(t.api.request_count(), 0);
        t.game.s.borrow_mut().handlers.clear();
        t.say("hello?").await;
        let sent = t.req(0)["messages"].to_string();
        assert_eq!(sent.matches("[World] Fuels: coal 4 MJ.").count(), 1);
        // The status empties, then comes back: nothing said for the empty one, the old one told again.
        {
            let mut s = t.game.s.borrow_mut();
            s.world_status = None;
            s.world_rev = Some(2);
        }
        t.say("and now?").await;
        assert!(!t.input(1).contains("[World]"));
        {
            let mut s = t.game.s.borrow_mut();
            s.world_status = Some("Fuels: coal 4 MJ.".into());
            s.world_rev = Some(3);
        }
        t.say("and now?").await;
        assert!(t.input(2).contains("[World] Fuels: coal 4 MJ."));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn seeded_from_the_connect_time_world_op_the_first_poll_doesnt_ask_again() {
    local(async {
        let t = setup(vec![end("Hi!")]);
        {
            let mut s = t.game.s.borrow_mut();
            s.surface = Some("nauvis".into());
            s.world_rev = Some(4);
        }
        t.runner.seed_world(
            Some("nauvis".into()),
            Some(4),
            Some("Fuels: coal 4 MJ.".into()),
        );
        t.tick().await;
        t.say("hi").await;
        assert_eq!(t.game.s.borrow().world_calls, 0);
        assert!(t.input(0).contains("[World] Fuels: coal 4 MJ."));
    })
    .await;
}

#[test]
fn a_turns_player_messages_come_last_the_owners_latest_else_the_latest_marked_as_the_current_request()
 {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    // The owner's latest is the current request; other players' messages come before it.
    assert_eq!(
        current_request(&s(&["[Your owner says] a", "[Player Bob says] b"]), true),
        s(&[
            "[Player Bob says] b",
            "[Current request: act on this]\n[Your owner says] a"
        ])
    );
    assert_eq!(
        current_request(&s(&["[Player Ann says] a", "[Player Bob says] b"]), true),
        s(&[
            "[Player Ann says] a",
            "[Current request: act on this]\n[Player Bob says] b"
        ])
    );
    assert_eq!(
        current_request(&s(&["[Your owner says] a"]), false),
        s(&["[Your owner says] a"])
    );
}

#[tokio::test(flavor = "current_thread")]
async fn the_memory_is_in_every_turns_input_cut_at_a_line_when_it_is_long() {
    local(async {
        let t = setup(vec![end("ok"), end("ok")]);
        t.tick().await;
        t.say("hi").await;
        assert!(!t.first_text(0).contains("[Memory]"));
        let order = "Your owner's standing orders (follow them):\n- #1 keep 50 repair packs";
        t.game.s.borrow_mut().memory = Some(order.into());
        t.say("hello").await;
        let input = t.input(1);
        assert!(input.contains("[Memory]") && input.contains("- #1 keep 50 repair packs"));
        assert!(input.find("[Memory]") < input.find("[Your owner says] hello"));

        let long = (0..200)
            .map(|n| format!("- #{n} a place with a long enough name"))
            .collect::<Vec<_>>()
            .join("\n");
        let block = memory_block(&long);
        assert!(
            block.chars().count() <= MEMORY_CHARS + 120,
            "{}",
            block.len()
        );
        assert!(block.ends_with("(more: memory action list)"));
        assert!(block.contains("- #0 ") && !block.contains("- #199 "));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn anyone_who_may_talk_to_it_sets_memory_but_an_order_needs_a_message_this_turn() {
    local(async {
        let uses = |action: &str| {
            reply(
                "tool_use",
                vec![call("m", "memory", json!({"action": action, "text": "no poison"}))],
            )
        };
        // (`memory` is newer than the frozen catalog fixture.)
        let mut tools = catalog_tools();
        tools.push(json!({"name": "memory", "description": "What you remember.",
            "input_schema": {"type": "object", "properties": {"action": {"type": "string"}, "text": {"type": "string"}}}}));
        let tools = engineer_core::tools::Catalog::new(&tools);
        let responses = vec![
            uses("order"),
            end("ok"),
            uses("chest"),
            end("ok"),
            uses("note"),
            end("ok"),
            uses("order"),
            end("ok"),
            uses("forget"),
            end("ok"),
        ];
        let t = build_with(responses, claude(), TempDir::new("runner"), None, tools);
        t.tick().await;
        // Another player (allowed to talk to it: the game drops the rest) asks for an order and for a chest: both are passed on to the game,
        // which checks who is asking and tells the owner.
        t.game
            .push("message", json!({"text": "no poison", "from": "Bob"}));
        t.turn().await;
        assert_eq!(t.game.called("memory"), 1);
        t.game
            .push("message", json!({"text": "this chest is yours", "from": "Bob"}));
        t.turn().await;
        assert_eq!(t.game.called("memory"), 2);
        // A fact of its own needs no message.
        t.game.push("job_done", json!({"job": "x", "result": {}}));
        t.turn().await;
        assert_eq!(t.game.called("memory"), 3);
        // An order or a forget without anybody's message in the turn is the model's own idea: refused.
        t.game.push("job_done", json!({"job": "y", "result": {}}));
        t.turn().await;
        assert_eq!(t.game.called("memory"), 3);
        t.game.push("job_done", json!({"job": "z", "result": {}}));
        t.turn().await;
        assert_eq!(t.game.called("memory"), 3);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_told_something_is_yours_is_nudged_to_save_it() {
    local(async {
        let mut tools = catalog_tools();
        tools.push(
            json!({"name": "memory", "description": "What you remember.",
            "input_schema": {"type": "object", "properties": {"action": {"type": "string"}}}}),
        );
        let tools = engineer_core::tools::Catalog::new(&tools);
        let t = build_with(
            vec![
                end("That chest is mine now."),
                reply(
                    "tool_use",
                    vec![call("m", "memory", json!({"action": "chest"}))],
                ),
                end("Saved."),
            ],
            local_cfg("qwen3:4b", 16384, true, false),
            TempDir::new("runner"),
            None,
            tools,
        );
        t.tick().await;
        t.say("the chest at (1,2) is yours").await;
        assert!(t.input(1).contains("didn't save it"), "{}", t.input(1));
        assert_eq!(t.game.called("memory"), 1);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn keep_busy_wake_ups_past_the_55th_still_wait_the_longest_gap() {
    local(async {
        let t = setup((0..70).map(|_| end("ok")).collect());
        t.tick().await;
        t.game.s.borrow_mut().keep_busy = true;
        let mut tick = 0;
        for n in 1..=70 {
            // Idle from here, then one tick short of the longest gap, then past it.
            t.game.s.borrow_mut().tick = tick;
            t.turn().await;
            if n > 10 {
                t.game.s.borrow_mut().tick = tick + IDLE_NUDGE_MAX_TICKS - 1;
                t.turn().await;
                assert_eq!(t.api.request_count(), n - 1, "woken early at nudge {n}");
            }
            tick += IDLE_NUDGE_MAX_TICKS;
            t.game.s.borrow_mut().tick = tick;
            t.turn().await;
            assert_eq!(t.api.request_count(), n);
            tick += 1;
        }
    })
    .await;
}
