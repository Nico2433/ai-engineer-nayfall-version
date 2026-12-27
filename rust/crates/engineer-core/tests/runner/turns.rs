//! What starts a turn, stops it and labels it.
use super::*;

#[tokio::test(flavor = "current_thread")]
async fn old_history_is_skipped_an_owner_message_starts_a_turn_with_the_current_view() {
    local(async {
        let t = setup(vec![end("Hello!")]);
        t.msg("from before the app started");
        t.tick().await; // the first poll only records where to start
        assert!(!t.runner.busy());
        t.say("hi").await;
        let input = t.first_text(0);
        assert!(
            input.contains("[Your owner says] hi")
                && !input.contains("from before")
                && input.contains("[What you see now]")
        );
        assert_eq!(t.game.said(), vec![("Hello!".to_string(), false)]);
        assert_eq!(
            t.game.statuses(),
            vec!["Thinking... · $0.00", "$0.00 spent"]
        ); // the cost shows even at $0
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_is_free_the_status_shows_no_cost() {
    local(async {
        let t = setup_with(
            vec![end("Hello!")],
            local_cfg("qwen3:4b", 16384, true, false),
        );
        t.tick().await;
        t.say("hi").await;
        assert_eq!(t.game.statuses(), vec!["Thinking...", ""]);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn job_events_wake_the_ai_but_only_a_limited_number_of_times_per_owner_message() {
    local(async {
        let t = setup((0..=AUTO_TURNS).map(|_| end("ok")).collect());
        t.tick().await;
        t.game.push(
            "job_done",
            json!({"job": "mining iron-ore", "result": {"mined": 10}}),
        );
        t.tick().await;
        assert!(!t.runner.busy()); // events alone, before any owner message, start nothing
        t.say("mine iron").await;
        assert_eq!(t.api.request_count(), 1);
        for _ in 0..AUTO_TURNS + 3 {
            t.game.push("job_done", json!({"job": "x", "result": {}}));
            t.turn().await;
        }
        assert_eq!(t.api.request_count(), 1 + AUTO_TURNS as usize);
        assert!(t.input(1).contains("job_done: x"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_restarted_app_carries_on_with_recent_events_and_skips_stale_ones() {
    local(async {
        let dir = TempDir::new("runner");
        let api = FakeApi::new(vec![end("Mining."), end("Iron is mined.")]);
        let game = FakeGame::new();
        let store = MemoryStore::new();
        let agent = || {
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
            )
        };
        let runner = |store: &Rc<MemoryStore>| {
            Runner::new(
                game.clone(),
                agent(),
                RunnerOptions {
                    store: Some(Box::new(SharedStore(store.clone()))),
                    ..Default::default()
                },
            )
        };
        let first = runner(&store);
        first.tick().await.unwrap();
        game.push("message", json!({"text": "mine iron"}));
        first.tick().await.unwrap();
        first.idle().await;
        first.tick().await.unwrap();

        // The app is closed; jobs keep finishing in the game.
        game.push("job_done", json!({"job": "old job"}));
        game.s.borrow_mut().tick = RESUME_TICKS + 100;
        game.push("job_done", json!({"job": "mining iron-ore"}));

        let second = runner(&store);
        second.tick().await.unwrap();
        second.idle().await;
        assert_eq!(api.request_count(), 2);
        let r = api.request(1);
        let input = r["messages"].as_array().unwrap().last().unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(input.contains("job_done: mining iron-ore") && !input.contains("old job"));

        // A status left over from an app that stopped mid-turn is cleared on start.
        let before = game.statuses().len();
        runner(&store).tick().await.unwrap();
        assert_eq!(game.statuses()[before..].to_vec(), vec!["$0.00 spent"]);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn event_turns_that_just_start_the_next_step_stay_out_of_the_game_chat_running_out_of_turns_is_announced_once()
 {
    local(async {
        let mut replies = vec![end("On it.")];
        // Starting the job ends each turn, so the note comes in the same response.
        replies.extend((0..AUTO_TURNS).map(|i| {
            reply(
                "tool_use",
                vec![
                    text("Collecting coal."),
                    call(&format!("m{i}"), "mine", json!({"name": "coal"})),
                ],
            )
        }));
        let t = setup(replies);
        t.tick().await;
        t.say("get coal").await;
        for _ in 0..AUTO_TURNS + 2 {
            t.game.push("job_done", json!({"job": "x", "result": {}}));
            t.turn().await;
        }
        let said = t.game.said();
        let loud: Vec<&str> = said
            .iter()
            .filter(|(_, p)| !p)
            .map(|(t, _)| t.as_str())
            .collect();
        assert_eq!(
            loud,
            vec![
                "On it.",
                "I've paused to keep API costs in check. Send me a message to keep going."
            ]
        );
        assert_eq!(
            said.iter()
                .filter(|(t, p)| t == "Collecting coal." && *p)
                .count(),
            AUTO_TURNS as usize
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn stop_aborts_the_running_turn() {
    local(async {
        let t = setup(vec![reply(
            "tool_use",
            vec![call("t", "mine", json!({"name": "coal"}))],
        )]);
        let held = t.game.hold("mine");
        t.tick().await;
        t.msg("mine coal");
        t.tick().await;
        held.started().await; // the turn is now waiting on the mine tool
        t.game.push("stop", json!(null));
        t.tick().await;
        held.release();
        t.runner.idle().await;
        assert!(t.game.said_texts().iter().any(|s| s == "Stopped."));
        assert_eq!(t.api.request_count(), 1); // no further model calls after stop
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn clearing_the_chat_stops_the_turn_and_starts_a_new_conversation() {
    local(async {
        let t = setup(vec![
            reply("tool_use", vec![call("t", "mine", json!({"name": "coal"}))]),
            end("Hi again."),
        ]);
        let held = t.game.hold("mine");
        t.tick().await; // the first poll only records where to start
        t.msg("mine coal");
        t.tick().await;
        held.started().await; // the turn is now waiting on the mine tool
        t.game.push("reset", json!(null));
        t.game.s.borrow_mut().keep_busy = true;
        t.tick().await;
        assert!(t.runner.busy()); // keep-busy turning on waits for the reset
        held.release();
        t.runner.idle().await;
        t.say("hello").await;
        assert_eq!(t.api.request_count(), 2);
        let messages = t.req(1)["messages"].as_array().unwrap().clone();
        assert_eq!(messages.len(), 1); // nothing from before the reset
        let text = messages[0]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("[Your owner says] hello") && text.contains("Autopilot is on."));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn keep_busy_mode_turning_it_on_or_off_costs_no_turn_the_ai_is_told_on_the_next_one() {
    local(async {
        let t = setup(vec![end("ok"), end("ok")]);
        t.tick().await;
        t.game.s.borrow_mut().keep_busy = true;
        t.game.s.borrow_mut().autopilot = true; // the mod's build order takes it from here
        t.tick().await;
        assert!(!t.runner.busy());
        t.say("hi").await;
        assert_eq!(t.api.request_count(), 1);
        assert!(t.input(0).contains("Autopilot is on."));
        t.game.s.borrow_mut().keep_busy = false;
        t.tick().await;
        assert!(!t.runner.busy()); // turning it off doesn't cost a turn
        t.say("hi again").await;
        assert!(t.input(1).contains("Autopilot mode is now OFF"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_models_automatic_turns_arent_limited_its_free_it_keeps_going_until_told_to_stop() {
    local(async {
        let t = setup_with(
            (0..AUTO_TURNS + 4).map(|_| end("ok")).collect(),
            local_cfg("qwen3:4b", 16384, true, false),
        );
        t.tick().await;
        t.say("what's the plan?").await; // not a request, so the "ok" replies aren't nudged
        t.game.s.borrow_mut().keep_busy = true;
        for _ in 0..AUTO_TURNS + 3 {
            t.game.push("job_done", json!({"job": "x", "result": {}}));
            t.turn().await;
        }
        assert_eq!(t.api.request_count(), (AUTO_TURNS + 4) as usize);
        assert!(
            !t.game
                .said_texts()
                .iter()
                .any(|s| s.contains("I've stopped here"))
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn finished_research_waits_for_the_next_turn_the_owner_dying_wakes_the_engineer() {
    local(async {
        let t = setup(vec![end("Nice work!"), end("Nice work!")]);
        t.tick().await;
        t.game
            .push("research_finished", json!({"name": "automation"}));
        t.turn().await;
        assert_eq!(t.api.request_count(), 0);
        t.say("how's it going").await;
        assert!(t.first_text(0).contains("research_finished: automation"));
        t.game.push("owner_died", json!({"cause": "small-biter"}));
        t.turn().await;
        assert_eq!(t.api.request_count(), 2);
        let last = t.req(1)["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .to_string();
        assert!(last.contains("owner_died: your owner was killed by small-biter"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn other_players_messages_are_labelled_and_cheats_only_run_on_the_owners_requests() {
    local(async {
        let cheat = || {
            reply(
                "tool_use",
                vec![call(
                    "c",
                    "cheat_items",
                    json!({"item": "iron-plate", "count": 10}),
                )],
            )
        };
        let t = setup_with(
            vec![cheat(), end("ok"), cheat(), end("ok")],
            local_cfg("qwen3:4b", 16384, true, true),
        );
        t.game.s.borrow_mut().cheats_allowed = true;
        t.tick().await;
        t.game
            .push("message", json!({"text": "make plates", "from": "Bob"}));
        t.turn().await;
        assert!(t.first_text(0).contains("[Player Bob says] make plates"));
        assert!(
            t.req(0)["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["name"] == "run_lua")
        );
        assert!(
            t.req(0)["system"]
                .as_str()
                .unwrap()
                .contains("[Player <name> says]")
        );
        assert_eq!(t.game.called("cheat_items"), 0); // refused: Bob asked
        t.say("make plates").await;
        assert_eq!(t.game.called("cheat_items"), 1); // the owner asked
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn cheat_tools_are_offered_only_while_both_the_apps_settings_and_the_maps_setting_allow_them()
{
    local(async {
        let t = setup_with(
            vec![
                reply(
                    "tool_use",
                    vec![call("l", "run_lua", json!({"code": "return 1"}))],
                ),
                end("ok"),
                end("ok"),
                end("ok"),
            ],
            local_cfg("qwen3:4b", 16384, true, true),
        );
        let names = |i: usize| {
            t.req(i)["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x["name"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        t.tick().await;
        // The app allows cheats, the map doesn't: not offered, and a call is refused without reaching the game.
        t.say("give me plates").await;
        assert!(
            !names(0).contains(&"run_lua".to_string())
                && !names(0).contains(&"cheat_items".to_string())
        );
        assert!(
            !t.req(0)["system"]
                .as_str()
                .unwrap()
                .contains("Cheats are on")
        );
        assert_eq!(t.game.called("run_lua"), 0);
        // An admin turns the map setting on: offered from the next request.
        t.game.s.borrow_mut().cheats_allowed = true;
        let before = t.api.request_count();
        t.say("give me plates").await;
        assert!(names(before).contains(&"run_lua".to_string()));
        assert!(
            t.req(before)["system"]
                .as_str()
                .unwrap()
                .contains("Cheats are on")
        );
        // The app's own setting off: never offered, whatever the map says.
        let off = Agent::new(
            t.api.clone(),
            local_cfg("qwen3:4b", 16384, true, false),
            t.dir.path(),
            "t",
            catalog(),
            None,
            None,
        )
        .unwrap();
        off.set_map_cheats(true);
        assert!(!off.cheats());
    })
    .await;
}

/// "hello" is no reason to work: not through the queue either, nor with a goal.
#[tokio::test(flavor = "current_thread")]
async fn a_greeting_starts_no_work_in_the_queue_or_as_a_goal() {
    local(async {
        let queued = json!({"tool": "mine", "args": {"name": "coal", "count": 5}});
        let goal = json!({"action": "add", "item": "iron-plate", "rate": 30});
        let t = setup_with(
            vec![
                reply(
                    "tool_use",
                    vec![
                        call("a", "queue", queued),
                        call("b", "goal", goal),
                        call("c", "queue", json!({"action": "list"})),
                        call("d", "goal", json!({"action": "status"})),
                    ],
                ),
                end("Hello!"),
            ],
            local_cfg("qwen3:4b", 16384, false, false),
        );
        t.tick().await;
        t.say("hello").await;
        // (Looking is no work.)
        assert_eq!(t.game.called("queue"), 1);
        assert_eq!(t.game.called("goal"), 1);
    })
    .await;
}

fn with_memory() -> engineer_core::tools::Catalog {
    let mut tools = catalog_tools();
    tools.push(json!({"name": "memory", "description": "What you remember.",
        "input_schema": {"type": "object", "properties": {"action": {"type": "string"}, "text": {"type": "string"}}}}));
    engineer_core::tools::Catalog::new(&tools)
}

fn unreachable() -> engineer_core::api::ApiError {
    engineer_core::api::ApiError::answered(Some(503), "{}", None)
}

/// Rounds of the runner while half a game second passes each, long enough for a turn to be gone on with.
async fn play(t: &T, seconds: u64) {
    for _ in 0..seconds * 2 {
        t.turn().await;
        t.game.s.borrow_mut().tick += 30;
        tokio::time::advance(std::time::Duration::from_millis(500)).await;
    }
}

/// The turn goes on by itself after the provider's trouble: what the owner asked in it is still asked.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_resumed_turn_still_takes_the_order_the_owner_asked_for() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let order = json!({"action": "order", "text": "never cut trees"});
            let t = build_with(
                vec![
                    reply("tool_use", vec![call("t1", "memory", order)]),
                    end("Saved."),
                ],
                claude(),
                TempDir::new("runner"),
                None,
                with_memory(),
            );
            t.turn().await;
            *t.api.fail.borrow_mut() = Some(unreachable());
            t.say("From now on never cut trees. Remember that.").await;
            *t.api.fail.borrow_mut() = None;
            play(&t, 60).await;
            assert_eq!(t.game.called("memory"), 1, "{:?}", t.game.said_texts());
        })
        .await;
}

/// The other half: a greeting's resumed turn still starts no work on a small model.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_resumed_greeting_still_starts_no_work() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let mine = call("t1", "mine", json!({"name": "coal", "count": 5}));
            let t = setup_with(
                vec![reply("tool_use", vec![mine]), end("Hello.")],
                local_cfg("qwen3:4b", 16384, false, false),
            );
            t.turn().await;
            *t.api.fail.borrow_mut() = Some(unreachable());
            t.say("hello").await;
            *t.api.fail.borrow_mut() = None;
            play(&t, 60).await;
            assert!(t.api.responses.borrow().is_empty());
            assert_eq!(t.game.called("mine"), 0, "{:?}", t.game.said_texts());
        })
        .await;
}

fn openai_cfg() -> AgentConfig {
    AgentConfig {
        provider: Some("openai".into()),
        ..local_cfg("gpt-x", 65536, false, false)
    }
}

/// After a stop the model reads that the request was stopped, not that it is the one to act on: in front of the next
/// input, whatever the model, and in no message of its own.
#[tokio::test(flavor = "current_thread")]
async fn a_stopped_request_reads_as_stopped() {
    for config in [
        claude(),
        openai_cfg(),
        local_cfg("qwen3:4b", 16384, false, false),
    ] {
        stopped_while_running(config).await;
    }
}

async fn stopped_while_running(config: AgentConfig) {
    tokio::task::LocalSet::new()
        .run_until(async {
            let t = setup_with(
                vec![
                    reply("tool_use", vec![call("t1", "inventory", json!({}))]),
                    end("ok"),
                ],
                config,
            );
            t.turn().await;
            let held = t.game.hold("inventory");
            t.msg("chop the whole forest");
            t.tick().await;
            held.started().await;
            t.game.push("stop", json!({}));
            let stop = t.runner.tick();
            held.release();
            stop.await.unwrap();
            t.runner.idle().await;
            t.say("how many plates do we have?").await;
            let request = t.req(t.api.request_count() - 1);
            let last = request["messages"].as_array().unwrap().last().unwrap();
            let sent = request["messages"].to_string();
            let asked = last.to_string();
            let note = asked.find("Your owner stopped you").expect(&sent);
            assert!(note < asked.find("how many plates").unwrap(), "{sent}");
            assert_eq!(sent.matches("Your owner stopped you").count(), 1, "{sent}");
        })
        .await;
}

/// A turn that failed and is stopped while it waits to be gone on with says so too.
#[tokio::test(flavor = "current_thread")]
async fn a_stop_of_a_turn_that_waits_is_said_too() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let t = setup(vec![end("ok")]);
            t.turn().await;
            *t.api.fail.borrow_mut() = Some(unreachable());
            t.say("chop the whole forest").await;
            *t.api.fail.borrow_mut() = None;
            t.game.push("stop", json!({}));
            t.turn().await;
            t.say("how many plates do we have?").await;
            let sent = t.req(t.api.request_count() - 1)["messages"].to_string();
            assert!(sent.contains("Your owner stopped you"), "{sent}");
        })
        .await;
}

/// The sentence about a turn that broke down waits for a game that can take it.
#[tokio::test(flavor = "current_thread")]
async fn a_broken_turn_is_told_once_the_game_can_hear_it() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let t = setup(vec![]);
            t.turn().await;
            t.game.s.borrow_mut().handlers.insert(
                "observe".into(),
                Rc::new(|_| panic!("a turn that breaks down")),
            );
            t.say("hi").await;
            t.game.s.borrow_mut().handlers.clear();
            t.game.s.borrow_mut().mute = true;
            let _ = t.runner.tick().await;
            t.game.s.borrow_mut().mute = false;
            t.turn().await;
            t.turn().await;
            let said = t.game.said_texts();
            let broke = said.iter().filter(|x| x.as_str() == CRASHED).count();
            assert_eq!(broke, 1, "{said:?}");
        })
        .await;
}

/// The turn had ended and its job still ran; and another model, which gets a summary, is told too.
#[tokio::test(flavor = "current_thread")]
async fn a_stop_is_said_to_the_model_that_takes_over() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let think = json!({"type": "thinking", "thinking": "hm", "signature": "s"});
            let mine = call("t1", "mine", json!({"name": "wood", "count": 500}));
            let t = setup(vec![reply("tool_use", vec![think, mine]), end("On it.")]);
            t.game.on_tool("mine", |_| {
                Box::pin(async { ToolResult::Ok(json!({"started": "mining"})) })
            });
            t.turn().await;
            t.say("chop the whole forest").await;
            t.game.push("stop", json!({}));
            t.turn().await;
            let next = FakeApi::new(vec![end("ok")]);
            let outcome = t
                .agent
                .switch_backend(
                    next.clone(),
                    local_cfg("qwen3:4b", 16384, false, false),
                    None,
                )
                .unwrap();
            assert!(matches!(outcome, SwitchOutcome::Summarized));
            t.say("how many plates do we have?").await;
            let sent = next.request(0)["messages"].to_string();
            assert!(
                sent.contains("chop the whole forest [stopped by your owner]"),
                "{sent}"
            );
            assert!(!sent.contains("May still be open"), "{sent}");
            assert_eq!(
                sent.matches("[Stopped] Your owner stopped you").count(),
                1,
                "{sent}"
            );
        })
        .await;
}

/// The turn had ended with words and left only a goal: the mod's Stop pauses it, and the model is told.
#[tokio::test(flavor = "current_thread")]
async fn a_stop_with_only_a_goal_under_way_is_said() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let add = json!({"action": "add", "item": "automation-science-pack"});
            let t = setup(vec![
                reply("tool_use", vec![call("t1", "goal", add)]),
                end("On it."),
                end("ok"),
                end("ok"),
            ]);
            t.game.on_tool("goal", |_| {
                Box::pin(async { ToolResult::Ok(json!({"id": "g1", "status": "ACTIVE"})) })
            });
            t.turn().await;
            t.say("automate red science").await;
            t.game.push("stop", json!({}));
            t.turn().await;
            t.say("how many plates do we have?").await;
            let sent = t.req(t.api.request_count() - 1)["messages"].to_string();
            assert_eq!(sent.matches("Your owner stopped you").count(), 1, "{sent}");
            // (Said once: a second stop, with nothing under way, adds none.)
            t.game.push("stop", json!({}));
            t.turn().await;
            t.say("and gears?").await;
            let sent = t.req(t.api.request_count() - 1)["messages"].to_string();
            assert_eq!(sent.matches("Your owner stopped you").count(), 1, "{sent}");
        })
        .await;
}

/// The mod's build order works without any turn of the model: a Stop of it is said too, or the model goes on with its own plan.
#[tokio::test(flavor = "current_thread")]
async fn a_stop_of_the_mods_own_work_is_said() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let t = setup(vec![
                end("I'll build the drills first."),
                end("ok"),
                end("ok"),
            ]);
            t.turn().await;
            t.say("finish the ghosts").await;
            t.game.s.borrow_mut().autopilot = true;
            t.tick().await;
            t.game.s.borrow_mut().autopilot = false;
            t.game.push("stop", json!({}));
            t.turn().await;
            t.say("scout there").await;
            let sent = t.req(t.api.request_count() - 1)["messages"].to_string();
            assert_eq!(sent.matches("Your owner stopped you").count(), 1, "{sent}");
            // (With nothing under way a Stop says nothing.)
            t.game.push("stop", json!({}));
            t.turn().await;
            t.say("and gears?").await;
            let sent = t.req(t.api.request_count() - 1)["messages"].to_string();
            assert_eq!(sent.matches("Your owner stopped you").count(), 1, "{sent}");
        })
        .await;
}
