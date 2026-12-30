-- Which route keep-busy takes (vanilla build order or general goals) and the general route: route, goal_making, autonomous rates, reconcile_science (goal science), carry_out, general, settle.

local words = require("scripts.words.init")
local base_supply = require("scripts.job.base_supply")
local util = require("scripts.core.util")
local core_labs = require("scripts.core.labs")
local crafts = require("scripts.crew.crafts")
local sorted = require("scripts.core.sorted")
local triggers = require("scripts.crew.triggers")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local pollution = require("scripts.auto.pollution")
local ap_core = require("scripts.auto.autopilot_core")
local ap_helpers = require("scripts.auto.autopilot_helpers")
local ap_decide = require("scripts.auto.autopilot_decide")
local by_type = require("scripts.core.built")
local reach = require("scripts.knowledge.reach")
local made_here = require("scripts.knowledge.made_here")
local ap_steps = require("scripts.auto.autopilot_steps")
local block_goal = require("scripts.production.block_goal")
local state = ap_core.state
local tell = ap_core.tell
local H = ap_helpers.H
local goal_work = ap_decide.goal_work
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- The first item of the fixed opening's standing steps (drills, furnaces, chest) that isn't held and can't be made here
-- (knowledge/reach: recipes and what is near home), or nil.
local function lacking(rec)
  local s, e, w = state(rec), rec.entity, M.survey(rec)
  local need = {}
  local function add(item, n) need[item] = (need[item] or 0) + n end
  for _, goal in ipairs(ap_steps.BASE) do
    local short = goal.target - (w.count[ap_core.key(goal)] or 0)
    local replaced = (goal.ore == "coal" and w.count.coal_belt) or (goal.kind == "pair" and (s.ore_plan or s.lines_work))
    if short > 0 and not replaced then
      -- (The coal drills fuel the opening: where coal isn't the fuel, hand-chopping can't keep its burners going.)
      if goal.ore == "coal" and goals.fuel_item(e.surface, e.force) ~= "coal" then return "coal" end
      add(ap_core.DRILL, short)
      if goal.kind == "pair" then add(ap_core.FURNACE, short) end
      if goal.kind == "chest" then add(ap_core.CHEST, short) end
    end
  end
  local ctx
  for _, item in ipairs(sorted.keys(need)) do
    if e.get_item_count(item) < need[item] then
      ctx = ctx or reach.context(e.force, e.surface, M.search_center(rec))
      if not reach.makeable(ctx, item) then return item end
    end
  end
end

-- Whether the start is behind: the labs have worked past the first pack (a technology taking two kinds is researched).
local function past_start(force)
  for _, tech in pairs(force.technologies) do
    if tech.researched and #tech.research_unit_ingredients >= 2 then return true end
  end
  return false
end

-- Said once: why the fixed opening isn't taken here.
local function no_opening(rec, s, why)
  if s.opening_told or not (storage.keep_busy or {})[rec.id] then return end
  s.opening_told = true
  tell(rec, "The usual starting base can't be built here (" .. why .. "), so I work from what this base can make.")
end

-- The fixed opening ("vanilla") is for a start on Nauvis: where its own ore lines stand (or are being built) it goes on, as it
-- grows them; elsewhere until the start is behind (for good), and only while what it still needs can be had here. Else the
-- general route. Asked on every decision, so kept until research (or mods: events_boot) changes.
function P.route(rec)
  if not ap_core.on_nauvis(rec) then return "general" end
  local s, e = state(rec), rec.entity
  local absent = ap_steps.lacking_prototype()
  if absent then
    no_opening(rec, s, "this game has no " .. absent)
    return "general"
  end
  if s.past_opening then return "general" end
  local stamp = e.surface.index .. "|" .. M.milestones.research_rev(e.force) -- (no key of the save)
  local opening = s.opening
  if not opening or opening.stamp ~= stamp then
    if not (s.ore_plan or s.lines_work) and past_start(e.force) then
      s.past_opening = true
      tell(rec, "This base is past its start, so I work from what it can make.")
      return "general"
    end
    if not rec.adopted then return "vanilla" end
    opening = {stamp = stamp, lacking = lacking(rec)}
    s.opening = opening
    if opening.lacking then no_opening(rec, s, "no " .. opening.lacking .. " to be had") end
  end
  return opening.lacking and "general" or "vanilla"
end

-- The first pack of `tech` that nothing here makes, holds or has in a lab, or nil.
local function unmade(rec, w, tech)
  local e = rec.entity
  for _, i in ipairs(tech.research_unit_ingredients) do
    local pack = i.name
    local goal = M.goal_making(rec, pack)
    local there = e.get_item_count(pack) > 0 or #cells.holding(rec, pack) > 0 or (goal and goal.status ~= "BLOCKED")
      or (pack == "automation-science-pack" and next(w.red_labs or {}) ~= nil)
      -- (Machines here make it, or that isn't known yet.)
      or made_here.of(e.surface, e.force, pack) ~= false
    if not (there or core_labs.holding(e.surface, e.force, pack)) then return pack end
  end
end

-- Keep-busy's own goals off Nauvis start at this rate (per minute).
P.GENERAL_RATE = 5

-- A goal of the engineer's on this surface making `item` (not cancelled): the active or complete one
-- first, the owner's before keep-busy's.
function P.goal_making(rec, item)
  local best, best_rank
  for _, g in ipairs(goals.here(rec)) do
    -- (Scale goals (reconcile_science) are extras: never the goal that makes the pack.)
    if g.item == item and g.status ~= "CANCELLED" and not M.is_scale(g) then
      local rank = (goals.running(g) and 0 or 2) + (g.origin == "PLAYER" and 0 or 1)
      if not best_rank or rank < best_rank then best, best_rank = g, rank end
    end
  end
  return best
end

-- What keep-busy's own science goal for `pack` makes per minute for `labs` labs researching `tech`: the labs' use (cells.science_rate),
-- GENERAL_RATE for what isn't a pack of the technology.
function P.autonomous_rate(rec, w, tech, pack)
  return tech and cells.science_rate(rec, w, tech, pack) or M.GENERAL_RATE
end

-- The rate per minute of the goals keep-busy added for `item` on this surface (not cancelled or blocked).
function P.autonomous_total(rec, item, without_scale)
  local total = 0
  for _, g in ipairs(goals.here(rec)) do
    if g.item == item and g.origin ~= "PLAYER" and g.status ~= "CANCELLED" and g.status ~= "BLOCKED"
        and not (g.superseded and g.status == "PAUSED")
        and not (without_scale and M.is_scale(g)) then total = total + g.rate end
  end
  return total
end

-- Whether the owner has a goal of their own for `item` here (not cancelled): keep-busy never sizes or adds anything for that item.
function P.player_goal_for(rec, item)
  for _, g in ipairs(goals.here(rec)) do
    if g.item == item and g.origin == "PLAYER" and g.status ~= "CANCELLED" then return true end
  end
  return false
end

-- Keep the packs keep-busy's own goals make equal to what the labs at work on `tech` use (their summed speeds): called while a pack goal runs
-- and the lab research is the target. The first goal was sized for the labs there were; when the labs use more while nothing of it is built,
-- it is planned again at the whole rate (with its extra goals that aren't built either); once built, one more goal of the difference is added
-- under its own tag (an autonomous one: never the owner's, whatever rate key it would have). Tried once per size wanted.
P.SCALE_BACKOFF = 3600
P.SCALE_MAX = 8 -- scale goals per pack, cancelled ones counted
function P.is_scale(g) return g.tag and g.tag:find("^scale") ~= nil end
function P.reconcile_science(rec, w, tech)
  if not tech then return end
  local s, surface = state(rec), rec.entity.surface.name
  -- (`science_sized`: per surface and pack, what was last asked and when; old marks may lack fields.)
  if type(s.science_sized) ~= "table" then s.science_sized = {} end
  for _, i in ipairs(tech.research_unit_ingredients or {}) do
    local pack = i.name
    local base = M.goal_making(rec, pack)
    if base and base.origin ~= "PLAYER" and goals.running(base) and not M.player_goal_for(rec, pack) then
      -- The scale goals for the pack here: one the owner paused or cancelled (ours are marked `replaced` when we replace them) is final.
      local scales, pending, final, n = {}, nil, false, 0
      for _, g in ipairs(goals.here(rec)) do
        if M.is_scale(g) and g.item == pack then
          n = n + 1
          if g.status == "PAUSED" and g.paused_from ~= "BLOCKED" or (g.status == "CANCELLED" and not g.replaced) then final = true end
          if g.status ~= "CANCELLED" then
            scales[#scales + 1] = g
            -- (Nothing placed yet, or blocked: it can still be replaced without abandoning a built column.)
            -- (Only one with nothing placed: a built goal that later blocked is left to the autonomous goals' own retry, never cancelled here.)
            if not g.block and (g.status == "BLOCKED" or g.status == "ACTIVE") then pending = g end
          end
        end
      end
      local want = M.autonomous_rate(rec, w, tech, pack)
      local needed = want - M.autonomous_total(rec, pack)
      -- (Nothing of the goal itself built: sized again whole, never a small line beside one that isn't there yet.)
      -- (A blocked one goes the way below: it is tried again on the backoff.)
      local whole = not base.block and base.status == "ACTIVE"
      if needed > 0 and not final and (whole or pending or n < M.SCALE_MAX) then
        local key = surface .. "|" .. pack
        local mark = type(s.science_sized[key]) == "table" and s.science_sized[key] or {}
        -- Tried again when the rate wanted changes or after a backoff that doubles each time it stays short (a blocked goal is not planned
        -- again every decision).
        local tries = mark.want == needed and (mark.tries or 0) or 0
        local wait = M.SCALE_BACKOFF * 2 ^ math.max(tries - 1, 0)
        if (mark.want ~= needed or (game.tick - (mark.tick or 0) >= wait and tries < 6)) and goals.planned(rec, pack, needed) then
          local rate, ok, added = needed, true, nil
          -- (The goal sized again whole, once per size: it takes the old one's place only if it can be made, else the difference
          -- is added beside it, the way below.)
          if whole and tries == 0 then
            rate = needed + base.rate
            for _, g in ipairs(scales) do
              if not g.block and g.status == "ACTIVE" then rate = rate + g.rate end
            end
            ok, added = pcall(goals.add, rec, pack, rate, "AUTONOMOUS")
            if not ok then util.unexpected("goal " .. pack, added) end
            if ok and added and added.status == "ACTIVE" then
              goals.cancel(rec.id, base, true)
              for _, g in ipairs(scales) do
                if not g.block then goals.cancel(rec.id, g, true) end
              end
            else
              if ok and added then goals.cancel(rec.id, added, true) end
              added = nil
            end
          end
          local again = added ~= nil -- (planned whole)
          if not again then
            local tag = "scale" .. (n + 1)
            rate = needed
            if pending then
              -- A scale goal with nothing built is replaced at the rate that makes up the difference (its own counted when it was active).
              rate = needed + (pending.status == "ACTIVE" and pending.rate or 0)
              goals.cancel(rec.id, pending, true)
            end
            -- (A built one stays as it is: the difference is a further scale goal with its own index.)
            ok, added = pcall(goals.add, rec, pack, rate, "AUTONOMOUS", nil, tag)
            if not ok then util.unexpected("goal " .. pack, added) end
            if ok and added then added.tag = tag end
          end
          s.science_sized[key] = {want = needed, tick = game.tick, tries = tries + 1}
          if ok and added and added.status == "ACTIVE" then
            tell(rec, "Next: the labs use " .. util.rate_text(want) .. " of " .. pack .. ": making " .. util.rate_text(rate) .. (again and "." or " more."))
          end
        end
      end
    end
  end
end

-- Carries out a milestone intent: a job, or nil, what it waits for, and why it gives up on it here (then
-- M.general skips it and chooses again) with a code when there is one (unlock.lua's, CANCELLED, CANT: not by itself), and what
-- the owner is asked to bring, and what the owner has to do about it.
function P.carry_out(rec, w, intent)
  local s, force = state(rec), rec.entity.force
  local tech = intent.tech and force.technologies[intent.tech]
  if intent.kind == "trigger" then
    if not tech or tech.researched then return nil, intent.tech .. " is researched" end
    local action, why, code = M.unlock.advance(rec, w, tech, H)
    if action then return action end
    return nil, why, code and why or nil, code
  elseif intent.kind == "automate" then
    -- (A goal for it the owner or the model cancelled here (keep-busy's own too): never added again. Only the
    -- cancel tool marks that: a goal the planner dropped itself (replanned, blocked and replaced) is not a refusal.)
    for _, g in ipairs(goals.here(rec)) do
      if g.item == intent.pack and g.owner_cancelled and g.status == "CANCELLED"
          and not M.goal_making(rec, intent.pack) then
        return nil, nil, "you cancelled the goal for " .. intent.pack .. ": say so if you want it again", "CANCELLED", nil,
          "say if you want the goal for " .. intent.pack .. " again (you cancelled it)"
      end
    end
    -- Through the goal ledger: the owner's goal for the pack is reused (never replanned, unpaused or
    -- replaced); keep-busy's own is added once, and planned again once per change of research or goals
    -- while blocked.
    local goal = M.goal_making(rec, intent.pack)
    local rev = (storage.milestones and storage.milestones[rec.id] or {}).rev
    s.replanned = s.replanned or {}
    if not goal or (goal.origin ~= "PLAYER" and goal.status == "BLOCKED" and s.replanned[intent.pack] ~= rev) then
      local hold = pollution.hold(rec, M.search_center(rec))
      if hold then return nil, pollution.HOLDING .. hold end
      local rate = intent.rate or M.autonomous_rate(rec, w, tech, intent.pack)
      local hung = block_goal.by_itself.auto(rec, intent.pack, rate, M.STALL_TICKS)
      if not hung and not goals.planned(rec, intent.pack, rate) then return nil, {code = "planning_pack", item = intent.pack} end
      s.replanned[intent.pack] = rev
      if hung == "wait" then return nil, {code = "waiting_to_hang", item = intent.pack} end
      local ok, added = true, hung
      if not hung then ok, added = pcall(goals.add, rec, intent.pack, rate, "AUTONOMOUS") end
      if not ok then util.unexpected("goal " .. intent.pack, added) end
      if not ok then return nil, nil, "can't plan " .. intent.pack .. ": " .. tostring(type(added) == "table" and added.message or added), "CANT" end
      goal = added
      if goal.status == "ACTIVE" then tell(rec, "Next: automating " .. intent.pack .. " (" .. util.rate_text(rate) .. ") for " .. intent.tech .. ".") end
    end
    if goals.running(goal) then
      return nil, {code = "automating_pack", item = intent.pack, goal = goal.id, status = goal.status:lower()}
    end
    if goal.origin == "PLAYER" then
      return nil, nil, "your goal for " .. intent.pack .. " is " .. goal.status:lower() .. "; left as it is", "CANT", nil,
        goal.status:find("^PAUSED") and ("resume the goal for " .. intent.pack .. " (it is paused)") or nil
    end
    -- (Blocked on something from another planet: the owner is asked, with the goal's item, count and source.)
    local a = goal.ask_owner
    if a and goals.blocked_by(goal, "NEEDS_IMPORT") then
      return nil, nil, intent.pack .. " can't be automated yet: " .. tostring(goal.reason), "NEEDS_IMPORT",
        {items = prototypes.item[a.item] and {a.item} or {}, fluids = not prototypes.item[a.item] and {a.item} or nil,
          count = a.count, planets = a.planets, what = intent.pack .. " (goal " .. goal.id .. ")"}
    end
    return nil, nil, intent.pack .. " can't be automated yet: " .. tostring(goal.reason), "CANT"
  elseif intent.kind == "research" then
    if not tech or tech.researched then return nil, intent.tech .. " is researched" end
    -- The technology first, then a lab that takes all its packs; the force's research is never reordered: another under way
    -- (the owner's) has the labs filled for it (cells.in_lab), unless nothing here makes what it takes.
    local current = force.current_research
    if current and current.name ~= tech.name then
      local pack = unmade(rec, w, current)
      if pack then
        local why = current.name .. " is being researched and nothing here makes its " .. pack
        if s.under_way_told ~= current.name then
          s.under_way_told = current.name
          tell(rec, why .. ": I carry on with the rest.")
        end
        -- (One keep-busy queued is taken out by itself; anyone else's stands until they move it.)
        return nil, nil, why, "UNDER_WAY", nil, not (rec.own_research or {})[current.name]
          and ("take " .. current.name .. " off the research queue (nothing here makes its " .. pack .. ")") or nil
      end
      tech = current
    end
    M.reconcile_science(rec, w, tech)
    local action, why, stuck = cells.in_lab(rec, w, tech, H, "(keep-busy)")
    if action then return action end
    return nil, why, stuck and why or nil
  elseif intent.kind == "recycle" then
    -- (Nil, nil: the engineer can't do it here, and M.general asks.)
    local action, why = M.salvage.advance(rec, w, intent, H, M.unlock.advance)
    return action, why
  elseif intent.kind == "import" then
    -- (Item names kept as they are for the delivery check; fluids apart, only said.)
    local items, fluids, said = {}, {}, {}
    for _, n in ipairs(intent.needs or {}) do
      if n:sub(1, 2) == "f:" then fluids[#fluids + 1] = n:sub(3); said[#said + 1] = n:sub(3) .. " (fluid)"
      else items[#items + 1] = n; said[#said + 1] = n end
    end
    local why = intent.tech .. " needs " .. table.concat(said, ", ") .. " from another planet"
    for _, n in ipairs(items) do why = why .. goals.outside.far_note(rec, n) end
    if tech and tech.prototype.research_trigger then
      -- (Once what it needs is held, the trigger is tried: hand-crafting takes from the inventory.)
      local held = true
      for _, n in ipairs(intent.needs or {}) do
        if n:sub(1, 2) == "f:" or M.held(rec, n) < 1 then held = false; break end
      end
      if held then
        local action, waiting = M.unlock.advance(rec, w, tech, H)
        if action or waiting then return action, waiting end
      end
      return nil, nil, why, "NEEDS_IMPORT", {items = items, fluids = fluids, what = intent.tech}
    end
    -- A lab technology: its first pack no goal makes here goes through the ledger, whose goal says what to
    -- bring (item, count, source).
    for _, i in ipairs(tech and tech.research_unit_ingredients or {}) do
      local g = M.goal_making(rec, i.name)
      if not (g and goals.running(g)) and made_here.of(rec.entity.surface, rec.entity.force, i.name) == false then
        -- (One figure for every technology waiting on an import: they want the same pack, and none of them can be researched yet.)
        return M.carry_out(rec, w, {kind = "automate", key = intent.key, pack = i.name, tech = intent.tech, text = intent.text,
          rate = M.GENERAL_RATE})
      end
    end
    return nil, nil, why, "NEEDS_IMPORT", {items = items, fluids = fluids, what = intent.tech}
  end
  return nil, nil
end

-- Whether a machine of the engineer's is at work (a hand furnace smelting what's waited for, a drill, a lab).
P.WORKING_TYPES = {furnace = true, ["assembling-machine"] = true, lab = true, ["mining-drill"] = true}
function P.machines_working(rec)
  for t in pairs(M.WORKING_TYPES) do
    for _, entity in pairs(by_type.of(rec, t)) do
      if entity.valid and entity.status == defines.entity_status.working then return true end
    end
  end
  return false
end

-- How many of `item` the engineer has where it can take them: its inventory, its own chests and those given to it.
function P.held(rec, item)
  local n = rec.entity.get_item_count(item)
  for _, chest in ipairs(base_supply.chests_holding(rec, item)) do n = n + chest.get_item_count(item) end
  return n
end

-- What's done toward an intent, for the record: a craft trigger's credited crafts, a goal's id, status and
-- measured output, research progress.
function P.progress_of(rec, intent)
  local force = rec.entity.force
  local tech = intent.tech and force.technologies[intent.tech]
  local trigger = tech and tech.prototype.research_trigger
  if intent.kind == "trigger" and trigger then
    if trigger.type == "craft-item" then return triggers.progress(force, tech.name) .. " of " .. (trigger.count or 1) .. " crafted" end
    return "to " .. (intent.action or "do") .. " " .. tostring(intent.target)
  end
  if intent.kind == "automate" or intent.kind == "import" then
    local g = intent.pack and M.goal_making(rec, intent.pack)
    if g then
      local measured
      for _, t in ipairs(g.tasks or {}) do
        if t.kind == "VERIFY" and t.measured then measured = t.measured end
      end
      return "goal " .. g.id .. " " .. g.status:lower() .. (measured and (", " .. util.rate_text(measured) .. " measured") or "")
    end
  end
  if tech and force.current_research and force.current_research.name == tech.name then
    return "researching, " .. math.floor(force.research_progress * 100) .. "%"
  end
end

-- Keep-busy off Nauvis: its own goals first (built and fed as anywhere), then the next milestone
-- (milestones.lua) carried out (M.carry_out). An intent it can't carry out here is skipped, said once,
-- and another chosen; one needing something from another planet becomes a request to the owner (told once,
-- then waited for). The record (milestones.record) says where it stands: working, waiting (with why),
-- needs_owner or nothing_left; the last two wake the AI once (M.settle).
-- (Codes of things this world can't do until research changes it: skipped till then.)
P.STICKY = {UNSUPPORTED = true, NO_RECIPE = true}
function P.general(rec, w)
  local e = rec.entity
  local r = M.milestones.record(rec.id, e.surface)
  -- Requests: looked at again when research changed (the research revision, not a recomputed world status),
  -- and their delivery looked for now and then. A delivery lets the intent be tried again once per research
  -- revision; whether it was enough shows when it's tried (M.milestones.after).
  local research = M.milestones.research_rev(e.force)
  if r.research_rev ~= research then
    r.research_rev = research
    M.milestones.reopen_all(r)
    r.woken = nil
  elseif next(r.requests) and game.tick >= (r.check_at or 0) then
    r.check_at = game.tick + M.milestones.CHECK_TICKS
    -- (There, and the engineer may take it: held, in the base, or in a pad it may open.)
    local function there(item)
      local have, locked = goals.outside.have(rec, item)
      goals.outside.ask_take(rec, item, have == 0 and locked or nil)
      return have
    end
    for _, key in ipairs(M.milestones.delivered(r, there, research)) do
      M.milestones.unskip(rec.id, key)
      state(rec).replanned = {}
    end
  end
  -- (The fuel drill first: goal work keeps the engineer busy for long stretches, and the drill is what makes its burners' fuel by itself.)
  local action = M.fuel_drill(rec, w)
  if action then return M.settle(rec, r, "working", nil, action) end
  local goal_why
  action, goal_why = goal_work(rec, w, "AUTONOMOUS", true)
  if action then return M.settle(rec, r, "working", nil, action) end
  -- (One goal planned a call: that is the costly part, and a skipped one is kept in storage, so the next call takes the next. Four in
  -- one tick froze the game for seconds after a research finished.)
  do
    local intent = M.milestones.current(rec, M.search_center(rec), goals.here(rec))
    if not intent then
      r.tech, r.input, r.progress, r.next_check = nil, nil, nil, nil
      return M.settle(rec, r, "waiting", "looking over what can be done here")
    end
    if intent.kind == "idle" then
      r.tech, r.input, r.progress, r.next_check = nil, nil, nil, nil
      local waits, cant, again, minutes = M.milestones.set_aside(rec.id, r.requests, game.tick)
      for _, k in ipairs(sorted.keys(r.requests)) do waits[#waits + 1] = M.milestones.request_text(r.requests[k]) end
      if #waits > 0 then
        local asked = table.concat(waits, "; ")
        -- (Work really tried again isn't the owner's to unblock: the engineer waits for it, and what is asked stays asked.)
        if #again > 0 then
          return M.settle(rec, r, "waiting", "trying " .. table.concat(again, ", ") .. " again in about " .. minutes ..
            " min; for the rest, waiting for you to " .. asked)
        end
        if #cant > 0 then asked = asked .. ". Nothing else here can be done by myself: " .. table.concat(cant, "; ", 1, math.min(#cant, 3)) end
        return M.settle(rec, r, "needs_owner", asked)
      end
      local skipped = M.milestones.skipped(rec.id, 3)
      return M.settle(rec, r, "nothing_left", "nothing left it can research or automate here by itself" ..
        (#skipped > 0 and (" (left: " .. table.concat(skipped, "; ") .. ")") or ""))
    end
    -- One that only waits doesn't stop the next ones; what's said, with none of them working, is the first's.
    local first
    for _, each in ipairs(M.to_pursue(rec, intent)) do
      local act, waits = M.pursue(rec, w, r, each, goal_why)
      if act then
        r.target_key, r.woken = r.target_key == each.key and r.target_key or each.key, r.target_key == each.key and r.woken or nil
        return M.settle(rec, r, "working", nil, act)
      end
      if waits and not first then
        first = waits
        first.tech, first.input, first.progress, first.next_check, first.key = r.tech, r.input, r.progress, r.next_check, each.key
      end
      if goals.planned_now(rec.id) then break end
    end
    if first then
      r.tech, r.input, r.progress, r.next_check = first.tech, first.input, first.progress, first.next_check
      -- (A new target waited for: needing the owner later is news again.)
      if r.target_key ~= first.key then r.target_key, r.woken = first.key, nil end
      return M.settle(rec, r, first.state, first.say)
    end
  end
  return M.settle(rec, r, "waiting", "choosing what's next")
end

-- How many intents one decision goes through (planning one is the costly part), how long one may go without giving anything to do
-- before it's set aside (tried again with the other skips), and the gap after which that time starts over.
P.PURSUE, P.STALL_TICKS, P.STALL_GAP = 3, ap_core.STALL_TICKS, 3600

-- `intent` and the next ones, in order. A technology done by doing (a trigger) that nobody asked for goes behind automating a
-- pack of the research under way that no goal makes.
function P.to_pursue(rec, intent)
  local open = M.milestones.open_intents(rec.id)
  local out, listed = {}, {}
  local function add(each)
    if #out < M.PURSUE and not listed[each.key] then listed[each.key] = true; out[#out + 1] = each end
  end
  local current = rec.entity.force.current_research
  if intent.kind == "trigger" and current then
    for _, i in ipairs(current.research_unit_ingredients) do
      local key = "automate:" .. i.name
      local given_up = ((storage.milestones[rec.id] or {}).skip or {})[key]
      if not given_up and not M.goal_making(rec, i.name) and made_here.of(rec.entity.surface, rec.entity.force, i.name) == false then
        add({kind = "automate", key = key, pack = i.name, tech = current.name, text = "automate " .. i.name .. " -> " .. current.name})
        break
      end
    end
  end
  add(intent)
  for _, each in ipairs(open) do add(each) end
  return out
end

-- Whether `intent`, waiting again, has given nothing to do for STALL_TICKS (crafting for it, or its research moving, counts).
local function stalled(rec, intent)
  local s = state(rec)
  s.stall = s.stall or {}
  local t = s.stall[intent.key]
  if not t or game.tick - t.seen > M.STALL_GAP then
    t = {since = game.tick}
    s.stall[intent.key] = t
  end
  t.seen = game.tick
  local progress = intent.kind == "research" and rec.entity.force.research_progress or nil
  if crafts.busy(rec) or progress ~= t.progress then t.since, t.progress = game.tick, progress end
  if (intent.ready_at or 0) > game.tick or pollution.hold(rec, M.search_center(rec)) or #M.milestones.open_intents(rec.id) < 2 then t.since = game.tick end
  return game.tick - t.since >= M.STALL_TICKS
end

-- One go at `intent`: its action, else nil and {state, say} when it waits (nil, nil: given up on, for now).
function P.pursue(rec, w, r, intent, goal_why)
  local e = rec.entity
  r.tech, r.input = intent.tech, intent.pack or intent.target or (intent.needs and table.concat(intent.needs, ", "))
  r.ordinal = M.milestones.ordinal(goals.here(rec), e.surface.name)
  r.next_check = intent.ready_at
  local act, why, give_up, code, ask, owner = M.carry_out(rec, w, intent)
  give_up = give_up and words.say(give_up) -- (kept by milestones and said: as words from here)
  local held = act and pollution.held(rec, act)
  if held then act, why = nil, held end
  r.progress = M.progress_of(rec, intent)
  -- (What the owner brought got it going: said once, and the milestone moved on.)
  local done = M.milestones.after(r, intent.key, ask, function(item) return M.held(rec, item) end)
  if done == "got" then tell(rec, "Got what I asked for (" .. intent.text .. "): carrying on.") end
  if done then r.woken = nil end
  if act then
    if state(rec).stall then state(rec).stall[intent.key] = nil end
    return act
  end
  -- (A recycler step it can't do here: said to the owner once and waited for.)
  if intent.kind == "recycle" and not give_up and not why then
    local step = M.milestones.recycle_step(intent.recycle, M.salvage.standing(rec, intent.recycle.machine))
    if r.told[intent.key] ~= step then
      r.told[intent.key] = step
      tell(rec, "I can't do the next step by myself yet: " .. step .. " (for " .. intent.tech .. ").", true)
      r.woken, r.asked_at = nil, game.tick
    end
    return nil, {state = "needs_owner", say = step}
  end
  if not give_up then
    local say = M.milestones.text(intent, game.tick) .. ((why or goal_why) and (": " .. words.say(why or goal_why)) or "")
    if stalled(rec, intent) then
      state(rec).stall[intent.key] = nil
      if M.milestones.skip_for(rec, intent.key, "nothing to do for it for a while: " .. words.say(why or goal_why or "waiting")) then
        tell(rec, "Setting " .. intent.text .. " aside for now: " .. words.say(why or goal_why or "waiting") .. ".")
      end
      return nil
    end
    -- (The base is at work when a goal of keep-busy's is being built, crafting is queued, the lab runs or
    -- a machine of the engineer's works.)
    local busy = crafts.busy(rec) or goals.has_work(rec, true)
      or (intent.kind == "research" and e.force.current_research ~= nil) or M.machines_working(rec)
    return nil, {state = busy and "working" or "waiting", say = say}
  end
  if ask then
    if M.milestones.request(r, intent.key, ask) == "new" then
      tell(rec, "I need something from another planet: " .. M.milestones.request_text(ask) .. ". I'll carry on once it's here.", true)
      r.woken, r.asked_at = nil, game.tick
    end
    r.check_at = r.check_at or (game.tick + M.milestones.CHECK_TICKS)
  end
  -- (Said once per reason: a skip retried after research says it again only when the reason changed.)
  if M.milestones.skip_for(rec, intent.key, give_up, M.STICKY[code or ""] or code == "NEEDS_IMPORT", code == "CANT", owner)
      and not ask and code ~= "UNDER_WAY" then
    tell(rec, "Leaving " .. intent.text .. " for now: " .. give_up .. ".")
  end
end

-- Sets the record's state and the status line; needing the owner or having nothing left wakes the AI once
-- (an event). `r.woken` is cleared only when the milestone really changes (a new target, a request new or
-- delivered, research), never by a job alone: a finished goal's feeding mustn't wake the AI each cycle.
-- Returns the action (or nil and the status).
function P.settle(rec, r, st, reason, action)
  M.milestones.set_state(r, st, reason, game.tick)
  -- (Nothing left for the same reason as the last time isn't news, whatever was researched meanwhile.)
  if st == "nothing_left" and r.said_left == reason then r.woken = st end
  if (st == "needs_owner" or st == "nothing_left") and r.woken ~= st then
    r.woken = st
    if st == "nothing_left" then r.said_left = reason end
    -- (What it asks for was told as it asked, maybe hours ago while it had other work: that it stands still for it now is news.)
    if st == "needs_owner" and game.tick - (r.asked_at or -3600) >= 3600 then
      tell(rec, "I have nothing else to do here until you " .. reason .. ".", true)
    end
    -- (So its owner has read it: the AI is told so, not to say it again.)
    util.emit(rec.id, st == "needs_owner" and "keep_busy_needs_owner" or "keep_busy_done",
      {surface = rec.entity.surface.name, reason = reason, told_owner = st == "needs_owner" or nil})
  end
  if action then return action end
  return nil, {code = "autopilot_here", reason = reason, needs_owner = st == "needs_owner" or nil}
end

function P.init(facade) M = facade end
return P
