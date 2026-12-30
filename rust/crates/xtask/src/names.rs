//! Prototype names written into the mod (a part of `check`). The game raises on a name it hasn't got, and a mod pack may lack any of
//! the base game's, so a name given as a text where the game is asked about it stops somebody's game. Those that stand, guarded or
//! behind the opening's gate (`autopilot_steps.lacking_prototype`), are in `names.txt`, which may only shrink.
use crate::{R, server::root};
use std::collections::BTreeMap;

const LIST: &str = "rust/crates/xtask/names.txt";
/// What is there wherever this mod runs: the engine's ghosts, and `character`, which the engineer's body is.
const ALWAYS: [&str; 3] = ["entity-ghost", "tile-ghost", "character"];

/// The names a line hands to the game as they are.
fn named(line: &str) -> Vec<String> {
    let line = crate::kept::code(line);
    let asked = [
        crate::js_regex!(r#"\bget_(?:item|fluid)_count\s*[({]\s*(?:name\s*=\s*)?"([\w-]+)""#),
        crate::js_regex!(r#"\bprototypes\.\w+(?:\["([\w-]+)"\]|\.(\w+))\s*[.\[]"#),
        crate::js_regex!(
            r#"\b(?:insert|remove_item|create_entity|can_place_entity)\s*\{\s*name\s*=\s*"([\w-]+)""#
        ),
        crate::js_regex!(r#"\b(?:find_entity|find_non_colliding_position)\s*\(\s*"([\w-]+)""#),
    ];
    let mut names: Vec<String> = asked
        .iter()
        .flat_map(|re| re.captures_iter(line))
        .filter_map(|c| {
            c.iter()
                .skip(1)
                .flatten()
                .next()
                .map(|m| m.as_str().to_string())
        })
        .collect();
    // (A search by name, one or a list of them.)
    let search = crate::js_regex!(
        r#"_entities_filtered\s*\{.*?\b(?:ghost_)?name\s*=\s*("[\w-]+"|\{[^}]*\})"#
    );
    for found in search.captures_iter(line) {
        let text = crate::js_regex!(r#""([\w-]+)""#).captures_iter(&found[1]);
        names.extend(text.map(|c| c[1].to_string()));
    }
    names.retain(|n| !ALWAYS.contains(&n.as_str()));
    names
}

/// `<times> <name> <file>` per line; `#` starts a comment.
fn listed(text: &str) -> R<BTreeMap<(String, String), usize>> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(|l| match l.split_whitespace().collect::<Vec<_>>()[..] {
            [n, name, file] => n
                .parse()
                .map(|n| ((name.to_string(), file.to_string()), n))
                .map_err(|_| format!("{LIST}: not a number: {l}")),
            _ => Err(format!("{LIST}: not `<times> <name> <file>`: {l}")),
        })
        .collect()
}

/// What is wrong in `files` ((path under mod/scripts without `.lua`, text)) against the list.
fn problems(files: &[(String, String)], list: &BTreeMap<(String, String), usize>) -> Vec<String> {
    let mut found: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    // (A compat pack is for one mod: it is loaded with it alone, and names its things.)
    for (file, text) in files.iter().filter(|(f, _)| !f.starts_with("compat/")) {
        for (i, line) in text.lines().enumerate() {
            for name in named(line) {
                found.entry((name, file.clone())).or_default().push(i + 1);
            }
        }
    }
    let mut bad = vec![];
    for ((name, file), lines) in &found {
        match list.get(&(name.clone(), file.clone())) {
            Some(&was) if was == lines.len() => {}
            Some(&was) if was > lines.len() => bad.push(format!(
                "{LIST}: {name} in {file}: now {}, lower its number",
                lines.len()
            )),
            _ => bad.push(format!(
                "mod/scripts/{file}.lua, lines {lines:?}: \"{name}\" as a text: a pack may not have it (util.held for a count, or ask by prototype)"
            )),
        }
    }
    for (name, file) in list.keys() {
        if !found.contains_key(&(name.clone(), file.clone())) {
            bad.push(format!(
                "{LIST}: {name} in {file}: not any more, take it out"
            ));
        }
    }
    bad
}

pub fn check() -> R<()> {
    println!("==> prototype names written into the mod");
    let repo = root();
    let files = crate::size::scripts(&repo)?;
    let text = crate::disk::text(&repo.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let mut bad = problems(&files, &listed(&text)?);
    bad.extend(crate::kept::reasonless(LIST, &text));
    if !bad.is_empty() {
        return Err(format!(
            "prototype names: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    prototype names written into the mod: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_line_names() {
        for (line, want) in [
            (r#"e.get_item_count("raw-fish")"#, vec!["raw-fish"]),
            (r#"util.held(e, "coal")"#, vec![]),
            (
                r#"prototypes.entity["underground-belt"].max_underground_distance"#,
                vec!["underground-belt"],
            ),
            (r#"prototypes.item.coal.stack_size"#, vec!["coal"]),
            (
                r#"if prototypes.item.coal and prototypes.item["coal"] then"#,
                vec![],
            ),
            (
                r#"s.find_entities_filtered{position = p, name = {"a", "b"}}"#,
                vec!["a", "b"],
            ),
            (r#"s.count_entities_filtered{ghost_name = name}"#, vec![]),
            (r#"s.find_entities_filtered{name = "entity-ghost"}"#, vec![]),
            (r#"-- e.get_item_count("x")"#, vec![]),
        ] {
            assert_eq!(named(line), want, "{line}");
        }
    }

    #[test]
    fn the_list_only_shrinks() {
        let files = [(
            "crew/a".to_string(),
            "e.get_item_count(\"wood\")\n".to_string(),
        )];
        let found = |list| problems(&files, &listed(list).unwrap());
        assert!(found("")[0].contains("as a text"));
        assert_eq!(found("1 wood crew/a\n"), Vec::<String>::new());
        assert!(found("2 wood crew/a\n")[0].contains("lower"));
        assert!(found("1 wood crew/a\n1 coal crew/a\n")[0].contains("take it out"));
    }
}
