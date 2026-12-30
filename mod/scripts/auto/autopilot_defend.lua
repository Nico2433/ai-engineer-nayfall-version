-- Defense, radar and scouting: gun turrets where biters destroyed something, the radar, and scouting toward the pollution cloud's edge.
--
-- Defense: where turrets go up and how many is combat/guards's (what was attacked, the sides pollution is spreading to); the
-- turret and its ammo are the combat module's choice (arms.lua), and this finds the spots and makes the trip. Keeping turrets
-- loaded is the combat upkeep's (defense_upkeep.lua); this only fetches what it says it lacks.
--
-- A radar once one can be made: in the middle of the base, by the power pole nearest the middle (outside
-- the power plant's growth and the goals' columns), so the map around the base keeps being revealed.
--
-- Scouting: with no nest known and the pollution cloud nearing the edge of the revealed map, walk to that
-- edge (the engineer reveals the map around it as it goes, `run`), so the cloud can grow once there's
-- nothing there, or the nest that is gets watched.

local locate = require("scripts.core.where")
local pole_facts = require("scripts.knowledge.poles")
local research_own = require("scripts.production.research_own")
local util = require("scripts.core.util")
local ledger = require("scripts.knowledge.parts")
local by_type = require("scripts.core.built")
local parts = require("scripts.knowledge.parts")
local handcraft = require("scripts.core.handcraft")
local cells = require("scripts.production.cells")
local pollution = require("scripts.auto.pollution")
local arms = require("scripts.knowledge.arms")
local threat = require("scripts.knowledge.threat")
local defense_expect = require("scripts.combat.defense_expect")
local supply_job = require("scripts.job.supply")
local gather = require("scripts.job.craft_gather")
local crafts_queue = require("scripts.crew.crafts")
local gunproto = require("scripts.core.gun_proto")
local ap_core = require("scripts.auto.autopilot_core")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_place = require("scripts.auto.autopilot_place")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_footprint = require("scripts.auto.autopilot_footprint")
local claims = require("scripts.production.claims")
local geometry = require("scripts.core.geometry")
local pole_rules = require("scripts.knowledge.poles")
local guards = require("scripts.combat.guards")
local places = require("scripts.knowledge.guard_places")
local jobs = require("scripts.job.jobs")
local defense = require("scripts.combat.defense")
local footprint = ap_footprint.footprint
local POLE = ap_core.POLE
local NORTH = ap_core.NORTH
local MAX_FAILS = ap_core.MAX_FAILS
local state = ap_core.state
local tell = ap_core.tell
local can_place = ap_layout.can_place
local offsets = ap_layout.offsets
local get_items = ap_acquire.get_items
local box_at = ap_claims.box_at
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- New turrets go up as soon as they can, with this many magazines each; the upkeep fills them up afterwards.
local AMMO_START, AMMO_BATCH = 2, 10
-- The most magazines gathered for the engineer's own gun while pollution nears a nest.
local AMMO_RESERVE = 30
-- Turret spots for pollution that failed: left alone this long.
local GUARD_RETRY = 10 * 3600

-- Buildings lost to enemies near home: what pollutes is held back for a while (pollution.hold). The places are combat/guards's.
function P.attacked(entity)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local s = rec.auto
    if s and rec.entity and rec.entity.valid and entity.force == rec.entity.force and entity.surface == rec.entity.surface
      and entity.type ~= "character" and util.distance(entity.position, locate.home(rec)) < places.HOME then
      s.lost_at = game.tick
    end
  end
end

-- Two turret spots near `near` for the turret `proto`, off claimed ground and off the tiles in `planned` ("x,y": the ore lines'
-- parts not built yet; turrets may stand between them, so the engineer's own planned boxes aren't kept out of as a whole). With enemy
-- guns about, the spots on the side the raiders come `from` first, and one alone will do. Nil, nil, and why and what would help when
-- the guard bars the spots (guards.barring).
local function turret_spot(e, proto, near, planned, rec, from)
  local box = proto.selection_box
  local wide = math.ceil(box.right_bottom.x - box.left_top.x)
  local half, shift = wide / 2, (wide % 2) / 2
  local cx, cy = math.floor(near.x) + shift, math.floor(near.y) + shift
  local round = geometry.box_around(near, 12 + wide)
  local taken = rec and claims.round(claims.keep_out(rec, {without_plan = true}), round) or {}
  for _, box in ipairs(rec and claims.waiting(e.surface.name) or {}) do taken[#taken + 1] = box end
  local barred, guns = guards.barring(e.surface, e.force, proto, near)
  local why, needs
  local function free(p)
    local w, n = barred(p)
    if w then why, needs = w, n end
    if w or not claims.free(taken, geometry.box_around(p, half)) then return false end
    for x = math.floor(p.x - half), math.ceil(p.x + half) - 1 do
      for y = math.floor(p.y - half), math.ceil(p.y + half) - 1 do if planned[x .. "," .. y] then return false end end
    end
    return can_place(e.surface, e.force, proto.name, p, NORTH)
  end
  local order = offsets()
  if guns > 0 and from then
    local dx, dy = from.x - near.x, from.y - near.y
    local d = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
    local function off(o) return (o[1] - 6 * dx / d) ^ 2 + (o[2] - 6 * dy / d) ^ 2 end
    order = {table.unpack(order)}
    table.sort(order, function(x, y)
      if off(x) ~= off(y) then return off(x) < off(y) end
      if x[1] ~= y[1] then return x[1] < y[1] end
      return x[2] < y[2]
    end)
  end
  local function first(pair)
    for _, o in ipairs(order) do
      if math.abs(o[1]) <= 8 and math.abs(o[2]) <= 8 then
        local a, b = {x = cx + o[1], y = cy + o[2]}, {x = cx + o[1] + wide + 1, y = cy + o[2]}
        if free(a) and (not pair or free(b)) then return a, pair and b or nil end
      end
    end
  end
  local a, b = first(true)
  if not a and guns > 0 then a = first(false) end
  if a then return a, b end
  return nil, nil, why, needs
end

-- The tiles of the planned parts still to be built (claims.unbuilt) ("x,y"). (On M: this file is at Lua's
-- limit of local names.)
function P.planned_tiles(s)
  local out = {}
  for _, pl in ipairs(claims.unbuilt(s)) do
    local box = footprint(prototypes.item[pl[1]].place_result.name, pl[2].position, pl[2].direction or NORTH)
    for x = math.floor(box[1][1] + 0.05), math.ceil(box[2][1] - 0.05) - 1 do
      for y = math.floor(box[1][2] + 0.05), math.ceil(box[2][2] - 0.05) - 1 do out[x .. "," .. y] = true end
    end
  end
  return out
end

-- Whether no ammo turret can be made yet, and the technology to research for one (arms' question, whatever the mods call it;
-- nil: none leads to one).
local function no_turret(force)
  if arms.available(force, "ammo-turret", function() return 0 end) then return false end
  local name = arms.turret_research(force)
  return true, name and force.technologies[name]
end

-- Under attack, or pollution nearing a nest, without turrets: research them first (in labs; the build
-- order's lab may not be up yet). A switch, not a job, so it's done while the engineer is busy too. 2.0
-- keeps the progress of what was being researched.
local function turrets_first(rec)
  local e = rec.entity
  local force = e.force
  local _, tech = no_turret(force)
  if not tech or (force.current_research and force.current_research.name == tech.name) then return end
  local threatened = pollution.threatened(rec, locate.home(rec))
  if not (threatened or guards.any_lost(rec)) then return end
  for _, pre in pairs(tech.prerequisites) do
    if not pre.researched then return end
  end
  -- (The queue drops what can't be researched, so this is said once.)
  if research_own.turrets_first(rec, tech) then
    tell(rec, "Researching turrets first (" .. tech.name .. "): " .. (threatened and "pollution is nearing an enemy nest." or "biters attacked."))
  end
end

-- Whether guarding comes before more drills in the opening (build_order's next_goal): the cloud comes near a nest (pollution.threatened: it
-- is within what it covers while power, a lab and the packs are got) and no turret stands yet. Not where turrets can't come of it: no
-- such research, power or the lab given up on, no room there or their spots left alone a while.
function P.guard_first(rec, w)
  local s = state(rec)
  if #w.turrets > 0 or s.skipped.steam or s.skipped.lab or game.tick < (s.guard_retry or 0) then return false end
  local threatened = pollution.threatened(rec, locate.home(rec))
  local first = guards.first(rec)
  if not threatened or (first and guards.left_alone(first)) then return false end
  local none, tech = no_turret(rec.entity.force)
  if none then return tech ~= nil end
  return first ~= nil and not guards.covered(rec, first)
end

local function defend(rec, w)
  local s, e = state(rec), rec.entity
  local force = e.force
  local threatened = pollution.threatened(rec, locate.home(rec))
  -- Turrets that keep failing to go up (biters still there, no room): give up on those spots for now.
  if (s.fails.turrets or 0) >= MAX_FAILS then
    guards.give_up(rec)
    s.fails.turrets = nil
    if threatened then s.guard_retry = game.tick + GUARD_RETRY end
  end
  -- The turret and its ammo: the combat module's choice among what is held or can be made (nil: none can be).
  local function kit()
    local turret = arms.item_for(force, "ammo-turret", function(n) return e.get_item_count(n) end, e)
    if not turret then return nil end
    local proto = prototypes.item[turret].place_result
    local ctx = arms.turret_ctx(force, proto, {enemies = function() return threat.enemies(e.surface, force, e.position, threat.AT_TURRET) end})
    if not ctx then return nil end
    ctx.e, ctx.holder, ctx.recipe = e, e, true
    local ammo = arms.supply(ctx)
    return ammo and {turret = turret, proto = proto, ammo = ammo, start = AMMO_START}
  end
  -- Where turrets go and how many is combat/guards's to say; the spots are found and the trip made here.
  local with = kit()
  local answer = guards.next(rec, {by = "autopilot", kit = with, threatened = threatened})
  -- (What it counted as the robots' is left to them, whatever else comes of the answer.)
  for _, x in ipairs(answer.leave or {}) do jobs.robots_leave(rec, x.holder, x.lost) end
  local task = answer.under_way
  if not (task and task.by == rec.id and task.n) then return nil end
  local place, turret, proto, ammo = task.place, with.turret, with.proto, task.ammo or with.ammo
  -- The best quality of this turret lost here: what goes up again asks for it, from what is held (build_site.held_stack).
  local lost_quality
  for _, part in pairs(place.down and place.down.parts or {}) do
    if part.name == proto.name and (not lost_quality or prototypes.quality[part.quality].level > prototypes.quality[lost_quality].level) then
      lost_quality = part.quality
    end
  end
  -- Two turrets (`b` nil: one) with a few magazines each.
  local function turrets_at(a, b)
    local spots, at = {a, b}, {}
    for i, p in ipairs(spots) do at[i] = {turret, {position = p, back = lost_quality}} end
    -- (The magazines its own gun keeps are on top of what the turrets get: kit.total.)
    local rounds = defense.kit.total(rec, ammo, #spots * AMMO_START)
    local how, action, waiting, list = ap_place.stage(rec, w, {label = "turrets", places = at, extra = {{ammo, rounds}}, row = "try", as_stands = true, opts = {urgent = true}})
    if how == "wait" then
      if action then
        action.guard = place.key
      -- (Nothing to fetch, mine or smelt meanwhile and materials lack, or hand crafting is stopped: the pair waits for them.)
      elseif list and waiting and not crafts_queue.busy(rec) and (crafts_queue.held(rec) or next((handcraft.expand(e, list).raw))) then
        guards.short(rec, place, waiting)
      end
      return action, waiting
    end
    local steps = action
    guards.supplied(place)
    for _, p in ipairs(spots) do
      steps[#steps + 1] = {action = "insert", item = ammo, count = AMMO_START, upto = true, x = p.x, y = p.y, tag = "ammo"}
    end
    local lost = place.lost_at ~= nil or place.raid ~= nil
    local out = {kind = "steps", args = {steps = steps}, fix = "turrets", guard = place.key,
      describe = lost and "putting up turrets where biters attacked" or "putting up turrets toward the nest pollution is spreading to"}
    out[lost and "turrets" or "guard_turrets"] = #spots
    return out
  end
  local a, b, why, needs = turret_spot(e, proto, place.position, M.planned_tiles(s), rec, place.nest)
  if not a then return guards.no_room(rec, place, why, needs) end
  if task.n == 1 then b = nil end
  return turrets_at(a, b)
end

-- Gathered as for a build, or nil when it's all in the pack or being crafted.
local function fetch(rec, w, name, n, label)
  local action, _, busy = get_items(rec, w, {{name, n}}, label)
  return busy and action or nil
end

-- What to make for the turrets: what the upkeep can neither load nor craft from the pack (defense_upkeep's `short.make`), a batch at a
-- time (the upkeep loads it).
local function turret_ammo(rec, w)
  local short = rec.defense and rec.defense.low and rec.defense.short
  if short and short.make and defense.kit.spare(rec, short.make) < AMMO_BATCH then
    return fetch(rec, w, short.make, defense.kit.total(rec, short.make, AMMO_BATCH), "turret ammo")
  end
end

-- What the engineer's own gun lacks against the group to come (defense_expect's) while pollution nears a nest: rounds of any kind that hurt
-- it, those that need no steel first. After power, fuel, rebuilding and guard turrets (s.ammo_waits). A better kind than what does,
-- or more of it, is a comfort: the standing kit makes that from what is spare, never this before the labs' packs.
-- `carried`: only what the pack makes as it is, set aside for a build or not (survival, like the turrets' upkeep). That takes no trip, so it
-- is asked first, whatever else is to do.
local function gun_ammo(rec, w, carried)
  local s, e = state(rec), rec.entity
  local gun = e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index or 1]
  if not (gun and gun.valid_for_read and pollution.threatened(rec, locate.home(rec))) then return nil end
  if game.tick < (s.gun_crafting_till or 0) then return nil end
  if not carried and s.ammo_waits then return nil end
  local ap = gunproto.attack(gun.prototype)
  local cats, wave = arms.categories(ap), defense_expect.wave(rec, locate.home(rec))
  -- The magazines of `name` that kill it, within what is carried; nil: they can't hurt one of them (under half a point a shot).
  local function enough(name)
    local info, mult = threat.ammo(name), threat.shot_stats(e.force, ap, name).mult
    for _, foe in ipairs(wave.entries) do
      if threat.per_shot(info, foe.resist, mult) + threat.over_time(info, foe.resist, mult) < 0.5 then return nil end
    end
    local shots = threat.rounds_to_kill(wave.entries, info, mult) * threat.KILL_MARGIN
    return math.max(AMMO_BATCH, math.min(AMMO_RESERVE, math.ceil(shots / prototypes.item[name].magazine_size)))
  end
  local share = 0 -- (of what it takes, over all the kinds held)
  for _, a in ipairs(arms.ammo_list()) do
    local held = cats[a.category] and e.get_item_count(a.name) or 0
    local n = held > 0 and enough(a.name)
    if n then share = share + held / n end
  end
  if share >= 1 then return nil end
  local lacking = {}
  local function supply(simple)
    return arms.supply{e = e, holder = e, cats = cats, force = e.force, ap = ap, enemies = wave.entries, recipe = true, filter = function(n)
      if threat.blast(n) > 0 or lacking[n] or not enough(n) then return false end
      for item in pairs(simple and (ap_acquire.plan_crafts(e, {{n, e.get_item_count(n) + 1}})) or {}) do
        if not ap_acquire.ORE_OF[item] then return false end
      end
      return true
    end}
  end
  local name = supply(true)
  local more = name and math.ceil(enough(name) * (1 - share))
  if carried then
    local recipe = name and handcraft.enabled_for(e.force, name)
    local want = recipe and math.ceil(more / math.max(handcraft.makes(recipe, name), 1))
    -- (Made only once the chests are read: they may hold them.)
    local n = recipe and supply_job.look_over(rec) and math.min(want, crafts_queue.available(rec, recipe.name, "upkeep", want)) or 0
    if n > 0 and crafts_queue.order(rec, {recipe = recipe.name, count = n, by = "upkeep", quiet = true}) then
      s.gun_crafting_till = game.tick + math.ceil(n * recipe.energy * 60) + 60
    end
    return nil
  end
  if name then return fetch(rec, w, name, e.get_item_count(name) + more, "ammo for my gun") end
  -- (Steel: a furnace is set going and what comes out is collected when it's done, not stood at.)
  if game.tick < (s.gun_smelting_till or 0) or not supply_job.look_over(rec) then return nil end
  local steps, short
  repeat
    if name then lacking[name] = true end
    name = supply(false)
    local recipe = name and handcraft.enabled_for(e.force, name)
    if not recipe then return nil end
    more = math.ceil(enough(name) * (1 - share))
    steps, short = gather.plan(rec, recipe, math.ceil(more / math.max(handcraft.makes(recipe, name), 1)), true)
  until not short
  if not steps then return fetch(rec, w, name, e.get_item_count(name) + more, "ammo for my gun") end
  local first, smelting = {}, 0
  for _, step in ipairs(steps) do
    if step.smelted then smelting = math.max(smelting, step.smelted) elseif step.action ~= "craft" then first[#first + 1] = step end
  end
  if smelting == 0 then return {kind = "steps", args = {steps = steps}, describe = "ammo for my gun: making " .. name} end
  s.gun_smelting_till = game.tick + smelting
  return {kind = "steps", args = {steps = first, tolerant = true}, describe = "ammo for my gun: setting the plates smelting for " .. name}
end

local RADAR = "radar"
local function radar(rec, w)
  local s, e = state(rec), rec.entity
  local recipe = handcraft.enabled_for(e.force, RADAR)
  if not (recipe and recipe.enabled) or s.skipped.radar or (s.fails.radar or 0) >= MAX_FAILS then return nil end
  for _, entity in pairs(by_type.of(rec, "radar")) do
    if entity.valid then
      -- (One of the works like the rest, one from before it was too: a player's hand on it is known.)
      if s.works and not parts.bound(entity.unit_number) then parts.bind(rec.id, s.works, entity) end
      s.radar_spot = s.radar_spot or util.pos(entity.position)
      return nil
    end
  end
  if s.radar_spot and s.works and parts.removed_at(s.works, s.radar_spot) then return nil end
  local spot = s.radar_spot
  if not (spot and (ledger.stands_at(e.surface, e.force, RADAR, spot) or can_place(e.surface, e.force, RADAR, spot, NORTH))) then
    -- (The network's poles, nearest the middle first, are kept while it looks: a full base has a thousand, 81 spots each.)
    local at = s.radar_poles
    if not at then
      local standing = {}
      for _, entity in pairs(by_type.here(rec)) do if entity.valid then standing[#standing + 1] = entity end end
      local middle = geometry.middle(standing)
      if not middle then return nil end
      at = {}
      for i, pole in ipairs(cells.network_poles(e, middle)) do at[i] = pole.position end
    end
    local keep = claims.keep_out(rec)
    local reach = pole_facts.supply_of(POLE)
    local ring = {}
    for _, o in ipairs(offsets()) do
      if math.abs(o[1]) <= 4 and math.abs(o[2]) <= 4 then ring[#ring + 1] = o end
    end
    local looking
    spot, looking = ap_layout.look(rec, "radar", #at * #ring, function(i, asked)
      local c, o = at[math.ceil(i / #ring)], ring[(i - 1) % #ring + 1]
      local p = {x = math.floor(c.x) + o[1] + 0.5, y = math.floor(c.y) + o[2] + 0.5}
      local box = box_at(p, 1.5)
      if not (pole_rules.supplies(c, reach, box) and claims.free(keep, box)) then return nil end
      asked.n = asked.n + ap_layout.SPOT
      return can_place(e.surface, e.force, RADAR, p, NORTH) and p
    end)
    s.radar_poles = looking and at or nil
    if looking then return nil, "looking for a clear spot for a radar" end
    if not spot then
      s.skipped.radar = true
      ap_core.tell_once(rec, "radar", "There's no room for a radar by a power pole in the middle of the base.")
      return nil
    end
    s.radar_spot = spot
  end
  local how, steps, why = ap_place.stage(rec, w, {label = "radar", places = {{RADAR, {position = spot}}}, works = s.works, row = "try", as_stands = true})
  if how == "wait" then return steps, why end
  -- (A radar stands there that isn't the engineer's, a player's better one, say: it is the base's.)
  if #steps == 0 then return nil end
  return {kind = "steps", args = {steps = steps}, describe = "putting up a radar in the middle of the base", fix = "radar"}
end

local function scout(rec)
  -- A chunk is scouted at most SCOUT_TRIES times; trips go at most every SCOUT_EVERY ticks (unless the
  -- cloud is already held back at the edge), and are announced at most every SCOUT_TELL_EVERY. (Not at the
  -- top: this file is at Lua's limit of local names.)
  local SCOUT_TRIES, SCOUT_EVERY, SCOUT_TELL_EVERY = 2, 2 * 3600, 10 * 3600
  local s, e = state(rec), rec.entity
  local target = pollution.scout(rec, locate.home(rec))
  if not target then return nil end
  local urgent = rec.pollution and rec.pollution.edge_level == "reduce"
  if not urgent and s.scouted_at and game.tick < s.scouted_at + SCOUT_EVERY then return nil end
  s.scouted = s.scouted or {}
  local k = geometry.chunk_key(target)
  if (s.scouted[k] or 0) >= SCOUT_TRIES then return nil end
  s.scouted[k] = (s.scouted[k] or 0) + 1
  s.scouted_at = game.tick
  -- Stopping a chunk short of it reveals it.
  local d = util.distance(e.position, target)
  local stop = math.max(0, d - 32) / math.max(d, 1)
  local to = {x = e.position.x + (target.x - e.position.x) * stop, y = e.position.y + (target.y - e.position.y) * stop}
  if game.tick >= (s.scout_told_at or -SCOUT_TELL_EVERY) + SCOUT_TELL_EVERY then
    s.scout_told_at = game.tick
    tell(rec, "No enemy nest is known and the pollution is nearing the edge of the revealed map: scouting it.")
  end
  return {kind = "walk", args = {x = to.x, y = to.y}, describe = "scouting the edge of the map the pollution is spreading toward"}
end

function P.init(facade) M = facade end
P.turrets_first = turrets_first
P.defend = defend
P.turret_ammo = turret_ammo
P.gun_ammo = gun_ammo
P.radar = radar
P.scout = scout
return P
