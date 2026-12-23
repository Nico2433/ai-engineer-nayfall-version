-- What is there from outside on an engineer's surface, the one owner of it: what of an item stands where it may be taken (carried,
-- its own and given chests, the force's production and landing pads), and what keeps coming to a pad from a platform, measured from
-- the pods that landed, never promised. Nothing here starts a shipment.
local geometry = require("scripts.core.geometry")
local sorted = require("scripts.core.sorted")
local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local base_supply = require("scripts.production.base_supply")
local supply_given = require("scripts.production.supply_given")
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local ap_core = require("scripts.auto.autopilot_core")
local M = {}

M.WINDOW = 108000 -- ticks of arrivals a rate is measured over (30 minutes)
local BATCH = 600 -- pods landing this close together are one delivery

local function data()
  storage.outside = storage.outside or {arrivals = {}, asked = {}}
  return storage.outside
end

local function key_of(surface, force) return surface.index .. "|" .. force.index end

-- control.lua's on_cargo_pod_finished_descending (the only moment the pod still holds its cargo): what a platform sent a pad.
function M.landed(event)
  local pod = event.cargo_pod
  if not (pod and pod.valid) then return end
  local from, to = pod.cargo_pod_origin, pod.cargo_pod_destination
  local pad = to and to.station
  if not (from and from.valid and from.type == "space-platform-hub" and pad and pad.valid and pad.type == "cargo-landing-pad") then return end
  local inv = pod.get_inventory(defines.inventory.cargo_unit)
  if not inv then return end
  local key = key_of(pad.surface, pad.force)
  local by = data().arrivals[key] or {}
  data().arrivals[key] = by
  local now, platform = game.tick, from.surface.platform.index
  for _, c in ipairs(inv.get_contents()) do
    if c.quality == "normal" then
      local list = by[c.name] or {}
      by[c.name] = list
      local last = list[#list]
      if last and now - last.tick < BATCH then last.n = last.n + c.count
      else list[#list + 1] = {tick = now, n = c.count} end
      list.platform = platform
      while list[1] and now - list[1].tick > M.WINDOW do table.remove(list, 1) end
    end
  end
end

local function requested(surface, force, item)
  for _, pad in ipairs(base_supply.pads(surface, force)) do
    local point = pad.get_logistic_point(defines.logistic_member_index.cargo_landing_pad_requester)
    for _, f in ipairs(point and point.enabled and point.filters or {}) do
      if f.name == item and (f.count or 0) > 0 then return true end
    end
  end
  return false
end

-- Per minute of `item` that keeps coming, and why none does any more when some did: two deliveries at least in the window, the
-- platform of the last still there, and a pad still asking. 0 with the force's production off (it couldn't be taken).
function M.rate(rec, item)
  local e = rec.entity
  local list = (data().arrivals[key_of(e.surface, e.force)] or {})[item]
  if not list then return 0 end
  local now = game.tick
  while list[1] and now - list[1].tick > M.WINDOW do table.remove(list, 1) end
  if not base_supply.on() then return 0, "using the force's production was turned off" end
  local platform = e.force.platforms[list.platform]
  if not platform or platform.scheduled_for_deletion > 0 then return 0, "the platform that brought it is gone" end
  if not requested(e.surface, e.force, item) then return 0, "no landing pad asks for it any more" end
  if not list[1] then return 0, "nothing has landed for " .. math.floor(M.WINDOW / 3600) .. " minutes" end
  if not list[2] then return 0 end
  local n = 0
  for i = 2, #list do n = n + list[i].n end
  return n * 3600 / (now - list[1].tick)
end

-- How many of `item` stand where the engineer may take them, and, with the force's production off, what the pads hold that it
-- may not: {n, x, y}.
function M.have(rec, item)
  local e = rec.entity
  local n, seen = e.get_item_count(item), {}
  for _, list in ipairs({jobs_own_stock.own_sources(rec), supply_given.list(rec)}) do
    for _, c in ipairs(list) do
      if c.valid and not seen[c.unit_number] and c.surface == e.surface and not goals.fuel_chest(c) then
        seen[c.unit_number] = true
        n = n + c.get_item_count(item)
      end
    end
  end
  if base_supply.on() then return n + base_supply.available(rec, item, nil, seen) end
  local locked
  for _, pad in ipairs(base_supply.pads(e.surface, e.force)) do
    local k = pad.get_item_count(item)
    if k > 0 then
      locked = locked or {n = 0, x = pad.position.x, y = pad.position.y}
      locked.n = locked.n + k
    end
  end
  return n, locked
end

-- What planning counts of `item` here: {have, rate, locked}.
function M.look(rec, item)
  local have, locked = M.have(rec, item)
  if locked then locked.text = M.locked_text(item, locked) end
  return {have = have, rate = M.rate(rec, item), locked = locked}
end

function M.locked_text(item, locked)
  return "the " .. item .. " is in the landing pad at " .. geometry.short_text(locked) .. "; may I take it? (turn on Use force production, or hand it to me)"
end

-- Asked once: again only after the pad had none of it.
function M.ask_take(rec, item, locked)
  local asked = data().asked
  local key = rec.id .. "|" .. item
  if not locked then asked[key] = nil return end
  if asked[key] then return end
  asked[key] = true
  ap_core.tell(rec, (M.locked_text(item, locked):gsub("^t", "T")))
end

local function per_craft(goal)
  local n = 0
  for _, x in ipairs(prototypes.recipe[goal.recipe] and prototypes.recipe[goal.recipe].products or {}) do
    if x.name == goal.item then n = n + (x.amount or 1) end
  end
  return n > 0 and n or 1
end

-- What the goal stands on from elsewhere, said on it: `from.sustained` when everything keeps coming fast enough for its rate,
-- else `from.finite`, how many of its item the piles give (nil while something comes, if too slowly).
local function weigh(rec, goal)
  local from = goal.outside
  local sustained, slow, finite, said = true, false, nil, {}
  for _, item in ipairs(sorted.keys(from.need)) do
    local need, coming, have = from.need[item], M.rate(rec, item), M.have(rec, item)
    if coming >= need * 0.999 then
      said[#said + 1] = item .. " keeps coming (" .. util.rate_text(coming) .. ")"
    else
      sustained = false
      if coming > 0 then
        slow = true
        said[#said + 1] = item .. " comes at " .. util.rate_text(coming) .. ", less than the " .. util.rate_text(need) .. " needed (" .. have .. " here)"
      else
        local gives = math.floor(have * goal.rate / need)
        finite = math.min(finite or gives, gives)
        said[#said + 1] = have .. " " .. item .. " here, not coming at a rate: enough for at most " .. gives .. " " .. goal.item
      end
    end
  end
  from.sustained, from.finite = sustained or nil, nil
  if finite and not slow and finite > 0 then from.finite = math.floor(goal.made * per_craft(goal)) + finite end
  from.text = "from elsewhere: " .. table.concat(said, "; ")
end

-- goals.add: the plan `p` of `goal` takes these from elsewhere.
function M.planned(rec, goal, p)
  local need
  for _, r in ipairs(p.raw) do
    if r.outside then need = need or {}; need[r.item] = r.rate end
  end
  if not need then return end
  goal.outside = {need = need}
  weigh(rec, goal)
  goal.trace[#goal.trace + 1] = goal.outside.text
end

-- Which of what a sustained line stands on has stopped coming, and why, or nil.
local function lost(rec, goal)
  for _, item in ipairs(sorted.keys(goal.outside.need)) do
    local _, why = M.rate(rec, item)
    if why then return item, why end
  end
end

-- Goals that wait for, or stand on, something from elsewhere (goals.replan_tick).
M.CHECK_TICKS = 300
function M.watch(rec, book)
  if game.tick < (book.watch_at or 0) then return end
  book.watch_at = game.tick + M.CHECK_TICKS
  for _, goal in ipairs(book.list) do
    local here = goal.surface == rec.entity.surface.name
    if here and goal.status == "BLOCKED" and goal.awaits then
      local all, coming = true, true
      for _, item in ipairs(goal.awaits) do
        local have, locked = M.have(rec, item)
        M.ask_take(rec, item, have == 0 and locked or nil)
        local rate = M.rate(rec, item)
        if rate == 0 then coming = false end
        if have == 0 and rate == 0 then all = false end
      end
      if goal.lost_outside then
        -- (A built line: it goes on as it stands, on the rate again, or on what has newly arrived.)
        if coming or (all and not goal.seen_outside) then
          goal.status, goal.reason, goal.lost_outside, goal.awaits = "ACTIVE", nil, nil, nil
          weigh(rec, goal)
          goals.touch(goal, rec.id)
          if goals.on_unblocked then goals.on_unblocked(rec, goal) end
        end
      elseif all and not goal.seen_outside then
        book.replan_at = 0
      end
      goal.seen_outside = all or nil
    elseif here and goal.outside and (goal.status == "ACTIVE" or goal.status == "COMPLETE") then
      local item, why
      if goal.outside.sustained then item, why = lost(rec, goal) end
      if item then
        local text = item .. " no longer comes: " .. why
        goals.block(rec, goal, "NEEDS_IMPORT", text)
        goal.lost_outside, goal.awaits, goal.seen_outside = true, {item}, M.have(rec, item) > 0 or nil
        goal.outside.sustained = nil
        goals.touch(goal, rec.id)
        ap_core.tell(rec, "The " .. goal.item .. " line has stopped: " .. text .. ".")
      elseif goal.status == "ACTIVE" and not goal.outside.sustained then
        -- (The count stands as planned: what has been taken since isn't gone. Only a rate that has come changes it.)
        local coming = true
        for need_item, need in pairs(goal.outside.need) do -- (one answer for all of them: no order in it)
          if M.rate(rec, need_item) < need * 0.999 then coming = false end
        end
        if coming then weigh(rec, goal) end
        local finite = goal.outside.finite
        if finite and goal.made * per_craft(goal) >= finite then
          goals.finish(rec, goal, "COMPLETE", goal.item .. ": " .. finite .. " made from what was brought (" .. goal.outside.text .. ")")
        end
      end
    end
  end
end

goals.outside = M
return M
