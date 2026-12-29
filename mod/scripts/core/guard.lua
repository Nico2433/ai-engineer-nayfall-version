-- THE place every event, command and remote function of ours is registered (`check` refuses another): an error nothing catches stops a
-- multiplayer game for everyone, so a bug in one costs a line in the log and one in the chat, and the game goes on.
--
-- Not guarded: `on_init` and `on_configuration_changed`. A save half set up or half migrated that went on would be saved over the good
-- one; an error there refuses the load and leaves the file as it was, to be opened with the version before. Nor `on_load`, which
-- writes nothing and has no game to tell.
local util = require("scripts.core.util")

local M = {}

-- (A function of its own so that a case can stand a player in: a headless game has none.)
function M.player(index) return index > 0 and game.get_player(index) or nil end -- (0: nobody's, an engineer a script made)

-- A line of ours as an error names it.
local LINE = "[%w_%-%./]+%.lua:%d+"

-- In the chat, once for each player and thing that broke: to every engineer's owner, and to `caller`, whose command it was. The thing
-- is the line of ours the error names, else `what`: a `what` may name an item or a place, another one each time. Only that is kept:
-- an error's text may hold a table's address, another one on each machine.
local function tell(what, id, err, caller)
  -- (From its message alone: a traceback's lines, after the first `|`, are the guard's own as often as not.)
  local key = util.words(err):match("^[^|\n]*"):match(LINE) or what
  local rec = id and storage.engineers[id]
  local shown = rec and (what .. " of " .. (rec.name or ("engineer #" .. id))) or what
  local to = {caller}
  for _, one in ipairs(util.engineer_order()) do to[#to + 1] = storage.engineers[one].owner end
  storage.told_broke = storage.told_broke or {}
  for _, index in ipairs(to) do
    local told = index and storage.told_broke[index]
    -- (0: an engineer without an owner, and the game raises on it: the others still hear.)
    local player = index and index > 0 and not (told and told[key]) and M.player(index)
    if player and player.connected then
      storage.told_broke[index] = told or {}
      storage.told_broke[index][key] = true
      player.print({"ai-engineer.broke", shown})
    end
  end
end

-- Set while work runs that one machine does and another doesn't (for the length of `call_local` alone).
local alone = false

-- Never from such work, nor from on_load, which has no game: `storage` would differ from the other machines'.
local function hear(what, id, err, caller)
  if alone or not game then return end
  local ok, failed = pcall(tell, what, id, err, caller)
  if not ok then util.log_fault("telling of " .. what, util.words(failed)) end
end
util.owners_hear = hear

-- (The traceback on the same line: the suites expect a fault by one line of the log.)
local function one_line(err) return (util.words(err):gsub("\n%s*", " | ")) end

local function broke(what, err, caller)
  if type(err) == "table" and err.not_read then return util.log_fault(what, err) end
  local words = one_line(err)
  if util.log_fault(what, words) then hear(what, nil, words, caller) end
end

local traceback = debug.traceback

-- `fn(...)`, its fault said as `what`'s; nothing is returned. (No closure is made: this runs many times a tick.)
local function call(what, fn, ...)
  local ok, err = xpcall(fn, traceback, ...)
  if not ok then broke(what, err) end
end
M.call = call

-- The same for work one machine does and another doesn't (warming after a load): said in the log only, whatever catches it inside,
-- since a write to `storage` there would be a desync.
function M.call_local(what, fn, ...)
  alone = true
  local ok, err = xpcall(fn, traceback, ...)
  alone = false
  if not ok then util.log_fault(what, one_line(err)) end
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
