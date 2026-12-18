-- Pairing and ownership: which app belongs to which owner, its pairing generation, who an engineer-scope call is for, and the one ops table the op files fill.
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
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

-- The app's owner index and player. Index 0 is the player-less test owner (see test_spawn).
local function owner_of(app)
  local owner = type(app) == "string" and storage.apps[app]
  if not owner then return nil end
  local player = locate.player_of(owner)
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

-- The player's own engineer while it is in the world, and its id (the first one: an app drives one per owner for now).
local function own_engineer(player)
  return engineer.get(util.owned_selected(player.index))
end


M.owns_app = util.owns_app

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

-- The surface a request names, nil when it names none; a name that doesn't exist fails.
local function named_surface(name)
  if name == nil then return nil end
  local surface = game.surfaces[name]
  if not surface then util.fail("No surface " .. tostring(name) .. "; create it first") end
  return surface
end

M.ops = {}
M.ai_turn = ai_turn
M.owner_of = owner_of
M.engineer_of = engineer_of
M.scoped = scoped
M.app_of = app_of
M.new_pairing = new_pairing
M.pairing_of = pairing_of
M.unbind = unbind
M.bind = bind
M.only_waiting = only_waiting
M.named_surface = named_surface
M.own_engineer = own_engineer
M.PROTOCOL = PROTOCOL

return M
