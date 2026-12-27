-- Pollution and the enemy: nests that soak up pollution send attacks, so keep-busy watches how near the pollution cloud (what the
-- map's pollution overlay shows) is to them. As it comes near one, gun turrets with ammo go up on that side first. While they stand
-- loaded and nothing is being lost, building goes on, cloud over the nest or not. What pollutes is held back (M.hold, asked by both
-- routes) only while a side it is at has fewer loaded turrets than it wants, or for a few minutes after buildings were lost: no new drills, boilers or
-- machines, and some of keep-busy's drills are asked to be held off until it is over (production/machine_off.lua, which has the last word).
-- The opening (ten iron furnaces, power, a lab) is never held back: without it there is nothing to guard with.
--
-- The cloud is measured, not predicted, so trees (and grass, water) soaking up pollution count by
-- themselves: a forest map runs more drills before it's held back. Sparse land (desert) spreads it
-- fastest, so there the buffer is a chunk wider.
local containers = require("scripts.core.containers")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local enemies = require("scripts.core.enemies")
local places = require("scripts.knowledge.guard_places")
local guards = require("scripts.combat.guards")
local by_type = require("scripts.core.built")
local machine_off = require("scripts.production.machine_off")
local index = require("scripts.production.index")
local arms = require("scripts.knowledge.arms")
local home_of = require("scripts.core.where").home
local on_nauvis = require("scripts.auto.autopilot_core").on_nauvis
local ore_under = require("scripts.auto.autopilot_survey").ore_under
local M = {}
local where = geometry.text

local CHUNK = 32
-- A chunk counts as polluted, as on the overlay, above this.
local POLLUTED = 1
-- Nests watched, within this far of home.
local NEST_RADIUS = 640
-- The cloud is at a nest from this many chunks off (steps between chunks: pollution spreads to the four
-- neighbors). Turrets and ammo go up PREPARE chunks before that.
local BUFFER, PREPARE = 2, 2
-- Trees per tile around home below which the land counts as sparse (desert): one chunk more buffer.
local TREE_RADIUS, SPARSE_TREES, TREE_RECOUNT = 160, 0.01, 10 * 3600
local CHECK_TICKS = 30 * 60
-- A hold lasts this long before drills are paused for it, and this long again before more are.
local PAUSE_WAIT = 2 * 3600
-- Buildings lost to enemies hold back what pollutes this long.
local LOST_FOR = 5 * 3600
-- How many drills one go pauses.
local PAUSED_AT_ONCE = 3
-- Drills kept running whatever the cloud does (the base can't do anything without plates).
local KEEP = {["iron-ore"] = 2, ["copper-ore"] = 1}
-- A coal mine drill whose chest holds this much is spare.
local FULL_CHEST = 200
-- Turret spots go this far from our building toward the nest.
local GUARD_AHEAD = 10
-- With no nest known: the revealed map's edge is scouted at once from this many chunks off (polluted chunks checked
-- at most MAX_EDGE_CHUNKS a reading).
local EDGE_BUFFER, MAX_EDGE_CHUNKS = 2, 400
-- ...and at most MAX_WALK chunks of the surface looked at a reading: a bigger map is gone round over several (`p.walk`).
M.MAX_WALK = 2000

local function chunk_of(p) return math.floor(p.x / CHUNK), math.floor(p.y / CHUNK) end
local function chunk_center(cx, cy) return {x = cx * CHUNK + CHUNK / 2, y = cy * CHUNK + CHUNK / 2} end

-- From how many chunks off the cloud is at a nest now: wider on sparse land and before turrets are researched.
local function buffer(p, force)
  return BUFFER + (p.sparse and 1 or 0) + (arms.available(force, "ammo-turret", function() return 0 end) and 0 or 1)
end

-- Where the engineer's buildings here stand, poles left out: read once for all the nests of a reading.
local function built_spots(rec)
  local skipped, out = {by_type.of(rec, "electric-pole")}, {}
  -- (Nor what defends: guard_places.DEFENCES says why.)
  for _, t in ipairs(places.DEFENCES) do skipped[#skipped + 1] = by_type.of(rec, t) end
  local function skip(unit)
    for _, set in ipairs(skipped) do
      if set[unit] then return true end
    end
  end
  for unit, entity in pairs(by_type.here(rec)) do
    if not skip(unit) and entity.valid then
      local at = entity.position
      out[#out + 1] = {x = at.x, y = at.y, unit = unit}
    end
  end
  return out
end

-- The one of `spots` nearest `to` (where biters coming for the cloud would hit first), and how far.
local function nearest_spot(spots, to)
  local best, best_d
  -- (Squared, in place: every building of a base against every threat, and a call for each was a long tick.)
  local x, y = to.x, to.y
  for _, spot in ipairs(spots) do
    local dx, dy = spot.x - x, spot.y - y
    local d = dx * dx + dy * dy
    if not best_d or d < best_d or (d == best_d and spot.unit < best.unit) then best, best_d = spot, d end
  end
  return best, best_d and math.sqrt(best_d)
end

-- Whether a chunk is on the revealed map. A headless server keeps no map chart (nothing is ever charted
-- there), so when even home's chunk isn't, land generated so far counts as revealed instead.
local function revealer(force, surface, home)
  local hx, hy = chunk_of(home)
  if force.is_chunk_charted(surface, {hx, hy}) then
    return function(cx, cy) return force.is_chunk_charted(surface, {cx, cy}) end
  end
  return function(cx, cy) return surface.is_chunk_generated({cx, cy}) end
end

-- Whether no nest can ever be here: the surface's map generation places no spawner (enemy bases off, or none belongs to this planet)
-- and none stands.
local function nestless(surface, force)
  local gen = surface.map_gen_settings
  for _, proto in pairs(prototypes.get_entity_filtered{{filter = "type", type = "unit-spawner"}}) do
    local auto = proto.autoplace_specification
    if auto then
      local control = auto.control and gen.autoplace_controls[auto.control]
      -- (A spawner placed without a control of its own counts as placed.)
      if not auto.control or (control and control.size > 0) or (not control and gen.default_enable_all_autoplace_controls) then return false end
    end
  end
  local hostile = enemies.forces(force)
  return #hostile == 0 or surface.count_entities_filtered{type = "unit-spawner", force = hostile, limit = 1} == 0
end

-- Measure: per chunk of nests, how many chunk steps away the nearest polluted chunk is.
local function measure(rec, home, last)
  local e = rec.entity
  local surface = e.surface
  local p = {next = game.tick + CHECK_TICKS, surface = surface.index}
  -- The map setting turns the whole watch off, as if the map had no pollution (paused drills restart).
  if not (game.map_settings.pollution.enabled and surface.pollutant_type) or surface.peaceful_mode
    or not settings.global["ai-engineer-respect-pollution"].value then
    p.off = true
    places.cloud(e.surface_index, e.force.index, rec.id, {}, {})
    return p
  end
  if last and last.trees_at and game.tick - last.trees_at < TREE_RECOUNT then
    p.trees, p.trees_at = last.trees, last.trees_at
  else
    local n = surface.count_entities_filtered{type = "tree", position = home, radius = TREE_RADIUS}
    p.trees, p.trees_at = n / (math.pi * TREE_RADIUS * TREE_RADIUS), game.tick
  end
  p.sparse = p.trees < SPARSE_TREES
  p.reduce_at = buffer(p, e.force)
  p.prepare_at = p.reduce_at + PREPARE
  -- Only nests on the revealed map (what a player could know of).
  local nests = {}
  local revealed = revealer(e.force, surface, home)
  local evolution = game.forces.enemy.get_evolution_factor(surface)
  for _, nest in ipairs(enemies.near(surface, e.force, home, NEST_RADIUS, {"unit-spawner"})) do
    local cx, cy = chunk_of(nest.position)
    local k = cx .. "," .. cy
    if revealed(cx, cy) then
      local chunk = nests[k] or {cx = cx, cy = cy, position = nest.position, key = k, sends = 0}
      nests[k] = chunk
      -- (What the chunk's nests keep out between them, and the strongest of what they send: the raid to expect.)
      chunk.sends = chunk.sends + enemies.sends(nest.prototype)
      local unit = enemies.spawned(nest.prototype, evolution)
      local health = unit and unit.get_max_health()
      if health and (not chunk.health or health > chunk.health) then chunk.unit, chunk.health = unit.name, health end
    end
  end
  -- In chunk-key order: ties (nearest nest, equal gaps) must not depend on pairs order.
  local ordered = {}
  for _, nest in pairs(nests) do ordered[#ordered + 1] = nest end
  table.sort(ordered, function(a, b) if a.cx ~= b.cx then return a.cx < b.cx end return a.cy < b.cy end)
  if #ordered == 0 and nestless(surface, e.force) then
    p.off = true
    places.cloud(e.surface_index, e.force.index, rec.id, {}, {})
    return p
  end
  local seen = {}
  local function amount(cx, cy)
    local k = cx .. "," .. cy
    if seen[k] == nil then seen[k] = surface.get_pollution(chunk_center(cx, cy)) end
    return seen[k]
  end
  p.threats = {}
  for _, nest in ipairs(ordered) do
    p.nests = (p.nests or 0) + 1
    local d_home = util.distance(nest.position, home)
    if not p.nearest_d or d_home < p.nearest_d then p.nearest, p.nearest_d = nest.position, d_home end
    -- Rings of chunks around the nest's, nearest first.
    for d = 0, p.prepare_at do
      local hit = false
      for dx = -d, d do
        local r = d - math.abs(dx)
        if amount(nest.cx + dx, nest.cy + r) > POLLUTED or (r > 0 and amount(nest.cx + dx, nest.cy - r) > POLLUTED) then
          hit = true
          break
        end
      end
      if hit then
        p.threats[#p.threats + 1] = {position = nest.position, gap = d, cx = nest.cx, cy = nest.cy, sends = nest.sends, unit = nest.unit}
        if not p.gap or d < p.gap then p.gap, p.nest = d, nest.position end
        break
      end
    end
  end
  table.sort(p.threats, function(a, b)
    if a.gap ~= b.gap then return a.gap < b.gap end
    if a.cx ~= b.cx then return a.cx < b.cx end
    return a.cy < b.cy
  end)
  -- No nest on the revealed map: unrevealed land may hide one, so the engineer scouts the edge nearest the
  -- cloud (p.scout) from prepare_at chunks off, revealing more and looking for nests again; within EDGE_BUFFER at once.
  if not p.nests then
    -- (Where the last reading stopped in the surface's regions, and what the round going on has found so far; `done`: the last
    -- whole round's.)
    local was = last and last.walk or {at = 0}
    local walk = {at = was.at, gap = was.gap, scout = was.scout, done = was.done}
    local regions, side = index.regions(surface), index.REGION
    local checked, looked = 0, 0
    local function look(x, y)
      if not (revealed(x, y) and amount(x, y) > POLLUTED) then return end
      checked = checked + 1
      for d = 0, p.prepare_at do
        local found
        for dx = -d, d do
          local r = d - math.abs(dx)
          for _, dy in ipairs(r > 0 and {r, -r} or {0}) do
            if not found and not revealed(x + dx, y + dy) then found = {x + dx, y + dy} end
          end
        end
        if found then
          if not walk.gap or d < walk.gap then walk.gap, walk.scout = d, chunk_center(found[1], found[2]) end
          return
        end
      end
    end
    while regions[walk.at + 1] and checked < MAX_EDGE_CHUNKS and looked < M.MAX_WALK do
      local x0, y0 = regions[walk.at + 1] * side, regions[walk.at + 2] * side
      for x = x0, x0 + side - 1 do
        for y = y0, y0 + side - 1 do look(x, y) end
      end
      walk.at, looked = walk.at + 3, looked + side * side
    end
    if not regions[walk.at + 1] then walk.done, walk.at, walk.gap, walk.scout = {gap = walk.gap, scout = walk.scout}, 0, nil, nil end
    p.walk = walk
    -- (The nearer of the last round's and this one's.)
    p.edge_gap, p.scout = walk.done and walk.done.gap, walk.done and walk.done.scout
    if walk.gap and (not p.edge_gap or walk.gap < p.edge_gap) then p.edge_gap, p.scout = walk.gap, walk.scout end
    if p.edge_gap then p.edge_level = p.edge_gap <= EDGE_BUFFER and "reduce" or "scout" end
  end
  -- Closing in: a chunk nearer than last time counts one chunk nearer still (the cloud spreads fast here).
  p.closing = last and last.gap and p.gap and p.gap < last.gap or false
  local gap = p.gap and (p.closing and p.gap - 1 or p.gap)
  if not p.gap then p.level = "clear"
  elseif p.gap == 0 then p.level = "reached"
  elseif gap <= p.reduce_at then p.level = "reduce"
  else p.level = "prepare" end
  -- Where turrets go: by the engineer's building nearest each threatened nest, toward it (one spot per building).
  local toward = {}
  local used, spots = {}, p.threats[1] and built_spots(rec)
  for _, t in ipairs(p.threats) do
    if #toward == 4 then break end
    local b, d = nearest_spot(spots, t.position)
    if b and d >= 1 and not used[b.unit] then
      used[b.unit] = true
      local ahead = math.max(0, math.min(GUARD_AHEAD, d - util.NEST_CLEARANCE - 4))
      local dx, dy = (t.position.x - b.x) / d, (t.position.y - b.y) / d
      -- (`near`: the cloud is at that nest, not just on its way.)
      toward[#toward + 1] = {x = b.x + dx * ahead, y = b.y + dy * ahead, near = (p.closing and t.gap - 1 or t.gap) <= p.reduce_at}
    end
  end
  places.cloud(e.surface_index, e.force.index, rec.id, toward, p.threats)
  return p
end

-- The latest measurement of the surface it is on (taken again every 30 seconds, one engineer's a tick).
function M.status(rec, home)
  local p = rec.pollution
  if p and p.surface ~= rec.entity.surface_index then p = nil end -- (another planet's says nothing of this one)
  if p and (game.tick < p.next or storage.pollution_read == game.tick) then return p end
  p = measure(rec, home, p)
  rec.pollution, storage.pollution_read = p, game.tick
  return p
end

-- Whether keep-busy should prepare for attacks (turrets, ammo, turret research) now.
function M.threatened(rec, home)
  local p = M.status(rec, home)
  return not p.off and p.level ~= "clear", p
end

-- Why nothing that pollutes is built now, or nil when it may be (see the top). Looked at once a reading, a loss at once.
function M.hold(rec, home)
  local s = rec.auto
  if not (s and s.opened) or not on_nauvis(rec) then return nil end
  local p = M.status(rec, home)
  if p.off or not (p.level == "reduce" or p.level == "reached") then return nil end
  if s.lost_at and game.tick - s.lost_at < LOST_FOR then return "enemies destroyed buildings here minutes ago" end
  if p.bare == nil then
    p.bare = false
    for _, guard in ipairs(places.spots(rec.entity.surface_index, rec.entity.force.index)) do
      if guard.near and not guards.covered(rec, guard.place) then
        p.bare = (guard.place.here_fire > 0 and "too few loaded turrets stand at " or "no loaded turret stands at ") .. where(guard) .. ", toward the nest the pollution is at"
        break
      end
    end
  end
  return p.bare or nil
end

-- Whether what `item` puts up pollutes this surface.
local function pollutes(surface, item)
  local proto, kind = prototypes.item[item].place_result, surface.pollutant_type
  if not (proto and kind) then return false end
  for _, source in ipairs({"electric_energy_source_prototype", "burner_prototype", "fluid_energy_source_prototype", "heat_energy_source_prototype",
    "void_energy_source_prototype"}) do
    local from = proto[source]
    if from and (from.emissions_per_joule[kind.name] or 0) > 0 and (proto.get_max_energy_usage() or 0) > 0 then return true end
  end
  return (proto.emissions_per_second[kind.name] or 0) > 0
end

-- Why keep-busy's job `action` waits, or nil: it puts up something that pollutes while that is held back.
function M.held(rec, action)
  local why = M.hold(rec, home_of(rec))
  for _, step in ipairs(why and action.args and (action.args.steps or {action.args}) or {}) do
    if step.item and (step.action or action.kind) == "place" and pollutes(rec.entity.surface, step.item) then return M.HOLDING .. why end
  end
end
M.HOLDING = "holding back new drills and machines: "

-- Where to scout (the unrevealed chunk nearest the cloud) while the cloud nears the revealed map's edge
-- with no nest known, or nil.
function M.scout(rec, home)
  local p = M.status(rec, home)
  return not p.off and p.scout or nil
end

-- The engineer's drills worth holding off, best first: stone, coal mines with full chests, then iron
-- and copper nearest the nest, keeping KEEP of each running.
local function candidates(rec, toward)
  local running, list = {}, {}
  for _, entity in pairs(by_type.of(rec, "mining-drill")) do
    if entity.valid and not entity.disabled_by_script then
      local ore = ore_under(entity)
      local rank
      if ore == "stone" then rank = 0
      elseif ore == "iron-ore" or ore == "copper-ore" then rank = 2
      elseif ore == "coal" and entity.name ~= "burner-mining-drill" then
        local target = util.drill_target(entity)
        if target and containers.is_chest(target.type) and util.held(target, "coal") >= FULL_CHEST then rank = 1 end
      end
      if ore then running[ore] = (running[ore] or 0) + 1 end
      if rank then list[#list + 1] = {entity = entity, ore = ore, rank = rank, d = util.distance(entity.position, toward)} end
    end
  end
  table.sort(list, function(a, b)
    if a.rank ~= b.rank then return a.rank < b.rank end
    return a.d < b.d
  end)
  local out = {}
  for _, c in ipairs(list) do
    if (running[c.ore] or 0) > (KEEP[c.ore] or 0) then
      out[#out + 1] = c
      running[c.ore] = running[c.ore] - 1
    end
  end
  return out
end

-- The reason to hold drills off is over here.
local function release(rec, tell)
  local n = machine_off.free_all(rec.id, "pollution")
  if n > 0 and tell then tell("Restarted the " .. n .. " drill" .. (n == 1 and "" or "s") .. " paused for pollution.") end
end

-- Each keep-busy decision: says how the cloud stands, asks for drills to be held off while what pollutes is held back, and says when it
-- no longer is. `tell` reports to the owner.
function M.manage(rec, home, tell)
  local p = M.status(rec, home)
  local c = rec.pollution_control or {changed = 0}
  rec.pollution_control = c
  local why = M.hold(rec, home)
  if p.off or not why then
    release(rec, c.told and tell)
    c.since, c.told = nil, nil
  end
  if p.off then return end
  -- (Once a nest: the cloud's edge comes and goes.)
  c.said = c.said or {}
  local news = p.nest and (p.level == "reached" and "reached " or "near ") .. where(p.nest)
  if news and not c.said[news] then
    c.said[news] = true
    if p.level == "reached" then
      tell("Pollution has reached the enemy nest at " .. where(p.nest) .. ": attacks will come from that side.")
    else
      local turret = arms.available(rec.entity.force, "ammo-turret", function() return 0 end)
      tell("Pollution is spreading toward the enemy nest at " .. where(p.nest) .. " (" .. p.gap .. " chunks away)" ..
        (turret and ": getting turrets and ammo ready on that side." or "."))
    end
  end
  if not why then return end
  c.since = c.since or game.tick
  if game.tick - math.max(c.since, c.changed) < PAUSE_WAIT then return end
  local paused, theirs, names = {}, 0, {}
  for _, cand in ipairs(candidates(rec, p.nest)) do
    if #paused >= PAUSED_AT_ONCE then break end
    local held, asked = machine_off.hold(rec.id, cand.entity, "pollution")
    if held then
      paused[#paused + 1] = cand.ore
    elseif asked then
      theirs = theirs + 1
      local name = asked == true and "without a goal" or asked.id .. " " .. asked.item
      if not names[name] then names[name], names[#names + 1] = true, name end
    end
  end
  c.changed = game.tick
  -- (Said the first time for this nest, and the restart then too: it may come and go for hours. `summary` always says it.)
  local pause_news = "paused " .. where(p.nest)
  if #paused > 0 and not c.said[pause_news] then
    c.said[pause_news], c.told = true, true
    tell("Pollution is at the enemy nest at " .. where(p.nest) .. " and " .. why .. ": paused " .. #paused .. " drill" .. (#paused == 1 and "" or "s")
      .. " (" .. table.concat(paused, ", ") .. "). They stay built and start again once that side is safe.")
  end
  -- (What a player asked for is theirs to stop.)
  local left_news = "left on " .. where(p.nest)
  if theirs > 0 and not c.said[left_news] then
    c.said[left_news] = true
    tell("Pollution is at the enemy nest at " .. where(p.nest) .. " and " .. why .. ". I left " .. theirs .. " drill" .. (theirs == 1 and "" or "s")
      .. " you asked for running (" .. table.concat(names, ", ") .. "): loaded turrets on that side would keep them safe.")
  end
end

-- For observe: how close the cloud is to nests, in words; nil with no nests near or pollution off.
function M.summary(rec, home)
  local p = M.status(rec, home)
  if p.off then return nil end
  if not p.nests then
    if not p.edge_gap then return nil end
    return {status = p.edge_level == "reduce"
      and "no nest known, but the cloud is at the edge of the revealed map: scouting beyond it"
      or "no nest known: scouting the edge of the revealed map the cloud is spreading toward", chunks_from_edge = p.edge_gap}
  end
  -- Before turrets are researched there's nothing to build yet: small models chased research in circles.
  local force = rec.entity.force
  local turret = arms.available(force, "ammo-turret", function() return 0 end)
  local tech = not turret and arms.turret_research(force)
  local words = {
    clear = "clear: the cloud is more than " .. p.prepare_at .. " chunks from every nest",
    prepare = turret and "spreading toward a nest: get turrets and ammo ready on that side"
      or "spreading toward a nest, but not close yet: nothing to do about it now" ..
        (tech and " (turrets come with the " .. tech .. " research, once labs run)" or ""),
    reduce = "at a nest: attacks may come",
    reached = "reached a nest: attacks are coming",
  }
  if p.level == "reduce" or p.level == "reached" then
    local why = M.hold(rec, home)
    words[p.level] = words[p.level] .. "; " .. (why and (M.HOLDING .. why) or "autopilot builds on")
  end
  local paused = machine_off.paused(rec.id)
  -- (Observe results are resent with every request: the details only when they matter.)
  if p.level == "clear" then return {status = words.clear, paused_drills = paused} end
  return {status = words[p.level], chunks_from_nest = p.gap, nest = p.nest and util.pos(p.nest),
    nests_watched = p.nests, land = p.sparse and "sparse trees: spreads fast" or nil,
    paused_drills = paused}
end

return M
