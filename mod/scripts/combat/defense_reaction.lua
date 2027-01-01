-- Defense reactions of the engineer under attack: hostile_near, stance, kiting, dropping turrets, the evade job.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local barred = require("scripts.core.barred")
local util = require("scripts.core.util")
local chain = require("scripts.core.job_chain")
local claims = require("scripts.production.claims")
local fight_turret = require("scripts.combat.fight_turret")
local enemies = require("scripts.core.enemies")
local jobs = require("scripts.job.jobs")
local engineer = require("scripts.crew.engineer")
local motion = require("scripts.crew.motion")
local M = require("scripts.combat.defense_shared")
local threat = require("scripts.knowledge.threat")
local struck = require("scripts.knowledge.struck")
local locate = require("scripts.core.where")
local ship = require("scripts.crew.ship")
local step_pick = require("scripts.combat.step_pick")
local wrap, choose, by_worms = step_pick.wrap, step_pick.choose, step_pick.by_worms
local reload_safety = require("scripts.combat.reload_safety")
local arms = require("scripts.knowledge.arms")
local flight = require("scripts.knowledge.refuge")
local geometry = require("scripts.core.geometry")
local containers = require("scripts.core.containers")
local deaths = require("scripts.crew.deaths")
local stopped = require("scripts.crew.stopped")
local route = require("scripts.crew.vehicle_route")
local defense_ammo = require("scripts.combat.defense_ammo")
local gunproto = require("scripts.core.gun_proto")
local how_near = require("scripts.knowledge.calm")
local match = require("scripts.combat.match")
local ammo_for = defense_ammo.ammo_for
local ammo_count = defense_ammo.ammo_count
local AMMO_LOW = defense_ammo.AMMO_LOW
local TURRET_TYPES = defense_ammo.TURRET_TYPES
local owned = defense_ammo.owned

local HIT_TOLD = 600       -- ticks between engineer_attacked events
local REACT_QUIET = 180    -- no hostile within range this long: it is over
local REACT_LIMIT = 3600   -- and never longer than a minute
local CALM = 600           -- after a reaction that began before any hit, this long before the next one may
local MAX_TURN = math.rad(50) -- the most its heading turns in one decision (5 ticks)
-- Whether a flight is over: nobody that would attack has been near it for REACT_QUIET, or it has run REACT_LIMIT. `run`: {started,
-- last_seen}; `list`: who is near and would, now. The one rule: the evade job's and a clear's flight ask it.
function M.flight_over(run, list, now)
  if #list > 0 then run.last_seen = now end
  return now - (run.last_seen or run.started) > REACT_QUIET or now - run.started > REACT_LIMIT
end

-- Hostile things within `radius` of the engineer: any force that is an enemy of its own (the `enemy` force, a mod's natives, a
-- player's), by type, never by name.
local function hostile_near(e, radius) return enemies.near(e.surface, e.force, e.position, radius) end
M.hostile_near = hostile_near
local function any_hostile(e, radius) return enemies.any_near(e.surface, e.force, e.position, radius) end
M.any_hostile = any_hostile
local function armed(e)
  local i = e.selected_gun_index or 1
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  return guns[i] and guns[i].valid_for_read and ammo[i] and ammo[i].valid_for_read or false
end
-- The nearest turret of ours that can fire (whoever built it) within `within` of the engineer: it and how far.
local function loaded_turret(rec, within)
  local e = rec.entity
  local best, d = geometry.nearest(arms.defenders(e.surface, e.force, e.position, within), e.position)
  if best and d < within then return best, d end
end
-- Where a flight from `list` would go from here (knowledge/refuge), kept WOULD ticks in `rec.defense` for the fight's askers:
-- {tick, turret (when it would be turrets), at (the point it would make for first)}.
local WOULD = 30
local function would_flee(rec, list)
  rec.defense = rec.defense or {}
  local kept = rec.defense.refuge
  if not (kept and game.tick - kept.tick < WOULD) then
    local e = rec.entity
    local to = flight.of(e, list, {home = locate.home_or_spawn(rec), look = true})
    kept = {tick = game.tick, turret = to.turret, at = to.turret and flight.by(e, to.turret.position, to.seen) or to.at}
    rec.defense.refuge = kept
  end
  return kept
end
local RANGED, range_of, ranged, outruns, standable = flight.RANGED, flight.range_of, flight.ranged, flight.outruns, flight.standable
-- Where a flight goes is knowledge/refuge's to say: here it is kept while it is good. A place is given up for a reason - they
-- are between it and the body, or it got home and they are on it still, or the turrets fell - and isn't taken again this
-- flight: going back and forth goes nowhere and is bitten all the while. A turret right beside is taken whatever was given up,
-- unless the flight is from turrets that couldn't hold (`job.keep`: a fall back, a withdrawal): there, turrets they are on are
-- given up too. Biters that catch it bar no turrets by being on the way to them: they bite wherever it runs, and only turrets
-- end that chase.
-- Where to stand by `turret`, behind it (refuge.behind): chosen once and kept, until their side turns by more than a right
-- angle (or it would dance round them). Nil: the turret's own place, with no ground out there, or when it made no way for half
-- a second.
local function behind(e, job, turret, list, now)
  local b = job.behind
  local x, y = 0, 0
  for _, en in ipairs(list) do x, y = x + en.position.x, y + en.position.y end
  if #list > 0 then x, y = x / #list, y / #list end
  if not b or b.turret ~= turret.unit_number or #list > 0 and (b.x - x) * b.dx + (b.y - y) * b.dy < 0 then
    if #list == 0 then return nil end
    b = flight.behind(e, turret, x, y)
    if not b then return nil end
    b.turret = turret.unit_number
    job.behind = b
  end
  if b.at and util.distance(e.position, b.at) > 1 then
    if not b.seen then
      b.seen = {x = e.position.x, y = e.position.y, tick = now}
    elseif now - b.seen.tick >= 30 then
      if util.distance(e.position, b.seen) < 1 then b.at = nil end
      b.seen = {x = e.position.x, y = e.position.y, tick = now}
    end
  end
  return b.at
end
local LOOK_AGAIN = 24 -- tiles run before the way round is looked at again
-- The point to go by on the way to `at` (`place`: the turret's number, or "home"), round the worms and guns there, or nil: looked at
-- when the place is chosen, at the point gone by and every LOOK_AGAIN tiles. A point it makes no headway to for half a second, with
-- water or a cliff before it, is given up: straight there. `seen`: the decision's (flight.of), if it has one.
local function via(e, job, place, at, now, seen)
  local r, p = job.round, e.position
  if not r or r.turret ~= place or r.by and util.distance(p, r.by) <= 4 or util.distance(p, r.from) > LOOK_AGAIN then
    r = {turret = place, from = {x = p.x, y = p.y}, by = flight.by(e, at, seen)}
    job.round = r
  end
  if r.by and (not r.seen or now - r.seen.tick >= 30) then
    if r.seen and util.distance(p, r.seen) < 1 then r.by = nil end
    r.seen = {x = p.x, y = p.y, tick = now}
  end
  return r.by
end
-- The point to flee to and what it is, `list` the attackers about; `job` keeps what was chosen (`refuge`) and given up (`spent`).
local function flee_to(rec, job, list, now)
  local e = rec.entity
  job.spent = job.spent or {}
  local kept = job.refuge
  local fell = kept and kept.turret and not (kept.turret.valid and arms.can_fire(kept.turret))
  -- (Looked for once a second: the farther search is wide.)
  local look = not kept or fell or now - kept.tick >= 60
  if look then
    kept = {tick = now}
    job.refuge = kept
  end
  local to = flight.of(e, list, {home = locate.home_or_spawn(rec), left = job.keep, gone = job.spent, turret = kept.turret,
    look = look, heading = job.away})
  kept.turret = to.turret
  if to.no.refused then job.spent[to.no.refused.unit_number] = true end
  if to.no.home then job.spent.home = true end
  -- (`near`: this close, it has arrived.)
  local function toward(at, where, near)
    kept.at = at -- (where it is making for, read beside the job)
    return at, where, near or 6
  end
  if to.kind == "turrets" then
    local by = via(e, job, to.turret.unit_number, to.turret.position, now, to.seen)
    if by then return toward(by, "its loaded turrets", 3.5) end
    local spot = behind(e, job, to.turret, list, now)
    return toward(spot or to.at, "its loaded turrets", spot and 1 or 3.5)
  end
  if to.kind == "home" then
    local by = via(e, job, "home", to.at, now)
    if by then return toward(by, "home", 3.5) end
    return toward(to.at, "home")
  end
  job.away = to.heading
  return toward(to.at, "away from them")
end
M.flee_to = flee_to
-- Of `hostile`, who would attack the body `e` where it stands: no nest, and no worm that doesn't reach it (calm.reach).
local function attackers(e, hostile)
  local out = {}
  for _, en in ipairs(hostile) do
    if en.type ~= "unit-spawner" and enemies.can_fire(en) and (en.type ~= "turret" or util.distance(en.position, e.position) <= how_near.reach(en)) then
      out[#out + 1] = en
    end
  end
  return out
end
-- A carried turret that can be put down in a fight and has ammo held. None with a minimum range: what is on the engineer is inside it.
local function carried_turret(e)
  for _, stack in ipairs(e.get_main_inventory().get_contents()) do
    local placed = prototypes.item[stack.name].place_result
    if placed and not barred.has(stack.name) and placed.type == "ammo-turret" and gunproto.holds_front(placed) and arms.pick{holder = util.for_turrets(e), cats = arms.proto_categories(placed)} then return stack.name, placed end
  end
end
-- What to do about these attackers: "retreating" (unarmed, badly hurt, swamped, or under another force's guns), "to turrets" (melee enemies faster than it,
-- and turrets to fight by: standing loaded ones, or ones it carries), "standing" (the same with no turret to be had), else
-- "fighting" on the move.
-- Whether `en` can hit the engineer where it stands (its own reach plus a little).
local function reaches_me(e, en)
  return util.distance(e.position, en.position) <= (range_of(en) or 0) + 2
end
-- Another force's fixed gun that has it in reach (core/enemies.covers).
local function under_guns(e, list)
  for _, en in ipairs(list) do
    if enemies.covers(en, e.position) then return en end
  end
end

-- Who near the body would attack it: what a flight runs from.
function M.after_it(e) return attackers(e, hostile_near(e, 40)) end

-- What the selected gun reaches.
local function gun_reach(e)
  local i = e.selected_gun_index or 1
  local gun, slot = e.get_inventory(defines.inventory.character_guns)[i], e.get_inventory(defines.inventory.character_ammo)[i]
  return gun and gun.valid_for_read and arms.range_with(gunproto.attack(gun.prototype), slot.valid_for_read and slot.name or nil) or 15
end
local function stance(rec, hostile)
  local e = rec.entity
  local list = attackers(e, hostile)
  -- Out-ranged by a worm (it reaches farther than the gun), the engineer has to stand in its spit to fight: it gives up sooner.
  local hurt_at = 0.35
  for _, en in ipairs(list) do
    if enemies.is_gun(en.type) then
      if (range_of(en) or 0) > gun_reach(e) then hurt_at = 0.6 end
    end
  end
  -- (More than eight at once is a crowd to run from, unless the on-foot estimate says it comes through them.)
  local crowd = #list > 8 and not (not e.vehicle and match.meets(rec, list, "together"))
  -- (Circling a gun that reaches as far as its own only loses health, and `clear` never takes those: out of their range, the
  -- second value that gun.)
  local gun = under_guns(e, list)
  if gun then return "retreating", gun end
  if not armed(e) or e.health < e.max_health * hurt_at or crowd then return "retreating" end
  for _, en in ipairs(list) do
    if outruns(e, en) then
      local _, proto = carried_turret(e)
      -- (A turret a mod would take away where it stands is none.)
      local turret = would_flee(rec, list).turret
      if turret and turret.valid and util.distance(e.position, turret.position) <= 60 or (proto and not util.kept_out(e.surface, e.force, proto.name, e.position)) then return "to turrets" end
      -- (One that leaves a cloud where it dies isn't met standing: it would die on the engineer, and the cloud open on it.)
      if not threat.death(en.prototype).cloud then return "standing" end
    end
  end
  return "fighting"
end
local STEP_DIRS = {}
for i, name in ipairs(geometry.DIRECTIONS) do STEP_DIRS[i] = {(i - 1) * 45, name} end
-- Burning ground near the engineer (acid splashes, flames: the `fire` entities, any mod's): where not to walk.
-- And the clouds that hurt (a dying toxic biter leaves one, a poison capsule makes one): each as {position, radius}, read from the
-- cloud's own damaging action (data-final-fixes.lua).
local function hazards_at(surface, position, radius)
  local list = surface.find_entities_filtered{type = "fire", position = position, radius = radius}
  if prototypes.mod_data["ai-engineer-clouds"] then
    for _, c in ipairs(surface.find_entities_filtered{type = "smoke-with-trigger", position = position, radius = radius + 6}) do
      local info = threat.cloud(c.name)
      if info and info.harm then list[#list + 1] = {position = c.position, radius = (info.radius or 3) + 1} end
    end
  end
  return list
end
local function hazards(e)
  return hazards_at(e.surface, e.position, 8)
end
-- How much of `list` is within `within` of `position`: a fire counts one; a cloud one to three, the deeper in, the more.
local function burning(list, position, within)
  local n = 0
  for _, f in ipairs(list) do
    local d = util.distance(f.position, position)
    -- (A cloud is a plain table with a radius; a fire is an entity, which has no such field to ask for.)
    if type(f) == "table" then
      if d <= math.max(within, f.radius) then n = n + 1 + 2 * math.max(0, 1 - d / f.radius) end
    elseif d <= within then
      n = n + 1
    end
  end
  return n
end
-- The eight directions as the walk can take them: whether the step ahead is ground to stand on, and what burning ground costs on
-- it (the step ahead and the one after); standing in it already, the way out matters more than the way wanted. One probe is eight
-- searches of the ground, so a fight takes one every 10 ticks and chooses from it every 5 (`choose`).
local function probe(e, fires)
  fires = fires or hazards(e)
  local inside = burning(fires, e.position, 1.6) > 0
  local worms = how_near.worms_by(e)
  local out = {}
  for i, d in ipairs(STEP_DIRS) do
    local a = math.rad(d[1])
    local target = {x = e.position.x + math.cos(a) * 1.6, y = e.position.y + math.sin(a) * 1.6}
    local entry = {a = a, dir = defines.direction[d[2]], free = false, cost = 0}
    if standable(e, target) then
      local on = burning(fires, target, 1.6)
      local further = {x = e.position.x + math.cos(a) * 3.6, y = e.position.y + math.sin(a) * 3.6}
      local beyond = burning(fires, further, 1.6)
      entry.enters, entry.leaves = by_worms(worms, e.position, target, further)
      entry.free, entry.cost = true, (inside and 2 or 1.5) * math.min(on, 3) + (inside and 1 or 0.5) * math.min(beyond, 3)
    end
    out[i] = entry
  end
  return out
end
-- The best of the eight directions toward (dx, dy) whose next step is ground to stand on, keeping off burning ground.
local function step_toward(e, dx, dy, fires)
  return (choose(probe(e, fires), math.atan2(dy, dx)))
end
local function nearest_of(e, list) return geometry.nearest(list, e.position) end
-- Where to walk while fighting on the move, as a direction: never standing still while something can shoot it. Spit and worm
-- acid is slow and aimed where one stands, so it goes across the line of fire, changing side now and then; it leans away when they
-- close in and toward them when they are out of the gun's reach, so it holds about 85% of that reach, and never walks into the
-- puddles the acid leaves.
-- (As a vector, for the evade job's smooth heading; `M.kite` below snaps it to a direction for the callers that walk in eight.)
local function kite_vector(rec, hostile, fires)
  local e = rec.entity
  rec.defense = rec.defense or {}
  local list = attackers(e, hostile)
  local nearest, nd = nearest_of(e, list)
  if not nearest then return nil end
  local i = e.selected_gun_index or 1
  local gun = e.get_inventory(defines.inventory.character_guns)[i]
  local reach = gun and gun.valid_for_read and gun_reach(e) or 14
  local want = math.max(math.min(reach * 0.85, 24), 6)
  -- A gun that reaches farther than what they spit: stay just past their reach, where nothing lands.
  local theirs = 0
  for _, en in ipairs(list) do
    if en.type ~= "turret" then
      local r = range_of(en)
      if r and r >= RANGED then theirs = math.max(theirs, r) end
    end
  end
  local outrange = theirs > 0 and theirs + 1.5 <= reach - 0.3
  if outrange then want = theirs + 1.5 end
  local ax, ay = e.position.x - nearest.position.x, e.position.y - nearest.position.y -- away from them
  local len = math.sqrt(ax * ax + ay * ay)
  if len < 0.01 then ax, ay, len = 1, 0, 1 end
  ax, ay = ax / len, ay / len
  fires = fires or hazards(e)
  local side = (math.floor(game.tick / 100) % 2 == 0) and 1 or -1
  local radial = 0
  if nd < want - (outrange and 0.5 or 2) then radial = 1 elseif nd > reach - 0.5 then radial = -1 end
  local out = (outrange and radial > 0) and 1.6 or 0.9
  local dx, dy = -ay * side + ax * radial * out, ax * side + ay * radial * out
  if radial > 0 then
    -- (Backing off leans toward its loaded turrets or home.)
    local to = would_flee(rec, list).at
    local rx, ry = to.x - e.position.x, to.y - e.position.y
    local rl = math.sqrt(rx * rx + ry * ry)
    if rl > 8 then dx, dy = dx + 0.4 * rx / rl, dy + 0.4 * ry / rl end
  end
  rec.defense.kite = burning(fires, e.position, 1.6) > 0 and "leaving the puddle" or radial > 0 and "backing away" or
    radial < 0 and "closing to range" or "strafing"
  return dx, dy
end
function M.kite(rec, hostile)
  local dx, dy = kite_vector(rec, hostile)
  if not dx then return nil end
  return step_toward(rec.entity, dx, dy)
end
-- Places up to two of the turrets it carries beside itself, on the enemy's side, each loaded: what a player does from the cursor
-- (the item is used up, the spot is checked like any placement).
-- `taken_back`: whoever drops them picks them up again when the fight is over.
local function drop_turrets(rec, toward, taken_back)
  local e = rec.entity
  local put = {}
  -- (Whose ground: one that stays keeps off claimed ground while there is room elsewhere. One taken back may stand on it: seconds matter.)
  local claimed = not taken_back and claims.claimed_in(rec, geometry.box_around(e.position, 8))
  local placed = 0
  while placed < 2 do
    local item, proto = carried_turret(e)
    if not item then break end
    local base = toward and math.atan2(toward.y - e.position.y, toward.x - e.position.x) or 0
    local function facing(p) return toward and util.facing(proto, toward.x - p.x, toward.y - p.y) or nil end
    local function search(avoid)
      local free = avoid and function(p) return not avoid(proto, p) end or nil
      for _, r in ipairs({2.5, 3.5, 4.5}) do
        for k = 0, 7 do
          local a = base + (k % 2 == 0 and 1 or -1) * math.ceil(k / 2) * math.pi / 4
          local p = {x = math.floor(e.position.x + r * math.cos(a) + 0.5), y = math.floor(e.position.y + r * math.sin(a) + 0.5)}
          local at = fight_turret.fits(e, proto.name, p, facing, free)
          if at then return at end
        end
      end
    end
    local spot = search(claimed)
    local on_claims = false
    if not spot and claimed then spot = search(); on_claims = spot ~= nil end
    if not spot then break end
    local ctx = arms.turret_ctx(e.force, proto, {surface = e.surface, at = spot})
    local ammo
    if ctx then ctx.holder = util.for_turrets(e); ammo = arms.pick(ctx) end
    -- (From the pack first, else out of its own gun's slot, where a character keeps inserted magazines: less the gun's part.)
    local turret = fight_turret.put(rec, {item = item, name = proto.name, at = spot, direction = facing(spot), ammo = ammo,
      each = function(t) return (ammo_for(e, ammo, t.name, e.position, 2)) end})
    if not turret then break end
    if on_claims then claims.say_taken(rec, proto.name, spot) end
    placed = placed + 1
    put[#put + 1] = turret
  end
  return placed, put
end
-- A reaction of a clear's fight - one that broke into it, or began within CLEARS of its end - picks its turrets up again as it ends:
-- the clear counted on them. One it can't pick up goes to the job waiting under it (its end picks it up), else it is returned.
local CLEARS = 60 * 60
local function take_back(rec, job)
  local under = chain.under(job, "clear") -- (also one still waiting for what it makes)
  if not (under or game.tick - (rec.clear_ended or -CLEARS) < CLEARS) then return nil end
  local left
  local _, kept = fight_turret.take_up(rec, job.put or {})
  for _, t in ipairs(kept) do
    if t.valid then
      if under then
        under.turrets = under.turrets or {}
        under.turrets[#under.turrets + 1] = t
        under.placed = under.placed + 1
      else
        left = left or {}
        left[#left + 1] = util.pos(t.position)
      end
    end
  end
  job.put = nil
  return left
end
-- It breaks off for danger, over whatever it is at, which goes on after: `job`, how this one goes; `tag`: the log's word for it.
local function evade(rec, job, tag)
  job.kind = "evade"
  job.defense = "evade"
  job.started, job.last_seen = game.tick, game.tick
  -- (Begun while it helps, it keeps helping's count when they stop hitting: those about are no more after it than before.)
  job.helped = struck.helping(rec) and true or nil
  jobs.over(rec, tag or "evade", job)
end
-- Whether `en` is after `e` or what it sits in: what distracts it says before what it was told.
local function after(en, e)
  local c = en.commandable
  local order = c and (c.distraction_command or c.command)
  local at = order and order.target
  return at ~= nil and (at == e or at == e.vehicle)
end
-- Which of `list` send it off before a hit, or hold its escape. While it helps who it follows (struck.helping) only what can bite
-- IT: within a second anything, in the second after only what is after it, and the worms and guns that have it in reach. Biters on
-- them are no attack on it (one that turns round counts from a second off). How it flees counts all.
local function counted(rec, list)
  if not (struck.helping(rec) or rec.job and rec.job.helped) then return list end
  local e, out = rec.entity, {}
  for _, en in ipairs(list) do
    local at = e.position
    if enemies.is_gun(en.type) or threat.can_bite(en, at, 1) or (threat.can_bite(en, at, 2) and after(en, e)) then out[#out + 1] = en end
  end
  return out
end
-- Before the first hit: its gun has `target` in reach (`look`, every 15 ticks). What a
-- player does is not stand and trade shots but keep the distance while shooting, so the same reaction as under a hit begins now
-- (the running job set aside and resumed after), unless nothing can be gained by moving: enemies that outrun it with no turret to
-- fall back to ("standing"), a clear job (it has its own movement), a vehicle (it drives), a reaction just ended.
function M.engaged(rec, target)
  local e = rec.entity
  if not jobs.may_break(rec, "near") then return end
  local d = rec.defense or {}
  if game.tick < (d.calm_until or 0) then return end
  if not enemies.moves(target.type) then return end
  local hostile = hostile_near(e, 32)
  -- (Its gun may reach farther than it looks round: nothing near that would attack it, nothing to leave for.)
  if #counted(rec, attackers(e, hostile)) == 0 then return end
  local now = stance(rec, hostile)
  if now == "standing" then return end
  rec.defense = d
  M.kit_comes_on(d)
  -- (Begun early while it helps it puts no turrets down, `dropped` saying that is done with, until something bites it.)
  local spared = struck.helping(rec) and true or nil
  evade(rec, {stance = now, early = true, spared = spared, dropped = spared and 0,
    describe = target.name .. " in reach: keeping the distance (" .. now .. ")"})
end
-- The look before the trigger, on the tick the engineer's own defence has (job/jobs.lua): `target` is what that is about to fire at.
jobs.look = function(rec, target)
  if target then M.engaged(rec, target) end
end
-- A clear that can't meet what comes: away, over whatever it is at, which goes on after. Whether it went.
function M.fall_back(rec, why)
  if not jobs.may_break(rec, "fall_back") then return false end
  rec.defense = rec.defense or {}
  evade(rec, {stance = "retreating", keep = "retreating", describe = "falling back: " .. tostring(why)}, "fall-back")
  return true
end
-- A hostile hit the vehicle it sits in: unless it is already driving or fighting from it, it drives off.
function M.ride_hit(vehicle, event)
  local driver = vehicle.get_driver()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e.vehicle == vehicle then engineer.struck(rec, event.cause) end
    if e and e.valid and driver == e and jobs.may_break(rec, "vehicle_hit") then
      evade(rec, {describe = "the " .. route.name(vehicle) .. " is under attack: driving off"}, "evade-vehicle")
      local guns = containers.ammo_of(vehicle)
      if deaths.says(rec, "body") then
        util.emit(rec.id, "engineer_attacked", {attacker = event.cause and event.cause.valid and event.cause.name or "something",
          position = util.pos(vehicle.position), attackers = #hostile_near(e, 32), armed = guns ~= nil and not guns.is_empty(),
          health = math.floor(e.health), max_health = math.floor(e.max_health), reaction = "driving away",
          note = "The " .. route.name(vehicle) .. " I sit in was hit: driving off. The current job waits and goes on afterwards."})
      end
    end
  end
end
M.ride_hit = barred.on_body(M.ride_hit)
local GUNS_PLACE = 30 -- tiles within which another gun is the same place, told of already
-- Whether it has no rounds at all, with the kit on.
function M.bare(rec)
  local e = rec.entity
  if armed(e) or (rec.defense or {}).kit_on == false then return false end
  for _, s in ipairs(e.get_main_inventory().get_contents()) do
    if prototypes.item[s.name].type == "ammo" then return false end
  end
  return true
end
-- Whether its owner is to be told: bitten with no rounds, and a Stop keeps it from its chests for more (once a Stop).
function M.stays_bare(rec) return M.bare(rec) and stopped.first_time(rec, "kit") end
-- In a fight of its own (a clear) the ground burning under it is only noted: the clear sees to it (`step_off`, siege_fire).
local function note_fire(rec)
  local e = rec.entity
  if not rec.job.burnt and burning(hazards(e), e.position, 1.6) > 0 then rec.job.burnt = {} end
end
-- A hostile hit the engineer's character (control.lua's damage handler, filtered to ours by the hostility rule, core/enemies).
function M.engineer_hit(character, event)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e == character then
      engineer.struck(rec, event.cause)
      -- (Only on its way out of burning ground, below: a hit is a fight of its own.)
      if rec.job and rec.job.out then jobs.abandon(rec) end
      if rec.job and rec.job.spared then rec.job.spared, rec.job.dropped = nil, nil end
      local d = rec.defense or {}
      rec.defense = d
      M.kit_comes_on(d)
      local source = (event.cause and event.cause.valid and event.cause) or (event.source and event.source.valid and event.source) or nil
      d.hit = {tick = game.tick, attacker = source and source.name or (event.force and event.force.name) or "something",
        position = source and util.pos(source.position) or nil}
      -- (Driving, it keeps driving: the vehicle is its way out.)
      local breaks_off, why_not_off = jobs.may_break(rec, "hit")
      if why_not_off == "fighting" then note_fire(rec) return end
      -- (Several bites a tick in a swarm: it looks round only when a hit changes something - breaking off, or telling.)
      if not breaks_off and game.tick - (d.hit_told or -HIT_TOLD) < HIT_TOLD then return end
      local hostile = hostile_near(e, 32)
      local now, guns = stance(rec, hostile)
      if breaks_off then
        evade(rec, {stance = now, describe = "under attack by " .. d.hit.attacker .. ": " .. now})
      end
      -- (Another force's guns are told once for the place they stand at, not at every return to it.)
      local told
      for _, p in ipairs(guns and d.guns_told or {}) do told = told or util.distance(p, guns.position) < GUNS_PLACE end
      if not told and game.tick - (d.hit_told or -HIT_TOLD) >= HIT_TOLD then
        d.hit_told = game.tick
        if guns then
          d.guns_told = d.guns_told or {}
          d.guns_told[#d.guns_told + 1] = {x = guns.position.x, y = guns.position.y}
        end
        -- Outmatched and falling back: what would make the base hold (the owner or the AI can act on it).
        local needs
        if now == "retreating" and not guns then
          local want = {}
          if not armed(e) then want[#want + 1] = "arm (defense arm: a gun with ammo and armor)" end
          if not loaded_turret(rec, 60) then
            want[#want + 1] = "fortify the base (loaded turrets: " .. (carried_turret(e) and "I carry some" or "turrets and their ammo in the pack or in a chest I may take from") .. ")"
          end
          needs = #want > 0 and ("To hold here I need: " .. table.concat(want, "; ")) or "Turrets are loaded nearby: it is more than they and I hold; more turrets or better ammo."
        end
        -- (In a fight that keeps killing it, the one report of deaths.tick says it all: no wake per hit.)
        local under = guns and ((#guns.force.players > 0 and "Another player's" or "Enemy") .. " turrets have me in range: getting out of it.")
        -- (Another force's guns are a warning of their own, said for each place.)
        local says = deaths.says(rec, "body", now == "retreating")
        if says or guns and not deaths.folding(rec) then util.emit(rec.id, "engineer_attacked", {attacker = d.hit.attacker, position = util.pos(e.position), health = math.floor(e.health),
          max_health = math.floor(e.max_health), attackers = #hostile, reaction = now, armed = armed(e), needs = needs,
          note = (under or ({fighting = "Fighting back on the move.", standing = "They are faster than me and I have no turret: fighting where I stand.",
            ["to turrets"] = "They are faster than me: going to my turrets (or putting down the ones I carry) and fighting there.",
            retreating = "Too weak or outnumbered: falling back."})[now]) .. " The current job waits and goes on afterwards. Call defense arm if unarmed."}) end
      end
    end
  end
end
M.engineer_hit = barred.on_body(M.engineer_hit)
-- It was hurt by what is no attack (events_combat's damage handler): standing in burning ground - acid a dead worm left, a fire of
-- its own side - it steps out, and what it was doing goes on. Nothing is told. (Walking, it is left to its walk, which takes it
-- across: turned aside there, the walk would head back in.)
function M.burnt(character)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e == character then
      local breaks_off, why = jobs.may_break(rec, "hit")
      if why == "fighting" then note_fire(rec) return end
      if not breaks_off or e.walking_state.walking or burning(hazards(e), e.position, 1.6) == 0 then return end
      evade(rec, {out = true, describe = "getting out of burning ground"})
    end
  end
end
M.burnt = barred.on_body(M.burnt)
-- The next step out of burning ground, one way held in `hold`; (dx, dy): the way wanted.
local function way_out(e, hold, dx, dy)
  local now = game.tick
  -- (Held: asked afresh at every look, a thin spot with thick acid all round had it turning back to it, never out. Again only
  -- when that way gets it nowhere.)
  if not hold.asked or now - hold.asked >= 30 then
    if not (hold.move and util.distance(e.position, hold.was) >= 0.5) then hold.move = step_toward(e, dx, dy, hazards(e)) end
    hold.asked, hold.was = now, util.pos(e.position)
  end
  return hold.move
end
-- The ground burns under it in a fight of its own (`job.burnt`, noted above): where the clear's stage stands, it steps off
-- first, away from `foe` (what is left of its group), so never into its reach. True: it steps, and the stage waits - a "stand
-- still" written before a "walk" in one tick moves it half as far. A stage that walks is left to its walk.
local function step_off(rec, job, foe)
  local e, hold = rec.entity, job.burnt
  if burning(hazards(e), e.position, 1.6) == 0 then
    job.burnt = nil
    if hold.stepped then motion.step(rec, nil) end
    return false
  end
  if e.vehicle or e.walking_state.walking and not hold.stepped then return false end
  local from = foe and foe.position or {x = e.position.x - 1, y = e.position.y}
  motion.step(rec, way_out(e, hold, e.position.x - from.x, e.position.y - from.y))
  hold.stepped = true
  return true
end
-- That step out: true once it is out and nothing sticks to it.
local function step_out(rec, job)
  local e = rec.entity
  if burning(hazards(e), e.position, 1.6) == 0 and not (e.stickers and e.stickers[1]) then return true end
  motion.step(rec, way_out(e, job, 1, 0))
end
-- A walk into them is given up (reload_safety): the escape takes it from there, to a loaded turret or home, whichever is away
-- from them, and what was being done goes on after. Halting would leave it standing where it turned.
local function withdraw(rec)
  local e = rec.entity
  if not (jobs.may_break(rec, "near") and how_near.at(e, "withdraw")) then return end
  evade(rec, {keep = "retreating", early = true,
    describe = "they are too much at those turrets: getting away"})
end
-- A reload under way whose answer has turned to no (reload_safety), or whose turrets have all fallen, is given up: it gets away
-- from there, and what it had set aside goes on. Also a reload the escape has set aside: it leaves instead of fighting by them.
local function turn_back(rec, e)
  local escape = rec.job and rec.job.aside and rec.job.aside.reload and rec.job -- (only the escape cuts a reload)
  local job = escape and escape.aside or rec.job
  if not (job and job.reload) then return end
  local turrets = owned(rec, TURRET_TYPES)
  local left, no = false, false
  for _, r in ipairs(job.reload) do
    if r.t.valid then
      left = true
      no = no or ammo_count(r.t) < AMMO_LOW and util.distance(e.position, r.t.position) > e.reach_distance
        and not reload_safety.ask(rec, e, r.t, r.ammo, turrets)
    end
  end
  if left and not no then return end
  if escape then
    jobs.release(job)
    escape.aside, escape.keep = job.aside_upkeep, "retreating"
    return
  end
  jobs.abandon(rec)
  jobs.go_on(rec, job.aside_upkeep)
  withdraw(rec)
end
-- Every look of the turrets' clock, before it: the reload under way is asked about again. (In a seat nothing is walked to; aboard a
-- platform or on a trip nothing is loaded.)
function M.watch_reloads()
  util.each_engineer("the reload watch", function(rec)
    local e = rec.entity
    if e and e.valid and not e.vehicle and not (locate.aboard(rec) or ship.traveling(rec)) then turn_back(rec, e) end
  end)
end
-- Whether the straight steps have it wedged: under WEDGED_TILES made in a second of them. Once so, it stays so for this flight.
local WEDGED_TILES = 3
local function wedged(e, job, now)
  local was = job.was_at
  if not was or now - was.tick >= 90 then job.was_at = {x = e.position.x, y = e.position.y, tick = now}
  elseif now - was.tick >= 60 then
    job.wedged = job.wedged or util.distance(e.position, was) < WEDGED_TILES
    job.was_at = {x = e.position.x, y = e.position.y, tick = now}
  end
  return job.wedged
end
-- To `at` by a found path: stepping straight at it, it wedged against the base's buildings and stood there being bitten. True
-- while the path walks it; false while there is none (the straight step goes on meanwhile).
local function follow(rec, job, at)
  local sub = job.current
  if not sub or util.distance(sub.target, at) > 2 then
    sub = {target = {x = at.x, y = at.y}, radius = 3, urgent = true}
    job.current = sub
  end
  local ok, done = pcall(jobs.kinds.walk.tick, rec, sub)
  if not ok and type(done) == "table" and done.pending then error(done, 0) end
  if not ok or done then job.current, job.way = nil, nil return false end
  return sub.walk ~= nil and sub.walk.path ~= nil
end

jobs.kinds.evade = {
  start = function(_, args) return args end,
  put_down = function(job) return job.put end, -- (a reaction in a clear's fight: those are the clear's)
  -- (Ended by itself, fended off or given up on: what it was doing goes on from where it was. A Stop never comes here.)
  finished = function(rec, job) jobs.go_on(rec, job.aside) return true end,
  tick = function(rec, job)
    local e = rec.entity
    if job.out then return step_out(rec, job) end
    -- In a vehicle: off, away from whatever is hitting it (the driver's fire is engineer.defend's).
    local v = e.vehicle
    if v and v.valid and M.combat_drive then
      local nearest = nearest_of(e, attackers(e, hostile_near(e, 40)))
      if nearest then job.last_seen, job.from = game.tick, {x = nearest.position.x, y = nearest.position.y} end
      if game.tick - (job.last_seen or job.started) > REACT_QUIET or game.tick - job.started > REACT_LIMIT then
        motion.stop(v)
        return {survived = true, health = math.floor(e.health)}
      end
      job.orbit = job.orbit or {}
      if job.from then M.combat_drive(rec, job.orbit, v, job.from, 40, true) end
      return nil
    end
    -- Movement and fire are set every tick (a script character keeps neither by itself); what to do is decided every 5 ticks from
    -- a snapshot of the hostile things taken every 10 (the same list, read live, in between), and the heading between decisions
    -- is only arithmetic: no search runs on a tick that decides nothing.
    local now = game.tick
    if now - (job.decided or -5) >= 5 then
      job.decided = now
      local full = now - (job.snapped or -10) >= 10
      local hostile
      if full then
        hostile = hostile_near(e, 40)
        job.snap, job.snapped = hostile, now
      else
        hostile = {}
        for _, en in ipairs(job.snap) do if en.valid then hostile[#hostile + 1] = en end end
      end
      local list = attackers(e, hostile)
      if M.flight_over(job, counted(rec, list), now) then
        (rec.defense or {}).calm_until = now + CALM
        return {survived = true, health = math.floor(e.health), turrets_dropped = job.dropped, turrets_left = take_back(rec, job)}
      end
      local fires = hazards(e)
      local inside = burning(fires, e.position, 1.6) > 0
      if full or not job.stance then
        local now_, guns = stance(rec, hostile)
        -- (Once out of their range it doesn't go back to fight them.)
        if guns then job.keep = "retreating" end
        job.stance = job.keep or now_
      end
      if job.stance == "fighting" then
        rec.defense = rec.defense or {}
        local dx, dy = kite_vector(rec, hostile, fires)
        engineer.running(rec, job, nil)
        if dx then
          -- (Turning is bounded, so changing side or backing off is an arc, not a flip; in a puddle the way out can't wait.)
          local want = math.atan2(dy, dx)
          if job.heading and not inside then
            local turn = wrap(want - job.heading)
            want = job.heading + math.max(-MAX_TURN, math.min(MAX_TURN, turn))
          end
          job.heading = want
          if inside or full or not job.probe then job.probe = probe(e, fires) end
          job.move, job.alt, job.frac = choose(job.probe, want)
        else
          job.move, job.alt, job.frac, job.heading = nil, nil, nil, nil
        end
      elseif full then
        job.move, job.alt, job.frac, job.heading, job.to, job.way = nil, nil, nil, nil, nil, nil
        engineer.running(rec, job, nil)
        if job.stance == "to turrets" or job.stance == "retreating" then
          local turret = loaded_turret(rec, 60)
          if not turret and job.stance == "to turrets" and not job.dropped then
            -- (Helping began during an escape nobody has bitten: no turrets from here either, until something bites it.)
            local bit = ((rec.defense or {}).hit or {}).tick
            if job.early and (bit or -1) < job.started and struck.helping(rec) then
              job.spared, job.dropped = true, 0
            else
              local nearest = nearest_of(e, list)
              job.dropped, job.put = drop_turrets(rec, nearest and nearest.position)
            end
          elseif turret or job.stance == "retreating" then
            local at, where, near = flee_to(rec, job, list, now)
            job.to = where
            if util.distance(e.position, at) > near then
              job.move = step_toward(e, at.x - e.position.x, at.y - e.position.y)
              engineer.running(rec, job, job.refuge.turret and at or nil)
              if util.distance(e.position, at) > 12 and wedged(e, job, now) then job.way = {x = at.x, y = at.y} end
            end
          end
          -- (Spit keeps coming where it stands: there too, it doesn't stand; out of its reach there is nothing to dodge. With no
          -- turret to stand by, it doesn't stand for teeth either.)
          if not job.move then
            local covered = loaded_turret(rec, 30)
            for _, en in ipairs(list) do
              if (ranged(en) or not covered) and reaches_me(e, en) then job.move = M.kite(rec, hostile) break end
            end
          end
        end
      end
      -- (The last one dead, its acid still burns: out of it all the same.)
      if not job.move and inside then job.move = step_toward(e, 1, 0, fires) end
      -- Firing slows the walk (the gun's own movement slow-down): in a puddle, or with acid stuck on it, getting out comes first.
      job.escaping = (e.stickers ~= nil and #e.stickers > 0) or inside
    end
    if job.way and not job.escaping and follow(rec, job, job.way) then
      -- (The walk has set its own heading.)
    elseif job.move then
      local direction = job.move
      if job.alt then
        job.acc = (job.acc or 0) + job.frac
        if job.acc >= 1 then job.acc, direction = job.acc - 1, job.alt end
      end
      motion.step(rec, direction)
    else motion.step(rec, nil) end
    if job.escaping and job.move then engineer.aim(rec, {hold = true})
    elseif rec.shooting and rec.aim then engineer.aim(rec, {at = rec.aim}) end
    return nil
  end,
}

return {armed = armed, burning = burning, carried_turret = carried_turret, drop_turrets = drop_turrets, hazards = hazards, hazards_at = hazards_at, any_hostile = any_hostile, hostile_near = hostile_near, loaded_turret = loaded_turret, stance = stance, step_toward = step_toward, step_off = step_off, way_out = way_out}
