//! Case-labelled assertions: a failure says which case and what, as a plain `Err` (no panics, no scenario DSL).
//!
//! `XTASK_BREAK=<case id>[,<case id>…]` (with `XTASK_BREAK_OK=1`) turns the named cases' expectations around: a passing check of that case fails with its
//! label and "(broken on purpose)". It is how a suite shows that a failure is reported with the right label (and that the suite
//! stops there) without editing a source file.
use crate::R;
use serde_json::Value;
use std::fmt::{Debug, Display};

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
