// The Lua of the planner's cases (`planner.rs` and `planner/`).

/// TS line 106.
pub const WALLS_1: &str = r#"for x = @x0@, @x1@ do for y = @y0@, @y1@ do local wx, wy = math.floor(o.x) + x, math.floor(o.y) + y if s.get_tile(wx, wy).name ~= "water" and @cond@ then s.create_entity{name = "stone-wall", position = {wx + 0.5, wy + 0.5}, force = "neutral"} end end end "#;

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
pub const CORNER_1: &str = r#"@FL@@POND@storage.test_goals = {fake("c1")} rcon.print(1)"#;
pub const CORNER_2: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local F = b.fluid local function off(x, y) for _, p in ipairs(F.pipes) do if math.abs(p.x - x) + math.abs(p.y - y) < 1.5 then return false end end return true end local at, q for i = 2, #F.pipes - 1 do local c = F.pipes[i] for _, d in ipairs({{1, 1}, {-1, 1}, {1, -1}, {-1, -1}}) do local x, y = c.x + d[1], c.y + d[2] if not q and off(x, y) and s.can_place_entity{name = "pipe", position = {x, y}, force = f} then at, q = c, {x, y} end end end assert(q, "no free corner") s.create_entity{name = "pipe", position = q, force = f} local refused = 0 for _, c in ipairs(F.pipes) do if not FL.safe_part(s, f, b, "pipe", "pipe", c) then refused = refused + 1 end end do @BUILD_ALL@end local function put_back() for _, e in ipairs(s.find_entities_filtered{name = "pipe", position = at, radius = 0.3}) do e.destroy() end return FL.restored(b, s.create_entity{name = "pipe", position = at, force = f}) end local restored = put_back() local side for _, d in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do local x, y = at.x + d[1], at.y + d[2] local used = false for _, p in ipairs(F.pipes) do used = used or (p.x == x and p.y == y) end if not side and not used and s.can_place_entity{name = "pipe", position = {x, y}, force = f} then side = s.create_entity{name = "pipe", position = {x, y}, force = f} end end assert(side, "no free side") for _, e in ipairs(s.find_entities_filtered{name = "pipe", position = at, radius = 0.3}) do e.destroy() end local beside_safe = (FL.safe_part(s, f, b, "pipe", "pipe", at)) rcon.print(helpers.table_to_json({refused = refused, restored = restored, beside_safe = beside_safe, beside_restored = put_back()}))"#;
pub const WRONGBOX_1: &str = r#"@FL@@POND@storage.test_goals = {fake("t1")} rcon.print(1)"#;

/// TS line 248.
pub const WRONGBOX_3: &str = r#"@FL@@e2@local c2 = FL.connections("chemical-plant", 2, F.machine.position, F.machine.direction)[1] local T2, T1 = c2.target, F.port local function k(p) return math.floor(p.x) .. "," .. math.floor(p.y) end local function ok(x, y) local kk = x .. "," .. y if kk == k(T1) then return false end if kk == k(T2) then return true end return s.can_place_entity{name = "pipe", position = {x = x + 0.5, y = y + 0.5}, force = f} end local conn = FL.connections("offshore-pump", 1, F.pump.position, F.pump.direction)[1] local path = FL.route(conn.target, T2, ok, {math.floor(T2.x) - 20, math.floor(T2.y) - 20, math.floor(T2.x) + 20, math.floor(T2.y) + 20}, 3000) if not path then rcon.print(helpers.table_to_json({error = "no wrong route"})) return end for _, p in ipairs(path) do s.create_entity{name = "pipe", position = p, force = f} end F.pipes = path F.units = nil rcon.print(helpers.table_to_json({pipes = #path, box = F.box}))"#;

/// TS line 259.
pub const WRONGBOX_4: &str = r#"@FL@local function pipe_seg(e, i) local okc, cs = pcall(e.get_fluid_box_pipe_connections, i) for _, c in ipairs(okc and cs or {}) do if c.target and c.target.valid then local ok, v = pcall(c.target.get_fluid_segment_id, c.target_fluidbox_index) return ok and v or -1 end end return -2 end local g = storage.test_goals[1] local F = g.block.fluid F.verdict = nil F.sweep = nil local code, why = FL.diagnose(rec, g, true) local pump = s.find_entities_filtered{name = "offshore-pump", position = F.pump.position, radius = 1}[1] local m = s.find_entities_filtered{name = "chemical-plant", position = F.machine.position, radius = 1}[1] rcon.print(helpers.table_to_json({code = code, why = said(why), state = FL.port_state(F, pump, m), water1 = m.get_fluid_count("water"), seg_pump = pipe_seg(pump, 1), seg1 = pipe_seg(m, 1), seg2 = pipe_seg(m, 2)}))"#;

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
pub const LEGACY_3: &str = r#"@FL@@BUILD_LINE@b.boxes, F.units, F.verdict, F.sweep = nil, nil, nil, nil g.surface = s.name storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} table.insert(storage.goals[0].list, g) local code, why = FL.diagnose(rec, g, true) local areas = G.areas_on(s.name) local n = 0 for _, a in ipairs(areas) do if a == b.area then n = n + 1 end end table.remove(storage.goals[0].list) rcon.print(helpers.table_to_json({code = code or "none", why = said(why) or "", state = FL.port_state(F, pump, m), area = n}))"#;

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
pub const UNDERGROUND_7: &str = r#"@FL@@BUILD_ALL@local belts = s.count_entities_filtered{name = "transport-belt", force = f} local code, why = FL.diagnose(rec, g, true) local a = s.find_entities_filtered{name = F.ground.entity, position = F.grounds[1].a, radius = 0.4}[1] local c = s.find_entities_filtered{name = F.ground.entity, position = F.grounds[1].b, radius = 0.4}[1] local mate = {} for _, k in ipairs(a.get_fluid_box_pipe_connections(1)) do if k.connection_type == "underground" then mate = k.target end end rcon.print(helpers.table_to_json({code = code or "none", why = said(why) or "", paired = mate == c, belts = belts}))"#;

/// TS line 396.
pub const UNDERGROUND_8: &str = r#"@FL@rcon.print(s.find_entities_filtered{name = "chemical-plant", position = storage.test_goals[1].block.fluid.machine.position, radius = 1}[1].get_fluid_count("water"))"#;

/// TS line 397.
pub const UNDERGROUND_9: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid F.verdict, F.sweep = nil, nil local code = FL.diagnose(rec, g, true) local pump = s.find_entities_filtered{name = "offshore-pump", position = F.pump.position, radius = 1}[1] local m = s.find_entities_filtered{name = "chemical-plant", position = F.machine.position, radius = 1}[1] rcon.print(helpers.table_to_json({state = FL.port_state(F, pump, m), code = code or "none"}))"#;

/// TS line 402.
pub const UNDERGROUND_10: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid local gr = F.grounds[1] local mid = {x = (gr.a.x + gr.b.x) / 2, y = (gr.a.y + gr.b.y) / 2} mid.x = math.floor(mid.x) + 0.5 s.set_tiles({{name = "grass-1", position = {math.floor(mid.x), math.floor(mid.y)}}}) local foreign = s.create_entity{name = "pipe-to-ground", position = mid, direction = gr.axis == "x" and defines.direction.east or defines.direction.north, force = f} F.verdict, F.sweep = nil, nil local code, why = FL.diagnose(rec, g, true) rcon.print(helpers.table_to_json({placed = foreign ~= nil, code = code or "none", why = said(why) or ""}))"#;

/// TS line 409.
pub const UNDERGROUND_11: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid local gr = F.grounds[1] s.find_entities_filtered{name = F.ground.entity, position = gr.b, radius = 0.4}[1].destroy() F.verdict, F.sweep = nil, nil local c1, w1 = FL.diagnose(rec, g, true) for _, e in pairs(s.find_entities_filtered{name = "pipe-to-ground", position = {(gr.a.x + gr.b.x) / 2, (gr.a.y + gr.b.y) / 2}, radius = 1.2}) do if e.position.x > gr.a.x and e.position.x < gr.b.x then e.destroy() end end F.verdict, F.sweep = nil, nil local c2, w2 = FL.diagnose(rec, g, true) rcon.print(helpers.table_to_json({with_foreign = c1, without = c2, text = w1}))"#;

/// TS line 417.
pub const UNDERGROUND_12: &str = r#"@FL@local g = storage.test_goals[1] local F = g.block.fluid local gr = F.grounds[1] table.insert(storage.goals[0].list, g) local ent = s.find_entities_filtered{name = F.ground.entity, position = gr.a, radius = 0.4}[1] mod('parts').bind(0, g, ent) mod('parts').taken(ent.unit_number) ent.destroy() table.remove(storage.goals[0].list) F.verdict, F.sweep = nil, nil local code, why = FL.diagnose(rec, g, true) rcon.print(helpers.table_to_json({code = code or "none", why = said(why) or ""}))"#;

/// TS line 423.
pub const UNDERGROUND_13: &str = r#"@FL@for y = math.floor(o.y) - 12, math.floor(o.y) + 12 do local x = math.floor(o.x) + 40 + 10 if s.can_place_entity{name = "pipe-to-ground", position = {x + 0.5, y + 0.5}, force = f} then s.create_entity{name = "pipe-to-ground", position = {x + 0.5, y + 0.5}, direction = defines.direction.east, force = f} end end for _, e in pairs(s.find_entities_filtered{name = {"offshore-pump", "chemical-plant", "pipe", "wooden-chest", "inserter"}}) do e.destroy() end storage.test_goals = {fake("u2")} rcon.print(1)"#;

/// TS line 439.
pub const FULGORA_UNDERGROUND_1: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local F = goal.block and goal.block.fluid "#;

/// TS line 444.
pub const FULGORA_UNDERGROUND_2: &str = r#"@GOAL@rcon.print(serpent.line({eei = s.count_entities_filtered{name = "electric-energy-interface"}, poles = s.count_entities_filtered{name = "small-electric-pole"}, block = goal.block ~= nil, search = goal.fluid_search and goal.fluid_search.stage, status = goal.status, job = rec.job and rec.job.describe, tick = game.tick, engineer = rec.entity.position}, {comment = false}))"#;

/// TS line 449.
pub const FULGORA_UNDERGROUND_3: &str = r#"@GOAL@local pump = s.find_entities_filtered{name = F.pump.entity, position = F.pump.position, radius = 1}[1] local m = FL.machine(rec, goal) local n = 0 for _, v in pairs(F.units) do n = n + 1 end local pairs_ok = true for _, gr in ipairs(F.grounds or {}) do local a = s.find_entities_filtered{name = F.ground.entity, position = gr.a, radius = 0.4}[1] local c = s.find_entities_filtered{name = F.ground.entity, position = gr.b, radius = 0.4}[1] local ma, mc for _, k in ipairs(a.get_fluid_box_pipe_connections(1)) do if k.connection_type == "underground" then ma = k.target end end for _, k in ipairs(c.get_fluid_box_pipe_connections(1)) do if k.connection_type == "underground" then mc = k.target end end if ma ~= c or mc ~= a then pairs_ok = false end end rcon.print(helpers.table_to_json({state = FL.port_state(F, pump, m), grounds = #(F.grounds or {}), pairs_ok = pairs_ok, bound = n, parts = 2 + #F.pipes + 2 + 2 * #(F.grounds or {}) + (F.pole and 1 or 0) + #(F.line or {}), gr = F.grounds and F.grounds[1], made = m.products_finished}))"#;

/// TS line 459.
pub const FULGORA_UNDERGROUND_4: &str = r#"@GOAL@rcon.print(helpers.table_to_json({code = goal.fluid_diag and goal.fluid_diag.code or "none", problem = said(goal.fluid_problem) or ""}))"#;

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
pub const FULGORA_UNDERGROUND_15: &str = r#"@GOAL@local ent = s.find_entities_filtered{name = F.ground.entity, position = F.grounds[1].a, radius = 0.4}[1] mod('parts').bind(0, goal, ent) mod('parts').taken(ent.unit_number) ent.destroy() goal.evaluated = nil rcon.print(1)"#;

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
pub const SLICES_4: &str = r#"@FL@local U = mod('util') local g = storage.test_goals[1] local F = g.block.fluid FL.clock = 5000 U.take(24, 5000) local starved = FL.built(rec, g) local code, why, st, pending = FL.diagnose(rec, g, "fresh") local ticks, ans, why2 = 0 for t = 1, 12 do FL.clock = 5000 + t ticks = t ans, why2 = FL.built(rec, g) if ans ~= nil then break end end rcon.print(helpers.table_to_json({starved = starved == nil, pending = pending == true, ticks = ticks, answer = ans == nil and "nil" or tostring(ans), why = why2 or ""}))"#;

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
pub const COMBINED_9: &str = r#"@FL@local O = mod('outpost') local rec7, rec9 = {id = 7, owner = 7, entity = rec.entity}, {id = 9, owner = 9, entity = rec.entity} storage.combo = storage.combo or {fake("c1"), fake("c2"), fake("c3")} for _, g in ipairs(storage.combo) do g.kit.pole = "small-electric-pole" end local recs = {rec, rec7, rec9} local og for _, x in ipairs(storage.goals[0].list) do if x.id == "@outpost@" then og = x end end local lines = {{rec, storage.goals[0].list[1]}} for _, x in ipairs(storage.goals[8].list) do lines[#lines + 1] = {{id = 8, owner = 8, entity = rec.entity}, x} end local avoid = function() return G.areas_on(s.name) end storage.tick_n = storage.tick_n or 0 @YARD@for i = 1, 25 do storage.tick_n = storage.tick_n + 1 local clock = 200000 + storage.tick_n FL.clock, O.clock = clock, clock local p, pf, po, pd = helpers.create_profiler(), helpers.create_profiler(true), helpers.create_profiler(true), helpers.create_profiler(true) pf.reset() po.reset() pd.reset() pf.stop() po.stop() pd.stop() for k, g in ipairs(storage.combo) do if not g.block and not g.failed then pf.restart() local blk, code = FL.step(recs[k], g, home, avoid, C) pf.stop() if blk then g.block = blk G.touch(g) elseif code then g.failed = code end end end if og and not og.outpost.places and og.status == "ACTIVE" then po.restart() local done, code, why = O.step(rec, og, avoid, C) po.stop() if code then og.status = "BLOCKED" end end pd.restart() for _, l in ipairs(lines) do FL.diagnose(l[1], l[2]) end pd.stop() p.stop() rcon.print({"", "tick ", storage.tick_n, ": ", p, " fluid ", pf, " outpost ", po, " diag ", pd}) end local waiting = 0 for _, g in ipairs(storage.combo) do if not g.block and not g.failed then waiting = waiting + 1 end end rcon.print((waiting == 0 and (og == nil or og.outpost.places or og.status ~= "ACTIVE")) and "all planned" or ("waiting " .. waiting))"#;

/// TS line 738.
pub const COMBINED_10: &str = r#"game.tick_paused = false rcon.print(1)"#;

/// TS line 742.
pub const COMBINED_11: &str = r#"@FL@local n, fails = 0, {} for _, g in ipairs(storage.combo) do if g.block then n = n + 1 elseif g.failed then fails[#fails + 1] = g.failed end end local og for _, x in ipairs(storage.goals[0].list) do if x.id == "@outpost@" then og = x end end rcon.print(helpers.table_to_json({planned = n, failed = fails, outpost = og and (og.outpost.places and "planned" or og.status) or "none", sweeps = (storage.goals[0].list[1].block.fluid.sweeps_checked or 0)}))"#;

/// The line built and bound, then diagnosed.
pub const UPGRADED_1: &str = r#"@FL@local parts = mod('parts') @BUILD_ALL@for _, x in ipairs(s.find_entities_filtered{force = f, area = {{o.x + 10, o.y - 40}, {o.x + 90, o.y + 40}}}) do if x.type ~= "character" then parts.bind(rec.id, g, x) end end local code, why = FL.diagnose(rec, g, true) rcon.print(helpers.table_to_json({code = code, why = said(why)}))"#;

/// The output inserter and chest each mined and another tier built at its spot, as a fast replace does it, then diagnosed.
pub const UPGRADED_2: &str = r#"@FL@local parts = mod('parts') local g = storage.test_goals[1] local F = g.block.fluid local function swap(old_name, name, at) local old = s.find_entities_filtered{name = old_name, position = at, radius = 0.4}[1] local p, d = old.position, old.direction parts.taken(old.unit_number) old.destroy() parts.built(s.create_entity{name = name, position = p, direction = d, force = f}) end swap("inserter", "fast-inserter", F.inserter.position) swap("wooden-chest", "iron-chest", F.chest) F.verdict = nil F.sweep = nil local code, why = FL.diagnose(rec, g, true) rcon.print(helpers.table_to_json({code = code, why = said(why), status = g.status, news = g.parts_news ~= nil}))"#;
