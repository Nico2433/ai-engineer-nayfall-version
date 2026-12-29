-- Where a goal's site is looked for, a share a call: the one stepping place of the belt line's, fluid line's, outpost's and
-- farm's searches. The engineer's decision calls it, and between decisions every tick does (autopilot.step_searches):
-- `goal.planning` says a search is under way. Each search takes its turn of the tick's budget (util.turn, util.take).
local words = require("scripts.words.init")
local locate = require("scripts.core.where")
local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local lines = require("scripts.production.lines")
local belt_line = require("scripts.production.belt_line")
local fluid_line = require("scripts.production.fluid_line")
local outpost = require("scripts.production.outpost")
local farm = require("scripts.production.farm")
local kits = require("scripts.production.goal_kit")

local P = {}

function P.init(M, shared)
  local keep_out = shared.keep_out

  local function line_site(rec, goal, h)
    local s, L = h.state(rec), goal.line
    local belt = L.mode == "belt"
    local b, code, why
    local looking = "planning the " .. goal.item .. (belt and " belt line" or " line")
    if goal.id and not util.turn(rec.id .. ":" .. goal.id, nil, util.budget_left() >= util.SEARCH_UNITS) then return nil, looking end
    util.take(util.SEARCH_UNITS)
    if belt then b, code, why = belt_line.step(rec, goal, goal.site or locate.home(rec), keep_out(rec, s, h))
    else b, why = lines.place(rec, goal, goal.site or locate.home(rec), keep_out(rec, s, h)) end
    if not (b or code or why) then return nil, looking end
    if not b then return nil, why, true, code end
    goal.block = b goals.touch(goal, rec.id)
    if belt then
      local fuel_from = L.fuel_drills and (" from " .. L.fuel_drills .. " drills on the " .. L.fuel_resource .. " beside its head")
        or " from a chest at its head that I keep filled"
      h.tell(rec, "Building the " .. goal.item .. " belt line on the " .. L.resource .. (b.belt.fitted and " (fitted to the patch's shape)" or "") ..
        ": " .. L.drills .. " " .. L.drill .. "s onto a " ..
        L.belt .. ", " .. L.furnaces .. " " .. L.furnace .. "s taking the ore" .. (L.fuel and (" and " .. L.fuel .. " off it, the " .. L.fuel ..
        fuel_from) or " off it") .. ".")
    else
      h.tell(rec, "Building the " .. goal.item .. " line on the " .. L.resource .. ": " .. L.units ..
        " drill" .. (L.units > 1 and "s" or "") .. " feeding furnaces by themselves.")
    end
    return true
  end

  -- (The claims are read when the search starts and again as the layout is published, and the block is kept in the same tick.)
  local function fluid_site(rec, goal, h)
    local s = h.state(rec)
    local home = goal.site or locate.home(rec)
    local b, code, why = fluid_line.step(rec, goal, home, function(near) return keep_out(rec, s, h, nil, near) end, M)
    if code then return nil, words.say(why), true, code end
    if not b then return nil, "planning the " .. goal.item .. " fluid line" end
    goal.block = b goals.touch(goal, rec.id)
    local F = b.fluid
    h.tell(rec, "Building the " .. goal.item .. " fluid line: " .. (F.pump.entity:find("^[aeiou]") and "an " or "a ") .. F.pump.entity .. " on the " .. F.fluid .. " at " ..
      serpent.line(util.pos(F.pump.position)) .. ", " .. #F.pipes .. " pipe" .. (#F.pipes == 1 and "" or "s") .. " to " .. (F.machine.entity:find("^[aeiou]") and "an " or "a ") ..
      F.machine.entity .. " making " .. goal.item .. ", its output into a chest" ..
      (b.row and #b.row > 0 and (", and " .. #b.row .. " more machine" .. (#b.row == 1 and "" or "s") .. " with their own outputs on the same header") or "") .. ".")
    return true
  end

  local function outpost_site(rec, goal, h)
    local O, s = goal.outpost, h.state(rec)
    local done, code, why = outpost.step(rec, goal, function() return M.keep_out(rec, s, h) end, M)
    if code then
      O.search = nil
      goals.block(rec, goal, code, why)
      return nil, words.say(why) -- (the waiting message's chain takes words yet)
    end
    if not done then return nil, "planning the " .. O.resource .. " outpost" end
    h.tell(rec, string.format("Mining %s: %d %s%s%s (%.2f %s/s) onto a belt into a %s at (%d,%d), %s.", O.resource, O.n, O.drill.item, O.n == 1 and "" or "s",
      O.rows == 2 and " in two shifted rows" or "", O.expect_s, O.product, kits.of(O).chest, math.floor(O.chest.x), math.floor(O.chest.y),
      O.mode == "electric" and ("powered through " .. (O.field_poles + O.line_poles) .. " poles from the network")
        or ("each fed " .. O.fuel .. " off a lane by an inserter, the lane's chest filled by me")))
    goal.evaluated = nil
    return true
  end

  local function farm_site(rec, goal, h) return farm.site_step(rec, goal, h, M) end

  local function kind(goal)
    if goal.outpost then return not goal.outpost.places and outpost_site end
    if goal.farm then return not goal.farm.site and farm_site end
    if goal.block then return nil end
    if goal.line then return line_site end
    if goal.fluid then return fluid_site end
  end

  -- One share of the search for the site of a goal that has none yet: true once it's found (kept in the goal, and said), else
  -- nil, what it waits for and, for a line that can't be built, true and the code (the caller blocks it; an outpost or farm is
  -- blocked here).
  function M.plan_site(rec, goal, h)
    local search = kind(goal)
    if not search then goal.planning = nil return true end
    local done, why, stuck, code = util.during(rec, "deciding_goal", goal, search, rec, goal, h)
    goal.planning = (not done and not stuck and goal.status == "ACTIVE") or nil
    return done, why, stuck, code
  end
end

return P
