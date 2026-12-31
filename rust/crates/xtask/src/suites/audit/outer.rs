//! Cases from the outside audit of knowledge/, core/, tool/ and events/.
use super::{case, case_now, ready, wanted};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::wait_ticks;
use crate::{R, check};
use serde_json::json;

/// Flat ground of its own far east-west of everything, `y` 1000: a lit small pole at x 0.5 wired by big poles to x 606.
const LINE: &str = r#"for x = 0, 608, 32 do s.request_to_generate_chunks({x, 1000}, 1) end s.force_generate_chunk_requests()
    for _, x in pairs(s.find_entities_filtered{area = {{-20, 980}, {640, 1020}}}) do if x ~= e then x.destroy() end end
    local tiles = {} for x = -20, 639 do for y = 980, 1019 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(tiles)
    storage.sources = nil
    local near = {x = 0.5, y = 1000.5}
    local pole = put('small-electric-pole', near.x, near.y)
    local last = put('big-electric-pole', 6, 1000)
    for x = 36, 606, 30 do last = put('big-electric-pole', x, 1000) end
    assert(pole.electric_network_id == last.electric_network_id, "one network from end to end")
    local turret, lone = prototypes.entity['laser-turret'], put('small-electric-pole', 0.5, 990.5)
    local function says()
      local out = {turret = mod('arms').powered(e, {x = 2, y = 1000}, turret), has = G.has_power(s, f, near), way = false, block = false}
      for _, p in ipairs(mod('poles').network(e, near)) do
        assert(p ~= lone, "a pole nothing feeds is no start of a way")
        out.way = out.way or p == pole
      end
      for _, p in ipairs(mod('poles').powered(s, f, {position = near, radius = 3})) do out.block = out.block or p == pole end
      assert(not mod('arms').powered(e, {x = 2, y = 990}, turret), "nor does it power a turret")
      return out
    end "#;

/// The engineer moved to flat ground of its own at (0, 1300) with nothing on it.
const YARD: &str = r#"s.request_to_generate_chunks({0, 1300}, 3) s.force_generate_chunk_requests()
    local tiles = {} for x = -80, 79 do for y = 1220, 1379 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(tiles)
    for _, x in pairs(s.find_entities_filtered{area = {{-80, 1220}, {80, 1380}}}) do if x ~= e then x.destroy() end end
    local T = mod('tools') pcall(T.run, 0, 'stop', {crafting = true}) pcall(T.run, 0, 'queue', {action = 'clear'})
    e.teleport({0, 1300})
    -- (Unarmed: it would shoot the biter beside it before it is asked about.)
    e.get_inventory(defines.inventory.character_guns).clear() "#;

/// What the AI is told of the enemies at (a) a biter on a peaceful map, (b) a worm in range past 20 tiles, (c) a rival's turret.
async fn danger_words(server: &Server) -> R<()> {
    let game = server.game("test-app");
    let states = [
        (
            "a peaceful biter",
            "s.peaceful_mode = true local x = put('small-biter', 15, 1300) x.force = 'enemy' x.commandable.set_command{type = defines.command.stop}",
        ),
        (
            "a behemoth worm in range",
            "s.peaceful_mode = false s.create_entity{name = 'behemoth-worm-turret', position = {45, 1300}, force = 'enemy'}.disabled_by_script = true",
        ),
        (
            "a rival's loaded turret",
            "s.peaceful_mode = false local r = game.forces['aie-rival'] or game.create_force('aie-rival') \
             local t = s.create_entity{name = 'gun-turret', position = {15, 1300}, force = r} t.insert{name = 'firearm-magazine', count = 10} \
             t.disabled_by_script = true",
        ),
    ];
    let mut told = Vec::new();
    for (name, set) in states {
        case_now(server, "danger_words", &format!("{YARD}{set}")).await?;
        let seen = game.tool("observe", json!({"radius": 64})).await?;
        told.push(format!(
            "{name}: {} {}",
            seen.result["enemies"]["threat"], seen.result["enemies"]["turrets"]
        ));
    }
    case_now(
        server,
        "danger_words",
        &format!("{YARD}s.peaceful_mode = true e.teleport({{0, 0}})"),
    )
    .await?;
    let want = [
        "a peaceful biter: \"far: no threat, ignore unless it comes closer\" null",
        "a behemoth worm in range: \"close: in attack range\" null",
        "a rival's loaded turret: \"close: in attack range\" 1",
    ];
    check!("audit", told == want, "danger_words: {told:#?}");
    Ok(())
}

pub(super) async fn cases(server: &Server) -> R<()> {
    // Whether a pole's network is fed has one answer, however far its generators stand and whoever owns them.
    case(
        server,
        "net_fed",
        &format!(
            "{LINE}{}",
            r#"local source = put('electric-energy-interface', 608, 1000)
            local own = says()
            assert(own.turret and own.has and own.way and own.block, "ours, 600 tiles off: " .. serpent.line(own))
            source.destroy()
            storage.sources = nil
            local friend = game.forces['aie-friend'] or game.create_force('aie-friend')
            f.set_cease_fire(friend, true) friend.set_cease_fire(f, true)
            assert(s.create_entity{name = 'electric-energy-interface', position = {608, 1000}, force = friend}, "their source")
            local theirs = says()
            assert(theirs.turret and theirs.has and theirs.way and theirs.block, "a friend's: " .. serpent.line(theirs))
            for _, x in pairs(s.find_entities_filtered{area = {{-20, 980}, {640, 1020}}}) do if x ~= e then x.destroy() end end"#
        ),
    )
    .await?;
    // A turret holds a nest's ground for us only when it could shoot: the same question as everywhere else.
    case(
        server,
        "dead_turret",
        r#"local E, out = mod('enemies'), {}
        for x = 0, 64, 32 do s.request_to_generate_chunks({x, 1100}, 1) end s.force_generate_chunk_requests()
        local tiles = {} for x = -20, 99 do for y = 1070, 1129 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(tiles)
        local function clear() for _, x in pairs(s.find_entities_filtered{area = {{-20, 1070}, {100, 1130}}}) do if x ~= e then x.destroy() end end end
        clear() s.peaceful_mode = false
        local nest = s.create_entity{name = 'biter-spawner', position = {50, 1100}, force = 'enemy'}
        -- (A spot 30 tiles from the nest, the turret between, 15 from each.)
        local spot = {x = 20, y = 1100}
        local function ours(name, fill)
          local t = put(name, 35, 1100)
          if fill then fill(t) end
          local held = not E.base_near(E.enemy_bases(s, spot, 64, f), spot)
          t.destroy()
          out[#out + 1] = name .. (fill and ' ready' or ' not') .. (held and ' holds' or ' does not')
        end
        ours('laser-turret') ours('flamethrower-turret') ours('gun-turret')
        ours('laser-turret', function(t) t.energy = 1e6 end)
        ours('flamethrower-turret', function(t) t.insert_fluid{name = 'crude-oil', amount = 100} end)
        ours('gun-turret', function(t) t.insert{name = 'firearm-magazine', count = 10} end)
        clear() s.peaceful_mode = true
        assert(table.concat(out, ', ') == 'laser-turret not does not, flamethrower-turret not does not, gun-turret not does not, '
          .. 'laser-turret ready holds, flamethrower-turret ready holds, gun-turret ready holds', table.concat(out, ', '))"#,
    )
    .await?;
    // A science pack that machines standing here make is automated, goal or none: nobody is told to automate it.
    case(
        server,
        "red_made",
        r#"local A, red = mod('tools_advice'), 'automation-science-pack'
        storage.goals = {}
        for _, m in pairs(s.find_entities_filtered{type = {'assembling-machine', 'furnace'}, force = f}) do m.destroy() end
        for _, x in pairs(s.find_entities_filtered{area = {{-50, -50}, {-30, -30}}}) do if x ~= e then x.destroy() end end
        storage.find_index = nil
        local first, note = A.first_pack(rec), A.pack_goal_note(rec, red) or ''
        assert(first == red and note:find('To automate ' .. red, 1, true), 'nothing makes it: ' .. tostring(first) .. ' / ' .. note)
        put('electric-energy-interface', -44, -40) put('small-electric-pole', -42.5, -39.5)
        local m = put('assembling-machine-1', -40, -40)
        m.set_recipe(red)
        m.get_output_inventory().insert{name = red, count = 200}"#,
    )
    .await?;
    if wanted("red_made") {
        wait_ticks(server, 30).await?;
    }
    case(
        server,
        "red_made",
        r#"local A, red = mod('tools_advice'), 'automation-science-pack'
        local m = s.find_entities_filtered{type = 'assembling-machine', force = f}[1]
        storage.find_index = nil
        local first, note = A.first_pack(rec), A.pack_goal_note(rec, red)
        local status = m.status
        m.destroy()
        assert(first == 'logistic-science-pack' and not note, 'made here (status ' .. status .. '): ' .. tostring(first) .. ' / ' .. tostring(note))"#,
    )
    .await?;
    // An expansion's first worm of a longer reach than any there was: the next look for guns is as wide as it reaches.
    case(
        server,
        "new_worm",
        &format!(
            "{YARD}{}",
            r#"local E, C = mod('enemies'), mod('calm')
            for _, x in pairs(s.find_entities_filtered{type = {'turret', 'ammo-turret'}}) do if x.force ~= f then x.destroy() end end
            s.peaceful_mode = false E.forget_ground()
            local at = {x = 0, y = 1300}
            local none = C.foe(s, f, at, 'mine', {'turret'})
            local worm = s.create_entity{name = 'behemoth-worm-turret', position = {40, 1300}, force = 'enemy'}
            worm.disabled_by_script = true
            E.settled(s, worm.position, worm)
            local found = C.foe(s, f, at, 'mine', {'turret'})
            worm.destroy() s.peaceful_mode = true E.forget_ground() storage.new_guns = nil e.teleport({0, 0})
            assert(not none and found, 'before ' .. tostring(none) .. ', after ' .. tostring(found))"#
        ),
    )
    .await?;
    // With the only engineer dead, what biters do to its team's things is still noted: the chest's note and the attack.
    case(
        server,
        "dead_bites",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-50, 30}, {-30, 50}}}) do if x ~= e then x.destroy() end end
        e.teleport({0, 0}) s.peaceful_mode = false
        local chest, wall = put('wooden-chest', -39.5, 40.5), put('stone-wall', -38.5, 40.5)
        mod('memory').designate(rec, chest, 'kit')
        local biter = s.create_entity{name = 'small-biter', position = {-36, 40}, force = 'enemy'}
        biter.commandable.set_command{type = defines.command.stop, ticks_to_wait = 3600}
        rec.defense = nil
        local log = mod('gui_state').log_of(rec.id)
        for i = #log, 1, -1 do log[i] = nil end
        e.die()
        wall.damage(5, game.forces.enemy, 'physical', biter)
        local last = rec.defense and rec.defense.last
        chest.die(game.forces.enemy, biter)
        local noted = false
        for _, l in ipairs(log) do noted = noted or (l.text or ''):find('chest of yours was destroyed', 1, true) ~= nil end
        biter.destroy() wall.destroy() s.peaceful_mode = true
        for _, x in pairs(s.find_entities_filtered{type = 'character-corpse'}) do x.destroy() end
        mod('engineer_body').respawn({index = 1, name = 'P', connected = true, valid = true, surface = s, force = f, color = {1, 1, 1}}, rec)
        -- (The bite leaves no trace for the cases after: the enemy as an aggressor, the wall's place guarded.)
        rec.defense, storage.aggressors, storage.guard = nil, nil, nil
        assert(last and last.what == 'stone-wall' and noted, 'attack ' .. serpent.line(last) .. ', chest noted ' .. tostring(noted))"#,
    )
    .await?;
    // What could be had is asked again after a while: the ore it came from may be mined out, and no research says so.
    case(
        server,
        "stale_had",
        r#"local H = mod('handcraft')
        -- (Far off: what is cleared here is all the stone there is within reach, and the cases after keep theirs.)
        s.request_to_generate_chunks({0, 6000}, 9) s.force_generate_chunk_requests()
        local far = {{-300, 5700}, {340, 6340}}
        for _, x in pairs(s.find_entities_filtered{area = far, type = {'resource', 'simple-entity'}}) do x.destroy() end
        for _, x in pairs(s.find_entities_filtered{area = far, force = 'enemy'}) do x.destroy() end
        storage.had_here, storage.had_open, storage.had_budget, storage.sources_seen = nil, nil, nil, nil
        storage.probe = s.create_entity{name = 'stone', position = {-4.5, 5995.5}, amount = 500}
        e.teleport({0, 6000})
        local had for _ = 1, 100 do storage.had_budget = nil had = H.had_here(e)('stone') if had ~= nil then break end end
        storage.probe.destroy()
        assert(had == true, 'stone is had beside its ore: ' .. tostring(had))
        game.speed = 60"#,
    )
    .await?;
    if wanted("stale_had") {
        wait_ticks(server, 2400).await?;
    }
    case(
        server,
        "stale_had",
        r#"local H = mod('handcraft')
        game.speed = 1
        -- (The map's own answers expire by themselves, 30 to 45 s after: it is the square's memo that is asked about.)
        storage.sources_seen = nil
        local had for _ = 1, 100 do storage.had_budget = nil had = H.had_here(e)('stone') end
        storage.had_here, storage.had_open, storage.sources_seen = nil, nil, nil
        e.teleport({0, 0})
        assert(had == false, 'the ore is gone and it still says ' .. tostring(had))"#,
    )
    .await?;
    // Two teams on one surface: each team's fuel is its own answer, by its own spawn and recipes.
    case(
        server,
        "team_fuel",
        r#"s.request_to_generate_chunks({0, 3000}, 3) s.force_generate_chunk_requests()
        local tiles = {} for x = -60, 59 do for y = 2940, 3059 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(tiles)
        for _, x in pairs(s.find_entities_filtered{area = {{-200, 2800}, {200, 3200}}}) do x.destroy() end
        for x = -10, 10, 4 do s.create_entity{name = 'tree-01', position = {x, 3005}} end
        local ore = s.create_entity{name = 'coal', position = {6.5, 6.5}, amount = 500}
        local far = game.forces['aie-far'] or game.create_force('aie-far')
        far.set_spawn_position({0, 3000}, s)
        storage.fuel_items, storage.sources_seen = nil, nil
        local F = mod('fuel')
        local near, theirs = F.fuel_item(s, f), F.fuel_item(s, far)
        ore.destroy() storage.fuel_items, storage.sources_seen = nil, nil
        assert(near == 'coal' and theirs ~= 'coal', 'ours ' .. tostring(near) .. ', theirs ' .. tostring(theirs))"#,
    )
    .await?;
    // Research taken back or a team reset: blocked goals and farms are looked at again at once, as after research.
    case(
        server,
        "research_back",
        r#"local tech = f.technologies['automation-2']
        local function book() storage.goals = {[rec.id] = {replan_at = 1e9, list = {{id = 'g1', status = 'BLOCKED', tasks = {},
          farm = {at = true, force = f.name, loop_at = 1e9}}}}} return storage.goals[rec.id] end
        local b = book()
        tech.researched = false
        local reversed = {b.replan_at, b.list[1].farm.loop_at or 'none'}
        tech.researched = true
        local other = game.forces['aie-reset'] or game.create_force('aie-reset')
        b = book()
        other.reset()
        local reset = b.replan_at
        storage.goals = {}
        assert(reversed[1] == 0 and reversed[2] == 'none' and reset == 0, 'reversed ' .. serpent.line(reversed) .. ', reset ' .. reset)"#,
    )
    .await?;
    // A building another mod destroyed in the event before ours: nothing of ours fails on it.
    case(
        server,
        "gone_builder",
        r#"local U, faults = mod('util'), {}
        local chest = put('wooden-chest', -45.5, 45.5) chest.destroy()
        local was = U.log_fault
        U.log_fault = function(said, err) faults[#faults + 1] = said .. ': ' .. tostring(err) return false end
        script.get_event_handler(defines.events.on_robot_built_entity)({entity = chest, tick = game.tick, name = defines.events.on_robot_built_entity})
        U.log_fault = was
        assert(#faults == 0, table.concat(faults, '; '))"#,
    )
    .await?;
    // A model's label is cut between letters, never inside one.
    case(
        server,
        "cut_label",
        r#"local G, M = mod('gui'), mod('gui_models')
        local was, long = G.models_of, string.rep('a', 40) .. 'é and more'
        G.models_of = function() return {providers = {{label = string.rep('b', 20) .. 'é and more', id = 'p', entries = {{name = 'm', model_label = long}}}},
          names = {'m'}, labels = {long}, active = 'm', pending = 'n'} end
        local row = {aie_provider = {}, aie_model = {}, model_pending = {}, parent = {tags = {}}}
        local ok, err = pcall(M.fill_models, {index = 1}, row)
        G.models_of = was
        assert(ok, tostring(err))
        assert(row.aie_model.items[1] == string.rep('a', 40) .. '...', row.aie_model.items[1])
        assert(row.aie_provider.items[1] == string.rep('b', 20) .. '...', row.aie_provider.items[1])"#,
    )
    .await?;
    if wanted("danger_words") {
        danger_words(server).await?;
    }
    Ok(())
}

/// Cases that need a mod of their own in the game.
const MODDED: &[&str] = &["aai_gone"];

/// Those of `MODDED` asked for, in a game of their own with that mod.
pub(super) async fn own_world(space_age: bool) -> R<()> {
    if MODDED.iter().filter(|name| wanted(name)).count() == 0 {
        return Ok(());
    }
    let options = StartOptions {
        space_age,
        fixture_mods: vec![fixture()],
        ..StartOptions::port(ports::AUDIT)
    };
    with_server("audit", options, async |server: &Server| {
        ready(server).await?;
        modded(server).await
    })
    .await
}

/// A mod by the name of AAI Programmable Vehicles whose remote interface loses the unit it was asked about, and on asking has
/// none of `get_units` at all.
fn fixture() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"aai-programmable-vehicles","version":"9.9.9","title":"unit swap fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let control = r#"local unit = {
  get_unit_by_entity = function(v) storage.vehicle = v return {unit_id = 7, mode = "vehicle"} end,
  set_unit_command = function() storage.vehicle.destroy() end,
}
local whole = {get_units = function() return {} end}
for k, v in pairs(unit) do whole[k] = v end
remote.add_interface("aai-programmable-vehicles", whole)
remote.add_interface("aie-aai", {strip = function()
  remote.remove_interface("aai-programmable-vehicles")
  remote.add_interface("aai-programmable-vehicles", unit)
end})"#;
    (
        "aai-programmable-vehicles".into(),
        vec![
            ("info.json".into(), info.into()),
            ("control.lua".into(), control.into()),
        ],
    )
}

/// Getting into a vehicle never ends in a Lua error for what that mod does or lacks.
async fn modded(server: &Server) -> R<()> {
    case(
        server,
        "aai_gone",
        r#"local P, U = mod('aai_vehicles'), mod('util')
        local function board() local v = put('car', 10.5, 10.5) local ok, out = pcall(P.boarding, v) return ok, out, v end
        local ok, out = board()
        assert(not ok and tostring(U.words(out)):find("isn't there any more", 1, true), 'gone: ' .. tostring(ok) .. ' ' .. tostring(U.words(out)))
        remote.call('aie-aai', 'strip')
        local ok2, out2, v = board()
        assert(ok2 and out2 == v and v.valid, 'no get_units: ' .. tostring(ok2) .. ' ' .. tostring(U.words(out2)))
        v.destroy()"#,
    )
    .await?;
    Ok(())
}
