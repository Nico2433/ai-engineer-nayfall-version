-- The window itself: opening, drawing (build), sizing, the log lines it shows and who is viewing which engineer.
local util = require("scripts.core.util")
local state = require("scripts.ui.gui_state")
local PANEL = state.PANEL
local LAYOUT = state.LAYOUT
local ROW_HEIGHT = state.ROW_HEIGHT
local BUTTON_WIDTH = state.BUTTON_WIDTH
local LIGHTS = state.LIGHTS
local SIZES = state.SIZES
local guest_of = state.guest_of
local allowed = state.allowed
local log_of = state.log_of
local guest_title = state.guest_title
local step_of = state.step_of
local flag = state.flag
local scroll_soon = state.scroll_soon
local cost_of = state.cost_of
local SIDE_WIDTH = state.SIDE_WIDTH
local FRAME_PAD = state.FRAME_PAD
local side_open = state.side_open
local fit = state.fit
local keep_on_screen = state.keep_on_screen
local field_of = state.field_of
local old_field_of = state.old_field_of
local models = require("scripts.ui.gui_models")
local PROVIDER_WIDTH = models.PROVIDER_WIDTH
local MODEL_MIN_WIDTH = models.MODEL_MIN_WIDTH
local fill_models = models.fill_models
local M = {}
local F -- (the gui facade: its hooks, models_of and picker_source, are read through it when called)
function M.init(facade) F = facade end

local build

-- The open panel, or nil. A panel saved open by an older mod version is rebuilt in place,
-- keeping its place on the screen and any message the player hadn't sent yet.
local function panel(player)
  local frame = player.gui.screen[PANEL]
  if frame and frame.tags.layout ~= LAYOUT then
    local location = frame.location
    local field = old_field_of(frame)
    local draft = field and field.text or ""
    frame.destroy()
    frame = build(player, location)
    if draft ~= "" then field_of(frame).text = draft end
  end
  -- A guest who may no longer talk to the engineer (settings changed, it's gone, the assignment was taken back) loses the window.
  if frame and frame.tags.guest and not allowed(player, frame.tags.guest) then
    frame.destroy()
    storage.chat_guest[player.index] = nil
    return nil
  end
  -- A window whose engineer is gone or no longer the one selected shows the one that is.
  if frame and frame.tags.shown ~= (guest_of(player) or util.owned_selected(player.index)) then
    local location = frame.location
    frame.destroy()
    frame = build(player, location)
  end
  return frame
end

-- The engineer whose chat a window shows: the guest's, else the player's own (first), nil when they have none.
local function shown(player, frame)
  return frame.tags.guest or util.owned_selected(player.index)
end

local SELF_COLOR, PLAYER_COLOR = "0.6,1,0.6", "1,0.85,0.5"
-- `viewer` sees their own lines as "You" and other players' by name. (Lines from before the chat was
-- shared: "You" is the owner.)
local function add_line(list, entry, width, viewer, id)
  -- Ignored by the mouse, so hovering the text counts as hovering the log (which holds the scrolling).
  -- Log lines (the app's terminal, the build order's notes) are small grey text without a name.
  local who, color = entry.who, entry.color
  local by = entry.by
  if not by and who == "You" then
    local rec = storage.engineers[id]
    by = rec and rec.owner
    local p = by and by > 0 and game.get_player(by) or nil
    who = p and p.name or "Owner"
  end
  if by then
    if by == viewer.index then who, color = "You", SELF_COLOR else color = PLAYER_COLOR end
  end
  local caption = entry.log and entry.text
    or {"", "[font=default-semibold][color=" .. color .. "]" .. who .. ":[/color][/font] ", entry.text}
  local line = list.add{type = "label", caption = caption, ignored_by_interaction = true}
  line.style.single_line = false
  line.style.maximal_width = width - 60
  -- Tight lines: a little more room above a chat message than between log lines.
  line.style.top_margin = entry.log and 0 or 2
  line.style.bottom_margin = 0
  if entry.log then
    line.style.font = "default-small"
    line.style.font_color = {0.55, 0.55, 0.55}
  elseif entry.progress then
    line.style.font_color = {0.7, 0.7, 0.7}
  end
end

local function size_button(button)
  button.style.minimal_width = 0
  button.style.width = BUTTON_WIDTH
  button.style.height = ROW_HEIGHT
  button.style.margin = 0
end

-- Fills the log from the stored conversation (without the app's log lines when the player hid them).
local function fill_log(player, log, width)
  local quiet = flag(player, "quiet")
  local id = guest_of(player) or util.owned_selected(player.index)
  if not id or (guest_of(player) and not allowed(player, id)) then return end
  for _, entry in ipairs(log_of(id)) do
    if not (quiet and entry.log) then add_line(log, entry, width, player, id) end
  end
end

-- A footer switch: a tool button shown pressed while on.
local function switch(parent, name, sprite, on, tooltip)
  local b = parent.add{type = "sprite-button", name = name, sprite = sprite, style = "tool_button", tooltip = tooltip}
  b.style.size = ROW_HEIGHT
  b.toggled = on
  return b
end

local function size_tooltip(player)
  local names = {}
  for i, s in ipairs(SIZES) do
    names[#names + 1] = i == step_of(player) and ("[font=default-bold]" .. s.name .. "[/font]") or s.name
  end
  return {"", "Window size: ", table.concat(names, " · "), "\nClick for bigger, right-click for smaller."}
end

build = function(player, location)
  local WIDTH, LOG = fit(player)
  -- A destroyed log never sends its leave event: start out not hovered.
  if storage.chat_hover then storage.chat_hover[player.index] = nil end
  local guest = guest_of(player)
  local frame = player.gui.screen.add{type = "frame", name = PANEL, direction = "vertical", tags = {layout = LAYOUT, guest = guest, shown = guest or util.owned_selected(player.index)}}
  local open_side = side_open(player)

  -- Everything in the title bar is centred on one line: light, title, grip, the autopilot box and buttons.
  local titlebar = frame.add{type = "flow", name = "titlebar", direction = "horizontal", style = "frame_header_flow"}
  titlebar.drag_target = frame
  titlebar.style.vertical_align = "center"
  local light = LIGHTS[(storage.chat_light or {})[player.index] or "idle"]
  -- (A sprite can't be a drag target.)
  local lamp = titlebar.add{type = "sprite", name = "light", sprite = light[1], tooltip = light[2], style = "status_image"}
  lamp.style.right_margin = 4
  local title = titlebar.add{type = "label", name = "title", caption = "AI Engineer", style = "frame_title"}
  if guest then title.caption, title.tooltip = guest_title(guest) end
  title.drag_target = frame
  title.style.margin = 0
  local grip = titlebar.add{type = "empty-widget", style = "draggable_space_header", tooltip = "Drag to move"}
  grip.drag_target = frame
  grip.style.height = 24
  grip.style.horizontally_stretchable = true
  -- The grip gives way first, so the smallest window still fits the close button.
  grip.style.minimal_width = 8
  -- Autopilot in a box of its own, set off from the grip and the buttons. (The owner's: a guest's window
  -- has no autopilot, cost, tasks, stop or new chat.)
  if not guest then
    local autopilot = titlebar.add{type = "frame", name = "autopilot", style = "inside_shallow_frame"}
    autopilot.style.padding = {0, 4}
    autopilot.style.height = 24
    autopilot.style.left_margin = 2
    autopilot.style.right_margin = 2
    autopilot.add{type = "checkbox", name = "aie_keep_busy", caption = "Autopilot",
      state = (storage.keep_busy or {})[util.owned_selected(player.index) or -1] == true,
      tooltip = "Between your requests, the engineer builds and grows a burner base by itself (iron, a coal loop, stone, copper, then more of each), keeps it fueled and crafts basic parts into a chest. Your requests always come first."}
    -- The model the app uses, and the one it's switching to (the owner's window only: guests never see either).
  end
  local cost = titlebar.add{type = "label", name = "cost", caption = guest and "" or cost_of(storage.status[util.owned_selected(player.index) or -1]),
    tooltip = "Estimated API cost for this save"}
  cost.drag_target = frame
  cost.style.font = "default-small"
  cost.style.font_color = {0.75, 0.75, 0.75}
  -- Free local models have no cost: hidden, it takes no room.
  cost.visible = cost.caption ~= ""
  titlebar.add{type = "sprite-button", name = "aie_size", sprite = "aie-size", style = "frame_action_button",
    mouse_button_filter = {"left", "right"}, tooltip = size_tooltip(player)}
  titlebar.add{type = "sprite-button", name = "aie_view", sprite = "aie-tasks", style = "frame_action_button",
    tooltip = "Tasks: what the engineer is doing, its queue and goals (click again to hide them)"}
  titlebar.add{type = "sprite-button", name = "aie_help", sprite = "utility/questionmark", style = "frame_action_button",
    tooltip = "Commands and settings (also /ai help)"}
  titlebar.add{type = "sprite-button", name = "aie_close", sprite = "utility/close", style = "frame_action_button",
    tooltip = "Close (reopen with /ai)"}

  -- The model the app uses, and the one it's switching to (the owner's window only: guests never see either): a row under the title bar, its
  -- model list taking the width the chat has, so the window is as wide as the body.
  if not guest then
    local row = frame.add{type = "flow", name = "models", direction = "horizontal"}
    row.style.horizontal_spacing = 8
    row.style.vertical_align = "center"
    row.style.horizontally_stretchable = true
    local providers = row.add{type = "drop-down", name = "aie_provider"}
    providers.style.width = PROVIDER_WIDTH
    providers.style.height = 24
    local list = row.add{type = "drop-down", name = "aie_model"}
    list.style.minimal_width = MODEL_MIN_WIDTH
    list.style.horizontally_stretchable = true
    list.style.height = 24
    local pending = row.add{type = "label", name = "model_pending"}
    pending.style.font = "default-small"
    pending.style.font_color = {1, 0.85, 0.5}
    fill_models(player, row)
  end

  -- The picker (owner · #n · name): which engineer this window talks to. By id (the tags), never by position; for an owner the
  -- create / remove / assign controls too. Shown when there is a choice or something to manage (roster.lua draws the data).
  local pick = F.picker_source and F.picker_source(player)
  if pick and (#pick.ids > 1 or pick.owner) then
    local row = frame.add{type = "flow", name = "engineers", direction = "horizontal"}
    row.style.horizontal_spacing = 4
    row.style.vertical_align = "center"
    row.style.horizontally_stretchable = true
    local list = row.add{type = "drop-down", name = "aie_engineer", items = pick.items, selected_index = pick.selected > 0 and pick.selected or nil,
      tags = {ids = pick.ids}, tooltip = {"ai-engineer-roster.picker-tooltip"}}
    list.style.horizontally_stretchable = true
    list.style.minimal_width = 120
    list.style.height = 24
    if pick.owner then
      local function small(name, caption, tooltip)
        local b = row.add{type = "button", name = name, caption = caption, tooltip = tooltip, style = "tool_button"}
        b.style.minimal_width = 0
        b.style.width = 24
        b.style.height = 24
        b.style.padding = 0
      end
      small("aie_create", "+", {"ai-engineer-roster.create-tooltip", pick.count, pick.cap})
      if not guest then
        small("aie_remove", "-", {"ai-engineer-roster.remove-tooltip"})
        local who = row.add{type = "textfield", name = "aie_who", tooltip = {"ai-engineer-roster.who-tooltip"}}
        who.style.width = 90
        who.style.height = 24
        local a = row.add{type = "button", name = "aie_assign", caption = {"ai-engineer-roster.assign-caption"}, tooltip = {"ai-engineer-roster.assign-tooltip"}}
        a.style.minimal_width = 0
        a.style.height = 24
        a.style.padding = {0, 4}
        local u = row.add{type = "button", name = "aie_unassign", caption = {"ai-engineer-roster.unassign-caption"}, tooltip = {"ai-engineer-roster.unassign-tooltip"}}
        u.style.minimal_width = 0
        u.style.height = 24
        u.style.padding = {0, 4}
      end
    end
  end

  -- The log and, under it, a footer bar with the input, inside one inset panel like the game's own windows.
  -- The chat (log and input) and, to its right, the tasks panel when it's open.
  local body = frame.add{type = "flow", name = "body", direction = "horizontal"}
  body.style.horizontal_spacing = 8
  local content = body.add{type = "frame", name = "content", direction = "vertical", style = "inside_shallow_frame"}
  content.style.width = WIDTH - FRAME_PAD
  local log = content.add{type = "scroll-pane", name = "log", style = "scroll_pane_in_shallow_frame",
    vertical_scroll_policy = "auto-and-reserve-space", horizontal_scroll_policy = "never"}
  log.style.height = LOG
  log.style.horizontally_stretchable = true
  log.style.padding = {4, 8}
  -- The pane's own spacing left a big gap between lines. (pcall: in case a game version doesn't allow it here.)
  pcall(function() log.style.vertical_spacing = 0 end)
  -- While the mouse is over the log, new lines don't scroll it for a while: the player may have scrolled up to read.
  log.raise_hover_events = true
  fill_log(player, log, WIDTH)
  scroll_soon(player)

  local footer = content.add{type = "frame", name = "input", direction = "horizontal", style = "subfooter_frame"}
  footer.style.horizontally_stretchable = true
  local row = footer.add{type = "flow", name = "row", direction = "horizontal"}
  row.style.horizontal_spacing = 8
  row.style.vertical_align = "center"
  row.style.horizontally_stretchable = true
  local field = row.add{type = "textfield", name = "aie_message", tooltip = "Enter to send. Type 'stop' to stop."}
  field.style.horizontally_stretchable = true
  field.style.minimal_width = 0
  field.style.maximal_width = 10000
  field.style.height = ROW_HEIGHT
  field.style.margin = 0
  size_button(row.add{type = "button", name = "aie_send", caption = "Send", style = "green_button",
    tooltip = "Send (or press Enter)"})
  if not guest then
    size_button(row.add{type = "button", name = "aie_stop", caption = "Stop", style = "red_button",
      tooltip = "Stop what the engineer is doing"})
  end
  -- Your messages and the engineer's replies always scroll to the bottom; the rest only while following.
  local switches = row.add{type = "flow", name = "switches", direction = "horizontal"}
  switches.style.horizontal_spacing = 0
  switches.style.left_margin = 4
  switch(switches, "aie_follow", "utility/track_button", flag(player, "follow"),
    "Follow: every new line scrolls to the bottom.\nOff: only your messages, the engineer's replies and other players' messages do, so you can scroll up and read.")
  switch(switches, "aie_log_lines", "aie-log-lines", not flag(player, "quiet"),
    "Show the engineer's log lines (tool calls, timings, build order notes).")
  -- New chat, away from the close button (a misclick there lost the conversation), and only on a second click.
  if not guest then
    local clear = row.add{type = "sprite-button", name = "aie_clear", sprite = "utility/trash", style = "tool_button",
      tooltip = "New chat: click twice. The engineer stops and forgets this conversation (later requests get cheaper); nothing in the game changes. Also /ai clear."}
    clear.style.size = ROW_HEIGHT
  end

  -- The tasks panel (filled by M.show_tasks), as tall as the chat beside it.
  local side = body.add{type = "frame", name = "side", direction = "vertical", style = "inside_shallow_frame"}
  side.style.width = SIDE_WIDTH - 8
  side.visible = open_side
  local tasks = side.add{type = "scroll-pane", name = "tasks", style = "scroll_pane_in_shallow_frame",
    vertical_scroll_policy = "auto-and-reserve-space", horizontal_scroll_policy = "never"}
  tasks.style.height = LOG + ROW_HEIGHT + 16
  tasks.style.horizontally_stretchable = true
  tasks.style.padding = {4, 8}

  -- A new window opens centred; one rebuilt in place stays where the player put it (on the screen).
  if location then
    frame.location = location
    keep_on_screen(player, frame)
  else
    frame.force_auto_center()
  end
  field.focus()
  return frame
end

-- Opens the window: the owner's (guest nil), or as a guest talking to `guest`'s engineer. A window open in
-- the other role is rebuilt in this one, so an owner's conversation and a guest's never share a window.
function M.open(player, guest)
  local was = guest_of(player)
  storage.chat_guest = storage.chat_guest or {}
  storage.chat_guest[player.index] = guest
  local frame = player.gui.screen[PANEL]
  if frame and (frame.tags.guest ~= guest or was ~= guest) then
    local location = frame.location
    frame.destroy()
    return build(player, location)
  end
  frame = panel(player)
  if frame then frame.bring_to_front(); return frame end
  return build(player)
end

-- The open window drawn again (the engineers list or the selection changed): its place and draft kept. A closed one stays closed.
function M.rebuild(player)
  local screen = player.gui and player.gui.screen
  if not (screen and screen[PANEL] and screen[PANEL].valid) then return end
  -- (The window's own checks first: a guest who may no longer use the engineer loses it instead of being drawn again.)
  local frame = panel(player)
  if not (frame and frame.valid) then return end
  local location = frame.location
  local field = old_field_of(frame)
  local draft = field and field.text or ""
  frame.destroy()
  frame = build(player, location)
  if draft ~= "" then field_of(frame).text = draft end
end

function M.rebuild_all()
  for _, p in pairs(game.players) do M.rebuild(p) end
end

-- The window's checks run now (an assignment ended, the blacklist or the setting changed): a guest who may no longer use the engineer
-- loses it.
function M.revalidate(player)
  if player.gui and player.gui.screen and player.gui.screen[PANEL] then panel(player) end
end

-- The engineer id picked in the window's list (by the ids its rows stood for when drawn), else nil.
function M.engineer_choice(player, element)
  if element.name ~= "aie_engineer" or element.get_mod() ~= "ai-engineer-nayfall" then return nil end
  local ids = element.tags and element.tags.ids
  local id = type(ids) == "table" and ids[element.selected_index] or nil
  return type(id) == "number" and id or nil
end

-- The engineer id the player's open window displays (what it was drawn for), and whether a window is open. A control acts on this
-- one, never on whatever is selected by the time of the click.
function M.displayed(player)
  local frame = player.gui and player.gui.screen and player.gui.screen[PANEL]
  if not (frame and frame.valid) then return nil, false end
  return frame.tags.shown, true
end

-- Whether `element` is a part of this mod's current window of `player` (a stale or foreign element is no click of ours).
function M.is_ours(player, element)
  if not (element and element.valid and element.get_mod() == "ai-engineer-nayfall") then return false end
  local frame = player.gui.screen[PANEL]
  if not (frame and frame.valid) then return false end
  local e = element
  while e and e.valid do
    if e == frame then return true end
    e = e.parent
  end
  return false
end

-- What is typed in the window's player field.
function M.who_text(player)
  local frame = player.gui.screen[PANEL]
  local row = frame and frame.valid and frame.engineers
  return row and row.aie_who and row.aie_who.text or ""
end

-- Rebuilds a panel saved open by an older mod version (call when a player joins).
function M.refresh(player)
  panel(player)
end

function M.toggle(player, guest)
  local frame = panel(player)
  if frame then frame.destroy() else M.open(player, guest) end
end

-- A guest's window now talks to engineer `id` (the nearest one they may talk to changed): it's rebuilt
-- with that engineer's chat.
function M.retarget(player, id)
  if guest_of(player) == nil or guest_of(player) == id then return end
  if player.gui.screen[PANEL] then M.open(player, id) else storage.chat_guest[player.index] = id end
end

-- The id of the engineer whose chat the player's window shows (or would show), nil when they have none.
function M.shown_engineer(player)
  return guest_of(player) or util.owned_selected(player.index)
end

-- Whether the player's guest window is open.
function M.guest_open(player)
  local frame = player.gui.screen[PANEL]
  return frame ~= nil and frame.valid and frame.tags.guest ~= nil
end

-- The players whose open window shows engineer `id`, with their windows: its owner's own and the guests'
-- the map settings still allow (panel drops the others). In player order, the same on every peer.
function M.viewers(id)
  local list = {}
  local rec = storage.engineers[id]
  for _, p in pairs(game.players) do
    local frame = p.gui.screen[PANEL] and panel(p)
    if frame and rec and shown(p, frame) == id and (frame.tags.guest or p.index == rec.owner) then
      list[#list + 1] = {player = p, frame = frame}
    end
  end
  return list
end

-- Sizes an open window for the player's size step and screen, in place (the draft, scroll and tasks stay),
-- and keeps it on the screen. The frame fits its children: the chat (its width minus FRAME_PAD) plus the
-- frame's padding, and the side panel (SIDE_WIDTH - 8) plus the 8 px spacing before it.
local function apply_size(player, frame)
  local width, height = fit(player)
  local content = frame.body.content
  content.style.width = width - FRAME_PAD
  content.log.style.height = height
  for _, line in pairs(content.log.children) do line.style.maximal_width = width - 60 end
  frame.body.side.tasks.style.height = height + ROW_HEIGHT + 16
  frame.titlebar.aie_size.tooltip = size_tooltip(player)
  keep_on_screen(player, frame)
end

-- The size button: the next size (delta 1) or the previous (-1), wrapping around.
function M.cycle_size(player, delta)
  storage.chat_step = storage.chat_step or {}
  storage.chat_step[player.index] = (step_of(player) - 1 + delta) % #SIZES + 1
  local frame = panel(player)
  if frame then apply_size(player, frame) end
end

-- The player's screen size or GUI scale changed: an open window is fitted again.
function M.refit(player)
  local frame = player and panel(player)
  if frame then apply_size(player, frame) end
end

-- Mod updates: the size steps of versions before Small/Medium/Large are dropped.
function M.migrate()
  storage.chat_size = nil
  -- 0.2.1's private guest logs: a shared engineer has one conversation now (storage.chat_log[owner]).
  storage.chat_guest_log = nil
  storage.last_speaker = nil -- (and its reply routing)
end

-- A player removed from the game: their chat window state goes too.
local PLAYER_KEYS = {"chat_step", "chat_follow", "chat_quiet", "chat_scroll", "chat_hover", "chat_light",
  "chat_view", "clear_armed", "chat_guest"}
function M.player_removed(index)
  for _, key in ipairs(PLAYER_KEYS) do
    if storage[key] then storage[key][index] = nil end
  end
  -- (Their engineers' conversations: kept per engineer, dropped with their owner.)
  for _, id in ipairs(util.engineer_ids(index)) do storage.chat_log[id] = nil end
end

M.panel = panel
M.shown = shown
M.add_line = add_line
M.size_button = size_button
M.fill_log = fill_log
M.switch = switch
M.size_tooltip = size_tooltip
M.apply_size = apply_size

return M
