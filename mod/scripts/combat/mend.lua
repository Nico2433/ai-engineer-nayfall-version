-- Mending a damaged building of ours by hand.
-- The job `repair` and the look that starts it; which buildings are damaged is knowledge/guard_places'.
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local ship = require("scripts.crew.ship")
local base_supply = require("scripts.job.base_supply")
local route = require("scripts.crew.vehicle_route")
local crafts = require("scripts.crew.crafts")
local handcraft = require("scripts.core.handcraft")
local jobs = require("scripts.job.jobs")
local gui = require("scripts.ui.gui")
local supply_given = require("scripts.job.supply_given")
local M = require("scripts.combat.defense_shared")
local defense_ammo = require("scripts.combat.defense_ammo")
local places = require("scripts.knowledge.guard_places")
local containers = require("scripts.core.containers")
local craft = defense_ammo.craft
local items_of_type = defense_ammo.items_of_type
local why_not = defense_ammo.why_not

local REPAIR_RANGE, REPAIR_LONGEST = 2.5, 5 * 3600
-- The damaged buildings to see to are on their places' lists (combat/guard_places), struck off as they are mended or gone, so whatever a
-- repair job's end leaves undone (failed, called off, the engineer dead) is still there, for whoever is free first.
local function repair_pack(e)
  for _, name in ipairs(items_of_type("repair-tool")) do
    local stack = e.get_main_inventory().find_item_stack(name)
    if stack then return stack, name end
  end
end
-- A repair tool in a given chest: its row (supply_given.holdings), or nil.
local function pack_in_chest(rec)
  local rows = supply_given.holdings(jobs.allowed_chests(rec, nil, nil, true))
  for _, name in ipairs(items_of_type("repair-tool")) do
    for _, row in ipairs(rows) do
      if row.name == name and row.quality == "normal" then return row end
    end
  end
end
-- Whether there is something to repair with: held, being made or makeable now, or in a given chest.
local function packs_to_be_had(rec)
  if repair_pack(rec.entity) then return true end
  for _, name in ipairs(items_of_type("repair-tool")) do
    if crafts.pending(rec, name) or crafts.available(rec, name, "upkeep") > 0 then return true end
  end
  return pack_in_chest(rec) ~= nil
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
  -- (Stopped by a player: these aren't taken up again until they are hit again.)
  stopped = function(rec, job) places.forget_damage(rec, job.queue) end,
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
      if job.passed then d.next_repair = game.tick + 1800 end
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
      local make
      for _, n in ipairs(items_of_type("repair-tool")) do
        if crafts.awaits(rec, job, n) then return nil end
        make = make or (crafts.available(rec, n, "upkeep") > 0 and n or nil)
      end
      if make and not job.crafting then
        job.crafting = craft(rec, make, 2, true) > 0
        return nil
      end
      local from = pack_in_chest(rec)
      if from then
        if not job.fetching then
          job.fetching, job.current = true, jobs.kinds.walk.start(rec, {x = from.chest.position.x, y = from.chest.position.y})
          job.current.radius = 3
        end
        if not jobs.kinds.walk.tick(rec, job.current) then return nil end
        base_supply.take_out(rec, from.chest, from.name, 2, nil, "gear")
        job.fetching, job.current = nil, nil
        return nil
      end
      util.fail("No repair pack to repair with and none can be crafted (" .. no_pack(rec) .. ")")
    end
    job.crafting = nil
    if job.fetching then job.fetching, job.current = nil, nil end
    if util.distance(e.position, target.position) > REPAIR_RANGE + 2 then
      -- (One there is no way to is passed over, so it doesn't keep the ones after it waiting.)
      local ok, there = pcall(function()
        job.current = job.current or jobs.kinds.walk.start(rec, {x = target.position.x, y = target.position.y})
        return jobs.kinds.walk.tick(rec, job.current)
      end)
      if not ok then
        table.remove(job.queue, 1)
        job.current, job.passed = nil, true
        return nil
      end
      if not there then return nil end
      job.current = nil
    end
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
  local d = rec.defense
  if not damaged[1] then
    if d then d.robots = nil end
    return
  end
  if not jobs.may_break(rec, "repairs") then return end
  d = d or {}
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
        gui.log(rec.id, rec.name or "Engineer", (#own == 1 and "1 building is" or (#own .. " buildings are")) ..
          " damaged and I have no repair packs: " .. no_pack(rec), true)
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
local function tick()
  util.each_engineer("the mending", function(rec)
    local e = rec.entity
    if e and e.valid and not (locate.aboard(rec) or ship.traveling(rec)) then repairs(rec) end
  end)
end
return {tick = tick}
