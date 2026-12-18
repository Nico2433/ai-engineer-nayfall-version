-- Table copies. Pure.
local M = {}

-- A new table with the same keys and values (not nested ones, no metatable).
function M.shallow(t)
  local c = {}
  for k, v in pairs(t) do c[k] = v end
  return c
end

return M
