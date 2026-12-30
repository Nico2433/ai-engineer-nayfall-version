// The Lua of the row cases (`rows.rs` and `rows/`).

/// TS line 160. `always_day`: no lightning (it strikes only at night by default) to destroy the poles.
pub const FULGORA_SETUP_1: &str = r#"__ai-engineer-nayfall__ local f = game.forces.player for _, r in pairs({"solid-fuel-from-heavy-oil", "chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "small-electric-pole", "wooden-chest"}) do f.recipes[r].enabled = true end local s = game.surfaces[@e1@] s.always_day = true local e = storage.engineers[0].entity local q = s.find_non_colliding_position("electric-energy-interface", {e.position.x - 6, e.position.y - 6}, 30, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} for name, n in pairs({["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 40, ["pipe-to-ground"] = 20, inserter = 2, ["wooden-chest"] = 2, ["small-electric-pole"] = 50}) do e.insert{name = name, count = n} end rcon.print(1)"#;

/// TS line 1384.
pub const CONCRETE_1: &str = r#"@FL@@POND@for _, r in ipairs({"concrete", "assembling-machine-2"}) do f.recipes[r].enabled = true end local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 36, math.floor(o.y) + 12}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} local function stock(x, y, item, n) local c = s.create_entity{name = "wooden-chest", position = {math.floor(o.x) + x + 0.5, math.floor(o.y) + y + 0.5}, force = "player"} c.insert{name = item, count = n} return c end storage.test_sup = {ore = stock(-12, 6, "iron-ore", 400), brick = stock(-12, 9, "stone-brick", 800)} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} storage.goals[7] = {next = 1, list = {}} local function register(owner, tag) for _, sp in ipairs({{"ore", "iron-ore", "s1"}, {"brick", "stone-brick", "s2"}}) do local c = storage.test_sup[sp[1]] table.insert(storage.goals[owner].list, {id = sp[3] .. tag, item = sp[2], origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = c.position.x, y = c.position.y}}}}}) end end register(7, "x") for k, v in pairs({["assembling-machine-2"] = 1, ["offshore-pump"] = 1, pipe = 40, inserter = 6, ["wooden-chest"] = 6, ["small-electric-pole"] = 30}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1399.
pub const CONCRETE_2: &str = r#"@FL@local c = storage.test_sup for _, sp in ipairs({{"ore", "iron-ore", "s1"}, {"brick", "stone-brick", "s2"}}) do local ch = c[sp[1]] table.insert(storage.goals[0].list, {id = sp[3], item = sp[2], origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = ch.position.x, y = ch.position.y}}}}}) end rcon.print(1)"#;

/// TS line 1410.
pub const CONCRETE_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local F = goal.block and goal.block.fluid local code, why, st, pending = FL.diagnose(rec, goal, true) local parts = {} if F then for _, i in ipairs(F.inputs or {}) do parts[#parts + 1] = s.count_entities_filtered{type = "container", position = i.chest, radius = 0.4} end end local chest_room = F and F.inputs and s.find_entities_filtered{type = "container", position = F.inputs[1].chest, radius = 0.4}[1].get_inventory(defines.inventory.chest).get_insertable_count("iron-ore") local m = FL.machine(rec, goal) local lv = {} for i = 1, 4 do local ok, cs = pcall(m.get_fluid_box_pipe_connections, i) if ok then local l = {} for _, c in ipairs(cs) do l[#l + 1] = {c.target_position, c.connection_type, c.flow_direction} end lv[i] = l end end local dd = {} for _, u in ipairs({26, 27}) do local c = game.get_entity_by_unit_number(u) dd[#dd + 1] = c and (c.name .. "/" .. tostring(c.valid) .. "/" .. c.force.name .. "/" .. c.surface.index .. "/" .. rec.entity.surface.index) or "nil" end rcon.print(serpent.line({dd = dd, dbgsup = storage.dbgsup, supc = storage.test_sup.ore.get_item_count("iron-ore") .. "/" .. storage.test_sup.brick.get_item_count("stone-brick"), e_force = rec.entity.force.name, c_force = storage.test_sup.ore.force.name, dbg = storage.dbgfeed, job = rec.job and rec.job.kind, jobd = rec.job and rec.job.describe, held = rec.entity.get_item_count("iron-ore"), wait = rec.waiting, room = chest_room, supply = F and F.supply, sup = (function() local t = {} for k, v in pairs(G.suppliers(s.name, rec.owner)) do t[k] = #v end return t end)(), owner = rec.owner, box = F and F.box, live = F and F.live, port = F and F.port, mdir = F and F.machine.direction, mpos = F and F.machine.position, live_conns = lv, code = code, why = said(why), pending = pending, placed = goal.block and goal.block.placed, input_chests = parts, fresh = F and F.fresh, verdict = F and F.verdict and F.verdict.code}, {comment = false}))"#;

/// TS line 1416.
pub const CONCRETE_4: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local F = goal.block.fluid local function chest_at(p) return s.find_entities_filtered{type = "container", position = p, radius = 0.4}[1] end "#;

/// TS line 1418.
pub const CONCRETE_5: &str = r#"@GOAL@local out = chest_at(F.chest) local m = FL.machine(rec, goal) local inp = {} for _, i in ipairs(F.inputs or {}) do inp[#inp + 1] = {item = i.item, in_chest = chest_at(i.chest).get_item_count(i.item)} end rcon.print(helpers.table_to_json({inputs = inp, concrete = out.get_item_count("concrete"), made = m.products_finished, units = F.units and 1 or 0}))"#;

/// TS line 1423.
pub const CONCRETE_6: &str = r#"@GOAL@storage.sup_calls = 0 storage.sup_tick = game.tick local orig = G.suppliers G.suppliers = function(...) storage.sup_calls = storage.sup_calls + 1 return orig(...) end rcon.print(1)"#;

/// TS line 1424.
pub const CONCRETE_7: &str = r#"@GOAL@local function empty(c) c.get_inventory(defines.inventory.chest).clear() end empty(storage.test_sup.ore) empty(storage.test_sup.brick) for _, i in ipairs(F.inputs) do empty(chest_at(i.chest)) end local m = FL.machine(rec, goal) m.get_inventory(defines.inventory.crafter_input).clear() rcon.print(1)"#;

/// TS line 1429.
pub const CONCRETE_9: &str = r#"@GOAL@rcon.print(helpers.table_to_json({code = goal.fluid_diag and goal.fluid_diag.code or "none", problem = said(goal.fluid_problem) or ""}))"#;

/// TS line 1435.
pub const CONCRETE_10: &str = r#"@GOAL@rcon.print(helpers.table_to_json({calls = storage.sup_calls, ticks = game.tick - storage.sup_tick, kept = F.supply and F.supply["iron-ore"] ~= nil}))"#;

/// TS line 1438.
pub const CONCRETE_11: &str = r#"@GOAL@rcon.print(FL.machine(rec, goal).products_finished)"#;

/// TS line 1439.
pub const CONCRETE_12: &str = r#"@GOAL@storage.test_sup.ore.insert{name = "iron-ore", count = 400} storage.test_sup.brick.insert{name = "stone-brick", count = 800} rcon.print(1)"#;

/// TS line 1442.
pub const CONCRETE_13: &str = r#"@GOAL@rcon.print(FL.machine(rec, goal).products_finished)"#;

/// TS line 1446.
pub const CONCRETE_14: &str = r#"@GOAL@rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.pause_until = game.tick + 10000000 local J = mod('jobs') local sup = storage.test_sup.ore local n0 = sup.get_item_count("iron-ore") J.start(rec, "steps", {steps = {{action = "take", item = "iron-ore", count = 10, x = sup.position.x, y = sup.position.y, expect_unit = sup.unit_number + 100000}}}) rcon.print(n0)"#;

/// TS line 1449.
pub const CONCRETE_15: &str =
    r#"__ai-engineer-nayfall__ rcon.print(storage.engineers[0].job == nil and "idle" or "busy")"#;

/// TS line 1450.
pub const CONCRETE_16: &str =
    r#"@GOAL@rcon.print(storage.test_sup.ore.get_item_count("iron-ore"))"#;

/// TS line 1453.
pub const CONCRETE_17: &str = r#"@GOAL@local i1 = F.inputs[1] local old = s.find_entities_filtered{name = i1.inserter.item and prototypes.item[i1.inserter.item].place_result.name, position = i1.inserter.position, radius = 0.4}[1] local dir = old.direction old.destroy() local bi = s.create_entity{name = "burner-inserter", position = i1.inserter.position, direction = dir, force = f} i1.inserter.item = "burner-inserter" FL.bound(F, goal.block.kit, bi) bi.get_fuel_inventory().clear() rec.entity.insert{name = "coal", count = 20} F.verdict, F.sweep, F.fresh = nil, nil, nil local code, why = FL.diagnose(rec, goal, true) rcon.print(tostring(code) .. " " .. tostring(said(why)))"#;

/// TS line 1459.
pub const CONCRETE_18: &str = r#"@GOAL@local code, why = FL.diagnose(rec, goal, true) rcon.print(tostring(code) .. " | " .. tostring(said(why)))"#;

/// TS line 1462.
pub const CONCRETE_19: &str = r#"@GOAL@rec.auto.pause_until = nil rcon.print(1)"#;

/// TS line 1468.
pub const CONCRETE_21: &str = r#"@GOAL@local i1 = F.inputs[1] local bi = s.find_entities_filtered{name = "burner-inserter", position = i1.inserter.position, radius = 0.4}[1] rcon.print(bi and bi.get_fuel_inventory().get_item_count() or 0)"#;

/// TS line 1471.
pub const CONCRETE_22: &str = r#"@GOAL@local i2 = F.inputs[2] local c = chest_at(i2.chest) local inv = c.get_inventory(defines.inventory.chest) inv.clear() inv.insert{name = "wood", count = 1600} storage.sup_before = storage.test_sup.brick.get_item_count("stone-brick") rcon.print(1)"#;

/// TS line 1476.
pub const CONCRETE_24: &str = r#"@GOAL@rcon.print(helpers.table_to_json({code = goal.fluid_diag and goal.fluid_diag.code or "none", problem = said(goal.fluid_problem) or ""}))"#;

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
pub const FULGORA_REPAIR_7: &str = r#"@GOAL@local p = F.pipes[2] local ent = pipe_at(p) mod('parts').bind(0, goal, ent) mod('parts').taken(ent.unit_number) ent.destroy() goal.fluid_diag = {code = "MISSING_PART", text = "stale", structural = true, tick = game.tick} rcon.print(1)"#;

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
pub const FULGORA_REPAIR_18: &str = r#"@GOAL@local J = mod('jobs') local gr = F.grounds[1] local step for _, pl in ipairs(FL.places(goal.block, s, f, goal, rec)) do local sp = pl[2] if sp.guard and sp.guard.kind == "ground" and sp.position.x == gr.b.x and sp.position.y == gr.b.y then step = {action = "place", item = pl[1], x = sp.position.x, y = sp.position.y, direction = sp.direction, guard = sp.guard} end end if not step then rcon.print("no step") return end J.start(rec, "steps", {steps = {step}}) rcon.print("queued")"#;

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
pub const FULGORA_REPAIR_26: &str = r#"@GOAL@local a, b = F.pipes[4], F.pipes[5] local ea, eb = pipe_at(a), pipe_at(b) ea.destroy() eb.destroy() local foreign = s.create_entity{name = F.pipe, position = b, force = f} local okb, why = FL.safe_part(s, f, goal.block, "pipe", F.pipe, a) local own = FL.is_ours(F, goal.block.kit, foreign) rcon.print(helpers.table_to_json({safe = okb, why = why and mod('words.init').say(why) or "", ours = own}))"#;

/// TS line 1597.
pub const FULGORA_REPAIR_27: &str = r#"game.speed = 1 rcon.print(1)"#;

/// TS line 1612.
pub const FULGORA_1: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local b = goal.block local F = b.fluid local pump = s.find_entities_filtered{name = F.pump.entity, position = F.pump.position, radius = 1}[1] local m = FL.machine(rec, goal) local units, n = 0, 0 for _, v in pairs(F.units) do n = n + 1 if v ~= 0 then units = units + 1 end end local areas = G.areas_on(s.name) rcon.print(helpers.table_to_json({state = FL.port_state(F, pump, m), bound = n, with_unit = units, parts = 2 + #F.pipes + 2 + (F.pole and 1 or 0) + #(F.line or {}), boxes = #b.boxes, areas = #areas, search = goal.fluid_search == nil, sweeps = F.sweeps_checked or 0, verdict = F.verdict and F.verdict.code or "none", box = F.box}))"#;

/// TS line 1628.
pub const ROW_FULGORA_1: &str = r#"__ai-engineer-nayfall__ storage.engineers[0].entity.insert{name = "chemical-plant", count = 1} rcon.print(1)"#;

/// TS line 1632.
pub const ROW_FULGORA_2: &str = r#"__ai-engineer-nayfall__ rcon.print(game.surfaces[@e1@].count_entities_filtered{name = "chemical-plant"})"#;

/// TS line 1641.
pub const ROW_FULGORA_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local b = goal.block local code, why, st, pend = FL.diagnose(rec, goal, true) local ms = {} for i, sg in ipairs(FL.slots(goal)) do local F = sg.block.fluid local c1, w1 = FL.diagnose(rec, sg, true) ms[#ms + 1] = {i, F.machine.position, c1, w1, FL.machine(rec, sg) ~= nil} end rcon.print(serpent.line({code = code, why = said(why), pend = pend, placed = b and b.placed, slots = ms, diag = goal.fluid_diag, problem = said(goal.fluid_problem), st = goal.tasks[#goal.tasks].status, bt = goal.tasks[#goal.tasks - 1].status}, {comment = false}))"#;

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
pub const ROW_OWNERS_6: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local gr = b.row[1].fluid.grounds[1] local name = "pipe-to-ground" local tp = FL.connections(name, FL.box_ids(name)[1], gr.a, gr.dir_a)[1].target local ok1 = FL.safe_part(s, f, b, "ground", name, gr.a, 1, 2) local fp = s.create_entity{name = "pipe", position = tp, force = f} local ok2, why2 = FL.safe_part(s, f, b, "ground", name, gr.a, 1, 2) fp.destroy() local ok3 = FL.safe_part(s, f, b, "ground", name, gr.a, 1, 2) rcon.print(helpers.table_to_json({ok1 = ok1, ok2 = ok2, why = why2 and mod('words.init').say(why2) or "", ok3 = ok3}))"#;

/// TS line 1708.
pub const ROW_OWNERS_7: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local gr = b.row[1].fluid.grounds[1] local fp = s.create_entity{name = "pipe", position = gr.a, force = f} local ok, why = FL.safe_part(s, f, b, "ground", "pipe-to-ground", gr.a, 1, 2) fp.destroy() rcon.print(helpers.table_to_json({ok = ok, why = why and mod('words.init').say(why) or ""}))"#;

/// TS line 1714.
pub const ROW_OWNERS_8: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local F2 = b.row[1].fluid local gr = F2.grounds[1] local name = "pipe-to-ground" local ea = s.create_entity{name = name, position = gr.a, direction = FL.dir(gr.dir_a), force = f} local eb = s.create_entity{name = name, position = gr.b, direction = FL.dir(gr.dir_b), force = f} local r1 = FL.restored(b, ea) local unbound_a = F2.units[FL.part_key(name, gr.a)] == ea.unit_number FL.bound(F2, b.kit, eb) local r2 = FL.restored(b, ea) local bound_a = F2.units[FL.part_key(name, gr.a)] == ea.unit_number eb.destroy() ea.destroy() F2.units[FL.part_key(name, gr.a)] = nil F2.units[FL.part_key(name, gr.b)] = nil rcon.print(helpers.table_to_json({r1 = r1, unbound_a = unbound_a, r2 = r2, bound_a = bound_a}))"#;

/// TS line 1721.
pub const ROW_OWNERS_9: &str = r#"@FL@local g = storage.test_goals[1] local b = g.block local gr = b.row[1].fluid.grounds[1] local ok1 = FL.safe_part(s, f, b, "ground", "pipe-to-ground", gr.a, 1, 2) local fe = s.create_entity{name = "pipe-to-ground", position = gr.b, direction = defines.direction.east, force = f} local ok2, why2 = FL.safe_part(s, f, b, "ground", "pipe-to-ground", gr.a, 1, 2) rcon.print(helpers.table_to_json({before = ok1, after = ok2, why = why2 and mod('words.init').say(why2) or "", made = fe ~= nil, at = gr.b, mate_units = b.row[1].fluid.units ~= nil}))"#;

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
pub const ROW_NAUVIS_6: &str = r#"@GOAL@local p = F2.pipes[1] pipe_at(p).destroy() local code, why, st = diag() rcon.print(helpers.table_to_json({code = code, why = said(why), structural = st, at = p}))"#;

/// TS line 1763.
pub const ROW_NAUVIS_7: &str = r#"@GOAL@rec.auto.pause_until = nil rcon.print(1)"#;

/// TS line 1767.
pub const ROW_NAUVIS_9: &str = r#"@GOAL@rcon.print(pipe_at(F2.pipes[1]) and 1 or 0)"#;

/// TS line 1770.
pub const ROW_NAUVIS_10: &str =
    r#"@GOAL@rec.auto.pause_until = game.tick + 10000000 rcon.print(1)"#;

/// TS line 1771.
pub const ROW_NAUVIS_11: &str = r#"@GOAL@for _, p in ipairs(F2.pipes) do local ent = pipe_at(p) if ent then mod('parts').bind(0, goal, ent) mod('parts').taken(ent.unit_number) ent.destroy() end end goal.evaluated = nil FL.machine(rec, FL.slots(goal)[2]).clear_fluid_inside() local code, why, st = diag() local before = made() rcon.print(helpers.table_to_json({code = code, why = said(why), structural = st, before = before}))"#;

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
pub const ROW_MANY_3: &str = r#"@FL@local list = storage.goals[3].list local idx = G.layout_index(s.name) local ok = true local bad = "" local box = {left_top = {x = math.floor(o.x) + 98, y = math.floor(o.y) + 58}, right_bottom = {x = math.floor(o.x) + 130, y = math.floor(o.y) + 96}} local near = {x0 = math.floor(o.x) + 98, y0 = math.floor(o.y) + 58, x1 = math.floor(o.x) + 130, y1 = math.floor(o.y) + 96} local full = #G.fluid_claims(s.name) local rev0 = G.layout_rev(s.name) for round = 1, 5 do @YARD@for i = 1, 24 do local g = list[(math.floor((i + 1) / 2) * 7) % #list + 1] local cancel = i % 2 == 1 g.status = cancel and "CANCELLED" or "ACTIVE" local p = helpers.create_profiler() G.touch(g, 3) local c = #G.claims_near(s.name, near) local b = #G.areas_near(s.name, box) local l = #G.lanes_near(s.name, near) p.stop() rcon.print({"", "MAINT ", i, " ", p}) local scan = #G.areas_on(s.name) local idx_boxes = 0 for _, e in pairs(G.layout_index(s.name).by_goal) do idx_boxes = idx_boxes + #e.b end if i % 2 == 0 and #G.fluid_claims(s.name) ~= full then ok = false bad = "claims " .. #G.fluid_claims(s.name) .. " of " .. full end end end rcon.print(helpers.table_to_json({ok = ok, bad = bad, rev = G.layout_rev(s.name) - rev0}))"#;

/// TS line 1908.
pub const ROW_MANY_4: &str = r#"@FL@local near = {x0 = math.floor(o.x) + 98, y0 = math.floor(o.y) + 58, x1 = math.floor(o.x) + 130, y1 = math.floor(o.y) + 96} local full = #G.fluid_claims(s.name) storage.layout_index[s.name] = {claims = {}, lanes = {}} local g1 = storage.goals[3].list[1] G.touch(g1) local dropped = storage.layout_index[s.name] == nil storage.layout_index[s.name] = {version = 1, claims = {}, lanes = {}, boxes = {}, by_goal = {}} G.touch(g1) local dropped2 = storage.layout_index[s.name] == nil local calls, worst = 0, 0 local done = false @YARD@while not done and calls < 200 do calls = calls + 1 local p = helpers.create_profiler() done = G.layout_ready(s.name, true) p.stop() rcon.print({"", "BUILD ", p}) end for round = 1, 4 do storage.layout_index[s.name] = nil @YARD@for _ = 1, calls do local p = helpers.create_profiler() G.layout_ready(s.name, true) p.stop() rcon.print({"", "BUILD ", p}) end end local walk = 0 for _, e in pairs(G.layout_index(s.name).claims) do walk = walk + #e end rcon.print(helpers.table_to_json({dropped = dropped, dropped2 = dropped2, calls = calls, done = done, claims = #G.fluid_claims(s.name), full = full, boxes = #G.areas_near(s.name, {left_top = {x = -3000, y = -3000}, right_bottom = {x = 3000, y = 3000}}), scan = #G.areas_on(s.name)}))"#;

/// TS line 1922.
pub const ROW_MANY_5: &str = r#"@FL@storage.layout_index[s.name] = {version = 2, boxes = {}, claims = {}, lanes = {}, by_goal = {}} storage.outlet_epoch = storage.outlet_epoch or {} local e0 = storage.outlet_epoch[s.name] or 0 local ev = s.create_entity{name = "wooden-chest", position = {math.floor(o.x) + 20.5, math.floor(o.y) + 20.5}, force = f} local p = helpers.create_profiler() for _ = 1, 300 do G.outlet_event(ev) end p.stop() ev.destroy() local idx = storage.layout_index[s.name] local n = 0 for _ in pairs(idx.by_goal) do n = n + 1 end local goals_here = 0 for _, book in pairs(storage.goals) do for _, g in ipairs(book.list) do if g.surface == s.name and g.status ~= "CANCELLED" then goals_here = goals_here + 1 end end end rcon.print(helpers.table_to_json({read = n, goals = goals_here, epoch = (storage.outlet_epoch[s.name] or 0) - e0, pending = idx.owners ~= nil}))"#;

/// TS line 1930.
pub const ROW_MANY_6: &str = r#"@FL@local r0 = G.layout_rev(s.name) local t = s.create_entity{name = "agricultural-tower", position = {math.floor(o.x) + 40.5, math.floor(o.y) + 40.5}, force = f, raise_built = true} local r1 = G.layout_rev(s.name) if t then t.destroy() end rcon.print(helpers.table_to_json({made = t ~= nil, moved = r1 > r0}))"#;

/// TS line 1940.
pub const ROW_MANY_8: &str = r#"@FL@local b = storage.test_goals[1].block rcon.print(helpers.table_to_json({rows = b and #(b.row or {}) or -1, cells = b and #b.cells or 0}))"#;

/// TS line 1947.
pub const ROW_RELOAD_1: &str = r#"@FL@@POND@storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} rcon.print(1)"#;

/// TS line 1948.
pub const ROW_RELOAD_2: &str = r#"@FL@local AP = mod('autopilot') local avoid = function() return G.areas_on(s.name) end local function plan(g, reload, bump) local reloaded, bumped, before, after = false, false, 0, 0 for i = 1, 9000 do FL.clock = (FL.clock or 0) + 1 local S0 = g.fluid_search if reload and S0 and S0.stage == "validate" and not reloaded then reloaded = true local ok, copy = serpent.load(serpent.dump(S0)) g.fluid_search = copy end if bump and S0 and S0.stage == "validate" and S0.i == 2 and not bumped then bumped = true before = S0.i AP.plan_changed(rec) end local blk, code, why = FL.step(rec, g, home, avoid, C) if bumped and after == 0 and g.fluid_search then after = g.fluid_search.i end if blk then return blk, reloaded, bumped, after end if code then return nil, code .. ": " .. tostring(said(why)) end end return nil, "no end" end local a, b, c = fake("rl1"), fake("rl2"), fake("rl3") a.fluid.count, b.fluid.count, c.fluid.count = 2, 2, 2 local ba, ra = plan(a, true) local bb = plan(b, false) local bc, _, bumped, after = plan(c, false, true) local function shape(blk) return blk and serpent.line({blk.fluid.pump, blk.fluid.pipes, blk.fluid.machine, blk.row[1].fluid.machine, blk.row[1].fluid.pipes, blk.boxes, blk.area}, {comment = false, sortkeys = true}) or "none" end rcon.print(helpers.table_to_json({a = ba ~= nil, b = bb ~= nil, c = bc ~= nil, reloaded = ra, same = shape(ba) == shape(bb), bumped = bumped, restarted_at = after}))"#;

/// The first input chest and the machine each mined and another tier built at its spot, as a player's fast replace does it:
/// the chest empty, the machine with its recipe.
pub const CONCRETE_UPGRADE: &str = r#"@GOAL@local parts = mod('parts') local function swap(old, name, recipe) local p, d = old.position, old.direction parts.taken(old.unit_number) old.destroy() local new = s.create_entity{name = name, position = p, direction = d, recipe = recipe, force = f} parts.built(new) end swap(chest_at(F.inputs[1].chest), "iron-chest") swap(FL.machine(rec, goal), "assembling-machine-3", "concrete") F.verdict, F.sweep, F.fresh = nil, nil, nil rcon.print(1)"#;

/// What the engineer has put into the upgraded chest, what the upgraded machine has made, and what the line says of itself.
pub const CONCRETE_UPGRADED: &str = r#"@GOAL@local c, m = chest_at(F.inputs[1].chest), FL.machine(rec, goal) F.verdict, F.sweep, F.fresh = nil, nil, nil local code, why = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({chest = c.name, held = c.get_item_count(F.inputs[1].item), machine = m and m.name or "none", made = m and m.products_finished or 0, code = code, why = said(why)}))"#;

/// The line's pipe beside its machine destroyed, as a biter would.
pub const CONCRETE_PIPE: &str = r#"@GOAL@local m, best, near = FL.machine(rec, goal), nil, nil for _, p in ipairs(F.pipes) do local d = (p.x - m.position.x) ^ 2 + (p.y - m.position.y) ^ 2 if not near or d < near then best, near = p, d end end local x = s.find_entities_filtered{name = "pipe", position = best, radius = 0.4}[1] mod('parts').died(x) x.destroy() storage.test_pipe = best goal.evaluated = nil rcon.print(math.sqrt(near))"#;

/// Whether it stands again.
pub const CONCRETE_PIPED: &str = r#"@GOAL@rcon.print(s.count_entities_filtered{name = "pipe", position = storage.test_pipe, radius = 0.4})"#;
