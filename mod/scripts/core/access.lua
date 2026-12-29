-- Who may talk to, use or select an engineer, and app ownership (split from util.lua).
local event_queue = require("scripts.core.event_queue")
local locate = require("scripts.core.where")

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

-- Whether `rec`'s engineer may work the standing building `entity`: of its force, and not placed by a player who can't use it.
function M.may_work(rec, entity)
  local user = entity.last_user
  return entity.force == rec.entity.force and (user == nil or M.may_use(rec, user))
end

-- Whether the engineer may build `ghost` for its owner: last_user nil (a script or planner mod's ghost, or
-- a player no longer in the save), the owner, or a player allowed to talk to this engineer (may_talk).
function M.ghost_allowed(rec, ghost, by_player)
  local user = ghost.last_user
  if not user then return true end
  if not by_player then return M.may_use(rec, user) end
  local index = user.index
  if by_player[index] == nil then by_player[index] = not not M.may_use(rec, user) end
  return by_player[index]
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

-- A player by name or index (a number is an index, whoever may be called that; a text a name first): a real one, or, in a test world, one made with the test_player op (no player needs to exist).
function M.find_player(text)
  local number, named = tonumber(text), type(text) ~= "number"
  for _, p in pairs(storage.test_players or {}) do
    if named and p.name:lower() == tostring(text):lower() or p.index == number then return p end
  end
  local p = named and game.get_player(tostring(text)) or nil
  if not p and number and number >= 1 then p = game.get_player(number) end
  return p
end

-- Who is asking, certain or not: (player, "owner") when the owner spoke last or nobody did (the player is nil with no owner in the game),
-- (player, "guest") for a guest still here and allowed (`may_use`: assigned, whitelisted or everyone by the setting; the blacklist wins), (nil, "lapsed")
-- when a guest spoke and no longer counts (3 minutes, left, not allowed any more). `rec.speaker` is set by `bind_speaker` when a poll delivers the guest's message
-- and cleared when it delivers one without a guest, so it can't outlive the owner's turn. Callers that need the person tell "lapsed" from "owner".
M.SPEAKER_TICKS = 3 * 3600
function M.asking(rec)
  -- A queued task runs as the one who asked for it when it was queued (`rec.task_asker`, set by tasks.tick around the call): what the newest
  -- message says is another matter by then.
  local ta = rec.task_asker
  if ta then
    if not ta.index then return locate.owner_player(rec), "owner" end
    local g = M.find_player(ta.index)
    if g and g.connected and g.index ~= rec.owner and M.may_use(rec, g) then return g, "guest" end
    return nil, "lapsed"
  end
  local s = rec.speaker
  if not s then return locate.owner_player(rec), "owner" end
  local p = M.find_player(s.index)
  if game.tick - s.tick <= M.SPEAKER_TICKS and p and p.connected and p.index ~= rec.owner and M.may_use(rec, p) then return p, "guest" end
  return nil, "lapsed"
end

-- Who asks now, to be kept with what they ordered, and `fn` run as theirs (pcall): what the newest message says by then is another matter.
function M.asker(rec)
  local p, state = M.asking(rec)
  return {index = state == "guest" and p.index or (state == "lapsed" and -1 or nil)}
end
function M.as(rec, asker, fn, ...)
  -- (Only the table M.asker gives: a walk in an older save kept a player's number under that name.)
  if type(asker) ~= "table" then return pcall(fn, ...) end
  local was = rec.task_asker
  rec.task_asker = asker
  local ok, out = pcall(fn, ...)
  rec.task_asker = was
  return ok, out
end

-- The requester is bound when the app TAKES messages, not when they are sent: `events` are the raw queue events a poll hands to the app in one
-- batch, each message carrying `speaker` (the player index; 0: the owner). The turn that answers the batch is that speaker's. A batch with no
-- message leaves it as it was (a job's event is not a request). A batch mixing speakers goes to the guest, the first one in it: of the
-- two readings that is the one that grants least (a guest's order never runs with the owner's privileges), and nobody's words are dropped.
-- `midturn` (the poll says a turn is running): the app may fold the batch into that running turn, so a guest in it binds at once (least
-- privilege: never the owner's rights for a guest's words); an owner-only batch does not upgrade the binding, it is held in `rec.speaker_next`
-- (the same rule over every batch taken since: any guest wins, the first one) and applied by the first poll that is not mid-turn, the one that
-- starts the next turn. `unanswered` (the poll says a guest's words still wait in the app): an owner-only batch doesn't take them over, the
-- turn that holds both has the guest's rights. Call it on every poll, with no events too.
-- `rec.owner_wrote`: when the owner wrote the last of their messages the app has taken (M.owner_since).
function M.bind_speaker(rec, events, midturn, unanswered)
  local said, guest = false, nil
  local held = rec.speaker_next
  if held then said, guest = true, held.guest end
  for _, ev in ipairs(events) do
    if ev.kind == "message" then
      said = true
      if ev.speaker and ev.speaker ~= 0 and ev.speaker ~= rec.owner then guest = guest or ev.speaker
      else rec.owner_wrote = ev.tick end
    end
  end
  if midturn then
    rec.speaker_next = said and {guest = guest} or nil
    -- The app folds what it takes mid-turn into the running turn (or holds it for the next, if the turn is ending): either way a guest's
    -- words may run now, so the downgrade is immediate; an owner-only batch never upgrades the binding before the next turn.
    if guest then rec.speaker = {index = guest, tick = game.tick} end
    return
  end
  rec.speaker_next = nil
  if not said then return end
  if guest then rec.speaker = {index = guest, tick = game.tick}
  elseif not unanswered then rec.speaker = nil end
end

-- Whether the owner asks, with something they wrote after `tick`: their answer to what happened then.
function M.owner_since(rec, tick)
  return select(2, M.asking(rec)) == "owner" and (rec.owner_wrote or 0) > tick
end

-- The guest's name when a guest asks (nil for the owner), and who it is: "owner", "guest" or "lapsed".
function M.asker_name(rec)
  local p, state = M.asking(rec)
  return state == "guest" and p.name or nil, state
end

-- The engineers `rec` can mean by a name or an id: same force, never itself, with a body, in id order (the same on every peer).
local function mates(rec)
  local out = {}
  for _, id in ipairs(event_queue.engineer_order()) do
    local other = storage.engineers[id]
    if other ~= rec and other.entity and other.entity.valid and other.entity.force == rec.entity.force then out[#out + 1] = other end
  end
  return out
end

local function plain(text)
  return (tostring(text):lower():gsub("\226\128\153", "'"):match("^%s*(.-)%s*$"))
end

-- An engineer by id (a number, "5") or by name ("Bob's engineer", any case): the one record, or nil and, when several carry
-- that name, the list of them (the caller asks for an id then).
function M.find_engineer(rec, text)
  local wanted, found = plain(text), {}
  local id = tonumber(wanted)
  for _, other in ipairs(mates(rec)) do
    if other.id == id or (id == nil and plain(other.name or "") == wanted) then found[#found + 1] = other end
  end
  if #found == 1 then return found[1] end
  return nil, #found > 1 and found or nil
end

-- A player's name; for one who can't be found (or owner 0, the tests'), `fallback`, else "player N".
function M.name_of(index, fallback)
  local p = index > 0 and M.find_player(index) or nil
  return p and p.name or fallback or ("player " .. index)
end

-- Who `rec` could mean, for a failure to find a name: the connected players and the engineers it can reach, said once each.
function M.people_text(rec)
  local players, seen = {}, {}
  for _, p in ipairs(game.connected_players) do players[#players + 1] = p.name; seen[p.index] = true end
  for _, p in pairs(storage.test_players or {}) do
    if p.connected and not seen[p.index] then players[#players + 1] = p.name end
  end
  table.sort(players)
  local engineers = {}
  for _, other in ipairs(mates(rec)) do
    engineers[#engineers + 1] = (other.name or "Engineer") .. " (engineer " .. other.id .. ", owner " .. M.name_of(other.owner, other.owner) .. ")"
  end
  return "Players: " .. (#players > 0 and table.concat(players, ", ") or "none") .. ". Engineers: " ..
    (#engineers > 0 and table.concat(engineers, "; ") or "none") .. "."
end

return M
