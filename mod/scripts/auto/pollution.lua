-- Pollution and the enemy: nests that soak up pollution send attacks, so keep-busy keeps the pollution
-- cloud (what the map's pollution overlay shows) a few chunks away from them. As the cloud comes near a
-- nest it gets gun turrets and ammo ready on that side first; once it's too close it pauses the
-- engineer's drills (disabled_by_script: they stay built, just switched off) and builds nothing new that
-- pollutes, then starts them again one at a time after the cloud has pulled back.
--
-- The cloud is measured, not predicted, so trees (and grass, water) soaking up pollution count by
-- themselves: a forest map runs more drills before it's held back. Sparse land (desert) spreads it
-- fastest, so there the buffer is a chunk wider.
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local geometry = require("scripts.core.geometry")
local enemies = require("scripts.core.enemies")
local by_type = require("scripts.core.built")
local by_planet = require("scripts.crew.by_planet")
local index = require("scripts.production.index")
local ore_under = require("scripts.auto.autopilot_survey").ore_under
local M = {}

local CHUNK = 32
-- A chunk counts as polluted, as on the overlay, above this.
local POLLUTED = 1
-- Nests watched, within this far of home.
local NEST_RADIUS = 640
-- Chunks kept clear between the cloud and a nest (steps between chunks: pollution spreads to the four
-- neighbors). Turrets and ammo go up PREPARE chunks before that.
local BUFFER, PREPARE = 2, 2
-- Trees per tile around home below which the land counts as sparse (desert): one chunk more buffer.
local TREE_RADIUS, SPARSE_TREES, TREE_RECOUNT = 160, 0.01, 10 * 3600
local CHECK_TICKS = 30 * 60
-- Pollution takes minutes to settle: wait this long before pausing more (unless the cloud still comes
-- closer), stay clear this long before restarting, then restart one machine per RESUME_STEP.
local PAUSE_WAIT, RESUME_WAIT, RESUME_STEP = 2 * 3600, 5 * 3600, 3 * 3600
-- Drills kept running whatever the cloud does (the base can't do anything without plates).
local KEEP = {["iron-ore"] = 2, ["copper-ore"] = 1}
-- A coal mine drill whose chest holds this much is spare.
local FULL_CHEST = 200
local TURRET = "gun-turret"
-- Turret spots go this far from our building toward the nest.
local GUARD_AHEAD = 10
-- With no nest known: the cloud is kept this many chunks inside the revealed map (polluted chunks checked
-- at most MAX_EDGE_CHUNKS a reading).
local EDGE_BUFFER, MAX_EDGE_CHUNKS = 2, 400
-- ...and at most MAX_WALK chunks of the surface looked at a reading: a bigger map is gone round over several (`p.walk`).
M.MAX_WALK = 2000

local function chunk_of(p) return math.floor(p.x / CHUNK), math.floor(p.y / CHUNK) end
local function chunk_center(cx, cy) return {x = cx * CHUNK + CHUNK / 2, y = cy * CHUNK + CHUNK / 2} end

-- How many chunks the cloud is kept from nests now: wider on sparse land and before turrets are researched.
local function buffer(p, force)
  local recipe = handcraft.enabled_for(force, TURRET)
  return BUFFER + (p.sparse and 1 or 0) + ((recipe and recipe.enabled) and 0 or 1)
end

-- Where the engineer's buildings here stand, poles left out: read once for all the nests of a reading.
local function built_spots(rec)
  local poles, out = by_type.of(rec, "electric-pole"), {}
  for unit, entity in pairs(by_type.here(rec)) do
    if not poles[unit] and entity.valid then
      local at = entity.position
      out[#out + 1] = {x = at.x, y = at.y, unit = unit}
    end
  end
  return out
end

-- The one of `spots` nearest `to` (where biters coming for the cloud would hit first), and how far.
local function nearest_spot(spots, to)
  local best, best_d
  for _, spot in ipairs(spots) do
    local d = util.distance(spot, to)
    if not best_d or d < best_d or (d == best_d and spot.unit < best.unit) then best, best_d = spot, d end
  end
  return best, best_d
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
local function nestless(surface)
  local gen = surface.map_gen_settings
  for _, proto in pairs(prototypes.get_entity_filtered{{filter = "type", type = "unit-spawner"}}) do
    local auto = proto.autoplace_specification
    if auto then
      local control = auto.control and gen.autoplace_controls[auto.control]
      -- (A spawner placed without a control of its own counts as placed.)
      if not auto.control or (control and control.size > 0) or (not control and gen.default_enable_all_autoplace_controls) then return false end
    end
  end
  return surface.count_entities_filtered{type = "unit-spawner", limit = 1} == 0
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
  for _, nest in ipairs(enemies.near(surface, e.force, home, NEST_RADIUS, {"unit-spawner"})) do
    local cx, cy = chunk_of(nest.position)
    local k = cx .. "," .. cy
    if revealed(cx, cy) then nests[k] = nests[k] or {cx = cx, cy = cy, position = nest.position, key = k} end
  end
  -- In chunk-key order: ties (nearest nest, equal gaps) must not depend on pairs order.
  local ordered = {}
  for _, nest in pairs(nests) do ordered[#ordered + 1] = nest end
  table.sort(ordered, function(a, b) if a.cx ~= b.cx then return a.cx < b.cx end return a.cy < b.cy end)
  if #ordered == 0 and nestless(surface) then
    p.off = true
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
        p.threats[#p.threats + 1] = {position = nest.position, gap = d, cx = nest.cx, cy = nest.cy}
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
  -- No nest on the revealed map: unrevealed land may hide one, so the cloud stays inside what's revealed,
  -- EDGE_BUFFER chunks from its edge. Before that (prepare_at chunks), the engineer scouts the edge nearest
  -- the cloud (p.scout), revealing more and looking for nests again.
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
  p.guards = {}
  local used, spots = {}, p.threats[1] and built_spots(rec)
  for _, t in ipairs(p.threats) do
    if #p.guards == 4 then break end
    local b, d = nearest_spot(spots, t.position)
    if b and d >= 1 and not used[b.unit] then
      used[b.unit] = true
      local ahead = math.max(0, math.min(GUARD_AHEAD, d - util.NEST_CLEARANCE - 4))
      local dx, dy = (t.position.x - b.x) / d, (t.position.y - b.y) / d
      p.guards[#p.guards + 1] = {x = b.x + dx * ahead, y = b.y + dy * ahead}
    end
  end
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

-- Whether keep-busy holds back on new polluting buildings: the cloud is too close, or machines are still paused.
function M.limited(rec, home)
  local p = M.status(rec, home)
  local c = rec.pollution_control
  return (not p.off and (p.level == "reduce" or p.level == "reached" or p.edge_level == "reduce")) or (c ~= nil and next(c.paused) ~= nil)
end

-- Where to scout (the unrevealed chunk nearest the cloud) while the cloud nears the revealed map's edge
-- with no nest known, or nil.
function M.scout(rec, home)
  local p = M.status(rec, home)
  return not p.off and p.scout or nil
end

-- (By script: a drill has no switch of its own, and taking it down or cutting its power would stop its neighbours or lose its place. Its
-- status in the game says why it is off.)
local function pause(entity, why)
  entity.disabled_by_script = true
  entity.custom_status = {diode = defines.entity_status_diode.yellow, label = why}
end

local function unpause(entity)
  if not entity.valid then return end
  entity.disabled_by_script = false
  entity.custom_status = nil
end

-- The engineer's drills that can be paused, best first: stone, coal mines with full chests, then iron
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
        if target and target.type == "container" and target.get_item_count("coal") >= FULL_CHEST then rank = 1 end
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

local where = geometry.text

-- Each keep-busy decision: pause or restart drills by how close the cloud is. `tell` reports to the owner.
function M.manage(rec, home, tell)
  local p = M.status(rec, home)
  local c = rec.pollution_control or {paused = {}, changed = 0}
  rec.pollution_control = c
  for unit, entity in pairs(c.paused) do
    if not entity.valid then c.paused[unit] = nil end
  end
  if p.off then
    if next(c.paused) then M.release(rec, tell, true) end
    return
  end
  if p.level ~= c.told then
    c.told = p.level
    if p.level == "prepare" then
      local recipe = rec.entity.force.recipes["gun-turret"]
      tell("Pollution is spreading toward the enemy nest at " .. where(p.nest) .. " (" .. p.gap .. " chunks away)" ..
        ((recipe and recipe.enabled) and ": getting gun turrets and ammo ready on that side." or "."))
    elseif p.level == "reached" then
      tell("Pollution has reached the enemy nest at " .. where(p.nest) .. ": attacks will come. Pausing drills and putting up turrets.")
    end
  end
  if p.level == "reduce" or p.level == "reached" then
    c.clear_since = nil
    -- After a pause, wait for the cloud to settle, unless it still comes closer.
    if game.tick - c.changed < PAUSE_WAIT and not (c.gap and p.gap < c.gap) then return end
    local n = p.level == "reached" and 6 or 3
    local paused = {}
    for _, cand in ipairs(candidates(rec, p.nest)) do
      if #paused >= n then break end
      pause(cand.entity, "Paused by the AI engineer: pollution is near an enemy nest")
      c.paused[cand.entity.unit_number] = cand.entity
      paused[#paused + 1] = cand.ore
    end
    c.changed, c.gap = game.tick, p.gap
    if #paused > 0 then
      tell("Pollution is " .. p.gap .. " chunk" .. (p.gap == 1 and "" or "s") .. " from the enemy nest at " .. where(p.nest)
        .. ": paused " .. #paused .. " drill" .. (#paused == 1 and "" or "s") .. " (" .. table.concat(paused, ", ")
        .. "). They stay built and start again once it pulls back.")
    elseif not c.exhausted then
      tell("Pollution is still close to the enemy nest at " .. where(p.nest) .. ", and none of my other drills can stop without"
        .. " stopping the base: the rest of it comes from boilers, coal and your buildings.")
    end
    c.exhausted = #paused == 0
  elseif p.level == "clear" and next(c.paused) then
    c.clear_since = c.clear_since or game.tick
    if game.tick - c.clear_since < RESUME_WAIT or game.tick - c.changed < RESUME_STEP then return end
    -- The paused drill furthest from the nests starts first.
    local best, best_d
    for unit, entity in pairs(c.paused) do
      local d = p.nearest and util.distance(entity.position, p.nearest) or 0
      if not best_d or d > best_d or (d == best_d and unit < best) then best, best_d = unit, d end
    end
    unpause(c.paused[best])
    c.paused[best] = nil
    c.changed, c.gap, c.exhausted = game.tick, nil, nil
    local left = table_size(c.paused)
    tell("Pollution has pulled back from the nests: restarted a paused drill" .. (left > 0 and (", " .. left .. " still paused") or "") .. ".")
  else
    c.clear_since = nil
  end
end

-- Keep-busy turned off: every paused drill starts again, on the planets it left too (nothing would restart them otherwise). With `here`
-- only this planet's (nothing here threatens any more).
function M.release(rec, tell, here)
  local n = 0
  for _, at in ipairs(here and {rec} or by_planet.everywhere(rec, "pollution_control")) do
    local paused = at.pollution_control and at.pollution_control.paused or {}
    if next(paused) then at.pollution_control = nil end
    for _, entity in pairs(paused) do
      if entity.valid then unpause(entity); n = n + 1 end
    end
  end
  if n > 0 and tell then tell("Restarted the " .. n .. " drill" .. (n == 1 and "" or "s") .. " paused for pollution.") end
end

-- An engineer removed: the drills it paused start again.
function M.forget_engineer(rec) M.release(rec) end

-- For observe: how close the cloud is to nests, in words; nil with no nests near or pollution off.
function M.summary(rec, home)
  local p = M.status(rec, home)
  if p.off then return nil end
  if not p.nests then
    if not p.edge_gap then return nil end
    return {status = p.edge_level == "reduce"
      and "no nest known, but the cloud is at the edge of the revealed map: holding back until more is scouted"
      or "no nest known: scouting the edge of the revealed map the cloud is spreading toward", chunks_from_edge = p.edge_gap}
  end
  -- Before turrets are researched there's nothing to build yet: small models chased research in circles.
  local recipe = rec.entity.force.recipes["gun-turret"]
  local words = {
    clear = "clear: the cloud is more than " .. p.prepare_at .. " chunks from every nest",
    prepare = (recipe and recipe.enabled) and "spreading toward a nest: get gun turrets and ammo ready on that side"
      or "spreading toward a nest, but not close yet: nothing to do about it now (gun turrets come with the gun-turret research, once labs run)",
    reduce = "too close: pause machines or attacks start",
    reached = "reached a nest: attacks are coming",
  }
  local c = rec.pollution_control
  local paused = c and next(c.paused) and table_size(c.paused) or nil
  -- (Observe results are resent with every request: the details only when they matter.)
  if p.level == "clear" then return {status = words.clear, paused_drills = paused} end
  return {status = words[p.level], chunks_from_nest = p.gap, nest = p.nest and util.pos(p.nest),
    nests_watched = p.nests, kept_clear_chunks = p.reduce_at, land = p.sparse and "sparse trees: spreads fast" or nil,
    paused_drills = paused}
end

return M
