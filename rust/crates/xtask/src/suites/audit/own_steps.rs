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

pub(super) async fn cases(server: &Server) -> R<()> {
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
    // Whatever step comes round without end in one tick: stopped, left a while, and the others go on.
    server.expect_fault("it came round more than");
    run(
        "round_stopped",
        r#"local place, n, why, _ = mod('autopilot_place').place_all, 0, nil, nil
        local function round(label) for i = 1, 500 do local _, said, steps = place(rec, {}, {}, nil, label) if not steps then return i, said end end end
        n, why = round("circle") assert(n and n > 24 and n < 100, "went on: " .. tostring(n)) assert(why:find("circle", 1, true), tostring(why))
        assert(round("circle") == 1, "rests") assert(select(3, place(rec, {}, {}, nil, "another")), "the others go on")
        a.resting.circle, a.rounds = game.tick, nil assert(select(3, place(rec, {}, {}, nil, "circle")), "asked again after the rest")"#,
    )
    .await?;
    Ok(())
}
