-- What is there from outside on an engineer's surface, the one owner of it: what of an item stands where it may be taken (carried,
-- its own and given chests, the force's production and landing pads), and what keeps coming to a pad from a platform, measured from
-- the pods that landed, never promised. Nothing here starts a shipment.
local geometry = require("scripts.core.geometry")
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
  if not e.force.platforms[list.platform] then return 0, "the platform that brought it is gone" end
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

-- Blocked goals waiting for something from elsewhere are planned again when it's all there (goals.replan_tick).
M.CHECK_TICKS = 300
function M.watch(rec, book)
  if game.tick < (book.watch_at or 0) then return end
  book.watch_at = game.tick + M.CHECK_TICKS
  for _, goal in ipairs(book.list) do
    if goal.status == "BLOCKED" and goal.awaits and goal.surface == rec.entity.surface.name then
      local all = true
      for _, item in ipairs(goal.awaits) do
        local have, locked = M.have(rec, item)
        M.ask_take(rec, item, have == 0 and locked or nil)
        if have == 0 and M.rate(rec, item) == 0 then all = false end
      end
      if all and not goal.seen_outside then book.replan_at = 0 end
      goal.seen_outside = all or nil
    end
  end
end

goals.outside = M
return M
