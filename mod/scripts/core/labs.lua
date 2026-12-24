-- Labs the force can make or has, by the packs a technology needs (split from util.lua).
local M = {}

-- The science packs in tier order, the one list of it.
M.PACKS = {"automation-science-pack", "logistic-science-pack", "military-science-pack", "chemical-science-pack",
  "production-science-pack", "utility-science-pack", "space-science-pack"}

-- Whether lab prototype `proto` takes every science pack technology `tech` needs (any lab, without a `tech`).
function M.lab_takes(proto, tech)
  local inputs = {}
  for _, name in ipairs(proto.lab_inputs or {}) do inputs[name] = true end
  for _, i in ipairs(tech and tech.research_unit_ingredients or {}) do
    if not inputs[i.name] then return false end
  end
  return true
end

-- Labs of `force` on `surface` that take `tech`'s packs, and how many labs there are at all.
function M.labs_for(force, surface, tech)
  local compatible, all = 0, 0
  for _, lab in ipairs(surface.find_entities_filtered{type = "lab", force = force}) do
    all = all + 1
    if M.lab_takes(lab.prototype, tech) then compatible = compatible + 1 end
  end
  return compatible, all
end

-- Every lab prototype name, the vanilla lab first, then by name.
local function lab_names()
  local names = {}
  for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do names[#names + 1] = name end
  table.sort(names, function(a, b) if (a == "lab") ~= (b == "lab") then return a == "lab" end return a < b end)
  return names
end

M.types = lab_names

local packs -- (from prototypes only, on first use: the same on every peer)
-- Whether some lab takes item `name` as a science pack.
function M.is_pack(name)
  if not packs then
    packs = {}
    for _, lab in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do
      for _, pack in pairs(lab.lab_inputs or {}) do packs[pack] = true end
    end
  end
  return packs[name] == true
end

-- Whether lab prototype `proto` takes item `name`.
function M.takes_item(proto, name)
  for _, input in ipairs(proto.lab_inputs or {}) do
    if input == name then return true end
  end
  return false
end

-- Whether the surface's conditions allow the building `proto`.
function M.surface_fits(surface, proto)
  local fits = true
  for _, c in ipairs(proto.surface_conditions or {}) do
    local ok, value = pcall(surface.get_property, c.property)
    if ok and value and ((c.min and value < c.min) or (c.max and value > c.max)) then fits = false end
  end
  return fits
end

-- The recipe making lab `proto` for the force, and whether the surface's conditions allow it.
local function lab_recipe(force, surface, proto)
  local item = proto.items_to_place_this and proto.items_to_place_this[1]
  local recipe = item and force.recipes[item.name]
  return recipe, M.surface_fits(surface, proto)
end

-- Every lab type the force can make on this surface now (its recipe enabled, its surface conditions met), by name with the vanilla lab first:
-- the planet's own lab (Lignumis's wood-lab) is named so nobody assumes the vanilla one. With `tech`, only the ones taking its packs.
function M.makeable_labs(force, surface, tech)
  local out = {}
  for _, name in ipairs(lab_names()) do
    local proto = prototypes.entity[name]
    local recipe, fits = lab_recipe(force, surface, proto)
    if recipe and recipe.enabled and fits and (not tech or M.lab_takes(proto, tech)) then out[#out + 1] = name end
  end
  return out
end

-- The first lab (the vanilla one, then by name) the force can make here that takes `tech`'s packs: its recipe enabled and
-- its surface conditions met. Nil and why when there's none (the packs it would need, what locks each).
function M.lab_to_make(force, surface, tech)
  local why = {}
  for _, name in ipairs(lab_names()) do
    local proto = prototypes.entity[name]
    if M.lab_takes(proto, tech) then
      local recipe, fits = lab_recipe(force, surface, proto)
      if not (recipe and recipe.enabled) then why[#why + 1] = name .. "'s recipe is locked"
      elseif not fits then why[#why + 1] = name .. " doesn't work here"
      else return name end
    end
  end
  local packs = {}
  for _, i in ipairs(tech and tech.research_unit_ingredients or {}) do packs[#packs + 1] = i.name end
  return nil, "no lab the engineer can make takes " .. (#packs > 0 and table.concat(packs, ", ") or "its packs") ..
    (#why > 0 and (" (" .. table.concat(why, "; ") .. ")") or "")
end

return M
