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
  if action ~= "list" and action ~= "build" then util.fail("action must be list or build") end
  if args.x ~= nil or args.y ~= nil then number_arg(args, "x"); number_arg(args, "y") end
  local entries, left_out, cut = source.entries(rec)
  if action == "list" then
    local rows = {}
    for i = 1, math.min(#entries, ROWS) do rows[i] = source.row(entries[i]) end
    return {blueprints = rows, total = #entries,
      more = #entries > ROWS and (#entries - ROWS .. " more not shown: name one to build it") or nil,
      libraries_not_shared = left_out > 0 and (left_out .. " other players' libraries are not shared with you: only your owner's and those of players allowed to use you are read") or nil,
      cut = cut and "the list was cut" or nil,
      hint = #entries == 0 and "none held, none in the chests you may use, none in the game's library or your owner's: ask your owner to hand you one or put it in a chest you may use"
        or "build with name (or pick: its n)"}
  end
  local entry = source.choose(rec, entries, args)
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
  return place.build(rec, entry, at, args.direction, used)
end
