//! The record of suite runs. `xtask test` writes a line when a suite ends (suite, commit, exit code, and whether selectors
//! narrowed the run) to `suite-runs.log` in git's common folder: every worktree shares it and it is never committed.
//! `xtask suite-record`, which `release.sh` runs, asks it about HEAD.
use crate::{R, server::root};
use std::io::Write;
use std::process::Command;

fn git(args: &[&str]) -> R<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root())
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn log() -> R<std::path::PathBuf> {
    Ok(root()
        .join(git(&["rev-parse", "--git-common-dir"])?)
        .join("suite-runs.log"))
}

/// The commit of the tree as it is now, marked when the tree has changes (such a run says nothing about the commit).
pub fn commit() -> String {
    match (git(&["rev-parse", "HEAD"]), git(&["status", "--porcelain"])) {
        (Ok(head), Ok(changes)) if changes.is_empty() => head,
        (Ok(head), _) => format!("{head}+changes"),
        _ => "unknown".to_string(),
    }
}

/// Writes down that `suite` ended with `code` on `commit`; `part`: selectors left some of it unasked.
pub fn add(suite: &str, commit: &str, code: i32, part: bool) {
    let line = format!(
        "{suite}\t{commit}\t{code}\t{}\n",
        if part { "part" } else { "full" }
    );
    let written = log().and_then(|path| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(line.as_bytes()))
            .map_err(|e| format!("{}: {e}", path.display()))
    });
    if let Err(e) = written {
        println!("(the run wasn't written down: {e})");
    }
}

/// What the record says of `head`, by the last full run of each of `names` there: (failed, left out, not run).
fn judge<'a>(text: &str, head: &str, names: &[&'a str]) -> [Vec<&'a str>; 3] {
    let mut out: [Vec<&str>; 3] = Default::default();
    for name in names {
        let last = text.lines().rev().find_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() == 4 && f[0] == *name && f[1] == head && f[3] == "full").then(|| f[2])
        });
        match last {
            Some("0") => {}
            Some("3") => out[1].push(name),
            Some(_) => out[0].push(name),
            None => out[2].push(name),
        }
    }
    out
}

/// `Err` unless every suite's last full run on HEAD passed or left itself out.
pub fn check() -> R<()> {
    let head = git(&["rev-parse", "HEAD"])?;
    let text = std::fs::read_to_string(log()?).unwrap_or_default();
    let names = crate::suites::NAMES;
    let [failed, left_out, missing] = judge(&text, &head, names);
    println!(
        "suites on {head}: {} passed",
        names.len() - failed.len() - left_out.len() - missing.len()
    );
    for (what, list) in [
        ("failed", &failed),
        ("left out", &left_out),
        ("not run", &missing),
    ] {
        if !list.is_empty() {
            println!("  {what} ({}): {}", list.len(), list.join(" "));
        }
    }
    if failed.is_empty() && missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} suite(s) failed and {} weren't run on this commit (cargo xtask test <suite>)",
            failed.len(),
            missing.len()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::judge;

    #[test]
    fn the_last_full_run_on_the_commit_counts() {
        let text = "a\th\t1\tfull\na\th\t0\tfull\nb\th\t0\tfull\nb\th\t1\tfull\nc\th\t3\tfull\nd\th\t0\tpart\ne\th+changes\t0\tfull\nf\told\t0\tfull\n";
        let [failed, left_out, missing] = judge(text, "h", &["a", "b", "c", "d", "e", "f"]);
        assert_eq!(failed, ["b"]);
        assert_eq!(left_out, ["c"]);
        assert_eq!(missing, ["d", "e", "f"]);
    }
}
