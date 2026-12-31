-- When it goes to chests by itself for its gear. Idle with nothing near and short of its loadout, it takes it and puts it on
-- (`kit.refill`, a stage of the kit's pass). Stopped by its owner it doesn't, but for one thing: bitten and out of rounds, it may go to
-- its own or a given chest near by for them, once a Stop (`M.go`), and stands still again. What else the Stop holds stays held; a new
-- Stop or an order given on the way wins.
-- And the job kind `kit`: a list the kit starts for itself (this, a restock, the pack fetch, the give-back), run by the steps kind, with
-- a quiet end.
local jobs = require("scripts.job.jobs")
local jobs_supply = require("scripts.job.jobs_supply")
local arms = require("scripts.knowledge.arms")
local gunproto = require("scripts.core.gun_proto")
local how_near = require("scripts.knowledge.calm")
local stopped = require("scripts.crew.stopped")
local defense = require("scripts.combat.defense")
local kit = require("scripts.combat.kit")
local util = require("scripts.core.util")
local steps_job = require("scripts.core.steps")
local M = {}

-- Its own and its given chests (the gear chests among them), near by.
local function chests(rec, e)
  local out, seen = {}, {}
  for _, list in ipairs({kit.chests_near(rec), defense.h.owned(rec, {container = true})}) do
    for _, c in ipairs(list) do
      if not seen[c.unit_number] and util.distance(c.position, e.position) <= jobs_supply.SUPPLY_RADIUS then
        seen[c.unit_number] = true
        out[#out + 1] = c
      end
    end
  end
  return out
end

-- The takes of what arming's plan (`wants`) has that `keep` passes, but for those whose way is sure death (`how`: calm's); second,
-- whether one was.
local function takes(e, wants, keep, how)
  local steps, safe, unsafe = {}, {}, false
  for _, w in ipairs(wants) do
    if keep(w) then
      local at = w.x .. "," .. w.y
      if safe[at] == nil then safe[at] = how_near.may(e, w, "trip", how).go end
      if safe[at] then
        local step = w.step or {action = "take", item = w.item, count = w.count, x = w.x, y = w.y, expect_unit = w.unit}
        step.tag = "kit"
        steps[#steps + 1] = step
      else
        unsafe = true
      end
    end
  end
  return steps, unsafe
end

local AGAIN = 10 * 3600 -- ticks before the refill goes again for what a trip of the kit's moved and the pack still has as it left it

-- Whether a trip of the kit's moved `item` of late and nothing has gone from the pack since (used, lost, or it died).
local function moved(rec, item)
  local m = rec.defense.kit_moved and rec.defense.kit_moved[item]
  return m ~= nil and game.tick - m.tick < AGAIN and m.life == rec.entity.unit_number and rec.entity.get_item_count(item) >= m.n
end

-- Whether it set out. Before anything is made: a new set out of spare plates with a full gear chest near by was what it did. What is
-- fetched is what arming fetches from near by, without a vehicle's and without what a fight would want on top, and what isn't worn goes
-- back.
function kit.refill(rec, e)
  if stopped.holds(rec, "kit") or kit.chased(rec) then return false end
  local wants = kit.fetch_plan(rec, nil, false)
  -- (A guard against the plan and the put-back disagreeing where nobody saw: it costs one trip, not one a pass.)
  local steps = takes(e, wants, function(w) return not moved(rec, w.item) end)
  if not steps[1] then return false end
  steps[#steps + 1] = {action = "equip", tag = "kit", args = {surplus = true, quiet = true, unread = true}, wants = wants, before = {}}
  jobs.start(rec, "kit", {steps = steps, tolerant = true, defense = "kit", describe = "getting my gear from my chests"})
  return true
end

jobs.kinds.kit = {
  start = jobs.kinds.steps.start,
  tick = jobs.kinds.steps.tick,
  -- (No word to the model; a step that failed waits a while, one left as too dangerous only steps_job.UNSAFE.)
  finished = function(rec, job)
    local d, e = rec.defense, rec.entity
    if d and e and e.valid then
      local passed = {}
      for _, s in ipairs(job.skipped or {}) do passed[s.step] = true end
      for i, step in ipairs(job.steps or {}) do
        if step.item and not passed[i] then -- (a step passed over moved nothing: it isn't held against the next trip)
          d.kit_moved = d.kit_moved or {}
          d.kit_moved[step.item] = {n = e.get_item_count(step.item), tick = game.tick, life = e.unit_number}
        end
      end
    end
    if job.skipped and #job.skipped > 0 then kit.hold_off(rec, steps_job.unsafe(job.skipped) and steps_job.UNSAFE or nil) end
    return true
  end,
}

-- The takes that bring rounds for a gun it wears, out of what arming would take from those chests, or nil: none, or the way there is
-- sure death.
local function rounds(rec, e)
  local guns, cats = e.get_inventory(defines.inventory.character_guns), {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      for cat in pairs(arms.categories(gunproto.attack(guns[i].prototype))) do cats[cat] = true end
    end
  end
  local from = next(cats) and chests(rec, e) or {}
  if not from[1] then return nil end
  local steps, unsafe = takes(e, kit.fetch_plan(rec, nil, nil, from), function(w)
    local item = prototypes.item[w.item]
    return item.type == "ammo" and cats[item.ammo_category.name]
  end, {asked = true})
  return not unsafe and steps[1] and steps or nil
end

-- Whether it set out. `bare`: the engineer has no rounds at all (defense's say).
function M.go(rec, bare)
  local e = rec.entity
  if not (stopped.may_trip(rec) and bare(rec) and jobs.may_break(rec, "rounds")) then return false end
  local steps = rounds(rec, e)
  if not steps then
    stopped.none_found(rec)
    return false
  end
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "rounds", describe = "going to my chest for rounds, once"})
  rec.job.rounds_trip = true
  stopped.went(rec)
  return true
end

return M
