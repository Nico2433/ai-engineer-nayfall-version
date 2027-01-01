//! A reason kept in a field and read elsewhere. Which fields hold one is learnt from every write in any file: by the
//! field's name (`goal.z = why`), or, for a record (`rec.fuel_cycle = {text = why}`), by the holder and the key, also
//! through `local c = rec.fuel_cycle`. A template's fact that was given a reason may only be said.

use super::{
    File, Known, closing, expressions, is, name_at, opening, reason_table, targets, used_as_text,
    values,
};
use std::collections::BTreeSet;

/// The fields that hold a reason and are read somewhere else, written by hand: (holder, key); `*` for a field followed
/// wherever it is. A write of a reason into any other field is a problem: listed here, its reads are followed.
pub(super) const HELD: [(&str, &str); 45] = [
    ("fuel_cycle", "text"),
    // (The clear's job, said as it is handed to its end or to a reply.)
    ("job", "abandoned"),
    ("job", "artillery_why"),
    ("job", "flee_why"),
    ("job", "leave_why"),
    ("job", "no_atomic"),
    // (The estimates': the nearest plan's shortfall, and what the atomic plan was chosen over.)
    ("short", "said"),
    ("short", "way"),
    ("atomic", "others"),
    ("plan", "may_die"),
    ("fuel_wait", "text"),
    ("waiting", "text"),
    ("unmade", "text"),
    // (`b` is the block's state; `w.broken` is the survey's list of drills.)
    ("b", "broken"),
    ("best", "tried"),
    ("goal", "fluid"),
    ("hung", "short"),
    ("info", "partial"),
    ("search", "last"),
    ("short", "stopped"),
    ("w", "short"),
    ("t", "detail"),
    ("p", "gone"),
    ("a", "no"),
    ("l", "from"),
    ("F", "no_loop"),
    ("S", "gwhy"),
    // (A size, never said: the rule takes it from a call that gives a reason when it fails.)
    ("block", "h"),
    ("goal", "held_back"),
    ("goal", "reason_before"),
    ("s", "lines_why"),
    ("*", "line_why"),
    ("*", "chest_full"),
    ("*", "out_of_seeds"),
    ("*", "drill_wait"),
    ("*", "job_error"),
    ("*", "blocker_why"),
    ("*", "lost_why"),
    ("*", "ran_reason"),
    ("*", "fluid_problem"),
    ("*", "blocked_by"),
    ("*", "over_budget"),
    ("*", "refusal"),
    ("*", "doubled"),
    ("*", "support_left"),
];

#[derive(Clone, Default, PartialEq)]
pub(super) struct Held {
    /// (code, fact)
    facts: BTreeSet<(String, String)>,
    /// (holder, field, file, line): the writes seen of a reason into a field not in `HELD`.
    pub(super) unlisted: BTreeSet<(String, String, String, usize)>,
}

fn listed(holder: &str, key: &str) -> bool {
    HELD.iter()
        .any(|&(h, k)| k == key && (h == holder || h == "*"))
}

impl Held {
    /// Whether the chain `[a, end)` reads a listed field.
    pub(super) fn reads(&self, file: &File, a: usize, end: usize) -> bool {
        let t = &file.t;
        end >= a + 3 && listed(&t[end - 3].text, &t[end - 1].text)
    }

    /// After `name = [a, b)`: where that hands on a record, the reasons in it are held as `name.key`.
    pub(super) fn alias(
        &self,
        file: &File,
        tainted: &mut BTreeSet<String>,
        name: &str,
        a: usize,
        b: usize,
    ) {
        let t = &file.t;
        let prefix = format!("{name}.");
        tainted.retain(|x| !x.starts_with(&prefix));
        for k in a + 1..b {
            if is(t, k - 1, ".") && !is(t, k + 1, ".") && !is(t, k + 1, "[") && !is(t, k + 1, "(") {
                for (holder, key) in HELD {
                    if t[k].text == holder {
                        tainted.insert(format!("{name}.{key}"));
                    }
                }
            }
        }
    }

    /// What the token `i` shows: a write into a field, or a reason table given a reason as a fact.
    pub(super) fn learn(
        &mut self,
        file: &File,
        known: &Known,
        tainted: &BTreeSet<String>,
        i: usize,
    ) {
        let t = &file.t;
        let tainted_value =
            |a: usize, b: usize| values(file, known, tainted, a, b).reasons.contains(&0);
        // (`k = value` entries of the table opening at `a`.)
        let entries = |a: usize| {
            expressions(t, a + 1)
                .into_iter()
                .filter(|&(x, y)| y > x + 2 && is(t, x + 1, "="))
                .map(|(x, y)| (t[x].text.clone(), x + 2, y))
                .collect::<Vec<_>>()
        };
        if is(t, i, "{") && reason_table(t, i) {
            let all = entries(i);
            let code = all
                .iter()
                .find(|x| x.0 == "code")
                .map(|x| t[x.1].text.clone());
            for (key, a, b) in all {
                if let Some(code) = &code
                    && key != "code"
                    && tainted_value(a, b)
                {
                    self.facts.insert((code.clone(), key));
                }
            }
            return;
        }
        if !is(t, i, "=") || opening(t, i).is_some_and(|o| is(t, o, "{") || is(t, o, "(")) {
            return;
        }
        let list = expressions(t, i + 1);
        for (n, (_, _, end)) in targets(t, i).unwrap_or_default().into_iter().enumerate() {
            // (`holder.field =`, or `holder.field[x] =`: then only what the table put there holds.)
            let (at, indexed) = match is(t, end - 1, "]") {
                true => (opening(t, end - 1).unwrap_or(0), true),
                false => (end, false),
            };
            if at < 3 || !is(t, at - 2, ".") {
                continue;
            }
            let Some(field) = name_at(t, at - 1) else {
                continue;
            };
            let holder = name_at(t, at - 3).unwrap_or("");
            let mut write = |holder: &str, key: &str| {
                if !listed(holder, key) && !super::FIELDS.contains(&key) {
                    let seen = (
                        holder.to_string(),
                        key.to_string(),
                        file.name.clone(),
                        t[i].line,
                    );
                    self.unlisted.insert(seen);
                }
            };
            match list.get(n) {
                Some(&(a, b)) if is(t, a, "{") && closing(t, a) + 1 == b && !reason_table(t, a) => {
                    for (key, x, y) in entries(a) {
                        if tainted_value(x, y) {
                            write(field, &key);
                        }
                    }
                }
                Some(&(a, b)) => {
                    if !indexed && tainted_value(a, b) {
                        write(holder, field);
                    }
                }
                None => {
                    let more = |&(a, b): &(usize, usize)| {
                        values(file, known, tainted, a, b)
                            .reasons
                            .contains(&(n + 1 - list.len()))
                    };
                    if !indexed && list.last().is_some_and(more) {
                        write(holder, field);
                    }
                }
            }
        }
    }

    /// Each place a template treats as text a fact it was given a reason in.
    pub(super) fn templates(&self, file: &File) -> Vec<(usize, String, &'static str)> {
        let t = &file.t;
        let mut out = vec![];
        for f in &file.functions {
            let (Some((code, _)), Some(facts)) = (&f.name, f.params.first()) else {
                continue;
            };
            for i in f.from..f.to {
                if t[i].text == *facts
                    && is(t, i + 1, ".")
                    && name_at(t, i + 2)
                        .is_some_and(|k| self.facts.contains(&(code.clone(), k.to_string())))
                    && let Some(how) = used_as_text(t, i, i + 3)
                {
                    out.push((t[i].line, format!("{facts}.{}", t[i + 2].text), how));
                }
            }
        }
        out
    }
}
