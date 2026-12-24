-- The helper app talks to the mod over RCON with `/aie <json>`; players can't use that command.
-- Each app is paired with exactly one owner. Only that owner's messages reach it, unless the owner's
-- setup lets every player talk to the engineer (local models only); those messages carry the sender's name.
local util = require("scripts.core.util")
require("scripts.core.where")
require("scripts.crew.engineer")
require("scripts.tool.tools")
require("scripts.crew.memory")
require("scripts.net.catalog")
require("scripts.knowledge.world")
require("scripts.job.tasks")
require("scripts.job.jobs")
require("scripts.ui.gui")
require("scripts.auto.autopilot")
require("scripts.production.goals")
require("scripts.ui.tips")
require("scripts.compat.loader")
require("scripts.crew.marks")
require("scripts.crew.roster")
local link = require("scripts.net.bridge_app")
local models = require("scripts.net.bridge_models")
local chat = require("scripts.net.bridge_chat")
require("scripts.net.bridge_ops")
require("scripts.net.bridge_test_ops") -- (loaded now; its ops refuse to run outside a test world)
local M = {}
local ops = link.ops
local PROTOCOL = link.PROTOCOL
local owner_of, pairing_of = link.owner_of, link.pairing_of

M.push_message = chat.push_message
M.not_paired = chat.not_paired
M.toggle_window = chat.toggle_window
M.help = chat.help
M.player_says = chat.player_says
M.clear = chat.clear
M.clear_for = chat.clear_for
M.rename = chat.rename
M.tasks_view = chat.tasks_view
M.refresh_tasks = chat.refresh_tasks
M.keep_busy = chat.keep_busy
M.set_keep_busy = chat.set_keep_busy
M.owns_app = link.owns_app
M.player_removed = link.player_removed
M.pair = link.pair
M.unpair = link.unpair
M.choose_model = models.choose_model
M.pick_model = models.pick_model
M.model_said = models.model_said
M.migrate_models = models.migrate_models

-- What protocol 8 requires of a call before it does anything: the protocol, the pairing generation the app holds and, for an
-- engineer's own ops, an engineer of the app's owner. hello and pair (how an app finds out and pairs) and the test ops are free.
local ENGINEER_OPS = {poll = true, tool = true, world = true, tips = true, say = true, status = true, log = true, model = true}
local function admit(req, name)
  if name == "hello" or name == "pair" or name:sub(1, 5) == "test_" then return end
  if req.protocol ~= PROTOCOL then
    util.fail("Protocol mismatch: this mod speaks protocol " .. PROTOCOL .. ", the app sent " .. tostring(req.protocol) .. ". Update the older side.")
  end
  -- (Bound to the save too: a call made for another save that was loaded in the game since is stale, not for this world.)
  if req.session ~= storage.session then
    util.fail("Stale pairing: this call is for save " .. tostring(req.session) .. ", the game has " .. tostring(storage.session))
  end
  if name == "tools" then return end
  local owner = owner_of(req.app)
  if not owner then
    if name == "poll" then return end -- (paired = false: the app finds out it isn't paired)
    util.fail("Not paired")
  end
  local pairing = pairing_of(req.app)
  if tonumber(req.pairing) ~= pairing then
    util.fail("Stale pairing: this app's pairing is generation " .. pairing .. ", the call named " .. tostring(req.pairing))
  end
  if ENGINEER_OPS[name] then
    local id = tonumber(req.engineer)
    local rec = id and storage.engineers[id]
    if not (rec and rec.owner == owner) then util.fail("Not your engineer: " .. tostring(req.engineer)) end
    req._engineer = id
  end
end

function M.handle(req)
  local op = type(req) == "table" and ops[req.op]
  if not op then return {ok = false, error = "Unknown request"} end
  local ok, result = pcall(function()
    admit(req, req.op)
    return op(req)
  end)
  if not ok then
    -- (The app gets the message either way; a bug must also reach the game's log, or nothing says it was one.)
    util.unexpected("request " .. tostring(req.op) .. (req.name and " " .. tostring(req.name) or ""), result)
    local message = type(result) == "table" and result.message or tostring(result)
    return {ok = false, error = message}
  end
  result.ok = true
  return result
end

return M
