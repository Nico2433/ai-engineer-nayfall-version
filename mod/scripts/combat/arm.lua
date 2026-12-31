-- The job kind `arm`: the list of an arming (what it fetches, then the equip step; a clear's own craft before it arms), run by the steps
-- kind, with its own end. `defense = "arm"` stays on the job: it is what the others ask of it.
-- After equipping, what it still lacks is fetched and made the way `craft` does it, and equipped once more (`M.more`). That is waited for
-- on an order to arm; with another job waiting behind the arming, only the rounds of a gun that hits what is next to it are. Such a wait
-- ends with enemies near, after BOUND at the latest, and as any job: a flight goes over it, a new order replaces it. A rescue arms with what it holds.
local gear = require("scripts.crew.gear_swap")
local util = require("scripts.core.util")
local job_chain = require("scripts.core.job_chain")
local handcraft = require("scripts.core.handcraft")
local gunproto = require("scripts.core.gun_proto")
local crafts = require("scripts.crew.crafts")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")
local shared = require("scripts.combat.defense_shared")
local jobs = require("scripts.job.jobs")

local M = {}

local LONG = 2 * 60 * 60 -- ticks of hand work: what takes more isn't begun by itself
local ROUNDS = 2 -- times it fetches and makes: the second for what the first one's gun or armor turns out to want
local BOUND = 3 * 60 * 60 -- ticks all the fetching and making of one arming may take, whatever it stands behind

local function chased(rec) return shared.kit.chased(rec) end

-- Ticks of hand work in `crafts`, {recipe, count} each.
local function hand_ticks(e, crafted)
  local ticks = 0
  for _, c in ipairs(crafted) do ticks = ticks + prototypes.recipe[c[1]].energy * c[2] * 60 end
  return ticks / handcraft.speed(e)
end

-- Whether `ammo` in `gun` hits what is next to it.
local function close(e, gun, ammo)
  return threat.shot_stats(e.force, gunproto.attack(prototypes.item[gun]), ammo).dead == nil
end

-- The gun it holds that would hit what is next to it and has no rounds, where the gun in its first slot can't: that gun and the rounds
-- to try, best made first; nil when there is no such need.
local function unfed(e)
  local guns, ammo, main = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo), e.get_main_inventory()
  local first = guns[1].valid_for_read and guns[1].name
  if not (first and ammo[1].valid_for_read) or close(e, first, ammo[1].name) then return nil end
  for _, g in ipairs(arms.hand_guns()) do
    if g ~= first and (guns.get_item_count(g) > 0 or main.get_item_count(g) > 0) then
      local cats, rounds, fed = arms.categories(gunproto.attack(prototypes.item[g])), {}, false
      for _, a in ipairs(arms.ammo_list()) do
        if cats[a.category] and not threat.hits_area(a.name) and close(e, g, a.name) then
          fed = fed or e.get_item_count(a.name) > 0
          rounds[#rounds + 1] = a.name
        end
      end
      if fed then return nil end
      if rounds[1] then return g, rounds end
    end
  end
end

-- The steps that follow an equip step (`step`: its args and wants) when something can still be had, else nil. What can't is said in
-- `report.missing`.
function M.more(rec, step, report, to_make)
  local e, arming = rec.entity, jobs.arming(rec)
  local round = step.round or 0
  if round >= ROUNDS or chased(rec) or not jobs.may_leave(rec) then return nil end
  local waiting = arming and arming.then_job
  local steps, names = {}, {}
  local function say(text)
    report.missing = report.missing or {}
    report.missing[#report.missing + 1] = text
  end
  -- (The two minutes count what the hands have queued already, and what this arming has planned.)
  local queued, planned = crafts.hand_seconds(rec) * 60, 0
  local function after(what, ticks)
    return what .. " would be made after what I'm crafting now, about " .. math.ceil(ticks / 3600) .. " minutes: ask me again then"
  end
  -- What isn't begun for taking long by hand is said once a piece (`rec.defense.said_long`: its minutes), and again when that changes.
  local d = rec.defense or {}
  rec.defense = d
  local function news(name, minutes)
    d.said_long = d.said_long or {}
    if d.said_long[name] == minutes then return nil end
    d.said_long[name] = minutes
    return name .. " could be made, about " .. minutes .. " minutes: ask me to craft it"
  end
  -- Fetched or made, `n` of the first of `of` that can be had: its steps go on the list. Returns its name; second, whether what kept it
  -- from it has been said.
  local function get(of, n)
    local long, why, known
    for _, name in ipairs(of) do
      if crafts.coming(rec, name) > 0 then
        if queued <= LONG then return name end
        long = long or after(name, queued)
      else
        local ticks = hand_ticks(e, handcraft.expand(e, {{name, n}}).crafts)
        if ticks > LONG then
          if not (long or known) then
            long = news(name, math.ceil(ticks / 3600))
            known = not long
          end
        else
          if d.said_long then d.said_long[name] = nil end
          local list = {{name, e.get_item_count(name) + n}}
          -- (By the gear's row, not a craft's: what a chest keeps for what it feeds or an order put away stays. Held: nothing
          -- is reserved yet.)
          -- (For itself: what it wears is used first, fetched around and crafted with.)
          local function fetch(hold)
            return gear.lending(rec, name, n, true, function() return jobs.plan_gather(rec, list, true, "gear", hold) end)
          end
          local plan, _, _, told = fetch(true)
          if plan then
            local crafted = {}
            for _, s in ipairs(plan) do
              if s.action == "craft" then crafted[#crafted + 1] = {s.recipe, s.count} end
            end
            local made = hand_ticks(e, crafted)
            if made > 0 and queued + planned + made > LONG and queued + planned > 0 then
              long = long or after(name, queued + planned + made)
            else
              for _, s in ipairs(fetch() or {}) do
                if s.action == "craft" then s.worn = true end
                steps[#steps + 1] = s
              end
              planned = planned + made
              return name
            end
          else
            why = why or told and (name .. ": " .. told)
          end
        end
      end
    end
    if long then say(long) end
    if why then say(why) end
    return nil, long ~= nil or known == true
  end
  local gun, rounds = unfed(e)
  if gun then
    local got, said = get(rounds, math.min(shared.kit.targets(rec).ammo, 10))
    if got then names[#names + 1] = got
    elseif not said then say(table.concat(rounds, " or ") .. ": none to fetch or make for the " .. gun .. ", the one gun I hold that hits what is next to me") end
  end
  if step.args.tell and not waiting then
    local ordered = {}
    for _, c in ipairs(report.crafting or {}) do ordered[#ordered + 1] = c:match("^%S+") end
    if queued <= LONG then
      for _, name in ipairs(ordered) do names[#names + 1] = name end
    elseif ordered[1] then
      say(table.concat(ordered, ", ") .. " made after what I'm crafting now, about " .. math.ceil(queued / 3600) .. " minutes")
    end
    -- (`with`: of use only beside that one.)
    local had = {}
    for _, l in ipairs(to_make or {}) do
      if not l.with or had[l.with] then
        local got = get(l.names, l.n)
        if got then had[got] = true end
      end
    end
  end
  local making = false
  for _, name in ipairs(names) do making = making or crafts.pending(rec, name) end
  if not (steps[1] or making) then return nil end
  if names[1] then steps[#steps + 1] = {action = "made", tag = "arm", names = names} end
  steps[#steps + 1] = {action = "equip", tag = "arm", round = round + 1, args = step.args, wants = step.wants, before = {}}
  return steps
end

-- The arming that what an equip step left lacking turns into (`steps`: M.more's).
function M.start(rec, steps)
  return jobs.start(rec, "arm", {steps = steps, tolerant = true, defense = "arm", describe = "arming myself: fetching and making what I lack"})
end

jobs.kinds.made = {
  start = function(_, step) return {step = step, describe = "making " .. table.concat(step.names, ", ")} end,
  tick = function(rec, sub)
    for _, name in ipairs(sub.step.names) do
      if crafts.pending(rec, name) then return nil end
    end
    return {made = true}
  end,
}

-- Every end of it, done or not. True when it said all there is to say.
local function finished(rec, job, ok, result)
  local d = rec.defense or {}
  rec.defense = d
  d.arm_done = game.tick
  if not job.then_job then return false end
  -- An arm that failed while another job waited for it: that job is named as lost, not left to vanish.
  if not ok then
    jobs.fail_waiting(rec, job.then_job, "arming failed first: " .. tostring(type(result) == "table" and result.message or result))
    return false
  end
  -- A job that armed first (`clear`) goes on once the loadout is fetched.
  job.then_job.armed = job.arm_report and job.arm_report.equipped
  jobs.go_on(rec, job.then_job)
  -- (A clear says it all itself; a follow or a come would lose the arm's result - the gear it missed - so that is told.)
  return job.then_job.kind == "clear"
end

jobs.kinds.arm = {
  start = jobs.kinds.steps.start,
  tick = function(rec, job)
    -- (Enemies near, or too long at it: what was still to be fetched or made is left, and it equips what there is. What is in the hands' queue goes on.)
    for i = job.index + 1, #job.steps do
      if job.steps[i].round then
        job.making_since = job.making_since or game.tick
        if chased(rec) or game.tick - job.making_since > BOUND then -- (what is under way too)
          jobs.kinds.steps.go_to(rec, job, i)
        end
        break
      end
    end
    return jobs.kinds.steps.tick(rec, job)
  end,
  finished = finished,
}

-- The lists that have a job kind of their own, by their tag. A save from before holds them as plain lists of steps.
local OWN_KIND = {arm = true, kit = true}

function M.migrate()
  for _, id in ipairs(util.engineer_order()) do
    for _, job in ipairs(job_chain.jobs(storage.engineers[id])) do
      if job.kind == "steps" and OWN_KIND[job.defense] then job.kind = job.defense end
    end
  end
end

return M
