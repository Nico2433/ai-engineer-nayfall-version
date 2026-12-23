-- Shared by the tool handler files: number_arg, waiting_output, weapons, off_world, at_place (a remembered place's x, y) and the one tools table every handler file fills.
local util = require("scripts.core.util")
local copies = require("scripts.core.copy")
local locate = require("scripts.core.where")
local imports = require("scripts.knowledge.imports")
require("scripts.combat.clear")
local memory = require("scripts.crew.memory")
local goals = require("scripts.production.goals")
local M = {}
M.tools = {}

local function number_arg(args, key)
  local value = args[key]
  if type(value) ~= "number" or value ~= value then util.fail(key .. " must be a number") end
  return value
end

local OUTPUT_TYPES = {"furnace", "assembling-machine"}

-- Finished items waiting in machines' outputs near the engineer, by item: {item = {count, at = {positions}}}.
-- Small models smelt more plates while 100 sit in a furnace, so observe and craft point these out.
local function waiting_output(e, radius)
  local found = {}
  for _, entity in ipairs(e.surface.find_entities_filtered{position = e.position, radius = radius, force = e.force, type = OUTPUT_TYPES}) do
    local output = entity.get_output_inventory()
    for _, stack in ipairs(output and util.contents(output) or {}) do
      local f = found[stack.name] or {count = 0, at = {}}
      f.count = f.count + stack.count
      if #f.at < 5 then f.at[#f.at + 1] = util.pos(entity.position) end
      found[stack.name] = f
    end
  end
  return found
end

-- Guns with their loaded ammo ("pistol with 10 firearm-magazine"), or nil when unarmed.
local function weapons(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  if not (guns and ammo) then return nil end
  local out = {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local a = ammo[i]
      out[#out + 1] = guns[i].name .. (a.valid_for_read and (" with " .. a.count .. " " .. a.name) or " (no ammo)")
    end
  end
  return #out > 0 and out or nil
end

-- Machines observe lists even when they're beyond its radius (the nearest 15).
local FURTHER_RADIUS = 256
local FURTHER_TYPES = {"mining-drill", "furnace", "assembling-machine", "lab", "boiler", "generator", "offshore-pump", "container",
  "inserter", "transport-belt", "electric-pole"}

-- For an item this surface can't give but another planet does: "X can't be made on P; ask your owner to bring
-- it (found on ...)", else nil (imports.away_text around home). Only on failure paths: the checker isn't cheap.
local function off_world(rec, item, chk, count)
  local e = rec.entity
  local text
  text, chk = imports.away_text(e.force, e.surface, locate.home(rec), item, chk, count)
  return text and text .. goals.outside.far_note(rec, item), chk
end

-- A remembered place's name (memory.lua) where x, y are taken: read as them, unless given too.
local PLACED = {walk_to = true, drive = true, fortify = true, clear = true, marks = true, blueprint = true}
local function at_place(rec, args)
  if type(args.place) ~= "string" or args.x ~= nil or args.y ~= nil then return args end
  local c = copies.shallow(args)
  local p = memory.resolve_place(rec, args.place)
  c.x, c.y, c.place = p.x, p.y, nil
  return c
end

M.number_arg = number_arg
M.waiting_output = waiting_output
M.weapons = weapons
M.FURTHER_RADIUS = FURTHER_RADIUS
M.FURTHER_TYPES = FURTHER_TYPES
M.off_world = off_world
M.PLACED = PLACED
M.at_place = at_place
return M
