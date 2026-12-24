//! Who writes what the mod keeps in the save (a part of `check`). `mod/scripts/core/kept.lua` lists every key of `storage` with its owner,
//! the one file that writes it, and what it is kept by; a key that isn't there fails, and so does a write from another file. The writes
//! outside that stand already are in `writers.txt`, which may only shrink. The engineers' goals are only read through their owner too.
//! And an engineer's job, with the order held back for a refuelling trip, is set in `job/jobs.lua` alone.
use crate::{R, server::root};
use std::collections::BTreeMap;

const KEPT: &str = "core/kept";
const LIST: &str = "rust/crates/xtask/writers.txt";
/// The key whose reads count as writes do.
const OWN_READS: &str = "goals";

/// The list's keys: {key: (owner, whether it is dropped by the list itself on a change of mods)}.
fn keys(text: &str) -> BTreeMap<String, (String, bool)> {
    crate::js_regex!(r#"(?m)^  (?:\["([^"]+)"\]|(\w+)) = \{"([^"]+)"(.*)$"#)
        .captures_iter(text)
        .map(|c| {
            let key = c.get(1).or(c.get(2)).map_or("", |m| m.as_str());
            let own = (c[3].to_string(), c[4].contains("mods = true"));
            (key.to_string(), own)
        })
        .collect()
}

/// The code of a line, without its comment. (`--` in a text is rare and only hides what follows it.)
fn code(line: &str) -> &str {
    line.split("--").next().unwrap_or("")
}

/// The keys of `storage` a line names, and those among them it writes (assigns to, or to something in them). A key taken from a variable
/// is "[]".
fn used(line: &str) -> (Vec<String>, Vec<String>) {
    let line = code(line);
    let named = crate::js_regex!(r"\bstorage(?:\.(\w+)|\[)")
        .captures_iter(line)
        .map(|c| c.get(1).map_or("[]", |m| m.as_str()).to_string())
        .collect();
    let (mut written, place) = (
        vec![],
        crate::js_regex!(
            r"((?:\bstorage[\w.]*(?:\[(?:[^\[\]]|\[[^\[\]]*\])*\][\w.]*)*\s*,\s*)*\bstorage[\w.]*(?:\[(?:[^\[\]]|\[[^\[\]]*\])*\][\w.]*)*)\s*(?:,\s*\w[\w.]*\s*)*=(?:[^=]|$)"
        ),
    );
    for c in place.captures_iter(line) {
        for k in crate::js_regex!(r"(?:^|,\s*)storage(?:\.(\w+)|\[)").captures_iter(&c[1]) {
            written.push(k.get(1).map_or("[]", |m| m.as_str()).to_string());
        }
    }
    (named, written)
}

/// Whether a line sets what an engineer is at.
fn sets_job(line: &str) -> bool {
    crate::js_regex!(r"\brec\.(?:job|held_order)\b(?:\s*,\s*[\w.]+)*\s*=(?:[^=]|$)")
        .is_match(code(line))
        || crate::js_regex!(r"[\w.]+\s*,\s*rec\.(?:job|held_order)\s*=(?:[^=]|$)")
            .is_match(code(line))
}

/// `<times> <key> <file>` per line; `#` starts a comment.
fn listed(text: &str) -> R<BTreeMap<(String, String), usize>> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut words = l.split_whitespace();
            match (
                words.next().and_then(|n| n.parse().ok()),
                words.next(),
                words.next(),
            ) {
                (Some(n), Some(key), Some(file)) => Ok(((key.to_string(), file.to_string()), n)),
                _ => Err(format!("{LIST}: not `<times> <key> <file>`: {l}")),
            }
        })
        .collect()
}

/// What is wrong in `files` ((path under mod/scripts without `.lua`, text)) against the list of keys and of writers.
fn problems(
    files: &[(String, String)],
    keys: &BTreeMap<String, (String, bool)>,
    list: &BTreeMap<(String, String), usize>,
) -> Vec<String> {
    let mut bad = vec![];
    let mut outside: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for (file, text) in files.iter().filter(|(f, _)| f != KEPT) {
        for (i, line) in text.lines().enumerate() {
            let (named, written) = used(line);
            for key in crate::js_regex!(r#""(\w+)""#).captures_iter(code(line)) {
                seen.insert(key[1].to_string()); // (a key handed over as a text)
            }
            for key in &named {
                seen.insert(key.clone());
                if key != "[]" && !keys.contains_key(key) {
                    bad.push(format!(
                        "mod/scripts/{file}.lua:{}: storage.{key} isn't on the list: add it to {KEPT}.lua, with its owner and what it is kept by",
                        i + 1
                    ));
                }
            }
            let reads = named.iter().filter(|k| *k == OWN_READS);
            for key in written.iter().filter(|k| *k != OWN_READS).chain(reads) {
                if keys.get(key).is_none_or(|(owner, _)| owner != file)
                    && (key == "[]" || keys.contains_key(key))
                {
                    let at = outside.entry((key.clone(), file.clone())).or_default();
                    at.push(i + 1);
                }
            }
            if sets_job(line) && file != "job/jobs" {
                bad.push(format!(
                    "mod/scripts/{file}.lua:{}: what an engineer is at is set in job/jobs.lua alone (start, over, go_on, hold_order, cancel, stop)",
                    i + 1
                ));
            }
        }
    }
    for (key, (owner, dropped)) in keys {
        let top = key.split('.').next().unwrap_or(key);
        if !files.iter().any(|(f, _)| f == owner) {
            bad.push(format!(
                "{KEPT}.lua: {key}: there is no mod/scripts/{owner}.lua"
            ));
        }
        if !seen.contains(top) && !dropped {
            bad.push(format!("{KEPT}.lua: {key}: nothing uses it any more"));
        }
        if !keys.contains_key(top) {
            bad.push(format!("{KEPT}.lua: {key}: {top} isn't on the list itself"));
        }
    }
    for ((key, file), lines) in &outside {
        let (n, was) = (lines.len(), list.get(&(key.clone(), file.clone())).copied());
        let owner = keys.get(key).map_or("nobody", |(o, _)| o.as_str());
        match was {
            Some(was) if was == n => {}
            Some(was) if was > n => {
                bad.push(format!("{LIST}: {key} in {file}: now {n}, lower its number"))
            }
            _ => bad.push(format!(
                "mod/scripts/{file}.lua, lines {lines:?}: storage.{key} is {owner}.lua's: call a function of it"
            )),
        }
    }
    for (key, file) in list.keys() {
        if !outside.contains_key(&(key.clone(), file.clone())) {
            bad.push(format!(
                "{LIST}: {key} in {file}: not any more, take it out"
            ));
        }
    }
    bad
}

pub fn check() -> R<()> {
    println!("==> who writes what is saved");
    let repo = root();
    let mut files = vec![];
    for path in crate::size::sources(&repo)? {
        let Some(name) = path
            .strip_prefix("mod/scripts/")
            .and_then(|p| p.strip_suffix(".lua"))
        else {
            continue;
        };
        // (A file removed and not yet staged is still listed.)
        if let Ok(text) = std::fs::read_to_string(repo.join(&path)) {
            files.push((name.to_string(), text));
        }
    }
    let kept = files.iter().find(|(f, _)| f == KEPT);
    let keys = keys(kept.map_or("", |(_, text)| text));
    let text = std::fs::read_to_string(repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let bad = problems(&files, &keys, &listed(&text)?);
    if !bad.is_empty() {
        return Err(format!(
            "who writes what is saved: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    who writes what is saved: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, text: &str) -> (String, String) {
        (name.into(), text.into())
    }

    fn found(files: &[(String, String)], list: &str) -> Vec<String> {
        let keys = keys(
            "M.KEYS = {\n  pings = {\"crew/marks\", \"engineer\"},\n  goals = {\"production/goals_index\", \"engineer\"},\n  [\"pings.x\"] = {\"crew/marks\"},\n}\n",
        );
        problems(files, &keys, &listed(list).unwrap())
    }

    fn owners() -> Vec<(String, String)> {
        vec![
            file("crew/marks", "storage.pings = {}\n"),
            file("production/goals_index", "storage.goals = {}\n"),
        ]
    }

    #[test]
    fn what_a_line_writes() {
        for (line, want) in [
            ("storage.a = storage.b or {}", vec!["a"]),
            ("local x = storage.a", vec![]),
            ("if storage.a == nil then", vec![]),
            ("storage.a[x[1]].b = 2", vec!["a"]),
            ("if storage.a then storage.a[id] = nil end", vec!["a"]),
            ("s.x, storage.a, storage.b = 1, 2, 3", vec!["a", "b"]),
            ("storage.a, storage.b = nil, nil", vec!["a", "b"]),
            ("storage[key][id] = nil", vec!["[]"]),
            ("-- storage.a = 1", vec![]),
            ("return storage.a ~= nil and x >= 1", vec![]),
        ] {
            assert_eq!(used(line).1, want, "{line}");
        }
    }

    #[test]
    fn a_key_nobody_listed_is_told() {
        let mut files = owners();
        files.push(file("crew/marks_more", "local t = storage.new_thing\n"));
        let bad = found(&files, "");
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].contains("crew/marks_more.lua:1") && bad[0].contains("new_thing"));
    }

    #[test]
    fn a_write_outside_the_owner_is_told_unless_listed_and_the_list_only_shrinks() {
        let mut files = owners();
        files.push(file(
            "ui/gui",
            "storage.pings[1] = nil\nlocal n = storage.pings\nlocal g = storage.goals\n",
        ));
        assert_eq!(
            found(&files, "").len(),
            2,
            "the write, and the read of the goals"
        );
        assert_eq!(
            found(&files, "1 pings ui/gui\n1 goals ui/gui\n"),
            Vec::<String>::new()
        );
        assert!(found(&files, "2 pings ui/gui\n1 goals ui/gui\n")[0].contains("lower"));
        assert!(found(&owners(), "1 pings ui/gui\n")[0].contains("take it out"));
    }

    #[test]
    fn a_job_set_elsewhere_is_told() {
        let mut files = owners();
        files.push(file("crew/corpse", "rec.job = nil\nrec.job.describe = 1\nif rec.job == x then end\nrec.a, rec.held_order = 1, 2\n"));
        let bad = found(&files, "");
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(bad[0].contains(":1") && bad[1].contains(":4"));
    }
}
