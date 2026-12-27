//! The names on an engineer's job that are read without knowing its kind (a part of `check`). A job is one table whatever its
//! kind, so two kinds that keep different things under one name stop the game where something reads it for any job: a number
//! under `stock`, where an order keeps a table, did (f1ab2703b). `job_fields.txt` says each name's type and the files that write
//! it. Refused: another writer until it is on the line, a literal of another type, and `rec.job.<name>` with no line.
//!
//! A write is `x.name =` where `x` is one of `JOBS`, or a key of a table that is a job (it has a `describe`, or goes into one of
//! those). In production/ and knowledge/ a `job` is a planning one: there only what goes through `rec.job` counts.
//! Not seen: a job under another variable's name, `job[key] =`, the type of anything but a literal, and a function that reads a
//! name of whatever job it is handed: give that name its line.
use crate::lua_fields::{Kind, Token, assigned, is, name, starts, tokens};
use crate::{R, server::root};
use std::collections::{BTreeMap, BTreeSet};

const LIST: &str = "rust/crates/xtask/job_fields.txt";
/// Where the mod's own words that stand for a prototype's name are.
const WORDS: &str = "core/gone";

/// What a variable or a field that holds a job is called.
const JOBS: [&str; 12] = [
    "job",
    "held_order",
    "order",
    "sub",
    "current",
    "making",
    "gather",
    "waiting",
    "arming",
    "holder",
    "replaced",
    "dropped",
];
/// Whether `file` calls a job `var`: an `order` is one only where orders wait for their drills (job/), elsewhere it is the craft
/// queue's or a standing one of the memory's.
fn holds(file: &str, var: &str) -> bool {
    JOBS.contains(&var) && (var != "order" || file.starts_with("job/"))
}

/// What an engineer's record is called.
const RECORDS: [&str; 6] = ["rec", "r", "other", "record", "worker", "engineer"];
const PLANNING: [&str; 2] = ["production/", "knowledge/"];
/// `name`: a prototype's name, or one of the mod's own words for one. `any`: held by its writers alone.
const TYPES: [&str; 6] = ["table", "number", "text", "flag", "name", "any"];

/// A value that says what it is where it is written.
#[derive(Debug, PartialEq)]
enum Lit {
    Table,
    Number,
    /// Empty for one put together.
    Text(String),
    Flag,
}

impl Lit {
    fn fits(&self, kind: &str) -> bool {
        match self {
            Lit::Table => ["table", "any"].contains(&kind),
            Lit::Number => ["number", "any"].contains(&kind),
            Lit::Text(_) => ["text", "name", "any"].contains(&kind),
            Lit::Flag => ["flag", "any"].contains(&kind),
        }
    }

    fn said(&self) -> &'static str {
        match self {
            Lit::Table => "a table",
            Lit::Number => "a number",
            Lit::Text(_) => "a text",
            Lit::Flag => "true or false",
        }
    }
}

fn literal(t: &[Token], v: usize) -> Option<Lit> {
    if is(t, v, "{") {
        return Some(Lit::Table);
    }
    let one = t.get(v)?;
    // (More of the expression after it: then it isn't the value.)
    let alone = ![
        "+", "-", "*", "/", "%", "^", "..", "==", "~=", "<", ">", "<=", ">=", "and", "or",
    ]
    .iter()
    .any(|o| is(t, v + 1, o));
    match (&one.kind, one.text.as_str()) {
        (Kind::Str, _) if is(t, v + 1, "..") => Some(Lit::Text(String::new())),
        (Kind::Str, text) if alone => Some(Lit::Text(text.to_string())),
        (Kind::Name, "true" | "false") if alone => Some(Lit::Flag),
        (Kind::Name, word) if alone && word.starts_with(|c: char| c.is_ascii_digit()) => {
            Some(Lit::Number)
        }
        _ => None,
    }
}

/// Where the bracket that closes at `close` opens, or the one that opens at `open` closes.
fn matching(t: &[Token], at: usize, open: &str, close: &str, back: bool) -> Option<usize> {
    let mut depth = 0;
    let mut i = at;
    loop {
        if is(t, i, open) {
            depth += 1;
        } else if is(t, i, close) {
            depth -= 1;
        }
        if depth == 0 {
            return Some(i);
        }
        i = if back { i.checked_sub(1)? } else { i + 1 };
        if i >= t.len() {
            return None;
        }
    }
}

/// The first token of the chain (`a.b[c].d`) that ends at `i`.
fn chain_start(t: &[Token], mut i: usize) -> usize {
    loop {
        if i >= 2 && is(t, i - 1, ".") && name(t, i - 2).is_some() {
            i -= 2;
        } else if i >= 2 && is(t, i - 1, ".") && is(t, i - 2, "]") {
            let Some(open) = matching(t, i - 2, "[", "]", true) else {
                return i;
            };
            i = open.saturating_sub(1);
        } else {
            return i;
        }
    }
}

/// Whether the name at `k` is a field of what an engineer is at, by way of its record: `rec.job.x`, `engineers[id].job.x`.
fn by_record(t: &[Token], k: usize) -> bool {
    if !(k >= 4 && is(t, k - 1, ".") && is(t, k - 3, ".")) {
        return false;
    }
    if !matches!(name(t, k - 2), Some("job" | "held_order")) {
        return false;
    }
    if is(t, k - 4, "]") {
        return matching(t, k - 4, "[", "]", true)
            .is_some_and(|open| open >= 1 && name(t, open - 1) == Some("engineers"));
    }
    name(t, k - 4).is_some_and(|r| RECORDS.contains(&r))
}

/// (name, line, the literal if it is one)
type Write = (String, usize, Option<Lit>);

/// `x.name = v`, alone or in `a, x.name = u, v`.
fn set_at(t: &[Token], k: usize) -> Option<Write> {
    let start = chain_start(t, k);
    if !(assigned(t, k + 1) && starts(t, start)) {
        return None;
    }
    // (How many are set before it on the line: its value is as far along.)
    let (mut before, mut i) = (0, start);
    while i >= 2 && is(t, i - 1, ",") && name(t, i - 2).is_some() {
        i = chain_start(t, i - 2);
        before += 1;
    }
    let mut v = (k + 1..t.len()).find(|&i| is(t, i, "="))? + 1;
    let mut depth = 0;
    while before > 0 && v < t.len() {
        if ["(", "{", "["].iter().any(|b| is(t, v, b)) {
            depth += 1;
        } else if [")", "}", "]"].iter().any(|b| is(t, v, b)) {
            depth -= 1;
        } else if depth == 0 && is(t, v, ",") {
            before -= 1;
        }
        v += 1;
    }
    let lit = if before == 0 { literal(t, v) } else { None };
    Some((t[k].text.clone(), t[k].line, lit))
}

/// The keys of the table that opens at `open` in `file`, when it is a job.
fn job_keys(file: &str, t: &[Token], open: usize) -> Vec<Write> {
    let Some(close) = matching(t, open, "{", "}", false) else {
        return vec![];
    };
    let (mut keys, mut depth) = (vec![], 0);
    for i in open + 1..close {
        if ["(", "{", "["].iter().any(|b| is(t, i, b)) {
            depth += 1;
        } else if [")", "}", "]"].iter().any(|b| is(t, i, b)) {
            depth -= 1;
        } else if depth == 0
            && is(t, i + 1, "=")
            && (i == open + 1 || is(t, i - 1, ",") || is(t, i - 1, ";"))
            && let Some(key) = name(t, i)
        {
            keys.push((key.to_string(), t[i].line, literal(t, i + 2)));
        }
    }
    // (`x = {` of an assignment, not a key of another table: `{…, arming = {`.)
    let goes_into =
        open >= 2 && is(t, open - 1, "=") && name(t, open - 2).is_some_and(|n| holds(file, n)) && {
            let start = chain_start(t, open - 2);
            !(start >= 1 && ["{", ",", ";"].iter().any(|s| is(t, start - 1, s)))
        };
    // (With `args` it is what is asked for, not the job.)
    let has = |what: &str| keys.iter().any(|(k, ..)| k == what);
    if goes_into || has("describe") && !has("args") {
        keys
    } else {
        vec![]
    }
}

/// The writes of a job's names in a file, and the names it asks for through a record: (name, line).
fn seen(file: &str, src: &str) -> (Vec<Write>, Vec<(String, usize)>) {
    let t = tokens(src);
    let planning = PLANNING.iter().any(|p| file.starts_with(p));
    let (mut writes, mut asked) = (vec![], vec![]);
    for k in 0..t.len() {
        if is(&t, k, "{") && !planning {
            writes.extend(job_keys(file, &t, k));
        }
        if !(k >= 2 && is(&t, k - 1, ".") && name(&t, k).is_some()) {
            continue;
        }
        let through = by_record(&t, k);
        if through && !is(&t, k, "kind") {
            asked.push((t[k].text.clone(), t[k].line));
        }
        let held = name(&t, k - 2).is_some_and(|n| holds(file, n));
        if held && (through || !planning) {
            writes.extend(set_at(&t, k));
        }
    }
    (writes, asked)
}

/// The words of `OWN_WORDS` in core/gone.lua.
fn own_words(text: &str) -> BTreeSet<String> {
    let inside = crate::js_regex!(r"(?m)^local OWN_WORDS = \{(.*)\}").captures(text);
    let inside = inside.map_or("", |c| c.get(1).map_or("", |m| m.as_str()));
    crate::js_regex!(r#"\["([^"]+)"\]|(\w+) = true"#)
        .captures_iter(inside)
        .filter_map(|c| c.get(1).or(c.get(2)))
        .map(|m| m.as_str().to_string())
        .collect()
}

/// name -> (type, writers; `*` for a name every kind writes, whose type alone is held)
type List = BTreeMap<String, (String, BTreeSet<String>)>;

fn listed(text: &str) -> (List, Vec<String>) {
    let (mut list, mut bad) = (List::new(), vec![]);
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        match (words.next(), words.next()) {
            (Some(field), Some(kind)) if TYPES.contains(&kind) => {
                let writers = words.map(str::to_string).collect();
                if list
                    .insert(field.to_string(), (kind.to_string(), writers))
                    .is_some()
                {
                    bad.push(format!("{LIST}: {field} has two lines"));
                }
            }
            _ => bad.push(format!(
                "{LIST}: not `<name> <{}> <file>...`: {line}",
                TYPES.join("|")
            )),
        }
    }
    (list, bad)
}

/// What is wrong in `files` ((path under mod/scripts without `.lua`, text)) against the list.
fn problems(files: &[(String, String)], text: &str) -> Vec<String> {
    let (list, mut bad) = listed(text);
    let words = files.iter().find(|(f, _)| f == WORDS);
    let words = words.map_or_else(BTreeSet::new, |(_, t)| own_words(t));
    let mut wrote: BTreeSet<(String, &str)> = BTreeSet::new();
    let mut through: BTreeSet<String> = BTreeSet::new();
    for (file, src) in files {
        let (writes, asked) = seen(file, src);
        let at = |line: usize| format!("mod/scripts/{file}.lua:{line}");
        for (field, line) in asked {
            through.insert(field.clone());
            if !list.contains_key(&field) {
                bad.push(format!(
                    "{}: `{field}` is asked of whatever an engineer is at: give the name its line in {LIST}",
                    at(line)
                ));
            }
        }
        for (field, line, lit) in writes {
            let Some((kind, writers)) = list.get(&field) else {
                continue;
            };
            if !writers.contains(file)
                && !writers.contains("*")
                && !wrote.contains(&(field.clone(), file.as_str()))
            {
                bad.push(format!(
                    "{}: writes a job's `{field}`, a {kind} read for jobs of any kind, and {LIST} doesn't have {file} among its writers: keep the same thing there or take another name, then add the file",
                    at(line)
                ));
            }
            wrote.insert((field.clone(), file));
            match lit {
                Some(lit) if !lit.fits(kind) => bad.push(format!(
                    "{}: a job's `{field}` is a {kind} ({LIST}), written here as {}",
                    at(line),
                    lit.said()
                )),
                Some(Lit::Text(t)) if kind == "name" && t.contains(' ') && !words.contains(&t) => bad.push(format!(
                    "{}: a job's `{field}` is read as a prototype's name: words of the mod's own under it go in OWN_WORDS ({WORDS}.lua)",
                    at(line)
                )),
                _ => {}
            }
        }
    }
    for (field, (_, writers)) in &list {
        // (One written only as `job[place]` stays while a record is asked for it.)
        if writers.is_empty() && !through.contains(field) {
            bad.push(format!("{LIST}: {field}: no writer: take the line out"));
        }
        for file in writers.iter().filter(|f| *f != "*") {
            if !wrote.contains(&(field.clone(), file.as_str())) {
                bad.push(format!(
                    "{LIST}: {field}: {file} doesn't write it any more: take it off the line"
                ));
            }
        }
    }
    bad
}

pub fn check() -> R<()> {
    println!("==> a job's shared names");
    let repo = root();
    let files = crate::size::scripts(&repo)?;
    let list = crate::disk::text(&repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let bad = problems(&files, &list);
    if !bad.is_empty() {
        return Err(format!(
            "a job's shared names: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    a job's shared names: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &str, src: &str, list: &str) -> Vec<String> {
        let files = [
            (
                "core/gone".to_string(),
                "local OWN_WORDS = {mall = true, [\"ghost buildings\"] = true}\n".to_string(),
            ),
            (file.to_string(), src.to_string()),
        ];
        problems(&files, list)
    }

    #[test]
    fn a_new_writer_of_a_shared_name_is_refused() {
        // (The crash: an order keeps a table under `stock`, and a clear on foot counted its rounds there.)
        let list = "stock table job/jobs_chests\n";
        let order = "job.stock = {item = item}\n";
        assert!(found("job/jobs_chests", order, list).is_empty());
        let bad = found(
            "combat/clear_stages",
            "job.stock = stock(rec, job)\n",
            "stock table combat/x\n",
        );
        assert!(
            bad[0].contains("clear_stages.lua:1") && bad[0].contains("`stock`"),
            "{bad:?}"
        );
        let both = format!("{order}job.stock = 40\n");
        let bad = found("job/jobs_chests", &both, list);
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].contains(":2") && bad[0].contains("written here as a number"));
    }

    #[test]
    fn what_is_and_isnt_a_write_of_a_job() {
        let list = "walk table job/x\ndone number job/x\n";
        for write in [
            "job.walk = nil",
            "a.b, job.walk = 1, nil",
            "if x then job.current.walk = {} end",
            "rec.job.done = 2",
            "storage.engineers[id].job.done = 2",
            "return {describe = \"a\", done = 0}",
            "local sub = {walk = {}}",
        ] {
            assert!(
                found("job/x", write, "walk table job/y\ndone number job/y\n")
                    .iter()
                    .any(|b| b.contains("job/x")),
                "{write}"
            );
            assert!(
                found("job/x", write, list)
                    .iter()
                    .all(|b| !b.contains("lua:")),
                "{write}"
            );
        }
        for not in [
            "local n = job.done",
            "if job.walk == nil then end",
            "local t = {x = job.done, y = 1}",
            "job.walk.path = 1",
            "return {done = 1}",
            "return {describe = \"a\", args = {}, done = 1}",
            "local by = {\n  arming = {done = 1},\n}",
            "stack.done = 1",
        ] {
            assert_eq!(
                seen("job/x", not)
                    .0
                    .iter()
                    .filter(|w| w.0 == "walk" || w.0 == "done")
                    .count(),
                0,
                "{not}"
            );
        }
        // (A planning file's `job` is its own; through the record it is the engineer's.)
        assert!(
            seen("production/x", "job.done = 1 return {describe = \"a\"}")
                .0
                .is_empty()
        );
        assert_eq!(seen("production/x", "rec.job.done = 1").0.len(), 1);
    }

    #[test]
    fn a_literal_holds_the_type() {
        let list = "item name job/x\ncount number job/x\nwalk table job/x\nquiet flag job/x\n";
        for right in [
            "job.item = \"iron-plate\"",
            "job.item = \"ghost buildings\"",
            "job.item = args.item",
            "job.count = 3 job.quiet = true",
            "job.count = n or \"all\"",
            "job.walk, job.count = nil, 2",
        ] {
            assert!(
                found("job/x", right, list)
                    .iter()
                    .all(|b| !b.contains("lua:")),
                "{right}"
            );
        }
        for (wrong, said) in [
            ("job.count = \"all\"", "a text"),
            ("job.walk = true", "true or false"),
            ("job.count, job.walk = 1, 2", "a number"),
            ("local order = {item = \"some words\"}", "OWN_WORDS"),
        ] {
            let bad = found("job/x", wrong, list);
            assert!(bad.iter().any(|b| b.contains(said)), "{wrong}: {bad:?}");
        }
    }

    #[test]
    fn a_name_asked_of_any_job_has_its_line_and_the_list_has_no_stale_one() {
        let bad = found(
            "ui/x",
            "local h = rec.job and rec.job.hint local k = rec.job.kind",
            "",
        );
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].contains("`hint`"));
        assert!(found("job/x", "job.walk = {}", "walk table *\n").is_empty());
        assert!(found("job/x", "local a = rec.job.aside", "aside table\n").is_empty());
        assert!(found("crew/x", "order.walk = 1", "").is_empty());
        let bad = found(
            "job/x",
            "job.walk = nil",
            "walk table job/x job/gone\nold text\n",
        );
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(bad[0].contains("no writer") || bad[1].contains("no writer"));
    }
}
