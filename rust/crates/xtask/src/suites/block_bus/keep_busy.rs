//! Keep-busy's rules for hanging goals of its own on a bus.
use super::super::block_build::ITEMS;
use super::super::util::{modj, modl};
use super::{APP, CASES, GREEN, RED, T, later, world};
use crate::server::Server;
use crate::{R, check};
use serde_json::{Value, json};

/// What a keep-busy rule reads: keep-busy's goals in the ledger, and what stands behind the rules.
const LEDGER: &str = "local out = {} for _, g in ipairs(mod('goals').list(storage.who)) do out[#out + 1] = {id = g.id, item = g.item, status = g.status, origin = g.origin, \
    hung = g.hung and true or false, superseded = g.superseded, reason = g.reason} end rcon.print(helpers.table_to_json(out))";

/// `block_goal.auto` for `item` with a stall of `stall` ticks: the id of the goal it hung, "wait", or "usual".
async fn auto(server: &Server, item: &str, stall: i64) -> R<String> {
    modl(server, &format!("local got = mod('block_goal').auto(storage.engineers[storage.who], '{item}', 60, {stall}) rcon.print(type(got) == 'table' and got.id or got or 'usual')")).await.map(|s| s.trim().to_string())
}

fn of<'a>(ledger: &'a Value, id: &str) -> &'a Value {
    ledger
        .as_array()
        .and_then(|l| l.iter().find(|g| g["id"] == json!(id)))
        .unwrap_or(&Value::Null)
}

/// Keep-busy's rules for hanging its own goals, on a bus with a second one nearer home that carries iron only.
pub(super) async fn keep_busy(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    // (North of both buses: the iron-only one is then the nearer.)
    server
        .game(APP)
        .test_spawn(Some((-4.0, -30.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "local s, f = game.surfaces[1], game.forces.player for _, y in ipairs({-15.5, -14.5}) do \
        local c = s.create_entity{name = 'infinity-chest', position = {-21.5, y}, force = f} c.set_infinity_container_filter(1, {name = 'iron-plate', count = 100, mode = 'at-least', index = 1}) \
        s.create_entity{name = 'loader-1x1', position = {-20.5, y}, direction = defines.direction.east, type = 'output', force = f} \
        for x = -20, 19 do s.create_entity{name = 'transport-belt', position = {x + 0.5, y}, direction = defines.direction.east, force = f} end end rcon.print('{}')").await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    // What keep-busy feeds by hand (red and green), and a goal of the owner's.
    modj(server, "local rec = storage.engineers[storage.who] storage.hand = {} for _, x in ipairs({{'automation-science-pack', 'AUTONOMOUS'}, {'logistic-science-pack', 'AUTONOMOUS'}, {'copper-cable', 'PLAYER'}}) do \
        local g = mod('goals').add(rec, x[1], 60, x[2]) \
        storage.hand[#storage.hand + 1] = g.id end rcon.print('{}')").await?;
    let ids = modj(server, "rcon.print(helpers.table_to_json(storage.hand))").await?;
    let hand = |n: usize| ids[n].as_str().unwrap_or("").to_string();

    check!(
        T,
        auto(server, "copper-cable", 18000).await? == "usual",
        "the owner's goal for it: not hung"
    );
    // (Gone again: with a goal of the owner's standing, the autopilot would set to work on it.)
    modj(server, "local g = mod('goals').get(storage.who, storage.hand[3]) g.status = 'CANCELLED' rcon.print('{}')").await?;
    // Not carried by any bus: refused, remembered until the bus or the research changes.
    modj(
        server,
        "game.forces.player.recipes['grenade'].enabled = true rcon.print('{}')",
    )
    .await?;
    let refused = auto(server, "grenade", 18000).await?;
    check!(
        T,
        refused != "usual" && refused != "wait",
        "tried: {refused}"
    );
    server
        .until("the refusal", 120.0, async || {
            Ok(
                (of(&modj(server, LEDGER).await?, &refused)["status"] == json!("CANCELLED"))
                    .then_some(()),
            )
        })
        .await?;
    println!(
        "  refused: {}",
        of(&modj(server, LEDGER).await?, &refused)["reason"]
    );
    check!(
        T,
        auto(server, "grenade", 18000).await? == "usual",
        "not asked again"
    );
    modj(server, "game.forces.player.technologies['logistics'].researched = false mod('milestones').research_changed(game.forces.player) rcon.print('{}')").await?;
    let again = auto(server, "grenade", 18000).await?;
    check!(
        T,
        again != "usual" && again != "wait",
        "asked again after research: {again}"
    );
    server
        .until("the second refusal", 120.0, async || {
            Ok(
                (of(&modj(server, LEDGER).await?, &again)["status"] == json!("CANCELLED"))
                    .then_some(()),
            )
        })
        .await?;
    modj(
        server,
        "game.forces.player.technologies['logistics'].researched = true rcon.print('{}')",
    )
    .await?;
    let said = modl(server, "local n = 0 for _, l in ipairs(storage.engineers[storage.who].auto.log or {}) do if l.text:find(\"grenade isn't hung\", 1, true) then n = n + 1 end end rcon.print(n)").await?;
    if said.trim() != "1" {
        println!("{}", modl(server, "local out = {} for _, l in ipairs(storage.engineers[storage.who].auto.log or {}) do out[#out + 1] = l.text end rcon.print(table.concat(out, '\\n'))").await?);
    }
    check!(
        T,
        said.trim() == "1",
        "a refusal answered the same is said once: {said}"
    );

    // Its own hand-fed red: a block is hung beside it, and nothing else while that one is built.
    let hung = modj(server, "local rec = storage.engineers[storage.who] local g = mod('block_goal').offer(rec, 18000) storage.block = g and g.hung.block rcon.print(helpers.table_to_json({id = g and g.id, item = g and g.item, origin = g and g.origin}))").await?;
    check!(
        T,
        hung["item"] == json!(RED) && hung["origin"] == json!("AUTONOMOUS"),
        "{hung}"
    );
    let hung = hung["id"].as_str().unwrap_or("").to_string();
    check!(
        T,
        auto(server, GREEN, 18000).await? == "wait",
        "one at a time"
    );
    check!(
        T,
        auto(server, GREEN, 0).await? == "usual",
        "a stalled block holds nothing up"
    );
    check!(
        T,
        of(&modj(server, LEDGER).await?, &hand(0))["status"] == json!("ACTIVE"),
        "still fed while the block goes up"
    );
    modj(server, ITEMS).await?;
    // Its chest is full all the while it is measured (nobody takes from it): full, not slow.
    const FULL: &str = "local b = mod('block_build').get(storage.block) for _, t in ipairs(b.todo or {}) do if t.name == 'wooden-chest' and game.surfaces[1].find_entity(t.name, t.position) then \
        local inv = game.surfaces[1].find_entity(t.name, t.position).get_inventory(defines.inventory.chest) storage.chest = inv.entity_owner inv.set_bar(2) \
        inv.insert{name = 'automation-science-pack', count = 200} end end \
        if b.phase == 'measure' then local made = mod('block_watch').look(b, storage.engineers[b.engineer]) if made ~= storage.made then b.sample = nil end storage.made = made end rcon.print('{}')";
    server
        .until("the block to be measured", 600.0, async || {
            modj(server, FULL).await?;
            let v = modj(server, LEDGER).await?;
            let got = of(&v, &hung)["status"].clone();
            check!(
                T,
                got != json!("CANCELLED") && got != json!("BLOCKED"),
                "{}",
                of(&v, &hung)
            );
            Ok((got == json!("COMPLETE")).then_some(()))
        })
        .await?;
    let v = modj(server, LEDGER).await?;
    println!("  hung: {}", of(&v, &hung)["reason"]);
    let trace = modl(server, &format!("for _, g in ipairs(mod('goals').list(storage.who)) do if g.id == '{hung}' then rcon.print(table.concat(g.trace, '; ')) end end")).await?;
    check!(
        T,
        trace.matches("trying the main bus").count() == 2,
        "the nearest bus has no copper: the next one: {trace}"
    );
    check!(
        T,
        of(&v, &hand(0))["status"] == json!("PAUSED")
            && of(&v, &hand(0))["superseded"] == json!(hung),
        "red is fed by hand no more: {v}"
    );
    check!(
        T,
        of(&v, &hand(1))["status"] == json!("ACTIVE"),
        "the others go on: {v}"
    );
    let watched = modl(server, "local b = mod('block_build').get(storage.block) rcon.print(tostring(b.short) .. ' | ' .. (b.watch.measured >= b.block.rate and 'at its rate' or b.watch.measured))").await?;
    check!(
        T,
        watched.trim() == "nil | at its rate",
        "measured with its chest full: {watched}"
    );
    modj(server, "local b = mod('block_build').get(storage.block) for _, t in ipairs(b.todo) do if t.name == 'wooden-chest' then local inv = game.surfaces[1].find_entity(t.name, t.position).get_inventory(defines.inventory.chest) inv.clear() inv.set_bar(11) end end rcon.print('{}')").await?;
    // A full chest isn't a block run dry.
    modj(server, "local b = mod('block_build').get(storage.block) for _, t in ipairs(b.todo) do if t.name == 'wooden-chest' then storage.chest = game.surfaces[1].find_entity(t.name, t.position) end end \
        local inv = storage.chest.get_inventory(defines.inventory.chest) inv.set_bar(2) inv.insert{name = 'automation-science-pack', count = 200} rcon.print('{}')").await?;
    later(server, 54000).await?;
    check!(
        T,
        of(&modj(server, LEDGER).await?, &hand(0))["status"] == json!("PAUSED"),
        "stopped by a full chest: still stands in"
    );
    modj(server, "local inv = storage.chest.get_inventory(defines.inventory.chest) inv.clear() inv.set_bar(11) rcon.print('{}')").await?;
    // The copper line runs dry: the hand-fed goal comes back, and goes again when the line does. (Keep-busy is on as far as
    // the goals go.)
    modj(server, "storage.keep_busy = storage.keep_busy or {} storage.keep_busy[storage.who] = true storage.engineers[storage.who].starter = nil rcon.print('{}')").await?;
    modj(server, "for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'infinity-chest'}) do local f = c.get_infinity_container_filter(1) \
        if f and f.name == 'copper-plate' then storage.feed = c c.set_infinity_container_filter(1, nil) c.get_inventory(defines.inventory.chest).clear() end end \
        storage.keep_busy[storage.who] = nil rcon.print('{}')").await?;
    let turned = async |status: &str| {
        server
            .until("the hand-fed goal to turn", 600.0, async || {
                Ok(
                    (of(&modj(server, LEDGER).await?, &hand(0))["status"] == json!(status))
                        .then_some(()),
                )
            })
            .await
    };
    // (Keep-busy on when the block gives the item back, so that the goal runs; then off, so that nothing else moves.)
    modj(
        server,
        "storage.keep_busy[storage.who] = true rcon.print('{}')",
    )
    .await?;
    turned("ACTIVE").await?;
    println!("  run dry: {}", modl(server, "rcon.print(tostring(mod('goals').get(storage.who, mod('block_build').get(storage.block).goal_id).hung.short))").await?.trim());
    modj(server, "storage.feed.set_infinity_container_filter(1, {name = 'copper-plate', count = 100, mode = 'at-least', index = 1}) rcon.print('{}')").await?;
    turned("PAUSED").await?;
    modj(
        server,
        "storage.keep_busy[storage.who] = nil rcon.print('{}')",
    )
    .await?;
    // The labs get the block's packs from its chest: its machines stopped, so the chest can only empty.
    later(server, 3600).await?;
    let in_chest = "rcon.print(helpers.table_to_json({n = storage.chest.get_item_count('automation-science-pack')}))";
    modj(server, "for _, t in ipairs(mod('block_build').get(storage.block).todo) do if t.recipe then game.surfaces[1].find_entity(t.name, t.position).disabled_by_script = true end end \
        local s, f = game.surfaces[1], game.forces.player s.create_entity{name = 'electric-energy-interface', position = {8, -34}, force = f} \
        s.create_entity{name = 'small-electric-pole', position = {5.5, -34.5}, force = f} storage.lab = s.create_entity{name = 'lab', position = {3.5, -34.5}, force = f} \
        mod('built').add(storage.engineers[storage.who], storage.lab) f.add_research('gun-turret') rcon.print('{}')").await?;
    later(server, 3600).await?;
    // (The hand-fed goal left packs in its own chest beside it, which may as well be the nearer one, and in the pack, which comes
    // first (a trip of its takes from every chest that holds some and inserts fifty): both emptied.)
    modj(server, "for _, c in ipairs(game.surfaces[1].find_entities_filtered{type = 'container'}) do if c ~= storage.chest then c.remove_item{name = 'automation-science-pack', count = 100000} end end storage.engineers[storage.who].entity.remove_item{name = 'automation-science-pack', count = 100000} rcon.print('{}')").await?;
    let before = modj(server, in_chest).await?["n"].as_i64().unwrap_or(0);
    check!(T, before >= 10, "packs in the block's chest: {before}");
    modj(server, "mod('bridge_chat').set_busy(storage.who, true) storage.engineers[storage.who].auto.past_opening = true rcon.print('{}')").await?;
    server
        .until("the research", 600.0, async || {
            let v = modj(server, "rcon.print(helpers.table_to_json({done = game.forces.player.technologies['gun-turret'].researched}))").await?;
            Ok((v["done"] == json!(true)).then_some(()))
        })
        .await?;
    let after = modj(server, in_chest).await?["n"].as_i64().unwrap_or(0);
    println!("  research done from the block's chest: {before} packs in it, {after} left");
    check!(
        T,
        before - after >= 10,
        "the labs got them from the chest: {before} -> {after}"
    );
    // Cancelled with keep-busy on: what it stood in for is fed again.
    modj(server, "for _, g in ipairs(mod('goals').list(storage.who)) do if g.hung and g.status == 'COMPLETE' then mod('block_build').cancel(g) end end rcon.print('{}')").await?;
    // (It comes back as it was stood in for: fed, or blocked and planned again in its turn.)
    let back = of(&modj(server, LEDGER).await?, &hand(0)).clone();
    let fed = back["superseded"].is_null() && back["status"] != json!("PAUSED");
    check!(T, fed, "the block cancelled: fed again: {back}");
    Ok(())
}
