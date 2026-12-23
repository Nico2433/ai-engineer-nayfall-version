//! Port of app/test/agent.test.ts.
mod common;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::api::Signal;
use engineer_core::config::{LocalModel, cost_of};
use engineer_core::prompt::personality;
use serde_json::{Value, json};
use std::rc::Rc;

struct T {
    dir: TempDir,
    api: Rc<FakeApi>,
    agent: Agent,
    hooks: TestHooks,
}

fn claude_config(model: &str) -> AgentConfig {
    AgentConfig {
        model: model.into(),
        effort: "medium".into(),
        ..Default::default()
    }
}

fn local_model(model: &str, context: i64, think: bool) -> LocalModel {
    LocalModel {
        url: Some("http://localhost:11434".into()),
        model: Some(model.into()),
        context: Some(context),
        think: Some(think),
        ..Default::default()
    }
}

fn local_config(model: &str, context: i64, think: bool) -> AgentConfig {
    AgentConfig {
        provider: Some("local".into()),
        model: "sonnet".into(),
        effort: "medium".into(),
        local: Some(local_model(model, context, think)),
        ..Default::default()
    }
}

fn setup(responses: Vec<Value>, config: AgentConfig) -> T {
    let dir = TempDir::new("agent");
    let api = FakeApi::new(responses);
    let agent = Agent::new(
        api.clone(),
        config,
        dir.path(),
        "save-1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    T {
        dir,
        api,
        agent,
        hooks: TestHooks::new(),
    }
}

fn claude(responses: Vec<Value>) -> T {
    setup(responses, claude_config("opus"))
}

fn local(responses: Vec<Value>, model: &str) -> T {
    setup(responses, local_config(model, 16384, false))
}

impl T {
    fn saved(&self) -> Vec<Value> {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(self.dir.join("save-1.json")).unwrap())
                .unwrap();
        v["messages"].as_array().unwrap().clone()
    }
    async fn run(&self, input: &str) {
        self.agent
            .run(input, &self.hooks, &Signal::new(), TurnRecord::default())
            .await
            .unwrap();
    }
}

/// Every call works; a job it starts is said with `started`, as the mod does.
fn ok_tool(name: &str, input: &Value) -> ToolOutcome {
    Ok(ToolResult::Ok(if catalog().is_job(name, input) {
        json!({"started": name})
    } else {
        json!({})
    }))
}

fn user(t: &str) -> Value {
    json!({"role": "user", "content": [{"type": "text", "text": t}]})
}

fn assistant(t: &str) -> Value {
    json!({"role": "assistant", "content": [{"type": "text", "text": t}]})
}

fn content_text(m: &Value) -> String {
    m["content"][0]["text"].as_str().unwrap_or("").to_string()
}

fn count_apps(history: &[Value]) -> usize {
    history
        .iter()
        .filter(|m| {
            m["role"] == "user" && engineer_core::wire::stringify(&m["content"]).contains("[App]")
        })
        .count()
}

#[tokio::test(flavor = "current_thread")]
async fn a_turn_runs_tools_speaks_progress_and_final_text_and_keeps_history_append_only() {
    let t = claude(vec![
        reply(
            "tool_use",
            vec![
                json!({"type": "thinking", "thinking": "Checking the area.", "signature": "s"}),
                call("t1", "observe", json!({"radius": 16})),
            ],
        ),
        reply("end_turn", vec![text("There's iron to the east.")]),
    ]);
    t.hooks
        .inbox
        .borrow_mut()
        .push("[Your owner says] also grab wood".into());
    t.run("[Your owner says] what's around?").await;
    assert_eq!(
        *t.hooks.tools.borrow(),
        vec![("observe".to_string(), json!({"radius": 16}))]
    );
    assert_eq!(
        *t.hooks.said.borrow(),
        vec![
            ("Checking the area.".to_string(), true),
            ("There's iron to the east.".to_string(), false)
        ]
    );
    let (first, second) = (t.api.request(0), t.api.request(1));
    assert_eq!(first["model"], "claude-opus-5-5");
    assert_eq!(
        first["thinking"],
        json!({"type": "adaptive", "display": "updates", "block_binding": {"prefix_mismatch_behavior": "drop_block"}})
    );
    assert_eq!(first["fallbacks"], "default");
    assert_eq!(
        first["system"][0]["cache_control"],
        json!({"type": "ephemeral", "ttl": "1h"})
    );
    assert_eq!(first["cache_control"], json!({"type": "ephemeral"}));
    assert_eq!(
        first["context_management"]["edits"][0]["trigger"],
        json!({"type": "input_tokens", "value": COMPACT_AT})
    );
    assert!(
        first["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["eager_input_streaming"] == true)
    );
    let n = first["messages"].as_array().unwrap().len();
    assert_eq!(
        second["messages"].as_array().unwrap()[..n],
        first["messages"].as_array().unwrap()[..]
    );
    let results = &second["messages"].as_array().unwrap().last().unwrap()["content"];
    assert!(results[0]["type"] == "tool_result" && results[0]["tool_use_id"] == "t1");
    assert_eq!(
        results[1],
        json!({"type": "text", "text": "[New message: the current request] [Your owner says] also grab wood"})
    );
    assert_eq!(t.saved().len(), 4);
}

#[test]
fn one_hour_cache_writes_cost_2x_input_five_minute_writes_1_25x() {
    let usage = json!({"input_tokens": 0, "output_tokens": 0, "cache_creation_input_tokens": 2_000_000,
        "cache_creation": {"ephemeral_1h_input_tokens": 1_000_000, "ephemeral_5m_input_tokens": 1_000_000}});
    // Sonnet: 1M * $4 (1 hour) + 1M * $2.50 (5 minutes)
    assert!((cost_of("claude-sonnet-5-5", "sonnet", Some(&usage)) - 6.5).abs() < 1e-9);
}

#[tokio::test(flavor = "current_thread")]
async fn invalid_tool_input_goes_back_to_claude_without_running_the_tool() {
    let t = claude(vec![
        reply("tool_use", vec![call("t1", "walk_to", json!({"x": "far"}))]),
        reply("end_turn", vec![text("ok")]),
    ]);
    t.run("go").await;
    assert!(t.hooks.tools.borrow().is_empty());
    let last = t.api.request(1)["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last["content"][0]["is_error"], true);
}

#[tokio::test(flavor = "current_thread")]
async fn haiku_skips_betas_it_doesnt_support_and_a_refusal_gets_a_polite_reply() {
    let t = setup(vec![reply("refusal", vec![])], claude_config("haiku"));
    t.run("hi").await;
    let r = t.api.request(0);
    assert_eq!(
        r["thinking"],
        json!({"type": "adaptive", "block_binding": {"prefix_mismatch_behavior": "drop_block"}})
    );
    assert_eq!(
        r["betas"],
        json!(["compact-2026-01-12", "thinking-binding-controls-2026-08-01"])
    );
    assert!(t.hooks.said_texts()[0].contains("can't help"));
}

#[tokio::test(flavor = "current_thread")]
async fn stopping_mid_turn_answers_every_pending_tool_call_so_the_conversation_stays_valid() {
    let t = claude(vec![reply(
        "tool_use",
        vec![
            call("a", "mine", json!({"name": "iron-ore"})),
            call("b", "craft", json!({"recipe": "iron-gear-wheel"})),
        ],
    )]);
    let signal = Signal::new();
    let s2 = signal.clone();
    *t.hooks.handler.borrow_mut() = Box::new(move |name, _| {
        s2.abort();
        Ok(ToolResult::Ok(json!({"started": name})))
    });
    t.agent
        .run("go", &t.hooks, &signal, TurnRecord::default())
        .await
        .unwrap();
    let saved = t.saved();
    let results = saved.last().unwrap()["content"].as_array().unwrap().clone();
    assert_eq!(
        results
            .iter()
            .map(|r| r["tool_use_id"].clone())
            .collect::<Vec<_>>(),
        vec![json!("a"), json!("b")]
    );
    assert!(results[1]["content"].as_str().unwrap().contains("Stopped"));
}

#[tokio::test(flavor = "current_thread")]
async fn only_one_job_starts_per_response_other_tools_still_run() {
    let t = claude(vec![
        reply(
            "tool_use",
            vec![
                call("a", "take", json!({"x": 1, "y": 1})),
                call("b", "inventory", json!({})),
                call("c", "take", json!({"x": 2, "y": 2})),
            ],
        ),
        reply("end_turn", vec![]),
    ]);
    t.run("go").await;
    assert_eq!(t.hooks.tool_names(), vec!["take", "inventory"]);
    let results = t.saved()[2]["content"].clone();
    assert!(results[2]["tool_use_id"] == "c" && results[2]["is_error"] == true);
    assert!(
        results[2]["content"]
            .as_str()
            .unwrap()
            .contains("already started a job")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_research_that_failed_isnt_run_again_in_the_same_turn_and_repeating_it_ends_the_turn() {
    let again = || {
        reply(
            "tool_use",
            vec![call("r", "research", json!({"technology": "red-science"}))],
        )
    };
    let t = claude(vec![
        reply(
            "tool_use",
            vec![call("a", "research", json!({"technology": "red-science"}))],
        ),
        again(),
        again(),
        again(),
        reply("end_turn", vec![text("never asked for")]),
    ]);
    *t.hooks.handler.borrow_mut() =
        Box::new(|_, _| Ok(ToolResult::Err("Unknown technology red-science.".into())));
    t.run("research red science").await;
    assert_eq!(t.hooks.tools.borrow().len(), 1);
    assert_eq!(t.api.request_count(), 4);
    let repeated = t.saved()[4]["content"][0].clone();
    assert_eq!(repeated["is_error"], true);
    assert!(
        repeated["content"]
            .as_str()
            .unwrap()
            .contains("You already tried exactly this")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn after_a_stop_a_call_that_failed_earlier_in_the_turn_is_asked_of_the_game_again() {
    let research = call("r", "research", json!({"technology": "automation"}));
    let mut research2 = research.clone();
    research2["id"] = json!("r2");
    let t = claude(vec![
        reply("tool_use", vec![research]),
        reply("tool_use", vec![call("s", "stop", json!({}))]),
        reply("tool_use", vec![research2]),
        reply("end_turn", vec![text("Researching.")]),
    ]);
    let mut busy = true;
    *t.hooks.handler.borrow_mut() = Box::new(move |name, _| {
        if name == "stop" {
            busy = false;
            return Ok(ToolResult::Ok(json!({"stopped": "mining"})));
        }
        Ok(if busy {
            ToolResult::Err("Busy.".into())
        } else {
            ToolResult::Ok(json!({"researching": "automation"}))
        })
    });
    t.run("[Your owner says] research automation").await;
    assert_eq!(t.hooks.tool_names(), vec!["research", "stop", "research"]);
    let saved = t.saved();
    let c = &saved[saved.len() - 2]["content"][0];
    assert!(c["tool_use_id"] == "r2" && c["content"] == r#"{"researching":"automation"}"#);
}

#[tokio::test(flavor = "current_thread")]
async fn asked_to_bring_more_ore_than_is_mined_by_hand_a_refused_mine_runs_give_instead() {
    let t = claude(vec![
        reply(
            "tool_use",
            vec![call("a", "mine", json!({"name": "iron-ore", "count": 20}))],
        ),
        reply("end_turn", vec![text("I'm building a drill for it.")]),
    ]);
    *t.hooks.handler.borrow_mut() = Box::new(|name, _| {
        Ok(ToolResult::Err(if name == "mine" {
            "Not more than 10 iron-ore by hand: call give or insert instead".into()
        } else {
            "Not started yet: you're building a drill and chest for iron-ore".into()
        }))
    });
    t.run("[Your owner says] bring me 20 iron ore").await;
    assert_eq!(
        *t.hooks.tools.borrow(),
        vec![
            ("mine".to_string(), json!({"name": "iron-ore", "count": 20})),
            ("give".to_string(), json!({"item": "iron-ore", "count": 20}))
        ]
    );
    assert!(
        t.saved()[2]["content"][0]["content"]
            .as_str()
            .unwrap()
            .contains("you called give instead: Not started yet")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn any_call_that_failed_isnt_run_again_in_the_same_turn() {
    let again = || {
        reply(
            "tool_use",
            vec![call(
                "g",
                "goal",
                json!({"action": "add", "item": "copper-ore", "per_minute": 15}),
            )],
        )
    };
    let t = claude(vec![
        again(),
        again(),
        again(),
        again(),
        reply("end_turn", vec![text("never asked for")]),
    ]);
    *t.hooks.handler.borrow_mut() =
        Box::new(|_, _| Ok(ToolResult::Err("copper-ore is mined, not made".into())));
    t.run("automate copper").await;
    assert_eq!(t.hooks.tools.borrow().len(), 1);
    assert_eq!(t.api.request_count(), 4);
}

#[test]
fn steps_are_validated_against_the_schema_of_each_steps_tool() {
    let c = catalog();
    assert_eq!(c.validate("steps", &json!({"steps": [{"action": "place", "item": "stone-furnace", "x": 1, "y": 2}, {"action": "insert", "x": 1, "y": 2, "item": "coal"}]})), None);
    assert!(
        c.validate("steps", &json!({"steps": []}))
            .unwrap()
            .contains("1 to 20")
    );
    assert!(
        c.validate("steps", &json!({"steps": [{"action": "follow_me"}]}))
            .unwrap()
            .contains("action must be one of")
    );
    assert_eq!(
        c.validate(
            "steps",
            &json!({"steps": [{"action": "place", "item": "stone-furnace", "x": 1}]})
        )
        .as_deref(),
        Some("step 1 (place): Missing y")
    );
    assert!(
        c.validate(
            "steps",
            &json!({"steps": [{"action": "take", "x": 1, "y": 2, "radius": 3}]})
        )
        .unwrap()
        .contains("Unknown argument radius")
    );
    assert!(c.job_names.contains("steps"));
}

#[test]
fn a_conversation_left_with_unanswered_tool_calls_is_repaired_on_load_by_appending() {
    let t = claude(vec![]);
    std::fs::write(
        t.dir.join("save-1.json"),
        json!([user("hi"), {"role": "assistant", "content": [call("x", "observe", json!({}))]}])
            .to_string(),
    )
    .unwrap();
    let agent = Agent::new(
        t.api.clone(),
        claude_config("opus"),
        t.dir.path(),
        "save-1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    let h = agent.history();
    assert_eq!(h.len(), 3);
    assert!(h[2]["content"][0]["tool_use_id"] == "x" && h[2]["content"][0]["is_error"] == true);
    assert!(agent.interrupted);
}

#[tokio::test(flavor = "current_thread")]
async fn thinking_saved_under_an_older_system_prompt_is_removed_once_the_conversation_is_kept() {
    let t = claude(vec![reply("end_turn", vec![text("Still here.")])]);
    let thinking = json!({"type": "thinking", "thinking": "", "signature": "old"});
    std::fs::write(
        t.dir.join("save-1.json"),
        json!([user("hi"), {"role": "assistant", "content": [thinking, text("Hello!")]}, user("again"), {"role": "assistant", "content": [thinking]}]).to_string(),
    )
    .unwrap();
    let agent = Agent::new(
        t.api.clone(),
        claude_config("opus"),
        t.dir.path(),
        "save-1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    assert_eq!(agent.history()[1]["content"], json!([text("Hello!")]));
    assert_eq!(agent.history()[3]["content"], json!([thinking])); // never left empty
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(t.dir.join("save-1.json")).unwrap()).unwrap();
    assert!(file["fingerprint"].is_string());

    agent
        .run(
            "[Your owner says] hi",
            &t.hooks,
            &Signal::new(),
            TurnRecord::default(),
        )
        .await
        .unwrap();
    let request = t.api.request(0);
    assert_eq!(
        request["thinking"]["block_binding"],
        json!({"prefix_mismatch_behavior": "drop_block"})
    );
    assert!(
        request["betas"]
            .as_array()
            .unwrap()
            .contains(&json!("thinking-binding-controls-2026-08-01"))
    );

    // Loading again with the same prompt changes nothing.
    let again = Agent::new(
        t.api.clone(),
        claude_config("opus"),
        t.dir.path(),
        "save-1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    assert_eq!(again.history(), agent.history());
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_gets_a_plain_request_no_cost_and_no_raw_thinking_in_the_chat() {
    let t = setup(
        vec![reply(
            "end_turn",
            vec![
                json!({"type": "thinking", "thinking": "Long raw reasoning...", "signature": ""}),
                text("Hi!"),
            ],
        )],
        local_config("qwen3:8b", 16384, true),
    );
    t.run("[Your owner says] hello").await;
    let r = t.api.request(0);
    assert_eq!(r["model"], "qwen3:8b");
    assert!(r["system"].is_string());
    assert_eq!(
        r["thinking"],
        json!({"type": "enabled", "budget_tokens": 5120})
    );
    for key in [
        "betas",
        "cache_control",
        "context_management",
        "fallbacks",
        "output_config",
    ] {
        assert!(r.get(key).is_none(), "{key}");
    }
    assert!(
        !r["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t.get("eager_input_streaming").is_some())
    );
    assert_eq!(r["max_tokens"], 6144);
    assert_eq!(t.hooks.said_texts(), vec!["Hi!"]);
    assert_eq!(t.hooks.spent.get(), 0.0);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_models_turn_ends_once_a_job_starts_so_the_next_job_doesnt_replace_it() {
    let t = setup(
        vec![
            reply(
                "tool_use",
                vec![
                    text("On it."),
                    call("t1", "walk_to", json!({"x": 5, "y": 5})),
                ],
            ),
            reply(
                "tool_use",
                vec![text("On it."), call("t2", "mine", json!({"name": "coal"}))],
            ),
        ],
        local_config("qwen3:8b", 16384, true),
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] go").await;
    assert_eq!(t.hooks.tool_names(), vec!["walk_to"]);
    assert_eq!(t.api.request_count(), 1);
    let h = t.agent.history();
    assert!(
        h.last().unwrap()["content"][0]["type"] == "tool_result"
            && h.last().unwrap()["content"][0]["tool_use_id"] == "t1"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_only_announces_an_action_is_reminded_once_to_call_the_tool() {
    let t = local(
        vec![
            reply("end_turn", vec![text("I'll mine coal to fuel the drill.")]),
            reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "coal"}))],
            ),
            reply("end_turn", vec![text("I will now place the drill.")]),
            reply("end_turn", vec![text("I will place it now.")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get coal").await;
    assert_eq!(t.hooks.tool_names(), vec!["mine"]);
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": NUDGE}])
    );
    // The nudge isn't a new turn, so trimming the context never cuts the owner's request off it.
    assert_eq!(
        recent_turns(&t.agent.history(), 1)[0]["content"],
        json!([{"type": "text", "text": "[Your owner says] get coal"}])
    );
    // At most once per turn: the second announcement ends the turn.
    t.run("[Event] job_done").await;
    assert_eq!(t.api.request_count(), 4);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_asks_its_owner_something_isnt_nudged_to_act_one_that_only_announces_is()
{
    let cases: [(&str, bool); 6] = [
        (
            "Iron can't be made here. Would you like gold plates or lumber instead? Let me know and I'll get started.",
            false,
        ),
        (
            "Iron can't be made here. Let me know what you'd prefer and I'll get started.",
            false,
        ),
        ("I'll mine some iron now, shall I?", false),
        ("I'll mine some iron now.", true),
        // Stock closers after an announced action are no question: still nudged.
        (
            "I'll mine some iron now. Let me know if you need anything else.",
            true,
        ),
        ("Heading to the furnace. Anything else?", true),
    ];
    for (r, nudged) in cases {
        let t = local(
            vec![
                reply("end_turn", vec![text(r)]),
                reply("end_turn", vec![text("Done.")]),
            ],
            "qwen3:4b-instruct",
        );
        t.run("[Your owner says] make me 10 iron plates").await;
        assert_eq!(t.api.request_count(), if nudged { 2 } else { 1 }, "{r}");
        if nudged {
            assert_eq!(
                t.agent.history()[2]["content"],
                json!([{"type": "text", "text": NUDGE}])
            );
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_says_it_handed_items_over_without_calling_give_is_reminded_to_give_them()
 {
    let t = local(
        vec![
            reply("end_turn", vec![text("Gave you 6 wood.")]),
            reply(
                "tool_use",
                vec![call("t1", "give", json!({"item": "wood"}))],
            ),
            reply("end_turn", vec![text("Gave you 6 wood.")]),
        ],
        "qwen3:4b-instruct",
    );
    t.run("[Game events]\njob_done: mining wood -> {\"mined\":6,\"item\":\"wood\"}")
        .await;
    assert_eq!(t.hooks.tool_names(), vec!["give"]);
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": GIVE_NUDGE}])
    );
    // Once the give job is done, saying so is just the truth.
    t.run("[Game events]\njob_done: giving wood to you -> {\"given\":6,\"item\":\"wood\"}")
        .await;
    assert_eq!(t.api.request_count(), 3);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_claiming_more_than_its_give_handed_over_is_told_the_real_number_thanks_arent_nudged()
 {
    let t = local(
        vec![
            reply(
                "end_turn",
                vec![text("I've made 10 iron plates and given them to you.")],
            ),
            reply(
                "end_turn",
                vec![text("Sorry, I gave you only 1 iron plate.")],
            ),
            // Thanks for earlier: no give this turn, but no nudge either.
            reply(
                "end_turn",
                vec![text("You're welcome, I have given you the plates.")],
            ),
        ],
        "qwen3:4b-instruct",
    );
    t.run("[Game events]\njob_done: giving iron-plate to you -> {\"item\":\"iron-plate\",\"given\":1,\"note\":\"Only 1 of the 10 iron-plate asked for\"}").await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": give_count_nudge(1.0, "iron-plate")}])
    );
    assert_eq!(t.api.request_count(), 2);
    t.run("[Your owner says] thank you").await;
    assert_eq!(t.api.request_count(), 3);
}

#[tokio::test(flavor = "current_thread")]
async fn the_humor_setting_adds_a_personality_to_the_system_prompt_for_claude_and_local_models() {
    let done = || reply("end_turn", vec![text("Hi!")]);
    let t = setup(
        vec![done()],
        AgentConfig {
            humor: Some(3),
            ..claude_config("sonnet")
        },
    );
    t.run("[Your owner says] hi").await;
    assert!(
        t.api.request(0)["system"][0]["text"]
            .as_str()
            .unwrap()
            .ends_with(&personality(Some(3)))
    );
    assert!(personality(Some(3)).contains("stranded"));
    let l = setup(
        vec![done()],
        AgentConfig {
            humor: Some(0),
            ..local_config("qwen3:4b-instruct", 16384, false)
        },
    );
    l.run("[Your owner says] hi").await;
    assert!(
        l.api.request(0)["system"]
            .as_str()
            .unwrap()
            .contains(&personality(Some(0)))
    );
    assert_ne!(
        prompt_fingerprint(Some(2), &catalog(), ""),
        prompt_fingerprint(Some(3), &catalog(), "")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_made_the_items_another_way_is_reminded_to_hand_them_over_turns_later() {
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![
                    text("On it."),
                    call(
                        "t1",
                        "insert",
                        json!({"x": 1, "y": 1, "item": "stone", "count": 20}),
                    ),
                ],
            ),
            reply(
                "tool_use",
                vec![
                    text("On it."),
                    call(
                        "t2",
                        "take",
                        json!({"x": 1, "y": 1, "item": "stone-brick", "count": 10}),
                    ),
                ],
            ),
            reply(
                "end_turn",
                vec![text("Took 10 stone bricks from the furnace.")],
            ),
            reply(
                "tool_use",
                vec![
                    text("On it."),
                    call("t3", "give", json!({"item": "stone-brick", "count": 10})),
                ],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] give me 10 stone bricks").await;
    t.run("[Game events]\njob_done: putting stone -> {\"inserted\":20}")
        .await;
    t.run(
        "[Game events]\njob_done: taking -> {\"taken\":[{\"name\":\"stone-brick\",\"count\":10}]}",
    )
    .await;
    assert_eq!(t.hooks.tool_names(), vec!["insert", "take", "give"]);
    assert!(
        engineer_core::wire::stringify(&Value::Array(t.agent.history())).contains(HAND_OVER_NUDGE)
    );
}

#[tokio::test(flavor = "current_thread")]
async fn i_still_dont_have_them_keeps_an_unfinished_give_request_open_a_new_request_closes_it() {
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call(
                    "t1",
                    "craft",
                    json!({"recipe": "firearm-magazine", "count": 10}),
                )],
            ),
            reply("end_turn", vec![text("Crafting them now.")]),
            // Nudged, it still only talks: the turn ends without the magazines handed over.
            reply("end_turn", vec![text("They're queued.")]),
            // The owner complains: the request is still open, so talk gets the nudge again.
            reply("end_turn", vec![text("Sorry about that!")]),
            reply(
                "tool_use",
                vec![call(
                    "t2",
                    "give",
                    json!({"item": "firearm-magazine", "count": 10}),
                )],
            ),
            // A new request closes it: talk only gets the usual request nudge, not the hand-over one.
            reply("end_turn", vec![text("On it.")]),
            reply(
                "tool_use",
                vec![call("t3", "mine", json!({"name": "wood"}))],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make 10 firearm magazine and give to me")
        .await;
    t.run("[Your owner says] i still dont have the firearm magazines")
        .await;
    assert_eq!(t.hooks.tool_names(), vec!["craft", "give"]);
    t.run("[Your owner says] chop some trees").await;
    let all = engineer_core::wire::stringify(&Value::Array(t.agent.history()));
    assert_eq!(all.split(HAND_OVER_NUDGE).count() - 1, 2);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_models_repeated_lines_are_kept_once_saying_itll_wait_after_setting_a_reminder_isnt_nudged()
 {
    let looped = "I'll mine 3 trees.\n\nI'll then give the wood.\n\n".repeat(20);
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![
                    text(&looped),
                    call("t1", "remind_me", json!({"seconds": 30, "note": "check"})),
                ],
            ),
            reply("end_turn", vec![text("I'll wait for the reminder.")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get wood").await;
    assert_eq!(
        t.hooks.said_texts()[0],
        "I'll mine 3 trees.\n\nI'll then give the wood."
    );
    assert_eq!(t.api.request_count(), 2);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_answers_a_request_with_chat_only_is_told_to_start_it_chat_isnt() {
    let t = local(
        vec![
            reply("end_turn", vec![text("Thanks for asking! I'm doing well.")]),
            reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "wood", "count": 10}))],
            ),
            reply("end_turn", vec![text("Glad you like it!")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] collect 10 wood and put it in a chest")
        .await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": REQUEST_NUDGE}])
    );
    assert_eq!(t.hooks.tool_names(), vec!["mine"]);
    t.run("[Your owner says] i see the wood now").await;
    assert_eq!(t.api.request_count(), 3); // no nudge for chat
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_goes_silent_mid_request_is_told_to_go_on() {
    // Live Qwen3.5-9B: recipes and find, then a reply of only reasoning, and the request just stopped.
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call("t1", "find", json!({"name": "stone", "limit": 5}))],
            ),
            reply(
                "end_turn",
                vec![
                    json!({"type": "thinking", "thinking": "Now place a furnace.", "signature": ""}),
                ],
            ),
            reply(
                "tool_use",
                vec![
                    text("On it."),
                    call("t2", "mine", json!({"name": "stone", "count": 20})),
                ],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    assert_eq!(t.hooks.tool_names(), vec!["find", "mine"]);
    assert!(
        t.agent
            .history()
            .iter()
            .any(|m| m["content"] == json!([{"type": "text", "text": SILENT_NUDGE}]))
    );
    // (The mine job ends the turn: no fourth request.)
    assert_eq!(t.api.request_count(), 3);
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_saying_following_you_is_nudged_and_a_bare_tool_name_as_the_reply_is_run_as_that_tool()
 {
    let t = local(
        vec![
            reply("end_turn", vec![text("Following you.")]),
            reply("end_turn", vec![text("follow_me")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] come over here").await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": NUDGE}])
    );
    assert_eq!(t.hooks.tool_names(), vec!["follow_me"]);
    assert_eq!(t.agent.history()[3]["content"][0]["type"], "tool_use");
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_going_silent_after_taking_gear_it_was_asked_to_equip_is_nudged_once() {
    // Live Qwen3.5-9B: walk_to the chest, then on the job_done wake took the armor and replied with nothing.
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call("t1", "walk_to", json!({"x": 5.5, "y": 0.5}))],
            ),
            reply(
                "tool_use",
                vec![call("t2", "take", json!({"item": "mech-armor"}))],
            ),
            reply("end_turn", vec![text("\n\n")]),
            reply("end_turn", vec![text("")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] equip yourself for combat, the gear is in the chest")
        .await;
    t.run("[Events]\njob_done: walking to the chest").await;
    let nudges = t
        .agent
        .history()
        .iter()
        .filter(|m| m["content"] == json!([{"type": "text", "text": SILENT_NUDGE}]))
        .count();
    assert_eq!(nudges, 1);
}
#[tokio::test(flavor = "current_thread")]
async fn a_local_model_claiming_to_be_fortifying_with_no_tool_called_is_nudged_once() {
    // Live Qwen3.5-9B: "I'm fortifying the base ... right now." and no tool, so nothing happened and the turn ended.
    let t = local(
        vec![
            reply(
                "end_turn",
                vec![text(
                    "I'm fortifying the base at (27.5, 0.5) with turrets and walls right now.",
                )],
            ),
            reply(
                "tool_use",
                vec![call("t1", "walk_to", json!({"x": 27.5, "y": 0.5}))],
            ),
            reply("end_turn", vec![text("Done.")]),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] the natives are about to attack the base at (27.5,0.5), defend it")
        .await;
    let nudges = t
        .agent
        .history()
        .iter()
        .filter(|m| {
            let c = m["content"].to_string();
            c.contains(NUDGE) || c.contains(REQUEST_NUDGE)
        })
        .count();
    assert_eq!(nudges, 1);
    assert_eq!(t.hooks.tool_names(), vec!["walk_to"]);
}

#[tokio::test(flavor = "current_thread")]
async fn take_all_is_refused_unless_the_owner_asked_for_everything() {
    // Live Qwen3.5-9B emptied a chest of armors, capsules and ammo with take all=true after being told to arm.
    // (The frozen catalog has no `all`: what is checked is whether the app's refusal is the answer.)
    async fn refused(owner: &str) -> bool {
        let t = local(
            vec![
                reply(
                    "tool_use",
                    vec![call(
                        "t1",
                        "take",
                        json!({"x": -2.5, "y": 7.5, "all": true}),
                    )],
                ),
                reply("end_turn", vec![text("Done.")]),
            ],
            "qwen3:4b-instruct",
        );
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(owner).await;
        serde_json::to_string(&t.agent.history())
            .unwrap()
            .contains("didn't ask you to take everything")
    }
    assert!(refused("[Your owner says] equip yourself and clear the nests").await);
    assert!(!refused("[Your owner says] take everything from that chest").await);
}

#[tokio::test(flavor = "current_thread")]
async fn after_a_goal_starts_active_a_local_models_ill_reply_ends_the_turn_status_or_blocked_still_nudges()
 {
    async fn run(goal: Value, status: &'static str) -> usize {
        let t = local(
            vec![
                reply("tool_use", vec![call("g", "goal", goal)]),
                reply(
                    "end_turn",
                    vec![text(
                        "The automation is already active. I'll keep an eye on it.",
                    )],
                ),
                reply("end_turn", vec![text("I'll wait for it.")]),
            ],
            "qwen3:4b-instruct",
        );
        *t.hooks.handler.borrow_mut() = Box::new(move |_, _| {
            Ok(ToolResult::Ok(
                json!({"id": "g1", "item": "iron-gear-wheel", "status": status}),
            ))
        });
        t.run("[Your owner says] automate gears").await;
        count_apps(&t.agent.history())
    }
    assert_eq!(
        run(
            json!({"action": "add", "item": "iron-gear-wheel"}),
            "ACTIVE"
        )
        .await,
        0
    );
    assert_eq!(run(json!({"item": "iron-gear-wheel"}), "ACTIVE").await, 0);
    assert_eq!(
        run(json!({"action": "resume", "id": "g1"}), "ACTIVE").await,
        0
    );
    assert_eq!(
        run(json!({"action": "status", "id": "g1"}), "ACTIVE").await,
        1
    );
    assert_eq!(
        run(
            json!({"action": "add", "item": "iron-gear-wheel"}),
            "BLOCKED"
        )
        .await,
        1
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_claiming_it_filled_a_chest_without_calling_insert_is_told_to_insert() {
    let t = local(
        vec![
            reply(
                "end_turn",
                vec![text(
                    "I've filled the wooden chest with wood from the trees.",
                )],
            ),
            reply(
                "tool_use",
                vec![call(
                    "t1",
                    "insert",
                    json!({"x": 1, "y": 2, "item": "wood", "count": 20}),
                )],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Game events]\njob_done: mining wood -> {\"mined\":19,\"item\":\"wood\"}")
        .await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": INSERT_NUDGE}])
    );
    assert_eq!(t.hooks.tool_names(), vec!["insert"]);
}

#[tokio::test(flavor = "current_thread")]
async fn a_curly_apostrophe_counts_as_announcing_and_keep_filling_it_counts_as_a_request() {
    let t = local(
        vec![
            reply(
                "end_turn",
                vec![text(
                    "Thanks! I’ll start filling the chest with wood right away.",
                )],
            ),
            reply(
                "tool_use",
                vec![call(
                    "t1",
                    "insert",
                    json!({"x": 1, "y": 2, "item": "wood", "count": 1000}),
                )],
            ),
            reply("end_turn", vec![text("On it, filling now")]),
            reply(
                "tool_use",
                vec![call(
                    "t2",
                    "insert",
                    json!({"x": 1, "y": 2, "item": "wood", "count": 1000}),
                )],
            ),
        ],
        "qwen3:4b-instruct",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] keep filling it with wood").await;
    assert_eq!(
        t.agent.history()[2]["content"],
        json!([{"type": "text", "text": NUDGE}])
    );
    t.run("[Your owner says] you're not doing anything").await;
    assert_eq!(t.hooks.tool_names(), vec!["insert", "insert"]);
}

#[tokio::test(flavor = "current_thread")]
async fn without_cheats_a_local_model_isnt_offered_them_and_a_call_to_one_is_refused() {
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![call("c", "run_lua", json!({"code": "return 1"}))],
            ),
            reply("end_turn", vec![text("ok")]),
        ],
        "qwen3:4b-instruct",
    );
    t.run("[Your owner says] hi").await;
    let r = t.api.request(0);
    assert!(
        !r["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "run_lua")
    );
    assert!(
        !r["system"]
            .as_str()
            .unwrap()
            .contains("Options your owner turned on")
    );
    assert!(t.hooks.tools.borrow().is_empty());
}

#[test]
fn a_local_model_is_sent_the_turns_since_its_owners_last_two_requests_without_earlier_talk_only_replies()
 {
    let m = vec![
        user("[Your owner says] hi"),
        assistant("Hello."),
        user("[Your owner says] get wood"),
        assistant("I'll get wood."),
        user(NUDGE),
        assistant("I will now chop trees."),
        user("[Your owner says] do it"),
        json!({"role": "assistant", "content": [call("t1", "mine", json!({"name": "wood"}))]}),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "{}"}]}),
        user("[Game events]\njob_done: mining wood"),
        assistant("I'll give it to you."),
        user(NUDGE),
    ];
    let mut merged = m[8]["content"].as_array().unwrap().clone();
    merged.push(json!({"type": "text", "text": "[Game events]\njob_done: mining wood"}));
    assert_eq!(
        local_history(&m, 100_000),
        vec![
            json!({"role": "user", "content": [{"type": "text", "text": "[Your owner says] get wood"}, {"type": "text", "text": "[Your owner says] do it"}]}),
            m[7].clone(),
            json!({"role": "user", "content": merged}),
            // The current turn is sent whole, nudge included.
            m[10].clone(),
            m[11].clone(),
        ]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn reasoning_a_local_model_returns_as_reply_text_is_left_out_of_the_chat_and_the_history() {
    let t = local(
        vec![reply(
            "tool_use",
            vec![
                text("Okay, let's see. The owner wants coal...\n</think>\n\nOn it."),
                call("t1", "mine", json!({"name": "coal"})),
            ],
        )],
        "qwen3:4b",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get coal").await;
    assert_eq!(t.api.request(0)["thinking"], json!({"type": "disabled"}));
    assert_eq!(t.api.request(0)["max_tokens"], 2048);
    assert_eq!(t.hooks.said_texts(), ["On it."]);
    assert_eq!(
        t.agent.history()[1]["content"],
        json!([text("On it."), call("t1", "mine", json!({"name": "coal"}))])
    );
    assert_eq!(
        without_reasoning(&[text("thinking...</think>\nOn it.")]),
        vec![text("On it.")]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_reply_cut_off_before_any_text_or_tool_call_is_reported_instead_of_ending_silently() {
    let t = claude(vec![reply(
        "max_tokens",
        vec![json!({"type": "thinking", "thinking": "", "signature": "s"})],
    )]);
    t.run("[Your owner says] build a base").await;
    assert_eq!(
        *t.hooks.said.borrow(),
        vec![(
            "I ran out of room while thinking and didn't get to act. Try a simpler request."
                .to_string(),
            false
        )]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_reply_cut_off_while_thinking_is_retried_once_with_a_nudge() {
    let t = local(
        vec![
            reply(
                "max_tokens",
                vec![json!({"type": "thinking", "thinking": "hmm", "signature": "s"})],
            ),
            reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "coal"}))],
            ),
        ],
        "qwen3.5:9b",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get coal").await;
    assert!(
        t.hooks
            .said
            .borrow()
            .iter()
            .all(|(s, _)| !s.contains("ran out of room"))
    );
    let second = t.api.request(1).to_string();
    assert!(second.contains("Your reasoning ran too long"));
    assert!(
        t.agent
            .history()
            .iter()
            .any(|m| m["content"].to_string().contains("t1"))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_reply_cut_off_twice_on_an_open_request_gets_one_more_try_with_thinking_off() {
    let cut = || {
        reply(
            "max_tokens",
            vec![json!({"type": "thinking", "thinking": "hmm", "signature": "s"})],
        )
    };
    let t = setup(
        vec![
            cut(),
            cut(),
            reply(
                "tool_use",
                vec![call("t1", "mine", json!({"name": "coal"}))],
            ),
        ],
        local_config("qwen3.5:9b", 16384, true),
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] get coal").await;
    assert_eq!(t.api.request(1)["thinking"]["type"], "enabled");
    assert_eq!(t.api.request(2)["thinking"], json!({"type": "disabled"}));
    assert!(
        t.api
            .request(2)
            .to_string()
            .contains("Your reasoning ran too long")
    );
    assert!(
        t.hooks
            .said
            .borrow()
            .iter()
            .all(|(s, _)| !s.contains("ran out of room"))
    );
    assert!(
        t.agent
            .history()
            .iter()
            .any(|m| m["content"].to_string().contains("t1"))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_reply_cut_off_three_times_still_says_so() {
    let cut = || {
        reply(
            "max_tokens",
            vec![json!({"type": "thinking", "thinking": "hmm", "signature": "s"})],
        )
    };
    let t = setup(
        vec![cut(), cut(), cut(), reply("end_turn", vec![text("Okay.")])],
        local_config("qwen3.5:9b", 16384, true),
    );
    t.run("[Your owner says] get coal").await;
    assert!(
        t.hooks
            .said
            .borrow()
            .iter()
            .any(|(s, _)| s.contains("ran out of room"))
    );
}

#[test]
fn recent_turns_keeps_the_newest_whole_turns_that_fit_and_always_the_current_one() {
    let input = |s: &str| user(s);
    let rep = |id: &str| json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": "observe", "input": {}}]});
    let result = |id: &str| json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": "x".repeat(300)}]});
    let m = vec![
        input("one"),
        rep("a"),
        result("a"),
        input("two"),
        rep("b"),
        result("b"),
        input("three"),
    ];
    assert_eq!(recent_turns(&m, 1_000_000), m);
    // Room for turns two and three but not one: the cut lands on an input, never on tool results.
    assert_eq!(recent_turns(&m, 200), m[3..].to_vec());
    // Too small for anything: the current turn is still sent.
    assert_eq!(recent_turns(&m, 1), m[6..].to_vec());
}

#[tokio::test(flavor = "current_thread")]
async fn a_16k_local_context_with_thinking_on_still_finishes_a_turn_with_a_tool_call() {
    let t = setup(
        vec![
            reply(
                "tool_use",
                vec![call("g", "goal", json!({"item": "stone-brick"}))],
            ),
            reply("end_turn", vec![text("I set up a goal for stone bricks.")]),
        ],
        local_config("local-model", 16384, true),
    );
    assert!(t.agent.local_room() < MIN_ROOM);
    *t.hooks.handler.borrow_mut() = Box::new(|_, _| Ok(ToolResult::Ok(json!({"id": "g1"}))));
    t.run("[Your owner says] automate stone bricks").await;
    assert_eq!(
        t.hooks.said_texts(),
        vec!["I set up a goal for stone bricks."]
    );
    // The next request still carries the conversation.
    assert!(t.api.request(1)["messages"].as_array().unwrap().len() > 1);
}

#[tokio::test(flavor = "current_thread")]
async fn the_same_successful_call_over_and_over_is_refused_after_two_and_the_turn_ends() {
    let mut responses: Vec<Value> = (0..8)
        .map(|i| {
            reply(
                "tool_use",
                vec![call(&format!("o{i}"), "observe", json!({"radius": 16}))],
            )
        })
        .collect();
    responses.push(reply("end_turn", vec![text("Done looking.")]));
    let t = setup(responses, local_config("local-model", 32768, false));
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] what's around?").await;
    assert_eq!(t.hooks.tool_names(), vec!["observe", "observe"]);
    assert!(t.api.request_count() <= 6); // refused three times, then the turn ends
}

#[tokio::test(flavor = "current_thread")]
async fn the_same_tool_failing_the_same_way_three_times_ends_that_line_whatever_its_arguments() {
    let aim = |id: &str, x: i64| {
        reply(
            "tool_use",
            vec![call(
                id,
                "place",
                json!({"item": "burner-mining-drill", "x": x, "y": 2}),
            )],
        )
    };
    let t = claude(vec![
        aim("a", 1),
        aim("b", 2),
        aim("c", 3),
        reply("end_turn", vec![text("done")]),
    ]);
    *t.hooks.handler.borrow_mut() = Box::new(|_, input| {
        Ok(ToolResult::Err(format!(
            "No ore under {{x = {}, y = 2}} for burner-mining-drill.",
            input["x"]
        )))
    });
    t.run("put a drill on the gold").await;
    assert_eq!(t.hooks.tools.borrow().len(), 3);
    let saved = t.saved();
    let results: Vec<String> = [1, 2, 3]
        .iter()
        .map(|i| {
            saved[i * 2]["content"][0]["content"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert!(!results[0].contains("Stop doing this") && !results[1].contains("Stop doing this"));
    assert!(
        results[2].contains("failed this same way 3 times")
            && results[2].contains("tell your owner")
    );
}

#[test]
fn an_owners_correction_keeps_the_last_reply_the_owner_saw_and_only_that_one() {
    let m = vec![
        user("[Your owner says] hi"),
        assistant("Hello."),
        user("[Your owner says] how much stone is there?"),
        assistant("About 40."),
        user(NUDGE),
        assistant("I'll count."),
        user("[Your owner says] no, I meant iron"),
    ];
    let sent = local_history(&m, 100_000);
    assert_eq!(
        sent.iter().map(content_text).collect::<Vec<_>>(),
        vec![
            "[Your owner says] how much stone is there?",
            "I'll count.",
            "[Your owner says] no, I meant iron"
        ]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_that_says_it_will_let_the_running_job_finish_isnt_nudged_to_act() {
    for (running, nudged) in [(false, true), (true, false)] {
        let t = local(
            vec![
                reply(
                    "end_turn",
                    vec![text("I'll let the mining finish and then check.")],
                ),
                reply("end_turn", vec![text("Still checking.")]),
            ],
            "qwen3:4b-instruct",
        );
        t.agent.job_running.set(running);
        t.run("[Your owner says] any news").await;
        assert_eq!(t.api.request_count() > 1, nudged);
        if !nudged {
            assert_eq!(t.api.request_count(), 1);
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_running_job_and_a_reply_that_lets_it_finish_suppress_the_request_reminder_too() {
    for (running, count) in [(false, 2), (true, 1)] {
        let t = local(
            vec![
                reply(
                    "end_turn",
                    vec![text("The mining is in progress; let it finish.")],
                ),
                reply("end_turn", vec![text("Still waiting.")]),
            ],
            "qwen3:4b-instruct",
        );
        t.agent.job_running.set(running);
        t.run("[Your owner says] keep mining").await;
        assert_eq!(t.api.request_count(), count);
    }
}

#[test]
fn the_last_reply_is_sent_again_as_a_bounded_excerpt_even_when_the_budget_cut_its_turn() {
    let long = "x".repeat(5000);
    let m = vec![
        user("[Your owner says] first"),
        assistant(&long),
        user("[Your owner says] get wood"),
        json!({"role": "assistant", "content": [call("t1", "mine", json!({"name": "wood"}))]}),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "{}"}]}),
        user("[Your owner says] no, stone"),
    ];
    let sent = local_history(&m, 100_000);
    let replies: Vec<&Value> = sent
        .iter()
        .filter(|m| m["role"] == "assistant" && m["content"][0]["type"] == "text")
        .collect();
    assert_eq!(replies.len(), 1);
    assert!(engineer_core::wire::len(replies[0]["content"][0]["text"].as_str().unwrap()) <= 600);
    assert_eq!(sent.last().unwrap()["role"], "user");
    // A budget so small that only the current turn fits: the excerpt is still there, tool calls and results aren't.
    let tiny = local_history(&m, 1);
    assert!(!engineer_core::wire::stringify(&Value::Array(tiny)).contains("tool_use"));
}

fn goal_call(id: &str, input: Value) -> Value {
    reply("tool_use", vec![call(id, "goal", input)])
}

#[tokio::test(flavor = "current_thread")]
async fn a_one_time_count_automated_as_a_goal_is_refused_once_even_after_a_job_ended_the_turn() {
    let goal = json!({"item": "stone-brick", "per_minute": 10});
    let give = json!({"item": "stone-brick", "count": 10});
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![
                    text("On it."),
                    call("a", "mine", json!({"name": "stone", "count": 20})),
                ],
            ),
            goal_call("b", goal.clone()),
            reply(
                "tool_use",
                vec![text("On it."), call("c", "give", give.clone())],
            ),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    t.run("[Game event] job_done mine").await;
    assert_eq!(
        *t.hooks.tools.borrow(),
        vec![
            ("mine".to_string(), json!({"name": "stone", "count": 20})),
            ("give".to_string(), give)
        ]
    );
    assert!(
        engineer_core::wire::stringify(&Value::Array(t.agent.history())).contains(
            "Your owner asked for 10 stone-brick once, not automation: make them and hand them over with give (or insert into a chest), item and count."
        )
    );

    let t = local(
        vec![
            goal_call("a", goal.clone()),
            goal_call("b", goal.clone()),
            reply("end_turn", vec![text("Should I keep it?")]),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] craft 10 stone bricks please")
        .await;
    assert_eq!(*t.hooks.tools.borrow(), vec![("goal".to_string(), goal)]);
}

#[tokio::test(flavor = "current_thread")]
async fn a_goal_for_a_rate_automation_or_another_item_isnt_refused() {
    for (request, item) in [
        ("automate stone bricks", "stone-brick"),
        ("make 10 stone bricks per minute", "stone-brick"),
        ("make me 10 stone bricks/min", "stone-brick"),
        ("keep making, get me 10 stone bricks", "stone-brick"),
        ("make me 10 stone furnaces", "stone"),
    ] {
        let goal = json!({"action": "add", "item": item, "per_minute": 10});
        let t = local(
            vec![
                goal_call("a", goal.clone()),
                reply("end_turn", vec![text("Should I do more?")]),
            ],
            "qwen",
        );
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(&format!("[Your owner says] {request}")).await;
        assert_eq!(
            *t.hooks.tools.borrow(),
            vec![("goal".to_string(), goal)],
            "{request}"
        );
    }
}

const STEPS_FAILED: &str =
    "[Game events]\njob_failed: steps -> Step 1 of 1 failed (take): take from a chest needs count";

#[tokio::test(flavor = "current_thread")]
async fn a_local_model_resending_a_failed_job_in_a_later_turn_is_refused_and_then_stops() {
    // Live Qwen3.5-9B: the same steps call 28 times, each job_failed waking a new turn.
    let steps = json!({"steps": [{"action": "take", "item": "wooden-chest", "x": 4, "y": 10}]});
    let reordered = json!({"steps": [{"y": 10, "x": 4, "item": "wooden-chest", "action": "take"}]});
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![text("On it."), call("a", "steps", steps.clone())],
            ),
            reply(
                "tool_use",
                vec![text("On it."), call("b", "steps", reordered)],
            ),
            reply("tool_use", vec![call("c", "observe", json!({}))]),
            reply(
                "tool_use",
                vec![text("On it."), call("d", "steps", steps.clone())],
            ),
            reply("end_turn", vec![text("never asked for")]),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] take the chest").await;
    t.run(STEPS_FAILED).await;
    assert_eq!(t.hooks.tool_names(), vec!["steps", "observe"]);
    assert_eq!(t.api.request_count(), 4);
    assert!(engineer_core::wire::stringify(&Value::Array(t.agent.history())).contains(
        "You already sent exactly this call and it failed: Step 1 of 1 failed (take): take from a chest needs count. Change the arguments"
    ));
    assert_eq!(
        t.hooks
            .said_texts()
            .into_iter()
            .filter(|s| *s != "On it.")
            .collect::<Vec<_>>(),
        vec![
            "I'm stuck, so I stopped trying: Step 1 of 1 failed (take): take from a chest needs count"
        ]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_job_that_failed_only_because_it_is_not_ready_yet_may_be_sent_again() {
    // Live Qwen3.5-9B: "I'm stuck" on a brick the furnace was still smelting.
    let take = json!({"item": "stone-brick", "x": 2, "y": 0});
    let t = local(
        vec![
            reply(
                "tool_use",
                vec![text("On it."), call("a", "take", take.clone())],
            ),
            reply(
                "tool_use",
                vec![text("On it."), call("b", "take", take.clone())],
            ),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    t.run("[Game events]\njob_failed: taking from stone-furnace -> Nothing to take (stone-brick) from the stone-furnace yet: it's still making the first one")
        .await;
    assert_eq!(t.hooks.tool_names(), vec!["take", "take"]);
    assert!(t.hooks.said_texts().iter().all(|s| !s.contains("stuck")));
}

#[tokio::test(flavor = "current_thread")]
async fn a_failed_job_may_be_sent_again_after_something_changed_or_by_claude() {
    let steps = json!({"steps": [{"action": "take", "item": "wooden-chest", "x": 4, "y": 10}]});
    let again = |id: &str| {
        reply(
            "tool_use",
            vec![text("On it."), call(id, "steps", steps.clone())],
        )
    };
    for between in [
        "[Your owner says] try again",
        "[Game events]\njob_done: walk -> {}",
    ] {
        let t = local(vec![again("a"), assistant_reply(), again("b")], "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run("[Your owner says] take the chest").await;
        t.run(&format!("{STEPS_FAILED}\n")).await;
        t.run(between).await;
        assert_eq!(t.hooks.tool_names(), vec!["steps", "steps"], "{between}");
    }
    let t = claude(vec![again("a"), again("b")]);
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] take the chest").await;
    t.run(STEPS_FAILED).await;
    assert_eq!(t.hooks.tool_names(), vec!["steps", "steps"]);
}

fn assistant_reply() -> Value {
    reply("end_turn", vec![text("Should I try something else?")])
}

#[tokio::test(flavor = "current_thread")]
async fn a_silent_wake_is_nudged_only_while_the_owners_request_is_open() {
    // Live Qwen3.5-9B on Lignumis: mine stone, job_done, a reply of only reasoning, and nothing more happened.
    let silent = || reply("end_turn", vec![]);
    let mine = |id: &str| {
        reply(
            "tool_use",
            vec![
                text("On it."),
                call(id, "mine", json!({"name": "stone", "count": 20})),
            ],
        )
    };
    let wake = "[Game events]\njob_done: mine -> {}";
    let nudged = |t: &T| {
        engineer_core::wire::stringify(&Value::Array(t.agent.history())).contains("reply was empty")
    };

    let t = local(vec![mine("a"), silent(), mine("b")], "qwen");
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    // (An insert on the way to the bricks doesn't close the request.)
    t.run("[Game events]\njob_done: insert -> {\"inserted\":20}")
        .await;
    assert!(nudged(&t));
    assert_eq!(t.hooks.tool_names(), vec!["mine", "mine"]);

    // No request, one already answered, handed over, or stopped.
    let t = local(vec![silent()], "qwen");
    t.run(wake).await;
    assert!(!nudged(&t));

    let t = local(
        vec![
            mine("a"),
            reply("end_turn", vec![text("Should I make more?")]),
            silent(),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
    t.run("[Your owner says] make me 10 stone bricks").await;
    t.run(wake).await;
    t.run(wake).await;
    assert!(!nudged(&t));

    for (request, next, stop) in [
        (
            "make me 10 stone bricks",
            "[Game events]\njob_done: give -> {\"given\":10}",
            false,
        ),
        (
            "put 20 stone in the chest",
            "[Game events]\njob_done: insert -> {\"inserted\":20}",
            false,
        ),
        ("make me 10 stone bricks", wake, true),
    ] {
        let t = local(vec![mine("a"), silent()], "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(&format!("[Your owner says] {request}")).await;
        if stop {
            t.agent.stopped();
        }
        t.run(next).await;
        assert!(!nudged(&t), "{request}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn automating_only_an_ingredient_of_what_the_owner_asked_for_is_nudged_once() {
    let lumber = goal_call("g1", json!({"item":"lumber","per_second":0.167}));
    for (ask, goal, nudged) in [
        ("automate wood science packs", &lumber, true),
        ("keep making wood science packs", &lumber, true),
        ("I want 10 wood science packs per minute", &lumber, true),
        ("automate lumber", &lumber, false),
        ("build me a lumber mill", &lumber, false),
    ] {
        let monitor = || reply("end_turn", vec![text("I'll monitor the goal.")]);
        let t = local(vec![goal.clone(), monitor(), monitor()], "qwen");
        *t.hooks.handler.borrow_mut() =
            Box::new(|_, _| Ok(ToolResult::Ok(json!({"status":"ACTIVE"}))));
        t.run(&format!("[Your owner says] {ask}")).await;
        let history = serde_json::to_string(&t.agent.history()).unwrap();
        assert_eq!(
            history.matches("Your owner asked to automate").count(),
            usize::from(nudged),
            "{ask}: {history}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn hand_work_before_the_goal_the_owner_asked_for_is_refused_a_few_times() {
    let craft = |id: &str| {
        reply(
            "tool_use",
            vec![call(id, "craft", json!({"recipe":"lumber"}))],
        )
    };
    let goal = || goal_call("g1", json!({"item":"wood-science-pack"}));
    let done = || reply("end_turn", vec![text("Should I do anything else?")]);
    for (ask, calls, ran) in [
        (
            "automate wood science packs",
            vec![craft("a"), goal(), craft("b")],
            vec!["goal", "craft"],
        ),
        // Insisting goes through.
        (
            "automate wood science packs",
            vec![craft("a"), craft("b"), craft("c"), craft("d")],
            vec!["craft"],
        ),
        (
            "automate wood science packs",
            vec![goal(), craft("a")],
            vec!["goal", "craft"],
        ),
        ("make me 10 lumber", vec![craft("a")], vec!["craft"]),
        ("build me a lumber mill", vec![craft("a")], vec!["craft"]),
    ] {
        let mut responses = calls;
        responses.push(done());
        let t = local(responses, "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(&format!("[Your owner says] {ask}")).await;
        assert_eq!(t.hooks.tool_names(), ran, "{ask}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn hand_placing_before_the_goal_is_refused_a_few_times() {
    let place = |id: &str| {
        reply(
            "tool_use",
            vec![call(
                id,
                "place",
                json!({"item":"obsidiax-foundry","x":1,"y":2}),
            )],
        )
    };
    let steps = |id: &str| {
        reply(
            "tool_use",
            vec![call(
                id,
                "steps",
                json!({"steps":[{"action":"craft","recipe":"boiler"}]}),
            )],
        )
    };
    let goal = || goal_call("g1", json!({"item":"wood-science-pack"}));
    let done = || reply("end_turn", vec![text("Should I do anything else?")]);
    for (ask, calls, ran) in [
        (
            "automate the first science pack this planet needs",
            vec![place("a"), steps("b"), goal(), place("c")],
            vec!["goal", "place"],
        ),
        (
            "automate wood science packs",
            vec![place("a"), place("b"), place("c"), place("d")],
            vec!["place"],
        ),
        ("make me a foundry", vec![place("a")], vec!["place"]),
    ] {
        let mut responses = calls;
        responses.push(done());
        let t = local(responses, "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(ok_tool);
        t.run(&format!("[Your owner says] {ask}")).await;
        assert_eq!(t.hooks.tool_names(), ran, "{ask}");
    }
}

fn goal_added(_: &str, input: &Value) -> ToolOutcome {
    Ok(ToolResult::Ok(
        json!({"id": "g1", "status": if input["action"] == "cancel" { "CANCELLED" } else { "ACTIVE" }}),
    ))
}

#[tokio::test(flavor = "current_thread")]
async fn cancelling_a_goal_just_added_is_refused_once_unless_asked_or_reported() {
    let add = json!({"item": "automation-science-pack", "per_second": 1});
    let cancel = json!({"action": "cancel", "id": "g1"});
    // (what follows the add, how many cancels the model sends, how many reach the game)
    for (wake, sent, ran) in [
        ("reminder: check", 1, 0),
        ("reminder: check", 2, 1),
        ("[Your owner says] cancel that", 1, 1),
        ("[Your owner says] stop making science", 1, 1),
        ("goal_blocked: g1 (automation-science-pack): NO_ROOM", 1, 1),
    ] {
        let mut replies = vec![
            goal_call("a", add.clone()),
            reply("end_turn", vec![text("Should I do more?")]),
        ];
        replies.extend((0..sent).map(|i| goal_call(&format!("c{i}"), cancel.clone())));
        replies.push(reply("end_turn", vec![text("Should I do more?")]));
        let t = local(replies, "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(goal_added);
        t.run("[Your owner says] get research going").await;
        t.run(wake).await;
        let cancels = t
            .hooks
            .tools
            .borrow()
            .iter()
            .filter(|c| c.1 == cancel)
            .count();
        assert_eq!(cancels, ran, "{wake} x{sent}");
        assert_eq!(
            engineer_core::wire::stringify(&Value::Array(t.agent.history()))
                .contains("That goal was added moments ago"),
            ran < sent,
            "{wake} x{sent}"
        );
    }
}

/// The game's answer to goal calls: the id follows the item, so each item is its own goal.
fn goals_by_item(_: &str, input: &Value) -> ToolOutcome {
    let id = match input["item"].as_str() {
        Some("copper-plate") => "g2",
        Some(_) => "g1",
        None => input["id"].as_str().unwrap_or("g1"),
    };
    let status = if input["action"] == "cancel" {
        "CANCELLED"
    } else {
        "ACTIVE"
    };
    Ok(ToolResult::Ok(json!({"id": id, "status": status})))
}

const PACK_ASK: &str =
    "[Your owner says] get research going: automate the first science pack this planet needs";

#[tokio::test(flavor = "current_thread")]
async fn a_goal_done_for_another_item_leaves_the_automate_request_open() {
    let done = "[Game events]\ngoal_done: g2 (copper-plate): output verified. Tell your owner in a sentence.";
    let running = || reply("end_turn", vec![text("Verified and running.")]);
    // (request, the nudge expected)
    for (ask, nudge) in [
        (
            "[Your owner says] automate automation science packs",
            "[App] copper-plate is automated, but your owner asked to automate automation-science-pack: add a goal for automation-science-pack now.",
        ),
        (
            PACK_ASK,
            "[App] copper-plate is automated, but your owner asked to automate a science pack (goal with the pack's item name): add a goal for a science pack (goal with the pack's item name) now.",
        ),
    ] {
        // The pack's goal is added, cancelled by insisting, and an ingredient automated instead.
        let cancel = |id: &str| goal_call(id, json!({"action": "cancel", "id": "g1"}));
        let t = local(
            vec![
                goal_call("a", json!({"item": "automation-science-pack"})),
                cancel("b"),
                cancel("c"),
                cancel("d"),
                cancel("e"),
                goal_call("f", json!({"item": "copper-plate"})),
                reply("end_turn", vec![text("Should I wait?")]),
                running(),
                running(),
                running(),
            ],
            "qwen",
        );
        *t.hooks.handler.borrow_mut() = Box::new(goals_by_item);
        t.run(ask).await;
        t.run(done).await;
        t.run("reminder: check").await;
        let history = serde_json::to_string(&t.agent.history()).unwrap();
        assert_eq!(history.matches(nudge).count(), 1, "{ask}: {history}");
    }
    // With the asked goal still running, or once it's done, nothing is said.
    for (first, then) in [
        ("automation-science-pack", done),
        (
            "automation-science-pack",
            "[Game events]\ngoal_done: g1 (automation-science-pack): output verified.\ngoal_done: g2 (copper-plate): output verified.",
        ),
    ] {
        let t = local(
            vec![goal_call("a", json!({"item": first})), running(), running()],
            "qwen",
        );
        *t.hooks.handler.borrow_mut() = Box::new(goals_by_item);
        t.run(PACK_ASK).await;
        t.run(then).await;
        let history = serde_json::to_string(&t.agent.history()).unwrap();
        assert!(!history.contains("is automated, but"), "{history}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn cancelling_the_goal_the_owner_asked_for_is_refused_three_times() {
    let cancel = json!({"action": "cancel", "id": "g1"});
    for (wake, ran) in [("reminder: check", 1), ("[Your owner says] cancel it", 4)] {
        let mut replies = vec![
            goal_call("a", json!({"item": "automation-science-pack"})),
            reply("end_turn", vec![text("Should I do more?")]),
        ];
        replies.extend((0..4).map(|i| goal_call(&format!("c{i}"), cancel.clone())));
        replies.push(reply("end_turn", vec![text("Should I do more?")]));
        let t = local(replies, "qwen");
        *t.hooks.handler.borrow_mut() = Box::new(goals_by_item);
        t.run(PACK_ASK).await;
        t.run(wake).await;
        let cancels = t
            .hooks
            .tools
            .borrow()
            .iter()
            .filter(|c| c.1 == cancel)
            .count();
        // (The app's repeat guard stops identical successful calls after two.)
        assert_eq!(cancels, ran.min(2), "{wake}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn each_goal_just_added_is_refused_its_own_first_cancel() {
    let cancel = |id: &str, goal: &str| goal_call(id, json!({"action": "cancel", "id": goal}));
    let t = local(
        vec![
            goal_call("a", json!({"item": "iron-plate"})),
            goal_call("b", json!({"item": "copper-plate"})),
            cancel("c", "g1"),
            cancel("d", "g2"),
            reply("end_turn", vec![text("Should I do more?")]),
        ],
        "qwen",
    );
    *t.hooks.handler.borrow_mut() = Box::new(goals_by_item);
    t.run("[Your owner says] get plates going").await;
    assert_eq!(t.hooks.tool_names(), vec!["goal", "goal"]);
}

fn counted_tool(runs: &Rc<std::cell::Cell<usize>>) -> Box<dyn Fn(&str, &Value) -> ToolOutcome> {
    let runs = runs.clone();
    Box::new(move |_, _| {
        runs.set(runs.get() + 1);
        Ok(ToolResult::Ok(json!({})))
    })
}

fn tool_ids(history: &[Value], role: &str, kind: &str, key: &str) -> Vec<Value> {
    history
        .iter()
        .filter(|m| m["role"] == role)
        .flat_map(|m| m["content"].as_array().cloned().unwrap_or_default())
        .filter(|b| b["type"] == kind)
        .map(|b| b[key].clone())
        .collect()
}

#[tokio::test(flavor = "current_thread")]
async fn three_hundred_identical_calls_in_a_cut_off_reply_run_once_and_leave_a_short_history() {
    let calls: Vec<Value> = (0..300)
        .map(|i| call(&format!("t{i}"), "mine", json!({"name": "coal"})))
        .collect();
    let t = local(
        vec![
            reply("max_tokens", calls),
            reply("end_turn", vec![text("Done.")]),
        ],
        "qwen3.5:9b",
    );
    let runs = Rc::new(std::cell::Cell::new(0));
    *t.hooks.handler.borrow_mut() = counted_tool(&runs);
    t.run("[Your owner says] get coal").await;
    assert_eq!(runs.get(), 1);
    let h = t.agent.history();
    let uses = tool_ids(&h, "assistant", "tool_use", "id");
    assert_eq!(uses, vec![json!("t0")]);
    assert_eq!(tool_ids(&h, "user", "tool_result", "tool_use_id"), uses);
    assert!(
        h.iter()
            .any(|m| m["content"].to_string().contains("were ignored"))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn only_the_last_block_of_a_cut_off_reply_is_cut_off() {
    let t = local(
        vec![
            reply(
                "max_tokens",
                vec![
                    call("a", "find", json!({"name": "coal"})),
                    call("b", "find", json!({"name": "iron-ore"})),
                    call("c", "find", json!({"name": "stone"})),
                ],
            ),
            reply("end_turn", vec![text("Done.")]),
        ],
        "qwen3.5:9b",
    );
    let runs = Rc::new(std::cell::Cell::new(0));
    *t.hooks.handler.borrow_mut() = counted_tool(&runs);
    t.run("[Your owner says] get coal").await;
    assert_eq!(runs.get(), 2);
    let h = t.agent.history();
    let results: Vec<&Value> = h
        .iter()
        .flat_map(|m| m["content"].as_array().into_iter().flatten())
        .filter(|b| b["type"] == "tool_result")
        .collect();
    assert_eq!(results.len(), 3);
    assert!(results[0]["is_error"].is_null() && results[1]["is_error"].is_null());
    assert!(results[2]["content"].as_str().unwrap().contains("cut off"));
}

#[test]
fn limit_tool_calls_keeps_distinct_calls_up_to_the_cap() {
    let c: Vec<Value> = (0..12)
        .map(|i| call(&format!("t{i}"), "mine", json!({"n": i % 10})))
        .collect();
    let (kept, dropped) = limit_tool_calls(&c, Some(8));
    assert_eq!((kept.len(), dropped), (8, 4));
    assert_eq!(limit_tool_calls(&c, None).1, 2);
}

#[tokio::test(flavor = "current_thread")]
async fn the_mods_started_text_ends_the_turn_not_the_catalogs_job_flag() {
    // A job tool with nothing to start (arm with everything in hand): the model goes on.
    let t = claude(vec![
        reply(
            "tool_use",
            vec![call("a", "defense", json!({"action": "arm"}))],
        ),
        reply("end_turn", vec![text("Armed.")]),
    ]);
    *t.hooks.handler.borrow_mut() = Box::new(|_, _| Ok(ToolResult::Ok(json!({"equipped": {}}))));
    t.run("arm").await;
    assert_eq!(t.api.request_count(), 2);
    // A tool that isn't marked as a job but started one (craft fetching materials): the turn ends.
    let t = claude(vec![reply(
        "tool_use",
        vec![call("a", "craft", json!({"recipe": "iron-gear-wheel"}))],
    )]);
    *t.hooks.handler.borrow_mut() =
        Box::new(|_, _| Ok(ToolResult::Ok(json!({"started": "fetching"}))));
    t.run("gears").await;
    assert_eq!(t.api.request_count(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn a_call_the_game_never_answered_may_be_sent_again() {
    let again = || {
        reply(
            "tool_use",
            vec![call("a", "research", json!({"technology": "automation"}))],
        )
    };
    let t = claude(vec![again(), again(), reply("end_turn", vec![])]);
    *t.hooks.handler.borrow_mut() = Box::new(|_, _| Err("Factorio didn't answer in time".into()));
    t.run("go").await;
    assert_eq!(t.hooks.tool_names().len(), 2);
    assert!(
        t.saved()[2]["content"][0]["content"]
            .as_str()
            .unwrap()
            .contains("It may have run")
    );
}
