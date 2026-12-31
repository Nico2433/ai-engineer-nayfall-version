-- Keep-busy's storage: when the engineer's inventory runs low on room, what it carries but doesn't use goes
-- into storage chests (iron chests near home, one more as they fill): ore (from picked-up furnaces, or
-- mined for one fed by hand), burner drills once the coal belt runs (electric drills from then on), stone
-- furnaces past a few once the ore lines run, and more stone, wood or coal than it needs. Building and
-- crafting take from them first (autopilot's `get_items`), so nothing put away is lost.
local steps_job = require("scripts.core.steps")
local locate = require("scripts.core.where")
local containers = require("scripts.core.containers")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local memory = require("scripts.crew.memory")
local working_stock = require("scripts.job.working_stock")
local claims = require("scripts.production.claims")
local put_away = require("scripts.core.put_away")
local by_type = require("scripts.core.built")
local sorted = require("scripts.core.sorted")
local base_supply = require("scripts.job.base_supply")
local M = {}

M.CHEST = "iron-chest"
-- (Below how many empty slots things are put away, and how many of each stay on hand: job/working_stock.lua.)
local MIN_FREE = working_stock.MIN_FREE

local box = geometry.box_around
local overlaps = geometry.overlaps
-- What may stand next to a storage chest besides another one: what doesn't stop building.
local passes = {}
for _, t in ipairs(geometry.PASSABLE) do passes[t] = true end

-- The storage chests still standing on this surface: its own or given, not whatever else stands on a noted spot by now. (A note
-- from an older save has no surface.)
function M.chests(rec, s)
  local out, surface = {}, rec.entity.surface
  if not prototypes.entity[M.CHEST] then return out end
  for _, p in ipairs(s.stash or {}) do
    if not p.surface or p.surface == surface.index then
      local c = util.standing(surface, nil, M.CHEST, p, 0.5)
      if c and base_supply.its_own(rec, c) then out[#out + 1] = c end
    end
  end
  return out
end

local function note_key(surface, p) return (surface or "") .. " " .. math.floor(p.x) .. " " .. math.floor(p.y) end -- (no key of the save)

-- Once, at the update that began the record (core/put_away): what lies in its own chests that nothing fills, its storage, build and
-- mall chests apart, counts as put away by order, so an older save's stored things stay; what burns does not.
function M.mark_old(rec)
  local stored = {}
  local function note(state)
    for _, p in ipairs(state and state.stash or {}) do stored[note_key(p.surface, p)] = true end
  end
  note(rec.auto)
  for _, state in pairs(rec.auto_by_surface or {}) do note(state) end -- (into a set: the order is no decision)
  for _, type in ipairs(containers.CHEST_TYPES) do
    local own = by_type.of(rec, type)
    for _, unit in ipairs(sorted.keys(own)) do
      local c = own[unit]
      local p = c.valid and c.position
      if p and not memory.role_of(rec, c) and not stored[note_key(c.surface.index, p)] and not stored[note_key(nil, p)] then
        for _, held in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do
          -- (Fuel was always taken from there to refuel with: it stays a source.)
          if prototypes.item[held.name].fuel_value == 0 then put_away.mark(rec, c, held.name) end
        end
      end
    end
  end
end

-- A save from before the mark knew who put a thing there: it also went on what the engineer put into a chest by itself, and nothing
-- tells those from an order's own. So every mark on a chest with a role goes, once.
function M.unmark_roles(rec)
  for unit, at in pairs(rec.put_away or {}) do -- (only removals: the order is no decision)
    if at.chest.valid and memory.role_of(rec, at.chest) then rec.put_away[unit] = nil end
  end
end

local function most_first(a, b)
  if a[2] ~= b[2] then return a[2] > b[2] end
  return a[1] < b[1]
end

-- What the engineer carries past what it keeps on hand of what's mined: {item, count}, most first. (The memory tool's hint too.)
function M.spare(rec)
  local e, out, seen = rec.entity, {}, {}
  for _, held in ipairs(e.get_main_inventory().get_contents()) do
    local item = held.name
    if not seen[item] and working_stock.mined(item) then
      seen[item] = true
      local extra = e.get_item_count(item) - working_stock.keep(item)
      if extra > 0 then out[#out + 1] = {item, extra} end
    end
  end
  table.sort(out, most_first)
  return out
end

-- What to put away: that, and the machines it has outgrown.
local function surplus(rec, w, s)
  local out = M.spare(rec)
  local function past(item, keep)
    local extra = rec.entity.get_item_count(item) - keep
    if extra > 0 then out[#out + 1] = {item, extra} end
  end
  if w.count.coal_belt then past("burner-mining-drill", 0) end
  if s.ore_plan and s.ore_plan.done then past("stone-furnace", 10) end
  table.sort(out, most_first)
  return out
end

-- A spot for a new storage chest: beside the last one, else near home, out of the areas planned for other
-- things (the power plant's room, the ore lines and bus, goals' columns), with nothing beside it (an
-- inserter there would take from it). Nil and true while it is still looking (ap_layout.look).
local function spot(rec, s, h, avoid)
  local e = rec.entity
  local surface = e.surface
  local last = s.stash and s.stash[#s.stash]
  if last and last.surface and last.surface ~= surface.index then last = nil end
  local anchor = last or locate.home(rec)
  local ax, ay = math.floor(anchor.x), math.floor(anchor.y)
  local ring, taken, emptied = h.offsets(), {}, claims.emptied(rec)
  for _, a in ipairs(avoid) do
    if overlaps(box(anchor, 24), a) then taken[#taken + 1] = a end
  end
  return h.look(rec, "chest " .. ax .. "," .. ay, #ring, function(i, asked)
    local p = {x = ax + ring[i][1] + 0.5, y = ay + ring[i][2] + 0.5}
    for _, a in ipairs(taken) do
      if overlaps(box(p, 1.5), a) then return nil end
    end
    if not claims.free(emptied, box(p, 0.5)) then return nil end
    asked.n = asked.n + h.SPOT
    if last and p.x == last.x and p.y == last.y or not util.can_build(surface, e.force, M.CHEST, p, 0) then return nil end
    -- Only other storage chests next to it.
    for _, other in ipairs(surface.find_entities_filtered{area = geometry.box_around(p, 1.5)}) do
      if other.name ~= M.CHEST and not passes[other.type] then return nil end
    end
    return p
  end)
end

M.spot = spot -- (tests)

-- A job putting surplus away once there are fewer than MIN_FREE empty slots, or nil.
function M.decide(rec, w, h, avoid)
  local s, e = h.state(rec), rec.entity
  -- (Once started, it goes on until all of it is put away, a chest at a time.)
  if e.get_main_inventory().count_empty_stacks() >= MIN_FREE and not s.stashing then return nil end
  -- Failing over and over (no room for a chest, say): left for 5 minutes.
  if (s.fails.stash or 0) >= 3 then
    s.stash_retry = s.stash_retry or game.tick + util.RETRY_TICKS
    if game.tick < s.stash_retry then return nil end
    s.fails.stash, s.stash_retry = nil, nil
  end
  local put = surplus(rec, w, s)
  s.stashing = #put > 0 or nil
  if #put == 0 then return nil end
  -- The owner's designated storage chest first, then its own: the first with room for what there's most of (an empty slot,
  -- or a stack of it that isn't full).
  local chest
  local function fits(c, item) return c.get_inventory(defines.inventory.chest).get_insertable_count(item) > 0 end
  for _, list in ipairs({memory.chests(rec, "storage"), M.chests(rec, s)}) do
    for _, c in ipairs(list) do
      if not chest and fits(c, put[1][1]) then chest = c end
    end
  end
  local steps, at = {}, chest and chest.position
  if not at then
    if not (prototypes.item[M.CHEST] and prototypes.entity[M.CHEST]) then s.stashing = nil; return nil end
    local looking
    at, looking = spot(rec, s, h, avoid)
    if looking then return nil, {code = "chest_spot_search"} end
    if not at then s.stashing = nil; return nil end
    local how, place, why = h.stage(rec, w, {label = "storage chest", places = {{M.CHEST, {position = at}}}, works = s.works, row = "try", as_stands = true})
    if how == "wait" then return place, why end
    for _, step in ipairs(place) do steps[#steps + 1] = step end
    s.stash = s.stash or {}
    s.stash[#s.stash + 1] = {x = at.x, y = at.y, surface = e.surface.index}
  end
  local names = {}
  for _, it in ipairs(put) do
    -- (What this chest has no room for is put away on a later turn, in one that has.)
    if #steps < steps_job.MAX and (not chest or fits(chest, it[1])) then
      steps[#steps + 1] = {action = "insert", item = it[1], count = it[2], x = at.x, y = at.y}
      names[#names + 1] = it[1]
    end
  end
  return {kind = "steps", args = {steps = steps}, fix = "stash",
    describe = "putting " .. table.concat(names, ", ") .. " in a storage chest (the inventory is nearly full)"}
end

return M
