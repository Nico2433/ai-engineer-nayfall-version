-- A standing "keep it fed" order (memory.lua's order with `keep`): the labs and burning machines of the force round a point (its x, y, within
-- r tiles) are kept supplied with the packs of the current research and with fuel, whoever built them, autopilot on or off. It reuses
-- autopilot's own steps: the refuelling is `autopilot_upkeep.maintenance` (given the machines found instead of the engineer's own),
-- the packs are taken where production/supply.lua finds them (own, given, then the force's production) and put into every lab that is low.
local util = require("scripts.core.util")
local where = require("scripts.core.where")
local jobs = require("scripts.job.jobs")
local memory = require("scripts.crew.memory")
local supply = require("scripts.production.supply")
local ap_core = require("scripts.auto.autopilot_core")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_upkeep = require("scripts.auto.autopilot_upkeep")
local sorted = require("scripts.core.sorted")
local LAB_LOW = ap_core.LAB_LOW
local P = {}

P.CHECK_TICKS = 300 -- between two looks at the machines of one engineer
P.RADIUS, P.MAX_RADIUS = 60, 200
local LAB_FILL = 50 -- packs of one kind a low lab is filled to (cells' hand feeding gives up to 50 too)
local MAX_LABS = 12 -- labs fed in one trip; the rest next round
local SOURCES = 12 -- most sources one pack is taken from
local FUEL_TYPES = {"boiler", "furnace", "mining-drill", "lab", "assembling-machine", "inserter"}

-- The force's machines of the order on the engineer's surface, by unit number: {labs, burners}.
local function machines(rec, k)
  local e = rec.entity
  if k.surface ~= e.surface.name then return {}, {} end
  local labs, burners = {}, {}
  local found = e.surface.find_entities_filtered{type = FUEL_TYPES, position = {x = k.x, y = k.y}, radius = k.r, force = e.force}
  table.sort(found, function(a, b) return a.unit_number < b.unit_number end)
  for _, m in ipairs(found) do
    if m.valid then
      if m.type == "lab" then labs[#labs + 1] = m end
      if m.get_fuel_inventory() then burners[#burners + 1] = m end
    end
  end
  return labs, burners
end

-- One steps job: the packs of the current research taken from where supply finds them, then put into every lab of `labs` below LAB_LOW
-- (up to LAB_FILL). Nil, why when a pack can't be had; nil when no lab is low.
local function feed_labs(rec, labs)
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
  local steps, avail, short = {}, {}, nil
  for _, item in ipairs(sorted.keys(total)) do
    local held = e.get_item_count(item)
    local left, used = total[item] - held, {}
    avail[item] = held
    for _ = 1, SOURCES do
      if left <= 0 then break end
      local src = supply.find(rec, item, "normal", left, {exclude = used})
      if type(src) ~= "table" then
        if src == "scanning" then short = short or ("looking through the base for " .. item) end
        break
      end
      used[src.unit] = true
      local n = math.min(src.avail or left, left)
      if src.tier == 3 then
        steps[#steps + 1] = {action = "collect", item = item, count = left}
        n = left
      else
        steps[#steps + 1] = {action = "take", item = item, count = n, x = src.x, y = src.y, expect_unit = src.unit}
      end
      left = left - n
      avail[item] = avail[item] + n
    end
    if left > 0 then short = short or ("no " .. item .. " left to take for the labs") end
  end
  local visits = {}
  for _, l in ipairs(lows) do
    local give = math.min(l.n, avail[l.item])
    if give > 0 then
      avail[l.item] = avail[l.item] - give
      visits[#visits + 1] = ap_actions.insert(l.lab, l.item, give)
    end
  end
  if #visits == 0 then return nil, short end
  local job = ap_actions.route(rec, visits, "keeping the labs fed (standing order)")
  for _, step in ipairs(job.args.steps) do steps[#steps + 1] = step end
  job.args.steps = steps
  return job, short
end

-- The action the standing keep-fed orders ask for now, or nil. Looks at most every CHECK_TICKS.
function P.action(rec)
  if not rec.memory or game.tick < (rec.keep_at or 0) then return nil end
  local orders = memory.keeping(rec)
  if #orders == 0 then return nil end
  rec.keep_at = game.tick + P.CHECK_TICKS
  for _, o in ipairs(orders) do
    local what = o.keep.what
    local labs, burners = machines(rec, o.keep)
    local action, why
    if what ~= "fuel" then action, why = feed_labs(rec, labs) end
    if not action and what ~= "labs" and #burners > 0 then
      -- (The same fuel step autopilot runs for its own machines: engineer's stock, chests, the force's production, then mining.)
      local w = {burners = burners, furnaces = {}, plate_chests = {}, loop_drills = {}, count = {}, mine_chests = {}}
      action = ap_upkeep.maintenance(rec, w, true)
    end
    memory.keep_note(rec, o, not action and why or nil)
    if action then return action end
  end
end

-- Starts it when the engineer is free (`busy`: replace.lua's test); autopilot asks `action` itself first when it decides.
function P.tick(busy)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity and rec.entity.valid and rec.memory and not where.aboard(rec) and not busy(rec) then
      local action = P.action(rec)
      if action then
        local ok = pcall(jobs.start, rec, action.kind, action.args)
        if ok and action.describe then rec.job.describe = action.describe end
        return
      end
    end
  end
end

return P
