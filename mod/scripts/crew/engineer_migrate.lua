-- What older saves need: engineer ids (schema 2, once), and homes that are of another planet.
local kept = require("scripts.core.kept")
local util = require("scripts.core.util")
local body = require("scripts.crew.engineer_body")
local built = require("scripts.core.built")
local places = require("scripts.knowledge.guard_places")
local job_chain = require("scripts.core.job_chain")
local threat = require("scripts.knowledge.threat")
local gunproto = require("scripts.core.gun_proto")
local M = {}

-- Saves: `storage.schema` 2 is this layout (one record per engineer under its own id, `rec.number`, events addressed by
-- engineer). 0.2.40 and earlier kept the record, and everything else an engineer has, under its owner's player index.
M.SCHEMA = 2

-- Plans made before they carried their surface get it: the one their engineer's body stands on, or died on.
function M.tag_plans()
  for _, rec in pairs(storage.engineers) do
    local name = rec.entity and rec.entity.valid and rec.entity.surface.name or rec.died_on
    local s = rec.auto
    if s and name then
      for _, stored in ipairs({s.plant or false, s.science_spot or false, s.ore_plan or false}) do
        if stored and stored.surface == nil then stored.surface = name end
      end
    end
  end
end

-- A home that isn't of its planet: until 0.2.80 the first building an engineer had ever made, on whichever planet, became its home on the
-- next one too. It is one where a building of another planet stands and none of this one's, or (that building gone since) one with none of
-- its buildings here within HOME_REACH though it built here and elsewhere. Its first building on this planet is its home then; with none,
-- the next decision finds one. A right home is left as it is, so this can run at every change of the mods.
local HOME_REACH = 256

local function mend_home(rec, state, name)
  local surface, home = game.surfaces[name or ""], state and state.home
  if not (surface and home) then return end
  local here, there, near, elsewhere = false, false, false, false
  for _, entity in pairs(built.everywhere(rec)) do
    if entity.valid then
      local away = util.distance(entity.position, home)
      if entity.surface == surface then
        here, near = here or away < 0.1, near or away <= HOME_REACH
      else
        there, elsewhere = there or away < 0.1, true
      end
    end
  end
  if here or not (there or (elsewhere and not near)) then return end
  local first = built.first(rec, surface.index)
  -- (Nothing built here and nothing of elsewhere at that spot: where it stood.)
  if first or there then state.home = first and util.pos(first.position) or nil end
end

function M.mend_homes()
  for _, rec in pairs(storage.engineers) do
    mend_home(rec, rec.auto, rec.auto_at or (rec.entity and rec.entity.valid and rec.entity.surface.name) or rec.died_on)
    for name, state in pairs(rec.auto_by_surface or {}) do mend_home(rec, state, name) end
  end
end

-- A siege under way from 0.2.79 has none of the figures its plan carries now: no rounds held back for it (it held none), and the
-- shots a second and damage of its gun as they are read today, for what a retreat or a run-out says.
local function mend_sieges(rec)
  job_chain.find(rec, function(job)
    local plan = job.plan
    if not (plan and plan.method == "siege" and not plan.mags) then return end -- (only a clear plans a siege)
    plan.mags = 0
    local gun, e = prototypes.item[plan.gun_name or ""], rec.entity
    if gun and prototypes.item[plan.ammo] and e and e.valid then
      local stats = threat.shot_stats(e.force, gunproto.attack(gun), plan.ammo)
      plan.rate, plan.mult = stats.rate, stats.mult
    end
  end)
end

-- The one-time migration (on_configuration_changed, before the GUI and goal migrations), deterministic and idempotent: run
-- twice it changes nothing. The old owner key of an engineer becomes its id (the test owner 0 too), so everything keyed by
-- it (ledgers, queues, milestones, pings, chat, in-flight jobs and paths, planner turns, event cursors) already stands under
-- the right id; ids to come start above every key in use. Records stay the same tables (the pathfinder's requests and jobs
-- refer to them). Derived caches are the caller's to drop.
function M.migrate()
  local top = 0
  -- (An engineer that was there before ids is the one-engineer app's: its conversation, if the app kept one for this save, is the
  -- first engineer's to adopt: `legacy`, told in the roster.)
  local from_old = storage.schema == nil
  for key, rec in pairs(storage.engineers) do
    if from_old and rec.legacy == nil then rec.legacy = true end
    rec.id = rec.id or key
    rec.owner = rec.owner or key
    if rec.id ~= key then util.fail("Engineer " .. tostring(key) .. " is stored under another id: " .. tostring(rec.id)) end
    top = math.max(top, rec.id)
  end
  -- (An id is never given again: not one whose leftovers a ledger or a chat still holds.)
  for name, spec in pairs(kept.KEYS) do
    for key in pairs(spec[2] == "engineer" and storage[name] or {}) do
      if type(key) == "number" then top = math.max(top, key) end
    end
  end
  storage.next_engineer = math.max(storage.next_engineer or 1, top + 1)
  -- Display numbers: #1 is the owner's first.
  local seen = {}
  for _, id in ipairs(body.ids()) do
    local rec = storage.engineers[id]
    seen[rec.owner] = (seen[rec.owner] or 0) + 1
    rec.number = rec.number or seen[rec.owner]
  end
  -- Events are addressed by engineer (what the app reads); an event of an owner without one is nobody's.
  local events = storage.events or {}
  for i = #events, 1, -1 do
    local ev = events[i]
    if ev.engineer == nil then
      local rec = ev.owner ~= nil and storage.engineers[ev.owner]
      if rec and rec.owner == ev.owner then ev.engineer = rec.id else table.remove(events, i) end
    end
  end
  -- Cameras and timelapses follow an engineer, not an owner.
  for _, key in ipairs({"cams", "timelapses"}) do
    for _, c in pairs(storage[key] or {}) do
      if c.engineer == nil and c.owner ~= nil then c.engineer = util.first_engineer(c.owner) end
      c.owner = nil
    end
  end
  -- (Until 0.2.79 the app's cheats setting was kept by owner: each of the owner's engineers starts with it.)
  for _, rec in pairs(storage.engineers) do
    local old = (storage.options or {})[rec.owner]
    if old then rec.app_cheats = old.cheats end
  end
  storage.options = nil
  M.tag_plans()
  M.mend_homes()
  for _, rec in pairs(storage.engineers) do mend_sieges(rec) end
  -- (Until 0.2.80 each engineer kept its own lists of what was attacked and damaged.)
  for _, id in ipairs(body.ids()) do places.take_in(storage.engineers[id]) end
  -- (`died_on` is for one without a body. A save from before still has an old death's on a living engineer.)
  for _, rec in pairs(storage.engineers) do
    if rec.entity and rec.entity.valid then rec.died_on = nil end
  end
  -- (Until 0.3.0 the goals' watch kept a list of its chests on each engineer.)
  for _, rec in pairs(storage.engineers) do rec.outside_chests = nil end
  -- (Until 0.3.0 what a bus refusal was told by was its sentence: told already, whatever it now says.)
  for _, r in pairs(storage.bus_refused or {}) do
    if type(r.said) == "string" and r.said:find(" ", 1, true) then r.said = true end
  end
  storage.schema = M.SCHEMA
end

return M
