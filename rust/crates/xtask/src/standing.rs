//! What stands on a planned spot (a part of `check`). `util.standing` asks by the planned name, so a part a player or the
//! robots upgraded isn't there for it: whoever asks that way counts it missing, lays a second one or takes up another.
//! `parts.stands_at` and `parts.served` are the question. Counted outside `core/util` and `production/parts` against
//! `standing.txt` (counted.rs). Not seen: `core.util` under another name than `util`, and a search of one's own by the
//! planned name (searches.txt has those).
use crate::counted::{Of, Rule};

pub const RULE: Rule = Rule {
    name: "what stands on a planned spot",
    command: "standing",
    list: "rust/crates/xtask/standing.txt",
    of: Of::Mod,
    hits,
    ask: |_| "util.standing doesn't see a part upgraded since it was planned: ask parts.stands_at or parts.served; where only the planned name will do, say why",
};

fn hits(file: &str, line: &str) -> Vec<&'static str> {
    if file == "core/util" || file == "production/parts" {
        return vec![];
    }
    let strings = crate::js_regex!(r#""(?:\\.|[^"\\])*""#);
    let call = crate::js_regex!(r"\butil\.standing\b");
    call.find_iter(&strings.replace_all(line, "\"\""))
        .map(|_| "")
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_by_the_planned_name_is_counted_outside_the_two_that_own_it() {
        for (line, n) in [
            ("local e = util.standing(surface, force, name, p)", 1),
            (
                "if util.standing (s, f, a, p) and M.util.standing(s, f, b, q) then",
                2,
            ),
            ("local f = util.standing", 1),
            ("-- util.standing(s)", 0),
            ("log(\"util.standing(s)\")", 0),
            ("core_labs.standing(s, f) util.standing_at(x)", 0),
        ] {
            let text = vec![("job/x".to_string(), format!("{line}\n"))];
            let said = RULE.problems(&text, "");
            assert_eq!(said.len(), usize::from(n > 0), "{line}: {said:?}");
            if n > 0 {
                assert!(said[0].contains(&format!(": {n}, none listed")), "{said:?}");
            }
        }
        for own in ["core/util", "production/parts"] {
            let text = vec![(own.to_string(), "util.standing(s)\n".to_string())];
            assert!(RULE.problems(&text, "").is_empty(), "{own}");
        }
    }
}
