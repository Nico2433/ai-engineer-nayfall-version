-- Part of tools: `blueprint` (list what the engineer can build from, build one: its ghosts are placed like a player pastes it, then the
-- `ghosts` job builds exactly those). The sources, the picking and the placing are job/blueprint_source.lua and job/blueprint_place.lua.
local common = require("scripts.tool.tools_common")
local util = require("scripts.core.util")
local marks = require("scripts.crew.marks")
local source = require("scripts.job.blueprint_source")
local place = require("scripts.job.blueprint_place")
local tools, number_arg = common.tools, common.number_arg

local ROWS = 25 -- entries a list shows

tools.blueprint = function(rec, args)
  -- (No action: building when anything says what or where, else the list.)
  local action = args.action or (next(args) ~= nil and "build" or "list")
  if action ~= "list" and action ~= "build" and action ~= "ghost" then util.fail("action must be list, build or ghost") end
  if args.x ~= nil or args.y ~= nil then number_arg(args, "x"); number_arg(args, "y") end
  if action == "ghost" then
    if type(args.name) ~= "string" or args.x == nil or args.y == nil then util.fail("ghost needs name (the building), x and y") end
    local ghost, why = place.ghost(rec, args.name, {x = tonumber(args.x), y = tonumber(args.y)}, args.direction)
    if not ghost then util.fail("The " .. args.name .. " " .. why .. ". Nothing was placed") end
    return {ghost = args.name, at = {x = ghost.position.x, y = ghost.position.y}, direction = args.direction,
      robots = place.robots_cover(rec, {ghost}) or nil,
      note = "Only the ghost is placed: construction robots build it, or call build_ghosts at the spot to build it by hand."}
  end
  local entries, view, note, cut = source.entries(rec)
  local listed = rec.blueprint_view
  -- (Whose libraries the numbers last shown belong to: a list, or the candidates of an ambiguous name. A pick shows none: refused, the
  -- list it came from still counts once its reader is back.)
  if args.pick == nil then rec.blueprint_view = view end
  if action == "list" then
    local rows = {}
    for i = 1, math.min(#entries, ROWS) do rows[i] = source.row(entries[i]) end
    return {blueprints = rows, total = #entries,
      more = #entries > ROWS and (#entries - ROWS .. " more not shown: name one to build it") or nil,
      reading = view, libraries = note,
      cut = cut and "the list was cut" or nil,
      hint = #entries == 0 and "none held, none in the chests you may use, none in the libraries I read: ask for one to be handed to me or put in a chest I may use"
        or "build with name (or pick: its n)"}
  end
  local entry = source.choose(rec, entries, args, listed, view)
  local x, y = tonumber(args.x), tonumber(args.y)
  local at = args.x ~= nil and {x = x, y = y} or nil
  local used
  if not at then
    local e = rec.entity
    for _, p in ipairs(marks.current(rec.id)) do
      if p.surface == e.surface.name then at, used = {x = p.x, y = p.y}, "your owner's ping" break end
    end
    if not at then at, used = {x = e.position.x, y = e.position.y}, "where you stand" end
  end
  return place.build(rec, entry, at, args.direction, used, args.ghosts or (args.by_hand and false or nil))
end
