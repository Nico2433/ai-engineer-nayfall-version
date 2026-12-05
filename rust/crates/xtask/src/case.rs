//! Case-labelled assertions: a failure says which case and what, as a plain `Err` (no panics, no scenario DSL).
use crate::R;
use std::fmt::{Debug, Display};

/// `Ok` when `ok`, else `[case] what`.
pub fn ensure(case: &str, ok: bool, what: impl Display) -> R<()> {
    if ok {
        Ok(())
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
    if left == right {
        Ok(())
    } else {
        Err(format!("[{case}] {what}: {left:?} != {right:?}"))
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

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn numbers_read_as_javascript_does() {
        assert_eq!(number(" 12\n"), 12.0);
        assert_eq!(number(""), 0.0);
        assert!(number("x").is_nan());
    }
}
