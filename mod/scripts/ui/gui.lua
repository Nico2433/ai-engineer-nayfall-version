-- The chat panel: a small movable window with an engineer's conversation and an input.
-- Each player's window is their own (player.gui). An engineer has one conversation (storage.chat_log[engineer id]),
-- shared by its owner and every player the map settings let talk to it (guests, see guest_of), each line
-- with its speaker's name; nobody else ever sees it. Only the owner has its controls (autopilot, cost, new
-- chat, the tasks panel's buttons); whoever may use it has Stop. A window shows one engineer: a guest's (storage.chat_guest[player] = its id),
-- else the player's own first one.
local models = require("scripts.ui.gui_models")
local window = require("scripts.ui.gui_window")
local chat = require("scripts.ui.gui_chat")
local tasks = require("scripts.ui.gui_tasks")
local M = {}

-- The app's models for `owner` ({names, labels, providers = {{id, label, entries = {{name, label, model, model_label}}}},
-- active, pending}, or nil before the app published them); set by bridge.lua, which keeps them (gui can't require bridge).
M.models_of = function() return nil end -- (owner, engineer id)

M.provider_choice = models.provider_choice
M.open = window.open
M.rebuild = window.rebuild
M.rebuild_all = window.rebuild_all
M.revalidate = window.revalidate
M.engineer_choice = window.engineer_choice
M.displayed = window.displayed
M.is_ours = window.is_ours
M.who_text = window.who_text
M.refresh = window.refresh
M.toggle = window.toggle
M.retarget = window.retarget
M.shown_engineer = window.shown_engineer
M.show_models = models.show_models
M.model_choice = models.model_choice
M.guest_open = window.guest_open
M.viewers = window.viewers
M.log = chat.log
M.said = chat.said
M.show_here = chat.show_here
M.note = chat.note
M.hover = chat.hover
M.clicked = chat.clicked
M.tick = chat.tick
M.confirm_clear = chat.confirm_clear
M.cycle_size = window.cycle_size
M.toggle_follow = chat.toggle_follow
M.toggle_log_lines = chat.toggle_log_lines
M.refit = window.refit
M.migrate = window.migrate
M.player_removed = window.player_removed
M.toggle_view = tasks.toggle_view
M.showing_tasks = tasks.showing_tasks
M.show_tasks = tasks.show_tasks
M.clear = chat.clear
M.set_keep_busy = chat.set_keep_busy
M.status = chat.status
M.take_input = chat.take_input

models.init(M)
window.init(M)

return M
