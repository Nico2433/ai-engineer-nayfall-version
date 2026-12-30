-- The getting's turn at the force's production (autopilot_acquire's get_items).

local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local put_away = require("scripts.core.put_away")
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- get_items' turn at the force's production (base_supply.lua, its map setting on): what's short of `list`
-- itself, then the hand-crafted intermediates it's made of, then its raw materials (`raw`, by name), the
-- first the base has past its floors becomes one trip (a `supply` job), then the build order decides again.
-- Nil, why while the base is still being looked through; nil, nil when it has none of them.
function P.from_base(rec, list, raw, own, by)
  local e = rec.entity
  local main = e.get_main_inventory()
  local order, seen = {}, {}
  local function add(name, n)
    if n > 0 and not seen[name] and prototypes.item[name] and not (own and own(name) >= n) then
      seen[name] = true
      order[#order + 1] = {name, n}
    end
  end
  for _, item in ipairs(list) do add(item[1], item[2] - e.get_item_count(item[1])) end
  -- (Intermediates counted as plan_crafts does: what's held is used first.)
  for _, mid in ipairs(handcraft.expand(e, list, {depth = 9}).mid) do add(mid[1], mid[2]) end
  local names = sorted.keys(raw)
  for _, name in ipairs(names) do add(name, raw[name]) end
  if #order == 0 then return nil end
  for _, want in ipairs(order) do
    if not main or main.get_insertable_count({name = want[1], quality = "normal"}) > 0 then
      -- (What an order put away is left there by its own works.)
      local kept = {}
      for unit, at in pairs(not by and rec.put_away or {}) do
        if at.chest.valid and put_away.holds(rec, at.chest, want[1]) then kept[unit] = true end
      end
      local src, scanning = M.base.find(rec, want[1], "normal", want[2], kept)
      if scanning then return nil, "looking through the base for " .. order[1][1] end
      if src then
        -- (`all`: the whole of it, for one that goes round several sources in one errand.)
        -- (A line's few coal a stop: along the belt in one go.)
        local along = src.kind == "line"
        return {kind = "supply", args = {item = want[1], count = along and want[2] or math.min(want[2], src.avail), trips = not along and 1 or nil, all = want[2],
            from = not along and {x = src.entity.position.x, y = src.entity.position.y, unit = src.unit} or nil},
          describe = "taking " .. want[1] .. " from the base"}
      end
    end
  end
end

function P.init(facade) M = facade end
return P
