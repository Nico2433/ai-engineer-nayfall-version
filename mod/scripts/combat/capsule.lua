-- Thrown capsules (grenades, poison, slowdown, combat robots) used in a fight, everything read from the capsule's prototypes
-- (threat.capsule): what it does where it lands, to whom (each area's `force` and `entity_flags` say whether it can reach buildings
-- or the engineer: a poison cloud hits what breathes, a slowdown sticker only enemies, a grenade everything), how long it lasts.
-- A character without a player has no cursor to throw from: the game's own throw is called on the held stack (M.throw).
local barred = require("scripts.core.barred")
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local faster = require("scripts.knowledge.faster")
local engineer = require("scripts.crew.engineer")
local motion = require("scripts.crew.motion")
local threat = require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
local H = defense.h
local arms = require("scripts.knowledge.arms")
local kit = require("scripts.combat.kit")
local gunproto = require("scripts.core.gun_proto")
local M = {}

local OWN_SAFE = {enemy = true, ["not-same"] = true, ["not-friend"] = true}
local WATCH = 35          -- enemies this near are what a throw is judged on
local CHASED = 25         -- a faster group this near is chasing
local REFRESH = 0.2       -- a sticker with less than this share of its time left counts as gone
local ROBOTS_AT_ONCE = 4

-- An area that names only breathing things ("breaths-air": a poison cloud) spares buildings. One that names no flags is given every
-- flag by the game's defaults, which is what a grenade has.
local function living_only(area)
  local flags, n, breathes = area.flags or {}, 0, false
  for k, v in pairs(flags) do
    n = n + 1
    if k == "breaths-air" or v == "breaths-air" then breathes = true end
  end
  return breathes and n <= 2
end

-- Whether some area of the capsule's reaches what it spares in `kind`: "buildings" (own structures), "character" (the engineer).
local function reaches(cap, kind)
  for _, a in ipairs(cap.info.areas) do
    if not OWN_SAFE[a.force] then
      if kind == "character" then return true, a.radius end
      if not living_only(a) then return true, a.radius end
    end
  end
  return false
end

-- Whether throwing `cap` at `point` is allowed: nothing of ours or a friend's that it can hurt inside it (arms.own_near), the
-- engineer outside it too (and what a cloud spreads to).
-- `from`: where the engineer will stand when it lands (default: where it is).
local function guard(rec, cap, point, from)
  local e = rec.entity
  local widest = 0
  for _, a in ipairs(cap.info.areas) do widest = math.max(widest, a.radius) end
  widest = math.max(widest, cap.cloud and cap.cloud.radius or 0)
  -- (Whatever can hurt anything of the shooter's side can hurt the living of it: other engineers and players, a friend's.)
  local hits, me, mr = reaches(cap, "buildings"), reaches(cap, "character")
  if hits or me then
    local own = arms.own_near(e, point, widest + arms.BLAST_MARGIN, nil, nil, not hits)
    if own then return false, {code = "would_hit", name = own.name, mine = own.force == e.force, force = own.force ~= e.force and own.force.name or nil} end
  end
  if me and defense.reaches_from(from or e.position, {own = math.max(mr, widest) + 1}, point) then return false, {code = "would_hit_me"} end
  return true
end

local function enemies_of(units)
  local out = {}
  for _, u in ipairs(units) do out[#out + 1] = {resist = threat.resistances(u.prototype), weight = 1} end
  return out
end

-- The share of what the capsule would do that these enemies' resistances let through.
local function effect(cap, units, override)
  local list = enemies_of(units)
  if override then for _, x in ipairs(list) do x.resist = override end end
  local eff = threat.effective(cap.info, list)
  local raw = threat.effective(cap.info, {{resist = {}, weight = 1}})
  return eff, raw
end

local function carrying(e)
  local out = {}
  local ctx = threat.robot_context(e)
  for _, s in ipairs(e.get_main_inventory().get_contents()) do
    local cap = not barred.has(s.name) and threat.capsule(s.name)
    if cap then out[#out + 1] = cap end
  end
  -- (The best robots first: among capsules that put robots out, the one whose robots do the most in all is thrown.)
  table.sort(out, function(a, b)
    local x, y = threat.robot_worth(a, ctx), threat.robot_worth(b, ctx)
    if x ~= y then return x > y end
    return a.name < b.name
  end)
  return out
end

local function slowed(units, cap)
  local n = 0
  for _, u in ipairs(units) do
    local fresh = false
    for _, st in ipairs(u.stickers or {}) do
      if st.name == cap.sticker then
        local ok, left = pcall(function() return st.time_to_live end)
        fresh = fresh or not ok or left == nil or left > (cap.sticker_ticks or 0) * REFRESH
      end
    end
    if fresh then n = n + 1 end
  end
  return n
end

local function near(list, point, radius)
  local n = 0
  for _, u in ipairs(list) do if util.distance(u.position, point) <= radius then n = n + 1 end end
  return n
end

-- Aiming ahead. The projectile flies from the engineer's hand at the capsule's own starting speed, gaining its acceleration every tick
-- (up to its max speed): x(k) = v0*k + a*k*(k+1)/2 after k ticks, read from the projectile prototype (measured: 15 ticks for 5 tiles,
-- 28 for 10, 38 for 15). The units move meanwhile, so the point aimed at is where the group will be when it lands: each unit's
-- velocity from where it was a few ticks ago (M.tick), carried for the flight time, a unit stopping where it reaches what it hits (its
-- attack range from the engineer's own place by then), the flight time found again from the point chosen (twice), the point that puts
-- the most predicted members inside the effect's radius. Used for the slowdown (8 of 8 runs slowing most of a group, 6.8 of 8 on
-- average, against 5 of 8 and 4.0 aiming at where it stands); not for grenades or poison, which it made worse (see choose).
M.lead = true
M.lead_damage = true
local SAMPLE = 90        -- ticks of a unit's past positions kept
local MIN_SAMPLE = 15    -- the least a velocity is read over

local function flight_ticks(cap, d)
  d = math.min(d, cap.range)
  local v0, a, vmax = cap.speed or 0.3, cap.acceleration or 0, cap.max_speed or math.huge
  local x, k = 0, 0
  while x < d and k < 300 do
    k = k + 1
    x = x + math.min(v0 + a * k, vmax)
  end
  return k
end

-- Velocity (tiles a tick) from the oldest sample at least MIN_SAMPLE ticks back (else the oldest there is), nil when too short.
local function velocity_of(history)
  local newest = history and history[#history]
  if not newest then return nil end
  local from
  for i = #history - 1, 1, -1 do
    from = history[i]
    if newest.tick - from.tick >= MIN_SAMPLE * 2 then break end
  end
  if not from or newest.tick - from.tick < MIN_SAMPLE then return nil end
  local dt = newest.tick - from.tick
  return {x = (newest.x - from.x) / dt, y = (newest.y - from.y) / dt}
end

local function record(store, key, entity)
  local h = store[key] or {}
  store[key] = h
  h[#h + 1] = {tick = game.tick, x = entity.position.x, y = entity.position.y}
  while #h > 1 and game.tick - h[1].tick > SAMPLE do table.remove(h, 1) end
end

local function stop_distance(u)
  local ok, r = pcall(function() return gunproto.attack(u.prototype).range end)
  return (ok and r or 1) + 1
end

-- Where `u` is after `t` ticks, with the engineer then at `future`.
local function predicted(rec, u, t, future)
  if not M.lead then return u.position end
  local v = rec.velocity and rec.velocity[u.unit_number]
  if not v then return u.position end
  local speed = math.sqrt(v.x * v.x + v.y * v.y)
  if speed < 0.02 then return u.position end
  local okp, top = pcall(function() return u.prototype.speed end)
  if okp and top and speed > top * 1.15 then v = {x = v.x * top / speed, y = v.y * top / speed}; speed = top end
  -- A unit running at the engineer runs flat out (units don't accelerate): a speed read over a moment that began with its standing
  -- or turning (it needs a few ticks to set off after being sent) is taken up to its top speed. Not for one heading elsewhere.
  if okp and top and speed >= top * 0.3 and speed < top then
    local dx, dy = future.x - u.position.x, future.y - u.position.y
    local len = math.sqrt(dx * dx + dy * dy)
    if len > 0.5 and (v.x * dx + v.y * dy) / (speed * len) > 0.8 then v = {x = v.x * top / speed, y = v.y * top / speed}; speed = top end
  end
  local travel = speed * t
  local d = util.distance(u.position, future)
  local limit = math.max(d - stop_distance(u), 0)
  local k = (travel > limit and travel > 0) and (limit / travel) or 1
  return {x = u.position.x + v.x * t * k, y = u.position.y + v.y * t * k}
end

-- The point to throw at: {point, members predicted inside `radius`, flight ticks}.
local function aim(rec, units, cap, radius, reachable, unclamped)
  local e = rec.entity
  local ve = rec.velocity and rec.velocity[0] or {x = 0, y = 0}
  local best
  for _, seed in ipairs(units) do
    if reachable(seed) then
      local t = flight_ticks(cap, util.distance(e.position, seed.position))
      local point
      for _ = 1, 2 do
        local future = {x = e.position.x + ve.x * t, y = e.position.y + ve.y * t}
        point = predicted(rec, seed, t, future)
        t = flight_ticks(cap, util.distance(e.position, point))
      end
      local future = {x = e.position.x + ve.x * t, y = e.position.y + ve.y * t}
      point = predicted(rec, seed, t, future)
      local d = util.distance(e.position, point)
      if d > cap.range and not unclamped then
        point = {x = e.position.x + (point.x - e.position.x) * cap.range / d, y = e.position.y + (point.y - e.position.y) * cap.range / d}
        d = cap.range
      end
      local count = 0
      for _, u in ipairs(units) do
        if util.distance(predicted(rec, u, t, future), point) <= radius then count = count + 1 end
      end
      if not best or count > best.count or (count == best.count and d < best.d) then best = {point = point, count = count, d = d, ticks = t, future = future} end
    end
  end
  return best
end

-- What to throw, and where: {cap, point} or nil and why not. `units`: the hostile mobile things near; `resist` replaces their
-- resistances (tests).
function M.choose(rec, units, resist)
  local e = rec.entity
  if #units == 0 then return nil, "no_enemies" end
  local caps = carrying(e)
  if #caps == 0 then return nil, "no_capsule" end
  local nearest, nd
  for _, u in ipairs(units) do
    local d = util.distance(e.position, u.position)
    if not nd or d < nd then nearest, nd = u, d end
  end
  local better_area = kit.better_area(e)
  local why = {code = "capsule_nothing"}
  -- Robots: the damage ones by what they do to these enemies under the force's research; the ones that soak when a faster group is on the
  -- engineer's heels and it has to break contact (the most health between them and it).
  local rctx, fast = threat.robot_context(e), 0
  for _, u in ipairs(units) do
    if faster(e, u.prototype) and util.distance(e.position, u.position) <= CHASED then fast = fast + 1 end
  end
  local pick_robot, pick_value
  for _, cap in ipairs(caps) do
    if cap.robots then
      local damage, soak = threat.robot_worth(cap, rctx)
      local value = fast > 0 and soak or damage
      if not pick_value or value > pick_value then pick_robot, pick_value = cap, value end
    end
  end
  local best, best_rank
  for _, cap in ipairs(caps) do
    local rank, point, no
    if #cap.info.hits > 0 and not cap.sticker and not cap.robots and better_area then
      no = "a better area gun is loaded"
    elseif cap.robots and cap ~= pick_robot then
      no = "another robot capsule does more here" .. (fast > 0 and " (the one that soaks most, with a faster group chasing)" or "")
    elseif cap.robots then
      local ours = e.surface.count_entities_filtered{position = e.position, radius = 40, force = e.force, type = "combat-robot", limit = ROBOTS_AT_ONCE}
      if ours < ROBOTS_AT_ONCE and nd <= cap.range then rank, point = 2, nearest.position else no = "robots already out" end
    elseif cap.sticker and #cap.info.hits == 0 and #cap.info.dot == 0 then
      -- (A slowdown: for a group faster than the engineer that is chasing it.)
      local fast = 0
      for _, u in ipairs(units) do
        if faster(e, u.prototype) and util.distance(e.position, u.position) <= CHASED then fast = fast + 1 end
      end
      local sent = rec.capsule_sent and rec.capsule_sent[cap.name]
      -- (One thrown a moment ago is still in the air: its sticker isn't on anyone yet, and a second would pile on.)
      if sent and game.tick - sent < math.ceil(cap.range / math.max(cap.speed or 0.3, 0.05)) + 60 then no = "the last one is still on its way"
      elseif fast == 0 then no = "nothing faster than me is chasing"
      elseif slowed(units, cap) >= math.max(1, math.floor(#units / 2)) then no = "the group is already slowed (a second one only refreshes it)"
      else
        local at, count = nearest.position, 0
        for _, u in ipairs(units) do
          local c = near(units, u.position, 6)
          if c > count then at, count = u.position, c end
        end
        -- (Where the group will be when the capsule lands: it needs a moment's watching first, to know which way and how fast they run.)
        local radius = math.max(cap.info.radius, 3)
        if M.lead and rec.history and not (rec.velocity and rec.velocity[nearest.unit_number]) then
          no = "reading how they run"
        else
          local led = aim(rec, units, cap, radius, function(u) return util.distance(e.position, u.position) <= cap.range end)
          if led then at = led.point; rec.aimed = {count = led.count, ticks = led.ticks, tick = game.tick} end
          if util.distance(e.position, at) <= cap.range then rank, point = 3, at else no = "out of range" end
        end
      end
    else
      local at, count = nil, 0
      local radius = math.max(cap.info.radius, cap.cloud and cap.cloud.radius or 0, 2)
      for _, u in ipairs(units) do
        local c = near(units, u.position, radius)
        if c > count and util.distance(e.position, u.position) <= cap.range + (M.lead_damage and not cap.cloud and 20 or 0) then at, count = u.position, c end
      end
      local needed = cap.cloud and 2 or 3
      if not at then no = "out of range"
      elseif count < needed then no = "too few enemies together (" .. count .. ")"
      else
        local eff, raw = effect(cap, units, resist)
        if eff <= 0 or eff < raw * 0.25 then no = "they resist it (" .. string.format("%.0f", raw > 0 and eff / raw * 100 or 0) .. "% gets through)"
        else
          local ok, reason
          -- When, not only where. A blast thrown at a group running at the engineer lands behind it (the group covers ~9 tiles in the
          -- flight). Measured per throw: the group stayed bunched (spread ~2, all 8 inside the blast) and the aim was 8-9 tiles behind
          -- it. So the group is led, and the throw goes as soon as the predicted impact is in range and clear of where the engineer
          -- will stand then, the group still 25-30 tiles off; later that point is on the engineer, and the group where it is stays the
          -- target as before. The speed counts for the prediction (predicted()): read over a moment that began with the units still
          -- setting off, it was too low in 1 run in 3 and the throw missed; taken up to top speed for a unit heading at the engineer
          -- it hurt all 8 in 16 of 16 runs against 5 of 8 on average at the group. Not for a cloud: poison held the group about the
          -- same either way (11.9 against 11.4 unit-seconds) and the test engineer died in both.
          if M.lead_damage and not cap.cloud then
            local led = aim(rec, units, cap, radius, function(u) return util.distance(e.position, u.position) <= cap.range + 20 end, true)
            if led and led.d <= cap.range and led.count >= needed then
              ok, reason = guard(rec, cap, led.point, led.future)
              if ok then at = led.point end
            end
          end
          if not ok and util.distance(e.position, at) > cap.range then no = "not in range yet"
          else
            if not ok then ok, reason = guard(rec, cap, at) end
            if ok then rank, point = 1, at else no = reason end
          end
        end
      end
    end
    if rank and (not best_rank or rank > best_rank) then best, best_rank = {cap = cap, point = point}, rank end
    if no then why = {code = "capsule_no", name = cap.name, because = no} end
  end
  if best then return best end
  return nil, why
end

-- Throws it from the engineer's inventory (LuaItemStack.use_capsule: the game's own throw, its projectile and the item used). The
-- game throws at once, ignores the cooldown and uses the item up with nothing thrown beyond the capsule's range (probed on 2.1.28),
-- so the range is checked on this tick and the cooldown is the mod's.
function M.throw(rec, choice)
  local e, cap = rec.entity, choice.cap
  local main = e.get_main_inventory()
  -- (A name alone finds the normal quality only, and `carrying` lists every quality.)
  local stack = main.find_item_stack(cap.name)
  for _, held in ipairs(stack and {} or main.get_contents()) do
    if held.name == cap.name then stack = main.find_item_stack{name = held.name, quality = held.quality} break end
  end
  if not stack or util.distance(e.position, choice.point) > cap.range + 0.01 then return false end
  local ok, used = pcall(function() return stack.use_capsule(e, choice.point) end)
  if not (ok and used) then return false end
  rec.capsule_next = game.tick + math.max(cap.cooldown, 30)
  rec.capsule_last = {item = cap.name, at = util.pos(choice.point), tick = game.tick}
  rec.capsule_thrown = (rec.capsule_thrown or 0) + 1
  rec.capsule_sent = rec.capsule_sent or {}
  rec.capsule_sent[cap.name] = game.tick
  if cap.cloud and reaches(cap, "character") then
    rec.capsule_clouds = rec.capsule_clouds or {}
    rec.capsule_clouds[#rec.capsule_clouds + 1] = {x = choice.point.x, y = choice.point.y, r = math.max(cap.cloud.radius, cap.info.radius) + 2,
      untill = game.tick + (cap.cloud.duration or 1200)}
  end
  return true
end

-- Out of a cloud of ours that can hurt it.
local function keep_out(rec)
  local e = rec.entity
  local clouds, keep, inside = rec.capsule_clouds, {}, false
  if not clouds then return end
  for _, c in ipairs(clouds) do
    if game.tick < c.untill then
      keep[#keep + 1] = c
      if util.distance(e.position, c) < c.r then
        inside = true
        local direction = H.step_toward(e, e.position.x - c.x, e.position.y - c.y)
        if direction and motion.push(rec, direction) then rec.keeping_out = true end
      end
    end
  end
  rec.capsule_clouds = keep
  -- (A step once set goes on: out of it, or the cloud gone, it is asked to stop. Only a body no job leads is pushed: motion.push.)
  if rec.keeping_out and not inside then
    rec.keeping_out = nil
    engineer.halt(rec)
  end
end

-- Every 15 ticks while the engineer fights on foot (engineer.defend).
-- Equipment that fires only when told to (the discharge defense) is fired the way the game's own remote does it: the capsule item with
-- an "equipment-remote" action, used from the engineer's hand by script (LuaItemStack.use_capsule). It takes the equipment's own
-- energy, and what it does is the equipment's own attack, not an imitation (tested: 6 medium biters dead in 3 s, 2 MJ off its buffer).
-- Fired when enough enemies stand within its reach, or one that is big, and the equipment holds a charge; never twice in its cooldown.
local function discharge(rec, units)
  local e = rec.entity
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local grid = armor and armor.valid_for_read and armor.grid
  if not grid or game.tick < (rec.discharge_next or 0) then return end
  local inv = e.get_main_inventory()
  for i = 1, #inv do
    local stack = inv[i]
    if stack.valid_for_read then
      local ok, ca = pcall(function() return stack.prototype.capsule_action end)
      if ok and ca and ca.type == "equipment-remote" and ca.equipment then
        local proto = prototypes.equipment[ca.equipment]
        local ap = proto and gunproto.attack(proto)
        local cost = ap and ap.ammo_type and ap.ammo_type.energy_consumption or 0
        local reach = (ap and ap.range or 10) + 1
        local charged = false
        for _, q in ipairs(grid.equipment) do
          if q.name == ca.equipment and q.energy >= math.max(cost, 1) then charged = true end
        end
        if charged then
          local near, big = 0, 0
          for _, u in ipairs(units) do
            if util.distance(u.position, e.position) <= reach then
              near = near + 1
              if u.max_health >= 8 * math.max(e.max_health / 25, 1) then big = big + 1 end
            end
          end
          if near >= 3 or big >= 1 then
            local used_ok, used = pcall(function() return stack.use_capsule(e, e.position) end)
            if used_ok and used then
              rec.discharged = (rec.discharged or 0) + 1
              rec.discharge_next = game.tick + math.max(ap and ap.cooldown or 60, 60)
              return true
            end
          end
        end
      end
    end
  end
end

-- (`M.auto = false` leaves the throwing to a test that decides by itself.)
M.auto = true

function M.tick(rec)
  local e = rec.entity
  if e.vehicle or not M.auto then return end
  keep_out(rec)
  local units = {}
  for _, u in ipairs(defense.hostile_near(e, WATCH)) do
    if enemies.moves(u.type) and engineer.may_shoot(rec, u) then units[#units + 1] = u end
  end
  -- (Where each has been over the last moments: how fast and which way they run, and the engineer itself.)
  rec.history = rec.history or {}
  record(rec.history, 0, e)
  rec.velocity = {[0] = velocity_of(rec.history[0])}
  for _, u in ipairs(units) do
    if u.unit_number then
      record(rec.history, u.unit_number, u)
      rec.velocity[u.unit_number] = velocity_of(rec.history[u.unit_number])
    end
  end
  for n in pairs(rec.history) do
    local h = rec.history[n]
    if n ~= 0 and game.tick - h[#h].tick > SAMPLE then rec.history[n] = nil end
  end
  if #units > 0 then discharge(rec, units) end
  if game.tick < (rec.capsule_next or 0) then return end
  if #units == 0 then return end
  local choice = M.choose(rec, units)
  if choice then M.throw(rec, choice) end
end

engineer.use_capsules = M.tick

return M
