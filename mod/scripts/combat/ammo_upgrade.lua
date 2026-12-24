-- A better ammo than the one in use: what beats it, fetching and crafting it (what that takes is job/craft_gather.lua's to say), and
-- putting it into the engineer's turrets in place of the weaker one. Also what a `craft` of a weaker ammo is told.
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local jobs = require("scripts.job.jobs")
local crafts = require("scripts.job.crafts")
local gather = require("scripts.job.craft_gather")
local arms = require("scripts.combat.arms")
local threat = require("scripts.combat.threat")
local enemies_near = require("scripts.core.enemies")
local gunproto = require("scripts.core.gun_proto")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_reaction = require("scripts.combat.defense_reaction")
local shared = require("scripts.combat.defense_shared")
local M = {}

local LOOK, MADE = 600, 3600 -- ticks between looks, and after something was made
local MOST = 50 -- magazines made for the turrets at once
local WALK = 60 -- tiles: a better ammo is no reason to walk farther to a turret (a low one is the upkeep's, at any distance)
local GUN_KEEPS = 40 -- rounds left in the engineer's own slot when the kit says no number
local TRIPS = 20 -- turrets one job puts ammo into
-- Turrets weighed one by one in a pass (an ammo with a blast: the room round each decides), and the ticks to the next.
local SLICE, SOON = 2, 10

-- Whether `name` is worth having in place of `than` in `ctx`: more damage on its own (a one-way order, so two kinds never trade places
-- back and forth) and arms.KEEP (15%) more against the enemies there.
local function beats(ctx, name, than)
  return arms.rank(name) > arms.rank(than) and arms.value(name, ctx) > arms.value(than, ctx) * arms.KEEP
end
-- arms.pick among what `have(name)` counts that beats `than`: name and how many (the blast rules are pick's own).
local function best(ctx, than, have)
  local ask = {}
  for k, v in pairs(ctx) do ask[k] = v end
  ask.loaded, ask.loaded_n, ask.keep_held, ask.holder, ask.least = nil, nil, nil, nil, 1
  ask.count, ask.filter = have, function(name) return beats(ask, name, than) end
  local name, _, n = arms.pick(ask)
  return name, n
end
-- What `times` crafts of `recipe` take, asked of the one place that says it (nothing is reserved: the steps run as one job): the steps
-- that fetch and craft it, or nil and what is short; nil alone when the pack holds enough.
local function takes(rec, recipe, times)
  return gather.plan(rec, recipe, times, true)
end
-- The best ammo of `ctx.cats` that beats `than` and can be had: held (`held(name)`: enough of it for what it is wanted for; any at all
-- by default), or `count` of it crafted by hand from the pack and what may be
-- fetched for it. Returns its name, and for one to craft the recipe and how many crafts.
function M.better_ammo(rec, ctx, than, count, held)
  local e, short_of = rec.entity, {}
  held = held or function(n) return e.get_item_count(n) > 0 end
  while true do
    local name = best(ctx, than, function(n)
      if short_of[n] then return 0 end
      if held(n) then return 1 end
      local r = handcraft.enabled_for(e.force, n)
      return r and handcraft.can(e, r) and 1 or 0
    end)
    if not name then return nil end
    if held(name) then return name end
    local recipe = handcraft.enabled_for(e.force, name)
    local times = math.ceil(count / math.max(handcraft.makes(recipe, name), 1))
    local _, short, scanning = takes(rec, recipe, times)
    -- (Not known yet: asked again later, rather than settling for less.)
    if scanning and next(scanning) then return nil end
    if not short then return name, recipe, times end
    short_of[name] = true
  end
end
-- What can be given to a turret: what is held, less what the engineer's own gun keeps in its slot.
local function spare(e, name, keep)
  local slots, n = e.get_inventory(defines.inventory.character_ammo), e.get_item_count(name)
  for i = 1, #slots do
    if slots[i].valid_for_read and slots[i].name == name then n = n - math.min(slots[i].count, keep) end
  end
  return n
end
-- The turrets within WALK that hold ammo, by kind of turret and what it holds: {turret, loaded, list}, in the order met.
local function kinds_near(e, all)
  local out, by = {}, {}
  for _, t in ipairs(all) do
    local inv = util.distance(e.position, t.position) <= WALK and arms.ammo_inventory(t)
    local slot = inv and inv[1]
    if slot and slot.valid_for_read then
      local key = t.name .. " " .. slot.name
      if not by[key] then
        by[key] = {turret = t, loaded = slot.name, list = {}}
        out[#out + 1] = by[key]
      end
      by[key].list[#by[key].list + 1] = t
    end
  end
  return out
end
-- Whether anything held or craftable outranks what `kind` holds: by rank alone, so no enemies are read and no turret is looked round.
local function outranked(e, kind, keep)
  local cats, rank = arms.turret_categories(kind.turret), arms.rank(kind.loaded)
  for _, a in ipairs(arms.ammo_list()) do
    if cats[a.category] and arms.rank(a.name) > rank then
      if spare(e, a.name, keep) >= defense_ammo.AMMO_LOW then return true end
      local r = handcraft.enabled_for(e.force, a.name)
      if r and handcraft.can(e, r) then return true end
    end
  end
  return false
end
-- The enemy at a turret that the rounds it holds can't hurt (under half a point a shot), and the turret's kind; nil: none.
local function hopeless(e, kinds)
  for _, kind in ipairs(kinds) do
    local info, ap = threat.ammo(kind.loaded), gunproto.attack(kind.turret.prototype)
    local stats = threat.shot_stats(e.force, ap, kind.loaded)
    for _, t in ipairs(kind.list) do
      for _, foe in ipairs(enemies_near.near(e.surface, e.force, t.position, 35, enemies_near.ROAMING_TYPES)) do
        local resist = threat.resistances(foe.prototype)
        if threat.per_shot(info, resist, stats.mult) + threat.over_time(info, resist, stats.mult) / math.max(stats.rate, 1) < 0.5 then
          return foe.name, kind
        end
      end
    end
  end
end
-- `M.waits(rec)`: why better ammo waits (something else needs the engineer), and `M.tell(rec, text)`: a line to its owner. Both are
-- set from auto/autopilot_upkeep.lua, which knows what else there is to do.
-- Called by the turret upkeep when no turret is low: a better ammo held is put into the turrets that hold a weaker one (the old one
-- comes back into the pack), else one is fetched and crafted for those holding the weakest (the next look puts it in). Never with
-- enemies near the engineer or a turret it would go to.
-- One choice does for all turrets of a kind that hold the same, against who is round the engineer; only an ammo with a blast is
-- weighed turret by turret, SLICE a pass (the place kept in `rec.defense.better_at`).
function M.upgrade(rec, e, all)
  local d = rec.defense
  local fetched = rec.auto and rec.auto.fetched
  if rec.job or rec.starter or rec.held_order or game.tick < (d.next_better or 0) or crafts.busy(rec)
      or (jobs.saving_plates and jobs.saving_plates(rec)) or (fetched and game.tick < fetched.till) then return end
  d.next_better = game.tick + LOOK
  local keep = shared.kit and shared.kit.targets(rec).ammo or GUN_KEEPS
  local kinds = {}
  for _, kind in ipairs(kinds_near(e, all)) do
    if outranked(e, kind, keep) then kinds[#kinds + 1] = kind end
  end
  if #kinds == 0 then d.better_at = nil return end
  -- (An attack the loaded rounds can't win comes first, whatever else there is to do and whoever is near.)
  local foe, at = hopeless(e, kinds)
  if not foe and (defense_reaction.any_hostile(e, 45) or (M.waits and M.waits(rec))) then d.better_at = nil return end
  local enemies = threat.enemies(e.surface, e.force, e.position, threat.AT_TURRET)
  local steps, given, weakest, holding = {}, {}, nil, {}
  local from, seen, weighed = d.better_at or 0, 0, 0
  d.better_at = nil
  local function left(n) return math.max(spare(e, n, keep) - (given[n] or 0), 0) end
  local function weaker(ctx, count)
    holding[ctx.loaded] = (holding[ctx.loaded] or 0) + count
    if not weakest or arms.rank(ctx.loaded) < arms.rank(weakest.loaded) then weakest = ctx end
  end
  local function put(t, name)
    local n = math.min(defense_ammo.AMMO_FILL, left(name))
    if n < defense_ammo.AMMO_LOW then return false end
    if #steps < TRIPS and not defense_reaction.any_hostile(t, 35) then
      given[name] = (given[name] or 0) + n
      steps[#steps + 1] = {action = "insert", item = name, count = n, x = t.position.x, y = t.position.y, swap = true, tag = "ammo"}
    end
    return true
  end
  for _, kind in ipairs(kinds) do
    local ctx = arms.turret_ctx(e.force, kind.turret.prototype, {enemies = enemies})
    ctx.holder, ctx.loaded = e, kind.loaded
    local name = best(ctx, kind.loaded, left)
    if name and threat.blast(name) > 0 then
      for _, t in ipairs(kind.list) do
        seen = seen + 1
        if seen > from and weighed >= SLICE then
          d.better_at = d.better_at or seen - 1
        elseif seen > from then
          weighed = weighed + 1
          local own = arms.turret_ctx(e.force, t.prototype, {surface = t.surface, at = t.position, self = t, enemies = enemies})
          own.holder, own.loaded = e, kind.loaded
          local fits = best(own, own.loaded, left)
          if not (fits and put(t, fits)) then weaker(own, 1) end
        end
      end
    else
      for i, t in ipairs(kind.list) do
        if not (name and put(t, name)) then weaker(ctx, #kind.list - i + 1) break end
      end
    end
  end
  if d.better_at then d.next_better = game.tick + SOON end
  if #steps > 0 then
    jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "upkeep", describe = "putting better ammo into " .. #steps .. " turret(s)"})
    return
  end
  -- (Its plates are still in the furnace: collected when they are out.)
  if not weakest or d.better_at or (game.tick < (d.smelting_till or 0) and not foe) then return end
  -- (A few rounds, too few to hand a turret, are not "held": more are made.)
  local name, recipe, times = M.better_ammo(rec, weakest, weakest.loaded, math.min(holding[weakest.loaded] * defense_ammo.AMMO_FILL, MOST) + keep,
    function(n) return spare(e, n, keep) >= defense_ammo.AMMO_LOW end)
  if not recipe then return end
  -- The engineer never stands at this: smelting is set going and collected on a later look, what is fetched is crafted on the next, and
  -- the craft is one of those that keep-busy's work goes on beside.
  local fetch, walk, smelting = takes(rec, recipe, times), {}, 0
  for _, step in ipairs(fetch or {}) do
    if step.smelted then smelting = math.max(smelting, step.smelted)
    elseif not (step.action == "craft" and step.recipe == recipe.name) then walk[#walk + 1] = step end
  end
  d.next_better = game.tick + MADE
  if foe and M.tell then M.tell(rec, "The " .. at.loaded .. " in the turrets can't hurt a " .. foe .. ": " .. name .. " comes first.") end
  if #walk > 0 then
    d.next_better = game.tick + LOOK
    if smelting > 0 then d.smelting_till = game.tick + smelting end
    jobs.start(rec, "steps", {steps = walk, tolerant = true, defense = "upkeep",
      describe = (smelting > 0 and "setting the plates smelting for " or "fetching what it takes to make ") .. name .. " for the turrets"})
  else
    defense_ammo.craft(rec, recipe.name, times, true, "autopilot")
  end
end

return M
