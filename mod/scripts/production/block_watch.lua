-- What a block's machines make and take (block_build.lua measures it), and the watch over a done block that stands in for
-- hand-fed machines.
local rates = require("scripts.core.rates")
local sorted = require("scripts.core.sorted")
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

-- The block's machines: what of its product they have made and what they have used of each bus item (b.takes); and, by item,
-- whether its branches into the block stand unfilled now (dry[item] = the bus belt
-- tapped for it). A full one means the item arrives and something else holds the
-- block; what the machines use can't say that, since a block that stops for one item stops using the others.
function W.look(b, rec)
  local made, used, dry, full = 0, {}, {}, {}
  for _, t in ipairs(b.todo) do
    local r = t.recipe and prototypes.recipe[t.recipe]
    local m = r and parts.on_spot(rec.entity.surface, rec.entity.force, t.name, t.position, t.dir)
    if m then
      if t.recipe == b.product_recipe then
        made = made + m.products_finished * rates.yield(r, b.goal)
      end
      for _, i in ipairs(r.ingredients) do
        if b.takes[i.name] then
          local bonus = rates.standing_bonus(m, m.force.recipes[t.recipe])
          used[i.name] = (used[i.name] or 0) + m.products_finished / (1 + bonus) * i.amount
        end
      end
    end
  end
  -- (The splitters' steps, in the branches' order: what each replaced is the bus line's own belt.)
  local taps = {}
  for _, step in ipairs(b.site.taps.steps or {}) do
    if step.priority then taps[#taps + 1] = step.old end
  end
  for k, branch in ipairs(b.site.taps.branches) do
    local belt = rec.entity.surface.find_entities_filtered{type = {"transport-belt", "underground-belt"}, position = branch.at}[1]
    for lane, item in ipairs({branch.lanes.left, branch.lanes.right}) do
      if belt and belt.get_transport_line(lane).get_item_count(item) >= BACKED_UP then full[item] = true else dry[item] = (taps[k] or branch).position or branch.at end
    end
  end
  for item in pairs(full) do dry[item] = nil end
  return made, used, dry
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
  local made, _, dry = W.look(b, rec)
  local last, before = w.tick, w.made
  w.tick, w.made = game.tick, made
  if not last then return end
  local per_s = (made - before) * 60 / (game.tick - last)
  local full = W.chest_full(b, rec.entity)
  local short = sorted.keys(dry)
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
    goal.hung.short = why
    if type(w.told) ~= "table" then w.told = {} end -- (an earlier build kept the last one alone)
    -- (One said as short, then given back, is said again: that changes what the engineer does.)
    local told = words.say(why)
    local key = told .. (gives_back and " again" or "")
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
