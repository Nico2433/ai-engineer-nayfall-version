//! Autopilot, wake-ups and reminders.
use super::*;

#[tokio::test(flavor = "current_thread")]
async fn with_keep_busy_off_a_local_model_told_only_hello_is_reminded_to_just_reply_and_cant_start_work()
 {
    local(async {
        let t = setup_with(
            vec![
                reply(
                    "tool_use",
                    vec![
                        text("Hello! Starting the early-game plan."),
                        call("m", "mine", json!({"name": "wood"})),
                    ],
                ),
                end("Hello!"),
                reply(
                    "tool_use",
                    vec![call("m1b", "mine", json!({"name": "wood"}))],
                ),
                end("You're welcome!"),
                reply(
                    "tool_use",
                    vec![call("m2", "mine", json!({"name": "wood"}))],
                ),
            ],
            local_cfg("qwen3:4b", 16384, true, false),
        );
        t.tick().await;
        t.say("Hello!").await;
        assert!(
            t.first_text(0)
                .contains("Autopilot mode is off: do what was asked")
        );
        assert_eq!(t.game.called("mine"), 0);
        t.say("okay thanks again").await; // thanks is chat too
        assert_eq!(t.game.called("mine"), 0);
        t.say("get me wood").await;
        assert!(t.game.called("mine") > 0); // a real request works
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn keep_busy_mode_a_local_model_isnt_woken_when_theres_nothing_to_do_it_would_improvise() {
    local(async {
        let t = setup_with(
            vec![end("ok")],
            local_cfg("qwen3:4b-instruct", 16384, false, false),
        );
        t.tick().await;
        t.game.s.borrow_mut().keep_busy = true;
        t.game.s.borrow_mut().autopilot = false;
        for tick in [10, 10 + IDLE_NUDGE_TICKS, 10 + IDLE_NUDGE_MAX_TICKS * 3] {
            t.game.s.borrow_mut().tick = tick;
            t.turn().await;
        }
        assert_eq!(t.api.request_count(), 0);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn keep_busy_off_nauvis_needing_the_owner_wakes_the_ai_once_by_its_event_never_by_idle_nudges()
 {
    local(async {
        let t = setup(vec![end("Please bring coal."), end("ok")]);
        let at = |tick: i64| {
            let t = &t;
            async move {
                t.game.s.borrow_mut().tick = tick;
                t.turn().await;
                t.api.request_count()
            }
        };
        t.tick().await;
        {
            let mut s = t.game.s.borrow_mut();
            s.keep_busy = true;
            s.autopilot = false;
            s.keep_busy_state = Some("needs_owner".into());
        }
        t.game.push("keep_busy_needs_owner", json!({"reason": "bring 14 coal (found on nauvis) for stone-furnace", "told_owner": true}));
        // The mod told them in the chat window: no turn, however long it waits.
        for tick in [10, 10 + IDLE_NUDGE_TICKS, 10 + IDLE_NUDGE_MAX_TICKS * 3] {
            assert_eq!(at(tick).await, 0);
        }
        t.game.s.borrow_mut().keep_busy_state = Some("nothing_left".into());
        assert_eq!(at(10 + IDLE_NUDGE_MAX_TICKS * 6).await, 0);
        // It rides along with the next turn, as read.
        t.say("what now?").await;
        assert!(t.input(0).contains("bring 14 coal"));
        assert!(t.input(0).contains("has read this in the chat window"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn keep_busy_mode_automatic_turns_arent_limited() {
    local(async {
        let t = setup((0..AUTO_TURNS + 4).map(|_| end("ok")).collect());
        t.tick().await;
        t.game.s.borrow_mut().keep_busy = true;
        t.game.s.borrow_mut().busy = true; // a job is running, so idle wake-ups stay out of this
        t.say("what are you up to").await;
        for _ in 0..AUTO_TURNS + 3 {
            t.game.push("job_done", json!({"job": "x", "result": {}}));
            t.turn().await;
        }
        assert_eq!(t.api.request_count(), (AUTO_TURNS + 4) as usize);
        assert!(!t.game.said_texts().iter().any(|s| s.contains("paused")));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn keep_busy_mode_once_the_build_order_is_done_nothing_running_wakes_the_ai_waiting_longer_while_wake_ups_start_nothing()
 {
    local(async {
        let t = setup((0..4).map(|_| end("ok")).collect());
        let at = |tick: i64| {
            let t = &t;
            async move {
                t.game.s.borrow_mut().tick = tick;
                t.turn().await;
                t.api.request_count()
            }
        };
        t.tick().await;
        t.game.s.borrow_mut().keep_busy = true;
        t.game.s.borrow_mut().autopilot = true;
        assert_eq!(at(0).await, 0); // the build order runs: no turns
        assert_eq!(at(IDLE_NUDGE_MAX_TICKS * 2).await, 0);
        t.game.s.borrow_mut().autopilot = false; // done
        assert_eq!(at(10).await, 0); // idle from here
        assert_eq!(at(10 + IDLE_NUDGE_TICKS - 1).await, 0);
        assert_eq!(at(10 + IDLE_NUDGE_TICKS).await, 1);
        let woken = t.first_text(0);
        let last = t.input(0);
        assert!(last.contains("idle: autopilot mode is on, but the game's own build order"));
        assert!(last.contains("Autopilot is on.")); // told on its first turn
        let _ = woken;
        let start = 10 + IDLE_NUDGE_TICKS + 1; // that wake-up started nothing: the next one waits twice as long
        assert_eq!(at(start).await, 1);
        assert_eq!(at(start + IDLE_NUDGE_TICKS).await, 1);
        assert_eq!(at(start + 2 * IDLE_NUDGE_TICKS).await, 2);
        // A running job resets the wait; nothing is woken while it runs.
        t.game.s.borrow_mut().busy = true;
        assert_eq!(at(100_000).await, 2);
        t.game.s.borrow_mut().busy = false;
        assert_eq!(at(100_001).await, 2);
        assert_eq!(at(100_001 + IDLE_NUDGE_TICKS).await, 3);
        // Turned off: no more wake-ups.
        t.game.s.borrow_mut().keep_busy = false;
        assert_eq!(at(200_000).await, 3);
        assert_eq!(at(200_000 + IDLE_NUDGE_MAX_TICKS).await, 3);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_build_orders_new_log_lines_are_printed_in_the_terminal_not_old_ones() {
    local(async {
        let lines: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(vec![]));
        let l2 = lines.clone();
        let t = build(
            vec![],
            claude(),
            TempDir::new("runner"),
            Some(Rc::new(move |l| l2.borrow_mut().push(l.to_string()))),
        );
        t.game.s.borrow_mut().build_log = vec![(1, "from before the app started".into())];
        t.tick().await;
        t.game.s.borrow_mut().build_log.extend([
            (2, "building a coal loop".to_string()),
            (3, "refueling machines".to_string()),
        ]);
        t.tick().await;
        t.tick().await;
        let built: Vec<String> = lines
            .borrow()
            .iter()
            .filter(|l| l.starts_with("build order:"))
            .cloned()
            .collect();
        assert_eq!(
            built,
            vec![
                "build order: building a coal loop",
                "build order: refueling machines"
            ]
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn terminal_lines_the_chat_window_doesnt_already_show_go_to_it_too() {
    local(async {
        let t = setup(vec![
            reply("tool_use", vec![call("t", "mine", json!({"name": "coal"}))]),
            end("Mining."),
        ]);
        t.tick().await;
        t.say("mine coal").await;
        let logged = t.game.logged();
        assert!(
            logged
                .iter()
                .any(|l| l.contains("tool mine {\"name\":\"coal\"}"))
        );
        assert!(logged.iter().any(|l| l.contains("turn took")));
        // Lines noted together go in one call.
        assert!(t.game.s.borrow().log_calls < logged.len());
        // The owner's message and the reply are already in the window.
        assert!(
            !logged
                .iter()
                .any(|l| l.contains("mine coal") && !l.contains("tool mine")
                    || l.contains("Mining."))
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn crafting_finishing_during_a_job_waits_for_the_job_routine_events_skip_the_automatic_look_around()
 {
    local(async {
        let t = setup(vec![end("On it."), end("Done.")]);
        t.tick().await;
        t.say("build drills").await;
        t.game.s.borrow_mut().busy = true;
        t.game.push("crafting_done", json!({"inventory": []}));
        t.tick().await;
        assert!(!t.runner.busy());
        t.game.s.borrow_mut().busy = false;
        t.game
            .push("job_done", json!({"job": "4 steps", "result": {}}));
        t.turn().await;
        assert_eq!(t.api.request_count(), 2);
        let input = t.input(1);
        assert!(
            input.contains("crafting_done")
                && input.contains("job_done: 4 steps")
                && !input.contains("[What you see now]")
        );
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_reminder_wakes_the_ai_saying_the_timer_is_done_with_the_note_and_a_fresh_look_around() {
    local(async {
        let t = setup(vec![end("Waiting."), end("Harvesting.")]);
        t.tick().await;
        t.say("get wood").await;
        t.game.push("reminder", json!({"note": "harvest the wood-rock-trees"}));
        t.turn().await;
        assert_eq!(t.api.request_count(), 2);
        let input = t.input(1);
        assert!(input.contains("reminder: Reminder fired; this timer is no longer pending. Use the current observation and act on the note. Note: harvest the wood-rock-trees"));
        assert_eq!(input.matches("[What you see now]").count(), 1);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn polls_tell_the_mod_while_a_turn_runs_so_the_build_order_waits_for_it() {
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
        t.tick().await;
        held.release();
        t.runner.idle().await;
        t.tick().await;
        assert_eq!(t.game.s.borrow().thinking, vec![false, false, true, false]);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn what_the_owner_has_read_still_wakes_the_ai_when_there_is_something_to_do() {
    local(async {
        let t = setup(vec![end("Hi."), end("Okay.")]);
        t.tick().await;
        t.say("hi").await; // (an event starts a turn only after its owner has spoken)
        t.game.push("engineer_respawned", json!({"position": {"x": 1, "y": 2}, "note": "Came back far from the base.", "told_owner": true, "act": true}));
        t.turn().await;
        assert_eq!(t.api.request_count(), 2);
        assert!(t.input(1).contains("has read this in the chat window"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn of_a_death_only_what_stays_on_the_corpse_has_been_read() {
    local(async {
        let t = setup(vec![end("Hi."), end("Okay.")]);
        t.tick().await;
        t.say("hi").await;
        t.game.push("engineer_died", json!({"cause": "a biter", "note": "My things stay on my corpse.", "told_owner": true, "act": true}));
        t.turn().await;
        assert_eq!(t.api.request_count(), 2);
        let said = t.input(1);
        assert!(said.contains("don't repeat that part; that you died they haven't read"), "{said}");
        assert!(!said.contains("don't repeat it"), "{said}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_estimated_cost_is_added_up_and_shown_in_the_status() {
    local(async {
        let t = setup(vec![json!({
            "stop_reason": "end_turn", "content": [text("Hi")], "model": "claude-sonnet-5-6",
            "usage": {"input_tokens": 1000, "output_tokens": 1000, "cache_read_input_tokens": 1_000_000, "cache_creation_input_tokens": 0}
        })]);
        t.tick().await;
        t.say("hi").await;
        // 1000 * $2 + 1000 * $10 + 1M * $0.10, per million tokens = $0.112
        assert_eq!(t.game.statuses().last().unwrap(), "$0.11 spent");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_engineers_name_is_told_once_on_the_next_turn_and_again_after_a_rename_without_starting_a_turn()
 {
    local(async {
        let t = setup(vec![end("Hi!"), end("Sure."), end("Okay.")]);
        t.game.s.borrow_mut().name = Some("Rusty".into());
        t.tick().await;
        t.tick().await;
        assert_eq!(t.api.request_count(), 0); // a name alone doesn't wake the AI
        t.say("hi").await;
        assert!(t.input(0).contains("[Setting] Your name is Rusty"));
        t.say("mine wood").await;
        assert!(!t.input(1).contains("Your name is"));
        t.game.s.borrow_mut().name = Some("Bolt".into());
        t.say("hello").await;
        assert!(t.input(2).contains("[Setting] Your name is Bolt"));
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_mods_own_corpse_trips_dont_wake_the_ai_they_ride_along_with_the_next_turn() {
    local(async {
        let t = setup(vec![end("Hi."), end("Okay.")]);
        t.tick().await;
        t.say("hi").await; // (an event starts a turn only after its owner has spoken)
        t.game.push("corpse_unsafe", json!({"position": {"x": 1, "y": 2}, "danger": "deadly: within reach of an enemy medium-worm-turret", "told_owner": true}));
        t.turn().await;
        assert_eq!(t.api.request_count(), 1);
        t.say("what happened?").await;
        assert!(t.input(1).contains("corpse_unsafe"));
    })
    .await;
}
