//! A nest of a hostile force that isn't named `enemy`: every planner that keeps off nests keeps off that one too. One case a
//! place that asks for the nests.
use super::case;
use crate::R;
use crate::server::Server;

/// A cleared field round home, `ore`, `nest` (of `raiders`), and `run(f)`: the case, the field cleared whether it held or not.
const RAID: &str = r#"local function clear() for _, x in pairs(s.find_entities_filtered{area = {{-130, -130}, {130, 130}}}) do if x ~= e then x.destroy() end end end
    clear() mod('jobs').stop(rec) e.clear_items_inside() e.teleport({0, 0}) s.peaceful_mode = false storage.goals, storage.threats, storage.sources_seen = {}, nil, nil
    local raiders = game.forces.raiders or game.create_force("raiders")
    local function ore(name, x0, y0) for x = x0, x0 + 7 do for y = y0, y0 + 7 do s.create_entity{name = name, position = {x + 0.5, y + 0.5}, amount = 5000} end end end
    local function nest(x, y) assert(s.create_entity{name = "biter-spawner", position = {x, y}, force = raiders}, "no nest") end
    local was, rests = rec.auto, rec.rests
    rec.auto, rec.rests = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}, nil
    local st = rec.auto
    local function run(body) local ok, err = pcall(body) clear() rec.auto, rec.rests = was, rests e.clear_items_inside() assert(ok, err) end
    -- (A spawner asked for at x, y stands half a tile past it.)
    local function near(p, x, y) return math.sqrt((p.x - x - 0.5) ^ 2 + (p.y - y - 0.5) ^ 2) < 40 end
    local PAIR = {kind = "pair", ore = "iron-ore", label = "iron", target = 2}
    local function power() put("electric-energy-interface", -6, -10) put("small-electric-pole", -3.5, -9.5) end
    "#;

pub(super) async fn cases(server: &Server) -> R<()> {
    for (name, code) in [
        // The burner pair's patch.
        (
            "raid_spot",
            r#"ore("iron-ore", 20, -4) ore("iron-ore", -70, -4) nest(40, 0)
            run(function()
              assert(not pcall(mod('enemies').enemy_bases, s, {x = 0, y = 0}, 8), "asked for nests without saying whose engineer asks")
              local p, why = mod('autopilot_layout').find_spot(rec, {first = {}}, PAIR)
              for _ = 1, 100 do if p then break end p, why = mod('autopilot_layout').find_spot(rec, {first = {}}, PAIR) end
              assert(p and not near(p, 40, 0), "a pair by the nest: " .. serpent.line({p, why}))
            end)"#,
        ),
        // The spot beside the goal's first machine.
        (
            "raid_beside",
            r#"ore("iron-ore", 20, -4) nest(40, 0)
            run(function()
              local w, p, why, looking = {first = {["loop:iron-ore"] = {position = {x = 24, y = 0}}}}
              for _ = 1, 100 do p, why, looking = mod('autopilot_layout').find_spot(rec, w, PAIR) if p or not looking then break end end
              assert(not (p and near(p, 40, 0)), "a pair by the nest: " .. serpent.line({p, why}))
            end)"#,
        ),
        // The patch right beside a place work is kept from.
        (
            "raid_rest",
            r#"ore("iron-ore", 60, -4) nest(80, 0)
            run(function()
              mod('calm').rest(rec, {x = 40, y = 0}, {})
              local p, why, looking
              for _ = 1, 100 do p, why, looking = mod('autopilot_layout').find_spot(rec, {first = {}}, PAIR) if p or not looking then break end end
              assert(not p and why and why.code == "no_safe_ore", "a pair by the nest: " .. serpent.line({p, why}))
            end)"#,
        ),
        // "Only a rest keeps it from the ore" isn't said of ore a nest holds.
        (
            "raid_kept",
            r#"ore("iron-ore", 20, -4) nest(40, 0)
            run(function()
              mod('calm').rest(rec, {x = -100, y = 100}, {})
              local p, why = mod('autopilot_layout').find_spot(rec, {first = {}}, PAIR)
              assert(not p and why and why.code == "no_safe_ore" and not why.kept, serpent.line({p, why}))
            end)"#,
        ),
        // The patch for an electric pair.
        (
            "raid_electric",
            r#"ore("iron-ore", 20, -4) nest(40, 0)
            run(function()
              power()
              local w = mod('autopilot').survey(rec) w.first = {}
              local a, why = mod('autopilot_build').build_electric(rec, w, PAIR)
              assert(why and why.code == "no_safe_ore", "an electric pair by the nest: " .. serpent.line({a and a.describe, why}))
            end)"#,
        ),
        // The spot an electric pair moves to.
        (
            "raid_epair",
            r#"ore("iron-ore", 8, -4) ore("iron-ore", 16, -4) ore("iron-ore", 24, -4) nest(62, 0)
            run(function()
              put("electric-energy-interface", 1, -10) put("small-electric-pole", 3.5, -9.5) put("small-electric-pole", 9.5, -7.5) put("small-electric-pole", 15.5, -6.5) put("small-electric-pole", 20.5, -5.5)
              e.insert{name = "small-electric-pole", count = 20}
              local plan, looking
              for _ = 1, 400 do plan, looking = mod('autopilot_electric').epair_spot(rec, {drill = {position = {x = 28, y = 0}}, ore = "iron-ore", kind = "pair"}) if not looking then break end end
              assert(plan and not near(plan.drill, 62, 0), "an electric pair by the nest, or none: " .. serpent.line({plan and plan.drill, looking}))
            end)"#,
        ),
        // The ore lines' fields.
        (
            "raid_lines",
            r#"ore("iron-ore", 20, -4) ore("copper-ore", -60, -4) ore("coal", -60, 30) ore("stone", -60, -40) nest(40, 0)
            run(function()
              power()
              local lines = mod('autopilot_ore_lines')
              local _, said = lines.ore_lines(rec, {first = {}, count = {}, poles = {}, line_furnaces = {}, burner_pairs = {}, dry_pairs = {}})
              local why = st.lines_why or st.lines_work and st.lines_work.why
              assert(why and why.code == "no_safe_ore", "ore lines by the nest: " .. serpent.line({said, why, st.lines_work and st.lines_work.stage}))
            end)"#,
        ),
        // The coal mine.
        (
            "raid_mine",
            r#"ore("coal", 20, -4) nest(40, 0)
            run(function()
              power()
              mod('built').add(rec, put("boiler", -20, 20))
              for _, n in ipairs({"electric-mining-drill", "wooden-chest", "small-electric-pole"}) do e.insert{name = n, count = 20} end
              local a, why
              for _ = 1, 400 do a, why = mod('autopilot_steam').coal_mine(rec, {engine = true, count = {}, poles = {}}) if a or st.mine_plan or st.skipped.coal_mine or not (why and why.code == "electric_spot_search") then break end end
              assert(st.mine_anchor or st.skipped.coal_mine, "nothing was looked for: " .. serpent.line({a and a.describe, why}))
              assert(not (st.mine_anchor and near(st.mine_anchor, 40, 0)), "a coal mine by the nest: " .. serpent.line(st.mine_anchor))
            end)"#,
        ),
        // The coal belt to the boiler.
        (
            "raid_belt",
            r#"ore("coal", 40, -4) nest(60, 0)
            run(function()
              local engine = put("steam-engine", -30.5, 0.5)
              local boiler
              for _, at in ipairs({{-30.5, 3}, {-30.5, -3}, {-30, 3.5}, {-33, 0.5}, {-28, 0.5}}) do
                for d = 0, 12, 4 do
                  if not boiler then
                    local b = s.create_entity{name = "boiler", position = at, direction = d, force = f}
                    if b and mod('power').boiler_by(engine) then boiler = b elseif b then b.destroy() end
                  end
                end
              end
              assert(boiler, "no boiler by the engine")
              local w = {engine = engine, poles = {put("small-electric-pole", -27.5, 3.5)}, count = {}}
              local _, why
              for _ = 1, 100 do _, why = mod('autopilot_coal').coal_belt(rec, w) if st.coal_line or why and why.code == "no_safe_coal" then break end end
              assert(st.coal_line or why and why.code == "no_safe_coal", "no answer: " .. serpent.line(why))
              for _, pl in ipairs(st.coal_line and st.coal_line.places or {}) do
                assert(not near(pl[2].position, 60, 0), "a coal belt by the nest: " .. serpent.line(pl))
              end
            end)"#,
        ),
    ] {
        case(server, name, &[RAID, code].concat()).await?;
    }
    Ok(())
}
