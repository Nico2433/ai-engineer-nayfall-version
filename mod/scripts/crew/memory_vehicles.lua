-- The vehicles it remembers: the ones somebody gave it and the one it last drove.
-- Part of memory (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local route = require("scripts.crew.vehicle_route")

local P = {}
local M, shared -- (the facade and its local helpers, set by init)

local function vehicle_entry(m, entity)
  for _, v in ipairs(m.vehicles) do
    if v.entity == entity then return v end
  end
end

local function new_vehicle(m, entity)
  local v = {id = shared.new_id(m), entity = entity, entity_name = route.name(entity), entity_type = entity.type, x = entity.position.x, y = entity.position.y}
  m.vehicles[#m.vehicles + 1] = v
  script.register_on_object_destroyed(entity)
  return v
end

-- Forgets the vehicle it only drove (at most one, it has no name): the next one takes its place.
local function drop_driven(m)
  for i = #m.vehicles, 1, -1 do
    if not m.vehicles[i].label then table.remove(m.vehicles, i) end
  end
end

-- A vehicle the owner gave the engineer, under the name they call it.
-- (`over`: it takes the place of one destroyed, so it is remembered however many there are.)
function P.set_vehicle(rec, entity, label, by, over)
  M.prune(rec)
  local m = shared.store(rec)
  local v = vehicle_entry(m, entity)
  if not v then
    if #m.vehicles >= shared.max then drop_driven(m) end
    if #m.vehicles >= shared.max and not over then util.fail("You already remember " .. #m.vehicles .. " vehicles: forget one first") end
    v = new_vehicle(m, entity)
  end
  v.label = shared.clip(label and label ~= "" and label or route.name(entity), shared.max_name)
  v.by = by
  shared.changed(rec)
  return v
end

-- The vehicles somebody gave it (they have a name; one it only drove hasn't).
function P.given(rec)
  M.prune(rec)
  local out = {}
  for _, v in ipairs(shared.peek(rec) and rec.memory.vehicles or {}) do
    if v.label then out[#out + 1] = v end
  end
  return out
end

-- The vehicle it drives now: remembered as the last one (one such, besides the owner's).
function P.drove(rec, entity)
  M.prune(rec)
  local m = shared.store(rec)
  local v = vehicle_entry(m, entity)
  if not v then
    drop_driven(m)
    if #m.vehicles >= shared.max then return end
    v = new_vehicle(m, entity)
  end
  m.last_vehicle = v.id
  shared.changed(rec)
  return v
end

local KIND_WORDS = {spidertron = "spider-vehicle", car = "car"}

-- The remembered vehicle `name` means (its label, its entity name, or its kind), the last driven first; without
-- a name, the last driven (else the only one).
function P.vehicle(rec, name)
  M.prune(rec)
  local m = shared.peek(rec)
  if not m or #m.vehicles == 0 then return nil end
  local list = {}
  for _, v in ipairs(m.vehicles) do
    if v.id == m.last_vehicle then table.insert(list, 1, v) else list[#list + 1] = v end
  end
  if not name then return (list[1].id == m.last_vehicle or #list == 1) and list[1] or nil end
  local key = shared.key_of(name)
  for _, v in ipairs(list) do
    if v.label and shared.key_of(v.label) == key then return v end
  end
  for _, v in ipairs(list) do
    if v.entity_name == key or v.entity.type == KIND_WORDS[key] then return v end
  end
end

function P.vehicle_by_id(rec, id)
  M.prune(rec)
  for _, v in ipairs(shared.peek(rec) and rec.memory.vehicles or {}) do
    if v.id == id then return v end
  end
end

-- The force's vehicle at a spot, else the one the engineer sits in or the nearest round it.
function P.vehicle_at(rec, position)
  local e = rec.entity
  if not position and e.vehicle then return e.vehicle end
  local around = position or e.position
  local best, d
  for _, v in ipairs(e.surface.find_entities_filtered{position = around, radius = position and 2.5 or 10, type = shared.types, force = e.force}) do
    local dist = util.distance(v.position, around)
    if not d or dist < d then best, d = v, dist end
  end
  if not best then util.fail("No car, tank or spidertron of yours " .. (position and ("at " .. shared.at(position)) or "close by; give x, y")) end
  return best
end

function P.init(facade, helpers_)
  M, shared = facade, helpers_
  for name, fn in pairs(P) do
    if name ~= "init" then M[name] = fn end
  end
end

return P
