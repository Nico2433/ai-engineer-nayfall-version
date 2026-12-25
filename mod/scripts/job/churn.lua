-- A build that goes through, yet puts a part down where the same one was put down TIMES times in WITHIN: what it builds
-- doesn't stay, and counting failures never sees it. Counted as every part goes down, whoever's build order it is (a goal's,
-- a hung block's, keep-busy's); an order of the owner's or the model's own may repeat itself.
local M = {}

local TIMES, WITHIN = 5, 10 * 3600

local function spot(entity) return entity.name .. " at " .. entity.position.x .. "," .. entity.position.y end

-- jobs' place (jobs.on_placed). (What fire takes out goes back again and again in an attack: turrets and rebuilding aren't counted.)
function M.placed(rec, entity)
  local job = rec.job
  local auto = job and job.auto
  if not (job and (auto or job.block)) or auto and (auto.works or auto.fix == "turrets") then return end
  local now = game.tick
  local key = spot(entity)
  rec.placed = rec.placed or {}
  for k, x in pairs(rec.placed) do if now - x.tick > WITHIN then rec.placed[k] = nil end end
  local x = rec.placed[key] or {n = 0, tick = now}
  rec.placed[key], x.n = x, x.n + 1
  if x.n >= TIMES then job.churned = key end
end

-- A part destroyed is put back as often as it takes.
function M.died(entity)
  local key = spot(entity)
  for _, rec in pairs(storage.engineers) do if rec.placed then rec.placed[key] = nil end end
end

-- A job that ends: the words for why it didn't go through after all, or nil.
function M.judge(rec, job, ok)
  if not (ok and job.churned) then return nil end
  rec.placed[job.churned] = nil
  return "the " .. job.churned .. " was put down " .. TIMES .. " times and never stayed"
end

return M
