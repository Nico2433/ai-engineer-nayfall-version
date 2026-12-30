//! Data decides, words only tell (a part of `check`): a reason is a code and its facts, and its sentence is made from
//! them in the last place (mod/scripts/words/). What still returns a sentence, reads one, or takes either is counted in
//! `reasons.txt`, which may only shrink. And every code the mod gives has a template, a template has a giver, and the
//! codes whose sentence still stands beside them are named in `BESIDE`.
//!
//! Not seen: a sentence kept or read under another name than a reason's, one built in a variable and then returned,
//! a refusal returned alone (a function that answers nil when all is well and a sentence when it refuses: telling it
//! takes a parser; `outside.refusal`, the refusals of `job/jobs_chests` and `jobs_place_spot`),
//! and a bare code string. That no reason table is used as a text is `reasons/flow.rs`'s.
use crate::counted::{Of, Rule};
use crate::{R, server::root};
use std::collections::BTreeSet;

mod flow;

/// Codes whose sentence is still made beside them: whoever takes the sentence away writes the template and takes the
/// code out. May only shrink, but for a code given by a branch that was under way (obtain's `no` and `wait`).
const BESIDE: &[&str] = &[
    "danger",
    "far",
    "game",
    "gun",
    "hung",
    "kit",
    "look",
    "making",
    "none",
    "smelting",
    "turrets_there",
    "way",
];

/// What a variable that holds a reason's words is called.
const NAMES: &str = "why|reason|waiting|said|refusal|refused|siege_no|turret_no";

/// Whether a literal is a sentence or a piece of one: letters and a space. A name or a key has none.
fn sentence(literal: &str) -> bool {
    literal.contains(' ') && literal.contains(|c: char| c.is_alphabetic())
}

/// What a sentence is kept under as a reason.
fn reason_name(name: &str) -> bool {
    static NAME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^(?:\w*(?:why|reason|waiting|refusal|refused)|said|siege_no|turret_no)$",
        )
        .unwrap()
    });
    NAME.is_match(name)
}

/// Calls whose words are kept as a goal's, an order's or a part's reason.
const BUILDERS: [&str; 7] = [
    "block",
    "blocked",
    "fail",
    "give_up",
    "no",
    "order_failed",
    "refuse",
];

/// Calls that throw their words to whoever asked: no code of the mod is handed them.
const THROWERS: [&str; 3] = ["error", "expected", "util.fail"];

/// Whether a statement hands the mod's code a sentence as why something didn't happen: returned beside nil, false or a
/// status word, kept under a reason's name, or given to a call that keeps it (`BUILDERS`). Not that: a function's whole
/// answer (a note, a description), a blocker's `text` beside its code, what is thrown, a label handed to a call, a
/// value under another key, a comparison, and a literal of `tags` (what the mod compares with: states, not words).
fn says(line: &str, tags: &BTreeSet<String>) -> bool {
    static TOKEN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#""(?:[^"\\]|\\.)*"|\w+|[=~<>]=|\.\.|\S"#).unwrap()
    });
    let t: Vec<&str> = TOKEN.find_iter(line).map(|m| m.as_str()).collect();
    let name = |s: &str| s.starts_with(|c: char| c.is_alphabetic() || c == '_');
    let status = |s: &str| s == "nil" || s == "false" || s.starts_with('"') && !s.contains(' ');
    // (An open bracket: what opened it, the call's name before a `(`, and the key its value is being read for.)
    let mut open: Vec<(&str, &str, &str)> = vec![];
    // (`beside`: the return's first value says no, and this is a later one of them, at the return's own depth.)
    let (mut returned, mut refusing, mut beside, mut stored) = (None, false, false, false);
    for (i, &token) in t.iter().enumerate() {
        let before = if i > 0 { t[i - 1] } else { "" };
        match token {
            "(" | "{" | "[" => {
                // (`util.fail` throws; a `fail` of a file's own keeps the words.)
                let thrown = before == "fail" && i > 2 && t[i - 3] == "util";
                let call = if thrown { "util.fail" } else { before };
                open.push((token, if name(before) { call } else { "" }, ""))
            }
            ")" | "}" | "]" => {
                open.pop();
            }
            "," => {
                if returned == Some(open.len()) {
                    beside = refusing;
                }
                if let Some(o) = open.last_mut() {
                    o.2 = "";
                }
            }
            "return" => {
                returned = Some(open.len());
                refusing = t.get(i + 1).is_some_and(|v| status(v)) && t.get(i + 2) == Some(&",");
                (beside, stored) = (false, false);
            }
            "then" | "do" | "else" | "end" | ";" | "local" | "function" => {
                (returned, beside, stored) = (None, false, false)
            }
            "=" => match open.last_mut() {
                Some(o) if o.0 == "{" => o.2 = before,
                Some(_) => {}
                None => {
                    // (The names left of it: `local a, why =`, `goal.why =`, `why[#why + 1] =`.)
                    let lhs = t[..i].iter().rev().take_while(|w| {
                        ![
                            "then", "do", "else", "end", ";", "local", "return", ")", "=",
                        ]
                        .contains(*w)
                    });
                    stored = lhs.into_iter().any(|w| reason_name(w));
                    (returned, beside) = (None, false);
                }
            },
            s if s.starts_with('"') => {
                let literal = &s[1..s.len() - 1];
                let after = t.get(i + 1).copied().unwrap_or("");
                if !sentence(literal)
                    || tags.contains(literal)
                    || ["==", "~="].contains(&before)
                    || ["==", "~="].contains(&after)
                    || open.iter().any(|o| THROWERS.contains(&o.1))
                {
                    continue;
                }
                let mut kept = false;
                let mut other = false;
                let mut key = None;
                for &(bracket, call, k) in open.iter().rev() {
                    match bracket {
                        "(" if BUILDERS.contains(&call) => kept = true,
                        "(" if ["", "format", "and", "or", "return"].contains(&call) => {}
                        "{" if key.is_none() => key = Some(k),
                        "{" => {}
                        _ => other = true,
                    }
                }
                let counted = match key {
                    _ if kept => true,
                    _ if other => false,
                    Some(k) => reason_name(k),
                    None => beside || stored,
                };
                if counted {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// The literals with a space that the mod compares with.
fn compared(files: &[(String, String)]) -> BTreeSet<String> {
    let at = regex::Regex::new(r#"[=~]= *"([^"]* [^"]*)"|"([^"]* [^"]*)" *[=~]="#).unwrap();
    let mut out = BTreeSet::new();
    for (file, text) in files {
        if file.starts_with("words/") {
            continue;
        }
        for line in crate::text_views::lua_lines(text) {
            // (A reason compared with is a sentence read, no tag.)
            if NAMES.split('|').any(|n| line.contains(n)) {
                continue;
            }
            out.extend(at.captures_iter(&line).map(|c| {
                c.get(1)
                    .or_else(|| c.get(2))
                    .map_or("", |m| m.as_str())
                    .to_string()
            }));
        }
    }
    out
}

fn hits(file: &str, line: &str) -> Vec<&'static str> {
    static TAGS: std::sync::LazyLock<BTreeSet<String>> = std::sync::LazyLock::new(|| {
        crate::size::scripts(&root()).map_or_else(|_| BTreeSet::new(), |f| compared(&f))
    });
    if file.starts_with("words/") {
        return vec![];
    }
    // (`result` too: a caught error's words. Compared with a string only if that has a space: the rest are codes.)
    static READ: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(&format!(
            r#"(?:\b(?:{NAMES}|result)(?:\.\w+)*\)?:(?:find|match|gsub)\(|\bstring\.(?:find|match|gsub)\((?:{NAMES}|result)\b|\b(?:{NAMES})(?:\.\w+)* *[=~]= *"[^"]* )"#
        ))
        .unwrap()
    });
    static EITHER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(&format!(
            r#"\btype\((?:{NAMES})(?:\.\w+)*\) *[=~]= *"(?:table|string)""#
        ))
        .unwrap()
    });
    // (tool/, net/ and ui/ make the words of an answer: nothing there hands a reason on.)
    let speaks = ["tool/", "net/", "ui/"].iter().any(|d| file.starts_with(d));
    let said = (!speaks && says(line, &TAGS)).then_some("said");
    said.into_iter()
        .chain(
            [("read", &READ), ("either", &EITHER)]
                .into_iter()
                .flat_map(|(what, re)| re.find_iter(line).map(move |_| what)),
        )
        .collect()
}

pub const RULE: Rule = Rule {
    name: "data decides, words only tell",
    command: "reasons",
    list: "rust/crates/xtask/reasons.txt",
    of: Of::Statements,
    hits,
    ask: |what| match what {
        "said" => {
            "return a reason ({code = ..., facts}), its sentence a template in mod/scripts/words/"
        }
        "read" => "don't read a sentence to decide: ask the reason's code and facts",
        _ => "a reader takes a reason alone: an older save's sentence is words.say's to handle",
    },
};

/// Codes given (`code = "x"`, small letters: a goal's blocker codes are capitals) against templates and `BESIDE`.
fn codes(files: &[(String, String)], beside: &[&str]) -> Vec<String> {
    let given =
        regex::Regex::new(r#"(?:\bcode *= *|\brefuse\(no\(|\bno\()"([a-z][a-z_]*)""#).unwrap();
    let template = regex::Regex::new(r"^ *([a-z][a-z_]*) *= *function\b").unwrap();
    let (mut givers, mut templates) = (BTreeSet::new(), BTreeSet::new());
    for (file, text) in files {
        let words = file.starts_with("words/") && file != "words/init";
        for line in crate::text_views::lua_lines(text) {
            if words {
                templates.extend(template.captures(&line).map(|c| c[1].to_string()));
            } else {
                givers.extend(given.captures_iter(&line).map(|c| c[1].to_string()));
            }
        }
    }
    let beside: BTreeSet<String> = beside.iter().map(|c| c.to_string()).collect();
    let mut bad = vec![];
    for code in &givers {
        if !templates.contains(code) && !beside.contains(code) {
            bad.push(format!(
                "code {code}: no template in mod/scripts/words/ makes its sentence"
            ));
        }
    }
    for code in templates.difference(&givers) {
        bad.push(format!(
            "code {code}: it has a template and nobody gives it"
        ));
    }
    for code in &beside {
        if !givers.contains(code) || templates.contains(code) {
            bad.push(format!(
                "code {code}: take it out of BESIDE (check/reasons.rs): nobody gives it, or it has its template"
            ));
        }
    }
    bad
}

pub fn check() -> R<()> {
    RULE.check()?;
    let scripts = crate::size::scripts(&root())?;
    let mut bad = codes(&scripts, BESIDE);
    let list =
        crate::disk::text(&root().join(flow::LIST)).map_err(|e| format!("{}: {e}", flow::LIST))?;
    bad.extend(flow::problems(&flow::check(&scripts), &list));
    if bad.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{}: {} problem(s)\n  {}",
        RULE.name,
        bad.len(),
        bad.join("\n  ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(line: &str) -> Vec<&'static str> {
        hits("zz/x", &crate::text_views::lua_lines(line)[0])
    }

    #[test]
    fn a_sentence_returned_read_or_taken_either_way_is_counted() {
        assert_eq!(told(r#"if x then return nil, "no room" end"#), ["said"]);
        assert!(told(r#"return nil, "claimed""#).is_empty());
        assert!(told(r#"return nil, "NO_ROOM", {code = "x"}"#).is_empty());
        assert_eq!(told(r#"return nil, "NO_ROOM", "no " .. x"#), ["said"]);
        for read in [
            r#"if why:find("yet") then end"#,
            r#"local t = goal.reason:gsub("a", "b")"#,
            r#"if tostring(result):match("x") then end"#,
            r#"if string.find(why, "x") then end"#,
            r#"if why == "no room" then end"#,
        ] {
            assert_eq!(told(read), ["read"], "{read}");
        }
        assert_eq!(told(r#"if type(why) == "string" then end"#), ["either"]);
        for line in [
            r#"if reason.code == "gun" then end"#,
            r#"-- return nil, "no room""#,
            r#"return nil, reason"#,
            r#"if why == "cold" then end"#,
            r#"if name:find("mk") then end"#,
        ] {
            assert_eq!(told(line), Vec::<&str>::new(), "{line}");
        }
    }

    #[test]
    fn a_reason_is_counted_and_words_are_not() {
        let tags: BTreeSet<String> = ["on foot".to_string()].into();
        let says = |line: &str| says(&crate::text_views::lua_lines(line).join(""), &tags);
        for line in [
            // (Returned beside nil, false or a status word, however it ends.)
            r#"return nil, "ore lines: planning the layout""#,
            r#"if p then return nil, "waiting to hang it" end"#,
            r#"return nil, util.rate_text(r) .. " of it""#,
            r#"return false, string.format("%s is full", name)"#,
            r#"return "wait", (x and "not yet" or "never now")"#,
            r#"return nil, nil, "your goal is " .. status"#,
            // (Kept as a reason.)
            r#"rec.auto.grid_why = "no lab there""#,
            r#"local ok, lines_why = false, "not laid yet""#,
            r#"why[#why + 1] = name .. " is locked""#,
            r#"return {kind = "steps", why = "no room here"}"#,
            r#"goals.block(rec, goal, "NO_ROOM", "no room here")"#,
            r#"jobs.order_failed(rec, st, "can't build it")"#,
            r#"fail(S, "NO_ROOM", "no room for " .. name)"#,
        ] {
            assert!(says(line), "{line}");
        }
        for line in [
            // (A function's whole answer, or one beside what was done.)
            r#"return "it takes " .. n .. " of them""#,
            r#"return true, "started it now""#,
            r#"return "on foot""#,
            r#"return nil, "claimed", "NO_ROOM""#,
            // (A blocker's text, what is thrown, a reply's other fields, a label, a note, a comparison.)
            r#"blockers[#blockers + 1] = {code = "NOT_MADE", text = "nothing makes it"}"#,
            r#"error("can't do that")"#,
            r#"util.fail("no such thing", {why = "nobody has it"})"#,
            r#"return {kind = "steps", describe = "building a lab", args = {}}"#,
            r#"return nil, h.round(rec, steps, "filling the lab")"#,
            r#"tell(rec, "Built the lab.")"#,
            r#"if how == "to run" then return nil end"#,
            r#"local label = "drill and chest""#,
            r#"return nil, ", ""#,
        ] {
            assert!(!says(line), "{line}");
        }
    }

    #[test]
    fn a_code_has_its_template_and_a_template_its_giver() {
        let files = |mod_line: &str, words: &str| {
            vec![
                ("job/x".to_string(), mod_line.to_string()),
                ("words/job_words".to_string(), words.to_string()),
            ]
        };
        let template = "  full = function(r) return r.n end,";
        assert!(codes(&files(r#"f({code = "full"})"#, template), &[]).is_empty());
        let bad = codes(&files(r#"f({code = "full"})"#, ""), &[]);
        assert!(bad[0].contains("no template"), "{bad:?}");
        let bad = codes(&files("", template), &[]);
        assert!(bad[0].contains("nobody gives"), "{bad:?}");
        let bad = codes(&files("", ""), &["full"]);
        assert!(bad[0].contains("take it out"), "{bad:?}");
    }
}
