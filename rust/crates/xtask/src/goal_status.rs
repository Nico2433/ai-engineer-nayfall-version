//! A goal's status outside the goals' engine (`production/goals*`; a part of `check`). "Is it being built" and "do its
//! machines run" are `goals.building` and `goals.built_up`: the raw word answers neither (a goal is ACTIVE while it is
//! only measured). Counted against `goal_status.txt` (counted.rs): `read`, a status compared with ACTIVE or COMPLETE
//! (to say it, or for the exact state, it stays, with its reason); `write`, a goal's status set.
//!
//! Which status is a goal's is told by how it is written. Jobs, the queue's tasks and blocks have lower-case states, so
//! the words here aren't theirs. A goal's steps (`goal.tasks`) share COMPLETE and BLOCKED: they are known by what holds
//! them (`t`, `task`, `verify`, `build`, `tasks[..]`); none is ever ACTIVE. A write is a goal's when what holds it is
//! `goal` or `g`, or the value is one of the goals' words.
//!
//! Not seen: a goal held in a variable named like a step (or the other way round, which is counted), a status read into a
//! local of another name first, a set keyed by status (`LOOKED[goal.status]`), `paused_from`, and the other words.
use crate::counted::{Of, Rule};

pub const RULE: Rule = Rule {
    name: "a goal's status is the goals' engine's",
    command: "goal-status",
    list: "rust/crates/xtask/goal_status.txt",
    of: Of::Mod,
    hits,
    ask: |_| "for \"is it being built\" ask goals.building, for \"do its machines run\" goals.built_up, and set it through the engine; to say it, or for the exact state, say why",
};

/// Whether what holds a status is a goal's step.
fn step(name: &str, indexed: bool) -> bool {
    matches!(name, "t" | "task" | "verify" | "build") || (name == "tasks" && indexed)
}

fn hits(file: &str, line: &str) -> Vec<&'static str> {
    if file.starts_with("production/goals") {
        return vec![];
    }
    let mut out = vec![];
    // (Holder, its index, status, operator, word.)
    let read = crate::js_regex!(
        r#"(?:(\w+)(\[[^\]]*\])?\.|(?:^|[^\w.]))status(?:==|~=)"(ACTIVE|COMPLETE)""#
    );
    let turned = crate::js_regex!(
        r#""(ACTIVE|COMPLETE)"(?:==|~=)(?:\w+(?:\[[^\]]*\])?\.)*?(\w+)(\[[^\]]*\])?\.status\b"#
    );
    let seen = read
        .captures_iter(line)
        .map(|c| (c.get(1), c.get(2), c.get(3)))
        .chain(
            turned
                .captures_iter(line)
                .map(|c| (c.get(2), c.get(3), c.get(1))),
        );
    for (holder, index, word) in seen {
        let holder = holder.map_or("", |m| m.as_str());
        let a_step = step(holder, index.is_some());
        if !(a_step && word.is_some_and(|w| w.as_str() == "COMPLETE")) {
            out.push("read");
        }
    }
    let goals_word =
        crate::js_regex!(r#""(ACTIVE|COMPLETE|BLOCKED|PAUSED|PAUSED_BY_OWNER|CANCELLED)""#);
    let set = crate::js_regex!(r"(\w+)(\[[^\]]*\])?\.status(?:,[\w.\[\]#]+)*=([^=].*)$");
    if let Some(c) = set.captures(line) {
        let (holder, value) = (&c[1], &c[3]);
        if !step(holder, c.get(2).is_some())
            && (matches!(holder, "goal" | "g") || goals_word.is_match(value))
        {
            out.push("write");
        }
    }
    // (A goal made with its status in the table.)
    let made = crate::js_regex!(r#"(?:^|[{,])status="(ACTIVE|COMPLETE|PAUSED|CANCELLED)""#);
    out.extend(made.find_iter(line).map(|_| "write"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(line: &str) -> Vec<&'static str> {
        hits("job/x", &crate::text_views::lua_lines(line)[0])
    }

    #[test]
    fn a_goals_status_is_counted_and_a_steps_a_jobs_or_a_tasks_is_not() {
        for line in [
            "if goal.status == \"ACTIVE\" then",
            "if g.status ~= 'COMPLETE' then",
            "if goal[\"status\"] == \"ACTIVE\" then",
            "if \"ACTIVE\" == b.goal.status then",
            "if status ~= \"COMPLETE\" then",
            "if list[i].status == \"COMPLETE\" then",
            // (No step is ever ACTIVE: whatever holds it, it is a goal.)
            "if t.status == \"ACTIVE\" then",
        ] {
            assert_eq!(counted(line), ["read"], "{line}");
        }
        assert_eq!(
            counted("if (g.status == \"ACTIVE\" or g.status == \"COMPLETE\") then"),
            ["read", "read"]
        );
        for line in [
            "if t.status == \"COMPLETE\" then",
            "if verify.status == \"COMPLETE\" then",
            "if goal.tasks[#goal.tasks].status == \"COMPLETE\" then",
            "if t.status == \"running\" or job.status == \"done\" then",
            "if goal.status == \"BLOCKED\" then",
            "-- goal.status == \"ACTIVE\"",
            "t.status, t.reason = \"failed\", why",
            "t.status = built and \"COMPLETE\" or \"AVAILABLE\"",
            "verify.status = done and \"COMPLETE\" or \"BLOCKED\"",
            "s.status = job.describe .. \" failed\"",
            "local d = {status = util.status_name(e.status)}",
            "tasks = {{kind = \"BUILD\", status = \"AVAILABLE\"}}",
        ] {
            assert_eq!(counted(line), Vec::<&str>::new(), "{line}");
        }
        for line in [
            "goal.status, goal.reason = \"CANCELLED\", why",
            "g.status, g.paused_from = g.paused_from or \"ACTIVE\", nil",
            "goal.id, goal.status, goal.site = id, status, at",
            "other.status = \"PAUSED\"",
            "local goal = {kind = \"x\", status = \"ACTIVE\"}",
            "  status = \"ACTIVE\", created = game.tick,",
        ] {
            assert_eq!(counted(line), ["write"], "{line}");
        }
        assert!(hits("production/goals_index", "goal.status=\"ACTIVE\"").is_empty());
    }
}
