// The suite's Lua. `@x@` marks what the cases fill in. Here the fragments `mod.rs` fills in for every group; a group's own is in
// the file of its name.

mod oil;
mod planner;
mod rows;

pub use oil::*;
pub use planner::*;
pub use rows::*;

/// TS line 21.
pub const FL_1: &str = r#"__ai-engineer-nayfall__ local FL, C, G = mod('fluid_line'), mod('cells'), mod('goals') local function said(v) return v and mod('words.init').say(v) end local rec = storage.engineers[0] local s = rec.entity.surface local f = game.forces.player local o = rec.entity.position local home = storage.test_home or {x = o.x + 45, y = o.y} local function fake(id, fluid, recipe, pump) return {id = id, item = "sulfur", origin = "PLAYER", status = "ACTIVE", surface = s.name, kit = {inserter = "inserter", chest = "wooden-chest"}, fluid = {fluid = fluid or "water", pump_item = pump or "offshore-pump", pump_entity = pump or "offshore-pump", machine = "chemical-plant", machine_item = "chemical-plant", recipe = recipe or "sulfur"}, tasks = {}, rate = 10} end local function drive(goal, n, avoid) local done, code, why for i = 1, n do FL.clock = (FL.clock or 0) + 1 local S0 = goal.fluid_search local tag = S0 and (tostring(S0.stage) .. ":" .. tostring(S0.row and S0.row.k) .. ":" .. tostring(S0.pi) .. "/" .. tostring(S0.ci) .. "/" .. tostring(S0.ai) .. (S0.att and "a" or "") .. (S0.pcl and "L" or "") .. (S0.pc and "P" or "")) or "none" local p = helpers.create_profiler() local k0 = collectgarbage("count") local b, c, w = FL.step(rec, goal, home, avoid or function() return {} end, C) p.stop() rcon.print({"", "call ", i, " [", tag, "]: ", p, " kb ", math.floor(k0), ">", math.floor(collectgarbage("count"))}) if b then goal.block = b done = true break end if c then code, why = c, w break end end return done, code, why end "#;

/// TS line 45.
pub const PLANWITH_1: &str = r#"@FL@FL.debug = @e2@ @e3@@setup@local goal = @holder@ local done, code, why = drive(goal, 40, @avoidFn@) if done or code then rcon.print("END " .. (done and "done" or tostring(code)) .. " | " .. tostring(said(why))) end"#;

/// TS line 75.
pub const PLANWITH_2: &str = r#"@FL@local goal = @holder@ local S = goal.fluid_search rcon.print(serpent.line(S and {stage = S.stage, row = S.row and S.row.k, ni = S.row and S.row.ni, pi = S.pi, ci = S.ci, ai = S.ai, tried = S.tried, routes = S.routes, steps = S.steps, work = S.work, rej = S.rej, att = S.att ~= nil, phase = S.phase, retries = goal.row_retries, dbg = S.dbg} or "no search", {comment = false}))"#;

/// TS line 101.
pub const POND_1: &str = r#"for _, x in pairs(s.find_entities_filtered{area = {{o.x + 10, o.y - 40}, {o.x + 90, o.y + 40}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = (x >= 40 and x < 50 and y >= -6 and y < 6) and "water" or "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) for _, r in ipairs({"chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "wooden-chest", "sulfur", "small-electric-pole"}) do local x = f.recipes[r] if x then x.enabled = true end end "#;

/// TS line 110.
pub const BUILD_LINE_1: &str = r#"local g = storage.test_goals[1] local b = g.block local F = b.fluid local pump = s.create_entity{name = "offshore-pump", position = F.pump.position, direction = FL.dir(F.pump.direction), force = f} local m = s.create_entity{name = "chemical-plant", position = F.machine.position, direction = FL.dir(F.machine.direction), force = f} m.set_recipe("sulfur") s.create_entity{name = "wooden-chest", position = F.chest, force = f} s.create_entity{name = "inserter", position = F.inserter.position, direction = FL.dir(F.inserter.direction), force = f} for _, p in ipairs(F.pipes) do s.create_entity{name = "pipe", position = p, force = f} end "#;

/// TS line 171.
pub const LAKE_1: &str = r#"local cx, cy = @cx@, @cy@ local WATER, LAND = @water@, @land@ for _, x in pairs(s.find_entities_filtered{area = {{cx - 34, cy - 34}, {cx + 34, cy + 44}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = cx - 32, cx + 32 do for y = cy - 32, cy + 42 do local water = x >= cx - 14 and x < cx + 4 and y >= cy - 14 and y < cy + 20 if water and x >= cx - 2 and x < cx + 2 and y >= cy - 1 and y < cy + 2 then water = false end if water and x == cx - 1 and y >= cy + 2 then water = false end t[#t + 1] = {name = water and WATER or LAND, position = {x, y}} end end s.set_tiles(t) for y = cy - 30, cy + 30 do local b = s.create_entity{name = "transport-belt", position = {cx + 4.5, y + 0.5}, direction = defines.direction.north, force = "player"} if b and y > cy + 20 then b.get_transport_line(1).insert_at_back({name = "iron-plate", count = 1}) end end "#;

/// TS line 180.
pub const BUILD_ALL_1: &str = r#"local g = storage.test_goals[1] local b = g.block local F = b.fluid local function mk(spec) local e = s.create_entity(spec) if e then FL.bound(F, b.kit, e) end return e end local pump = mk{name = "offshore-pump", position = F.pump.position, direction = FL.dir(F.pump.direction), force = f} local m = mk{name = "chemical-plant", position = F.machine.position, direction = FL.dir(F.machine.direction), force = f} m.set_recipe("sulfur") mk{name = "wooden-chest", position = F.chest, force = f} mk{name = "inserter", position = F.inserter.position, direction = FL.dir(F.inserter.direction), force = f} for _, p in ipairs(F.pipes) do mk{name = "pipe", position = p, force = f} end for _, gr in ipairs(F.grounds or {}) do mk{name = F.ground.entity, position = gr.a, direction = FL.dir(gr.dir_a), force = f} mk{name = F.ground.entity, position = gr.b, direction = FL.dir(gr.dir_b), force = f} end "#;

/// TS line 190.
// `always_day`: Fulgora's lightning, which strikes at night, destroys the line's pipes, and whether a case meets the night
// depends on how long it took to get there.
pub const CHANNEL_FIXTURE_1: &str = r#"s.always_day = true local WATER for name, t in pairs(prototypes.tile) do if t.fluid and t.fluid.name == "heavy-oil" and (not WATER or name < WATER) then WATER = name end end local LAND = s.get_tile(o.x, o.y).name @e1@for _, r in ipairs({"solid-fuel-from-heavy-oil", "chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "small-electric-pole", "wooden-chest"}) do f.recipes[r].enabled = true end local e = rec.entity local q = s.find_non_colliding_position("electric-energy-interface", {cx + 14, cy + 4}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 eei.destructible = false local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"}.destructible = false for name, n in pairs({["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 60, ["pipe-to-ground"] = 20, inserter = 2, ["wooden-chest"] = 2, ["small-electric-pole"] = 50}) do e.insert{name = name, count = n} end rcon.print(helpers.table_to_json({water = WATER, land = LAND, cx = cx, cy = cy, eei = q}))"#;

/// TS line 627.
pub const BOXES_1: &str = r#"__ai-engineer-nayfall__ local P = mod('plan') "#;

/// TS line 696.
pub const COMBINED_1: &str = r#"local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 40, math.floor(o.y) + 12}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} "#;
