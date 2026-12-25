//! How queued tasks end: a take done, a line, a stop and the build order.
use super::*;

/// Two columns of ten stone furnaces 3 tiles apart (the owner's line), an iron line 3 tiles east of it and five more stone
/// furnaces some 50 tiles west, all fed by hand: a take at a point between the columns is the 20 and no other.
pub(super) const LINE: &str = "settings.global['ai-engineer-use-force-production'] = {value = true} local _, rec = next(storage.engineers) rec.entity.clear_items_inside() local s, f = game.surfaces[1], game.forces.player \
    local function furnace(x, y, ore, plate) local m = s.create_entity{name = 'stone-furnace', position = {x, y}, force = f} \
      m.get_fuel_inventory().insert{name = 'coal', count = 10} m.get_output_inventory().insert{name = plate, count = 4} \
      if ore then m.get_inventory(defines.inventory.crafter_input).insert{name = ore, count = 40} end end \
    for y = 22, 40, 2 do furnace(20, y, 'stone', 'stone-brick') furnace(25, y, 'stone', 'stone-brick') \
      furnace(30, y, 'iron-ore', 'iron-plate') end \
    for _, p in ipairs({{-31, 3}, {-31, 5}, {-36, 5}, {-36, 7}, {-36, 9}}) do furnace(p[1], p[2], nil, 'stone-brick') end \
    game.speed = 20 rcon.print(1)";

/// The brick line with three bricks a furnace and ore in one only; prints the tick.
pub(super) const BACKED: &str = "local _, rec = next(storage.engineers) rec.entity.clear_items_inside() \
    for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-furnace', area = {{19, 21}, {26, 41}}}) do \
      local input = m.get_inventory(defines.inventory.crafter_input) input.clear() \
      m.get_output_inventory().clear() m.get_output_inventory().insert{name = 'stone-brick', count = 3} \
      if m.position.x == 20 and m.position.y == 22 then input.insert{name = 'stone', count = 40} end end \
    rcon.print(game.tick)";

/// Bricks in the decoys, and in the iron line's furnaces.
pub(super) const OTHERS: &str = "local n, i = 0, 0 for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-furnace'}) do \
    if m.position.x < 0 then n = n + m.get_output_inventory().get_item_count('stone-brick') \
    elseif m.position.x > 28 then i = i + m.get_output_inventory().get_item_count('iron-plate') end end \
    rcon.print(n .. ' ' .. (i >= 40 and 'kept' or i))";

pub(super) async fn take_done(
    server: &Server,
    feed: &mut Feed,
    tool: &str,
    args: Value,
) -> R<Value> {
    feed.poll().await?;
    let failed = feed.count("job_failed");
    let before = feed.count("job_done") + feed.count("job_failed");
    let r = feed.game.tool(tool, args.clone()).await?;
    check!("tasks/line-starts", r.ok, "{tool} {args}: {}", r.error);
    feed.until(server, "the take to end", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    let ended = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone());
    check!(
        "tasks/line-done",
        feed.count("job_failed") == failed,
        "{}",
        feed.of("job_failed")
            .last()
            .map(|e| e.to_string())
            .unwrap_or_default()
    );
    Ok(ended.unwrap_or(Value::Null))
}

pub(super) async fn line(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    check_eq!(
        "tasks/line-setup",
        server.mod_lua(LINE).await?.trim(),
        "1",
        "set up"
    );

    // With the setting off and no ping, a point between furnaces is no line.
    server
        .mod_lua(
            "settings.global['ai-engineer-use-force-production'] = {value = false} rcon.print(1)",
        )
        .await?;
    let r = feed
        .game
        .tool(
            "take",
            json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 200}),
        )
        .await?;
    check!(
        "tasks/line-off",
        !r.ok,
        "not the base's production: {}",
        r.result
    );
    server
        .mod_lua(
            "settings.global['ai-engineer-use-force-production'] = {value = true} rcon.print(1)",
        )
        .await?;

    // A furnace named exactly is that furnace.
    let one = take_done(
        server,
        feed,
        "take",
        json!({"x": 20, "y": 22, "item": "stone-brick"}),
    )
    .await?;
    check_eq!(
        "tasks/line-one",
        one["from"],
        json!("stone-furnace"),
        "{one}"
    );

    // Between the columns: the line, round and round until 200 (80 were ready at first).
    let r = take_done(
        server,
        feed,
        "take",
        json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 200}),
    )
    .await?;
    check_eq!(
        "tasks/line-group",
        r["from"],
        json!("20 stone-furnace"),
        "{r}"
    );
    check_eq!(
        "tasks/line-count",
        r["taken"][0]["count"],
        json!(200),
        "{r}"
    );
    check_eq!(
        "tasks/line-visited",
        r["machines_visited"],
        json!(20),
        "{r}"
    );
    check_eq!(
        "tasks/line-others",
        server.lua(OTHERS).await?.trim(),
        "20 kept",
        "the decoys and the iron line are left alone"
    );

    // Inside steps and the queue too.
    let r = take_done(
        server,
        feed,
        "steps",
        json!({"steps": [{"action": "take", "x": 22.3, "y": 31.2, "item": "stone-brick", "count": 60}]}),
    )
    .await?;
    check_eq!(
        "tasks/line-steps",
        r["results"][0]["from"],
        json!("20 stone-furnace"),
        "{r}"
    );
    queue(feed, json!({"action": "resume"})).await?;
    queue(
        feed,
        json!({"tool": "take", "args": {"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 40}, "title": "bricks"}),
    )
    .await?;
    feed.until(server, "the queued take", 120.0, done("bricks"))
        .await?;

    // Backed up onto a belt, each furnace holds a few and one of them is always crafting: what is there is still collected.
    let from = server.mod_lua(BACKED).await?;
    let r = feed
        .game
        .tool(
            "take",
            json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 200}),
        )
        .await?;
    check!("tasks/line-backed-starts", r.ok, "{}", r.error);
    let code = format!(
        "local _, rec = next(storage.engineers) rcon.print(rec.entity.get_item_count('stone-brick') .. ' ' .. (game.tick - {}))",
        from.trim()
    );
    let said = server
        .until("the first bricks of a backed-up line", 120.0, async || {
            let said = server.mod_lua(&code).await?;
            let (got, ticks) = said.trim().split_once(' ').unwrap_or(("0", "0"));
            Ok((got != "0" || ticks.parse::<u64>().unwrap_or(0) > 60 * 60).then_some(said))
        })
        .await?;
    check!(
        "tasks/line-backed",
        !said.starts_with("0 "),
        "nothing taken in a minute: {said}"
    );
    feed.game.tool("stop", json!({})).await?;
    queue(feed, json!({"action": "resume"})).await?;

    // A chest near by with the whole order is said, when the line hasn't it ready.
    server
        .lua("game.surfaces[1].create_entity{name = 'iron-chest', position = {16.5, 30.5}, force = 'player'}.insert{name = 'stone-brick', count = 300} rcon.print(1)")
        .await?;
    let r = feed
        .game
        .tool(
            "take",
            json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 200}),
        )
        .await?;
    check!(
        "tasks/line-chest",
        r.ok && r.result["note"].as_str().is_some_and(|n| n
            .starts_with("300 stone-brick in 1 chest at (16.5,30.5), ")
            && n.ends_with("tiles away: faster, once your owner pings it")),
        "{} {}",
        r.result,
        r.error
    );
    feed.game.tool("stop", json!({})).await?;
    queue(feed, json!({"action": "resume"})).await?;

    // Its ore gone, it says so five minutes after the last craft instead of waiting for good.
    server
        .lua("for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-furnace'}) do \
              m.get_inventory(defines.inventory.crafter_input).clear() end rcon.print(1)")
        .await?;
    let r = take_done(
        server,
        feed,
        "take",
        json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 5000}),
    )
    .await?;
    check_match!(
        "tasks/line-starved",
        r["note"].as_str().unwrap_or(""),
        "made nothing for 5 minutes \\(\\d+ no_ingredients",
        "{r}"
    );
    Ok(())
}

/// A machine that stopped says why, as the machine itself has it: a furnace with ore and no fuel, an assembler with its
/// ingredients and no power. Nothing comes of waiting on either, and neither is waited on for long.
pub(super) const STOPPED: &str = "local s, f = game.surfaces[1], game.forces.player f.recipes['iron-gear-wheel'].enabled = true \
    local m = s.create_entity{name = 'stone-furnace', position = {4, 4}, force = f} \
    m.get_inventory(defines.inventory.crafter_input).insert{name = 'iron-ore', count = 20} \
    local a = s.create_entity{name = 'assembling-machine-1', position = {4.5, -4.5}, force = f} a.set_recipe('iron-gear-wheel') \
    a.get_inventory(defines.inventory.crafter_input).insert{name = 'iron-plate', count = 20} game.speed = 1 rcon.print(1)";

pub(super) async fn stopped(server: &Server, feed: &mut Feed) -> R<()> {
    server.lua(&flat(120, true)).await?;
    server.lua(STOPPED).await?;
    for (x, y, item, why) in [
        (4.0, 4.0, "iron-plate", "has no fuel"),
        (4.5, -4.5, "iron-gear-wheel", "power"),
    ] {
        feed.game.tool("stop", json!({})).await?;
        let failed = feed.count("job_failed");
        let r = feed
            .game
            .tool("take", json!({"x": x, "y": y, "item": item, "count": 5}))
            .await?;
        check!("tasks/stopped", r.ok, "{}", r.error);
        feed.until(server, "the take to end", 25.0, |f| {
            f.count("job_failed") > failed
        })
        .await?;
        let said = feed
            .of("job_failed")
            .last()
            .map(|e| e.to_string())
            .unwrap_or_default();
        check_match!("tasks/stopped-why", said, why, "{said}");
    }
    feed.game.tool("stop", json!({})).await?;
    Ok(())
}

/// The build order's own work gives way to a queued task, as to any order of the owner's: it starts over it.
pub(super) async fn over_build_order(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    queue(feed, json!({"action": "resume"})).await?;
    let own = server
        .mod_lua("local _, rec = next(storage.engineers) mod('jobs').start(rec, 'walk', {x = 100, y = 0}, {label = 'its own'}) rcon.print(tostring(rec.job.auto ~= nil))")
        .await?;
    check_eq!(
        "tasks/over-own-setup",
        own.trim(),
        "true",
        "the build order's job"
    );
    walk(feed, 0, 10, "over its own").await?;
    feed.until(
        server,
        "the task over the build order's walk",
        10.0,
        started("over its own"),
    )
    .await?;
    feed.until(server, "that task", 30.0, done("over its own"))
        .await?;
    Ok(())
}
