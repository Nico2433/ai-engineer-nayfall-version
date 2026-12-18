-- The helper app talks to the mod over RCON with `/aie <json>`; players can't use that command.
-- Each app is paired with exactly one owner. Only that owner's messages reach it, unless the owner's
-- setup lets every player talk to the engineer (local models only); those messages carry the sender's name.
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local tools = require("scripts.tool.tools")
local memory = require("scripts.crew.memory")
local catalog = require("scripts.net.catalog")
local world = require("scripts.knowledge.world")
local tasks = require("scripts.job.tasks")
local jobs = require("scripts.job.jobs")
local gui = require("scripts.ui.gui")
local autopilot = require("scripts.auto.autopilot")
local goals = require("scripts.production.goals")
local tips = require("scripts.ui.tips")
local compat = require("scripts.compat.loader")
local marks = require("scripts.crew.marks")
local roster = require("scripts.crew.roster")
local M = {}

-- The AI is (about to be) in a turn of engineer `id`: its keep-busy build order holds off meanwhile (see autopilot.lua).
local function ai_turn(id)
  storage.ai_turn = storage.ai_turn or {}
  storage.ai_turn[id] = game.tick
end

-- The /aie protocol version, returned by `hello` (docs/protocol-8.md). Bump it with PROTOCOL in rust/crates/engineer-core/src/game.rs
-- when the protocol changes; the test harness (rust/crates/xtask/src/game.rs) speaks it too.
local PROTOCOL = 8
local PAIRING_TICKS = 60 * 60 * 10
local MAX_MESSAGE = 2000
-- The app's models (protocol 8), by app id: storage.models[app] = {catalog = {{name, label, provider, provider_label, model, model_label}}, default, pending,
-- request = {id, name}}. `catalog` and `default` (the model new engineers start with, and those with none of their own) are what the
-- app published (public names and labels only); `request` is the owner's choice of a new default, returned by roster until the app
-- acknowledges its id; `pending` is the app's own switch of it in progress. Each engineer has its own model in `rec.model` =
-- {active, pending, request = {id, name}} (`active`: what its host confirmed, nil meaning the default; `request`: the owner's choice
-- until the host acknowledges its id with the `model` op). Dropped when the app is paired again or its owner is removed.
local MAX_MODELS = 200
local MAX_MODEL_NAME = 64
local MAX_MODEL_LABEL = 120

-- The app's owner index and player. Index 0 is the player-less test owner (see test_spawn).
local function owner_of(app)
  local owner = type(app) == "string" and storage.apps[app]
  if not owner then return nil end
  local player = owner > 0 and game.get_player(owner) or nil
  return owner, player and player.valid and player or nil
end

-- The engineer an app drives: its owner's first (protocol 6 has one per owner; the app names none), with the owner and
-- player: id, owner, player. Nil id when the app isn't paired or its owner has no engineer yet.
local function engineer_of(app)
  local owner, player = owner_of(app)
  if not owner then return nil end
  return util.first_engineer(owner), owner, player
end

-- The engineer an engineer-scope call named (checked by `admit`), with its owner and the owner's player.
local function scoped(req)
  local owner, player = owner_of(req.app)
  if not owner then return nil end
  return req._engineer, owner, player
end

-- Messages for engineer `id`'s app, kept in the same sequence as events.
-- (Its [gps] links as plain (x,y) and the speaker's recent map pings appended, marks.lua; then its own links
-- are kept as pings, for this engineer only: the message was sent to it, not to the game.) Without a `speaker`
-- the engineer's owner is speaking (the test stand-in).
function M.push_message(id, text, speaker)
  local rec = storage.engineers[id]
  util.emit(id, "message", {text = marks.annotate(id, speaker and speaker.index or (rec and rec.owner), text,
    speaker and speaker.surface and speaker.surface.name)})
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

-- The nearest engineer (its id) on the player's surface that the map settings let this player talk to.
local open_engineer = engineer.talk_target

local function engineer_name(id)
  return (storage.engineers[id] or {}).name or "Engineer"
end

-- The player's own engineer while it is in the world, and its id (the first one: an app drives one per owner for now).
local function own_engineer(player)
  return engineer.get(util.owned_selected(player.index))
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
  local p = best.owner > 0 and game.get_player(best.owner) or nil
  return {"ai-engineer.owner-only", p and p.name or best.name or "Engineer"}
end

-- The shortcut and its key (not `/ai` alone, which says how to talk): the owner's window, else a guest window for the nearest engineer
-- the map settings let this player talk to (only their own exchanges with it), else why not.
function M.toggle_window(player)
  local sel, own = roster.selected(player)
  if sel then gui.toggle(player, (not own) and sel or nil)
  elseif M.owns_app(player.index) then gui.toggle(player)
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
  if mine then gui.log(mine, "AI Engineer", help)
  elseif not gui.show_here(player, "AI Engineer", help) then player.print(help) end
end

-- Called from /ai and the chat panel; returns an error message for the player, or nil.
function M.player_says(player, text, target)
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
    if mine then gui.log(mine, "AI Engineer", summary)
    elseif not gui.show_here(player, "AI Engineer", summary) then player.print(summary) end
    return nil
  end
  -- Choosing the app's model: the owner's alone, never a message to anyone's engineer (a guest is refused).
  local lower_text = text:lower()
  if lower_text == "model" or lower_text:match("^model%s") then
    M.model_said(player, text:sub(6))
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
  if #text > MAX_MESSAGE then return "That message is too long (" .. MAX_MESSAGE .. " characters max)." end
  -- Who it is for: the engineer the player selected (checked now: the settings, the blacklist and assignments change), their own
  -- first one, else the nearest they may talk to. `own`: it is theirs; stop, clear, autopilot, its name and the model stay its owner's.
  local sel, own = roster.selected(player)
  if target then
    -- From a window: for the engineer it displays, never redirected. One the player may not use (any more) gets nothing.
    local rec = storage.engineers[target]
    if not (rec and util.may_use(rec, player)) then return {"ai-engineer-roster.stale-window"} end
    sel, own = target, rec.owner == player.index
  end
  local mine = own and sel or nil
  local supply = lower_text == "supply" or lower_text:match("^supply%s+off$") or lower_text:match("^supply%s+%[gps=")
  if sel and not own then
    local lower_word = text:lower()
    if supply or lower_word == "stop" or lower_word == "clear" or lower_word == "autopilot" or lower_word == "busy" or lower_word == "keep busy"
      or text:match("^[Nn][Aa][Mm][Ee]%s") then
      return {"ai-engineer-roster.owner-only-do", (util.find_player(storage.engineers[sel].owner) or {name = "its owner"}).name, roster.label(storage.engineers[sel])}
    end
    local id = sel
    local name = engineer_name(id)
    -- A line of the engineer's shared chat, by name, in the windows of everyone allowed to use it (its
    -- replies too, see ops.say); in game chat when this player's window is closed.
    gui.retarget(player, id)
    gui.said(id, player, text)
    if not gui.guest_open(player) then player.print({"", "[" .. name .. "] ", "Got it: " .. text}) end
    util.emit(id, "message", {text = marks.annotate(id, player.index, text, player.surface.name), from = player.name})
    marks.record(player, text, id)
    return nil
  end
  -- (An owner whose app is paired but who has no engineer has nobody to talk to.)
  if not mine then return M.not_paired(player) end
  if supply then
    local x, y, surface
    if not lower_text:match("^supply%s+off$") then
      local inner = text:match("^%S+%s+%[[Gg][Pp][Ss]=([^%]]+)%]$")
      if inner then x, y, surface = marks.parse(inner) end
      if not x or math.abs(x) > 1000000 or math.abs(y) > 1000000 then return "Use supply [gps=x,y,surface] or supply off." end
    end
    local line = jobs.direct_supply(storage.engineers[mine], player, x, y, surface or player.surface.name)
    if not gui.show_here(player, "AI Engineer", line) then player.print(line) end
    return nil
  end
  local lower = text:lower()
  if lower == "autopilot" or lower == "busy" or lower == "keep busy" then
    M.set_keep_busy(player, not M.keep_busy(mine))
    return nil
  end
  if text:lower() == "stop" then
    local rec = engineer.get(mine)
    if rec then jobs.cancel(rec); rec.remind = nil; jobs.drop_starter(rec, true); goals.pause_all(rec) end
    tasks.act(mine, "pause") -- the queue too, also between two tasks
    -- Stop means stop: the build order and goals too.
    if M.keep_busy(mine) then M.set_keep_busy(player, false) end
    gui.said(mine, player, "stop")
    util.emit(mine, "stop", {})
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
  if rec and rec.job and rec.job.kind == "follow" and stops_following(text:lower()) then jobs.cancel(rec) end
  ai_turn(mine)
  gui.said(mine, player, text)
  M.push_message(mine, text, player)
  return nil
end

-- New chat: stops the engineer and has the app start a fresh Claude conversation. Every request
-- resends the whole conversation, so a short one is cheaper. The game itself is untouched.
function M.clear(player, id)
  id = id or util.owned_selected(player.index)
  local owned = id and storage.engineers[id]
  if not (owned and owned.owner == player.index) then return end -- (owners only, rechecked here, right before it changes)
  local rec = engineer.get(id)
  if rec then jobs.cancel(rec); rec.remind = nil; jobs.drop_starter(rec, false) end
  -- (Counted: the app sees a clear in the poll even when the event is lost.)
  local own = storage.engineers[id]
  own.chat_gen = (own.chat_gen or 0) + 1
  gui.clear(id)
  gui.log(id, "AI Engineer", "New chat started. Your engineer has forgotten the earlier conversation.")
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
  local rec = engineer.get(util.owned_selected(player.index))
  if not rec then return "You don't have an engineer to name yet." end
  name = name:gsub("[%[%]%c]", ""):match("^%s*(.-)%s*$")
  if name == "" then return "Give it a name: /ai name <name>." end
  if #name > MAX_NAME then return "That name is too long (" .. MAX_NAME .. " characters max)." end
  rec.name = name
  util.roster_changed()
  engineer.decorate(rec)
  gui.log(rec.id, name, "From now on I'm " .. name .. ".")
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
    if goal.status ~= "CANCELLED" then gs[#gs + 1] = goals.describe(goal) end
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

local function set_keep_busy(id, on)
  storage.keep_busy = storage.keep_busy or {}
  storage.keep_busy[id] = on or nil
  local rec = engineer.get(id)
  if rec then autopilot.reset(rec, on) end
end

function M.set_keep_busy(player, on, id)
  id = id or util.owned_selected(player.index)
  local owned = id and storage.engineers[id]
  if not (owned and owned.owner == player.index) then return end
  set_keep_busy(id, on)
  gui.set_keep_busy(player, on)
  gui.log(id, "AI Engineer", on and "Autopilot is on: between your requests your engineer builds and grows a burner base (iron, a coal loop, stone, copper, then more of each) and keeps it fueled."
    or "Autopilot is off: your engineer stops after each task.")
end

function M.owns_app(owner)
  for _, index in pairs(storage.apps) do if index == owner then return true end end
  return false
end

-- The app paired with `owner` (one per owner; the test owner 0 may have several: the first one paired).
local function app_of(owner)
  for app, index in pairs(storage.apps) do if index == owner then return app end end
  return nil
end

-- Each pairing's generation (storage.app_pairing[app]), new every time an app is paired: hello and poll return it,
-- so the app can drop a model choice made under an earlier pairing (another owner may hold the app now).
local function new_pairing(app)
  storage.pairing_seq = (storage.pairing_seq or 0) + 1
  storage.app_pairing = storage.app_pairing or {}
  storage.app_pairing[app] = storage.pairing_seq
end

-- (Saves paired before protocol 5 get theirs on first use.)
local function pairing_of(app)
  storage.app_pairing = storage.app_pairing or {}
  if not storage.app_pairing[app] then new_pairing(app) end
  return storage.app_pairing[app]
end

-- Drops an app's pairing and everything kept for it: its owner, generation and models (with any request).
local function unbind(app)
  -- (What the app was asked and hadn't finished: each engineer's request and switch in progress go with the pairing; what it
  -- confirmed, an engineer's own model, stays.)
  local owner = storage.apps[app]
  for _, id in ipairs(owner and util.engineer_ids(owner) or {}) do
    local own = storage.engineers[id].model
    if own then own.request, own.pending = nil, nil end
  end
  storage.apps[app] = nil
  if storage.models then storage.models[app] = nil end
  if storage.app_pairing then storage.app_pairing[app] = nil end
end

-- Pairs `app` with player `index`: one app per owner, so an older pairing of this player goes, and with it
-- (and with any earlier data of this app) the published models and any model request not yet taken.
local function bind(app, index)
  for other, owner in pairs(storage.apps) do
    if owner == index then unbind(other) end
  end
  unbind(app)
  storage.apps[app] = index
  new_pairing(app)
end

-- What the owner's chat window shows of the app's models (gui.lua): names and labels as published, the
-- active one and the one being switched to (the owner's request until the app takes it, then the app's own).
local function models_view(owner, id)
  local app = app_of(owner)
  local m = app and (storage.models or {})[app]
  if not (m and m.catalog) then return nil end
  -- (Of engineer `id` when one is named: its own model, else the default; else the default's.)
  local rec = id and storage.engineers[id]
  local own = rec and rec.owner == owner and (rec.model or {}) or nil
  -- Entries in the app's order; providers in order of first appearance (a model's provider is "models" when the app named none).
  local names, labels, providers, by_provider = {}, {}, {}, {}
  for i, entry in ipairs(m.catalog) do
    names[i], labels[i] = entry.name, entry.label
    local id = entry.provider or "models"
    if not by_provider[id] then
      by_provider[id] = {id = id, label = entry.provider_label or "Models", entries = {}}
      providers[#providers + 1] = by_provider[id]
    end
    local list = by_provider[id].entries
    list[#list + 1] = {name = entry.name, label = entry.label, model = entry.model or entry.name, model_label = entry.model_label or entry.label}
  end
  if own then
    return {names = names, labels = labels, providers = providers, active = own.active or m.default,
      pending = own.request and own.request.name or own.pending}
  end
  return {names = names, labels = labels, providers = providers, active = m.default, pending = m.request and m.request.name or m.pending}
end
gui.models_of = models_view

-- A string from the app or a player, safe to show: no rich text brackets or control characters, cut to `max`.
local function plain(text, max)
  text = tostring(text or ""):gsub("%[[^%[%]]*%]", ""):gsub("[%[%]%c]", ""):match("^%s*(.-)%s*$")
  return #text > max and text:sub(1, max) or text
end

-- The label of a model by its name in `view`.
local function label_of(view, name)
  for i, n in ipairs(view.names) do if n == name then return view.labels[i] end end
  return name
end

-- Records the owner's request for `chosen` (an offered name). `scope`: {kind = "engineer", id}: that engineer's model;
-- {kind = "default"}: the model new engineers (and those with none of their own) start with; {kind = "all"}: every engineer of
-- the owner. One request per target, the newer replaces the older; each is returned by roster until the app acknowledges its id.
local function request_model(index, m, view, chosen, scope)
  local label = label_of(view, chosen)
  local function next_id()
    storage.model_seq = (storage.model_seq or 0) + 1
    return storage.model_seq
  end
  if scope.kind == "default" then
    if chosen == m.default and not view.pending then return "Already the default model: " .. label .. "." end
    m.request = {id = next_id(), name = chosen}
    gui.show_models(index)
    return "The default model for new engineers will be " .. label .. " (the engineers keep their own)."
  end
  if scope.kind == "all" then
    local count = 0
    for _, id in ipairs(util.engineer_ids(index)) do
      local rec = storage.engineers[id]
      rec.model = rec.model or {}
      if (rec.model.active or m.default) ~= chosen or rec.model.request or rec.model.pending then
        rec.model.request = {id = next_id(), name = chosen}
        count = count + 1
      end
    end
    gui.show_models(index)
    if count == 0 then return "Every engineer already uses " .. label .. "." end
    return "Switching " .. count .. " engineer" .. (count == 1 and "" or "s") .. " to " .. label .. " once their current turns end."
  end
  local rec = storage.engineers[scope.id]
  if not (rec and rec.owner == index) then return "You have no engineer to choose a model for." end
  rec.model = rec.model or {}
  local current = rec.model.active or m.default
  local pending = rec.model.request and rec.model.request.name or rec.model.pending
  if chosen == current and not pending then return (rec.name or "Engineer") .. " already uses " .. label .. "." end
  rec.model.request = {id = next_id(), name = chosen}
  gui.show_models(index)
  return (rec.name or "Engineer") .. ": switching to " .. label .. " once its current turn ends."
end

-- `/ai model [default | all] [provider [model] | name]` and the chat window's lists: the one place an owner chooses models.
-- `index` is the player asking (only the owner of a paired app may); `id` the engineer it is for (an own one: the selected one
-- by default). Without `text` it lists the models grouped by provider, marking that engineer's; a model's own name still works;
-- `<provider>` alone lists that provider's models (or chooses its only one). `default` sets the model new engineers start with,
-- `all` every engineer of the owner. Choosing records one request per target (a newer one replaces it), which roster hands to the
-- app until it acknowledges the id; nothing goes into the chat or the AI's events. Returns the answer for that player.
function M.choose_model(index, text, id)
  if not M.owns_app(index) then
    return "Only the owner of a paired AI Engineer app can choose its model."
  end
  local app = app_of(index)
  local m = (storage.models or {})[app]
  if not (m and m.catalog) then
    return "The AI Engineer app hasn't sent its list of models yet."
  end
  local scope = {kind = "engineer", id = id or util.owned_selected(index)}
  local rest = plain(text, MAX_MODEL_NAME * 2)
  local first, tail = rest:match("^(%S+)%s+(.+)$")
  if first and (first:lower() == "default" or first:lower() == "all") then
    scope = {kind = first:lower()}
    text = tail
  end
  -- (An owner without an engineer yet chooses the default: the model the first one starts with.)
  if scope.kind == "engineer" and not scope.id then scope = {kind = "default"} end
  local view = models_view(index, scope.kind == "engineer" and scope.id or nil)
  local words = {}
  for w in plain(text, MAX_MODEL_NAME * 2):lower():gmatch("%S+") do words[#words + 1] = w end
  local function mark(n)
    return n == view.active and " (active)" or n == view.pending and " (switching to it)" or ""
  end
  local function list_provider(lines, provider)
    for _, e in ipairs(provider.entries) do
      lines[#lines + 1] = "  " .. e.model .. ": " .. e.model_label .. mark(e.name)
    end
  end
  if #words == 0 then
    local rec = scope.kind == "engineer" and storage.engineers[scope.id] or nil
    local lines = {"Models" .. (rec and (" for " .. (rec.name or "Engineer")) or "") .. " (choose with /ai model <provider> <model>; /ai model default ... for new engineers, /ai model all ... for every one):"}
    for _, provider in ipairs(view.providers) do
      lines[#lines + 1] = provider.label .. " (" .. provider.id .. ")"
      list_provider(lines, provider)
    end
    return table.concat(lines, "\n")
  end
  -- A model's own name (as before), else a provider and, optionally, one of its models.
  -- (A provider's id wins over a model of the same name: the coding CLIs' default profiles are named like them.)
  local chosen
  local provider
  for _, p in ipairs(view.providers) do
    if p.id:lower() == words[1] or p.label:lower() == words[1] then provider = p end
  end
  if #words == 1 and not provider then
    for _, n in ipairs(view.names) do if n:lower() == words[1] then chosen = n end end
  end
  if not chosen then
    if not provider then
      local ids = {}
      for _, p in ipairs(view.providers) do ids[#ids + 1] = p.id end
      return "There's no provider or model called \"" .. words[1] .. "\". Choose a provider: " .. table.concat(ids, ", ") .. "."
    end
    if #words == 1 then
      if #provider.entries ~= 1 then
        local lines = {provider.label .. " models (choose with /ai model " .. provider.id .. " <model>):"}
        list_provider(lines, provider)
        return table.concat(lines, "\n")
      end
      chosen = provider.entries[1].name
    else
      local want = table.concat(words, " ", 2)
      for _, e in ipairs(provider.entries) do
        if e.model:lower() == want or e.model_label:lower() == want or e.name:lower() == want then chosen = e.name end
      end
      if not chosen then
        local ids = {}
        for _, e in ipairs(provider.entries) do ids[#ids + 1] = e.model end
        return provider.label .. " has no model called \"" .. want .. "\". Its models: " .. table.concat(ids, ", ") .. "."
      end
    end
  end
  return request_model(index, m, view, chosen, scope)
end

-- A model picked in the owner's window, by the exact name its row stood for (no words parsed: a model named like its provider,
-- `codex`, is chosen, not listed), for the engineer `id` the window displays (an own one: rechecked here). Only the owner of a
-- paired app may; a name the app doesn't offer is refused.
function M.pick_model(index, name, id)
  if not M.owns_app(index) then
    return "Only the owner of a paired AI Engineer app can choose its model."
  end
  local m = (storage.models or {})[app_of(index)]
  local rec = id and storage.engineers[id]
  if id and not (rec and rec.owner == index) then return "Only an engineer's owner can choose its model." end
  local view = m and m.catalog and models_view(index, id)
  if not view then
    return "The AI Engineer app hasn't sent its list of models yet."
  end
  for _, n in ipairs(view.names) do
    if n == name then return request_model(index, m, view, name, id and {kind = "engineer", id = id} or {kind = "default"}) end
  end
  return "There's no model called \"" .. plain(name, MAX_MODEL_NAME) .. "\" in the app's list anymore."
end

-- `/ai model [name]` typed, or a model picked in the window's list (by its name, for the engineer `id` the window shows): the
-- answer goes to this player's own window (not stored, nobody else sees it), else their game chat. The window shows the active
-- model again (a refused or unknown choice doesn't stay selected). A typed one is for the selected engineer, who must be the
-- player's own: another's (assigned to them) is its owner's to set.
function M.model_said(player, name, exact, id)
  local answer
  if exact then
    answer = M.pick_model(player.index, name, id)
  else
    local sel, own = roster.selected(player)
    local words = tostring(name):match("^%s*(%S+)")
    local general = words and (words:lower() == "default" or words:lower() == "all") and tostring(name):match("^%s*%S+%s+%S")
    if sel and not own and not general then
      answer = "Only " .. (util.find_player(storage.engineers[sel].owner) or {name = "its owner"}).name .. " can choose the model of " .. roster.label(storage.engineers[sel]) .. "."
    else
      answer = M.choose_model(player.index, name, own and sel or nil)
    end
  end
  if not gui.show_here(player, "AI Engineer", answer) then player.print(answer) end
  gui.show_models(player.index)
end

-- Saves from before models belonged to engineers (protocol 6/7) kept the app's active model as `active`: it is the app's default now,
-- the model every engineer without a model of its own runs on, so nothing changes on upgrade (a request pending then is the default's).
function M.migrate_models()
  for _, m in pairs(storage.models or {}) do
    if m.default == nil then m.default = m.active end
    m.active = nil
  end
end

-- A removed player's app is unpaired, with its model data (the app finds out on its next poll).
function M.player_removed(index)
  for app, owner in pairs(storage.apps) do
    if owner == index then unbind(app) end
  end
  -- Their engineers go by the removal's own cleanup, their grants are taken back, the windows are drawn again.
  roster.player_removed(index)
end

-- The only app waiting to pair, for an admin's `/ai-pair` without a code (an app started in the background,
-- whose terminal nobody sees). Nil when none or several are waiting.
local function only_waiting()
  local found
  for code, pending in pairs(storage.pairing) do
    if game.tick - pending.tick <= PAIRING_TICKS then
      if found then return nil end
      found = code
    end
  end
  return found
end

function M.pair(player, code)
  if not code and player.admin then
    code = only_waiting()
    if not code then return "No AI Engineer app is waiting to pair (or several are): use /ai-pair <code> with the code it shows." end
  end
  local pending = storage.pairing[code or ""]
  if not pending or game.tick - pending.tick > PAIRING_TICKS then
    return "That pairing code isn't valid. Start the AI Engineer app to get a new one."
  end
  storage.pairing[code] = nil
  -- One app per owner: drop any older pairing for this player (and stale model data).
  bind(pending.app, player.index)
  if not own_engineer(player) then engineer.spawn(player) end
  local id = util.first_engineer(player.index)
  gui.open(player)
  gui.log(id, "AI Engineer", "Paired! Talk to your engineer here or with /ai <message>. Here's what I can do:\n"
    .. "- Tick Autopilot (top of this window) and I'll build up the base on my own between your requests.\n"
    .. "- Tell me what to do, like \"mine 50 iron ore\", \"build a furnace by the iron\" or \"follow me\", and I'll do it.\n"
    .. "- Ask me questions, like \"how do I get started?\" or \"what should I research next?\", and I'll give you tips.\n"
    .. "Say \"stop\" any time to stop me.")
  util.emit(id, "paired", {})
  return nil
end

local ops = {}

-- A message as plain text for the tests: a locale key's name and its arguments, nested keys the same way.
local function plain_error(err)
  if type(err) ~= "table" then return tostring(err) end
  local parts = {}
  for i, v in ipairs(err) do
    if i == 1 then parts[1] = tostring(v):gsub("^ai%-engineer[%w%-]*%.", "") else parts[#parts + 1] = plain_error(v) end
  end
  if parts[1] == "" and #err > 1 then table.remove(parts, 1) end
  return table.concat(parts, "|")
end

ops.hello = function(req)
  local owner, player = owner_of(req.app)
  return {protocol = PROTOCOL, mod_version = script.active_mods["ai-engineer-nayfall"], session = storage.session, tick = game.tick,
    paired = owner ~= nil, owner = player and player.name or nil, owner_online = player and player.connected or nil,
    pairing = owner ~= nil and pairing_of(req.app) or nil, owner_index = owner,
    cheats_allowed = settings.global["ai-engineer-allow-cheats"].value == true}
end

ops.pair = function(req)
  if type(req.code) ~= "string" or not req.code:match("^%d%d%d%d%d%d$") then util.fail("Bad pairing code") end
  storage.pairing[req.code] = {app = req.app, tick = game.tick}
  -- Admins (a hosted game's host is one) can pair without seeing the app's terminal.
  for _, p in pairs(game.connected_players) do
    if p.admin then p.print("An AI Engineer app is waiting to pair: type /ai-pair to take it as yours.") end
  end
  return {waiting = true}
end

-- The app's engineers (app scope, protocol 7): the owner's roster in creation order, the revision it is at (moves when an
-- engineer is added or renamed), the pairing generation, the save and its tick (the app notices another save or an older
-- point of it), and the app's models: whether it has published them for this pairing, its default model and the owner's request
-- of a new default until the app acknowledges its id; each engineer carries its own model and request (protocol 8).
ops.roster = function(req)
  local owner, player = owner_of(req.app)
  local list = {}
  for _, id in ipairs(util.engineer_ids(owner)) do
    local r = storage.engineers[id]
    local own = r.model or {}
    list[#list + 1] = {id = id, number = r.number or #list + 1, name = r.name or "Engineer", legacy = r.legacy or nil, clear_generation = r.chat_gen or 0,
      -- (Its own model: what its host confirmed, and the owner's choice until the host acknowledges it in the `model` op.)
      model_active = own.active, model_pending = own.pending, model_unavailable = own.unavailable, model_request = own.request and {id = own.request.id, name = own.request.name} or nil}
  end
  local m = (storage.models or {})[req.app]
  local request = m and m.request
  return {pairing = pairing_of(req.app), revision = storage.roster_rev or 0, owner_index = owner, owner = player and player.name or nil,
    engineers = list, session = storage.session, tick = game.tick, models_known = (m and m.catalog) and true or nil,
    default_model = m and m.default, default_request = request and {id = request.id, name = request.name} or nil,
    cheats_allowed = settings.global["ai-engineer-allow-cheats"].value == true}
end

ops.poll = function(req)
  local id, owner, player = scoped(req)
  if not owner then return {paired = false} end
  storage.options = storage.options or {}
  storage.options[owner] = {cheats = req.cheats == true or nil}
  local after = tonumber(req.after) or 0
  local items = {}
  for _, ev in ipairs(storage.events) do
    if id and ev.engineer == id and ev.id > after then
      items[#items + 1] = {id = ev.id, kind = ev.kind, data = ev.data, tick = ev.tick}
    end
  end
  -- Events start a turn, and a running one keeps saying so: the build order waits for it.
  if id and (req.thinking == true or #items > 0) then ai_turn(id) end
  local rec = engineer.get(id)
  -- The world facts' revision for the engineer's force and surface (world.lua): the app asks the world op
  -- again when it changes. A new surface marks its facts stale.
  local world_rev
  if rec and rec.entity and rec.entity.valid then
    local e = rec.entity
    if rec.world_surface ~= e.surface.index then
      if rec.world_surface then world.stale(e.force, e.surface) end
      rec.world_surface = e.surface.index
    end
    world_rev = world.rev(e.force, e.surface)
  end
  local ks, kr = autopilot.keep_busy_state(id, rec)
  -- Tools with nothing to do right now, by id (the app hides them from a local model between turns): recover_corpse
  -- when this engineer has no corpse record. With no engineer there is nothing to say (unknown: offered).
  local unavailable = rec and rec.entity and rec.entity.valid and not rec.corpse and {"recover_corpse"} or nil
  -- (Events dropped after the cursor because the engineer's stream is bounded: the app is told, util.emit.)
  local overflow = ((storage.event_lost or {})[id] or 0) > after or nil
  return {memory = rec and memory.text(rec) or nil, pairing = pairing_of(req.app), overflow = overflow, clear_generation = (storage.engineers[id] or {}).chat_gen or 0,
    paired = true, world_rev = world_rev, unavailable_tools = unavailable, owner = player and player.name or nil, owner_online = player and player.connected or false, seq = storage.seq, tick = game.tick,
    items = #items > 0 and items or nil, alive = rec ~= nil, busy = (rec and rec.job ~= nil) or nil,
    crafting = (rec and rec.crafting) or nil, keep_busy = M.keep_busy(id) or nil, name = rec and rec.name or nil,
    surface = rec and rec.entity and rec.entity.valid and rec.entity.surface.name or nil,
    autopilot = autopilot.active(id, rec) or nil, keep_busy_state = ks, keep_busy_reason = ks and kr or nil, build_log = autopilot.log(rec, tonumber(req.build_after) or 0),
    -- The app offers the cheat tools only while this is on too (the mod refuses them anyway).
    cheats_allowed = settings.global["ai-engineer-allow-cheats"].value == true}
end

-- The app's models (protocol 6): `catalog` ({name, label, provider, provider_label, model, model_label} each: public names and labels only, no addresses),
-- the app's `default` model name and its own `pending` switch of it, published after pairing or a reconnect and when
-- they change; `ack` acknowledges the default request roster returned (by id), which then stops being returned.
-- (An engineer's own model is the `model` op below.)
ops.models = function(req)
  local owner = owner_of(req.app)
  if not owner then util.fail("Not paired") end
  -- The whole payload is checked before anything is kept: a malformed one changes nothing (the request stays).
  local list = req.catalog
  if type(list) ~= "table" or #list > MAX_MODELS then util.fail("Bad model list") end
  local count = 0
  for _ in pairs(list) do count = count + 1 end
  if count ~= #list then util.fail("Bad model list") end -- an array, nothing else
  local catalog, known = {}, {}
  for i, entry in ipairs(list) do
    if type(entry) ~= "table" then util.fail("Bad model entry") end
    local name, label = entry.name, entry.label
    if type(name) ~= "string" or #name > MAX_MODEL_NAME or not name:match("^[%w%._%-]+$") or known[name] then
      util.fail("Bad model name")
    end
    if type(label) ~= "string" or label == "" or #label > MAX_MODEL_LABEL then util.fail("Bad model label") end
    known[name] = true
    label = plain(label, MAX_MODEL_LABEL)
    -- The grouping (protocol 6): a provider's id and label, the model's short id and label; all optional text, shown plain.
    local provider = entry.provider
    if provider ~= nil and not (type(provider) == "string" and #provider <= MAX_MODEL_NAME and provider:match("^[%w%._%-]+$")) then
      util.fail("Bad model provider")
    end
    local function text(v, max, fallback)
      if type(v) ~= "string" then return fallback end
      v = plain(v, max)
      return v ~= "" and v or fallback
    end
    local model = text(entry.model, 80, name)
    if not model:match("^[%w%._%-%+:/ ]+$") then model = name end
    catalog[i] = {name = name, label = label ~= "" and label or name, provider = provider,
      provider_label = provider and text(entry.provider_label, 60, provider) or nil,
      model = provider and model or nil, model_label = provider and text(entry.model_label, 80, label ~= "" and label or name) or nil}
  end
  -- `default` and `pending`: a listed name, or left out.
  for _, key in ipairs({"default", "pending"}) do
    if req[key] ~= nil and not (type(req[key]) == "string" and known[req[key]]) then util.fail("Bad " .. key .. " model") end
  end
  if req.ack ~= nil and type(req.ack) ~= "number" then util.fail("Bad acknowledgement") end
  local default, pending = req.default, req.pending
  storage.models = storage.models or {}
  local m = storage.models[req.app] or {}
  storage.models[req.app] = m
  m.catalog, m.default, m.pending = catalog, default, pending
  -- Taken: the app says so. (A request for a model the list doesn't hold stays: the app may only not have found it yet, and it
  -- acknowledges or refuses every request itself.)
  if m.request and m.request.id == req.ack then m.request = nil end
  gui.show_models(owner)
  return {}
end

-- An engineer's own model (protocol 8, engineer scope): `active` the name its host runs it on (nil: the app's default), `pending` its
-- own switch in progress, `ack` the id of the request roster returned for it (which then stops being returned), `error` why a switch
-- didn't happen (said in its chat; the request is dropped).
ops.model = function(req)
  local id, owner = scoped(req)
  if not owner then util.fail("Not paired") end
  local rec = storage.engineers[id]
  local m = (storage.models or {})[req.app]
  local known = {}
  for _, entry in ipairs(m and m.catalog or {}) do known[entry.name] = true end
  for _, key in ipairs({"active", "pending"}) do
    local v = req[key]
    if v ~= nil and not (type(v) == "string" and #v <= MAX_MODEL_NAME and v:match("^[%w%._%-]+$")) then util.fail("Bad " .. key .. " model") end
  end
  if req.pending ~= nil and not known[req.pending] then util.fail("Bad pending model") end
  if req.ack ~= nil and type(req.ack) ~= "number" then util.fail("Bad acknowledgement") end
  if req.error ~= nil and type(req.error) ~= "string" then util.fail("Bad error") end
  rec.model = rec.model or {}
  rec.model.active, rec.model.pending = req.active, req.pending
  -- (`unavailable`: `active` is a model its host can't make now and waits for the owner to choose another.)
  rec.model.unavailable = req.unavailable == true or nil
  local request = rec.model.request
  -- Done or refused: the app says so (the request stays until it does, so a reconnect finds it again).
  if request and request.id == req.ack then rec.model.request = nil end
  if req.error and req.error ~= "" then gui.log(id, "AI Engineer", plain(req.error, 300)) end
  gui.show_models(owner)
  return {}
end

ops.say = function(req)
  local id, owner, player = scoped(req)
  if not owner then util.fail("Not paired") end
  if not (player and id) then return {} end
  local text = tostring(req.text or "")
  local name = (storage.engineers[id] or {}).name or "Engineer"
  gui.log(id, name, text, req.progress)
  -- Replies (not progress notes) also go to the game chat in the owner's chat color: shown to the
  -- owner and to every player the map settings let talk to the engineer.
  if not req.progress then
    local c = player.chat_color
    local color = string.format("%.2f,%.2f,%.2f", c.r, c.g, c.b)
    local line = {"", "[color=" .. color .. "]" .. name .. ":[/color] ", text}
    for _, p in pairs(game.connected_players) do
      if util.may_use(storage.engineers[id], p) then p.print(line) end
    end
  end
  return {}
end

-- The app's terminal lines (tool calls, timings, cost, errors), as small grey lines in the chat window.
ops.log = function(req)
  local id, _, player = scoped(req)
  if player and id then gui.note(id, tostring(req.text or "")) end
  return {}
end

ops.status = function(req)
  local id, _, player = scoped(req)
  if player and id then gui.status(id, tostring(req.text or "")) end
  return {}
end

ops.tool = function(req)
  local id, owner = scoped(req)
  if not owner then util.fail("Not paired") end
  return {result = tools.run(id, req.name, req.args)}
end

-- Test-only operations work only in a test world: one whose first test operation came before any player
-- joined. Players who join it afterwards (a developer watching a test) don't turn them off; a real game,
-- which players joined first, never becomes one.
local function test_world(op)
  if storage.test_world then return end
  if #game.players > 0 then util.fail(op .. " only works on a server no player had joined before the tests started") end
  storage.test_world = true
end

-- The surface a request names, nil when it names none; a name that doesn't exist fails.
local function named_surface(name)
  if name == nil then return nil end
  local surface = game.surfaces[name]
  if not surface then util.fail("No surface " .. tostring(name) .. "; create it first") end
  return surface
end

-- Automated tests run on a headless server that no player has ever joined. There, an app may
-- own a player-less engineer (owner 0). RCON access already allows any console command, so
-- this grants nothing new; on a server with players it is refused.
ops.test_spawn = function(req)
  test_world("test_spawn")
  -- `surface`: another surface than the first (a modded start's planet, e.g. Lignumis).
  -- A named surface that doesn't exist fails: falling back to the first would test the wrong planet.
  local surface = named_surface(req.surface) or game.surfaces[1]
  local near = req.position or game.forces.player.get_spawn_position(surface)
  -- (`engineer_id`: the engineer's id, default 0, which is what the tests' own Lua addresses it by; ids are otherwise monotonic.)
  -- The engineer first: a refused id changes nothing, the pairing included.
  local first = engineer.first_of(0)
  local e = engineer.spawn_at(0, surface, game.forces.player, near, {1, 1, 1}, "Test engineer", not first and (tonumber(req.engineer_id) or 0) or nil).entity
  storage.apps[req.app] = 0
  if storage.models then storage.models[req.app] = nil end
  new_pairing(req.app)
  return {surface = e.surface.name, planet = e.surface.planet and e.surface.planet.name or nil, position = e.position}
end

-- Test-only: an engineer of `owner` (a player index, no player needs to exist) with the id `id`, so tests can give an engineer an id
-- that is another owner's index (nothing may confuse the two). An owner may have several (`number` counts them); fails when the id is taken.
ops.test_engineer = function(req)
  test_world("test_engineer")
  local owner, id = tonumber(req.owner), tonumber(req.id)
  if not owner or not id then util.fail("Bad owner or id") end
  local surface = named_surface(req.surface) or game.surfaces[1]
  local near = req.position or game.forces.player.get_spawn_position(surface)
  local rec = engineer.create(owner, surface, game.forces.player, near, {0.4, 0.6, 1}, tostring(req.name or "Test engineer"), id)
  return {id = rec.id, owner = rec.owner, number = rec.number, position = util.pos(rec.entity.position)}
end

-- The whole tool catalog (schemas and job/cheat flags), built once when the mod loads, so it's the same every call.
-- The world profile (world.lua) of the surface the app's engineer is on, around its home (else the
-- engineer, else the spawn), or for tests around `position` on `surface`: the profile, `brief` (static
-- facts) and `status` (dynamic facts).
ops.world = function(req)
  local id = scoped(req)
  local rec = id and engineer.get(id)
  local surface = named_surface(req.surface) or (rec and rec.entity.surface) or game.surfaces[1]
  local force = rec and rec.entity.force or game.forces.player
  local center = req.position or (rec and rec.entity.surface == surface and autopilot.search_center(rec)) or force.get_spawn_position(surface)
  local p, status = world.get(force, surface, center, id)
  -- The revision after this answer (world.get may bump it), so the app needn't ask again on its next poll.
  return {world = p, brief = world.brief(p), status = status, world_rev = world.rev(force, surface)}
end

ops.tools = function() return {tools = catalog.list} end

-- The game's tips for the planet of `surface` (default the engineer's). The texts can't go through JSON
-- (they're only translated when printed directly): control.lua prints `localised` raw after the JSON line,
-- each tip as title \x1f body, tips separated by \x1e, in the order of `ids`.
ops.tips = function(req)
  local id, owner = scoped(req)
  if not owner then util.fail("Not paired") end
  local rec = engineer.get(id)
  local surface = named_surface(req.surface) or (rec and rec.entity and rec.entity.valid and rec.entity.surface) or game.surfaces[1]
  local ids = tips.for_surface(surface)
  local indent = {}
  for i, id in ipairs(ids) do indent[i] = tips.get(id).indent or 0 end
  -- A compat pack's own tips for a planet whose mod ships none (plain English), after the game's.
  local own = {}
  for _, tip in ipairs(compat.tips(surface)) do
    ids[#ids + 1] = tip.id
    indent[#ids] = 0
    own[tip.id] = tip
  end
  if #ids == 0 then return {surface = surface.name} end
  return {surface = surface.name, ids = ids, indent = indent, localised = tips.localised(ids, own)}
end

-- Test-only stand-in for the owner typing /ai (see test_spawn).
ops.test_message = function(req)
  test_world("test_message")
  local id, owner = engineer_of(req.app)
  if owner ~= 0 or not id then util.fail("Not a test pairing") end
  ai_turn(id)
  M.push_message(id, tostring(req.text or ""))
  return {}
end

-- Test-only stand-in for a player's plain chat (a map ping): `index`, `name` and `force` (default the test
-- owner 0 on the player force), on the test engineer's surface; `to`: a message sent to that owner's engineer
-- only (/ai, its window) instead of public chat.
ops.test_chat = function(req)
  test_world("test_chat")
  if owner_of(req.app) ~= 0 then util.fail("Not a test pairing") end
  local rec = engineer.first_of(0)
  local force = game.forces[req.force or "player"]
  if not force then util.fail("No force " .. tostring(req.force)) end
  -- `to`: an owner whose engineer the message is for; one without an engineer is an error, never public chat.
  local only
  if req.to ~= nil then
    only = util.first_engineer(tonumber(req.to) or -1)
    if not only then util.fail("No engineer of owner " .. tostring(req.to)) end
  end
  marks.record({index = tonumber(req.index) or 0, name = tostring(req.name or "Owner"), force = force,
    surface = rec and rec.entity.surface or game.surfaces[1]}, tostring(req.text or ""), only)
  return {}
end

-- Test-only: the goal planner on a made-up recipe graph (goals.fixture_graph), so its choices can be
-- checked without depending on the game's data.
ops.test_plan = function(req)
  test_world("test_plan")
  local supplied = {}
  for _, item in ipairs(req.supplied or {}) do supplied[item] = true end
  local p = goals.resolve(goals.fixture_graph(req.fixture or {}), req.item, req.rate or 60, {recipe = req.recipe, supplied = supplied})
  -- (What the executor would refuse: fluid recipes are planned but not built yet.)
  p.refused = goals.refusals(p)
  p.graph_shape = goals.graph_summary(p)
  -- (The recipe stages and their typed links, as goals.fluid_graph reads the plan.)
  local graph, why = goals.fluid_graph(p)
  p.graph, p.graph_text, p.graph_why = graph, graph and goals.graph_text(graph) or nil, why
  return {plan = p}
end

-- Test-only: pairs the app with player index `owner` (no player needs to exist) as /ai-pair does, dropping
-- that player's older pairing and its model data.
ops.test_pair = function(req)
  test_world("test_pair")
  local owner = tonumber(req.owner)
  if not owner or owner < 1 then util.fail("Bad owner") end
  bind(req.app, owner)
  return {}
end

-- Test-only stand-in for player `as` typing `/ai model [name]` (M.choose_model): its answer.
ops.test_model = function(req)
  test_world("test_model")
  -- (`exact`: the owner's window picked it, by the name its row stood for: M.pick_model.)
  if req.exact then return {answer = M.pick_model(tonumber(req.as) or -1, req.name, tonumber(req.id))} end
  -- (Typed: through the player's selection like the command, the player made up when there is no real one.)
  local index = tonumber(req.as) or -1
  local data = (storage.test_players or {})[index]
  if not data then return {answer = M.choose_model(index, req.name, tonumber(req.id))} end
  local lines = {}
  local p = {index = index, name = data.name, valid = true, connected = true, admin = false, force = game.forces.player, surface = game.surfaces[1],
    position = {x = 0, y = 0}, gui = {screen = {}}, print = function(m) lines[#lines + 1] = type(m) == "table" and tostring(m[1]) or tostring(m) end}
  M.model_said(p, tostring(req.name or ""), false)
  return {answer = lines[1]}
end

-- Test-only stand-in for the engine's on_built_entity (it can't be raised from a script): player `as` has just built the entity
-- `name` at `position`; the handler control.lua registers does exactly this (goals.part_rebuilt).
ops.test_built = function(req)
  test_world("test_built")
  local surface = named_surface(req.surface) or game.surfaces[1]
  local at = req.position
  local ent = surface.find_entities_filtered{name = req.name, position = at, radius = 0.6}[1]
  if not ent then util.fail("No " .. tostring(req.name) .. " there") end
  goals.part_rebuilt(ent, tonumber(req.as) or -1)
  return {}
end

-- Test-only: a player removed from the game (control.lua's on_player_removed, for the app data).
ops.test_player_removed = function(req)
  test_world("test_player_removed")
  M.player_removed(tonumber(req.index) or -1)
  return {}
end

-- Test-only: a made-up player (name and index; no real player exists on the headless server) for the roster tests.
ops.test_player = function(req)
  test_world("test_player")
  local index = tonumber(req.index)
  if not index or index < 0 then util.fail("Bad index") end
  storage.test_players = storage.test_players or {}
  storage.test_players[index] = {index = index, name = tostring(req.name or ("Player" .. index))}
  return {}
end

-- The made-up player `index` as an object the handlers can use: what it is told is collected in `lines`.
local function fake_player(index)
  local data = (storage.test_players or {})[tonumber(index) or -1]
  if not data then util.fail("No test player " .. tostring(index)) end
  local lines = {}
  return {index = data.index, name = data.name, valid = true, connected = true, admin = false, color = {1, 1, 1},
    force = game.forces.player, surface = game.surfaces[1], position = {x = 0, y = 0}, gui = {screen = {}}, print = function(m) lines[#lines + 1] = plain_error(m) end}, lines
end

-- Test-only: player `as` typing `/ai <text>` (or a message in the window): what they were told, and the error if any.
ops.test_say = function(req)
  test_world("test_say")
  local p, lines = fake_player(req.as)
  -- (`window`: typed in a window that displays engineer `window`, as its send button does.)
  local err = M.player_says(p, tostring(req.text or ""), tonumber(req.window))
  return {lines = lines, error = err ~= nil and plain_error(err) or nil}
end

-- Test-only: the window's create / remove / assign / unassign / select handlers for player `as` (`arg`: a name or id).
ops.test_gui = function(req)
  test_world("test_gui")
  local p, lines = fake_player(req.as)
  local answer = roster.gui_action(p, tostring(req.action), req.arg, tonumber(req.id))
  return {answer = plain_error(answer), lines = lines}
end

-- Test-only: what player `as` sees of the roster: the picker rows, the ids they stand for, the selected id and what they may use.
ops.test_view = function(req)
  test_world("test_view")
  local p = fake_player(req.as)
  local sel, own = roster.selected(p)
  local may = {}
  for _, id in ipairs(util.engineer_order()) do may[tostring(id)] = util.may_use(storage.engineers[id], p) end
  return {picker = roster.picker(p), selected = sel, own = own, usable = roster.accessible(p), may = may}
end

-- Test-only stand-in for the owner's keep-busy checkbox (see test_spawn).
ops.test_keep_busy = function(req)
  test_world("test_keep_busy")
  if owner_of(req.app) ~= 0 then util.fail("Not a test pairing") end
  set_keep_busy(util.first_engineer(0), req.on == true)
  return {}
end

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
    local message = type(result) == "table" and result.message or tostring(result)
    return {ok = false, error = message}
  end
  result.ok = true
  return result
end

return M
