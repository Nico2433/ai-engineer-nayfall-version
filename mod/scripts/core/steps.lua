-- A `steps` job's list: how many it takes, and cutting a longer one.
local M = {}

M.MAX = 20

-- Cuts `steps` to what one job takes. Returns whether any were left out: the rest is for the next job.
function M.cap(steps)
  local partial = #steps > M.MAX
  while #steps > M.MAX do table.remove(steps) end
  return partial
end

-- Ticks before what was left as too dangerous is looked at again: an errand's own clock only spaces the looks, how long a place
-- rests is knowledge/calm's to say, and it lets go as soon as nothing is there.
M.UNSAFE = 300

-- Whether one of the steps a list passed over (`skipped`) was left because the way there was too dangerous.
function M.unsafe(skipped)
  for _, s in ipairs(skipped or {}) do
    if s.walk and s.walk.code == "danger" then return true end
  end
  return false
end

return M
