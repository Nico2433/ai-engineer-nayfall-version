-- Sorted views of tables: the order every prototype scan and every decision over a table's keys uses (never `pairs`). Pure.
local M = {}

-- The keys of `t`, sorted.
function M.keys(t)
  local out = {}
  for k in pairs(t) do out[#out + 1] = k end
  table.sort(out)
  return out
end

-- Adds `v` to the list `t[k]`, made on its first one.
function M.push(t, k, v)
  local list = t[k]
  if not list then list = {}; t[k] = list end
  list[#list + 1] = v
end

return M
