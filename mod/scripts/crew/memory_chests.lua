-- The standing keep-fed orders and the chests a point or place covers.
-- Part of memory (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local gui = require("scripts.ui.gui")
local words = require("scripts.words.init")
local marks = require("scripts.crew.marks")
local containers = require("scripts.core.containers")
local geometry = require("scripts.core.geometry")
local CHEST_TYPES = containers.CHEST_TYPES

local P = {}
local M, shared -- (the facade and its local helpers, set by init)

-- The standing keep-fed orders that count now (a guest's only while they may still talk to the engineer).
function P.keeping(rec)
  local out = {}
  for _, e in ipairs(shared.peek(rec) and rec.memory.entries or {}) do
    if e.keep and M.followed(rec, e) then out[#out + 1] = e end
  end
  return out
end

-- What a keep-fed order can't do (no packs, no fuel), told to the owner when it changes; nil when it can.
-- `reason`: what it is told once for, until nothing is short any more (`short`: it goes on with a part of it); false: it passes by itself.
function P.keep_note(rec, order, why, reason, short)
  local k = order.keep
  why = why and words.say(why)
  if not (why or short) then k.reason = nil end
  if k.missing == why then return end
  local told = reason == false or reason ~= nil and k.reason == reason
  k.missing, k.reason = why, why and reason or k.reason
  if why and not told then gui.log(rec.id, rec.name or "Engineer", "I can't keep the machines fed yet: " .. why) end
  shared.changed(rec)
end

-- The chests a ping/point covers, nearest first: the ones marks says "N of your chests" for; else the one exactly there (a starter chest); else a refusal.
function P.chests_at(rec, position)
  local list = marks.chests_at and marks.chests_at(rec.entity.surface, rec.entity.force, position) or {}
  return #list > 0 and list or {M.chest_at(rec, position)}
end

-- How many more chests it can remember on `surface`: MAX a planet, those of others cost none here.
function P.room(rec, surface)
  local n = M.MAX_CHESTS
  for _, c in ipairs(shared.peek(rec) and rec.memory.chests or {}) do
    if c.entity.valid and c.entity.surface == surface then n = n - 1 end
  end
  return n
end

-- Refuses a chest for which there is no room on `surface`, naming those in the way and the call that makes room.
function P.no_room(rec, surface)
  local here = {}
  for _, c in ipairs(shared.peek(rec) and rec.memory.chests or {}) do
    if c.entity.valid and c.entity.surface == surface then
      local p = util.pos(c)
      here[#here + 1] = "#" .. c.id .. " " .. c.role .. " (" .. p.x .. ", " .. p.y .. ")" .. (c.name and (" '" .. c.name .. "'") or "")
    end
  end
  util.fail("NOT remembered: I hold " .. #here .. " chests on " .. surface.name .. " already (at most " .. M.MAX_CHESTS .. " a planet): " ..
    table.concat(here, ", ") .. ". Have one forgotten (memory action=forget id=N), then call this again.")
end

-- The chest at exactly `position`, where no ping of this request is: that one is meant, not its row.
local function exact(rec, position)
  local surface = rec.entity.surface
  for _, p in ipairs(marks.current(rec.id)) do
    if p.surface == surface.name and util.distance(p, position) < 1 then return nil end
  end
  local under = surface.find_entities_filtered{area = geometry.box_around(position, 0.15), force = rec.entity.force, type = CHEST_TYPES}
  return #under == 1 and not containers.hands_off(under[1]) and under[1] or nil
end

-- Gives every chest the point covers the role, or the one it is exactly on. A name goes to the nearest only (names are unique);
-- `instead` clears the old ones once. More than there is room for (MAX a planet): the nearest go in. Returns them, and those left out.
function P.designate_at(rec, position, role, opts)
  local one = exact(rec, position)
  local out, list, left = {}, one and {one} or M.chests_at(rec, position), {}
  if not one then table.sort(list, geometry.nearer(position)) end
  M.prune(rec)
  local surface, covered = rec.entity.surface, {}
  for _, chest in ipairs(list) do covered[chest.unit_number] = true end
  local room = M.room(rec, surface)
  if opts.instead then
    for _, c in ipairs((rec.memory or {}).chests or {}) do
      if c.role == role and c.entity.valid and c.entity.surface == surface and not covered[c.entity.unit_number] then room = room + 1 end
    end
  end
  local taken = {}
  for _, chest in ipairs(list) do
    if M.role_of(rec, chest) then
      taken[#taken + 1] = chest
    elseif room > 0 then
      taken[#taken + 1], room = chest, room - 1
    else
      left[#left + 1] = chest
    end
  end
  if not taken[1] then M.no_room(rec, surface) end
  for i, chest in ipairs(taken) do
    local o = {name = i == 1 and opts.name or nil, instead = i == 1 and opts.instead, by = opts.by}
    out[i] = {entity = chest, entry = M.designate(rec, chest, role, o)}
  end
  return out, left
end

-- The chests inside a saved place (its radius; places saved before it had one use the default), nearest first.
-- (`machines`: the furnaces and assembling machines there too.)
local WITH_MACHINES = {"furnace", "assembling-machine"}
for _, kind in ipairs(CHEST_TYPES) do WITH_MACHINES[#WITH_MACHINES + 1] = kind end
function P.place_chests(rec, p, machines)
  local s = game.surfaces[p.surface]
  local out = s and s.find_entities_filtered{position = {x = p.x, y = p.y}, radius = p.radius or marks.CHEST_RADIUS, force = rec.entity.force, type = machines and WITH_MACHINES or CHEST_TYPES} or {}
  for i = #out, 1, -1 do if containers.hands_off(out[i]) then table.remove(out, i) end end
  return out
end

function P.init(facade, helpers)
  M, shared = facade, helpers
  for k, v in pairs(P) do if k ~= "init" then M[k] = v end end
end

return P
