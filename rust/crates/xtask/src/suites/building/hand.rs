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

/// Sends `item` to be placed at `at` and waits for the order: how it ended.
async fn placed(server: &Server, item: &str, x: f64, y: f64) -> R<String> {
    let sent = server
        .game("test-app")
        .tool("place", js!({"item": item, "x": x, "y": y}))
        .await?;
    if sent.ok {
        order_over(server).await
    } else {
        Ok(sent.error.clone())
    }
}

/// 30 belt ghosts in a row, the engineer standing on the row: how often it walks aside (the walks to a spot, half a tile's reach).
pub(super) async fn belt_row(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() e.teleport({15.5, 0.5}) e.insert{name = 'transport-belt', count = 40} \
         for x = 0, 29 do s.create_entity{name = 'entity-ghost', inner_name = 'transport-belt', position = {x + 0.5, 0.5}, force = f} end \
         local P = mod('kind_ghosts').kind_ghosts GHOSTS_TICK = GHOSTS_TICK or P.tick storage.aside = 0 local last \
         P.tick = function(r, job) local o = GHOSTS_TICK(r, job) local w = job.walk if w and w.radius == 0.5 and w ~= last then storage.aside = storage.aside + 1 last = w end return o end \
         storage.events = {} rcon.print(1)",
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool("build_ghosts", js!({"x": 15, "y": 0, "radius": 30}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let out = lua(
        server,
        "mod('kind_ghosts').kind_ghosts.tick = GHOSTS_TICK rcon.print(s.count_entities_filtered{name = 'transport-belt'} .. ' ' .. storage.aside)",
    )
    .await?;
    println!("  beltrow: belts up, walks aside: {out}; {ended}");
    Ok(match out.split_once(' ') {
        Some(("30", "0")) => "never".to_string(),
        Some(("30", _)) => "aside".to_string(),
        _ => format!("{out} belts and walks"),
    })
}

/// The engineer at every twentieth of a tile out from the middle of a footprint, straight and across: wherever the game refuses the
/// build for it, `stand` must give a spot from which the game takes it.
pub(super) async fn edge(server: &Server) -> R<String> {
    let out = lua(
        server,
        "clean_scene() local S, geo = mod('shut_in'), mod('geometry') local out, why = {}, {} \
         for _, name in ipairs({'inserter', 'stone-furnace', 'assembling-machine-1'}) do \
           local proto = prototypes.entity[name] \
           local c = {x = proto.tile_width % 2 == 0 and 0 or 0.5, y = proto.tile_height % 2 == 0 and 0 or 0.5} \
           local box, refused, missed = geo.footprint(proto, c, 0, 0), 0, 0 \
           local function ok() return s.can_place_entity{name = name, position = c, force = f, build_check_type = defines.build_check_type.manual} end \
           for _, across in ipairs({0, 1}) do for d = 0, 2.5, 0.05 do \
             e.teleport({c.x + d, c.y + d * across}) \
             if not ok() then refused = refused + 1 local spot = S.stand(e, box) \
               if not spot then missed = missed + 1 why[#why + 1] = name .. ' none ' .. d .. ' ' .. across else e.teleport(spot) if not ok() then missed = missed + 1 why[#why + 1] = name .. ' bad ' .. d .. ' ' .. across .. ' to ' .. spot.x .. ',' .. spot.y .. ' is ' .. e.position.x .. ',' .. e.position.y end end end \
           end end \
           out[#out + 1] = name .. ' ' .. refused .. ' ' .. missed end \
         rcon.print(table.concat(out, '; ') .. '|' .. table.concat(why, '; '))",
    )
    .await?;
    println!("  edge: name, refused at, no good spot at: {out}");
    let out = out.split('|').next().unwrap_or("").to_string();
    let good = out
        .split("; ")
        .all(|one| one.ends_with(" 0") && one.split(' ').nth(1) != Some("0"));
    Ok(if good { "spot" } else { "missed" }.to_string())
}

/// Walled in by another force, standing where the furnace goes: it is placed all the same.
pub(super) async fn boxed_in(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() local other = game.forces.walls or game.create_force('walls') \
         for dx = -4, 4 do for dy = -4, 4 do if math.max(math.abs(dx), math.abs(dy)) == 4 then \
         s.create_entity{name = 'stone-wall', position = {dx + 0.5, dy + 0.5}, force = other} end end end \
         e.teleport({0.5, 0.5}) e.insert{name = 'stone-furnace', count = 1} storage.events = {} rcon.print(1)",
    )
    .await?;
    let ended = placed(server, "stone-furnace", 0.0, 0.0).await?;
    let up = lua(
        server,
        "rcon.print(s.count_entities_filtered{name = 'stone-furnace'})",
    )
    .await?;
    println!("  boxedin: furnaces up {up}; {ended}");
    Ok(if up == "1" { "placed" } else { "not placed" }.to_string())
}

/// A tree put on the spot while it is stepping aside, after it looked for trees: it is mined, and the building goes up.
pub(super) async fn held_tree(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() e.teleport({0.5, 0.5}) e.insert{name = 'stone-furnace', count = 1} \
         local P = mod('kind_place').kind_place PLACE_TICK = PLACE_TICK or P.tick storage.treed = nil \
         P.tick = function(r, job) local o = PLACE_TICK(r, job) \
           if not storage.treed and job.down and job.down.aside then storage.treed = true s.create_entity{name = 'tree-01', position = {-0.6, -0.6}} end return o end \
         storage.events = {} rcon.print(1)",
    )
    .await?;
    let ended = placed(server, "stone-furnace", 0.0, 0.0).await?;
    let out = lua(
        server,
        "mod('kind_place').kind_place.tick = PLACE_TICK rcon.print(tostring(storage.treed) .. ' ' .. s.count_entities_filtered{name = 'stone-furnace'})",
    )
    .await?;
    println!("  heldtree: a tree put, furnaces up: {out}; {ended}");
    Ok(match out.as_str() {
        "true 1" => "placed",
        "true 0" => "fails",
        _ => "no tree put",
    }
    .to_string())
}

/// A job saved by the build before while stepping aside (what that one kept on the job): it goes on.
pub(super) async fn held_step(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() e.teleport({-12.5, 0.5}) e.insert{name = 'stone-furnace', count = 1} storage.events = {} rcon.print(1)",
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool("place", js!({"item": "stone-furnace", "x": 0, "y": 0}))
        .await?;
    if !sent.ok {
        return Err(sent.error.clone());
    }
    lua(
        server,
        "local j = rec.job j.step_aside, j.stepped, j.cleared, j.unringed, j.walk = {x = 3, y = 0}, true, true, true, nil rcon.print(1)",
    )
    .await?;
    let ended = order_over(server).await?;
    let up = lua(
        server,
        "rcon.print(s.count_entities_filtered{name = 'stone-furnace'})",
    )
    .await?;
    println!("  heldstep: furnaces up {up}; {ended}");
    Ok(if up == "1" { "placed" } else { "not placed" }.to_string())
}

/// A box of wall ghosts 13 by 13 with the engineer in the middle, every one within its reach from there.
pub(super) async fn wall_box(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() e.teleport({6.5, 0.5}) e.insert{name = 'stone-wall', count = 60} \
         local function g(x, y) s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = {x, y}, force = f} end \
         for a = -6, 6 do g(6.5 + a, -5.5) g(6.5 + a, 6.5) end \
         for a = -5, 5 do g(0.5, 0.5 + a) g(12.5, 0.5 + a) end storage.events = {} rcon.print(1)",
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool("build_ghosts", js!({"x": 6, "y": 0, "radius": 30}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let out = lua(
        server,
        "local p = e.position rcon.print(s.count_entities_filtered{name = 'stone-wall'} .. ' ' .. \
         tostring(p.x > 0 and p.x < 13 and p.y > -5 and p.y < 6))",
    )
    .await?;
    println!("  wallbox: walls, inside: {out}; {ended}");
    Ok(match out.split_once(' ') {
        Some(("48", "true")) => "shut in".to_string(),
        Some(("48", _)) => "outside".to_string(),
        _ => format!("{out} of 48 walls"),
    })
}

/// A furnace ghost on water with a landfill ghost under it that nobody lays (no robots, none in any store), ordered by name, so the
/// job has no part in the tiles; else it takes the tiles too and can't make them. `others`: ten furnace ghosts on dry ground besides. Returns the ticks the order took, the furnaces
/// up 20 seconds in (0 when it was over by then) and how it ended.
async fn unlaid(server: &Server, others: bool, named: bool) -> R<(i64, String, String)> {
    let have = if others { 11 } else { 1 };
    lua(
        server,
        &format!(
            "clean_scene() e.insert{{name = 'stone-furnace', count = {have}}} \
             local t = {{}} for x = -32, -27 do for y = 6, 11 do t[#t + 1] = {{name = 'water', position = {{x, y}}}} end end s.set_tiles(t) \
             for x = -31, -30 do for y = 8, 9 do s.create_entity{{name = 'tile-ghost', inner_name = 'landfill', position = {{x + 0.5, y + 0.5}}, force = f}} end end \
             assert(s.create_entity{{name = 'entity-ghost', inner_name = 'stone-furnace', position = {{-30, 9}}, force = f}}, 'no furnace ghost on the water') \
             f.recipes['landfill'].enabled = {named} \
             if {others} then for i = 0, 9 do s.create_entity{{name = 'entity-ghost', inner_name = 'stone-furnace', position = {{-20 + 3 * i, 9}}, force = f}} end end \
             e.teleport({{-22, 4}}) storage.events = {{}} game.speed = 8 rcon.print(1)"
        ),
    )
    .await?;
    let from = tick(server).await?;
    let args = if named {
        js!({"x": -16, "y": 9, "radius": 30, "name": "stone-furnace"})
    } else {
        js!({"x": -16, "y": 9, "radius": 30})
    };
    let sent = server.game("test-app").tool("build_ghosts", args).await?;
    if !sent.ok {
        return Ok((0, "0".to_string(), sent.error.clone()));
    }
    wait_ticks(server, 1200).await?;
    let early = lua(
        server,
        "rcon.print(rec.job and s.count_entities_filtered{name = 'stone-furnace'} or 0)",
    )
    .await?;
    let ended = order_over(server).await?;
    let took = tick(server).await? - from;
    lua(
        server,
        "game.speed = 1 game.forces.player.recipes['landfill'].enabled = true rcon.print(1)",
    )
    .await?;
    Ok((took, early, ended))
}

/// It waits two minutes for the ground under it, then says what it waited for; told of the tiles too, with none to be had, not at all.
pub(super) async fn lake_never(server: &Server) -> R<String> {
    let (given_up, _, said) = unlaid(server, false, false).await?;
    println!("  lakenever (the tiles in the order too): over after {given_up} ticks; {said}");
    let (took, _, ended) = unlaid(server, false, true).await?;
    println!("  lakenever: over after {took} ticks; {ended}");
    Ok(if given_up >= 7200 {
        format!("waited {given_up} ticks for tiles it gave up")
    } else if took >= 7200
        && ended.contains("waits for the ground under it (landfill), which nobody has laid")
    {
        "waits, then says".to_string()
    } else if took < 1200 && ended.contains("something is in the way") {
        "skipped at once".to_string()
    } else {
        format!("{took} ticks")
    })
}

/// Ten ghosts on dry ground don't wait with the one on water.
pub(super) async fn lake_others(server: &Server) -> R<String> {
    let (took, early, ended) = unlaid(server, true, true).await?;
    println!("  lakeothers: furnaces up after 20 s: {early}; over after {took} ticks; {ended}");
    Ok(
        match (
            early.as_str(),
            ended.contains("waits for the ground under it"),
        ) {
            ("10", true) => "others built".to_string(),
            _ => format!("{early} up early, over after {took} ticks"),
        },
    )
}
