-- Which chest for an item: the one place this is decided (arm, stow, the swap of building items, the returns
-- after arming). Part of memory (facade): this file's functions are installed on the facade table by init(M).

local util = require("scripts.core.util")

local P = {}

function P.init(M)
  -- How many of `item` a chest still takes, less what `taken[unit]` ({[item] = n}) was already promised to it: its own room for the
  -- item (partial stacks and empty slots), less the slots the other promised items will need.
  local function room(chest, item, taken)
    local inv = chest.get_inventory(defines.inventory.chest)
    if not inv then return 0 end
    local mine = (taken and taken[chest.unit_number]) or {}
    local free = inv.get_insertable_count(item)
    local stack = math.max(prototypes.item[item].stack_size or 1, 1)
    for other, n in pairs(mine) do
      free = free - (other == item and n or math.ceil(n / math.max(prototypes.item[other].stack_size or 1, 1)) * stack)
    end
    return math.max(free, 0)
  end

  -- Where `items` ({{item, count}}) go among `tiers` (lists of chest entities, any role: the caller says which, best first): within a tier
  -- each item goes to a chest that already holds it and has room, else to the first with room, nearest the engineer first; what a tier
  -- can't take goes on to the next tier. Returns the placements {{item, count, chest}} and what no chest took {{item, count}}; nothing
  -- is moved.
  function M.store_plan(rec, tiers, items)
    local from = rec.entity.position
    local sorted = {}
    for t, chests in ipairs(tiers) do
      local list = {}
      for _, c in ipairs(chests) do if c and c.valid and c.unit_number then list[#list + 1] = c end end
      table.sort(list, function(a, b)
        local da, db = util.distance(a.position, from), util.distance(b.position, from)
        if da ~= db then return da < db end
        return a.unit_number < b.unit_number
      end)
      sorted[t] = list
    end
    local taken, placed, left = {}, {}, {}
    for _, it in ipairs(items) do
      local want = it.count
      for _, list in ipairs(sorted) do
        -- (Holders first, then the rest, each in distance order.)
        local order = {}
        for _, c in ipairs(list) do if c.get_item_count(it.item) > 0 then order[#order + 1] = c end end
        for _, c in ipairs(list) do if c.get_item_count(it.item) == 0 then order[#order + 1] = c end end
        for _, c in ipairs(order) do
          if want <= 0 then break end
          local n = math.min(want, room(c, it.item, taken))
          if n > 0 then
            placed[#placed + 1] = {item = it.item, count = n, chest = c}
            local t = taken[c.unit_number] or {}
            t[it.item] = (t[it.item] or 0) + n
            taken[c.unit_number] = t
            want = want - n
          end
        end
      end
      if want > 0 then left[#left + 1] = {item = it.item, count = want} end
    end
    return placed, left
  end

  -- Of `chests` (entities), the ones to visit for `want` ({[item] = count}), fewest stops first: each stop is the chest that can give the
  -- most of the kinds still wanted, the nearest (to where the last stop left it, first the engineer) among equals. Chests that give
  -- nothing wanted are left out. Nothing is moved.
  function M.take_order(rec, chests, want)
    local remaining = {}
    for item, n in pairs(want) do if n > 0 then remaining[item] = n end end
    local pool = {}
    for _, c in ipairs(chests) do if c and c.valid and c.unit_number then pool[#pool + 1] = c end end
    local out, at = {}, rec.entity.position
    while next(remaining) do
      local best, best_score, best_d
      for _, c in ipairs(pool) do
        local score = 0
        for item in pairs(remaining) do if c.get_item_count({name = item, quality = "normal"}) > 0 then score = score + 1 end end
        local d = util.distance(at, c.position)
        if score > 0 and (not best or score > best_score or (score == best_score and (d < best_d or (d == best_d and c.unit_number < best.unit_number)))) then
          best, best_score, best_d = c, score, d
        end
      end
      if not best then break end
      out[#out + 1] = best
      at = best.position
      for i, c in ipairs(pool) do if c == best then table.remove(pool, i) break end end
      for item, n in pairs(remaining) do
        local left = n - best.get_item_count({name = item, quality = "normal"})
        remaining[item] = left > 0 and left or nil
      end
    end
    return out
  end
end

return P
