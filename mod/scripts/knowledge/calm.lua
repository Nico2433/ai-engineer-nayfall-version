-- Whether enemies are near enough to matter for what is to be done somewhere: the one engine that says so. Who asks names the
-- purpose, never a radius. A purpose's figure (tiles) is the least a unit or a nest counts at; a unit that shoots farther counts at
-- its own reach and AROUND. A worm or an enemy's gun counts at its own reach and AROUND alone: it stands where it stands.
-- The one place for these figures. What the vanilla enemies reach, read from their prototypes, to size them against: a biter or
-- spitter sees 30 and runs 9 to 18 tiles a second; a spitter shoots 13 to 16; a worm 25, 30, 38 or 48. A new question is a new
-- name here, with what its size covers.
local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local calm_round = require("scripts.knowledge.calm_round")
local gunproto = require("scripts.core.gun_proto")
local way = require("scripts.knowledge.calm_walk")
local estimate = way.estimate
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")

local M = {}

M.stuck = 30 -- (walking, stuck) it gives the walk up sooner: within a biter's sight, they are on their way
M.turret = 35 -- a turret is reloaded or upgraded, and the turrets that fight beside it: past a biter's sight, short of a big worm
M.gear = 45 -- crafting, fetching, loading its own gun: 10 past a turret's, so there is time to finish; short of a behemoth worm
M.shelter = 40 -- (lightning) it goes for the rod's cover only with nothing this near
M.replace = 40 -- a mined-out or worn machine is replaced
M.turn_back = 40 -- a trip it started by itself turns back from units this near
M.chase = 40 -- enemies on it: a fetch or restock toward them is left off
M.mine = 24 -- a mine job stops: biters that see it, two seconds off
M.take = 48 -- it takes what it came for and goes on: nests too, and worms up to a behemoth's reach
M.corpse = 50 -- (walking through) no trip to the corpse past this: a herd 40 off the way is no way in
M.withdraw = 60 -- it leaves the fight: the widest a fight looks
M.stand = 75 -- a turret is to stand: a behemoth worm's reach and what danger keeps beyond it, and the spot search round the place
M.ghosts = 80 -- a chunk to build in is plainly clear: a behemoth worm's reach and half a chunk past it
M.give_back = 80 -- the kit is given back to the chest: nothing is urgent about it, so only when all is quiet

local STEP_BACK = 8 -- tiles between the spots tried short of a deadly one
local AROUND = 8 -- tiles past an enemy's own reach: the engineer's next steps, not the enemy's
-- (An artillery turret's reach is no matter of standing near: it would make every look a look at half the map.)
local ARMS = {"unit", "turret", "ammo-turret", "electric-turret", "fluid-turret"}
local GUNS = {table.unpack(ARMS, 2)}
local THIN = 3 -- tiles between the points of a path that are judged: a path has one a tile, and each is a look at every gun

local function range_of(proto)
  local ok, ap = pcall(gunproto.attack, proto)
  return ok and ap and ap.range or 0
end

-- The farthest any worm or enemy gun ("guns"), any unit ("units") and any unit sees ("sight"), that a force hostile to `force` has anywhere reaches, AROUND with
-- it, when that is past `least`; else `least`: how wide a look past a figure has to be, and only for those kinds. (Only what they
-- have: one mod's gun of 224 tiles, which nobody but players builds, made every look five times as wide.)
-- (Which kinds they have is asked of every kind each time: kept, as long as who is about is.)
local reaching -- the kinds that reach anywhere, by class, the farthest first
local KEPT = {guns = 600, units = 30, sight = 30}
local read_far
local function far(force, class, least)
  -- (Of no surface: 0.)
  return enemies.kept("0|" .. force.index .. "|" .. class .. "," .. least, KEPT[class], function() return read_far(force, class, least) end)
end

function read_far(force, class, least)
  if not reaching then
    reaching = {guns = {}, units = {}, sight = {}}
    for _, t in ipairs(ARMS) do
      local list = reaching[t == "unit" and "units" or "guns"]
      for name, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = t}}) do
        list[#list + 1] = {name = name, reach = range_of(p) + AROUND}
        if t == "unit" then reaching.sight[#reaching.sight + 1] = {name = name, reach = p.vision_distance or 0} end
      end
    end
    for _, list in pairs(reaching) do table.sort(list, function(a, b) return a.reach > b.reach or a.reach == b.reach and a.name < b.name end) end
  end
  local hostile = {}
  for _, name in ipairs(enemies.forces(force)) do hostile[#hostile + 1] = game.forces[name] end
  for _, kind in ipairs(reaching[class]) do
    if kind.reach <= least then return least end
    for _, f in ipairs(hostile) do
      if f.get_entity_count(kind.name) > 0 then return kind.reach end
    end
  end
  return least
end

-- The first hostile to `force` that counts at `at` for `purpose` (a name of M's), of `types` (default: all); nil: calm.
-- `attacking`: only those that would attack it (enemies.attackers), not the idle biters of a peaceful map or a cease-fire.
function M.foe(surface, force, at, purpose, types, attacking)
  local figure, moving, fixed, among = M[purpose], {}, {}, nil
  if attacking then
    among = {}
    for _, name in ipairs(enemies.attackers(surface, force)) do among[name] = true end
    if not next(among) then return nil end
  end
  local function counts(f) return not among or among[f.force.name] end
  assert(type(figure) == "number", "calm: no such purpose: " .. tostring(purpose))
  for _, t in ipairs(types or enemies.HOSTILE_TYPES) do
    local list = enemies.is_gun(t) and t ~= "character" and fixed or moving
    list[#list + 1] = t
  end
  if moving[1] and enemies.any_near(surface, force, at, figure, moving) then
    for _, f in ipairs(enemies.near(surface, force, at, figure, moving)) do
      if counts(f) then return f end
    end
  end
  -- (Worms and guns by their own reach alone, whatever the figure; units past it only when some kind reaches that far.)
  for class, list in pairs({guns = fixed, units = moving}) do
    local reach = list[1] and far(force, class, class == "guns" and 0 or figure) or 0
    if (class == "guns" or reach > figure) and reach > 0 then
      for _, f in ipairs(enemies.near(surface, force, at, reach, list)) do
        local range = range_of(f.prototype)
        if range > 0 and counts(f) and geometry.distance(f.position, at) <= range + AROUND and (not enemies.is_gun(f.type) or enemies.can_fire(f)) then
          return f
        end
      end
    end
  end
end

-- The enemies about the way from where `e` stands to `to`, each once, of the forces that would attack it: read once for every
-- question about that way. `path`: the points of the path walked there, when it is judged; those about it too. Nil: nobody.
local function about(e, to, path)
  local attackers = {}
  for _, name in ipairs(enemies.attackers(e.surface, e.force)) do attackers[name] = true end
  if not next(attackers) then return nil end
  local from = e.position
  local radius = far(e.force, "guns", far(e.force, "units", far(e.force, "sight", M.corpse)))
  local d = geometry.distance(from, to)
  local steps = math.max(1, math.ceil(d / radius))
  -- (Circles `radius` apart and this wide cover everything within `radius` of the way, halfway between two of them too.)
  local band = radius * 1.12
  local list, seen = {}, {}
  local function take(found)
    for _, f in ipairs(found) do
      if not seen[f.unit_number] and attackers[f.force.name] then
        seen[f.unit_number], list[#list + 1] = true, f
      end
    end
  end
  local somebody = enemies.somebody(e.surface, e.force)
  for i = 0, steps do
    local at = geometry.toward(from, to, d * i / steps)
    if somebody(at, band) and enemies.any_near(e.surface, e.force, at, band) then take(enemies.near(e.surface, e.force, at, band)) end
  end
  -- (And the guns that reach the path walked, where it leaves that way: guns alone are judged along it.)
  if path then
    local reach, since = math.max(far(e.force, "guns", 0), AROUND), 0
    local function read(at) take(enemies.near(e.surface, e.force, at, reach * 1.12, GUNS)) end
    for i = 2, #path do
      local a, b = path[i - 1], path[i]
      local leg = geometry.distance(a, b)
      for along = reach - since, leg, reach do read(geometry.toward(a, b, along)) end
      since = (since + leg) % reach
    end
    read(path[#path])
  end
  return list[1] and list or nil
end

local function judged(e, to, back, list, path, had)
  if not list then return "safe", {damage = 0, pool = e.health + threat.shield_of(e)} end
  local v = estimate(e, to, back, list, path, had)
  if v.deadly or v.damage > v.pool then return "death", v end
  if v.units + v.guns + v.nests + v.unknown > 0 then return "risky", v end
  return "safe", v
end

-- "safe", "risky" (something reaches it on the way) or "death" (it passes all it has, on the kindest assumptions) for a walk of the
-- body `e` to `to` as it is now; `back`: and out again; `path`: its worms and turrets along these points, not the straight way.
-- With the figures (calm_walk) when it isn't safe. `had`: judged with this carried (calm_walk).
local function walk(e, to, back, path, had)
  if path then
    local points = {path[1]}
    for i = 2, #path do
      if i == #path or geometry.distance(points[#points], path[i]) >= THIN then points[#points + 1] = path[i] end
    end
    path = points
  end
  return judged(e, to, back, about(e, to, path), path, had)
end

-- What a way costs, for no asker in particular: walk's answer. `about`: `back`, `path` (as walk's), `foes` (who is about it,
-- already read), `bare`: as with its guns empty (one that runs isn't shooting at full speed).
-- `from` with `tiles`: only how long the way from there is (`answer.tiles`), round what stands and reaches the straight one
-- (calm_round), however it is judged from where `e` is.
local ROUNDS = 4 -- worms and guns gone round on one way
local function tiles(e, from, to)
  local legs = {from, to}
  for _ = 1, ROUNDS do
    local found
    for i = 1, #legs - 1 do
      local a, b = legs[i], legs[i + 1]
      local d, line = geometry.distance(a, b), {}
      for k = 0, math.ceil(d) do line[#line + 1] = {position = geometry.toward(a, b, math.min(k, d))} end
      local by = calm_round.way_round(e.surface, e.force, line, a, b)
      if by then table.insert(legs, i + 1, by) found = true break end
    end
    if not found then break end
  end
  local sum = 0
  for i = 2, #legs do sum = sum + geometry.distance(legs[i - 1], legs[i]) end
  return sum
end
function M.way(e, to, about_way)
  local o = about_way or {}
  if o.tiles then
    local verdict, figures = M.way(e, to, {back = o.back, bare = o.bare, foes = o.foes, path = o.path})
    figures.tiles = tiles(e, o.from or e.position, to)
    return verdict, figures
  end
  local had
  if o.bare then
    had = way.carries(e)
    had.rounds = {}
  end
  if o.foes then return judged(e, to, o.back, o.foes, o.path, had) end
  return walk(e, to, o.back, o.path, had)
end

-- How many of the units in `list` are within `margin` of the straight way from `from` to `to`.
local function units_by(from, to, list, margin)
  local n, length = 0, geometry.distance(from, to)
  for _, f in ipairs(list or {}) do
    if enemies.is_roaming(f.type) then
      local along = math.max(0, math.min(length, (geometry.along(from, to, f.position))))
      if geometry.distance(f.position, geometry.toward(from, to, along)) <= margin then n = n + 1 end
    end
  end
  return n
end

-- The warning of an order that goes by a risky way. From three quarters of what it can take, it says it may well die there, and
-- what would help: nothing asks and nothing is refused.
local function warning(v)
  if v.damage < 0.75 * v.pool then return "A risky way: " .. M.seen(v) end
  return "A risky way, and it may well kill me: " .. M.seen(v) .. ". What would help: " .. M.would_help(v)
end

-- A trip of the body `e` to `to` and out again, as it is now, by who starts it: `own`, the mod by itself, which goes only a safe way
-- with nobody that would attack within `corpse` of it; an order goes any way but a sure death. `died`: the figures a trip there that
-- ended in death was judged by, or nil; the same way with the same body isn't gone twice. Returns why it isn't begun (nil: it is):
-- "units", "death", "died" or "risky"; the figures; and that in words, which for an order begun by a risky way is the warning.
local function trip(e, to, own, died)
  local list = about(e, to)
  local level, v = judged(e, to, true, list)
  v.had = way.carries(e)
  local n = own and units_by(e.position, to, list, M.corpse) or 0
  if n > 0 then
    return "units", v, "deadly: " .. n .. " hostile units near the corpse or on the way (within " .. M.corpse .. " tiles)"
  end
  if level == "death" then return level, v, "sure death (" .. M.seen(v) .. ")" end
  if level == "safe" then return nil, v end
  -- (Stronger too: what it has on pays less on this way than what it had on then would.)
  if died and not M.changed(died, v) and not (died.had and v.damage < 0.9 * estimate(e, to, true, list, nil, died.had).damage) then
    local so = "nothing it goes by has changed"
    if v.damage * 0.9 > died.damage then
      so = (died.damage > 0 and "it looked better then (about " .. math.ceil(died.damage) .. " damage)" or "it looked safe then") ..
        " and looks worse now"
    end
    return "died", v, "I died on that very trip: " .. so .. " (" .. M.seen(v) .. ")"
  end
  if own then return level, v, "a risky way (" .. M.seen(v) .. ")" end
  return nil, v, warning(v)
end

-- Whether anything has changed since a trip with the figures `was` ended in death: what it would take or what it can.
-- (What it can take is compared body to body: a way's `pool` counts what heals for as long as the way hurts, so a worse way read as a
-- stronger body.)
function M.changed(was, now)
  local before, today = was.pool, now.pool
  if was.had and was.had.takes and now.had then before, today = was.had.takes, now.had.takes end
  return now.damage < was.damage * 0.9 or today > before * 1.1
end

-- What was seen on a way that isn't safe, in a line.
function M.seen(v)
  local parts = {}
  if v.units > 0 then parts[#parts + 1] = v.units .. " enemy units" end
  if v.guns > 0 then parts[#parts + 1] = v.guns .. " worms or turrets" end
  if v.nests > 0 then parts[#parts + 1] = v.nests .. " nests whose units aren't out yet" ..
    (v.nest and (" (" .. v.nest.name .. (v.nest.sends and (", which sends " .. v.nest.sends) or "") .. ")") or "") end
  if v.unknown > 0 then parts[#parts + 1] = v.unknown .. " enemies whose harm can't be read" end
  local near = v.nearest and (", the nearest (" .. v.nearest.name .. ") " .. math.floor(v.nearest.away) .. " tiles from there") or ""
  return table.concat(parts, " and ") .. near .. "; about " .. math.ceil(v.damage) .. " damage against its " .. math.floor(v.pool) .. " (seen now)"
end
-- What would make a way with the figures `v` possible. (One whose harm can't be read is deadly whatever it wears.)
function M.would_help(v)
  if v.deadly then return "a vehicle, or another way round" end
  return "armor, a vehicle, the nests cleared first (clear), or waiting for the units to go"
end

-- A spot on the straight way to `to`, as far along as can be found, where the walk isn't death and nothing has it in reach that is
-- nearer to it than here: a worm's or gun's reach, or a unit's and a second's run for one not on it yet. Or nil. Found by halving, as each try costs a walk: it may not be the farthest that would do.
-- Never one past a sure death: the reach rule keeps it from stopping inside a worm's circle (where `judged`, which counts only the
-- walking, may pass it), and a spot past the whole circle has all of it in its `judged` walk.
function M.short_of(e, to)
  local from, list = e.position, about(e, to)
  local d = geometry.distance(from, to)
  local reaching = {}
  for _, f in ipairs(list or {}) do
    local here, reach = geometry.distance(from, f.position), range_of(f.prototype)
    local gun = f.type ~= "character" and enemies.is_gun(f.type)
    if not gun and enemies.moves(f.type) then
      local ok, speed = pcall(function() return f.prototype.speed end)
      reach = reach + (ok and speed and speed * 60 or 0)
      if here > reach then reaching[#reaching + 1] = {at = f.position, reach = reach, here = here} end
    elseif gun and enemies.can_fire(f) then
      reaching[#reaching + 1] = {at = f.position, reach = reach, here = here}
    end
  end
  local function holds(spot)
    for _, f in ipairs(reaching) do
      local away = geometry.distance(spot, f.at)
      if away <= f.reach and away < f.here then return false end
    end
    return judged(e, spot, false, list) ~= "death"
  end
  local low, high, found = 1, math.floor(d / STEP_BACK), nil
  while low <= high do
    local mid = math.floor((low + high) / 2)
    local spot = geometry.toward(from, to, d - mid * STEP_BACK)
    spot = e.surface.find_non_colliding_position(e.name, spot, 4, 0.5) or spot -- (asked of where it would stand)
    if holds(spot) then found, high = spot, mid - 1 else low = mid + 1 end
  end
  return found
end

local function at(p) return math.floor(p.x) .. ", " .. math.floor(p.y) end

-- The answer to an order to go to `to`: where it goes, and the line the reply says when that isn't a safe way; nil and why not
-- when it is sure death. `short`: it may stop at the last spot short of one that is (a walk to look at something).
local function ordered(e, to, short)
  local level, v = walk(e, to)
  if level == "safe" then return to end
  if level == "risky" then return to, warning(v) end
  local spot = short and M.short_of(e, to)
  if spot and geometry.distance(spot, e.position) >= STEP_BACK then
    -- (Said from where it stops, not from where it was sent.)
    local nearest
    for _, f in ipairs(about(e, to) or {}) do
      local away = geometry.distance(spot, f.position)
      if not nearest or away < nearest.away then nearest = {name = f.name, away = away} end
    end
    v.nearest = nearest
    return spot, "I stop at " .. at(spot) .. ", short of " .. at(to) .. ": past it is sure death (" .. M.seen(v) .. ")"
  end
  return nil, at(to) .. " is sure death: " .. M.seen(v) .. ". What would make it possible: " .. M.would_help(v)
end

-- May the body go to `to`? By `who` asks: "order" (a player's or the model's: unless it is sure death, told when risky; `short`:
-- as far as isn't), "work" (the mod's own on the way of its job: unless sure death; `back`), "trip" (one that can wait: its
-- corpse, its left pack; only a safe way, `asked`: ordered, any way but sure death; `died`: what a trip that ended so was judged
-- by). The answer: `go`, `code` (what speaks against it: "death", "risky", "near", "died"; "risky" is nothing against work), `by`
-- (where an order goes), `words`, `v` (the figures). Changes nothing.
function M.may(e, to, who, about_way)
  local o = about_way or {}
  if who == "order" then
    local spot, line = ordered(e, to, o.short)
    return {go = spot ~= nil, code = not spot and "death" or line and "risky" or nil, by = spot, words = line}
  end
  if who == "trip" then
    local stop, v, words = trip(e, to, not o.asked, o.died)
    return {go = stop == nil, code = stop == "units" and "near" or stop, v = v, words = words}
  end
  assert(who == "work", "calm: no such asker: " .. tostring(who))
  local level, v = walk(e, to, o.back)
  return {go = level ~= "death", code = level ~= "safe" and level or nil, v = v}
end

-- Where a trip that turns back goes: the nearest loaded turret of its own that it can walk to, else `from`, the way it came.
local REFUGE = 100
function M.refuge(e, from)
  local best, best_d
  for _, t in ipairs(arms.defenders(e.surface, e.force, e.position, REFUGE)) do
    local d = geometry.distance(t.position, e.position)
    if (not best_d or d < best_d) and walk(e, t.position) ~= "death" then best, best_d = t.position, d end
  end
  return best or from
end

-- No gun of the body's has ammo, in it or in the pack: the pack's goes in when it is needed.
local function unarmed(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #guns do
    if guns[i].valid_for_read and ammo[i].valid_for_read then return false end
  end
  return not arms.slot_unloaded(e)
end
-- Tiles a second of `f`, when it moves faster than `e` runs; else nil.
local function faster_than(e, f)
  local ok, speed = pcall(function() return f.prototype.speed end)
  if ok and speed and enemies.moves(f.type) and speed > e.character_running_speed then return speed * 60 end
end
-- What an order to walk to `to` says before leaving, unarmed with something faster than it known near the way; nil otherwise.
function M.outrun(e, to)
  if e.vehicle or not unarmed(e) then return nil end
  for _, f in ipairs(about(e, to) or {}) do
    if faster_than(e, f) then
      return "I'm unarmed: whatever sees me there follows me and I can't outrun it (a gun with rounds or a vehicle would solve it)"
    end
  end
end
-- Unarmed, a faster unit seen that would catch it before it reached its nearest loaded turret, and that turret farther at the
-- end of the way than now: the turret, to go back to now rather than at the first bite.
local BACK = 400
local function outrun_back(e, to)
  if e.vehicle or not unarmed(e) then return nil end
  local turret = geometry.nearest(arms.defenders(e.surface, e.force, e.position, BACK), e.position)
  if not turret then return nil end
  local back = geometry.distance(e.position, turret.position)
  if geometry.distance(to, turret.position) <= back then return nil end
  local run = e.character_running_speed * 60
  for _, f in ipairs(enemies.near(e.surface, e.force, e.position, M.corpse, enemies.ROAMING_TYPES)) do
    local theirs = faster_than(e, f)
    if theirs and geometry.distance(e.position, f.position) <= theirs * back / run then
      return turret.position, "Turned back: I'm unarmed, " .. f.name .. " are faster than me and my loaded turrets only get farther this way"
    end
  end
end

-- On the way of a walk that set out from `set_out`, asked at every look: what is about comes closer, and its health goes.
-- `back`: it comes back the same way. `own`: a trip the mod started by itself, which doesn't go near anybody that would attack.
-- `path`: gives the points of the path it walks, for a walk whose worms and turrets are judged along it.
-- Nil: go on; else where to get back to, why, and for its own trip the place of a worm or turret that reaches the path, if one does.
local LOOK = 30
local PATH_LOOK = 4 * LOOK -- a long path is judged whole this often: at every look it costs twice what the straight way does
local PATH_NEAR = 150 -- points of a path, one a tile or so, judged for worms and turrets at every other look
function M.turns(e, set_out, to, back, own, path)
  if game.tick % LOOK ~= 0 then return nil end
  if own then
    if M.foe(e.surface, e.force, e.position, "turn_back", enemies.ROAMING_TYPES, true) then
      return M.refuge(e, set_out), "Turned back: hostile units came near"
    end
  else
    local turret, why = outrun_back(e, to)
    if turret then return turret, why end
  end
  local points = path and path()
  if points and game.tick % PATH_LOOK ~= 0 then
    for i = #points, PATH_NEAR + 1, -1 do points[i] = nil end
  end
  local level, v = walk(e, to, back, points)
  -- (Its own trip was begun with nothing that reaches the way: a worm or turret that reaches the path ends that.)
  local gun = own and points and level ~= "safe" and v.guns > 0 and v.gun or nil
  if level == "death" then
    return M.refuge(e, set_out), "Turned back: going on is sure death (" .. M.seen(v) .. ")", gun
  end
  if not gun then return nil end
  return M.refuge(e, set_out), "Turned back: a worm or turret reaches the way there (" .. M.seen(v) .. ")", gun
end

-- Whether a worm or turret that would attack `e` and can fire stands at `place`.
function M.gun_at(e, place)
  local among = {}
  for _, name in ipairs(enemies.attackers(e.surface, e.force)) do among[name] = true end
  for _, f in ipairs(enemies.near(e.surface, e.force, place, 1, GUNS)) do
    if among[f.force.name] and enemies.can_fire(f) then return true end
  end
  return false
end

-- The same where `entity` stands, for its force: yes or no.
function M.at(entity, purpose, types, attacking)
  return M.foe(entity.surface, entity.force, entity.position, purpose, types, attacking) ~= nil
end

return M
