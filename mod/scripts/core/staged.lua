-- A lookup table built from prototypes only, a slice a call: what the once-per-load memos share (reach's
-- and sources' indexes, world_facts'), so a caller can spread the build over ticks. The build in progress is
-- module state of the caller's memo: a pure memo, whose result is the same however it was sliced.
local M = {}

-- `stages`: in order, each {list = function(out) (the names, sorted), each = function(out, name)}. Each stage reads only prototypes and
-- what earlier stages put in `out`. `new()` makes `out`, `finish(out)` ends it (its sorts). Returns
-- step(budget): handles about `budget` names (all when nil) and returns `out` once complete, else nil.
function M.new(stages, new, finish)
  local out, done, at, names = nil, nil, 1, nil
  local stage = 1
  local function step(budget)
    if done then return done end
    out = out or new()
    local left = budget
    while stage <= #stages do
      local s = stages[stage]
      if not names then
        names, at = s.list(out), 1
        -- (Listing and sorting the names is work too: after other names in the same call, it ends the call.)
        if budget and left < budget then return nil end
      end
      local last = left and math.min(#names, at + left - 1) or #names
      if left then left = left - (last - at + 1) end
      while at <= last do
        s.each(out, names[at])
        at = at + 1
      end
      if at <= #names then return nil end
      stage, names = stage + 1, nil
      if left and left <= 0 and stage <= #stages then return nil end
    end
    if finish then finish(out) end
    done = out
    return done
  end
  return step
end

return M
