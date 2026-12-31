-- A standing "keep it fed" order (memory.lua's order with `keep`): the labs and burning machines of the force round a point (its x, y, within
-- r tiles) are kept supplied with the packs of the current research and with fuel, whoever built them, autopilot on or off. It reuses
-- autopilot's own steps: the refuelling is `autopilot_upkeep.maintenance` (given the machines found instead of the engineer's own),
-- the packs are taken where job/supply.lua finds them (own, given, then the force's production) and put into every lab that is low.
local util = require("scripts.core.util")
local core_labs = require("scripts.core.labs")
local jobs = require("scripts.job.jobs")
local memory = require("scripts.crew.memory")
local supply = require("scripts.job.supply")
local ap_core = require("scripts.auto.autopilot_core")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_upkeep = require("scripts.auto.autopilot_upkeep")
local sorted = require("scripts.core.sorted")
local feed = require("scripts.job.feed")
local feeders = require("scripts.core.feeders")
local stopped = require("scripts.crew.stopped")
local words = require("scripts.words.init")
local LAB_LOW = ap_core.LAB_LOW
local P = {}

P.LOOK = 90 -- ticks between two turns of `tick` (events_ticks)
P.CHECK_TICKS = 300 -- between two looks at the machines of one engineer
local LAB_FILL = 50 -- packs of one kind a low lab is filled to (cells' hand feeding gives up to 50 too)
local MAX_LABS = 12 -- labs fed in one trip; the rest next round
local BURNER_TYPES = {"boiler", "furnace", "mining-drill", "assembling-machine", "inserter", "lab"}

-- The names of the entity prototypes that burn fuel (from the loaded prototypes: no list of machines), built once.
local burner_names
local function burners_by_name()
  if not burner_names then
    burner_names = {}
    for _, t in ipairs(BURNER_TYPES) do
      for name, proto in pairs(prototypes.get_entity_filtered{{filter = "type", type = t}}) do
        if proto.burner_prototype then burner_names[#burner_names + 1] = name end
      end
    end
    table.sort(burner_names)
  end
  return burner_names
end

-- The force's labs and burning machines of the order on the engineer's surface, by unit number: {labs, burners}. Looked up once a tick per
-- order (autopilot's decide asks again in the same tick).
local seen = {tick = -1}
local function machines(rec, k)
  local e = rec.entity
  if k.surface ~= e.surface.name then return {}, {} end
  local key = rec.id .. ":" .. k.x .. "," .. k.y .. "," .. k.r
  if seen.tick == game.tick and seen[key] then return seen[key][1], seen[key][2] end
  if seen.tick ~= game.tick then seen = {tick = game.tick} end
  local at = {x = k.x, y = k.y}
  local labs = core_labs.standing(e.surface, e.force, {position = at, radius = k.r})
  local names = burners_by_name()
  local burners = #names > 0 and e.surface.find_entities_filtered{name = names, position = at, radius = k.r, force = e.force} or {}
  local function by_unit(a, b) return a.unit_number < b.unit_number end
  table.sort(labs, by_unit)
  table.sort(burners, by_unit)
  seen[key] = {labs, burners}
  return labs, burners
end

-- One steps job: the packs of the current research taken from where supply finds them, then put into every lab of `labs` below LAB_LOW
-- (up to LAB_FILL). Nil, why when a pack can't be had; nil when no lab is low. `by`: the player who gave the standing order. Third
-- result: the item and the reason's code, which don't change as a count does; false while the base is still looked through.
local function feed_labs(rec, labs, by)
  local e = rec.entity
  local tech = e.force.current_research
  if not tech then return nil end
  local lows, total = {}, {}
  for _, lab in ipairs(labs) do
    if #lows >= MAX_LABS then break end
    if util.lab_takes(lab.prototype, tech) then
      local inv = lab.get_inventory(defines.inventory.lab_input)
      for _, i in ipairs(tech.research_unit_ingredients) do
        local n = inv and inv.get_item_count(i.name) or 0
        if n < LAB_LOW then
          lows[#lows + 1] = {lab = lab, item = i.name, n = LAB_FILL - n}
          total[i.name] = (total[i.name] or 0) + LAB_FILL - n
        end
      end
    end
  end
  if #lows == 0 then return nil end
  local steps, avail, short, reason, feeds = {}, {}, nil, nil, {}
  -- (A chest with an arm into one of these labs keeps nothing for it: the packs are for them all.)
  for _, lab in ipairs(labs) do feeds[lab.unit_number] = true end
  for _, item in ipairs(sorted.keys(total)) do
    local held = e.get_item_count(item)
    local left, n, looking, refused, _, no = supply.take_steps(rec, item, total[item] - held, steps, {row = "feed", by = by, part = true, feeds = feeds})
    avail[item] = held + n
    if looking and not short then short, reason = {code = "base_unread", item = item}, false end
    if left > 0 and not short then
      short, reason = supply.said(rec, no) or refused or {code = "labs_none_left", item = item}, item .. ":" .. (no and no.code or "none")
    end
  end
  local visits = {}
  for _, l in ipairs(lows) do
    local give = math.min(l.n, avail[l.item])
    if give > 0 then
      avail[l.item] = avail[l.item] - give
      visits[#visits + 1] = ap_actions.insert(l.lab, l.item, give)
    end
  end
  if #visits == 0 then return nil, short, reason end
  local job, why = ap_actions.round(rec, visits, "keeping the labs fed (standing order)", {first = steps})
  if why then return job, why end
  return job, short, reason
end

-- The action the standing keep-fed orders ask for now, or nil. Looks at most every CHECK_TICKS.
function P.action(rec)
  if not rec.memory or stopped.holds(rec, "orders") or game.tick < (rec.keep_at or 0) then return nil end
  local orders = memory.keeping(rec)
  if #orders == 0 then return nil end
  rec.keep_at = game.tick + P.CHECK_TICKS
  for _, o in ipairs(orders) do
    local what = o.keep.what
    local labs, burners = machines(rec, o.keep)
    local action, why, reason, part, waits
    if what ~= "fuel" then action, why, reason = feed_labs(rec, labs, o.by or rec.owner) end
    if not action and what ~= "labs" and #burners > 0 then
      -- (What a belt or a farm's arms feed is left to them, as autopilot does with its own: autopilot_survey.hand_fed.)
      local e, k = rec.entity, o.keep
      local d = k.r + 3
      local arms = feeders.around(e.surface, math.floor(k.x - d), math.floor(k.y - d), math.floor(k.x + d), math.floor(k.y + d), e.force)
      burners = ap_survey.hand_fed(rec, burners, arms, ap_survey.belt_boilers(arms))
      -- (The same fuel step autopilot runs for its own machines: engineer's stock, chests, the force's production, then mining.)
      -- (Drills that fuel each other are left alone, and get one coal once all are out, as keep-busy's. Not `loop_drills`: whose spare
      -- coal is taken for the rest, and these are the player's.)
      local loops, rings = {}, {}
      for _, b in ipairs(burners) do if feed.loop(b, rings) then loops[#loops + 1] = b end end
      local w = {burners = burners, furnaces = {}, plate_chests = {}, loop_drills = {}, loops = loops, rings = rings, count = {}, mine_chests = {}, by = o.by or rec.owner}
      action = ap_upkeep.maintenance(rec, w, true)
      part, waits = w.part, w.waits
      if not why then why, reason = w.short, w.reason end
    end
    -- (One left a while after failing the same way gives the next order its turn, and this one says why.)
    local short = why ~= nil or part
    action = ap_core.open(rec, action)
    memory.keep_note(rec, o, (not action or waits) and why or nil, reason, short)
    if action then return action end
  end
end

-- Starts it when jobs_break gives it the engineer (`unsafe`: replace.lua's); autopilot asks `action` itself first when it decides.
function P.tick(unsafe)
  util.each_engineer("the chest keeping", function(rec)
    if rec.entity and rec.entity.valid and memory.keep_due(rec) and jobs.may_break(rec, "keep_fed") then
      -- (Looked at again at its next turn, and what comes after it goes on meanwhile.)
      if unsafe(rec) then memory.first(rec, "keep").keep.wait = game.tick + P.LOOK return end
      local action = P.action(rec)
      if action then
        -- (Its own job, not the model's: the end goes to autopilot's M.finished, which leaves what keeps failing a while.)
        local whose = {what = action.describe, essential = true, origin = "PLAYER"}
        local ok, err = pcall(jobs.start, rec, action.kind, action.args, whose)
        if ok then
          rec.job.describe = action.describe
        else
          util.unexpected("job " .. action.kind, err)
          jobs.on_auto_finished(rec, {auto = whose, describe = action.describe}, false, type(err) == "table" and err.message or tostring(err))
        end
        return true
      end
    end
  end)
end

return P
