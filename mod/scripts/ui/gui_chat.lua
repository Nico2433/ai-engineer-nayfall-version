-- The conversation: lines pushed into the log, hover and scroll, the status light, new-chat confirm, status and input.
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local state = require("scripts.ui.gui_state")
local names = require("scripts.core.names")
local PANEL = state.PANEL
local LAYOUT = state.LAYOUT
local LOG_LIMIT = state.LOG_LIMIT
local NOTE_MAX = state.NOTE_MAX
local ROW_HEIGHT = state.ROW_HEIGHT
local HOVER_HOLD = state.HOVER_HOLD
local ALERT_TICKS = state.ALERT_TICKS
local LIGHTS = state.LIGHTS
local log_of = state.log_of
local flag = state.flag
local set_flag = state.set_flag
local scroll_soon = state.scroll_soon
local cost_of = state.cost_of
local fit = state.fit
local field_of = state.field_of
local old_field_of = state.old_field_of
local window = require("scripts.ui.gui_window")
local panel = window.panel
local shown = window.shown
local add_line = window.add_line
local fill_log = window.fill_log
local M = {}

-- Adds a line to engineer `id`'s conversation and to every window showing it.
local function push(id, entry)
  local views = window.viewers(id) -- before the entry is stored, so a rebuilt panel doesn't show it twice
  local list = log_of(id)
  list[#list + 1] = entry
  while #list > LOG_LIMIT do table.remove(list, 1) end
  for _, v in ipairs(views) do
    local player, frame = v.player, v.frame
    if not (entry.log and flag(player, "chat_quiet")) then
      local log = frame.body.content.log
      add_line(log, entry, (fit(player)), player, id)
      while #log.children > LOG_LIMIT do log.children[1].destroy() end
      -- Log lines and progress notes arrive all the time: they scroll the log only while following, so the
      -- player can read back. Messages (anyone's, replies) always do.
      if not (entry.log or entry.progress) or flag(player, "chat_follow") then scroll_soon(player) end
    end
  end
end

-- A line in the conversation of engineer `id`, said by `who` (its own name, the app, the build order).
function M.log(id, who, text, progress)
  local rec = storage.engineers[id]
  push(id, {who = who, text = text, progress = progress or nil, color = rec and rec.name == who and util.chat_color(rec) or "0.6,0.85,1"})
end

-- A grey line in the engineer's own name, kept whether or not its owner is there to read it now. `asks`: it waits for what they
-- do, so with their window shut it goes to the game chat too, as its replies do.
function M.tell(rec, text, asks)
  M.log(rec.id, rec.name or "Engineer", text, true)
  local owner = asks and locate.owner_player(rec)
  if not (owner and owner.connected) then return end
  for _, v in ipairs(window.viewers(rec.id)) do if v.player.index == owner.index then return end end
  owner.print({"", "[color=" .. (util.chat_color(rec) or "1,1,1") .. "]", rec.name or {"ai-engineer.engineer"}, ":[/color] ", text})
end

-- `speaker` (its owner or a guest) said `text` to engineer `id`: a line of its shared conversation, by name.
function M.said(id, speaker, text)
  push(id, {who = speaker.name, by = speaker.index, text = text})
end

-- A line only for this player's open window (not stored, nobody else sees it): help or world for a guest.
-- False when the window isn't open.
function M.show_here(player, who, text)
  local frame = panel(player)
  if not frame then return false end
  add_line(frame.body.content.log, {who = who, text = text, color = "0.6,0.85,1"}, (fit(player)), player, shown(player, frame))
  scroll_soon(player)
  return true
end

-- A log line: what the app prints in its terminal, or a build order note, so viewers of a recording
-- can follow what's going on.
function M.note(id, text)
  if #text > NOTE_MAX then text = names.cut(text, NOTE_MAX - 3) .. "..." end
  push(id, {text = text, log = true})
end

-- Hovering the log holds its scrolling (from the tick the mouse came in, for HOVER_HOLD).
function M.hover(player, element, over)
  if element.name ~= "log" or element.get_mod() ~= "ai-engineer-nayfall" then return end
  storage.chat_hover = storage.chat_hover or {}
  storage.chat_hover[player.index] = over and game.tick or nil
end

-- A click on the input, Send or Stop means the player is done reading. (Other buttons, like the size,
-- the switches or the tasks panel's, leave the log where the player scrolled it.)
local DONE_READING = {aie_message = true, aie_send = true, aie_stop = true}
function M.clicked(player, element)
  if not DONE_READING[element.name] or element.get_mod() ~= "ai-engineer-nayfall" then return end
  if storage.chat_hover then storage.chat_hover[player.index] = nil end
  scroll_soon(player)
end

-- red: fighting, dead or the base attacked; yellow: the app's turn is running; green: a job or crafting;
-- blue: idle.
local function light_of(id)
  local rec = storage.engineers[id]
  local busy = (storage.status_busy or {})[id]
  if rec then
    if rec.shooting or not (rec.entity and rec.entity.valid) then return "alert" end
    local lost = rec.auto and rec.auto.lost_at
    if lost and game.tick - lost < ALERT_TICKS then return "alert" end
  end
  if busy == "thinking" then return "thinking" end
  if busy == "working" or (rec and (rec.job or rec.crafting)) then return "working" end
  return "idle"
end

-- Scrolls requested by scroll_soon, a tick later once the new lines have their height. A hovered log keeps
-- its request until the mouse leaves or the hold runs out. Every 15 ticks, the status lights.
function M.tick()
  if game.tick % 15 == 0 then
    storage.chat_light = storage.chat_light or {}
    for _, player in pairs(game.connected_players) do
      local frame = player.gui.screen[PANEL]
      if frame and frame.valid and frame.tags.layout == LAYOUT then
        -- (A guest's window shows the light of the engineer it talks to.)
        local light = light_of(shown(player, frame))
        if storage.chat_light[player.index] ~= light then
          storage.chat_light[player.index] = light
          frame.titlebar.light.sprite, frame.titlebar.light.tooltip = LIGHTS[light][1], LIGHTS[light][2]
        end
      end
    end
  end
  if not (storage.chat_scroll and next(storage.chat_scroll)) then return end
  for index, left in pairs(storage.chat_scroll) do
    local player = game.get_player(index)
    local frame = player and player.gui.screen[PANEL]
    local since = (storage.chat_hover or {})[index]
    if not (frame and frame.valid) then
      storage.chat_scroll[index] = nil
    elseif not (type(since) == "number" and game.tick - since < HOVER_HOLD) then -- older saves stored true
      if frame.tags.layout == LAYOUT then frame.body.content.log.scroll_to_bottom() end
      storage.chat_scroll[index] = left ~= true and left > 1 and left - 1 or nil
    end
  end
end

-- The new-chat button's first click arms it (red, for 3 seconds); returns true on the second click.
local CLEAR_ARMED = 180
function M.confirm_clear(player, id)
  storage.clear_armed = storage.clear_armed or {}
  local armed = storage.clear_armed[player.index]
  local frame = panel(player)
  local button = frame and frame.body.content.input.row.aie_clear
  -- (Armed for one engineer: a click after the selection moved only arms the new one.)
  if type(armed) == "table" and armed.id == id and game.tick - armed.tick <= CLEAR_ARMED then
    storage.clear_armed[player.index] = nil
    if button then button.style = "tool_button"; button.style.size = ROW_HEIGHT end
    return true
  end
  storage.clear_armed[player.index] = {tick = game.tick, id = id}
  if button then
    button.style = "tool_button_red"
    button.style.size = ROW_HEIGHT
    button.tooltip = {"ai-engineer-gui.clear-armed-tooltip"}
  end
  return false
end

-- The follow switch: every line scrolls the log, or only messages.
function M.toggle_follow(player)
  local on = not flag(player, "chat_follow")
  set_flag(player, "chat_follow", on)
  local frame = panel(player)
  if frame then frame.body.content.input.row.switches.aie_follow.toggled = on end
end

-- The log lines switch: shows or hides the app's log lines (they're still stored).
function M.toggle_log_lines(player)
  local quiet = not flag(player, "chat_quiet")
  set_flag(player, "chat_quiet", quiet)
  local frame = panel(player)
  if frame then
    frame.body.content.input.row.switches.aie_log_lines.toggled = not quiet
    local log = frame.body.content.log
    log.clear()
    fill_log(player, log, (fit(player)))
    -- The refilled log starts at the top: back to the newest lines.
    if storage.chat_hover then storage.chat_hover[player.index] = nil end
    scroll_soon(player)
  end
end

-- Empties engineer `id`'s conversation in every window showing it (its owner started a new chat).
function M.clear(id)
  local views = window.viewers(id)
  storage.chat_log[id] = {}
  for _, v in ipairs(views) do v.frame.body.content.log.clear() end
end

function M.set_keep_busy(player, on)
  local frame = panel(player)
  if frame and frame.titlebar.autopilot then frame.titlebar.autopilot.aie_keep_busy.state = on end
end

-- The app's status line for engineer `id`: its owner's window shows the cost part. `busy`: "thinking" or "working",
-- for the status light, which never reads the line.
function M.status(id, text, busy)
  storage.status[id] = text
  storage.status_busy = storage.status_busy or {}
  storage.status_busy[id] = busy
  local rec = storage.engineers[id]
  local player = locate.owner_player(rec)
  local frame = player and panel(player)
  if frame and not frame.tags.guest and shown(player, frame) == id then
    local cost = frame.titlebar.cost
    cost.caption = cost_of(text)
    cost.visible = cost.caption ~= ""
  end
end

-- Returns the text to send, or nil.
-- Reads the field before any rebuild (older panels kept it in `input` straight under the frame),
-- so text typed into an older panel isn't lost.
function M.take_input(player)
  local old = player.gui.screen[PANEL]
  local field = old and old_field_of(old)
  if not field then return nil end
  local text = field.text
  field.text = ""
  local frame = panel(player)
  if frame then field_of(frame).focus() end
  if storage.chat_hover then storage.chat_hover[player.index] = nil end
  scroll_soon(player)
  return text
end


return M
