//! The size limit (a part of `check`): no Rust or Lua file of the tree is over `LIMIT` lines. The ones that still are
//! stand in `file_sizes.txt` with their size, which may only go down; a file back under the limit leaves the list.
use crate::{R, server::root};
use std::collections::BTreeMap;

const LIMIT: usize = 800;
const LIST: &str = "rust/crates/xtask/file_sizes.txt";

/// The list: a `<lines> <path>` per line; `#` starts a comment.
fn listed(text: &str) -> R<BTreeMap<String, usize>> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            l.split_once(' ')
                .and_then(|(n, path)| Some((path.trim().to_string(), n.parse().ok()?)))
                .ok_or_else(|| format!("{LIST}: not `<lines> <path>`: {l}"))
        })
        .collect()
}

/// What is wrong with the files' sizes against the list.
fn problems(sizes: &BTreeMap<String, usize>, list: &BTreeMap<String, usize>) -> Vec<String> {
    let mut bad = vec![];
    for (path, &n) in sizes {
        match list.get(path) {
            None if n > LIMIT => bad.push(format!(
                "{path}: {n} lines, over {LIMIT}: split it by responsibility"
            )),
            Some(&was) if n > LIMIT && n > was => bad.push(format!(
                "{path}: grew from {was} to {n} lines: split it by responsibility (a file over {LIMIT} may only shrink)"
            )),
            Some(&was) if n > LIMIT && n < was => {
                bad.push(format!("{path}: now {n} lines: lower its number in {LIST}"))
            }
            _ => {}
        }
    }
    for path in list.keys() {
        if sizes.get(path).is_none_or(|&n| n <= LIMIT) {
            bad.push(format!(
                "{path}: not over {LIMIT} lines any more: take it out of {LIST}"
            ));
        }
    }
    bad
}

/// The tree's Rust and Lua files: tracked, and new ones not ignored.
pub(crate) fn sources(repo: &std::path::Path) -> R<Vec<String>> {
    Ok(crate::disk::listed(repo)?
        .iter()
        .filter(|(_, p)| p.ends_with(".rs") || p.ends_with(".lua"))
        .map(|(_, p)| p.clone())
        .collect())
}

/// The mod's scripts: (name under `mod/scripts` without `.lua`, text). (A file removed and not yet staged is still listed.)
pub(crate) fn scripts(repo: &std::path::Path) -> R<Vec<(String, String)>> {
    Ok(sources(repo)?
        .iter()
        .filter_map(|path| {
            let name = path.strip_prefix("mod/scripts/")?.strip_suffix(".lua")?;
            let text = crate::disk::text(&repo.join(path)).ok()?;
            Some((name.to_string(), text))
        })
        .collect())
}

pub fn check() -> R<()> {
    println!("==> file sizes");
    let repo = root();
    let paths = sources(&repo)?;
    // (A file removed and not yet staged is still listed.)
    let sizes: BTreeMap<String, usize> = paths
        .into_iter()
        .filter_map(|p| Some((crate::disk::bytes(&repo.join(&p)).ok()?, p)))
        .map(|(bytes, p)| (p, bytes.iter().filter(|&&b| b == b'\n').count()))
        .collect();
    let text = crate::disk::text(&repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let bad = problems(&sizes, &listed(&text)?);
    if !bad.is_empty() {
        return Err(format!(
            "file sizes: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    file sizes: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, listed, problems};
    use std::collections::BTreeMap;

    fn map(rows: &[(&str, usize)]) -> BTreeMap<String, usize> {
        rows.iter().map(|(p, n)| (p.to_string(), *n)).collect()
    }

    #[test]
    fn a_file_over_the_limit_is_listed_and_may_only_shrink() {
        let list = map(&[("big.rs", 900)]);
        assert!(problems(&map(&[("big.rs", 900), ("a.lua", LIMIT)]), &list).is_empty());
        let told = |rows, word: &str| {
            let bad = problems(&map(rows), &list);
            assert_eq!(bad.len(), 1, "{bad:?}");
            assert!(bad[0].contains(word), "{bad:?}");
        };
        told(&[("big.rs", 901)], "split it by responsibility");
        told(&[("big.rs", 850)], "lower its number");
        told(&[("big.rs", LIMIT)], "take it out");
        told(&[], "take it out");
        told(
            &[("big.rs", 900), ("new.rs", 801)],
            "split it by responsibility",
        );
        assert_eq!(listed("# a\n900 big.rs\n").unwrap(), list);
        assert!(listed("big.rs").is_err());
    }
}
