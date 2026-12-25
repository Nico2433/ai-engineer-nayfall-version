//! What no long run may show, whatever its seed, length and way of playing. A run that swapped a belt and an underground belt on
//! one tile for two hours passed, having no floor to be held to (562432737c, 2026-12-25). The limits sit between the kept good
//! runs (at most 5 builds on a spot, 5 minutes on one aim or without a new one, 19 with nothing new) and that one (1,507 builds,
//! 51 minutes on one aim, 57 with nothing new). Loops they don't see: a machine moved to a new spot again and again, and one
//! engineer's circles while another builds.
use super::HALF;
use crate::spots::MOST_ON_A_SPOT;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Ten minutes on one aim with nothing built on a new spot and nothing researched.
const SAME_AIM: u64 = 36_000;
/// Ten minutes in which no engineer takes up an aim.
const NO_AIM: u64 = 36_000;
/// Half an hour in which nothing is built on a new spot, researched or made that never was.
const NOTHING_NEW: u64 = 108_000;

/// The longest stretch between two marks: its length and the tick it began.
#[derive(Default)]
struct Gap {
    since: u64,
    longest: (u64, u64),
}

impl Gap {
    fn mark(&mut self, tick: u64) {
        self.longest = self
            .longest
            .max((tick.saturating_sub(self.since), self.since));
        self.since = tick;
    }

    /// Named when the stretch, the one the record ends in too, is over `most`.
    fn over(mut self, end: u64, most: u64, what: &str) -> Option<String> {
        self.mark(end);
        let (length, from) = self.longest;
        (length > most).then(|| {
            format!(
                "{what} for {} minutes from tick {from}, at most {} allowed",
                length / 3600,
                most / 3600
            )
        })
    }
}

/// What is wrong with the run of this record (rec.txt), named; nothing for a healthy one.
pub(super) fn ailments(record: &str) -> Vec<String> {
    let mut spots: HashMap<(i64, i64), u64> = HashMap::new();
    let mut techs = HashSet::new();
    // Each engineer's aim and the tick it was first taken up, since anything new last happened.
    let mut aims: HashMap<&str, (&str, u64)> = HashMap::new();
    let mut longest = (0, "", 0);
    // Each half hour's last count of everything made, and the tick it was taken at.
    let mut made: BTreeMap<u64, (u64, serde_json::Value)> = BTreeMap::new();
    let mut ever_made = HashSet::new();
    // (Counted from the record's first line: a run that goes on from a save starts late.)
    let (mut aimed, mut new) = (Gap::default(), Gap::default());
    let (mut started, mut end) = (false, 0);
    for line in record.lines() {
        let f: Vec<&str> = line.splitn(4, '\t').collect();
        let [tick, kind, who, text] = f[..] else {
            continue;
        };
        let Ok(tick) = tick.parse::<u64>() else {
            continue;
        };
        if !started {
            (started, aimed.since, new.since) = (true, tick, tick);
        }
        end = tick;
        match kind {
            "built" => {
                let mut xy = text.rsplit(' ').next().unwrap_or("").split(',');
                let mut at = || xy.next()?.parse::<f64>().ok().map(|v| v.floor() as i64);
                if let (Some(x), Some(y)) = (at(), at()) {
                    let n = spots.entry((x, y)).or_default();
                    *n += 1;
                    if *n == 1 {
                        aims.clear();
                        new.mark(tick);
                    }
                }
            }
            "tech" if techs.insert(text) => {
                aims.clear();
                new.mark(tick);
            }
            "aim" => {
                aimed.mark(tick);
                let aim = text.split(" | ").next().unwrap_or(text);
                let held = aims.entry(who).or_insert((aim, tick));
                if held.0 != aim {
                    *held = (aim, tick);
                }
                if tick - held.1 > longest.0 {
                    longest = (tick - held.1, aim, held.1);
                }
            }
            "snap" => {
                if let Ok(mut s) = serde_json::from_str::<serde_json::Value>(text) {
                    for (item, n) in s["made"].as_object().into_iter().flatten() {
                        if n.as_u64() > Some(0) && ever_made.insert(item.clone()) {
                            new.mark(tick);
                        }
                    }
                    made.insert(tick / HALF, (tick, s["made"].take()));
                }
            }
            _ => {}
        }
    }
    let mut wrong = vec![];
    if let Some((at, n)) = spots.iter().max_by_key(|(at, n)| (**n, **at))
        && *n > MOST_ON_A_SPOT
    {
        wrong.push(format!(
            "built {n} times on one spot ({},{}), at most {MOST_ON_A_SPOT} allowed",
            at.0, at.1
        ));
    }
    if longest.0 > SAME_AIM {
        wrong.push(format!(
            "\"{}\" for {} minutes from tick {} with nothing new built or researched, at most {} allowed",
            longest.1,
            longest.0 / 3600,
            longest.2,
            SAME_AIM / 3600
        ));
    }
    wrong.extend(aimed.over(end, NO_AIM, "no new aim"));
    wrong.extend(new.over(end, NOTHING_NEW, "nothing new built, researched or made"));
    let mut before: Option<serde_json::Value> = None;
    for (half, (tick, now)) in made {
        // (A half hour cut short says nothing yet.)
        if tick + 3600 < (half + 1) * HALF {
            continue;
        }
        if let Some(was) = before.as_ref().and_then(|b| b.as_object())
            && !was.is_empty()
            && !was.iter().any(|(item, n)| now[item].as_u64() > n.as_u64())
        {
            wrong.push(format!(
                "nothing that was made before was made in half hour {}",
                half + 1
            ));
        }
        before = Some(now);
    }
    wrong
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spot_built_over_an_aim_held_and_a_half_hour_with_nothing_made_are_named() {
        let built = |tick: u64, x: i64| format!("{tick}\tbuilt\t1\t7 transport-belt {x}.5,-62.5\n");
        let aim = |tick: u64| format!("{tick}\taim\t1\tbuilding the ore lines | place:x:{tick}\n");
        let snap = |half: u64, plates: u64| {
            format!(
                "{}\tsnap\t0\t{{\"made\":{{\"iron-plate\":{plates}}}}}\n",
                (half + 1) * HALF - 100
            )
        };
        let mut well = String::new();
        for i in 0..MOST_ON_A_SPOT {
            well += &built(i, -48);
        }
        well += &aim(100);
        well += &aim(100 + SAME_AIM);
        // (Something new ends the count of the aim.)
        well += &built(100 + SAME_AIM + 1, 3);
        well += &aim(100 + SAME_AIM + 2);
        well += &snap(0, 5);
        well += &snap(1, 6);
        let said = |record: &str| {
            let mut all = ailments(record);
            all.retain(|a| !a.starts_with("no new aim") && !a.starts_with("nothing new "));
            all
        };
        assert_eq!(said(&well), Vec::<String>::new());
        let ill = well.clone() + &built(200, -48) + &aim(100 + 2 * SAME_AIM + 3) + &snap(2, 6);
        assert_eq!(
            said(&ill),
            [
                "built 11 times on one spot (-49,-63), at most 10 allowed",
                "\"building the ore lines\" for 10 minutes from tick 36102 with nothing new built or researched, at most 10 allowed",
                "nothing that was made before was made in half hour 3",
            ]
        );
    }

    #[test]
    fn ten_minutes_without_an_aim_and_thirty_with_nothing_new_are_named() {
        let aim = |tick: u64| format!("{tick}\taim\t1\taim {tick} | x\n");
        let built = |tick: u64, x: u64| format!("{tick}\tbuilt\t1\t7 pipe {x}.5,0.5\n");
        let aims = |to: u64| {
            (0..=to / NO_AIM)
                .map(|i| aim(i * NO_AIM))
                .collect::<String>()
        };
        let well = aims(2 * NOTHING_NEW)
            + &built(0, 1)
            + &built(NOTHING_NEW, 2)
            + &format!("{}\tstate\t1\tidle\n", 2 * NOTHING_NEW);
        assert_eq!(ailments(&well), Vec::<String>::new());
        // (The record ends in the stretch; a spot built again is nothing new.)
        let stuck = aims(NOTHING_NEW) + &built(0, 1) + &built(9, 1) + &built(NOTHING_NEW + 1, 1);
        assert_eq!(
            ailments(&stuck),
            [
                "nothing new built, researched or made for 30 minutes from tick 0, at most 30 allowed"
            ]
        );
        let unaimed = aim(100) + &built(100, 1) + &built(101 + NO_AIM, 2);
        assert_eq!(
            ailments(&unaimed),
            ["no new aim for 10 minutes from tick 100, at most 10 allowed"]
        );
    }
}
