-- Defense ammo upkeep: owned turrets and artillery kept loaded while the engineer is idle.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local autopilot = require("scripts.auto.autopilot")
local threat = require("scripts.combat.threat")
local M = require("scripts.combat.defense_shared")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_reaction = require("scripts.combat.defense_reaction")
local defense_vehicle = require("scripts.combat.defense_vehicle")
local AMMO_FILL = defense_ammo.AMMO_FILL
local AMMO_LOW = defense_ammo.AMMO_LOW
local ARTILLERY_TYPES = defense_ammo.ARTILLERY_TYPES
local SHELL_FILL = defense_ammo.SHELL_FILL
local SHELL_LOW = defense_ammo.SHELL_LOW
local SHORT_TOLD = defense_ammo.SHORT_TOLD
local TURRET_TYPES = defense_ammo.TURRET_TYPES
local UPKEEP_TICKS = defense_ammo.UPKEEP_TICKS
local ammo_count = defense_ammo.ammo_count
local ammo_names = defense_ammo.ammo_names
local ammo_rank = defense_ammo.ammo_rank
local best_ammo = defense_ammo.best_ammo
local craft = defense_ammo.craft
local craftable_ammo = defense_ammo.craftable_ammo
local makeable_ammo = defense_ammo.makeable_ammo
local owned = defense_ammo.owned
local turret_categories = defense_ammo.turret_categories
local why_not = defense_ammo.why_not
local hostile_near = defense_reaction.hostile_near
local repairs = defense_vehicle.repairs

-- The ammo a turret is reloaded with: by what it does against the enemies near it (threat.value_vs, their resistances per family), with
-- hysteresis - the kind already in it stays unless another does 15% more - from what `holder` carries (`need`: how many it must have).
local RELOAD_BETTER = 1.15
local function reload_ammo(holder, t, need)
  local cats = turret_categories(t)
  local ok, ap = pcall(function() return t.prototype.attack_parameters end)
  local enemies = threat.enemies(t.surface, t.force, t.position, 60)
  local vs = ok and ap and {force = t.force, ap = ap, enemies = enemies, turret = t.name} or nil
  local name, have = best_ammo(holder, cats, need, vs)
  local inv = t.get_inventory(defines.inventory.turret_ammo)
  local current = inv and inv[1] and inv[1].valid_for_read and inv[1].name or nil
  if vs and current and name and current ~= name and holder.get_item_count(current) >= (need or 1) then
    if threat.value_vs(vs.force, ap, name, enemies, t.name) < threat.value_vs(vs.force, ap, current, enemies, t.name) * RELOAD_BETTER then
      name, have = current, holder.get_item_count(current)
    end
  end
  return name, have, vs
end
local function upkeep(rec, e)
  local turrets = owned(rec, TURRET_TYPES)
  local arty = owned(rec, ARTILLERY_TYPES)
  local d = rec.defense or {}
  rec.defense = d
  if #turrets == 0 and #arty == 0 then d.short, d.low = nil, nil; return end
  local low = {}
  for _, t in ipairs(turrets) do
    local n = ammo_count(t)
    if n < AMMO_LOW then low[#low + 1] = {t = t, n = n, fill = AMMO_FILL} end
  end
  for _, t in ipairs(arty) do
    local n = ammo_count(t)
    if n < SHELL_LOW then low[#low + 1] = {t = t, n = n, fill = SHELL_FILL} end
  end
  d.low = #low > 0 or nil -- (engineer.care leaves the plates for magazines while this is set)
  if #low == 0 then d.short = nil; return end
  -- A turret that is under attack and nearly dry is topped up even in the middle of another job (as the evade reaction does): the job is
  -- set aside and goes on after. Not while it is fighting or clearing itself (those load their own).
  local job = rec.job
  if job and not (job.kind == "evade" or job.kind == "clear" or job.defense == "upkeep" or job.defense == "arm" or job.aside_upkeep) then
    for _, l in ipairs(low) do
      if l.n < AMMO_LOW / 2 and #hostile_near(l.t, 35) > 0 and game.tick >= (d.next_upkeep or 0) then
        local cats = turret_categories(l.t)
        local name, have = reload_ammo(e, l.t, 1)
        if name and have > 0 then
          local give = math.min(l.fill - l.n, have)
          local started = jobs.kinds.steps.start(rec, {steps = {{action = "insert", item = name, count = give, x = l.t.position.x, y = l.t.position.y, tag = "ammo"}},
            tolerant = true, defense = "upkeep", describe = "reloading a turret under attack"})
          started.kind, started.aside_upkeep = "steps", job
          jobs.log(rec, "aside-for-reload", job)
          engineer.halt(rec)
          rec.job = started
          d.next_upkeep = game.tick + 300
          return
        end
      end
    end
    return
  end
  if rec.job or rec.starter or rec.held_order or rec.crafting or e.crafting_queue_size > 0 then return end
  if game.tick < (d.next_upkeep or 0) then return end
  -- Held ammo, then ammo in the engineer's own chests, then crafting.
  local steps, loaded_by, need_craft = {}, {}, {}
  local chests = {}
  for _, c in ipairs(owned(rec, {container = true})) do chests[#chests + 1] = c end
  local reserved = {}
  local function reserve(name, n) reserved[name] = (reserved[name] or 0) + n end
  local missing_kind
  for _, l in ipairs(low) do
    local cats = turret_categories(l.t)
    local name, have, vs = reload_ammo(e, l.t, 1)
    have = name and (have - (reserved[name] or 0)) or 0
    local give = math.min(l.fill - l.n, have)
    if give > 0 then
      reserve(name, give)
      steps[#steps + 1] = {action = "insert", item = name, count = give, x = l.t.position.x, y = l.t.position.y, tag = "ammo", group = #steps + 1}
    else
      -- A chest of ours with some.
      local found
      for _, a in ipairs(ammo_names()) do
        if cats[a.category] then
          for _, c in ipairs(chests) do
            local n = c.get_item_count(a.name)
            local v = n > 0 and (vs and threat.value_vs(vs.force, vs.ap, a.name, vs.enemies, vs.turret) or ammo_rank(a.name))
            if n > 0 and (not found or v > found.v) then found = {name = a.name, chest = c, n = n, v = v} end
          end
        end
      end
      if found then
        local take = math.min(l.fill - l.n, found.n)
        steps[#steps + 1] = {action = "take", item = found.name, count = take, x = found.chest.position.x, y = found.chest.position.y, tag = "ammo", group = #steps + 1}
        steps[#steps + 1] = {action = "insert", item = found.name, count = take, x = l.t.position.x, y = l.t.position.y, tag = "ammo", group = #steps}
      else
        local make = craftable_ammo(e, cats)
        if make then need_craft[make] = (need_craft[make] or 0) + (l.fill - l.n)
        else
          local named = makeable_ammo(e.force, cats)
          missing_kind = missing_kind or (named and why_not(e, named) or ("nothing makes ammo for " .. l.t.name))
        end
      end
    end
  end
  if #steps > 0 then
    -- (Past 20 steps the rest waits for the next round.)
    while #steps > 20 do table.remove(steps) end
    jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "upkeep", describe = "loading ammo into " .. #low .. " turret(s)"})
    d.short = nil
    return
  end
  local makes = {}
  for make in pairs(need_craft) do makes[#makes + 1] = make end
  table.sort(makes)
  for _, make in ipairs(makes) do
    if craft(rec, make, math.min(need_craft[make], 20), true) > 0 then d.short = nil; return end
  end
  -- Nothing to load and nothing to make.
  d.short = {turrets_low = #low, why = missing_kind or "ammo for them can't be crafted from what I carry", since = (d.short and d.short.since) or game.tick}
  if game.tick - (d.short_told or -SHORT_TOLD) >= SHORT_TOLD then
    d.short_told = game.tick
    util.emit(rec.id, "defense_ammo_short", {turrets_low = #low, reason = d.short.why,
      note = "Bring or make ammo (firearm-magazine) and I load the turrets again by myself."})
  end
end
function M.tick()
  local keep = storage.keep_busy or {}
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    -- (Keep-busy on Nauvis already keeps its turrets loaded: autopilot's defend.)
    if e and e.valid and not (keep[id] and autopilot.route(rec) == "vanilla") then upkeep(rec, e) end
    if e and e.valid then repairs(rec, e) end
    if e and e.valid and M.kit then M.kit.tick(rec, e) end
  end
end
M.UPKEEP_TICKS = UPKEEP_TICKS

---------------------------------------------------------------------------
-- Artillery

return {reload_ammo = reload_ammo}
