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
fn a_days_finished_jobs_reach_the_summaries_and_the_requests_read_as_done() {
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
        "Your owner: request 0 [done]",
        "Your owner: request 7 [done]",
        "Finished:",
        "- job_done: waiting for gold-plate from the stone-furnace 7-3",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    assert!(shown.matches("- job_done:").count() <= 12, "{shown}");
    // A small context keeps the latest of it.
    let small = shortened_summary(&messages, messages.len(), &kept, 8_000, 8_000);
    assert!(small.len() <= 1500 && small.contains("7-3"), "{small}");

    // The hand-off to another model: the jobs don't take the requests' places, none is left looking open, and a job done
    // twice is one line.
    let entries = handoff_entries(&messages, Some(&spoken), Some(0), &done);
    let shown = handoff_text(&entries, 6000);
    assert!(
        shown.contains("request 0") && shown.contains("request 7"),
        "{shown}"
    );
    assert!(!shown.contains("may still be open"), "{shown}");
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
fn a_job_that_outlives_its_turn_is_done_for_the_request_that_started_it() {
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
    assert!(shown.contains("get coal [done]"), "{shown}");
    assert!(shown.contains("hello [replaced]"), "{shown}");
}
