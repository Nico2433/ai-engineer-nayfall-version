-- What the engineer's world offers, read from the loaded game (any mods) rather than assumed from vanilla:
-- raw sources near the start, fuels, the machines it can build now, what it can hand-craft, the research it
-- can do next, and whether keep-busy's vanilla build order fits. Worked out on request (`/ai world`, the
-- `world` op): it walks every recipe and technology, so it isn't for hot paths.
local util = require("scripts.util")
local plan = require("scripts.plan")
local M = {}

local SCAN = 192 -- tiles around the start scanned for resources, trees and water

-- A prototype field that may not exist for this prototype type (the API raises instead of returning nil).
local function get(object, key)
  local ok, value = pcall(function() return object[key] end)
  if ok then return value end
end

local function sorted_keys(t)
  local out = {}
  for k in pairs(t) do out[#out + 1] = k end
  table.sort(out)
  return out
end

-- Whether the force has a recipe for `item` enabled right now.
local function obtainable(ctx, item)
  for _, recipe in ipairs(ctx.index[item] or {}) do
    local r = ctx.force.recipes[recipe.name]
    if r and r.enabled then return true end
  end
  return false
end

local function energy_kind(proto)
  if get(proto, "burner_prototype") then return "burner" end
  if get(proto, "electric_energy_source_prototype") then return "electric" end
  if get(proto, "heat_energy_source_prototype") then return "heat" end
  if get(proto, "fluid_energy_source_prototype") then return "fluid" end
  return "none"
end

-- Raw sources around `center`: resource patches by what they give, trees, fish and water.
local function sources(surface, center)
  local area = {{center.x - SCAN, center.y - SCAN}, {center.x + SCAN, center.y + SCAN}}
  local out = {}
  for _, e in ipairs(surface.find_entities_filtered{area = area, type = "resource"}) do
    local s = out[e.name]
    if not s then
      local props = e.prototype.mineable_properties
      local drops = {}
      for _, p in ipairs(props and props.products or {}) do drops[#drops + 1] = p.name end
      s = {tiles = 0, gives = drops, category = e.prototype.resource_category,
        needs_fluid = props and props.required_fluid or nil, nearest = nil, d = math.huge}
      out[e.name] = s
    end
    s.tiles = s.tiles + 1
    local d = util.distance(e.position, center)
    if d < s.d then s.d, s.nearest = d, util.pos(e.position) end
  end
  for _, s in pairs(out) do s.d = nil end
  local trees = surface.count_entities_filtered{area = area, type = "tree"}
  local fish = surface.count_entities_filtered{area = area, type = "fish"}
  local water = surface.count_tiles_filtered{area = area, collision_mask = "water_tile", limit = 1} > 0
  return out, trees, fish, water
end

-- Every machine the force can build now (its item's recipe is enabled), by what it does.
local function machines(ctx)
  local out = {miners = {}, furnaces = {}, assemblers = {}, labs = {}, power = {}}
  for name, item in pairs(prototypes.item) do
    local entity = item.place_result
    if entity and not item.hidden and obtainable(ctx, name) then
      local t, energy = entity.type, energy_kind(entity)
      if t == "mining-drill" then
        out.miners[#out.miners + 1] = {name = entity.name, energy = energy, mines = sorted_keys(entity.resource_categories or {})}
      elseif t == "furnace" then
        out.furnaces[#out.furnaces + 1] = {name = entity.name, energy = energy, crafts = sorted_keys(entity.crafting_categories or {})}
      elseif t == "assembling-machine" then
        out.assemblers[#out.assemblers + 1] = {name = entity.name, energy = energy, crafts = sorted_keys(entity.crafting_categories or {})}
      elseif t == "lab" then
        out.labs[#out.labs + 1] = {name = entity.name, energy = energy, takes = get(entity, "lab_inputs")}
      elseif t == "boiler" or t == "generator" or t == "burner-generator" or t == "solar-panel" or t == "offshore-pump" then
        out.power[#out.power + 1] = {name = entity.name, type = t}
      end
    end
  end
  for kind, list in pairs(out) do
    table.sort(list, function(a, b) return a.name < b.name end)
    if #list == 0 then out[kind] = nil end -- an empty Lua table would be {} in JSON
  end
  return out
end

-- Fuels the engineer can get at the start: what the nearby sources, trees and hand-crafting give that burns.
local function fuels(ctx, raw, trees)
  local candidates = {}
  for _, s in pairs(raw) do for _, item in ipairs(s.gives) do candidates[item] = "mined" end end
  if trees > 0 then candidates.wood = candidates.wood or "trees" end
  local out = {}
  for item, from in pairs(candidates) do
    local proto = prototypes.item[item]
    if proto and (proto.fuel_value or 0) > 0 then
      out[#out + 1] = {name = item, from = from, category = get(proto, "fuel_category"), mj = math.floor(proto.fuel_value / 1e5) / 10}
    end
  end
  table.sort(out, function(a, b) return a.mj > b.mj end)
  return #out > 0 and out or nil
end

-- Research the force can start now: trigger technologies (by doing) and lab ones (with their packs).
local function frontier(force)
  local by_doing, in_labs, packs = {}, {}, {}
  for name, tech in pairs(force.technologies) do
    if tech.enabled and not tech.researched then
      local ready = true
      for _, pre in pairs(tech.prerequisites) do if not pre.researched then ready = false; break end end
      if ready then
        local trigger = tech.prototype.research_trigger
        if trigger then
          by_doing[#by_doing + 1] = name .. ": " .. plan.trigger_text(trigger)
        else
          in_labs[#in_labs + 1] = name
          for _, i in ipairs(tech.research_unit_ingredients) do packs[i.name] = true end
        end
      end
    end
  end
  table.sort(by_doing)
  table.sort(in_labs)
  return by_doing, in_labs, sorted_keys(packs)
end

-- Whether keep-busy's build order (written for vanilla) can run here, and if not, what's missing.
local VANILLA = {resources = {"iron-ore", "copper-ore", "coal", "stone"}, items = {"burner-mining-drill", "stone-furnace"}}
local function vanilla_fits(ctx, raw)
  local missing = {}
  for _, r in ipairs(VANILLA.resources) do if not raw[r] then missing[#missing + 1] = r .. " near the start" end end
  for _, item in ipairs(VANILLA.items) do
    if not prototypes.item[item] then missing[#missing + 1] = item .. " (no such item)"
    elseif not obtainable(ctx, item) then missing[#missing + 1] = item .. " (not craftable yet)" end
  end
  return #missing == 0, #missing > 0 and missing or nil
end

-- The profile of `surface` for `force`, around `center` (the engineer, or the force's spawn).
function M.profile(force, surface, center)
  local ctx = plan.context(force)
  local raw, trees, fish, water = sources(surface, center)
  local hand = {}
  local character = prototypes.entity.character
  local can_craft = character and character.crafting_categories or {}
  for name, r in pairs(force.recipes) do
    if r.enabled and not r.hidden and util.crafted_by(r, can_craft) then hand[#hand + 1] = name end
  end
  table.sort(hand)
  local by_doing, in_labs, packs = frontier(force)
  local fits, missing = vanilla_fits(ctx, raw)
  return {
    surface = surface.name,
    planet = surface.planet and surface.planet.name or nil,
    resources = next(raw) and raw or nil,
    trees = trees,
    fish = fish,
    water = water,
    fuels = fuels(ctx, raw, trees),
    machines = machines(ctx),
    hand_craftable = #hand,
    hand_craftable_examples = {table.unpack(hand, 1, math.min(#hand, 25))},
    research_by_doing = #by_doing > 0 and by_doing or nil,
    research_in_labs = #in_labs > 0 and in_labs or nil,
    science_packs_needed = #packs > 0 and packs or nil,
    vanilla_build_order = fits,
    vanilla_missing = missing,
  }
end

-- One compact line for the AI when the world isn't vanilla's: what's here, and that vanilla advice doesn't apply.
-- Nil on a vanilla start (its prompt's tips already fit, and every token is resent with each request).
function M.brief(p)
  if p.vanilla_build_order then return nil end
  local here, absent = {}, {}
  local gives = {}
  for name, s in pairs(p.resources or {}) do
    here[#here + 1] = name .. (s.category ~= "basic-solid" and (" (" .. s.category .. ", not burner drills)") or "")
    for _, item in ipairs(s.gives) do gives[item] = true end
  end
  table.sort(here)
  for _, ore in ipairs({"iron-ore", "copper-ore", "coal"}) do
    if not gives[ore] then absent[#absent + 1] = ore:gsub("%-ore$", "") end
  end
  local fuel = {}
  for _, f in ipairs(p.fuels or {}) do fuel[#fuel + 1] = f.name end
  return "This world (" .. (p.planet or p.surface) .. ") isn't the standard start: near the start there's " ..
    (#here > 0 and table.concat(here, ", ") or "no resource patch") .. (p.trees > 0 and ", trees" or "") ..
    "; fuel is " .. (#fuel > 0 and table.concat(fuel, " or ") or "scarce") ..
    (#absent > 0 and ("; there is no " .. table.concat(absent, ", ") .. " here at all (not further away either: this world doesn't make it), so the usual advice about them doesn't apply") or "") ..
    ". Research next by doing: " .. (p.research_by_doing and table.concat(p.research_by_doing, "; ") or "none") ..
    ". Use plan and the goal tool's reasons rather than standard-game habits."
end

-- A few lines for the chat window.
function M.summary(p)
  local res = {}
  for name, s in pairs(p.resources or {}) do res[#res + 1] = name .. " (" .. s.tiles .. ")" end
  table.sort(res)
  local function names(list)
    local out = {}
    for _, m in ipairs(list) do out[#out + 1] = m.name .. (m.energy and (" [" .. m.energy .. "]") or "") end
    return #out > 0 and table.concat(out, ", ") or "none yet"
  end
  local fuel = {}
  for _, f in ipairs(p.fuels or {}) do fuel[#fuel + 1] = f.name .. " " .. f.mj .. " MJ" end
  return table.concat({
    "World: " .. p.surface .. (p.planet and p.planet ~= p.surface and (" (" .. p.planet .. ")") or ""),
    "Near the start: " .. (#res > 0 and table.concat(res, ", ") or "no resource patches") .. "; " .. p.trees .. " trees, " ..
      p.fish .. " fish" .. (p.water and ", water" or ", no water"),
    "Fuels: " .. (#fuel > 0 and table.concat(fuel, ", ") or "none found"),
    "Can build: miners " .. names(p.machines.miners or {}) .. "; furnaces " .. names(p.machines.furnaces or {}) ..
      "; assemblers " .. names(p.machines.assemblers or {}) .. "; labs " .. names(p.machines.labs or {}),
    "Hand-craftable recipes: " .. p.hand_craftable,
    "Research by doing: " .. (p.research_by_doing and table.concat(p.research_by_doing, "; ") or "none"),
    "Research in labs: " .. (p.research_in_labs and (#p.research_in_labs .. " ready, with " .. table.concat(p.science_packs_needed, ", ")) or "none ready"),
    "Vanilla build order: " .. (p.vanilla_build_order and "fits" or ("doesn't fit (" .. table.concat(p.vanilla_missing, "; ") .. ")")),
  }, "\n")
end

return M
