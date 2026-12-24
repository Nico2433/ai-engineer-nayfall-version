//! Queued tasks at chests and furnaces: fed, crafted for, emptied and stored.
use super::*;

/// A furnace an inserter keeps fed from a full chest never stops: a take of far more than it holds gets what was in it and
/// the steps after it go on (the owner's game: it stood at one furnace for 500 bricks).
pub(super) const FED: &str = "local s, f = game.surfaces[1], game.forces.player \
    local m = s.create_entity{name = 'stone-furnace', position = {10, 0}, force = f} m.get_fuel_inventory().insert{name = 'coal', count = 20} \
    m.get_inventory(defines.inventory.crafter_input).insert{name = 'stone', count = 10} \
    local c = s.create_entity{name = 'wooden-chest', position = {12.5, 0.5}, force = f} c.insert{name = 'stone', count = 800} \
    local i = s.create_entity{name = 'burner-inserter', position = {11.5, 0.5}, direction = defines.direction.east, force = f} \
    i.get_fuel_inventory().insert{name = 'coal', count = 20} \
    local other = s.create_entity{name = 'wooden-chest', position = {0.5, 8.5}, force = f} other.insert{name = 'iron-plate', count = 30} \
    storage.test_fed = {i = i, m = m, c = c} game.speed = 1 rcon.print(1)";

pub(super) async fn fed_furnace(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    server.lua(FED).await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let fed = server
        .lua("local t = storage.test_fed rcon.print(tostring(t.i.pickup_target == t.c) .. ' ' .. tostring(t.i.drop_target == t.m))")
        .await?;
    check_eq!(
        "tasks/fed-setup",
        fed.trim(),
        "true true",
        "the inserter feeds the furnace"
    );
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool(
            "steps",
            json!({"steps": [
                {"action": "take", "x": 10, "y": 0, "item": "stone-brick", "count": 500},
                {"action": "take", "x": 0.5, "y": 8.5, "item": "iron-plate", "count": 30}
            ]}),
        )
        .await?;
    check!("tasks/fed-starts", r.ok, "{}", r.error);
    // (What the furnace holds is a few crafts of 3.2 s: the whole list is a matter of seconds.)
    feed.until(server, "both takes", 45.0, |f| f.count("job_done") > done)
        .await?;
    let out = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or(Value::Null);
    let bricks = out["results"][0]["taken"][0]["count"].as_i64().unwrap_or(0);
    check!(
        "tasks/fed-bricks",
        (1..30).contains(&bricks),
        "what was in it: {out}"
    );
    check_match!(
        "tasks/fed-note",
        out["results"][0]["note"].as_str().unwrap_or(""),
        "still being made there",
        "{out}"
    );
    check_eq!(
        "tasks/fed-next",
        out["results"][1]["taken"][0]["count"],
        json!(30),
        "{out}"
    );
    Ok(())
}

/// 30 gun turrets are 4 minutes of crafting, past the 3 a step has without progress: fetched from a chest first, they are all
/// made. A queue that stands still (no crafting speed) still ends at the limit.
pub(super) const LONG_CRAFT: &str = "local s, f = game.surfaces[1], game.forces.player f.recipes['gun-turret'].enabled = true \
    local c = s.create_entity{name = 'steel-chest', position = {6.5, 0.5}, force = f} \
    c.insert{name = 'iron-plate', count = 1200} c.insert{name = 'copper-plate', count = 600} storage.test_chest = c \
    game.speed = 20 rcon.print(1)";

pub(super) const GIVE_CHEST: &str = "local _, rec = next(storage.engineers) rec.entity.clear_items_inside() \
    rec.entity.force.recipes['gun-turret'].enabled = true mod('memory').designate(rec, game.surfaces[1].find_entities_filtered{name = 'steel-chest'}[1], 'storage') \
    rcon.print(1)";

pub(super) async fn long_craft(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    server.lua(LONG_CRAFT).await?;
    let given = server.mod_lua(GIVE_CHEST).await?;
    check_eq!(
        "tasks/long-craft-setup",
        given.trim(),
        "1",
        "the chest is given"
    );
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool("craft", json!({"recipe": "gun-turret", "count": 30}))
        .await?;
    check!("tasks/long-craft-starts", r.ok, "{}", r.error);
    check_match!(
        "tasks/long-craft-estimate",
        r.result["craft_time"].as_str().unwrap_or(""),
        "about \\d+ min",
        "{}",
        r.result
    );
    feed.until(server, "the turrets", 120.0, |f| f.count("job_done") > done)
        .await?;
    let have = server
        .mod_lua("local _, rec = next(storage.engineers) rcon.print(rec.entity.get_item_count('gun-turret'))")
        .await?;
    check_eq!("tasks/long-craft-made", have.trim(), "30", "all of them");
    check_eq!(
        "tasks/long-craft-no-fail",
        feed.count("job_failed"),
        0,
        "no step timed out"
    );

    server
        .lua("local c = game.surfaces[1].find_entities_filtered{name = 'steel-chest'}[1] \
              c.insert{name = 'iron-plate', count = 900} c.insert{name = 'copper-plate', count = 300} \
              game.forces.player.manual_crafting_speed_modifier = -1 rcon.print(1)")
        .await?;
    let r = feed
        .game
        .tool("craft", json!({"recipe": "gun-turret", "count": 20}))
        .await?;
    check!("tasks/stalled-craft-starts", r.ok, "{}", r.error);
    feed.until(server, "the stalled craft to fail", 120.0, |f| {
        f.count("job_failed") > 0
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e.to_string())
        .unwrap_or_default();
    check_match!("tasks/stalled-craft", why, "took over 3 minutes", "{why}");
    server
        .lua("game.forces.player.manual_crafting_speed_modifier = 0 rcon.print(1)")
        .await?;
    feed.game.tool("stop", json!({"crafting": true})).await?;
    Ok(())
}

/// Three furnaces in a list, the first with nothing ready: it is passed over, the other two are collected.
pub(super) const EMPTY_FIRST: &str = "local s, f = game.surfaces[1], game.forces.player \
    for i = 0, 2 do local m = s.create_entity{name = 'stone-furnace', position = {4 + 4 * i, 0}, force = f} \
      if i > 0 then m.get_output_inventory().insert{name = 'stone-brick', count = 5} end end game.speed = 1 rcon.print(1)";

pub(super) async fn empty_take(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    server.lua(EMPTY_FIRST).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let takes: Vec<Value> = [4, 8, 12]
        .iter()
        .map(|x| json!({"action": "take", "x": x, "y": 0, "item": "stone-brick"}))
        .collect();
    let r = feed.game.tool("steps", json!({"steps": takes})).await?;
    check!("tasks/empty-take-starts", r.ok, "{}", r.error);
    feed.until(server, "the three takes", 45.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let out = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or(Value::Null);
    check_eq!(
        "tasks/empty-take-goes-on",
        feed.count("job_failed"),
        failed,
        "the list goes on"
    );
    check_eq!(
        "tasks/empty-take-count",
        out["nothing_ready"],
        json!(1),
        "{out}"
    );
    check_eq!(
        "tasks/empty-take-rest",
        out["results"][1]["taken"][0]["count"],
        json!(5),
        "{out}"
    );

    // With a count, over several machines, the same: the first idle and empty, the other two collected.
    server.lua(&flat(120, true)).await?;
    server.lua(EMPTY_FIRST).await?;
    let takes: Vec<Value> = [4, 8, 12]
        .iter()
        .map(|x| json!({"action": "take", "x": x, "y": 0, "item": "stone-brick", "count": 500}))
        .collect();
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed.game.tool("steps", json!({"steps": takes})).await?;
    check!("tasks/empty-counted-starts", r.ok, "{}", r.error);
    feed.until(server, "the three counted takes", 90.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    check_eq!(
        "tasks/empty-counted-goes-on",
        feed.count("job_failed"),
        failed,
        "the round goes on"
    );
    let out = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or(Value::Null);
    check_eq!(
        "tasks/empty-counted-count",
        out["nothing_ready"],
        json!(1),
        "{out}"
    );
    check_eq!(
        "tasks/empty-counted-rest",
        out["results"][1]["taken"][0]["count"],
        json!(5),
        "{out}"
    );

    // All three empty by now: the list fails and says why, with a count or without.
    for count in [true, false] {
        let takes: Vec<Value> = [4, 8, 12]
            .iter()
            .map(|x| {
                let mut s = json!({"action": "take", "x": x, "y": 0, "item": "stone-brick"});
                if count {
                    s["count"] = json!(500);
                }
                s
            })
            .collect();
        let failed = feed.count("job_failed");
        let r = feed.game.tool("steps", json!({"steps": takes})).await?;
        check!("tasks/empty-all-starts", r.ok, "{}", r.error);
        feed.until(server, "the empty round to fail", 90.0, |f| {
            f.count("job_failed") > failed
        })
        .await?;
        let why = feed
            .of("job_failed")
            .last()
            .map(|e| e.to_string())
            .unwrap_or_default();
        check_match!(
            "tasks/empty-all",
            why,
            "none of the takes of it found any ready",
            "{why}"
        );
    }

    // Alone it fails as it did.
    let failed = feed.count("job_failed");
    feed.game
        .tool("take", json!({"x": 4, "y": 0, "item": "stone-brick"}))
        .await?;
    feed.until(server, "the lone take to fail", 45.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    Ok(())
}

/// Six kinds carried (three of them raw: those are what stays out), a chest with three free slots, and a given chest holding more of the same: `insert all` fills the chest
/// in one job, says what did not fit, and takes nothing from anywhere.
pub(super) const STORE: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.clear_items_inside() \
    for _, n in ipairs({'iron-plate', 'copper-plate', 'coal', 'wood', 'stone', 'iron-gear-wheel'}) do e.insert{name = n, count = 40} end \
    local c = s.create_entity{name = 'wooden-chest', position = {6.5, 0.5}, force = e.force} c.get_inventory(defines.inventory.chest).set_bar(4) \
    local base = s.create_entity{name = 'steel-chest', position = {6.5, 4.5}, force = e.force} base.insert{name = 'iron-plate', count = 500} \
    mod('memory').designate(rec, base, 'storage') storage.test_store = {c = c, base = base} rcon.print(1)";

pub(super) async fn store_all(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let given = server.mod_lua(STORE).await?;
    check_eq!("tasks/store-setup", given.trim(), "1", "set up");
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool("insert", json!({"x": 6.5, "y": 0.5, "all": true}))
        .await?;
    check!("tasks/store-starts", r.ok, "{}", r.error);
    feed.until(server, "everything to be put in", 45.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let out = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or(Value::Null);
    check_match!(
        "tasks/store-in",
        out["inserted"].as_str().unwrap_or(""),
        "^3 kinds, 120 items",
        "{out}"
    );
    check_eq!(
        "tasks/store-left",
        out["did_not_fit"],
        json!("3 kinds, 120 items: coal x40, stone x40, wood x40"),
        "the raw things are what stays: {out}"
    );
    let after = server
        .mod_lua("local t = storage.test_store rcon.print(t.c.get_inventory(defines.inventory.chest).get_item_count() .. ' ' .. t.base.get_item_count('iron-plate'))")
        .await?;
    check_eq!(
        "tasks/store-only-carried",
        after.trim(),
        "120 500",
        "the base chest is untouched"
    );

    let r = feed
        .game
        .tool(
            "insert",
            json!({"x": 6.5, "y": 0.5, "all": true, "item": "coal"}),
        )
        .await?;
    check!(
        "tasks/store-item-and-all",
        !r.ok,
        "all and an item together"
    );
    Ok(())
}

/// A chest asked for just inside the edge of a rocket silo, two tiles from another chest: the silo is what's named.
pub(super) const BIG: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.clear_items_inside() \
    e.insert{name = 'wooden-chest', count = 1} s.create_entity{name = 'rocket-silo', position = {10.5, 0.5}, force = e.force} \
    s.create_entity{name = 'wooden-chest', position = {4.5, 3.5}, force = e.force} rcon.print(1)";

pub(super) async fn big_blocker(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let set = server.mod_lua(BIG).await?;
    check_eq!("tasks/big-blocker-setup", set.trim(), "1", "set up");
    let failed = feed.count("job_failed");
    let r = feed
        .game
        .tool("place", json!({"item": "wooden-chest", "x": 6.5, "y": 3.5}))
        .await?;
    check!("tasks/big-blocker-starts", r.ok, "{}", r.error);
    feed.until(server, "the place to fail", 45.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e.to_string())
        .unwrap_or_default();
    check_match!(
        "tasks/big-blocker",
        why,
        "in the way: rocket-silo \\(x ",
        "{why}"
    );
    check!(
        "tasks/big-blocker-only",
        !why.contains("wooden-chest ("),
        "the chest beside it is not in the way: {why}"
    );
    check_match!("tasks/big-blocker-free", why, "nearest free spot", "{why}");
    Ok(())
}

/// What is refused alone is refused inside another call too, when it is asked: as a step, as a queued call, as a step of a queued list. Taking
/// everything just after an arming (the chest is not touched), from a chest without a count, more ore by hand than its limit.
pub(super) async fn inside(server: &Server, feed: &mut Feed) -> R<()> {
    const CASE: &str = "tasks/inside";
    feed.game.tool("stop", json!({})).await?;
    feed.game.tool("queue", json!({"action": "clear"})).await?;
    feed.game.tool("queue", json!({"action": "resume"})).await?;
    server.lua(&flat(120, true)).await?;
    let set = server
        .mod_lua(
            "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.clear_items_inside() \
             local c = s.create_entity{name = 'steel-chest', position = {6.5, 0.5}, force = e.force} c.insert{name = 'heavy-armor', count = 5} \
             for x = 0, 3 do s.create_entity{name = 'iron-ore', position = {10.5 + x, 10.5}, amount = 500} end \
             rec.defense = rec.defense or {} rec.defense.arm_done = game.tick storage.test_inside = c rcon.print(1)",
        )
        .await?;
    check_eq!(CASE, set.trim(), "1", "set up");
    let take = json!({"x": 6.5, "y": 0.5, "all": true});
    let no_count = json!({"x": 6.5, "y": 0.5, "item": "heavy-armor"});
    let mine = json!({"name": "iron-ore", "count": 50});
    let mut past = vec![];
    for (tool, args, why) in [
        ("take", take, "defense arm just took"),
        ("take", no_count, "take from a chest needs count"),
        ("mine", mine, "Not more than 10 iron-ore by hand"),
    ] {
        let mut step = args.clone();
        step["action"] = json!(tool);
        let steps = json!({"steps": [{"action": "walk_to", "x": 2, "y": 0}, step]});
        for (outer, call) in [
            (tool, args.clone()),
            ("steps", steps.clone()),
            ("queue", json!({"tool": tool, "args": args})),
            ("queue", json!({"tool": "steps", "args": steps})),
        ] {
            let r = feed.game.tool(outer, call.clone()).await?;
            if r.ok || !r.error.contains(why) {
                past.push(format!("{outer} {call}: {} {}", r.result, r.error));
            }
        }
    }
    check!(CASE, past.is_empty(), "got past: {past:#?}");
    let after = server
        .mod_lua("local _, rec = next(storage.engineers) local open = 0 for _, t in ipairs(mod('tasks').list(rec.id).tasks or {}) do if t.status == 'queued' or t.status == 'running' then open = open + 1 end end rcon.print(storage.test_inside.get_item_count('heavy-armor') .. ' ' .. tostring(rec.job) .. ' ' .. open) rec.defense.arm_done = nil")
        .await?;
    check!(
        CASE,
        after.trim() == "5 nil 0",
        "nothing began and the chest is whole: {after}"
    );
    // (Named with a count, or later, it is a take like any other.)
    let r = feed
        .game
        .tool(
            "steps",
            json!({"steps": [{"action": "take", "x": 6.5, "y": 0.5, "all": true}]}),
        )
        .await?;
    check!(CASE, r.ok, "with no arming before it: {}", r.error);
    feed.game.tool("stop", json!({})).await?;
    Ok(())
}
