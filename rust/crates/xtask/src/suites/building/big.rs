//! Boxes no base game thing has, from a fixture mod: bigger than the ground `stand` reads, and one far off its own middle.
use super::{lua, order_over};
use crate::R;
use crate::server::Server;
use serde_json::json as js;

/// Chests of 16 and 22 tiles a side, and one that reaches three tiles up from its middle and none down.
pub(super) fn boxes() -> (String, Vec<(String, String)>) {
    let info = js!({"name": "aie-test-big", "version": "1.0.0", "title": "aie-test-big", "author": "test",
        "factorio_version": "2.1", "dependencies": ["base"]});
    let data = "local function add(name, l, t, r, b) local c = table.deepcopy(data.raw.container['wooden-chest']) \
        c.name, c.minable = name, {mining_time = 0.1, result = name} \
        c.collision_box, c.selection_box = {{l, t}, {r, b}}, {{l, t}, {r, b}} c.fast_replaceable_group, c.next_upgrade = nil, nil \
        local i = table.deepcopy(data.raw.item['wooden-chest']) i.name, i.place_result = name, name data:extend{c, i} end \
        add('aie-odd', -0.4, -3.4, 0.4, 0.4) add('aie-16', -7.9, -7.9, 7.9, 7.9) add('aie-22', -10.9, -10.9, 10.9, 10.9)";
    let files = [
        ("info.json", info.to_string()),
        ("data.lua", data.to_string()),
    ];
    (
        "aie-test-big".to_string(),
        files.map(|(f, t)| (f.to_string(), t)).into(),
    )
}

/// One of `item` put at `x`, `y`, by `place` and then as a ghost, after `setup`: "built" when both go up.
async fn both(server: &Server, item: &str, x: f64, y: f64, setup: &str) -> R<String> {
    let mut up = vec![];
    for ghost in [false, true] {
        let mark = if ghost {
            format!(
                "assert(s.create_entity{{name = 'entity-ghost', inner_name = '{item}', position = {{{x}, {y}}}, force = f}}, 'no ghost')"
            )
        } else {
            String::new()
        };
        lua(
            server,
            &format!(
                "clean_scene() e.insert{{name = '{item}', count = 1}} {setup} {mark} storage.events = {{}} game.speed = 6 rcon.print(1)"
            ),
        )
        .await?;
        let (tool, args) = if ghost {
            (
                "build_ghosts",
                js!({"x": x, "y": y, "radius": 30, "by_hand": true}),
            )
        } else {
            ("place", js!({"item": item, "x": x, "y": y}))
        };
        let sent = server.game("test-app").tool(tool, args).await?;
        let ended = if sent.ok {
            order_over(server).await?
        } else {
            sent.error.clone()
        };
        let n = lua(
            server,
            &format!("game.speed = 1 rcon.print(s.count_entities_filtered{{name = '{item}'}})"),
        )
        .await?;
        println!("  {item}, {tool}: {n} up; {ended}");
        up.push(n == "1");
    }
    Ok(match (up[0], up[1]) {
        (true, true) => "built".to_string(),
        (false, false) => "neither".to_string(),
        (place, _) => format!("only {}", if place { "place" } else { "the ghost" }),
    })
}

/// From the middle of a 16 box, a wall across each of the four straight ways out.
pub(super) async fn big_ways(server: &Server) -> R<String> {
    let walls = "for k = -2, 2 do for _, p in ipairs({{-9, k}, {8, k}, {k, -9}, {k, 8}}) do \
        assert(s.create_entity{name = 'stone-wall', position = {p[1] + 0.5, p[2] + 0.5}, force = f}) end end";
    both(server, "aie-16", 0.0, 0.0, walls).await
}

/// From the middle of a 22 box, nothing round it.
pub(super) async fn big_reach(server: &Server) -> R<String> {
    both(server, "aie-22", 0.0, 0.0, "").await
}

/// A tree at the long end of a box that isn't centred on its place.
pub(super) async fn odd_tree(server: &Server) -> R<String> {
    let tree = "assert(s.create_entity{name = 'tree-01', position = {6.5, -2.5}})";
    both(server, "aie-odd", 6.5, 0.5, tree).await
}
