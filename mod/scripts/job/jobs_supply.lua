-- Job part, base supply errands: supply_done/supply_report and the supply job kind.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
local base_supply = require("scripts.production.base_supply")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach

local P = {}

-- How far machines and storage are looked for: the base around the engineer (drills built for an order
-- stand at the ore, maybe some way off).
local SUPPLY_RADIUS = 100

-- Using the base (base_supply.lua, with its map setting on). Every acquisition goes: what's held, then the
-- engineer's own buildings (`rec.built`: these it may wait on, like an order's drill-fed starter chest),
-- then the force's production (an errand, never waiting), then recipes, imports or drills for the rest.
local SUPPLY_TRIPS, SUPPLY_SCAN_TICKS = 10, 600

-- Whether `m` is one of the engineer's own buildings.
local function owned(rec, m)
  return m.unit_number ~= nil and (rec.built or {})[m.unit_number] == m
end

-- Whether `m` is a building of another engineer (any record's `built` but `rec`'s): its private stock, never collected as
-- the base's by this one, with using the base off or on.
local function siblings(rec, m)
  local unit = m.unit_number
  if unit == nil then return false end
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    if other ~= rec and (other.built or {})[unit] == m then return true end
  end
  return false
end

-- An errand bringing the engineer's count of `item` up to `target`, one source a trip (the nearest that
-- covers what's still short, else the fullest), looking again after each, never waiting at a machine.
-- `opts`: trips (at most that many; keep-busy: one, then it decides again), exclude (a unit number never
-- taken from: an insert's destination), ghost (the errand ends once it's gone or not allowed), plates
-- (items not taken while a goal saves plates up: build_ghosts').
local function supply_errand(rec, item, target, opts)
  opts = opts or {}
  local skip = {}
  if opts.exclude then skip[opts.exclude] = true end
  -- (`from`: {x, y, unit} of a chest already chosen, far past what find looks at; withdraw checks it on arrival.)
  local from = opts.from
  local chest = from and rec.entity.surface.find_entities_filtered{type = {"container", "cargo-landing-pad", "mining-drill"}, position = {from.x, from.y}, radius = 0.5}[1]
  return {item = item, quality = opts.quality or "normal", target = target, trips = 0, max = opts.trips or SUPPLY_TRIPS, skip = skip,
    receipts = {}, taken = 0, ghost = opts.ghost, plates = opts.plates,
    trip = chest and chest.unit_number == from.unit and {entity = chest, unit = from.unit, kind = chest.type == "mining-drill" and "ring" or "chest"} or nil}
end

-- Advances the errand `ph` of `job` (which walks); true once it's over: enough held, no room for more, nothing more to be
-- had here, the trips used up, the setting turned off, or what it's for gone. What changed is in `ph.changed`.
local function supply_done(rec, job, ph)
  local e = rec.entity
  if not base_supply.on() then
    if ph.trip then ph.changed = "using the force's production was turned off in the map settings" end
    return true
  end
  local need = ph.target - e.get_item_count(ph.quality == "normal" and ph.item or {name = ph.item, quality = ph.quality})
  if need <= 0 or ph.trips >= ph.max then return true end
  local main = e.get_main_inventory()
  if main and main.get_insertable_count({name = ph.item, quality = ph.quality}) == 0 then
    ph.changed = "no room in the inventory for " .. ph.item
    return true
  end
  if not ph.trip then
    local src, status = base_supply.find(rec, ph.item, ph.quality, need, ph.skip)
    if status == "scanning" then
      -- (Each look gets SUPPLY_SCAN_TICKS from when its scan started.)
      ph.scan_from = ph.scan_from or game.tick
      if game.tick - ph.scan_from > SUPPLY_SCAN_TICKS then
        ph.changed = "the base was still being looked through"
        return true
      end
      return false
    end
    ph.scan_from = nil
    if not src then return true end
    ph.trip, job.walk = src, nil
  end
  local src = ph.trip
  if not (src.entity and src.entity.valid) then
    ph.trip, ph.skip[src.unit], ph.changed = nil, true, "a source was removed"
    return false
  end
  local ok, there = pcall(approach, rec, job, src.entity.position, e.reach_distance - 0.5)
  if not ok then
    -- (With something in the pack already, the errand ends with that; empty-handed it fails.)
    if ph.taken == 0 then error(there, 0) end
    util.unexpected("walking to a source", there)
    ph.trip, job.walk, ph.changed = nil, nil, type(there) == "table" and there.message or tostring(there)
    engineer.halt(rec)
    return true
  end
  if not there then return false end
  -- What the errand is for, checked again on arrival: the ghost still there and allowed, plates not saved up.
  local stop
  if ph.ghost and not (ph.ghost.valid and M.ghost_allowed(rec, ph.ghost)) then
    stop = "the ghost it was for is gone"
  elseif ph.plates and ph.plates[ph.item] and M.saving_plates and M.saving_plates(rec) then
    stop = "plates are being saved for a goal's machines"
  end
  if stop then
    ph.trip, job.walk, ph.changed = nil, nil, stop
    engineer.halt(rec)
    return true
  end
  local got, why = base_supply.withdraw(rec, src, ph.item, ph.quality, need)
  -- (One visit a source per errand: it's at its floor now, or what changed there is looked at afresh.)
  ph.trip, job.walk, ph.skip[src.unit], ph.trips = nil, nil, true, ph.trips + 1
  engineer.halt(rec)
  if got then
    ph.taken = ph.taken + got.taken
    ph.receipts[#ph.receipts + 1] = got.receipt
    local player = locate.owner_player(rec)
    if player and player.connected then gui.note(rec.id, got.receipt) end
  else
    ph.changed = why
  end
  return false
end

-- What an errand reports: what it took and from where, and what changed on the way.
local function supply_report(ph)
  return {taken = ph.taken, receipts = #ph.receipts > 0 and ph.receipts or nil, changed = ph.changed}
end

-- A job of its own (keep-busy's get_items, with base_supply's choice; build_ghosts too, with `ghost` and
-- `plates`).
local kind_supply = {
  start = function(rec, args)
    if not base_supply.on() then util.fail("Taking from the force's production is off in the map settings") end
    if not prototypes.item[args.item] then util.fail("No item called " .. tostring(args.item)) end
    local target = rec.entity.get_item_count(args.item) + args.count
    if args.quality then target = rec.entity.get_item_count({name = args.item, quality = args.quality}) + args.count end
    return {supply = supply_errand(rec, args.item, target, {trips = args.trips, ghost = args.ghost, plates = args.plates, from = args.from,
        quality = args.quality}),
      describe = "taking " .. args.count .. " " .. args.item .. " from the base"}
  end,
  tick = function(rec, job)
    if not supply_done(rec, job, job.supply) then return nil end
    local out = supply_report(job.supply)
    out.item = job.supply.item
    return out
  end,
}

P.SUPPLY_RADIUS = SUPPLY_RADIUS
P.SUPPLY_SCAN_TICKS = SUPPLY_SCAN_TICKS
P.owned = owned
P.siblings = siblings
P.supply_done = supply_done
P.supply_errand = supply_errand
P.supply_report = supply_report
P.kind_supply = kind_supply

return P
