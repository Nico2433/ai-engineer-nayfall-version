//! How the mod's files lean on each other (a part of `check`), in three rules. Each has a list of what stands today, which may only
//! shrink:
//! - a file requires its own folder and those before it in the order of `layers.txt`;
//! - a field of a module's table is set from another folder by one file, named in `hooks.txt`: a second one replaces the first unseen;
//! - a job started outside `tool/` and `job/` says whose it is, or its end wakes the model as an order's (`starts.txt`).
use crate::lua_fields::{Mod, Token, assigned, bindings, is, name, require_at, starts as begins};
use crate::{R, server::root};
use std::collections::{BTreeMap, BTreeSet};

const LISTS: &str = "rust/crates/xtask";

/// `scripts.job.jobs` as the lists and messages have it: `job/jobs`. None for what isn't under `scripts`.
fn short(module: &str) -> Option<String> {
    Some(module.strip_prefix("scripts.")?.replace('.', "/"))
}

fn folder(file: &str) -> &str {
    file.split_once('/').map_or("", |(f, _)| f)
}

/// The lines of a list, in words; `#` starts a comment.
fn rows(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or(""))
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|w| !w.is_empty())
}

// ---- who may require whom

/// `list`: `order <folder>…` from the lowest, then `<file> <file it requires>` per exception.
fn layers(tree: &Mod, list: &str) -> Vec<String> {
    let (mut order, mut listed, mut bad) = (vec![], BTreeSet::new(), vec![]);
    for row in rows(list) {
        match row[..] {
            ["order", ..] => order = row[1..].to_vec(),
            [a, b] => {
                listed.insert((a.to_string(), b.to_string()));
            }
            _ => bad.push(format!(
                "layers.txt: `{}` is neither `order <folder>...` nor `<file> <file it requires>`",
                row.join(" ")
            )),
        }
    }
    let at = |f: &str| order.iter().position(|o| *o == f);
    let mut found = BTreeSet::new();
    for (module, x) in &tree.modules {
        let Some(file) = short(module) else { continue };
        let Some(own) = at(folder(&file)) else {
            bad.push(format!(
                "mod/scripts/{file}.lua: the folder `{}` has no place in layers.txt: put it in the `order` line, after the folders its files require",
                folder(&file)
            ));
            continue;
        };
        for i in 0..x.tokens.len() {
            let Some(asked) = require_at(&x.tokens, i).and_then(|(path, _)| short(&path)) else {
                continue;
            };
            if at(folder(&asked)).is_none_or(|a| a <= own) {
                continue;
            }
            let pair = (file.clone(), asked.clone());
            if !listed.contains(&pair) {
                let (low, high) = (folder(&file), folder(&asked));
                bad.push(format!(
                    "mod/scripts/{file}.lua:{}: requires {asked}, and `{high}` comes after `{low}` in layers.txt. Put what it needs in `{low}` or a folder before it, or let the `{high}` file call this one. (layers.txt only shrinks: a pair is changed there only when a listed file was renamed)",
                    x.tokens[i].line
                ));
            }
            found.insert(pair);
        }
    }
    for (a, b) in listed.difference(&found) {
        bad.push(format!(
            "layers.txt: `{a} {b}`: no such require goes upwards any more: take the line out"
        ));
    }
    bad
}

// ---- who sets a field of whose table

/// A field (`kinds.drive.start`) of a module's table and where a file sets it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Set {
    table: String,
    path: String,
    by: String,
    line: usize,
    /// Only says the field is there for another file to set: nil, or a function without arguments that answers one word.
    empty: bool,
}

/// The names after `at` in `a.b["c"].d`, and the token after them.
fn chain(t: &[Token], mut at: usize) -> (Vec<String>, usize) {
    let mut out = vec![];
    loop {
        if (is(t, at, ".") || is(t, at, ":"))
            && let Some(n) = name(t, at + 1)
        {
            out.push(n.to_string());
            at += 2;
        } else if is(t, at, "[") && is(t, at + 2, "]") && t[at + 1].is_text() {
            out.push(t[at + 1].text.clone());
            at += 3;
        } else {
            return (out, at);
        }
    }
}

/// The value at `at` (after `=`, or a declared function's `(`) holds the place for another file's.
fn placeholder(t: &[Token], at: usize) -> bool {
    if is(t, at, "nil") {
        return true;
    }
    let open = if is(t, at, "function") { at + 1 } else { at };
    let body = open + 2;
    is(t, open, "(")
        && is(t, open + 1, ")")
        && (is(t, body, "end") || is(t, body, "return") && is(t, body + 2, "end"))
}

/// Every field a file sets on a module's table, its own files' too.
fn sets(tree: &Mod) -> Vec<Set> {
    let mut out = vec![];
    // (`M.kinds = kinds`, where `kinds` is the facade's shared module's: one table under two names.)
    let mut same: BTreeMap<(String, String), (String, String)> = BTreeMap::new();
    for (module, x) in &tree.modules {
        let t = &x.tokens;
        let bound = bindings(t);
        // What a name stands for: a module's table, or a field of one (`local kinds = shared.kinds`).
        let mut stands: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
        for (n, table) in &tree.names[module] {
            // (A name bound again may be something else where it is used.)
            if bound.get(n.as_str()).is_none_or(|&k| k == 1) || table == module {
                stands.insert(n.clone(), (table.clone(), vec![]));
            }
        }
        for (n, path) in &x.requires {
            if tree.modules.contains_key(path) && bound.get(n.as_str()) == Some(&1) {
                stands.entry(n.clone()).or_insert((path.clone(), vec![]));
            }
        }
        for i in 0..t.len() {
            if is(t, i, "local")
                && is(t, i + 2, "=")
                && let (Some(n), Some(from)) = (name(t, i + 1), name(t, i + 3))
                && bound.get(n) == Some(&1)
                && !stands.contains_key(n)
                && let Some((table, before)) = stands.get(from).cloned()
            {
                let (path, after) = chain(t, i + 4);
                if !path.is_empty() && t.get(after).is_none_or(|x| x.first) {
                    stands.insert(n.to_string(), (table, [before, path].concat()));
                }
            }
        }
        for i in 0..t.len() {
            if i > 0 && (is(t, i - 1, ".") || is(t, i - 1, ":")) {
                continue;
            }
            let (table, before, from) = if let Some((path, after)) = require_at(t, i)
                && tree.modules.contains_key(&path)
            {
                (tree.table_of(&path).to_string(), vec![], after)
            } else if let Some((table, before)) = name(t, i).and_then(|n| stands.get(n)) {
                (table.clone(), before.clone(), i + 1)
            } else {
                continue;
            };
            let (path, after) = chain(t, from);
            let declared = i > 0 && is(t, i - 1, "function");
            if path.is_empty() || !(declared || (begins(t, i) && assigned(t, after))) {
                continue;
            }
            let path = [before, path].concat().join(".");
            if is(t, after, "=")
                && let Some((other, theirs)) = name(t, after + 1).and_then(|n| stands.get(n))
                && !theirs.is_empty()
                && t.get(after + 2).is_none_or(|x| x.first)
                && tree.facades.get(other) == Some(&table)
            {
                same.insert(
                    (table.clone(), path.clone()),
                    (other.clone(), theirs.join(".")),
                );
            }
            out.push(Set {
                table,
                path,
                by: module.clone(),
                line: t[i].line,
                empty: placeholder(t, if is(t, after, "=") { after + 1 } else { after }),
            });
        }
    }
    // Told by the name the others use for it: the facade's.
    for s in &mut out {
        for ((table, path), (other, theirs)) in &same {
            if s.table == *other
                && let Some(rest) = s.path.strip_prefix(theirs.as_str())
                && (rest.is_empty() || rest.starts_with('.'))
            {
                s.path = format!("{path}{rest}");
                s.table = table.clone();
                break;
            }
        }
    }
    out.retain_mut(|s| {
        let (Some(table), Some(by)) = (short(&s.table), short(&s.by)) else {
            return false;
        };
        (s.table, s.by) = (table, by);
        true
    });
    out.sort();
    out
}

/// One is the other or holds it: `kinds.drive` and `kinds.drive.start`.
fn overlap(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    long.strip_prefix(short)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// `list`: `<table's file>.<field> <file that sets it>` per field; more than one file stands from before the rule.
fn hooks(tree: &Mod, list: &str) -> Vec<String> {
    let mut bad = vec![];
    let mut listed: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for row in rows(list) {
        match row[0].split_once('.') {
            Some((table, field)) if row.len() > 1 => {
                let files = row[1..].iter().map(|f| f.to_string()).collect();
                if listed
                    .insert((table.to_string(), field.to_string()), files)
                    .is_some()
                {
                    bad.push(format!("hooks.txt: `{}` stands there twice", row[0]));
                }
            }
            _ => bad.push(format!(
                "hooks.txt: `{}` is not `<table's file>.<field> <file that sets it>`",
                row.join(" ")
            )),
        }
    }
    let all = sets(tree);
    let is_listed = |s: &Set| {
        listed
            .get(&(s.table.clone(), s.path.clone()))
            .is_some_and(|files| files.contains(&s.by))
    };
    let mut told = BTreeSet::new();
    let mut found: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for s in &all {
        found
            .entry((s.table.clone(), s.path.clone()))
            .or_default()
            .insert(s.by.clone());
        if folder(&s.table) == folder(&s.by) {
            continue;
        }
        if !told.insert((s.table.clone(), s.path.clone(), s.by.clone())) {
            continue;
        }
        let at = format!("mod/scripts/{}.lua:{}", s.by, s.line);
        // (What holds it on its own table, `M.kinds = {}`, is not another setter of it.)
        let other = all.iter().find(|o| {
            o.table == s.table
                && o.by != s.by
                && overlap(&o.path, &s.path)
                && (folder(&o.table) != folder(&o.by) || (o.path.len() >= s.path.len() && !o.empty))
                && !(is_listed(o) && is_listed(s))
        });
        if let Some(o) = other {
            bad.push(format!(
                "{at}: sets `{}` of {}, and mod/scripts/{}.lua:{} sets `{}`: the one loaded later replaces the other unseen. Change it in the file that has it, with an argument for what differs",
                s.path, s.table, o.by, o.line, o.path
            ));
        } else if !is_listed(s) {
            bad.push(format!(
                "{at}: sets `{}` of {}, a table of another folder. Call the function with what it needs as an argument, or require the file that has it. (hooks.txt only shrinks; a job kind in a file of its own is the one thing added there: `{}.{} {}`)",
                s.path, s.table, s.table, s.path, s.by
            ));
        }
    }
    for ((table, field), files) in &listed {
        let now = found.get(&(table.clone(), field.clone()));
        for file in files {
            if now.is_none_or(|f| !f.contains(file)) {
                bad.push(format!(
                    "hooks.txt: `{table}.{field}`: {file} doesn't set it any more: take that file out, or the line when it has no other"
                ));
            }
        }
    }
    bad
}

// ---- whose job it is

/// Every `jobs.start` outside `tool/` and `job/`: file, line, and whether it says whose job it is.
fn job_starts(tree: &Mod) -> Vec<(String, usize, bool)> {
    let mut out = vec![];
    for (module, x) in &tree.modules {
        let Some(file) = short(module) else { continue };
        if ["tool", "job"].contains(&folder(&file)) {
            continue;
        }
        let t = &x.tokens;
        let required = |n: &str| {
            let table = tree.names[module].get(n);
            table.is_some_and(|table| table == "scripts.job.jobs")
        };
        // (And under a name it was given from there, `local j = jobs`. What stays open: handed to a function, or kept in a table.)
        let mut others: Vec<&str> = vec![];
        for i in 0..t.len() {
            if is(t, i, "local")
                && is(t, i + 2, "=")
                && let (Some(new), Some(old)) = (name(t, i + 1), name(t, i + 3))
                && (required(old) || others.contains(&old))
                && !is(t, i + 4, ".")
            {
                others.push(new);
            }
            let jobs = name(t, i).is_some_and(|n| required(n) || others.contains(&n));
            if !(jobs && is(t, i + 1, ".") && is(t, i + 2, "start")) {
                continue;
            }
            // `jobs.start(rec, kind, args, whose)` or `pcall(jobs.start, rec, kind, args, whose)`; else it is handed on by name.
            let from = if is(t, i + 3, "(") || is(t, i + 3, ",") {
                i + 4
            } else {
                out.push((file.clone(), t[i].line, false));
                continue;
            };
            let (mut depth, mut commas, mut says, mut k) = (0, 0, false, from);
            while k < t.len() && !(depth == 0 && is(t, k, ")")) {
                let opens = ["(", "{", "[", "function", "do", "then", "repeat"];
                let closes = [")", "}", "]", "end", "until", "elseif"];
                if opens.iter().any(|w| is(t, k, w)) {
                    depth += 1;
                } else if closes.iter().any(|w| is(t, k, w)) {
                    depth -= 1;
                } else if depth == 0 && is(t, k, ",") {
                    commas += 1;
                }
                // (In the arguments' own table.)
                says |= depth == 1
                    && ["defense", "quiet"].iter().any(|w| is(t, k, w))
                    && is(t, k + 1, "=");
                k += 1;
            }
            out.push((file.clone(), t[i].line, says || commas >= 3));
        }
    }
    out
}

/// `list`: `<how many> <file>` per file with starts that don't say it.
fn starts(tree: &Mod, list: &str) -> Vec<String> {
    let mut bad = vec![];
    let mut listed = BTreeMap::new();
    for row in rows(list) {
        match (row.len(), row[0].parse::<usize>()) {
            (2, Ok(n)) => {
                listed.insert(row[1].to_string(), n);
            }
            _ => bad.push(format!(
                "starts.txt: `{}` is not `<how many> <file>`",
                row.join(" ")
            )),
        }
    }
    let mut found: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (file, line, says) in job_starts(tree) {
        if !says {
            found.entry(file).or_default().push(line);
        }
    }
    for (file, lines) in &found {
        let allowed = listed.get(file).copied().unwrap_or(0);
        if lines.len() > allowed {
            let at: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            bad.push(format!(
                "mod/scripts/{file}.lua:{}: {} jobs.start without saying whose job it is ({allowed} allowed by starts.txt): its end wakes the model as an order's. Give the fourth argument (as auto/autopilot_keep.lua does), or `defense =` or `quiet =` in its arguments",
                at.join(", "),
                lines.len()
            ));
        }
    }
    for (file, &was) in &listed {
        let now = found.get(file).map_or(0, Vec::len);
        if now < was {
            bad.push(format!(
                "starts.txt: {file} has {now} now, not {was}: {}",
                if now == 0 {
                    "take the line out"
                } else {
                    "lower its number"
                }
            ));
        }
    }
    bad
}

pub fn check() -> R<()> {
    println!("==> layers, hooks and whose job it is");
    let repo = root();
    let mut files = vec![];
    crate::check::files_under(&repo.join("mod"), "lua", &mut files);
    let read =
        |p: &std::path::Path| crate::disk::text(p).map_err(|e| format!("{}: {e}", p.display()));
    let mut sources = vec![];
    for f in files {
        let shown = f.strip_prefix(repo.join("mod")).unwrap_or(&f);
        let module = shown.with_extension("").display().to_string();
        sources.push((module.replace(['/', '\\'], "."), read(&f)?));
    }
    let tree = Mod::read(&sources);
    let list = |name: &str| read(&repo.join(LISTS).join(name));
    let mut bad = layers(&tree, &list("layers.txt")?);
    bad.extend(hooks(&tree, &list("hooks.txt")?));
    bad.extend(starts(&tree, &list("starts.txt")?));
    for name in ["layers.txt", "hooks.txt"] {
        bad.extend(crate::kept::reasonless(name, &list(name)?));
    }
    if !bad.is_empty() {
        return Err(format!(
            "layers, hooks and jobs: {} problem(s); the lists are in {LISTS}/\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    layers, hooks and whose job it is: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Mod, hooks, layers, starts};

    const ORDER: &str = "order core job combat auto\n";

    fn tree(files: &[(&str, &str)]) -> Mod {
        let files: Vec<(String, String)> = files
            .iter()
            .map(|(f, src)| (format!("scripts.{}", f.replace('/', ".")), src.to_string()))
            .collect();
        Mod::read(&files)
    }

    /// One problem, with these words in it.
    fn one(bad: Vec<String>, words: &[&str]) {
        assert_eq!(bad.len(), 1, "{bad:#?}");
        for w in words {
            assert!(bad[0].contains(w), "no `{w}` in: {}", bad[0]);
        }
    }

    #[test]
    fn a_require_goes_to_its_own_folder_or_one_before_it() {
        let fine = tree(&[
            ("core/a", "return {}"),
            (
                "core/b",
                "local a = require(\"scripts.core.a\") -- require(\"scripts.auto.c\")\nreturn {a = a}",
            ),
            ("auto/c", "require(\"scripts.core.b\")\nreturn {}"),
        ]);
        assert!(layers(&fine, ORDER).is_empty());
        let up = tree(&[
            ("core/a", "\nrequire(\"scripts.auto.c\")\nreturn {}"),
            ("auto/c", "return {}"),
        ]);
        let told = [
            "mod/scripts/core/a.lua:2: requires auto/c",
            "Put what it needs in `core`",
        ];
        one(layers(&up, ORDER), &told);
        let listed = format!("{ORDER}# why\ncore/a auto/c # today\n");
        assert!(layers(&up, &listed).is_empty());
        one(
            layers(&fine, &listed),
            &["`core/a auto/c`", "take the line out"],
        );
        one(
            layers(&tree(&[("new/a", "return {}")]), ORDER),
            &["`new` has no place", "`order` line"],
        );
        one(layers(&fine, &format!("{ORDER}core/a\n")), &["neither"]);
    }

    /// Jobs as the mod has them: a shared module, the facade made of it, a kind in a file of its own.
    const SHARED: (&str, &str) = ("job/shared", "return {facade = {}, kinds = {}}");
    const JOBS: (&str, &str) = (
        "job/jobs",
        "local shared = require(\"scripts.job.shared\")\nlocal M = shared.facade\nlocal kinds = shared.kinds\nkinds.walk = {}\nM.kinds = kinds\nM.on_end = nil\nfunction M.stop(rec) return rec end\nreturn M",
    );
    const DRIVE: (&str, &str) = (
        "combat/drive",
        "local jobs = require(\"scripts.job.jobs\")\nlocal function f(jobs2) jobs2.x = 1 end\njobs.kinds.drive = {start = f}\nreturn {}",
    );

    #[test]
    fn a_field_set_from_another_folder_has_one_setter() {
        let list = "job/jobs.kinds.drive combat/drive\n";
        assert!(hooks(&tree(&[SHARED, JOBS, DRIVE]), list).is_empty());
        one(
            hooks(&tree(&[SHARED, JOBS, DRIVE]), ""),
            &[
                "combat/drive.lua:3: sets `kinds.drive` of job/jobs",
                "`job/jobs.kinds.drive combat/drive`",
            ],
        );
        one(
            hooks(&tree(&[SHARED, JOBS]), list),
            &["combat/drive doesn't set it any more"],
        );
        // The start of another file's kind; a kind and a function the lower folder has itself.
        for (src, words) in [
            (
                "jobs.kinds.drive.start = function() end",
                [
                    "`kinds.drive.start`",
                    "combat/drive.lua:3 sets `kinds.drive`",
                ],
            ),
            (
                "jobs.kinds[\"walk\"] = {}",
                ["`kinds.walk`", "job/jobs.lua:4 sets `kinds.walk`"],
            ),
            (
                "function jobs.stop() end",
                ["`stop`", "job/jobs.lua:7 sets `stop`"],
            ),
        ] {
            let src = format!("local jobs = require(\"scripts.job.jobs\")\n{src}\nreturn {{}}");
            let bad = hooks(&tree(&[SHARED, JOBS, DRIVE, ("auto/x", &src)]), list);
            let of: Vec<_> = bad
                .iter()
                .filter(|b| b.contains("auto/x.lua:2: sets"))
                .collect();
            assert_eq!(of.len(), 1, "{bad:#?}");
            for w in words.iter().chain(&["Change it in the file that has it"]) {
                assert!(of[0].contains(w), "no `{w}` in: {}", of[0]);
            }
        }
    }

    #[test]
    fn a_place_held_for_a_hook_and_what_is_no_module_pass() {
        let auto = "local jobs = require(\"scripts.job.jobs\")\njobs.on_end = function(rec) rec.job = nil end\nlocal function f(rec) local kinds = rec.kinds kinds.x = jobs.kinds.walk end\nreturn {f = f}";
        let mine = tree(&[SHARED, JOBS, ("auto/x", auto)]);
        assert!(hooks(&mine, "job/jobs.on_end auto/x\n").is_empty());
        // Two files listed together stand; a third doesn't.
        let sets = "local jobs = require(\"scripts.job.jobs\")\njobs.on_end = 1\nreturn {}";
        let two = tree(&[SHARED, JOBS, ("auto/x", sets), ("auto/y", sets)]);
        assert!(hooks(&two, "job/jobs.on_end auto/x auto/y\n").is_empty());
        assert_eq!(hooks(&two, "job/jobs.on_end auto/x\n").len(), 2);
        assert_eq!(
            hooks(&mine, "job/jobs.on_end auto/x\njob/jobs.on_end auto/x\n").len(),
            1
        );
    }

    #[test]
    fn a_job_started_by_itself_says_whose_it_is() {
        let start = |f: &str, call: &str| {
            let src = format!("local jobs = require(\"scripts.job.jobs\")\n{call}\nreturn {{}}");
            tree(&[SHARED, JOBS, (f, &src)])
        };
        for call in [
            "jobs.start(rec, \"steps\", {steps = {a(1, 2), b}}, {what = \"x\"})",
            "pcall(jobs.start, rec, action.kind, action.args, info)",
            "jobs.start(rec, \"steps\", {steps = s,\n  defense = \"arm\"})",
            "jobs.start(rec, \"steps\", {quiet = true})",
        ] {
            assert!(starts(&start("auto/x", call), "").is_empty(), "{call}");
        }
        for call in [
            "jobs.start(rec, \"steps\", {steps = {a, b, c, d}})",
            "pcall(jobs.start, rec, f(1, 2, 3), args)",
            "local go = jobs.start",
            "local j = jobs\nj.start(rec, \"walk\", {})",
        ] {
            let at = format!("mod/scripts/auto/x.lua:{}:", call.lines().count() + 1);
            one(
                starts(&start("auto/x", call), ""),
                &[&at, "Give the fourth argument"],
            );
            assert!(starts(&start("auto/x", call), "1 auto/x\n").is_empty());
            assert!(starts(&start("job/x", call), "").is_empty());
        }
        let none = start("auto/x", "");
        one(starts(&none, "1 auto/x\n"), &["take the line out"]);
    }
}
