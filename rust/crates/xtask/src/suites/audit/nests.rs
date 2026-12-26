//! The audit's cases of nest ground: where goals are sited and built with enemies about.
use super::{HEAD, case, wanted};
use crate::R;
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};

/// A spawner beside iron ore at (24, 0), and a line goal on it that was blocked for it.
const BLOCKED: &str = r#"s.peaceful_mode = false storage.goals, storage.threats, storage.sources_seen = {}, nil, nil
    for _, o in ipairs(s.find_entities_filtered{type = 'resource'}) do o.destroy() end
    for x = 24, 31 do for y = -4, 3 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end
    "#;

pub(super) async fn cases(server: &Server) -> R<()> {
    // No goal is sited within reach of a nest: the farther patch is taken, and with none the nest is named, never "no room".
    case(
        server,
        "nest_site",
        r#"s.peaceful_mode = false
        local lines, C, G2 = mod('lines'), mod('cells'), mod('goals')
        local function ore(x0) for x = x0, x0 + 7 do for y = -4, 3 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end end
        local function clear() for _, o in ipairs(s.find_entities_filtered{type = 'resource'}) do o.destroy() end end
        clear() ore(24) ore(-52)
        local nest = s.create_entity{name = 'biter-spawner', position = {48, 0}, force = 'enemy'}
        assert(nest, 'no spawner')
        local goal = {id = 'g90', item = 'iron-plate', status = 'ACTIVE', surface = s.name, origin = 'AUTO', trace = {}, tasks = {},
          kit = {inserter = 'inserter', chest = 'wooden-chest'},
          line = {resource = 'iron-ore', drill = 'burner-mining-drill', furnace = 'stone-furnace', recipe = 'iron-plate', units = 2, mode = 'direct'}}
        local function place() storage.threats = nil return lines.place(rec, goal, {x = 0, y = 0}, C.keep_out(rec, {}, {})) end
        local b, why = place()
        local near = b and b.area.right_bottom.x < 0
        -- (A near patch of more tiles than the search looks at must not use them up.)
        for x = 20, 49 do for y = -15, 14 do
          if #s.find_entities_filtered{type = 'resource', position = {x + 0.5, y + 0.5}} == 0 then s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end
        end end
        local b3, why3 = place()
        local far = b3 and b3.area.right_bottom.x < 0
        clear() ore(24)
        local b2, why2 = place()
        if not b2 then G2.block(rec, goal, 'NO_PLACEMENT', why2) end
        nest.destroy() clear() storage.threats = nil
        s.peaceful_mode = true
        assert(b, 'no site: ' .. tostring(why))
        assert(near, 'sited beside the nest, at ' .. serpent.line(b.area))
        assert(far, 'beside a big patch by the nest: ' .. tostring(why3 or serpent.line(b3 and b3.area)))
        assert(not b2, 'sited beside the nest, at ' .. serpent.line(b2 and b2.area))
        assert(goal.blockers[1].code == 'ENEMY_NEAR', goal.reason)
        assert(goal.reason:find('biter-spawner', 1, true) and goal.reason:find('48', 1, true), goal.reason)"#,
    )
    .await?;

    // The nest gone, the goal it blocked is planned again without `goal resume`.
    case(
        server,
        "nest_back",
        &[
            BLOCKED,
            r#"local G2 = mod('goals')
        e.teleport({0, 0})
        for x = -32, -25 do for y = 12, 19 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 5000} end end
        for x = -32, -25 do for y = -24, -17 do s.create_entity{name = 'stone', position = {x + 0.5, y + 0.5}, amount = 5000} end end
        for name, n in pairs({['burner-mining-drill'] = 10, ['stone-furnace'] = 10, ['burner-inserter'] = 5, ['wooden-chest'] = 2, coal = 50,
          ['transport-belt'] = 100, ['iron-plate'] = 100, stone = 100, wood = 50}) do e.insert{name = name, count = n} end
        local nest = s.create_entity{name = 'biter-spawner', position = {48, 0}, force = 'enemy'}
        local g = G2.add(rec, 'iron-plate', 15, 'PLAYER')
        plan_out(rec)
        assert(g.line, 'not a line: ' .. serpent.line(g))
        G2.block(rec, g, 'NO_PLACEMENT', 'no room')
        assert(g.blockers[1].code == 'ENEMY_NEAR', g.reason)
        local function pass() for _ = 1, 50 do storage.goals[rec.id].replan_at = 0 G2.replan_tick(rec) plan_out(rec) end end
        pass()
        local held = g.status
        nest.destroy() pass()
        local after, why = g.status, g.reason
        local T = mod('tools')
        pcall(T.run, 0, 'stop', {crafting = true})
        pcall(T.run, 0, 'queue', {action = 'clear'})
        for _, o in ipairs(s.find_entities_filtered{type = 'resource'}) do o.destroy() end
        e.clear_items_inside()
        s.peaceful_mode = true storage.goals, storage.sources_seen = {}, nil
        assert(held == 'BLOCKED', 'taken up with the nest there')
        assert(after == 'ACTIVE', after .. ' ' .. tostring(why))"#,
        ]
        .concat(),
    )
    .await?;

    // A nest that came after the site was chosen: a goal's build doesn't walk up to one that would be on it now.
    case(
        server,
        "nest_walk",
        r#"local kinds = mod('jobs_shared').kinds
        s.peaceful_mode = false storage.threats = nil
        e.teleport({0, 0}) e.insert{name = 'stone-furnace', count = 1}
        local function refused()
          storage.threats = nil
          local job = kinds.place.start(rec, {item = 'stone-furnace', x = 24, y = 0})
          local was = rec.job
          rec.job = {auto = {goal_id = 'g92'}}
          local ok, err = pcall(kinds.place.tick, rec, job)
          rec.job = was
          if ok then return nil end
          return type(err) == 'table' and err.message or tostring(err)
        end
        local function make(name, x, force) local m = s.create_entity{name = name, position = {x, 0}, force = force or 'enemy'} assert(m, name) return m end
        local worm = make('medium-worm-turret', 48)
        local by_worm = refused()
        worm.destroy()
        local nest = make('biter-spawner', 48)
        local quiet = refused()
        local unit = make('small-biter', 52)
        local awake = refused()
        local turret = make('gun-turret', 30, f)
        turret.insert{name = 'firearm-magazine', count = 10}
        local behind = refused()
        turret.destroy() unit.destroy() nest.destroy() e.remove_item{name = 'stone-furnace', count = 1}
        s.peaceful_mode = true storage.threats = nil
        assert(by_worm and by_worm:find('medium-worm-turret', 1, true), 'walks up to a worm: ' .. tostring(by_worm))
        assert(not quiet, quiet)
        assert(awake and awake:find('biter-spawner', 1, true), 'walks up to an awake nest: ' .. tostring(awake))
        assert(not behind, behind)"#,
    )
    .await?;

    // Peaceful: a worm in range fires on nobody, holds no ground, and walking by it is safe. The same worm at war does.
    if wanted("nest_peace") {
        let set = |lua: &str| format!("{HEAD}{lua} rcon.print(1)");
        modl(server, &set("s.peaceful_mode = true storage.threats = nil e.teleport({0, 0}) e.health = e.max_health storage.test_worm = s.create_entity{name = 'medium-worm-turret', position = {20, 0}, force = 'enemy'}")).await?;
        wait_ticks(server, 300).await?;
        case(
            server,
            "nest_peace",
            r#"local E, D = mod('enemies'), mod('danger')
            local function answers() storage.threats = nil return #E.ground(s, f, {x = 0, y = 0}, 64), D.assess(s, {x = 0, y = 0}, f).level end
            assert(e.health == e.max_health, 'a worm fired on a peaceful map')
            local n, level = answers()
            assert(n == 0 and level == 'safe', 'peaceful: ' .. n .. ' ' .. level)
            s.peaceful_mode = false
            n, level = answers()
            assert(n == 1 and level == 'deadly', 'at war: ' .. n .. ' ' .. level)
            game.forces.enemy.set_cease_fire(f, true)
            n, level = answers()
            game.forces.enemy.set_cease_fire(f, false)
            assert(n == 0 and level == 'safe', 'their cease-fire: ' .. n .. ' ' .. level)
            storage.test_worm.destroy() storage.test_worm = nil s.peaceful_mode = true storage.threats = nil e.health = e.max_health"#,
        )
        .await?;
    }

    // Every tile listed first is on a nest's ground: the ring is read by cells, and the tile off it is found.
    case(
        server,
        "nest_rings",
        r#"local rings = mod('rings')
        for _, o in ipairs(s.find_entities_filtered{type = 'resource'}) do o.destroy() end
        local function ore(x0, y0, x1, y1) for x = x0, x1 do for y = y0, y1 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 100} end end end
        ore(20, -20, 59, 19) ore(100, 0, 101, 1)
        local nests = {{left_top = {x = 0, y = -40}, right_bottom = {x = 80, y = 40}, enemy = 'biter-spawner'}}
        local S, got, calls = {}, false, 0
        while got == false and calls < 500 do got, calls = rings.step(s, 'iron-ore', {x = 0, y = 0}, {128}, S, nests), calls + 1 end
        for _, o in ipairs(s.find_entities_filtered{type = 'resource'}) do o.destroy() end
        assert(got and got.x == 100 and got.y == 0, 'found ' .. serpent.line(got) .. ' in ' .. calls)"#,
    )
    .await
}
