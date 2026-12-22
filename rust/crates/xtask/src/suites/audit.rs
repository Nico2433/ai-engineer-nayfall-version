//! Cases from the audit of auto/ and production/, each a few calls of the mod's own functions on flat grass: a goal counts its own
//! machines only, a cached list drops what was destroyed, no pollution watch on a map with no nests, cancelled goals are pruned, an
//! idle engineer looks less often until something changes, a column's search gives the same spot in slices, one replan a tick.
//! an order waiting on refueling trips gets done.
//! `ONLY=<name>` runs one (goals, sources, pollution, prune, idle, column, replan, refuel).
use super::util::{flat, modl};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};

pub async fn run() -> R<()> {
    with_server("audit", StartOptions::port(ports::AUDIT), body).await
}

/// Lua run before every case: `rec`, `e`, `s`, `f`, `G` (goals) and `put`.
const HEAD: &str = "local G = mod('goals') local rec = storage.engineers[0] local e = rec.entity local s, f = e.surface, e.force \
    local function put(n, x, y) local m = s.create_entity{name = n, position = {x, y}, force = f, raise_built = false} assert(m, n) return m end ";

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
    refuel(server, &game).await?;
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
             e.insert{{name = 'iron-plate', count = 5}} storage.t_asides = 0 rcon.print(1)"
        ),
    )
    .await?;
    let sent = game
        .tool(
            "insert",
            serde_json::json!({"x": 55, "y": 0, "item": "iron-plate", "count": 5}),
        )
        .await?;
    check!("audit", sent.ok, "refuel: {}", sent.result);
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
    Ok(())
}
