-- Rate measurement and evaluation of a goal's machines.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local plan = require("scripts.knowledge.plan")
local fluid_line = require("scripts.production.fluid_line")
local frame = require("scripts.core.frame")
local by_type = require("scripts.core.built")

local mined_out = require("scripts.production.mined_out")
local goal_kinds = require("scripts.production.goal_kinds")

local P = {}

function P.init(M, shared)
  local EVAL_TICKS = shared.EVAL_TICKS
  local VERIFY_SHARE = shared.VERIFY_SHARE
  local VERIFY_TICKS = shared.VERIFY_TICKS
  local round = shared.round

  ---------------------------------------------------------------------------
  -- Status from the world

  -- How much of a goal's product has reached its chest, `n` being what the chest holds now: the rises summed, so what someone takes
  -- out doesn't undo it. `t` is {total, last}; with no `last` this look only sets it. Returns the total.
  function M.arrived(t, n)
    if t.last then t.total = t.total + math.max(0, n - t.last) end
    t.last = n
    return t.total
  end

  -- Where cell i of a column has its machine: an assembler fills the 3x3 cell; a 2x2 furnace sits in its
  -- lower right (in the column's terms, frame.lua's b.m), where the output inserter and the inserter to the
  -- next cell pick up from.
  function M.machine_pos(b, i)
    local c = b.cells[i]
    if b.supply and b.supply.cell == i then return b.supply.position end
    local proto = b.machines and prototypes.entity[b.machines[i]]
    if not proto then return c end
    return frame.at(b.m, c, proto.tile_width % 2 == 0 and 0.5 or 0, proto.tile_height % 2 == 0 and 0.5 or 0)
  end

  -- The recipe a cell's machine is for. A furnace only has one while it smelts, so it's the recipe of the
  -- column cell it stands in; any other furnace (the base's plate furnaces) has none. (`cell`: M.cell_lookup's, for who asks of many.)
  function M.cell_recipe(rec, entity, cell)
    if entity.type == "assembling-machine" and not smelter.is(entity) then
      local r = entity.get_recipe()
      return r and r.name
    end
    if not smelter.is(entity) then return nil end
    local p = entity.position
    if cell then return cell(p) end
    for _, goal in ipairs(M.here(rec)) do
      local b = goal.block
      for i in ipairs(b and b.machines or {}) do
        local at = M.machine_pos(b, i)
        if math.abs(at.x - p.x) < 0.1 and math.abs(at.y - p.y) < 0.1 then return b.recipes[i] end
      end
    end
  end

  -- `cell_recipe` for every furnace of a pass at once: the recipe of the column cell at a position (nil: none), the cells looked up
  -- once. (The first goal's cell wins, as there.)
  function M.cell_lookup(rec)
    local at = {}
    for _, goal in ipairs(M.here(rec)) do
      local b = goal.block
      for i in ipairs(b and b.machines or {}) do
        local p = M.machine_pos(b, i)
        local cell = {x = p.x, y = p.y, recipe = b.recipes[i]}
        for x = math.floor(p.x - 0.1), math.floor(p.x + 0.1) do
          for y = math.floor(p.y - 0.1), math.floor(p.y + 0.1) do
            local k = x .. "," .. y
            at[k] = at[k] or {}
            table.insert(at[k], cell)
          end
        end
      end
    end
    return function(p)
      for _, c in ipairs(at[math.floor(p.x) .. "," .. math.floor(p.y)] or {}) do
        if math.abs(c.x - p.x) < 0.1 and math.abs(c.y - p.y) < 0.1 then return c.recipe end
      end
    end
  end

  -- Whether a machine can run where it stands: on power, or burning fuel (that's maintenance's job).
  function M.hooked_up(m)
    return not m.prototype.electric_energy_source_prototype or m.is_connected_to_electric_network()
  end

  -- The engineer's machines; with `goal`, only its own: those that stand where one of its block's cells has its machine.
  local function machines_of(rec, goal)
    local out, spots = {}, {}
    for i in ipairs(goal and goal.block and goal.block.cells or {}) do spots[i] = M.machine_pos(goal.block, i) end
    if goal and #spots == 0 then return out end
    local function own(entity)
      local p = entity.position
      for _, at in ipairs(spots) do
        if math.abs(at.x - p.x) < 0.6 and math.abs(at.y - p.y) < 0.6 then return entity.surface.name == goal.surface end
      end
      return false
    end
    -- (The survey's group: both types in rec.built's order.)
    local surveyed, types = by_type.surveyed(rec)
    for unit, entity in pairs(surveyed) do
      if (types[unit] == "assembling-machine" or types[unit] == "furnace") and entity.valid and (not goal or own(entity)) then
        out[#out + 1] = entity
      end
    end
    return out
  end

  -- Those of them making `recipe` (another goal's column of the same recipe is that goal's). `among`: the goal's machines, for who
  -- asks of several recipes at once. (The place comes before the recipe: what a furnace is for is found going through every goal's cells.)
  local function cells_of(rec, recipe, goal, among)
    local out, cell = {}, not goal and M.cell_lookup(rec)
    for _, entity in ipairs(among or machines_of(rec, goal)) do
      if M.cell_recipe(rec, entity, cell) == recipe then out[#out + 1] = entity end
    end
    return out
  end

  M.cells_of = cells_of

  -- Output of the goal's machines, in crafts (summed over each machine's own count, so a rebuilt one
  -- doesn't make it go backwards).
  -- The goal's machines making `recipe`: a fluid line's own machine, else the cells of its own block.
  local function goal_machines(rec, goal, recipe, among)
    if goal.fluid then return fluid_line.machines(rec, goal) end
    return cells_of(rec, recipe, goal, among)
  end

  local function sample(rec, goal, among)
    -- A line counts once it's built: a furnace the engineer smelted in by hand on its spot isn't the line.
    if goal.line and not (goal.block and goal.block.placed) then return end
    if goal.block and fluid_line.outlet_for(goal.block, goal.item) then
      -- The product asked for is the fluid in the tanks: counted where it ends up, what each tank gained while it was alone on its machine's
      -- port (crafts' worth), not the machine's own count of crafts. (A goal for an item whose recipe also makes a fluid counts the item.)
      local r = prototypes.recipe[goal.recipe]
      local per = r and plan.makes(r, goal.item) or 1
      local gain, pending = fluid_line.outlet_gain(rec, goal)
      -- (A sample the tick's budget couldn't finish isn't published: the rest comes in a later call.)
      if pending then return end
      if gain and per > 0 then goal.made = goal.made + gain / per end
    else
      for _, m in ipairs(goal_machines(rec, goal, goal.recipe, among)) do
        local unit = tostring(m.unit_number)
        local now = m.products_finished
        local last = goal.units[unit]
        if last and now >= last then goal.made = goal.made + (now - last) end
        goal.units[unit] = now
      end
    end
    local s = goal.samples
    s[#s + 1] = {tick = game.tick, made = goal.made}
    while #s > 2 and s[2].tick <= game.tick - VERIFY_TICKS do table.remove(s, 1) end
  end

  -- Per minute over the last minute (nil until there's a minute of samples).
  local function measured(goal, per_craft)
    local s = goal.samples
    local first, last = s[1], s[#s]
    if not (first and last) or last.tick - first.tick < VERIFY_TICKS - EVAL_TICKS then return nil end
    return (last.made - first.made) * per_craft * 3600 / (last.tick - first.tick)
  end

  local function done(task) return task.status == "COMPLETE" end

  -- A rate a minute as items a second (what the owner is shown), three significant digits: 8.2/min is 0.137/s.
  local per_s = util.per_s

  M.per_second = per_s

  -- "output verified: 0.137/s measured over a minute; target 0.167/s; fed by hand (the engineer carries the inputs)": what a
  -- finished goal says of its output. Pure: `fed` is M.describe's own `fed` string, computed by the caller (the formatter
  -- never calls describe, which calls it for a finished goal).
  local function verified_text(goal, measured_per_minute, fed)
    return "output verified: " .. per_s(measured_per_minute) .. "/s measured over a minute; target " ..
      (goal.asked_per_second or per_s(goal.rate)) .. "/s" .. (fed and ("; fed " .. fed) or "")
  end

  M.verified_text = verified_text

  -- A goal's news: the one place that wakes the AI about one. The owner's goals only; `done`: goal_done, else goal_blocked.
  function M.news(id, goal, result, done)
    if goal.origin ~= "PLAYER" then return end
    util.emit(id, done and "goal_done" or "goal_blocked", {goal = goal.id, item = goal.item, result = result,
      ask_owner = not done and goal.ask_owner or nil})
  end

  -- True the first time `key` comes up for the goal, and not again until `M.over`: what lasts is said once.
  function M.once(goal, key)
    goal.told = goal.told or {}
    if goal.told[key] then return false end
    goal.told[key] = true
    return true
  end

  function M.over(goal, key)
    if goal.told then goal.told[key] = nil end
  end

  -- Why a goal is blocked: each reason's kind (`code`) kept as a list beside the words made of them. What decides anything asks the
  -- list (M.blocked_by), never the words. (`bring`: what the owner could bring instead of the trip, on NEEDS_SPACE_TRAVEL.)
  function M.blocked(goal, blockers)
    local list, texts = {}, {}
    for i, b in ipairs(blockers) do list[i], texts[i] = {code = b.code, bring = b.bring, item = b.code == "NO_INGREDIENT" and b.item or nil}, b.code .. ": " .. b.text end
    goal.status, goal.reason, goal.blockers = "BLOCKED", table.concat(texts, "; "), list
  end

  function M.blocked_by(goal, code)
    for _, b in ipairs(goal.blockers or {}) do
      if b.code == code then return b end
    end
  end

  local function finish(rec, goal, status, text)
    goal.status, goal.reason = status, text
    goal.finished = game.tick
    if status ~= "COMPLETE" then goal_kinds.release(goal) end
    if M.on_change then M.on_change(rec, goal, text) end
  end

  M.finish = finish

  -- Reads each task's status from the world. (A farm's: farm.lua's, set as M.evaluate_farm.)
  function M.evaluate(rec, goal)
    if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return end
    if goal.farm then
      if M.evaluate_farm then M.evaluate_farm(rec, goal) end
      return
    end
    -- (A block hung from a bus measures itself, block_build.lua.)
    if goal.hung then return end
    if goal.outpost then
      if M.evaluate_outpost then M.evaluate_outpost(rec, goal) end
      return
    end
    if goal.recycle then
      -- What its chest holds (never less than it held before: someone taking from it doesn't undo the collecting).
      local R = goal.recycle
      local surface = game.surfaces[goal.surface]
      local chest = R.at and surface and surface.valid and surface.find_entities_filtered{name = prototypes.item[R.chest].place_result.name, position = R.at, radius = 0.3}[1]
      if chest then
        R.reach = R.reach or {total = R.collected, last = R.collected}
        R.collected = M.arrived(R.reach, chest.get_item_count(goal.item))
      end
      local build, verify = goal.tasks[1], goal.tasks[2]
      build.status = R.at and "COMPLETE" or "AVAILABLE"
      verify.measured = R.collected
      verify.status = R.collected >= R.count and "COMPLETE" or (R.at and "VERIFYING" or "BLOCKED")
      if goal.status == "ACTIVE" and verify.status == "COMPLETE" and R.sort then
        local minutes = math.max((game.tick - (R.t0 or goal.created)) / 3600, 1 / 60)
        finish(rec, goal, "COMPLETE", goal.item .. ": " .. R.collected .. (R.sci and " made from scrap-sorted copper plates and gears into a " or " sorted out of scrap into a ") ..
          R.chest .. " in " .. string.format("%.1f", minutes) .. " game minutes (" .. string.format("%.2f", R.collected / minutes) .. "/min while it ran, " ..
          (R.gears or 0) .. " gears " .. (R.sci and "in the buffer" or "sorted into their chest too") .. "); " .. (R.drilled and ("a scrap drill on the cell's own lightning filled its input chest (" .. (R.hand_fed or 0) .. " scrap carried by hand), and the cell's ")
          or "the engineer brought the scrap by hand, the cell's ") ..
          (R.sci and "recyclers, assembler " or "recyclers ") .. "and filtered inserters did the rest, powered by lightning, which runs the machines only part of the day")
      elseif goal.status == "ACTIVE" and verify.status == "COMPLETE" then
        finish(rec, goal, "COMPLETE", goal.item .. ": " .. R.collected .. " collected by hand-fed recycling into a " .. R.chest ..
          " (the engineer fed " .. R.from .. " into its " .. R.machine .. " and carried the products; not an automated line, no rate measured)")
      end
      return
    end
    if goal.evaluated and game.tick - goal.evaluated < EVAL_TICKS then return end
    goal.evaluated = game.tick
    local e = rec.entity
    local force, surface = e.force, e.surface
    local by_id = {}
    for _, t in ipairs(goal.tasks) do by_id[t.id] = t end
    local short = {}
    for _, x in ipairs(M.supply_short(rec, goal)) do short[x.item] = true end
    local own = not goal.fluid and machines_of(rec, goal) or nil -- (once for all its recipes)
    for _, t in ipairs(goal.tasks) do
      local before = t.status
      if t.kind == "RESEARCH" then
        local tech = force.technologies[t.target]
        t.status = tech and tech.researched and "COMPLETE" or "AVAILABLE"
      elseif t.kind == "POWER" then
        t.status = M.has_power(surface, force, e.position) and "COMPLETE" or "AVAILABLE"
      elseif t.kind == "SUPPLY" then
        -- Informational (hand-gathering covers a shortfall): complete when it's made without the engineer's hands, or is
        -- little enough to fetch by hand (goals_supply.lua).
        t.status = short[t.target] and "AVAILABLE" or "COMPLETE"
      elseif t.kind == "BUILD" and goal.fluid then
        -- A fluid line: built once the pump feeds this machine and its output inserter and chest are there.
        local waiting = false
        for _, d in ipairs(t.depends or {}) do if by_id[d] and not done(by_id[d]) then waiting = true end end
        -- What's wrong with the line (fluid_line.diagnose), once per evaluation: kept on the goal (`fluid_diag`,
        -- which cells.keep_fluid acts on), its structural half deciding BUILD, the rest said while it's placed.
        local code, why, structural, pending, slot = fluid_line.diagnose(rec, goal)
        -- (Pending: no sweep has been made yet and the tick's budget had none to give: nothing is said, nothing changes.)
        if not pending then
          local ok = not (code and structural)
          -- (Nothing before the layout is chosen: a stale "not laid out yet" must not be said once it is.)
          goal.fluid_diag = code ~= "NOT_PLACED" and {code = code, text = why, structural = structural, slot = slot, tick = game.tick} or nil
          local placed = goal.block and goal.block.placed
          goal.fluid_problem = placed and code and (code .. ": " .. why) or nil
          t.built = ok and (goal.fluid.count or 1) or 0
          t.status = ok and "COMPLETE" or (waiting and "BLOCKED" or "AVAILABLE")
          -- (A code, and what's wrong in words beside it.)
          local broken = not waiting and not ok and goal.block and goal.block.placed
          t.reason = waiting and "MISSING_RESEARCH" or (broken and "NOT_BUILT") or nil
          t.detail = broken and why or nil
        else
          goal.evaluated = nil -- (asked again next time)
        end
      elseif t.kind == "BUILD" then
        local waiting = false
        for _, d in ipairs(t.depends or {}) do if by_id[d] and not done(by_id[d]) then waiting = true end end
        local powered = 0
        for _, m in ipairs(cells_of(rec, t.target, goal, own)) do
          if M.hooked_up(m) then powered = powered + 1 end
        end
        t.built = powered
        -- Monotonic, except that a machine that's gone (or lost power) is built again.
        t.status = powered >= (t.count or 1) and "COMPLETE" or (waiting and "BLOCKED" or "AVAILABLE")
        t.reason = waiting and "MISSING_RESEARCH" or nil
      elseif t.kind == "VERIFY" and goal.products then
        -- The mall: done once every item has come out of its machine.
        local made = 0
        for _, r in ipairs(goal.products) do
          for _, m in ipairs(cells_of(rec, r, goal, own)) do
            if m.products_finished > 0 then made = made + 1; break end
          end
        end
        t.measured = made
        if t.status ~= "COMPLETE" then
          local built = true
          for _, other in ipairs(goal.tasks) do if other.kind == "BUILD" and not done(other) then built = false end end
          t.status = not built and "BLOCKED" or (made >= #goal.products and "COMPLETE" or "VERIFYING")
        end
      elseif t.kind == "VERIFY" then
        sample(rec, goal, own)
        local r = prototypes.recipe[goal.recipe]
        local rate = measured(goal, r and plan.makes(r, goal.item) or 1)
        t.measured = rate and round(rate) or nil
        if t.status ~= "COMPLETE" then
          local built = true
          for _, other in ipairs(goal.tasks) do if other.kind == "BUILD" and not done(other) then built = false end end
          if not built then t.status = "BLOCKED"
          elseif rate and rate >= VERIFY_SHARE * goal.rate then t.status = "COMPLETE"
          else t.status = "VERIFYING" end
          -- Why it's slow: the machines are out of power or fuel.
          t.reason, t.detail = nil, nil
          if built and rate and rate < VERIFY_SHARE * goal.rate and goal.fluid_problem then
            -- (A fluid line says what stops it: its diagnosis's code, the words beside it.)
            t.reason, t.detail = goal.fluid_problem:match("^([%u_]+): (.*)$")
          elseif built and rate and rate < VERIFY_SHARE * goal.rate then
            for _, m in ipairs(goal_machines(rec, goal, goal.recipe, own)) do
              local st = m.status
              if st == defines.entity_status.low_power or st == defines.entity_status.no_power then t.reason = "INSUFFICIENT_POWER"
              elseif st == defines.entity_status.no_fuel then t.reason = "NO_FUEL" end
            end
          end
        end
      end
      if t.status ~= before then t.changed = game.tick end
    end
    if goal.line and goal.block and goal.block.placed and select(2, mined_out.report(M, rec, goal, true)) then return end
    local verify = goal.tasks[#goal.tasks]
    if goal.status == "ACTIVE" and verify.status == "COMPLETE" and goal.products then
      finish(rec, goal, "COMPLETE", "the mall is running: " .. #goal.products .. " kinds of buildings fill its chests, taken from there instead of hand-crafted")
    elseif goal.status == "ACTIVE" and verify.status == "COMPLETE" then
      finish(rec, goal, "COMPLETE", goal.item .. " is automated: " .. verified_text(goal, verify.measured, M.describe(goal).fed))
    end
  end

  shared.cells_of = cells_of
  shared.finish = finish
  shared.per_s = per_s
  shared.verified_text = verified_text
end

return P
