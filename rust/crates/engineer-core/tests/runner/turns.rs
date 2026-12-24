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
