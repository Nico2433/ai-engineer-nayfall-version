-- What each line of a read bus has to spare, measured: PROBE plain belts of a line are watched over some ticks and the items
-- that newly show on them counted (an item keeps its unique_id on belts). Call `step` at least every `every` ticks until it
-- returns true, then `result`. The meter holds plain values and entities only, so it can live in the save.
local bus_read = require("scripts.production.bus_read")

local M = {}

local PROBE = 4 -- belts in a row watched on each line
local TICKS = 600 -- game ticks watched
local FULL = 0.95 -- of capacity: a lane that carries it has nothing to spare

-- PROBE plain belts in a row on line `l`, nearest the point the bus was read at.
local function probe(surface, bus, l)
  local row = {}
  local function belt(i)
    local p = bus_read.center(bus, i, l.offset)
    local e = surface.find_entities_filtered{type = "transport-belt", position = p, limit = 1}[1]
    if e and e.direction == bus.dir * 4 then return e end
  end
  for d = 0, l.to - l.from do
    for _, i in ipairs({d, -d - 1}) do
      if i >= l.from and i + PROBE - 1 <= l.to then
        row = {}
        for k = 0, PROBE - 1 do
          local e = belt(i + k)
          if not e then break end
          row[#row + 1] = e
        end
        if #row == PROBE then return row end
      end
    end
  end
end

function M.start(surface, bus)
  local m = {t0 = game.tick, lines = {}}
  local fastest = 0
  for n, l in ipairs(bus.lines) do
    fastest = math.max(fastest, l.speed)
    m.lines[n] = {belts = probe(surface, bus, l), speed = l.speed, lanes = {{new = 0, moved = false}, {new = 0, moved = false}}}
  end
  -- (An item crosses the probe in PROBE / speed ticks: looked at twice as often, none goes by unseen.)
  m.every = math.max(1, math.floor(PROBE / fastest / 2))
  return m
end

-- The items on one lane of the probe: {[unique_id] = place along the probe}.
local function seen(belts, lane)
  local out = {}
  for k, e in ipairs(belts) do
    for _, item in ipairs(e.get_transport_line(lane).get_detailed_contents()) do out[item.unique_id] = k + item.position end
  end
  return out
end

function M.step(m)
  local now = game.tick
  if m.last == now then return false end
  for _, line in ipairs(m.lines) do
    for _, e in ipairs(line.belts or {}) do
      if not e.valid then line.belts = nil break end
    end
    if line.belts then
      for lane, state in ipairs(line.lanes) do
        local there = seen(line.belts, lane)
        local count = 0
        for id, place in pairs(there) do
          count = count + 1
          if state.before then
            local was = state.before[id]
            if not was then state.new = state.new + 1
            elseif math.abs(was - place) > 0.01 then state.moved = true end
          end
        end
        state.before, state.items = there, count
      end
    end
  end
  m.first = m.first or now
  m.last = now
  return now - m.first >= TICKS
end

-- Per line: {lanes = {{state, per_s, left_per_s, sure}}, left_per_s} (nil lanes: it couldn't be watched, with why).
-- `state`: "empty", "backed up" (items that don't move), "flowing" or "full". `left_per_s` is what could still be taken:
-- for a backed-up lane at most its capacity less what passes (what feeds it isn't seen), else nothing.
function M.result(m)
  local out = {}
  local seconds = m.last and (m.last - m.first) / 60 or 0
  for n, line in ipairs(m.lines) do
    if not line.belts or seconds <= 0 then out[n] = {why = "no " .. PROBE .. " plain belts in a row to watch"}
    else
      local lane_cap = bus_read.capacity(line.speed) / 2
      local r = {lanes = {}, left_per_s = 0}
      for lane, s in ipairs(line.lanes) do
        local per_s = s.new / seconds
        local x = {per_s = per_s, left_per_s = 0, sure = "measured"}
        if (s.items or 0) == 0 and s.new == 0 then x.state = "empty"
        elseif per_s >= FULL * lane_cap then x.state = "full"
        elseif not s.moved or s.items >= FULL * PROBE * 4 then
          -- (Standing, or packed: there is more behind than is taken.)
          x.state, x.left_per_s, x.sure = "backed up", math.max(0, lane_cap - per_s), "at most"
        else x.state = "flowing" end
        r.lanes[lane] = x
        r.left_per_s = r.left_per_s + x.left_per_s
      end
      out[n] = r
    end
  end
  return out
end

return M
