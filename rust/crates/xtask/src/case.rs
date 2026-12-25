//! Case-labelled assertions: a failure says which case and what, as a plain `Err` (no panics, no scenario DSL).
//!
//! `XTASK_BREAK=<case id>[,<case id>…]` (with `XTASK_BREAK_OK=1`) turns the named cases' expectations around: a passing check of that case fails with its
//! label and "(broken on purpose)". It is how a suite shows that a failure is reported with the right label (and that the suite
//! stops there) without editing a source file.
use crate::R;
use serde_json::Value;
use std::fmt::{Debug, Display};
use std::sync::Mutex;

/// Whether the expectation of `case` is deliberately broken for this run.
fn broken(case: &str) -> bool {
    breaking_allowed()
        && std::env::var("XTASK_BREAK").is_ok_and(|v| v.split(',').any(|c| c.trim() == case))
}

/// `XTASK_BREAK` only counts together with `XTASK_BREAK_OK=1`, so a value left exported in a shell can't fail later runs.
pub fn breaking_allowed() -> bool {
    std::env::var("XTASK_BREAK_OK").is_ok_and(|v| v == "1")
}

/// Refuses to start a run when `XTASK_BREAK` is set without the confirmation (it would silently do nothing, or worse, be forgotten).
pub fn check_break_setting() -> R<()> {
    if std::env::var_os("XTASK_BREAK").is_some_and(|v| !v.is_empty()) && !breaking_allowed() {
        return Err("XTASK_BREAK is set but XTASK_BREAK_OK=1 isn't: refusing to run (unset XTASK_BREAK, or confirm that you mean to break a case)".into());
    }
    Ok(())
}

/// `Ok` when `ok`, else `[case] what`.
pub fn ensure(case: &str, ok: bool, what: impl Display) -> R<()> {
    if ok && !broken(case) {
        Ok(())
    } else if ok {
        Err(format!("[{case}] {what} (broken on purpose)"))
    } else {
        Err(format!("[{case}] {what}"))
    }
}

/// `Ok` when `left == right`, else `[case] what: left … != right …`.
pub fn ensure_eq<A: Debug + PartialEq<B>, B: Debug>(
    case: &str,
    left: A,
    right: B,
    what: impl Display,
) -> R<()> {
    if left == right && !broken(case) {
        Ok(())
    } else if left == right {
        Err(format!(
            "[{case}] {what}: {left:?} == {right:?} (broken on purpose)"
        ))
    } else {
        Err(format!("[{case}] {what}: {left:?} != {right:?}"))
    }
}

/// `Ok` when `text` matches the regular expression, else `[case] what: "text" doesn't match /re/`.
pub fn ensure_match(case: &str, text: &str, re: &str, what: impl Display) -> R<()> {
    let found = regex::Regex::new(re)
        .map_err(|e| format!("[{case}] bad pattern {re}: {e}"))?
        .is_match(text);
    if found && !broken(case) {
        Ok(())
    } else if found {
        Err(format!(
            "[{case}] {what}: {text:?} matches /{re}/ (broken on purpose)"
        ))
    } else {
        Err(format!("[{case}] {what}: {text:?} doesn't match /{re}/"))
    }
}

/// A number the way JavaScript's `Number(text)` reads it (blank is 0, junk NaN): what the suites' RCON answers are compared as.
pub fn number(text: &str) -> f64 {
    let t = text.trim();
    if t.is_empty() {
        0.0
    } else {
        t.parse().unwrap_or(f64::NAN)
    }
}

/// JavaScript's falsiness of a JSON value: absent, null, false, 0, NaN and "" (an empty array or object is truthy).
pub fn falsy(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64().is_none_or(|f| f == 0.0 || f.is_nan()),
        Value::String(s) => s.is_empty(),
        _ => false,
    }
}

/// The exit code of a run that tried nothing: neither a pass (0) nor a failure (1).
pub const SKIPPED: i32 = 3;

/// What a run was asked for, ran and left out.
#[derive(Default)]
struct Tally {
    /// The suite has named cases: a run is judged by the cases that ran, not by the servers started.
    cases: bool,
    ran: Vec<String>,
    servers: usize,
    skipped: Vec<(String, String)>,
    /// A selector named what to run.
    narrowed: bool,
}

static TALLY: Mutex<Tally> = Mutex::new(Tally {
    cases: false,
    ran: Vec::new(),
    servers: 0,
    skipped: Vec::new(),
    narrowed: false,
});

fn tally() -> std::sync::MutexGuard<'static, Tally> {
    TALLY.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn server_started() {
    tally().servers += 1;
}

/// This run asks less than the suite does (a selector, a part left without what it needs): it is recorded `part`, which
/// the release doesn't count (suite_record.rs).
pub fn narrow() {
    tally().narrowed = true;
}

/// The variable `name` that narrows or changes what a suite runs, when it is set: the run is then `part` of the suite. Every
/// suite reads its selectors through this (a test in suite_record.rs keeps it so); a switch that is written into the run's
/// name (suite_record.rs) is read the same and marks nothing.
pub fn selector(name: &str) -> Option<String> {
    let value = std::env::var(name).ok().filter(|v| !v.is_empty())?;
    if !crate::suite_record::is_switch(name) {
        narrow();
    }
    Some(value)
}

/// The case `name` runs.
pub fn ran(name: &str) {
    let mut t = tally();
    if !t.ran.iter().any(|r| r == name) {
        t.ran.push(name.to_string());
    }
}

/// `what` (a suite, a case or a part of one) is left out, for a file, mod or variable that isn't there: said here and again in
/// the run's last line, so that it is never read as passed. A case named here doesn't count as run.
pub fn skip(what: &str, why: &str) {
    println!("skip {what} ({why})");
    tally().skipped.push((what.to_string(), why.to_string()));
}

/// The cases a run asks for by one variable (`CASE=a,b`; all of them when it isn't set).
pub struct Selection(Option<Vec<String>>);

impl Selection {
    /// Whether every name is asked for (none is named).
    pub fn all(&self) -> bool {
        self.0.is_none()
    }

    /// Whether `name` is asked for: every case is when none is named.
    pub fn picks(&self, name: &str) -> bool {
        self.0.as_ref().is_none_or(|l| l.iter().any(|n| n == name))
    }

    /// Whether `name` is asked for by name (a case that only runs then).
    pub fn names(&self, name: &str) -> bool {
        self.0.as_ref().is_some_and(|l| l.iter().any(|n| n == name))
    }

    /// `picks`, and the case counts as run.
    pub fn take(&self, name: &str) -> bool {
        let yes = self.picks(name);
        if yes {
            ran(name);
        }
        yes
    }
}

/// What `var` asks for of a suite's cases: a comma list of `names`. A name that is none of them is an error that lists them.
pub fn select(var: &str, names: &[&str]) -> R<Selection> {
    tally().cases = true;
    pick(var, &std::env::var(var).unwrap_or_default(), names, false)
}

/// A filter that isn't the suite's cases (`PLANET`, `ITEM`): the same comma list and the same error for an unknown word.
pub fn filter(var: &str, names: &[&str]) -> R<Selection> {
    pick(var, &std::env::var(var).unwrap_or_default(), names, false)
}

/// `filter`, each word standing for every name that holds it (`SCENE`).
pub fn filter_part(var: &str, names: &[&str]) -> R<Selection> {
    pick(var, &std::env::var(var).unwrap_or_default(), names, true)
}

fn pick(var: &str, value: &str, names: &[&str], part: bool) -> R<Selection> {
    let asked: Vec<&str> = value
        .split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .collect();
    if asked.is_empty() {
        return Ok(Selection(None));
    }
    let mut out = vec![];
    for word in asked {
        let found: Vec<&&str> = names
            .iter()
            .filter(|n| if part { n.contains(word) } else { **n == word })
            .collect();
        if found.is_empty() {
            return Err(format!(
                "{var}={word}: there is no such name; there are {}",
                names.join(", ")
            ));
        }
        out.extend(found.into_iter().map(|n| n.to_string()));
    }
    tally().narrowed = true;
    Ok(Selection(Some(out)))
}

/// What a finished suite amounts to.
#[derive(Debug, PartialEq)]
enum Verdict {
    /// It passed: the line to end on, if it has one.
    Passed(Option<String>),
    /// Nothing was tried and the reasons are known: exit 3.
    Skipped(String),
    /// Nothing was tried and nothing says why: a failure.
    Nothing(String),
}

fn verdict(suite: &str, t: &Tally) -> Verdict {
    let title = format!("{} TEST", suite.to_uppercase());
    let left_out: Vec<String> = t
        .skipped
        .iter()
        .map(|(what, why)| format!("{what} ({why})"))
        .collect();
    let ran: Vec<&str> = t
        .ran
        .iter()
        .filter(|r| !t.skipped.iter().any(|(s, _)| s == *r))
        .map(String::as_str)
        .collect();
    let nothing = if t.cases {
        ran.is_empty()
    } else {
        t.servers == 0 && ran.is_empty()
    };
    if nothing {
        return if left_out.is_empty() {
            Verdict::Nothing(format!("{suite}: nothing ran"))
        } else {
            Verdict::Skipped(format!(
                "{title} SKIPPED: nothing ran: {}",
                left_out.join(", ")
            ))
        };
    }
    let skipped = if left_out.is_empty() {
        "none".to_string()
    } else {
        left_out.join(", ")
    };
    Verdict::Passed(match (t.cases, left_out.is_empty()) {
        (true, _) => Some(format!(
            "{title} PASSED: {} cases run; skipped {}: {skipped}. Run: {}",
            ran.len(),
            left_out.len(),
            ran.join(" ")
        )),
        (false, false) => Some(format!("{title} PASSED; skipped: {skipped}")),
        (false, true) => None,
    })
}

/// The end of a suite's run, after everything it started is closed: its last line, and whether what returned `Ok` really tried
/// anything. Exits with `SKIPPED` when all it did was leave things out. Written down against the commit `at` (suite_record.rs).
pub fn conclude(suite: &str, at: &str, result: R<()>) -> R<()> {
    let found = verdict(suite, &tally());
    let narrowed = tally().narrowed;
    let record = |code: &str, why: &str| crate::suite_record::add(suite, at, code, narrowed, why);
    match (result, found) {
        (Ok(()), Verdict::Passed(line)) => {
            if let Some(line) = line {
                println!("{line}");
            }
            record("0", "");
            Ok(())
        }
        (Ok(()), Verdict::Skipped(line)) => {
            println!("{line}");
            record("3", "");
            std::process::exit(SKIPPED)
        }
        (Ok(()), Verdict::Nothing(e)) => {
            record("1", &e);
            Err(e)
        }
        (Err(e), _) => {
            for (what, why) in &tally().skipped {
                println!("skipped: {what} ({why})");
            }
            // (`quiet.sh` sets QUIET: there a time limit is a red like any other.)
            let quiet = std::env::var_os("QUIET").is_some_and(|v| !v.is_empty());
            if e.contains(crate::timing::LIMIT) && !quiet {
                println!(
                    "{} TEST FAILED ON TIME LIMITS ONLY: ask it again on a quiet core",
                    suite.to_uppercase()
                );
                record("slow", &e);
            } else {
                record("1", &e);
            }
            Err(e)
        }
    }
}

/// `ensure!`-style: `check!("case", cond, "what {}", x)?`-free form, returning the early `Err`.
#[macro_export]
macro_rules! check {
    ($case:expr, $cond:expr, $($what:tt)+) => {
        $crate::case::ensure($case, $cond, format!($($what)+))?
    };
}

/// `check_eq!("case", left, right, "what")`: compares by reference, the values shown on a mismatch.
#[macro_export]
macro_rules! check_eq {
    ($case:expr, $left:expr, $right:expr, $($what:tt)+) => {
        $crate::case::ensure_eq($case, &$left, &$right, format!($($what)+))?
    };
}

/// `check_match!("case", text, "regex", "what")`.
#[macro_export]
macro_rules! check_match {
    ($case:expr, $text:expr, $re:expr, $($what:tt)+) => {
        $crate::case::ensure_match($case, &$text, $re, format!($($what)+))?
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_failed_expectation_carries_its_case_and_label() {
        assert_eq!(ensure("route", true, "fine"), Ok(()));
        assert_eq!(
            ensure("route", false, "no way over the wall"),
            Err("[route] no way over the wall".into())
        );
        assert_eq!(
            ensure_eq("stash", 2, 3, "chests"),
            Err("[stash] chests: 2 != 3".into())
        );
        assert_eq!(
            ensure_match("m", "switching to X", "^switching", "told"),
            Ok(())
        );
        assert!(
            ensure_match("m", "nope", "^switching", "told")
                .unwrap_err()
                .starts_with("[m] told: \"nope\" doesn't match")
        );
    }

    #[test]
    fn an_unknown_selector_name_is_an_error_that_lists_them() {
        let names = ["arm", "clear", "big base"];
        let all = pick("CASE", "", &names, false).unwrap();
        assert!(all.picks("arm") && !all.names("arm"));
        let two = pick("CASE", "arm, clear", &names, false).unwrap();
        assert!(two.picks("arm") && two.names("clear") && !two.picks("big base"));
        assert_eq!(
            pick("CASE", "arm,cler", &names, false).err().unwrap(),
            "CASE=cler: there is no such name; there are arm, clear, big base"
        );
        assert!(
            pick("SCENE", "base", &names, true)
                .unwrap()
                .picks("big base")
        );
        assert!(pick("SCENE", "bass", &names, true).is_err());
    }

    #[test]
    fn a_run_that_tried_nothing_is_never_a_pass() {
        let mut t = Tally {
            cases: true,
            ..Default::default()
        };
        assert_eq!(verdict("x", &t), Verdict::Nothing("x: nothing ran".into()));
        t.ran.push("mixed".into());
        t.skipped.push(("mixed".into(), "set FACTORIO_MODS".into()));
        assert_eq!(
            verdict("x", &t),
            Verdict::Skipped("X TEST SKIPPED: nothing ran: mixed (set FACTORIO_MODS)".into())
        );
        t.ran.push("arm".into());
        assert_eq!(
            verdict("x", &t),
            Verdict::Passed(Some(
                "X TEST PASSED: 1 cases run; skipped 1: mixed (set FACTORIO_MODS). Run: arm".into()
            ))
        );
        // Without named cases, a server started is what was tried; a part left out is said.
        let mut t = Tally::default();
        assert!(matches!(verdict("x", &t), Verdict::Nothing(_)));
        t.servers = 1;
        assert_eq!(verdict("x", &t), Verdict::Passed(None));
        t.skipped.push(("quality".into(), "needs Space Age".into()));
        assert_eq!(
            verdict("x", &t),
            Verdict::Passed(Some(
                "X TEST PASSED; skipped: quality (needs Space Age)".into()
            ))
        );
    }

    #[test]
    fn numbers_read_as_javascript_does() {
        assert_eq!(number(" 12\n"), 12.0);
        assert_eq!(number(""), 0.0);
        assert!(number("x").is_nan());
    }

    #[test]
    fn falsy_is_javascripts() {
        for v in [json!(null), json!(false), json!(0), json!(""), json!(0.0)] {
            assert!(falsy(&v), "{v}");
        }
        for v in [json!([]), json!({}), json!("a"), json!(1), json!(true)] {
            assert!(!falsy(&v), "{v}");
        }
        assert!(falsy(&json!({"x": 1})["missing"]));
    }
}
