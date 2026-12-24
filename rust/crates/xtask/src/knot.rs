//! How the core's modules lean on each other (a part of `check`): no ring of modules that reach each other (a knot) is
//! larger than `LIMIT`. A module is a file or folder right under `engineer-core/src`; it reaches another by naming it after
//! `crate::`, outside its tests.
use crate::{R, server::root, text_views::rust_code};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

/// The agent, its compaction, handoff and rewound belong together; nothing else may join them or make another like them.
const LIMIT: usize = 4;
const CORE: &str = "rust/crates/engineer-core/src/";

type Uses = BTreeMap<String, BTreeSet<String>>;

/// The modules each module names, from the core's files (their paths under `src/`, and their text).
fn uses(files: &[(String, String)]) -> Uses {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\bcrate::(\{(?:[^{}]|\{[^{}]*\})*\}|\w+)").expect("fixed pattern")
    });
    static INNER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\{[^{}]*\}").expect("fixed pattern"));
    let module = |path: &str| {
        let first = path.split('/').next().unwrap_or(path);
        first.strip_suffix(".rs").unwrap_or(first).to_string()
    };
    let tests = |path: &str| {
        path.split('/')
            .any(|part| part.trim_end_matches(".rs").ends_with("tests"))
    };
    let kept = || files.iter().filter(|(path, _)| !tests(path));
    let known: BTreeSet<String> = kept()
        .map(|(p, _)| module(p))
        .filter(|m| m != "lib")
        .collect();
    let mut out: Uses = known.iter().map(|m| (m.clone(), BTreeSet::new())).collect();
    for (path, text) in kept() {
        let from = module(path);
        let Some(named) = out.get_mut(&from) else {
            continue;
        };
        let code = text.split("#[cfg(test)]\nmod ").next().unwrap_or(text);
        let code: String = code.lines().map(rust_code).collect::<Vec<_>>().join("\n");
        for found in NAMED.captures_iter(&code) {
            let one = &found[1];
            let names: Vec<String> = match one.strip_prefix('{') {
                Some(list) => INNER
                    .replace_all(list.trim_end_matches('}'), "")
                    .split(',')
                    .map(|n| n.split("::").next().unwrap_or("").trim().to_string())
                    .collect(),
                None => vec![one.to_string()],
            };
            named.extend(
                names
                    .into_iter()
                    .filter(|n| *n != from && known.contains(n)),
            );
        }
    }
    out
}

/// Each set of modules that all reach each other.
fn knots(uses: &Uses) -> Vec<BTreeSet<&str>> {
    let reached = |from: &str| {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut left: Vec<&str> = vec![from];
        while let Some(at) = left.pop() {
            for next in uses.get(at).into_iter().flatten() {
                if seen.insert(next) {
                    left.push(next);
                }
            }
        }
        seen
    };
    let all: BTreeMap<&str, BTreeSet<&str>> =
        uses.keys().map(|m| (m.as_str(), reached(m))).collect();
    let mut out: Vec<BTreeSet<&str>> = vec![];
    for (&module, far) in &all {
        if !far.contains(module) || out.iter().any(|k| k.contains(module)) {
            continue;
        }
        out.push(
            far.iter()
                .copied()
                .filter(|m| all[m].contains(module))
                .collect(),
        );
    }
    out
}

/// What is wrong: each knot over the limit, with who names whom in it.
fn problems(uses: &Uses) -> Vec<String> {
    let big = knots(uses).into_iter().filter(|k| k.len() > LIMIT);
    big.map(|knot| {
        let inside = |m: &str| {
            let to = uses[m].iter().map(String::as_str);
            let to: Vec<&str> = to.filter(|n| knot.contains(n)).collect();
            format!("    {m} -> {}", to.join(", "))
        };
        format!(
            "{} modules of the core all reach each other (at most {LIMIT} may): move what the lower one needs down\n{}",
            knot.len(),
            knot.iter().map(|m| inside(m)).collect::<Vec<_>>().join("\n")
        )
    })
    .collect()
}

pub fn check() -> R<()> {
    println!("==> the core's modules");
    let repo = root();
    let mut files = vec![];
    for path in crate::size::sources(&repo)? {
        let Some(under) = path.strip_prefix(CORE) else {
            continue;
        };
        // (A file removed and not yet staged is still listed.)
        if let Ok(text) = std::fs::read_to_string(repo.join(&path)) {
            files.push((under.to_string(), text));
        }
    }
    let bad = problems(&uses(&files));
    if !bad.is_empty() {
        return Err(format!(
            "modules: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    modules: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, problems, uses};

    /// Modules `m0`..`m<n-1>`, each naming the next and the last the first: a ring of `n`.
    fn ring(n: usize) -> Vec<(String, String)> {
        (0..n)
            .map(|i| {
                let next = (i + 1) % n;
                (format!("m{i}.rs"), format!("use crate::m{next}::X;\n"))
            })
            .collect()
    }

    #[test]
    fn a_ring_of_modules_over_the_limit_is_told_with_who_names_whom() {
        assert!(problems(&uses(&ring(LIMIT))).is_empty());
        let bad = problems(&uses(&ring(LIMIT + 1)));
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].contains("m0 -> m1"), "{bad:?}");
    }

    #[test]
    fn groups_folders_and_what_is_only_said_or_tested() {
        let file = |p: &str, t: &str| (p.to_string(), t.to_string());
        let found = uses(&[
            file("a/inner.rs", "use crate::{b::{X, Y}, c};\n// crate::d\n"),
            file("a/tests.rs", "use crate::d;\n"),
            file(
                "b.rs",
                "fn f() {}\n#[cfg(test)]\nmod tests {\n    use crate::a;\n}\n",
            ),
            file("c.rs", "fn f() { crate::a::g() }\n"),
            file("d.rs", ""),
        ]);
        let named = |m: &str| found[m].iter().cloned().collect::<Vec<_>>().join(" ");
        assert_eq!(named("a"), "b c");
        assert_eq!(named("b"), "");
        assert_eq!(named("c"), "a");
    }
}
