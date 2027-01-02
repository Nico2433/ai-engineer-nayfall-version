//! A block with wings after it is asked for: a wing that stops when the block is long done, one a player takes a machine out
//! of, robots building it, a cancel half way, and the saves of the mod before wings, a block in each phase that reads a wing now.
use super::super::block_build::{ITEMS, goal, wait};
use super::super::util::modj;
use super::going_up::{UP, complete, half, whole};
use super::reading::SHORT_SAID;
use super::wings::{BEFORE, MILITARY, ask, military, stage};
use super::{CASES, RED, T, later, mark, spot};
use crate::harness::Session;
use crate::server::{Server, StartOptions, private_dir, root};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check};
use serde_json::{Value, json};

/// Looked at every game minute (the chest emptied each time) until what it said of the block holds `want`, or 45 minutes.
async fn says(server: &Server, want: &str) -> R<Value> {
    let at = modj(server, SHORT_SAID).await?["tick"]
        .as_i64()
        .unwrap_or(0);
    server
        .until("it to speak", 600.0, async || {
            let v = modj(server, SHORT_SAID).await?;
            let late = v["tick"].as_i64().unwrap_or(0) - at > 45 * 3600;
            Ok((late
                || v["said"].as_array().is_some_and(|l| {
                    l.iter()
                        .any(|t| t.as_str().is_some_and(|t| t.contains(want)))
                }))
            .then_some(v))
        })
        .await
}

const STATE: &str = "local b = mod('block_build').get(storage.block) local g = mod('goals').get(storage.who, storage.goal) local s = game.surfaces[1] \
    local function at(t) local m = s.find_entity(t.name, t.position) return m and m.get_recipe() and m.get_recipe().name == t.recipe or false end \
    rcon.print(helpers.table_to_json({short = g.hung.short and mod('words.init').say(g.hung.short) or '', status = g.status, watch = b.watch and true or false, \
      taken = storage.taken and at(storage.taken) or false, died = storage.died and at(storage.died) or false, belt = storage.belt and s.count_entities_filtered{type = 'transport-belt', position = storage.belt} or 0}))";

/// Long done: a wing's machines switched off are named, once, and nothing else is; running again, nothing is short; one a
/// player takes out stays out and its wing is named, while what was destroyed beside it is built again.
pub(super) async fn stops_later(server: &Server) -> R<()> {
    let case = military(1, -1);
    stage(server, &case).await?;
    ask(server, &case).await?;
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    modj(server, "for _, m in ipairs(game.surfaces[1].find_entities_filtered{type = 'assembling-machine'}) do if m.get_recipe().name == 'grenade' then m.disabled_by_script = true end end rcon.print('{}')").await?;
    let said = says(server, "grenade").await?;
    println!("  {}", said["said"]);
    for _ in 0..8 {
        later(server, 7200).await?;
        modj(server, SHORT_SAID).await?;
    }
    let after = modj(server, SHORT_SAID).await?;
    println!("  {}", after["said"]);
    check!(
        T,
        after["said"].as_array().is_some_and(|l| l.len() == 1
            && l[0].as_str().is_some_and(|t| t
                .contains("the block's own grenade machines give 0.00/s of")
                && !t.contains(" line"))),
        "the wing that stands is named, once: {after}"
    );
    modj(server, "for _, m in ipairs(game.surfaces[1].find_entities_filtered{type = 'assembling-machine'}) do m.disabled_by_script = false end rcon.print('{}')").await?;
    for _ in 0..9 {
        later(server, 7200).await?;
        modj(server, SHORT_SAID).await?;
    }
    let well = modj(server, STATE).await?;
    check!(
        T,
        well["short"] == json!("") && well["watch"] == json!(true),
        "running again, nothing is short: {well}"
    );
    modj(server, "local b = mod('block_build').get(storage.block) local s = game.surfaces[1] \
        for _, t in ipairs(b.todo) do if t.recipe == 'piercing-rounds-magazine' then storage.taken = storage.taken or t elseif t.recipe == 'grenade' then storage.died = storage.died or t end end \
        local w = b.block.wings[2] storage.belt = mod('frame').at(b.site.m, b.site.o, w.x + 0.5, w.y + 0.5) \
        s.find_entity(storage.died.name, storage.died.position).die() s.find_entities_filtered{type = 'transport-belt', position = storage.belt}[1].die() \
        local m = s.find_entity(storage.taken.name, storage.taken.position) mod('parts').taken(m.unit_number) m.destroy() rcon.print('{}')").await?;
    let said = says(server, "piercing-rounds-magazine").await?;
    let got = modj(server, STATE).await?;
    println!("  {}\n  {got}", said["said"]);
    check!(
        T,
        said["said"]
            .to_string()
            .contains("own piercing-rounds-magazine machines give 0.00/s of")
            && got["taken"] == json!(false)
            && got["died"] == json!(true)
            && got["belt"] == json!(1)
            && got["status"] == json!("COMPLETE"),
        "taken out it stays out and its wing is named; the rest is built again: {got} {said}"
    );
    let id = modj(
        server,
        "rcon.print(helpers.table_to_json({id = storage.goal}))",
    )
    .await?["id"]
        .clone();
    goal(server, json!({"action": "resume", "id": id})).await?;
    server
        .until("the taken machine on resume", 200.0, async || {
            Ok((modj(server, STATE).await?["taken"] == json!(true)).then_some(()))
        })
        .await
}

/// Robots build it with the engineer; cancelled half way every ghost goes and the lines are whole; asked again it is finished.
pub(super) async fn by_robots(server: &Server) -> R<()> {
    let case = military(1, -1);
    stage(server, &case).await?;
    let (x, y) = spot(&case, 24.0, 26.0 * case.side as f64);
    modj(server, &format!("local s, f = game.surfaces[1], game.forces.player local function make(name, x, y) return s.create_entity{{name = name, position = {{x, y}}, force = f}} end \
        make('electric-energy-interface', {x} + 6, {y}) make('medium-electric-pole', {x} + 3.5, {y} + 0.5) make('roboport', {x}, {y}).insert{{name = 'construction-robot', count = 30}} \
        storage.depot = make('passive-provider-chest', {x} - 3.5, {y} + 0.5) for n, k in pairs({{['transport-belt'] = 600, inserter = 100, ['long-handed-inserter'] = 50, \
          ['assembling-machine-1'] = 20, ['small-electric-pole'] = 50, ['wooden-chest'] = 4}}) do storage.depot.insert{{name = n, count = k}} end rcon.print('{{}}')")).await?;
    const DEPOT: &str = "local c = storage.depot local out = {belts = c.get_item_count('transport-belt'), machines = c.get_item_count('assembling-machine-1')} rcon.print(helpers.table_to_json(out))";
    later(server, 600).await?;
    let id = ask(server, &case).await?;
    half(server).await?;
    goal(server, json!({"action": "cancel", "id": id})).await?;
    let at = modj(server, UP).await?;
    later(server, 900).await?;
    let left = modj(server, UP).await?;
    let splitters = modj(server, "rcon.print(helpers.table_to_json({n = game.surfaces[1].count_entities_filtered{type = 'splitter'}}))").await?;
    println!(
        "  cancelled: {at}, later {left}, {}",
        modj(server, DEPOT).await?
    );
    check!(
        T,
        left["ghosts"] == json!(0) && splitters["n"] == json!(0),
        "cancelled half way: {left} {splitters}"
    );
    // (What a cancel leaves standing stays: picked up here, or so wide a block finds no other place on a line this short.)
    modj(server, "local b = mod('block_build').get(storage.block) for _, t in ipairs(b.todo) do local e = game.surfaces[1].find_entity(t.name, t.position) if e then e.destroy() end end rcon.print('{}')").await?;
    modj(server, ITEMS).await?;
    ask(server, &case).await?;
    whole(server).await?;
    complete(server).await?;
    let used = modj(server, DEPOT).await?;
    println!("  whole, the robots' chest: {used}");
    check!(
        T,
        used["belts"].as_i64() < Some(600) && used["machines"].as_i64() < Some(20),
        "robots built some of it: {used}"
    );
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    let told = modj(server, STATE).await?;
    check!(T, told["short"] == json!(""), "and it runs: {told}");
    Ok(())
}

/// Blocks of the mod before wings in four phases: one being measured, one in the middle of its drawing (which ends refused
/// for its parts), one about to be planned; and, in another save, the first one done and watched.
pub(super) async fn phases(s: &Session) -> R<()> {
    let old = || {
        crate::suites::migration::old_mod_dir(
            &root(),
            &private_dir(&[".local", "old-mod"])?,
            BEFORE,
        )
    };
    let (early, late) = (
        OwnSave::new("block-wings-early")?,
        OwnSave::new("block-wings-late")?,
    );
    let mut o = StartOptions::port(ports::BLOCK_BUS);
    o.mod_dir = Some(old()?);
    s.server(o, async |server: &Server| {
        let case = military(1, 1);
        stage(server, &case).await?;
        let (x, y) = mark(&case);
        let asked = async |item: &str, along: f64, name: &str| {
            let added = goal(server, json!({"item": item, "x": x + along, "y": y, "per_minute": 12})).await?;
            modj(server, &format!("storage.{name} = mod('goals').get(storage.who, {id}).hung.block storage.{name}_goal = {id} rcon.print('{{}}')", id = added["id"])).await
        };
        let phase = async |name: &str, want: &str, and: &str| {
            server
                .until(&format!("{name} at {want}"), 400.0, async || {
                    let v = modj(server, &format!("local b = mod('block_build').get(storage.{name}) rcon.print(helpers.table_to_json({{phase = b.phase, why = b.why, there = ({and}) and true or false}}))")).await?;
                    Ok((v["phase"] == json!(want) && v["there"] == json!(true)).then_some(()))
                })
                .await
        };
        asked(CASES[0].goal, 0.0, "first").await?;
        phase("first", "measure", "b.sample").await?;
        // (Its look put off until the others are where they are saved.)
        modj(server, "local s = mod('block_build').get(storage.first).sample s.tick, s.next = s.tick + 10000000, s.next + 10000000 rcon.print('{}')").await?;
        modj(server, "local S = mod('block_shape') local step, n = S.step, 0 S.step = function(x) if n >= 6 then return false end n = n + 1 return step(x) end rcon.print('{}')").await?;
        asked(MILITARY, 30.0, "second").await?;
        phase("second", "shape", "b.shape and b.shape.index").await?;
        modj(server, "mod('job.supply').look_over = function() end rcon.print('{}')").await?;
        asked(RED, -30.0, "third").await?;
        phase("third", "plan", "b.found").await?;
        modj(server, "mod('block_build').get(storage.first).sample = nil game.speed = 1 rcon.print('{}')").await?;
        phase("first", "measure", "b.sample").await?;
        server.keep_save(&early).await?;
        modj(server, "game.speed = 30 rcon.print('{}')").await?;
        phase("first", "done", "b.watch and b.watch.tick").await?;
        server.keep_save(&late).await
    })
    .await?;
    let mut o = StartOptions::port(ports::BLOCK_BUS);
    o.save = Some(early.to_path_buf());
    o.mod_version = Some("99.0.0".into());
    s.server(o, async |server: &Server| {
        modj(server, ITEMS).await?;
        modj(server, "local e = storage.engineers[storage.who].entity for n, k in pairs({['transport-belt'] = 600, splitter = 14, ['underground-belt'] = 80, ['assembling-machine-1'] = 30, inserter = 100}) do e.insert{name = n, count = k} end game.speed = 30 rcon.print('{}')").await?;
        let at = modj(server, "local B, o = mod('block_build'), {} for _, n in ipairs({'first', 'second', 'third'}) do o[n] = B.get(storage[n]).phase end rcon.print(helpers.table_to_json(o))").await?;
        println!("  loaded: {at}");
        for (name, wings) in [("first", 0), ("second", 1), ("third", 0)] {
            modj(server, &format!("storage.block, storage.goal = storage.{name}, storage.{name}_goal rcon.print('{{}}')")).await?;
            wait(server, name, |s| s["phase"] == json!("done")).await?;
            let got = modj(server, "local b = mod('block_build').get(storage.block) local g = mod('goals').get(storage.who, storage.goal) rcon.print(helpers.table_to_json({status = g.status, reason = g.reason, wings = #(b.block.wings or {}), short = b.short}))").await?;
            println!("  {name}: {got}");
            check!(
                T,
                got["status"] == json!("COMPLETE") && got["wings"].as_i64() >= Some(wings),
                "{name}, from the phase it was saved in to its end: {got}"
            );
        }
        Ok(())
    })
    .await?;
    let mut o = StartOptions::port(ports::BLOCK_BUS);
    o.save = Some(late.to_path_buf());
    o.mod_version = Some("99.0.0".into());
    s.server(o, async |server: &Server| {
        modj(server, "storage.block, storage.goal = storage.first, storage.first_goal game.speed = 30 rcon.print('{}')").await?;
        let was = modj(server, "local w = mod('block_build').get(storage.block).watch rcon.print(helpers.table_to_json({tick = w.tick, used = w.used ~= nil}))").await?;
        // (Its copper gone: the watch of a block that has no wing names the line, as before.)
        modj(server, "for _, e in ipairs(game.surfaces[1].find_entities_filtered{type = 'infinity-container'}) do local f = e.get_infinity_container_filter(1) if f and f.name == 'copper-plate' then e.destroy() end end rcon.print('{}')").await?;
        let said = says(server, "copper-plate").await?;
        let got = modj(server, STATE).await?;
        println!("  watched since before ({was}): {}\n  {got}", said["said"]);
        check!(
            T,
            said["said"].to_string().contains("copper-plate") && got["watch"] == json!(true),
            "watched on, and its line named: {got} {said}"
        );
        Ok(())
    })
    .await
}
