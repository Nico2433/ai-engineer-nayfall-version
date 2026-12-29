//! What `xtask list` shows under a suite: the names its selectors take, read from the suite's own tables. A test below fails a
//! suite that takes names through `select` or `filter` and isn't here.
use crate::planets::NAMES as PLANETS;

/// (the variable, the names it takes)
pub type Selectors = Vec<(&'static str, Vec<String>)>;

fn named<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for name in names {
        if !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// Every variable the harness reads by a literal name, by the file under `src` that reads it: read off the source itself, so
/// that a new one is listed without being written here. (What is set on a command for a child isn't read, and isn't one.)
pub fn variables(src: &std::path::Path) -> Vec<(String, Vec<String>)> {
    let read = regex::Regex::new(
        r#"(?:^|[^.\w])(?:selector|env_num|env_set|env_text|env|number|value|var|var_os)\(\s*"([A-Z][A-Z0-9_]{2,})""#,
    )
    .unwrap();
    let mut folders = vec![src.to_path_buf()];
    let mut out = vec![];
    while let Some(path) = folders.pop() {
        if path.is_dir() {
            let entries = std::fs::read_dir(&path).into_iter().flatten();
            folders.extend(entries.filter_map(|e| Some(e.ok()?.path())));
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let names = named(
            read.captures_iter(&text)
                .map(|c| c.get(1).unwrap().as_str()),
        );
        if !names.is_empty() {
            let file = path.strip_prefix(src).unwrap_or(&path);
            out.push((file.display().to_string(), names));
        }
    }
    out.sort();
    out
}

/// The selectors of `suite`: none for one that runs whole.
pub fn selectors(suite: &str) -> Selectors {
    use super::*;
    let grounds = || ("PLANET", named(["nauvis", "fulgora"]));
    match suite {
        "audit" => vec![("ONLY", named(audit::names::CASES.iter().copied()))],
        "game" => vec![("CASE", named(game::CASES.iter().copied()))],
        "goals" => vec![("ONLY", named(goals::NAMES))],
        "defense" => vec![
            ("CASE", named(defense::CASES.iter().copied())),
            (
                "VA",
                named(defense::VA.into_iter().chain(defense::vehammo::names())),
            ),
            (
                "SCENE",
                named(defense::artygun::scenes().iter().map(|c| c.name)),
            ),
        ],
        "outposts" => vec![("CASE", named(outposts::CASES.map(|c| c.0))), grounds()],
        "fluid-lines" => vec![("CASE", named(fluid_lines::CASES.map(|c| c.0))), grounds()],
        "tasks" => vec![("CASE", named(tasks::ONLY))],
        "migration" => vec![
            ("CASE", named(["gone"])),
            ("GONE", named(migration::gone::CASES.map(|c| c.0))),
        ],
        "roster" => vec![("CASE", named(roster::SCENES))],
        "join" => vec![("POINTS", named(join::POINTS))],
        "two-planets" => vec![("ONLY", named(two_planets::CASES))],
        "spider-clear" => vec![("CASE", named(spider_clear::SCENES))],
        "vehicle-seat" => vec![("SEAT", named(vehicle_seat::NAMES))],
        "wear-ends" => vec![("CASE", named(wear_ends::CASES.iter().copied()))],
        "building" => vec![("ONLY", named(building::CASES.map(|c| c.0)))],
        "ghost-order" => vec![("GHOST_ORDER_CASE", named(ghost_order::NAMES))],
        "block-bus" => vec![("BLOCK_BUS_CASE", named(block_bus::names()))],
        "cold" => vec![("PLANET", named(cold::ALL))],
        "planets" => vec![("PLANET", named(PLANETS.iter().copied()))],
        "planet-goals" => {
            let (items, rates) = planet_goals::selectable();
            vec![
                ("PLANET", named(PLANETS.iter().copied())),
                ("ITEM", named(items)),
                ("RATE", named(rates.iter().map(String::as_str))),
            ]
        }
        "smelter" => vec![("SMELTER_FRAMES", named(["all"]))],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::selectors;

    #[test]
    fn every_name_a_suite_takes_is_listed() {
        let asked =
            regex::Regex::new(r#"\b(?:select|filter|filter_part)\(\s*"([A-Z_]+)""#).unwrap();
        let suites = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/suites");
        let mut seen = 0;
        for suite in crate::suites::NAMES {
            let folder = suites.join(suite.replace('-', "_"));
            let mut paths = vec![folder.with_extension("rs"), folder];
            while let Some(path) = paths.pop() {
                if path.is_dir() {
                    let entries = std::fs::read_dir(&path).unwrap();
                    paths.extend(entries.map(|e| e.unwrap().path()));
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                for found in asked.captures_iter(&text) {
                    seen += 1;
                    let listed = selectors(suite).iter().any(|s| s.0 == &found[1]);
                    assert!(listed, "{suite}: {} isn't listed", &found[1]);
                }
            }
            for (var, names) in selectors(suite) {
                assert!(!names.is_empty(), "{suite}: {var} has no name");
            }
        }
        assert!(seen > 15, "only {seen} selectors found: the pattern is off");
    }

    #[test]
    fn plain_variables_are_read_off_the_source() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let found = super::variables(&src);
        let of = |file: &str| found.iter().find(|f| f.0 == file).map(|f| &f.1[..]);
        let has = |file, name: &str| of(file).is_some_and(|n| n.iter().any(|x| x == name));
        for (file, name) in [
            ("suites/long_run.rs", "RESPECT_POLLUTION"),
            ("suites/long_run.rs", "RUN_OUT"),
            ("suites/util.rs", "TEST_SPACE_AGE"),
            ("suites/defense/artyhold.rs", "GUNS"),
            ("suites/block_owner.rs", "OWNER_SAVE"),
        ] {
            assert!(has(file, name), "{file}: {name}");
        }
        assert!(!has("smoke.rs", "AI_ENGINEER_HOME"));
    }
}
