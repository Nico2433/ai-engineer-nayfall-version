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
    "MAP_SEED",
    "RUN_HOURS",
];

/// The runs with a switch a release asks for beside every plain one (docs/release.md, Final tests). Not `OLD_REF`'s: which
/// releases' saves those are changes with each release.
#[rustfmt::skip]
pub(crate) const VARIANTS: &[&str] = &[
    "autopilot USE_BASE=1",
    "game TEST_SPACE_AGE=1", "game-agent TEST_SPACE_AGE=1", "goals TEST_SPACE_AGE=1", "far-stock TEST_SPACE_AGE=1",
    "opening TEST_SPACE_AGE=1", "join TEST_SPACE_AGE=1", "audit TEST_SPACE_AGE=1",
    "keep-fed TEST_SPACE_AGE=1", "where-is-it TEST_SPACE_AGE=1", "building TEST_SPACE_AGE=1",
    "join JOIN_BUS=1",
    "bus-turned BUS_DIR=0", "bus-turned BUS_DIR=1", "bus-turned BUS_DIR=3", "bus-turned BUS_MIRROR=1",
    // The long runs name what their floors are for (suites/long_run/floor.rs): a long run without one isn't the release's.
    "long-run MAP_SEED=1177", "long-run MAP_SEED=90210", "long-run ENGINEERS=2 MAP_SEED=1177",
    "long-run RESPECT_POLLUTION=0 MAP_SEED=1177", "long-run TEST_SPACE_AGE=1 MAP_SEED=90210 RUN_HOURS=4",
    "goals RECIPE_FURNACES=1", "lines RECIPE_FURNACES=1",
    // Without the mods folder it plans Space Age's planets, with it that folder's mods: two runs that prove different things.
    "plan-all FACTORIO_MODS=",
];

/// Whether a run is named after `name`, so that it never counts as the plain one.
pub fn is_switch(name: &str) -> bool {
    SWITCHES.contains(&name)
}

/// `suite` with the switches `value` has set, in `SWITCHES`' order; `plan-all` also says when there is no mods folder.
fn named(suite: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let set = |key: &str| value(key).filter(|v| !v.is_empty());
    let name = SWITCHES
        .iter()
        .fold(suite.to_string(), |name, key| match set(key) {
            Some(v) => format!("{name} {key}={v}"),
            None => name,
        });
    if suite == "plan-all" && set("FACTORIO_MODS").is_none() {
        return format!("{name} FACTORIO_MODS=");
    }
    name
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

/// Writes down that `suite` ended with `code` on `commit`; `part`: selectors left some of it unasked; `why`: a red's error.
pub fn add(suite: &str, commit: &str, code: &str, part: bool, why: &str) {
    let suite = named(suite, |key| std::env::var(key).ok());
    let mut why: String = why.split_whitespace().collect::<Vec<_>>().join(" ");
    why = why.chars().take(200).collect();
    let line = format!(
        "{suite}\t{commit}\t{code}\t{}{}{why}\n",
        if part { "part" } else { "full" },
        if why.is_empty() { "" } else { "\t" }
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

/// The greens in a row, on the commit, a suite that was red there needs before it passes.
const GREENS: usize = 3;

/// What the record says of one of the names asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Said {
    Passed,
    /// Passed, though red before on this commit.
    Again,
    Failed,
    /// Red on this commit, then green, but not `GREENS` times in a row since.
    Unproven,
    LeftOut,
    NotRun,
}

/// The full runs of `name` on `head`, oldest first: each one's code as written and, for a red, its error. `1` red, `3` left
/// itself out, `slow` red by time limits alone on a loaded machine (not a red to make up for, and not a pass).
fn runs<'a>(text: &'a str, head: &str, name: &str) -> Vec<(&'a str, Option<&'a str>)> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 4 && f[0] == name && f[1] == head && f[3] == "full")
                .then(|| (f[2], f.get(4).copied()))
        })
        .collect()
}

fn judge(text: &str, head: &str, name: &str) -> Said {
    let mut runs: Vec<&str> = runs(text, head, name).iter().map(|r| r.0).collect();
    // (A skip clears no red.)
    if runs.iter().any(|c| !matches!(*c, "0" | "3")) {
        runs.retain(|c| *c != "3");
    }
    let greens = runs.iter().rev().take_while(|c| **c == "0").count();
    let red = runs.iter().any(|c| !matches!(*c, "0" | "3" | "slow"));
    match runs.last() {
        None => Said::NotRun,
        Some(&"3") => Said::LeftOut,
        Some(&"0") if !red => Said::Passed,
        Some(&"0") if greens >= GREENS => Said::Again,
        Some(&"0") => Said::Unproven,
        Some(_) => Said::Failed,
    }
}

/// The error of the last red of `name` on `head`, when one was written.
fn cause<'a>(text: &'a str, head: &str, name: &str) -> Option<&'a str> {
    let all = runs(text, head, name);
    all.iter()
        .rev()
        .find(|r| !matches!(r.0, "0" | "3"))
        .and_then(|r| r.1)
}

/// What a release asks for: every suite, but the long run only as `VARIANTS` names it (a plain one has no floor), and those.
fn asked() -> Vec<&'static str> {
    let plain = crate::suites::NAMES.iter().copied();
    plain
        .filter(|n| *n != "long-run")
        .chain(VARIANTS.iter().copied())
        .collect()
}

/// `Err` unless every suite a release asks for passed its last full run on HEAD (or left itself out), and each one that was
/// red there has passed `GREENS` times in a row since.
pub fn check() -> R<()> {
    let head = git(&["rev-parse", "HEAD"])?;
    let text = std::fs::read_to_string(log()?).unwrap_or_default();
    let said: Vec<(&str, Said)> = asked()
        .iter()
        .map(|n| (*n, judge(&text, &head, n)))
        .collect();
    let of = |wanted: Said| -> Vec<&str> {
        let found = said.iter().filter(|s| s.1 == wanted);
        found.map(|s| s.0).collect()
    };
    let passed = of(Said::Passed).len() + of(Said::Again).len();
    println!("suites on {head}: {passed} passed");
    for (what, list) in [
        ("failed", of(Said::Failed)),
        (
            "red, then green fewer than 3 times in a row",
            of(Said::Unproven),
        ),
        ("red before, 3 greens in a row since", of(Said::Again)),
        ("left out", of(Said::LeftOut)),
        ("not run", of(Said::NotRun)),
    ] {
        if list.is_empty() {
            continue;
        }
        if list.iter().all(|n| cause(&text, &head, n).is_none()) {
            println!("  {what} ({}): {}", list.len(), list.join(", "));
            continue;
        }
        println!("  {what} ({}):", list.len());
        for name in list {
            let why = cause(&text, &head, name).unwrap_or("no error written");
            println!("    {name}: {why}");
        }
    }
    let [failed, unproven, missing] =
        [Said::Failed, Said::Unproven, Said::NotRun].map(|s| of(s).len());
    if failed + unproven + missing == 0 {
        Ok(())
    } else {
        Err(format!(
            "{failed} suite(s) failed, {unproven} were red and not yet green {GREENS} times in a row, {missing} weren't run on this commit (cargo xtask test <suite>, with the switches its name has)"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Said, VARIANTS, cause, is_switch, judge, named};

    #[test]
    fn a_run_with_a_switch_is_not_the_plain_one_and_each_variant_asked_for_can_be_written_down() {
        assert_eq!(named("autopilot", |_| None), "autopilot");
        assert_eq!(named("autopilot", |_| Some(String::new())), "autopilot");
        let mods = |k: &str| (k == "FACTORIO_MODS").then(|| "/mods".to_string());
        assert_eq!(named("plan-all", mods), "plan-all");
        assert_eq!(named("plan-all", |_| None), "plan-all FACTORIO_MODS=");
        for variant in VARIANTS {
            let (suite, switches) = variant.split_once(' ').unwrap();
            let set: Vec<(&str, &str)> = switches
                .split(' ')
                .map(|s| s.split_once('=').unwrap())
                .collect();
            assert!(crate::suites::NAMES.contains(&suite), "{variant}");
            let written = named(suite, |k| {
                let found = set.iter().find(|s| s.0 == k);
                found.map(|s| s.1.to_string())
            });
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
                let asked = VARIANTS
                    .iter()
                    .any(|v| v.split(' ').take(2).eq(variant.split(' ')));
                assert!(asked, "{variant}");
            }
        }
    }

    /// Every selector marks a run `part`: a suite reads a variable through `case::selector` (or what calls it), which does.
    /// Only where the game, its mods and saves are found, and the switches a run is named after, are read directly.
    #[test]
    fn a_suite_reads_its_selectors_through_one_function() {
        const INPUTS: &[&str] = &["FACTORIO_MODS", "OWNER_SAVE", "OWNER_MODS", "RUN_OUT"];
        let read = regex::Regex::new(r"env::var(?:_os)?\(\s*([^)]*?)\s*\)").unwrap();
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/suites")];
        let mut bad = vec![];
        while let Some(path) = folders.pop() {
            if path.is_dir() {
                let entries = std::fs::read_dir(&path).unwrap();
                folders.extend(entries.map(|e| e.unwrap().path()));
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for found in read.captures_iter(&text) {
                let name = found[1].trim_matches('"');
                if !is_switch(name) && !INPUTS.contains(&name) {
                    bad.push(format!("{}: {name}", path.display()));
                }
            }
        }
        assert!(bad.is_empty(), "read with case::selector: {bad:?}");
    }

    #[test]
    fn the_last_full_run_on_the_commit_counts() {
        let text = "b\th\t0\tfull\nb\th\t1\tfull\nc\th\t3\tfull\nd\th\t0\tpart\ne\th+changes\t0\tfull\nf\told\t0\tfull\n";
        let said = |name| judge(text, "h", name);
        assert_eq!(said("b"), Said::Failed);
        assert_eq!(said("c"), Said::LeftOut);
        for name in ["d", "e", "f"] {
            assert_eq!(said(name), Said::NotRun, "{name}");
        }
    }

    #[test]
    fn a_red_run_again_is_not_green_until_it_passed_three_times_in_a_row() {
        let after = |codes: &[&str]| {
            let line = |c: &&str| format!("a\th\t{c}\tfull\n");
            judge(&codes.iter().map(line).collect::<String>(), "h", "a")
        };
        assert_eq!(after(&["0"]), Said::Passed);
        assert_eq!(after(&["1", "0"]), Said::Unproven);
        assert_eq!(after(&["1", "0", "0"]), Said::Unproven);
        assert_eq!(after(&["1", "0", "0", "0"]), Said::Again);
        // (A skip clears no red, and doesn't break the greens that do.)
        assert_eq!(after(&["1", "3"]), Said::Failed);
        assert_eq!(after(&["slow", "3"]), Said::Failed);
        assert_eq!(after(&["1", "0", "3"]), Said::Unproven);
        assert_eq!(after(&["1", "0", "0", "0", "3"]), Said::Again);
        let written = "a\th\t1\tfull\tboom\na\th\t0\tfull\n";
        assert_eq!(cause(written, "h", "a"), Some("boom"));
        assert_eq!(judge(written, "h", "a"), Said::Unproven);
        assert_eq!(after(&["0", "0", "1", "0", "0"]), Said::Unproven);
        assert_eq!(after(&["1", "0", "0", "1"]), Said::Failed);
        // (A time limit under load is asked again, not made up for; alone it is no pass.)
        assert_eq!(after(&["slow", "0"]), Said::Passed);
        assert_eq!(after(&["0", "slow"]), Said::Failed);
    }
}
