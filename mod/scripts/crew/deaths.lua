-- The engineer's deaths: the list of its own corpses still in the world (`rec.corpses`), and a fight that keeps killing it told to the
-- app ONCE with a count instead of a wake per death.
local util = require("scripts.core.util")
local stopped = require("scripts.crew.stopped")
local M = {}
M.RECHECK = 60 * 60 -- ticks between checks of a corpse found unsafe (enemies move, turrets go up)

-- (Fields of the table, so a test can shorten them: `mod("deaths").QUIET = 120`.)
M.WINDOW = 5 * 60 * 60   -- a death this soon after the last one belongs to the same fight
M.QUIET = 90 * 60        -- no death for this long: the folded deaths are told and the fight is over
M.TELL_EVERY = 180 * 60  -- a fight that goes on is told at least this often
M.TRIVIAL = 10           -- a corpse holding this many items or fewer (a fresh kit) isn't worth keeping
M.GEAR_BONUS = 100       -- what a gun or armor besides the pistol adds to a corpse's value
M.MAX_CORPSES = 12

---------------------------------------------------------------------------
-- Corpses. `rec.corpses` = {{entity, position, surface, tick, items, gear}}, one per corpse of its own worth going back for (never
-- another player's or engineer's: only what it left itself, from on_post_entity_died). A death with nothing on it leaves no entry,
-- so dying again empty-handed never makes it forget the corpse that holds its real gear. A corpse that is gone (expired, mined) or
-- emptied is dropped when the list is read. An older `rec.corpse` (the single record of 0.2.78 and before) becomes an entry.

-- What a corpse holds, short: total items and the guns and armor in it (names, 4 at most).
local function inspect(c)
  local ok, inv = pcall(function() return c.get_inventory(defines.inventory.character_corpse) end)
  if not (ok and inv) then return 0, {} end
  local items, gear, seen = 0, {}, {}
  for _, s in ipairs(inv.get_contents()) do
    items = items + s.count
    local proto = prototypes.item[s.name]
    if proto and (proto.type == "gun" or proto.type == "armor") and not seen[s.name] then
      seen[s.name] = true
      gear[#gear + 1] = s.name
    end
  end
  table.sort(gear)
  while #gear > 4 do table.remove(gear) end
  return items, gear
end

local function worth(items, gear)
  if items > M.TRIVIAL then return true end
  for _, g in ipairs(gear) do if g ~= "pistol" then return true end end
  return false
end

-- A corpse's worth: its items, plus a bonus for each gun or armor besides the pistol.
local function value(c)
  local v = c.items or 0
  for _, g in ipairs(c.gear or {}) do if g ~= "pistol" then v = v + M.GEAR_BONUS end end
  return v
end

-- The corpse the game left (on_post_entity_died): kept when it holds anything worth having. Returns the entry, or nil, and true
-- when that is because the list is full of better ones.
function M.add_corpse(rec, c)
  local items, gear = inspect(c)
  if not worth(items, gear) then return nil end
  local entry = {entity = c, position = util.pos(c.position), surface = c.surface.name, tick = game.tick, items = items, gear = gear}
  rec.corpses = rec.corpses or {}
  table.insert(rec.corpses, entry)
  -- (Full: the one worth least goes, the older of equals. It may be the one just left.)
  if #rec.corpses > M.MAX_CORPSES then
    local list = M.corpses(rec)
    while #list > M.MAX_CORPSES do
      local least = 1
      for i = 2, #list do
        if value(list[i]) < value(list[least]) then least = i end
      end
      if table.remove(list, least) == entry then return nil, true end
    end
  end
  rec.corpse_forgotten = nil -- (a new death: going back by itself is on again)
  return entry
end

-- Its corpses still in the world and still holding something, oldest first; `rec.corpse` of an older save is taken in once.
function M.corpses(rec)
  if rec.corpse then
    local old = rec.corpse
    rec.corpse = nil
    if old.entity and old.entity.valid then
      rec.corpses = rec.corpses or {}
      table.insert(rec.corpses, 1, {entity = old.entity, position = old.position or util.pos(old.entity.position),
        surface = old.surface or old.entity.surface.name, tick = old.tick or game.tick, items = 0, gear = {}})
    end
  end
  local out = {}
  for _, c in ipairs(rec.corpses or {}) do
    if c.entity and c.entity.valid then
      local items, gear = inspect(c.entity)
      if items > 0 then
        c.items, c.gear = items, gear
        out[#out + 1] = c
      end
    end
  end
  rec.corpses = out
  return out
end

-- Whether a corpse on this surface is due a trip's look (one it had to leave things in waits until the pack has room again).
-- job/jobs_break asks too: what comes after the corpse in its order waits for that look, which takes the engineer or puts the corpse off,
-- so nothing the look passes over may count here.
function M.due(rec)
  if rec.corpse then return true end -- (an older save's single record: `deaths.corpses` takes it in)
  local no_room
  for _, c in ipairs(rec.corpses or {}) do
    if c.entity and c.entity.valid and game.tick >= (c.next_check or 0) and c.entity.surface == rec.entity.surface then
      if not c.full then return true end
      if no_room == nil then no_room = rec.entity.get_main_inventory().count_empty_stacks() == 0 end
      if not no_room then return true end
    end
  end
  return false
end

-- Whether any corpse of its own may still stand (cheap: no inventory reads; the list read by `corpses` is what is exact).
function M.any(rec)
  if rec.corpse then return true end
  for _, c in ipairs(rec.corpses or {}) do if c.entity and c.entity.valid then return true end end
  return false
end

-- `list` (from `corpses`) on `surface`, the most valuable first, then the nearest to `from`, then the newest.
function M.ranked(list, surface, from)
  local out = {}
  for _, c in ipairs(list) do if c.entity.surface == surface then out[#out + 1] = c end end
  table.sort(out, function(a, b)
    local va, vb = value(a), value(b)
    if va ~= vb then return va > vb end
    local da, db = util.distance(from, a.entity.position), util.distance(from, b.entity.position)
    if da ~= db then return da < db end
    return (a.tick or 0) > (b.tick or 0)
  end)
  return out
end

-- The entry of entity `c`, or nil (a corpse that is not its own is never in the list).
-- Nil for a corpse that never goes (the base game's): only a mod's may have a time, counted from the death.
function M.seconds_left(entry)
  local c = entry.entity
  local lasts = c.valid and c.prototype.time_to_live
  if not lasts or lasts == 0 then return nil end
  return math.max(0, math.floor((lasts - (game.tick - c.character_corpse_tick_of_death)) / 60))
end
function M.find(rec, c)
  for _, e in ipairs(rec.corpses or {}) do if e.entity == c then return e end end
end

-- Its own corpse within `radius` of `position` (the nearest, on `surface` when given), or nil.
function M.at(rec, position, radius, surface)
  local best, best_d
  for _, c in ipairs(rec.corpses or {}) do
    if c.entity and c.entity.valid and (not surface or c.entity.surface == surface) then
      local d = util.distance(c.entity.position, position)
      if d <= radius and (not best_d or d < best_d) then best, best_d = c, d end
    end
  end
  return best
end

-- What the model sees of them (observe): where, how much, the gear, and the seconds left before the game removes it, up to 5, best first.
function M.summary(rec, surface, from)
  local list = M.corpses(rec)
  if #list == 0 then return nil end
  local out = {}
  for _, c in ipairs(M.ranked(list, surface, from)) do
    if #out >= 5 then break end
    local at = util.pos(c.position)
    out[#out + 1] = {x = at.x, y = at.y, items = c.items,
      gear = #c.gear > 0 and table.concat(c.gear, ", ") or nil, seconds_left = M.seconds_left(c)}
  end
  return out
end

---------------------------------------------------------------------------
-- A fight that keeps killing it. The first death of a fight is told as always; the deaths after it fold into `rec.deaths.fold` and
-- are told by `tick` in ONE event with a count, when the fight has been quiet for a while (or long, every few minutes).

-- What became of what it carried when it died on `surface`: `entry` is the corpse kept to go back for (add_corpse), if any;
-- `full`: the list had no room for it.
-- {kind = "ground" | "full" | "aboard" | "nothing" | "lost" (ship_lost), ship, surface}.
function M.fate(surface, entry, full)
  if not (entry or full) then return {kind = "nothing"} end
  local platform = game.surfaces[surface].platform
  if not platform then return {kind = entry and "ground" or "full"} end
  return {kind = "aboard", ship = platform.name, surface = surface}
end

-- How long a Stop holds what it holds, said in one place: here, and by `observe` and `memory list`.
M.HELD = "held since Stop, until a new message or Autopilot turned on"

local ALONE = {
  ground = "Its inventory is in the corpse at that position. It respawns at the starting area and goes back for " ..
    "the corpse by itself when the way is safe; otherwise its owner decides (recover_corpse).",
  nothing = "It carried nothing worth going back for. It respawns at the starting area.",
  full = "Its things are in the corpse at that position, but it already has twelve better ones to go back for, so it won't go " ..
    "for this one by itself (recover_corpse doesn't know it; pick_up at that position takes its things). It respawns at the starting area.",
  aboard = "What it carried is in its corpse aboard the ship %s (a space platform), where nobody walks: it won't go for it. " ..
    "It respawns on a planet.",
  lost = "What it carried was lost with the ship %s: there is no corpse to go back for. It respawns on a planet.",
  stopped = "Its inventory is in the corpse at that position. It respawns at the starting area. Its things stay there, because it was " ..
    "stopped: the walk back is " .. M.HELD .. ", or recover_corpse sends it.",
}
-- (In a fight's summary, after "What it carried is ".)
local AMONG = {
  ground = "in corpses on the ground (recover_corpse takes them once the way is clear; it goes for none by itself while hostile units are near it)",
  full = "in a corpse it won't go for by itself, because it already has twelve better ones to go back for",
  aboard = "in a corpse aboard the ship %s, which it won't go for",
  lost = "lost with the ship %s, with no corpse",
  stopped = "in corpses on the ground, where they stay because it was stopped: the walk back is " .. M.HELD .. ", or recover_corpse sends it",
}

-- Which of the words above: things on the ground that a Stop holds it back from (`held`, crew/stopped's "corpse") are not gone for by itself.
local function words(fate, held) return held and fate.kind == "ground" and "stopped" or fate.kind end

-- What the news of one death says of it.
function M.note(fate, held) return ALONE[words(fate, held)]:format(fate.ship) end

-- A death of a fight already told: kept for its summary.
function M.fold_fate(rec, fate)
  local f = rec.deaths and rec.deaths.fold
  if f and f.fates then f.fates[#f.fates + 1] = fate end
end

local function things(fates, held)
  if not fates then return "What it carried is in the corpses it left" end -- (a fight begun before the update)
  local seen, where = {}, {}
  for _, fate in ipairs(fates) do
    local among = AMONG[words(fate, held)]
    local said = among and among:format(fate.ship)
    if said and not seen[said] then
      seen[said] = true
      where[#where + 1] = said
    end
  end
  if #where == 0 then return "It carried nothing worth going back for" end
  return "What it carried is " .. table.concat(where, ", and ")
end

-- A ship's hub destroyed: whoever was aboard died first, with the hub still whole, so what was just told of them is put right,
-- and so is every corpse aboard that a fight's summary is still to tell of.
function M.ship_lost(platform)
  local surface = platform.surface.name
  for _, ev in ipairs(storage.events) do
    if ev.kind == "engineer_died" and ev.tick == game.tick and ev.data.surface == surface and not ev.data.count then
      ev.data.note = M.note({kind = "lost", ship = platform.name})
    end
  end
  for _, id in ipairs(util.engineer_order()) do
    local d = storage.engineers[id].deaths
    for _, fate in ipairs(d and d.fold and d.fold.fates or {}) do
      if fate.surface == surface then fate.kind = "lost" end
    end
  end
end

-- Records a death. Returns true when it joins a fight already told (its events are held back: engineer_died, respawned, engineer_attacked,
-- corpse_unsafe; not job_failed: a job that ended with it is always said).
function M.record(rec, position, cause, surface)
  local d = rec.deaths or {}
  rec.deaths = d
  local f = d.fold
  local joined = f ~= nil and game.tick - f.last <= M.WINDOW
  if not joined then f = {count = 0, first = game.tick, told = game.tick, told_count = 1, fates = {}} end
  f.count, f.last, f.cause, f.position, f.surface = f.count + 1, game.tick, cause, util.pos(position), surface
  d.fold = f
  return joined
end

-- Whether this engineer's events are being folded (a fight with two or more deaths is open).
function M.folding(rec)
  local f = rec.deaths and rec.deaths.fold
  return f ~= nil and f.count >= 2 and game.tick - f.last <= M.WINDOW
end

-- Whether a bite now is said: as a fight starts, and once more when it goes `bad`ly. Its body's fight (`of` = "body": the seat it is in
-- too) and its base's ("base") are two: one far off says nothing of the other. `lost`: what of the base fell, counted for the closing word.
function M.says(rec, of, bad, lost)
  local d = rec.deaths or {}
  rec.deaths = d
  d.bites = d.bites or {}
  local b = d.bites[of]
  if not b or game.tick - b.last > M.WINDOW then b = {first = game.tick} d.bites[of] = b end
  b.last = game.tick
  if lost then
    b.lost = b.lost or {}
    b.lost[lost] = (b.lost[lost] or 0) + 1
  end
  -- (Its own deaths, folded, are told by `tick`: they say nothing of the base.)
  if of == "body" and M.folding(rec) or b.told and (b.bad or not bad) then return false end
  b.told, b.bad = true, bad and true or nil
  return true
end

-- One closing word for what went badly, its body's fight and its base's together, once both are quiet: none for a fight it died in.
local function close(rec, id)
  local bites, bad, told = rec.deaths and rec.deaths.bites, {}, {}
  for _, of in ipairs({"body", "base"}) do
    local b = bites and bites[of]
    if b and b.bad then
      if game.tick - b.last < M.QUIET then return end
      bad[of] = b
      -- (It is over: what comes after is said again as soon as it goes badly.)
      told[of] = {first = game.tick, last = b.last, told = true}
    end
  end
  if not next(bad) then return end
  for of, b in pairs(told) do bites[of] = b end
  local f = rec.deaths.fold
  if bad.body and f and f.last >= bad.body.first then bad.body = nil end
  if next(bad) and rec.entity and rec.entity.valid then
    util.emit(id, "attack_over", {fell_back = bad.body and true, lost = bad.base and bad.base.lost})
  end
end

-- Every couple of seconds: the folded deaths told in ONE event (kind engineer_died, with `count`), once the fight has been quiet for
-- a while or has gone on for long; a told fight is closed after WINDOW with no death.
function M.tick()
  util.each_engineer("the fight summary", function(rec, id)
    close(rec, id)
    local f = rec.deaths and rec.deaths.fold
    if f then
      local quiet = game.tick - f.last >= M.QUIET
      if f.count > f.told_count and (quiet or game.tick - f.told >= M.TELL_EVERY) then
        local more = f.count - f.told_count
        f.told, f.told_count = game.tick, f.count
        util.emit(id, "engineer_died", {position = f.position, surface = f.surface, cause = f.cause, count = f.count, more = more,
          note = "That is " .. more .. " more death" .. (more == 1 and "" or "s") .. " since the last report (" .. f.count .. " in this fight, within " ..
            math.floor((f.last - f.first) / 60) .. " s). " .. things(f.fates, stopped.holds(rec, "corpse")) .. ". Whatever it was doing ended with it, " ..
            "unfinished: do not report it as done. Don't send it back into the fight with a pistol: arm it, get help, or wait until they leave."})
        if f.fates then f.fates = {} end
      end
      -- (Closed only once WINDOW has passed: a death within it after the report still joins this fight and isn't a wake of its own.)
      if f.count <= f.told_count and game.tick - f.last > M.WINDOW then rec.deaths.fold = nil end
    end
  end)
end

return M
