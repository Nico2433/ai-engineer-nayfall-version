local M = {}

function M.distance(a, b)
  local dx, dy = a.x - b.x, a.y - b.y
  return math.sqrt(dx * dx + dy * dy)
end

-- A recipe's crafting category (a recipe or its prototype). Factorio 2.1 gives recipes a list of them
-- (every base recipe has one); 2.0 had a single `category`. Plain tables standing in for recipes (in
-- plans and tests) keep `category`.
-- For display only: deciding a machine or hand crafting goes through `categories`/`crafted_by`.
function M.category(recipe)
  if type(recipe) == "table" and recipe.category then return recipe.category end
  local list = recipe.categories
  return list and list[1] or "crafting"
end

-- All of a recipe's crafting categories, in the recipe's own order (Gleba Reborn adds `organic` to
-- vanilla recipes; its own list three). Plain tables with a single `category` give a list of one.
function M.categories(recipe)
  if type(recipe) == "table" and recipe.category then return {recipe.category} end
  local list = recipe.categories
  return list and list[1] and list or {"crafting"}
end

-- The first of a recipe's categories in `set` (a crafting_categories table: a character's or a
-- machine's), or nil: whoever crafts any of them can make it.
function M.crafted_by(recipe, set)
  if not set then return nil end
  for _, c in ipairs(M.categories(recipe)) do
    if set[c] then return c end
  end
end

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
  return M.first_engineer(index)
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

-- Positions sent to the app, rounded to 0.1 tiles.
function M.pos(p)
  return {x = math.floor(p.x * 10 + 0.5) / 10, y = math.floor(p.y * 10 + 0.5) / 10}
end

-- walking_state takes one of 8 directions; y grows southward.
local DIRECTIONS = {"east", "southeast", "south", "southwest", "west", "northwest", "north", "northeast"}
function M.direction_to(from, to)
  local angle = math.atan2(to.y - from.y, to.x - from.x)
  local index = math.floor(angle / (2 * math.pi) * 8 + 0.5) % 8
  return defines.direction[DIRECTIONS[index + 1]]
end

-- Tool arguments use 0-3 for north/east/south/west; an internal caller may also pass a direction's own name ("northeast").
local FOUR = {[0] = "north", "east", "south", "west"}
function M.direction_arg(value)
  if type(value) == "string" and defines.direction[value] then return defines.direction[value] end
  return defines.direction[FOUR[value or 0] or "north"]
end

-- The name of a defines.direction value ("northeast"), which direction_arg reads back (a number there is the tool's 0-3).
function M.direction_name(value)
  for name, n in pairs(defines.direction) do if n == value then return name end end
end

-- How many directions a building of `proto` (a LuaEntityPrototype) can face: 16 or 8 when its flags say so (a mod's turrets whose arc turns
-- with them, `building-direction-16-way` / `-8-way`), else the 4 of an ordinary one.
function M.direction_count(proto)
  local ok, flags = pcall(function() return proto.flags end)
  if ok and flags then
    if flags["building-direction-16-way"] then return 16 end
    if flags["building-direction-8-way"] then return 8 end
  end
  return 4
end

-- The direction of `proto` that faces (dx, dy) best (y grows southward): the nearest of the 4, 8 or 16 it can face. Returns the
-- defines.direction value (0-15 in 2.x, north clockwise).
function M.facing(proto, dx, dy)
  local step = 16 / M.direction_count(proto)
  local sixteenths = math.atan2(dx, -dy) / (2 * math.pi) * 16
  return (math.floor(sixteenths / step + 0.5) * step) % 16
end
function M.direction_index(direction)
  for i = 0, 3 do if defines.direction[FOUR[i]] == direction then return i end end
end

-- Inventory contents as a sorted list; nil when empty (an empty Lua table serializes as {}).
function M.contents(inventory)
  if not (inventory and inventory.valid) then return nil end
  local list = inventory.get_contents()
  if #list == 0 then return nil end
  table.sort(list, function(a, b) return a.name < b.name end)
  for _, item in ipairs(list) do if item.quality == "normal" then item.quality = nil end end
  return list
end

-- How worrying an enemy at distance `d` is, in words (the AI misjudges raw tile distances).
function M.threat(d)
  if d <= 20 then return "close: in attack range" end
  if d <= 50 then return "nearby: keep an eye on it" end
  return "far: no threat, ignore unless it comes closer"
end

-- How close the engineer may go to an enemy nest or worm. Defenders attack anyone near their base,
-- and a pistol can't win that fight.
M.NEST_CLEARANCE = 40
-- The world's fuel a burner inserter gets as it's placed (jobs' place; goals gather it first): an empty one
-- where burner leech is on (Lignumis) takes fuel out of its furnace and can drop some into the output chest.
M.PRIME_FUEL = 5

-- Positions of enemy nests and worms within `radius` of `position`.
function M.enemy_bases(surface, position, radius)
  local bases = {}
  for _, entity in ipairs(surface.find_entities_filtered{position = position, radius = radius, force = "enemy",
    type = {"unit-spawner", "turret"}}) do
    bases[#bases + 1] = {name = entity.name, position = entity.position}
  end
  return bases
end

-- The base from `bases` within NEST_CLEARANCE of `position`, if any.
function M.base_near(bases, position)
  for _, base in ipairs(bases) do
    if M.distance(base.position, position) < M.NEST_CLEARANCE then return base end
  end
end

-- The building a drill drops its output into, or nil when it drops on the ground. drop_target isn't
-- always set yet for a building placed after the drill, so look at the drop position too.
function M.drill_target(drill)
  local target = drill.drop_target
  if target and target.valid then return target end
  local p = drill.drop_position
  for _, entity in ipairs(drill.surface.find_entities_filtered{area = {{p.x - 0.01, p.y - 0.01}, {p.x + 0.01, p.y + 0.01}},
    force = drill.force}) do
    if entity ~= drill and entity.type ~= "character" and (entity.get_fuel_inventory() or entity.get_output_inventory()
      or entity.type == "container") then
      drill.drop_target = entity
      return entity
    end
  end
end

-- Whatever else is on a tile, these don't stop building there (trees and rocks are chopped when placing).
M.PASSABLE = {"resource", "tree", "simple-entity", "character", "item-entity", "corpse", "fire", "projectile",
  "explosion", "sticker"}

-- Whether `name` can go at p facing dir (0-3) once the trees and rocks there are chopped (the place job
-- does that first, like a player would). Trees never make a spot unusable: in a forest every spot has some.
-- `removable` (unit numbers as keys) is what gets picked up first, so it doesn't count either. Nor inside an
-- agricultural tower's planting area unless it's logistics (util.tower_ok, site.lua).
-- (site.lua sets tower_ok: production buildings stay out of agricultural towers' planting areas.)
function M.tower_ok() return true end
-- `own_tower` (a unit number): a part of that tower's seed loop: its area allows it, and plants there are chopped too.
function M.can_build(surface, force, name, p, dir, removable, adjacent, own_tower)
  if not M.tower_ok(surface, name, p, dir, adjacent, own_tower) then return false end
  if surface.can_place_entity{name = name, position = p, direction = M.direction_arg(dir), force = force,
    build_check_type = defines.build_check_type.manual} then return true end
  local box = prototypes.entity[name].collision_box
  local hx, hy = box.right_bottom.x - 0.05, box.right_bottom.y - 0.05
  if dir == 1 or dir == 3 then hx, hy = hy, hx end
  local area = {{p.x - hx, p.y - hy}, {p.x + hx, p.y + hy}}
  if surface.count_tiles_filtered{area = area, collision_mask = "water_tile"} > 0 then return false end
  local passable = M.PASSABLE
  if own_tower then
    passable = {"plant"}
    for _, t in ipairs(M.PASSABLE) do passable[#passable + 1] = t end
  end
  if not removable then return surface.count_entities_filtered{area = area, type = passable, invert = true} == 0 end
  for _, other in ipairs(surface.find_entities_filtered{area = area, type = passable, invert = true}) do
    if not (other.unit_number and removable[other.unit_number]) then return false end
  end
  return true
end

local status_names
function M.status_name(status)
  if not status then return nil end
  if not status_names then
    status_names = {}
    for name, value in pairs(defines.entity_status) do status_names[value] = name end
  end
  return status_names[status]
end

-- The owner's roster changed (an engineer added or renamed): the revision the roster op reports moves.
function M.roster_changed()
  storage.roster_rev = (storage.roster_rev or 0) + 1
end

-- Events kept per engineer: past this the oldest go, and the app is told (poll's overflow) when it hadn't read them.
M.EVENTS_PER_ENGINEER = 100

-- Queue an event of engineer `id` for its owner's helper app (job finished, engineer died, ...): addressed by the
-- engineer, with its owner kept for the app that reads them (bridge.lua).
function M.emit(id, kind, data)
  storage.seq = storage.seq + 1
  local events = storage.events
  local rec = storage.engineers[id]
  events[#events + 1] = {id = storage.seq, engineer = id, owner = rec and rec.owner or nil, kind = kind, data = data, tick = game.tick}
  -- (Each engineer's own stream is bounded, so one that floods doesn't push another's events out.)
  local n = 0
  for i = #events, 1, -1 do
    if events[i].engineer == id then
      n = n + 1
      if n > M.EVENTS_PER_ENGINEER then
        storage.event_lost = storage.event_lost or {}
        storage.event_lost[id] = math.max(storage.event_lost[id] or 0, events[i].id)
        table.remove(events, i)
      end
    end
  end
end

-- The id of the first engineer of player index `owner` (what its app drives while there is one per owner), or nil.
function M.first_engineer(owner)
  return M.engineer_ids(owner)[1]
end

-- Every engineer's id, ascending: the one order every loop whose order can matter to the simulation uses (never `pairs`).
-- Kept in storage (`storage.engineer_order`); made again whenever it no longer matches the records (an engineer added or
-- removed, a record put there by a test), which gives the same list on every peer.
function M.engineer_order()
  local order = storage.engineer_order
  if not order or #order ~= table_size(storage.engineers) then
    order = {}
    for id in pairs(storage.engineers) do order[#order + 1] = id end
    table.sort(order)
    storage.engineer_order = order
  end
  return order
end

-- The ids of the engineers owned by player index `owner`, ascending (ids only grow: creation order).
function M.engineer_ids(owner)
  local ids = {}
  for id, rec in pairs(storage.engineers) do
    if rec.owner == owner then ids[#ids + 1] = id end
  end
  table.sort(ids)
  return ids
end

-- Moving items without losing what they are (docs/plans/api-audit.md item 1): never removed by name and
-- count and made again (that loses spoilage, durability, tags), and what doesn't fit stays where it was.
--
-- The inventory of `dst` an item goes into: `dst` itself when it's an inventory; a character's main one; for
-- other entities as LuaEntity.insert would choose: the fuel slot for fuel it burns, else the first inventory
-- that takes it but a crafting machine's output.
local function target_inventory(dst, stack)
  if dst.object_name == "LuaInventory" then return dst end
  -- (A player with no character - remote view, the map editor - is itself the receiver: LuaPlayer has no `type`.)
  if dst.object_name == "LuaPlayer" then return dst.get_main_inventory() end
  if dst.type == "character" then return dst.get_main_inventory() end
  local fuel = dst.get_fuel_inventory and dst.get_fuel_inventory()
  if fuel and fuel.can_insert(stack) then return fuel end
  -- (A crafting machine's results never take anything put in; a chest's "output" is the chest itself.)
  local crafter = dst.type == "furnace" or dst.type == "assembling-machine" or dst.type == "rocket-silo"
  local out = crafter and dst.get_output_inventory()
  for i = 1, dst.get_max_inventory_index() do
    local inv = dst.get_inventory(i)
    if inv and not (out and inv.index == out.index) and not (fuel and inv.index == fuel.index) and inv.can_insert(stack) then return inv end
  end
end

-- Moves up to `amount` (nil: all) of the items in `stack` (a LuaItemStack: in an inventory, on the ground,
-- on a belt) into `dst` (a LuaInventory, or an entity or character: target_inventory picks the slot), with
-- the game's own transfers (transfer_from_stack, transfer_stack with an amount), so each item's state goes
-- with it and nothing is copied; the rest stays in `stack`. Returns how many moved.
function M.move_stack(stack, dst, amount)
  if not (stack and stack.valid and stack.valid_for_read) then return 0 end
  local n = stack.count
  local want = amount and math.min(amount, n) or n
  if want <= 0 then return 0 end
  local inv = target_inventory(dst, stack)
  if not inv then return 0 end
  local function left() return stack.valid and stack.valid_for_read and stack.count or 0 end
  if want >= n then
    inv.transfer_from_stack(stack)
    return n - left()
  end
  -- (Part of it: into stacks of the same item first, then empty slots, each by transfer_stack's amount.)
  local name = stack.name
  for pass = 1, 2 do
    for i = 1, #inv do
      local moved = n - left()
      if moved >= want or left() == 0 then return moved end
      local slot = inv[i]
      local fits = pass == 1 and slot.valid_for_read and slot.name == name or (pass == 2 and not slot.valid_for_read)
      if fits then slot.transfer_stack(stack, want - moved) end
    end
  end
  return n - left()
end

-- Moves up to `amount` (nil: all) of `name` at `quality` (default normal) from the inventory `src` into
-- `dst` (as move_stack), stack by stack; returns how many moved.
function M.move_items(src, dst, name, quality, amount)
  local moved, id = 0, {name = name, quality = quality or "normal"}
  for _ = 1, #src do
    if amount and moved >= amount then break end
    local stack = src.find_item_stack(id)
    if not stack then break end
    local n = M.move_stack(stack, dst, amount and (amount - moved) or nil)
    if n <= 0 then break end
    moved = moved + n
  end
  return moved
end

-- Moves up to `amount` of `name` at `quality` (default normal) off the transport line `line` into `dst` (as
-- move_stack), the items' own stacks; returns how many moved. (Taking one off makes the line's other stacks
-- read before invalid: the line is read again after each.)
function M.move_off_line(line, dst, name, quality, amount)
  quality = quality or "normal"
  local moved = 0
  for _ = 1, 64 do
    if moved >= amount then break end
    local found
    for _, it in ipairs(line.get_detailed_contents()) do
      local st = it.stack
      if st.valid_for_read and st.name == name and st.quality.name == quality then found = st break end
    end
    if not found then break end
    local n = M.move_stack(found, dst, amount - moved)
    if n <= 0 then break end
    moved = moved + n
  end
  return moved
end

-- An entity's inventories in the order things are taken from it: a machine's output first, then the rest by
-- index (as LuaEntity.remove_item reached them all); a character's main inventory, then ammo and trash.
function M.inventories(entity)
  local out, seen = {}, {}
  local function add(inv)
    if inv and not seen[inv.index] then
      seen[inv.index] = true
      out[#out + 1] = inv
    end
  end
  if entity.object_name == "LuaPlayer" then add(entity.get_main_inventory()); return out end
  if entity.type == "character" then
    for _, i in ipairs({defines.inventory.character_main, defines.inventory.character_ammo, defines.inventory.character_trash}) do
      add(entity.get_inventory(i))
    end
    return out
  end
  if entity.type == "furnace" or entity.type == "assembling-machine" then add(entity.get_output_inventory()) end
  for i = 1, entity.get_max_inventory_index() do add(entity.get_inventory(i)) end
  return out
end

-- Moves up to `amount` (nil: all) of `name` at `quality` out of `entity` (its inventories in M.inventories'
-- order) into `dst`; returns how many moved.
function M.move_from(entity, dst, name, quality, amount)
  local moved = 0
  for _, inv in ipairs(M.inventories(entity)) do
    if amount and moved >= amount then break end
    moved = moved + M.move_items(inv, dst, name, quality, amount and (amount - moved) or nil)
  end
  return moved
end

function M.fail(message)
  error({expected = true, message = message}, 0)
end

-- What players call things, for guessing the item an unknown name meant ("wooden-box" -> wooden-chest).
local SYNONYMS = {box = "chest", crate = "chest", storage = "chest", plank = "wood", planks = "wood", log = "wood",
  logs = "wood", plate = "plate", plates = "plate", gear = "gear", gears = "gear", cog = "gear", miner = "drill",
  smelter = "furnace", oven = "furnace", rock = "stone", rocks = "stone", ore = "ore", wire = "cable", cables = "cable",
  pole = "pole", poles = "pole", belt = "belt", belts = "belt", conveyor = "belt", arm = "inserter", pipes = "pipe",
  assembler = "assembling", science = "science", pack = "pack"}

local ITEM_ALIASES = {ammo = "firearm-magazine", bullets = "firearm-magazine", magazine = "firearm-magazine",
  magazines = "firearm-magazine", ["iron-plates"] = "iron-plate", ["copper-plates"] = "copper-plate", gun = "pistol"}

local function words(name)
  local out = {}
  for word in name:lower():gmatch("[%a%d]+") do out[SYNONYMS[word] or word] = true end
  return out
end

-- "Did you mean ...": the item name sharing the most words with `name` (after synonyms), or nil.
function M.suggest(name)
  if type(name) ~= "string" then return nil end
  -- Player words for one item ("make 100 ammo" found flamethrower ammo by word overlap).
  local alias = ITEM_ALIASES[name:lower()]
  if alias and prototypes.item[alias] then return alias end
  local wanted = words(name)
  local best, best_score = nil, 0
  for item_name, proto in pairs(prototypes.item) do
    if not proto.hidden then
      local score, extra = 0, 0
      for word in pairs(words(item_name)) do
        if wanted[word] then score = score + 1 else extra = extra + 1 end
      end
      score = score - extra * 0.1 -- prefer the plainer name: wooden-chest over a longer one
      if score > best_score then best, best_score = item_name, score end
    end
  end
  return best
end

local ALL_KINDS = {"item", "fluid", "entity", "recipe", "tile", "technology"}

-- `name` is a prototype of one of `kinds` (prototypes.<kind> table names).
local function known(name, kinds)
  for _, kind in ipairs(kinds) do
    if prototypes[kind][name] then return true end
  end
  return false
end

-- Game words that name no prototype, read as the thing they stand for (only when that exists as a kind asked).
local NAME_ALIASES = {tree = "wood", trees = "wood", log = "wood", logs = "wood"}

-- A natural name that is no prototype ("the Stone bricks", "iron_plate", "tree") read as the one it means:
-- lowercase, no leading article, spaces/underscores to hyphens, then a plural ("s", "es", "ies") made
-- singular, or an alias. `kinds` (default all) are the prototype kinds the argument takes ({"recipe"} for
-- craft's recipe), so it's read only as one of those. Nil when it names one of any kind already, or none of
-- `kinds`, or when the plural could be two different names.
function M.natural_name(name, kinds)
  if type(name) ~= "string" or name == "" or known(name, ALL_KINDS) then return nil end
  kinds = kinds or ALL_KINDS
  local n = name:lower():gsub("^%s+", ""):gsub("%s+$", "")
  n = n:gsub("^an?%s+", ""):gsub("^the%s+", ""):gsub("^some%s+", ""):gsub("[%s_]+", "-")
  if known(n, kinds) then return n end
  local found
  local single, es, ies = n:match("^(.+)s$"), n:match("^(.+)es$"), n:match("^(.+)ies$")
  if es and not (es:match("[sxzo]$") or es:match("[cs]h$")) then es = nil end
  for _, candidate in pairs({single, es, ies and (ies .. "y")}) do
    if known(candidate, kinds) then
      if found and found ~= candidate then return nil end
      found = candidate
    end
  end
  local alias = NAME_ALIASES[n]
  if not found and alias and known(alias, kinds) then found = alias end
  return found
end

-- " Did you mean wooden-chest?" or "".
function M.did_you_mean(name)
  local guess = M.suggest(name)
  return guess and guess ~= name and (" Did you mean " .. guess .. "?") or ""
end

-- Who may plan this tick: one search slice a tick across every goal and owner (outposts, fluid lines), the goals
-- asking taking turns (a queue in storage kept by who asked last; a goal that stops asking drops out after 300
-- ticks). `clock` (tests) stands in for game.tick. In storage: a peer joining, or a save loaded, must see the same
-- queue and the same last-served tick.
function M.turn(id, clock, ready)
  storage.outpost_turn = storage.outpost_turn or {tick = -1, q = {}}
  local turn = storage.outpost_turn
  local now = clock or game.tick
  local q = turn.q
  -- (A place is kept while the work still asks: engineers decide in turn, each every 30 ticks times their number, so the
  -- time without asking that gives a place up grows with it.)
  local ttl = 600 + 60 * table_size(storage.engineers)
  for i = #q, 1, -1 do
    if now - q[i][2] > ttl or now < q[i][2] then table.remove(q, i) end
  end
  local mine
  for _, x in ipairs(q) do if x[1] == id then mine = x end end
  if not mine then mine = {id, now}; q[#q + 1] = mine end
  mine[2] = now
  -- (`ready` false: it asks and keeps its place but isn't served, say for want of the tick's budget.)
  if ready == false or turn.tick == now or q[1] ~= mine then return false end
  turn.tick = now
  table.remove(q, 1)
  return true
end

-- The tick's shared planning budget: fluid-line searches, their sweeps and verdicts draw on it, so a tick with several
-- of them is as long as one (units as fluid_line's: about 50 microseconds). In storage; `clock` stands in for game.tick.
M.TICK_UNITS = 24
local function budget(clock)
  local now = clock or game.tick
  local b = storage.tick_budget
  if not b or b.tick ~= now then b = {tick = now, used = 0}; storage.tick_budget = b end
  return b
end
-- Units still free this tick.
function M.budget_left(clock) return M.TICK_UNITS - budget(clock).used end
-- Takes up to `n` units; returns how many it got.
function M.take(n, clock)
  local b = budget(clock)
  local got = math.max(0, math.min(n, M.TICK_UNITS - b.used))
  b.used = b.used + got
  return got
end
-- One engineer's decision a tick (the keep-busy and goal decision that can search, survey and plan): the engineers take
-- turns, in id order starting after the one served last (`storage.decision_turn`: the tick it was served and who), so with
-- several engineers ready none is passed over by the ones before it. Engineers busy with a job never ask. `clock` (tests)
-- stands in for game.tick.
function M.decision_order()
  local order = M.engineer_order()
  local last = (storage.decision_turn or {}).last
  local start = 1
  for i, id in ipairs(order) do
    if last ~= nil and id > last then start = i break end
  end
  local out = {}
  for i = 0, #order - 1 do out[#out + 1] = order[(start - 1 + i) % #order + 1] end
  return out
end
function M.decision_turn(id, clock)
  local now = clock or game.tick
  local d = storage.decision_turn
  if not d then d = {tick = -1}; storage.decision_turn = d end
  if d.tick == now then return d.id == id end
  d.tick, d.id, d.last = now, id, id
  return true
end

-- A rate kept per minute, said per second (the owner's and the model's unit): `per_s` the number with three significant digits
-- (0.0167, 0.2, 1.5), `rate_text` "0.2/s".
function M.per_s(per_minute) return tonumber(string.format("%.3g", per_minute / 60)) end
function M.rate_text(per_minute) return M.per_s(per_minute) .. "/s" end
-- The same rounded DOWN to three significant digits: a limit said as "ask for at most X/s" must itself pass (rounding to nearest may go over).
function M.per_s_down(per_minute)
  local v = per_minute / 60
  if not (v > 0) then return 0 end
  local scale = 10 ^ (math.floor(math.log(v, 10) + 1e-12) - 2)
  return tonumber(string.format("%.3g", math.floor(v / scale + 1e-9) * scale))
end
function M.rate_text_down(per_minute) return M.per_s_down(per_minute) .. "/s" end

-- Takes `n` units or none; whether it did.
function M.afford(n, clock)
  local b = budget(clock)
  if M.TICK_UNITS - b.used < n then return false end
  b.used = b.used + n
  return true
end

-- Whether lab prototype `proto` takes every science pack technology `tech` needs (any lab, without a `tech`).
function M.lab_takes(proto, tech)
  local inputs = {}
  for _, name in ipairs(proto.lab_inputs or {}) do inputs[name] = true end
  for _, i in ipairs(tech and tech.research_unit_ingredients or {}) do
    if not inputs[i.name] then return false end
  end
  return true
end

-- Labs of `force` on `surface` that take `tech`'s packs, and how many labs there are at all.
function M.labs_for(force, surface, tech)
  local compatible, all = 0, 0
  for _, lab in ipairs(surface.find_entities_filtered{type = "lab", force = force}) do
    all = all + 1
    if M.lab_takes(lab.prototype, tech) then compatible = compatible + 1 end
  end
  return compatible, all
end

-- Every lab type the force can make on this surface now (its recipe enabled, its surface conditions met), by name with the vanilla lab first:
-- the planet's own lab (Lignumis's wood-lab) is named so nobody assumes the vanilla one. With `tech`, only the ones taking its packs.
function M.makeable_labs(force, surface, tech)
  local names, out = {}, {}
  for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do names[#names + 1] = name end
  table.sort(names, function(a, b) if (a == "lab") ~= (b == "lab") then return a == "lab" end return a < b end)
  for _, name in ipairs(names) do
    local proto = prototypes.entity[name]
    local item = proto.items_to_place_this and proto.items_to_place_this[1]
    local recipe = item and force.recipes[item.name]
    local fits = true
    for _, c in ipairs(proto.surface_conditions or {}) do
      local ok, value = pcall(surface.get_property, c.property)
      if ok and value and ((c.min and value < c.min) or (c.max and value > c.max)) then fits = false end
    end
    if recipe and recipe.enabled and fits and (not tech or M.lab_takes(proto, tech)) then out[#out + 1] = name end
  end
  return out
end

-- The first lab (the vanilla one, then by name) the force can make here that takes `tech`'s packs: its recipe enabled and
-- its surface conditions met. Nil and why when there's none (the packs it would need, what locks each).
function M.lab_to_make(force, surface, tech)
  local names = {}
  for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do names[#names + 1] = name end
  table.sort(names, function(a, b) if (a == "lab") ~= (b == "lab") then return a == "lab" end return a < b end)
  local why = {}
  for _, name in ipairs(names) do
    local proto = prototypes.entity[name]
    if M.lab_takes(proto, tech) then
      local item = proto.items_to_place_this and proto.items_to_place_this[1]
      local recipe = item and force.recipes[item.name]
      local fits = true
      for _, c in ipairs(proto.surface_conditions or {}) do
        local ok, value = pcall(surface.get_property, c.property)
        if ok and value and ((c.min and value < c.min) or (c.max and value > c.max)) then fits = false end
      end
      if not (recipe and recipe.enabled) then why[#why + 1] = name .. "'s recipe is locked"
      elseif not fits then why[#why + 1] = name .. " doesn't work here"
      else return name end
    end
  end
  local packs = {}
  for _, i in ipairs(tech and tech.research_unit_ingredients or {}) do packs[#packs + 1] = i.name end
  return nil, "no lab the engineer can make takes " .. (#packs > 0 and table.concat(packs, ", ") or "its packs") ..
    (#why > 0 and (" (" .. table.concat(why, "; ") .. ")") or "")
end

-- A mod can replace what was just built (the mortar turrets are swapped for tilted ones on the build event): the one that stands there now.
function M.settled(entity, surface, force, proto_name, position)
  if entity and entity.valid then return entity end
  local ok, kind = pcall(function() return prototypes.entity[proto_name].type end)
  if not ok then return nil end
  return surface.find_entities_filtered{position = position, radius = 2, force = force, type = kind}[1]
end

return M
