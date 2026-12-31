//! The audit's cases of keep-busy's plans over what a player did on their spots: another tier of a planned building is that building, and
//! what stands where a part should go has the plan made anew.
use super::case;
use crate::R;
use crate::server::Server;
use serde_json::json;

/// The first unit of red science built by keep-busy's own plan beside its lab, on power. `better(name, to)`: a player builds `to` over each
/// `name`, as the build events tell it; `more()`: the step that adds the other units.
const SCIENCE: &str = r#"e.teleport({-38, -38}) storage.goals, storage.parts = {}, nil
    for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e then x.destroy() end end
    rec.built = {} local was, parts, built, S, ap = rec.auto, mod('parts'), mod('core.built'), mod('autopilot_science'), mod('autopilot')
    local works = {works = true, owner = rec.id, id = "works", surface = s.name, status = "ACTIVE", parts = {}, check_at = game.tick + 1e6}
    rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, works = works}
    local a = rec.auto e.clear_items_inside()
    for i, n in pairs({["assembling-machine-1"] = 12, inserter = 40, ["wooden-chest"] = 20, ["small-electric-pole"] = 30, lab = 4}) do e.insert{name = i, count = n} end
    local function own(x) built.add(rec, x) parts.bind(rec.id, works, x) return x end
    put("electric-energy-interface", 9, 9) own(put("small-electric-pole", 6.5, 6.5)) own(put("small-electric-pole", 2.5, 2.5)) own(put("lab", 0.5, 0.5))
    local function up(job)
      for _, st in ipairs(job.args.steps) do
        local x = s.create_entity{name = st.item, position = {st.x, st.y}, direction = (st.direction or 0) * 4, force = f, recipe = st.recipe} assert(x, serpent.line(st))
        own(x)
      end
    end
    -- (Arms put up in this same tick don't know their neighbours yet.)
    local function look()
      for _, x in ipairs(s.find_entities_filtered{type = "inserter", force = f}) do
        for _, way in ipairs({"pickup", "drop"}) do
          x[way .. "_target"] = s.find_entities_filtered{position = x[way .. "_position"], type = {"assembling-machine", "lab", "container"}, force = f}[1]
        end
      end
      return ap.survey(rec)
    end
    local job, why = S.science(rec, look()) assert(job and job.args, "the first unit: " .. tostring(why)) up(job)
    local w = look() assert(w.count.science_gears == 1 and a.science_spot.units == 3, serpent.line({w.count, a.science_spot and a.science_spot.units}))
    local plan = a.science_spot
    local function better(name, to)
      for _, x in ipairs(s.find_entities_filtered{name = name, force = f}) do
        built.replacing(x)
        local new = s.create_entity{name = to, position = x.position, direction = x.direction, force = f, fast_replace = true, spill = false}
        assert(new and not x.valid, name .. " isn't replaced") built.replaced(new) parts.built(new)
      end
    end
    local function recipe(name) return function(x) return x.get_recipe() and x.get_recipe().name == name end end
    local function more()
      local w = look() assert(w.count.science_gears == 1, "the upgraded unit still counts")
      local job, why = S.more_science(rec, w)
      assert(job and job.args, "no more red science: " .. tostring(why) .. ", units " .. tostring(a.science_spot and a.science_spot.units))
      for _, st in ipairs(job.args.steps) do
        assert(not s.find_entities_filtered{position = {st.x, st.y}, force = f, type = prototypes.item[st.item].place_result.type}[1], "built over: " .. serpent.line(st))
      end
      return job
    end
    local function done() rec.auto, rec.built = was, {} e.clear_items_inside() storage.goals, storage.parts = {}, nil
      for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e then x.destroy() end end end
    "#;

/// A shore 30 tiles west of home and what a power plant takes in the pack; `plant(n)`: keep-busy's step, asked up to n times for a job.
const SHORE: &str = r#"e.teleport({-18, -18}) storage.goals, storage.parts = {}, nil
    for _, x in pairs(s.find_entities_filtered{area = {{-60, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
    rec.built = {} local was, parts, built, ap = rec.auto, mod('parts'), mod('core.built'), mod('autopilot')
    local works = {works = true, owner = rec.id, id = "works", surface = s.name, status = "ACTIVE", parts = {}, check_at = game.tick + 1e6}
    rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, works = works}
    local a, water = rec.auto, {} e.clear_items_inside()
    for x = -34, -30 do for y = -6, 6 do water[#water + 1] = {name = "water", position = {x, y}} end end s.set_tiles(water)
    for i, n in pairs({["small-electric-pole"] = 40, ["steam-engine"] = 4, boiler = 2, pipe = 40, ["offshore-pump"] = 3, coal = 50}) do e.insert{name = i, count = n} end
    local last local function plant(n)
      for _ = 1, n or 40 do
        local job, why, stuck = mod('autopilot_steam').steam(rec, {count = {}}) last = why
        if job or stuck then return job end
      end
    end
    local function up(st)
      if st.action ~= "place" then return end
      local x = s.create_entity{name = st.item, position = {st.x, st.y}, direction = (st.direction or 0) * 4, force = f} assert(x, serpent.line(st))
      built.add(rec, x) parts.bind(rec.id, works, x)
    end
    -- Whether all of the job's parts fit where they are to go.
    local function fits(job)
      for _, st in ipairs(job.args.steps) do
        if st.action == "place" then assert(s.can_place_entity{name = st.item, position = {st.x, st.y}, direction = (st.direction or 0) * 4, force = f}, "in the way of " .. serpent.line(st)) end
      end
      return true
    end
    -- A player builds `to` over `x`, as the build events tell it.
    local function swap(x, to)
      built.replacing(x) local at = {name = to, position = x.position, direction = x.direction, force = f, fast_replace = true, spill = false}
      local new = s.create_entity(at) assert(new and not x.valid, "not replaced by " .. to) built.replaced(new) parts.built(new) return new
    end
    -- `job`'s place steps as "item x y".
    local function placed(job)
      local out = {} for _, st in ipairs(job.args.steps) do if st.action == "place" then out[#out + 1] = st.item .. " " .. st.x .. " " .. st.y end end
      return table.concat(out, ", ")
    end
    local function done() for _, t in pairs(water) do t.name = "grass-1" end s.set_tiles(water) rec.auto, rec.built = was, {} e.clear_items_inside() storage.goals, storage.parts = {}, nil
      for _, x in pairs(s.find_entities_filtered{area = {{-60, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end end
    "#;

/// Lua: a player's blueprint over the tiles from (x0, y0) to (x1, y1), by their middles, seen as the next look sees it.
const CLAIM: &str = r#"local function claim(x0, y0, x1, y1)
      for x = x0, x1 do for y = y0, y1 do
        s.create_entity{name = "entity-ghost", inner_name = "stone-wall", position = {x, y}, force = f}
      end end
      storage.ghost_ground = nil -- (a look is kept ten seconds)
    end
    "#;

pub(super) async fn cases(server: &Server) -> R<()> {
    // A plan's boiler is lit with what the fuel round would burn: the coal it is short of, not the silo's rocket fuel.
    case(
        server,
        "first_fuel",
        &[
            SHORE,
            r#"e.remove_item{name = "coal", count = 45} e.insert{name = "rocket-fuel", count = 50}
        local P = mod('autopilot_place') local stage, asked = P.stage, nil
        P.stage = function(_, _, args) asked = args.extra and args.extra[1] and args.extra[1][1] return "done", {out = {code = "probe"}} end
        local ok, err = pcall(plant)
        P.stage = stage done()
        assert(ok, err)
        assert(asked == "coal", "the boiler is to be lit with " .. tostring(asked) .. " " .. serpent.line(last))"#,
        ]
        .concat(),
    )
    .await?;
    let science = |name: &'static str, body: &'static str| {
        let code = [
            SCIENCE,
            "local ok, err = pcall(function()\n",
            body,
            "\nend) done() assert(ok, err)",
        ]
        .concat();
        async move { case(server, name, &code).await }
    };
    let shore = |name: &'static str, body: &str| {
        let code = [
            SHORE,
            "local ok, err = pcall(function()\n",
            body,
            "\nend) done() assert(ok, err)",
        ]
        .concat();
        async move { case(server, name, &code).await }
    };
    // The science assembler upgraded: the plan it stands in is as good as before.
    science(
        "science_kept",
        r#"better("assembling-machine-1", "assembling-machine-2") better("inserter", "fast-inserter") more()
        assert(a.science_spot == plan, "planned again for an upgraded assembler")"#,
    )
    .await?;
    // A chest of the player's on a spot of a unit still to be built, moved there three times over: planned again around it each time.
    science(
        "science_taken",
        r#"local chest for n = 1, 3 do
            if chest then chest.destroy() end
            local at for _, pl in ipairs(a.science_spot.places) do
                if not at and pl[1] == "assembling-machine-1" and not s.find_entities_filtered{position = pl[2].position, type = "assembling-machine"}[1] then at = pl[2].position end
            end
            assert(at, "no spot left to take, round " .. n)
            chest = assert(s.create_entity{name = "wooden-chest", position = at, force = "player"}, "no chest")
            local job = S.more_science(rec, look()) or S.more_science(rec, look())
            assert(job and job.args, "no job, round " .. n)
            for _, st in ipairs(job.args.steps) do
                assert(st.action ~= "place" or s.count_entities_filtered{position = {st.x, st.y}, name = "wooden-chest"} == 0, "built on the chest, round " .. n .. ": " .. serpent.line(st))
            end
        end"#,
    )
    .await?;
    // All arms made fast ones and the gear chest's turned round by the player: what stands, stands, and the other units go beside it.
    science(
        "science_turned",
        r#"better("inserter", "fast-inserter") local arm
        for i, pl in ipairs(plan.places) do if pl[2].recipe == "iron-gear-wheel" and not pl.extra then arm = s.find_entity("fast-inserter", plan.places[i + 1][2].position) end end
        assert(arm, "the gear chest's arm") arm.direction = (arm.direction + 8) % 16 local at = {x = arm.position.x, y = arm.position.y}
        for _, st in ipairs(more().args.steps) do assert(st.x ~= at.x or st.y ~= at.y, "put on the turned arm: " .. serpent.line(st)) end
        assert(a.science_spot == plan, "planned again for a turned arm")"#,
    )
    .await?;
    // The gear assembler on the other side of the science assembler, upgraded: the plan goes on from its side.
    science(
        "science_side",
        r#"local function gears() return s.find_entities_filtered{type = "assembling-machine", force = f} end
        local pack, gear for _, x in ipairs(gears()) do if recipe("iron-gear-wheel")(x) then gear = x else pack = x end end
        -- (Turned round the line from the lab through the science assembler: the unit's mirror image.)
        local axis = pack.position.y == 0.5 and "y" or "x"
        local function mirrored(p) return axis == "y" and {x = p.x, y = 1 - p.y} or {x = 1 - p.x, y = p.y} end
        local moved = {}
        for _, pl in ipairs(plan.places) do
          local x = not pl.extra and s.find_entity(prototypes.item[pl[1]].place_result.name, pl[2].position)
          local to = x and mirrored(x.position)
          if x and (to.x ~= x.position.x or to.y ~= x.position.y) then
            local d = x.direction
            if x.type == "inserter" and ((axis == "y" and d % 8 == 0) or (axis == "x" and d % 8 == 4)) then d = (d + 8) % 16 end
            moved[#moved + 1] = {name = x.name, position = to, direction = d, force = f, recipe = x.type == "assembling-machine" and x.get_recipe().name or nil} x.destroy()
          end
        end
        for _, m in ipairs(moved) do own(assert(s.create_entity(m), serpent.line(m))) end
        better("assembling-machine-1", "assembling-machine-2") a.science_spot = nil
        local w = look() assert(w.count.science_gears == 1, "the mirrored unit works")
        gear = w.science[1].gear more()
        local on for _, pl in ipairs(a.science_spot.places) do on = on or pl[2].recipe == "iron-gear-wheel" and pl[2].position.x == gear.position.x and pl[2].position.y == gear.position.y end
        assert(on, "planned on the side without the gear assembler")"#,
    )
    .await?;
    // A player's chest on the spot of any part of the planned power plant: the plant is planned beside it.
    shore(
        "plant_chest",
        r#"local job = plant() assert(job, "a plant: " .. tostring(last)) fits(job)
        for _, part in ipairs({"steam_engine", "offshore_pump", "pipe"}) do
          local at = part == "pipe" and a.plant.pipes[1] or a.plant[part].position
          local chest = put("wooden-chest", at.x, at.y)
          job = plant() assert(job, part .. ": no plant any more: " .. tostring(last)) assert(fits(job) and chest.valid, part)
        end
        assert(#job.args.steps <= 20 and job.args.steps[#job.args.steps].item == "coal", serpent.line(job.args.steps[#job.args.steps]))"#,
    )
    .await?;
    // A player's blueprint laid over the planned boiler: planned again beside it at once, and steam isn't given up.
    shore(
        "plant_blueprint",
        &[
            CLAIM,
            r#"local O = mod('autopilot_build_order')
        local job = plant() assert(job, "a plant: " .. tostring(last))
        local at = a.plant.boiler.position claim(at.x - 1, at.y - 1, at.x + 1, at.y + 1)
        local next_job
        for _ = 1, 80 do
          next_job = O.later_steps(rec, ap.survey(rec))
          assert(not a.skipped.steam, "steam is given up for one claim")
          if next_job then break end
        end
        assert(next_job and a.plant, "no other plant")
        assert(a.plant.boiler.position.x ~= at.x or a.plant.boiler.position.y ~= at.y, "the claimed spot again")
        fits(next_job)"#,
        ]
        .concat(),
    )
    .await?;
    // A claim on the tile beside the pump takes nothing of the plant's: the plan, and the last look before building, agree.
    shore(
        "plant_beside",
        &[
            CLAIM,
            r#"local job = plant() assert(job, "a plant: " .. tostring(last))
        local pump = a.plant.offshore_pump
        local p, d = pump.position, pump.direction
        for _, n in ipairs({1, -1}) do
          local x, y = p.x + (d % 2 == 0 and n or 0), p.y + (d % 2 == 1 and n or 0)
          claim(x, y, x, y)
        end
        job = plant() assert(job, "a claim beside the pump takes its ground: " .. serpent.line(last))
        assert(a.plant.offshore_pump.position.x == p.x and a.plant.offshore_pump.position.y == p.y, "moved for a claim beside it")"#,
        ]
        .concat(),
    )
    .await?;
    // The one shore there is, all of it claimed after the plan: planned once more, found to have no room, and given up, once.
    shore(
        "plant_one_room",
        &[
            CLAIM,
            r#"local job = plant() assert(job, "a plant: " .. tostring(last))
        -- (A reservation over all the water there is, this pond's and the map's.)
        a.sort = {[s.name] = {used = game.tick, box = {left_top = {x = -600, y = -600}, right_bottom = {x = 600, y = 600}}}}
        local _, why, stuck = mod('autopilot_steam').steam(rec, {count = {}})
        assert(why.code == "plant_clash" and not stuck, "a clash gives steam up: " .. serpent.line(why))
        local looks = 0
        repeat _, why, stuck = mod('autopilot_steam').steam(rec, {count = {}}) looks = looks + 1
          assert(why.code ~= "plant_clash", "planned and refused again")
        until stuck or looks > 3000
        assert(stuck and why.code == "no_water_room", looks .. " looks: " .. serpent.line(why))"#,
        ]
        .concat(),
    )
    .await?;
    // The same clash under a player's goal that waits for power: it is planned again, the goal isn't blocked.
    shore(
        "plant_goal",
        &[
            CLAIM,
            r#"local H, kit = mod('autopilot_helpers').H, mod('goal_kit').VANILLA
        local goal = {id = "g1", item = "iron-gear-wheel", recipe = "iron-gear-wheel", status = "ACTIVE", surface = s.name, origin = "PLAYER", trace = {},
          made = 0, kind = "automate", rate = 10, samples = {}, units = {}, created = game.tick, kit = kit,
          block = {machines = {"assembling-machine-1"}, recipes = {"iron-gear-wheel"}, cells = {}, outputs = {}, kit = kit},
          tasks = {{id = "p", kind = "POWER", status = "AVAILABLE", depends = {}}}}
        storage.goals[rec.id] = {next = 2, list = {goal}}
        local function decide() return mod('cells').decide(rec, ap.survey(rec), goal, H) end
        local job for _ = 1, 80 do job = decide() if job then break end end
        assert(job and a.plant, "no plant for the goal: " .. goal.status .. " " .. serpent.line(goal.waiting))
        local at = a.plant.boiler.position claim(at.x - 1, at.y - 1, at.x + 1, at.y + 1)
        for _ = 1, 80 do
          job = decide()
          assert(goal.status == "ACTIVE", "blocked for one claim: " .. goal.status .. " " .. serpent.line(goal.trace))
          if job then break end
        end
        assert(job, "no other plant for the goal")"#,
        ]
        .concat(),
    )
    .await?;
    // No room by the water for a plant of its own: the lab goes on the force's network near home, as soon as there is one that can carry it.
    shore(
        "lab_theirs",
        r#"local O, power = mod('autopilot_build_order'), mod('power')
        a.skipped.steam = true e.insert{name = "lab", count = 2}
        local function step() for _ = 1, 60 do local job, why = O.later_steps(rec, ap.survey(rec)) last = why if job then return job end end end
        assert(not step() and not a.skipped.lab, "with no network of the force there is nothing to go on from: " .. tostring(last))
        put("electric-energy-interface", 9, 9) put("small-electric-pole", 6.5, 6.5) put("small-electric-pole", 6.5, 0.5)
        local own, full = power.pole_load, 1
        power.pole_load = function(...) return full or own(...) end
        local ok, err = pcall(function()
          assert(not step() and last and mod('words.init').say(last):find("no spare power", 1, true), serpent.line(last))
          local said = 0 for _, l in ipairs(a.log or {}) do if l.text:find("no spare power", 1, true) then said = said + 1 end end
          assert(said == 1, "said " .. said .. " times: " .. serpent.line(a.log)) assert(not a.skipped.lab, "a full network once ended it")
          full = nil a.grid_retry = nil
          local job = step() assert(job, "it stands beside a network with room: " .. tostring(last))
          local lab for _, st in ipairs(job.args.steps) do lab = lab or st.item == "lab" end assert(lab, serpent.line(job))
        end)
        power.pole_load = own assert(ok, err)"#,
    )
    .await?;
    // The same with the plant half up; and what is the engineer's own there it moves itself.
    shore(
        "plant_half",
        r#"local job = plant() assert(job, "a plant: " .. tostring(last))
        for _, st in ipairs(job.args.steps) do if st.item ~= "steam-engine" then up(st) end end
        local at = a.plant.steam_engine.position local own = put("wooden-chest", at.x, at.y) built.add(rec, own)
        job = plant() assert(job, tostring(last)) local picks = false for _, st in ipairs(job.args.steps) do picks = picks or st.action == "pick_up" and st.x == own.position.x and st.y == own.position.y end
        assert(picks, "its own chest stays in the way: " .. serpent.line(job.args.steps)) own.destroy()
        put("wooden-chest", at.x, at.y) job = plant() assert(job, "no plant any more: " .. tostring(last)) fits(job)"#,
    )
    .await
}

/// The cases that need that mod.
#[rustfmt::skip]
pub(super) const MODDED: &[&str] = &["drill_tier", "tier_radar", "tier_pair", "kit_renamed", "kiln_fuel"];

/// A mod with better buildings of the plain ones' size, which the game builds over them, and with other names for the recipes of a
/// magazine and an armor; and a burner machine set by recipe that alone makes its own (as Obsidiax's foundry).
pub(super) fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-tiers";
    let info = json!({"name": name, "version": "1.0.0", "title": name, "author": "test", "factorio_version": "2.1", "dependencies": ["base"]});
    let data = r#"for name, of in pairs{["aie-test-drill"] = {"mining-drill", "electric-mining-drill"}, ["aie-test-radar"] = {"radar", "radar"}} do
  local it, item = table.deepcopy(data.raw[of[1]][of[2]]), table.deepcopy(data.raw.item[of[2]])
  it.name, it.minable.result, item.name, item.place_result = name, name, name, name
  data:extend{it, item}
end
for _, item in pairs{"firearm-magazine", "light-armor"} do
  local r = data.raw.recipe[item]
  data.raw.recipe[item], r.name = nil, "aie-test-made-" .. item
  data:extend{r}
end
local kiln, item = table.deepcopy(data.raw.furnace["stone-furnace"]), table.deepcopy(data.raw.item["stone-furnace"])
kiln.type, kiln.name, kiln.minable.result, kiln.crafting_categories = "assembling-machine", "aie-test-bakery", "aie-test-bakery", {"aie-test-bake"}
item.name, item.place_result = "aie-test-bakery", "aie-test-bakery"
data:extend{kiln, item, {type = "recipe-category", name = "aie-test-bake"},
  {type = "recipe", name = "aie-test-bakery", enabled = true, ingredients = {{type = "item", name = "stone", amount = 5}},
    results = {{type = "item", name = "aie-test-bakery", amount = 1}}},
  {type = "recipe", name = "aie-test-bake", categories = {"aie-test-bake"}, enabled = true, energy_required = 20,
    ingredients = {{type = "item", name = "stone", amount = 1}}, results = {{type = "item", name = "iron-stick", amount = 1}}}}
"#;
    (
        name.into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), data.into()),
        ],
    )
}

/// Buildings that keep-busy planned and a player made a mod's better ones, the rest of the plan still to build.
pub(super) async fn modded(server: &Server) -> R<()> {
    let shore = |name: &'static str, body: &'static str| {
        let code = [
            SHORE,
            "local ok, err = pcall(function()\n",
            body,
            "\nend) done() assert(ok, err)",
        ]
        .concat();
        async move { case(server, name, &code).await }
    };
    drill_tier(server).await?;
    // A recipe machine's first fuel is few, what is in it counted: a batch that would burn more doesn't have coal taken back out of
    // another machine for it at every turn.
    case(
        server,
        "kiln_fuel",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside() e.teleport({0, 0})
        local was, built = rec.auto, rec.built
        rec.auto, rec.built, storage.goals = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}, {}
        local m = put("aie-test-bakery", -4, 0) rec.built[m.unit_number] = m m.set_recipe("aie-test-bake") m.get_fuel_inventory().insert{name = "coal", count = 2}
        local d = put("burner-mining-drill", 6, 6) rec.built[d.unit_number] = d d.get_fuel_inventory().insert{name = "coal", count = 10}
        rec.auto.hand_spots = {["aie-test-bake"] = {x = m.position.x, y = m.position.y}}
        e.insert{name = "stone", count = 20}
        local AP = mod('autopilot')
        local is = AP.hand_machine(rec, prototypes.recipe["aie-test-bake"])
        -- (Ten crafts of 20 s: 18 MJ, more than the two coal in it.)
        local a, why = AP.hand_smelt(rec, AP.survey(rec), "iron-stick", 10, f.recipes["aie-test-bake"])
        local out = {}
        for _, st in ipairs(a and a.args and a.args.steps or {}) do out[#out + 1] = st.action .. " " .. tostring(st.item) end
        local said = table.concat(out, ", ")
        m.destroy() d.destroy() rec.auto, rec.built = was, built e.clear_items_inside()
        assert(is == "aie-test-bakery" and said == "insert stone", "in the " .. tostring(is) .. ": '" .. said .. "' " .. serpent.line(why))"#,
    )
    .await?;
    // The kit and self-care name an item where a recipe is asked for, and its recipe may have another name.
    case(
        server,
        "kit_renamed",
        r#"assert(not prototypes.recipe["firearm-magazine"] and not prototypes.recipe["light-armor"], "the fixture's recipes")
        local C, D = mod('crafts'), mod('defense') local ammo = "aie-test-made-firearm-magazine"
        mod('jobs').stop(rec) C.stop(rec, 'request') C.resume(rec) rec.crafts, rec.defense, rec.armor_again, rec.last_end = nil, {kit_on = false}, nil, nil storage.goals = {}
        local function queue() local q = e.crafting_queue or {} return q[1] and (q[1].recipe .. " x" .. q[1].count) or "nothing" end
        e.clear_items_inside() e.insert{name = "pistol", count = 1} e.insert{name = "iron-plate", count = 60}
        assert(C.gun_short(rec, "firearm-magazine") == 5 and C.spare(rec, "firearm-magazine", 10) == 10, "all is spare: " .. C.gun_short(rec, "firearm-magazine"))
        C.took(rec, {["iron-plate"] = 60}) assert(C.spare(rec, "firearm-magazine", 10) == 5, "the gun's five of an order's: " .. C.spare(rec, "firearm-magazine", 10))
        assert(C.spoken_for(rec, "light-armor", 1, "kit"), "no armor of them") mod('engineer_care').care(rec) assert(queue() == "nothing", "self-care makes " .. queue())
        D.arm(rec, {surplus = true, quiet = true, unread = true}) assert(queue() == ammo .. " x5", "the kit makes " .. queue())
        C.stop(rec, 'request') C.resume(rec) rec.crafts, rec.armor_again = nil, nil mod('engineer_care').care(rec) assert(queue() == "aie-test-made-light-armor x1", "nobody's plates: " .. queue())
        C.stop(rec, 'request') C.resume(rec) rec.crafts, rec.defense = nil, nil e.clear_items_inside()"#,
    )
    .await?;
    shore(
        "tier_radar",
        r#"e.insert{name = "radar", count = 2} put("electric-energy-interface", 9, 9) built.add(rec, put("small-electric-pole", 6.5, 6.5)) local D = mod('autopilot_defend')
        local job = D.radar(rec, {count = {}}) assert(job, "a radar") local st = job.args.steps[1] up(st) assert(not D.radar(rec, {count = {}}))
        -- (Mined and their own better one put there: it isn't the engineer's, and it is a radar.)
        local x = s.find_entity("radar", {st.x, st.y}) parts.taken(x.unit_number, nil) x.destroy() parts.built(put("aie-test-radar", st.x, st.y))
        for _ = 1, 3 do job = D.radar(rec, {count = {}}) assert(not job, "another radar: " .. (job and placed(job) or "")) end"#,
    )
    .await?;
    shore(
        "tier_pair",
        r#"for x = 0, 11 do for y = 0, 11 do s.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 5000} end end
        put("electric-energy-interface", 14, -4) built.add(rec, put("small-electric-pole", 11.5, -2.5))
        for i, n in pairs({["electric-mining-drill"] = 3, ["wooden-chest"] = 3}) do e.insert{name = i, count = n} end
        local w = {count = {}, burner_pairs = {{drill = put("burner-mining-drill", 2, 2), chest = put("wooden-chest", 1.5, 0.5), kind = "chest", ore = "stone"}}}
        local T = mod('autopilot_steam') local job, why = T.upgrade(rec, w) assert(job and job.args, tostring(why))
        local plan = a.upgrades[w.burner_pairs[1].drill.unit_number] assert(plan)
        for _, st in ipairs(job.args.steps) do if st.item ~= "wooden-chest" then up(st) end end swap(s.find_entity("electric-mining-drill", plan.drill), "aie-test-drill")
        job, why = T.upgrade(rec, w) assert(job and job.args, tostring(why)) assert(a.upgrades[w.burner_pairs[1].drill.unit_number] == plan, "another pair: " .. placed(job))
        assert(placed(job) == "wooden-chest " .. plan.chest.x .. " " .. plan.chest.y, placed(job))"#,
    )
    .await
}

/// A drill on a belt that a player made a mod's better one is still a drill there: the next one goes beside it, not over it.
async fn drill_tier(server: &Server) -> R<()> {
    case(
        server,
        "drill_tier",
        r#"e.teleport({-18, -18}) storage.goals, storage.parts = {}, nil
        for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        local belts = {} for x = 0, 11 do belts[#belts + 1] = {position = {x = x + 0.5, y = 0.5}, direction = 1} put("transport-belt", x + 0.5, 0.5).direction = 4 end
        for x = 0, 11 do for y = 1, 4 do s.create_entity{name = "coal", position = {x + 0.5, y + 0.5}, amount = 5000} end end
        put("electric-energy-interface", 6, -8) for x = 0, 12, 4 do put("small-electric-pole", x + 0.5, -1.5) end put("small-electric-pole", 6.5, -5.5)
        local function spot() return mod('autopilot').belt_drill_spot(e, belts, "coal", nil, nil, nil, rec) end
        local first = spot() assert(first, "a spot beside the belt")
        local own = put("electric-mining-drill", first.drill.x, first.drill.y) own.direction = first.dir * 4
        local second = spot() assert(second and second.drill.x ~= first.drill.x, "beside the plain one: " .. serpent.line(second and second.drill))
        local better = s.create_entity{name = "aie-test-drill", position = own.position, direction = own.direction, force = f, fast_replace = true, spill = false}
        assert(better and not own.valid, "the mod's drill is built over the plain one")
        local third = spot() assert(third and third.drill.x == second.drill.x and third.drill.y == second.drill.y, "over the better drill: " .. serpent.line({first.drill, third and third.drill}))"#,
    )
    .await
}
