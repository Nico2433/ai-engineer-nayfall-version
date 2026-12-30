//! Who writes what the mod keeps in the save (a part of `check`). `mod/scripts/core/kept.lua` lists every key of `storage` with its owner,
//! the one file that writes it, and what it is kept by; a key that isn't there fails, and so does a write from another file. The writes
//! outside that stand already are in `writers.txt`, which may only shrink. The engineers' goals are only read through their owner too.
//! A key made of a surface's index has to be on the list as one: the index is given again, and what it names goes with the surface.
//! And an engineer's job, with the order held back for a refuelling trip, is set in `job/jobs.lua` alone. A field of
//! `rec.defense` has one file that writes it: `defense_writers.txt` names the others, and may only shrink.
use crate::{R, server::root};
use std::collections::BTreeMap;

const KEPT: &str = "core/kept";
const LIST: &str = "rust/crates/xtask/writers.txt";
const DEFENSE_LIST: &str = "rust/crates/xtask/defense_writers.txt";
/// The key whose reads count as writes do.
const OWN_READS: &str = "goals";

/// On a line that makes a text or a key of a surface's index which is in no table of the save.
const NOT_SAVED: &str = "(no key of the save)";

/// What the list says things are kept by: (owner, each level of it).
fn levels(text: &str) -> Vec<(String, Vec<String>)> {
    crate::js_regex!(r#"(?m)^  (?:\["[^"]+"\]|\w+) = \{"([^"]+)"([^}]*)\}"#)
        .captures_iter(text)
        .map(|c| {
            let by = crate::js_regex!(r#""([^"]+)""#).captures_iter(&c[2]);
            (c[1].to_string(), by.map(|x| x[1].to_string()).collect())
        })
        .collect()
}

/// The keys a line makes of a surface's index, as the list writes them ("surface|force", "force|surface|*").
fn by_surface(line: &str) -> Vec<String> {
    let line = code(line);
    let mut made: Vec<String> = crate::js_regex!(r"\[(?:[\w.]+\.)?surface[._]index\]")
        .find_iter(line)
        .map(|_| "surface".to_string())
        .collect();
    // (Texts, names and calls with ` .. ` between them.)
    let joined = crate::js_regex!(
        r#"(?:"[^"]*"|[\w.]+(?:\([^()]*\))?|\()(?:\s+\.\.\s+(?:"[^"]*"|[\w.]+(?:\([^()]*\))?|\())+"#
    );
    for text in joined.find_iter(line) {
        let terms: Vec<&str> = text.as_str().split(" .. ").map(str::trim).collect();
        // (Two numbers handed over by those names, as in sally.lua; a surface alone is its name.)
        let numbers = terms.contains(&"surface") && terms.contains(&"force");
        let mut shape = String::new();
        for t in &terms {
            let last = t.rsplit('.').nth(1).unwrap_or("");
            let index = t.ends_with(".index");
            match *t {
                _ if index && last == "surface" => shape += "surface",
                _ if index && last == "force" => shape += "force",
                "surface_index" => shape += "surface",
                "surface" | "force" if numbers => shape += t,
                "\"|\"" | "\":\"" | "\"/\"" | "\" \"" => shape += t.trim_matches('"'),
                _ => {
                    shape += "*";
                    if shape.contains("surface") {
                        break; // (the last level stands for all the rest)
                    }
                }
            }
        }
        if shape.contains("surface") {
            made.push(shape);
        }
    }
    made
}

/// The functions of a file that return such a key: (name, the key).
fn key_makers(text: &str) -> Vec<(String, String)> {
    let mut made = vec![];
    // (The function a line is in, by the indentation its `end` has.)
    let mut open: Vec<(usize, String)> = vec![];
    for line in text.lines() {
        let depth = line.len() - line.trim_start().len();
        if !line.trim().is_empty() {
            open.retain(|(d, _)| *d < depth);
        }
        if let Some(c) =
            crate::js_regex!(r"\bfunction (?:\w+\.)?(\w+)\(|\b(\w+) = function\(").captures(line)
        {
            let name = c.get(1).or(c.get(2)).map_or("", |m| m.as_str());
            open.push((depth, name.to_string()));
        }
        if let (Some((_, name)), Some((_, value))) = (open.last(), code(line).split_once("return "))
            && !line.contains(NOT_SAVED)
        {
            // (`t[surface.index]` alone is what is kept there, not a key.)
            let keys = by_surface(value).into_iter().filter(|s| s != "surface");
            made.extend(keys.map(|s| (name.clone(), s)));
        }
    }
    made
}

/// The keys made of a surface's index that the list doesn't have as such, for the file or one that is a part of it (`x` and `x_view`). Seen
/// where a key is put together or used, and where a function that returns one is called from another module, one that requires its file.
/// Not seen: such a function under another name (`local k = x.key_of`) or handed over in a table, one that returns a key it was given or
/// kept in a local, and a second table with the same kind of key in one module. Those need the Lua read as a program, not line by line.
fn unlisted_surfaces(files: &[(String, String)], levels: &[(String, Vec<String>)]) -> Vec<String> {
    let mut bad = vec![];
    let makers: Vec<(&String, String, String)> = files
        .iter()
        .flat_map(|(f, text)| key_makers(text).into_iter().map(move |(n, s)| (f, n, s)))
        .collect();
    for (file, text) in files.iter().filter(|(f, _)| f != KEPT) {
        let near: Vec<_> = makers
            .iter()
            .filter(|(f, ..)| text.contains(&format!("\"scripts.{}\"", f.replace('/', "."))))
            .collect();
        for (i, line) in text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.contains(NOT_SAVED))
        {
            let mut shapes = by_surface(line);
            for (_, name, shape) in &near {
                let called = code(line)
                    .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '(')
                    .any(|w| w.split('(').rev().skip(1).any(|n| n == name.as_str()));
                if called && !shapes.contains(shape) {
                    shapes.push(shape.clone());
                }
            }
            for shape in shapes {
                let part = format!("{file}_");
                let has = |(owner, by): &(String, Vec<String>)| {
                    (owner == file || owner.starts_with(&part)) && by.contains(&shape)
                };
                if !levels.iter().any(has) {
                    bad.push(format!(
                        "mod/scripts/{file}.lua:{}: a key made of a surface's index that {KEPT}.lua doesn't have as \"{shape}\": say there what the table is kept by, or `-- {NOT_SAVED}` on the line if it is never saved",
                        i + 1
                    ));
                }
            }
        }
    }
    bad
}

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
pub(crate) fn code(line: &str) -> &str {
    line.split("--").next().unwrap_or("")
}

/// Each line of a list that stands for something says after a `#` why it may stay. (`order` is layers.txt's rule, no entry.)
pub(crate) fn reasonless(name: &str, list: &str) -> Vec<String> {
    list.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("order "))
        .filter(|l| {
            l.split_once('#')
                .is_none_or(|(_, why)| matches!(why.trim(), "" | "?"))
        })
        .map(|l| {
            format!(
                "{name}: `{l}`: say after a `#` why it may stay, or mend it and take the line out"
            )
        })
        .collect()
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
    // (`table.insert(storage.x, v)` writes what it is given as much as an assignment does.)
    let into = crate::js_regex!(r"\btable\.(?:insert|remove|sort)\(\s*storage(?:\.(\w+)|\[)");
    for c in into.captures_iter(line) {
        written.push(c.get(1).map_or("[]", |m| m.as_str()).to_string());
    }
    for c in place.captures_iter(line) {
        // (`{seq = storage.seq, tick = ...}`: a field's value, read, not one of several places written.)
        let before = c.get(1).map_or("", |m| &line[..m.start()]).trim_end();
        if before.ends_with(['=', '{', '(']) {
            continue;
        }
        for k in crate::js_regex!(r"(?:^|,\s*)storage(?:\.(\w+)|\[)").captures_iter(&c[1]) {
            written.push(k.get(1).map_or("[]", |m| m.as_str()).to_string());
        }
    }
    (named, written)
}

/// The names a file's engineer records go by: the usual ones, and what it gets from `storage.engineers`.
fn records(text: &str) -> String {
    let got = crate::js_regex!(
        r"\bfor \w+, *(\w+) in [\w.]+\(storage\.engineers\b|\b(\w+) *= *storage\.engineers\["
    );
    let mut names = vec!["rec", "r", "other", "record", "worker", "engineer"];
    for c in got.captures_iter(text) {
        names.extend(c.get(1).or(c.get(2)).map(|m| m.as_str()));
    }
    names.sort_unstable();
    names.dedup();
    names.join("|")
}

/// Finds a line that sets what an engineer is at, in a file whose records go by `records`. What stays open: a record under a name
/// of the file's own (a parameter), `rawset`, and a whole record replaced.
fn job_setter(records: &str) -> regex::Regex {
    let at = format!(r"(?:\b(?:{records})|storage\.engineers\[[^\]]*\])\.(?:job|held_order)\b");
    regex::Regex::new(&format!(
        r"{at}(?:\s*,\s*[\w.]+)*\s*=(?:[^=]|$)|[\w.]+\s*,\s*{at}\s*=(?:[^=]|$)"
    ))
    .expect("names are a pattern")
}

/// `<times> <key> <file>` per line; `#` starts a comment.
fn listed(text: &str) -> R<BTreeMap<(String, String), usize>> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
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
        let sets_job = job_setter(&records(text));
        for (i, line) in crate::alias::expand(text).lines().enumerate() {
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
            if sets_job.is_match(code(line)) && file != "job/jobs" {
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

/// `rec.defense` is one record of many engines: a field of it has one file that writes it, and `list` names the writers
/// beside that one (`<field> <file>: <why>`). `files` as in `problems`.
fn defense_problems(files: &[(String, String)], list: &str) -> Vec<String> {
    let mut bad = vec![];
    let mut writers: BTreeMap<String, BTreeMap<&str, Vec<usize>>> = BTreeMap::new();
    for (file, text) in files {
        for (field, line) in crate::lua_fields::defense_writes(text) {
            let by = writers.entry(field).or_default();
            by.entry(file).or_default().push(line);
        }
    }
    let mut listed: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let lines = list
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
    for line in lines {
        let Some(c) = crate::js_regex!(r"^(\w+) ([\w/]+): [^?\s].*$").captures(line) else {
            bad.push(format!(
                "{DEFENSE_LIST}: not `<field> <file>: <why>`: {line}"
            ));
            continue;
        };
        let (field, file) = (
            c.get(1).map_or("", |m| m.as_str()),
            c.get(2).map_or("", |m| m.as_str()),
        );
        if !writers.get(field).is_some_and(|by| by.contains_key(file)) {
            bad.push(format!(
                "{DEFENSE_LIST}: {file} doesn't write {field} any more: take it out"
            ));
        }
        listed.entry(field).or_default().push(file);
    }
    for (field, by) in &writers {
        let listed = listed.get(field.as_str());
        let others: Vec<_> = by
            .iter()
            .filter(|(f, _)| !listed.is_some_and(|l| l.contains(f)))
            .collect();
        if others.len() > 1 {
            let named: Vec<String> = others
                .iter()
                .map(|(f, lines)| format!("mod/scripts/{f}.lua, lines {lines:?}"))
                .collect();
            bad.push(format!(
                "rec.defense.{field} has several writers ({}): one file writes it, call a function of that one",
                named.join("; ")
            ));
        } else if others.is_empty() {
            bad.push(format!(
                "{DEFENSE_LIST}: every writer of {field} is listed: one of them is its owner, take its line out"
            ));
        }
    }
    bad
}

pub fn check() -> R<()> {
    println!("==> who writes what is saved");
    let repo = root();
    let files = crate::size::scripts(&repo)?;
    let kept = files.iter().find(|(f, _)| f == KEPT);
    let list = kept.map_or("", |(_, text)| text);
    let keys = keys(list);
    let text = crate::disk::text(&repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let mut bad = problems(&files, &keys, &listed(&text)?);
    bad.extend(reasonless(LIST, &text));
    bad.extend(unlisted_surfaces(&files, &levels(list)));
    let defense =
        crate::disk::text(&repo.join(DEFENSE_LIST)).map_err(|e| format!("{DEFENSE_LIST}: {e}"))?;
    bad.extend(defense_problems(&files, &defense));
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
    fn a_line_of_a_list_says_why() {
        let list = "# head\norder core job\n1 a b # why\n1 c d\n1 e f #\n1 g h # ?\n";
        let bad = reasonless("x.txt", list);
        assert_eq!(bad.len(), 3, "{bad:?}");
        assert!(bad[0].contains("`1 c d`"));
        assert_eq!(listed("1 pings ui/gui # why\n").unwrap().len(), 1);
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
            ("return {seq = storage.seq, tick = game.tick}", vec![]),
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
    fn a_key_made_of_a_surfaces_index_has_to_be_listed_as_one() {
        for (line, want) in [
            (
                r#"local key = e.surface.index .. " " .. e.force.index"#,
                vec!["surface force"],
            ),
            (
                r#"local key = e.force.index .. "|" .. e.surface.index .. "|" .. item"#,
                vec!["force|surface|*"],
            ),
            (
                r#"return surface .. ":" .. force .. ":" .. math.floor(p.x / 2) .. ":" .. x"#,
                vec!["surface:force:*"],
            ),
            (r#"local key = surface .. "|" .. item"#, vec![]),
            ("local last = d.sigs[surface.index]", vec!["surface"]),
            ("by[surface_index] = nil", vec!["surface"]),
            ("local at = {e.surface.index, 1}", vec![]),
        ] {
            assert_eq!(by_surface(line), want, "{line}");
        }
        let levels = levels(
            "  arm = {\"combat/arm_far\", \"surface force\"}, -- (x)\n  b = {\"job/b\", mods = true},\n",
        );
        let line = "local key = e.surface.index .. \" \" .. e.force.index";
        let bad = |name: &str, line: &str| unlisted_surfaces(&[file(name, line)], &levels).len();
        assert_eq!(bad("combat/arm_far", line), 0);
        assert_eq!(bad("combat/arm", line), 0, "a part of it has the table");
        assert_eq!(bad("job/b", line), 1);
        assert_eq!(bad("job/b", &format!("{line} -- {NOT_SAVED}")), 0);
    }

    #[test]
    fn a_key_out_of_a_function_of_another_file_is_seen_where_it_is_called() {
        let maker = "local function key_of(s, f, p)\n  if not p then return nil end\n  return s.surface.index .. \"|\" .. f.force.index\nend\n\
             local function other(x)\n  return x .. \",\"\nend\nM.key_of = key_of\n";
        assert_eq!(
            key_makers(maker),
            vec![("key_of".to_string(), "surface|force".to_string())]
        );
        assert!(key_makers("function M.at(s)\n  return t[s.surface.index]\nend\n").is_empty());
        let one = "function M.key_of(e) return e.surface.index .. \"|\" .. e.force.index end\n";
        assert_eq!(key_makers(one), key_makers(maker));
        let listed = "  a = {\"job/a\", \"surface|force\"},\n";
        let bad = |name: &str, text: &str, list: &str| {
            let files = [file("job/a", maker), file(name, text)];
            unlisted_surfaces(&files, &levels(&format!("{listed}{list}")))
        };
        let user = "local a = require(\"scripts.job.a\")\nstorage.b[a.key_of(s, f)] = 1\n";
        let told = bad("job/b", user, "");
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("job/b.lua:2") && told[0].contains("surface|force"));
        assert!(bad("job/b", user, "  b = {\"job/b\", \"surface|force\"},\n").is_empty());
        assert!(
            bad(
                "job/b",
                &user.replace("] = 1", &format!("] = 1 -- {NOT_SAVED}")),
                ""
            )
            .is_empty()
        );
        // (Another file's own `key_of` is another one.)
        assert!(bad("job/c", "t[key_of(s, f)] = 1\n", "").is_empty());
        assert!(bad("job/b", &user.replace("a.key_of", "a.key_of_it"), "").is_empty());
    }

    #[test]
    fn naming_the_thing_first_writes_it_all_the_same() {
        for line in [
            "local s = storage s.goals = 1",
            "local p = storage.things p[id] = nil",
            "table.insert(storage.things, v)",
            "r.job = nil",
            "for _, e in pairs(storage.engineers) do e.held_order = nil end",
            "storage.engineers[id].job = nil",
        ] {
            let mut files = owners();
            files.push(file("crew/corpse", line));
            let bad = found(&files, "");
            assert!(!bad.is_empty(), "{line}");
        }
    }

    #[test]
    fn a_second_writer_of_a_field_of_defense_is_told() {
        let owner = file("combat/a", "local d = rec.defense or {}\nd.last = 1\n");
        let second = file(
            "combat/b",
            "if rec.defense.last == 1 then end\nrec.defense.last.tick = 2\nx[rec.defense.last] = 1\n",
        );
        assert!(defense_problems(std::slice::from_ref(&owner), "").is_empty());
        let both = [owner, second];
        let bad = defense_problems(&both, "");
        assert!(
            bad.len() == 1 && bad[0].contains("combat/b.lua, lines [2]"),
            "{bad:?}"
        );
        assert!(defense_problems(&both, "last combat/b: its own\n").is_empty());
        assert!(defense_problems(&both, "last combat/b: ?\n")[0].contains("not `<field>"));
        assert!(
            defense_problems(&both, "last combat/a: x\nlast combat/b: y\n")[0]
                .contains("its owner")
        );
        assert!(defense_problems(&both[..1], "last combat/b: y\n")[0].contains("take it out"));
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
