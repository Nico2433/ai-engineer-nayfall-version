-- Placing a step's parts: what's unlocked, what's already there, and the stage (the next trip of a plan).

local words = require("scripts.words.init")
local ap_core = require("scripts.auto.autopilot_core")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local handcraft = require("scripts.core.handcraft")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local parts = require("scripts.knowledge.parts")
local claims = require("scripts.production.claims")
local jobs = require("scripts.job.jobs")
local failed = require("scripts.auto.autopilot_failed")
local ap_footprint = require("scripts.auto.autopilot_footprint")
local decide = require("scripts.auto.autopilot_stage_decide")
local steps_job = require("scripts.core.steps")
local get_items = ap_acquire.get_items
local P = {}

local function unlocked(force, items)
  for _, name in ipairs(items) do
    local recipe = handcraft.enabled_for(force, name)
    if not (recipe and recipe.enabled) then return false, name end
  end
  return true
end

-- A step that comes round without end in one tick (asked again from its own answer) would hang the game. Each step asks the stage once or twice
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

-- Place steps for `places` ({item, {position, direction, recipe}}), leaving out what's already there (a build cut short carries on);
-- or nil and why it waits. `works`: the holder of keep-busy's own works, when it is a step of its own; with nothing to place because a
-- player took out what is missing, `steps.out` says so.
local function missing(rec, places, label, works)
  if circling(rec, label) then return nil, {code = "got_nowhere", label = label} end
  local e = rec.entity
  local twice = doubled(places)
  if twice then
    local why = {code = "plan_puts", label = label, twice = twice}
    ap_core.tell_once(rec, "doubled:" .. label, words.say(why))
    -- (A goal's plan: M.decide, production/cells_upkeep.lua, has it planned anew or blocks it.)
    if rec.deciding_goal and not works then rec.deciding_goal.doubled = why end
    return nil, why
  end
  local steps, turned_parts = {}, {}
  -- (What a player took out of the goal being decided, or of the works, is not put back: knowledge/parts.lua.)
  local holder = works or rec.deciding_goal
  local open = parts.filter(rec, holder, places)
  if works and #open < #places then steps.out = label .. ": part of it was taken out by hand and stays out; put it back, or turn autopilot off and on" end
  -- (What was destroyed and the base's robots are putting back isn't built by hand too.)
  local robots = holder and holder.lost and jobs.robots_leave(rec, holder, parts.lost(holder)) or {}
  local theirs = 0
  for _, pl in ipairs(open) do
    local item, at = pl[1], pl[2]
    -- (Or what a player made of it: knowledge/parts.lua. A second building on the tile would be the other way out.)
    if robots[parts.tile_key(at.position)] then
      theirs = theirs + 1
    elseif not parts.served(e.surface, e.force, prototypes.item[item].place_result.name, at.position, at.direction) then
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
  -- (The last look before anything is laid: the search saw ghosts as they were when it chose, or seconds before. A goal's
  -- plan with nothing standing is planned anew, round them: production/cells_upkeep.lua's doubled_plan.)
  for _, step in ipairs(steps) do
    local at = {x = step.x, y = step.y}
    if claims.ghost_in_way(e.surface, prototypes.item[step.item].place_result.name, at, step.direction) then
      local why, goal = {code = "plan_on_ghosts", at = at}, not works and rec.deciding_goal
      if goal and (goal.block or goal.outpost) and not goal.replanned and not parts.stands(goal) then goal.doubled = why end
      return nil, why
    end
  end
  if theirs > 0 and #steps == 0 then return nil, {code = "robots_putting", label = label, n = theirs} end
  failed.last(holder, steps)
  return steps
end

-- A plan whose ground was taken is made anew by its owner, this many times in a row, then given up for now (`s.replans[key]`: the count is the
-- stage's alone).
local REPLANS = 3

-- What stays on the spots of the trip in front, by row `t.row`: nil and the parts (steps) to leave out of this trip; or what to say, and whether
-- that was so REPLANS times in a row (a plan's). A goal's row looks on until a trip's worth is clear and moves nothing: the others go up first.
local function taken(rec, steps, t)
  local s, row = ap_core.state(rec), t.row
  s.replans = s.replans or {}
  -- (What `t.before` picks up is gone by the time the part goes there.)
  local function leaving(step)
    local proto = prototypes.item[step.item].place_result
    for _, x in ipairs(t.before or {}) do
      if x.action == "pick_up" and geometry.within(x, geometry.footprint(proto, {x = step.x, y = step.y}, step.direction or 0, 0)) then return true end
    end
    return false
  end
  local facts, clear = {}, 0
  for i, step in ipairs(steps) do
    local stays = step.action == "place" and not leaving(step)
      and ap_footprint.ground(rec, {step.item, {x = step.x, y = step.y}, step.direction}, row == "goal" and "goal" or nil).by
    facts[i] = {step = step, stays = stays or nil}
    if stays and decide.ROWS[row].ends then break end
    if not stays then clear = clear + 1 end
    if clear >= decide.MAX then break end
  end
  local verdict = decide.trip(facts, row)
  if verdict.state ~= "taken" then
    local out = {}
    if decide.ROWS[row].waits then for _, p in ipairs(verdict.taken) do out[p.step] = true end end
    return nil, out
  end
  local first = verdict.taken[1]
  if row == "goal" then -- (the facts: goals.ground_words says them)
    local facts = {label = t.label, more = math.max(0, #verdict.taken - 3)}
    for i = 1, math.min(#verdict.taken, 3) do
      local x = verdict.taken[i]
      facts[i] = {thing = x.stays.name, x = x.step.x, y = x.step.y, item = x.step.item, direction = x.step.direction}
    end
    return facts
  end
  local times = (s.replans[t.key] or 0) + 1
  s.replans[t.key] = times <= REPLANS and times or nil
  return "a " .. first.stays.name .. " stands where its " .. first.step.item .. " goes", times > REPLANS
end

-- The next trip of a plan: what is in its parts' way moved, all it takes got in one go, at most a steps job's 20. `t`: {label, places, extra,
-- works, opts = the getting's, row = "plan" (its owner makes it anew when a spot is taken: `key` counts that), "goal" (stays where it is, moves
-- nothing) or "try", before = steps that go ahead of the parts, after = steps that go
-- with the last trip, as_stands = the ground is taken as it stands (not asked, nothing moved), behind = {item, step}: that step goes right
-- behind the first part of that item}. Keeps nothing but that count. Gives a state and:
--   "wait": the action or nil, why it waits, and (while things are got) what it gets and get_items' code, if any
--   "done": the steps, none (`.out`: a player took out what is missing)
--   "taken": what stands where (for row "goal": the facts, {label, more, {thing, x, y, item, direction}...}), and whether that was so REPLANS times in a row
--   "trip": the steps, and whether more are left
function P.stage(rec, w, t)
  local steps, why = missing(rec, t.places, t.label, t.works)
  if not steps then return "wait", nil, why end
  local after, out = t.after or {}, steps.out
  local list, at = {}, {}
  local function need(step)
    if step.action ~= "place" then return end
    if not at[step.item] then
      at[step.item] = {step.item, 0}
      list[#list + 1] = at[step.item]
    end
    at[step.item][2] = at[step.item][2] + 1
  end
  -- (The ground is looked at for the trip in front, at each look while things are got: what lies past it when it gets there. Said taken before
  -- anything is got.)
  if t.row ~= "try" then
    local by, left = taken(rec, steps, t)
    if by then return "taken", by, left end
    for i = #steps, 1, -1 do if left[steps[i]] then table.remove(steps, i) end end
  end
  local own = {}
  for _, step in ipairs(steps) do own[step] = true need(step) end
  local rest = not t.as_stands and steps_job.cap(steps)
  -- (Room before the getting: got in two goes, the second waits for the crafts of the first, with nothing to wait for.)
  if not t.as_stands and t.row ~= "goal" then steps = ap_footprint.clear_way(rec, steps, t.places) end
  for _, step in ipairs(steps) do if not own[step] then need(step) end end
  for _, x in ipairs(t.extra or {}) do list[#list + 1] = x end
  local action, waiting, busy, code = get_items(rec, w, list, t.label, t.opts)
  if busy then return "wait", action, waiting, list, code end
  -- (In a row: the count ends when a trip goes, not at a look taken while things are still being got.)
  if t.row == "plan" then ap_core.state(rec).replans[t.key] = nil end
  if #steps == 0 and not (t.before and t.before[1]) and (out or not after[1]) then
    steps.out = out
    return "done", steps
  end
  local behind = t.behind
  for i, step in ipairs(behind and steps or {}) do
    if step.action == "place" and step.item == behind.item then
      table.insert(steps, i + 1, behind.step)
      break
    end
  end
  for i, step in ipairs(t.before or {}) do table.insert(steps, i, step) end
  local n, all = decide.cut(#steps, rest and 0 or #after)
  while #steps > n do table.remove(steps) end
  all = all and not rest
  if all then for _, step in ipairs(after) do steps[#steps + 1] = step end end
  return "trip", steps, not all
end

P.unlocked = unlocked
P.doubled = doubled
return P
