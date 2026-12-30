-- The mod's tool catalog as JSON, for the row that holds suites/mod_catalog.json to it: run from the repo's root.
package.path = "mod/?.lua;" .. package.path

local function json(v)
  if type(v) == "string" then
    return '"' .. v:gsub('[%c"\\]', function(c) return string.format("\\u%04x", c:byte()) end) .. '"'
  end
  if type(v) ~= "table" then return tostring(v) end
  local parts = {}
  if v[1] ~= nil then
    for i, x in ipairs(v) do parts[i] = json(x) end
    return "[" .. table.concat(parts, ",") .. "]"
  end
  -- (An empty table is {}, as the game writes it.)
  for k, x in pairs(v) do parts[#parts + 1] = json(k) .. ":" .. json(x) end
  return "{" .. table.concat(parts, ",") .. "}"
end

io.write(json(require("scripts.core.catalog").list))
