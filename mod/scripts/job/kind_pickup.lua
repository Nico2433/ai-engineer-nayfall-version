-- Job part, job kind pickup (picking a building back up).
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local deaths = require("scripts.crew.deaths")
local compat = require("scripts.compat.loader")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_find = require("scripts.job.jobs_find")
local entity_at = jobs_find.entity_at

local P = {}

local PICKUP_TICKS = 10 * 60

local kind_pickup = {
  start = function(rec, args)
    -- Not wreckage: a destroyed building's remnants are a corpse, which a character can't mine.
    local target = entity_at(rec.entity.surface, {x = args.x, y = args.y}, function(entity)
      return entity.type ~= "resource" and entity.type ~= "corpse" and entity.minable
    end)
    if not target then util.fail("Nothing to pick up at " .. serpent.line({args.x, args.y})) end
    return {target = target, name = target.name, unit = target.unit_number, describe = "picking up " .. target.name}
  end,
  tick = function(rec, job)
    local e = rec.entity
    if not job.target.valid then
      engineer.halt(rec)
      compat.removed(job.unit) -- (a mod's helper entities for it, like Obsidiax's heater)
      return {picked_up = job.name}
    end
    if job.target.type == "character-corpse" then
      -- (A character's corpse is taken whole in one tick, not mined for seconds.)
      if deaths.find(rec, job.target) then
        local got = M.grab_corpse(rec)
        if got then return {picked_up = job.name, recovered = got.recovered, inventory = got.inventory} end
      end
      if approach(rec, job, job.target.position, e.reach_distance - 1) then
        local before = e.get_main_inventory().get_item_count()
        if e.mine_entity(job.target, true) then
          if M.corpse_grabbed then pcall(M.corpse_grabbed, rec) end
          return {picked_up = job.name, recovered = e.get_main_inventory().get_item_count() - before}
        end
      end
      return nil
    end
    if not approach(rec, job, job.target.position, e.reach_distance - 0.5) then return nil end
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
    -- Select the target itself: by position, a tree overlapping it can be selected instead (and mined).
    e.selected = job.target
    if e.selected ~= job.target then e.update_selected_entity(job.target.position) end
    e.mining_state = {mining = true, position = job.target.position}
    return nil
  end,
}

P.kind_pickup = kind_pickup

return P
