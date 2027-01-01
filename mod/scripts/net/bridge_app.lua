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
  -- confirmed, an engineer's own model, stays. The cheats setting its polls sent goes too.)
  local owner = storage.apps[app]
  for _, id in ipairs(owner and util.engineer_ids(owner) or {}) do
    engineer.offers_cheats(id, false)
    local own = storage.engineers[id].model
    if own then own.request, own.pending = nil, nil end
  end
  storage.apps[app] = nil
  -- (Its codes not taken yet go too: a released app asks for a new one.)
  for code, pending in pairs(storage.pairing) do
    if pending.app == app then storage.pairing[code] = nil end
  end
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

-- The code `app` waits with, one an app, and whether it was taken now; nil for a paired app that asks to keep one.
-- `keep` (0.2.80's app and terminal): the code that stands, by the game's clock, is the answer, and `code` is taken only when
-- none does. Without it (0.2.79's app) `code` replaces the one waiting.
function M.offer_code(app, code, keep)
  if keep and storage.apps[app] then return nil end
  for waiting, pending in pairs(storage.pairing) do
    if pending.app == app then
      if keep and game.tick - pending.tick <= PAIRING_TICKS then return waiting, false end
      storage.pairing[waiting] = nil
    end
  end
  storage.pairing[code] = {app = app, tick = game.tick}
  return code, true
end

-- The only app waiting to pair (its code), and how many wait: nil when none or several are.
local function only_waiting()
  local found, count = nil, 0
  for code, pending in pairs(storage.pairing) do
    if game.tick - pending.tick <= PAIRING_TICKS then
      found, count = code, count + 1
    end
  end
  return count == 1 and found or nil, count
end

-- Wrong codes a player may try in one code window: a six-digit code isn't to be found by trying them all.
local MAX_WRONG_CODES = 5

-- The code `/ai-pair [code]` takes, or the message that says why not. With no code, only an admin who is the only player
-- connected and only one app waiting: with others around, the waiting app may be someone else's (taking it would hand them
-- this player's engineer and the app owner's models). `present`: the connected players (default: the game's).
function M.pair_code(player, code, present)
  present = present or game.connected_players
  if not code then
    if not (player.admin and #present == 1 and present[1].index == player.index) then return nil, {"ai-engineer-chat.pair-need-code"} end
    local waiting, count = only_waiting()
    if not waiting then return nil, {count > 1 and "ai-engineer-chat.pair-need-code" or "ai-engineer-chat.pair-none-waiting"} end
    return waiting
  end
  storage.pair_fails = storage.pair_fails or {}
  local fails = storage.pair_fails[player.index]
  if fails and game.tick - fails.tick > PAIRING_TICKS then fails = nil end
  if fails and fails.count >= MAX_WRONG_CODES then return nil, {"ai-engineer-chat.pair-locked"} end
  local pending = storage.pairing[code]
  if not pending or game.tick - pending.tick > PAIRING_TICKS then
    storage.pair_fails[player.index] = {count = (fails and fails.count or 0) + 1, tick = fails and fails.tick or game.tick}
    return nil, {"ai-engineer-chat.pair-invalid"}
  end
  storage.pair_fails[player.index] = nil
  return code
end

function M.pair(player, code)
  local taken, err = M.pair_code(player, code)
  if not taken then return err end
  local pending = storage.pairing[taken]
  storage.pairing[taken] = nil
  -- One app per owner: drop any older pairing for this player (and stale model data).
  bind(pending.app, player.index)
  local made, fault = pcall(engineer.spawn, player) -- (the first one, the app's: a new body only when it has none)
  if not made then
    if not (type(fault) == "table" and fault.expected) then error(fault, 0) end
    player.print(fault.message) -- (no ground for it here; the app stays paired)
  end
  local id = util.first_engineer(player.index)
  gui.open(player)
  player.print({"ai-engineer-chat.paired-uses-app"})
  if id then
    gui.log(id, "AI Engineer", {"ai-engineer-chat.paired"})
    util.emit(id, "paired", {})
  end
  return nil
end

-- Lets go of `app` (only that one); its owner is told why (a locale key). Engineers stay in the world with their owner.
local function release(app, reason)
  local owner = storage.apps[app]
  unbind(app)
  local player = owner and locate.player_of(owner)
  if player and player.valid then player.print({reason}) end
end

-- `/ai-unpair [player]`: the player's own app; an admin may name another player. Its answer (nil: done).
function M.unpair(player, name)
  local target = player
  if name and name ~= "" then
    target = util.find_player(name)
    if not target then return {"ai-engineer-chat.unpair-unknown", name} end
    if target.index ~= player.index and not player.admin then return {"ai-engineer-chat.unpair-admin-only"} end
  end
  local app = app_of(target.index)
  if not app then return {"ai-engineer-chat.unpair-none", target.name} end
  release(app, target.index == player.index and "ai-engineer-chat.unpaired" or "ai-engineer-chat.unpaired-by-admin")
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
M.bind = bind
M.release = release
M.named_surface = named_surface
M.PROTOCOL = PROTOCOL

return M
