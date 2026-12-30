-- The one owner of labs: which lab types the force can make, which labs stand, whose, powered or fuelled, what is in them
-- and which take a technology's packs.
local core_proto = require("scripts.core.proto")
local standing = require("scripts.core.standing")

local M = {}

-- Whether lab prototype `proto` takes every science pack technology `tech` needs (any lab, without a `tech`).
function M.lab_takes(proto, tech)
  local inputs = {}
  for _, name in ipairs(proto.lab_inputs or {}) do inputs[name] = true end
  for _, i in ipairs(tech and tech.research_unit_ingredients or {}) do
    if not inputs[i.name] then return false end
  end
  return true
end

-- The share of a pack's durability lab prototype `proto` takes for a unit of research (a biolab: half; nil: all of it).
function M.drain(proto) return (proto and proto.science_pack_drain_rate_percent or 100) / 100 end

-- The science packs `units` of research take at `amount` a unit, in labs that drain `drain` of a pack, with the force's lab
-- productivity.
function M.packs(force, units, amount, drain)
  return math.ceil(units * amount * (drain or 1) / (1 + force.laboratory_productivity_bonus) - 1e-9)
end

-- The labs of `force` standing on `surface`. Without `near`, all of them however far apart, by unit number, from the one kept look
-- at what stands (core/standing.lua: read, never written). `near` ({position, radius}): those round a point, searched for.
function M.standing(surface, force, near)
  if not near then return standing.of(surface, force, "lab") end
  return surface.find_entities_filtered{type = "lab", force = force, position = near.position, radius = near.radius}
end

-- How many of them there are.
function M.count(surface, force) return #M.standing(surface, force) end

-- The lab at `position`, anybody's, or nil.
function M.at(surface, position) return surface.find_entities_filtered{type = "lab", position = position, radius = 0.5, limit = 1}[1] end

-- Whether `lab` can work now: an electric one on a network with power, a burner one with something to burn.
function M.powered(lab)
  if core_proto.energy_kind(lab.prototype) == "electric" then
    return lab.is_connected_to_electric_network() and lab.status ~= defines.entity_status.no_power
  end
  local inv = lab.get_fuel_inventory()
  return inv ~= nil and (not inv.is_empty() or lab.burner.remaining_burning_fuel > 0)
end

-- How many of `pack` lie in `lab`.
function M.held(lab, pack)
  local inv = lab.get_inventory(defines.inventory.lab_input)
  return inv and inv.get_item_count(pack) or 0
end

-- Whether some lab of `force` on `surface` has `pack` in it.
function M.holding(surface, force, pack)
  for _, lab in ipairs(M.standing(surface, force)) do
    if M.held(lab, pack) > 0 then return true end
  end
  return false
end

-- Labs of `force` on `surface` that take `tech`'s packs, and how many labs there are at all.
function M.labs_for(force, surface, tech)
  local compatible, all = 0, 0
  for _, lab in ipairs(M.standing(surface, force)) do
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

-- A technology that can be researched as a plain table (read once: each read of a prototype's field costs), else nil.
local function research_node(t)
  if not t.enabled or t.hidden then return nil end
  local node = {units = 0, needs = {}, asks = {}}
  if not t.research_trigger then
    node.units = t.research_unit_count
    for _, i in ipairs(t.research_unit_ingredients) do node.asks[#node.asks + 1] = i.name end
  end
  for need in pairs(t.prerequisites) do node.needs[#node.needs + 1] = need end
  return node
end

-- The research units of technology `name` and of all it needs, how many technologies those are, and how many kinds of pack they ask for.
local function reach_cost(tree, name)
  local seen, stack, asked, units, count, kinds = {[name] = true}, {name}, {}, 0, 0, 0
  while #stack > 0 do
    local node = tree[table.remove(stack)]
    if node then
      count, units = count + 1, units + node.units
      for _, pack in ipairs(node.asks) do
        if not asked[pack] then asked[pack], kinds = true, kinds + 1 end
      end
      for _, need in ipairs(node.needs) do
        if not seen[need] then seen[need], stack[#stack + 1] = true, need end
      end
    end
  end
  return {units, count, kinds}
end

-- Whether `a` comes before `b`: cheaper to reach, then fewer technologies, then fewer kinds of pack.
local function cheaper(a, b)
  for i = 1, 3 do
    if a[i] ~= b[i] then return a[i] < b[i] end
  end
  return false
end

local ladder, build -- (from prototypes only: the same on every peer, however far along its build is)

-- The packs already asked for on the way to technology `name`, worked out and kept for all it needs first (a stack of its own, so
-- that a slice can stop anywhere); nil when the walk reached `stop` before this one was done.
local function asked_before(name, stop)
  local before, tree = build.before, build.tree
  local todo = {name}
  while #todo > 0 and build.walked < stop do
    local top = todo[#todo]
    local needs, waiting = tree[top] and tree[top].needs or {}, false
    for _, need in ipairs(needs) do
      if not before[need] then todo[#todo + 1], waiting = need, true end
    end
    if before[top] then
      todo[#todo] = nil
    elseif not waiting then
      local packs = {}
      for _, need in ipairs(needs) do
        for pack in pairs(before[need]) do packs[pack], build.walked = true, build.walked + 1 end
        for _, pack in ipairs(tree[need] and tree[need].asks or {}) do packs[pack] = true end
      end
      before[top], todo[#todo] = packs, nil
    end
    build.walked = build.walked + 1
  end
  return before[name]
end

-- Where technology `name` is one of the first on its branch to ask for a pack (a later one costs more than the one it needs), what it
-- costs to reach is that pack's place, unless another branch gets there cheaper. False when the walk reached `stop` first.
local function place_packs(name, stop)
  local node, cost = build.tree[name], nil
  if not (node and node.asks[1]) then return true end
  local before = asked_before(name, stop)
  if not before then return false end
  for _, pack in ipairs(node.asks) do
    if M.is_pack(pack) and not before[pack] then
      if not cost then
        cost = reach_cost(build.tree, name)
        build.walked = build.walked + cost[2] * 2
      end
      if not build.costs[pack] then build.out[#build.out + 1] = pack end
      if not build.costs[pack] or cheaper(cost, build.costs[pack]) then build.costs[pack] = cost end
    end
  end
  return true
end

local function sorted_ladder()
  local costs = build.costs
  table.sort(build.out, function(a, b)
    if cheaper(costs[a], costs[b]) then return true end
    if cheaper(costs[b], costs[a]) then return false end
    local x, y = prototypes.item[a].order, prototypes.item[b].order
    if x ~= y then return x < y end
    return a < b
  end)
  return build.out
end

-- One slice of the ladder's build (all of it without `budget`): whether it's complete. A slice reads half of `budget` technologies, or
-- walks five times `budget` entries of what it has read. (knowledge/warm.lua builds it ahead.)
function M.ladder_step(budget)
  if ladder then return true end
  if not build then
    build = {names = {}, at = 1, tree = {}, before = {}, costs = {}, out = {}, walked = 0, reading = true}
    for name in pairs(prototypes.technology) do build.names[#build.names + 1] = name end
    if budget then return false end
  end
  if build.reading then
    local last = budget and math.min(#build.names, build.at + math.ceil(budget / 2) - 1) or #build.names
    for i = build.at, last do build.tree[build.names[i]] = research_node(prototypes.technology[build.names[i]]) end
    build.at = last + 1
    if last == #build.names then build.reading, build.at = false, 1 end
    if budget then return false end
  end
  local stop = budget and build.walked + budget * 5 or math.huge
  while build.at <= #build.names and build.walked < stop do
    if not place_packs(build.names[build.at], stop) then break end
    build.at, build.walked = build.at + 1, build.walked + 1
  end
  if build.at <= #build.names then return false end
  ladder, build = sorted_ladder(), nil
  return true
end

-- The science packs the labs take and research asks for, in the order the tech tree first asks for them: the one list of it. (Not by
-- the technology that unlocks the recipe: mods have recipes open from the start that make a late pack, and labs that take ordinary
-- items. Level ones go by their items' own sort order, and by name only where that too is the same.)
function M.ladder()
  while not M.ladder_step() do end
  return ladder
end

-- Whether lab prototype `proto` takes item `name`.
function M.takes_item(proto, name)
  for _, input in ipairs(proto.lab_inputs or {}) do
    if input == name then return true end
  end
  return false
end

-- Whether the surface's conditions allow the building `proto`.
function M.surface_fits(surface, proto) return (core_proto.surface_ok(proto, surface)) end

-- (M.enabled_for is handcraft.enabled_for, set by core/handcraft.lua, which requires this file by way of util.)
-- The recipe making lab `proto` for the force, and whether the surface's conditions allow it.
local function lab_recipe(force, surface, proto)
  local item = proto.items_to_place_this and proto.items_to_place_this[1]
  local recipe = item and M.enabled_for(force, item.name)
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
-- its surface conditions met, and `rules_out(name, proto)`, when given, says nothing: else its fact for the reason. Nil and why
-- when there's none (the packs it would need, what rules each out).
function M.lab_to_make(force, surface, tech, rules_out)
  local why = {}
  for _, name in ipairs(lab_names()) do
    local proto = prototypes.entity[name]
    if M.lab_takes(proto, tech) then
      local recipe, fits = lab_recipe(force, surface, proto)
      if not (recipe and recipe.enabled) then why[#why + 1] = {name = name, locked = true}
      elseif not fits then why[#why + 1] = {name = name}
      else
        local no = rules_out and rules_out(name, proto)
        if not no then return name end
        why[#why + 1] = no
      end
    end
  end
  local packs = {}
  for _, i in ipairs(tech and tech.research_unit_ingredients or {}) do packs[#packs + 1] = i.name end
  return nil, {code = "no_lab", packs = packs, labs = why}
end

return M
