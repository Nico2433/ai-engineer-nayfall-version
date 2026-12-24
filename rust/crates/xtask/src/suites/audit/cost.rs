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

    // Twenty goals looked at in one tick, with a hundred furnaces about. (5.6 ms here with a core to itself, 6.7 beside other
    // servers; the same work done twice over reads 12.9 and fails.)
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
