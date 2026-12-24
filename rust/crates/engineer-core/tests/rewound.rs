//! An older save of the game loaded under a running conversation (src/rewound.rs): the save says which turn it is at (the stamp
//! the mod held), the line of turns that happened is what that stamp leads to, every other turn is left out of what any model is
//! sent or any summary is made of, and the file never loses a message.
mod common;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::config::LocalModel;
use engineer_core::handoff::HandoffEntry;
use serde_json::{Value, json};

fn claude() -> AgentConfig {
    AgentConfig {
        model: "opus".into(),
        manner: engineer_core::config::Manner::new("medium", None),
        ..Default::default()
    }
}

fn local(context: i64) -> AgentConfig {
    AgentConfig {
        provider: Some("local".into()),
        local: Some(LocalModel {
            url: Some("http://127.0.0.1:9999".into()),
            model: Some("qwen".into()),
            context: Some(context),
            think: Some(false),
            ..Default::default()
        }),
        ..claude()
    }
}

/// The stamp of turn `n` of a conversation (1-based): they are 100 + n, each the child of the one before.
fn stamp(n: i64) -> i64 {
    100 + n
}

/// Four messages of turn `n`: the owner's request, the engineer's reasoning and a call, its result, its words.
fn turn(n: i64) -> Vec<Value> {
    vec![
        json!({"role": "user", "content": [{"type": "text", "text": format!("[Your owner says] ASK-{n}")}]}),
        json!({"role": "assistant", "content": [
            {"type": "thinking", "thinking": format!("THINK-{n}"), "signature": format!("sig-{n}")},
            {"type": "tool_use", "id": format!("toolu_{n}"), "name": "observe", "input": {"radius": 16}}]}),
        json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": format!("toolu_{n}"), "content": format!("RESULT-{n}")}]}),
        json!({"role": "assistant", "content": [{"type": "text", "text": format!("REPLY-{n}")}]}),
    ]
}

struct Held {
    dir: TempDir,
}

impl Held {
    /// A conversation of `n` turns on one line, as the app saves it (the format of `format`).
    fn new(n: i64, format: &str) -> Held {
        let h = Held {
            dir: TempDir::new("rewound"),
        };
        h.write("s", &(1..=n).collect::<Vec<_>>(), n, format);
        h
    }

    /// A file of the turns `lines` (each the child of the one before in the list) with the line ending at turn `head`.
    fn write(&self, key: &str, turns: &[i64], head: i64, format: &str) {
        let mut messages = vec![];
        let mut records = vec![];
        let mut spoken = vec![];
        for (i, n) in turns.iter().enumerate() {
            records.push(json!([
                messages.len(),
                stamp(*n),
                (i > 0).then(|| stamp(turns[i - 1]))
            ]));
            spoken
                .push(json!({"at": messages.len(), "text": format!("[Your owner says] ASK-{n}")}));
            messages.extend(turn(*n));
        }
        let saved = json!({
            "format": format,
            "fingerprint": prompt_fingerprint(None, &catalog(), ""),
            "messages": messages,
            "spoken": spoken,
            "turns": records,
            "line": stamp(head),
        });
        std::fs::write(self.dir.join(&format!("{key}.json")), saved.to_string()).unwrap();
    }

    fn agent(&self, key: &str, cfg: AgentConfig) -> Agent {
        Agent::new(
            FakeApi::new(vec![]),
            cfg,
            self.dir.path(),
            key,
            catalog(),
            None,
            None,
        )
        .unwrap()
    }

    fn file(&self, key: &str) -> Value {
        serde_json::from_str(
            &std::fs::read_to_string(self.dir.join(&format!("{key}.json"))).unwrap(),
        )
        .unwrap()
    }
}

fn sent(agent: &Agent) -> String {
    agent.request()["messages"].to_string()
}

fn has(text: &str, ns: &[i64], what: &str) -> bool {
    ns.iter().all(|n| text.contains(&format!("{what}-{n}")))
}

fn none(text: &str, ns: &[i64], what: &str) -> bool {
    ns.iter().all(|n| !text.contains(&format!("{what}-{n}")))
}

#[test]
fn the_same_save_a_pause_and_an_app_restart_leave_every_turn_in() {
    let h = Held::new(3, "plain");
    let a = h.agent("s", local(65536));
    assert_eq!(a.turn_stamp(), Some(stamp(3)));
    // The save holds what was sent, poll after poll (a pause changes nothing).
    for _ in 0..3 {
        assert_eq!(a.turn_answered(Some(stamp(3)), Some(stamp(3))), None);
    }
    assert!(has(&sent(&a), &[1, 2, 3], "ASK"));
    // An app that starts again: the first answer is the line's end, or the turn before it when the app stopped between beginning a
    // turn and its first poll; neither is an older save.
    let again = h.agent("s", local(65536));
    assert_eq!(again.turn_answered(Some(stamp(3)), Some(stamp(3))), None);
    // (Turn 3 begun, its input the last message, and nothing sent yet.)
    let mut saved = h.file("s");
    saved["messages"].as_array_mut().unwrap().truncate(9);
    std::fs::write(h.dir.join("cut.json"), saved.to_string()).unwrap();
    let crashed = h.agent("cut", local(65536));
    assert_eq!(crashed.turn_answered(Some(stamp(3)), Some(stamp(2))), None);
    assert!(has(&sent(&crashed), &[1, 2, 3], "ASK"));
    // A mod that answers no stamp (an older one, an engineer it has none for) finds nothing out.
    assert_eq!(crashed.turn_answered(Some(stamp(3)), None), None);
}

#[test]
fn an_older_save_is_found_at_the_poll_without_a_turn_and_its_later_turns_are_left_out_of_every_request()
 {
    for (cfg, name) in [(local(65536), "local"), (claude(), "claude")] {
        let format = if name == "claude" { "claude" } else { "plain" };
        let h = Held::new(3, format);
        // Nothing has begun since: the save holds turn 1, minutes after it was loaded.
        let again = h.agent("s", cfg);
        let line = again
            .turn_answered(Some(stamp(3)), Some(stamp(1)))
            .expect("found out");
        assert!(line.contains("older save was loaded"), "{line}");
        let text = sent(&again);
        assert!(
            has(&text, &[1], "ASK") && has(&text, &[1], "RESULT"),
            "{name}"
        );
        assert!(
            none(&text, &[2, 3], "ASK")
                && none(&text, &[2, 3], "RESULT")
                && none(&text, &[2, 3], "REPLY"),
            "{name}: {text}"
        );
        // No reasoning of what didn't happen, and what is left is as valid as before.
        assert!(
            none(&text, &[2, 3], "THINK") && text.contains("didn't happen"),
            "{name}"
        );
        // The file keeps everything and the line.
        let saved = h.file("s");
        assert_eq!(saved["messages"].as_array().unwrap().len(), 12);
        assert_eq!(saved["line"], json!(stamp(1)));
        // The next input says so once; the one after doesn't.
        let first = again
            .begin("[Your owner says] go on", TurnRecord::default())
            .unwrap();
        assert!(
            first.appended().starts_with("[Older save]") && first.appended().ends_with("go on")
        );
        let second = again
            .begin("[Your owner says] more", TurnRecord::default())
            .unwrap();
        assert_eq!(second.appended(), "[Your owner says] more");
    }
}

#[test]
fn claude_is_sent_the_line_as_valid_history_with_no_reasoning_or_empty_message_of_the_turns_left_out()
 {
    let h = Held::new(3, "claude");
    // A turn that is only reasoning and a compaction block, inside the stretch that is left out.
    let mut saved = h.file("s");
    saved["messages"][5] = json!({"role": "assistant", "content": [
        {"type": "thinking", "thinking": "THINK-ONLY", "signature": "sig"},
        {"type": "tool_use", "id": "toolu_2", "name": "observe", "input": {"radius": 16}}]});
    saved["messages"][7] = json!({"role": "assistant", "content": [
        {"type": "compaction", "content": "COMPACTED"}]});
    std::fs::write(h.dir.join("s.json"), saved.to_string()).unwrap();
    let a = h.agent("s", claude());
    a.turn_answered(Some(stamp(3)), Some(stamp(1)))
        .expect("found out");
    let request = a.request();
    let messages = request["messages"].as_array().unwrap();
    let text = request["messages"].to_string();
    assert!(!text.contains("THINK-ONLY") && !text.contains("COMPACTED") && !text.contains("sig-2"));
    assert!(
        messages
            .iter()
            .all(|m| m["content"].as_array().is_some_and(|c| !c.is_empty()))
    );
    assert!(accepts(Format::Claude, Some(Format::Claude), messages));
    // What happened keeps its signed reasoning.
    assert!(text.contains("THINK-1") && text.contains("sig-1"));
}

#[test]
fn going_back_to_the_newer_save_brings_its_turns_back_and_the_turns_of_the_other_line_leave() {
    let h = Held::new(3, "plain");
    let a = h.agent("s", local(65536));
    a.turn_answered(Some(stamp(3)), Some(stamp(1)))
        .expect("older");
    // The next polls: the save still held what the app wrote before it found out; then the line's end it now sends.
    assert_eq!(a.turn_answered(Some(stamp(1)), Some(stamp(3))), None);
    // A turn on the new line (its parent is turn 1).
    a.begin("[Your owner says] ASK-NEW", TurnRecord::default())
        .unwrap();
    assert!(has(&sent(&a), &[1], "ASK") && none(&sent(&a), &[2, 3], "ASK"));
    let fork = a.turn_stamp().unwrap();
    assert_eq!(a.turn_answered(Some(fork), Some(stamp(1))), None);
    // The newer save again: it holds turn 3 (the app's poll overwrote it with the fork's stamp; the next one puts it back).
    a.turn_answered(Some(fork), Some(stamp(3))).expect("newer");
    let text = sent(&a);
    assert!(has(&text, &[1, 2, 3], "ASK") && has(&text, &[2, 3], "RESULT"));
    assert!(
        !text.contains("ASK-NEW"),
        "the other line's turn is left out now"
    );
    // And back once more.
    assert_eq!(a.turn_answered(Some(stamp(3)), Some(fork)), None);
    // ...and the save with the other line's turn loaded once more: it holds the fork's stamp.
    a.turn_answered(Some(stamp(3)), Some(fork))
        .expect("the other line again");
    let again = sent(&a);
    assert!(again.contains("ASK-NEW") && !again.contains("REPLY-3"));
}

#[test]
fn a_turn_cut_in_half_by_the_save_stays_and_a_restart_keeps_the_line_and_the_notice_for_the_next_input()
 {
    let h = Held::new(3, "plain");
    let a = h.agent("s", local(65536));
    // The save was made in the middle of turn 2: it holds turn 2's stamp, and turn 2 stays whole.
    a.turn_answered(Some(stamp(3)), Some(stamp(2)))
        .expect("older");
    assert!(has(&sent(&a), &[1, 2], "RESULT") && none(&sent(&a), &[3], "ASK"));
    // The app stops before the next input: the line and the notice are in the file.
    let again = h.agent("s", local(65536));
    assert_eq!(again.turn_stamp(), Some(stamp(2)));
    assert_eq!(again.turn_answered(Some(stamp(2)), Some(stamp(2))), None);
    assert!(none(&sent(&again), &[3], "ASK"));
    let start = again
        .begin("[Your owner says] go on", TurnRecord::default())
        .unwrap();
    assert!(start.appended().starts_with("[Older save]"));
    // The cut-turn marker of the runner compares with the stored text: after a restart `unanswered` gives exactly it.
    assert_eq!(again.unanswered().as_deref(), Some(start.appended()));
}

#[test]
fn another_engineer_or_a_cleared_chat_has_no_such_turn_to_go_back_to() {
    let h = Held::new(3, "plain");
    h.write("other", &[1, 2], 2, "plain");
    let a = h.agent("s", local(65536));
    let b = h.agent("other", local(65536));
    // The stamps are each engineer's own (the mod keeps one per engineer): one that names no turn here changes nothing.
    assert_eq!(a.turn_answered(Some(stamp(3)), Some(999)), None);
    assert_eq!(b.turn_answered(Some(stamp(2)), Some(stamp(2))), None);
    assert!(has(&sent(&a), &[1, 2, 3], "ASK") && has(&sent(&b), &[1, 2], "ASK"));
    // A clear starts the records again: what the mod still holds names nothing, the first stamp is the clock's.
    a.reset().unwrap();
    assert_eq!(a.turn_stamp(), None);
    assert_eq!(a.turn_answered(None, Some(stamp(1))), None);
    let first = a
        .begin("[Your owner says] hello", TurnRecord::default())
        .unwrap();
    assert_eq!(first.appended(), "[Your owner says] hello");
    assert!(
        a.turn_stamp().unwrap() > 1_000_000_000,
        "{:?}",
        a.turn_stamp()
    );
    assert_eq!(a.turn_answered(a.turn_stamp(), Some(stamp(1))), None);
    assert!(h.file("s").get("older").is_none());
}

#[test]
fn what_is_handed_over_on_a_switch_is_what_happened_and_only_that() {
    let h = Held::new(3, "plain");
    // Plain history with thinking can't go to Claude: the conversation is handed over as a summary.
    let mut saved = h.file("s");
    saved["messages"][1]["content"][0] = json!({"type": "thinking", "thinking": "hmm"});
    std::fs::write(h.dir.join("s.json"), saved.to_string()).unwrap();
    let a = h.agent("s", local(65536));
    a.turn_answered(Some(stamp(3)), Some(stamp(1)))
        .expect("older");
    a.switch_backend(FakeApi::new(vec![]), claude(), None)
        .unwrap();
    let handed: Vec<HandoffEntry> = h.file("s")["handoff"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| HandoffEntry {
            kind: e["kind"].as_str().unwrap().into(),
            text: e["text"].as_str().unwrap().into(),
        })
        .collect();
    let all: String = handed
        .iter()
        .map(|e| e.text.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all.contains("ASK-1") && !all.contains("ASK-2") && !all.contains("ASK-3"),
        "{all}"
    );
    // The new model's conversation is empty and starts again.
    assert_eq!(h.file("s")["messages"], json!([]));
    assert_eq!(a.turn_stamp(), None);
}

#[test]
fn a_save_from_before_the_first_turn_leaves_every_turn_out_until_a_newer_one_is_loaded() {
    let h = Held::new(3, "plain");
    let a = h.agent("s", local(65536));
    assert_eq!(a.turn_answered(Some(stamp(3)), Some(stamp(3))), None);
    // A save that holds no turn at all (the mod answers 0): none of them happened.
    a.turn_answered(Some(stamp(3)), Some(0)).expect("older");
    assert!(none(&sent(&a), &[1, 2, 3], "ASK") && none(&sent(&a), &[1, 2, 3], "RESULT"));
    // The save is told so, or it would go on holding the stamp the last poll wrote into it.
    assert_eq!(a.turn_stamp(), Some(0));
    assert_eq!(a.turn_answered(Some(0), Some(stamp(3))), None);
    assert_eq!(a.turn_answered(Some(0), Some(0)), None);
    // A restart of the app keeps it.
    let again = h.agent("s", local(65536));
    assert_eq!(again.turn_answered(again.turn_stamp(), Some(0)), None);
    assert!(none(&sent(&again), &[1, 2, 3], "ASK"));
    let start = again
        .begin("[Your owner says] ASK-NEW", TurnRecord::default())
        .unwrap();
    assert!(start.appended().starts_with("[Older save]"));
    assert_eq!(again.turn_answered(again.turn_stamp(), Some(0)), None);
    // The newer save again.
    again
        .turn_answered(again.turn_stamp(), Some(stamp(3)))
        .expect("newer");
    assert!(has(&sent(&again), &[1, 2, 3], "ASK") && !sent(&again).contains("ASK-NEW"));
}

#[test]
fn the_first_turn_of_a_new_conversation_is_no_older_save_however_fast_the_reply() {
    let h = Held {
        dir: TempDir::new("rewound-first"),
    };
    let a = h.agent("new", local(65536));
    assert_eq!(a.turn_answered(a.turn_stamp(), Some(0)), None);
    a.begin("[Your owner says] ASK-1", TurnRecord::default())
        .unwrap();
    // (The reply came before the next poll: the input is not the last message any more.)
    a.begin("[Your owner says] ASK-2", TurnRecord::default())
        .unwrap();
    assert_eq!(a.turn_answered(a.turn_stamp(), Some(0)), None);
    assert!(has(&sent(&a), &[1, 2], "ASK"));
}

#[test]
fn a_poll_the_mod_answered_without_a_stamp_leaves_what_the_save_holds_as_it_was() {
    let h = Held::new(3, "plain");
    let a = h.agent("s", local(65536));
    assert_eq!(a.turn_answered(Some(stamp(3)), Some(stamp(3))), None);
    // A turn begins while the engineer is dead: the mod stores no stamp and answers none; the save still holds turn 3's.
    a.begin("[Your owner says] hurry", TurnRecord::default())
        .unwrap();
    let new = a.turn_stamp().unwrap();
    assert_eq!(a.turn_answered(Some(new), None), None);
    // Back in the world the mod answers what it held: not an older save, the running turn stays.
    assert_eq!(a.turn_answered(Some(new), Some(stamp(3))), None);
    assert!(sent(&a).contains("hurry") && !sent(&a).contains("didn't happen"));
}

#[test]
fn a_save_from_before_a_clear_is_an_older_save_whatever_stamp_it_holds() {
    let h = Held::new(3, "plain");
    let a = h.agent("s", local(65536));
    assert_eq!(a.turn_answered(Some(stamp(3)), Some(stamp(3))), None);
    a.reset().unwrap();
    // The mod still holds the last stamp sent; the new conversation's stamps are above it and above the clock's seconds.
    a.begin("[Your owner says] hello", TurnRecord::default())
        .unwrap();
    let first = a.turn_stamp().unwrap();
    a.begin("[Your owner says] again", TurnRecord::default())
        .unwrap();
    assert_eq!(a.turn_stamp(), Some(first + 1));
    assert_eq!(a.turn_answered(a.turn_stamp(), Some(stamp(3))), None);
    // A save from before the clear holds a stamp of the old conversation: older than every turn here, so none of them happened.
    let line = a.turn_answered(a.turn_stamp(), Some(stamp(2)));
    assert!(line.unwrap().contains("older save"));
    assert!(!sent(&a).contains("hello") && !sent(&a).contains("again"));
    assert!(
        a.begin("[Your owner says] fresh", TurnRecord::default())
            .unwrap()
            .appended()
            .starts_with("[Older save]")
    );
}

#[test]
fn loading_an_older_save_and_the_newer_one_again_with_no_turn_between_says_nothing_to_the_model() {
    let h = Held::new(3, "plain");
    let a = h.agent("s", local(65536));
    a.turn_answered(Some(stamp(3)), Some(stamp(1)))
        .expect("older");
    // (The poll after it: the save held what the app had sent.)
    assert_eq!(a.turn_answered(Some(stamp(1)), Some(stamp(3))), None);
    assert_eq!(a.turn_answered(Some(stamp(1)), Some(stamp(1))), None);
    // The newer save is loaded again, before any turn.
    assert!(a.turn_answered(Some(stamp(1)), Some(stamp(3))).is_some());
    let start = a
        .begin("[Your owner says] go on", TurnRecord::default())
        .unwrap();
    assert_eq!(start.appended(), "[Your owner says] go on");
    assert!(has(&sent(&a), &[1, 2, 3], "ASK"));
}

#[test]
fn over_the_records_kept_the_record_of_a_turn_that_didnt_happen_is_never_the_one_dropped() {
    use engineer_core::rewound::Rewound;
    let mut r = Rewound::default();
    for at in 0..3 {
        r.begin(at, 1000);
    }
    let held = r.stamp().unwrap() - 2;
    // The save holds the first turn: the next two never happened.
    r.answered(r.stamp(), Some(held), 3).expect("older");
    for at in 3..4200 {
        r.begin(at, 1000);
    }
    let messages: Vec<Value> = (0..4200)
        .map(|i| json!({"role": "user", "content": [{"type": "text", "text": format!("M{i}")}]}))
        .collect();
    let (seen, _, _) = r.view(&messages, &[], &[]);
    let said = |i: usize| seen[i].to_string();
    assert!(said(0).contains("M0") || said(0).contains("didn't happen"));
    assert!(said(1).contains("didn't happen") && said(2).contains("didn't happen"));
    assert!(said(4199).contains("M4199") && said(3).contains("M3"));
}

#[test]
fn the_app_stopping_right_after_the_first_turn_of_a_cleared_chat_begins_leaves_it_in() {
    let h = Held::new(1, "plain");
    let mut saved = h.file("s");
    saved["messages"].as_array_mut().unwrap().truncate(1);
    std::fs::write(h.dir.join("s.json"), saved.to_string()).unwrap();
    for held in [0, 42] {
        let a = h.agent("s", local(65536));
        assert_eq!(a.turn_answered(a.turn_stamp(), Some(held)), None, "{held}");
        assert!(has(&sent(&a), &[1], "ASK"));
    }
}
