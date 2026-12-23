-- What `find` says of the base: who makes an item, where it is stored and its ghosts, a line per group
-- (core/group.lua), nearest first.
local geometry = require("scripts.core.geometry")
local group = require("scripts.core.group")
local util = require("scripts.core.util")
local index = require("scripts.production.index")

local M = {}

M.GROUPS = 5

-- Whose most of them are.
local function whose(rec, members)
  local counts, best, n = {}, nil, 0
  for _, x in ipairs(members) do
    local who = rec.built and rec.built[x.unit] and "yours" or (x.by and (x.by .. "'s")) or "your force's"
    counts[who] = (counts[who] or 0) + 1
    if counts[who] > n then best, n = who, counts[who] end
  end
  return best
end

local function most(members)
  local counts, best, n = {}, nil, 0
  for _, x in ipairs(members) do
    counts[x.state] = (counts[x.state] or 0) + 1
    if counts[x.state] > n then best, n = x.state, counts[x.state] end
  end
  return (n == #members and "all " or "most ") .. best
end

-- `groups`, nearest first, each written by `text(members, where)`; "and N more" past GROUPS.
local function lines(rec, groups, text)
  local p = rec.entity.position
  local px, py = p.x, p.y
  -- (Only the GROUPS nearest are kept and boxed: a base has thousands of lone chests.)
  local best = {}
  for i, members in ipairs(groups) do
    local near, bd
    for _, x in ipairs(members) do
      local d = (x.x - px) * (x.x - px) + (x.y - py) * (x.y - py)
      if not bd or d < bd then near, bd = x, d end
    end
    local at = #best + 1
    while at > 1 and best[at - 1].d > bd do at = at - 1 end
    if at <= M.GROUPS then
      table.insert(best, at, {members = members, near = near, d = bd})
      best[M.GROUPS + 1] = nil
    end
  end
  local out = {}
  for i, g in ipairs(best) do
    local l, t, r, b
    for _, x in ipairs(g.members) do
      local lt, rb = x.box.left_top, x.box.right_bottom
      if not l or lt.x < l then l = lt.x end
      if not t or lt.y < t then t = lt.y end
      if not r or rb.x > r then r = rb.x end
      if not b or rb.y > b then b = rb.y end
    end
    out[i] = text(g.members, geometry.tiles_text(geometry.box(l, t, r, b)) .. ", nearest at " .. geometry.short_text(g.near) ..
      " (" .. math.floor(math.sqrt(g.d)) .. " tiles)")
  end
  if #groups > M.GROUPS then out[#out + 1] = "and " .. (#groups - M.GROUPS) .. " more" end
  return #out > 0 and out or nil
end

local function ghosts(rec, name)
  local item = prototypes.item[name]
  local proto = item and item.place_result or prototypes.entity[name]
  if not proto then return nil end
  local e = rec.entity
  local found = e.surface.find_entities_filtered{force = e.force, type = "entity-ghost", ghost_name = proto.name}
  -- (Too many to group within a call: the count alone.)
  if #found > index.NOW then return {#found .. " " .. proto.name .. " ghosts"} end
  local records = {}
  for _, g in ipairs(found) do
    records[#records + 1] = {name = proto.name, x = g.position.x, y = g.position.y, box = g.bounding_box}
  end
  return lines(rec, group.cluster(records, group.GAP), function(members, where) return #members .. " " .. proto.name .. " ghosts, " .. where end)
end

local function looking(progress, what)
  return "still " .. what .. " (" .. progress.done .. " of " .. progress.total .. "): call find again in a few seconds"
end

-- The base's makers of `name` as lines, from a reading; or nil and how far the grouping is.
local function made_lines(rec, data, name)
  local groups, progress = index.groups(data, "made " .. name, data.machines[name] or {}, group.GAP)
  if not groups then return nil, progress end
  return lines(rec, groups, function(members, where)
    local rate = 0
    for _, x in ipairs(members) do rate = rate + x.rate end
    return #members .. " " .. members[1].name .. " making " .. name .. ", " .. where .. ", " .. most(members) ..
      (rate > 0 and (string.format(", %.3g/s", rate)) or "") .. ", " .. whose(rec, members)
  end)
end

-- Who of the base makes `name` already, when that is known within this call, else nil: a note, never a reason to wait.
function M.made(rec, name)
  local data = index.get(rec.entity.surface, rec.entity.force)
  return data and (made_lines(rec, data, name)) or nil
end

-- {made, stored, ghosts, scanning} for `name` (an item, fluid or building), or nil when the base has nothing to say.
function M.report(rec, name)
  if not (prototypes.item[name] or prototypes.fluid[name]) then return nil end
  local e = rec.entity
  local data, progress = index.get(e.surface, e.force)
  local out = {ghosts = ghosts(rec, name)}
  if not data then
    out.scanning = looking(progress, "looking through the base's buildings")
    return out
  end
  local making
  out.made, making = made_lines(rec, data, name)
  local chests = {}
  for _, x in ipairs(data.stores[name] or {}) do
    if x.chest then chests[#chests + 1] = x end
  end
  local stored, storing = index.groups(data, "stored " .. name, chests, 0)
  out.stored = stored and lines(rec, stored, function(members, where)
    local n = 0
    for _, x in ipairs(members) do n = n + x.count end
    return n .. " " .. name .. " in " .. #members .. " " .. members[1].name .. ", " .. where .. ", " .. whose(rec, members)
  end)
  local progress = making or storing
  if progress then out.scanning = looking(progress, "grouping what it found") end
  return next(out) and out or nil
end

return M
