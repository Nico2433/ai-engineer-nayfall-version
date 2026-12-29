//! The scenes of the hand itself: walls round the engineer, no room to step aside, landfill still to come.
use super::{lua, order_over};
use crate::R;
use crate::server::Server;
use crate::suites::audit::NET;
use crate::suites::util::{tick, wait_ticks};
use serde_json::json as js;

/// A ring of wall ghosts 5 across round the engineer.
pub(super) async fn walls_in(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() e.teleport({0.5, 0.5}) e.insert{name = 'stone-wall', count = 20} \
         for dx = -2, 2 do for dy = -2, 2 do if math.max(math.abs(dx), math.abs(dy)) == 2 then \
         s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = {0.5 + dx, 0.5 + dy}, force = f} end end end \
         storage.events = {} rcon.print(1)",
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool("build_ghosts", js!({"x": 0, "y": 0, "radius": 8}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let out = lua(
        server,
        "local p = e.position rcon.print(s.count_entities_filtered{name = 'stone-wall'} .. ' ' .. \
         tostring(math.abs(p.x - 0.5) < 2 and math.abs(p.y - 0.5) < 2) .. ' ' .. p.x .. ',' .. p.y)",
    )
    .await?;
    println!("  wallsin: walls, inside, engineer: {out}; {ended}");
    let mut words = out.split(' ');
    let (walls, inside) = (words.next().unwrap_or(""), words.next() == Some("true"));
    Ok(match (walls, inside) {
        ("16", true) => "shut in".to_string(),
        ("16", false) => "outside".to_string(),
        (n, _) => format!("{n} of 16 walls"),
    })
}

/// The engineer on the spot, furnaces on the eight spots it would step to, free ground behind them it can walk to. The control,
/// with the east one left out, must place it.
pub(super) async fn aside(server: &Server) -> R<String> {
    let control = aside_scene(server, false).await?;
    if control != "placed" {
        return Err(format!(
            "not staged: with the east spot free it is `{control}`"
        ));
    }
    aside_scene(server, true).await
}

async fn aside_scene(server: &Server, east: bool) -> R<String> {
    let v = lua(
        server,
        &format!(
            "clean_scene() for _, d in ipairs({{{{1, 0}}, {{-1, 0}}, {{0, 1}}, {{0, -1}}, {{1, 1}}, {{1, -1}}, {{-1, 1}}, {{-1, -1}}}}) do \
             if {east} or not (d[1] == 1 and d[2] == 0) then put('stone-furnace', 3 * d[1], 3 * d[2]) end end \
             e.teleport({{0, 0}}) e.insert{{name = 'stone-furnace', count = 1}} \
             local b = prototypes.entity['stone-furnace'].collision_box local reach = math.max(b.right_bottom.x - b.left_top.x, b.right_bottom.y - b.left_top.y) / 2 + 1.5 \
             local taken = {{}} for _, d in ipairs({{{{1, 0}}, {{-1, 0}}, {{0, 1}}, {{0, -1}}, {{1, 1}}, {{1, -1}}, {{-1, 1}}, {{-1, -1}}}}) do \
             taken[#taken + 1] = tostring(s.can_place_entity{{name = 'character', position = {{d[1] * reach, d[2] * reach}}}}) end \
             local way = {{}} for _, x in ipairs({{1.5, 2.5, 3.5, 4.5, 6}}) do way[#way + 1] = tostring(s.can_place_entity{{name = 'character', position = {{x, 1.5}}}}) end \
             storage.events = {{}} rcon.print('reach ' .. reach .. '; free at the eight spots: ' .. table.concat(taken, ' ') .. '; free along y 1.5, x 1.5 to 6: ' .. table.concat(way, ' '))"
        ),
    )
    .await?;
    println!("  aside (east furnace {east}): {v}");
    if east
        && (v.split(';').nth(1).is_none_or(|t| t.contains("true"))
            || v.split(';').nth(2).is_none_or(|t| t.contains("false")))
    {
        return Err(format!(
            "the eight spots aren't taken, or there is no way out: {v}"
        ));
    }
    let sent = server
        .game("test-app")
        .tool("place", js!({"item": "stone-furnace", "x": 0, "y": 0}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let up = lua(
        server,
        "rcon.print(s.count_entities_filtered{name = 'stone-furnace', position = {0, 0}, radius = 0.5})",
    )
    .await?;
    println!("  aside: furnaces at the middle {up}; {ended}");
    Ok(if up == "1" {
        "placed".to_string()
    } else if ended.contains("the engineer is standing there") {
        "standing there".to_string()
    } else {
        format!("not placed: {ended}")
    })
}

/// Robots with landfill, a landfill ghost on water with a furnace's ghost on it, the furnace in the engineer's pack only. The
/// control, with the landfill already laid, must build it.
pub(super) async fn lake(server: &Server) -> R<String> {
    let control = lake_scene(server, true).await?;
    if control != "built" {
        return Err(format!("not staged: on laid landfill it is `{control}`"));
    }
    lake_scene(server, false).await
}

async fn lake_scene(server: &Server, laid: bool) -> R<String> {
    lua(
        server,
        &format!(
            "clean_scene() {NET} store.insert{{name = 'landfill', count = 20}} e.insert{{name = 'stone-furnace', count = 1}} \
             local t = {{}} for x = -32, -27 do for y = 6, 11 do t[#t + 1] = {{name = 'water', position = {{x, y}}}} end end s.set_tiles(t) \
             local under = {{}} for x = -31, -30 do for y = 8, 9 do if {laid} then under[#under + 1] = {{name = 'landfill', position = {{x, y}}}} \
             else s.create_entity{{name = 'tile-ghost', inner_name = 'landfill', position = {{x + 0.5, y + 0.5}}, force = f}} end end end s.set_tiles(under) \
             assert(s.create_entity{{name = 'entity-ghost', inner_name = 'stone-furnace', position = {{-30, 9}}, force = f}}, 'no furnace ghost on the water') \
             e.teleport({{-22, 4}}) storage.events = {{}} rcon.print(1)"
        ),
    )
    .await?;
    let from = tick(server).await?;
    let sent = server
        .game("test-app")
        .tool("build_ghosts", js!({"x": -30, "y": 9, "radius": 6}))
        .await?;
    const LAID: &str = "rcon.print(s.count_tiles_filtered{name = 'landfill', area = {{-31, 8}, {-29, 10}}} == 4 and 'laid' or '')";
    let mut lay = None;
    while !laid && lay.is_none() && tick(server).await? < from + 7200 {
        wait_ticks(server, 10).await?;
        if lua(server, LAID).await? == "laid" {
            lay = Some(tick(server).await? - from);
        }
    }
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let up = lua(
        server,
        "rcon.print(s.count_entities_filtered{name = 'stone-furnace'})",
    )
    .await?;
    println!(
        "  lake (landfill laid before: {laid}): landfill laid {lay:?} ticks after the order, furnaces {up}; {ended}"
    );
    if !laid && lay.is_none() {
        return Err("the robots laid no landfill".to_string());
    }
    Ok(if up == "1" { "built" } else { "skipped" }.to_string())
}

/// A furnace ghost with somebody standing on its spot: it is left, and the words name who.
pub(super) async fn stand_ghost(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() e.insert{name = 'stone-furnace', count = 1} s.create_entity{name = 'character', position = {6, 1}, force = f} \
         s.create_entity{name = 'entity-ghost', inner_name = 'stone-furnace', position = {6, 1}, force = f} storage.events = {} rcon.print(1)",
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool("build_ghosts", js!({"x": 6, "y": 1, "radius": 3}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    println!("  standghost: {ended}");
    Ok(if ended.contains("in the way: character") {
        "named".to_string()
    } else if ended.contains("something is in the way") {
        "something".to_string()
    } else {
        "other".to_string()
    })
}
