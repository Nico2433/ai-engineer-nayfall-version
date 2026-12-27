//! `on_configuration_changed` on a save that has had it, in the middle of work: it runs with every new build (the migration named
//! after the mod's files, engineer-core's stamp.rs), so it may change nothing of what is under way. `CASE=again` runs only this.
//!
//! One engineer walks a queued task with a goal running, one is on its way to clear a nest, one is crafting what takes a battery out of the
//! grid of the armor it wears, with its gun slots empty. Saved paused, loaded under another version: each record, ledger, queue and inventory reads the
//! same, no pistol is handed to the empty gun slots, and the craft then ends.
use super::super::util::{FLAT, LUA_OBJ, PRELUDE, errors_in};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check};
use std::cell::RefCell;

const CASE: &str = "migration/again";

const WORK: &str = concat!(
    "local ok, why = pcall(function() ",
    "local s, f = game.surfaces[1], game.forces.player ",
    "for i = 0, 7 do for j = 0, 7 do s.create_entity{name = 'iron-ore', position = {-30.5 + i, -40.5 + j}, amount = 5000} end end ",
    "local e = storage.engineers[3].entity e.get_inventory(defines.inventory.character_guns).clear() ",
    "e.get_inventory(defines.inventory.character_ammo).clear() f.recipes['battery-mk2-equipment'].enabled = true ",
    "local armor = e.get_inventory(defines.inventory.character_armor) armor[1].set_stack{name = 'modular-armor'} ",
    "armor[1].grid.put{name = 'battery-equipment'} ",
    "for _, i in ipairs(prototypes.recipe['battery-mk2-equipment'].ingredients) do ",
    "local n = i.amount - (i.name == 'battery-equipment' and 1 or 0) if n > 0 then e.insert{name = i.name, count = n} end end ",
    "s.create_entity{name = 'biter-spawner', position = {-70, 40}, force = 'enemy'} ",
    "local g = storage.engineers[5].entity g.insert{name = 'gun-turret', count = 20} g.insert{name = 'firearm-magazine', count = 200} ",
    "local t = mod('tools') local out = {} ",
    "out[1] = t.run(3, 'craft', {recipe = 'battery-mk2-equipment', count = 1, worn = true}) ",
    "out[2] = t.run(0, 'goal', {item = 'iron-gear-wheel', per_minute = 10}) ",
    "out[3] = t.run(0, 'queue', {action = 'add', tool = 'walk_to', args = {x = 70, y = 70}, title = 'far'}) ",
    "out[4] = t.run(5, 'clear', {x = -70, y = 40, radius = 16}) ",
    "rcon.print(helpers.table_to_json(out)) end) ",
    // (A tool's refusal is a table: raised out of a command it takes the game down with it.)
    "if not ok then rcon.print('raised ' .. serpent.line(why)) end",
);

const UNDER_WAY: &str = concat!(
    "local e = storage.engineers ",
    "rcon.print(tostring(e[3].swap ~= nil and e[3].entity.crafting_queue_size > 0 and e[0].job ~= nil and e[5].job ~= nil ",
    "))",
);

/// What is drawn or asked again at every change of the mods is left out: the labels, whether the fixed opening can be built, a
/// goal's parts to be looked at again, and the still empty list of an engineer's own
/// poles and pipes, which the adoption makes.
const SNAP: &str = concat!(
    "local skip = {label = true, marker = true, marker_name = true, opening = true, parts_checked = true} ",
    "local function san(x, d) if type(x) == 'userdata' then return obj(x) end if type(x) ~= 'table' then return x end ",
    "if d > 12 then return '...' end local o = {} for k, v in pairs(x) do ",
    "if not (skip[k] or k == 'works' and type(v) == 'table' and v.parts and not next(v.parts)) then o[k] = san(v, d + 1) end end return o end ",
    "local function line(name, v) rcon.print(name .. '\\t' .. serpent.line(san(v, 0), {comment = false, sortkeys = true})) end ",
    "for _, id in ipairs({0, 3, 5}) do local rec = storage.engineers[id] local e = rec.entity ",
    "line('engineer ' .. id, rec) line('goals ' .. id, storage.goals[id]) line('queue ' .. id, (storage.tasks or {})[id]) ",
    "for _, inv in ipairs({'character_main', 'character_guns', 'character_ammo', 'character_armor'}) do ",
    "line(inv .. ' ' .. id, e.get_inventory(defines.inventory[inv]).get_contents()) end ",
    "line('crafting ' .. id, e.crafting_queue) end line('keep_busy', storage.keep_busy)",
);

const OLD_SIEGE: &str = concat!(
    "game.tick_paused = true local rec = storage.engineers[5] local e = rec.entity ",
    "e.get_inventory(defines.inventory.character_armor).clear() e.health = e.max_health e.insert{name = 'firearm-magazine', count = 10} ",
    "rec.job = {kind = 'clear', stage = 'siege_fire', describe = 'clearing with siege', plan = {method = 'siege', gun = 1, gun_name = 'submachine-gun', ",
    "ammo = 'firearm-magazine', range = 18, turret = 'gun-turret', tammo = 'firearm-magazine', n = 2, each = 10, seconds = 60, rounds = 90, reach = 25, depth = 1}} ",
    "mod('engineer_migrate').migrate() mod('engineer_migrate').migrate() local p = rec.job.plan ",
    "local ok, why = pcall(function() mod('engineer').reserved(rec) assert(p.mags == 0, 'mags ' .. tostring(p.mags)) ",
    "assert(p.rate > 0 and p.mult > 0, 'rate ' .. tostring(p.rate) .. ' mult ' .. tostring(p.mult)) end) ",
    "rec.job = nil game.tick_paused = false rcon.print(ok and 'ok' or why)",
);

async fn lua(server: &Server, code: &str) -> R<String> {
    Ok(server
        .mod_lua(&format!("{PRELUDE} {code}"))
        .await?
        .trim()
        .to_string())
}

fn no_errors(server: &Server) -> R<()> {
    let errors = errors_in(&server.log());
    check!(CASE, errors.is_empty(), "no script error: {errors:?}");
    Ok(())
}

pub(super) async fn run(s: &Session) -> R<()> {
    let save = OwnSave::new("migration-again")?;
    let before = RefCell::new(String::new());
    s.server(StartOptions::port(ports::MIGRATION), async |server: &Server| {
        let a = server.game("mig-a");
        server.lua("rcon.print(1)").await?;
        server.lua(FLAT).await?;
        a.test_spawn(Some((0.0, 0.0)), None, Some(0)).await?;
        a.test_engineer(0, 3, Some("Beta"), Some((20.0, 0.0))).await?;
        a.test_engineer(0, 5, Some("Gamma"), Some((-20.0, 0.0))).await?;
        // (A new game's jobs wait for the prototypes to warm, longer than the craft takes.)
        server
            .until("the jobs to start", 60.0, async || {
                let warm = lua(server, "rcon.print(tostring(game.tick >= (storage.jobs_from or 0)))").await?;
                Ok((warm == "true").then_some(()))
            })
            .await?;
        let started = lua(server, WORK).await?;
        check!(CASE, !started.starts_with("raised"), "the work started: {started}");
        let under = server
            .until("all of the work to be under way", 60.0, async || {
                no_errors(server)?;
                let under = lua(server, UNDER_WAY).await? == "true";
                if under {
                    server.lua("game.tick_paused = true").await?;
                }
                Ok(under.then_some(()))
            })
            .await;
        if let Err(e) = under {
            let now = lua(
                server,
                "local e = storage.engineers rcon.print(serpent.line({swap = e[3].swap, craft = e[3].entity.crafting_queue_size, walk = e[0].job and e[0].job.describe, clear = e[5].job and e[5].job.describe, warm = storage.jobs_from, tick = game.tick}))",
            )
            .await?;
            return Err(format!("{e}: {now}"));
        }
        *before.borrow_mut() = lua(server, &format!("{LUA_OBJ}{SNAP}")).await?;
        server.keep_save(&save).await
    })
    .await?;
    let mut o = StartOptions::port(ports::MIGRATION_2);
    o.save = Some(save.to_path_buf());
    o.mod_version = Some("0.3.99".into());
    s.server(o, async |server: &Server| {
        server.lua("rcon.print(1)").await?;
        // (The handler puts the jobs off while the prototypes warm: the sign that it ran.)
        let ran = lua(server, "rcon.print(tostring(storage.jobs_from > game.tick))").await?;
        check!(CASE, ran == "true", "on_configuration_changed ran: {ran}");
        let after = lua(server, &format!("{LUA_OBJ}{SNAP}")).await?;
        let before = before.borrow().clone();
        for (was, is) in before.lines().zip(after.lines()) {
            check!(CASE, was == is, "changed by the load:\nwas {was}\nis  {is}");
        }
        check!(CASE, before.lines().count() == after.lines().count(), "the same parts");
        server.lua("game.tick_paused = false game.speed = 10").await?;
        server
            .until("the craft that took the battery off to end", 120.0, async || {
                no_errors(server)?;
                let done = lua(
                    server,
                    "local r = storage.engineers[3] rcon.print(tostring(r.swap == nil and r.entity.get_item_count('battery-mk2-equipment') + r.entity.grid.count('battery-mk2-equipment') == 1))",
                )
                .await?;
                Ok((done == "true").then_some(()))
            })
            .await?;
        // A siege under way from 0.2.79: its plan as that release wrote it, none of the figures a plan carries now.
        let mended = lua(server, OLD_SIEGE).await?;
        check!(CASE, mended == "ok", "a 0.2.79 siege goes on: {mended}");
        no_errors(server)
    })
    .await
}
