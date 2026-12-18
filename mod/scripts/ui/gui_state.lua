-- Window state shared by the gui parts: constants, per-player flags and sizes, guest lookups, the window's fit to the screen.
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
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
  alert = {"utility/status_not_working", {"ai-engineer-gui.light-alert"}},
  thinking = {"utility/status_yellow", {"ai-engineer-gui.light-thinking"}},
  working = {"utility/status_working", {"ai-engineer-gui.light-working"}},
  idle = {"utility/status_blue", {"ai-engineer-gui.light-idle"}},
}
-- Window sizes, picked with the title bar's size button (click: next, right-click: previous) and kept per
-- player in storage.chat_step. `width` is the chat's, `log` the message list's height (Medium shows about
-- 15 chat lines). The window shrinks to fit a smaller screen (see fit).
local SIZES = {
  {name = {"ai-engineer-gui.size-small"}, width = 520, log = 220},
  {name = {"ai-engineer-gui.size-medium"}, width = 640, log = 340},
  {name = {"ai-engineer-gui.size-large"}, width = 820, log = 520},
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
  local p = locate.owner_player(rec)
  return rec and rec.name or {"ai-engineer-gui.engineer"}, p and {"ai-engineer-gui.guest-tooltip", p.name} or nil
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

-- The input field of a panel from this or an older layout (the input has moved over versions), or nil.
local function old_field_of(frame)
  local content = frame.body and frame.body.content or frame.content
  return frame.input and frame.input.aie_message
    or content and content.input and content.input.row and content.input.row.aie_message
end

M.PANEL = PANEL
M.LAYOUT = LAYOUT
M.LOG_LIMIT = LOG_LIMIT
M.NOTE_MAX = NOTE_MAX
M.ROW_HEIGHT = ROW_HEIGHT
M.BUTTON_WIDTH = BUTTON_WIDTH
M.HOVER_HOLD = HOVER_HOLD
M.ALERT_TICKS = ALERT_TICKS
M.LIGHTS = LIGHTS
M.SIZES = SIZES
M.DEFAULT_STEP = DEFAULT_STEP
M.MIN_WIDTH = MIN_WIDTH
M.MIN_LOG = MIN_LOG
M.CHROME = CHROME
M.guest_of = guest_of
M.allowed = allowed
M.log_of = log_of
M.guest_title = guest_title
M.step_of = step_of
M.flag = flag
M.set_flag = set_flag
M.scroll_soon = scroll_soon
M.cost_of = cost_of
M.SIDE_WIDTH = SIDE_WIDTH
M.FRAME_PAD = FRAME_PAD
M.side_open = side_open
M.fit = fit
M.keep_on_screen = keep_on_screen
M.field_of = field_of
M.old_field_of = old_field_of

return M
