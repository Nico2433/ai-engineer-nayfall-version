-- What a walk on foot would cost, by what it has on now and what is seen now (a part of knowledge/calm, which says what it means).
-- Every assumption is the kindest one: the straight way, at its running speed, every round it carries well spent on what comes.
-- What passes its health, shield and healing all the same is death.
local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")

local AT_NEST = 12 -- an end this near a nest wakes it, with units nobody can count yet
local MARGIN = 2 -- tiles past the range of a worm or gun: a path is followed to 0.6 of a point, the body is 0.4 wide

-- Of the way from `a` to `b`: the tiles within `r` of `c`, how far along they begin, and the way's length; nil: none.
local function within(a, b, c, r)
  local len = geometry.distance(a, b)
  if len < 0.1 then
    if geometry.distance(a, c) > r then return nil end
    return 0, 0, 0
  end
  local along, off = geometry.along(a, b, c)
  if off > r then return nil end
  local half = math.sqrt(r * r - off * off)
  local lo, hi = math.max(0, along - half), math.min(len, along + half)
  if hi < lo then return nil end
  return hi - lo, lo, len
end

-- The tiles of the path through `points` within `r` of `c`; nil: none.
local function along_path(points, c, r)
  local sum, x, y, a = nil, c.x, c.y, points[1]
  for i = 2, #points do
    local b = points[i]
    -- (Most legs are nowhere near it, which is seen without the sum: both ends past `r` on the same side.)
    if (a.x - x <= r or b.x - x <= r) and (x - a.x <= r or x - b.x <= r) and (a.y - y <= r or b.y - y <= r) and (y - a.y <= r or y - b.y <= r) then
      local tiles = within(a, b, c, r)
      if tiles then sum = (sum or 0) + tiles end
    end
    a = b
  end
  return sum
end

-- What `e` has on for a fight: its armor, and each round its guns can fire with how many of them it holds. (A gun with nothing in
-- it counts with what the pack holds for it: that goes in when it is needed.) Plain data: a trip it died on keeps it.
local function carries(e)
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  -- (`takes`: health, shield and what a minute of eating heals, the same however long a way would hurt it.)
  local had = {armor = armor.valid_for_read and armor.name or nil, rounds = {}, takes = e.health + threat.shield_of(e) + threat.healing(e, 60)}
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local names = slots[i].valid_for_read and {slots[i].name} or arms.held_for(e, gunproto.attack(guns[i].prototype))
      for _, name in ipairs(names) do
        had.rounds[#had.rounds + 1] = {gun = guns[i].name, ammo = name, count = e.get_item_count(name)}
      end
    end
  end
  return had
end

-- The damage a second of the best of the guns in `had` against `proto`'s resistances, and all the damage its rounds hold.
local function arms_of(e, had, proto)
  local resist = threat.resistances(proto)
  local best, all, counted = 0, 0, {}
  for _, r in ipairs(had.rounds) do
    local gun, ammo = prototypes.item[r.gun], prototypes.item[r.ammo] -- (kept from a trip, its mod may be gone since)
    local stats = gun and ammo and threat.shot_stats(e.force, gunproto.attack(gun), r.ammo)
    -- (Rounds that fly past what bites save nobody.)
    if stats and not stats.dead then
      local shot = threat.per_shot(threat.ammo(r.ammo), resist, stats.mult)
      best = math.max(best, shot * stats.rate)
      if not counted[r.ammo] then
        counted[r.ammo] = true
        all = all + shot * r.count * (ammo.magazine_size or 1)
      end
    end
  end
  return best, all
end

-- What an enemy of this kind does to a body with these resistances: the same for each of them, so an estimate reads it once a kind.
local function kind_of(f, resist)
  local proto, type = f.prototype, f.type
  local fixed = enemies.is_gun(type) and type ~= "character"
  local ok, ap = pcall(gunproto.attack, proto)
  local range = ok and ap and ap.range or 0
  local bite = type ~= "character" and threat.bite(proto) or nil
  local oks, moves = pcall(function() return proto.speed end)
  return {proto = proto, type = type, fixed = fixed, range = range, bite = bite, notice = fixed and range + MARGIN or enemies.notice(proto),
    speed = oks and moves and moves * 60 or 0, health = not fixed and proto.get_max_health() or 0,
    dps = bite and not bite.unread and threat.unit_dps(proto, resist) or 0}
end

-- Of the path `points`: for each of `guns` that reaches it, by unit number, the first and the last point of the legs it reaches and the tiles.
local function reached(points, guns)
  local out, kinds, longest = {}, {}, 0.1
  for i = 2, #points do longest = math.max(longest, geometry.distance(points[i - 1], points[i])) end
  for _, f in ipairs(guns) do
    local k = kinds[f.name] or kind_of(f, {})
    kinds[f.name] = k
    local at, first, last, tiles = f.position, nil, nil, 0
    local i = 2
    while i <= #points do
      -- (A gun far off: the legs that can't come within its reach, none being longer than `longest`, are leapt over.)
      local far = math.floor((geometry.distance(points[i - 1], at) - k.notice) / longest)
      if far > 1 then i = i + far
      else
        local n = within(points[i - 1], points[i], at, k.notice)
        if n then first, last, tiles = first or i, i, tiles + n end
        i = i + 1
      end
    end
    if first then out[f.unit_number] = {first = first, last = last, tiles = tiles} end
  end
  return out
end

-- The walk of `e` from where it stands to `to`; `back`: and out again the way it came. `list`: the enemies about (calm reads
-- them). Units are met on the straight way; worms and turrets on `path`, when the points of the path walked are given (or a
-- function that says the tiles of it one of them reaches). `had`: what another body had on (carries), to say what this way would
-- cost with that in place of its own. `stay`: seconds it works at `to`, hurt by each worm and gun that reaches there. `after`:
-- seconds what has caught it by the end of the way goes on biting it; `after.run`: it runs on for so long. Returns {damage, pool,
-- units, crowd (of the units, those that hurt it), guns, nests, unknown, deadly, nearest = {name, away}, nest = {name, sends}}.
-- Kind where the harm is known; one whose harm can't be read is deadly alone where the way comes within its sight. What is on it
-- already and is walked away from is met (`units`, `guns`) and never refused.
local function estimate(e, to, back, list, path, had, stay, after)
  local from = e.position
  local speed = math.max(e.character_running_speed * 60, 1)
  had = had or carries(e)
  local worn = had.armor and prototypes.item[had.armor]
  local resist = worn and threat.resistances(worn) or {}
  local out = {units = 0, guns = 0, unknown = 0, nests = 0, deadly = false}
  local guns_damage, coming, health, longest, sample = 0, {}, 0, 0, nil
  local run = type(after) == "table" and after.run
  after = run or after
  local kinds = {}
  for _, f in ipairs(list) do
    local kind = kinds[f.name]
    if not kind then kind = kind_of(f, resist) kinds[f.name] = kind end
    local proto, fixed, range, bite, notice, theirs = kind.proto, kind.fixed, kind.range, kind.bite, kind.notice, kind.speed
    local place = f.position
    if kind.type == "unit-spawner" then
      if geometry.distance(to, place) <= AT_NEST then
        out.nests = out.nests + 1
        out.nests_at = out.nests_at or {}
        out.nests_at[#out.nests_at + 1] = {x = place.x, y = place.y}
        local sent = enemies.spawned(proto, f.force.get_evolution_factor(f.surface))
        out.nest = out.nest or {name = f.name, sends = sent and sent.name}
      end
    elseif fixed and kind.type ~= "turret" and not enemies.can_fire(f) then
    else
      local tiles, begins, len
      if not (fixed and path) then tiles, begins, len = within(from, to, place, notice)
      elseif type(path) == "function" then tiles = path(f)
      else tiles = along_path(path, place, notice) end
      -- (The place of one worm or turret that reaches the way, for who remembers what turned a trip back.)
      if fixed and tiles then out.gun = out.gun or {x = place.x, y = place.y} end
      if fixed and geometry.distance(to, place) <= notice then out.there = true end
      local here = geometry.distance(from, place)
      -- (Walked away from, met and never refused. A unit on it already, within its own reach or a second's run, hurts it whether it
      -- goes or stays: any way that ends farther from it. Anything else in sight: only a way no tile of which is nearer than here,
      -- leading off behind it or beside; one that goes by it isn't leaving, however far past it ends.)
      local on = not (fixed or not bite or bite.unread) and here <= range + theirs
      -- (And one that comes back leaves nobody behind.)
      local leaving = not back and here <= notice and (on and geometry.distance(to, place) > here
        or not on and geometry.along(from, to, place) <= 0)
      if not tiles then
      elseif fixed and (not bite or bite.unread) then
        out.guns = out.guns + 1 -- (its harm is its ammunition's: enemy guns have their own rule, core/enemies)
      elseif not bite or bite.unread then
        out.unknown, out.deadly = out.unknown + 1, out.deadly or not leaving
      elseif leaving then
        if fixed then out.guns = out.guns + 1 else out.units = out.units + 1 end
      else
        local ends_in = geometry.distance(to, place) <= notice
        local seconds
        if not fixed and theirs > speed then
          -- (Faster than it: once on it, it stays on it to the end, out and back when it comes back: it doesn't give up what it sees.
          -- But it stops to bite and has to catch up again: a runner is bitten only for the share of time its extra speed buys.)
          -- (One ahead, by where the way comes into its sight, runs at it as it runs at them; one beside or behind has to catch
          -- it up, or meets it on the way back.)
          local start = {x = from.x + (to.x - from.x) * (len > 0 and begins / len or 0), y = from.y + (to.y - from.y) * (len > 0 and begins / len or 0)}
          local closing = geometry.along(start, to, place) > 0 and theirs + speed or theirs - speed
          local caught = math.max(0, geometry.distance(place, start) - range) / closing
          local turn = len / speed
          if back and caught > turn then caught = math.min(caught, turn + math.max(0, geometry.distance(place, to) - theirs * turn - range) / (theirs + speed)) end
          seconds = math.max(0, (back and 2 * len or len - begins) / speed - caught)
        else
          local near = fixed and tiles or (within(from, to, place, range + 1) or 0)
          seconds = near / speed * (back and ends_in and 2 or 1) + (fixed and ends_in and stay or 0)
        end
        -- (Met, however briefly: that is a risky way. Hurt: only while there is time to.)
        do
          -- (The share is for those left behind: one that has the end of the way within its reach or a second's run isn't.)
          local left = not fixed and theirs > speed and geometry.distance(to, place) > range + theirs
          local keeps = left and 1 - speed / theirs or 1
          local damage = kind.dps * seconds * keeps
          local away = geometry.distance(to, place)
          if not out.nearest or away < out.nearest.away then out.nearest = {name = f.name, away = away} end
          seconds = math.max(seconds, 0)
          longest = math.max(longest, seconds)
          if fixed then
            out.guns, guns_damage = out.guns + 1, guns_damage + damage
            out.harm = out.harm or {}
            out.harm[#out.harm + 1] = {x = place.x, y = place.y}
          else
            out.units, sample = out.units + 1, sample or proto
            health = health + kind.health
            -- (`whole`: at the end it stands, and the one that has caught it bites all the time; running on, for the share it gains.)
            coming[#coming + 1] = {dps = kind.dps * keeps, seconds = seconds, whole = after and seconds > 0 and kind.dps * (not run and 1 or theirs > speed and 1 - speed / theirs or 0) or 0}
          end
        end
      end
    end
  end
  -- (What it can kill of them hurts it only while it takes to kill.)
  local mine, carried = 0, 0
  if sample then mine, carried = arms_of(e, had, sample) end
  local share = (health > 0 and mine > 0) and math.min(1, carried / health) or 0
  local killing = share > 0 and health * share / mine or 0
  local units_damage = 0
  for _, c in ipairs(coming) do
    units_damage = units_damage + c.dps * (c.seconds * (1 - share) + math.min(c.seconds, killing / 2) * share)
    if after then units_damage = units_damage + c.whole * (after * (1 - share) + math.min(after, math.max(0, killing / 2 - c.seconds)) * share) end
  end
  out.damage, out.crowd, out.by_guns = guns_damage + units_damage, #coming, guns_damage
  out.pool = e.health + threat.shield_of(e) + threat.healing(e, longest)
  return out
end

return {estimate = estimate, carries = carries, reached = reached, MARGIN = MARGIN}
