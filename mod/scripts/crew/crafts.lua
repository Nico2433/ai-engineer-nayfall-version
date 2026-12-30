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
-- What it wears and a craft takes comes off as the order goes into the game's queue and is settled as it leaves it
-- (crew/gear_swap.lua); keep-busy's own crafts never take it.
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local spoken = require("scripts.crew.crafts_spoken")
local gear = require("scripts.crew.gear_swap")
local triggers = require("scripts.crew.triggers")
local gone = require("scripts.core.gone")
local sorted = require("scripts.core.sorted")
local gui = require("scripts.ui.gui")
local M = {}
local AUTOMATIC = {kit = true, upkeep = true, autopilot = true}
local PRIORITY = {storm = 5, care = 5, upkeep = 4, request = 3, autopilot = 2, kit = 1}
local URGENT = PRIORITY.upkeep -- (this and above interrupt a lower craft that runs)

-- The kinds that give way to an order that would else be refused. Never upkeep or care.
local GIVES_WAY = {kit = true, autopilot = true}

-- The kinds that leave alone what a player's or the model's orders still need (a build order's crafts among them), queued or running. Not upkeep (turret rounds, repair
-- packs, the gun's own with enemies near): that is the fight's, and held back it would leave turrets dry in a raid for some gears. Nor storm:
-- the rod that keeps lightning off it.
local AFTER_ORDERS = {kit = true, care = true, autopilot = true}

-- {by, tick} while automatic crafting is stopped, else nil.
function M.held(rec)
  return rec.crafts and rec.crafts.held or nil
end

-- (What is spoken for: reservations, a build's hold, what an order has on the way, what a trip is after. crafts_spoken.lua.)
local within, tidy, live, let_go, on_the_way, spoken_for = spoken.within, spoken.tidy, spoken.live, spoken.let_go, spoken.on_the_way, spoken.spoken_for
M.reserve, M.release, M.free, M.asked, M.for_builds = spoken.reserve, spoken.release, spoken.free, spoken.asked, spoken.for_builds
M.waiting_uses, M.ordered_away = spoken.waiting_uses, spoken.ordered_away
M.took, M.trip, M.spare, M.spoken_for, M.gun_short, M.feeds = spoken.took, spoken.trip, spoken.spare, spoken.spoken_for, spoken.gun_short, spoken.feeds
M.on_the_way = on_the_way
local TTL = 3 * 60 * 60 -- (a shortfall nobody read is let go after this)

-- Whether an automatic kind may not craft this: crafting was stopped, or the batch's ingredients are set aside (for a request, or
-- for a build, `own` being true for that build's crafts).
-- `mine`: the order's own job crafts it (at keep-busy's rank).
local function refused(rec, recipe, count, by, own, mine)
  if AFTER_ORDERS[by] and spoken.ordered_away(rec, recipe, count) then return true end
  if not AUTOMATIC[by] then return false end
  if M.held(rec) or GIVES_WAY[by] and not mine and rec.crafts and rec.crafts.yielded then return true end
  -- (upkeep is survival, like care: turrets are low, reservations don't hold it back)
  -- (upkeep is survival, like care: turrets are low, reservations don't hold it back)
  if by == "upkeep" then return false end
  return util.during(within, "building", within.building or own or false, spoken_for, rec, recipe, count, by == "kit" and by or nil)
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

-- The ingredients `count` crafts of `recipe` take that sit in the ammo slots go back to the pack, as far as the pack is
-- short: the game puts what was just made into an empty slot, and crafts only from the pack. For a craft asked for. (A gun in
-- its slot is something it wears: crew/gear_swap.lua says whether it comes off.)
function M.unslot(e, recipe, count)
  local r = handcraft.named(e, recipe)
  local main = e.get_main_inventory()
  local slots = e.get_inventory(defines.inventory.character_ammo)
  for _, i in ipairs(r and main and slots and r.ingredients or {}) do
    local short = i.type == "item" and i.amount * count - main.get_item_count(i.name) or 0
    if short > 0 then util.move_items(slots, main, i.name, nil, short) end
  end
end

-- Hands `order` to the game. Returns how many crafts it took (fewer when ingredients are short, 0 when refused).
local function start(rec, order)
  if refused(rec, order.recipe, order.count, order.by, order.build, order.mine) then return 0 end
  if order.by ~= "autopilot" then gear.take(rec, order) end
  credit(rec)
  local started = rec.entity.begin_crafting{recipe = order.recipe, count = order.count, silent = true}
  credit(rec)
  if started == 0 then gear.finish(rec) end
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
  return out
end

-- `left` crafts of a request's order will never be made: kept for whoever ordered it (M.shortfall, or the next `crafting_done`),
-- so that no order that is gone is taken for one that is made. (An automatic order is just dropped: it is decided anew.)
local function fell_short(rec, order, recipe, left, why)
  if order.by ~= "request" or left <= 0 then return end
  rec.crafts = rec.crafts or {}
  rec.crafts.short = rec.crafts.short or {}
  rec.crafts.short[order.id] = {recipe = recipe, count = left, quiet = order.quiet, why = why or {code = "short_of", items = missing(rec, recipe, left)},
    tick = game.tick}
end

-- What order `id` didn't make, {recipe, count, why}, taken once; nil when it made all.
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
      out[#out + 1] = s.count .. " " .. s.recipe .. " (" .. words.say(s.why) .. ")"
      c.short[id] = nil
    end
  end
  if c and c.short and not next(c.short) then c.short = nil end
  return out[1] and ("Not made: " .. table.concat(out, ", ") .. ".") or nil
end

-- Whether the order a craft gave way to is still at its work: an item of a give or insert on the way, or a job that builds with it.
local function still_wanted(rec)
  local job = rec.job
  return next(on_the_way(rec, true)) ~= nil or job ~= nil and (job.kind == "place" or job.kind == "ghosts") and not job.auto
end

-- What gave way goes back in the queue once that order is through with its hands.
local function come_back(rec)
  local c = rec.crafts
  local y = c and c.yielded
  if not y or game.tick <= y.tick or still_wanted(rec) then return end
  c.list = c.list or {}
  local at = 1
  for _, o in ipairs(y.list) do
    -- (What the player made or brought meanwhile isn't made again.)
    local came = o.had and math.max(0, rec.entity.get_item_count(o.item) - o.had) or 0
    if came > 0 then o.count = o.count - math.floor(came / handcraft.makes(prototypes.recipe[o.recipe], o.item)) end
    o.had = nil
    if o.count > 0 then
      table.insert(c.list, at, o)
      at = at + 1
    end
  end
  c.yielded = nil
end

-- Starts the next order when the game's queue is empty. One that can't make anything any more ends here.
local function advance(rec)
  if rec.entity.crafting_queue_size == 0 then gear.finish(rec) end
  settle(rec)
  come_back(rec)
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
    -- (A build's craft that didn't come, whole or in part: its makings stay held until the build has asked again. Let go as for one
    -- that came, the kit had them first, and the build found itself short of what had been in the pack.)
    if order.build and started < order.count and rec.crafts and rec.crafts.build then rec.crafts.build.done = nil end
    -- (Releasing a reservation may have dropped the empty table.)
    if started > 0 then
      rec.crafts = rec.crafts or {}
      rec.crafts.now = {id = order.id, item = order.item, by = order.by, quiet = order.quiet, count = started, build = order.build, mine = order.mine,
        worn = order.worn}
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

-- Whether `times` crafts of `recipe` can be made with `back` held too.
local function makeable(e, recipe, times, back)
  local avail, list = {}, {}
  for name, k in pairs(back) do avail[name] = e.get_item_count(name) + k end
  for _, i in ipairs(prototypes.recipe[recipe].ingredients) do
    if i.type == "item" then list[#list + 1] = {i.name, i.amount * times} end
  end
  return next(handcraft.expand(e, list, {avail = avail}).raw) == nil
end

-- How many crafts of `recipe` an order `by` could start now, up to `want`: what is held, and for an urgent one also what
-- the running craft would give back. (get_craftable_count only answers for what is held now; cancelling first to ask it
-- would throw away the running craft's progress when the answer is none.)
function M.available(rec, recipe, by, want)
  local e = rec.entity
  -- (What the queue would refuse isn't to be had: a job that was told otherwise would ask for it every tick and wait for ever.)
  if AUTOMATIC[by] and M.held(rec) or not handcraft.can(e, recipe) then return 0 end
  recipe = handcraft.named(e, recipe).name
  local n = handcraft.count(e, recipe)
  want = want or 1
  if n < want and by ~= "autopilot" then
    local worn = gear.ask(rec, recipe, want)
    if worn then n = math.max(n, worn.n) end
  end
  if AFTER_ORDERS[by] then
    while n > 0 and spoken.ordered_away(rec, recipe, n) do n = math.floor(n / 2) end
    -- (What an order's running craft would hand back, it needs again.)
    if rec.crafts and rec.crafts.now and rec.crafts.now.by == "request" then return n end
  end
  if n >= want or not preempts(rec, by) then return n end
  local back = owed(e)
  local low, high = n, want
  while low < high do
    local mid = math.ceil((low + high) / 2)
    if makeable(e, recipe, mid, back) then low = mid else high = mid - 1 end
  end
  return low
end

-- Empties the game's queue (the waiting orders stay). Returns how many entries were cancelled.
local function cancel_entries(rec, index)
  local e = rec.entity
  local cancelled = 0
  -- (No body: its queue went with it, and nothing of it counts as crafted.)
  if not (e and e.valid) then rec.queued, rec.swap = nil, nil return 0 end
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
  if e.crafting_queue_size == 0 then gear.finish(rec) end
  return cancelled
end

-- The item an order is for: what was asked for by name, else what the recipe is for (handcraft.product).
local function ordered(recipe, asked)
  local proto = prototypes.recipe[recipe]
  if prototypes.item[asked] and handcraft.makes(proto, asked) > 0 then return asked end
  local name = handcraft.product(proto)
  return name and prototypes.item[name] and name or nil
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
    table.insert(c.list, i, {id = i == 1 and now.id or new_id(), item = i == 1 and now.item or ordered(o.recipe, o.recipe), recipe = o.recipe, count = o.count, by = now.by, quiet = now.quiet, build = now.build, mine = now.mine, worn = now.worn, waited = true})
  end
  c.now = nil
end

-- THE way a player's or the AI's order gets what a craft of the kit or of keep-busy holds: asked by whoever plans an order that can't be
-- had from what is held. `can(back)`: whether it can with `back` ({[item] = n}) held too; only then that craft gives way (and the caller
-- plans again, once). It waits aside, no other automatic craft starting, until the order's own crafts are made.
function M.give_way(rec, can)
  settle(rec)
  local e, c = rec.entity, rec.crafts
  local now = c and c.now
  if not (now and GIVES_WAY[now.by] and not now.mine and e.crafting_queue_size > 0 and room(e) and can(owed(e))) then return false end
  local before = #(c.list or {})
  interrupt(rec)
  local aside = c.yielded and c.yielded.list or {}
  for _ = 1, #c.list - before do
    local o = table.remove(c.list, 1)
    if o.item then o.had = e.get_item_count(o.item) end
    aside[#aside + 1] = o
  end
  c.yielded = {tick = game.tick, list = aside}
  sync(rec)
  return true
end

-- M.give_way for an order that is just a hand-craft: `times` of `recipe`.
function M.give_way_for(rec, recipe, times)
  local e = rec.entity
  if not handcraft.can(e, recipe) then return false end
  recipe = handcraft.named(e, recipe).name
  if handcraft.count(e, recipe) >= times then return false end
  return M.give_way(rec, function(back) return makeable(e, recipe, times, back) end)
end

-- Asks for `count` crafts of `recipe`. `by`: care > upkeep > request > autopilot > kit. `quiet`: its end doesn't wake the AI.
-- Returns the order's id and how many crafts were started or queued (nil, 0 when refused). The same recipe and `by` still
-- waiting is one order, topped up.
function M.order(rec, args)
  local e, recipe, count, by = rec.entity, args.recipe, args.count or 1, args.by
  if count <= 0 or not handcraft.can(e, recipe) then return nil, 0 end
  recipe = handcraft.named(e, recipe).name
  local mine = by == "autopilot" and rec.job ~= nil and not rec.job.auto or nil
  if refused(rec, recipe, count, by, nil, mine) then return nil, 0 end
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
    order.worn = args.worn
  else
    order = {id = new_id(), recipe = recipe, item = ordered(recipe, args.recipe), count = count, by = by, quiet = args.quiet or nil, build = within.building or nil, mine = mine, worn = args.worn}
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
-- Seconds of hand work queued: what is in the game's queue and the orders waiting for it.
function M.hand_seconds(rec)
  local e = rec.entity
  local seconds = 0
  for i, q in ipairs(e.crafting_queue_size > 0 and e.crafting_queue or {}) do
    seconds = seconds + prototypes.recipe[q.recipe].energy * math.max(q.count - (i == 1 and e.crafting_queue_progress or 0), 0)
  end
  for _, o in ipairs(rec.crafts and rec.crafts.list or {}) do seconds = seconds + prototypes.recipe[o.recipe].energy * o.count end
  return seconds / math.max(handcraft.speed(e), 0.001)
end

function M.wait_text(rec, item)
  local seconds = M.hand_seconds(rec)
  return "waiting for " .. math.ceil(M.queued(rec, item)) .. " " .. item .. " being crafted, " ..
    (M.moving(rec) and (handcraft.about(seconds) .. " left") or M.stands(rec))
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
  if not (rec.queued or rec.crafting or rec.crafts or rec.swap or e.crafting_queue_size > 0) then return end
  -- (Without what it wears: a bad moment ends the craft and the old one goes back on.)
  if rec.swap and game.tick % 30 == 0 then
    local why = gear.bad_moment(rec)
    if why then M.abort(rec, why) end
  end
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

-- The id of the order in the game's queue, or nil.
function M.now_id(rec)
  return rec.crafts and rec.crafts.now and rec.crafts.now.id
end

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

-- How many of `item` a goal's steps and builds have queued: the orders say whose they are.
local function for_others(rec, item)
  local n, now = 0, rec.crafts and rec.crafts.now
  local function theirs(o) return o.by == "autopilot" or o.build end
  for _, o in ipairs(rec.crafts and rec.crafts.list or {}) do
    local proto = theirs(o) and prototypes.recipe[o.recipe]
    if proto then n = n + o.count * handcraft.makes(proto, item) end
  end
  -- (The game's queue holds one order at a time, `now`'s.)
  if now and theirs(now) then
    for recipe, count in pairs(counts(rec.entity)) do
      local proto = prototypes.recipe[recipe]
      if proto then n = n + count * handcraft.makes(proto, item) end
    end
  end
  return n
end

-- How many of `item` are coming to this body: what is queued, but for what is a goal's or a build's, or what a build, a step or an insert
-- or give under way is to have. (The two say the same craft twice over: the larger counts.)
function M.coming(rec, item)
  return math.max(0, M.queued(rec, item) - math.max(for_others(rec, item), spoken.claimed(rec, item)))
end

-- Whether `item` is on its way.
function M.pending(rec, item)
  return M.queued(rec, item) > 0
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
    c.list, c.now, c.yielded = nil, nil, nil
  end
  sync(rec)
  tidy(rec)
  return cancelled
end

-- The craft that runs ends for `why`: what it used comes back, and whoever asked is told. The waiting orders stay.
function M.abort(rec, why)
  local now = rec.crafts and rec.crafts.now
  if now and rec.entity.crafting_queue_size > 0 then
    for _, q in ipairs(rec.entity.crafting_queue) do
      if not q.prerequisite then
        gui.note(rec.id, "Stopped crafting " .. q.recipe .. ": " .. words.say(why) .. ".")
        fell_short(rec, now, q.recipe, q.count, why)
      end
    end
  end
  cancel_entries(rec)
  if rec.crafts then rec.crafts.now = nil end
  sync(rec)
  tidy(rec)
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
      for _, o in ipairs(c.yielded and c.yielded.list or {}) do
        if not prototypes.recipe[o.recipe] then c.yielded = nil break end
      end
      for item in pairs(c.build and c.build.items or {}) do
        if gone.is(item) then c.build = nil break end
      end
      for _, r in pairs(c.reserved or {}) do gone.drop_keys(r.items) end
      for _, items in pairs(M.trip(rec) or {}) do gone.drop_keys(items) end -- (which drops the shape an older one had)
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
    rec.crafts.list, rec.crafts.now, rec.crafts.tell, rec.crafts.build, rec.crafts.short, rec.crafts.yielded = nil, nil, nil, nil, nil, nil
    tidy(rec)
  end
  rec.crafting, rec.queued, rec.swap = false, nil, nil -- (what it had taken off went with the character)
end

return M
