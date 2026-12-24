-- An owner's engineers: creating, removing and assigning them, who may use which, and the
-- selection a viewer addresses. The /ai commands, the chat window's picker and its buttons are all this module's `command` and
-- `gui_action`, so they behave alike (and the game test can exercise them without a window). Everything it tells a player is a
-- locale key under [ai-engineer-roster].
local util = require("scripts.core.util")
local names = require("scripts.core.names")
local proto = require("scripts.core.proto")
local locate = require("scripts.core.where")
local engineer = require("scripts.crew.engineer")
local ship = require("scripts.crew.ship")
local crafts = require("scripts.job.crafts")
local memory = require("scripts.crew.memory")
local gui = require("scripts.ui.gui")
local jobs = require("scripts.job.jobs")
local pollution = require("scripts.auto.pollution")
local autopilot = require("scripts.auto.autopilot")
local goals = require("scripts.production.goals")
local director = require("scripts.ui.director")
local marks = require("scripts.crew.marks")
local M = {}

local MAX_NAME = 30
local CONFIRM_TICKS = 180 -- the remove button's second click comes within this

local function L(key, ...) return {"ai-engineer-roster." .. key, ...} end

-- Engineers one player may have: the map setting (1-8, default 3). Dead and offline ones count; assigned ones don't.
function M.cap()
  return settings.global["ai-engineer-max-per-player"].value
end

local name_of = require("scripts.core.access").name_of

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

M.selected = engineer.selected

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
  if not (rec and util.may_use(rec, player)) then return false, L("not-usable", tostring(id)) end
  storage.selected = storage.selected or {}
  storage.selected[player.index] = id
  follow(player, id)
  if rec.owner ~= player.index then return true, L("selected-guest", M.label(rec)) end
  return true, L("selected", M.label(rec))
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

-- The windows (every viewer's) drawn again after the roster changed: the pickers list what each may use now.
local function changed()
  gui.rebuild_all()
end

-- Makes `player`'s next engineer. The owner needs an app (it is what plays them), and fewer than the cap.
function M.create(player, name)
  if not util.owns_app(player.index) then return false, L("no-app") end
  local owned = util.engineer_ids(player.index)
  if #owned >= M.cap() then return false, L("cap", #owned, M.cap()) end
  name = names.clean(name)
  if #name > MAX_NAME then return false, L("name-long", MAX_NAME) end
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
  -- (It starts with the model its owner's app has as the default: its own from now on, whatever the default becomes.)
  local default = util.default_model(player.index)
  if default then rec.model = {active = default} end
  storage.selected = storage.selected or {}
  storage.selected[player.index] = rec.id
  follow(player, rec.id)
  gui.log(rec.id, "AI Engineer", L("created-log", M.label(rec)))
  changed()
  return true, L("made", M.label(rec), rec.id)
end

-- Where what a removed engineer carries goes: its owner's inventory when they are in the game on the same surface, else nothing
-- (it is put down where it stood). Replaceable by tests.
function M.destination(rec)
  local e = rec.entity
  local owner = locate.owner_player(rec)
  local body = owner and owner.valid and owner.connected and owner.character
  if body and body.valid and e and e.valid and body.surface == e.surface then return body.get_main_inventory() end
  return nil
end

-- Puts every item of `stack` into inventory `dest` with the game's own stack transfer (health, durability, equipment grids,
-- tags and the inventories of item-with-inventory items travel with it). True when nothing is left in `stack`.
local function transfer(dest, stack)
  for i = 1, #dest do
    local slot = dest[i]
    if not stack.valid_for_read then return true end
    if slot.valid_for_read and slot.name == stack.name and slot.count < slot.prototype.stack_size then slot.transfer_stack(stack) end
  end
  while stack.valid_for_read do
    local empty = dest.find_empty_stack(stack.name)
    if not empty then return false end
    if not empty.transfer_stack(stack) and stack.valid_for_read then return false end
  end
  return true
end

-- Puts `stack` on the ground where the engineer stood (by script: the body goes in this same tick), verified: true only when items for all of it exist (those made by a failed
-- try are taken away again, so nothing is duplicated). Replaceable by tests.
function M.spill(e, stack)
  local count = stack.count
  local made = e.surface.spill_item_stack{position = e.position, stack = stack, enable_looted = false, allow_belts = false}
  local got = 0
  for _, item in ipairs(made or {}) do if item.valid then got = got + item.stack.count end end
  if got >= count then return true end
  for _, item in ipairs(made or {}) do if item.valid then item.destroy() end end
  return false
end

-- Hands what an engineer carries back (its owner's inventory, else the ground), queued craft ingredients first. Returns the
-- counts, or nil and how many stacks couldn't be placed anywhere: then nothing is lost, the engineer keeps those.
local function hand_back(rec, forced)
  local e = rec.entity
  local carried, spilled, stuck = 0, 0, 0
  -- Queued crafts: cancelling them gives the ingredients back to its inventory (native); one that can't be cancelled is stuck.
  crafts.cancel(rec, "all")
  if crafts.busy(rec) then return nil, crafts.size(rec) end
  local dest = forced or M.destination(rec)
  for _, kind in ipairs({defines.inventory.character_main, defines.inventory.character_guns, defines.inventory.character_ammo,
      defines.inventory.character_armor, defines.inventory.character_trash}) do
    local inv = e.get_inventory(kind)
    for i = 1, inv and #inv or 0 do
      local stack = inv[i]
      if stack.valid_for_read then
        local count = stack.count
        if dest and transfer(dest, stack) then
          carried = carried + count
        elseif stack.valid_for_read then
          -- (Whatever the transfer left stays in the stack, whole: on the ground, or kept with the engineer.)
          local left = stack.count
          carried = carried + (count - left)
          if M.spill(e, stack) then
            stack.clear()
            spilled = spilled + left
          else
            stuck = stuck + 1
          end
        else
          carried = carried + count
        end
      end
    end
  end
  if stuck > 0 then return nil, stuck end
  return {carried = carried, spilled = spilled}
end

-- A removed engineer, for good: its turn and job stop, what it carries comes back to the owner (what can't is put down where it
-- stood), its reservations, planner places, camera and chat go; what it built stays. Returns a summary, or nil and how many stacks
-- couldn't be put anywhere (then nothing is deleted: the engineer stays).
function M.remove_engineer(id, forced)
  local rec = storage.engineers[id]
  if not rec then return nil, 0 end
  local e = rec.entity
  local carried, spilled = 0, 0
  ship.release(rec) -- (a schedule stop it asked for on a ship goes with it)
  if jobs.restore_aim then jobs.restore_aim(rec) end -- (a spidertron's targeting it switched: as its owner had it)
  if e and e.valid then
    jobs.cancel(rec)
    local summary, stuck = hand_back(rec, forced)
    if not summary then return nil, stuck end
    carried, spilled = summary.carried, summary.spilled
  end
  -- (Whatever its body, dead or alive: the drills it paused for the nests start again, its job and orders go.)
  pollution.release(rec)
  rec.remind, rec.starter, rec.held_order = nil, nil, nil
  -- Whoever films it is let go first (a viewer in spectator mode gets their character back).
  director.engineer_removed(id)
  marks.release(rec)
  -- Its marks in the world and on the map.
  for _, key in ipairs({"label", "marker", "marker_name"}) do
    if rec[key] and rec[key].valid then rec[key].destroy() end
  end
  if e and e.valid then
    if storage.slot_roles then storage.slot_roles[e.unit_number] = nil end -- (kit_roles' list for this body)
    if storage.arm_priority then storage.arm_priority[e.unit_number] = nil end -- (and what it armed against)
    e.destroy()
  end
  -- Its farms' wood arms stay in the world: switched back on while their goals can still be read.
  for _, goal in ipairs(goals.list(id)) do
    if goal.farm and goals.farm_release then goals.farm_release(goal) end
  end
  -- The records of everything it had (its conversation, queue, goals, milestones, pings, keep-busy, turn and events).
  for _, key in ipairs({"goals", "tasks", "milestones", "pings", "chat_log", "keep_busy", "ai_turn", "status", "grants", "event_lost", "request_points", "request_since", "msg_tick", "hands_off"}) do
    if storage[key] then storage[key][id] = nil end
  end
  for _, key in ipairs({"far_look", "far_told"}) do
    local kept = storage.base_supply and storage.base_supply[key]
    if kept then kept[id] = nil end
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
  for player, sel in pairs(storage.selected or {}) do if sel == id then storage.selected[player] = nil end end
  for player, sel in pairs(storage.chat_guest or {}) do if sel == id then storage.chat_guest[player] = nil end end
  for _, c in pairs((storage.world_dynamic or {})) do
    for _, by_surface in pairs(c) do
      for ckey in pairs(by_surface) do if ckey:match("|" .. id .. "$") then by_surface[ckey] = nil end end
    end
  end
  storage.engineers[id] = nil
  storage.engineer_order = nil
  autopilot.milestones.forget(id)
  -- Its reservations are gone: the layout index is made again and every surface's revision moves, so no cached box of its plans
  -- is believed.
  storage.layout_index = nil
  for _, surface in pairs(game.surfaces) do goals.bump(surface.name) end
  changed()
  return {carried = carried, spilled = spilled}
end

-- `player` removes engineer `id` of theirs. `confirmed`: the command's word or the button's second click.
function M.remove(player, id, confirmed)
  local rec = storage.engineers[id]
  if not rec then return false, L("no-engineer", tostring(id)) end
  if rec.owner ~= player.index then return false, L("only-owner-remove", name_of(rec.owner), M.label(rec)) end
  if not confirmed then return false, L("remove-confirm", M.label(rec), id) end
  local label = M.label(rec)
  local result, stuck = M.remove_engineer(id)
  if not result then return false, L("remove-failed", label, stuck) end
  gui.rebuild_all()
  if result.spilled > 0 then return true, L("removed-dropped", label, result.carried, result.spilled) end
  return true, L("removed", label, result.carried)
end

-- `owner` lets player `who` (a name or index) use engineer `id`: chat and watch, never control. Returns ok and what to tell.
function M.assign(player, id, who)
  local rec = storage.engineers[id]
  if not rec then return false, L("no-engineer", tostring(id)) end
  if rec.owner ~= player.index then return false, L("only-owner-assign", name_of(rec.owner), M.label(rec)) end
  local target = util.find_player(who)
  if not target then return false, L("no-player", tostring(who)) end
  if target.index == rec.owner then return false, L("already-yours") end
  if (storage.grants or {})[id] and storage.grants[id][target.index] then return false, L("already-assigned", target.name, M.label(rec)) end
  storage.grants = storage.grants or {}
  storage.grants[id] = storage.grants[id] or {}
  storage.grants[id][target.index] = true
  jobs.clear_direct(rec)
  memory.refresh_all() -- (a guest's standing orders count again)
  if target.print then target.print(L("assigned-you", player.name, M.label(rec), id)) end
  changed()
  if not util.may_use(rec, target) then return true, L("assigned-blacklisted", M.label(rec), target.name) end
  return true, L("assigned", M.label(rec), target.name)
end

function M.unassign(player, id, who)
  local rec = storage.engineers[id]
  if not rec then return false, L("no-engineer", tostring(id)) end
  if rec.owner ~= player.index then return false, L("only-owner-unassign", name_of(rec.owner), M.label(rec)) end
  local target = util.find_player(who)
  if not (target and (storage.grants or {})[id] and storage.grants[id][target.index]) then
    return false, L("not-assigned", tostring(who), M.label(rec))
  end
  storage.grants[id][target.index] = nil
  jobs.clear_direct(rec)
  if next(storage.grants[id]) == nil then storage.grants[id] = nil end
  memory.refresh_all() -- (their standing orders are hidden unless the settings still let them talk to it)
  -- (Their window and selection end at their next look: gui.revalidate, M.selected; every picker is drawn again.)
  changed()
  gui.revalidate(target)
  return true, L("took-back", M.label(rec), target.name)
end

-- /ai list: what `player` may use, and how.
function M.list(player)
  local lines = {}
  local chosen = M.selected(player)
  for _, id in ipairs(M.accessible(player)) do
    local rec = storage.engineers[id]
    local how = rec.owner == player.index and "yours" or ((storage.grants or {})[id] or {})[player.index] and "assigned" or "settings"
    local away = not (rec.entity and rec.entity.valid)
    lines[#lines + 1] = L("list-row", id == chosen and ">" or " ", id, M.label(rec), L("how-" .. how), away and L("away") or "")
  end
  if #lines == 0 then return {L("list-none")} end
  lines[#lines + 1] = L("list-cap", M.cap(), #util.engineer_ids(player.index))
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

-- The color names the game's /color takes (its player-color presets; no runtime list of them exists), alpha as a player's.
local COLORS = {
  default = {0.869, 0.5, 0.130}, red = {0.815, 0.024, 0}, green = {0.093, 0.768, 0.172}, blue = {0.155, 0.540, 0.898},
  orange = {0.869, 0.5, 0.130}, yellow = {0.835, 0.666, 0.077}, pink = {0.929, 0.386, 0.514}, purple = {0.485, 0.111, 0.659},
  white = {0.8, 0.8, 0.8}, black = {0.1, 0.1, 0.1}, gray = {0.4, 0.4, 0.4}, brown = {0.3, 0.117, 0}, cyan = {0.275, 0.755, 0.712},
  acid = {0.559, 0.761, 0.157},
}

-- A color as /color takes it: a name, or `r g b [a]` (each 0-1, or 0-255 when any is above 1). `words`: what follows "color".
-- Nil when it isn't one (the text is then a message for the engineer).
local function parse_color(words)
  if #words == 1 then
    local c = COLORS[words[1]:lower()]
    return c and {r = c[1], g = c[2], b = c[3], a = 0.5} or nil
  end
  if #words < 3 or #words > 4 then return nil end
  local n, top = {}, 0
  for i, w in ipairs(words) do
    n[i] = tonumber(w)
    if not n[i] or n[i] < 0 or n[i] > 255 then return nil end
    top = math.max(top, n[i])
  end
  local scale = top > 1 and 255 or 1
  return {r = n[1] / scale, g = n[2] / scale, b = n[3] / scale, a = (n[4] or scale) / scale}
end

-- /ai color <color>: the selected engineer's body color (its owner only).
function M.color(player, color)
  local id = M.selected(player)
  local rec = id and storage.engineers[id]
  if not rec then return L("list-none") end
  if rec.owner ~= player.index then return L("only-owner-color", name_of(rec.owner), M.label(rec)) end
  engineer.set_color(rec, color)
  return L("colored", M.label(rec))
end

-- The /ai roster commands. Returns the lines to show, or nil when `text` is not one of them (it is a message for the engineer):
-- list, select <id>, create ["name"], remove <id> confirm, assign <id> <player>, unassign <id> <player>.
function M.command(player, text)
  local words = {}
  for w in text:gmatch("%S+") do words[#words + 1] = w end
  local verb = (words[1] or ""):lower()
  if verb == "list" and #words == 1 then return M.list(player) end
  if verb == "select" and #words == 2 then
    local id = parse_id(player, words[2])
    if not id then return {L("not-usable", words[2])} end
    return {select(2, M.select(player, id))}
  end
  if verb == "color" then
    local rest = {}
    for i = 2, #words do rest[#rest + 1] = words[i] end
    local color = parse_color(rest)
    if color then return {M.color(player, color)} end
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
-- assign or unassign (`arg` the player's name), select (`arg` an id). `id`: the engineer the window DISPLAYS (every control and
-- every confirmation is bound to it, never to whatever is selected by the time of the click). Returns what to tell the player.
function M.gui_action(player, action, arg, id)
  if action == "select" then return select(2, M.select(player, tonumber(arg))) end
  if action == "create" then return select(2, M.create(player, arg)) end
  local rec = id and storage.engineers[id]
  if not rec then return L("no-engineer", tostring(id)) end
  if rec.owner ~= player.index then return L("only-owner-" .. action, name_of(rec.owner), M.label(rec)) end
  if action == "remove" then
    storage.remove_armed = storage.remove_armed or {}
    local armed = storage.remove_armed[player.index]
    if armed and armed.id == id and game.tick - armed.tick <= CONFIRM_TICKS then
      storage.remove_armed[player.index] = nil
      return select(2, M.remove(player, id, true))
    end
    storage.remove_armed[player.index] = {id = id, tick = game.tick}
    return L("click-again", M.label(rec))
  end
  if action == "assign" then return select(2, M.assign(player, id, arg)) end
  if action == "unassign" then return select(2, M.unassign(player, id, arg)) end
  return ""
end

-- A chest of the body's force beside it, for what a removed player's engineer carries (made by script: whoever could build one is gone;
-- replaceable by tests): of the game's plain chests the one that holds most among those with room to stand. Nil when none has.
function M.rescue_chest(e)
  local chests = {}
  for _, item in ipairs(proto.placing("container")) do chests[#chests + 1] = prototypes.item[item].place_result end
  table.sort(chests, function(a, b)
    local x, y = a.get_inventory_size(defines.inventory.chest) or 0, b.get_inventory_size(defines.inventory.chest) or 0
    if x ~= y then return x > y end
    return a.name < b.name
  end)
  for _, chest in ipairs(chests) do
    local pos = e.surface.find_non_colliding_position(chest.name, e.position, 12, 0.5)
    if pos then return e.surface.create_entity{name = chest.name, position = pos, force = e.force} end
  end
end

-- Says that an engineer whose things could be put nowhere stays, and where (replaceable by tests).
function M.stranded(rec)
  local e = rec.entity
  if not (e and e.valid) then return end
  e.force.print(L("stranded", M.label(rec), "[gps=" .. math.floor(e.position.x) .. "," .. math.floor(e.position.y) .. "," .. e.surface.name .. "]"))
end

-- A removed player: their engineers go, by the same cleanup as a removal and in id order (what they carried is put down where it
-- stood), what was assigned to them is taken back, their selection ends, and every window is drawn again.
function M.player_removed(index)
  for _, id in ipairs(util.engineer_ids(index)) do
    local ok = M.remove_engineer(id)
    -- Nothing could be put down: what it carries goes into a chest of its force at the body's spot (more of them while stacks
    -- are left), verified like any hand-back; never cleared. If even that fails, the engineer stays, whole.
    for _ = 1, 4 do
      if ok then break end
      local rec = storage.engineers[id]
      local chest = rec and rec.entity and rec.entity.valid and M.rescue_chest(rec.entity)
      if not chest then break end
      ok = M.remove_engineer(id, chest.get_inventory(defines.inventory.chest))
    end
    if not ok then M.stranded(storage.engineers[id]) end
  end
  for _, who in pairs(storage.grants or {}) do who[index] = nil end
  for id, who in pairs(storage.grants or {}) do if next(who) == nil then storage.grants[id] = nil end end
  if storage.selected then storage.selected[index] = nil end
  if storage.remove_armed then storage.remove_armed[index] = nil end
  gui.rebuild_all()
end

-- The window draws its picker from here (gui.lua can't require this module: it requires gui).
gui.picker_source = M.picker

return M
