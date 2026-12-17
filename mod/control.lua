-- AI Engineer (Nayfall version): a second engineer driven by a model through the helper app. A fork of AI Engineer by Xvv.
-- The mod's name is `ai-engineer-nayfall`; the settings, locale keys, custom inputs and the `aie` command keep the original's `ai-engineer-*`/`aie`
-- names: info.json declares `! ai-engineer` (incompatible), so the original can never be loaded beside this mod and nothing clashes.
-- The memory collector in generational mode (docs/plans/fluids-complex.md, planner ticks): the planner's route calls churn a lot of small tables and strings,
-- and the default (incremental) collector turned that into single calls of 3-9 ms (a row of seven machines: 25 of 174,000 calls over 2.5 ms; none, and 10 MB
-- instead of 26, in this mode). Set in the main chunk, so it holds on a new game and on every load alike. Nothing in the simulation reads the collector (no
-- __gc, no collectgarbage("count"), weak tables only for caches looked up by live keys: fluid_line RT, goals OWNERS and GRAPH_CACHE).
local gc_ok, gc_result = pcall(collectgarbage, "generational")

local util = require("scripts.util")
-- (What the call answered, said once in the log and kept for the tests: ok and 0 when this runtime took the mode.)
util.gc = {ok = gc_ok, result = gc_result}
log("AI engineer: garbage collector, generational mode: " .. tostring(gc_ok) .. " (" .. tostring(gc_result) .. ")")
local engineer = require("scripts.engineer")
local jobs = require("scripts.jobs")
local gui = require("scripts.gui")
local bridge = require("scripts.bridge")
local autopilot = require("scripts.autopilot")
local goals = require("scripts.goals")
local director = require("scripts.director")
local corpse = require("scripts.corpse")
local tasks = require("scripts.tasks")
local tools = require("scripts.tools")
local world = require("scripts.world")
local compat = require("scripts.compat.loader")
local marks = require("scripts.marks")
local roster = require("scripts.roster")
local base_supply = require("scripts.base_supply")
local farm = require("scripts.farm")
local outpost = require("scripts.outpost")
local defense = require("scripts.defense")
local chart = require("scripts.chart")
local storm = require("scripts.storm")
local memory = require("scripts.memory")
local replace = require("scripts.replace")

local function init_storage()
  storage.seq = storage.seq or 0
  storage.events = storage.events or {}
  storage.apps = storage.apps or {}            -- app id -> owner player index
  storage.pairing = storage.pairing or {}      -- code -> {app, tick}
  storage.engineers = storage.engineers or {}  -- engineer id -> {id, owner (player index), entity, name, job, ...} (engineer.lua)
  storage.next_engineer = storage.next_engineer or 1 -- the next engineer id (monotonic, never recycled)
  storage.path_requests = storage.path_requests or {}
  storage.chat_log = storage.chat_log or {}
  storage.status = storage.status or {}
  storage.keep_busy = storage.keep_busy or {} -- engineer id -> true
  storage.options = storage.options or {}     -- owner player index -> {cheats}, from the app's poll
  storage.models = storage.models or {}       -- app id -> {catalog, active, pending, request} (bridge.lua, protocol 5)
  storage.app_pairing = storage.app_pairing or {} -- app id -> pairing generation (bridge.lua), new on every pairing
  storage.ai_turn = storage.ai_turn or {}     -- engineer id -> tick the AI was last seen in a turn
  storage.cams = storage.cams or {}           -- player index -> {body, ...} while /ai-cam follows the engineer
  storage.timelapses = storage.timelapses or {} -- player index -> {folder, interval, ...} while /ai-timelapse runs
  -- The world profile's caches and revisions (world.lua), and reach.fuel_for's answers.
  storage.world_static = storage.world_static or {}   -- surface index -> static facts
  storage.world_dynamic = storage.world_dynamic or {} -- force index -> surface index -> center "|" owner -> {dynamic, status, till, stale}
  storage.world_rev = storage.world_rev or {}         -- force index -> surface index -> revision
  storage.fuel_for = storage.fuel_for or {}           -- surface|force|machine|center -> {fuel, till}
  -- Identifies this save to the app, which keeps one conversation per save.
  storage.session = storage.session or string.format("%x-%x", game.surfaces[1].map_gen_settings.seed, game.tick)
end

script.on_init(function()
  init_storage()
  storage.schema = engineer.SCHEMA -- (a new game needs no migration)
end)
script.on_configuration_changed(function()
  init_storage()
  bridge.migrate_models() -- (the app's active model is its default now)
  engineer.migrate() -- first: the GUI and goal migrations and everything after address engineers by id
  gui.migrate()
  goals.migrate()
  -- Prototypes may have changed: cached world facts and fuels are worked out again.
  world.reset()
  storage.fuel_for = {}
  storage.fuel_items = {} -- (goals.fuel_item's per-surface default)
  -- Engineers from before they started with the kit and armed; labels redrawn in the current style.
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    engineer.give_kit(rec); engineer.arm(rec); engineer.decorate(rec)
  end
end)

-- RCON only: the helper app's channel. Players (cmd.player_index set) are refused.
commands.add_command("aie", {"command-help.aie"}, function(cmd)
  if cmd.player_index then return end
  local ok, request = pcall(helpers.json_to_table, cmd.parameter or "")
  local response = bridge.handle(ok and request or nil)
  -- A LocalisedString is translated only when printed directly, not inside JSON: an op's `localised`
  -- (the tips op's texts) goes raw after the JSON line.
  local localised = response.localised
  response.localised = nil
  rcon.print(helpers.table_to_json(response))
  if localised then
    -- A bad LocalisedString (too deep, too many parameters) errors here, after the JSON line: say so in a
    -- marker line the app turns into an error (PRINT_FAILED in rust/crates/engineer-core/src/tips.rs).
    local printed, err = pcall(rcon.print, localised)
    if not printed then rcon.print("\x15print failed: " .. tostring(err):gsub("[\r\n]", " ")) end
  end
end)

commands.add_command("ai", {"command-help.ai"}, function(cmd)
  local player = cmd.player_index and game.get_player(cmd.player_index)
  if not player then return end
  local text = cmd.parameter or ""
  -- `/ai` alone is for quick messages, not the window (its button and key open that): it says how.
  if text:match("^%s*$") then
    player.print({"ai-engineer.usage"})
    return
  end
  local err = bridge.player_says(player, text)
  if err then player.print(err) end
end)

-- The shortcut bar button and its key: the chat window.
local function toggle_window(event)
  local player = game.get_player(event.player_index)
  if not player then return end
  bridge.toggle_window(player)
end
script.on_event("ai-engineer-toggle", toggle_window)
script.on_event(defines.events.on_lua_shortcut, function(event)
  if event.prototype_name == "ai-engineer-toggle" then toggle_window(event) end
end)

commands.add_command("ai-pair", {"command-help.ai-pair"}, function(cmd)
  local player = cmd.player_index and game.get_player(cmd.player_index)
  if not player then return end
  local err = bridge.pair(player, (cmd.parameter or ""):match("^%s*(%d+)%s*$"))
  if err then player.print(err) end
end)

-- Filming: a camera following the engineer, and timelapse screenshots.
for name, handler in pairs({["ai-cam"] = director.cam_command, ["ai-timelapse"] = director.timelapse_command}) do
  commands.add_command(name, {"command-help." .. name}, function(cmd)
    local player = cmd.player_index and game.get_player(cmd.player_index)
    if not player then return end
    local err = handler(player, cmd.parameter)
    if err then player.print(err) end
  end)
end

script.on_event(defines.events.on_tick, function(event)
  jobs.tick(event)
  gui.tick()
  director.tick(event)
  compat.tick()
  base_supply.tick()
end)
-- Using the base switched off: its cache and scans go at once. (Switched on, an order still collecting the
-- old way keeps only the engineer's own buildings from then on: jobs' `collected`.)
script.on_event(defines.events.on_runtime_mod_setting_changed, function(event)
  if event.setting == base_supply.SETTING and not base_supply.on() then base_supply.drop() end
  -- Who may use which engineer (or how many a player may have) changed: every open window checks again and draws its picker anew.
  if event.setting == "ai-engineer-access" or event.setting == "ai-engineer-whitelist" or event.setting == "ai-engineer-blacklist"
    or event.setting == "ai-engineer-max-per-player" then
    gui.rebuild_all()
  end
end)
-- Farm goals count their harvest from what their tower mines, never from stock (farm.tower_mined); a tower the
-- engineer builds for one is bound to it (farm.placed).
jobs.on_placed = function(rec, entity) farm.placed(rec, entity) outpost.placed(rec, entity) goals.part_placed(rec, entity) replace.placed(rec, entity) end
jobs.place_guard = goals.place_guard
-- What the engineers remember (memory.lua): a chest or vehicle destroyed, and a little upkeep now and then.
script.on_event(defines.events.on_object_destroyed, memory.destroyed)
script.on_nth_tick(90, function() memory.tick() replace.tick() end)
script.on_event(defines.events.on_tower_mined_plant, farm.tower_mined)
script.on_event(defines.events.on_tower_planted_seed, farm.tower_planted)
script.on_event(defines.events.on_pre_player_left_game, function(event)
  director.player_left(game.get_player(event.player_index))
end)
script.on_event(defines.events.on_script_path_request_finished, jobs.path_finished)
-- Keep-busy's build order picks the next job when the engineer is free.
-- The corpse comes first (an engineer that just respawned goes back for its things when that's safe), then
-- the task queue, then keep-busy's build order.
script.on_nth_tick(30, function(event)
  chart.tick()
  corpse.tick()
  tasks.tick()
  autopilot.tick(event)
end)

script.on_event(defines.events.on_gui_click, function(event)
  local element = event.element
  if not (element and element.valid) then return end
  local player = game.get_player(event.player_index)
  gui.clicked(player, element)
  -- Only this mod's current window acts. The engineer it displays is the one every control and confirmation is bound to; a window
  -- whose engineer is not (any more) one the player may use, or not the one selected, does nothing but draw itself again.
  local ours = gui.is_ours(player, element)
  local shown, open = gui.displayed(player)
  local function current()
    if not (ours and open) then return false end
    local rec = shown and storage.engineers[shown]
    local fine = shown ~= nil and (rec ~= nil and util.may_use(rec, player) and (rec.owner ~= player.index or util.owned_selected(player.index) == shown)
      and (rec.owner == player.index or gui.guest_open(player)))
    if not fine then
      player.print({"ai-engineer-roster.stale-window"})
      gui.rebuild(player)
    end
    return fine
  end
  -- Management and the owner's own controls: the displayed engineer must be theirs, rechecked right here.
  local function mine()
    if not current() then return nil end
    local rec = shown and storage.engineers[shown]
    if rec and rec.owner == player.index then return shown end
    return nil
  end
  if element.name == "aie_close" then
    gui.toggle(player)
  elseif element.name == "aie_send" then
    -- (A draft stays in its field when the window was stale: nothing is sent, nothing is redirected.)
    if current() then
      local err = bridge.player_says(player, gui.take_input(player), shown)
      if err then player.print(err) end
    end
  elseif element.name == "aie_stop" then
    local id = mine()
    if id then bridge.player_says(player, "stop", id) end
  elseif element.name == "aie_size" then
    gui.cycle_size(player, event.button == defines.mouse_button_type.right and -1 or 1)
  elseif element.name == "aie_follow" then
    gui.toggle_follow(player)
  elseif element.name == "aie_log_lines" then
    gui.toggle_log_lines(player)
  elseif element.name == "aie_view" then
    if gui.toggle_view(player) == "tasks" then
      local id = gui.shown_engineer(player)
      if id then bridge.refresh_tasks(id) end
    end
  elseif element.tags and (element.tags.aie_task or element.tags.aie_queue or element.tags.aie_goal)
    and not gui.guest_open(player) then
    -- The tasks view's buttons: the owner's own queue and goals only (the window is the owner's), for the engineer it displays.
    local tags = element.tags
    local id = mine()
    if not id then return end
    local ok, err = pcall(function()
      if not id then return end
      if tags.aie_queue then tasks.act(id, tags.aie_queue)
      elseif tags.aie_task then tasks.act(id, tags.act, tags.aie_task)
      else tools.run(id, "goal", {action = tags.act, id = tags.aie_goal}) end
    end)
    if not ok then player.print(type(err) == "table" and err.message or tostring(err)) end
    if id then bridge.refresh_tasks(id) end
  elseif element.name == "aie_create" or element.name == "aie_remove" or element.name == "aie_assign" or element.name == "aie_unassign" then
    -- The picker's controls: the same handlers as /ai create | remove | assign | unassign (roster.lua), owners only, for the
    -- engineer the window displays (create needs none).
    local action = element.name:sub(5)
    if not ours then return end -- (Create needs no engineer, but it is this mod's current window's button)
    local id = action ~= "create" and mine() or nil
    if action ~= "create" and not id then return end
    local who = (action == "assign" or action == "unassign") and gui.who_text(player) or nil
    local answer = roster.gui_action(player, action, who, id)
    if answer and answer ~= "" and not gui.show_here(player, "AI Engineer", answer) then player.print(answer) end
  elseif element.name == "aie_help" then
    bridge.help(player)
  elseif element.name == "aie_clear" then
    -- Armed for the engineer shown: the second click counts only for the same one, and only its owner clears.
    local id = mine()
    if id and gui.confirm_clear(player, id) then bridge.clear_for(player, id) end
  end
end)

-- Map pings ([gps=...] in plain chat): kept for the engineers whose owner or allowed players sent them (marks.lua).
script.on_event(defines.events.on_console_chat, function(event)
  local player = event.player_index and game.get_player(event.player_index)
  if player and event.message then marks.record(player, event.message) end
end)

script.on_event(defines.events.on_gui_hover, function(event)
  if event.element.valid then gui.hover(game.get_player(event.player_index), event.element, true) end
end)
script.on_event(defines.events.on_gui_leave, function(event)
  if event.element.valid then gui.hover(game.get_player(event.player_index), event.element, false) end
end)

script.on_event(defines.events.on_gui_checked_state_changed, function(event)
  if event.element.valid and event.element.name == "aie_keep_busy" then
    local player = game.get_player(event.player_index)
    local shown = gui.displayed(player)
    local rec = shown and storage.engineers[shown]
    if gui.is_ours(player, event.element) and rec and rec.owner == player.index and util.owned_selected(player.index) == shown then
      bridge.set_keep_busy(player, event.element.state, shown)
    else
      gui.rebuild(player)
    end
  end
end)

-- The owner's model list in the chat window: the same handler as /ai model <name>, by the chosen row's name.
script.on_event(defines.events.on_gui_selection_state_changed, function(event)
  local player = game.get_player(event.player_index)
  if not (player and event.element.valid) then return end
  -- The provider list only changes which models the second one shows; the model list chooses (by name).
  if gui.provider_choice(player, event.element) then return end
  local picked = gui.engineer_choice(player, event.element)
  if picked then
    local ok, answer = roster.select(player, picked)
    if not ok then player.print(answer) end
    return
  end
  local name = gui.model_choice(player, event.element)
  if name then
    -- The window's model list acts on the engineer it displays: an own one, the one selected, from this mod's current window.
    local shown = gui.displayed(player)
    local rec = shown and storage.engineers[shown]
    if gui.is_ours(player, event.element) and rec and rec.owner == player.index and util.owned_selected(player.index) == shown then
      bridge.model_said(player, name, true, shown)
    else
      player.print({"ai-engineer-roster.stale-window"})
      gui.rebuild(player)
    end
  end
end)

script.on_event(defines.events.on_gui_confirmed, function(event)
  if event.element.valid and event.element.name == "aie_message" then
    local player = game.get_player(event.player_index)
    local shown, open = gui.displayed(player)
    local rec = shown and storage.engineers[shown]
    if open and shown ~= nil and rec and util.may_use(rec, player)
      and (rec.owner ~= player.index or util.owned_selected(player.index) == shown) and gui.is_ours(player, event.element) then
      local err = bridge.player_says(player, gui.take_input(player), shown)
      if err then player.print(err) end
    else
      player.print({"ai-engineer-roster.stale-window"})
      gui.rebuild(player)
    end
  end
end)

script.on_event(defines.events.on_player_joined_game, function(event)
  gui.refresh(game.get_player(event.player_index))
end)

-- The chat window fits the player's screen: fitted again when it or the GUI scale changes.
script.on_event({defines.events.on_player_display_resolution_changed, defines.events.on_player_display_scale_changed},
  function(event) gui.refit(game.get_player(event.player_index)) end)
script.on_event(defines.events.on_player_removed, function(event)
  gui.player_removed(event.player_index)
  marks.player_removed(event.player_index)
  bridge.player_removed(event.player_index)
  -- (Keep-busy's cached milestone off Nauvis, kept per engineer.)
  for _, id in ipairs(engineer.owned(event.player_index)) do autopilot.milestones.forget(id) end
end)

-- Buildings biters destroy (keep-busy puts turrets there), and the engineer dying.
local ATTACKED_TYPES = {"character", "mining-drill", "furnace", "assembling-machine", "electric-pole", "boiler", "generator",
  "offshore-pump", "lab", "inserter", "container", "transport-belt", "pipe", "ammo-turret"}
local died_filters = {}
for _, t in ipairs(ATTACKED_TYPES) do died_filters[#died_filters + 1] = {filter = "type", type = t} end

script.on_event(defines.events.on_entity_died, function(event)
  local entity = event.entity
  if event.force and entity.force and entity.force.is_enemy(event.force) then autopilot.attacked(entity); defense.note_attack(entity) end
  compat.removed(entity.unit_number) -- (a mod's helpers for it: Obsidiax's heater under our building)
  if entity.type ~= "character" then return end
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity == entity then
      local dropped = rec.job
      jobs.release(dropped)
      rec.job, rec.crafting, rec.died_on = nil, false, entity.surface.name
      local cause = event.cause and event.cause.valid and event.cause.name or nil
      corpse.died(rec, entity, cause)
      -- The job it was on ended with it, unfinished: said as a failure, so nobody takes it for done (a model told its owner "the nests
      -- are cleared" the moment after the engineer died on the way to them).
      if dropped and dropped.describe and not dropped.auto and not dropped.quiet then
        local left
        if dropped.kind == "clear" and dropped.all then
          local alive = 0
          for _, t in ipairs(dropped.all) do if t.valid then alive = alive + 1 end end
          left = alive .. " of " .. #dropped.all .. " nests and worms still stand"
        end
        util.emit(rec.id, "job_failed", {job = dropped.describe, reason = "The engineer died" .. (cause and (" (killed by " .. cause .. ")") or "") ..
          " at " .. serpent.line(util.pos(entity.position)) .. " and the job ended with it, unfinished: nothing it was doing is done" ..
          (left and (" (" .. left .. ")") or "") .. ". Do not report it as done."})
      end
      util.emit(rec.id, "engineer_died", {position = util.pos(entity.position), cause = cause,
        note = "Its inventory is in the corpse at that position. It respawns at the starting area and goes back for " ..
          "the corpse by itself when the way is safe; otherwise its owner decides (recover_corpse)."})
    end
  end
end, died_filters)
-- Biters hitting something of ours (the engineer, turrets, walls, buildings): defense.note_attack tells the app (at most every 30 s) and
-- remembers where. Filtered by the damaged entity's type, so only fights over our things reach the handler.
local damaged_filters = {{filter = "type", type = "wall"}, {filter = "damage-type", type = "impact"}}
for _, t in ipairs(ATTACKED_TYPES) do damaged_filters[#damaged_filters + 1] = {filter = "type", type = t} end
for _, t in ipairs({"car", "spider-vehicle"}) do damaged_filters[#damaged_filters + 1] = {filter = "type", type = t} end
script.on_event(defines.events.on_entity_damaged, function(event)
  local entity = event.entity
  if not (entity and entity.valid) then return end
  -- A vehicle the engineer drives hit one of its own things: remembered for repair (defense.lua).
  if event.damage_type and event.damage_type.name == "impact" then defense.vehicle_hit(entity, event) end
  -- Hostile: any force that is an enemy of the damaged thing's (the biters, a mod's natives), not just the one named `enemy`.
  local attacker = event.force or (event.cause and event.cause.valid and event.cause.force) or nil
  if attacker and entity.force and entity.force.is_enemy(attacker) then
    if entity.type == "character" then
      -- A corpse of its own within reach is taken before anything else (the evade reaction replaces the job that was walking to it).
      for _, id in ipairs(util.engineer_order()) do
        local rec = storage.engineers[id]
        if rec.entity == entity and rec.corpse then jobs.grab_corpse(rec) end
      end
      defense.engineer_hit(entity, event)
    elseif entity.type == "car" or entity.type == "spider-vehicle" then defense.ride_hit(entity, event)
    else defense.note_attack(entity) end
  elseif entity.type == "character" and storm.stormy(entity.surface) then
    local source = (event.source and event.source.valid and event.source) or (event.cause and event.cause.valid and event.cause) or nil
    if (source and source.type == "lightning") or (not source and event.damage_type and event.damage_type.name == "electric") then storm.struck(entity) end
  end
end, damaged_filters)
-- What a corpse gave back is put on at once: the best armor and guns, the grid filled.
jobs.corpse_grabbed = function(rec) defense.arm(rec, {surplus = true, quiet = true}) end
-- Turrets owned by the engineer stay loaded while it is idle (keep-busy on Nauvis does its own).
script.on_nth_tick(defense.UPKEEP_TICKS, function()
  defense.tick()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity and rec.entity.valid then storm.tick(rec, rec.entity) end
  end
end)
-- A building mined by a player or robot: a compat pack's helpers for it go at once (Obsidiax's heater under one
-- of our buildings, which would otherwise stop the next building on that spot getting Obsidiax's own).
-- A part of a goal's fluid line mined by a player or robot is the owner's choice: not put back (goals.part_removed).
-- (The engineer's own pickups aren't these events: it has no player.)
-- A player who puts a part of their own fluid line back where it was (same item, as planned, safe) restores it: it is bound to the
-- line and the removal they made is cleared (goals.part_rebuilt).
-- An agricultural tower's planting area is something a fluid line's final check keeps clear of: the revision it reads moves
-- when one is built, by a player, a robot, a script or a revive.
local function tower_built(event)
  local entity = event.entity
  if entity and entity.valid and entity.type == "agricultural-tower" then goals.bump(entity.surface.name) end
  goals.outlet_event(entity)
end
script.on_event(defines.events.on_built_entity, function(event)
  if event.entity and event.entity.valid then goals.part_rebuilt(event.entity, event.player_index) end
  tower_built(event)
end)
script.on_event({defines.events.on_robot_built_entity, defines.events.script_raised_built, defines.events.script_raised_revive}, tower_built)
script.on_event(defines.events.script_raised_destroy, function(event) goals.outlet_event(event.entity) end)
-- A pump or an underground end turned toward a tank changes what is connected to it.
script.on_event({defines.events.on_player_rotated_entity, defines.events.on_player_flipped_entity}, function(event) goals.outlet_event(event.entity) end)
script.on_event({defines.events.on_player_mined_entity, defines.events.on_robot_mined_entity}, function(event)
  compat.removed(event.entity.unit_number)
  goals.part_removed(event.entity)
  goals.outlet_event(event.entity)
  outpost.part_mined(event.entity)
end)
script.on_event(defines.events.on_post_entity_died, corpse.post_died, {{filter = "type", type = "character"}})

-- Milestones and setbacks for the engineer to keep its owner's spirits up about: research finished (told on
-- the AI's next turn, not waking it) and the owner dying.
script.on_event(defines.events.on_research_finished, function(event)
  -- by_script too: the engineer's hand-crafting completes trigger research by script (triggers.lua).
  local research = event.research
  -- What's makeable changed: the world's dynamic facts are stale and fuels are looked for again.
  world.stale(research.force)
  autopilot.milestones.research_changed(research.force) -- (keep-busy's requests and skips look again)
  farm.research_changed(research.force) -- (farms without a seed loop ask again)
  goals.research_changed(research.force) -- (blocked goals are planned again)
  storage.fuel_for = {}
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity and rec.entity.valid and rec.entity.force == research.force then
      util.emit(rec.id, "research_finished", {name = research.name})
    end
  end
end)

script.on_event(defines.events.on_research_reversed, function(event)
  world.stale(event.research.force)
  autopilot.milestones.research_changed(event.research.force)
  storage.fuel_for = {}
end)

-- A deleted or cleared surface's cached world facts go (its map is gone or new).
script.on_event({defines.events.on_surface_deleted, defines.events.on_surface_cleared}, function(event)
  world.forget_surface(event.surface_index)
  autopilot.milestones.forget_surface(event.surface_index)
  storage.fuel_for = {}
  storage.fuel_items = {} -- (by surface name, gone with the surface; the rest are worked out again)
end)

-- A force merged into another or reset: what it can make changed.
script.on_event(defines.events.on_forces_merged, function(event)
  world.stale(event.destination)
  storage.fuel_for = {}
end)
script.on_event(defines.events.on_force_reset, function(event)
  world.stale(event.force)
  storage.fuel_for = {}
end)

script.on_event(defines.events.on_player_died, function(event)
  -- (Told to each engineer the dead player owns.)
  for _, id in ipairs(engineer.owned(event.player_index)) do
    util.emit(id, "owner_died", {cause = event.cause and event.cause.valid and event.cause.name or nil})
  end
end)

-- A dead engineer comes back at the starting area once its owner is online. The tasks view is redrawn
-- too (the current job and goals change without the queue changing).
script.on_nth_tick(120, function()
  -- (Each engineer's view, for its owner and its guests, even with the owner offline.)
  for _, id in ipairs(engineer.ids()) do bridge.refresh_tasks(id) end
  engineer.respawn_dead(game.get_player)
end)
