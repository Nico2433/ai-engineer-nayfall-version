//! The documents checked against the tree (a part of `check`): every module has its row in a codemap and every row its file, and no
//! link or `docs/….md` mentioned in a document or a comment points nowhere, nor a `folder/file` in a comment of the mod. The pages of
//! `docs/flows/` are `flows.rs`'s.
use crate::R;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

/// The folders of the app's crates whose files `rust/codemap.md` lists, one section each (`## engineer-core`).
const CRATES: [&str; 3] = ["engineer-core", "ai-engineer", "ai-engineer-desktop"];

/// The files named in the rows (`| \`a/b.lua\` | … |`) of `text`, or of one `## section` of it.
fn rows(text: &str, section: Option<&str>) -> BTreeSet<String> {
    let mut inside = section.is_none();
    let mut out = BTreeSet::new();
    for line in text.lines() {
        if let (Some(want), Some(title)) = (section, line.strip_prefix("## ")) {
            inside = title.trim() == want;
        }
        if inside && let Some((name, _)) = line.strip_prefix("| `").and_then(|l| l.split_once('`'))
        {
            out.insert(name.to_string());
        }
    }
    out
}

/// What `rows` and `files` don't share, worded.
fn compare(map: &str, rows: &BTreeSet<String>, files: &BTreeSet<String>) -> Vec<String> {
    let missing = files
        .difference(rows)
        .map(|f| format!("{map}: {f} has no row"));
    let gone = rows
        .difference(files)
        .map(|f| format!("{map}: {f} is listed and doesn't exist"));
    missing.chain(gone).collect()
}

/// `path` with its `..` resolved by name (it may not exist).
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// The lines of a file of the mod whose comment names a `folder/file` that isn't among `lua` (its files, from `mod/scripts`).
fn gone_modules(text: &str, lua: &BTreeSet<String>) -> Vec<(usize, String)> {
    let named = crate::js_regex!(r"(?:^|[^\w/.-])(([a-z_]+)/[a-z0-9_]+)");
    let mut out = vec![];
    for (n, line) in text.lines().enumerate() {
        let comment = line.split_once("--").map_or("", |(_, c)| c);
        for c in named.captures_iter(comment) {
            let (module, folder) = (&c[1], format!("{}/", &c[2]));
            // (`job/jobs_*` is a family of files, not one.)
            if !module.ends_with('_')
                && lua.iter().any(|f| f.starts_with(&folder))
                && !lua.contains(&format!("{module}.lua"))
            {
                out.push((n + 1, module.to_string()));
            }
        }
    }
    out
}

fn tracked(repo: &Path) -> R<Vec<String>> {
    Ok(crate::disk::listed(repo)?
        .iter()
        .filter(|(_, f)| repo.join(f).is_file())
        .map(|(_, f)| f.clone())
        .collect())
}

pub fn problems(repo: &Path) -> R<Vec<String>> {
    let files = tracked(repo)?;
    let read = |f: &str| crate::disk::text(&repo.join(f)).map_err(|e| format!("{f}: {e}"));
    let mut bad = vec![];

    let lua = files
        .iter()
        .filter_map(|f| f.strip_prefix("mod/scripts/"))
        .filter(|f| f.ends_with(".lua"))
        .map(str::to_string)
        .collect();
    let map = "mod/scripts/codemap.md";
    let listed = rows(&read(map)?, None)
        .into_iter()
        .filter(|r| r.ends_with(".lua"))
        .collect();
    bad.extend(compare(map, &listed, &lua));

    let map = "rust/codemap.md";
    let text = read(map)?;
    for name in CRATES {
        let src = format!("rust/crates/{name}/src/");
        let rs = files
            .iter()
            .filter_map(|f| f.strip_prefix(&src))
            .filter(|f| f.ends_with(".rs") && !f.ends_with("tests.rs"))
            .map(str::to_string)
            .collect();
        bad.extend(
            compare(map, &rows(&text, Some(name)), &rs)
                .into_iter()
                .map(|b| format!("{b} (section {name})")),
        );
    }

    let link = crate::js_regex!(r"\]\(([^)#\s]+)");
    let mention = crate::js_regex!(r"\bdocs/[a-z0-9/_-]+\.md\b");
    for f in &files {
        let (md, code) = (
            f.ends_with(".md"),
            f.ends_with(".lua") || f.ends_with(".rs") || f.ends_with(".sh") || f.ends_with(".yml"),
        );
        // (Skills bring documents of other projects.)
        if !(md || code) || f.starts_with(".opencode/") {
            continue;
        }
        let text = read(f)?;
        if f.starts_with("mod/scripts/") && f.ends_with(".lua") {
            for (n, module) in gone_modules(&text, &lua) {
                bad.push(format!(
                    "{f}:{n}: the comment names {module}, and there is no such file"
                ));
            }
        }
        if md {
            let dir = Path::new(f).parent().unwrap_or(Path::new(""));
            for c in link.captures_iter(&text) {
                let to = &c[1];
                if !to.contains(':') && !repo.join(plain(&dir.join(to))).exists() {
                    bad.push(format!("{f}: the link to {to} points nowhere"));
                }
            }
        }
        for m in mention.find_iter(&text) {
            if !repo.join(m.as_str()).is_file() {
                bad.push(format!("{f}: {} doesn't exist", m.as_str()));
            }
        }
    }
    bad.extend(crate::flows::problems(&files, read)?);
    Ok(bad)
}

pub fn check() -> R<()> {
    println!("==> documents");
    let bad = problems(&crate::server::root())?;
    if !bad.is_empty() {
        return Err(format!(
            "documents: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    documents: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_read_by_section_and_compared_both_ways() {
        let text = "## a\n| File | x |\n| `one.rs` | 1 |\n## b\n| `two.rs` | 2 |\n";
        assert_eq!(rows(text, None).len(), 2);
        let a = rows(text, Some("a"));
        assert_eq!(a.iter().collect::<Vec<_>>(), ["one.rs"]);
        let files = BTreeSet::from(["new.rs".to_string()]);
        assert_eq!(
            compare("m", &a, &files),
            [
                "m: new.rs has no row",
                "m: one.rs is listed and doesn't exist"
            ]
        );
    }

    #[test]
    fn a_comment_naming_a_module_that_is_gone_is_told() {
        let lua = ["job/jobs.lua", "job/kind_walk.lua"]
            .map(String::from)
            .into();
        let text = "local a -- job/jobs and job/kind_* (job/jobs.lua), and/or walk\n\
                    local s = \"job/gone\"\n-- it is job/gone's.\n";
        assert_eq!(gone_modules(text, &lua), [(3, "job/gone".to_string())]);
    }

    #[test]
    fn a_path_is_resolved_by_name() {
        assert_eq!(
            plain(Path::new("docs/../mod/./a.md")),
            Path::new("mod/a.md")
        );
    }
}
