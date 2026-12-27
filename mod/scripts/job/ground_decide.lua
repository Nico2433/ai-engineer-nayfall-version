-- What keeps a building from standing on a spot, from facts alone: no game, no storage, no require. job/ground gathers them.
-- f: {things = {{type, name}, ...} on the spot, water = water lies in it, refused = the game said no to it}
local D = {}
-- A row is what the building is for; a cell of it is where the askers differ.
D.ROWS = {
  blueprint = {find = "collides", water = true}, -- words for a spot the game refused
}
-- Gives {cleared, passes, moves, stays: the things by what becomes of them; by: the first that stays; things: all, as found;
-- no: a code, or nil}.
function D.decide(f, _)
  local out = {cleared = {}, passes = {}, moves = {}, stays = {}, things = f.things or {}}
  for _, t in ipairs(out.things) do
    out.stays[#out.stays + 1] = t
    out.by = out.by or t
  end
  out.no = out.by and "taken" or f.water and "water" or f.refused and "refused" or nil
  return out
end
return D
