-- The standing keep-fed orders and the chests a point or place covers.
-- Part of memory (facade): this file's functions are installed on the facade table by init(M, shared).

local words = require("scripts.words.init")
local util = require("scripts.core.util")
local gui = require("scripts.ui.gui")
local marks = require("scripts.crew.marks")
local containers = require("scripts.core.containers")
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
  why = why and words.say(why) -- (a reason or its sentence; kept and told as words)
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

-- Gives every chest the point covers the role. A name goes to the nearest only (names are unique); `instead` clears the old ones once.
function P.designate_at(rec, position, role, opts)
  local out, list = {}, M.chests_at(rec, position)
  -- (The limit first: all of them registered or none.)
  M.prune(rec)
  local have, fresh, replaced = #((rec.memory or {}).chests or {}), 0, 0
  local covered = {}
  for _, chest in ipairs(list) do
    covered[chest.unit_number] = true
    if not M.role_of(rec, chest) then fresh = fresh + 1 end
  end
  if opts.instead then
    for _, c in ipairs((rec.memory or {}).chests or {}) do
      if c.role == role and not (c.entity.valid and covered[c.entity.unit_number]) then replaced = replaced + 1 end
    end
  end
  if have - replaced + fresh > M.MAX_CHESTS then
    util.fail("That's " .. fresh .. " more chests and you already have " .. have .. " (at most " .. M.MAX_CHESTS .. "): forget some first")
  end
  for i, chest in ipairs(list) do
    local o = {name = i == 1 and opts.name or nil, instead = i == 1 and opts.instead, by = opts.by}
    out[i] = {entity = chest, entry = M.designate(rec, chest, role, o)}
  end
  return out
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
