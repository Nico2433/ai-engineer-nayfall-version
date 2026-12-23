-- Tools the helper app (and so the AI) can call for one owner's engineer. Their schemas are in
-- catalog.lua; tool_args.lua checks a call against its schema, and handlers still fail cleanly on bad values.
local catalog = require("scripts.net.catalog")
local sorted = require("scripts.core.sorted")
local tasks = require("scripts.job.tasks")
local util = require("scripts.core.util")
local copies = require("scripts.core.copy")
local locate = require("scripts.core.where")
require("scripts.core.containers")
require("scripts.combat.danger")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
require("scripts.job.jobs")
require("scripts.job.triggers")
require("scripts.auto.autopilot")
require("scripts.knowledge.power")
require("scripts.knowledge.plan")
require("scripts.production.goals")
require("scripts.production.outpost")
require("scripts.knowledge.imports")
require("scripts.auto.pollution")
require("scripts.knowledge.sources")
require("scripts.knowledge.reach")
require("scripts.production.salvage")
require("scripts.production.site")
require("scripts.crew.marks")
require("scripts.production.base_supply")
local defense = require("scripts.combat.defense")
require("scripts.combat.clear")
require("scripts.combat.capsule")
local vehicle = require("scripts.combat.vehicle")
require("scripts.combat.kit")
require("scripts.crew.memory")
require("scripts.auto.stash")
local common = require("scripts.tool.tools_common")
local tool_args = require("scripts.tool.tool_args")
require("scripts.tool.tools_observe")
local advice = require("scripts.tool.tools_advice")
require("scripts.tool.tools_recipes")
require("scripts.tool.tools_research")
require("scripts.tool.tools_goal")
require("scripts.tool.tools_action")
require("scripts.tool.tools_blueprint")
require("scripts.tool.tools_deconstruct")
require("scripts.tool.tools_combat")
require("scripts.tool.tools_cheat")
local M = {}
local tools = common.tools
M.lab_note = advice.lab_note -- (for test-planets)

tasks.run_tool = function(id, name, args) return M.run(id, name, args) end

-- One handler per catalog entry: a tool the AI is offered but can't run, or one it can't see, stops the mod loading.
do
  local listed = {}
  for _, def in ipairs(catalog.list) do
    if not tools[def.name] then error("catalog.lua lists " .. def.name .. ", which tools.lua has no handler for") end
    listed[def.name] = true
  end
  for name in pairs(tools) do
    if not listed[name] then error("tools.lua has a handler for " .. name .. ", which catalog.lua doesn't list") end
  end
end

-- Tools that move the engineer, use its hands or its inventory: refused while it builds the drills for
-- an order (rec.starter). Small models went on placing drills and hand-smelting meanwhile, undoing it.
local BUSY_WITH_ORDER = {craft = true, travel = true, walk_to = true, follow_me = true, come_to_me = true, mine = true, place = true, recover_corpse = true,
  pick_up = true, insert = true, take = true, give = true, steps = true, build_ghosts = true, blueprint = true, fortify = true, drive = true, clear = true}

-- What works aboard (in a pod, on a platform): looking, remembering, stopping, and the trip itself.
local ABOARD_OK = {travel = true, stop = true, observe = true, memory = true, inventory = true, remind_me = true, marks = true, recipes = true,
  items = true, plan = true}

-- The arguments each tool (or steps action) documents as an item, entity or recipe name, with the prototype
-- kinds each takes: only these are read as natural names (never goal ids, player names, notes or search text),
-- and only as one of those kinds (craft's "iron gear wheels" a recipe, give's an item).
local ITEM, RECIPE, SOURCE = {"item"}, {"recipe"}, {"item", "entity", "fluid", "tile"}
local NAME_ARGS = {find = {name = SOURCE}, recipes = {item = {"item", "fluid"}}, craft = {recipe = RECIPE},
  goal = {item = {"item", "fluid"}, recipe = RECIPE}, mine = {name = {"item", "entity"}}, place = {item = ITEM, recipe = RECIPE},
  insert = {item = ITEM}, take = {item = ITEM}, give = {item = ITEM}, build_ghosts = {name = {"entity", "item", "tile"}},
  cheat_items = {item = ITEM}, mine_patch = {resource = {"item", "entity"}}, plan = {goal = {"item", "fluid", "technology"}}}

-- With game.tick_paused (the map editor's time pause, a mod's or a command's) tools still run over RCON but no tick ever
-- advances: a job is accepted and never moves. Every answer says so, and the owner is told once per pause.
local PAUSED = "The game's time is paused (tick paused, e.g. the map editor): nothing moves or progresses until it is " ..
  "unpaused. Your job waits and goes on then; don't repeat the order, tell your owner to unpause."

-- The tools that start a far trip or a clear: not away from an attack on the base (`force` overrides; stop and the defense tools stay possible;
-- a clear at or near the attackers is always allowed).
local INTO_ATTACK = {clear = true, drive = true}
local function dispatch(id, name, args)
  local handler = tools[name]
  if not handler then util.fail("Unknown tool " .. tostring(name)) end
  -- (`stop` also holds for an engineer waiting to respawn: what it would carry on with afterwards is dropped.)
  local rec = name == "stop" and engineer.rec(id) or engineer.require(id)
  -- In a cargo pod or on a space platform there is no ground to work: only these (and what asks, not works) run. `travel` brings it down.
  if locate.aboard(rec) and not ABOARD_OK[name] then
    local t = rec.travel
    local platform = rec.entity.surface.platform
    local works = table.concat(sorted.keys(ABOARD_OK), ", ")
    util.fail(t and t.stage == "pod" and "I'm in a cargo pod: nothing on the ground works until it lands. Only these do: " .. works or
      ("I'm aboard " .. tostring(platform and platform.name or (t and t.name) or "a ship") .. " in the hub: no ground to work on. Only these work here " ..
        "(travel to go down): " .. works))
  end
  local st = rec.starter
  if st and BUSY_WITH_ORDER[name] then
    util.fail("You're still building the drills for your " .. st.order.kind .. " of " .. tostring(st.order.args.count) ..
      " " .. tostring(st.order.args.item) .. ", and then you do it; you'll get its job_done. Don't help by hand: wait. " ..
      "Only if your owner asks for something else now, call stop first (that drops the order)")
  end
  if rec.held_order and BUSY_WITH_ORDER[name] then
    util.fail("You're refueling the drills and furnaces your order needs (" .. rec.held_order.describe ..
      "), then it carries on by itself; you'll get its job_done. Don't help by hand: wait. " ..
      "Only if your owner asks for something else now, call stop first (that drops the order)")
  end
  -- What was changed to fit the schema, and natural names ("stone bricks") read as the prototype they mean: said in the
  -- result or the failure. (The caller's tables are copied when changed, never changed.)
  local read = {}
  args = tool_args.check(name, type(args) == "table" and args or {}, nil, read)
  local function natural(t, tool)
    local keys, copy = NAME_ARGS[tool], nil
    if not keys then return t end
    -- (Sorted keys: the note reads the same every time.)
    local names = sorted.keys(keys)
    for _, key in ipairs(names) do
      local n = util.natural_name(t[key], keys[key])
      if n then
        read[#read + 1] = "read '" .. t[key] .. "' as " .. n
        copy = copy or copies.shallow(t)
        copy[key] = n
      end
    end
    return copy or t
  end
  args = natural(args, name)
  if common.PLACED[name] then args = common.at_place(rec, args) end
  if INTO_ATTACK[name] and args.force ~= true and not (name == "drive" and vehicle.goes_alone(rec, args)) then
    local why = defense.attack_refusal(rec, args, name)
    if why then util.fail("Not started: " .. why .. ". Fortify or fight first; pass force true only if you must go anyway.") end
  end
  if name == "steps" and type(args.steps) == "table" then
    local steps
    for i, step in ipairs(args.steps) do
      local read_step = type(step) == "table" and natural(step, step.action) or step
      if read_step ~= step then
        steps = steps or {table.unpack(args.steps)}
        steps[i] = read_step
      end
    end
    if steps then
      args = copies.shallow(args)
      args.steps = steps
    end
  end
  if #read == 0 then return handler(rec, args) end
  local note = "(" .. table.concat(read, "; ") .. ")"
  local ok, result = pcall(handler, rec, args)
  if not ok then
    if type(result) == "table" and type(result.message) == "string" then result.message = result.message .. " " .. note end
    error(result, 0)
  end
  if type(result) == "table" then
    if result[1] == nil then result.read_as = note end -- (a list stays a list)
  elseif type(result) == "string" then result = result .. " " .. note end
  return result
end

-- A result with `started` as text is what tells the app a job began (it ends the turn and waits for the job's event). Said here
-- for every handler: one that replaced the job gets it from the job, so none can forget; one that started nothing says none.
local function say_started(id, before, result)
  local rec = engineer.rec(id)
  local job = rec and rec.job
  if job and job ~= before and type(result) == "table" and result[1] == nil and type(result.started) ~= "string" then
    result.started = job.describe
  end
end

function M.run(id, name, args)
  local rec = engineer.rec(id)
  local before = rec and rec.job
  local result = dispatch(id, name, args)
  say_started(id, before, result)
  if game.tick_paused and type(result) == "table" and result[1] == nil then
    result.game_paused = PAUSED
    -- (Once per pause: the tick stands still while it lasts.)
    local rec = engineer.rec(id)
    if BUSY_WITH_ORDER[name] and rec.paused_told ~= game.tick then
      rec.paused_told = game.tick
      gui.note(rec.id, "The game's time is paused (map editor?), so I can't move or work until you unpause it.")
    end
  end
  return result
end

return M
