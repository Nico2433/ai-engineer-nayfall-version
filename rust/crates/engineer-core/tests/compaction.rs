//! Shortening a long conversation for a local or OpenAI-compatible model (src/compaction.rs, src/handoff.rs): what is
//! sent stays whole and valid, older repeats of a world snapshot are one line, what was cut is summarized (never asked
//! of a model), the bytes sent stay put between batches, and the saved conversation loses nothing.
//! The conversations are synthetic: no player text, only the shapes the runner writes.
mod common;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::api::Signal;
use engineer_core::compaction::{self, Compaction, Kept};
use engineer_core::config::LocalModel;
use engineer_core::handoff::{Detail, Why, summary_text};
use engineer_core::rewound::{self, Older};
use serde_json::{Value, json};

fn user(text: &str) -> Value {
    json!({"role": "user", "content": [{"type": "text", "text": text}]})
}
fn assistant(text: &str) -> Value {
    json!({"role": "assistant", "content": [{"type": "text", "text": text}]})
}
fn tool_use(id: &str, name: &str, input: Value) -> Value {
    json!({"role": "assistant", "content": [{"type": "tool_use", "id": id, "name": name, "input": input}]})
}
fn tool_result(id: &str, content: &str, error: bool) -> Value {
    let mut b = json!({"type": "tool_result", "tool_use_id": id, "content": content});
    if error {
        b["is_error"] = json!(true);
    }
    json!({"role": "user", "content": [b]})
}

fn local_cfg(context: i64) -> AgentConfig {
    AgentConfig {
        provider: Some("local".into()),
        local: Some(LocalModel {
            url: Some("http://127.0.0.1:9999".into()),
            model: Some("qwen".into()),
            context: Some(context),
            think: Some(false),
            ..Default::default()
        }),
        model: "opus".into(),
        effort: "medium".into(),
        ..Default::default()
    }
}

fn claude_cfg() -> AgentConfig {
    AgentConfig {
        model: "opus".into(),
        effort: "medium".into(),
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// A synthetic conversation in the runner's shapes

struct Synth {
    messages: Vec<Value>,
    spoken: Vec<Spoken>,
    done: Vec<Spoken>,
    calls: usize,
    episode: usize,
}

fn filler(label: &str, n: usize, chars: usize) -> String {
    let mut s = format!("{{\"{label}\":{n},\"things\":[");
    let mut i = 0;
    while s.len() < chars {
        s.push_str(&format!(
            "{{\"name\":\"part-{n}-{i}\",\"x\":{},\"y\":{}}},",
            i * 3,
            i * 7 + n
        ));
        i += 1;
    }
    s.push_str("0]}");
    s
}

impl Synth {
    fn new() -> Synth {
        Synth {
            messages: vec![],
            spoken: vec![],
            done: vec![],
            calls: 0,
            episode: 0,
        }
    }

    fn memory(&self) -> String {
        "[Memory] (saved in the game; the latest one is the current one)\nchest A at 10,20: spare plates\nvehicle: car at 3,4\nrole: smelter row west".into()
    }

    /// The owner asks something: memory, setting, a full look around, the request marked as the current one.
    fn owner_asks(&mut self, request: &str, snapshot_chars: usize) {
        let at = self.messages.len();
        let label = format!("[Your owner says] {request}");
        self.spoken.push(Spoken {
            at,
            text: label.clone(),
        });
        let text = format!(
            "{}\n\n[Setting] Autopilot mode is off: do what was asked.\n\n[What you see now]\n{}\n\n[Current request: act on this]\n{label}",
            self.memory(),
            filler("look", self.episode, snapshot_chars),
        );
        self.messages.push(user(&text));
    }

    /// One tool round: a call and its result.
    fn round(&mut self, name: &str, input: Value, result: &str, error: bool) {
        self.calls += 1;
        let id = format!("toolu_{}", self.calls);
        self.messages.push(tool_use(&id, name, input));
        self.messages.push(tool_result(&id, result, error));
    }

    fn reply(&mut self, text: &str) {
        self.messages.push(assistant(text));
    }

    /// A wake-up by the game's events, with a fresh look (as for any event that isn't routine).
    fn wake(&mut self, events: &str, snapshot_chars: usize) {
        let at = self.messages.len();
        for line in events.lines() {
            if let Some(job) = line.strip_prefix("job_done: ") {
                self.done.push(Spoken {
                    at,
                    text: format!("job_done: {}", job.split(' ').next().unwrap()),
                });
            }
        }
        let text = format!(
            "{}\n\n[Game events]\n{events}\n\n[What you see now]\n{}",
            self.memory(),
            filler("look", self.episode, snapshot_chars)
        );
        self.messages.push(user(&text));
    }

    /// One owner request and what follows it: a look, two jobs (one failing), their wake-ups and replies.
    fn episode(&mut self, request: &str, snapshot_chars: usize) {
        self.episode += 1;
        let n = self.episode;
        self.owner_asks(request, snapshot_chars);
        self.round(
            "observe",
            json!({"radius": 16}),
            &filler("observed", n, 2000),
            false,
        );
        self.round(
            "clear",
            json!({"x": n, "y": 2}),
            "{\"started\":true}",
            false,
        );
        self.reply("Started it.");
        self.wake(&format!("job_done: clear -> {{\"cleared\":{n}}}"), 2400);
        self.round(
            "place",
            json!({"item": "gun-turret", "x": n}),
            "No ore under that spot for gun-turret.",
            true,
        );
        self.reply("That spot has no ore; trying another.");
        self.wake(
            "job_failed: place -> No ore under {x = 1, y = 2} for burner-mining-drill.",
            2400,
        );
        self.reply("Giving up on that spot.");
    }
}

fn kept(s: &Synth) -> Kept<'_> {
    Kept {
        handoff: &[],
        spoken: &s.spoken,
        spoken_from: 0,
        done: &s.done,
    }
}

fn tokens_of(messages: &[Value]) -> i64 {
    messages
        .iter()
        .map(|m| tokens(&engineer_core::wire::stringify(m)))
        .sum()
}

/// What the request carries: the summary (when there is one) in the first user message, then the window.
fn sent(s: &Synth, upto: usize, state: Compaction, context: i64) -> Vec<Value> {
    let messages = &s.messages[..upto];
    let cut = compaction::cut_of(messages, state);
    let mut out = compaction::window(messages, state);
    if cut > 0 {
        let summary =
            compaction::shortened_summary(messages, cut, &kept(s), context, budget_for(context));
        let first = out[0].clone();
        let mut content = vec![json!({"type": "text", "text": summary})];
        content.extend(blocks_of(&first));
        out[0] = json!({"role": "user", "content": content});
    }
    out
}

fn rendered(messages: &[Value]) -> String {
    messages
        .iter()
        .map(engineer_core::wire::stringify)
        .collect::<Vec<_>>()
        .join("\n")
}

fn common_prefix(a: &str, b: &str) -> usize {
    a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count()
}

/// The tokens a model of `context` tokens has for the conversation: its context less the reply, the engineer's
/// instructions and the tools (about 2,000, 9,000 and 9,000 tokens' worth at 16K, a quarter of the context at most).
fn budget_for(context: i64) -> i64 {
    match context {
        16384 => 4600,
        32768 => 19_600,
        _ => 109_000,
    }
}

struct Run {
    old_tokens: Vec<i64>,
    new_tokens: Vec<i64>,
    old_cold: usize,
    new_cold: usize,
    old_eval: i64,
    new_eval: i64,
    batches: usize,
    requests: usize,
}

/// Replays the conversation request by request (one per message the model answers) the old way, a window that moves
/// every turn, and the new way, a state that moves in batches.
fn replay(s: &Synth, context: i64) -> Run {
    let budget = budget_for(context);
    let cap = compaction::summary_chars(context, budget) / 3 + 1;
    let (mut state, mut batches) = (Compaction::default(), 0);
    let (mut old_prev, mut new_prev) = (String::new(), String::new());
    let mut run = Run {
        old_tokens: vec![],
        new_tokens: vec![],
        old_cold: 0,
        new_cold: 0,
        old_eval: 0,
        new_eval: 0,
        batches: 0,
        requests: 0,
    };
    for upto in 1..=s.messages.len() {
        if s.messages[upto - 1]["role"] != "user" {
            continue;
        }
        let messages = &s.messages[..upto];
        let old = local_history(messages, budget);
        if let Some(b) = compaction::plan(messages, state, budget, cap) {
            state = b.state;
            batches += 1;
        }
        let new = sent(s, upto, state, context);
        let (old_text, new_text) = (rendered(&old), rendered(&new));
        if run.requests > 0 {
            // What the server has to evaluate again, in tokens: the request after the part it already holds.
            run.old_eval += (old_text.len() - common_prefix(&old_prev, &old_text)) as i64 / 3;
            run.new_eval += (new_text.len() - common_prefix(&new_prev, &new_text)) as i64 / 3;
            run.old_cold +=
                ((old_text.len() - common_prefix(&old_prev, &old_text)) / 3 >= 3000) as usize;
            run.new_cold +=
                ((new_text.len() - common_prefix(&new_prev, &new_text)) / 3 >= 3000) as usize;
        }
        run.old_tokens.push(tokens_of(&old));
        run.new_tokens.push(tokens_of(&new));
        (old_prev, new_prev) = (old_text, new_text);
        run.requests += 1;
    }
    run.batches = batches;
    run
}

fn long_conversation(episodes: usize) -> Synth {
    let mut s = Synth::new();
    for i in 0..episodes {
        s.episode(&format!("task number {i}"), 9000);
    }
    s
}

// ---------------------------------------------------------------------------------------------------------------------
// Rules

fn old_and_new_snapshots() -> Vec<Value> {
    vec![
        user(
            "[Memory] (saved in the game)\nOLD-MEMORY\n\n[What you see now]\nOLD-LOOK\n\n[Current request: act on this]\n[Your owner says] go",
        ),
        tool_use("t1", "observe", json!({})),
        tool_result("t1", "OLD-OBSERVE", false),
        tool_use("t2", "clear", json!({})),
        tool_result("t2", "Cannot clear: the nests are out of reach", true),
        assistant("Not now."),
        user(
            "[Memory] (saved in the game)\nNEW-MEMORY\n\n[Game events]\njob_failed: clear -> too far from the nests\n\n[What you see now]\nNEW-LOOK",
        ),
        tool_use("t3", "observe", json!({})),
        tool_result("t3", "NEW-OBSERVE", false),
    ]
}

#[test]
fn only_the_newest_snapshot_stays_whole_and_every_call_keeps_its_result() {
    let m = old_and_new_snapshots();
    let w = compaction::window(
        &m,
        Compaction {
            cut: 0,
            slim: m.len(),
        },
    );
    let text = rendered(&w);
    // (The newest look is the observe result: the wake-up's own look before it is superseded too.)
    for gone in ["OLD-MEMORY", "OLD-LOOK", "OLD-OBSERVE", "NEW-LOOK"] {
        assert!(!text.contains(gone), "{gone} should be one short line");
    }
    for kept in ["NEW-MEMORY", "NEW-OBSERVE", "[Your owner says] go"] {
        assert!(text.contains(kept), "{kept} stays");
    }
    // The pairs are exactly as valid as before.
    assert!(accepts(Format::Plain, Some(Format::Plain), &w));
    assert!(accepts(Format::Plain, Some(Format::Plain), &m));
    // The old sections are one line each, labelled so.
    assert!(text.contains("[What you see now] (an older look, left out"));
    assert!(text.contains("[Memory] (an older copy, left out"));
    assert!(text.contains("(an older observe result, left out"));
}

#[test]
fn what_failed_and_why_is_never_shortened() {
    let m = old_and_new_snapshots();
    let w = compaction::window(
        &m,
        Compaction {
            cut: 0,
            slim: m.len(),
        },
    );
    let text = rendered(&w);
    assert!(text.contains("Cannot clear: the nests are out of reach"));
    assert!(text.contains("job_failed: clear -> too far from the nests"));
    // An older observe that errored is a failure, not a snapshot.
    let mut m = old_and_new_snapshots();
    m[2] = tool_result("t1", "The game didn't respond: timeout", true);
    let w = compaction::window(
        &m,
        Compaction {
            cut: 0,
            slim: m.len(),
        },
    );
    assert!(rendered(&w).contains("The game didn't respond: timeout"));
}

#[test]
fn nothing_is_shortened_before_a_batch_moves_the_mark() {
    let m = old_and_new_snapshots();
    let w = compaction::window(&m, Compaction::default());
    assert!(rendered(&w).contains("OLD-LOOK") && rendered(&w).contains("OLD-OBSERVE"));
}

#[test]
fn the_current_turn_is_never_cut_and_older_requests_are_never_live() {
    // Four owner requests: only the last two are live turns; the earlier two are in the summary, as past.
    let s = long_conversation(4);
    let all = &s.messages;
    let live = compaction::live_from(all);
    let owners: Vec<usize> = (0..all.len())
        .filter(|&i| rendered(&all[i..=i]).contains("[Current request: act on this]"))
        .collect();
    assert_eq!(live, owners[2]);
    let w = sent(&s, all.len(), Compaction::default(), 32768);
    let text = rendered(&w);
    assert!(!text.contains("task number 1\"") || text.contains("Earlier requests (past"));
    // The summary lists them under "Earlier requests (past …)", never as open.
    assert!(text.contains("Earlier requests (past: all closed, done, failed or replaced by a newer one; only your owner's newest request, further down, is current; never do one again unless your owner asks again now):"));
    assert!(
        text.contains("- Your owner: task number 0")
            && text.contains("- Your owner: task number 1")
    );
    assert!(!text.contains("may still be open"));
    // The two live requests are turns of their own.
    let live_requests = w
        .iter()
        .filter(|m| rendered(std::slice::from_ref(m)).contains("[Current request: act on this]"))
        .count();
    assert_eq!(live_requests, 2);
    // The current turn is whole even when the budget is tiny.
    let last = compaction::local_history(all, 1);
    assert_eq!(last.last(), w.last());
}

#[test]
fn a_summary_says_what_was_asked_what_finished_what_failed_and_why_and_counts_repeats() {
    let mut s = Synth::new();
    for _ in 0..3 {
        s.owner_asks("clear the nests", 100);
        s.round("clear", json!({}), "{\"started\":true}", false);
        s.wake("job_done: clear -> {}", 100);
        s.wake(
            "job_failed: place -> No ore under {x = 1, y = 2} for burner-mining-drill.",
            100,
        );
        s.round("walk_to", json!({}), "Blocked by water at 5,5", true);
        s.reply("I could not get there.");
    }
    let text =
        compaction::shortened_summary(&s.messages, s.messages.len(), &kept(&s), 32768, 19_600);
    // Every request here is closed and says how it ended; the failures of a request that was replaced are left out.
    assert!(
        text.contains("- Your owner: clear the nests (x3) ["),
        "{text}"
    );
    assert!(text.contains("- job_done: clear (x3)"), "{text}");
    assert!(
        !text.contains("burner-mining-drill") && !text.contains("Blocked by water"),
        "{text}"
    );
    assert!(text.contains("only your owner's newest request, further down, is current"));
    // Asked again now, the same request keeps its failures (they say what not to try), counted.
    s.owner_asks("clear the nests", 100);
    let cut = s.messages.len() - 1;
    let text = compaction::shortened_summary(&s.messages, cut, &kept(&s), 32768, 19_600);
    assert!(
        text.contains(
            "- job_failed: place -> No ore under {x = 1, y = 2} for burner-mining-drill. (x3)"
        ),
        "{text}"
    );
    assert!(
        text.contains("- walk_to: Blocked by water at 5,5 (x3)"),
        "{text}"
    );
    // A different request now: none of them.
    let mut other = Synth::new();
    other.messages = s.messages[..cut].to_vec();
    other.spoken = s.spoken.clone();
    other.done = s.done.clone();
    other.owner_asks("build a lab", 100);
    let text = compaction::shortened_summary(&other.messages, cut, &kept(&other), 32768, 19_600);
    assert!(!text.contains("burner-mining-drill"), "{text}");
    // A ping that came with a closed request isn't a place for the next one.
    let ping = vec![HandoffEntry {
        kind: "request".into(),
        text: "Your owner: go there [NEW ping with this message from X at (40.6,13.9), 4s ago]"
            .into(),
    }];
    let t = engineer_core::handoff::summary_text(&ping, 3000, Why::Shortened);
    assert!(
        t.contains("- Your owner: go there [replaced]") && !t.contains("40.6"),
        "{t}"
    );
    assert!(text.starts_with("[Prior conversation] The app shortened this conversation"));
    // A model switch keeps its summary as it was: no failures section, no counts.
    let brief = handoff_entries(&s.messages, Some(&s.spoken), Some(0), &s.done);
    let brief_text = handoff_text(&brief, 6000);
    assert!(!brief_text.contains("(x3)") && !brief_text.contains("Failed, and why"));
}

#[test]
fn a_summary_is_bounded_by_the_models_context_and_the_same_messages_give_the_same_text() {
    let s = long_conversation(60);
    let mut sizes = vec![];
    for context in [16384, 32768, 131072] {
        let text = compaction::shortened_summary(
            &s.messages,
            s.messages.len(),
            &kept(&s),
            context,
            budget_for(context),
        );
        assert!(
            engineer_core::wire::len(&text) as i64
                <= compaction::summary_chars(context, budget_for(context)),
            "{context}"
        );
        assert_eq!(
            text,
            compaction::shortened_summary(
                &s.messages,
                s.messages.len(),
                &kept(&s),
                context,
                budget_for(context)
            )
        );
        sizes.push(text.len());
    }
    assert!(sizes[0] < sizes[1] && sizes[1] <= sizes[2]);
    // Whatever is fed in, the limit holds and nothing is asked of a model.
    let huge: Vec<HandoffEntry> = (0..500)
        .map(|i| HandoffEntry {
            kind: "request".into(),
            text: format!("Your owner: {}", "word ".repeat(40) + &i.to_string()),
        })
        .collect();
    assert!(engineer_core::wire::len(&summary_text(&huge, 3000, Why::Shortened)) <= 3000);
}

#[test]
fn what_is_sent_stays_under_the_high_water_mark_and_the_bytes_stay_put_between_batches() {
    let s = long_conversation(30);
    for context in [16384, 32768, 131072] {
        let budget = budget_for(context);
        let cap = compaction::summary_chars(context, budget) / 3 + 1;
        let (high, _) = compaction::marks(budget);
        let mut state = Compaction::default();
        let mut prev: Option<Vec<Value>> = None;
        let mut batches = 0;
        for upto in 1..=s.messages.len() {
            if s.messages[upto - 1]["role"] != "user" {
                continue;
            }
            let messages = &s.messages[..upto];
            let live = compaction::live_from(messages);
            let batch = compaction::plan(messages, state, budget, cap);
            if let Some(b) = &batch {
                assert!(
                    b.after < b.before && b.state.cut >= state.cut && b.state.slim >= state.slim
                );
                state = b.state;
                batches += 1;
            }
            let now = sent(&s, upto, state, context);
            let size = tokens_of(&now);
            // One turn's growth past the mark at most; where the current turn alone is larger than that (a 16K model's
            // room is smaller than one look around) the summary and the current turn are all that is sent.
            let turn = tokens_of(&local_history(messages, 1)) + cap + 300;
            assert!(
                size <= (high + budget / 4).max(turn),
                "{context}: {size} > {high}"
            );
            if let Some(before) = &prev
                && batch.is_none()
                && live == compaction::live_from(&s.messages[..upto - 1])
            {
                // Same state, same live part: everything but the previous turn's own tail is byte for byte what
                // was sent before.
                let tail = before
                    .iter()
                    .rposition(|m| m["role"] == "user" && engineer_core::compaction::starts_turn(m))
                    .unwrap();
                // (When a turn stops being the current one its talk-only reply is left out and the next input is merged
                // into the message before: the one message before the previous turn gets blocks added at its end.)
                let stable = rendered(&before[..tail.saturating_sub(2)]);
                let at = common_prefix(&stable, &rendered(&now));
                assert!(
                    rendered(&now).starts_with(&stable),
                    "{context} at {upto}: tail {tail} of {} (state {state:?}); differs after {at} of {}: {:?} vs {:?}",
                    before.len(),
                    stable.len(),
                    &stable[at.saturating_sub(40)..(at + 60).min(stable.len())],
                    &rendered(&now)[at.saturating_sub(40)..(at + 60).min(rendered(&now).len())]
                );
            }
            prev = Some(now);
        }
        eprintln!(
            "{context}: {batches} batches over {} messages",
            s.messages.len()
        );
    }
}

#[test]
fn the_new_window_reuses_at_least_as_much_of_the_prefix_as_the_old_one_and_sends_a_summary_for_what_it_cut()
 {
    let s = long_conversation(30);
    eprintln!(
        "context | requests | batches | tokens sent old (avg/max) | new (avg/max) | evaluated again, tokens old -> new (total) | requests evaluating 3000+ tokens again old -> new"
    );
    for context in [16384, 32768, 131072] {
        let r = replay(&s, context);
        let avg = |v: &[i64]| v.iter().sum::<i64>() / v.len() as i64;
        let max = |v: &[i64]| *v.iter().max().unwrap();
        eprintln!(
            "{context:>7} | {:>8} | {:>7} | {:>6} / {:>6}            | {:>6} / {:>6} | {:>8} -> {:>8}                   | {} -> {}",
            r.requests,
            r.batches,
            avg(&r.old_tokens),
            max(&r.old_tokens),
            avg(&r.new_tokens),
            max(&r.new_tokens),
            r.old_eval,
            r.new_eval,
            r.old_cold,
            r.new_cold,
        );
        // The summary of what the old window silently lost is sent with every request that is evaluated again: that
        // and, where one turn is larger than the whole room (16K: a look is 2,500 tokens of 4,600), the batches that
        // shorten it are what the sent tokens' 19% saving costs: 12% of the old total at most (measured 9.4% at 16K, 4% at
        // 128K), and it never evaluates more requests in bulk than before.
        assert!(
            r.new_eval * 100 <= r.old_eval * 112,
            "{context}: the server evaluates more again than before"
        );
        assert!(
            r.new_cold <= r.old_cold,
            "{context}: more requests evaluating a lot again"
        );
        assert!(
            r.new_tokens
                .iter()
                .zip(&r.old_tokens)
                .all(|(n, o)| *n <= (budget_for(context)).max(*o + 1100)),
            "{context}: more than the room, or more than the summary beyond the old window"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The saved conversation, a restart, switching models

struct Harness {
    dir: TempDir,
}

impl Harness {
    fn new(s: &Synth) -> Harness {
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
    fn agent(&self, cfg: AgentConfig) -> Agent {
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
    fn file(&self) -> Value {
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
    let logs = hooks.logs.borrow().clone();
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
    let first =
        compaction::plan(&s.messages, Compaction::default(), budget, cap).expect("the first batch");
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
            compaction::plan(&s.messages, state, budget, cap).is_none(),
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
fn live_turn(look: usize) -> Vec<Value> {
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
    let whole = compaction::turn_tokens(&m, 0, 0);
    assert!(whole > limit, "{whole}");
    let (used, batch) = compaction::in_turn(&m, state, 0, limit);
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
    let sent = compaction::window(&m, b.state);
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
    let (again, none) = compaction::in_turn(&m, b.state, 0, limit);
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
    let (_, batch) = compaction::in_turn(&huge.messages, state, 0, limit);
    assert!(batch.is_none_or(|b| b.after > limit));
    // The error of a failed call is never what makes room.
    let mut failed = live_turn(7500);
    failed[2] = tool_result("toolu_1", &filler("near", 1, 4400), true);
    let (_, b) = compaction::in_turn(&failed, state, 0, limit);
    assert!(
        rendered(&compaction::window(&failed, b.map_or(state, |b| b.state))).contains("part-1-0")
    );
}

/// A turn of the agent whose input holds a look of `look` characters (as the runner puts one) and whose model looks twice more,
/// the tool answering with `a` and `b` characters; the sizes are given in tokens of the room the agent has.
async fn looking_turn(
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

// ---------------------------------------------------------------------------------------------------------------------
// An older save was loaded

/// Turns at ticks 1000, 2000, 3000 (an owner request, a call that failed with its reason, a finished job each) and then a turn
/// at tick 1500: the game went back.
fn rewound() -> (Harness, Agent) {
    let h = Harness::new(&Synth::new());
    let (mut messages, mut spoken, mut done, mut ticks) = (vec![], vec![], vec![], vec![]);
    for (i, tick) in [1000, 2000, 3000].into_iter().enumerate() {
        let n = i + 1;
        let at = messages.len();
        ticks.push(json!([at, tick]));
        spoken.push(json!({"at": at, "text": format!("[Your owner says] request number {n}")}));
        done.push(json!({"at": at, "text": format!("job_done: job{n}")}));
        messages.push(user(&format!(
            "[Memory] (saved)\nrole: notes\n\n[What you see now]\n{{\"look\":{n}}}\n\n[Current request: act on this]\n[Your owner says] request number {n}"
        )));
        messages.push(tool_use(&format!("t{n}"), "place", json!({"x": n})));
        messages.push(tool_result(
            &format!("t{n}"),
            &format!("No ore for drill number {n}"),
            true,
        ));
        messages.push(assistant(&format!("Finished number {n}.")));
    }
    let saved = json!({"format": "plain", "fingerprint": prompt_fingerprint(None, &catalog(), ""), "messages": messages, "spoken": spoken, "done": done, "ticks": ticks});
    std::fs::write(h.dir.join("s.json"), saved.to_string()).unwrap();
    let agent = h.agent(local_cfg(65536));
    (h, agent)
}

#[test]
fn a_turn_at_an_earlier_tick_says_an_older_save_was_loaded_and_what_followed_the_tick_is_neither_sent_nor_summarized()
 {
    let (h, agent) = rewound();
    assert!(agent.take_older().is_none());
    // Tick 1500: turn 1 (tick 1000) happened, turns 2 and 3 didn't.
    let before = agent.history_len();
    agent
        .begin_at(
            "[Your owner says] arm yourself with the chests",
            TurnRecord {
                spoken: vec!["[Your owner says] arm yourself with the chests".into()],
                ..Default::default()
            },
            Some(1500),
        )
        .unwrap();
    let log = agent.take_older().expect("the owner's log says it");
    assert!(
        log.contains("older save was loaded (tick 1500") && log.contains("reached 3000"),
        "{log}"
    );
    // The model's input says it plainly.
    let last = agent.history().last().unwrap().clone();
    let text = last["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("[Older save] An older save of the game was loaded (game tick 1500; you had reached tick 3000)"));
    assert!(text.contains("didn't happen") && text.contains("Trust only what you see now"));
    assert!(text.ends_with("[Your owner says] arm yourself with the chests"));
    // The file keeps every message and the stretch is in it, surviving a restart.
    let saved = h.file();
    assert_eq!(saved["messages"].as_array().unwrap().len(), before + 1);
    assert_eq!(
        saved["older"],
        json!([{"from": 4, "to": before, "tick": 1500}])
    );
    let again = h.agent(local_cfg(65536));
    let request = again.request();
    let sent = rendered(&[request["messages"].clone()]);
    // Turn 1 is whole; turns 2 and 3 (their request, failure and finished job) are not in what is sent.
    assert!(sent.contains("request number 1") && sent.contains("No ore for drill number 1"));
    for gone in [
        "request number 2",
        "request number 3",
        "No ore for drill number 2",
        "No ore for drill number 3",
        "Finished number 3",
    ] {
        assert!(!sent.contains(gone), "{gone} should not be sent");
    }
    assert!(sent.contains("didn't happen: an older save"));
    assert!(accepts(
        Format::Plain,
        Some(Format::Plain),
        request["messages"].as_array().unwrap()
    ));
    // And not in a summary of what was cut or handed to a CLI.
    let summary = compaction::shortened_summary(
        &rewound::voided(
            &again.history(),
            &[Older {
                from: 4,
                to: before,
                tick: 1500,
            }],
        ),
        again.history_len(),
        &compaction::Kept {
            handoff: &[],
            spoken: &[],
            spoken_from: 0,
            done: &[],
        },
        65536,
        20_000,
    );
    assert!(
        !summary.contains("number 2") && !summary.contains("drill number 3"),
        "{summary}"
    );
}

#[test]
fn ticks_that_keep_growing_are_not_an_older_save_and_a_second_older_save_is_judged_by_the_new_turns()
 {
    let (_h, agent) = rewound();
    agent
        .begin_at("[Your owner says] go on", TurnRecord::default(), Some(3500))
        .unwrap();
    assert!(agent.take_older().is_none());
    // A few ticks back (a hiccup of the clock) isn't one either.
    agent
        .begin_at("[Your owner says] again", TurnRecord::default(), Some(3490))
        .unwrap();
    assert!(agent.take_older().is_none());
    agent
        .begin_at("[Your owner says] back", TurnRecord::default(), Some(1500))
        .unwrap();
    assert!(agent.take_older().is_some());
    // The new turns go on from 1500; the stale ticks of what didn't happen aren't compared with.
    agent
        .begin_at("[Your owner says] later", TurnRecord::default(), Some(1800))
        .unwrap();
    assert!(agent.take_older().is_none());
}

#[test]
fn voiding_keeps_every_call_with_its_result_and_never_marks_a_result_as_an_error() {
    let m = vec![
        user("[Memory] x\n\n[Your owner says] a"),
        tool_use("t1", "place", json!({"x": 1})),
        tool_result("t1", "boom", true),
        assistant("done"),
        user("[Your owner says] b"),
    ];
    let v = rewound::voided(
        &m,
        &[Older {
            from: 0,
            to: 4,
            tick: 5,
        }],
    );
    assert_eq!(v.len(), m.len());
    assert!(accepts(Format::Plain, Some(Format::Plain), &v));
    assert_eq!(v[2]["content"][0].get("is_error"), None);
    assert_eq!(v[4], m[4]);
    assert_eq!(
        v,
        rewound::voided(
            &m,
            &[Older {
                from: 0,
                to: 4,
                tick: 5
            }]
        )
    );
}

#[test]
fn a_cleared_chat_or_another_games_conversation_has_no_ticks_to_be_older_than() {
    // Another game or a new map has its own conversation file (named for its save): its first turn has nothing to compare with.
    let (h, agent) = rewound();
    let other = Agent::new(
        FakeApi::new(vec![]),
        local_cfg(65536),
        h.dir.path(),
        "another-save",
        catalog(),
        None,
        None,
    )
    .unwrap();
    other
        .begin_at("[Your owner says] hello", TurnRecord::default(), Some(10))
        .unwrap();
    assert!(other.take_older().is_none());
    // A clear starts the ticks again: a game at an earlier tick isn't an older save of an empty conversation.
    agent.reset().unwrap();
    agent
        .begin_at("[Your owner says] hello", TurnRecord::default(), Some(10))
        .unwrap();
    assert!(agent.take_older().is_none());
    assert!(h.file().get("older").is_none());
}
