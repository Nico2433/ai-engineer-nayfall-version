-- Whether enemies are near enough to matter for what is to be done somewhere: the one engine that says so. Who asks names the
-- purpose, never a radius. A purpose's figure (tiles) is the least a unit or a nest counts at; a unit that shoots farther counts at
-- its own reach and AROUND. A worm or an enemy's gun counts at its own reach and AROUND alone: it stands where it stands.
-- The one place for these figures. What the vanilla enemies reach, read from their prototypes, to size them against: a biter or
-- spitter sees 30 and runs 9 to 18 tiles a second; a spitter shoots 13 to 16; a worm 25, 30, 38 or 48. A new question is a new
-- name here, with what its size covers.
local words = require("scripts.words.init")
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
M.take_up = 40 -- a dead nest's turrets are taken up: a wave this near is let fall to them first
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
M.give_back = 80 -- a trip nothing is urgent about, so only when all is quiet: the kit given back, a siege's support fetched

local STEP_BACK = 8 -- tiles between the spots tried short of a deadly one
local AROUND = 8 -- tiles past an enemy's own reach: the engineer's next steps, not the enemy's
-- (An artillery turret's reach is no matter of standing near: it would make every look a look at half the map.)
local ARMS = {"unit", "turret", "ammo-turret", "electric-turret", "fluid-turret"}
local GUNS = {table.unpack(ARMS, 2)}
local THEIRS = {} -- (a worm's type is "turret")
for _, t in ipairs(GUNS) do if t ~= "turret" then THEIRS[#THEIRS + 1] = t end end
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

-- A reading of the worms and turrets about the path through `points`, not yet done: the circles that cover all within the
-- farthest reach of it, and what they hold, each once.
local function reading(e, points)
  local reach, since, spots = math.max(far(e.force, "guns", 0), AROUND), 0, {}
  for i = 2, #points do
    local a, b = points[i - 1], points[i]
    local leg = geometry.distance(a, b)
    for along = reach - since, leg, reach do spots[#spots + 1] = geometry.toward(a, b, along) end
    since = (since + leg) % reach
  end
  spots[#spots + 1] = points[#points]
  return {tick = game.tick, points = points, spots = spots, radius = reach * 1.12, next_spot = 1, list = {}, seen = {}}
end

-- Reads `n` more of its circles; true once all are read.
local function read(e, r, n)
  local upto = math.min(#r.spots, r.next_spot + n - 1)
  for i = r.next_spot, upto do
    for _, f in ipairs(enemies.near(e.surface, e.force, r.spots[i], r.radius, GUNS)) do
      if not r.seen[f.unit_number] then r.seen[f.unit_number], r.list[#r.list + 1] = true, f end
    end
  end
  r.next_spot = upto + 1
  return upto == #r.spots
end

-- The worms and turrets about the path through `points`, each once.
local function guns_by(e, points)
  local r = reading(e, points)
  read(e, r, #r.spots)
  return r.list
end

-- The forces that would attack `e`, as a set; nil: none would.
local function hostile(e)
  local among = {}
  for _, name in ipairs(enemies.attackers(e.surface, e.force)) do among[name] = true end
  return next(among) and among or nil
end

-- The enemies about the way from where `e` stands to `to`, each once, of the forces that would attack it: read once for every
-- question about that way. `path`: the points of the path walked there, when it is judged; those about it too. Nil: nobody.
local function about(e, to, path, guns)
  local attackers = hostile(e)
  if not attackers then return nil end
  local from = e.position
  local radius = far(e.force, "guns", far(e.force, "units", far(e.force, "sight", M.corpse)))
  local d = geometry.distance(from, to)
  local steps = math.max(1, math.ceil(d / radius))
  -- (Circles `radius` apart and this wide cover everything within `radius` of the way, halfway between two of them too.)
  local band = radius * 1.12
  local list, seen = {}, {}
  local function take(found)
    for _, f in ipairs(found) do
      if f.valid and not seen[f.unit_number] and attackers[f.force.name] then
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
  if path then take(guns or guns_by(e, path)) end
  return list[1] and list or nil
end

-- The points of `path` at least THIN apart, its end with them.
local function thinned(path)
  local points = {path[1]}
  for i = 2, #path do
    if i == #path or geometry.distance(points[#points], path[i]) >= THIN then points[#points + 1] = path[i] end
  end
  return points
end

local function judged(e, to, back, list, path, had, stay, after)
  if not list then return "safe", {damage = 0, pool = e.health + threat.shield_of(e)} end
  local v = estimate(e, to, back, list, path, had, stay, after)
  if v.deadly or v.damage > v.pool then return "death", v end
  if v.units + v.guns + v.nests + v.unknown > 0 then return "risky", v end
  return "safe", v
end

-- "safe", "risky" (something reaches it on the way) or "death" (it passes all it has, on the kindest assumptions) for a walk of the
-- body `e` to `to` as it is now; `back`: and out again; `path`: its worms and turrets along these points, not the straight way.
-- With the figures (calm_walk) when it isn't safe. `had`: judged with this carried; `stay`: seconds worked there (calm_walk).
local function walk(e, to, back, path, had, stay, after)
  if path then path = thinned(path) end
  return judged(e, to, back, about(e, to, path), path, had, stay, after)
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

-- Three quarters of what it can take: an order is told it may well die there, the mod's own work doesn't set out.
local MUCH = 0.75
-- And so many units at once it doesn't go among, whatever the count says, which is the kindest there is: played, half of those let go among ten
-- and more died in the middle of a game, and nearly all late in one.
local CROWD = 10
-- Whether what comes on a way is more than the mod's own work goes by: `v`, the way's figures.
local function past_work(v) return (v.crowd or 0) >= CROWD or v.damage >= MUCH * v.pool end

-- The warning of an order that goes by a risky way. From three quarters of what it can take, it says it may well die there, and
-- what would help: nothing asks and nothing is refused.
local function warning(v)
  if v.damage < MUCH * v.pool then return "A risky way: " .. M.seen(v) end
  return "A risky way, and it may well kill me: " .. M.seen(v) .. ". What would help: " .. M.would_help(v)
end

-- A trip of the body `e` to `to` and out again, as it is now, by who starts it: `own`, the mod by itself, which goes only a safe way
-- with nobody that would attack within `corpse` of it; an order goes any way but a sure death. `died`: the figures a trip there that
-- ended in death was judged by, or nil; the same way with the same body isn't gone twice. Returns why it isn't begun (nil: it is):
-- "units", "death", "died" or "risky"; the figures; and why as words.say takes it (the warning, for an order begun by a risky way).
local function trip(e, to, own, died)
  local list = about(e, to)
  local level, v = judged(e, to, true, list)
  v.had = way.carries(e)
  local n = own and units_by(e.position, to, list, M.corpse) or 0
  if n > 0 then
    return "units", v, {code = "trip_units", n = n, within = M.corpse}
  end
  if level == "death" then return level, v, {code = "trip_sure_death", because = M.sight(v)} end
  if level == "safe" then return nil, v end
  -- (Stronger too: what it has on pays less on this way than what it had on then would.)
  if died and not M.changed(died, v) and not (died.had and v.damage < 0.9 * estimate(e, to, true, list, nil, died.had).damage) then
    return "died", v, {code = "trip_died", worse = v.damage * 0.9 > died.damage, damage_then = died.damage, because = M.sight(v)}
  end
  if own then return level, v, {code = "trip_risky", because = M.sight(v)} end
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

-- What was seen on a way that isn't safe, as a reason: the figures of `v` that its line says.
function M.sight(v)
  return {code = "way_seen", units = v.units, guns = v.guns, nests = v.nests, nest = v.nest, unknown = v.unknown, nearest = v.nearest,
    damage = v.damage, pool = v.pool}
end
-- The same, in a line.
function M.seen(v) return words.say(M.sight(v)) end
-- What would make a way with the figures `v` possible, as a reason and in a line. (One whose harm can't be read is deadly
-- whatever it wears.)
function M.help(v) return {code = "way_help", deadly = v.deadly and true or nil} end
function M.would_help(v) return words.say(M.help(v)) end

-- A spot on the straight way to `to`, as far along as can be found, where the walk isn't death and nothing has it in reach that is
-- nearer to it than here: a worm's or gun's reach, or a unit's and a second's run for one not on it yet. Or nil. Found by halving, as each try costs a walk: it may not be the farthest that would do.
-- Never one past a sure death: the reach rule keeps it from stopping inside a worm's circle (where `judged`, which counts only the
-- walking, may pass it), and a spot past the whole circle has all of it in its `judged` walk. `too`: `to` itself will do as well.
function M.short_of(e, to, too)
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
  local low, high, found = too and 0 or 1, math.floor(d / STEP_BACK), nil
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
local function ordered(e, to, short, stay, back)
  local level, v = walk(e, to, back, nil, nil, stay)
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
  return nil, {code = "order_death", x = math.floor(to.x), y = math.floor(to.y), because = M.sight(v), help = M.help(v)}, v
end

-- A clear's and a reload's rows stop at where a gun's reach ends, whatever it would cost: its range and the walker's margin.
local LEAST = 16 -- tiles: a nest has no range, and a clear keeps this far off one
function M.reach(f) return math.max(range_of(f.prototype), LEAST) + way.MARGIN end
local WORMS = {"turret"}
-- The worms that would attack `e` and that its next steps could touch, each {x, y, r}: asked of the ground once in ten ticks,
-- however many steps are weighed (combat/defense_reaction.probe).
function M.worms_by(e)
  return enemies.kept("worms|" .. e.unit_number, 10, function()
    local out, among = {}, hostile(e)
    local wide = among and far(e.force, "guns", 0) or 0
    if wide == 0 then return out end
    for _, f in ipairs(enemies.near(e.surface, e.force, e.position, wide, WORMS)) do
      if among[f.force.name] then out[#out + 1] = {x = f.position.x, y = f.position.y, r = M.reach(f)} end
    end
    return out
  end)
end
-- The first of `foes`, but those in `but`, whose reach a leg of the way through `points` comes within. `from`: walking away from one
-- isn't passing it: for one already within its reach the limit is 4 short of where it stands, and never inside its range for one
-- that stands outside that. From outside the reach the limit stays whole.
local function passed(points, foes, but, from)
  local within = {}
  for _, f in ipairs(foes) do
    if not (but and but[f.unit_number]) then
      local reach = M.reach(f)
      local d = from and geometry.distance(from, f.position)
      if d and d < reach then
        local range = reach - way.MARGIN
        reach = d < range and d - 4 or math.max(d - 4, range)
      end
      within[#within + 1] = {thing = f, reach = reach}
    end
  end
  for i = 2, #points do
    for _, w in ipairs(within) do
      if geometry.to_segment(w.thing.position, points[i - 1], points[i]) < w.reach then return w.thing end
    end
  end
end
-- "clear": `path`, the points of the walk from where it stands, passes no nest or worm but those of `but` (the group it dashes at,
-- {[unit number] = true}).
local function clear_row(e, o)
  local far = 0
  for _, p in ipairs(o.path) do far = math.max(far, geometry.distance(e.position, p)) end
  local thing = passed(o.path, enemies.near(e.surface, e.force, e.position, far + 50, enemies.BASE_TYPES), o.but, e.position)
  return {go = thing == nil, thing = thing}
end
-- "reload": neither `to` nor the way `path` to it, when given, is within reach of a worm or another's gun. (Units a reload weighs by
-- its own guns and the turrets': combat/reload_safety.) `theirs`: of another force's guns only, no worm's.
local function reload_row(e, to, o)
  local points = o.path or {to, to}
  local far = 0
  for _, p in ipairs(points) do far = math.max(far, geometry.distance(to, p)) end
  local thing = passed(points, enemies.near(e.surface, e.force, to, far + 64, o.theirs and THEIRS or GUNS))
  return {go = thing == nil, thing = thing}
end

-- The nearest ground out of every worm's and gun's reach for `e`, standing in one: ring by ring, straight away from what reaches it
-- first, then to each side, and by a way that takes it no farther into any. `kept`: the spot it is walking to, kept while it is still
-- out. Nil: it is in no reach, or there is none within OUT_MOST tiles.
local OUT_STEP, OUT_MOST, SHIFT = 3, 48, 2
function M.way_out(e, kept)
  local here = e.position
  local foes = enemies.near(e.surface, e.force, here, OUT_MOST + 64, GUNS)
  local thing = passed({here, here}, foes)
  if not thing then return nil end
  if kept and not passed({kept, kept}, foes) then return kept end
  -- (Each read once, and the spots then weighed by arithmetic: with 60 worms and none out of reach, `passed` a spot cost 6-8 ms.)
  local circles = {}
  for i, f in ipairs(foes) do circles[i] = {at = f.position, r = M.reach(f)} end
  local function inside(p, by)
    for _, c in ipairs(circles) do if geometry.distance(p, c.at) < c.r - by then return true end end
  end
  local away = math.atan2(here.y - thing.position.y, here.x - thing.position.x)
  for d = OUT_STEP, OUT_MOST, OUT_STEP do
    for _, turn in ipairs({0, 45, -45, 90, -90, 135, -135}) do
      local a = away + math.rad(turn)
      local spot = {x = here.x + d * math.cos(a), y = here.y + d * math.sin(a)}
      -- (Free ground is looked for within SHIFT of the spot: one that far inside a reach has none outside it.)
      local p = not inside(spot, SHIFT) and e.surface.find_non_colliding_position(e.name, spot, SHIFT, 0.5)
      if p and not inside(p, 0) and not passed({here, p}, foes, nil, here) then return p end
    end
  end
end

-- A waypoint round what reaches the way of `e` to `to`, or nil. By who asks: "clear" (`but`: the group it dashes at, {[unit number] =
-- true}): each nest and worm by M.reach, both sides tried. (A walk's is calm_round.way_round, asked as its path is judged.)
function M.round(e, to, who, about_way)
  assert(who == "clear", "calm: no way round for: " .. tostring(who))
  local but, circles = about_way.but, {}
  for _, t in ipairs(enemies.near(e.surface, e.force, e.position, geometry.distance(e.position, to) + 60, enemies.BASE_TYPES)) do
    if not but[t.unit_number] then circles[#circles + 1] = {x = t.position.x, y = t.position.y, r = M.reach(t)} end
  end
  return calm_round.abreast(circles, e.position, to)
end

-- May the body go to `to`? By `who` asks: "clear" and "reload" (the rows above); "order" (a player's or the model's: unless it is sure death, told when risky; `short`:
-- as far as isn't), "work" (the mod's own on the way of its job: below MUCH of what it can take, never by a nest nor among a CROWD, but `wins`: weighed up to meet them; `back`), "trip" (one that can wait: its
-- corpse, its left pack; only a safe way, `asked`: ordered, any way but sure death; `died`: what a trip that ended so was judged
-- by). The answer: `go`, `code` (what speaks against it: "death", "risky", "near", "died"; "risky" is nothing against work), `by`
-- (where an order goes), `words`, `v` (the figures); "nest": the end is by one. `stay` (order, work): seconds it works there;
-- `back`: and comes out the same way.
-- Changes nothing.
function M.may(e, to, who, about_way)
  local o = about_way or {}
  if who == "clear" then return clear_row(e, o) end
  if who == "reload" then return reload_row(e, to, o) end
  if who == "order" then
    local spot, line, v = ordered(e, to, o.short, o.stay, o.back)
    return {go = spot ~= nil, code = not spot and "death" or line and "risky" or nil, by = spot, words = line and words.say(line), v = v}
  end
  if who == "trip" then
    local stop, v, why = trip(e, to, not o.asked, o.died)
    return {go = stop == nil, code = stop == "units" and "near" or stop, v = v, words = why and words.say(why)}
  end
  assert(who == "work", "calm: no such asker: " .. tostring(who))
  local level, v = walk(e, to, o.back, nil, nil, o.stay)
  local nest = (v.nests or 0) > 0
  local crowd = not o.wins and (v.crowd or 0) >= CROWD
  -- (Only worms and turrets on the straight way, none that reaches the place: the walk goes round those, and is judged along its path before
  -- it sets out, turns.)
  if level ~= "safe" and not nest and not v.deadly and (v.crowd or 0) == 0 and not v.there and not e.vehicle then
    local against = "risky" -- (M.may's own word, no reason with a sentence)
    return {go = true, code = against, v = v}
  end
  return {go = level == "safe" or not (nest or crowd) and level ~= "death" and v.damage < MUCH * v.pool,
    code = level == "death" and "death" or nest and "nest" or level ~= "safe" and level or nil, v = v}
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
-- Tiles: a turret of its own farther off is none to go back to, here and for a flight (knowledge/refuge).
M.FAR = 250
-- Unarmed, a faster unit seen that would catch it before it reached its nearest loaded turret, and that turret farther at the
-- end of the way than now: the turret, to go back to now rather than at the first bite.
local function outrun_back(e, to, deadly)
  if e.vehicle or not unarmed(e) then return nil end
  local turret = geometry.nearest(arms.defenders(e.surface, e.force, e.position, M.FAR), e.position)
  if not turret then return nil end
  local back, home = geometry.distance(e.position, turret.position), geometry.distance(to, turret.position)
  if home <= back then return nil end
  local run = math.max(e.character_running_speed * 60, 1)
  -- (`deadly`: only when the bites of those that catch it, on the run home from where it goes, are more than it can take. Small ones seldom are.)
  local bites, resist, by = 0, nil, nil
  for _, f in ipairs(enemies.near(e.surface, e.force, e.position, M.corpse, enemies.ROAMING_TYPES)) do
    local theirs = faster_than(e, f)
    if theirs and geometry.distance(e.position, f.position) <= theirs * back / run then
      by = by or f.name
      if not deadly then break end
      if not resist then
        local worn = e.get_inventory(defines.inventory.character_armor)[1]
        resist = worn.valid_for_read and threat.resistances(worn.prototype) or {}
      end
      local bite = threat.bite(f.prototype)
      if bite and not bite.unread then bites = bites + threat.unit_dps(f.prototype, resist) * (1 - run / theirs) * home / run end
    end
  end
  if by and (not deadly or bites > e.health + threat.shield_of(e)) then
    return turret.position, {code = "turned_bare", name = by}
  end
end

-- On the way of a walk, asked at every look: what is about comes closer, and its health goes. `who`: "order", "work", "trip" (as `may`'s):
-- they turn at sure death. `back`: it comes back the same way. `own`: a trip the mod started by itself, which doesn't go near anybody
-- that would attack. `path`: gives the points of the path it walks: worms and turrets are judged along it. `first`: the first look with the
-- path known, before it sets out: the mod's own work doesn't begin what `may` wouldn't let it (three quarters, a crowd, a nest).
-- Nil: go on; else where to get back to (nil: the asker finds it, knowledge/refuge.back, which asks this file), why, and for
-- its own trip the place of a worm or turret that reaches the path, if one does.
local LOOK = 30
local PATH_LOOK = 4 * LOOK -- a long path is judged whole this often: at every look it costs twice what the straight way does
local PATH_NEAR = 150 -- points of a path, one a tile or so, judged for worms and turrets at every other look
local NEAR_BODY = 40 -- tiles from the body a unit counts from on the way
local AFTER = 2 -- seconds of bites counted after the end of the way
local ALONE = 20 -- the same for a bare body with no loaded turret of its own to run to
local GUNS_MOST = 0.5 -- of what it can take: what the worms and turrets along the path may do to it
local BARE = 1.5 -- of what it can take: a bare body with turrets turns at this much, the bites of the run back to them counted
local TURRET = 8 -- tiles: this near one of its loaded turrets they kill what follows it
-- What the bites after the end of the way come to (estimate's `after`), and the share of what it can take it turns at. A bare body is bitten
-- till somebody rids it of what has caught it: on the whole run back to its turrets, or for good. `on`, the walk's record, keeps the turret.
local function after(e, on)
  if not unarmed(e) then return AFTER, 1 end
  local home = on.home
  if not (home and game.tick - home.tick < 600) then
    home = {tick = game.tick, at = geometry.nearest(arms.defenders(e.surface, e.force, e.position, M.FAR), e.position)}
    home.at = home.at and {x = home.at.position.x, y = home.at.position.y}
    on.home = home
  end
  if not home.at then return ALONE, 1 end
  return {run = math.max(0, geometry.distance(e.position, home.at) - TURRET) / math.max(e.character_running_speed * 60, 1)}, BARE
end
-- Worms and turrets stand: those along a path are read once, one an expansion puts down is added (enemies.settled keeps it), and
-- all are read again after GUNS_KEPT, GUNS_PART circles a look, for what else was put down meanwhile.
local GUNS_KEPT, GUNS_PART = 60 * 60, 2
-- The reading for the walk's path, kept with it (`walk.guns`), with the tiles of the path each reaches (`reached`, calm_walk).
-- `path(1)` gives the points of the path.
function M.guns_along(e, walk, path)
  local kept = walk.guns
  if not (kept and kept.of == walk.path) then
    kept = reading(e, path(1))
    read(e, kept, #kept.spots)
    kept.of, kept.reached, walk.guns = walk.path, way.reached(kept.points, kept.list), kept
    return kept
  end
  local again = kept.again
  if again then
    if read(e, again, GUNS_PART) then
      again.of, again.reached, walk.guns, kept = kept.of, way.reached(again.points, again.list), again, again
    end
  elseif game.tick - kept.tick >= GUNS_KEPT then
    kept.again = reading(e, kept.points)
  end
  for _, new in ipairs(storage.new_guns or {}) do
    local gun = new.entity
    if new.tick >= kept.tick and gun.valid and gun.surface == e.surface and not kept.seen[gun.unit_number] then
      kept.seen[gun.unit_number], kept.list[#kept.list + 1] = true, gun
      kept.reached[gun.unit_number] = way.reached(kept.points, {gun})[gun.unit_number]
    end
  end
  return kept
end
-- Who counts at a look on the way: the units near the body (those far along the way have moved on by the time it gets there), and the worms and
-- turrets that reach the path, but none while it is on a leg round them (`walk.by`). Nil: nobody. Second: the tiles of the path still ahead that one of them reaches, for estimate.
local function ahead(e, walk, path)
  local list, attackers = {}, nil
  local function attacks(f)
    attackers = attackers or hostile(e) or {}
    return attackers[f.force.name]
  end
  -- (Asked for at once: near looks first whether anybody is there, which costs a tenth of what the squares of enemies.somebody do.)
  for _, f in ipairs(enemies.near(e.surface, e.force, e.position, NEAR_BODY, enemies.ROAMING_TYPES)) do
    if attacks(f) then list[#list + 1] = f end
  end
  local kept = M.guns_along(e, walk, path)
  local now = (walk.index or 1) + 1 -- (of the points, whose first is where it stood)
  for _, f in ipairs(kept.list) do
    local r = f.valid and kept.reached[f.unit_number]
    if r and r.last >= now and attacks(f) then list[#list + 1] = f end
  end
  return list[1] and list or nil, function(f)
    local r = kept.reached[f.unit_number]
    return r and r.last >= now and r.tiles * math.min(1, (r.last - now + 1) / (r.last - r.first + 1)) or nil
  end
end
-- Of a no with the figures `v`: where all that forbid it stand, when that stays put (worms and turrets whose harm is more than the
-- mod's own work takes, or alone on the way; nests); nil: it is what roams.
local function stays(v)
  local guns = v.by_guns or 0
  if guns > 0 and (v.units == 0 or guns > GUNS_MOST * v.pool) then return v.harm end
  return v.nests_at
end
M.stays = stays
function M.turns(e, to, who, back, own, path, first, on)
  if not first and game.tick % LOOK ~= 0 then return nil end
  if own then
    if M.foe(e.surface, e.force, e.position, "turn_back", enemies.ROAMING_TYPES, true) then
      return nil, {code = "turned_hostiles"}
    end
  else
    local turret, why = outrun_back(e, to, who ~= "trip")
    if turret then return turret, why end
  end
  if who ~= "trip" then
    local level, v
    if first then
      -- (The whole way, whoever is on it. On a leg round a worm or turret none of those counts: it is going round.)
      local points = thinned(path())
      -- (The reading the way round was looked for in, and the looks to come use.)
      local list = about(e, to, points, on.by and {} or M.guns_along(e, on, path).list)
      for i = on.by and list and #list or 0, 1, -1 do if enemies.is_gun(list[i].type) then table.remove(list, i) end end
      list = list and list[1] and list
      local more = list and after(e, on)
      level, v = judged(e, to, false, list, points, nil, nil, more == ALONE and more or nil)
      -- (On a leg round one worm or turret, the others that reach the leg itself: what comes after it is looked at from its end.)
      local kept = on.by and level ~= "death" and M.guns_along(e, on, path)
      if kept and kept.list[1] then
        local l, w = judged(e, on.by, false, kept.list, thinned(kept.points))
        if l == "death" then level, v = l, w end
      end
    else
      local list, tiles = ahead(e, on, path)
      if not list then return nil end
      local more, share = after(e, on)
      level, v = judged(e, to, false, list, tiles, nil, nil, more)
      if level == "death" and not v.deadly and v.damage <= share * v.pool then level = "risky" end
    end
    -- (The mod's own work: what worms and turrets do to it counts from half of what it can take, no rounds of its own stop them, and a body
    -- hit flees and comes by again. The way round them has been tried by now. An order goes unless it is sure death.)
    if who == "work" and not on.by and level ~= "safe" and (v.by_guns or 0) > GUNS_MOST * v.pool then level = "death" end
    if level == "death" then
      if first then return nil, {code = "not_gone_death", because = M.sight(v), stays = stays(v)} end
      return nil, {code = "turned_death", because = M.sight(v), stays = stays(v)}
    end
    if first and who == "work" and level ~= "safe" and ((v.nests or 0) > 0 or past_work(v)) then
      return nil, {code = "not_gone", because = M.sight(v), stays = stays(v)}
    end
    return nil
  end
  local points = path and path()
  if points and game.tick % PATH_LOOK ~= 0 then
    for i = #points, PATH_NEAR + 1, -1 do points[i] = nil end
  end
  local level, v = walk(e, to, back, points)
  -- (Its own trip was begun with nothing that reaches the way: a worm or turret that reaches the path ends that.)
  local gun = own and points and level ~= "safe" and v.guns > 0 and v.gun or nil
  if level == "death" then
    return nil, {code = "turned_death", because = M.sight(v)}, gun
  end
  if not gun then return nil end
  return nil, {code = "turned_reaches", because = M.sight(v)}, gun
end

-- Where work was refused or turned on its way (turns), by 32-tile square. What roams: it rests, twice as long each time in a
-- row, and goes again when that is over or nobody is there any more. What stays (`stays`, where each of it stands): left until one
-- of them is gone, or it can take more than it could then (another armor, a tenth more), or it stands elsewhere than where that
-- no left it (`from`): the way from there is another way. What it may do elsewhere it does meanwhile.
local REST, REST_MOST = 30 * 60, 5 * 60 * 60 -- ticks
local ELSEWHERE = 32 -- tiles
local function square(rec, p) return rec.entity.surface.name .. ":" .. math.floor(p.x / 32) .. ":" .. math.floor(p.y / 32) end
function M.rest(rec, to, stands, from)
  rec.rests = rec.rests or {}
  for k, x in pairs(rec.rests) do if not x.stays and game.tick - x.till > REST_MOST then rec.rests[k] = nil end end
  local k = square(rec, to)
  local n = (rec.rests[k] and rec.rests[k].n or 0) + 1
  local had = stands and way.carries(rec.entity)
  from = from or rec.entity.position
  rec.rests[k] = {n = n, till = game.tick + math.min(REST * 2 ^ (n - 1), REST_MOST), stays = stands, armor = had and had.armor, takes = had and had.takes,
    to = stands and {x = to.x, y = to.y},
    from = stands and {x = from.x, y = from.y}}
end
-- Whether work may go to `to` as far as that goes; second: where the first of what stays stands, when that is why not. `may`: what `may` says of it now, or true:
-- it got there (the rest is forgotten).
function M.rested(rec, to, may)
  local k = square(rec, to)
  local x = rec.rests and rec.rests[k]
  if not x then return true end
  if may ~= true and x.stays then
    local e = rec.entity
    local had = way.carries(e)
    local same = geometry.distance(e.position, x.from) <= ELSEWHERE and had.armor == x.armor and had.takes <= x.takes * 1.1
    for _, spot in ipairs(x.stays) do same = same and enemies.stands_at(e.surface, e.force, spot) end
    if same then return false, x.stays[1] end
    may = true
  end
  if may == true then rec.rests[k] = nil return true end
  return game.tick >= x.till or may.go and not may.code
end

-- Whether what roams still holds the way to `to`, where work was refused or turned back before: asked before an errand sets out
-- again, so a no costs a look and no walk. What stands is left to the walk, which goes round it and judges the path it takes;
-- and past the rest given (M.rest) it sets out whatever is seen. Changes nothing.
function M.still_refused(rec, to)
  local x = rec.rests and rec.rests[square(rec, to)]
  if not x or game.tick >= x.till then return false end
  local e, roaming = rec.entity, {}
  for _, f in ipairs(about(e, to) or {}) do
    if enemies.is_roaming(f.type) then roaming[#roaming + 1] = f end
  end
  local level, v = judged(e, to, false, roaming[1] and roaming)
  return level == "death" or level ~= "safe" and past_work(v)
end

-- Adds to `bases` (ground nothing is sited on, enemies.base_near) that round each place work is kept from by what stands: no
-- source is chosen there, so the next one is taken. `reach`: how far round it (else ELSEWHERE).
function M.kept_ground(rec, bases, reach)
  for _, x in pairs(rec.rests or {}) do
    if x.stays and not M.rested(rec, x.to, {go = true}) then bases[#bases + 1] = {position = x.to, reach = reach or ELSEWHERE} end
  end
  return bases
end

-- Whether a worm or turret that would attack `e` and can fire stands at `place`.
function M.gun_at(e, place)
  local among = hostile(e) or {}
  for _, f in ipairs(enemies.near(e.surface, e.force, place, 1, GUNS)) do
    if among[f.force.name] and enemies.can_fire(f) then return true end
  end
  return false
end

-- The same where `entity` stands, for its force: yes or no.
function M.at(entity, purpose, types, attacking)
  return M.foe(entity.surface, entity.force, entity.position, purpose, types, attacking) ~= nil
end

-- What a turret `t` has to fight now: the enemy units by it, and the gun that covers it (nil: none). One answer for whether a
-- walk to load it is safe (combat/reload_safety) and whether its insert is a turret's reload or an errand (job/jobs_walking).
function M.fought(e, t)
  local units = {}
  for _, foe in ipairs(enemies.near(e.surface, e.force, t.position, 60)) do
    local dx, dy = foe.position.x - t.position.x, foe.position.y - t.position.y
    if enemies.is_roaming(foe.type) and dx * dx + dy * dy <= M.turret * M.turret then units[#units + 1] = foe end
  end
  return units, M.may(e, t.position, "reload").thing
end

return M
