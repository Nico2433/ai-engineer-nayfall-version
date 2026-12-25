//! The audit's cases of `knowledge/poles.lua`: the one choice of an electric pole, and the way to something.
use super::case;
use crate::R;
use crate::server::Server;

pub(super) async fn cases(server: &Server) -> R<()> {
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
    // Where an electric turret can work: a pole supplies the ground it takes and has power on its network.
    case(
        server,
        "powered",
        r#"local A, turret = mod('arms'), prototypes.entity['laser-turret']
        for _, x in pairs(s.find_entities_filtered{area = {{-33, 22}, {34, 31}}}) do if x ~= e then x.destroy() end end
        local at = {x = 0, y = 26}
        assert(s.create_entity{name = 'small-electric-pole', position = {-2.5, 26.5}, force = f}, "a pole")
        assert(not A.powered(e, at, turret), "a pole with nothing feeding it powers no turret")
        assert(s.create_entity{name = 'electric-energy-interface', position = {-5, 26}, force = f}, "a source")
        assert(A.powered(e, at, turret), "fed, it does")
        assert(not A.powered(e, {x = 3, y = 26}, turret), "out of its supply, not")"#,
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
    // An electric pair's connecting poles stay off the ground the pair's own drill and chest take (keep-busy, 2026-12-24: a pole
    // of the line stood on the drill's tiles, and the step placing the drill failed).
    case(
        server,
        "pair-line",
        r#"local A, util = mod('autopilot_electric'), mod('util')
        for _, x in pairs(s.find_entities_filtered{area = {{-20, -50}, {25, -15}}}) do if x ~= e then x.destroy() end end
        for x = 0, 4 do for y = -37, -33 do s.create_entity{name = 'stone', position = {x + 0.5, y + 0.5}, amount = 1000} end end
        put('small-electric-pole', 3.5, -24.5) put('electric-energy-interface', 5, -23)
        put('stone-wall', 4.5, -24.5) -- (the way's other corner is taken, so it turns at the drill's side)
        local plan = A.epair_spot(rec, {count = {}}, {drill = {position = {x = 2.5, y = -34.5}}, ore = 'stone', kind = 'chest'})
        assert(plan, 'a spot')
        for _, p in ipairs(plan.line) do
          assert(math.abs(p.x - plan.drill.x) > 1.5 or math.abs(p.y - plan.drill.y) > 1.5, 'a pole on the drill: ' .. serpent.line(plan))
          assert(math.abs(p.x - plan.chest.x) > 0.5 or math.abs(p.y - plan.chest.y) > 0.5, 'a pole on the chest: ' .. serpent.line(plan))
        end"#,
    )
    .await?;
    Ok(())
}

/// A column hangs from a pole that is taken up before its machines stand (the ore lines' belts go where it stood): it is wired to
/// the network again, where the goal was blocked for good with its machines off the power.
pub(super) async fn relinked(server: &Server) -> R<()> {
    case(
        server,
        "relinked",
        r#"local cells, h = mod('cells'), mod('autopilot_helpers').H
        for _, n in ipairs({"medium-electric-pole", "big-electric-pole", "substation"}) do f.recipes[n].enabled = false end
        for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e then x.destroy() end end
        put("electric-energy-interface", 5, -12) local source = put("small-electric-pole", 7.5, -10.5)
        put("small-electric-pole", 7.5, -4.5) put("small-electric-pole", 7.5, 1.5)
        for _, n in ipairs({"assembling-machine-1", "assembling-machine-2", "assembling-machine-3", "inserter", "long-handed-inserter",
            "small-electric-pole", "wooden-chest", "iron-chest", "steel-chest", "transport-belt"}) do e.insert{name = n, count = 60} end
        storage.goals = {}
        local goal = G.add(rec, "iron-gear-wheel", 30, "PLAYER")
        goal.site = {x = 10, y = 9}
        local function on()
          for i in ipairs(goal.block.cells) do
            local m = s.find_entities_filtered{type = "assembling-machine", position = G.machine_pos(goal.block, i), radius = 0.6}[1]
            if not (m and m.is_connected_to_electric_network()) then return false end
          end
          return true
        end
        local cut, said
        for _ = 1, 400 do
          local a, why = cells.decide(rec, mod('autopilot').survey(rec), goal, h)
          assert(goal.status == "ACTIVE", goal.status .. " " .. tostring(goal.reason or why))
          said = {a and a.describe, why, goal.block and goal.block.line}
          for _, st in ipairs(a and a.kind == "steps" and a.args.steps or {}) do
            if st.action == "place" then
              s.create_entity{name = prototypes.item[st.item].place_result.name, position = {st.x, st.y}, direction = st.direction, force = f, recipe = st.recipe}
            end
          end
          if goal.block and not cut then
            cut = {[source.unit_number] = true}
            for _, list in ipairs({goal.block.line or {}, goal.block.poles}) do for _, at in ipairs(list) do
              for _, x in pairs(s.find_entities_filtered{type = "electric-pole", position = at, radius = 0.4}) do cut[x.unit_number] = true end
            end end
            for _, x in pairs(s.find_entities_filtered{type = "electric-pole", force = f}) do if not cut[x.unit_number] then x.destroy() end end
            assert(not on(), "the scene: the column hangs from the pole taken up")
          elseif cut and on() then break end
        end
        local wired = cut and on()
        storage.goals = {}
        for _, n in ipairs({"medium-electric-pole", "big-electric-pole", "substation"}) do f.recipes[n].enabled = true end
        assert(wired, "the machines are never wired to the network again: " .. serpent.line(said))"#,
    )
    .await
}
