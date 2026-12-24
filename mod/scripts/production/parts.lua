-- The parts of the engineer's goals, and what becomes of one that goes, for lines, columns, outposts, farms and
-- fluid lines. What a player takes out stays out (docs/decisions.md): it is never put back, their owner is told
-- once, and the goal pauses only when nothing can come of it without the part. What died is built again, as before.
-- This file alone decides "taken out by a person", "destroyed" and "put back". Outposts, fluid lines and farms keep
-- unit tables of their own to verify what stands (and a fluid line `F.removed`, written from here): they follow.
--
-- A goal keeps `goal.parts[tile] = {name, type, x, y, dir, unit, removed}`: `unit` nil while it isn't standing,
-- `removed` once a player's hand took it. A part is bound when the engineer builds it for the goal, or (a save from
-- before) when a build of the goal finds its own building standing on a planned spot.
-- `storage.parts.units[unit_number]` and `storage.parts.tiles[surface][tile]` list who has that part, so that an event
-- looks up and never walks goals or parts. `storage.parts.watch` lists the goals with something out: `goal.parts_news`
-- is what hasn't been said yet, `goal.parts_out` when the goal last gave something.

local util = require("scripts.core.util")

local M = {}

-- production/goals.lua, set by events_wiring.lua (goals' own files call this one).
M.goals = nil

local QUIET = 60 -- ticks after the last part taken before it is said: an area taken down is one message
local WAIT = 2 * 3600 -- ticks a goal with a part out may give nothing before it is paused

local function tile_key(p) return math.floor(p.x) .. "," .. math.floor(p.y) end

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

-- `entity` is goal's part now.
function M.bind(owner, goal, entity)
  if not (entity and entity.valid and entity.unit_number) or goal.surface ~= entity.surface.name then return end
  local key = tile_key(entity.position)
  goal.parts = goal.parts or {}
  local old = goal.parts[key]
  if old and old.unit and old.unit ~= entity.unit_number then store().units[old.unit] = nil end
  local part = {name = entity.name, type = entity.type, x = entity.position.x, y = entity.position.y,
    dir = entity.direction, unit = entity.unit_number}
  goal.parts[key] = part
  index(owner, goal, key, part)
end

-- jobs' place (jobs.on_placed): what the engineer builds for a goal is that goal's part.
function M.placed(rec, entity)
  local id = rec.job and rec.job.auto and rec.job.auto.goal_id
  local goal = id and M.goals.get(rec.id, id)
  if goal then M.bind(rec.id, goal, entity) end
end

-- What a build of `goal` may place of `places` ({item, {position, ...}}, autopilot_place.place_all): nothing a player
-- took out, and where they put another tier, that one. The engineer's own buildings found standing are bound.
function M.filter(rec, goal, places)
  if not goal then return places end
  local e, out = rec.entity, {}
  for _, pl in ipairs(places) do
    local key = tile_key(pl[2].position)
    local part = goal.parts and goal.parts[key]
    if not part then
      local ent = util.standing(e.surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position)
      if ent and (rec.built or {})[ent.unit_number] then M.bind(rec.id, goal, ent) end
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

-- Whether a player took out what `goal` has at `position`.
function M.removed_at(goal, position)
  local part = goal.parts and goal.parts[tile_key(position)]
  return part ~= nil and part.removed == true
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
  local spots = M.goals.output_spots(goal)
  local mine = false
  for _, p in ipairs(spots) do
    local other = goal.parts[tile_key({x = p.x or p[1], y = p.y or p[2]})]
    if other and other.removed then mine = mine or other == part
    else return false end
  end
  return mine
end

local function progress(goal)
  if goal.outpost then return goal.outpost.delivered or 0 end
  if goal.farm then return goal.farm.harvested or 0 end
  return goal.made or 0
end

local function running(goal) return goal.status == "ACTIVE" or goal.status == "COMPLETE" end

local function pause(owner, goal, why)
  local _, by_name = M.removed(goal)
  M.goals.pause(goal, "PAUSED_BY_OWNER")
  goal.parts_paused = true
  goal.reason = "PAUSED_BY_OWNER: " .. why .. "; nothing of it is built or fed until the goal is resumed"
  goal.evaluated = nil
  local rec = storage.engineers[owner]
  if rec and rec.job and rec.job.auto and rec.job.auto.goal_id == goal.id then M.cancel_job(rec) end
  return by_name
end

local function counts_text(by_name)
  local names, out = {}, {}
  for name in pairs(by_name) do names[#names + 1] = name end
  table.sort(names)
  for _, name in ipairs(names) do out[#out + 1] = by_name[name] .. " " .. name end
  return table.concat(out, ", ")
end

-- A player's hand took `entity` (player_index: theirs, when known): it mined it, or robots did what it marked, or the
-- engineer did it on its order.
function M.taken(unit, player_index)
  local P = storage.parts
  if not (unit and P) then return end
  player_index = player_index or P.marked[unit]
  P.marked[unit] = nil
  for _, x in ipairs(live(P.units[unit])) do
    local ref, part = x[1], x[2]
    local goal = ref.goal
    if part.unit == unit then
      part.unit, part.removed = nil, true
      if goal.fluid then M.fluid_taken(goal, part) end
      if not (goal.parts_news or goal.parts_out) then P.watch[#P.watch + 1] = {owner = ref.owner, goal = goal} end
      local news = goal.parts_news or {counts = {}}
      goal.parts_news = news
      news.tick = game.tick
      news.counts[part.name] = (news.counts[part.name] or 0) + 1
      local player = player_index and game.get_player(player_index)
      if player then
        local own = false
        for _, id in ipairs(util.engineer_ids(player_index)) do own = own or id == ref.owner end
        if not own then news.by = player.name end
      end
      goal.parts_out = {tick = game.tick, at = progress(goal)}
      if running(goal) and vital(goal, part) then pause(ref.owner, goal, "the " .. part.name .. " at (" .. part.x .. "," .. part.y .. ") was taken out") end
    end
  end
  P.units[unit] = nil
end

-- Binds what a save from before kept bound its own way (an outpost's units, a fluid line's, a farm's tower and chest).
-- Columns and lines are bound when their parts are next looked at.
function M.adopt_saved()
  for owner, book in pairs(storage.goals or {}) do
    -- (Everything those bound is a building of the engineer's: in its build list by unit number.)
    local built = storage.engineers[owner] and storage.engineers[owner].built or {}
    for _, goal in ipairs(book.list) do
      if goal.status ~= "CANCELLED" then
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
    end
  end
end

-- `entity` was destroyed: its part is lost, and built again like any other.
function M.died(entity)
  if not (entity and entity.valid and entity.unit_number and storage.parts) then return end
  for _, x in ipairs(live(storage.parts.units[entity.unit_number])) do
    if x[2].unit == entity.unit_number then x[2].unit = nil end
  end
  storage.parts.units[entity.unit_number] = nil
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

-- `entity` was built by a player or its robots (or a fast replace, or an upgrade): on a part's spot, and of its kind,
-- it is the goal's part again, with no word. `accepts(goal, key)`: false when the kind won't have it (a fluid line's
-- own safety test).
function M.built(entity)
  if not (entity and entity.valid and entity.unit_number and storage.parts) then return end
  local tiles = storage.parts.tiles[entity.surface.name]
  for _, x in ipairs(live(tiles and tiles[tile_key(entity.position)])) do
    local ref, part = x[1], x[2]
    local goal = ref.goal
    local refused = goal.fluid and M.fluid_refuses(goal, entity)
    if part.unit ~= entity.unit_number and part.type == entity.type and not refused
        and (entity.type ~= "inserter" or part.dir == entity.direction) then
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
      if goal.farm and part.type == "agricultural-tower" then goal.farm.unit, goal.farm.at = nil, nil end
    end
  end
  goal.parts_paused, goal.parts_news, goal.parts_out = nil, nil, nil
  if M.fluid_restore then M.fluid_restore(goal) end
end

-- A cancelled goal's entries go.
function M.forget(goal)
  local P = storage.parts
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

function M.forget_surface(name)
  local P = storage.parts
  if not (P and name) then return end
  for unit, list in pairs(P.units) do
    if list[1] and list[1].goal.surface == name then P.units[unit] = nil end
  end
  P.tiles[name] = nil
end

-- Says what was taken out, once it has been quiet for a moment, and pauses a goal that has given nothing since.
-- Only goals with a part out are looked at.
function M.tick()
  local watch = storage.parts and storage.parts.watch
  for i = #(watch or {}), 1, -1 do
    local owner, goal = watch[i].owner, watch[i].goal
    if goal.status == "CANCELLED" then goal.parts_news, goal.parts_out = nil, nil end
    local news = goal.parts_news
    if news and game.tick - news.tick >= QUIET then
      goal.parts_news = nil
      M.goals.news(owner, goal, "PART_REMOVED: " .. counts_text(news.counts) .. " of the " .. goal.item .. " goal taken out" ..
        (news.by and (" by " .. news.by) or " by hand") .. "; not put back" ..
        (goal.status == "PAUSED_BY_OWNER" and ", and the goal is paused: nothing comes of it without" or ", the rest goes on") ..
        ". To have it back: resume goal " .. goal.id)
    end
    local out = goal.parts_out
    local rec = out and game.tick - out.tick >= WAIT and running(goal) and storage.engineers[owner]
    if rec and rec.entity and rec.entity.valid then
      if rec.entity.surface.name == goal.surface then
        goal.evaluated = nil
        M.goals.evaluate(rec, goal)
      end
      if progress(goal) > out.at then
        out.tick, out.at = game.tick, progress(goal)
      elseif running(goal) then
        goal.parts_out = nil
        local by_name = pause(owner, goal, "it has given nothing since a part was taken out")
        M.goals.news(owner, goal, "PART_REMOVED: the " .. goal.item .. " goal gives nothing without " ..
          counts_text(by_name) .. ": paused. To have it back: resume goal " .. goal.id)
      end
    end
    if not (goal.parts_news or goal.parts_out) then table.remove(watch, i) end
  end
end

-- A player marked `entity` for their robots: who it was, for the message.
function M.marked(entity, player_index)
  if not (storage.parts and entity and entity.valid and entity.unit_number and storage.parts.units[entity.unit_number]) then return end
  storage.parts.marked[entity.unit_number] = player_index
end

return M
