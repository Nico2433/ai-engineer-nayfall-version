//! One function, defined once (a part of `check`). A second definition replaces the first without a word: two branches each added
//! an `M.stands` to one file, git joined both, and column growth and the boiler feed broke (2026-12-25). Red are a table's
//! function defined twice in a file (as is an export or a number written twice outside any block: `M.NEAR = 8`, and `M.NEAR = 100`
//! two hundred lines on), and a field that two files put on one shared table, through `init` or as a file that returns a
//! `function(M, H)`. What is meant to override is in `defined.txt`. Not seen: a field set through a computed key, and a table
//! put together by another road than those two.
use crate::{R, server::root, text_views::lua_lines};
use std::collections::{BTreeMap, BTreeSet};

const LIST: &str = "rust/crates/xtask/defined.txt";

/// (the file or hub it is listed under, `table.name`) and where it is defined: (file, line).
type Found = BTreeMap<(String, String), BTreeSet<(String, usize)>>;

/// The `(table, name)` a line defines as a function.
fn functions(line: &str) -> Vec<(&str, &str)> {
    let define =
        crate::js_regex!(r"(?:^|[^\w.:])(?:function (\w+)[.:](\w+)\(|(\w+)\.(\w+)=function\b)");
    define
        .captures_iter(line)
        .filter_map(|c| {
            let table = c.get(1).or(c.get(3))?.as_str();
            Some((table, c.get(2).or(c.get(4))?.as_str()))
        })
        .collect()
}

/// Every `(table, name)` a line defines or sets as it begins (`a.x,a.y=..`).
fn fields(line: &str) -> Vec<(&str, &str)> {
    let mut out = functions(line);
    let set = crate::js_regex!(r"^((?:\w+\.\w+,)*\w+\.\w+)=(?:[^=]|$)");
    if let Some(left) = set.captures(line).and_then(|c| c.get(1)) {
        out.extend(left.as_str().split(',').filter_map(|f| f.split_once('.')));
    }
    out
}

/// Twice in one file: functions, and exports and numbers outside any block (`M.x = P.x`, `M.x = x`, `M.X = 8`, unindented) that say something else.
/// (The same export written twice replaces nothing.)
fn twice_in_a_file(file: &str, text: &str, lines: &[String], found: &mut Found) {
    let export = crate::js_regex!(r"^(\w+\.\w+)=(?:[A-Za-z_]\w*(?:\.\w+)?|-?[\d.]+)$");
    let mut exported = BTreeSet::new();
    for (i, (line, raw)) in lines.iter().zip(text.lines()).enumerate() {
        let mut here: Vec<String> = functions(line)
            .iter()
            .map(|(table, name)| format!("{table}.{name}"))
            .collect();
        if !raw.starts_with(char::is_whitespace)
            && let Some(c) = export.captures(line)
            && exported.insert(line.as_str())
        {
            here.push(c[1].to_string());
        }
        for field in here {
            let key = (file.to_string(), field);
            found
                .entry(key)
                .or_default()
                .insert((file.to_string(), i + 1));
        }
    }
}

/// The modules `hub` hands its tables to: (module, whether the first argument is its `M`, whether the second is `shared`).
fn handed(lines: &[String]) -> Vec<(String, bool, bool)> {
    let named = crate::js_regex!(r#"^local (\w+)=require\("scripts\.([\w.]+)"\)$"#);
    let locals: BTreeMap<&str, &str> = lines
        .iter()
        .filter_map(|l| named.captures(l))
        .filter_map(|c| Some((c.get(1)?.as_str(), c.get(2)?.as_str())))
        .collect();
    let call =
        crate::js_regex!(r#"(?:require\("scripts\.([\w.]+)"\)(?:\.init)?|\b(\w+)\.init)\(([^)]*)"#);
    lines
        .iter()
        .flat_map(|l| call.captures_iter(l))
        .filter_map(|c| {
            let module = match c.get(1) {
                Some(m) => m.as_str(),
                None => locals.get(c.get(2)?.as_str())?,
            };
            let mut args = c.get(3)?.as_str().split(',');
            let (m, shared) = (args.next() == Some("M"), args.next() == Some("shared"));
            (m || shared).then(|| (module.replace('.', "/"), m, shared))
        })
        .collect()
}

/// What `module` puts on the hub's tables when its `init`, or the function it returns, is called: by the parameters and the names they are kept under, and by
/// copying its own table's functions across (`for k, v in pairs(P) do M[k] = v end`).
fn put(lines: &[String], m: bool, shared: bool) -> Vec<(&'static str, String, usize)> {
    let init = crate::js_regex!(r"^(?:function (\w+)\.init|return function)\(([^)]*)\)");
    let Some(head) = lines.iter().find_map(|l| init.captures(l)) else {
        return vec![];
    };
    let own = head.get(1).map_or("", |c| c.as_str());
    let params: Vec<&str> = head[2].split(',').collect();
    let mut tables: BTreeMap<&str, &'static str> = BTreeMap::new();
    for (i, (wanted, kind)) in [(m, "M"), (shared, "shared")].into_iter().enumerate() {
        if let Some(p) = params.get(i).filter(|_| wanted) {
            tables.insert(p, kind);
        }
    }
    let keep = crate::js_regex!(r"^(\w+(?:,\w+)*)=(\w+(?:,\w+)*)$");
    for c in lines.iter().filter_map(|l| keep.captures(l)) {
        let (left, right) = (c.get(1), c.get(2));
        let pairs = left.zip(right).map(|(l, r)| {
            l.as_str()
                .split(',')
                .zip(r.as_str().split(','))
                .collect::<Vec<_>>()
        });
        for (name, from) in pairs.unwrap_or_default() {
            if let Some(&kind) = tables.get(from) {
                tables.insert(name, kind);
            }
        }
    }
    let copies = lines
        .iter()
        .any(|l| l.contains(&format!("in pairs({own})do")))
        && lines.iter().any(|l| {
            tables
                .iter()
                .any(|(t, kind)| *kind == "M" && l.contains(&format!("{t}[")))
        });
    let mut out = vec![];
    for (i, line) in lines.iter().enumerate() {
        for (table, name) in fields(line) {
            if let Some(&kind) = tables.get(table) {
                out.push((kind, name.to_string(), i + 1));
            } else if copies && table == own && name != "init" {
                out.push(("M", name.to_string(), i + 1));
            }
        }
    }
    out
}

/// Fields two files put on one hub's table.
fn across(files: &BTreeMap<String, Vec<String>>, found: &mut Found) {
    for (hub, lines) in files {
        let parts = handed(lines);
        if parts.is_empty() {
            continue;
        }
        let mut all: Found = BTreeMap::new();
        let mut add = |kind: &str, name: &str, file: &str, line: usize| {
            let key = (hub.clone(), format!("{kind}.{name}"));
            all.entry(key).or_default().insert((file.to_string(), line));
        };
        for (i, line) in lines.iter().enumerate() {
            for (table, name) in fields(line) {
                if table == "M" || table == "shared" {
                    add(table, name, hub, i + 1);
                }
            }
        }
        for (module, m, shared) in parts {
            if let Some(part) = files.get(&module) {
                for (kind, name, line) in put(part, m, shared) {
                    add(kind, &name, &module, line);
                }
            }
        }
        all.retain(|_, at| at.iter().any(|a| a.0 != at.first().map_or("", |f| &f.0)));
        for (key, at) in all {
            found.entry(key).or_default().extend(at);
        }
    }
}

/// `<file or hub> <table.name>` a line; `#` starts a comment.
fn listed(text: &str) -> R<BTreeSet<(String, String)>> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(|l| match l.split_whitespace().collect::<Vec<_>>()[..] {
            [file, field] => Ok((file.to_string(), field.to_string())),
            _ => Err(format!("{LIST}: not `<file or hub> <table.name>`: {l}")),
        })
        .collect()
}

/// `files`: (name under mod/scripts without `.lua`, text).
fn problems(files: &[(String, String)], list: &BTreeSet<(String, String)>) -> Vec<String> {
    let mut found: Found = BTreeMap::new();
    let lines: BTreeMap<String, Vec<String>> = files
        .iter()
        .map(|(name, text)| (name.clone(), lua_lines(text)))
        .collect();
    for (name, text) in files {
        twice_in_a_file(name, text, &lines[name], &mut found);
    }
    across(&lines, &mut found);
    found.retain(|_, at| at.len() > 1);
    let mut bad: Vec<String> = found
        .iter()
        .filter(|(key, _)| !list.contains(*key))
        .map(|((under, field), at)| {
            let at: Vec<String> = at.iter().map(|(f, l)| format!("mod/scripts/{f}.lua:{l}")).collect();
            format!(
                "{field} ({under}) is defined at {}: the later one replaces the other without a word (keep one; meant so: `{under} {field}` in {LIST})",
                at.join(" and ")
            )
        })
        .collect();
    bad.extend(
        list.iter()
            .filter(|key| !found.contains_key(*key))
            .map(|(under, field)| {
                format!("{LIST}: {under} {field} is defined once now, take it off")
            }),
    );
    bad
}

pub fn check() -> R<()> {
    println!("==> one function, defined once");
    let repo = root();
    let files = crate::size::scripts(&repo)?;
    let text = crate::disk::text(&repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let bad = problems(&files, &listed(&text)?);
    if !bad.is_empty() {
        return Err(format!(
            "one function, defined once: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    one function, defined once: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(files: &[(&str, &str)], list: &str) -> Vec<String> {
        let files: Vec<(String, String)> = files
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect();
        problems(&files, &listed(list).unwrap())
    }

    #[test]
    fn a_function_written_twice_in_a_file_is_named_however_it_is_written() {
        for second in [
            "function M.stands(goal) end",
            "M.stands = function() end",
            "function M:stands() end",
            "M[\"stands\"] = function() end",
            "M.stands = P.stands",
        ] {
            let text = format!("function M.stands() end\nlocal x = 1\n{second}\n");
            let said = told(&[("production/parts", &text)], "");
            assert_eq!(said.len(), 1, "{second}: {said:?}");
            assert!(said[0].starts_with("M.stands (production/parts) is defined at mod/scripts/production/parts.lua:1 and mod/scripts/production/parts.lua:3:"), "{said:?}");
        }
        // (A mention in a comment, another table's, a deeper field, data set again inside a function: none of them.)
        let text = "function M.stands() end\n-- function M.stands()\nfunction P.stands() end\nfunction M.a.stands() end\nfunction M.f()\n  M.seen = {}\n  M.seen = nil\nend\n";
        assert_eq!(told(&[("a", text)], ""), Vec::<String>::new());
        assert_eq!(
            told(&[("a", "P.x = x\nlocal y\nP.x = x\n")], ""),
            Vec::<String>::new()
        );
        assert_eq!(told(&[("a", "P.x = x\nP.x = y\n")], "").len(), 1);
        assert_eq!(told(&[("a", "M.NEAR = 8\nM.NEAR = 100\n")], "").len(), 1);
        let both = "function M.f() end\nfunction M.f() end\n";
        assert_eq!(told(&[("a", both)], "a M.f"), Vec::<String>::new());
        assert_eq!(
            told(&[("a", "function M.f() end\n")], "a M.f"),
            ["rust/crates/xtask/defined.txt: a M.f is defined once now, take it off"]
        );
    }

    #[test]
    fn two_parts_of_one_hub_that_put_the_same_field_on_its_tables_are_named() {
        let hub = "local M, shared = {}, {}\nrequire(\"scripts.x.a\").init(M, shared)\nlocal b = require(\"scripts.x.b\")\nb.init(M, shared)\nfunction M.own() end\n";
        let part = |body: &str| {
            format!("local P = {{}}\nfunction P.init(M, shared)\n{body}\nend\nreturn P\n")
        };
        let said =
            |a: &str, b: &str| told(&[("x/hub", hub), ("x/a", &part(a)), ("x/b", &part(b))], "");
        assert_eq!(
            said("function M.one() end", "function M.two() end"),
            Vec::<String>::new()
        );
        assert_eq!(said("function M.one() end", "M.one = one").len(), 1);
        assert_eq!(
            said("shared.box = box", "shared.clear, shared.box = clear, box").len(),
            1
        );
        assert_eq!(said("function M.own() end", "").len(), 1);
        // (A part that is one function.)
        let hub_of = "local M, shared = {}, {}\nrequire(\"scripts.x.a\")(M, shared)\nrequire(\"scripts.x.b\")(M, shared)\n";
        let one = |body: &str| format!("return function(M, H)\n{body}\nend\n");
        let (a, b) = (one("M.NEAR = 8"), one("M.NEAR = 100"));
        let near = told(&[("x/hub", hub_of), ("x/a", &a), ("x/b", &b)], "");
        assert_eq!(near.len(), 1, "{near:?}");
        // (Under another name, and by copying the part's own functions across.)
        let kept = "local P = {}\nlocal F\nfunction P.init(facade)\n  F = facade\n  for k, v in pairs(P) do if k ~= \"init\" then F[k] = v end end\nend\nfunction P.look() end\n";
        let other = part("function M.look() end");
        let said = told(&[("x/hub", hub), ("x/a", kept), ("x/b", &other)], "");
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].starts_with("M.look (x/hub)"), "{said:?}");
        assert_eq!(
            told(
                &[("x/hub", hub), ("x/a", kept), ("x/b", &other)],
                "x/hub M.look"
            ),
            Vec::<String>::new()
        );
    }
}
