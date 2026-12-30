-- Its own pack, left in chests before a trip (job/kind_travel.lua): which chests, and how many of what in each is its own, whoever else's
-- things lie there too. It stays with the planet (`rec.pack_left`, crew/by_planet.lua) until it was taken back or is gone; what of it is
-- wanted is the kit's to say (combat/kit_stock.lua `fetch_left`).
local util = require("scripts.core.util")
local gone = require("scripts.core.gone")
local containers = require("scripts.core.containers")
local memory = require("scripts.crew.memory")
local by_planet = require("scripts.crew.by_planet")
local M = {}

-- `count` of `item` (normal quality: what the kit counts and fetches) went from its pack into `chest`.
function M.add(rec, chest, item, count)
  if count <= 0 then return end
  local left = rec.pack_left or {chests = {}}
  -- (`fresh`: not looked through since it was left. The first thing it does back there, before keep-busy decides anything.)
  rec.pack_left, left.fresh = left, true
  local entry
  for _, c in ipairs(left.chests) do if c.chest == chest then entry = c end end
  if not entry then
    entry = {chest = chest, position = util.pos(chest.position), items = {}}
    left.chests[#left.chests + 1] = entry
  end
  entry.items[item] = (entry.items[item] or 0) + count
end

-- `count` of `item` was taken from `chest` by the engineer: that much less of its own lies there.
function M.taken(rec, chest, item, count)
  for _, c in ipairs(rec.pack_left and rec.pack_left.chests or {}) do
    local n = c.chest == chest and c.items[item]
    if n then c.items[item] = n > count and n - count or nil end
  end
end

-- How many of `item` in `chest` other engineers left there to get back: kept for them, wherever they are by now.
function M.others(rec, chest, item)
  local n = 0
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    if other ~= rec then
      for _, at in ipairs(by_planet.everywhere(other, "pack_left")) do
        for _, c in ipairs(at.pack_left.chests) do
          if c.chest == chest then n = n + (c.items[item] or 0) end
        end
      end
    end
  end
  return n
end

-- What is still there of it on the surface it stands on, as chests that hold only that: with what a chest is asked by the planners of a
-- fetch (memory.take_order, containers.take_from, kit.fetch_plan). Never stored. A chest swapped for another in its place is found again;
-- what somebody took out is written off.
function M.here(rec)
  local left, e, out = rec.pack_left, rec.entity, {}
  if not left then return out end
  for i = #left.chests, 1, -1 do
    local c = left.chests[i]
    if not c.chest.valid then
      c.chest = util.standing_type(e.surface, e.force, containers.CHEST_TYPES, c.position) or c.chest
    end
    local chest = c.chest
    local usable = chest.valid and chest.surface == e.surface and chest.force == e.force
    for item, n in pairs(c.items) do
      local there = usable and chest.get_item_count(item) or 0
      c.items[item] = there > 0 and math.min(n, there) or nil
    end
    if next(c.items) == nil then
      table.remove(left.chests, i)
    else
      local items = c.items
      table.insert(out, 1, {valid = true, unit_number = chest.unit_number, position = chest.position, name = chest.name, entity = chest, items = items,
        get_item_count = function(f) return items[type(f) == "table" and f.name or f] or 0 end,
        get_inventory = function()
          return {get_contents = function()
            local list = {}
            for item, n in pairs(items) do list[#list + 1] = {name = item, count = n, quality = "normal"} end
            table.sort(list, function(a, b) return a.name < b.name end)
            return list
          end}
        end})
    end
  end
  if #left.chests == 0 then rec.pack_left = nil end
  return out
end

-- Where `chests` ({chest, count} each) with things of its pack are, in words ("on nauvis: 8 items in the kit chest at ..."), or nil.
function M.where(rec, chests)
  local parts, on = {}, nil
  for _, c in ipairs(chests or {}) do
    if c.chest.valid then
      on = c.chest.surface.name
      local role = memory.role_of(rec, c.chest)
      parts[#parts + 1] = c.count .. " items in the " .. (role and (role .. " ") or "") .. "chest at " .. serpent.line(util.pos(c.chest.position))
    else parts[#parts + 1] = c.count .. " items in a chest that is gone" end
  end
  return #parts > 0 and ((on and ("on " .. on .. ": ") or "") .. table.concat(parts, "; ")) or nil
end

-- The same of what still lies here, for observe and status.
function M.text(rec)
  local chests = {}
  for _, c in ipairs(M.here(rec)) do
    local count = 0
    for _, n in pairs(c.items) do count = count + n end
    chests[#chests + 1] = {chest = c.entity, count = count}
  end
  return M.where(rec, chests)
end

-- After a change of mods: items the game no longer has.
function M.forget_missing()
  for _, id in ipairs(util.engineer_order()) do
    for _, at in ipairs(by_planet.everywhere(storage.engineers[id], "pack_left")) do
      for _, c in ipairs(at.pack_left.chests) do gone.drop_keys(c.items) end
    end
  end
end

return M
