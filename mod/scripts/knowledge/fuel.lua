-- What burns on a world: the fuel carried to burner machines there, from the map, the prototypes and what can be got. A fact about
-- the world, so it reads nothing of the goals.
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local sorted = require("scripts.core.sorted")
local core_proto = require("scripts.core.proto")
local util = require("scripts.core.util")

local M = {}

-- Whether coal is a fuel at all in what the engineer's first machines are (a mod may take it out of them).
function M.coal_burns()
  if not prototypes.item.coal then return false end
  for _, name in ipairs({"stone-furnace", "burner-mining-drill", "boiler"}) do
    local proto = prototypes.entity[name]
    local burner = proto and reach.burner(proto)
    if burner and not reach.burns(burner, "coal") then return false end
  end
  return true
end

-- The fuel the engineer carries to burner machines on `surface`: coal where it burns and is there, else the
-- richest fuel found around the start (Lignumis: peat), else the best a stone furnace (or the first burner
-- furnace by name) can get there now (Fulgora Extended: solid fuel from ruins). Kept per surface (below);
-- while nothing is found it's "coal" (fuel_for keeps its answer 30 s).
local function furnace_fuel(surface, force)
  local proto = prototypes.entity["stone-furnace"]
  if not (proto and reach.burner(proto)) then
    proto = nil
    for name, p in pairs(prototypes.get_entity_filtered({{filter = "type", type = "furnace"}})) do
      if reach.burner(p) and (not proto or name < proto.name) then proto = p end
    end
  end
  return proto and reach.fuel_for(proto, surface, force)
end

-- The stand-in while no fuel is found: coal, or where coal is none, the first that burns in a furnace.
local function stand_in()
  if M.coal_burns() then return "coal" end
  local proto = prototypes.entity["stone-furnace"]
  local burner = proto and reach.burner(proto)
  for _, f in ipairs(reach.fuels()) do
    if burner and reach.burns(burner, f.name) then return f.name end
  end
  -- (A name this game has: callers count it in inventories, which raises on an unknown one.)
  return prototypes.item.coal and "coal" or sorted.keys(prototypes.get_item_filtered{{filter = "fuel"}})[1]
end

-- (The answer is kept a while, so the searches don't run on every refuel, and never for good: what gave the fuel runs out, on any
-- map (Obsidiax: the rocks of its first visit gave the only coal; kept for good, the engineer waited for it for ever). One found
-- the dear way, among all that can be made (furnace_fuel: tens of ms in a big pack), is kept longer. `none`: nothing to burn was
-- found, and `fuel` only stands in. A plain string is what older versions kept: asked again.)
local KEEP_TICKS, DEAR_TICKS = 1800, 18000

-- By surface and team: the spawn it is looked for from and the recipes it burns in are the team's.
local function key_of(surface, force) return surface.name .. "|" .. force.index end

function M.fuel_item(surface, force)
  storage.fuel_items = storage.fuel_items or {}
  local key = key_of(surface, force)
  local cached = storage.fuel_items[key]
  if type(cached) == "table" and game.tick < cached.till then return cached.fuel end
  local home = force.get_spawn_position(surface)
  local fuel, keep = nil, KEEP_TICKS
  if M.coal_burns() and sources.there(force, surface, "coal", home) then
    fuel = "coal"
  else
    fuel = sources.start_fuel(force, surface, home)
    if not fuel then
      fuel = furnace_fuel(surface, force)
      if fuel then keep = DEAR_TICKS end
    end
  end
  local none = not fuel or nil
  fuel = fuel or stand_in()
  storage.fuel_items[key] = {fuel = fuel, till = game.tick + keep, none = none}
  return fuel
end

-- Where nothing to burn is to be had on the world, what `e` holds that burns in a furnace is what there is (`n` of one, else
-- whatever it holds). Nil: the world has a fuel, or it holds nothing that burns.
function M.instead(e, n)
  M.fuel_item(e.surface, e.force)
  if not storage.fuel_items[key_of(e.surface, e.force)].none then return nil end
  local proto = prototypes.entity["stone-furnace"]
  local burner = proto and reach.burner(proto)
  if not (burner and burner.fuel_categories) then return nil end
  local enough = {}
  for _, s in ipairs(e.get_main_inventory().get_contents()) do
    if e.get_item_count(s.name) >= n then enough[#enough + 1] = s.name end
  end
  return core_proto.best_fuel(enough, burner.fuel_categories) or reach.held_fuel(burner, e)
end

-- The fuel `e` works with here when it takes `n` of one: the world's own, but while it hasn't that many of it and holds as much coal, the
-- coal (a map may have none and somebody have brought it): wood was chopped with two hundred of it in the pack. `coal_there()`, when
-- given: the coal its chests hold, which is coal to be had as well. Where nothing to burn is to be had at all, what `e` holds that
-- burns (M.instead).
function M.work_fuel(e, n, coal_there)
  local fuel = M.fuel_item(e.surface, e.force)
  if e.get_item_count(fuel) >= n then return fuel end
  if fuel ~= "coal" and M.coal_burns() and (util.held(e, "coal") >= n or coal_there and coal_there() >= n) then return "coal" end
  return M.instead(e, n) or fuel
end

return M
