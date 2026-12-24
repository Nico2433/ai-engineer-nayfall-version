-- Placing a step's parts: what's unlocked (and the hint when it isn't), what's already there, and place_all (every missing part of one placement).

local techs = require("scripts.knowledge.tech")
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

-- What unlocks an item's recipe, in words, for the status.
local function unlock_hint(force, item)
  local tech = techs.opening(force, item)
  return tech and techs.text(tech) or "research"
end

-- Place steps for `places` ({item, {position, direction, recipe}}), leaving out what's already there (a
-- build cut short carries on), once the items (and `extra`) are gathered and crafted. Returns the steps,
-- or nil, the action or why it waits while gathering, nil and what it gathers ({{item, n}..}). `works`: the holder of keep-busy's own works, when it is a step of its own; with
-- nothing to place because a player took out what is missing, `steps.out` says so.
local function place_all(rec, w, places, extra, label, works)
  local e = rec.entity
  local counts, order, steps = {}, {}, {}
  -- (What a player took out of the goal being decided, or of the works, is not put back: production/parts.lua.)
  local open = parts.filter(rec, works or rec.deciding_goal, places)
  if works and #open < #places then steps.out = label .. ": part of it was taken out by hand and stays out; put it back, or turn autopilot off and on" end
  for _, pl in ipairs(open) do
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
  if busy then return action, waiting, nil, list end
  return nil, nil, steps
end

-- What the place steps of `steps` take, gathered: the action or why it waits and true while it isn't all held, else nil. Asked again after
-- clear_way, whose bypass poles and moved turrets would else be crafted on the spot, or fail for want of plates.
function P.gather(rec, w, steps, label)
  local counts, list = {}, {}
  for _, step in ipairs(steps) do
    if step.action == "place" then
      if not counts[step.item] then
        counts[step.item] = {step.item, 0}
        list[#list + 1] = counts[step.item]
      end
      counts[step.item][2] = counts[step.item][2] + 1
    end
  end
  return get_items(rec, w, list, label)
end

P.unlocked = unlocked
P.unlock_hint = unlock_hint
P.place_all = place_all
return P
