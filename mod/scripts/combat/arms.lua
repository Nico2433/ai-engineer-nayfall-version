-- Arms: the one owner of combat choices. Which ammo a gun, a turret or a vehicle's gun takes, and which turret is put down, are
-- decided here and nowhere else; the callers (arm, the standing kit's fill, the turret upkeep, vehicles, clear's plans, fortify) say
-- what they ask in a context and read the answer.
--
-- What it owns:
--   * prototype knowledge, from the prototypes only (the same on every peer, built once per load): the ammo categories a gun, turret
--     or vehicle gun takes (2.x `ammo_categories`), the ammo list, item lists by type, an ammo's raw rank, a gun's rank;
--   * the valuation of an ammo (`value`): by what it does a second against the enemies given (threat.value_vs, with the weapon's
--     research) when the context names the weapon, else by the damage of a hit after their resistances (threat.effective), else by its
--     raw damage;
--   * the guard (`blast_hit`): area ammo is never chosen, and never kept loaded, while something of ours stands within its blast + margin
--     of the place it is fired from;
--   * availability: what is held (or at some holder or in chests), what can be hand-crafted now, what has an enabled recipe
--     (`supply` walks that ladder);
--   * the hysteresis: the ammo already loaded stays unless another does 15% more (KEEP), in every caller alike, so no two callers
--     trade a slot's ammo back and forth;
--   * the turret to place (`item_for`, the same valuation of turret + its best ammo against the enemies expected).
--
-- A context (`pick`'s argument), every field optional but `cats`:
--   cats       set of ammo categories the weapon takes (`categories`, `turret_categories`)
--   holder     anything with get_item_count (the character, an inventory, a table of one function) | count: a function(name) -> n
--   least      fewest that count as available (default 1)
--   enemies    the list threat.enemies gives, or a function returning it (read only when two ammos are to be compared)
--   force, ap, turret   the weapon, so the value counts the force's research and the shots a second (else per hit)
--   e, at, ignore       the engineer, where the ammo is fired from, an entity to leave out of the blast guard
--   loaded     the ammo in the slot now (kept unless another does KEEP more); keep_held: it must also be held (`least`) to be kept
--   tier       function(name, n) -> number: a higher tier beats a lower one whatever the value (ammo with enough rounds behind it)
--   filter     function(name) -> bool: only these;   score  function(name) -> number: replaces the value
local util = require("scripts.core.util")
local threat = require("scripts.combat.threat")
local M = {}

-- How far past a blast's edge own things must be before it is let off.
M.BLAST_MARGIN = 2
-- What is loaded stays unless another ammo is worth this much more.
M.KEEP = 1.15

---------------------------------------------------------------------------
-- Prototype knowledge (prototypes only, sorted: the same on every peer)

-- The set of ammo categories an attack takes (a gun item's, a turret's or a vehicle gun's attack parameters).
function M.categories(ap)
  local set = {}
  if not ap then return set end
  for _, c in ipairs(ap.ammo_categories or {}) do set[c] = true end
  if ap.ammo_category then set[ap.ammo_category] = true end
  return set
end
function M.proto_categories(proto)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  return M.categories(ok and ap or nil)
end
function M.turret_categories(entity) return M.proto_categories(entity.prototype) end

-- How strong an ammo is, from its prototype's damage (any mod's), for choosing among what a gun or turret takes.
-- (Not cached here: threat.ammo is, and a caller that reads another damage through it must be seen.)
function M.rank(name)
  local r = 0
  for _, amount in pairs(threat.ammo(name).damage) do r = r + amount end
  return r
end

-- Every ammo item {name, category}, by name (not ammo whose blast no safe distance is far enough from: threat.too_big).
local ammo_list
function M.ammo_list()
  if not ammo_list then
    ammo_list = {}
    for name, p in pairs(prototypes.get_item_filtered{{filter = "type", type = "ammo"}}) do
      if not threat.too_big(name) then ammo_list[#ammo_list + 1] = {name = name, category = p.ammo_category and p.ammo_category.name} end
    end
    table.sort(ammo_list, function(a, b) return a.name < b.name end)
  end
  return ammo_list
end

-- The item names of a type, sorted.
local by_type = {}
function M.items_of_type(kind)
  if not by_type[kind] then
    local out = {}
    for name in pairs(prototypes.get_item_filtered{{filter = "type", type = kind}}) do out[#out + 1] = name end
    table.sort(out)
    by_type[kind] = out
  end
  return by_type[kind]
end

-- How good a gun is against nothing in particular, from its prototype: what its best ammo does a second (area and pellets counted),
-- with its reach for a tie. (Used where no enemy is at hand to weigh it against; with enemies the resistance math decides.)
local gun_ranks = {}
function M.gun_rank(name)
  if gun_ranks[name] then return gun_ranks[name] end
  local ap = prototypes.item[name].attack_parameters
  local cats, best = M.categories(ap), 0
  for _, a in ipairs(M.ammo_list()) do
    if cats[a.category] then best = math.max(best, threat.per_shot(threat.ammo(a.name), {}, ap.damage_modifier or 1)) end
  end
  gun_ranks[name] = best * 60 / math.max(ap and ap.cooldown or 1, 1) + (ap and ap.range or 0) * 1e-3
  return gun_ranks[name]
end

-- Of the guns (a LuaInventory of them), the slot of the one that takes `ammo_name` and reaches farthest with it (the first on a tie),
-- and that reach.
function M.launcher(guns, ammo_name)
  local ok, cat = pcall(function() return prototypes.item[ammo_name].ammo_category.name end)
  if not (ok and cat) then return nil end
  local pick, pick_range
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local ap = guns[i].prototype.attack_parameters
      if M.categories(ap)[cat] then
        local r = (ap.range or 0) * (threat.ammo(ammo_name).range_mod or 1)
        if not pick_range or r > pick_range then pick, pick_range = i, r end
      end
    end
  end
  return pick, pick_range
end

---------------------------------------------------------------------------
-- The blast guard

-- The nearest thing of the force's (anything with health but the engineer and ghosts) within `radius` of `position`: it and how far.
function M.own_near(e, position, radius, ignore)
  local best, best_d
  for _, ent in ipairs(e.surface.find_entities_filtered{position = position, radius = radius, force = e.force}) do
    if ent ~= e and ent ~= ignore and ent.valid and ent.is_entity_with_health and ent.type ~= "entity-ghost" then
      local d = util.distance(position, ent.position)
      if not best_d or d < best_d or (d == best_d and ent.unit_number and best.unit_number and ent.unit_number < best.unit_number) then best, best_d = ent, d end
    end
  end
  return best, best_d
end

-- What of ours the blast of `name` would reach from `at` (the nearest, or nil: none, a flat shot, or no place to judge from).
function M.blast_hit(e, name, at, ignore)
  if not (e and at) then return nil end
  local radius = threat.blast(name)
  return radius > 0 and M.own_near(e, at, radius + M.BLAST_MARGIN, ignore) or nil
end

-- Area ammo loaded in `slot` comes out into `main` when its blast would reach something of ours round `at` (inserting rockets into a
-- character loads them straight into the gun's slot). Returns {ammo, hits} when it did.
function M.unload_unsafe(e, slot, main, at, ignore)
  if not slot.valid_for_read then return nil end
  local name = slot.name
  local hit = M.blast_hit(e, name, at, ignore)
  if not hit then return nil end
  util.move_stack(slot, main)
  return {ammo = name, hits = hit.name}
end

---------------------------------------------------------------------------
-- Valuation and the choice

local function enemies_of(ctx)
  local list = ctx.enemies
  if type(list) == "function" then list = list(); ctx.enemies = list end
  return list or {}
end
-- What `name` is worth in `ctx`: its damage a second against the enemies (weapon known), its damage a hit against them (weapon not
-- named), or its raw damage (no enemies).
function M.value(name, ctx)
  if ctx.score then return ctx.score(name) end
  local enemies = enemies_of(ctx)
  if ctx.ap and ctx.force then return threat.value_vs(ctx.force, ctx.ap, name, enemies, ctx.turret) end
  if #enemies > 0 then return threat.effective(threat.ammo(name), enemies) end
  return M.rank(name)
end

local function counter(ctx)
  if ctx.count then return ctx.count end
  local holder = ctx.holder
  return function(n) return holder.get_item_count(n) end
end

-- The best ammo of `ctx.cats` that is available and safe: name, its value (nil when it was the only one and nobody asked), how many,
-- and the area ammo that was kept off (name, what it would hit). Ties go to the higher rank, then the name.
function M.pick(ctx)
  local count, least = counter(ctx), ctx.least or 1
  local cands, off = {}, nil
  for _, a in ipairs(M.ammo_list()) do
    if ctx.cats[a.category] and (not ctx.filter or ctx.filter(a.name)) then
      local n = count(a.name)
      if n >= least then
        local hit = M.blast_hit(ctx.e, a.name, ctx.at, ctx.ignore)
        if hit then
          off = off or {ammo = a.name, hits = hit.name}
        else
          cands[#cands + 1] = {name = a.name, n = n, tier = ctx.tier and ctx.tier(a.name, n) or 0}
        end
      end
    end
  end
  if #cands == 0 then return nil, nil, 0, off end
  local loaded = ctx.loaded
  -- (One candidate and nothing to weigh it against: no enemies need reading unless the caller wants its value.)
  if #cands == 1 and (not loaded or loaded == cands[1].name) and type(ctx.enemies) == "function" then
    return cands[1].name, nil, cands[1].n, off
  end
  local best
  for _, c in ipairs(cands) do
    c.v = M.value(c.name, ctx)
    if not best or c.tier > best.tier
      or (c.tier == best.tier and (c.v > best.v or (c.v == best.v and M.rank(c.name) > M.rank(best.name)))) then best = c end
  end
  if loaded and loaded ~= best.name then
    local ok, cat = pcall(function() return prototypes.item[loaded].ammo_category.name end)
    if ok and ctx.cats[cat] then
      local n = count(loaded)
      local tier = ctx.tier and ctx.tier(loaded, n) or 0
      if (not ctx.keep_held or n >= least) and tier >= best.tier and not M.blast_hit(ctx.e, loaded, ctx.at, ctx.ignore) then
        local lv = M.value(loaded, ctx)
        if best.v <= lv * M.KEEP then return loaded, lv, n, off end
      end
    end
  end
  return best.name, best.v, best.n, off
end

local function with(ctx, fields)
  local out = {}
  for k, v in pairs(ctx) do out[k] = v end
  for k, v in pairs(fields) do out[k] = v end
  return out
end

-- The best ammo of `ctx.cats` that `e` can hand-craft right now (an enabled recipe and the materials in hand).
function M.craftable(e, ctx)
  local force = e.force
  local function craftable(n)
    local r = force.recipes[n]
    return (r and r.enabled) and e.get_craftable_count(n) or 0
  end
  return (M.pick(with(ctx, {count = craftable, holder = false, least = 1})))
end
-- The best ammo of `ctx.cats` that has an enabled recipe, whatever is held.
function M.makeable(force, ctx)
  local function recipe(n)
    local r = force.recipes[n]
    return (r and r.enabled) and 1 or 0
  end
  return (M.pick(with(ctx, {count = recipe, holder = false, least = 1})))
end

-- The ladder of where ammo can come from, for `ctx.e`: held at `ctx.full` or more (a number, or a list of them tried in turn; default
-- 1), else what it can hand-craft now, else some held, else (`ctx.recipe`) what has an enabled recipe whatever is held. Returns the
-- name and which step gave it ("held", "craft", "held-few", "recipe").
function M.supply(ctx)
  local e = ctx.e
  enemies_of(ctx)
  local held = ctx.holder or e
  local full = ctx.full or 1
  if type(full) ~= "table" then full = {full} end
  for _, least in ipairs(full) do
    local name = M.pick(with(ctx, {holder = held, count = false, least = least}))
    if name then return name, "held" end
  end
  local name = M.craftable(e, ctx)
  if name then return name, "craft" end
  if full[#full] > 1 then
    name = M.pick(with(ctx, {holder = held, count = false, least = 1}))
    if name then return name, "held-few" end
  end
  if ctx.recipe then
    name = M.makeable(e.force, ctx)
    if name then return name, "recipe" end
  end
  return nil
end

-- The best ammo among chests (the sum of what they hold, normal quality): name, the chest holding most of it, how many it holds.
function M.in_chests(chests, ctx)
  local function total(n)
    local sum = 0
    for _, c in ipairs(chests) do sum = sum + c.get_item_count({name = n, quality = "normal"}) end
    return sum
  end
  local name = M.pick(with(ctx, {count = total, holder = false}))
  if not name then return nil end
  local best, best_n
  for _, c in ipairs(chests) do
    local n = c.get_item_count({name = name, quality = "normal"})
    if n > 0 and (not best_n or n > best_n) then best, best_n = c, n end
  end
  return name, best, best_n
end

---------------------------------------------------------------------------
-- Turrets and walls to place

-- Whether an electric pole of the force supplies `p` (where a turret that needs power can work).
function M.powered(e, p)
  for _, pole in ipairs(e.surface.find_entities_filtered{position = p, radius = 24, type = "electric-pole", force = e.force}) do
    local reach = pole.prototype.get_supply_area_distance(pole.quality) + 0.9
    if math.abs(pole.position.x - p.x) <= reach and math.abs(pole.position.y - p.y) <= reach then return true end
  end
  return false
end
function M.needs_power(proto)
  local ok, source = pcall(function() return proto.electric_energy_source_prototype end)
  return ok and source ~= nil
end

-- The item names that place an entity of a type (an ammo turret also counts the electric ones), sorted; read once per load.
local placing = {}
local function placing_items(entity_type)
  if not placing[entity_type] then
    local out = {}
    for name, item in pairs(prototypes.item) do
      local placed = item.place_result
      if placed and not item.hidden and (placed.type == entity_type or (entity_type == "ammo-turret" and placed.type == "electric-turret")) then
        out[#out + 1] = {name = name, proto = placed, power = M.needs_power(placed)}
      end
    end
    table.sort(out, function(a, b) return a.name < b.name end)
    placing[entity_type] = out
  end
  return placing[entity_type]
end
-- The electric turret items (lasers, tesla), sorted.
function M.electric_turret_items()
  local out = {}
  for _, it in ipairs(placing_items("ammo-turret")) do
    if it.proto.type == "electric-turret" then out[#out + 1] = it.name end
  end
  return out
end

-- A turret weighed by the threat: its damage a second against the enemies expected - their resistances per family, taken together by
-- time to kill -, its reach against the worms' reach, its toughness against the damage they deal, and its arc and dead zone only when
-- it can't face the threat. Its ammo is the best of what is held or can be made now (only without any, what is researched).
-- `expect`: {enemies, bearing, reach_first}.
local function turret_value(force, e, proto, held_of, expect)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  if not (ok and ap) then return nil end
  local enemies = expect.enemies or {}
  local best_v, best_ammo = 0, nil
  if proto.type == "electric-turret" then
    best_v = threat.value_vs(force, ap, nil, enemies, proto.name)
  else
    local cats = M.categories(ap)
    local ctx = {cats = cats, force = force, ap = ap, enemies = enemies, turret = proto.name, holder = false,
      -- (Not ammo that blows up over a radius round the turret's own ground: the turrets stand where the enemies come.)
      filter = function(n) return threat.blast(n) <= 8 end}
    local function ready(n)
      local r = force.recipes[n]
      return (held_of(n) > 0 or (e and r and r.enabled and e.get_craftable_count(n) > 0)) and 1 or 0
    end
    local function researched(n)
      local r = force.recipes[n]
      return (r and r.enabled) and 1 or 0
    end
    -- (Ammo in hand or that can be made now first; only without any, what is researched.)
    for _, count in ipairs({ready, researched}) do
      ctx.count = count
      local name, v = M.pick(ctx)
      if name and v and v > 0 then best_v, best_ammo = v, name break end
    end
  end
  if best_v <= 0 then return nil end
  local range = (ap.range or 0) * (best_ammo and threat.ammo(best_ammo).range_mod or 1)
  local worm = 0
  for _, en in ipairs(enemies) do if (en.range or 0) > 5 and en.weight > 0 then worm = math.max(worm, en.range) end end
  -- (For the creep plan (`expect.reach_first`) a turret the worms out-range can't be placed and left to fire, whatever it does in damage: the
  -- plan refuses it. So there the reach outweighs the damage a second.)
  local reach = worm > 0 and (range > worm and (expect.reach_first and 3 or 1.4) or 0.7) or 1
  local tough = threat.toughness(proto.get_max_health(), threat.resistances(proto), enemies)
  local durable = 0.75 + 0.25 * math.min(tough / 800, 2)
  local narrow = (ap.turn_range or 1) < 1
  local dead = (ap.min_range or 0) > 0
  -- (Facing the threat, a narrow arc and a dead zone cost nothing: the enemies come at it from that side. Not knowing where from, they do.)
  local arc = (narrow and not expect.bearing) and 0.5 or 1
  local zone = (dead and not expect.bearing) and 0.6 or 1
  return {value = best_v * reach * durable * arc * zone, dps = best_v, ammo = best_ammo, range = range, tough = tough}
end

-- The item placing a turret or wall, from the prototypes: one held, else one that can be crafted now, else one researched. Walls go by
-- health; a turret by turret_value (names never decide: a mod's early turret and the vanilla one are weighed the same way). A turret
-- that needs power (electric ones, and ammo ones like lens lasers) only counts where `at` is supplied. `expect`: {enemies (the list
-- threat.enemies gives, or built from entries), bearing (the threat's direction, if known)}; without it the enemies near the engineer
-- are read. Second result: the reasoning for the choice (what each candidate was worth, the best first).
function M.item_for(force, entity_type, held_of, e, at, expect)
  if entity_type == "ammo-turret" and not expect then
    expect = {enemies = e and threat.enemies(e.surface, e.force, at or e.position, 100) or {}}
  end
  local best, best_score, why = nil, nil, {}
  for _, it in ipairs(placing_items(entity_type)) do
    local n = it.name
    if not it.power or (at and e and M.powered(e, at)) then
      local recipe = force.recipes[n]
      local held = held_of(n) > 0
      if held or (recipe and recipe.enabled) then
        local proto = it.proto
        local score = proto.get_max_health()
        if entity_type == "ammo-turret" then
          local v = turret_value(force, e, proto, held_of, expect)
          if v then
            -- (Held beats makeable now beats only researched, whatever the values: a turret that can't be had is no choice.)
            local tier = held and 3 or ((e and recipe and recipe.enabled and e.get_craftable_count(n) > 0) and 2 or 1)
            score = tier * 1e15 + v.value
            why[#why + 1] = {item = n, score = score, text = n .. ": " .. string.format("%.0f", v.dps) .. " damage a second against what is expected" ..
              (v.ammo and (" with " .. v.ammo) or "") .. ", reach " .. math.floor(v.range) .. ", toughness " .. math.floor(v.tough)}
          else
            score = -1
          end
        else
          if held then score = score + 1e7 end
          if e and recipe and recipe.enabled and e.get_craftable_count(n) > 0 then score = score + 1e6 end
        end
        if not best_score or score > best_score then best, best_score = n, score end
      end
    end
  end
  table.sort(why, function(a, b) return a.score > b.score end)
  local lines = {}
  for i, w in ipairs(why) do if i <= 4 then lines[#lines + 1] = w.text end end
  return best, #lines > 0 and table.concat(lines, "; ") or nil
end

return M
