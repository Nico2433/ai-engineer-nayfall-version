-- The one place the rest of the mod reaches the shared helpers. The parts in core/ hold the code; this facade
-- re-exports each by assignment (same keys, same values) and keeps what is written from outside (`tower_ok`, set by
-- knowledge/site.lua; `can_build` reads it through this table at call time).
local containers = require("scripts.core.containers")
local geometry = require("scripts.core.geometry")
local proto = require("scripts.core.proto")
local inventory = require("scripts.core.inventory")
local event_queue = require("scripts.core.event_queue")
local access = require("scripts.core.access")
local names = require("scripts.core.names")
local budget = require("scripts.core.budget")
local labs = require("scripts.core.labs")
local enemies = require("scripts.core.enemies")
local words = require("scripts.words.init")

local M = {}
function M.owners_hear() end -- (core/guard.lua's to set)

M.distance = geometry.distance
M.pos = geometry.pos
M.direction_to = geometry.direction_to
M.direction_arg = geometry.direction_arg
M.direction_name = geometry.direction_name
M.direction_count = geometry.direction_count
M.facing = geometry.facing
M.direction_index = geometry.direction_index
M.PASSABLE = geometry.PASSABLE
M.body_radius = geometry.body_radius

M.unlockers = proto.unlockers
M.categories = proto.categories
M.crafted_by = proto.crafted_by
M.drill_target = proto.drill_target
M.drop_belt = proto.drop_belt
M.gives_fluid = proto.gives_fluid
M.energy_kind = proto.energy_kind
M.status_name = proto.status_name
M.settled = proto.settled
M.remote_driving = proto.remote_driving

M.contents = inventory.contents
M.held = inventory.held
M.move_stack = inventory.move_stack
M.move_items = inventory.move_items
M.move_off_line = inventory.move_off_line
M.inventories = inventory.inventories
M.move_from = inventory.move_from
M.feed_turret = inventory.feed_turret
M.turret_spare, M.for_turrets, M.turret_total, M.gun_short = inventory.turret_spare, inventory.for_turrets, inventory.turret_total, inventory.gun_short
M.gun_holds = inventory.gun_holds

M.emit = event_queue.emit
M.first_engineer = event_queue.first_engineer
M.engineer_order = event_queue.engineer_order
M.engineer_ids = event_queue.engineer_ids

M.may_use = access.may_use
M.may_work = access.may_work
M.default_model = access.default_model
M.owns_app = access.owns_app
M.owned_selected = access.owned_selected
M.find_player = access.find_player
M.find_engineer = access.find_engineer
M.asking = access.asking
M.asker, M.as = access.asker, access.as
M.owner_since = access.owner_since
M.asker_name = access.asker_name
M.people_text = access.people_text

M.natural_name = names.natural_name
M.did_you_mean = names.did_you_mean
M.per_s = names.per_s
M.rate_text = names.rate_text
M.rate_text_down = names.rate_text_down

M.turn = budget.turn
M.TICK_UNITS = budget.TICK_UNITS
M.budget_left = budget.budget_left
M.take = budget.take
M.SEARCH_UNITS = budget.SEARCH_UNITS
M.afford = budget.afford
M.decision_order = budget.decision_order
M.decision_turn = budget.decision_turn

-- The building `name` of `force` (nil: anyone's) standing at p, within `radius`, or nil: the one rule for "one is there already".
function M.standing(surface, force, name, p, radius)
  return surface.find_entities_filtered{name = name, force = force, position = p, radius = radius or 0.6, limit = 1}[1]
end
-- The same by type (one, or a list).
function M.standing_type(surface, force, type, p, radius)
  return surface.find_entities_filtered{type = type, force = force, position = p, radius = radius or 0.6, limit = 1}[1]
end
-- Room for a `name` near `from`: the first spot the game finds by each of `offsets` ({x, y}) in turn that `ok` takes, or nil.
function M.room_near(surface, name, from, offsets, ok)
  for _, at in ipairs(offsets) do
    local p = surface.find_non_colliding_position(name, {from.x + at[1], from.y + at[2]}, 8, 1)
    if p and ok(p) then return p end
  end
end

-- Something changed that an engineer with nothing to do should look at again (autopilot's idle wait): research, a job or goal; with
-- `entity`, that building put up or gone, which only its own force's engineers on its surface look at (M.built_rev), a bit later.
function M.stir(entity)
  if not entity then storage.stir = (storage.stir or 0) + 1 return end
  if not (entity.valid and entity.unit_number) then return end -- (a tree, a rock)
  local key = entity.force.index .. "|" .. entity.surface.index
  storage.built_revs = storage.built_revs or {}
  storage.built_revs[key] = (storage.built_revs[key] or 0) + 1
end

function M.built_rev(force, surface)
  local key = force.index .. "|" .. surface.index
  return (storage.built_revs or {})[key] or 0
end

M.lab_takes = labs.lab_takes
M.labs_for = labs.labs_for
M.makeable_labs = labs.makeable_labs
M.lab_to_make = labs.lab_to_make

M.NEST_CLEARANCE = enemies.NEST_CLEARANCE
M.enemy_bases = enemies.enemy_bases
M.base_near = enemies.base_near

-- How worrying an enemy at distance `d` is, in words (the AI misjudges raw tile distances).
function M.threat(d)
  if d <= 20 then return "close: in attack range" end
  if d <= 50 then return "nearby: keep an eye on it" end
  return "far: no threat, ignore unless it comes closer"
end

-- The world's fuel a burner inserter gets as it's placed (jobs' place; goals gather it first): an empty one
-- where burner leech is on (Lignumis) takes fuel out of its furnace and can drop some into the output chest.
M.PRIME_FUEL = 5

-- What failed or found nothing is tried again this much later (five minutes): one name for it.
M.RETRY_TICKS = 5 * 60 * 60

-- Ticks of real mining of one tree, rock or item after which it is given up, or taken by the instant mine_entity.
M.DIG_TICKS = 20 * 60

-- Whether `name` can go at p facing dir (0-3) once the trees and rocks there are chopped (the place job
-- does that first, like a player would). Trees never make a spot unusable: in a forest every spot has some.
-- `removable` (unit numbers as keys) is what gets picked up first, so it doesn't count either. Nor inside an
-- agricultural tower's planting area unless it's logistics (util.tower_ok, site.lua).
-- (site.lua sets tower_ok: production buildings stay out of agricultural towers' planting areas.)
function M.tower_ok() return true end
-- (site.lua sets warm_ok too: where machines freeze, a machine goes only where it stays warm, site.stays_warm.)
function M.warm_ok() return true end
-- What a building does more of than another of its fast-replace group: speed, slots, reach; 0 where there is nothing to compare.
function M.rank(p, quality)
  local t = p.type
  if t == "transport-belt" or t == "underground-belt" or t == "splitter" then return p.belt_speed end
  if t == "inserter" then return p.get_inserter_rotation_speed(quality) end
  if t == "assembling-machine" or t == "furnace" then return p.get_crafting_speed(quality) end
  if containers.is_chest(t) then return p.get_inventory_size(defines.inventory.chest, quality) end
  if t == "electric-pole" then return proto.wire_of(p.name, quality) / 1000 + proto.supply_of(p.name, quality) end
  if t == "mining-drill" then return p.mining_speed end
  return 0
end

-- Whether the standing `old` does less than a `name` of normal quality would.
function M.lower(old, name)
  local proto = prototypes.entity[name]
  return old.type == proto.type and M.rank(old.prototype, old.quality.name) < M.rank(proto, "normal")
end

-- Why a planner's `proto` of `quality` leaves the standing `old` (of its fast-replace group, on its spot) where it is, or nil when it
-- may take its place: the one rule, asked by can_build and by the build itself (job/build_site.lua). Tiers are compared within a
-- type only; a splitter into a belt row is a tap, whatever the belt's tier. Another quality is a replacement like any: only named.
function M.why_kept(old, proto, quality)
  if proto.type == "splitter" and old.type == "transport-belt" then return nil end
  if old.name == proto.name then
    if old.quality.name ~= quality then return {code = "kept_quality", quality = old.quality.name} end
    return nil
  end
  if old.type == proto.type then
    local new, had = M.rank(proto, quality), M.rank(old.prototype, old.quality.name)
    if new < had then return {code = "kept_better", name = proto.name} end
    if new > had then return nil end
  end
  return {code = "kept_other_kind", name = proto.name}
end

-- Another building of `name`'s fast-replace group on the ground: the game's check calls that free (it could be replaced), but a script
-- builds on top of it (job/build_site.lua replaces or refuses), so a site search asks what the build would answer (why_kept). One a
-- person put there counts as kept: whether its owner lets this engineer work it isn't known here. The same name standing is taken
-- already (can_place_cold). Only what could be replaced can have made the game say yes: the others of the group with the same
-- footprint (for a belt the splitters too, for a splitter the belts). Read from the prototypes once a name.
local kin = {}
local function kin_of(name)
  local proto = prototypes.entity[name]
  local group, type, w, h = proto.fast_replaceable_group, proto.type, proto.tile_width, proto.tile_height
  local belt = type == "transport-belt" or type == "underground-belt"
  local splitter = type == "splitter"
  local names = {}
  for other, q in pairs(group and prototypes.entity or {}) do
    if other ~= name and q.fast_replaceable_group == group and ((q.tile_width == w and q.tile_height == h) or (belt and q.type == "splitter")
        or (splitter and (q.type == "transport-belt" or q.type == "underground-belt"))) then
      names[#names + 1] = other
    end
  end
  local box = proto.collision_box.right_bottom
  return {names = names, hx = box.x - 0.1, hy = box.y - 0.1, splitter = splitter}
end
local function group_taken(surface, force, name, p, dir, removable)
  local k = kin[name]
  if not k then k = kin_of(name); kin[name] = k end
  if not k.names[1] then return false end
  local x, y, hx, hy = p.x or p[1], p.y or p[2], k.hx, k.hy
  if dir == 1 or dir == 3 then hx, hy = hy, hx end
  for _, o in ipairs(surface.find_entities_filtered{area = {{x - hx, y - hy}, {x + hx, y + hy}}, name = k.names}) do
    if not (removable and removable[o.unit_number]) then
      local over = k.splitter and o.type == "transport-belt"
      -- (A force by its object, its name or its index.)
      local ours = o.force == force or o.force.name == force or o.force.index == force
      if not ours or o.last_user or not (over or (math.abs(o.position.x - x) < 0.1 and math.abs(o.position.y - y) < 0.1))
          or M.why_kept(o, prototypes.entity[name], "normal") then return true end
    end
  end
  return false
end
-- Why nothing of ours stands at `p`, or nil: a mod takes away what is built within a distance of hostile things (M.keep_out,
-- set by compat/loader: that distance, 0 where no pack asks it, and the types). One search a 32-tile square a tick, however many
-- tiles of it are asked; vehicles are let be.
local CELL = 32
local guarded = {}
function M.kept_out(surface, force, name, p)
  local range, types = 0, nil
  if M.keep_out then range, types = M.keep_out() end
  if range <= 0 then return nil end
  local kind = prototypes.entity[name].type
  if kind == "car" or kind == "spider-vehicle" then return nil end
  if type(force) ~= "userdata" then force = game.forces[force] end
  local x, y = p.x or p[1], p.y or p[2]
  local cx, cy = math.floor(x / CELL), math.floor(y / CELL)
  if guarded.tick ~= game.tick then guarded = {tick = game.tick} end
  local key = surface.index .. " " .. force.index .. " " .. cx .. " " .. cy -- (no key of the save)
  local found = guarded[key]
  if not found then
    found = {}
    -- (The square's half diagonal and a tile more.)
    local mid = {x = (cx + 0.5) * CELL, y = (cy + 0.5) * CELL}
    for _, o in ipairs(enemies.near(surface, force, mid, range + CELL * 0.75, types)) do
      found[#found + 1] = {position = o.position, reach = range + 1 + M.body_radius(o.prototype)}
    end
    guarded[key] = found
  end
  for _, o in ipairs(found) do
    local dx, dy = o.position.x - x, o.position.y - y
    if dx * dx + dy * dy <= o.reach * o.reach then
      return "this map's mods remove what I build within " .. range .. " tiles of a nest"
    end
  end
end
-- `own_tower` (a unit number): a part of that tower's seed loop: its area allows it, and plants there are chopped too.
-- `can_place_cold` is the spot check without warmth: a planner that tells "it freezes here" apart from "no room" (belt lines' NO_WARM_SITE,
-- outposts, fluid lines, farms, the hand machines' fallback spot) asks it and checks warmth itself; `can_build` is it plus warmth, asked
-- only once the spot is placeable (nearly nothing on a planet where nothing freezes).
function M.can_place_cold(surface, force, name, p, dir, removable, adjacent, own_tower)
  if M.kept_out(surface, force, name, p) or not M.tower_ok(surface, name, p, dir, adjacent, own_tower) then return false end
  -- (The game would turn the same building standing there, a turret that swung round to shoot too: that spot is taken, unless it goes first.)
  if surface.can_place_entity{name = name, position = p, direction = M.direction_arg(dir), force = force,
    build_check_type = defines.build_check_type.manual} and surface.count_entities_filtered{position = p, name = name, limit = 1} == 0 then return not group_taken(surface, force, name, p, dir, removable) end
  -- Only what gets cleared may stand between the game's no and our yes. As a ghost forced down it leaves that out (trees, rocks, items,
  -- characters) and still says no to the tiles (Aquilo's ice) and to a drill with no ore. It lets a pole stand in the sea, hence the
  -- water below; and it says no over what goes first (`removable`), which only the rest can judge.
  local ground = surface.can_place_entity{name = name, position = p, direction = M.direction_arg(dir), force = force,
    build_check_type = defines.build_check_type.blueprint_ghost, forced = true}
  if not (ground or removable) then return false end
  local foot = geometry.footprint(prototypes.entity[name], p, dir)
  local area = {{foot.left_top.x, foot.left_top.y}, {foot.right_bottom.x, foot.right_bottom.y}}
  if surface.count_tiles_filtered{area = area, collision_mask = "water_tile"} > 0 then return false end
  local passable = M.PASSABLE
  if own_tower then
    passable = {"plant"}
    for _, t in ipairs(M.PASSABLE) do passable[#passable + 1] = t end
  end
  if not removable then return surface.count_entities_filtered{area = area, type = passable, invert = true, limit = 1} == 0 end
  for _, other in ipairs(surface.find_entities_filtered{area = area, type = passable, invert = true}) do
    if not (other.unit_number and removable[other.unit_number]) then return false end
    ground = true
  end
  return ground
end

function M.can_build(surface, force, name, p, dir, removable, adjacent, own_tower)
  return M.can_place_cold(surface, force, name, p, dir, removable, adjacent, own_tower) and M.warm_ok(surface, name, p, dir)
end

-- can_build lets a character pass: a build walked up to steps out of its way (job/put_down). A script that puts one down at once
-- asks this too, or a body inside it can neither walk nor get a path. The game also puts a building of even size half a tile off a
-- tile's middle, where a search for a free place never looked. Where `name` asked for at `p` goes without covering a body: `p`
-- where it does, else the first of the places beside it that covers none, takes it and is `fine`; nil: none. `facing(place)`: the
-- game's direction it is built in there (nil: north): turned sideways, its sides change places.
function M.off_bodies(surface, force, name, p, facing, fine)
  local proto = prototypes.entity[name]
  local function sides(at) return (facing and facing(at) or 0) / 4 end -- (0-3, as footprint)
  local w, h = proto.tile_width, proto.tile_height
  if sides(p) % 2 == 1 then w, h = h, w end
  local x, y = geometry.snap(p.x, w), geometry.snap(p.y, h)
  for i, o in ipairs({{0, 0}, {-1, 0}, {0, -1}, {-1, -1}}) do
    local at = {x = x + (w % 2 == 0 and o[1] or 0), y = y + (h % 2 == 0 and o[2] or 0)}
    local d = sides(i == 1 and p or at)
    -- (A long one facing between two sides: the square of its longer side.)
    local area = (d % 1 == 0 or w == h) and geometry.footprint(proto, at, d, 0) or geometry.box_around(at, math.max(w, h) / 2)
    if surface.count_entities_filtered{area = area, type = "character", limit = 1} == 0 then
      if i == 1 then return p end
      if M.can_build(surface, force, name, at, d % 1 == 0 and d or 0) and (not fine or fine(at)) then return at end
    end
  end
end

-- The one marker for a result of what the engineer's script did that a player's character can't do by an action (the API has no build
-- action for a character, no way to repair, a teleport out of a trap, the starting items): `result.by_script = what`, a short phrase the
-- model reads as "this was not done the game's way" (joined to what it already says). Adds the field only; returns the result.
function M.by_script(result, what)
  result.by_script = result.by_script and (result.by_script .. "; " .. what) or what
  return result
end

-- (A localised string as well: raised where nothing guards - a script typed at the console - the game prints it; a table it can't read
-- aborts the game.)
function M.expected(message, fields)
  local err = {"", message, expected = true, message = message}
  for k, v in pairs(fields or {}) do err[k] = v end -- (into a table: the order is no decision)
  return err
end

-- `message`: a sentence, `walk` then the reason as data beside it when there is one: MOVEMENT's no (job/jobs_walking:
-- {code, words, at, by}) or another ({code = "making"}). Or `message` is the reason itself ({code, facts...}) and its
-- sentence is made from it (words/). Who builds new words round a caught failure passes the reason on (M.walk_no), and
-- who wants to know why reads it (jobs.lua keeps it as `job.no`), never the words.
function M.fail(message, walk)
  if type(message) == "table" and message.code then message, walk = words.say(message), message end
  error(M.expected(message, {walk = walk}), 0)
end

function M.walk_no(err)
  return type(err) == "table" and err.walk or nil
end

-- `fn(...)` with `t[key] = value` for as long as it runs, then the old value again, whatever happens; its error is raised again. For what a
-- module keeps outside `storage` for the length of a call: left behind by an error, a player who joins later has another value.
function M.during(t, key, value, fn, ...)
  local before = t[key]
  t[key] = value
  local out = table.pack(pcall(fn, ...))
  t[key] = before
  if not out[1] then error(out[2], 0) end
  return table.unpack(out, 2, out.n)
end

-- The words of a caught error, or why a goal stands still; never a table's address, which is another number on every player's machine.
function M.words(x)
  if type(x) ~= "table" then return tostring(x) end
  return tostring(x.message or x.reason or words.say(x))
end

-- A caught error that isn't one of ours (util.fail's are expected ends, `pending` an order handing over) is a bug: whoever catches
-- it and goes on says so here. Into the game's log, each one once (only the log is written: no game state), and to the owners in the
-- chat (`owners_hear`, set by core/guard.lua). `log_fault` is the first alone, and whether it was a fault: for what runs on one
-- machine and not another.
local logged = {}

-- The way to where an error was first thrown, by its text, for the log line alone: what anybody is answered stays as it was.
local ways = {}
local function note_way(err)
  if type(err) == "string" and not ways[err] then
    local frames = {}
    for frame in debug.traceback("", 2):gmatch("[^\n]*%.lua:%d+[^\n]*") do
      frames[#frames + 1] = frame:match("^%s*(.-)%s*$")
      if #frames == 4 then break end
    end
    ways[err] = table.concat(frames, " | ")
  end
  return err
end
-- `pcall`, for a catch that reports what it caught as a fault.
function M.try(fn, ...) return xpcall(fn, note_way, ...) end

function M.log_fault(said, err)
  -- (A count asked before the base was read: an expected refusal, but its asker forgot to wait. The log says which.)
  if type(err) == "table" and err.not_read then
    local line = said .. ": not_read, asked for a count before the base was read"
    if not logged[line] then
      logged[line] = true
      log("[ai-engineer] " .. line)
    end
    return false
  end
  if type(err) == "table" and (err.expected or err.pending) then return false end
  local text = said .. " raised an unexpected error: " .. (type(err) == "table" and serpent.line(err) or tostring(err))
    .. (ways[err] and " | from " .. ways[err] or "")
  if not logged[text] then
    logged[text] = true
    log("[ai-engineer] " .. text)
  end
  return true
end

-- `id`: the engineer whose turn or call it was; `what`: what the chat names (`said`, when nil).
function M.unexpected(said, err, id, what)
  -- (Not behind `logged`: that is this machine's memory, and what the chat has told is in `storage`.)
  if M.log_fault(said, err) then M.owners_hear(what or said, id, err) end
end

-- One engineer's turn of a pass over them: a fault of ours there costs that engineer this look and a line in the log, not the
-- player's game. (Whatever reaches this far is said, an error of util.fail's too.) False after a fault, else true and fn's first answer.
function M.guarded(what, id, fn, ...)
  local ok, out = M.try(fn, ...)
  if not ok then M.unexpected(what .. " of engineer #" .. id, type(out) == "table" and out.not_read and out or M.words(out), id, what) return false end
  return true, out
end

-- A tick handler's pass over the engineers: `fn(rec, id)` for each in `order` (nil: the one order), each guarded. `fn` answering true
-- ends the pass.
function M.each_engineer(what, fn, order)
  for _, id in ipairs(order or M.engineer_order()) do
    local rec = storage.engineers[id] -- (the pass itself may remove one)
    if rec then
      local _, done = M.guarded(what, id, fn, rec, id)
      if done then return end
    end
  end
end

-- The color engineer `rec` talks in, as "r,g,b" for rich text: its own (/ai color), lightened as far as the chat's dark background needs, as the
-- game does with a player's; else `other` (a color), else nil.
function M.chat_color(rec, other)
  local c = rec and rec.color
  if not c then return other and string.format("%.2f,%.2f,%.2f", other.r, other.g, other.b) end
  local r, g, b = c.r or c[1] or 1, c.g or c[2] or 1, c.b or c[3] or 1
  local light = 0.299 * r + 0.587 * g + 0.114 * b
  local k = light < 0.5 and (0.5 - light) / (1 - light) or 0
  return string.format("%.2f,%.2f,%.2f", r + (1 - r) * k, g + (1 - g) * k, b + (1 - b) * k)
end

-- `text` said in engineer `rec`'s name in the game chat, to everyone who may use it; with no colour of its own, in `other` (a player's).
function M.say(rec, text, other)
  for _, p in pairs(game.connected_players) do
    if M.may_use(rec, p) then
      p.print({"", "[color=" .. (M.chat_color(rec, other) or "1,1,1") .. "]", rec.name or {"ai-engineer.engineer"}, ":[/color] ", text})
    end
  end
end

-- The tile at (x, y), or nil where the game hasn't made the ground yet (any read of such a tile raises).
function M.tile(surface, x, y)
  local tile = surface.get_tile(x, y)
  if tile.valid then return tile end
end

-- A ghost the engineer laid (production/claims takes every other one for somebody's plan). Its own tags stay.
function M.mark_ghost(ghost)
  local tags = ghost.tags or {}
  tags.aie = true
  ghost.tags = tags
end

return M
