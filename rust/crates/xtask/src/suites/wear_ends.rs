//! How a craft that takes what it wears (crew/gear_swap.lua; game `wear`) ends when something else ends it: death, the
//! engineer removed, a saved game loaded half-way (with the mods it had and without), another planet, its ship; and a worn
//! piece used deep in a longer recipe.
use super::game::wear::{LOOK, WORN, dress};
use super::util::{OwnSave, modj, modl, wait_ticks};
use crate::case::{Selection, select};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};

pub(super) const CASES: &[&str] = &[
    "death", "removed", "loaded", "travel", "deep", "kit", "owner",
];
const T: &str = "wear-ends";

pub async fn run() -> R<()> {
    let asked = select("CASE", CASES)?;
    with_session(T, async |s| {
        // (`owner` alone needs no made-up world.)
        if ["death", "removed", "loaded", "travel", "deep", "kit"]
            .iter()
            .all(|c| !asked.picks(c))
        {
            return owner(s).await;
        }
        let mut o = options();
        o.fixture_mods.push(gone_mod());
        let (mech, gone) = (OwnSave::new("wear-mech")?, OwnSave::new("wear-gone")?);
        s.server(o, async |server: &Server| {
            first(server, &asked, &mech, &gone).await
        })
        .await?;
        if asked.picks("loaded") {
            let mut same = options();
            same.fixture_mods.push(gone_mod());
            same.save = Some(mech.to_path_buf());
            s.server(same, async |server: &Server| loaded_same(server).await)
                .await?;
            let mut without = options();
            without.save = Some(gone.to_path_buf());
            s.server(without, async |server: &Server| {
                loaded_without(server).await
            })
            .await?;
        }
        if asked.names("owner") {
            owner(s).await?;
        }
        Ok(())
    })
    .await
}

/// A real save with its mods, by name only: OWNER_SAVE (a copy) and OWNER_MODS.
async fn owner(s: &Session) -> R<()> {
    let (Some(save), Some(mods)) = (
        std::env::var_os("OWNER_SAVE"),
        std::env::var_os("OWNER_MODS"),
    ) else {
        crate::case::skip("wear-ends owner", "OWNER_SAVE and OWNER_MODS aren't set");
        return Ok(());
    };
    crate::case::ran("owner");
    let mut o = StartOptions::port(ports::WEAR_ENDS);
    o.save = Some(save.into());
    o.mods_from = Some(mods.into());
    o.ready_timeout = Some(std::time::Duration::from_secs(600));
    s.server(o, async |server: &Server| {
        server.lua("rcon.print(1)").await?;
        server.lua("rcon.print(1)").await?;
        owner_case(server).await?;
        Ok(())
    })
    .await
}

/// What the owner's engineer wears, holds of what the armors take, and has been saying since the last look.
const OWNER_LOOK: &str = "local rec = storage.engineers[1] local e = rec.entity local a = e.get_inventory(defines.inventory.character_armor)[1] local grid = {} \
    for _, q in ipairs(a.valid_for_read and a.grid and a.grid.equipment or {}) do grid[#grid + 1] = q.name end local pack = {} \
    for _, name in ipairs({'light-armor', 'heavy-armor', 'modular-armor', 'power-armor', 'steel-plate'}) do local n = e.get_main_inventory().get_item_count(name) if n > 0 then pack[#pack + 1] = name .. ' x' .. n end end \
    local said = storage.said or {} storage.said = {} \
    rcon.print(helpers.table_to_json({armor = a.valid_for_read and a.name or '', grid = grid, pack = pack, crafting = e.crafting_queue_size, job = rec.job and rec.job.describe or '', said = said, \
    ground = e.surface.count_entities_filtered{type = 'item-entity', position = e.position, radius = 20}, \
    enemies = e.surface.count_entities_filtered{force = 'enemy', position = e.position, radius = 45, type = {'unit', 'unit-spawner', 'turret'}}}))";

/// One step of the owner's case: a tool call, what it answers, and the engineer a while after.
async fn step(server: &Server, what: &str, tool: &str, args: Value) -> R<Value> {
    // (By the call the app's tool ends in: a real save takes no test pairing.)
    let answer = modl(
        server,
        &format!("local ok, out = pcall(mod('tools').run, 1, '{tool}', helpers.json_to_table('{args}')) \
            rcon.print(ok and helpers.table_to_json(out) or ('refused: ' .. (type(out) == 'table' and out.message or tostring(out))))"),
    )
    .await?;
    println!("owner step {what}: {tool} {args} -> {answer}");
    // Until whatever it started is over, or two game minutes (and the events it sent meanwhile).
    let mut got = json!(null);
    for _ in 0..24 {
        wait_ticks(server, 300).await?;
        got = modj(server, OWNER_LOOK).await?;
        println!("owner step {what}: then {got}");
        if got["job"] == json!("") && got["crafting"] == json!(0) {
            break;
        }
    }
    let events = modl(server, "local out = {} for _, ev in ipairs(storage.events or {}) do if ev.engineer == 1 and ev.tick > (storage.seen or 0) then \
        out[#out + 1] = ev.kind .. ' ' .. serpent.line(ev.data):sub(1, 300) end end storage.seen = game.tick rcon.print(table.concat(out, ' || ') .. ';')")
    .await?;
    println!("owner step {what}: events {events}");
    Ok(got)
}

async fn owner_case(server: &Server) -> R<()> {
    modl(server, "local rec = storage.engineers[1] mod('jobs').cancel(rec) mod('crafts').cancel(rec, 'all') mod('crafts').resume(rec) \
        local gui = mod('gui') local note = gui.note gui.note = function(id, text, ...) storage.said = storage.said or {} table.insert(storage.said, serpent.line(text)) return note(id, text, ...) end \
        local g = mod('gear_swap') for _, fn in ipairs({'take', 'finish'}) do local was = g[fn] g[fn] = function(rec, a) local e = rec.entity \
        local function seen() local m = e.get_main_inventory() local arm = e.get_inventory(defines.inventory.character_armor)[1] \
        return 'pack light ' .. m.get_item_count('light-armor') .. ' heavy ' .. m.get_item_count('heavy-armor') .. ' on ' .. (arm.valid_for_read and arm.name or '-') .. ' queue ' .. e.crafting_queue_size end \
        local had = rec.swap ~= nil local before = seen() if fn == 'take' then local q = g.ask(rec, a.recipe, a.count, a.worn) local e2 = rec.entity before = before .. ' ask=' .. (q and serpent.line(q) or 'nil') .. ' count=' .. e2.get_craftable_count(a.recipe) .. ' plates=' .. e2.get_item_count('iron-plate') end local r = was(rec, a) if fn == 'take' or had or rec.swap then table.insert(storage.said, 'DBG t' .. game.tick .. ' ' .. fn .. (a and (' ' .. a.recipe) or '') .. ': ' .. before .. ' => ' .. seen()) end return r end end \
        storage.seen = game.tick game.speed = 10 rcon.print(1)").await?;
    println!("owner start: {}", modj(server, OWNER_LOOK).await?);
    // As saved: ten of the fifty steel plates it takes.
    step(server, "short", "craft", json!({"recipe": "heavy-armor"})).await?;
    modl(server, "local rec = storage.engineers[1] mod('jobs').cancel(rec) mod('crafts').cancel(rec, 'all') mod('crafts').resume(rec) \
        local e = rec.entity e.insert{name = 'steel-plate', count = 50 - e.get_item_count('steel-plate')} e.character_crafting_speed_modifier = 20 rcon.print(1)").await?;
    let got = step(server, "held", "craft", json!({"recipe": "heavy-armor"})).await?;
    check!(
        T,
        got["armor"] == json!("heavy-armor") && got["ground"] == json!(0),
        "{got}"
    );
    // Heavy armor has no grid: on up the same chain to those that do.
    modl(server, "local e = storage.engineers[1].entity e.insert{name = 'advanced-circuit', count = 30} rcon.print(1)").await?;
    let got = step(server, "modular", "defense", json!({"action": "arm"})).await?;
    check!(T, got["armor"] == json!("modular-armor"), "{got}");
    modl(server, "local e = storage.engineers[1].entity local a = e.get_inventory(defines.inventory.character_armor)[1] \
        a.grid.clear() for _, name in ipairs({'solar-panel-equipment', 'solar-panel-equipment', 'personal-roboport-equipment', 'battery-equipment'}) do a.grid.put{name = name} end \
        e.force.recipes['power-armor'].enabled = true e.insert{name = 'processing-unit', count = 40} e.insert{name = 'electric-engine-unit', count = 20} rcon.print(1)").await?;
    println!("owner grid put: {}", modj(server, OWNER_LOOK).await?);
    let got = step(server, "power", "craft", json!({"recipe": "power-armor"})).await?;
    check!(
        T,
        got["armor"] == json!("power-armor")
            && got["grid"].as_array().is_some_and(|g| g.len() == 4)
            && got["ground"] == json!(0),
        "{got}"
    );
    Ok(())
}

fn options() -> StartOptions {
    let mut o = StartOptions::port(ports::WEAR_ENDS);
    o.space_age = true;
    o
}

/// An armor out of the power armor mk2 that another mod adds, and takes away again.
fn gone_mod() -> (String, Vec<(String, String)>) {
    let info = json!({"name": "aie-test-wear-gone", "version": "1.0.0", "title": "aie-test-wear-gone", "author": "test",
        "factorio_version": "2.1", "dependencies": ["base", "space-age"]});
    let data = "local a = table.deepcopy(data.raw.armor['power-armor-mk2']) a.name = 'wg-armor' \
        for _, r in pairs(a.resistances) do r.percent = math.min((r.percent or 0) + 10, 90) end \
        data:extend{a, {type = 'recipe', name = 'wg-armor', enabled = true, energy_required = 60, \
        ingredients = {{type = 'item', name = 'power-armor-mk2', amount = 1}, {type = 'item', name = 'iron-plate', amount = 1}}, \
        results = {{type = 'item', name = 'wg-armor', amount = 1}}}}";
    (
        "aie-test-wear-gone".into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data-updates.lua".into(), data.into()),
        ],
    )
}

async fn first(server: &Server, asked: &Selection, mech: &OwnSave, gone: &OwnSave) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server
        .game(T)
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;
    modj(server, "local f = game.forces.player f.research_all_technologies() game.surfaces.nauvis.peaceful_mode = true \
        local rec = storage.engineers[0] rec.defense = rec.defense or {} rec.defense.kit_on = false rcon.print('{}')")
    .await?;
    if asked.take("death") {
        death(server).await?;
    }
    if asked.take("removed") {
        removed(server).await?;
    }
    if asked.take("kit") {
        kit(server).await?;
    }
    if asked.take("deep") {
        deep(server).await?;
    }
    if asked.take("loaded") {
        modj(server, &dress("mech-armor", WORN)).await?;
        order(server, "mech-armor").await?;
        server.keep_save(mech).await?;
        modj(server, &dress("wg-armor", WORN)).await?;
        order(server, "wg-armor").await?;
        server.keep_save(gone).await?;
        modj(
            server,
            "mod('crafts').cancel(storage.engineers[0], 'all') rcon.print('{}')",
        )
        .await?;
    }
    if asked.take("travel") {
        travel(server).await?;
    }
    Ok(())
}

/// The craft asked for, and that what it wears came off for it.
async fn order(server: &Server, recipe: &str) -> R<()> {
    let out = server
        .game(T)
        .tool_ok("craft", json!({"recipe": recipe}))
        .await?;
    let got = modj(server, LOOK).await?;
    check!(
        T,
        out["crafting"] == json!(1)
            && got["armor"] == json!("")
            && got["crafting"].as_i64() > Some(0),
        "{out} {got}"
    );
    Ok(())
}

/// What it has on, the swap it keeps, the job it is on and what lies in its corpses.
const STATE: &str = "local rec = storage.engineers[0] local e = rec.entity local alive = e and e.valid \
    local a = alive and e.get_inventory(defines.inventory.character_armor)[1] \
    local grid = {} for _, q in ipairs(a and a.valid_for_read and a.grid and a.grid.equipment or {}) do grid[q.name] = (grid[q.name] or 0) + 1 end \
    local corpses = {} for _, c in ipairs(game.surfaces.nauvis.find_entities_filtered{type = 'character-corpse'}) do \
    local inv = c.get_inventory(defines.inventory.character_corpse) for _, x in ipairs(inv.get_contents()) do corpses[x.name] = (corpses[x.name] or 0) + x.count end end \
    rcon.print(helpers.table_to_json({alive = alive and true or false, armor = a and a.valid_for_read and a.name or '', grid = grid, corpses = corpses, \
    swap = rec.swap ~= nil, job = rec.job and rec.job.describe or '', crafting = alive and e.crafting_queue_size or 0, \
    orders = rec.crafts and ((rec.crafts.list and #rec.crafts.list or 0) + (rec.crafts.now and 1 or 0)) or 0}))";

/// The corpse's things back on it: it goes for them by itself (or the body stands on them).
async fn recovered(server: &Server, armor: &str) -> R<Value> {
    server
        .until(
            &format!("{armor} on again from the corpse"),
            120.0,
            async || {
                let got = modj(server, STATE).await?;
                Ok((got["armor"] == json!(armor)
                    && got["corpses"].as_object().is_none_or(|c| c.is_empty()))
                .then_some(got))
            },
        )
        .await
}

async fn respawn(server: &Server) -> R<()> {
    server
        .game(T)
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;
    Ok(())
}

async fn death(server: &Server) -> R<()> {
    modj(server, "game.speed = 10 rcon.print('{}')").await?;
    // With the armor off for the craft.
    modj(server, &dress("mech-armor", WORN)).await?;
    order(server, "mech-armor").await?;
    modj(server, "storage.engineers[0].entity.die() rcon.print('{}')").await?;
    let got = modj(server, STATE).await?;
    println!("death, crafting: {got}");
    let c = &got["corpses"];
    check!(
        T,
        !got["swap"].as_bool().unwrap_or(true)
            && got["orders"] == json!(0)
            && c["power-armor-mk2"] == json!(1)
            && c["mech-armor"] == Value::Null
            && c["exoskeleton-equipment"] == json!(2)
            && c["personal-roboport-equipment"] == json!(1)
            && c["holmium-plate"].as_i64() > Some(0),
        "{got}"
    );
    respawn(server).await?;
    let got = recovered(server, "power-armor-mk2").await?;
    // The corpse gave everything back, so `arm` can make the new one again: from what it wears now, and it ends on it.
    let arm = server
        .game(T)
        .tool_ok("defense", json!({"action": "arm"}))
        .await?;
    modj(
        server,
        "storage.engineers[0].entity.character_crafting_speed_modifier = 1000 rcon.print('{}')",
    )
    .await?;
    wait_ticks(server, 600).await?;
    let after = modj(server, LOOK).await?;
    println!("death, back: {got}\n arm: {}\n {after}", arm["crafting"]);
    check!(
        T,
        arm["crafting"] == json!(["mech-armor"]) && after["armor"] == json!("mech-armor"),
        "{arm} {after}"
    );

    // With the new one just made and not put on yet.
    modj(
        server,
        "mod('jobs').cancel(storage.engineers[0]) rcon.print('{}')",
    )
    .await?;
    modj(server, &dress("mech-armor", WORN)).await?;
    modj(
        server,
        "local g = mod('gear_swap') g.kept_finish = g.finish g.finish = function() end \
        storage.engineers[0].entity.character_crafting_speed_modifier = 1000 rcon.print('{}')",
    )
    .await?;
    server
        .game(T)
        .tool_ok("craft", json!({"recipe": "mech-armor"}))
        .await?;
    server
        .until("the armor to be made", 60.0, async || {
            Ok((modj(server, LOOK).await?["crafting"] == json!(0)).then_some(()))
        })
        .await?;
    modj(server, "storage.engineers[0].entity.die() local g = mod('gear_swap') g.finish, g.kept_finish = g.kept_finish, nil rcon.print('{}')")
        .await?;
    let got = modj(server, STATE).await?;
    println!("death, made: {got}");
    check!(
        T,
        !got["swap"].as_bool().unwrap_or(true)
            && got["corpses"]["mech-armor"] == json!(1)
            && got["corpses"]["power-armor-mk2"] == Value::Null
            && got["corpses"]["exoskeleton-equipment"] == json!(2),
        "{got}"
    );
    respawn(server).await?;
    let got = recovered(server, "mech-armor").await?;
    println!("death, made, back: {got}");
    Ok(())
}

async fn removed(server: &Server) -> R<()> {
    let other = |code: &str| code.replace("storage.engineers[0]", "storage.engineers[770]");
    modj(server, "mod('engineer').create(77, game.surfaces.nauvis, game.forces.player, {x = 30, y = 30}, {1, 1, 1}, 'Gone', 770) \
        local rec = storage.engineers[770] rec.defense = rec.defense or {} rec.defense.kit_on = false rcon.print('{}')")
    .await?;
    modj(server, &other(&dress("mech-armor", WORN))).await?;
    let got = modj(server, &other("local rec = storage.engineers[0] mod('crafts').order(rec, {recipe = 'mech-armor', count = 1, by = 'request'}) \
        rcon.print(helpers.table_to_json({swap = rec.swap ~= nil}))"))
    .await?;
    check!(T, got["swap"] == json!(true), "{got}");
    let got = modj(server, "local e = storage.engineers[770].entity local at, s = e.position, e.surface \
        local summary = mod('roster').remove_engineer(770) local out = {gone = storage.engineers[770] == nil, summary = summary, loose = {}, armors = {}} \
        for _, x in ipairs(s.find_entities_filtered{type = 'item-entity', position = at, radius = 40}) do local st = x.stack \
        out.loose[st.name] = (out.loose[st.name] or 0) + st.count \
        if st.is_armor and st.grid then local n = {} for _, q in ipairs(st.grid.equipment) do n[q.name] = (n[q.name] or 0) + 1 end out.armors[#out.armors + 1] = {name = st.name, grid = n} end end \
        rcon.print(helpers.table_to_json(out))")
    .await?;
    println!("removed: {got}");
    check!(
        T,
        got["gone"] == json!(true)
            && got["loose"]["power-armor-mk2"] == json!(1)
            && got["loose"]["exoskeleton-equipment"] == Value::Null
            && got["loose"]["holmium-plate"].as_i64() > Some(0)
            && got["armors"][0]["grid"]["exoskeleton-equipment"] == json!(2),
        "{got}"
    );
    modj(server, "for _, x in ipairs(game.surfaces.nauvis.find_entities_filtered{type = 'item-entity'}) do x.destroy() end rcon.print('{}')")
        .await?;
    Ok(())
}

/// `arm` and `stow` called while the armor is off for a craft.
async fn kit(server: &Server) -> R<()> {
    modj(server, &dress("mech-armor", WORN)).await?;
    modj(server, "local e = storage.engineers[0].entity local c = e.surface.create_entity{name = 'steel-chest', position = {e.position.x + 3, e.position.y}, force = e.force} \
        c.insert{name = 'modular-armor', count = 1} mod('memory').designate(storage.engineers[0], c, 'kit') storage.chest = c game.speed = 5 rcon.print('{}')")
    .await?;
    order(server, "mech-armor").await?;
    for action in ["arm", "stow"] {
        let out = server
            .game(T)
            .tool("defense", json!({"action": action}))
            .await?;
        println!("kit, {action}: {} {}", out.result, out.error);
        wait_ticks(server, 600).await?;
        let got = modj(server, LOOK).await?;
        let held = modj(server, "local out = {} for _, s in ipairs(storage.chest.get_inventory(defines.inventory.chest).get_contents()) do out[s.name] = s.count end rcon.print(helpers.table_to_json(out))").await?;
        println!("kit, after {action}: {got} chest {held}");
    }
    modj(
        server,
        "storage.engineers[0].entity.character_crafting_speed_modifier = 1000 rcon.print('{}')",
    )
    .await?;
    wait_ticks(server, 900).await?;
    let got = modj(server, LOOK).await?;
    println!("kit, made: {got}");
    check!(
        T,
        got["armor"] == json!("mech-armor")
            && got["grid"]["exoskeleton-equipment"] == json!(2)
            && got["grid"]["personal-roboport-equipment"] == json!(1),
        "{got}"
    );
    modj(server, "storage.chest.destroy() storage.engineers[0].entity.character_crafting_speed_modifier = 0 rcon.print('{}')")
        .await?;
    Ok(())
}

async fn loaded_same(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let got = modj(server, STATE).await?;
    println!("loaded, same mods: {got}");
    check!(
        T,
        got["swap"] == json!(true)
            && got["armor"] == json!("")
            && got["crafting"].as_i64() > Some(0),
        "{got}"
    );
    modj(server, "game.speed = 10 storage.engineers[0].entity.character_crafting_speed_modifier = 1000 rcon.print('{}')").await?;
    wait_ticks(server, 600).await?;
    let got = modj(server, LOOK).await?;
    check!(
        T,
        got["armor"] == json!("mech-armor")
            && got["grid"]["exoskeleton-equipment"] == json!(2)
            && got["old"] == json!(0)
            && got["crafting"] == json!(0),
        "{got}"
    );
    Ok(())
}

async fn loaded_without(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, "game.speed = 10 rcon.print('{}')").await?;
    wait_ticks(server, 600).await?;
    let got = modj(server, STATE).await?;
    let held = modj(server, LOOK).await?;
    println!("loaded, the armor's mod gone: {got} {held}");
    // (The game drops what it had queued for a recipe that is gone, the old armor with it, as it does for a player. What the
    // grid had is in the pack, and nothing raises or waits.)
    check!(
        T,
        got["swap"] == json!(false)
            && got["orders"] == json!(0)
            && got["crafting"] == json!(0)
            && held["exo"] == json!(2)
            && held["port"] == json!(1)
            && held["ground"] == json!(0),
        "{got} {held}"
    );
    Ok(())
}

async fn travel(server: &Server) -> R<()> {
    modj(server, "game.speed = 5 rcon.print('{}')").await?;
    // Another mod puts it on another planet half-way: the craft goes on there and so does the new one.
    modj(server, &dress("mech-armor", WORN)).await?;
    order(server, "mech-armor").await?;
    modj(server, "local e = storage.engineers[0].entity local s = game.planets.gleba.create_surface() s.peaceful_mode = true \
        s.request_to_generate_chunks({0, 0}, 2) s.force_generate_chunk_requests() \
        for _, x in ipairs(s.find_entities_filtered{force = 'enemy'}) do x.destroy() end \
        e.teleport(s.find_non_colliding_position('character', {0, 0}, 64, 1), s) rcon.print('{}')")
    .await?;
    wait_ticks(server, 120).await?;
    modj(
        server,
        "storage.engineers[0].entity.character_crafting_speed_modifier = 1000 rcon.print('{}')",
    )
    .await?;
    wait_ticks(server, 600).await?;
    let got = modj(server, LOOK).await?;
    println!("another planet: {got}");
    check!(
        T,
        got["armor"] == json!("mech-armor")
            && got["grid"]["exoskeleton-equipment"] == json!(2)
            && got["old"] == json!(0),
        "{got}"
    );
    modj(
        server,
        "local e = storage.engineers[0].entity e.character_crafting_speed_modifier = 0 \
        e.teleport({0, 0}, game.surfaces.nauvis) rcon.print('{}')",
    )
    .await?;
    wait_ticks(server, 60).await?;

    // It boards its ship half-way: the old one is back on before it goes up.
    let made = server.lua(&super::travel::setup()).await?;
    check!(T, made.trim() == "ok", "no platform: {made}");
    super::travel::silo_ready(server).await?;
    // (The stage is cleared for the silo, the engineer with it.)
    respawn(server).await?;
    modj(server, "local rec = storage.engineers[0] rec.defense = rec.defense or {} rec.defense.kit_on = false rcon.print('{}')").await?;
    modj(server, &dress("mech-armor", WORN)).await?;
    modj(server, "local e = storage.engineers[0].entity local c = e.surface.create_entity{name = 'steel-chest', position = {4, 4}, force = e.force} \
        mod('memory').designate(storage.engineers[0], c, 'storage') rcon.print('{}')")
    .await?;
    order(server, "mech-armor").await?;
    let out = server
        .game(T)
        .tool_ok("travel", json!({"to": "Probe Ship"}))
        .await?;
    println!("travel asked: {out}");
    let got = server
        .until("it to be aboard", 240.0, async || {
            let got = modj(server, "local rec = storage.engineers[0] local e = rec.entity \
                rcon.print(helpers.table_to_json({aboard = e.hub ~= nil, job = rec.job and rec.job.describe or ''}))")
            .await?;
            if got["job"] == json!("") && got["aboard"] != json!(true) {
                return Err(format!("the trip ended off the ship: {got}"));
            }
            Ok((got["aboard"] == json!(true)).then_some(()))
        })
        .await;
    let state = modj(server, STATE).await?;
    println!("aboard: {state}");
    got?;
    check!(
        T,
        state["swap"] == json!(false)
            && state["armor"] == json!("power-armor-mk2")
            && state["grid"]["exoskeleton-equipment"] == json!(2),
        "{state}"
    );
    Ok(())
}

/// Power armor with four batteries in it, and what a battery mk3 takes besides: its five mk2 are each made of ten batteries.
const BATTERIES: &str = "local rec = storage.engineers[0] local e = rec.entity mod('crafts').cancel(rec, 'all') mod('crafts').resume(rec) \
    mod('jobs').cancel(rec) e.clear_items_inside() e.character_crafting_speed_modifier = 0 \
    for _, x in pairs(e.surface.find_entities_filtered{type = 'item-entity', position = e.position, radius = 40}) do x.destroy() end \
    local a = e.get_inventory(defines.inventory.character_armor)[1] a.set_stack{name = 'power-armor-mk2'} \
    for i = 1, 4 do a.grid.put{name = 'battery-equipment'} end \
    for name, n in pairs({['battery-equipment'] = 46, ['processing-unit'] = 75, ['low-density-structure'] = 25, supercapacitor = 10}) do e.insert{name = name, count = n} end \
    rcon.print('{}')";

const PIECES: &str = "local e = storage.engineers[0].entity local a = e.get_inventory(defines.inventory.character_armor)[1] \
    local grid = {} for _, q in ipairs(a.grid.equipment) do grid[q.name] = (grid[q.name] or 0) + 1 end \
    local pack = {} for _, x in ipairs(e.get_main_inventory().get_contents()) do pack[x.name] = x.count end \
    local queue = {} for _, q in ipairs(e.crafting_queue_size > 0 and e.crafting_queue or {}) do queue[#queue + 1] = q.recipe .. ' x' .. q.count end \
    rcon.print(helpers.table_to_json({armor = a.name, grid = grid, pack = pack, queue = queue, swap = storage.engineers[0].swap ~= nil}))";

async fn deep(server: &Server) -> R<()> {
    modj(server, "game.speed = 10 rcon.print('{}')").await?;
    modj(server, BATTERIES).await?;
    let out = server
        .game(T)
        .tool_ok("craft", json!({"recipe": "battery-mk3-equipment"}))
        .await?;
    let got = modj(server, PIECES).await?;
    println!("deep, begun: {out}\n {got}");
    check!(
        T,
        out["crafting"] == json!(1)
            && got["grid"]["battery-equipment"] == Value::Null
            && got["swap"] == json!(true),
        "{out} {got}"
    );
    modj(
        server,
        "storage.engineers[0].entity.character_crafting_speed_modifier = 1000 rcon.print('{}')",
    )
    .await?;
    wait_ticks(server, 600).await?;
    let got = modj(server, PIECES).await?;
    println!("deep, made: {got}");
    check!(
        T,
        got["grid"]["battery-mk3-equipment"] == json!(1)
            && got["grid"]["battery-equipment"] == Value::Null
            && got["pack"]["battery-mk3-equipment"] == Value::Null
            && got["swap"] == json!(false),
        "{got}"
    );

    // Cut between the two crafts: the mk2 are made, the mk3 isn't.
    modj(server, BATTERIES).await?;
    server
        .game(T)
        .tool_ok("craft", json!({"recipe": "battery-mk3-equipment"}))
        .await?;
    modj(
        server,
        "storage.engineers[0].entity.character_crafting_speed_modifier = 2 rcon.print('{}')",
    )
    .await?;
    server
        .until("only the mk3 to be left", 120.0, async || {
            let got = modj(server, PIECES).await?;
            Ok((got["queue"] == json!(["battery-mk3-equipment x1"])).then_some(()))
        })
        .await?;
    server
        .game(T)
        .tool_ok("stop", json!({"crafting": true}))
        .await?;
    let got = modj(server, PIECES).await?;
    println!("deep, cut: {got}");
    let held = |name: &str| got["grid"][name].as_i64().unwrap_or(0);
    // (The batteries are mk2 by now: those go where they were.)
    check!(
        T,
        got["swap"] == json!(false) && held("battery-mk2-equipment") == 4,
        "{got}"
    );
    modj(server, "local rec = storage.engineers[0] mod('crafts').resume(rec) rec.entity.character_crafting_speed_modifier = 0 rcon.print('{}')")
        .await?;
    Ok(())
}
