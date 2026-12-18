-- The engineer's memory (the owner's idea): what it should remember between conversations, kept in its record
-- (rec.memory: per engineer, saved with the game, removed with the engineer). Chests the owner designated by
-- role, its vehicles, named places, the owner's standing orders and the engineer's own notes. The app shows
-- `M.text` to the model at every turn; the `memory` tool edits it.
-- Upkeep: a chest or vehicle that no longer exists is dropped with a note; a place follows the goal it stands
-- at; an owner's place whose goal or ore is gone is only flagged; notes expire, and the oldest give way.
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local gui = require("scripts.ui.gui")
local goals = require("scripts.production.goals")
local M = {}

M.ROLES = {kit = "combat gear", build = "building materials", storage = "general surplus", ammo = "ammunition"}
local ROLE_ORDER = {"kit", "build", "storage", "ammo"}
local CHEST_TYPES = containers.CHEST_TYPES
-- Caps: the block is sent with every turn.
local MAX = {chests = 8, vehicles = 6, places = 12, order = 10, note = 8}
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
local function at(p) return "(" .. math.floor(p.x * 10 + 0.5) / 10 .. "," .. math.floor(p.y * 10 + 0.5) / 10 .. ")" end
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

-- Whether a vehicle has something to run on.
local function fuel_state(v)
  local fuel = v.get_fuel_inventory()
  if not fuel then return "ready" end
  local burner = v.burner
  return (fuel.is_empty() and not (burner and burner.remaining_burning_fuel > 0)) and "no fuel" or "fuel ok"
end

-- The index the model reads every turn, or nil with nothing to remember: a short line each (the details come from
-- `memory get`), the owner's orders in full. Over the cap the oldest notes go first, then lines from the end, and it
-- says how many were left out.
local function render(m)
  local orders, chests, vehicles, places, notes = {}, {}, {}, {}, {}
  for _, e in ipairs(m.entries) do
    if e.kind == "order" then
      orders[#orders + 1] = "- #" .. e.id .. " " .. e.text .. (e.pending and
        (" (replacing " .. (e.pending.label or e.pending.name) .. (e.pending.missing and (": " .. e.pending.missing) or "") .. ")") or "")
    else
      notes[#notes + 1] = "- #" .. e.id .. " " .. e.text
    end
  end
  for _, c in ipairs(m.chests) do chests[#chests + 1] = "- chest " .. c.role .. ": at " .. at(c) end
  for _, v in ipairs(m.vehicles) do
    vehicles[#vehicles + 1] = "- " .. (v.label or "last driven") .. ": " .. v.entity_name .. " (" .. fuel_state(v.entity) .. ")"
  end
  if #m.places > 0 then
    local names = {}
    for _, p in ipairs(m.places) do names[#names + 1] = p.name .. (p.gone and " (gone: ask your owner)" or "") end
    places[1] = "- places: " .. table.concat(names, ", ")
  end
  local left = 0
  local function build()
    local lines = {}
    for _, section in ipairs({{"Owner's standing orders (follow them):", orders}, {"Yours (details: memory get <name>):", chests, vehicles, places},
        {"Your notes:", notes}}) do
      local head = false
      for k = 2, #section do
        for _, line in ipairs(section[k]) do
          if not head then lines[#lines + 1], head = section[1], true end
          lines[#lines + 1] = line
        end
      end
    end
    local size = 0
    for _, line in ipairs(lines) do size = size + #line + 1 end
    return lines, size
  end
  local lines, size = build()
  while size > MAX_BLOCK and #notes > 0 do
    table.remove(notes, 1)
    left = left + 1
    lines, size = build()
  end
  while size > MAX_BLOCK do
    size = size - #table.remove(lines) - 1
    left = left + 1
  end
  if left > 0 then lines[#lines + 1] = "(" .. left .. " left out: memory action list)" end
  if #lines == 0 then return nil end
  return table.concat(lines, "\n")
end

local function changed(rec) local m = store(rec); m.text = render(m) end

local function add_entry(rec, kind, text, key)
  local m = store(rec)
  -- (A newer note about the same thing replaces the older one.)
  if kind == "note" then
    for i = #m.entries, 1, -1 do
      local e = m.entries[i]
      if e.kind == kind and (e.text == text or (key and e.key == key)) then table.remove(m.entries, i) end
    end
  end
  local n, oldest = 0, nil
  for i, e in ipairs(m.entries) do
    if e.kind == kind then
      if e.text == text then return e end
      n, oldest = n + 1, oldest or i
    end
  end
  if n >= MAX[kind] then
    if kind == "order" then util.fail("You already remember " .. n .. " orders: ask your owner which one to forget") end
    table.remove(m.entries, oldest)
  end
  local e = {id = new_id(m), kind = kind, text = text, key = key, tick = game.tick}
  m.entries[#m.entries + 1] = e
  changed(rec)
  return e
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
  if dirty or #m.vehicles > 0 then changed(rec) end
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

-- Gives the chest a role (a chest has one; designating it again changes it).
function M.designate(rec, entity, role)
  if not M.ROLES[role] then util.fail("role must be kit, build, storage or ammo") end
  M.prune(rec)
  local m = store(rec)
  local c
  for _, other in ipairs(m.chests) do
    if other.entity == entity then c = other end
  end
  if not c then
    if #m.chests >= MAX.chests then util.fail("You already have " .. #m.chests .. " chests: forget one first") end
    c = {id = new_id(m), entity = entity, unit = entity.unit_number, x = entity.position.x, y = entity.position.y}
    script.register_on_object_destroyed(entity)
    m.chests[#m.chests + 1] = c
  end
  c.role = role
  changed(rec)
  return c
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
function M.set_vehicle(rec, entity, label)
  M.prune(rec)
  local m = store(rec)
  local v = vehicle_entry(m, entity)
  if not v then
    if #m.vehicles >= MAX.vehicles then util.fail("You already remember " .. #m.vehicles .. " vehicles: forget one first") end
    v = new_vehicle(m, entity)
  end
  v.label = clip(label and label ~= "" and label or entity.name, MAX_NAME)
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

function M.set_place(rec, name, position, surface)
  name = clip(name, MAX_NAME)
  if name == "" then util.fail("place needs a name") end
  local m = store(rec)
  local i = place_index(m, name)
  if not i and #m.places >= MAX.places then util.fail("You already remember " .. #m.places .. " places: forget one first") end
  local p = {id = i and m.places[i].id or new_id(m), name = name, x = position.x, y = position.y, surface = surface}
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
  local m = peek(rec)
  local key = tostring(name):lower():gsub("^%s+", ""):gsub("%s+$", ""):gsub("^the%s+", "")
  local found
  for _, p in ipairs(m and m.places or {}) do
    local n = p.name:lower():gsub("^the%s+", "")
    if n == key then found = p end
  end
  -- The engineer's home is a place without being remembered: "home", "base" and the owner's language for them.
  if not found and HOME_NAMES[key] then
    local home = (rec.auto and rec.auto.home) or rec.entity.force.get_spawn_position(rec.entity.surface)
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
function M.add(rec, kind, text, subject, replace)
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
  local e = add_entry(rec, kind, text, key)
  if vehicle then
    e.vehicle, e.replace = vehicle.id, replace
    changed(rec)
  end
  return e
end

-- The order waiting for a new vehicle, or nil.
function M.replacing(rec)
  M.prune(rec)
  for _, e in ipairs(peek(rec) and rec.memory.entries or {}) do
    if e.pending then return e end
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

-- Forgets a chest, vehicle, place, order or note by its #id, a place or vehicle by name, or a chest by role.
function M.forget(rec, id, name)
  M.prune(rec)
  local m = peek(rec)
  for _, list in ipairs(m and {m.chests, m.vehicles, m.places, m.entries} or {}) do
    for i, x in ipairs(list) do
      local called = x.name or x.label
      if x.id == id or (name and ((called and key_of(called) == key_of(name)) or x.role == name)) then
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
      if c.role == role then out.chests[#out.chests + 1] = {id = c.id, role = role, position = util.pos(c)} end
    end
  end
  for _, v in ipairs(m.vehicles) do
    out.vehicles[#out.vehicles + 1] = {id = v.id, name = v.label, vehicle = v.entity_name, position = util.pos(v.entity.position)}
  end
  for _, p in ipairs(m.places) do
    out.places[#out.places + 1] = {id = p.id, name = p.name, position = util.pos(p), surface = p.surface, invalid = p.gone}
  end
  for _, e in ipairs(m.entries) do
    local to = e.kind == "order" and out.orders or out.notes
    to[#to + 1] = {id = e.id, text = e.text}
  end
  return out
end

local function vehicle_details(v)
  local e = v.entity
  local out = {name = v.label, vehicle = e.name, position = util.pos(e.position), surface = e.surface.name,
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
  for _, c in ipairs(m.chests) do
    if c.id == id or c.role == key then
      return {chest = c.entity.name, role = c.role, position = util.pos(c), surface = c.entity.surface.name,
        contents = util.contents(c.entity.get_inventory(defines.inventory.chest))}
    end
  end
  local v = name and M.vehicle(rec, name) or (id and M.vehicle_by_id(rec, id))
  if v then return vehicle_details(v) end
  for _, p in ipairs(m.places) do
    if p.id == id or (key and key_of(p.name) == key) then
      local link = p.link
      local goal = link and link.goal and goals.get(rec.id, link.goal)
      return {name = p.name, position = util.pos(p), surface = p.surface, invalid = p.gone,
        goal = goal and {id = goal.id, item = goal.item, status = goal.status} or nil, ore = link and link.ore or nil}
    end
  end
  for _, e in ipairs(m.entries) do
    if e.id == id then return {[e.kind] = e.text, id = e.id} end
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

return M
