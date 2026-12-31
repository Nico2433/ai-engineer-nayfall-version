-- What an engineer isn't to use (`defense arm` without: `rec.defense.without`, {[item] = true}): the list of whoever is being
-- worked on, for as long as that lasts (core/util's pass over the engineers, the tools, what bites it), so that whoever chooses
-- a gun, rounds, armor, a grid piece, a turret or a capsule asks `has` and nobody hands the list round.
local M = {}

local now -- (set only within M.during: nothing is kept between calls, so every peer reads the same)

-- (With nobody told to leave anything out, `fn` is called as it is: no cost, and an error keeps its own way.)
function M.during(rec, fn, ...)
  local before = now
  local d = rec and rec.defense
  local list = d and d.without or nil
  if not (before or list) then return fn(...) end
  now = list
  local out = table.pack(xpcall(fn, M.note_way, ...))
  now = before
  if not out[1] then error(out[2], 0) end
  return table.unpack(out, 2, out.n)
end

-- `fn(thing, event)`, a handler of what happens to a character or the vehicle one drives, as the engineer it is.
function M.on_body(fn)
  return function(thing, event)
    local body = thing
    if thing.valid and thing.type ~= "character" then
      local driver = thing.get_driver()
      body = driver and driver.object_name == "LuaEntity" and driver or thing
    end
    for _, rec in pairs(storage.engineers) do -- (one at most: no order in it)
      if rec.entity == body then return M.during(rec, fn, thing, event) end
    end
    return fn(thing, event)
  end
end

-- (Set by core/util: writes down where an error was thrown, for the log line of whoever catches it in the end.)
function M.note_way(err) return err end

function M.has(name) return now ~= nil and now[name] == true end

-- `names` without those on the list (the list itself when none is: nobody changes it).
function M.of(names)
  if not now then return names end
  local out = {}
  for _, name in ipairs(names) do
    if not now[name] then out[#out + 1] = name end
  end
  return out
end

-- The list, sorted, or nil when nothing is on it.
function M.list()
  local out = {}
  for name in pairs(now or {}) do out[#out + 1] = name end
  table.sort(out)
  return out[1] and out or nil
end

return M
