-- What a block's build gets and places (block_build.lua calls it): the ghosts it has the engineer build, tried again while
-- some are left, and the parts its taps into the bus take.
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local tasks = require("scripts.job.tasks")
local jobs = require("scripts.job.jobs")

local P = {}
local blocked, doing -- (block_build's, given by init)
function P.init(hooks) blocked, doing = hooks.blocked, hooks.doing end

P.TRIES = 5 -- jobs started again for what one left unbuilt
local TRIES = P.TRIES
local RETRY = 600 -- ticks between them
local PARTS_RETRY, PARTS_WAIT = 120, 36000 -- ticks between two looks for the taps' parts, and without one more of them
local CHEST_SLOTS = 10

-- The item that places `name`.
function P.item_of(name)
  local place = prototypes.entity[name].items_to_place_this
  return place and place[1] and place[1].name or name
end

local item_of = P.item_of

-- An order of the owner's or the AI's, running or queued, or an order waiting for its drills: the block waits. Autopilot's
-- own jobs give way, as they do to a queued task.
function P.ordered(rec)
  if rec.starter or rec.held_order or (rec.job and not rec.job.auto) then return true end
  local q = tasks.list(rec.id)
  if q.paused then return false end
  for _, t in ipairs(q.tasks or {}) do
    if t.status == "queued" then return true end
  end
  return false
end

function P.start_job(b, rec, kind, args)
  local ok, err = pcall(jobs.start, rec, kind, args, {block = b.id})
  if not ok then util.unexpected("job " .. kind, err) end
  if ok then return end
  if type(err) ~= "table" or not err.expected then error(err, 0) end
  b.job_error = err.message
end

local ordered, start_job = P.ordered, P.start_job

-- The `build` phase: the ghosts built by hand, then each machine given its recipe.
function P.build(b, rec)
  if ordered(rec) then return end -- ours, or an order that came in between: the ghosts wait
  local left = {}
  for _, g in ipairs(b.ghosts) do
    if g.valid then left[#left + 1] = g end
  end
  if left[1] then
    -- (Tries are of a job that built nothing.)
    if b.left_at and #left < b.left_at then b.tries = 0 end
    if b.tried and game.tick - b.tried < RETRY then return end
    if b.tries >= TRIES then
      local count, parts = {}, {}
      for _, g in ipairs(left) do count[g.ghost_name] = (count[g.ghost_name] or 0) + 1 end
      for _, name in ipairs(sorted.keys(count)) do parts[#parts + 1] = count[name] .. " " .. name end
      return blocked(b, #left .. " of the block's ghosts aren't built after " .. TRIES .. " tries: " .. table.concat(parts, ", ") ..
        " still to place" .. (b.job_error and (" (" .. b.job_error .. ")") or "") ..
        ". What stands stays. Bring them (to a chest you give me) and resume this goal: it goes on from there")
    end
    b.tries, b.tried, b.left_at = b.tries + 1, game.tick, #left
    local at = left[1].position
    return start_job(b, rec, "ghosts", {x = at.x, y = at.y, radius = 64, only = left, goal = b.goal_id, blueprint = {name = b.goal, ghosts = #left}})
  end
  -- Every ghost is gone: built, or taken away.
  local surface = rec.entity.surface
  for _, t in ipairs(b.todo) do
    local built = surface.find_entity(t.name, t.position)
    if not built then return blocked(b, "the " .. t.name .. " at " .. geometry.short_text(t.position) .. " isn't there: its ghost was taken away") end
    if built.type == "container" then built.get_inventory(defines.inventory.chest).set_bar(CHEST_SLOTS + 1) end
    if t.recipe then built.set_recipe(t.recipe) end
  end
  b.ghosts, b.tries, b.tried, b.job_error = nil, 0, nil, nil
  b.phase = "taps"
end

-- Whether the taps' parts were short and aren't to be looked for again yet: nothing of the taps is planned until then.
function P.awaiting(b)
  return b.waiting ~= nil and b.tried ~= nil and game.tick - b.tried < PARTS_RETRY
end

-- What the taps are made of, got as a ghost's part is: held, crafted, from the given chests or the base. True while some is missing.
function P.taps_parts(b, rec, plan)
  local need, missing, short = {}, {}, 0
  for _, name in ipairs(sorted.keys(plan.items)) do
    local item, n = item_of(name), plan.items[name]
    need[#need + 1] = {item, n}
    local lack = n - rec.entity.get_item_count(item)
    if lack > 0 then missing[#missing + 1], short = lack .. " more " .. item, short + lack end
  end
  if short == 0 then
    b.waiting, b.short, b.short_since, b.tried = nil, nil, nil, nil
    return false
  end
  local lack = table.concat(missing, ", ")
  b.waiting = "the taps need " .. lack
  if not b.short or short < b.short then b.short, b.short_since = short, game.tick end
  if b.tried and game.tick - b.tried < PARTS_RETRY then return true end
  b.tried = game.tick
  if game.tick - b.short_since > PARTS_WAIT then
    blocked(b, "NO_MATERIAL: the block stands, its taps into the bus need " .. lack .. " and I can't get them" ..
      (b.job_error and (" (" .. b.job_error .. ")") or "") .. ". Bring them (to a chest you give me) and resume this goal: it goes on from there")
    return true
  end
  doing(b, "getting the parts to connect it to the bus: " .. lack)
  local ok, action, why = pcall(jobs.get_items, rec, need, "connecting the block")
  if not ok then
    util.unexpected("block " .. b.goal .. ": the taps' parts", action)
    action, why = nil, type(action) == "table" and action.message or tostring(action)
  end
  b.job_error = why
  if action then start_job(b, rec, action.kind, action.args) end
  return true
end

return P
