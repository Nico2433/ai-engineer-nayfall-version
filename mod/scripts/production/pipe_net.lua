-- A force's own pipe net as a source: what its machines make and take of its fluid (from the machines and their prototypes,
-- never from how full the pipes are), and where one pipe can join it without touching anything else. Reads only.
local M = {}

-- (Spare wanted over what is added.)
M.MARGIN = 1.5

local PIPES = {pipe = true, ["pipe-to-ground"] = true}
-- (They hold the fluid and take none.)
local HOLDS = {pipe = true, ["pipe-to-ground"] = true, ["storage-tank"] = true}
local SIDES = {{0, -1}, {1, 0}, {0, 1}, {-1, 0}}

local function joules_per_unit(fluid, temperature)
  local f = prototypes.fluid[fluid]
  return f.heat_capacity * (temperature - f.default_temperature)
end

-- Units a second an energy use of `watts_per_tick` takes of `fluid` at `temperature`; nil when it can't be told.
local function burned(fluid, temperature, watts_per_tick, effectivity)
  local j = joules_per_unit(fluid, temperature)
  if j <= 0 then return nil end
  return watts_per_tick * 60 / j / (effectivity or 1)
end

-- What a machine of prototype `p` powered by `fluid` at `temperature` takes a second, running flat out; nil when `fluid` doesn't
-- power it or it can't be told.
function M.demand(p, fluid, temperature)
  local fe = p.fluid_energy_source_prototype
  if not fe then return nil end
  local filter = fe.fluid_box.filter
  if filter and filter.name ~= fluid then return nil end
  if fe.fluid_usage_per_tick > 0 and not fe.scale_fluid_usage then return fe.fluid_usage_per_tick * 60 end
  if fe.burns_fluid then return nil end
  if fe.maximum_temperature and fe.maximum_temperature > 0 then temperature = math.min(temperature, fe.maximum_temperature) end
  return burned(fluid, temperature, p.get_max_energy_usage(), fe.effectivity)
end

local function recipe_of(e)
  local r = e.get_recipe()
  if r then return r.prototype end
  if e.type ~= "furnace" then return nil end
  local last = e.previous_recipe
  return last and last.name
end

local function per_second(e, list, fluid)
  local recipe = recipe_of(e)
  if not recipe then return 0 end
  local amount = 0
  for _, x in ipairs(recipe[list]) do
    if x.type == "fluid" and x.name == fluid then
      amount = amount + (x.amount or ((x.minimum_amount or x.amount_min or 0) + (x.maximum_amount or x.amount_max or 0)) / 2) * (x.probability or 1)
    end
  end
  return amount * e.crafting_speed / recipe.energy
end

-- What entity `e`, joined to the net by fluid box `i`, adds to it (positive) or takes (negative) a second; nil when it can't be told.
local function share(e, i, fluid, temperature)
  local box = e.get_fluid_box_prototype(i)
  if box.object_name ~= "LuaFluidBoxPrototype" then box = box[1] end
  local p = e.prototype
  local fe = p.fluid_energy_source_prototype
  if fe and fe.fluid_box.index == box.index then
    local d = M.demand(p, fluid, temperature)
    return d and -d
  end
  local crafts = e.type == "assembling-machine" or e.type == "furnace" or e.type == "rocket-silo"
  if box.production_type == "output" then
    if crafts then return per_second(e, "products", fluid) * (1 + e.productivity_bonus) end
    if e.type == "boiler" then return burned(fluid, p.target_temperature, p.get_max_energy_usage()) end
    return 0
  end
  if crafts then return -per_second(e, "ingredients", fluid) end
  if e.type == "generator" then return -p.get_fluid_usage_per_tick() * 60 end
  return nil
end

-- The net of pipe `pipe`: {id, fluid, temperature, made, taken (units a second), unknown (the name of something on it whose draw
-- can't be told, a pump out of it for one)}; nil when it carries nothing now.
function M.read(pipe)
  local id = pipe.get_fluid_segment_id(1)
  local held = id and pipe.get_fluid_segment_fluid(1)
  if not held or held.amount <= 0 then return nil end
  local net = {id = id, fluid = held.name, temperature = held.temperature, made = 0, taken = 0}
  local b = pipe.get_fluid_segment_extent_bounding_box(1)
  local area = {{b.left_top.x - 3, b.left_top.y - 3}, {b.right_bottom.x + 3, b.right_bottom.y + 3}}
  for _, e in ipairs(pipe.surface.find_entities_filtered{area = area}) do
    if not HOLDS[e.type] then
      for i = 1, e.fluids_count do
        local on = false
        for _, c in ipairs(e.get_fluid_box_pipe_connections(i)) do
          local t = c.target
          if t and t.has_fluid_segment(c.target_fluidbox_index) and t.get_fluid_segment_id(c.target_fluidbox_index) == id then on = true end
        end
        -- (A pass-through box is of the segment itself.)
        if not on and e.has_fluid_segment(i) and e.get_fluid_segment_id(i) == id then on = true end
        if on then
          local x = share(e, i, net.fluid, net.temperature)
          if not x then net.unknown = e.name
          elseif x > 0 then net.made = net.made + x
          else net.taken = net.taken - x end
        end
      end
    end
  end
  return net
end

-- Whether `net` has `added` units a second to spare, with the margin.
function M.spares(net, added)
  return not net.unknown and net.made - net.taken >= added * M.MARGIN
end

-- Whether a pipe `name` can go at `p` and would join nothing but `except` (an entity, or nil).
function M.alone(surface, force, name, p, except)
  if not surface.can_place_entity{name = name, position = p, force = force, build_check_type = defines.build_check_type.manual} then return false end
  for _, t in ipairs(SIDES) do
    local q = {x = p.x + t[1], y = p.y + t[2]}
    for _, e in ipairs(surface.find_entities_filtered{area = {{q.x - 0.4, q.y - 0.4}, {q.x + 0.4, q.y + 0.4}}}) do
      if e ~= except and (e.fluids_count > 0 or PIPES[e.type]) then return false end
    end
  end
  return true
end

-- A free tile beside `pipe` where one pipe `name` joins it and nothing else: nil when there is none. Ties north, east, south, west.
function M.joint(pipe, name)
  if pipe.type ~= "pipe" then return nil end
  local surface, at = pipe.surface, pipe.position
  for _, s in ipairs(SIDES) do
    local p = {x = at.x + s[1], y = at.y + s[2]}
    if M.alone(surface, pipe.force, name, p, pipe) then return p end
  end
  return nil
end

-- `force`'s nets of `fluid` with a pipe within `radius` of `near`, each with its pipes, the nearest first.
function M.nets(surface, force, fluid, near, radius)
  local by, out = {}, {}
  local function d(p) return (p.position.x - near.x) ^ 2 + (p.position.y - near.y) ^ 2 end
  local pipes = surface.find_entities_filtered{type = {"pipe", "pipe-to-ground"}, force = force, position = near, radius = radius}
  table.sort(pipes, function(a, b)
    local da, db = d(a), d(b)
    if da ~= db then return da < db end
    return a.unit_number < b.unit_number
  end)
  for _, pipe in ipairs(pipes) do
    local id = pipe.get_fluid_segment_id(1)
    if id then
      if by[id] == nil then
        local net = M.read(pipe)
        by[id] = net and net.fluid == fluid and net or false
        if by[id] then by[id].pipes = {}; out[#out + 1] = by[id] end
      end
      if by[id] then by[id].pipes[#by[id].pipes + 1] = pipe end
    end
  end
  return out
end

return M
