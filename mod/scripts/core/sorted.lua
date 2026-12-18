-- Sorted views of tables: the order every prototype scan and every decision over a table's keys uses (never `pairs`). Pure.
local M = {}

-- The keys of `t`, sorted.
function M.keys(t)
  local out = {}
  for k in pairs(t) do out[#out + 1] = k end
  table.sort(out)
  return out
end

return M
