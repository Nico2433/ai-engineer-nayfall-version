-- Where an engineer is based and who owns it (pure; reads rec and the game at call time).
local M = {}

-- Where the engineer's things go (home), else where it stands.
function M.home(rec)
  return (rec.auto and rec.auto.home) or rec.entity.position
end

-- Home, else (a fight or a walk back: the engineer moves) the force's spawn position.
function M.home_or_spawn(rec)
  local e = rec.entity
  return (rec.auto and rec.auto.home) or e.force.get_spawn_position(e.surface)
end

-- The player at index `index` (an owner index; 0 is "no player": test engineers), or nil.
function M.player_of(index)
  return index > 0 and game.get_player(index) or nil
end

-- The owner of engineer `rec` as a player, or nil (a test engineer has none; so does a missing record).
function M.owner_player(rec)
  return rec and rec.owner > 0 and game.get_player(rec.owner) or nil
end

-- Whether the engineer is away from any planet's ground: in a cargo pod, or on a space platform. Jobs of the build order, goals, the task queue,
-- corpse trips, upkeep and the tools that work on the ground wait until it is back on a planet (crew/ship.lua keeps `rec.travel`).
function M.aboard(rec)
  if rec.travel then return true end
  local e = rec.entity
  return e ~= nil and e.valid and e.surface.platform ~= nil
end

-- Whether `force` has the ground at (x, y) on its map: the chunk charted, or asked to be charted a moment ago (a headless game
-- with nobody connected never finishes the second: the same ground).
function M.seen_ground(force, surface, x, y)
  local c = {math.floor(x / 32), math.floor(y / 32)}
  return force.is_chunk_charted(surface, c) or force.is_chunk_requested_for_charting(surface, c)
end

return M
