//! `cargo xtask game-writes <runtime-api.json>`: what of the game's runtime API changes the game, kept in `game_writes.txt`
//! (CI has no game). Run it again when the game's API changes. `changes.rs` reads the list.
use crate::{R, server::root};
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) const LIST: &str = "rust/crates/xtask/game_writes.txt";

/// Classes that change nothing of the game's world: the window and what is drawn, the tooling round the mod.
const NOT_THE_WORLD: &[&str] = &[
    "LuaBootstrap",
    "LuaCommandProcessor",
    "LuaCustomChartTag",
    "LuaDebugAdapter",
    "LuaGui",
    "LuaGuiElement",
    "LuaHelpers",
    "LuaLazyLoadedValue",
    "LuaPin",
    "LuaProfiler",
    "LuaPrototypes",
    "LuaRCON",
    "LuaRandomGenerator",
    "LuaRemote",
    "LuaRenderObject",
    "LuaRendering",
    "LuaSettings",
    "LuaSimulation",
    "LuaStyle",
];

/// A method that only reads, by its name; `get_or_create_*` makes one.
fn reads(name: &str) -> bool {
    !name.starts_with("get_or_create")
        && crate::js_regex!(
            r"^(?:get|find|count|calculate|can|is|has|have|supports|allows|to_be|check|print|play|poll)(?:_|$)|_collides|^(?:collides_with|line_equals|ghost_has_flag|inventory_supports_bar|inventory_supports_filters|request_translations?)$"
        )
        .is_match(name)
}

/// `attr <name>` and `call <name>`, a line each.
fn listed(api: &Value) -> R<String> {
    let classes = api["classes"]
        .as_array()
        .ok_or("no classes in the API file")?;
    let (mut attrs, mut calls) = (BTreeSet::new(), BTreeSet::new());
    for class in classes {
        let name = class["name"].as_str().unwrap_or_default();
        if name.ends_with("Prototype") || NOT_THE_WORLD.contains(&name) {
            continue;
        }
        let members = |kind: &str| class[kind].as_array().cloned().unwrap_or_default();
        for a in members("attributes") {
            if a.get("write_type").is_some() {
                attrs.insert(a["name"].as_str().unwrap_or_default().to_string());
            }
        }
        for m in members("methods") {
            let m = m["name"].as_str().unwrap_or_default();
            if !reads(m) {
                calls.insert(m.to_string());
            }
        }
    }
    let version = api["application_version"].as_str().unwrap_or("?");
    let mut out = format!(
        "# What of the game's runtime API ({version}) changes the game. Written by `cargo xtask game-writes`, not by hand.\n"
    );
    for a in attrs {
        out.push_str(&format!("attr {a}\n"));
    }
    for c in calls {
        out.push_str(&format!("call {c}\n"));
    }
    Ok(out)
}

pub fn write(api: &str) -> R<()> {
    let text = std::fs::read_to_string(api).map_err(|e| format!("{api}: {e}"))?;
    let api: Value = serde_json::from_str(&text).map_err(|e| format!("{api}: {e}"))?;
    std::fs::write(root().join(LIST), listed(&api)?).map_err(|e| format!("{LIST}: {e}"))?;
    println!("{LIST}: written");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writable_attributes_and_changing_methods_of_the_world_are_listed() {
        let api = serde_json::json!({"application_version": "9", "classes": [
            {"name": "LuaEntity", "attributes": [{"name": "health", "write_type": "float"}, {"name": "unit_number"}],
             "methods": [{"name": "set_bar"}, {"name": "get_item_count"}, {"name": "can_insert"}, {"name": "get_or_create_control_behavior"}]},
            {"name": "LuaGuiElement", "attributes": [{"name": "caption", "write_type": "string"}], "methods": [{"name": "add"}]},
            {"name": "LuaEntityPrototype", "attributes": [{"name": "order", "write_type": "string"}], "methods": []},
        ]});
        let got = listed(&api).unwrap();
        let lines: Vec<_> = got.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                "attr health",
                "call get_or_create_control_behavior",
                "call set_bar"
            ]
        );
    }
}
