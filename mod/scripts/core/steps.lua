-- A `steps` job's list: how many it takes, and cutting a longer one.
local M = {}

M.MAX = 20

-- Cuts `steps` to what one job takes. Returns whether any were left out: the rest is for the next job.
function M.cap(steps)
  local partial = #steps > M.MAX
  while #steps > M.MAX do table.remove(steps) end
  return partial
end

return M
