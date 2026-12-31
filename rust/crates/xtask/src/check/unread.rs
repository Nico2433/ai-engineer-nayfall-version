//! "Not read yet" is never "none" (a part of `check`): while the base isn't looked through, supply answers with what shows so far
//! and says so beside it. A call that doesn't take that second word is counted in `unread.txt`, each line with why it stays, and
//! the list may only shrink: nothing here adds a line. A name bound and never read is another rule's (`unused`).
//!
//! What takes the word: a third name (`count`, `so_far`, `plan`, a take that may be a part: its options not written out, or with
//! `part`), a second (`have`, at its own call or at each call of what it gives), `.state` (`where`, `supplies`), a test of what
//! came back (`find`). Not seen: a function handed on uncalled and called under another name, and a wrapper of one's own,
//! whose own call is taken for read where it passes the word on in names of its own.
use crate::{R, server::root};
use std::collections::BTreeMap;

const LIST: &str = "rust/crates/xtask/unread.txt";
/// How far below a call its answer is looked for.
const NEAR: usize = 25;

/// The calls of `text` (file `file`, under mod/scripts) that drop "not read yet": `<receiver>.<name>` and the line.
fn drops(file: &str, text: &str) -> Vec<(String, usize)> {
    static CALL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"\b(supply|supply_job|base_supply|jobs|defense|M|P)\.(have|count|so_far|where|supplies|plan|find|take_steps|fetch_steps)\(",
        )
        .unwrap()
    });
    let engine = file.starts_with("job/supply");
    let lines = crate::text_views::lua_lines(text);
    let mut out = vec![];
    for (i, line) in lines.iter().enumerate() {
        if line.starts_with("function ") || line.starts_with("local function ") {
            continue;
        }
        for found in CALL.captures_iter(line) {
            let (from, name) = (&found[1], &found[2]);
            let asks = match from {
                "supply" | "supply_job" => true,
                "base_supply" => name == "have",
                "jobs" => name == "have",
                "defense" => name == "supplies",
                _ => {
                    name == "fetch_steps"
                        || engine && name != "supplies"
                        || name == "supplies" && file.starts_with("combat/")
                }
            };
            let at = found.get(0).map_or(0, |m| m.start());
            if asks && !taken(&lines, i, at, name) {
                out.push((format!("{from}.{name}"), i + 1));
            }
        }
    }
    out
}

/// The statement that starts on line `i`: on to where its brackets close.
fn statement(lines: &[String], i: usize) -> String {
    let (mut all, mut open) = (String::new(), 0i32);
    for line in lines.iter().skip(i).take(8) {
        all.push_str(line);
        for c in line.chars() {
            open += match c {
                '(' | '{' => 1,
                ')' | '}' => -1,
                _ => 0,
            };
        }
        if open <= 0 {
            break;
        }
    }
    all
}

/// The names the call at `at` of `line` is assigned to.
fn names(line: &str, at: usize) -> Vec<&str> {
    // (`x=supply...` and `x=x or supply...` alike: what stands left of the first `=`.)
    let before = line[..at].split_once('=').map_or("", |(left, _)| left);
    let before = before.rsplit([' ', ')']).next().unwrap_or("");
    before.split(',').filter(|n| !n.is_empty()).collect()
}

fn read(name: Option<&&str>) -> bool {
    name.is_some_and(|n| !n.starts_with('_'))
}

/// Whether the call of `name` at `at` of line `i` takes what says the base isn't read.
fn taken(lines: &[String], i: usize, at: usize, name: &str) -> bool {
    let line = &lines[i];
    let whole = statement(lines, i);
    let got = names(line, at);
    let below = || lines.iter().skip(i).take(NEAR);
    let uses = |what: String| below().any(|l| l.contains(&what));
    match name {
        "count" | "so_far" | "plan" => read(got.get(2)),
        "take_steps" | "fetch_steps" => {
            // (Options written out without `part`: it raises rather than answer with a part.)
            let call = &whole[at..];
            call.contains("{row=") && !call.contains("part=") || read(got.get(2))
        }
        "where" | "supplies" => got.first().is_some_and(|v| uses(format!("{v}.state"))),
        "find" => got
            .first()
            .is_some_and(|v| uses(format!("{v}==\"scanning\"")) || uses(format!("type({v})"))),
        _ => {
            // `have(rec,row)` gives the function that answers; `have(rec,row)(item)` asks it at once.
            if whole[at..].contains(")(") {
                return read(got.get(1));
            }
            let Some(of) = got.first() else {
                return false;
            };
            let asked = regex::Regex::new(&format!(r"(^|[^\w.]){}\(", regex::escape(of)));
            let Ok(asked) = asked else { return false };
            let mut calls = below()
                .skip(1)
                .flat_map(|l| asked.find_iter(l).map(move |m| (l, m)))
                .peekable();
            calls.peek().is_some()
                && calls.all(|(l, m)| {
                    let start = m.start() + usize::from(!l[m.start()..].starts_with(of));
                    read(names(l, start).get(1))
                })
        }
    }
}

pub fn check() -> R<()> {
    let root = root();
    let mut found: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (file, text) in crate::size::scripts(&root)? {
        for (call, line) in drops(&file, &text) {
            found.entry((file.clone(), call)).or_default().push(line);
        }
    }
    let list = std::fs::read_to_string(root.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let mut bad = vec![];
    for line in list
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let mut part = line.splitn(4, ' ');
        let (file, call) = (part.next().unwrap_or(""), part.next().unwrap_or(""));
        let count: usize = part.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let why = part.next().unwrap_or("");
        if !why.starts_with("stays, because ") && !why.starts_with("open: ") {
            bad.push(format!(
                "{LIST}: `{file} {call}` says neither \"stays, because ...\" nor \"open: ...\""
            ));
        }
        let now = found
            .remove(&(file.to_string(), call.to_string()))
            .unwrap_or_default();
        let (at, now) = (format!("{now:?}"), now.len());
        if now != count {
            bad.push(format!(
                "{file}: {now} calls of {call} (lines {at}) drop \"not read yet\", {LIST} says {count}: {}",
                if now > count {
                    "take what says the base isn't read and act on it"
                } else {
                    "lower the line, or take it out"
                }
            ));
        }
    }
    for ((file, call), at) in found {
        let n = at.len();
        bad.push(format!(
            "{file}: {n} call(s) of {call} (lines {at:?}) drop \"not read yet\": it is never \"none\"; take what says so and act on it"
        ));
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "unread: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::drops;

    #[test]
    fn a_wait_dropped_is_seen_and_a_wait_read_is_not() {
        let dropped = "local n = supply.have(rec, \"build\")(item)\n\
             local left = M.fetch_steps(rec, item, 1, nil, {row = \"build\",\n part = true})\n\
             local of = jobs.have(rec, \"build\")\nlocal k = of(item, 1)\n\
             local a = supply.where(rec, {})\nreturn a.lines\n";
        let calls: Vec<String> = drops("x", dropped).into_iter().map(|d| d.0).collect();
        assert_eq!(
            calls,
            ["supply.have", "M.fetch_steps", "jobs.have", "supply.where"]
        );
        let taken = "local n, unread = supply.have(rec, \"build\")(item)\n\
             local left, _, looking = M.fetch_steps(rec, item, 1, nil, {row = \"build\", part = true})\n\
             supply.take_steps(rec, item, 1, steps, {row = \"gear\"})\n\
             local of = jobs.have(rec, \"build\")\nlocal k, more = of(item, 1)\n\
             local a = supply.where(rec, {})\nif a.state == \"wait\" then return end\n";
        assert_eq!(drops("x", taken), vec![]);
    }
}
