//! The audit's cases of "one owner" for the ground and its power: a pole supplies what its square overlaps, what makes
//! a network powered, whose ground is taken.
use super::{HEAD, case, wanted};
use crate::case::skip;
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};
use crate::{R, check};

/// An empty patch round the origin with the engineer in its corner; `coal(x0, y0, x1, y1)` lays coal on those tiles.
const PATCH: &str = r#"e.teleport({-18, -18}) storage.goals = {}
    for _, x in pairs(s.find_entities_filtered{area = {{-24, -24}, {24, 24}}}) do if x ~= e then x.destroy() end end
    local function coal(x0, y0, x1, y1)
      for x = x0, x1 do for y = y0, y1 do s.create_entity{name = "coal", position = {x + 0.5, y + 0.5}, amount = 5000} end end
    end
    "#;

pub(super) async fn cases(server: &Server) -> R<()> {
    // A nest that came after the site was chosen: a goal's build doesn't walk up to it, and says which.
    case(
        server,
        "nest_walk",
        r#"local kinds = mod('jobs_shared').kinds
        e.teleport({0, 0}) e.insert{name = 'stone-furnace', count = 1}
        local nest = s.create_entity{name = 'biter-spawner', position = {48, 0}, force = 'enemy'}
        local job = kinds.place.start(rec, {item = 'stone-furnace', x = 24, y = 0})
        local was = rec.job
        rec.job = {auto = {goal_id = 'g92'}}
        local ok, err = pcall(kinds.place.tick, rec, job)
        rec.job = was
        nest.destroy() e.remove_item{name = 'stone-furnace', count = 1}
        assert(not ok, 'walks up to the nest')
        local text = type(err) == 'table' and err.message or tostring(err)
        assert(text:find('biter-spawner', 1, true), text)"#,
    )
    .await?;

    // No goal is sited within reach of a nest: the farther patch is taken, and with none the nest is named, never "no room".
    case(
        server,
        "nest_site",
        r#"local lines, C, G2 = mod('lines'), mod('cells'), mod('goals')
        local function ore(x0) for x = x0, x0 + 7 do for y = -4, 3 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end end
        local function clear() for _, o in ipairs(s.find_entities_filtered{type = 'resource'}) do o.destroy() end end
        clear() ore(24) ore(-52)
        local nest = s.create_entity{name = 'biter-spawner', position = {48, 0}, force = 'enemy'}
        assert(nest, 'no spawner')
        local goal = {id = 'g90', item = 'iron-plate', status = 'ACTIVE', surface = s.name, origin = 'AUTO', trace = {}, tasks = {},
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
        assert(b, 'no site: ' .. tostring(why))
        assert(near, 'sited beside the nest, at ' .. serpent.line(b.area))
        assert(far, 'beside a big patch by the nest: ' .. tostring(why3 or serpent.line(b3 and b3.area)))
        assert(not b2, 'sited beside the nest, at ' .. serpent.line(b2 and b2.area))
        assert(goal.blockers[1].code == 'ENEMY_NEAR', goal.reason)
        assert(goal.reason:find('biter-spawner', 1, true) and goal.reason:find('48', 1, true), goal.reason)"#,
    )
    .await?;

    // A drill beside the coal belt is powered by a pole only when the pole's square overlaps it, and only when that pole
    // is on a network a source feeds.
    case(
        server,
        "drill_supply",
        &[
            PATCH,
            r#"coal(-2, 0, 2, 4)
        local belts = {{position = {x = 0.5, y = 0.5}, direction = 1}}
        local function spot() return mod('autopilot').belt_drill_spot(e, belts, "coal", nil, nil, nil, rec) end
        local function powered(got, why)
          assert(got and got.drill.x == 0.5 and got.drill.y == 2.5, why .. ": " .. serpent.line(got))
          assert(got.pole and math.abs(got.pole.x - 0.5) <= 3 and math.abs(got.pole.y - 2.5) <= 3, why .. ": " .. serpent.line(got))
        end
        local far = put("small-electric-pole", 4.5, 2.5) put("electric-energy-interface", 6, 3)
        powered(spot(), "a pole 4 tiles off was taken for supplying the drill")
        far.destroy()
        for _, x in pairs(s.find_entities_filtered{name = "electric-energy-interface"}) do x.destroy() end
        local dead = put("small-electric-pole", 3.5, 2.5)
        put("small-electric-pole", -8.5, 2.5) put("electric-energy-interface", -10, 2)
        assert(dead.electric_network_id ~= s.find_entities_filtered{name = "electric-energy-interface"}[1].electric_network_id, "the pole is dead")
        powered(spot(), "a pole no source feeds was taken for powering the drill")"#,
        ]
        .concat(),
    )
    .await?;
    // The same for the inserter that puts a boiler on the coal belt.
    case(
        server,
        "boiler_supply",
        &[
            PATCH,
            r#"put("boiler", 5.5, 10) put("transport-belt", 5.5, 7.5)
        put("small-electric-pole", 8.5, 8.5) put("electric-energy-interface", 11, 9)
        local was = rec.auto
        rec.auto = {fails = {}, skip = {}, skipped = {}, coal_line = {belts = {}}, plant = {offshore_pump = {direction = 3},
          boiler = {position = {x = 0.5, y = 10}, direction = 0}, room = {left_top = {x = 0, y = 5}, right_bottom = {x = 12, y = 20}}, rows = {5}}}
        e.clear_items_inside() e.insert{name = "inserter", count = 2} e.insert{name = "small-electric-pole", count = 2}
        local ok, a, why = pcall(mod('autopilot_steam').feed_boilers, rec, {count = {coal_belt = 1}, poles = {}, belt_boilers = 1}, true)
        rec.auto = was e.clear_items_inside()
        assert(ok, a)
        assert(a and a.kind == "steps", serpent.line({a, why}))
        local inserter, pole
        for _, st in ipairs(a.args.steps) do
          if st.item == "inserter" then inserter = st end
          if st.item == "small-electric-pole" then pole = st end
        end
        assert(inserter and inserter.x == 5.5 and inserter.y == 8.5, serpent.line(a.args.steps))
        assert(pole and math.abs(pole.x - 5.5) <= 2 and math.abs(pole.y - 8.5) <= 2,
          "a pole 3 tiles off was taken for supplying the inserter: " .. serpent.line(a.args.steps))"#,
        ]
        .concat(),
    )
    .await?;
    // Solar panels are power as much as engines are: how much of it is spare is the network's own figure.
    let solar = [
        PATCH,
        r#"for _, at in ipairs({{0.5, 0.5}, {0.5, -2.5}, {0.5, 3.5}, {4.5, -2.5}}) do put("solar-panel", at[1], at[2]) end
        put("small-electric-pole", 2.5, 0.5) put("assembling-machine-1", 4.5, 0.5)
        storage.t_day, s.always_day = s.always_day, true"#,
    ]
    .concat();
    case(server, "solar_load", &solar).await?;
    case(
        server,
        "solar_load",
        r#"s.always_day, storage.t_day = storage.t_day, nil
        assert(G.has_power(s, f, {x = 0, y = 0}), "no power found")
        local load = mod('autopilot_electric').power_load(e, {x = 0, y = 0})
        assert(load and load < 0.6, "a solar base has no spare power to report: " .. tostring(load))"#,
    )
    .await?;
    spare_power(server).await?;
    // Every planner finds the same powered networks: a fusion generator feeds one as much as an engine does.
    if std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1") {
        case(
            server,
            "sources",
            &[
                PATCH,
                r#"local made = put("fusion-generator", 0.5, 0.5) local pole = put("small-electric-pole", 3.5, 0.5)
        assert(made.electric_network_id and made.electric_network_id == pole.electric_network_id, "the pole is wired to the generator")
        assert(G.has_power(s, f, {x = 0, y = 0}), "no power found beside a fusion generator")
        assert(#mod('poles').network(e, {x = 0, y = 0}, G.power_sources(s, f, {x = 0, y = 0})) == 1, "no powered pole found")"#,
            ]
            .concat(),
        )
        .await?;
    } else {
        skip("sources with a fusion generator", "needs TEST_SPACE_AGE=1");
    }
    // Ground a goal has reserved is taken for the build order's own drills too.
    case(
        server,
        "claimed_drill",
        &[
            PATCH,
            r#"coal(-2, 0, 2, 4)
        put("small-electric-pole", 3.5, 2.5) put("electric-energy-interface", 5, 3)
        local box = {left_top = {x = -1, y = 1}, right_bottom = {x = 2, y = 4}}
        storage.goals = {[0] = {next = 101, list = {{id = "g100", item = "iron-gear-wheel", status = "ACTIVE", surface = s.name,
          origin = "PLAYER", trace = {}, tasks = {}, block = {boxes = {box}}}}}}
        G.touch(storage.goals[0].list[1], rec.id)
        assert(G.reservation(rec, s.name, box), "the ground is reserved")
        local spot = mod('autopilot').belt_drill_spot(e, {{position = {x = 0.5, y = 0.5}, direction = 1}}, "coal", nil, nil, nil, rec)
        assert(not spot, "a drill on a goal's ground: " .. serpent.line(spot))
        storage.goals = {}"#,
        ]
        .concat(),
    )
    .await?;
    // A block hung from a bus reserves its ground like any other goal's part.
    case(
        server,
        "hung_ground",
        &[
            PATCH,
            r#"local box = {left_top = {x = 4, y = 4}, right_bottom = {x = 9, y = 8}}
        storage.goals = {[0] = {next = 102, list = {{id = "g101", item = "iron-gear-wheel", status = "ACTIVE", surface = s.name,
          origin = "PLAYER", trace = {}, tasks = {}, hung = {boxes = {box}}}}}}
        G.touch(storage.goals[0].list[1], rec.id)
        assert(#G.areas_on(s.name) == 1, "the block's ground is a goal's")
        assert(G.reservation(rec, s.name, box), "nothing says the block's ground is reserved")
        assert(#G.areas_near(s.name, box) == 1, "a search near it doesn't see it")
        -- (Its machines are nobody's store, whoever built them; the chest its product ends in is, and so is an outpost's.)
        local B = mod('base_supply')
        local maker, out, mine = put("assembling-machine-1", 5.5, 5.5), put("wooden-chest", 8.5, 5.5), put("wooden-chest", 14.5, 5.5)
        maker.set_recipe("iron-gear-wheel") maker.get_output_inventory().insert{name = "iron-gear-wheel", count = 20}
        storage.goals[0].list[2] = {id = "g102", item = "iron-ore", status = "ACTIVE", surface = s.name, origin = "PLAYER", trace = {},
          tasks = {}, outpost = {chest = {x = 14.5, y = 5.5}, boxes = {{left_top = {x = 12, y = 4}, right_bottom = {x = 17, y = 8}}}}}
        local res = B.reservations(s, true)
        assert(B.reserved(maker, res), "the block's own machine is taken for a source")
        assert(not B.reserved(out, res), "the block's output chest isn't a source any more")
        assert(not B.reserved(mine, res), "the outpost's chest isn't a source any more")
        maker.destroy() out.destroy() mine.destroy()
        storage.goals = {}"#,
        ]
        .concat(),
    )
    .await?;
    // A pump built for a research trigger keeps off a claimed shore like everything else.
    case(
        server,
        "claimed_shore",
        &[
            PATCH,
            r#"local water = {} for x = 6, 9 do for y = -3, 3 do water[#water + 1] = {name = "water", position = {x, y}} end end s.set_tiles(water)
        local box = {left_top = {x = 3, y = -6}, right_bottom = {x = 8, y = 6}}
        storage.goals = {[0] = {next = 103, list = {{id = "g102", item = "iron-gear-wheel", status = "ACTIVE", surface = s.name,
          origin = "PLAYER", trace = {}, tasks = {}, block = {boxes = {box}}}}}}
        G.touch(storage.goals[0].list[1], rec.id)
        local was = rec.auto
        rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}
        e.clear_items_inside() e.insert{name = "offshore-pump", count = 1}
        local tech = {name = "t", prototype = {research_trigger = {type = "build-entity", entity = {name = "offshore-pump"}}}}
        local ok, a, why
        for _ = 1, 400 do
          ok, a, why = pcall(mod('unlock').advance, rec, {}, tech, mod('autopilot').H)
          if not ok or a or not tostring(why):find("looking") then break end
        end
        rec.auto, storage.goals = was, {}
        e.clear_items_inside()
        for _, t in pairs(water) do t.name = "grass-1" end s.set_tiles(water)
        assert(ok, a)
        assert(a and a.kind == "steps", serpent.line({a, why}))
        local pump
        for _, st in ipairs(a.args.steps) do if st.item == "offshore-pump" then pump = st end end
        assert(pump, serpent.line(a.args.steps))
        assert(not (pump.x > 3 and pump.x < 8 and pump.y > -6 and pump.y < 6), "a pump on a goal's shore at " .. pump.x .. "," .. pump.y)"#,
        ]
        .concat(),
    )
    .await?;
    // (The ground as the cases after these expect it.)
    super::super::util::modl(
        server,
        &[super::HEAD, PATCH, "e.teleport({0, 0}) rcon.print(1)"].concat(),
    )
    .await?;
    Ok(())
}

/// Lua of the `spare_power` steps: the load of the network of the pole at x, asked both ways; `near(a, b)`.
const LOADS: &str = r#"local P = mod('power') local function near(a, b) return a and math.abs(a - b) < 0.001 end
    local function pole(x) return s.find_entities_filtered{name = "medium-electric-pole", position = {x, 0.5}, radius = 0.6}[1] end
    local function on(x) return P.pole_load(pole(x), P.interfaces(s, f, {x = 0, y = 0})) end
    local iface = s.find_entities_filtered{type = "electric-energy-interface", position = {-14, -2}, radius = 1}[1]
    "#;

/// An electric energy interface is a source whose statistics only count what it delivered: how much is spare has to add what it
/// could. A radar (300 kW) on a 50 MW one, the same short, a steam engine beside it, and accumulators, which are never spare.
async fn spare_power(server: &Server) -> R<()> {
    let step = async |code: &str| -> R<()> {
        case(server, "spare_power", &[LOADS, code].concat()).await?;
        // (A network's statistics are of the last tick; an engine takes a few to start.)
        wait_ticks(server, 90).await
    };
    step(&[
        PATCH,
        r#"local i = put("electric-energy-interface", -14, -2) i.power_production = 50000000 / 60 i.electric_buffer_size = 500000000
        put("medium-electric-pole", -12.5, 0.5) put("radar", -10.5, 2.5)
        local a = put("accumulator", 10, -2) a.energy = a.electric_buffer_size put("medium-electric-pole", 12.5, 0.5) put("assembling-machine-1", 14.5, 2.5)"#,
    ]
    .concat())
    .await?;
    step(r#"assert(near(on(-12.5), 0.006), "300 kW of 50 MW reads " .. tostring(on(-12.5)))
        local all = P.load(s, f, {x = 0, y = 0}) assert(all and all < 0.02, "the networks near home read " .. tostring(all))
        assert(on(12.5) == 1, "an accumulator's charge was taken for spare power: " .. tostring(on(12.5)))
        iface.power_production = 200000 / 60"#)
    .await?;
    step(r#"assert(on(-12.5) == 1, "200 kW for a 300 kW radar reads " .. tostring(on(-12.5)))
        iface.power_production = 50000000 / 60
        put("steam-engine", -14.5, 2.5) put("infinity-pipe", -14.5, 5.5).set_infinity_pipe_filter{name = "steam", percentage = 1, temperature = 165}"#)
    .await?;
    // (Then the accumulator's network gets panels, by day, and the accumulator half its charge: it charges.)
    step(r#"local engine = s.find_entities_filtered{name = "steam-engine", position = {-14.5, 2.5}, radius = 1}[1]
        assert(engine.energy_generated_last_tick > 0, "the engine beside the interface generates")
        assert(near(on(-12.5), 300 / 50900), "300 kW of a 900 kW engine and 50 MW reads " .. tostring(on(-12.5)))
        local a = s.find_entities_filtered{name = "accumulator", position = {10, -2}, radius = 1}[1] a.energy = a.electric_buffer_size / 2
        put("solar-panel", 10.5, 2.5) put("solar-panel", 14.5, -2.5) storage.t_day, s.always_day = s.always_day, true"#)
    .await?;
    step(r#"assert(on(12.5) and on(12.5) < 0.05, "accumulators charging on spare sun read as load: " .. tostring(on(12.5)))
        s.find_entities_filtered{name = "assembling-machine-1", position = {14.5, 2.5}, radius = 1}[1].destroy() put("radar", 14.5, 2.5)"#)
    .await?;
    step(
        r#"local got = on(12.5) s.always_day, storage.t_day = storage.t_day, nil
        assert(got == 1, "300 kW on 120 kW of panels and an accumulator reads " .. tostring(got))"#,
    )
    .await
}

/// A build's list crafted by hand: an item one of the others is made of (a pipe, for a steam engine) is still in the pack when
/// all of it is made, so the step that places it finds it.
pub(super) async fn build_list(server: &Server) -> R<()> {
    if !wanted("build_list") {
        return Ok(());
    }
    let said = modl(
        server,
        &format!(
            "{HEAD} mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside() \
             e.insert{{name = 'iron-plate', count = 100}} e.character_crafting_speed_modifier = 100 \
             local _, why = mod('autopilot_acquire').get_items(rec, {{count = {{}}}}, {{{{'pipe', 1}}, {{'steam-engine', 1}}}}, 'test') \
             rcon.print(why or (e.crafting_queue_size > 0 and 'ok' or 'nothing queued'))"
        ),
    )
    .await?;
    check!("audit", said.trim() == "ok", "build_list: {said}");
    let held = server
        .until("the list to be crafted", 60.0, async || {
            let t = modl(
                server,
                &format!(
                    "{HEAD} if e.crafting_queue_size > 0 or (rec.crafts and rec.crafts.list and #rec.crafts.list > 0) then rcon.print('') return end \
                     rcon.print(e.get_item_count('pipe') .. ' pipe, ' .. e.get_item_count('steam-engine') .. ' engine')"
                ),
            )
            .await?;
            Ok((!t.trim().is_empty()).then_some(t))
        })
        .await?;
    modl(
        server,
        &format!("{HEAD} e.character_crafting_speed_modifier = 0 rcon.print('')"),
    )
    .await?;
    check!(
        "audit",
        held.trim() == "1 pipe, 1 engine",
        "build_list: {held}"
    );
    println!("ok build_list");
    Ok(())
}

/// What keep-busy gave up on is tried again: a drill's upgrade that failed twice with something in the way is built half
/// an hour after, not at once, one thing at a time, and the same failure isn't told a second time.
pub(super) async fn given_up(server: &Server) -> R<()> {
    if !wanted("given_up") {
        return Ok(());
    }
    let said = modl(
        server,
        &format!(
            "{HEAD}{PATCH} local ok, err = pcall(function() \
             local A = mod('autopilot') mod('jobs').stop(rec) e.clear_items_inside() rec.built = {{}} rec.auto = nil e.teleport({{0, 6}}) \
             for x = -8, 8 do for y = -8, 4 do s.create_entity{{name = 'stone', position = {{x + 0.5, y + 0.5}}, amount = 5000}} end end \
             local drill = put('burner-mining-drill', 0, 0) drill.direction = defines.direction.south \
             local chest = put('wooden-chest', drill.drop_position.x, drill.drop_position.y) rec.built[drill.unit_number], rec.built[chest.unit_number] = drill, chest \
             put('small-electric-pole', 10.5, 0.5) put('electric-energy-interface', 13, 0) \
             for n, c in pairs({{['electric-mining-drill'] = 1, ['wooden-chest'] = 1, ['small-electric-pole'] = 9}}) do e.insert{{name = n, count = c}} end \
             local U = mod('autopilot_steam').upgrade local a = assert(U(rec, A.survey(rec)), 'no upgrade planned') \
             local function fail(why) for _ = 1, 2 do A.finished(rec, {{auto = {{fix = a.fix, upgrade = 'stone', what = a.describe}}, describe = a.describe}}, false, why) end end \
             local st = rec.auto local function later() local found, again = pcall(mod, 'autopilot_again') if not found then return end \
               st.again_check, st.again_at = 0, 0 for _, x in pairs(st.again or {{}}) do if x.due then x.due = game.tick end end again.again(st, 3, A.FUEL_DRILL_TRIES) end \
             fail('something is in the way') assert(not U(rec, A.survey(rec)), 'still tried') \
             st.skipped.radar = true local found, again = pcall(mod, 'autopilot_again') if found then again.again(st, 3, A.FUEL_DRILL_TRIES) end \
             assert(not U(rec, A.survey(rec)), 'tried again at once') \
             later() local left = (st.skipped.radar and 1 or 0) + ((st.fails[a.fix] or 0) >= 2 and 1 or 0) assert(left == 1, 'taken up at once: ' .. (2 - left)) \
             later() assert(not st.skipped.radar and not st.fails[a.fix], 'never tried again') \
             st.news = nil fail('something is in the way') assert(not tostring(st.news):find('^Giving up'), 'said again: ' .. tostring(st.news)) \
             st.again_check = 0 later() st.news = nil fail('the chest is gone') assert(tostring(st.news):find('^Giving up'), 'another reason is not said: ' .. tostring(st.news)) later() \
             a = assert(U(rec, A.survey(rec)), 'no upgrade after the wait') mod('jobs').start(rec, a.kind, a.args, {{}}) end) \
             rcon.print(ok and 'ok' or tostring(err))"
        ),
    )
    .await?;
    check!("audit", said.trim() == "ok", "given_up: {said}");
    server
        .until("the electric drill to stand", 90.0, async || {
            let n = modl(
                server,
                &format!(
                    "{HEAD} rcon.print(s.count_entities_filtered{{name = 'electric-mining-drill'}})"
                ),
            )
            .await?;
            Ok((n.trim() == "1").then_some(()))
        })
        .await?;
    println!("ok given_up");
    Ok(())
}

/// A goal's job that keeps failing is set aside though other jobs of the goal go through (a fetch of copper cable failed 38
/// times in a row, each successful feeding in between starting the count over); its own success takes it up again.
pub(super) async fn fails_apart(server: &Server) -> R<()> {
    case(
        server,
        "fails_apart",
        r#"local A, core = mod('autopilot'), mod('autopilot_core')
        local was = rec.auto rec.auto = nil
        local function done(describe, ok, why) A.finished(rec, {auto = {goal_id = 'g9', label = 'feeding', what = describe}, describe = describe}, ok, why) end
        local cable, plates = 'taking 4 copper-cable from the chest at (1, 2)', 'taking 9 iron-plate to the mall'
        for n = 1, 3 do
          done(cable, false, 'no copper-cable in the chest')
          done(plates, true)
        end
        local aside = not core.open(rec, {describe = cable})
        local other = core.open(rec, {describe = plates}) ~= nil
        done(cable, true)
        local again = core.open(rec, {describe = cable}) ~= nil
        rec.auto = was
        assert(aside, 'the job that always fails is still tried')
        assert(other, 'the job that goes through was set aside too')
        assert(again, 'its own success did not take it up again')"#,
    )
    .await
}

/// Every item a feeding plans to put into a machine is still carried once the crafts it queued for another input have taken
/// their ingredients (what was counted for one machine went into the craft queued for the next, and the insert then set out
/// to fetch it from the world: copper cable into electronic circuits, iron plates into gears).
pub(super) async fn feed_eaten(server: &Server) -> R<()> {
    case(
        server,
        "feed_eaten",
        r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
        for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
        rec.built, rec.auto, storage.goals = {}, nil, {} e.teleport({-12, 0})
        put("small-electric-pole", 6.5, 0.5) put("electric-energy-interface", 5, -2)
        local function stock() for _, n in ipairs({"assembling-machine-1", "assembling-machine-2", "assembling-machine-3", "inserter",
          "long-handed-inserter", "small-electric-pole", "wooden-chest", "iron-chest", "steel-chest", "transport-belt", "iron-gear-wheel"}) do e.insert{name = n, count = 60} end end
        stock()
        local goal = G.add(rec, "inserter", 30, "PLAYER")
        local function job()
          for _ = 1, 600 do
            local a, why = cells.decide(rec, {}, goal, h)
            if a then return a end
            assert(goal.status == "ACTIVE" or goal.status == "COMPLETE", goal.status .. " " .. tostring(goal.reason or why))
          end
          error("no job: " .. goal.status)
        end
        local feeding
        for _ = 1, 40 do
          local a = job()
          local placing = false
          for _, st in ipairs(a.args and a.args.steps or {}) do
            if st.action == "place" then
              placing = true
              local proto = prototypes.item[st.item].place_result
              local m = s.create_entity{name = proto.name, position = {st.x, st.y}, direction = st.direction, force = f, recipe = st.recipe, type = st.belt_type}
              if m then rec.built[m.unit_number] = m end
            end
          end
          if not placing then
            mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
            e.insert{name = "iron-plate", count = 120}
            feeding = job()
            break
          end
          stock()
        end
        assert(feeding, "the column was never built")
        local want = {}
        for _, st in ipairs(feeding.args.steps or {}) do
          if st.action == "insert" then want[st.item] = (want[st.item] or 0) + st.count end
        end
        local queued = e.crafting_queue_size > 0 and e.crafting_queue[1].recipe or "nothing"
        for name, n in pairs(want) do
          assert(e.get_item_count(name) >= n, "planned " .. n .. " " .. name .. ", carries " .. e.get_item_count(name) .. " (crafting " .. queued .. "): " .. serpent.line(feeding.args.steps))
        end
        assert(queued ~= "nothing", "nothing was crafted: the case shows nothing; " .. serpent.line(feeding.args.steps))
        storage.goals = {} mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil"#,
    )
    .await
}

/// One trip brings a part by the lot and serves the machines on its way: the cable machine stops with eight in its
/// output, and feeding carried just those, trip after trip.
pub(super) async fn feed_lot(server: &Server) -> R<()> {
    case(
        server,
        "feed_lot",
        r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
        for _, x in pairs(s.find_entities_filtered{area = {{-90, -90}, {90, 90}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
        rec.built, rec.auto, storage.goals = {}, nil, {} e.teleport({-12, 0})
        put("small-electric-pole", 6.5, 0.5) put("electric-energy-interface", 5, -2)
        local goal = G.add_mall(rec)
        local function job()
          for _ = 1, 600 do
            local a, why = cells.decide(rec, {}, goal, h)
            if a then return a end
            assert(goal.status == "ACTIVE" or goal.status == "COMPLETE", goal.status .. " " .. tostring(goal.reason or why))
          end
        end
        for _ = 1, 80 do
          for _, n in ipairs({"assembling-machine-1", "assembling-machine-2", "assembling-machine-3", "inserter", "long-handed-inserter",
            "small-electric-pole", "wooden-chest", "iron-chest", "steel-chest", "transport-belt", "stone-furnace"}) do e.insert{name = n, count = 60} end
          local a = job()
          local placing = false
          for _, st in ipairs(a and a.args and a.args.steps or {}) do
            if st.action == "place" then
              placing = true
              local proto = prototypes.item[st.item].place_result
              local m = s.create_entity{name = proto.name, position = {st.x, st.y}, direction = st.direction, force = f, recipe = st.recipe, type = st.belt_type}
              if m then rec.built[m.unit_number] = m end
            end
          end
          if not placing then break end
        end
        local machine = {}
        for _, m in ipairs(s.find_entities_filtered{type = "assembling-machine", force = f}) do
          local r = m.get_recipe()
          if r then
            machine[r.name] = m
            for _, i in ipairs(r.ingredients) do m.insert{name = i.name, count = i.amount * 30} end
          end
        end
        local maker, user = machine["copper-cable"], machine["electronic-circuit"]
        assert(maker and user, "no cable or circuit machine: " .. serpent.line(goal.products))
        user.remove_item{name = "copper-cable", count = 1000}
        user.remove_item{name = "iron-plate", count = 15}
        maker.get_output_inventory().insert{name = "copper-cable", count = 8}
        mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
        e.insert{name = "copper-plate", count = 200} e.insert{name = "iron-plate", count = 100}
        local a, why = cells.decide(rec, {}, goal, h)
        local carried = 0
        for _, st in ipairs(a and a.args and a.args.steps or {}) do
          if st.action == "insert" and st.item == "copper-cable" then carried = carried + st.count end
        end
        local coming = 0
        for _, q in ipairs(e.crafting_queue or {}) do if q.recipe == "copper-cable" then coming = coming + q.count * 2 end end
        assert(carried == 0 and coming >= 60, "a trip with " .. carried .. " cable, " .. coming .. " being made: " .. tostring(why) .. " " .. serpent.line(a and a.args))
        -- Made: one trip brings the lot, and the plates the same machine is getting low on.
        mod('crafts').stop(rec, 'request') rec.crafts = nil while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = 1000} end e.clear_items_inside()
        e.insert{name = "copper-cable", count = 100} e.insert{name = "iron-plate", count = 100}
        a = cells.decide(rec, {}, goal, h)
        local got = {}
        for _, st in ipairs(a and a.args and a.args.steps or {}) do
          if st.action == "insert" then got[st.item] = (got[st.item] or 0) + st.count end
        end
        assert((got["copper-cable"] or 0) >= 60 and (got["iron-plate"] or 0) >= 15, serpent.line(a and a.args))
        -- The mall keeps what is in use and a few: with twenty assembling machines made, its machine is fed no more until a
        -- build asks for them.
        local am = machine["assembling-machine-1"]
        assert(am, "no assembling machine cell: " .. serpent.line(goal.products))
        am.get_inventory(defines.inventory.crafter_input).clear() am.get_output_inventory().clear()
        local held
        for _, o in ipairs(goal.block.outputs) do
          local c = o.chest and s.find_entities_filtered{type = "container", position = o.chest, radius = 0.6}[1]
          if c and not held then held = c.insert{name = "assembling-machine-1", count = 20} end
        end
        assert(held == 20, "no chest took them")
        local function for_it()
          e.clear_items_inside()
          e.insert{name = "iron-plate", count = 200} e.insert{name = "iron-gear-wheel", count = 200} e.insert{name = "electronic-circuit", count = 100}
          local n = 0
          for _ = 1, 3 do
            local a = cells.decide(rec, {}, goal, h)
            for _, st in ipairs(a and a.args and a.args.steps or {}) do
              if st.action == "insert" and math.abs(st.x - am.position.x) < 1 and math.abs(st.y - am.position.y) < 1 then n = n + st.count end
            end
          end
          return n
        end
        local idle = for_it()
        assert(idle == 0, "fed with twenty in the chest: " .. idle)
        mod('crafts').reserve(rec, "request", {["assembling-machine-1"] = 30})
        assert(for_it() > 0, "not fed though a build asks for thirty")
        mod('crafts').release(rec, "request")
        storage.goals = {}"#,
    )
    .await
}

/// A lab's opening science assembler gives it packs only while packs come from it: one standing empty counted as their
/// supplier, and 600 red packs lay in a goal's chests while three labs stood ten minutes. Once a goal makes the pack and
/// has some to carry, that assembler is filled no more.
pub(super) async fn lab_packs(server: &Server) -> R<()> {
    case(
        server,
        "lab_packs",
        r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
        for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
        rec.built, rec.auto, storage.goals = {}, nil, {} e.teleport({-6, 0})
        local function own(m) rec.built[m.unit_number] = m return m end
        own(put("electric-energy-interface", 9, -3)) own(put("substation", 9, 1))
        local lab = own(put("lab", 4.5, 4.5))
        local asm = own(put("assembling-machine-1", 4.5, 0.5)) asm.set_recipe("automation-science-pack")
        own(s.create_entity{name = "inserter", position = {4.5, 2.5}, direction = defines.direction.north, force = f})
        local chest = own(put("iron-chest", 0.5, 6.5)) chest.insert{name = "automation-science-pack", count = 100}
        lab.get_inventory(defines.inventory.lab_input).insert{name = "logistic-science-pack", count = 20}
        local t = f.technologies["engine"] t.researched = false f.research_queue = {"engine"}
        e.insert{name = "iron-plate", count = 100} e.insert{name = "copper-plate", count = 100} e.insert{name = "iron-gear-wheel", count = 50}"#,
    )
    .await?;
    // (A tick on: the inserter knows what it stands between.)
    case(
        server,
        "lab_packs",
        r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
        local t, lab = f.technologies["engine"], s.find_entities_filtered{name = "lab"}[1]
        local w = mod('autopilot').survey(rec)
        assert(#w.science == 1, "no science assembler seen: " .. #w.science)
        local a = cells.keep_researching(rec, w, h)
        local red = 0
        for _, st in ipairs(a and a.args and a.args.steps or {}) do
          if st.action == "insert" and st.item == "automation-science-pack" then red = red + st.count end
        end
        assert(red > 0, "no red carried to the lab: " .. serpent.line(a and a.args))
        local fed = h.feed_science(rec, w)
        assert(fed, "the assembler isn't filled with no goal making red")
        local goal = G.add(rec, "automation-science-pack", 10, "PLAYER") goal.status = "COMPLETE"
        fed = h.feed_science(rec, w)
        assert(not fed, "still filled though a goal makes red and holds some: " .. serpent.line(fed and fed.args))
        storage.goals = {} t.researched = true f.research_queue = {}"#,
    )
    .await
}

/// Something another planet's ruins give (copper cable, with Space Age) isn't gone to fetch where there are none: it is
/// made. Without Space Age nothing gives it by hand and the case only crafts.
pub(super) async fn not_here(server: &Server) -> R<()> {
    if !wanted("not_here") {
        return Ok(());
    }
    let said = modl(
        server,
        &format!(
            "{HEAD} for _, x in pairs(s.find_entities_filtered{{area = {{{{-40, -40}}, {{40, 40}}}}}}) do if x ~= e then x.destroy() end end \
             mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside() e.teleport({{0, 0}}) \
             e.insert{{name = 'copper-plate', count = 50}} local m = put('assembling-machine-1', 3.5, 0.5) m.set_recipe('electronic-circuit') \
             mod('jobs').start(rec, 'steps', {{steps = {{{{action = 'insert', item = 'copper-cable', count = 4, x = 3.5, y = 0.5}}}}}}, {{}}) rcon.print('ok')"
        ),
    )
    .await?;
    check!("audit", said.trim() == "ok", "not_here: {said}");
    let got = server
        .until("the insert to end", 90.0, async || {
            let t = modl(
                server,
                &format!("{HEAD} if rec.job then rcon.print('') return end rcon.print(s.find_entities_filtered{{name = 'assembling-machine-1'}}[1].get_item_count('copper-cable') .. ' ' .. serpent.line(rec.last_end))"),
            )
            .await?;
            Ok((!t.trim().is_empty()).then_some(t))
        })
        .await?;
    check!("audit", got.starts_with("4 "), "not_here: {got}");
    println!("ok not_here");
    Ok(())
}

/// Fails when a pole of the job `a` stands on one of its other parts.
const APART: &str = r#"local function apart(a)
      assert(a and a.kind == "steps", "no steps: " .. serpent.line(a))
      for _, p in ipairs(a.args.steps) do
        for _, q in ipairs(p.item == "small-electric-pole" and a.args.steps or {}) do
          if q.action == "place" and q.item ~= p.item then
            local proto = prototypes.item[q.item].place_result
            local w, h = proto.tile_width, proto.tile_height
            if q.direction == 1 or q.direction == 3 then w, h = h, w end -- (steps say 0-3)
            assert(math.abs(p.x - q.x) >= (w + 1) / 2 or math.abs(p.y - q.y) >= (h + 1) / 2,
              "a pole on the " .. q.item .. ": " .. serpent.line(a.args.steps))
          end
        end
      end
    end
    "#;

/// The pole line each planner lays keeps off what the same plan puts down (the line was laid before the parts stood, so
/// nothing but the planner's own list kept it off them), and a drill whose furnace was moved out for a plan's part gets
/// no furnace back there.
pub(super) async fn plan_poles(server: &Server) -> R<()> {
    // (Only the small pole: a better one would reach without a line.)
    // A farm's line too keeps off its own tower, inserter and chest (the tower is Space Age's).
    if std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1") {
        case(
            server,
            "farm_line",
            &[PATCH, r#"put("small-electric-pole", 1.5, -13.5) put("electric-energy-interface", 0, -15)
        put("wooden-chest", 3.5, -13.5) -- (the line's first way round is taken: the other turns where the tower goes)
        local goal = {id = "g1", item = "wood", surface = s.name, farm = {entity = "agricultural-tower", plant = "tree-plant", electric = true,
          pole = "small-electric-pole", inserter = "inserter", chest = "wooden-chest", home = {x = 0.5, y = 0.5}}}
        local got, why
        for _ = 1, 50 do
          local a, w, looking = mod('farm').find_site(rec, goal, mod('autopilot_helpers').H, mod('cells'))
          got, why = a, w
          if not looking then break end
          storage.tick_budget, storage.outpost_turn = nil, nil
        end
        assert(got and got.line and #got.line > 0, "no site with a line: " .. tostring(why) .. " " .. serpent.line(got))
        for _, p in ipairs(got.line) do
          for at, half in pairs({[got.tower] = 1.5, [got.inserter] = 0.5, [got.chest] = 0.5}) do
            assert(math.abs(p.x - at.x) >= half + 0.5 or math.abs(p.y - at.y) >= half + 0.5, "a pole on the farm: " .. serpent.line(got))
          end
        end"#].concat(),
        )
        .await?;
    } else {
        skip("farm_line", "needs TEST_SPACE_AGE=1");
    }
    let rec = r#"for _, n in ipairs({"medium-electric-pole", "big-electric-pole", "substation"}) do f.recipes[n].enabled = false end
        local was = rec.auto
        rec.auto = {fails = {}, skip = {}, skipped = {}}
        e.clear_items_inside()
        "#;
    // The coal mine: its line comes from a pole west of it, across the drill's own ground.
    case(
        server,
        "mine_line",
        &[PATCH, APART, rec, r#"coal(-2, -2, 2, 2)
        f.technologies["electric-mining-drill"].researched = true
        put("boiler", 10, 10)
        put("small-electric-pole", 0.5, -12.5) put("electric-energy-interface", -1, -13)
        put("wooden-chest", 2.5, -12.5) -- (the line's first way round is taken: the other turns where the drill goes)
        rec.auto.mine_anchor = {x = 0.5, y = 0.5}
        for _, n in ipairs({"electric-mining-drill", "wooden-chest", "small-electric-pole"}) do e.insert{name = n, count = 20} end
        local ok, a, why = pcall(mod('autopilot_steam').coal_mine, rec, {engine = true, count = {}, poles = {}}, false)
        rec.auto = was e.clear_items_inside()
        assert(ok, a)
        assert(a, "why: " .. tostring(why))
        apart(a)"#].concat(),
    )
    .await?;
    // A drill beside the coal belt, the same way.
    case(
        server,
        "belt_line",
        &[PATCH, rec, r#"coal(-2, 1, 2, 4)
        put("small-electric-pole", 0.5, -12.5) put("electric-energy-interface", -1, -13)
        put("wooden-chest", -1.5, -12.5) -- (the line's first way round is taken: the other turns where the drill goes)
        local got = mod('autopilot').belt_drill_spot(e, {{position = {x = 0.5, y = 0.5}, direction = 1}}, "coal", nil, nil, nil, rec)
        rec.auto = was
        assert(got and #got.line > 0, "no drill with a line: " .. serpent.line(got))
        for _, p in ipairs(got.line) do
          assert(math.abs(p.x - got.drill.x) >= 2 or math.abs(p.y - got.drill.y) >= 2, "a pole on the drill: " .. serpent.line(got))
        end"#].concat(),
    )
    .await?;
    // The power plant's first step: the line to the first pole comes from the far side of its engine.
    case(
        server,
        "plant_line",
        &[PATCH, APART, rec, r#"rec.auto.plant = {offshore_pump = {direction = 0}, boiler = {position = {x = 0, y = -5.5}, direction = 1},
          room = {left_top = {x = -12, y = -12}, right_bottom = {x = 12, y = 20}}, rows = {}}
        put("small-electric-pole", -15.5, -6.5) put("electric-energy-interface", -17, -6)
        for _, n in ipairs({"steam-engine", "small-electric-pole", "boiler", "inserter"}) do e.insert{name = n, count = 20} end
        local ok, a, why = pcall(mod('autopilot_steam').more_power, rec, {engine = {status = 0}, count = {}, poles = {}}, 1, false)
        rec.auto = was e.clear_items_inside()
        assert(ok, a)
        assert(a and a.kind == "steps", serpent.line({a, why}))
        apart(a)"#].concat(),
    )
    .await?;
    // The ore lines' batch took a burner drill's furnace out where its pole goes: the furnace doesn't go back there.
    case(
        server,
        "planned_spot",
        &[PATCH, rec, r#"local drill = s.create_entity{name = "burner-mining-drill", position = {0, 0}, direction = defines.direction.south, force = f}
        rec.auto.ore_plan = {surface = s.name, places = {{"small-electric-pole", {position = {x = 0.5, y = 1.5}}}}}
        e.insert{name = "stone-furnace", count = 1}
        local ok, a = pcall(mod('autopilot_build').repair, rec, {count = {}, loop_drills = {}, loop_pairs = {}, broken = {},
          unfed = {{drill = drill, ore = "iron-ore"}}})
        rec.auto = was e.clear_items_inside()
        assert(ok, a)
        assert(a and a.kind == "pickup", "the furnace goes back on planned ground: " .. serpent.line(a))"#].concat(),
    )
    .await
}
