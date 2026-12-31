-- Mending a damaged building of ours by hand.
-- The job `repair` and the look that starts it; which buildings are damaged is knowledge/guard_places'.
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local ship = require("scripts.crew.ship")
local route = require("scripts.crew.vehicle_route")
local crafts = require("scripts.crew.crafts")
local handcraft = require("scripts.core.handcraft")
local jobs = require("scripts.job.jobs")
local gui = require("scripts.ui.gui")
local M = require("scripts.combat.defense_shared")
local defense_ammo = require("scripts.combat.defense_ammo")
local places = require("scripts.knowledge.guard_places")
local containers = require("scripts.core.containers")
local craft = defense_ammo.craft
local items_of_type = defense_ammo.items_of_type
local why_not = defense_ammo.why_not

local REPAIR_RANGE, REPAIR_LONGEST = 2.5, 5 * 3600
local UNSAFE = 300 -- ticks before what was left as too dangerous is looked at again
-- The damaged buildings to see to are on their places' lists (knowledge/guard_places), struck off as they are mended or gone, so whatever a
-- repair job's end leaves undone (failed, called off, the engineer dead) is still there, for whoever is free first.
local function repair_pack(e)
  for _, name in ipairs(items_of_type("repair-tool")) do
    local stack = e.get_main_inventory().find_item_stack(name)
    if stack then return stack, name end
  end
end
local PACKS, MOST = 2, 50 -- packs crafted at a time, and looked for (a place that gives those will do); the most a trip brings
-- How many packs `name` the buildings of `queue` take, by what each lacks: a trip brings them all, so far as the place has them.
local function packs_for(queue, name)
  local item, points = prototypes.item[name], 0
  for _, ent in ipairs(queue) do
    if ent.valid then points = points + (ent.max_health - ent.health) / ((item.speed or 1) * (ent.prototype.repair_speed_modifier or 1)) end
  end
  return math.min(math.max(math.ceil(points / item.get_durability("normal")), PACKS), MOST)
end
-- Whether there is something to repair with: held, being made or makeable now, or had somewhere (the engine's word; also while it
-- doesn't know yet).
local function packs_to_be_had(rec)
  if repair_pack(rec.entity) then return true end
  for _, name in ipairs(items_of_type("repair-tool")) do
    if crafts.pending(rec, name) or crafts.available(rec, name, "upkeep") > 0 then return true end
    local a = M.supplies(rec, name, PACKS)
    if a.lines[1] or a.state == "wait" then return true end
  end
  return false
end
-- Why there is no repair pack and none is being made, in the words the model and the player are told.
local function no_pack(rec)
  local names = items_of_type("repair-tool")
  if crafts.held(rec) then
    for _, name in ipairs(names) do
      if handcraft.count(rec.entity, name) > 0 then return "I was stopped, so I craft none until a new message or Autopilot turned on" end
    end
  end
  return why_not(rec.entity, names[1] or "repair-pack")
end
-- And where one lies that isn't fetched, in the same words; "" when none does.
local function not_fetched(rec)
  for _, name in ipairs(items_of_type("repair-tool")) do
    local said = M.supply_said(rec, M.supplies(rec, name, PACKS), name, PACKS)
    if said then return ". " .. said end
  end
  return ""
end
-- A pack on its way into the pack (`job.current`, then a steps job of the takes the engine names), taken before one is made. True while it is
-- being had, or the engine can't say yet.
local function fetching(rec, job)
  if job.current and job.current.kind == "steps" then
    if jobs.kinds.steps.tick(rec, job.current) then job.current, job.fetched = nil, true end
    return true
  end
  if job.fetched then return false end
  for _, name in ipairs(items_of_type("repair-tool")) do
    local a = M.supplies(rec, name, PACKS)
    if a.lines[1] then
      local steps = {}
      M.supply_takes(rec, a, name, packs_for(job.queue, name), steps, "gear")
      job.current = jobs.kinds.steps.start(rec, {steps = steps, tolerant = true, describe = "getting " .. name})
      job.current.kind = "steps"
      -- (Where this errand set out from: a bite near there still gets it, however far out it is by then, combat/sally.)
      job.errand_from = job.errand_from or util.pos(rec.entity.position)
      return true
    end
    if a.state == "wait" then return true end
  end
  return false
end
-- Of `list` (damaged buildings), those that are the engineer's to mend: not those the base's robots see to.
local function by_hand(rec, list)
  if not list[1] then return list end
  local robots, own = jobs.robots_mend(rec, list), {}
  for _, ent in ipairs(list) do
    if not robots[ent.unit_number] then own[#own + 1] = ent end
  end
  return own
end
-- Walks to each damaged building, one at a time, and restores its health from a repair pack's durability. The game's own
-- repair (`repair_state`) does nothing for a character without a player (probed on 2.1.28: it reads back false and restores
-- nothing), so this is done by script at the pack's own numbers: at most `speed * repair_speed_modifier` health a tick, and a point
-- of durability for every that much health (a player's own rate couldn't be measured). Packs are crafted when none is held and the recipe allows. A vehicle that someone took
-- or that moves is left alone, and the round lasts REPAIR_LONGEST at most.
jobs.kinds.repair = {
  -- Repairs are quiet; what was done is in the status.
  finished = function(rec, job, ok, result)
    local d = rec.defense or {}
    rec.defense = d
    d.last_repair = {tick = game.tick, ok = ok, result = ok and result or nil, why = (not ok) and tostring(result) or nil}
    if not ok then d.next_repair = game.tick + 1800 end
    return true
  end,
  start = function(rec)
    local d = rec.defense or {}
    rec.defense = d
    -- (Asked for by name, it takes over what another had set out to mend.)
    local damaged = places.broken(rec, true)
    local queue = by_hand(rec, damaged)
    if #queue == 0 then util.fail(damaged[1] and "The base's construction robots see to what is damaged" or "Nothing of yours is damaged that I know of") end
    places.mend(rec, queue)
    return {queue = queue, restored = 0, used = 0, packs = 0, defense = "repair", describe = "repairing " .. #queue .. " damaged building(s)"}
  end,
  tick = function(rec, job)
    local e = rec.entity
    local target = job.queue[1]
    job.began = job.began or game.tick
    if not target or game.tick - job.began > REPAIR_LONGEST then
      local d = rec.defense or {}
      -- (One passed over is tried again, but not at once.)
      -- (One left as too dangerous is looked at again soon: how long it rests is knowledge/calm's to say, which lets it go as
      -- soon as nothing is there.)
      if job.unsafe then d.next_repair = game.tick + UNSAFE elseif job.passed then d.next_repair = game.tick + 1800 end
      -- (`repair_state` reads back false and restores nothing for a character without a player: probed on 2.1.28.)
      return util.by_script({repaired = job.fixed or 0, health_restored = math.floor(job.restored), durability_used = math.floor(job.used * 10) / 10},
        "health restored and pack durability drained at the pack's repair speed")
    end
    if target.valid and containers.is_vehicle(target.type) and (route.occupant(target) or target.speed ~= 0) then
      table.remove(job.queue, 1)
      job.current, job.passed = nil, true
      return nil
    end
    if not target.valid or target.health >= target.max_health then
      table.remove(job.queue, 1)
      job.current, job.fixed = nil, (job.fixed or 0) + (target.valid and 1 or 0)
      return nil
    end
    places.mend(rec, {target}) -- (still its: nobody else sets out for it)
    local pack, name = repair_pack(e)
    if not pack then
      for _, n in ipairs(items_of_type("repair-tool")) do
        if crafts.awaits(rec, job, n) then return nil end
      end
      if fetching(rec, job) then return nil end
      local make
      for _, n in ipairs(items_of_type("repair-tool")) do
        make = make or (crafts.available(rec, n, "upkeep") > 0 and n or nil)
      end
      if make and not job.crafting then
        job.crafting = craft(rec, make, PACKS, true) > 0
        return nil
      end
      util.fail("No repair pack to repair with and none can be crafted (" .. no_pack(rec) .. ")" .. not_fetched(rec))
    end
    job.crafting = nil
    job.fetched = nil
    if job.current and job.current.kind == "steps" then job.current = nil end -- (the pack is here: what was left of the takes is dropped)
    if util.distance(e.position, target.position) > REPAIR_RANGE + 2 then
      -- (One there is no way to is passed over, so it doesn't keep the ones after it waiting.)
      local ok, there = pcall(function()
        job.current = job.current or jobs.kinds.walk.start(rec, {x = target.position.x, y = target.position.y})
        return jobs.kinds.walk.tick(rec, job.current)
      end)
      if not ok then
        table.remove(job.queue, 1)
        local no = util.walk_no(there)
        job.current, job.passed, job.unsafe = nil, true, job.unsafe or no and no.code == "danger" or nil
        return nil
      end
      if not there then return nil end
      job.current = nil
    end
    job.errand_from = nil -- (it is where the work is again)
    -- (`speed` is health per point of durability, and as much a tick.)
    local rate = (prototypes.item[name].speed or 1) * (target.prototype.repair_speed_modifier or 1)
    local amount = math.min(target.max_health - target.health, rate, pack.durability * rate)
    target.health = target.health + amount
    pack.drain_durability(amount / rate)
    job.restored, job.used = job.restored + amount, job.used + amount / rate
    return nil
  end,
}
-- Idle with damaged buildings of ours remembered: repairs them (ammo first: the upkeep goes before).
local function repairs(rec)
  local damaged = places.broken(rec)
  if not damaged[1] then
    jobs.robots_mend(rec, damaged) -- (nothing left to them: their record is theirs to forget)
    return
  end
  if not jobs.may_break(rec, "repairs") then return end
  local d = rec.defense or {}
  rec.defense = d
  if M.plates_for_rounds(rec) or game.tick < (d.next_repair or 0) then return end
  local own = by_hand(rec, damaged)
  if not own[1] then return end
  -- (Nothing to repair with and none to be had: the buildings stay on the list and no job starts. Said once, until packs are had again.
  -- The "no" is kept 10 s: asking costs about 1.6 ms, and this is reached every 2.5 s for as long as something is damaged.)
  if not repair_pack(rec.entity) then
    if game.tick < (d.no_packs_till or 0) then return end
    if not packs_to_be_had(rec) then
      d.no_packs_till = game.tick + 600
      if not d.no_packs_told then
        d.no_packs_told = true
        gui.tell(rec, (#own == 1 and "1 building is" or (#own .. " buildings are")) ..
          " damaged and I have no repair packs: " .. no_pack(rec) .. not_fetched(rec))
      end
      return
    end
  end
  d.no_packs_till, d.no_packs_told = nil, nil
  local ok, err = pcall(jobs.start, rec, "repair", {defense = "repair"})
  if not ok then util.unexpected("job repair", err) end
  if not ok then d.next_repair = game.tick + 1800 end
end

-- Its own entry on the turrets' clock (events_ticks has the order).
local function look()
  util.each_engineer("the mending", function(rec)
    local e = rec.entity
    if e and e.valid and not (locate.aboard(rec) or ship.traveling(rec)) then repairs(rec) end
  end)
end
return {look = look}
