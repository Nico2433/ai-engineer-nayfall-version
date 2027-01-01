-- Gear borrowed for a job and owed back (a siege's support turrets and their rounds): who lends, what of it is still on the body,
-- and where it goes. `rec.defense.lent`, by item: {count (still owed), had (on the engineer before), out_of ({chest, n}: what came
-- out of each), pending ({chest, was}: a fetch not yet looked at), giving ({before, at}: a way back under way)}; written here alone.
local sorted = require("scripts.core.sorted")
local jobs = require("scripts.job.jobs")
local stopped = require("scripts.crew.stopped")
local steps_job = require("scripts.core.steps")

local M = require("scripts.combat.kit_shared")

-- (A loan noted by a build before held one chest.)
local function chests_of(l)
  l.out_of = l.out_of or {l.chest and {chest = l.chest, n = l.count} or nil}
  l.chest = nil
  return l.out_of
end

-- What the fetch took out of each chest it might have: what is gone from it, as far as the engineer gained it.
local function taken(e, item, l)
  if not l.pending then return end
  local got = e.get_item_count(item) - l.had
  for _, f in ipairs(chests_of(l)) do got = got - f.n end
  for _, p in ipairs(l.pending) do
    local n = p.chest.valid and math.min(p.was - p.chest.get_item_count(item), got) or 0
    if n > 0 then
      l.out_of[#l.out_of + 1], got = {chest = p.chest, n = n}, got - n
    end
  end
  l.pending = nil
end
function M.lent_taken(rec)
  local lent = rec.defense and rec.defense.lent
  for _, item in ipairs(lent and sorted.keys(lent) or {}) do taken(rec.entity, item, lent[item]) end
end

-- Notes, before it is fetched, that `count` of `item` out of `chests` are to go back.
function M.lend(rec, item, count, chests)
  rec.defense = rec.defense or {}
  rec.defense.lent = rec.defense.lent or {}
  local l = rec.defense.lent[item] or {count = 0, had = rec.entity.get_item_count(item), out_of = {}}
  taken(rec.entity, item, l)
  l.count, l.pending = l.count + count, {}
  for _, chest in ipairs(chests) do l.pending[#l.pending + 1] = {chest = chest, was = chest.get_item_count(item)} end
  rec.defense.lent[item] = l
end

-- What the last way back brought is taken off what is owed. Whether it brought anything.
local function given(e, item, l)
  local g = l.giving
  if not g then return false end
  l.giving = nil
  local n = g.before - e.get_item_count(item)
  if n <= 0 then return false end
  l.count = l.count - n
  if l.out_of[g.at] then l.out_of[g.at].n = l.out_of[g.at].n - n end
  return true
end

-- The job over, what it was lent goes back (kit.tick asks, the kit on or off): once it is at nothing, nothing coming at it and
-- no Stop holding (enemies merely about don't keep it: a clear that failed leaves it standing by them), by the stow every
-- put-back takes, to the chest it came from, else where gear goes: a chest a pass. It is owed until what the engineer has is
-- down to what it had (what was spent, left standing or lost with the body is forgotten); a way back that brought nothing is
-- tried again later.
function M.return_lent(rec, e, d)
  if stopped.holds(rec, "kit") or jobs.may_break(rec, "loan") ~= "free" or M.chased(rec) then return false end
  local progress = false
  for _, item in ipairs(sorted.keys(d.lent)) do
    local l = d.lent[item]
    chests_of(l)
    taken(e, item, l)
    progress = given(e, item, l) or progress
    l.count = math.min(l.count, e.get_item_count(item) - l.had)
    if l.count <= 0 then d.lent[item] = nil end
  end
  if not next(d.lent) then d.lent, d.lent_next = nil, nil return false end
  if not progress and game.tick < (d.lent_next or 0) then return false end
  -- (The first chest anything is owed to, and all that is owed to it.)
  local chest, items, ways = nil, {}, {}
  for _, item in ipairs(sorted.keys(d.lent)) do
    local l = d.lent[item]
    for at, f in ipairs(l.out_of) do
      if f.n > 0 and f.chest.valid and (not chest or f.chest == chest) then
        chest = f.chest
        items[#items + 1] = {item = item, count = math.min(f.n, l.count)}
        ways[item] = at
        break
      end
    end
  end
  if not chest then
    for _, item in ipairs(sorted.keys(d.lent)) do items[#items + 1], ways[item] = {item = item, count = d.lent[item].count}, 0 end
  end
  d.lent_next = game.tick + steps_job.UNSAFE
  local started = M.stow(rec, {items = items, kit = true, first = {chest}})
  if not started.items then return false end
  for item, at in pairs(ways) do d.lent[item].giving = {before = e.get_item_count(item), at = at} end
  return true
end
