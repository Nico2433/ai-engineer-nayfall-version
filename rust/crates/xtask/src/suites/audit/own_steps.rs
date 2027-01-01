//! The audit's cases of keep-busy's own steps (auto/): what a player took out of them isn't chosen again or called built, and no step
//! comes round for ever in one tick.
use super::case;
use crate::R;
use crate::server::Server;

/// An iron line's belt, from (-0.5, 0.5) to the east, over ore below it only, on a live network; `grow()` is keep-busy's growth step, which may
/// be asked 50 times in the tick. `took(entity)`: a player mines it, a part of the works.
const LINE: &str = r#"e.teleport({-18, -18}) storage.goals, storage.parts = {}, nil
    for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
    local ap, parts, util = mod('autopilot'), mod('parts'), mod('util')
    for x = 4, 13 do for y = 1, 4 do s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 5000} end end
    for x = -1, 20 do s.create_entity{name = "transport-belt", position = {x + 0.5, 0.5}, direction = 4, force = f} end
    put("electric-energy-interface", 8, -8) for x = 2, 14, 6 do put("small-electric-pole", x + 0.5, -1.5) end put("small-electric-pole", 8.5, -5.5)
    local was = rec.auto
    local works = {works = true, owner = rec.id, id = "works", surface = s.name, status = "ACTIVE", parts = {}, check_at = game.tick + 1e6}
    rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, works = works,
      ore_plan = {done = true, parts = {}, places = {}, surface = s.name, layout = {n_iron = 2, n_copper = 0},
        fields = {["iron-ore"] = {bx = 0, by = 0, fwd = 1, kmin = 0, kmax = 0, along = {1, 0}, across = {0, 1}}}}}
    local a = rec.auto
    e.clear_items_inside() e.insert{name = "electric-mining-drill", count = 9} e.insert{name = "small-electric-pole", count = 20}
    local power = mod('power') local load = power.load power.load = function() return 0.1 end
    local own, asked = ap.grow_smelting, 0
    ap.grow_smelting = function(...) asked = asked + 1 if asked > 50 then error("asked itself again without end; last said: " .. tostring(a.news)) end return own(...) end
    local function grow() asked = 0 return ap.grow_smelting(rec, ap.survey(rec), false) end
    local function took(x) parts.taken(x.unit_number, nil) x.destroy() end
    local function up(job)
      for _, st in ipairs(job.args.steps) do
        local x = s.create_entity{name = st.item, position = {st.x, st.y}, direction = (st.direction or 0) * 4, force = f} assert(x, serpent.line(st))
        rec.built = rec.built or {} rec.built[x.unit_number] = x mod('core.built').add(rec, x) parts.bind(rec.id, works, x)
      end
    end
    local function drill(job) for _, st in ipairs(job and job.args.steps or {}) do if st.item == "electric-mining-drill" then return st end end end
    local function done() ap.grow_smelting, power.load, rec.auto = own, load, was e.clear_items_inside() storage.goals, storage.parts = {}, nil end
    "#;

/// Keep-busy's goal of 10 gears a minute with its one machine standing for `up` ticks; `made(from, to, n)`: n gears came out evenly between
/// those ticks ago; `look()` evaluates it; `said`: what its owner was told.
const GOAL: &str = r#"e.teleport({-18, -18}) storage.goals, storage.parts, storage.hands_off = {}, nil, nil
    for _, x in pairs(s.find_entities_filtered{area = {{-24, -24}, {24, 24}}}) do if x ~= e then x.destroy() end end
    local m = put("assembling-machine-1", 0.5, 0.5) m.set_recipe("iron-gear-wheel") rec.built = rec.built or {} rec.built[m.unit_number] = m mod('core.built').add(rec, m)
    put("small-electric-pole", 2.5, 0.5) put("electric-energy-interface", 5, 0)
    local goal = {id = "g301", item = "iron-gear-wheel", recipe = "iron-gear-wheel", status = "ACTIVE", surface = s.name, origin = "AUTONOMOUS", trace = {}, made = 0,
      kind = "automate", rate = 10, samples = {}, units = {}, created = game.tick - 60000,
      kit = mod('goal_kit').VANILLA,
      block = {placed = true, cells = {{x = 0.5, y = 0.5}}, machines = {"assembling-machine-1"}, recipes = {"iron-gear-wheel"}, outputs = {},
        kit = mod('goal_kit').VANILLA},
      tasks = {{id = "s", kind = "SUPPLY", target = "stone", rate = 30, status = "AVAILABLE", depends = {}},
        {id = "b", kind = "BUILD", target = "iron-gear-wheel", count = 1, status = "AVAILABLE", depends = {}}, {id = "v", kind = "VERIFY", status = "VERIFYING", depends = {"b"}}}}
    goal.block.kit = goal.kit
    storage.goals[rec.id] = {next = 302, list = {goal}}
    local function made(from, to, n)
      goal.samples, goal.made, goal.units, goal.evaluated = {}, n, {}, nil
      for ago = 30000, 60, -120 do goal.samples[#goal.samples + 1] = {tick = game.tick - ago, made = ago >= from and 0 or ago <= to and n or math.floor(n * (from - ago) / (from - to))} end
    end
    local said, change = {}, G.on_change
    G.on_change = function(_, _, text) said[#said + 1] = text end
    local function look() goal.evaluated = nil G.evaluate(rec, goal) if goal.slow_says then said[#said + 1], goal.slow_says = goal.slow_says, nil end return goal.tasks[3] end
    local function done() G.on_change = change storage.goals, storage.hands_off = {}, nil end
    "#;

/// The engineer's plant at (0.5, 0), back to the east, its second engine to go at (0.5, 8.5), where the pole `old` stands that joins `a` to `b`.
/// `grow(n)`: keep-busy's step at a high load, asked up to n times for a job; `up(job)` carries it out.
const PLANT: &str = r#"e.teleport({-18, -18}) storage.goals, storage.parts = {}, nil
    for _, x in pairs(s.find_entities_filtered{area = {{-60, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
    rec.built = rec.built or {}
    local was = rec.auto
    local plant = {surface = s.name, offshore_pump = {position = {x = -3.5, y = 0.5}, direction = 3}, boiler = {position = {x = 0.5, y = 0}, direction = 2},
      steam_engine = {position = {x = 0.5, y = 3.5}, direction = 2}, pipes = {}, room = {left_top = {x = -1, y = -4}, right_bottom = {x = 14, y = 13}}}
    rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, plant = plant}
    local st = rec.auto
    put("steam-engine", 0.5, 3.5) put("small-electric-pole", 2.5, 3.5)
    local a, b, old = put("small-electric-pole", -6.5, 7.5), put("small-electric-pole", 7.5, 7.5), put("small-electric-pole", 0.5, 7.5) put("electric-energy-interface", 9, 10)
    for i, n in pairs({["small-electric-pole"] = 40, ["steam-engine"] = 4, boiler = 2, pipe = 30, ["offshore-pump"] = 1, coal = 50}) do e.insert{name = i, count = n} end
    local function grow(n)
      for _ = 1, n or 1 do
        local job, why = mod('autopilot_steam').more_power(rec, {engine = {status = defines.entity_status.working}, count = {}}, 0.9, false)
        if job then return job, why end
      end
    end
    local function up(job)
      for _, x in ipairs(job.args.steps) do
        if x.action == "place" then assert(s.create_entity{name = x.item, position = {x.x, x.y}, direction = (x.direction or 0) * 4, force = f}, serpent.line(x))
        elseif x.action == "pick_up" then s.find_entities_filtered{position = {x.x, x.y}, radius = 0.3, force = f}[1].destroy() end
      end
    end
    local water = {}
    local function lake() for x = -34, -30 do for y = -6, 6 do water[#water + 1] = {name = "water", position = {x, y}} end end s.set_tiles(water) end
    local function done() for _, t in pairs(water) do t.name = "grass-1" end s.set_tiles(water) rec.auto = was e.clear_items_inside()
      for _, x in pairs(s.find_entities_filtered{area = {{-60, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end end
    "#;

/// An empty patch with a powered pole, the engineer's state new and its works' holder empty; `with(t, key, value, fn)` replaces a field for a call.
const BARE: &str = r#"e.teleport({-18, -18}) storage.goals, storage.parts = {}, nil
    for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
    rec.built = rec.built or {}
    local was, parts, core = rec.auto, mod('parts'), mod('core.built')
    local works = {works = true, owner = rec.id, id = "works", surface = s.name, status = "ACTIVE", parts = {}, check_at = game.tick + 1e6}
    rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, works = works}
    local a = rec.auto e.clear_items_inside()
    local function own(x) rec.built[x.unit_number] = x core.add(rec, x) return x end
    local pole = own(put("small-electric-pole", 0.5, 0.5)) put("electric-energy-interface", 3, 0)
    local function with(t, key, value, fn) local old = rawget(t, key) t[key] = value local ok, err = pcall(fn) t[key] = old if not ok then error(err, 0) end end
    local function done() rec.auto, rec.job, rec.starter = was, nil, nil e.clear_items_inside() storage.goals, storage.parts = {}, nil end
    "#;

pub(super) async fn cases(server: &Server) -> R<()> {
    let bare = |name: &'static str, body: &'static str| {
        let code = [
            BARE,
            "local ok, err = pcall(function()\n",
            body,
            "\nend) done() assert(ok, err)",
        ]
        .concat();
        async move { case(server, name, &code).await }
    };
    // The radar is one of the works: mined by a player it stays out, there and elsewhere; destroyed it is put back.
    bare(
        "radar_taken",
        r#"e.insert{name = "radar", count = 3} local D = mod('autopilot_defend') local w = {count = {}}
        local job = D.radar(rec, w) assert(job, "a radar goes up") local at = job.args.steps[1]
        local r = own(put("radar", at.x, at.y)) assert(not D.radar(rec, w))
        parts.taken(r.unit_number, nil) r.destroy()
        for _ = 1, 3 do job = D.radar(rec, w) assert(not job, "put back at " .. serpent.line(job and job.args.steps)) end
        assert(#parts.lost(works) == 0)
        parts.restore(works) r = own(put("radar", at.x, at.y)) parts.bind(rec.id, works, r) parts.died(r) r.destroy()
        assert(#parts.lost(works) == 1, "what is destroyed is put back")
        -- (A save from before the works were kept: the radar and the storage chest that stand become some of them.)
        -- (On loading, before any decision: a player's hand on them counts at once.)
        a.works, storage.parts, storage.goals = nil, nil, {} r = own(put("radar", at.x, at.y)) local c = own(put("iron-chest", -6.5, -6.5)) a.stash = {{x = -6.5, y = -6.5}}
        parts.adopt_saved()
        for _, x in pairs({r, c}) do parts.taken(x.unit_number, nil) assert(parts.removed_at(a.works, x.position), x.name .. " of an older save isn't known") x.destroy() end
        assert(not D.radar(rec, w), "an older save's radar is put back")"#,
    )
    .await?;
    // A storage chest a player mined: the next one goes somewhere else.
    bare(
        "stash_taken",
        r#"local S, H = mod('stash'), mod('autopilot').H e.insert{name = "iron-chest", count = 3} e.insert{name = "stone", count = 3000}
        while e.get_main_inventory().count_empty_stacks() > 0 do e.get_main_inventory().find_empty_stack().set_stack{name = "wooden-chest", count = 1} end
        local job = S.decide(rec, {count = {}}, H, {}) assert(job, "a chest") local at = job.args.steps[1] assert(at.item == "iron-chest", serpent.line(at))
        local c = own(put("iron-chest", at.x, at.y)) parts.bind(rec.id, works, c) parts.taken(c.unit_number, nil) c.destroy() a.stash = nil
        job = S.decide(rec, {count = {}}, H, {}) assert(job, "another chest") local to = job.args.steps[1]
        assert(to.item == "iron-chest" and not (to.x == at.x and to.y == at.y), "on the emptied spot: " .. serpent.line(to))"#,
    )
    .await?;
    // The upkeep's own step puts coal it hasn't got into a furnace: it digs it, and nothing of that becomes a player's order with drills.
    bare(
        "upkeep_own",
        r#"for x = -30, -10 do for y = 10, 20 do s.create_entity{name = "coal", position = {x + 0.5, y + 0.5}, amount = 5000} end end
        local J = mod('jobs') local furnace = put("stone-furnace", -14, -14) rec.job, rec.starter = nil, nil
        local function start(defense)
          rec.job, rec.starter = nil, nil
          local ok, err = pcall(J.start, rec, "insert", {item = "coal", count = 12, x = -14, y = -14, defense = defense})
          if ok and rec.job and rec.job.obtain then rec.job.obtain = nil ok, err = pcall(J.insert_plan, rec, rec.job, rec.job.plan_args) end
          return ok, err
        end
        -- (The flat test map's own patches aren't seen as drillable: answered here.)
        with(mod('reach'), "drilled_here", function() return true end, function() with(J, "starter_fuel", function() return "coal" end, function()
        local ok, why = start(nil)
        assert(rec.starter, "a player's order gets its drills, as before: " .. serpent.line({ok, why, rec.job and rec.job.describe}))
        start("upkeep") assert(not rec.starter, "its own upkeep is taken for an order: " .. serpent.line(rec.starter))
        rec.job, rec.starter = nil, nil
        pcall(J.start, rec, "upkeep", {steps = {{action = "insert", item = "coal", count = 12, x = -14, y = -14}}, tolerant = true, defense = "upkeep", describe = "upkeep"})
        for _ = 1, 5 do if rec.job then pcall(mod('jobs').tick, rec) end end
        assert(not rec.starter, "a step of its own upkeep is taken for an order: " .. serpent.line(rec.starter))
        end) end)"#,
    )
    .await?;
    // The percentage said with a technology is that technology's.
    bare(
        "own_progress",
        r#"local T, O = f.technologies, mod('autopilot_build_order') local function off(n) T[n].researched = false end
        local kept = {} for n, t in pairs(T) do kept[n] = t.researched end
        for _, n in ipairs({"automation", "logistics", "stone-wall", "electric-mining-drill"}) do off(n) end
        local lab = put("lab", 6.5, 6.5) local said
        local ok, err = pcall(function()
          f.cancel_current_research() f.research_queue = {"stone-wall"} f.research_progress = 0.9
          local current = f.current_research assert(current and current.name == "stone-wall", tostring(current and current.name))
          e.insert{name = "automation-science-pack", count = 200}
          lab.insert{name = "automation-science-pack", count = 50}
          local _, why = O.research(rec, {labs = {lab}, count = {}}) said = why
        end)
        f.cancel_current_research() for n, r in pairs(kept) do T[n].researched = r end
        assert(ok, err) assert(said and said:find("researching", 1, true) and not said:find("stone", 1, true) and said:find("(0%)", 1, true), tostring(said))"#,
    )
    .await?;
    // Fuel out of reach is said once, and again when it had been back and is gone anew.
    bare(
        "fuel_out",
        r#"local A, U = mod('autopilot'), mod('autopilot_upkeep') local near, i = false, 0
        local furnace = own(put("stone-furnace", 6, 6)) local w = {burners = {furnace}, loop_drills = {}, mine_chests = {}, furnaces = {}, plate_chests = {}, poles = {}, drills = {}, count = {}}
        local function said() local n = 0 for _, l in ipairs(a.log or {}) do if l.text:find("is left within reach", 1, true) then n = n + 1 end end return n end
        local function nothing() return nil end
        with(A, "minable_near", function() return near end, function() with(A, "outlet_productive", function() return false end, function()
        with(A, "from_chests", nothing, function() with(A, "feeder_fuel", nothing, function()
          local function look(is) near = is i = i + 1 mod('autopilot_core').tell(rec, "something else " .. i) return U.maintenance(rec, w) end
          look(false) look(false) assert(said() == 1, "said " .. said() .. ": " .. serpent.line(a.log))
          look(true) assert(said() == 1) look(false) look(false) assert(said() == 2, "gone anew, said " .. said() .. ": " .. serpent.line(a.log))
        end) end) end) end)"#,
    )
    .await?;
    // No ground for turrets at one place: another guard is still a reason to guard first, and that place is one again after a while.
    bare(
        "turret_room",
        r#"local D, pol, P = mod('autopilot_defend'), mod('pollution'), mod('guard_places')
        storage.guard = nil storage.keep_busy = storage.keep_busy or {} local busy = storage.keep_busy[rec.id] storage.keep_busy[rec.id] = true
        local function toward(x) P.cloud(s.index, f.index, rec.id, {{x = x, y = 0, near = true}}, {}) end
        local function place() return P.spots(s.index, f.index)[1].place end
        toward(0)
        local tech = f.technologies["gun-turret"] local had = tech.researched tech.researched = true
        local w = {turrets = {}, count = {}} e.insert{name = "gun-turret", count = 4} e.insert{name = "firearm-magazine", count = 60}
        for x = -14, 14 do for y = -14, 14 do if s.can_place_entity{name = "stone-wall", position = {x + 0.5, y + 0.5}, force = f} then put("stone-wall", x + 0.5, y + 0.5) end end end
        local ok, err = pcall(function()
          with(pol, "threatened", function() return true end, function() with(pol, "guarded", function() return false end, function()
            assert(D.guard_first(rec, w), "it guards first")
            assert(not D.defend(rec, w) and a.news:find("no room", 1, true), tostring(a.news))
            assert(not D.guard_first(rec, w), "there is no room for them")
            toward(200) assert(D.guard_first(rec, w), "one place without room ended guarding first for good")
            toward(0) place().off_till = game.tick
            assert(D.guard_first(rec, w), "it isn't looked at again")
          end) end)
        end)
        tech.researched = had storage.guard, storage.keep_busy[rec.id] = nil, busy assert(ok, err)"#,
    )
    .await?;
    let plant = |name: &'static str, body: &'static str| {
        let code = [
            PLANT,
            "local ok, err = pcall(function()\n",
            body,
            "\nend) done() assert(ok, err)",
        ]
        .concat();
        async move { case(server, name, &code).await }
    };
    // An engineer's own pole where the engine goes, no single spot near it holding both its neighbours: a way round, and the engine goes up.
    plant(
        "pole_round",
        r#"rec.built[old.unit_number] = old
        local job = grow() assert(job, "it can't grow: " .. tostring(st.news)) up(job)
        assert(not old.valid, "the pole still stands: " .. serpent.line(job.args.steps))
        assert(a.electric_network_id == b.electric_network_id, "the way round doesn't join what the pole did")
        job = grow() local on for _, x in ipairs(job and job.args.steps or {}) do if x.item == "steam-engine" and x.x == 0.5 and x.y == 8.5 then on = true end end
        assert(on, "no second engine: " .. serpent.line(job) .. " " .. tostring(st.news))"#,
    )
    .await?;
    // A player's pole there: it stays, another plant is sited by the water, said once.
    plant(
        "plant_anew",
        r#"lake() local n = 0
        local job = grow(400) assert(job, "no other plant: " .. tostring(st.news))
        local items = {} for _, x in ipairs(job.args.steps) do if x.action == "place" then items[x.item] = x end end
        assert(items["offshore-pump"] and items["offshore-pump"].x < -20 and old.valid, serpent.line(items))
        for _, l in ipairs(st.log) do if l.text:find("can't grow", 1, true) then n = n + 1 end end assert(n == 1, serpent.line(st.log))
        for _ = 1, 6 do up(job) job = grow() if not job then break end if (job.args.steps[1] or {}).item == "steam-engine" then break end end
        local g = s.find_entities_filtered{name = "steam-engine", area = {{-34, -20}, {-5, 20}}}[1] assert(g, "the new plant's engine") assert(old.valid)
        local on = mod('poles').supplier(s, f, g.bounding_box) assert(on and on.electric_network_id == a.electric_network_id, "on the same network")"#,
    )
    .await?;
    // No water for another: said once, however often it is asked.
    plant(
        "plant_stuck",
        r#"local n = 0 for i = 1, 5 do st.power_retry = nil grow(300) mod('autopilot_core').tell(rec, "something else " .. i) end
        for _, l in ipairs(st.log or {}) do if l.text:find("can't grow", 1, true) then n = n + 1 end end
        assert(n == 1 and old.valid, n .. " " .. serpent.line(st.log))"#,
    )
    .await?;
    let goal = |name: &'static str, body: &'static str| {
        let code = [
            GOAL,
            "local ok, err = pcall(function()\n",
            body,
            "\nend) done() assert(ok, err)",
        ]
        .concat();
        async move { case(server, name, &code).await }
    };
    // One good minute is not a rate it keeps: still measured, but the next goals may start; five such minutes are, and it says that rate.
    goal(
        "goal_kept",
        r#"assert(G.next_autonomous(rec) == nil, "the next one waits for its machines")
        made(3600, 60, 11) local v = look()
        assert(goal.status == "ACTIVE" and v.status == "VERIFYING", "done after one minute: " .. tostring(goal.reason))
        assert(v.measured < 4, "it says what it keeps, not its best minute: " .. tostring(v.measured))
        assert(G.next_autonomous(rec), "the next one may start")
        made(18000, 0, 46) v = look()
        assert(goal.status == "COMPLETE", v.status .. " " .. tostring(v.measured))
        assert(math.abs(v.measured - 9.2) < 0.4 and said[1]:find("0.15", 1, true) and said[1]:find("over 5 minutes", 1, true), said[1])
        -- (One done in a save that measured a minute, and kept no word of it.)
        assert(G.describe(goal).verified:find("over 5 minutes", 1, true)) v.over = nil v.rate, v.target = 10, "iron-gear-wheel" goal.tasks[2].rate, goal.tasks[2].item = 10, "iron-gear-wheel" local d = G.describe(goal, true)
        assert(d.verified:find("measured over a minute;", 1, true) and d.tasks[3]:find("over a minute", 1, true), d.verified .. " " .. d.tasks[3])"#,
    )
    .await?;
    // Blocked after it was done, and taken up while it gives a third of its rate: it isn't finished by the old measure.
    goal(
        "goal_taken_up",
        r#"local function later() goal.finished = game.tick - mod('util').RETRY_TICKS end
        local ways = {
          {"by hand", function() G.take_up(rec.id, goal) end},
          {"keep-busy's retry", function() later() local _, _, again = G.next_autonomous(rec) assert(again == goal, "not tried again") end},
          {"the retry of the owner's", function() goal.origin = "PLAYER" later() local book = storage.goals[rec.id] book.replan_at = 0 G.replan_tick(rec) goal.origin = "AUTONOMOUS" end},
          {"keep-busy off and on", function() goal.status = "ACTIVE" G.keep_busy_changed(rec, false) assert(goal.status == "PAUSED") G.keep_busy_changed(rec, true) end},
        }
        for _, way in ipairs(ways) do
          made(18000, 0, 46) look() assert(goal.status == "COMPLETE", way[1] .. ": measured anew it is done: " .. goal.status)
          G.block(rec, goal, "EXECUTOR_ERROR", "set by the case") made(30000, 0, 28) way[2]() local v = look()
          assert(goal.status == "ACTIVE" and v.status == "VERIFYING" and not v.measured, way[1] .. ": " .. goal.status .. " " .. v.status .. " " .. tostring(goal.reason))
          assert(goal.lets_on, "it ran once")
        end
        -- (A finished one paused with keep-busy is finished still, and says so.)
        made(18000, 0, 46) look() local said = goal.reason G.keep_busy_changed(rec, false) G.keep_busy_changed(rec, true) look()
        assert(goal.status == "COMPLETE" and said and goal.reason == said, goal.status .. " " .. tostring(goal.reason))"#,
    )
    .await?;
    // A third of its rate for ten minutes: said once what is short, carried by hand or not, and it holds nothing up; its turns alternate.
    goal(
        "goal_slow",
        r#"made(30000, 0, 28) look()
        assert(#said == 0 and G.next_autonomous(rec) == nil, "it has just been built")
        goal.up_since = game.tick - 36000 made(30000, 0, 28) look() look()
        assert(goal.status == "ACTIVE" and #said == 1, #said .. " " .. tostring(said[1]))
        assert(said[1]:find("0.05", 1, true) and said[1]:find("too little stone (0 of 30 a minute", 1, true), said[1])
        assert(G.next_autonomous(rec), "it holds the next one up")
        local other = {id = "g302", item = "pipe", status = "ACTIVE", surface = s.name, origin = "AUTONOMOUS", tasks = {}, trace = {}} table.insert(storage.goals[rec.id].list, other)
        rec.goal_turn = "g302" assert(G.runnable(rec, true)[1] == goal) rec.goal_turn = "g301" assert(G.runnable(rec, true)[1] == other, "it is fed first every time") rec.goal_turn = nil"#,
    )
    .await?;
    // Three slow goals and one being built: each trip of one of them is followed by the others, and all three get their turn.
    goal(
        "goal_round",
        r#"goal.lets_on = true local list = storage.goals[rec.id].list
        for i = 2, 4 do list[i] = {id = "g30" .. i, item = "pipe", status = "ACTIVE", surface = s.name, origin = "AUTONOMOUS", tasks = {}, trace = {}, lets_on = i < 4 or nil, block = {placed = true}} end
        local went = {} for i = 1, 9 do
          local first = G.runnable(rec, true)[1] assert(#G.runnable(rec, true) == 4) went[i] = first.id
          rec.goal_turn, first.turn_at = first.id, game.tick - 100 + i
        end
        rec.goal_turn = nil went = table.concat(went, " ")
        assert(went == "g301 g304 g302 g304 g303 g304 g301 g304 g302", went) list[4] = nil went = {}
        for i = 1, 4 do local first = G.runnable(rec, true)[1] went[i] = first.id rec.goal_turn, first.turn_at = first.id, game.tick - 50 + i end
        rec.goal_turn = nil went = table.concat(went, " ") assert(went == "g303 g301 g302 g303", went)"#,
    )
    .await?;
    // A mall one of whose items doesn't come (what it takes isn't there): built it holds the next ones up for ten minutes, no longer. Nor does an outpost.
    goal(
        "mall_waits",
        r#"goal.item, goal.kind, goal.products = "mall", "mall", {"iron-gear-wheel"} local v = look()
        assert(v.status == "VERIFYING" and G.building(goal), v.status)
        goal.up_since = game.tick - 36000 look() assert(goal.status == "ACTIVE" and not G.building(goal), "it holds up what comes next")
        goal.block, goal.outpost = nil, {placed = true} assert(not G.building(goal), "an outpost does") goal.outpost.placed = nil assert(G.building(goal))"#,
    )
    .await?;
    // A supply line just built up, its rate not steady yet and its asker still short: it is what is coming, no second line beside it. Once it was
    // slow for long, another is asked for.
    goal(
        "supply_measured",
        r#"local supply, asked, was = mod('supply_goals'), 0, {G.add, G.planned, G.supply_short}
        goal.item, goal.add_tag, goal.line, goal.lets_on = "iron-plate", "supply1", {units = 1}, true goal.tasks[2].built = 1
        local asker = {id = "g302", item = "pipe", kind = "automate", status = "ACTIVE", surface = s.name, origin = "AUTONOMOUS", rate = 60, tasks = {}, trace = {}} table.insert(storage.goals[rec.id].list, asker)
        G.supply_short = function() return {{item = "iron-plate", need = 60, have = 20, ore = {name = "iron-ore"}, per_item = 1}} end G.planned = function() return true end
        G.add = function() asked = asked + 1 return {id = "g303", status = "ACTIVE", line = {}, add_tag = "supply2"} end
        local tried = rec.supply_tried rec.supply_tried = {[s.name .. "|iron-plate"] = {tick = game.tick - 18001}}
        local ok, err = pcall(function()
          supply.step(rec, asker, function() end) assert(asked == 0 and asker.short:find("building g301", 1, true), asked .. " " .. tostring(asker.short))
          goal.told, asker.supply_at = {slow = true}, nil supply.step(rec, asker, function() end) assert(asked == 1, "nothing more is asked for: " .. tostring(asker.short))
        end) G.add, G.planned, G.supply_short = was[1], was[2], was[3] rec.supply_tried = tried assert(ok, err)"#,
    )
    .await?;
    // Asked for again at another rate: one that gives its rate stays and another goes up; one that stands and gives far too little is that goal still.
    goal(
        "goal_again",
        r#"goal.origin = "PLAYER" goal.up_since = game.tick - 36000 made(30000, 0, 28) look() assert(goal.lets_on)
        local got, had = G.add(rec, "iron-gear-wheel", 20, "PLAYER", nil, nil, true) assert(got == goal and had, "a second one beside one that gives too little: " .. got.id)
        local ok, why = pcall(G.add, rec, "iron-gear-wheel", 20, "PLAYER", "copper-cable", nil, true) assert(not ok and tostring(why.message):find("cancel it", 1, true), serpent.line(why))
        goal.told = nil made(3600, 60, 11) goal.tasks[3].measured = 10 got = G.add(rec, "iron-gear-wheel", 20, "PLAYER", nil, nil, true)
        assert(got ~= goal, "more than it gives isn't planned")"#,
    )
    .await?;
    // Machines the engineer feeds by hand move to the bus once they only are measured, also those that never keep their rate; not while some
    // are being built, and moved they are being built again.
    goal(
        "goal_moves",
        r#"local cells, S = mod('cells'), {bus_slots = {}, fails = {}, skipped = {}} goal.block.poles = {{x = 2.5, y = 0.5}}
        local h = {state = function() return S end, tell = function() end}
        local function move() return cells.move_to_bus(rec, {science = {}, inserters = {}}, h, true) end
        assert(not move() and G.has_work(rec, true), "moved while it is being built")
        made(3600, 60, 11) look() assert(goal.status == "ACTIVE" and goal.lets_on, goal.status)
        local job = move() assert(job and job.describe:find("iron-gear-wheel", 1, true), "it waits for five minutes of its rate: " .. serpent.line(job))
        assert(not G.has_work(rec, true), "it says there is something left to build")
        local other = {id = "g302", item = "pipe", status = "ACTIVE", surface = s.name, origin = "AUTONOMOUS", tasks = {}, trace = {}} table.insert(storage.goals[rec.id].list, other)
        assert(not move(), "moved while another is being built") table.remove(storage.goals[rec.id].list)
        goal.lets_on = nil goal.up_since = game.tick - 36000 made(30000, 0, 28) look()
        assert(goal.status == "ACTIVE" and #said == 1 and move(), "one that never keeps its rate stays off the bus for good")
        m.destroy() assert(not move() and not goal.block and not goal.lets_on, "still as measured before") assert(not move() and G.has_work(rec, true))
        goal.block = {placed = true, cells = {}, recipes = {}, machines = {}, outputs = {}, kit = mod('goal_kit').VANILLA} goal.tasks[2].status = "COMPLETE"
        goal.lets_on = true assert(not move() and S.moved.g301, "moved twice")"#,
    )
    .await?;
    // The bus's red science has replaced the build order's own: that isn't "given up", so it is never taken up again (it was, every half
    // hour: the old assembler built beside the bus, research held meanwhile, and picked up again with a lab of the bus's). It falls when
    // what replaced it is gone.
    goal(
        "red_replaced",
        r#"local cells, again = mod('cells'), mod('autopilot_again')
        local S = {bus_slots = {}, fails = {}, skipped = {}, science_lanes = {["automation-science-pack"] = "south"}, complete = true}
        goal.item, goal.status, goal.lets_on, goal.block.bus = "automation-science-pack", "COMPLETE", true, {slot = 0}
        local h = {state = function() return S end, tell = function() end}
        local function move(old) return cells.move_to_bus(rec, {science = old or {}, inserters = {}}, h, true) end
        local function marks() return tostring(S.skipped.science) .. " " .. tostring(S.skipped.science_gears) .. " " .. tostring(S.skipped.more_science) end
        -- (As long as it takes keep-busy to take up all it gave up on: each wait is over, one a look.)
        local function later() for _ = 1, 6 do S.again_check, S.again_at = 0, 0 for _, x in pairs(S.again or {}) do if x.due then x.due = game.tick end end again.again(S, 3, 9) end end
        local function kept(when) assert(S.skipped.science and S.skipped.science_gears and S.skipped.more_science, when .. ": " .. marks()) end
        local function fallen(when) assert(not (S.skipped.science or S.skipped.science_gears or S.skipped.more_science) and S.complete == nil, when .. ": " .. marks()) end
        assert(move({{asm = m}}), "the old one isn't picked up") kept("picked up") later() kept("taken up again as if it had failed")
        -- (None of its own to pick up: the bus's stands in all the same, or one is built beside it.)
        S.skipped, S.again = {}, nil move() kept("the build order would build a hand-fed one beside the bus's")
        -- (A save from before: marked as given up.)
        S.skipped = {science = true, science_gears = true, more_science = true} S.again = nil move() later() kept("a save from before")
        -- Its machines being put back, or a part of them lost to biters: still replaced.
        goal.status, goal.lets_on = "ACTIVE", nil move() kept("being built again")
        goal.status, goal.lost = "BLOCKED", true move() kept("a lost part to be put back")
        for why, gone in pairs({["given up"] = function() goal.status, goal.lost = "BLOCKED", nil end,
            ["a part the player took"] = function() goal.status = "PAUSED_BY_OWNER" end, ["cancelled"] = function() goal.status = "CANCELLED" end,
            ["its lane released"] = function() S.science_lanes = nil end}) do
          goal.status, goal.lets_on, S.science_lanes = "COMPLETE", true, {["automation-science-pack"] = "south"} move() kept("back")
          S.complete = true gone() move() fallen(why)
        end"#,
    )
    .await?;
    // A measured one's missing part that can't be put back three times: it still works, it isn't blocked.
    goal(
        "goal_part_lost",
        r#"made(3600, 60, 11) look() assert(goal.lets_on)
        local A = mod('autopilot') local was = rec.auto rec.auto = {fails = {["goal:g301"] = 2}, home = {x = 0, y = 0}, skip = {}, skipped = {}}
        local ok, err = pcall(function()
          A.finished(rec, {describe = "putting an inserter back", auto = {goal_id = "g301", origin = "AUTONOMOUS", label = "iron-gear-wheel machines"}}, false, "in the way")
          assert(goal.status == "ACTIVE", goal.status .. ": " .. tostring(goal.reason)) assert(goal.parts_checked == game.tick, "tried again at once")
        end) rec.auto = was assert(ok, err)"#,
    )
    .await?;
    // A line's belts over the engineer's own pole, its neighbours a wire's length off on both sides: the way round goes up first, and what
    // the pole joined stays joined.
    bare(
        "belt_pole_round",
        r#"local function pole_at(x, y) return own(put("small-electric-pole", x, y)) end
        local near, old, far = pole_at(0.5, 12.5), pole_at(0.5, 19.5), pole_at(0.5, 26.5)
        assert(near.electric_network_id == far.electric_network_id, "one line of poles")
        local places = {} for _, y in ipairs({13.5, 16.5, 19.5}) do for x = -9.5, 9.5 do places[#places + 1] = {"transport-belt", {position = {x = x, y = y}, direction = 4}} end end
        local function up(steps, n)
          for i = 1, n do
            local x = steps[i]
            if x.action == "pick_up" then s.find_entities_filtered{position = {x.x, x.y}, radius = 0.3, force = f}[1].destroy()
            elseif x.item ~= "transport-belt" then
              for _, pl in ipairs(places) do assert(math.abs(pl[2].position.x - x.x) >= 1 or math.abs(pl[2].position.y - x.y) >= 1, "on the line's ground: " .. serpent.line(x)) end
              own(assert(s.create_entity{name = x.item, position = {x.x, x.y}, force = f}, serpent.line(x)))
            end
          end
        end
        local steps = mod('autopilot_footprint').clear_way(rec, {{action = "place", item = "transport-belt", x = 0.5, y = 19.5}}, places) local out for i, x in ipairs(steps) do if x.action == "pick_up" then out = i end end
        assert(out == #steps - 1, "the pole comes out last, before its belt: " .. serpent.line(steps))
        up(steps, out)
        assert(not old.valid and near.electric_network_id == far.electric_network_id, "what the pole joined is cut: " .. serpent.line(steps))"#,
    )
    .await?;
    // The pairs the ore lines replace come out with the poles that only served them; one that powers or holds something else stays.
    bare(
        "pair_poles",
        r#"local ap = mod('autopilot')
        local function pole_at(x, y) return own(put("small-electric-pole", x, y)) end
        pole_at(7.5, -1.5) pole_at(11.5, -4.5) pole_at(16.5, -6.5)
        local drill, furnace = own(put("electric-mining-drill", 14.5, -6.5)), own(put("stone-furnace", 14, -4))
        local fed = put("stone-furnace", -10, -10) fed.insert{name = "iron-ore", count = 5}
        a.ore_plan = {done = true, surface = s.name, parts = {}, places = {}, fields = {}}
        local function picks()
          local out = {}
          with(ap, "lines_make", function() return true end, function()
            local job = assert(ap.ore_lines(rec, {line_furnaces = {fed}, burner_pairs = {}, dry_pairs = {}, count = {},
              electric_pairs = {{drill = drill, furnace = furnace, ore = "iron-ore"}}}), "no pick-up")
            for _, st in ipairs(job.args.steps) do out[#out + 1] = st.x .. "," .. st.y end
          end)
          return table.concat(out, " ")
        end
        local got = picks() assert(got == "7.5,-1.5 11.5,-4.5 16.5,-6.5 14.5,-6.5 14,-4", "its whole feed line: " .. got)
        local arm = own(put("inserter", 10.5, -6.5))
        got = picks() assert(got == "16.5,-6.5 14.5,-6.5 14,-4", "a pole that powers an inserter stays: " .. got)
        arm.destroy() put("small-electric-pole", 9.5, 3.5)
        got = picks() assert(got == "11.5,-4.5 16.5,-6.5 14.5,-6.5 14,-4", "a pole a player's hangs from stays: " .. got)"#,
    )
    .await?;
    let run = |name: &'static str, body: &'static str| {
        let code = [
            LINE,
            "local ok, err = pcall(function()\n",
            body,
            "\nend) done() assert(ok, err)",
        ]
        .concat();
        async move { case(server, name, &code).await }
    };
    // A drill beside the line that a player mined: another spot, clear of the one emptied.
    run(
        "grow_taken",
        r#"local job = grow() local at = drill(job) assert(at, "a drill beside the belt: " .. serpent.line(job))
        up(job) local x = util.standing(s, f, "electric-mining-drill", {x = at.x, y = at.y}) assert(x)
        grow() assert(tostring(a.news):find("Added a drill", 1, true), "built: " .. tostring(a.news))
        took(x) a.news, a.growing, a.field_retry_at = nil, nil, {}
        for _ = 1, 30 do
          job = grow() local to = drill(job)
          if to then assert(math.max(math.abs(to.x - at.x), math.abs(to.y - at.y)) >= 3, "back on the emptied spot: " .. to.x .. "," .. to.y) break end
        end
        assert(drill(job), "the rest of the ore is still there: " .. tostring(a.news))
        assert(not a.news, "nothing was built: " .. tostring(a.news))"#,
    )
    .await?;
    // The engineer's own pole on the tiles the belt goes on by is moved; a player's stays, and is named.
    run(
        "grow_pole",
        r#"for x = -6, -1 do for y = -4, 4 do s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 5000} end end
        e.insert{name = "transport-belt", count = 20} rec.built = rec.built or {}
        local pole = put("small-electric-pole", -2.5, 0.5) rec.built[pole.unit_number] = pole
        local job = assert(grow(), "the line doesn't grow past the engineer's pole: " .. tostring(a.news))
        local up_at, moved, gone, belt
        for i, st in ipairs(job.args.steps) do
          if st.action == "pick_up" and st.x == -2.5 and st.y == 0.5 then gone = i end
          if st.item == "small-electric-pole" and st.y == 0.5 and st.x == -2.5 then error("placed back on the belt") end
          if st.item == "small-electric-pole" then up_at = up_at or i end
          if st.item == "transport-belt" and st.x == -2.5 then belt = i end
        end
        assert(up_at and gone and belt and up_at < gone and gone < belt, "another pole up, then this one off, then the belt: " .. serpent.line(job.args.steps))
        pole.destroy()
        -- (Ore under the line's next drills alone: none for a drill beside the belt.)
        for _, x in pairs(s.find_entities_filtered{name = "iron-ore"}) do if x.position.x > -2 or x.position.x < -5 then x.destroy() end end
        local theirs = put("small-electric-pole", -2.5, 0.5)
        a.growing, a.field_retry_at, a.news, a.branch_at, a.said = nil, {}, nil, nil, nil
        job = grow() assert(not job, "built over a player's pole: " .. serpent.line(job))
        -- (No side belt either: its rows count as tried.)
        a.branch_at = {["iron-ore"] = {i = 0, n = 99}}
        job = grow() assert(not job, "built over a player's pole: " .. serpent.line(job))
        assert(theirs.valid and tostring(a.news):find("a small-electric-pole at", 1, true), "what stands in the way: " .. tostring(a.news))"#,
    )
    .await?;
    // Taken out while it goes up: not built, not said to be, and left for a while.
    run(
        "grow_gone",
        r#"local job = grow() assert(drill(job)) up(job)
        for _, st in ipairs(job.args.steps) do took(util.standing(s, f, st.item, {x = st.x, y = st.y})) end
        a.news = nil local again = grow()
        assert(not drill(again), "put back: " .. serpent.line(again))
        assert(not tostring(a.news):find("Added", 1, true), tostring(a.news))
        assert(not a.growing and a.field_retry_at["iron-ore"] > game.tick, serpent.line({a.growing, a.field_retry_at}))"#,
    )
    .await?;
    // The two furnaces a column grows by, upgraded by a player before the column was finished: they stand, the column is longer, nothing is blocked.
    run(
        "grow_upgraded",
        r#"local places = {} for i = 0, 1 do
          places[i + 1] = {"stone-furnace", {position = {x = 26 + i * 4, y = 10}}}
          local x = put("steel-furnace", 26 + i * 4, 10) rec.built = rec.built or {} rec.built[x.unit_number] = x parts.bind(rec.id, works, x)
        end
        a.growing = {kind = "column", ore = "iron-ore", n_iron = 4, n_copper = 0, places = places, describe = "adding two furnaces"}
        local job = grow() assert(not (job and job.fix == "grow" and #job.args.steps > 0 and job.describe == "adding two furnaces"), "built over: " .. serpent.line(job))
        assert(not (a.grow_blocked or {})["column:iron-ore"], "the column is blocked, without a word")
        assert(a.ore_plan.layout.n_iron == 4 and tostring(a.news):find("Added two furnaces", 1, true), a.ore_plan.layout.n_iron .. " " .. tostring(a.news))"#,
    )
    .await?;
    // Whatever step comes round without end in one tick: stopped, left a while, and the others go on.
    server.expect_fault("it came round more than");
    run(
        "round_stopped",
        r#"local stage, n, why = mod('autopilot_place').stage, 0, nil
        local function place(label) return stage(rec, {}, {label = label, places = {}, row = 'try', as_stands = true}) end
        local function round(label) for i = 1, 500 do local state, _, said = place(label) if state == 'wait' then return i, mod('words.init').say(said) end end end
        n, why = round("circle") assert(n and n > 24 and n < 100, "went on: " .. tostring(n)) assert(why:find("circle", 1, true), tostring(why))
        assert(round("circle") == 1, "rests") assert(place("another") == "done", "the others go on")
        a.resting.circle, a.rounds = game.tick, nil assert(place("circle") == "done", "asked again after the rest")"#,
    )
    .await?;
    Ok(())
}
