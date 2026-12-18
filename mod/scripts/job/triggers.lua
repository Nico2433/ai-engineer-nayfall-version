-- Factorio only counts "craft an item" research triggers (2.0 trigger technologies) for crafting
-- done by a player. The engineer is a character without one, so its hand-crafting is counted here:
-- finished crafts are read off its crafting queue, and a trigger technology whose prerequisites are
-- done is completed once the engineer has crafted enough of the item.
local M = {}

-- Queued crafts per recipe. Intermediates are their own entries; an entry's count drops as crafts finish.
local function queued(e)
  local counts = {}
  if e.crafting_queue_size > 0 then
    for _, item in ipairs(e.crafting_queue) do counts[item.recipe] = (counts[item.recipe] or 0) + item.count end
  end
  return counts
end

-- How many of `item` a craft of `recipe` (a prototype or LuaRecipe) makes, on average: the one count both the
-- credit below and unlock.lua's crafting use.
function M.makes(recipe, item)
  local n = 0
  for _, p in ipairs(recipe.products) do
    if p.name == item then n = n + (p.amount or ((p.amount_min or 1) + (p.amount_max or 1)) / 2) * (p.probability or 1) end
  end
  return n
end

local function prerequisites_done(tech)
  for _, pre in pairs(tech.prerequisites) do if not pre.researched then return false end end
  return true
end

local function credit(rec, item, amount)
  local force = rec.entity.force
  storage.trigger_progress = storage.trigger_progress or {}
  local names = {}
  for name in pairs(force.technologies) do names[#names + 1] = name end
  table.sort(names) -- several technologies may name one item: the order must not come from pairs
  for _, name in ipairs(names) do
    local tech = force.technologies[name]
    local trigger = tech.prototype.research_trigger
    if trigger and trigger.type == "craft-item" and tech.enabled and not tech.researched then
      local wanted = type(trigger.item) == "table" and trigger.item.name or trigger.item
      if wanted == item and prerequisites_done(tech) then
        local key = force.name .. "/" .. name
        local progress = (storage.trigger_progress[key] or 0) + amount
        if progress >= (trigger.count or 1) then
          storage.trigger_progress[key] = nil
          tech.researched = true
          force.print({"", "[technology=" .. name .. "] researched: ", rec.name, " crafted ", item, "."})
          rec.unlocked = rec.unlocked or {}
          rec.unlocked[#rec.unlocked + 1] = name
        else
          storage.trigger_progress[key] = progress
        end
      end
    end
  end
end

-- Credits crafts finished since the last call. Call before and after changing the queue by script.
function M.update(rec)
  local now = queued(rec.entity)
  local recipes = {}
  for recipe in pairs(rec.queued or {}) do recipes[#recipes + 1] = recipe end
  table.sort(recipes)
  for _, recipe in ipairs(recipes) do
    local count = rec.queued[recipe]
    local done = count - (now[recipe] or 0)
    local proto = done > 0 and prototypes.recipe[recipe]
    if proto then
      local seen = {}
      for _, product in ipairs(proto.products) do
        if product.type == "item" and not seen[product.name] then
          seen[product.name] = true
          credit(rec, product.name, done * M.makes(proto, product.name))
        end
      end
    end
  end
  rec.queued = next(now) and now or nil
end

-- Completed crafts credited so far toward `tech`'s craft trigger (cleared once it's researched).
function M.progress(force, tech_name)
  return (storage.trigger_progress or {})[force.name .. "/" .. tech_name] or 0
end

-- The game doesn't count a building placed by script (create_entity, raise_built too: probed on 2.1 with an
-- offshore pump for oil-processing) toward "build an entity" triggers, so the engineer's placements are
-- credited here: every ready trigger technology naming `entity` is researched. (Mining needs no help: the
-- character mines the way a player does, and the game credits mine triggers itself; crediting those here too
-- would only repeat it.)
-- Build-entity trigger technologies by the entity they name, sorted: from prototypes only, once per load.
local building
local function build_triggers()
  if building then return building end
  building = {}
  for name, t in pairs(prototypes.technology) do
    local trigger = t.research_trigger
    if trigger and trigger.type == "build-entity" then
      local wanted = type(trigger.entity) == "table" and trigger.entity.name or trigger.entity
      if wanted then
        building[wanted] = building[wanted] or {}
        table.insert(building[wanted], name)
      end
    end
  end
  for _, list in pairs(building) do table.sort(list) end
  return building
end

function M.built(rec, entity)
  local list = build_triggers()[entity.name]
  if not list then return end
  local force = rec.entity.force
  for _, name in ipairs(list) do
    local tech = force.technologies[name]
    if tech and tech.enabled and not tech.researched and prerequisites_done(tech) then
      tech.researched = true
      force.print({"", "[technology=" .. name .. "] researched: ", rec.name, " built ", entity.name, "."})
      rec.unlocked = rec.unlocked or {}
      rec.unlocked[#rec.unlocked + 1] = name
    end
  end
end

-- Forget the snapshot after crafts were cancelled, so they aren't counted as finished.
function M.reset(rec)
  rec.queued = nil
  M.update(rec)
end

return M
