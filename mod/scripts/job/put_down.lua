-- Job part, a procedure: putting one building, or what a ghost plans, where it goes: within reach, may it stand there at all, the
-- spot cleared by hand, the engineer out of its way, built. It chooses the next step and asks the engine of each; it tells nobody
-- and fails nothing: it gives back what was built, or a no. What it has got to is `job.down` (nil: a new part).
local util = require("scripts.core.util")
local ledger = require("scripts.knowledge.goals_ledger")
local ground = require("scripts.job.ground")
local shut_in = require("scripts.job.shut_in")
local approach = require("scripts.job.jobs_walking").approach
local geometry = require("scripts.core.geometry")
local engineer = require("scripts.crew.engineer")

local M = {}

local function box_of(part)
  return geometry.footprint(prototypes.entity[part.entity], part.position, util.direction_index(part.direction) or 0, 0)
end

-- How near it has to be to build.
local function near(e) return math.max(e.build_distance - 1, 2) end

-- The next thing to take by hand off the spot of `part`, or nil when it is clear; items lying there go into the pack on the way.
-- `skip`: things the mining couldn't take ({[unit_number] = true}).
-- (Not geometry.in_the_way: this picks what to clear by hand, plants and items included whether or not the building collides with them.)
local function next_in_the_way(e, part, rec, skip)
  for _, thing in ipairs(e.surface.find_entities_filtered{area = box_of(part),
      type = {"tree", "simple-entity", "item-entity", "plant"}}) do
    -- (A grown rock plant (Obsidiax's) in the way is harvested like a tree, but never a crop of one of the engineer's own farms' towers.)
    if thing.valid and thing.type == "plant" and not part.own_tower
        and rec and ledger.crop_kept(rec, prototypes.entity[part.entity].type, thing.position) then
      -- (left standing)
    elseif thing.valid and thing.type == "item-entity" then
      -- (What fits, with its state; the rest stays on the ground. By script, as the game itself hands a builder what lies where it
      -- builds; `picking_state` would take everything within its reach, off belts too.)
      util.move_stack(thing.stack, e.get_main_inventory())
      if thing.valid and not thing.stack.valid_for_read then thing.destroy() end
    elseif thing.valid and thing.minable and not (skip and skip[thing.unit_number or 0]) then
      return thing
    end
  end
end

-- The trees and rocks under `ghost` marked to be taken down, as the game does for a blueprint a player forces down: a robot can't
-- build over one that isn't marked, and hovers there. Returns those it marked, for M.unmark when the ghost is taken away.
function M.mark(ghost)
  local out = {}
  local box = geometry.footprint(ghost.ghost_prototype, ghost.position, util.direction_index(ghost.direction) or 0, 0)
  for _, thing in ipairs(ghost.surface.find_entities_filtered{area = box, type = {"tree", "simple-entity"}}) do
    if thing.minable and not thing.to_be_deconstructed() and thing.order_deconstruction(ghost.force) then out[#out + 1] = thing end
  end
  return out
end

function M.unmark(list, force)
  for _, thing in ipairs(list or {}) do
    if thing.valid and thing.to_be_deconstructed() then thing.cancel_deconstruction(force) end
  end
end

-- Where `body` steps to, off the ground of `box`, or nil.
function M.off(body, box) return (shut_in.stand(body, box)) end

-- The spot of `part` cleared at once, for what goes in the same tick as the building before it or not at all (a drill's chest).
function M.clear_at_once(e, part, rec)
  local thing = next_in_the_way(e, part, rec)
  while thing do
    if not e.mine_entity(thing, false) then break end
    thing = next_in_the_way(e, part, rec)
  end
end

-- One tick of clearing the spot, as a player does it: the character mines each tree or rock itself (mining_state on the selected
-- thing, upkept every tick like kind pickup; the game takes the mining time, gives the products to the character's inventory and
-- raises the events). True while something is still being mined, false when the spot is clear. A thing the mining doesn't finish in
-- util.DIG_TICKS ticks (or out of reach) is mined at once by mine_entity, the same mining as the player's but instant.
local function clear(e, st, rec, part)
  local target = st.mining
  if not (target and target.valid) then
    target = next_in_the_way(e, part, rec, st.unclearable)
    st.mining, st.mining_since = target, game.tick
    if not target then return false end
  end
  if game.tick - st.mining_since > util.DIG_TICKS or not e.can_reach_entity(target) then
    if not e.mine_entity(target, false) then
      st.unclearable = st.unclearable or {}
      st.unclearable[target.unit_number or 0] = true
    end
    st.mining = nil
    return true
  end
  engineer.mine(e, target)
  return true
end

-- A tick of the walk to `spot`: true once there; false, MOVEMENT's words and its no when it says it can't. (A bug is raised as it came.)
local function walk(rec, job, spot, radius)
  local ok, there = pcall(approach, rec, job, spot, radius)
  if ok then return there end
  if type(there) ~= "table" or not there.expected then error(there, 0) end
  return false, there.message, there.walk
end

local function ground_of(rec, part)
  return ground.at(rec, {name = part.entity, position = part.position, direction = util.direction_index(part.direction) or 0,
    facing = part.direction, own = part.own, free = part.by_itself, box = part.box}, part.row)
end

-- (Where it steps to is where it builds from, with a side of the building in its reach: the middle of a big one is out of reach from
-- any spot beside it.)
local function aside(e, job, st, spot, box)
  st.aside, job.walk = spot, nil
  st.out = geometry.within(spot, geometry.grow(box, near(e))) and spot or nil
end

-- A tick of putting `part` down: {entity (nil: a tile), position, direction, own_tower, box (a tile's ghost's), row (of GROUND:
-- "order" or "ghosts"), own (the goal it is for), by_itself (no goal's ground binds it)}. `ask`, the asker's own:
-- held(rec, job): false while its item isn't in the pack yet (nil: it is, or the asker saw to it);
-- look(rec, job): its last look, in the tick it builds: nil, or why not;
-- build(rec, job): builds it: what was built, nil when the game said no.
-- Returns nil while at it; what was built; or nil and a no {code, why (words), answer (GROUND's)}:
-- "way" (MOVEMENT's words, and its no as `walk`), GROUND's code, "look", "game".
function M.tick(rec, job, part, ask)
  local e, st = rec.entity, job.down
  if not st then st = {} job.down = st end
  if st.aside then
    local there, why, said = walk(rec, job, st.aside, 0.5)
    -- (An order fails with the walk; a ghost is built from where it stands.)
    if why and part.row == "order" then return nil, {code = "way", why = why, walk = said} end
    if not (there or why) then return nil end
    st.aside, job.walk = nil, nil
    if why then st.out, st.stepped = nil, true end
  end
  -- (Pulled away since it stepped aside: it starts over.)
  if not (st.out and util.distance(e.position, st.out) <= 1) then
    if st.out then st.out, st.stepped = nil, nil end
    local there, why, said = walk(rec, job, part.position, near(e))
    if why then return nil, {code = "way", why = why, walk = said} end
    if not there then return nil end
  end
  if ask.held and not ask.held(rec, job) then return nil end
  -- (What no clearing can help ends it before a tree is cut.)
  local answer = ground_of(rec, part)
  if answer.no == "mod" or answer.no == "tower" or answer.no == "goal" then
    return nil, {code = answer.no, why = ground.said(answer), answer = answer}
  end
  if part.entity then
    if clear(e, st, rec, part) then return nil end
    -- Where to stand for this, asked once, and only for what blocks a body: out of the footprint, or out of a ring it is closing.
    if not st.stepped and prototypes.entity[part.entity].collision_mask.layers.player then
      local box = box_of(part)
      local spot, on_way = shut_in.stand(e, box)
      st.stepped = not on_way
      if spot then
        aside(e, job, st, spot, box)
        return nil
      end
    end
    if part.row == "order" and answer.refused then return nil, {code = "game", answer = answer} end
  end
  local no = ask.look and ask.look(rec, job)
  if no then return nil, {code = "look", why = no} end
  local built = ask.build(rec, job)
  if not built then return nil, {code = "game"} end
  return built
end

return M
