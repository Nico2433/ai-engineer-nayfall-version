-- Mining outposts (docs/plans/outposts.md commits 2-4): the `mine_patch` tool's goals (goal.outpost). Drills on
-- the connected patch at a position, sized from prototypes for a rate (items/s), a number of drills or the whole
-- patch, in one row of drill slots on one side of a belt, or two shifted rows (one each side) sharing the belt when
-- one row can't fit, the belt ending at an outlet: an inserter (two, with the belt bent, when one can't carry it)
-- into one new chest. Only the drills asked for are placed, on tiles of the selected patch, never where a drill's
-- mining area would reach another resource or another patch: the rest of the patch is left free.
-- Power and fuel are acceptance checks: electric drills (poles ranked by the drills they cover and by wire reach,
-- linked to a powered network with cells.pole_line) when a powered network is reachable, else burner drills each
-- fed fuel off a lane by a burner inserter, the lane's head chest the engineer keeps filled; the ore belt carries
-- ore only, so the chest does. Every blocker (NO_PATCH, NO_POWER_OR_FUEL, NO_ROOM, RATE_LIMIT) is said before
-- anything is built.
--
-- The site search is stepped like belt_line.lua's (goal.outpost.search, in storage): a bounded share a call,
-- no call over about 15 ms (test:outposts times each). Prototypes and the map only; every list is sorted, so every
-- peer chooses alike.
local util = require("scripts.core.util")
local frame = require("scripts.core.frame")
local goals = require("scripts.production.goals")
local reach = require("scripts.knowledge.reach")
local lines = require("scripts.production.lines")
local sources = require("scripts.knowledge.sources")
local plan = require("scripts.knowledge.plan")
local fluid_line = require("scripts.production.fluid_line")
local imports = require("scripts.knowledge.imports")
local jobs = require("scripts.job.jobs")
local M = {}

-- The patch is read in a window this far (tiles) round its seed, in boxes of BOX tiles a call.
local WINDOW, BOX = 48, 16
local FLOOD = 200 -- patch tiles flooded a call
local CORNERS = 600 -- patch tiles tried as a row's corner, nearest the seed first
local CHEAP, KEEP, FITS = 25, 40, 1 -- candidates ranked a call, kept, and checked in full a call
local SKIP, MAXLEN = 3, 14 -- drill slots skipped at most in a row, and a row's length in slots
local MAXN = 16 -- drills in one outpost at most
local LIFE = 2 * 3600 -- seconds the ore under a drill lasts at least, at its mining rate
local OUTLET_SHARE = 0.95 -- of an inserter's rate it takes off a belt's end
local EVAL, VERIFY_TICKS, VERIFY_SHARE = 120, 3600, 0.8
local FUEL_LOW, FUEL_HIGH = 10, 50
local MAX_STEPS = 20
local SEED_RADII = {12, 24, 36, 48, 64, 80, 96, 112, 128, 160, 200}
local SEED_LIST = 250 -- tiles read at the radius a patch is first found (the nearest of those is the seed)
local SEED_READ = 150 -- of them looked at a call
local KIT_READ = 3 -- inserter prototypes weighed a call
local OUTPOST_UNITS = 16 -- of the tick's shared budget (util.take; a unit is about 50 microseconds) one step takes
local ORDER, PICK = 400, 100 -- patch tiles bucketed a call, distance buckets read a call
local POLE = "small-electric-pole"
local ANCHORS = 6 -- network poles kept as places a power line may start from

-- Tile keys relative to the search's seed (set as every step starts), so they hold on any coordinate (the map reaches
-- 1,000,000 tiles) and everything in one search is within 1,024 tiles of it.
local OX, OY = 0, 0
local function key(x, y) return (x - OX + 1024) * 4096 + (y - OY + 1024) end
local function unkey(k) return math.floor(k / 4096) - 1024 + OX, k % 4096 - 1024 + OY end
local function entity_of(item)
  local p = prototypes.item[item]
  return p and p.place_result and p.place_result.name or item
end
local function item_for(entity)
  local proto = prototypes.entity[entity]
  local item = proto and proto.items_to_place_this and proto.items_to_place_this[1]
  return item and item.name or entity
end
local function present(surface, name, p)
  return surface.find_entities_filtered{name = name, position = p, radius = 0.6}[1]
end
local function rot(x, y, d)
  for _ = 1, d do x, y = -y, x end
  return x, y
end
local function inserter_toward(name, vx, vy)
  local drop = prototypes.entity[name].inserter_drop_position
  local x, y = drop.x or drop[1], drop.y or drop[2]
  for d = 0, 3 do
    if x * vx + y * vy > 0.5 then return d end
    x, y = -y, x
  end
  return 0
end
local function overlaps(a, b)
  return a.left_top.x < b.right_bottom.x and b.left_top.x < a.right_bottom.x and a.left_top.y < b.right_bottom.y
    and b.left_top.y < a.right_bottom.y
end

local frames
local function frame_list()
  if not frames then
    frames = {}
    for dir = 0, 3 do frames[#frames + 1] = frame.make(dir) end
  end
  return frames
end

-- Items a second one inserter moves off a belt's end (its swings a second times what it holds a swing).
local function inserter_rate(name, force)
  local p = prototypes.entity[name]
  local ok, rot_speed = pcall(function() return p.get_inserter_rotation_speed() end)
  if not (ok and rot_speed) then ok, rot_speed = pcall(function() return p.inserter_rotation_speed end) end
  rot_speed = ok and rot_speed and rot_speed > 0 and rot_speed or 0.013
  local ok_s, is_stack = pcall(function() return p.stack end)
  local stack = (ok_s and is_stack) and (1 + (force.stack_inserter_capacity_bonus or 0)) or (1 + (force.inserter_stack_size_bonus or 0))
  return rot_speed * 60 * math.max(1, stack) * OUTLET_SHARE
end

-- The resource entity prototype for a name given as an item (iron-ore) or a resource.
function M.resource_of(name, surface)
  local p = prototypes.entity[name]
  if p and p.type == "resource" then return p end
  -- (Of the resources giving it, the one this planet places first.)
  return plan.resource_for(name, surface and function(n) return imports.placed(surface.map_gen_settings, n) end or nil)
end

-- Whether any tile of `name` lies within `r` of `at` (one cheap call).
local GIVEN = 16
local function any_within(surface, name, at, r)
  return surface.count_entities_filtered{name = name, position = at, radius = r, limit = 1} > 0
end

-- One step of the seed search (a radius a call, growing): the tile nearest `at` in the first radius that holds any
-- (read up to SEED_LIST tiles of it: none lies inside the radius before, so they are the ring's). Returns the seed,
-- or false while looking, or nil when there is none. With `given` only tiles within GIVEN of the spot count.
local function seed_step(surface, O)
  local radii = O.at and {GIVEN} or SEED_RADII
  O.sr = O.sr or 1
  local r = radii[O.sr]
  if not r then return nil end
  local at = O.seed_from
  -- (The tiles of the ring are listed in one call and looked at SEED_READ a call, nearest kept: O.sj the cursor.)
  if O.sj then
    local best, bd = O.sbest, O.sd
    local list = O.slist
    local stop = math.min(#list, O.sj + SEED_READ * 2 - 1)
    for i = O.sj, stop, 2 do
      local x, y = list[i], list[i + 1]
      local d = (x + 0.5 - at.x) ^ 2 + (y + 0.5 - at.y) ^ 2
      if not bd or d < bd or (d == bd and (x < best.x or (x == best.x and y < best.y))) then best, bd = {x = x, y = y}, d end
    end
    O.sbest, O.sd, O.sj = best, bd, stop + 1
    if O.sj > #list then
      O.sj, O.slist, O.sbest, O.sd = nil, nil, nil, nil
      return best
    end
    return false
  end
  if any_within(surface, O.resource, at, r) then
    O.slist, O.sj = {}, 1
    for _, t in ipairs(surface.find_entities_filtered{name = O.resource, position = at, radius = r, limit = SEED_LIST}) do
      local pos = t.position
      O.slist[#O.slist + 1], O.slist[#O.slist + 2] = math.floor(pos.x), math.floor(pos.y)
    end
    return false
  end
  O.sr = O.sr + 1
  return false
end

-- The hand-built way round a blocker, said only for a resource a drill mines without a fluid into items. It is one drill
-- and a chest: not an outpost, and nothing fuels, powers or measures it.
local function by_hand(drill)
  return "; by hand instead: place (item " .. (drill or "a drill that mines it") .. ", on the patch, output = \"chest\"), " ..
    "one drill and chest, not an outpost: you keep it fueled or powered, no rate promised"
end

-- Why an outpost takes none of a resource with these products, or nil when it is the one item it handles.
local function product_blocker(name, products)
  if #products == 0 then return name .. " gives no products to put in an outpost's chest" end
  if #products == 1 and products[1].type == "item" then return nil end
  local names, items = {}, true
  for _, p in ipairs(products) do
    names[#names + 1] = p.name
    if p.type ~= "item" then items = false end
  end
  if not items then
    return name .. " gives " .. (#products ~= 1 and "more than one product, not all items" or "a fluid") .. ", not the one item an ore-only chest takes"
  end
  return name .. " gives more than one product (" .. table.concat(names, ", ") .. "): an outpost's belt, outlet, rate sizing and " ..
    "output check handle one item only, so mixed output isn't supported yet" .. by_hand() .. " (the chest collects the mix)"
end

-- A new outpost goal (the mine_patch tool): `args` {resource, per_second | drills | whole, x, y}. NO_PATCH is
-- said at once (no tile of the resource where asked); the rest is planned by the engineer's goal work.
-- Returns the goal and whether it already existed.
function M.add(rec, args)
  local e = rec.entity
  local surface = e.surface
  local res = M.resource_of(args.resource, surface)
  if not res then util.fail("No ore patch resource called " .. tostring(args.resource) .. "." .. util.did_you_mean(args.resource)) end
  local home = (rec.auto and rec.auto.home) or e.position
  local at = args.x and {x = args.x, y = args.y} or {x = home.x, y = home.y}
  local mode = args.drills and ("d" .. args.drills) or args.whole and "whole" or string.format("r%.3f", args.rate_s)
  local key_ = "mine:" .. res.name .. ":" .. surface.name .. ":" .. (args.x and (math.floor(args.x) .. "," .. math.floor(args.y)) or "-") .. ":" .. mode
  for _, goal in ipairs(goals.list(rec.id)) do
    if goal.key == key_ and goal.status ~= "CANCELLED" and goal.status ~= "BLOCKED" then
      if goal.status == "PAUSED" then goal.status, goal.reason = goal.paused_from or "ACTIVE", nil end
      return goal, true
    end
    -- (A blocked one is planned again: the world may have changed.)
    if goal.key == key_ and goal.status == "BLOCKED" then goal.status = "CANCELLED" goals.touch(goal, rec.id) end
  end
  local props = res.mineable_properties
  local product = props and props.products and props.products[1]
  -- (The reach tables built here, in the tool's call, not in the first step of the stepped search.)
  reach.drills(res.resource_category)
  local O = {resource = res.name, product = product and product.name or res.name, at = args.x and at or nil, rate_s = args.rate_s,
    drills_asked = args.drills, whole = args.whole or nil, home = {x = home.x, y = home.y}, seed_from = {x = at.x, y = at.y}}
  local goal = {key = key_, kind = "outpost", item = O.product, rate = (args.rate_s or 0) * 60, origin = "PLAYER", root_origin = "PLAYER",
    status = "ACTIVE", created = game.tick, surface = surface.name, made = 0, units = {}, samples = {}, outpost = O,
    trace = {"outpost: mine " .. res.name .. (args.x and (" at (" .. math.floor(args.x) .. "," .. math.floor(args.y) .. ")") or " nearest home") ..
      (args.drills and (", " .. args.drills .. " drills") or args.whole and ", as many drills as one belt takes" or string.format(", %.2f %s/s", args.rate_s, O.product)) ..
      ", into a new chest"}}
  goal.tasks = {
    {kind = "BUILD", target = res.name, item = O.product, rate = goal.rate, count = 1, executor = "outpost"},
    {kind = "VERIFY", target = O.product, rate = goal.rate, outpost = true},
  }
  goals.add_custom(rec, goal)
  -- What an ore-only chest can't take, and NO_PATCH, before anything else: cheap looks (the seed is found by the steps).
  local products = props and props.products or {}
  local mixed = product_blocker(res.name, products)
  if props and props.required_fluid then
    goals.block(rec, goal, "UNSUPPORTED", res.name .. " needs " .. props.required_fluid .. " to mine, which an outpost doesn't bring yet")
  elseif mixed then
    goals.block(rec, goal, "UNSUPPORTED", mixed)
  elseif not any_within(surface, res.name, at, args.x and GIVEN or SEED_RADII[#SEED_RADII]) then
    goals.block(rec, goal, "NO_PATCH", args.x
      and ("no " .. res.name .. " within " .. GIVEN .. " tiles of (" .. math.floor(args.x) .. "," .. math.floor(args.y) .. ")")
      or ("no " .. res.name .. " patch within " .. SEED_RADII[#SEED_RADII] .. " tiles of " .. serpent.line(util.pos(at)) .. " on " .. surface.name))
  end
  return goal, false
end

---------------------------------------------------------------------------
-- The kit: the drill, power or fuel, the belt and outlet, and how many drills

-- Block with a code: the step's three results.
local function no(code, text) return nil, code, text end

-- The drills that could mine `res` here (by prototype), by kind, best first.
local function candidates(surface, res)
  local cands = {electric = {}, burner = {}}
  for _, d in ipairs(reach.drills(res.resource_category)) do
    local p = prototypes.entity[d.entity]
    if p and p.vector_to_place_result and (p.tile_width or 0) >= 2 and p.tile_width == p.tile_height
        and (p.mining_speed or 0) > 0 and reach.surface_ok(p, surface) then
      local kind = p.burner_prototype and "burner" or (p.electric_energy_source_prototype and "electric") or nil
      if kind then
        table.insert(cands[kind], {item = d.item, entity = d.entity, speed = p.mining_speed, w = p.tile_width, radius = p.mining_drill_radius})
      end
    end
  end
  for _, list in pairs(cands) do
    table.sort(list, function(a, b)
      if a.speed ~= b.speed then return a.speed > b.speed end
      return a.item < b.item
    end)
  end
  return cands
end

-- First call: whether a powered network is near the patch (`O.pre.from`: its nearest pole).
local function pick_stage(rec, goal, C)
  local O, e = goal.outpost, rec.entity
  local res = prototypes.entity[O.resource]
  if res.mineable_properties.required_fluid then
    return no("NO_POWER_OR_FUEL", O.resource .. " needs " .. res.mineable_properties.required_fluid .. " to mine, which an outpost doesn't bring yet")
  end
  local mixed = product_blocker(O.resource, res.mineable_properties.products or {})
  if mixed then return no("UNSUPPORTED", mixed) end
  local seed = O.seed
  -- (The drills that could mine it, then, a call on, the powered network's poles nearest the patch: each is long alone.)
  if not O.pre_state then
    local cands = candidates(e.surface, res)
    O.pre_net, O.pre_state = #cands.electric > 0 and not O.no_net, 1
    return false
  end
  -- (A few poles: the line to the field is tried from each. cells.network_poles in slices, `anchors_step`.)
  local from = {}
  if O.pre_net then
    from = C.anchors_step(rec, O, "net", {x = seed.x + 0.5, y = seed.y + 0.5}, ANCHORS)
    if not from then return false end
  end
  O.pre_state, O.pre_net = nil, nil
  O.pre = {from = from[1], anchors = from}
  return true
end

-- Second call: the drill the engineer can have and what powers or fuels it: electric with a network, else burner with
-- the world's fuel (whether the engineer can have a drill: it holds one, or its recipe is enabled and makeable).
local function drill_stage(rec, goal)
  local O, e = goal.outpost, rec.entity
  local surface, force = e.surface, e.force
  local res = prototypes.entity[O.resource]
  local cands = candidates(surface, res)
  local ctx
  local function can_have(d)
    local r = force.recipes[d.item]
    if e.get_item_count(d.item) > 0 then return true end
    if not (r and r.enabled) then return false end
    ctx = ctx or reach.context(force, surface, O.home)
    return reach.makeable(ctx, d.item)
  end
  local function first(kind)
    for _, d in ipairs(cands[kind]) do if can_have(d) then return d end end
  end
  local mode, fuel, why, drill
  drill = O.pre.from and first("electric")
  if drill then
    mode = "electric"
  else
    drill = first("burner")
    if drill then
      fuel = goals.burner_fuel(prototypes.entity[drill.entity], surface, force, O.home)
      if fuel then mode = "burner" else why = "nothing here fuels a " .. drill.item end
    end
    if not mode then
      return no("NO_POWER_OR_FUEL", (O.route_why and ("the electric drills can't be powered (" .. O.route_why .. ")") or
        ("no powered electric network within 200 tiles of the " .. O.resource .. " patch" .. (#cands.electric > 0 and "" or " (and no electric drill can mine it)"))) .. ", and " ..
        (drill and why or ("no burner drill for " .. O.resource .. " can be made here yet")))
    end
  end
  O.pre = {mode = mode, fuel = fuel, drill = drill, from = O.pre.from, anchors = O.pre.anchors}
  return true
end

-- Electric didn't work out (no line reaches the field, no electric inserter): the search starts again with burner drills
-- (true), or false when it already has.
local function to_burner(goal, why)
  local O = goal.outpost
  if O.no_net then return false end
  O.no_net, O.route_why = true, why
  goal.trace[#goal.trace + 1] = "electric drills can't be powered (" .. why .. "): trying burner drills fed fuel off a lane"
  O.mode, O.pre, O.search, O.fuel, O.kit, O.poles_from, O.anchors = nil, nil, nil, nil, nil, nil, nil
  O.kit_belt, O.kit_b, O.kit_tmp, O.kit_ins, O.kit_names, O.kit_i, O.kit_ins_best, O.kit_rate, O.kit_step = nil, nil, nil, nil, nil, nil, nil, nil, nil
  return true
end

-- Second half: the kit, the belt, the sizes (from what the first half picked).
local function kit_stage(rec, goal, C)
  local O, e = goal.outpost, rec.entity
  local surface, force = e.surface, e.force
  local res = prototypes.entity[O.resource]
  local props = res.mineable_properties
  local ctx = reach.context(force, surface, O.home)
  local mode, fuel, drill = O.pre.mode, O.pre.fuel, O.pre.drill
  local dp = prototypes.entity[drill.entity]
  -- The kit: electric drills take an electric inserter (the best here) and poles; burner ones the world's burner
  -- inserter and no poles.
  -- (The world's kit, a call to itself: cold it takes 2 ms.)
  local kitb = O.kit_b
  if not kitb then
    O.kit_step = O.kit_step or {}
    O.kit_b = goals.cell_kit(force, false, ctx, O.kit_step)
    if O.kit_b then O.kit_step = nil end
    return "more"
  end
  local kit = O.kit_tmp -- (the kit chosen on an earlier call: the belt and the sizes are the next)
  if not kit then
  if mode == "electric" and not O.kit_ins then
    -- (The best electric inserter the engineer can have, KIT_READ inserter prototypes a call (sorted, the same on every
    -- peer); the rest of the kit the call after.)
    if not O.kit_names then
      local names = {}
      for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = "inserter"}})) do names[#names + 1] = name end
      table.sort(names)
      O.kit_names, O.kit_i = names, 1
    end
    local ins, rate = O.kit_ins_best, O.kit_rate
    for _ = 1, KIT_READ do
      local name = O.kit_names[O.kit_i]
      if not name then break end
      O.kit_i = O.kit_i + 1
      local ip = prototypes.entity[name]
      local item = ip.items_to_place_this and ip.items_to_place_this[1]
      local pick = ip.inserter_pickup_position
      local far = pick and math.max(math.abs(pick.x or pick[1] or 0), math.abs(pick.y or pick[2] or 0)) > 1.5
      local rr = item and force.recipes[item.name]
      if item and not far and not ip.burner_prototype and ip.electric_energy_source_prototype and not ip.hidden
          and (e.get_item_count(item.name) > 0 or (rr and rr.enabled and reach.makeable(ctx, item.name))) then
        local v = inserter_rate(name, force)
        if not rate or v > rate or (v == rate and name < ins) then ins, rate = name, v end
      end
    end
    O.kit_ins_best, O.kit_rate = ins, rate
    if O.kit_names[O.kit_i] then return "more" end
    O.kit_names, O.kit_i, O.kit_ins_best, O.kit_rate = nil, nil, nil, nil
    if not ins then
      -- (No electric inserter to be had: the same as no power.)
      if to_burner(goal, "no electric inserter can be made here") then return "again" end
      return no("NO_POWER_OR_FUEL", "no electric inserter can be made here for the outlet, and no burner drills work out either")
    end
    O.kit_ins = ins
    return "more"
  elseif mode == "electric" then
    kit = {inserter = O.kit_ins, chest = kitb.chest, pole = goals.VANILLA_KIT.pole}
    O.kit_ins = nil
  else
    if kitb.pole or not prototypes.entity[kitb.inserter].burner_prototype then
      return no("NO_POWER_OR_FUEL", "no burner inserter can be made here to feed the " .. drill.item .. "s their " .. fuel)
    end
    kit = kitb
  end
  end
  if not O.kit_tmp then O.kit_tmp = kit; return "more" end
  local per = drill.speed / (props.mining_time or 1) * (sources.yield(O.resource, O.product) > 0 and sources.yield(O.resource, O.product) or 1)
    * (1 + (force.mining_drill_productivity_bonus or 0))
  local one = inserter_rate(kit.inserter, force)
  local cap = 2 * one
  local n
  -- (The most drills one outpost takes: the outlet's limit or MAXN, whichever is less. None when one drill alone mines more
  -- than both inserters take: never clamped to one.)
  local most = math.min(MAXN, math.floor(cap / per + 1e-9))
  if most < 1 then
    return no("RATE_LIMIT", "one " .. drill.item .. " mines " .. string.format("%.2f", per) .. " " .. O.product .. "/s, more than the two " .. kit.inserter ..
      "s into one chest take off the belt (" .. string.format("%.2f", cap) .. "/s): no outpost of this drill can be built here yet")
  end
  if O.drills_asked then n = O.drills_asked
  elseif O.whole then n = most
  else n = math.max(1, math.ceil(O.rate_s / per - 1e-9)) end
  if n > most then
    return no("RATE_LIMIT", n .. " " .. drill.item .. "s mine " .. string.format("%.2f", n * per) .. " " .. O.product .. "/s, more than one outpost's chest takes (" ..
      (most < MAXN and ("the two " .. kit.inserter .. "s into it move " .. string.format("%.2f", cap) .. "/s") or (MAXN .. " drills")) ..
      "): ask for at most " .. string.format("%.2f", most * per) .. "/s (" .. most .. " drills)")
  end
  -- (The belt: a call to itself, the first time it asks what can be made it is long.)
  if not O.kit_belt then
    local belt, bwhy, bcode = lines.pick_belt(force, ctx, n * per, function(item) return e.get_item_count(item) > 0 end)
    if not belt then
      -- (No belt at all keeps the code RATE_LIMIT, one of those the tool's description lists.)
      if bcode == "NO_BELT" then bwhy = "no belt available (a lower rate won't help): " .. bwhy .. by_hand(drill.item) end
      return no("RATE_LIMIT", bwhy)
    end
    O.kit_belt = belt
    return "more"
  end
  local belt = O.kit_belt
  -- Where each side's drills drop (their prototype's vector, turned to the side's direction), in the drill's own
  -- terms: the drop must land on the belt row.
  local w = drill.w
  local vec = dp.vector_to_place_result
  local vx, vy = vec.x or vec[1], vec.y or vec[2]
  local drop = {}
  for side = 1, 2 do
    local rx, ry = rot(vx, vy, side == 1 and 2 or 0)
    local cy = side == 1 and w / 2 or (w + 1 + w / 2)
    if math.floor(cy + ry) ~= w then
      return no("NO_ROOM", "a " .. drill.item .. " doesn't drop onto a belt beside it (its drop point is off the belt row)")
    end
    drop[side] = {rx, ry}
  end
  O.mode, O.fuel, O.kit, O.n, O.per = mode, fuel, kit, n, per
  O.drill = {item = drill.item, entity = drill.entity, w = w, radius = drill.radius}
  O.w, O.drop = w, drop
  O.belt, O.belt_item = belt.entity, belt.item
  O.outlet_n = (n * per > one + 1e-9) and 2 or 1
  O.cap = cap
  O.expect_s = n * per
  O.min_ore = math.ceil(drill.speed / (props.mining_time or 1) * LIFE)
  O.poles_from = mode == "electric" and O.pre.from or nil
  O.anchors = mode == "electric" and O.pre.anchors or nil
  O.pre, O.kit_b, O.kit_belt, O.kit_tmp = nil, nil, nil, nil
  return true
end

---------------------------------------------------------------------------
-- The layout of a candidate (origin tile c, frame f, drill slots)

-- Tiles (keys) a building covers at p facing dir.
local function tiles_of(name, p, dir, into)
  local proto = prototypes.entity[name]
  local tw, th = proto.tile_width or 1, proto.tile_height or 1
  if dir == 1 or dir == 3 then tw, th = th, tw end
  local x0, y0 = math.floor(p.x - tw / 2 + 0.01), math.floor(p.y - th / 2 + 0.01)
  for x = x0, x0 + tw - 1 do
    for y = y0, y0 + th - 1 do into[key(x, y)] = true end
  end
  return into
end

-- The parts of one candidate as {entity, position, direction}, in the order they go up, plus `drills`,
-- `chest`, `fuel_chests`, the poles' sites to choose among and the layout's core box. Pure geometry: nothing is
-- read from the map here.
local function assemble(O, cand)
  local m = frame_list()[cand.f]
  local o = {x = cand.x, y = cand.y}
  local w = O.w
  local function at(lx, ly) return {x = o.x + m[1] * lx + m[2] * ly, y = o.y + m[3] * lx + m[4] * ly} end
  local function dir(d) return frame.dir(m, d) end
  local ins = O.kit.inserter
  local L = {parts = {}, taken = {}, drills = {}, fuel_chests = {}, core = nil}
  local function add(entity, p, d) L.parts[#L.parts + 1] = {entity, p, d}; tiles_of(entity, p, d, L.taken) end
  local tx0, tx1
  local sides = {}
  for _, s in ipairs(cand.slots) do
    local side = s[2]
    sides[side] = sides[side] or {}
    local cx = w * s[1] + w / 2
    local cy = side == 1 and w / 2 or (w + 1 + w / 2)
    add(O.drill.entity, at(cx, cy), dir(side == 1 and 2 or 0))
    L.drills[#L.drills + 1] = at(cx, cy)
    local t = math.floor(cx + O.drop[side][1])
    tx0, tx1 = math.min(tx0 or t, t), math.max(tx1 or t, t)
    sides[side][#sides[side] + 1] = s[1]
  end
  local bdir = dir(1)
  local last = O.outlet_n == 2 and tx1 + 2 or tx1
  for t = tx0, last do
    local d = bdir
    if O.outlet_n == 2 and t == last then d = dir(2) end
    add(O.belt, at(t + 0.5, w + 0.5), d)
  end
  local chest
  if O.outlet_n == 2 then
    add(O.belt, at(tx1 + 2.5, w + 1.5), dir(2))
    add(O.belt, at(tx1 + 2.5, w + 2.5), bdir)
    add(O.belt, at(tx1 + 3.5, w + 2.5), bdir)
    add(O.belt, at(tx1 + 4.5, w + 2.5), bdir)
    chest = at(tx1 + 4.5, w + 0.5)
    L.outlets = {{at(tx1 + 3.5, w + 0.5), inserter_toward(ins, frame.vec(m, 1, 0))},
      {at(tx1 + 4.5, w + 1.5), inserter_toward(ins, frame.vec(m, 0, -1))}}
  else
    chest = at(tx1 + 2.5, w + 0.5)
    L.outlets = {{at(tx1 + 1.5, w + 0.5), inserter_toward(ins, frame.vec(m, 1, 0))}}
  end
  L.chest = chest
  add(entity_of(O.kit.chest), chest, 0)
  -- Burner drills: a fuel lane a side, an inserter a drill, a chest and an inserter at the lane's head.
  if O.mode == "burner" then
    for side = 1, 2 do
     local ks = sides[side]
     if ks then
      table.sort(ks)
      local yi = side == 1 and -0.5 or (2 * w + 1.5)
      local yb = side == 1 and -1.5 or (2 * w + 2.5)
      local toward = side == 1 and inserter_toward(ins, frame.vec(m, 0, 1)) or inserter_toward(ins, frame.vec(m, 0, -1))
      local fx0, fx1 = w * ks[1], w * ks[#ks]
      for t = fx0, fx1 do add(O.belt, at(t + 0.5, yb), dir(1)) end
      for _, k in ipairs(ks) do L.feeds = L.feeds or {}; L.feeds[#L.feeds + 1] = {at(w * k + 0.5, yi), toward} end
      local head = at(fx0 - 1.5, yb)
      L.fuel_chests[#L.fuel_chests + 1] = head
      add(entity_of(O.kit.chest), head, 0)
      L.heads = L.heads or {}
      L.heads[#L.heads + 1] = {at(fx0 - 0.5, yb), inserter_toward(ins, frame.vec(m, 1, 0))}
     end
    end
    for _, f in ipairs(L.feeds) do add(ins, f[1], f[2]) end
    for _, hd in ipairs(L.heads) do add(ins, hd[1], hd[2]) end
  end
  for _, o_ in ipairs(L.outlets) do add(ins, o_[1], o_[2]) end
  -- (The core box: what the poles must stay out of, and the pole sites' frame.)
  local x0, y0, x1, y1
  for k in pairs(L.taken) do
    local tx, ty = unkey(k)
    x0, y0, x1, y1 = math.min(x0 or tx, tx), math.min(y0 or ty, ty), math.max(x1 or tx, tx), math.max(y1 or ty, ty)
  end
  L.core = {left_top = {x = x0, y = y0}, right_bottom = {x = x1 + 1, y = y1 + 1}}
  L.at, L.sides, L.tx0, L.tx1 = at, sides, tx0, tx1
  return L
end

-- Poles for electric drills: ranked by the drills still uncovered a pole's supply area reaches, then by being in
-- wire reach of a pole already chosen, then by the shorter wire; sites on the two rows outside each used side (and
-- round the outlet for its inserters). nil and why when a drill or an inserter can't be covered.
local function choose_poles(surface, force, O, L, wire, avoid)
  local pp = prototypes.entity[POLE]
  local ok_s, supply = pcall(function() return pp.get_supply_area_distance() end)
  supply = ok_s and supply or 2.5
  local w = O.w
  local targets = {} -- boxes to cover: {left, top, right, bottom}
  local half = w / 2
  for _, d in ipairs(L.drills) do targets[#targets + 1] = {d.x - half, d.y - half, d.x + half, d.y + half} end
  for _, o_ in ipairs(L.outlets) do targets[#targets + 1] = {o_[1].x - 0.5, o_[1].y - 0.5, o_[1].x + 0.5, o_[1].y + 0.5, outlet = true} end
  -- Site candidates (map tile centers), nearest-the-row first.
  local sites, seen = {}, {}
  local function site(lx, ly)
    local p = L.at(lx, ly)
    local kx = math.floor(p.x) .. "," .. math.floor(p.y)
    if not seen[kx] and not L.taken[key(math.floor(p.x), math.floor(p.y))] then
      seen[kx] = true
      sites[#sites + 1] = {x = math.floor(p.x) + 0.5, y = math.floor(p.y) + 0.5}
    end
  end
  for side = 1, 2 do
    local ks = L.sides[side]
    for t = ks and (w * ks[1] - 2) or 1, ks and (w * ks[#ks] + w + 1) or 0 do
      for _, row in ipairs(side == 1 and {-1, -2} or {2 * w + 1, 2 * w + 2}) do site(t + 0.5, row + 0.5) end
    end
  end
  -- Around each outlet inserter (any side not taken).
  for _, o_ in ipairs(L.outlets) do
    local c = o_[1]
    for dx = -2, 2 do
      for dy = -2, 2 do
        local px, py = math.floor(c.x) + dx, math.floor(c.y) + dy
        if not L.taken[key(px, py)] and not seen[px .. "," .. py] then
          seen[px .. "," .. py] = true
          sites[#sites + 1] = {x = px + 0.5, y = py + 0.5}
        end
      end
    end
  end
  local function covers(s, t) return s.x + supply > t[1] and s.x - supply < t[3] and s.y + supply > t[2] and s.y - supply < t[4] end
  -- (What each site covers, once: the picks below only count.)
  local live = {}
  for _, s in ipairs(sites) do
    s.cov, s.k = {}, s.x .. "," .. s.y
    for i, t in ipairs(targets) do if covers(s, t) then s.cov[#s.cov + 1] = i end end
    if #s.cov > 0 then live[#live + 1] = s end
  end
  local chosen, bad = {}, {}
  local left = {}
  for i = 1, #targets do left[i] = true end
  local remaining = #targets
  local prev
  -- (The distance of each site to the nearest pole chosen so far is kept as poles are chosen, not made again from every pole for every site
  -- each round; squared distances rank the same as distances, so the choice is the one the ranking always made.)
  for _, s in ipairs(live) do s.near2 = 1e18 end
  local wire2 = wire * wire
  while remaining > 0 do
    local best, bn, bl, bd2
    for _, s in ipairs(live) do
      if not bad[s.k] then
        local n = 0
        for _, i in ipairs(s.cov) do if left[i] then n = n + 1 end end
        if n > 0 then
          local linked = (#chosen == 0 or s.near2 <= wire2) and 1 or 0
          local d2 = 0
          if prev then
            local dx, dy = prev.x - s.x, prev.y - s.y
            d2 = dx * dx + dy * dy
          end
          -- (Ranked: covers more, in wire reach, shorter wire, then by position.)
          local better = false
          if not best then better = true
          elseif n ~= bn then better = n > bn
          elseif linked ~= bl then better = linked > bl
          elseif d2 ~= bd2 then better = d2 < bd2
          elseif s.x ~= best.x then better = s.x < best.x
          elseif s.y ~= best.y then better = s.y < best.y end
          if better then best, bn, bl, bd2 = s, n, linked, d2 end
        end
      end
    end
    if not best then return nil, "a pole can't reach every drill and inserter" end
    local blocked = false
    for _, a in ipairs(avoid) do
      if best.x + 0.5 > a.left_top.x and best.x - 0.5 < a.right_bottom.x and best.y + 0.5 > a.left_top.y and best.y - 0.5 < a.right_bottom.y then blocked = true end
    end
    if blocked or not util.can_build(surface, force, POLE, best, 0) or not fluid_line.warm(surface, POLE, best, 0) then
      bad[best.k] = true
    else
      chosen[#chosen + 1] = {x = best.x, y = best.y}
      for _, t in ipairs(live) do
        local dx, dy = best.x - t.x, best.y - t.y
        local d2 = dx * dx + dy * dy
        if d2 < t.near2 then t.near2 = d2 end
      end
      prev = best
      for _, i in ipairs(best.cov) do
        if left[i] then left[i] = nil; remaining = remaining - 1 end
      end
    end
  end
  return chosen
end

-- Joins the chosen poles into one piece and to the powered network: pole lines (cells.pole_line) between pieces and
-- from the nearest network pole. The new poles, or nil and why.
local function link_poles(e, C, O, L, chosen, avoid)
  local wire = C.wire_reach() - 0.5
  local boxes = {L.core}
  for _, a in ipairs(avoid) do boxes[#boxes + 1] = a end
  for _, p in ipairs(chosen) do boxes[#boxes + 1] = {left_top = {x = p.x - 0.5, y = p.y - 0.5}, right_bottom = {x = p.x + 0.5, y = p.y + 0.5}} end
  local extra = {}
  local function all()
    local out = {}
    for _, p in ipairs(chosen) do out[#out + 1] = p end
    for _, p in ipairs(extra) do out[#out + 1] = p end
    return out
  end
  -- Pieces (union by wire reach), joined nearest pair first.
  for _ = 1, 8 do
    local pts = all()
    local comp, ncomp = {}, 0
    for i = 1, #pts do
      if not comp[i] then
        ncomp = ncomp + 1
        comp[i] = ncomp
        local stack = {i}
        while #stack > 0 do
          local a = table.remove(stack)
          for j = 1, #pts do
            if not comp[j] and util.distance(pts[a], pts[j]) <= wire then comp[j] = ncomp; stack[#stack + 1] = j end
          end
        end
      end
    end
    if ncomp == 1 then break end
    local ba, bb, bd
    for i = 1, #pts do
      for j = i + 1, #pts do
        if comp[i] ~= comp[j] then
          local d = util.distance(pts[i], pts[j])
          if not bd or d < bd then ba, bb, bd = pts[i], pts[j], d end
        end
      end
    end
    local line = C.pole_line(e, ba, bb, wire, boxes)
    if not line then return nil, "no room for the poles to join across the field" end
    for _, p in ipairs(line) do
      extra[#extra + 1] = p
      boxes[#boxes + 1] = {left_top = {x = p.x - 0.5, y = p.y - 0.5}, right_bottom = {x = p.x + 0.5, y = p.y + 0.5}}
    end
  end
  -- To the network: from its poles nearest the field (up to three tried, each from its nearest field pole, the straight and
  -- the bent runs cells.pole_line makes), the first line that can be laid.
  local pts = all()
  local tried = {}
  for _, from in ipairs(O.anchors or {O.poles_from}) do
    local near, nd
    for _, p in ipairs(pts) do
      local d = util.distance(from, p)
      if not nd or d < nd then near, nd = p, d end
    end
    tried[#tried + 1] = {from = from, near = near, d = nd}
  end
  table.sort(tried, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    if a.from.x ~= b.from.x then return a.from.x < b.from.x end
    return a.from.y < b.from.y
  end)
  for i = 1, math.min(#tried, 3) do
    local t = tried[i]
    if t.d <= wire then return extra end
    local line = C.pole_line(e, t.from, t.near, wire, boxes)
    if line then
      for _, p in ipairs(line) do extra[#extra + 1] = p end
      return extra
    end
  end
  return nil, "no pole line from the powered network reaches the field (" .. math.min(#tried, 3) .. " starting poles tried)"
end

---------------------------------------------------------------------------
-- The stepped search

local function stage_scan(rec, goal, S)
  local O = goal.outpost
  local surface = rec.entity.surface
  local b = S.boxes[S.bi]
  local area = {{b[1], b[2]}, {b[1] + BOX, b[2] + BOX}}
  for _, r in ipairs(surface.find_entities_filtered{area = area, type = "resource"}) do
    local x, y = math.floor(r.position.x), math.floor(r.position.y)
    if r.name == O.resource then S.ore[key(x, y)] = r.amount else S.foreign[key(x, y)] = true end
  end
  for _, x in ipairs(surface.find_entities_filtered{area = area, type = util.PASSABLE, invert = true}) do
    local bb = x.bounding_box
    for tx = math.floor(bb.left_top.x + 0.01), math.ceil(bb.right_bottom.x - 0.01) - 1 do
      for ty = math.floor(bb.left_top.y + 0.01), math.ceil(bb.right_bottom.y - 0.01) - 1 do S.blocked[key(tx, ty)] = true end
    end
  end
  S.bi = S.bi + 1
  if S.bi > #S.boxes then S.stage = "flood" end
end

local function stage_flood(S, O)
  local budget = FLOOD
  local head = S.head
  local q = S.queue
  while head <= #q and budget > 0 do
    local k = q[head]
    head = head + 1
    local x, y = unkey(k)
    budget = budget - 1
    for dx = -1, 1 do
      for dy = -1, 1 do
        local nk = key(x + dx, y + dy)
        if S.ore[nk] and not S.patch[nk] then S.patch[nk] = true; S.size = S.size + 1; q[#q + 1] = nk end
      end
    end
  end
  S.head = head
  if head > #q then
    -- (Tiles of the resource not in the patch: another patch, in the way of a drill's area as another resource is.)
    for k in pairs(S.ore) do
      if not S.patch[k] then S.foreign[k] = true end
    end
    S.stage, S.oi, S.bk, S.bmax = "order", 1, {}, 0
  end
end

-- The patch's tiles by squared distance from the seed (buckets, a share of them a call: no sort of the whole patch)...
local function stage_order(S)
  local q, sx, sy = S.queue, S.seed.x + 0.5, S.seed.y + 0.5
  local budget = ORDER
  while S.oi <= #q and budget > 0 do
    local x, y = unkey(q[S.oi])
    S.oi, budget = S.oi + 1, budget - 1
    local d = math.floor((x + 0.5 - sx) ^ 2 + (y + 0.5 - sy) ^ 2)
    local b = S.bk[d]
    if not b then b = {}; S.bk[d] = b end
    b[#b + 1] = x
    b[#b + 1] = y
    if d > S.bmax then S.bmax = d end
  end
  if S.oi > #q then S.stage, S.pd, S.list = "pick", 0, {} end
end

-- ...then read nearest first (each bucket by position) until CORNERS tiles: the corners tried, nearest the seed first.
local function stage_pick(S, O)
  local reads = 0
  while S.pd <= S.bmax and #S.list < CORNERS and reads < PICK do
    local b = S.bk[S.pd]
    S.pd, reads = S.pd + 1, reads + 1
    if b then
      local tiles = {}
      for i = 1, #b, 2 do tiles[#tiles + 1] = {x = b[i], y = b[i + 1]} end
      table.sort(tiles, function(a, c) if a.x ~= c.x then return a.x < c.x end return a.y < c.y end)
      for _, t in ipairs(tiles) do
        if #S.list < CORNERS then S.list[#S.list + 1] = t end
      end
    end
  end
  if S.pd > S.bmax or #S.list >= CORNERS then
    S.bk = nil
    S.stage = "rank"
    S.i, S.f, S.cands = 1, 1, {}
    S.need_avoid = true
    S.phase = O.whole and 2 or 1
  end
end

-- Whether a drill centred at map (cx, cy) can stand: nothing built on its footprint, ore of the patch in its mining
-- area and nothing else of any resource or other patch there (nor off the scanned window), the ore enough to last.
-- The ore amount, or nil.
local function usable(O, S, cx, cy)
  local w = O.w
  local fx = math.floor(cx - w / 2 + 0.01)
  local fy = math.floor(cy - w / 2 + 0.01)
  for x = fx, fx + w - 1 do
    for y = fy, fy + w - 1 do if S.blocked[key(x, y)] then return nil end end
  end
  local r = O.drill.radius
  local x0, x1, y0, y1 = math.floor(cx - r), math.floor(cx + r), math.floor(cy - r), math.floor(cy + r)
  if x0 < S.x0 or y0 < S.y0 or x1 >= S.x1 or y1 >= S.y1 then return nil end
  local n, amount = 0, 0
  for x = x0, x1 do
    for y = y0, y1 do
      local k = key(x, y)
      if S.foreign[k] then return nil end
      if S.patch[k] then
        n = n + 1
        local a = S.ore[k]
        amount = amount + (a == true and 1e9 or a)
      end
    end
  end
  if n == 0 or amount < O.min_ore then return nil end
  return amount
end

local function stage_rank(O, S, fl)
  local need = O.n
  local cheap = 0
  local w = O.w
  while S.i <= #S.list do
    local c = S.list[S.i]
    local fi = S.f
    S.f = S.f + 1
    if S.f > #fl then S.f, S.i = 1, S.i + 1 end
    cheap = cheap + 1
    local m = fl[fi]
    local slots, ore, gap = {}, 0, 0
    local k = 0
    while #slots < need and k < MAXLEN do
      local got = false
      for side = 1, (S.phase == 1 and 1 or 2) do
        local cx = w * k + w / 2
        local cy = side == 1 and w / 2 or (w + 1 + w / 2)
        local px, py = c.x + m[1] * cx + m[2] * cy, c.y + m[3] * cx + m[4] * cy
        local a = usable(O, S, px, py)
        if a then
          slots[#slots + 1] = {k, side}
          ore = ore + a
          got = true
          if #slots >= need then break end
        end
      end
      if k == 0 and not got then break end
      gap = got and 0 or gap + 1
      if gap > SKIP then break end
      k = k + 1
    end
    S.best_n = math.max(S.best_n or 0, #slots)
    local clear = true
    if #slots > 0 and #S.avoid > 0 then
      -- (The row's room roughly: its slots, the belt, the fuel lanes and the outlet, in the frame.)
      local span = slots[#slots][1] + 1
      local ax, ay = c.x + m[1] * -1 + m[2] * -2, c.y + m[3] * -1 + m[4] * -2
      local bx, by = c.x + m[1] * (w * span + 5) + m[2] * (2 * w + 2), c.y + m[3] * (w * span + 5) + m[4] * (2 * w + 2)
      local quick = {left_top = {x = math.min(ax, bx), y = math.min(ay, by)}, right_bottom = {x = math.max(ax, bx), y = math.max(ay, by)}}
      for _, a in ipairs(S.avoid) do
        if overlaps(quick, a) then clear = false; break end
      end
    end
    if clear and (#slots == need or (O.whole and #slots >= 1)) then
      -- (Whole: the best any corner gives, most drills first.)
      local span = slots[#slots][1] + 1
      local cand = {x = c.x, y = c.y, i = S.i, f = fi, slots = slots, n = #slots, ore = ore, span = span}
      local list = S.cands
      local at = #list + 1
      local function better(a, b)
        if a.n ~= b.n then return a.n > b.n end
        if a.ore ~= b.ore then return a.ore > b.ore end
        if a.span ~= b.span then return a.span < b.span end
        if a.i ~= b.i then return a.i < b.i end
        return a.f < b.f
      end
      while at > 1 and better(cand, list[at - 1]) do at = at - 1 end
      if at <= KEEP then
        table.insert(list, at, cand)
        list[KEEP + 1] = nil
      end
    end
    if cheap >= CHEAP then return false end
  end
  return true
end

-- Whether existing buildings beside a layout would feed or drain it: a belt, splitter, loader or underground pointing
-- into one of its belts, an inserter picking from or dropping onto its belts or taking from its chests, a drill dropping
-- onto its belts, or its own belt running into someone else's. A reason, or nil. `parts`: {entity, position, direction};
-- `core`: their box.
local DIRV = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}}
local BELTLIKE = {"transport-belt", "underground-belt", "splitter", "loader", "loader-1x1", "linked-belt", "lane-splitter"}
local BELT_SET = {}
for _, t in ipairs(BELTLIKE) do BELT_SET[t] = true end
local function find_leak(surface, parts, core)
  local belts, chests, ours = {}, {}, {}
  for _, pt in ipairs(parts) do
    local t = prototypes.entity[pt[1]].type
    local k = key(math.floor(pt[2].x), math.floor(pt[2].y))
    if t == "transport-belt" then belts[k] = pt[3] elseif t == "container" then chests[k] = true end
    tiles_of(pt[1], pt[2], pt[3], ours)
  end
  local area = {{core.left_top.x - 2, core.left_top.y - 2}, {core.right_bottom.x + 2, core.right_bottom.y + 2}}
  local function tile(p) return key(math.floor(p.x), math.floor(p.y)) end
  local function where(f) return f.name .. " at (" .. f.position.x .. "," .. f.position.y .. ")" end
  for _, f in ipairs(surface.find_entities_filtered{area = area, type = {"transport-belt", "underground-belt", "splitter", "loader",
      "loader-1x1", "linked-belt", "lane-splitter", "inserter", "mining-drill"}}) do
    local t = f.type
    if not ours[tile(f.position)] then
      if t == "transport-belt" then
        local v = DIRV[util.direction_index(f.direction) or 0]
        if belts[key(math.floor(f.position.x) + v[1], math.floor(f.position.y) + v[2])] then return "a " .. where(f) .. " feeds into it" end
      elseif BELT_SET[t] then
        -- (A splitter, loader or underground beside one of its belts: taken as feeding or draining it.)
        local bb = f.bounding_box
        for tx = math.floor(bb.left_top.x + 0.01), math.ceil(bb.right_bottom.x - 0.01) - 1 do
          for ty = math.floor(bb.left_top.y + 0.01), math.ceil(bb.right_bottom.y - 0.01) - 1 do
            for _, v in ipairs(DIRV) do
              local nk = key(tx + v[1], ty + v[2])
              if belts[nk] or chests[nk] then return "a " .. where(f) .. " touches it" end
            end
            local nk = key(tx, ty - 1)
            if belts[nk] or chests[nk] then return "a " .. where(f) .. " touches it" end
          end
        end
      elseif t == "inserter" then
        local a, b = tile(f.pickup_position), tile(f.drop_position)
        if belts[a] or chests[a] then return "an inserter at (" .. f.position.x .. "," .. f.position.y .. ") would take from it" end
        if belts[b] or chests[b] then return "an inserter at (" .. f.position.x .. "," .. f.position.y .. ") would drop onto it" end
      elseif t == "mining-drill" then
        local dk = tile(f.drop_position)
        if belts[dk] or chests[dk] then return "a " .. where(f) .. " would drop " .. (chests[dk] and "into its chest" or "onto it") end
      end
    end
  end
  -- Its own belts' ends: onto someone else's belt.
  for k, d in pairs(belts) do
    local x, y = unkey(k)
    local v = DIRV[d]
    local fk = key(x + v[1], y + v[2])
    if not belts[fk] and not ours[fk] then
      for _, f in ipairs(surface.find_entities_filtered{position = {x + v[1] + 0.5, y + v[2] + 0.5}, radius = 0.4, type = BELTLIKE}) do
        return "its belt would run into a " .. where(f)
      end
    end
  end
  return nil
end

function M.leaks(surface, parts, core)
  local sx, sy = OX, OY
  OX, OY = math.floor(core.left_top.x), math.floor(core.left_top.y)
  local r = find_leak(surface, parts, core)
  OX, OY = sx, sy
  return r
end

-- The full check of one candidate: the layout assembled, every part buildable and warm out of the keep-out areas,
-- then (electric) its poles and the line to the network. The layout, or nil and why ("cold", "line", "blocked").
local function check(rec, C, O, S, cand)
  local e = rec.entity
  local surface, force = e.surface, e.force
  local L, chosen
  if S.chk and S.chk.pre then
    -- (The second call of an electric candidate: its poles are chosen, the line to the network is the call after.)
    L, S.chk = S.chk.L, nil
    local avoid = {L.core}
    for _, a in ipairs(S.avoid) do avoid[#avoid + 1] = a end
    local why
    chosen, why = choose_poles(surface, force, O, L, C.wire_reach() - 0.5, avoid)
    if not chosen then S.line_why = why; return nil, "line" end
    S.chk = {L = L, chosen = chosen}
    return nil, "more"
  elseif S.chk then
    -- (The third call of an electric candidate: its poles are chosen, the line to the network is next.)
    L, chosen, S.chk = S.chk.L, S.chk.chosen, nil
  else
    L = assemble(O, cand)
    L.f = cand.f
    for _, a in ipairs(S.avoid) do
      if overlaps(L.core, a) then return nil, "blocked" end
    end
    local cold = false
    for _, pt in ipairs(L.parts) do
      if not util.can_build(surface, force, pt[1], pt[2], pt[3]) then return nil, "blocked" end
      if not fluid_line.warm(surface, pt[1], pt[2], pt[3]) then cold = true end
    end
    if cold then return nil, "cold" end
    local leak = M.leaks(surface, L.parts, L.core)
    if leak then S.leak = leak; return nil, "leak" end
    L.poles, L.line = {}, {}
    if O.mode == "electric" then
      -- (The parts' checks end this call: choosing the poles is the next.)
      S.chk = {L = L, pre = true}
      return nil, "more"
    end
  end
  if O.mode == "electric" then
    local extra, lwhy = link_poles(e, C, O, L, chosen, S.avoid)
    if not extra then S.line_why = lwhy; return nil, "line" end
    for _, p in ipairs(chosen) do L.poles[#L.poles + 1] = p end
    for _, p in ipairs(extra) do L.line[#L.line + 1] = p end
  end
  return L
end

-- The goal's places in the order they go up (poles, belts, chests, drills, then inserters: one placed before what it
-- feeds would grab whatever passes), as place_all's {item, {position, direction}}.
local function places_of(O, L)
  local out = {}
  local function add(pt) out[#out + 1] = {item_for(pt[1]), {position = pt[2], direction = pt[3]}} end
  for _, p in ipairs(L.line) do out[#out + 1] = {O.kit.pole, {position = p}} end
  for _, p in ipairs(L.poles) do out[#out + 1] = {O.kit.pole, {position = p}} end
  local rank = {}
  for _, pt in ipairs(L.parts) do
    local t = prototypes.entity[pt[1]].type
    local r = t == "transport-belt" and 1 or t == "container" and 2 or t == "mining-drill" and 3 or 4
    rank[#rank + 1] = {r, #rank, pt}
  end
  table.sort(rank, function(a, b) if a[1] ~= b[1] then return a[1] < b[1] end return a[2] < b[2] end)
  for _, x in ipairs(rank) do add(x[3]) end
  return out
end

local function box_of(x0, y0, x1, y1) return {left_top = {x = x0, y = y0}, right_bottom = {x = x1, y = y1}} end

local function finish_layout(O, L, cand)
  local places = places_of(O, L)
  O.places = places
  O.units = {}
  O.drills = {}
  for _, p in ipairs(L.drills) do O.drills[#O.drills + 1] = {x = p.x, y = p.y} end
  O.chest = {x = L.chest.x, y = L.chest.y}
  O.fuel_chests = {}
  for _, p in ipairs(L.fuel_chests) do O.fuel_chests[#O.fuel_chests + 1] = {x = p.x, y = p.y} end
  O.rows = (L.sides[1] and 1 or 0) + (L.sides[2] and 1 or 0)
  O.field_poles, O.line_poles = #L.poles, #L.line
  -- What other goals keep out of (goals.areas_on): the parts' box and each pole of the field and of the line to the
  -- network on its own (the line may run far, and a box round it would reserve what it doesn't use).
  O.area = box_of(L.core.left_top.x, L.core.left_top.y, L.core.right_bottom.x, L.core.right_bottom.y)
  O.boxes = {O.area}
  for _, list in ipairs({L.poles, L.line}) do
    for _, p in ipairs(list) do O.boxes[#O.boxes + 1] = box_of(p.x - 0.5, p.y - 0.5, p.x + 0.5, p.y + 0.5) end
  end
  -- Which of the places are the outlet chest and the fuel chests (their bound units are what keep and evaluate trust).
  local cname = entity_of(O.kit.chest)
  O.fuel_idx = {}
  for i, pl in ipairs(O.places) do
    if entity_of(pl[1]) == cname then
      if math.abs(pl[2].position.x - L.chest.x) < 0.1 and math.abs(pl[2].position.y - L.chest.y) < 0.1 then O.chest_idx = i end
      for j, fc in ipairs(O.fuel_chests) do
        if math.abs(pl[2].position.x - fc.x) < 0.1 and math.abs(pl[2].position.y - fc.y) < 0.1 then O.fuel_idx[j] = i end
      end
    end
  end
  O.tiles_used = cand.n * O.w * O.w
  -- The patch's tiles the drills' areas reach (the rest is free).
  O.patch_tiles = O.search and O.search.size or 0
  O.search = nil
end

-- Who may plan this tick: one search slice a tick across every goal and owner, the goals asking taking turns (a queue
-- in storage kept by who asked last; a goal that stops asking drops out after 300 ticks). `M.clock` (tests) stands in for game.tick.
local function my_turn(id, ready) return util.turn(id, M.clock, ready) end

-- One share of the search for a goal's site (a call a tick in play): true once the layout is chosen (kept in
-- goal.outpost: places, drills, chest, boxes), or nil, a code and why when it can't be built. `avoid`: the areas
-- other goals keep clear (or a function giving them, called when needed). Only one goal searches a tick (my_turn).
function M.step(rec, goal, avoid, C)
  local O = goal.outpost
  local e = rec.entity
  -- The tick's budget is shared with fluid-line searches, sweeps and verdicts (util.take): a step takes OUTPOST_UNITS of it, and
  -- with too little left the goal keeps its place in the queue and waits.
  if goal.id then
    if not my_turn(rec.id .. ":" .. goal.id, util.budget_left(M.clock) >= OUTPOST_UNITS) then return nil end
    if not util.afford(OUTPOST_UNITS, M.clock) then return nil end
  end
  if not O.seed then
    local seed = seed_step(e.surface, O)
    if seed == nil then return no("NO_PATCH", "no " .. O.resource .. " patch near " .. serpent.line(util.pos(O.seed_from))) end
    O.seed = seed or nil
    return nil
  end
  OX, OY = O.seed.x, O.seed.y
  if not O.mode then
    local ok, code, why
    if not O.pre then
      ok, code, why = pick_stage(rec, goal, C)
      if not ok then return nil, code, why end
      return nil
    end
    if not O.pre.mode then
      ok, code, why = drill_stage(rec, goal)
      if not ok then return nil, code, why end
      return nil
    end
    ok, code, why = kit_stage(rec, goal, C)
    if ok == "again" or ok == "more" then return nil end
    if not ok then return nil, code, why end
    goal.rate = O.expect_s * 60
    for _, t in ipairs(goal.tasks) do t.rate = goal.rate end
    return nil
  end
  local S = O.search
  if not S then
    local x0, y0 = O.seed.x - WINDOW, O.seed.y - WINDOW
    local boxes = {}
    for bx = x0, x0 + 2 * WINDOW - 1, BOX do
      for by = y0, y0 + 2 * WINDOW - 1, BOX do boxes[#boxes + 1] = {bx, by} end
    end
    local sk = key(O.seed.x, O.seed.y)
    O.search = {stage = "scan", boxes = boxes, bi = 1, ore = {}, foreign = {}, blocked = {}, patch = {[sk] = true}, queue = {sk}, head = 1,
      size = 1, seed = O.seed, x0 = x0, y0 = y0, x1 = x0 + 2 * WINDOW, y1 = y0 + 2 * WINDOW, tries = 0, cold = 0, line = 0, blocked_n = 0, leaks = 0}
    return nil
  end
  if S.stage == "scan" then
    stage_scan(rec, goal, S)
    if S.stage == "flood" and not S.ore[key(O.seed.x, O.seed.y)] then
      O.search = nil
      return no("NO_PATCH", "the " .. O.resource .. " at " .. serpent.line(O.seed) .. " is gone")
    end
    return nil
  end
  if S.stage == "flood" then
    stage_flood(S, O)
    return nil
  end
  if S.stage == "order" then stage_order(S); return nil end
  if S.stage == "pick" then
    stage_pick(S, O)
    -- (The areas other goals keep clear, read once as ranking starts: candidates over them are left out while ranking.)
    if S.need_avoid then S.need_avoid, S.avoid = nil, type(avoid) == "function" and avoid() or avoid end
    return nil
  end
  local fl = frame_list()
  if S.stage == "rank" then
    if not stage_rank(O, S, fl) then return nil end
    S.stage, S.j = "check", 1
    return nil
  end
  -- Check: the best candidates in full, FITS a call.
  local fitted = 0
  while S.j <= #S.cands do
    local cand = S.cands[S.j]
    S.j = S.j + 1
    fitted = fitted + 1
    S.tries = S.tries + 1
    local L, why = check(rec, C, O, S, cand)
    if why == "more" then
      -- (The same candidate again next call.)
      S.j, S.tries = S.j - 1, S.tries - 1
      return nil
    end
    if L then
      -- Claims read again now, as the layout is published: what other goals (any owner's) reserved while this one was
      -- searching, its poles and line included.
      local fresh = type(avoid) == "function" and avoid() or avoid
      local clash = false
      local mine = {L.core}
      for _, list in ipairs({L.poles, L.line}) do
        for _, p in ipairs(list) do mine[#mine + 1] = box_of(p.x - 0.5, p.y - 0.5, p.x + 0.5, p.y + 0.5) end
      end
      for _, a in ipairs(fresh) do
        for _, b in ipairs(mine) do if overlaps(a, b) then clash = true end end
      end
      if not clash then
        S.stage = "done"
        finish_layout(O, L, cand)
        goals.touch(goal, rec.id)
        -- (`whole`: what fitted is what's asked of the drills and measured against.)
        if O.whole then O.n, O.expect_s = cand.n, cand.n * O.per end
        goal.rate = O.expect_s * 60
        for _, t in ipairs(goal.tasks) do t.rate = goal.rate end
        return true
      end
      -- Claimed meanwhile: rank again with the claims as they are now (a few times at most), not on among candidates that
      -- were all picked before them.
      if (S.reclaims or 0) < 3 then
        S.reclaims = (S.reclaims or 0) + 1
        S.avoid = fresh
        S.stage, S.i, S.f, S.cands = "rank", 1, 1, {}
        return nil
      end
      why = "claimed"
    end
    if why == "cold" then S.cold = S.cold + 1 elseif why == "line" then S.line = S.line + 1 elseif why == "leak" then S.leaks = S.leaks + 1
    else S.blocked_n = S.blocked_n + 1 end
    if fitted >= FITS then return nil end
  end
  -- One row failed (or none fit): two shifted rows, once.
  if S.phase == 1 then
    S.phase, S.stage, S.i, S.f, S.cands = 2, "rank", 1, 1, {}
    return nil
  end
  local drills = O.whole and "drills" or (O.n .. " " .. O.drill.item .. "s")
  local why
  if S.line > 0 and S.tries == S.line + S.cold then
    -- Electric drills can't be powered: burner drills instead when they work out, else the blocker.
    local reason = tostring(S.line_why)
    if to_burner(goal, reason) then return nil end
    return no("NO_POWER_OR_FUEL", "the " .. O.resource .. " field's electric drills can't be powered: " .. reason)
  end
  if (S.best_n or 0) < O.n and not O.whole then
    why = "only " .. (S.best_n or 0) .. " of the " .. O.n .. " " .. O.drill.item .. "s fit in a row or two shifted rows on the " .. O.resource ..
      " patch at " .. serpent.line(O.seed) .. " (" .. S.size .. " tiles, drills keep off other resources and patches)"
  else
    why = "no room for " .. drills .. " with their belt and outlet on the " .. O.resource .. " patch at " .. serpent.line(O.seed) ..
      " (" .. S.tries .. " layouts tried" .. (S.cold > 0 and ("; " .. S.cold .. " freeze here") or "") ..
      (S.leaks > 0 and ("; " .. S.leaks .. " would be fed or drained by buildings beside them, e.g. " .. tostring(S.leak)) or "") .. ")"
  end
  return no("NO_ROOM", why)
end

---------------------------------------------------------------------------
-- Building, keeping and measuring

-- The entity at place i if it is the one the engineer built there (bound by unit number), else nil and whether some other
-- entity of that name stands there.
local function own_at(surface, O, i)
  local pl = O.places[i]
  local ent = i and present(surface, entity_of(pl[1]), pl[2].position)
  if not ent then return nil, false end
  local bound = O.units[i]
  if bound ~= nil and (bound == 0 or ent.unit_number == bound) then return ent, false end
  return nil, true
end

local function chest_of(surface, O)
  return O.chest_idx and (own_at(surface, O, O.chest_idx))
end

-- Said once while it lasts: a goal_blocked event to the owner (a goal of theirs), with `code` and `text`; the same code
-- isn't said again until it has cleared (`clear_told`).
local function tell_once(rec, goal, code, text)
  local O = goal.outpost
  O.told = O.told or {}
  if O.told[code] then return end
  O.told[code] = true
  if goal.origin == "PLAYER" then util.emit(rec.id, "goal_blocked", {goal = goal.id, item = goal.item, result = code .. ": " .. text}) end
end
local function clear_told(O, code)
  if O.told then O.told[code] = nil end
end

-- The goal's problem line (goals.describe's `problem`): what it is operating under now, else the fuel chests'.
local function set_problem(goal)
  local O = goal.outpost
  goal.belt_problem = O.problem or O.fuel_problem
end

-- A part of ours the engineer built at its spot (jobs' place, through control.lua's on_placed): bound to it by unit
-- number (0 for what has none), so another entity of the same name there later isn't taken for it.
function M.placed(rec, entity)
  if not (entity and entity.valid) then return end
  local p = entity.position
  for _, goal in ipairs(goals.list(rec.id)) do
    local O = goal.outpost
    if O and O.places and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name then
      for i, pl in ipairs(O.places) do
        if O.units[i] == nil and entity_of(pl[1]) == entity.name and math.abs(pl[2].position.x - p.x) < 0.6 and math.abs(pl[2].position.y - p.y) < 0.6 then
          O.units[i] = entity.unit_number or 0
        end
      end
    end
  end
end

-- The parts as they stand: how many are ours and there, absent (to build or put back) or someone else's (an entity of
-- the part's name at its spot that the engineer didn't build or that replaced it: never taken for ours).
local function parts_state(rec, O)
  local e = rec.entity
  local surface = e.surface
  local ok, absent, foreign = 0, 0, {}
  for i, pl in ipairs(O.places) do
    local name = entity_of(pl[1])
    local ent = present(surface, name, pl[2].position)
    if ent then
      local bound = O.units[i]
      if bound ~= nil and ent.force == e.force and (bound == 0 or ent.unit_number == bound) then
        ok = ok + 1
      else
        foreign[#foreign + 1] = {name = name, position = pl[2].position}
      end
    else
      absent = absent + 1
      O.units[i] = nil
    end
  end
  return ok, absent, foreign
end

-- The goal's statuses from the world (like farm.lua's evaluate): its parts (ours, absent, someone else's), drills
-- powered (electric), the chest's room (`O.full`), the ore that reached the chest (counting only rises: a take isn't a
-- delivery) and the rate over a game minute against what the drills mine. COMPLETE is history (the goal measured its
-- rate once); `O.operating` is what is true now: RUNNING, OUTPUT_FULL, PARTS_MISSING, PART_REPLACED, NO_FUEL...
function M.evaluate(rec, goal)
  if goal.evaluated and game.tick - goal.evaluated < EVAL then return end
  goal.evaluated = game.tick
  local O = goal.outpost
  if not O.places then return end
  local e = rec.entity
  local surface = e.surface
  local present_n, absent, foreign = parts_state(rec, O)
  O.missing, O.foreign = absent, #foreign
  local drills, powered, reason = 0, 0, nil
  for _, p in ipairs(O.drills) do
    local d = present(surface, O.drill.entity, p)
    if d then
      drills = drills + 1
      if O.mode == "burner" or d.is_connected_to_electric_network() then powered = powered + 1 end
      local st = d.status
      if st == defines.entity_status.no_fuel then reason = "NO_FUEL"
      elseif st == defines.entity_status.no_power or st == defines.entity_status.low_power then reason = "INSUFFICIENT_POWER" end
    end
  end
  O.drills_built, O.drills_powered = drills, powered
  local built = present_n == #O.places and powered == #O.drills
  local chest = chest_of(surface, O)
  local n = chest and chest.get_item_count(O.product) or 0
  -- (Room by what an insertion would really do, not a stack count: the chest may hold other things.)
  local full = chest ~= nil and not chest.get_inventory(defines.inventory.chest).can_insert{name = O.product, count = 1}
  O.full = full
  O.delivered = O.delivered or 0
  if O.last and n > O.last then O.delivered = O.delivered + (n - O.last) end
  O.last = chest and n or nil
  goal.samples = goal.samples or {}
  if built and not full then
    local s = goal.samples
    s[#s + 1] = {tick = game.tick, delivered = O.delivered}
    while #s > 2 and s[2].tick <= game.tick - VERIFY_TICKS do table.remove(s, 1) end
  else
    goal.samples = {}
  end
  local s = goal.samples
  local rate
  if #s >= 2 and s[#s].tick - s[1].tick >= VERIFY_TICKS - EVAL then
    rate = (s[#s].delivered - s[1].delivered) * 60 / (s[#s].tick - s[1].tick)
  end
  O.measured = rate or O.measured_before
  if rate then O.measured_before = rate end
  -- What's true now.
  local at = "(" .. math.floor(O.chest.x) .. "," .. math.floor(O.chest.y) .. ")"
  local op, problem
  local full_text = "OUTPUT_FULL: the " .. O.kit.chest .. " at " .. at .. " can't take any more " .. O.product .. "; empty it for the drills to go on"
  if #foreign > 0 then
    local f = foreign[1]
    op = "PART_REPLACED"
    problem = "PART_REPLACED: a " .. f.name .. " the engineer didn't build stands at (" .. f.position.x .. "," .. f.position.y .. ") where the outpost's own goes" ..
      (#foreign > 1 and (" (and " .. (#foreign - 1) .. " more)") or "")
  elseif absent > 0 then
    op, problem = "PARTS_MISSING", "PARTS_MISSING: " .. absent .. " of the outpost's " .. #O.places .. " parts are gone; the engineer puts them back"
  elseif full then
    op = "OUTPUT_FULL"
    problem = full_text
  elseif powered < #O.drills then
    op, problem = reason or "NO_POWER", (reason or "NO_POWER") .. ": " .. (#O.drills - powered) .. " drills aren't powered"
  else
    op = "RUNNING"
  end
  O.operating, O.problem = op, problem
  -- (Each said once while its condition lasts, whatever else is wrong meanwhile.)
  if full then tell_once(rec, goal, "OUTPUT_FULL", full_text) else clear_told(O, "OUTPUT_FULL") end
  if #foreign > 0 then tell_once(rec, goal, "PART_REPLACED", problem) else clear_told(O, "PART_REPLACED") end
  set_problem(goal)
  for _, t in ipairs(goal.tasks) do
    local before = t.status
    if t.kind == "BUILD" then
      t.built = drills
      -- (Monotonic once the goal is COMPLETE: what a part lost does is `operating`, not a goal turned back.)
      t.status = (built or goal.status == "COMPLETE") and "COMPLETE" or "AVAILABLE"
    elseif goal.status ~= "COMPLETE" then
      t.measured = rate and math.floor(rate * 100 + 0.5) / 100 or nil
      t.status = (built and rate and rate >= VERIFY_SHARE * O.expect_s) and "COMPLETE" or (built and "VERIFYING" or "BLOCKED")
      t.reason = (built and not rate and op ~= "RUNNING" and op) or ((built and rate and rate < VERIFY_SHARE * O.expect_s) and reason) or nil
    end
    if t.status ~= before then t.changed = game.tick end
  end
  -- A part of someone else's where ours goes stops a goal still being built; a finished one only reports it.
  if goal.status == "ACTIVE" and op == "PART_REPLACED" then
    goals.block(rec, goal, "PART_REPLACED", (problem:gsub("^PART_REPLACED: ", "")))
    return
  end
  if goal.status == "ACTIVE" and goal.tasks[#goal.tasks].status == "COMPLETE" then
    local at_ = O.chest
    local how = O.mode == "electric" and ("powered through " .. (O.field_poles + O.line_poles) .. " poles") or ("each fed " .. O.fuel .. " off a lane")
    local asked = O.rate_s and string.format("asked %.2f/s", O.rate_s) or O.drills_asked and ("asked " .. O.drills_asked .. " drills") or "the whole of what one belt takes"
    O.completed_at = game.tick
    goals.finish(rec, goal, "COMPLETE", string.format("%s outpost running: %d %s%s%s (%s) onto a belt into a %s at (%d,%d), measured %.2f %s/s into the chest " ..
      "over a game minute (the drills mine up to %.2f/s; %s); the rest of the patch (%d tiles) is free",
      O.resource, O.n, O.drill.item, O.n == 1 and "" or "s", O.rows == 2 and " in two shifted rows" or "", how, O.kit.chest, math.floor(at_.x), math.floor(at_.y),
      rate, O.product, O.expect_s, asked, math.max(0, (O.patch_tiles or 0) - (O.tiles_used or 0))))
  end
end

-- The fuel chests at the burner lanes' heads, kept filled by watermarks (like belt lines'): under FUEL_LOW a chest is
-- filled to FUEL_HIGH, `goal.fuel_refill` until it is. An action, or nil and what it waits for.
local function keep_fuel(rec, w, goal, h)
  local O = goal.outpost
  if not (O.placed and O.mode == "burner" and O.fuel) then return nil end
  -- (Nothing to burn while the chest is full: the drills have stopped, and a trip would fill chests for nothing.)
  if O.full then O.fuel_problem = nil; set_problem(goal); return nil end
  local e = rec.entity
  local surface = e.surface
  local fuel = O.fuel
  local high = math.min(FUEL_HIGH, prototypes.item[fuel].stack_size)
  local want, chests = 0, {}
  local problem
  for j in ipairs(O.fuel_chests) do
    -- (Only the chest the engineer built: one put in its place by someone else is never filled.)
    local c, foreign = own_at(surface, O, O.fuel_idx and O.fuel_idx[j])
    if foreign then
      problem = "PART_REPLACED: a fuel chest of the " .. goal.item .. " outpost was replaced by someone else's; it isn't filled"
    elseif not c then
      problem = "NO_FUEL_CHEST: a fuel chest of the " .. goal.item .. " outpost is gone; it's put back with the outpost's missing parts"
    else
      local have = c.get_item_count(fuel)
      if have < FUEL_LOW or (goal.fuel_refill and have < high) then
        chests[#chests + 1] = {c, high - have}
        want = want + high - have
        if have == 0 then problem = "NO_FUEL: a fuel chest of the " .. goal.item .. " outpost is empty; bringing " .. fuel end
      end
    end
  end
  O.fuel_problem = problem
  set_problem(goal)
  if #chests == 0 then goal.fuel_refill = nil; return nil end
  goal.fuel_refill = true
  if e.get_item_count(fuel) < want then
    local action, waiting, busy = h.get_items(rec, w, {{fuel, want}}, goal.item .. " outpost's fuel")
    if busy then return action, waiting end
  end
  local held = e.get_item_count(fuel)
  if held == 0 then return nil, "gathering " .. fuel .. " for the " .. goal.item .. " outpost's fuel chests" end
  local steps = {}
  for _, x in ipairs(chests) do
    local n = math.min(x[2], held)
    if n > 0 then
      steps[#steps + 1] = {action = "insert", item = fuel, count = n, x = x[1].position.x, y = x[1].position.y, expect_unit = x[1].unit_number}
      held = held - n
    end
  end
  return {kind = "steps", describe = "filling the " .. goal.item .. " outpost's fuel chests", args = {steps = steps}}
end

-- What the engineer does next for the goal, or nil and what it waits for. `C` is cells.lua (keep-out areas,
-- network poles, pole lines).
function M.decide(rec, w, goal, h, C)
  M.evaluate(rec, goal)
  if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return nil end
  local O, e = goal.outpost, rec.entity
  if not O.places then
    if goal.status ~= "ACTIVE" then return nil end
    local s = h.state(rec)
    local done, code, why = M.step(rec, goal, function() return C.keep_out(rec, s, h) end, C)
    if code then
      O.search = nil
      goals.block(rec, goal, code, why)
      return nil, why
    end
    if not done then return nil, "planning the " .. O.resource .. " outpost" end
    h.tell(rec, string.format("Mining %s: %d %s%s%s (%.2f %s/s) onto a belt into a %s at (%d,%d), %s.", O.resource, O.n, O.drill.item, O.n == 1 and "" or "s",
      O.rows == 2 and " in two shifted rows" or "", O.expect_s, O.product, O.kit.chest, math.floor(O.chest.x), math.floor(O.chest.y),
      O.mode == "electric" and ("powered through " .. (O.field_poles + O.line_poles) .. " poles from the network")
        or ("each fed " .. O.fuel .. " off a lane by an inserter, the lane's chest filled by me")))
    goal.evaluated = nil
  end
  local surface = e.surface
  -- Building, and putting back what's gone (a part lost before or after COMPLETE: evaluate counts them).
  local building = (goal.status == "ACTIVE" and not O.placed) or ((O.missing or 0) > 0 and (O.foreign or 0) == 0)
  if building then
    local extra
    local ins = prototypes.entity[O.kit.inserter]
    local f = ins and ins.burner_prototype and goals.fuel_item(surface, e.force)
    if f and prototypes.item[f] then
      local missing = 0
      for _, pl in ipairs(O.places) do
        if pl[1] == O.kit.inserter and not present(surface, entity_of(pl[1]), pl[2].position) then missing = missing + 1 end
      end
      if missing > 0 then extra = {{f, missing * util.PRIME_FUEL}} end
    end
    local action, waiting, steps = h.place_all(rec, w, O.places, extra, goal.item .. " outpost")
    if not steps then return action, waiting end
    if #steps == 0 then
      O.placed = true
    else
      -- Materials in hand: a build beside the site meanwhile that would feed or drain it stops the work (before anything more
      -- goes up), where site selection saw none.
      local parts = {}
      for _, pl in ipairs(O.places) do parts[#parts + 1] = {entity_of(pl[1]), pl[2].position, pl[2].direction or 0} end
      local leak = M.leaks(surface, parts, O.area)
      if leak then
        local text = "something built beside the outpost's site since it was planned " .. leak .. ": nothing more is built there"
        if goal.status == "ACTIVE" then
          goals.block(rec, goal, "LAYOUT_CONFLICT", text)
        else
          O.problem, O.operating = "LAYOUT_CONFLICT: " .. text, "LAYOUT_CONFLICT"
          set_problem(goal)
          tell_once(rec, goal, "LAYOUT_CONFLICT", text)
        end
        return nil, text
      end
      local partial = #steps > MAX_STEPS
      while #steps > MAX_STEPS do table.remove(steps) end
      return {kind = "steps", describe = "building the " .. goal.item .. " outpost", args = {steps = steps},
        info = {goal_id = goal.id, origin = goal.origin, label = goal.item .. " outpost", partial = partial}}
    end
  end
  local keep, why = keep_fuel(rec, w, goal, h)
  if keep then
    keep.info = {goal_id = goal.id, origin = goal.origin, label = "feeding"}
    return keep
  end
  return nil, why or (goal.status == "ACTIVE" and ("checking the " .. goal.item .. " outpost's output") or nil)
end

-- For goals.describe: how the outpost is fed, in words.
function M.describe(goal)
  local O = goal.outpost
  if not O.places then return "an outpost on " .. O.resource .. " (being planned)" end
  return "mined by its own " .. (O.drills_built or 0) .. " of " .. O.n .. " " .. O.drill.item .. "s (" .. string.format("%.2f", O.expect_s) .. " " ..
    O.product .. "/s) onto a belt into a " .. O.kit.chest .. " at " .. serpent.line(util.pos(O.chest)) .. "; " ..
    (O.mode == "electric" and ("powered: " .. (O.field_poles + O.line_poles) .. " poles") or ("burner drills fed " .. O.fuel .. " off a lane, the lane's chest filled by the engineer")) ..
    (O.rows == 2 and "; two shifted rows" or "") ..
    (O.operating and O.operating ~= "RUNNING" and ("; operating now: " .. O.operating) or "")
end

-- A player (or a robot on a player's order) mined one of an outpost's own parts: the owner's choice, so every outpost it
-- belonged to is PAUSED_BY_OWNER naming the part, its pending work stopped, and nothing is rebuilt until a goal resume.
-- (The engineer's own pickups aren't these events, and a part destroyed or gone otherwise is repaired as usual.)
function M.part_mined(entity)
  if not (entity and entity.valid) then return end
  local p, surface = entity.position, entity.surface.name
  local owners = {}
  for o in pairs(storage.goals or {}) do owners[#owners + 1] = o end
  table.sort(owners)
  for _, owner in ipairs(owners) do
    for _, goal in ipairs(storage.goals[owner].list) do
      local O = goal.outpost
      if O and O.places and goal.surface == surface and (goal.status == "ACTIVE" or goal.status == "COMPLETE") then
        for i, pl in ipairs(O.places) do
          local bound = O.units[i]
          if bound ~= nil and entity_of(pl[1]) == entity.name and math.abs(pl[2].position.x - p.x) < 0.6 and math.abs(pl[2].position.y - p.y) < 0.6
              and (bound == 0 or bound == entity.unit_number) then
            local text = "the " .. entity.name .. " at (" .. p.x .. "," .. p.y .. ") was mined by a player"
            goal.paused_from, goal.status = goal.status, "PAUSED_BY_OWNER"
            goal.reason = "PAUSED_BY_OWNER: " .. text .. "; nothing of the outpost is rebuilt or fed until the goal is resumed"
            goal.evaluated = nil
            O.units[i] = nil
            local rec = storage.engineers[owner]
            if rec and rec.job and rec.job.auto and rec.job.auto.goal_id == goal.id then jobs.cancel(rec) end
            if goal.origin == "PLAYER" then util.emit(owner, "goal_blocked", {goal = goal.id, item = goal.item, result = goal.reason}) end
            break
          end
        end
      end
    end
  end
end

goals.evaluate_outpost = M.evaluate
goals.describe_outpost = M.describe

return M
