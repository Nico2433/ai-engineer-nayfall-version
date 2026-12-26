-- What a walk on foot would cost, by what it has on now and what is seen now (a part of combat/calm, which says what it means).
-- Every assumption is the kindest one: the straight way, at its running speed, every round it carries well spent on what comes.
-- What passes its health, shield and healing all the same is death.
local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")
local threat = require("scripts.knowledge.threat")

local SIGHT = 30 -- how far a unit comes from when its prototype doesn't say
local STEP = 32  -- the enemies round the way are read this often along it
local AT_NEST = 12 -- an end this near a nest wakes it, with units nobody can count yet

-- Of the way from `a` to `b`: the tiles within `r` of `c`, how far along they begin, and the way's length; nil: none.
local function within(a, b, c, r)
  local dx, dy = b.x - a.x, b.y - a.y
  local len = math.sqrt(dx * dx + dy * dy)
  if len < 0.1 then
    if geometry.distance(a, c) > r then return nil end
    return 0, 0, 0
  end
  local along = ((c.x - a.x) * dx + (c.y - a.y) * dy) / len
  local off = math.abs((c.x - a.x) * dy - (c.y - a.y) * dx) / len
  if off > r then return nil end
  local half = math.sqrt(r * r - off * off)
  local lo, hi = math.max(0, along - half), math.min(len, along + half)
  if hi < lo then return nil end
  return hi - lo, lo, len
end

-- The enemies about the way, each once.
local function about(e, from, to, radius)
  local out, seen = {}, {}
  local steps = math.max(1, math.ceil(geometry.distance(from, to) / STEP))
  for i = 0, steps do
    local at = {x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps}
    for _, f in ipairs(enemies.near(e.surface, e.force, at, radius)) do
      if not seen[f.unit_number] then
        seen[f.unit_number] = true
        out[#out + 1] = f
      end
    end
  end
  return out
end

-- The damage a second of its best loaded gun against `proto`'s resistances, and all the damage what it carries for its guns holds.
local function arms_of(e, proto)
  local resist = threat.resistances(proto)
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local best, all, counted = 0, 0, {}
  for i = 1, #guns do
    if guns[i].valid_for_read and slots[i].valid_for_read then
      local name = slots[i].name
      local stats = threat.shot_stats(e.force, gunproto.attack(guns[i].prototype), name)
      local shot = threat.per_shot(threat.ammo(name), resist, stats.mult)
      best = math.max(best, shot * stats.rate)
      if not counted[name] then
        counted[name] = true
        all = all + shot * e.get_item_count(name) * (prototypes.item[name].magazine_size or 1)
      end
    end
  end
  return best, all
end

-- The walk of `e` from where it stands to `to`; `back`: and out again the way it came. `list`: the enemies about (nil: read
-- within `radius` of the way). Returns {damage, pool, units, guns, unknown, nearest = {name, away}}.
return function(e, to, back, radius)
  local from = e.position
  local speed = math.max(e.character_running_speed * 60, 1)
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local out = {units = 0, guns = 0, unknown = 0, nests = 0}
  local guns_damage, coming, health, longest, sample = 0, {}, 0, 0, nil
  for _, f in ipairs(about(e, from, to, radius)) do
    local proto, fixed = f.prototype, enemies.is_gun(f.type) and f.type ~= "character"
    local ok, ap = pcall(gunproto.attack, proto)
    local range = ok and ap and ap.range or 0
    local bite = f.type ~= "character" and threat.bite(proto) or nil
    if f.type == "unit-spawner" then
      if geometry.distance(to, f.position) <= AT_NEST then out.nests = out.nests + 1 end
    elseif fixed and not enemies.can_fire(f) then
    elseif not bite or bite.unread then out.unknown = out.unknown + 1
    else
      local okv, vision = pcall(function() return proto.vision_distance end)
      local notice = fixed and range + 1 or math.max(okv and vision or SIGHT, range + 1)
      local tiles, begins, len = within(from, to, f.position, notice)
      if tiles then
        local ends_in = geometry.distance(to, f.position) <= notice
        local oks, moves = pcall(function() return proto.speed end)
        local theirs = oks and moves and moves * 60 or 0
        local seconds
        if not fixed and theirs > speed then
          -- (Faster than it: once on it, it stays on it to the end of the way, and on the way out until it is out of sight.)
          local start = {x = from.x + (to.x - from.x) * (len > 0 and begins / len or 0), y = from.y + (to.y - from.y) * (len > 0 and begins / len or 0)}
          local caught = math.max(0, geometry.distance(f.position, start) - range) / (theirs - speed)
          seconds = math.max(0, (len - begins + (back and ends_in and notice or 0)) / speed - caught)
        else
          local near = fixed and tiles or (within(from, to, f.position, range + 1) or 0)
          seconds = near / speed * (back and ends_in and 2 or 1)
        end
        if seconds > 0 then
          local damage = threat.unit_dps(proto, resist) * seconds
          local away = geometry.distance(to, f.position)
          if not out.nearest or away < out.nearest.away then out.nearest = {name = f.name, away = away} end
          longest = math.max(longest, seconds)
          if fixed then
            out.guns, guns_damage = out.guns + 1, guns_damage + damage
          else
            out.units, sample = out.units + 1, sample or proto
            health = health + proto.get_max_health()
            coming[#coming + 1] = {dps = threat.unit_dps(proto, resist), seconds = seconds}
          end
        end
      end
    end
  end
  -- (What it can kill of them hurts it only while it takes to kill.)
  local mine, carried = 0, 0
  if sample then mine, carried = arms_of(e, sample) end
  local share = (health > 0 and mine > 0) and math.min(1, carried / health) or 0
  local killing = share > 0 and health * share / mine or 0
  local units_damage = 0
  for _, c in ipairs(coming) do
    units_damage = units_damage + c.dps * (c.seconds * (1 - share) + math.min(c.seconds, killing / 2) * share)
  end
  out.damage = guns_damage + units_damage
  out.pool = e.health + threat.shield_of(e) + threat.healing(e, longest)
  return out
end
