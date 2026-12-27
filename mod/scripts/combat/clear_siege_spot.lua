-- Where a siege is laid from (combat/clear_estimate plans with it, combat/clear_siege sets up): on the engineer's side of the
-- nest where the ground takes turrets and the fewest trees and rocks are in the gun's way, else the next way round.
local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")
local threat = require("scripts.knowledge.threat")
local util = require("scripts.core.util")
local arms_line = require("scripts.knowledge.arms_line")
local compat = require("scripts.compat.loader")
local clear_scan = require("scripts.combat.clear_scan")
local turret_spot = require("scripts.combat.clear_walk").turret_spot
local reach_of = clear_scan.reach_of

local SIEGE_MARGIN = 5       -- tiles outside the farthest reach, for the engineer
local SIEGE_FRONT = 2        -- the turrets stand this much nearer the nest than the engineer (still outside every reach)
local TURNS = {0, 45, -45, 90, -90, 135, -135, 180}
local CLEAR_OF_KEEP = 4
local BAD_NEAR = 8 -- tiles from a spot no turret went down at: the same spot

-- Whether a turret of `proto` goes down about `at`, as placing it will ask. Ground not there yet counts: asked again once it is.
local function takes(e, proto, at)
  return not e.surface.is_chunk_generated({math.floor(at.x / 32), math.floor(at.y / 32)}) or turret_spot(e, proto, at) ~= nil
end

local M = {}
-- `opts`: proto (the turrets': the ground is asked), bad (spots that took none), ammo and gun (the long gun's: what is in its
-- way is counted, `blocked` the rounds to break it). Nil: no way round takes turrets.
function M.positions(e, group, opts)
  opts = opts or {}
  local first
  for _, t in ipairs(group) do
    if not first or util.distance(e.position, t.position) < util.distance(e.position, first.position) then first = t end
  end
  local dist = 0
  for _, t in ipairs(group) do dist = math.max(dist, reach_of(t) + util.distance(t.position, first.position)) end
  dist = dist + SIEGE_MARGIN
  -- (Far enough that the turrets, a little ahead of the stand and about their spot, aren't taken away.)
  local keep = compat.keep_out()
  if keep > 0 then dist = math.max(dist, keep + SIEGE_FRONT + CLEAR_OF_KEEP) end
  local f = first.position
  local ux, uy = e.position.x - f.x, e.position.y - f.y
  local info = opts.ammo and threat.ammo(opts.ammo)
  local scenery, mult
  if info and info.stopped then
    -- (One look, over every way round.)
    scenery = arms_line.scenery(e.surface, geometry.box_around(f, dist + 2), info.stopped)
    mult = threat.shot_stats(e.force, gunproto.attack(prototypes.item[opts.gun]), opts.ammo).mult
  end
  local best
  for _, turn in ipairs(TURNS) do
    local c, n = math.cos(math.rad(turn)), math.sin(math.rad(turn))
    local side = {x = f.x + ux * c - uy * n, y = f.y + ux * n + uy * c}
    local pos = {first = first, stand = geometry.toward(f, side, dist), at = geometry.toward(f, side, dist - SIEGE_FRONT),
      safe = geometry.toward(f, side, dist + 14), depth = dist, blocked = 0}
    local ok = not opts.proto or takes(e, opts.proto, pos.at)
    for _, p in ipairs(opts.bad or {}) do ok = ok and util.distance(p, pos.at) > BAD_NEAR end
    -- (Round to another side, another group's worm may reach there.)
    if ok and opts.proto and turn ~= 0 then
      for _, w in ipairs(enemies.near(e.surface, e.force, pos.stand, 60)) do
        if w.type == "turret" and util.distance(w.position, pos.stand) <= reach_of(w) then ok = false break end
      end
    end
    if ok then
      if scenery then pos.blocked = arms_line.rounds_to_clear(scenery, pos.stand, group, info, mult) end
      if not best or pos.blocked < best.blocked then best = pos end
      if best.blocked == 0 then break end
    end
  end
  return best
end
return M
