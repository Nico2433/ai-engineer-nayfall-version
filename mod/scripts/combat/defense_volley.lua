-- Defense volley: artillery fired at a whole group of nests and worms, every loaded gun in manual reach at once. One state table `v` a volley
-- ({target, item, group = V.entries(...) or nil for what stands round the target}), stepped by whoever runs it: the `volley` job (defense_artillery) and clear's artillery stage.
-- Aimed by density: each pass puts one flare per free loaded gun (the engine shares flares among the guns: measured, one shell per flare per
-- gun), the point that hits most of what stands first, the next ones where that blast doesn't reach, and not at what a shell in flight
-- will hit. A flare whose target died is taken away; `release` (done, failed, stopped, dead) takes the rest and puts each gun's mode back.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.knowledge.threat")
local enemies_of = require("scripts.core.enemies")
local M = require("scripts.combat.defense_shared")
local defense_ammo = require("scripts.combat.defense_ammo")
local ammo_count, ammo_inventory = defense_ammo.ammo_count, defense_ammo.ammo_inventory
local V = {}

local IDLE, LONGEST = 3 * 3600, 20 * 3600 -- how long without a shot ends it, and how long it lasts at most
local LINK, SEED, LOOK, PASS_EVERY, SHELL_SPEED, LAND_SLACK = 30, 14, 400, 30, 1.0, 40
local FLARE_MAX_AGE, TOP_UP_TO, BLAST_MIN = 1500, 10, 3
local FEED_REACH, FEED_TICKS = 100, 1200 -- how far it walks to an empty gun, and for how long
local FEED_TRIES, FEED_AGAIN = 12, 600 -- walks to one empty gun that may fail (too dangerous there while a counterattack lasts), the wait before the next
V.BLAST_MIN = BLAST_MIN

-- The guns whose manual range reaches `target`, of `guns` (without: every gun of the force's on the surface).
function V.guns_in_reach(e, target, guns)
  local out = {}
  local modifier = e.force.artillery_range_modifier or 0
  for _, a in ipairs(guns or M.artillery_of(e)) do
    local _, manual = M.ranges(a, modifier)
    if util.distance(a.position, target) <= manual then out[#out + 1] = a end
  end
  return out
end
-- Nests and worms as a volley keeps them: where each stands is read once (they don't move, and reading it again for hundreds at every pass
-- is what would cost).
function V.entries(list)
  local out = {}
  for i, t in ipairs(list) do out[i] = {entity = t, x = t.position.x, y = t.position.y, unit = t.unit_number} end
  return out
end
-- The nests and worms the point belongs to: those within SEED of it and everything linked to them, at most 400.
function V.group_of(e, target)
  local found = enemies_of.near(e.surface, e.force, target, LOOK, enemies_of.BASE_TYPES)
  table.sort(found, function(a, b) return a.unit_number < b.unit_number end)
  local all, out, taken = V.entries(found), {}, {}
  local function near(a, b, d) return (a.x - b.x) ^ 2 + (a.y - b.y) ^ 2 <= d * d end
  for i, t in ipairs(all) do
    if near(t, target, SEED) then taken[i] = true; out[#out + 1] = t end
  end
  local k = 1
  while out[k] and #out < 400 do
    for i, t in ipairs(all) do
      if not taken[i] and near(out[k], t, LINK) then taken[i] = true; out[#out + 1] = t end
    end
    k = k + 1
  end
  return out
end
local function standing(v)
  local out = {}
  for _, t in ipairs(v.group) do if t.entity.valid then out[#out + 1] = t end end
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
-- Aim points for up to `n` flares, of the standing targets a shell in flight won't hit and a blast wouldn't reach ours from: scored by how many
-- stand within the blast of each (counted by cells of the blast's size), the best first, the next one only outside the blast of the ones chosen.
local function aim_points(v, targets, n, radius)
  local r2, live, cells = radius * radius, {}, {}
  local function cell(x, y) return math.floor(x / radius) * 1048576 + math.floor(y / radius) end
  for _, t in ipairs(targets) do
    local covered = t.far or (v.unsafe and v.unsafe[t.unit]) or (v.refusals and v.refusals[t.unit]) or false
    for _, s in ipairs(v.inflight) do
      if covered then break end
      covered = (s.x - t.x) ^ 2 + (s.y - t.y) ^ 2 <= r2
    end
    if not covered then
      live[#live + 1] = {x = t.x, y = t.y, unit = t.unit}
      local k = cell(t.x, t.y)
      cells[k] = cells[k] or {}
      table.insert(cells[k], live[#live])
    end
  end
  for i, p in ipairs(live) do
    local c = 0
    for dx = -1, 1 do
      for dy = -1, 1 do
        for _, q in ipairs(cells[cell(p.x + dx * radius, p.y + dy * radius)] or {}) do
          if (p.x - q.x) ^ 2 + (p.y - q.y) ^ 2 <= r2 then c = c + 1 end
        end
      end
    end
    p.hits, p.order = c, i
  end
  table.sort(live, function(a, b) if a.hits ~= b.hits then return a.hits > b.hits end return a.order < b.order end)
  local out = {}
  for _, p in ipairs(live) do
    if #out >= n then break end
    local far = true
    for _, c in ipairs(out) do if (p.x - c.x) ^ 2 + (p.y - c.y) ^ 2 <= r2 then far = false break end end
    if far then out[#out + 1] = p end
  end
  return out, #live
end
-- What the volley set on the world, taken away: our flares, each gun's mode as it was.
function V.release(v)
  v.going = nil -- (a walk to an empty gun is chosen again after an evade)
  for _, f in ipairs(v.live or {}) do if f.entity.valid then f.entity.destroy() end end
  v.live = nil
  for _, g in ipairs(v.guns_seen or {}) do
    if g.entity.valid then g.entity.artillery_auto_targeting = g.auto end
  end
  v.guns_seen, v.guns_kept = nil, nil
end
-- The mode its owner had `gun` in: another engineer firing with it has it on manual for a while, and remembers what it was.
local function owners_mode(gun)
  for _, id in ipairs(util.engineer_order()) do
    local job = storage.engineers[id].job
    for _, v in ipairs({job or {}, job and job.volley or {}}) do
      for _, g in ipairs(v.guns_seen or {}) do if g.id == gun.unit_number then return g.auto end end
    end
  end
  return gun.artillery_auto_targeting
end
-- Each gun's mode as the owner had it, noted once; manual while the volley lasts, so every shell goes where a flare is aimed and is counted.
local function note_modes(v, guns)
  v.guns_seen = v.guns_seen or {}
  local noted = {}
  for _, g in ipairs(v.guns_seen) do noted[g.id] = true end
  for _, g in ipairs(guns) do
    if not noted[g.unit_number] then v.guns_seen[#v.guns_seen + 1] = {id = g.unit_number, entity = g, auto = owners_mode(g)} end
    g.artillery_auto_targeting = false
  end
end
local ACROSS = 2.5 -- tiles off the line from gun to flare that its shell flies within
-- Whether a gun has already fired at flare `f`, which stays on the ground while the shell flies: a shell on the line from a gun to
-- it that none of those already counted accounts for.
local function fired_on(e, v, f, guns)
  local shells = e.surface.find_entities_filtered{position = f, radius = f.dist + 16, type = "artillery-projectile"}
  local taken = {}
  local function claim(to)
    for _, g in ipairs(guns) do
      local from = g.position
      local dx, dy = to.x - from.x, to.y - from.y
      local len = math.sqrt(dx * dx + dy * dy)
      for i, p in ipairs(shells) do
        local x, y = p.position.x - from.x, p.position.y - from.y
        local along = (x * dx + y * dy) / len
        if not taken[i] and along >= 0 and along <= len + 2 and math.abs(x * dy - y * dx) / len <= ACROSS then
          taken[i] = true
          return true
        end
      end
    end
  end
  for _, s in ipairs(v.inflight) do claim(s) end
  return claim(f)
end
local function count_shell(v, f)
  v.shots, v.last_shot = v.shots + 1, game.tick
  v.inflight[#v.inflight + 1] = {x = f.x, y = f.y, land = game.tick + math.ceil(f.dist / SHELL_SPEED) + LAND_SLACK}
end
-- The flares looked at again: one a gun took is a shell in flight; one whose target is dead (or that waited too long) is taken away,
-- its shell counted if it was fired already.
local function follow_flares(e, v, targets, radius, guns)
  local live, flying = {}, {}
  v.inflight = v.inflight or {}
  for _, f in ipairs(v.live or {}) do
    if not f.entity.valid then
      count_shell(v, f)
    else
      local wanted = false
      for _, t in ipairs(targets) do
        if (t.x - f.x) ^ 2 + (t.y - f.y) ^ 2 <= (radius + 2) ^ 2 then wanted = true break end
      end
      -- (And what has come into the blast since it was put down: taken away before a gun takes it.)
      local blocked = M.blast_blocker(e, f, radius)
      if wanted and game.tick - f.tick < FLARE_MAX_AGE and not blocked then
        live[#live + 1] = f
      else
        if fired_on(e, v, f, guns) then
          count_shell(v, f)
          if blocked then v.under_shell = (v.under_shell or 0) + 1 end
        end
        f.entity.destroy()
      end
    end
  end
  for _, s in ipairs(v.inflight) do if s.land > game.tick then flying[#flying + 1] = s end end
  v.live, v.inflight = live, flying
end
local function report(rec, v, guns, targets, why)
  local shells, where = 0, nil
  for _, g in ipairs(guns) do shells = shells + ammo_count(g) end
  if targets[1] then where = {x = math.floor(targets[1].x), y = math.floor(targets[1].y)} end
  local unsafe, far, other, why_other = 0, 0, 0, nil
  for _, t in ipairs(targets) do
    if v.unsafe and v.unsafe[t.unit] then unsafe = unsafe + 1
    elseif v.refusals and v.refusals[t.unit] then other, why_other = other + 1, v.refusals[t.unit]
    elseif t.far then far = far + 1 end
  end
  return {guns_used = #guns, flares = v.flares, shells_fired = v.shots, group_size = v.total, targets_left = #targets, nearest_left = where,
    too_close_to_yours = unsafe > 0 and unsafe or nil, out_of_reach = far > 0 and far or nil,
    refused = other > 0 and {count = other, why = why_other} or nil,
    fired_with_yours_in_the_blast = v.under_shell and
      (v.under_shell .. " shell(s) were already flying when something of yours came into the blast: check what stands there") or nil, destroyed = v.total - #targets, shells_in_the_guns = shells,
    shells_in_my_pack = v.item and rec.entity.get_item_count(v.item) or nil, ended = why,
    note = v.total == 0 and "No nest or worm stands within " .. SEED .. " tiles of that point: nothing was fired at."
      or #targets > 0 and "Some nests or worms still stand; ask again for more shells or another way." or "Everything in the group round the target is destroyed."}
end
-- Walks to the empty gun it is going to (`v.going`), as `job`'s current walk, until it can reach it: the shells are in the pack.
local function walk_to_gun(rec, v, job)
  local gun = v.going
  if gun.valid and not rec.entity.can_reach_entity(gun) and game.tick - v.going_since < FEED_TICKS then
    local ok, done = pcall(function()
      job.current = job.current or jobs.kinds.walk.start(rec, {x = gun.position.x, y = gun.position.y})
      return jobs.kinds.walk.tick(rec, job.current)
    end)
    if not ok and type(done) == "table" and done.pending then error(done, 0) end
    if ok and done == nil then return end
  end
  if gun.valid and not rec.entity.can_reach_entity(gun) then
    v.missed = v.missed or {}
    local m = v.missed[gun.unit_number] or {n = 0}
    m.n, m.again = m.n + 1, game.tick + FEED_AGAIN
    v.missed[gun.unit_number] = m
  elseif gun.valid and v.missed then
    v.missed[gun.unit_number] = nil -- (reached: its tries count again from none)
  end
  v.going, job.current = nil, nil
  engineer.halt(rec)
end
-- Guns that ran out are filled from the pack: those within reach at once, then the nearest one out of it is walked to (near where it stands or
-- where the volley began: an evade may have taken it far). Returns whether one is to be tried again in a while.
local function feed(rec, v, guns, job)
  local e, empty, best, best_d = rec.entity, {}, nil, FEED_REACH
  for _, g in ipairs(guns) do if ammo_count(g) == 0 then empty[#empty + 1] = g end end
  if #empty == 0 then return end
  M.top_up_guns(rec, empty, v.item, TOP_UP_TO)
  if v.going or e.get_item_count(v.item) == 0 then return end
  local again = false
  for _, g in ipairs(empty) do
    local d = math.min(util.distance(e.position, g.position), util.distance(v.from, g.position))
    if ammo_count(g) == 0 and d < FEED_REACH and not e.can_reach_entity(g) then
      local m = v.missed and v.missed[g.unit_number]
      if m and m.n < FEED_TRIES and game.tick < m.again then again = true
      elseif not (m and m.n >= FEED_TRIES) and d < best_d then best, best_d = g, d end
    end
  end
  if best then v.going, v.going_since, job.current = best, game.tick, nil end
  return again
end
-- The force's guns on the surface, kept by the volley: searching the whole surface costs more the more of it is charted (4.7 ms
-- measured on a 40x40-chunk one, at every pass). Searched again every GUNS_AGAIN ticks (one placed meanwhile joins then) and as soon as one of them is gone.
local GUNS_AGAIN = 600
local function guns_of(e, v)
  local kept = v.guns_kept
  local fresh = kept and game.tick - kept.tick < GUNS_AGAIN and kept.surface == e.surface.index
  for _, g in ipairs(fresh and kept.guns or {}) do fresh = fresh and g.valid end
  if not fresh then
    kept = {tick = game.tick, surface = e.surface.index, guns = M.artillery_of(e)}
    v.guns_kept = kept
  end
  return kept.guns
end
-- One tick of the volley `v` run by `job`; it looks every PASS_EVERY ticks: nil while it goes on; at the end what it did ({ended, destroyed,
-- targets_left, ...}), with everything released. Fails (util.fail) when no gun is left or every shot is refused.
function V.step(rec, v, job)
  if v.going then walk_to_gun(rec, v, job) end
  if game.tick % PASS_EVERY ~= 0 then return nil end
  local e = rec.entity
  v.began, v.flares, v.shots = v.began or game.tick, v.flares or 0, v.shots or 0
  v.from = v.from or util.pos(e.position)
  v.group = v.group or V.group_of(e, v.target)
  v.total = v.total or #v.group
  local targets = standing(v)
  -- (Every gun that reaches the point or one of what stands: a group is chained nest to nest, past what the aimed one's guns reach.)
  local modifier, reach, used = e.force.artillery_range_modifier or 0, {}, {}
  for i, g in ipairs(guns_of(e, v)) do
    local _, manual = M.ranges(g, modifier)
    local p = g.position
    reach[i] = {gun = g, x = p.x, y = p.y, r2 = manual * manual}
    used[i] = (p.x - v.target.x) ^ 2 + (p.y - v.target.y) ^ 2 <= reach[i].r2
  end
  for _, t in ipairs(targets) do
    t.far = true
    for i, a in ipairs(reach) do
      if (t.x - a.x) ^ 2 + (t.y - a.y) ^ 2 <= a.r2 then t.far, used[i] = false, true end
    end
  end
  local guns = {}
  for i, a in ipairs(reach) do if used[i] then guns[#guns + 1] = a.gun end end
  if #guns == 0 then util.fail("The artillery that reached " .. serpent.line(util.pos(v.target)) .. " is gone") end
  note_modes(v, guns)
  local radius = blast_of(v.item, guns)
  follow_flares(e, v, targets, radius, guns)
  local function done(why)
    if v.going then job.current = nil engineer.halt(rec) end
    V.release(v)
    return report(rec, v, guns, targets, why)
  end
  if #targets == 0 then return done("everything in the group round the target is destroyed") end
  if game.tick - v.began > LONGEST then return done("time ran out (20 minutes)") end
  -- (Before the idle check: after a long interruption the walk back to an empty gun is tried first.)
  local again = v.item and feed(rec, v, guns, job)
  if game.tick - math.max(v.began, v.last_shot or 0, v.going_since or 0) > IDLE then return done("no gun fired for 3 minutes") end
  local busy, free = #v.live > 0 or #v.inflight > 0 or v.going ~= nil, 0
  for _, g in ipairs(guns) do if ammo_count(g) > 0 then free = free + 1 end end
  if free == 0 and not busy and not again then
    return done(v.item and e.get_item_count(v.item) > 0 and "the guns are empty and I couldn't get to them with the shells in my pack" or "the shells ran out")
  end
  free = free - #v.live
  if free <= 0 then return nil end
  local points, aimable = aim_points(v, targets, free, radius)
  if #points == 0 and not busy and aimable == 0 then return done("nothing left to aim at") end
  local nearest = math.huge
  for _, g in ipairs(guns) do nearest = math.min(nearest, util.distance(g.position, v.target)) end
  for _, pt in ipairs(points) do
    local keep, there = {}, {}
    for _, a in ipairs(reach) do
      -- (Loaded ones: with none yet, the point waits for a shell, it isn't refused.)
      if ammo_count(a.gun) > 0 and (pt.x - a.x) ^ 2 + (pt.y - a.y) ^ 2 <= a.r2 then there[#there + 1] = a.gun end
    end
    -- (Refused: that one is left out, under its own reason, the others go on; every one refused is the caller's failure.)
    local blocked = #there > 0 and M.blast_blocker(e, pt, M.shell_blast(rec, there))
    if #there == 0 then
    elseif blocked then
      v.unsafe = v.unsafe or {}
      v.unsafe[pt.unit] = true
      v.refused = blocked
    else
      local ok, result = pcall(M.artillery, rec, {mode = "fire", x = pt.x, y = pt.y, keep = keep, guns = there})
      if not ok then
        util.unexpected("artillery volley", result)
        v.refusals = v.refusals or {}
        v.refused = type(result) == "table" and result.message or tostring(result)
        v.refusals[pt.unit] = v.refused
      end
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
