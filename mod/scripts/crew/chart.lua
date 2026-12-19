-- The engineer reveals the map around itself like a player's character does. A character with no player behind it charts nothing (only
-- radars do), so where no radar reaches the map stayed dark. Every 30 ticks (control.lua) each engineer asks for a chart of the square
-- RADIUS tiles round it when it has moved MOVE tiles since the last one, or every REFRESH ticks standing still (what the game generates
-- there is charted a moment later: AGAIN ticks after land was asked to be generated). The game queues the charting itself, so the cost
-- is one call per engineer per MOVE tiles walked. The map setting `ai-engineer-chart-around-engineers` (default on) turns it off.
-- It asks for the land within GEN chunks to be generated (the engineer has no player to make the game do that).
--
-- RADIUS 64 (two chunks beyond the engineer's own): the game exposes no player charting distance, so this is the value this mod always
-- used. Real-time visibility (the live view) has no API for a character without a player: only the charted map, radars and
-- `reveal_map` entities (a prototype flag, not settable at run time) give it.
local locate = require("scripts.core.where")
local util = require("scripts.core.util")
local M = {}

M.RADIUS = 64
M.MOVE = 32
-- Chunks round the engineer asked to be generated (the cost of exploring, not of charting: measured with `cargo xtask test defense`
-- CASE=perfchart, 2 chunks cost about three times what 1 does in a heavy modpack; charting 64 tiles costs nothing measurable).
M.GEN = 1
local REFRESH = 600
local AGAIN = 120

function M.on()
  return settings.global["ai-engineer-chart-around-engineers"].value == true
end

local function step(rec)
  local e = rec.entity
  if not (e and e.valid) then return end
  local c = rec.chart or {}
  rec.chart = c
  local moved = not c.at or c.surface ~= e.surface.index or util.distance(c.at, e.position) > M.MOVE
  if not (moved or game.tick >= (c.again or math.huge) or game.tick - (c.tick or 0) >= REFRESH) then return end
  -- Land that isn't generated yet can't be charted: it is generated where the engineer is and charted again a couple of seconds later.
  local fresh = not c.generated or c.surface ~= e.surface.index or util.distance(c.generated, e.position) > M.MOVE / 2
  fresh = fresh and M.GEN > 0
  if fresh then
    e.surface.request_to_generate_chunks(e.position, M.GEN)
    c.generated = {x = e.position.x, y = e.position.y}
  end
  local r = M.RADIUS
  e.force.chart(e.surface, {{e.position.x - r, e.position.y - r}, {e.position.x + r, e.position.y + r}})
  c.tick, c.surface = game.tick, e.surface.index
  if moved then c.at = {x = e.position.x, y = e.position.y} end
  c.again = fresh and game.tick + AGAIN or nil
end

function M.tick()
  if not M.on() then return end
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if not locate.aboard(rec) then step(rec) end
  end
end

return M
