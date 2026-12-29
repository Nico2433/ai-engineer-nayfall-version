-- What players say and see: /ai text, help, new chat, rename, the tasks view and keep-busy.
local util = require("scripts.core.util")
local names = require("scripts.core.names")
local locate = require("scripts.core.where")
local engineer = require("scripts.crew.engineer")
local world = require("scripts.knowledge.world")
local tasks = require("scripts.job.tasks")
local jobs = require("scripts.job.jobs")
local crafts = require("scripts.crew.crafts")
local gui = require("scripts.ui.gui")
local autopilot = require("scripts.auto.autopilot")
local goals = require("scripts.production.goals")
local marks = require("scripts.crew.marks")
local roster = require("scripts.crew.roster")
local memory = require("scripts.crew.memory")
local link = require("scripts.net.bridge_app")
local ai_turn = link.ai_turn
local models = require("scripts.net.bridge_models")
local stopped = require("scripts.crew.stopped")
local deaths = require("scripts.crew.deaths")
local M = {}

local MAX_MESSAGE = 2000

-- A message, the Autopilot switched on: what `stop` and `stop crafting` held may go on.
local function let_go(rec) stopped.let_go(rec); crafts.resume(rec) end

-- Queues a message event of engineer `id` and marks it with its speaker's player index (0: the owner), kept on the queued event and not sent
-- to the app: the poll that hands it over binds the requester (access.bind_speaker).
local function emit_message(id, data, speaker)
  local rec = storage.engineers[id]
  if rec then let_go(rec) end -- (a new request: what `stop` and `stop crafting` held may go on)
  util.emit(id, "message", data)
  storage.events[#storage.events].speaker = speaker and speaker.index or 0
end

-- Messages for engineer `id`'s app, kept in the same sequence as events.
-- (Its [gps] links as plain (x,y) and the speaker's recent map pings appended, marks.lua; then its own links
-- are kept as pings, for this engineer only: the message was sent to it, not to the game.) Without a `speaker`
-- the engineer's owner is speaking (the test stand-in).
function M.push_message(id, text, speaker)
  local rec = storage.engineers[id]
  emit_message(id, {text = marks.annotate(id, speaker and speaker.index or (rec and rec.owner), text,
    speaker and speaker.surface and speaker.surface.name)}, speaker)
  if speaker then marks.record(speaker, text, id) end
end

local STOP_FOLLOWING = {"stop follow", "don't follow", "dont follow", "quit follow", "no more follow", "stay here",
  "stay there", "stay put", "wait here", "wait there", "stand still", "stop moving", "stop walking"}
local function stops_following(lower)
  for _, phrase in ipairs(STOP_FOLLOWING) do
    if lower:find(phrase, 1, true) then return true end
  end
  return false
end


local function engineer_name(id)
  return (storage.engineers[id] or {}).name or "Engineer"
end

-- What a player says to engineer `id`, also in the game chat (like its replies, ops.say): the speaker and every
-- connected player allowed to use it see "speaker → engineer: text" in the speaker's chat color.
local function echo(player, id, text)
  local c = player.chat_color or player.color or {r = 1, g = 1, b = 1}
  local line = {"ai-engineer-chat.said", string.format("%.2f,%.2f,%.2f", c.r or c[1] or 1, c.g or c[2] or 1, c.b or c[3] or 1),
    player.name, engineer_name(id), text}
  player.print(line)
  for _, p in pairs(game.connected_players) do
    if p.index ~= player.index and util.may_use(storage.engineers[id], p) then p.print(line) end
  end
end

-- Why a player without an engineer can't talk to one: another player's engineer on their surface that
-- only takes its owner's requests (the nearest, by its owner's name), else the pairing hint.
function M.not_paired(player)
  local best, best_d
  for _, id in ipairs(engineer.ids()) do
    local rec = storage.engineers[id]
    if rec.owner ~= player.index and rec.entity and rec.entity.valid and rec.entity.surface == player.surface then
      local d = util.distance(rec.entity.position, player.position)
      if not best_d or d < best_d then best, best_d = rec, d end
    end
  end
  if not best then return {"ai-engineer.not-paired"} end
  local p = locate.owner_player(best)
  return {"ai-engineer.owner-only", p and p.name or best.name or "Engineer"}
end

-- The shortcut and its key (not `/ai` alone, which says how to talk): the owner's window, else a guest window for the nearest engineer
-- the map settings let this player talk to (only their own exchanges with it), else why not.
function M.toggle_window(player)
  local sel, own = roster.selected(player)
  if sel then gui.toggle(player, (not own) and sel or nil)
  elseif util.owns_app(player.index) then gui.toggle(player)
  else player.print(M.not_paired(player)) end
end

-- `/ai help` (also the window's ? button): every command, and what the map settings allow right now.
function M.help(player)
  local s = settings.global
  local help = {"ai-engineer.help", {"string-mod-setting.ai-engineer-access-" .. s["ai-engineer-access"].value},
    s["ai-engineer-allow-cheats"].value and {"ai-engineer.on"} or {"ai-engineer.off"},
    s["ai-engineer-respect-pollution"].value and {"ai-engineer.on"} or {"ai-engineer.off"},
    s["ai-engineer-use-force-production"].value and {"ai-engineer.on"} or {"ai-engineer.off"}, tostring(roster.cap())}
  -- In the chat window when it's open (it stays readable there), else in the game's chat.
  local mine = util.owned_selected(player.index)
  if mine and gui.shown_engineer(player) == mine then gui.log(mine, "AI Engineer", help) -- (not behind a guest window)
  elseif not gui.show_here(player, "AI Engineer", help) then player.print(help) end
end

-- Stop means stop: the job and what waits for it, the queue (also between two tasks), the goals and the autopilot. Anyone who may use the engineer
-- may stop it (owner's decision, 2026-12-19: a friend can halt it when it does harm); the owner is told when it wasn't them.
local function stop_all(id, player, how)
  local rec = storage.engineers[id] -- (also one waiting to respawn: nothing of this may start when it is back)
  if rec then jobs.stop(rec, "player"); rec.remind = nil; goals.pause_all(rec); crafts.stop(rec) end -- (the hand-crafting queue too, like the stop tool)
  tasks.act(id, "pause")
  if rec and not (rec.entity and rec.entity.valid) then tasks.stopped_while_dead(id) end
  if M.keep_busy(id) then M.switch_busy(id, false) end
  gui.said(id, player, "stop")
  local cut = rec and jobs.cut_turrets(rec)
  if cut then gui.log(id, "AI Engineer", {"ai-engineer-chat.turrets-left", cut.n, "[gps=" .. cut.at.x .. "," .. cut.at.y .. "," .. cut.surface .. "]"}) end
  util.emit(id, "stop", {by = player.name, how = how}) -- (the app logs it)
  local owned = storage.engineers[id]
  if owned.owner ~= player.index then memory.told(owned, player.name, "stopped me: my job, queue, goals and autopilot are paused") end
end

-- `supply [gps]` / `supply off`: points the engineer's pending order at a chest (jobs.direct_supply checks the player may use it).
-- Returns the usage message when the chest isn't a valid ping.
local function supply_order(id, player, text, lower_text)
  local x, y, surface
  if not lower_text:match("^supply%s+off$") then
    local inner = text:match("^%S+%s+%[[Gg][Pp][Ss]=([^%]]+)%]$")
    if inner then x, y, surface = marks.parse(inner) end
    if not x or math.abs(x) > 1000000 or math.abs(y) > 1000000 then return {"ai-engineer-chat.supply-usage"} end
  end
  local line = jobs.direct_supply(storage.engineers[id], player, x, y, surface or player.surface.name)
  if not gui.show_here(player, "AI Engineer", line) then player.print(line) end
  return nil
end

-- Called from /ai and the chat panel; returns an error message for the player, or nil. `button`: it is the Stop button.
function M.player_says(player, text, target, button)
  text = (text or ""):match("^%s*(.-)%s*$")
  if text == "" then return nil end
  if text:lower() == "help" then M.help(player); return nil end
  if text:lower() == "world" then
    -- What this world offers (any mods), from where the engineer is (or the player, without one yet).
    local mine = util.owned_selected(player.index)
    local rec = engineer.get(mine)
    local at = rec and rec.entity and rec.entity.valid and rec.entity or player
    -- (Around the engineer's home, as the world op: the autopilot's search center.)
    local center = rec and rec.entity == at and autopilot.search_center(rec) or at.position
    local p, status = world.get(player.force, at.surface, center, mine)
    local summary = world.brief(p) .. "\n" .. status
    if mine and gui.shown_engineer(player) == mine then gui.log(mine, "AI Engineer", summary)
    elseif not gui.show_here(player, "AI Engineer", summary) then player.print(summary) end
    return nil
  end
  -- Choosing the app's model: the owner's alone, never a message to anyone's engineer (a guest is refused).
  local lower_text = text:lower()
  if lower_text == "model" or lower_text:match("^model%s") then
    models.model_said(player, text:sub(6))
    return nil
  end
  -- The roster's commands (list, select, create, remove, assign, unassign): the same handlers as the window's buttons.
  local lines = roster.command(player, text)
  if lines then
    for _, line in ipairs(lines) do
      if not gui.show_here(player, "AI Engineer", line) then player.print(line) end
    end
    return nil
  end
  if #text > MAX_MESSAGE then return {"ai-engineer-chat.message-long", tostring(MAX_MESSAGE)} end
  -- Who it is for: the engineer the player selected (checked now: the settings, the blacklist and assignments change), their own
  -- first one, else the nearest they may talk to. `own`: it is theirs; clear, autopilot, its name and the model stay its owner's.
  local sel, own = roster.selected(player)
  if target then
    -- From a window: for the engineer it displays, never redirected. One the player may not use (any more) gets nothing.
    local rec = storage.engineers[target]
    if not (rec and util.may_use(rec, player)) then return {"ai-engineer-roster.stale-window"} end
    sel, own = target, rec.owner == player.index
  end
  local mine = own and sel or nil
  local supply = lower_text == "supply" or lower_text:match("^supply%s+off$") or lower_text:match("^supply%s+%[gps=")
  -- Stop and supply act the same for the engineer's owner and for a guest allowed to use it.
  if sel then
    if lower_text == "stop" then stop_all(sel, player, button and "button" or "chat") return nil end
    if supply then return supply_order(sel, player, text, lower_text) end
  end
  if sel and not own then
    local lower_word = lower_text
    if lower_word == "clear" or lower_word == "autopilot" or lower_word == "busy" or lower_word == "keep busy"
      or text:match("^[Nn][Aa][Mm][Ee]%s") then
      return {"ai-engineer-roster.owner-only-do", (util.find_player(storage.engineers[sel].owner) or {name = "its owner"}).name, roster.label(storage.engineers[sel])}
    end
    local id = sel
    local name = engineer_name(id)
    -- A line of the engineer's shared chat, by name, in the windows of everyone allowed to use it (its
    -- replies too, see ops.say); in game chat when this player's window is closed.
    gui.retarget(player, id)
    gui.said(id, player, text)
    echo(player, id, text)
    if not gui.guest_open(player) then player.print({"", "[" .. name .. "] ", {"ai-engineer-chat.got-it", text}}) end
    emit_message(id, {text = marks.annotate(id, player.index, text, player.surface.name), from = player.name}, player)
    marks.record(player, text, id)
    return nil
  end
  -- (An owner whose app is paired but who has no engineer has nobody to talk to.)
  if not mine then return M.not_paired(player) end
  local lower = text:lower()
  if lower == "autopilot" or lower == "busy" or lower == "keep busy" then
    M.set_keep_busy(player, not M.keep_busy(mine))
    return nil
  end
  if text:lower() == "clear" then
    M.clear(player)
    return nil
  end
  local new_name = text:match("^[Nn][Aa][Mm][Ee]%s+(.+)$")
  if new_name then return M.rename(player, new_name) end
  -- "stop following me", "stay here": small models often just say they stopped, so stop following here.
  local rec = engineer.get(mine)
  if rec and stops_following(text:lower()) then jobs.drop_where(rec, function(job) return job.kind == "follow" end) end
  ai_turn(mine)
  gui.said(mine, player, text)
  echo(player, mine, text)
  M.push_message(mine, text, player)
  return nil
end

-- New chat: stops the engineer and has the app start a fresh Claude conversation. Every request
-- resends the whole conversation, so a short one is cheaper. The game itself is untouched.
function M.clear(player, id)
  id = id or util.owned_selected(player.index)
  local owned = id and storage.engineers[id]
  if not (owned and owned.owner == player.index) then return end -- (owners only, rechecked here, right before it changes)
  -- (On the record: a dead engineer has a reminder and an order waiting for its drills too.)
  -- (With nothing lying there is nothing for it to hold.)
  jobs.stop(owned, (deaths.any(owned) or not (owned.entity and owned.entity.valid)) and "chat" or nil); owned.remind = nil
  -- (Counted: the app sees a clear in the poll even when the event is lost.)
  owned.chat_gen = (owned.chat_gen or 0) + 1
  gui.clear(id)
  gui.log(id, "AI Engineer", {"ai-engineer-chat.new-chat"})
  util.emit(id, "reset", {})
end

-- The window's new-chat button, bound to the engineer it displays: the owner's, rechecked in M.clear.
function M.clear_for(player, id)
  M.clear(player, id)
end

-- `/ai name <name>`: the owner names their engineer. Brackets are dropped so the name can't carry rich text
-- into labels and chat. The app tells the AI its new name on its next turn (poll returns it).
local MAX_NAME = 30
function M.rename(player, name)
  local rec = engineer.rec(util.owned_selected(player.index))
  if not rec then return {"ai-engineer-chat.rename-none"} end
  name = names.clean(name)
  if name == "" then return {"ai-engineer-chat.rename-empty"} end
  if #name > MAX_NAME then return {"ai-engineer-chat.rename-long", tostring(MAX_NAME)} end
  rec.name = name
  engineer.decorate(rec)
  gui.log(rec.id, name, {"ai-engineer-chat.rename-done", name})
  gui.rebuild_all() -- (every picker lists its name)
  return nil
end

-- What the chat window's tasks view shows: the current job, the queue and the goals.
function M.tasks_view(id)
  local rec = engineer.get(id)
  local now = rec and jobs.describe(rec)
  local q = tasks.list(id)
  local gs = {}
  for _, goal in ipairs(goals.list(id)) do
    if goal.status ~= "CANCELLED" then gs[#gs + 1] = goals.describe(goal, nil, rec) end
  end
  return {now = now and now.doing or (rec and rec.crafting and "crafting") or nil, paused = q.paused, tasks = q.tasks, goals = gs}
end

-- Redraws the tasks view of engineer `id` wherever it's showing: its owner's window, and read-only in
-- the windows of guests the map settings let use it (gui.viewers).
function M.refresh_tasks(id)
  local view
  local owner = engineer.owner_of(id)
  for _, v in ipairs(gui.viewers(id)) do
    if v.player.connected and gui.showing_tasks(v.player) then
      view = view or M.tasks_view(id)
      gui.show_tasks(v.player, view, v.player.index ~= owner)
    end
  end
end
tasks.on_changed = M.refresh_tasks

-- Keep-busy mode: between requests the engineer follows the build order in autopilot.lua.
function M.keep_busy(id)
  return (storage.keep_busy or {})[id] == true
end

local function set_busy(id, on)
  storage.keep_busy = storage.keep_busy or {}
  storage.keep_busy[id] = on or nil
  local rec = engineer.rec(id) -- (dead too: what a stop held is let go by switching on)
  if rec then
    if on then let_go(rec) end
    autopilot.reset(rec, on)
  end
end

-- Autopilot of engineer `id` on or off, its owner's window following.
function M.switch_busy(id, on)
  set_busy(id, on)
  local owner = locate.owner_player(storage.engineers[id])
  if owner and util.owned_selected(owner.index) == id then gui.set_keep_busy(owner, on) end
  gui.log(id, "AI Engineer", on and {"ai-engineer-chat.autopilot-on"} or {"ai-engineer-chat.autopilot-off"})
end

function M.set_keep_busy(player, on, id)
  id = id or util.owned_selected(player.index)
  local owned = id and storage.engineers[id]
  if not (owned and owned.owner == player.index) then return end
  M.switch_busy(id, on)
end

M.set_busy = set_busy

return M
