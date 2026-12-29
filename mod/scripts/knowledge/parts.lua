-- The parts of the engineer's goals and of keep-busy's own works, and what becomes of one that goes, for lines, columns,
-- outposts, farms, fluid lines and blocks hung from a bus. What a player takes out stays out (docs/decisions.md): it is never put back, their owner is told
-- once, and the goal pauses only when nothing can come of it without the part. What died is built again, as before.
-- It is the engine of what a missing part does to its goal; it lives under knowledge/ because folders stay.
-- This file alone decides "taken out by a person", "destroyed" and "put back". Outposts, fluid lines and farms keep
-- unit tables of their own to verify what stands (and a fluid line `F.removed`, written from here): they follow.
--
-- A goal keeps `goal.parts[tile] = {name, type, x, y, dir, unit, removed}`: `unit` nil while it isn't standing,
-- `removed` once a player's hand took it. A part is bound when the engineer builds it for the goal, or (a save from
-- before) when a build of the goal finds its own building standing on a planned spot.
-- `storage.parts.units[unit_number]` and `storage.parts.tiles[surface][tile]` list who has that part, so that an event
-- looks up and never walks goals or parts. `storage.parts.watch` lists the goals with something out: `goal.parts_news`
-- is what hasn't been said yet, `goal.parts_out` when the goal last gave something, `goal.lost` that a part may be down.
--
-- Keep-busy's own works (ore lines, coal belt, power plant, labs, every pole it puts up) have one holder of the same shape per
-- surface, `rec.auto.works` (`works = true`): what died of it is put back from here, without its plan (auto/autopilot_rebuild.lua).
-- Its parts also keep `recipe`, `belt_type` and `fuel` (a belt that carried some), and what the engineer moves itself is forgotten.

local util = require("scripts.core.util")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local sorted = require("scripts.core.sorted")
local feeders = require("scripts.core.feeders")
local churn = require("scripts.knowledge.churn")
local ledger = require("scripts.knowledge.goals_ledger")
local by_type = require("scripts.core.built")

local M = {}

-- production/goals.lua, set by events_wiring.lua (goals' own files call this one).
M.goals = nil

local ENGINEER = 0 -- on a mark, in place of a player's index (none is 0): the engineer's own
local QUIET = 600 -- ticks after the last part taken before it is said: somebody taking things down walks between them
local WAIT = 2 * 3600 -- ticks a goal with a part out may give nothing before it is paused

local CHECK = 36000 -- ticks between two looks for works that went without an event, as often as a finished goal is looked at
-- What of the build order's own steps are works: by the step (autopilot_steps' `count`) or the `fix` of the job. (Not its burner
-- drills and furnaces, which are counted and built again one by one.)
local WORKS = {steam = true, lab = true, science = true, science_gears = true, coal_belt = true, power = true, feed_boilers = true,
  coal_mine = true, ore_lines = true, grow = true, more_science = true, radar = true, stash = true}

local function tile_key(p) return math.floor(p.x) .. "," .. math.floor(p.y) end
M.tile_key = tile_key

local function store()
  storage.parts = storage.parts or {units = {}, tiles = {}, watch = {}, marked = {}}
  return storage.parts
end

local function refs_add(map, key, ref)
  local list = map[key]
  if not list then list = {}; map[key] = list end
  for _, r in ipairs(list) do
    if r.goal == ref.goal and r.key == ref.key then return end
  end
  list[#list + 1] = ref
end

-- The entries of `list` that still name a part of a standing goal: {ref, part}.
local function live(list)
  local out = {}
  for _, ref in ipairs(list or {}) do
    local part = ref.goal.status ~= "CANCELLED" and ref.goal.parts and ref.goal.parts[ref.key]
    if part then out[#out + 1] = {ref, part} end
  end
  return out
end

local function index(owner, goal, key, part)
  local P = store()
  local surface = goal.surface
  P.tiles[surface] = P.tiles[surface] or {}
  local ref = {owner = owner, goal = goal, key = key}
  refs_add(P.tiles[surface], key, ref)
  if part.unit then refs_add(P.units, part.unit, ref) end
end

local function note_recipe(entity)
  local recipe = entity.get_recipe()
  return recipe and recipe.name
end

-- What putting `entity` back takes besides its name and spot.
local function note(part, entity)
  if entity.type == "assembling-machine" then
    part.recipe = note_recipe(entity) or part.recipe
  elseif entity.type == "underground-belt" then
    part.belt_type = entity.belt_to_ground_type
  end
  if not (entity.type == "transport-belt" or entity.type == "underground-belt" or entity.type == "splitter") then return end
  for i = 1, entity.get_max_transport_line_index() do
    for _, x in ipairs(entity.get_transport_line(i).get_contents()) do
      if prototypes.item[x.name].fuel_value > 0 then part.fuel = true return end
    end
  end
end

M.key = tile_key

local CRAFTS = {["assembling-machine"] = true, furnace = true}
-- Machines looked at a tick (each is a search for its arms): a base that robots rebuild at once waits its turn.
local ARMS_A_TICK, ARMS_WAIT = 20, 36000

-- Frees an arm holding what its machine doesn't take. A character has no action for another's hand: by script, what mining the arm
-- and putting it back would give. With the engineer too far off (robots or a player put the machine back) or its pack full, it is
-- laid on the ground beside the arm, marked for the robots: nothing is lost, nothing made, and nothing moves to a far pack.
local function free_arm(rec, arm)
  local held, e = arm.held_stack, rec and rec.entity
  if e and e.valid and e.surface == arm.surface and e.can_reach_entity(arm) then
    local took = e.insert(held)
    if took >= held.count then held.clear() return end
    held.count = held.count - took
  end
  arm.surface.spill_item_stack{position = arm.position, stack = held, force = arm.force, allow_belts = false}
  held.clear()
end

-- The crafting machines bound to a goal since the last look (new ones, and lost ones that stand again): their arms, the ones that
-- are a goal's or the engineer's own, are freed of what the machine doesn't take. A player's own arms are left alone.
local function free_arms()
  local all = storage.parts and storage.parts.arms
  if not all then return end
  local units = sorted.keys(all)
  for i = 1, math.min(#units, ARMS_A_TICK) do
    local unit = units[i]
    local x = all[unit]
    local arms = x.entity.valid and feeders.stuck(x.entity)
    -- (No recipe yet: looked at again, for a while.)
    if arms or not x.entity.valid or game.tick - x.tick >= ARMS_WAIT then all[unit] = nil end
    local rec = storage.engineers[x.owner]
    for _, arm in ipairs(arms or {}) do
      if M.bound(arm.unit_number) or (rec and rec.built or {})[arm.unit_number] == arm then free_arm(rec, arm) end
    end
  end
  if not next(all) then storage.parts.arms = nil end
end

-- A part of `goal` went down (`down`) or one is up again: `lost_at`, the last time of either (auto/autopilot_rebuild's HOLD).
local function stirred(goal, down) goal.lost_at, goal.lost = game.tick, down or goal.lost end

-- `entity` is goal's part now.
function M.bind(owner, goal, entity)
  if not (entity and entity.valid and entity.unit_number) or goal.surface ~= entity.surface.name then return end
  local key = tile_key(entity.position)
  goal.parts = goal.parts or {}
  local old = goal.parts[key]
  if old and not old.unit then stirred(goal) end
  if old and old.unit and old.unit ~= entity.unit_number then store().units[old.unit] = nil end
  local part = {name = entity.name, type = entity.type, x = entity.position.x, y = entity.position.y,
    dir = entity.direction, unit = entity.unit_number, quality = entity.quality.name}
  if goal.works then note(part, entity) end
  goal.parts[key] = part
  index(owner, goal, key, part)
  if CRAFTS[entity.type] then
    local P = store()
    P.arms = P.arms or {}
    -- (Looked at on the next tick of the parts, when its recipe is set.)
    P.arms[entity.unit_number] = {entity = entity, owner = owner, tick = game.tick}
  end
end

-- jobs' place (jobs.on_placed): what the engineer builds for a goal is that goal's part.
function M.placed(rec, entity)
  local info = rec.job and rec.job.auto
  if not info then return end
  local goal
  if info.goal_id then goal = M.goals.get(rec.id, info.goal_id)
  -- (A block's job names no goal: its poles are its goal's, not the works'.)
  elseif not info.block and entity.type ~= "ammo-turret" and (info.works or WORKS[info.goal or info.fix] or entity.type == "electric-pole") then
    goal = rec.auto and rec.auto.works
  end
  if goal then M.bind(rec.id, goal, entity) end
end

-- A part of `works` planned ({item, {position, direction 0-3, recipe, belt_type}}) and not standing: put back like one that died, or
-- with `out` (a save from before the works were kept, nothing left of the part) taken for taken out by a player.
function M.plan(owner, works, pl, out)
  local at, proto = pl[2], prototypes.item[pl[1]].place_result
  local key = tile_key(at.position)
  if works.parts[key] then return end
  local part = {name = proto.name, type = proto.type, x = at.position.x, y = at.position.y, dir = (at.direction or 0) * 4,
    recipe = at.recipe, belt_type = at.belt_type}
  works.parts[key] = part
  stirred(works, true)
  index(owner, works, key, part)
  if not out then return end
  part.removed = true
  local news = works.parts_news or {counts = {}, before = true}
  works.parts_news, news.tick = news, game.tick
  news.counts[part.name] = (news.counts[part.name] or 0) + 1
end

-- The kind's own plan takes on what now stands at a part's spot.
local function adopt(goal, entity)
  local p = entity.position
  local O = goal.outpost
  for i, pl in ipairs(O and O.places or {}) do
    if tile_key(pl[2].position) == tile_key(p) then
      local items = entity.prototype.items_to_place_this
      if items then pl[1] = items[1].name end
      O.units[i] = entity.unit_number
      if entity.type == "mining-drill" then O.drill.entity = entity.name end
    end
  end
  local F = goal.farm
  if F and entity.type == "agricultural-tower" then
    F.entity, F.unit, F.force = entity.name, entity.unit_number, entity.force.name
  end
  if F and F.chest_unit and F.site and F.site.chest and tile_key(F.site.chest) == tile_key(p) then F.chest_unit = entity.unit_number end
end

-- The force whose building on a part's spot is that part (another force's is none of its owner's).
local function force_of(owner, goal)
  local body = storage.engineers[owner] and storage.engineers[owner].entity
  return body and body.valid and body.force.name or goal.force
end

-- Who `goal`'s part at `key` is indexed for.
local function owner_of(goal, key)
  for _, ref in ipairs((storage.parts.tiles[goal.surface] or {})[key] or {}) do
    if ref.goal == goal then return ref.owner end
  end
end

-- Whether the works, or a hung block's goal, are due a look for a part that went without a word.
function M.due(goal) return (goal.works or goal.hung) and game.tick >= (goal.check_at or 0) end

-- The parts of `works` (or of a goal) that are down and to be put back: {key, part}, in the order of their keys. Now and then all of the
-- works, or of a hung block's goal, are looked at, for one that went without a word.
function M.lost(works)
  if M.due(works) then
    works.check_at = game.tick + CHECK
    local built = works.works and storage.engineers[works.owner].built or {}
    for key, part in pairs(works.parts or {}) do
      local x = part.unit and built[part.unit]
      if part.unit and not (x and x.valid) then
        -- (By its kind, not its name: another mod's upgrade, said or not, is still the part, as a player's is.)
        local owner = works.works and works.owner or owner_of(works, key)
        local now = M.on_spot(game.surfaces[works.surface], force_of(owner, works), part.name, part, (part.dir or 0) / 4)
        if not now or now.unit_number ~= part.unit and works.fluid and M.fluid_built(works, now, part) then
          part.unit = nil
          stirred(works, true)
        elseif now.unit_number ~= part.unit and owner then
          M.bind(owner, works, now)
          adopt(works, now)
        end
      end
    end
  end
  local out = {}
  if not works.lost then return out end
  for key, part in pairs(works.parts or {}) do
    if not part.unit and not part.removed then out[#out + 1] = {key, part} end
  end
  table.sort(out, function(a, b) return a[1] < b[1] end)
  works.lost = #out > 0 or nil
  return out
end

-- `works` has no part at `key` any more: the engineer took it away itself, or its spot is something else's now.
function M.drop(works, key) works.parts[key] = nil end

-- The engineer picked up `unit` for a reason of its own (in the way, its ore gone): no part of the works any more.
function M.moved(unit)
  for _, x in ipairs(live(storage.parts and storage.parts.units[unit])) do
    if x[1].goal.works and x[2].unit == unit then M.drop(x[1].goal, x[1].key) end
  end
end

-- What a player took out of `works`, in words, once it has been quiet for a moment; else nil.
function M.works_news(works)
  local news = works.parts_news
  if not news or game.tick - news.tick < QUIET then return nil end
  works.parts_news = nil
  local n = 0
  for _, c in pairs(news.counts) do n = n + c end
  return M.counts_text(news.counts) .. " of the base's own lines and power " .. (n == 1 and "was" or "were") ..
    (news.before and " missing before this version kept count, so I take it for taken out by hand" or
      " taken out" .. (news.by and (" by " .. news.by) or " by hand")) .. ": not put back, the rest goes on. To have it back, put it back or turn autopilot off and on"
end

-- What a build of `goal` may place of `places` ({item, {position, ...}}, autopilot_place.place_all): nothing a player
-- took out, and where they put another tier, that one. The engineer's own buildings found standing are bound.
function M.filter(rec, goal, places)
  if not goal then return places end
  local e, out = rec.entity, {}
  for _, pl in ipairs(places) do
    local key = tile_key(pl[2].position)
    local part = goal.parts and goal.parts[key]
    -- (On the works' ground another kind of thing may be planned where one was.)
    if part and goal.works and part.type ~= prototypes.item[pl[1]].place_result.type then part = nil end
    if not part then
      -- (One of its own upgraded before the goal ever recorded it too: a lower tier is left to be replaced.)
      local name = prototypes.item[pl[1]].place_result.name
      local ent = M.stands_at(e.surface, e.force, name, pl[2].position, pl[2].direction)
      if ent and (ent.name == name or not util.lower(ent, name)) and (rec.built or {})[ent.unit_number] then M.bind(rec.id, goal, ent) end
      out[#out + 1] = pl
    elseif not part.removed then
      local planned = prototypes.item[pl[1]].place_result
      local item = part.name ~= planned.name and part.type == planned.type
        and prototypes.entity[part.name].items_to_place_this
      out[#out + 1] = item and {item[1].name, pl[2]} or pl
    end
  end
  return out
end

-- Whether `entity` can be what was planned as `name`: of its kind (a player's upgrade leaves it that), or of its
-- fast-replace group and footprint (a wooden chest made a logistic one). Not a way under the ground for one on it, which
-- the game swaps too but which is another thing in a plan.
local UNDER = {["underground-belt"] = true, ["pipe-to-ground"] = true}
local function replaces(name, entity)
  local planned = prototypes.entity[name]
  if not planned then return false end
  if entity.type == planned.type then return true end
  if UNDER[entity.type] or UNDER[planned.type] then return false end
  local other = entity.prototype
  return planned.fast_replaceable_group ~= nil and other.fast_replaceable_group == planned.fast_replaceable_group
    and other.tile_width == planned.tile_width and other.tile_height == planned.tile_height
end

-- What turns with its direction: one of these facing another way than planned is somebody's own, not the part.
local TURNS = {["transport-belt"] = true, ["underground-belt"] = true, splitter = true, inserter = true, ["mining-drill"] = true,
  ["offshore-pump"] = true, ["pipe-to-ground"] = true, pump = true}
local function faces(entity, dir) return not dir or not TURNS[entity.type] or entity.direction == dir * 4 end

-- What stands where `name` was planned: {name, position, direction 0-3 (nil: turned any way)}, the building that
-- can be it (replaces) exactly there, whatever a player has made it since.
function M.on_spot(surface, force, name, position, dir)
  for _, entity in ipairs(surface.find_entities_filtered{force = force, position = position}) do
    if entity.position.x == position.x and entity.position.y == position.y and replaces(name, entity)
        and faces(entity, dir) then return entity end
  end
end

-- The building planned as `name` at `position`: by name (within `radius`), else what stands there in its place (on_spot).
function M.stands_at(surface, force, name, position, dir, radius)
  local named = util.standing(surface, force, name, position, radius)
  return named and faces(named, dir) and named or M.on_spot(surface, force, name, position, dir)
end

-- Whether nothing is left to build where `name` was planned: it stands there, or a part of its kind that does no less (a player's
-- upgrade, which a planner doesn't undo; a lower tier is still replaced).
function M.served(surface, force, name, position, dir)
  if util.standing(surface, force, name, position) then return true end
  local old = M.on_spot(surface, force, name, position, dir or 0)
  return old ~= nil and not util.lower(old, name)
end

-- What was turned from the plan: the building that could be `name` at `position` were it facing `dir` (0-3), or nil.
function M.turned(surface, force, name, position, dir)
  if not dir or M.stands_at(surface, force, name, position, dir) then return nil end
  return M.stands_at(surface, force, name, position)
end

-- The name and quality of the part `goal` has at `position` (what stands, or stood, there), or nil.
function M.tier_at(goal, position)
  local part = goal.parts and goal.parts[tile_key(position)]
  if part then return part.name, part.quality end
end

-- Whether the building `unit` is a part of anything.
function M.bound(unit) return #live(storage.parts and storage.parts.units[unit]) > 0 end

-- Whether a player took out what `goal` has at `position`.
function M.removed_at(goal, position)
  local part = goal.parts and goal.parts[tile_key(position)]
  return part ~= nil and part.removed == true
end

-- Whether the building `unit` is a part of a goal that is no recycling site's: a column's, a line's.
function M.of_other_goal(unit)
  for _, x in ipairs(live(storage.parts and storage.parts.units[unit])) do
    if x[2].unit == unit and not x[1].goal.recycle then return true end
  end
  return false
end

-- Whether the building `unit` is a part of a goal, not of keep-busy's own works.
function M.of_goal(unit) return #M.goals_of(unit) > 0 end

-- Whether it is a part of keep-busy's own works.
function M.of_works(unit)
  for _, x in ipairs(live(storage.parts and storage.parts.units[unit])) do
    if x[2].unit == unit and x[1].goal.works then return true end
  end
  return false
end

-- The goals the building `unit` is a part of (not keep-busy's own works).
function M.goals_of(unit)
  local out = {}
  for _, x in ipairs(live(storage.parts and storage.parts.units[unit])) do
    if x[2].unit == unit and not x[1].goal.works then out[#out + 1] = x[1].goal end
  end
  return out
end

-- Whether any of `goal`'s parts stands.
function M.stands(goal)
  for _, part in pairs(goal.parts or {}) do
    if part.unit then return true end
  end
  return false
end

-- How many of `goal`'s parts a player has taken out, and their counts by name.
function M.removed(goal)
  local n, by_name = 0, {}
  for _, part in pairs(goal.parts or {}) do
    if part.removed then
      n = n + 1
      by_name[part.name] = (by_name[part.name] or 0) + 1
    end
  end
  return n, by_name
end

-- Nothing can come of the goal without `part`: no other drill, tower or machine of its kind stands, or it was the
-- last of its output chests.
local MAKERS = {["mining-drill"] = true, ["agricultural-tower"] = true, ["assembling-machine"] = true, furnace = true}

local function vital(goal, part)
  if MAKERS[part.type] then
    for _, other in pairs(goal.parts) do
      if other.type == part.type and not other.removed then return false end
    end
    return true
  end
  local spots = goal.farm and {} or M.goals.output_spots(goal) -- (a farm's chest is a part like any other)
  local mine = false
  for _, p in ipairs(spots) do
    local other = goal.parts[tile_key({x = p.x or p[1], y = p.y or p[2]})]
    if other and other.removed then mine = mine or other == part
    else return false end
  end
  return mine
end

-- What only a missing pole explains in a machine that stands still, and what no missing part explains.
local DARK = {no_power = true, not_plugged_in_electric_network = true, low_power = true}
local OF_ITSELF = {no_minable_resources = true, no_recipe = true}
local AT_IT = {working = true, waiting_for_plants_to_grow = true}
local status_names

-- Whether nothing coming of `goal` for a while has another reason than what was taken out, by its machines' own status: one of
-- them works, its output chests are full, a removed machine has others beside it that do its work, or what they stand on is
-- nothing the missing part gives.
local function not_the_part(rec, goal)
  if not goal.evaluated then return true end
  if not status_names then
    status_names = {}
    for name, v in pairs(defines.entity_status) do status_names[v] = name end
  end
  local chests = goal.farm and {} or M.goals.output_chests(rec.entity, goal)
  local full = #chests > 0
  for _, c in ipairs(chests) do full = full and c.get_inventory(defines.inventory.chest).is_full() end
  if full then return true end
  local idle, beside, stands = {}, {}, {}
  for _, part in pairs(goal.parts or {}) do
    -- (What stands on its spot: a player may have upgraded it since.)
    local x = MAKERS[part.type] and M.stands_at(game.surfaces[goal.surface], rec.entity.force, part.name, {x = part.x, y = part.y})
    if x then
      stands[part] = true
      local status = status_names[x.status]
      if AT_IT[status] then return true end
      local recipe = x.type == "assembling-machine" and x.get_recipe()
      beside[part.type], beside[part.type .. ":" .. (recipe and recipe.name or "")] = true, true
      idle[#idle + 1] = status or ""
    end
  end
  if #idle == 0 then return false end
  local pole, other = false, false
  for _, part in pairs(goal.parts or {}) do
    if part.removed and not stands[part] then
      if part.type == "electric-pole" then pole = true
      -- (One whose recipe isn't known has any machine of its kind beside it.)
      elseif not MAKERS[part.type] or not beside[part.type .. (part.recipe and (":" .. part.recipe) or "")] then other = true end
    end
  end
  for _, status in ipairs(idle) do
    if DARK[status] and pole or not DARK[status] and not OF_ITSELF[status] and other then return false end
  end
  return true
end

local function progress(goal)
  if goal.outpost then return goal.outpost.delivered or 0 end
  if goal.farm then return goal.farm.harvested or 0 end
  return goal.made or 0
end

local function pause(owner, goal, why)
  local _, by_name = M.removed(goal)
  M.goals.pause(owner, goal, "PAUSED_BY_OWNER")
  goal.parts_paused = true
  goal.reason = "PAUSED_BY_OWNER: " .. why .. "; nothing of it is built or fed until the goal is resumed"
  goal.evaluated = nil
  return by_name
end

-- How the goal's event ends. What somebody took down is their choice: no invitation to resume.
local function back(goal)
  return goal.parts_theirs and ("It stays out: resume goal " .. goal.id .. " only if asked") or ("To have it back: resume goal " .. goal.id)
end

-- Too little comes of `goal` without what a player took out: paused, and said.
function M.give_up(owner, goal, why)
  local by_name = pause(owner, goal, why)
  M.goals.news(owner, goal, "PART_REMOVED: " .. why .. " (" .. M.counts_text(by_name) .. " taken out): paused. " .. back(goal))
end

function M.counts_text(by_name)
  local names, out = {}, {}
  for name in pairs(by_name) do names[#names + 1] = name end
  table.sort(names)
  for _, name in ipairs(names) do out[#out + 1] = by_name[name] .. " " .. name end
  return table.concat(out, ", ")
end
local counts_text = M.counts_text

-- The part is out by a player's choice.
local function take(ref, part, player_index, marked, ordered)
  local P, goal = storage.parts, ref.goal
  part.unit, part.removed = nil, true
  if goal.fluid then M.fluid_taken(goal, part) end
  if not (goal.works or goal.parts_news or goal.parts_out) then P.watch[#P.watch + 1] = {owner = ref.owner, goal = goal} end
  local news = goal.parts_news or {counts = {}}
  goal.parts_news = news
  news.tick = game.tick
  news.counts[part.name] = (news.counts[part.name] or 0) + 1
  -- Who: `by` for the chat line, which the owner reads, names only another player; `who` for the goal's event names anyone.
  local who = ordered and "you, as ordered" or player_index == ENGINEER and "robots, as you ordered" or nil
  if not who and player_index then
    local own = (storage.engineers[ref.owner] or {}).owner == player_index
    local player = not own and game.get_player(player_index)
    if player then news.by = player.name end
    who = own and "your owner" or player and player.name
    if who and marked then who = "robots, on " .. who .. "'s mark" end
  end
  if who then
    goal.parts_theirs = true
    -- (Each of them once: two players' planners over one goal are two names.)
    news.who = news.who or {}
    local named = false
    for _, w in ipairs(news.who) do named = named or w == who end
    if not named then news.who[#news.who + 1] = who end
  end
  -- (A block on the bus counts nothing as made: its own watch says when it gives too little.)
  if not (goal.works or goal.hung) then goal.parts_out = {tick = game.tick, at = progress(goal)} end
  if M.goals.running(goal) and vital(goal, part) then pause(ref.owner, goal, "the " .. part.name .. " at (" .. part.x .. "," .. part.y .. ") was taken out") end
end

-- A player's hand took `entity` (player_index: theirs, when known): it mined it, or robots did what it marked, or the
-- engineer did it on its order (`ordered`). `entity`: it, while it still stands.
function M.taken(unit, player_index, entity, ordered)
  local P = storage.parts
  if not (unit and P) then return end
  local marked = not player_index and P.marked[unit] ~= nil
  player_index = player_index or P.marked[unit]
  P.marked[unit] = nil
  for _, x in ipairs(live(P.units[unit])) do
    local part = x[2]
    if part.unit == unit then
      -- (What it made, for whether another beside it does that work: a goal's machine is bound before its recipe is set.)
      if entity and entity.type == "assembling-machine" then part.recipe = note_recipe(entity) or part.recipe end
      take(x[1], part, player_index, marked, ordered)
    end
  end
  P.units[unit] = nil
end

-- A construction robot built `entity`, asked before M.built binds it: where a part of the engineer's own died, it is its own again, as
-- what it built itself (a player's building a goal leaned on doesn't become its own).
function M.robot_built(entity)
  local P = storage.parts
  if not (P and entity and entity.valid and entity.unit_number) then return end
  local tiles = P.tiles[entity.surface.name]
  for _, x in ipairs(live(tiles and tiles[tile_key(entity.position)])) do
    local rec, part = storage.engineers[x[1].owner], x[2]
    if rec and part.mine and not part.unit and not part.removed and part.type == entity.type then by_type.add(rec, entity) end
  end
end

-- A player removed the ghost on the spot of a part that was destroyed: taken out, like the building itself.
function M.ghost_taken(ghost, player_index)
  local P = storage.parts
  local tiles = P and P.tiles[ghost.surface.name]
  for _, x in ipairs(live(tiles and tiles[tile_key(ghost.position)])) do
    local ref, part = x[1], x[2]
    if not part.unit and not part.removed and ref.goal.lost and part.name == ghost.ghost_name then take(ref, part, player_index) end
  end
end

-- Binds what a save from before kept bound its own way (an outpost's units, a fluid line's, a farm's tower and chest), and keep-busy's
-- own works (`M.adopt_works`: auto/autopilot_rebuild.lua, which knows the plans): a player's hand on them counts from the first tick. Columns and lines are bound when their parts are next looked at.
function M.adopt_saved()
  for goal, owner in ledger.each() do
    -- (Everything those bound is a building of the engineer's: in its build list by unit number.)
    local built = storage.engineers[owner] and storage.engineers[owner].built or {}
    local units = {}
    for _, u in pairs(goal.outpost and goal.outpost.units or {}) do units[#units + 1] = u end
    for _, u in pairs(goal.fluid and goal.block and goal.block.fluid and goal.block.fluid.units or {}) do units[#units + 1] = u end
    if goal.farm then units[#units + 1] = goal.farm.unit; units[#units + 1] = goal.farm.chest_unit end
    for _, u in ipairs(units) do
      local ent = built[u]
      if ent then M.bind(owner, goal, ent) end
    end
    if goal.fluid then M.fluid_adopt(owner, goal, built) end
    goal.parts_checked = nil
  end
  -- (After the goals: the poles and pipes that are none of theirs are among the works.)
  for _, id in ipairs(util.engineer_order()) do M.adopt_works(storage.engineers[id]) end
end

-- `entity` was destroyed: its part is lost, and built again like any other.
function M.died(entity)
  if entity and entity.valid and entity.unit_number then churn.died(entity) end
  if not (entity and entity.valid and entity.unit_number and storage.parts) then return end
  for _, x in ipairs(live(storage.parts.units[entity.unit_number])) do
    if x[2].unit == entity.unit_number then
      x[2].unit = nil
      local rec = storage.engineers[x[1].owner]
      x[2].mine = rec ~= nil and (rec.built or {})[entity.unit_number] ~= nil
      if x[1].goal.works then note(x[2], entity) end
      stirred(x[1].goal, true)
      x[1].goal.parts_checked = nil -- (Looked at now, not at the next ten minutes' look.)
      -- (Patience for the robots starts anew.)
      local robots, key = x[1].goal.robots, tile_key(entity.position)
      if robots then robots.since[key], robots.gave_up[key] = nil, nil end
      if x[1].goal.hung then
        storage.parts.fell = storage.parts.fell or {}
        storage.parts.fell[entity.unit_number] = x[1].goal.hung.block
      end
    end
  end
  storage.parts.units[entity.unit_number] = nil
end

-- The ghost the game left where a block's part died is the block's own (block_parts.ours).
function M.post_died(event)
  local fell = storage.parts and storage.parts.fell
  local block = fell and event.unit_number and fell[event.unit_number]
  if not block then return end
  fell[event.unit_number] = nil
  if event.ghost and event.ghost.valid then event.ghost.tags = {aie_block = block} end
end

-- `entity` was built by a player or its robots (or a fast replace, or an upgrade): on a part's spot, and of its kind,
-- it is the goal's part again, with no word. `accepts(goal, key)`: false when the kind won't have it (a fluid line's
-- own safety test). `taken_only`: a script built it - the engineer's own builds among them - so only what a player took out is
-- put back, and what takes the place of a part that was still the goal's (another mod's upgrade): a part that died is found,
-- and set as it was, by its goal's own look.
function M.built(entity, taken_only)
  if not (entity and entity.valid and entity.unit_number and storage.parts) then return end
  local tiles = storage.parts.tiles[entity.surface.name]
  for _, x in ipairs(live(tiles and tiles[tile_key(entity.position)])) do
    local ref, part = x[1], x[2]
    local goal = ref.goal
    -- (Another force's building on the spot is no part of its owner's.)
    local force = force_of(ref.owner, goal)
    if part.unit ~= entity.unit_number and (part.removed or part.unit or not taken_only) and replaces(part.name, entity) and (not force or entity.force.name == force)
        and (entity.type ~= "inserter" or part.dir == entity.direction)
        and not (goal.fluid and M.fluid_built(goal, entity, part)) then
      local was = part.removed
      M.bind(ref.owner, goal, entity)
      adopt(goal, entity)
      goal.evaluated = nil
      if was then
        local news = goal.parts_news
        if news then
          for name, n in pairs(news.counts) do
            if name == part.name then news.counts[name] = n > 1 and n - 1 or nil; break end
          end
          if not next(news.counts) then goal.parts_news = nil end
        end
        if M.removed(goal) == 0 then
          goal.parts_out = nil
          if goal.parts_paused and goal.status == "PAUSED_BY_OWNER" then M.goals.take_up(ref.owner, goal) end
        end
      end
    end
  end
end

-- The owner wants it all back (a resume, or the goal asked for again): what was taken out is missing like any other.
function M.restore(goal)
  for _, part in pairs(goal.parts or {}) do
    if part.removed then
      part.removed = nil
      if goal.works or goal.hung then stirred(goal, true) end
      if goal.farm and part.type == "agricultural-tower" then goal.farm.unit, goal.farm.at = nil, nil end
    end
  end
  goal.parts_paused, goal.parts_news, goal.parts_out, goal.parts_checked, goal.parts_theirs = nil, nil, nil, nil, nil -- (A column or line is looked at now.)
  if M.fluid_restore then M.fluid_restore(goal) end
end

-- A cancelled goal's entries go.
function M.forget(goal)
  local P = storage.parts
  goal.lost = nil -- (a mark with no parts to look at would be asked for ever)
  if not (P and goal.parts) then return end
  goal.parts_news, goal.parts_out = nil, nil
  local tiles = P.tiles[goal.surface] or {}
  local function without(map, key)
    local list = map[key]
    for i = #(list or {}), 1, -1 do
      if list[i].goal == goal then table.remove(list, i) end
    end
    if list and #list == 0 then map[key] = nil end
  end
  for key, part in pairs(goal.parts) do
    without(tiles, key)
    if part.unit then without(P.units, part.unit) end
  end
  goal.parts = nil
end

function M.forget_engineer(rec)
  for goal, owner in ledger.each() do
    if owner == rec.id then M.forget(goal) end
  end
  local states = {rec.auto}
  for _, state in pairs(rec.auto_by_surface or {}) do states[#states + 1] = state end
  for _, state in ipairs(states) do
    if state.works then M.forget(state.works) end
  end
end

function M.forget_surface(_, name)
  local P = storage.parts
  if not P then return end
  for _, id in ipairs(util.engineer_order()) do
    local works = (storage.engineers[id].auto or {}).works
    if works and works.surface == name then works.parts, works.lost = {}, nil end
  end
  for unit, list in pairs(P.units) do
    if list[1] and list[1].goal.surface == name then P.units[unit] = nil end
  end
end

-- Says what was taken out, once it has been quiet for a moment, and pauses a goal that has given nothing since.
-- Only goals with a part out are looked at.
function M.tick()
  free_arms()
  local watch = storage.parts and storage.parts.watch
  for i = #(watch or {}), 1, -1 do
    local owner, goal = watch[i].owner, watch[i].goal
    util.guarded("the parts watch", owner, function()
      if goal.status == "CANCELLED" then goal.parts_news, goal.parts_out = nil, nil end
      local news = goal.parts_news
      if news and game.tick - news.tick >= QUIET then
        goal.parts_news = nil
        M.goals.news(owner, goal, "PART_REMOVED: " .. counts_text(news.counts) .. " of the " .. goal.item .. " goal taken out" ..
          (news.who and (" by " .. table.concat(news.who, ", and ")) or " by hand") .. "; not put back" ..
          (goal.status == "PAUSED_BY_OWNER" and ", and the goal is paused: nothing comes of it without" or
            goal.status == "BLOCKED" and "" or ", the rest goes on") ..
          (goal.status == "BLOCKED" and (". The goal is blocked, and resuming doesn't mend that: " .. (goal.reason or "?") ..
            ". Once it is mended, resume goal " .. goal.id .. " puts them back") or (". " .. back(goal))))
      end
      local out = goal.parts_out
      -- (Time it stands blocked or paused isn't time it gives nothing.)
      if out and not M.goals.running(goal) then out.tick, out.at = game.tick, progress(goal) end
      local rec = out and game.tick - out.tick >= WAIT and M.goals.running(goal) and storage.engineers[owner]
      if rec and rec.entity and rec.entity.valid then
        -- (Nothing is judged from another surface: looked at again once the engineer is there.)
        local here = rec.entity.surface.name == goal.surface
        if here then
          goal.evaluated = nil
          M.goals.evaluate(rec, goal)
        end
        -- (Nor is one still going up: it is built first, the spot left empty, and has a whole wait after that.)
        local kind, p = goal_kinds.of(goal), goal.block or goal.outpost
        local going = kind.going_up and kind.going_up(goal) or p ~= nil and not p.placed
        if not here or going or out.going or progress(goal) > out.at or M.goals.running(goal) and not_the_part(rec, goal) then
          out.tick, out.at, out.going = game.tick, progress(goal), going or nil
        elseif M.goals.running(goal) then
          goal.parts_out = nil
          local by_name = pause(owner, goal, "it has given nothing since a part was taken out")
          M.goals.news(owner, goal, "PART_REMOVED: the " .. goal.item .. " goal gives nothing without " ..
            counts_text(by_name) .. ": paused. " .. back(goal))
        end
      end
      if not (goal.parts_news or goal.parts_out) then table.remove(watch, i) end
    end)
  end
end

-- The engineer marked `entity` for the robots, on an order: said as that, not as the mark of whoever it asked for.
function M.ordered(entity) M.marked(entity, ENGINEER) end

-- A player marked `entity` for their robots: who it was, for the message.
function M.marked(entity, player_index)
  if not (storage.parts and entity and entity.valid and entity.unit_number and storage.parts.units[entity.unit_number]) then return end
  storage.parts.marked[entity.unit_number] = player_index
end

return M
