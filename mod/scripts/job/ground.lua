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

local M = {}

local PASSABLE = {}
for _, t in ipairs(geometry.PASSABLE) do PASSABLE[t] = true end

-- The goal reservation the box runs into (goals.reservation: read live, `own` a goal whose ground is never in its own way), or nil.
function M.reserved(rec, box, own) return goals.reservation(rec, rec.entity.surface.name, box, own) end

-- What the base runs on: it isn't moved out of a part's way (a furnace is a machine to the game, and is).
local KEEP = {boiler = true, generator = true, ["offshore-pump"] = true, pipe = true, ["pipe-to-ground"] = true, lab = true,
  ["assembling-machine"] = true, radar = true, ["transport-belt"] = true, ["underground-belt"] = true, splitter = true, inserter = true}

-- The area of a building's whole box at p facing dir (0-3); collision boxes are given facing north.
function M.box(name, p, dir)
  local b = prototypes.entity[name].collision_box
  local l, t, r, bt = b.left_top.x, b.left_top.y, b.right_bottom.x, b.right_bottom.y
  if dir == 1 or dir == 3 then l, t, r, bt = t, l, bt, r end
  return {{p.x + l, p.y + t}, {p.x + r, p.y + bt}}
end

-- The parts of a farm's own: its crops are cleared for these (jobs_place_spot.next_in_the_way, which keeps the same list).
local FARM_PARTS = {container = true, inserter = true, ["electric-pole"] = true}

local function fact(rec, x, r, proto)
  local f = {entity = x, type = x.type, name = x.name, box = x.bounding_box, unit = x.unit_number ~= nil}
  -- (Only what it built is asked who touched it: the game has no last user for a tree.)
  if r.mine and (rec.built or {})[x.unit_number] then
    f.ours = true
    f.touched = x.last_user ~= nil
    f.base = KEEP[x.type] == true and not smelter.is(x)
    if r.keeps then
      f.goal = ledger.of_goal(x.unit_number)
      f.kept = memory.role_of(rec, x) ~= nil
        or (x.type == "container" or x.type == "logistic-container") and not x.get_inventory(defines.inventory.chest).is_empty()
    end
  end
  -- (Asked without a record by a look at a spot alone: it has no farm.)
  if proto and r.clears and x.type == "plant" and rec.id then f.crop = not FARM_PARTS[proto.type] and farms.in_farm_area(rec, x.position) end
  return f
end

-- Whether `other` is this engineer's to move out of a part's way.
function M.movable(rec, other) return D.movable(fact(rec, other, D.ROWS.works)) end

-- What stands there, as facts: what the building would collide with, or all that lies in its box.
local function things(rec, part, proto, r)
  local surface, dir, out = rec.entity.surface, part.direction or 0, {}
  if not proto then return out end
  local found = r.find == "box" and surface.find_entities_filtered{area = M.box(part.name, part.position, dir), type = geometry.PASSABLE, invert = true}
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

-- Whether the game lets the part stand there as this row asks it (with no gate, a row is asked about a spot already refused).
local function allowed(e, part, r)
  if r.gate == "build" then
    return ledger.stands_at(e.surface, e.force, part.name, part.position, part.direction) ~= nil
      or util.can_build(e.surface, e.force, part.name, part.position, part.direction or 0)
  end
  if r.gate == "engine" then
    return util.standing(e.surface, e.force, part.name, part.position) ~= nil or e.surface.can_place_entity{name = part.name,
      position = part.position, direction = util.direction_arg(part.direction or 0), force = e.force,
      build_check_type = defines.build_check_type.manual}
  end
  return false
end

-- part = {name, position, direction (0-3), own = a goal's id or nil, box = a tile's ghost's, which has no name}; `row`: of
-- ground_decide.ROWS. Returns D.decide's answer.
function M.at(rec, part, row)
  local r, surface = D.ROWS[row], rec.entity.surface
  local proto, dir = part.name and prototypes.entity[part.name], part.direction or 0
  local f = {}
  -- (In the order of the no's, and none is asked after one that holds.)
  if r.mod and part.name then f.mod = util.kept_out(surface, rec.entity.force, part.name, part.position) end
  if r.goal and not f.mod then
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
  local answer = D.decide(f, row)
  answer.surface, answer.position = surface, part.position
  return answer
end

-- An answer's no as a sentence, or nil.
function M.said(answer)
  local no = answer.no
  if no == "mod" then return answer.mod end
  if no == "goal" then return answer.goal.why end
  if no == "tower" then return "in an agricultural tower's planting area" end
  if no == "taken" then return geometry.areas(answer.things) end
  if no == "water" then return "water" end
  if no == "refused" then
    local tile = util.tile(answer.surface, answer.position.x, answer.position.y)
    return tile and ("ground it can't stand on (" .. tile.name .. ")") or "ground the game hasn't made yet"
  end
end

return M
