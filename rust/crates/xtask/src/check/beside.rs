//! Nobody decides beside the engine (a part of `check`): what an engine decides by, read elsewhere where the answer gates an
//! action. A row each, counted outside the engine against `beside.txt`, which may only shrink. What a row of engines.rs
//! already counts isn't counted again.
//!
//! Not seen: a condition added beside an engine's answer (`may_break(..) and ..`: most such lines only add a clock or a
//! validity test), a fallback after the fuel engine's answer, an input read into a local on one line and weighed on another
//! (but for `rec.built`, counted wherever it is read), and an engine's answer weighed again under another name. Settings need
//! no row here: each is read by one file, and engines.rs and hands.rs hold that.
use super::engines::Row;
use crate::R;
use crate::counted::{Of, Rule};
use std::sync::LazyLock;

/// (what, pattern, a line it catches, the engine's files under mod/scripts, what is said of another file)
#[rustfmt::skip]
const ROWS: &[Row] = &[
    ("order-waits", r"\b(?:if|elseif|while|not|and|or|return)\b[^;]*?\brec\.(?:starter|held_order)\b|\brec\.(?:starter|held_order)(?:==nil|~=nil)?[) ](?:and|or|then)\b", "if rec.starter then return end", "job/jobs* job/tasks", "whether an order waits is job/jobs_break's to weigh: ask jobs.may_break with your name"),
    ("whose-built", r"\brec\.built\b", "if(rec.built or{})[e.unit_number]then end", "core/built", "whose a building is: core/built keeps it, ask there (a new question is a new function there)"),
    ("stop-hold", r"\b(?:not|or) rec\.(?:keep_held|corpse_held)\b", "if not rec.keep_held then end", "net/bridge_chat job/jobs*", "what a Stop holds back is the job engine's to weigh: ask jobs.may_break"),
    ("danger-ground", r"\bdanger\.assess(?:_route)?\(", "local a=danger.assess(s,p,f)", "knowledge/danger", "what holds ground is asked for a spot built on, a vehicle or a landing: a walk of its own on foot is knowledge/calm's to judge"),
    ("enemy-near", r"\bany_(?:near|hostile)\(", "if enemies.any_near(s,f,p,40)then end", "core/enemies knowledge/calm knowledge/danger", "whether it is calm enough here is one question: say what you want to do to knowledge/calm, not a number of your own"),
];

/// Cut before a line is read: where the question is defined.
const DEFINED: &str = r"^.*function [\w.:]*any_(?:near|hostile)\(.*";

fn hits(file: &str, line: &str) -> Vec<&'static str> {
    static PATTERNS: LazyLock<Vec<regex::Regex>> = LazyLock::new(|| super::engines::compiled(ROWS));
    let line = crate::js_regex!(r#""(?:\\.|[^"\\])*""#).replace_all(line, "\"\"");
    let line = crate::js_regex!(DEFINED).replace_all(&line, "");
    let mut out = vec![];
    for (row, pattern) in ROWS.iter().zip(PATTERNS.iter()) {
        if !super::engines::owns(row.3, file) {
            out.extend(
                pattern
                    .find_iter(&line)
                    .filter(|m| !super::changes::covered(&line, (m.start(), m.end())))
                    .map(|_| row.0),
            );
        }
    }
    out
}

pub const RULE: Rule = Rule {
    name: "nobody decides beside the engine",
    command: "beside",
    list: "rust/crates/xtask/beside.txt",
    of: Of::Mod,
    hits,
    ask: |what| super::engines::ask(ROWS, what),
};

pub fn check() -> R<()> {
    super::engines::check_table(&RULE, ROWS).map_err(|e| {
        format!("{e}\n  (Not seen: a condition added to an engine's answer, or an input read on one line and weighed on another.)")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(file: &str, line: &str) -> Vec<&'static str> {
        hits(file, &crate::text_views::lua_lines(line)[0])
    }

    #[test]
    fn every_row_sees_its_sample_outside_its_engine_and_not_inside() {
        super::super::engines::tests::every_row_sees_its_sample(ROWS, counted);
    }

    #[test]
    fn a_write_words_and_the_definition_pass() {
        for line in [
            "rec.starter=nil",
            "local st=rec.starter",
            "if rec.keep_held then tell(rec)end",
            "function M.any_near(surface,force,position,radius)",
            "-- if not rec.keep_held then",
        ] {
            assert_eq!(counted("zz/x", line), Vec::<&str>::new(), "{line}");
        }
    }
}
