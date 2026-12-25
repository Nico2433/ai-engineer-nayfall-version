-- What the engineer carries or is about to make that is spoken for, so that no automatic craft takes it (crafts.lua's part, which
-- puts these on its own table): a request's reservations, the hold of a build's list and what an order's job has on the way.
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")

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
local function takes(e, list)
  local need, made = {}, {}
  for _, c in ipairs(handcraft.expand(e, list).crafts) do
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
-- One build holds at a time. One given up leaves a minute for anyone's feeding, then another may hold; itself only after HOLD.
local function hold(rec, key, need, list)
  local c = rec.crafts
  local h = c and c.build
  if h and game.tick >= h.till then
    if game.tick < h.till + (h.key == key and HOLD or GAP) then return false end
    c.barred = h.key ~= key and {key = h.key, till = h.till + HOLD} or nil
    c.build, h = nil, nil
  end
  if h and h.key ~= key then return false end
  if c and c.barred and c.barred.key == key and game.tick < c.barred.till then return false end
  if not next(need) then -- (nothing left to craft)
    if h then
      h.done = true
      let_go(rec)
    end
    return false
  end
  h = h or {key = key, till = game.tick + HOLD}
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

-- `gather` (get_items: rec, w, list, label, opts -> action, why, busy) holding what a build's list needs while it gathers it. A build
-- inside another's gathering is part of it; one inside a plain gathering (the stone drill, while stone is got for furnaces) holds.
-- A list that would craft from what is set aside for another waits.
function M.for_builds(gather)
  return function(rec, w, list, label, opts)
    if within.building then return gather(rec, w, list, label, opts) end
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
    if key == "" or not hold(rec, key, need, list) then
      local h = set_aside(rec)
      for item, n in pairs(h and need or {}) do
        -- (Only what is carried but spoken for: what isn't carried at all it may gather.)
        local free = h.items[item] and M.free(rec, item)
        if free and free < n and free < rec.entity.get_item_count(item) then
          return nil, label .. ": waiting, the " .. item .. " carried is set aside to build " .. h.key, true
        end
      end
      return gather(rec, w, list, label, opts)
    end
    rec.crafts.build.label = label
    local action, why, busy = util.during(within, "building", true, gather, rec, w, list, label, opts)
    local c = rec.crafts
    if not busy and c and c.build and c.build.key == key then
      c.build.done = true
      let_go(rec)
    end
    return action, why, busy
  end
end

-- What the job in hand has still to put in or hand over, {[item] = n}: not spare from when it is carried or made until it is in.
-- (An automatic craft that waited behind an insert's own gears took them the moment they were made.)
local function on_the_way(rec)
  local out, job = {}, rec.job
  local function add(kind, item, n)
    if (kind == "insert" or kind == "give") and type(item) == "string" and n and n > 0 then out[item] = (out[item] or 0) + n end
  end
  if job and job.kind == "steps" then
    local now = job.current
    if now then add(now.kind, now.item, (now.count or 0) - (now.done or 0)) end
    for i = job.index + 1, #job.steps do add(job.steps[i].action, job.steps[i].item, job.steps[i].count) end
  elseif job then
    add(job.kind, job.item, (job.count or 0) - (job.done or 0))
  end
  return out
end

-- What a trip of the autopilot's is after (taken from a chest, mined or chopped): `rec.crafts.trip = {till = tick, items =
-- {[item] = true}}`. No count, and only the kit's spare crafts are kept off it: what it is gathered for the autopilot crafts itself.
function M.for_trip(rec, items, ticks)
  rec.crafts = rec.crafts or {}
  local t = rec.crafts.trip
  if not t or game.tick >= t.till then t = {items = {}} end
  for name in pairs(items) do t.items[name] = true end
  t.till = game.tick + ticks
  rec.crafts.trip = t
end

-- The trip's mark in force, or nil.
function M.trip(rec)
  local t = rec.crafts and rec.crafts.trip
  if t and game.tick >= t.till then
    rec.crafts.trip, t = nil, nil
    tidy(rec)
  end
  return t
end

-- Whether making `recipe` would use something a trip is after.
function M.trip_uses(rec, recipe)
  local t = M.trip(rec)
  if not t then return false end
  local made = handcraft.expand(rec.entity, {{recipe, 1}}, {fresh = true})
  for item in pairs(made.raw) do
    if t.items[item] then return true end
  end
  for _, mid in ipairs(made.mid) do
    if t.items[mid[1]] then return true end
  end
  return false
end

-- How many of `item` the engineer holds that no other task has reserved (`task`'s own reservation counts as free to it).
function M.free(rec, item, task)
  local held = rec.entity.get_item_count(item)
  for t, v in pairs(live(rec) or {}) do
    if t ~= task then held = held - (v.items[item] or 0) end
  end
  local h = set_aside(rec)
  return math.max(0, held - (h and h.items[item] or 0) - (on_the_way(rec)[item] or 0))
end

-- Whether a part of `count` crafts of `recipe` that it carries is set aside for something else.
local function spoken_for(rec, recipe, count)
  if not (live(rec) or set_aside(rec) or next(on_the_way(rec))) then return false end
  -- (Only what is carried but spoken for: a part it doesn't carry is made on the way, of what is free.)
  local e, parts = rec.entity, {}
  for _, i in ipairs(prototypes.recipe[recipe].ingredients) do
    if i.type == "item" then parts[#parts + 1] = {i.name, i.amount * count} end
  end
  local need = takes(e, parts)
  for _, x in ipairs(parts) do need[x[1]] = (need[x[1]] or 0) + math.min(x[2], e.get_item_count(x[1])) end
  for item, n in pairs(need) do
    local free = M.free(rec, item)
    if free < n and free < e.get_item_count(item) then return true end
  end
  return false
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

M.within, M.tidy, M.live, M.let_go, M.on_the_way, M.spoken_for = within, tidy, live, let_go, on_the_way, spoken_for

return M
