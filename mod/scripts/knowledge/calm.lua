-- How near an enemy has to be to matter, by what is to be done where it stands: the one place for these radii (tiles). What the
-- vanilla enemies reach, read from their prototypes, to size them against: a biter or spitter sees 30 and runs 9 to 18 tiles a
-- second; a spitter shoots 13 to 16; a worm 25, 30, 38 or 48. A new question is a new name here, with what its size covers.
local M = {}

M.stuck = 30 -- (walking, stuck) it gives the walk up sooner: within a biter's sight, they are on their way
M.turret = 35 -- a turret is reloaded or upgraded, and the turrets that fight beside it: past a biter's sight, short of a big worm
M.gear = 45 -- crafting, fetching, loading its own gun: 10 past a turret's, so there is time to finish; short of a behemoth worm
M.shelter = 40 -- (lightning) it goes for the rod's cover only with nothing this near
M.replace = 40 -- a mined-out or worn machine is replaced
M.turn_back = 40 -- a trip it started by itself turns back
M.chase = 40 -- enemies on it: a fetch or restock toward them is left off
M.mine = 24 -- a mine job stops: biters that see it, two seconds off
M.take = 48 -- it takes what it came for and goes on: nests and worms too, up to a behemoth worm's reach
M.corpse = 50 -- (walking through) no trip to the corpse past this: a herd 40 off the way is no way in
M.withdraw = 60 -- it leaves the fight: the widest a fight looks
M.stand = 75 -- a turret is to stand: a behemoth worm's reach and what danger keeps beyond it, and the spot search round the place
M.give_back = 80 -- the kit is given back to the chest: nothing is urgent about it, so only when all is quiet

return M
