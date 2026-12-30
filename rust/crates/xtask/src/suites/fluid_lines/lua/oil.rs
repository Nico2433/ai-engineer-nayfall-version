// The Lua of the oil cases (`oil.rs` and `oil/`).

/// TS line 202.
pub const FIELD_SETUP_1: &str = r#"@FL@for _, r in ipairs({"oil-refinery", "basic-oil-processing", "pumpjack", "storage-tank", "small-electric-pole", "inserter", "wooden-chest", "pipe"}) do f.recipes[r].enabled = true end for _, x in pairs(s.find_entities_filtered{area = {{o.x + 10, o.y - 40}, {o.x + 90, o.y + 40}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} @e2@@extra@for k, v in pairs({pumpjack = 2, ["oil-refinery"] = 1, ["storage-tank"] = 2, pipe = 80, inserter = 6, ["wooden-chest"] = 6, ["small-electric-pole"] = 40}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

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
pub const ACID_6: &str = r#"@GOAL@local code, why = FL.diagnose(rec, goal, true) local gain = FL.outlet_gain(rec, goal) rcon.print(helpers.table_to_json({code = code or "none", why = said(why) or "", gain = gain == nil and "nil" or gain}))"#;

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
pub const ACID_14: &str = r#"@GOAL@rcon.print(helpers.table_to_json({code = goal.fluid_diag and goal.fluid_diag.code or "none", problem = said(goal.fluid_problem) or ""}))"#;

/// TS line 819.
pub const ACID_15: &str = r#"@GOAL@rcon.print((FL.tank_level(tank_of(), "sulfuric-acid")))"#;

/// TS line 822.
pub const ACID_17: &str = r#"@GOAL@tank_of().remove_fluid(1, 5000) rcon.print(1)"#;

/// TS line 826.
pub const ACID_19: &str = r#"@GOAL@rcon.print(goal.fluid_diag and goal.fluid_diag.code or "none")"#;

/// TS line 829.
pub const ACID_20: &str = r#"@GOAL@rcon.print(helpers.table_to_json({acid = FL.outlet_for(goal.block, "sulfuric-acid"), plate = FL.outlet_for(goal.block, "iron-plate")}))"#;

/// TS line 835.
pub const ACID_22: &str = r#"@GOAL@local U = mod('util') FL.outlet_gain(rec, goal) local tank = tank_of() local pipe = s.create_entity{name = "pipe", position = F.outlet.targets[1], force = f, raise_built = true} pipe.destroy{raise_destroy = true} tank.insert_fluid{name = "sulfuric-acid", amount = 3000} local g1 = FL.outlet_gain(rec, goal) tank.insert_fluid{name = "sulfuric-acid", amount = 2000} local g2 = FL.outlet_gain(rec, goal) rcon.print(helpers.table_to_json({first = g1 or -1, second = g2 or -1}))"#;

/// TS line 843.
pub const ACID_23: &str = r#"@GOAL@local U = mod('util') U.take(1e9, FL.clock) local g, pending = FL.outlet_gain(rec, goal) rcon.print(helpers.table_to_json({gain = g == nil and "nil" or g, pending = pending, kept = goal.outlet_sample ~= nil}))"#;

/// TS line 850.
pub const ACID_25: &str =
    r#"@GOAL@rcon.print(helpers.table_to_json({kept = goal.outlet_sample ~= nil}))"#;

/// TS line 857.
pub const ACID_27: &str = r#"@GOAL@local tank = tank_of() FL.outlet_gain(rec, goal) F.outlet.last = 1234 F.outlet.epoch = nil storage.layout_index[s.name] = {version = 2, boxes = {}, claims = {}, lanes = {}, by_goal = {}} tank.insert_fluid{name = "sulfuric-acid", amount = 500} local g1 = FL.outlet_gain(rec, goal) local ev = s.create_entity{name = "wooden-chest", position = {F.outlet.position.x + 6.5, F.outlet.position.y + 6.5}, force = f} G.outlet_event(ev) ev.destroy() local calls = 0 while not (storage.layout_index[s.name] and storage.layout_index[s.name].version == 3 and not storage.layout_index[s.name].owners) and calls < 200 do calls = calls + 1 G.layout_ready(s.name, true) end local n = 0 for _, list in pairs(storage.layout_index[s.name].outlets) do n = n + #list end rcon.print(helpers.table_to_json({gain = g1 or -1, calls = calls, entries = n, last_is_table = type(F.outlet.last) == "table"}))"#;

/// TS line 868.
pub const ACID_28: &str = r#"@GOAL@FL.outlet_gain(rec, goal) local tank = tank_of() local t = F.outlet.targets[1] local m = FL.machine(rec, goal) local out for _, v in ipairs({{0, -1}, {1, 0}, {0, 1}, {-1, 0}}) do if not out then local ft = s.create_entity{name = "storage-tank", position = {t.x + v[1], t.y + v[2]}, force = f} if ft then out = ft end end end if not out then rcon.print(helpers.table_to_json({placed = false})) return end local bb = out.bounding_box local covers = (math.abs(out.position.x - t.x) > 0.45 or math.abs(out.position.y - t.y) > 0.45) and t.x > bb.left_top.x and t.x < bb.right_bottom.x and t.y > bb.left_top.y and t.y < bb.right_bottom.y F.outlet.dirty = nil G.outlet_event(out) local flagged = F.outlet.dirty == true out.destroy() F.outlet.dirty = nil rcon.print(helpers.table_to_json({placed = true, center_off = covers, flagged = flagged}))"#;

/// TS line 878.
pub const ACID_29: &str = r#"@GOAL@@YARD@for i = 1, 30 do local g = {id = "bg" .. i, item = "iron-plate", origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {area = {left_top = {x = 300 + i * 4, y = 300}, right_bottom = {x = 302 + i * 4, y = 302}}}} table.insert(storage.goals[0].list, g) G.touch(g, 0) end local far = s.create_entity{name = "wooden-chest", position = {F.outlet.position.x + 60.5, F.outlet.position.y + 60.5}, force = f} local near = s.create_entity{name = "wooden-chest", position = {F.outlet.targets[1].x, F.outlet.targets[1].y}, force = f} F.outlet.dirty = nil local p = helpers.create_profiler() for _ = 1, 300 do G.outlet_event(far) end p.stop() local after_far = F.outlet.dirty == true local pn = helpers.create_profiler() for _ = 1, 300 do G.outlet_event(near) end pn.stop() local after_near = F.outlet.dirty == true far.destroy() near.destroy() rcon.print({"", "BURST ", p, " ", pn}) rcon.print(helpers.table_to_json({after_far = after_far, after_near = after_near}))"#;

/// TS line 892.
pub const ACID_30: &str = r#"@GOAL@local m = FL.machine(rec, goal) local dir = F.machine.direction local pick for _, i in ipairs(FL.box_ids(F.machine.entity)) do for _, c in ipairs(FL.connections(F.machine.entity, i, F.machine.position, dir)) do if not pick and #s.find_entities_filtered{area = {{c.target.x - 0.45, c.target.y - 0.45}, {c.target.x + 0.45, c.target.y + 0.45}}} == 0 then local v = {{0, -1}, {1, 0}, {0, 1}, {-1, 0}} local d = v[c.toward + 1] local ft = s.create_entity{name = "storage-tank", position = {c.target.x + d[1], c.target.y + d[2]}, force = f} if ft then pick = ft end end end end if not pick then rcon.print(helpers.table_to_json({placed = false})) return end m.destroy() local ok, why = FL.safe_part(s, f, goal.block, "part", F.machine.entity, F.machine.position, nil, 1) pick.destroy() rcon.print(helpers.table_to_json({placed = true, ok = ok, why = why and mod('words.init').say(why) or ""}))"#;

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

/// Before a real goal whose search is timed (`Cx::plan`): the game's own ticks would take its first slices, untimed. With the
/// test clock set and its turn already taken, they get none until the harness's first call moves the clock on.
pub const HOLD_SEARCH: &str =
    r#"@FL@FL.clock, storage.outpost_turn = -1, {tick = -1, q = {}} rcon.print(1)"#;

/// TS line 1017.
pub const PLASTIC_1: &str = r#"@FL@for _, r in ipairs({"plastic-bar", "chemical-plant", "oil-refinery", "basic-oil-processing", "pumpjack", "small-electric-pole", "inserter", "wooden-chest", "pipe"}) do f.recipes[r].enabled = true end for _, x in pairs(s.find_entities_filtered{area = {{o.x + 10, o.y - 40}, {o.x + 90, o.y + 40}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} local c = s.create_entity{name = "wooden-chest", position = {math.floor(o.x) + 14.5, math.floor(o.y) + 20.5}, force = "player"} c.insert{name = "coal", count = 800} storage.test_coal = c storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} table.insert(storage.goals[0].list, {id = "s1", item = "coal", origin = "PLAYER", status = "PAUSED", surface = s.name, tasks = {}, rate = 1, block = {outputs = {{chest = {x = c.position.x, y = c.position.y}}}}}) s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} for k, v in pairs({pumpjack = 1, ["oil-refinery"] = 1, ["chemical-plant"] = 1, pipe = 120, inserter = 8, ["wooden-chest"] = 8, ["small-electric-pole"] = 60}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1034.
pub const PLASTIC_2: &str = r#"@FL@rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.pause_until = game.tick + 100000000 rcon.print(1)"#;

/// TS line 1036.
pub const PLASTIC_4: &str = r#"@FL@for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" then G.touch(x, 0) end end rec.auto.pause_until = nil FL.clock = nil rcon.print(1)"#;

/// TS line 1042.
pub const PLASTIC_5: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" then goal = x end end local b = goal.block local out = {} if b then for i, F in ipairs(FL.fluids(b)) do local m = FL.find(s, F.machine.entity, F.machine.position, f, F) local inv = {} for _, inp in ipairs(F.inputs or {}) do local c = s.find_entities_filtered{type = "container", position = inp.chest, radius = 0.4}[1] inv[#inv + 1] = {item = inp.item, n = c and c.get_item_count(inp.item) or -1} end local pn = 0 for _, p in ipairs(F.pipes) do pn = pn + s.count_entities_filtered{name = "pipe", position = p, radius = 0.4} end out[#out + 1] = {i = i, m = F.machine.entity, at = F.machine.position, stage = F.stage, link_out = F.link_out, pipes = #F.pipes, built_pipes = pn, status = m and m.status, inputs = inv, made = m and m.products_finished} end end local code, why = FL.diagnose(rec, goal, true) local S = goal.fluid_search local ss = S and {stage = S.stage, code = S.code, why = said(S.why), row = S.row and S.row.k, i = S.i} or false local pl = {} for _, pp in ipairs(FL.places(b, s, f, goal, rec)) do if s.count_entities_filtered{name = prototypes.item[pp[1]].place_result.name, position = pp[2].position, radius = 0.4} == 0 then pl[#pl + 1] = pp[1] .. "@" .. pp[2].position.x .. "," .. pp[2].position.y end end pl.inv = rec.entity.get_item_count("small-electric-pole") .. "p" .. rec.entity.get_item_count("pipe") .. "i" local bt = {FL.built(rec, goal)} bt[2] = bt[2] and tostring(bt[2]):sub(1, 200) or nil rcon.print(serpent.line({stages = out, code = code, why = said(why), problem = said(goal.fluid_problem), search = ss, status = goal.status, places = pl, built = bt, diag = goal.fluid_diag, row_fresh = b and b.row_fresh ~= nil, placed = b and b.placed, tasks = (function() local t = {} for _, x in ipairs(goal.tasks) do t[#t + 1] = x.kind .. ":" .. tostring(x.status) end return t end)(), fresh1 = b and b.fluid.fresh, fresh2 = b and b.row and b.row[1].fluid.fresh, held_coal = rec.entity.get_item_count("coal")}, {comment = false}):sub(1, 1800))"#;

/// TS line 1049.
pub const PLASTIC_6: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" then goal = x end end local b = goal.block local Fs = FL.fluids(b) "#;

/// TS line 1050.
pub const PLASTIC_7: &str = r#"@GOAL@local jack = FL.find(s, Fs[1].pump.entity, Fs[1].pump.position, f, Fs[1]) local ref = FL.find(s, Fs[1].machine.entity, Fs[1].machine.position, f, Fs[1]) local plant = FL.find(s, Fs[2].machine.entity, Fs[2].machine.position, f, Fs[2]) local chest = s.find_entities_filtered{type = "container", position = Fs[2].chest, radius = 0.4}[1] local tanks = s.count_entities_filtered{name = "storage-tank"} rcon.print(helpers.table_to_json({stages = #Fs, jack = jack.name, on_well = jack.mining_target and jack.mining_target.name or "none", refinery = ref.name, ref_recipe = ref.get_recipe().name, ref_made = ref.products_finished, plant = plant.name, plant_recipe = plant.get_recipe().name, plant_made = plant.products_finished, plastic = chest.get_item_count("plastic-bar"), tanks = tanks, feed = Fs[2].feed ~= nil, ref_chest_outputs = #b.outputs, made = goal.made, measured = goal.tasks[#goal.tasks].measured, final = Fs[2].final, shared = FL.port_state(Fs[2], ref, plant, Fs[2].feed.live) }))"#;

/// TS line 1061.
pub const PLASTIC_8: &str = r#"@GOAL@rcon.print(helpers.table_to_json({f1 = Fs[1].final == false, f2 = Fs[2].final == true, machines = #FL.machines(rec, goal), name = FL.machines(rec, goal)[1].name}))"#;

/// TS line 1064.
pub const PLASTIC_9: &str = r#"@GOAL@local mine = {} for _, p in ipairs(Fs[2].pipes) do mine[p.x .. "," .. p.y] = true end local made for i = 2, #Fs[2].pipes - 1 do local p = Fs[2].pipes[i] for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do local q = {x = p.x + v[1], y = p.y + v[2]} if not made and not mine[q.x .. "," .. q.y] then made = s.create_entity{name = "pipe", position = q, force = f} end end end storage.test_tap = made and made.valid and {x = made.position.x, y = made.position.y} or false rcon.print(1)"#;

/// TS line 1074.
pub const PLASTIC_12: &str = r#"@GOAL@local made = storage.test_tap local code, why local mined = false for i = 1, 400 do FL.clock = (FL.clock or 0) + 1 code, why = FL.diagnose(rec, goal) if not mined and made then for _, sg in ipairs(FL.slots(goal)) do local sw = sg.block.fluid.sweep if sw and sw.tap then for _, e in ipairs(s.find_entities_filtered{name = "pipe", position = made, radius = 0.4}) do e.destroy() end mined = true end end end if mined and code == "EDGE_SHARED" then break end end FL.clock = nil rcon.print(helpers.table_to_json({made = made ~= false and made ~= nil, mined = mined, code = code or "none", why = said(why) or ""}))"#;

/// TS line 1082.
pub const PLASTIC_13: &str =
    r#"@GOAL@s.find_entities_filtered{name = "crude-oil"}[1].amount = 15000 rcon.print(1)"#;

/// TS line 1086.
pub const PLASTIC_15: &str = r#"@GOAL@rcon.print(helpers.table_to_json({low = Fs[1].field.low == true, problem = said(goal.fluid_problem) or "", n = Fs[1].field.low_n or 0}))"#;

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
pub const ADVANCED_OIL_8: &str = r#"@GOAL@local out = {} for i, F in ipairs(Fs) do local m = FL.find(s, F.machine.entity, F.machine.position, f, F) out[#out + 1] = {i = i, m = F.machine.entity, net = F.net_only, fluid = F.fluid, pipes = #F.pipes, status = m and m.status, made = m and not F.net_only and m.products_finished or nil} end local gone = {} for i, F in ipairs(Fs) do for _, p in ipairs(F.pipes) do if s.count_entities_filtered{name = "pipe", position = p, radius = 0.4} == 0 and s.count_entities_filtered{name = "pipe-to-ground", position = p, radius = 0.4} == 0 then local ok, why2 = FL.safe_part(s, f, b, "pipe", "pipe", p, nil, i) gone[#gone + 1] = i .. ":" .. p.x .. "," .. p.y .. " safe=" .. tostring(ok) .. " " .. tostring(why2 and mod('words.init').say(why2)) end end end local pumps = {} for i, F in ipairs(Fs) do if F.own_pump then local near = {} for _, e in ipairs(s.find_entities_filtered{name = "offshore-pump", position = F.pump.position, radius = 3}) do near[#near + 1] = {e.position.x, e.position.y, e.direction, e.unit_number} end pumps[#pumps + 1] = {i = i, planned = F.pump.position, dir = F.pump.direction, unit = F.units[FL.part_key(F.pump.entity, F.pump.position)], near = near} end end local code, why = FL.diagnose(rec, goal, true) rcon.print(serpent.line({pumps = pumps, gone = gone, slots = out, code = code, why = said(why), problem = said(goal.fluid_problem), status = goal.status, search = goal.fluid_search and {stage = goal.fluid_search.stage, code = goal.fluid_search.code, why = said(goal.fluid_search.why), row = goal.fluid_search.row and goal.fluid_search.row.k, ni = goal.fluid_search.row and goal.fluid_search.row.ni, rej = goal.fluid_search.rej, pi = goal.fluid_search.pi, ci = goal.fluid_search.ci, routes = goal.fluid_search.routes, steps = goal.fluid_search.steps, retries = goal.row_retries, problem = said(goal.fluid_problem), dbg = goal.fluid_search.dbg} or false}, {comment = false}):sub(1, 2400))"#;

/// TS line 1141.
pub const ADVANCED_OIL_9: &str = r#"@GOAL@local rec_of = {} local nets, machines, bad = 0, 0, {} for i, F in ipairs(Fs) do if F.net_only then nets = nets + 1 else machines = machines + 1 local m = FL.find(s, F.machine.entity, F.machine.position, f, F) rec_of[F.recipe] = m and m.products_finished or -1 end end local code, why, structural = FL.diagnose(rec, goal, true) local pumps = s.count_entities_filtered{name = "offshore-pump"} rcon.print(helpers.table_to_json({slots = #Fs, nets = nets, machines = machines, made = rec_of, code = code or "none", structural = structural == true, why = said(why) or "", pumps = pumps, measured = goal.tasks[#goal.tasks].measured, final = #FL.machines(rec, goal), tanks = s.count_entities_filtered{name = "storage-tank"}}))"#;

/// TS line 1157.
pub const ADVANCED_OIL_10: &str = r#"@GOAL@local x0, y0, x1, y1 = math.huge, math.huge, -math.huge, -math.huge for _, F in ipairs(Fs) do for _, bx in ipairs({F.pump and {left_top = F.pump.position, right_bottom = F.pump.position} or nil, goal.block.area}) do x0, y0 = math.min(x0, bx.left_top.x), math.min(y0, bx.left_top.y) x1, y1 = math.max(x1, bx.right_bottom.x), math.max(y1, bx.right_bottom.y) end end for _, bx in ipairs(goal.block.boxes or {}) do x0, y0 = math.min(x0, bx.left_top.x), math.min(y0, bx.left_top.y) x1, y1 = math.max(x1, bx.right_bottom.x), math.max(y1, bx.right_bottom.y) end rcon.print(s.count_entities_filtered{name = "offshore-pump", force = f, area = {{x0 - 2, y0 - 2}, {x1 + 2, y1 + 2}}})"#;

/// TS line 1162.
pub const ADVANCED_OIL_11: &str = r#"@FL@local t = {} for _, e in ipairs(s.find_entities_filtered{name = "offshore-pump"}) do t[#t + 1] = (e.position.x - o.x) .. "," .. (e.position.y - o.y) .. "," .. e.force.name end rcon.print(table.concat(t, " "))"#;

/// TS line 1165.
pub const ADVANCED_OIL_12: &str = r#"@GOAL@local ids, out, distinct, n = {}, {}, {}, 0 for i, F in ipairs(Fs) do local p = F.pipes[math.max(1, math.floor(#F.pipes / 2))] local e = s.find_entities_filtered{name = "pipe", position = p, radius = 0.4}[1] local ok, id = pcall(e.get_fluid_segment_id, 1) ids[i] = ok and id or -1 if ids[i] ~= -1 and not distinct[ids[i]] then distinct[ids[i]] = true n = n + 1 end out[#out + 1] = {i = i, net = F.net_only == true, join = F.join == true, stage = F.stage, fluid = F.fluid, id = ids[i]} end rcon.print(helpers.table_to_json({slots = out, distinct = n}))"#;

/// TS line 1178.
pub const ADVANCED_OIL_13: &str = r#"@GOAL@for i, F in ipairs(Fs) do if F.net_only and (F.join == true) == @join@ then rcon.print(i) return end end rcon.print(0)"#;

/// TS line 1182.
// A sweep of the slot's parts under way, all but the last looked at (a part a call: the budget left pays for no more), then a
// foreign pipe laid beside the net. One of the two tails below follows it.
pub const ADVANCED_OIL_14: &str = r#"@GOAL@local F = Fs[@idx@] local sg = FL.slots(goal, true)[@idx@] assert(sg.block.fluid == F) local function slice(used) storage.tick_budget = {tick = game.tick, used = used} return (FL.diagnose(rec, sg)) end FL.diagnose(rec, goal, true) b.row_fresh = nil for _, x in ipairs(Fs) do x.sweep, x.fresh_at = nil, nil end repeat slice(7.5) until not F.sweep or F.sweep.i >= F.sweep.n assert(F.sweep, "no sweep left under way") local mine = {} for _, sl in ipairs(Fs) do for _, p in ipairs(sl.pipes) do mine[p.x .. "," .. p.y] = true end end local made for i = 1, #F.pipes do local p = F.pipes[i] for _, v in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do local q = {x = p.x + v[1], y = p.y + v[2]} if not made and not mine[q.x .. "," .. q.y] and s.can_place_entity{name = "pipe", position = q, force = f} then made = s.create_entity{name = "pipe", position = q, force = f} end end end storage.test_tap = made and made.valid and {x = made.position.x, y = made.position.y} or false storage.tick_budget = nil"#;
pub const ADVANCED_OIL_14_LAID: &str = r#" rcon.print(1)"#;
// The mod's own answers from there, a whole tick's budget a call: the sweep that was under way, and the one after it.
pub const ADVANCED_OIL_14_SWEPT: &str = r#" local function whole() local code repeat code = slice(0) until not F.sweep return code or "none" end local under_way = whole() local after = whole() storage.tick_budget = nil for _, e in ipairs(s.find_entities_filtered{name = "pipe", position = storage.test_tap, radius = 0.4}) do e.destroy() end rcon.print(helpers.table_to_json({made = storage.test_tap ~= false, under_way = under_way, after = after}))"#;

/// TS line 1189.
pub const ADVANCED_OIL_17: &str = r#"@GOAL@local code, why, _, pending, k = FL.diagnose(rec, goal, "fresh") if not pending then for _, e in ipairs(s.find_entities_filtered{name = "pipe", position = storage.test_tap, radius = 0.4}) do e.destroy() end end rcon.print(helpers.table_to_json({pending = pending == true, code = code or "none", why = said(why) or "", slot = k or 0, made = storage.test_tap ~= false}))"#;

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
pub const ADVANCED_OIL_29: &str = r#"@GOAL@local B = storage.test_bal local plant, chest B.samples = B.samples + 1 for _, F in ipairs(Fs) do if not F.net_only then local m = FL.find(s, F.machine.entity, F.machine.position, f, F) if m then local nm = F.stage .. ":" .. tostring((storage.test_sn or (function() local t = {} for k, v in pairs(defines.entity_status) do t[v] = k end storage.test_sn = t return t end)())[m.status]) B.names[nm] = (B.names[nm] or 0) + 1 end if m then B.made = B.made or {} B.made[F.stage] = m.products_finished end if m and m.status == defines.entity_status.full_output then B.full[F.stage] = (B.full[F.stage] or 0) + 1 end if m then for _, n in ipairs({"fluid_ingredient_shortage", "no_input_fluid", "low_input_fluid", "item_ingredient_shortage", "no_ingredients", "no_fuel"}) do if defines.entity_status[n] and m.status == defines.entity_status[n] then B.starved[F.stage] = (B.starved[F.stage] or 0) + 1 break end end end if F.final == true then if m and (m.status == defines.entity_status.fluid_ingredient_shortage or m.status == defines.entity_status.no_input_fluid or m.status == defines.entity_status.low_input_fluid) then B.hungry = (B.hungry or 0) + 1 end plant = m chest = s.find_entities_filtered{type = "container", position = F.chest, radius = 0.4}[1] end end end if not B.half and game.tick - B.t0 >= 9000 then B.half = {} for k, v in pairs(B.made) do B.half[k] = v end end rcon.print(helpers.table_to_json({hungry = B.hungry or 0, half = B.half, dt = game.tick - B.t0, samples = B.samples, full = B.full, names = B.names, m0 = B.m0, made = B.made, crafts = plant.products_finished - B.made0, chest = chest.get_item_count("plastic-bar") - B.chest0}))"#;
// The plant's input chest empty and no coal held, on a tick whose planning budget is used up and with no supplier looked up
// yet: the line's next job (undone after it's read).
pub const ADVANCED_OIL_SUPPLY: &str = r#"@GOAL@local cells, h = mod('cells'), mod('autopilot_helpers').H local inp for _, F in ipairs(Fs) do for _, i in ipairs(F.inputs or {}) do inp = i end end local inv = s.find_entities_filtered{type = "container", position = inp.chest, radius = 0.4}[1].get_inventory(defines.inventory.chest) local had, held = inv.get_item_count("coal"), rec.entity.get_item_count("coal") inv.clear() if held > 0 then rec.entity.remove_item{name = "coal", count = held} end local w = mod('autopilot_survey').survey(rec) goal.block.fluid.supply = nil storage.tick_budget = {tick = game.tick, used = 1000} local action, why = cells.decide(rec, w, goal, h) storage.tick_budget = nil if had > 0 then inv.insert{name = "coal", count = had} end if held > 0 then rec.entity.insert{name = "coal", count = held} end local steps = {} for _, st in ipairs(action and action.args and action.args.steps or {}) do steps[#steps + 1] = st.action .. " " .. tostring(st.item) end rcon.print(helpers.table_to_json({kind = action and action.kind or "none", describe = action and action.describe or why and mod('words.init').say(why) or "", steps = table.concat(steps, ", ")}))"#;
// The plant's product chest filled up, and whether the chain has backed up behind it (the refinery's output full).
pub const ADVANCED_OIL_CHOKE: &str = r#"@GOAL@local up, chest for _, F in ipairs(Fs) do if not F.net_only and F.final == true then chest = s.find_entities_filtered{type = "container", position = F.chest, radius = 0.4}[1] elseif not F.net_only and F.stage == 1 then up = FL.find(s, F.machine.entity, F.machine.position, f, F) end end chest.insert{name = "plastic-bar", count = 100000} rcon.print(tostring(up.status == defines.entity_status.full_output))"#;
pub const ADVANCED_OIL_CHOKED: &str = r#"@GOAL@local code, why = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({code = code or "none", why = said(why) or ""}))"#;
pub const ADVANCED_OIL_UNCHOKE: &str = r#"@GOAL@for _, F in ipairs(Fs) do if not F.net_only and F.final == true then s.find_entities_filtered{type = "container", position = F.chest, radius = 0.4}[1].get_inventory(defines.inventory.chest).clear() end end rcon.print(1)"#;

/// TS line 1256.
pub const ADVANCED_OIL_31: &str = r#"@GOAL@local F = Fs[@ownerIdx@] local p = F.pipes[math.max(1, math.floor(#F.pipes / 2))] local ent = s.find_entities_filtered{name = "pipe", position = p, radius = 0.4}[1] storage.test_mined = {x = p.x, y = p.y} mod('parts').bind(0, goal, ent) mod('parts').taken(ent.unit_number) ent.destroy() goal.evaluated = nil rcon.print(1)"#;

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
pub const ADVANCED_OIL_ROW_7: &str = r#"@GOAL@local t = {} for _, e in ipairs(goal.graph_log or {}) do t[#t + 1] = (e.failed and ("FAILED " .. e.failed .. " " .. tostring(said(e.why)):sub(1, 90)) or ("ok " .. e.slot)) .. " | " .. (e.dbg or ""):sub(1, 900) end rcon.print(table.concat(t, " ## "))"#;

/// TS line 1305.
pub const ADVANCED_OIL_ROW_8: &str = r#"@GOAL@local sn = {} for k, v in pairs(defines.entity_status) do sn[v] = k end local out = {} for i, F in ipairs(Fs) do local m = FL.find(s, F.machine.entity, F.machine.position, f, F) local fl = {} if m and not F.net_only then for _, n in ipairs({"crude-oil", "water", "heavy-oil", "light-oil", "petroleum-gas"}) do local c = m.get_fluid_count(n) if c > 0 then fl[#fl + 1] = n:sub(1, 5) .. "=" .. math.floor(c) end end end out[#out + 1] = {i = i, m = F.machine.entity:sub(1, 6), r = F.recipe and F.recipe:sub(1, 8), net = F.net_only, fluid = F.fluid, pipes = #F.pipes, status = m and sn[m.status], fl = table.concat(fl, ","), made = m and not F.net_only and m.products_finished or nil} end local coal = {} for _, F in ipairs(Fs) do for _, inp in ipairs(F.inputs or {}) do local c = s.find_entities_filtered{type = "container", position = inp.chest, radius = 0.4}[1] coal[#coal + 1] = c and c.get_item_count("coal") or -1 end end local code, why = FL.diagnose(rec, goal, true) rcon.print(serpent.line({coal_in_chests = coal, held = rec.entity.get_item_count("coal"), job = rec.job and rec.job.kind, slots = out, code = code, why = said(why), problem = said(goal.fluid_problem), status = goal.status}, {comment = false}):sub(1, 3000))"#;

/// TS line 1313.
pub const ADVANCED_OIL_ROW_9: &str = r#"@GOAL@local made, machines, nets, ids, distinct = {}, 0, 0, {}, 0 for i, F in ipairs(Fs) do if F.net_only then nets = nets + 1 else machines = machines + 1 local m = FL.find(s, F.machine.entity, F.machine.position, f, F) made[#made + 1] = m and m.products_finished or -1 end local p = F.pipes[math.max(1, math.floor(#F.pipes / 2))] local e = s.find_entities_filtered{name = "pipe", position = p, radius = 0.4}[1] local ok, id = pcall(e and e.get_fluid_segment_id or function() return nil end, 1) if ok and id and not ids[id] then ids[id] = true distinct = distinct + 1 end end local code, why, structural = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({machines = machines, nets = nets, made = made, distinct = distinct, code = code or "none", structural = structural == true, why = said(why) or "", measured = goal.tasks[#goal.tasks].measured, finals = #FL.machines(rec, goal)}))"#;

/// TS line 1330.
pub const SULFUR_FAR_1: &str = r#"@FL@@POND@for _, r in ipairs({"oil-refinery", "basic-oil-processing", "pumpjack"}) do f.recipes[r].enabled = true end local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = (x >= 72 and x < 82 and y >= -6 and y < 6) and "water" or "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} for k, v in pairs({pumpjack = 1, ["oil-refinery"] = 1, ["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 300, ["pipe-to-ground"] = 20, inserter = 8, ["wooden-chest"] = 8, ["small-electric-pole"] = 80}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1343.
pub const SULFUR_FAR_2: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfur" and x.status ~= "CANCELLED" then goal = x end end local S = goal.fluid_search rcon.print(serpent.line({status = goal.status, problem = said(goal.fluid_problem), why = S and said(S.why), search = S and {stage = S.stage, code = S.code, row = S.row and S.row.k, rej = S.rej} or false}, {comment = false}):sub(1, 1800))"#;

/// TS line 1348.
pub const SULFUR_FAR_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfur" and x.status ~= "CANCELLED" then goal = x end end local Fs = FL.fluids(goal.block) local net for _, F in ipairs(Fs) do if F.net_only then net = F end end local pn = #net.pipes local grounds = #(net.grounds or {}) local code, why, structural = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({pipes = pn, grounds = grounds, code = code or "none", structural = structural == true, why = said(why) or "", measured = goal.tasks[#goal.tasks].measured}))"#;

/// TS line 1358.
pub const SULFUR_1: &str = r#"@FL@@POND@for _, r in ipairs({"oil-refinery", "basic-oil-processing", "pumpjack"}) do f.recipes[r].enabled = true end local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 20, math.floor(o.y) + 25}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = {q.x + 2, q.y}, force = "player"} s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 30.5, math.floor(o.y) + 14.5}, amount = 300000, force = "neutral"} for k, v in pairs({pumpjack = 1, ["oil-refinery"] = 1, ["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 200, ["pipe-to-ground"] = 10, inserter = 8, ["wooden-chest"] = 8, ["small-electric-pole"] = 60}) do rec.entity.insert{name = k, count = v} end rcon.print(1)"#;

/// TS line 1370.
pub const SULFUR_2: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfur" and x.status ~= "CANCELLED" then goal = x end end local S = goal.fluid_search rcon.print(serpent.line({status = goal.status, slots = goal.block and #FL.fluids(goal.block) or 0, problem = said(goal.fluid_problem), retries = goal.row_retries, search = S and {stage = S.stage, code = S.code, why = said(S.why), row = S.row and S.row.k, ni = S.row and S.row.ni, rej = S.rej, pi = S.pi, ci = S.ci, routes = S.routes, steps = S.steps, work = S.work, dbg = S.dbg} or false}, {comment = false}):sub(1, 2400))"#;

/// TS line 1376.
pub const SULFUR_3: &str = r#"@FL@local goal for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "sulfur" and x.status ~= "CANCELLED" then goal = x end end local Fs = FL.fluids(goal.block) local nets, machines, made = 0, 0, 0 for _, F in ipairs(Fs) do if F.net_only then nets = nets + 1 else machines = machines + 1 if F.final == true then made = FL.find(s, F.machine.entity, F.machine.position, f, F).products_finished end end end local code, why, structural = FL.diagnose(rec, goal, true) rcon.print(helpers.table_to_json({nets = nets, machines = machines, made = made, code = code or "none", structural = structural == true, why = said(why) or "", measured = goal.tasks[#goal.tasks].measured}))"#;
