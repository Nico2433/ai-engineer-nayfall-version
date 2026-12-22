//! Cases from the audit of auto/ and production/, each a few calls of the mod's own functions on flat grass: a goal counts its own
//! machines only, a cached list drops what was destroyed, no pollution watch on a map with no nests, cancelled goals are pruned.
//! `ONLY=<name>` runs one (goals, sources, pollution, prune).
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

    Ok(())
}
