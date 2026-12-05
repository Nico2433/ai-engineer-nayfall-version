-- An owner's engineers (docs/plans/multi-engineer.md step 5): creating, removing and assigning them, who may use which, and the
-- selection a viewer addresses. The /ai commands, the chat window's picker and its buttons are all this module's `command` and
-- `gui_action`, so they behave alike (and the game test can exercise them without a window).
local util = require("scripts.util")
local engineer = require("scripts.engineer")
local gui = require("scripts.gui")
local jobs = require("scripts.jobs")
local pollution = require("scripts.pollution")
local autopilot = require("scripts.autopilot")
local M = {}

local MAX_NAME = 30
local CONFIRM_TICKS = 180 -- the remove button's second click comes within this

-- Engineers one player may have: the map setting (1-8, default 3). Dead and offline ones count; assigned ones don't.
function M.cap()
  return settings.global["ai-engineer-max-per-player"].value
end

local function name_of(owner)
  local p = owner > 0 and util.find_player(owner) or nil
  return p and p.name or ("player " .. owner)
end

-- "owner · #n · name": how a row of the picker, a list and a message call an engineer.
function M.label(rec)
  return name_of(rec.owner) .. " · #" .. (rec.number or 1) .. " · " .. (rec.name or "Engineer")
end

-- The ids of the engineers `player` may use, their own first (by number), then the others' by owner and number.
function M.accessible(player)
  local own, other = {}, {}
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.owner == player.index then own[#own + 1] = id
    elseif util.may_use(rec, player) then other[#other + 1] = id end
  end
  table.sort(other, function(a, b)
    local x, y = storage.engineers[a], storage.engineers[b]
    if x.owner ~= y.owner then return x.owner < y.owner end
    return (x.number or 0) < (y.number or 0)
  end)
  for _, id in ipairs(other) do own[#own + 1] = id end
  return own
end

-- The engineer a viewer addresses, and whether it is theirs: their selection while they may still use it (checked now: a revoked
-- assignment, the blacklist or the setting changing all end it), else their first, else the nearest one they may talk to.
function M.selected(player)
  local sel = (storage.selected or {})[player.index]
  local rec = sel and storage.engineers[sel]
  if rec and util.may_use(rec, player) then return sel, rec.owner == player.index end
  local own = util.first_engineer(player.index)
  if own then return own, true end
  local near = engineer.talk_target(player)
  if near then return near, false end
  return nil, false
end

-- The window of a player follows what they selected: another's engineer opens it as a guest's, their own as theirs.
local function follow(player, id)
  storage.chat_guest = storage.chat_guest or {}
  local rec = storage.engineers[id]
  storage.chat_guest[player.index] = rec and rec.owner ~= player.index and id or nil
  gui.rebuild(player)
end

-- Chooses engineer `id` for `player`. Returns whether it worked and what to tell them.
function M.select(player, id)
  local rec = storage.engineers[id]
  if not (rec and util.may_use(rec, player)) then return false, "There's no engineer " .. tostring(id) .. " you may use. /ai list shows yours." end
  storage.selected = storage.selected or {}
  storage.selected[player.index] = id
  follow(player, id)
  return true, "Now addressing " .. M.label(rec) .. (rec.owner ~= player.index and " (not yours: you can chat and watch, its owner controls it)" or "") .. "."
end

-- The picker as the window draws it: rows `owner · #n · name`, the ids they stand for (in the row's tags, so a choice is read by id
-- and never by position), and the row selected. Nil when there's nothing to pick or manage.
function M.picker(player)
  local ids = M.accessible(player)
  local own = #util.engineer_ids(player.index) > 0 or util.owns_app(player.index)
  if #ids == 0 and not own then return nil end
  local items, sel = {}, nil
  local chosen = M.selected(player)
  for i, id in ipairs(ids) do
    items[i] = M.label(storage.engineers[id])
    if id == chosen then sel = i end
  end
  return {items = items, ids = ids, selected = sel or (#ids > 0 and 1 or 0), owner = own, cap = M.cap(),
    count = #util.engineer_ids(player.index)}
end

-- Makes `player`'s next engineer. The owner needs an app (it is what plays them), and fewer than the cap.
function M.create(player, name)
  if not util.owns_app(player.index) then return false, "Pair the AI Engineer app first (/ai-pair <code>): it is what plays your engineers." end
  local owned = util.engineer_ids(player.index)
  if #owned >= M.cap() then
    return false, "You already have " .. #owned .. " engineers, the most one player may have (map setting: engineers per player " .. M.cap() .. ")."
  end
  name = (name or ""):gsub("[%[%]%c]", ""):match("^%s*(.-)%s*$")
  if #name > MAX_NAME then return false, "That name is too long (" .. MAX_NAME .. " characters max)." end
  local n = #owned + 1
  if name == "" then name = player.name .. "'s engineer" .. (n > 1 and (" " .. n) or "") end
  -- Beside the owner's first engineer that is in the world (else their character, else the first surface's spawn).
  local surface, near
  for _, id in ipairs(owned) do
    local rec = storage.engineers[id]
    if rec.entity and rec.entity.valid then surface, near = rec.entity.surface, rec.entity.position break end
  end
  local character = player.character
  if not near and character and character.valid then surface, near = character.surface, character.position end
  surface = surface or game.surfaces[1]
  local force = player.force or game.forces.player
  near = near or force.get_spawn_position(surface)
  local rec = engineer.create(player.index, surface, force, near, player.color or {1, 1, 1}, name)
  storage.selected = storage.selected or {}
  storage.selected[player.index] = rec.id
  follow(player, rec.id)
  gui.log(rec.id, "AI Engineer", "Created: " .. M.label(rec) .. ". Its app session starts by itself.")
  return true, "Made " .. M.label(rec) .. " (id " .. rec.id .. ")."
end

-- A removed engineer, for good: its turn and job stop, what it carries comes back to the owner (what doesn't fit is spilled where it
-- stood, queued craft ingredients included), its reservations, planner places and chat go; what it built stays. Returns a summary.
function M.remove_engineer(id)
  local rec = storage.engineers[id]
  if not rec then return nil end
  local e = rec.entity
  local carried, spilled = 0, 0
  if e and e.valid then
    jobs.cancel(rec)
    jobs.drop_starter(rec, true)
    pollution.release(rec) -- (drills it paused for the nests start again)
    rec.remind, rec.starter, rec.held_order = nil, nil, nil
    -- Queued crafts: cancelling them gives the ingredients back to its inventory (native), then everything below.
    while e.crafting_queue_size > 0 do
      local item = e.crafting_queue[e.crafting_queue_size]
      e.cancel_crafting{index = item.index, count = item.count}
    end
    local owner = rec.owner > 0 and game.get_player(rec.owner) or nil
    local target = owner and owner.valid and owner.connected and owner.character and owner.character.valid
      and owner.character.surface == e.surface and owner.character or nil
    local dest = target and target.get_main_inventory() or nil
    for _, kind in ipairs({defines.inventory.character_main, defines.inventory.character_guns, defines.inventory.character_ammo,
        defines.inventory.character_armor, defines.inventory.character_trash}) do
      local inv = e.get_inventory(kind)
      for i = 1, inv and #inv or 0 do
        local stack = inv[i]
        if stack.valid_for_read then
          local count = stack.count
          local moved = dest and dest.insert(stack) or 0
          if moved >= count then
            stack.clear()
            carried = carried + count
          else
            carried = carried + moved
            if moved > 0 then stack.count = count - moved end
            spilled = spilled + (count - moved)
            e.surface.spill_item_stack{position = e.position, stack = stack, enable_looted = false, allow_belts = false}
            stack.clear()
          end
        end
      end
    end
  end
  -- Its marks in the world and on the map.
  for _, key in ipairs({"label", "marker", "marker_name"}) do
    if rec[key] and rec[key].valid then rec[key].destroy() end
  end
  if e and e.valid then e.destroy() end
  -- The records of everything it had (its conversation, queue, goals, milestones, pings, keep-busy, turn and events).
  for key, tbl in pairs({goals = true, tasks = true, milestones = true, pings = true, chat_log = true, keep_busy = true, ai_turn = true,
      status = true, grants = true, event_lost = true}) do
    if storage[key] then storage[key][id] = nil end
  end
  local events = storage.events or {}
  for i = #events, 1, -1 do
    if events[i].engineer == id then table.remove(events, i) end
  end
  for req, r in pairs(storage.path_requests or {}) do
    if r == rec then storage.path_requests[req] = nil end
  end
  local q = (storage.outpost_turn or {}).q or {}
  for i = #q, 1, -1 do
    if tostring(q[i][1]):match("^" .. id .. ":") then table.remove(q, i) end
  end
  for _, tbl in ipairs({storage.cams or {}, storage.timelapses or {}}) do
    for k, c in pairs(tbl) do if c.engineer == id then tbl[k] = nil end end
  end
  for player, sel in pairs(storage.selected or {}) do if sel == id then storage.selected[player] = nil end end
  for player, sel in pairs(storage.chat_guest or {}) do if sel == id then storage.chat_guest[player] = nil end end
  for key, c in pairs((storage.world_dynamic or {})) do
    for _, by_surface in pairs(c) do
      for ckey in pairs(by_surface) do if ckey:match("|" .. id .. "$") then by_surface[ckey] = nil end end
    end
  end
  storage.engineers[id] = nil
  storage.engineer_order = nil
  autopilot.milestones.forget(id)
  util.roster_changed()
  return {carried = carried, spilled = spilled}
end

-- `player` removes engineer `id` of theirs. `confirmed`: the command's word or the button's second click.
function M.remove(player, id, confirmed)
  local rec = storage.engineers[id]
  if not rec then return false, "There's no engineer " .. tostring(id) .. "." end
  if rec.owner ~= player.index then return false, "Only " .. name_of(rec.owner) .. " can remove " .. M.label(rec) .. "." end
  if not confirmed then
    return false, "Removing " .. M.label(rec) .. " is for good (what it carries comes back to you, what it built stays): /ai remove " .. id .. " confirm."
  end
  local label = M.label(rec)
  local result = M.remove_engineer(id)
  gui.rebuild_all()
  return true, "Removed " .. label .. ": " .. result.carried .. " items returned" .. (result.spilled > 0 and (", " .. result.spilled .. " dropped where it stood") or "") .. "."
end

-- `owner` lets player `who` (a name or index) use engineer `id`: chat and watch, never control. Returns ok and what to tell.
function M.assign(player, id, who)
  local rec = storage.engineers[id]
  if not rec then return false, "There's no engineer " .. tostring(id) .. "." end
  if rec.owner ~= player.index then return false, "Only " .. name_of(rec.owner) .. " can assign " .. M.label(rec) .. "." end
  local target = util.find_player(who)
  if not target then return false, "There's no player " .. tostring(who) .. "." end
  if target.index == rec.owner then return false, "It is already yours." end
  if (storage.grants or {})[id] and storage.grants[id][target.index] then return false, target.name .. " already has " .. M.label(rec) .. "." end
  storage.grants = storage.grants or {}
  storage.grants[id] = storage.grants[id] or {}
  storage.grants[id][target.index] = true
  util.roster_changed()
  if target.print then target.print(player.name .. " assigned you " .. M.label(rec) .. ": /ai select " .. id .. " to talk to it.") end
  local blocked = util.may_use(rec, target) and "" or (" (" .. target.name .. " is on the blacklist: it takes no effect)")
  return true, "Assigned " .. M.label(rec) .. " to " .. target.name .. blocked .. "."
end

function M.unassign(player, id, who)
  local rec = storage.engineers[id]
  if not rec then return false, "There's no engineer " .. tostring(id) .. "." end
  if rec.owner ~= player.index then return false, "Only " .. name_of(rec.owner) .. " can unassign " .. M.label(rec) .. "." end
  local target = util.find_player(who)
  if not (target and (storage.grants or {})[id] and storage.grants[id][target.index]) then
    return false, tostring(who) .. " isn't assigned " .. M.label(rec) .. "."
  end
  storage.grants[id][target.index] = nil
  if next(storage.grants[id]) == nil then storage.grants[id] = nil end
  util.roster_changed()
  -- (Their window and selection end at their next look: gui.revalidate, M.selected.)
  gui.revalidate(target)
  return true, "Took " .. M.label(rec) .. " back from " .. target.name .. "."
end

-- /ai list: what `player` may use, and how.
function M.list(player)
  local lines = {}
  local chosen = M.selected(player)
  for _, id in ipairs(M.accessible(player)) do
    local rec = storage.engineers[id]
    local how = rec.owner == player.index and "yours" or ((storage.grants or {})[id] or {})[player.index] and "assigned to you" or "allowed by the settings"
    local alive = rec.entity and rec.entity.valid and "" or ", not in the world"
    lines[#lines + 1] = (id == chosen and "> " or "  ") .. "id " .. id .. ": " .. M.label(rec) .. " (" .. how .. alive .. ")"
  end
  if #lines == 0 then return {"You can't use any engineer yet. Start the AI Engineer app and /ai-pair <code>."} end
  lines[#lines + 1] = "You may have " .. M.cap() .. " engineers of your own; " .. #util.engineer_ids(player.index) .. " now."
  return lines
end

-- An id as typed: `7`, or `#2` for the player's own second engineer.
local function parse_id(player, word)
  local n = tostring(word or ""):match("^#(%d+)$")
  if n then
    for _, id in ipairs(util.engineer_ids(player.index)) do
      if (storage.engineers[id].number or 0) == tonumber(n) then return id end
    end
    return nil
  end
  return tonumber(word)
end

-- The /ai roster commands. Returns the lines to show, or nil when `text` is not one of them (it is a message for the engineer):
-- list, select <id>, create [name], remove <id> confirm, assign <id> <player>, unassign <id> <player>.
function M.command(player, text)
  local words = {}
  for w in text:gmatch("%S+") do words[#words + 1] = w end
  local verb = (words[1] or ""):lower()
  local function say(ok, msg) return {msg} end
  if verb == "list" and #words == 1 then return M.list(player) end
  if verb == "select" and #words == 2 then
    local id = parse_id(player, words[2])
    if not id then return {"No engineer " .. words[2] .. " of yours. /ai list shows what you may use."} end
    return {select(2, M.select(player, id))}
  end
  -- (A name is quoted: "create a furnace" is a message for the engineer, not a new engineer called "a".)
  if verb == "create" and (#words == 1 or text:match('^create%s+"[^"]+"%s*$')) then
    local name = text:match('^create%s+"([^"]+)"%s*$')
    return {select(2, M.create(player, name))}
  end
  if verb == "remove" and #words >= 2 and #words <= 3 and parse_id(player, words[2]) then
    return {select(2, M.remove(player, parse_id(player, words[2]), (words[3] or ""):lower() == "confirm"))}
  end
  if (verb == "assign" or verb == "unassign") and #words == 3 and parse_id(player, words[2]) then
    local f = verb == "assign" and M.assign or M.unassign
    return {select(2, f(player, parse_id(player, words[2]), words[3]))}
  end
  return nil
end

-- The window's controls (control.lua): `action` is create, remove (a first click arms it; the second within CONFIRM_TICKS removes),
-- assign or unassign (`arg` the player's name), select (`arg` an id). Returns what to tell the player.
function M.gui_action(player, action, arg)
  if action == "select" then return select(2, M.select(player, tonumber(arg))) end
  if action == "create" then return select(2, M.create(player, arg)) end
  local id = util.owned_selected(player.index)
  if action == "remove" then
    storage.remove_armed = storage.remove_armed or {}
    local armed = storage.remove_armed[player.index]
    if armed and armed.id == id and game.tick - armed.tick <= CONFIRM_TICKS then
      storage.remove_armed[player.index] = nil
      return select(2, M.remove(player, id, true))
    end
    storage.remove_armed[player.index] = {id = id, tick = game.tick}
    return "Click remove again to remove " .. (storage.engineers[id] and M.label(storage.engineers[id]) or "it") .. " for good."
  end
  if action == "assign" then return select(2, M.assign(player, id, arg)) end
  if action == "unassign" then return select(2, M.unassign(player, id, arg)) end
  return ""
end

-- A removed player: what was assigned to them is taken back, their selection ends (their engineers stay, as they always did).
function M.player_removed(index)
  for _, who in pairs(storage.grants or {}) do who[index] = nil end
  if storage.selected then storage.selected[index] = nil end
  if storage.remove_armed then storage.remove_armed[index] = nil end
end

-- The window draws its picker from here (gui.lua can't require this module: it requires gui).
gui.picker_source = M.picker

return M
