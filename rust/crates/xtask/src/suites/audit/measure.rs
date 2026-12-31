//! The audit's cases of what a goal measures and says: when a part taken out pauses it, what a finished one that gives
//! nothing lacks, what it is short of, what the owner is asked to bring, and the hint of a fluid line that can't be laid.
use super::case;
use crate::R;
use crate::server::Server;
use crate::suites::util::wait_ticks;

/// Three gear assemblers with power and an output chest, one goal's parts, at y = -40.
const SET: &str = r#"local P = mod('parts')
    for _, x in pairs(s.find_entities_filtered{area = {{-45, -52}, {-5, -30}}}) do if x ~= e then x.destroy() end end
    local goal = {id = 'm1', kind = 'automate', item = 'iron-gear-wheel', recipe = 'iron-gear-wheel', rate = 30, surface = s.name, origin = 'PLAYER',
      status = 'ACTIVE', made = 0, units = {}, samples = {}, trace = {}, tasks = {{id = 'v', kind = 'VERIFY', target = 'iron-gear-wheel', rate = 30, status = 'AVAILABLE'}}, block = {placed = true, cells = {}, outputs = {{chest = {x = -35.5, y = -35.5}}}}}
    local power = put('electric-energy-interface', -34, -46) power.power_production = 1000000
    local pole = put('substation', -30, -44) P.bind(0, goal, pole)
    local made = {}
    for i, x in ipairs({-35.5, -30.5, -25.5}) do
      made[i] = put('assembling-machine-1', x, -39.5) made[i].set_recipe('iron-gear-wheel') P.bind(0, goal, made[i])
    end
    local arm = put('inserter', -35.5, -37.5) P.bind(0, goal, arm)
    local chest = put('iron-chest', -35.5, -35.5) P.bind(0, goal, chest)
    storage.measure = {goal = goal, made = made, arm = arm, chest = chest, pole = pole}"#;

/// `judge(want, what)`: the two minutes after a part was taken are over; the goal is paused (`want`) or goes on.
const JUDGE: &str = r#"local P, M = mod('parts'), storage.measure local goal = M.goal
    local function judge(want, what)
      goal.status, goal.parts_paused, goal.reason = 'ACTIVE', nil, nil
      goal.parts_out, goal.parts_news = {tick = game.tick - 100000, at = goal.made}, nil
      table.insert(storage.parts.watch, {owner = 0, goal = goal})
      mod('goals').parts_watch()
      assert((goal.status ~= 'ACTIVE') == want, what .. ': ' .. goal.status .. ' ' .. tostring(goal.reason))
      for i = #storage.parts.watch, 1, -1 do if storage.parts.watch[i].goal == goal then table.remove(storage.parts.watch, i) end end
    end
    local function take(x) P.taken(x.unit_number, nil, x) x.destroy() goal.status, goal.parts_taken = 'ACTIVE', nil end"#;

async fn step(server: &Server, name: &str, code: &str) -> R<()> {
    case(server, name, code).await?;
    wait_ticks(server, 60).await
}

pub(super) async fn cases(server: &Server) -> R<()> {
    // Full chests, another surface, a removed machine beside others that only wait, machines at work: not the part.
    step(
        server,
        "part_why",
        &[
            SET,
            r#"
        for i = 1, 3 do made[i].insert{name = 'iron-plate', count = 100} end"#,
        ]
        .concat(),
    )
    .await?;
    case(
        server,
        "part_why",
        &[
            JUDGE,
            r#"
        local made = M.made
        take(made[3])
        assert(made[1].status == defines.entity_status.working, 'not at work: ' .. made[1].status .. ' ' .. tostring(made[1].is_connected_to_electric_network()))
        judge(false, 'paused while the other machines work')
        for i = 1, 2 do made[i].clear_items_inside() end
        take(M.arm)
        M.chest.insert{name = 'iron-gear-wheel', count = 100000}
        judge(false, 'paused while its chests are full')
        M.chest.clear_items_inside()
        goal.surface = 'elsewhere'
        judge(false, 'paused while the engineer is on another surface')
        goal.surface = s.name"#,
        ]
        .concat(),
    )
    .await?;
    wait_ticks(server, 60).await?;
    case(
        server,
        "part_why",
        &[
            JUDGE,
            r#"
        judge(true, 'machines with nothing coming in and no inserter')"#,
        ]
        .concat(),
    )
    .await?;
    step(server, "part_why", SET).await?;
    case(
        server,
        "part_why",
        &[
            JUDGE,
            r#"
        take(M.made[3])
        judge(false, 'paused for one machine of three, the others only waiting')"#,
        ]
        .concat(),
    )
    .await?;

    // The only machine making its part is out: the others wait for it, and that is the part's doing.
    step(
        server,
        "part_why",
        &[
            SET,
            r#"
        made[3].set_recipe('copper-cable')"#,
        ]
        .concat(),
    )
    .await?;
    case(
        server,
        "part_why",
        &[
            JUDGE,
            r#"
        take(M.made[3])
        judge(true, 'the only machine of its recipe is out')"#,
        ]
        .concat(),
    )
    .await?;

    // A machine a player upgraded counts for what it does: it works on, with another part out.
    step(server, "part_why", &[SET, r#"
        for i = 1, 3 do made[i].insert{name = 'iron-plate', count = 100} end
        local better = s.create_entity{name = 'assembling-machine-2', position = made[1].position, force = f, fast_replace = true, spill = false,
          raise_built = false, recipe = 'iron-gear-wheel'}
        assert(better and better.name == 'assembling-machine-2', 'not upgraded')
        better.insert{name = 'iron-plate', count = 100}
        made[1] = better made[2].clear_items_inside()"#].concat()).await?;
    case(server, "part_why", &[JUDGE, r#"
        take(M.made[3])
        take(M.arm)
        assert(M.made[1].status == defines.entity_status.working, 'the upgraded one is not at work: ' .. M.made[1].status)
        judge(false, 'paused while the upgraded machine works')"#].concat()).await?;

    // A finished goal that gives nothing says what it lacks, and stays done.
    case(
        server,
        "dry_done",
        r#"storage.hands_off = {[rec.id] = {tick = game.tick, surface = s.name, made = {}}}
        local goal = {id = 'm2', kind = 'automate', item = 'iron-gear-wheel', recipe = 'iron-gear-wheel', rate = 300, surface = s.name,
          origin = 'PLAYER', status = 'COMPLETE', made = 0, tasks = {{id = 's', kind = 'SUPPLY', target = 'iron-plate', rate = 600, status = 'COMPLETE'},
          {id = 'v', kind = 'VERIFY', target = 'iron-gear-wheel', rate = 300, status = 'COMPLETE', measured = 0}}}
        local d = G.describe(goal, true, rec)
        storage.hands_off = nil
        assert(d.status == 'COMPLETE' and tostring(d.problem):find('too little iron-plate', 1, true), serpent.line({d.status, d.problem}))"#,
    )
    .await?;

    // What another goal is counted on for is not looked for in the ground, and a recipe of one ingredient is smelting only
    // where a furnace does it to an ore of this surface.
    case(
        server,
        "counted",
        r#"local ore = s.create_entity{name = 'iron-ore', position = {-50.5, 40.5}, amount = 1000}
        storage.hands_off = {[rec.id] = {tick = game.tick, surface = s.name, made = {}}}
        local function short(item, counts)
          return G.supply_short(rec, {id = 'm3', kind = 'automate', item = 'x', surface = s.name, status = 'ACTIVE', counts_on = counts,
            tasks = {{id = 's', kind = 'SUPPLY', target = item, rate = 600}}})
        end
        local ok, err = pcall(function()
          assert(#short('iron-plate') == 1, 'plates are not short with nothing making them')
          assert(#short('iron-plate', {['iron-plate'] = {goal = 'g1', need = 600}}) == 0, 'short of what another goal is counted on for')
          assert(#short('iron-gear-wheel') == 0, 'gears are looked for in the ground: ' .. serpent.line(short('iron-gear-wheel'), {maxlevel = 2}))
        end)
        ore.destroy() storage.hands_off = nil
        assert(ok, err)"#,
    )
    .await?;

    // Ask only when all that is in the way can be brought, then for all of it at once.
    case(
        server,
        "one_ask",
        r#"local function import(what, count, from)
          return {code = 'NEEDS_IMPORT', what = what, item = what, planets = {from}, count = count, tail = ", and this goes on once it's here",
            text = 'needs ' .. what .. ': ask your owner to bring ' .. count .. ", and this goes on once it's here"}
        end
        local goal = {surface = s.name, ask_owner = {item = 'calcite', count = 4}}
        G.blocked(goal, {import('calcite', 4, 'vulcanus'), {code = 'NO_SOURCE', what = 'lava', text = 'no lava here'}})
        assert(not goal.ask_owner and not goal.reason:find('ask your owner', 1, true) and not goal.reason:find('once it', 1, true)
          and goal.reason:find('calcite', 1, true) and goal.reason:find('no lava here', 1, true), goal.reason)
        goal.ask_owner = {item = 'calcite', count = 4}
        G.blocked(goal, {import('calcite', 4, 'vulcanus'), import('tungsten-ore', 300, 'vulcanus')})
        assert(goal.ask_owner and goal.reason:find("ask your owner to bring 4 calcite (found on vulcanus) and 300 tungsten-ore (found on vulcanus), and this goes on once it's here", 1, true)
          and not goal.reason:find('needs tungsten-ore:', 1, true), goal.reason)
        assert(G.blocked_by(goal, 'NEEDS_IMPORT'))
        goal.ask_owner = {item = 'calcite', count = 4}
        G.blocked(goal, {{code = 'NEEDS_RECYCLER', what = 'calcite', text = 'recycle it'}, import('calcite', 4, 'vulcanus')})
        assert(goal.ask_owner and goal.reason:find('ask your owner to bring 4', 1, true), goal.reason)
        G.blocked(goal, {{code = 'NEEDS_IMPORT', what = 'iron-plate', text = 'kept for another goal: bring more'}, {code = 'NO_SOURCE', what = 'lava', text = 'no lava here'}})
        assert(goal.reason:find('kept for another goal', 1, true), goal.reason)
        local function stocked(what, far) local b = import(what, 4, 'vulcanus') b.far, b.tail = far, b.tail .. far return b end
        G.blocked(goal, {stocked('calcite', ' (7 in a chest)'), {code = 'NO_SOURCE', what = 'lava', text = 'no lava here'}})
        assert(goal.reason:find('(7 in a chest)', 1, true), goal.reason)
        G.blocked(goal, {stocked('calcite', ' (7 in a chest)'), stocked('tungsten-ore', ' (9 in a chest)')})
        assert(select(2, goal.reason:gsub('%(7 in a chest%)', '')) == 1 and goal.reason:find('(9 in a chest)', 1, true), goal.reason)"#,
    )
    .await?;

    // Production shared by the force: what another engineer's earlier goal counts on isn't there twice.
    case(
        server,
        "shared_claims",
        r#"local L = mod('goals_ledger')
        local ore = s.create_entity{name = 'iron-ore', position = {-50.5, 40.5}, amount = 1000}
        local had, setting = storage.engineers[2], settings.global['ai-engineer-use-force-production'].value
        local z = had or {id = 2, entity = e}
        storage.engineers[2] = z
        local function goal(owner, created)
          local g = {id = 'm' .. created, kind = 'automate', item = 'x', surface = s.name, status = 'ACTIVE', created = created,
            tasks = {{id = 's', kind = 'SUPPLY', target = 'iron-plate', rate = 150}}}
          table.insert(L.book(owner).list, g)
          return g
        end
        local a, b = goal(rec.id, 1), goal(2, 2)
        local made = {tick = game.tick, surface = s.name, made = {['iron-plate'] = 150}}
        storage.hands_off = {[rec.id] = made, [2] = made}
        local ok, err = pcall(function()
          settings.global['ai-engineer-use-force-production'] = {value = true}
          assert(#G.supply_short(rec, a) == 0, 'the first one is short')
          assert(#G.supply_short(z, b) == 1, 'both count all the plates')
          settings.global['ai-engineer-use-force-production'] = {value = false}
          assert(#G.supply_short(z, b) == 0, 'counted with production not shared')
        end)
        settings.global['ai-engineer-use-force-production'] = {value = setting}
        table.remove(L.book(rec.id).list) table.remove(L.book(2).list)
        storage.engineers[2], storage.hands_off = had, nil
        ore.destroy()
        assert(ok, err)"#,
    )
    .await?;

    // A machine counts as making whichever way the game feeds it: a pipe, an arm out of a chest robots fill, a loader.
    case(
        server,
        "fed_any_way",
        r#"local B = mod('built')
        for _, x in pairs(s.find_entities_filtered{area = {{-45, -52}, {-5, -30}}}) do if x ~= e then x.destroy() end end
        local function own(c)
          c.force, c.raise_built = f, false
          local m = assert(s.create_entity(c), c.name)
          B.add(rec, m)
          return m
        end
        local function counted(item) storage.hands_off = nil return G.hands_off(rec)[item] or 0 end
        f.recipes['sulfur'].enabled = true
        local chem = own{name = 'chemical-plant', position = {-35.5, -39.5}, recipe = 'sulfur'}
        local before = counted('sulfur')
        chem.insert_fluid{name = 'water', amount = 200} chem.insert_fluid{name = 'petroleum-gas', amount = 200}
        local piped = counted('sulfur')
        local gears = own{name = 'assembling-machine-1', position = {-27.5, -39.5}, recipe = 'iron-gear-wheel'}
        local chest = own{name = 'requester-chest', position = {-27.5, -36.5}}
        local arm = own{name = 'inserter', position = {-27.5, -37.5}, direction = defines.direction.south}
        arm.pickup_target, arm.drop_target = chest, gears
        assert(arm.pickup_target == chest and arm.drop_target == gears, 'the scene: the arm does not take from the chest')
        local robots = counted('iron-gear-wheel')
        chest.destroy()
        arm.pickup_target = own{name = 'buffer-chest', position = {-27.5, -36.5}}
        assert(counted('iron-gear-wheel') == 0, 'a buffer chest that asks for nothing counted as filled')
        local cable = own{name = 'assembling-machine-1', position = {-15.5, -39.5}, recipe = 'copper-cable'}
        own{name = 'transport-belt', position = {-19.5, -39.5}, direction = defines.direction.east}
        local loader = own{name = 'loader', position = {-18, -39.5}, direction = defines.direction.east, type = 'input'}
        loader.update_connections()
        assert(loader.loader_container == cable, 'the scene: the loader does not feed the machine')
        local loaded = counted('copper-cable')
        storage.hands_off = nil
        for _, x in pairs(s.find_entities_filtered{area = {{-45, -52}, {-5, -30}}}) do if x ~= e then x.destroy() end end
        rec.built = {}
        assert(before == 0 and piped > 0 and robots > 0 and loaded > 0, serpent.line({before = before, piped = piped, robots = robots, loaded = loaded}))"#,
    )
    .await?;

    // An outpost's burner inserters are primed with what the engineer works with: the coal held, where the world's wood isn't.
    case(
        server,
        "outpost_fuel",
        r#"local R, goals = mod('outpost'), mod('goals')
        e.clear_items_inside() e.insert{name = 'coal', count = 200}
        local was, running = goals.fuel_item, goals.running
        goals.fuel_item = function() return 'wood' end
        local goal = {id = 'm7', kind = 'automate', item = 'iron-ore', rate = 30, surface = s.name, origin = 'PLAYER', status = 'ACTIVE', made = 0,
          tasks = {{kind = 'VERIFY', target = 'iron-ore', rate = 30, status = 'AVAILABLE'}}, trace = {}, samples = {}, units = {}, outpost = {resource = 'iron-ore', drills = {}, units = {}, drill = {entity = 'burner-mining-drill'}, chest = {x = 42.5, y = 40.5}, product = 'iron-ore', area = {{40, 40}, {41, 41}},
          kit = {inserter = 'burner-inserter', chest = 'wooden-chest', pole = 'small-electric-pole', long = 'long-handed-inserter'}, places = {{'burner-inserter', {position = {x = 40.5, y = 40.5}}}}}}
        local extra
        local h = setmetatable({stage = function(_, _, o) extra = o.extra return 'wait' end}, {__index = mod('autopilot_helpers').H})
        local ok, err = pcall(R.decide, rec, {}, goal, h, {})
        goals.fuel_item, goals.running = was, running
        e.clear_items_inside()
        assert(ok, err)
        assert(extra and extra[1][1] == 'coal', 'primed with ' .. serpent.line(extra))"#,
    )
    .await?;

    // A block hung from the bus has its output chests where others look for them.
    case(
        server,
        "hung_chests",
        r#"local spot = {x = -30.5, y = -40.5}
        storage.blocks = storage.blocks or {next = 1, list = {}}
        storage.blocks.list[900] = {id = 900, names = {chest = 'wooden-chest'}, todo = {{name = 'wooden-chest', position = spot}, {name = 'inserter', position = {x = 1, y = 1}}}}
        local spots = G.output_spots({hung = {block = 900, boxes = {}}})
        storage.blocks.list[900] = nil
        assert(#spots == 1 and spots[1].x == spot.x, 'its chests: ' .. serpent.line(spots))"#,
    )
    .await?;

    // A goal that has made all a brought pile gave is counted on by nobody.
    case(
        server,
        "spent_maker",
        r#"local L = mod('goals_ledger')
        local maker = {id = 'm9', kind = 'automate', item = 'iron-gear-wheel', recipe = 'iron-gear-wheel', rate = 60, surface = s.name, status = 'COMPLETE',
          spent = true, tasks = {}}
        table.insert(L.book(rec.id).list, maker)
        local plan = {recipes = {{item = 'iron-gear-wheel', rate = 10}}, raw = {}}
        local ok, _, _, counts = pcall(G.share_parts, rec, 'inserter', plan, {}, function() return {recipes = {}, raw = {{item = 'iron-gear-wheel', rate = 10}}} end)
        table.remove(L.book(rec.id).list)
        assert(ok, tostring(_))
        assert(not counts, 'counted on: ' .. serpent.line(counts))"#,
    )
    .await?;

    // A science column let go because a mod took something of it gives its lane to the labs back.
    case(
        server,
        "lane_freed",
        r#"local L = mod('goals_ledger')
        local pack = 'automation-science-pack'
        local was, at = rec.auto, rec.auto_at
        rec.auto, rec.auto_at = {science_lanes = {[pack] = 'south'}, science_head = 26, bus_slots = {['0'] = 'm12'}}, s.name
        local goal = {id = 'm12', kind = 'automate', item = pack, recipe = pack, rate = 30, surface = s.name, force = f.name, origin = 'PLAYER', status = 'ACTIVE',
          trace = {}, made = 0, units = {}, samples = {}, tasks = {{kind = 'RESEARCH', target = 'aie-no-such-technology', status = 'AVAILABLE'}},
          block = {bus = {slot = 0}, placed = true, science = {pack = pack, lane = 'south'}, cells = {}, recipes = {pack}, outputs = {}}}
        table.insert(L.book(rec.id).list, goal)
        local ok, err = pcall(G.forget_missing)
        local lanes = serpent.line(rec.auto.science_lanes)
        local freed = not rec.auto.science_lanes[pack]
        for i, g in ipairs(L.book(rec.id).list) do if g == goal then table.remove(L.book(rec.id).list, i) break end end
        rec.auto, rec.auto_at = was, at
        assert(ok, err)
        assert(freed, 'the lane stays taken: ' .. lanes)"#,
    )
    .await?;

    // The recipes goals have chosen are read from what they keep, not out of their trace's words.
    case(
        server,
        "chosen_kept",
        r#"local L = mod('goals_ledger')
        local goal = {id = 'm13', kind = 'automate', item = 'iron-gear-wheel', surface = s.name, status = 'ACTIVE', trace = {},
          tasks = {{kind = 'BUILD', target = 'iron-gear-wheel', item = 'iron-gear-wheel'}, {kind = 'BUILD', target = 'assembling-machine-1', item = 'iron-plate', executor = 'sort'}, {kind = 'VERIFY', target = 'iron-gear-wheel'}}}
        local hung = {id = 'm14', kind = 'automate', item = 'electronic-circuit', surface = s.name, status = 'ACTIVE', trace = {}, hung = {block = 0, boxes = {}},
          tasks = {{kind = 'BUILD', target = 'electronic-circuit', item = 'electronic-circuit', executor = 'hung'}}}
        local list = L.book(rec.id).list
        table.insert(list, goal) table.insert(list, hung)
        local ok, chosen = pcall(G.chosen_recipes, rec)
        table.remove(list) table.remove(list)
        assert(ok, tostring(chosen))
        assert(chosen['iron-gear-wheel'] == 'iron-gear-wheel' and not chosen['iron-plate'] and not chosen['electronic-circuit'], serpent.line(chosen))"#,
    )
    .await?;

    // No well anywhere: asking for less doesn't help, and isn't offered.
    step(
        server,
        "no_well",
        r#"e.teleport({0, 0}) e.insert{name = 'iron-plate', count = 500} e.insert{name = 'coal', count = 50}
        put('electric-energy-interface', -10, -10).power_production = 1000000 put('substation', -6, -6)
        local w = {} for x = -55, -45 do for y = 30, 45 do w[#w + 1] = {name = 'water', position = {x, y}} end end s.set_tiles(w)
        for x = 40, 45 do for y = 30, 35 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 100000} end end
        storage.measure = {goal = G.add(rec, 'plastic-bar', 20, 'PLAYER', nil, nil, true).id}"#,
    )
    .await?;
    wait_ticks(server, 2400).await?;
    case(
        server,
        "no_well",
        r#"local goal = G.get(rec.id, storage.measure.goal) local why = goal.status .. ': ' .. tostring(goal.reason)
        G.cancel(rec.id, goal) storage.measure = nil
        assert(why:find('NO_WELL', 1, true) and not why:find('ask for at most', 1, true), why)"#,
    )
    .await
}
