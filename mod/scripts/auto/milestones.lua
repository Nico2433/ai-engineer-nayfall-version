-- Keep-busy's next milestone off Nauvis: what to do next, chosen
-- from the research frontier (world.frontier_facts) by a pure function (`choose`, tested with table
-- fixtures), cached per owner for its force, surface and home so an unchanged world costs no scan.
-- autopilot's M.general carries the intent out (step 4).
--
-- An intent is {kind, key, text, tech, action, target, pack, needs, ready_at}:
-- - trigger: research by doing here (`action` mine/craft/build/produce on `target`; `ready_at` when only
--   growing plants are near home: the tick the first is grown).
-- - automate: make `pack` by machines for the lab technology `tech`.
-- - research: `tech` in a lab, every pack already automated.
-- - recycle: `tech` waits for what only a recycler gives (`recycle`: reach.recycle_for's step), carried out
--   by salvage.lua; what it can't do is asked of the owner (M.recycle_step).
-- - import: `tech` waits for `needs` from elsewhere.
-- - idle: nothing left here.
local world = require("scripts.knowledge.world")
local sorted = require("scripts.core.sorted")
local M = {}

-- How long a choice stands without anything changing (research, home, goals bump it sooner).
M.REFRESH_TICKS = 18000
-- How long before a choice expires its next facts start being made, a step a call.
local AHEAD_TICKS = 7200

local VERBS = {["mine-entity"] = "mine", ["craft-item"] = "craft", ["build-entity"] = "build", ["craft-fluid"] = "produce"}
-- Intents kept while still candidates (an import yields to anything doable here).
local KEEP = {trigger = true, automate = true, research = true}

local function by_name(a, b) return a.tech < b.tech end

-- The intent as said in the status at `tick` (the wait for growing plants counted down then).
function M.text(intent, tick)
  local wait = intent.ready_at and tick and intent.ready_at > tick and (" (grown in " .. math.ceil((intent.ready_at - tick) / 60) .. " s)") or ""
  return intent.text .. wait
end

-- What to do for a recycle intent's step, as said after "waiting for you to".
function M.recycle_step(s, standing)
  local what = "recycle " .. s.from .. " for " .. s.item
  if standing then return what .. " in my " .. s.machine .. ": more than I do by hand" end
  if s.blocker then return "unblock a recycler (" .. what .. "): " .. s.blocker end
  local out = "build a " .. s.machine .. " (" .. s.cost .. ")"
  if s.power then
    out = out .. " powered by " .. s.power .. (s.accumulator and (" and " .. s.accumulator) or "") .. (s.pole and (" on " .. s.pole) or "")
  end
  return out .. " and " .. what
end

local function recycle(tech, step, tier)
  return {kind = "recycle", key = "recycle:" .. tech, tech = tech, recycle = step, tier = tier or 0,
    text = "recycle " .. step.from .. " for " .. step.item .. " -> " .. tech}
end

-- The candidates of a snapshot, in order: local triggers, then lab technologies (fewest packs not yet
-- automated, cheapest, then name), then recycler steps (triggers' before labs'), then imports; hidden, travel, unsupported and skipped ones left out.
local function candidates(snap)
  local automated = snap.automated or {}
  local local_triggers, labs, recycles, lab_recycles, imports = {}, {}, {}, {}, {}
  for _, t in ipairs(snap.triggers or {}) do
    local verb = VERBS[t.type]
    if verb and not t.hidden and not t.travel then
      if t.ok then
        local_triggers[#local_triggers + 1] = {kind = "trigger", key = "trigger:" .. t.tech, tech = t.tech, action = verb,
          target = t.target, ready_at = t.ready_at, tier = t.tier or 0, usable = t.usable,
          text = verb .. " " .. tostring(t.target) .. " -> " .. t.tech}
      elseif t.recycle then
        recycles[#recycles + 1] = recycle(t.tech, t.recycle, t.tier)
      elseif t.needs then
        imports[#imports + 1] = {kind = "import", key = "import:" .. t.tech, tech = t.tech, needs = t.needs,
          text = "import " .. table.concat(t.needs, ", ") .. " -> " .. t.tech}
      end
    end
  end
  for _, l in ipairs(snap.labs or {}) do
    if not l.hidden and not l.travel then
      if l.recycle then
        lab_recycles[#lab_recycles + 1] = recycle(l.tech, l.recycle, l.tier)
      elseif l.needs then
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
  -- tier-2 technology (its own cost when it leads to none), then name. A trigger that unlocks what can be made here at once goes before one
  -- that doesn't.
  local function by_tier(a, b)
    if a.tier ~= b.tier then return a.tier > b.tier end
    if (a.usable or false) ~= (b.usable or false) then return a.usable == true end
    return a.tech < b.tech
  end
  table.sort(local_triggers, by_tier)
  table.sort(recycles, by_tier)
  table.sort(lab_recycles, by_tier)
  table.sort(labs, function(a, b)
    if a.tier ~= b.tier then return a.tier > b.tier end
    if a.missing ~= b.missing then return a.missing < b.missing end
    if a.cost ~= b.cost then return a.cost < b.cost end
    return a.tech < b.tech
  end)
  table.sort(imports, by_name)
  local out = {}
  for _, list in ipairs({local_triggers, labs, recycles, lab_recycles, imports}) do
    for _, c in ipairs(list) do
      c.missing, c.cost, c.tier, c.usable = nil, nil, nil, nil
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
-- it's a trigger, automate or research, or a recycle or import with nothing better before it; else the first.
-- What `skip` names is left out.
local function pick(list, current, skip)
  local left = {}
  for _, c in ipairs(list) do
    if not (skip and skip[c.key]) then left[#left + 1] = c end
  end
  if current then
    for _, c in ipairs(left) do
      if c.key == current and (KEEP[c.kind] or left[1].kind == c.kind) then return c end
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

-- The research part of a revision ("<research rev>/<world rev>|<goals>").
local function world_part(rev) return tostring(rev):match("^([^/|]*)") end

-- What was given up on is tried again, except what is sticky for this research.
local function drop_skips(cache, rev)
  local keep = {}
  for k, v in pairs(cache.skip) do
    if v.sticky and v.world == world_part(rev) then keep[k] = v end
  end
  cache.skip = next(keep) and keep or nil
end

-- The cached intent for `key` (force, surface, home) at revision `rev` ("<research rev>/<world rev>|<goals>"), or a new
-- one. The frontier is read (`read()`: a snapshot without tick, current and skip) only when the place or
-- revision moved, REFRESH_TICKS passed or the intent's plants are grown; after a skip the cached candidate
-- list is chosen from again without reading. `cache` is the owner's table in storage. Returns the intent and
-- whether it read.
function M.next(cache, key, rev, tick, read, step)
  local i = cache.intent
  local fresh = i and cache.key == key and cache.rev == rev and tick < (cache.till or 0) and not (i.ready_at and tick >= i.ready_at)
  if fresh and not cache.again then
    -- (The choice is about to expire: the next facts are made a step a call meanwhile (`step(job)`: one step of
    -- `read`'s, the facts when done), the job kept in `cache`, so no one call does all of it. Research, goals or
    -- the place moving ends the job: that read is made at once, as before.)
    if step and tick >= (cache.till or 0) - AHEAD_TICKS then
      local job = cache.job
      if not (job and job.key == key and job.rev == rev) then job = {key = key, rev = rev}; cache.job = job end
      local snap = step(job)
      if snap then
        cache.job = nil
        snap.tick = tick
        local list = candidates(snap)
        if cache.skip then drop_skips(cache, rev) end
        cache.intent, cache.list = pick(list, i.key, cache.skip), list
        cache.till = tick + M.REFRESH_TICKS
        cache.skip_till = tick + M.REFRESH_TICKS
        return cache.intent, true
      end
    end
    return i, false
  end
  cache.job = nil
  if fresh then
    cache.again = nil
    cache.intent = pick(cache.list or {}, nil, cache.skip)
    return cache.intent, false
  end
  -- (What was given up on is tried again once research, goals or the place changed; what this world can't
  -- do (sticky) only once research did.)
  -- (A skip also ends when the choice expired: a blocked placement or the like is tried again every REFRESH_TICKS, so
  -- one intent stuck for a while never leaves the engineer with nothing but a request to the owner.)
  if cache.key ~= key then cache.skip = nil
  elseif (cache.rev ~= rev or tick >= (cache.skip_till or 0)) and cache.skip then
    drop_skips(cache, rev)
  end
  local snap = read()
  snap.tick = tick
  local list = candidates(snap)
  i = pick(list, cache.key == key and i and i.key or nil, cache.skip)
  cache.key, cache.rev, cache.till, cache.intent, cache.list, cache.again = key, rev, tick + M.REFRESH_TICKS, i, list, nil
  if not cache.skip_till or tick >= cache.skip_till then cache.skip_till = tick + M.REFRESH_TICKS end -- (skips expire on their own clock: unskip's `till = 0` only forces a read)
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

local function cache_of(id)
  storage.milestones = storage.milestones or {}
  local cache = storage.milestones[id] or {}
  storage.milestones[id] = cache
  return cache
end

-- Forgets engineer `id`'s choice: everything when its owner is removed; with `retry` (keep-busy turned off or
-- on: an explicit retry) the choice and skips only, the records kept with their requests reopened (what
-- was told is remembered, so the same request isn't told again).
function M.forget(id, retry)
  local cache = storage.milestones and storage.milestones[id]
  if not cache then return end
  if not retry then storage.milestones[id] = nil; return end
  local records = cache.records
  for _, r in pairs(records or {}) do r.requests, r.state, r.woken = {}, nil, nil end
  storage.milestones[id] = {records = records}
end

---------------------------------------------------------------------------
-- The milestone record (plan step 5): per engineer and surface, what keep-busy is after and how it stands,
-- rendered in observe's build_order (base_progress, doing) and poll (keep_busy_state). Requests: what the
-- owner was asked to bring (an import), kept until delivered, research changes, or an explicit retry.

M.CHECK_TICKS = 300 -- how often an open request looks for the delivery
local TRANSITIONS = 6

-- Items a lab of this game takes, once per load (prototypes only).
local lab_inputs
local function inputs()
  if lab_inputs then return lab_inputs end
  lab_inputs = {}
  for _, e in pairs(prototypes.get_entity_filtered{{filter = "type", type = "lab"}}) do
    for _, i in ipairs(e.lab_inputs or {}) do lab_inputs[i] = true end
  end
  return lab_inputs
end

-- The owner's record for `surface` (by name: a surface's index can be reused), made when missing.
function M.record(id, surface)
  local cache = cache_of(id)
  cache.records = cache.records or {}
  local r = cache.records[surface.name]
  if not r then
    r = {requests = {}, told = {}, transitions = {}}
    cache.records[surface.name] = r
  end
  r.surface_index = surface.index
  return r
end

-- The record on the owner's current surface, or nil (read-only: for observe and poll).
function M.record_of(id, surface)
  local cache = storage.milestones and storage.milestones[id]
  return cache and cache.records and cache.records[surface.name]
end

-- The ordinal of the next lab input to automate here: one more than the distinct lab inputs goals of the
-- owner's (either origin) make on this surface.
function M.ordinal(goal_list, surface_name)
  local seen, n = {}, 0
  for _, g in ipairs(goal_list or {}) do
    if g.surface == surface_name and inputs()[g.item or ""] and (g.status == "ACTIVE" or g.status == "COMPLETE") and not seen[g.item] then
      seen[g.item] = true
      n = n + 1
    end
  end
  return n + 1
end

-- Sets the record's state and reason; a change of state is kept among the last transitions. Returns whether
-- the state changed.
function M.set_state(r, state, reason, tick)
  local changed = r.state ~= state
  r.state, r.reason = state, reason
  if changed then
    r.transitions[#r.transitions + 1] = {tick = tick, state = state, reason = reason}
    while #r.transitions > TRANSITIONS do table.remove(r.transitions, 1) end
  end
  return changed
end

-- A request's text: "bring 14 coal (found on nauvis, vulcanus) for <what>". A request is {items (item names),
-- fluids (fluid names, said only: a fluid can't be handed over), count, planets, what}.
function M.request_text(q)
  local names = {}
  for _, i in ipairs(q.items or {}) do names[#names + 1] = i end
  for _, f in ipairs(q.fluids or {}) do names[#names + 1] = f .. " (fluid)" end
  local planets = q.planets and #q.planets > 0 and (" (found on " .. table.concat(q.planets, ", ") .. ")") or ""
  return "bring " .. (q.count and (q.count .. " ") or "some ") .. table.concat(names, ", ") .. planets .. " for " .. q.what
end

-- Records a request for intent `key`. Returns "new" (not told before in this form: tell the owner), "still"
-- (the same request after a delivery: what came wasn't enough to plan with; the delivered mark is kept), or
-- false (the same request, already told).
function M.request(r, key, q)
  local said = M.request_text(q)
  local old = r.requests[key]
  if old and old.delivered and M.request_text(old) == said then return "still" end
  r.requests[key] = q
  if r.told[key] == said then return false end
  r.told[key] = said
  return "new"
end

-- The requests whose items have come (every item held `count` times, or once with no count, by
-- `held(item)`; item names only, never fluids; a fluid-only request never counts as delivered), not yet
-- marked delivered at research revision `research`. Marks them delivered (kept until asking again shows
-- whether it was enough, M.after) and returns their keys, sorted.
function M.delivered(r, held, research)
  local keys = {}
  for key, q in pairs(r.requests) do
    if q.delivered ~= research and #(q.items or {}) > 0 then
      local ok = true
      for _, item in ipairs(q.items) do
        if held(item) < (q.count or 1) then ok = false; break end
      end
      if ok then keys[#keys + 1] = key end
    end
  end
  table.sort(keys)
  for _, k in ipairs(keys) do r.requests[k].delivered = research end
  return keys
end

-- After intent `key` was tried again: an open request it isn't asked for again in the same form (`ask`: what
-- was asked this time, or nil) is done and removed. Returns "got" when its items are held (`held(item)`,
-- items only) — the owner brought them: said once — "resolved" when it went on without them (research made it
-- local), nil when it's still asked for.
function M.after(r, key, ask, held)
  local q = r.requests[key]
  if not q then return nil end
  if ask and M.request_text(ask) == M.request_text(q) then return nil end
  r.requests[key] = nil
  if #(q.items or {}) == 0 then return "resolved" end
  for _, item in ipairs(q.items) do
    if held(item) < (q.count or 1) then return "resolved" end
  end
  return "got"
end

-- Research changed: every request is looked at again (its delivery mark dropped, so the items held count as
-- a delivery once more; told again only if it changes). Returns whether there were any.
function M.reopen_all(r)
  for _, q in pairs(r.requests) do q.delivered = nil end
  return next(r.requests) ~= nil
end

-- The force's research revision: moved only by research finished or reversed (control.lua), never by a
-- recomputed world status. Requests reopen and sticky skips end when it moves.
function M.research_rev(force)
  return (storage.research_rev or {})[force.index] or 0
end
function M.research_changed(force)
  storage.research_rev = storage.research_rev or {}
  storage.research_rev[force.index] = (storage.research_rev[force.index] or 0) + 1
end

-- Drops every owner's record of a deleted or cleared surface.
function M.forget_surface(surface_index)
  for _, cache in pairs(storage.milestones or {}) do
    for name, r in pairs(cache.records or {}) do
      if r.surface_index == surface_index then cache.records[name] = nil end
    end
  end
end

-- Lets intent `key` be chosen again (a request delivered).
function M.unskip(id, key)
  local cache = cache_of(id)
  if cache.skip then cache.skip[key] = nil end
  cache.till = 0
end

-- The record as observe's base_progress lines.
function M.lines(r, tick)
  if not r then return nil end
  local out = {"state: " .. tostring(r.state or "starting") .. (r.reason and (" (" .. r.reason .. ")") or "")}
  if r.tech then out[#out + 1] = "target: " .. r.tech .. (r.input and (" via " .. r.input) or "") .. (r.ordinal and (", lab input #" .. r.ordinal) or "") end
  if r.progress then out[#out + 1] = "progress: " .. r.progress end
  local keys = sorted.keys(r.requests or {})
  for _, k in ipairs(keys) do out[#out + 1] = "asked the owner: " .. M.request_text(r.requests[k]) end
  if r.next_check and tick and r.next_check > tick then out[#out + 1] = "next check in " .. math.ceil((r.next_check - tick) / 60) .. " s" end
  return out
end

-- The intent for the owner's engineer around `center`: goals of its (ACTIVE or COMPLETE, this surface)
-- count as automated. Engineer-scoped in storage.milestones[id].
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
  local rev = M.research_rev(force) .. "/" .. world.rev(force, surface) .. "|" .. table.concat(names, ",")
  return M.next(cache_of(rec.id), key, rev, game.tick, function()
    local snap = world.frontier_facts(force, surface, center)
    snap.automated = automated
    return snap
  end, function(job)
    job.sliced = true
    local snap = world.frontier_step(job, force, surface, center)
    if snap then snap.automated = automated end
    return snap
  end)
end

-- What was given up on here and why ("<key>: <why>"), sorted, at most `n`.
function M.skipped(id, n)
  local cache = storage.milestones and storage.milestones[id]
  local out = {}
  for k, v in pairs(cache and cache.skip or {}) do out[#out + 1] = k .. ": " .. tostring(v.why) end
  table.sort(out)
  while #out > (n or 3) do table.remove(out) end
  return out
end

-- The sorted keys given up on here that weren't asked of the owner (`requests`: the record's): work that is tried
-- again by itself, not something to wait for the owner on.
function M.skipped_unasked(id, requests)
  local cache = storage.milestones and storage.milestones[id]
  local out = {}
  for k in pairs(cache and cache.skip or {}) do
    if not (requests or {})[k] then out[#out + 1] = k end
  end
  table.sort(out)
  return out
end

-- Skips `key` for the owner's engineer (M.skip on its cache).
function M.skip_for(rec, key, why, sticky)
  return M.skip(cache_of(rec.id), key, why, sticky)
end

return M
