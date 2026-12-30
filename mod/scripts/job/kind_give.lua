-- Job part, job kind give (items to the owner), its plan and tick.
local words = require("scripts.words.init")
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local kinds = shared.kinds
local util = require("scripts.core.util")
local crafts = require("scripts.crew.crafts")
local handcraft = require("scripts.core.handcraft")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_policy = require("scripts.job.jobs_policy")
local from_patch, person, person_arg, short_note = jobs_policy.from_patch, jobs_policy.person, jobs_policy.person_arg, jobs_policy.short_note
local jobs_gather = require("scripts.job.jobs_gather")
local gathered, start_gathering = jobs_gather.gathered, jobs_gather.start_gathering
local jobs_making = require("scripts.job.jobs_making")
local obtain = require("scripts.job.obtain")
local BIG_DRILLS, BIG_ORDER, drill_fed, smelted_from, start_making, wait_for_drills = jobs_making.BIG_DRILLS, jobs_making.BIG_ORDER, jobs_making.drill_fed, jobs_making.smelted_from, jobs_making.start_making, jobs_making.wait_for_drills
local in_store = jobs_making.in_store

local P = {}

local kind_give = {
  start = function(rec, args)
    if not prototypes.item[args.item] then util.fail("No item called " .. tostring(args.item) .. "." .. util.did_you_mean(args.item)) end
    -- (Who asked is decided now and kept in the job, and in every order made from it, even as "owner": the speaker may lapse later.)
    local player = person_arg(rec, args, true)
    local there, label, why = person(rec, player, true)
    why = why and words.say(why)
    if not there then util.fail((label or "Your owner") .. " " .. why .. ", so can't take it") end
    local have = rec.entity.get_item_count(args.item)
    local job = {item = args.item, count = args.count, player = player, label = label,
      describe = "giving " .. args.item .. " to " .. (label or "you")}
    -- In order: what machines and chests nearby have, mining what's mined by hand, else making it.
    if jobs_making.no_drills(rec, {item = args.item, no_drills = args.no_drills}) then args.drills_ready = true end
    job.made, job.drills_ready = args.made, args.drills_ready
    -- The engineer's own buildings and the chests given to it, then the force's production (never waiting at
    -- its machines), then the rest is planned (job/obtain).
    -- (Without a count, what it is crafting of it.)
    local want = args.count or have == 0 and math.ceil(crafts.queued(rec, args.item)) or 0
    local ask = {item = args.item, need = want - have, drills_ready = args.drills_ready}
    if have < want and not args.made and obtain.some(rec, ask) then
      obtain.start(rec, job, ask)
      job.plan_args = {item = args.item, count = args.count, drills_ready = args.drills_ready}
      job.describe = "taking " .. args.item .. " from the base for " .. (label or "you")
      return job
    end
    M.give_plan(rec, job, args)
    return job
  end,
  tick = function(rec, job)
    if job.direct and M.order_pickup(rec, job) then return nil end
    if job.obtain then
      if not obtain.tick(rec, job) then return nil end
      job.describe = "giving " .. job.item .. " to " .. (job.label or "you")
      if rec.entity.get_item_count(job.item) < (job.count or 1) then
        M.give_plan(rec, job, job.plan_args)
        return nil
      end
    end
    local out = M.give_tick(rec, job)
    if out then out.not_taken, out.lacks = job.not_taken, job.why end
    return out
  end,
}

-- The rest of give's start: mined, made, or drills first.
function M.give_plan(rec, job, args)
  local player, label = job.player, job.label
  local have = rec.entity.get_item_count(args.item)
  do
    local short = args.count and have < args.count
    -- (Said in the result: what it left alone although it had to dig or make.)
    job.not_taken = short and M.not_taken(rec, args.item, args.count - have) or nil
    local to, _, why = person(rec, player, true)
    why = why and words.say(why)
    if not to then util.fail((label or "Your owner") .. " " .. (why or "isn't here") .. ", so can't take it") end
    if start_gathering(rec, job, args.item, args.count or (have > 0 and have or 10), to.position) then
      job.count = job.count or 10
      job.describe = "getting " .. args.item .. " for " .. (label or "you")
    elseif short and not job.made and start_making(rec, job) then
      job.describe = "making " .. args.item .. " for " .. (label or "you")
    elseif job.ores then
      wait_for_drills(rec, job.why, job.ores, {kind = "give", args = {item = args.item, count = args.count, player = player or "owner"}})
    elseif have == 0 then
      -- An item this planet can't give but another does: who can bring it (tools.lua sets import_note).
      local note = M.import_note and M.import_note(rec, args.item, tonumber(args.count) or 10)
      if note then util.fail("Can't give " .. args.item .. ": " .. note) end
      util.fail("No " .. args.item .. " in inventory or nearby, and you can't make it here: " ..
        (job.why or "there's no recipe you can hand-craft") .. (job.not_taken and (". Not taken: " .. job.not_taken) or ""))
    end
  end
end

-- Whether `short` more of `item` is a big order too few drills make, where drills could make it (a patch of
-- it, or of the ore it's smelted from, near home) and the ore for it isn't in store: drills first.
function M.big_order(rec, item, short, drills_ready)
  if drills_ready or short <= BIG_ORDER or drill_fed(rec, item) >= BIG_DRILLS then return false end
  local r = smelted_from(rec, item)
  if not r then return from_patch(item, rec) and true or false end
  local ore, ore_n = handcraft.ore_for(r.prototype, item, short)
  return in_store(rec, ore) < ore_n and from_patch(ore, rec) and true or false
end

-- Give's delivery: collecting and making first, then handing it over.
function M.give_tick(rec, job)
  local e = rec.entity
  do
    if job.making then
      local done = kinds.steps.tick(rec, job.making)
      if not done then return nil end
      local result = done.results[#done.results]
      result.made_first = true
      result.from_base, result.leaves_without, result.from_kit = job.from_base, job.leaves_without, job.from_kit
      return result
    end
    if not gathered(rec, job) then return nil end
    -- Gathered what there was and still short: make the rest.
    if job.count and e.get_item_count(job.item) < job.count and not job.made and not job.tried_making then
      job.tried_making = true
      if start_making(rec, job) then
        job.describe = "making the rest of the " .. job.item
        return nil
      end
      if job.ores then
        wait_for_drills(rec, job.why, job.ores, {kind = "give", args = {item = job.item, count = job.count, player = job.player or "owner"}})
      end
    end
    local character, label, why = person(rec, job.player, true)
    why = why and words.say(why)
    if not character then util.fail((label or "Your owner") .. " " .. why .. ", so nothing was handed over") end
    -- Re-target only when the owner has moved away from the current goal, as follow_me does.
    local goal = job.walk and job.walk.target
    if not goal or util.distance(goal, character.position) > 3 then goal = character.position end
    if not approach(rec, job, goal, 3) then return nil end
    if not e.can_reach_entity(character) then return nil end -- (the engine's own reach, not a radius)
    local have = e.get_item_count(job.item)
    local count = math.min(job.count or have, have)
    if count == 0 then util.fail("No " .. job.item .. " in inventory") end
    local given = util.move_from(e, character, job.item, nil, count)
    if given == 0 then util.fail((label and (label .. "'s") or "Your owner's") .. " inventory is full") end
    return {given = given, item = job.item, mined_first = job.mined, collected_first = job.collected, from_base = job.from_base,
      leaves_without = job.leaves_without, from_kit = job.from_kit, note = short_note(given, job.count, job.item, given < have and "their inventory is full" or "that's all you had and all that was ready nearby")}
  end
end

P.kind_give = kind_give

return P
