//! What a long run must have reached at its end. A run went three hours with one lab and not one green pack used, and passed (71cb28b3, 2026-12-24).
use crate::R;
use std::path::Path;

/// What stood and was done at the end of a run.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reached {
    green: u64,
    labs: u64,
    techs: u64,
}

/// A run with a floor: MAP_SEED, ENGINEERS, Space Age, RUN_HOURS, RESPECT_POLLUTION. `suite_record::VARIANTS` names each.
type Played = (&'static str, u64, bool, u64, bool);

/// About half of the lower of two good runs of each. Green packs used / labs standing / technologies done, 2026-12-24, on a head
/// before 71cb28b3 and on 0ce4b8aa:
/// 1177: 449/3/25 and 611/3/28; 90210: 616/3/27 and 474/3/27; 1177 with two engineers: 877/8/30 and 931/6/31;
/// 90210 in Space Age, four hours: 848/3/29 and 978/3/32. (The bad ones of 71cb28b3: 0/1/17, 0/1/17, 836/5/30, 60/3/21.)
/// With pollution not respected there is no good run yet (56243273 used no green pack, twice): it is held to what 1177 is held to.
#[rustfmt::skip]
const FLOORS: &[(Played, Reached)] = &[
    (("1177", 1, false, 3, true), Reached { green: 220, labs: 2, techs: 12 }),
    (("90210", 1, false, 3, true), Reached { green: 240, labs: 2, techs: 13 }),
    (("1177", 2, false, 3, true), Reached { green: 430, labs: 3, techs: 15 }),
    (("90210", 1, true, 4, true), Reached { green: 420, labs: 2, techs: 14 }),
    (("1177", 1, false, 3, false), Reached { green: 220, labs: 2, techs: 12 }),
];

/// The floor of the run `value` (an environment variable's value) describes; none for one that goes on from a save, plays with other mods or rules,
/// or has another seed, length or number of engineers.
fn floor_of(value: impl Fn(&str) -> Option<String>) -> Option<Reached> {
    let number = |key: &str, or: f64| value(key).and_then(|v| v.parse().ok()).unwrap_or(or);
    if value("RUN_SAVE").is_some() || value("RUN_MODS").is_some() {
        return None;
    }
    let (seed, age) = (
        value("MAP_SEED")?,
        value("TEST_SPACE_AGE").is_some_and(|v| v == "1"),
    );
    FLOORS
        .iter()
        .find(|((s, engineers, space_age, hours, pollution), _)| {
            *s == seed
                && *engineers as f64 == number("ENGINEERS", 1.0)
                && *space_age == age
                && *hours as f64 == number("RUN_HOURS", 3.0)
                && *pollution == (number("RESPECT_POLLUTION", 1.0) != 0.0)
        })
        .map(|f| f.1)
}

/// The end of a run by its record (rec.txt): the last look at the whole base, and the technologies done.
fn reached(record: &str) -> R<Reached> {
    let mut last = None;
    let mut techs = 0;
    for line in record.lines() {
        let f: Vec<&str> = line.splitn(4, '\t').collect();
        match f[..] {
            [_, "tech", ..] => techs += 1,
            // (The last line may be cut short.)
            [_, "snap", _, text] => {
                last = serde_json::from_str::<serde_json::Value>(text)
                    .ok()
                    .or(last)
            }
            _ => {}
        }
    }
    let last = last.ok_or("the record has no look at the base")?;
    let labs = last["machines"].as_object().map_or(0, |m| {
        m.iter()
            .filter(|(name, _)| name.starts_with("lab:"))
            .filter_map(|(_, n)| n.as_u64())
            .sum()
    });
    Ok(Reached {
        green: last["used"]["logistic-science-pack"].as_u64().unwrap_or(0),
        labs,
        techs,
    })
}

/// What is under the floor, named; nothing when all of it is reached.
fn short(got: Reached, floor: Reached) -> Vec<String> {
    [
        ("green packs used", got.green, floor.green),
        ("labs standing", got.labs, floor.labs),
        ("technologies done", got.techs, floor.techs),
    ]
    .iter()
    .filter(|(_, n, least)| n < least)
    .map(|(what, n, least)| format!("{what}: {n}, at least {least} wanted"))
    .collect()
}

/// Things of its own a run may lose before its last line says so. A floor of science doesn't see a wing of the base eaten:
/// MAP_SEED=1177 passed with 381 things lost to small biters and 409 green packs (612 in the same run's plays that lost none).
/// One engineer, pollution respected, 2026-12-27..29: 0 or 11 in the plays that went well, 381 and 534 in those that didn't.
const LOST_MOST: usize = 30;

/// What the record says was destroyed (`lost` lines: "<name> <x>,<y> by <enemy>"), said when it is more than LOST_MOST.
fn losses(record: &str) -> Option<String> {
    let mut names = std::collections::BTreeMap::<&str, usize>::new();
    let (mut n, mut first) = (0, None);
    for line in record.lines() {
        let f: Vec<&str> = line.splitn(4, '\t').collect();
        if let [tick, "lost", _, text] = f[..] {
            n += 1;
            first = first.or(Some(tick));
            *names
                .entry(text.split(' ').next().unwrap_or(text))
                .or_default() += 1;
        }
    }
    if n <= LOST_MOST {
        return None;
    }
    let mut names: Vec<_> = names.into_iter().collect();
    names.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let most: Vec<String> = names
        .iter()
        .take(3)
        .map(|(name, n)| format!("{n} {name}"))
        .collect();
    Some(format!(
        "LOST {n} things of its own (more than {LOST_MOST}), the first at tick {}: {}",
        first.unwrap_or("?"),
        most.join(", ")
    ))
}

/// Prints what the run whose record lies in `folder` reached, and fails it when that is under its floor or it shows what no run
/// may (`health.rs`).
pub(super) fn judge(folder: &Path) -> R<()> {
    let file = folder.join("rec.txt");
    let record = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let record = String::from_utf8_lossy(&record);
    let got = reached(&record)?;
    println!(
        "at the end: {} green packs used, {} labs, {} technologies",
        got.green, got.labs, got.techs
    );
    let mut wrong = super::health::ailments(&record);
    match floor_of(crate::case::selector) {
        Some(floor) => {
            let short = short(got, floor);
            if short.is_empty() {
                println!(
                    "floor reached: {} green packs, {} labs, {} technologies",
                    floor.green, floor.labs, floor.techs
                );
            } else {
                wrong.push(format!("too little science: {}", short.join("; ")));
            }
        }
        None => {
            crate::case::narrow();
            println!(
                "(no floor for this seed, length and way of playing: the science isn't asked, and this run isn't the release's)"
            );
        }
    }
    // (Last, so that it is what is read: a run can reach its floor and still have lost a wing of the base.)
    if let Some(lost) = losses(&record) {
        println!("{lost}");
    }
    if wrong.is_empty() {
        return Ok(());
    }
    Err(wrong.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(set: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |key| {
            set.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn only_the_runs_the_figures_come_from_have_a_floor() {
        let (one, two) = (
            floor_of(env(&[("MAP_SEED", "1177")])),
            floor_of(env(&[("MAP_SEED", "1177"), ("ENGINEERS", "2")])),
        );
        assert!(one.is_some() && two.is_some() && one != two);
        assert!(
            floor_of(env(&[
                ("MAP_SEED", "90210"),
                ("TEST_SPACE_AGE", "1"),
                ("RUN_HOURS", "4")
            ]))
            .is_some()
        );
        for other in [
            &[][..],
            &[("MAP_SEED", "5")],
            &[("MAP_SEED", "1177"), ("RUN_HOURS", "1.5")],
            &[("MAP_SEED", "1177"), ("RUN_SAVE", "x.zip")],
            &[("MAP_SEED", "1177"), ("TEST_SPACE_AGE", "1")],
            &[("MAP_SEED", "90210"), ("RESPECT_POLLUTION", "0")],
        ] {
            assert_eq!(floor_of(env(other)), None, "{other:?}");
        }
    }

    #[test]
    fn every_long_run_a_release_asks_for_has_its_own_floor() {
        let mut asked = 0;
        for variant in crate::suite_record::VARIANTS {
            let Some(switches) = variant.strip_prefix("long-run ") else {
                continue;
            };
            asked += 1;
            let value = |key: &str| {
                let mut set = switches.split(' ').filter_map(|s| s.split_once('='));
                set.find(|s| s.0 == key).map(|s| s.1.to_string())
            };
            assert!(floor_of(value).is_some(), "{variant}: no floor");
        }
        assert_eq!(asked, FLOORS.len(), "a floor no release run asks for");
    }

    #[test]
    fn a_run_that_lost_more_than_a_few_things_says_so() {
        let lost =
            |tick: usize, name: &str| format!("{tick}\tlost\t0\t{name} 1,2 by small-biter\n");
        let few: String = (0..LOST_MOST)
            .map(|i| lost(100 + i, "transport-belt"))
            .collect();
        assert_eq!(losses(&few), None);
        let more = few + &lost(900, "inserter") + "950\tsnap\t0\t{}\n";
        assert_eq!(
            losses(&more).unwrap(),
            "LOST 31 things of its own (more than 30), the first at tick 100: 30 transport-belt, 1 inserter"
        );
    }

    #[test]
    fn the_last_whole_look_counts_and_what_is_short_is_named() {
        let record = "1\ttech\t0\tlogistics\n9\tsnap\t0\t{\"used\":{\"logistic-science-pack\":7},\"machines\":{\"lab:working\":2,\"lab:no_power\":1,\"label:x\":9}}\n12\tsnap\t0\t{\"used\":{";
        let got = reached(record).unwrap();
        let want = Reached {
            green: 7,
            labs: 3,
            techs: 1,
        };
        assert_eq!(got, want);
        assert_eq!(short(got, want), Vec::<String>::new());
        assert_eq!(
            short(got, Reached { green: 8, ..want }),
            ["green packs used: 7, at least 8 wanted"]
        );
        assert!(reached("1\ttech\t0\tlogistics\n").is_err());
    }
}
