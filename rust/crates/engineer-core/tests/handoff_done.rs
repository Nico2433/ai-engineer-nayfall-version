//! Finished jobs in the summaries: a shortened chat's and a hand-off's (the hand-off's other cases are in handoff.rs).
mod common;
use common::fakes::*;
use engineer_core::agent::*;
use serde_json::{Value, json};

fn user(blocks: Vec<Value>) -> Value {
    json!({"role": "user", "content": blocks})
}

/// A day's chat by its shape: requests, each followed by many jobs of the game, among them walks and the same job again. Each
/// job's record is what the runner makes of the event.
fn a_days_jobs(requests: usize) -> (Vec<Value>, Vec<Spoken>, Vec<Spoken>) {
    let jobs = [
        "walking to (6.6,-6.6)",
        "placing stone-furnace",
        "putting gold-ore into stone-furnace",
        "mining wood",
        "mining wood",
        "getting peat for the stone-furnace",
        "taking from stone-furnace",
        "waiting for gold-plate from the stone-furnace",
    ];
    let (mut messages, mut spoken, mut done) = (vec![], vec![], vec![]);
    for r in 0..requests {
        let said = format!("[Your owner says] request {r}");
        spoken.push(Spoken {
            at: messages.len(),
            text: said.clone(),
        });
        messages.push(user(vec![text(&said)]));
        messages.push(json!({"role": "assistant", "content": [{"type": "tool_use", "id": format!("t{r}"), "name": "mine", "input": {}}]}));
        for (i, job) in jobs.iter().enumerate() {
            let job = format!("{job} {r}-{}", i.min(3));
            done.push(Spoken {
                at: messages.len(),
                text: completion("job_done", &json!({ "job": job })).expect(&job),
            });
            messages.push(user(vec![text(&format!(
                "[Game events]\njob_done: {job} -> {{}}"
            ))]));
        }
    }
    (messages, spoken, done)
}

#[test]
fn a_days_finished_jobs_reach_the_summaries_and_each_request_says_its_last_one() {
    use engineer_core::compaction::{Kept, shortened_summary};
    let (messages, spoken, done) = a_days_jobs(8);
    assert_eq!(done.len(), 64);

    let kept = Kept {
        handoff: &[],
        spoken: &spoken,
        spoken_from: 0,
        done: &done,
    };
    let shown = shortened_summary(&messages, messages.len(), &kept, 32_000, 100_000);
    for part in [
        "Your owner: request 0 [last job finished: waiting for gold-plate",
        "Your owner: request 7 [last job finished: waiting for gold-plate",
        "Finished:",
        "- job_done: waiting for gold-plate from the stone-furnace 7-3",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    assert!(shown.matches("- job_done:").count() <= 12, "{shown}");
    // A small context keeps the latest of it.
    let small = shortened_summary(&messages, messages.len(), &kept, 8_000, 8_000);
    // (The limit is in characters; a clipped name's "…" is more than one byte.)
    let long = small.encode_utf16().count();
    assert!(long <= 1500 && small.contains("7-3"), "{long}: {small}");

    // The hand-off to another model: the jobs don't take the requests' places, none is left looking open, and a job done
    // twice is one line.
    let entries = handoff_entries(&messages, Some(&spoken), Some(0), &done);
    let shown = handoff_text(&entries, 6000);
    assert!(
        shown.contains("request 0") && shown.contains("request 7"),
        "{shown}"
    );
    // Only the newest may still be open: a finished job isn't a finished request.
    let open = &shown[shown.find("May still be open").expect(&shown)..];
    assert!(
        open.contains("request 7") && !open.contains("request 6"),
        "{shown}"
    );
    assert!(shown.contains("mining wood 7-3 (x2)"), "{shown}");
}

#[test]
fn a_job_that_failed_after_a_step_that_was_done_reads_as_failed() {
    use engineer_core::compaction::{Kept, shortened_summary};
    let messages = vec![
        user(vec![text("[Your owner says] build a furnace")]),
        user(vec![text(
            "[Game events]\njob_failed: placing stone-furnace -> blocked",
        )]),
    ];
    let spoken = [Spoken {
        at: 0,
        text: "[Your owner says] build a furnace".into(),
    }];
    let done = [Spoken {
        at: 0,
        text: completion("job_done", &json!({"job": "mining stone"})).unwrap(),
    }];
    let kept = Kept {
        handoff: &[],
        spoken: &spoken,
        spoken_from: 0,
        done: &done,
    };
    let shown = shortened_summary(&messages, messages.len(), &kept, 32_000, 100_000);
    assert!(shown.contains("build a furnace [failed]"), "{shown}");
}

#[test]
fn a_job_that_outlives_its_turn_counts_for_the_request_that_started_it() {
    use engineer_core::compaction::{Kept, shortened_summary};
    let messages = vec![
        user(vec![text("[Your owner says] get coal")]),
        json!({"role": "assistant", "content": [{"type": "tool_use", "id": "m1", "name": "mine", "input": {}}]}),
        user(vec![text("[Your owner says] hello")]),
        user(vec![text("[Game events]\njob_done: mining coal -> {}")]),
    ];
    let spoken = [(0, "get coal"), (2, "hello")].map(|(at, t)| Spoken {
        at,
        text: format!("[Your owner says] {t}"),
    });
    let done = [Spoken {
        at: 3,
        text: completion("job_done", &json!({"job": "mining coal"})).unwrap(),
    }];
    let kept = Kept {
        handoff: &[],
        spoken: &spoken,
        spoken_from: 0,
        done: &done,
    };
    let shown = shortened_summary(&messages, messages.len(), &kept, 32_000, 100_000);
    assert!(
        shown.contains("get coal [last job finished: mining coal]"),
        "{shown}"
    );
    assert!(shown.contains("hello [replaced]"), "{shown}");
}

#[test]
fn a_request_cut_half_way_never_reads_as_done() {
    use engineer_core::compaction::{Kept, shortened_summary};
    let asked = "[Your owner says] place 4 furnaces, then feed them and make 100 plates";
    let messages = vec![
        user(vec![text(asked)]),
        json!({"role": "assistant", "content": [{"type": "tool_use", "id": "p1", "name": "place", "input": {}}]}),
        user(vec![text(
            "[Game events]\njob_done: placing stone-furnace -> {}",
        )]),
        json!({"role": "assistant", "content": [{"type": "text", "text": "One furnace stands."}]}),
    ];
    let spoken = [Spoken {
        at: 0,
        text: asked.into(),
    }];
    let finished = |kind: &str, data: Value| {
        [Spoken {
            at: 2,
            text: completion(kind, &data).unwrap(),
        }]
    };
    let done = finished("job_done", json!({"job": "placing stone-furnace"}));
    let line = "make 100 plates [last job finished: placing stone-furnace]";

    let entries = handoff_entries(&messages, Some(&spoken), Some(0), &done);
    let shown = handoff_text(&entries, 6000);
    let open = &shown[shown.find("May still be open").expect(&shown)..];
    assert!(open.contains(line), "{shown}");
    assert!(!shown.contains("[done]"), "{shown}");

    let kept = Kept {
        handoff: &[],
        spoken: &spoken,
        spoken_from: 0,
        done: &done,
    };
    let shown = shortened_summary(&messages, messages.len(), &kept, 8_000, 8_000);
    assert!(shown.contains(line) && !shown.contains("[done]"), "{shown}");

    // A goal that was reached says so of the goal.
    let done = finished(
        "goal_done",
        json!({"goal": "produce", "item": "iron-plate"}),
    );
    let entries = handoff_entries(&messages, Some(&spoken), Some(0), &done);
    let shown = handoff_text(&entries, 6000);
    assert!(
        shown.contains("[goal reached: produce (iron-plate)]"),
        "{shown}"
    );
}
