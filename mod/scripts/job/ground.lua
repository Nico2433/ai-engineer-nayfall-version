-- GROUND: what keeps a building from standing on a spot. It gathers the facts, asks job/ground_decide and words its no. It takes nothing
-- away, writes nothing and tells nobody.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local smelter = require("scripts.core.smelter")
local memory = require("scripts.crew.memory")
local site = require("scripts.knowledge.site")
local goals = require("scripts.production.goals")
local ledger = require("scripts.knowledge.parts")
local farms = require("scripts.knowledge.goals_ledger")
local D = require("scripts.job.ground_decide")
local by_type = require("scripts.core.built")

local M = {}

local PASSABLE = {}
for _, t in ipairs(geometry.PASSABLE) do PASSABLE[t] = true end

-- The goal reservation the box runs into (goals.reservation: read live, `own` a goal whose ground is never in its own way), or nil.
function M.reserved(rec, box, own) return goals.reservation(rec, rec.entity.surface.name, box, own) end

-- What the base runs on: it isn't moved out of a part's way (a furnace is a machine to the game, and is).
local KEEP = {boiler = true, generator = true, ["offshore-pump"] = true, pipe = true, ["pipe-to-ground"] = true, lab = true,
  ["assembling-machine"] = true, radar = true, ["transport-belt"] = true, ["underground-belt"] = true, splitter = true, inserter = true}

local function fact(rec, x, r, proto)
  local f = {entity = x, type = x.type, name = x.name, box = x.bounding_box, unit = x.unit_number ~= nil}
  -- (Only what it built is asked who touched it: the game has no last user for a tree.)
  if r.mine and by_type.own(rec, x.unit_number) then
    f.ours = true
    f.touched = x.last_user ~= nil
    f.base = KEEP[x.type] == true and not smelter.is(x)
    if r.keeps then
      f.goal = ledger.of_goal(x.unit_number)
      -- (A chest of keep-busy's own works is full by its nature, and its own to move: a longer coal belt goes through the mine's.)
      f.kept = memory.role_of(rec, x) ~= nil
        or (x.type == "container" or x.type == "logistic-container") and not ledger.of_works(x.unit_number) and not x.get_inventory(defines.inventory.chest).is_empty()
    end
  end
  -- (Asked without a record by a look at a spot alone: it has no farm.)
  if proto and r.clears and x.type == "plant" and rec.id then f.crop = farms.crop_kept(rec, proto.type, x.position) end
  return f
end

-- Whether `other` is this engineer's to move out of a part's way.
function M.movable(rec, other) return D.movable(fact(rec, other, D.ROWS.works)) end

-- What stands there, as facts: what the building would collide with, or all that lies in its box.
local function things(rec, part, proto, r)
  local surface, dir, out = rec.entity.surface, part.direction or 0, {}
  if not proto then return out end
  local found = r.find == "box" and surface.find_entities_filtered{area = geometry.footprint(proto, part.position, dir, 0), type = geometry.PASSABLE, invert = true}
    or geometry.in_the_way(surface, proto, part.position, dir)
  for _, x in ipairs(found) do
    local upgraded = r.upgrade and x.type == proto.type and math.abs(x.position.x - part.position.x) < 0.1
      and math.abs(x.position.y - part.position.y) < 0.1
    local passed = PASSABLE[x.type]
    if r.all then passed = x.type == "resource" end
    if not (passed or upgraded) then out[#out + 1] = fact(rec, x, r, proto) end
  end
  return out
end

-- The player's build check: whether the game lets it stand there now, whoever stands on the spot.
local function manual(e, part)
  return e.surface.can_place_entity{name = part.name, position = part.position, direction = part.facing or util.direction_arg(part.direction or 0),
    force = e.force, build_check_type = defines.build_check_type.manual}
end

-- Whether the game lets the part stand there as this row asks it (with no gate, a row is asked about a spot already refused).
local function allowed(e, part, r)
  if r.gate == "build" then
    return ledger.stands_at(e.surface, e.force, part.name, part.position, part.direction) ~= nil
      or util.can_build(e.surface, e.force, part.name, part.position, part.direction or 0)
  end
  if r.gate == "engine" then return util.standing(e.surface, e.force, part.name, part.position) ~= nil or manual(e, part) end
  if r.gate == "manual" then return manual(e, part) end
  return false
end

-- part = {name, position, direction (0-3), facing = the game's own direction (else from `direction`), own = a goal's id or nil,
-- free = no goal's ground binds it (it isn't read then), box = a tile's ghost's, which has no name}; `row`: of
-- ground_decide.ROWS. Returns D.decide's answer.
function M.at(rec, part, row)
  local r, surface = D.ROWS[row], rec.entity.surface
  local proto, dir = part.name and prototypes.entity[part.name], part.direction or 0
  local f = {}
  -- (In the order of the no's, and none is asked after one that holds.)
  if r.mod and part.name then f.mod = util.kept_out(surface, rec.entity.force, part.name, part.position) end
  if r.goal and not (f.mod or part.free) then
    local foot = part.box or geometry.footprint(proto, part.position, dir)
    f.goal = M.reserved(rec, foot, part.own)
    -- (Only where a goal holds the ground is its plan read; only an own goal's can be.)
    if r.goal == "ahead" and f.goal and f.goal.goal then
      f.goal.ahead = goals.part_ahead(rec, goals.get(rec.id, f.goal.goal), part.name, part.position, foot)
    end
  end
  if proto and not (f.mod or f.goal) then
    if r.tower then f.tower = site.tower_refusal(surface, rec.entity.force, part.name, part.position, dir) ~= nil end
  end
  if r.find and not allowed(rec.entity, part, r) then
    f.refused, f.things = true, things(rec, part, proto, r)
    if r.water and proto and not f.things[1] then
      f.water = surface.count_tiles_filtered{area = geometry.footprint(proto, part.position, dir), collision_mask = "water_tile"} > 0
    end
  end
  -- (A tile's ghost of its force under it: the ground it stands on is still to come.)
  if r.laying and proto and f.refused then
    f.laying = surface.find_entities_filtered{type = "tile-ghost", force = rec.entity.force, limit = 1,
      area = geometry.footprint(proto, part.position, dir, 0)}[1]
  end
  local answer = D.decide(f, row)
  answer.surface, answer.position, answer.engineer = surface, part.position, rec.entity
  return answer
end

-- What a thing in the way is called.
local function called(t, engineer)
  local x = t.entity
  if x == engineer then return "you (the engineer is standing there)" end
  if x.type == "character" and x.player then return "player " .. x.player.name .. " standing there" end
  return x.type == "item-entity" and "items on the ground" or t.name
end

-- An answer's no as a sentence, or nil.
function M.said(answer)
  local no = answer.no
  if no == "mod" then return answer.mod end
  if no == "goal" then return answer.goal.why end
  if no == "tower" then return "in an agricultural tower's planting area" end
  if no == "taken" then
    local named = {}
    for i, t in ipairs(answer.things) do named[i] = {name = called(t, answer.engineer), box = t.box} end
    return geometry.areas(named)
  end
  if no == "water" then return "water" end
  if no == "refused" then
    local tile = util.tile(answer.surface, answer.position.x, answer.position.y)
    return tile and ("ground it can't stand on (" .. tile.name .. ")") or "ground the game hasn't made yet"
  end
end

return M
