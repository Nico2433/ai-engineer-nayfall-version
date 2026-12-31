-- Job part, job kind mine (hand-mining), with its biter/stall limits.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local enemies = require("scripts.core.enemies")
local engineer = require("scripts.crew.engineer")
local sources = require("scripts.knowledge.sources")
local imports = require("scripts.knowledge.imports")
local site = require("scripts.knowledge.site")
local remnants = require("scripts.knowledge.remnants")
local sorted = require("scripts.core.sorted")
local words = require("scripts.words.init")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_find = require("scripts.job.jobs_find")
local how_near = require("scripts.knowledge.calm")
local smelts_into = jobs_find.smelts_into

local P = {}

-- What can't be walked to puts off all within SAME_SPOT of it; after UNREACHED such spots in a row the rest is given up.
local SAME_SPOT, UNREACHED = 12, 5 -- (12: a patch ten tiles by ten across water is one spot)
local MINE_STALL_TICKS = 90 -- no mining progress for this long: try another target

local BITER_RADIUS = how_near.mine

local ROAMING = enemies.ROAMING_TYPES
local AVOID_UNITS = 50 -- the nearest roaming units kept clear of
local EVERY = 1000000 -- `wanted` of an order for remnants without a count: all there are
local BASE_LOOK = 100 -- round a remnant, for a nest or worm that keeps it (past the widest a worm keeps off)

-- A finished hand-mine: counted per item in the autopilot's record (`rec.auto.hand_mined`, what a recurring raw demand is made of), from the job's
-- own result, not from what the inventory held before and after.
-- Item counts in the engineer's main inventory by name (quality summed).
local function held(e)
  local out, inv = {}, e.get_main_inventory()
  for _, s in ipairs(inv and inv.get_contents() or {}) do out[s.name] = (out[s.name] or 0) + s.count end
  return out
end

-- Everything the job added to the inventory, {{item, count}, ...} sorted by name: a mined entity can drop several
-- items (gold stromatolite: a remnant, gold ore, seeds), and `item` names only the first.
local function gained(e, job)
  local out, now = {}, held(e)
  for name, count in pairs(now) do
    local d = count - ((job.start_held or {})[name] or 0)
    if d > 0 then out[#out + 1] = {item = name, count = d} end
  end
  table.sort(out, function(a, b) return a.item < b.item end)
  return out
end

local function mined_result(rec, result, job)
  local out = job and job.unreached
  if out then result.note = (result.note and (result.note .. ". ") or "") .. "Passed over " .. out.n .. " out of reach: " .. out.why end
  if job and job.start_held then result.got = gained(rec.entity, job) end -- (a job from an old save has no start_held)
  if job and job.left then result.remnants = job.taken end
  if result.item and (result.mined or 0) > 0 and rec.auto then
    rec.auto.hand_mined = rec.auto.hand_mined or {}
    rec.auto.hand_mined[result.item] = (rec.auto.hand_mined[result.item] or 0) + 1
  end
  return result
end

-- What a mine job's next target is chosen around - the roaming units within 300 tiles and the planting areas of the towers in
-- reach - kept SCAN_TICKS (or until it has moved SCAN_MOVED tiles): both searches are wide, and a job takes a new target every tree.
local SCAN_TICKS, SCAN_MOVED = 120, 16
local function scan(job, e)
  local kept = job.scan
  if kept and game.tick - kept.tick < SCAN_TICKS and util.distance(kept.at, e.position) <= SCAN_MOVED then return kept end
  local roaming = {}
  for i, unit in ipairs(enemies.near(e.surface, e.force, e.position, 300, ROAMING)) do
    roaming[i] = {name = unit.name, position = unit.position, unit = unit.unit_number}
  end
  local towers = site.tower_areas(e.surface, e.position, sources.REACH + 32)
  if util.distance(job.home, e.position) > 1 then
    for _, b in ipairs(site.tower_areas(e.surface, job.home, sources.REACH + 32)) do towers[#towers + 1] = b end
  end
  job.scan = {tick = game.tick, at = util.pos(e.position), roaming = roaming, towers = towers}
  return job.scan
end

-- The nearest remnant to go for, wherever it lies: not one given up, nor near what is in `avoid` or an enemy's nest or worm.
local function next_remnant(e, job, avoid, off)
  -- (The whole surface only when none near may be had.)
  for _, radius in ipairs({remnants.NEAR, false}) do
    for _, c in ipairs(remnants.around(e.surface, job.left, e.position, radius or nil)) do
      local p = c.position
      if not (job.skip[p.x .. "," .. p.y] or (off and off(p)) or util.base_near(avoid, p)
        or util.base_near(util.enemy_bases(e.surface, p, BASE_LOOK, e.force), p)) then return c end
    end
  end
end

-- The nothing-had failure of an item some remnants give as well: what was looked for of both.
local function none_had(job, e, why, walk)
  local both = job.named and remnants.giving(job.item)
  if not (both and both[1]) then util.fail(why, walk) end
  local lie = #remnants.around(e.surface, both, e.position)
  util.fail({code = "nor_remnants", because = why, other = lie > 0 and {code = "remnants_left", n = lie} or remnants.none(both)}, walk)
end

-- Of `names`, those to go on to after the remnants: sources.by_yield's first list. Nil when none gives `item` for sure.
local function sure_of(item, names)
  local first = sources.by_yield(item, names)
  if first then return first end
  -- (Nothing to split: all of them are sure, or none is.)
  for _, name in ipairs(names) do
    if select(2, sources.yield(name, item)) then return names end
  end
end

local kind_mine = {
  start = function(rec, args)
    local names, item = M.resolve(args.name)
    -- (Asked for by item name: only then does the result suggest smelting it. Gold stromatolites' first drop is a
    -- remnant smelted into peat, and a model after gold was told to make peat.)
    local named = item ~= nil
    -- An entity name (big-rock) counts what it drops, like an item: "mine big-rock 20" for 20 stone once
    -- walked off to mine 20 rocks (400 stone), each further away.
    local props = not item and prototypes.entity[names[1]].mineable_properties
    local drop = props and props.products and props.products[1]
    if drop and drop.type == "item" then item = drop.name end
    -- Sources near enemy nests are left alone (found once: the search covers sources.REACH tiles around
    -- the engineer and around home, so nests are looked for around both).
    local surface, here = rec.entity.surface, util.pos(rec.entity.position)
    local home = args.home or here
    local bases = util.enemy_bases(surface, here, sources.REACH + util.NEST_CLEARANCE, rec.entity.force)
    if util.distance(home, here) > 1 then
      for _, b in ipairs(util.enemy_bases(surface, home, sources.REACH + util.NEST_CLEARANCE, rec.entity.force)) do bases[#bases + 1] = b end
    end
    local job = {names = names, item = item, named = named, wanted = args.count or 10, mined = 0, skip = {},
      bases = bases, home = home, describe = "mining " .. args.name, arg = args.name}
    -- `targets`: done after mining that many entities, whatever they drop (a mine trigger: drops vary, and
    -- some, like Fulgora's vault, drop many things).
    if args.targets then job.targets, job.wanted = true, args.targets end
    job.start_count = item and rec.entity.get_item_count(item) or 0
    job.start_held = held(rec.entity)
    -- Remnants that give what is asked for come first: they are gone in minutes, the other sources stay. Without a count, all
    -- of those that lie about, and no other source.
    local only = item and remnants.minable(prototypes.entity[names[1]])
    local left = only and names or named and remnants.giving(item)
    if left and left[1] then
      if only and not remnants.nearest_first(surface, left, here)[1] then util.fail(remnants.none(left)) end
      job.left, job.taken, job.took = left, 0, {}
      if only or next_remnant(rec.entity, job, bases) then
        -- (With a count they don't reach, on only to a source that gives it for sure: a farm isn't felled for one in a hundred.)
        local sure = args.count and not only and sure_of(item, names)
        if sure then job.names = sure
        else only, job.names = true, left end
        if not args.count then job.every, job.wanted = true, EVERY end
        job.only = only or nil
      else job.left, job.taken, job.took = nil, nil, nil end
    end
    -- Sources giving the item only now and then (peat's wood) are mined only when no sure one is in reach.
    if item and #job.names > 1 and not job.left then job.first, job.rest = sources.by_yield(item, job.names) end
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    -- (A target counts once gone: a mined one, or one taken by something else meanwhile, which the recheck
    -- after the job sees.)
    -- (A remnant gone: taken by this one only if the pack gained; else its time was up.)
    if job.had and job.target and not job.target.valid then
      if e.get_item_count(job.item) > job.had then job.taken, job.took[job.aim] = job.taken + 1, true end
      job.target, job.had = nil, nil
    end
    if job.direct and M.direct_tick(rec, job, job, job.start_count + job.wanted) then return nil end
    if job.targets and job.target and not job.target.valid then job.mined, job.target = job.mined + 1, nil end
    local progress = (not job.targets and job.item) and (e.get_item_count(job.item) - job.start_count) or job.mined
    local mined = math.max(0, progress - (job.from_mark or 0))
    if progress >= job.wanted then
      engineer.halt(rec)
      -- A small model mined 250 ore and waited for a furnace to smelt it from its inventory.
      local plate = job.named and job.item and smelts_into(e.force, job.item)
      return mined_result(rec, {mined = mined, collected_from_mark = job.from_mark, item = job.item, next = plate and ("It's in your inventory, which no furnace takes from. To get " ..
        plate .. ", insert the " .. job.item .. " into a fueled furnace, then take the " .. plate ..
        " out; or call give or insert with " .. plate .. " and a count, which does all of that") or nil}, job)
    end
    -- Biters roaming close (not just nests): stop and go back before they kill the engineer, which
    -- once died hand-mining a rock far from base.
    if job.fleeing or game.tick % 30 == 0 then
      local biter = not job.fleeing and how_near.foe(e.surface, e.force, e.position, "mine", ROAMING)
      if biter then
        job.fleeing, job.walk, job.target = util.pos(biter.position), nil, nil
        engineer.mine(e)
      end
      if job.fleeing then
        if not approach(rec, job, job.home, 3) then return nil end
        engineer.halt(rec)
        local at = geometry.tile_text
        local why = "biters came within " .. BITER_RADIUS .. " tiles at " .. at(job.fleeing) ..
          ", so the engineer went back to " .. at(job.home)
        if progress > 0 then return mined_result(rec, {mined = mined, collected_from_mark = job.from_mark, item = job.item, note = "Stopped early: " .. why}, job) end
        util.fail("Stopped mining: " .. why)
      end
    end
    local target = job.target
    if not (target and target.valid) then
      if job.target then job.mined = job.mined + 1 end
      -- Nests, and biters out roaming now, rule out what's near them.
      local avoid = {table.unpack(job.bases)}
      local seen = scan(job, e)
      local roaming = {}
      for i, unit in ipairs(seen.roaming) do
        roaming[i] = {name = unit.name, position = unit.position, d = util.distance(e.position, unit.position), unit = unit.unit}
      end
      table.sort(roaming, function(a, b) if a.d ~= b.d then return a.d < b.d end return (a.unit or 0) < (b.unit or 0) end)
      for i = 1, math.min(#roaming, AVOID_UNITS) do avoid[#avoid + 1] = roaming[i] end
      target = nil
      -- (Asked for by item with several kinds of source, rocks and patches: yield counts, not distance alone.)
      local want = job.named and not job.targets and #job.names > 1 and {item = job.item, count = job.wanted - progress} or nil
      -- A plant growing in any agricultural tower's planting area is the tower's crop: never taken (the owner asked
      -- to spare them). Skipped like a stalled target, then the search goes on.
      -- (The tower areas collected once, then filtered inside the search: one pass, not one search per plant skipped.)
      local towers = seen.towers
      local failed = job.unreached and job.unreached.spots
      local off = failed and function(p)
        for _, q in ipairs(failed) do
          if util.distance(p, q) <= SAME_SPOT then return true end
        end
        return false
      end or nil
      local function pick(names, put_off)
        return M.nearest(e.surface, names, e.position, job.skip, nil, avoid, job.home, want, towers, put_off)
      end
      target = job.left and next_remnant(e, job, avoid, off) or nil
      if not target and job.first then
        target = pick(job.first, off)
        -- (None within reach: by-products only from now on, without these wide searches again.)
        if not target then job.first = nil end
      end
      target = target or not job.only and pick(job.rest or job.names, off) or nil
      -- (Only what lies by such a spot is left: the nearest of it is tried, and failing that too all of it is given up.)
      job.last_try = nil
      if not target and off then
        target = job.left and next_remnant(e, job, avoid) or not job.only and pick(job.names) or nil
        job.last_try = target and true or nil
      end
      job.target, job.walk, job.stalled_since, job.mining_seen = target, nil, nil, nil
      -- Still "mining" the last target, the character can't select another (after a rock it never mines
      -- again): let go for a tick first.
      engineer.mine(e)
      job.released = game.tick
      if not target then
        engineer.halt(rec)
        -- (Planning remembers sources as present for a while: it looks again next time.)
        if job.item then sources.forget(e.surface, job.item) end
        local note = "nothing left nearby"
        if job.left then
          local lie = #remnants.around(e.surface, job.left, e.position)
          local of_them = lie > 0 and {code = "remnants_left", n = lie}
            or next(job.took) and remnants.over(sorted.keys(job.took)) or remnants.none(job.left)
          note = words.say(job.only and of_them or {code = "nor_remnants", because = note, other = of_them})
        end
        if progress > 0 then return mined_result(rec, {mined = mined, collected_from_mark = job.from_mark, item = job.item, note = note}, job) end
        if job.unreached then none_had(job, e, "None of it can be reached: " .. job.unreached.why, job.unreached.walk) end
        if job.only then
          local lie = #remnants.around(e.surface, job.left, e.position)
          util.fail(lie > 0 and {code = "remnants_left", n = lie} or remnants.none(job.left))
        end
        -- Only plants still growing: say when they're ready (the build order waits that long, M.finished).
        local soon, plant = sources.grown_in(e.surface, job.names, job.home)
        if soon then
          local s = math.ceil(soon / 60)
          util.fail({code = "growing", secs = s, plant = plant})
        end
        -- An item this planet never gives (Lignumis's iron ore): who can bring it.
        local away = job.item and imports.away_text(e.force, e.surface, job.home, job.item, nil, job.wanted)
        if away then none_had(job, e, away .. (M.far_note and M.far_note(rec, job.item, math.max(1, job.wanted - progress)) or "")) end
        none_had(job, e, "None found within " .. sources.REACH .. " tiles" ..
          (#job.bases > 0 and (" that isn't within " .. util.NEST_CLEARANCE .. " tiles of an enemy nest") or "") .. (job.item and M.far_note and M.far_note(rec, job.item, math.max(1, job.wanted - progress)) or ""))
      end
    end
    -- (Out of reach, with teleporting off: passed over like a ghost out of reach, the rest is still mined.)
    local ok, there = pcall(approach, rec, job, target.position, e.resource_reach_distance - 0.5)
    if not ok then
      util.unexpected("mine: walking", there)
      job.unreached = job.unreached or {n = 0, spots = {}}
      job.unreached.spots[#job.unreached.spots + 1] = {x = target.position.x, y = target.position.y}
      job.unreached.n, job.unreached.why = job.unreached.n + 1, type(there) == "table" and there.message or tostring(there)
      job.unreached.walk = util.walk_no(there)
      job.unreached.row = (job.unreached.row or 0) + 1
      job.skip[target.position.x .. "," .. target.position.y] = true
      job.target, job.walk, job.stalled_since = nil, nil, nil
      engineer.halt(rec)
      if job.unreached.row < UNREACHED and not job.last_try then return nil end
      local why = (job.last_try and ("what is left lies by the " .. (#job.unreached.spots - 1) .. " spot(s) I couldn't walk to") or
        (UNREACHED .. " spots in a row can't be reached")) .. ", so it is given up: " .. job.unreached.why
      if progress > 0 then return mined_result(rec, {mined = mined, collected_from_mark = job.from_mark, item = job.item, note = why}, job) end
      util.fail(why, job.unreached.walk)
    end
    if not there then return nil end
    if job.unreached then job.unreached.row = 0 end
    if job.released == game.tick then return nil end
    if job.item and not e.can_insert({name = job.item}) then
      engineer.halt(rec)
      util.fail("Inventory full after mining " .. progress)
    end
    job.had = target.type == "corpse" and job.left and e.get_item_count(job.item) or nil
    job.aim = job.had and target.name -- (a mined one can't be asked its name)
    engineer.mine(e, target)
    -- Give up on a target that isn't being mined (e.g. something in the way), and try another.
    local mining = e.character_mining_progress
    if not job.stalled_since or job.progress_seen ~= progress or (job.mining_seen or 0) < mining then
      job.progress_seen, job.mining_seen, job.stalled_since = progress, mining, game.tick
    elseif game.tick - job.stalled_since > MINE_STALL_TICKS then
      job.skip[target.position.x .. "," .. target.position.y] = true
      job.target, job.walk, job.stalled_since = nil, nil, nil
      engineer.mine(e)
    end
    return nil
  end,
}

P.kind_mine = kind_mine
P.held, P.gained = held, gained -- (kind_deconstruct's result: what a job added to the inventory)

return P
