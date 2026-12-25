//! The mod layout rules about electric poles: what only `knowledge/poles.lua` works out.

/// Whether a Lua line works out for itself whether a pole supplies something (`knowledge/poles.lua` supplies / supplier).
pub(super) fn supply_outside_owner(shown: &str, code: &str, radii: &[String]) -> bool {
    // (The last two are other lanes' files: listed in docs/plans/one-owner.md until they call the owner.)
    if [
        "mod/scripts/knowledge/poles.lua",
        "mod/scripts/combat/arms.lua",
        "mod/scripts/production/block_poles.lua",
    ]
    .contains(&shown)
    {
        return false;
    }
    // (The radius read on one line and measured against on another.)
    radii.iter().any(|name| {
        regex::Regex::new(&format!(r"math\.abs\(.*<=?\(*{name}\b"))
            .is_ok_and(|re| re.is_match(code))
    }) || crate::js_regex!(r"(get_supply_area_distance|supply_of)\([^)]*\)\s*\+|overlaps\(.*box_(at|around)\([^()]*,\s*(reach|supply)\)|math\.abs\(.*<=?\s*\(?[\w.]*supply")
        .is_match(code)
}

/// Whether a Lua line reads how far a pole's wire or supply reaches from a prototype (`knowledge/poles.lua` supply_of / wire_of).
pub(super) fn pole_reach_outside_owner(shown: &str, code: &str) -> bool {
    shown != "mod/scripts/knowledge/poles.lua"
        && crate::js_regex!(r"get_supply_area_distance|get_max_wire_distance|max_wire_distance")
            .is_match(code)
}

/// The names a file gives a pole's supply radius.
pub(super) fn supply_names(lines: &[String]) -> Vec<String> {
    let read = crate::js_regex!(r"^(?:local )?([\w,]+)=(.*)(?:get_supply_area_distance|supply_of)");
    lines
        .iter()
        .filter_map(|l| read.captures(l))
        .filter_map(|c| {
            let mut names = c[1].split(',');
            // (`local ok, radius = pcall(…)`: the answer comes last.)
            if c[2].contains("pcall(") {
                names.next_back()
            } else {
                names.next()
            }
            .map(str::to_string)
        })
        .collect()
}

/// Whether a Lua line writes its own list of what makes electricity (`knowledge/poles.lua` SOURCES).
pub(super) fn sources_outside_owner(shown: &str, line: &str) -> bool {
    // (block_build is another lane's file: listed in docs/plans/one-owner.md.)
    if [
        "mod/scripts/knowledge/poles.lua",
        "mod/scripts/production/block_build.lua",
    ]
    .contains(&shown)
    {
        return false;
    }
    let power = r#""(generator|solar-panel|burner-generator|electric-energy-interface)""#;
    static PAIR: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pair = PAIR
        .get_or_init(|| regex::Regex::new(&format!("{power},{power}")).expect("a fixed pattern"));
    // (And the same names as a set, `{generator = true, …}`; a table that gives each something of its own asks another question.
    // What stays open: one a line, or a set filled field by field.)
    static KEY: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let key = KEY.get_or_init(|| {
        regex::Regex::new(&format!(r"[{{,](?:\[{power}\]|(generator))=true\b"))
            .expect("a fixed pattern")
    });
    let mut keys: Vec<&str> = key
        .captures_iter(line)
        .filter_map(|c| c.get(1).or(c.get(2)).map(|m| m.as_str()))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    pair.captures_iter(line).any(|c| c[1] != c[2]) || keys.len() > 1
}
