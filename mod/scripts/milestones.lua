-- Keep-busy's next milestone off Nauvis (docs/plans/keep-busy-anywhere.md, step 2): what to do next, chosen
-- from the research frontier (world.frontier_facts) by a pure function (`choose`, tested with table
-- fixtures), cached per owner for its force, surface and home so an unchanged world costs no scan.
-- autopilot's M.general carries the intent out (step 4).
--
-- An intent is {kind, key, text, tech, action, target, pack, needs, ready_at}:
-- - trigger: research by doing here (`action` mine/craft/build/produce on `target`; `ready_at` when only
--   growing plants are near home: the tick the first is grown).
-- - automate: make `pack` by machines for the lab technology `tech`.
-- - research: `tech` in a lab, every pack already automated.
-- - import: `tech` waits for `needs` from elsewhere.
-- - idle: nothing left here.
local world = require("scripts.world")
local M = {}

-- How long a choice stands without anything changing (research, home, goals bump it sooner).
M.REFRESH_TICKS = 18000

local VERBS = {["mine-entity"] = "mine", ["craft-item"] = "craft", ["build-entity"] = "build", ["craft-fluid"] = "produce"}
-- Intents kept while still candidates (an import yields to anything doable here).
local KEEP = {trigger = true, automate = true, research = true}

local function by_name(a, b) return a.tech < b.tech end

-- The intent as said in the status at `tick` (the wait for growing plants counted down then).
function M.text(intent, tick)
  local wait = intent.ready_at and tick and intent.ready_at > tick and (" (grown in " .. math.ceil((intent.ready_at - tick) / 60) .. " s)") or ""
  return intent.text .. wait
end

-- The candidates of a snapshot, in order: local triggers, then lab technologies (fewest packs not yet
-- automated, cheapest, then name), then imports; hidden, travel, unsupported and skipped ones left out.
local function candidates(snap)
  local automated = snap.automated or {}
  local local_triggers, labs, imports = {}, {}, {}
  for _, t in ipairs(snap.triggers or {}) do
    local verb = VERBS[t.type]
    if verb and not t.hidden and not t.travel then
      if t.ok then
        local_triggers[#local_triggers + 1] = {kind = "trigger", key = "trigger:" .. t.tech, tech = t.tech, action = verb,
          target = t.target, ready_at = t.ready_at, tier = t.tier or 0,
          text = verb .. " " .. tostring(t.target) .. " -> " .. t.tech}
      elseif t.needs then
        imports[#imports + 1] = {kind = "import", key = "import:" .. t.tech, tech = t.tech, needs = t.needs,
          text = "import " .. table.concat(t.needs, ", ") .. " -> " .. t.tech}
      end
    end
  end
  for _, l in ipairs(snap.labs or {}) do
    if not l.hidden and not l.travel then
      if l.needs then
        imports[#imports + 1] = {kind = "import", key = "import:" .. l.tech, tech = l.tech, needs = l.needs,
          text = "import " .. table.concat(l.needs, ", ") .. " -> " .. l.tech}
      else
        local missing, seen = {}, {}
        for _, p in ipairs(l.packs or {}) do
          if not automated[p] and not seen[p] then seen[p] = true; missing[#missing + 1] = p end
        end
        table.sort(missing)
        local cost = (l.units or 0) * #(l.packs or {}) * (l.time or 0)
        local c = {tech = l.tech, missing = #missing, cost = l.to_goal or cost, tier = l.tier or 0}
        if #missing > 0 then
          c.kind, c.key, c.pack = "automate", "automate:" .. missing[1], missing[1]
          c.text = "automate " .. missing[1] .. " -> " .. l.tech
        else
          c.kind, c.key, c.text = "research", "research:" .. l.tech, "research " .. l.tech
        end
        labs[#labs + 1] = c
      end
    end
  end
  -- By progress tier (world's progress_tiers: 2 opens something new here, 1 leads to such a technology, 0
  -- the rest), then for labs the fewest packs not yet automated, then the cost still to go to the nearest
  -- tier-2 technology (its own cost when it leads to none), then name.
  table.sort(local_triggers, function(a, b)
    if a.tier ~= b.tier then return a.tier > b.tier end
    return a.tech < b.tech
  end)
  table.sort(labs, function(a, b)
    if a.tier ~= b.tier then return a.tier > b.tier end
    if a.missing ~= b.missing then return a.missing < b.missing end
    if a.cost ~= b.cost then return a.cost < b.cost end
    return a.tech < b.tech
  end)
  table.sort(imports, by_name)
  local out = {}
  for _, list in ipairs({local_triggers, labs, imports}) do
    for _, c in ipairs(list) do
      c.missing, c.cost, c.tier = nil, nil, nil
      -- (Two technologies wanting the same pack automated: one candidate, the first.)
      if not (c.kind == "automate" and out[c.key]) then
        out[#out + 1] = c
        out[c.key] = true
      end
    end
  end
  for _, c in ipairs(out) do out[c.key] = nil end
  return out
end

-- The intent from `list` (candidates in order): the current one (`current`, a key) while still there when
-- it's a trigger, automate or research, or an import with nothing doable here before it; else the first.
-- What `skip` names is left out.
local function pick(list, current, skip)
  local left = {}
  for _, c in ipairs(list) do
    if not (skip and skip[c.key]) then left[#left + 1] = c end
  end
  if current then
    for _, c in ipairs(left) do
      if c.key == current and (KEEP[c.kind] or left[1].kind == "import") then return c end
    end
  end
  return left[1] or {kind = "idle", key = "idle", text = "nothing left to do here"}
end

-- The next intent for `snap` = {tick, current (the key chosen last time, or nil), automated (set of items
-- goals already make), skip (keys given up on here), triggers, labs} (world.frontier_facts' shape). Pure:
-- the same snapshot gives the same intent.
function M.choose(snap)
  return pick(candidates(snap), snap.current, snap.skip)
end

-- The world part of a revision ("<world rev>|<goals>").
local function world_part(rev) return tostring(rev):match("^([^|]*)") end

-- The cached intent for `key` (force, surface, home) at revision `rev` ("<world rev>|<goals>"), or a new
-- one. The frontier is read (`read()`: a snapshot without tick, current and skip) only when the place or
-- revision moved, REFRESH_TICKS passed or the intent's plants are grown; after a skip the cached candidate
-- list is chosen from again without reading. `cache` is the owner's table in storage. Returns the intent and
-- whether it read.
function M.next(cache, key, rev, tick, read)
  local i = cache.intent
  local fresh = i and cache.key == key and cache.rev == rev and tick < (cache.till or 0) and not (i.ready_at and tick >= i.ready_at)
  if fresh and not cache.again then return i, false end
  if fresh then
    cache.again = nil
    cache.intent = pick(cache.list or {}, nil, cache.skip)
    return cache.intent, false
  end
  -- (What was given up on is tried again once research, goals or the place changed; what this world can't
  -- do (sticky) only once research did.)
  if cache.key ~= key then cache.skip = nil
  elseif cache.rev ~= rev and cache.skip then
    local keep = {}
    for k, v in pairs(cache.skip) do
      if v.sticky and v.world == world_part(rev) then keep[k] = v end
    end
    cache.skip = next(keep) and keep or nil
  end
  local snap = read()
  snap.tick = tick
  local list = candidates(snap)
  i = pick(list, cache.key == key and i and i.key or nil, cache.skip)
  cache.key, cache.rev, cache.till, cache.intent, cache.list, cache.again = key, rev, tick + M.REFRESH_TICKS, i, list, nil
  return i, true
end

-- Gives up on the intent `key` here (the executor can't do it: an unsupported trigger, a blocked goal):
-- left out until research, goals or the place change (`sticky`: until research or the place does), and
-- chosen from the cached candidates again on the next call. Returns whether `why` is new for this key
-- (then it's worth telling the owner).
function M.skip(cache, key, why, sticky)
  cache.skip = cache.skip or {}
  cache.skip[key] = {why = why, sticky = sticky or nil, world = world_part(cache.rev)}
  cache.again = true
  cache.told = cache.told or {}
  if cache.told[key] == why then return false end
  cache.told[key] = why
  return true
end

local function cache_of(owner)
  storage.milestones = storage.milestones or {}
  local cache = storage.milestones[owner] or {}
  storage.milestones[owner] = cache
  return cache
end

-- Forgets the owner's choice (keep-busy turned off, the player removed).
function M.forget(owner)
  if storage.milestones then storage.milestones[owner] = nil end
end

-- The intent for the owner's engineer around `center`: goals of its (ACTIVE or COMPLETE, this surface)
-- count as automated. Owner-scoped in storage.milestones[owner].
function M.current(rec, center, goal_list)
  local e = rec.entity
  local force, surface = e.force, e.surface
  local automated, names = {}, {}
  for _, g in ipairs(goal_list or {}) do
    if g.item and g.surface == surface.name and (g.status == "ACTIVE" or g.status == "COMPLETE") and not automated[g.item] then
      automated[g.item] = true
      names[#names + 1] = g.item
    end
  end
  table.sort(names)
  -- (The place is the key, so the current target carries over a change of goals; the goals move the revision.)
  local key = force.index .. ":" .. surface.index .. ":" .. math.floor(center.x) .. "," .. math.floor(center.y)
  local rev = world.rev(force, surface) .. "|" .. table.concat(names, ",")
  return M.next(cache_of(rec.owner), key, rev, game.tick, function()
    local snap = world.frontier_facts(force, surface, center)
    snap.automated = automated
    return snap
  end)
end

-- Skips `key` for the owner's engineer (M.skip on its cache).
function M.skip_for(rec, key, why, sticky)
  return M.skip(cache_of(rec.owner), key, why, sticky)
end

return M
