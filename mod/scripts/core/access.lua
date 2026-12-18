-- Who may talk to, use or select an engineer, and app ownership (split from util.lua).
local event_queue = require("scripts.core.event_queue")

local M = {}

-- Names in a map-setting list ("alice, Bob carol"), lowercased.
local function name_set(text)
  local set = {}
  for name in tostring(text or ""):gmatch("[^,%s]+") do set[name:lower()] = true end
  return set
end

-- Whether `player` may talk to (and be given items by) the engineer of `owner`, from the map settings,
-- read every time so admins can change them mid-game. The owner always may; the blacklist always wins.
-- The same for every model, local or API.
function M.may_talk(owner, player)
  if player.index == owner then return true end
  local s = settings.global
  local name = player.name:lower()
  if name_set(s["ai-engineer-blacklist"].value)[name] then return false end
  local access = s["ai-engineer-access"].value
  if access == "owner" then return false end
  if access == "everyone" then return true end
  return name_set(s["ai-engineer-whitelist"].value)[name] == true
end

-- Whether `player` may use engineer `rec` (talk to it, hand it things, watch its tasks): the policy of the plan, read every time:
-- its owner always; the blacklist denies anyone else; a player its owner assigned to it (`storage.grants[id][player]`) even with
-- the access setting at Owner only; then the access setting's whitelist or everyone.
function M.may_use(rec, player)
  if not rec then return false end
  if player.index == rec.owner then return true end
  if name_set(settings.global["ai-engineer-blacklist"].value)[player.name:lower()] then return false end
  if ((storage.grants or {})[rec.id] or {})[player.index] then return true end
  return M.may_talk(rec.owner, player)
end

-- The model an owner's new engineers start with (the default their app published), or nil.
function M.default_model(owner)
  for app, index in pairs(storage.apps) do
    if index == owner then return ((storage.models or {})[app] or {}).default end
  end
  return nil
end

-- Whether `owner` (a player index) has an app paired.
function M.owns_app(owner)
  for _, index in pairs(storage.apps) do if index == owner then return true end end
  return false
end

-- The engineer a player has selected: any they may use is kept in `storage.selected[player]`, but their own (`owned_selected`)
-- is what their owner's controls address: the selected one when it is theirs, else their first.
function M.owned_selected(index)
  local sel = (storage.selected or {})[index]
  local rec = sel and storage.engineers[sel]
  if rec and rec.owner == index then return sel end
  return event_queue.first_engineer(index)
end

-- A player by name or index: a real one, or, in a test world, one made with the test_player op (no player needs to exist).
function M.find_player(text)
  local number = tonumber(text)
  for _, p in pairs(storage.test_players or {}) do
    if p.name:lower() == tostring(text):lower() or p.index == number then return p end
  end
  local p = game.get_player(tostring(text))
  if not p and number and number >= 1 then p = game.get_player(number) end
  return p
end

return M
