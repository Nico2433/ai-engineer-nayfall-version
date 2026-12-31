local M = {}

-- What a refusal of a site search adds when it only tried the `tried` tiles of `resource` nearest its start, of `total`: what was
-- looked at, and `how` to have the rest looked at. "" when it tried them all.
function M.bounded(tried, total, resource, how)
  if total <= tried then return "" end
  return " (only the " .. tried .. " " .. resource .. " tiles nearest there were tried, of " .. total .. "; " .. how .. ")"
end

-- What to do next, as its reader can: the model has a call to make, a player pings the spot.
function M.next_step(to, call, ping) return to == "player" and ping or call end

return M
