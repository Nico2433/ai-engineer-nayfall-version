//! Data decides, words only tell (a part of `check`): a reason is a code and its facts, and its sentence is made from
//! them in the last place (mod/scripts/words/). What still returns a sentence, reads one, or takes either is counted in
//! `reasons.txt`, which may only shrink. And every code the mod gives has a template, a template has a giver, and the
//! codes whose sentence still stands beside them are named in `BESIDE`.
//!
//! Not seen: a sentence kept in a field and read under another name than `NAMES`', one built in a variable and then
//! returned, and a bare code string.
use crate::counted::{Of, Rule};
use crate::{R, server::root};
use std::collections::BTreeSet;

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

fn hits(file: &str, line: &str) -> Vec<&'static str> {
    if file.starts_with("words/") {
        return vec![];
    }
    // (One small word is a code already: a sentence has a space, a capital or a mark.)
    static SAID: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"\breturn (?:nil|false), *"[^"]*[^"a-z_]"#).unwrap()
    });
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
    // (A blocker's code with its reason as data beside it says nothing.)
    static BESIDE_DATA: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"\breturn (?:nil|false), *"[A-Z_]+", *\{"#).unwrap()
    });
    let line = &*BESIDE_DATA.replace_all(line, "return {");
    [("said", &SAID), ("read", &READ), ("either", &EITHER)]
        .into_iter()
        .flat_map(|(what, re)| re.find_iter(line).map(move |_| what))
        .collect()
}

pub const RULE: Rule = Rule {
    name: "data decides, words only tell",
    command: "reasons",
    list: "rust/crates/xtask/reasons.txt",
    of: Of::Mod,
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
    let bad = codes(&crate::size::scripts(&root())?, BESIDE);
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
