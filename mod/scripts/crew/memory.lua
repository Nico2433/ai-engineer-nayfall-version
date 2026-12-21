-- The engineer's memory (the owner's idea): what it should remember between conversations, kept in its record
-- (rec.memory: per engineer, saved with the game, removed with the engineer). Chests the owner designated by
-- role, its vehicles, named places, the ship it travels on, the standing orders it was given and the engineer's own notes. The app shows
-- `M.text` to the model at every turn; the `memory` tool edits it.
-- Upkeep: a chest or vehicle that no longer exists is dropped with a note; a place follows the goal it stands
-- at; an owner's place whose goal or ore is gone is only flagged; notes expire, and the oldest give way.
local names = require("scripts.core.names")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local locate = require("scripts.core.where")
local containers = require("scripts.core.containers")
local gui = require("scripts.ui.gui")
local marks = require("scripts.crew.marks")
local goals = require("scripts.production.goals")
local M = {}

M.ROLES = {kit = "combat gear", build = "building materials", storage = "general surplus", ammo = "ammunition"}
local ROLE_ORDER = {"kit", "build", "storage", "ammo"}
local CHEST_TYPES = containers.CHEST_TYPES
-- Caps: the block is sent with every turn.
local MAX = {chests = 12, vehicles = 6, places = 12, order = 10, note = 8}
local MAX_TEXT, MAX_NAME, MAX_BLOCK = 160, 40, 1000
M.NOTE_TTL = 3 * 60 * 60 * 60 -- (three game hours)
-- A place links to a goal whose site is this near, else to ore this near it.
local LINK_GOAL, LINK_ORE, MOVED = 32, 8, 8
local CHECKS = 4 -- places checked a turn
local VEHICLE_TYPES = {"car", "spider-vehicle"}

local function peek(rec) return rec.memory end
local function store(rec)
  local m = rec.memory or {chests = {}, vehicles = {}, places = {}, entries = {}, next = 1}
  rec.memory = m
  return m
end
local function new_id(m)
  local id = m.next
  m.next = id + 1
  return id
end
local at = geometry.short_text
local function clip(text, max)
  text = tostring(text or ""):gsub("%s+", " "):gsub("^ ", ""):gsub(" $", "")
  if #text <= max then return text end
  -- (Cut between characters, never inside one.)
  local n = max
  while n > 0 and (text:byte(n + 1) or 0) >= 128 and (text:byte(n + 1) or 0) < 192 do n = n - 1 end
  return text:sub(1, n)
end

-- "my tank" and "the tank" are "tank".
local function key_of(name)
  return (tostring(name):lower():gsub("^%s+", ""):gsub("%s+$", ""):gsub("^the%s+", ""):gsub("^my%s+", ""):gsub("^your%s+", ""))
end

local memory_text = require("scripts.crew.memory_text")
local function render(m, rec) return memory_text.render(m, rec, {ship_text = M.ship_text, followed = M.followed, role_order = ROLE_ORDER, max_block = MAX_BLOCK}) end

local function changed(rec) local m = store(rec); m.text = render(m, rec) end
-- The cached text again (the engineer changed surface: what is "here" changed).
function M.changed_text(rec) if rec.memory then changed(rec) end end

-- A guest's order is followed while they may still talk to the engineer: taken away, it is hidden (not deleted: it comes back with the permission).
function M.followed(rec, e)
  if not e.by then return true end
  local p = e.by_index and util.find_player(e.by_index)
  return p ~= nil and util.may_use(rec, p)
end

-- The orders of guests that count now (the cheats are refused while one stands), each {id, by}.
function M.guest_orders(rec)
  local out = {}
  for _, e in ipairs(peek(rec) and rec.memory.entries or {}) do
    if e.kind == "order" and e.by and M.followed(rec, e) then out[#out + 1] = {id = e.id, by = e.by, text = e.text} end
  end
  return out
end

-- The text is written again when who may talk to it changed (roster.assign/unassign, the access settings).
function M.refresh_all()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec and rec.memory then changed(rec) end
  end
end

local GUEST_ORDERS = 3 -- how many orders one engineer takes from guests in all: the owner's room stays theirs

local function add_entry(rec, kind, text, key, by)
  local m = store(rec)
  -- (A newer note about the same thing replaces the older one.)
  if kind == "note" then
    for i = #m.entries, 1, -1 do
      local e = m.entries[i]
      if e.kind == kind and (e.text == text or (key and e.key == key)) then table.remove(m.entries, i) end
    end
  end
  local n, oldest, from_guests = 0, nil, 0
  for i, e in ipairs(m.entries) do
    if e.kind == kind then
      if e.text == text then return e end
      n, oldest = n + 1, oldest or i
      if e.by then from_guests = from_guests + 1 end
    end
  end
  if by and kind == "order" and from_guests >= GUEST_ORDERS then
    util.fail("I already follow " .. from_guests .. " orders from guests: one of them has to be forgotten first (the owner decides)")
  end
  if n >= MAX[kind] then
    if kind == "order" then
      -- (The owner's order takes a guest's place when it is full of them; otherwise it is asked which to forget.)
      local guest
      for i, e in ipairs(m.entries) do if e.kind == "order" and e.by then guest = i break end end
      if by or not guest then util.fail("You already remember " .. n .. " orders: ask your owner which one to forget") end
      table.remove(m.entries, guest)
    else
      table.remove(m.entries, oldest)
    end
  end
  local e = {id = new_id(m), kind = kind, text = text, key = key, tick = game.tick}
  if by then
    local p = util.find_player(by)
    e.by, e.by_index = by, p and p.index or nil
  end
  m.entries[#m.entries + 1] = e
  changed(rec)
  return e
end

-- One line for the owner when somebody else (`by`: a guest's name) set, changed or forgot something the engineer remembers or sent it on a trip:
-- in the engineer's shared window and, since that may be closed, in the owner's game chat. Nothing for the owner's own words.
function M.told(rec, by, text)
  if not by then return end
  local name = rec.name or "Engineer"
  gui.log(rec.id, name, by .. " " .. text)
  local owner = locate.owner_player(rec)
  if owner and owner.connected then owner.print({"", name, ": ", by, " ", text}) end
end

-- What the owner is told in the window when something of theirs stops being valid.
local function tell(rec, text)
  add_entry(rec, "note", text)
  gui.log(rec.id, rec.name or "Engineer", text)
end

-- Chests and vehicles that are gone (mined or destroyed, by anyone) are dropped, and notes past their age.
function M.prune(rec)
  local m = peek(rec)
  if not m then return end
  local gone, dirty = {}, false
  for _, list in ipairs({m.chests, m.vehicles}) do
    for i = #list, 1, -1 do
      local c = list[i]
      if not (c.entity and c.entity.valid) then
        table.remove(list, i)
        table.insert(gone, 1, c)
      end
    end
  end
  for i = #m.entries, 1, -1 do
    local e = m.entries[i]
    if e.kind == "note" and game.tick - e.tick > M.NOTE_TTL then
      table.remove(m.entries, i)
      dirty = true
    end
  end
  for _, c in ipairs(gone) do
    if not c.role then
      for _, e in ipairs(m.entries) do
        if e.kind == "order" and e.vehicle == c.id and e.replace then
          e.pending = {name = c.entity_name, type = c.entity_type, label = c.label, since = game.tick}
          dirty = true
        end
      end
    end
    tell(rec, "Your " .. (c.role and (c.role .. " chest") or (c.label or c.entity_name)) .. " at " .. at(c) ..
      " is gone (mined or destroyed); it's forgotten.")
  end
  if dirty or #gone > 0 then changed(rec) end
end

-- A remembered entity was destroyed (control.lua's on_object_destroyed).
function M.destroyed()
  for _, id in ipairs(util.engineer_order()) do M.prune(storage.engineers[id]) end
end

-- One goal's site, or nil while it has none.
local function site_of(goal) return goal and goal.status ~= "CANCELLED" and goals.site(goal) or nil end

-- A place against what it stands for: it follows its goal (or a newer goal for the same item), and is flagged
-- when the goal or the ore is gone. True when something changed.
local function check_place(rec, p)
  local link = p.link
  if not link then return false end
  local why
  if link.goal then
    local goal = goals.get(rec.id, link.goal)
    if not goal or goal.status == "CANCELLED" then
      goal = nil
      for _, other in ipairs(goals.list(rec.id)) do
        if other.item == link.item and other.surface == p.surface and other.status ~= "CANCELLED" and goals.site(other) then goal = other end
      end
      if goal then link.goal = goal.id else why = "the " .. link.item .. " production there was cancelled" end
    end
    local site = site_of(goal)
    if site and util.distance(site, link.site) > MOVED then
      p.x, p.y = p.x + site.x - link.site.x, p.y + site.y - link.site.y
      link.site = site
      p.gone = why
      return true
    end
  else
    local surface = game.surfaces[p.surface]
    if not surface then why = "that surface is gone"
    elseif surface.count_entities_filtered{name = link.ore, position = {p.x, p.y}, radius = 2 * LINK_ORE, limit = 1} == 0 then
      why = "the " .. link.ore .. " there is mined out"
    end
  end
  if p.gone == why then return false end
  p.gone = why
  if why then gui.log(rec.id, rec.name or "Engineer", "The place \"" .. p.name .. "\" is no longer valid: " .. why .. ".") end
  return true
end

-- Upkeep, a little at a time (control.lua): one engineer a call, a few of its places.
function M.check(rec)
  local m = peek(rec)
  if not m then return end
  M.prune(rec)
  local dirty = false
  for _ = 1, math.min(CHECKS, #m.places) do
    m.cursor = (m.cursor or 0) % #m.places + 1
    dirty = check_place(rec, m.places[m.cursor]) or dirty
  end
  -- (A vehicle's fuel is in the index, so it's written again when it changes.)
  if dirty or #m.vehicles > 0 or m.ship then changed(rec) end
end

function M.tick()
  local order = util.engineer_order()
  if #order == 0 then return end
  storage.memory_turn = (storage.memory_turn or 0) % #order + 1
  local rec = storage.engineers[order[storage.memory_turn]]
  if rec then M.check(rec) end
end

function M.text(rec)
  M.prune(rec)
  local m = peek(rec)
  return m and m.text or nil
end

-- The designated chests of `role` still standing on the engineer's surface, in the order designated.
function M.chests(rec, role)
  M.prune(rec)
  local out = {}
  local surface = rec.entity and rec.entity.valid and rec.entity.surface
  for _, c in ipairs(peek(rec) and rec.memory.chests or {}) do
    if c.role == role and (not surface or c.entity.surface == surface) then out[#out + 1] = c.entity end
  end
  return out
end

-- The first of them (for the combat swap of building items and kit, too), or nil.
function M.chest(rec, role) return M.chests(rec, role)[1] end

-- The role a chest was given, or nil.
function M.role_of(rec, entity)
  for _, c in ipairs(peek(rec) and rec.memory.chests or {}) do
    if c.entity == entity then return c.role end
  end
end

-- Gives the chest a role. A role can have several chests: this one is added beside the others (a chest has one role; designating
-- the same chest again changes it). `opts.name` is optional; `opts.instead` forgets the other chests of that role (only when the
-- owner said "instead").
function M.designate(rec, entity, role, opts)
  if not M.ROLES[role] then util.fail("role must be kit, build, storage or ammo") end
  opts = opts or {}
  M.prune(rec)
  local m = store(rec)
  local c
  for _, other in ipairs(m.chests) do
    if other.entity == entity then c = other end
  end
  local name = opts.name and opts.name ~= "" and clip(opts.name, MAX_NAME) or nil
  if name then
    for _, other in ipairs(m.chests) do
      -- (A chest `instead` is about to replace may give its name to the new one.)
      local replaced = opts.instead and other.role == role
      if other ~= c and not replaced and other.name and key_of(other.name) == key_of(name) then util.fail("Another chest is already called '" .. name .. "'") end
    end
  end
  if opts.instead then
    for i = #m.chests, 1, -1 do
      if m.chests[i].role == role and m.chests[i] ~= c then table.remove(m.chests, i) end
    end
  end
  if not c then
    if #m.chests >= MAX.chests then util.fail("You already have " .. #m.chests .. " chests: forget one first") end
    c = {id = new_id(m), entity = entity, unit = entity.unit_number, x = entity.position.x, y = entity.position.y}
    script.register_on_object_destroyed(entity)
    m.chests[#m.chests + 1] = c
  end
  c.role = role
  c.by = opts.by
  c.name = name or c.name
  changed(rec)
  return c
end

-- How many chests have `role`.
function M.count(rec, role) return #M.chests(rec, role) end

---------------------------------------------------------------------------
-- Which chest for an item: the one place this is decided (arm, stow, the swap of building items, the returns after arming).
---------------------------------------------------------------------------

-- How many of `item` a chest still takes, less what `taken[unit]` ({[item] = n}) was already promised to it: its own room for the
-- item (partial stacks and empty slots), less the slots the other promised items will need.
local function room(chest, item, taken)
  local inv = chest.get_inventory(defines.inventory.chest)
  if not inv then return 0 end
  local mine = (taken and taken[chest.unit_number]) or {}
  local free = inv.get_insertable_count(item)
  local stack = math.max(prototypes.item[item].stack_size or 1, 1)
  for other, n in pairs(mine) do
    free = free - (other == item and n or math.ceil(n / math.max(prototypes.item[other].stack_size or 1, 1)) * stack)
  end
  return math.max(free, 0)
end

-- Where `items` ({{item, count}}) go among `tiers` (lists of chest entities, any role: the caller says which, best first): within a tier
-- each item goes to a chest that already holds it and has room, else to the first with room, nearest the engineer first; what a tier
-- can't take goes on to the next tier. Returns the placements {{item, count, chest}} and what no chest took {{item, count}}; nothing
-- is moved.
function M.store_plan(rec, tiers, items)
  local from = rec.entity.position
  local sorted = {}
  for t, chests in ipairs(tiers) do
    local list = {}
    for _, c in ipairs(chests) do if c and c.valid and c.unit_number then list[#list + 1] = c end end
    table.sort(list, function(a, b)
      local da, db = util.distance(a.position, from), util.distance(b.position, from)
      if da ~= db then return da < db end
      return a.unit_number < b.unit_number
    end)
    sorted[t] = list
  end
  local taken, placed, left = {}, {}, {}
  for _, it in ipairs(items) do
    local want = it.count
    for _, list in ipairs(sorted) do
      -- (Holders first, then the rest, each in distance order.)
      local order = {}
      for _, c in ipairs(list) do if c.get_item_count(it.item) > 0 then order[#order + 1] = c end end
      for _, c in ipairs(list) do if c.get_item_count(it.item) == 0 then order[#order + 1] = c end end
      for _, c in ipairs(order) do
        if want <= 0 then break end
        local n = math.min(want, room(c, it.item, taken))
        if n > 0 then
          placed[#placed + 1] = {item = it.item, count = n, chest = c}
          local t = taken[c.unit_number] or {}
          t[it.item] = (t[it.item] or 0) + n
          taken[c.unit_number] = t
          want = want - n
        end
      end
    end
    if want > 0 then left[#left + 1] = {item = it.item, count = want} end
  end
  return placed, left
end

-- Of `chests` (entities), the ones to visit for `want` ({[item] = count}), fewest stops first: each stop is the chest that can give the
-- most of the kinds still wanted, the nearest (to where the last stop left it, first the engineer) among equals. Chests that give
-- nothing wanted are left out. Nothing is moved.
function M.take_order(rec, chests, want)
  local remaining = {}
  for item, n in pairs(want) do if n > 0 then remaining[item] = n end end
  local pool = {}
  for _, c in ipairs(chests) do if c and c.valid and c.unit_number then pool[#pool + 1] = c end end
  local out, at = {}, rec.entity.position
  while next(remaining) do
    local best, best_score, best_d
    for _, c in ipairs(pool) do
      local score = 0
      for item in pairs(remaining) do if c.get_item_count({name = item, quality = "normal"}) > 0 then score = score + 1 end end
      local d = util.distance(at, c.position)
      if score > 0 and (not best or score > best_score or (score == best_score and (d < best_d or (d == best_d and c.unit_number < best.unit_number)))) then
        best, best_score, best_d = c, score, d
      end
    end
    if not best then break end
    out[#out + 1] = best
    at = best.position
    for i, c in ipairs(pool) do if c == best then table.remove(pool, i) break end end
    for item, n in pairs(remaining) do
      local left = n - best.get_item_count({name = item, quality = "normal"})
      remaining[item] = left > 0 and left or nil
    end
  end
  return out
end

-- Said once while every chest is full: the sentence the first time (and the owner is told in the window), nil after, until something fits again.
function M.full_said(rec, full, text)
  local m = store(rec)
  if not full then m.full_told = nil return nil end
  if m.full_told then return nil end
  m.full_told = game.tick
  gui.log(rec.id, rec.name or "Engineer", text)
  return text
end

-- Old saves: the cached [Memory] text is rendered again in the current style (chests grouped by role).
function M.migrate()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec and rec.memory then
      rec.memory.chests = rec.memory.chests or {}
      changed(rec)
    end
  end
end

-- The ship it travels on: a platform by index and name (`ship.find` chose it); `M.ship_text` (set by crew/ship.lua) tells where it is.
function M.set_ship(rec, platform, by)
  local m = store(rec)
  m.ship = {index = platform.index, name = platform.name, by = by}
  changed(rec)
  return m.ship
end
function M.ship(rec)
  local m = peek(rec)
  return m and m.ship or nil
end

local function vehicle_entry(m, entity)
  for _, v in ipairs(m.vehicles) do
    if v.entity == entity then return v end
  end
end

local function new_vehicle(m, entity)
  local v = {id = new_id(m), entity = entity, entity_name = entity.name, entity_type = entity.type, x = entity.position.x, y = entity.position.y}
  m.vehicles[#m.vehicles + 1] = v
  script.register_on_object_destroyed(entity)
  return v
end

-- A vehicle the owner gave the engineer, under the name they call it.
function M.set_vehicle(rec, entity, label, by)
  M.prune(rec)
  local m = store(rec)
  local v = vehicle_entry(m, entity)
  if not v then
    if #m.vehicles >= MAX.vehicles then util.fail("You already remember " .. #m.vehicles .. " vehicles: forget one first") end
    v = new_vehicle(m, entity)
  end
  v.label = clip(label and label ~= "" and label or entity.name, MAX_NAME)
  v.by = by
  changed(rec)
  return v
end

-- The vehicle it drives now: remembered as the last one (one such, besides the owner's).
function M.drove(rec, entity)
  M.prune(rec)
  local m = store(rec)
  local v = vehicle_entry(m, entity)
  if not v then
    for i = #m.vehicles, 1, -1 do
      if not m.vehicles[i].label then table.remove(m.vehicles, i) end
    end
    if #m.vehicles >= MAX.vehicles then return end
    v = new_vehicle(m, entity)
  end
  m.last_vehicle = v.id
  changed(rec)
  return v
end

local KIND_WORDS = {spidertron = "spider-vehicle", car = "car"}

-- The remembered vehicle `name` means (its label, its entity name, or its kind), the last driven first; without
-- a name, the last driven (else the only one).
function M.vehicle(rec, name)
  M.prune(rec)
  local m = peek(rec)
  if not m or #m.vehicles == 0 then return nil end
  local list = {}
  for _, v in ipairs(m.vehicles) do
    if v.id == m.last_vehicle then table.insert(list, 1, v) else list[#list + 1] = v end
  end
  if not name then return (list[1].id == m.last_vehicle or #list == 1) and list[1] or nil end
  local key = key_of(name)
  for _, v in ipairs(list) do
    if v.label and key_of(v.label) == key then return v end
  end
  for _, v in ipairs(list) do
    if v.entity_name == key or v.entity.type == KIND_WORDS[key] then return v end
  end
end

function M.vehicle_by_id(rec, id)
  M.prune(rec)
  for _, v in ipairs(peek(rec) and rec.memory.vehicles or {}) do
    if v.id == id then return v end
  end
end

-- The force's vehicle at a spot, else the one the engineer sits in or the nearest round it.
function M.vehicle_at(rec, position)
  local e = rec.entity
  if not position and e.vehicle then return e.vehicle end
  local around = position or e.position
  local best, d
  for _, v in ipairs(e.surface.find_entities_filtered{position = around, radius = position and 2.5 or 10, type = VEHICLE_TYPES, force = e.force}) do
    local dist = util.distance(v.position, around)
    if not d or dist < d then best, d = v, dist end
  end
  if not best then util.fail("No car, tank or spidertron of yours " .. (position and ("at " .. at(position)) or "close by; give x, y")) end
  return best
end

local function place_index(m, name)
  local key = name:lower()
  for i, p in ipairs(m.places) do
    if p.name:lower() == key then return i end
  end
end

function M.set_place(rec, name, position, surface, by, radius)
  name = clip(name, MAX_NAME)
  if name == "" then util.fail("place needs a name") end
  local m = store(rec)
  local i = place_index(m, name)
  if not i and #m.places >= MAX.places then util.fail("You already remember " .. #m.places .. " places: forget one first") end
  local p = {id = i and m.places[i].id or new_id(m), name = name, x = position.x, y = position.y, surface = surface, by = by,
    radius = radius or (i and m.places[i].radius) or marks.CHEST_RADIUS}
  -- What it stands for: the goal working nearest, else the ore there.
  local near
  for _, goal in ipairs(goals.list(rec.id)) do
    local site = goal.surface == surface and site_of(goal)
    local d = site and util.distance(site, position)
    if d and d <= LINK_GOAL and (not near or d < near) then
      near, p.link = d, {goal = goal.id, item = goal.item, site = site}
    end
  end
  if not p.link then
    local ore = game.surfaces[surface].find_entities_filtered{type = "resource", position = position, radius = LINK_ORE, limit = 1}[1]
    if ore then p.link = {ore = ore.name} end
  end
  m.places[i or #m.places + 1] = p
  changed(rec)
  return p
end

local HOME_NAMES = {home = true, base = true, ["my base"] = true, ["main base"] = true, casa = true, inicio = true, base_principal = true}

-- A remembered place by name (any case, "the" aside), on the engineer's surface.
function M.resolve_place(rec, name)
  -- (A place given as coordinates - "(-4.2, 4.4)", "-4.2,4.4", "[gps=x,y]" - is that point: what the owner's pings are written as.)
  local text = tostring(name)
  local inner = text:match("%[gps=([^%]]*)%]")
  local x, y, surface
  if inner then x, y, surface = marks.parse(inner)
  else
    local sx, sy = text:match("^%s*%(?%s*(%-?%d+%.?%d*)%s*,%s*(%-?%d+%.?%d*)%s*%)?%s*$")
    x, y = tonumber(sx), tonumber(sy)
  end
  if x and y then
    local here = rec.entity.surface.name
    if surface and surface ~= here then util.fail("That point is on " .. surface .. "; you're on " .. here) end
    return {x = x, y = y}
  end
  local m = peek(rec)
  local key = tostring(name):lower():gsub("^%s+", ""):gsub("%s+$", ""):gsub("^the%s+", "")
  local found
  for _, p in ipairs(m and m.places or {}) do
    local n = p.name:lower():gsub("^the%s+", "")
    if n == key then found = p end
  end
  -- The engineer's home is a place without being remembered: "home", "base" and the owner's language for them.
  if not found and HOME_NAMES[key] then
    local home = locate.home_or_spawn(rec)
    return {x = home.x, y = home.y}
  end
  if not found then
    local names = {}
    for _, p in ipairs(m and m.places or {}) do names[#names + 1] = p.name end
    util.fail("No place called '" .. tostring(name) .. "'" .. (#names > 0 and ("; known: " .. table.concat(names, ", ")) or "; none remembered yet"))
  end
  local here = rec.entity.surface.name
  if found.surface ~= here then util.fail(found.name .. " is on " .. found.surface .. "; you're on " .. here) end
  return {x = found.x, y = found.y}
end

-- An order of the owner's or a note of the engineer's. A note about `subject` (or the spot its text names)
-- replaces the earlier one about it.
-- `keep` {what = "labs" | "fuel" | "both", x, y, r}: a standing order to keep the machines round the point fed (auto/autopilot_keep.lua).
function M.add(rec, kind, text, subject, replace, by, keep)
  -- (A guest's words go to the model and to the owner's chat: no brackets or rich text in them.)
  if by then text = names.clean(text, true) end
  text = clip(text, MAX_TEXT)
  if text == "" then util.fail(kind .. " needs text") end
  local key
  if kind == "note" then
    local x, y = text:match("%((%-?[%d%.]+),%s*(%-?[%d%.]+)%)")
    key = subject and key_of(subject) or (x and (math.floor(tonumber(x) or 0) .. "," .. math.floor(tonumber(y) or 0))) or nil
  end
  local vehicle
  if kind == "order" and replace then
    vehicle = M.vehicle(rec, subject)
    if not vehicle then util.fail("Remember the vehicle first (memory action vehicle), then give the order with its name") end
  end
  local e = add_entry(rec, kind, text, key, by)
  if vehicle then
    e.vehicle, e.replace = vehicle.id, replace
    changed(rec)
  end
  if kind == "order" and keep then
    e.keep = {what = keep.what, x = keep.x, y = keep.y, r = keep.r, surface = rec.entity.surface.name}
    changed(rec)
  end
  return e
end

-- The standing keep-fed orders that count now (a guest's only while they may still talk to the engineer).
function M.keeping(rec)
  local out = {}
  for _, e in ipairs(peek(rec) and rec.memory.entries or {}) do
    if e.keep and M.followed(rec, e) then out[#out + 1] = e end
  end
  return out
end

-- What a keep-fed order can't do (no packs, no fuel), told to the owner when it changes; nil when it can.
function M.keep_note(rec, order, why)
  if order.keep.missing == why then return end
  order.keep.missing = why
  if why then gui.log(rec.id, rec.name or "Engineer", "I can't keep the machines fed yet: " .. why) end
  changed(rec)
end

-- The order waiting for a new vehicle, or nil (a guest's only while they may still talk to the engineer: M.followed).
function M.replacing(rec)
  M.prune(rec)
  for _, e in ipairs(peek(rec) and rec.memory.entries or {}) do
    if e.pending and M.followed(rec, e) then return e end
  end
end

-- What a replacement waits for, told to the owner when it changes.
function M.missing(rec, order, why)
  if order.pending.missing == why then return end
  order.pending.missing = why
  if why then gui.log(rec.id, rec.name or "Engineer", "I can't replace your " .. (order.pending.label or order.pending.name) .. " yet: " .. why) end
  changed(rec)
end

-- The new vehicle takes the old one's name and the order.
function M.replaced(rec, order, entity)
  local old = order.pending
  order.pending = nil
  local v = M.set_vehicle(rec, entity, old.label)
  order.vehicle = v.id
  changed(rec)
  gui.log(rec.id, rec.name or "Engineer", "I built a new " .. entity.name .. " in place of the one destroyed: it's " .. v.label .. ".")
  return v
end

-- Forgets a chest (by #id, its name, its position, or its role when it is the only one of it), a vehicle or place by name, an order or
-- a note by #id. `pos` {x, y}: the chest standing there.
function M.forget(rec, id, name, pos)
  M.prune(rec)
  local m = peek(rec)
  if not m then return false end
  local key = name and key_of(tostring(name):gsub("^chest%s+", ""):gsub("%s+chest$", ""))
  if m.ship and (key == "ship" or (key and key_of(m.ship.name) == key)) then
    m.ship = nil
    changed(rec)
    return true
  end
  local role_hits = {}
  for i, c in ipairs(m.chests) do
    local hit = c.id == id or (key and c.name and key_of(c.name) == key) or (pos and util.distance(pos, c) <= 1.5)
    if hit then table.remove(m.chests, i) changed(rec) return true end
    if key and c.role == key then role_hits[#role_hits + 1] = c end
  end
  if #role_hits == 1 then
    for i, c in ipairs(m.chests) do if c == role_hits[1] then table.remove(m.chests, i) end end
    changed(rec)
    return true
  elseif #role_hits > 1 then
    local where = {}
    for _, c in ipairs(role_hits) do where[#where + 1] = "#" .. c.id .. " " .. at(c) .. (c.name and (" '" .. c.name .. "'") or "") end
    util.fail("You have " .. #role_hits .. " " .. key .. " chests: say which to forget by id, name or x, y: " .. table.concat(where, "; "))
  end
  for _, list in ipairs({m.vehicles, m.places, m.entries}) do
    for i, x in ipairs(list) do
      local called = x.name or x.label
      if x.id == id or (name and called and key_of(called) == key_of(name)) then
        table.remove(list, i)
        changed(rec)
        return true
      end
    end
  end
  return false
end

-- What the list action returns (all of it, past the block's cap).
function M.list(rec)
  M.prune(rec)
  local m = peek(rec)
  local out = {chests = {}, vehicles = {}, places = {}, orders = {}, notes = {}}
  if not m then return out end
  for _, role in ipairs(ROLE_ORDER) do
    for _, c in ipairs(m.chests) do
      if c.role == role then out.chests[#out.chests + 1] = {id = c.id, role = role, name = c.name, by = c.by, position = util.pos(c), surface = c.entity.valid and c.entity.surface.name or nil} end
    end
  end
  for _, v in ipairs(m.vehicles) do
    out.vehicles[#out.vehicles + 1] = {id = v.id, name = v.label, by = v.by, vehicle = v.entity_name, position = util.pos(v.entity.position), surface = v.entity.surface.name}
  end
  for _, p in ipairs(m.places) do
    out.places[#out.places + 1] = {id = p.id, name = p.name, by = p.by, position = util.pos(p), surface = p.surface, invalid = p.gone}
  end
  for _, e in ipairs(m.entries) do
    local to = e.kind == "order" and out.orders or out.notes
    to[#to + 1] = {id = e.id, text = e.text, by = e.by, not_followed = (e.by and not M.followed(rec, e)) and "its author may not talk to me now: I don't follow it" or nil}
  end
  out.ship = m.ship and m.ship.name or nil
  out.ship_by = m.ship and m.ship.by or nil
  return out
end

local function vehicle_details(v)
  local e = v.entity
  local out = {name = v.label, by = v.by, vehicle = e.name, position = util.pos(e.position), surface = e.surface.name,
    health = math.floor(e.health) .. "/" .. math.floor(e.max_health), fuel = util.contents(e.get_fuel_inventory()),
    ammo = util.contents(e.get_inventory(defines.inventory.car_ammo) or e.get_inventory(defines.inventory.spider_ammo)),
    trunk = util.contents(e.get_inventory(defines.inventory.car_trunk) or e.get_inventory(defines.inventory.spider_trunk)),
    driver = e.get_driver() and true or nil}
  if e.grid then
    local equipment = {}
    for _, q in ipairs(e.grid.equipment) do equipment[#equipment + 1] = q.name end
    out.grid = equipment
  end
  return out
end

-- Everything about one entry: by name, chest role, or #id.
function M.get(rec, name, id)
  M.prune(rec)
  local m = peek(rec)
  if not m then util.fail("Nothing remembered yet") end
  local key = name and key_of(tostring(name):gsub("^chest%s+", ""):gsub("%s+chest$", ""))
  local function chest_details(c)
    return {chest = c.entity.name, role = c.role, name = c.name, id = c.id, by = c.by, position = util.pos(c), surface = c.entity.surface.name,
      contents = util.contents(c.entity.get_inventory(defines.inventory.chest))}
  end
  local of_role = {}
  for _, c in ipairs(m.chests) do
    if c.id == id or (key and c.name and key_of(c.name) == key) then return chest_details(c) end
    if key and c.role == key then of_role[#of_role + 1] = c end
  end
  if #of_role == 1 then return chest_details(of_role[1]) end
  if #of_role > 1 then
    local all = {}
    for _, c in ipairs(of_role) do all[#all + 1] = chest_details(c) end
    return {role = key, chests = all}
  end
  local v = name and M.vehicle(rec, name) or (id and M.vehicle_by_id(rec, id))
  if v then return vehicle_details(v) end
  for _, p in ipairs(m.places) do
    if p.id == id or (key and key_of(p.name) == key) then
      local link = p.link
      local goal = link and link.goal and goals.get(rec.id, link.goal)
      return {name = p.name, by = p.by, position = util.pos(p), surface = p.surface, invalid = p.gone,
        goal = goal and {id = goal.id, item = goal.item, status = goal.status} or nil, ore = link and link.ore or nil}
    end
  end
  for _, e in ipairs(m.entries) do
    if e.id == id then return {[e.kind] = e.text, id = e.id, by = e.by} end
  end
  util.fail("Nothing remembered called '" .. tostring(name or id) .. "'; see memory action list")
end

-- The chest of this engineer's force at a spot (or neutral: a starter chest), nearest first.
function M.chest_at(rec, position)
  local e = rec.entity
  local best, d
  for _, c in ipairs(e.surface.find_entities_filtered{position = position, radius = 1.5, type = CHEST_TYPES,
      force = {e.force, game.forces.neutral}}) do
    local dist = util.distance(c.position, position)
    if not d or dist < d then best, d = c, dist end
  end
  if not best then util.fail("No chest of yours at " .. at(position) .. " on " .. e.surface.name) end
  return best
end

-- The chests a ping/point covers, nearest first: the ones marks says "N of your chests" for; else the one exactly there (a starter chest); else a refusal.
function M.chests_at(rec, position)
  local list = marks.chests_at and marks.chests_at(rec.entity.surface, rec.entity.force, position) or {}
  return #list > 0 and list or {M.chest_at(rec, position)}
end

-- Gives every chest the point covers the role. A name goes to the nearest only (names are unique); `instead` clears the old ones once.
function M.designate_at(rec, position, role, opts)
  local out = {}
  for i, chest in ipairs(M.chests_at(rec, position)) do
    local o = {name = i == 1 and opts.name or nil, instead = i == 1 and opts.instead, by = opts.by}
    out[i] = {entity = chest, entry = M.designate(rec, chest, role, o)}
  end
  return out
end

-- The chests inside a saved place (its radius; places saved before it had one use the default), nearest first.
function M.place_chests(rec, p)
  local s = game.surfaces[p.surface]
  return s and s.find_entities_filtered{position = {x = p.x, y = p.y}, radius = p.radius or marks.CHEST_RADIUS, force = rec.entity.force, type = CHEST_TYPES} or {}
end

return M
