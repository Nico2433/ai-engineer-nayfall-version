-- Text describing a goal and a goal summary.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local words = require("scripts.words.init")
local rates = require("scripts.core.rates")
local util = require("scripts.core.util")
local rank = require("scripts.production.goals_rank")
local ledger = require("scripts.knowledge.goals_ledger")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local machine_off = require("scripts.production.machine_off")

local P = {}

local BY_HAND = "by hand (the engineer carries the inputs)"

function P.init(M, shared)
  local per_s = shared.per_s
  local verified_text = shared.verified_text

  ---------------------------------------------------------------------------
  -- For the AI

  local function task_line(goal, t)
    local task_words = goal_kinds.of(goal).task
    local what = task_words and task_words(t)
    if what then -- (its kind's own)
    elseif t.kind == "RESEARCH" then what = "research " .. t.target
    elseif t.kind == "POWER" then what = "power: an electric network"
    elseif t.kind == "SUPPLY" then what = "supply " .. util.rate_text(t.rate) .. " " .. t.target .. " (" .. tostring(t.text) .. ")"
    elseif t.kind == "BUILD" then
      what = "build " .. (t.count or "?") .. " " .. tostring(t.machine) .. " making " .. t.item .. " (" .. util.rate_text(t.rate) ..
        (t.drills and (", fed by " .. t.drills .. " drills on the ore") or (t.executor == "fluid_line" or t.executor == "fluid_stage") and ", fed by its own pump"
          or t.executor and ", fed by the engineer" or ", can't build these yet") .. ")" .. (t.built and t.built > 0 and (", " .. t.built .. " built") or "")
    else what = "check " .. util.rate_text(t.rate) .. " of " .. t.target .. " over " .. shared.window(goal, t) .. (t.measured and (", now " .. util.rate_text(t.measured)) or "") end
    return "[" .. t.status:lower() .. "] " .. what .. (t.reason and (" (" .. t.reason .. (t.detail and (": " .. words.say(t.detail)) or "") .. ")") or "")
  end

  -- `rec`: the engineer it is told of. A goal of a planet it isn't on says so (`on`): only what stands there goes on by itself.
  function M.describe(goal, full, rec)
    local e = rec and rec.entity
    local away = e and e.valid and e.surface.name ~= goal.surface
    local d = {id = goal.id, item = goal.item, status = goal.status, on = away and goal.surface or nil, origin = goal.origin:lower(), reason = goal.reason,
      from_outside = goal.outside and goal.outside.text,
      ask_owner = goal.status == "BLOCKED" and goal.ask_owner or nil}
    local nxt
    for _, t in ipairs(goal.tasks) do
      if t.status ~= "COMPLETE" and t.kind ~= "SUPPLY" then nxt = nxt or task_line(goal, t) end
    end
    d.next = goal.status == "ACTIVE" and not away and nxt or nil
    -- (No job right now: what it waits for, and for how long.)
    d.waiting = goal.status == "ACTIVE" and away and "waits there until I'm back" or goal.status == "ACTIVE" and goal.waiting and ("waiting: " .. words.waited(words.say(goal.waiting.text)) ..
      (game.tick - goal.waiting.since >= 600 and (" (for " .. math.floor((game.tick - goal.waiting.since) / 3600 * 10 + 0.5) / 10 .. " min)") or "")) or nil
    -- How its machines get their inputs: a line's drills, the main bus's belts, or the engineer carrying them.
    local b = goal.block
    local L = goal.line
    local fitted = b and b.belt and b.belt.fitted
    d.fed = L and L.mode == "belt" and ("by its own drills on a belt (" .. L.drills .. " " .. L.drill .. "s, " .. L.furnaces .. " " .. L.furnace ..
        "s, " .. L.belt .. (L.fuel_by and ("; fuel from " .. L.fuel_by) or "") .. ")" ..
        -- (A row fitted to an irregular patch: its partly covered drills, at its edge, run dry first.)
        (fitted and "; fitted to the patch's shape, so its output drops as its edge drills run dry (each was placed with ore for at least 2 game hours)" or "")) or
      L and "by its own drills" or
      (goal.fluid and ("by its own pump (" .. (goal.fluid.pump_entity:find("^[aeiou]") and "an " or "a ") .. goal.fluid.pump_entity .. " on " .. goal.fluid.fluid .. ", piped to the " .. goal.fluid.machine .. ((goal.fluid.count or 1) > 1 and (", " .. goal.fluid.count .. " of them in a row on one header") or "") .. M.nets_text(goal.fluid) .. ")")) or
      (b and b.bus and "by the main bus") or ((b or goal.no_line) and BY_HAND) or nil
    d.why_by_hand = not goal.line and goal.no_line and words.say(goal.no_line) or nil
    d.not_from_the_bus = goal.not_hung
    local kind = goal_kinds.of(goal)
    if kind.view then kind.view(goal, d) end
    -- Its raw input from a farm goal's chest: the farm is automated, the carrying to the machines is the engineer's (by hand).
    for item, id in pairs(goal.farm_fed or {}) do
      local product = M.farm_item(item)
      local via = product and product ~= item and (" (it grows " .. product .. ", which spoils into " .. item .. " in the harvest chest)") or ""
      local note = item .. " is farmed by goal " .. id .. via .. " (the farm is automated; the engineer carries its harvest to the machines, one batch at a time, by hand)"
      d.fed = (d.fed or "by hand") .. "; " .. note
    end
    -- (A fluid line's diagnosis: a part missing, disconnected, starved, out of fuel, frozen, output full.)
    d.problem = goal.fluid and goal.fluid_problem and words.say(goal.fluid_problem) or goal.belt_problem or (goal.status == "ACTIVE" and goal.short) or d.problem
    local changed = M.recipes_changed(goal)
    if changed then d.problem = changed .. (d.problem and ("; " .. d.problem) or "") end
    local held = machine_off.held(goal)
    if held then d.problem = held .. (d.problem and ("; " .. d.problem) or "") end
    -- A fluid line: the fluid's rate in units a second, as the goal asks for it and as its machine at full speed could
    -- take it (what the line could carry is the pump's; the measured output stays in the VERIFY task, items a minute).
    if goal.fluid then
      local r = prototypes.recipe[goal.fluid.recipe]
      local proto = prototypes.entity[goal.fluid.machine]
      local per_craft = r and rates.yield(r, goal.item, rates.bonus(goal.force, goal.fluid.recipe, proto)) or 1
      local amount
      for _, i in ipairs(r and r.ingredients or {}) do
        if i.type == "fluid" and i.name == goal.fluid.fluid then amount = i.amount end
      end
      if amount and per_craft > 0 and r then
        local function units(items_per_s) return math.floor(items_per_s / per_craft * amount * 100 + 0.5) / 100 end
        local okc, speed = pcall(function() return proto.get_crafting_speed() end)
        local max_crafts = (okc and speed or 1) / r.energy
        d.fluid = {name = goal.fluid.fluid, requested_per_second = units(goal.rate / 60),
          machine_max_per_second = math.floor(max_crafts * amount * 100 + 0.5) / 100, unit = "units/s",
          machines = goal.fluid.count and goal.fluid.count > 1 and goal.fluid.count or nil}
      end
    end
    -- (Built for less than asked: lightning on Fulgora, room for the machines elsewhere.)
    d.rate_capped = goal.capped
    -- A goal asked for per second says the value it was asked, exactly (the minute rate is that times 60).
    if goal.asked_per_second then d.per_second = goal.asked_per_second end
    d.operating, d.beside = goal.operating or d.operating, goal.beside
    -- The target in items a second, and for a plain goal what was measured against it (over the time it has run, five minutes at least once done) (a finished goal says both,
    -- with how it is fed: `verified`). Outposts have their own measure (above); farms and the mall measure something else.
    d.target_per_second = d.per_second or per_s(goal.rate)
    local last = goal.tasks[#goal.tasks]
    if last and last.kind == "VERIFY" and last.measured and not kind.measures_itself then
      d.measured_per_second = per_s(last.measured)
      if goal.status == "COMPLETE" then d.verified = verified_text(goal, last.measured, d.fed) end
      -- (Done, and giving nothing now: what it lacks, looked up as it is asked. It stays done.)
      if goal.status == "COMPLETE" and last.measured == 0 and e and e.valid and not away then
        local lacks = M.lacks(rec, goal, last)
        if #lacks > 0 then d.problem = d.problem or ("it gives nothing now: " .. table.concat(lacks, "; ")) end
      end
    end
    -- (Plants: harvested, never planted; step E.)
    if goal.harvests then
      local text = "it harvests existing " .. table.concat(goal.harvests, ", ") .. " near home and waits for growing ones; nothing plants or replants them"
      if not d.fed then d.fed = "by hand (" .. text .. ")"
      elseif d.fed:find("%)$") then d.fed = d.fed:sub(1, -2) .. ", " .. text .. ")"
      else d.fed = d.fed .. " (" .. text .. ")" end
      d.why_by_hand = d.why_by_hand and (d.why_by_hand .. "; " .. text) or text
    end
    -- (One being built says it as what it waits for.)
    if goal.lost and goal.lost_says and goal.status ~= "ACTIVE" then d.problem = goal.lost_says end
    if goal.ground then d.problem = words.say(goal.ground.why) end
    if full then
      d.tasks = {}
      for _, t in ipairs(goal.tasks) do d.tasks[#d.tasks + 1] = task_line(goal, t) end
      d.plan = goal.trace
      local force = goal.force and game.forces[goal.force]
      d.other_recipes = rank.offer(goal.alternatives, goal.recipe, function(name)
        local r = force and force.recipes[name]
        return r ~= nil and r.enabled
      end)
    end
    return d
  end

  -- `add`'s answer, made before anything is built: a goal nothing else will feed says so, or a model tells its owner the plates
  -- come off their belt. `on_bus`: the engineer has a main bus this goal's machines may stand beside.
  function M.say_by_hand(d, goal, on_bus)
    if goal.kind == "automate" and goal.status == "ACTIVE" and (not d.fed or d.fed == BY_HAND)
        and not (goal_kinds.of(goal).tells_fed or on_bus) then
      d.fed = "by hand (the engineer carries the inputs from the base's chests)"
    end
  end

  -- Compact lines for observe.
  -- Whether `recipe` is one and makes `item` (a farm's or a recycler's BUILD task names its machine, which is a recipe too).
  local function makes(recipe, item)
    local r = prototypes.recipe[recipe]
    for _, p in ipairs(r and r.products or {}) do
      if p.name == item then return true end
    end
    return false
  end

  -- item -> the recipe a standing goal chose for it (its BUILD tasks), on the engineer's surface: its own goals first, then those
  -- of its force's other engineers. A blocked or cancelled goal's choice doesn't count, nor what a block hung from a bus chose.
  function M.chosen_recipes(rec)
    local e, out = rec.entity, {}
    local function read(id)
      for _, goal in ipairs(M.list(id)) do
        if goal.status ~= "BLOCKED" and goal.status ~= "CANCELLED" and goal.surface == e.surface.name then
          for _, t in ipairs(goal.tasks or {}) do
            if t.kind == "BUILD" and t.executor ~= "hung" and t.item and not out[t.item] and makes(t.target, t.item) then
              out[t.item] = t.target
            end
          end
        end
      end
    end
    read(rec.id)
    for _, id in ipairs(util.engineer_order()) do
      local other = storage.engineers[id]
      if other ~= rec and other.entity and other.entity.valid and other.entity.force == e.force then read(id) end
    end
    return out
  end

  function M.summary(owner)
    local out = {}
    for _, goal in ipairs(ledger.book(owner).list) do
      if goal.status ~= "CANCELLED" then
        local d = M.describe(goal, nil, storage.engineers[owner])
        -- Observe is resent with every request: a long reason is cut short (goal status has all of it).
        local reason = goal.reason and goal.status ~= "COMPLETE" and goal.reason or nil
        if reason and #reason > 150 then reason = reason:sub(1, 150) .. "..." end
        local problem = d.problem and #d.problem > 150 and (d.problem:sub(1, 150) .. "...") or d.problem
        out[#out + 1] = goal.id .. " " .. goal.item .. " " .. (d.per_second or per_s(goal.rate)) .. "/s" .. (d.on and (" on " .. d.on) or "") .. ": " .. goal.status:lower() ..
          (d.next and (", next " .. d.next) or "") .. (d.waiting and (", " .. d.waiting) or "") .. (reason and (" (" .. reason .. ")") or "") ..
          (d.verified and (" (" .. d.verified .. ")") or "") ..
          (problem and (" [" .. problem .. "]") or "")
      end
    end
    return #out > 0 and out or nil
  end
end

return P
