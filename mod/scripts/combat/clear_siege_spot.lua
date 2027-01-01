-- Where a siege is laid from (combat/clear_estimate plans with it, combat/clear_siege sets up): on the engineer's side of the
-- nest where the ground takes turrets and the fewest trees and rocks are in the gun's way, else the next way round.
local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")
local threat = require("scripts.knowledge.threat")
local util = require("scripts.core.util")
local motion = require("scripts.crew.motion")
local arms_line = require("scripts.knowledge.arms_line")
local arms = require("scripts.knowledge.arms")
local calm = require("scripts.knowledge.calm")
local compat = require("scripts.compat.loader")
local clear_scan = require("scripts.combat.clear_scan")
local standable = require("scripts.knowledge.refuge").standable
local turret_spot = require("scripts.combat.clear_walk").turret_spot
local reach_of = clear_scan.reach_of

local SIEGE_MARGIN = 5       -- tiles outside the farthest reach, for the engineer
local SIEGE_FRONT = 2        -- the turrets stand this much nearer the nest than the engineer (still outside every reach)
local TURNS = {0, 45, -45, 90, -90, 135, -135, 180}
local BETWEEN = {22.5, -22.5, 67.5, -67.5, 112.5, -112.5, 157.5, -157.5}
local CLEAR_OF_KEEP = 4
local SUPPORT_WIDE = 8 -- places to each side a support turret is tried at, SUPPORT_BACK apart
local SUPPORT_BACK = 3 -- a support turret stands this far behind the engineer when it reaches from there, its mates this far apart
local WALK_SHORT = 3 -- a walk ends up to 2 tiles short of the stand, and a target is one from a tile inside the gun's reach
local BAD_NEAR = 8 -- tiles from a spot no turret went down at: the same spot
local COVER = 10   -- a body this near a turret of its siege is covered by it
local OFF_FIRE = 8 -- tiles looked over for ground that doesn't burn
-- A gun that reaches this far past what the group reaches stands at its full reach and leaps on from there; a shorter one as ever.
local LEAP, LEAP_PAST, LEAP_COVER = 20, 3, 5
local LEAP_NEARER = 10 -- tiles a leap may end nearer a nest or worm than the first stand; out of every worm's reach all the same
local SHORT_STEP = 5 -- tiles: stands this much apart in how far short of the gun's distance they are count as the same

-- Whether a turret of `proto` goes down about `at`, as placing it will ask. Ground not there yet counts: asked again once it is.
local function takes(e, proto, at)
  return not e.surface.is_chunk_generated({math.floor(at.x / 32), math.floor(at.y / 32)}) or turret_spot(e, proto, at) ~= nil
end

-- Whether a character stands on the ground within `r` of `p`. Ground not there yet counts.
local function stands(e, p, r)
  return not e.surface.is_chunk_generated({math.floor(p.x / 32), math.floor(p.y / 32)}) or e.surface.find_non_colliding_position("character", p, r, 0.5) ~= nil
end

-- Whether a body may stand at `p`: within reach of no worm and no other force's gun, whichever group they are of (calm's
-- "reload" row asks that). Whoever picks a place for the engineer in a siege asks this.
local function clear_of_guns(e, p) return calm.may(e, p, "reload").go end
-- Another force's gun that reaches `p`, or nil.
local function gun_over(e, p) return calm.may(e, p, "reload", {theirs = true}).thing end

-- How near a nest its biters (the kind it mostly sends now) take notice; 0 for what is no nest.
local function notice_of(t)
  if t.type ~= "unit-spawner" then return 0 end
  local sent = enemies.spawned(t.prototype, t.force.get_evolution_factor(t.surface))
  return sent and enemies.notice(sent) or 0
end

-- How far from `t` a stand must be, whichever side it is on: past its reach, with SIEGE_MARGIN to spare.
-- `wish`: and out of its notice, if it is a nest.
-- `keep` (compat.keep_out, `types` what it counts): a mod takes away what is built within that of any of them, and the turrets
-- stand a little ahead of the stand and about their spot.
local function off_it(t, keep, types, wish)
  local r = math.max(reach_of(t), wish and notice_of(t) or 0) + SIEGE_MARGIN
  for _, type in ipairs(keep > 0 and types or {}) do
    if type == t.type then r = math.max(r, keep + SIEGE_FRONT + CLEAR_OF_KEEP) end
  end
  return r
end

-- How far out along (ux, uy) from `f` the stand must be: from there on out it is off all of `group` (off_it).
-- (Each asks only of the sides it covers: one behind the nest asks for little here, one the line passes wide of for nothing.)
local function depth_along(group, f, ux, uy, keep, types, wish)
  local depth = 0
  for _, t in ipairs(group) do
    local vx, vy = t.position.x - f.x, t.position.y - f.y
    local along, off = vx * ux + vy * uy, vx * uy - vy * ux
    local r = off_it(t, keep, types, wish)
    if math.abs(off) < r then depth = math.max(depth, along + math.sqrt(r * r - off * off)) end
  end
  return depth
end

-- How far from `p` the target at `at` is as a turret's range measures it: to the target's box (`t`, its entity), not its middle.
local function gap(p, at, t)
  local box = t and t.bounding_box
  local hx, hy = 0, 0
  if box then hx, hy = (box.right_bottom.x - box.left_top.x) / 2, (box.right_bottom.y - box.left_top.y) / 2 end
  return math.sqrt(math.max(math.abs(p.x - at.x) - hx, 0) ^ 2 + math.max(math.abs(p.y - at.y) - hy, 0) ^ 2)
end

-- A siege by leaps keeps its gun's reach, less LEAP_PAST, between the engineer and the nearest nest or worm standing, of
-- whichever group, at its first stand; a leap after it may come LEAP_NEARER nearer.
local function all_about(e, p, r) return enemies.near(e.surface, e.force, p, r, {"unit-spawner", "turret"}) end
local function nearest_of(list, p)
  local near = math.huge
  for _, t in ipairs(list) do near = math.min(near, util.distance(p, t.position)) end
  return near
end
-- How far along (ux, uy) from `f`, from `d` on, until none of `list` is nearer than `want`.
local function clear_along(list, f, ux, uy, d, want)
  local moved = true
  while moved do
    moved = false
    for _, t in ipairs(list) do
      local vx, vy = t.position.x - f.x, t.position.y - f.y
      local along, off = vx * ux + vy * uy, vx * uy - vy * ux
      local half = math.sqrt(math.max(want * want - off * off, 0))
      if half > 0 and d > along - half and d < along + half - 0.01 then d, moved = along + half, true end
    end
  end
  return d
end

local M = {}
-- Another force's gun where every side of `f`, `d` tiles off, is in the reach of one: the first on the engineer's side. Nil: some side isn't.
function M.gun_round(e, f, d)
  local own, found = math.atan2(e.position.y - f.y, e.position.x - f.x), nil
  for _, turn in ipairs({0, 1, -1, 2, -2, 3, -3, 4}) do
    local a = own + turn * math.pi / 4
    local gun = gun_over(e, {x = f.x + d * math.cos(a), y = f.y + d * math.sin(a)})
    if not gun then return nil end
    found = found or gun
  end
  return found
end
-- Why a nest is left alone for `gun`.
function M.under_gun(gun) return {code = "under_gun", gun = gun.name, force = gun.force.name, at = util.pos(gun.position)} end
M.OFF_FIRE, M.LEAP_PAST = OFF_FIRE, LEAP_PAST
-- The units on the move within `range` of it. `s` (a siege): one look, kept 5 ticks, for who asks every tick.
function M.movers(e, range, s)
  local c = s and s.coming
  if c and game.tick - c.tick < 5 then
    for i = #c.list, 1, -1 do if not c.list[i].valid then table.remove(c.list, i) end end
    return c.list
  end
  local out = {}
  for _, u in ipairs(enemies.near(e.surface, e.force, e.position, range)) do
    if enemies.moves(u.type) then out[#out + 1] = u end
  end
  if s then s.coming = {tick = game.tick, list = out} end
  return out
end
-- The least a turret must reach for the stand to come in to it: the leap that ends nearest is still out of the nests' notice.
function M.least_reach(group)
  local far = 0
  for _, t in ipairs(group) do far = math.max(far, notice_of(t)) end
  return far + LEAP_PAST + LEAP_NEARER
end

-- Whether `n` turrets may go up round a body at `p` facing `first`: neither it nor the ends of their front (two rows of at
-- most six, a little ahead: clear_walk.place) within reach of a worm or another's gun. (One question: the row judges each
-- leg of the points it is given.) Else false and what reaches.
function M.clear_to_lay(e, p, first, n)
  local ux, uy = first.x - p.x, first.y - p.y
  local len = math.max(math.sqrt(ux * ux + uy * uy), 0.1)
  ux, uy = ux / len, uy / len
  local half = (math.min(math.ceil(n / 2), 6) - 1) * 1.1
  local x, y = p.x + ux * SIEGE_FRONT, p.y + uy * SIEGE_FRONT
  local answer = calm.may(e, p, "reload", {path = {p, {x = x - uy * half, y = y + ux * half}, {x = x + uy * half, y = y - ux * half}, p}})
  return answer.go, answer.thing
end

-- The nearest ground out of every reach, up to STEP_OUT tiles from where it stands, for turrets that have to go up now:
-- looked for straight away from what reaches it and to each side of that, and of the spots as near, the one farthest from
-- `comers`. nil: it is in no reach, or there is none that near.
local STEP_OUT = 15
function M.step_out(e, comers, first, n)
  local free, thing = M.clear_to_lay(e, e.position, first, n)
  if free then return nil end
  local away = math.atan2(e.position.y - thing.position.y, e.position.x - thing.position.x)
  for d = 3, STEP_OUT, 3 do
    local best, most
    for _, turn in ipairs({0, 45, -45, 90, -90}) do
      local a = away + math.rad(turn)
      local p = {x = e.position.x + d * math.cos(a), y = e.position.y + d * math.sin(a)}
      if stands(e, p, 1) and M.clear_to_lay(e, p, first, n) then
        local near = math.huge
        for _, u in ipairs(comers) do if u.valid then near = math.min(near, util.distance(u.position, p)) end end
        if not most or near > most then best, most = p, near end
      end
    end
    if best then return best end
  end
end
-- How far a leap goes at most, with front turrets that reach `cover`.
local function stride(cover) return math.min(LEAP, cover - LEAP_COVER) end
-- The stands a siege by leaps from `spot` (positions') may take on `group`, the first one first, as {at, first}: each on toward
-- the nearest of what the one before had out of reach of a gun of `range`, never nearer it than out of its reach; `cover`: the
-- front turrets' reach. (What was in reach from a stand has fallen by the next.)
local STANDS_MOST = 12
function M.stands_of(group, spot, range, cover, hold)
  local out = {{at = spot.stand, first = spot.first.position}}
  local left = group
  while #out < STANDS_MOST do
    local at, beyond, first = out[#out].at, {}, nil
    for _, t in ipairs(left) do
      if gap(at, t.position, t) > range - 1 then -- (to its box, as a gun reaches)
        beyond[#beyond + 1] = t
        if not first or util.distance(at, t.position) < util.distance(at, first.position) then first = t end
      end
    end
    if not first then break end
    left = beyond
    local d = util.distance(at, first.position)
    local on = math.min(stride(cover), d - reach_of(first) - SIEGE_MARGIN, d - ((hold or range - LEAP_PAST) - LEAP_NEARER))
    if on < 1 then break end
    out[#out + 1] = {at = geometry.toward(at, first.position, on), first = first.position}
  end
  return out
end
-- The next stand of a siege by leaps, on from `from` (where its turrets are): straight at the nearest of `group`, else 45 degrees
-- to a side; as far as the turrets there still cover (`cover`: their reach) and LEAP at most, less when that reaches all of
-- `group`; never within a reach, on ground that takes `proto`, by a way that's fit (`clear_way(p)`), and with one of them in
-- `range` of it. Nil: there is none.
function M.leap_spot(e, group, from, proto, range, cover, n, hold, clear_way)
  local first
  for _, t in ipairs(group) do
    if not first or util.distance(from, t.position) < util.distance(from, first.position) then first = t end
  end
  local f, keep, types = first.position, compat.keep_out()
  local function all_from(p)
    for _, t in ipairs(group) do if util.distance(p, t.position) > range - 1 then return false end end
    return true
  end
  local all = all_about(e, from, range * 2)
  local keeps = math.min((hold or range - LEAP_PAST) - LEAP_NEARER, nearest_of(all, from)) - 0.01 -- (nearer already: no nearer than that)
  local heading = math.atan2(f.y - from.y, f.x - from.x)
  for _, turn in ipairs({0, 45, -45}) do
    local a, p = heading + math.rad(turn), nil
    local most = stride(cover)
    for d = 1, most do
      local q = {x = from.x + d * math.cos(a), y = from.y + d * math.sin(a)}
      local out = util.distance(f, q)
      if out < depth_along(group, f, (q.x - f.x) / out, (q.y - f.y) / out, keep, types) or nearest_of(all, q) < keeps then break end
      p = q
      if all_from(q) then break end
    end
    if p and util.distance(p, from) >= 1 then
      local reaches = false
      for _, t in ipairs(group) do reaches = reaches or util.distance(p, t.position) <= range - 1 end
      local at = geometry.toward(p, f, SIEGE_FRONT)
      if reaches and stands(e, p, 3) and takes(e, proto, at) and M.clear_to_lay(e, p, f, n) and (not clear_way or clear_way(p)) then return {stand = p, at = at, first = f} end
    end
  end
end
-- The nearest ground off the fire under a body in a siege, by the stand's rule (`depth_along`, seen from the nearest of `group`) and
-- out of any other worm's reach (where it already stands deeper than that: no deeper), by one of `turrets`, on a straight walk.
-- One from which a target is in `range` goes first: it fires on. `burns(p)`: whether `p` is on burning ground. Nil: there is none.
function M.off_fire(e, group, turrets, range, burns)
  local from, first = e.position, nil
  for _, t in ipairs(group) do
    if t.valid and (not first or util.distance(from, t.position) < util.distance(from, first.position)) then first = t end
  end
  if not first then return nil end
  local f = first.position
  local keep, types = compat.keep_out()
  local worms = {}
  for _, w in ipairs(enemies.near(e.surface, e.force, from, 60)) do if w.type == "turret" then worms[#worms + 1] = w end end
  local cover = math.huge
  for _, t in ipairs(turrets) do cover = math.min(cover, util.distance(from, t.position)) end
  cover = math.max(cover, COVER)
  local function good(p, firing)
    if burns(p) then return false end
    local out = util.distance(f, p)
    if out < math.min(depth_along(group, f, (p.x - f.x) / out, (p.y - f.y) / out, keep, types), util.distance(f, from)) then return false end
    for _, w in ipairs(worms) do
      if util.distance(w.position, p) < math.min(reach_of(w), util.distance(w.position, from)) then return false end
    end
    local covered, aimed = false, false
    for _, t in ipairs(turrets) do covered = covered or util.distance(p, t.position) <= cover end
    for _, t in ipairs(group) do aimed = aimed or t.valid and util.distance(p, t.position) <= range - 1 end
    if not covered or firing and not aimed then return false end
    local far = util.distance(from, p)
    for d = 1, math.ceil(far) do
      if not standable(e, geometry.toward(from, p, math.min(d, far))) then return false end
    end
    return true
  end
  for _, firing in ipairs({true, false}) do
    for r = 1, OFF_FIRE do
      for i = 0, 15 do
        local a = i * math.pi / 8
        local p = {x = from.x + math.cos(a) * r, y = from.y + math.sin(a) * r}
        if good(p, firing) then return p end
      end
    end
  end
end
-- Of `names`, those a turret loaded with `ammo` at `at`, reaching `range`, may be told to shoot: a turret picks by name, so one
-- enemy of the name in its reach with something of ours in the blast (arms.blast_hit) takes the name off. A flat shot takes all.
M.gap = gap
function M.safe_names(e, ammo, at, range, names)
  if threat.blast(ammo) == 0 then return names end
  local out, bad = {}, {}
  for _, t in ipairs(enemies.near(e.surface, e.force, at, range + 5, {"unit-spawner", "turret"})) do
    if not bad[t.name] and arms.blast_hit(e, ammo, t.position) then bad[t.name] = true end
  end
  for _, name in ipairs(names) do if not bad[name] then out[#out + 1] = name end end
  return out
end
-- Ground for a support turret `sup` ({proto, ammo}) from which it reaches `first` (a position, a member of `group`), no worm of `group`
-- reaches it and no mod takes it away: behind the engineer at `stand` when it reaches from there, else nearer the nest, as near as it
-- must - with `behind`, never ahead of the front turrets (a siege by leaps). `i`: which of its mates. Nil: there is none.
function M.support_spot(e, sup, group, first, stand, i, behind)
  local ap = gunproto.attack(prototypes.entity[sup.proto])
  local range, least = arms.range_with(ap, sup.ammo), ap.min_range or 0
  local keep, types = compat.keep_out()
  local counted = {}
  for _, type in ipairs(types or {}) do counted[type] = true end
  -- (By leaps the stand is measured from the nearest of them, and so is this.)
  if behind then
    local near
    for _, t in ipairs(group) do if t.valid and (not near or util.distance(t.position, stand) < util.distance(near.position, stand)) then near = t end end
    first = near and near.position or first
  end
  local target
  for _, t in ipairs(group) do
    if t.valid and (not target or util.distance(t.position, first) < util.distance(target.position, first)) then target = t end
  end
  if target and arms.blast_hit(e, sup.ammo, target.position) then return nil end -- (something of ours stands by it)
  local function good(p)
    local reach = gap(p, first, target)
    if reach > range or reach < least then return false end
    if behind and util.distance(p, first) < util.distance(stand, first) - 1 then return false end
    for _, t in ipairs(group) do
      if t.valid then
        local d = util.distance(p, t.position)
        -- (The front turrets' own margin outside a worm's reach.)
        if t.type == "turret" and d <= reach_of(t) + SIEGE_MARGIN - SIEGE_FRONT then return false end
        if keep > 0 and counted[t.type] and d <= keep then return false end -- (at the range itself it is taken: measured)
      end
    end
    return true
  end
  local away = math.max(util.distance(stand, first), 0.1)
  local ux, uy = (first.x - stand.x) / away, (first.y - stand.y) / away
  local d = away + SUPPORT_BACK
  if target then
    local box = target.bounding_box
    d = math.min(d, range + (box.right_bottom.x - box.left_top.x) / 2)
  else
    d = math.min(d, range)
  end
  -- (Its own place first, then from the middle out as far as it still reaches: the front turrets' rows take the middle.)
  local sides = {(i - 2) * SUPPORT_BACK}
  for k = 2, SUPPORT_WIDE do sides[#sides + 1] = k * SUPPORT_BACK sides[#sides + 1] = -k * SUPPORT_BACK end
  while d >= math.max(least, behind and away - 1 or 1, 1) do
    for _, side in ipairs(sides) do
      local want = {x = first.x - ux * d - uy * side, y = first.y - uy * d + ux * side}
      if good(want) then
        if not e.surface.is_chunk_generated({math.floor(want.x / 32), math.floor(want.y / 32)}) then return want end
        -- (Turned as fortify_siege turns it: along the way from the stand to the first.)
        local spot = turret_spot(e, sup.proto, want, function() return util.facing(prototypes.entity[sup.proto], ux, uy) end)
        if spot and good(spot) then return spot end
      end
    end
    d = d - 1
  end
end
-- `opts`: proto (the turrets': the ground is asked), bad (spots that took none), ammo and gun (the long gun's: what is in its
-- way is counted, `blocked` the rounds to break it), range (the long gun's: a way round it reaches from goes before one it
-- doesn't; with none it reaches from, the least deep; and on a way it reaches from, it stands out of the biters' notice, or as
-- far that way as it reaches, or as far as there is ground to stand on; a way that holds it all goes before one that doesn't),
-- again (a way's `way`: that one first, no farther out than out of every reach), from (the sides are taken as seen from there,
-- not from where it stands), rate and shots (the siege's gun's: what a round lost on the way costs), rounds_spare (what is held
-- past the siege's own shots, for what is in the way), hold (by leaps, how far off the nearest nest it stands; default the gun's
-- reach less LEAP_PAST). Nil: no way round takes turrets.
-- Of the ways round, in order from the engineer's own side, one the gun reaches from; of those, one whose rounds in the way can
-- be spared; then the least short of the gun's distance (in SHORT_STEP), then the quickest (without `rate`, the fewest rounds),
-- then the least short. A near stand with a clear line is no answer to a far one with a tree or two in its way.
function M.positions(e, group, opts)
  opts = opts or {}
  local first
  local from = opts.from or e.position -- (after a trip for support: where it set out, not the chest's side)
  for _, t in ipairs(group) do
    if not first or util.distance(from, t.position) < util.distance(from, first.position) then first = t end
  end
  local keep, types = compat.keep_out()
  local f = first.position
  local ux, uy = from.x - f.x, from.y - f.y
  local ways, far = {}, 0
  local all = opts.leap and opts.range and all_about(e, f, opts.range * 2) or {}
  -- (By leaps or as ever: of the gun against what of the group keeps it farthest off, one answer for every way round.)
  local off = 0
  for _, t in ipairs(group) do off = math.max(off, off_it(t, keep, types)) end
  local leaps = opts.leap and opts.range and opts.range - off >= LEAP
  -- (By the shorter arm: past another nest is no good where the support that brought the stand in reaches nothing.)
  local arm = opts.hold and opts.hold + LEAP_PAST or opts.range
  local function reaches(p)
    for _, t in ipairs(group) do if util.distance(p, t.position) <= arm - 1 then return true end end
    return false
  end
  local function add(turn, ox, oy, again)
    local side = {x = f.x + ox, y = f.y + oy}
    local out = geometry.toward(f, side, 1)
    local dx, dy = out.x - f.x, out.y - f.y
    local must = depth_along(group, f, dx, dy, keep, types)
    local dist, short = must, 0
    if opts.range and not again then
      local want = math.max(must, math.min(depth_along(group, f, dx, dy, keep, types, true), opts.range - WALK_SHORT))
      if leaps then
        want = math.max(must, opts.hold or opts.range - LEAP_PAST)
        -- (Out past another nest where the gun still reaches one of the group from there; else this way falls short.)
        local past = clear_along(all, f, dx, dy, want, want)
        if past > want and reaches(geometry.toward(f, side, past)) then want = past end
      end
      dist = want
      while dist > must and not stands(e, geometry.toward(f, side, dist), 1) do dist = math.max(dist - 1, must) end
      short = want - dist
    end
    -- (By leaps a way taken again, shallower, is as short as it is.)
    if leaps then
      local hold = opts.hold or opts.range - LEAP_PAST
      short = hold - math.min(hold, nearest_of(all, geometry.toward(f, side, dist)))
      if short < 0.1 then short = 0 end
    end
    far = math.max(far, dist)
    ways[#ways + 1] = {leaps = leaps, turn = turn, side = side, dist = dist, must = must, short = short, again = again, way = {x = dx, y = dy}, reached = not opts.range or must + 1 <= opts.range}
  end
  if opts.again then add(true, opts.again.x, opts.again.y, true) end
  local function round(turns)
    local least_short = math.huge
    for _, turn in ipairs(turns) do
      local c, n = math.cos(math.rad(turn)), math.sin(math.rad(turn))
      add(turn, ux * c - uy * n, ux * n + uy * c)
      least_short = math.min(least_short, ways[#ways].short)
    end
    return least_short
  end
  -- (By leaps, with another nest near every one of them: the ways in between too.)
  if round(TURNS) >= SHORT_STEP and leaps then round(BETWEEN) end
  local info = opts.ammo and threat.ammo(opts.ammo)
  local scenery, mult
  if info and info.stopped then
    -- (One look, over every way round.)
    scenery = arms_line.scenery(e.surface, geometry.box_around(f, far + 2), info.stopped)
    mult = threat.shot_stats(e.force, gunproto.attack(prototypes.item[opts.gun]), opts.ammo).mult
  end
  local best, least -- (`least`: asked with no turrets, only how far off it has to be, there is an answer with no ground anywhere too)
  -- (`spare`: the best whose stand another group's worm reaches: taken only when no way clear of them does, that worm first. `over`:
  -- the best in another force's gun's reach, with that gun as its `under`: given only with no other, and the nest is refused.)
  local spare, over
  local function better(pos, than)
    if not than then return true end
    if pos.reached ~= than.reached then return pos.reached end
    if not pos.reached then return pos.depth < than.depth end
    local paid, other = pos.blocked <= (opts.rounds_spare or math.huge), than.blocked <= (opts.rounds_spare or math.huge)
    if paid ~= other then return paid end
    local step, their = math.floor(pos.short / SHORT_STEP), math.floor(than.short / SHORT_STEP)
    if paid and step ~= their then return step < their end
    -- (Then the seconds each takes, a round lost to what is in the way charged its share of the siege: four trees are worth a few
    -- steps to a side, one isn't worth going round the nest.)
    if paid and opts.rate then
      if pos.seconds ~= than.seconds then return pos.seconds < than.seconds end
      return pos.short < than.short
    end
    return pos.blocked < than.blocked or pos.blocked == than.blocked and pos.short < than.short
  end
  for _, way in ipairs(ways) do
    local turn, side, dist = way.turn, way.side, way.dist
    local pos = {first = first, stand = geometry.toward(f, side, dist), at = geometry.toward(f, side, dist - SIEGE_FRONT),
      safe = geometry.toward(f, side, dist + 14), depth = dist, blocked = 0, reached = way.reached, leaps = way.leaps, must = way.must, short = way.short, way = way.way}
    local ok = not opts.proto or takes(e, opts.proto, pos.at)
    if opts.range then
      if not opts.proto and (not least or pos.must < least.must) then least = pos end
      ok = ok and stands(e, pos.stand, 3)
      if not stands(e, pos.safe, 3) then pos.safe = pos.stand end
    end
    -- (The way taken again, shallower, may be a few tiles from the spot that failed.)
    for _, p in ipairs(opts.bad or {}) do ok = ok and util.distance(p, pos.at) > (way.again and 1 or BAD_NEAR) end
    -- (Round to another side, another group's worm may reach there.)
    if ok and opts.proto and turn ~= 0 then
      for _, w in ipairs(enemies.near(e.surface, e.force, pos.stand, 60)) do
        if w.type == "turret" and util.distance(w.position, pos.stand) <= reach_of(w) then ok = false break end
      end
    end
    if ok then
      if scenery then pos.blocked = arms_line.rounds_to_clear(scenery, pos.stand, group, info, mult) end
      if opts.rate then
        local walk = motion.walk_seconds(e, util.distance(from, pos.stand))
        pos.seconds = walk + pos.blocked * (walk / math.max(opts.shots, 1) + 1 / opts.rate)
      end
      -- (Another group's worm may reach the stand on any side, straight on too, and the waiting spot.)
      if opts.proto and not clear_of_guns(e, pos.stand) then
        pos.under = gun_over(e, pos.stand)
        if pos.under then
          if better(pos, over) then over = pos end
        elseif better(pos, spare) then spare = pos end
      else
        if opts.proto and not clear_of_guns(e, pos.safe) then pos.safe = pos.stand end
        if better(pos, best) then best = pos end
        -- (By leaps a way taken again ends nothing by itself: it may be a near one.)
        if best.reached and (way.again and not way.leaps or best.blocked == 0 and best.short == 0) then break end
      end
    end
  end
  for _, pos in ipairs({best or false, spare or false, over or false}) do if pos and pos.reached then return pos end end
  return best or spare or over or least
end
return M
