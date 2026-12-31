-- Job part, job kind pickup (picking a building back up).
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local containers = require("scripts.core.containers")
local places = require("scripts.knowledge.guard_places")
local turret_posts = require("scripts.knowledge.turret_posts")
local memory = require("scripts.crew.memory")
local marks = require("scripts.crew.marks")
local engineer = require("scripts.crew.engineer")
local deaths = require("scripts.crew.deaths")
local compat = require("scripts.compat.loader")
local parts = require("scripts.knowledge.parts")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_supply = require("scripts.job.jobs_supply")
local smelter = require("scripts.core.smelter")
local jobs_find = require("scripts.job.jobs_find")
local by_type = require("scripts.core.built")
local words = require("scripts.words.init")
local remnants = require("scripts.knowledge.remnants")
local entity_at = jobs_find.entity_at

local P = {}

local PICKUP_TICKS = 10 * 60

-- Whose a chest is when nobody said to mine it: a function of a chest that gives the reason it isn't the engineer's to take down, or nil (one it
-- placed itself, empty, with no role and no ping of who asks on it). `pick_up` and `deconstruct` both ask.
function P.kept_chests(rec)
  local roles = {}
  for _, role in ipairs({"kit", "build", "storage", "ammo"}) do
    for _, c in ipairs(memory.chests(rec, role)) do roles[c.unit_number] = role end
  end
  local pings = marks.current(rec.id)
  return function(chest)
    if not by_type.own(rec, chest.unit_number) then return "one you did not place yourself" end
    local inv = chest.get_inventory(defines.inventory.chest)
    if inv and not inv.is_empty() then return "one with things in it" end
    if roles[chest.unit_number] then return "your " .. roles[chest.unit_number] .. " chest" end
    for _, p in ipairs(pings) do
      if p.surface == chest.surface.name and util.distance(p, chest.position) <= 4 then return "one at a ping of your owner's" end
    end
  end
end

-- What every mining of an entity gives, by name: the items the pack must gain when it was the engineer that took it.
local function sure_products(prototype)
  local out = {}
  for _, p in ipairs(prototype.mineable_properties.products or {}) do
    if p.type == "item" and (p.probability or 1) >= 1 and (p.amount or p.amount_min or 0) > 0 then out[#out + 1] = p.name end
  end
  return out
end

-- Before each tick it mines `job.target`: what the pack holds of what that gives.
function P.mining(e, job)
  job.had = {}
  for _, name in ipairs(sure_products(job.target.prototype)) do job.had[name] = e.get_item_count(name) end
end

-- The target is gone: whether the engineer is the one that got it. It was mining it, and its pack gained what that gives.
function P.got(e, job)
  if not job.had then return false end
  local sure = false
  for name, n in pairs(job.had) do
    if e.get_item_count(name) > n then return true end
    sure = true
  end
  return not sure -- (nothing it surely gives: mining it is all there is to go by)
end

P.GONE = "gone before I got it (somebody else took it, or it was destroyed)"

local kind_pickup = {
  start = function(rec, args)
    -- Not wreckage, unless its prototype lets a character mine it (a nest's, with some mods): and whatever stands there first.
    local surface, at = rec.entity.surface, {x = args.x, y = args.y}
    local target = entity_at(surface, at, function(entity)
      return entity.type ~= "resource" and entity.type ~= "corpse" and entity.minable
    end) or entity_at(surface, at, function(entity) return remnants.minable(entity.prototype) end)
    if not target then util.fail("Nothing to pick up at " .. serpent.line({args.x, args.y})) end
    -- A container the engineer didn't place itself, or one that holds items, has a role (kit, storage...) or is pinged is its owner's: take is the
    -- way to get things out of it. (Its own empty chests and the mod's internal pickups - no `external` - go as before.)
    if containers.stays(target) then
      util.fail("That " .. target.name .. " is its owner's (automation may not touch it): I don't mine it")
    end
    if args.external and not args.force and containers.is_chest(target.type) then
      local reason = P.kept_chests(rec)(target)
      if reason then
        local inv = target.get_inventory(defines.inventory.chest)
        util.fail("That " .. target.name .. " at " .. geometry.short_text(target.position) .. " is " .. reason .. ": " ..
          ((inv and inv.is_empty()) and "to mine it, empty as it is: force true"
            or "to get things out of it use take (item, count); to mine the chest itself anyway: force true"))
      end
    end
    if args.external then places.taken(target, true) end -- (a turret taken down on somebody's order stays down)
    return {target = target, name = target.name, unit = target.unit_number, where = geometry.short_text(target.position), ordered = args.external,
      -- (A place's last turret, asked for: done, and said.)
      left_bare = args.external and turret_posts.left_bare({target}) or nil,
      describe = "picking up " .. target.name}
  end,
  tick = function(rec, job)
    local e = rec.entity
    if not job.target.valid then
      engineer.halt(rec)
      compat.removed(job.unit) -- (a mod's helper entities for it, like Obsidiax's heater)
      if not P.got(e, job) then
        -- (Somebody's order says so; a move of the engineer's own has nothing left to do.)
        if job.ordered then util.fail("The " .. job.name .. " at " .. tostring(job.where) .. " was " .. P.GONE .. ": nothing of it is in my pack") end
        return {gone = job.name}
      end
      -- (Mined on somebody's order: taken out, as if their own hand had. The engineer's own moves aren't.)
      if job.ordered then parts.taken(job.unit, nil, nil, true) else parts.moved(job.unit) end
      return {picked_up = job.name, left_bare = job.left_bare}
    end
    if job.target.type == "character-corpse" then
      -- (A character's corpse is taken whole in one tick, not mined for seconds.)
      local got, which
      if deaths.find(rec, job.target) then got, which = M.grab_corpse(rec) end
      -- (The grab takes the nearest own corpse in reach: another one first, maybe.)
      if not (got and (not job.target.valid or which.entity == job.target)) then
        if not approach(rec, job, job.target.position, e.reach_distance - 1) then return nil end
        got = M.take_corpse(rec, job.target)
      end
      return {picked_up = not got.needs_room and job.name or nil, recovered = got.recovered, inventory = got.inventory,
        left_in_corpse = got.left_in_corpse, needs_room = got.needs_room}
    end
    if not approach(rec, job, job.target.position, e.reach_distance - 0.5) then return nil end
    -- (A chest or furnace mined whole brings what it holds along: by itself, only from where it may take.)
    if (containers.is_chest(job.target.type) or smelter.is(job.target)) and job.target.get_item_count() > 0 then
      local ok, reason = jobs_supply.may_take(rec, job.target, job.ordered and "asked" or "work")
      if not ok then util.fail("The " .. job.name .. " at " .. geometry.short_text(job.target.position) .. " isn't picked up with what it holds: " .. words.say(reason)) end
    end
    -- Picking up takes a second or two; one that never finishes would hold up everything else.
    job.since = job.since or game.tick
    if game.tick - job.since > PICKUP_TICKS then
      -- Say what actually went wrong, so a pickup that keeps failing can be told apart from a full inventory.
      local free = e.get_main_inventory().count_empty_stacks()
      local selected = e.selected
      local why = free == 0 and "the inventory is full"
        or (selected ~= job.target and ("the engineer was selecting " .. (selected and selected.name or "nothing") .. " instead"))
        or ("mining got " .. math.floor((e.character_mining_progress or 0) * 100) .. "% of the way, with " .. free .. " empty slots")
      engineer.halt(rec)
      util.fail("Couldn't pick up " .. job.name .. ": " .. why)
    end
    P.mining(e, job)
    engineer.mine(e, job.target)
    return nil
  end,
}

P.kind_pickup = kind_pickup

return P
