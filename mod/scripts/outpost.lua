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
local util = require("scripts.util")
local frame = require("scripts.frame")
local goals = require("scripts.goals")
local reach = require("scripts.reach")
local lines = require("scripts.lines")
local sources = require("scripts.sources")
local plan = require("scripts.plan")
local fluid_line = require("scripts.fluid_line")
local M = {}

-- The patch is read in a window this far (tiles) round its seed, in boxes of BOX tiles a call.
local WINDOW, BOX = 48, 32
local FLOOD = 2500 -- patch tiles flooded a call
local CORNERS = 600 -- patch tiles tried as a row's corner, nearest the seed first
local CHEAP, KEEP, FITS = 100, 40, 4 -- candidates ranked a call, kept, and checked in full a call
local SKIP, MAXLEN = 3, 14 -- drill slots skipped at most in a row, and a row's length in slots
local MAXN = 16 -- drills in one outpost at most
local LIFE = 2 * 3600 -- seconds the ore under a drill lasts at least, at its mining rate
local OUTLET_SHARE = 0.95 -- of an inserter's rate it takes off a belt's end
local EVAL, VERIFY_TICKS, VERIFY_SHARE = 120, 3600, 0.8
local FUEL_LOW, FUEL_HIGH = 10, 50
local MAX_STEPS = 20
local SEED_RADII = {12, 24, 48, 80, 128, 200}
local POLE = "small-electric-pole"

local function key(x, y) return (x + 32768) * 65536 + (y + 32768) end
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
function M.resource_of(name)
  local p = prototypes.entity[name]
  if p and p.type == "resource" then return p end
  return plan.resource_for(name)
end

-- The tile nearest `at` that holds `name`, searched in growing radii (a tile of the patch asked about), or nil.
-- With `given` (the owner named the spot) only tiles within GIVEN tiles of it count.
local GIVEN = 16
local function find_seed(surface, name, at, given)
  for _, r in ipairs(given and {GIVEN} or SEED_RADII) do
    if surface.count_entities_filtered{name = name, position = at, radius = r, limit = 1} > 0 then
      local best, bd
      for _, t in ipairs(surface.find_entities_filtered{name = name, position = at, radius = r}) do
        local d = (t.position.x - at.x) ^ 2 + (t.position.y - at.y) ^ 2
        local x, y = math.floor(t.position.x), math.floor(t.position.y)
        if not bd or d < bd or (d == bd and (x < best.x or (x == best.x and y < best.y))) then best, bd = {x = x, y = y}, d end
      end
      return best
    end
  end
end

-- A new outpost goal (the mine_patch tool): `args` {resource, per_second | drills | whole, x, y}. NO_PATCH is
-- said at once (no tile of the resource where asked); the rest is planned by the engineer's goal work.
-- Returns the goal and whether it already existed.
function M.add(rec, args)
  local e = rec.entity
  local surface = e.surface
  local res = M.resource_of(args.resource)
  if not res then util.fail("No ore patch resource called " .. tostring(args.resource) .. "." .. util.did_you_mean(args.resource)) end
  local home = (rec.auto and rec.auto.home) or e.position
  local at = args.x and {x = args.x, y = args.y} or {x = home.x, y = home.y}
  local mode = args.drills and ("d" .. args.drills) or args.whole and "whole" or string.format("r%.3f", args.rate_s)
  local key_ = "mine:" .. res.name .. ":" .. surface.name .. ":" .. (args.x and (math.floor(args.x) .. "," .. math.floor(args.y)) or "-") .. ":" .. mode
  for _, goal in ipairs(goals.list(rec.owner)) do
    if goal.key == key_ and goal.status ~= "CANCELLED" and goal.status ~= "BLOCKED" then
      if goal.status == "PAUSED" then goal.status, goal.reason = goal.paused_from or "ACTIVE", nil end
      return goal, true
    end
    -- (A blocked one is planned again: the world may have changed.)
    if goal.key == key_ and goal.status == "BLOCKED" then goal.status = "CANCELLED" end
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
  -- NO_PATCH before anything else: one cheap look.
  local seed = find_seed(surface, res.name, at, args.x ~= nil)
  if not seed then
    goals.block(rec, goal, "NO_PATCH", args.x
      and ("no " .. res.name .. " within " .. GIVEN .. " tiles of (" .. math.floor(args.x) .. "," .. math.floor(args.y) .. ")")
      or ("no " .. res.name .. " patch within " .. SEED_RADII[#SEED_RADII] .. " tiles of " .. serpent.line(util.pos(at)) .. " on " .. surface.name))
  else
    O.seed = seed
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
  local cands = candidates(e.surface, res)
  local seed = O.seed
  local net = #cands.electric > 0 and C.network_poles(e, {x = seed.x + 0.5, y = seed.y + 0.5}) or {}
  O.pre = {from = net[1] and {x = net[1].position.x, y = net[1].position.y} or nil}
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
      return no("NO_POWER_OR_FUEL", "no powered electric network within 200 tiles of the " .. O.resource .. " patch" ..
        (#cands.electric > 0 and "" or " (and no electric drill can mine it)") .. ", and " ..
        (drill and why or ("no burner drill for " .. O.resource .. " can be made here yet")))
    end
  end
  O.pre = {mode = mode, fuel = fuel, drill = drill, from = O.pre.from}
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
  local kitb = goals.cell_kit(force, false, ctx)
  local kit
  if mode == "electric" then
    local ins, rate
    for name, ip in pairs(prototypes.get_entity_filtered({{filter = "type", type = "inserter"}})) do
      local item = ip.items_to_place_this and ip.items_to_place_this[1]
      local pick = ip.inserter_pickup_position
      local far = pick and math.max(math.abs(pick.x or pick[1] or 0), math.abs(pick.y or pick[2] or 0)) > 1.5
      local rr = item and force.recipes[item.name]
      if item and not far and not ip.burner_prototype and ip.electric_energy_source_prototype and not ip.hidden
          and (e.get_item_count(item.name) > 0 or (rr and rr.enabled)) then
        local v = inserter_rate(name, force)
        if not rate or v > rate or (v == rate and name < ins) then ins, rate = name, v end
      end
    end
    kit = {inserter = ins or goals.VANILLA_KIT.inserter, chest = kitb.chest, pole = goals.VANILLA_KIT.pole}
  else
    if kitb.pole or not prototypes.entity[kitb.inserter].burner_prototype then
      return no("NO_POWER_OR_FUEL", "no burner inserter can be made here to feed the " .. drill.item .. "s their " .. fuel)
    end
    kit = kitb
  end
  local per = drill.speed / (props.mining_time or 1) * (sources.yield(O.resource, O.product) > 0 and sources.yield(O.resource, O.product) or 1)
    * (1 + (force.mining_drill_productivity_bonus or 0))
  local one = inserter_rate(kit.inserter, force)
  local cap = 2 * one
  local n
  if O.drills_asked then n = O.drills_asked
  elseif O.whole then n = math.min(MAXN, math.max(1, math.floor(cap / per + 1e-9)))
  else n = math.max(1, math.ceil(O.rate_s / per - 1e-9)) end
  -- (The most drills one outpost takes: the outlet's limit or MAXN, whichever is less.)
  local most = math.min(MAXN, math.max(1, math.floor(cap / per + 1e-9)))
  if n > most then
    return no("RATE_LIMIT", n .. " " .. drill.item .. "s mine " .. string.format("%.2f", n * per) .. " " .. O.product .. "/s, more than one outpost's chest takes (" ..
      (most < MAXN and ("the two " .. kit.inserter .. "s into it move " .. string.format("%.2f", cap) .. "/s") or (MAXN .. " drills")) ..
      "): ask for at most " .. string.format("%.2f", most * per) .. "/s (" .. most .. " drills)")
  end
  local belt, bwhy = lines.pick_belt(force, ctx, n * per, function(item) return e.get_item_count(item) > 0 end)
  if not belt then return no("RATE_LIMIT", bwhy) end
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
  O.pre = nil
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
    local tx, ty = math.floor(k / 65536) - 32768, k % 65536 - 32768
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
  local chosen, bad = {}, {}
  local left = {}
  for i = 1, #targets do left[i] = true end
  local remaining = #targets
  local prev
  while remaining > 0 do
    local best, bs
    for _, s in ipairs(sites) do
      local sk = s.x .. "," .. s.y
      if not bad[sk] then
        local n = 0
        for i, t in ipairs(targets) do if left[i] and covers(s, t) then n = n + 1 end end
        if n > 0 then
          local linked = 0
          local near = 1e9
          for _, c in ipairs(chosen) do near = math.min(near, util.distance(c, s)) end
          if #chosen == 0 or near <= wire then linked = 1 end
          local d = prev and util.distance(prev, s) or 0
          -- (Ranked: covers more, in wire reach, shorter wire, then by position.)
          local score = {n, linked, -d, -s.x, -s.y}
          if not bs then best, bs = s, score
          else
            for i = 1, #score do
              if score[i] ~= bs[i] then
                if score[i] > bs[i] then best, bs = s, score end
                break
              end
            end
          end
        end
      end
    end
    if not best then return nil, "a pole can't reach every drill and inserter" end
    local blocked = false
    for _, a in ipairs(avoid) do
      if best.x + 0.5 > a.left_top.x and best.x - 0.5 < a.right_bottom.x and best.y + 0.5 > a.left_top.y and best.y - 0.5 < a.right_bottom.y then blocked = true end
    end
    if blocked or not util.can_build(surface, force, POLE, best, 0) or not fluid_line.warm(surface, POLE, best, 0) then
      bad[best.x .. "," .. best.y] = true
    else
      chosen[#chosen + 1] = best
      prev = best
      for i, t in ipairs(targets) do
        if left[i] and covers(best, t) then left[i] = nil; remaining = remaining - 1 end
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
  -- To the network: its nearest pole to the field's nearest pole.
  local from = O.poles_from
  local pts = all()
  local near, nd
  for _, p in ipairs(pts) do
    local d = util.distance(from, p)
    if not nd or d < nd then near, nd = p, d end
  end
  if nd > wire then
    local line = C.pole_line(e, from, near, wire, boxes)
    if not line then return nil, "no pole line from the powered network reaches the field" end
    for _, p in ipairs(line) do extra[#extra + 1] = p end
  end
  return extra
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
    local x, y = math.floor(k / 65536) - 32768, k % 65536 - 32768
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
    local list = {}
    for k in pairs(S.patch) do
      list[#list + 1] = {x = math.floor(k / 65536) - 32768, y = k % 65536 - 32768}
    end
    local sx, sy = S.seed.x + 0.5, S.seed.y + 0.5
    for _, c in ipairs(list) do c.d = (c.x + 0.5 - sx) ^ 2 + (c.y + 0.5 - sy) ^ 2 end
    table.sort(list, function(a, b)
      if a.d ~= b.d then return a.d < b.d end
      if a.x ~= b.x then return a.x < b.x end
      return a.y < b.y
    end)
    for i = CORNERS + 1, #list do list[i] = nil end
    for _, c in ipairs(list) do c.d = nil end
    S.list = list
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

-- The full check of one candidate: the layout assembled, every part buildable and warm out of the keep-out areas,
-- then (electric) its poles and the line to the network. The layout, or nil and why ("cold", "line", "blocked").
local function check(rec, C, O, S, cand)
  local e = rec.entity
  local surface, force = e.surface, e.force
  local L = assemble(O, cand)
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
  L.poles, L.line = {}, {}
  if O.mode == "electric" then
    local wire = C.wire_reach() - 0.5
    local avoid = {L.core}
    for _, a in ipairs(S.avoid) do avoid[#avoid + 1] = a end
    local chosen, why = choose_poles(surface, force, O, L, wire, avoid)
    if not chosen then S.line_why = why; return nil, "line" end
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

local function finish_layout(O, L, cand)
  local places = places_of(O, L)
  O.places = places
  O.drills = {}
  for _, p in ipairs(L.drills) do O.drills[#O.drills + 1] = {x = p.x, y = p.y} end
  O.chest = {x = L.chest.x, y = L.chest.y}
  O.fuel_chests = {}
  for _, p in ipairs(L.fuel_chests) do O.fuel_chests[#O.fuel_chests + 1] = {x = p.x, y = p.y} end
  O.rows = (L.sides[1] and 1 or 0) + (L.sides[2] and 1 or 0)
  O.field_poles, O.line_poles = #L.poles, #L.line
  -- The area other goals keep out of: every part and pole.
  local x0, y0, x1, y1 = L.core.left_top.x, L.core.left_top.y, L.core.right_bottom.x, L.core.right_bottom.y
  for _, p in ipairs(L.poles) do x0, y0, x1, y1 = math.min(x0, p.x - 0.5), math.min(y0, p.y - 0.5), math.max(x1, p.x + 0.5), math.max(y1, p.y + 0.5) end
  O.area = {left_top = {x = x0, y = y0}, right_bottom = {x = x1, y = y1}}
  O.tiles_used = cand.n * O.w * O.w
  -- The patch's tiles the drills' areas reach (the rest is free).
  O.patch_tiles = O.search and O.search.size or 0
  O.search = nil
end

-- One share of the search for a goal's site (a call a tick in play): true once the layout is chosen (kept in
-- goal.outpost: places, drills, chest, area), or nil, a code and why when it can't be built. `avoid`: the areas
-- other goals keep clear. With `all` (the test): nothing, the same.
function M.step(rec, goal, avoid, C)
  local O = goal.outpost
  local e = rec.entity
  if not O.seed then
    local seed = find_seed(e.surface, O.resource, O.seed_from, O.at ~= nil)
    if not seed then return no("NO_PATCH", "no " .. O.resource .. " patch near " .. serpent.line(util.pos(O.seed_from))) end
    O.seed = seed
  end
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
      size = 1, seed = O.seed, x0 = x0, y0 = y0, x1 = x0 + 2 * WINDOW, y1 = y0 + 2 * WINDOW, tries = 0, cold = 0, line = 0, blocked_n = 0}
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
    -- (The areas other goals keep clear, read once: candidates over them are left out while ranking.)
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
    if L then
      S.stage = "done"
      finish_layout(O, L, cand)
      -- (`whole`: what fitted is what's asked of the drills and measured against.)
      if O.whole then O.n, O.expect_s = cand.n, cand.n * O.per end
      goal.rate = O.expect_s * 60
      for _, t in ipairs(goal.tasks) do t.rate = goal.rate end
      return true
    end
    if why == "cold" then S.cold = S.cold + 1 elseif why == "line" then S.line = S.line + 1 else S.blocked_n = S.blocked_n + 1 end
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
    return no("NO_POWER_OR_FUEL", "the " .. O.resource .. " field's electric drills can't be powered: " .. tostring(S.line_why))
  end
  if (S.best_n or 0) < O.n and not O.whole then
    why = "only " .. (S.best_n or 0) .. " of the " .. O.n .. " " .. O.drill.item .. "s fit in a row or two shifted rows on the " .. O.resource ..
      " patch at " .. serpent.line(O.seed) .. " (" .. S.size .. " tiles, drills keep off other resources and patches)"
  else
    why = "no room for " .. drills .. " with their belt and outlet on the " .. O.resource .. " patch at " .. serpent.line(O.seed) ..
      " (" .. S.tries .. " layouts tried" .. (S.cold > 0 and ("; " .. S.cold .. " freeze here") or "") .. ")"
  end
  return no("NO_ROOM", why)
end

---------------------------------------------------------------------------
-- Building, keeping and measuring

local function chest_of(surface, O)
  return O.chest and present(surface, entity_of(O.kit.chest), O.chest)
end

-- The goal's statuses from the world (like farm.lua's evaluate): parts built, drills powered (electric), the ore
-- that reached the chest (the most it has gained, counting only rises: a take isn't a delivery), the rate over a
-- game minute against what the drills mine.
function M.evaluate(rec, goal)
  if goal.evaluated and game.tick - goal.evaluated < EVAL then return end
  goal.evaluated = game.tick
  local O = goal.outpost
  if not O.places then return end
  local e = rec.entity
  local surface = e.surface
  local present_n, total = 0, #O.places
  for _, pl in ipairs(O.places) do
    if present(surface, entity_of(pl[1]), pl[2].position) then present_n = present_n + 1 end
  end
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
  local built = present_n == total and powered == #O.drills
  local chest = chest_of(surface, O)
  local n = chest and chest.get_item_count(O.product) or 0
  O.delivered = O.delivered or 0
  if O.last and n > O.last then O.delivered = O.delivered + (n - O.last) end
  O.last = chest and n or nil
  goal.samples = goal.samples or {}
  if built then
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
  O.measured = rate
  for _, t in ipairs(goal.tasks) do
    local before = t.status
    if t.kind == "BUILD" then
      t.built = drills
      t.status = built and "COMPLETE" or "AVAILABLE"
    else
      t.measured = rate and math.floor(rate * 100 + 0.5) / 100 or nil
      t.status = (built and rate and rate >= VERIFY_SHARE * O.expect_s) and "COMPLETE" or (built and "VERIFYING" or "BLOCKED")
      t.reason = (built and rate and rate < VERIFY_SHARE * O.expect_s) and reason or nil
    end
    if t.status ~= before then t.changed = game.tick end
  end
  if goal.status == "ACTIVE" and goal.tasks[#goal.tasks].status == "COMPLETE" then
    local at = O.chest
    local how = O.mode == "electric" and ("powered through " .. (O.field_poles + O.line_poles) .. " poles") or ("each fed " .. O.fuel .. " off a lane")
    local asked = O.rate_s and string.format("asked %.2f/s", O.rate_s) or O.drills_asked and ("asked " .. O.drills_asked .. " drills") or "the whole of what one belt takes"
    goals.finish(rec, goal, "COMPLETE", string.format("%s outpost running: %d %s%s%s (%s) onto a belt into a %s at (%d,%d), measured %.2f %s/s into the chest " ..
      "over a game minute (the drills mine up to %.2f/s; %s); the rest of the patch (%d tiles) is free",
      O.resource, O.n, O.drill.item, O.n == 1 and "" or "s", O.rows == 2 and " in two shifted rows" or "", how, O.kit.chest, math.floor(O.chest.x), math.floor(O.chest.y),
      rate, O.product, O.expect_s, asked, math.max(0, (O.patch_tiles or 0) - (O.tiles_used or 0))))
  end
end

-- The fuel chests at the burner lanes' heads, kept filled by watermarks (like belt lines'): under FUEL_LOW a chest is
-- filled to FUEL_HIGH, `goal.fuel_refill` until it is. An action, or nil and what it waits for.
local function keep_fuel(rec, w, goal, h)
  local O = goal.outpost
  if not (O.placed and O.mode == "burner" and O.fuel) then return nil end
  local e = rec.entity
  local surface = e.surface
  local fuel = O.fuel
  local high = math.min(FUEL_HIGH, prototypes.item[fuel].stack_size)
  local want, chests = 0, {}
  local problem
  for _, p in ipairs(O.fuel_chests) do
    local c = present(surface, entity_of(O.kit.chest), p)
    if not c then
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
  goal.belt_problem = problem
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
      steps[#steps + 1] = {action = "insert", item = fuel, count = n, x = x[1].position.x, y = x[1].position.y}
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
  local building = goal.status == "ACTIVE" and not O.placed
  -- A finished outpost gets what's missing put back, checked every 10 minutes.
  if goal.status == "COMPLETE" and game.tick - (goal.parts_checked or -36000) >= 36000 then building = true end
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
      goal.parts_checked = game.tick
    else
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
    (O.rows == 2 and "; two shifted rows" or "")
end

goals.evaluate_outpost = M.evaluate
goals.describe_outpost = M.describe

return M
