//! The record of suite runs. `xtask test` writes a line when a suite ends (suite, commit, exit code, and whether selectors
//! narrowed the run) to `suite-runs.log` in git's common folder: every worktree shares it and it is never committed.
//! `xtask suite-record`, which `release.sh` runs, asks it about HEAD.
//! A run with an env switch that changes how the game is played is written down with it in its name (`autopilot USE_BASE=1`): it
//! doesn't count as the plain run, and the release asks for those of `VARIANTS` too.
use crate::{R, server::root};
use std::io::Write;
use std::process::Command;

const SWITCHES: &[&str] = &[
    "USE_BASE",
    "TEST_SPACE_AGE",
    "JOIN_BUS",
    "BUS_DIR",
    "BUS_MIRROR",
    "ENGINEERS",
    "RESPECT_POLLUTION",
    "RECIPE_FURNACES",
    "OLD_REF",
    "RUN_RECORD",
];

/// The runs with a switch a release asks for beside every plain one (docs/release.md, Final tests). Not `OLD_REF`'s: which
/// releases' saves those are changes with each release.
#[rustfmt::skip]
const VARIANTS: &[&str] = &[
    "autopilot USE_BASE=1",
    "game TEST_SPACE_AGE=1", "game-agent TEST_SPACE_AGE=1", "goals TEST_SPACE_AGE=1", "far-stock TEST_SPACE_AGE=1",
    "opening TEST_SPACE_AGE=1", "join TEST_SPACE_AGE=1", "audit TEST_SPACE_AGE=1", "long-run TEST_SPACE_AGE=1",
    "keep-fed TEST_SPACE_AGE=1",
    "join JOIN_BUS=1",
    "bus-turned BUS_DIR=0", "bus-turned BUS_DIR=1", "bus-turned BUS_DIR=3", "bus-turned BUS_MIRROR=1",
    "long-run ENGINEERS=2", "long-run RESPECT_POLLUTION=0",
    "goals RECIPE_FURNACES=1", "lines RECIPE_FURNACES=1",
];

/// `suite` with the switches `value` has set, in `SWITCHES`' order.
fn named(suite: &str, value: impl Fn(&str) -> Option<String>) -> String {
    SWITCHES.iter().fold(suite.to_string(), |name, key| {
        match value(key).filter(|v| !v.is_empty()) {
            Some(v) => format!("{name} {key}={v}"),
            None => name,
        }
    })
}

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
    let suite = named(suite, |key| std::env::var(key).ok());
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

/// `Err` unless the last full run on HEAD of every suite, and of each of `VARIANTS`, passed or left itself out.
pub fn check() -> R<()> {
    let head = git(&["rev-parse", "HEAD"])?;
    let text = std::fs::read_to_string(log()?).unwrap_or_default();
    let names = [crate::suites::NAMES, VARIANTS].concat();
    let [failed, left_out, missing] = judge(&text, &head, &names);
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
            "{} suite(s) failed and {} weren't run on this commit (cargo xtask test <suite>, with the switches its name has)",
            failed.len(),
            missing.len()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{VARIANTS, judge, named};

    #[test]
    fn a_run_with_a_switch_is_not_the_plain_one_and_each_variant_asked_for_can_be_written_down() {
        assert_eq!(named("autopilot", |_| None), "autopilot");
        assert_eq!(named("autopilot", |_| Some(String::new())), "autopilot");
        for variant in VARIANTS {
            let (suite, switch) = variant.split_once(' ').unwrap();
            let (key, value) = switch.split_once('=').unwrap();
            assert!(crate::suites::NAMES.contains(&suite), "{variant}");
            let written = named(suite, |k| (k == key).then(|| value.to_string()));
            assert_eq!(&written, variant);
        }
    }

    /// A suite that asks whether Space Age is wanted has its run with it among those a release asks for.
    #[test]
    fn every_suite_that_reads_space_age_has_its_variant() {
        fn reads(path: &std::path::Path) -> bool {
            if path.is_dir() {
                return std::fs::read_dir(path)
                    .unwrap()
                    .any(|e| reads(&e.unwrap().path()));
            }
            let text = std::fs::read_to_string(path).unwrap_or_default();
            text.contains("space_age()") || text.contains("\"TEST_SPACE_AGE\"")
        }
        let suites = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/suites");
        for name in crate::suites::NAMES {
            let file = suites.join(name.replace('-', "_"));
            let file_rs = file.with_extension("rs");
            assert!(file.exists() || file_rs.exists(), "{name}: no source found");
            if reads(&file) || reads(&file_rs) {
                let variant = format!("{name} TEST_SPACE_AGE=1");
                assert!(VARIANTS.contains(&variant.as_str()), "{variant}");
            }
        }
    }

    #[test]
    fn the_last_full_run_on_the_commit_counts() {
        let text = "a\th\t1\tfull\na\th\t0\tfull\nb\th\t0\tfull\nb\th\t1\tfull\nc\th\t3\tfull\nd\th\t0\tpart\ne\th+changes\t0\tfull\nf\told\t0\tfull\n";
        let [failed, left_out, missing] = judge(text, "h", &["a", "b", "c", "d", "e", "f"]);
        assert_eq!(failed, ["b"]);
        assert_eq!(left_out, ["c"]);
        assert_eq!(missing, ["d", "e", "f"]);
    }
}
