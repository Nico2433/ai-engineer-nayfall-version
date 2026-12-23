//! Cases from the audit of auto/ and production/, each a few calls of the mod's own functions on flat grass: no tool call is a raw
//! Lua error, a goal counts its own
//! machines only, a cached list drops what was destroyed, no pollution watch on a map with no nests, cancelled goals are pruned, an
//! idle engineer looks less often until something changes, a column's search gives the same spot in slices, one replan a tick.
//! an order waiting on refueling trips gets done, one search that can't run doesn't
//! hold the others, a farm takes nothing by script, and cancelling frees what a goal held.
//! `ONLY=<name>` runs one (args, goals, sources, pollution, prune, idle, column, poles, way, edge, moved, half, fed, part, replan, turns, farm, cancel, emptied, stale, built_farm, refuel;
//! built_farm needs TEST_SPACE_AGE=1).
use super::util::{flat, modl};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};

pub async fn run() -> R<()> {
    let options = StartOptions {
        space_age: std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1"),
        ..StartOptions::port(ports::AUDIT)
    };
    with_server("audit", options, body).await
}

/// Lua run before every case: `rec`, `e`, `s`, `f`, `G` (goals) and `put`.
const HEAD: &str = "local G = mod('goals') local rec = storage.engineers[0] local e = rec.entity local s, f = e.surface, e.force \
    local function put(n, x, y) local m = s.create_entity{name = n, position = {x, y}, force = f, raise_built = false} assert(m, n) return m end ";

const ARGUMENTS: &str = r#"local catalog, T = mod('net.catalog'), mod('tools')
    local bad, calls = {}, 0
    local function call(name, args)
      calls = calls + 1
      local ok, err = pcall(T.run, 0, name, args)
      local said = type(err) == "table" and (err.expected or err.pending) and tostring(err.message) or nil
      if not ok and (not said or said:find("%.lua:%d+:")) then
        bad[#bad + 1] = name .. " " .. serpent.line(args) .. ": " .. (said or serpent.line(err))
      end
      pcall(T.run, 0, "stop", {crafting = true})
      pcall(T.run, 0, "queue", {action = "clear"})
      rec.starter, rec.held_order, storage.goals = nil, nil, {}
    end
    local WRONG = {string = {5, {}, true}, number = {"x", {}, true}, integer = {"x", {}, true}, boolean = {"x", 5, {}},
      object = {"x", 5}, array = {"x", 5}}
    local RIGHT = {string = "x", number = 1, integer = 1, boolean = true, object = {}, array = {}}
    local function each(name, schema, run)
      run({})
      for key, field in pairs(schema.properties) do
        for _, value in ipairs(WRONG[field.type]) do run({[key] = value}) end
        for _, value in ipairs(field.enum or {RIGHT[field.type]}) do run({[key] = value}) end
      end
      -- (The required ones right, so what comes after them is reached.)
      local full = {}
      for _, key in ipairs(schema.required or {}) do
        local field = schema.properties[key]
        full[key] = field.enum and field.enum[1] or RIGHT[field.type]
      end
      run(full)
      for key, field in pairs(schema.properties) do
        local args = {}
        for k, v in pairs(full) do args[k] = v end
        args[key] = field.enum and field.enum[#field.enum] or RIGHT[field.type]
        run(args)
      end
    end
    local schemas = {}
    for _, def in ipairs(catalog.list) do schemas[def.name] = def.input_schema end
    for _, def in ipairs(catalog.list) do
      each(def.name, def.input_schema, function(args) call(def.name, args) end)
    end
    for _, action in ipairs(catalog.STEP_ACTIONS) do
      each(action, schemas[action], function(args)
        local step = {action = action}
        for k, v in pairs(args) do step[k] = v end
        call("steps", {steps = {step}})
        call("queue", {tool = "steps", args = {steps = {step}}})
        call("queue", {tool = action, args = args})
      end)
    end
    call("steps", {steps = {5}})
    assert(#bad == 0, #bad .. " of " .. calls .. " calls:\n" .. table.concat(bad, "\n", 1, math.min(#bad, 40)))"#;

/// Runs the case's Lua; it prints "ok" or a failed assertion's text.
async fn case(server: &Server, name: &str, code: &str) -> R<()> {
    let only = std::env::var("ONLY").unwrap_or_default();
    if !only.is_empty() && only != name {
        return Ok(());
    }
    let out = modl(
        server,
        &format!("local ok, err = pcall(function() {HEAD}{code} end) rcon.print(ok and 'ok' or tostring(err))"),
    )
    .await?;
    check!("audit", out.trim() == "ok", "{name}: {out}");
    println!("ok {name}");
    Ok(())
}

async fn body(server: &Server) -> R<()> {
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    let game = server.game("test-app");
    server.lua(&flat(60, false)).await?;
    server
        .lua("game.surfaces[1].peaceful_mode=true game.forces.player.research_all_technologies() rcon.print(\"ok\")")
        .await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;

    // No call of any tool ends in a raw Lua error: nothing given, each argument with a wrong type or alone, each action.
    case(server, "args", ARGUMENTS).await?;

    // A second goal of the same recipe doesn't count the first one's machine.
    case(
        server,
        "goals",
        r#"put("small-electric-pole", 10.5, 0.5) put("small-electric-pole", 16.5, 0.5) put("electric-energy-interface", 8, -1)
        local function column(id, x)
          return {id = id, kind = "automate", item = "iron-gear-wheel", recipe = "iron-gear-wheel", rate = 30, surface = s.name, origin = "PLAYER",
            status = "ACTIVE", made = 0, units = {}, samples = {}, block = {cells = {{x = x, y = 3.5}}, machines = {"assembling-machine-1"},
            recipes = {"iron-gear-wheel"}, placed = true}, tasks = {{id = id .. "/build", kind = "BUILD", target = "iron-gear-wheel", count = 1,
            status = "AVAILABLE"}, {id = id .. "/verify", kind = "VERIFY", target = "iron-gear-wheel", status = "AVAILABLE"}}}
        end
        local a, b = column("g1", 10.5), column("g2", 16.5)
        storage.goals = {[0] = {next = 3, list = {a, b}}}
        local function machine(x) local m = put("assembling-machine-1", x, 3.5) m.set_recipe("iron-gear-wheel") rec.built = rec.built or {} rec.built[m.unit_number] = m return m end
        machine(10.5)
        G.evaluate(rec, a) G.evaluate(rec, b)
        assert(a.tasks[1].status == "COMPLETE", "the first goal's own machine counts")
        assert(b.tasks[1].status ~= "COMPLETE" and b.tasks[1].built == 0, "the second goal counted the first one's machine")
        assert(b.tasks[2].status == "BLOCKED", "the second goal isn't built yet")
        b.block, b.evaluated = nil, nil G.evaluate(rec, b)
        assert(b.tasks[1].status ~= "COMPLETE", "a goal with no block counts nothing")
        b.block, b.evaluated = column("g2", 16.5).block, nil
        machine(16.5) G.evaluate(rec, b)
        assert(b.tasks[1].status == "COMPLETE", "its own machine counts")
        storage.goals = {}"#,
    )
    .await?;

    // A chest destroyed while a list holding it is cached.
    case(
        server,
        "sources",
        r#"local S, supply = mod('supply_given'), mod('supply')
        rec.built = rec.built or {}
        local c = put("iron-chest", 3.5, -3.5) c.insert{name = "iron-plate", count = 10} rec.built[c.unit_number] = c
        settings.global["ai-engineer-use-force-production"] = {value = true}
        assert(supply.find(rec, "iron-plate", "normal", 1), "the chest is found")
        rec.given_view = {tick = game.tick, surface = s.index, list = {c}}
        c.destroy()
        local ok, why = pcall(supply.find, rec, "iron-plate", "normal", 1)
        assert(ok, why)
        assert(#S.list(rec) == 0, "the given list still holds the destroyed chest")
        settings.global["ai-engineer-use-force-production"] = {value = false}"#,
    )
    .await?;

    // Enemy bases off in map generation and no nest standing: the watch is off. A nest, or bases on, and it isn't.
    case(
        server,
        "pollution",
        r#"local P = mod('pollution')
        s.peaceful_mode = false
        for _, x in pairs(s.find_entities_filtered{force = "enemy"}) do x.destroy() end
        local function off(size)
          local gen = s.map_gen_settings gen.autoplace_controls["enemy-base"] = {frequency = 1, size = size, richness = 1} s.map_gen_settings = gen
          rec.pollution = nil
          return P.status(rec, {x = 0, y = 0}).off == true
        end
        assert(off(0), "no nests on this map: off")
        assert(not off(1), "enemy bases on: watched")
        local nest = s.create_entity{name = "biter-spawner", position = {48, 48}, force = "enemy"} assert(nest)
        assert(not off(0), "a nest stands: watched")
        nest.destroy() for _, x in pairs(s.find_entities_filtered{force = "enemy"}) do x.destroy() end
        rec.pollution = nil s.peaceful_mode = true"#,
    )
    .await?;

    case(
        server,
        "prune",
        r#"local old = game.tick - 100000
        local function g(id, extra)
          local t = {id = id, status = "CANCELLED", surface = s.name, item = "x", tasks = {}, cancelled_at = old}
          for k, v in pairs(extra or {}) do t[k] = v end
          return t
        end
        local book = {next = 20, list = {g("g1"), g("g2", {owner_cancelled = true}), g("g3", {block = {cells = {}, machines = {}, recipes = {}}}),
          g("g4", {replaced = true}), g("g5", {tag = "scale1"}), g("g6", {status = "ACTIVE", farm_fed = {x = "g7"}}), g("g7"),
          g("g8", {cancelled_at = game.tick}), g("g9", {cancelled_at = false}), g("g10", {farm = {}})}}
        storage.goals = {[0] = book}
        G.prune(rec, book)
        local ids = {} for _, x in ipairs(book.list) do ids[#ids + 1] = x.id end
        assert(table.concat(ids, ",") == "g2,g3,g4,g5,g6,g7,g8,g9,g10", table.concat(ids, ","))
        assert(book.list[8].cancelled_at == game.tick, "a fresh cancel is dated")
        storage.goals = {}"#,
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
        A.back_off(rec, "planning the iron-plate belt line") assert(st.idle == nil, "a search never waits")
        local function woken(what, change)
          local was = A.idle_stamp(rec) change() assert(A.idle_stamp(rec) ~= was, what .. " doesn't wake it")
        end
        woken("a building", function() s.create_entity{name = "wooden-chest", position = {5.5, -8.5}, force = f, raise_built = true} end)
        woken("research", function() f.technologies["automation"].researched = false f.technologies["automation"].researched = true end)
        woken("a goal", function() G.touch({id = "g1", surface = s.name, status = "CANCELLED"}, 0) end)
        storage.keep_busy = {[0] = true} storage.ai_turn = {}
        st.idle = {kind = "x", wait = 300, till = game.tick + 300, stamp = A.idle_stamp(rec)} st.status, st.pause_until = "sentinel", nil
        A.tick()
        assert(st.status == "sentinel", "it decided while waiting")
        util.stir() A.tick()
        assert(st.status ~= "sentinel", "a change didn't make it decide")
        storage.keep_busy = {} st.idle = nil"#,
    )
    .await?;

    // In slices the search finds the spot the whole one finds.
    case(
        server,
        "column",
        r#"local cells = mod('cells')
        local st, h = mod('autopilot_core').state(rec), mod('autopilot_helpers').H
        put("small-electric-pole", -20.5, 20.5) put("electric-energy-interface", -22, 20)
        for x = -20, -12 do for y = 8, 30 do if y ~= 20 then s.create_entity{name = "stone-wall", position = {x + 0.5, y + 0.5}, force = f} end end end
        local goal = {id = "g50", item = "iron-gear-wheel", site = {x = -16, y = 20}}
        local function find() return cells.find_column(rec, st, {"iron-gear-wheel"}, "iron-gear-wheel", {"assembling-machine-1"}, h, nil, goal) end
        local was = cells.COLUMN_WORK
        cells.COLUMN_WORK = 1e9 local whole = find() assert(whole, "a spot")
        cells.COLUMN_WORK = 30
        local part, why, searching, calls = nil, nil, nil, 0
        repeat part, why, searching = find() calls = calls + 1 until part or not searching or calls > 5000
        cells.COLUMN_WORK = was
        assert(part, why) assert(calls > 1, "one call") assert(goal.column_search == nil, "cursor left")
        assert(part.o.x == whole.o.x and part.o.y == whole.o.y and #part.line == #whole.line, serpent.line({part.o, whole.o}))"#,
    )
    .await?;

    // A dense base: the nearest poles all stand in one built-up block, and the open ground is beside the outer ones. The
    // The one choice of an electric pole: fewest to power a rectangle, fewest (their cost counted) for a long way, one
    // that's ready before one to wait for; with only the small one, the small one.
    case(
        server,
        "poles",
        r#"local P = mod('poles')
        local function p(name, supply, wire, cost, w, ready) return {name = name, supply = supply, wire = wire, cost = cost, w = w or 1,
          h = w or 1, ready = ready or 100, makeable = true} end
        local small, medium, big, sub = p("small", 2.5, 7.5, 2), p("medium", 3.5, 9, 14), p("big", 2, 32, 35, 2), p("sub", 9, 18, 80, 2)
        local function names(r) return (r.cover and r.cover.name or "-") .. " " .. (r.line and r.line.name or "-") end
        local function is(want, r, why) assert(r and names(r) == want, want .. " wanted, got " .. (r and names(r) or tostring(why))) end
        local far = {w = 24, h = 7, distance = 200, from = 7.5, max_w = 1, max_h = 1}
        is("small small", P.choose({small}, "outpost", far))
        is("medium big", P.choose({small, medium, big, sub}, "outpost", far))
        is("- small", P.choose({small, medium, big}, "line", {distance = 12, from = 7.5, to = 7.5}))
        is("small -", P.choose({p("wooden", 0, 24, 3), small}, "cover", {w = 20, h = 10}))
        is("small -", P.choose({small, p("medium", 3.5, 9, 14, 1, 0)}, "cover", {w = 20, h = 10}))
        is("medium -", P.choose({p("small", 2.5, 7.5, 2, 1, 0), p("medium", 3.5, 9, 14, 1, 0)}, "cover", {w = 20, h = 10}))
        assert(not P.choose({p("wooden", 0, 24, 3)}, "cover", {w = 4, h = 4}), "a pole that powers nothing covers nothing")
        assert(P.field({small}, "small", 20, 9) == nil and P.field({small, medium, big, sub}, "small", 20, 9) == medium, "medium at the drills")
        assert(P.field({small, p("medium", 3.5, 9, 14, 1, 2)}, "small", 20, 9) == nil, "too few at hand: the small ones")
        local kinds, was = {"medium-electric-pole", "big-electric-pole", "substation"}, {}
        for _, n in ipairs(kinds) do
          was[n] = f.recipes[n].enabled
          f.recipes[n].enabled = false
          e.remove_item{name = n, count = 10000}
        end
        local function usable()
          local list, out = P.usable(e), {}
          for _, x in ipairs(list) do out[#out + 1] = x.name end
          return table.concat(out, " "), list
        end
        local only, one = usable()
        f.recipes["big-electric-pole"].enabled = true
        local more, two = usable()
        for _, n in ipairs(kinds) do f.recipes[n].enabled = was[n] end
        assert(only == "small-electric-pole", "only the small one is unlocked: " .. only)
        assert(more == "big-electric-pole small-electric-pole", "and then the big one: " .. more)
        assert(two[1].wire > two[2].wire and two[1].cost > two[2].cost and two[1].w == 2 and one[1].supply > 0, serpent.line(two))"#,
    )
    .await?;
    // The way to something: with only the small pole, today's line to the tile; with enough big ones held, far fewer, and
    // wired from end to end; with too few of them, the small ones again, not a wait.
    case(
        server,
        "way",
        r#"local P = mod('poles')
        local small, big = "small-electric-pole", "big-electric-pole"
        local was = f.recipes[big].enabled
        f.recipes[big].enabled = false
        e.remove_item{name = big, count = 10000}
        local from, to = {x = -29.5, y = 26.5}, {x = 30.5, y = 26.5}
        for _, x in pairs(s.find_entities_filtered{area = {{-33, 22}, {34, 31}}}) do if x ~= e then x.destroy() end end
        local function way() return P.way(e, P.usable(e), small, from, nil, to, {}) end
        local plain, item = way()
        assert(item == small and serpent.line(plain) == serpent.line(P.line(e, from, to, P.wire_of(small) - 0.5, {}, small)),
          "with only the small one, today's line: " .. item)
        e.insert{name = big, count = 20}
        local long, better = way()
        assert(better == big and #long < #plain, better .. " x" .. #long .. " for " .. #plain)
        local made = {put(small, from.x, from.y)}
        for _, p in ipairs(long) do made[#made + 1] = put(big, p.x, p.y) end
        made[#made + 1] = put(small, to.x, to.y)
        local joined = made[1].electric_network_id == made[#made].electric_network_id
        for _, m in ipairs(made) do m.destroy() end
        e.remove_item{name = big, count = 10000}
        e.insert{name = big, count = 1}
        local few, short = way()
        e.remove_item{name = big, count = 10000}
        -- (Held by no one, but in a chest a build takes from: to hand. What one line takes isn't there for the next.)
        local chest = put("wooden-chest", e.position.x + 2, e.position.y)
        chest.insert{name = big, count = #long}
        mod('memory').designate(rec, chest, "build")
        local list = P.usable(e, rec)
        local _, first = P.way(e, list, small, from, nil, to, {})
        local _, second = P.way(e, list, small, from, nil, to, {})
        chest.destroy()
        f.recipes[big].enabled = was
        assert(first == big and second == small, "from the chest, once: " .. first .. " then " .. second)
        assert(joined, "the line isn't wired end to end: " .. serpent.line(long))
        assert(short == small and #few == #plain, "one big pole isn't enough: " .. short)"#,
    )
    .await?;
    // column is found there; with no room at all the answer says what the owner can do.
    case(
        server,
        "edge",
        r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
        e.teleport({0, 0})
        local made = {}
        for x = -50, 50, 5 do for y = -50, 50, 5 do made[#made + 1] = put("small-electric-pole", x + 0.5, y + 0.5) end end
        made[#made + 1] = put("small-electric-pole", 55.5, 0.5)
        made[#made + 1] = put("electric-energy-interface", 2, 2)
        local st = mod('autopilot_core').state(rec)
        st.home = nil
        local goal = {id = "g60", item = "iron-gear-wheel"}
        local part, why, searching
        for _ = 1, 5000 do
          part, why, searching = cells.find_column(rec, st, {"iron-gear-wheel"}, "iron-gear-wheel", {"assembling-machine-1"}, h, nil, goal)
          if part or not searching then break end
        end
        for _, m in ipairs(made) do m.destroy() end
        assert(part, why)
        assert(math.max(math.abs(part.o.x), math.abs(part.o.y)) > 45, "not at the edge: " .. serpent.line(part.o))"#,
    )
    .await?;
    // A belt laid across a column's site before its machines stand: it moves (near the named site), it isn't placed
    // into the belt again and again.
    case(
        server,
        "moved",
        r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
        put("small-electric-pole", 6.5, 0.5) put("electric-energy-interface", 5, -2)
        for _, n in ipairs({"assembling-machine-1", "assembling-machine-2", "assembling-machine-3", "inserter", "long-handed-inserter",
            "small-electric-pole", "wooden-chest", "iron-chest", "steel-chest", "transport-belt"}) do e.insert{name = n, count = 40} end
        storage.goals = {}
        local goal = G.add(rec, "iron-gear-wheel", 30, "PLAYER")
        goal.site = {x = 10, y = 14}
        local function job()
          for _ = 1, 400 do
            local a, why = cells.decide(rec, {}, goal, h)
            if a then return a end
            assert(goal.status == "ACTIVE", goal.status .. " " .. tostring(goal.reason or why))
          end
          error("no job: " .. goal.status)
        end
        local first = job()
        assert(first.kind == "steps" and goal.block, serpent.line(first))
        local at = G.machine_pos(goal.block, 1)
        for dx = -6, 6 do put("transport-belt", at.x + dx, at.y) end
        local function on_belt(x, y) return math.abs(y - at.y) < 1.5 and math.abs(x - at.x) < 7.5 end
        for _ = 1, 3 do
          local a = job()
          assert(a.kind == "steps", serpent.line(a))
          local places = 0
          for _, st in ipairs(a.args.steps) do
            if st.action == "place" then
              places = places + 1
              if st.item:find("assembling") then
                assert(not on_belt(st.x, st.y), "a machine is put on the belt again at " .. st.x .. "," .. st.y)
                assert(math.abs(st.x - 10) < 25 and math.abs(st.y - 14) < 25, "far from the named site: " .. st.x .. "," .. st.y)
              end
            elseif st.action == "pick_up" then
              for _, p in pairs(s.find_entities_filtered{type = "electric-pole", position = {st.x, st.y}, radius = 0.4}) do p.destroy() end
            end
          end
          if places > 0 then storage.goals = {} return end
        end
        error("never built elsewhere")"#,
    )
    .await?;
    // `add` says how the goal will be fed before anything is built: by hand, not from a belt.
    case(
        server,
        "fed",
        r#"storage.goals = {}
        local r = mod('tools').run(0, "goal", {item = "iron-gear-wheel"})
        assert(r.fed and r.fed:find("^by hand") and r.fed:find("can't take from a belt"), serpent.line(r))
        storage.goals = {}"#,
    )
    .await?;
    // The same with the column half built (the owner's: a line laid while parts were fetched): what the engineer put up of it
    // comes down and the whole column moves. A finished one is left where it is until resume names a site.
    case(
        server,
        "half",
        r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
        put("small-electric-pole", 6.5, 0.5) put("electric-energy-interface", 5, -2)
        for _, n in ipairs({"assembling-machine-1", "assembling-machine-2", "assembling-machine-3", "inserter", "long-handed-inserter",
            "small-electric-pole", "wooden-chest", "iron-chest", "steel-chest", "transport-belt"}) do e.insert{name = n, count = 60} end
        storage.goals = {}
        local goal = G.add(rec, "logistic-science-pack", 30, "PLAYER")
        local function job()
          for _ = 1, 400 do
            local a, why = cells.decide(rec, {}, goal, h)
            if a then return a end
            assert(goal.status == "ACTIVE", goal.status .. " " .. tostring(goal.reason or why))
          end
          error("no job: " .. goal.status)
        end
        local first = job()
        assert(first.kind == "steps" and goal.block, serpent.line(first))
        local mine, machines, planned, fourth = {}, 0, nil, G.machine_pos(goal.block, 4)
        for _, st in ipairs(first.args.steps) do
          if st.action == "place" then
            local proto = prototypes.item[st.item].place_result
            if proto.type == "assembling-machine" and machines == 3 then break end
            local m = s.create_entity{name = proto.name, position = {st.x, st.y}, direction = st.direction, force = f}
            rec.built = rec.built or {} rec.built[m.unit_number] = m
            if proto.type ~= "electric-pole" then mine[#mine + 1] = m end
            if proto.type == "assembling-machine" then machines, planned = machines + 1, planned or proto.name end
          end
        end
        assert(machines == 3, "three machines stand: " .. machines)
        -- (An output chest with something in it and its inserter, put up too: the inserter goes first, the chest is emptied.)
        local out
        for _, o in ipairs(goal.block.outputs) do if o.chest then out = o end end
        assert(out, "the column has an output chest")
        local chest, arm = put("wooden-chest", out.chest.x, out.chest.y), put("inserter", out.inserter.x, out.inserter.y)
        chest.insert{name = "iron-plate", count = 7}
        for _, m in ipairs({chest, arm}) do rec.built[m.unit_number] = m mine[#mine + 1] = m end
        local belts = {}
        for dx = -6, 6 do belts[#belts + 1] = put("transport-belt", fourth.x + dx, fourth.y) end
        local moved = false
        for _ = 1, 12 do
          local a = job()
          assert(a.kind == "steps", serpent.line(a))
          local last, other
          for _, st in ipairs(a.args.steps) do
            if st.action == "take" then
              assert(chest and math.abs(st.x - chest.position.x) < 0.1, "takes from a chest it didn't place")
              chest.get_inventory(defines.inventory.chest).clear()
            elseif st.action == "pick_up" then
              if chest and chest.valid and math.abs(st.x - chest.position.x) < 0.1 and math.abs(st.y - chest.position.y) < 0.1 then
                assert(last == "take", "the chest is emptied first")
              end
              local hit
              for _, x in pairs(s.find_entities_filtered{position = {st.x, st.y}}) do
                if x.unit_number and rec.built[x.unit_number] and x.type ~= "electric-pole" then hit = x end
              end
              assert(hit, "takes up what it didn't place at " .. st.x .. "," .. st.y)
              assert(hit.type ~= "inserter" or not other, "the inserters come out first")
              other = other or hit.type ~= "inserter"
              hit.destroy()
            elseif st.action == "place" and st.item:find("assembling") then
              assert(math.abs(st.y - fourth.y) >= 1.5 or math.abs(st.x - fourth.x) >= 7.5, "a machine on the belt at " .. st.x .. "," .. st.y)
              moved = true
            end
            last = st.action
          end
          if moved then break end
        end
        assert(moved, "never built elsewhere")
        for _, m in ipairs(mine) do if m.valid then error("left behind: " .. m.name) end end
        for _, b in ipairs(belts) do assert(b.valid, "the owner's belt was touched") end
        -- (Finished: a belt on a missing part blocks it where it stands.)
        goal.status, goal.parts_checked = "COMPLETE", nil
        local at = G.machine_pos(goal.block, 1)
        local lone = put(planned, G.machine_pos(goal.block, 2).x, G.machine_pos(goal.block, 2).y)
        rec.built[lone.unit_number] = lone
        put("transport-belt", at.x, at.y)
        cells.decide(rec, {}, goal, h)
        assert(goal.status == "BLOCKED" and goal.reason:find("^NO_PLACEMENT: transport%-belt at") and lone.valid,
          goal.status .. " " .. tostring(goal.reason))
        mod('tools').run(0, "goal", {action = "resume", id = goal.id, x = 30, y = 30})
        local a = job()
        assert(a.args.steps[1].action == "pick_up", "resume with x, y moves what stands: " .. serpent.line(a.args.steps[1]))
        storage.goals = {}"#,
    )
    .await?;
    // Naming a recipe a running goal doesn't use replans it while no machine stands; after that it says to cancel.
    case(
        server,
        "part",
        r#"storage.goals = {}
        local function other(goal)
          goal.recipe, goal.add_recipe = "old", nil
          for _, t in ipairs(goal.tasks) do if t.kind == "BUILD" then t.target = "old" end end
        end
        local a = G.add(rec, "iron-gear-wheel", 30, "PLAYER") other(a)
        local b = G.add(rec, "iron-gear-wheel", 30, "PLAYER", "iron-gear-wheel")
        assert(b ~= a and a.status == "CANCELLED" and b.status == "ACTIVE", a.status .. " " .. b.status)
        other(b)
        for _, t in ipairs(b.tasks) do if t.kind == "BUILD" then t.built = 1 end end
        local ok, err = pcall(G.add, rec, "iron-gear-wheel", 40, "PLAYER", "iron-gear-wheel")
        assert(not ok and err.message:find("cancel it") and b.status == "ACTIVE", serpent.line(err))
        ok, err = pcall(G.add, rec, "transport-belt", 30, "PLAYER", "copper-cable")
        assert(not ok and err.message:find("makes nothing"), serpent.line(err))
        storage.goals = {}"#,
    )
    .await?;
    // Two engineers with blocked goals after research: one replan a tick, in turn.
    case(
        server,
        "replan",
        r#"local other = {} for k, v in pairs(rec) do other[k] = v end other.id, other.auto = 7, nil storage.engineers[7] = other
        local function g(id)
          return {id = id, kind = "automate", item = "iron-gear-wheel", rate = 1, origin = "PLAYER", status = "BLOCKED", reason = "NO_FUEL: x",
            surface = s.name, force = f.name, trace = {}, tasks = {}}
        end
        storage.goals = {[0] = {next = 9, list = {g("g1"), g("g2")}, replan_at = 0}, [7] = {next = 9, list = {g("g1")}, replan_at = 0}}
        storage.outpost_turn, storage.tick_budget = nil, nil
        local n, add = 0, G.add
        G.add = function(...) n = n + 1 return add(...) end
        local ok, err = pcall(function()
          G.replan_tick(rec) G.replan_tick(storage.engineers[7])
          assert(n == 1, n .. " replans in one tick")
        end)
        G.add = add assert(ok, err)
        storage.test_replans = n"#,
    )
    .await?;
    case(
        server,
        "replan",
        r#"local n, add = 0, G.add
        G.add = function(...) n = n + 1 return add(...) end
        storage.tick_budget = nil
        G.replan_tick(storage.engineers[7])
        G.add = add
        assert(n == 1, "the one waiting is served next: " .. n)
        storage.engineers[7], storage.goals, storage.test_replans = nil, {}, nil"#,
    )
    .await?;
    // A search that can't be served doesn't block the queue, and a big one isn't starved by small ones.
    case(
        server,
        "turns",
        r#"local util = mod('util')
        storage.outpost_turn, storage.tick_budget = nil, nil
        assert(not util.turn("big", 1000, false))
        assert(util.turn("small", 1000, true), "one that isn't ready held the queue")
        storage.outpost_turn = nil
        local served = {}
        for t = 2000, 2199 do
          -- (Four small ones ask first every tick, the one that needs the whole budget last.)
          for _, id in ipairs({"b", "c", "d", "e", "a"}) do
            local need = id == "a" and util.SEARCH_UNITS or 4
            if util.turn(id, t, util.budget_left(t) >= need) then util.take(need, t) served[id] = (served[id] or 0) + 1 end
          end
          assert(util.budget_left(t) >= 0)
        end
        for _, id in ipairs({"a", "b", "c", "d", "e"}) do assert((served[id] or 0) >= 20, id .. " served " .. tostring(served[id])) end
        storage.outpost_turn = nil
        for t = 3000, 3009 do assert(util.turn("alone", t, true), "one alone is served every tick") end
        -- (Ready but passed by when the tick was taken, then never asking again: the others wait for it a few decisions, no more.)
        storage.outpost_turn = nil
        assert(util.turn("first", 4000, true) and not util.turn("gone", 4000, true))
        assert(not util.turn("late", 4001, true), "one ready ahead is served first")
        assert(util.turn("late", 4061 + 60 * table_size(storage.engineers), true), "one that stopped asking held the queue")
        storage.outpost_turn, storage.tick_budget = nil, nil"#,
    )
    .await?;

    // Nothing is taken from a chest just because it stands at a farm's chest spot: not by script, not the owner's.
    case(
        server,
        "farm",
        r#"local chest = put("wooden-chest", 20.5, -20.5) chest.insert{name = "stone", count = 800}
        local F = {tower = "agricultural-tower", entity = "agricultural-tower", chest = "wooden-chest", inserter = "burner-inserter", seed = "iron-gear-wheel",
          plant = "tree-01", site = {tower = {x = 20.5, y = -23.5}, chest = {x = 20.5, y = -20.5}, inserter = {x = 20.5, y = -21.5}}}
        local goal = {id = "g60", item = "iron-plate", status = "ACTIVE", surface = s.name, origin = "PLAYER", farm = F, tasks = {{id = "g60/v", kind = "VERIFY"}}}
        storage.goals = {[0] = {next = 61, list = {goal}}}
        G.evaluate_farm(rec, goal)
        assert(chest.get_item_count("stone") == 800, "the owner's chest lost " .. (800 - chest.get_item_count("stone")))
        rec.built = rec.built or {} rec.built[chest.unit_number] = chest
        goal.evaluated = nil G.evaluate_farm(rec, goal)
        assert(chest.get_item_count("stone") == 800, "items removed by script")
        storage.goals = {}"#,
    )
    .await?;

    // Cancelling drops the search cursors and the bus slot of a goal nothing of which stands.
    case(
        server,
        "cancel",
        r#"local st = mod('autopilot_core').state(rec)
        local goal = {id = "g70", item = "iron-gear-wheel", status = "CANCELLED", surface = s.name, column_search = {}, fluid_search = {}, fluid_cache = {},
          outpost = {search = {}, slist = {}, sj = 1}}
        G.touch(goal, 0)
        assert(goal.column_search == nil and goal.fluid_search == nil and goal.fluid_cache == nil and goal.outpost.search == nil and goal.outpost.slist == nil,
          "a cursor stayed")
        local was = {st.ore_plan, st.bus_slots, st.science_lanes, st.science_head}
        st.ore_plan = {done = true, site = {x = 0, y = 0}, chests = {{x = 16.5, y = 0.5}, {x = 16.5, y = 12.5}}}
        st.bus_slots, st.science_lanes, st.science_head = {["0"] = "g71", ["1"] = "g72"}, {["automation-science-pack"] = "south"}, 30
        local function bus_goal(id, slot) return {id = id, status = "CANCELLED", surface = s.name, block = {bus = {slot = slot}, recipes = {"iron-gear-wheel"},
          area = {left_top = {x = 40, y = 40}, right_bottom = {x = 41, y = 41}}, science = {pack = "automation-science-pack", lane = "south"},
          outputs = {{cell = 1}}}} end
        local a = bus_goal("g71", 0)
        G.touch(a, 0)
        assert(st.bus_slots["0"] == nil and st.bus_slots["1"] == "g72", "the slot stayed taken")
        assert(next(st.science_lanes) == nil and st.science_head == nil, "the lane stayed taken")
        local b = bus_goal("g72", 1) b.block.placed, b.block.science = true, nil
        G.touch(b, 0)
        assert(st.bus_slots["1"] == "g72", "a built one gave its slot back")
        st.ore_plan, st.bus_slots, st.science_lanes, st.science_head = was[1], was[2], was[3], was[4]"#,
    )
    .await?;
    emptied(server).await?;
    stale(server).await?;
    built_farm(server).await?;
    refuel(server, &game).await?;
    Ok(())
}

// A farm saved by an earlier build (chest_max, no reach) doesn't count its chest twice, and a fluid line's fresh check that
// nobody follows up is dropped: it neither counts as a sweep under way nor answers the next request.
async fn stale(server: &Server) -> R<()> {
    case(
        server,
        "stale",
        r#"local c = put('wooden-chest', 40, 40) c.insert{name = 'wood', count = 8}
        local F = {chest = 'wooden-chest', inserter = 'burner-inserter', tower = 'wooden-chest', seed = 'wood', plant = 'tree-plant', force = f.name,
          chest_base = 3, chest_max = 5, harvested = 5, site = {chest = c.position, inserter = {x = 40.5, y = 45.5}, tower = {x = 45.5, y = 45.5}}}
        local g = {id = 'g1', item = 'wood', status = 'PAUSED', surface = s.name, farm = F, trace = {}, tasks = {{kind = 'BUILD'}, {kind = 'VERIFY'}}}
        G.evaluate_farm(rec, g) assert(F.chest_max == 5, 'counted twice: ' .. F.chest_max)
        local L = mod('fluid_line') local old = game.tick - 10000
        local b = {fluid = {fresh_at = old, fresh_asked = old, swept = old, sweep = {i = 1, n = 1}, verdict = {code = 'OLD', tick = old + 10}}}
        assert(not L.sweeping(b), 'an abandoned check counts as under way')
        b.fluid.fresh_asked = game.tick assert(L.sweeping(b), 'a followed one does not')
        b.fluid.fresh_asked = old storage.tick_budget = {tick = game.tick, used = 24}
        local code, _, _, pending = L.diagnose(rec, {block = b}, 'fresh')
        assert(pending and not code, 'an old verdict answered a new request: ' .. tostring(code))
        storage.tick_budget = nil"#,
    )
    .await
}

/// An outpost whose chest an inserter empties as it fills is still measured: by what its working drill mines.
async fn emptied(server: &Server) -> R<()> {
    let only = std::env::var("ONLY").unwrap_or_default();
    if !only.is_empty() && only != "emptied" {
        return Ok(());
    }
    modl(
        server,
        &[HEAD, r#"for x = 29, 31 do for y = 29, 31 do s.create_entity{name = 'iron-ore', position = {x + 0.5, -y + 0.5}, amount = 5000} end end
          local d = put('burner-mining-drill', 30, -29) d.get_fuel_inventory().insert{name = 'coal', count = 50}
          local at = {x = math.floor(d.drop_position.x) + 0.5, y = math.floor(d.drop_position.y) + 0.5} local c = put('wooden-chest', at.x, at.y)
          local i = s.create_entity{name = 'burner-inserter', position = {at.x, at.y - 1}, direction = defines.direction.south, force = f}
          i.get_fuel_inventory().insert{name = 'coal', count = 50} put('wooden-chest', at.x, at.y - 2)
          local O = {places = {{'burner-mining-drill', {position = d.position}}, {'wooden-chest', {position = c.position}}}, units = {d.unit_number, c.unit_number},
            chest_idx = 2, chest = c.position, drills = {d.position}, drill = {entity = d.name, item = d.name}, kit = {chest = 'wooden-chest', inserter = 'burner-inserter'},
            mode = 'burner', fuel = 'coal', product = 'iron-ore', resource = 'iron-ore', expect_s = 0.25, n = 1, placed = true, tiles_used = 4}
          storage.goals = {[0] = {next = 81, list = {{id = 'g80', item = 'iron-ore', status = 'ACTIVE', surface = s.name, origin = 'PLAYER', outpost = O, trace = {},
            tasks = {{id = 'g80/build', kind = 'BUILD', target = 'iron-ore'}, {id = 'g80/verify', kind = 'VERIFY', target = 'iron-ore'}}}}}}
          game.speed = 20 rcon.print(1)"#]
        .concat(),
    )
    .await?;
    let measured = server
        .until_every("the emptied outpost measured", 60.0, std::time::Duration::from_millis(100), async || {
            let out = modl(
                server,
                &format!("{HEAD}local g = storage.goals[0].list[1] G.evaluate_outpost(rec, g) rcon.print(g.status == 'COMPLETE' and g.outpost.measured or -1)"),
            )
            .await?;
            Ok(out.trim().parse::<f64>().ok().filter(|n| *n >= 0.0))
        })
        .await?;
    modl(
        server,
        &format!("{HEAD}game.speed = 1 storage.goals = {{}} rcon.print(1)"),
    )
    .await?;
    check!(
        "audit",
        measured > 0.2 && measured < 0.3,
        "emptied: measured {measured} of 0.25/s"
    );
    println!("ok emptied ({measured:.3}/s)");
    Ok(())
}

/// A built farm whose harvest chest is full of a byproduct, so its tower can't harvest: the engineer carries the surplus to a
/// storage chest it places, nothing is lost, and the tower harvests again. Needs Space Age (the agricultural tower).
async fn built_farm(server: &Server) -> R<()> {
    let only = std::env::var("ONLY").unwrap_or_default();
    if !only.is_empty() && only != "built_farm" {
        return Ok(());
    }
    let setup = modl(
        server,
        &[HEAD, r#"if not script.active_mods['space-age'] then rcon.print('skip') return end
          local function tiles() local t = {} for x = -34, -8 do for y = -34, -8 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) end tiles()
          put('electric-energy-interface', -22, -15) put('small-electric-pole', -20.5, -17.5)
          local tower = put('agricultural-tower', -20.5, -20.5)
          local arm = put('burner-inserter', -18.5, -20.5) arm.direction = defines.direction.west arm.get_fuel_inventory().insert{name = 'coal', count = 20}
          local chest = put('wooden-chest', -17.5, -20.5) chest.insert{name = 'stone', count = 800}
          tower.get_inventory(defines.inventory.agricultural_tower_output).insert{name = 'stone', count = 150}
          e.clear_items_inside() e.insert{name = 'iron-chest', count = 1} e.insert{name = 'tree-seed', count = 20} e.insert{name = 'coal', count = 20}
          rec.built = {[chest.unit_number] = chest}
          local F = {tower = 'agricultural-tower', entity = 'agricultural-tower', chest = 'wooden-chest', inserter = 'burner-inserter', inserter_fuel = 'coal',
            seed = 'tree-seed', self_seeding = true, plant = 'tree-plant', product = 'wood', electric = true, unit = tower.unit_number, force = f.name, harvested = 0,
            area = {left_top = {x = -31, y = -31}, right_bottom = {x = -10, y = -10}},
            site = {tower = tower.position, chest = chest.position, inserter = arm.position, dir = 3, cells = 8, total = 8}}
          storage.goals = {[0] = {next = 91, list = {{id = 'g90', item = 'wood', status = 'ACTIVE', surface = s.name, force = f.name, origin = 'PLAYER', farm = F,
            trace = {}, tasks = {{id = 'g90/build', kind = 'BUILD', target = 'wood'}, {id = 'g90/verify', kind = 'VERIFY', target = 'wood'}}}}}}
          local total = 800 + tower.get_inventory(defines.inventory.agricultural_tower_output).get_item_count('stone')
          storage.t_farm = {tower = tower, chest = chest, arm = arm, stone = total}
          game.speed = 10 rcon.print('ok')"#]
        .concat(),
    )
    .await?;
    if setup.trim() == "skip" {
        println!("skip built_farm (needs TEST_SPACE_AGE=1)");
        return Ok(());
    }
    check!("audit", setup.trim() == "ok", "built_farm setup: {setup}");
    let done = server
        .until_every("the farm's chest carried off and harvested again", 90.0, std::time::Duration::from_millis(500), async || {
            let out = modl(
                server,
                &[HEAD, r#"local T = storage.t_farm
                  for _, p in ipairs(s.find_entities_filtered{name = 'tree-plant'}) do if p.tick_grown > game.tick + 60 then p.tick_grown = game.tick + 60 end end
                  local kept = 0 for _, c in ipairs(s.find_entities_filtered{name = 'iron-chest'}) do kept = kept + c.get_item_count('stone') end
                  local hand = T.arm.held_stack
                  local total = kept + T.chest.get_item_count('stone') + e.get_item_count('stone') + T.tower.get_inventory(defines.inventory.agricultural_tower_output).get_item_count('stone')
                    + (hand.valid_for_read and hand.name == 'stone' and hand.count or 0)
                  local g = storage.goals[0].list[1]
                  rcon.print(helpers.table_to_json({kept = kept, total = total, was = T.stone, wood = T.chest.get_item_count('wood'), harvested = g.farm.harvested,
                    why = g.farm.chest_full, job = rec.job and rec.job.describe}))"#]
                .concat(),
            )
            .await?;
            let v: serde_json::Value = serde_json::from_str(out.trim()).map_err(|e| format!("built_farm: {e}: {out}"))?;
            check!("audit", v["total"] == v["was"], "built_farm: stone lost or made: {v}");
            Ok((v["kept"].as_f64().unwrap_or(0.0) > 0.0 && v["wood"].as_f64().unwrap_or(0.0) > 0.0 && v["harvested"].as_f64().unwrap_or(0.0) > 0.0).then_some(v))
        })
        .await?;
    modl(
        server,
        &[
            HEAD,
            "game.speed = 1 storage.goals, storage.t_farm = {}, nil rcon.print(1)",
        ]
        .concat(),
    )
    .await?;
    println!("ok built_farm ({done})");
    Ok(())
}

/// An order whose walk is longer than a refueling trip's wait, with furnaces that run low again every time it goes on: it
/// arrives, set aside a few times at most (it was set aside every 300 ticks for ever).
async fn refuel(server: &Server, game: &crate::game::Game) -> R<()> {
    let only = std::env::var("ONLY").unwrap_or_default();
    if !only.is_empty() && only != "refuel" {
        return Ok(());
    }
    modl(
        server,
        &format!(
            "{HEAD}storage.keep_busy, rec.built = {{}}, {{}} storage.t_low = {{}} \
             for i = 1, 2 do local m = put('stone-furnace', -55, i * 3 + 6) rec.built[m.unit_number] = m storage.t_low[i] = m end \
             put('wooden-chest', 55, 0) e.teleport({{-55, 0}}) e.clear_items_inside() e.insert{{name = 'coal', count = 200}} \
             e.insert{{name = 'iron-ore', count = 5}} storage.t_asides = 0 \
             for x = -52, -49 do for y = -6, -3 do put('iron-ore', x, y).amount = 500 end end storage.sources_seen = nil rcon.print(1)"
        ),
    )
    .await?;
    let sent = game
        .tool(
            "insert",
            serde_json::json!({"x": 55, "y": 0, "item": "iron-plate", "count": 5}),
        )
        .await?;
    check!("audit", sent.ok, "refuel: {}", sent.error);
    // (The furnaces run low again whenever the order itself is the job.)
    let asides = server
        .until_every("the far order done", 150.0, std::time::Duration::from_millis(500), async || {
            let out = modl(
                server,
                &format!(
                    "{HEAD}local j = rec.held_order or rec.job \
                     if j and not j.auto then storage.t_asides = math.max(storage.t_asides, j.set_aside or 0) end \
                     if rec.job and not rec.job.auto and not rec.held_order then for _, m in ipairs(storage.t_low) do \
                     local fi = m.get_fuel_inventory() fi.clear() fi.insert{{name = 'coal', count = 1}} end end \
                     rcon.print(s.find_entities_filtered{{name = 'wooden-chest', position = {{55.5, 0.5}}}}[1].get_item_count('iron-plate') == 5 and storage.t_asides or -1)"
                ),
            )
            .await?;
            let n = out.trim().parse::<i64>().unwrap_or(-1);
            Ok((n >= 0).then_some(n))
        })
        .await?;
    check!(
        "audit",
        asides >= 1 && asides <= 4,
        "refuel: set aside {asides} times"
    );
    println!("ok refuel (set aside {asides} times)");

    // `insert all` waits on nothing: with the same hungry furnaces and fuel in a chest near, no trip fetches anything.
    modl(
        server,
        &format!(
            "{HEAD}e.teleport({{-55, 0}}) e.clear_items_inside() e.insert{{name = 'coal', count = 40}} e.insert{{name = 'wood', count = 40}} \
             storage.t_fuel = put('wooden-chest', -55, -10) storage.t_fuel.insert{{name = 'coal', count = 100}} \
             for _, m in ipairs(storage.t_low) do local fi = m.get_fuel_inventory() fi.clear() fi.insert{{name = 'coal', count = 1}} end \
             storage.t_set_aside = false rcon.print(1)"
        ),
    )
    .await?;
    let sent = game
        .tool("insert", serde_json::json!({"x": 55, "y": 0, "all": true}))
        .await?;
    check!("audit", sent.ok, "refuel all: {}", sent.result);
    let left = server
        .until_every("everything put away", 150.0, std::time::Duration::from_millis(500), async || {
            let out = modl(
                server,
                &format!(
                    "{HEAD}storage.t_set_aside = storage.t_set_aside or rec.held_order ~= nil \
                     if rec.job or rec.held_order then rcon.print('') else rcon.print(e.get_main_inventory().get_item_count() .. ' ' \
                     .. storage.t_fuel.get_item_count('coal') .. ' ' .. tostring(storage.t_set_aside)) end"
                ),
            )
            .await?;
            let out = out.trim().to_string();
            Ok((!out.is_empty()).then_some(out))
        })
        .await?;
    check!(
        "audit",
        left == "0 100 false",
        "refuel all: pack, fuel chest, set aside: {left}"
    );
    println!("ok refuel insert all");
    Ok(())
}
