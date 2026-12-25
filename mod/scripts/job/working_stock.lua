-- The raw materials the engineer keeps on it, the one owner of how many: at a source it went to for something it needs it fills up
-- (`load`), and storage (auto/stash.lua) puts away only what is past the same number (`keep`). It never goes anywhere for this.
local proto = require("scripts.core.proto")
local enemies = require("scripts.core.enemies")
local jobs = require("scripts.job.jobs_shared").facade
local sources = require("scripts.knowledge.sources")

local M = {}

-- What storage puts away, past this many of each (what's mined by hand or comes out of picked-up machines).
M.KEEP = {["iron-ore"] = 0, ["copper-ore"] = 0, ["stone"] = 100, ["wood"] = 100, ["coal"] = 200}
-- Below this many empty slots storage puts things away: filling up leaves them free.
M.MIN_FREE = 6

local RECIPES = 4 -- going into this many recipes, a material is one a base always needs
local DANGER = 48 -- an enemy, a nest or a worm this near: it takes what it came for and goes on (tiles)
local ALARM = 1800 -- so it does this long after it was last hit (ticks)
local SMELTING = {smelting = true}

-- Whether `item` is a raw material, by the prototypes: out of an ore patch or a tree (what a ruin happens to give isn't one) or
-- smelted, and used in many recipes; or mined and burnt.
local raw = {}
function M.raw(item)
  local known = raw[item]
  if known ~= nil then return known end
  local p = prototypes.item[item]
  known = false
  if p and p.stack_size > 1 and p.get_spoil_ticks("normal") == 0 then
    local mined, smelted = false, false
    local rot = sources.spoils_into(item)[1] -- (a tree may give spoilage too)
    for _, src in ipairs(sources.of(item)) do
      mined = mined or src.resource or not rot and prototypes.entity[src.name].type == "tree"
    end
    for _, name in ipairs(proto.recipes_making(item)) do smelted = smelted or proto.crafted_by(prototypes.recipe[name], SMELTING) end
    known = mined and p.fuel_value > 0 or (mined or smelted) and #proto.recipes_using(item) >= RECIPES
  end
  raw[item] = known
  return known
end

-- How many of a raw material stay on it.
function M.keep(item) return M.KEEP[item] or 2 * prototypes.item[item].stack_size end

local function alarmed(rec)
  local hit = (rec.defense or {}).hit
  local e = rec.entity
  return rec.fall_back ~= nil or (hit and game.tick - hit.tick < ALARM) or jobs.at_fight(rec)
    or enemies.any_near(e.surface, e.force, e.position, DANGER)
end

-- How many of `item` to take at a source that may give up to `most`, `need` of them for what it came for: a stack where that
-- isn't more than it keeps, leaves the slots storage wants free, and nothing is after it.
function M.load(rec, item, need, most)
  if need <= 0 or most <= need or not M.raw(item) then return need end
  local main = rec.entity.get_main_inventory()
  if not main then return need end
  local stack, free = prototypes.item[item].stack_size, main.count_empty_stacks()
  local room = main.get_insertable_count(item) - math.min(free, M.MIN_FREE) * stack
  local n = math.min(most, stack, M.keep(item) - main.get_item_count(item), room)
  if n <= need or alarmed(rec) then return need end
  return n
end

return M
