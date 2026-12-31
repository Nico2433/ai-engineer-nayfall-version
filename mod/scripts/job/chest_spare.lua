-- What a source chest has to spare of an item for a build: not what a machine fed from it needs (given chests), nor what another
-- engineer left there to get back or is on its way to take. Read from the world, the others' records and jobs each time: nothing is kept.
local containers = require("scripts.core.containers")
local util = require("scripts.core.util")
local group = require("scripts.core.group")
local core_proto = require("scripts.core.proto")
local feeders = require("scripts.core.feeders")
local geometry = require("scripts.core.geometry")
local left_pack = require("scripts.crew.left_pack")
local base_supply = require("scripts.job.base_supply")

local M = {}

-- Whether `m`, fed from a chest, needs `item`; nil when that can't be told (a belt, a machine with no recipe yet, anything else).
local function needs(m, item)
  local proto, t = prototypes.item[item], m.type
  if containers.is_chest(t) then return false end
  local burner = m.burner
  if burner and core_proto.burns(proto, burner.fuel_categories) then return true end
  if t == "assembling-machine" or t == "furnace" or t == "rocket-silo" then
    local r = group.recipe_of(m)
    if not r then return nil end
    for _, i in ipairs(r.ingredients) do
      if i.name == item then return true end
    end
    return false
  end
  if t == "lab" then
    for _, name in ipairs(m.prototype.lab_inputs) do
      if name == item then return true end
    end
    return false
  end
  if t == "ammo-turret" then return proto.type == "ammo" end
  -- (These take nothing but their fuel.)
  if t == "boiler" or t == "reactor" or t == "burner-generator" or t == "inserter" or t == "mining-drill" then return false end
  return nil
end

-- What inserters and loaders take out of `chest` into: the machines (and belts) fed, `loader` set for a loader.
local function fed_by(chest)
  local arms, loaders = feeders.taking(chest)
  local out = {loader = #loaders > 0}
  for _, x in ipairs(arms) do
    for _, to in ipairs(feeders.into(x)) do out[#out + 1] = to end
  end
  return out
end

-- A take that left `chest` none of `item` leaves a machine it is kept for without: named in `into`, by the machine's unit (a chest may
-- keep two things for two machines).
function M.emptied(into, chest, item, quality)
  if not (into and chest and chest.valid and containers.is_chest(chest.type))
      or chest.get_item_count(quality and {name = item, quality = quality} or item) > 0 then return end
  for _, m in ipairs(fed_by(chest)) do
    if m.valid and needs(m, item) then
      into[m.unit_number] = "the " .. m.name .. " at " .. geometry.short_text(m.position)
      return
    end
  end
end

-- How many of `item` other engineers' running steps are still to take from `chest`.
local function promised(rec, chest, item)
  local n, at = 0, chest.position
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    local job = other ~= rec and other.job
    if job and job.steps and other.entity and other.entity.valid and other.entity.surface == chest.surface then
      for i = math.max(job.current and job.index or job.index + 1, 1), #job.steps do
        local step = job.steps[i]
        if step.action == "take" and step.item == item and step.x == at.x and step.y == at.y then n = n + (step.count or 0) end
      end
    end
  end
  return n
end

-- What a given chest keeps of `item` for what it feeds: "all" of the ammo or fuel an arm brings from it to a turret or a burner, true
-- (its share, base_supply.share) for another machine that needs it. A `part` (on the build's own list: the chest was given for it) is
-- kept only for such a machine; what parts are made of keeps "all" for what can't be told too (a belt): the share is for a machine.
local function kept(fed, item, part, feeds)
  local unsure, known, proto = fed.loader, false, prototypes.item[item]
  for _, m in ipairs(fed) do
    if m.valid and not (feeds and feeds[m.unit_number]) then
      local need = needs(m, item)
      if need and (m.type == "ammo-turret" or m.burner and core_proto.burns(proto, m.burner.fuel_categories)) then return "all" end
      known, unsure = known or need, unsure or need == nil
    end
  end
  if known then return true end
  return unsure and not part and "all"
end

-- The most to take of `item` from `chest` when beside it for something it needs (job/working_stock.lua): half of what it has to
-- spare, the share of a machine it feeds aside.
function M.half(rec, chest, item)
  return math.floor(M.counter(rec)(chest, item, true) / 2)
end

-- A counter for one decision: (chest, item, given, part, quality) -> how many it has to spare. What a chest feeds is looked up once.
-- `feeds`: the machines, by unit, the taking is for: nothing is kept for them.
function M.counter(rec, feeds)
  local fed = {}
  return function(chest, item, given, part, quality)
    local n = chest.get_item_count(quality and {name = item, quality = quality} or item)
    if n <= 0 then return 0 end
    local stays = 0
    if given then
      local unit = chest.unit_number
      fed[unit] = fed[unit] or fed_by(chest)
      local k = kept(fed[unit], item, part, feeds)
      if k == "all" then return 0 end
      if k then stays = base_supply.share(chest, item, quality, n) end
    end
    return math.max(0, n - stays - promised(rec, chest, item) - left_pack.others(rec, chest, item))
  end
end

return M
