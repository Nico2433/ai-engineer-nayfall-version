-- Placing a step's parts: what's unlocked, what's already there, and place_all (every missing part of one placement).

local ap_core = require("scripts.auto.autopilot_core")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local handcraft = require("scripts.core.handcraft")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local parts = require("scripts.knowledge.parts")
local jobs = require("scripts.job.jobs")
local failed = require("scripts.auto.autopilot_failed")
local get_items = ap_acquire.get_items
local P = {}

local function unlocked(force, items)
  for _, name in ipairs(items) do
    local recipe = handcraft.enabled_for(force, name)
    if not (recipe and recipe.enabled) then return false, name end
  end
  return true
end

-- A step that comes round without end in one tick (asked again from its own answer) would hang the game. Each step asks place_all once or twice
-- a decision: past ROUNDS it is stopped, said in the log once, and left RETRY_TICKS while the others go on.
local ROUNDS = 60
local function circling(rec, label)
  local s = ap_core.state(rec)
  local till = (s.resting or {})[label]
  if till and game.tick < till then return true end
  if not s.rounds or s.rounds.tick ~= game.tick then s.rounds = {tick = game.tick, n = {}} end
  local n = (s.rounds.n[label] or 0) + 1
  s.rounds.n[label] = n
  if n <= ROUNDS then
    if till then s.resting[label] = nil end
    return false
  end
  s.resting = s.resting or {}
  s.resting[label] = game.tick + util.RETRY_TICKS
  util.unexpected("keep-busy's step " .. label, "it came round more than " .. ROUNDS .. " times in one tick")
  return true
end

-- Where `places` puts two different parts on one spot, or nil: such a plan can't be built, each look finding one of the
-- two missing and putting it in the other's place for ever.
local function doubled(places)
  local at = {}
  for _, pl in ipairs(places) do
    local k = pl[2].position.x .. "," .. pl[2].position.y
    if at[k] and at[k] ~= pl[1] then return "two parts on one spot (" .. at[k] .. " and " .. pl[1] .. " at " .. k .. ")" end
    at[k] = pl[1]
  end
end

-- A plan's buildings a player turned (`turned`: "the <name> at <spot>" in the plan's order), said once: nothing turns them back or
-- places over them. `holder`: the goal or the works; what a player takes out stays out until it is asked back.
local function say_turned(rec, holder, label, turned)
  local key = "turned:" .. (holder and holder.id or "") .. ":" .. label
  local n = #turned
  -- (None any more: said again if it happens again.)
  if n == 0 then
    local said = ap_core.state(rec).said
    if said then said[key] = nil end
    return
  end
  local names = table.concat(turned, ", ", 1, math.min(n, 3))
  if n > 3 then names = names .. " and " .. (n - 3) .. " more" end
  local them = n == 1 and "it" or "them"
  ap_core.tell_once(rec, key, "T" .. names:sub(2) .. " of the " .. label .. (n == 1 and " was" or " were") .. " turned round: turn " .. them ..
    " back, or take " .. them .. " out and have me put " .. them .. " back (" ..
    (holder and holder.id and ("resume goal " .. holder.id) or "turn autopilot off and on") .. ")")
end

-- The quality of what `holder` lost where its plan has `name`, or nil: nothing of that name was lost there.
local function was(holder, name, position)
  local part = holder and holder.parts and holder.parts[parts.tile_key(position)]
  if part and not part.unit and not part.removed and part.name == name then return part.quality or "normal" end
end

-- Place steps for `places` ({item, {position, direction, recipe}}), leaving out what's already there (a
-- build cut short carries on), once the items (and `extra`) are gathered and crafted. Returns the steps,
-- or nil, the action or why it waits while gathering, nil and what it gathers ({{item, n}..}). `works`: the holder of keep-busy's own works, when it is a step of its own; with
-- nothing to place because a player took out what is missing, `steps.out` says so. `opts`: the getting's (autopilot_acquire).
local function place_all(rec, w, places, extra, label, works, opts)
  if circling(rec, label) then return nil, label .. ": it got nowhere, left for a few minutes" end
  local e = rec.entity
  local twice = doubled(places)
  if twice then
    local why = "I can't build the " .. label .. ": its plan puts " .. twice
    ap_core.tell_once(rec, "doubled:" .. label, why)
    -- (A goal's plan: M.decide, production/cells_upkeep.lua, has it planned anew or blocks it.)
    if rec.deciding_goal and not works then rec.deciding_goal.doubled = why end
    return nil, why
  end
  local counts, order, steps, turned_parts = {}, {}, {}, {}
  -- (What a player took out of the goal being decided, or of the works, is not put back: knowledge/parts.lua.)
  local holder = works or rec.deciding_goal
  local open = parts.filter(rec, holder, places)
  if works and #open < #places then steps.out = label .. ": part of it was taken out by hand and stays out; put it back, or turn autopilot off and on" end
  -- (What was destroyed and the base's robots are putting back isn't built by hand too.)
  local robots = holder and holder.lost and jobs.robots_rebuild(rec, holder, parts.lost(holder)) or {}
  local theirs = 0
  for _, pl in ipairs(open) do
    local item, at = pl[1], pl[2]
    -- (Or what a player made of it: knowledge/parts.lua. A second building on the tile would be the other way out.)
    if robots[parts.tile_key(at.position)] then
      theirs = theirs + 1
    elseif not parts.served(e.surface, e.force, prototypes.item[item].place_result.name, at.position, at.direction) then
      if not counts[item] then counts[item] = 0; order[#order + 1] = item end
      counts[item] = counts[item] + 1
      steps[#steps + 1] = {action = "place", item = item, x = at.position.x, y = at.position.y, direction = at.direction, recipe = at.recipe,
        belt_type = at.belt_type, farm_chest = at.farm_chest, seed = at.seed, guard = at.guard, exact = true,
        back = at.back or was(holder, prototypes.item[item].place_result.name, at.position)}
    else
      local name = prototypes.item[item].place_result.name
      if parts.turned(e.surface, e.force, name, at.position, at.direction) then
        turned_parts[#turned_parts + 1] = "the " .. name .. " at " .. geometry.short_text(at.position)
      end
    end
  end
  say_turned(rec, holder, label, turned_parts)
  if theirs > 0 and #steps == 0 then return nil, label .. ": the base's robots are putting " .. theirs .. " back" end
  failed.last(holder, steps)
  local list = {}
  for _, item in ipairs(order) do list[#list + 1] = {item, counts[item]} end
  for _, x in ipairs(extra or {}) do list[#list + 1] = x end
  local action, waiting, busy = get_items(rec, w, list, label, opts)
  if busy then return action, waiting, nil, list end
  return nil, nil, steps
end

-- What the place steps of `steps` take, gathered: the action or why it waits and true while it isn't all held, else nil. Asked again after
-- clear_way, whose bypass poles and moved turrets would else be crafted on the spot, or fail for want of plates.
function P.gather(rec, w, steps, label, opts)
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
  return get_items(rec, w, list, label, opts)
end

P.unlocked = unlocked
P.place_all = place_all
P.doubled = doubled
return P
