-- Rate measurement and evaluation of a goal's machines.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local plan = require("scripts.knowledge.plan")
local fluid_line = require("scripts.production.fluid_line")
local frame = require("scripts.core.frame")
local by_type = require("scripts.core.built")

local mined_out = require("scripts.production.mined_out")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local sorted = require("scripts.core.sorted")
local words = require("scripts.words.init")

local P = {}

function P.init(M, shared)
  local EVAL_TICKS = shared.EVAL_TICKS
  local VERIFY_SHARE = shared.VERIFY_SHARE
  local VERIFY_TICKS = shared.VERIFY_TICKS
  local round = shared.round
  -- A goal is done by the rate it keeps over this long, or over CRAFTS crafts of its slowest machine when they take longer: one burst of
  -- what was carried to it doesn't pass for one.
  local KEEP_TICKS, CRAFTS = 5 * 3600, 4
  -- A goal whose machines have all stood this long without giving its rate says why, and one of keep-busy's own lets the next ones start.
  local SLOW_TICKS = 10 * 3600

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
      for _, c in ipairs(at[geometry.tile_key(p)] or {}) do
        if math.abs(c.x - p.x) < 0.1 and math.abs(c.y - p.y) < 0.1 then return c.recipe end
      end
    end
  end

  -- Whether cell `i` of column `b` holds a machine set to another recipe than the column's: the player's doing, and left alone.
  function M.other_recipe(b, i, m)
    local set = m.type == "assembling-machine" and m.get_recipe()
    return set and set.name ~= b.recipes[i] or false
  end

  -- What `goal` says while machines of its column are set to another recipe, in words, or nil.
  function M.recipes_changed(goal)
    local b, surface, n = goal.block, game.surfaces[goal.surface], 0
    for i in ipairs(surface and b and b.recipes and b.cells or {}) do
      local m = util.standing_type(surface, nil, {"assembling-machine", "furnace"}, M.machine_pos(b, i))
      if m and M.other_recipe(b, i, m) then n = n + 1 end
    end
    return n > 0 and words.say({code = "recipe_changed", n = n}) or nil
  end

  -- Whether a machine can run where it stands: on power, or burning fuel (that's maintenance's job).
  function M.hooked_up(m)
    return not m.prototype.electric_energy_source_prototype or m.is_connected_to_electric_network()
  end

  -- How many of the machines of column `b` stand, and whether one of them isn't on power.
  function M.column_power(surface, b)
    local n, dark = 0, false
    for i in ipairs(b and b.cells or {}) do
      local m = util.standing_type(surface, nil, {"assembling-machine", "furnace"}, M.machine_pos(b, i))
      if m then n, dark = n + 1, dark or not M.hooked_up(m) end
    end
    return n, dark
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

  -- M.cell_recipe, each machine asked once: what a furnace is for is found going through every goal's cells, and one look at a
  -- goal asks of its machines for every task. `cell`: M.cell_lookup's. Only while no goal's block changes.
  local function recipes_once(rec, cell)
    local known = {}
    return function(entity)
      local r = known[entity.unit_number]
      if r == nil then
        r = M.cell_recipe(rec, entity, cell) or false
        known[entity.unit_number] = r
      end
      return r
    end
  end

  -- Those of them making `recipe` (another goal's column of the same recipe is that goal's). `among`, `recipe_of`: the goal's
  -- machines and a recipes_once, for who asks of several recipes at once.
  local function cells_of(rec, recipe, goal, among, recipe_of)
    local out = {}
    recipe_of = recipe_of or recipes_once(rec, not goal and M.cell_lookup(rec) or nil)
    for _, entity in ipairs(among or machines_of(rec, goal)) do
      if recipe_of(entity) == recipe then out[#out + 1] = entity end
    end
    return out
  end

  M.cells_of = cells_of

  -- Output of the goal's machines, in crafts (summed over each machine's own count, so a rebuilt one
  -- doesn't make it go backwards).
  -- The goal's machines making `recipe`: a fluid line's own machine, else the cells of its own block.
  local function goal_machines(rec, goal, recipe, among, recipe_of)
    if goal.fluid then return fluid_line.machines(rec, goal) end
    return cells_of(rec, recipe, goal, among, recipe_of)
  end

  local function sample(rec, goal, among, recipe_of)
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
      for _, m in ipairs(goal_machines(rec, goal, goal.recipe, among, recipe_of)) do
        local unit = tostring(m.unit_number)
        local now = m.products_finished
        local last = goal.units[unit]
        if last and now >= last then goal.made = goal.made + (now - last) end
        goal.units[unit] = now
      end
    end
    local s = goal.samples
    s[#s + 1] = {tick = game.tick, made = goal.made}
    while #s > 2 and s[2].tick <= game.tick - (goal.keeps or KEEP_TICKS) do table.remove(s, 1) end
  end

  -- Per minute over the last `ticks` (nil until there are samples of as long).
  local function measured(goal, per_craft, ticks)
    local s = goal.samples
    local last, first = s[#s], nil
    for i = #s, 1, -1 do
      first = s[i]
      if last.tick - first.tick >= ticks then break end
    end
    if not first or last.tick - first.tick < ticks - EVAL_TICKS then return nil end
    return (last.made - first.made) * per_craft * 3600 / (last.tick - first.tick)
  end

  -- How long the goal's rate is measured: a few crafts of its slowest machine (`among`, `recipe_of`: as cells_of's).
  local function keep_ticks(among, recipe_of)
    local slowest = 0
    for _, m in ipairs(among or {}) do
      local r = recipe_of(m)
      r = r and prototypes.recipe[r]
      if r and m.crafting_speed > 0 then slowest = math.max(slowest, r.energy / m.crafting_speed * 60) end
    end
    return math.max(KEEP_TICKS, math.ceil(CRAFTS * slowest))
  end

  -- What the rate in `goal`'s VERIFY task `t` was measured over, in words: kept beside it (`t.over`, ticks), a minute where nothing is (a save
  -- of 0.2.79 or before measured one). While it is being checked, what it has to keep it for. The one place that says it.
  function shared.window(goal, t)
    local ticks = t.status == "COMPLETE" and (t.over or VERIFY_TICKS) or goal.keeps or KEEP_TICKS
    local minutes = round(ticks / 3600)
    return minutes == 1 and "a minute" or minutes .. " minutes"
  end

  local function done(task) return task.status == "COMPLETE" end

  -- A rate a minute as items a second (what the owner is shown), three significant digits: 8.2/min is 0.137/s.
  local per_s = util.per_s

  M.per_second = per_s

  -- "output verified: 0.137/s measured over 5 minutes; target 0.167/s; fed by hand (the engineer carries the inputs)": what a
  -- finished goal says of its output. Pure: `fed` is M.describe's own `fed` string, computed by the caller (the formatter
  -- never calls describe, which calls it for a finished goal).
  local function verified_text(goal, measured_per_minute, fed)
    return "output verified: " .. per_s(measured_per_minute) .. "/s measured over " .. shared.window(goal, goal.tasks[#goal.tasks]) .. "; target " ..
      (goal.asked_per_second or per_s(goal.rate)) .. "/s" .. (fed and ("; fed " .. fed) or "")
  end

  M.verified_text = verified_text

  -- A goal's news: the one place that wakes the AI about one. The owner's goals only; `done`: goal_done, else goal_blocked,
  -- or `kind` (goal_note: something to know of a goal that goes on).
  function M.news(id, goal, result, done, kind)
    if goal.origin ~= "PLAYER" then return end
    util.emit(id, kind or done and "goal_done" or "goal_blocked", {goal = goal.id, item = goal.item, result = result,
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
    M.one_ask(goal, blockers)
    for i, b in ipairs(blockers) do
      list[i] = {code = b.code, bring = b.bring, way = b.way, item = b.code == "NO_INGREDIENT" and b.item or nil, bill = b.bill, nest = b.nest,
        why = not b.silent and (b.why or b.text) or nil} -- (`why`: the reason itself, to be said again for the player: words goal_stopped)
      if not b.silent then texts[#texts + 1] = M.stopped_text(b.code, b.text) end
    end
    goal.status, goal.reason, goal.blockers, goal.bill, goal.brought = "BLOCKED", table.concat(texts, "; "), list, nil, nil
  end

  -- What of `bill` the pack doesn't hold, said as "4 inserter".
  function M.short_of(rec, bill)
    local short = {}
    for _, name in ipairs(sorted.keys(bill)) do
      local n = bill[name] - rec.entity.get_item_count(name)
      if n > 0 then short[#short + 1] = n .. " " .. name end
    end
    return short
  end

  -- A stopped goal's reason as `goal.reason` has it: the code, why, and what is said after that. Second, without the code.
  function M.stopped_text(code, why, tail)
    local text = words.say(why) .. (tail or "")
    return code .. ": " .. text, text
  end

  -- Some of a stopped goal's bill brought: what it still says to bring is what is still short. Nobody is told again.
  function M.restate_bill(rec, goal, bill)
    local was, short = goal.brought, M.short_of(rec, bill) -- (kept by M.block; a goal from before has none: its sentence stays)
    local b = M.blocked_by(goal, "NO_INGREDIENT")
    if was and b and short[1] then
      b.why = {code = "bring_parts", because = was.because, parts = short}
      goal.reason, b.text = M.stopped_text(b.code, b.why, was.tail)
    end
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

  -- What a fluid line's diagnosis (`code`, `why`; `F`: the stage it is of) says for a goal whose by-product has nowhere to go
  -- (`goal.held_back`): that it is this, when a machine is full with nothing of its own to explain it or waits for a fluid the line makes.
  function M.stopped_by(goal, code, why, F)
    if not (goal.held_back and (code == "OUTPUT_FULL" and F.held_up or code == "FLUID_STARVED" and F.feed)) then return why end
    return {code = "line_held_back", held = goal.held_back, because = why}
  end

  -- What a fluid line's diagnosis found, kept on the goal: what is acted on (`fluid_diag`) and what is told (`fluid_problem`), always of
  -- the same look. (Nothing before the layout is chosen: a stale "not laid out yet" must not be said once it is.)
  function M.keep_verdict(goal, code, why, structural, slot)
    goal.fluid_diag = code ~= "NOT_PLACED" and {code = code, text = why, structural = structural, slot = slot, tick = game.tick} or nil
    local placed = goal.block and goal.block.placed
    goal.fluid_problem = placed and code and {code = "line_problem", diag = code, because = M.stopped_by(goal, code, why, fluid_line.slots(goal, true)[slot or 1].block.fluid)} or nil
  end

  -- How often a finished goal with nothing to do is looked at. What is built, taken out or dies clears `evaluated`
  -- (parts.lua), so this is for what says nothing: power lost, a machine gone without an event.
  local DONE_TICKS = 300

  local function every(goal)
    if goal.status ~= "COMPLETE" then return EVAL_TICKS end
    for _, t in ipairs(goal.tasks) do
      if not done(t) then return EVAL_TICKS end
    end
    return DONE_TICKS
  end

  -- For what measures itself its own way (the mall, an outpost): once it has stood for long the next goals don't wait for it any more.
  function M.stood_long(goal, built)
    goal.up_since = built and (goal.up_since or game.tick) or nil
    if built and game.tick - goal.up_since >= SLOW_TICKS then goal.lets_on = true end
  end

  -- Reads each task's status from the world.
  function M.evaluate(rec, goal)
    if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return end
    local measure = goal_kinds.of(goal).measure
    if measure then return measure(rec, goal, M) end
    if goal.evaluated and game.tick - goal.evaluated < every(goal) then return end
    goal.evaluated = game.tick
    local e = rec.entity
    local force, surface = e.force, e.surface
    local by_id = {}
    for _, t in ipairs(goal.tasks) do by_id[t.id] = t end
    local short = {}
    for _, x in ipairs(M.supply_short(rec, goal)) do short[x.item] = true end
    local own = not goal.fluid and machines_of(rec, goal) or nil -- (once for all its recipes)
    local recipe_of = recipes_once(rec)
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
          M.keep_verdict(goal, code, why, structural, slot)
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
        for _, m in ipairs(cells_of(rec, t.target, goal, own, recipe_of)) do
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
          for _, m in ipairs(cells_of(rec, r, goal, own, recipe_of)) do
            if m.products_finished > 0 then made = made + 1; break end
          end
        end
        t.measured = made
        if t.status ~= "COMPLETE" then
          local built = true
          for _, other in ipairs(goal.tasks) do if other.kind == "BUILD" and not done(other) then built = false end end
          t.status = not built and "BLOCKED" or (made >= #goal.products and "COMPLETE" or "VERIFYING")
          -- (An item that needs what isn't there yet may take for ever.)
          M.stood_long(goal, built)
        end
      elseif t.kind == "VERIFY" then
        if t.status ~= "COMPLETE" then goal.keeps = keep_ticks(own, recipe_of) end
        sample(rec, goal, own, recipe_of)
        local r = prototypes.recipe[goal.recipe]
        local per = r and plan.makes(r, goal.item) or 1
        -- (What it keeps, once it has run that long; until then what the last minute gave.)
        local rate, kept = measured(goal, per, VERIFY_TICKS), measured(goal, per, goal.keeps or KEEP_TICKS)
        t.measured = (kept or rate) and round(kept or rate) or nil
        t.over = kept and (goal.keeps or KEEP_TICKS) or rate and VERIFY_TICKS or nil
        if t.status ~= "COMPLETE" then
          local built = true
          for _, other in ipairs(goal.tasks) do if other.kind == "BUILD" and not done(other) then built = false end end
          if not built then t.status = "BLOCKED"
          elseif kept and kept >= VERIFY_SHARE * goal.rate then t.status = "COMPLETE"
          else t.status = "VERIFYING" end
          -- (The next goals start once a minute gave its rate, or once it has been slow for long.)
          goal.up_since = built and (goal.up_since or game.tick) or nil
          if rate and built and rate >= VERIFY_SHARE * goal.rate then goal.lets_on = true end
          -- Why it's slow: the machines are out of power or fuel.
          t.reason, t.detail = nil, nil
          if built and rate and rate < VERIFY_SHARE * goal.rate and goal.fluid_problem then
            -- (A fluid line says what stops it: its diagnosis's code, the reason beside it.)
            t.reason, t.detail = goal.fluid_problem.diag, goal.fluid_problem.because
          elseif built and rate and rate < VERIFY_SHARE * goal.rate then
            for _, m in ipairs(goal_machines(rec, goal, goal.recipe, own, recipe_of)) do
              local st = m.status
              if st == defines.entity_status.low_power or st == defines.entity_status.no_power then t.reason = "INSUFFICIENT_POWER"
              elseif st == defines.entity_status.no_fuel then t.reason = "NO_FUEL" end
            end
          end
          if t.status == "VERIFYING" and game.tick - goal.up_since >= SLOW_TICKS and (kept or rate) and M.once(goal, "slow") then
            goal.lets_on, goal.slow_says = true, M.slow_text(rec, goal, t) -- (keep-busy says it: autopilot_decide)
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
