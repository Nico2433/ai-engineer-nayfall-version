-- A better ammo than the one in use: what beats it, fetching and crafting it (what that takes is job/craft_gather.lua's to say), and
-- putting it into the engineer's turrets in place of the weaker one. Also what a `craft` of a weaker ammo is told.
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local jobs = require("scripts.job.jobs")
local crafts = require("scripts.job.crafts")
local gather = require("scripts.job.craft_gather")
local arms = require("scripts.combat.arms")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_reaction = require("scripts.combat.defense_reaction")
local shared = require("scripts.combat.defense_shared")
local M = {}

local LOOK, MADE = 600, 3600 -- ticks between looks, and after something was made
local MOST = 50 -- magazines made for the turrets at once
local WALK = 60 -- tiles: a better ammo is no reason to walk farther to a turret (a low one is the upkeep's, at any distance)
local GUN_KEEPS = 40 -- rounds left in the engineer's own slot when the kit says no number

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
-- Called by the turret upkeep when no turret is low: a better ammo held is put into the turrets that hold a weaker one (the old one
-- comes back into the pack), else one is fetched and crafted for those holding the weakest (the next look puts it in). Never with
-- enemies near the engineer or a turret.
function M.upgrade(rec, e, all)
  local d = rec.defense
  local fetched = rec.auto and rec.auto.fetched
  if rec.job or rec.starter or rec.held_order or game.tick < (d.next_better or 0) or crafts.busy(rec)
      or (jobs.saving_plates and jobs.saving_plates(rec)) or (fetched and game.tick < fetched.till) then return end
  d.next_better = game.tick + LOOK
  local turrets = {}
  for _, t in ipairs(all) do if util.distance(e.position, t.position) <= WALK then turrets[#turrets + 1] = t end end
  if defense_reaction.any_hostile(e, 45) then return end
  for _, t in ipairs(turrets) do if defense_reaction.any_hostile(t, 35) then return end end
  local keep = shared.kit and shared.kit.targets(rec).ammo or GUN_KEEPS
  local steps, given, weakest, holding = {}, {}, nil, {}
  for _, t in ipairs(turrets) do
    local ctx = shared.turret_ctx(e, t, defense_ammo.AMMO_LOW, defense_ammo.AMMO_FILL)
    if ctx and ctx.loaded then
      local name = best(ctx, ctx.loaded, function(n) return math.max(spare(e, n, keep) - (given[n] or 0), 0) end)
      local n = name and math.min(defense_ammo.AMMO_FILL, spare(e, name, keep) - (given[name] or 0)) or 0
      if n >= defense_ammo.AMMO_LOW then
        if #steps < 20 then
          given[name] = (given[name] or 0) + n
          steps[#steps + 1] = {action = "insert", item = name, count = n, x = t.position.x, y = t.position.y, swap = true, tag = "ammo"}
        end
      else
        holding[ctx.loaded] = (holding[ctx.loaded] or 0) + 1
        if not weakest or arms.rank(ctx.loaded) < arms.rank(weakest.loaded) then weakest = ctx end
      end
    end
  end
  if #steps > 0 then
    jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "upkeep", describe = "putting better ammo into " .. #steps .. " turret(s)"})
    return
  end
  if not weakest then return end
  -- (A few rounds, too few to hand a turret, are not "held": more are made.)
  local name, recipe, times = M.better_ammo(rec, weakest, weakest.loaded, math.min(holding[weakest.loaded] * defense_ammo.AMMO_FILL, MOST) + keep,
    function(n) return spare(e, n, keep) >= defense_ammo.AMMO_LOW end)
  if not recipe then return end
  local fetch = takes(rec, recipe, times)
  d.next_better = game.tick + MADE
  if fetch then
    jobs.start(rec, "steps", {steps = fetch, tolerant = true, defense = "upkeep", describe = "making " .. name .. " for the turrets"})
  else
    defense_ammo.craft(rec, recipe.name, times, true)
  end
end

return M
