-- Factorio only counts "craft an item" research triggers (2.0 trigger technologies) for crafting
-- done by a player. The engineer is a character without one, so its hand-crafting is counted here:
-- finished crafts are what left its crafting queue (job/crafts.lua hands it over), and a trigger technology whose prerequisites are
-- done is completed once the engineer has crafted enough of the item.
local sorted = require("scripts.core.sorted")
local handcraft = require("scripts.core.handcraft")
local M = {}

local function prerequisites_done(tech)
  for _, pre in pairs(tech.prerequisites) do if not pre.researched then return false end end
  return true
end

-- Technologies by what their trigger of one kind names, sorted (several may name one thing: the order must not come from pairs):
-- from prototypes only, once per load.
local triggers_by = {}
local function triggered_by(kind, field, name)
  if not triggers_by[kind] then
    local out = {}
    for tname, t in pairs(prototypes.technology) do
      local trigger = t.research_trigger
      if trigger and trigger.type == kind then
        local wanted = type(trigger[field]) == "table" and trigger[field].name or trigger[field]
        if wanted then
          out[wanted] = out[wanted] or {}
          table.insert(out[wanted], tname)
        end
      end
    end
    for _, list in pairs(out) do table.sort(list) end
    triggers_by[kind] = out
  end
  return triggers_by[kind][name]
end

local function credit(rec, item, amount)
  local force = rec.entity.force
  storage.trigger_progress = storage.trigger_progress or {}
  for _, name in ipairs(triggered_by("craft-item", "item", item) or {}) do
    local tech = force.technologies[name]
    if tech and tech.enabled and not tech.researched then
      local trigger = tech.prototype.research_trigger
      if prerequisites_done(tech) then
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

-- Credits crafts finished since the last call; `now`: the queue as {recipe = crafts left}.
function M.update(rec, now)
  local recipes = sorted.keys(rec.queued or {})
  for _, recipe in ipairs(recipes) do
    local count = rec.queued[recipe]
    local done = count - (now[recipe] or 0)
    local proto = done > 0 and prototypes.recipe[recipe]
    if proto then
      local seen = {}
      for _, product in ipairs(proto.products) do
        if product.type == "item" and not seen[product.name] then
          seen[product.name] = true
          credit(rec, product.name, done * handcraft.makes(proto, product.name))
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
function M.built(rec, entity)
  local list = triggered_by("build-entity", "entity", entity.name)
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
function M.reset(rec, now)
  rec.queued = nil
  M.update(rec, now)
end

return M
