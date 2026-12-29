//! Keep-busy's turrets where the firearm magazine isn't their ammo (Krastorio 2 makes it pistol ammo): the upkeep loads what
//! they take, turrets put up after an attack get it, and an action failing the same way again and again is set aside.

use super::util::modl;
use crate::harness::with_session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::json;

pub async fn run() -> R<()> {
    with_session("turret-ammo", async |s| {
        let mut o = StartOptions::port(ports::TRAVEL);
        o.fixture_mods.push(pistol_magazine_mod());
        s.server(o, async |server: &Server| cases(server).await)
            .await
    })
    .await
}

/// The firearm magazine becomes pistol ammo; the turret's ammo is another magazine.
fn pistol_magazine_mod() -> (String, Vec<(String, String)>) {
    let info = json!({"name": "t110", "version": "0.0.1", "title": "t110", "author": "test", "factorio_version": "2.1"});
    let data = "local f = data.raw.ammo['firearm-magazine'] local r = table.deepcopy(f) r.name = 't110-rifle-magazine' \
                data:extend{{type = 'ammo-category', name = 't110-pistol'}, r} f.ammo_category = 't110-pistol' \
                local w = table.deepcopy(r) w.name = 't110-weak-magazine' w.ammo_type = {action = {type = 'direct', action_delivery = {type = 'instant', target_effects = {type = 'damage', damage = {amount = 1, type = 'physical'}}}}} data:extend{w} \
                local c = table.deepcopy(data.raw.recipe['firearm-magazine']) c.name = 't110-rifle-magazine' c.enabled = true \
                c.results = {{type = 'item', name = 't110-rifle-magazine', amount = 1}} data:extend{c}";
    (
        "t110".into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), data.into()),
        ],
    )
}

async fn wait_for(server: &Server, what: &str, code: &str) -> R<()> {
    server
        .until(what, 60.0, async || {
            Ok((modl(server, code).await?.trim() == "true").then_some(()))
        })
        .await
}

async fn cases(server: &Server) -> R<()> {
    server.mod_lua("rcon.print(1)").await?;
    server.mod_lua("local s = game.surfaces.nauvis s.peaceful_mode = true game.forces.player.research_all_technologies() s.request_to_generate_chunks({0,0}, 5) s.force_generate_chunk_requests() \
        local t = {} for x = -100, 100 do for y = -60, 60 do t[#t+1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) game.speed = 10 rcon.print(1)").await?;
    server
        .game("turret-ammo")
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;

    // 1. Two empty turrets of its own, both kinds of magazine held: keep-busy's engineer loads the turrets' own.
    modl(server, "local rec = storage.engineers[0] local e = rec.entity local s = e.surface \
        for _, x in pairs(s.find_entities_filtered{area = {{-100, -60}, {100, 60}}}) do if x ~= e then x.destroy() end end \
        e.teleport({0, 0}) e.insert{name = 'firearm-magazine', count = 40} e.insert{name = 't110-rifle-magazine', count = 70} storage.t = {} \
        for i = 1, 2 do storage.t[i] = s.create_entity{name = 'gun-turret', position = {4 + 3 * i, 0}, force = e.force} mod('built').add(rec, storage.t[i]) end \
        mod('bridge_chat').set_busy(0, true) rcon.print(1)").await?;
    wait_for(server, "the turrets loaded", "rcon.print(tostring(storage.t[1].get_item_count('t110-rifle-magazine') >= 10 and storage.t[2].get_item_count('t110-rifle-magazine') >= 10))").await?;
    println!("turrets loaded with their own ammo");

    // 1b. A turret low on a weaker kind (its one slot): the old comes out into the pack and the better one goes in. (Of the 70
    // rounds the two turrets took 50; of the 20 left the engineer's own pistol keeps 5, so there are 15 for this one.)
    modl(server, "local t = storage.t[1] t.clear_items_inside() t.insert{name = 't110-weak-magazine', count = 4} rcon.print(1)").await?;
    wait_for(server, "the weaker kind swapped out", "rcon.print(tostring(storage.t[1].get_item_count('t110-rifle-magazine') >= 10 and storage.t[1].get_item_count('t110-weak-magazine') == 0 and storage.engineers[0].entity.get_item_count('t110-weak-magazine') == 4))").await?;
    let gun = modl(server, "rcon.print(storage.engineers[0].entity.get_inventory(defines.inventory.character_ammo)[1].count)").await?;
    check!(
        "turret-ammo",
        gun.trim() == "5",
        "the gun keeps its five rounds: {gun}"
    );
    println!("weaker ammo swapped out");

    // 1c. A few of each kind, in the turret and in the pack: what is worth more stays in (they were swapped back and forth for ever).
    modl(server, "local rec = storage.engineers[0] local e = rec.entity if rec.job then mod('jobs').cancel(rec) end mod('bridge_chat').set_busy(0, false) e.clear_items_inside() \
        storage.t[2].insert{name = 't110-rifle-magazine', count = 25} local t = storage.t[1] t.clear_items_inside() t.insert{name = 't110-weak-magazine', count = 4} \
        e.insert{name = 't110-rifle-magazine', count = 3} storage.swaps = {n = 0, last = 't110-weak-magazine'} rcon.print(1)").await?;
    let started = std::time::Instant::now();
    while started.elapsed().as_secs() < 8 {
        modl(server, "local i = storage.t[1].get_inventory(defines.inventory.turret_ammo)[1] local n = i.valid_for_read and i.name or storage.swaps.last \
            if n ~= storage.swaps.last then storage.swaps.n, storage.swaps.last = storage.swaps.n + 1, n end rcon.print(1)").await?;
    }
    let swaps = modl(server, "rcon.print(storage.swaps.n .. ' ' .. storage.swaps.last .. ' ' .. storage.t[1].get_item_count(storage.swaps.last))").await?;
    println!("a few of each kind: {}", swaps.trim());
    check!(
        "turret-ammo",
        swaps.trim() == "1 t110-rifle-magazine 3",
        "one swap, to the better kind: {swaps}"
    );
    modl(server, "storage.engineers[0].entity.insert{name = 't110-rifle-magazine', count = 60} mod('bridge_chat').set_busy(0, true) rcon.print(1)").await?;

    // 2. Biters destroyed something: the two turrets put up there get the same.
    modl(server, "local rec = storage.engineers[0] rec.entity.insert{name = 'gun-turret', count = 2} rec.entity.insert{name = 't110-rifle-magazine', count = 50} \
        mod('guard_places').lost({valid = true, type = 'furnace', force = rec.entity.force, surface = rec.entity.surface, position = {x = 50, y = 20}}) rcon.print(1)").await?;
    wait_for(server, "turrets where attacked", "local n = 0 for _, t in pairs(game.surfaces.nauvis.find_entities_filtered{name = 'gun-turret', position = {50, 20}, radius = 15}) do \
        if t.get_item_count('t110-rifle-magazine') > 0 then n = n + 1 end end rcon.print(tostring(n == 2))").await?;
    println!("turrets put up where attacked, loaded");

    // 2b. One of the two dies and the other still stands there: it is put back.
    modl(server, "local rec = storage.engineers[0] rec.entity.insert{name = 'gun-turret', count = 1} rec.entity.insert{name = 't110-rifle-magazine', count = 30} \
        local s = game.surfaces.nauvis local biter = s.create_entity{name = 'small-biter', position = {58, 24}, force = 'enemy'} \
        s.find_entities_filtered{name = 'gun-turret', position = {50, 20}, radius = 15}[1].die('enemy', biter) if biter.valid then biter.destroy() end rcon.print(1)").await?;
    wait_for(server, "the lost turret put back", "local n = 0 for _, t in pairs(game.surfaces.nauvis.find_entities_filtered{name = 'gun-turret', position = {50, 20}, radius = 15}) do \
        if t.get_item_count('t110-rifle-magazine') > 0 then n = n + 1 end end rcon.print(tostring(n == 2))").await?;
    println!("the lost turret was put back");

    // 2c. Attacked while its hands are on a long craft for growth: the turrets don't wait behind it.
    modl(server, "local rec = storage.engineers[0] local e = rec.entity mod('jobs').cancel(rec) mod('crafts').cancel(rec) e.get_main_inventory().clear() \
        e.force.recipes['gun-turret'].enabled = true e.insert{name = 'iron-plate', count = 1500} e.insert{name = 'copper-plate', count = 200} e.insert{name = 't110-rifle-magazine', count = 30} \
        mod('crafts').order(rec, {recipe = 'transport-belt', count = 400, by = 'autopilot', quiet = true}) \
        storage.guard = nil mod('guard_places').lost({valid = true, type = 'furnace', force = e.force, surface = e.surface, position = {x = -50, y = 20}}) rcon.print(1)").await?;
    wait_for(server, "turrets while a long craft runs", "local n = 0 for _, t in pairs(game.surfaces.nauvis.find_entities_filtered{name = 'gun-turret', position = {-50, 20}, radius = 15}) do \
        if t.get_item_count('t110-rifle-magazine') > 0 then n = n + 1 end end rcon.print(tostring(n == 2))").await?;
    let belts = modl(
        server,
        "local rec = storage.engineers[0] rcon.print(mod('crafts').queued(rec, 'transport-belt'))",
    )
    .await?;
    check!(
        "turret-ammo",
        belts.trim().parse::<f64>().unwrap_or(0.0) > 0.0,
        "up before the growth craft was done, which goes on: {belts} belts still to come"
    );
    modl(server, "local rec = storage.engineers[0] mod('jobs').cancel(rec) local e = rec.entity while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = 100000} end rec.crafts = nil storage.guard = nil rcon.print(1)").await?;
    println!("turrets didn't wait behind a growth craft");

    // 2d. Six spots bitten and turrets for one: the one that has waited longest gets them.
    // (Magazines for the turrets standing too: the upkeep may load those first, and there is no iron to make more from.)
    const BITE: &str = "local rec = storage.engineers[0] local e = rec.entity \
        local function bite(x) mod('guard_places').lost({valid = true, type = 'furnace', force = e.force, surface = e.surface, position = {x = x, y = 60}}) end ";
    modl(server, &format!("{BITE} mod('jobs').cancel(rec) e.get_main_inventory().clear() storage.guard = nil \
        e.insert{{name = 'gun-turret', count = 2}} e.insert{{name = 't110-rifle-magazine', count = 400}} bite(-60) rcon.print(1)")).await?;
    modl(
        server,
        &format!("{BITE} for i = 1, 5 do bite(-60 + 40 * i) end rcon.print(1)"),
    )
    .await?;
    wait_for(server, "turrets at the older spot first", "local function n(x) local k = 0 for _, t in pairs(game.surfaces.nauvis.find_entities_filtered{name = 'gun-turret', position = {x, 60}, radius = 9}) do k = k + 1 end return k end \
        local newer = 0 for i = 1, 5 do newer = newer + n(-60 + 40 * i) end if newer > 0 then error('a newer spot got turrets first') end rcon.print(tostring(n(-60) == 2))").await?;
    println!("the spot that waited longer got its turrets first");
    modl(server, "local rec = storage.engineers[0] mod('jobs').cancel(rec) storage.guard = nil rcon.print(1)").await?;

    // 3. Any action failing the same way three times (numbers aside) isn't chosen again: each round longer, an essential one
    // never longer than 5 minutes, and forgotten once it works.
    let aside = modl(server, "local rec = storage.engineers[0] mod('bridge_chat').set_busy(0, false) local A, C = mod('autopilot'), mod('autopilot_core') \
        local function fail3(what, info) local open = {} for i = 1, 3 do A.finished(rec, {auto = info, describe = what}, false, 'Step ' .. i .. ' of 3 failed: will not take it') \
          open[#open + 1] = tostring(C.open(rec, {describe = what}) ~= nil) end return table.concat(open, ' ') end \
        local function wait(what) local x = rec.auto.aside[what] return x and math.floor((x.till - game.tick) / 3600) end \
        local out = {fail3('loading 2 things', {})} out[#out + 1] = wait('loading # things') \
        rec.auto.aside['loading # things'].till = game.tick fail3('loading 5 things', {}) out[#out + 1] = wait('loading # things') \
        fail3('refueling machines', {upkeep = game.tick}) rec.auto.aside['refueling machines'].till = game.tick fail3('refueling machines', {upkeep = game.tick}) out[#out + 1] = wait('refueling machines') \
        A.finished(rec, {auto = {}, describe = 'loading 9 things'}, true) out[#out + 1] = tostring(rec.auto.aside['loading # things']) \
        rcon.print(table.concat(out, ' / '))").await?;
    println!("set aside: {}", aside.trim());
    check!(
        "turret-ammo",
        aside.trim() == "true true false / 5 / 10 / 5 / nil",
        "set aside at the third failure, longer each round, essential ones 5 minutes, forgotten once it works: {aside}"
    );

    own_gun(server).await?;
    labs_first(server).await?;
    Ok(())
}

/// Pollution nearing a nest (stood in for): rounds for its own gun are gathered up to what the group to come takes, no more and no better.
async fn own_gun(server: &Server) -> R<()> {
    // `kinds`: the group to come. What it does, and what is being crafted.
    let ask = async |pack: &str, foes: &str| {
        // (What the engineer began by itself between two commands goes first: only what this look asks for is counted.)
        modl(server, &format!("local rec = storage.engineers[0] local e = rec.entity mod('jobs').cancel(rec) while e.crafting_queue_size > 0 do e.cancel_crafting{{index = 1, count = 1000}} end \
            e.clear_items_inside() rec.auto.gun_smelting_till, rec.auto.gun_crafting_till = nil, nil \
            local P, X, T = mod('pollution'), mod('defense_expect'), mod('threat') local keep, wave = P.threatened, X.wave {pack} \
            local mult = T.shot_stats(e.force, mod('gun_proto').attack(e.get_inventory(defines.inventory.character_guns)[1].prototype), 't110-rifle-magazine').mult \
            P.threatened = function() return true, {{}} end X.wave = function() return {{entries = {{{foes}}}}} end rec.auto.ammo_waits = nil \
            local D, out = mod('autopilot_defend'), {{}} for i = 1, 2 do local a = D.gun_ammo(rec, mod('autopilot').survey(rec)) out[i] = tostring(a and a.describe) end \
            P.threatened, X.wave = keep, wave local q = {{}} for _, c in ipairs(e.crafting_queue or {{}}) do if prototypes.item[c.recipe] and prototypes.item[c.recipe].type == 'ammo' then q[#q + 1] = c.recipe .. ' ' .. c.count end end \
            while e.crafting_queue_size > 0 do e.cancel_crafting{{index = 1, count = 1000}} end rcon.print(table.concat(out, ' | ') .. ' | ' .. table.concat(q, ', '))"))
        .await
    };
    const GUN: &str = "e.insert{name = 'submachine-gun', count = 1} e.insert{name = 'iron-plate', count = 600} e.insert{name = 'copper-plate', count = 200}";
    const SMALL: &str = "{name = 'small-biter', health = 15, weight = 8, resist = {}}";
    let none = ask(GUN, SMALL).await?;
    println!("own gun, no rounds: {}", none.trim());
    check!(
        "turret-ammo/gun",
        none.contains("t110-rifle-magazine 10") || none.contains("firearm-magazine 10"),
        "a plain magazine is made, no steel asked for: {none}"
    );
    let plenty = ask(&format!("{GUN} e.insert{{name = 't110-rifle-magazine', count = 30}} e.insert{{name = 'steel-plate', count = 50}}"), SMALL).await?;
    println!("own gun, thirty plain rounds: {}", plenty.trim());
    check_eq!(
        "turret-ammo/gun",
        plenty.trim(),
        "nil | nil |",
        "plain rounds that do are enough: better ones aren't made before the labs' packs"
    );
    // The plates carried are set aside for a build, and something destroyed is to be put back first: made on the way all the same.
    let aside = modl(
        server,
        "local rec = storage.engineers[0] local e = rec.entity mod('jobs').cancel(rec) e.clear_items_inside() e.insert{name = 'submachine-gun', count = 1} e.insert{name = 'iron-plate', count = 100} \
        rec.crafts = {build = {best = 100, items = {['iron-plate'] = 100}, key = 'transport-belt', label = 'x', list = {{'transport-belt', 90}}, till = game.tick + 3600}} rec.auto.gun_crafting_till = nil \
        local P, X = mod('pollution'), mod('defense_expect') local keep, wave = P.threatened, X.wave \
        P.threatened = function() return true, {} end X.wave = function() return {entries = {{name = 'small-biter', health = 15, weight = 8, resist = {}}}} end rec.auto.ammo_waits = 'something destroyed is to be put back' \
        local ok, err = pcall(mod('autopilot_decide').decide, rec, mod('autopilot').survey(rec), true) P.threatened, X.wave, rec.auto.ammo_waits = keep, wave, nil \
        local n = 0 for _, c in ipairs(e.crafting_queue or {}) do if prototypes.item[c.recipe] and prototypes.item[c.recipe].type == 'ammo' then n = n + c.count end end \
        while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = 1000} end rec.crafts = nil rcon.print(ok and tostring(n) or err)",
    )
    .await?;
    println!("own gun, plates set aside: {}", aside.trim());
    check_eq!(
        "turret-ammo/gun",
        aside.trim(),
        "10",
        "an empty gun is filled from the pack before anything else is done"
    );
    // Plain rounds can't hurt what comes: better ones are needed, their steel smelted while the engineer does something else.
    let hard = ask(
        &format!("{GUN} e.insert{{name = 't110-rifle-magazine', count = 30}} e.insert{{name = 'stone-furnace', count = 1}} e.insert{{name = 'coal', count = 50}}"),
        "{name = 'hard', health = 75, weight = 8, resist = {physical = {decrease = 6.5 * mult, percent = 0}}}",
    )
    .await?;
    println!("own gun, rounds that can't hurt: {}", hard.trim());
    check_eq!(
        "turret-ammo/gun",
        hard.trim(),
        "ammo for my gun: setting the plates smelting for piercing-rounds-magazine | nil |",
        "set going once, not stood at"
    );
    Ok(())
}

/// The base is up, its machines always want something, and nothing is being researched: a technology is picked at once.
async fn labs_first(server: &Server) -> R<()> {
    let picked = modl(server, "local rec = storage.engineers[0] local e = rec.entity local s, f, C = e.surface, e.force, mod('autopilot_core') mod('jobs').cancel(rec) e.clear_items_inside() e.teleport({0, 0}) \
        local function own(t) t.force = 'player' local x = s.create_entity(t) mod('built').add(rec, x) return x end \
        s.create_entity{name = 'electric-energy-interface', position = {-20, -20}, force = 'player'} s.create_entity{name = 'medium-electric-pole', position = {-17, -20}, force = 'player'} \
        own{name = 'lab', position = {-14.5, -20.5}} own{name = 'assembling-machine-1', position = {-14.5, -17.5}, recipe = 'automation-science-pack'} \
        f.technologies['logistics'].researched = false f.cancel_current_research() local st = C.state(rec) st.complete, st.route, st.pick_at, st.aside = true, 'vanilla', nil, nil \
        own{name = 'stone-furnace', position = {6, 6}}.insert{name = 'iron-ore', count = 50} e.insert{name = 'coal', count = 50} e.insert{name = 'automation-science-pack', count = 20} st.upkeep_after = nil \
        local a = mod('autopilot_decide').decide(rec, mod('autopilot').survey(rec), true) rcon.print(tostring(a and a.describe) .. ' | ' .. tostring(f.current_research and f.current_research.name))").await?;
    println!("labs: {}", picked.trim());
    check!(
        "turret-ammo/labs",
        picked.trim().ends_with("| logistics") && !picked.starts_with("nil"),
        "work for the engineer, and a technology for the labs: {picked}"
    );
    // A build step taken up anew (the build order not done with): its own three technologies are researched, so the labs still get one.
    let picked = modl(server, "local rec = storage.engineers[0] local e = rec.entity local f, C = e.force, mod('autopilot_core') mod('jobs').cancel(rec) \
        f.technologies['logistics'].researched = true f.technologies['stone-wall'].researched = false f.cancel_current_research() local st = C.state(rec) st.complete, st.route, st.pick_at, st.aside, st.upkeep_after = false, 'vanilla', nil, nil, nil \
        mod('autopilot_decide').decide(rec, mod('autopilot').survey(rec), true) rcon.print(tostring(st.complete) .. ' | ' .. tostring(f.current_research and f.current_research.name))").await?;
    println!("labs, building: {}", picked.trim());
    check!(
        "turret-ammo/labs-building",
        picked.trim().starts_with("false | ") && !picked.trim().ends_with("| nil"),
        "a build step is pending and the labs still get a technology: {picked}"
    );
    Ok(())
}
