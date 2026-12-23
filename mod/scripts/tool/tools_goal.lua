-- Goal tools: goal, mine_patch.
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local bus = require("scripts.production.bus")
local goals = require("scripts.production.goals")
local outpost = require("scripts.production.outpost")
local block_goal = require("scripts.production.block_goal")
local block_build = require("scripts.production.block_build")
local supply_goals = require("scripts.production.supply_goals")
local common = require("scripts.tool.tools_common")
local index_view = require("scripts.production.index_view")
local group_judge = require("scripts.production.group_judge")
local tools = common.tools
local number_arg = common.number_arg
local advice = require("scripts.tool.tools_advice")
local plant_note = advice.plant_note
local first_pack = advice.first_pack
local pack_goal_note = advice.pack_goal_note
local technology_not_item = advice.technology_not_item
-- Goals the engineer works on by itself (goals.lua plans them, cells.lua builds and runs them).
-- x,y as a position, or nil when neither is given.
local function site_arg(args)
  if args.x == nil and args.y == nil then return nil end
  return {x = number_arg(args, "x"), y = number_arg(args, "y")}
end
tools.goal = function(rec, args)
  local action = args.action or (args.item and "add" or "status")
  -- (A rate given with only an id: a goal's rate can't be changed, and answering with its status would look like it was.)
  if args.id and not args.item and (args.per_second or args.per_minute) then
    util.fail("A goal's rate can't be changed. Cancel " .. tostring(args.id) .. " (goal with action cancel and id " .. tostring(args.id) ..
      ") and add the goal again with the rate you want (item and per_second or per_minute)")
  end
  if action == "add" then
    if not args.item then util.fail("Say which item to automate (item)") end
    if args.item ~= "mall" and not (prototypes.item[args.item] or prototypes.fluid[args.item]) then
      local tech = rec.entity.force.technologies[args.item]
      if tech then
        local note = pack_goal_note(rec, first_pack(rec))
        util.fail(technology_not_item(tech) .. (note and (". " .. note) or ""))
      end
      util.fail("No item called " .. args.item .. "." .. util.did_you_mean(args.item))
    end
    if args.per_second and args.per_minute then util.fail("Give per_second or per_minute, not both") end
    local rate = args.per_minute and math.max(1, math.floor(tonumber(args.per_minute) or 0)) or nil
    -- (Items a second: kept as the minute rate it makes, fractions and all (0.02/s is 1.2/min), and reported as asked.)
    local asked = args.per_second and tonumber(args.per_second) or nil
    if asked then
      if not (asked > 0) then util.fail("per_second must be above 0") end
      rate = math.floor(asked * 60 * 1e9 + 0.5) / 1e9
    end
    local goal, existing, not_hung
    -- (A pack whose goal here is COMPLETE already: asking again is more of it, not the next pack.)
    local done_before
    for _, g in ipairs(goals.list(rec.id)) do
      if g.item == args.item and g.status == "COMPLETE" and g.surface == rec.entity.surface.name then done_before = g.id end
    end
    if args.item == "mall" then goal, existing = goals.add_mall(rec, "PLAYER")
    else
      local at = site_arg(args)
      -- A farm item with an agricultural tower at x,y: the tower farms it (goals.add_farm_at checks it's usable).
      -- Anything else: x,y is where the goal builds (its site search starts there).
      if at and goals.farm_item(args.item) and rec.entity.surface.find_entities_filtered{type = "agricultural-tower", position = at, radius = 2}[1] then
        goal, existing = goals.add_farm_at(rec, args.item, at, rate, "PLAYER")
        at = nil
      else
        -- (Hung from a bus when one stands at the place named, or under the asker's ping.)
        if not args.recipe then goal, existing, not_hung = block_goal.try(rec, args.item, at, rate) end
        if not goal then goal, existing = goals.add(rec, args.item, rate, "PLAYER", args.recipe) end
      end
      if at and not goal.farm and not goal.hung then goal.site = at end
    end
    if asked and not existing and not goal.capped then goal.asked_per_second = asked end
    goals.evaluate(rec, goal)
    -- The next step and why it's blocked, not the whole plan (goal status has that): a small local model's
    -- context filled up with the plan and its repeat as tasks.
    local d = goals.describe(goal)
    local research = 0
    for _, t in ipairs(goal.tasks or {}) do if t.kind == "RESEARCH" and t.status ~= "COMPLETE" then research = research + 1 end end
    d.research_needed = research > 0 and research or nil
    local ore_plan = rec.auto and rec.auto.ore_plan
    goals.say_by_hand(d, goal, ore_plan and bus.geometry(ore_plan))
    d.already_planned = existing or nil
    d.not_from_the_bus = not_hung
    -- (Asked with no place for what is fed by hand already: nothing new starts, so the bus is mentioned.)
    if existing and not goal.hung and not site_arg(args) and block_goal.bus_near(rec, goal) then
      d.from_the_bus = "There are belts near home: if your main bus carries what this takes, ping it (or give x, y) and ask again, and I hang it from there."
    end
    -- (A new goal for what the base makes already: said, so it isn't built twice without anyone knowing.)
    if not existing and args.item ~= "mall" then d.base_already_makes = index_view.made(rec, args.item) end
    -- (The app keeps an owner's "automate a science pack" open until such a goal; a mod's pack may not be named one.)
    for _, lab in pairs(prototypes.get_entity_filtered{{filter = "type", type = "lab"}}) do
      for _, pack in pairs(lab.lab_inputs) do
        if pack == goal.item then d.lab_input = true end
      end
    end
    if d.lab_input and done_before and goal.id ~= done_before then
      local next_note = pack_goal_note(rec, first_pack(rec))
      d.already_automated = args.item .. " is already automated (" .. done_before .. " COMPLETE); this is a second goal for more of it" ..
        (next_note and (". For the next pack: " .. next_note) or "")
    end
    d.plant_path = (not goal.farm) and plant_note(rec, args.item) or nil
    d.note = goal.capped and ("Started, " .. goal.capped .. ". The engineer works on it by itself between your jobs; a goal_done event comes once it is done. Don't build it yourself.")
      or goal.status == "BLOCKED" and "It can't be done yet: tell your owner why, in a sentence."
      or goal.hung and not existing and goal.hung.looking and "Started: no place was named, so it first looks for the main bus near home. One is used (the result says which), with several it asks which, with none it builds the usual way. Don't build it yourself."
      or goal.hung and not existing and "Started, hung from the bus: the engineer watches the lines for a game minute, plans, builds by hand and taps them last; a goal_done event comes once its output is measured, goal_blocked with the reason otherwise (NOT_ON_BUS: a bus you or your owner named lacks an ingredient; nothing is built then and resume reads it again). What no block can make (a fluid, a shape that doesn't fit) is built the usual way, said in chat. Don't build it yourself."
      or existing and ("Already a goal for " .. args.item .. ": " .. goal.id .. " (" .. goal.status .. "); nothing new was started. It's being worked on: check it with goal status." ..
        (rate and goal.rate and rate > goal.rate and " Its rate stays as it was; a goal's rate can't be changed." or ""))
      or "Started: the engineer works on it by itself between your jobs (also with keep-busy off), and a goal_done event comes once its output is measured. Don't build it yourself."
    if goal.farm then d.farm_note = "A farm ends at its harvest chest: the engineer plants, fuels and seeds the tower and its inserter fills the chest. Nothing carries the harvest on to furnaces or machines; that is up to you or another goal." end
    if goal.farm and goal.farm.at and goal.status ~= "BLOCKED" then
      d.automated = "planting, the tower's fuel and seeds, and the harvest into a chest beside it"
      d.not_automated = "moving the harvest on to furnaces or anywhere else"
    end
    return d
  end
  if not args.id then
    if action ~= "status" then util.fail("Say which goal (id), e.g. g1") end
    -- (A place and no id: what stands there, goal or not, and what limits it.)
    local at = site_arg(args)
    if at then return group_judge.ask(rec, at.x, at.y) end
    return {goals = goals.summary(rec.id) or "none"}
  end
  local goal = goals.get(rec.id, args.id)
  if not goal then util.fail("No goal " .. tostring(args.id) .. "; status lists them") end
  if action == "pause" and (goal.status == "ACTIVE" or goal.status == "COMPLETE") then
    goal.paused_from, goal.status = goal.status, "PAUSED"
    if goal.farm then goals.farm_release(goal) end
  elseif action == "resume" and (goal.status == "PAUSED" or goal.status == "PAUSED_BY_OWNER") then
    -- (PAUSED_BY_OWNER, an outpost whose part the owner took away: only an explicit resume puts it back.)
    goal.status, goal.paused_from, goal.reason, goal.evaluated = goal.paused_from or "ACTIVE", nil, nil, nil
  elseif action == "resume" and goal.status == "BLOCKED" and goal.hung then
    -- (Before the next: a block's own error is EXECUTOR_ERROR too, and marking its goal alone left the block where it was.)
    if block_build.resume(goal) then goal.status, goal.reason = "ACTIVE", nil end
  elseif action == "resume" and goal.status == "BLOCKED" and goal.reason
      and (goal.reason:find("^NO_PLACEMENT") or goal.reason:find("^EXECUTOR_ERROR")) then
    -- (No room for it, or its jobs kept failing: tried again, from the site x,y name if given. A column that stands moves
    -- there, cells_build's move_site.)
    local at = site_arg(args)
    goal.site = at or goal.site
    local b = goal.block
    if at and b and not (b.bus or goal.line or goal.fluid) then goal.moving, goal.was_complete, b.placed = true, nil, nil end
    goal.status, goal.reason, goal.evaluated, goal.column_search = "ACTIVE", nil, nil, nil
  elseif action == "cancel" then
    -- (`owner_cancelled`: keep-busy never adds a goal for this item here again; a new goal asked for ends that.)
    goal.status, goal.owner_cancelled = "CANCELLED", true
    goals.touch(goal, rec.id)
    if goal.farm then goals.farm_release(goal) end
    if goal.hung then block_build.cancel(goal) end
    supply_goals.release(rec)
  elseif action ~= "status" then
    util.fail("Goal " .. goal.id .. " is " .. goal.status:lower() .. ", so it can't " .. action)
  end
  if action ~= "status" then util.stir() end
  if action ~= "status" and rec.job and rec.job.auto and rec.job.auto.goal_id == goal.id then jobs.cancel(rec) end
  local d = goals.describe(goal, action == "status")
  -- (What the engineer is at for this goal now, a wait on its crafting included.)
  if rec.job and rec.job.auto and rec.job.auto.goal_id == goal.id then d.engineer_now = jobs.describe(rec).doing end
  return d
end

-- A mining outpost (outpost.lua), a goal in the owner's ledger: the engineer plans, builds and measures it between
-- jobs. NO_PATCH is answered at once; NO_POWER_OR_FUEL, NO_ROOM and RATE_LIMIT come before anything is built.
tools.mine_patch = function(rec, args)
  local given = (args.per_second and 1 or 0) + (args.per_minute and 1 or 0) + (args.drills and 1 or 0) + (args.whole and 1 or 0)
  if given > 1 then util.fail("Give one of per_second, per_minute, drills or whole") end
  if (args.x == nil) ~= (args.y == nil) then util.fail("Give both x and y, or neither") end
  local rate_s
  if args.per_second then rate_s = tonumber(args.per_second)
  elseif args.per_minute then rate_s = tonumber(args.per_minute) / 60
  elseif not (args.drills or args.whole) then rate_s = 1 end
  if rate_s and not (rate_s > 0) then util.fail("The rate must be more than 0") end
  local goal, existing = outpost.add(rec, {resource = args.resource, rate_s = rate_s, drills = args.drills and math.floor(args.drills) or nil,
    whole = args.whole == true or nil, x = args.x and number_arg(args, "x") or nil, y = args.y and number_arg(args, "y") or nil})
  goals.evaluate(rec, goal)
  local d = goals.describe(goal)
  d.already_planned = existing or nil
  d.note = goal.status == "BLOCKED" and "It can't be done: tell your owner why, in a sentence."
    or "Started: the engineer plans the field (patch, drills, power or fuel), builds it between your jobs and measures the ore a second delivered; a goal_done event comes with what was built, or goal_blocked with the reason before anything is built. Don't build it yourself."
  return d
end
