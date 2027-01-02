-- A tapped block measured (block_build.lua calls it): what it gives over two game minutes, what is short, and what its taking
-- did to our blocks further up the lines.
local sorted = require("scripts.core.sorted")
local words = require("scripts.words.init")
local bus_read = require("scripts.production.bus_read")
local block_watch = require("scripts.production.block_watch")
local block_words = require("scripts.production.block_words")
local goals = require("scripts.production.goals")

local M = {}
local store, our_taps, goal_of, stands_in -- (block_build's, given by init)
function M.init(hooks) store, our_taps, goal_of, stands_in = hooks.store, hooks.our_taps, hooks.goal_of, hooks.stands_in end

local SETTLE, WINDOW = 3600, 7200 -- ticks before the tapped block is measured, and over which
local LOOK = 600 -- ticks between two looks at what reaches it
local GOOD = block_watch.GOOD
local WINDOWS = 3 -- windows measured before a slow block with every bus item arriving is told as it is
local FILLING = 10 -- windows at most, those in which a wing's belt has yet to carry its item among them

-- Our earlier blocks further up lines this one taps (it takes from them first) that ran full: {{block, x, y, made}}.
local function above(b)
  local out, mine, seen = {}, {}, {}
  -- (With two of its splitters on a line, the one furthest down: everything of ours above it takes first.)
  for _, branch in ipairs(b.site.taps.branches) do
    if branch.splitter then mine[branch.y] = math.max(mine[branch.y] or branch.splitter, branch.splitter) end
  end
  for _, tap in ipairs(our_taps(b)) do
    local o = tap.block
    local rec = storage.engineers[o.engineer]
    local goal = goal_of(o)
    if o.phase == "done" and not seen[o.id] and mine[tap.y] and tap.x < mine[tap.y] and goal and goal.hung and not goal.hung.short
        and rec and rec.entity and rec.entity.valid and rec.entity.surface.index == o.bus.surface then
      seen[o.id] = true
      out[#out + 1] = {block = o.id, x = tap.x, y = tap.y, made = (block_watch.look(o, rec))}
    end
  end
  return out
end

-- What this block's taking did to them over `secs`: a sentence for each that now runs short, or "".
local function starved_above(b, sample, secs)
  local text = ""
  for _, o in ipairs(sample) do
    local other = store().list[o.block]
    local rec = other and storage.engineers[other.engineer]
    if rec and rec.entity and rec.entity.valid and other.phase == "done" then
      local per_s = (block_watch.look(other, rec) - o.made) / secs
      if per_s < GOOD * other.block.rate then
        local p = bus_read.center(b.bus, o.x, o.y)
        text = text .. string.format(". The %s block tapped further up the line at (%d,%d) now makes %.2f/s of %.2f/s: this one takes from the line first",
          other.goal, math.floor(p.x), math.floor(p.y), per_s, other.block.rate)
      end
    end
  end
  return text
end

-- Two game minutes of the tapped block (more while it is still filling): the goal is done either way, with what it gives and, short, what to add. It takes
-- what the lines leave, so it picks up by itself when they carry more.
function M.measure(b, rec)
  if game.tick < b.finished + SETTLE then return end
  local goal = goal_of(b)
  if not goal then b.phase = "done" return end
  local s = b.sample
  if not s then
    local made, used, _, carried = block_watch.look(b, rec)
    b.carried = carried
    b.sample = {tick = game.tick, made = made, used = used, dry = {}, at = {}, looks = 0, next = game.tick + LOOK, above = above(b)}
    return
  end
  local over_window = game.tick - s.tick >= WINDOW
  if not over_window and game.tick < s.next then return end
  local made, used, dry, carried = block_watch.look(b, rec)
  b.carried = b.carried or {}
  for item in pairs(carried) do b.carried[item] = true end
  s.at = s.at or {} -- (a measure under way from an earlier build of this version)
  for item, at in pairs(dry) do s.dry[item], s.at[item] = (s.dry[item] or 0) + 1, at end
  s.looks = s.looks + 1
  s.next = game.tick + LOOK
  if not over_window then return end
  local secs = (game.tick - s.tick) / 60
  local per_s = (made - s.made) / secs
  b.sample = nil
  -- (With its chest full the machines stand: what they made says nothing of them, and no rate is kept from it.)
  local full = per_s < GOOD * b.block.rate and block_watch.chest_full(b, rec.entity)
  local text
  if full then
    per_s = b.block.rate
    text = string.format("%s: %d machines hung from %s; its chest is full, so they make only what is taken from it (%.2f/s planned)",
      b.goal, b.machines, b.near or "the bus", per_s)
  else
    goal.tasks[#goal.tasks].measured, goal.tasks[#goal.tasks].over = per_s * 60, game.tick - s.tick
    text = string.format("%s: %d machines hung from %s, measured %.2f/s of %.2f/s planned", b.goal, b.machines,
      b.near or "the bus", per_s, b.block.rate)
  end
  if per_s < GOOD * b.block.rate then
    -- (An item is short when a way in of it mostly stands unfilled and the block gets less of it than it needs.)
    b.looked = (b.looked or 0) + 1
    local filling = false
    for item in pairs(b.makes or {}) do filling = filling or not b.carried[item] end
    filling = filling and b.looked < FILLING
    local often = {}
    for item, n in pairs(s.dry) do
      if n > s.looks / 2 then often[item] = true end
    end
    local function need(item) return b.takes[item] or b.makes[item] end
    local function got(item) return ((used[item] or 0) - (s.used[item] or 0)) / secs end
    -- (Of the bus's short of it first, then of the wings'.)
    local worst, wing, least
    for _, item in ipairs(sorted.keys(often)) do
      local share, of_wing = got(item) / need(item), not b.takes[item]
      if share < 0.95 and not (of_wing and filling) and (not worst or wing and not of_wing or wing == of_wing and share < least) then
        worst, wing, least = item, of_wing, share
      end
    end
    if not filling then b.windows = (b.windows or 0) + 1 end
    if not worst and (b.windows or 0) < WINDOWS and b.looked < FILLING then return end -- still filling: measured again
    if wing then
      b.short = words.say({code = "wing_short", item = worst, gives = got(worst), needs = need(worst), x = s.at[worst].x, y = s.at[worst].y,
        surface = rec.entity.surface.name})
    elseif worst then
      b.short = block_words.gave_less(rec.entity.surface, worst, s.at[worst], got(worst), need(worst)) ..
        string.format(": it runs at %.2f/s; ", per_s) .. block_words.cure(b, worst)
    else
      b.short = "none of its bus items ran short: look at its power and machines"
    end
    text = text .. ". " .. b.short
  elseif b.warning then
    text = text .. ". " .. b.warning
  end
  text = text .. starved_above(b, s.above, secs)
  if b.side then text = text .. ". It stands " .. b.side .. " of the bus" end
  if goal.hung then goal.hung.short = b.short end
  for _, t in ipairs(goal.tasks) do t.status = "COMPLETE" end
  b.phase = "done"
  goals.finish(rec, goal, "COMPLETE", text)
  block_watch.start(b, per_s, not b.short and stands_in(rec, goal))
end

return M
