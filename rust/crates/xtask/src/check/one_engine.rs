//! One engine a row (a part of `check`), for the rows of engines.rs and changes.rs. An engine is a file, or a file and its
//! parts (`<name>`, `<name>_*`), or a folder; `LAST` names the function of it that has the last word, which has to be there,
//! and no file outside an engine requires one of its parts. A row that names several engines, or none, stands in
//! `engines_several.txt` with its reason and its mend, as does a file that requires a part (`part <file> <part>`). That list
//! may only shrink: nothing here adds a line.
//!
//! Not seen: that the named function really weighs everything, and that the others in the engine ask it.
use crate::{R, server::root};
use std::collections::{BTreeMap, BTreeSet};

const LIST: &str = "rust/crates/xtask/engines_several.txt";

/// (row, `<file under mod/scripts>.<function>`), or `folder` where the folder itself is the engine.
#[rustfmt::skip]
const LAST: &[(&str, &str)] = &[
    ("set-access", "core/access.may_use"),
    ("set-cheats", "tool/tools_cheat.allowed"),
    ("set-pollution", "auto/pollution.measure"),
    ("set-chart", "crew/chart.on"),
    ("set-limit", "crew/roster.cap"),
    ("set-stuck", "job/jobs_walking.unstick"),
    ("walking", "crew/motion.step"),
    ("driving", "crew/motion.pedals"),
    ("seat", "crew/vehicle_route.seat"),
    ("path", "crew/motion.ask"),
    ("walk-no", "job/jobs_walking.refuse"),
    ("kit-on", "combat/defense_status.run"),
    ("stop-mark", "crew/stopped.holds"),
    ("stay-in", "combat/vehicle.driven"),
    ("hold-fire", "crew/engineer_reflex.lock"),
    ("tasks", "job/tasks.tick"),
    ("raw-count", "job/base_supply_view.look_over"),
    ("look-clock", "job/base_supply_view.look_over"),
    ("count", "job/base_supply_view.look_over"),
    ("so-far", "job/base_supply_view.look_over"),
    ("teleport", "job/jobs_walking.unstick"),
    ("evade", "combat/defense_reaction.engaged"),
    ("refuge", "knowledge/refuge.of"),
    ("ground", "job/ground.at"),
    ("put-down", "job/put_down.tick"),
    ("stage", "auto/autopilot_place.stage"),
    ("create", "job/build_site.create"),
    ("can-place", "core/util.can_build"),
    ("revive", "job/build_site.revive"),
    ("destroy", "folder"),
    ("orders", "tool/tools_deconstruct.deconstruct"),
    ("machine-off", "production/machine_off.hold"),
    ("chart", "crew/chart.tick"),
    ("crafting", "crew/crafts.tick"),
    ("research", "production/research_own.sweep"),
    ("researched", "crew/triggers.credit"),
    ("powered", "knowledge/poles.powered"),
    ("robots", "job/jobs_ghost_rules.robots_share"),
    ("stock-key", "job/base_supply.item_key"),
    ("item-recipe", "core/handcraft.item_recipe"),
    ("last-user", "core/access.may_work"),
    ("admin", "core/access.may_use"),
    ("enemy", "core/enemies.hostile"),
    ("events", "core/guard.on"),
    ("guard", "combat/guards.decide"),
    ("mods", "folder"),
    ("mining", "crew/engineer_body.mine"),
    ("gun-in-hand", "crew/engineer_reflex.aim"),
    ("shooting", "crew/engineer_reflex.aim"),
    ("target", "crew/shot.choose"),
    ("blast", "crew/shot.clear_to_fire"),
    ("gun-slot", "combat/wear.hold"),
    ("gear-table", "combat/gear.roles"),
    ("feed-table", "job/feed.may"),
    ("turret-ammo", "combat/defense_upkeep.load_turret"),
    ("feed-trip", "auto/autopilot_actions.round"),
    ("fuel-choice", "job/feed.choose"),
    ("spider-aim", "core/spider_aim.set"),
    ("artillery-auto", "combat/defense_artillery.artillery"),
    ("turret-targets", "core/turret_filter.set"),
    ("gunner", "crew/vehicle_route.seat"),
    ("stacks", "core/inventory.move_stack"),
    ("equipment", "combat/defense_equipment.equipment"),
    ("repair", "combat/mend.tick"),
    ("capsules", "combat/capsule.throw"),
    ("schedule", "crew/ship.send"),
    ("blueprints", "job/blueprint_place.build"),
    ("chunks", "crew/chart.tick"),
    ("map-tag", "crew/marks.put"),
    ("pin", "crew/pins.sweep"),
    ("surface", "job/kind_travel.tick"),
    ("camera", "ui/director.tick"),
    ("burner", "job/shut_in.put_back"),
    ("drill-target", "core/proto.drill_target"),
    ("facing", "job/build_site.create"),
    ("paste", "job/build_site.revive"),
    ("color", "crew/engineer_body.set_color"),
    ("ghost-tags", "knowledge/parts.post_died"),
    ("compat-props", "folder"),
];

#[derive(Debug, PartialEq)]
enum Engine<'a> {
    /// Nothing does it.
    Nobody,
    /// A file (its parts too) or, ending in `/`, a folder.
    One(&'a str),
    Several,
}

/// Whether `file` is the engine `name` or a part of it.
fn of(name: &str, file: &str) -> bool {
    file == name
        || name.ends_with('/') && file.starts_with(name)
        || file
            .strip_prefix(name)
            .is_some_and(|rest| rest.starts_with('_'))
}

fn engine(owners: &str) -> Engine<'_> {
    let stems: Vec<&str> = owners
        .split_whitespace()
        .map(|o| o.strip_suffix('*').map_or(o, |s| s.trim_end_matches('_')))
        .collect();
    match stems.iter().min_by_key(|s| s.len()) {
        None => Engine::Nobody,
        Some(&first) if stems.iter().all(|s| of(first, s)) => Engine::One(first),
        Some(_) => Engine::Several,
    }
}

/// (row, its owners, whether a row with no owners is one with no engine yet, not one nothing may do)
fn rows() -> Vec<(&'static str, &'static str, bool)> {
    let engines = super::engines::ROWS.iter().map(|r| (r.0, r.3, false));
    let changes = super::changes::ROWS.iter().map(|r| (r.0, r.3, true));
    engines.chain(changes).collect()
}

/// Whether `function` is defined in `text`.
fn defines(text: &str, function: &str) -> bool {
    let named = format!(
        r"(?m)^\s*(?:local\s+)?function\s+(?:\w+[.:])*{function}\s*\(|\b{function}\s*=\s*function\b|^M\.{function}\s*="
    );
    regex::Regex::new(&named).is_ok_and(|r| r.is_match(text))
}

/// `files`: (name under mod/scripts, text).
fn problems(
    rows: &[(&str, &str, bool)],
    last: &[(&str, &str)],
    files: &[(String, String)],
    list: &str,
) -> Vec<String> {
    let mut bad = vec![];
    let mut listed = BTreeSet::new();
    // (file, part it requires) that stand.
    let mut parts = BTreeSet::new();
    for line in list
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let part = crate::js_regex!(r"^part ([\w/]+) ([\w/]+) (?:L\d+|none): [^?].*$");
        if let Some(c) = part.captures(line) {
            let of = |i| c.get(i).map_or("", |m| m.as_str()).to_string();
            parts.insert((of(1), of(2)));
            continue;
        }
        match crate::js_regex!(r"^([a-z-]+) (?:L\d+|none): [^?].*$").captures(line) {
            Some(c) => {
                listed.insert(c.get(1).map_or("", |m| m.as_str()));
            }
            None => bad.push(format!(
                "{LIST}: not `<row> <L-number or none>: <why>`: {line}"
            )),
        }
    }
    let last: BTreeMap<_, _> = last.iter().copied().collect();
    // (file, a module it requires), read once.
    let requires: Vec<(&str, String)> = files
        .iter()
        .flat_map(|(file, text)| {
            crate::js_regex!(r#"require\("scripts\.([\w.]+)"\)"#)
                .captures_iter(text)
                .map(move |c| (file.as_str(), c[1].replace('.', "/")))
        })
        .collect();
    let mut standing = BTreeSet::new();
    let mut required_parts = BTreeSet::new();
    for &(row, owners, unowned_is_open) in rows {
        let engine = engine(owners);
        let open = engine == Engine::Several || unowned_is_open && engine == Engine::Nobody;
        if open {
            standing.insert(row);
            if !listed.contains(row) {
                bad.push(format!(
                    "row {row}: names {} engines ({owners}): give it one, which weighs what the others know, and have them ask it",
                    if engine == Engine::Nobody { "no" } else { "several" }
                ));
            }
            continue;
        }
        let Engine::One(name) = engine else {
            continue;
        };
        let part_of = |m: &str| !name.ends_with('/') && m != name && of(name, m);
        for (file, required) in requires.iter().filter(|(f, m)| part_of(m) && !of(name, f)) {
            let pair = (file.to_string(), required.clone());
            if !parts.contains(&pair) && !required_parts.contains(&pair) {
                bad.push(format!(
                    "mod/scripts/{file}.lua requires {required}, a part of the engine {name} (row {row}): ask {name}"
                ));
            }
            required_parts.insert(pair);
        }
        let Some(word) = last.get(row) else {
            bad.push(format!(
                "row {row}: who has the last word? Name `<file>.<function>` of {name} in LAST (one_engine.rs)"
            ));
            continue;
        };
        let there = match word.split_once('.') {
            _ if *word == "folder" => name.ends_with('/'),
            Some((file, function)) => files
                .iter()
                .any(|(f, text)| f == file && of(name, f) && defines(text, function)),
            None => false,
        };
        if !there {
            bad.push(format!(
                "row {row}: its last word {word} isn't a function of the engine {name}"
            ));
        }
    }
    for (file, part) in parts.difference(&required_parts) {
        bad.push(format!(
            "{LIST}: {file} doesn't require the part {part} any more: take it out"
        ));
    }
    for row in listed.difference(&standing) {
        bad.push(format!(
            "{LIST}: {row} is no row with several engines (or none): take it out"
        ));
    }
    for row in last.keys() {
        let one = |r: &&(&str, &str, bool)| r.0 == *row && matches!(engine(r.1), Engine::One(_));
        if !rows.iter().any(|r| one(&r)) {
            bad.push(format!(
                "LAST (one_engine.rs): {row} is no row with one engine"
            ));
        }
    }
    bad
}

pub fn check() -> R<()> {
    println!("==> one engine a row");
    let repo = root();
    let files = crate::size::scripts(&repo)?;
    let list = crate::disk::text(&repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let bad = problems(&rows(), LAST, &files, &list);
    if !bad.is_empty() {
        return Err(format!(
            "one engine a row: {} problem(s)\n  {}\n  (Not seen: two engines that each go through their own row and still contradict each other.)",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    one engine a row: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_its_parts_or_a_folder_is_one_engine() {
        for owners in ["a/x", "a/x*", "a/x a/x_part", "a/x_*", "a/*"] {
            assert!(matches!(engine(owners), Engine::One(_)), "{owners}");
        }
        for owners in ["a/x a/y", "a/x* b/x", "a/x a/xy", "a/* b/*"] {
            assert_eq!(engine(owners), Engine::Several, "{owners}");
        }
        assert_eq!(engine(""), Engine::Nobody);
    }

    fn told(owners: &str, last: &str, list: &str, other: &str) -> Vec<String> {
        let files = [
            (
                "a/x".to_string(),
                "local M = {}\nfunction M.say() end\n".to_string(),
            ),
            ("a/x_part".to_string(), String::new()),
            ("b/y".to_string(), other.to_string()),
        ];
        let last: &[(&str, &str)] = if last.is_empty() { &[] } else { &[("r", last)] };
        problems(&[("r", owners, false)], last, &files, list)
    }

    #[test]
    fn several_a_missing_word_and_a_call_of_a_part_are_refused() {
        let ok = told("a/x", "a/x.say", "", "local x = require(\"scripts.a.x\")");
        assert_eq!(ok, Vec::<String>::new());
        assert!(told("a/x b/y", "", "", "")[0].contains("several"));
        assert!(told("a/x b/y", "", "r L1: the debt\n", "").is_empty());
        assert!(told("a/x b/y", "", "r L1: ?\n", "")[0].contains("not `<row>"));
        assert!(told("a/x", "a/x.say", "r L1: gone\n", "")[0].contains("take it out"));
        assert!(told("", "a/x.say", "", "")[0].contains("no row with one engine"));
        assert!(told("a/x", "", "", "")[0].contains("last word"));
        for word in ["a/x.shout", "b/y.say", "folder"] {
            assert!(
                told("a/x", word, "", "")[0].contains("isn't a function"),
                "{word}"
            );
        }
        let part = told(
            "a/x",
            "a/x.say",
            "",
            "local p = require(\"scripts.a.x_part\")",
        );
        assert!(
            part.len() == 1 && part[0].contains("a part of the engine a/x"),
            "{part:?}"
        );
        let uses = "local p = require(\"scripts.a.x_part\")";
        assert!(told("a/x", "a/x.say", "part b/y a/x_part none: y\n", uses).is_empty());
        assert!(
            told("a/x", "a/x.say", "part b/y a/x_part none: y\n", "")[0].contains("take it out")
        );
    }
}
