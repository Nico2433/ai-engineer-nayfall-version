-- Defense, radar and scouting: gun turrets where biters destroyed something, the radar, and scouting toward the pollution cloud's edge.
--
-- Defense: where biters destroy something of ours near the base (or kill the engineer), two turrets go up (the
-- turret and its ammo by the combat module's choice, arms.lua). Before that, while pollution spreads toward a nest
-- (pollution.lua), turrets go up on that side. Keeping turrets loaded is the combat upkeep's (defense_upkeep.lua);
-- this only fetches what it says it lacks.
--
-- A radar once one can be made: in the middle of the base, by the power pole nearest the middle (outside
-- the power plant's growth and the goals' columns), so the map around the base keeps being revealed.
--
-- Scouting: with no nest known and the pollution cloud nearing the edge of the revealed map, walk to that
-- edge (the engineer reveals the map around it as it goes, `run`), so the cloud can grow once there's
-- nothing there, or the nest that is gets watched.

local pole_facts = require("scripts.knowledge.poles")
local research_own = require("scripts.production.research_own")
local util = require("scripts.core.util")
local ledger = require("scripts.production.parts")
local handcraft = require("scripts.core.handcraft")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local pollution = require("scripts.auto.pollution")
local arms = require("scripts.combat.arms")
local threat = require("scripts.combat.threat")
local defense_expect = require("scripts.combat.defense_expect")
local gather = require("scripts.job.craft_gather")
local crafts_queue = require("scripts.job.crafts")
local gunproto = require("scripts.core.gun_proto")
local ap_core = require("scripts.auto.autopilot_core")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_place = require("scripts.auto.autopilot_place")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_footprint = require("scripts.auto.autopilot_footprint")
local by_type = require("scripts.core.built")
local jobs = require("scripts.job.jobs")
local claims = require("scripts.production.claims")
local parts = require("scripts.production.parts")
local geometry = require("scripts.core.geometry")
local pole_rules = require("scripts.knowledge.poles")
local footprint = ap_footprint.footprint
local POLE = ap_core.POLE
local NORTH = ap_core.NORTH
local MAX_FAILS = ap_core.MAX_FAILS
local state = ap_core.state
local tell = ap_core.tell
local can_place = ap_layout.can_place
local offsets = ap_layout.offsets
local get_items = ap_acquire.get_items
local place_all = ap_place.place_all
local box_at = ap_claims.box_at
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

local TURRET_COVER, ATTACK_MEMORY = pollution.COVER, 60 * 60 * 60
-- New turrets go up as soon as they can, with this many magazines each; the upkeep fills them up afterwards.
local AMMO_START, AMMO_BATCH = 2, 10
-- The most magazines gathered for the engineer's own gun while pollution nears a nest.
local AMMO_RESERVE = 30
-- Turret spots for pollution that failed: left alone this long.
local GUARD_RETRY = 10 * 3600

-- control.lua calls this when biters destroy something of the player force.
function P.attacked(entity)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local s = rec.auto
    if s and rec.entity and rec.entity.valid and entity.force == rec.entity.force and entity.surface == rec.entity.surface
      and util.distance(entity.position, s.home or rec.entity.position) < 200 then
      s.attacks = s.attacks or {}
      if entity.type ~= "character" then s.lost_at = game.tick end
      -- (A turret lost is put back though another still covers the spot: as many as stood there are to stand again.)
      local want, at
      if entity.type == "ammo-turret" then
        want, at = 1, {x = entity.position.x, y = entity.position.y}
        for _, t in ipairs(arms.defenders(entity.surface, entity.force, at, TURRET_COVER)) do
          if t ~= entity then want = want + 1 end
        end
      end
      -- (Each engineer's own record: an attack already noted for one never skips the others.)
      local known
      for _, a in ipairs(s.attacks) do
        if util.distance(a.position, entity.position) < TURRET_COVER then
          a.tick, known = game.tick, a
          if want and want > (a.want or 1) then a.want, a.position = want, at end
          break
        end
      end
      local down = known
      if not known then
        down = {position = {x = entity.position.x, y = entity.position.y}, tick = game.tick, want = want}
        s.attacks[#s.attacks + 1] = down
        -- (Full: one that has its turrets goes first, else the newest, noted again at its next bite - a spot that waits isn't forgotten.)
        while #s.attacks > 10 do
          local drop = #s.attacks
          for i, a in ipairs(s.attacks) do
            if pollution.guarded(rec, a.position, a.want) then drop = i break end
          end
          table.remove(s.attacks, drop)
        end
      end
      -- (The turret itself, for the base's robots to put back: P.robots_turrets.)
      if want then
        local key = parts.tile_key(entity.position)
        down.down = down.down or {surface = entity.surface.name, parts = {}}
        down.down.parts[key] = {name = entity.name, type = entity.type, x = entity.position.x, y = entity.position.y, dir = entity.direction,
          quality = entity.quality.name, mine = (rec.built or {})[entity.unit_number] ~= nil}
        local robots = down.down.robots
        if robots then robots.since[key], robots.gave_up[key] = nil, nil end
      end
    end
  end
end

-- A construction robot built `entity` (events_build): a destroyed turret of the engineer's put back is its own again.
function P.robot_built(entity)
  if not (entity and entity.valid and entity.type == "ammo-turret") then return end
  local key = parts.tile_key(entity.position)
  for _, rec in pairs(storage.engineers or {}) do
    for _, a in ipairs(rec.auto and rec.auto.attacks or {}) do
      local part = a.down and a.down.surface == entity.surface.name and a.down.parts[key]
      if part and part.name == entity.name then
        part.unit = entity.unit_number
        if part.mine then by_type.add(rec, entity) end
      end
    end
  end
end

-- A player removed `ghost`: a destroyed turret of theirs isn't wanted there any more.
function P.ghost_taken(ghost)
  if not (ghost and ghost.valid and ghost.type == "entity-ghost") then return end
  local key = parts.tile_key(ghost.position)
  for _, rec in pairs(storage.engineers or {}) do
    local attacks = rec.auto and rec.auto.attacks or {}
    for i = #attacks, 1, -1 do
      local a = attacks[i]
      local part = a.down and a.down.surface == ghost.surface.name and a.down.parts[key]
      if part and part.name == ghost.ghost_name then
        a.down.parts[key], a.want = nil, (a.want or 1) - 1
        if a.want <= 0 then table.remove(attacks, i) end
      end
    end
  end
end

-- How many of the turrets that died at `a` (an attack) the base's robots see to: not back yet and left to them, or put back by them and
-- not loaded yet (the upkeep's).
function P.robots_turrets(rec, a)
  local down = a.down
  local surface = down and game.surfaces[down.surface]
  if not surface then return 0 end
  local lost, n, seen = {}, 0, {}
  for key, part in pairs(down.parts) do
    local turret = ledger.stands_at(surface, rec.entity.force, part.name, part) -- (or what a player or the robots made of it)
    if not turret then
      lost[#lost + 1] = {key, part}
    elseif part.mine and part.unit == turret.unit_number and not arms.can_fire(turret)
        and not jobs.under_attack(rec, turret.type, surface, turret.position, seen) then
      n = n + 1
    end
  end
  table.sort(lost, function(x, y) return x[1] < y[1] end)
  return n + table_size(jobs.robots_rebuild(rec, down, lost))
end

-- Two turret spots near `near` for the turret `proto`, off claimed ground and off the tiles in `planned` ("x,y": the ore lines'
-- parts not built yet; turrets may stand between them, so the engineer's own planned boxes aren't kept out of as a whole).
local function turret_spot(e, proto, near, planned, rec)
  local box = proto.selection_box
  local wide = math.ceil(box.right_bottom.x - box.left_top.x)
  local half, shift = wide / 2, (wide % 2) / 2
  local cx, cy = math.floor(near.x) + shift, math.floor(near.y) + shift
  local round = geometry.box_around(near, 12 + wide)
  local taken = rec and claims.round(claims.keep_out(rec, {without_plan = true}), round) or {}
  for _, box in ipairs(rec and claims.waiting(e.surface.name) or {}) do taken[#taken + 1] = box end
  local function free(p)
    if not claims.free(taken, geometry.box_around(p, half)) then return false end
    for x = math.floor(p.x - half), math.ceil(p.x + half) - 1 do
      for y = math.floor(p.y - half), math.ceil(p.y + half) - 1 do if planned[x .. "," .. y] then return false end end
    end
    return can_place(e.surface, e.force, proto.name, p, NORTH)
  end
  for _, o in ipairs(offsets()) do
    if math.abs(o[1]) <= 8 and math.abs(o[2]) <= 8 then
      local a, b = {x = cx + o[1], y = cy + o[2]}, {x = cx + o[1] + wide + 1, y = cy + o[2]}
      if free(a) and free(b) then return a, b end
    end
  end
end

-- A place that wants turrets has no ground for them: said once a place, which is left GUARD_RETRY before it is looked at again.
local function place_key(at) return math.floor(at.x) .. "," .. math.floor(at.y) end
local function no_room(rec, at)
  local s = state(rec)
  s.no_turret_room = s.no_turret_room or {}
  for k, till in pairs(s.no_turret_room) do if game.tick >= till then s.no_turret_room[k] = nil end end
  s.no_turret_room[place_key(at)] = game.tick + GUARD_RETRY
  ap_core.tell_once(rec, "turret_room:" .. place_key(at),
    "There's no room for turrets near " .. serpent.line(util.pos(at)) .. ": the ground there is taken or built on.")
end
local function no_room_at(s, at) return at ~= nil and game.tick < ((s.no_turret_room or {})[place_key(at)] or 0) end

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
  local s, e = state(rec), rec.entity
  local force = e.force
  local _, tech = no_turret(force)
  if not tech or (force.current_research and force.current_research.name == tech.name) then return end
  local threatened = pollution.threatened(rec, s.home or e.position)
  if not (threatened or (s.attacks and #s.attacks > 0)) then return end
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
  local threatened, p = pollution.threatened(rec, s.home or rec.entity.position)
  if not threatened or no_room_at(s, p.guards[1]) then return false end
  local none, tech = no_turret(rec.entity.force)
  if none then return tech ~= nil end
  return p.guards[1] ~= nil and not pollution.guarded(rec, p.guards[1])
end

local function defend(rec, w)
  local s, e = state(rec), rec.entity
  local force = e.force
  local threatened, p = pollution.threatened(rec, s.home or e.position)
  -- Turrets that keep failing to go up (biters still there, no room): give up on those spots for now.
  if (s.fails.turrets or 0) >= MAX_FAILS then
    s.attacks, s.fails.turrets = nil, nil
    if threatened then s.guard_retry = game.tick + GUARD_RETRY end
  end
  -- The turret and its ammo: the combat module's choice among what is held or can be made.
  local turret = arms.item_for(force, "ammo-turret", function(n) return e.get_item_count(n) end, e)
  if not turret then return nil end
  local proto = prototypes.item[turret].place_result
  local ctx = arms.turret_ctx(force, proto, {enemies = function() return threat.enemies(e.surface, force, e.position, threat.AT_TURRET) end})
  if not ctx then return nil end
  ctx.e, ctx.holder, ctx.recipe = e, e, true
  local ammo = arms.supply(ctx)
  if not ammo then return nil end
  -- Two turrets (`b` nil: one) with a few magazines each.
  local function turrets_at(a, b, describe, flag)
    local spots, places = {a, b}, {}
    for i, p in ipairs(spots) do places[i] = {turret, {position = p}} end
    local action, waiting, steps = place_all(rec, w, places, {{ammo, #spots * AMMO_START}}, "turrets", nil, {urgent = true})
    if not steps then return action, waiting end
    for _, p in ipairs(spots) do steps[#steps + 1] = {action = "insert", item = ammo, count = AMMO_START, x = p.x, y = p.y} end
    local out = {kind = "steps", args = {steps = steps}, describe = describe, fix = "turrets"}
    out[flag] = #spots
    return out
  end
  -- Turrets where we were attacked, the spot noted first before the others (newest first, one could wait for ever).
  local i = 1
  while i <= #(s.attacks or {}) do
    local a = s.attacks[i]
    -- (Turrets the base's robots see to count as on their way.)
    local theirs = P.robots_turrets(rec, a)
    local want = a.want and a.want - theirs
    if pollution.guarded(rec, a.position, a.want) or game.tick - a.tick > ATTACK_MEMORY then
      table.remove(s.attacks, i)
      i = i - 1
    elseif theirs > 0 and (want <= 0 or pollution.guarded(rec, a.position, want)) then -- (Waits for them.)
    elseif not ap_core.sally_holds(e.surface.index, force.index, a.position) then
      -- (Not where somebody goes to kill what bites: turrets only if it bites on after that, or nobody can.)
      local p, q = turret_spot(e, proto, a.position, M.planned_tiles(s), rec)
      if not p then
        no_room(rec, a.position)
        table.remove(s.attacks, i)
        i = i - 1
      else
        -- (One short of what stood here, some still standing: that one.)
        if (theirs > 0 and want == 1) or (want and want > 1 and pollution.guarded(rec, a.position, want - 1)) then q = nil end
        return turrets_at(p, q, "putting up turrets where biters attacked", "turrets")
      end
    end
    i = i + 1
  end
  -- Pollution nearing a nest: turrets by our buildings on that side, before any attack.
  for _, guard in ipairs(threatened and game.tick >= (s.guard_retry or 0) and p.guards or {}) do
    local a, b
    if not pollution.guarded(rec, guard) and not no_room_at(s, guard) then
      a, b = turret_spot(e, proto, guard, M.planned_tiles(s), rec)
      if not a then no_room(rec, guard) end
    end
    if a then return turrets_at(a, b, "putting up turrets toward the nest pollution is spreading to", "guard_turrets") end
  end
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
  if short and short.make and rec.entity.get_item_count(short.make) < AMMO_BATCH then return fetch(rec, w, short.make, AMMO_BATCH, "turret ammo") end
end

-- What the engineer's own gun lacks against the group to come (defense_expect's) while pollution nears a nest: rounds of any kind that hurt
-- it, those that need no steel first. After power, fuel, rebuilding and guard turrets (s.ammo_waits). A better kind than what does,
-- or more of it, is a comfort: the standing kit makes that from what is spare, never this before the labs' packs.
-- `carried`: only what the pack makes as it is, set aside for a build or not (survival, like the turrets' upkeep). That takes no trip, so it
-- is asked first, whatever else is to do.
local function gun_ammo(rec, w, carried)
  local s, e = state(rec), rec.entity
  local gun = e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index or 1]
  if not (gun and gun.valid_for_read and pollution.threatened(rec, s.home or e.position)) then return nil end
  if game.tick < (s.gun_crafting_till or 0) then return nil end
  if not carried and s.ammo_waits then return nil end
  local ap = gunproto.attack(gun.prototype)
  local cats, wave = arms.categories(ap), defense_expect.wave(rec, s.home or e.position)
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
    local n = recipe and math.min(want, crafts_queue.available(rec, recipe.name, "upkeep", want)) or 0
    if n > 0 and crafts_queue.order(rec, {recipe = recipe.name, count = n, by = "upkeep", quiet = true}) then
      s.gun_crafting_till = game.tick + math.ceil(n * recipe.energy * 60) + 60
    end
    return nil
  end
  if name then return fetch(rec, w, name, e.get_item_count(name) + more, "ammo for my gun") end
  -- (Steel: a furnace is set going and what comes out is collected when it's done, not stood at.)
  if game.tick < (s.gun_smelting_till or 0) then return nil end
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
      local sx, sy, n = 0, 0, 0
      for _, entity in pairs(by_type.here(rec)) do
        if entity.valid then sx, sy, n = sx + entity.position.x, sy + entity.position.y, n + 1 end
      end
      if n == 0 then return nil end
      at = {}
      for i, pole in ipairs(cells.network_poles(e, {x = sx / n, y = sy / n})) do at[i] = pole.position end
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
  local action, waiting, steps = place_all(rec, w, {{RADAR, {position = spot}}}, nil, "radar", s.works)
  if not steps then return action, waiting end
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
  local target = pollution.scout(rec, s.home or e.position)
  if not target then return nil end
  local urgent = rec.pollution and rec.pollution.edge_level == "reduce"
  if not urgent and s.scouted_at and game.tick < s.scouted_at + SCOUT_EVERY then return nil end
  s.scouted = s.scouted or {}
  local k = math.floor(target.x / 32) .. "," .. math.floor(target.y / 32)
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
