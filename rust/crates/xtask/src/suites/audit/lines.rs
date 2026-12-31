//! The audit's cases of lines and blocks: a run from a standing pole, what "what limits this" weighs and sees, and the
//! tier a goal's part has.
use super::{HEAD, case, wanted};
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};
use crate::{R, check};

/// Lua: the ground round the middle emptied, the pack too, and no goals.
const CLEAN: &str = "for _, x in pairs(s.find_entities_filtered{area = {{-58, -58}, {58, 58}}}) do if x ~= e then x.destroy() end end \
    mod('jobs').stop(rec) rec.built, rec.auto, storage.goals, storage.parts, storage.readings = {}, nil, {}, nil, nil e.clear_items_inside() ";

/// Lua: red-science-sized gears from a belt into one assembling-machine-2 and out to chests. `feed()` puts what feeds it,
/// `judge()` is the answer of "what limits this", read with the machines taken to be making all they can.
const GROUP: &str = r#"e.teleport({-30, 30})
    put('electric-energy-interface', 20, 20) for x = -9, 9, 9 do put('substation', x, 8) end
    for x = -12, 6 do local b = s.create_entity{name = 'transport-belt', position = {x + 0.5, 0.5}, direction = 4, force = f}
      b.get_transport_line(1).insert_at_back{name = 'iron-plate'} b.get_transport_line(2).insert_at_back{name = 'iron-plate'} end
    local m = put('assembling-machine-2', 0.5, 3.5) m.set_recipe('iron-gear-wheel')
    put('wooden-chest', 0.5, 6.5) put('wooden-chest', 1.5, 6.5) put('wooden-chest', -0.5, 6.5)
    for dx = -1, 1 do s.create_entity{name = 'bulk-inserter', position = {0.5 + dx, 5.5}, direction = 0, force = f} end
"#;

const JUDGE: &str = r#"local J = mod('group_judge') local was = J.WINDOW J.WINDOW = 0 storage.readings = nil J.ask(rec, 0.5, 3.5)
    local r, faked = storage.readings[rec.id], false
    for _ = 1, 3000 do J.tick() if r.stage == 'watch' and r.watch and not faked then faked = true for _, x in ipairs(r.watch.machines) do x.finished = -100000 end end if r.done then break end end
    J.WINDOW, storage.readings = was, nil
    local said = table.concat(r.answer or {'no answer at stage ' .. r.stage}, ' ')
"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    // A shorter-reaching pole stands at the network's end and the pole to lay is a longer one: the first of the run is
    // within the standing one's wire, by the way a column is wired again and by a plain line.
    case(
        server,
        "wire_hop",
        &[CLEAN, r#"put('electric-energy-interface', 0, -2) local src = put('small-electric-pole', 0.5, 0.5)
        local cells, h, P = mod('cells'), mod('autopilot_helpers').H, mod('poles')
        local reach = P.wire_of('small-electric-pole')
        local b = {poles = {{x = 40.5, y = 0.5}}, line = {}, kit = {pole = 'medium-electric-pole'}}
        assert(cells.relink(rec, h, b) and b.line[1], 'no line')
        local hop = mod('util').distance(src.position, b.line[1])
        assert(hop <= reach, 'the first pole is ' .. hop .. ' from a pole reaching ' .. reach)
        local line = P.line(e, src.position, {x = 40.5, y = 0.5}, P.wire_of('medium-electric-pole') - 0.5, {}, 'medium-electric-pole')
        assert(line and mod('util').distance(src.position, line[1]) <= reach, serpent.line(line))"#].concat(),
    )
    .await?;
    // A faster machine is weighed with the modules the standing one has.
    case(
        server,
        "judge_modules",
        &[CLEAN, GROUP, r#"for dx = -1, 1 do s.create_entity{name = 'bulk-inserter', position = {0.5 + dx, 1.5}, direction = 0, force = f} end
        assert(m.get_module_inventory().insert{name = 'speed-module-3', count = 2} == 2, 'modules')
        "#, JUDGE, r#"assert(said:find('assembling%-machine%-3s in place of the assembling%-machine%-2s, their modules moved over, it would give'), said)
        -- (A reading under way as the mod is updated holds the old build's check, its errors sentences: dropped with what mods change.)
        local J = mod('group_judge')
        storage.readings = {[rec.id] = {stage = 'check', at = {x = 0.5, y = 3.5}, surface = s, force = f,
          checking = {result = {errors = {'the inserter at (1,2) takes from nothing'}}}}}
        local kept = {} for k, v in pairs(storage) do kept[k] = v end
        mod('kept').changed('mods')
        assert(storage.readings == nil, 'a reading of the old build is kept')
        for k, v in pairs(kept) do if k ~= 'readings' then storage[k] = v end end -- (the other cases' caches)
        assert(J.ask(rec, 0.5, 3.5).looking, 'not read anew') J.tick() storage.readings = nil"#].concat(),
    )
    .await?;
    // A river five wide across a run, wherever it lies: the run gets over it.
    case(
        server,
        "wire_river",
        &[CLEAN, r#"local P, lost = mod('poles'), {}
        local function ground(name, y) local t = {} for x = -58, 57 do for dy = 0, 4 do t[#t + 1] = {name = name, position = {x, y + dy}} end end s.set_tiles(t, true, false) end
        for y = -30, 26 do
          ground('water', y)
          local line = P.line(e, {x = 0.5, y = 50.5}, {x = 0.5, y = -50.5}, P.wire_of('medium-electric-pole') - 0.5, {}, 'medium-electric-pole', true)
          if not line then lost[#lost + 1] = y end
          ground('grass-1', y)
        end
        assert(#lost == 0, 'no way past water at y ' .. table.concat(lost, ' '))"#].concat(),
    )
    .await?;
    // A faster machine's own productivity counts in what it would give.
    case(
        server,
        "step_own",
        &[CLEAN, r#"if not prototypes.entity.foundry then return end
        local F, m = mod('block_facts'), put('assembling-machine-2', 0.5, 0.5)
        local recipe = f.recipes['iron-gear-wheel'] m.set_recipe(recipe.name)
        local out = F.step_as(F.standing_step(m, 'iron-gear-wheel', recipe), m, prototypes.entity.foundry, 'iron-gear-wheel', recipe)
        assert(math.abs(out.yield - 1.5) < 1e-9, out.yield)"#].concat(),
    )
    .await?;
    // The spot search for an electric drill tries every spot round the ore: it never walks round water for any of them.
    case(
        server,
        "spot_no_walk",
        &[CLEAN, r#"local t = {} for x = -58, 57 do for y = -30, -11 do t[#t + 1] = {name = 'water', position = {x, y}} end end s.set_tiles(t, true, false)
        put('electric-energy-interface', 0, -42) put('small-electric-pole', 0.5, -39.5)
        for x = -5, 5 do for y = 5, 15 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 1000} end end
        local U = mod('util') local real, n = U.can_build, 0
        U.can_build = function(...) n = n + 1 return real(...) end
        local ok, plan = pcall(mod('autopilot_electric').epair_spot, rec, {drill = {position = {x = 0.5, y = 10.5}}, ore = 'coal', kind = 'chest'})
        U.can_build = real
        s.set_tiles((function() for _, x in ipairs(t) do x.name = 'grass-1' end return t end)(), true, false)
        assert(ok, plan) assert(not plan, 'a way over the sea')
        assert(n < 6000, 'can_build ' .. n .. ' times')"#].concat(),
    )
    .await?;
    // A column whose only room is across a river: found, its poles round; across a sea it says what is in the way.
    case(
        server,
        "column_river",
        &[CLEAN, r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
        for _, x in ipairs({'big-electric-pole', 'substation'}) do f.recipes[x].enabled = false end
        for _, x in ipairs({'assembling-machine-1', 'inserter', 'long-handed-inserter', 'wooden-chest', 'transport-belt', 'medium-electric-pole'}) do e.insert{name = x, count = 60} end
        e.teleport({-40, -40}) put('electric-energy-interface', 0, -2) put('small-electric-pole', 0.5, 0.5) h.state(rec).home = {x = 0, y = 0}
        local function water(name, y0, wide) local t = {} for x = -58, 57 do for y = y0, y0 + wide - 1 do t[#t + 1] = {name = name, position = {x, y}} end end s.set_tiles(t, true, false) end
        for x = -50, 50, 2 do for y = -50, 8 do if (y < -4 or y > 1 or x < -2 or x > 2) and s.can_place_entity{name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = f} then put('stone-wall', x + 0.5, y + 0.5) end end end
        local function ask(y0, wide)
          -- (The walls on the water go with it.)
          for _, w in pairs(s.find_entities_filtered{name = 'stone-wall', area = {{-58, y0}, {58, 58}}}) do w.destroy() end
          water('water', y0, wide)
          local goal = {id = 'g77', item = 'iron-gear-wheel', site = {x = 0, y = y0 + wide + 9}}
          local col, why, looking
          for _ = 1, 600 do
            storage.tick_budget, storage.outpost_turn = nil, nil
            col, why, looking = cells.find_column(rec, h.state(rec), {'iron-gear-wheel'}, 'iron-gear-wheel', {'assembling-machine-1'}, h, nil, goal)
            if col or (why and not looking) then break end
          end
          water('grass-1', y0, wide)
          return col, why
        end
        local lost = {}
        for y0 = 3, 9 do
          local col = ask(y0, 5)
          if not (col and col.area.left_top.y >= y0 + 5) then lost[#lost + 1] = y0 end
        end
        local col, why = ask(3, 12)
        for _, x in ipairs({'big-electric-pole', 'substation'}) do f.recipes[x].enabled = true end
        assert(#lost == 0, 'no column across the river at y ' .. table.concat(lost, ' '))
        assert(not col or col.area.left_top.y < 3, 'a column across the sea')
        assert(col or why.code == 'column_no_pole_way', serpent.line(why))"#].concat(),
    )
    .await?;
    loader(server).await?;
    // A goal's part keeps the name and quality of what stands there now.
    case(
        server,
        "part_tiers",
        &[CLEAN, r#"local P = mod('parts')
        local m = put('assembling-machine-1', 0.5, 0.5)
        local goal = {id = 'g5', status = 'ACTIVE', surface = s.name, tasks = {}, trace = {}}
        P.bind(rec.id, goal, m)
        local q = prototypes.quality.uncommon and 'uncommon' or 'normal'
        local new = s.create_entity{name = 'assembling-machine-2', position = m.position, force = f, quality = q, fast_replace = true, spill = false}
        P.built(new)
        local name, quality = P.tier_at(goal, {x = 0.5, y = 0.5})
        assert(name == 'assembling-machine-2' and quality == q, tostring(name) .. ' ' .. tostring(quality))
        assert(P.on_spot(s, f, 'assembling-machine-1', {x = 0.5, y = 0.5}) == new, 'the upgraded one is still the machine of its spot')"#].concat(),
    )
    .await
}

/// A machine a loader feeds isn't fed by hand. (The loader takes hold of the machine a few ticks after it is built.)
async fn loader(server: &Server) -> R<()> {
    if !wanted("judge_loader") {
        return Ok(());
    }
    let run = async |code: &str| {
        modl(
            server,
            &format!("local ok, err = pcall(function() {HEAD}{code} end) rcon.print(ok and 'ok' or tostring(err))"),
        )
        .await
    };
    let built = run(&[CLEAN, GROUP, "s.find_entity('transport-belt', {0.5, 0.5}).direction = 8 assert(s.create_entity{name = 'loader-1x1', position = {0.5, 1.5}, direction = 8, type = 'input', force = f}, 'a loader')"].concat()).await?;
    check!("audit", built.trim() == "ok", "judge_loader: {built}");
    wait_ticks(server, 60).await?;
    let out = run(&["local m = s.find_entity('assembling-machine-2', {0.5, 3.5}) local _, loaders = mod('feeders').giving(m) assert(#loaders == 1, 'the loader holds nothing') ", JUDGE,
        "assert(not said:find('fed by hand') and not said:find(\"can't follow\") and said:find('making about'), said)"].concat())
    .await?;
    check!("audit", out.trim() == "ok", "judge_loader: {out}");
    println!("ok judge_loader");
    Ok(())
}
