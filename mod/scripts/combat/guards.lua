-- Guards: the engine of who sees to an attack, and with how many turrets (docs/architecture.md). What was attacked or is threatened is a
-- place (guard_places keeps it), the raid to expect there and its turrets are guards_need's, and `M.decide` has the last word.
--
-- It works out, then does. The deciding part (`M.decide`, `M.before`, `M.picked`) takes facts and returns an answer, changing nothing: its
-- cases hand it made-up facts. The doing part gathers the facts, tells what it has to and notes who is on it. Whoever wants a side guarded
-- says who asks (`M.next`) and does what it answers. One of four:
--   done       {done = true}: nothing to put up (as many as are wanted stand, or no place needs any)
--   under way  {under_way = {by, n, cost, place}}: engineer `by` puts `n` turrets up at `place` (the asker, when `by` is its id), or a
--              hunt is going there ({under_way = {hunt = true}})
--   wait       {wait = code, what, till}: no_room, cant_pay, nobody_free: for what, until when at most
--   no         {no = code, why, needs}: no_turret, too_big, fortified: why, and what would make it possible
--
-- Turrets go up two at once: those a place had and lost, and the first pair of a place with none. More than that are paid from a share of
-- the iron plates made (a quarter, half where something was just lost), so the building of the base isn't starved. One engineer goes.
-- While a side something is held for (the cloud at its nest) has no first pair, no paid pair goes anywhere; while that pair waits for
-- materials, or its turrets stand empty with no magazines to be had or made, nothing is held for it (M.covered): the hold is there to
-- put turrets first, not to stop what they are made of. Turrets nobody has loaded for ten minutes, whatever the reason, hold nothing
-- and no other side's pairs wait on them. A side is waited for only by one who has it on their list.
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local containers = require("scripts.core.containers")
local route = require("scripts.crew.vehicle_route")
local arms = require("scripts.knowledge.arms")
local ledger = require("scripts.knowledge.parts")
local news = require("scripts.crew.news")
local jobs = require("scripts.job.jobs")
local sally = require("scripts.combat.sally")
local places = require("scripts.knowledge.guard_places")
local need = require("scripts.combat.guards_need")
local enemies = require("scripts.core.enemies")
local sorted = require("scripts.core.sorted")
local threat = require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
local handcraft = require("scripts.core.handcraft")
local danger = require("scripts.knowledge.danger")
local how_near = require("scripts.knowledge.calm")
local M = {}

local AGAIN = 10 * 3600           -- a place nothing happened at is looked at again this often
local LOOKS = 4                   -- places never looked at that one pass looks at, at most
local NO_GO = 10 * 3600           -- a place with no room, or given up, is left this long
local RING_GOING_UP = 5 * 3600    -- an ordered ring counts while its turrets are still being put up
local AROUND = 35                 -- a place with nothing of ours this near, and nothing owed, is forgotten
local PLATES = 90                 -- iron plates a turret with its ten magazines takes
local SHARE, SHARE_LOST = 0.25, 0.5
local LOST_LATELY = 10 * 3600
local PAID_FOR = 2 * 3600         -- a pair paid for and not up yet isn't paid again this long
local RAID_ON = 2 * 3600          -- a raid is on at a place this long after something there was last bitten or lost
local WINDOW = 10 * 3600          -- the plates made are counted over this long, and a payment waits this long at the most
local UNMEASURED = 5 * 3600       -- with no plates to measure, a pair this often
local CORNERS = {{0, 0}, {-8, -8}, {8, -8}, {-8, 8}, {8, 8}} -- a place's middle and the corners of the turret spot search
local ENEMY_GUNS = {"turret", "ammo-turret", "electric-turret", "fluid-turret"} -- (worms are "turret")
local NOES = {barred = true, too_big = true, lost_again = true, fortified = true, resists = true} -- the codes of "no turret goes there"

---------------------------------------------------------------------------
-- The deciding part: facts in, an answer out.

-- What is done about one place. `f`: now, at (the place, in words), stand (turrets that stand there, or are on their way), empty (those of
-- them an engineer has to load), fire (those that can fire), here, here_empty and here_fire (of those three, what is at the middle the
-- place has now; left out, all of it is), raid_now (the enemies there now) and need_now (the turrets they take), resists
-- (the raid's kind, when no ammo for a turret harms it), want (what
-- the raid asks, two at least), stood (what stood and was lost), asks and wave (the raid's turrets and size), ring (turrets of an ordered
-- ring it stands in), off_till (no room, or given up, until then), held (turrets the asker holds), made (iron plates made in the last
-- ten minutes; nil: there is no such thing), spent and last_paid (on pairs, in that time), paid (this place's pair is paid for), lost
-- (the tick something was lost there), claimed (another engineer on it), hunt (one is going there), who (the engineer to go), asker,
-- start (magazines a turret goes up with), rounds (magazines there are for turrets now: kit.spare), makes (it can make more),
-- barred (why no turret is to stand anywhere at it) and needs (what would let one), slain (the enemy that took what was put back),
-- first_waits (where a side still without its first pair is). `short` on an answer: the pair can't be made now.
function M.decide(f)
  local want, empty = math.max(f.want, f.stood or 0), f.empty or 0
  -- (The first pair and what stood are asked of the middle the place has now: turrets left at an earlier one count for the paid
  -- pairs only, or a loss a few dozen tiles from a pair got nothing.)
  local here, here_empty = f.here or f.stand, f.here_empty or empty
  local lacks = math.max(math.min(2, want), f.stood or 0) - here
  if lacks <= 0 and f.stand - empty >= want then return {done = true} end
  -- (What stands gets rounds before more go up: the upkeep loads them.)
  if empty > 0 and (lacks <= 0 or here_empty > 0) then
    return {wait = "no_rounds", what = "magazines", till = f.now + NO_GO,
      why = empty .. " turrets at " .. f.at .. " are out of magazines: they get theirs before more go up."}
  end
  local short = math.max(want - f.stand, lacks)
  if f.resists then
    return {no = "resists", why = "Raids at " .. f.at .. " are " .. f.wave .. " " .. f.resists .. ": no turret ammo I have or can make harms them.",
      needs = "Better turret ammo would hold them."}
  end
  if f.barred then
    return {no = "barred", why = "No turret can stand at " .. f.at .. ": " .. f.barred .. ".", needs = f.needs}
  end
  if f.slain then
    return {no = "lost_again", why = "Turrets at " .. f.at .. " were put back and lost again to the same enemy, " .. f.slain .. ".",
      needs = "None more go up while it lives; a clear of it would do."}
  end
  if f.off_till and f.now < f.off_till then return {wait = "no_room", what = "open ground for turrets", till = f.off_till} end
  if f.ring then
    return {no = "fortified", why = "The ring at " .. f.at .. " was built by order with " .. f.ring .. " turrets; raids there now ask for " .. f.asks .. ".",
      needs = "A bigger fortify there would hold them."}
  end
  local n = math.min(2, short)
  -- (Its own gun's magazines are the kit's: with fewer to spare than a pair takes, fewer go up; with none, they are made first.)
  if f.start and f.rounds and f.rounds < n * f.start then
    if f.rounds >= f.start then n = math.floor(f.rounds / f.start)
    elseif not f.makes then
      return {wait = "no_rounds", what = "magazines", till = f.now + NO_GO, short = true,
        why = "No turret goes up at " .. f.at .. ": the magazines I carry are for my gun, and I can't make more yet."}
    end
  end
  -- (A pair into a raid it can't hold is lost, and whoever puts it up with it.)
  local fires = f.here_fire or f.fire or f.stand
  if f.raid_now and fires + n < f.need_now then
    return {wait = "raided", what = "the enemies gone from there", till = f.now + NO_GO,
      why = f.raid_now .. " enemies at " .. f.at .. ": " .. (fires + n) .. " turrets won't hold them, I go when they leave."}
  end
  -- (What stood there, and the first pair, go up whatever the share says.)
  local free = lacks > 0
  -- (Held turrets too: they are what the first pair waits for.)
  if not free and f.first_waits then return {wait = "first_pair", what = "the first pair at " .. f.first_waits, till = f.now + NO_GO} end
  local cost = 0
  if not free then cost = math.max(n - f.held, 0) * PLATES end -- (turrets it holds are paid for)
  if cost > 0 then
    -- (The most half an hour of the share makes, and what it holds.)
    local most = f.made and math.floor(SHARE * f.made * 3 / PLATES) + f.held or math.huge
    if f.stand >= most and most > 2 then
      return {no = "too_big", why = "Raids at " .. f.at .. " reach about " .. f.wave .. "; that takes " .. f.asks .. " turrets and I pay for " .. most .. ".",
        needs = "Better ammo or a fortify there would hold more."}
    end
    local pays = f.paid
    if not pays then
      if not f.made then pays = not f.last_paid or f.now - f.last_paid >= UNMEASURED
      else
        local share = f.lost and f.now - f.lost < LOST_LATELY and SHARE_LOST or SHARE
        pays = (f.spent or 0) + cost <= share * f.made
      end
    end
    if f.stand >= most or not pays then
      return {wait = "cant_pay", what = "iron plates", till = f.now + WINDOW,
        why = f.stand .. " of " .. want .. " turrets stand at " .. f.at .. "; the next pair waits for plates."}
    end
  end
  if f.hunt then return {under_way = {hunt = true}} end
  if f.claimed then return {under_way = {by = f.claimed}} end
  if not f.who then return {wait = "nobody_free", what = "an engineer free to go", till = f.now + NO_GO} end
  return {under_way = {by = f.who, n = n, cost = cost}}
end

local function rank(p)
  local stand = p.stand or 0
  local here = p.here or stand
  if p.stood and here < p.stood then return 1, 0, 0 end
  if here < 2 then return 2, (p.lost_at or (p.cloud and p.cloud.near)) and 0 or 1, 0 end
  return 3, 0, stand / math.max(p.want or 2, 1)
end

-- Which of two places comes first: what stood and was lost; then the first pair of a place with none, where something was lost or the
-- cloud is at; then the one with the smallest share of what it wants, the nearest nest's first; of two alike, the longer waiting.
function M.before(a, b)
  local at_a, sub_a, share_a = rank(a)
  local at_b, sub_b, share_b = rank(b)
  if at_a ~= at_b then return at_a < at_b end
  if sub_a ~= sub_b then return sub_a < sub_b end
  if share_a ~= share_b then return share_a < share_b end
  local d_a, d_b = a.nest_d or math.huge, b.nest_d or math.huge
  if d_a ~= d_b then return d_a < d_b end
  local at_a_lost, at_b_lost = a.lost_at or math.huge, b.lost_at or math.huge
  if at_a_lost ~= at_b_lost then return at_a_lost < at_b_lost end
  return a.key < b.key
end

-- Who of `candidates` ({id, owner, distance}, the free ones) goes: the owner's own first (`user`: whose was bitten), then the nearest.
function M.picked(candidates, user)
  local best, best_rank
  for _, c in ipairs(candidates) do
    local r = c.distance + ((user and c.owner ~= user) and 10000 or 0)
    if not best_rank or r < best_rank then best, best_rank = c.id, r end
  end
  return best
end

---------------------------------------------------------------------------
-- The doing part.

-- What callers hand in. (Events come straight here; an ordered ring says who built it.)
M.lost, M.bitten, M.gathered = places.lost, places.bitten, places.gathered
M.robot_built, M.ghost_taken, M.taken = places.robot_built, places.ghost_taken, places.taken
M.fortified = places.ring
-- (A vehicle somebody drives is its driver's to look after.)
function M.damaged(entity)
  if not (containers.is_vehicle(entity.type) and route.occupant(entity)) then places.damaged(entity) end
end

local function at(p) return serpent.line(util.pos(p.position)) end
-- Said once a place and a code, until the answer changes.
local function tell(rec, p, answer)
  local code = answer.no or answer.wait
  if answer.done then p.answer = nil end
  if not (code and answer.why) or p.answer == code then return end
  p.answer = code
  news.tell(rec, answer.needs and (answer.why .. " " .. answer.needs) or answer.why)
end

-- How many of the turrets that died at `p` the base's robots see to: not back yet and left to them, or put back by them and not loaded
-- yet (the upkeep's). Second: how many of those are of the middle it has now. Third: what of theirs is down, for who leaves it to
-- them (only asked here: M.next's `leave`).
function M.robots_turrets(rec, p)
  local down = p.down
  local surface = down and game.surfaces[down.surface]
  if not surface then return 0, 0 end
  local lost, n, here, seen = {}, 0, 0, {}
  local function add(part)
    n = n + 1
    if util.distance(p.position, part) <= places.COVER then here = here + 1 end
  end
  for key, part in pairs(down.parts) do
    local turret = ledger.stands_at(surface, rec.entity.force, part.name, part) -- (or what a player or the robots made of it)
    if not turret then
      lost[#lost + 1] = {key, part}
    elseif part.mine and part.unit == turret.unit_number and not arms.can_fire(turret)
        and not jobs.under_attack(rec, turret.type, surface, turret.position, seen) then
      add(part)
    end
  end
  table.sort(lost, function(x, y) return x[1] < y[1] end)
  for key in pairs(jobs.robots_would(rec, down, lost)) do add(down.parts[key]) end
  return n, here, lost
end

-- Whether anything of ours but a character stands round `p`.
local function something_there(surface, force, p)
  local filter = {position = p.position, radius = AROUND, force = force, limit = 8}
  local n = surface.count_entities_filtered(filter)
  filter.type = "character"
  return n > surface.count_entities_filtered(filter)
end

-- The ammo for `kit`'s turret against `wave` of `unit`, chosen by the raid and not by who is near the engineer: held, else what it can
-- make, of those that harm them. nil: none does. (No raid to weigh it against: the kit's.)
local function against(e, kit, unit, wave)
  local proto = unit and prototypes.entity[unit]
  if not (proto and wave > 0) then return kit.ammo end
  local ctx = arms.turret_ctx(e.force, kit.proto, {enemies = {threat.entry(proto, wave)}})
  ctx.e, ctx.holder, ctx.recipe = e, e, true
  ctx.filter = function(name) return need.turrets(e, wave, unit, kit.proto, name) ~= nil end
  return (arms.supply(ctx))
end

-- Whether the first pair of `p` (one, where no more is wanted) stands at the middle it has now and can fire, as last counted.
local function first_pair(p) return p.here_fire >= math.min(2, math.max(p.want or 2, 1)) end

-- The turrets of `p`, counted into its record: `fire`, those that can fire, and `empty`, those an engineer has yet to load, at the
-- middle it has now and at those it had before (places.covers); `here_fire` and `here_empty`, the same of the present middle alone.
-- Inside an ordered ring all of the ring's are its present ones. `prune`: an earlier middle no turret stands at, or nothing but
-- turrets round it (places.kept), is forgotten.
local function count(surface, force, p, prune)
  local ring = places.ring_of(p)
  local fire, empty, seen = 0, 0, {}
  local function add(middle, reach)
    local found = surface.find_entities_filtered{position = middle, radius = reach, force = force, type = arms.DEFENDER_TYPES}
    for _, t in ipairs(found) do
      local can = arms.can_fire(t)
      if not seen[t.unit_number] and (can or (t.type == "ammo-turret" and places.owner_of(t))) then
        seen[t.unit_number] = true
        if can then fire = fire + 1 else empty = empty + 1 end
      end
    end
    return #found
  end
  if ring then add(ring, ring.reach) else add(p.position, places.COVER) end
  p.here_fire, p.here_empty = fire, empty
  -- (Since when turrets have stood empty there with no pair that fires.)
  p.empty_since = empty > 0 and not first_pair(p) and (p.empty_since or game.tick) or nil
  if not ring then
    for i = #(p.also or {}), 1, -1 do
      local was = p.also[i]
      if prune and not places.kept(p.surface, p.force, was) or add(was, places.COVER) == 0 and prune then table.remove(p.also, i) end
    end
  end
  p.fire, p.empty = fire, empty
end

-- Nobody has loaded its turrets for ten minutes: their engineer is on another planet, has no safe way there, or has nothing to load.
local function abandoned(p) return p.empty_since ~= nil and game.tick - p.empty_since >= NO_GO end

-- Whether `p` is a side something is held for that still lacks its first pair, and one can still go there.
local function awaits_first(rec, p)
  if not (p.cloud and p.cloud.near) or NOES[p.answer] or p.taken or (p.off_till and game.tick < p.off_till) then return false end
  count(rec.entity.surface, rec.entity.force, p)
  return not first_pair(p) and not abandoned(p)
end

-- What stands at `p` now and what it would take. `leave` gets what was found down there.
local function look(rec, p, kit, threats, leave)
  local e = rec.entity
  local surface, force = e.surface, e.force
  p.looked, p.due = game.tick, nil
  if p.stood and game.tick - (p.lost_at or 0) > places.MEMORY then p.stood, p.down = nil, nil end
  if not (p.cloud or p.down or p.repairs or p.taken) and game.tick - (p.seen or 0) > places.MEMORY and not something_there(surface, force, p) then
    places.drop(p)
    p.gone = true
    return
  end
  local ring, i = places.ring_of(p)
  p.ring = nil
  if ring then
    if game.tick - ring.tick < RING_GOING_UP
        or surface.count_entities_filtered{position = ring, radius = ring.reach, force = force, type = arms.DEFENDER_TYPES, limit = 1} > 0 then
      p.ring = ring.turrets
    else
      places.ring_gone(p, i) -- (nothing of it stands)
    end
  end
  count(surface, force, p, true)
  local here = p.here_fire + p.here_empty
  if p.stood and here >= p.stood then p.stood, p.down = nil, nil end -- (as many as stood there stand again)
  local theirs, theirs_here = 0, 0
  if p.down then
    local lost
    theirs, theirs_here, lost = M.robots_turrets(rec, p)
    if lost then leave[#leave + 1] = {holder = p.down, lost = lost} end
  end
  local stand = p.fire + p.empty + theirs
  -- (The pairs after the first are paid for once they stand.)
  local owed = p.paying
  if owed and stand > owed.from then
    places.spend(p.surface, p.force, math.floor(owed.plates * math.min(stand - owed.from, owed.n) / owed.n))
    p.paying = nil
  elseif owed and game.tick - owed.tick >= WINDOW then p.paying = nil end
  if p.stand and stand > p.stand then p.paid_till = nil end
  p.stand, p.here = stand, here + theirs_here
  p.want, p.asks, p.wave, p.ammo, p.resists = 0, 0, 0, nil, nil
  if p.lost_at or p.raid or p.cloud then
    local nests, unit, nest, nest_d = places.nests(p, threats)
    p.nests_seen, p.kind_seen, p.nest_d = nests, unit, nest_d
    p.wave, unit = need.wave(p.raid, nests, unit, game.map_settings.unit_group.max_unit_group_size)
    p.ammo = against(e, kit, unit, p.wave)
    if p.ammo then p.asks, p.each = need.turrets(e, p.wave, unit, kit.proto, p.ammo) end
    if not p.asks or not p.ammo then p.asks, p.each, p.ammo, p.resists = 2, 10, nil, unit end
    p.nest = p.nest or (nest and {x = nest.x, y = nest.y})
    -- (With no raid counted and no nest to send one, what stood there is all that goes back.)
    p.want = p.wave == 0 and p.stood or math.max(2, p.asks)
  end
  -- (A turret taken out on purpose: none goes back until something there is attacked again, and it is said once.)
  if p.taken then
    p.want = math.min(p.want, p.here)
    if not p.taken_told then
      p.taken_told = true
      news.tell(rec, "A turret was taken out at " .. at(p) .. (p.ordered and " on an order" or " by hand") .. ": I don't put it back, and put no more there until something is attacked there.")
    end
  end
end

local function near(rec, p) return p.cloud ~= nil or util.distance(p.position, locate.home(rec)) < places.HOME end -- (the cloud's spots: wherever)
local function on(p) return function(job) return job.auto ~= nil and job.auto.guard == p.key end end

-- The engineers free to go to `p`, as `M.picked` takes them.
local function free_for(p)
  local out = {}
  util.each_engineer("the guard's pick", function(rec)
    local e = rec.entity
    if e and e.valid and e.surface.index == p.surface and e.force.index == p.force and (storage.keep_busy or {})[rec.id]
        and near(rec, p) and jobs.may_break(rec, "guard") then
      out[#out + 1] = {id = rec.id, owner = rec.owner, distance = util.distance(e.position, p.position)}
    end
  end)
  return out
end

-- Why no turret of `proto` is to stand on a spot near `middle`, as a function of the spot (nil: one may; else why, and what would let
-- one): a mod takes what stands that near a nest (util.kept_out), or an enemy's gun reaches it (knowledge/danger), so that it would be
-- lost and put back over and over. Second: how many such guns are about. (A siege that creeps turrets under worms asks nothing here.)
function M.barring(surface, force, proto, middle)
  local guns = enemies.near(surface, force, middle, how_near.stand, ENEMY_GUNS)
  return function(spot)
    local why = util.kept_out(surface, force, proto.name, spot)
    if why then return why, "Clearing the nest would let one." end
    for _, gun in ipairs(guns) do
      if enemies.can_fire(gun) and util.distance(gun.position, spot) <= danger.reach(gun) then
        return "a " .. gun.name .. " at " .. serpent.line(util.pos(gun.position)) .. " reaches there", "A clear of it would do."
      end
    end
  end, #guns
end

-- Why no turret is to stand anywhere at `p`: its middle and the far corners of where a turret's spot is looked for all barred. Partly
-- so, the other spots are looked for.
local function barred(e, p, proto)
  local of, why, needs = M.barring(e.surface, e.force, proto, p.position), nil, nil
  for _, o in ipairs(CORNERS) do
    why, needs = of({x = p.position.x + o[1], y = p.position.y + o[2]})
    if not why then return nil end
  end
  return why, needs
end

-- The enemy that has taken what was put back at `p` once already, if it lives and nothing there has changed for the turret to be put
-- up: another kind, or more standing beside than when it was lost.
local function slain_by(p, proto)
  for _, unit in ipairs(sorted.keys(p.slain or {})) do
    local x = p.slain[unit]
    if not x.enemy.valid then
      p.slain[unit] = nil
    elseif x.n >= 2 and x.turret == proto.name and (p.here or p.stand or 0) <= x.beside then
      return "a " .. x.enemy.name .. " at " .. serpent.line(util.pos(x.enemy.position))
    end
  end
end

-- The facts of `p` as `rec` asks about it, from what was last seen there: nothing is searched here (M.at_going does, before it goes).
local function facts(rec, p, kit, first_waits)
  local e = rec.entity
  local ammo = p.ammo or kit.ammo
  local made = prototypes.item["iron-plate"] and e.force.get_item_production_statistics(e.surface).get_flow_count{name = "iron-plate",
    category = "input", precision_index = defines.flow_precision_index.ten_minutes, count = true}
  local spent, last_paid = places.spent(p.surface, p.force)
  local claimed = places.held(rec, p.by and {id = p.by, tick = p.claimed}, on(p)) and p.by or nil
  local recipe = handcraft.enabled_for(e.force, ammo)
  return {now = game.tick, at = at(p), stand = p.stand, want = p.want, stood = p.stood, asks = p.asks, wave = p.wave, ring = p.ring,
    off_till = p.off_till, held = e.get_item_count(kit.turret), made = made or nil, spent = spent, last_paid = last_paid,
    paid = p.paid_till ~= nil and game.tick < p.paid_till, lost = p.lost_at, claimed = claimed,
    hunt = sally.holds(p.surface, p.force, p.position), who = M.picked(free_for(p), p.user), asker = rec.id, slain = slain_by(p, kit.proto),
    start = kit.start, rounds = defense.kit.spare(rec, ammo), makes = recipe ~= nil and recipe.enabled, empty = p.empty, fire = p.fire,
    here = p.here, here_empty = p.here_empty, here_fire = p.here_fire,
    resists = p.resists, first_waits = first_waits}
end

local function goes(rec, answer) return answer.under_way ~= nil and answer.under_way.by == rec.id and answer.under_way.n ~= nil end
-- The answer for `p`. What has to be searched for is searched only when `rec` would set out: whether any spot there may have a turret,
-- and the enemies at it now.
local function answer_for(rec, p, kit, first_waits)
  local f = facts(rec, p, kit, first_waits)
  local answer = M.decide(f)
  if not goes(rec, answer) then return answer end
  local e = rec.entity
  f.barred, f.needs = barred(e, p, kit.proto)
  -- (A raid is on where something of ours was bitten or lost a moment ago: a nest's idle units standing about aren't one, and waiting
  -- for them to leave never ended. Whether the way there is safe is knowledge/danger's, asked as it walks.)
  local on = (p.counted and game.tick - p.counted < RAID_ON) or (p.lost_at and game.tick - p.lost_at < RAID_ON)
  local there, kinds = on and enemies.near(e.surface, e.force, p.position, how_near.turret, enemies.ROAMING_TYPES) or {}, {}
  for _, enemy in ipairs(there) do kinds[enemy.name] = (kinds[enemy.name] or 0) + 1 end
  if #there > 0 then
    local _, unit = need.wave({n = #there, kinds = kinds}, 0, nil, #there)
    f.raid_now, f.need_now = #there, need.turrets(e, #there, unit, kit.proto, p.ammo or kit.ammo) or math.huge
  end
  return M.decide(f)
end

-- What is done about its places as `rec` asks: `ask.by` ("autopilot"), `ask.kit` (the turret it would put up: {turret, proto, ammo};
-- nil when none can be made, `ask.needs` saying what would), `ask.threatened` (the cloud is near enough to a nest for turrets there).
-- One of the four answers above.
function M.next(rec, ask)
  local e = rec.entity
  local surface, force = e.surface.index, e.force.index
  local kit = ask.kit
  if not kit then
    for _, p in ipairs(places.list(surface, force)) do
      if near(rec, p) then p.urgent_until = nil end -- (nothing is held back for what can't be done)
    end
    return {no = "no_turret", why = "I can't make a turret yet.", needs = ask.needs or "Research for gun turrets would."}
  end
  local reading = rec.pollution
  local leave = {} -- (what the looks of this call found down: the asker leaves it to the robots)
  local threats = reading and reading.surface == surface and reading.threats or nil
  -- (A pair on its way: seen whether it stands.)
  for _, p in ipairs(places.list(surface, force)) do
    if p.paying and near(rec, p) then look(rec, p, kit, threats, leave) end
  end
  -- One place a pass: of those something happened at, the one looked at longest ago.
  local due
  for _, p in ipairs(places.list(surface, force)) do
    if near(rec, p) and (p.due or (p.looked and game.tick - p.looked >= AGAIN)) and (not due or (p.looked or 0) < (due.looked or 0)) then due = p end
  end
  if due then look(rec, due, kit, threats, leave) end
  local clouds = ask.threatened and game.tick >= ((rec.auto or {}).guard_retry or 0)
  -- Those this asker has something to do with.
  local function wanted(p)
    return near(rec, p) and not (p.off_till and game.tick < p.off_till) and (p.lost_at or p.raid or (p.cloud and clouds))
  end
  local list = {}
  for _, p in ipairs(places.list(surface, force)) do
    local lacking = p.want == nil or p.stand == nil or p.stand - (p.empty or 0) < math.max(p.want, p.stood or 0)
      or (p.here or p.stand) - (p.here_empty or 0) < math.max(math.min(2, p.want), p.stood or 0)
    if lacking and wanted(p) then
      list[#list + 1] = p
    end
  end
  table.sort(list, M.before)
  local first_waits
  for _, p in ipairs(places.list(surface, force)) do
    if wanted(p) and awaits_first(rec, p) then first_waits = at(p) break end
  end
  local looks, last = 0, {done = true}
  for _, p in ipairs(list) do
    if (p.want == nil or p.stand == nil) and p.looked ~= game.tick and looks < LOOKS then
      looks = looks + 1
      look(rec, p, kit, threats, leave)
    end
    if p.want and p.stand and not p.gone then
      local answer = answer_for(rec, p, kit, first_waits)
      -- (Before anything is sent: what stands there now.)
      if goes(rec, answer) and p.looked ~= game.tick then
        look(rec, p, kit, threats, leave)
        answer = p.gone and {done = true} or answer_for(rec, p, kit, first_waits)
      end
      if goes(rec, answer) then
        local cost = answer.under_way.cost
        p.by, p.claimed, p.urgent_until = rec.id, game.tick, nil
        -- (A wait for plates stays said: paying a pair doesn't make the wait for the next one news.)
        if p.answer ~= "cant_pay" then p.answer = nil end
        if cost > 0 and not (p.paid_till and game.tick < p.paid_till) then
          p.paying = {plates = cost, n = answer.under_way.n, from = p.stand, tick = game.tick}
          p.paid_till = game.tick + PAID_FOR
        end
        answer.under_way.place, answer.under_way.each, answer.under_way.ammo = p, p.each, p.ammo
        answer.leave = leave
        return answer
      end
      if answer.short then p.short = game.tick end
      tell(rec, p, answer)
      if not answer.under_way then p.urgent_until = nil end
      last = answer
    end
  end
  last.leave = leave
  return last
end

-- A turret went up on `rec`'s job (jobs' on_placed). A clear's is the clear's. On a trip for a place: from now on an enemy that takes
-- one there has taken what was put back (places.lost); setting out isn't putting back, the trip may still be gathering.
function M.placed(rec, entity)
  local job = rec.job
  if not (job and entity.type == "ammo-turret") then return end
  if jobs.clearing(rec) then return places.clears(entity) end
  local p = job.auto and job.auto.guard and (storage.guard or {})[job.auto.guard]
  if p then p.put = game.tick end
end

-- No spot for turrets at `p` (`why`, `needs`: they were barred, M.barring): said, and left a while.
function M.no_room(rec, p, why, needs)
  p.off_till, p.urgent_until = game.tick + NO_GO, nil
  if why then return tell(rec, p, {no = "barred", why = "No turret can stand at " .. at(p) .. ": " .. why .. ".", needs = needs}) end
  tell(rec, p, {wait = "no_room", why = "There's no room for turrets near " .. at(p) .. ": the ground there is taken or built on."})
end

-- The pair for `p` waits for materials (`what`: in the words of who fetches them): nothing is held for it till they are to hand, said
-- once. M.supplied: they are.
function M.short(rec, p, what)
  p.short = game.tick
  if p.short_told or not awaits_first(rec, p) then return end
  p.short_told = true
  what = words.say(what) -- (a reason or its sentence)
  news.tell(rec, "The turrets for " .. at(p) .. " wait for materials (" .. what:gsub("^turrets: ", "") .. "): I don't hold building back for them till they are to hand.")
end
function M.supplied(p) p.short, p.short_told, p.dry, p.dry_told = nil, nil, nil, nil end

-- Whether no room, or giving up, leaves `p` alone now.
function M.left_alone(p) return p.off_till ~= nil and game.tick < p.off_till end

-- Turrets keep failing to go up: the places within reach are left a while.
function M.give_up(rec)
  for _, p in ipairs(places.list(rec.entity.surface.index, rec.entity.force.index)) do
    if near(rec, p) then p.off_till, p.urgent_until = game.tick + NO_GO, nil end
  end
end

-- Whether nothing is to be waited for at `p`, a place: its first pair stands (first_pair), or no turret goes there (the answer is a
-- no, or they were taken out), or it can't be made now (M.short), or its empty turrets can't be loaded (places.dry; either no longer
-- than a place given up is left, should nobody look again), or nobody has loaded them for as long.
-- The first pair only: the ones after are paid from the plates made, so holding the drills and furnaces back for them would starve
-- them.
function M.covered(rec, p)
  if NOES[p.answer] or p.taken then return true end
  count(rec.entity.surface, rec.entity.force, p)
  if first_pair(p) then
    M.supplied(p)
    return true
  end
  if p.dry and game.tick - p.dry < NO_GO then
    if not p.dry_told then
      p.dry_told = true
      news.tell(storage.engineers[p.dry_by] or rec,
        "The turrets at " .. at(p) .. " are empty and I can't make magazines: I don't hold building back for them till there are rounds.")
    end
    return true
  end
  return (p.short ~= nil and game.tick - p.short < NO_GO) or abandoned(p)
end

-- Whether the turrets' better rounds wait for a turret at `p`: it isn't covered, and hasn't been for `hold` ticks at most since that was
-- first asked or something was last lost there. A side no turret comes to (no room, none to be made) would else hold them for ever. The
-- rounds' alone: what else is held for the side (M.covered) stays.
function M.holds_rounds(rec, p, hold)
  if M.covered(rec, p) then
    p.held_since = nil
    return false
  end
  p.held_since = p.held_since or game.tick
  return game.tick - math.max(p.held_since, p.lost_at or p.held_since) <= hold
end

-- The place the cloud's nearest nest is toward, or nil.
function M.first(rec)
  local spot = places.spots(rec.entity.surface.index, rec.entity.force.index)[1]
  return spot and spot.place
end

M.any_lost = places.any_lost

return M
