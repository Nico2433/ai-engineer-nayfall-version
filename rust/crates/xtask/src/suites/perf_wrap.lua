-- Wraps every function of the mod's own modules (scripts/*, but not util) in a LuaProfiler: calls, accumulated time and each call's time
-- (up to CAP per function). Run through `/sc __ai-engineer-nayfall__`; the data stays in package.loaded.__perf.
-- With `P.now` a table (bus_proof.rs), each call goes there instead: {function's number, its caller's, its time}; `P.at` is who runs.
local CAP = 30000
local P = package.loaded.__perf
if P then return rcon.print("already") end
P = {keys = {}, ticks = 0, at = 0}
package.loaded.__perf = P
local by_key = {}
local function newrec(key, line)
  local rec = {key = key, calls = 0, acc = helpers.create_profiler(true), list = {}, line = line}
  rec.acc.reset()
  rec.acc.stop()
  P.keys[#P.keys + 1] = rec
  rec.i = #P.keys
  by_key[key] = rec
  return rec
end
local function note(rec, from, p)
  P.at = from
  rec.calls = rec.calls + 1
  if P.now then P.now[#P.now + 1] = {rec.i, from, p} return end
  rec.acc.add(p)
  if #rec.list < CAP then rec.list[#rec.list + 1] = p end
end
local function wrap(mod, name, t, k, f)
  local key = mod .. "." .. k
  local line
  local ok, info = pcall(function() return debug.getinfo(f, "S") end)
  if ok and info then line = (info.short_src or "?") .. ":" .. tostring(info.linedefined) end
  local rec = newrec(key, line)
  local function done(p, from, ...)
    p.stop()
    note(rec, from, p)
    return ...
  end
  t[k] = function(...)
    local from = P.at
    P.at = rec.i
    local p = helpers.create_profiler()
    return done(p, from, f(...))
  end
end
local n = 0
-- (A facade and its parts are one table: wrapped once, under the first name.)
local names, seen = {}, {}
for name in pairs(package.loaded) do if type(name) == "string" then names[#names + 1] = name end end
table.sort(names, function(a, b) return a:gsub("%.lua$", "") < b:gsub("%.lua$", "") end)
for _, name in ipairs(names) do
  local t = package.loaded[name]
  if type(t) == "table" and not seen[t] and name:find("scripts[/.]") and not name:find("scripts[/.]util$") and name ~= "__perf" then
    seen[t] = true
    local short = name:gsub("^.*scripts[/.]", ""):gsub("%.lua$", "")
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
          local from = P.at
          P.at = rec.i
          local p = helpers.create_profiler()
          local r = f(req)
          p.stop()
          note(rec, from, p)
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
