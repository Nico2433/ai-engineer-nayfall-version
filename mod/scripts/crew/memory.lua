-- The engineer's memory (the owner's idea): what it should remember between conversations, kept in its record
-- (rec.memory: per engineer, saved with the game, removed with the engineer). Chests the owner designated by
-- role, its vehicles, named places, the ship it travels on, the standing orders it was given and the engineer's own notes. The app shows
-- `M.text` to the model at every turn; the `memory` tool edits it.
-- Upkeep: a chest or vehicle that no longer exists is dropped with a note; a place follows the goal it stands
-- at; an owner's place whose goal or ore is gone is only flagged; notes expire, and the oldest give way.
local classes = require("scripts.words.classes")
local words = require("scripts.words.init")
local names = require("scripts.core.names")
local route = require("scripts.crew.vehicle_route")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local locate = require("scripts.core.where")
local containers = require("scripts.core.containers")
local gui = require("scripts.ui.gui")
local marks = require("scripts.crew.marks")
local ledger = require("scripts.knowledge.goals_ledger")
local M = {}

M.ROLES = {kit = "combat gear", build = "building materials", storage = "general surplus", ammo = "ammunition"}
local ROLE_ORDER = {"kit", "build", "storage", "ammo"}
local CHEST_TYPES = containers.CHEST_TYPES
-- Caps: the block is sent with every turn.
local MAX = {chests = 12, vehicles = 6, places = 12, order = 10, note = 8}
M.MAX_CHESTS = MAX.chests
local MAX_TEXT, MAX_NAME, MAX_BLOCK = 160, 40, 1000
M.NOTE_TTL = 3 * 60 * 60 * 60 -- (three game hours)
-- A place links to a goal whose site is this near, else to ore this near it.
local LINK_GOAL, LINK_ORE, MOVED = 32, 8, 8
local CHECKS = 4 -- places checked a turn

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

local key_of = names.plain

local memory_text = require("scripts.crew.memory_text")
local function render(m, rec) return memory_text.render(m, rec, {ship_text = M.ship_text, followed = M.followed, role_order = ROLE_ORDER, max_block = MAX_BLOCK}) end

local function changed(rec) local m = store(rec); m.text = render(m, rec); rec.marked, rec.own_view, rec.given_view = nil, nil, nil end
-- (A chest no longer one engineer's may be another's again, who asks for it in this very tick.)
local function let_go(rec)
  changed(rec)
  for _, r in pairs(storage.engineers) do r.own_view, r.given_view = nil, nil end -- (all alike: no order in it)
end
-- The cached text again (the engineer changed surface: what is "here" changed).
function M.changed_text(rec) if rec.memory then changed(rec) end end

-- A guest's order is followed while they may still talk to the engineer: taken away, it is hidden (not deleted: it comes back with the permission).
function M.followed(rec, e)
  if not e.by then return true end
  local p = e.by_index and util.find_player(e.by_index)
  return p ~= nil and util.may_use(rec, p)
end

-- The first order that counts now with `field` ("pending": a vehicle owed; "keep": machines kept fed). Allocates nothing.
function M.first(rec, field)
  for _, e in ipairs(peek(rec) and rec.memory.entries or {}) do
    if e[field] and M.followed(rec, e) then return e end
  end
end

-- Whether a vehicle is owed here and to be seen to now; whether a keep-fed order's look is due. job/jobs_break holds back what comes
-- after each in its order.
function M.replace_due(rec)
  local order = M.first(rec, "pending")
  if not order or game.tick < (order.pending.retry or 0) then return false end
  return not order.pending.surface or order.pending.surface == rec.entity.surface.name
end
function M.keep_due(rec)
  if game.tick < (rec.keep_at or 0) then return false end
  local order = M.first(rec, "keep")
  return order ~= nil and game.tick >= (order.keep.wait or 0)
end

-- A removed player's orders stay hidden: whoever gets their index next hasn't given them.
function M.forget_player(index)
  for _, rec in pairs(storage.engineers) do
    for _, e in ipairs(peek(rec) and rec.memory.entries or {}) do
      if e.by_index == index then e.by_index = nil end
    end
    for _, p in ipairs(peek(rec) and rec.memory.places or {}) do
      if p.who == index then p.who = nil end
    end
  end
end

-- The orders and notes of guests that count now (the cheats are refused while one stands), each {id, kind, by}.
function M.guest_orders(rec)
  local out = {}
  for _, e in ipairs(peek(rec) and rec.memory.entries or {}) do
    if e.by and M.followed(rec, e) then out[#out + 1] = {id = e.id, kind = e.kind, by = e.by} end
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
      if e.text == text then
        -- (Repeated by the owner, a guest's becomes the owner's: it stays when the guest may not talk to it any more.)
        if e.by and not by then
          e.by, e.by_index = nil, nil
          changed(rec)
        end
        return e
      end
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

-- (core/kept.lua) A surface deleted or cleared: what a place named there stood for says nothing any more.
function M.forget_surface(_, name)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local m = peek(rec)
    local kept, gone = {}, {}
    for _, p in ipairs(m and m.places or {}) do
      local list = p.surface == name and gone or kept
      list[#list + 1] = p
    end
    if gone[1] then
      m.places, m.cursor = kept, nil
      for _, p in ipairs(gone) do tell(rec, "The surface of your place '" .. p.name .. "' (" .. name .. ") is gone; it's forgotten.") end
      changed(rec)
    end
  end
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
      elseif list == m.vehicles then
        -- (Where it is now, under its plain name: it moves, and a mod may swap the entity.)
        local plain = route.name(c.entity)
        if c.label == c.entity_name then c.label = plain end
        c.entity_name, c.x, c.y = plain, c.entity.position.x, c.entity.position.y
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
    -- (Replaced only when it was destroyed: one its owner mined, or a script removed, isn't.)
    if not c.role and c.died then
      for _, e in ipairs(m.entries) do
        if e.kind == "order" and e.vehicle == c.id and e.replace then
          e.pending = {name = c.entity_name, type = c.entity_type, label = c.label, since = game.tick, surface = c.died}
          dirty = true
        end
      end
    end
    tell(rec, "Your " .. (c.role and (c.role .. " chest") or (c.label or c.entity_name)) .. " at " .. at(c) ..
      " is gone (mined or destroyed); it's forgotten.")
  end
  if dirty or #gone > 0 then changed(rec) end
end

-- A vehicle died (on_entity_died, before it is gone): the engineers that remember it note where.
function M.vehicle_died(entity)
  for _, id in ipairs(util.engineer_order()) do
    local m = storage.engineers[id].memory
    for _, v in ipairs(m and m.vehicles or {}) do
      if v.entity == entity then v.died = entity.surface.name end
    end
  end
end

-- A remembered entity was destroyed (control.lua's on_object_destroyed).
function M.destroyed()
  for _, id in ipairs(util.engineer_order()) do M.prune(storage.engineers[id]) end
end

-- One goal's site, or nil while it has none.
local function site_of(goal) return goal and goal.status ~= "CANCELLED" and ledger.site(goal) or nil end

-- Whether a building of the engineer's force stands at a place. (Without a body there is no telling: as it was.)
local function built_up(rec, p)
  local e, surface = rec.entity, game.surfaces[p.surface]
  if not (e and e.valid) then return not p.gone end
  if not surface then return false end
  for _, x in ipairs(surface.find_entities_filtered{position = {p.x, p.y}, radius = p.radius or marks.CHEST_RADIUS, force = e.force}) do
    if x.prototype.is_building then return true end
  end
  return false
end

-- A place against what it stands for: it follows its goal (or a newer goal for the same item), and is flagged when the goal is gone and
-- nothing of ours stands there (the goal was the one nearest: it may be another thing its owner named), or the ore is. True when something changed.
local function check_place(rec, p)
  local link = p.link
  if not link then return false end
  local why
  if link.goal then
    local goal = ledger.get(rec.id, link.goal)
    if not goal or goal.status == "CANCELLED" then
      goal = nil
      for _, other in ipairs(ledger.list(rec.id)) do
        if other.item == link.item and other.surface == p.surface and other.status ~= "CANCELLED" and ledger.site(other) then goal = other end
      end
      if goal then link.goal = goal.id elseif not built_up(rec, p) then why = {code = "place_cancelled", item = link.item} end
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
    if not surface then why = {code = "surface_missing"}
    elseif surface.count_entities_filtered{name = link.ore, position = {p.x, p.y}, radius = 2 * LINK_ORE, limit = 1} == 0 then why = {code = "mined_out", ore = link.ore}
    end
  end
  if classes.same(p.gone, why) then return false end
  p.gone = why
  if why then gui.log(rec.id, rec.name or "Engineer", "The place \"" .. p.name .. "\" is no longer valid: " .. words.say(why) .. ".") end
  return true
end

-- After a change of mods: a place at an ore the game no longer has stays, without its link (nothing to look for), and says so.
function M.forget_missing()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local m = peek(rec)
    for _, p in ipairs(m and m.places or {}) do
      local ore = p.link and p.link.ore
      if ore and not prototypes.entity[ore] then
        p.link, p.gone = nil, {code = "ore_unknown", ore = ore}
        gui.log(id, rec.name or "Engineer", "The place \"" .. p.name .. "\" is no longer valid: " .. words.say(p.gone) .. ".")
        changed(rec)
      end
    end
  end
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
  if rec then util.guarded("the memory check", rec.id, M.check, rec) end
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

-- Which chest for an item (M.store_plan, M.take_order): memory_stores.lua.

-- Said once while every chest is full: the sentence the first time (and the owner is told in the window), nil after, until something fits again.
function M.full_said(rec, full, text)
  local m = store(rec)
  if not full then m.full_told = nil return nil end
  if m.full_told then return nil end
  m.full_told = game.tick
  gui.log(rec.id, rec.name or "Engineer", text)
  return text
end

-- Old saves could hold two replace orders for one vehicle (each built one): the owner's newest stays, else the newest.
local function one_replace_order(entries)
  local keep = {}
  for _, e in ipairs(entries) do
    local k = e.replace and keep[e.vehicle]
    if e.replace and (not k or not e.by or k.by) then keep[e.vehicle] = e end
  end
  for i = #entries, 1, -1 do
    local e = entries[i]
    if e.replace and keep[e.vehicle] ~= e then table.remove(entries, i) end
  end
end

-- Old saves: the cached [Memory] text is rendered again in the current style (chests grouped by role).
function M.migrate()
  -- (A surface deleted before its places were forgotten with it.)
  local gone = {}
  for _, id in ipairs(util.engineer_order()) do
    local m = storage.engineers[id] and peek(storage.engineers[id])
    for _, p in ipairs(m and m.places or {}) do
      if p.surface and not game.surfaces[p.surface] then gone[#gone + 1] = p.surface end
    end
  end
  for _, name in ipairs(gone) do M.forget_surface(nil, name) end
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec and rec.memory then
      rec.memory.chests = rec.memory.chests or {}
      one_replace_order(rec.memory.entries)
      M.prune(rec) -- (a vehicle or chest of a mod taken out is gone, and its text can't be made)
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

local function place_index(m, name)
  local key = name:lower()
  for i, p in ipairs(m.places) do
    if p.name:lower() == key then return i end
  end
end

-- Whether place `p`, kept with `no`, speaks of building `m`: it stands there, or the player it was said of built it.
local function speaks_of(p, m)
  if not p.no or p.surface ~= m.surface.name then return false end
  local user = p.who and m.last_user
  return user and user.index == p.who or util.distance(p, m.position) <= p.radius
end

-- `no`: whoever asked said not to take from what stands there (M.told_no); its player's index is kept, for the rest of what they built.
function M.set_place(rec, name, position, surface, by, radius, no)
  name = clip(name, MAX_NAME)
  if name == "" then util.fail("place needs a name") end
  local m = store(rec)
  local i = place_index(m, name)
  if not i and #m.places >= MAX.places then util.fail("You already remember " .. #m.places .. " places: forget one first") end
  local p = {id = i and m.places[i].id or new_id(m), name = name, x = position.x, y = position.y, surface = surface, by = by,
    radius = radius or (i and m.places[i].radius) or marks.CHEST_RADIUS, no = no or nil}
  for _, x in ipairs(no and M.place_chests(rec, p, true) or {}) do
    local user = x.last_user
    if user and user.index ~= rec.owner then p.who = p.who or user.index end
  end
  -- What it stands for: the goal working nearest, else the ore there.
  local near
  for _, goal in ipairs(ledger.list(rec.id)) do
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
  -- (Given after all, under whatever name: the no said of those chests is over.)
  for _, chest in ipairs(no and {} or M.place_chests(rec, p)) do
    for k = #m.places, 1, -1 do if speaks_of(m.places[k], chest) then table.remove(m.places, k) end end
  end
  changed(rec)
  return p
end

-- Whether the engineer was told not to take from building `m`. It neither takes from it as the base's nor asks about it again, until that place is forgotten or given after all.
function M.told_no(rec, m)
  for _, p in ipairs(rec.memory and rec.memory.places or {}) do
    if speaks_of(p, m) then return true end
  end
  return false
end

local HOME_NAMES = {home = true, base = true, ["my base"] = true, ["main base"] = true, casa = true, base_principal = true}
-- Where the force starts on a planet. ("inicio" is "start".)
local SPAWN_NAMES = {spawn = true, ["spawn point"] = true, spawn_point = true, start = true, inicio = true}

-- A remembered place by name (any case, "the" aside), on the engineer's surface. `named`: a place, not a point given (core/where's
-- NEAR). {base = true}: the base, not yet read over
-- (core/where.lua; `since`: the order's tick).
function M.resolve_place(rec, name, since)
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
  local key = key_of(name)
  local found
  for _, p in ipairs(m and m.places or {}) do
    local n = key_of(p.name)
    if n == key then found = p end
  end
  -- The base and the start are places without being remembered: "home", "base", "spawn" and the owner's language for them.
  -- Also returns which it took. (One of those names given to a place on another planet means this planet's here.)
  local e, elsewhere = rec.entity, ""
  if found and found.surface ~= e.surface.name and (HOME_NAMES[key] or SPAWN_NAMES[key]) then
    elsewhere, found = " (the place you named so is on " .. found.surface .. ")", nil
  end
  if not found and SPAWN_NAMES[key] then
    local at = e.force.get_spawn_position(e.surface)
    return {x = at.x, y = at.y, named = true},
      "\"" .. tostring(name) .. "\" is your force's start on " .. e.surface.name .. ", at " .. geometry.short_text(at) .. elsewhere
  end
  if not found and HOME_NAMES[key] then
    local base, reading = locate.base(rec, (util.asking(rec)), since)
    if reading then return {base = true, named = true}, "\"" .. tostring(name) .. "\" is your force's base: looking over where it is" .. elsewhere end
    if not base then util.fail(locate.no_base(e)) end
    return {x = base.x, y = base.y, named = true},
      "\"" .. tostring(name) .. "\" is " .. base.which .. ", at " .. geometry.short_text(base) .. elsewhere
  end
  if not found then
    local names = {}
    for _, p in ipairs(m and m.places or {}) do names[#names + 1] = p.name end
    util.fail("No place called '" .. tostring(name) .. "'" .. (#names > 0 and ("; known: " .. table.concat(names, ", ")) or "; none remembered yet"))
  end
  local here = rec.entity.surface.name
  if found.surface ~= here then util.fail(found.name .. " is on " .. found.surface .. "; you're on " .. here) end
  return {x = found.x, y = found.y, named = true}
end

-- One vehicle has one replace order: a newer one takes the older's place, from whoever may change what it remembers (tools.memory) -
-- a guest's never the owner's. Returns that, said, or nil. (The same order again is left to add_entry.)
local function take_replace_order(rec, vehicle, text, replace, by)
  local entries, took = store(rec).entries, nil
  for i = #entries, 1, -1 do
    local e = entries[i]
    if e.replace and e.vehicle == vehicle.id and not (e.text == text and e.replace == replace) then
      if by and not e.by then
        util.fail("Your owner's order stands for " .. vehicle.label .. " (\"" .. e.text .. "\"): only they can change it")
      end
      took = "replaces what " .. (e.by == by and "you" or e.by) .. " asked before: " .. e.replace
      table.remove(entries, i)
    end
  end
  return took
end

-- An order or a note (`by`: the guest who asked, nil for the owner and the engineer itself). A note about `subject` (or the spot its text names)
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
  local took = vehicle and take_replace_order(rec, vehicle, text, replace, by)
  local e = add_entry(rec, kind, text, key, by)
  if vehicle then
    e.vehicle, e.replace = vehicle.id, replace
    changed(rec)
  end
  if kind == "order" and keep then
    e.keep = {what = keep.what, x = keep.x, y = keep.y, r = keep.r, surface = rec.entity.surface.name}
    changed(rec)
  end
  return e, took
end

-- The order waiting for a new vehicle, or nil (a guest's only while they may still talk to the engineer: M.followed).
function M.replacing(rec)
  M.prune(rec)
  return M.first(rec, "pending")
end

-- What a replacement waits for, told to the owner when it changes.
function M.missing(rec, order, why)
  if classes.same(order.pending.missing, why) then return end
  order.pending.missing = why
  if why then gui.log(rec.id, rec.name or "Engineer", "I can't replace your " .. (order.pending.label or order.pending.name) .. " yet: " .. words.say(why)) end
  changed(rec)
end

-- The new vehicle takes the old one's name and the order.
function M.replaced(rec, order, entity)
  local old = order.pending
  order.pending = nil
  local v = M.set_vehicle(rec, entity, old.label, nil, true)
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
    if hit then table.remove(m.chests, i) let_go(rec) return true end
    if key and c.role == key then role_hits[#role_hits + 1] = c end
  end
  if #role_hits == 1 then
    for i, c in ipairs(m.chests) do if c == role_hits[1] then table.remove(m.chests, i) end end
    let_go(rec)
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
    out.places[#out.places + 1] = {id = p.id, name = p.name, by = p.by, position = util.pos(p), surface = p.surface, invalid = p.gone and words.say(p.gone), not_to_take_from = p.no}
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
  local out = {name = v.label, by = v.by, vehicle = route.name(e), position = util.pos(e.position), surface = e.surface.name,
    health = math.floor(e.health) .. "/" .. math.floor(e.max_health), fuel = util.contents(e.get_fuel_inventory()),
    ammo = util.contents(containers.ammo_of(e)),
    trunk = util.contents(containers.trunk_of(e)),
    driver = route.occupant(e) and true or nil}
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
      local goal = link and link.goal and ledger.get(rec.id, link.goal)
      return {name = p.name, by = p.by, position = util.pos(p), surface = p.surface, invalid = p.gone and words.say(p.gone),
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

require("scripts.crew.memory_chests").init(M, {peek = peek, changed = changed})
require("scripts.crew.memory_vehicles").init(M, {peek = peek, store = store, changed = changed, new_id = new_id, clip = clip, key_of = key_of, at = at,
  max = MAX.vehicles, max_name = MAX_NAME, types = containers.VEHICLE_TYPES})
require("scripts.crew.memory_stores").init(M)

return M
