//! Who takes things out of a building (a part of `check`). Whether an engineer may is one question, `base_supply.may_take`, asked by the one
//! hand that takes, `base_supply.take_out`: so what moves items by itself is refused in any other file, and so is reading the map
//! setting "Take from the force's production" outside the supply engine. What stands besides is in `hands.txt`, which may only shrink.
use crate::{R, server::root};
use std::collections::BTreeMap;

const LIST: &str = "rust/crates/xtask/hands.txt";
/// The hand, and the moves it is made of (`core/util` only passes them on).
const HAND: [&str; 3] = ["production/base_supply_hand", "core/inventory", "core/util"];
/// Its `.clear()` is of the panels' elements.
const WINDOWS: &str = "ui/";
/// The supply engine: `base_supply` and its parts, and `supply`.
fn supply(file: &str) -> bool {
    file == "production/supply"
        || file == "production/base_supply"
        || file.starts_with("production/base_supply_")
}

/// What a line does that is on the list: moves (called, or only named: a move under another name is one too) of items, things mined whole, and reads of the setting. An
/// inserted copy with the stack emptied after (`clear`), a piece out of a grid and what a machine hands back for another recipe are moves too.
fn used(file: &str, line: &str) -> Vec<String> {
    let line = line.split("--").next().unwrap_or("");
    let mut out = vec![];
    if !HAND.contains(&file) && !file.starts_with(WINDOWS) {
        let moves = crate::js_regex!(
            r"\b(move_from|move_items|move_stack|move_off_line|transfer_stack|transfer_from_stack|swap_stack|remove_item|mine_entity|clear_items_inside)\b|\.(remove|mine) ?\(?\{|\b(mining_state) = \{mining = true|\.(clear)\(\)|\.(take) ?\(?\{equipment|(?:ipairs\(|return |[=,] ?)[\w.]+\.(set_recipe)\("
        );
        for c in moves.captures_iter(line) {
            let name = c.iter().skip(1).flatten().next();
            out.push(name.map_or("", |m| m.as_str()).to_string());
        }
    }
    let setting = crate::js_regex!(
        r"\bbase(?:_supply)?\.(?:on\(\)|SETTING)|ai-engineer-use-force-production"
    );
    if !supply(file) {
        out.extend(setting.find_iter(line).map(|_| "setting".to_string()));
    }
    out
}

/// `<times> <what> <file>` per line; `#` starts a comment.
fn listed(text: &str) -> R<BTreeMap<(String, String), usize>> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(|l| match l.split_whitespace().collect::<Vec<_>>()[..] {
            [n, what, file] if n.parse::<usize>().is_ok() => {
                Ok(((what.to_string(), file.to_string()), n.parse().unwrap_or(0)))
            }
            _ => Err(format!("{LIST}: not `<times> <what> <file>`: {l}")),
        })
        .collect()
}

fn problems(files: &[(String, String)], list: &BTreeMap<(String, String), usize>) -> Vec<String> {
    let mut found: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (file, text) in files {
        for (i, line) in text.lines().enumerate() {
            for what in used(file, line) {
                found.entry((what, file.clone())).or_default().push(i + 1);
            }
        }
    }
    let mut bad = vec![];
    // (`withdraw` once stood on the list, "checked by its own rules", and took what `may_take` refuses.)
    for (what, file) in list
        .keys()
        .filter(|(what, file)| what != "setting" && supply(file))
    {
        bad.push(format!(
            "{LIST}: {what} in {file}: the supply engine takes through its own hand (base_supply_hand), it is never listed"
        ));
    }
    for ((what, file), lines) in &found {
        let n = lines.len();
        match list.get(&(what.clone(), file.clone())) {
            Some(&was) if was == n => {}
            Some(&was) if was > n => {
                bad.push(format!("{LIST}: {what} in {file}: now {n}, lower its number"))
            }
            _ if what == "setting" => bad.push(format!(
                "mod/scripts/{file}.lua, lines {lines:?}: \"Take from the force's production\" is read by the supply engine alone: ask base_supply (may_take, available, find, ready), which knows it"
            )),
            _ => bad.push(format!(
                "mod/scripts/{file}.lua, lines {lines:?}: {what}: what leaves a building goes through base_supply.take_out, which asks whether it may (a move inside the engineer's own pack, or into a building, is put on {LIST})"
            )),
        }
    }
    for (what, file) in list.keys() {
        if !found.contains_key(&(what.clone(), file.clone())) {
            bad.push(format!(
                "{LIST}: {what} in {file}: not any more, take it out"
            ));
        }
    }
    bad
}

pub fn check() -> R<()> {
    println!("==> who takes things out of a building");
    let repo = root();
    let mut files = vec![];
    for path in crate::size::sources(&repo)? {
        let name = path
            .strip_prefix("mod/scripts/")
            .and_then(|p| p.strip_suffix(".lua"));
        if let (Some(name), Ok(text)) = (name, crate::disk::text(&repo.join(&path))) {
            files.push((name.to_string(), text));
        }
    }
    let text = crate::disk::text(&repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let bad = problems(&files, &listed(&text)?);
    if !bad.is_empty() {
        return Err(format!(
            "who takes things out of a building: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    who takes things out of a building: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(file: &str, text: &str, list: &str) -> Vec<String> {
        problems(&[(file.into(), text.into())], &listed(list).unwrap())
    }

    #[test]
    fn another_hand_is_told_unless_listed_and_the_list_only_shrinks() {
        let line = "util.move_items(chest.get_inventory(1), main, item)\n";
        assert!(told("job/x", line, "")[0].contains("take_out"));
        assert!(told("job/x", line, "1 move_items job/x # why\n").is_empty());
        assert!(told("job/x", line, "2 move_items job/x\n")[0].contains("lower"));
        assert!(told("job/x", "", "1 move_items job/x\n")[0].contains("take it out"));
        assert!(told("production/base_supply_hand", line, "").is_empty());
        for other in [
            "e.remove_item{name = item}",
            "inv.remove{name = item}",
            "e.mine_entity(chest, true)",
            "inv.remove({name = item})",
            "chest.mine{inventory = main}",
            "local move = util.move_items",
            "if inv.insert(st) >= st.count then st.clear() end",
            "chest.clear_items_inside()",
            "local got = grid.take{equipment = q}",
            "for _, left in ipairs(machine.set_recipe(want) or {}) do",
            "e.mining_state = {mining = true, position = p}",
        ] {
            assert_eq!(told("job/x", other, "").len(), 1, "{other}");
        }
        for none in [
            "-- util.move_items(a, b)",
            "e.mining_state = {mining = false}",
            "table.remove(list, 1)",
            "ghost.set_recipe(t.recipe)",
            "util.take(5)",
            "base_supply.take_out(rec, m, item, 1)",
        ] {
            assert!(told("job/x", none, "").is_empty(), "{none}");
        }
    }

    #[test]
    fn the_supply_engine_is_never_listed() {
        let line = "util.move_items(inventory_of(entry), main, item)\n";
        let list = "1 move_items production/base_supply # by its own rules\n";
        assert!(told("production/base_supply", line, list)[0].contains("never listed"));
    }

    #[test]
    fn the_setting_is_the_supply_engines() {
        for line in [
            "if base_supply.on() then",
            "if M.base.on() then",
            "settings.global[\"ai-engineer-use-force-production\"]",
        ] {
            assert!(
                told("job/x", line, "")[0].contains("supply engine"),
                "{line}"
            );
            assert!(told("production/supply", line, "").is_empty());
            assert!(told("production/base_supply_view", line, "").is_empty());
        }
    }
}
