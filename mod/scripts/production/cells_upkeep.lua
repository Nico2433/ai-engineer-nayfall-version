-- Keep-researching, moving cells to the bus, and decide: a goal's next job.
-- Part of cells (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local classes = require("scripts.words.classes")
local words = require("scripts.words.init")
local bus = require("scripts.production.bus")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local supply_goals = require("scripts.production.supply_goals")
local parts = require("scripts.knowledge.parts")
local piped = require("scripts.production.piped_column")
local base_supply = require("scripts.job.base_supply")
local by_type = require("scripts.core.built")

local P = {}

function P.init(M, shared)
  local block_places = shared.block_places
  local build = shared.build
  local cell_tasks = shared.cell_tasks
  local feed = shared.feed
  local keep_belt = shared.keep_belt
  local keep_fluid = shared.keep_fluid
  local next_research = shared.next_research
  local research = shared.research
  local take_down = shared.take_down

  -- Machines fed by hand (built before the bus) move onto the main bus: each goal column that isn't on it,
  -- one at a time (picked up, then built again there), and with keep-busy, once the bus's red science reaches
  -- its labs, the build order's red science units and their labs. Nil when there's nothing to move, or (but
  -- for the red science) while a goal is being built.
  function M.move_to_bus(rec, w, h, keep_busy)
    local s, e = h.state(rec), rec.entity
    local surface = e.surface
    local runnable = goals.runnable(rec, keep_busy)
    local red, building
    for _, goal in ipairs(runnable) do
      building = building or goals.building(goal)
      if goal.item == "automation-science-pack" and goal.block and goal.block.bus then red = goal end
    end
    local function pick(entities, describe, fix)
      return {kind = "steps", describe = describe, args = {steps = take_down(entities)}, info = {label = describe, partial = true, fix = fix}}
    end
    -- The old red science: its packs don't reach the bus's labs, and its plates come by hand. (Only once the
    -- bus's red science reaches labs by belt, or research would stop; but while another goal is being built
    -- too, since that can take a long time and the old one keeps the engineer fetching plates for it.)
    local belted = s.science_lanes and s.science_lanes["automation-science-pack"]
    -- (One only measured still has to give some: slow can be nothing at all.)
    local gives = red and goals.built_up(red) and (red.status == "COMPLETE" or (red.tasks[#red.tasks].measured or 0) > 0)
    -- While it does, the build order's red science is "replaced", not given up: autopilot_again leaves that (a save that has `true`
    -- there is set right here). It falls when what replaced it is gone: its lane released, or its goal cancelled, given up or with a part
    -- the player took (one being built again or waiting for a lost part is still it).
    local there = false
    for _, goal in ipairs(goals.here(rec)) do
      there = there or goal.item == "automation-science-pack" and (goal.block or {}).bus ~= nil
        and (goals.running(goal) or goal.status == "PAUSED" or goals.stood(goal) and not goals.blocked_by(goal, "LAYOUT_CONFLICT"))
    end
    if keep_busy and gives and belted then
      s.skipped.science, s.skipped.science_gears, s.skipped.more_science = "replaced", "replaced", "replaced"
    elseif (s.skipped or {}).science == "replaced" and not (belted and there) then
      s.skipped.science, s.skipped.science_gears, s.skipped.more_science, s.complete = nil, nil, nil, nil
    end
    if keep_busy and gives and belted and #w.science > 0 and (s.fails["move:science"] or 0) < 3 then
      local set, entities = {}, {}
      local function add(ent)
        if ent and ent.valid and ent.unit_number and not set[ent.unit_number] and by_type.own(rec, ent.unit_number) then
          set[ent.unit_number] = true
          entities[#entities + 1] = ent
        end
      end
      for _, unit in ipairs(w.science) do
        add(unit.asm); add(unit.gear); add(unit.chest); add(unit.gear_chest)
      end
      for _, inserter in ipairs(w.inserters) do
        local from, to = inserter.pickup_target, inserter.drop_target
        if (from and from.unit_number and set[from.unit_number]) or (to and to.unit_number and set[to.unit_number]) then
          add(inserter)
          if to and to.type == "lab" then add(to) end
        end
      end
      return pick(entities, "picking up the old red science by the first lab: red science comes from the main bus now", "move:science")
    end
    if building or table_size(s.bus_slots or {}) >= bus.SLOTS then return nil end
    for _, goal in ipairs(runnable) do
      local fix = "move:" .. goal.id
      -- (Moved once at most: one the bus has no room for is built off it again, and stays there.)
      s.moved = s.moved or {}
      -- (Not a fluid line: it stands by its shore; nor a line, on a belt or not: its own drills feed it. Its furnaces picked up,
      -- the build order gave the drills new ones, and so on for ever.)
      if goals.built_up(goal) and goal.block and not goal.block.bus and not goal.fluid and not goal.line and not s.moved[goal.id] and (s.fails[fix] or 0) < 3 then
        local entities = {}
        for _, pl in ipairs(block_places(goal.block, cell_tasks(goal))) do
          if prototypes.item[pl[1]].place_result.type ~= "electric-pole" then
            local ent = parts.stands_at(surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position)
            if ent and by_type.own(rec, ent.unit_number) then entities[#entities + 1] = ent end
          end
        end
        if #entities > 0 then
          return pick(entities, "picking up the " .. goal.item .. " machines, to build them again on the main bus", fix)
        end
        -- All picked up: the goal is built again from scratch, where the bus finds it room.
        s.moved[goal.id] = true
        -- (The tiles it left aren't its parts any more.)
        parts.forget(goal)
        goal.block, goal.parts_checked = nil, nil
        goal.lets_on = nil
        goals.take_up(rec.id, goal)
        h.tell(rec, "Moving the " .. goal.item .. " machines to the main bus: plates come to them by belt there instead of by hand.")
        return nil
      end
    end
  end

  -- Anything but the goal's products in the engineer's own output chests of the goal (also what the owner put
  -- there), taken out (kept in the inventory, e.g. as fuel): with burner leech on (Lignumis), a burner
  -- inserter can take fuel out of its furnace and drop some into the chest. Checked every 10 seconds; not
  -- while the inventory has no free slot (a take that can't fit would only fail).
  local STRAY_CHECK = 600

  -- The goal's packs on the other pack's lane of the science belt (the belt behind their join was gone for a while: bus.labs), where
  -- they lie at the end for good and that pack never reaches the first lab: off the belt and into a lab.
  local function off_lane(rec, goal, h)
    local s, e, own = h.state(rec), rec.entity, goal.block.science
    local g = own and s.science_head and bus.geometry(s.ore_plan)
    local other
    for _, lane in pairs(g and s.science_lanes or {}) do if lane ~= own.lane then other = lane end end
    if not other then return nil end
    local line, takes = bus.science_line(g, other), {}
    for _, belt in ipairs(bus.science_belts(g, e.surface, e.force, s.science_head)) do
      if belt.get_transport_line(line).get_item_count(own.pack) > 0 then
        local t = h.take(belt, own.pack, belt.get_item_count(own.pack))
        t.step.belt_only, t.step.optional = true, true
        takes[#takes + 1] = t
      end
    end
    if #takes == 0 then return nil end
    local job = h.round(rec, takes, "taking " .. own.pack .. " off the other lane of the science belt")
    if not job then return nil end
    for _, at in ipairs(bus.lab_positions(g)) do
      local lab = parts.stands_at(e.surface, e.force, "lab", at)
      if lab then
        local put = h.insert(lab, own.pack).step
        put.optional = true
        table.insert(job.args.steps, put)
        break
      end
    end
    return job
  end

  local function stray_takes(rec, goal, h)
    local b = goal.block
    if not (b and b.placed) or game.tick < (goal.strays_at or 0) then return nil end
    goal.strays_at = game.tick + STRAY_CHECK
    if rec.entity.get_main_inventory().count_empty_stacks() == 0 then return nil end
    local packs = off_lane(rec, goal, h)
    if packs then return packs end
    local allowed = {[goal.item] = true}
    for _, r in ipairs(b.recipes or {}) do
      local proto = prototypes.recipe[r]
      for _, p in ipairs(proto and proto.products or {}) do allowed[p.name] = true end
    end
    local spots = {}
    for _, u in ipairs(b.direct and b.direct.units or {}) do spots[#spots + 1] = u.chest end
    for _, o in ipairs(b.outputs or {}) do if o.chest then spots[#spots + 1] = o.chest end end
    local takes = {}
    for _, p in ipairs(spots) do
      local chest = goals.chest_at(rec.entity.surface, rec.entity.force, p)
      if chest and chest.unit_number and by_type.own(rec, chest.unit_number) and not base_supply.barred(rec, chest) then
        for _, it in ipairs(chest.get_inventory(defines.inventory.chest).get_contents()) do
          if not allowed[it.name] then takes[#takes + 1] = h.take(chest, it.name, it.count) end
        end
      end
    end
    if #takes == 0 then return nil end
    return h.round(rec, takes, "taking what isn't " .. goal.item .. " out of its chests")
  end

  -- A column that stood gets what's missing from it (`lost`: its parts that were destroyed; or one added since it was built, like the inserters
  -- between cells), but nothing is torn down if that can't be done: the job, or nil and why what was destroyed isn't back.
  -- Checked every 10 minutes (it looks at every part), and at once when something was destroyed, then every minute until it is back.
  local function mend(rec, w, goal, h, lost)
    if #lost == 0 then goal.lost_why, goal.lost_says = nil, nil end
    if game.tick - (goal.parts_checked or -36000) >= (#lost > 0 and 3600 or 36000) then
      local fill, waiting = build(rec, w, goal, h)
      goal.bill = nil
      if fill then
        fill.info = fill.info or {label = "feeding"}
        fill.info.goal_id, fill.info.origin = goal.id, goal.origin
        return fill
      end
      -- Still gathering the parts: try again next time; otherwise done (or can't be done) for now.
      if not waiting then goal.parts_checked = game.tick
      elseif #lost > 0 then goal.lost_why = waiting end
    end
    if not goal.lost_why then return nil end
    local names = {}
    for _, x in ipairs(lost) do names[x[2].name] = (names[x[2].name] or 0) + 1 end
    goal.lost_says = "what was destroyed (" .. parts.counts_text(names) .. "): " .. words.say(goal.lost_why)
    return nil, goal.lost_says
  end

  -- The next job for a goal, or nil and what it's waiting for.
  local function decide_goal(rec, w, goal, h)
    -- (What stood on a part's spot of a goal that stood, and is gone, isn't shown any more. Here, as every kind of goal passes here.)
    if goal.ground and not goals.still_taken(rec, goal) then goal.ground = nil end
    local decide = goal_kinds.of(goal).decide
    if decide then return decide(rec, w, goal, h, M, goals) end
    goals.evaluate(rec, goal)
    if goal.status == "BLOCKED" and goals.stood(goal) then return mend(rec, w, goal, h, parts.lost(goal)) end
    if not goals.running(goal) then return nil end
    local building_why
    -- (A part lost before the goal gave its rate is put back like a finished one's: without its chest it never would. Until all are back.)
    local lost = goal.lost and parts.lost(goal) or {}
    local stood = goals.stood(goal) and goal.block and not goal.fluid
    -- (Before anything it waits for: power, a research.)
    if stood and #lost > 0 then
      local fill, waiting = mend(rec, w, goal, h, lost)
      if fill or goal.status == "BLOCKED" then return fill, waiting end
      building_why = waiting
    end
    if goal.status == "ACTIVE" then
      for _, t in ipairs(goal.tasks) do
        -- (Only when a machine is electric: goals planned before that rule have the task anyway.)
        if t.kind == "POWER" and t.status ~= "COMPLETE" and goals.needs_power(goal) then
          local action, why, stuck, locked = h.steam(rec, w)
          if stuck then goals.block(rec, goal, "INSUFFICIENT_POWER", why) end
          -- (Steam still locked: the goal's research by doing, which needs no power, is what unlocks it.)
          local tech = locked and next_research(goal, rec.entity.force)
          if tech and tech.prototype.research_trigger then return research(rec, w, goal, h) end
          return action, why
        end
      end
      local action, why = research(rec, w, goal, h)
      if action or why then return action, why end
      -- Building goes on past the machines (BUILD's measure) to everything around them: the inserters
      -- into them go up last.
      local building = not (goal.block and goal.block.placed)
      -- (A placed fluid line's parts are put back by keep_fluid, which leaves the owner's removals alone.)
      local kept = goal.fluid and goal.block and goal.block.placed
      for _, t in ipairs(goal.tasks) do
        if t.kind == "BUILD" and t.status ~= "COMPLETE" and not kept then building = true end
      end
      -- (One that stood gets a lost part put back as a finished one does, below.)
      if building and not stood then
        local stuck, code
        action, why, stuck, code = build(rec, w, goal, h)
        goal.bill = nil
        if stuck then
          -- (A block of which something stands is never forgotten: the goal goes on with the same one.)
          if not parts.stands(goal) then
            goals.bus_release(goal, rec.id) -- (a column on the bus gives its slot back)
            goal.block = nil goals.touch(goal, rec.id)
          end
          goals.block(rec, goal, code or "NO_PLACEMENT", why)
          return nil, why
        end
        if action then
          -- (A job gathering for the machines has no info of its own.)
          action.info = action.info or {label = "feeding"}
          action.info.goal_id, action.info.origin = goal.id, goal.origin
          return action
        end
        building_why = why
      end
    end
    -- A fluid line is kept going (refuelled, a part put back, its output carried while the inserter is out).
    if goal.fluid then
      local keep, why = keep_fluid(rec, w, goal, h)
      if keep then
        keep.info = keep.info or {label = goal.item .. " fluid line"}
        keep.info.goal_id, keep.info.origin = goal.id, goal.origin
        return keep
      end
      building_why = building_why or why
    end
    -- A belt line's fuel chest is kept filled.
    if goal.line and goal.line.mode == "belt" then
      local keep, why = keep_belt(rec, w, goal, h)
      if keep then
        -- (Feeding: its end isn't "Built the … line.")
        keep.info = {label = "feeding"}
        keep.info.goal_id, keep.info.origin = goal.id, goal.origin
        return keep
      end
      building_why = building_why or why
    end
    if stood and #lost == 0 then
      local fill, waiting = mend(rec, w, goal, h, lost)
      if fill or goal.status == "BLOCKED" then return fill, waiting end
      building_why = building_why or waiting
    end
    local strays = stray_takes(rec, goal, h)
    if strays then
      strays.info = {goal_id = goal.id, origin = goal.origin, label = "feeding"}
      return strays
    end
    local action, why = feed(rec, w, goal, h)
    if action then
      action.info = {goal_id = goal.id, origin = goal.origin, label = "feeding"}
      return action
    end
    return nil, building_why or why or (goal.status == "ACTIVE" and {code = "output_checking", item = goal.item} or nil)
  end

  -- Every column joined to a fluid line, looked at whether or not its goal gets a turn: a dry line is said; a joint taken out
  -- blocks the goal.
  function M.watch_piped(rec, keep_busy, h)
    for _, goal in ipairs(goals.runnable(rec, keep_busy)) do
      local ok, cut = pcall(piped.watch, rec, goal, h.tell)
      if not ok then util.unexpected("watching the pipes of " .. goal.item, cut) end
      if ok and cut then goals.block(rec, goal, "NO_FLUID", cut) end
    end
  end

  -- A plan with two parts on one spot (the stage said so): planned anew once where nothing of it stands, else the goal is
  -- blocked. Why, or nil for a plan without that fault.
  function M.doubled_plan(rec, goal)
    local twice = goal.doubled
    if not twice then return nil end
    goal.doubled = nil
    if not goal.replanned and not parts.stands(goal) and (goal.block or goal.outpost) then
      goal.replanned, goal.block = true, nil
      if goal.outpost then goal.outpost.places = nil end
      goals.touch(goal, rec.id)
    else
      goal.plan_doubled = true
      goals.block(rec, goal, "LAYOUT_CONFLICT", words.wrap(twice, {code = "resume_to_retry", goal = goal.id}))
    end
    return twice
  end

  -- `goal resume` of one stopped for a plan that can't stand (the count of knowledge/churn.lua, or two parts on one spot): the
  -- count starts over, so does the one planning anew, and it goes on with what stands. A doubled plan can't be gone on with:
  -- dropped where nothing of it stands; a column's standing machines are taken up first (cells_build's move_site), so that
  -- no second column goes up beside them.
  function M.resume_conflict(rec, goal)
    if goal.plan_doubled then
      local b, standing = goal.block, parts.stands(goal)
      local column = b and not (b.bus or goal_kinds.of(goal).stays)
      if standing and not column then
        util.fail("Goal " .. goal.id .. "'s plan puts two parts on one spot and part of it stands: cancel it and ask again")
      end
      if standing then goal.moving, goal.was_complete, b.placed = true, nil, nil
      else
        goal.block = nil
        if goal.outpost then goal.outpost.places = nil end
      end
      goal.plan_doubled, goal.column_search = nil, nil
    end
    rec.placed, goal.replanned = nil, nil
    goals.take_up(rec.id, goal)
  end
  goals.resume_conflict = M.resume_conflict

  -- The goal's next job, or nil and what it waits for; what it waits for is kept on the goal (goals.note_waiting) so its status says it.
  function M.decide(rec, w, goal, h)
    supply_goals.step(rec, goal, h.tell)
    local action, why = util.during(rec, "deciding_goal", goal, decide_goal, rec, w, goal, h)
    local twice = M.doubled_plan(rec, goal)
    if twice then action, why = nil, twice end
    -- (Nothing to do, and a machine of the engineer's short of a fuel nothing gives it now: that is what the goal waits for.)
    -- (Short of a plant's product the wild plants no longer give: a farm goal for it, once; the goal waits for its harvest.)
    if goal.status == "ACTIVE" and goal.watch then goals.watch_wild(rec, goal) end
    local st = rec.starved
    if not action and goal.status == "ACTIVE" and goal.kind == "automate" and st and game.tick - st.tick < 600 then
      local fg, no_farm = goals.ensure_farm(rec, st.item, st.rate, goal.origin)
      if fg then
        goal.farm_fed = goal.farm_fed or {}
        goal.farm_fed[st.item] = fg.id
        why = {code = "farm_growing", goal = fg.id, item = st.item}
      elseif no_farm and why then
        local no = words.say(no_farm):sub(1, 200)
        why = words.wrap(why, {code = "no_farm_yet", no_farm = no})
      end
    end
    -- (Waiting while the cubes that start the foundry (and fuel the farm's tower) can't come from anywhere: said with the cycle, which blocks it in time.)
    local fc = rec.fuel_cycle
    if not action and goal.status == "ACTIVE" and why and fc and game.tick - fc.tick < 3600 and not classes.is(why, "cycle") then
      why = words.wrap(why, {code = "and_cycle", cycle = fc.text})
    end
    local fw = rec.fuel_wait
    if not action and goal.status == "ACTIVE" and fw and game.tick - fw.tick < 1200 then why = fw.text end
    goals.note_waiting(rec, goal, action, why)
    return action, why
  end
end

return P
