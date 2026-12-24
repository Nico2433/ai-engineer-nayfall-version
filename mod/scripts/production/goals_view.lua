-- Text describing a goal and a goal summary.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local rates = require("scripts.core.rates")
local util = require("scripts.core.util")
local plan = require("scripts.knowledge.plan")
local rank = require("scripts.production.goals_rank")
local ledger = require("scripts.production.goals_ledger")
local goal_kinds = require("scripts.production.goal_kinds")

local P = {}

local BY_HAND = "by hand (the engineer carries the inputs)"

function P.init(M, shared)
  local per_s = shared.per_s
  local verified_text = shared.verified_text

  ---------------------------------------------------------------------------
  -- For the AI

  local function task_line(t)
    local what
    if t.kind == "RESEARCH" then what = "research " .. t.target
    elseif t.kind == "POWER" then what = "power: an electric network"
    elseif t.kind == "SUPPLY" then what = "supply " .. util.rate_text(t.rate) .. " " .. t.target .. " (" .. tostring(t.text) .. ")"
    elseif t.kind == "BUILD" and t.executor == "outpost" then
      what = "build the " .. t.target .. " outpost: drills, a belt and a chest" .. (t.built and t.built > 0 and (", " .. t.built .. " drills built") or "")
    elseif t.kind == "BUILD" and t.executor == "hung" then
      what = "hang a block making " .. t.item .. " from the bus" .. (t.rate > 0 and (" (" .. util.rate_text(t.rate) .. ")") or "")
    elseif t.kind == "VERIFY" and t.outpost then
      what = "measure " .. t.target .. " delivered into the outpost's chest over a game minute" .. (t.measured and (", now " .. t.measured .. "/s") or "")
    elseif t.kind == "BUILD" and t.executor == "recycle" then
      what = "set up a " .. tostring(t.machine) .. " with its power and a chest, fed by hand" .. (t.status == "COMPLETE" and ", done" or "")
    elseif t.kind == "BUILD" and t.executor == "sort" then
      what = "set up a sorting cell (two " .. tostring(t.machine) .. "s, filtered inserters, chests, lightning power" ..
        (t.sci and ", an assembler" or "") .. ")" .. (t.status == "COMPLETE" and ", done" or "")
    elseif t.kind == "VERIFY" and t.recycle then
      what = "collect " .. t.target .. " into the chest by hand-fed recycling" .. (t.measured and (", " .. t.measured .. " so far") or "")
    elseif t.kind == "BUILD" and t.executor == "farm" then
      what = "place a " .. tostring(t.machine) .. " planting " .. t.item .. ", an inserter and a chest for the harvest" ..
        (t.built and t.built > 0 and ", placed" or "")
    elseif t.kind == "VERIFY" and t.farm then
      what = "check " .. t.target .. " reaches the farm's chest" .. (t.loop and " and a seed made from it returns to the tower" or "") ..
        (t.measured and (", " .. t.measured .. " so far") or "")
    elseif t.kind == "BUILD" then
      what = "build " .. (t.count or "?") .. " " .. tostring(t.machine) .. " making " .. t.item .. " (" .. util.rate_text(t.rate) ..
        (t.drills and (", fed by " .. t.drills .. " drills on the ore") or (t.executor == "fluid_line" or t.executor == "fluid_stage") and ", fed by its own pump"
          or t.executor and ", fed by the engineer" or ", can't build these yet") .. ")" .. (t.built and t.built > 0 and (", " .. t.built .. " built") or "")
    elseif t.target == "mall" then what = "check every mall item comes out" .. (t.measured and (", " .. t.measured .. " so far") or "")
    else what = "check " .. util.rate_text(t.rate) .. " of " .. t.target .. " for a minute" .. (t.measured and (", now " .. util.rate_text(t.measured)) or "") end
    return "[" .. t.status:lower() .. "] " .. what .. (t.reason and (" (" .. t.reason .. (t.detail and (": " .. t.detail) or "") .. ")") or "")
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
      if t.status ~= "COMPLETE" and t.kind ~= "SUPPLY" then nxt = nxt or task_line(t) end
    end
    d.next = goal.status == "ACTIVE" and not away and nxt or nil
    -- (No job right now: what it waits for, and for how long.)
    d.waiting = goal.status == "ACTIVE" and away and "waits there until I'm back" or goal.status == "ACTIVE" and goal.waiting and ("waiting: " .. goal.waiting.text ..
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
    if goal.hung then
      d.fed = "from the bus's lines, by a block of machines hung beside it"
      d.now = goal.status == "ACTIVE" and goal.hung.doing or nil
      d.warning = goal.hung.warning
      d.problem = goal.hung.short
    end
    d.why_by_hand = not goal.line and goal.no_line or nil
    -- Its raw input from a farm goal's chest: the farm is automated, the carrying to the machines is the engineer's (by hand).
    for item, id in pairs(goal.farm_fed or {}) do
      local product = M.farm_item(item)
      local via = product and product ~= item and (" (it grows " .. product .. ", which spoils into " .. item .. " in the harvest chest)") or ""
      local note = item .. " is farmed by goal " .. id .. via .. " (the farm is automated; the engineer carries its harvest to the machines, one batch at a time, by hand)"
      d.fed = (d.fed or "by hand") .. "; " .. note
    end
    -- (A fluid line's diagnosis: a part missing, disconnected, starved, out of fuel, frozen, output full.)
    d.problem = goal.fluid and goal.fluid_problem or goal.belt_problem or (goal.status == "ACTIVE" and goal.short) or d.problem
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
    -- An outpost: its rate is items a second (the panel shows it so), how it's fed said by outpost.lua.
    if goal.outpost then
      d.per_second = math.floor(goal.rate / 60 * 100 + 0.5) / 100
      d.fed = M.describe_outpost and M.describe_outpost(goal) or nil
      d.measured_per_second = goal.outpost.measured and math.floor(goal.outpost.measured * 100 + 0.5) / 100 or nil
      d.operating = goal.outpost.operating
    end
    d.operating, d.beside = goal.operating or d.operating, goal.beside
    -- The target in items a second, and for a plain goal what was measured over a minute against it (a finished goal says both,
    -- with how it is fed: `verified`). Outposts have their own measure (above); farms and the mall measure something else.
    d.target_per_second = d.per_second or per_s(goal.rate)
    local last = goal.tasks[#goal.tasks]
    if goal.recycle then
      -- Collected by hand, counted: never a measured rate.
      local R = goal.recycle
      local sorts = (R.sci and ("copper plates that an assembler makes " .. goal.item .. " from") or (goal.item .. " chests"))
      d.fed = R.sort and (R.drilled
          and ("by a sorting cell: a scrap drill drops into the input chest, recyclers and filtered inserters sort it into gears and " .. sorts ..
            "; nothing is carried by hand (the engineer only empties the overflow chests), all of it on lightning power")
          or ("by a sorting cell: the engineer brings scrap by hand into its chest, recyclers and filtered inserters sort it into gears and " .. sorts ..
            "; the scrap is not an automated feed" .. (R.drill_wait and (" (" .. R.drill_wait .. ")") or
              (R.expect_drill and "" or " (no scrap drill: electric-mining-drill isn't available here yet, or no scrap patch is near; a cell built after it is, on a patch's edge, gets one)"))))
        or ("by hand-fed recycling (the engineer feeds " .. R.from .. " into its " .. R.machine .. " and carries the " .. goal.item ..
        " to a " .. R.chest .. "); not an automated line")
      d.gears = R.sort and (R.gears or 0) or nil
      d.collected, d.target_count = R.collected, R.count
      d.why_by_hand = nil
    end
    if last and last.kind == "VERIFY" and last.measured and not goal_kinds.of(goal).measures_itself then
      d.measured_per_second = per_s(last.measured)
      if goal.status == "COMPLETE" then d.verified = verified_text(goal, last.measured, d.fed) end
    end
    -- A farm: planted by its tower; its seeds either come back from the plant or run out.
    local F = goal.farm
    if F then
      local at = F.site and F.site.tower
      d.fed = "planted by a tower (" .. F.tower .. (at and (" at " .. serpent.line(util.pos(at))) or ", not placed yet") .. "); seeds: " ..
        (F.self_seeding and "self-seeding" or (F.seed_goal and ("made by goal " .. F.seed_goal .. ", carried to the tower by hand") or ("finite (" .. (F.seeds_left or 0) .. " " .. F.seed .. " left, about as many harvests)")))
      d.harvested = F.harvested > 0 and F.harvested or nil
      d.chest = F.chest_full
      -- (What the engineer carried from its chest to machines of other goals, by hand.)
      d.carried = F.carried and F.carried > 0 and F.carried or nil
      d.growing = F.growing and F.growing > 0 and F.growing or nil
      d.seeds = F.out_of_seeds
      -- A seed loop, stage by stage: only a returned seed closes it.
      local L = F.loop
      if L then
        d.fed = d.fed:gsub("; seeds: .*$", "; seeds: made from its own " .. L.input .. (L.returned > 0 and "" or " (not proven yet)"))
        d.seed_loop = {planned = true, built = L.built == true, harvested = F.harvested, seed_crafted = L.crafted,
          seed_returned = L.returned, wood_exported = math.max(F.chest_max or 0, 0),
          fuel = L.source and ("drill:" .. L.source.x .. "," .. L.source.y) or "hand"}
      elseif F.no_loop then
        d.seed_loop = {planned = false, why = F.no_loop}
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
    if full then
      d.tasks = {}
      for _, t in ipairs(goal.tasks) do d.tasks[#d.tasks + 1] = task_line(t) end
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
      d.fed = "by hand (the engineer carries the inputs from the base's chests; goals can't take from a belt yet)"
    end
  end

  -- Compact lines for observe.
  -- item -> the recipe a standing goal chose for it (its trace's "item: recipe name" lines), on the engineer's surface: its own
  -- goals first, then those of its force's other engineers. A blocked or cancelled goal's choice doesn't count.
  function M.chosen_recipes(rec)
    local e, out = rec.entity, {}
    local function read(id)
      for _, goal in ipairs(M.list(id)) do
        if goal.status ~= "BLOCKED" and goal.status ~= "CANCELLED" and goal.surface == e.surface.name then
          for _, line in ipairs(goal.trace or {}) do
            local item, recipe = line:match("^([^:]+): recipe ([^ ,]+)")
            if item and not out[item] then out[item] = recipe end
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
