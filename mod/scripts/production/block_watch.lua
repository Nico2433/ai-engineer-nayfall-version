-- What a block's machines make and take (block_build.lua measures it), and the watch over a done block that stands in for
-- hand-fed machines.
local rates = require("scripts.core.rates")
local sorted = require("scripts.core.sorted")
local frame = require("scripts.core.frame")
local parts = require("scripts.knowledge.parts")
local gui = require("scripts.ui.gui")
local words = require("scripts.words.init")

local W = {}

local BACKED_UP = 3 -- items on a lane of a branch's last tile (it holds 4) that say more arrives than is taken
W.GOOD = 0.9 -- of the planned rate, measured, that isn't called short
-- A block that stands in for hand-fed machines is looked at every EVERY ticks. Under DRY of its measured rate for
-- WATCHED_FOR it gives the item back; at GOOD of it again for as long, it takes over again. Under GOOD for that long with a
-- branch unfilled it only says so: half a line's supply gone leaves a block above DRY for ever.
W.EVERY = 7200
local WATCHED_FOR, DRY = 36000, 0.5

-- What comes into the block, each way in: a tap's branch where it leaves the line, then a wing's belt where it meets the
-- parts belt. {{item, at (the belt tile read), pos (the place said), wing}}.
local function ways_in(b)
  -- (The splitters' steps, in the branches' order: what each replaced is the bus line's own belt.)
  local taps, out = {}, {}
  for _, step in ipairs(b.site.taps.steps or {}) do
    if step.priority then taps[#taps + 1] = step.old end
  end
  for k, branch in ipairs(b.site.taps.branches) do
    out[#out + 1] = {item = b.block.branches[k].item, at = branch.at, pos = (taps[k] or branch).position or branch.at}
  end
  for _, w in ipairs(b.block.wings or {}) do
    local p = frame.at(b.site.m, b.site.o, w.x + 0.5, w.y + 0.5)
    out[#out + 1] = {item = w.item, at = p, pos = p, wing = true}
  end
  return out
end

-- The block's machines: what of its product they have made and what they have used of each item that comes in (b.takes of the
-- bus, b.makes of its wings); by item, whether a way in of it stands unfilled now (dry[item] = where); and which wings'
-- belts hold their item. A full one means the item arrives and something else holds the block; what the machines use
-- can't say that, since a block that stops for one item stops using the others.
function W.look(b, rec)
  local made, used, dry, carried = 0, {}, {}, {}
  for _, t in ipairs(b.todo) do
    local r = t.recipe and prototypes.recipe[t.recipe]
    local m = r and parts.on_spot(rec.entity.surface, rec.entity.force, t.name, t.position, t.dir)
    if m then
      if t.recipe == b.product_recipe then
        made = made + m.products_finished * rates.yield(r, b.goal)
      end
      for _, i in ipairs(r.ingredients) do
        if b.takes[i.name] or b.makes and b.makes[i.name] then
          local bonus = rates.standing_bonus(m, m.force.recipes[t.recipe])
          used[i.name] = (used[i.name] or 0) + m.products_finished / (1 + bonus) * i.amount
        end
      end
    end
  end
  for _, way in ipairs(ways_in(b)) do
    local belt = rec.entity.surface.find_entities_filtered{type = {"transport-belt", "underground-belt"}, position = way.at}[1]
    local full = false
    for lane = 1, 2 do
      local n = belt and belt.get_transport_line(lane).get_item_count(way.item) or 0
      full = full or n >= BACKED_UP
      if way.wing and n > 0 then carried[way.item] = true end
    end
    if not full then dry[way.item] = way.pos end
  end
  return made, used, dry, carried
end

-- The dry items to name: the bus's first, since one of them dry explains a dry wing; else the wings'. And whether they are
-- wings'.
function W.half(b, dry)
  local bus, wing = {}, {}
  for _, item in ipairs(sorted.keys(dry)) do
    local list = b.takes[item] and bus or wing
    list[#list + 1] = item
  end
  if bus[1] then return bus, false end
  return wing, true
end

-- Whether the block's product has nowhere to go: each of its output chests is full (a fast block has several).
function W.chest_full(b, e)
  local any = false
  for _, t in ipairs(b.todo) do
    local chest = t.name == b.names.chest and parts.on_spot(e.surface, e.force, t.name, t.position, t.dir)
    if chest then
      if chest.get_inventory(defines.inventory.chest).can_insert{name = b.goal, count = 1} then return false end
      any = true
    end
  end
  return any
end

-- The watch over a done block from now on, against `per_s` of its product. One that stands in for hand-fed machines gives the item
-- back when it runs short; any other (`alone`) only says it.
function W.start(b, per_s, standing_in)
  b.watch = {measured = per_s, next = game.tick + W.EVERY, alone = not standing_in or nil}
end

-- One look at a done block: what it made since the last one.
function W.watch(b, goal_of, released, measured)
  local w = b.watch
  -- (A block with no plan of its own has nothing to judge.)
  if not (b.block and b.todo and b.site) then b.watch = false return end
  -- (Done before every block was watched: from here, against what it was planned to give.)
  if not w then return W.start(b, b.block.rate, false) end
  w.next = game.tick + W.EVERY
  local rec, goal = storage.engineers[b.engineer], goal_of(b)
  if not (goal and goal.status == "COMPLETE" and rec and rec.entity and rec.entity.valid
      and rec.entity.surface.index == b.bus.surface) then
    w.tick, w.low, w.slow, w.ok = nil, nil, nil, nil
    return
  end
  local made, used, dry = W.look(b, rec)
  local last, before, had = w.tick, w.made, w.used
  w.tick, w.made, w.used = game.tick, made, used
  if not last then return end
  local per_s = (made - before) * 60 / (game.tick - last)
  local full = W.chest_full(b, rec.entity)
  local short, wing = W.half(b, dry)
  -- (Between the two thresholds neither `low` nor `ok` runs.)
  w.low = not full and per_s < DRY * w.measured and (w.low or last) or nil
  w.slow = not full and short[1] and per_s < W.GOOD * w.measured and (w.slow or last) or nil
  w.ok = (full or per_s >= W.GOOD * w.measured) and (w.ok or last) or nil
  local stopped = (w.alone or not w.given) and w.low and game.tick - w.low >= WATCHED_FOR
  if stopped or w.slow and game.tick - w.slow >= WATCHED_FOR then
    local gives_back = stopped and not w.alone
    if stopped then w.given = true else w.short = true end
    if gives_back then released(rec, goal.id) end
    local lines = {}
    for k, item in ipairs(short) do
      lines[k] = {item = item, x = dry[item].x, y = dry[item].y, surface = rec.entity.surface.name}
    end
    local why = short[1] and {code = "bus_starves", lines = lines} or {code = "block_stands_still"}
    local item = wing and short[1]
    if item and had then
      why = {code = "wing_short", item = item, gives = ((used[item] or 0) - (had[item] or 0)) * 60 / (game.tick - last),
        needs = b.makes[item], x = dry[item].x, y = dry[item].y, surface = rec.entity.surface.name}
    end
    goal.hung.short = why
    if type(w.told) ~= "table" then w.told = {} end -- (an earlier build kept the last one alone)
    -- (One said as short, then given back, is said again: that changes what the engineer does.)
    local told = words.say(why)
    -- (Its figures change from one look to the next: a wing is told once by its item.)
    local key = (why.code == "wing_short" and why.item or told) .. (gives_back and " again" or "")
    if not w.told[key] then
      w.told[key] = true
      gui.note(rec.id, string.format("The %s block on the bus gives %.2f/s of %.2f/s: %s.%s",
        b.goal, per_s, w.measured, told, gives_back and " I feed my own machines again." or ""))
    end
  elseif (w.given or w.short) and w.ok and game.tick - w.ok >= WATCHED_FOR then
    local given = w.given
    w.given, w.short = nil, nil
    -- (What the block said when it was done still holds.)
    goal.hung.short = b.short
    if given and not w.alone then measured(rec, goal) end
  end
end

return W
