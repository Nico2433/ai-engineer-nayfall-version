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

-- Lets go of whoever hit nothing for KEPT ticks (a body that died among them), with what was last read of them.
local function forget(all)
  for _, who in ipairs(sorted.keys(all.hits)) do
    local fresh = false
    for _, hit in pairs(all.hits[who]) do fresh = fresh or game.tick - hit.tick <= KEPT end -- (yes or no)
    if not fresh then all.hits[who], all.read[who] = nil, nil end
  end
  for _, who in ipairs(sorted.keys(all.read)) do
    if game.tick - all.read[who].tick > KEPT then all.read[who] = nil end
  end
end

-- A nest or worm `entity` was damaged by `cause`. With nobody following anybody, nothing is kept.
function M.note(entity, cause)
  if not (HIT[entity.type] and cause and cause.valid) then return end
  if not anybody_follows() then storage.struck = nil return end
  local all = storage.struck or {seq = 0, hits = {}, read = {}}
  storage.struck = all
  for _, who in ipairs(hitters(cause)) do
    local kept = (all.hits[who] or {})[entity.unit_number]
    if not kept then
      forget(all)
      all.seq = all.seq + 1
      local of = all.hits[who] or {}
      all.hits[who] = of
      for unit, hit in pairs(of) do if game.tick - hit.tick > KEPT then of[unit] = nil end end -- (each on its own)
      kept = {}
      of[entity.unit_number] = kept
    end
    -- (Written over, not replaced: a reading holds this same table.)
    local p = entity.position
    kept.tick, kept.x, kept.y, kept.surface = game.tick, p.x, p.y, entity.surface.index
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
    read = {seq = all.seq, tick = game.tick, group = {}}
    local seen = {}
    for _, who in ipairs(keys) do
      for _, unit in ipairs(sorted.keys(all.hits[who] or {})) do
        local hit = all.hits[who][unit]
        if hit.surface == body.surface.index then
          for _, e in ipairs(enemies.near(body.surface, body.force, hit, NEAR, GROUP)) do
            local one = seen[e.unit_number]
            if not one then
              one = {entity = e, near = {}}
              seen[e.unit_number] = one
              read.group[#read.group + 1] = one
            end
            one.near[#one.near + 1] = hit
          end
        end
      end
    end
    all.read[mine] = read
  end
  -- (A hit goes on being written over while they fire: its tick is today's. Any one of the hits it is near will do.)
  local out = {}
  for _, one in ipairs(read.group) do
    for _, hit in ipairs(one.near) do
      if one.entity.valid and game.tick - hit.tick <= ticks then out[#out + 1] = one.entity break end
    end
  end
  return out[1] and out or nil
end

local HELPS = 600 -- ticks after a hit of theirs that it still helps them

-- Whom it helps now, {with = who it follows, group = the nests and worms they are at}; nil when nobody. Also with the follow set
-- aside (an escape): the shot, the edge and the escape all ask this.
function M.helping(rec)
  local job = chain.find(rec, function(j) return j.kind == "follow" end)
  local with = job and job.with
  local group = with and with.valid and M.by(with, HELPS)
  return group and {with = with, group = group} or nil
end

return M
