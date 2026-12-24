//! A local nobody reads: a `require` left behind, a value computed and dropped, a last parameter nothing takes. The compiler
//! has settled every scope, so it is read off `luac -l -l`: a local is used when an instruction reads its register while it
//! lives, or a closure that took it reads it. A name starting with `_`, `self`, a module's `M`, and a parameter with a used one
//! after it pass. What there is today is listed in `unused.txt`, which may only shrink.

use std::collections::{BTreeMap, HashMap};

pub(super) const LIST: &str = "rust/crates/xtask/unused.txt";

struct Instruction<'a> {
    line: usize,
    op: &'a str,
    args: Vec<i64>,
    /// `CLOSURE`: the function it makes.
    child: Option<&'a str>,
}

#[derive(Default)]
struct Function<'a> {
    address: &'a str,
    line: usize,
    params: usize,
    code: Vec<Instruction<'a>>,
    /// (name, first and one past the last instruction it lives at).
    locals: Vec<(&'a str, usize, usize)>,
    /// (taken from the maker's registers, else from its upvalues; which).
    upvalues: Vec<(bool, usize)>,
}

fn parse(listing: &str) -> Vec<Function<'_>> {
    let head =
        crate::js_regex!(r"^(?:main|function) <\w+:(\d+),\d+> \(\d+ instructions? at (\w+)\)");
    let params = crate::js_regex!(r"^(\d+)\+? params?,");
    let code = crate::js_regex!(r"^\t\d+\t\[(\d+)\]\t(\w+)\s+([-\d ]*)(?:\t; (\w+))?");
    let mut out: Vec<Function> = vec![];
    let mut section = "";
    for line in listing.lines() {
        if let Some(c) = head.captures(line) {
            out.push(Function {
                address: c.get(2).map_or("", |m| m.as_str()),
                line: c[1].parse().unwrap_or(0),
                ..Default::default()
            });
            section = "";
            continue;
        }
        let Some(f) = out.last_mut() else { continue };
        if let Some(c) = params.captures(line) {
            f.params = c[1].parse().unwrap_or(0);
        } else if let Some(c) = code.captures(line) {
            let op = c.get(2).map_or("", |m| m.as_str());
            f.code.push(Instruction {
                line: c[1].parse().unwrap_or(0),
                op,
                args: c[3]
                    .split_whitespace()
                    .filter_map(|a| a.parse().ok())
                    .collect(),
                child: c.get(4).map(|m| m.as_str()).filter(|_| op == "CLOSURE"),
            });
        } else if !line.starts_with('\t') {
            section = line.split_once(' ').map_or("", |x| x.0);
        } else {
            let row: Vec<&str> = line.split('\t').skip(2).collect();
            let number = |i: usize| row.get(i).and_then(|n| n.parse().ok()).unwrap_or(0);
            match section {
                "locals" => {
                    f.locals
                        .push((row.first().copied().unwrap_or(""), number(1), number(2)))
                }
                "upvalues" => f.upvalues.push((number(1) == 1, number(2))),
                _ => {}
            }
        }
    }
    out
}

/// The registers an instruction reads. (A constant operand is below 0; a loop's own registers belong to no name.)
fn reads(i: &Instruction) -> Vec<usize> {
    let arg = |n: usize| i.args.get(n).copied().unwrap_or(-1);
    let these = |a: &[usize]| {
        a.iter()
            .filter_map(|&n| usize::try_from(arg(n)).ok())
            .collect()
    };
    // (`count` registers from the first operand on; "up to the top" reads at least that one.)
    let from_a = |count: i64| {
        let a = usize::try_from(arg(0)).unwrap_or(0);
        (a..a + usize::try_from(count).unwrap_or(0)).collect::<Vec<_>>()
    };
    match i.op {
        "MOVE" | "UNM" | "NOT" | "LEN" | "TESTSET" => these(&[1]),
        "GETTABUP" => these(&[2]),
        "GETTABLE" | "SELF" | "SETTABUP" | "ADD" | "SUB" | "MUL" | "DIV" | "MOD" | "POW" | "EQ"
        | "LT" | "LE" => these(&[1, 2]),
        "SETTABLE" => these(&[0, 1, 2]),
        "SETUPVAL" | "TEST" => these(&[0]),
        "CONCAT" => {
            (usize::try_from(arg(1)).unwrap_or(0)..=usize::try_from(arg(2)).unwrap_or(0)).collect()
        }
        "CALL" | "TAILCALL" => from_a(arg(1).max(1)),
        "RETURN" if arg(1) != 1 => from_a((arg(1) - 1).max(1)),
        "SETLIST" => from_a(arg(1).max(0) + 1),
        _ => vec![],
    }
}

/// Whether a function reads its upvalue `u`, itself or in one it makes.
fn upvalue_read(all: &[Function], by_address: &HashMap<&str, usize>, f: usize, u: usize) -> bool {
    all[f].code.iter().any(|i| {
        let arg = |n: usize| i.args.get(n).copied().and_then(|a| usize::try_from(a).ok());
        match i.op {
            "GETUPVAL" | "GETTABUP" => arg(1) == Some(u),
            "SETTABUP" => arg(0) == Some(u),
            _ => i.child.and_then(|c| by_address.get(c)).is_some_and(|&c| {
                let mut taken = all[c].upvalues.iter().enumerate();
                taken.any(|(n, x)| *x == (false, u) && upvalue_read(all, by_address, c, n))
            }),
        }
    })
}

/// The line the name is declared on: the compiler gives the last line of what first set it.
fn declared(source: &[&str], name: &str, near: usize) -> usize {
    let word = |line: &str| {
        line.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|w| w == name)
    };
    let opens =
        |line: &str| line.contains("local ") || line.contains("for ") || line.contains("function");
    let found = |n: &usize| source.get(n - 1).is_some_and(|l| opens(l) && word(l));
    let up = (1..=near).rev().find(found);
    up.or_else(|| (near + 1..=source.len()).find(found))
        .unwrap_or(near)
}

/// (line, name, is a parameter) for each local of the listing of `source` that nothing reads.
pub(super) fn never_read(listing: &str, source: &str) -> Vec<(usize, String, bool)> {
    let all = parse(listing);
    let by_address: HashMap<&str, usize> = all
        .iter()
        .enumerate()
        .map(|(n, f)| (f.address, n))
        .collect();
    let source: Vec<&str> = source.lines().collect();
    let mut out = vec![];
    for f in &all {
        // (A local's register: how many are alive where it starts, those declared before it.)
        let register: Vec<usize> = (0..f.locals.len())
            .map(|n| {
                let at = f.locals[n].1;
                f.locals[..n]
                    .iter()
                    .filter(|l| l.1 <= at && at < l.2)
                    .count()
            })
            .collect();
        let live = |r: usize, pc: usize| {
            (0..f.locals.len())
                .find(|&n| register[n] == r && f.locals[n].1 <= pc && pc < f.locals[n].2)
        };
        let mut used = vec![false; f.locals.len()];
        for (pc, i) in f.code.iter().enumerate().map(|(n, i)| (n + 1, i)) {
            for r in reads(i) {
                if let Some(n) = live(r, pc) {
                    used[n] = true;
                }
            }
            let Some(&child) = i.child.and_then(|c| by_address.get(c)) else {
                continue;
            };
            for (u, &(register, index)) in all[child].upvalues.iter().enumerate() {
                if register && upvalue_read(&all, &by_address, child, u) {
                    // (A `local function` that calls itself starts living just after it is made.)
                    if let Some(n) = live(index, pc).or_else(|| live(index, pc + 1)) {
                        used[n] = true;
                    }
                }
            }
        }
        for (n, &(name, start, _)) in f.locals.iter().enumerate() {
            let param = n < f.params;
            let needed = param && (n + 1..f.params).any(|later| used[later]);
            if used[n] || needed || name.starts_with(['_', '(']) || name == "self" || name == "M" {
                continue;
            }
            let line = if param {
                f.line
            } else {
                let set_by = start.checked_sub(2).and_then(|i| f.code.get(i));
                declared(&source, name, set_by.map_or(f.line.max(1), |i| i.line))
            };
            out.push((line, name.to_string(), param));
        }
    }
    out.sort();
    out
}

/// `found`: (file, line, name, is a parameter). `list`: the text of `unused.txt`, a `<file> <name>` a local.
pub(super) fn problems(found: &[(String, usize, String, bool)], list: &str) -> Vec<String> {
    let mut listed: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for line in list.lines().map(|l| l.split('#').next().unwrap_or("")) {
        if let Some((file, name)) = line.trim().split_once(' ') {
            *listed.entry((file, name)).or_default() += 1;
        }
    }
    let mut there: BTreeMap<(&str, &str), Vec<(usize, bool)>> = BTreeMap::new();
    for (file, line, name, param) in found {
        there.entry((file, name)).or_default().push((*line, *param));
    }
    let mut bad = vec![];
    for (key @ (file, name), places) in &there {
        if places.len() <= listed.get(key).copied().unwrap_or(0) {
            continue;
        }
        bad.extend(places.iter().map(|&(line, param)| {
            let what = if param { "parameter" } else { "local" };
            format!("{file}:{line}: {what} `{name}` is never read (drop it, or start its name with `_` where its place is needed)")
        }));
    }
    for (key @ (file, name), &count) in &listed {
        if there.get(key).map_or(0, Vec::len) < count {
            bad.push(format!(
                "{LIST}: `{file} {name}` is listed and no longer there: take it out"
            ));
        }
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::{never_read, problems};

    const SOURCE: &str = r#"local gone = require("scripts.core.util")
local used = require("scripts.core.proto")
local M = {}
local written
local shared = 1
function M.f(first, second, last)
  written = second
  for _, v in pairs(used) do shared = v end
  local t = {
    1,
  }
  return function() return shared end
end
function M:g(_unused) end
local function again(n) return again(n) end
for i = 1, 3 do
  local _ = i
end
for index, value in pairs({}) do print(value) end
return M, again
"#;

    #[test]
    fn what_nothing_reads_is_named_with_its_line_and_what_a_signature_needs_passes() {
        let Ok(luac) = super::super::luac() else {
            println!("NOT CHECKED: no Lua 5.2 compiler");
            return;
        };
        let file = std::env::temp_dir().join(format!("aie-unused-{}.lua", std::process::id()));
        std::fs::write(&file, SOURCE).unwrap();
        let out = super::super::compile(&luac, &file).unwrap();
        std::fs::remove_file(&file).unwrap();
        let found = never_read(&String::from_utf8_lossy(&out.stdout), SOURCE);
        let named: Vec<(usize, &str, bool)> =
            found.iter().map(|x| (x.0, x.1.as_str(), x.2)).collect();
        // (`first` has a used parameter after it, `last` none; `_`, `_unused`, `self` and `M` pass.)
        assert_eq!(
            named,
            [
                (1, "gone", false),
                (4, "written", false),
                (6, "last", true),
                (9, "t", false),
                (19, "index", false),
            ]
        );
    }

    #[test]
    fn the_list_may_only_shrink() {
        let found = vec![("a.lua".to_string(), 3, "x".to_string(), false)];
        assert!(problems(&found, "# why\na.lua x\n").is_empty());
        assert!(problems(&found, "").concat().contains("a.lua:3: local `x`"));
        assert!(problems(&[], "a.lua x\n").concat().contains("take it out"));
    }
}
