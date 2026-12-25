//! Searches of the world are made by their engines (a part of `check`). `ENGINES` names them, each with the question it answers;
//! anywhere else in mod/scripts every search is counted in `searches.txt`, a `<times> <G or N> <file>: <why>` a file, which may
//! only shrink: a new file or a higher number is a line written or changed on purpose. G: the geometry of its own layout or
//! parts, or a question of its own. N: not through an engine yet. `cargo xtask searches --write` lowers the numbers to what is
//! there, and takes out the lines left with none; it never raises one or adds a file.
use crate::{R, server::root};
use std::collections::BTreeMap;

const LIST: &str = "rust/crates/xtask/searches.txt";

/// The files that may search as they like: (under mod/scripts, what it answers for everyone else).
const ENGINES: &[(&str, &str)] = &[
    ("core/enemies", "who is an enemy, and where"),
    (
        "combat/danger",
        "which nests, units and worms threaten a spot or a way",
    ),
    (
        "combat/arms",
        "what of ours a blast would reach, which turrets can fire",
    ),
    ("combat/vehicle", "which vehicle of ours is meant or free"),
    (
        "knowledge/sources",
        "what can be had here, by hand or from the ground",
    ),
    (
        "knowledge/poles",
        "which pole supplies what, which networks are powered",
    ),
    (
        "knowledge/power",
        "how much power is made near, the water for it, the plant and its coal",
    ),
    (
        "production/base_supply",
        "what the base's own production feeds and holds",
    ),
    (
        "production/base_supply_pads",
        "the landing pads and stores of the force, and their arms",
    ),
    (
        "production/base_supply_scan",
        "what is built in a chunk, for base supply",
    ),
    ("production/index", "who holds which item on a surface"),
    (
        "production/bus_find",
        "where the force's belts could be a bus",
    ),
    (
        "production/bus_read",
        "what belts, arms and room lie along a bus",
    ),
    (
        "production/site",
        "which spots are heated or frozen, what a tower's cells hold",
    ),
    (
        "production/pipe_net",
        "which pipe networks carry a fluid, what a pipe would join",
    ),
    (
        "job/jobs_chests",
        "which chest is marked or named, what may be taken",
    ),
    (
        "job/jobs_own_stock",
        "which of my machines and chests hold an item",
    ),
    (
        "job/jobs_find",
        "the nearest thing to mine, the entity at a spot",
    ),
    (
        "core/util",
        "what stands at a spot, whether something can be built there",
    ),
    (
        "core/containers",
        "what the starter chests near a spot hold, the hold on a silo",
    ),
    (
        "core/feeders",
        "which arms and loaders take from or feed a building or tiles",
    ),
    (
        "core/labs",
        "which labs stand, what is in them, which take these packs",
    ),
    (
        "core/standing",
        "every chest, drill and lab of a force on a surface, kept",
    ),
    (
        "core/drills",
        "which drill feeds what, and the ore under a drill",
    ),
    ("core/geometry", "what is in a footprint's way"),
    ("core/rings", "the nearest tile of a resource"),
    ("core/group", "a connected group, the nearest of a query"),
    (
        "core/proto",
        "what a drill drops into, the entity after a swap",
    ),
];

/// The searches of each file under mod/scripts that has any: the line of each. `files`: (path, its lines without comments).
fn found(files: &[(String, Vec<String>)]) -> BTreeMap<String, Vec<usize>> {
    let search = crate::js_regex!(
        r"[.:](find_entities(_filtered)?|count_entities_filtered|find_tiles_filtered|count_tiles_filtered|find_decoratives_filtered|find_entity|find_nearest_enemy\w*|find_units|find_enemy_units|find_logistic_networks?_\w+|find_closest_logistic_network\w*|find_non_colliding_position\w*|get_connected_tiles|get_resource_counts|get_closest)\b"
    );
    let strings = crate::js_regex!(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"#);
    let mut out: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (path, lines) in files {
        let Some(file) = path
            .strip_prefix("mod/scripts/")
            .and_then(|p| p.strip_suffix(".lua"))
        else {
            continue;
        };
        for (i, line) in lines.iter().enumerate() {
            for _ in search.find_iter(&strings.replace_all(line, "\"\"")) {
                out.entry(file.to_string()).or_default().push(i + 1);
            }
        }
    }
    out
}

/// A line of the list: (times, file).
fn entry(line: &str) -> Option<(usize, &str)> {
    let c = crate::js_regex!(r"^(\d+) [GN] ([\w/]+): \S").captures(line)?;
    Some((c.get(1)?.as_str().parse().ok()?, c.get(2)?.as_str()))
}

fn comment(line: &str) -> bool {
    line.trim().is_empty() || line.starts_with('#')
}

/// What is wrong in `files` (as `found` takes them) against the text of the list.
pub(super) fn problems(files: &[(String, Vec<String>)], list: &str) -> Vec<String> {
    let engine = |file: &str| ENGINES.iter().any(|(e, _)| *e == file);
    let mut bad = vec![];
    let mut listed: BTreeMap<&str, usize> = BTreeMap::new();
    for line in list.lines().filter(|l| !comment(l)) {
        match entry(line) {
            None => bad.push(format!(
                "{LIST}: not `<times> <G or N> <file>: <why>`: {line}"
            )),
            Some((_, file)) if engine(file) => bad.push(format!(
                "{LIST}: {file} is an engine and needs no line: take it out"
            )),
            Some((n, file)) => {
                if listed.insert(file, n).is_some() {
                    bad.push(format!("{LIST}: {file} has two lines"));
                }
            }
        }
    }
    for (file, _) in ENGINES {
        let path = format!("mod/scripts/{file}.lua");
        if !files.iter().any(|(p, _)| *p == path) {
            bad.push(format!(
                "check/searches.rs: ENGINES names {file}, and there is no {path}"
            ));
        }
    }
    let found = found(files);
    let mut more = false;
    for (file, lines) in found.iter().filter(|(f, _)| !engine(f)) {
        let (n, was) = (lines.len(), listed.get(file.as_str()).copied());
        if n > was.unwrap_or(0) {
            more = true;
            bad.push(format!(
                "mod/scripts/{file}.lua, lines {lines:?}: {n} searches of the world, {} listed: ask an engine; for the geometry of its own layout or parts, or a question no engine answers, write `{n} <G or N> {file}: <why>` in {LIST}",
                was.map_or("none".to_string(), |w| w.to_string())
            ));
        }
    }
    for (file, was) in listed {
        let n = found.get(file).map_or(0, Vec::len);
        if n < was {
            bad.push(format!(
                "{LIST}: {file}: now {n}, not {was}: cargo xtask searches --write"
            ));
        }
    }
    if more {
        let engines: Vec<String> = ENGINES
            .iter()
            .map(|(file, answers)| format!("    {file}: {answers}"))
            .collect();
        bad.push(format!("the engines to ask:\n{}", engines.join("\n")));
    }
    bad
}

/// The list with every number lowered to what is there, and the lines left with none taken out.
fn lowered(files: &[(String, Vec<String>)], list: &str) -> String {
    let found = found(files);
    let mut out = String::new();
    for line in list.lines() {
        let kept = match entry(line).filter(|_| !comment(line)) {
            None => line.to_string(),
            Some((was, file)) => match found.get(file).map_or(0, Vec::len) {
                0 => continue,
                n if n < was => line.replacen(&was.to_string(), &n.to_string(), 1),
                _ => line.to_string(),
            },
        };
        out.push_str(&kept);
        out.push('\n');
    }
    out
}

/// `cargo xtask searches --write`: lowers the list, then says what else is wrong (that is for a hand to mend).
pub fn write() -> R<()> {
    let repo = root();
    let mut paths = vec![];
    super::files_under(&repo.join("mod/scripts"), "lua", &mut paths);
    paths.sort();
    let mut files = vec![];
    for f in paths {
        let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
        let text = crate::disk::text(&f).map_err(|e| format!("{shown}: {e}"))?;
        files.push((shown, crate::text_views::lua_lines(&text)));
    }
    let path = repo.join(LIST);
    let list = std::fs::read_to_string(&path).map_err(|e| format!("{LIST}: {e}"))?;
    let new = lowered(&files, &list);
    std::fs::write(&path, &new).map_err(|e| format!("{LIST}: {e}"))?;
    let changed = if new == list {
        "nothing to lower"
    } else {
        "lowered"
    };
    println!("{LIST}: {changed}");
    let bad = problems(&files, &new);
    if !bad.is_empty() {
        return Err(format!(
            "{} problem(s) that lowering doesn't mend\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    Ok(())
}

/// The list's text, for the rules of `check`.
pub(super) fn list() -> R<String> {
    crate::disk::text(&root().join(LIST)).map_err(|e| format!("{LIST}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The engines as empty files, and `text` as mod/scripts/job/x.lua.
    fn files(text: &str) -> Vec<(String, Vec<String>)> {
        ENGINES
            .iter()
            .map(|(e, _)| (*e, ""))
            .chain([("job/x", text)])
            .map(|(f, t)| {
                (
                    format!("mod/scripts/{f}.lua"),
                    crate::text_views::lua_lines(t),
                )
            })
            .collect()
    }

    const TWO: &str = "local a = s.find_entities_filtered{name = n}\n-- s.find_units(a)\nlocal t = 'x.find_entity'\nlocal f = tiles and s.find_tiles_filtered or nil\n";

    #[test]
    fn a_new_search_is_told_with_the_engines_and_the_list_only_shrinks() {
        let bad = problems(&files(TWO), "");
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(bad[0].contains("job/x.lua, lines [1, 4]: 2 searches"));
        assert!(bad[1].contains("core/enemies: who is an enemy"));
        assert!(problems(&files(TWO), "# why\n2 G job/x: its own parts\n").is_empty());
        let more = problems(&files(TWO), "1 G job/x: its own parts\n");
        assert!(more[0].contains("2 searches of the world, 1 listed"));
        for (list, n) in [("3 N job/x: y\n", 2), ("1 N job/y: y\n2 G job/x: z\n", 0)] {
            let fewer = problems(&files(TWO), list);
            assert_eq!(fewer.len(), 1, "{fewer:?}");
            assert!(fewer[0].contains(&format!("now {n}")) && fewer[0].contains("--write"));
        }
        assert!(problems(&files(""), "").is_empty());
        for wrong in ["2 D job/x: why", "2 G job/x:", "2 job/x: why"] {
            assert!(
                problems(&files(TWO), wrong)[0].contains("not `<times>"),
                "{wrong}"
            );
        }
        let engine = problems(&files(""), "1 G core/util: why\n");
        assert!(engine[0].contains("is an engine"));
    }

    #[test]
    fn writing_lowers_and_never_raises_or_adds() {
        let list = "# head\n5 G job/x: why 5\n1 N job/gone: y\n";
        assert_eq!(lowered(&files(TWO), list), "# head\n2 G job/x: why 5\n");
        assert_eq!(
            lowered(&files(TWO), "1 G job/x: y\n"),
            "1 G job/x: y\n",
            "not raised"
        );
        assert_eq!(lowered(&files(TWO), ""), "", "not added");
    }
}
