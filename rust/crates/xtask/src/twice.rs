//! No block of code written twice (a part of `check`): so many lines the same in a row at two places of the mod's Lua or
//! the crates' Rust, which a clean merge of two lanes can leave behind. Lines are compared without their indentation; blank
//! lines, comments, lines of closing words and brackets only, and imports don't count. What stands already is in
//! `twice.txt`, keyed by the two files and the block's text, never by line numbers; it may only shrink.
use crate::{R, server::root};
use std::collections::{BTreeMap, HashMap};

/// Counted lines in a row that make a block.
const LUA: usize = 6;
/// (Parameter lists and struct fields repeat honestly up to seven lines.)
const RUST: usize = 8;
const LIST: &str = "rust/crates/xtask/twice.txt";

/// Two places holding the same block: (file, line) each, how many counted lines, their hash and the first of them.
#[derive(Debug)]
pub(crate) struct Hit {
    pub(crate) a: (String, usize),
    pub(crate) b: (String, usize),
    pub(crate) lines: usize,
    pub(crate) hash: u64,
    first: String,
}

/// (hash, file, file)
type Key = (u64, String, String);

/// Whether a file is looked at: the mod's Lua and the crates' `src`, without tests, test suites and sample data.
fn looked_at(path: &str) -> bool {
    if path.ends_with(".lua") {
        return path.starts_with("mod/");
    }
    let Some(inside) = path
        .strip_prefix("rust/crates/")
        .and_then(|p| p.split_once("/src/"))
        .map(|p| p.1)
    else {
        return false;
    };
    let test = inside.split('/').any(|part| {
        let stem = part.trim_end_matches(".rs");
        ["tests", "fixtures", "suites", "smoke", "smoke_settings"].contains(&stem)
            || stem.ends_with("_tests")
    });
    path.ends_with(".rs") && !test
}

/// A Lua line that only names what another module has: a `require`, or `local x = shared.x`.
fn imports(line: &str) -> bool {
    if crate::js_regex!(r"^local [\w ,]+=\s*require\(").is_match(line) {
        return true;
    }
    let Some(c) = crate::js_regex!(r"^local ([\w ,]+?) = ([\w.]+(?:, [\w.]+)*)$").captures(line)
    else {
        return false;
    };
    let names: Vec<&str> = c[1].split(',').map(str::trim).collect();
    let values: Vec<&str> = c[2].split(", ").collect();
    names.len() == values.len()
        && names
            .iter()
            .zip(values)
            .all(|(n, v)| v.rsplit_once('.').is_some_and(|(_, field)| field == *n))
}

/// The lines of a file that count, without their indentation, each with its number.
pub(crate) fn counted(path: &str, text: &str) -> Vec<(String, usize)> {
    let lua = path.ends_with(".lua");
    let (comment, open, close) = if lua {
        ("--", "--[[", "]]")
    } else {
        ("//", "/*", "*/")
    };
    let closing = crate::js_regex!(r"\b(end|else|do|then)\b|[{}()\[\],;?\s]");
    let using = crate::js_regex!(r"^(pub(\([a-z]+\))? )?use ");
    let mut out = vec![];
    let mut lines = text.lines().enumerate().peekable();
    while let Some((i, raw)) = lines.next() {
        let line = raw.trim();
        if line.starts_with(open) {
            if !line.contains(close) {
                lines.find(|(_, l)| l.contains(close));
            }
        } else if !lua
            && line == "#[cfg(test)]"
            && lines.peek().is_some_and(|(_, l)| {
                l.trim_start()
                    .trim_start_matches("pub ")
                    .starts_with("mod ")
                    && l.ends_with('{')
            })
        {
            // (A test module in the file: up to its closing brace.)
            let end = format!("{}}}", &raw[..raw.len() - raw.trim_start().len()]);
            lines.find(|(_, l)| *l == end);
        } else if !lua && using.is_match(line) {
            if !line.ends_with(';') {
                lines.find(|(_, l)| l.trim_end().ends_with(';'));
            }
        } else if !(line.starts_with(comment)
            || closing.replace_all(line, "").is_empty()
            || lua && imports(line))
        {
            out.push((line.to_string(), i + 1));
        }
    }
    out
}

/// FNV-1a: the same on every machine and toolchain.
pub(crate) fn hash(lines: &[&str]) -> u64 {
    lines
        .iter()
        .flat_map(|l| l.bytes().chain(*b"\n"))
        .fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Every pair of places holding the same block, once, at its longest. `files`: (path, text).
fn hits(files: &[(String, String)]) -> Vec<Hit> {
    let mut out = vec![];
    for (ext, least) in [(".lua", LUA), (".rs", RUST)] {
        let read: Vec<(&str, Vec<(String, usize)>)> = files
            .iter()
            .filter(|(p, _)| p.ends_with(ext))
            .map(|(p, text)| (p.as_str(), counted(p, text)))
            .collect();
        out.extend(blocks(&read, least));
    }
    out
}

/// Every pair of places holding the same `least` lines in `read`: (path, its counted lines).
pub(crate) fn blocks(read: &[(&str, Vec<(String, usize)>)], least: usize) -> Vec<Hit> {
    let mut out = vec![];
    let texts: Vec<Vec<&str>> = read
        .iter()
        .map(|(_, l)| l.iter().map(|x| x.0.as_str()).collect())
        .collect();
    let mut seen: HashMap<&[&str], Vec<(usize, usize)>> = HashMap::new();
    for (f, lines) in texts.iter().enumerate() {
        for (j, window) in lines.windows(least).enumerate() {
            let before = seen.entry(window).or_default();
            for &(e, i) in before.iter() {
                let (a, b) = (&texts[e], lines);
                // (A match that starts a line earlier holds this one.)
                if i > 0 && j > 0 && a[i - 1] == b[j - 1] {
                    continue;
                }
                let mut n = 0;
                while i + n < a.len()
                    && j + n < b.len()
                    && a[i + n] == b[j + n]
                    && (e != f || i + n < j)
                {
                    n += 1;
                }
                if n >= least {
                    out.push(Hit {
                        a: (read[e].0.to_string(), read[e].1[i].1),
                        b: (read[f].0.to_string(), read[f].1[j].1),
                        lines: n,
                        hash: hash(&a[i..i + n]),
                        first: a[i].to_string(),
                    });
                }
            }
            before.push((f, j));
        }
    }
    out
}

/// The list: `<pairs> <hash> <file> <file>` per line; `#` starts a comment.
fn listed(text: &str) -> R<BTreeMap<Key, usize>> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut w = l.split_whitespace();
            let row = (|| {
                let pairs = w.next()?.parse().ok()?;
                let hash = u64::from_str_radix(w.next()?, 16).ok()?;
                let key = (hash, w.next()?.to_string(), w.next()?.to_string());
                w.next().is_none().then_some((key, pairs))
            })();
            row.ok_or_else(|| format!("{LIST}: not `<pairs> <hash> <file> <file>`: {l}"))
        })
        .collect()
}

/// What is wrong with the blocks found against the list.
fn problems(hits: &[Hit], list: &BTreeMap<Key, usize>) -> Vec<String> {
    let mut found: BTreeMap<Key, Vec<&Hit>> = BTreeMap::new();
    for h in hits {
        let key = (h.hash, h.a.0.clone(), h.b.0.clone());
        found.entry(key).or_default().push(h);
    }
    let mut bad = vec![];
    for (key, pairs) in &found {
        if pairs.len() > list.get(key).copied().unwrap_or(0) {
            bad.extend(pairs.iter().map(|h| {
                format!(
                    "{}:{} and {}:{}: {} lines written twice, from `{}` [{:016x}]: give them one owner",
                    h.a.0, h.a.1, h.b.0, h.b.1, h.lines, h.first, h.hash
                )
            }));
        }
    }
    for (key, &was) in list {
        let now = found.get(key).map_or(0, Vec::len);
        let (hash, a, b) = key;
        if now == 0 {
            bad.push(format!(
                "{a} and {b}: the block [{hash:016x}] is gone: take it out of {LIST}"
            ));
        } else if now < was {
            bad.push(format!(
                "{a} and {b}: [{hash:016x}] is now {now} pair(s): lower its number in {LIST}"
            ));
        }
    }
    bad
}

pub fn check() -> R<()> {
    println!("==> blocks written twice");
    let repo = root();
    let mut paths = crate::size::sources(&repo)?;
    paths.retain(|p| looked_at(p));
    paths.sort();
    // (A file removed and not yet staged is still listed.)
    let files: Vec<(String, String)> = paths
        .into_iter()
        .filter_map(|p| {
            let text = crate::disk::text(&repo.join(&p)).ok()?;
            Some((p, text))
        })
        .collect();
    let text = crate::disk::text(&repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let bad = problems(&hits(&files), &listed(&text)?);
    if !bad.is_empty() {
        return Err(format!(
            "blocks written twice: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    blocks written twice: none new");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Hit, LUA, RUST, hits, listed, looked_at, problems};

    /// `n` different lines of Lua, each after `indent`.
    fn block(n: usize, indent: &str) -> String {
        (0..n)
            .map(|i| format!("{indent}local v{i} = f({i})\n"))
            .collect()
    }

    fn found(files: &[(&str, String)]) -> Vec<Hit> {
        let files: Vec<(String, String)> = files
            .iter()
            .map(|(p, t)| (p.to_string(), t.clone()))
            .collect();
        hits(&files)
    }

    #[test]
    fn a_block_twice_is_told_once_at_its_longest() {
        let twice = format!("{}x = 1\n{}", block(9, ""), block(9, "  "));
        let one = found(&[("mod/a.lua", twice)]);
        assert_eq!(one.len(), 1, "{one:?}");
        assert_eq!((one[0].a.1, one[0].b.1, one[0].lines), (1, 11, 9));
        assert_eq!(one[0].first, "local v0 = f(0)");
        // Another indentation, a comment, a blank and a closing line in between.
        let other = block(LUA, "\t\t").replacen('\n', "\n  -- why\n\n  end)\n", 1);
        let two = found(&[("mod/a.lua", block(LUA, "")), ("mod/b.lua", other)]);
        assert_eq!(two.len(), 1, "{two:?}");
        assert_eq!((two[0].b.0.as_str(), two[0].lines), ("mod/b.lua", LUA));
    }

    #[test]
    fn a_shorter_run_and_imports_pass() {
        let short = block(LUA - 1, "");
        assert!(found(&[("mod/a.lua", short.clone()), ("mod/b.lua", short)]).is_empty());
        let head: String = (0..9)
            .map(|i| {
                format!("local m{i} = require(\"scripts.m{i}\")\n  local f{i} = shared.f{i}\n")
            })
            .collect();
        assert!(found(&[("mod/a.lua", head.clone()), ("mod/b.lua", head)]).is_empty());
        let used = "use a::{\n  b,\n  c,\n  d,\n  e,\n  f,\n  g,\n  h,\n  i,\n};\n".to_string();
        let tests = format!("#[cfg(test)]\nmod tests {{\n{}}}\n", block(RUST, "    "));
        let rust = |path| (path, used.clone() + &tests);
        assert!(found(&[rust("a.rs"), rust("b.rs")]).is_empty());
        let code = block(RUST, "");
        assert_eq!(found(&[("a.rs", code.clone()), ("b.rs", code)]).len(), 1);
    }

    #[test]
    fn what_is_listed_stands_until_it_is_gone() {
        let two = [("mod/a.lua", block(LUA, "")), ("mod/b.lua", block(LUA, ""))];
        let found = found(&two);
        let row = format!("{:016x} mod/a.lua mod/b.lua", found[0].hash);
        let list = |pairs| listed(&format!("# c\n{pairs} {row}\n")).unwrap();
        assert!(problems(&found, &list(1)).is_empty());
        let told = |found, list, word: &str| {
            let bad = problems(found, &list);
            assert!(bad.len() == 1 && bad[0].contains(word), "{bad:?}");
        };
        told(&found, Default::default(), "mod/a.lua:1 and mod/b.lua:1");
        told(&[], list(1), "take it out");
        told(&found, list(2), "lower its number");
        assert!(listed("1 zz a b").is_err());
    }

    #[test]
    fn tests_and_suites_are_not_looked_at() {
        for path in ["mod/scripts/a.lua", "rust/crates/x/src/a/b.rs"] {
            assert!(looked_at(path), "{path}");
        }
        for path in [
            "rust/crates/x/tests/a.rs",
            "rust/crates/x/src/a/tests.rs",
            "rust/crates/x/src/a_tests/b.rs",
            "rust/crates/xtask/src/suites/game.rs",
            "docs/a.lua",
        ] {
            assert!(!looked_at(path), "{path}");
        }
    }
}
