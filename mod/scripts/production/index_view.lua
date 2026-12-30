-- What `find` says of the base: who makes an item, where it is stored and its ghosts, a line per group
-- (core/group.lua), nearest first.
local geometry = require("scripts.core.geometry")
local group = require("scripts.core.group")
local sorted = require("scripts.core.sorted")
local index = require("scripts.knowledge.index")
local crafts = require("scripts.crew.crafts")
local base_supply = require("scripts.job.base_supply")
local by_type = require("scripts.core.built")

local M = {}

M.GROUPS = 5

local SAMPLE = 200 -- members of one group looked at for the nearest one and whose it is (every one, when it has fewer)

local function each_sampled(members, visit)
  for i = 1, #members, math.max(1, math.floor(#members / SAMPLE)) do visit(members[i]) end
end

-- Whose most of them are.
local function whose(rec, members)
  local counts, best, n = {}, nil, 0
  each_sampled(members, function(x)
    local who = by_type.own(rec, x.unit) and "yours" or (x.by and (x.by .. "'s")) or "your force's"
    counts[who] = (counts[who] or 0) + 1
    if counts[who] > n then best, n = who, counts[who] end
  end)
  return best
end

local function most(members)
  local best, n = nil, 0
  for _, state in ipairs(sorted.keys(members.states)) do
    if members.states[state] > n then best, n = state, members.states[state] end
  end
  return (#members == 1 and "" or n == #members and "all " or "most ") .. best
end

-- Whether the engineer may take from `x` (the one named of its group), in the words of who decides it. What would let it goes to `ways`,
-- each once, for the end of the answer: on every line, the same sentence was half the answer.
local function may(rec, x, ways, item)
  if not x.entity.valid then return "gone since" end
  local _, why, way = base_supply.left_alone(rec, x.entity, nil, item)
  if way and ways and not ways[way] then ways[way], ways[#ways + 1] = true, way end
  return why or "you may take from it"
end

-- Of what `members` store: how many are normal (what an order takes), and the rest as "30 uncommon" words, or nil.
local function by_quality(members)
  local normal, better = members.count, {}
  for _, x in ipairs(members) do
    for quality, n in pairs(x.better or {}) do
      normal, better[quality] = normal - n, (better[quality] or 0) + n
    end
  end
  local words = {}
  for _, quality in ipairs(sorted.keys(better)) do words[#words + 1] = better[quality] .. " " .. quality end
  return normal, words[1] and table.concat(words, ", ") or nil
end

-- `groups` (core/group.lua's, with their boxes), nearest first, each written by `text(members, where, nearest)`; "and N more"
-- past GROUPS.
local function lines(rec, groups, text)
  local p = rec.entity.position
  local px, py = p.x, p.y
  -- (A base has thousands of lone chests: only the boxes are looked at, then the members of the GROUPS nearest.)
  local best = {}
  for i = 1, #groups do
    local g = groups[i]
    local dx = px < g.l and g.l - px or (px > g.r and px - g.r or 0)
    local dy = py < g.t and g.t - py or (py > g.b and py - g.b or 0)
    local d = dx * dx + dy * dy
    local n = #best
    if n < M.GROUPS or d < best[n].d then
      local at = n + 1
      while at > 1 and best[at - 1].d > d do at = at - 1 end
      table.insert(best, at, {members = g, d = d})
      best[M.GROUPS + 1] = nil
    end
  end
  for _, b in ipairs(best) do
    each_sampled(b.members, function(x)
      local d = (x.x - px) * (x.x - px) + (x.y - py) * (x.y - py)
      if not b.nd or d < b.nd then b.near, b.nd = x, d end
    end)
  end
  table.sort(best, function(a, b) return a.nd < b.nd end)
  local out = {}
  for i, b in ipairs(best) do
    local g = b.members
    out[i] = text(g, geometry.tiles_text(geometry.box(g.l, g.t, g.r, g.b)) .. ", nearest at " .. geometry.short_text(b.near) ..
      " (" .. math.floor(math.sqrt(b.nd)) .. " tiles)", b.near)
  end
  if #groups > M.GROUPS then out[#out + 1] = "and " .. (#groups - M.GROUPS) .. " more" end
  return #out > 0 and out or nil
end

local function looking(progress, what)
  return "still " .. what .. " (" .. progress.done .. " of " .. progress.total .. "): call find again in a few seconds"
end

-- The lines of one list of a reading, grouped under `tag`; or nil and how far the grouping is.
local function grouped(rec, data, tag, list, gap, text)
  if not list then return nil end
  local groups, progress = index.groups(data, tag, list, gap)
  if not groups then return nil, progress end
  return lines(rec, groups, text)
end

local function maker_lines(rec, data, name, beside, ways)
  local tag = beside and "beside " or "made "
  return grouped(rec, data, tag .. name, index.makers(data, name, beside), group.GAP, function(members, where, near)
    local verb = prototypes.entity[members[1].name].type == "mining-drill" and " mining " or beside and " giving " or " making "
    return #members .. " " .. members[1].name .. verb .. name .. (beside and " among other things" or "") .. ", " .. where ..
      ", " .. most(members) .. (members.rate > 0 and (string.format(", %.3g/s", members.rate)) or "") .. ", " .. whose(rec, members) .. ": " .. may(rec, near, ways, name)
  end)
end

-- Who of the base makes `name`, then who only gives it among other things.
local function made_lines(rec, data, name, ways)
  local out, waiting = maker_lines(rec, data, name, false, ways)
  if waiting then return nil, waiting end
  local more
  more, waiting = maker_lines(rec, data, name, true, ways)
  if waiting then return nil, waiting end
  if not (out and more) then return out or more end
  for _, line in ipairs(more) do out[#out + 1] = line end
  return out
end

-- Who of the base makes `name` already (makers only: index.makers), when that is known within this call, else nil: a note,
-- never a reason to wait. Not read yet is said, never left out: silence reads as "nobody".
function M.made(rec, name)
  local data = index.get(rec.entity.surface, rec.entity.force)
  if not data then return {"the base isn't read yet: `find` tells in a few seconds whether it makes this already"} end
  return (maker_lines(rec, data, name))
end

-- What the engineer has of `name` itself, looked at before anything else: in its pack, and what it is crafting; nil: nothing.
function M.held(rec, name)
  if not prototypes.item[name] then return nil end
  local n, coming, out = rec.entity.get_item_count(name), math.ceil(crafts.queued(rec, name)), {}
  if n > 0 then out[1] = n .. " " .. name .. " in your pack" end
  if coming > 0 then out[#out + 1] = coming .. " " .. name .. " being crafted by you" end
  return out[1] and table.concat(out, ", ") or nil
end

-- {made, stored, to_take (what lets it take what it may not), ghosts, scanning} for `name` (an item, fluid or building), or nil when the base has nothing to say.
function M.report(rec, name)
  if not (prototypes.item[name] or prototypes.fluid[name]) then return nil end
  local e = rec.entity
  local data, progress = index.get(e.surface, e.force)
  if not data then
    return {scanning = looking(progress, "looking through the base's buildings")}
  end
  local out, ways, making, storing, planned = {}, {}, nil, nil, nil
  out.made, making = made_lines(rec, data, name, ways)
  out.stored, storing = grouped(rec, data, "stored " .. name, data.chests[name], 0, function(members, where, near)
    local normal, others = by_quality(members)
    local at = " " .. name .. " in " .. #members .. " " .. members[1].name .. ", " .. where .. ", " .. whose(rec, members) .. ": "
    if normal == 0 and others then return others .. at .. "I fetch the normal quality only" end
    return normal .. at .. may(rec, near, ways, name) .. (others and (" (" .. others .. " beside them: I fetch the normal quality only)") or "")
  end)
  local item = prototypes.item[name]
  local built = item and item.place_result and item.place_result.name or name
  out.ghosts, planned = grouped(rec, data, "ghosts " .. built, data.ghosts[built], group.GAP, function(members, where)
    return #members .. " " .. built .. " ghosts, " .. where
  end)
  -- (One that another begins with says nothing more: "ping it", beside "ping it, or turn on ...".)
  for i = #ways, 1, -1 do
    for _, other in ipairs(ways) do
      if #other > #ways[i] and other:sub(1, #ways[i]) == ways[i] then table.remove(ways, i) break end
    end
  end
  out.to_take = ways[1] and "for what isn't yours to take: " .. table.concat(ways, "; ") or nil
  local waiting = making or storing or planned
  if waiting then out.scanning = looking(waiting, "grouping what it found") end
  return next(out) and out or nil
end

return M
