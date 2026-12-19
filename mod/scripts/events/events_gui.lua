-- Window clicks, hover, selection, joining and leaving players (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
local bridge = require("scripts.net.bridge")
local autopilot = require("scripts.auto.autopilot")
local director = require("scripts.ui.director")
local tasks = require("scripts.job.tasks")
local tools = require("scripts.tool.tools")
local marks = require("scripts.crew.marks")
local roster = require("scripts.crew.roster")

script.on_event(defines.events.on_pre_player_left_game, function(event)
  director.player_left(game.get_player(event.player_index))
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
    -- (Anyone who may use the engineer may stop it.)
    if current() then bridge.player_says(player, "stop", shown) end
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
