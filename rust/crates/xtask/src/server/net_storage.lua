local function bad(t, seen)
  for k, v in pairs(t) do
    local kind = type(v)
    if kind == "function" then return tostring(k), "a function" end
    if kind == "table" and not seen[v] then
      seen[v] = true
      if getmetatable(v) then return tostring(k), "a table with a metatable" end
      local at, what = bad(v, seen)
      if what then return tostring(k) .. "." .. at, what end
    end
  end
end
script.on_nth_tick(7, function()
  local at, what = bad(storage, {})
  if what then error("storage holds " .. what .. ": storage." .. at) end
end)
rcon.print("net")
