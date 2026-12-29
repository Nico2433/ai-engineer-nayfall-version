//! Tasks that place on shores and among pipes, and an engineer shut in.
use super::*;

/// A ring of its own furnaces and drills round the engineer: told to walk out it takes one down, leaves, and puts it back
/// with what it held. Ringed by water it says water; ringed by another force's walls it names them and takes nothing down.
/// A goal's oil row as it stood when this stopped it (tiles from (33,-4): p pipe, ~ water, the refinery beside): the
/// engineer at the shore, inside a water tile's box as the game allows, with open ground south-east. Not shut in.
pub(super) const SHORE: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.clear_items_inside() e.insert{name = 'pipe', count = 1} \
    local rows = {'.........~~~~~~~~~~', '.........~~~~~~~~~~', '...ppppp.~~~~~~~~~~', '.p.......~~~~~~~~~~', '.pp...ppp~~~~~~~~~~', 'p.......p~~~~~~~~~~', '.ppppppp.~~~~~~~~~~', 'pp.....pp~~~~~~~~~~', 'p.p...p.p~~~~~~~~~~', 'p.p...p.p~~~~~~~~~~', 'p.p...p.p..........', 'p.p.p.p.p.p.p.p....', 'p.....p.p.p.p.p....', 'p.....p.p.p.p.p....', '......p.p.p.p.p....', 'pp....p.p.p.p.p....', 'pp....p.p.p.p.p....', '.p.p.pppp.p.p.p....', '.p.......pp.p......'} \
    local water = {} for r, row in ipairs(rows) do for c = 1, #row do local ch, x, y = row:sub(c, c), 32 + c, r - 5 \
      if ch == '~' then water[#water + 1] = {name = 'water', position = {x, y}} \
      elseif ch == 'p' then s.create_entity{name = 'pipe', position = {x + 0.5, y + 0.5}, force = e.force} end end end \
    s.create_entity{name = 'oil-refinery', position = {37.5, 10.5}, force = e.force} s.set_tiles(water) \
    e.teleport({42.00390625, 5.578125}) rcon.print(1)";

pub(super) async fn placed(
    server: &Server,
    feed: &mut Feed,
    tool: &str,
    args: Value,
) -> R<(bool, String)> {
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed.game.tool(tool, args).await?;
    check!("tasks/pipes-starts", r.ok, "{}", r.error);
    feed.until(server, "the placing to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let ok = feed.count("job_done") > done;
    let kind = if ok { "job_done" } else { "job_failed" };
    let said = feed.of(kind).last().map(|e| e.to_string());
    Ok((ok, said.unwrap_or_default()))
}

pub(super) async fn shore(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    check_eq!(
        "tasks/shore-setup",
        server.mod_lua(SHORE).await?.trim(),
        "1",
        "set up"
    );
    // (Open ground past the fine flood is looked at a share a call: asked until there is an answer.)
    let verdict = "local _, rec = next(storage.engineers) local a = 'looking' \
        for _ = 1, 400 do if a == 'looking' then a = mod('shut_in').start(rec) end end rcon.print(tostring(a))";
    check_eq!(
        "tasks/shore",
        server.mod_lua(verdict).await?.trim(),
        "nil",
        "not shut in"
    );

    // Really walled in, by what it may not take down, a build spot just out of reach: it walks as far as it can, as a
    // build walk did before it looked for that, and builds from there.
    server.lua(&flat(120, true)).await?;
    let walled = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface e.teleport({0.5, 0.5}) e.clear_items_inside() e.insert{name = 'pipe', count = 1} \
        local other = game.forces.other or game.create_force('other') e.force.set_friend(other, true) other.set_friend(e.force, true) \
        for x = -2, 2 do for y = -2, 2 do if math.abs(x) == 2 or math.abs(y) == 2 then \
          s.create_entity{name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = other} end end end rcon.print(1)";
    check_eq!(
        "tasks/walled-setup",
        server.mod_lua(walled).await?.trim(),
        "1",
        "set up"
    );
    let (ok, said) = placed(
        server,
        feed,
        "place",
        json!({"item": "pipe", "x": 10.5, "y": 0.5}),
    )
    .await?;
    check!("tasks/walled-build", ok, "built from inside: {said}");

    // Closed in by its own machines, a build far off: straight first, then it takes one down.
    server.lua(&flat(120, true)).await?;
    let ringed = RING.replace(
        "e.teleport({0, 0})",
        "e.teleport({0, 0}) e.insert{name = 'pipe', count = 1}",
    );
    check_eq!(
        "tasks/ringed-setup",
        server.mod_lua(&ringed).await?.trim(),
        "1",
        "set up"
    );
    let (ok, said) = placed(
        server,
        feed,
        "place",
        json!({"item": "pipe", "x": 30.5, "y": 0.5}),
    )
    .await?;
    check!("tasks/ringed-build", ok, "it gets out and builds: {said}");
    check_match!(
        "tasks/ringed-said",
        said,
        "I was shut in: took down .* put it back",
        "{said}"
    );
    Ok(())
}

/// Pipes left in the pack and on the ground round (0,0), and where the engineer is: "16 0 out".
pub(super) const PIPES: &str = "local _, rec = next(storage.engineers) local e = rec.entity local p = e.position \
    rcon.print(e.surface.count_entities_filtered{name = 'pipe', area = {{-3, -3}, {4, 4}}} .. ' ' .. e.get_item_count('pipe') .. ' ' .. \
    ((p.x > -1.5 and p.x < 2.5 and p.y > -1.5 and p.y < 2.5) and 'in' or 'out'))";

pub(super) async fn pipe_rings(server: &Server, feed: &mut Feed) -> R<()> {
    let ring: Vec<(f64, f64)> = [
        (-2, -2),
        (-1, -2),
        (0, -2),
        (1, -2),
        (2, -2),
        (2, -1),
        (2, 0),
        (2, 1),
        (2, 2),
        (1, 2),
        (0, 2),
        (-1, 2),
        (-2, 2),
        (-2, 1),
        (-2, 0),
        (-2, -1),
    ]
    .iter()
    .map(|&(x, y)| (x as f64 + 0.5, y as f64 + 0.5))
    .collect();
    // Laying a ring round itself by a build order: it doesn't end up inside.
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let open = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0.5, 0.5}) e.clear_items_inside() e.insert{name = 'pipe', count = 16} rcon.print(1)";
    check_eq!(
        "tasks/ring-setup",
        server.mod_lua(open).await?.trim(),
        "1",
        "set up"
    );
    let steps: Vec<Value> = ring
        .iter()
        .map(|&(x, y)| json!({"action": "place", "item": "pipe", "x": x, "y": y}))
        .collect();
    let (ok, said) = placed(server, feed, "steps", json!({"steps": steps})).await?;
    check!("tasks/ring-built", ok, "{said}");
    check_eq!(
        "tasks/ring-outside",
        server.mod_lua(PIPES).await?.trim(),
        "16 0 out",
        "the whole ring, and not inside it"
    );

    // Already inside one: a pipe comes down and goes back.
    let inside = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0.5, 0.5}) rcon.print(1)";
    check_eq!(
        "tasks/ring-inside-setup",
        server.mod_lua(inside).await?.trim(),
        "1",
        "set up"
    );
    let (ok, said) = placed(server, feed, "walk_to", json!({"x": 20, "y": 0})).await?;
    check!("tasks/ring-leaves", ok, "it gets out: {said}");
    check_match!(
        "tasks/ring-said",
        said,
        "I was shut in: took down pipe .* put it back",
        "{said}"
    );
    check_eq!(
        "tasks/ring-whole",
        server.mod_lua(PIPES).await?.trim(),
        "16 0 out",
        "the ring as it was"
    );
    Ok(())
}

pub(super) const RING: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface e.clear_items_inside() e.teleport({0, 0}) \
    for x = -2, 2, 2 do for y = -2, 2, 2 do if x ~= 0 or y ~= 0 then \
      local drill = x == 0 local m = s.create_entity{name = drill and 'burner-mining-drill' or 'stone-furnace', position = {x, y}, force = e.force} \
      m.get_fuel_inventory().insert{name = 'coal', count = 7} \
      if not drill then m.get_output_inventory().insert{name = 'iron-plate', count = 3} end end end end rcon.print(1)";

/// Each of the eight as it was: how many there are, their fuel and their plates.
pub(super) const WHOLE: &str = "local n, coal, plates = 0, 0, 0 for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = {'stone-furnace', 'burner-mining-drill'}}) do \
    n = n + 1 coal = coal + m.get_fuel_inventory().get_item_count('coal') + (m.burner.currently_burning and 1 or 0) \
    if m.type == 'furnace' then plates = plates + m.get_output_inventory().get_item_count('iron-plate') end end \
    local _, rec = next(storage.engineers) rcon.print(n .. ' ' .. coal .. ' ' .. plates .. ' ' .. rec.entity.get_main_inventory().get_item_count())";

pub(super) async fn walk_out(server: &Server, feed: &mut Feed, setup: &str) -> R<(bool, String)> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let set = server.mod_lua(setup).await?;
    check_eq!("tasks/shut-setup", set.trim(), "1", "set up");
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed.game.tool("walk_to", json!({"x": 20, "y": 0})).await?;
    check!("tasks/shut-starts", r.ok, "{}", r.error);
    feed.until(server, "the walk to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let ok = feed.count("job_done") > done;
    let kind = if ok { "job_done" } else { "job_failed" };
    Ok((
        ok,
        feed.of(kind)
            .last()
            .map(|e| e.to_string())
            .unwrap_or_default(),
    ))
}

pub(super) async fn shut_in(server: &Server, feed: &mut Feed) -> R<()> {
    let (ok, said) = walk_out(server, feed, RING).await?;
    check!("tasks/shut-out", ok, "it gets out and arrives: {said}");
    check_match!(
        "tasks/shut-said",
        said,
        "I was shut in: took down .* put it back",
        "{said}"
    );
    let whole = server.mod_lua(WHOLE).await?;
    check_eq!(
        "tasks/shut-whole",
        whole.trim(),
        "8 56 18 0",
        "the ring as it was, nothing left in the pack"
    );

    let water = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) local t = {} \
        for x = -4, 3 do for y = -4, 3 do if x < -2 or x > 1 or y < -2 or y > 1 then t[#t + 1] = {name = 'water', position = {x, y}} end end end \
        e.surface.set_tiles(t) rcon.print(1)";
    let (ok, said) = walk_out(server, feed, water).await?;
    check!(
        "tasks/shut-water",
        !ok && said.contains("water, lava, cliffs or buildings"),
        "{said}"
    );

    let walls = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface e.teleport({0, 0}) \
        local other = game.forces.other or game.create_force('other') \
        e.force.set_friend(other, true) other.set_friend(e.force, true) \
        for x = -2, 2 do for y = -2, 2 do if math.abs(x) == 2 or math.abs(y) == 2 then \
          s.create_entity{name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = other} end end end rcon.print(1)";
    let (ok, said) = walk_out(server, feed, walls).await?;
    check!("tasks/shut-walls", !ok, "{said}");
    check_match!(
        "tasks/shut-walls-named",
        said,
        "shut in by stone-wall \\(not yours\\) at",
        "{said}"
    );
    let left = server
        .lua("rcon.print(game.surfaces[1].count_entities_filtered{name = 'stone-wall'})")
        .await?;
    check_eq!(
        "tasks/shut-walls-whole",
        left.trim(),
        "16",
        "nothing is touched"
    );

    // The last wall of a ring round itself: it steps outside before it puts it there.
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let open = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) e.clear_items_inside() e.insert{name = 'stone-wall', count = 1} \
        for x = -2, 2 do for y = -2, 2 do if (math.abs(x) == 2 or math.abs(y) == 2) and not (x == 2 and y == 0) then \
          e.surface.create_entity{name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = e.force} end end end rcon.print(1)";
    check_eq!(
        "tasks/shut-last-setup",
        server.mod_lua(open).await?.trim(),
        "1",
        "set up"
    );
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool("place", json!({"item": "stone-wall", "x": 2.5, "y": 0.5}))
        .await?;
    check!("tasks/shut-last-starts", r.ok, "{}", r.error);
    feed.until(server, "the last wall", 60.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let outside = server
        .mod_lua("local _, rec = next(storage.engineers) local p = rec.entity.position rcon.print(tostring(p.x < -1 or p.x > 2 or p.y < -1 or p.y > 2))")
        .await?;
    check_eq!(
        "tasks/shut-last",
        outside.trim(),
        "true",
        "it stands outside the ring"
    );
    Ok(())
}

/// A chest the game lets no automation take from, for the ring below.
pub(super) fn hold_mod() -> (String, Vec<(String, String)>) {
    let info = json!({"name": "aie-test-hold", "version": "1.0.0", "title": "aie-test-hold", "author": "test", "factorio_version": "2.1",
        "dependencies": ["base"]});
    let data = "local c = table.deepcopy(data.raw.container['wooden-chest']) c.name = 'aie-test-hold' c.minable = {mining_time = 0.1, result = 'aie-test-hold'} \
        c.flags = {'no-automated-item-removal', 'placeable-neutral', 'player-creation'} \
        local i = table.deepcopy(data.raw.item['wooden-chest']) i.name, i.place_result = 'aie-test-hold', 'aie-test-hold' data:extend{c, i}";
    let files = [
        ("info.json", info.to_string()),
        ("data.lua", data.to_string()),
    ];
    (
        "aie-test-hold".to_string(),
        files.map(|(f, text)| (f.to_string(), text)).into(),
    )
}

/// Ringed by eight chests (a role takes twelve at most) of its own force, one of which it could take down: not one with a role, a wired one, or one that stays. With
/// nothing else to open the ring it says what closes it in and takes nothing.
pub(super) async fn kept_rings(server: &Server, feed: &mut Feed) -> R<()> {
    for (case, chest, each) in [
        ("plain", "wooden-chest", ""),
        (
            "role",
            "wooden-chest",
            "mod('memory').designate(rec, c, 'storage')",
        ),
        (
            "wired",
            "wooden-chest",
            "local w = c.get_wire_connector(defines.wire_connector_id.circuit_red, true) if last then w.connect_to(last) end last = w",
        ),
        ("stays", "aie-test-hold", ""),
    ] {
        let setup = format!(
            "local ok, err = pcall(function() local _, rec = next(storage.engineers) local e = rec.entity e.teleport({{0.5, 0.5}}) e.clear_items_inside() local last \
             for x = -1, 1 do for y = -1, 1 do if x ~= 0 or y ~= 0 then \
               local c = e.surface.create_entity{{name = '{chest}', position = {{x + 0.5, y + 0.5}}, force = e.force}} {each} end end end end) rcon.print(ok and 1 or serpent.line(err))"
        );
        let (ok, said) = walk_out(server, feed, &setup).await?;
        let left = server
            .lua(&format!(
                "rcon.print(game.surfaces[1].count_entities_filtered{{name = '{chest}', area = {{{{-3, -3}}, {{4, 4}}}}}})"
            ))
            .await?;
        if case == "plain" {
            check!(
                "tasks/shut-chests",
                ok && said.contains("I was shut in: took down wooden-chest"),
                "a ring of plain chests: {said}"
            );
        } else {
            check!(
                "tasks/shut-kept",
                !ok && said.contains(&format!("shut in by {chest} (your force's)"))
                    && said.contains("taking one or two of mine down wouldn't get me out")
                    && left.trim() == "8",
                "a ring of {case} chests, {} left: {said}",
                left.trim()
            );
        }
    }
    Ok(())
}
