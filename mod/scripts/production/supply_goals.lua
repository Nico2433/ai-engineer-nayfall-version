-- Raising what a goal is short of: a goal of the engineer's own for that item (a plate line), belonging to the goals that need it. The only place one is added. (What is short: goals_supply.lua.)

local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local words = require("scripts.words.init")

local M = {}

local CHECK_TICKS = 600
local MAX = 4 -- supply goals an item, cancelled ones counted
local TELL_AFTER = 18000 -- a goal younger than this, or with nothing built, is short of nothing worth saying

local function built(g)
  if g.block and g.block.placed then return true end
  for _, t in ipairs(g.tasks or {}) do
    if t.kind == "BUILD" and (t.built or 0) > 0 then return true end
  end
  return false
end

-- The newest goal giving `item` here that says something about it: one still to be built or blocked, else the newest supply
-- goal; and how many supply goals there were.
local function standing(rec, item, surface)
  local pending, last, n = nil, nil, 0
  for _, g in ipairs(goals.list(rec.id)) do
    if g.item == item and g.surface == surface then
      if goals.is_supply(g) then n, last = n + 1, g end
      -- (One of somebody else's that is paused or blocked isn't counted on: this need gets its own.)
      local idle = not goals.is_supply(g) and (g.status == "PAUSED" or g.status == "PAUSED_BY_OWNER" or g.status == "BLOCKED")
      if g.status ~= "CANCELLED" and g.status ~= "COMPLETE" and not idle and not built(g) and not goals.takes_supply(g) then pending = g end
    end
  end
  return pending, last, n
end

local function spaced(name) return (name:gsub("-", " ")) end

-- A reason as a player reads it: no goal numbers, no codes, no advice meant for the model.
local function plain(why)
  why = tostring(why):gsub("^g%d+ is blocked: ", ""):gsub("^[A-Z_]+: ", ""):gsub(" %(a lower rate won't help%)", "")
  why = why:gsub("; by hand instead.*$", ""):gsub(", then ask again", ""):gsub("g%d+, which", "a goal that"):gsub("you cancelled g%d+", "you cancelled the goal")
  -- (The first sentence says what is missing; the rest tells the model which tools to call.)
  return (why:gsub("%. .*$", ""):gsub("%.$", ""))
end

local function a_minute(n) return math.floor(n + 0.5) end

-- The engineer's own smelting columns grow as they're kept busy (autopilot_ore_lines.lua): no second line beside them.
local function columns_grow(rec, ore)
  local s = rec.auto
  local plan = s and s.route == "vanilla" and (storage.keep_busy or {})[rec.id] and s.ore_plan
  local blocked = s and s.grow_blocked or {}
  return plan and plan.done and plan.layout and plan.fields and plan.fields[ore] and not (blocked[ore] or blocked["column:" .. ore])
end

-- What to say and do about one shortage: (the goal's text, "building" or "cannot", why; "hand" or "grows": nothing to say).
local function raise(rec, goal, short, tell)
  local item, surface = short.item, goal.surface
  local head = "short of " .. item .. ": " .. a_minute(short.have) .. " of " .. a_minute(short.need) .. " a minute"
  local pending, last, n = standing(rec, item, surface)
  -- (A waiting supply goal too small for it, with nothing of it built yet, is planned again at the whole shortfall.)
  if pending and goals.is_supply(pending) and pending.status == "ACTIVE" and not pending.block
      and pending.rate < math.floor(short.need - short.have) then
    goals.cancel(rec.id, pending, true)
    rec.supply_tried = nil
    pending = nil
  end
  if pending then
    if pending.status == "BLOCKED" then return head, "cannot", pending.id .. " is blocked: " .. tostring(pending.reason) end
    if pending.status == "PAUSED" then return head, "cannot", pending.id .. ", which makes it, is paused" end
    return head, "building", pending.id
  end
  if last and last.owner_cancelled then return head, "cannot", "you cancelled " .. last.id .. ", which was to make it" end
  if last and last.status == "ACTIVE" and not goals.slow(last) then return head, "building", last.id end
  if columns_grow(rec, short.ore.name) then return head, "grows" end
  local key = surface .. "|" .. item
  rec.supply_tried = rec.supply_tried or {}
  local tried = rec.supply_tried[key]
  -- (No line fits here: by hand, quietly, however often it's looked at again.)
  if tried and tried.by_hand and (n >= MAX or game.tick - tried.tick < util.RETRY_TICKS) then return head, "hand" end
  if n >= MAX then return head, "cannot", "the " .. n .. " goals made for it don't give enough" end
  -- (Asked once: the answer may come later, and is then found above by its item.)
  if tried and game.tick - tried.tick < util.RETRY_TICKS then return head, tried.why and "cannot" or "building", tried.why end
  -- (No more burners where the fuel for those there already can't be mined.)
  if rec.no_fuel_mine then
    return head, "cannot", "no drill can keep the burners in fuel: " .. rec.no_fuel_mine
  end
  local rate = math.ceil(short.need - short.have)
  if not goals.planned(rec, item, rate) then return head, "building" end
  rec.supply_tried[key] = {tick = game.tick}
  local ok, g, _, note = pcall(goals.add, rec, item, rate, goal.origin, nil, "supply" .. (n + 1))
  if not ok then util.unexpected("goal " .. item, g) end
  if not ok then
    local why = type(g) == "table" and g.expected and g.message
    if not why then log("[ai-engineer] supply goal for " .. item .. ": " .. serpent.line(g)) end
    rec.supply_tried[key].why = why or {code = "planning_failed"}
    return head, "cannot", rec.supply_tried[key].why
  end
  if not g then return head, "building" end
  -- (Furnaces the engineer fills by hand supply nothing: not kept.)
  if g.add_tag == "supply" .. (n + 1) and g.status == "ACTIVE" and not g.line then
    g.add_tag = nil
    goals.cancel(rec.id, g)
    rec.supply_tried[key].by_hand = true
    return head, "hand"
  end
  if note then tell(rec, note .. ".") end
  if g.status == "BLOCKED" then
    rec.supply_tried[key].why = tostring(g.reason)
    return head, "cannot", g.id .. " is blocked: " .. tostring(g.reason)
  end
  return head, "building", g.id
end

-- Looked at every CHECK_TICKS for a goal being worked on: what it is short of is asked for and kept on the goal for its status
-- (`goal.short`). Its owner is told, once an item when it starts and once if it can't be made, only when the goal has
-- machines standing and has had time to run short.
function M.step(rec, goal, tell)
  if goal.status ~= "ACTIVE" or not goals.takes_supply(goal) or game.tick < (goal.supply_at or 0) then return end
  goal.supply_at = game.tick + CHECK_TICKS
  local said = {}
  for _, short in ipairs(goals.supply_short(rec, goal)) do
    local head, state, what = raise(rec, goal, short, tell)
    said[#said + 1] = head .. (state == "cannot" and ("; I can't make more: " .. words.say(what))
      or state == "hand" and "; brought by hand"
      or state == "grows" and "; the smelting columns grow for it"
      or ("; building " .. (what and (what .. " (" .. short.item .. ")") or "more of it") .. " first"))
    goal.supply_told = goal.supply_told or {}
    if (state == "building" or state == "cannot") and goal.supply_told[short.item] ~= state and built(goal) and game.tick - (goal.created or 0) >= TELL_AFTER then
      goal.supply_told[short.item] = state
      tell(rec, "The " .. spaced(goal.item) .. " goal is short of " .. spaced(short.item) .. ": " .. a_minute(short.have) .. " of "
        .. a_minute(short.need) .. " a minute. " .. (state == "cannot" and ("I can't make more: " .. plain(words.say(what)) .. ".")
        or "I'm building a line for it first."))
    end
  end
  goal.short = #said > 0 and table.concat(said, "; ") or nil
end

-- A cancelled goal's supplies go with it while nothing of them is built and no other goal needs the item.
function M.release(rec)
  local needed = {}
  for _, g in ipairs(goals.list(rec.id)) do
    if goals.takes_supply(g) and (goals.running(g) or g.status == "PAUSED" and g.paused_from ~= "BLOCKED") then
      for _, t in ipairs(g.tasks) do
        if t.kind == "SUPPLY" then needed[g.surface .. "|" .. t.target] = true end
      end
    end
  end
  for _, g in ipairs(goals.list(rec.id)) do
    if goals.is_supply(g) and g.status ~= "CANCELLED" and not built(g) and not needed[g.surface .. "|" .. g.item] then
      goals.cancel(rec.id, g, true)
    end
  end
end

return M
