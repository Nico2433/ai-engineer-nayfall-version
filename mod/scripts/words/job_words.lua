-- The sentences of job/'s reasons (words/init.lua).
-- Where the engine's `no` (job/supply.lua) says `item` lies.
local function lies(r) return r.have .. " " .. r.item .. " in the " .. r.at.name .. string.format(" at (%g,%g): ", r.at.x, r.at.y) end

-- How many of the things destroyed are named.
local NAMED = 8

return {
  -- `things` {name, x, y}: what the vehicle it drove destroyed of its force's.
  vehicle_broke = function(r)
    local said = {}
    for i = 1, math.min(#r.things, NAMED) do
      local t = r.things[i]
      said[i] = t.name .. string.format(" at (%g,%g)", t.x, t.y)
    end
    return "The vehicle destroyed buildings of yours on the way: " .. table.concat(said, ", ") ..
      (#r.things > NAMED and (" and " .. (#r.things - NAMED) .. " more") or "")
  end,
  -- `plant`, `secs`: mining, with only plants near home that are still growing.
  growing = function(r)
    return r.plant .. " near home still growing, ready in " .. r.secs .. " s; call remind_me(seconds=" ..
      math.min(r.secs + 5, 600) .. ") and mine it then"
  end,
  -- `item`, `have`, `at` {name, x, y}: it lies there and isn't fetched.
  death = function(r) return lies(r) .. "the way there is sure death" end,
  put_away = function(r) return lies(r) .. "an order had it put there, so I leave it: take it from there first" end,
  kept = function(r) return lies(r) .. "that chest keeps it for a machine that uses it: take it from there first" end,
}
