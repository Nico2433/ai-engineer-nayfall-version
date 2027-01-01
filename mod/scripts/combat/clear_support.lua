-- A siege's support turrets: which kind, from where, how many, and what of them to fetch first. The one answer: the plan
-- (clear_estimate) asks it, and the fetch before the siege (clear_stages) reads what it said.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")
local sorted = require("scripts.core.sorted")
local arms = require("scripts.knowledge.arms")
local threat = require("scripts.knowledge.threat")
local words = require("scripts.words.init")
local calm = require("scripts.knowledge.calm")
local enemies = require("scripts.core.enemies")
local motion = require("scripts.crew.motion")
local supply = require("scripts.job.supply")
local clear_scan = require("scripts.combat.clear_scan")
local siege_spot = require("scripts.combat.clear_siege_spot")

local LEAST = 4  -- and at least: fewer and it isn't worth laying
local SPARE = 3  -- times what fells all it reaches, of rounds, when it can have them
local ASK = 60   -- rounds a turret the base is asked for (what each takes is `fires`')
local LAY = 0.25 -- seconds each one adds, taken back afterwards; the walk out to them is one for all: they go up in one tick

local M = {}

-- The turrets there are besides `front`, by the item that places each, in the items' order.
local function kinds(front)
  local out = {}
  for name, proto in pairs(prototypes.get_entity_filtered{{filter = "type", type = "ammo-turret"}}) do
    local items = name ~= front and proto.items_to_place_this
    if items and items[1] then out[items[1].name] = proto end
  end
  return out
end

-- How many of `item` the base gives by the gear's row (never made), the first place, and supply's answer.
local function base_holds(rec, item, need, by, row)
  local a = supply.where(rec, {item = item, need = need, row = row or "gear", by = by})
  local n = 0
  for _, line in ipairs(a.lines) do n = n + line.avail end
  local first, chests = a.lines[1], {}
  for _, line in ipairs(a.lines) do chests[#chests + 1] = line.entity end -- (what is taken may come out of any of them)
  return n, first and {x = first.x, y = first.y, chests = chests}, a
end

-- Seconds off a siege of `seconds` that `n` turrets take: target by target, the gun's damage a second and theirs on those they
-- reach from their ground (`targets`: {health, gun, turret}).
local function saved(targets, seconds, n)
  local without, with = 0, 0
  for _, t in ipairs(targets) do
    without, with = without + t.health / t.gun, with + t.health / (t.gun + n * t.turret)
  end
  return without > 0 and seconds * (1 - with / without) or 0
end

-- What a turret of `proto` loaded with `ammo` at `at` does to each of `group`, beside the gun; and whether it reaches any.
local function targets_of(e, group, proto, ap, ammo, at, gun)
  local range, least, out, any = arms.range_with(ap, ammo), ap.min_range or 0, {}, false
  local info, stats = threat.ammo(ammo), threat.shot_stats(e.force, ap, ammo, proto)
  for _, t in ipairs(group) do
    if t.valid then
      local secs = clear_scan.fight({{proto = t.prototype, n = 1, health = t.health}}, gun.ammo, gun.rate, gun.mult, {})
      local d, dps = siege_spot.gap(at, t.position, t), 0
      if d <= range and d >= least and siege_spot.safe_names(e, ammo, at, range, {t.name})[1] then
        local resist = threat.resistances(t.prototype)
        dps = threat.per_shot(info, resist, stats.mult) * stats.rate + threat.over_time(info, resist, stats.mult)
        any = any or dps > 0
      end
      if secs then out[#out + 1] = {health = t.health, gun = t.health / math.max(secs, 0.1), turret = dps} end
    end
  end
  return out, any, stats.rate
end

-- Nothing that would attack is about `at`: the trip for support is one nothing is urgent about (calm's "give_back").
local function quiet(e, at) return not calm.foe(e.surface, e.force, at, "give_back", enemies.ROAMING_TYPES, true) end
-- The seconds the way from where the engineer stands by `stops` to `stand` takes over going straight there, by calm's ways; nil:
-- something is about where it stands or at a stop, or a way there is sure death.
local function trip(e, stops, stand)
  local at, tiles = e.position, 0
  if not quiet(e, at) then return nil end
  for _, to in ipairs(stops) do
    local verdict, way = calm.way(e, to, {from = at, tiles = true})
    if verdict == "death" or not quiet(e, to) then return nil end
    at, tiles = to, tiles + way.tiles
  end
  local _, last = calm.way(e, stand, {from = at, tiles = true})
  local _, straight = calm.way(e, stand, {tiles = true})
  return motion.walk_seconds(e, math.max(tiles + last.tiles - straight.tiles, 0))
end

-- One kind's answer with `stock` more turrets (`more` rounds) than the pack's `held` (`spare` rounds); nil: none is laid.
local function count(e, held, stock, spare, more, targets, seconds, walk, comes_in)
  local most = math.min(clear_scan.SUPPORT_MOST, held + stock, math.floor((spare + more) / LEAST))
  -- (The first of the pack's is laid as it is; every other, and every one fetched, only for more than it costs to lay.)
  local free = comes_in and 0 or math.min(held, most, 1)
  local n = free
  while n < most and saved(targets, seconds, n + 1) - saved(targets, seconds, n) > LAY do n = n + 1 end
  -- (What is laid past that one has to pay for the walk, between them.)
  if n > free and saved(targets, seconds, n) - saved(targets, seconds, free) <= walk + (n - free) * LAY then n = free end
  return n > 0 and n or nil
end

-- A second stand's worth of front turrets and their rounds (`ask.front`: the siege's plan) for a siege by leaps: the trips for
-- what the pack lacks of them and the base gives ({item, count, x, y, chests}), or nil: nothing lacks, is had, or can be gone for.
function M.second(rec, ask)
  local e, front, want = rec.entity, ask.front, {}
  local function add(item, short)
    if short <= 0 then return end
    local n, place = base_holds(rec, item, short, ask.by)
    if n > 0 then want[#want + 1] = {item = item, count = math.min(n, short), x = place.x, y = place.y, chests = place.chests} end
  end
  add(front.turret, 2 * front.n - e.get_item_count(front.turret))
  if want[1] then add(front.tammo, 2 * front.n * front.each - util.turret_spare(e, front.tammo)) end
  return want[1] and trip(e, want, ask.spot.stand) and want or nil
end

-- What there is of each turret besides the front one's (`ask.front`), held or in what it may take from (`ask.fetch`, for
-- `ask.by`), with the rounds it would load: facts, no spot asked. Returns them ({item, proto (name), ap, ammo, range, held,
-- stock, place, rounds, spent (the base's answer)}), whether the base isn't all read yet, and a held one whose rounds aren't.
function M.kinds(rec, ask)
  local e, may_go, out = rec.entity, ask.fetch, {}
  local turrets = kinds(ask.front)
  local unread, dry = false, nil -- (the base not read yet: nothing is said to be missing)
  for _, item in ipairs(sorted.keys(turrets)) do
    local proto = turrets[item]
    local ap = gunproto.attack(proto)
    local held = e.get_item_count(item)
    local stock, place, answer = 0, nil, nil
    if may_go then
      stock, place, answer = base_holds(rec, item, math.max(clear_scan.SUPPORT_MOST - held, 1), ask.by, "support")
      unread = unread or answer.state == "wait"
    end
    local rounds, unseen = {}, false  -- (by ammo: {stock, place}; whether any of them isn't read yet)
    local ammo = ap and arms.pick{holder = {get_item_count = function(name)
      local spare = util.turret_spare(e, name)
      if may_go and not rounds[name] then
        local n, at, a = base_holds(rec, name, clear_scan.SUPPORT_MOST * ASK, ask.by, "support")
        unseen = unseen or a.state == "wait"
        unread = unread or unseen
        rounds[name] = {n = n, place = at}
      end
      return spare + (rounds[name] and rounds[name].n or 0)
    end}, cats = arms.categories(ap), least = LEAST}
    if held > 0 and not ammo and unseen then dry = dry or item end
    out[#out + 1] = {item = item, proto = proto.name, ap = ap, ammo = ammo, range = ammo and arms.range_with(ap, ammo), held = held, stock = stock,
      place = place, rounds = rounds, answer = answer}
  end
  return out, unread, dry
end

-- The rounds each of `n` turrets fires: what fells all they reach by themselves, `times` over (shells on their way to one that
-- falls are lost: 1.1 to 2.3 times it was used, measured), and no more than it can fire in `seconds`. What a turret doesn't hold is
-- fed it from the pack (clear_siege_leap.feed).
local function fires(targets, n, rate, seconds, times)
  local all = 0
  for _, t in ipairs(targets) do if t.turret > 0 then all = all + t.health / (n * t.turret) end end
  return math.max(math.ceil(math.min(all * times, seconds) * rate), LEAST)
end

-- `ask`: group, kinds (M.kinds': which of them it may lay, and `unread`, `dry` as it said), comes_in (the stand comes in for
-- one: then the first too has to be worth it), spot (the siege's: stand, first), gun {ammo, rate, mult}, seconds (without
-- support), short (the gun's rounds may end short), fetch (it may go for them), by (whose order). Returns the support to lay ({item, proto, ammo, range,
-- n, each, saves, fetch = {{item, count, place}...} or nil}) or nil; what is to be said once about one that stays away;
-- when none is laid, why one that is had stays behind (for the clear's estimate: nothing its owner has to act on); and
-- true when the base isn't read yet and the siege can wait for it (`ask.waits`): not "none" yet, and nothing is looked up
-- (clear_stages.pick waits, by supply's one clock); or the turret it holds and goes without, its rounds not read in that time.
function M.support(rec, ask)
  if ask.waits and not supply.look_over(rec) then return nil, nil, nil, true end
  local e, group, spot = rec.entity, ask.group, ask.spot
  local may_go = ask.fetch
  local best, note, stays
  for _, kind in ipairs(ask.kinds) do
    local item, proto, ap, ammo, held, stock, place, rounds, answer = kind.item, prototypes.entity[kind.proto], kind.ap, kind.ammo, kind.held,
      kind.stock, kind.place, kind.rounds, kind.answer
    -- (Over every stand the siege will have (`ask.stands`, of one by leaps): laid where it first reaches from behind the
    -- front, carried until then, and counted on for the best it does from any of them.)
    local at, from, targets, any, rate
    if ammo and held + stock > 0 then
      for _, stand in ipairs(ask.stands or {{at = spot.stand, first = spot.first.position}}) do
        local here = siege_spot.support_spot(e, {proto = proto.name, ammo = ammo}, group, stand.first, stand.at, 1, ask.stands ~= nil)
        if here then
          local found, reaches, each_second = targets_of(e, group, proto.name, ap, ammo, here, ask.gun)
          rate = each_second
          if not at then at, from, targets, any = here, stand.at, found, reaches
          else
            for k, t in ipairs(found) do targets[k].turret = math.max(targets[k].turret, t.turret) end
            any = any or reaches
          end
        end
      end
    end
    if at then
      local walk = motion.walk_seconds(e, 2 * geometry.distance(from, at))
      local spare, got = util.turret_spare(e, ammo), rounds[ammo] or {n = 0}
      local own = any and count(e, held, 0, spare, 0, targets, ask.seconds, walk, ask.comes_in)
      local n = own
      local fetch
      local with = any and stock + got.n > 0 and count(e, held, stock, spare, got.n, targets, ask.seconds, walk, ask.comes_in)
      if with then
        local each = math.max(math.min(math.floor((spare + got.n) / with), fires(targets, with, rate, ask.seconds, SPARE)), 1)
        local want = {}
        if with > held then want[#want + 1] = {item = item, count = with - held, x = place.x, y = place.y, chests = place.chests, row = "support"} end
        -- (No trip for rounds alone with enough in the pack to fell them all.)
        if with * each > spare and got.n > 0 and (want[1] or spare < with * fires(targets, with, rate, ask.seconds, 1)) then want[#want + 1] = {item = ammo, count = math.min(with * each - spare, got.n), x = got.place.x, y = got.place.y, chests = got.place.chests, row = "support"} end
        if want[1] then
          local way = trip(e, want, spot.stand)
          -- (The kind chosen is used: gone for when the trip is shorter than the siege itself.)
          if way and (way < ask.seconds or ask.short) then n, fetch = with, want
          else
            stays = stays or way and {code = "support_trip_long", item = item} or {code = "support_trip_unquiet", item = item}
          end
        end
      end
      if n then
        local need = fires(targets, n, rate, ask.seconds, 1)
        local each = math.max(math.min(math.floor((spare + (fetch and got.n or 0)) / n), fires(targets, n, rate, ask.seconds, SPARE)), 1)
        local c = {item = item, proto = proto.name, ammo = ammo, range = arms.range_with(ap, ammo), n = n, each = each,
          saves = saved(targets, ask.seconds, n), fetch = fetch, need = need}
        if not best or c.saves > best.saves or c.saves == best.saves and c.range > best.range then best = c end
      elseif held + stock > 0 then
        stays = stays or {code = "support_not_worth", item = item}
      end
    elseif ammo and held + stock > 0 then
      -- (By leaps every stand is near the gun's full reach from what is left: a turret that reaches less than all of them
      -- stands behind to no purpose. Had and left out for that, it is said: which gun, and both reaches.)
      local range = arms.range_with(ap, ammo)
      if ask.stands and range < ask.gun.range then
        local why = {code = "support_short", item = item, range = math.floor(range), gun = ask.gun.name, reach = math.floor(ask.gun.range)}
        stays, note = stays or why, note or words.say(why)
      else
        stays = stays or {code = "support_no_ground", item = item}
      end
    elseif may_go and not note then
      -- (Both or neither: what of the two is there and what isn't, and one the base holds that it may not take.)
      if held + stock > 0 and not ammo then
        note = "I leave the " .. item .. " out: there are no rounds for it in my pack or that I may take"
      elseif answer and held + stock == 0 and answer.no and answer.no.have and answer.no.at
          and (answer.no.setting or answer.no.code == "kept" or answer.no.code == "put_away") then
        note = "I leave out " .. answer.no.have .. " " .. item .. " at " .. geometry.short_text(answer.no.at) .. " that I may not take (" .. answer.no.code .. ")"
      end
    end
  end
  if best and best.each < best.need and not note then note = words.say({code = "support_rounds_short", item = best.item, ammo = best.ammo, each = best.each, need = best.need}) end
  return best, not ask.unread and note or nil, not best and stays or nil, not best and ask.unread and ask.dry or nil
end

return M
