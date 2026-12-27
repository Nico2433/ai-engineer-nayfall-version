-- Job part, chests: direct supply from a chest, chest groups, allowed chests, stock stages, the order_supply job kind.
local geometry = require("scripts.core.geometry")
local shared = require("scripts.job.jobs_shared")
local crafts = require("scripts.crew.crafts")
local M = shared.facade
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local group = require("scripts.core.group")
local engineer = require("scripts.crew.engineer")
local ledger = require("scripts.knowledge.goals_ledger")
local base_supply = require("scripts.job.base_supply")
local memory = require("scripts.crew.memory")
local marks = require("scripts.crew.marks")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_find = require("scripts.job.jobs_find")
local entity_at = jobs_find.entity_at
local jobs_supply = require("scripts.job.jobs_supply")
local siblings, supply_done, supply_errand, supply_report = jobs_supply.siblings, jobs_supply.supply_done, jobs_supply.supply_errand, jobs_supply.supply_report
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local base_ready, collected, machines_with, stocked = jobs_own_stock.base_ready, jobs_own_stock.collected, jobs_own_stock.machines_with, jobs_own_stock.stocked
local jobs_policy = require("scripts.job.jobs_policy")
local by_build_order, by_itself = jobs_policy.by_build_order, jobs_policy.by_itself
local takeable = require("scripts.job.jobs_machines").takeable

local P = {}

-- Settled when a call from outside comes in, not when its turn does (the owner's next message replaces the request's points): the unit number
-- of the hold at its x, y that the request names now, else nil.
local function named_hold(rec, args)
  if type(args.x) ~= "number" or type(args.y) ~= "number" then return nil end
  local target = entity_at(rec.entity.surface, {x = args.x, y = args.y}, function(entity)
    return entity.force == rec.entity.force and entity.get_max_inventory_index() > 0
  end)
  target = target and (containers.hold_on(target) or target)
  return target and containers.hands_off(target) and marks.names(rec, target) and target.unit_number or nil
end

-- `neutral`: also the map's own containers (neutral force: Obsidiax's failed engineer, crash-site chests), for
-- take only. Never another player's force, and nothing is ever inserted into a neutral one.
local function container_at(rec, args, neutral)
  local target = entity_at(rec.entity.surface, {x = args.x, y = args.y}, function(entity)
    if entity.force == rec.entity.force then return entity.get_max_inventory_index() > 0 end
    return neutral and entity.force.name == "neutral" and (containers.is_chest(entity.type))
  end)
  if not target then util.fail("No building with an inventory at " .. serpent.line({args.x, args.y})) end
  target = containers.hold_on(target) or target
  -- (A hold is loaded or emptied only when asked: it has a memory role, or a call from outside named it, `named_hold`.)
  if containers.hands_off(target) and not memory.role_of(rec, target) and not (args.external and args.hold == target.unit_number) then
    util.fail("That " .. target.name .. " is its owner's: I load or empty it only when they ask for that one. Ask them to ping it (or give its " ..
      "coordinates), then call again")
  end
  return target
end

-- One explicit pickup for this order only. A refuelling mine measures progress from
-- its starting inventory, so a partial pickup naturally leaves only the rest to mine.
-- Why a marked chest can't be picked from, or nil. (Another engineer's can: marking it names it, and only somebody who may give
-- this one orders can mark.)
local function direct_refusal(rec, chest, destination)
  local e = rec.entity
  if not (chest and chest.valid) then return "There's no chest there: mark one." end
  if chest.force ~= e.force then return "That chest is another force's." end
  if chest == destination then return "That chest is where the items go: mark another one." end
  if chest.surface ~= e.surface then return "That chest is on another surface." end
  if chest.type ~= "container" then return "Mark a plain chest, not a logistic one." end
  if ledger.fuel_chest(chest) then return "That chest holds a belt line's fuel: it stays the line's." end
  if containers.hands_off(chest) and not memory.role_of(rec, chest) then return "That is a rocket's hold, for loading or riding: nothing is taken out of it." end
end

-- What a marked chest can give: take_out moves normal quality only.
local function markable(chest, item)
  return chest.get_item_count{name = item, quality = "normal"}
end

function M.clear_direct(rec)
  if rec.job then rec.job.direct = nil end
  if rec.starter then rec.starter.direct = nil end
  if rec.held_order then rec.held_order.direct = nil end
end

function M.direct_supply(rec, player, x, y, surface)
  -- (Anyone who may talk to it, as for everything it is asked: the owner, an assigned or allowed player; the blacklist wins.)
  if not util.may_use(rec, player) then return "You can't direct this engineer." end
  if not x then M.clear_direct(rec); return "Supply pickup off." end
  local st = rec.starter
  local job = rec.held_order or rec.job
  local order = st and st.order or job
  local mine = rec.job
  mine = mine and mine.kind == "mine" and ((mine.auto and (mine.auto.held_order or mine.auto.starter_order))
      or (not st and not rec.held_order and mine.named))
    and not mine.targets and mine.item and mine or nil
  if not order or ((order.kind ~= "insert" and order.kind ~= "give" or order.auto) and order ~= mine) then
    return "No pending give, insert or counted gathering job."
  end
  local args = st and order.args or order
  local holder = st or job
  local e = rec.entity
  if not (e and e.valid and player.force == e.force and surface == e.surface.name) then
    return "Mark a chest on the engineer's surface and force."
  end
  local destination = order.kind == "insert" and job and not st and job.target or nil
  if st and order.kind == "insert" then
    local ok, target = pcall(container_at, rec, args)
    if not ok then
      util.unexpected("the insert destination", target)
      return "The insert destination is gone."
    end
    destination = target
  end
  local found = e.surface.find_entities_filtered{position = {x, y}, type = containers.CHEST_TYPES}
  local chest = found[1]
  for _, c in ipairs(found) do if c.force == e.force then chest = c break end end
  local refusal = direct_refusal(rec, chest, destination)
  if refusal then return refusal end
  if mine and markable(chest, mine.item) > 0 and mine.start_count + mine.wanted > e.get_item_count(mine.item) then
    holder.direct = nil
    holder, args = mine, mine
  elseif not args.count or markable(chest, args.item) == 0 or args.count - (args.done or 0) <= e.get_item_count(args.item) then
    return "The marked chest has nothing needed for this order."
  elseif job and not st and job.making then
    local making = job.making
    if making.results[#making.results] and making.results[#making.results].given then return "Already delivered." end
    if markable(chest, args.item) < args.count - e.get_item_count(args.item) then
      return "A make plan is already running. Mark a chest covering the remaining order, or let the plan finish."
    end
  end
  if mine and holder ~= mine then mine.direct = nil end
  holder.direct = {chest = chest, item = args.item, destination = destination, owner = rec.owner, by = player.index}
  return "One pickup of " .. args.item .. " from the marked chest for this order."
end

-- true while walking. Check the cheap conditions en route; recheck protections
-- at the actual transfer. An inaccessible or emptied source never fails the order.
function M.direct_tick(rec, job, holder, target)
  local d, e = holder.direct, rec.entity
  local chest = d.chest
  local need = target - e.get_item_count(d.item)
  -- The order this pickup serves: the starter's or the held one for their own mine, else the holder itself.
  local auto = holder.auto
  local pending = (auto and auto.starter_order and rec.starter) or (auto and auto.held_order and rec.held_order) or holder
  if pending.task and M.task_running and not M.task_running(rec, pending.task) then need = 0 end
  -- (Whoever pointed at the chest still has to be allowed to talk to it: a blacklisted guest's pickup stops.)
  local pointer = d.by and util.find_player(d.by)
  if d.by and not (pointer and util.may_use(rec, pointer)) then need = 0 end
  if need > 0 and d.owner == rec.owner and chest.valid and chest.surface == e.surface and chest.force == e.force
      and markable(chest, d.item) > 0 then
    if not d.started then
      engineer.halt(rec)
      local sub = job.making and job.making.current or job
      job.walk, sub.walk = nil, nil
      if sub.gather then sub.gather.walk = nil end
      d.started = game.tick
    end
    local ok, arrived = pcall(approach, rec, job, chest.position, e.reach_distance - 0.5, true)
    if ok and not arrived and game.tick - d.started < 3 * 60 * 60 then return true end
    if not ok then util.unexpected("walking to the marked chest", arrived) end
    local destination = d.destination
    if ok and arrived and rec.starter and rec.starter.order.kind == "insert" then
      local found, target_entity = pcall(container_at, rec, rec.starter.order.args)
      if not found then util.unexpected("the insert destination", target_entity) end
      destination = found and target_entity or chest -- No destination: no withdrawal.
    end
    if ok and arrived and e.can_reach_entity(chest)
        and (not destination or destination.valid) and not direct_refusal(rec, chest, destination)
        and (not job.making or markable(chest, d.item) >= need) then
      local taken = base_supply.take_out(rec, chest, d.item, math.min(need, markable(chest, d.item)), "normal", "asked")
      local mine = job.kind == "mine" and job or job.gather
      if mine and taken > 0 then mine.from_mark = (mine.from_mark or 0) + taken end
    end
  end
  holder.direct, job.walk = nil, nil
  engineer.halt(rec)
  return false
end

-- Don't discard a partial nested make, or interrupt a queued craft. A full
-- pickup can replace its remaining steps before their final handover.
function M.order_pickup(rec, job)
  if job.making and crafts.awaits(rec, job) then
    engineer.halt(rec) -- (nothing steers it this tick: it would walk on)
    return true
  end
  local remaining = job.count - (job.done or 0)
  if M.direct_tick(rec, job, job, remaining) then return true end
  if rec.entity.get_item_count(job.item) >= remaining then
    job.making, job.gather, job.collect, job.stock = nil, nil, nil, nil
  end
  return false
end

local kind_order_supply = {
  start = function() return {describe = "collecting from the marked chest for your order"} end,
  tick = function(rec, job)
    local st = rec.starter
    if st and st.direct and not M.direct_tick(rec, job, st, st.order.args.count) then
      st.supplied = rec.entity.get_item_count(st.order.args.item) >= st.order.args.count
    end
    if not st or not st.direct then return {finished = true} end
  end,
}

-- The one source rule for what the engineer may take from containers when it needs an item (insert, give, fuel, and defense's arm fetch),
-- besides its own buildings (which the setting's own tier already covers): the chests the owner gave a role in memory (kit,
-- build, storage, ammo); and every container of the force within PING_CHEST_RADIUS of a spot the owner pinged in the current request
-- (marks.current) or, for the arming and combat callers (`recall`) when the request has none, the asker's own pings of the last five minutes (marks.recalled), whatever the setting `ai-engineer-use-force-production` says: those the owner pointed at are theirs to give. Never the
-- base's production otherwise. `item`: only those holding it; `exclude`: a unit number left out. Nearest first.
local PING_CHEST_RADIUS = marks.CHEST_RADIUS

-- A ping or a kit chest names the whole group of chests there: the containers touching one another (flood fill from each one within
-- PING_CHEST_RADIUS of the spot), at most GROUP_MAX of them and GROUP_REACH tiles from where it starts.
M.GROUP_MAX, M.GROUP_REACH = 64, 16

local CONTAINER_TYPES = containers.CHEST_TYPES

-- The containers of `seed`'s force touching `seed`, and those touching them (core/group.lua with no gap).
function M.chest_group(seed)
  return group.chain(seed, {filter = {type = CONTAINER_TYPES}, gap = 0, max = M.GROUP_MAX, reach = M.GROUP_REACH,
    accept = function(c) return not containers.hands_off(c) end})
end

-- The chests a spot at `pos` names: those within PING_CHEST_RADIUS of it, each with the group touching it (never a chest further off: a
-- point named in a message 6 tiles from some chest of the base's production doesn't make that chest the owner's to give).
local function chests_at(surface, force, pos)
  local near = surface.find_entities_filtered{position = pos, radius = PING_CHEST_RADIUS, force = force, type = CONTAINER_TYPES}
  table.sort(near, geometry.nearer(pos))
  -- (Chests touching each other each bring the whole group: every chest once.)
  local out, seen = {}, {}
  for _, c in ipairs(near) do
    for _, g in ipairs(M.chest_group(c)) do
      if g.unit_number and not seen[g.unit_number] then seen[g.unit_number] = true out[#out + 1] = g end
    end
  end
  return out
end

-- The chests a spot at `pos` is on, with their groups (unit numbers as keys).
local function chests_under(surface, force, pos)
  local out = {}
  for _, c in ipairs(surface.find_entities_filtered{area = geometry.box_around(pos, 0.15), force = force, type = CONTAINER_TYPES}) do
    for _, g in ipairs(M.chest_group(c)) do out[g.unit_number] = true end
  end
  return out
end

marks.chests_at = chests_at -- (marks.annotate says what stands at a ping; marks can't require this file)

-- How long a chest listed as shown stays given: an order plans its trips now and gets there later, when the request has other points.
local SHOWN = 30 * 60 * 60
local function note_shown(rec, unit)
  rec.shown = rec.shown or {}
  if not rec.shown[unit] then
    for u, at in pairs(rec.shown) do if game.tick - at > SHOWN then rec.shown[u] = nil end end
  end
  rec.shown[unit] = game.tick
end

-- `lasting`: without the pings, only what was given for good.
function M.allowed_chests(rec, item, exclude, recall, lasting)
  local e = rec.entity
  local surface = e.surface
  local seen, out = {}, {}
  local function add(c)
    if c and c.valid and c.unit_number and not seen[c.unit_number] and c.unit_number ~= exclude and c.force == e.force and c.surface == surface
        and (containers.is_chest(c.type)) and (not item or c.get_item_count(item) > 0) and not ledger.fuel_chest(c)
        -- (A rocket's hold somebody pinged is to be loaded or ridden: no source of things, nor a place to leave what doesn't fit it.)
        and not (containers.hands_off(c) and not memory.role_of(rec, c)) then
      seen[c.unit_number] = true
      out[#out + 1] = c
      return true
    end
  end
  for _, role in ipairs({"kit", "build", "storage", "ammo"}) do
    for _, c in ipairs(memory.chests(rec, role)) do
      add(c)
      -- (The kit chest brings its neighbours: the gear is kept in a row of chests.)
      if role == "kit" then for _, g in ipairs(M.chest_group(c)) do add(g) end end
    end
  end
  -- The pings of this request and the owner's own of the last five minutes ("arm from that chest", said after the ping).
  local spots = lasting and {} or marks.current(rec.id)
  -- (Only the arming and combat sourcing - arm, clear, the kit, vehicles, artillery - look back, and only when this request has no ping of its
  -- own: a chest pinged earlier as a destination ("put iron here") never becomes the source of an unrelated insert or give.)
  if recall and #spots == 0 then for _, p in ipairs(marks.recalled(rec)) do spots[#spots + 1] = p end end
  for _, p in ipairs(spots) do
    if p.surface == surface.name then
      -- (Another engineer's is named only by a ping on it or on its group: one on the ground or the bus near it says nothing of it.)
      local on = chests_under(surface, e.force, p)
      for _, c in ipairs(chests_at(surface, e.force, {x = p.x, y = p.y})) do
        if (on[c.unit_number] or not siblings(rec, c)) and add(c) then note_shown(rec, c.unit_number) end
      end
    end
  end
  table.sort(out, geometry.nearer(e.position))
  return out
end

-- All the chests given to the engineer: those of M.allowed_chests, then those standing inside the places it was told to remember, which
-- nobody named: so no other engineer's, none a goal reserves, no line's fuel. The kit chest is kept from what it does by itself.
function M.given_chests(rec, item, exclude, lasting)
  local e, out, seen, kit = rec.entity, {}, {}, by_build_order(rec)
  local function add(c)
    if not seen[c.unit_number] and not (kit and base_supply.kit(rec, c)) then out[#out + 1] = c end
    seen[c.unit_number] = true
  end
  for _, c in ipairs(M.allowed_chests(rec, item, exclude, nil, lasting)) do add(c) end
  local res
  for _, p in ipairs(rec.memory and rec.memory.places or {}) do
    if p.surface == e.surface.name and not p.no then
      res = res or base_supply.reservations(e.surface)
      for _, c in ipairs(memory.place_chests(rec, p)) do
        if c.unit_number and c.unit_number ~= exclude and c.valid and c.surface == e.surface and c.force == e.force and (not item or c.get_item_count(item) > 0)
            and not base_supply.reserved(c, res) and not ledger.fuel_chest(c) and not siblings(rec, c) then add(c) end
      end
    end
  end
  return out
end

local MACHINE = {}
for _, t in ipairs(group.MACHINE_TYPES) do MACHINE[t] = true end

-- The machines a point of the request is on that have `item` ready: what they made is given for the order, as a pinged chest is.
function M.given_machines(rec, item, exclude)
  local e, out, seen = rec.entity, {}, {}
  for _, p in ipairs(marks.current(rec.id)) do
    if p.surface == e.surface.name then
      for _, m in ipairs(e.surface.find_entities_filtered{position = {p.x, p.y}, radius = 0.1, force = e.force, type = group.MACHINE_TYPES}) do
        if not seen[m.unit_number] and m.unit_number ~= exclude and (not item or takeable(m, item) > 0) then
          seen[m.unit_number], out[#out + 1] = true, m
          note_shown(rec, m.unit_number)
        end
      end
    end
  end
  return out
end

-- Whether a ping on `m` gives it for the order: a chest or a machine.
function M.pingable(m) return containers.is_chest(m.type) or MACHINE[m.type] == true end

-- Whether `m` is one of them, or was when the order under way was planned (base_supply.may_take, whose `look` keeps the request's points;
-- its `lasting`: whether it was given for good).
function M.given(rec, m, look)
  if not (m.unit_number and M.pingable(m)) then return false end
  local lasting = look and look.lasting
  if lasting and MACHINE[m.type] then return false end
  local at = not lasting and rec.shown and rec.shown[m.unit_number]
  if at and game.tick - at <= SHOWN then return true end
  if MACHINE[m.type] then
    local points = look and look.points or marks.current(rec.id)
    if look then look.points = points end
    return marks.names(rec, m, points)
  end
  for _, c in ipairs(M.given_chests(rec, nil, nil, lasting)) do if c == m then return true end end
  return false
end

-- Whether there is anywhere to look for `short` more of `item` before it is made or mined, or that isn't known yet: what it is crafting is on
-- its way. (A big order too few drills make is told so at once, not after a trip for the little its own drills have ready.) `piece`: it is one
-- piece to place: what the engineer builds by itself was gathered beforehand in one trip (get_items), so it goes for no piece of it.
function M.in_stock(rec, item, short, drills_ready, exclude, piece)
  if crafts.pending(rec, item) then return true end
  if piece and by_itself(rec) then return false end
  if not base_supply.ready(rec) then return true end
  if M.big_order(rec, item, short, drills_ready) then
    return stocked(rec, exclude, true)(item) > 0 or base_supply.available(rec, item, "normal") > 0
  end
  return stocked(rec, exclude)(item) > 0 or #machines_with(rec, item, exclude) > 0
end

-- An order's stock stage: what it is crafting of the item is waited for, then what's short of `target` held is collected from the engineer's own buildings and the chests given to it (only
-- what's ready for a big order that drills should make), then an errand to the force's production; `exclude` (a unit number) is never
-- taken from. Then, once the base has been looked through, the order plans only what's still short.
-- What is ready somewhere near or given and brings all of it is fetched as supply.lua chooses (`fetch`); else the order goes round its own
-- buildings, waiting at those that make it, and the chests worth going to.
function M.stock_stage(rec, job, item, target, drills_ready, exclude)
  job.no_wait = M.big_order(rec, item, target - rec.entity.get_item_count(item), drills_ready) or nil
  job.stock = {item = item, target = target, exclude = exclude, since = game.tick, new = true, had = job.collected or 0}
end

-- The fetch of `n` of the stage's item, where near and given places have it all (true); nil while the base is being looked through.
local function fetch_all(rec, st, n)
  if n <= 0 then return false end
  local steps = {}
  local left, _, looking = M.fetch_steps(rec, st.item, n, steps, {exclude = st.exclude, row = "order"})
  if looking and not base_ready(rec, st.since) then return nil end
  if left > 0 then return false end
  st.fetch = shared.kinds.steps.start(rec, {steps = steps})
  return true
end

-- Advances the fetch. One that fails leaves the rest to the round.
local function fetched(rec, job, st)
  local ok, done = pcall(shared.kinds.steps.tick, rec, st.fetch)
  if not ok and type(done) == "table" and done.pending then error(done, 0) end
  if not ok then util.unexpected("fetching " .. st.item, done) end
  if ok and not done then return end
  local base = {taken = 0, receipts = {}}
  for _, r in ipairs(st.fetch.results) do
    if r.taken then job.collected = (job.collected or 0) + (r.taken[1] and r.taken[1].count or 0) end
    base.taken, base.changed = base.taken + (r.from_base or 0), r.changed or base.changed
    for _, line in ipairs(r.receipts or {}) do base.receipts[#base.receipts + 1] = line end
  end
  st.base, st.fetch, st.new, job.walk = base, nil, not ok or nil, nil
end

function M.stock_done(rec, job)
  local st = job.stock
  local short = st.target - rec.entity.get_item_count(st.item)
  if short > 0 and st.new and not st.fetch and crafts.awaits(rec, job, st.item) then
    st.words = st.words or job.describe
    if st.words == job.describe or game.tick % 60 == 0 then job.describe = crafts.wait_text(rec, st.item) end
    return false
  end
  if st.words then job.describe, st.words, st.since = st.words, nil, game.tick end
  if st.new and not st.fetch then
    local all = not st.base and fetch_all(rec, st, short)
    if all == nil then return false end
    st.new, st.since = nil, nil
    if not all then
      local list = machines_with(rec, st.item, st.exclude, short)
      job.collect = #list > 0 and list or nil
    end
  end
  if st.fetch then
    fetched(rec, job, st)
    return false
  end
  if job.collect and not collected(rec, job, st.target) then return false end
  st.supply = st.supply or supply_errand(rec, st.item, st.target, {exclude = st.exclude})
  if not supply_done(rec, job, st.supply) then return false end
  st.since = st.since or game.tick
  if not base_ready(rec, st.since) then return false end
  if st.base then
    for i, line in ipairs(st.base.receipts) do table.insert(st.supply.receipts, i, line) end
    st.supply.taken, st.supply.changed = st.supply.taken + st.base.taken, st.supply.changed or st.base.changed
  end
  local found = supply_report(st.supply)
  -- (What came out of its own buildings and chests is from the base too, and each batch adds to the last.)
  found.taken = found.taken + (job.collected or 0) - (st.had or job.collected or 0) + (job.from_base and job.from_base.taken or 0)
  job.from_base = found
  job.stock, job.walk, job.no_wait = nil, nil, nil
  engineer.halt(rec)
  return true
end

-- May `c` be NAMED to the model as holding something: not a rocket's hold, not a line's fuel chest, not one a goal reserves
-- (`res`: base_supply.reservations), not another engineer's. Each search keeps its own radius and ranking.
function P.may_name(rec, c, res)
  return not containers.hands_off(c) and not base_supply.reserved(c, res) and not ledger.fuel_chest(c) and not siblings(rec, c)
end

P.container_at = container_at
P.named_hold = named_hold
P.take_from = containers.take_from
P.kind_order_supply = kind_order_supply

return P
