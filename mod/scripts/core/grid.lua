-- The hands' moves on an equipment grid: a piece out of it into an inventory, a piece from an inventory into it, and its
-- burners fuelled. (What should be in a grid is combat/defense_equipment.lua's.)
local util = require("scripts.core.util")
local proto = require("scripts.core.proto")

local M = {}

local function read(eq, field)
  local ok, v = pcall(function() return eq[field] end)
  if ok then return v end
  return nil
end

function M.quality_name(q) return type(q) == "string" and q or (q and q.name) or "normal" end

-- The item a fitted piece is.
function M.item_of(q) return q.prototype.take_result and q.prototype.take_result.name or q.name end

-- Burners in a grid (a portable generator that burns something) kept fuelled from `inv`.
function M.refuel(grid, inv)
  local put = {}
  for _, q in ipairs(grid.equipment) do
    local b = read(q, "burner")
    if b and b.inventory.is_empty() then
      local name, quality = proto.held_fuel(inv, b.fuel_categories)
      if name then
        local n = math.min(inv.get_item_count{name = name, quality = quality}, 10)
        local got = util.move_items(inv, b.inventory, name, quality, n)
        if got > 0 then put[#put + 1] = name .. " x" .. got end
      end
    end
  end
  return put
end

-- Takes piece `q` out of `grid` into `inv` (the caller has made room), with what its own burner holds. (LuaEquipmentGrid moves no stack:
-- take returns what came out and it is inserted; quality stays, the charge doesn't, which is why what stays is moved instead.)
function M.take_to(grid, q, inv)
  local burner = read(q, "burner")
  for _, held in ipairs(burner and {burner.inventory, burner.burnt_result_inventory} or {}) do
    for i = 1, #held do
      local st = held[i]
      if st.valid_for_read then
        local n = inv.insert(st)
        if n >= st.count then st.clear() else st.count = st.count - n end
      end
    end
  end
  local got = grid.take{equipment = q}
  if got then inv.insert{name = got.name, count = got.count or 1, quality = got.quality} end
  return got
end

-- Moves piece `q` of `grid` to `position`; whether it went.
function M.move(grid, q, position) return grid.move{equipment = q, position = position} end

-- Puts one `item` (equipment `eq`) of `quality` from `inv` into `grid`: out of the inventory first, so nothing is put that isn't there,
-- and back when the grid takes none. (put takes no stack: there is no transfer into a grid.) Returns the piece, or nil.
function M.put_from(grid, inv, item, eq, quality, position)
  if inv.remove{name = item, count = 1, quality = quality} == 0 then return nil end
  local q = grid.put{name = eq, quality = quality, position = position}
  if not q then inv.insert{name = item, count = 1, quality = quality} end
  return q
end

return M
