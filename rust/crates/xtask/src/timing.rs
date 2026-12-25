//! Timing checks on a loaded host. LuaProfiler measures wall time, so a preempted call reads slow. A timing check over its limit
//! is measured again (a pure call in place, a planner's by running its case again on a fresh server, cold caches included), and
//! the same limits are held against each call's minimum over the runs: the mod's own cost is there every time, the host's isn't.
//! A busy host also runs everything slower, which no repeat shows: `yard` is a fixed piece of Lua timed in the same command
//! as the work, and `paced` holds the limit against the work's best divided by how slow the yardstick's best was. It has to
//! be about as long as the work (a short one slips between the host's preemptions) and allocate as the mod's Lua does (an
//! arithmetic loop slows down more than the work, and let a doubled cost through).
use crate::R;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Runs a timing check gets before it fails.
const ATTEMPTS: u32 = 3;
const AGAIN: &str = " [timing: measuring again]";

/// Per key: each call's minimum so far (under `shape`), and how often its check failed.
static SEEN: Mutex<BTreeMap<String, (Vec<f64>, u32)>> = Mutex::new(BTreeMap::new());

fn seen() -> MutexGuard<'static, BTreeMap<String, (Vec<f64>, u32)>> {
    SEEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs of a key are held against each other when they made as many calls: another number is other work. (A stepped search,
/// whose runs may differ by a few calls, is matched call by call instead: `paced_at`.)
fn shape(key: &str, calls: usize) -> String {
    format!("{key} [{calls} calls]")
}

/// `times` (in call order) with each call's minimum over the earlier runs of as many calls under `key`.
pub fn best(key: &str, times: &[f64]) -> Vec<f64> {
    let mut seen = seen();
    let kept = seen.entry(shape(key, times.len())).or_default();
    lower(&mut kept.0, times)
}

/// Each of `kept` lowered to the time beside it; the first run's are taken as they are.
fn lower(kept: &mut Vec<f64>, times: &[f64]) -> Vec<f64> {
    if kept.is_empty() {
        *kept = times.to_vec();
    }
    for (k, t) in kept.iter_mut().zip(times) {
        *k = k.min(*t);
    }
    kept.clone()
}

/// The yardstick is one piece done as often as asked, so that its length scales (a longer table would leave the cache and
/// cost more a record): what the piece takes on the development host with a core to itself (`quiet.sh`), in ms.
const PIECE_MS: f64 = 0.67;
/// The most a slow host excuses.
const MOST_SLOW: f64 = 3.0;
/// Per key and call: the best yardstick so far, beside the best work in `SEEN`.
static YARDS: Mutex<BTreeMap<String, Vec<f64>>> = Mutex::new(BTreeMap::new());

fn pieces(ms: f64) -> f64 {
    (ms / PIECE_MS).round().max(1.0)
}

/// What `yard(ms)` takes on a quiet host: `ms` to the nearest piece.
fn quiet(ms: f64) -> f64 {
    pieces(ms) * PIECE_MS
}

/// Lua to put before timed work, in the same command: about `ms` long on a quiet host, printed as `YARD Duration: …`.
pub fn yard(ms: f64) -> String {
    let pieces = pieces(ms);
    format!(
        "do local p = helpers.create_profiler() local c = 0 for _ = 1, {pieces} do local t = {{}} for i = 1, 500 do \
         t[i] = {{x = i % 97, y = i % 89, name = 'n' .. i % 13}} end for _, v in pairs(t) do c = c + v.x * v.y + #v.name end end \
         p.stop() rcon.print({{'', 'YARD ', p}}) end "
    )
}

/// The yardstick's times in a reply, and the reply without them.
pub fn yards(reply: &str) -> (Vec<f64>, String) {
    let (mut times, mut rest) = (vec![], vec![]);
    for line in reply.lines() {
        match line.trim().strip_prefix("YARD Duration: ") {
            Some(t) => times.extend(t.trim_end_matches("ms").parse::<f64>().ok()),
            None => rest.push(line),
        }
    }
    (times, rest.join("\n"))
}

/// `best` with a yardstick: `samples` are each call's time and its command's yardstick's, `ms` what `yard` was asked for.
/// Each call's best work over the runs, divided by how much slower than quiet its best yardstick was.
pub fn paced(key: &str, ms: f64, samples: &[(f64, f64)]) -> Vec<f64> {
    let work: Vec<f64> = samples.iter().map(|x| x.0).collect();
    let stick: Vec<f64> = samples.iter().map(|x| x.1).collect();
    let work = best(key, &work);
    let mut yards = YARDS.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = lower(yards.entry(shape(key, stick.len())).or_default(), &stick);
    as_quiet(key, ms, &work, &kept)
}

/// Per key: each call's best work and yardstick, under its position in the search and which of the calls there it was.
type Places = BTreeMap<(String, usize), (f64, f64)>;
static PLACES: Mutex<BTreeMap<String, Places>> = Mutex::new(BTreeMap::new());

/// `paced` for a search stepped call by call, `at` each call's position in it. Should runs not make as many calls (the game's
/// own ticks reaching a search before the harness holds it take its first slices), a call is still held against those that did
/// the same: at its position, counted from the last there (the missing ones are the first).
pub fn paced_at(key: &str, ms: f64, at: &[String], samples: &[(f64, f64)]) -> Vec<f64> {
    assert_eq!(at.len(), samples.len(), "{key}: a position a call");
    let mut all = PLACES.lock().unwrap_or_else(PoisonError::into_inner);
    let places = all.entry(key.to_string()).or_default();
    let mut there: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut work, mut stick): (Vec<f64>, Vec<f64>) = at
        .iter()
        .zip(samples)
        .rev()
        .map(|(at, &(w, y))| {
            let n = there.entry(at).or_default();
            *n += 1;
            let kept = places.entry((at.clone(), *n)).or_insert((w, y));
            *kept = (kept.0.min(w), kept.1.min(y));
            *kept
        })
        .unzip();
    work.reverse();
    stick.reverse();
    as_quiet(key, ms, &work, &stick)
}

/// Each call's work divided by how much slower than quiet the host was by its yardstick.
fn as_quiet(key: &str, ms: f64, work: &[f64], kept: &[f64]) -> Vec<f64> {
    let out: Vec<f64> = work
        .iter()
        .zip(kept.iter())
        .map(|(w, y)| w / (y / quiet(ms)).clamp(1.0, MOST_SLOW))
        .collect();
    let most = |x: &[f64]| x.iter().copied().fold(0.0, f64::max);
    let least = kept.iter().copied().fold(f64::MAX, f64::min);
    println!(
        "  {key}: worst {:.2} ms, {:.2} as a quiet host would take it (yardstick {least:.2} ms, {:.2} quiet)",
        most(work),
        most(&out),
        quiet(ms)
    );
    out
}

/// The timed lines of a reply (`<tag>… Duration: 1.5ms`), each with the yardstick printed before it: a section a yardstick.
pub fn sections(reply: &str, tag: &str) -> Vec<Vec<(f64, f64)>> {
    let mut out: Vec<Vec<(f64, f64)>> = vec![];
    let mut yard = 0.0;
    for line in reply.lines().map(str::trim) {
        if let Some(t) = yards(line).0.first() {
            yard = *t;
            out.push(vec![]);
        } else if line.starts_with(tag)
            && let Some((_, after)) = line.split_once("Duration: ")
            && let Some(ms) = after.split("ms").next().and_then(|t| t.parse().ok())
            && let Some(section) = out.last_mut()
        {
            section.push((ms, yard));
        }
    }
    out
}

/// Sections that are the same work done over again, as one: each call's best work and best yardstick.
pub fn repeats(sections: &[Vec<(f64, f64)>]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = sections.first().cloned().unwrap_or_default();
    for section in sections.iter().skip(1) {
        for (kept, x) in out.iter_mut().zip(section) {
            *kept = (kept.0.min(x.0), kept.1.min(x.1));
        }
    }
    out
}

/// What a failure by a time limit carries. A run that failed by nothing else is written down as `slow` (case.rs), which
/// `round.sh` asks again on a quiet core before it counts.
pub const LIMIT: &str = " [time limit]";

/// The mark for a sum of `failures`: theirs, when every one is a time limit.
pub fn all_limits(failures: &[String]) -> &'static str {
    let all = !failures.is_empty() && failures.iter().all(|f| f.contains(LIMIT));
    if all { LIMIT } else { "" }
}

/// A run's `error` with another beside it that is no time limit (the game's log, closing the server): neither a limit's mark nor
/// one to run again is left, so that no good rerun drops it and the run isn't written `slow`.
pub fn besides(error: &str, other: &str) -> String {
    format!("{}\n{other}", error.replace(AGAIN, "").replace(LIMIT, ""))
}

/// `case::ensure` for a time limit measured once.
pub fn limit(case: &str, ok: bool, what: String) -> R<()> {
    crate::case::ensure(case, ok, format!("{what}{LIMIT}"))
}

/// `case::ensure` for a timing limit: a failure with runs left is one that [`retrying`] runs again.
pub fn check(case: &str, key: &str, ok: bool, what: String) -> R<()> {
    if ok {
        return crate::case::ensure(case, true, what);
    }
    let mut seen = seen();
    let what = format!("{what}{LIMIT}");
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
    fn a_slow_host_is_divided_out_and_a_slow_mod_is_not() {
        let q = quiet(2.0);
        let one = |key: &str, work: f64, stick: f64| paced(key, 2.0, &[(work, stick)])[0];
        // (The host twice as slow for both; then the work alone.)
        assert_eq!(one("t/host", 6.0, 2.0 * q), 3.0);
        assert_eq!(one("t/mod", 6.0, q), 6.0);
        // (A quicker host is not held to a tighter limit, a very slow one excuses no more than `MOST_SLOW`.)
        assert_eq!(one("t/quick", 3.0, q / 2.0), 3.0);
        assert_eq!(one("t/crawl", 9.0, 100.0 * q), 3.0);
        // (Over runs each keeps its own best.)
        assert_eq!(one("t/runs", 8.0, q), 8.0);
        assert_eq!(one("t/runs", 6.0, 2.0 * q), 6.0);
        let twice = "YARD Duration: 2ms\nBUILD Duration: 5ms\nBUILD Duration: 1ms\nYARD Duration: 3ms\nBUILD Duration: 4ms\nBUILD Duration: 2ms";
        assert_eq!(
            repeats(&sections(twice, "BUILD ")),
            [(4.0, 2.0), (1.0, 2.0)]
        );
        let (times, rest) = yards("YARD Duration: 1.5ms\nMAINT 1 Duration: 2ms\n{}");
        assert_eq!(
            (times, rest.as_str()),
            (vec![1.5], "MAINT 1 Duration: 2ms\n{}")
        );
    }

    #[test]
    fn each_call_keeps_its_minimum_and_another_run_shape_stands_alone() {
        assert_eq!(best("t/min", &[1.0, 9.0, 2.0]), [1.0, 9.0, 2.0]);
        assert_eq!(best("t/min", &[8.0, 1.0, 3.0]), [1.0, 1.0, 2.0]);
        assert_eq!(best("t/min", &[7.0]), [7.0]);
        // (And doesn't make the runs before and after it forget each other.)
        assert_eq!(best("t/min", &[9.0, 9.0, 1.0]), [1.0, 1.0, 1.0]);
    }

    #[tokio::test]
    async fn a_search_that_runs_short_is_matched_by_position_and_a_slow_slice_still_fails() {
        // (A search of five calls, three of them at one position. The game takes `taken` of the first before each run.)
        let at = ["begin", "sites", "sites", "sites", "done"].map(String::from);
        for (key, slow_every_run) in [("t/at-noise", false), ("t/at-slow", true)] {
            let mut runs = 0;
            let done = retrying(async || {
                let taken = [0, 2, 1][runs];
                let mut samples = [(1.0, quiet(2.0)); 5];
                // (The same slice of the search slow every run, or another one each time.)
                let slow = if slow_every_run { 3 } else { [3, 4, 2][runs] };
                samples[slow].0 = 9.0;
                runs += 1;
                let times = paced_at(key, 2.0, &at[taken..], &samples[taken..]);
                let max = times.into_iter().fold(0.0, f64::max);
                check("t", key, max <= 3.0, format!("{max} ms"))
            })
            .await;
            if slow_every_run {
                assert_eq!((done, runs), (Err("[t] 9 ms [time limit]".into()), 3));
            } else {
                assert_eq!((done, runs), (Ok(()), 2));
            }
        }
    }

    #[test]
    fn a_sum_of_failures_is_a_time_limit_only_when_each_is() {
        let slow = limit("t", false, "9 ms".into()).unwrap_err();
        let wrong = "[t] wrong answer".to_string();
        assert_eq!(all_limits(&[slow.clone(), slow.clone()]), LIMIT);
        assert_eq!(all_limits(&[slow, wrong]), "");
        assert_eq!(all_limits(&[]), "");
    }

    #[tokio::test]
    async fn a_fault_beside_a_time_limit_is_neither_run_again_nor_a_time_limit() {
        let mut runs = 0;
        let done: R<()> = retrying(async || {
            runs += 1;
            let slow = check("t", "t/fault", false, "9 ms".into()).unwrap_err();
            Err(besides(&slow, "Error while running event"))
        })
        .await;
        let e = done.unwrap_err();
        assert!(runs == 1 && !e.contains(LIMIT) && !e.contains(AGAIN), "{e}");
        assert!(e.contains("9 ms") && e.ends_with("\nError while running event"));
        assert_eq!(all_limits(&[e]), "");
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
                assert_eq!((done, runs), (Err("[t] 9 ms [time limit]".into()), 3));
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
