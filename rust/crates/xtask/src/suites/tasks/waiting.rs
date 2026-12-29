//! Tasks that wait: on crafts, on an obstruction, by a tower, on a goal's parts.
use super::*;
use crate::suites::util::wait_ticks;

/// A place step whose building is crafted after five minutes of gears: it waits, says for what, and places it. With no room
/// for what is crafted the queue stands, and the step is cut at the limit saying so.
pub(super) const BEHIND_GEARS: &str = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) e.clear_items_inside() \
    e.force.recipes['gun-turret'].enabled = true e.insert{name = 'iron-plate', count = 1220} e.insert{name = 'copper-plate', count = 10} \
    local crafts = mod('crew/crafts') crafts.order(rec, {recipe = 'iron-gear-wheel', count = 600, by = 'request', quiet = true}) \
    crafts.order(rec, {recipe = 'gun-turret', count = 1, by = 'request', quiet = true}) game.speed = 20 rcon.print(1)";

pub(super) async fn waits_on_crafts(server: &Server, feed: &mut Feed) -> R<()> {
    let steps = json!({"steps": [{"action": "place", "item": "gun-turret", "x": 5, "y": 0}]});
    for stands in [false, true] {
        feed.game.tool("stop", json!({"crafting": true})).await?;
        server.lua(&flat(120, true)).await?;
        feed.game.tool("stop", json!({})).await?;
        check_eq!(
            "tasks/wait-setup",
            server.mod_lua(BEHIND_GEARS).await?.trim(),
            "1",
            "set up"
        );
        if stands {
            server
                .mod_lua("local _, rec = next(storage.engineers) local inv = rec.entity.get_main_inventory() for i = 1, #inv do if not inv[i].valid_for_read then inv[i].set_stack{name = 'stone', count = 50} end end rcon.print(1)")
                .await?;
        }
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let r = feed.game.tool("steps", steps.clone()).await?;
        check!("tasks/wait-starts", r.ok, "{}", r.error);
        if !stands {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let seen = feed
                .game
                .tool("observe", json!({}))
                .await?
                .result
                .to_string();
            check_match!(
                "tasks/wait-said",
                seen,
                "waiting for 1 gun-turret being crafted, about \\d+ (min|s) left",
                "{seen}"
            );
        }
        feed.until(server, "the place step to end", 120.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        if stands {
            let why = feed
                .of("job_failed")
                .last()
                .map(|e| e.to_string())
                .unwrap_or_default();
            check_match!(
                "tasks/wait-stands",
                why,
                "took over 3 minutes.*crafting stands still: no room in my inventory",
                "{why}"
            );
        } else {
            check_eq!(
                "tasks/wait-placed",
                feed.count("job_failed"),
                failed,
                "it is not cut while the queue advances"
            );
        }
    }
    feed.game.tool("stop", json!({"crafting": true})).await?;
    Ok(())
}

/// A 3x3 asked over a row of five belts (three under it) and beside a 2x2 furnace: the refusal gives the tiles it takes and each thing's.
pub(super) const OBSTRUCTED: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.teleport({0, 0}) e.clear_items_inside() \
    e.insert{name = 'assembling-machine-1', count = 1} for x = 5, 9 do s.create_entity{name = 'transport-belt', position = {x + 0.5, 4.5}, force = e.force} end \
    s.create_entity{name = 'stone-furnace', position = {10, 7}, force = e.force} game.speed = 10 rcon.print(1)";

pub(super) async fn obstructed(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    check_eq!(
        "tasks/areas-setup",
        server.mod_lua(OBSTRUCTED).await?.trim(),
        "1",
        "set up"
    );
    let failed = feed.count("job_failed");
    let r = feed
        .game
        .tool(
            "place",
            json!({"item": "assembling-machine-1", "x": 8.5, "y": 5.5}),
        )
        .await?;
    check!("tasks/areas-starts", r.ok, "{}", r.error);
    feed.until(server, "the place to fail", 45.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"]["reason"].as_str().unwrap_or("").to_string())
        .unwrap_or_default();
    let want = "Can't place assembling-machine-1 at (8.5,5.5), which takes the tiles x 7 to 10, y 4 to 7 (edge to edge); in the way: 3 transport-belt (x 7 to 10, y 4 to 5), stone-furnace (x 9 to 11, y 6 to 8). The nearest free spot: ";
    check!("tasks/areas", why.starts_with(want), "{why}");
    Ok(())
}

/// Belts across the spot asked, a tower's planting area just east of it: the free spot named is west, not the one east
/// that `place` would refuse.
pub(super) const BY_TOWER: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.teleport({0, 0}) e.clear_items_inside() \
    e.insert{name = 'assembling-machine-1', count = 1} for y = -12, 12 do s.create_entity{name = 'transport-belt', position = {7.5, y + 0.5}, force = e.force} end \
    s.create_entity{name = 'agricultural-tower', position = {20.5, 0.5}, force = e.force} game.speed = 10 rcon.print(1)";

pub(super) async fn by_a_tower(server: &Server) -> R<()> {
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    let mut feed = Feed::new(server.game("tasks-test"));
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    check_eq!(
        "tasks/tower-setup",
        server.mod_lua(BY_TOWER).await?.trim(),
        "1",
        "set up"
    );
    let failed = feed.count("job_failed");
    let r = feed
        .game
        .tool(
            "place",
            json!({"item": "assembling-machine-1", "x": 8.5, "y": 0.5}),
        )
        .await?;
    check!("tasks/tower-starts", r.ok, "{}", r.error);
    feed.until(server, "the place to fail", 45.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"]["reason"].as_str().unwrap_or("").to_string())
        .unwrap_or_default();
    check!(
        "tasks/tower-spot",
        why.contains("The nearest free spot: {x = 5.5, y = 0.5}"),
        "{why}"
    );
    Ok(())
}

/// An outpost the engineer built (two drills into a chest), then walls of another force make a pocket one of whose sides
/// is a drill of the goal's.
pub(super) const PATCH: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface e.teleport({0, 0}) e.clear_items_inside() \
    for x = 20, 29 do for y = -5, 4 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end storage.sources_seen = nil \
    for name, n in pairs({['burner-mining-drill'] = 6, ['transport-belt'] = 100, ['wooden-chest'] = 4, ['burner-inserter'] = 10, inserter = 10, coal = 200, \
      ['stone-furnace'] = 4, ['small-electric-pole'] = 20}) do e.insert{name = name, count = n} end game.speed = 20 rcon.print(1)";
pub(super) const POCKET: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface local d \
    for _, c in ipairs(s.find_entities_filtered{name = 'burner-mining-drill', force = e.force}) do if not d or c.position.y < d.position.y then d = c end end local p = d.position \
    local other = game.forces.other or game.create_force('other') e.force.set_friend(other, true) other.set_friend(e.force, true) \
    for _, at in ipairs{{-1.5, -0.5}, {1.5, -0.5}, {-1.5, -1.5}, {1.5, -1.5}, {-1.5, -2.5}, {-0.5, -2.5}, {0.5, -2.5}, {1.5, -2.5}} do \
      s.create_entity{name = 'stone-wall', position = {p.x + at[1], p.y + at[2]}, force = other} end \
    e.teleport({p.x, p.y - 1.4}) storage.pocket_drill = d rcon.print(1)";

pub(super) async fn goal_parts(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    check_eq!(
        "tasks/goal-setup",
        server.mod_lua(PATCH).await?.trim(),
        "1",
        "set up"
    );
    let done = feed.count("goal_done");
    let r = feed
        .game
        .tool("mine_patch", json!({"resource": "iron-ore", "drills": 2}))
        .await?;
    check!("tasks/goal-starts", r.ok, "{}", r.error);
    feed.until(server, "the outpost", 240.0, |f| {
        f.count("goal_done") > done
    })
    .await?;
    check_eq!(
        "tasks/goal-pocket",
        server.mod_lua(POCKET).await?.trim(),
        "1",
        "walled in"
    );
    let (ok, said) = placed(server, feed, "walk_to", json!({"x": 0, "y": 20})).await?;
    check!(
        "tasks/goal-kept",
        !ok,
        "a goal's drill is not taken down: {said}"
    );
    check_match!(
        "tasks/goal-named",
        said,
        "shut in by .*\\(a goal's\\)",
        "{said}"
    );
    let still = "local d = storage.pocket_drill local _, rec = next(storage.engineers) \
        for _, w in ipairs(d.surface.find_entities_filtered{name = 'stone-wall'}) do w.destroy() end \
        rcon.print(tostring(d.valid) .. ' ' .. storage.goals[rec.id].list[1].status)";
    check_eq!(
        "tasks/goal-whole",
        server.mod_lua(still).await?.trim(),
        "true COMPLETE",
        "the outpost as it was"
    );
    let chest = "local n = 0 for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'wooden-chest'}) do \
        n = n + c.get_item_count('iron-ore') end rcon.print(n)";
    let before: u32 = server
        .mod_lua(chest)
        .await?
        .trim()
        .parse()
        .map_err(|e| format!("{e}"))?;
    server
        .until("more ore in the chest", 60.0, async || {
            let now: u32 = server.mod_lua(chest).await?.trim().parse().unwrap_or(0);
            Ok((now > before).then_some(()))
        })
        .await?;
    server.lua("game.speed = 1 rcon.print(1)").await?;
    Ok(())
}

/// What an insert makes for itself isn't another craft's to take: an automatic craft that uses gears, waiting behind the insert's
/// own gears, starts the moment they are made, before they are in.
pub(super) async fn made_for_insert(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({"crafting": true})).await?;
    server.lua(&flat(120, true)).await?;
    server
        .mod_lua("local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{name = 'heavy-armor'} e.insert{name = 'iron-plate', count = 70} e.force.recipes['transport-belt'].enabled = true e.surface.create_entity{name = 'wooden-chest', position = {20.5, 0.5}, force = e.force} game.speed = 1 rcon.print(1)")
        .await?;
    feed.game.tool("stop", json!({})).await?;
    // (`stop crafting` holds the automatic kinds till the insert has started: none of them takes its plates first.)
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed
        .game
        .tool(
            "insert",
            json!({"x": 20, "y": 0, "item": "iron-gear-wheel", "count": 30}),
        )
        .await?;
    check!("tasks/made-starts", r.ok, "{}", r.error);
    let queued = server
        .mod_lua("local _, rec = next(storage.engineers) local crafts = mod('crew/crafts') crafts.resume(rec) local _, n = crafts.order(rec, {recipe = 'transport-belt', count = 10, by = 'autopilot'}) rcon.print(tostring(n) .. ' ' .. rec.entity.get_item_count('iron-gear-wheel'))")
        .await?;
    check_eq!(
        "tasks/made-queued",
        queued.trim(),
        "10 0",
        "the belts wait behind the gears"
    );
    feed.until(server, "the insert to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let got = server
        .mod_lua("local _, rec = next(storage.engineers) local c = rec.entity.surface.find_entity('wooden-chest', {20.5, 0.5}) rcon.print(c.get_item_count('iron-gear-wheel'))")
        .await?;
    check!(
        "tasks/made-in",
        feed.count("job_failed") == failed && got.trim() == "30",
        "all the gears it made are in the chest: {got}, failed {:?}",
        feed.of("job_failed").last()
    );
    Ok(())
}

/// Two orders that count on the same plates: the first eats them. The second, which can't start when its turn comes, isn't made:
/// the job that ordered it says what it is short of, and a player's order is told.
const TWO_ON_ONE_PLATE: &str = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) e.clear_items_inside() \
    e.insert{name = 'iron-plate', count = 20} e.insert{name = 'stone', count = 150} e.force.recipes['iron-stick'].enabled = true \
    e.surface.create_entity{name = 'wooden-chest', position = {20.5, 0.5}, force = e.force} game.speed = 1 \
    local crafts = mod('crew/crafts') crafts.resume(rec) crafts.order(rec, {recipe = 'stone-furnace', count = 30, by = 'request', quiet = true}) \
    crafts.order(rec, {recipe = 'iron-stick', count = 20, by = 'request', quiet = true}) ";

pub(super) async fn short_orders(server: &Server, feed: &mut Feed) -> R<()> {
    for players in [false, true] {
        feed.game.tool("stop", json!({"crafting": true})).await?;
        server.lua(&flat(120, true)).await?;
        feed.game.tool("stop", json!({})).await?;
        let (failed, told) = (feed.count("job_failed"), feed.count("crafting_done"));
        let third = if players {
            "crafts.order(rec, {recipe = 'iron-gear-wheel', count = 10, by = 'request'}) rcon.print(1)"
        } else {
            "rcon.print(1)"
        };
        server
            .mod_lua(&format!("{TWO_ON_ONE_PLATE}{third}"))
            .await?;
        if players {
            feed.until(server, "the orders to end", 120.0, |f| {
                f.count("crafting_done") > told
            })
            .await?;
            let said = feed
                .of("crafting_done")
                .last()
                .map(|e| e.to_string())
                .unwrap_or_default();
            check_match!(
                "tasks/short-told",
                said,
                "Not made: 10 iron-gear-wheel \\(short of iron-plate\\)",
                "{said}"
            );
        } else {
            let r = feed
                .game
                .tool(
                    "insert",
                    json!({"x": 20, "y": 0, "item": "iron-gear-wheel", "count": 10}),
                )
                .await?;
            check!("tasks/short-starts", r.ok, "{}", r.error);
            feed.until(server, "the insert to fail", 120.0, |f| {
                f.count("job_failed") > failed
            })
            .await?;
            let why = feed
                .of("job_failed")
                .last()
                .map(|e| e.to_string())
                .unwrap_or_default();
            check_match!(
                "tasks/short-job",
                why,
                "10 iron-gear-wheel.*short of iron-plate",
                "{why}"
            );
        }
    }
    feed.game.tool("stop", json!({"crafting": true})).await?;
    Ok(())
}

/// What an order queued needs isn't the engineer's own to take (obtain-plan.md, craft). Unarmoured, with 1,220 plates counted on
/// by a player's 600 gears and a gun turret: its armour, on its own turn, must not eat them. (`armor_again` cleared: that turn
/// is the next tick's.)
const COUNTED_ON: &str = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) e.clear_items_inside() \
    e.force.recipes['gun-turret'].enabled = true e.insert{name = 'iron-plate', count = 1220} e.insert{name = 'copper-plate', count = 10} \
    local crafts = mod('crew/crafts') crafts.resume(rec) rec.armor_again = nil game.speed = 20 \
    crafts.order(rec, {recipe = 'iron-gear-wheel', count = 600, by = 'request', quiet = true}) \
    crafts.order(rec, {recipe = 'gun-turret', count = 1, by = 'request', quiet = true}) rcon.print(1)";

const HELD: &str = "local _, rec = next(storage.engineers) local e = rec.entity local a = e.get_inventory(defines.inventory.character_armor)[1] \
    rcon.print(e.get_item_count('gun-turret') .. ' ' .. e.get_item_count('iron-gear-wheel') .. ' ' .. (a.valid_for_read and a.name or 'none'))";

/// The exception: bitten with an empty gun, its rounds are made though a player's order counts on the plates (a craft in front
/// of that order, so the plates are still in the pack).
const BITTEN: &str = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) e.clear_items_inside() e.destructible = false \
    e.get_inventory(defines.inventory.character_armor).insert{name = 'heavy-armor'} e.insert{name = 'iron-plate', count = 1200} \
    local crafts = mod('crew/crafts') crafts.resume(rec) game.speed = 1 e.insert{name = 'stone', count = 250} \
    crafts.order(rec, {recipe = 'stone-furnace', count = 50, by = 'request', quiet = true}) \
    crafts.order(rec, {recipe = 'iron-gear-wheel', count = 600, by = 'request', quiet = true}) \
    e.get_inventory(defines.inventory.character_guns).insert{name = 'submachine-gun'} \
    e.surface.create_entity{name = 'small-biter', position = {6, 0}, force = 'enemy'} rcon.print(1)";

/// Magazines held, loaded and on their way.
const ROUNDS: &str = "local _, rec = next(storage.engineers) local e = rec.entity \
    rcon.print(e.get_item_count('firearm-magazine') + mod('crew/crafts').queued(rec, 'firearm-magazine'))";

async fn bitten_rounds(server: &Server, feed: &mut Feed) -> R<u32> {
    feed.game.tool("stop", json!({"crafting": true})).await?;
    server.lua(&flat(120, true)).await?;
    server.mod_lua(BITTEN).await?;
    // (The kit's own turn, forced; then ten seconds in which anything of the engineer's may see to it.)
    server
        .mod_lua("local _, rec = next(storage.engineers) mod('defense').arm(rec, {surplus = true, quiet = true, unread = true}) rcon.print(1)")
        .await?;
    let mut most = 0;
    for _ in 0..20 {
        most = most.max(server.mod_lua(ROUNDS).await?.trim().parse().unwrap_or(0));
        if most >= 5 {
            break;
        }
        wait_ticks(server, 30).await?;
    }
    server
        .lua("for _, x in pairs(game.surfaces[1].find_entities_filtered{force = 'enemy'}) do x.destroy() end rcon.print(1)")
        .await?;
    server
        .mod_lua(
            "local _, rec = next(storage.engineers) rec.entity.destructible = true rcon.print(1)",
        )
        .await?;
    Ok(most)
}

pub(super) async fn spoken_orders(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    let waiting = bitten_rounds(server, feed).await?;
    println!("  bitten, magazines, the order waiting: {waiting}");

    feed.game.tool("stop", json!({"crafting": true})).await?;
    server.lua(&flat(120, true)).await?;
    feed.game.tool("stop", json!({})).await?;
    check_eq!(
        "tasks/spoken-setup",
        server.mod_lua(COUNTED_ON).await?.trim(),
        "1",
        "set up"
    );
    // (A rod against lightning isn't the armour's kind of craft: it keeps the engineer alive now.)
    check_eq!(
        "tasks/spoken-storm",
        server
            .mod_lua("local _, rec = next(storage.engineers) local C = mod('crew/crafts') rcon.print(C.available(rec, 'iron-chest', 'care', 1) .. ' ' .. tostring(C.available(rec, 'iron-chest', 'storm', 1) > 0))")
            .await?
            .trim(),
        "0 true",
        "of plates an order counts on: none for armour, a rod all the same"
    );
    server
        .until("the orders' crafts to end", 120.0, async || {
            let busy = server
                .mod_lua("local _, rec = next(storage.engineers) rcon.print(tostring(mod('crew/crafts').busy(rec)))")
                .await?;
            Ok((busy.trim() == "false").then_some(()))
        })
        .await?;
    let held = server.mod_lua(HELD).await?;
    println!("  turret, gears, armour worn: {}", held.trim());

    check!(
        "tasks/spoken-bitten-waiting",
        waiting >= 5,
        "bitten, the order waiting: five magazines, not {waiting}"
    );
    // (600 gears made, ten of them in the turret.)
    check_match!(
        "tasks/spoken-made",
        held.trim(),
        "^1 590 ",
        "the turret and all the gears: {held}"
    );
    // With plates to spare it dresses.
    server
        .mod_lua("local _, rec = next(storage.engineers) rec.entity.insert{name = 'iron-plate', count = 40} rec.armor_again = nil rcon.print(1)")
        .await?;
    server
        .until(
            "light armour on, of the plates to spare",
            30.0,
            async || {
                Ok(server
                    .mod_lua(HELD)
                    .await?
                    .contains("light-armor")
                    .then_some(()))
            },
        )
        .await?;
    feed.game.tool("stop", json!({"crafting": true})).await?;
    Ok(())
}
