//! What the rules that count "asked outside its engine" share (a part of `check`): each has a list, a line a file,
//! `<times> [<what>] <file>: <why>` (the file as `Of` names it), which may only shrink. A new file or a higher number is a line written
//! by hand. `cargo xtask <rule> --write` lowers the numbers to what is there and takes out the lines left with none; a list
//! with no lines yet it fills with every one there is, `?` for the why, and `check` refuses a `?`.
use crate::{R, server::root};
use std::collections::BTreeMap;
use std::path::Path;

/// The crates of the app (xtask isn't released).
const CRATES: [&str; 3] = ["engineer-core", "ai-engineer", "ai-engineer-desktop"];

/// What a rule reads, and so how its files are named and their lines read.
#[derive(Clone, Copy)]
pub enum Of {
    /// `mod/scripts`: `<file>` without `.lua`, the lines as `lua_lines` writes them.
    Mod,
    /// The same, a statement that goes over lines counted as one line, numbered as its first.
    Statements,
    /// The app's crates: `<crate>/<file under src>` without `.rs`, no comments and no test code.
    App,
}

impl Of {
    /// (name, text) of every file.
    pub fn files(self, repo: &Path) -> R<Vec<(String, String)>> {
        if let Of::Mod | Of::Statements = self {
            return crate::size::scripts(repo);
        }
        let mut out = vec![];
        for krate in CRATES {
            let src = repo.join("rust/crates").join(krate).join("src");
            let mut found = vec![];
            crate::check::files_under(&src, "rs", &mut found);
            for path in found {
                let inside = path.strip_prefix(&src).unwrap_or(&path).with_extension("");
                let name = format!("{krate}/{}", inside.to_string_lossy().replace('\\', "/"));
                let text = crate::disk::text(&path).map_err(|e| format!("{name}: {e}"))?;
                out.push((name, text));
            }
        }
        out.sort();
        Ok(out)
    }

    /// The lines that count, with their numbers.
    fn lines(self, file: &str, text: &str) -> Vec<(usize, String)> {
        match self {
            Of::Mod => (1..).zip(crate::text_views::lua_lines(text)).collect(),
            Of::Statements => statements(crate::text_views::lua_lines(text)),
            Of::App => crate::text_views::shipped_lines(&format!("{file}.rs"), text)
                .into_iter()
                .map(|(n, l)| (n, crate::text_views::rust_code(l).to_string()))
                .collect(),
        }
    }

    fn path(self, file: &str) -> String {
        match (self, file.split_once('/')) {
            (Of::App, Some((krate, inside))) => format!("rust/crates/{krate}/src/{inside}.rs"),
            _ => format!("mod/scripts/{file}.lua"),
        }
    }
}

/// `lines` with each one that goes on (by how it ends, or how the next begins) joined to what it goes on with.
fn statements(lines: Vec<String>) -> Vec<(usize, String)> {
    let on = crate::js_regex!(r"(?:\.\.|[,(=+]|\b(?:and|or|return))$");
    let from = crate::js_regex!(r"^(?:\.\.|(?:and|or)\b)");
    let mut out: Vec<(usize, String)> = vec![];
    for (n, line) in (1..).zip(lines) {
        match out.last_mut() {
            Some((_, last)) if on.is_match(last) || from.is_match(&line) => {
                if last.ends_with(|c: char| c.is_alphanumeric()) {
                    last.push(' ');
                }
                last.push_str(&line);
            }
            _ if line.is_empty() => {}
            _ => out.push((n, line)),
        }
    }
    out
}

pub struct Rule {
    /// What it is, as `check` heads it.
    pub name: &'static str,
    /// `cargo xtask <command> --write`.
    pub command: &'static str,
    pub list: &'static str,
    pub of: Of,
    /// What one line of a file (named and read as `of` says) adds to the count: the `what` of each, `""` for a rule that
    /// counts one thing.
    pub hits: fn(&str, &str) -> Vec<&'static str>,
    /// What is said of a file with more than its list has, by the `what` it has more of.
    pub ask: fn(&str) -> &'static str,
}

/// (what, file)
type Key = (String, String);

/// A line of a list that counts: its times, key and why.
struct Entry<'a> {
    times: usize,
    key: Key,
    why: &'a str,
}

fn comment(line: &str) -> bool {
    line.trim().is_empty() || line.starts_with('#')
}

fn entry(line: &str) -> Option<Entry<'_>> {
    let c = crate::js_regex!(r"^(\d+) (?:([a-z][a-z-]*) )?([\w/-]+): (\S.*)$").captures(line)?;
    let what = c.get(2).map_or("", |m| m.as_str());
    Some(Entry {
        times: c.get(1)?.as_str().parse().ok()?,
        key: (what.to_string(), c.get(3)?.as_str().to_string()),
        why: c.get(4)?.as_str(),
    })
}

/// `<what> <file>`, as a list writes it.
fn shown((what, file): &Key) -> String {
    if what.is_empty() {
        file.clone()
    } else {
        format!("{what} {file}")
    }
}

impl Rule {
    /// The lines of each hit. `files`: (name, text).
    fn found(&self, files: &[(String, String)]) -> BTreeMap<Key, Vec<usize>> {
        let mut out: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
        for (file, text) in files {
            for (n, line) in self.of.lines(file, text) {
                for what in (self.hits)(file, &line) {
                    let key = (what.to_string(), file.clone());
                    out.entry(key).or_default().push(n);
                }
            }
        }
        out
    }

    pub fn problems(&self, files: &[(String, String)], list: &str) -> Vec<String> {
        let mut bad = vec![];
        let mut listed: BTreeMap<Key, usize> = BTreeMap::new();
        for line in list.lines().filter(|l| !comment(l)) {
            let Some(e) = entry(line) else {
                bad.push(format!(
                    "{}: not `<times> [<what>] <file>: <why>`: {line}",
                    self.list
                ));
                continue;
            };
            if e.why.trim() == "?" {
                bad.push(format!(
                    "{}: {}: say why it stands, not `?`",
                    self.list,
                    shown(&e.key)
                ));
            }
            if listed.insert(e.key.clone(), e.times).is_some() {
                bad.push(format!("{}: {} has two lines", self.list, shown(&e.key)));
            }
        }
        let found = self.found(files);
        for (key, lines) in &found {
            let (n, was) = (lines.len(), listed.get(key).copied());
            if n > was.unwrap_or(0) {
                bad.push(format!(
                    "{}, lines {lines:?}: {n}{}{}, {} listed in {}: {}",
                    self.of.path(&key.1),
                    if key.0.is_empty() { "" } else { " " },
                    key.0,
                    was.map_or("none".to_string(), |w| w.to_string()),
                    self.list,
                    (self.ask)(&key.0)
                ));
            }
        }
        for (key, was) in listed {
            let n = found.get(&key).map_or(0, Vec::len);
            if n < was {
                bad.push(format!(
                    "{}: {}: now {n}, not {was}: cargo xtask {} --write",
                    self.list,
                    shown(&key),
                    self.command
                ));
            }
        }
        bad
    }

    /// The list with every number lowered to what is there; one with no lines yet, filled.
    fn written(&self, files: &[(String, String)], list: &str) -> String {
        let found = self.found(files);
        let first = !list.lines().any(|l| !comment(l));
        let mut out = String::new();
        for line in list.lines() {
            let kept = match entry(line).filter(|_| !comment(line)) {
                None => line.to_string(),
                Some(e) => match found.get(&e.key).map_or(0, Vec::len) {
                    0 => continue,
                    n if n < e.times => line.replacen(&e.times.to_string(), &n.to_string(), 1),
                    _ => line.to_string(),
                },
            };
            out.push_str(&kept);
            out.push('\n');
        }
        if first {
            for (key, lines) in &found {
                out.push_str(&format!("{} {}: ?\n", lines.len(), shown(key)));
            }
        }
        out
    }

    fn read(&self) -> R<(Vec<(String, String)>, String)> {
        let repo = root();
        let list =
            crate::disk::text(&repo.join(self.list)).map_err(|e| format!("{}: {e}", self.list))?;
        Ok((self.of.files(&repo)?, list))
    }

    fn told(&self, bad: Vec<String>) -> R<()> {
        if bad.is_empty() {
            return Ok(());
        }
        Err(format!(
            "{}: {} problem(s)\n  {}",
            self.name,
            bad.len(),
            bad.join("\n  ")
        ))
    }

    pub fn check(&self) -> R<()> {
        println!("==> {}", self.name);
        let (files, list) = self.read()?;
        self.told(self.problems(&files, &list))?;
        println!("    {}: ok", self.name);
        Ok(())
    }

    /// `--write`, then what else is wrong (that is for a hand to mend).
    pub fn write(&self) -> R<()> {
        let (files, list) = self.read()?;
        let new = self.written(&files, &list);
        std::fs::write(root().join(self.list), &new).map_err(|e| format!("{}: {e}", self.list))?;
        let changed = if new == list {
            "nothing to lower"
        } else {
            "written"
        };
        println!("{}: {changed}", self.list);
        self.told(self.problems(&files, &new))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: Rule = Rule {
        name: "x",
        command: "x",
        list: "x.txt",
        of: Of::Mod,
        hits: |_, line| (0..line.matches("ask(").count()).map(|_| "read").collect(),
        ask: |_| "ask the engine",
    };

    fn files(text: &str) -> Vec<(String, String)> {
        vec![("job/x".to_string(), text.to_string())]
    }

    const TWO: &str = "ask(1)\n-- ask(2)\nif a then ask(3)end\n";

    #[test]
    fn a_new_one_is_told_and_the_list_only_shrinks() {
        let bad = RULE.problems(&files(TWO), "# head\n");
        assert_eq!(
            bad,
            ["mod/scripts/job/x.lua, lines [1, 3]: 2 read, none listed in x.txt: ask the engine"]
        );
        assert!(
            RULE.problems(&files(TWO), "2 read job/x: its own\n")
                .is_empty()
        );
        assert!(RULE.problems(&files(TWO), "1 read job/x: y\n")[0].contains("2 read, 1 listed"));
        for (list, n) in [
            ("3 read job/x: y\n", 2),
            ("1 read job/y: y\n2 read job/x: z\n", 0),
        ] {
            let fewer = RULE.problems(&files(TWO), list);
            assert_eq!(fewer.len(), 1, "{fewer:?}");
            assert!(fewer[0].contains(&format!("now {n}")) && fewer[0].contains("x --write"));
        }
        assert!(RULE.problems(&files(TWO), "2 read job/x:\n")[0].contains("not `<times>"));
        assert!(
            RULE.problems(&files(TWO), "2 read job/x: a\n2 read job/x: b\n")[0]
                .contains("two lines")
        );
        assert_eq!(
            RULE.problems(&files(TWO), "2 read job/x: ?\n"),
            ["x.txt: read job/x: say why it stands, not `?`"]
        );
    }

    #[test]
    fn writing_fills_an_empty_list_and_otherwise_only_lowers() {
        assert_eq!(
            RULE.written(&files(TWO), "# head\n"),
            "# head\n2 read job/x: ?\n"
        );
        let list = "# head\n5 read job/x: why 5\n1 read job/gone: y\n";
        assert_eq!(
            RULE.written(&files(TWO), list),
            "# head\n2 read job/x: why 5\n"
        );
        for stays in ["1 read job/x: y\n", "# head\n2 read job/x: y\n"] {
            assert_eq!(RULE.written(&files(TWO), stays), stays, "not raised");
        }
        // (A list that has lines gets none added, though a file of the mod isn't in it.)
        let mut two = files(TWO);
        two.push(("job/y".to_string(), "ask(1)\n".to_string()));
        assert_eq!(RULE.written(&two, "2 read job/x: y\n"), "2 read job/x: y\n");
    }
}
