-- Instant actions and jobs: stop, remind_me, walk_to, follow_me, come_to_me, mine, place, pick_up, insert, take, give, queue, build_ghosts, steps (and the jobs.get_items / jobs.saving_plates hooks).
local labs = require("scripts.core.labs")
local geometry = require("scripts.core.geometry")
local tasks = require("scripts.job.tasks")
local util = require("scripts.core.util")
local core_proto = require("scripts.core.proto")
local copies = require("scripts.core.copy")
local jobs = require("scripts.job.jobs")
local chain = require("scripts.core.job_chain")
local crafts = require("scripts.crew.crafts")
local autopilot = require("scripts.auto.autopilot")
local goals = require("scripts.production.goals")
local common = require("scripts.tool.tools_common")
local catalog = require("scripts.core.catalog")
local tools = common.tools
local number_arg = common.number_arg
local waiting_output = common.waiting_output
local FURTHER_RADIUS = common.FURTHER_RADIUS
local off_world = common.off_world
tools.stop = function(rec, args)
  -- (With the autopilot off this is the player's word passed on. With it on nothing would ever let go of a held corpse.)
  local had = jobs.stop(rec, not (storage.keep_busy or {})[rec.id] and "passed" or nil)
  local cancelled = 0
  if args.crafting then
    cancelled = crafts.stop(rec) -- (also holds the automatic crafting: kit, upkeep, autopilot, until a new request)
  end
  -- Dead: the job ended with the body, but its task and the queue are still there.
  local body = rec.entity and rec.entity.valid
  if not body then had = tasks.stopped_while_dead(rec.id) or had end
  return {stopped = had, crafting_cancelled = cancelled > 0 or nil, held = body and common.stop_holds(rec) or nil}
end

-- One pending reminder per engineer; a new one replaces it. jobs.tick emits the `reminder` event.
tools.remind_me = function(rec, args)
  local seconds = args.seconds or 60
  rec.remind = {tick = game.tick + seconds * 60, note = args.note}
  return {remind_in_seconds = seconds}
end

---------------------------------------------------------------------------
-- Jobs (finish later with a job_done / job_failed event)

-- (A copy marked `external`, what the player or the model asked for: a walk or a take is then judged as an order (knowledge/calm),
-- and kinds.pickup refuses a chest that isn't the engineer's own empty one unless `force`.)
local function external_marked(_, args)
  local copy = copies.shallow(args)
  copy.external = true
  return copy
end
tools.walk_to = function(rec, args)
  if not args.base then
    if args.x == nil and args.y == nil then util.fail("walk_to needs x and y, or place (a remembered name)") end
    number_arg(args, "x"); number_arg(args, "y")
  end
  return jobs.start(rec, "walk", external_marked(rec, args))
end
-- Up a rocket to a platform, down to a planet (job kind travel): `to` a planet or a ship, `fly` only for the ship named as its own.
tools.travel = function(rec, args)
  local r = jobs.start(rec, "travel", {to = args.to, fly = args.fly == true, force = args.force == true})
  r.warnings = rec.job and rec.job.warnings
  return r
end
-- (Who: `player`, or `engineer`, an id or name; none: whoever asked, a guest, else the owner. After `defense arm` it waits for the arming.)
tools.follow_me = function(rec, args) return jobs.start_after(rec, "follow", {player = args.player, engineer = args.engineer}) end
tools.come_to_me = function(rec, args) return jobs.start_after(rec, "come", {player = args.player, engineer = args.engineer}) end
-- Small models hand-mine ore for plates that are already waiting in furnaces: say so when they do.
local function plates_waiting(rec, ore)
  local e = rec.entity
  local waiting = waiting_output(rec, FURTHER_RADIUS)
  for _, rname in ipairs(core_proto.recipes_using(ore)) do
    local recipe = e.force.recipes[rname]
    local i, p = recipe.ingredients[1], recipe.prototype.main_product
    if util.crafted_by(recipe, {smelting = true}) and i and i.name == ore and p and waiting[p.name] then
      local w = waiting[p.name]
      return w.count .. " " .. p.name .. " are already smelted, waiting at " .. geometry.short_text(w.at[1]) ..
        ": if you need plates, stop this and take those instead"
    end
  end
end

-- The owner's rule: more than jobs.HAND_MAX (10) ore, coal or stone isn't mined by hand; drills make it.
-- Rocks and trees asked for by name are fine (no drill mines those), and so is anything this planet has no
-- patch near home of, or no drill it can make and fuel for (jobs.from_patch: Obsidiax's stone off rock plants).
local function hand_mining_check(rec, name, count, where)
  if type(name) ~= "string" or (count or 10) <= jobs.HAND_MAX then return end
  local proto = prototypes.entity[name]
  local item = (proto and proto.type == "resource" and name) or (prototypes.item[name] and name)
  if item and jobs.from_patch(item, rec) then
    util.fail((where or "") .. "Not more than " .. jobs.HAND_MAX .. " " .. item .. " by hand: call give or insert with the item you " ..
      "want and its count instead. They take it from the base's drills, furnaces and chests, and if there are none, " ..
      "you build drills for it first, by themselves")
  end
end

tools.mine = function(rec, args)
  hand_mining_check(rec, args.name, args.count)
  -- The same mine job, asked again while it runs (a crafting_done wake asking for what is already being mined): not
  -- started over, which would drop what it has mined and walked to; it is said to be running.
  local running = not args.targets and chain.find(rec, function(job)
    return job.kind == "mine" and not job.auto and not job.targets and job.arg == args.name and job.wanted == (args.count or job.every and job.wanted or 10)
  end)
  if running then
    local item = running.item
    local got = item and (rec.entity.get_item_count(item) - (running.start_count or 0)) or running.mined
    return {already_running = true, started = running.describe, running = running.describe, mined_so_far = got, wanted = running.wanted,
      note = "The same mine job is already running (" .. got .. " of " .. running.wanted .. " so far): it was not restarted. A job_done event comes when it ends."}
  end
  -- (Nothing drops it by hand: an import says who can bring it. The job says so too when none is in reach.)
  local started, result = pcall(jobs.start, rec, "mine", args)
  if not started then
    local away = off_world(rec, args.name, nil, tonumber(args.count))
    if away then util.fail(away) end
    error(result, 0)
  end
  local proto = prototypes.entity[tostring(args.name)]
  local ore = (proto and proto.type == "resource" and args.name) or (prototypes.item[tostring(args.name)] and args.name)
  local note = ore and type(result) == "table" and plates_waiting(rec, ore)
  if note then result.note = result.note and (result.note .. ". " .. note) or note end
  return result
end
tools.place = function(rec, args)
  -- (A chest near the engineer's own drill snaps onto its output only when asked for through this tool, never for a planner's own placements.)
  local copy = copies.shallow(args)
  copy.snap = true
  return jobs.start(rec, "place", copy)
end
-- Science packs put into a lab while a goal makes them: the insert goes ahead (an explicit request for N is honoured) and the result carries an
-- advisory pointing to the goal, which feeds the labs by itself. Only here, at the tool boundary: the engineer's own feeding steps never get one.
local function lab_advisory(rec, args)
  if not (type(args.item) == "string" and type(args.x) == "number" and type(args.y) == "number") then return nil end
  local e = rec.entity
  -- (A pack is whatever the lab at that spot takes as input: the item's own type no longer says, 2.1 has no "tool" type.)
  local lab = labs.at(e.surface, {args.x, args.y})
  if not (lab and labs.takes_item(lab.prototype, args.item)) then return nil end
  for _, goal in ipairs(goals.here(rec)) do
    if goal.item == args.item and goals.running(goal) then
      return "Goal " .. goal.id .. " makes " .. args.item .. ": a science goal keeps labs supplied with packs, so there's no need to insert them by hand in bulk " ..
        "(if research is too slow, cancel it and add it again at a higher rate). This insert goes ahead because it was asked for"
    end
  end
end
-- A farm's seed loop (farm.lua) runs by itself: its assembler makes the seeds and its arm brings them back to the tower. Seeds taken out
-- of it, or things put into it, leave the loop with no seed to return ("crafted 40, returned 0"), so the owner's AI is turned away from
-- the assembler, and from taking out of the loop's own fuel chests; fuel put into those is welcome.
local function loop_part_refusal(rec, args, taking)
  if type(args.x) ~= "number" or type(args.y) ~= "number" then return end
  for _, entity in ipairs(rec.entity.surface.find_entities_filtered{position = {x = args.x, y = args.y}, radius = 0.5, force = rec.entity.force,
      type = {"assembling-machine", "container"}}) do
    if goals.fuel_chest(entity) and (entity.type == "assembling-machine" or taking) then
      util.fail("The " .. entity.name .. " at " .. geometry.short_text(args) .. " is part of a farm goal's seed loop: it makes the seeds and " ..
        "returns them to the tower by itself, and " .. (taking and "taking from" or "putting into") .. " it by hand breaks the loop. " ..
        "Leave it alone; goal status says how the farm is doing" .. (taking and "" or ", and its fuel chests may be given fuel"))
    end
  end
end

-- Calls from outside name an item (and with a count what is missing is got), or say all=true for all that is carried.
local function external_insert(rec, args, where)
  if args.all then
    if args.item ~= nil or args.count ~= nil then util.fail((where or "") .. "all=true puts in everything you carry: leave out item and count") end
  elseif not args.item then
    util.fail((where or "") .. "insert needs item (and count to put that many), or all=true for everything you carry")
  end
  loop_part_refusal(rec, args, false)
  local copy = copies.shallow(args)
  copy.external, copy.hold = true, jobs.named_hold(rec, args)
  return copy
end
-- Calls from outside (the AI's, and queued tasks when their turn comes) name an item, or say all=true for
-- everything. The engineer's own jobs start kinds.take directly, where no item still means everything.
-- (A copy marked `external`: kinds.take asks a count for a chest too, for one that wasn't there yet when the call was sent.)
local function external_take(rec, args, where)
  local why
  -- (While it arms, and for five minutes after.)
  local d, arming = rec.defense, jobs.arming(rec)
  local armed = arming and (arming.begun or game.tick) or d and d.arm_done and game.tick - d.arm_done < 5 * 3600 and d.arm_done
  if args.all then
    if args.item ~= nil or args.count ~= nil then why = "all=true takes everything: leave out item and count"
    -- Right after arm, what its plan uses is already on it: emptying a chest then takes armors, capsules and ammo it has no use for. The
    -- owner's word after it is their answer.
    elseif armed and not util.owner_since(rec, armed) then
      why = "defense arm just took what the plan uses; take with all=true would empty the chest of gear you don't need. Name the items with item and count, or ask your owner if they want everything: once they say yes, call it again."
    end
  elseif not args.item then
    why = "take needs item (and count for a chest); observe shows what's there. all=true takes everything, " ..
      "only when the player explicitly asked for that"
  end
  if why then util.fail((where or "") .. why) end
  loop_part_refusal(rec, args, true)
  local copy = copies.shallow(args)
  copy.external, copy.hold = true, jobs.named_hold(rec, args)
  jobs.check_take_count(rec, copy, where)
  return copy
end
local function external_mine(rec, args, where)
  hand_mining_check(rec, args.name, args.count, where)
  return args
end

-- What a call from outside is refused for, by action, and how its arguments are marked: whatever holds only for the AI's calls goes here,
-- so it holds for the call alone, as a step of `steps` and as what `queue` adds.
local EXTERNAL = {insert = external_insert, take = external_take, mine = external_mine, pick_up = external_marked, walk_to = external_marked}
local function external_step(rec, step, i)
  local check = type(step) == "table" and EXTERNAL[step.action]
  return check and check(rec, step, "Step " .. i .. ": ") or step
end

tools.pick_up = function(rec, args)
  local result = jobs.start(rec, "pickup", external_marked(rec, args))
  if rec.job and rec.job.left_bare and type(result) == "table" then result.left_bare = rec.job.left_bare end
  return result
end
tools.insert = function(rec, args)
  local result = jobs.start(rec, "insert", external_insert(rec, args))
  local advisory = lab_advisory(rec, args)
  if advisory and type(result) == "table" then result.advisory = advisory end
  return result
end
tools.take = function(rec, args)
  local result = jobs.start(rec, "take", external_take(rec, args))
  -- (A take from a line says when a chest near by has it all.)
  if rec.job and rec.job.hint and not result.note then result.note = rec.job.hint end
  return result
end

tools.give = function(rec, args) return jobs.start(rec, "give", args) end

tools.queue = function(rec, args)
  local action = args.action or (args.tool and "add") or "list"
  if action == "add" then
    if not args.tool then util.fail("add needs tool: the job tool to queue") end
    -- (Refused now rather than pausing the queue when its turn comes.)
    local queued = args.args or {}
    if EXTERNAL[args.tool] then EXTERNAL[args.tool](rec, queued) end
    if args.tool == "steps" then
      for i, step in ipairs(queued.steps) do external_step(rec, step, i) end
    end
    local added = tasks.add(rec.id, args.tool, args.args, args.title, "ai")
    return {queued = added, queue = tasks.list(rec.id)}
  end
  if action == "list" then return tasks.list(rec.id) end
  return tasks.act(rec.id, action, args.id)
end

-- Ghosts around a point, built one by one (jobs' kind "ghosts"): items got like the build order gets them.
tools.build_ghosts = function(rec, args)
  if args.x ~= nil or args.y ~= nil then number_arg(args, "x"); number_arg(args, "y") end
  -- Robots first (jobs.robots_cover): ghosts all under construction robots are left to them, unless asked by_hand.
  if not args.by_hand and not args.only then
    local e = rec.entity
    local radius = args.radius or 32
    local found = jobs.ghosts_in(rec, args, {x = tonumber(args.x) or e.position.x, y = tonumber(args.y) or e.position.y}, radius)
    if jobs.robots_cover(rec, found) then
      return {started = false, ghosts = #found,
        note = "All " .. #found .. " ghosts are under construction robots with robots free: they build them, the engineer doesn't walk. by_hand true builds them by hand."}
    end
  end
  return jobs.start(rec, "ghosts", external_marked(rec, args))
end
-- How many of an item can be had without crafting or gathering, past what's held, and whether the getting can gather
-- a raw one (autopilot's to_hand: both its own).
jobs.to_hand = function(rec, by) return autopilot.to_hand(rec, by) end

-- (`by`: whose order what is got is for; nil: the engineer's own work.)
-- (`made`: an item whose own far stock the asker didn't count, so what is short of it is made, not fetched from there.)
jobs.get_items = function(rec, list, label, by, made)
  autopilot.live_here(rec)
  return autopilot.nested(rec, function()
    return autopilot.H.get_items(rec, autopilot.survey(rec), list, label, {by = by, made = made})
  end)
end
-- While a goal saves plates up to build with (cells' saving_plates), other work doesn't fetch plates.
jobs.saving_plates = function(rec)
  local saving = rec.auto and rec.auto.saving_plates
  return saving ~= nil and game.tick < saving.till
end

tools.steps = function(rec, args)
  local steps = args.steps
  local checked = {}
  for i, step in ipairs(steps) do
    if type(step) ~= "table" or not jobs.STEP_ACTIONS[step.action] then
      util.fail("Step " .. i .. ": action must be one of " .. table.concat(catalog.STEP_ACTIONS, ", "))
    end
    -- (The others that go somewhere require x and y.)
    if step.action == "walk_to" and not step.base then number_arg(step, "x"); number_arg(step, "y") end
    checked[i] = external_step(rec, step, i)
    -- (Somebody named this building for this spot: job/build_site.lua. A chest near its drill goes to the drill's output, as by `place`.)
    if step.action == "place" then
      checked[i] = copies.shallow(checked[i])
      checked[i].asked, checked[i].snap = true, true
    end
  end
  return jobs.start(rec, "steps", {steps = checked})
end
