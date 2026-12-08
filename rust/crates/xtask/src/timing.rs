//! Timing checks on a loaded host. LuaProfiler measures wall time, so a preempted call reads slow. A timing check over its limit
//! is measured again (a pure call in place, a planner's by running its case again on a fresh server, cold caches included), and
//! the same limits are held against each call's minimum over the runs: the mod's own cost is there every time, the host's isn't.
use crate::R;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Runs a timing check gets before it fails.
const ATTEMPTS: u32 = 3;
const AGAIN: &str = " [timing: measuring again]";

/// Per key: each call's minimum so far, and how often its check failed.
static SEEN: Mutex<BTreeMap<String, (Vec<f64>, u32)>> = Mutex::new(BTreeMap::new());

fn seen() -> MutexGuard<'static, BTreeMap<String, (Vec<f64>, u32)>> {
    SEEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `times` (in call order) with each call's minimum over the earlier runs under `key`. A run with another number of calls did
/// other work and is judged by itself.
pub fn best(key: &str, times: &[f64]) -> Vec<f64> {
    let mut seen = seen();
    let kept = &mut seen.entry(key.to_string()).or_default().0;
    if kept.len() == times.len() {
        for (k, t) in kept.iter_mut().zip(times) {
            *k = k.min(*t);
        }
    } else {
        *kept = times.to_vec();
    }
    kept.clone()
}

/// `case::ensure` for a timing limit: a failure with runs left is one that [`retrying`] runs again.
pub fn check(case: &str, key: &str, ok: bool, what: String) -> R<()> {
    if ok {
        return crate::case::ensure(case, true, what);
    }
    let mut seen = seen();
    let failed = &mut seen.entry(key.to_string()).or_default().1;
    *failed += 1;
    let again = if *failed < ATTEMPTS { AGAIN } else { "" };
    crate::case::ensure(case, false, format!("{what}{again}"))
}

/// Runs `run` again while what failed is a timing check with runs left; any other failure is returned at once.
pub async fn retrying<T>(mut run: impl AsyncFnMut() -> R<T>) -> R<T> {
    loop {
        match run().await {
            Err(e) if e.contains(AGAIN) => println!("  {}", e.lines().next().unwrap_or("")),
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_call_keeps_its_minimum_and_another_run_shape_stands_alone() {
        assert_eq!(best("t/min", &[1.0, 9.0, 2.0]), [1.0, 9.0, 2.0]);
        assert_eq!(best("t/min", &[8.0, 1.0, 3.0]), [1.0, 1.0, 2.0]);
        assert_eq!(best("t/min", &[7.0]), [7.0]);
    }

    #[tokio::test]
    async fn noise_passes_a_regression_fails_and_other_errors_are_not_run_again() {
        // (A spike on another call each run, then the same call slow every run.)
        for (key, slow_every_run) in [("t/noise", false), ("t/slow", true)] {
            let mut runs = 0;
            let done = retrying(async || {
                let mut times = [1.0; 3];
                times[if slow_every_run { 0 } else { runs }] = 9.0;
                runs += 1;
                let max = best(key, &times).into_iter().fold(0.0, f64::max);
                check("t", key, max <= 3.0, format!("{max} ms"))
            })
            .await;
            if slow_every_run {
                assert_eq!((done, runs), (Err("[t] 9 ms".into()), 3));
            } else {
                assert_eq!((done, runs), (Ok(()), 2));
            }
        }
        let mut runs = 0;
        let done: R<()> = retrying(async || {
            runs += 1;
            Err("[t] wrong answer".into())
        })
        .await;
        assert!(done.is_err() && runs == 1);
    }
}
