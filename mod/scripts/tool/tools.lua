-- Tools the helper app (and so the AI) can call for one owner's engineer. Their schemas are in
-- catalog.lua; tool_args.lua checks a call against its schema, and handlers still fail cleanly on bad values.
local barred = require("scripts.core.barred")
local catalog = require("scripts.core.catalog")
local sorted = require("scripts.core.sorted")
local tasks = require("scripts.job.tasks")
local util = require("scripts.core.util")
local copies = require("scripts.core.copy")
local locate = require("scripts.core.where")
require("scripts.core.containers")
require("scripts.knowledge.danger")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
local jobs = require("scripts.job.jobs")
require("scripts.crew.triggers")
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
require("scripts.knowledge.site")
require("scripts.crew.marks")
require("scripts.job.base_supply")
local defense = require("scripts.combat.defense")
require("scripts.combat.clear")
require("scripts.combat.capsule")
local vehicle = require("scripts.combat.vehicle")
require("scripts.combat.kit")
require("scripts.crew.memory")
require("scripts.production.stash")
local common = require("scripts.tool.tools_common")
local tool_args = require("scripts.tool.tool_args")
require("scripts.tool.tools_observe")
local advice = require("scripts.tool.tools_advice")
local stopped = require("scripts.crew.stopped")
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
  for name in pairs(catalog.TRAITS) do
    if not listed[name] then error("catalog.TRAITS names " .. name .. ", which catalog.lua doesn't list") end
  end
  for name in pairs(tools) do
    if not listed[name] then error("tools.lua has a handler for " .. name .. ", which catalog.lua doesn't list") end
  end
end

-- Tools that move the engineer, use its hands or its inventory: refused while it builds the drills for
-- an order (rec.starter). Small models went on placing drills and hand-smelting meanwhile, undoing it.
-- (What each tool is, that and more: catalog.TRAITS.)
local function trait(name) return catalog.TRAITS[name] or {} end
local aboard_works = {}
for _, name in ipairs(sorted.keys(catalog.TRAITS)) do
  if catalog.TRAITS[name].aboard then aboard_works[#aboard_works + 1] = name end
end

-- With game.tick_paused (the map editor's time pause, a mod's or a command's) tools still run over RCON but no tick ever
-- advances: a job is accepted and never moves. Every answer says so, and the owner is told once per pause.
local PAUSED = "The game's time is paused (tick paused, e.g. the map editor): nothing moves or progresses until it is " ..
  "unpaused. Your job waits and goes on then; don't repeat the order, tell your owner to unpause."

-- The tools that start a far trip or a clear (`attack`): not away from an attack on the base (`force` overrides; stop and the defense tools stay possible;
-- a clear at or near the attackers is always allowed).
local function dispatch(id, name, args)
  local handler = tools[name]
  if not handler then util.fail("Unknown tool " .. tostring(name)) end
  -- (`stop` also holds for an engineer waiting to respawn: what it would carry on with afterwards is dropped.)
  local rec = name == "stop" and engineer.rec(id) or engineer.require(id)
  -- In a cargo pod or on a space platform there is no ground to work: only these (and what asks, not works) run. `travel` brings it down.
  if locate.aboard(rec) and not trait(name).aboard then
    local t = rec.travel
    local platform = rec.entity.surface.platform
    local works = table.concat(aboard_works, ", ")
    util.fail(t and t.stage == "pod" and "I'm in a cargo pod: nothing on the ground works until it lands. Only these do: " .. works or
      ("I'm aboard " .. tostring(platform and platform.name or (t and t.name) or "a ship") .. " in the hub: no ground to work on. Only these work here " ..
        "(travel to go down): " .. works))
  end
  local st = rec.starter
  -- (A player's word against the drills of the order they are built for: they are dropped, and the call is that order.)
  if st and type(args) == "table" and args.no_drills == true and st.order.kind == (name == "build_ghosts" and "ghosts" or name) then
    jobs.drop_starter(rec)
    st = nil
  end
  if st and trait(name).busy then
    util.fail("You're still building the drills for your " .. st.order.kind .. " of " .. tostring(st.order.args.count) ..
      " " .. tostring(st.order.args.item) .. ", and then you do it; you'll get its job_done. Don't help by hand: wait. " ..
      "If they want no drills for it, the same call with no_drills true. " ..
      "Only if your owner asks for something else now, call stop first (that drops the order)")
  end
  if rec.held_order and trait(name).busy then
    util.fail("You're refueling the drills and furnaces your order needs (" .. rec.held_order.describe ..
      "), then it carries on by itself; you'll get its job_done. Don't help by hand: wait. " ..
      "Only if your owner asks for something else now, call stop first (that drops the order)")
  end
  -- What was changed to fit the schema, and natural names ("stone bricks") read as the prototype they mean: said in the
  -- result or the failure. (The caller's tables are copied when changed, never changed.)
  local read = {}
  args = tool_args.check(name, type(args) == "table" and args or {}, nil, read)
  local function natural(t, tool)
    local keys, copy = trait(tool).names, nil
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
  if trait(name).placed then
    local said
    args, said = common.at_place(rec, args, name == "walk_to")
    read[#read + 1] = said
  end
  if trait(name).attack and args.force ~= true and not (name == "drive" and vehicle.goes_alone(rec, args)) then
    local why = defense.attack_refusal(rec, args, name)
    if why then util.fail("Not started: " .. why .. ". Fortify or fight first; pass force true only if you must go anyway.") end
  end
  if name == "steps" and type(args.steps) == "table" then
    local steps
    for i, step in ipairs(args.steps) do
      local read_step = type(step) == "table" and natural(step, step.action) or step
      -- (A walk of the list takes a place's name as `walk_to` itself does, and is told of the same way.)
      if type(read_step) == "table" and read_step.action == "walk_to" then
        local said
        read_step, said = common.at_place(rec, read_step, true)
        read[#read + 1] = said
      end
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
  local ok, result = util.try(handler, rec, args)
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

-- Whether a call that wasn't refused began the next thing: what each tool's calls are, catalog.TRAITS says (`starts`).
local function began(rec, name, args, before, result)
  local t = trait(name)
  if t.starts == false or type(result) == "table" and result.started == false then return false end
  if t.queued and jobs.queue_paused(rec) then return false end
  if rec.job and rec.job ~= before or t.starts == true then return true end
  if not t.starts then return false end
  args = type(args) == "table" and args or {}
  local needs = t.starts[args.action or (t.bare and args[t.bare] and "add")]
  if type(needs) ~= "table" then return needs == true end
  for _, key in ipairs(needs) do if args[key] then return true end end
  return false
end

function M.run(id, name, args)
  local rec = engineer.rec(id)
  local before = rec and rec.job
  local result = barred.during(rec, dispatch, id, name, args)
  say_started(id, before, result)
  local after = engineer.rec(id)
  if after and began(after, name, args, before, result) then
    stopped.moved_on(after)
    if trait(name).asks then stopped.asked(after, trait(name).asks) end
  end
  -- (A Stop or a new order that cut a clear says what it leaves standing, whichever handler made the reply.)
  local owned = engineer.rec(id)
  local _, turrets = jobs.cut_turrets(owned or {})
  if turrets and type(result) == "table" and result[1] == nil then result.left_behind = turrets end
  if game.tick_paused and type(result) == "table" and result[1] == nil then
    result.game_paused = PAUSED
    -- (Once per pause: the tick stands still while it lasts.)
    local rec = engineer.rec(id)
    if trait(name).busy and rec.paused_told ~= game.tick then
      rec.paused_told = game.tick
      gui.note(rec.id, "The game's time is paused (map editor?), so I can't move or work until you unpause it.")
    end
  end
  return result
end

return M
