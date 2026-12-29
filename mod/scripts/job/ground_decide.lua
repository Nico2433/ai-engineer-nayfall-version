-- What keeps a building from standing on a spot, from facts alone: no game, no storage, no require. job/ground gathers them.
-- f: {mod = why this map's mods would remove it, goal = the goal's hold on the spot (ahead = a part of it still goes here), tower = in a planting area, things = {{type, name, unit = it has a unit number, ours = this engineer built it, touched = a player did since, base = the base
-- runs on it, goal = a goal's part,
-- kept = a chest with a role or with something in it, crop = a plant of a farm of this engineer's that isn't cleared for this part}, ...} on the spot, water = water lies in it, refused = the game said no to it, laying = a tile's ghost that lies under it}
local D = {}
-- What drives, walks or flies.
local PASSES = {character = true, unit = true, ["spider-unit"] = true, ["segmented-unit"] = true, segment = true, car = true,
  ["spider-vehicle"] = true, ["combat-robot"] = true, ["construction-robot"] = true, ["logistic-robot"] = true}
-- A row is what the building is for; a cell of it is where the askers differ.
D.ROWS = {
  -- a goal's own part: what the building collides with, asked of the game alone; one of its kind on the very spot is an upgrade
  goal = {find = "collides", gate = "engine", upgrade = true, passes = true, clears = true},
  -- one building somebody asked for: all it collides with but ore, the engineer and whoever stands there too
  order = {find = "collides", all = true, mod = true, goal = "ahead", gate = "manual", laying = true},
  -- a ghosts order: a layout somebody drew; nothing there is looked at
  ghosts = {mod = true, goal = true, tower = true},
  -- keep-busy, putting back: anything in its box, asked of util.can_build
  works = {find = "box", gate = "build", mine = true, keeps = true, passes = true, numbered = true, clears = true},
  blueprint = {find = "collides", water = true, laying = true}, -- words for a spot the game refused
}
-- Whether it is this engineer's to move: what it built and no player touched, but what the base runs on, a goal's part and a chest
-- that is somebody's or holds something (keep-busy's own works' chest may hold what it likes).
function D.movable(t) return t.ours and not (t.touched or t.base or t.goal or t.kept) or false end
local function kind(t, r)
  if r.clears and t.type == "plant" and not t.crop then return "cleared" end
  if r.passes and PASSES[t.type] then return "passes" end
  if r.mine and D.movable(t) then return "moves" end
  return "stays"
end
-- Gives {cleared, passes, moves, stays: the things by what becomes of them; by: the first that stays; things: all, as found;
-- no: a code, or nil; refused, laying: as gathered}.
function D.decide(f, row)
  local out = {cleared = {}, passes = {}, moves = {}, stays = {}, things = f.things or {}}
  local r = D.ROWS[row]
  for _, t in ipairs(out.things) do
    local k = kind(t, r)
    out[k][#out[k] + 1] = t
    if k == "stays" and (t.unit or not r.numbered) then out.by = out.by or t end
  end
  out.goal = f.goal
  out.refused, out.laying = f.refused, f.laying
  out.mod = f.mod
  out.no = f.mod and "mod" or f.goal and (r.goal ~= "ahead" or f.goal.ahead) and "goal" or f.tower and "tower" or out.by and "taken" or out.moves[1] and "moves" or f.water and "water" or f.refused and "refused" or nil
  return out
end
return D
