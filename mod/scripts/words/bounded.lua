local M = {}

-- What a refusal of a site search adds when it only tried the `tried` tiles of `resource` nearest its start, of `total`: what was
-- looked at, and `how` to have the rest looked at (none for the player: it is the model's call). "" when it tried them all.
function M.bounded(tried, total, resource, how)
  if total <= tried then return "" end
  return " (only the " .. tried .. " " .. resource .. " tiles nearest there were tried, of " .. total .. (how and ("; " .. how) or "") .. ")"
end

return M
