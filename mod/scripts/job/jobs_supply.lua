-- Job part, base supply errands: supply_done/supply_report and the supply job kind.
local words = require("scripts.words.init")
local access = require("scripts.core.access")
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local crafts = require("scripts.crew.crafts")
local put_away = require("scripts.core.put_away")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
local base_supply = require("scripts.job.base_supply")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach

local P = {}

-- How far machines and storage are looked for: the base around the engineer (drills built for an order
-- stand at the ore, maybe some way off).
local SUPPLY_RADIUS = base_supply.WALK

-- Using the base (base_supply.lua, with its map setting on). Every acquisition goes: what's held, then the
-- engineer's own buildings (`rec.built`: these it may wait on, like an order's drill-fed starter chest),
-- then the force's production (an errand, never waiting), then recipes, imports or drills for the rest.
local SUPPLY_TRIPS = 10

-- An errand bringing the engineer's count of `item` up to `target`, one source a trip (the nearest that
-- covers what's still short, else the fullest), looking again after each, never waiting at a machine.
-- `opts`: trips (at most that many; keep-busy: one, then it decides again), exclude (a unit number never
-- taken from: an insert's destination), ghost (the errand ends once it's gone or not allowed), plates
-- (items not taken while a goal saves plates up: build_ghosts'), wait (ticks: machines are making it, so with nothing ready it stays and
-- looks round them again every LOOK_AGAIN, for that long at most), skip (unit numbers not gone to).
local LOOK_AGAIN = 900
local function supply_errand(rec, item, target, opts)
  opts = opts or {}
  local skip = opts.skip or {}
  if opts.exclude then skip[opts.exclude] = true end
  -- (`from`: {x, y, unit} of a source already chosen; withdraw checks it on arrival. With `one` nothing else is gone to.)
  local trip = opts.from and base_supply.source_at(rec, opts.from)
  return {item = item, quality = opts.quality or "normal", target = target, trips = 0, max = opts.one and 1 or opts.trips or SUPPLY_TRIPS, one = opts.one, skip = skip,
    receipts = {}, taken = 0, ghost = opts.ghost, plates = opts.plates,
    changed = opts.from and not trip and "the source is gone" or nil, trip = trip, wait = opts.wait, exclude = opts.exclude}
end

-- Advances the errand `ph` of `job` (which walks); true once it's over: enough held, no room for more, nothing more to be
-- had here, the trips used up, the setting turned off, or what it's for gone. What changed is in `ph.changed`.
local function supply_done(rec, job, ph)
  local e = rec.entity
  local need = ph.target - e.get_item_count(ph.quality == "normal" and ph.item or {name = ph.item, quality = ph.quality})
  if need <= 0 or ph.trips >= ph.max and not ph.wait then return true end
  if ph.look_at and game.tick < ph.look_at then return false end
  local main = e.get_main_inventory()
  if main and main.get_insertable_count({name = ph.item, quality = ph.quality}) == 0 then
    ph.changed = "no room in the inventory for " .. ph.item
    return true
  end
  if not ph.trip then
    if ph.one then return true end
    local src, status = base_supply.find(rec, ph.item, ph.quality, need, ph.skip)
    if status == "scanning" then
      if base_supply.look_over(rec) then
        ph.changed = "the base was still being looked through"
        return true
      end
      return false
    end
    if not src then
      ph.wait_from = ph.wait_from or game.tick
      if game.tick - ph.wait_from >= (ph.wait or 0) then return true end
      ph.look_at, ph.skip = game.tick + LOOK_AGAIN, {[ph.exclude or 0] = true}
      return false
    end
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
  if ph.ghost and not (ph.ghost.valid and access.ghost_allowed(rec, ph.ghost)) then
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
    gui.note(rec.id, got.receipt)
    -- (The order's answer names each loose chest it took from, whatever its own report keeps of its steps: jobs.end_job.)
    local order = rec.job
    if got.loose and order then
      order.loose = order.loose or {}
      order.loose["(" .. got.at.x .. ", " .. got.at.y .. ")"] = true
    end
  else
    ph.changed = why and words.say(why)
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
    if not prototypes.item[args.item] then util.fail("No item called " .. tostring(args.item)) end
    local target = rec.entity.get_item_count(args.item) + args.count
    if args.quality then target = rec.entity.get_item_count({name = args.item, quality = args.quality}) + args.count end
    return {supply = supply_errand(rec, args.item, target, {trips = args.trips, ghost = args.ghost, plates = args.plates, from = args.from,
        quality = args.quality, one = args.one,
        -- (Picking for itself, its own works pass by what an order put away; `by`: whose order the errand is for.)
        skip = not args.by and put_away.units(rec, args.item) or nil}),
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
P.owned, P.siblings = base_supply.owned, base_supply.siblings
P.may_take, P.take_out, P.take_off, P.kit, P.barred = base_supply.may_take, base_supply.take_out, base_supply.take_off, base_supply.kit, base_supply.barred
P.supply_done = supply_done
P.supply_errand = supply_errand
P.supply_report = supply_report
P.kind_supply = kind_supply

-- What an order took out of a building was taken on purpose: not put back into the guns or counted as spare for a while.
function P.took_on_purpose(rec, items)
  rec.defense = rec.defense or {}
  rec.defense.taken = rec.defense.taken or {}
  for _, t in ipairs(items) do
    rec.defense.taken[t.name] = game.tick
    crafts.took(rec, {[t.name] = t.count})
  end
end

return P
