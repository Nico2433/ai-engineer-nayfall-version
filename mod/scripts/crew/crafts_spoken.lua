-- What the engineer carries or is about to make that is spoken for, so that no automatic craft takes it (crafts.lua's part, which
-- puts these on its own table): a request's reservations, the hold of a build's list, what an order's job has on the way, and what an
-- order just fetched or the autopilot gathers for its step (`rec.crafts.trip`).
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local how_near = require("scripts.knowledge.calm")
local ledger = require("scripts.knowledge.goals_ledger")
local sorted = require("scripts.core.sorted")

local M = {}
local HOLD = 3 * 60 * 60
local GAP = 60 * 60
local within = {building = false} -- (true only inside one call: the gathering, or a craft order, of the build that holds)

-- Drops what is empty of `rec.crafts`, and the table itself.
local function tidy(rec)
  local c = rec.crafts
  if not c then return end
  if c.list and #c.list == 0 then c.list = nil end
  if next(c) == nil then rec.crafts = nil end
end

-- Reservations: `rec.crafts.reserved = {[task] = {expires = tick, items = {[item] = n}}}`. A request's take reserves what it fetched
-- (task "request": one request at a time) so the automatic crafts (kit, upkeep, autopilot) don't spend it before the request's craft runs.
local TTL = 3 * 60 * 60 -- (a few minutes)

local function live(rec)
  local r = rec.crafts and rec.crafts.reserved
  if not r then return nil end
  for task, v in pairs(r) do
    if v.expires <= game.tick then r[task] = nil end
  end
  if next(r) == nil then
    rec.crafts.reserved = nil
    tidy(rec)
    return nil
  end
  return r
end

-- Sets `items` ({[item] = n}) aside for `task`, adding to what it holds; the TTL restarts.
function M.reserve(rec, task, items)
  rec.crafts = rec.crafts or {}
  local r = rec.crafts.reserved or {}
  rec.crafts.reserved = r
  local v = r[task] or {items = {}}
  r[task] = v
  for item, n in pairs(items) do v.items[item] = (v.items[item] or 0) + n end
  v.expires = game.tick + TTL
end

-- Drops `task`'s reservation, or with `items` ({[item] = n}) only that much of it.
function M.release(rec, task, items)
  local r = live(rec)
  local v = r and r[task]
  if not v then return end
  if items then
    for item, n in pairs(items) do
      local left = (v.items[item] or 0) - n
      v.items[item] = left > 0 and left or nil
    end
    if next(v.items) == nil then r[task] = nil end
  else
    r[task] = nil
  end
  live(rec)
end

-- The build's hold in force, or nil (also nil to the build itself).
local function set_aside(rec)
  local c = rec.crafts
  local h = c and c.build
  if not h then return nil end
  if game.tick >= h.till + HOLD then
    c.build = nil
    tidy(rec)
    return nil
  end
  if within.building or game.tick >= h.till then return nil end
  return h
end

-- What the crafts for `list` will take from the pack: {[item] = n}, what they make for each other left out.
local function takes(e, list, plan)
  local need, made = {}, {}
  for _, c in ipairs((plan or handcraft.expand(e, list)).crafts) do
    local recipe = prototypes.recipe[c[1]]
    for _, i in ipairs(recipe.ingredients) do
      if i.type == "item" then
        local n = i.amount * c[2]
        local used = math.min(made[i.name] or 0, n)
        if used > 0 then made[i.name], n = made[i.name] - used, n - used end
        if n > 0 then need[i.name] = (need[i.name] or 0) + n end
      end
    end
    for _, p in ipairs(recipe.products) do
      if p.type == "item" then made[p.name] = (made[p.name] or 0) + c[2] * handcraft.makes(recipe, p.name) end
    end
  end
  return need
end

-- What a goal waiting on its bill has of it: the bill's parts it carries and what the missing ones are made of, {[item] = n}. Only
-- while the pack covers all of it (a part delivery holds nothing: the goal names what is short), from the bringing until the goal's own
-- list holds it (`g.bill`: of one taken up again and not yet at its building). Looked at once a tick.
local billed_at = {}
local function billed(rec)
  local c = billed_at[rec.id]
  if c and c.tick == game.tick then return c.items end
  local e, items = rec.entity, nil
  local book = ledger.peek(rec.id)
  for _, g in ipairs(book and book.list or {}) do
    local active = g.status == "ACTIVE"
    local bill = active and g.bill
    for _, b in ipairs(g.status == "BLOCKED" and g.blockers or {}) do bill = bill or b.bill end
    if bill and g.surface == e.surface.name then
      local list = {}
      for _, name in ipairs(sorted.keys(bill)) do list[#list + 1] = {name, bill[name]} end
      local plan = handcraft.expand(e, list)
      if not next(plan.raw) then
        items = items or {}
        local need = takes(e, list, plan)
        for _, x in ipairs(list) do need[x[1]] = (need[x[1]] or 0) + math.min(x[2], e.get_item_count(x[1])) end
        for item, n in pairs(need) do items[item] = (items[item] or 0) + n end
      end
    end
    -- (What a goal lives off from elsewhere without its coming at a rate, a pile brought for it, is the goal's: all of it that is in the
    -- pack on its way to the machines. Light armour was made of it.)
    if active and g.outside and not g.outside.sustained and g.surface == e.surface.name then
      for item in pairs(g.outside.need) do -- (into a table: the order is no matter)
        local held = e.get_item_count(item)
        if held > 0 then
          items = items or {}
          items[item] = math.max(items[item] or 0, held)
        end
      end
    end
  end
  billed_at[rec.id] = {tick = game.tick, items = items}
  return items
end

-- Once all a build's list is at hand and none of its crafts still waits (a waiting order has not taken its ingredients), it lets go.
-- (Looked at each tick too: who asked may not ask again, or ask next for a shorter list.)
local function let_go(rec)
  local c = rec.crafts
  if not (c and c.build) then return end
  if not c.build.done then
    for _, x in ipairs(c.build.list or {}) do
      if rec.entity.get_item_count(x[1]) < x[2] then return end
    end
  end
  for _, o in ipairs(c.list or {}) do
    if o.build then return end
  end
  c.build = nil
  tidy(rec)
end

-- The ghosts job's hold for another kind than `key`, let go once none of its crafts waits.
local function drop_own(rec, key)
  local c = rec.crafts
  if not (c and c.build and c.build.label == "ghosts" and c.build.key ~= key) then return end
  for _, o in ipairs(c.list or {}) do
    if o.build then return end
  end
  c.build = nil
  tidy(rec)
end

-- Sets aside what `need` is, under `key`. False when it holds nothing: nothing to craft, another build's turn, or given up lately.
-- One build holds at a time; one of a higher `first` (what gives the plates back after a raid) takes it over. One given up leaves a
-- minute for anyone's feeding, then another may hold; itself only after HOLD.
local function hold(rec, key, need, list, first)
  local c = rec.crafts
  local h = c and c.build
  if h and game.tick >= h.till then
    if game.tick < h.till + (h.key == key and HOLD or GAP) then return false end
    c.barred = h.key ~= key and {key = h.key, till = h.till + HOLD} or nil
    c.build, h = nil, nil
  end
  if h and h.key ~= key then
    if (first or 0) <= (h.first or 0) or not next(need) then return false end
    h = nil
  end
  if c and c.barred and c.barred.key == key and game.tick < c.barred.till then return false end
  if not next(need) then -- (nothing left to craft)
    if h then
      h.done = true
      let_go(rec)
    end
    return false
  end
  h = h or {key = key, till = game.tick + HOLD, first = first}
  local have = 0
  for item, n in pairs(need) do have = have + math.min(n, rec.entity.get_item_count(item)) end
  if have > (h.best or have) then h.till = game.tick + HOLD end
  h.best = math.max(have, h.best or 0)
  h.items, h.done = need, nil
  h.list = {}
  for i, x in ipairs(list) do h.list[i] = {x[1], x[2]} end
  rec.crafts = rec.crafts or {}
  rec.crafts.build = h
  return true
end

-- `rec.crafts.trip` = {[who] = {[item] = {n, till}}}: what the engineer is sent for, however it is had (a chest, a machine, dug,
-- chopped), and by whom: a step of the autopilot's (`who`: the label it gathers under) or an order's take (ORDER). The kit and the armor
-- it makes itself leave it alone (`free` for "kit"); the machines don't: much of it is gathered for them. What one is sent for is
-- renewed, counted down and ended by that one alone: a goal that feeds plates kept an order's two hundred from the kit for good, and
-- three plates for an inserter left a goal's fifty to it.
local ORDER = "order"
local USE = 600 -- ticks to use it once all of the list is in the pack
local TOOK = 30 * 60 -- ticks what an order took is left alone: the engineer is about to be asked to use it
local function trip(rec)
  local t = rec.crafts and rec.crafts.trip
  if not t then return nil end
  for who, items in pairs(t) do
    for item, x in pairs(type(items) == "table" and items or {}) do
      if type(x) ~= "table" or (x.till or 0) <= game.tick then items[item] = nil end
    end
    if type(items) ~= "table" or not next(items) then t[who] = nil end
  end
  if next(t) then return t end
  rec.crafts.trip = nil
  tidy(rec)
end

-- What `who` is sent for, to write in: {[item] = {n, till}}.
local function sent(rec, who)
  local t = trip(rec) or {} -- (first: the last of an old one takes the empty `rec.crafts` with it)
  rec.crafts = rec.crafts or {}
  rec.crafts.trip = t
  t[who] = t[who] or {}
  return t[who]
end

-- How much of `item` trips are for: an order's, beside the most any step goes for (they take turns, and ask again).
local function trip_keeps(rec, item)
  local order, step = 0, 0
  for who, items in pairs(trip(rec) or {}) do
    local n = items[item] and items[item].n or 0
    if who == ORDER then order = n else step = math.max(step, n) end
  end
  return order + step
end

-- An order just took `items` ({[item] = n}). (Not the autopilot, whose gathering notes its own, nor what the kit and the turrets fetch.)
function M.took(rec, items)
  if rec.job and (rec.job.auto or rec.job.defense) then return end
  local mine = sent(rec, ORDER)
  for item, n in pairs(items) do mine[item] = {n = n + (mine[item] and mine[item].n or 0), till = game.tick + TOOK} end
end

-- The machines `who` brought `item` for are fed `n` of it now: the rest stays theirs, so long as they go on taking it. (A goal brings
-- all it needs in one trip, and its machine takes it bit by bit. Asked for only beside another part, forty wood lay unused for minutes.)
function M.feeds(rec, who, item, n)
  local t = trip(rec)
  local mine = t and t[who]
  local x = mine and mine[item]
  if not x then return end
  x.n = x.n - n
  if x.n > 0 then x.till = math.max(x.till, game.tick + HOLD) else mine[item] = nil end
end

-- Notes what a gathering of `list` for `who` (`need`: what its crafts take) goes for (`going`), or that all of it is at hand.
local function note_step(rec, who, list, need, going)
  local t = trip(rec)
  local mine = going and sent(rec, who) or t and t[who]
  if not mine then return end
  local wants = {}
  for item, n in pairs(need) do wants[item] = n end
  for _, x in ipairs(list) do wants[x[1]] = (wants[x[1]] or 0) + x[2] end
  for item, n in pairs(wants) do
    if going then mine[item] = {n = n, till = game.tick + HOLD}
    elseif mine[item] then mine[item].till = math.min(mine[item].till, game.tick + USE) end
  end
end

-- What a trip takes its parts out of.
local HOLDS = {"assembling-machine", "furnace", "rocket-silo", "container", "logistic-container", "linked-container", "infinity-container"}

-- What a take still ahead can bring now, {[item] = n}: what its machine or chest holds of the item named, or all it has made, less
-- what takes before it in the trip have of the same (`counted`: by the building's number). (Off a belt nothing is counted on.)
local function brings(e, step, target, counted)
  if not (target and target.valid) then
    target = step.x and util.standing_type(e.surface, e.force, HOLDS, {x = step.x, y = step.y}, 0.1)
    if target and step.expect_unit and target.unit_number ~= step.expect_unit then target = nil end
  end
  if not target or target.type == "transport-belt" then return {} end
  local out = {}
  if step.item then
    out[step.item] = target.get_item_count({name = step.item, quality = step.quality or "normal"})
  else
    local inv = target.get_output_inventory() or target.get_inventory(defines.inventory.chest)
    for _, stack in ipairs(inv and inv.get_contents() or {}) do out[stack.name] = (out[stack.name] or 0) + stack.count end
  end
  local had = counted[target.unit_number] or {}
  counted[target.unit_number] = had
  for name, held in pairs(out) do
    local left = math.max(0, held - (had[name] or 0))
    out[name] = step.item and math.min(step.count or left, left) or left
    had[name] = (had[name] or 0) + out[name]
  end
  return out
end

-- What the job in hand has still to put in or hand over out of the pack, {[item] = n}: not spare from when it is carried or made until
-- it is in. (An automatic craft that waited behind an insert's own gears took them the moment they were made.) What a take ahead of an
-- insert brings for it is not: counted as if it were, a goal's queued craft was refused its turn with all it takes in the pack.
-- (`all`: every insert still ahead, wherever it is to come from.) It looks at each machine taken from: who asks for many items asks
-- once and hands it to `free` (never kept past the call: the job's steps change within a tick).
local function on_the_way(rec, all)
  local out, got, takes_ahead, counted, job = {}, {}, {}, {}, rec.job
  local function add(kind, step, n)
    if kind == "take" then
      takes_ahead[#takes_ahead + 1] = step
      return
    end
    local item = step.item
    if (kind == "insert" or kind == "give") and type(item) == "string" and n and n > 0 then
      for i, take in ipairs(all and {} or takes_ahead) do
        for name, k in pairs(brings(rec.entity, take, take.target, counted)) do got[name] = (got[name] or 0) + k end
        takes_ahead[i] = nil
      end
      local used = math.min(got[item] or 0, n)
      if used > 0 then got[item] = got[item] - used end
      if n > used then out[item] = (out[item] or 0) + n - used end
    end
  end
  if job and job.steps then
    local now = job.current
    if now then add(now.kind, now, (now.count or 0) - (now.done or 0)) end
    for i = job.index + 1, #job.steps do add(job.steps[i].action, job.steps[i], job.steps[i].count) end
  elseif job then
    add(job.kind, job, (job.count or 0) - (job.done or 0))
  end
  return out
end

-- `gather` (get_items: rec, w, list, label, opts -> action, why, busy) holding what a build's list needs while it gathers it. A build
-- inside another's gathering is part of it; one inside a plain gathering (the stone drill, while stone is got for furnaces) holds.
-- A list that would craft from what is set aside for another waits.
-- Whichever it is, what it goes for is on the trip (note_step).
function M.for_builds(gather)
  local function noted(rec, w, list, label, opts, need)
    local action, why, busy, code = gather(rec, w, list, label, opts)
    if action or not busy then note_step(rec, label or "", list, need, action ~= nil) end
    return action, why, busy, code
  end
  return function(rec, w, list, label, opts)
    if within.building then return noted(rec, w, list, label, opts, takes(rec.entity, list)) end
    local placed = {}
    for _, x in ipairs(list) do
      local item = prototypes.item[x[1]]
      if item and item.place_result then placed[#placed + 1] = x[1] end
    end
    local key = table.concat(placed, ",")
    -- (A ghosts job goes from kind to kind as they stand: its own hold for the last one, with nothing of it left to craft,
    -- kept it waiting for plates that nobody else was after.)
    if label == "ghosts" and key ~= "" then drop_own(rec, key) end
    local need = takes(rec.entity, list)
    if key == "" or not hold(rec, key, need, list, opts and opts.first) then
      local h = set_aside(rec)
      local way = h and on_the_way(rec)
      for item, n in pairs(h and need or {}) do
        -- (Only what is carried but spoken for: what isn't carried at all it may gather.)
        local free = h.items[item] and M.free(rec, item, nil, way)
        if free and free < n and free < rec.entity.get_item_count(item) then
          return nil, {code = "set_aside", label = label, item = item, task = h.key}, true
        end
      end
      return noted(rec, w, list, label, opts, need)
    end
    rec.crafts.build.label = label
    local action, why, busy, code = util.during(within, "building", true, noted, rec, w, list, label, opts, need)
    local c = rec.crafts
    if not busy and c and c.build and c.build.key == key then
      c.build.done = true
      let_go(rec)
    end
    return action, why, busy, code
  end
end

-- How many of `item` the engineer holds that no other task has reserved (`task`'s own reservation counts as free to it). For the "kit"
-- what a trip is for isn't free either.
-- (`way`: on_the_way(rec), of one who asks about many items at one go.)
function M.free(rec, item, task, way)
  local held = rec.entity.get_item_count(item)
  for t, v in pairs(live(rec) or {}) do
    if t ~= task then held = held - (v.items[item] or 0) end
  end
  local h = set_aside(rec)
  -- (A build's trip is in both: one need.)
  local kept = math.max(h and h.items[item] or 0, task == "kit" and trip_keeps(rec, item) or 0)
  if task == "kit" then
    local bill = billed(rec)
    kept = math.max(kept, bill and bill[item] or 0)
  end
  return math.max(0, held - kept - ((way or on_the_way(rec))[item] or 0))
end

-- How many of the `item` still to come from the hands are claimed: what a build's list, a step's trip, a goal's bill, a request or an insert
-- or give under way is to have of it, past what the pack holds.
function M.claimed(rec, item)
  local h, kept = set_aside(rec), trip_keeps(rec, item)
  for _, x in ipairs(h and h.list or {}) do
    if x[1] == item then kept = math.max(kept, x[2]) end
  end
  local bill = billed(rec)
  kept = math.max(kept, bill and bill[item] or 0)
  for _, v in pairs(live(rec) or {}) do kept = kept + (v.items[item] or 0) end
  kept = kept + (on_the_way(rec, true)[item] or 0)
  return math.max(0, kept - rec.entity.get_item_count(item))
end

-- (`name` here and below: a recipe's, or an item's, whose recipe may be named otherwise: handcraft.named, as an order of it is.)
-- How many crafts of `name` the part of the engineer's own gun is short of (inventory.GUN_PART): 0 for what isn't its gun's ammo.
function M.gun_short(rec, name)
  local recipe = handcraft.named(rec.entity, name)
  for _, p in ipairs(recipe and recipe.products or {}) do
    if p.type == "item" and prototypes.item[p.name].type == "ammo" then
      return math.ceil(util.gun_short(rec.entity, p.name) / handcraft.makes(recipe, p.name))
    end
  end
  return 0
end

-- What `count` crafts of the recipe for `name` take of each item: the parts it carries, and what the ones it lacks are made of.
local function needs(e, name, count)
  local parts, recipe = {}, handcraft.named(e, name)
  for _, i in ipairs(recipe and recipe.ingredients or {}) do
    if i.type == "item" then parts[#parts + 1] = {i.name, i.amount * count} end
  end
  local need = takes(e, parts)
  for _, x in ipairs(parts) do need[x[1]] = (need[x[1]] or 0) + math.min(x[2], e.get_item_count(x[1])) end
  return need
end

-- What a player's or the model's waiting orders still need of each item, {[item] = n}. (The running order's share is out of the pack
-- already: crafts.available doesn't count on getting it back.)
function M.waiting_uses(rec)
  local e, held = rec.entity, {}
  for _, o in ipairs(rec.crafts and rec.crafts.list or {}) do
    if o.by == "request" then
      for item, n in pairs(needs(e, o.recipe, o.count)) do held[item] = (held[item] or 0) + n end
    end
  end
  return held
end

-- Whether `count` crafts of `name` would take from the pack what those orders still need.
function M.ordered_away(rec, name, count)
  local e, held = rec.entity, M.waiting_uses(rec)
  if not next(held) then return false end
  for item, n in pairs(needs(e, name, count)) do
    if held[item] and e.get_item_count(item) - held[item] < n then return true end
  end
  return false
end

-- Whether a part of `count` crafts of `name` that it carries is set aside for something else than `task`. From the "kit" nothing is
-- kept with enemies near, nor what the gun's own part takes: it is alive first.
local function spoken_for(rec, name, count, task, way)
  local kit = task == "kit"
  way = way or on_the_way(rec)
  if not (live(rec) or set_aside(rec) or next(way) or kit and (trip(rec) or billed(rec))) then return false end
  if kit and (count <= M.gun_short(rec, name) or how_near.at(rec.entity, "gear")) then
    return false
  end
  -- (Only what is carried but spoken for: a part it doesn't carry is made on the way, of what is free.)
  local e = rec.entity
  for item, n in pairs(needs(e, name, count)) do
    local free = M.free(rec, item, task, way)
    if free < n and free < e.get_item_count(item) then return true end
  end
  return false
end

-- How many of `n` crafts of `name` the standing kit can make now of what is nobody else's.
function M.spare(rec, name, n, way)
  n = math.min(n, handcraft.count(rec.entity, name))
  way = way or on_the_way(rec)
  while n > 0 and spoken_for(rec, name, n, "kit", way) do n = math.floor(n / 2) end
  return n
end

-- How many of `item` a build's list or a request asks for now.
function M.asked(rec, item)
  local n = 0
  local h = rec.crafts and rec.crafts.build
  for _, x in ipairs(h and h.list or {}) do
    if x[1] == item then n = n + x[2] end
  end
  for _, v in pairs(live(rec) or {}) do n = n + (v.items[item] or 0) end
  return n
end

M.within, M.tidy, M.live, M.let_go, M.on_the_way, M.spoken_for, M.trip = within, tidy, live, let_go, on_the_way, spoken_for, trip

return M
