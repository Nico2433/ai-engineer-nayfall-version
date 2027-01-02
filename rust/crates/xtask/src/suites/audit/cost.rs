//! What the work done unasked may cost, and what an answer kept for later must not say.
use super::{HEAD, case, wanted};
use crate::server::Server;
use crate::suites::util::modl;
use crate::{R, timing};

/// `code` leaves a function `go`: called over and over beside the yardstick (`work` ms, about what one call takes on a quiet
/// host), the best of them under `limit` ms as a quiet host would take it.
async fn timed(server: &Server, name: &str, limit: f64, work: f64, code: &str) -> R<()> {
    if !wanted(name) {
        return Ok(());
    }
    timing::retrying(async || {
        let yard = timing::yard(work);
        let out = modl(
            server,
            &format!(
                "local go, clean local ok, err = pcall(function() {HEAD}{code} end) if not ok then rcon.print(tostring(err)) return end \
                 for _ = 1, 12 do {yard}local p = helpers.create_profiler() go() p.stop() rcon.print({{'', p}}) end if clean then clean() end"
            ),
        )
        .await?;
        let samples = timing::sections(&out, "Duration: ");
        crate::check!("audit", samples.iter().map(Vec::len).eq([1; 12]), "{name}: {out}");
        let least = timing::paced(name, work, &timing::repeats(&samples))[0];
        println!("  {name}: {least:.2} ms (limit {limit})");
        timing::check("audit", name, least < limit, format!("{name}: {least:.2} ms, limit {limit}"))
    })
    .await?;
    println!("ok {name}");
    Ok(())
}

pub(super) async fn cases(server: &Server) -> R<()> {
    // The tables a plan's machine choice reads are made ahead, a slice a tick, so that no ask makes them all at once.
    case(
        server,
        "tables_ahead",
        r#"assert(mod('plan_machines').warm(1), "not made ahead")
           assert(mod('plan_machines').standing(1).open.crafting, "no machine tables ahead")"#,
    )
    .await?;

    // The research that would give a burner its fuel is looked for by walking every technology: a search asks it for what it
    // shows, once a burner, not for every recipe it weighs.
    if super::columns::space_age(server, "hint_once").await? {
        case(
            server,
            "hint_once",
            r#"local planet = game.planets.fulgora if not planet.surface then planet.create_surface() end
            f.reset_technologies()
            local g = G.game_graph(f, planet.surface, {x = 0, y = 0})
            local asked, old = 0, g.doing_hint
            g.doing_hint = function(want) asked = asked + 1 return old(want) end
            local shown, burners = 0, {}
            for _, item in ipairs({"accumulator", "automation-science-pack", "artillery-turret", "asteroid-collector"}) do
              local p = G.resolve(g, item, 10, {supplied = G.supplied_here(g, item)})
              for _, b in ipairs(p.blockers) do
                if b.code == "NEEDS_IMPORT" and b.fuel then shown = shown + 1 burners[b.fuel] = true end
              end
            end
            assert(shown > 0, "no item here needs a fuel from elsewhere")
            assert(asked <= table_size(burners), "the hint was asked " .. asked .. " times for " .. table_size(burners) .. " burners")"#,
        )
        .await?;
    }
    // A reading of one surface says nothing of the next: a ship has no pollution, the planet it lands on has.
    case(
        server,
        "pollution_surface",
        r#"local P, home = mod('pollution'), {x = 0, y = 0}
        s.peaceful_mode = false
        local nest = s.create_entity{name = "biter-spawner", position = {48, 48}, force = "enemy"} assert(nest)
        local other = game.create_surface("aie-clean", {width = 64, height = 64}) other.request_to_generate_chunks({0, 0}, 1) other.force_generate_chunk_requests()
        other.peaceful_mode = true
        rec.pollution = nil
        assert(e.teleport({0, 0}, other)) local there = P.status(rec, home).off
        assert(e.teleport({0, 0}, s)) local here = P.status(rec, home)
        assert(there and not here.off, "the reading of the surface before is used here")
        assert(P.status(rec, home) == here, "and this one's is kept")
        nest.destroy() game.delete_surface(other) rec.pollution = nil s.peaceful_mode = true"#,
    )
    .await?;

    // Whether the robots' network has what it lacks made is asked for a build's ghosts together: a look round each chest once, not once a ghost.
    case(
        server,
        "network_asked_once",
        r#"local J, F = mod('jobs'), mod('core/feeders')
        put('electric-energy-interface', 26, 0) put('substation', 5, 0)
        local port = put('roboport', 0, 0) port.energy = port.electric_buffer_size port.insert{name = 'construction-robot', count = 5}
        for x = 8, 17 do
          put('passive-provider-chest', x + 0.5, 8.5) local arm = put('inserter', x + 0.5, 9.5) arm.direction = defines.direction.south put('steel-chest', x + 0.5, 10.5)
        end
        for i = 0, 39 do assert(s.create_entity{name = 'entity-ghost', inner_name = i % 2 == 0 and 'iron-chest' or 'wooden-chest', position = {-20.5 + i, 20.5}, force = f}) end
        local looks, giving = 0, F.giving
        F.giving = function(...) looks = looks + 1 return giving(...) end
        rec.job = nil
        local ok, err = pcall(J.start, rec, 'ghosts', {x = 0, y = 20, radius = 30, no_drills = true})
        F.giving = giving
        local lack = rec.job and table.concat(rec.job.robots_lack or {}, ',')
        J.cancel(rec) rec.no_drills = nil
        for _, x in ipairs(s.find_entities_filtered{area = {{-30, -10}, {30, 30}}, force = f}) do if x.type ~= 'character' then x.destroy() end end
        assert(ok, tostring(err))
        assert(lack == 'iron-chest,wooden-chest', "the robots lack " .. tostring(lack))
        assert(looks > 0 and looks <= 12, looks .. " looks for 40 ghosts and 10 chests")"#,
    )
    .await?;

    // The same reason again waits longer; a change wakes it at once.
    case(
        server,
        "idle",
        r#"local A, util = mod('autopilot'), mod('util')
        local st = mod('autopilot_core').state(rec)
        st.idle = nil
        local waits = {}
        for i = 1, 6 do A.back_off(rec, "waiting for " .. i .. " iron-plate") waits[i] = st.idle.wait end
        assert(table.concat(waits, ",") == "30,60,120,240,300,300", table.concat(waits, ","))
        A.back_off(rec, "something else") assert(st.idle.wait == 30, "a new reason starts over")
        A.back_off(rec, {code = "line_planning", item = "iron-plate", belt = true}) assert(st.idle == nil, "a search never waits")
        A.back_off(rec, {code = "steam_shore_search"}) assert(st.idle == nil, "the pump's search never waits")
        local function woken(what, change)
          local was = A.idle_stamp(rec) change() assert(A.idle_stamp(rec) ~= was, what .. " doesn't wake it")
        end
        woken("research", function() f.technologies["automation"].researched = false f.technologies["automation"].researched = true end)
        woken("a goal", function() G.touch({id = "g1", surface = s.name, status = "CANCELLED"}, 0) end)
        storage.keep_busy = {[0] = true} storage.ai_turn = {}
        st.idle = nil A.back_off(rec, "x") st.idle.till = game.tick + 300 st.status, st.pause_until = "sentinel", nil
        A.tick()
        assert(st.status == "sentinel", "it decided while waiting")
        util.stir() A.tick()
        assert(st.status ~= "sentinel", "a change didn't make it decide")
        -- A building: only on its own surface, for its own force, and two seconds after its last look.
        local other = game.create_surface("aie-idle", {width = 64, height = 64}) other.request_to_generate_chunks({0, 0}, 1) other.force_generate_chunk_requests()
        local function decides(looked, on, force)
          st.idle, st.status = nil, "sentinel" A.back_off(rec, "x")
          st.idle.till, st.idle.looked, st.pause_until = game.tick + 300, game.tick - looked, nil
          local chest = on.create_entity{name = "wooden-chest", position = {5.5, -8.5}, force = force, raise_built = true} assert(chest)
          A.tick() chest.destroy()
          return st.status ~= "sentinel"
        end
        assert(not decides(200, other, f), "a building on another surface woke it")
        assert(not decides(200, s, "neutral"), "a building of others woke it")
        assert(not decides(119, s, f), "a building woke it at once")
        assert(decides(120, s, f), "a building on its surface didn't wake it")
        game.delete_surface(other)
        storage.keep_busy = {} st.idle = nil"#,
    )
    .await?;

    // What can be had is answered for the square asked from, never with another square's answer; a question that raises ends
    // there, and one for a square left behind isn't looked at.
    server.expect_fault("raised by the test");
    case(
        server,
        "had_here",
        r#"local H, R = mod('handcraft'), mod('reach')
        storage.had_here, storage.had_open, storage.had_budget = nil, nil, nil
        local item, near = "stone", s.create_entity{name = "stone", position = {-4.5, -4.5}, amount = 500}
        local function settled() for _ = 1, 100 do storage.had_budget = nil local had = H.had_here(e)(item) if had ~= nil then return had end end end
        e.teleport({0, 0}) assert(settled() == true, "stone is had beside its ore")
        assert(e.teleport({0, 3000}))
        storage.had_budget = {tick = game.tick, left = 0}
        local first = H.had_here(e)(item) assert(first ~= true, "3,000 tiles away it was told what the first place has")
        assert(settled() == false, "and there is none there")
        storage.had_budget = {tick = game.tick, left = 0}
        e.teleport({0, 0}) assert(H.had_here(e)(item) == true, "the first place keeps its answer")
        storage.had_budget = nil
        storage.had_here.p = {tick = game.tick, surface = s.index, items = {}}
        storage.had_open["p|stone"] = {place = "p", rev = 0, item = "stone", force = f.index, surface = s.index, at = {x = 16, y = 16}}
        local makeable = R.makeable
        R.makeable = function() error("raised by the test") end
        local ok, err = pcall(R.had_tick) R.makeable = makeable
        assert(ok, "a question that raises stops the tick: " .. tostring(err))
        assert(not storage.had_open["p|stone"] and storage.had_here.p.items.stone.had == false, "it ends there, with a no")
        storage.had_here.p.tick = game.tick - 601
        storage.had_open["p|stone"] = {place = "p", rev = 1, item = "stone", force = f.index, surface = s.index, at = {x = 16, y = 16}}
        R.had_tick() assert(not storage.had_open["p|stone"] and storage.had_here.p.items.stone.rev == 0, "a square left behind isn't looked at")
        near.destroy() storage.had_here, storage.had_open = nil, nil"#,
    )
    .await?;

    // A question about ores is one search of the map: towers are looked for only where a plant could be their crop, and once for
    // every such question from a spot.
    case(
        server,
        "source_searches",
        r#"local S, searches = mod('sources'), 0
        local function counted(method) return function(q) searches = searches + 1 return s[method](q) end end
        local spy = {name = s.name, count_entities_filtered = counted("count_entities_filtered"), find_entities_filtered = counted("find_entities_filtered")}
        local plant -- (none without Space Age: then the ore alone is asked)
        for n in pairs(prototypes.get_entity_filtered{{filter = "type", type = "plant"}}) do if not plant or n < plant then plant = n end end
        local made = {s.create_entity{name = "iron-ore", position = {6.5, 6.5}, amount = 100}}
        assert(made[1])
        local function asked(key, name) searches = 0 assert(S.present(spy, key, {name}, {x = 0, y = 0}), name .. " is there") return searches end
        storage.sources_seen = nil
        local ore = asked("test:ore", "iron-ore")
        assert(ore == 1, "searches for a question about ore: " .. ore)
        if plant then
          made[2] = assert(s.create_entity{name = plant, position = {-20, -20}})
          local first, second = asked("test:plant", plant), asked("test:again", plant)
          assert(first == 2 and second == 1, "searches for a plant, and a plant again: " .. first .. ", " .. second)
        end
        for _, m in ipairs(made) do m.destroy() end storage.sources_seen = nil"#,
)
    .await?;

    // Answers nobody asked for in minutes aren't all searched for again in the tick that next asks (with 280 mods that was 134
    // searches and 120 ms): one is, the rest are served as they stood and each asked again in a tick of its own.
    case(
        server,
        "old_answers",
        r#"local S, searches, o = mod('sources'), 0, {x = 0, y = 0}
        local function counted(method) return function(q) searches = searches + 1 return s[method](q) end end
        local spy = {name = s.name, index = s.index, count_entities_filtered = counted("count_entities_filtered"), find_entities_filtered = counted("find_entities_filtered"), is_chunk_generated = function(c) return s.is_chunk_generated(c) end}
        local ore = assert(s.create_entity{name = "iron-ore", position = {6.5, 6.5}, amount = 100})
        storage.sources_seen, storage.sources_open, storage.sources_refresh = nil, nil, nil
        local function ask(i) return S.present(spy, "test:old" .. i, {"iron-ore"}, o) end
        for i = 1, 3 do assert(ask(i), "the ore is there") end
        ore.destroy()
        for _, v in pairs(storage.sources_seen) do if type(v) == "table" then v.till = game.tick - 100000 end end
        storage.sources_seen.swept, storage.sources_refresh, searches = nil, nil, 0
        local got = {ask(1), ask(2), ask(3)}
        assert(searches == 1, "searches in the tick that asks after a long while: " .. searches)
        assert(not got[1] and got[2] and got[3], "one asked afresh, the others as they stood: " .. serpent.line(got))
        S.refresh_one() S.refresh_one()
        assert(not ask(2) and not ask(3) and not next(storage.sources_open or {}), "the others, asked again a tick at a time")
        storage.sources_seen, storage.sources_open = nil, nil"#,
    )
    .await?;

    // The question before each building put down by hand, on flat ground with a few machines about. (0.44 ms.)
    timed(
        server,
        "shut_cost",
        1.0,
        0.5,
        r#"local made = {} e.teleport({0, 0})
        for i = 0, 3 do made[#made + 1] = put("stone-furnace", -8 + i * 4, 6) end
        local S, box = mod('shut_in'), {left_top = {x = 2, y = -1}, right_bottom = {x = 4, y = 1}}
        go = function() assert(S.stand(e, box) == nil) end
        clean = function() for _, m in ipairs(made) do m.destroy() end end"#,
    )
    .await?;

    // The same question in a lane between rows of assemblers with their inserters and belts: from beside the footprint, from in it,
    // and shut in by walls across the lane both ways (the ground has to be read then). (0.01, 0.01 and 1.8 ms.) And the lane built
    // up, a furnace in it each way, so that no way out is straight: from beside the footprint and from in it.
    for (name, limit, work, more) in [
        (
            "stand_lane",
            0.3,
            0.1,
            "go = function() S.stand(e, box) end",
        ),
        (
            "stand_lane_in",
            2.0,
            0.2,
            "e.teleport({4, 0}) go = function() assert(S.stand(e, box)) end",
        ),
        (
            "stand_walled",
            6.0,
            2.0,
            "for y = -20, 20 do for _, x in ipairs({-5, 6}) do local p = {x + 0.5, y + 0.5} \
             if s.can_place_entity{name = 'stone-wall', position = p, force = f} then made[#made + 1] = put('stone-wall', p[1], p[2]) end end end \
             go = function() S.stand(e, box) end",
        ),
        (
            "stand_built",
            4.0,
            0.5,
            "for _, x in ipairs({-6, 10}) do made[#made + 1] = put('stone-furnace', x, 0) end \
             assert(not mod('walkable').straight_out(e, e.position, box)) go = function() assert(S.stand(e, box) == nil) end",
        ),
        (
            "stand_built_in",
            8.0,
            2.0,
            "for _, q in ipairs({{-3, 0}, {11, 0}, {1, 2}, {7, 2}}) do made[#made + 1] = put('stone-furnace', q[1], q[2]) end e.teleport({4, 0}) \
             local W = mod('walkable') \
             for _, q in ipairs({{box.right_bottom.x + 1.05, 0}, {box.left_top.x - 1.05, 0}, {4, box.right_bottom.y + 1.05}, {4, box.left_top.y - 1.05}}) do \
               local to = {x = q[1], y = q[2]} \
               assert(not (W.straight(e, e.position, to) and W.straight_out(e, to, box)), 'a spot beside the box does') end \
             go = function() local spot = assert(S.stand(e, box)) assert(not W.straight_out(e, spot, box), 'the ground was not read') end",
        ),
    ] {
        let code = format!(
            r#"local made = {{}} e.teleport({{0.5, 0.5}})
            for row = -2, 2 do local y = row * 9 + 5 for x = -12, 12, 3 do
              made[#made + 1] = put("assembling-machine-1", x + 0.5, y + 0.5)
              made[#made + 1] = put("inserter", x + 0.5, y + 2.5) made[#made + 1] = put("inserter", x + 0.5, y - 1.5) end
              for x = -14, 14 do made[#made + 1] = put("transport-belt", x + 0.5, y + 3.5) end end
            local S, box = mod('shut_in'), mod('geometry').footprint(prototypes.entity['stone-furnace'], {{x = 4, y = 0}}, 0, 0)
            {more}
            clean = function() for _, m in ipairs(made) do m.destroy() end end"#
        );
        timed(server, name, limit, work, &code).await?;
    }

    // A walk the pathfinder says no to asks whether the engineer is shut in: on open ground (the flood in tiles reaches its edge),
    // in rings of lamps, which it may not take (the whole pocket is read), and in the same of its own walls (one is chosen,
    // and the ways to it and out are found), 40 by 20 and 100 by 100. One call is one tick's share of a look.
    // A ring of 10 (the engineer at one end, past the fine ground) is read for its own 100 tiles and the blocks round them.
    for (name, w, h, block) in [
        ("shut_open", 0, 0, "small-lamp"),
        ("shut_ten", 10, 10, "stone-wall"),
        ("shut_far", 40, 20, "small-lamp"),
        ("shut_huge", 100, 100, "small-lamp"),
        ("shut_wall", 40, 20, "stone-wall"),
        ("shut_huge_wall", 100, 100, "stone-wall"),
    ] {
        let code = format!(
            r#"local made = {{}} local w, h = {w}, {h} e.teleport({{"{name}" == "shut_ten" and -4.5 or 0.5, 0.5}})
            if w > 0 then local l, t = -math.floor(w / 2), -math.floor(h / 2)
              for x = l - 1, l + w do made[#made + 1] = put("{block}", x + 0.5, t - 0.5) made[#made + 1] = put("{block}", x + 0.5, t + h + 0.5) end
              for y = t, t + h - 1 do made[#made + 1] = put("{block}", l - 0.5, y + 0.5) made[#made + 1] = put("{block}", l + w + 0.5, y + 0.5) end end
            local S = mod('shut_in')
            go = function() S.start(rec) rec.escape = nil end
            rec.looking = nil local tiles, blocks
            local got = S.start(rec) for _ = 1, 400 do if got == "looking" then got = S.start(rec)
              local look = rec.looking if look and look.shut and not tiles then tiles, blocks = table_size(look.shut.seen), table_size(look.ground.read) end end end
            assert("{name}" ~= "shut_ten" or (tiles == 100 and blocks <= 4), "{name}: " .. tostring(tiles) .. " tiles, " .. tostring(blocks) .. " blocks")
            helpers.write_file("look.txt", "SEEN {name} " .. tostring(tiles) .. " " .. tostring(blocks) .. "\n", true)
            assert((got == nil) == (w == 0) and got ~= "looking", tostring(got)) assert(w == 0 or (rec.escape ~= nil) == ("{block}" == "stone-wall"), tostring(got)) rec.escape = nil
            clean = function() rec.looking = nil for _, m in ipairs(made) do m.destroy() end end"#
        );
        timed(server, name, 8.0, 2.5, &code).await?;
    }

    // The order of a column's cells, asked in one call before a place is looked for: military science at 60 a minute is 32 cells
    // (2 ms; each try laid out as a column took 330, and 60 cells seconds), ten times that is stopped by its count of work (18).
    for (name, times, limit, work) in [
        ("column_order_32", 1, 30.0, 2.0),
        ("column_order_320", 10, 60.0, 16.0),
    ] {
        let code = format!(
            r#"local recipes, machines = {{}}, {{}}
            for _, r in ipairs({{{{"steel-plate", 4}}, {{"firearm-magazine", 1}}, {{"piercing-rounds-magazine", 2}}, {{"grenade", 4}}, {{"stone-brick", 16}},
              {{"stone-wall", 1}}, {{"military-science-pack", 4}}}}) do
              for _ = 1, r[2] * {times} do
                recipes[#recipes + 1] = r[1]
                machines[#machines + 1] = (r[1] == "steel-plate" or r[1] == "stone-brick") and "stone-furnace" or "assembling-machine-3"
              end
            end
            go = function() -- (made anew: it keeps its last answer)
              local sh = {{}} mod('cells_geometry').init({{}}, sh)
              local order = sh.arrange(recipes, machines, true, true, "military-science-pack", true)
              assert(#order == #recipes)
            end"#
        );
        timed(server, name, limit, work, &code).await?;
    }

    // A lab's place by the base's forty nearest poles, with room for a pole everywhere and for a lab nowhere: a share a decision, and
    // the same no in the end. (19 ms; asking every spot anew for each pole took 342.)
    timed(
        server,
        "lab_spot_cost",
        32.0,
        20.0,
        r#"local made = {}
        local st, lab = mod('autopilot_core').state(rec), mod('autopilot_science').powered_lab
        local function add(n, x, y) made[#made + 1] = put(n, x, y) return made[#made] end
        e.teleport({0, 0}) st.home, st.lab_spot, st.lab_look = {x = 0, y = 0}, nil, nil
        f.recipes["lab"].enabled, f.recipes["small-electric-pole"].enabled = true, true
        for x = -3, 4 do for y = -2, 2 do add("small-electric-pole", x * 7 + 0.5, y * 7 + 0.5) end end
        local power = mod('power') local pole_load = power.pole_load power.pole_load = function() return 0 end -- (power to spare)
        for x = -48, 48, 2 do for y = -34, 34, 2 do
          if s.can_place_entity{name = "wooden-chest", position = {x - 0.5, y - 0.5}, force = f} then add("wooden-chest", x - 0.5, y - 0.5) end
        end end
        local why, final
        go = function() local action action, why, final = lab(rec, {count = {}}) assert(not action, "a place was found") end
        clean = function()
          local looks = 12
          while not final and looks < 60 do go() looks = looks + 1 end
          -- With room by one of the last of them, that is the place.
          for _, c in ipairs(s.find_entities_filtered{name = "wooden-chest", area = {{22, 15}, {27, 20}}}) do c.destroy() end
          st.lab_look = nil
          for _ = 1, 50 do if not st.lab_spot then pcall(lab, rec, {count = {}}) end end
          local at = st.lab_spot and st.lab_spot.lab
          power.pole_load = pole_load
          for _, m in ipairs(made) do if m.valid then m.destroy() end end st.home, st.lab_spot, st.lab_look = nil, nil, nil
          rcon.print("after " .. looks .. " looks: " .. tostring(why))
          assert(final and why and mod('words.init').say(why):find("no room"), "it never ends") assert(looks > 12, "looked at whole")
          assert(at and at.x > 22 and at.x < 27 and at.y > 15 and at.y < 20, "the one place with room: " .. serpent.line(at))
        end"#,
    )
    .await?;

    // Ten seconds of choosing the gun in hand, one of its guns with nothing loaded and an enemy in reach: what could be crafted
    // isn't asked. Who reports the roles does ask, and says what the empty gun is.
    case(
        server,
        "gun_slot",
        r#"local K, H = mod('kit'), mod('handcraft')
        e.teleport({0, 0}) e.clear_items_inside()
        local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
        guns.insert{name = "submachine-gun"} guns.insert{name = "rocket-launcher"}
        ammo.insert{name = "firearm-magazine", count = 10} e.get_main_inventory().insert{name = "iron-plate", count = 200}
        assert(not ammo[2].valid_for_read, "the launcher is empty")
        local biter = s.create_entity{name = "small-biter", position = {8, 0}, force = "enemy"} biter.disabled_by_script = true
        local count, asked = H.count, 0
        H.count = function(...) asked = asked + 1 return count(...) end
        e.selected_gun_index = 2
        local ok, err = pcall(function() for _ = 1, 40 do mod('engineer').select_gun(rec) end end)
        local shooting, list = asked, K.slot_roles(e)
        H.count = count
        local index, engaged = e.selected_gun_index, rec.engage and rec.engage.slot
        biter.destroy() rec.engage = nil e.clear_items_inside()
        assert(ok, err)
        assert(shooting == 0, "asked what can be crafted " .. shooting .. " times in ten seconds")
        assert(index == 1 and engaged == 1, "the loaded gun is in hand: " .. index .. ", " .. tostring(engaged))
        assert(asked == 0 and #list == 2 and list[1].role == "not weighed yet" and list[2].ammo == nil, serpent.line(list))
        -- (And the gun roles of a status read no enemies, being those the arming wrote; its stock lines read them once a radius.)
        local T = mod('knowledge/threat') local read, looks = T.enemies, 0
        T.enemies = function(...) looks = looks + 1 return read(...) end
        e.insert{name = "submachine-gun"}
        local ok1, err = pcall(K.slot_roles, e)
        local roles = looks
        local ok2, said = pcall(K.summary, rec)
        T.enemies = read e.clear_items_inside()
        assert(ok1 and roles == 0, "enemies read " .. roles .. " times for the gun roles: " .. tostring(err))
        assert(ok2 and looks <= 2, "enemies read " .. looks .. " times for a status: " .. tostring(said))"#,
    )
    .await?;

    // One look at the kit asks once of each thing how many could be made, and says what it says asking every time.
    case(
        server,
        "kit_look",
        r#"local K, H = mod('kit'), mod('handcraft')
        e.clear_items_inside()
        for n, i in pairs({["iron-plate"] = 400, ["copper-plate"] = 400, ["submachine-gun"] = 1, pistol = 2, ["firearm-magazine"] = 900, ["gun-turret"] = 9,
          ["stone-wall"] = 20}) do e.insert{name = n, count = i} end
        local can, asked, most = H.can, {}, 0
        H.can = function(x, r) local n = type(r) == "string" and r or r.name asked[n] = (asked[n] or 0) + 1 most = math.max(most, asked[n]) return can(x, r) end
        local ok, quick = pcall(K.hoard, rec) local once, look = most, H.look
        asked, most, H.look = {}, 0, function(_, fn, ...) return fn(...) end
        local ok2, slow = pcall(K.hoard, rec)
        H.can, H.look = can, look e.clear_items_inside()
        assert(ok and ok2, tostring(quick) .. tostring(slow))
        assert(serpent.line(quick) == serpent.line(slow), serpent.line(quick) .. " / " .. serpent.line(slow))
        assert(#quick > 0 and once == 1 and most > 1, "asked " .. once .. " times, " .. most .. " without the look")"#,
    )
    .await?;

    // Whether a recipe is a hand's is worked out once (prototypes only); whether it is researched is read every time.
    case(
        server,
        "hand_once",
        r#"local H = mod('handcraft') local by_hand, asked = H.by_hand, 0
        local function all()
          local n = 0
          for name, r in pairs(f.recipes) do
            local want = r.enabled and by_hand(r, e.prototype.crafting_categories)
            assert(H.can(e, r) == want, name .. " can be made: " .. tostring(want))
            if want then n = n + 1 end
          end
          return n
        end
        local before = all()
        H.by_hand = function(...) asked = asked + 1 return by_hand(...) end
        local r = f.recipes["lab"] local was = r.enabled
        r.enabled = not was local after = all() r.enabled = was
        H.by_hand = by_hand
        assert(asked == 0, "worked out again " .. asked .. " times")
        assert(after == before + (was and -1 or 1), "a recipe turned on or off shows at once: " .. before .. " to " .. after)"#,
    )
    .await?;

    // A finished goal is looked at less often: a machine of it gone without a word is seen within a few seconds, and one
    // with something still to do as often as ever.
    case(
        server,
        "done_pace",
        r#"local made, was = {}, rec.built
        rec.built = {}
        local function add(x, y) local m = put("stone-furnace", x, y) made[#made + 1] = m rec.built[m.unit_number] = m return m end
        local b = {cells = {{x = -10.5, y = 20.5}}, machines = {"stone-furnace"}, recipes = {"iron-plate"}, placed = true}
        local at = G.machine_pos(b, 1)
        local furnace = add(at.x, at.y)
        local goal = {id = "g1", kind = "automate", item = "iron-plate", recipe = "iron-plate", rate = 30, surface = s.name, origin = "PLAYER",
          status = "COMPLETE", made = 0, units = {}, samples = {}, block = b, tasks = {{id = "g1/build", kind = "BUILD", target = "iron-plate", count = 1, status = "AVAILABLE"}}}
        storage.goals = {[0] = {next = 2, list = {goal}}}
        -- `ago`: ticks since the last look. Whether it looked again.
        local function looked(ago) goal.evaluated = game.tick - ago G.evaluate(rec, goal) return goal.evaluated == game.tick end
        assert(looked(100000) and goal.tasks[1].status == "COMPLETE", "built: " .. goal.tasks[1].status)
        furnace.destroy()
        assert(not looked(150), "a whole, finished goal looked at again after 2.5 s")
        assert(looked(360) and goal.tasks[1].status == "AVAILABLE", "the machine gone isn't seen in 6 s: " .. goal.tasks[1].status)
        assert(looked(150), "with its machine to build it is looked at as often as ever")
        storage.goals = {} for _, m in ipairs(made) do if m.valid then m.destroy() end end rec.built = was"#,
    )
    .await?;

    // Which kinds of machine can be had is worked out once a frontier job, not at every slice of its technologies (nor at every try
    // of a slice that ran out of map searches).
    case(
        server,
        "tops_once",
        r#"local W, plan = mod('world'), mod('plan')
        local job = {}
        local function step() return W.frontier_step(job, f, s, e.position) end
        while (job.step or 1) < 7 do step() end
        step()
        -- (The step again, as for its next slice or another try. With more than a slice of technologies, as under Space Age, it
        -- takes several calls.)
        job.step, job.at = 7, nil
        local asked, was = 0, plan.have_recipe_for
        plan.have_recipe_for = function(...) asked = asked + 1 return was(...) end
        while job.step == 7 do step() end
        plan.have_recipe_for = was
        assert(asked == 0, "asked about machines again, " .. asked .. " times")"#,
    )
    .await?;

    // Which machine the engineer would smelt in by hand: only those that could make the recipe are asked about (asked of every
    // machine of a big pack first, it was a third of what getting a build's items took).
    case(
        server,
        "hand_machines",
        r#"local A, H = mod('autopilot'), mod('handcraft')
        local asked, was = 0, H.enabled_for
        H.enabled_for = function(...) asked = asked + 1 return was(...) end
        local got = A.hand_machine(rec, prototypes.recipe["iron-gear-wheel"])
        H.enabled_for = was
        assert(not got, "a gear is smelted in " .. tostring(got))
        assert(asked == 0, "asked about " .. asked .. " machines that don't make it")"#,
    )
    .await?;

    // Walks of one bill that share their answers list an item's recipes once.
    case(
        server,
        "bill_once",
        r#"local H = mod('handcraft')
        local look = H.looks(e)
        local bill = {{"inserter", 5}, {"transport-belt", 20}}
        local first = look(H.expand, e, bill)
        local asked, was = 0, H.can
        H.can = function(x, r) if type(r) ~= "string" then asked = asked + 1 end return was(x, r) end
        local listed = 0
        for _, i in ipairs({"inserter", "transport-belt", "iron-gear-wheel"}) do
          assert(look(H.recipe_for, e, i, 1), "no recipe for " .. i)
          listed = asked
        end
        H.can = was
        assert(listed == 0, "recipes listed again, " .. listed .. " asked")
        assert(serpent.line(look(H.expand, e, bill).raw) == serpent.line(first.raw))"#,
    )
    .await?;

    // With facts to choose from meanwhile, the technologies' step makes one map search a call (three were most of a slow tick in a
    // big pack); a first job, waited for, makes three.
    case(
        server,
        "tops_searches",
        r#"local W, R, S, M = mod('world'), mod('reach'), mod('sources'), mod('milestones')
        local function asked(cache)
          local job = {center = e.position, sliced = true}
          M.next(cache, "here", "1/1|", game.tick, {}, job, function() return false end)
          assert(cache.job == job, "no job asked for")
          job.step = 7
          local left, was = nil, R.makeable
          R.makeable = function() left = left or S.cold_budget.left error(S.YIELD, 0) end
          local g = game.forces["tops-searches"] or game.create_force("tops-searches")
          for _, n in ipairs({"electronics", "automation", "automation-science-pack"}) do g.technologies[n].researched = true end
          job.made = {}
          W.frontier_step(job, g, s, e.position)
          R.makeable = was
          return left
        end
        local first = asked({})
        assert(first == 3, "a first job: " .. tostring(first))
        local again = asked({facts = {triggers = {}, labs = {}}, facts_key = "here", facts_rev = "0"})
        assert(again == 1, "with facts meanwhile: " .. tostring(again))"#,
    )
    .await?;

    // Twenty goals looked at in one tick, with a hundred furnaces about. (5.6 ms here with a core to itself, 6.7 beside other
    // servers; the same work done twice over reads 12.9 and fails.)
    // Planning a late pack asks of every locked recipe whether its technology can be had: counted, not timed. The tree is walked once for the
    // whole plan (each technology read once for it, and once a question), never again for each recipe: a big mod pack's plan took 16 seconds that way.
    case(
        server,
        "plan_walks",
        r#"local T, fresh = mod("tech"), game.create_force("plan-walks")
        fresh.reset_technologies() fresh.reset()
        local saved, calls, asked, read = {}, {}, 0, 0
        for name, f in pairs(T) do if type(f) == "function" then
          saved[name], calls[name] = f, 0
          T[name] = function(...) calls[name] = calls[name] + 1 return f(...) end
        end end
        T.can_open = function(name, state, known) asked = asked + 1
          return saved.can_open(name, function(n) read = read + 1 return state(n) end, known) end
        local ok, p = pcall(function() return G.resolve(G.game_graph(fresh, s, {x = 0, y = 0}), "utility-science-pack", 10, {}) end)
        for name, f in pairs(saved) do T[name] = f end
        game.merge_forces(fresh, "player")
        assert(ok, tostring(p))
        local techs = #prototypes.technology
        assert(#p.research > 20 and asked > 20, "a pack far up the tree: " .. #p.research .. " technologies, " .. asked .. " questions")
        assert(read <= techs + asked, read .. " technologies read for " .. asked .. " questions of a tree of " .. techs)
        for name, n in pairs(calls) do assert(n == 0 or name == "trigger_text", "tech." .. name .. " is called " .. n .. " times in a plan") end"#,
    )
    .await?;
    timed(
        server,
        "goals_cost",
        10.0,
        6.0,
        r#"local list, made, was = {}, {}, rec.built
        rec.built = {}
        local function add(n, x, y) local m = put(n, x, y) made[#made + 1] = m rec.built[m.unit_number] = m return m end
        for i = 0, 99 do add("stone-furnace", -50 + (i % 25) * 2, 30 + math.floor(i / 25) * 2) end
        for g = 1, 20 do
          local b = {cells = {}, machines = {}, recipes = {}, placed = true}
          for i = 1, 6 do
            b.cells[i] = {x = -48.5 + (g - 1) % 10 * 9, y = -50.5 + math.floor((g - 1) / 10) * 24 + i * 3}
            b.machines[i], b.recipes[i] = i == 1 and "stone-furnace" or "assembling-machine-1", i == 1 and "iron-plate" or "iron-gear-wheel"
          end
          list[g] = {id = "g" .. g, kind = "automate", item = "iron-gear-wheel", recipe = "iron-gear-wheel", rate = 30, surface = s.name, origin = "PLAYER",
            status = "ACTIVE", made = 0, units = {}, samples = {}, block = b, tasks = {
            {id = g .. "/plate", kind = "BUILD", target = "iron-plate", count = 1, status = "AVAILABLE"},
            {id = g .. "/build", kind = "BUILD", target = "iron-gear-wheel", count = 5, status = "AVAILABLE"},
            {id = g .. "/verify", kind = "VERIFY", target = "iron-gear-wheel", status = "AVAILABLE"}}}
          local at = G.machine_pos(b, 1) add("stone-furnace", at.x, at.y)
        end
        storage.goals = {[0] = {next = 21, list = list}}
        go = function() for _, g in ipairs(list) do g.evaluated = nil G.evaluate(rec, g) end end
        go()
        for _, g in ipairs(list) do assert(g.tasks[1].status == "COMPLETE" and g.tasks[2].built == 0, "each goal counts its own furnace") end
        clean = function() storage.goals = {} for _, m in ipairs(made) do m.destroy() end rec.built = was end"#,
    )
    .await
}
