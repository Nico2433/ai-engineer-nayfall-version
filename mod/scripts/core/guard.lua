-- THE place every event, command and remote function of ours is registered (`check` refuses another): an error nothing catches stops a
-- multiplayer game for everyone, so a bug in one costs a line in the log and one in the chat, and the game goes on.
--
-- Not guarded: `on_init` and `on_configuration_changed`. A save half set up or half migrated that went on would be saved over the good
-- one; an error there refuses the load and leaves the file as it was, to be opened with the version before. Nor `on_load`, which
-- writes nothing and has no game to tell.
local util = require("scripts.core.util")

local M = {}

-- (A function of its own so that a case can stand a player in: a headless game has none.)
function M.player(index) return game.get_player(index) end

-- In the chat, once for each player and thing that broke: to every engineer's owner, and to `caller`, whose command it was. Only
-- `what` is kept: an error's text may hold a table's address, another one on each machine.
local function tell(what, caller)
  local to = {caller}
  for _, id in ipairs(util.engineer_order()) do to[#to + 1] = storage.engineers[id].owner end
  storage.told_broke = storage.told_broke or {}
  for _, index in ipairs(to) do
    local told = storage.told_broke[index]
    local player = not (told and told[what]) and M.player(index)
    if player and player.connected then
      storage.told_broke[index] = told or {}
      storage.told_broke[index][what] = true
      player.print({"ai-engineer.broke", what})
    end
  end
end

-- (The traceback on the same line: the suites expect a fault by one line of the log.)
local function said(what, err) util.unexpected(what, (util.words(err):gsub("\n%s*", " | "))) end

local function broke(what, err, caller)
  said(what, err)
  local ok, failed = pcall(tell, what, caller)
  if not ok then said("telling of " .. what, failed) end
end

local traceback = debug.traceback

-- `fn(...)`, its fault said as `what`'s; nothing is returned. (No closure is made: this runs many times a tick.)
local function call(what, fn, ...)
  local ok, err = xpcall(fn, traceback, ...)
  if not ok then broke(what, err) end
end
M.call = call

-- The same for work one machine does and another doesn't (warming after a load): said in the log only, since a write to `storage`
-- there would be a desync.
function M.call_local(what, fn, ...)
  local ok, err = xpcall(fn, traceback, ...)
  if not ok then said(what, err) end
end

-- (The local, not `M.call`: what wraps the modules' functions to time them would put itself over every handler.)
local function wrap(what, fn) return function(event) return call(what, fn, event) end end

local NAMES = {}
for name, id in pairs(defines.events) do NAMES[id] = name end

local function name_of(event)
  if type(event) ~= "table" then return NAMES[event] or event end
  local out = {}
  for i, one in ipairs(event) do out[i] = name_of(one) end
  return table.concat(out, "/")
end

-- `script.on_event`, guarded.
function M.on(event, fn, filters)
  local guarded = wrap(name_of(event), fn)
  -- (The game refuses the argument itself, nil or not, with a list of events or an input of ours.)
  if filters then script.on_event(event, guarded, filters) else script.on_event(event, guarded) end
end

-- `commands.add_command`, guarded. One typed by a player is answered in the chat; one from the console (the app's) gets the reply
-- it can read.
function M.command(name, help, fn)
  commands.add_command(name, help, function(cmd)
    local ok, err = xpcall(fn, traceback, cmd)
    if ok then return end
    broke("/" .. name, err, cmd.player_index)
    if not cmd.player_index then rcon.print(helpers.table_to_json({ok = false, error = util.words(err):match("^[^\n]*")})) end
  end)
end

local function answered(what, ok, ...)
  if ok then return ... end
  broke(what, (...))
end

-- `remote.add_interface`, each function guarded (its caller gets nil from one that broke).
function M.interface(name, functions)
  local guarded = {}
  for key, fn in pairs(functions) do
    local what = name .. "." .. key
    guarded[key] = function(...) return answered(what, xpcall(fn, traceback, ...)) end
  end
  remote.add_interface(name, guarded)
end

M.on_load, M.on_init, M.on_configuration_changed = script.on_load, script.on_init, script.on_configuration_changed

return M
