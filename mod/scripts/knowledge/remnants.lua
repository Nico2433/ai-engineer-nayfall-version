-- Remnants a character can mine by hand (Krastorio 2 makes spawners' corpses give biomass). The one answer is the
-- prototype's mineable_properties, never a name or a mod's list. No source of anything planned (knowledge/sources indexes
-- no corpse): they are gone in a few minutes.
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local M = {}

function M.minable(proto)
  local props = proto.type == "corpse" and proto.mineable_properties
  return props and props.minable or false
end

-- The items one gives.
function M.gives(proto)
  local out = {}
  for _, p in ipairs(proto.mineable_properties.products or {}) do
    if p.type == "item" then out[#out + 1] = p.name end
  end
  return out
end

-- Every minable remnant that gives an item, by name (from prototypes only, so every game in a session has the same list).
local all
function M.all()
  if not all then
    local corpses = prototypes.get_entity_filtered({{filter = "type", type = "corpse"}})
    all = {}
    for _, name in ipairs(sorted.keys(corpses)) do
      if M.minable(corpses[name]) and M.gives(corpses[name])[1] then all[#all + 1] = name end
    end
  end
  return all
end

-- Those that give `item`.
function M.giving(item)
  local out = {}
  for _, name in ipairs(M.all()) do
    for _, gives in ipairs(M.gives(prototypes.entity[name])) do
      if gives == item then out[#out + 1] = name break end
    end
  end
  return out
end

-- Those meant by words like "spawner corpse" or "Biter spawner corpses".
function M.named(words)
  local q = (words:lower():gsub("[%s_]+", "-"):gsub("s$", ""))
  local out = {}
  if not q:find("corpse", 1, true) then return out end
  for _, name in ipairs(M.all()) do
    if name == q or name:sub(-#q - 1) == "-" .. q then out[#out + 1] = name end
  end
  return out
end

-- The remnants of `names` within `radius` of `from` (none: anywhere on `surface`), nearest first. (They lie where what left
-- them stood, far from home as often as not. On a save of 8,300 chunks the whole surface by name took 10 ms, 256 tiles under 1.)
M.NEAR = 256
function M.around(surface, names, from, radius)
  local list = surface.find_entities_filtered(radius and {name = names, position = from, radius = radius} or {name = names})
  local far = {}
  for i, c in ipairs(list) do
    local p = c.position
    far[i] = {entity = c, d = geometry.distance(from, p), x = p.x, y = p.y}
  end
  table.sort(far, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    if a.x ~= b.x then return a.x < b.x end
    return a.y < b.y
  end)
  for i, c in ipairs(far) do list[i] = c.entity end
  return list
end

-- The near ones, or, with none near, all there are.
function M.nearest_first(surface, names, from)
  local near = M.around(surface, names, from, M.NEAR)
  return near[1] and near or M.around(surface, names, from)
end

-- What leaves the remnants `names` when destroyed (nests and worms; 3 at most), and after how many minutes they are gone.
local function left_by_and_minutes(names)
  local wanted, left_by, ticks = {}, {}, 0
  for _, name in ipairs(names) do
    wanted[name] = true
    -- (A corpse's time_to_live comes scaled by its dying_speed: 18000 ticks at 0.015 read 270, measured.)
    local proto = prototypes.entity[name]
    ticks = math.max(ticks, proto.time_to_live / (proto.dying_speed or 1))
  end
  local foes = prototypes.get_entity_filtered({{filter = "type", type = {"unit-spawner", "turret"}}})
  for _, name in ipairs(sorted.keys(foes)) do
    for corpse in pairs(foes[name].corpses or {}) do
      if wanted[corpse] and #left_by < 3 then left_by[#left_by + 1] = name break end
    end
  end
  return left_by, math.floor(ticks / 3600 + 0.5)
end

-- The reasons: there are none of `names`; that was all of them.
-- (Nothing taken: what leaves them isn't named. With many mods the first of `names` are things the player has never seen.)
function M.none(names)
  local _, minutes = left_by_and_minutes(names)
  return {code = "remnants_none", minutes = minutes}
end

function M.over(names)
  local left_by, minutes = left_by_and_minutes(names)
  return {code = "remnants_over", left_by = left_by, minutes = minutes}
end

return M
