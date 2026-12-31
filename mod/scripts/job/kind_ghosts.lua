-- Job part, job kind ghosts (building blueprint ghosts), preflight and results.
local access = require("scripts.core.access")
local core_proto = require("scripts.core.proto")
local shared = require("scripts.job.jobs_shared")
local crafts = require("scripts.crew.crafts")
local M = shared.facade
local kinds = shared.kinds
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local engineer = require("scripts.crew.engineer")
local chain = require("scripts.core.job_chain")
local base_supply = require("scripts.job.base_supply")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local put_down = require("scripts.job.put_down")
local jobs_policy = require("scripts.job.jobs_policy")
local HAND_MAX, by_itself, from_patch, too_much_by_hand = jobs_policy.HAND_MAX, jobs_policy.by_itself, jobs_policy.from_patch, jobs_policy.too_much_by_hand
local build_site = require("scripts.job.build_site")
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local supply = require("scripts.job.supply")
local stocked = jobs_own_stock.stocked
local words = require("scripts.words.init")
local jobs_making = require("scripts.job.jobs_making")
local drill_fed, raw_for, raw_source, supplied, wait_for_drills = jobs_making.drill_fed, jobs_making.raw_for, jobs_making.raw_source, jobs_making.supplied, jobs_making.wait_for_drills
local in_store = jobs_making.in_store
local jobs_ghost_rules = require("scripts.job.jobs_ghost_rules")
local ground = require("scripts.job.ground")
local geometry = require("scripts.core.geometry")
local site = require("scripts.knowledge.site")
local parts = require("scripts.knowledge.parts")
local GHOST_CHECKS, GHOST_JOB_TICKS, GHOST_MAKING, GHOST_RETRY, GHOST_TICKS, GHOST_TRIES, GHOST_TYPES, GHOST_WAIT, ghost_refusal, unsafe_spot, ghost_unobtainable, ghost_foot = jobs_ghost_rules.GHOST_CHECKS, jobs_ghost_rules.GHOST_JOB_TICKS, jobs_ghost_rules.GHOST_MAKING, jobs_ghost_rules.GHOST_RETRY, jobs_ghost_rules.GHOST_TICKS, jobs_ghost_rules.GHOST_TRIES, jobs_ghost_rules.GHOST_TYPES, jobs_ghost_rules.GHOST_WAIT, jobs_ghost_rules.ghost_refusal, jobs_ghost_rules.unsafe_spot, jobs_ghost_rules.ghost_unobtainable, jobs_ghost_rules.ghost_foot
local STOOD_WAIT = 10 * 60 -- somebody else standing on a ghost is waited for this long
local TRIPS = 200 -- errands for one kind of part that may not count against its tries

local GHOST_HANDOVER_TICKS = 120 -- how often a by-hand job asks whether robots can take the rest now

local P = {}

-- The raw materials `need` ({item = count}) takes from ore patches the starter's drills could mine
-- (jobs.from_patch), as ore: {ore = {count, plate = the item smelted from it or nil, need = how many of that, or of the ore}}.
-- `stock`: jobs' `stocked` or `makings`: what's stocked of the items and their intermediates is used first; the ore in it (and in the
-- pack) isn't counted as to be mined. Second, {[item] = n} of what is neither mined nor smelted by hand here.
local function patch_raw(rec, need, stock)
  local e = rec.entity
  local out = {}
  local left, other = {}, {} -- (`left`: what of each ore is in store and no item has used yet)
  for _, item in ipairs(sorted.keys(need)) do
    local raw, _, used = raw_for(e, item, need[item], stock)
    for name, n in pairs(used) do stock(name, n) end
    for _, name in ipairs(sorted.keys(raw)) do
      local from = raw_source(rec, name, raw[name], stock)
      local ore = from.ore
      if from_patch(ore, rec) then
        local o = out[ore] or {count = 0, need = 0, plate = from.recipe and name or nil}
        local dig = from.ore_n
        if from.recipe then
          left[ore] = left[ore] or in_store(rec, ore, stock)
          dig = math.max(from.ore_n - left[ore], 0)
          left[ore] = math.max(left[ore] - from.ore_n, 0)
        end
        o.count, o.need = o.count + dig, o.need + raw[name]
        out[ore] = o
      elseif not (from.recipe or from.minable) and prototypes.item[name] then
        other[name] = (other[name] or 0) + raw[name]
      end
    end
  end
  return out, other
end

-- Whether what ghost entry `g` planned, or what can take its place, stands there now (built by someone else; jobs from older saves have
-- no `tile`).
local function stands(e, g)
  if not g.pos then return false end
  if g.tile or not prototypes.entity[g.name] then
    local tile = util.tile(e.surface, g.pos.x, g.pos.y)
    return tile ~= nil and tile.name == g.name
  end
  return parts.stands_at(e.surface, e.force, g.name, g.pos, nil, 0.5) ~= nil
end

-- (By the tile alone: the robots may build what takes the planned one's place.)
local function spot(p) return math.floor(p.x) .. "," .. math.floor(p.y) end

-- The player whose order the ghosts are built by; nil: the engineer's own work (`goal`: a goal's, else a build order's).
local function orderer(rec, goal)
  return not (goal or jobs_policy.by_build_order(rec)) and rec.owner or nil
end

-- Construction robots built something at `position` (events_build): a ghost job under way on that surface remembers it was theirs.
function M.note_robot_build(surface_index, position)
  for _, rec in pairs(storage.engineers or {}) do
    local job = chain.find(rec, function(j) return j.kind == "ghosts" end)
    if job and rec.entity and rec.entity.valid and rec.entity.surface.index == surface_index then
      job.robot_built = job.robot_built or {}
      job.robot_built[spot(position)] = true
    end
  end
end

-- Ghost entry `g` is no more and the engineer didn't build it: counted as the robots' work, somebody else's, or taken away.
local function count_gone(rec, job, g)
  if not g.pos then return end -- (a job from an older save)
  local into = not stands(rec.entity, g) and "removed" or (job.robot_built or {})[spot(g.pos)] and "by_robots" or "by_others"
  job[into] = job[into] or {}
  job[into][g.name] = (job[into][g.name] or 0) + 1
end

-- {name, count} by name.
local function listed(map)
  local out = {}
  for name, n in pairs(map or {}) do out[#out + 1] = {name = name, count = n} end
  table.sort(out, function(a, b) return a.name < b.name end)
  return out
end

-- The ghost job's result: what was built and what was skipped, by name (and why), plus anything left.
local function ghost_result(job, left)
  local built, skipped, waiting = {}, {}, {}
  local built_total = 0
  for name, n in pairs(job.built) do
    built[#built + 1] = {name = name, count = n}
    built_total = built_total + n
  end
  table.sort(built, function(a, b) return a.name < b.name end)
  local robots, others, removed = listed(job.by_robots), listed(job.by_others), listed(job.removed)
  local said = {}
  local function note(reason) said[#said + 1] = words.say(reason) end
  if job.to_robots then note({code = "ghosts_to_robots", n = job.to_robots, make = job.robots_make}) end
  local cold = job.cold
  if cold then
    note({code = "ghosts_cold", name = cold.name, at = geometry.short_text(cold.position), more = cold.n - 1,
      note = site.cold_note(game.surfaces[cold.surface], cold.position)})
  end
  if #robots > 0 then note({code = "ghosts_by_robots"}) end
  if job.lacks and #job.skipped > 0 then note({code = "ghosts_no_drills", lacks = job.lacks}) end
  if #others > 0 then note({code = "ghosts_by_others"}) end
  if #removed > 0 then note({code = "ghosts_removed"}) end
  local by = {}
  for _, s in ipairs(job.skipped) do
    local why = words.say(s.why)
    local k = s.name .. "\0" .. why
    if not by[k] then
      by[k] = {name = s.name, count = 0, why = why}
      skipped[#skipped + 1] = by[k]
    end
    by[k].count = by[k].count + 1
  end
  table.sort(skipped, function(a, b)
    if a.name ~= b.name then return a.name < b.name end
    return a.why < b.why
  end)
  for name, n in pairs(job.requests) do waiting[#waiting + 1] = {name = name, count = n} end
  table.sort(waiting, function(a, b) return a.name < b.name end)
  return {warning = job.warning, robots_lack = job.robots_lack, built = #built > 0 and built or nil, skipped = #skipped > 0 and skipped or nil,
    items_not_delivered = #waiting > 0 and waiting or nil,
    note = (function()
      if #waiting > 0 then note({code = "ghosts_want_items"}) end
      return #said > 0 and table.concat(said, " ") or nil
    end)(),
    left = left, stopped = left and ("Stopped after " .. math.floor(GHOST_JOB_TICKS / 3600) .. " minutes; " .. left .. " ghosts left: call " ..
      (job.blueprint and "build_ghosts at the blueprint's place" or "build_ghosts") .. " again for them") or nil,
    blueprint = job.blueprint and {name = job.blueprint.name, ghosts = job.blueprint.ghosts, built = built_total} or nil,
    mined_by_hand = next(job.mined) and job.mined or nil,
    built_by_robots = #robots > 0 and robots or nil,
    built_by_others = #others > 0 and others or nil, removed_before = #removed > 0 and removed or nil,
    left_to_robots = job.to_robots,
    nothing_built = (#built == 0 and #robots == 0 and #others == 0 and not job.to_robots) or nil,
    by_script = #built > 0 and "built at once by script (revive: no build time)" or nil}
end

-- What the preflight found: what it lacks with no drills built for it, said as it starts and in its result; what is fetched first.
local function lack_words(job, why, first)
  job.first = first and first[1] and first or nil
  if why then job.lacks, job.describe = why, job.describe .. " with what there is, no drills: " .. why end
end

-- The owner's HAND_MAX rule for a ghost job: more than that of ore, coal or stone isn't hand-mined. When the
-- items missing for all these ghosts take more and nothing in the base makes it, the drills for it come first
-- (wait_for_drills, as give and insert do), then the job starts again by itself.
-- `keep` (a blueprint's job): {only = its ghosts, blueprint = its record, goal = the goal it builds for} copied into the order
-- that starts again after the drills.
-- `none`: a player wants no drills for it (jobs_making.no_drills): what it lacks is returned in words, and it builds what it can.
-- Second, the steps that bring what the base has or makes of it, to be done before the first ghost.
function M.ghost_preflight(rec, list, center, radius, name, keep, none)
  local e = rec.entity
  local need, by_player = {}, {}
  local buildable = 0
  for _, g in ipairs(list) do
    -- (Ghosts known to be refused take nothing. Only the cheap checks here, over the whole list: the rest wait their turn.
    -- An entry with no `ghost` is a plain need.)
    local ghost = g.ghost
    -- (Ghosts left to the robots take nothing of the engineer's.)
    if g.item and not g.robots and (not ghost or (ghost.valid and access.ghost_allowed(rec, ghost, by_player) and not M.ghost_reserved(rec, ghost, keep and keep.goal))) then
      buildable = buildable + 1
      if g.quality == "normal" then need[g.item] = (need[g.item] or 0) + g.per end
    end
  end
  for item, n in pairs(need) do
    need[item] = n - e.get_item_count(item)
    if need[item] <= 0 then need[item] = nil end
  end
  local starter, asks, kinds_short, first = {}, {}, {}, {}
  -- (What of the ghosts' own parts the take brings is had; nothing else of them is counted: it may leave what lies there.)
  local parts, by = {}, orderer(rec, keep and keep.goal)
  for _, item in ipairs(sorted.keys(need)) do
    parts[item] = true
    local left = M.fetch_steps(rec, item, need[item], nil, {row = "build", by = by, part = true})
    need[item] = left > 0 and left or nil
  end
  local function had()
    local stock = jobs_ghost_rules.makings(rec, by, need)
    return function(name, used)
      if not parts[name] then return stock(name, used) end
      if not used then return 0 end
    end
  end
  for _, item in ipairs(sorted.keys(need)) do kinds_short[#kinds_short + 1] = need[item] .. " " .. item end
  local what = table.concat(kinds_short, ", ", 1, math.min(#kinds_short, 4)) .. (#kinds_short > 4 and ", ..." or "")
  -- (What the engineer's own buildings, the chests given to it and the force's production hold of the ghosts'
  -- items and their intermediates is counted first: no drills for what's stocked.)
  local patch, other = patch_raw(rec, need, had())
  -- (What the base has or makes comes before drills: supply says. Returns what it said when it is none of these.)
  local function base_first(made, n)
    local how, more = base_supply.before_drills(rec, made, n, first, nil, what)
    if how == "ask" then
      asks[#asks + 1] = more
    elseif how == "wait" then
      first[#first + 1] = {action = "collect", item = made, count = n, wait = true, comes = more}
    end
    return how
  end
  for _, name in ipairs(not by_itself(rec) and sorted.keys(other) or {}) do
    if not supplied(rec, name) then base_first(name, other[name]) end
  end
  for _, ore in ipairs(sorted.keys(patch)) do
    local o = patch[ore]
    local made = o.plate or ore
    if too_much_by_hand(rec, ore, o.count) and not supplied(rec, made) and drill_fed(rec, made, true) == 0 then
      if not base_first(made, o.need) then
        starter[#starter + 1] = {ore = ore, kind = o.plate and "pair" or "chest", target = 1, count = o.count, item = made, need = o.need}
      end
    end
  end
  if #asks > 0 then util.fail("Not started: " .. table.concat(asks, ". ")) end
  if #starter > 0 then
    local order = {x = center.x, y = center.y, radius = radius, name = name, item = "ghost buildings", count = buildable}
    if keep then order.only, order.blueprint, order.goal = keep.only, keep.blueprint, keep.goal end
    local why = words.say({code = "ghosts_lack", what = what, lacking = jobs_making.lacking(rec, starter), by_hand = jobs_making.BY_HAND})
    if none then return why, first end
    wait_for_drills(rec, why, starter, {kind = "ghosts", args = order})
  end
  return nil, first
end

-- The ghosts a build_ghosts call is about: `only` (a blueprint's own ghosts, kept by blueprint_place) or those of the force round
-- the point, narrowed by `name` (an entity, tile or item).
function M.ghosts_in(rec, args, center, radius)
  local e = rec.entity
  local found = {}
  if args.only then
    for _, ghost in ipairs(args.only) do if ghost.valid then found[#found + 1] = ghost end end
  else
    found = e.surface.find_entities_filtered{position = center, radius = radius, type = GHOST_TYPES, force = e.force}
  end
  if not args.name then return found end
  local out = {}
  for _, ghost in ipairs(found) do
    if ghost.ghost_name == args.name or core_proto.ghost_item(ghost) == args.name then out[#out + 1] = ghost end
  end
  return out
end

-- The result, once all that was built where it may freeze has been asked, a few a tick (GHOST_CHECKS): built where it freezes, as by
-- hand, it is said once, at the end, when what heats in the same paste stands. Nil while asking: `job.ending` holds what was left.
local function finish(job, left)
  local made = job.made or {}
  local from = job.judged or 0
  job.judged = math.min(#made, from + GHOST_CHECKS)
  for i = from + 1, job.judged do
    local b = made[i]
    if b.valid and not site.stays_warm(b.surface, b.name, b.position, util.direction_index(b.direction) or 0) then
      job.cold = job.cold or {name = b.name, surface = b.surface.index, position = b.position, n = 0}
      job.cold.n = job.cold.n + 1
    end
  end
  if job.judged < #made then
    job.ending = left or false
    return nil
  end
  return ghost_result(job, left)
end

-- Ends the job when construction robots can do all that is left (working by hand while they couldn't: a roboport recharging, items
-- missing). Returns the result, or nil.
-- What the dig under way brought, counted against HAND_MAX once it is over: one that failed or was dropped counts what it got.
local function dug(rec, job)
  local d = job.dig
  if not d then return end
  job.dig = nil
  local got = rec.entity.get_item_count(d.ore) - d.had
  if got > 0 then job.mined[d.ore] = (job.mined[d.ore] or 0) + got end
end

local function hand_over(rec, job)
  local rest = {}
  for i = job.index, #job.todo do
    if job.todo[i].ghost.valid then rest[#rest + 1] = job.todo[i].ghost end
  end
  if #rest == 0 or not M.robots_cover(rec, rest) then return nil end
  -- (Those they built before the engineer got to them.)
  for i = job.index, #job.todo do
    local g = job.todo[i]
    if not g.ghost.valid then count_gone(rec, job, g) end
  end
  dug(rec, job)
  job.making = nil
  job.to_robots = (job.to_robots or 0) + #rest
  engineer.halt(rec)
  return finish(job, nil)
end

local kind_ghosts = {
  start = function(rec, args)
    local e = rec.entity
    local center = {x = tonumber(args.x) or e.position.x, y = tonumber(args.y) or e.position.y}
    local radius = math.min(math.max(tonumber(args.radius) or 32, 1), 64)
    local found = M.ghosts_in(rec, args, center, radius)
    local list = {}
    for _, ghost in ipairs(found) do
      local item, per = core_proto.ghost_item(ghost)
      list[#list + 1] = {ghost = ghost, name = ghost.ghost_name, item = item, per = per or 1, quality = ghost.quality.name,
        d = util.distance(center, ghost.position), x = ghost.position.x, y = ghost.position.y,
        pos = {x = ghost.position.x, y = ghost.position.y}, tile = ghost.type == "tile-ghost" or nil}
    end
    if #list == 0 then
      util.fail("No ghosts" .. (args.name and (" of " .. args.name) or "") .. " of your force within " .. radius ..
        " tiles of " .. serpent.line(util.pos(center)))
    end
    -- Nearest the start point first, then by name and position: the same order in every game.
    table.sort(list, function(a, b)
      if a.d ~= b.d then return a.d < b.d end
      if a.name ~= b.name then return a.name < b.name end
      if a.x ~= b.x then return a.x < b.x end
      return a.y < b.y
    end)
    for _, g in ipairs(list) do g.d, g.x, g.y = nil, nil, nil end
    -- What the robots can't do (out of range, or they lack the item) comes first; theirs last, handed over once nothing else is left.
    local lacking
    if not args.by_hand then
      local ghosts = {}
      for i, g in ipairs(list) do ghosts[i] = g.ghost end
      local share, n, lack, short = M.robots_share(rec, ghosts)
      -- (What the base is making into their network they build as it comes: theirs too, before anything is said to be lacking.)
      local made, look = nil, {}
      lack = {}
      for i, g in ipairs(list) do
        if short[i] and M.network_makes(short[i], g.item, look) then share[i], g.made, n = true, true, n + 1
        elseif short[i] then lack[g.item] = true end
        made = made or g.made
      end
      -- (Then none of theirs is taken up by hand while the last of them is on its way.)
      for i, g in ipairs(made and list or {}) do g.made = share[i] and true or nil end
      lack = sorted.keys(lack)
      lacking = lack[1] and lack or nil
      if n > 0 then
        local ordered = {}
        for i, g in ipairs(list) do if not share[i] then ordered[#ordered + 1] = g end end
        for i, g in ipairs(list) do if share[i] then g.robots = true; ordered[#ordered + 1] = g end end
        list = ordered
      end
    end
    -- The owner's HAND_MAX rule first (M.ghost_preflight).
    local job = {set_out = args.external and util.pos(e.position) or nil, todo = list, index = 1, built = {}, skipped = {}, cant = {}, tries = {}, mined = {}, requests = {},
      safe = {}, by_robots = {}, by_hand = args.by_hand, started = game.tick, blueprint = args.blueprint, goal = args.goal,
      robots_lack = lacking,
      describe = (args.blueprint and ("building blueprint '" .. args.blueprint.name .. "' (" .. #list .. " ghosts)")
        or ("building " .. #list .. " ghost" .. (#list == 1 and "" or "s"))) ..
        (lacking and ("; the construction robots lack " .. table.concat(lacking, ", ")) or "")}
    local none = jobs_making.no_drills(rec, {x = center.x, y = center.y, radius = radius, no_drills = args.no_drills})
    if none or not args.drills_ready then
      local keep = args.only and {only = args.only, blueprint = args.blueprint, goal = args.goal} or nil
      -- (With base_supply's setting on, the force's production is looked through before drills are
      -- ordered: while the take, which it asks, would still wait, the check waits for it in the job's first ticks.)
      if not supply.look_over(rec) then
        job.preflight = {x = center.x, y = center.y, radius = radius, name = args.name, keep = keep, none = none}
      else
        lack_words(job, M.ghost_preflight(rec, list, center, radius, args.name, keep, none))
      end
    end
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    if job.preflight then
      local p = job.preflight
      if not supply.look_over(rec) then return nil end
      job.preflight = nil
      lack_words(job, M.ghost_preflight(rec, job.todo, {x = p.x, y = p.y}, p.radius, p.name, p.keep, p.none))
    end
    if job.ending ~= nil then return finish(job, job.ending or nil) end
    if game.tick - job.started > GHOST_JOB_TICKS then
      dug(rec, job)
      job.making = nil
      engineer.halt(rec)
      return finish(job, #job.todo - job.index + 1)
    end
    -- Getting an item (a job from get_items): run it to its end (GHOST_MAKING at most), then look again.
    -- Working by hand while the robots can't (the personal roboport recharging, no free robots): once they cover what is left, hand it over.
    if not job.by_hand and (game.tick - job.started) % GHOST_HANDOVER_TICKS == 0 then
      local result = hand_over(rec, job)
      if result or job.ending ~= nil then return result end
    end
    if job.first then
      job.making, job.making_since, job.first, job.from_base = kinds.steps.start(rec, {steps = job.first}), game.tick, nil, true
      job.making.kind = "steps"
    end
    if job.making then
      -- (What the base brings first is no ghost's: short of it, each says so in its turn.)
      local g = not job.from_base and job.todo[job.index]
      local key = g and (g.item .. "/" .. g.quality)
      local ok, done = pcall(kinds[job.making.kind].tick, rec, job.making)
      if not ok then util.unexpected("ghosts: " .. job.making.kind, done) end
      -- (A hand-craft that advances isn't a hung job: it takes as long as it takes.)
      local current = job.making.current
      if current and current.kind == "craft" and crafts.moving(rec) then job.making_since, job.since = game.tick, game.tick end
      if not ok then
        if key then job.cant[key] = "couldn't get " .. g.item .. ": " .. (type(done) == "table" and done.message or tostring(done)) end
      elseif not done and not job.from_base and game.tick - job.making_since > GHOST_MAKING then
        if key then
          job.cant[key] = "getting " .. g.item .. " took over " .. math.floor(GHOST_MAKING / 3600) .. " minutes" ..
            (crafts.busy(rec) and not crafts.moving(rec) and (": " .. crafts.stands(rec)) or "")
        end
        done = true
      end
      if not ok or done then
        -- (An errand that brought something is progress, not a failed try: a base that holds three gears at a time takes
        -- thirty trips for a row of machines. Bounded, should two errands ever undo each other.)
        if job.before and key and job.tries[key] then
          job.trips = job.trips or {}
          for _, c in ipairs(e.get_main_inventory().get_contents()) do
            if c.count > (job.before[c.name .. "/" .. c.quality] or 0) and (job.trips[key] or 0) < TRIPS then
              job.trips[key], job.tries[key] = (job.trips[key] or 0) + 1, job.tries[key] - 1
              break
            end
          end
        end
        dug(rec, job)
        job.making, job.walk, job.before, job.from_base = nil, nil, nil, nil
        engineer.halt(rec)
      end
      return nil
    end
    -- (Turned back: it ends once, where it got back to, as one that failed; no ghost after it is fetched for or walked to.)
    if job.turned then
      local ok, why = pcall(approach, rec, job, job.turned, 3)
      if ok then return nil end
      local up, left = {}, 0
      for name, n in pairs(job.built) do up[#up + 1] = n .. " " .. name end
      table.sort(up)
      for i = job.index, #job.todo do if job.todo[i].ghost.valid then left = left + 1 end end
      util.fail(util.words(why) .. ". Built: " .. (up[1] and table.concat(up, ", ") or "nothing") ..
        "; " .. left .. (left == 1 and " ghost" or " ghosts") .. " left: call build_ghosts again for them", util.walk_no(why))
    end
    if job.retry_at and game.tick < job.retry_at then return nil end
    job.retry_at = nil
    local function go_on()
      job.index, job.walk, job.since, job.reaching, job.waiting_since, job.down = job.index + 1, nil, nil, nil, nil, nil
    end
    local function skip(g, why)
      job.skipped[#job.skipped + 1] = {name = g.name, why = why}
      go_on()
    end
    -- Why a kind found wanting isn't had, with what was left of it for the order that put it away.
    local function wanting(key)
      local why, aside = job.cant[key], job.left_aside and job.left_aside[key]
      return why and aside and (words.say(why) .. ". " .. aside) or why
    end
    -- The next ghost to work on, checking (and skipping) a few a tick.
    local g
    local checks = 0
    for _ = 1, GHOST_CHECKS do
      checks = checks + 1
      g = job.todo[job.index]
      if not g then
        engineer.halt(rec)
        return finish(job, nil)
      end
      if not g.ghost.valid then
        -- (Built or removed by someone else meanwhile: counted either way, never passed over unsaid.)
        count_gone(rec, job, g)
        job.index, job.walk, job.since, job.reaching, job.down = job.index + 1, nil, nil, nil, nil
        g = nil
      elseif not g.checked then
        local why = ghost_refusal(rec, job, g.ghost) or unsafe_spot(rec, job, g.ghost)
        -- (A kind already found wanting is skipped with the one reason.)
        why = why or wanting(g.item .. "/" .. g.quality)
        if why then skip(g, why); g = nil else g.checked = true end
      elseif job.cant[g.item .. "/" .. g.quality] then
        skip(g, wanting(g.item .. "/" .. g.quality)); g = nil
      else
        -- (Reservations are asked live: a goal may have been planned there since the check.)
        local reserved = M.ghost_reserved(rec, g.ghost, job.goal)
        if reserved then skip(g, reserved.why); g = nil end
      end
      if g then break end
    end
    if not g then
      engineer.halt(rec)
      return nil
    end
    -- (Reached the robots' part: asked at once, not only every GHOST_HANDOVER_TICKS.)
    if g.robots and not job.by_hand and not job.asked_robots then
      job.asked_robots = true
      local result = hand_over(rec, job)
      if result or job.ending ~= nil then return result end
    end
    if g.made and e.get_item_count({name = g.item, quality = g.quality}) < g.per then
      job.to_robots, job.robots_make = (job.to_robots or 0) + 1, true
      job.index, job.walk, job.since, job.reaching, job.down = job.index + 1, nil, nil, nil, nil
      return nil
    end
    local key = g.item .. "/" .. g.quality
    local ghost, per = g.ghost, g.per
    local stack = {name = g.item, quality = g.quality}
    -- Two clocks. Getting the part (it runs only while there is none of it in the pack): out of time, its whole name is given up.
    -- Getting there with it: one ghost that can't be reached is that ghost's matter alone.
    if e.get_item_count(stack) < per then
      job.reaching = nil
      job.since = job.since or game.tick
      if crafts.moving(rec) and crafts.pending(rec, g.item) then job.since = game.tick end
      if game.tick - job.since > GHOST_TICKS then
        job.cant[key] = "took over " .. math.floor(GHOST_TICKS / 3600) .. " minutes getting " .. g.item
        return nil
      end
    else
      job.since = nil
      job.reaching = job.reaching or game.tick
      if game.tick - job.reaching > GHOST_TICKS then
        return skip(g, "I couldn't get there in " .. math.floor(GHOST_TICKS / 3600) .. " minutes")
      end
    end
    if e.get_item_count(stack) < per then
      -- (A craft of the kit or keep-busy may hold what the part is made of: asked before it is waited for, after it the materials are
      -- gone. ghost_unobtainable has that craft give way when only that makes the part possible.)
      local craft = crafts.now_id(rec)
      if g.quality == "normal" and crafts.busy(rec) and (craft ~= job.way_craft or game.tick - (job.way_since or -60) >= 60) then
        job.way_craft, job.way_since = craft, game.tick
        ghost_unobtainable(rec, g.item, per - e.get_item_count(stack), nil, orderer(rec, job.goal))
      end
      -- (Crafting it, or something it needs.)
      local ok, waits = pcall(crafts.awaits, rec, job)
      if not ok then util.unexpected("ghosts: crafting", waits) job.cant[key] = waits.message or tostring(waits) end
      if not ok or waits then return nil end
      -- Enough for the rest of this item's buildable ghosts (a stack at most), so a belt line isn't crafted one by one.
      -- Resume at the next entry, even through long runs of unrelated items. This count is an estimate,
      -- never permission to build: each future ghost gets its own live check when its turn comes.
      local scan, stack_size = job.want_scan, prototypes.item[g.item].stack_size
      if not scan or scan.index ~= job.index then
        scan = {index = job.index, cursor = job.index + 1, want = per}
        job.want_scan = scan
      end
      while scan.cursor <= #job.todo and scan.want < stack_size do
        if checks >= GHOST_CHECKS then
          engineer.halt(rec)
          return nil
        end
        local o = job.todo[scan.cursor]
        scan.cursor, checks = scan.cursor + 1, checks + 1
        if o.item == g.item and o.quality == g.quality and not (o.robots and not g.robots) and o.ghost.valid and not (ghost_refusal(rec, job, o.ghost) or unsafe_spot(rec, job, o.ghost)) then
          scan.want = scan.want + o.per
        end
      end
      local want = math.max(per, math.min(scan.want, stack_size))
      local have = e.get_item_count(stack)
      -- (A building stocked in the engineer's own buildings, a chest given to it or the force's production
      -- is taken from there even when it can't be made here: an imported one in an output chest.)
      -- (The engineer moved since the job began: the view of the force's production is made again, and until it's done "none
      -- in the base" would be a guess, said to the model as "can't be made". The tick waits for it, as the preflight does.)
      if not supply.look_over(rec) then return nil end
      local refusal = ghost_refusal(rec, job, ghost) or unsafe_spot(rec, job, ghost)
      if refusal then return skip(g, refusal) end
      -- What lies about is taken where the supply engine says (row `build`, by whose order it is: what an order put away is for a
      -- player's ghosts, not for its own): from a building it has or was given, else by an errand to the force's production.
      local takes = {}
      local by = orderer(rec, job.goal)
      local _, _, looking, _, _, no = M.fetch_steps(rec, g.item, want - have, takes,
        {row = "build", by = by, quality = g.quality, part = true})
      local first = takes[1]
      if not first and looking then
        engineer.halt(rec)
        return nil
      end
      if first and (job.tries[key] or 0) < GHOST_TRIES then
        -- (To the source the take names and no other: the next one is the take's to say again.)
        local kind, args = "supply", {item = g.item, quality = g.quality, count = want - have, ghost = g.ghost, from = first.from, one = first.from ~= nil, plates = {}}
        if first.action == "take" then
          kind, args = "take", {x = first.x, y = first.y, item = g.item, quality = g.quality, optional = true, count = first.count,
            upto = first.upto, tag = "ghosts", expect_unit = first.expect_unit}
        end
        local sub = kinds[kind].start(rec, args)
        sub.kind = kind
        job.making, job.making_since, job.walk, job.waiting_since = sub, game.tick, nil, nil
        -- (A trip that brings something is no failed try.)
        job.tries[key] = (job.tries[key] or 0) + 1
        job.before = {}
        for _, c in ipairs(e.get_main_inventory().get_contents()) do job.before[c.name .. "/" .. c.quality] = c.count end
        return nil
      end
      -- (Left for the order that put it there: said with why it isn't had.)
      job.left_aside = job.left_aside or {}
      job.left_aside[key] = no and no.code == "put_away" and words.made(no) or nil
      -- Another quality can't be made here.
      if g.quality ~= "normal" then
        job.cant[key] = "needs " .. g.quality .. " " .. g.item .. ", and none is held"
        return nil
      end
      -- (What of the part itself is to be had is the take's to say: where it brought none, none of it counts, unless its own
      -- machines are making it.)
      local unreached = not first and not supplied(rec, g.item) or nil
      local why = ghost_unobtainable(rec, g.item, want - have, unreached, by)
      if why then
        -- (Not all of them: as many as what there is makes, then the rest is told by what is short.)
        local low, high = 0, want - have - 1
        while low < high do
          local mid = math.ceil((low + high) / 2)
          if ghost_unobtainable(rec, g.item, mid, unreached, by) then high = mid - 1 else low = mid end
        end
        if low >= per - have then want, why = have + low, nil end
      end
      if why then
        job.cant[key] = why .. (not job.left_aside[key] and M.far_note and M.far_note(rec, g.item, want - have) or "")
        return nil
      end
      -- What is left to dig, by the take's own count. Plates aren't fetched while a goal saves them up to build with (cells'
      -- saving_plates) unless given chests cover it: what the force holds is what is saved, so it doesn't count for that.
      local patch, plates = patch_raw(rec, {[g.item] = want - have}, jobs_ghost_rules.makings(rec, by, {[g.item] = want - have})), {}
      for _, o in pairs(patch_raw(rec, {[g.item] = want - have}, stocked(rec, nil, true))) do if o.plate then plates[o.plate] = true end end
      -- (More than is mined by hand, and by now no drill is on its way: what the base has or makes, or what is missing is said.)
      for _, ore in ipairs(not by_itself(rec) and sorted.keys(patch) or {}) do
        local o = patch[ore]
        local made = o.plate or ore
        if too_much_by_hand(rec, ore, o.count) and not supplied(rec, made) and drill_fed(rec, made) == 0 then
          local how, ask = base_supply.before_drills(rec, made, o.need, nil, nil, (want - have) .. " " .. g.item)
          if how == "ask" or not how then
            job.cant[key] = ask or "it lacks " .. jobs_making.lacking(rec, {{item = made, need = o.need}}) .. jobs_making.BY_HAND
          end
        end
      end
      if job.cant[key] then return nil end
      if M.saving_plates and M.saving_plates(rec) then
        for _, o in pairs(patch) do
          if o.plate then
            job.retry_at = game.tick + GHOST_RETRY
            job.waiting_since = job.waiting_since or game.tick
            if game.tick - job.waiting_since > GHOST_WAIT then job.cant[key] = "plates are being saved for a goal's machines" end
            return nil
          end
        end
      end
      job.tries[key] = (job.tries[key] or 0) + 1
      if job.tries[key] > GHOST_TRIES then
        local raw, short = raw_for(e, g.item, want - have, jobs_ghost_rules.makings(rec, by, {[g.item] = want - have})), {}
        for _, name in ipairs(sorted.keys(raw)) do short[#short + 1] = math.ceil(raw[name]) .. " more " .. name end
        job.cant[key] = "couldn't get " .. g.item .. " after " .. GHOST_TRIES .. " tries" .. (short[1] and (": it still takes " .. table.concat(short, ", ")) or "")
        return nil
      end
      -- (The take left the part's far stock for the whole of it: not gone there for the few that can be made next.)
      local ok, action, waiting = pcall(M.get_items, rec, {{g.item, want}}, "ghosts", by, unreached)
      if not ok then util.unexpected("ghosts: getting items", action) end
      if not ok then
        job.cant[key] = "couldn't get " .. g.item .. ": " .. (type(action) == "table" and action.message or tostring(action))
        return nil
      end
      -- Hand-mining from an ore patch: HAND_MAX of each at most over the whole job; the base's drills
      -- (built first when needed, see start) make the rest, so past that it waits for them. (Of what it digs, whatever is stocked.)
      local digs = action and action.kind == "mine" and from_patch(action.args.name, rec)
      if digs then
        local ore = action.args.name
        local allowed = HAND_MAX - (job.mined[ore] or 0)
        if allowed <= 0 then
          action, waiting = nil, words.say({code = "ghosts_wait_drills", ore = ore, max = HAND_MAX})
        else
          action.args.count = math.min(action.args.count or allowed, allowed)
        end
      end
      -- An errand to the force's production stops once the ghost is gone, and takes no plates while a goal
      -- saves them (checked again on arrival).
      if action and action.kind == "supply" then
        action.args.ghost, action.args.plates = g.ghost, plates
        action.args.one = action.args.from ~= nil
      end
      if action then
        local started, sub = pcall(kinds[action.kind].start, rec, action.args)
        if not started then util.unexpected("ghosts: " .. action.kind, sub) end
        if not started then
          job.cant[key] = "couldn't get " .. g.item .. ": " .. (type(sub) == "table" and sub.message or tostring(sub))
          return nil
        end
        sub.kind = action.kind
        job.dig = digs and action and {ore = action.args.name, had = e.get_item_count(action.args.name)} or nil
        -- (A trip to collect from the engineer's own drills' chests is progress, not a failed try: the drills make it slowly, a trip at a time.)
        if action.collects then job.tries[key] = job.tries[key] - 1 end
        job.making, job.making_since, job.walk, job.waiting_since, job.before = sub, game.tick, nil, nil, nil
        if action.kind == "supply" then
          job.before = {}
          for _, c in ipairs(e.get_main_inventory().get_contents()) do job.before[c.name .. "/" .. c.quality] = c.count end
        end
        return nil
      end
      -- Crafts queued (looked at next tick), or waiting on something (smelting, drills): looked at again later.
      job.tries[key] = job.tries[key] - 1
      if crafts.busy(rec) or e.get_item_count(stack) >= per then return nil end
      job.retry_at = game.tick + GHOST_RETRY
      job.waiting_since = job.waiting_since or game.tick
      if game.tick - job.waiting_since > GHOST_WAIT then
        job.cant[key] = waiting or ("couldn't get " .. g.item)
      end
      return nil
    end
    job.waiting_since = nil
    local tile = ghost.type == "tile-ghost"
    local part = {entity = not tile and ghost.ghost_name or nil, position = ghost.position, direction = ghost.direction, own = job.goal,
      box = tile and ghost_foot(ghost) or nil, row = "ghosts"}
    local name = g.name
    local built, no = put_down.tick(rec, job, part, {
      -- (Whose ghost it is, what places it, and whether it is dangerous there now.)
      look = function() return ghost_refusal(rec, job, ghost, true) or unsafe_spot(rec, job, ghost) end,
      build = function()
        local collided, entity, proxy = build_site.revive(e, ghost, true)
        return collided and {entity = entity, proxy = proxy} or nil
      end})
    if not (built or no) then return nil end
    if no and no.code ~= "game" then return skip(g, no.why) end
    if no then
      -- (The game has said no: GROUND names what stands there, a car that only passes by and whoever stands there too.)
      local entity = ghost.type == "entity-ghost"
      local there = entity and ground.at(rec, {name = ghost.ghost_name, position = ghost.position,
        direction = util.direction_index(ghost.direction) or 0, facing = ghost.direction}, "order")
      -- After the rest, but before what is left to the robots, which are handed theirs once nothing else is left.
      local function last()
        local at = #job.todo + 1
        while not g.robots and job.todo[at - 1].robots do at = at - 1 end
        table.insert(job.todo, at, g)
        go_on()
      end
      -- Looked at again after the rest; only when nothing but what waits is left does it rest between two looks.
      local function wait_turn()
        last()
        for i = job.index, #job.todo do
          local t = job.todo[i]
          if not (t.under_since or t.stood_since or t.robots) then return nil end
        end
        job.retry_at = game.tick + GHOST_RETRY
        return nil
      end
      -- What stands on ground still to come (a tile's ghost under it) waits for it, two minutes at most; not for a tile this job has
      -- given up on.
      local under = there and there.no == "refused" and there.laying
      if under then
        local given_up = job.cant[(core_proto.ghost_item(under) or "") .. "/" .. under.quality.name]
        g.under_since = g.under_since or game.tick
        if given_up or game.tick - g.under_since > GHOST_WAIT then
          return skip(g, "waits for the ground under it (" .. under.ghost_name .. "), which nobody has laid")
        end
        return wait_turn()
      end
      local taken = there and there.no == "taken"
      local blocked = taken and "in the way: " .. ground.said(there)
      -- Somebody else standing there (its own body steps out of the way by itself) is given a moment to walk off.
      for _, t in ipairs(taken and there.things or {}) do
        if t.entity.type == "character" and t.entity ~= e then
          g.stood_since = g.stood_since or game.tick
          if game.tick - g.stood_since > STOOD_WAIT then return skip(g, blocked) end
          return wait_turn()
        end
      end
      if g.again then return skip(g, blocked or "something is in the way") end
      -- (The landfill under it may come later in the list, or a car passes: tried once more.)
      g.again = true
      return last()
    end
    local entity, proxy = built.entity, built.proxy
    e.remove_item({name = g.item, count = per, quality = g.quality})
    job.built[name] = (job.built[name] or 0) + 1
    job.tries[key] = 0
    if proxy and proxy.valid then job.requests[name] = (job.requests[name] or 0) + 1 end
    if entity and entity.valid then
      build_site.registered(rec, entity)
      if site.cold(entity.surface) then
        job.made = job.made or {}
        job.made[#job.made + 1] = entity
      end
    end
    return go_on()
  end,
}

P.kind_ghosts = kind_ghosts

return P
