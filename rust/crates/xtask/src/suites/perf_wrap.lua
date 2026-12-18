-- Wraps every function of the mod's own modules (scripts/*, but not util) in a LuaProfiler: calls, accumulated time and each call's time
-- (up to CAP per function). Run through `/sc __ai-engineer-nayfall__`; the data stays in package.loaded.__perf.
local CAP = 30000
local P = package.loaded.__perf
if P then return rcon.print("already") end
P = {keys = {}, ticks = 0}
package.loaded.__perf = P
local by_key = {}
local function newrec(key, line)
  local rec = {key = key, calls = 0, acc = helpers.create_profiler(true), list = {}, line = line}
  rec.acc.reset()
  rec.acc.stop()
  P.keys[#P.keys + 1] = rec
  by_key[key] = rec
  return rec
end
local function wrap(mod, name, t, k, f)
  local key = mod .. "." .. k
  local line
  local ok, info = pcall(function() return debug.getinfo(f, "S") end)
  if ok and info then line = (info.short_src or "?") .. ":" .. tostring(info.linedefined) end
  local rec = newrec(key, line)
  local function done(p, ...)
    p.stop()
    rec.acc.add(p)
    rec.calls = rec.calls + 1
    if #rec.list < CAP then rec.list[#rec.list + 1] = p end
    return ...
  end
  t[k] = function(...)
    local p = helpers.create_profiler()
    return done(p, f(...))
  end
end
local n = 0
for name, t in pairs(package.loaded) do
  if type(name) == "string" and type(t) == "table" and name:find("scripts[/.]") and not name:find("scripts[/.]util$") and name ~= "__perf" then
    local short = name:gsub("^.*scripts[/.]", "")
    local fns = {}
    for k, f in pairs(t) do if type(k) == "string" and type(f) == "function" then fns[#fns + 1] = k end end
    table.sort(fns)
    for _, k in ipairs(fns) do
      if short:find("bridge", 1, true) and k == "handle" then
        -- (One record per op, and per tool for the tool op.)
        local f = t[k]
        t[k] = function(req)
          local key = "handle:" .. tostring(type(req) == "table" and req.op)
          if type(req) == "table" and req.op == "tool" then key = key .. ":" .. tostring(req.name) end
          local rec = by_key[key] or newrec(key, "bridge.lua handle")
          local p = helpers.create_profiler()
          local r = f(req)
          p.stop()
          rec.acc.add(p)
          rec.calls = rec.calls + 1
          if #rec.list < CAP then rec.list[#rec.list + 1] = p end
          return r
        end
      else
        wrap(short, name, t, k, t[k]) n = n + 1
      end
    end
    for _, sub in ipairs({"kinds", "h"}) do
      if type(t[sub]) == "table" then
        for kn, kt in pairs(t[sub]) do
          if type(kt) == "table" then
            for k, f in pairs(kt) do if type(k) == "string" and type(f) == "function" then wrap(short .. "." .. sub .. "." .. kn, name, kt, k, f) n = n + 1 end end
          elseif type(kt) == "function" and type(kn) == "string" then wrap(short .. "." .. sub, name, t[sub], kn, kt) n = n + 1 end
        end
      end
    end
  end
end
script.on_nth_tick(1, function() P.ticks = P.ticks + 1 end)
rcon.print(n)
