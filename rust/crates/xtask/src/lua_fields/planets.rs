//! Which fields of an engineer's record stay with a planet it leaves: every one is on a list of the mod's crew/by_planet.lua.
use super::{Kind, Token, assigned, is, name, starts, tokens};
use std::collections::BTreeSet;

/// The file with the lists of an engineer's fields: what stays with a planet it leaves, what goes along (crew/by_planet.lua).
const PLANET_LISTS: &str = "scripts.crew.by_planet";

/// The words of the long strings `by_planet` binds to the names that start with `of` (`REC_…`, `DEFENSE_…`).
fn listed<'a>(t: &'a [Token], of: &str) -> BTreeSet<&'a str> {
    (1..t.len())
        .filter(|&i| name(t, i).is_some_and(|n| n.starts_with(of)) && is(t, i - 1, "local"))
        .filter_map(|i| t.get(i + 2).filter(|x| x.kind == Kind::Str))
        .flat_map(|x| x.text.split_whitespace())
        .collect()
}

/// The names a file gives an engineer's record besides `rec`: `x = storage.engineers[…]`, `x = engineer.rec(…)` or `.get(…)`, and
/// `for …, x in pairs(storage.engineers)`.
fn records(t: &[Token]) -> BTreeSet<&str> {
    let mut out = BTreeSet::from(["rec"]);
    for i in 2..t.len() {
        let whole = is(t, i, "storage") && is(t, i + 1, ".") && is(t, i + 2, "engineers");
        if whole && is(t, i + 3, "[") {
            // (What follows the `]` that closes it: `.field`, `and …` or the next of several values is not the record of that name.)
            let mut depth = 0;
            let close = (i + 3..t.len()).find(|&k| {
                depth += i32::from(is(t, k, "[")) - i32::from(is(t, k, "]"));
                depth == 0
            });
            if is(t, i - 1, "=")
                && close.is_some_and(|k| ![".", ",", "and"].iter().any(|x| is(t, k + 1, x)))
            {
                out.extend(name(t, i - 2));
            }
        } else if whole
            && is(t, i - 1, "(")
            && is(t, i - 2, "pairs")
            && i >= 4
            && is(t, i - 3, "in")
        {
            out.extend(name(t, i - 4));
        } else if is(t, i, "engineer")
            && is(t, i - 1, "=")
            && is(t, i + 1, ".")
            && is(t, i + 3, "(")
            && (is(t, i + 2, "rec") || is(t, i + 2, "get"))
        {
            out.extend(name(t, i - 2));
        }
    }
    out
}

/// The names a file gives `rec.defense` (`local d = rec.defense`).
fn aliases(t: &[Token]) -> BTreeSet<&str> {
    (0..t.len())
        .filter(|&i| is(t, i, "local") && is(t, i + 2, "=") && is(t, i + 4, "."))
        .filter(|&i| is(t, i + 5, "defense") && !is(t, i + 6, ".") && !is(t, i + 6, "("))
        .filter_map(|i| name(t, i + 1))
        .collect()
}

/// Every write of a field of `rec.defense` in a file, or of something in it (`d.taken[item] = `): (field, line). (A field
/// named by a variable, or a table handed to a function, isn't seen.)
pub fn defense_writes(src: &str) -> Vec<(String, usize)> {
    let t = tokens(src);
    let (records, aliases) = (records(&t), aliases(&t));
    let mut out = vec![];
    for i in 0..t.len() {
        if i > 0 && (is(&t, i - 1, ".") || is(&t, i - 1, ":")) || !is(&t, i + 1, ".") {
            continue;
        }
        let at = if name(&t, i).is_some_and(|n| records.contains(n))
            && is(&t, i + 2, "defense")
            && is(&t, i + 3, ".")
        {
            i + 4
        } else if name(&t, i).is_some_and(|n| aliases.contains(n)) {
            i + 2
        } else {
            continue;
        };
        let mut end = at + 1;
        loop {
            if is(&t, end, ".") {
                end += 2;
            } else if is(&t, end, "[") {
                let mut depth = 0;
                while end < t.len() {
                    depth += i32::from(is(&t, end, "[")) - i32::from(is(&t, end, "]"));
                    end += 1;
                    if depth == 0 {
                        break;
                    }
                }
            } else {
                break;
            }
        }
        if let Some(field) = name(&t, at)
            && starts(&t, i)
            && assigned(&t, end)
        {
            out.push((field.to_string(), t[i].line));
        }
    }
    out
}

/// Every assignment to a field of an engineer's record (`rec.x`), or of its `rec.defense` (also through the name a file gives it,
/// `local d = rec.defense`), that is on no list of `by_planet`: nobody has said whether it stays with the planet. (A record handed to a
/// function under another name isn't seen here: the two-planets suite looks at a real record too.)
pub fn unlisted(mod_files: &[(String, String)]) -> Vec<String> {
    let Some((_, lists)) = mod_files.iter().find(|(m, _)| m == PLANET_LISTS) else {
        return vec![format!("{PLANET_LISTS} is gone: the fields' lists")];
    };
    let lists = tokens(lists);
    let (rec, defense) = (listed(&lists, "REC_"), listed(&lists, "DEFENSE_"));
    let mut out = Vec::new();
    for (module, src) in mod_files.iter().filter(|(m, _)| m != PLANET_LISTS) {
        let t = tokens(src);
        let aliases = aliases(&t);
        let records = records(&t);
        for i in 0..t.len() {
            if i > 0 && (is(&t, i - 1, ".") || is(&t, i - 1, ":")) || !is(&t, i + 1, ".") {
                continue;
            }
            let (list, at, shown) = if name(&t, i).is_some_and(|n| records.contains(n))
                && is(&t, i + 2, "defense")
                && is(&t, i + 3, ".")
            {
                (&defense, i + 4, "rec.defense")
            } else if name(&t, i).is_some_and(|n| records.contains(n)) {
                (&rec, i + 2, "rec")
            } else if name(&t, i).is_some_and(|n| aliases.contains(n)) {
                (&defense, i + 2, "rec.defense")
            } else {
                continue;
            };
            if let Some(field) = name(&t, at)
                && starts(&t, i)
                && assigned(&t, at + 1)
                && !list.contains(field)
            {
                out.push(format!(
                    "mod/{}.lua:{}: `{shown}.{field}` is on no list of mod/scripts/crew/by_planet.lua: say there whether it stays with the planet the engineer leaves",
                    module.replace('.', "/"),
                    t[i].line
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_field_nobody_said_stays_or_goes_is_found() {
        let lists = "local REC_STAYS = [[pollution\n  farm_tried]]\nlocal REC_ALONG = [[job]]\nlocal DEFENSE_STAYS = [[last]]\n";
        let code = "rec.job, rec.fresh = nil, 1\nif rec.other == 2 then rec.pollution = rec.gone end\n\
            local d = rec.defense or {}\nd.last = 1\nd.count = (d.count or 0) + 1\nrec.defense.seen = true\nx.rec.free = 1\n\
            local own = storage.engineers[id]\nown.turned = 1\nlocal e = storage.engineers[ids[1]].entity\ne.health = 1\n\
            for _, other in pairs(storage.engineers) do other.met = 1 end\nlocal kept = engineer.rec(id)\nif kept then kept.stamp = 1 end\n";
        let found = super::unlisted(&[
            ("scripts.crew.by_planet".to_string(), lists.to_string()),
            ("scripts.a".to_string(), code.to_string()),
        ]);
        let fields: Vec<&str> = found.iter().filter_map(|f| f.split('`').nth(1)).collect();
        assert_eq!(
            fields,
            [
                "rec.fresh",
                "rec.defense.count",
                "rec.defense.seen",
                "rec.turned",
                "rec.met",
                "rec.stamp"
            ]
        );
    }
}
