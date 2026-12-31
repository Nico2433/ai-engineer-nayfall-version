-- Who hit which nest or worm, and when: what says that somebody it follows is attacking. The game tells it (on_entity_damaged,
-- filtered to nests and worms, events_combat); nothing is looked for until a hit has been told. A hit is a body's (a character, or
-- whoever sits in the vehicle that fired) or a player's (a turret they were the last to use): the engineer's own turrets have no
-- such player, and its own shots are kept under its own body, which it doesn't ask about.
local enemies = require("scripts.core.enemies")
local chain = require("scripts.core.job_chain")
local sorted = require("scripts.core.sorted")

local M = {}

local NEAR = 30  -- the nests and worms this near a hit one go with it
local KEPT = 600 -- ticks a hit is remembered
local LOOK = 60  -- the group is looked for again this often, and at once after a new one is hit
local GROUP = {"unit-spawner", "turret"}
local HIT = {["unit-spawner"] = true, turret = true}
local TURRETS = {["ammo-turret"] = true, ["electric-turret"] = true, ["fluid-turret"] = true, ["artillery-turret"] = true}

local function anybody_follows()
  for _, rec in pairs(storage.engineers or {}) do -- (yes or no: the order is no decision)
    if chain.find(rec, function(job) return job.kind == "follow" end) then return true end
  end
  return false
end

-- Whose a hit by `cause` is.
local function hitters(cause)
  local kind = cause.type
  if kind == "character" then return {"body:" .. cause.unit_number} end
  if TURRETS[kind] then
    local player = cause.last_user
    return player and {"player:" .. player.index} or {}
  end
  local out = {}
  if kind == "car" or kind == "spider-vehicle" then
    local function sits(who)
      if who and who.object_name == "LuaPlayer" then
        out[#out + 1] = "player:" .. who.index
      elseif who then
        out[#out + 1] = "body:" .. who.unit_number
      end
    end
    sits(cause.get_driver())
    sits(cause.get_passenger())
  end
  return out
end

-- A nest or worm `entity` was damaged by `cause`. With nobody following anybody, nothing is kept.
function M.note(entity, cause)
  if not (HIT[entity.type] and cause and cause.valid and anybody_follows()) then return end
  local all = storage.struck or {seq = 0, hits = {}, read = {}}
  storage.struck = all
  for _, who in ipairs(hitters(cause)) do
    local of = all.hits[who] or {}
    all.hits[who] = of
    if not of[entity.unit_number] then
      all.seq = all.seq + 1
      for unit, hit in pairs(of) do if game.tick - hit.tick > KEPT then of[unit] = nil end end -- (each on its own)
    end
    local p = entity.position
    of[entity.unit_number] = {tick = game.tick, x = p.x, y = p.y, surface = entity.surface.index}
  end
end

-- The nests and worms of an enemy within NEAR of those `body` (a character, or the player themself where they have none; or the
-- player in it) hit in the last `ticks`; nil: none.
function M.by(body, ticks)
  local all = storage.struck
  if not all then return nil end
  local keys
  if body.object_name == "LuaPlayer" then
    keys = {"player:" .. body.index}
  else
    keys = {body.unit_number and "body:" .. body.unit_number}
    if body.unit_number and body.player then keys[#keys + 1] = "player:" .. body.player.index end
  end
  local mine = keys[1]
  if not mine then return nil end
  local read = all.read[mine]
  if not (read and read.seq == all.seq and game.tick - read.tick < LOOK) then
    read = {seq = all.seq, tick = game.tick, group = {}, hits = {}}
    local seen = {}
    for _, who in ipairs(keys) do
      for _, unit in ipairs(sorted.keys(all.hits[who] or {})) do
        local hit = all.hits[who][unit]
        if hit.surface == body.surface.index then
          read.hits[#read.hits + 1] = hit
          for _, e in ipairs(enemies.near(body.surface, body.force, hit, NEAR, GROUP)) do
            if not seen[e.unit_number] then
              seen[e.unit_number] = true
              read.group[#read.group + 1] = {entity = e, near = hit}
            end
          end
        end
      end
    end
    all.read[mine] = read
  end
  -- (A hit goes on being written over while they fire: its tick is today's.)
  local out = {}
  for _, one in ipairs(read.group) do
    if one.entity.valid and game.tick - one.near.tick <= ticks then out[#out + 1] = one.entity end
  end
  return out[1] and out or nil
end

return M
