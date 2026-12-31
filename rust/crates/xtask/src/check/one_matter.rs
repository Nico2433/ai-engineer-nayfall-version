//! An engine does its own matter and nothing more (a part of `check`, docs/architecture.md rule 9): a file that owns a row of
//! engines.rs or changes.rs, or is Knowledge or one of the kit's files (`combat/kit*`), doesn't tell, start or end a job, or order a craft; Knowledge doesn't pause or
//! judge a goal either. Left out: `core/ ui/ tool/ events/ net/ compat/`, and the owners that are procedures or the queue
//! itself (`job/jobs*`, `job/tasks`, `auto/autopilot*`, `combat/clear*`). What stands is in `one_matter.txt`, which may only
//! shrink (counted.rs).
//!
//! Not seen: a file with no row; a call through a hook, a local or a `pcall`; a verb not in `ROWS` (`jobs.drop_where`); a
//! mark one engine reads of another.
use crate::R;
use crate::counted::{Of, Rule};
use std::sync::LazyLock;

/// (what, pattern, a line it catches, what is said of another)
#[rustfmt::skip]
const ROWS: &[(&str, &str, &str, &str)] = &[
    ("tell", r"\butil\.(?:say|emit)\(|\bgui\.(?:log|note|tell)\(|\bclaims\.say_taken\(", "util.say(rec,text)", "an engine says what it lacks in its answer; telling is the asker's"),
    ("job", r"\bjobs\.(?:start|start_after|over|abandon|go_on|finish|fail_waiting|wait_behind|release|cancel|stop)\(", "jobs.start(rec,kind,{})", "an engine answers; the procedure starts and ends jobs"),
    ("craft", r"\bcrafts\.(?:order|cancel|abort|stop|resume|reset|give_way|give_way_for)\(", "crafts.order(rec,name,1)", "what has to be crafted is in the answer; the procedure asks crew/crafts"),
    ("goal", r"\bgoals\.(?:pause|take_up|news|evaluate)\(", "M.goals.pause(owner,goal,why)", "Knowledge informs: the goals judge, pause and tell"),
];

/// An owner that isn't an engine for this rule.
fn left_out(owner: &str) -> bool {
    [
        "core/",
        "ui/",
        "tool/",
        "events/",
        "net/",
        "compat/",
        "auto/autopilot",
        "combat/clear",
    ]
    .iter()
    .any(|p| owner.starts_with(p))
        || ["job/tasks", "job/jobs*"].contains(&owner)
}

fn looked_at(file: &str) -> bool {
    // (The kit's files are looked at whoever owns a row: what was found in them is kept, though their row went to another file.)
    file.starts_with("knowledge/")
        || file.starts_with("combat/kit")
        || super::engines::ROWS
            .iter()
            .chain(super::changes::ROWS)
            .flat_map(|r| r.3.split_whitespace())
            .any(|o| !left_out(o) && super::engines::owns(o, file))
}

fn hits(file: &str, line: &str) -> Vec<&'static str> {
    static PATTERNS: LazyLock<Vec<regex::Regex>> = LazyLock::new(|| {
        ROWS.iter()
            .map(|r| regex::Regex::new(r.1).expect("a valid pattern"))
            .collect()
    });
    if !looked_at(file) {
        return vec![];
    }
    let code = crate::js_regex!(r#""(?:\\.|[^"\\])*""#).replace_all(line, "\"\"");
    let mut out = vec![];
    for (&(what, ..), found) in ROWS.iter().zip(PATTERNS.iter()) {
        if what != "goal" || file.starts_with("knowledge/") {
            out.extend(found.find_iter(&code).map(|_| what));
        }
    }
    out
}

pub const RULE: Rule = Rule {
    name: "an engine does its own matter and nothing more",
    command: "one-matter",
    list: "rust/crates/xtask/one_matter.txt",
    of: Of::Mod,
    hits,
    ask: |what| ROWS.iter().find(|r| r.0 == what).map_or("", |r| r.3),
};

pub fn check() -> R<()> {
    RULE.check()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(file: &str, line: &str) -> Vec<&'static str> {
        hits(file, &crate::text_views::lua_lines(line)[0])
    }

    #[test]
    fn every_row_sees_its_sample_in_an_engine_and_in_knowledge() {
        for &(what, _, sample, ask) in ROWS {
            assert!(!ask.is_empty(), "{what}");
            assert_eq!(told("knowledge/x", sample), [what], "{sample}");
            let engine: &[&str] = if what == "goal" { &[] } else { &[what] };
            assert_eq!(told("combat/defense_upkeep", sample), engine, "{sample}");
        }
    }

    #[test]
    fn procedures_the_queue_and_files_with_no_row_are_not_looked_at() {
        for file in [
            "job/jobs",
            "job/tasks",
            "auto/autopilot",
            "combat/clear_job",
            "core/util",
            "zz/x",
        ] {
            assert!(!looked_at(file), "{file}");
        }
        for file in [
            "job/jobs_walking",
            "combat/wear",
            "combat/kit_stock",
            "crew/engineer_body",
            "knowledge/parts",
        ] {
            assert!(looked_at(file), "{file}");
        }
        for line in [
            "-- jobs.start(x)",
            "log(\"util.say(x)\")",
            "jobs.may_break(rec,n)",
            "crafts.busy(rec)",
        ] {
            assert_eq!(told("knowledge/x", line), Vec::<&str>::new(), "{line}");
        }
    }

    #[test]
    fn a_new_offence_is_refused() {
        let files = [("knowledge/x".to_string(), "jobs.start(rec)\n".to_string())];
        let bad = RULE.problems(&files, "");
        assert!(
            bad.len() == 1 && bad[0].contains("1 job, none listed"),
            "{bad:?}"
        );
    }
}
