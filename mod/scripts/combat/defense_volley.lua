-- Defense volley: artillery fired at a whole group of nests and worms, every loaded gun in manual reach at once. One state table `v` a volley
-- ({target, item, manual, group}), stepped by whoever runs it: the `volley` job (defense_artillery) and clear's artillery stage.
-- Aimed by density: each pass puts one flare per free loaded gun (the engine shares flares among the guns: measured, one shell per flare per
-- gun), the point that hits most of what stands first, the next ones where that blast doesn't reach, and not at what a shell in flight
-- will hit. A flare whose target died is taken away; `release` (done, failed, stopped, dead) takes the rest and puts each gun's mode back.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local threat = require("scripts.combat.threat")
local enemies_of = require("scripts.core.enemies")
local M = require("scripts.combat.defense_shared")
local defense_ammo = require("scripts.combat.defense_ammo")
local ammo_count, ammo_inventory = defense_ammo.ammo_count, defense_ammo.ammo_inventory
local V = {}

local LONGEST, LINK, SEED, LOOK, PASS_EVERY, SHELL_SPEED, LAND_SLACK = 3 * 3600, 30, 14, 400, 30, 1.0, 40
local FLARE_MAX_AGE, TOP_UP_TO, BLAST_MIN = 1500, 10, 3
V.BLAST_MIN = BLAST_MIN

-- The guns whose manual range reaches `target`.
function V.guns_in_reach(e, target)
  local out = {}
  for _, a in ipairs(M.artillery_of(e)) do
    local _, manual = M.ranges(a)
    if util.distance(a.position, target) <= manual then out[#out + 1] = a end
  end
  return out
end
-- The nests and worms the point belongs to, once: those within SEED of it and everything linked to them, at most 400.
local function group_of(e, target)
  local all = enemies_of.near(e.surface, e.force, target, LOOK, enemies_of.BASE_TYPES)
  table.sort(all, function(a, b) return a.unit_number < b.unit_number end)
  local out, taken = {}, {}
  for i, t in ipairs(all) do
    if util.distance(t.position, target) <= SEED then taken[i] = true; out[#out + 1] = t end
  end
  local k = 1
  while out[k] and #out < 400 do
    for i, t in ipairs(all) do
      if not taken[i] and util.distance(out[k].position, t.position) <= LINK then taken[i] = true; out[#out + 1] = t end
    end
    k = k + 1
  end
  return out
end
local function standing(v)
  local out = {}
  for _, t in ipairs(v.group or {}) do if t.valid then out[#out + 1] = t end end
  v.group = out
  return out
end
-- How far a shell reaches from where it lands: the one chosen, else the widest the guns hold.
local function blast_of(item, guns)
  local widest = BLAST_MIN
  if item then return math.max(threat.ammo(item).radius or 0, widest) end
  for _, g in ipairs(guns) do
    local inv = ammo_inventory(g)
    for _, stack in ipairs(inv and inv.get_contents() or {}) do widest = math.max(widest, threat.ammo(stack.name).radius or 0) end
  end
  return widest
end
-- Aim points for up to `n` flares, {x, y, unit}: the standing targets a shell in flight won't hit (nor one a blast would reach ours from), scored by how many stand within the blast of each; the best
-- first, the next one only if its centre is outside the blast of the ones chosen. Work: one pass over pairs.
local function aim_points(v, targets, n, radius)
  local live = {}
  for _, t in ipairs(targets) do
    local covered = false
    for _, s in ipairs(v.inflight or {}) do
      if (s.x - t.position.x) ^ 2 + (s.y - t.position.y) ^ 2 <= radius ^ 2 then covered = true break end
    end
    if not covered and not (v.unsafe and v.unsafe[t.unit_number]) then live[#live + 1] = t end
  end
  local score = {}
  for i, t in ipairs(live) do
    local c, p = 0, t.position
    for _, u in ipairs(live) do local q = u.position if (p.x - q.x) ^ 2 + (p.y - q.y) ^ 2 <= radius ^ 2 then c = c + 1 end end
    score[i] = c
  end
  local out = {}
  while #out < n do
    local best
    for i, t in ipairs(live) do
      local far, p = true, t.position
      for _, c in ipairs(out) do if (p.x - c.x) ^ 2 + (p.y - c.y) ^ 2 <= radius ^ 2 then far = false break end end
      if far and (not best or score[i] > score[best]) then best = i end
    end
    if not best then break end
    out[#out + 1] = {x = live[best].position.x, y = live[best].position.y, unit = live[best].unit_number}
  end
  return out, #live
end
-- What the volley set on the world, taken away: our flares, each gun's mode as it was.
function V.release(v)
  for _, f in ipairs(v.live or {}) do if f.entity.valid then f.entity.destroy() end end
  v.live = nil
  for _, g in ipairs(v.guns_seen or {}) do
    if g.entity.valid and v.manual then g.entity.artillery_auto_targeting = g.auto end
  end
  v.guns_seen = nil
end
-- Each gun's mode as the owner had it, noted once; manual while the volley lasts when asked.
local function note_modes(v, guns)
  v.guns_seen = v.guns_seen or {}
  local noted = {}
  for _, g in ipairs(v.guns_seen) do noted[g.id] = true end
  for _, g in ipairs(guns) do
    if not noted[g.unit_number] then v.guns_seen[#v.guns_seen + 1] = {id = g.unit_number, entity = g, auto = g.artillery_auto_targeting} end
    if v.manual then g.artillery_auto_targeting = false end
  end
end
-- The flares looked at again: one a gun took is a shell in flight; one whose target is dead (or that waited too long) is taken away.
local function follow_flares(v, targets, radius)
  local live, flying = {}, {}
  v.inflight = v.inflight or {}
  for _, f in ipairs(v.live or {}) do
    if not f.entity.valid then
      v.shots = v.shots + 1
      v.inflight[#v.inflight + 1] = {x = f.x, y = f.y, land = game.tick + math.ceil(f.dist / SHELL_SPEED) + LAND_SLACK}
    else
      local wanted = false
      for _, t in ipairs(targets) do
        if (t.position.x - f.x) ^ 2 + (t.position.y - f.y) ^ 2 <= (radius + 2) ^ 2 then wanted = true break end
      end
      if wanted and game.tick - f.tick < FLARE_MAX_AGE then live[#live + 1] = f else f.entity.destroy() end
    end
  end
  for _, s in ipairs(v.inflight) do if s.land > game.tick then flying[#flying + 1] = s end end
  v.live, v.inflight = live, flying
end
local function report(rec, v, guns, targets, why)
  local shells, where = 0, nil
  for _, g in ipairs(guns) do shells = shells + ammo_count(g) end
  if targets[1] then where = {x = math.floor(targets[1].position.x), y = math.floor(targets[1].position.y)} end
  local unsafe = 0
  for _, t in ipairs(targets) do if v.unsafe and v.unsafe[t.unit_number] then unsafe = unsafe + 1 end end
  return {guns_used = #guns, flares = v.flares, shells_fired = v.shots, group_size = v.total, targets_left = #targets, nearest_left = where,
    too_close_to_yours = unsafe > 0 and unsafe or nil, destroyed = v.total - #targets, shells_in_the_guns = shells,
    shells_in_my_pack = v.item and rec.entity.get_item_count(v.item) or nil, ended = why,
    note = v.total == 0 and "No nest or worm stands within " .. SEED .. " tiles of that point: nothing was fired at."
      or #targets > 0 and "Some nests or worms still stand; ask again for more shells or another way." or "Everything in the group round the target is destroyed."}
end
-- A pass every PASS_EVERY ticks: nil while it goes on; at the end what it did ({ended, destroyed, targets_left, ...}), with everything released.
-- Fails (util.fail) when no gun is left or the very first shot is refused.
function V.step(rec, v)
  if game.tick % PASS_EVERY ~= 0 then return nil end
  local e = rec.entity
  v.began, v.flares, v.shots = v.began or game.tick, v.flares or 0, v.shots or 0
  v.group = v.group or group_of(e, v.target)
  v.total = v.total or #v.group
  local targets = standing(v)
  local guns = V.guns_in_reach(e, v.target)
  if #guns == 0 then util.fail("The artillery that reached " .. serpent.line(util.pos(v.target)) .. " is gone") end
  note_modes(v, guns)
  local radius = blast_of(v.item, guns)
  follow_flares(v, targets, radius)
  local function done(why)
    V.release(v)
    return report(rec, v, guns, targets, why)
  end
  if #targets == 0 then return done("everything in the group round the target is destroyed") end
  if game.tick - v.began > LONGEST then return done("time ran out") end
  -- Guns that ran out are filled from the pack (those within my reach); the rest are fed by whoever feeds them.
  if v.item then
    local empty = {}
    for _, g in ipairs(guns) do if ammo_count(g) == 0 then empty[#empty + 1] = g end end
    if #empty > 0 then M.top_up_guns(rec, empty, v.item, TOP_UP_TO) end
  end
  local busy, free = #v.live > 0 or #v.inflight > 0, 0
  for _, g in ipairs(guns) do if ammo_count(g) > 0 then free = free + 1 end end
  if free == 0 and not busy then return done("the shells ran out") end
  free = free - #v.live
  if free <= 0 then return nil end
  local points, aimable = aim_points(v, targets, free, radius)
  if #points == 0 and not busy and aimable == 0 then return done("nothing left to aim at") end
  local nearest = math.huge
  for _, g in ipairs(guns) do nearest = math.min(nearest, util.distance(g.position, v.target)) end
  for _, pt in ipairs(points) do
    local keep = {}
    local ok, result = pcall(M.artillery, rec, {mode = "fire", x = pt.x, y = pt.y, keep = keep})
    if not ok then
      -- (Refused - something of ours in the blast there -: that one is left out, the others go on; every one refused is the caller's failure.)
      v.unsafe = v.unsafe or {}
      v.unsafe[pt.unit] = true
      v.refused = type(result) == "table" and result.message or tostring(result)
    end
    for _, f in ipairs(keep) do
      v.live[#v.live + 1] = {entity = f, x = pt.x, y = pt.y, tick = game.tick, dist = nearest}
      v.flares = v.flares + 1
    end
  end
  if v.refused and v.flares == 0 and #aim_points(v, targets, 1, radius) == 0 then util.fail(v.refused) end
  return nil
end

return V
