//! The developer pages of `docs/flows/` checked against the code (a part of `docs.rs`), so that a function moved or renamed names the
//! rows to correct. A page is made of diagrams, each followed by its table:
//!
//! - `| Box | Code | Case |`: every box of the diagram has a row and every row's box is in the diagram. Code is `` `job/jobs.lua` `start` ``
//!   (from `mod/scripts`) or `` `engineer-core/src/x.rs` `name` `` (from `rust/crates`): the file is there and has the function. A case is
//!   `` `suite/case` `` (or `` `suite` ``, one that names no cases), found in the suites, or a Rust test named as code is; else the cell says `no case`, and the line
//!   `No case: …` after the table names the same boxes again.
//! - `| Starts here | Box |`: where each job kind, tool and goal kind comes in (``kind `walk` ``). The plan in `docs/flows/README.md` says which
//!   page has which, and between them the pages have every one there is.
//! - The running text: a `` `….lua` `` it names is there, and so is the function of a `` `folder/file.function` ``.
use crate::R;
use std::collections::{BTreeMap, BTreeSet};

const DIR: &str = "docs/flows/";
const PLAN: &str = "docs/flows/README.md";
const LUA: &str = "mod/scripts/";
const RUST: &str = "rust/crates/";
const SUITES: &str = "rust/crates/xtask/src/suites/";

/// Words of Mermaid's own: a box named so breaks the diagram.
const WORDS: [&str; 7] = [
    "end", "graph", "subgraph", "class", "style", "click", "default",
];

type Names = BTreeSet<String>;

/// The names between backticks in `cell`.
fn quoted(cell: &str) -> Vec<&str> {
    cell.split('`').skip(1).step_by(2).collect()
}

fn cells(line: &str) -> Vec<&str> {
    let line = line.trim().trim_start_matches('|').trim_end_matches('|');
    line.split('|').map(str::trim).collect()
}

/// The boxes of a Mermaid flowchart, or the line that can't be read.
fn boxes(diagram: &[(usize, &str)]) -> Result<Names, usize> {
    let mut out = Names::new();
    for (n, line) in diagram {
        let line = line.trim();
        let word = line.split_whitespace().next().unwrap_or("%%");
        if ["flowchart", "classDef", "%%"].contains(&word) {
            continue;
        }
        let bare = crate::js_regex!(r#""[^"]*""#).replace_all(line, "");
        let bare = crate::js_regex!(r"\|[^|]*\||:::\w+").replace_all(&bare, " ");
        let bare = crate::js_regex!(r"\(\[.*?\]\)|\[.*?\]|\{.*?\}").replace_all(&bare, " ");
        let bare = crate::js_regex!(r"-\.->|-->|==>|&").replace_all(&bare, " ");
        for id in bare.split_whitespace() {
            if !id.chars().all(|c| c.is_alphanumeric() || c == '_') || WORDS.contains(&id) {
                return Err(*n);
            }
            out.insert(id.to_string());
        }
    }
    Ok(out)
}

/// Whether `text` (Lua or Rust) defines the function `name`: `walk`, or `kind_walk.start` for one of a table.
fn defines(text: &str, name: &str) -> bool {
    let (table, last) = name
        .rsplit_once('.')
        .map_or((None, name), |(t, l)| (Some(t), l));
    text.lines().filter(|l| l.contains(last)).any(|line| {
        let line = line.trim_start().trim_start_matches("pub").trim_start();
        let line = line.strip_prefix("(crate)").unwrap_or(line).trim_start();
        let line = line.strip_prefix("(super)").unwrap_or(line).trim_start();
        let line = line.strip_prefix("async ").unwrap_or(line);
        let line = line.strip_prefix("local ").unwrap_or(line);
        if let Some(head) = line.strip_prefix("function ").or(line.strip_prefix("fn ")) {
            let head = head.split(['(', '<']).next().unwrap_or("").trim();
            return match table {
                Some(_) => head == name,
                None => head.rsplit(['.', ':']).next() == Some(last),
            };
        }
        // `name = function(…)`, a field of a table or a local.
        line.split_once('=').is_some_and(|(left, right)| {
            let left = left.trim();
            right.trim_start().starts_with("function")
                && (left == name
                    || left.rsplit('.').next() == Some(last)
                        && table.is_none_or(|t| text.contains(&format!("{t} = {{"))))
        })
    })
}

/// What the pages are checked against: every file's text by its name, and what must have a row.
struct Tree {
    files: BTreeMap<String, String>,
    kinds: Names,
    tools: Names,
    goals: Names,
}

impl Tree {
    fn new(files: BTreeMap<String, String>) -> Tree {
        let mut kinds = Names::new();
        for (_, text) in files.iter().filter(|(f, _)| f.starts_with(LUA)) {
            let kind = crate::js_regex!(r"(?m)^(?:jobs\.)?kinds\.(\w+) = ");
            kinds.extend(kind.captures_iter(text).map(|c| c[1].to_string()));
        }
        let text = |f: &str| files.get(&format!("{LUA}{f}")).map_or("", String::as_str);
        let tool = crate::js_regex!(r#"(?m)^(?:    |  \{)name = "(\w+)""#);
        let tools = tool
            .captures_iter(text("core/catalog.lua"))
            .map(|c| c[1].to_string())
            .collect();
        let order = crate::js_regex!(r"(?m)^local ORDER = \{(.*)\}$");
        let mut goals: Names = order
            .captures(text("knowledge/goal_kinds.lua"))
            .map(|c| {
                c[1].split(',')
                    .map(|g| g.trim().trim_matches('"').into())
                    .collect()
            })
            .unwrap_or_default();
        goals.insert("plain".into());
        Tree {
            files,
            kinds,
            tools,
            goals,
        }
    }

    /// Why `file` hasn't the function `name`, and where it is now.
    fn lacks(&self, file: &str, name: &str) -> Option<String> {
        let root = if file.ends_with(".lua") { LUA } else { RUST };
        let Some(text) = self.files.get(&format!("{root}{file}")) else {
            return Some(format!("{root}{file} doesn't exist"));
        };
        if defines(text, name) {
            return None;
        }
        let now: Vec<_> = self
            .files
            .iter()
            .filter(|(f, t)| f.starts_with(root) && !f.starts_with(SUITES) && defines(t, name))
            .map(|(f, _)| &f[root.len()..])
            .take(4)
            .collect();
        let now = if now.is_empty() {
            "no file has it".into()
        } else {
            format!("it is in {}", now.join(", "))
        };
        Some(format!("{file} has no function {name} ({now})"))
    }

    /// What is wrong with the code named in `cell`; a function's file is the last one named before it.
    fn code(&self, cell: &str) -> Vec<String> {
        let mut bad = vec![];
        let (mut file, mut used) = ("", true);
        for name in quoted(cell) {
            if name.ends_with(".lua") || name.ends_with(".rs") {
                (file, used) = (name, false);
            } else if file.is_empty() {
                bad.push(format!("{name} is in no file"));
            } else {
                used = true;
                bad.extend(self.lacks(file, name));
            }
        }
        if !used || file.is_empty() {
            bad.push("the code cell needs a file and a function".into());
        }
        bad
    }

    /// A suite's case: named in full, or by its own name in one of the suite's files; or a whole suite that names none.
    fn has_case(&self, case: &str) -> bool {
        let Some((suite, name)) = case.split_once('/') else {
            let suite = format!("{SUITES}{}", case.replace('-', "_"));
            return self.files.contains_key(&format!("{suite}.rs"))
                || self.files.contains_key(&format!("{suite}/mod.rs"));
        };
        let (full, own) = (format!("\"{case}\""), format!("\"{name}\""));
        let suite = format!("{SUITES}{}", suite.replace('-', "_"));
        self.files.iter().any(|(f, t)| {
            f.starts_with(SUITES)
                && (t.contains(&full)
                    || f.strip_prefix(&suite)
                        .is_some_and(|r| r.starts_with(['/', '.']) && t.contains(&own)))
        })
    }

    /// What is wrong with the evidence in `cell`.
    fn evidence(&self, cell: &str) -> Vec<String> {
        if cell == "no case" {
            return vec![];
        }
        if cell.contains(".rs`") {
            return self.code(cell);
        }
        let cases = quoted(cell);
        if cases.is_empty() {
            return vec!["the last cell names no case and doesn't say `no case`".into()];
        }
        cases
            .iter()
            .filter(|c| !self.has_case(c))
            .map(|c| format!("no suite has the case {c}"))
            .collect()
    }

    /// What a line of running text names that isn't there (the tables are held row by row).
    fn text(&self, line: &str) -> Vec<String> {
        let gone = |name: &str| {
            if name.ends_with(".lua") {
                let there = [LUA, "mod/"]
                    .iter()
                    .any(|root| self.files.contains_key(&format!("{root}{name}")));
                return (!there).then(|| format!("{LUA}{name} doesn't exist"));
            }
            let (folder, _) = name.split_once('/')?;
            let (file, function) = name.rsplit_once('.')?;
            let of_mod = format!("{LUA}{folder}/");
            let module = function != "rs" && self.files.keys().any(|f| f.starts_with(&of_mod));
            module.then(|| self.lacks(&format!("{file}.lua"), function))?
        };
        quoted(line).into_iter().filter_map(gone).collect()
    }

    /// The problems of one page; what starts on it goes into `starts` (``kind `walk` ``).
    fn page(&self, file: &str, text: &str, starts: &mut Names) -> Vec<String> {
        let mut bad = vec![];
        let lines: Vec<(usize, &str)> = text.lines().enumerate().map(|(i, l)| (i + 1, l)).collect();
        let mut at = 0;
        let mut all = Names::new();
        let mut entries = vec![];
        while at < lines.len() {
            let (n, line) = lines[at];
            at += 1;
            if line != "```mermaid" {
                entries.extend(line.starts_with("| ").then_some((n, line)));
                continue;
            }
            let end = lines[at..]
                .iter()
                .position(|(_, l)| *l == "```")
                .map_or(lines.len(), |i| at + i);
            let known = match boxes(&lines[at..end]) {
                Ok(b) => b,
                Err(l) => {
                    bad.push(format!("{file}:{l}: can't read this line of the diagram"));
                    return bad;
                }
            };
            at = end;
            let (mut rows, mut without, mut said) = (Names::new(), Names::new(), Names::new());
            while at < lines.len() && lines[at].1 != "```mermaid" {
                let (l, line) = lines[at];
                at += 1;
                if let Some(names) = line.strip_prefix("No case: ") {
                    said.extend(quoted(names).into_iter().map(str::to_string));
                }
                if !line.starts_with("| `") {
                    entries.extend(line.starts_with("| ").then_some((l, line)));
                    continue;
                }
                let row = cells(line);
                let [ids, code, case] = row[..] else {
                    bad.push(format!("{file}:{l}: a row is box, code, case"));
                    continue;
                };
                for id in quoted(ids) {
                    if !known.contains(id) {
                        bad.push(format!("{file}:{l}: no box {id} in the diagram above"));
                    }
                    rows.insert(id.into());
                    if case == "no case" {
                        without.insert(id.into());
                    }
                }
                let wrong = self.code(code).into_iter().chain(self.evidence(case));
                bad.extend(wrong.map(|w| format!("{file}:{l}: row {ids}: {w}")));
            }
            for id in known.difference(&rows) {
                bad.push(format!("{file}:{n}: box {id} of this diagram has no row"));
            }
            for id in without.symmetric_difference(&said) {
                bad.push(format!(
                    "{file}:{n}: box {id}: `no case` in its row and the line `No case:` under the table don't agree"
                ));
            }
            all.extend(known);
        }
        let mut drawn = false;
        for (l, line) in &lines {
            drawn = *line == "```mermaid" || drawn && *line != "```";
            if !drawn && !line.starts_with('|') {
                bad.extend(
                    self.text(line)
                        .into_iter()
                        .map(|w| format!("{file}:{l}: {w}")),
                );
            }
        }
        // (Read last: they may stand above the diagram their box is in.)
        for (l, line) in entries {
            let row = cells(line);
            if !["kind ", "tool ", "goal "]
                .iter()
                .any(|k| row[0].starts_with(k))
            {
                continue;
            }
            starts.insert(row[0].into());
            let to = row.get(1).map(|c| quoted(c)).unwrap_or_default();
            if to.is_empty() || to.iter().any(|b| !all.contains(*b)) {
                bad.push(format!(
                    "{file}:{l}: {} starts at no box of this page",
                    row[0]
                ));
            }
        }
        bad
    }

    /// The plan's rows and the pages: what is wrong, and the pages not written yet.
    fn problems(&self) -> (Vec<String>, Vec<String>) {
        let (mut bad, mut open, mut planned, mut pages) =
            (vec![], vec![], Names::new(), Names::new());
        let plan = self.files.get(PLAN).map_or("", String::as_str);
        for (i, line) in plan.lines().enumerate() {
            let row = cells(line);
            let Some(page) = quoted(row[0])
                .first()
                .copied()
                .filter(|p| p.ends_with(".md"))
            else {
                continue;
            };
            let mut of_page = Names::new();
            for (kind, cell) in ["kind", "tool", "goal"].iter().zip(row.iter().skip(2)) {
                let names = cell.split(',').map(str::trim).filter(|n| !n.is_empty());
                of_page.extend(names.map(|n| format!("{kind} `{n}`")));
            }
            for one in &of_page {
                if !planned.insert(one.clone()) {
                    bad.push(format!("{PLAN}:{}: {one} is on two pages", i + 1));
                }
            }
            let file = format!("{DIR}{page}");
            match self.files.get(&file) {
                Some(text) => {
                    let mut starts = Names::new();
                    bad.extend(self.page(&file, text, &mut starts));
                    for one in of_page.difference(&starts) {
                        bad.push(format!("{file}: {one} has no `Starts here` row"));
                    }
                    for one in starts.difference(&of_page) {
                        bad.push(format!("{file}: {one} isn't this page's in {PLAN}"));
                    }
                }
                None => open.push(page.to_string()),
            }
            pages.insert(file);
        }
        for f in self.files.keys().filter(|f| f.starts_with(DIR)) {
            if f != PLAN && !pages.contains(f) {
                bad.push(format!("{f} has no row in {PLAN}"));
            }
        }
        let there: Names = [
            ("kind", &self.kinds),
            ("tool", &self.tools),
            ("goal", &self.goals),
        ]
        .iter()
        .flat_map(|(k, names)| names.iter().map(move |n| format!("{k} `{n}`")))
        .collect();
        for one in there.difference(&planned) {
            bad.push(format!("{PLAN}: {one} is on no page"));
        }
        for one in planned.difference(&there) {
            bad.push(format!("{PLAN}: {one} doesn't exist"));
        }
        (bad, open)
    }
}

/// What is wrong in the pages. `files`: every file of the repository; `read` gives one's text.
pub fn problems(files: &[String], read: impl Fn(&str) -> R<String>) -> R<Vec<String>> {
    let mut texts = BTreeMap::new();
    for f in files {
        if (f.starts_with("mod/") && f.ends_with(".lua"))
            || (f.starts_with(RUST) && f.ends_with(".rs"))
            || (f.starts_with(DIR) && f.ends_with(".md"))
        {
            texts.insert(f.clone(), read(f)?);
        }
    }
    let (bad, open) = Tree::new(texts).problems();
    if !open.is_empty() {
        println!("    pages of {DIR} not written yet: {}", open.join(", "));
    }
    Ok(bad)
}

#[cfg(test)]
#[path = "flows_tests.rs"]
mod tests;
