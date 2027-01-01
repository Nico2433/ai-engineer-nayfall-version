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
--     of the place it is fired from; for a turret (`blast_room`) the room is the distance at which it engages its nearest target - its
--     minimum range, or an enemy at contact with its body - less the distance to its neighbours (other turrets and walls) inside that
--     dead zone, and anything of ours in its firing band leaves none: the ammo's blast + margin must fit in it, nested and cluster
--     blasts counted (threat.blast);
--   * availability: what is held (or at some holder or in chests), what can be hand-crafted now, what has an enabled recipe
--     (`supply` walks that ladder);
--   * the hysteresis: the ammo already loaded stays unless another does 15% more (KEEP), in every caller alike, so no two callers
--     trade a slot's ammo back and forth;
--   * the turret to place (`item_for`, the same valuation of turret + its best ammo against the enemies expected) and the SET of turrets
--     that covers [0, the longest reach] without a dead zone (`turret_set`: the best one, a turret with no minimum range for its inner band,
--     a longer one behind).
--
-- A context (`pick`'s argument), every field optional but `cats`:
--   cats       set of ammo categories the weapon takes (`categories`, `turret_categories`)
--   holder     anything with get_item_count (the character, an inventory, a table of one function) | count: a function(name) -> n
--   least      fewest that count as available (default 1)
--   enemies    the list threat.enemies gives, or a function returning it (read only when two ammos are to be compared)
--   force, ap, turret   the weapon, so the value counts the force's research and the shots a second (else per hit)
--   e, at, ignore       the engineer, where the ammo is fired from, an entity to leave out of the blast guard
--   list       the part of `ammo_list` to look through (a caller that has sorted it already)
--   hand       it goes into a hand gun: no bomb (threat.bomb), loaded or not
--   loaded     the ammo in the slot now (kept unless another does KEEP more); keep_held: it must also be held (`least`) to be kept
--   loaded_n, fill      how many are in the slot now, and the most that would go in: another kind counts only when what goes in is worth
--              KEEP more than what comes out (value times how many), or a few of each would be swapped back and forth for ever
--   tier       function(name, n) -> number: a higher tier beats a lower one whatever the value (ammo with enough rounds behind it)
--   filter     function(name) -> bool: only these;   score  function(name) -> number: replaces the value
--   room       the widest blast (radius + margin) that fits where the turret stands (`blast_room`); with `turret` named and no room given,
--              what its own body leaves (a turret never fires ammo whose blast reaches the dead zone's edge)
local barred = require("scripts.core.barred")
local containers = require("scripts.core.containers")
local geometry = require("scripts.core.geometry")
local poles = require("scripts.knowledge.poles")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local threat = require("scripts.knowledge.threat")
local proto = require("scripts.core.proto")
local gunproto = require("scripts.core.gun_proto")
local enemies = require("scripts.core.enemies")
local techs = require("scripts.knowledge.tech")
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
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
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
local function every_of_type(kind)
  if not by_type[kind] then
    local out = sorted.keys(prototypes.get_item_filtered{{filter = "type", type = kind}})
    by_type[kind] = out
  end
  return by_type[kind]
end
function M.items_of_type(kind) return barred.of(every_of_type(kind)) end

-- The guns a character can carry as its own: every gun item but the hidden ones (a tank's cannon, a spidertron's launchers are items of type gun
-- so that vehicles have guns; they belong to the vehicle - one in a character's slot was fetched or kept as a "backup" nobody could use).
local hand
function M.hand_guns()
  if not hand then
    hand = {}
    for _, g in ipairs(every_of_type("gun")) do
      if not prototypes.item[g].hidden then hand[#hand + 1] = g end
    end
  end
  return barred.of(hand)
end

-- The vehicles that exist as items (a car, a tank, a spidertron: what places a `car` or `spider-vehicle` entity), sorted: {item, type}.
local vehicle_list
function M.vehicle_items()
  if not vehicle_list then
    vehicle_list = {}
    for i, name in ipairs(proto.item_names(function(_, placed) return placed and containers.is_vehicle(placed.type) end)) do
      vehicle_list[i] = {item = name, type = prototypes.item[name].place_result.type}
    end
  end
  return vehicle_list
end

-- How good a gun is against nothing in particular, from its prototype: what its best ammo does a second (area and pellets counted),
-- with its reach for a tie. (Used where no enemy is at hand to weigh it against; with enemies the resistance math decides.)
local gun_ranks = {}
function M.gun_rank(name)
  if gun_ranks[name] then return gun_ranks[name] end
  local ap = gunproto.attack(prototypes.item[name])
  local cats, best = M.categories(ap), 0
  for _, a in ipairs(M.ammo_list()) do
    if cats[a.category] then best = math.max(best, threat.per_shot(threat.ammo(a.name), {}, ap.damage_modifier or 1)) end
  end
  gun_ranks[name] = best * 60 / math.max(ap and ap.cooldown or 1, 1) + (ap and ap.range or 0) * 1e-3
  return gun_ranks[name]
end

-- How far a gun or turret with `ap` reaches with `ammo_name` in it (nil: none): a shell may carry it farther than the weapon's own
-- range (the ammo's range modifier). Every reach asked of a loaded weapon is this.
function M.range_with(ap, ammo_name)
  local range = ap and ap.range or 0
  return ammo_name and range * (threat.ammo(ammo_name).range_mod or 1) or range
end

-- Of the guns (a LuaInventory of them), the slot of the one that takes `ammo_name` and reaches farthest with it (the first on a tie),
-- and that reach.
function M.launcher(guns, ammo_name)
  local cat = threat.category(ammo_name)
  if not cat then return nil end
  local pick, pick_range
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local ap = gunproto.attack(guns[i].prototype)
      if M.categories(ap)[cat] then
        local r = M.range_with(ap, ammo_name)
        if not pick_range or r > pick_range then pick, pick_range = i, r end
      end
    end
  end
  return pick, pick_range
end

---------------------------------------------------------------------------
-- The blast guard

-- A thing as a refusal names it: whose it is, when it isn't of `e`'s own force.
function M.named(e, ent)
  return ent.name .. (ent.force == e.force and "" or " of force " .. ent.force.name)
end
-- The nearest thing of the force's, a friend's or another player's at peace (anything with health but the engineer and ghosts) within `radius` of `position`: it and how far.
-- This is the one question of who is in a blast: every shot that has one asks it. `ignore`: one thing left out; `but`: a type left
-- out; `living`: the blast spares buildings and hurts only what breathes (a poison cloud), so only that is looked for.
function M.own_near(e, position, radius, ignore, but, living)
  local best, best_d
  for _, ent in ipairs(e.surface.find_entities_filtered{position = position, radius = radius, force = enemies.spared(e.force)}) do
    -- (A spidertron's legs are entities of their own: parts of the vehicle, which counts as the one thing, never as a neighbour.)
    if ent ~= e and ent ~= ignore and ent.valid and ent.is_entity_with_health and ent.type ~= "entity-ghost" and ent.type ~= "spider-leg" and ent.type ~= but
        and (not living or ent.prototype.has_flag("breaths-air")) then
      local d = util.distance(position, ent.position)
      if not best_d or d < best_d or (d == best_d and ent.unit_number and best.unit_number and ent.unit_number < best.unit_number) then best, best_d = ent, d end
    end
  end
  return best, best_d
end

M.own_in_line = require("scripts.knowledge.arms_line").own_in_line
local body_radius = util.body_radius
local function attack_of(proto)
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  return ok and ap or nil
end
-- The nearest distance a turret fires at a target: its minimum range, or - the enemies coming to contact - the edge of its own body.
function M.engage_distance(proto)
  local ap = attack_of(proto)
  return math.max(ap and ap.min_range or 0, body_radius(proto) + 0.5)
end
-- The things of ours a blast round a turret's targets must not reach: other turrets, walls and gates within `range` of `p`
-- (from the world: {x, y, r}), the turret itself left out.
local NEIGHBOUR_TYPES = {"ammo-turret", "electric-turret", "fluid-turret", "artillery-turret", "turret", "wall", "gate"}
function M.neighbours(surface, force, p, range, self)
  local out = {}
  for _, ent in ipairs(surface.find_entities_filtered{position = p, radius = range, force = enemies.spared(force), type = NEIGHBOUR_TYPES}) do
    if ent ~= self and ent.valid then out[#out + 1] = {x = ent.position.x, y = ent.position.y, r = body_radius(ent.prototype)} end
  end
  return out
end
-- The widest blast radius (margin not counted) that fits where a turret of `proto` stands at `p` among `others` ({x, y, r}): the target
-- is at least the engage distance E away, so a blast on it comes within E - r of the turret's own edge; a neighbour inside the dead zone
-- (distance s) is left E - s - r from the nearest target; one in the firing band is where enemies stand in contact, left nothing.
-- `p` nil: only the turret itself.
function M.blast_room(proto, p, others)
  local ap = attack_of(proto)
  local e, own = M.engage_distance(proto), body_radius(proto)
  local room = e - own
  local range = ap and ap.range or 0
  for _, o in ipairs(p and others or {}) do
    local s = math.sqrt((o.x - p.x) ^ 2 + (o.y - p.y) ^ 2)
    if s > 0.3 and s - (o.r or 1) <= range then
      if s - (o.r or 1) >= e then room = math.min(room, 0)
      else room = math.min(room, e - s - (o.r or 1)) end
    end
  end
  return math.max(room, 0)
end
-- Whether `name`'s blast (and the margin) fits in `room`: nil when it does, else why not (the same shape as the things blast_hit names).
local function too_wide(name, room)
  local radius = threat.blast(name)
  if radius > 0 and room and radius + M.BLAST_MARGIN > room then
    return {name = "its own turret and neighbours (blast " .. math.floor(radius) .. " + " .. M.BLAST_MARGIN .. " against " .. string.format("%.1f", room) .. " of room)"}
  end
end
M.too_wide = too_wide
-- The room a turret by name has by its body alone (no neighbours known): what a caller placing it somewhere unseen can rely on.
local room_cache = {}
function M.turret_room(name)
  if room_cache[name] == nil then
    local proto = prototypes.entity[name]
    room_cache[name] = proto and M.blast_room(proto) or false
  end
  return room_cache[name] or nil
end
-- The one context for choosing a turret's ammo (`pick` and `supply` take it; the caller adds what is its own: who holds it, how much,
-- what is loaded): a turret of `proto` of `force`, by what each ammo does against the enemies, with the widest blast that fits.
-- `opts`: `surface` and `at` where it stands or will stand (`self`: the standing one itself), `enemies` (else read around `at`),
-- `room` (else by the neighbours at `at`; by its body alone without a place). nil when the turret has no attack of its own.
function M.turret_ctx(force, proto, opts)
  local ap = attack_of(proto)
  if not ap then return nil end
  local surface, at = opts.surface, opts.at
  local placed = surface and at
  return {cats = M.categories(ap), force = force, ap = ap, turret = proto.name,
    enemies = opts.enemies or (placed and threat.enemies(surface, force, at, threat.AT_TURRET)) or {},
    room = opts.room or M.blast_room(proto, at, placed and M.neighbours(surface, force, at, (ap.range or 0) + 4, opts.self) or nil)}
end

-- Where a turret or an artillery piece keeps its ammo (nil: it has none).
function M.ammo_inventory(entity)
  return entity.get_inventory(defines.inventory.turret_ammo) or entity.get_inventory(defines.inventory.artillery_turret_ammo)
    or entity.get_inventory(defines.inventory.artillery_wagon_ammo)
end
-- The turrets that defend where they stand (artillery fires at the far side of the map, not at what comes).
M.DEFENDER_TYPES = {"ammo-turret", "electric-turret", "fluid-turret"}
-- (The same as a set, for the lists kept by type.)
M.DEFENDER_SET = {}
for _, t in ipairs(M.DEFENDER_TYPES) do M.DEFENDER_SET[t] = true end
-- Whether the turret `t` of DEFENDER_TYPES can fire now: ammo in it, or charge, or fluid.
function M.can_fire(t)
  if t.type == "ammo-turret" then
    local inv = M.ammo_inventory(t)
    return inv ~= nil and not inv.is_empty()
  end
  if t.type == "electric-turret" then return t.energy > 0 end
  return t.get_fluid_count() > 0
end
-- The turrets of `force` (whoever built them) within `radius` of `at` that can fire: what "there are turrets there" means.
-- `most`: stop at so many (1 asks whether there is any).
function M.defenders(surface, force, at, radius, most)
  local out = {}
  for _, t in ipairs(surface.find_entities_filtered{position = at, radius = radius, force = force, type = M.DEFENDER_TYPES}) do
    if M.can_fire(t) then
      out[#out + 1] = t
      if #out == most then break end
    end
  end
  return out
end

-- The names of the ammo in the pack of `e` that a gun with `ap` takes.
function M.held_for(e, ap)
  local cats, out = M.categories(ap), {}
  for _, st in ipairs(e.get_main_inventory().get_contents()) do
    local cat = threat.category(st.name)
    if cat and cats[cat] then out[#out + 1] = st.name end
  end
  return out
end
-- Whether a gun of the engineer has nothing loaded though its pack holds ammo of its kind (it was kept out beside own buildings, or never put in).
function M.slot_unloaded(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #guns do
    if guns[i].valid_for_read and not ammo[i].valid_for_read and #M.held_for(e, gunproto.attack(guns[i].prototype)) > 0 then return true end
  end
  return false
end
-- Ammo loaded in a standing turret that blows beyond its room (its body, neighbours and walls round it): {ammo, room} or nil.
function M.turret_unsafe_ammo(t)
  local inv = M.ammo_inventory(t)
  if not inv then return nil end
  -- (Only ammo that blasts can be unsafe: plain ammo - almost all of it - costs no search for neighbours.)
  local blasts = false
  for i = 1, #inv do if inv[i].valid_for_read and threat.blast(inv[i].name) > 0 then blasts = true break end end
  if not blasts then return nil end
  local ap = attack_of(t.prototype)
  local loaded = inv[1] and inv[1].valid_for_read and inv[1].name or nil
  local room = M.blast_room(t.prototype, t.position, M.neighbours(t.surface, t.force, t.position, M.range_with(ap, loaded) + 4, t))
  for i = 1, #inv do
    if inv[i].valid_for_read and too_wide(inv[i].name, room) then return {ammo = inv[i].name, room = room, slot = i} end
  end
end

-- What of ours the blast of `name` would reach from `at` (the nearest, or nil: none, a flat shot, or no place to judge from).
function M.blast_hit(e, name, at, ignore)
  if not (e and at) then return nil end
  local radius = threat.blast(name)
  return radius > 0 and M.own_near(e, at, radius + M.BLAST_MARGIN, ignore) or nil
end

-- The ammo of a slot goes back into the pack `main`.
function M.unload(slot, main) util.move_stack(slot, main) end
-- Area ammo loaded in `slot` comes out into `main` when its blast would reach something of ours round `at` (inserting rockets into a
-- character loads them straight into the gun's slot). Returns {ammo, hits} when it did.
function M.unload_unsafe(e, slot, main, at, ignore)
  if not slot.valid_for_read then return nil end
  local name = slot.name
  local hit = M.blast_hit(e, name, at, ignore)
  if not hit then return nil end
  M.unload(slot, main)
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

-- What the gun item `gun` does a second for `force` against `enemies` (threat entries; none: against nothing in particular) with
-- `ammo` in it, or with the best ammo there is for it. Resistances and research are counted as the game applies them, and a shot is
-- worth no more than what it hits has left (a rocket on a small biter). Who has the ammo, and how much, is the caller's to weigh.
-- 0: nothing goes into it. This is the question of one tough target, on which all of a shot lands: a crowd is crowd_value's.
M.NOTHING = 0.01 -- damage a second: the least gun_value counts on one enemy, so a gun that can't hurt it at all reads this
function M.gun_value(force, gun, enemies, ammo)
  local ap = attack_of(prototypes.item[gun])
  if not ap then return 0 end
  local function with_ammo(name)
    local st, info = threat.shot_stats(force, ap, name), threat.ammo(name)
    if not (enemies and #enemies > 0) then return threat.per_shot(info, {}, st.mult) * st.rate + threat.over_time(info, {}, st.mult) end
    local hp, time = 0, 0
    for _, en in ipairs(enemies) do
      -- (`at`: its distance, when known: a shell's pellets spread and only those that land there count.)
      local per = threat.per_shot(info, en.resist, st.mult) * (en.at and threat.landed(info, en.at) or 1)
      local dps = math.min(per, en.health) * st.rate + threat.over_time(info, en.resist, st.mult)
      local w = en.weight * en.health
      hp, time = hp + w, time + w / math.max(dps, M.NOTHING)
    end
    return hp / math.max(time, 1e-9)
  end
  if ammo then return with_ammo(ammo) end
  local cats, best, hand = M.categories(ap), 0, not prototypes.item[gun].hidden -- (a vehicle's gun is a hidden item)
  for _, x in ipairs(M.ammo_list()) do
    if cats[x.category] and not (hand and threat.bomb(x.name)) then best = math.max(best, with_ammo(x.name)) end
  end
  return best
end

-- What `gun` with `ammo` does a second to a crowd of `enemies`, the question of the gun for the bulk: as gun_value, but each pellet is
-- capped by itself, for each may hit another one. That not all of them land is the caller's to count.
function M.crowd_value(force, gun, enemies, ammo)
  local info = threat.ammo(ammo)
  if not (enemies and enemies[1] and info.line and info.hits) then return M.gun_value(force, gun, enemies, ammo) end
  local st = threat.shot_stats(force, attack_of(prototypes.item[gun]), ammo)
  local hp, time = 0, 0
  for _, en in ipairs(enemies) do
    local shot = 0
    for _, h in ipairs(info.hits) do shot = shot + h.count * math.min(threat.after(h.amount * st.mult, en.resist[h.type]), en.health) end
    local w = en.weight * en.health
    hp, time = hp + w, time + w / math.max(shot * st.rate + threat.over_time(info, en.resist, st.mult), 0.01)
  end
  return hp / math.max(time, 1e-9)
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
  local room = ctx.room or (ctx.turret and M.turret_room(ctx.turret)) or nil
  for _, a in ipairs(ctx.list or M.ammo_list()) do
    if ctx.cats[a.category] and not barred.has(a.name) and not (ctx.hand and threat.bomb(a.name)) and (not ctx.filter or ctx.filter(a.name)) then
      local n = count(a.name)
      if n >= least then
        local hit = M.blast_hit(ctx.e, a.name, ctx.at, ctx.ignore) or too_wide(a.name, room)
        if hit then
          off = off or {ammo = a.name, hits = hit.name}
        else
          cands[#cands + 1] = {name = a.name, n = n, tier = ctx.tier and ctx.tier(a.name, n) or 0}
        end
      end
    end
  end
  if #cands == 0 then return nil, nil, 0, off end
  local loaded = not barred.has(ctx.loaded) and ctx.loaded or nil
  if loaded and (ctx.loaded_n or 0) > 0 then
    local stays, better = nil, {}
    for _, c in ipairs(cands) do
      if c.name ~= loaded then
        stays = stays or M.value(loaded, ctx) * ctx.loaded_n * M.KEEP
        if M.value(c.name, ctx) * math.min(c.n, ctx.fill or c.n) > stays then better[#better + 1] = c end
      else better[#better + 1] = c end
    end
    cands = better
    if #cands == 0 then return nil, nil, 0, off end
  end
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
    if ctx.cats[threat.category(loaded) or ""] and not (ctx.hand and threat.bomb(loaded)) and (not ctx.filter or ctx.filter(loaded)) then
      local n = count(loaded)
      local tier = ctx.tier and ctx.tier(loaded, n) or 0
      if (not ctx.keep_held or n >= least) and tier >= best.tier and not M.blast_hit(ctx.e, loaded, ctx.at, ctx.ignore) and not too_wide(loaded, room) then
        local lv = M.value(loaded, ctx)
        -- (A higher tier wins whatever the values, for what is loaded too, though the pack has no more of it.)
        if tier > best.tier or best.v <= lv * M.KEEP then return loaded, lv, n, off end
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
-- `count(name)`: how many could be made (default: from what is held).
function M.craftable(e, ctx, count)
  local function craftable(n)
    if count then return count(n) end
    return handcraft.count(e, n)
  end
  return (M.pick(with(ctx, {count = craftable, holder = false, least = 1})))
end
-- The best ammo of `ctx.cats` that has an enabled recipe, whatever is held.
function M.makeable(force, ctx)
  local function recipe(n)
    local r = handcraft.enabled_for(force, n)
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

-- How many of item `n` (normal quality) these chests hold together.
function M.count_in(chests, n)
  local sum = 0
  for _, c in ipairs(chests) do sum = sum + c.get_item_count({name = n, quality = "normal"}) end
  return sum
end

-- The best ammo among chests (the sum of what they hold, normal quality): name, the chest holding most of it, how many it holds.
function M.in_chests(chests, ctx)
  local name = M.pick(with(ctx, {count = function(n) return M.count_in(chests, n) end, holder = false}))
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

-- Whether a `proto` placed at `p` would have power (where a turret that needs it can work): a pole of the force supplies the
-- ground it takes and has a power source on its network. (The sources are only looked for once a pole supplies it.)
function M.powered(e, p, proto)
  local known = {}
  return poles.supplier(e.surface, e.force, geometry.footprint(proto, p, 0), function(pole)
    return poles.network_fed(pole, known)
  end) ~= nil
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
    for i, name in ipairs(proto.item_names(function(_, placed)
      return placed and (placed.type == entity_type or (entity_type == "ammo-turret" and placed.type == "electric-turret"))
    end)) do
      local placed = prototypes.item[name].place_result
      out[i] = {name = name, proto = placed, power = M.needs_power(placed)}
    end
    placing[entity_type] = out
  end
  return placing[entity_type]
end
-- The same lists, built ahead (kit_roles' warm).
function M.warm_placing(entity_type) placing_items(entity_type) end
-- Whether item_for, asked without a place, would name anything: one held or researched. Only a yes or no, so nothing is valued.
function M.available(force, entity_type, held_of)
  for _, it in ipairs(placing_items(entity_type)) do
    local recipe = not it.power and handcraft.enabled_for(force, it.name)
    if not (it.power or barred.has(it.name)) and (held_of(it.name) > 0 or (recipe and recipe.enabled)) then return true end
  end
  return false
end
-- The entity an item places when fortify can put it up and have it fire (an ammo or electric turret; no fluid is piped to one), else nil.
function M.fortify_turret(item)
  local ip = prototypes.item[item]
  local placed = ip and ip.place_result
  if placed and (placed.type == "ammo-turret" or placed.type == "electric-turret") then return placed end
end
-- The technology to research for an ammo turret, whatever the mods call it: of those unlocking a recipe for one, the
-- fewest to research on the way; nil when none can be.
function M.turret_research(force)
  local names = {}
  for _, it in ipairs(placing_items("ammo-turret")) do
    if it.proto.type == "ammo-turret" then
      for _, recipe in ipairs(proto.recipes_making(it.name)) do
        for _, tech in ipairs(proto.unlockers(recipe)) do names[#names + 1] = tech end
      end
    end
  end
  local tech = techs.best(force, names)
  return tech and tech.name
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
-- it can't face the threat. Its ammo is the best of what is held or can be made now (only without any, what is researched: `dry`).
-- `expect`: {enemies, bearing, reach_first}.
local function turret_value(force, e, proto, held_of, expect)
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  if not (ok and ap) then return nil end
  local enemies = expect.enemies or {}
  local best_v, best_ammo, dry = 0, nil, nil
  if proto.type == "electric-turret" then
    best_v = threat.value_vs(force, ap, nil, enemies, proto.name)
  else
    local cats = M.categories(ap)
    local ctx = {cats = cats, force = force, ap = ap, enemies = enemies, turret = proto.name, holder = false,
      -- (Not ammo that blows up over a radius round the turret's own ground: the turrets stand where the enemies come.)
      filter = function(n) return threat.blast(n) <= 8 end}
    local function ready(n)
      return (held_of(n) > 0 or (e and handcraft.count(e, n) > 0)) and 1 or 0
    end
    local function researched(n)
      local r = handcraft.enabled_for(force, n)
      return (r and r.enabled) and 1 or 0
    end
    -- (Ammo in hand or that can be made now first; only without any, what is researched.)
    for _, count in ipairs({ready, researched}) do
      ctx.count = count
      local name, v = M.pick(ctx)
      if name and v and v > 0 then best_v, best_ammo, dry = v, name, count == researched or nil break end
    end
  end
  if best_v <= 0 then return nil end
  local range = M.range_with(ap, best_ammo)
  local worm = 0
  for _, en in ipairs(enemies) do if (en.range or 0) >= threat.MELEE_RANGE and en.weight > 0 then worm = math.max(worm, en.range) end end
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
  return {value = best_v * reach * durable * arc * zone, dps = best_v, ammo = best_ammo, range = range, tough = tough, min = ap.min_range or 0, dry = dry}
end

-- The candidates that place an entity of a type, from the prototypes: {item, proto, score, tier, v, held} each (an ammo turret: v the
-- turret_value, tier 3 held, 2 makeable now, 1 only researched (held with no round for it held or to be made: between), score
-- = tier * 1e15 + value; a wall: by health, held and makeable now first), and the reasoning lines (the best first). A turret that needs power (electric ones, and ammo ones like lens lasers) only counts
-- where `at` is supplied.
local function candidates(force, entity_type, held_of, e, at, expect)
  local out, why = {}, {}
  for _, it in ipairs(placing_items(entity_type)) do
    local n = it.name
    if not barred.has(n) and (not it.power or (at and e and M.powered(e, at, it.proto))) and not (expect and expect.front and not gunproto.holds_front(it.proto)) then
      local recipe = handcraft.enabled_for(force, n)
      local held = held_of(n) > 0
      if held or (recipe and recipe.enabled) then
        local proto = it.proto
        local score = proto.get_max_health()
        local c = {item = n, proto = proto, held = held}
        if entity_type == "ammo-turret" then
          local v = turret_value(force, e, proto, held_of, expect)
          if v then
            -- (Held beats makeable now beats only researched, whatever the values: a turret that can't be had is no choice.)
            -- (Nor is one there is no round for, beside one that has them.)
            local tier = held and 3 or ((e and handcraft.count(e, n) > 0) and 2 or 1)
            if v.dry then tier = held and 1.5 or 1 end
            score = tier * 1e15 + v.value
            c.tier, c.v = tier, v
            why[#why + 1] = {item = n, score = score, text = n .. ": " .. string.format("%.0f", v.dps) .. " damage a second against what is expected" ..
              (v.ammo and (" with " .. v.ammo) or "") .. ", reach " .. math.floor(v.range) .. ", toughness " .. math.floor(v.tough)}
          else
            score = -1
          end
        else
          if held then score = score + 1e7 end
          if e and handcraft.count(e, n) > 0 then score = score + 1e6 end
        end
        c.score = score
        out[#out + 1] = c
      end
    end
  end
  table.sort(why, function(a, b) return a.score > b.score end)
  local lines = {}
  for i, w in ipairs(why) do if i <= 4 then lines[#lines + 1] = w.text end end
  return out, #lines > 0 and table.concat(lines, "; ") or nil
end
local function expecting(entity_type, e, at, expect)
  if entity_type == "ammo-turret" and not expect then
    return {enemies = e and threat.enemies(e.surface, e.force, at or e.position, threat.AROUND) or {}}
  end
  return expect
end
local function best_of(list)
  local best
  for _, c in ipairs(list) do
    if not best or c.score > best.score then best = c end
  end
  return best
end

-- The item placing a turret or wall, from the prototypes: one held, else one that can be crafted now, else one researched. Walls go by
-- health; a turret by turret_value (names never decide: a mod's early turret and the vanilla one are weighed the same way). `expect`:
-- {enemies (the list threat.enemies gives, or built from entries), bearing (the threat's direction, if known), front (only a turret that
-- holds_front)}; without it the enemies near the engineer are read. Second result: the reasoning for the choice (what each candidate was worth, the best first).
function M.item_for(force, entity_type, held_of, e, at, expect)
  expect = expecting(entity_type, e, at, expect)
  local list, why = candidates(force, entity_type, held_of, e, at, expect)
  local best = best_of(list)
  return best and best.item or nil, why
end

-- The SET of turrets to put round a place so that [0, the longest reach] has no dead zone: the best turret (as item_for), and, when it
-- has a minimum range, the best turret of the same standing without one for the inner band (the long one stands behind); when another
-- of that standing reaches 25% farther beyond what the inner one covers - and has a dead zone or is far longer - it too, for the outer
-- band. Entries {item, role = "inner"|"outer"|"all", min, range, ammo, value}, inner first; the third result says the gap left
-- ({from, to}) when no turret covers the middle, else nil. Names never decide: the prototypes' ranges do.
function M.turret_set(force, held_of, e, at, expect)
  expect = expecting("ammo-turret", e, at, expect)
  local list, why = candidates(force, "ammo-turret", held_of, e, at, expect)
  local ranked = {}
  for _, c in ipairs(list) do if c.v then ranked[#ranked + 1] = c end end
  table.sort(ranked, function(a, b)
    if a.score ~= b.score then return a.score > b.score end
    return a.item < b.item
  end)
  local primary = ranked[1]
  if not primary then return {}, why, nil end
  local function entry(c, role) return {item = c.item, role = role, min = c.v.min, range = c.v.range, ammo = c.v.ammo, value = c.v.value} end
  local same = {}
  for _, c in ipairs(ranked) do if c.tier == primary.tier then same[#same + 1] = c end end
  local inner, outer = primary, nil
  if primary.v.min > 0 then
    inner = nil
    -- (No minimum range first, then the smallest; the best value among them.)
    for _, c in ipairs(same) do
      if not inner or c.v.min < inner.v.min or (c.v.min == inner.v.min and c.score > inner.score) then inner = c end
    end
    outer = primary
    if inner.v.min >= primary.v.min then inner = nil end
  else
    for _, c in ipairs(same) do
      if c.item ~= primary.item and c.v.range >= 1.25 * primary.v.range and (c.v.min > 0 or c.v.range >= 1.5 * primary.v.range)
        and (not outer or c.v.range > outer.v.range) then outer = c end
    end
  end
  local set, gap = {}, nil
  if inner and outer then
    set[1], set[2] = entry(inner, "inner"), entry(outer, "outer")
    if outer.v.min > inner.v.range then gap = {from = math.floor(inner.v.range), to = math.floor(outer.v.min)} end
  elseif inner then
    set[1] = entry(inner, "all")
  else
    set[1] = entry(outer or primary, "all")
    if (outer or primary).v.min > 0 then gap = {from = 0, to = math.floor((outer or primary).v.min)} end
  end
  return set, why, gap
end

function M.grid_cells(name)
  local grid = prototypes.item[name].equipment_grid
  return grid and grid.width * grid.height or 0
end
-- Whether armor `a` is at least as good as `b` in every resistance and in grid cells, and better somewhere. (No damage mix in it,
-- so it never takes off what `arm` chose against the enemies at hand.)
function M.outclasses(a, b)
  local ra, rb = threat.resistances(prototypes.item[a]), threat.resistances(prototypes.item[b])
  local better = M.grid_cells(a) > M.grid_cells(b)
  if M.grid_cells(a) < M.grid_cells(b) then return false end
  local kinds = {}
  for k in pairs(ra) do kinds[k] = true end
  for k in pairs(rb) do kinds[k] = true end
  for k in pairs(kinds) do
    for _, field in ipairs({"decrease", "percent"}) do
      local x, y = ra[k] and ra[k][field] or 0, rb[k] and rb[k][field] or 0
      if x < y then return false end
      better = better or x > y
    end
  end
  return better
end

return M
