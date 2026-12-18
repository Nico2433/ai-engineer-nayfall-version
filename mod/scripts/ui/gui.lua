-- The chat panel: a small movable window with an engineer's conversation and an input.
-- Each player's window is their own (player.gui). An engineer has one conversation (storage.chat_log[engineer id]),
-- shared by its owner and every player the map settings let talk to it (guests, see guest_of), each line
-- with its speaker's name; nobody else ever sees it. Only the owner has its controls (autopilot, cost, stop,
-- new chat, the tasks panel's buttons). A window shows one engineer: a guest's (storage.chat_guest[player] = its id),
-- else the player's own first one.
local util = require("scripts.core.util")
local M = {}
local PANEL = "aie_panel"
local LAYOUT = 16 -- bump when the element tree changes; panels from older versions are rebuilt
local LOG_LIMIT = 100
local NOTE_MAX = 300 -- characters of an app log line (tool calls carry their whole JSON input)
local ROW_HEIGHT = 28
local BUTTON_WIDTH = 72
-- Hovering the log holds its scrolling only this long: a mouse parked over the window while the player
-- types or plays never sends a leave event, and the log stopped following new lines.
local HOVER_HOLD = 600
local ALERT_TICKS = 1800 -- an attack on the base keeps the light red this long
-- The status light: entity status diodes, with what each means as its tooltip.
local LIGHTS = {
  alert = {"utility/status_not_working", "Under attack"},
  thinking = {"utility/status_yellow", "Thinking"},
  working = {"utility/status_working", "Working"},
  idle = {"utility/status_blue", "Idle"},
}
-- Window sizes, picked with the title bar's size button (click: next, right-click: previous) and kept per
-- player in storage.chat_step. `width` is the chat's, `log` the message list's height (Medium shows about
-- 15 chat lines). The window shrinks to fit a smaller screen (see fit).
local SIZES = {
  {name = "Small", width = 520, log = 220},
  {name = "Medium", width = 640, log = 340},
  {name = "Large", width = 820, log = 520},
}
local DEFAULT_STEP = 2
local MIN_WIDTH, MIN_LOG = 470, 120 -- the smallest still fits every title bar button
-- The window's height besides the log: title bar, footer and the frame's padding.
local CHROME = 110

-- A guest is a player without an engineer whom the map settings let talk to another player's engineer
-- (storage.chat_guest[player] = that engineer's id). A guest's window shows that engineer's shared
-- conversation and tasks, without the owner's controls.
local function guest_of(player)
  return (storage.chat_guest or {})[player.index]
end

-- Whether `player` may see engineer `id`'s chat: it exists and the map settings let them talk to it
-- (checked every time: admins change the settings mid-game).
local function allowed(player, id)
  local rec = storage.engineers[id]
  return rec ~= nil and util.may_use(rec, player)
end

-- An engineer's conversation, by its id.
local function log_of(id)
  storage.chat_log[id] = storage.chat_log[id] or {}
  return storage.chat_log[id]
end

-- The guest's title: the engineer's name, its owner in the tooltip.
local function guest_title(id)
  local rec = storage.engineers[id]
  local p = rec and rec.owner > 0 and game.get_player(rec.owner) or nil
  return rec and rec.name or "Engineer", p and (p.name .. "'s engineer. Its owner's controls stay with them.") or nil
end

local function step_of(player)
  local step = (storage.chat_step or {})[player.index] or DEFAULT_STEP
  return SIZES[step] and step or DEFAULT_STEP
end

-- Per-player switches of the chat footer: `follow` (every line scrolls the log) and `quiet` (the app's
-- log lines are hidden). Both off by default.
local function flag(player, key)
  return (storage["chat_" .. key] or {})[player.index] == true
end

local function set_flag(player, key, on)
  storage["chat_" .. key] = storage["chat_" .. key] or {}
  storage["chat_" .. key][player.index] = on or nil
end

-- New lines only get their height on the next layout, so scrolling to them waits a tick (see M.tick),
-- and scrolls again the tick after in case wrapped lines took another layout.
local function scroll_soon(player)
  storage.chat_scroll = storage.chat_scroll or {}
  storage.chat_scroll[player.index] = 2
end

-- The cost part of the app's status ("Thinking... · $0.12", "$0.12 spent"), or "".
local function cost_of(text)
  return (text or ""):match("%$[%d%.]+") or ""
end

-- The app's models for `owner` ({names, labels, providers = {{id, label, entries = {{name, label, model, model_label}}}},
-- active, pending}, or nil before the app published them); set by bridge.lua, which keeps them (gui can't require bridge).
M.models_of = function() return nil end -- (owner, engineer id)
-- (A row of their own under the title bar, as wide as the body: two drop-downs in the title bar made the window wider than the chat.)
local PROVIDER_WIDTH = 130
local MODEL_MIN_WIDTH = 150
local CAPTION_MAX = 44

-- A caption cut to fit its drop-down or label (the full text stays in the tooltip).
local function cut(text, max)
  text = tostring(text)
  return #text > max and text:sub(1, max - 3) .. "..." or text
end

-- Fills the model drop-down with the models of the provider at `provider_index` (names in the tags, so a choice is
-- read by name, never by a row that may have changed); the active one selected when it is among them.
local function fill_model_list(list, view, provider_index)
  local provider = view.providers[provider_index]
  local items, names = {}, {}
  for i, e in ipairs(provider and provider.entries or {}) do
    items[i], names[i] = cut(e.model_label, CAPTION_MAX), e.name
  end
  list.items = items
  list.tags = {names = names}
  -- (The active model when it is among them, else the first: never an empty selection.)
  list.selected_index = #names > 0 and 1 or 0
  for i, n in ipairs(names) do if n == view.active then list.selected_index = i end end
end

-- Fills the owner's two lists: the providers, then the models of the provider shown (the active model's, at first);
-- the model being switched to beside them, apart, by its label.
local function fill_models(player, row)
  local providers, list, pending = row.aie_provider, row.aie_model, row.model_pending
  if not (providers and list and pending) then return end
  -- (Of the engineer the window displays: its own model, else the default.)
  local view = M.models_of(player.index, row.parent.tags.shown)
  providers.visible = view ~= nil and #view.providers > 1
  list.visible = view ~= nil and #view.names > 0
  pending.visible = false
  row.visible = list.visible
  if not list.visible then return end
  local items, ids, shown = {}, {}, 1
  for i, p in ipairs(view.providers) do
    items[i], ids[i] = cut(p.label, 24), p.id
    for _, e in ipairs(p.entries) do if e.name == view.active then shown = i end end
  end
  providers.items = items
  providers.tags = {ids = ids}
  providers.selected_index = shown
  providers.tooltip = "Provider of the model: choose one, then a model."
  fill_model_list(list, view, shown)
  local active_label
  for i, n in ipairs(view.names) do if n == view.active then active_label = view.labels[i] end end
  list.tooltip = {"", "Model: ", active_label or "unknown", "\nChoose another to switch at the end of the current turn (also /ai model <provider> <model>)."}
  if view.pending and view.pending ~= view.active then
    local label = view.pending
    for i, n in ipairs(view.names) do if n == view.pending then label = view.labels[i] end end
    pending.caption = "-> " .. cut(label, CAPTION_MAX)
    pending.tooltip = "Switching to " .. label .. " once the engineer's current turn ends"
    pending.visible = true
  end
end

-- A provider picked in the owner's first list: the second shows that provider's models (nothing is chosen yet).
-- Returns whether the element was that list.
function M.provider_choice(player, element)
  if element.name ~= "aie_provider" or element.get_mod() ~= "ai-engineer-nayfall" then return false end
  local frame = player.gui.screen[PANEL]
  if not (frame and frame.valid and not frame.tags.guest) then return true end
  local view = M.models_of(player.index, frame.tags.shown)
  local list = frame.models.aie_model
  if view and list and element.selected_index > 0 then fill_model_list(list, {providers = view.providers, active = view.active}, element.selected_index) end
  return true
end

-- Whether the tasks panel (the queue and goals) is open beside the chat.
local SIDE_WIDTH = 330
-- The window frame's own left and right padding (8 each in the game's default frame style). The chat is sized to the chosen width minus this, and the
-- frame fits its children: a fixed frame width left an empty strip at the right, as the chat didn't stretch.
local FRAME_PAD = 16
local function side_open(player)
  return (storage.chat_view or {})[player.index] == "tasks"
end

-- The chat's width and the log's height for the player's size step, shrunk to fit their screen
-- (display_resolution is in pixels, GUI sizes in unscaled pixels).
local function fit(player)
  local size = SIZES[step_of(player)]
  local res, scale = player.display_resolution, player.display_scale
  local screen_w, screen_h = res.width / scale, res.height / scale
  local side = side_open(player) and SIDE_WIDTH or 0
  local width = math.max(MIN_WIDTH, math.min(size.width, math.floor(screen_w - 16 - side)))
  local log = math.max(MIN_LOG, math.min(size.log, math.floor(screen_h - CHROME - 40)))
  return width, log
end

-- Moves the window back onto the screen if its right or bottom edge is off it.
local function keep_on_screen(player, frame)
  local width, log = fit(player)
  width = width + (side_open(player) and SIDE_WIDTH or 0)
  local res, scale = player.display_resolution, player.display_scale
  local right = math.floor(res.width - (width + 8) * scale)
  -- The chat (log and footer) or the tasks panel beside it, whichever is taller, plus the title bar and padding.
  local footer = ROW_HEIGHT + 16
  local column = log + footer
  if side_open(player) then column = math.max(column, log + ROW_HEIGHT + 16) end -- tasks.style.height in build
  local tall = column + CHROME - footer
  local bottom = math.floor(res.height - tall * scale)
  local loc = frame.location
  if loc.x > right or loc.y > bottom then
    frame.location = {x = math.max(0, math.min(loc.x, right)), y = math.max(0, math.min(loc.y, bottom))}
  end
end

local function field_of(frame)
  return frame.body.content.input.row.aie_message
end

local build

-- The input field of a panel from this or an older layout (the input has moved over versions), or nil.
local function old_field_of(frame)
  local content = frame.body and frame.body.content or frame.content
  return frame.input and frame.input.aie_message
    or content and content.input and content.input.row and content.input.row.aie_message
end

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
  local pick = M.picker_source and M.picker_source(player)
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

-- The owner's window shows the app's models again (published, chosen or refused). Guests' windows have no list.
function M.show_models(owner)
  local player = owner > 0 and game.get_player(owner) or nil
  local frame = player and player.gui.screen[PANEL]
  if not (frame and frame.valid and frame.tags.layout == LAYOUT and not frame.tags.guest) then return end
  fill_models(player, frame.models)
end

-- The model name picked in the owner's list (by the name its row stood for when drawn), else nil: another
-- element, another mod's, a guest's window or nothing picked.
function M.model_choice(player, element)
  if element.name ~= "aie_model" or element.get_mod() ~= "ai-engineer-nayfall" then return nil end
  local frame = player.gui.screen[PANEL]
  if not (frame and frame.valid and not frame.tags.guest) then return nil end
  local names = element.tags and element.tags.names
  local name = type(names) == "table" and names[element.selected_index] or nil
  return type(name) == "string" and name or nil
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

-- Adds a line to engineer `id`'s conversation and to every window showing it.
local function push(id, entry)
  local views = M.viewers(id) -- before the entry is stored, so a rebuilt panel doesn't show it twice
  local list = log_of(id)
  list[#list + 1] = entry
  while #list > LOG_LIMIT do table.remove(list, 1) end
  for _, v in ipairs(views) do
    local player, frame = v.player, v.frame
    if not (entry.log and flag(player, "quiet")) then
      local log = frame.body.content.log
      add_line(log, entry, (fit(player)), player, id)
      while #log.children > LOG_LIMIT do log.children[1].destroy() end
      -- Log lines and progress notes arrive all the time: they scroll the log only while following, so the
      -- player can read back. Messages (anyone's, replies) always do.
      if not (entry.log or entry.progress) or flag(player, "follow") then scroll_soon(player) end
    end
  end
end

-- A line in the conversation of engineer `id`, said by `who` (its own name, the app, the build order).
function M.log(id, who, text, progress)
  push(id, {who = who, text = text, progress = progress or nil, color = "0.6,0.85,1"})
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
  if #text > NOTE_MAX then text = text:sub(1, NOTE_MAX - 3) .. "..." end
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
  local status = storage.status[id] or ""
  if rec then
    if rec.shooting or not (rec.entity and rec.entity.valid) then return "alert" end
    for _, a in ipairs(rec.auto and rec.auto.attacks or {}) do
      if game.tick - a.tick < ALERT_TICKS then return "alert" end
    end
  end
  if status:find("^Thinking") then return "thinking" end
  if status:find("^Working") or (rec and (rec.job or rec.crafting)) then return "working" end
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
    button.tooltip = "Click again to start a new chat"
  end
  return false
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

-- The follow switch: every line scrolls the log, or only messages.
function M.toggle_follow(player)
  local on = not flag(player, "follow")
  set_flag(player, "follow", on)
  local frame = panel(player)
  if frame then frame.body.content.input.row.switches.aie_follow.toggled = on end
end

-- The log lines switch: shows or hides the app's log lines (they're still stored).
function M.toggle_log_lines(player)
  local quiet = not flag(player, "quiet")
  set_flag(player, "quiet", quiet)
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

-- Opens or closes the tasks panel to the right of the chat; returns "tasks" when it's now open.
-- The window widens to the right, moving left if that would put it off the screen.
function M.toggle_view(player)
  storage.chat_view = storage.chat_view or {}
  local open = not side_open(player)
  storage.chat_view[player.index] = open and "tasks" or nil
  local frame = panel(player)
  if frame then
    frame.body.side.visible = open
    apply_size(player, frame)
  end
  return open and "tasks" or "chat"
end

function M.showing_tasks(player)
  return panel(player) ~= nil and side_open(player)
end

local STATUS_COLORS = {ACTIVE = "0.5,0.9,0.5", PAUSED = "0.6,0.6,0.6", PAUSED_BY_OWNER = "0.9,0.8,0.4", BLOCKED = "1,0.45,0.4", COMPLETE = "0.55,0.75,1",
  running = "0.5,0.9,0.5", queued = "0.75,0.75,0.75", done = "0.55,0.75,1", failed = "1,0.45,0.4", cancelled = "0.6,0.6,0.6"}

-- A section title with a line under it.
local function section(pane, caption, extra)
  local head = pane.add{type = "flow", direction = "horizontal"}
  head.style.vertical_align = "center"
  head.style.top_margin = 6
  head.add{type = "label", caption = caption, style = "caption_label"}
  if extra then extra(head) end
  local line = pane.add{type = "line", direction = "horizontal"}
  line.style.top_margin = 2
  line.style.bottom_margin = 2
  return head
end

local function spacer(parent)
  local s = parent.add{type = "empty-widget"}
  s.style.horizontally_stretchable = true
  return s
end

local function button(parent, sprite, tooltip, tags)
  local b = parent.add{type = "sprite-button", sprite = sprite, tooltip = tooltip, style = "tool_button", tags = tags}
  b.style.size = 24
  b.style.padding = 2
  return b
end

-- An item's icon and name ("[item=stone-brick] Stone brick"), or the name as written for anything else.
local function item_caption(name)
  if prototypes.item[name] then return {"", "[item=" .. name .. "] ", prototypes.item[name].localised_name} end
  if prototypes.fluid[name] then return {"", "[fluid=" .. name .. "] ", prototypes.fluid[name].localised_name} end
  return name
end

-- A card: a title line, a grey detail line under it, and buttons on the right.
local function card(pane, title, detail, tooltip)
  local row = pane.add{type = "flow", direction = "horizontal"}
  row.style.vertical_align = "center"
  row.style.horizontal_spacing = 4
  row.style.bottom_margin = 4
  local text = row.add{type = "flow", direction = "vertical"}
  text.style.vertical_spacing = 0
  text.style.horizontally_stretchable = true
  local t = text.add{type = "label", caption = title, tooltip = tooltip}
  t.style.single_line = false
  t.style.maximal_width = SIDE_WIDTH - 110
  if detail and detail ~= "" then
    local d = text.add{type = "label", caption = detail, tooltip = tooltip}
    d.style.single_line = false
    d.style.font = "default-small"
    d.style.font_color = {0.65, 0.65, 0.65}
    d.style.maximal_width = SIDE_WIDTH - 110
  end
  return row
end

local function status_tag(status)
  return "[color=" .. (STATUS_COLORS[status] or "0.8,0.8,0.8") .. "]" .. status:lower() .. "[/color]"
end

-- A goal's next step without the planner's "[available] " prefix.
local function step_text(text)
  return text and (text:gsub("^%[[%a_ ]+%]%s*", "")) or nil
end

-- Fills the tasks panel: `v` from bridge.tasks_view (now, paused, tasks, goals). A guest's (`readonly`) has
-- no buttons: the queue and goals are the owner's to change.
function M.show_tasks(player, v, readonly)
  local frame = panel(player)
  if not frame then return end
  local button = readonly and function() end or button
  local pane = frame.body.side.tasks
  pane.clear()

  section(pane, "Now")
  card(pane, v.now and ("[img=utility/status_working] " .. v.now) or "[img=utility/status_blue] Idle")

  section(pane, "Queue" .. (v.paused and "  [color=0.6,0.6,0.6](paused)[/color]" or ""), function(head)
    spacer(head)
    if v.paused then button(head, "utility/play", "Resume the queue", {aie_queue = "resume"})
    else button(head, "utility/pause", "Pause the queue", {aie_queue = "pause"}) end
    button(head, "utility/trash", "Cancel every queued task", {aie_queue = "clear"})
  end)
  local open, done = 0, {}
  for _, t in ipairs(v.tasks or {}) do
    if t.status == "queued" or t.status == "running" then
      open = open + 1
      local row = card(pane, (t.status == "running" and "[img=utility/status_working] " or "") .. t.title,
        status_tag(t.status) .. (t.by == "owner" and "" or " · queued by the AI") .. " · " .. t.tool, t.tool)
      if t.status == "queued" then
        button(row, "utility/speed_up", "Do it next", {aie_task = t.id, act = "now"})
        button(row, "utility/collapse", "Move up", {aie_task = t.id, act = "up"})
        button(row, "utility/down_arrow", "Move down", {aie_task = t.id, act = "down"})
      end
      button(row, "utility/close", "Cancel", {aie_task = t.id, act = "cancel"})
    else
      done[#done + 1] = t
    end
  end
  if open == 0 then card(pane, "[color=0.6,0.6,0.6]Nothing queued.[/color]", "Ask the engineer for a list of work and it queues it here.") end
  for i = #done, math.max(1, #done - 4), -1 do
    local t = done[i]
    card(pane, "[color=0.65,0.65,0.65]" .. t.title .. "[/color]", status_tag(t.status) .. (t.reason and (" · " .. t.reason) or ""))
  end

  if v.goals and #v.goals > 0 then
    section(pane, "Goals")
    for _, g in ipairs(v.goals) do
      local detail = status_tag(g.status) .. " · " .. (g.per_second or g.target_per_second) .. "/s" ..
        (g.measured_per_second and (" · measured " .. g.measured_per_second .. "/s") or "") .. (g.fed and g.fed:find("^by hand") and " · fed by hand" or "") ..
        (g.next and (" · next: " .. step_text(g.next)) or "") .. (g.status == "BLOCKED" and g.reason and (" · " .. g.reason) or "")
      local row = card(pane, item_caption(g.item), detail, g.verified or g.reason)
      if g.status == "PAUSED" or g.status == "PAUSED_BY_OWNER" then button(row, "utility/play", "Resume this goal", {aie_goal = g.id, act = "resume"})
      elseif g.status == "ACTIVE" or g.status == "COMPLETE" then button(row, "utility/pause", "Pause this goal", {aie_goal = g.id, act = "pause"}) end
      button(row, "utility/close", "Cancel this goal", {aie_goal = g.id, act = "cancel"})
    end
  end
end

-- Empties engineer `id`'s conversation in every window showing it (its owner started a new chat).
function M.clear(id)
  local views = M.viewers(id)
  storage.chat_log[id] = {}
  for _, v in ipairs(views) do v.frame.body.content.log.clear() end
end

function M.set_keep_busy(player, on)
  local frame = panel(player)
  if frame and frame.titlebar.autopilot then frame.titlebar.autopilot.aie_keep_busy.state = on end
end

-- The app's status line for engineer `id`: its owner's window shows the cost part.
function M.status(id, text)
  storage.status[id] = text
  local rec = storage.engineers[id]
  local player = rec and rec.owner > 0 and game.get_player(rec.owner) or nil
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
