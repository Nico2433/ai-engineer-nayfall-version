-- The app's ops: hello, pair, unpair, roster, poll, say, log, status, tool, world, tools, tips.
local util = require("scripts.core.util")
local access = require("scripts.core.access")
local engineer = require("scripts.crew.engineer")
local tools = require("scripts.tool.tools")
local memory = require("scripts.crew.memory")
local deaths = require("scripts.crew.deaths")
local catalog = require("scripts.net.catalog")
local world = require("scripts.knowledge.world")
local gui = require("scripts.ui.gui")
local autopilot = require("scripts.auto.autopilot")
local tips = require("scripts.ui.tips")
local compat = require("scripts.compat.loader")
local link = require("scripts.net.bridge_app")
local ai_turn = link.ai_turn
local owner_of = link.owner_of
local scoped = link.scoped
local pairing_of = link.pairing_of
local named_surface = link.named_surface
local PROTOCOL = link.PROTOCOL
local ops = link.ops
local chat = require("scripts.net.bridge_chat")
local M = {}

ops.hello = function(req)
  local owner, player = owner_of(req.app)
  return {protocol = PROTOCOL, mod_version = script.active_mods["ai-engineer-nayfall"], session = storage.session, tick = game.tick,
    paired = owner ~= nil, owner = player and player.name or nil, owner_online = player and player.connected or nil,
    pairing = owner ~= nil and pairing_of(req.app) or nil, owner_index = owner,
    cheats_allowed = settings.global["ai-engineer-allow-cheats"].value == true}
end

ops.pair = function(req)
  if type(req.code) ~= "string" or not req.code:match("^%d%d%d%d%d%d$") then util.fail("Bad pairing code") end
  -- (One code per app: a new one replaces the one not taken yet.)
  for code, pending in pairs(storage.pairing) do
    if pending.app == req.app then storage.pairing[code] = nil end
  end
  storage.pairing[req.code] = {app = req.app, tick = game.tick}
  -- The host alone in the game may take the app without typing its code (link.pair_code says when).
  local present = game.connected_players
  if #present == 1 and present[1].admin then present[1].print({"ai-engineer-chat.pair-waiting"}) end
  return {waiting = true}
end

-- The app lets go of its own pairing (the person at its PC needn't be a game admin): only this app is released, its
-- owner's engineers stay in the world. Added in 0.2.79 without a protocol bump: an older mod answers "Unknown request".
ops.unpair = function(req)
  link.release(req.app, "ai-engineer-chat.unpaired-by-app")
  return {released = true}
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
  local items, taken = {}, {}
  for _, ev in ipairs(storage.events) do
    if id and ev.engineer == id and ev.id > after then
      items[#items + 1] = {id = ev.id, kind = ev.kind, data = ev.data, tick = ev.tick}
      taken[#taken + 1] = ev
    end
  end
  -- The turn that answers this batch is its speaker's (access.bind_speaker): mid-turn a guest binds at once, an owner-only batch waits for the next turn.
  if id and storage.engineers[id] then access.bind_speaker(storage.engineers[id], taken, req.thinking == true) end
  -- Events start a turn, and a running one keeps saying so: the build order waits for it.
  if id and (req.thinking == true or #items > 0) then ai_turn(id) end
  local rec = engineer.get(id)
  -- The app's turn stamp (docs/protocol-8.md): kept per engineer in the save; the answer is what the save held before this write,
  -- so an older save loaded under the app's conversation answers an older stamp, and one from before its first turn 0.
  -- (On the record, with or without a body: a dead engineer's polls would answer nothing and the app would take the next answer for an older save.)
  local kept = engineer.rec(id)
  local held = kept and kept.turn_stamp or nil
  if kept and type(req.turn) == "number" then kept.turn_stamp = math.floor(req.turn) end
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
  local unavailable = rec and rec.entity and rec.entity.valid and not deaths.any(rec) and {"recover_corpse"} or nil
  -- (Events dropped after the cursor because the engineer's stream is bounded: the app is told, util.emit.)
  local overflow = ((storage.event_lost or {})[id] or 0) > after or nil
  return {memory = rec and memory.text(rec) or nil, pairing = pairing_of(req.app), overflow = overflow, clear_generation = (storage.engineers[id] or {}).chat_gen or 0,
    paired = true, turn = kept and (held or 0) or nil, world_rev = world_rev, unavailable_tools = unavailable, owner = player and player.name or nil, owner_online = player and player.connected or false, seq = storage.seq, tick = game.tick,
    items = #items > 0 and items or nil, alive = rec ~= nil, busy = (rec and rec.job ~= nil) or nil,
    crafting = (rec and rec.crafting) or nil, keep_busy = chat.keep_busy(id) or nil, name = rec and rec.name or nil,
    surface = rec and rec.entity and rec.entity.valid and rec.entity.surface.name or nil,
    autopilot = autopilot.active(id, rec) or nil, keep_busy_state = ks, keep_busy_reason = ks and kr or nil, build_log = autopilot.log(rec, tonumber(req.build_after) or 0),
    -- The app offers the cheat tools only while this is on too (the mod refuses them anyway).
    cheats_allowed = settings.global["ai-engineer-allow-cheats"].value == true}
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
  -- (The app sends the lines of a round together, one note each.)
  if player and id then
    for line in tostring(req.text or ""):gmatch("[^\n]+") do gui.note(id, line) end
  end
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

return M
