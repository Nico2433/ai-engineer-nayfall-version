//! Compaction through the agent.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// The saved conversation, a restart, switching models

pub(super) struct Harness {
    pub(super) dir: TempDir,
}

impl Harness {
    pub(super) fn new(s: &Synth) -> Harness {
        let dir = TempDir::new("compaction");
        let saved = json!({
            "format": "plain",
            "fingerprint": prompt_fingerprint(None, &catalog(), ""),
            "messages": s.messages,
            "spoken": s.spoken.iter().map(|x| json!({"at": x.at, "text": x.text})).collect::<Vec<_>>(),
            "done": s.done.iter().map(|x| json!({"at": x.at, "text": x.text})).collect::<Vec<_>>(),
        });
        std::fs::write(dir.join("s.json"), saved.to_string()).unwrap();
        Harness { dir }
    }
    pub(super) fn agent(&self, cfg: AgentConfig) -> Agent {
        Agent::new(
            FakeApi::new(vec![]),
            cfg,
            self.dir.path(),
            "s",
            catalog(),
            None,
            None,
        )
        .unwrap()
    }
    pub(super) fn file(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.dir.join("s.json")).unwrap()).unwrap()
    }
}

#[test]
fn the_saved_conversation_stays_complete_the_state_survives_a_restart_and_a_clear_clears_it() {
    let s = long_conversation(12);
    let h = Harness::new(&s);
    let agent = h.agent(local_cfg(16384));
    let first = agent.request();
    let line = agent
        .take_shortened()
        .expect("it passed the high-water mark");
    assert!(
        line.starts_with("conversation shortened: ") && line.contains(" -> "),
        "{line}"
    );
    assert!(agent.take_shortened().is_none(), "one line per batch");
    // Nothing was deleted, and the state is saved beside the messages.
    let file = h.file();
    assert_eq!(file["messages"], json!(s.messages));
    assert!(file["compaction"]["cut"].as_u64().unwrap() > 0);
    // The same request again: same bytes, no new batch.
    assert_eq!(agent.request(), first);
    assert!(agent.take_shortened().is_none());
    // After a restart: the same request, byte for byte, with no new batch.
    let again = h.agent(local_cfg(16384));
    assert_eq!(again.request(), first);
    assert!(again.take_shortened().is_none());
    // The first message carries the summary of what was cut.
    let head = first["messages"][0]["content"][0]["text"].as_str().unwrap();
    assert!(head.starts_with("[Prior conversation] The app shortened this conversation"));
    // A clear starts again.
    again.reset().unwrap();
    let file = h.file();
    assert!(file.get("compaction").is_none() && file["messages"] == json!([]));
}

#[test]
fn a_state_that_doesnt_fit_the_messages_is_ignored() {
    let s = long_conversation(2);
    let mut saved = json!({"cut": 3, "slim": 99999});
    let c = Compaction::from_value(&saved, &s.messages);
    assert_eq!(c, Compaction::default());
    // A cut that isn't the start of a turn.
    saved = json!({"cut": 2, "slim": 5});
    assert_eq!(
        Compaction::from_value(&saved, &s.messages),
        Compaction::default()
    );
    let good = Compaction { cut: 0, slim: 5 };
    assert_eq!(
        Compaction::from_value(&good.to_value().unwrap(), &s.messages),
        good
    );
}

#[test]
fn switching_models_with_a_compacted_conversation_keeps_every_message_and_the_state() {
    let s = long_conversation(12);
    let h = Harness::new(&s);
    let agent = h.agent(local_cfg(16384));
    let local = agent.request();
    // To Claude: the history is taken as it is (one conversation), the whole of it, with nothing cut or shortened.
    let outcome = agent
        .switch_backend(FakeApi::new(vec![]), claude_cfg(), None)
        .unwrap();
    assert_eq!(outcome, SwitchOutcome::Reused);
    let claude = agent.request();
    assert_eq!(claude["messages"], json!(s.messages));
    assert!(claude["context_management"]["edits"][0]["trigger"]["value"] == COMPACT_AT);
    assert_eq!(h.file()["messages"], json!(s.messages));
    // And back to the local model: the same cut, so the same request as before.
    agent
        .switch_backend(FakeApi::new(vec![]), local_cfg(16384), None)
        .unwrap();
    assert_eq!(agent.request(), local);
}

#[test]
fn a_switch_that_has_to_summarize_hands_over_the_part_that_was_cut_too() {
    let mut s = long_conversation(12);
    // Reasoning without a signature can't go to Claude: the conversation is handed over as a summary.
    s.messages[1] = json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "hmm"}, {"type": "tool_use", "id": "toolu_1", "name": "observe", "input": {"radius": 16}}]});
    let h = Harness::new(&s);
    let agent = h.agent(local_cfg(16384));
    let _ = agent.request();
    assert!(h.file()["compaction"]["cut"].as_u64().unwrap() > 0);
    let outcome = agent
        .switch_backend(FakeApi::new(vec![]), claude_cfg(), None)
        .unwrap();
    assert_eq!(outcome, SwitchOutcome::Summarized);
    let file = h.file();
    assert_eq!(file["messages"], json!([]));
    assert!(file.get("compaction").is_none());
    let handed: String = file["handoff"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["text"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    // Requests from the part that was cut are in it, and the failure reasons.
    assert!(handed.contains("task number 0") && handed.contains("task number 11"));
    let summary = agent.handoff_summary();
    assert!(summary.starts_with("[Prior conversation] Your owner switched you"));
}

#[test]
fn the_claude_api_conversation_is_never_edited_signed_thinking_included() {
    let mut s = long_conversation(12);
    s.messages[1] = json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "hmm", "signature": "sig-1"}, {"type": "tool_use", "id": "toolu_1", "name": "observe", "input": {"radius": 16}}]});
    let h = Harness::new(&s);
    let mut saved = h.file();
    saved["format"] = json!("claude");
    std::fs::write(h.dir.join("s.json"), saved.to_string()).unwrap();
    let agent = h.agent(claude_cfg());
    let request = agent.request();
    assert_eq!(request["messages"], json!(s.messages));
    assert_eq!(request["messages"][1]["content"][0]["signature"], "sig-1");
    assert_eq!(
        request["context_management"],
        json!({"edits": [{"type": "compact_20260112", "trigger": {"type": "input_tokens", "value": COMPACT_AT}}]})
    );
    assert!(agent.take_shortened().is_none());
    assert!(h.file().get("compaction").is_none());
}

#[tokio::test(flavor = "current_thread")]
async fn a_turn_logs_one_line_when_it_shortens_the_conversation_and_tells_the_owner_nothing() {
    let s = long_conversation(12);
    let h = Harness::new(&s);
    let api = FakeApi::new(vec![
        reply("end_turn", vec![text("Ok.")]),
        reply("end_turn", vec![text("Ok.")]),
    ]);
    let agent = Agent::new(
        api.clone(),
        local_cfg(16384),
        h.dir.path(),
        "s",
        catalog(),
        None,
        None,
    )
    .unwrap();
    let hooks = TestHooks::new();
    agent
        .run(
            "[Your owner says] what now?",
            &hooks,
            &Signal::new(),
            TurnRecord::default(),
        )
        .await
        .unwrap();
    let mut logs = hooks.logs.borrow().clone();
    assert_eq!(logs.pop().as_deref(), Some("turn ended: words"));
    assert_eq!(logs.len(), 1, "{logs:?}");
    assert!(logs[0].starts_with("conversation shortened: "));
    assert!(hooks.said_texts().iter().all(|t| !t.contains("shortened")));
    let sent = api.request(0);
    assert!(
        sent["messages"][0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("shortened this conversation")
    );
    // Still the same state for the next request of the turn.
    assert!(!rendered(&[sent["messages"].clone()]).is_empty());
}

#[test]
fn the_summary_and_slimming_are_built_from_the_messages_alone() {
    // The helpers are pure: no clock, no randomness, no model.
    let s = long_conversation(6);
    let a = compaction::shortened_summary(&s.messages, 20, &kept(&s), 32768, 19_600);
    let b = compaction::shortened_summary(&s.messages, 20, &kept(&s), 32768, 19_600);
    assert_eq!(a, b);
    let brief = handoff_entries_with(&s.messages, Some(&s.spoken), Some(0), &s.done, Detail::Full);
    assert!(brief.iter().any(|e| e.kind == "failed"));
}

#[test]
fn a_current_turn_that_alone_stays_above_the_mark_isnt_shortened_again_for_a_small_gain() {
    let budget = 14_000;
    let cap = 400;
    let mut s = Synth::new();
    s.episode("first", 9000);
    s.episode("second", 9000);
    // (What keeps the turn large is a long failure to report, which is never shortened.)
    s.owner_asks("third, with a long failure to report", 300);
    s.round("place", json!({"x": 1}), &"x".repeat(26_000), true);
    let n = s.messages.len();
    let first = compaction::plan(&s.messages, Compaction::default(), budget, cap, &latest())
        .expect("the first batch");
    assert!(first.before - first.after >= budget / 10);
    // The turn goes on, each look a little larger: shortening the one before gains less than a tenth of the room (two of them would).
    let mut state = first.state;
    for k in 0..2 {
        s.round(
            "observe",
            json!({"radius": 16 + k}),
            &filler("observed", k, 2000),
            false,
        );
        assert!(
            compaction::plan(&s.messages, state, budget, cap, &latest()).is_none(),
            "a batch after {} messages of the turn",
            s.messages.len() - n
        );
        state = first.state;
    }
}

#[test]
fn a_model_with_twice_the_context_doesnt_keep_the_smaller_ones_cut_but_a_slightly_larger_one_does()
{
    let s = long_conversation(12);
    for (context, keeps) in [(65536, false), (24576, true)] {
        let h = Harness::new(&s);
        let agent = h.agent(local_cfg(16384));
        let _ = agent.request();
        let cut = h.file()["compaction"]["cut"].as_u64().unwrap();
        assert!(cut > 0);
        agent
            .switch_backend(FakeApi::new(vec![]), local_cfg(context), None)
            .unwrap();
        let saved = h.file()["compaction"]["cut"].as_u64().unwrap_or(0);
        assert_eq!(saved == cut, keeps, "{context}: {saved} vs {cut}");
        assert_eq!(h.file()["messages"], json!(s.messages));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Inside a turn: the shape of a live case (a 32K model with about 6,000 tokens of room: the turn's input holds a look of
// ~2,500 tokens, then the model looks twice more, 4.4 KB and 7.9 KB)

/// One owner turn as that case had it, made up: memory, setting, a look of `look` characters, the request.
pub(super) fn live_turn(look: usize) -> Vec<Value> {
    let mut s = Synth::new();
    s.owner_asks("collect what is needed to make a lab", look);
    s.round(
        "observe",
        json!({"radius": 16}),
        &filler("near", 1, 4400),
        false,
    );
    s.round(
        "observe",
        json!({"radius": 40}),
        &filler("far", 2, 7900),
        false,
    );
    s.messages
}

#[test]
fn a_turn_past_the_limit_is_shortened_in_one_batch_and_only_ends_when_that_isnt_enough() {
    let m = live_turn(7500);
    let limit = 4800;
    let state = Compaction::default();
    // Whole it is more than the limit: the input's look and both observes.
    let whole = compaction::turn_tokens(&m, 0, 0, &latest());
    assert!(whole > limit, "{whole}");
    let (used, batch) = compaction::in_turn(&m, state, 0, limit, &latest());
    assert_eq!(used, whole);
    let b = batch.expect("one batch");
    // What is counted is what is sent: only the newest look stays (the later observe), the older look and observe are a line each.
    assert!(b.after <= limit && b.after < b.before, "{b:?}");
    assert_eq!(
        b.state,
        Compaction {
            cut: 0,
            slim: m.len()
        }
    );
    let sent = compaction::window(&m, b.state, &latest());
    let text = rendered(&sent);
    assert!(text.contains("part-2-0") && !text.contains("part-1-0"));
    assert!(
        text.contains("(an older look, left out")
            && text.contains("(an older observe result, left out")
    );
    // Every call keeps its result, and the saved messages are as they were.
    assert!(accepts(Format::Plain, Some(Format::Plain), &sent));
    assert_eq!(m, live_turn(7500));
    // Counting again with that state: it fits, so nothing more is done (one batch, not one at each call).
    let (again, none) = compaction::in_turn(&m, b.state, 0, limit, &latest());
    assert_eq!((again, none), (b.after, None));
    // A turn that is still too big after it is told so: the caller ends it as before.
    let mut huge = Synth::new();
    huge.owner_asks("collect what is needed to make a lab", 7500);
    huge.round(
        "observe",
        json!({"radius": 16}),
        &filler("far", 2, 30_000),
        false,
    );
    let (_, batch) = compaction::in_turn(&huge.messages, state, 0, limit, &latest());
    assert!(batch.is_none_or(|b| b.after > limit));
    // The error of a failed call is never what makes room.
    let mut failed = live_turn(7500);
    failed[2] = tool_result("toolu_1", &filler("near", 1, 4400), true);
    let (_, b) = compaction::in_turn(&failed, state, 0, limit, &latest());
    assert!(
        rendered(&compaction::window(
            &failed,
            b.map_or(state, |b| b.state),
            &latest()
        ))
        .contains("part-1-0")
    );
}

/// A turn of the agent whose input holds a look of `look` characters (as the runner puts one) and whose model looks twice more,
/// the tool answering with `a` and `b` characters; the sizes are given in tokens of the room the agent has.
pub(super) async fn looking_turn(
    look_t: f64,
    a_t: f64,
    b_t: f64,
) -> (Harness, Agent, std::rc::Rc<FakeApi>, TestHooks, i64) {
    let h = Harness::new(&Synth::new());
    let agent_for_room = h.agent(local_cfg(24_576));
    let limit = agent_for_room.local_room().max(MIN_ROOM) * 8 / 10;
    let chars = |t: f64| (t * limit as f64 * 3.0) as usize;
    let api = FakeApi::new(vec![
        reply(
            "tool_use",
            vec![call("a", "observe", json!({"radius": 16}))],
        ),
        reply(
            "tool_use",
            vec![call("b", "observe", json!({"radius": 20}))],
        ),
        reply("end_turn", vec![text("This is what I can see around me.")]),
    ]);
    let agent = Agent::new(
        api.clone(),
        local_cfg(24_576),
        h.dir.path(),
        "s",
        catalog(),
        None,
        None,
    )
    .unwrap();
    let sizes = std::cell::RefCell::new(vec![chars(b_t), chars(a_t)]);
    let hooks = TestHooks::with(move |_, _| {
        let n = sizes.borrow_mut().pop().unwrap_or(10);
        Ok(ToolResult::Ok(json!({"seen": filler("look", n, n)})))
    });
    let input = format!(
        "[Memory] (saved in the game)\nrole: notes\n\n[What you see now]\n{}\n\n[Current request: act on this]\n[Your owner says] what do you see around you?",
        filler("look", 0, chars(look_t))
    );
    let _ = agent
        .run(&input, &hooks, &Signal::new(), TurnRecord::default())
        .await;
    (h, agent, api, hooks, limit)
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_shortens_the_looks_a_newer_one_replaced_instead_of_ending_the_turn() {
    // The input's look 0.3 of the limit, the two looks the model asks for 0.2 and 0.35 of it (JSON-escaped they are a third
    // larger): more than the limit whole, less once the superseded two are a line each.
    let (h, _agent, api, hooks, _) = looking_turn(0.3, 0.2, 0.35).await;
    assert_eq!(api.request_count(), 3, "the turn went on to its answer");
    assert!(
        hooks.said_texts().iter().all(|t| !t.contains("filled up")),
        "{:?}",
        hooks.said_texts()
    );
    let logs = hooks.logs.borrow().clone();
    assert_eq!(
        logs.iter()
            .filter(|l| l.contains("shortened inside the turn"))
            .count(),
        1,
        "{logs:?}"
    );
    // The third request has the newest look whole and the older two as a line; the saved conversation lost nothing.
    let sent = rendered(&[api.request(2)["messages"].clone()]);
    assert!(
        sent.contains("an older look, left out")
            && sent.contains("an older observe result, left out")
    );
    let saved = h.file();
    let kept = rendered(&[saved["messages"].clone()]);
    assert!(!kept.contains("left out"));
    assert_eq!(saved["messages"].as_array().unwrap().len(), 6);
}

#[tokio::test(flavor = "current_thread")]
async fn the_agent_ends_a_turn_that_doesnt_fit_even_shortened_and_says_what_helps_when_the_room_is_small()
 {
    // Every look is more than the limit by itself: nothing a batch does is enough.
    let (_h, agent, api, hooks, _) = looking_turn(0.5, 1.2, 1.2).await;
    assert!(api.request_count() <= 3);
    let said = hooks.said_texts().join(" ");
    assert!(
        said.to_lowercase()
            .contains("context filled up before i finished"),
        "{said}"
    );
    // The numbers are in the sentence exactly when the room is small yet over the floor (below it the sentence is the older one).
    let small = agent.small_room().is_some() && agent.local_room() >= MIN_ROOM;
    assert_eq!(
        said.contains("tokens are left for my conversation"),
        small,
        "{said}"
    );
}

#[test]
fn a_small_room_is_told_with_its_numbers_and_what_helps() {
    // (The words and numbers are room.rs's own tests; here the agent's part.)
    let s = Synth::new();
    let h = Harness::new(&s);
    // A 4,096-token context leaves almost nothing: it is small by any measure.
    let tiny = h.agent(local_cfg(4096));
    let (room, context) = tiny.small_room().expect("small");
    assert_eq!(context, 4096);
    let hint = engineer_core::room::hint(room, context);
    assert!(
        hint.contains("of 4,096 tokens are left for my conversation")
            && hint.contains("raising the context length"),
        "{hint}"
    );
    assert!(room < 8000);
    // A large one isn't.
    let big = h.agent(local_cfg(262_144));
    assert!(big.small_room().is_none());
    // Not a local model: nothing to say.
    assert!(h.agent(claude_cfg()).small_room().is_none());
}
