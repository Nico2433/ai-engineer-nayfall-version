local M = {}

-- A rate kept per minute, said per second (the owner's and the model's unit): `per_s` the number with three significant digits
-- (0.0167, 0.2, 1.5), `rate_text` "0.2/s".
function M.per_s(per_minute) return tonumber(string.format("%.3g", per_minute / 60)) end
function M.rate_text(per_minute) return M.per_s(per_minute) .. "/s" end
-- The same rounded DOWN to three significant digits: a limit said as "ask for at most X/s" must itself pass (rounding to nearest may go over).
function M.per_s_down(per_minute)
  local v = per_minute / 60
  if not (v > 0) then return 0 end
  local scale = 10 ^ (math.floor(math.log(v, 10) + 1e-12) - 2)
  return tonumber(string.format("%.3g", math.floor(v / scale + 1e-9) * scale))
end
function M.rate_text_down(per_minute) return M.per_s_down(per_minute) .. "/s" end

return M
