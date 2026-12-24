-- Job part, gathering: mining what is short before a place/insert/give job (runs a mine job inside another).
local shared = require("scripts.job.jobs_shared")
local kinds = shared.kinds
local util = require("scripts.core.util")
local jobs_find = require("scripts.job.jobs_find")
local sources = require("scripts.knowledge.sources")
local jobs_policy = require("scripts.job.jobs_policy")
local too_much_by_hand = jobs_policy.too_much_by_hand

local P = {}

-- Short of something that can be mined by hand (wood, stone, coal, ore), place, insert and give mine it
-- first, so "put 10 wood in the chest" or "get me 10 wood" is one job. Returns whether it will.
-- `home`: where the items go (the building, the owner), so it mines what's on the way there.
local function start_gathering(rec, job, item, wanted, home)
  local short = wanted - rec.entity.get_item_count(item)
  -- (What can be mined by hand somewhere in the game isn't gone after where there is none: another planet's ruins give cable.)
  if short > 0 and prototypes.item[item] and sources.hand_near(rec.entity.surface, item, home and util.pos(home) or rec.entity.position)
      and not too_much_by_hand(rec, item, short) then
    job.gather = kinds.mine.start(rec, {name = item, count = short, home = home and util.pos(home)})
    return true
  end
  return false
end

-- Advances the gathering; true once it's done (or there was none). Once some items were delivered
-- (job.done), running out of sources ends the gathering (job.exhausted) instead of failing the job.
local function gathered(rec, job)
  if not job.gather then return true end
  local ok, mined = pcall(kinds.mine.tick, rec, job.gather)
  if not ok then util.unexpected("gathering", mined) end
  if not ok then
    if (job.done or 0) == 0 then error(mined, 0) end
    job.gather, job.exhausted, job.walk = nil, true, nil
    return true
  end
  if not mined then return false end
  job.gather, job.mined, job.walk = nil, (job.mined or 0) + (mined.mined or 0), nil
  if mined.note then job.exhausted = true end
  return true
end

P.gathered = gathered
P.start_gathering = start_gathering

return P
