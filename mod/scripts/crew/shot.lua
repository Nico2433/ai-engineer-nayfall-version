-- What it fires at and with which gun (`engineer.choose`, one row an asker: by itself on foot and from a seat, in an escape,
-- cutting into a job's shot, a siege, a rocket waiting, a clear, a hunt); and the engineer's own gun holds fire when its shot would reach own things (`engineer.shoot_guard`).
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")
local arms_line = require("scripts.knowledge.arms_line")
local gunproto = require("scripts.core.gun_proto")
local worn = require("scripts.crew.worn")
local BLAST_MARGIN = arms.BLAST_MARGIN
local own_near = arms.own_near
local M = {}
local F -- (the engineer facade: `reserved` and `aim`, the reflex's)
function M.init(facade) F = facade end

-- Whether the body may fire at `entity` by itself: another force's player only once that very one has struck this engineer
-- (`rec.struck_by`: the character, by its unit number), at war with them or not. Everything else is for the hostility rule.
function M.may_shoot(rec, entity)
  return entity.type ~= "character" or (rec.struck_by or {})[entity.unit_number] ~= nil
end
local function mark(rec, who)
  if who and who.object_name == "LuaPlayer" then who = who.character end
  if who and who.valid and who.type == "character" and who.force ~= rec.entity.force then
    rec.struck_by = rec.struck_by or {}
    rec.struck_by[who.unit_number] = who
  end
end
-- A hit on the engineer's body, or on the vehicle it sits in: whoever fired is marked, those inside for a vehicle's gun. (Like a
-- force's mark as an aggressor it doesn't wear off.)
function M.struck(rec, cause)
  if not (cause and cause.valid) then return end
  if cause.type == "car" or cause.type == "spider-vehicle" then
    mark(rec, cause.get_driver())
    mark(rec, cause.get_passenger())
  else mark(rec, cause) end
end
-- A mark goes with its character: dead, or no longer in the world.
function M.forget_gone(rec)
  for n, who in pairs(rec.struck_by or {}) do
    if not who.valid then rec.struck_by[n] = nil end
  end
end
local NEST_SIZE = 8 -- a gun's range is measured to what it hits, not to its middle

-- The engineer's own gun holds fire when its ammo's blast would reach something of ours around the target.
-- Whether a shot whose effect is `info` (threat.ammo / threat.capsule's info) landing at `position` could reach what stands at `from`
-- (the shooter, or the vehicle it sits in): `info.own` is the widest area that can hit the shooter's own force, characters included.
local function reaches_from(from, info, position)
  return (info.own or 0) > 0 and util.distance(from, position) <= info.own + BLAST_MARGIN
end
M.reaches_from = reaches_from
-- "May this blast fire here?", the one rule, for every body and gun: true, or false and what of ours it would reach (nil: the shooter
-- itself, or the pellets' line). `position`: the target; nil: none, round the body and every nest in reach. `by`: {body = the vehicle
-- that fires (nil: the engineer), range = its gun's reach (nil: the widest of the ammo's category), planned = the body isn't at the
-- place it will fire from}.
function M.clear_to_fire(rec, ammo_name, position, by)
  local e = rec.entity
  by = by or {}
  local body = by.body or e
  local info = threat.ammo(ammo_name)
  -- (With the force's friendly fire off, a shot never hurts what is ours: tested with a shotgun and a wall.)
  if position and not by.body and info.line and e.force.friendly_fire then
    local _, reach = arms.launcher(e.get_inventory(defines.inventory.character_guns), ammo_name)
    reach = reach or by.range or threat.reach_of(threat.category(ammo_name))
    if arms.own_in_line(e, position, info.scatter, info.strikes, reach) then return false end
  end
  if info.own <= 0 then return true end
  -- (A clear's atomic rocket is fired by its own plan, which doesn't ask here.)
  if threat.bomb(ammo_name) and not e.vehicle and not by.body then return false end
  -- The shooter itself (own_near leaves the engineer out): a target inside the blast is too close for the shot.
  if position and not by.planned and reaches_from(body.position, info, position) then return false end
  local radius = info.own + BLAST_MARGIN
  local ignore = (by.planned or not position) and by.body or nil
  local hit = own_near(e, position or body.position, radius, ignore)
  if hit then return false, hit end
  -- (Nor does the game always shoot what is aimed at: it passes over what rounds in flight will kill for a nest or worm in reach.
  -- Those stand still, so each is asked too. Planned, it may fire from any side: the reach on both sides of the target.)
  local reach = (by.range or threat.reach_of(threat.category(ammo_name)) or 0) + NEST_SIZE
  local from = body.position
  if by.planned then from, reach = position, reach * 2 end
  for _, nest in ipairs(enemies.near(e.surface, e.force, from, reach, enemies.BASE_TYPES)) do
    hit = own_near(e, nest.position, radius, ignore)
    if hit then return false, hit end
  end
  return true
end
local BLAST_WAIT = 5 * 60 -- refused this long for something of ours: given up (a clear called off, a spidertron sent home)
-- Whether that wait is over: `on` (a job, one of a fleet) keeps since when (`blocked_since`); `refused`: whether it is refused now.
function M.waited(on, refused)
  if not refused then on.blocked_since = nil return false end
  on.blocked_since = on.blocked_since or game.tick
  if game.tick - on.blocked_since <= BLAST_WAIT then return false end
  on.blocked_since = nil
  return true
end
-- Its own aim is a switch left standing till the next look (or for good, after a weapons report), and enemies walk up to what is near: so
-- round the vehicle this much past the blast and its margin, nothing of ours, whoever stands there now.
local AIM_LEAD = 6
-- The same rule for a vehicle that aims by itself (`by.body`, `by.range`): every enemy in its reach is a possible target, and nothing of
-- ours may be near it (AIM_LEAD). `by.self`: an enemy so near that the blast reaches the vehicle counts too. `by.but`: a type that isn't
-- counted as ours (the fleet's own spidertrons).
function M.aim_may_fire(rec, ammo_name, by)
  local e, body = rec.entity, by.body
  local info = threat.ammo(ammo_name)
  if info.own <= 0 then return true end
  local radius = info.own + BLAST_MARGIN
  local near = own_near(e, body.position, radius + AIM_LEAD, body, by.but)
  if near then return false, near end
  -- (With nothing of ours anywhere in reach no enemy needs asking about.)
  local ours = own_near(e, body.position, by.range + radius, body, by.but)
  if not (ours or by.self) then return true end
  for _, foe in ipairs(enemies.near(e.surface, e.force, body.position, by.range, enemies.HOSTILE_TYPES)) do
    if by.self and reaches_from(body.position, info, foe.position) then return false end
    local hit = ours and own_near(e, foe.position, radius, body, by.but)
    if hit then return false, hit end
  end
  return true
end

-- What is in each gun slot, from the gun and the ammo loaded (never from a name). `area` of a gun with nothing loaded isn't said:
-- what it could fire takes counting what can be made, and whoever shoots now (select, engage) only asks about the loaded ones.
function M.slots(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local list = {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local a = ammo[i]
      local loaded = a.valid_for_read and a.name or nil
      list[#list + 1] = {slot = i, gun = guns[i].name, range = arms.range_with(gunproto.attack(guns[i].prototype), loaded),
        area = loaded and threat.hits_area(loaded), ammo = loaded, count = loaded and a.count or 0}
    end
  end
  return list
end
-- Which gun is in hand: the long-range one while the nearest enemy is beyond the short one's reach, the short one when they are
-- close (cornered), the area one only for a clump of them with nothing of ours in the blast. Never the area one near own buildings.
-- `without`: a slot kept for something else (helping's priority gun), which isn't chosen among.
function M.select(rec, without)
  local e = rec.entity
  worn.unload_bombs(rec)
  local list = {}
  for _, s in ipairs(M.slots(e)) do
    if s.slot ~= without then list[#list + 1] = s end
  end
  if #list < 2 then
    local only = without and list[1]
    if only and only.ammo and e.selected_gun_index ~= only.slot then F.aim(rec, {slot = only.slot, defence = true}) end
    return
  end
  local loaded = {}
  for _, s in ipairs(list) do if s.ammo then loaded[#loaded + 1] = s end end
  if #loaded == 0 then return end
  local widest = 0
  for _, s in ipairs(loaded) do if s.range > widest then widest = s.range end end
  local nearest, nd
  local near_count = 0
  for _, en in ipairs(enemies.near(e.surface, e.force, e.position, widest + 2, enemies.ROAMING_TYPES)) do
    local d = util.distance(e.position, en.position)
    if not nd or d < nd then nearest, nd = en, d end
  end
  local short, long, area
  for _, s in ipairs(loaded) do
    if s.area then if not (s.ammo and threat.bomb(s.ammo)) and (not area or s.range > area.range) then area = s end
    else
      if not short or s.range < short.range then short = s end
      if not long or s.range > long.range then long = s end
    end
  end
  local pick_slot
  if nearest then
    near_count = #enemies.near(e.surface, e.force, nearest.position, 6, enemies.ROAMING_TYPES)
    local blast = area and threat.blast(area.ammo) or 0
    if area and near_count >= 3 and nd <= area.range and (blast == 0 or (nd > blast + arms.BLAST_MARGIN and arms.own_near(e, nearest.position, blast + arms.BLAST_MARGIN) == nil
      and arms.own_near(e, e.position, blast + arms.BLAST_MARGIN) == nil)) then
      pick_slot = area
    else
      -- The priority target and the gun for it (M.engage); the old short/long rule when there is none.
      local eng = M.engage(rec, without)
      if eng then
        for _, s in ipairs(loaded) do if s.slot == eng.slot then pick_slot = s end end
      end
      if not pick_slot then
        if short and long and (nd <= short.range or long.ammo == F.reserved(rec)) then pick_slot = short else pick_slot = long or short end
      end
    end
  end
  -- Pellets would go through something of ours on the way: the other gun instead (the guard holds fire with no other).
  if pick_slot and nearest and not M.clear_to_fire(rec, pick_slot.ammo, nearest.position) then
    for _, s in ipairs(loaded) do
      if s ~= pick_slot and not s.area and M.clear_to_fire(rec, s.ammo, nearest.position) then pick_slot = s break end
    end
  end
  local current = e.selected_gun_index or 1
  -- No enemy near: whatever is in hand stays, unless it is an area gun with something of ours in its blast.
  if not pick_slot then
    for _, s in ipairs(list) do
      if s.slot == current and s.area and s.ammo and arms.own_near(e, e.position, threat.blast(s.ammo) + arms.BLAST_MARGIN) then pick_slot = long or short end
    end
  end
  if pick_slot and pick_slot.slot ~= current then F.aim(rec, {slot = pick_slot.slot, defence = true}) end
end
---------------------------------------------------------------------------
-- Target priority and the gun per target (what the engineer shoots first, and with which gun).
--
-- Each hostile mobile thing within reach of a loaded gun is scored (threat.priority); the biggest score is the priority target.
-- For a target every non-area gun is worth min(damage of a shot after the target's resistances, the health it has) times the shots
-- a second: a slow heavy shot is wasted on a small unit (the overkill) and is the gun for a big one; few rounds left are kept for
-- the priority target. The area gun is left to M.select's clump rule. The pick is kept unless another is clearly better, so it
-- doesn't flip from tick to tick.
local KEEP, KEEP_TICKS = threat.KEEP, threat.KEEP_TICKS
-- A heavy gun (a shot several times another's, fired slower, as combat/gear judges it) is left out for what the other one kills within this.
local HEAVY_SHOT, KILL_SECONDS = 3, 3
-- What gun `s` is worth against `foe` from here, whether or not it reaches yet; 0: it can't hurt it.
local function worth(e, s, foe)
  -- (At least 1 of health: on a sliver every gun would read as one that can't hurt it.)
  local value = arms.gun_value(e.force, s.gun, {{resist = threat.resistances(foe.prototype), health = math.max(foe.health, 1), weight = 1,
    at = util.distance(e.position, foe.position)}}, s.ammo)
  return value > arms.NOTHING * 1.01 and value or 0
end
-- The loaded guns that choose among themselves (not the area one, not rounds a siege counts on, not `without`), the widest reach
-- of them, and `round`: the seconds the slowest of them takes a round, a second at most (what comes meanwhile can't be answered).
local function ready(rec, without)
  local e = rec.entity
  local guns, widest, round = {}, 0, 0
  local held_back = F.reserved(rec)
  for _, s in ipairs(M.slots(e)) do
    if s.ammo and not s.area and s.ammo ~= held_back and s.slot ~= without then
      local ap = gunproto.attack(prototypes.item[s.gun])
      s.stats = threat.shot_stats(e.force, ap, s.ammo)
      s.info = threat.ammo(s.ammo)
      guns[#guns + 1] = s
      widest = math.max(widest, s.range)
      round = math.min(math.max(round, 1 / s.stats.rate), 1)
    end
  end
  return guns, widest, round
end
-- {slot, target} for the moment, or nil when no loaded gun is for anything in view. The gun may not reach its target yet: it is taken
-- in hand and waits.
function M.engage(rec, without)
  local e = rec.entity
  local guns, widest, round = ready(rec, without)
  if #guns == 0 then return nil end
  local held = rec.engage
  local target, best = threat.priority(enemies.near(e.surface, e.force, e.position, widest, enemies.ROAMING_TYPES), e.position, threat.worn(e), held, nil, round)
  if not best then return nil end
  local hp = target.health
  local d = util.distance(e.position, target.position)
  local function value_of(s)
    local value = worth(e, s, target)
    -- (Rounds left: a gun nearly out is the priority target's, and loses the rest.)
    local rounds = s.count * (prototypes.item[s.ammo].magazine_size or 1)
    if rounds < 10 and target ~= best then value = value * rounds / 10 end
    if d < (s.stats.dead or 0) then value = 0 end -- (its rounds fly past it)
    return value
  end
  for _, s in ipairs(guns) do
    s.value, s.alpha = value_of(s), threat.per_shot(s.info, {}, s.stats.mult)
  end
  -- The heavy one is for what the others hurt badly, what hurts us from past their reach, or when nothing else is loaded.
  local function reaches_past(s)
    local ok, ap = pcall(function() return gunproto.attack(target.prototype) end)
    local theirs = ok and ap and ap.range or 0
    return theirs > s.range and d <= theirs + 2
  end
  local function spares(heavy)
    for _, s in ipairs(guns) do
      if s ~= heavy and heavy.alpha >= HEAVY_SHOT * s.alpha and heavy.stats.rate < s.stats.rate and hp <= s.value * KILL_SECONDS
          and not reaches_past(s) then return true end
    end
    return false
  end
  local function heavier(a, b) return a.alpha >= HEAVY_SHOT * b.alpha and a.stats.rate < b.stats.rate end
  local fit = {}
  for _, s in ipairs(guns) do
    -- (Out of reach it is only waited for when it spares a heavy shot; otherwise what reaches fires.)
    local waits = false
    for _, other in ipairs(guns) do waits = waits or (heavier(other, s) and spares(other)) end
    if not spares(s) and (s.range >= d or waits) then fit[#fit + 1] = s end
  end
  -- A gun whose round a tree or rock takes waits while another's line is clear.
  local clear = {}
  for _, s in ipairs(fit) do
    if s.value > 0 and not arms_line.blocked(rec, target, s.info) then clear[#clear + 1] = s end
  end
  if #clear > 0 then fit = clear end
  local pick
  for _, s in ipairs(fit) do
    -- (Of two that kill it alike, the one that reaches farther: not the one in the lower slot.)
    if s.value > 0 and (not pick or s.value > pick.value or s.value == pick.value and s.range > pick.range) then pick = s end
  end
  if not pick then return nil end
  if held and held.slot ~= pick.slot and game.tick - held.tick < KEEP_TICKS then
    for _, s in ipairs(fit) do
      if s.slot == held.slot and s.value * KEEP >= pick.value then pick = s end
    end
  end
  if not held or held.target ~= target or held.slot ~= pick.slot then
    rec.engage = {target = target, slot = pick.slot, tick = game.tick, gun = pick.gun, ammo = pick.ammo}
  end
  rec.engage.seen = game.tick
  return rec.engage
end
---------------------------------------------------------------------------
-- What is shot at, and with which gun: one row an asker (ROWS), asked by `M.choose`. It works out; `engineer.aim` alone pulls the
-- trigger. (M.select puts the gun in hand as it chooses, and is refused there when a job asked this tick.)
-- Who counts, `range` tiles round `from`: the hostile things of `types` it may fire at by itself (M.may_shoot).
local function seen(rec, from, range, types)
  local e, out = rec.entity, {}
  for _, u in ipairs(enemies.near(e.surface, e.force, from, range, types)) do
    if M.may_shoot(rec, u) then out[#out + 1] = u end
  end
  return out
end
-- Anything mobile of a force that is an enemy of ours (the biters' force, a mod's natives): by type, not by force name.
local function roaming(rec, from, range) return seen(rec, from, range, enemies.ROAMING_TYPES) end
-- And while getting away, worms and what else shoots (nests and worms are left alone otherwise).
local ESCAPING = {table.unpack(enemies.ROAMING_TYPES)}
ESCAPING[#ESCAPING + 1] = "turret"
for _, t in ipairs(enemies.ARMED_TYPES) do ESCAPING[#ESCAPING + 1] = t end
local function escaping(rec, from, range) return seen(rec, from, range, ESCAPING) end
-- The priority target when the gun in slot `index` is the one picked for it and reaches it, else the nearest of who counts.
local function engaged(rec, row, index, range)
  local e, eng = rec.entity, rec.engage
  if eng and eng.slot == index and eng.target and eng.target.valid and game.tick - (eng.seen or eng.tick) < 60
      and util.distance(e.position, eng.target.position) <= range then
    return eng.target
  end
  return geometry.nearest(row.who(rec, e.position, range), e.position)
end
-- Who counts for cutting into a job's shot: everything hostile that walks about, and that it may fire at.
local function moving(rec, from, range)
  local e, out = rec.entity, {}
  for _, u in ipairs(enemies.near(e.surface, e.force, from, range)) do
    if enemies.moves(u.type) and M.may_shoot(rec, u) then out[#out + 1] = u end
  end
  return out
end
-- Whether somebody can bite whoever stands at `at` (it, who it follows): dealt with before what is being attacked.
local function bites_now(rec, at, round)
  for _, u in ipairs(moving(rec, at, threat.bite_range())) do
    if threat.can_bite(u, at, round) then return true end
  end
  return false
end
-- `target` with the gun worth the most against it of those that reach it from here; nil when none does.
local function shot_at(rec, guns, target)
  local e = rec.entity
  local d = util.distance(e.position, target.position)
  local pick, value = nil, 0
  for _, s in ipairs(guns) do
    local v = d <= s.range - 1 and M.clear_to_fire(rec, s.ammo, target.position) and worth(e, s, target) or 0
    if v > value then pick, value = s, v end
  end
  if not pick then return nil end
  if e.selected_gun_index ~= pick.slot then F.aim(rec, {slot = pick.slot, defence = true}) end
  return {target = target, slot = pick.slot, range = pick.range, held = rec.engage}
end
-- The best gun in hand first (M.select), then what that gun fires at; no target with nothing to fire at, or with no shot it may take.
local function best(rec, row, ask)
  M.select(rec, ask and ask.without)
  local e = rec.entity
  local index = e.selected_gun_index
  local gun = index and e.get_inventory(defines.inventory.character_guns)[index]
  local ammo = index and e.get_inventory(defines.inventory.character_ammo)[index]
  if not (gun and gun.valid_for_read and ammo and ammo.valid_for_read) then return {} end
  local range = arms.range_with(gunproto.attack(gun.prototype), ammo.name)
  local target = row.order(rec, row, index, range)
  -- (Area weapons stay quiet with its own buildings in their blast.)
  -- (Refused, another loaded gun that may fire at it takes it: the one kept for something else only when no other may, and
  -- something can bite it.)
  if target and not M.clear_to_fire(rec, ammo.name, target.position) then
    local free, kept_gun = {}, {}
    for _, s in ipairs((ready(rec, index))) do
      local to = s.slot == (ask and ask.without) and kept_gun or free
      to[#to + 1] = s
    end
    local got = shot_at(rec, free, target) or kept_gun[1] and bites_now(rec, e.position, 1) and shot_at(rec, kept_gun, target)
    if got then return got end
    target = nil
  end
  -- (Rounds a siege counts on are its own: `reserved`.)
  if target and F.reserved(rec) == ammo.name then target = nil end
  return {target = target, slot = index, range = range, held = rec.engage}
end
-- The one that matters most to what is worn (threat.priority).
local function priority(rec, row, ask)
  return threat.priority(row.who(rec, ask.from, ask.range), ask.from, threat.worn(rec.entity), ask.held, ask.range)
end
-- The nearest, looked for every few ticks; and what to hold till the next look.
local function nearest(rec, row, ask)
  local e, c = rec.entity, ask.held
  if not c or game.tick - c.tick >= 5 then
    c = {tick = game.tick, unit = geometry.nearest(row.who(rec, e.position, ask.range, ask), e.position)}
  end
  return c.unit and c.unit.valid and c.unit or nil, c
end
-- From a seat the gun is the vehicle's: only the target, and the one held while it is the same.
local function seated(rec, row, ask)
  local target, held = row.order(rec, row, ask), ask.held
  if target and not (held and held.target == target) then held = {target = target, tick = game.tick} end
  return {target = target, range = ask.range, held = held}
end
M.BADLY_HURT = 0.5 -- of its health: below this a job's gun, and the rounds a siege counts on, may be used to save it
local CUT_KILL_SECONDS = 3 -- another gun that kills an enemy close by within this takes it
function M.guarded(rec, ammo, at) return F.shoot_guard ~= nil and not F.shoot_guard(rec, ammo, at) end
-- The slot of a loaded gun other than `slot` that does (no blast, nothing of ours in its way).
local function other_gun(rec, slot, foe)
  local e = rec.entity
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local resist = threat.resistances(foe.prototype)
  for i = 1, #guns do
    local a = ammo[i]
    if i ~= slot and guns[i].valid_for_read and a.valid_for_read and threat.blast(a.name) == 0 then
      local stats = threat.shot_stats(e.force, gunproto.attack(guns[i].prototype), a.name)
      if foe.health <= threat.per_shot(threat.ammo(a.name), resist, stats.mult) * stats.rate * CUT_KILL_SECONDS
          and util.distance(e.position, foe.position) >= (stats.dead or 0) and not M.guarded(rec, a.name, foe.position) then return i end
    end
  end
end
-- A job's gun is `ask.slot`: an enemy that close gets the other loaded gun when that one kills it well, or the job's own when the
-- engineer is badly hurt. No target: the job's shot stands.
local function other(rec, row, ask)
  local e = rec.entity
  local foe, held = row.order(rec, row, ask)
  if foe then
    local slot = other_gun(rec, ask.slot, foe)
    if slot then return {target = foe, slot = slot, held = held} end
    if e.health < e.max_health * M.BADLY_HURT then return {target = foe, slot = ask.slot, held = held} end
  end
  return {held = held}
end
-- Who counts in a clear: a list the asker already has.
local function group(_, _, _, ask) return ask.group end -- what is left of the siege's nest
local function about(_, _, _, ask) return ask.about end -- who is on it
-- Of the siege's group in the gun's reach: one no tree or rock is in the way of first, then a worm (they decide where the
-- position can be), else the nest feeding the waves; the nearest.
local function line_worm_nearest(rec, row, ask)
  local e, info = rec.entity, threat.ammo(ask.ammo)
  local best, bd, bk
  local list = row.who(rec, ask.from, ask.range, ask)
  for _, t in ipairs(list) do
    local d = util.distance(e.position, t.position)
    if d <= ask.range - 1 then
      local k = (arms_line.blocked(rec, t, info) and 0 or 2) + (t.type == "turret" and 1 or 0)
      if not best or k > bk or (k == bk and d < bd) then best, bd, bk = t, d, k end
    end
  end
  -- (A nest or worm standing before it takes the round: that one first.)
  return best and arms_line.first_hit(rec, best, list, info)
end
-- What walks about of `list`, characters too and whoever struck first: a clear is ordered.
local function walkers(list)
  local out = {}
  for _, u in ipairs(list) do
    if enemies.moves(u.type) then out[#out + 1] = u end
  end
  return out
end
-- The clear's own list (`ask.about()`, scanned only when a target is chosen again), and a search round the body.
local function scanned(_, _, _, ask) return walkers(ask.about()) end
local function walking(rec, from, range) return walkers(enemies.near(rec.entity.surface, rec.entity.force, from, range)) end
M.SCAN_EVERY = 4 -- ticks a clear's choice and its list stand
-- The one that matters most to what is worn, held a few ticks while it lives and is in range; else the nearest of the group.
local function priority_or_nearest(rec, row, ask)
  local from, foe = ask.from, ask.held
  local unit = foe and foe.target.valid and game.tick - foe.seen < M.SCAN_EVERY and util.distance(from, foe.target.position) <= ask.range and foe.target
  if not unit then
    local units = row.who(rec, from, ask.range, ask)
    unit = units[1] and threat.priority(units, from, threat.worn(rec.entity), foe, ask.range)
    foe = unit and {target = unit, tick = foe and foe.target == unit and foe.tick or game.tick, seen = game.tick} or nil
  end
  return unit or geometry.nearest(ask.group, from), foe
end
-- The nearest of those near at the last look (`ask.about`, only on a look; else the one held), else the nearest of the hunted.
-- (What roams near is a fact of the hunt, which keeps off the same ones: which is shot is said here.)
local function biting_or_hunted(rec, row, ask)
  local at, held = rec.entity.position, ask.held
  if ask.about then held = geometry.nearest(row.who(rec, ask.from, ask.range, ask), at) end
  return held and held.valid and held or geometry.nearest(ask.group, at), held
end
-- The first of the list, not the nearest.
local function first(rec, row, ask) return row.who(rec, ask.from, ask.range, ask)[1] end
-- The plan's gun (`ask.slot`): only what to fire at.
local function given(rec, row, ask)
  local target, held = row.order(rec, row, ask)
  return {target = target, slot = ask.slot, range = ask.range, held = held}
end
-- The plan's other gun (`ask.alt`, one that blasts nothing) while anything that walks is that close; `held`: whether it is.
local function alternate(rec, row, ask)
  local close = row.who(rec, rec.entity.position, ask.range, ask)[1] ~= nil
  return {slot = close and ask.alt or ask.slot, held = close}
end
-- The first other loaded gun than `ask.slot` that blasts nothing; nothing to fire at.
local function spare(rec, _, ask)
  local slots = rec.entity.get_inventory(defines.inventory.character_ammo)
  for i = 1, #slots do
    if i ~= ask.slot and slots[i].valid_for_read and threat.blast(slots[i].name) == 0 then return {slot = i} end
  end
  return {}
end
local DEFENCE = {who = roaming, order = engaged, gun = best} -- on foot, by itself
local FEW = 10   -- rounds left in the gun kept for them: under this they are for its own life
-- Of those who can bite whoever stands at `at` within a round, the one that matters most to what is worn, among those a gun of
-- `rec`'s reaches from here.
local function biting(rec, at, round, range)
  local e, out = rec.entity, {}
  for _, u in ipairs(moving(rec, at, threat.bite_range())) do
    if threat.can_bite(u, at, round) and util.distance(e.position, u.position) <= range - 1 then out[#out + 1] = u end
  end
  return out[1] and threat.priority(out, e.position, threat.worn(e), nil, range) or nil
end
-- Helping who it follows (`ask.group`: the nests and worms they hit; `ask.with`: where they are; `ask.hurt`: they are under
-- BADLY_HURT). The loaded gun worth the most against the worm of the group (the nest, with none) is kept for the group: what can
-- bite it is shot with another. Else, they badly hurt, what bites them; else the group's target (line, worm, nearest); either with
-- the best of the guns that reach it from here. None reaches: its own defence, without the kept one.
-- While no gun reaches the group it is coming up to it, and a gun held down slows the walk: of the units only what could bite it
-- within a second is shot, else what bites who it follows, badly hurt.
local function nearing(rec, from, range)
  local out = {}
  for _, u in ipairs(roaming(rec, from, range)) do
    if threat.can_bite(u, rec.entity.position, 1) then out[#out + 1] = u end
  end
  return out
end
local function nearest_of(rec, row, _, range) return geometry.nearest(row.who(rec, rec.entity.position, range), rec.entity.position) end
local NEARING = {who = nearing, order = nearest_of, gun = best}
local function kept(rec, row, ask)
  local e = rec.entity
  local guns, widest, round = ready(rec)
  local closest = geometry.nearest(ask.group, e.position)
  local reaches = closest and util.distance(e.position, closest.position) <= widest
  local foes = row.who(rec, ask.from, widest, ask)
  local first
  for _, t in ipairs(foes) do
    if not first or (t.type == "turret") and first.type ~= "turret"
        or (t.type == first.type and util.distance(e.position, t.position) < util.distance(e.position, first.position)) then first = t end
  end
  local own, most = nil, 0
  for _, s in ipairs(guns) do
    local v = first and worth(e, s, first) or 0
    if v > most or v == most and own and s.range > own.range then own, most = s, v end
  end
  if not reaches then
    local theirs = ask.hurt and not bites_now(rec, e.position, 1) and biting(rec, ask.with, round, widest)
    return theirs and shot_at(rec, guns, theirs) or best(rec, NEARING, own and #guns > 1 and {without = own.slot} or nil)
  end
  if not own then return best(rec, DEFENCE) end
  if own.count * (prototypes.item[own.ammo].magazine_size or 1) < FEW then
    local got = best(rec, DEFENCE)
    got.few = own.ammo -- (the asker's to tell)
    return got
  end
  local other = #guns > 1 and {without = own.slot} or nil
  if bites_now(rec, e.position, round) then return best(rec, DEFENCE, other) end
  local target = ask.hurt and biting(rec, ask.with, round, widest)
    or row.order(rec, row, {from = ask.from, range = widest, ammo = own.ammo, group = ask.group})
  return target and shot_at(rec, guns, target) or best(rec, DEFENCE, other)
end-- Getting away while who it follows is badly hurt (`ask.with`: where they are): with nothing that could bite it within a second,
-- what bites them comes first, at whatever its guns reach.
local function fleeing(rec, row, ask)
  if ask and ask.with and not bites_now(rec, rec.entity.position, 1) then
    local guns, widest, round = ready(rec)
    local theirs = biting(rec, ask.with, round, widest)
    local got = theirs and shot_at(rec, guns, theirs)
    if got then return got end
  end
  return best(rec, row, ask)
end
local ROWS = {
  defence = DEFENCE,
  helping = {who = group, order = line_worm_nearest, gun = kept}, -- beside who it follows, as they attack
  escape = {who = escaping, order = engaged, gun = fleeing}, -- the same, in an escape
  seat = {who = roaming, order = priority, gun = seated}, -- by itself, from a vehicle
  cut_in = {who = moving, order = nearest, gun = other}, -- into a job's shot
  siege = {who = group, order = line_worm_nearest, gun = given}, -- a siege's nest
  -- (Who is on it is a fact of the siege, kept by it for its steps and counts too: which of them is shot, and with what, is said here.)
  siege_off = {who = about, order = first, gun = given}, -- a siege with nothing of the nest in reach
  siege_early = {who = about, order = nearest, gun = given}, -- turrets up short of the stand, nothing of the nest in reach
  stand_by = {gun = spare}, -- the atomic rocket waiting to leave
  clear = {who = scanned, order = priority_or_nearest, gun = given}, -- a clear, on foot or from a vehicle
  too_close = {who = walking, gun = alternate}, -- a clear on foot with an area gun
  hunt = {who = about, order = biting_or_hunted, gun = given}, -- a hunt of loose units, with the gun in hand
}
-- {target, slot, range, held} for `purpose` (a row of ROWS); `target` nil: nothing to fire at. `ask`: facts and the plan's gun
-- (from, range, slot), never an order. `held`: what was chosen last; it goes in and comes back, and the asker keeps it (on foot
-- `rec.engage`, which M.engage keeps itself).
function M.choose(rec, purpose, ask)
  local row = ROWS[purpose]
  return row.gun(rec, row, ask)
end
return M
