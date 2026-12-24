-- Placing a step's parts: what's unlocked (and the hint when it isn't), what's already there, and place_all (every missing part of one placement).

local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local parts = require("scripts.production.parts")
local get_items = ap_acquire.get_items
local P = {}

local function unlocked(force, items)
  for _, name in ipairs(items) do
    local recipe = handcraft.enabled_for(force, name)
    if not (recipe and recipe.enabled) then return false, name end
  end
  return true
end

-- What unlocks an item's recipe, in words ("smelt 50 iron-plate"), for the status.
local function unlock_hint(force, item)
  for _, name in ipairs(util.unlockers(item)) do
    local tech = force.technologies[name]
    if not tech.researched then
      local t = tech.prototype.research_trigger
      local what = t and t.item and (t.item.name or t.item)
      return tech.name .. (what and (", which unlocks by making " .. (t.count or 1) .. " " .. tostring(what)) or "")
    end
  end
  return "research"
end

-- Place steps for `places` ({item, {position, direction, recipe}}), leaving out what's already there (a
-- build cut short carries on), once the items (and `extra`) are gathered and crafted. Returns the steps,
-- or nil and the action or why it waits while gathering.
local function place_all(rec, w, places, extra, label)
  local e = rec.entity
  local counts, order, steps = {}, {}, {}
  -- (What a player took out of the goal being decided is not put back: production/parts.lua.)
  for _, pl in ipairs(parts.filter(rec, rec.deciding_goal, places)) do
    local item, at = pl[1], pl[2]
    if not util.standing(e.surface, e.force, prototypes.item[item].place_result.name, at.position) then
      if not counts[item] then counts[item] = 0; order[#order + 1] = item end
      counts[item] = counts[item] + 1
      steps[#steps + 1] = {action = "place", item = item, x = at.position.x, y = at.position.y, direction = at.direction, recipe = at.recipe,
        belt_type = at.belt_type, farm_chest = at.farm_chest, seed = at.seed, guard = at.guard, exact = true}
    end
  end
  local list = {}
  for _, item in ipairs(order) do list[#list + 1] = {item, counts[item]} end
  for _, x in ipairs(extra or {}) do list[#list + 1] = x end
  local action, waiting, busy = get_items(rec, w, list, label)
  if busy then return action, waiting end
  return nil, nil, steps
end

P.unlocked = unlocked
P.unlock_hint = unlock_hint
P.place_all = place_all
return P
