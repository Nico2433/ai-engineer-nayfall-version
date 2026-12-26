-- Whether a machine of ours is switched off (`disabled_by_script`): the one file that writes it, and the one that decides. Whoever wants one
-- off asks with its reason (`hold`) and does what it answers; when the reason is over it says so (`free`, `free_all`). What else ends it is
-- decided here (`ended`), when it is asked and again while it lasts (`review`): so no machine stays off with nobody left to start it.
--
-- The reasons: "pollution" (auto/pollution.lua: a drill, the cloud at a nest whose side isn't safe) only for keep-busy's own, never for what a
-- player asked for; "seeds" (production/farm_loop.lua: an arm of a farm's seed loop, by the farm's stock) whoever asked for the farm.
--
-- storage.machines = {off = {[unit] = {entity, owner = engineer id, goal, why, gone = tick it was first seen without a body}},
--   asked = {[unit] = entity}}, `asked`: the drills a player had it put down for no goal.
local parts = require("scripts.knowledge.parts")
local by_planet = require("scripts.crew.by_planet")

local M = {}

-- What the machine says in the game. (By script: a drill has no switch of its own, and taking it down or cutting its power would stop its
-- neighbours or lose its place.)
local LABELS = {pollution = "Paused by the AI engineer: pollution is at an enemy nest and that side isn't safe"}

-- An engineer without a body for this long looks after nothing (its player left, or it can't come back). (A field, so a test can shorten it.)
M.NO_BODY_FOR = 2 * 3600

-- Whose `unit` is: the player's goal it is a part of (true: a player asked for it alone), else false and keep-busy's goal, if any.
local function whose(unit)
  local own
  for _, goal in ipairs(parts.goals_of(unit)) do
    if goal.origin == "PLAYER" then return goal end
    own = own or goal
  end
  return storage.machines.asked[unit] ~= nil, own
end

-- (A save from before this file: the drills keep-busy had paused, kept with the planet each is on.)
local function store()
  local s = storage.machines
  if s then return s end
  s = {off = {}, asked = {}}
  storage.machines = s
  for id, rec in pairs(storage.engineers) do
    for _, at in ipairs(by_planet.everywhere(rec, "pollution_control")) do
      for _, entity in pairs(at.pollution_control.paused or {}) do
        if entity.valid then
          local _, goal = whose(entity.unit_number)
          s.off[entity.unit_number] = {entity = entity, owner = id, goal = goal, why = "pollution"}
        end
      end
      at.pollution_control.paused = nil
    end
  end
  return s
end

-- Why `x` may not be off (any more), in words for its player; nil: it may.
local function ended(x)
  local rec = storage.engineers[x.owner]
  if not rec then return "their engineer was removed" end
  if x.goal and x.goal.status == "CANCELLED" then return "their goal was cancelled" end
  if x.why ~= "pollution" then return nil end
  if not (storage.keep_busy or {})[x.owner] then return "autopilot is off" end
  if whose(x.entity.unit_number) then return "you asked for what they give" end
  local body = rec.entity
  if not (body and body.valid) then
    x.gone = x.gone or game.tick
    return game.tick - x.gone > M.NO_BODY_FOR and "I wasn't there to look after them" or nil
  end
  x.gone = nil
  if body.surface_index ~= x.entity.surface_index then return "I'm not on that planet any more" end
end

local function switch_on(entity, why)
  entity.disabled_by_script = false
  if LABELS[why] then entity.custom_status = nil end
end

-- Engineer `owner` wants `entity` off for `why` (`goal`: whose arm it is, for "seeds"). True when it is off for that; else false and, when it is
-- a player's, the goal they asked for (true: the machine alone).
function M.hold(owner, entity, why, goal)
  local off, unit = store().off, entity.unit_number
  if off[unit] then return off[unit].why == why end
  local x = {entity = entity, owner = owner, goal = goal, why = why}
  if why == "pollution" then
    local theirs
    theirs, x.goal = whose(unit)
    if theirs then return false, theirs end
  end
  if ended(x) then return false end
  off[unit] = x
  entity.disabled_by_script = true
  if LABELS[why] then entity.custom_status = {diode = defines.entity_status_diode.yellow, label = LABELS[why]} end
  return true
end

-- The reason to have `entity` off is over. (Also of one that isn't known here: an arm of a save from before.)
function M.free(entity)
  local off = store().off
  local x = off[entity.unit_number]
  off[entity.unit_number] = nil
  switch_on(entity, x and x.why)
end

-- It is over for all of engineer `owner`'s that are off for `why` (nil: for anything). How many started again.
function M.free_all(owner, why)
  local n, off = 0, store().off
  for unit, x in pairs(off) do
    if x.owner == owner and (not why or x.why == why) then
      off[unit] = nil
      if x.entity.valid then switch_on(x.entity, x.why) n = n + 1 end
    end
  end
  return n
end

-- Lets go of every machine whose hold has ended some other way than by who asked saying so: every pass of the build order's clock, over the
-- machines that are off alone. `tell(rec, n, because)`: once for each engineer and cause, of the drills held for pollution.
function M.review(tell)
  local off, news = store().off, {}
  for unit, x in pairs(off) do
    local because = x.entity.valid and ended(x)
    if because then switch_on(x.entity, x.why) end
    if because or not x.entity.valid then off[unit] = nil end
    local rec = storage.engineers[x.owner]
    if because and rec and x.why == "pollution" then
      local said
      for _, one in ipairs(news) do
        if one.rec == rec and one.because == because then said = one end
      end
      if said then said.n = said.n + 1 else news[#news + 1] = {rec = rec, n = 1, because = because} end
    end
  end
  for _, one in ipairs(news) do tell(one.rec, one.n, one.because) end
end

-- How many drills of engineer `owner` are held off for pollution, or nil.
function M.paused(owner)
  local n = 0
  for _, x in pairs(store().off) do
    if x.owner == owner and x.why == "pollution" and x.entity.valid then n = n + 1 end
  end
  return n > 0 and n or nil
end

-- What `goal` says while some of its drills are held off, in words, or nil.
function M.held(goal)
  local n = 0
  for _, x in pairs(store().off) do
    if x.goal == goal and x.why == "pollution" and x.entity.valid then n = n + 1 end
  end
  if n == 0 then return nil end
  return n .. " of its drills " .. (n == 1 and "is" or "are") .. " switched off while pollution is at an enemy nest and that side isn't safe, so it gives less"
end

-- jobs' place (jobs.on_placed): a drill a player had it put down, for no goal, is theirs.
function M.placed(rec, entity)
  if entity.type ~= "mining-drill" then return end
  local info = rec.job and rec.job.auto
  if info and (info.goal_id or info.origin ~= "PLAYER") then return end
  local asked = store().asked
  for unit, drill in pairs(asked) do
    if not drill.valid then asked[unit] = nil end
  end
  asked[entity.unit_number] = entity
end

-- An engineer removed: what it held off starts again.
function M.forget_engineer(rec) M.free_all(rec.id) end

return M
