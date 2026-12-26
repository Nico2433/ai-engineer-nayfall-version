-- The raw materials the engineer keeps on it, the one owner of how many: at a source it went to for something it needs it fills up
-- (`load`), and storage (production/stash.lua) puts away only what is past the same number (`keep`). It never goes anywhere for this.
local proto = require("scripts.core.proto")
local enemies = require("scripts.core.enemies")
local jobs = require("scripts.job.jobs_shared").facade
local sources = require("scripts.knowledge.sources")
local handcraft = require("scripts.core.handcraft")

local M = {}

-- Below this many empty slots storage puts things away: filling up leaves them free.
M.MIN_FREE = 6

local RECIPES = 4 -- going into this many recipes, a material is one a base always needs
local DANGER = 48 -- an enemy, a nest or a worm this near: it takes what it came for and goes on (tiles)
local ALARM = 1800 -- so it does this long after it was last hit (ticks)
local SMELTING = {smelting = true}

-- What the prototypes say of `item`: `patch`, out of an ore patch; `mined`, out of one or a tree (what a ruin happens to give isn't,
-- nor what other things rot into); `raw`, a material a base always needs: mined or smelted, and used in many recipes, or mined and
-- burnt; `keep`, how many stay on it.
local known = {}
local function about(item)
  local is = known[item]
  if is then return is end
  is = {}
  local p = prototypes.item[item]
  local fuel, uses = p.fuel_value > 0, proto.recipes_using(item)
  if p.get_spoil_ticks("normal") == 0 then
    local rot = sources.spoils_into(item)[1] -- (a tree may give spoilage too)
    for _, src in ipairs(sources.of(item)) do
      is.patch = is.patch or src.resource
      is.mined = is.mined or src.resource or not rot and prototypes.entity[src.name].type == "tree"
    end
    local smelted = false
    for _, name in ipairs(proto.recipes_making(item)) do smelted = smelted or proto.crafted_by(prototypes.recipe[name], SMELTING) end
    is.raw = p.stack_size > 1 and (is.mined and fuel or (is.mined or smelted) and #uses >= RECIPES)
  end
  local stacks = 2
  if is.patch and fuel then
    stacks = 4
  elseif is.patch then
    -- (An ore only machines take is of no use in the pack.)
    local hand, by_hand = prototypes.entity.character.crafting_categories, false
    for _, name in ipairs(uses) do by_hand = by_hand or handcraft.by_hand(prototypes.recipe[name], hand) end
    if not by_hand then stacks = 0 end
  end
  is.keep = stacks * p.stack_size
  known[item] = is
  return is
end

-- (False for a fluid.)
function M.raw(item) return prototypes.item[item] ~= nil and about(item).raw or false end
-- Whether storage puts away what is past `keep`: what's mined by hand or comes out of picked-up machines.
function M.mined(item) return about(item).mined or false end
function M.keep(item) return about(item).keep end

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
