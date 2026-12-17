// Generated once from the former scripts/test-fluid-lines.ts: the suite's Lua, byte for byte. `@x@` marks what the TS interpolated.

/// TS line 21.
pub const FL_1: &str = r#"__ai-engineer-nayfall__ local FL, C, G for k, v in pairs(package.loaded) do if k:find("scripts.fluid_line") then FL = v elseif k:find("scripts.cells") then C = v elseif k:find("scripts.goals") then G = v end end local rec = storage.engineers[0] local s = rec.entity.surface local f = game.forces.player local o = rec.entity.position local home = storage.test_home or {x = o.x + 45, y = o.y} local function fake(id, fluid, recipe, pump) return {id = id, item = "sulfur", origin = "PLAYER", status = "ACTIVE", surface = s.name, kit = {inserter = "inserter", chest = "wooden-chest"}, fluid = {fluid = fluid or "water", pump_item = pump or "offshore-pump", pump_entity = pump or "offshore-pump", machine = "chemical-plant", machine_item = "chemical-plant", recipe = recipe or "sulfur"}, tasks = {}, rate = 10} end local function drive(goal, n, avoid) local done, code, why for i = 1, n do FL.clock = (FL.clock or 0) + 1 local S0 = goal.fluid_search local tag = S0 and (tostring(S0.stage) .. ":" .. tostring(S0.row and S0.row.k) .. ":" .. tostring(S0.pi) .. "/" .. tostring(S0.ci) .. "/" .. tostring(S0.ai) .. (S0.att and "a" or "") .. (S0.pcl and "L" or "") .. (S0.pc and "P" or "")) or "none" local p = helpers.create_profiler() local k0 = collectgarbage("count") local b, c, w = FL.step(rec, goal, home, avoid or function() return {} end, C) p.stop() rcon.print({"", "call ", i, " [", tag, "]: ", p, " kb ", math.floor(k0), ">", math.floor(collectgarbage("count"))}) if b then goal.block = b done = true break end if c then code, why = c, w break end end return done, code, why end "#;

/// TS line 45.
pub const PLANWITH_1: &str = r#"@FL@FL.debug = @e2@ @e3@@setup@local goal = @holder@ local done, code, why = drive(goal, 40, @avoidFn@) if done or code then rcon.print("END " .. (done and "done" or tostring(code)) .. " | " .. tostring(why)) end"#;

/// TS line 75.
pub const PLANWITH_2: &str = r#"@FL@local goal = @holder@ local S = goal.fluid_search rcon.print(serpent.line(S and {stage = S.stage, row = S.row and S.row.k, ni = S.row and S.row.ni, pi = S.pi, ci = S.ci, ai = S.ai, tried = S.tried, routes = S.routes, steps = S.steps, work = S.work, rej = S.rej, att = S.att ~= nil, phase = S.phase, retries = goal.row_retries, dbg = S.dbg} or "no search", {comment = false}))"#;

/// TS line 101.
pub const POND_1: &str = r#"for _, x in pairs(s.find_entities_filtered{area = {{o.x + 10, o.y - 40}, {o.x + 90, o.y + 40}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = (x >= 40 and x < 50 and y >= -6 and y < 6) and "water" or "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) for _, r in ipairs({"chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "wooden-chest", "sulfur", "small-electric-pole"}) do local x = f.recipes[r] if x then x.enabled = true end end "#;

/// TS line 106.
pub const WALLS_1: &str = r#"for x = @x0@, @x1@ do for y = @y0@, @y1@ do local wx, wy = math.floor(o.x) + x, math.floor(o.y) + y if s.get_tile(wx, wy).name ~= "water" and @cond@ then s.create_entity{name = "stone-wall", position = {wx + 0.5, wy + 0.5}, force = "neutral"} end end end "#;

/// TS line 110.
pub const BUILD_LINE_1: &str = r#"local g = storage.test_goals[1] local b = g.block local F = b.fluid local pump = s.create_entity{name = "offshore-pump", position = F.pump.position, direction = FL.dir(F.pump.direction), force = f} local m = s.create_entity{name = "chemical-plant", position = F.machine.position, direction = FL.dir(F.machine.direction), force = f} m.set_recipe("sulfur") s.create_entity{name = "wooden-chest", position = F.chest, force = f} s.create_entity{name = "inserter", position = F.inserter.position, direction = FL.dir(F.inserter.direction), force = f} for _, p in ipairs(F.pipes) do s.create_entity{name = "pipe", position = p, force = f} end "#;

/// TS line 160. `always_day`: no lightning (it strikes only at night by default) to destroy the poles.
pub const FULGORA_SETUP_1: &str = r#"__ai-engineer-nayfall__ local f = game.forces.player for _, r in pairs({"solid-fuel-from-heavy-oil", "chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "small-electric-pole", "wooden-chest"}) do f.recipes[r].enabled = true end local s = game.surfaces[@e1@] s.always_day = true local e = storage.engineers[0].entity local q = s.find_non_colliding_position("electric-energy-interface", {e.position.x - 6, e.position.y - 6}, 30, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} for name, n in pairs({["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 40, ["pipe-to-ground"] = 20, inserter = 2, ["wooden-chest"] = 2, ["small-electric-pole"] = 50}) do e.insert{name = name, count = n} end rcon.print(1)"#;

/// TS line 171.
pub const LAKE_1: &str = r#"local cx, cy = @cx@, @cy@ local WATER, LAND = @water@, @land@ for _, x in pairs(s.find_entities_filtered{area = {{cx - 34, cy - 34}, {cx + 34, cy + 44}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = cx - 32, cx + 32 do for y = cy - 32, cy + 42 do local water = x >= cx - 14 and x < cx + 4 and y >= cy - 14 and y < cy + 20 if water and x >= cx - 2 and x < cx + 2 and y >= cy - 1 and y < cy + 2 then water = false end if water and x == cx - 1 and y >= cy + 2 then water = false end t[#t + 1] = {name = water and WATER or LAND, position = {x, y}} end end s.set_tiles(t) for y = cy - 30, cy + 30 do local b = s.create_entity{name = "transport-belt", position = {cx + 4.5, y + 0.5}, direction = defines.direction.north, force = "player"} if b and y > cy + 20 then b.get_transport_line(1).insert_at_back({name = "iron-plate", count = 1}) end end "#;

/// TS line 180.
pub const BUILD_ALL_1: &str = r#"local g = storage.test_goals[1] local b = g.block local F = b.fluid local function mk(spec) local e = s.create_entity(spec) if e then FL.bound(F, b.kit, e) end return e end local pump = mk{name = "offshore-pump", position = F.pump.position, direction = FL.dir(F.pump.direction), force = f} local m = mk{name = "chemical-plant", position = F.machine.position, direction = FL.dir(F.machine.direction), force = f} m.set_recipe("sulfur") mk{name = "wooden-chest", position = F.chest, force = f} mk{name = "inserter", position = F.inserter.position, direction = FL.dir(F.inserter.direction), force = f} for _, p in ipairs(F.pipes) do mk{name = "pipe", position = p, force = f} end for _, gr in ipairs(F.grounds or {}) do mk{name = F.ground.entity, position = gr.a, direction = FL.dir(gr.dir_a), force = f} mk{name = F.ground.entity, position = gr.b, direction = FL.dir(gr.dir_b), force = f} end "#;

/// TS line 190.
pub const CHANNEL_FIXTURE_1: &str = r#"local WATER for name, t in pairs(prototypes.tile) do if t.fluid and t.fluid.name == "heavy-oil" and (not WATER or name < WATER) then WATER = name end end local LAND = s.get_tile(o.x, o.y).name @e1@for _, r in ipairs({"solid-fuel-from-heavy-oil", "chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "small-electric-pole", "wooden-chest"}) do f.recipes[r].enabled = true end local e = rec.entity local q = s.find_non_colliding_position("electric-energy-interface", {cx + 14, cy + 4}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 eei.destructible = false local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"}.destructible = false for name, n in pairs({["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 60, ["pipe-to-ground"] = 20, inserter = 2, ["wooden-chest"] = 2, ["small-electric-pole"] = 50}) do e.insert{name = name, count = n} end rcon.print(helpers.table_to_json({water = WATER, land = LAND, cx = cx, cy = cy, eei = q}))"#;

/// TS line 202.
pub const FIELD_SETUP_1: &str = r#"@FL@for _, r in ipairs({"oil-refinery", "basic-oil-processing", "pumpjack", "storage-tank", "small-electric-pole", "inserter", "wooden-chest", "pipe"}) do f.recipes[r].enabled = true end for _, x in pairs(s.find_entities_filtered{area = {{o.x + 10, o.y - 40}, {o.x + 90, o.y + 40}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} @e2@@extra@for k, v in pairs({pumpjack = 2, ["oil-refinery"] = 1, ["storage-tank"] = 2, pipe = 80, inserter = 6, ["wooden-chest"] = 6, ["small-electric-pole"] = 40}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 217.
pub const PLANNER_1: &str = r#"@FL@@POND@f.recipes["pipe-to-ground"].enabled = false storage.test_goals = {fake("t1")} rcon.print(1)"#;

/// TS line 219.
pub const PLANNER_3: &str = r#"@FL@f.recipes["pipe-to-ground"].enabled = true rcon.print(1)"#;

/// TS line 221.
pub const PLANNER_4: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid rcon.print(helpers.table_to_json({box = F.box, pipes = #F.pipes, boxes = #g.block.boxes, search = g.fluid_search == nil, grounds = #(F.grounds or {})}))"#;

/// TS line 228.
pub const PLANNER_5: &str = r#"@FL@@e2@storage.test_goals = {fake("t2")} rcon.print(1)"#;

/// TS line 232.
pub const PLANNER_7: &str = r#"@FL@@e2@storage.test_goals = {fake("t3")} rcon.print(1)"#;

/// TS line 236.
pub const PLANNER_9: &str = r#"@FL@storage.test_goals = {fake("t4")} rcon.print(1)"#;

/// TS line 245.
pub const WRONGBOX_1: &str = r#"@FL@@POND@storage.test_goals = {fake("t1")} rcon.print(1)"#;

/// TS line 248.
pub const WRONGBOX_3: &str = r#"@FL@@e2@local c2 = FL.connections("chemical-plant", 2, F.machine.position, F.machine.direction)[1] local T2, T1 = c2.target, F.port local function k(p) return math.floor(p.x) .. "," .. math.floor(p.y) end local function ok(x, y) local kk = x .. "," .. y if kk == k(T1) then return false end if kk == k(T2) then return true end return s.can_place_entity{name = "pipe", position = {x = x + 0.5, y = y + 0.5}, force = f} end local conn = FL.connections("offshore-pump", 1, F.pump.position, F.pump.direction)[1] local path = FL.route(conn.target, T2, ok, {math.floor(T2.x) - 20, math.floor(T2.y) - 20, math.floor(T2.x) + 20, math.floor(T2.y) + 20}, 3000) if not path then rcon.print(helpers.table_to_json({error = "no wrong route"})) return end for _, p in ipairs(path) do s.create_entity{name = "pipe", position = p, force = f} end F.pipes = path F.units = nil rcon.print(helpers.table_to_json({pipes = #path, box = F.box}))"#;

/// TS line 259.
pub const WRONGBOX_4: &str = r#"@FL@local function pipe_seg(e, i) local okc, cs = pcall(e.get_fluid_box_pipe_connections, i) for _, c in ipairs(okc and cs or {}) do if c.target and c.target.valid then local ok, v = pcall(c.target.get_fluid_segment_id, c.target_fluidbox_index) return ok and v or -1 end end return -2 end local g = storage.test_goals[1] local F = g.block.fluid F.verdict = nil F.sweep = nil local code, why = FL.diagnose(rec, g, true) local pump = s.find_entities_filtered{name = "offshore-pump", position = F.pump.position, radius = 1}[1] local m = s.find_entities_filtered{name = "chemical-plant", position = F.machine.position, radius = 1}[1] rcon.print(helpers.table_to_json({code = code, why = why, state = FL.port_state(F, pump, m), water1 = m.get_fluid_count("water"), seg_pump = pipe_seg(pump, 1), seg1 = pipe_seg(m, 1), seg2 = pipe_seg(m, 2)}))"#;

/// TS line 268.
pub const WRONGBOX_5: &str = r#"@FL@rcon.print(s.find_entities_filtered{name = "offshore-pump", position = storage.test_goals[1].block.fluid.pump.position, radius = 1}[1].get_fluid_count("water"))"#;

/// TS line 275.
pub const WRONGBOX_6: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid for _, p in ipairs(F.pipes) do local e = s.find_entities_filtered{name = "pipe", position = p, radius = 0.4}[1] if e then e.destroy() end end local conn = FL.connections("offshore-pump", 1, F.pump.position, F.pump.direction)[1] local T1 = F.port local function ok(x, y) if x == math.floor(T1.x) and y == math.floor(T1.y) then return true end return s.can_place_entity{name = "pipe", position = {x = x + 0.5, y = y + 0.5}, force = f} end local path = FL.route(conn.target, T1, ok, {math.floor(T1.x) - 20, math.floor(T1.y) - 20, math.floor(T1.x) + 20, math.floor(T1.y) + 20}, 3000) for _, p in ipairs(path) do s.create_entity{name = "pipe", position = p, force = f} end F.pipes = path rcon.print(#path)"#;

/// TS line 290.
pub const SAVELOAD_1: &str =
    r#"@FL@@POND@storage.test_goals = {fake("a1"), fake("b1")} rcon.print(1)"#;

/// TS line 291.
pub const SAVELOAD_2: &str = r#"@FL@local g = storage.test_goals[2] local n = 0 for i = 1, 600 do local done = drive(g, 1) n = n + 1 if done then break end end local F = g.block.fluid rcon.print(helpers.table_to_json({n = n, pump = F.pump.position, machine = F.machine.position, dir = F.machine.direction, pipes = #F.pipes}))"#;

/// TS line 293.
pub const SAVELOAD_3: &str = r#"@FL@local g = storage.test_goals[1] for i = 1, 8 do FL.clock = 1000 + i local b = FL.step(rec, g, home, function() return {} end, C) end rcon.print(g.fluid_search and g.fluid_search.stage or "none")"#;

/// TS line 297.
pub const SAVELOAD_4: &str = r#"@FL@storage.outpost_turn = nil local a, b = storage.test_goals[1], fake("c1") FL.clock = 7000 local av = function() return {} end FL.step(rec, a, home, av, C) FL.step(rec, b, home, av, C) FL.step(rec, a, home, av, C) local out = {} for _, x in ipairs(storage.outpost_turn.q) do out[#out + 1] = x[1] end FL.clock = nil rcon.print(#out .. " " .. table.concat(out, ","))"#;

/// TS line 310.
pub const SAVELOAD_6: &str = r#"__ai-engineer-nayfall__ local out = {} for _, x in ipairs(storage.outpost_turn.q) do out[#out + 1] = x[1] end rcon.print(#out .. " " .. table.concat(out, ","))"#;

/// TS line 313.
pub const SAVELOAD_7: &str = r#"@FL@local g = storage.test_goals[1] local n = 0 local av = function() return {} end for i = 1, 600 do FL.clock = 20000 + i local b = FL.step(rec, g, home, av, C) n = n + 1 if b then g.block = b break end end if not g.block then rcon.print(helpers.table_to_json({n = n, none = true})) return end local F = g.block.fluid rcon.print(helpers.table_to_json({n = n, pump = F.pump.position, machine = F.machine.position, dir = F.machine.direction, pipes = #F.pipes}))"#;

/// TS line 328.
pub const LEGACY_1: &str = r#"@FL@@POND@storage.test_goals = {fake("t1")} rcon.print(1)"#;

/// TS line 330.
pub const LEGACY_3: &str = r#"@FL@@BUILD_LINE@b.boxes, F.units, F.verdict, F.sweep = nil, nil, nil, nil g.surface = s.name storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} table.insert(storage.goals[0].list, g) local code, why = FL.diagnose(rec, g, true) local areas = G.areas_on(s.name) local n = 0 for _, a in ipairs(areas) do if a == b.area then n = n + 1 end end table.remove(storage.goals[0].list) rcon.print(helpers.table_to_json({code = code or "none", why = why or "", state = FL.port_state(F, pump, m), area = n}))"#;

/// TS line 343.
pub const REACH_1: &str = r#"@FL@for _, x in pairs(s.find_entities_filtered{area = {{o.x + 10, o.y - 40}, {o.x + 90, o.y + 40}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) local reach = FL.ground_reach("pipe-to-ground") local out = {} for _, d in ipairs({reach, reach + 1}) do local y = math.floor(o.y) + (d == reach and -10 or 10) local x0 = math.floor(o.x) + 20 local a = s.create_entity{name = "pipe-to-ground", position = {x0 + 0.5, y + 0.5}, direction = defines.direction.west, force = f} local c = s.create_entity{name = "pipe-to-ground", position = {x0 + d + 0.5, y + 0.5}, direction = defines.direction.east, force = f} local mate for _, k in ipairs(a.get_fluid_box_pipe_connections(1)) do if k.connection_type == "underground" then mate = k.target end end out[#out + 1] = {d = d, paired = mate == c} end rcon.print(helpers.table_to_json({reach = reach, pairs = out}))"#;

/// TS line 352.
pub const REACH_2: &str = r#"@FL@local reach = FL.ground_reach("pipe-to-ground") local out = {} for river = 1, reach + 1 do local function ok(x, y) return not (x >= 10 and x < 10 + river) end local function jump(x, y, v, d) local ax, ay = x + (v == 1 and 1 or v == 3 and -1 or 0), y + (v == 2 and 1 or v == 0 and -1 or 0) local bx, by = ax + (v == 1 and d or v == 3 and -d or 0), ay + (v == 2 and d or v == 0 and -d or 0) return ok(ax, ay) and ok(bx, by) end local p, gr = FL.route({x = 0.5, y = 0.5}, {x = river + 20.5, y = 0.5}, ok, {-5, -30, river + 40, 30}, 4000, reach, jump) local span = gr and gr[1] and math.abs(gr[1].b.x - gr[1].a.x) or -1 out[#out + 1] = {river = river, found = p ~= nil, jumps = gr and #gr or 0, span = span} end rcon.print(helpers.table_to_json(out))"#;

/// TS line 369.
pub const UNDERGROUND_1: &str = r#"@FL@storage.test_home = {x = math.floor(o.x) + 40.5, y = math.floor(o.y) + 0.5} @e2@for _, r in ipairs({"chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "wooden-chest", "sulfur", "transport-belt"}) do local x = f.recipes[r] if x then x.enabled = true end end "#;

/// TS line 372.
pub const UNDERGROUND_2: &str = r#"@setup@f.recipes["pipe-to-ground"].enabled = false storage.test_goals = {fake("u0")} rcon.print(1)"#;

/// TS line 375.
pub const UNDERGROUND_4: &str = r#"@FL@f.recipes["pipe-to-ground"].enabled = true storage.test_goals = {fake("u1")} rcon.print(1)"#;

/// TS line 378.
pub const UNDERGROUND_6: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid local o2 = {} for _, gr in ipairs(F.grounds or {}) do o2[#o2 + 1] = {a = gr.a, b = gr.b, da = gr.dir_a, db = gr.dir_b, axis = gr.axis, line = gr.line, lo = gr.lo, hi = gr.hi} end local boxes = 0 for _, bx in ipairs(g.block.boxes) do boxes = boxes + 1 end local beltx = math.floor(o.x) + 40 + 4 local under = false for _, gr in ipairs(F.grounds or {}) do if gr.axis == "x" and gr.lo < beltx and gr.hi > beltx then under = true end end local claimed = false for _, bx in ipairs(g.block.boxes) do if bx.left_top.x <= beltx + 0.5 and bx.right_bottom.x >= beltx + 0.5 and bx.left_top.y <= (F.grounds[1].a.y) and bx.right_bottom.y >= F.grounds[1].a.y then claimed = true end end rcon.print(helpers.table_to_json({grounds = o2, pipes = #F.pipes, under_belt = under, claimed = claimed, item = F.ground.item, reach = FL.ground_reach(F.ground.entity)}))"#;

/// TS line 388.
pub const UNDERGROUND_7: &str = r#"@FL@@BUILD_ALL@local belts = s.count_entities_filtered{name = "transport-belt", force = f} local code, why = FL.diagnose(rec, g, true) local a = s.find_entities_filtered{name = F.ground.entity, position = F.grounds[1].a, radius = 0.4}[1] local c = s.find_entities_filtered{name = F.ground.entity, position = F.grounds[1].b, radius = 0.4}[1] local mate = {} for _, k in ipairs(a.get_fluid_box_pipe_connections(1)) do if k.connection_type == "underground" then mate = k.target end end rcon.print(helpers.table_to_json({code = code or "none", why = why or "", paired = mate == c, belts = belts}))"#;

/// TS line 396.
pub const UNDERGROUND_8: &str = r#"@FL@rcon.print(s.find_entities_filtered{name = "chemical-plant", position = storage.test_goals[1].block.fluid.machine.position, radius = 1}[1].get_fluid_count("water"))"#;

/// TS line 397.
pub const UNDERGROUND_9: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid F.verdict, F.sweep = nil, nil local code = FL.diagnose(rec, g, true) local pump = s.find_entities_filtered{name = "offshore-pump", position = F.pump.position, radius = 1}[1] local m = s.find_entities_filtered{name = "chemical-plant", position = F.machine.position, radius = 1}[1] rcon.print(helpers.table_to_json({state = FL.port_state(F, pump, m), code = code or "none"}))"#;

/// TS line 402.
pub const UNDERGROUND_10: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid local gr = F.grounds[1] local mid = {x = (gr.a.x + gr.b.x) / 2, y = (gr.a.y + gr.b.y) / 2} mid.x = math.floor(mid.x) + 0.5 s.set_tiles({{name = "grass-1", position = {math.floor(mid.x), math.floor(mid.y)}}}) local foreign = s.create_entity{name = "pipe-to-ground", position = mid, direction = gr.axis == "x" and defines.direction.east or defines.direction.north, force = f} F.verdict, F.sweep = nil, nil local code, why = FL.diagnose(rec, g, true) rcon.print(helpers.table_to_json({placed = foreign ~= nil, code = code or "none", why = why or ""}))"#;

/// TS line 409.
pub const UNDERGROUND_11: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid local gr = F.grounds[1] s.find_entities_filtered{name = F.ground.entity, position = gr.b, radius = 0.4}[1].destroy() F.verdict, F.sweep = nil, nil local c1, w1 = FL.diagnose(rec, g, true) for _, e in pairs(s.find_entities_filtered{name = "pipe-to-ground", position = {(gr.a.x + gr.b.x) / 2, (gr.a.y + gr.b.y) / 2}, radius = 1.2}) do if e.position.x > gr.a.x and e.position.x < gr.b.x then e.destroy() end end F.verdict, F.sweep = nil, nil local c2, w2 = FL.diagnose(rec, g, true) rcon.print(helpers.table_to_json({with_foreign = c1, without = c2, text = w1}))"#;

/// TS line 417.
pub const UNDERGROUND_12: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid local gr = F.grounds[1] table.insert(storage.goals[0].list, g) local ent = s.find_entities_filtered{name = F.ground.entity, position = gr.a, radius = 0.4}[1] G.part_removed(ent) ent.destroy() table.remove(storage.goals[0].list) F.verdict, F.sweep = nil, nil local code, why = FL.diagnose(rec, g, true) rcon.print(helpers.table_to_json({code = code or "none", why = why or ""}))"#;

/// TS line 423.
pub const UNDERGROUND_13: &str = r#"@FL@for y = math.floor(o.y) - 12, math.floor(o.y) + 12 do local x = math.floor(o.x) + 40 + 10 if s.can_place_entity{name = "pipe-to-ground", position = {x + 0.5, y + 0.5}, force = f} then s.create_entity{name = "pipe-to-ground", position = {x + 0.5, y + 0.5}, direction = defines.direction.east, force = f} end end for _, e in pairs(s.find_entities_filtered{name = {"offshore-pump", "chemical-plant", "pipe", "wooden-chest", "inserter"}}) do e.destroy() end storage.test_goals = {fake("u2")} rcon.print(1)"#;

/// TS line 439.
pub const FULGORA_UNDERGROUND_1: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local F = goal.block and goal.block.fluid "#;

/// TS line 444.
pub const FULGORA_UNDERGROUND_2: &str = r#"@GOAL@rcon.print(serpent.line({eei = s.count_entities_filtered{name = "electric-energy-interface"}, poles = s.count_entities_filtered{name = "small-electric-pole"}, block = goal.block ~= nil, search = goal.fluid_search and goal.fluid_search.stage, status = goal.status, job = rec.job and rec.job.describe, tick = game.tick, engineer = rec.entity.position}, {comment = false}))"#;

/// TS line 449.
pub const FULGORA_UNDERGROUND_3: &str = r#"@GOAL@local pump = s.find_entities_filtered{name = F.pump.entity, position = F.pump.position, radius = 1}[1] local m = FL.machine(rec, goal) local n = 0 for _, v in pairs(F.units) do n = n + 1 end local pairs_ok = true for _, gr in ipairs(F.grounds or {}) do local a = s.find_entities_filtered{name = F.ground.entity, position = gr.a, radius = 0.4}[1] local c = s.find_entities_filtered{name = F.ground.entity, position = gr.b, radius = 0.4}[1] local ma, mc for _, k in ipairs(a.get_fluid_box_pipe_connections(1)) do if k.connection_type == "underground" then ma = k.target end end for _, k in ipairs(c.get_fluid_box_pipe_connections(1)) do if k.connection_type == "underground" then mc = k.target end end if ma ~= c or mc ~= a then pairs_ok = false end end rcon.print(helpers.table_to_json({state = FL.port_state(F, pump, m), grounds = #(F.grounds or {}), pairs_ok = pairs_ok, bound = n, parts = 2 + #F.pipes + 2 + 2 * #(F.grounds or {}) + (F.pole and 1 or 0) + #(F.line or {}), gr = F.grounds and F.grounds[1], made = m.products_finished}))"#;

/// TS line 459.
pub const FULGORA_UNDERGROUND_4: &str = r#"@GOAL@rcon.print(helpers.table_to_json({code = goal.fluid_diag and goal.fluid_diag.code or "none", problem = goal.fluid_problem or ""}))"#;

/// TS line 461.
pub const FULGORA_UNDERGROUND_5: &str = r#"@GOAL@local gr = F.grounds[1] local mid = {x = math.floor((gr.a.x + gr.b.x) / 2) + 0.5, y = math.floor((gr.a.y + gr.b.y) / 2) + 0.5} local LAND = s.get_tile(rec.entity.position).name s.set_tiles({{name = LAND, position = {math.floor(mid.x), math.floor(mid.y)}}}) storage.test_foreign = (function() local e = s.create_entity{name = "pipe-to-ground", position = mid, direction = gr.axis == "x" and defines.direction.east or defines.direction.north, force = f} e.destructible = false return e.unit_number end)() rcon.print(1)"#;

/// TS line 472.
pub const FULGORA_UNDERGROUND_8: &str = r#"@GOAL@for _, e in pairs(s.find_entities_filtered{name = "pipe-to-ground", force = f}) do if e.unit_number == storage.test_foreign then e.destroy() end end rcon.print(1)"#;

/// TS line 480.
pub const FULGORA_UNDERGROUND_10: &str =
    r#"@GOAL@rcon.print(s.count_entities_filtered{name = F.ground.entity, force = f})"#;

/// TS line 481.
pub const FULGORA_UNDERGROUND_11: &str = r#"@GOAL@s.find_entities_filtered{name = F.ground.entity, position = F.grounds[1].b, radius = 0.4}[1].destroy() rcon.print(1)"#;

/// TS line 485.
pub const FULGORA_UNDERGROUND_13: &str =
    r#"@GOAL@rcon.print(s.count_entities_filtered{name = F.ground.entity, force = f})"#;

/// TS line 491.
pub const FULGORA_UNDERGROUND_15: &str = r#"@GOAL@local ent = s.find_entities_filtered{name = F.ground.entity, position = F.grounds[1].a, radius = 0.4}[1] G.part_removed(ent) ent.destroy() goal.evaluated = nil rcon.print(1)"#;

/// TS line 502.
pub const FULGORA_UNDERGROUND_20: &str = r#"@GOAL@rcon.print(s.count_entities_filtered{name = F.ground.entity, position = F.grounds[1].a, radius = 0.4})"#;

/// TS line 510.
pub const DESYNC_1: &str = r#"@FL@storage.test_home = {x = math.floor(o.x) + 40.5, y = math.floor(o.y) + 0.5} @e2@for _, r in ipairs({"chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "wooden-chest", "sulfur"}) do f.recipes[r].enabled = true end storage.test_goals = {fake("d1")} rcon.print(1)"#;

/// TS line 512.
pub const DESYNC_2: &str = r#"local function trace(g, from, n) local out = {} local av = function() return {} end for i = 1, n do FL.clock = from + i local b = FL.step(rec, g, home, av, C) local S = g.fluid_search local cn, pn = 0, 0 if S and S.memo then for _ in pairs(S.memo.can) do cn = cn + 1 end for _ in pairs(S.memo.pipe) do pn = pn + 1 end end if b then g.block = b out[#out + 1] = "done" break end out[#out + 1] = S and table.concat({S.stage, S.phase, S.pi, S.ci, S.ai, S.routes, S.tried, math.floor(S.work * 100), S.att and S.att.R.seen or 0, S.att and S.att.R.cc or 0, cn, pn}, ",") or "gone" end return out end "#;

/// TS line 516.
pub const DESYNC_3: &str = r#"@FL@local g = storage.test_goals[1] local av = function() return {} end local n = 0 for i = 1, 4000 do FL.clock = 100 + i FL.step(rec, g, home, av, C) n = i local S = g.fluid_search if S and S.phase == 2 and S.att then break end end local S = g.fluid_search rcon.print(S and (S.stage .. "," .. S.phase .. "," .. n) or "none")"#;

/// TS line 524.
pub const DESYNC_4: &str = r#"@FL@@TRACE@local t = trace(storage.test_goals[1], 50000, 120) rcon.print(helpers.table_to_json(t))"#;

/// TS line 543.
pub const GC_MODE_1: &str = r#"__ai-engineer-nayfall__ local U for k, v in pairs(package.loaded) do if k:find("scripts.util") then U = v end end rcon.print(helpers.table_to_json({ok = U.gc and U.gc.ok, result = U.gc and U.gc.result}))"#;

/// TS line 553.
pub const OFFSETS_DESYNC_1: &str = r#"@FL@local out = {} for _, m in ipairs({"oil-refinery", "chemical-plant"}) do for _, d in ipairs({{0, 1, 2, 3}, {0, 2}}) do FL.drop_runtime() local t = FL.offsets_total(m, d, 18) FL.drop_runtime() out[#out + 1] = {m = m, d = table.concat(d, ""), t = t, n = FL.offsets_calls(m, d, 18)} end end rcon.print(helpers.table_to_json(out))"#;

/// TS line 557.
pub const OFFSETS_DESYNC_2: &str = r#"@FL@@POND@for _, r in ipairs({"plastic-bar", "oil-refinery", "advanced-oil-processing", "heavy-oil-cracking", "light-oil-cracking", "pumpjack"}) do f.recipes[r].enabled = true end f.recipes["basic-oil-processing"].enabled = false local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} for k, v in pairs({pumpjack = 1, ["oil-refinery"] = 1, ["chemical-plant"] = 3, ["offshore-pump"] = 3, pipe = 300, ["pipe-to-ground"] = 20, inserter = 12, ["wooden-chest"] = 12, ["small-electric-pole"] = 80}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 567.
pub const OFFSETS_DESYNC_3: &str = r#"@FL@rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.pause_until = game.tick + 100000000 rcon.print(1)"#;

/// TS line 568.
pub const OFFSETS_DESYNC_4: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" and x.status ~= "CANCELLED" then goal = x end end "#;

/// TS line 569.
pub const OFFSETS_DESYNC_5: &str = r#"local function prog() local t = {} for name, v in pairs(storage.offsets or {}) do t[#t + 1] = name .. "=" .. tostring(v) end table.sort(t) return table.concat(t, ";") end "#;

/// TS line 570.
pub const OFFSETS_DESYNC_6: &str = r#"@GOALP@@PROG@local av = function() return {} end local hit = "none" for i = 1, 6000 do FL.clock = 100 + i FL.step(rec, goal, home, av, C) for name, v in pairs(storage.offsets or {}) do local m, d, rch = name:match("^(.-)|(%d*)|(%d+)$") local dirs = {} for c in d:gmatch("%d") do dirs[#dirs + 1] = tonumber(c) end local total = FL.offsets_total(m, dirs, tonumber(rch)) if type(v) == "number" and v >= 6 and v <= total - 6 then hit = name .. " " .. v .. "/" .. total end end if hit ~= "none" then break end end rcon.print(hit)"#;

/// TS line 576.
pub const OFFSETS_DESYNC_7: &str = r#"local function trace(g, from, n) local out = {} local av = function() return {} end for i = 1, n do FL.clock = from + i local b = FL.step(rec, g, home, av, C) local S = g.fluid_search if b then out[#out + 1] = "done" break end out[#out + 1] = S and table.concat({S.stage, tostring(S.row and S.row.k), S.pi or 0, S.ci or 0, S.ai or 0, S.steps or 0, math.floor((S.work or 0) * 100), tostring(S.yielded), prog()}, ",") or "gone" end return out end "#;

/// TS line 582.
pub const OFFSETS_DESYNC_8: &str =
    r#"@GOALP@@PROG@@TRACE@rcon.print(helpers.table_to_json(trace(goal, 50000, 60)))"#;

/// TS line 602.
pub const SLICES_1: &str = r#"@FL@@POND@storage.test_goals = {fake("s1")} rcon.print(1)"#;

/// TS line 604.
pub const SLICES_3: &str = r#"@FL@@BUILD_ALL@F.verdict, F.sweep = nil, nil FL.clock = 1 local c0 = FL.diagnose(rec, g, true) local n = #F.pipes + 4 FL.clock = 2 FL.diagnose(rec, g) local mid = F.sweep and F.sweep.i or -1 pump.destroy() FL.clock = 3 local ok, c1 = pcall(FL.diagnose, rec, g) local seen = {} for t = 4, 8 do FL.clock = t local ok2, c = pcall(FL.diagnose, rec, g) seen[#seen + 1] = ok2 and (c or "none") or "ERROR" end rcon.print(helpers.table_to_json({parts = n, cursor_after_slice = mid, first = c0 or "none", after = ok and (c1 or "none") or "ERROR " .. tostring(c1), later = seen}))"#;

/// TS line 615.
pub const SLICES_4: &str = r#"@FL@local U for k, v in pairs(package.loaded) do if k:match("scripts[./]util$") or k:match("scripts[./]util%.lua$") then U = v end end local g = storage.test_goals[1] local F = g.block.fluid FL.clock = 5000 U.take(24, 5000) local starved = FL.built(rec, g) local code, why, st, pending = FL.diagnose(rec, g, "fresh") local ticks, ans, why2 = 0 for t = 1, 12 do FL.clock = 5000 + t ticks = t ans, why2 = FL.built(rec, g) if ans ~= nil then break end end rcon.print(helpers.table_to_json({starved = starved == nil, pending = pending == true, ticks = ticks, answer = ans == nil and "nil" or tostring(ans), why = why2 or ""}))"#;

/// TS line 627.
pub const BOXES_1: &str = r#"__ai-engineer-nayfall__ local P for k, v in pairs(package.loaded) do if k:match("scripts[./]plan$") or k:match("scripts[./]plan%.lua$") then P = v end end "#;

/// TS line 628.
pub const BOXES_2: &str = r#"@PLAN@local boxes = {{kind = "output", index = 1}, {kind = "input", index = 2}, {kind = "output", index = 3}, {kind = "input", index = 4}} local b = P.bind_boxes(boxes, {inputs = {"a", "b"}, outputs = {"x", "y"}, in_list = {{name = "a", index = 2}, {name = "b", index = 1}}, out_list = {{name = "x", index = 2}, {name = "y"}}}) rcon.print(helpers.table_to_json({a = b and b.inputs.a, b = b and b.inputs.b, x = b and b.outputs.x, y = b and b.outputs.y}))"#;

/// TS line 633.
pub const BOXES_3: &str = r#"@PLAN@local s = game.surfaces[1] local f = game.forces.player local o = storage.engineers[0].entity.position for _, x in pairs(s.find_entities_filtered{area = {{o.x + 20, o.y - 40}, {o.x + 80, o.y + 40}}}) do if x.type ~= "character" then x.destroy() end end local checked, bad, explicit, at = 0, {}, 0, 0 local names = {} for rname in pairs(prototypes.recipe) do names[#names + 1] = rname end table.sort(names) for _, mname in ipairs({"oil-refinery", "chemical-plant"}) do local proto = prototypes.entity[mname] for _, rname in ipairs(names) do local r = prototypes.recipe[rname] local okc = false for _, c in ipairs(r.categories or {}) do if proto.crafting_categories[c] then okc = true end end local fl = okc and P.recipe_fluids(r) if fl and #fl.inputs > 0 then local bound = P.bind_boxes(P.proto_boxes(proto), fl) if bound then at = at + 1 for _, i in ipairs(fl.in_list) do if i.index then explicit = explicit + 1 end end local m = s.create_entity{name = mname, position = {o.x + 30 + (at % 8) * 8, o.y - 30 + math.floor(at / 8) * 8}, force = f} if m then if pcall(m.set_recipe, rname) then local order = P.live_order(bound) for k, e in ipairs(order) do local okf, filt = pcall(m.get_fluid_filter, k) checked = checked + 1 if not (okf and filt and filt.name == e.name) then bad[#bad + 1] = mname .. ":" .. rname .. ":" .. e.name .. "@" .. k end end if pcall(m.get_fluid_filter, #order + 1) then bad[#bad + 1] = mname .. ":" .. rname .. ": more live boxes than the recipe uses" end end m.destroy() end end end end end rcon.print(helpers.table_to_json({checked = checked, bad = bad, explicit = explicit}))"#;

/// TS line 647.
pub const BOXES_4: &str = r#"@FL@@POND@storage.test_goals = {fake("b1")} rcon.print(1)"#;

/// TS line 649.
pub const BOXES_6: &str = r#"@FL@@BUILD_ALL@local before = FL.port_state(F, pump, m) local pos, dir = m.position, m.direction m.destroy() local m2 = s.create_entity{name = "chemical-plant", position = pos, direction = dir, force = f} m2.set_recipe("sulfur") local okm, errm = pcall(function() m2.mirroring = true end) rcon.print(helpers.table_to_json({before = before, after = FL.port_state(F, pump, m2) or "nil", mirrored = m2.mirroring, err = okm and "" or tostring(errm)}))"#;

/// TS line 660.
pub const NEIGHBOURS_1: &str = r#"@FL@rcon.print(helpers.table_to_json({yes = FL.cats_share({"a", "b"}, {"c", "b"}), no = FL.cats_share({"a"}, {"b"}), none = FL.cats_share({}, {"a"})}))"#;

/// TS line 662.
pub const NEIGHBOURS_2: &str = r#"@FL@storage.test_home = {x = math.floor(o.x) + 40.5, y = math.floor(o.y) + 0.5} @e2@for _, r in ipairs({"chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "wooden-chest", "sulfur"}) do f.recipes[r].enabled = true end rcon.print(1)"#;

/// TS line 664.
pub const NEIGHBOURS_3: &str = r#"@FL@local o2 = {home = home, fluid = "water", pump = "offshore-pump", machine = "chemical-plant", recipe = "sulfur", inserter = "inserter", chest = "wooden-chest", pipe = "pipe", avoid = {}, ground = "pipe-to-ground", reach = FL.ground_reach("pipe-to-ground")} local S = FL.begin(o2) local ctx = {surface = s, force = f} for i = 1, 6000 do FL.advance(S, ctx, 16) if S.stage ~= "shore" and S.stage ~= "pumps" and S.stage ~= "sites" then break end if S.phase == 2 and S.memo and next(S.memo.lanes) then break end end local out = {} for k in pairs(S.memo and S.memo.lanes or {}) do out[#out + 1] = k end rcon.print(helpers.table_to_json({keys = out, phase = S.phase}))"#;

/// TS line 670.
pub const NEIGHBOURS_4: &str = r#"@FL@@POND@storage.test_home = nil rcon.print(1)"#;

/// TS line 671.
pub const NEIGHBOURS_5: &str = r#"@FL@storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} local a, b = fake("n1"), fake("n2") local rec7 = {id = 7, owner = 7, entity = rec.entity} local avoid = function() return G.areas_on(s.name) end local function plan(r, g) for i = 1, 12000 do FL.clock = (FL.clock or 0) + 1 local blk, code, why = FL.step(r, g, home, avoid, C) if blk then g.block = blk return true end if code then return false, code end end end local oka = plan(rec, a) table.insert(storage.goals[0].list, a) G.touch(a) local okb, codeb = plan(rec7, b) local ca = {} for _, k in ipairs(FL.claims(a.block.fluid)) do ca[k] = true end local close = 0 if okb then for _, k in ipairs(FL.claims(b.block.fluid)) do local x, y = k:match("^(-?%d+),(-?%d+)$") x, y = tonumber(x), tonumber(y) for _, v in ipairs({{0, 0}, {1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do if ca[(x + v[1]) .. "," .. (y + v[2])] then close = close + 1 end end end end table.remove(storage.goals[0].list) rcon.print(helpers.table_to_json({a = oka, b = okb or false, code = codeb or "none", close = close, claims = #FL.claims(a.block.fluid)}))"#;

/// TS line 681.
pub const NEIGHBOURS_6: &str = r#"@FL@@POND@storage.test_goals = {fake("m1")} rcon.print(1)"#;

/// TS line 683.
pub const NEIGHBOURS_8: &str = r#"@FL@local b2 = fake("m2") local av = function() return {} end local n = 0 for i = 1, 16000 do FL.clock = 70000 + i FL.step(rec, b2, home, av, C) n = i local S = b2.fluid_search if S and S.pc then break end end @BUILD_ALL@local code for i = 1, 16000 do FL.clock = 80000 + i local blk, c = FL.step(rec, b2, home, av, C) if blk then b2.block = blk break end if c then code = c break end end local near = 0 if b2.block then local F2 = b2.block.fluid for _, p in ipairs(F2.pipes) do near = near + s.count_entities_filtered{area = {{p.x - 1.4, p.y - 1.4}, {p.x + 1.4, p.y + 1.4}}, type = {"pipe", "pipe-to-ground", "offshore-pump", "assembling-machine"}} end end rcon.print(helpers.table_to_json({planned = b2.block ~= nil, code = code or "none", near = near, same = b2.block and b2.block.fluid.pump.position.x == F.pump.position.x and b2.block.fluid.pump.position.y == F.pump.position.y}))"#;

/// TS line 696.
pub const COMBINED_1: &str = r#"local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 40, math.floor(o.y) + 12}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} "#;

/// TS line 699.
pub const COMBINED_2: &str = r#"@FL@@POND@f.recipes["electric-mining-drill"].enabled = true f.recipes["small-electric-pole"].enabled = true @POWER@storage.goals = storage.goals or {} rcon.print(1)"#;

/// TS line 703.
pub const COMBINED_3: &str = r#"@FL@local g = fake("@n@") g.status = "PAUSED" g.kit.pole = "small-electric-pole" storage.test_goals = {g} rcon.print(1)"#;

/// TS line 705.
pub const COMBINED_5: &str = r#"@FL@@BUILD_ALL@storage.goals[@owner@] = storage.goals[@owner@] or {next = 1, list = {}} table.insert(storage.goals[@owner@].list, g) G.touch(g) rcon.print(1)"#;

/// TS line 708.
pub const COMBINED_6: &str = r#"@FL@for _, r in pairs(s.find_entities_filtered{name = "iron-ore", position = o, radius = 230}) do r.destroy() end for x = 0, 11 do for y = 0, 9 do s.create_entity{name = "iron-ore", position = {math.floor(o.x) + 30 + x + 0.5, math.floor(o.y) - 90 + y + 0.5}, amount = 20000} end end storage.sources_seen = nil for k, v in pairs({["burner-mining-drill"] = 20, ["transport-belt"] = 120, ["burner-inserter"] = 40, ["wooden-chest"] = 12, coal = 400}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 711.
pub const COMBINED_7: &str =
    r#"@FL@rcon.print((math.floor(o.x) + 36) .. " " .. (math.floor(o.y) - 85))"#;

/// TS line 716.
pub const COMBINED_8: &str = r#"game.tick_paused = true rcon.print(1)"#;

/// TS line 721.
pub const COMBINED_9: &str = r#"@FL@local O for k, v in pairs(package.loaded) do if k:find("scripts.outpost") then O = v end end local rec7, rec9 = {id = 7, owner = 7, entity = rec.entity}, {id = 9, owner = 9, entity = rec.entity} storage.combo = storage.combo or {fake("c1"), fake("c2"), fake("c3")} for _, g in ipairs(storage.combo) do g.kit.pole = "small-electric-pole" end local recs = {rec, rec7, rec9} local og for _, x in ipairs(storage.goals[0].list) do if x.id == "@outpost@" then og = x end end local lines = {{rec, storage.goals[0].list[1]}} for _, x in ipairs(storage.goals[8].list) do lines[#lines + 1] = {{id = 8, owner = 8, entity = rec.entity}, x} end local avoid = function() return G.areas_on(s.name) end storage.tick_n = storage.tick_n or 0 for i = 1, 25 do storage.tick_n = storage.tick_n + 1 local clock = 200000 + storage.tick_n FL.clock, O.clock = clock, clock local p, pf, po, pd = helpers.create_profiler(), helpers.create_profiler(true), helpers.create_profiler(true), helpers.create_profiler(true) pf.reset() po.reset() pd.reset() pf.stop() po.stop() pd.stop() for k, g in ipairs(storage.combo) do if not g.block and not g.failed then pf.restart() local blk, code = FL.step(recs[k], g, home, avoid, C) pf.stop() if blk then g.block = blk G.touch(g) elseif code then g.failed = code end end end if og and not og.outpost.places and og.status == "ACTIVE" then po.restart() local done, code, why = O.step(rec, og, avoid, C) po.stop() if code then og.status = "BLOCKED" end end pd.restart() for _, l in ipairs(lines) do FL.diagnose(l[1], l[2]) end pd.stop() p.stop() rcon.print({"", "tick ", storage.tick_n, ": ", p, " fluid ", pf, " outpost ", po, " diag ", pd}) end local waiting = 0 for _, g in ipairs(storage.combo) do if not g.block and not g.failed then waiting = waiting + 1 end end rcon.print((waiting == 0 and (og == nil or og.outpost.places or og.status ~= "ACTIVE")) and "all planned" or ("waiting " .. waiting))"#;

/// TS line 738.
pub const COMBINED_10: &str = r#"game.tick_paused = false rcon.print(1)"#;

/// TS line 742.
pub const COMBINED_11: &str = r#"@FL@local n, fails = 0, {} for _, g in ipairs(storage.combo) do if g.block then n = n + 1 elseif g.failed then fails[#fails + 1] = g.failed end end local og for _, x in ipairs(storage.goals[0].list) do if x.id == "@outpost@" then og = x end end rcon.print(helpers.table_to_json({planned = n, failed = fails, outpost = og and (og.outpost.places and "planned" or og.status) or "none", sweeps = (storage.goals[0].list[1].block.fluid.sweeps_checked or 0)}))"#;

/// TS line 759.
pub const ACID_1: &str = r#"@FL@@POND@for _, r in ipairs({"sulfuric-acid", "chemical-plant", "storage-tank"}) do f.recipes[r].enabled = true end local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 36, math.floor(o.y) + 12}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} local function stock(x, y, item, n) local c = s.create_entity{name = "wooden-chest", position = {math.floor(o.x) + x + 0.5, math.floor(o.y) + y + 0.5}, force = "player"} c.insert{name = item, count = n} return c end storage.test_sup = {sulfur = stock(-12, 6, "sulfur", 2000), plate = stock(-12, 9, "iron-plate", 2000)} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} for _, sp in ipairs({{"sulfur", "sulfur", "s1"}, {"plate", "iron-plate", "s2"}}) do local c = storage.test_sup[sp[1]] table.insert(storage.goals[0].list, {id = sp[3], item = sp[2], origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = c.position.x, y = c.position.y}}}}}) end for k, v in pairs({["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 40, inserter = 6, ["wooden-chest"] = 6, ["small-electric-pole"] = 30, ["storage-tank"] = 2}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 776.
pub const ACID_2: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfuric-acid" then goal = x end end local F = goal.block.fluid local pipes = {} for _, p in ipairs(F.pipes) do pipes[#pipes + 1] = p.x .. "," .. p.y end rcon.print(serpent.line({machine = F.machine.position, dir = F.machine.direction, outlet = F.outlet, port = F.port, pipes = pipes, pump = F.pump.position, ins = F.inserter.position, chest = F.chest, pole = F.pole}, {comment = false}))"#;

/// TS line 782.
pub const ACID_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfuric-acid" then goal = x end end local F = goal.block.fluid local function tank_of() return FL.find(s, F.outlet.entity, F.outlet.position, f, F) end "#;

/// TS line 784.
pub const ACID_4: &str = r#"@GOAL@local m = FL.machine(rec, goal) local tank = tank_of() local n, vol = FL.tank_level(tank, "sulfuric-acid") local conns = tank.get_fluid_box_pipe_connections(1) local others = 0 for _, c in ipairs(conns) do if c.target and c.target.valid and c.target ~= m then others = others + 1 end end rcon.print(helpers.table_to_json({tank = tank.name, acid = n, volume = vol, state = FL.outlet_state(F, m, tank), others = others, made = goal.made, units = F.units and F.units[FL.part_key(F.outlet.entity, F.outlet.position)] ~= nil, measured = goal.tasks[#goal.tasks].measured, targets = #F.outlet.targets, fluid = F.outlet.fluid, chest = F.chest ~= nil}))"#;

/// TS line 793.
pub const ACID_5: &str = r#"@GOAL@local t = F.outlet.targets[1] storage.test_pipe = s.create_entity{name = "pipe", position = t, force = f}.unit_number rcon.print(1)"#;

/// TS line 794.
pub const ACID_6: &str = r#"@GOAL@local code, why = FL.diagnose(rec, goal, true) local gain = FL.outlet_gain(rec, goal) rcon.print(helpers.table_to_json({code = code or "none", why = why or "", gain = gain == nil and "nil" or gain}))"#;

/// TS line 798.
pub const ACID_7: &str = r#"@GOAL@for _, e in ipairs(s.find_entities_filtered{name = "pipe", position = F.outlet.targets[1], radius = 0.4}) do e.destroy() end rcon.print(1)"#;

/// TS line 800.
pub const ACID_8: &str = r#"@GOAL@local tank = tank_of() local n = FL.tank_level(tank, "sulfuric-acid") FL.machine(rec, goal).destroy() rec.entity.insert{name = "chemical-plant", count = 1} rcon.print(n)"#;

/// TS line 804.
pub const ACID_10: &str = r#"@GOAL@rcon.print(FL.machine(rec, goal) ~= nil and "back" or "no")"#;

/// TS line 806.
pub const ACID_11: &str = r#"@GOAL@rcon.print((FL.tank_level(tank_of(), "sulfuric-acid")))"#;

/// TS line 810.
pub const ACID_12: &str = r#"@GOAL@local tank = tank_of() local n, vol = FL.tank_level(tank, "sulfuric-acid") tank.insert_fluid{name = "sulfuric-acid", amount = vol - n} rcon.print(1)"#;

/// TS line 814.
pub const ACID_14: &str = r#"@GOAL@rcon.print(helpers.table_to_json({code = goal.fluid_diag and goal.fluid_diag.code or "none", problem = goal.fluid_problem or ""}))"#;

/// TS line 819.
pub const ACID_15: &str = r#"@GOAL@rcon.print((FL.tank_level(tank_of(), "sulfuric-acid")))"#;

/// TS line 822.
pub const ACID_17: &str = r#"@GOAL@tank_of().remove_fluid(1, 5000) rcon.print(1)"#;

/// TS line 826.
pub const ACID_19: &str = r#"@GOAL@rcon.print(goal.fluid_diag and goal.fluid_diag.code or "none")"#;

/// TS line 829.
pub const ACID_20: &str = r#"@GOAL@rcon.print(helpers.table_to_json({acid = FL.outlet_for(goal.block, "sulfuric-acid"), plate = FL.outlet_for(goal.block, "iron-plate")}))"#;

/// TS line 835.
pub const ACID_22: &str = r#"@GOAL@local U for k, v in pairs(package.loaded) do if k:find("scripts.util") and not k:find("test") then U = v end end FL.outlet_gain(rec, goal) local tank = tank_of() local pipe = s.create_entity{name = "pipe", position = F.outlet.targets[1], force = f, raise_built = true} pipe.destroy{raise_destroy = true} tank.insert_fluid{name = "sulfuric-acid", amount = 3000} local g1 = FL.outlet_gain(rec, goal) tank.insert_fluid{name = "sulfuric-acid", amount = 2000} local g2 = FL.outlet_gain(rec, goal) rcon.print(helpers.table_to_json({first = g1 or -1, second = g2 or -1}))"#;

/// TS line 843.
pub const ACID_23: &str = r#"@GOAL@local U for k, v in pairs(package.loaded) do if k:find("scripts.util") and not k:find("test") then U = v end end U.take(1e9, FL.clock) local g, pending = FL.outlet_gain(rec, goal) rcon.print(helpers.table_to_json({gain = g == nil and "nil" or g, pending = pending, kept = goal.outlet_sample ~= nil}))"#;

/// TS line 850.
pub const ACID_25: &str =
    r#"@GOAL@rcon.print(helpers.table_to_json({kept = goal.outlet_sample ~= nil}))"#;

/// TS line 857.
pub const ACID_27: &str = r#"@GOAL@local tank = tank_of() FL.outlet_gain(rec, goal) F.outlet.last = 1234 F.outlet.epoch = nil storage.layout_index[s.name] = {version = 2, boxes = {}, claims = {}, lanes = {}, by_goal = {}} tank.insert_fluid{name = "sulfuric-acid", amount = 500} local g1 = FL.outlet_gain(rec, goal) local ev = s.create_entity{name = "wooden-chest", position = {F.outlet.position.x + 6.5, F.outlet.position.y + 6.5}, force = f} G.outlet_event(ev) ev.destroy() local calls = 0 while not (storage.layout_index[s.name] and storage.layout_index[s.name].version == 3 and not storage.layout_index[s.name].owners) and calls < 200 do calls = calls + 1 G.layout_ready(s.name, true) end local n = 0 for _, list in pairs(storage.layout_index[s.name].outlets) do n = n + #list end rcon.print(helpers.table_to_json({gain = g1 or -1, calls = calls, entries = n, last_is_table = type(F.outlet.last) == "table"}))"#;

/// TS line 868.
pub const ACID_28: &str = r#"@GOAL@FL.outlet_gain(rec, goal) local tank = tank_of() local t = F.outlet.targets[1] local m = FL.machine(rec, goal) local out for _, v in ipairs({{0, -1}, {1, 0}, {0, 1}, {-1, 0}}) do if not out then local ft = s.create_entity{name = "storage-tank", position = {t.x + v[1], t.y + v[2]}, force = f} if ft then out = ft end end end if not out then rcon.print(helpers.table_to_json({placed = false})) return end local bb = out.bounding_box local covers = (math.abs(out.position.x - t.x) > 0.45 or math.abs(out.position.y - t.y) > 0.45) and t.x > bb.left_top.x and t.x < bb.right_bottom.x and t.y > bb.left_top.y and t.y < bb.right_bottom.y F.outlet.dirty = nil G.outlet_event(out) local flagged = F.outlet.dirty == true out.destroy() F.outlet.dirty = nil rcon.print(helpers.table_to_json({placed = true, center_off = covers, flagged = flagged}))"#;

/// TS line 878.
pub const ACID_29: &str = r#"@GOAL@for i = 1, 30 do local g = {id = "bg" .. i, item = "iron-plate", origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {area = {left_top = {x = 300 + i * 4, y = 300}, right_bottom = {x = 302 + i * 4, y = 302}}}} table.insert(storage.goals[0].list, g) G.touch(g, 0) end local far = s.create_entity{name = "wooden-chest", position = {F.outlet.position.x + 60.5, F.outlet.position.y + 60.5}, force = f} local near = s.create_entity{name = "wooden-chest", position = {F.outlet.targets[1].x, F.outlet.targets[1].y}, force = f} F.outlet.dirty = nil local p = helpers.create_profiler() for _ = 1, 300 do G.outlet_event(far) end p.stop() local after_far = F.outlet.dirty == true local pn = helpers.create_profiler() for _ = 1, 300 do G.outlet_event(near) end pn.stop() local after_near = F.outlet.dirty == true far.destroy() near.destroy() rcon.print({"", "BURST ", p, " ", pn}) rcon.print(helpers.table_to_json({after_far = after_far, after_near = after_near}))"#;

/// TS line 892.
pub const ACID_30: &str = r#"@GOAL@local m = FL.machine(rec, goal) local dir = F.machine.direction local pick for _, i in ipairs(FL.box_ids(F.machine.entity)) do for _, c in ipairs(FL.connections(F.machine.entity, i, F.machine.position, dir)) do if not pick and #s.find_entities_filtered{area = {{c.target.x - 0.45, c.target.y - 0.45}, {c.target.x + 0.45, c.target.y + 0.45}}} == 0 then local v = {{0, -1}, {1, 0}, {0, 1}, {-1, 0}} local d = v[c.toward + 1] local ft = s.create_entity{name = "storage-tank", position = {c.target.x + d[1], c.target.y + d[2]}, force = f} if ft then pick = ft end end end end if not pick then rcon.print(helpers.table_to_json({placed = false})) return end m.destroy() local ok, why = FL.safe_part(s, f, goal.block, "part", F.machine.entity, F.machine.position, nil, 1) pick.destroy() rcon.print(helpers.table_to_json({placed = true, ok = ok, why = why or ""}))"#;

/// TS line 914.
pub const FIELD_2: &str = r#"@FL@local gl = storage.goals[0].list[#storage.goals[0].list] rcon.print(serpent.line(gl.trace, {comment = false}):sub(1, 900))"#;

/// TS line 923.
pub const FIELD_3: &str = r#"local stale = s.find_entities_filtered{name = "crude-oil"} for _, x in ipairs(stale) do x.destroy() end s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 40000, force = "neutral"} rcon.print(1)"#;

/// TS line 928.
pub const FIELD_4: &str = r#"local stale = s.find_entities_filtered{name = "crude-oil"} for _, x in ipairs(stale) do x.destroy() end s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 900000, force = "neutral"} rcon.print(1)"#;

/// TS line 933.
pub const FIELD_5: &str = r#"local stale = s.find_entities_filtered{name = "crude-oil"} for _, x in ipairs(stale) do x.destroy() end local well = s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} local jack = s.create_entity{name = "pumpjack", position = well.position, force = "enemy"} rcon.print(1)"#;

/// TS line 938.
pub const FIELD_6: &str = r#"for _, x in ipairs(s.find_entities_filtered{name = "pumpjack"}) do x.destroy() end storage.goals[7] = {next = 2, list = {{id = "g9", item = "iron-plate", origin = "PLAYER", status = "ACTIVE", surface = s.name, tasks = {}, rate = 1, block = {area = {left_top = {x = math.floor(o.x) + 20, y = math.floor(o.y) + 4}, right_bottom = {x = math.floor(o.x) + 40, y = math.floor(o.y) + 24}}}}}} G.touch(storage.goals[7].list[1], 7) rcon.print(1)"#;

/// TS line 943.
pub const FIELD_7: &str = r#"__ai-engineer-nayfall__ storage.goals[7] = nil rcon.print(1)"#;

/// TS line 944.
pub const FIELD_8: &str = r#"@FL@G.migrate() rcon.print(1)"#;

/// TS line 949.
pub const FIELD_9: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "petroleum-gas" and x.status ~= "CANCELLED" then goal = x end end local F = goal.block.fluid "#;

/// TS line 950.
pub const FIELD_10: &str = r#"@GOAL@local pump = FL.find(s, F.pump.entity, F.pump.position, f, F) local m = FL.machine(rec, goal) local tank = FL.find(s, F.outlet.entity, F.outlet.position, f, F) local n, vol = FL.tank_level(tank, "petroleum-gas") local tgt = pump.mining_target rcon.print(helpers.table_to_json({pump = pump.name, on_well = tgt and tgt.name or "none", powered = pump.is_connected_to_electric_network(), machine = m.name, recipe = m.get_recipe().name, gas = n, made = goal.made, measured = goal.tasks[#goal.tasks].measured, rate = F.field.rate or -1, need = F.field.need, pole = F.pump_pole ~= nil}))"#;

/// TS line 958.
pub const FIELD_11: &str =
    r#"@GOAL@s.find_entities_filtered{name = "crude-oil"}[1].amount = 40000 rcon.print(1)"#;

/// TS line 962.
pub const FIELD_13: &str = r#"@GOAL@rcon.print(helpers.table_to_json({low = F.field.low == true, code = goal.fluid_diag and goal.fluid_diag.code or "none", rate = F.field.rate or -1}))"#;

/// TS line 972.
pub const FIELD_REACH_1: &str = r#"s.request_to_generate_chunks({o.x + 240, o.y + 240}, 2) s.force_generate_chunk_requests() local far = s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 240.5, math.floor(o.y) + 240.5}, amount = 300000, force = "neutral"} storage.test_far = far ~= nil rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} "#;

/// TS line 975.
pub const FIELD_REACH_2: &str = r#"@FL@rcon.print(tostring(storage.test_far))"#;

/// TS line 983.
pub const FIELD_REACH_3: &str = r#"@FL@local h = rec.auto and rec.auto.home or o for _, x in ipairs(s.find_entities_filtered{name = "crude-oil"}) do x.destroy() end for gx = 0, 19 do for gy = 0, 19 do s.create_entity{name = "crude-oil", position = {math.floor(h.x) + 4.5 + gx, math.floor(h.y) - 30.5 + gy}, amount = 3000, force = "neutral"} end end rec.auto.pause_until = game.tick + 100000000 rcon.print(s.count_entities_filtered{name = "crude-oil"})"#;

/// TS line 988.
pub const FIELD_REACH_4: &str = r#"(function() for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "petroleum-gas" and x.status == "ACTIVE" then return x end end end)()"#;

/// TS line 996.
pub const FIELD_RINGS_1: &str = r#"storage.test_o = {x = math.floor(o.x), y = math.floor(o.y)} for gx = 0, 8 do for gy = 0, 7 do local well = s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 14.5 + gx * 4, math.floor(o.y) - 30.5 + gy * 4}, amount = 300000, force = "neutral"} if well then s.create_entity{name = "pumpjack", position = well.position, force = "enemy"} end end end s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 40000, force = "neutral"} s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 62.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} "#;

/// TS line 1001.
pub const FIELD_RINGS_2: &str = r#"@FL@rcon.print(s.count_entities_filtered{name = "crude-oil"})"#;

/// TS line 1007.
pub const FIELD_RINGS_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "petroleum-gas" and x.status ~= "CANCELLED" then goal = x end end local F = goal.block.fluid rcon.print(helpers.table_to_json({x = F.field.x, y = F.field.y, ox = storage.test_o.x, oy = storage.test_o.y, pump = F.pump.position.x}))"#;

/// TS line 1017.
pub const PLASTIC_1: &str = r#"@FL@for _, r in ipairs({"plastic-bar", "chemical-plant", "oil-refinery", "basic-oil-processing", "pumpjack", "small-electric-pole", "inserter", "wooden-chest", "pipe"}) do f.recipes[r].enabled = true end for _, x in pairs(s.find_entities_filtered{area = {{o.x + 10, o.y - 40}, {o.x + 90, o.y + 40}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} local c = s.create_entity{name = "wooden-chest", position = {math.floor(o.x) + 14.5, math.floor(o.y) + 20.5}, force = "player"} c.insert{name = "coal", count = 800} storage.test_coal = c storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} table.insert(storage.goals[0].list, {id = "s1", item = "coal", origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = c.position.x, y = c.position.y}}}}}) s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} for k, v in pairs({pumpjack = 1, ["oil-refinery"] = 1, ["chemical-plant"] = 1, pipe = 120, inserter = 8, ["wooden-chest"] = 8, ["small-electric-pole"] = 60}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1034.
pub const PLASTIC_2: &str = r#"@FL@rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.pause_until = game.tick + 100000000 rcon.print(1)"#;

/// TS line 1036.
pub const PLASTIC_4: &str = r#"@FL@for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" then G.touch(x, 0) end end rec.auto.pause_until = nil FL.clock = nil rcon.print(1)"#;

/// TS line 1042.
pub const PLASTIC_5: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" then goal = x end end local b = goal.block local out = {} if b then for i, F in ipairs(FL.fluids(b)) do local m = FL.find(s, F.machine.entity, F.machine.position, f, F) local inv = {} for _, inp in ipairs(F.inputs or {}) do local c = s.find_entities_filtered{type = "container", position = inp.chest, radius = 0.4}[1] inv[#inv + 1] = {item = inp.item, n = c and c.get_item_count(inp.item) or -1} end local pn = 0 for _, p in ipairs(F.pipes) do pn = pn + s.count_entities_filtered{name = "pipe", position = p, radius = 0.4} end out[#out + 1] = {i = i, m = F.machine.entity, at = F.machine.position, stage = F.stage, link_out = F.link_out, pipes = #F.pipes, built_pipes = pn, status = m and m.status, inputs = inv, made = m and m.products_finished} end end local code, why = FL.diagnose(rec, goal, true) local S = goal.fluid_search local ss = S and {stage = S.stage, code = S.code, why = S.why, row = S.row and S.row.k, i = S.i} or false local pl = {} for _, pp in ipairs(FL.places(b, s, f, goal, rec)) do if s.count_entities_filtered{name = prototypes.item[pp[1]].place_result.name, position = pp[2].position, radius = 0.4} == 0 then pl[#pl + 1] = pp[1] .. "@" .. pp[2].position.x .. "," .. pp[2].position.y end end pl.inv = rec.entity.get_item_count("small-electric-pole") .. "p" .. rec.entity.get_item_count("pipe") .. "i" local bt = {FL.built(rec, goal)} bt[2] = bt[2] and tostring(bt[2]):sub(1, 200) or nil rcon.print(serpent.line({stages = out, code = code, why = why, problem = goal.fluid_problem, search = ss, status = goal.status, places = pl, built = bt, diag = goal.fluid_diag, row_fresh = b and b.row_fresh ~= nil, placed = b and b.placed, tasks = (function() local t = {} for _, x in ipairs(goal.tasks) do t[#t + 1] = x.kind .. ":" .. tostring(x.status) end return t end)(), fresh1 = b and b.fluid.fresh, fresh2 = b and b.row and b.row[1].fluid.fresh, held_coal = rec.entity.get_item_count("coal")}, {comment = false}):sub(1, 1800))"#;

/// TS line 1049.
pub const PLASTIC_6: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" then goal = x end end local b = goal.block local Fs = FL.fluids(b) "#;

/// TS line 1050.
pub const PLASTIC_7: &str = r#"@GOAL@local jack = FL.find(s, Fs[1].pump.entity, Fs[1].pump.position, f, Fs[1]) local ref = FL.find(s, Fs[1].machine.entity, Fs[1].machine.position, f, Fs[1]) local plant = FL.find(s, Fs[2].machine.entity, Fs[2].machine.position, f, Fs[2]) local chest = s.find_entities_filtered{type = "container", position = Fs[2].chest, radius = 0.4}[1] local tanks = s.count_entities_filtered{name = "storage-tank"} rcon.print(helpers.table_to_json({stages = #Fs, jack = jack.name, on_well = jack.mining_target and jack.mining_target.name or "none", refinery = ref.name, ref_recipe = ref.get_recipe().name, ref_made = ref.products_finished, plant = plant.name, plant_recipe = plant.get_recipe().name, plant_made = plant.products_finished, plastic = chest.get_item_count("plastic-bar"), tanks = tanks, feed = Fs[2].feed ~= nil, ref_chest_outputs = #b.outputs, made = goal.made, measured = goal.tasks[#goal.tasks].measured, final = Fs[2].final, shared = FL.port_state(Fs[2], ref, plant, Fs[2].feed.live) }))"#;

/// TS line 1061.
pub const PLASTIC_8: &str = r#"@GOAL@rcon.print(helpers.table_to_json({f1 = Fs[1].final == false, f2 = Fs[2].final == true, machines = #FL.machines(rec, goal), name = FL.machines(rec, goal)[1].name}))"#;

/// TS line 1064.
pub const PLASTIC_9: &str = r#"@GOAL@local mine = {} for _, p in ipairs(Fs[2].pipes) do mine[p.x .. "," .. p.y] = true end local made for i = 2, #Fs[2].pipes - 1 do local p = Fs[2].pipes[i] for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do local q = {x = p.x + v[1], y = p.y + v[2]} if not made and not mine[q.x .. "," .. q.y] then made = s.create_entity{name = "pipe", position = q, force = f} end end end storage.test_tap = made and made.valid and {x = made.position.x, y = made.position.y} or false rcon.print(1)"#;

/// TS line 1074.
pub const PLASTIC_12: &str = r#"@GOAL@local made = storage.test_tap local code, why local mined = false for i = 1, 400 do FL.clock = (FL.clock or 0) + 1 code, why = FL.diagnose(rec, goal) if not mined and made then for _, sg in ipairs(FL.slots(goal)) do local sw = sg.block.fluid.sweep if sw and sw.tap then for _, e in ipairs(s.find_entities_filtered{name = "pipe", position = made, radius = 0.4}) do e.destroy() end mined = true end end end if mined and code == "EDGE_SHARED" then break end end FL.clock = nil rcon.print(helpers.table_to_json({made = made ~= false and made ~= nil, mined = mined, code = code or "none", why = why or ""}))"#;

/// TS line 1082.
pub const PLASTIC_13: &str =
    r#"@GOAL@s.find_entities_filtered{name = "crude-oil"}[1].amount = 15000 rcon.print(1)"#;

/// TS line 1086.
pub const PLASTIC_15: &str = r#"@GOAL@rcon.print(helpers.table_to_json({low = Fs[1].field.low == true, problem = goal.fluid_problem or "", n = Fs[1].field.low_n or 0}))"#;

/// TS line 1099.
pub const ADVANCED_OIL_1: &str = r#"@FL@@POND@for _, r in ipairs({"plastic-bar", "oil-refinery", "advanced-oil-processing", "heavy-oil-cracking", "light-oil-cracking", "pumpjack"}) do f.recipes[r].enabled = true end f.recipes["basic-oil-processing"].enabled = false local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} local c = s.create_entity{name = "wooden-chest", position = {math.floor(o.x) + 14.5, math.floor(o.y) + 20.5}, force = "player"} c.insert{name = "coal", count = 800} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} table.insert(storage.goals[0].list, {id = "s1", item = "coal", origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = c.position.x, y = c.position.y}}}}}) s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} for k, v in pairs({pumpjack = 1, ["oil-refinery"] = 1, ["chemical-plant"] = 3, ["offshore-pump"] = 3, pipe = 300, ["pipe-to-ground"] = 20, inserter = 12, ["wooden-chest"] = 12, ["small-electric-pole"] = 80}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1113.
pub const ADVANCED_OIL_2: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" and x.status ~= "CANCELLED" then goal = x end end local b = goal.block local Fs = b and FL.fluids(b) or {} "#;

/// TS line 1115.
pub const ADVANCED_OIL_3: &str = r#"@GOAL@local kinds = {} for _, n in ipairs(goal.fluid.nets) do kinds[#kinds + 1] = n.kind .. ":" .. n.fluid end local st = {goal.fluid.recipe} for _, s2 in ipairs(goal.fluid.stages) do st[#st + 1] = s2.recipe end rcon.print(helpers.table_to_json({stages = st, kinds = kinds, outs = goal.fluid.link_outs, graph = goal.fluid.graph == true}))"#;

/// TS line 1122.
pub const ADVANCED_OIL_4: &str = r#"@FL@rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.pause_until = game.tick + 100000000 rcon.print(1)"#;

/// TS line 1124.
pub const ADVANCED_OIL_6: &str = r#"@FL@for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" then G.touch(x, 0) end end rec.auto.pause_until = nil FL.clock = nil rcon.print(1)"#;

/// TS line 1126.
pub const ADVANCED_OIL_7: &str =
    r#"@GOAL@rcon.print(serpent.line(goal.graph_log, {comment = false}):sub(1, 6000))"#;

/// TS line 1131.
pub const ADVANCED_OIL_8: &str = r#"@GOAL@local out = {} for i, F in ipairs(Fs) do local m = FL.find(s, F.machine.entity, F.machine.position, f, F) out[#out + 1] = {i = i, m = F.machine.entity, net = F.net_only, fluid = F.fluid, pipes = #F.pipes, status = m and m.status, made = m and not F.net_only and m.products_finished or nil} end local gone = {} for i, F in ipairs(Fs) do for _, p in ipairs(F.pipes) do if s.count_entities_filtered{name = "pipe", position = p, radius = 0.4} == 0 and s.count_entities_filtered{name = "pipe-to-ground", position = p, radius = 0.4} == 0 then local ok, why2 = FL.safe_part(s, f, b, "pipe", "pipe", p, nil, i) gone[#gone + 1] = i .. ":" .. p.x .. "," .. p.y .. " safe=" .. tostring(ok) .. " " .. tostring(why2) end end end local pumps = {} for i, F in ipairs(Fs) do if F.own_pump then local near = {} for _, e in ipairs(s.find_entities_filtered{name = "offshore-pump", position = F.pump.position, radius = 3}) do near[#near + 1] = {e.position.x, e.position.y, e.direction, e.unit_number} end pumps[#pumps + 1] = {i = i, planned = F.pump.position, dir = F.pump.direction, unit = F.units[FL.part_key(F.pump.entity, F.pump.position)], near = near} end end local code, why = FL.diagnose(rec, goal, true) rcon.print(serpent.line({pumps = pumps, gone = gone, slots = out, code = code, why = why, problem = goal.fluid_problem, status = goal.status, search = goal.fluid_search and {stage = goal.fluid_search.stage, code = goal.fluid_search.code, why = goal.fluid_search.why, row = goal.fluid_search.row and goal.fluid_search.row.k, ni = goal.fluid_search.row and goal.fluid_search.row.ni, rej = goal.fluid_search.rej, pi = goal.fluid_search.pi, ci = goal.fluid_search.ci, routes = goal.fluid_search.routes, steps = goal.fluid_search.steps, retries = goal.row_retries, problem = goal.fluid_problem, dbg = goal.fluid_search.dbg} or false}, {comment = false}):sub(1, 2400))"#;

/// TS line 1141.
pub const ADVANCED_OIL_9: &str = r#"@GOAL@local rec_of = {} local nets, machines, bad = 0, 0, {} for i, F in ipairs(Fs) do if F.net_only then nets = nets + 1 else machines = machines + 1 local m = FL.find(s, F.machine.entity, F.machine.position, f, F) rec_of[F.recipe] = m and m.products_finished or -1 end end local code, why, structural, _, dslot = FL.diagnose(rec, goal, true) local dfinal = dslot and FL.slots(goal, true)[dslot].block.fluid.final == true local pumps = s.count_entities_filtered{name = "offshore-pump"} rcon.print(helpers.table_to_json({slots = #Fs, nets = nets, machines = machines, made = rec_of, code = code or "none", dfinal = dfinal or false, structural = structural == true, why = why or "", pumps = pumps, measured = goal.tasks[#goal.tasks].measured, final = #FL.machines(rec, goal), tanks = s.count_entities_filtered{name = "storage-tank"}}))"#;

/// TS line 1157.
pub const ADVANCED_OIL_10: &str = r#"@GOAL@local x0, y0, x1, y1 = math.huge, math.huge, -math.huge, -math.huge for _, F in ipairs(Fs) do for _, bx in ipairs({F.pump and {left_top = F.pump.position, right_bottom = F.pump.position} or nil, goal.block.area}) do x0, y0 = math.min(x0, bx.left_top.x), math.min(y0, bx.left_top.y) x1, y1 = math.max(x1, bx.right_bottom.x), math.max(y1, bx.right_bottom.y) end end for _, bx in ipairs(goal.block.boxes or {}) do x0, y0 = math.min(x0, bx.left_top.x), math.min(y0, bx.left_top.y) x1, y1 = math.max(x1, bx.right_bottom.x), math.max(y1, bx.right_bottom.y) end rcon.print(s.count_entities_filtered{name = "offshore-pump", force = f, area = {{x0 - 2, y0 - 2}, {x1 + 2, y1 + 2}}})"#;

/// TS line 1162.
pub const ADVANCED_OIL_11: &str = r#"@FL@local t = {} for _, e in ipairs(s.find_entities_filtered{name = "offshore-pump"}) do t[#t + 1] = (e.position.x - o.x) .. "," .. (e.position.y - o.y) .. "," .. e.force.name end rcon.print(table.concat(t, " "))"#;

/// TS line 1165.
pub const ADVANCED_OIL_12: &str = r#"@GOAL@local ids, out, distinct, n = {}, {}, {}, 0 for i, F in ipairs(Fs) do local p = F.pipes[math.max(1, math.floor(#F.pipes / 2))] local e = s.find_entities_filtered{name = "pipe", position = p, radius = 0.4}[1] local ok, id = pcall(e.get_fluid_segment_id, 1) ids[i] = ok and id or -1 if ids[i] ~= -1 and not distinct[ids[i]] then distinct[ids[i]] = true n = n + 1 end out[#out + 1] = {i = i, net = F.net_only == true, join = F.join == true, stage = F.stage, fluid = F.fluid, id = ids[i]} end rcon.print(helpers.table_to_json({slots = out, distinct = n}))"#;

/// TS line 1178.
pub const ADVANCED_OIL_13: &str = r#"@GOAL@for i, F in ipairs(Fs) do if F.net_only and (F.join == true) == @join@ then rcon.print(i) return end end rcon.print(0)"#;

/// TS line 1182.
pub const ADVANCED_OIL_14: &str = r#"@GOAL@local F = Fs[@idx@] local mine = {} for _, sl in ipairs(Fs) do for _, p in ipairs(sl.pipes) do mine[p.x .. "," .. p.y] = true end end local made for i = 1, #F.pipes do local p = F.pipes[i] for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do local q = {x = p.x + v[1], y = p.y + v[2]} if not made and not mine[q.x .. "," .. q.y] and s.can_place_entity{name = "pipe", position = q, force = f} then made = s.create_entity{name = "pipe", position = q, force = f} end end end storage.test_tap = made and made.valid and {x = made.position.x, y = made.position.y} or false rcon.print(1)"#;

/// TS line 1189.
pub const ADVANCED_OIL_17: &str = r#"@GOAL@local code, why, st, _, k = FL.diagnose(rec, goal, true) for _, e in ipairs(s.find_entities_filtered{name = "pipe", position = storage.test_tap, radius = 0.4}) do e.destroy() end rcon.print(helpers.table_to_json({code = code or "none", why = why or "", slot = k or 0, made = storage.test_tap ~= false}))"#;

/// TS line 1197.
pub const ADVANCED_OIL_20: &str = r#"@GOAL@local code, _, structural = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({code = code or "none", structural = structural == true}))"#;

/// TS line 1202.
pub const ADVANCED_OIL_21: &str =
    r#"@GOAL@rcon.print(s.count_entities_filtered{name = "pipe", force = f})"#;

/// TS line 1203.
pub const ADVANCED_OIL_22: &str = r#"@GOAL@local F = Fs[@repairIdx@] local p = F.pipes[math.max(1, math.floor(#F.pipes / 2))] for _, e in ipairs(s.find_entities_filtered{name = "pipe", position = p, radius = 0.4}) do e.destroy() end goal.evaluated = nil rcon.print(1)"#;

/// TS line 1207.
pub const ADVANCED_OIL_24: &str =
    r#"@GOAL@rcon.print(s.count_entities_filtered{name = "pipe", force = f})"#;

/// TS line 1208.
pub const ADVANCED_OIL_25: &str = r#"@GOAL@local code, _, structural = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({code = code or "none", structural = structural == true}))"#;

/// TS line 1214.
pub const ADVANCED_OIL_27: &str = r#"@GOAL@local plant, chest for _, F in ipairs(Fs) do if not F.net_only and F.final == true then plant = FL.find(s, F.machine.entity, F.machine.position, f, F) chest = s.find_entities_filtered{type = "container", position = F.chest, radius = 0.4}[1] end end local m0 = {} for _, F in ipairs(Fs) do if not F.net_only then m0[F.stage] = FL.find(s, F.machine.entity, F.machine.position, f, F).products_finished end end storage.test_bal = {t0 = game.tick, made0 = plant.products_finished, m0 = m0, samples = 0, full = {}, starved = {}, names = {}, chest0 = chest.get_item_count("plastic-bar")} rcon.print(1)"#;

/// TS line 1222.
pub const ADVANCED_OIL_29: &str = r#"@GOAL@local B = storage.test_bal local plant, chest B.samples = B.samples + 1 for _, F in ipairs(Fs) do if not F.net_only then local m = FL.find(s, F.machine.entity, F.machine.position, f, F) if m then local nm = F.stage .. ":" .. tostring((storage.test_sn or (function() local t = {} for k, v in pairs(defines.entity_status) do t[v] = k end storage.test_sn = t return t end)())[m.status]) B.names[nm] = (B.names[nm] or 0) + 1 end if m then B.made = B.made or {} B.made[F.stage] = m.products_finished end if m and m.status == defines.entity_status.full_output then B.full[F.stage] = (B.full[F.stage] or 0) + 1 end if m then for _, n in ipairs({"fluid_ingredient_shortage", "no_input_fluid", "low_input_fluid", "item_ingredient_shortage", "no_ingredients", "no_fuel"}) do if defines.entity_status[n] and m.status == defines.entity_status[n] then B.starved[F.stage] = (B.starved[F.stage] or 0) + 1 break end end end if F.final == true then plant = m chest = s.find_entities_filtered{type = "container", position = F.chest, radius = 0.4}[1] end end end rcon.print(helpers.table_to_json({dt = game.tick - B.t0, samples = B.samples, full = B.full, names = B.names, m0 = B.m0, made = B.made, crafts = plant.products_finished - B.made0, chest = chest.get_item_count("plastic-bar") - B.chest0}))"#;

/// TS line 1256.
pub const ADVANCED_OIL_31: &str = r#"@GOAL@local F = Fs[@ownerIdx@] local p = F.pipes[math.max(1, math.floor(#F.pipes / 2))] local ent = s.find_entities_filtered{name = "pipe", position = p, radius = 0.4}[1] storage.test_mined = {x = p.x, y = p.y} G.part_removed(ent) ent.destroy() goal.evaluated = nil rcon.print(1)"#;

/// TS line 1261.
pub const ADVANCED_OIL_33: &str = r#"@GOAL@local code, _, structural = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({code = code or "none", structural = structural == true}))"#;

/// TS line 1266.
pub const ADVANCED_OIL_35: &str = r#"@GOAL@rcon.print(s.count_entities_filtered{name = "pipe", position = storage.test_mined, radius = 0.4})"#;

/// TS line 1276.
pub const ADVANCED_OIL_ROW_1: &str = r#"@FL@@POND@for _, r in ipairs({"plastic-bar", "oil-refinery", "advanced-oil-processing", "heavy-oil-cracking", "light-oil-cracking", "pumpjack"}) do f.recipes[r].enabled = true end f.recipes["basic-oil-processing"].enabled = false local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} local c = s.create_entity{name = "steel-chest", position = {math.floor(o.x) + 14.5, math.floor(o.y) + 20.5}, force = "player"} c.insert{name = "coal", count = 2400} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} table.insert(storage.goals[0].list, {id = "s1", item = "coal", origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = c.position.x, y = c.position.y}}}}}) s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 900000, force = "neutral"} for k, v in pairs({pumpjack = 1, ["oil-refinery"] = 2, ["chemical-plant"] = 5, ["offshore-pump"] = 4, pipe = 600, ["pipe-to-ground"] = 40, inserter = 24, ["wooden-chest"] = 24, ["small-electric-pole"] = 160}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1290.
pub const ADVANCED_OIL_ROW_2: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" and x.status ~= "CANCELLED" then goal = x end end local b = goal.block local Fs = b and FL.fluids(b) or {} "#;

/// TS line 1291.
pub const ADVANCED_OIL_ROW_3: &str = r#"@GOAL@local st = {goal.fluid.recipe} for _, s2 in ipairs(goal.fluid.stages) do st[#st + 1] = s2.recipe end local kinds = {} for _, n in ipairs(goal.fluid.nets) do kinds[#kinds + 1] = n.kind end rcon.print(helpers.table_to_json({stages = st, nets = #goal.fluid.nets, kinds = kinds}))"#;

/// TS line 1296.
pub const ADVANCED_OIL_ROW_4: &str = r#"@FL@rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.pause_until = game.tick + 100000000 rcon.print(1)"#;

/// TS line 1298.
pub const ADVANCED_OIL_ROW_6: &str = r#"@FL@for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" then G.touch(x, 0) end end rec.auto.pause_until = nil FL.clock = nil rcon.print(1)"#;

/// TS line 1300.
pub const ADVANCED_OIL_ROW_7: &str = r#"@GOAL@local t = {} for _, e in ipairs(goal.graph_log or {}) do t[#t + 1] = (e.failed and ("FAILED " .. e.failed .. " " .. tostring(e.why):sub(1, 90)) or ("ok " .. e.slot)) .. " | " .. (e.dbg or ""):sub(1, 900) end rcon.print(table.concat(t, " ## "))"#;

/// TS line 1305.
pub const ADVANCED_OIL_ROW_8: &str = r#"@GOAL@local sn = {} for k, v in pairs(defines.entity_status) do sn[v] = k end local out = {} for i, F in ipairs(Fs) do local m = FL.find(s, F.machine.entity, F.machine.position, f, F) local fl = {} if m and not F.net_only then for _, n in ipairs({"crude-oil", "water", "heavy-oil", "light-oil", "petroleum-gas"}) do local c = m.get_fluid_count(n) if c > 0 then fl[#fl + 1] = n:sub(1, 5) .. "=" .. math.floor(c) end end end out[#out + 1] = {i = i, m = F.machine.entity:sub(1, 6), r = F.recipe and F.recipe:sub(1, 8), net = F.net_only, fluid = F.fluid, pipes = #F.pipes, status = m and sn[m.status], fl = table.concat(fl, ","), made = m and not F.net_only and m.products_finished or nil} end local coal = {} for _, F in ipairs(Fs) do for _, inp in ipairs(F.inputs or {}) do local c = s.find_entities_filtered{type = "container", position = inp.chest, radius = 0.4}[1] coal[#coal + 1] = c and c.get_item_count("coal") or -1 end end local code, why = FL.diagnose(rec, goal, true) rcon.print(serpent.line({coal_in_chests = coal, held = rec.entity.get_item_count("coal"), job = rec.job and rec.job.kind, slots = out, code = code, why = why, problem = goal.fluid_problem, status = goal.status}, {comment = false}):sub(1, 3000))"#;

/// TS line 1313.
pub const ADVANCED_OIL_ROW_9: &str = r#"@GOAL@local made, machines, nets, ids, distinct = {}, 0, 0, {}, 0 for i, F in ipairs(Fs) do if F.net_only then nets = nets + 1 else machines = machines + 1 local m = FL.find(s, F.machine.entity, F.machine.position, f, F) made[#made + 1] = m and m.products_finished or -1 end local p = F.pipes[math.max(1, math.floor(#F.pipes / 2))] local e = s.find_entities_filtered{name = "pipe", position = p, radius = 0.4}[1] local ok, id = pcall(e and e.get_fluid_segment_id or function() return nil end, 1) if ok and id and not ids[id] then ids[id] = true distinct = distinct + 1 end end local code, why, structural = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({machines = machines, nets = nets, made = made, distinct = distinct, code = code or "none", structural = structural == true, why = why or "", measured = goal.tasks[#goal.tasks].measured, finals = #FL.machines(rec, goal)}))"#;

/// TS line 1330.
pub const SULFUR_FAR_1: &str = r#"@FL@@POND@for _, r in ipairs({"oil-refinery", "basic-oil-processing", "pumpjack"}) do f.recipes[r].enabled = true end local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = (x >= 72 and x < 82 and y >= -6 and y < 6) and "water" or "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} for k, v in pairs({pumpjack = 1, ["oil-refinery"] = 1, ["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 300, ["pipe-to-ground"] = 20, inserter = 8, ["wooden-chest"] = 8, ["small-electric-pole"] = 80}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1343.
pub const SULFUR_FAR_2: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfur" and x.status ~= "CANCELLED" then goal = x end end local S = goal.fluid_search rcon.print(serpent.line({status = goal.status, problem = goal.fluid_problem, why = S and S.why, search = S and {stage = S.stage, code = S.code, row = S.row and S.row.k, rej = S.rej} or false}, {comment = false}):sub(1, 1800))"#;

/// TS line 1348.
pub const SULFUR_FAR_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfur" and x.status ~= "CANCELLED" then goal = x end end local Fs = FL.fluids(goal.block) local net for _, F in ipairs(Fs) do if F.net_only then net = F end end local pn = #net.pipes local grounds = #(net.grounds or {}) local code, why, structural = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({pipes = pn, grounds = grounds, code = code or "none", structural = structural == true, why = why or "", measured = goal.tasks[#goal.tasks].measured}))"#;

/// TS line 1358.
pub const SULFUR_1: &str = r#"@FL@@POND@for _, r in ipairs({"oil-refinery", "basic-oil-processing", "pumpjack"}) do f.recipes[r].enabled = true end local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} for k, v in pairs({pumpjack = 1, ["oil-refinery"] = 1, ["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 200, ["pipe-to-ground"] = 10, inserter = 8, ["wooden-chest"] = 8, ["small-electric-pole"] = 60}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1370.
pub const SULFUR_2: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfur" and x.status ~= "CANCELLED" then goal = x end end local S = goal.fluid_search rcon.print(serpent.line({status = goal.status, slots = goal.block and #FL.fluids(goal.block) or 0, problem = goal.fluid_problem, retries = goal.row_retries, search = S and {stage = S.stage, code = S.code, why = S.why, row = S.row and S.row.k, ni = S.row and S.row.ni, rej = S.rej, pi = S.pi, ci = S.ci, routes = S.routes, steps = S.steps, work = S.work, dbg = S.dbg} or false}, {comment = false}):sub(1, 2400))"#;

/// TS line 1376.
pub const SULFUR_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfur" and x.status ~= "CANCELLED" then goal = x end end local Fs = FL.fluids(goal.block) local nets, machines, made = 0, 0, 0 for _, F in ipairs(Fs) do if F.net_only then nets = nets + 1 else machines = machines + 1 if F.final == true then made = FL.find(s, F.machine.entity, F.machine.position, f, F).products_finished end end end local code, why, structural = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({nets = nets, machines = machines, made = made, code = code or "none", structural = structural == true, why = why or "", measured = goal.tasks[#goal.tasks].measured}))"#;

/// TS line 1384.
pub const CONCRETE_1: &str = r#"@FL@@POND@for _, r in ipairs({"concrete", "assembling-machine-2"}) do f.recipes[r].enabled = true end local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 36, math.floor(o.y) + 12}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} local function stock(x, y, item, n) local c = s.create_entity{name = "wooden-chest", position = {math.floor(o.x) + x + 0.5, math.floor(o.y) + y + 0.5}, force = "player"} c.insert{name = item, count = n} return c end storage.test_sup = {ore = stock(-12, 6, "iron-ore", 400), brick = stock(-12, 9, "stone-brick", 800)} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} storage.goals[7] = {next = 1, list = {}} local function register(owner, tag) for _, sp in ipairs({{"ore", "iron-ore", "s1"}, {"brick", "stone-brick", "s2"}}) do local c = storage.test_sup[sp[1]] table.insert(storage.goals[owner].list, {id = sp[3] .. tag, item = sp[2], origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = c.position.x, y = c.position.y}}}}}) end end register(7, "x") for k, v in pairs({["assembling-machine-2"] = 1, ["offshore-pump"] = 1, pipe = 40, inserter = 6, ["wooden-chest"] = 6, ["small-electric-pole"] = 30}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1399.
pub const CONCRETE_2: &str = r#"@FL@local c = storage.test_sup for _, sp in ipairs({{"ore", "iron-ore", "s1"}, {"brick", "stone-brick", "s2"}}) do local ch = c[sp[1]] table.insert(storage.goals[0].list, {id = sp[3], item = sp[2], origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = ch.position.x, y = ch.position.y}}}}}) end rcon.print(1)"#;

/// TS line 1410.
pub const CONCRETE_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local F = goal.block and goal.block.fluid local code, why, st, pending = FL.diagnose(rec, goal, true) local parts = {} if F then for _, i in ipairs(F.inputs or {}) do parts[#parts + 1] = s.count_entities_filtered{type = "container", position = i.chest, radius = 0.4} end end local chest_room = F and F.inputs and s.find_entities_filtered{type = "container", position = F.inputs[1].chest, radius = 0.4}[1].get_inventory(defines.inventory.chest).get_insertable_count("iron-ore") local m = FL.machine(rec, goal) local lv = {} for i = 1, 4 do local ok, cs = pcall(m.get_fluid_box_pipe_connections, i) if ok then local l = {} for _, c in ipairs(cs) do l[#l + 1] = {c.target_position, c.connection_type, c.flow_direction} end lv[i] = l end end local dd = {} for _, u in ipairs({26, 27}) do local c = game.get_entity_by_unit_number(u) dd[#dd + 1] = c and (c.name .. "/" .. tostring(c.valid) .. "/" .. c.force.name .. "/" .. c.surface.index .. "/" .. rec.entity.surface.index) or "nil" end rcon.print(serpent.line({dd = dd, dbgsup = storage.dbgsup, supc = storage.test_sup.ore.get_item_count("iron-ore") .. "/" .. storage.test_sup.brick.get_item_count("stone-brick"), e_force = rec.entity.force.name, c_force = storage.test_sup.ore.force.name, dbg = storage.dbgfeed, job = rec.job and rec.job.kind, jobd = rec.job and rec.job.describe, held = rec.entity.get_item_count("iron-ore"), wait = rec.waiting, room = chest_room, supply = F and F.supply, sup = (function() local t = {} for k, v in pairs(G.suppliers(s.name, rec.owner)) do t[k] = #v end return t end)(), owner = rec.owner, box = F and F.box, live = F and F.live, port = F and F.port, mdir = F and F.machine.direction, mpos = F and F.machine.position, live_conns = lv, code = code, why = why, pending = pending, placed = goal.block and goal.block.placed, input_chests = parts, fresh = F and F.fresh, verdict = F and F.verdict and F.verdict.code}, {comment = false}))"#;

/// TS line 1416.
pub const CONCRETE_4: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local F = goal.block.fluid local function chest_at(p) return s.find_entities_filtered{type = "container", position = p, radius = 0.4}[1] end "#;

/// TS line 1418.
pub const CONCRETE_5: &str = r#"@GOAL@local out = chest_at(F.chest) local m = FL.machine(rec, goal) local inp = {} for _, i in ipairs(F.inputs or {}) do inp[#inp + 1] = {item = i.item, in_chest = chest_at(i.chest).get_item_count(i.item)} end rcon.print(helpers.table_to_json({inputs = inp, concrete = out.get_item_count("concrete"), made = m.products_finished, units = F.units and 1 or 0}))"#;

/// TS line 1423.
pub const CONCRETE_6: &str = r#"@GOAL@storage.sup_calls = 0 storage.sup_tick = game.tick local orig = G.suppliers G.suppliers = function(...) storage.sup_calls = storage.sup_calls + 1 return orig(...) end rcon.print(1)"#;

/// TS line 1424.
pub const CONCRETE_7: &str = r#"@GOAL@local function empty(c) c.get_inventory(defines.inventory.chest).clear() end empty(storage.test_sup.ore) empty(storage.test_sup.brick) for _, i in ipairs(F.inputs) do empty(chest_at(i.chest)) end local m = FL.machine(rec, goal) m.get_inventory(defines.inventory.crafter_input).clear() rcon.print(1)"#;

/// TS line 1429.
pub const CONCRETE_9: &str = r#"@GOAL@rcon.print(helpers.table_to_json({code = goal.fluid_diag and goal.fluid_diag.code or "none", problem = goal.fluid_problem or ""}))"#;

/// TS line 1435.
pub const CONCRETE_10: &str = r#"@GOAL@rcon.print(helpers.table_to_json({calls = storage.sup_calls, ticks = game.tick - storage.sup_tick, kept = F.supply and F.supply["iron-ore"] ~= nil}))"#;

/// TS line 1438.
pub const CONCRETE_11: &str = r#"@GOAL@rcon.print(FL.machine(rec, goal).products_finished)"#;

/// TS line 1439.
pub const CONCRETE_12: &str = r#"@GOAL@storage.test_sup.ore.insert{name = "iron-ore", count = 400} storage.test_sup.brick.insert{name = "stone-brick", count = 800} rcon.print(1)"#;

/// TS line 1442.
pub const CONCRETE_13: &str = r#"@GOAL@rcon.print(FL.machine(rec, goal).products_finished)"#;

/// TS line 1446.
pub const CONCRETE_14: &str = r#"@GOAL@rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.pause_until = game.tick + 10000000 local J for k, v in pairs(package.loaded) do if k:find("scripts.jobs") then J = v end end local sup = storage.test_sup.ore local n0 = sup.get_item_count("iron-ore") J.start(rec, "steps", {steps = {{action = "take", item = "iron-ore", count = 10, x = sup.position.x, y = sup.position.y, expect_unit = sup.unit_number + 100000}}}) rcon.print(n0)"#;

/// TS line 1449.
pub const CONCRETE_15: &str =
    r#"__ai-engineer-nayfall__ rcon.print(storage.engineers[0].job == nil and "idle" or "busy")"#;

/// TS line 1450.
pub const CONCRETE_16: &str =
    r#"@GOAL@rcon.print(storage.test_sup.ore.get_item_count("iron-ore"))"#;

/// TS line 1453.
pub const CONCRETE_17: &str = r#"@GOAL@local i1 = F.inputs[1] local old = s.find_entities_filtered{name = i1.inserter.item and prototypes.item[i1.inserter.item].place_result.name, position = i1.inserter.position, radius = 0.4}[1] local dir = old.direction old.destroy() local bi = s.create_entity{name = "burner-inserter", position = i1.inserter.position, direction = dir, force = f} i1.inserter.item = "burner-inserter" FL.bound(F, goal.block.kit, bi) bi.get_fuel_inventory().clear() rec.entity.insert{name = "coal", count = 20} F.verdict, F.sweep, F.fresh = nil, nil, nil local code, why = FL.diagnose(rec, goal, true) rcon.print(tostring(code) .. " " .. tostring(why))"#;

/// TS line 1459.
pub const CONCRETE_18: &str = r#"@GOAL@local code, why = FL.diagnose(rec, goal, true) rcon.print(tostring(code) .. " | " .. tostring(why))"#;

/// TS line 1462.
pub const CONCRETE_19: &str = r#"@GOAL@rec.auto.pause_until = nil rcon.print(1)"#;

/// TS line 1468.
pub const CONCRETE_21: &str = r#"@GOAL@local i1 = F.inputs[1] local bi = s.find_entities_filtered{name = "burner-inserter", position = i1.inserter.position, radius = 0.4}[1] rcon.print(bi and bi.get_fuel_inventory().get_item_count() or 0)"#;

/// TS line 1471.
pub const CONCRETE_22: &str = r#"@GOAL@local i2 = F.inputs[2] local c = chest_at(i2.chest) local inv = c.get_inventory(defines.inventory.chest) inv.clear() inv.insert{name = "wood", count = 1600} storage.sup_before = storage.test_sup.brick.get_item_count("stone-brick") rcon.print(1)"#;

/// TS line 1476.
pub const CONCRETE_24: &str = r#"@GOAL@rcon.print(helpers.table_to_json({code = goal.fluid_diag and goal.fluid_diag.code or "none", problem = goal.fluid_problem or ""}))"#;

/// TS line 1481.
pub const CONCRETE_25: &str = r#"@GOAL@rcon.print(storage.test_sup.brick.get_item_count("stone-brick") .. "|" .. storage.sup_before)"#;

/// TS line 1482.
pub const CONCRETE_26: &str = r#"@GOAL@rcon.print(storage.sup_before)"#;

/// TS line 1483.
pub const CONCRETE_27: &str = r#"game.speed = 1 rcon.print(1)"#;

/// TS line 1508.
pub const FULGORA_REPAIR_1: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local F = goal.block and goal.block.fluid local function pipe_at(p) return s.find_entities_filtered{name = F.pipe, position = p, radius = 0.4}[1] end "#;

/// TS line 1522.
pub const FULGORA_REPAIR_6: &str = r#"@GOAL@rcon.print(helpers.table_to_json({code = goal.fluid_diag and goal.fluid_diag.code or "none", pipes = (function() local n = 0 for _, p in ipairs(F.pipes) do if pipe_at(p) then n = n + 1 end end return n end)(), total = #F.pipes}))"#;

/// TS line 1524.
pub const FULGORA_REPAIR_7: &str = r#"@GOAL@local p = F.pipes[2] local ent = pipe_at(p) G.part_removed(ent) ent.destroy() goal.fluid_diag = {code = "MISSING_PART", text = "stale", structural = true, tick = game.tick} rcon.print(1)"#;

/// TS line 1530.
pub const FULGORA_REPAIR_8: &str = r#"@GOAL@local ent = s.create_entity{name = F.pipe, position = F.pipes[2], force = f} FL.bound(F, goal.block.kit, ent) goal.evaluated = nil rcon.print(1)"#;

/// TS line 1533.
pub const FULGORA_REPAIR_9: &str = r#"@GOAL@local gr = F.grounds[1] local mid = {x = math.floor((gr.a.x + gr.b.x) / 2) + 0.5, y = math.floor((gr.a.y + gr.b.y) / 2) + 0.5} local LAND = s.get_tile(rec.entity.position).name s.set_tiles({{name = LAND, position = {math.floor(mid.x), math.floor(mid.y)}}}) storage.test_foreign = (function() local e = s.create_entity{name = "pipe-to-ground", position = mid, direction = gr.axis == "x" and defines.direction.east or defines.direction.north, force = f} e.destructible = false return e.unit_number end)() pipe_at(F.pipes[3]).destroy() s.find_entities_filtered{name = F.ground.entity, position = gr.b, radius = 0.4}[1].destroy() rcon.print(1)"#;

/// TS line 1541.
pub const FULGORA_REPAIR_10: &str = r#"@GOAL@local gr = F.grounds[1] rcon.print(helpers.table_to_json({pipe = pipe_at(F.pipes[3]) ~= nil, end_back = s.count_entities_filtered{name = F.ground.entity, position = gr.b, radius = 0.4} > 0, code = goal.fluid_diag and goal.fluid_diag.code or "none"}))"#;

/// TS line 1547.
pub const FULGORA_REPAIR_11: &str = r#"@GOAL@for _, e in pairs(s.find_entities_filtered{name = "pipe-to-ground", force = f}) do if e.unit_number == storage.test_foreign then e.destroy() end end rcon.print(1)"#;

/// TS line 1549.
pub const FULGORA_REPAIR_12: &str = r#"@GOAL@local gr = F.grounds[1] rcon.print(helpers.table_to_json({end_back = s.count_entities_filtered{name = F.ground.entity, position = gr.b, radius = 0.4} > 0}))"#;

/// TS line 1552.
pub const FULGORA_REPAIR_13: &str = r#"@GOAL@local p = F.pipes[4] local spot for _, d in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do local q = {x = p.x + d[1], y = p.y + d[2]} local own = false for _, pp in ipairs(F.pipes) do if pp.x == q.x and pp.y == q.y then own = true end end if not own and not spot and s.can_place_entity{name = "pipe", position = q, force = f} then spot = q end end if not spot then rcon.print(helpers.table_to_json({none = true})) return end local fe = s.create_entity{name = "pipe", position = spot, force = f} fe.destructible = false storage.test_foreign2 = fe.unit_number pipe_at(p).destroy() rcon.print(helpers.table_to_json({spot = spot}))"#;

/// TS line 1557.
pub const FULGORA_REPAIR_14: &str =
    r#"@GOAL@rcon.print(helpers.table_to_json({back = pipe_at(F.pipes[4]) ~= nil}))"#;

/// TS line 1559.
pub const FULGORA_REPAIR_15: &str = r#"@GOAL@for _, e in pairs(s.find_entities_filtered{name = "pipe", force = f}) do if e.unit_number == storage.test_foreign2 then e.destroy() end end rcon.print(1)"#;

/// TS line 1561.
pub const FULGORA_REPAIR_16: &str =
    r#"@GOAL@rcon.print(helpers.table_to_json({back = pipe_at(F.pipes[4]) ~= nil}))"#;

/// TS line 1566.
pub const FULGORA_REPAIR_17: &str = r#"@GOAL@rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.pause_until = game.tick + 10000000 rcon.print(1)"#;

/// TS line 1567.
pub const FULGORA_REPAIR_18: &str = r#"@GOAL@local J for k, v in pairs(package.loaded) do if k:find("scripts.jobs") then J = v end end local gr = F.grounds[1] local step for _, pl in ipairs(FL.places(goal.block, s, f, goal, rec)) do local sp = pl[2] if sp.guard and sp.guard.kind == "ground" and sp.position.x == gr.b.x and sp.position.y == gr.b.y then step = {action = "place", item = pl[1], x = sp.position.x, y = sp.position.y, direction = sp.direction, guard = sp.guard} end end if not step then rcon.print("no step") return end J.start(rec, "steps", {steps = {step}}) rcon.print("queued")"#;

/// TS line 1574.
pub const FULGORA_REPAIR_20: &str =
    r#"__ai-engineer-nayfall__ rcon.print(storage.engineers[0].job == nil and "idle" or "busy")"#;

/// TS line 1576.
pub const FULGORA_REPAIR_21: &str = r#"@GOAL@rcon.print(s.count_entities_filtered{name = F.ground.entity, position = @ground@, radius = 0.4})"#;

/// TS line 1577.
pub const FULGORA_REPAIR_22: &str = r#"@GOAL@s.find_entities_filtered{name = F.ground.entity, position = F.grounds[1].b, radius = 0.4}[1].destroy() rcon.print(1)"#;

/// TS line 1580.
pub const FULGORA_REPAIR_23: &str = r#"game.tick_paused = true rcon.print(1)"#;

/// TS line 1582.
pub const FULGORA_REPAIR_24: &str = r#"@GOAL@local gr = F.grounds[1] local mid = {x = math.floor((gr.a.x + gr.b.x) / 2) + 0.5, y = math.floor((gr.a.y + gr.b.y) / 2) + 0.5} local LAND = s.get_tile(rec.entity.position).name s.set_tiles({{name = LAND, position = {math.floor(mid.x), math.floor(mid.y)}}}) storage.test_foreign = (function() local e = s.create_entity{name = "pipe-to-ground", position = mid, direction = gr.axis == "x" and defines.direction.east or defines.direction.north, force = f} e.destructible = false return e.unit_number end)() game.tick_paused = false rcon.print(1)"#;

/// TS line 1587.
pub const FULGORA_REPAIR_25: &str = r#"@GOAL@for _, e in pairs(s.find_entities_filtered{name = "pipe-to-ground", force = f}) do if e.unit_number == storage.test_foreign then e.destroy() end end rcon.print(1)"#;

/// TS line 1592.
pub const FULGORA_REPAIR_26: &str = r#"@GOAL@local a, b = F.pipes[4], F.pipes[5] local ea, eb = pipe_at(a), pipe_at(b) ea.destroy() eb.destroy() local foreign = s.create_entity{name = F.pipe, position = b, force = f} local okb, why = FL.safe_part(s, f, goal.block, "pipe", F.pipe, a) local own = FL.is_ours(F, goal.block.kit, foreign) rcon.print(helpers.table_to_json({safe = okb, why = why or "", ours = own}))"#;

/// TS line 1597.
pub const FULGORA_REPAIR_27: &str = r#"game.speed = 1 rcon.print(1)"#;

/// TS line 1612.
pub const FULGORA_1: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local b = goal.block local F = b.fluid local pump = s.find_entities_filtered{name = F.pump.entity, position = F.pump.position, radius = 1}[1] local m = FL.machine(rec, goal) local units, n = 0, 0 for _, v in pairs(F.units) do n = n + 1 if v ~= 0 then units = units + 1 end end local areas = G.areas_on(s.name) rcon.print(helpers.table_to_json({state = FL.port_state(F, pump, m), bound = n, with_unit = units, parts = 2 + #F.pipes + 2 + (F.pole and 1 or 0) + #(F.line or {}), boxes = #b.boxes, areas = #areas, search = goal.fluid_search == nil, sweeps = F.sweeps_checked or 0, verdict = F.verdict and F.verdict.code or "none", box = F.box}))"#;

/// TS line 1628.
pub const ROW_FULGORA_1: &str = r#"__ai-engineer-nayfall__ storage.engineers[0].entity.insert{name = "chemical-plant", count = 1} rcon.print(1)"#;

/// TS line 1632.
pub const ROW_FULGORA_2: &str = r#"__ai-engineer-nayfall__ rcon.print(game.surfaces[@e1@].count_entities_filtered{name = "chemical-plant"})"#;

/// TS line 1641.
pub const ROW_FULGORA_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local b = goal.block local code, why, st, pend = FL.diagnose(rec, goal, true) local ms = {} for i, sg in ipairs(FL.slots(goal)) do local F = sg.block.fluid local c1, w1 = FL.diagnose(rec, sg, true) ms[#ms + 1] = {i, F.machine.position, c1, w1, FL.machine(rec, sg) ~= nil} end rcon.print(serpent.line({code = code, why = why, pend = pend, placed = b and b.placed, slots = ms, diag = goal.fluid_diag, problem = goal.fluid_problem, st = goal.tasks[#goal.tasks].status, bt = goal.tasks[#goal.tasks - 1].status}, {comment = false}))"#;

/// TS line 1649.
pub const ROW_FULGORA_4: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local b = goal.block local F = b.fluid local ms = FL.machines(rec, goal) local made, states = {}, {} local pump = s.find_entities_filtered{name = F.pump.entity, position = F.pump.position, radius = 1}[1] for i, m in ipairs(ms) do made[i] = m.products_finished end for i, sg in ipairs(FL.slots(goal)) do local SF = sg.block.fluid states[i] = FL.port_state(SF, pump, FL.machine(rec, sg)) end local header = {} for _, sf in ipairs(FL.fluids(b)) do for _, p in ipairs(sf.pipes) do header[#header + 1] = p end end local areas = G.areas_on(s.name) local code = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({machines = #ms, made = made, states = states, rows = #(b.row or {}), cells = #b.cells, outputs = #b.outputs, shared = b.row[1].fluid.units == F.units, sweeps = {F.sweeps_checked or 0, b.row[1].fluid.sweeps_checked or 0}, boxes = #b.boxes, areas = #areas, code = code or "none", pumps = s.count_entities_filtered{name = F.pump.entity}}))"#;

/// TS line 1667.
pub const ROW_OWNERS_1: &str = r#"@FL@@POND@storage.test_goals = {fake("r1")} storage.test_goals[1].fluid.count = 2 rcon.print(1)"#;

/// TS line 1669.
pub const ROW_OWNERS_3: &str = r#"@FL@local b = storage.test_goals[1].block rcon.print(helpers.table_to_json({rows = #(b.row or {}), cells = #b.cells, pipes2 = #b.row[1].fluid.pipes, boxes = #b.boxes}))"#;

/// TS line 1674.
pub const ROW_OWNERS_4: &str = r#"@FL@storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} storage.goals[7] = storage.goals[7] or {next = 1, list = {}} local a, b = fake("o1"), fake("o2") a.fluid.count, b.fluid.count = 2, 2 local rec7 = {id = 7, owner = 7, entity = rec.entity} local avoid = function() return G.areas_on(s.name) end local done, why, both = {}, {}, 0 local pairs_ = {{a, rec, 0}, {b, rec7, 7}} for i = 1, 20000 do FL.clock = (FL.clock or 0) + 1 if a.fluid_search and b.fluid_search then both = both + 1 end for k, pr in ipairs(pairs_) do local g, r, owner = pr[1], pr[2], pr[3] if not done[k] then local blk, code, w2 = FL.step(r, g, home, avoid, C) if blk then g.block = blk done[k] = true table.insert(storage.goals[owner].list, g) G.touch(g) elseif code then done[k], why[k] = true, code .. ": " .. tostring(w2) end end end if done[1] and done[2] then break end end local oka, okb = done[1] and a.block ~= nil, done[2] and b.block ~= nil local function tiles(g) local out = {} for _, F in ipairs(FL.fluids(g.block)) do for _, k in ipairs(FL.claims(F)) do out[k] = true end end return out end local close, same = 0, 0 if oka and okb then local ta, tb = tiles(a), tiles(b) for k in pairs(tb) do local x, y = k:match("^(-?%d+),(-?%d+)$") x, y = tonumber(x), tonumber(y) if ta[k] then same = same + 1 end for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do if ta[(x + v[1]) .. "," .. (y + v[2])] then close = close + 1 end end end end local retried = (a.row_retries or 0) + (b.row_retries or 0) table.remove(storage.goals[0].list) table.remove(storage.goals[7].list) rcon.print(helpers.table_to_json({a = oka, b = okb, why = tostring(why[1]) .. " | " .. tostring(why[2]), both = both, rows_a = oka and #a.block.row or 0, rows_b = okb and #b.block.row or 0, close = close, same = same, pumps_apart = oka and okb and (a.block.fluid.pump.position.x ~= b.block.fluid.pump.position.x or a.block.fluid.pump.position.y ~= b.block.fluid.pump.position.y) or false}))"#;

/// TS line 1695.
pub const ROW_OWNERS_5: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local F1 = b.fluid local L = {machine = b.row[1].fluid.machine, inserter = b.row[1].fluid.inserter, chest = b.row[1].fluid.chest, pipes = {}, box = F1.box, live = F1.live, port = b.row[1].fluid.port, area = b.row[1].area, grounds = {{a = {x = math.floor(F1.pump.position.x) + 30.5, y = math.floor(F1.pump.position.y) + 0.5}, b = {x = math.floor(F1.pump.position.x) + 36.5, y = math.floor(F1.pump.position.y) + 0.5}, dir_a = 3, dir_b = 1, axis = "x", line = math.floor(F1.pump.position.y), lo = math.floor(F1.pump.position.x) + 30, hi = math.floor(F1.pump.position.x) + 36, cat = "c", cats = {"c"}}}} local o = {ground = "pipe-to-ground", ground_item = "pipe-to-ground", machine = F1.machine.entity, pump = F1.pump.entity} F1.ground = nil local sb = FL.slot_block(g, L, b, o, 2) local ok, err = pcall(function() b.row[1] = sb local pl = FL.places(b, s, f, g, rec) local parts = FL.diagnose(rec, g, true) return #pl end) rcon.print(helpers.table_to_json({entity = sb.fluid.ground and sb.fluid.ground.entity, first = F1.ground == nil, ok = ok, err = (not ok) and tostring(err) or ""}))"#;

/// TS line 1703.
pub const ROW_OWNERS_6: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local gr = b.row[1].fluid.grounds[1] local name = "pipe-to-ground" local tp = FL.connections(name, FL.box_ids(name)[1], gr.a, gr.dir_a)[1].target local ok1 = FL.safe_part(s, f, b, "ground", name, gr.a, 1, 2) local fp = s.create_entity{name = "pipe", position = tp, force = f} local ok2, why2 = FL.safe_part(s, f, b, "ground", name, gr.a, 1, 2) fp.destroy() local ok3 = FL.safe_part(s, f, b, "ground", name, gr.a, 1, 2) rcon.print(helpers.table_to_json({ok1 = ok1, ok2 = ok2, why = why2 or "", ok3 = ok3}))"#;

/// TS line 1708.
pub const ROW_OWNERS_7: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local gr = b.row[1].fluid.grounds[1] local fp = s.create_entity{name = "pipe", position = gr.a, force = f} local ok, why = FL.safe_part(s, f, b, "ground", "pipe-to-ground", gr.a, 1, 2) fp.destroy() rcon.print(helpers.table_to_json({ok = ok, why = why or ""}))"#;

/// TS line 1714.
pub const ROW_OWNERS_8: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local F2 = b.row[1].fluid local gr = F2.grounds[1] local name = "pipe-to-ground" local ea = s.create_entity{name = name, position = gr.a, direction = FL.dir(gr.dir_a), force = f} local eb = s.create_entity{name = name, position = gr.b, direction = FL.dir(gr.dir_b), force = f} local r1 = FL.restored(b, ea) local unbound_a = F2.units[FL.part_key(name, gr.a)] == ea.unit_number FL.bound(F2, b.kit, eb) local r2 = FL.restored(b, ea) local bound_a = F2.units[FL.part_key(name, gr.a)] == ea.unit_number eb.destroy() ea.destroy() F2.units[FL.part_key(name, gr.a)] = nil F2.units[FL.part_key(name, gr.b)] = nil rcon.print(helpers.table_to_json({r1 = r1, unbound_a = unbound_a, r2 = r2, bound_a = bound_a}))"#;

/// TS line 1721.
pub const ROW_OWNERS_9: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local gr = b.row[1].fluid.grounds[1] local ok1 = FL.safe_part(s, f, b, "ground", "pipe-to-ground", gr.a, 1, 2) local fe = s.create_entity{name = "pipe-to-ground", position = gr.b, direction = defines.direction.east, force = f} local ok2, why2 = FL.safe_part(s, f, b, "ground", "pipe-to-ground", gr.a, 1, 2) rcon.print(helpers.table_to_json({before = ok1, after = ok2, why = why2 or "", made = fe ~= nil, at = gr.b, mate_units = b.row[1].fluid.units ~= nil}))"#;

/// TS line 1730.
pub const ROW_NAUVIS_1: &str = r#"@FL@@POND@for _, r in ipairs({"concrete", "assembling-machine-2"}) do f.recipes[r].enabled = true end local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 36, math.floor(o.y) + 12}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} local function stock(x, y, item, n) local c = s.create_entity{name = "wooden-chest", position = {math.floor(o.x) + x + 0.5, math.floor(o.y) + y + 0.5}, force = "player"} c.insert{name = item, count = n} return c end storage.test_sup = {ore = stock(-12, 6, "iron-ore", 400), brick = stock(-12, 9, "stone-brick", 800)} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} for _, sp in ipairs({{"ore", "iron-ore", "s1"}, {"brick", "stone-brick", "s2"}}) do local c = storage.test_sup[sp[1]] table.insert(storage.goals[0].list, {id = sp[3], item = sp[2], origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = c.position.x, y = c.position.y}}}}}) end for k, v in pairs({["assembling-machine-2"] = 2, ["offshore-pump"] = 1, pipe = 60, inserter = 6, ["wooden-chest"] = 6, ["small-electric-pole"] = 30}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1745.
pub const ROW_NAUVIS_2: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local near = {x0 = -2000, y0 = -2000, x1 = 2000, y1 = 2000} local a, b = {}, {} for _, k in ipairs(G.fluid_claims(s.name, nil, near)) do a[k] = true end for _, k in ipairs(G.fluid_claims(s.name)) do b[k] = true end local same = true for k in pairs(a) do if not b[k] then same = false end end for k in pairs(b) do if not a[k] then same = false end end rcon.print(helpers.table_to_json({rev = G.layout_rev(s.name), same = same, n = #G.fluid_claims(s.name)}))"#;

/// TS line 1749.
pub const ROW_NAUVIS_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local b = goal.block local F = b.fluid local F2 = b.row[1].fluid local function made() local out = {} for i, m in ipairs(FL.machines(rec, goal)) do out[i] = m.products_finished end return out end local function pipe_at(p) return s.find_entities_filtered{name = "pipe", position = p, radius = 0.4, force = f}[1] end local function diag() for _, sf in ipairs(FL.fluids(b)) do sf.sweep, sf.fresh, sf.verdict = nil, nil, nil end b.row_fresh = nil return FL.diagnose(rec, goal, true) end "#;

/// TS line 1753.
pub const ROW_NAUVIS_4: &str =
    r#"@GOAL@rcon.print(helpers.table_to_json({made = made(), slots = #FL.slots(goal)}))"#;

/// TS line 1757.
pub const ROW_NAUVIS_5: &str = r#"@GOAL@rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.pause_until = game.tick + 10000000 rcon.print(1)"#;

/// TS line 1759.
pub const ROW_NAUVIS_6: &str = r#"@GOAL@local p = F2.pipes[1] pipe_at(p).destroy() local code, why, st = diag() rcon.print(helpers.table_to_json({code = code, why = why, structural = st, at = p}))"#;

/// TS line 1763.
pub const ROW_NAUVIS_7: &str = r#"@GOAL@rec.auto.pause_until = nil rcon.print(1)"#;

/// TS line 1767.
pub const ROW_NAUVIS_9: &str = r#"@GOAL@rcon.print(pipe_at(F2.pipes[1]) and 1 or 0)"#;

/// TS line 1770.
pub const ROW_NAUVIS_10: &str =
    r#"@GOAL@rec.auto.pause_until = game.tick + 10000000 rcon.print(1)"#;

/// TS line 1771.
pub const ROW_NAUVIS_11: &str = r#"@GOAL@for _, p in ipairs(F2.pipes) do local ent = pipe_at(p) if ent then G.part_removed(ent) ent.destroy() end end goal.evaluated = nil FL.machine(rec, FL.slots(goal)[2]).clear_fluid_inside() local code, why, st = diag() local before = made() rcon.print(helpers.table_to_json({code = code, why = why, structural = st, before = before}))"#;

/// TS line 1775.
pub const ROW_NAUVIS_12: &str = r#"@GOAL@rec.auto.pause_until = nil rcon.print(1)"#;

/// TS line 1780.
pub const ROW_NAUVIS_14: &str = r#"@GOAL@rcon.print(helpers.table_to_json({made = made(), back = (function() for _, p in ipairs(F2.pipes) do if pipe_at(p) then return true end end return false end)()}))"#;

/// TS line 1788.
pub const ROW_NAUVIS_15: &str = r#"@GOAL@s.find_entities_filtered{type = "container", position = F.inputs[1].chest, radius = 0.4}[1].get_inventory(defines.inventory.chest).clear() rcon.print(1)"#;

/// TS line 1792.
pub const ROW_NAUVIS_17: &str = r#"@GOAL@local c = s.find_entities_filtered{type = "container", position = F.inputs[1].chest, radius = 0.4}[1] rcon.print(helpers.table_to_json({n = c.get_inventory(defines.inventory.chest).get_item_count(F.inputs[1].item), code = goal.fluid_diag and goal.fluid_diag.code or "none", slot = goal.fluid_diag and goal.fluid_diag.slot or 0}))"#;

/// TS line 1798.
pub const ROW_NAUVIS_18: &str = r#"@GOAL@local mine = {} for _, sf in ipairs(FL.fluids(b)) do for _, k in ipairs(FL.claims(sf)) do mine[k] = true end end local idx, spot for i, p in ipairs(F2.pipes) do for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do local q = {x = p.x + v[1], y = p.y + v[2]} local k = math.floor(q.x) .. "," .. math.floor(q.y) if not spot and not mine[k] and s.can_place_entity{name = "pipe", position = q, force = f} then idx, spot = i, q end end end s.create_entity{name = "pipe", position = spot, force = f} rcon.print(helpers.table_to_json({idx = idx, spot = spot, pipes = F2.pipes}))"#;

/// TS line 1807.
pub const ROW_NAUVIS_19: &str = r#"@GOAL@s.create_entity{name = "pipe", position = {x = @e2@, y = @e3@}, force = f} rcon.print(1)"#;

/// TS line 1811.
pub const ROW_NAUVIS_20: &str = r#"@GOAL@local bound = {} for i, p in ipairs(F2.pipes) do local ent = pipe_at(p) bound[i] = ent ~= nil and F2.units[FL.part_key("pipe", p)] == ent.unit_number end local code1 = diag() s.find_entities_filtered{name = "pipe", position = {x = @e2@, y = @e3@}, radius = 0.4, force = f}[1].destroy() rcon.print(helpers.table_to_json({bound = bound, code1 = code1 or "none"}))"#;

/// TS line 1815.
pub const ROW_NAUVIS_21: &str = r#"@GOAL@for i = @e2@, #F2.pipes do local ent = pipe_at(F2.pipes[i]) if ent then ent.destroy() end end rcon.print(1)"#;

/// TS line 1817.
pub const ROW_NAUVIS_22: &str = r#"@GOAL@local all = true for i, p in ipairs(F2.pipes) do local ent = pipe_at(p) if not (ent and F2.units[FL.part_key("pipe", p)] == ent.unit_number) then all = false end end local code2, why2 = diag() rcon.print(helpers.table_to_json({all = all, code2 = code2 or "none", why2 = why2 or ""}))"#;

/// TS line 1825.
pub const ROW_NAUVIS_24: &str = r#"@GOAL@rcon.print(helpers.table_to_json({made = made()}))"#;

/// TS line 1829.
pub const ROW_NAUVIS_25: &str = r#"@GOAL@local name, pos, dir = F2.machine.entity, F2.machine.position, F2.machine.direction FL.machine(rec, FL.slots(goal)[2]).destroy() local other for _, i in ipairs(FL.box_ids(name)) do if i ~= F2.box and not other then other = i end end local tp = FL.connections(name, other, pos, dir)[1].target local foreign = s.create_entity{name = "pipe", position = tp, force = f} local m_ok = FL.safe_part(s, f, b, "part", name, pos, nil, 2) foreign.destroy() local m_ok2 = FL.safe_part(s, f, b, "part", name, pos, nil, 2) local pn, pp, pd = F.pump.entity, F.pump.position, F.pump.direction s.find_entities_filtered{name = pn, position = pp, radius = 1}[1].destroy() local pt = FL.connections(pn, 1, pp, pd)[1].target local ours = pipe_at(pt) if ours then ours.destroy() end local pf = s.create_entity{name = "pipe", position = pt, force = f} local p_ok = FL.safe_part(s, f, b, "part", pn, pp, nil, 1) pf.destroy() local p_ok2 = FL.safe_part(s, f, b, "part", pn, pp, nil, 1) rcon.print(helpers.table_to_json({m_ok = m_ok, m_ok2 = m_ok2, p_ok = p_ok, p_ok2 = p_ok2}))"#;

/// TS line 1838.
pub const ROW_NAUVIS_26: &str = r#"game.speed = 1 rcon.print(1)"#;

/// TS line 1839.
pub const ROW_NAUVIS_27: &str = r#"@FL@rcon.print(G.layout_rev(s.name))"#;

/// TS line 1841.
pub const ROW_NAUVIS_28: &str = r#"@FL@rcon.print(G.layout_rev(s.name))"#;

/// TS line 1848.
pub const INSERTER_RATE_1: &str = r#"@FL@@POND@local x0, y0 = math.floor(o.x) + 20, math.floor(o.y) + 28 local eei = s.create_entity{name = "electric-energy-interface", position = {x0 + 5, y0 + 2}, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {x0 + 3.5, y0 + 2.5}, force = f} storage.test_rows = {} for i, name in ipairs({"inserter", "fast-inserter"}) do local y = y0 + (i - 1) * 4 local a = s.create_entity{name = "wooden-chest", position = {x0 + 0.5, y + 0.5}, force = f} a.insert{name = "iron-plate", count = 1500} s.create_entity{name = name, position = {x0 + 1.5, y + 0.5}, direction = defines.direction.west, force = f} local c = s.create_entity{name = "wooden-chest", position = {x0 + 2.5, y + 0.5}, force = f} storage.test_rows[i] = c end rcon.print(1)"#;

/// TS line 1853.
pub const INSERTER_RATE_2: &str = r#"@FL@rcon.print(helpers.table_to_json({basic = G.inserter_rate("inserter", f), fast = G.inserter_rate("fast-inserter", f)}))"#;

/// TS line 1855.
pub const INSERTER_RATE_3: &str = r#"@FL@rcon.print(helpers.table_to_json({basic = storage.test_rows[1].get_item_count("iron-plate"), fast = storage.test_rows[2].get_item_count("iron-plate"), tick = game.tick}))"#;

/// TS line 1864.
pub const INSERTER_RATE_6: &str = r#"game.speed = 1 rcon.print(1)"#;

/// TS line 1866.
pub const INSERTER_RATE_7: &str = r#"@FL@local t = game.tick rcon.print(helpers.table_to_json({basic = storage.test_rows[1].get_item_count("iron-plate"), fast = storage.test_rows[2].get_item_count("iron-plate"), tick = t}))"#;

/// TS line 1882.
pub const ROW_MANY_1: &str = r#"@FL@@POND@storage.goals = storage.goals or {} storage.goals[3] = {next = 1, list = {}} for n = 0, 29 do local x, y = math.floor(o.x) + 100 + (n % 6) * 14, math.floor(o.y) + 60 + math.floor(n / 6) * 14 local pipes, boxes = {}, {} for i = 0, 19 do pipes[#pipes + 1] = {x = x + i % 10 + 0.5, y = y + math.floor(i / 10) * 2 + 0.5} boxes[#boxes + 1] = {left_top = {x = x + i % 10, y = y + math.floor(i / 10) * 2}, right_bottom = {x = x + i % 10 + 1, y = y + math.floor(i / 10) * 2 + 1}} end boxes[#boxes + 1] = {left_top = {x = x, y = y + 4}, right_bottom = {x = x + 3, y = y + 7}} table.insert(storage.goals[3].list, {id = "x" .. n, item = "sulfur", origin = "PLAYER", status = "ACTIVE", surface = s.name, tasks = {}, rate = 1, block = {boxes = boxes, area = boxes[1], fluid = {pipes = pipes, machine = {entity = "chemical-plant", position = {x = x + 1.5, y = y + 5.5}, direction = 0}, grounds = {}}}}) end for _, g in ipairs(storage.goals[3].list) do G.touch(g) end storage.test_goals = {fake("m1")} storage.test_goals[1].fluid.count = 3 rcon.print(#storage.goals[3].list)"#;

/// TS line 1889.
pub const ROW_MANY_2: &str = r#"@FL@local x, y = math.floor(o.x) + 100, math.floor(o.y) + 60 local idx = G.layout_index(s.name) local n = 0 for _ in pairs(idx.claims) do n = n + 1 end rcon.print(helpers.table_to_json({here = #G.fluid_claims(s.name, nil, {x0 = x - 2, y0 = y - 2, x1 = x + 12, y1 = y + 8}), far = #G.fluid_claims(s.name, nil, {x0 = x - 500, y0 = y - 500, x1 = x - 400, y1 = y - 400}), chunks = n, all = #G.fluid_claims(s.name)}))"#;

/// TS line 1894.
pub const ROW_MANY_3: &str = r#"@FL@local list = storage.goals[3].list local idx = G.layout_index(s.name) local ok = true local bad = "" local box = {left_top = {x = math.floor(o.x) + 98, y = math.floor(o.y) + 58}, right_bottom = {x = math.floor(o.x) + 130, y = math.floor(o.y) + 96}} local near = {x0 = math.floor(o.x) + 98, y0 = math.floor(o.y) + 58, x1 = math.floor(o.x) + 130, y1 = math.floor(o.y) + 96} local full = #G.fluid_claims(s.name) local rev0 = G.layout_rev(s.name) for i = 1, 24 do local g = list[(math.floor((i + 1) / 2) * 7) % #list + 1] local cancel = i % 2 == 1 g.status = cancel and "CANCELLED" or "ACTIVE" local p = helpers.create_profiler() G.touch(g, 3) local c = #G.claims_near(s.name, near) local b = #G.areas_near(s.name, box) local l = #G.lanes_near(s.name, near) p.stop() rcon.print({"", "MAINT ", i, " ", p}) local scan = #G.areas_on(s.name) local idx_boxes = 0 for _, e in pairs(G.layout_index(s.name).by_goal) do idx_boxes = idx_boxes + #e.b end if i % 2 == 0 and #G.fluid_claims(s.name) ~= full then ok = false bad = "claims " .. #G.fluid_claims(s.name) .. " of " .. full end end rcon.print(helpers.table_to_json({ok = ok, bad = bad, rev = G.layout_rev(s.name) - rev0}))"#;

/// TS line 1908.
pub const ROW_MANY_4: &str = r#"@FL@local near = {x0 = math.floor(o.x) + 98, y0 = math.floor(o.y) + 58, x1 = math.floor(o.x) + 130, y1 = math.floor(o.y) + 96} local full = #G.fluid_claims(s.name) storage.layout_index[s.name] = {claims = {}, lanes = {}} local g1 = storage.goals[3].list[1] G.touch(g1) local dropped = storage.layout_index[s.name] == nil storage.layout_index[s.name] = {version = 1, claims = {}, lanes = {}, boxes = {}, by_goal = {}} G.touch(g1) local dropped2 = storage.layout_index[s.name] == nil local calls, worst = 0, 0 local done = false while not done and calls < 200 do calls = calls + 1 local p = helpers.create_profiler() done = G.layout_ready(s.name, true) p.stop() rcon.print({"", "BUILD ", p}) end local walk = 0 for _, e in pairs(G.layout_index(s.name).claims) do walk = walk + #e end rcon.print(helpers.table_to_json({dropped = dropped, dropped2 = dropped2, calls = calls, done = done, claims = #G.fluid_claims(s.name), full = full, boxes = #G.areas_near(s.name, {left_top = {x = -3000, y = -3000}, right_bottom = {x = 3000, y = 3000}}), scan = #G.areas_on(s.name)}))"#;

/// TS line 1922.
pub const ROW_MANY_5: &str = r#"@FL@storage.layout_index[s.name] = {version = 2, boxes = {}, claims = {}, lanes = {}, by_goal = {}} storage.outlet_epoch = storage.outlet_epoch or {} local e0 = storage.outlet_epoch[s.name] or 0 local ev = s.create_entity{name = "wooden-chest", position = {math.floor(o.x) + 20.5, math.floor(o.y) + 20.5}, force = f} local p = helpers.create_profiler() for _ = 1, 300 do G.outlet_event(ev) end p.stop() ev.destroy() local idx = storage.layout_index[s.name] local n = 0 for _ in pairs(idx.by_goal) do n = n + 1 end local goals_here = 0 for _, book in pairs(storage.goals) do for _, g in ipairs(book.list) do if g.surface == s.name and g.status ~= "CANCELLED" then goals_here = goals_here + 1 end end end rcon.print(helpers.table_to_json({read = n, goals = goals_here, epoch = (storage.outlet_epoch[s.name] or 0) - e0, pending = idx.owners ~= nil}))"#;

/// TS line 1930.
pub const ROW_MANY_6: &str = r#"@FL@if not prototypes.entity["agricultural-tower"] then rcon.print("none") return end local r0 = G.layout_rev(s.name) local t = s.create_entity{name = "agricultural-tower", position = {math.floor(o.x) + 40.5, math.floor(o.y) + 40.5}, force = f, raise_built = true} local r1 = G.layout_rev(s.name) if t then t.destroy() end rcon.print(helpers.table_to_json({made = t ~= nil, moved = r1 > r0}))"#;

/// TS line 1940.
pub const ROW_MANY_8: &str = r#"@FL@local b = storage.test_goals[1].block rcon.print(helpers.table_to_json({rows = b and #(b.row or {}) or -1, cells = b and #b.cells or 0}))"#;

/// TS line 1947.
pub const ROW_RELOAD_1: &str = r#"@FL@@POND@storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} rcon.print(1)"#;

/// TS line 1948.
pub const ROW_RELOAD_2: &str = r#"@FL@local AP for k, v in pairs(package.loaded) do if k:find("scripts.autopilot") then AP = v end end local avoid = function() return G.areas_on(s.name) end local function plan(g, reload, bump) local reloaded, bumped, before, after = false, false, 0, 0 for i = 1, 9000 do FL.clock = (FL.clock or 0) + 1 local S0 = g.fluid_search if reload and S0 and S0.stage == "validate" and not reloaded then reloaded = true local ok, copy = serpent.load(serpent.dump(S0)) g.fluid_search = copy end if bump and S0 and S0.stage == "validate" and S0.i == 2 and not bumped then bumped = true before = S0.i AP.plan_changed(rec) end local blk, code, why = FL.step(rec, g, home, avoid, C) if bumped and after == 0 and g.fluid_search then after = g.fluid_search.i end if blk then return blk, reloaded, bumped, after end if code then return nil, code .. ": " .. tostring(why) end end return nil, "no end" end local a, b, c = fake("rl1"), fake("rl2"), fake("rl3") a.fluid.count, b.fluid.count, c.fluid.count = 2, 2, 2 local ba, ra = plan(a, true) local bb = plan(b, false) local bc, _, bumped, after = plan(c, false, true) local function shape(blk) return blk and serpent.line({blk.fluid.pump, blk.fluid.pipes, blk.fluid.machine, blk.row[1].fluid.machine, blk.row[1].fluid.pipes, blk.boxes, blk.area}, {comment = false, sortkeys = true}) or "none" end rcon.print(helpers.table_to_json({a = ba ~= nil, b = bb ~= nil, c = bc ~= nil, reloaded = ra, same = shape(ba) == shape(bb), bumped = bumped, restarted_at = after}))"#;
