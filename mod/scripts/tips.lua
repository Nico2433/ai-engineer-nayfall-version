-- The game's Tips and Tricks that belong to a planet, from the copy data-final-fixes.lua makes
-- (prototypes.mod_data["ai-engineer-tips"]). Prototype-only: the tables built here are the same in every
-- game with the same mods, so the module cache is safe (no storage).
local M = {}

local all      -- tip name -> the copied tip
local unlocks  -- technology name -> {planet name = true} it unlocks (unlock-space-location)

local function load()
  if all then return end
  local md = prototypes.mod_data["ai-engineer-tips"]
  all = md and md.data or {}
  unlocks = {}
  for name, tech in pairs(prototypes.technology) do
    for _, effect in pairs(tech.effects or {}) do
      if effect.type == "unlock-space-location" and effect.space_location then
        unlocks[name] = unlocks[name] or {}
        unlocks[name][effect.space_location] = true
      end
    end
  end
end

-- Whether the tip itself points at the planet (dependencies aside).
local function own(tip, planet)
  for _, t in ipairs(tip.trigger or {}) do
    if t.type == "change-surface" and t.surface == planet then return true end
    if t.type == "research" and t.technology and unlocks[t.technology] and unlocks[t.technology][planet] then return true end
  end
  if tip.tag and tip.tag:find("[planet=" .. planet .. "]", 1, true) then return true end
  return tip.planet == planet
end

-- The ids of the tips for the surface's planet (none without a planet), in the tips window's order:
-- category order, then the tip's order, then its name.
function M.for_surface(surface)
  local planet = surface and surface.valid and surface.planet and surface.planet.name
  if not planet then return {} end
  load()
  local found = {}
  for name, tip in pairs(all) do if own(tip, planet) then found[name] = true end end
  -- Tips depending on one that belongs, transitively.
  local grew = true
  while grew do
    grew = false
    for name, tip in pairs(all) do
      if not found[name] then
        for _, dep in ipairs(tip.dependencies or {}) do
          if found[dep] then found[name] = true; grew = true; break end
        end
      end
    end
  end
  local ids = {}
  for name in pairs(found) do ids[#ids + 1] = name end
  table.sort(ids, function(a, b)
    local x, y = all[a], all[b]
    local cx, cy = x.category_order or "", y.category_order or ""
    if cx ~= cy then return cx < cy end
    if x.order ~= y.order then return x.order < y.order end
    return a < b
  end)
  return ids
end

function M.get(name)
  load()
  return all[name]
end

-- A LocalisedString that translates to "" when its key is missing (not "Unknown key").
local function or_empty(ls) return {"?", ls, ""} end

-- The tip's title and body as LocalisedStrings (its own, else the default keys).
function M.text(name)
  local tip = M.get(name) or {}
  return or_empty(tip.localised_name or {"tips-and-tricks-item-name." .. name}),
    or_empty(tip.localised_description or {"tips-and-tricks-item-description." .. name})
end

-- Folds a list of LocalisedString parts into one, at most 19 parameters per level (the game allows 20).
function M.join(parts)
  if #parts == 0 then return "" end
  while #parts > 19 do
    local level = {}
    for i = 1, #parts, 19 do
      local node = {""}
      for j = i, math.min(i + 18, #parts) do node[#node + 1] = parts[j] end
      level[#level + 1] = node
    end
    parts = level
  end
  local root = {""}
  for _, p in ipairs(parts) do root[#root + 1] = p end
  return root
end

-- The tips' texts for rcon.print (translated only when printed directly): title \x1f body, tips separated by \x1e.
-- `own`: id -> {title, text} in plain text (compat packs' tips), used instead of the game's for those ids.
function M.localised(ids, own)
  local parts = {}
  for i, name in ipairs(ids) do
    local title, body
    if own and own[name] then title, body = own[name].title, own[name].text else title, body = M.text(name) end
    if i > 1 then parts[#parts + 1] = "\x1e" end
    parts[#parts + 1] = {"", title, "\x1f", body}
  end
  return M.join(parts)
end

return M
