-- The `drive` tool: the engineer gets into a car, tank or spidertron of its force and takes it to a point - or, when the vehicle's
-- prototype allows remote driving and nobody is in it, sends it there without getting in (vehicle_remote.lua).
--
-- What the game allows (Factorio 2.1 runtime API): `LuaEntity.set_driver` puts any character (a player-less one too) in a vehicle;
-- a car or tank is steered by script through `riding_state` (acceleration and direction, set every tick here from a path the
-- pathfinder gave for the vehicle's own collision box); a spidertron walks by itself with `autopilot_destination` and needs no path.
-- Trains are not covered. Fuel and ammo are put in by hand from what the engineer carries.
local places = require("scripts.knowledge.guard_places")
local util = require("scripts.core.util")
local supply = require("scripts.job.supply")
local geometry = require("scripts.core.geometry")
local locate = require("scripts.core.where")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local danger = require("scripts.knowledge.danger")
local arms = require("scripts.knowledge.arms")
local threat = require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
local memory = require("scripts.crew.memory")
local route = require("scripts.crew.vehicle_route")
local remote = require("scripts.combat.vehicle_remote")
local marks = require("scripts.crew.marks")
local defense_equipment = require("scripts.combat.defense_equipment")
local wait_for_robots = require("scripts.job.jobs_walking").wait_for_robots
local containers = require("scripts.core.containers")
local proto = require("scripts.core.proto")
local gunproto = require("scripts.core.gun_proto")
local motion = require("scripts.crew.motion")
local M = {}
local ARRIVE = route.ARRIVE

local SEARCH = 80            -- tiles around the engineer where it looks for a vehicle
local BOARD_REACH = 40   -- a vehicle this near is boarded without a judgement of the ground
local REMOTE_FROM = 8    -- a vehicle this near the engineer isn't sent by remote on its own: the engineer stands where its path starts
local RIDE_NEAR = 20     -- the arm's ride takes a vehicle this near as it stands; a farther one that can be called is brought
local FUEL_FILL = 20
local PINGED = 8 -- tiles: a ping this near a vehicle means it

-- A place the vehicle is driven to: refused when danger.assess says deadly (worms by their real reach, a spawner with its units out within
-- its clearance, a quiet one only the ground next to it, ten roaming enemies...). Deaths there are a warning, never a refusal, and the
-- vehicle's own place is never refused: boarding what is within reach goes ahead.
local function refuse_danger(rec, target)
  local a = danger.assess(rec.entity.surface, target, rec.entity.force, nil, true)
  if a.level == "deadly" then
    util.fail(serpent.line(util.pos(target)) .. " is too dangerous (" .. danger.describe(a) .. "). To attack what is there with the vehicle, " ..
      "call clear with vehicle (it drives there itself and fights from it)")
  end
end

-- The vehicles the engineer could take: its own seat first, then the nearest free ones of its force (`anywhere`: on the whole
-- surface, not only within SEARCH).
local function candidates(rec, name, anywhere)
  local e, out = rec.entity, {}
  for _, v in ipairs(route.vehicles(e, not anywhere and SEARCH or nil)) do
    if (not name or route.is_kind(v, name)) and route.free_for(rec, v) then out[#out + 1] = v end
  end
  table.sort(out, geometry.nearer(e.position))
  return out
end

-- Whether `v` is the vehicle `name` means: the one the owner remembers under it (memory), else its exact prototype name. The one rule
-- for drive, the arm's ride and clear (clear matched part of a name while ride needed it whole).
function M.is_named(rec, v, name)
  local known = memory.vehicle(rec, name)
  return (known and known.entity == v) or route.is_kind(v, name)
end

-- Which vehicle is meant, the one answer drive and arm share, of `list` (what the caller could take, nearest first): the one driven;
-- else the one named (of several by that name a pinged one) or pinged; else the one remembered. nil leaves
-- the caller its own last resort. `going`: where a drive is headed - a ping there is the destination, not a choice of vehicle.
local function meant(rec, list, name, going)
  local e = rec.entity
  local function first(fits)
    for _, v in ipairs(list) do if fits(v) then return v end end
  end
  local function at(entity) return entity and first(function(v) return v == entity end) end
  local function pinged(fits)
    for _, p in ipairs(marks.current(rec.id)) do
      if p.surface == e.surface.name and not (going and util.distance(p, going) <= PINGED) then
        local v = first(function(c) return fits(c) and util.distance(c.position, p) <= PINGED end)
        if v then return v end
      end
    end
  end
  if at(e.vehicle) then return e.vehicle end
  if name then
    local function named(v) return M.is_named(rec, v, name) end
    return pinged(named) or first(named)
  end
  local v = pinged(function() return true end)
  if v then return v end
  local known = memory.vehicle(rec)
  return known and at(known.entity)
end

-- The best fuel the engineer carries for the vehicle (the most energy in its categories) and its quality, or nil.
local function carried_fuel(e, v)
  local cats = defense.fuel_categories(v)
  if cats then return defense.fuel_for(e.get_main_inventory(), cats) end
end

-- Which vehicle, for whoever asks, told what for. `name`: what the owner called it, or its kind.
--   "drive"  the one meant (above), wherever it stands on the surface; else the one memory has under the name; without one, the
--            nearest free. `ask`: where the drive is headed.
--   "arm"    the one a fight has chosen (`ask`); else the one meant, of the free ones near; without a name, else the only one with
--            guns or a grid (one within arm's reach first) unless another player's. Second: the ones with guns or a grid.
--   "ride"   the one memory has under the name, else the nearest free one of that kind: the first that is at hand and can move, or
--            comes when called.
--   "fight"  of the free ones near (a named one anywhere), the one whose plan loses the least of its health, then is soonest done:
--            `ask(v)` gives the plan for `v`, or nil. Returns the plan, how many were free, and who has the others.
function M.which(rec, what, name, ask)
  local e = rec.entity
  if what == "fight" then
    local best, free, busy = nil, 0, {}
    for _, v in ipairs(route.vehicles(e, not name and SEARCH or nil)) do
      if not name or M.is_named(rec, v, name) then
        local taken = route.taken(rec, v)
        if taken then busy[#busy + 1] = taken
        else
          free = free + 1
          local plan = ask(v)
          if plan and (not best or plan.loss < best.loss or (plan.loss == best.loss and plan.seconds < best.seconds)) then best = plan end
        end
      end
    end
    return best, free, busy
  end
  if what == "ride" then
    -- (One the owner named and no other: if that one isn't at hand it walks.)
    local known = name and memory.vehicle(rec, name)
    local list = (known and known.entity and known.entity.valid) and {known.entity} or candidates(rec, name)
    for _, v in ipairs(list) do
      if route.free_for(rec, v) and v.surface == e.surface then
        if util.distance(v.position, e.position) <= RIDE_NEAR then
          local fuel = v.get_fuel_inventory()
          if not (fuel and fuel.is_empty() and not carried_fuel(e, v)) then return v end
        elseif remote.refusal(rec, v) == nil then
          return v
        end
      end
    end
    return nil
  end
  -- (One a fight has chosen counts while it is there and free.)
  if what == "arm" and ask and not (ask.valid and ask.surface == e.surface and route.free_for(rec, ask)) then ask = nil end
  local all = candidates(rec, nil, what == "drive")
  local v = meant(rec, all, name, what == "drive" and ask or nil)
  if what == "drive" then
    if v or not name then return v or all[1] end
    local known = memory.vehicle(rec, name)
    for _, c in ipairs(all) do
      if known and known.entity == c then return c end
    end
    return nil
  end
  local combat, near = {}, {}
  for _, c in ipairs(all) do
    if c.grid or next(c.prototype.guns or {}) then
      combat[#combat + 1] = c
      if util.distance(c.position, e.position) <= defense_equipment.REACH then near[#near + 1] = c end
    end
  end
  if ask or v or name then return ask or v, combat end
  local pool = #near > 0 and near or combat
  local only = #pool == 1 and pool[1]
  if only and not (only.last_user and only.last_user.index ~= rec.owner) then return only, combat end
  return nil, combat
end

-- Whether `v` goes to the point by remote (nobody gets in) rather than driven from the seat: asked for (`remote` true; false is the seat),
-- else when the engineer isn't in it and isn't to stay in it (`leave` false), it stands more than REMOTE_FROM tiles off (beside it the
-- engineer is in the way of its first step and just gets in) and it can be sent (vehicle_remote.refusal: remote driving allowed by its
-- prototype, empty, fuelled, ours, on this surface). The arm's ride and `enter` are always from the seat.
function M.by_remote(rec, v, args)
  if args.remote ~= nil then return args.remote == true end
  return not (args.enter or args.ride) and args.leave ~= false and rec.entity.vehicle ~= v
    and util.distance(rec.entity.position, v.position) > REMOTE_FROM and remote.refusal(rec, v) == nil
end

-- Whether a drive asked with `args` leaves the engineer where it is (the vehicle it would take goes by remote).
function M.goes_alone(rec, args)
  if remote.is_group(args) then return true end
  local known = args.vehicle and memory.vehicle(rec, args.vehicle)
  local v = known and known.entity and known.entity.valid and known.entity or rec.entity.vehicle or M.which(rec, "drive", args.vehicle, args.x and args.y and {x = args.x, y = args.y})
  return v ~= nil and M.by_remote(rec, v, args)
end

-- The names of the fuels that burn in `cats`.
local function burning(cats)
  return proto.item_names(function(it) return (it.fuel_value or 0) > 0 and proto.burns(it, cats) end)
end
-- The qualities a vehicle's fuel is asked in, normal first.
local function qualities()
  local out = {{name = "normal", level = -1}} -- (hidden without Space Age: always asked)
  for name, q in pairs(prototypes.quality) do
    if not q.hidden and name ~= "normal" then out[#out + 1] = {name = name, level = q.level} end
  end
  table.sort(out, function(a, b) return a.level < b.level end)
  return out
end

-- The takes that bring what the vehicle needs and the engineer doesn't carry: fuel when it has none, and rounds for its guns with none
-- loaded, each had where the engine says (defense.supplies). Also: whether fuel is among them, what an answer says of fuel that lies
-- somewhere and isn't fetched ("" when none), and whether the engine couldn't say yet.
local function wanted(rec, v)
  local e, steps = rec.entity, {}
  local fuel, cats = v.get_fuel_inventory(), defense.fuel_categories(v)
  local dry = fuel and fuel.is_empty() and cats and not carried_fuel(e, v)
  local inv = containers.ammo_of(v)
  local okg, guns = pcall(function() return gunproto.guns(v.prototype) end)
  local empty = {}
  for i = 1, inv and okg and guns and #inv or 0 do
    if guns[i] and not inv[i].valid_for_read then empty[#empty + 1] = guns[i] end
  end
  local fueled, why, unread = false, "", false
  if not (dry or empty[1]) then return steps, fueled, why, unread end
  -- (The names of what lies anywhere it could be had from, an earlier ping's chests among them: only which items to ask the engine about.)
  local _, names = supply.so_far(rec, {recall = true})
  if dry then
    local left = {}
    for name in pairs(names) do left[#left + 1] = name end -- (sorted below: the order is no decision)
    table.sort(left)
    while not fueled do
      local pick = proto.best_fuel(left, cats)
      if not pick then break end
      for _, q in ipairs(qualities()) do
        local quality = q.name ~= "normal" and q.name or nil
        local a = defense.supplies(rec, pick, FUEL_FILL, quality)
        if a.lines[1] then
          defense.supply_takes(rec, a, pick, FUEL_FILL, steps, "gear", quality)
          fueled = true
          break
        end
        unread = unread or a.state == "wait"
        if not quality and why == "" then
          local said = defense.supply_said(rec, a, pick, FUEL_FILL)
          why = said and (". " .. said) or ""
        end
      end
      for i = #left, 1, -1 do
        if left[i] == pick then table.remove(left, i) end
      end
    end
    if not fueled then
      unread = unread or not supply.look_over(rec)
      -- (Fuel that lies where none of the above looks, another engineer's chest or a wagon, is still named.)
      for _, name in ipairs(why == "" and burning(cats) or {}) do
        local said = jobs.far_note and jobs.far_note(rec, name, FUEL_FILL, true, true)
        if said then why = ". " .. said break end
      end
    end
  end
  if empty[1] then
    -- The ammo of each empty gun comes from arms.pick, as for the guns it is loaded into (defense.fill_vehicle): by what it does against
    -- the enemies near the vehicle, never area ammo whose blast would reach something of ours there, never ammo of no damage.
    local near
    local function enemies()
      near = near or threat.enemies(e.surface, e.force, v.position, threat.ARMING)
      return near
    end
    -- (Rounds only from near: it was told to drive, and drives without them. Fuel, which it can't go without, from farther off too.)
    local function load(name) return 2 * (prototypes.item[name].stack_size or 10) end
    for _, gun in ipairs(empty) do
      local name = arms.pick{cats = arms.categories(gunproto.attack(gun)), enemies = enemies, e = e, at = v.position, ignore = v,
        filter = function(n) return names[n] and e.get_item_count(n) == 0 and next(threat.ammo(n).damage) ~= nil end,
        count = function(n) return defense.supply_brings(defense.supplies(rec, n, load(n), nil, true)) end}
      if name then defense.supply_takes(rec, defense.supplies(rec, name, load(name), nil, true), name, load(name), steps, "gear") end
    end
  end
  return steps, fueled, why, unread
end

-- How long (ticks at full power) burner vehicle `v` still runs on what it can reach: what is burning, its fuel slots, its trunk
-- (the engine takes from it by itself) and the pack of `e`. nil: it burns nothing.
local function runs_for(e, v)
  local cats = defense.fuel_categories(v)
  if not cats then return nil end
  local joules = v.burner.remaining_burning_fuel
  for _, inv in pairs({v.get_fuel_inventory(), v.type == "car" and v.get_inventory(defines.inventory.car_trunk) or nil, e.get_main_inventory()}) do
    for _, st in ipairs(inv.get_contents()) do
      local item = prototypes.item[st.name]
      if proto.burns(item, cats) then joules = joules + st.count * item.fuel_value end
    end
  end
  return joules * v.prototype.burner_prototype.effectivity / v.prototype.get_max_energy_usage()
end

-- The one answer about a vehicle's fuel: an empty burner is fuelled from the pack (not when only `asked`); returns what went in, as a
-- line for the result (or nil), and how long it runs on what it can reach (runs_for).
local function fuel_up(e, v, asked)
  local fuel, line = v.get_fuel_inventory(), nil
  if not asked and fuel and fuel.is_empty() then
    local name, quality = carried_fuel(e, v)
    if name and fuel.can_insert{name = name, quality = quality, count = 1} then
      local n = util.move_items(e.get_main_inventory(), fuel, name, quality, FUEL_FILL)
      if n > 0 then line = "fuel " .. name .. " x" .. n end
    end
  end
  return line, runs_for(e, v)
end
local function put_in(rec, e, v)
  local put = {}
  put[#put + 1] = fuel_up(e, v)
  -- Every gun of the vehicle gets the best ammo the engineer carries for it (defense.fill_vehicle: the same choice as arm, against the enemies near the vehicle).
  local filled = defense.fill_vehicle(rec, v)
  if filled then
    for _, line in ipairs(filled.guns) do put[#put + 1] = line end
    if filled.note then put[#put + 1] = filled.note end
  end
  return put
end

-- What arm uses of this file (looked up at call time through defense, which this file extends): the vehicle it equips and the fuel
-- it puts in.
-- The one vehicle arm sees to (guns, fuel, grid, what it fetches and walks for), how many other combat vehicles stand about, and,
-- when none and what it would have taken is taken, who has it.
defense.arm_vehicle = function(rec, name, chosen)
  local e = rec.entity
  local v, combat = M.which(rec, "arm", name, chosen)
  local others = #combat
  for _, c in ipairs(combat) do if c == v then others = others - 1 end end
  local busy = {}
  if not v then
    for _, x in ipairs(e.surface.find_entities_filtered{position = e.position, radius = name and SEARCH or defense_equipment.REACH,
      force = e.force, type = containers.VEHICLE_TYPES}) do
      if not name or M.is_named(rec, x, name) then busy[#busy + 1] = route.taken(rec, x) end
    end
  end
  return v, others, #busy > 0 and table.concat(busy, "; ") or nil
end
defense.vehicle_fuel = fuel_up

local function leave(rec)
  engineer.leave_vehicle(rec)
  engineer.halt(rec)
end

---------------------------------------------------------------------------
-- Moving while fighting: a car or tank can't strafe and takes a while to get going, so it never stops with enemies about. It
-- circles the target (a spidertron walks the same circle by its autopilot); `away` drives off from it instead.

local OFFSETS = {0, -1 / 12, 1 / 12, -1 / 6, 1 / 6, -0.28, 0.28} -- (turns, off the way wanted)

-- Whether the vehicle's box at `p` meets a building, tree, rock or ground it can't drive on. Biters it just runs over. Things of its
-- own force keep a wider berth (`margin`, default 1.5 tiles round the box): no building of ours is ever scraped. (M.swept sweeps it along a way.)
local function blocked(v, p, margin)
  local box = v.prototype.collision_box
  local half = math.max(box.right_bottom.x, box.right_bottom.y) + 0.3
  local area = geometry.box_around(p, half)
  if v.surface.count_tiles_filtered{area = area, collision_mask = "player"} > 0 then return true end
  for _, o in ipairs(v.surface.find_entities_filtered{area = area}) do
    if o ~= v and o.type ~= "unit" and o.type ~= "spider-unit" and o.type ~= "character" and o.type ~= "corpse" and o.type ~= "spider-leg"
      and threat.collides(v.prototype, o.prototype) then return true end
  end
  local wide = half + (margin or 1.5)
  for _, o in ipairs(v.surface.find_entities_filtered{area = geometry.box_around(p, wide), force = v.force}) do
    if o ~= v and o.type ~= "character" and o.type ~= "corpse" and o.type ~= "spider-leg" and not containers.is_vehicle(o.type)
      and o.type ~= "entity-ghost" and threat.collides(v.prototype, o.prototype) then return true end
  end
  return false
end
-- How far along the way `(ux, uy)` (a unit vector) from `p` the vehicle's box is first blocked, within `distance` tiles: nil when the
-- whole way is free. The box is swept every 2.5 tiles, so what lies in the stopping distance and to the box's sides is seen.
function M.swept(v, p, ux, uy, distance)
  for d = 2.5, math.max(distance, 2.5), 2.5 do
    if blocked(v, {x = p.x + ux * d, y = p.y + uy * d}) then return d end
  end
  return nil
end

local function turret_turns(v)
  local ok, speed = pcall(function() return v.prototype.turret_rotation_speed end)
  return ok and speed ~= nil and speed > 0
end

-- How many of the zones ({x, y, r}: a worm's reach, the room a spawner keeps) hold `p`.
local function zone_hits(zones, p)
  local n = 0
  for _, z in ipairs(zones or {}) do
    if (p.x - z.x) ^ 2 + (p.y - z.y) ^ 2 < z.r * z.r then n = n + 1 end
  end
  return n
end

-- One tick of it. `m` keeps the state between ticks: give it a table of the job's own (`m.post`: where a spidertron goes instead of
-- round the target; `m.avoid`: zones a car or tank steers clear of while it circles; `m.goal`: a point it drives to instead of circling).
function M.orbit(rec, m, v, center, radius, away)
  local e = rec.entity
  local p = v.position
  local dx, dy = p.x - center.x, p.y - center.y
  local d = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
  dx, dy = dx / d, dy / d
  if v.type == "spider-vehicle" then
    if not v.autopilot_destination or game.tick % 20 == 0 then
      m.side = m.side or 1
      if math.abs(v.speed) < 0.02 then m.slow = (m.slow or 0) + 1 else m.slow = 0 end
      if m.slow > 3 then m.side, m.slow = -m.side, 0 end
      local angle = math.atan2(dy, dx) + (away and 0 or m.side * 0.7)
      local r = away and math.max(d, radius) + 10 or radius
      -- (A `m.post` set by the job: a spot it chose round the outside of a group, not the circle through the middle of it.)
      motion.send(v, (not away and m.post) or {x = center.x + math.cos(angle) * r, y = center.y + math.sin(angle) * r})
    end
    return
  end
  local heading = v.orientation * 2 * math.pi
  local hx, hy = math.sin(heading), -math.cos(heading)
  -- (The way round that it is already facing.)
  m.side = m.side or ((hx * -dy + hy * dx) >= 0 and 1 or -1)
  if game.tick >= (m.decide or 0) then
    m.decide = game.tick + 5
    local wx, wy
    if away then wx, wy = dx, dy
    elseif m.goal then
      -- (Going somewhere, not round something: straight at it, steering round what is in the way as it does round a target.)
      local gx, gy = m.goal.x - p.x, m.goal.y - p.y
      local gl = math.max(math.sqrt(gx * gx + gy * gy), 0.1)
      wx, wy = gx / gl, gy / gl
    elseif not turret_turns(v) then
      -- (Guns that only fire forward: passes at the target, out again when close.)
      if d < radius * 0.6 then m.out = true elseif d > radius * 1.2 then m.out = false end
      wx, wy = m.out and dx or -dx, m.out and dy or -dy
    else
      local err = math.max(math.min((d - radius) / radius * 2, 1.5), -1.5)
      wx, wy = -dy * m.side - dx * err, dx * m.side - dy * err
    end
    local want = math.atan2(wx, -wy) / (2 * math.pi)
    local ahead = math.max(4, math.abs(v.speed) * 45)
    local fires = defense.h.hazards(e)
    local best, best_score
    local cands = {}
    for i, off in ipairs(OFFSETS) do
      local a = (want + off) * 2 * math.pi
      local ax, ay = math.sin(a), -math.cos(a)
      cands[i] = {off = off, i = i, ax = ax, ay = ay, score = math.cos(off * 2 * math.pi) + 0.3 * (ax * hx + ay * hy)}
    end
    -- (With nothing burning the score is what ranks them: the best one that isn't blocked is the first of them in that order, so
    -- the others' boxes aren't searched. Fires only ever take from a score, so then every one is judged.)
    -- (Not `and not m.avoid`: judging every heading by the zones as well was tried in 0.2.80 and the tank then never finished a wide group:
    -- docs/roadmap.md, the tank item.)
    local lazy = #fires == 0
    if lazy then table.sort(cands, function(a, b) if a.score ~= b.score then return a.score > b.score end return a.i < b.i end) end
    for _, c in ipairs(cands) do
      local near = {x = p.x + c.ax * ahead / 2, y = p.y + c.ay * ahead / 2}
      local far = {x = p.x + c.ax * ahead, y = p.y + c.ay * ahead}
      if not M.swept(v, p, c.ax, c.ay, ahead) then
        local score = c.score
          - 0.8 * math.min(defense.h.burning(fires, near, 2.5) + defense.h.burning(fires, far, 2.5), 3)
          - 1.5 * math.min(zone_hits(m.avoid, near) + zone_hits(m.avoid, far), 3)
        if not best_score or score > best_score then best, best_score = want + c.off, score end
        if lazy then break end
      end
    end
    m.want = best
    if math.abs(v.speed) < 0.03 then m.slow = (m.slow or 0) + 1 else m.slow = 0 end
    -- Blocked ahead, or not getting anywhere: back out and go round the other way.
    if (not best or m.slow > 10) and game.tick >= (m.reverse_until or 0) then
      m.reverse_until, m.slow, m.side = game.tick + 60, 0, -m.side
    end
  end
  local straight, left, right = defines.riding.direction.straight, defines.riding.direction.left, defines.riding.direction.right
  if game.tick < (m.reverse_until or 0) then
    motion.pedals(v, defines.riding.acceleration.reversing, m.side > 0 and left or right)
    return
  end
  local diff = (((m.want or v.orientation) - v.orientation + 0.5) % 1) - 0.5
  -- As fast as it can still turn that circle in.
  local top = math.max(radius * 2 * math.pi * (v.prototype.rotation_speed or 0.01) * 0.8, 0.08)
  motion.pedals(v, (away or m.goal or math.abs(v.speed) < top * 1.25) and defines.riding.acceleration.accelerating or defines.riding.acceleration.nothing,
    diff > 0.02 and right or diff < -0.02 and left or straight)
end
defense.combat_drive = M.orbit


-- The vehicle a drive takes is the one it last drove from then on (memory).
local function driven(rec, job, args)
  job.named = args.named
  memory.drove(rec, job.vehicle)
  return job
end

-- `remembered`: the id of the vehicle memory has under the name asked for (tools_combat): that very one, wherever others stand.
jobs.kinds.drive = {
  start = function(rec, args)
    local e = rec.entity
    local target = {x = args.x, y = args.y}
    -- (`enter`: just get in. Where the vehicle stands is where "driving" ends; no danger to judge there.)
    if not args.enter then refuse_danger(rec, target) end
    if remote.is_group(args) then return remote.start_group(rec, args, target) end
    local known = args.remembered and memory.vehicle_by_id(rec, args.remembered)
    local v = known and known.entity or e.vehicle
    if not (v and v.valid) then
      v = M.which(rec, "drive", args.vehicle, not args.enter and target or nil)
      if not v then
        local busy = {}
        for _, o in ipairs(e.surface.find_entities_filtered{force = e.force, type = containers.VEHICLE_TYPES}) do
          if not args.vehicle or route.is_kind(o, args.vehicle) then busy[#busy + 1] = route.taken(rec, o) end
          if #busy >= 3 then break end
        end
        if #busy > 0 then util.fail(table.concat(busy, "; ")) end
        util.fail("No car, tank or spidertron of yours " .. (args.vehicle and ("called " .. args.vehicle .. " ") or "") ..
          "on this surface. Place one first")
      end
    end
    -- Called by remote: a vehicle that nobody sits in and whose prototype allows remote driving goes to the point by itself - what a
    -- player does from the map, with no remote item needed here (the spidertron's shortcut gives it free once its technology is
    -- researched). One that doesn't allow it (the base car) is driven from the seat.
    if M.by_remote(rec, v, args) then return driven(rec, remote.start(rec, v, target), args) end
    -- A vehicle of ours farther off that could be called is brought to the engineer first (the arm's ride): `call`, then the ride.
    local called = args.ride and util.distance(e.position, v.position) > RIDE_NEAR and e.vehicle ~= v and remote.refusal(rec, v) == nil
    local fuel = v.get_fuel_inventory()
    if fuel and fuel.is_empty() and v.type == "car" then
      if not carried_fuel(e, v) then
        local _, fueled, why, unread = wanted(rec, v)
        if not fueled then
          if unread then supply.refuse() end
          util.fail("The " .. route.name(v) .. " at " .. serpent.line(util.pos(v.position)) .. " has no fuel and you carry none that it burns, and none can be had where I may take from: bring some or ping the chest" .. why)
        end
      end
    end
    -- Fuel and ammo it needs that lie somewhere: fetched first.
    if wanted(rec, v)[1] and not (args.enter or called) then
      return driven(rec, {target = target, vehicle = v, leave = args.leave ~= false, stage = "fetch",
        describe = "driving the " .. route.name(v) .. " to " .. geometry.short_text(target) .. " (fetching fuel and ammo first)"}, args)
    end
    if args.enter then
      return driven(rec, {target = {x = v.position.x, y = v.position.y}, vehicle = v, leave = false, stage = e.vehicle == v and "drive" or "approach",
        describe = "getting into the " .. route.name(v)}, args)
    end
    if called then
      remote.start(rec, v, util.pos(e.position))
      return driven(rec, {target = target, vehicle = v, leave = args.leave ~= false, stage = "call", call_to = util.pos(e.position),
        describe = "calling the " .. route.name(v) .. " to me by remote, then driving it to " .. geometry.short_text(target)}, args)
    end
    return driven(rec, {target = target, vehicle = v, leave = args.leave ~= false, stage = e.vehicle == v and "drive" or "approach",
      describe = "driving the " .. route.name(v) .. " to " .. geometry.short_text(target)}, args)
  end,
  -- (What a remote trip left moving - a car keeps its last riding_state - stops when the job ends, however it ends.)
  release = remote.release,
  tick = function(rec, job)
    local e = rec.entity
    if job.members then return remote.tick_group(rec, job) end
    local v = job.vehicle
    if not v.valid then util.fail("The vehicle is gone") end
    if job.remote then return remote.tick(rec, job, v) end
    -- (A gun left empty - area ammo kept out beside the buildings at the start - is loaded once the vehicle is clear of them: fill_vehicle judges.)
    if game.tick % 120 == 0 and e.vehicle == v then
      local slots = containers.ammo_of(v)
      for i = 1, slots and #slots or 0 do
        if not slots[i].valid_for_read then defense.fill_vehicle(rec, v) break end
      end
    end
    local ok, result = pcall(function()
      if job.stage == "call" then
        if remote.tick(rec, job, v, job.call_to) then
          remote.reset(job)
          job.stage = "approach"
        end
        return nil
      end
      if job.stage == "fetch" then
        if not (job.current and job.current.kind == "steps") then
          local steps = wanted(rec, v)
          job.fetch, job.current = nil, nil -- (an older save's list of chests, and the walk to one)
          if steps[1] then
            job.current = jobs.kinds.steps.start(rec, {steps = steps, tolerant = true})
            job.current.kind = "steps"
          end
        end
        if job.current and not jobs.kinds.steps.tick(rec, job.current) then return nil end
        job.current, job.stage = nil, e.vehicle == v and "drive" or "approach"
        return nil
      end
      if job.stage == "approach" then
        -- Boarding what is within reach is never refused for danger (the owner's tank stood where the engineer had died, by a spawner);
        -- only a vehicle farther off is a trip to judge.
        if not job.current then
          if util.distance(e.position, v.position) <= BOARD_REACH then
            local box = v.bounding_box
            local size = math.max(box.right_bottom.x - box.left_top.x, box.right_bottom.y - box.left_top.y)
            job.current = {target = {x = v.position.x, y = v.position.y}, radius = 1.5 + size / 2, describe = "getting to the " .. route.name(v)}
          else
            job.current = jobs.kinds.walk.start(rec, {x = v.position.x, y = v.position.y})
          end
        end
        if not jobs.kinds.walk.tick(rec, job.current) then return nil end
        job.current = nil
        if wait_for_robots(rec, job) then return nil end
        local busy = route.seated(rec, v)
        if busy then util.fail(busy) end
        job.supplied = put_in(rec, e, v)
        local seated
        v, seated = route.seat(rec, v)
        job.vehicle = v
        if not seated then util.fail("Couldn't get into the " .. route.name(v) .. " at " .. serpent.line(util.pos(v.position))) end
        engineer.halt(rec)
        job.stage = "drive"
        return nil
      end
      if v.get_driver() ~= e then util.fail("The engineer is no longer in the " .. route.name(v)) end
      -- (Told to get in, or not to get out there: its own work leaves it in the seat, engineer.may_get_out.)
      rec.stay_in = not job.leave and v or nil
      local d = util.distance(v.position, job.target)
      if d <= ARRIVE then
        if not motion.stopped(v) then return nil end
        if job.leave then leave(rec) end
        return {arrived = true, position = util.pos(v.position), vehicle = route.name(v), left_vehicle = job.leave or nil,
          supplied = job.supplied and #job.supplied > 0 and job.supplied or nil,
          damaged = places.broken(rec, true)[1] and "it hit buildings of yours on the way: they are remembered and I repair them when idle, from repair packs" or nil,
          goal_moved = job.goal_moved,
          short = job.point and locate.short_of(job.point, v.position) or nil,
          clearance = job.margin_dropped and "no route kept a margin from buildings: drove the tightest one" or nil,
          note = (not job.leave) and "Still in the vehicle: call drive with leave true to get out." or nil}
      end
      if v.type == "spider-vehicle" then
        motion.keep(v, job.target)
        return nil
      end
      -- A car or tank: a path for its own size, then steered along it; stuck means back up and ask again.
      return route.follow(rec, job, v, job.target)
    end)
    if not ok then
      -- A failed drive leaves the vehicle stopped and the engineer on foot.
      motion.stop(v)
      leave(rec)
      error(result, 0)
    end
    return result
  end,
}

-- A step of another job (arm's walk to far chests): the same drive, on to the point and out of it. The engineer boards the vehicle it is
-- beside, drives (or rides the spidertron) there by the same code, and gets out at the end.
jobs.kinds.ride = {
  start = function(rec, step)
    local job = jobs.kinds.drive.start(rec, {x = step.x, y = step.y, leave = true, vehicle = step.vehicle, ride = true})
    job.describe = "riding the " .. route.name(job.vehicle) .. " to " .. serpent.line({step.x, step.y})
    return job
  end,
  tick = function(rec, job) return jobs.kinds.drive.tick(rec, job) end,
  release = remote.release,
}
-- The vehicle arm rides to far chests, if there is one: a free one of ours within 20 tiles of the engineer, that can move (a burner one with
-- fuel in it or fuel carried that it burns; a spidertron needs none) - or one farther off that can be sent by remote (vehicle_remote.refusal:
-- brought to the engineer first, which beats walking to it). nil: it walks.
defense.ride_vehicle = function(rec, _, name) return M.which(rec, "ride", name) end

-- Gets the engineer out now (drive with leave and no target).
function M.leave_now(rec)
  local v = engineer.leave_vehicle(rec)
  engineer.halt(rec)
  if not v then return {left_vehicle = false, note = "The engineer isn't in a vehicle"} end
  return {left_vehicle = true, vehicle = route.name(v), position = util.pos(rec.entity.position)}
end

M.is_group = remote.is_group -- (whether the call means several vehicles)

return M
