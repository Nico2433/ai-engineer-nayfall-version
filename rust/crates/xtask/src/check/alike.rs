//! Copies under other names and sums written twice (a part of `check`), in mod/scripts. A block is 5 counted lines in a row
//! that are the same once local names and numbers are left out (fields, calls after a `.`, strings and the words of Lua
//! stay). A formula is a sum of three operators or more, with two numbers or fields at least, found in two files with only
//! its names left out. What stands is in `alike.txt` and may only shrink. Measured when chosen: 5 lines found 8 copies with
//! renamed names, most of them true (at 4, over a hundred, mostly not); the Rust crates gave mostly struct fields and
//! constants, so they aren't read.
//!
//! Not seen: the same work written another way, a formula split over two lines, and a copy of fewer lines.
use crate::{R, server::root, twice};
use std::collections::{BTreeMap, BTreeSet};

const LIST: &str = "rust/crates/xtask/alike.txt";
/// Counted lines in a row that make a block (identical blocks of 6 are twice.rs's).
const LINES: usize = 5;
const TWICE: usize = 6;

/// What a finding is, as the list writes it: `block <hash> <file> <file>` or `formula <hash>`.
type Found = BTreeMap<String, Vec<String>>;

/// The words of Lua a copy keeps (and `math`, which names what is done).
const KEPT: [&str; 23] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "math", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// A line of `lua_lines` with local names and numbers left out.
fn unnamed(line: &str) -> String {
    let words = crate::js_regex!(r#""(?:\\.|[^"\\])*"|\b\w+\b"#);
    words
        .replace_all(line, |c: &regex::Captures| {
            let (all, at) = (&c[0], c.get(0).map_or(0, |m| m.start()));
            let before = &line[..at];
            let field = before.ends_with(['.', ':']) && !before.ends_with("..");
            let kept = all.starts_with('"') || field || KEPT.contains(&all);
            match all {
                _ if kept => all.to_string(),
                _ if all.starts_with(|c: char| c.is_ascii_digit()) => "0".to_string(),
                _ => "N".to_string(),
            }
        })
        .into_owned()
}

/// The sums of a line of `lua_lines`, their names left out.
fn formulas(line: &str) -> Vec<String> {
    // (Most lines have no three signs a sum could be made of.)
    if line.bytes().filter(|b| b"+-*/^%".contains(b)).count() < 3 {
        return vec![];
    }
    let token = crate::js_regex!(r#""(?:\\.|[^"\\])*"|\.\.\.?|==|~=|<=|>=|\d+(?:\.\d+)?|\w+|\S"#);
    let mut runs: Vec<Vec<&str>> = vec![vec![]];
    let mut operand = false;
    for t in token.find_iter(line).map(|m| m.as_str()) {
        let word = t.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            && (t == "math" || !KEPT.contains(&t));
        let joins = matches!(t, "+" | "-" | "*" | "/" | "^" | "%" | "(" | ")" | ".");
        // (Two operands with nothing between them, as lua_lines writes `a b`, end a sum.)
        if !(word || joins) || word && operand {
            runs.push(vec![]);
        }
        if word || joins {
            runs.last_mut().into_iter().for_each(|r| r.push(t));
        }
        operand = word;
    }
    let operator = |t: &&str| matches!(*t, "+" | "-" | "*" | "/" | "^" | "%");
    runs.into_iter()
        .filter_map(|mut run| {
            while run
                .first()
                .is_some_and(|t| operator(t) && *t != "-" || *t == ")" || *t == ".")
            {
                run.remove(0);
            }
            while run
                .last()
                .is_some_and(|t| operator(t) || *t == "(" || *t == ".")
            {
                run.pop();
            }
            let open = run.iter().filter(|t| **t == "(").count();
            let closed = run.iter().filter(|t| **t == ")").count();
            let sums = run.iter().filter(|t| operator(t)).count();
            let particular = (0..run.len())
                .filter(|&i| {
                    run[i].starts_with(|c: char| c.is_ascii_digit()) || i > 0 && run[i - 1] == "."
                })
                .count();
            (open == closed && sums >= 3 && particular >= 2).then(|| {
                (0..run.len())
                    .map(|i| {
                        let name =
                            run[i].starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
                        match name && !(i > 0 && run[i - 1] == ".") && run[i] != "math" {
                            true => "N",
                            // (A sum of x and its twin of y are one sum.)
                            false if run[i] == "y" => "x",
                            false => run[i],
                        }
                    })
                    .collect()
            })
        })
        .collect()
}

/// `files`: (name under mod/scripts, text). The places of each finding.
fn found(files: &[(String, String)]) -> Found {
    let lines: Vec<Vec<String>> = files
        .iter()
        .map(|(_, text)| crate::text_views::lua_lines(text))
        .collect();
    let exact: Vec<Vec<(String, usize)>> = lines
        .iter()
        .map(|l| {
            let mut counted = twice::counted("x.lua", &l.join("\n"));
            counted.retain(|(line, _)| {
                !crate::js_regex!(r"^local [\w,]+=(?:require\(|[\w.,]+$)").is_match(line)
            });
            counted
        })
        .collect();
    let read: Vec<(&str, Vec<(String, usize)>)> = files
        .iter()
        .zip(&exact)
        .map(|((file, _), l)| {
            (
                file.as_str(),
                l.iter().map(|(line, n)| (unnamed(line), *n)).collect(),
            )
        })
        .collect();
    let at = |file: &str, line: usize| -> Vec<&str> {
        let f = files.iter().position(|(name, _)| name == file).unwrap_or(0);
        exact[f]
            .iter()
            .skip_while(|(_, n)| *n < line)
            .map(|(l, _)| l.as_str())
            .collect()
    };
    let mut out = Found::new();
    for h in twice::blocks(&read, LINES) {
        let (a, b) = (at(&h.a.0, h.a.1), at(&h.b.0, h.b.1));
        if h.lines >= TWICE && a.get(..h.lines) == b.get(..h.lines) {
            continue;
        }
        out.entry(format!("block {:016x} {} {}", h.hash, h.a.0, h.b.0))
            .or_default()
            .push(format!(
                "{}:{} and {}:{} ({} lines)",
                h.a.0, h.a.1, h.b.0, h.b.1, h.lines
            ));
    }
    let mut sums: BTreeMap<String, (BTreeSet<&str>, Vec<String>)> = BTreeMap::new();
    for ((file, _), lines) in files.iter().zip(&lines) {
        for (n, line) in (1..).zip(lines) {
            for f in formulas(line) {
                let (in_files, places) = sums.entry(f).or_default();
                in_files.insert(file);
                places.push(format!("{file}:{n}"));
            }
        }
    }
    for (sum, (in_files, places)) in sums {
        if in_files.len() > 1 {
            out.insert(format!("formula {:016x}", twice::hash(&[&sum])), places);
        }
    }
    out
}

fn problems(found: &Found, list: &str) -> Vec<String> {
    let mut bad = vec![];
    let mut listed = BTreeMap::new();
    for line in list
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let entry = crate::js_regex!(
            r"^(\d+) (block [0-9a-f]{16} [\w/]+ [\w/]+|formula [0-9a-f]{16}): [^?].*$"
        );
        match entry.captures(line) {
            Some(c) => {
                listed.insert(c[2].to_string(), c[1].parse::<usize>().unwrap_or(0));
            }
            None => bad.push(format!(
                "{LIST}: not `<times> block|formula …: <why>`: {line}"
            )),
        }
    }
    for (what, places) in found {
        let was = listed.get(what).copied().unwrap_or(0);
        if places.len() > was {
            let kind = match what.starts_with("block") {
                true => "a block copied, its names or numbers changed",
                false => "a sum written in two files",
            };
            bad.push(format!(
                "{kind}, {} time(s) with {was} listed: {}: give it one owner and ask that [{what}]",
                places.len(),
                places.join(", ")
            ));
        } else if places.len() < was {
            bad.push(format!(
                "{LIST}: {what}: now {}, not {was}: lower it",
                places.len()
            ));
        }
    }
    for what in listed.keys().filter(|k| !found.contains_key(*k)) {
        bad.push(format!("{LIST}: {what} is gone: take it out"));
    }
    bad
}

pub fn check() -> R<()> {
    println!("==> copies under other names, sums written twice");
    let repo = root();
    let files = crate::size::scripts(&repo)?;
    let list = crate::disk::text(&repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let bad = problems(&found(&files), &list);
    if !bad.is_empty() {
        return Err(format!(
            "copies and sums: {} problem(s)\n  {}\n  (Not seen: the same work written another way.)",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    copies and sums: none new");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(texts: &[&str]) -> Vec<(String, String)> {
        texts
            .iter()
            .enumerate()
            .map(|(i, t)| (format!("a/x{i}"), t.to_string()))
            .collect()
    }

    fn block(name: &str, field: &str, n: usize) -> String {
        format!(
            "local {name}=0\nfor i=1,{n} do\n  {name}={name}+f(i)\n  if {name}>{n} then break end\n  g({name}.{field})\n  h(i)\nend\n"
        )
    }

    #[test]
    fn a_copy_under_other_names_is_found_and_other_fields_are_not() {
        let renamed = found(&files(&[&block("sum", "x", 3), &block("total", "x", 40)]));
        assert_eq!(renamed.len(), 1, "{renamed:?}");
        assert!(renamed.keys().all(|k| k.starts_with("block ")));
        let other = found(&files(&[
            &block("sum", "x", 3),
            &block("sum", "y", 3)
                .replace("g(", "k(")
                .replace("h(i)", "m.n(i)"),
        ]));
        assert_eq!(other, Found::new());
    }

    #[test]
    fn a_sum_in_two_files_is_found_and_a_plain_one_is_not() {
        let near = "local d=(a.x-b.x)^2+(a.y-b.y)^2";
        let two = found(&files(&[near, "if (p.x-q.x)^2+(p.y-q.y)^2<r then end"]));
        assert_eq!(two.len(), 1, "{two:?}");
        assert_eq!(found(&files(&[near, "local s=a+b+c+d"])), Found::new());
        assert_eq!(found(&files(&[&format!("{near}\n{near}")])), Found::new());
    }

    #[test]
    fn what_stands_is_listed_with_its_why_and_only_shrinks() {
        let mut now = Found::new();
        now.insert(
            "formula 00000000000000aa".into(),
            vec!["a:1".into(), "b:2".into()],
        );
        let row = |n| format!("# c\n{n} formula 00000000000000aa: why\n");
        assert!(problems(&now, &row(2)).is_empty());
        for (list, word) in [
            (row(1), "with 1 listed"),
            (row(3), "lower it"),
            ("2 formula 00000000000000aa: ?\n".into(), "not `<times>"),
        ] {
            assert!(problems(&now, &list)[0].contains(word), "{list}");
        }
        assert!(problems(&Found::new(), &row(2))[0].contains("is gone"));
        assert!(problems(&now, "")[0].contains("with 0 listed"));
    }
}
