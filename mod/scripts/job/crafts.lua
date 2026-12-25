-- The engineer's one queue for hand-crafting: the only module that touches the game's crafting queue (`check` refuses it elsewhere;
-- the pure rules are core/handcraft.lua). Callers `order` a craft and ask `busy`, `pending`, `waiting` or `queued`.
-- One order at a time is in the game's queue; the rest wait in `rec.crafts.list`, the higher priority first, then by arrival.
-- `rec.crafts` (nil = empty) = {list = {{id, recipe, count, by, quiet}}, now = {id, by, quiet, count}, tell = a `crafting_done`
-- is owed, held = {by, tick}, reserved, short = {[id] = {recipe, count, quiet, tick}}}. `rec.crafting`: a craft that isn't the autopilot's own runs, or a request waits (the
-- autopilot and its refuel trips stand back; background orders still waiting don't hold them).
-- held: set by `stop crafting`; while held the automatic kinds (kit, upkeep, autopilot) are refused, a request (the owner's or
-- the AI's own craft/build order) is not. A new owner message or the autopilot being switched on resumes.
-- `rec.crafts.build`: what is gathered for a build (a list with something to place in it), set aside until the list is all at hand,
-- or HOLD ticks pass without more of it (so a build that never completes starves no machine). One build holds at a time.
-- Feeding, smelting and automatic crafts take only what `free` says is spare; upkeep and care craft as before.
-- Survival crafts (care: armor, storm: lightning rod) stay allowed while held: the owner will decide whether `stop` covers them.
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local triggers = require("scripts.job.triggers")
local gone = require("scripts.core.gone")
local sorted = require("scripts.core.sorted")
local gui = require("scripts.ui.gui")
local M = {}
local HOLD = 3 * 60 * 60
local GAP = 60 * 60
local within = {building = false} -- (true only inside one call: the gathering, or a craft order, of the build that holds)

local AUTOMATIC = {kit = true, upkeep = true, autopilot = true}
local PRIORITY = {care = 5, upkeep = 4, request = 3, autopilot = 2, kit = 1}
local URGENT = PRIORITY.upkeep -- (this and above interrupt a lower craft that runs)

-- {by, tick} while automatic crafting is stopped, else nil.
function M.held(rec)
  return rec.crafts and rec.crafts.held or nil
end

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

-- Whether an automatic kind may not craft this: crafting was stopped, or the batch's ingredients are set aside (for a request, or
-- for a build, `own` being true for that build's crafts).
local function refused(rec, recipe, count, by, own)
  if not AUTOMATIC[by] then return false end
  if M.held(rec) then return true end
  -- (upkeep is survival, like care: turrets are low, reservations don't hold it back)
  -- (upkeep is survival, like care: turrets are low, reservations don't hold it back)
  if by == "upkeep" then return false end
  return util.during(within, "building", within.building or own or false, spoken_for, rec, recipe, count)
end

-- The game's queue as {recipe = crafts left}: what triggers.lua counts finished crafts from.
local function counts(e)
  local out = {}
  if e.crafting_queue_size > 0 then
    for _, q in ipairs(e.crafting_queue) do out[q.recipe] = (out[q.recipe] or 0) + q.count end
  end
  return out
end

local function credit(rec)
  triggers.update(rec, counts(rec.entity))
end

local function new_id()
  storage.craft_order = (storage.craft_order or 0) + 1
  return storage.craft_order
end

-- A queue with no order behind it (a save from before): one request, told at its end if it would have been.
local function settle(rec)
  if rec.entity.crafting_queue_size == 0 then
    if rec.crafts then rec.crafts.now = nil end
  elseif not (rec.crafts and rec.crafts.now) then
    local quiet = not (rec.crafting and not rec.crafting_quiet)
    rec.crafts = rec.crafts or {}
    rec.crafts.now = {id = new_id(), by = "request", quiet = quiet or nil}
    if not quiet then rec.crafts.tell = true end
    rec.crafting_quiet = nil
  end
end

local function sync(rec)
  local c, any = rec.crafts, false
  if c and c.now and c.now.by ~= "autopilot" and rec.entity.crafting_queue_size > 0 then any = true end
  for _, o in ipairs(c and c.list or {}) do
    if o.by == "request" then any = true end
  end
  rec.crafting = any
end

-- The ingredients `count` crafts of `recipe` take that sit in the gun or ammo slots go back to the pack, as far as the pack is
-- short: the game puts what was just made there (a gun into an empty slot), and crafts only from the pack. For a craft asked for.
function M.unslot(e, recipe, count)
  local r = handcraft.named(e, recipe)
  local main = e.get_main_inventory()
  for _, i in ipairs(r and main and r.ingredients or {}) do
    local short = i.type == "item" and i.amount * count - main.get_item_count(i.name) or 0
    for _, id in ipairs({defines.inventory.character_guns, defines.inventory.character_ammo}) do
      local slots = e.get_inventory(id)
      if short > 0 and slots then short = short - util.move_items(slots, main, i.name, nil, short) end
    end
  end
end

-- Hands `order` to the game. Returns how many crafts it took (fewer when ingredients are short, 0 when refused).
local function start(rec, order)
  if refused(rec, order.recipe, order.count, order.by, order.build) then return 0 end
  credit(rec)
  local started = rec.entity.begin_crafting{recipe = order.recipe, count = order.count, silent = true}
  credit(rec)
  -- (The whole reservation: the raw materials behind the recipe were set aside too.)
  if order.by == "request" and started > 0 and live(rec) then M.release(rec, "request") end
  return started
end

-- The ingredients of `count` crafts of `recipe` that aren't in the pack, for a sentence.
local function missing(rec, recipe, count)
  local out = {}
  for _, i in ipairs(handcraft.named(rec.entity, recipe).ingredients) do
    if i.type == "item" and rec.entity.get_item_count(i.name) < i.amount * count then out[#out + 1] = i.name end
  end
  return #out > 0 and table.concat(out, ", ") or "ingredients"
end

-- `left` crafts of a request's order will never be made: kept for whoever ordered it (M.shortfall, or the next `crafting_done`),
-- so that no order that is gone is taken for one that is made. (An automatic order is just dropped: it is decided anew.)
local function fell_short(rec, order, recipe, left)
  if order.by ~= "request" or left <= 0 then return end
  rec.crafts = rec.crafts or {}
  rec.crafts.short = rec.crafts.short or {}
  rec.crafts.short[order.id] = {recipe = recipe, count = left, quiet = order.quiet, short_of = missing(rec, recipe, left), tick = game.tick}
end

-- What order `id` didn't make, {recipe, count, short_of}, taken once; nil when it made all.
function M.shortfall(rec, id)
  local c = rec.crafts
  local s = c and c.short and c.short[id]
  if s then
    c.short[id] = nil
    if not next(c.short) then c.short = nil end
    tidy(rec)
  end
  return s
end

-- The shortfalls of orders somebody is told about at their end, as a `note`; the old ones nobody read are let go.
local function told_short(rec)
  local c, out = rec.crafts, {}
  local ids = sorted.keys(c and c.short or {})
  for _, id in ipairs(ids) do
    local s = c.short[id]
    if not s.quiet then
      out[#out + 1] = s.count .. " " .. s.recipe .. " (short of " .. s.short_of .. ")"
      c.short[id] = nil
    end
  end
  if c and c.short and not next(c.short) then c.short = nil end
  return out[1] and ("Not made: " .. table.concat(out, ", ") .. ".") or nil
end

-- Starts the next order when the game's queue is empty. One that can't make anything any more ends here.
local function advance(rec)
  settle(rec)
  local c = rec.crafts
  while c and c.list and #c.list > 0 and rec.entity.crafting_queue_size == 0 do
    local best = 1
    for i = 2, #c.list do
      if PRIORITY[c.list[i].by] > PRIORITY[c.list[best].by] then best = i end
    end
    local order = table.remove(c.list, best)
    local started = start(rec, order)
    -- (One that waited: whoever ordered it was told it was queued.)
    if order.waited then fell_short(rec, order, order.recipe, order.count - started) end
    -- (Releasing a reservation may have dropped the empty table.)
    if started > 0 then
      rec.crafts = rec.crafts or {}
      rec.crafts.now = {id = order.id, by = order.by, quiet = order.quiet, count = started, build = order.build}
    end
    c = rec.crafts
  end
end

-- Cancelling gives the ingredients back, and with no room the game spills them on the ground (probed): {[item] = n} that the
-- queue would give back (what every entry still needs, less what its intermediate entries have still to make). Worked out
-- here: the API only says it by cancelling.
local function owed(e)
  local out = {}
  if e.crafting_queue_size == 0 then return out end
  for _, q in ipairs(e.crafting_queue) do
    local recipe = prototypes.recipe[q.recipe]
    for _, i in ipairs(recipe.ingredients) do
      if i.type == "item" then out[i.name] = (out[i.name] or 0) + i.amount * q.count end
    end
    if q.prerequisite then
      for _, p in ipairs(recipe.products) do
        if p.type == "item" and out[p.name] then out[p.name] = out[p.name] - handcraft.makes(recipe, p.name) * q.count end
      end
    end
  end
  for name, n in pairs(out) do
    out[name] = n > 0 and math.ceil(n) or nil
  end
  return out
end

local function room(e)
  local main = e.get_main_inventory()
  local empty = main.count_empty_stacks()
  local slots = 0
  for name, n in pairs(owed(e)) do
    local size = prototypes.item[name].stack_size
    local partial = math.max(0, main.get_insertable_count(name) - empty * size)
    slots = slots + math.ceil(math.max(0, n - partial) / size)
  end
  return slots <= empty
end

-- Whether an order `by` would interrupt what runs now.
local function preempts(rec, by)
  settle(rec)
  local e = rec.entity
  local now = rec.crafts and rec.crafts.now
  return e.crafting_queue_size > 0 and PRIORITY[by] >= URGENT and PRIORITY[by] > PRIORITY[now.by] and room(e)
end

-- How many crafts of `recipe` an order `by` could start now, up to `want`: what is held, and for an urgent one also what
-- the running craft would give back. (get_craftable_count only answers for what is held now; cancelling first to ask it
-- would throw away the running craft's progress when the answer is none.)
function M.available(rec, recipe, by, want)
  local e = rec.entity
  if not handcraft.can(e, recipe) then return 0 end
  recipe = handcraft.named(e, recipe).name
  local n = handcraft.count(e, recipe)
  want = want or 1
  if n >= want or not preempts(rec, by) then return n end
  local back = owed(e)
  local function makeable(times)
    local avail, list = {}, {}
    for name, k in pairs(back) do avail[name] = e.get_item_count(name) + k end
    for _, i in ipairs(prototypes.recipe[recipe].ingredients) do
      if i.type == "item" then list[#list + 1] = {i.name, i.amount * times} end
    end
    return next(handcraft.expand(e, list, {avail = avail}).raw) == nil
  end
  local low, high = n, want
  while low < high do
    local mid = math.ceil((low + high) / 2)
    if makeable(mid) then low = mid else high = mid - 1 end
  end
  return low
end

-- Empties the game's queue (the waiting orders stay). Returns how many entries were cancelled.
local function cancel_entries(rec, index)
  local e = rec.entity
  local cancelled = 0
  -- (No body: its queue went with it, and nothing of it counts as crafted.)
  if not (e and e.valid) then rec.queued = nil return 0 end
  credit(rec) -- (crafts finished so far count; the cancelled ones must not)
  if index then
    if e.crafting_queue_size > 0 and e.crafting_queue[index] then
      e.cancel_crafting{index = index, count = e.crafting_queue[index].count}
      cancelled = 1
    end
  else
    for _ = 1, 500 do
      local before = e.crafting_queue_size
      if before == 0 then break end
      e.cancel_crafting{index = before, count = e.crafting_queue[before].count}
      if e.crafting_queue_size >= before then break end
      cancelled = cancelled + 1
    end
  end
  triggers.reset(rec, counts(e))
  return cancelled
end

-- Takes what runs off the game's queue, back to the front of the waiting ones with what is left of it.
local function interrupt(rec)
  local e, c = rec.entity, rec.crafts
  local left = {}
  for _, q in ipairs(e.crafting_queue) do
    if not q.prerequisite then left[#left + 1] = {recipe = q.recipe, count = q.count} end
  end
  local now = c.now
  cancel_entries(rec)
  c.list = c.list or {}
  for i, o in ipairs(left) do
    table.insert(c.list, i, {id = i == 1 and now.id or new_id(), recipe = o.recipe, count = o.count, by = now.by, quiet = now.quiet, build = now.build, waited = true})
  end
  c.now = nil
end

-- Asks for `count` crafts of `recipe`. `by`: care > upkeep > request > autopilot > kit. `quiet`: its end doesn't wake the AI.
-- Returns the order's id and how many crafts were started or queued (nil, 0 when refused). The same recipe and `by` still
-- waiting is one order, topped up.
function M.order(rec, args)
  local e, recipe, count, by = rec.entity, args.recipe, args.count or 1, args.by
  if count <= 0 or not handcraft.can(e, recipe) then return nil, 0 end
  recipe = handcraft.named(e, recipe).name
  if refused(rec, recipe, count, by) then return nil, 0 end
  advance(rec)
  if preempts(rec, by) and M.available(rec, recipe, by, 1) > 0 then interrupt(rec) end
  rec.crafts = rec.crafts or {}
  local c = rec.crafts
  c.list = c.list or {}
  local order
  for _, o in ipairs(c.list) do
    if o.recipe == recipe and o.by == by then order = o break end
  end
  if order then
    order.count = order.count + count
    order.quiet = order.quiet and args.quiet or nil
    order.build = order.build or within.building or nil
  else
    order = {id = new_id(), recipe = recipe, count = count, by = by, quiet = args.quiet or nil, build = within.building or nil}
    c.list[#c.list + 1] = order
  end
  local id, quiet = order.id, order.quiet
  advance(rec)
  c = rec.crafts
  local started = 0
  if c and c.now and c.now.id == id then
    started = c.now.count
  elseif M.waiting(rec, id) then
    started = count
    order.waited = true
  end
  if started > 0 and not quiet then
    rec.crafts = rec.crafts or {}
    rec.crafts.tell = true
  end
  sync(rec)
  tidy(rec)
  if started == 0 then return nil, 0 end
  return id, started
end

-- When the game's queue last advanced (`rec.craft_mark`): one that stands (no room, no speed) does not.
local function watch(rec)
  local e = rec.entity
  local size = e.crafting_queue_size
  if size == 0 then rec.craft_mark = nil return end
  local progress, m = e.crafting_queue_progress, rec.craft_mark
  if not m or m.size ~= size or m.progress ~= progress then rec.craft_mark = {size = size, progress = progress, tick = game.tick} end
end

-- Whether the queue advanced in the last ten seconds.
function M.moving(rec)
  local m = rec.craft_mark
  return m ~= nil and game.tick - m.tick < 600
end

-- How long a job waits on a craft that stands still: as long as a step of `steps` may take.
M.PATIENCE = 3 * 60 * 60

-- THE question of a job that waits on its own craft (`item`; nil: whatever is queued): true while something of it is on the way. A queue
-- that stands for M.PATIENCE fails the job, saying why.
function M.awaits(rec, job, item)
  if not (item and M.pending(rec, item) or not item and M.busy(rec)) then return false end
  if M.moving(rec) then job.craft_stall = nil return true end
  local stall = job.craft_stall
  -- (`since` is empty after a job was set aside: the wait starts over.)
  if not (stall and stall.since and stall.item == (item or "")) then stall = {item = item or "", since = game.tick} job.craft_stall = stall end
  if game.tick - stall.since > M.PATIENCE then
    util.fail("Gave up waiting for the " .. (item or "parts") .. " to be crafted: " .. M.stands(rec))
  end
  return true
end

-- Why the queue stands: no room for what it makes, else unknown.
function M.stands(rec)
  local e = rec.entity
  local head = e.crafting_queue_size > 0 and e.crafting_queue[1]
  for _, p in ipairs(head and prototypes.recipe[head.recipe].products or {}) do
    if p.type == "item" and not e.get_main_inventory().can_insert{name = p.name} then
      return "crafting stands still: no room in my inventory for " .. p.name
    end
  end
  return "crafting stands still"
end

-- "waiting for 2 assembling-machine-1 being crafted, about 40 s left", for a job that waits on `item`.
function M.wait_text(rec, item)
  local e = rec.entity
  local seconds = 0
  for i, q in ipairs(e.crafting_queue_size > 0 and e.crafting_queue or {}) do
    seconds = seconds + prototypes.recipe[q.recipe].energy * math.max(q.count - (i == 1 and e.crafting_queue_progress or 0), 0)
  end
  for _, o in ipairs(rec.crafts and rec.crafts.list or {}) do seconds = seconds + prototypes.recipe[o.recipe].energy * o.count end
  return "waiting for " .. math.ceil(M.queued(rec, item)) .. " " .. item .. " being crafted, " ..
    (M.moving(rec) and (handcraft.about(seconds / math.max(handcraft.speed(e), 0.001)) .. " left") or M.stands(rec))
end

-- Of order `id` for `recipe`: how many crafts are left and, when it is the one running, the seconds they take (nil, nil when
-- it is gone).
function M.left(rec, id, recipe)
  local c = rec.crafts
  if not c then return nil end
  if c.now and c.now.id == id and rec.entity.crafting_queue_size > 0 then
    local e = rec.entity
    local n, seconds = 0, 0
    for i, q in ipairs(e.crafting_queue) do
      local energy = prototypes.recipe[q.recipe].energy
      seconds = seconds + energy * (q.count - (i == 1 and e.crafting_queue_progress or 0))
      if q.recipe == recipe and not q.prerequisite then n = n + q.count end
    end
    return n, seconds / math.max(handcraft.speed(e), 0.001)
  end
  for _, o in ipairs(c.list or {}) do
    if o.id == id then return o.count end
  end
end

-- Once a tick (jobs.tick): credits finished crafts, starts the next order, says when the told ones are done.
function M.tick(rec)
  local e = rec.entity
  if not (rec.queued or rec.crafting or rec.crafts or e.crafting_queue_size > 0) then return end
  if rec.queued or e.crafting_queue_size > 0 then credit(rec) end
  advance(rec)
  watch(rec)
  let_go(rec)
  sync(rec)
  local c = rec.crafts
  for id, s in pairs(c and c.short or {}) do
    if game.tick - s.tick > TTL then M.shortfall(rec, id) end
  end
  if c and c.tell then
    local loud = c.now and not c.now.quiet
    for _, o in ipairs(c.list or {}) do loud = loud or not o.quiet end
    if not loud then
      c.tell = nil
      util.emit(rec.id, "crafting_done", {inventory = util.contents(e.get_main_inventory()), unlocked = rec.unlocked, note = told_short(rec)})
      rec.unlocked = nil
    end
  end
  tidy(rec)
end

-- Whether anything runs or waits.
function M.busy(rec)
  return rec.entity.crafting_queue_size > 0 or (rec.crafts and rec.crafts.list and #rec.crafts.list > 0) or false
end

-- Whether an order `by` would interrupt the craft that runs: who has such an order needn't wait for the hands to be free.
M.preempts = preempts

-- Entries running and orders waiting.
function M.size(rec)
  return rec.entity.crafting_queue_size + #(rec.crafts and rec.crafts.list or {})
end

-- Whether order `id` still runs or waits.
function M.waiting(rec, id)
  local c = rec.crafts
  if not c then return false end
  if c.now and c.now.id == id and rec.entity.crafting_queue_size > 0 then return true end
  for _, o in ipairs(c.list or {}) do
    if o.id == id then return true end
  end
  return false
end

-- How many of `item` are coming.
function M.queued(rec, item)
  local n = 0
  local function add(recipe, count)
    local proto = prototypes.recipe[recipe]
    if proto then n = n + count * handcraft.makes(proto, item) end
  end
  for recipe, count in pairs(counts(rec.entity)) do add(recipe, count) end
  for _, o in ipairs(rec.crafts and rec.crafts.list or {}) do add(o.recipe, o.count) end
  return n
end

-- Whether `item` is in the game's queue now.
function M.running(rec, item)
  for recipe in pairs(counts(rec.entity)) do
    local proto = prototypes.recipe[recipe]
    if proto and handcraft.makes(proto, item) > 0 then return true end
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

-- Whether `item` is on its way.
function M.pending(rec, item)
  return M.queued(rec, item) > 0
end

-- The one "the engineer is idle" test: no job, order in hand, vehicle or crafting.
function M.free_hands(rec)
  return not (rec.job or rec.starter or rec.held_order or rec.entity.vehicle or M.busy(rec))
end

-- Cancels queue entry `index` of the game's queue, or everything for "all", the waiting orders too. Returns how many entries
-- and orders were cancelled. With no room the ingredients spill on the ground.
function M.cancel(rec, index)
  local c = rec.crafts
  if index == "all" and c then
    local now = c.now
    if now and rec.entity and rec.entity.valid and rec.entity.crafting_queue_size > 0 then
      for _, q in ipairs(rec.entity.crafting_queue) do
        if not q.prerequisite then fell_short(rec, now, q.recipe, q.count) end
      end
    end
    for _, o in ipairs(c.list or {}) do fell_short(rec, o, o.recipe, o.count) end
  end
  local cancelled = cancel_entries(rec, index ~= "all" and index or nil)
  c = rec.crafts
  if index == "all" and c then
    cancelled = cancelled + #(c.list or {})
    c.list, c.now = nil, nil
  end
  sync(rec)
  tidy(rec)
  return cancelled
end

-- After a change of mods: the orders for a recipe that is gone are dropped (the game emptied its own queue of them), the owner told once,
-- and what was set aside of things that are gone.
function M.forget_missing()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local c, dropped = rec.crafts, {}
    for i = #(c and c.list or {}), 1, -1 do
      if not prototypes.recipe[c.list[i].recipe] then
        if c.list[i].by == "request" then table.insert(dropped, 1, c.list[i].count .. " " .. c.list[i].recipe) end
        table.remove(c.list, i)
      end
    end
    if c then
      for item in pairs(c.build and c.build.items or {}) do
        if gone.is(item) then c.build = nil break end
      end
      for _, r in pairs(c.reserved or {}) do gone.drop_keys(r.items) end
      sync(rec)
      tidy(rec)
    end
    gone.drop_keys(rec.queued)
    if dropped[1] then
      gui.log(id, rec.name or "Engineer", "I can't craft " .. table.concat(dropped, ", ") .. " any more: the mod that made it possible was removed or changed.")
    end
  end
end

-- `stop crafting`: the queue emptied and automatic crafting held until resume. Returns how many entries were cancelled.
function M.stop(rec, by)
  local cancelled = M.cancel(rec, "all")
  rec.crafts = rec.crafts or {}
  rec.crafts.reserved, rec.crafts.build, rec.crafts.tell = nil, nil, nil -- (stopped: what was set aside for the request is let go)
  rec.crafts.held = {by = by or "request", tick = game.tick}
  return cancelled
end

-- A new owner request or the autopilot switched on: automatic crafting may go on.
function M.resume(rec)
  if not rec.crafts then return end
  rec.crafts.held = nil
  tidy(rec)
end

-- The character is gone (death, a new body, a platform trip): its queue went with it, the waiting orders go too.
function M.reset(rec)
  if rec.crafts then
    rec.crafts.list, rec.crafts.now, rec.crafts.tell, rec.crafts.build, rec.crafts.short = nil, nil, nil, nil, nil
    tidy(rec)
  end
  rec.crafting, rec.queued = false, nil
end

return M
