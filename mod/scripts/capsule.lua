-- Thrown capsules (grenades, poison, slowdown, combat robots) used in a fight, everything read from the capsule's prototypes
-- (threat.capsule): what it does where it lands, to whom (each area's `force` and `entity_flags` say whether it can reach buildings
-- or the engineer: a poison cloud hits what breathes, a slowdown sticker only enemies, a grenade everything), how long it lasts.
-- A character can't use a capsule from a cursor, so the projectile the capsule's action would create is made by script and the
-- item used up, as the game's own throw does.
local util = require("scripts.util")
local engineer = require("scripts.engineer")
local threat = require("scripts.threat")
local defense = require("scripts.defense")
local H = defense.h
local kit = require("scripts.kit")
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

-- Whether throwing `cap` at `point` is allowed: no building of ours inside an area that can hit buildings, the engineer outside
-- one that can hit it (and what a cloud spreads to).
local function guard(rec, cap, point)
  local e = rec.entity
  local widest = 0
  for _, a in ipairs(cap.info.areas) do widest = math.max(widest, a.radius) end
  widest = math.max(widest, cap.cloud and cap.cloud.radius or 0)
  local hits, r = reaches(cap, "buildings")
  if hits then
    local own = H.own_near(e, point, math.max(r, widest) + H.BLAST_MARGIN)
    if own then return false, "it would reach my " .. own.name end
  end
  local me, mr = reaches(cap, "character")
  if me and defense.reaches_from(e.position, {own = math.max(mr, widest) + 1}, point) then return false, "it would reach me" end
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
  for _, s in ipairs(e.get_main_inventory().get_contents()) do
    local cap = threat.capsule(s.name)
    if cap then out[#out + 1] = cap end
  end
  table.sort(out, function(a, b) return a.name < b.name end)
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

-- What to throw, and where: {cap, point} or nil and why not. `units`: the hostile mobile things near; `resist` replaces their
-- resistances (tests).
function M.choose(rec, units, resist)
  local e = rec.entity
  if #units == 0 then return nil, "no enemies near" end
  local caps = carrying(e)
  if #caps == 0 then return nil, "no capsule" end
  local nearest, nd
  for _, u in ipairs(units) do
    local d = util.distance(e.position, u.position)
    if not nd or d < nd then nearest, nd = u, d end
  end
  local better_area = kit.better_area(e)
  local why = "nothing worth throwing"
  local best, best_rank
  for _, cap in ipairs(caps) do
    local rank, point, no
    if #cap.info.hits > 0 and not cap.sticker and not cap.robots and better_area then
      no = "a better area gun is loaded"
    elseif cap.robots then
      local ours = #e.surface.find_entities_filtered{position = e.position, radius = 40, force = e.force, type = "combat-robot"}
      if ours < ROBOTS_AT_ONCE and nd <= cap.range then rank, point = 2, nearest.position else no = "robots already out" end
    elseif cap.sticker and #cap.info.hits == 0 and #cap.info.dot == 0 then
      -- (A slowdown: for a group faster than the engineer that is chasing it.)
      local fast = 0
      for _, u in ipairs(units) do
        local ok, speed = pcall(function() return u.prototype.speed end)
        if ok and speed and speed > e.character_running_speed and util.distance(e.position, u.position) <= CHASED then fast = fast + 1 end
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
        if util.distance(e.position, at) <= cap.range then rank, point = 3, at else no = "out of range" end
      end
    else
      local at, count = nil, 0
      local radius = math.max(cap.info.radius, cap.cloud and cap.cloud.radius or 0, 2)
      for _, u in ipairs(units) do
        local c = near(units, u.position, radius)
        if c > count and util.distance(e.position, u.position) <= cap.range then at, count = u.position, c end
      end
      local needed = cap.cloud and 2 or 3
      if not at then no = "out of range"
      elseif count < needed then no = "too few enemies together (" .. count .. ")"
      else
        local eff, raw = effect(cap, units, resist)
        if eff <= 0 or eff < raw * 0.25 then no = "they resist it (" .. string.format("%.0f", raw > 0 and eff / raw * 100 or 0) .. "% gets through)"
        else
          local ok, reason = guard(rec, cap, at)
          if ok then rank, point = 1, at else no = reason end
        end
      end
    end
    if rank and (not best_rank or rank > best_rank) then best, best_rank = {cap = cap, point = point}, rank end
    if no then why = cap.name .. ": " .. no end
  end
  if best then return best end
  return nil, why
end

-- Throws it: the projectile the capsule's action makes, the item used up.
function M.throw(rec, choice)
  local e, cap = rec.entity, choice.cap
  if e.get_item_count(cap.name) == 0 then return false end
  local ok, made = pcall(function()
    return e.surface.create_entity{name = cap.projectile, position = e.position, target = choice.point, speed = cap.speed,
      force = e.force, source = e, max_range = cap.range}
  end)
  if not (ok and made) then return false end
  e.remove_item{name = cap.name, count = 1}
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
  local clouds, keep = rec.capsule_clouds, {}
  if not clouds then return end
  for _, c in ipairs(clouds) do
    if game.tick < c.untill then
      keep[#keep + 1] = c
      if util.distance(e.position, c) < c.r then
        local direction = H.step_toward(e, e.position.x - c.x, e.position.y - c.y)
        if direction then e.walking_state = {walking = true, direction = direction} end
      end
    end
  end
  rec.capsule_clouds = keep
end

-- Every 15 ticks while the engineer fights on foot (engineer.defend).
function M.tick(rec)
  local e = rec.entity
  if e.vehicle then return end
  keep_out(rec)
  if game.tick < (rec.capsule_next or 0) then return end
  local units = {}
  for _, u in ipairs(defense.hostile_near(e, WATCH)) do
    if u.type ~= "turret" and u.type ~= "unit-spawner" then units[#units + 1] = u end
  end
  if #units == 0 then return end
  local choice = M.choose(rec, units)
  if choice then M.throw(rec, choice) end
end

engineer.use_capsules = M.tick

return M
