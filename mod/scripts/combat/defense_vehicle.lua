-- Defense vehicles: hits on the vehicle it drives, collisions with own buildings and their repair, vehicle weapons.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local base_supply = require("scripts.production.base_supply")
local spider_aim = require("scripts.core.spider_aim")
local route = require("scripts.combat.vehicle_route")
local crafts = require("scripts.job.crafts")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local enemies = require("scripts.core.enemies")
local deaths = require("scripts.crew.deaths")
local jobs = require("scripts.job.jobs")
local gui = require("scripts.ui.gui")
local supply_given = require("scripts.production.supply_given")
local threat = require("scripts.combat.threat")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.combat.arms")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_attack = require("scripts.combat.defense_attack")
local defense_reaction = require("scripts.combat.defense_reaction")
local defense_equipment = require("scripts.combat.defense_equipment")
local containers = require("scripts.core.containers")
local gunproto = require("scripts.core.gun_proto")
local categories_of = defense_ammo.categories_of
local craft = defense_ammo.craft
local items_of_type = defense_ammo.items_of_type
local why_not = defense_ammo.why_not
local BLAST_MARGIN = arms.BLAST_MARGIN
local ATTACK_NEAR = defense_attack.ATTACK_NEAR
local HIT_TOLD = defense_reaction.HIT_TOLD
local armed = defense_reaction.armed
local carried_turret = defense_reaction.carried_turret
local hostile_near = defense_reaction.hostile_near
local loaded_turret = defense_reaction.loaded_turret
local stance = defense_reaction.stance

-- A hostile hit the vehicle it sits in: unless it is already driving or fighting from it, it drives off.
function M.ride_hit(vehicle, event)
  local driver = vehicle.get_driver()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and driver == e and jobs.may_break(rec, "vehicle_hit") then
      jobs.over(rec, "evade-vehicle", {kind = "evade", defense = "evade", started = game.tick, last_seen = game.tick,
        describe = "the " .. route.name(vehicle) .. " is under attack: driving off"})
      local guns = containers.ammo_of(vehicle)
      util.emit(rec.id, "engineer_attacked", {attacker = event.cause and event.cause.valid and event.cause.name or "something",
        position = util.pos(vehicle.position), attackers = #hostile_near(e, 32), armed = guns ~= nil and not guns.is_empty(),
        health = math.floor(e.health), max_health = math.floor(e.max_health), reaction = "driving away",
        note = "The " .. route.name(vehicle) .. " I sit in was hit: driving off. The current job waits and goes on afterwards."})
    end
  end
end
-- This runs for every hit in a base attack: the types that always count first, then whether the cause's prototype shoots, read once
-- per name (from prototypes alone, so the same on every peer).
local ATTACKER_TYPES = {character = true, car = true, ["spider-vehicle"] = true}
for _, t in ipairs(enemies.HOSTILE_TYPES) do ATTACKER_TYPES[t] = true end
local function attack_params_of(cause) return gunproto.attack(cause.prototype) end
local shoots = {}
function M.real_attack(entity, event)
  if not (entity and entity.valid and entity.force) then return false end
  local cause = event.cause
  if cause and cause.valid then
    local force = cause.force
    if not force then return false end
    local t = cause.type
    -- A unit, worm or spawner of any force that hits something of ours is hostile from then on (`enemies.note_aggressor`), even
    -- where the rest of the tools had it at cease-fire.
    if enemies.is_roaming(t) or t == "turret" or t == "unit-spawner" then enemies.note_aggressor(entity.force, force) end
    if not enemies.hostile_force(entity.force, force) then return false end
    if ATTACKER_TYPES[t] then return true end
    local name = cause.name
    if shoots[name] == nil then
      local ok, ap = pcall(attack_params_of, cause)
      shoots[name] = ok and ap ~= nil
    end
    return shoots[name]
  end
  local attacker = event.force
  if not (attacker and enemies.hostile_force(entity.force, attacker)) then return false end
  return enemies.nearest(entity.surface, entity.force, entity.position, ATTACK_NEAR) ~= nil
end
local GUNS_PLACE = 30 -- tiles within which another gun is the same place, told of already
-- A hostile hit the engineer's character (control.lua's damage handler, filtered to ours by the hostility rule, core/enemies).
function M.engineer_hit(character, event)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e == character then
      local d = rec.defense or {}
      rec.defense = d
      if d.kit_on == nil then d.kit_on = true end
      local source = (event.cause and event.cause.valid and event.cause) or (event.source and event.source.valid and event.source) or nil
      d.hit = {tick = game.tick, attacker = source and source.name or (event.force and event.force.name) or "something",
        position = source and util.pos(source.position) or nil}
      -- (Driving, it keeps driving: the vehicle is its way out.)
      if rec.job and rec.job.kind == "clear" and not rec.job.fleet then return end
      local breaks_off = jobs.may_break(rec, "hit")
      -- (Several bites a tick in a swarm: it looks round only when a hit changes something - breaking off, or telling.)
      if not breaks_off and game.tick - (d.hit_told or -HIT_TOLD) < HIT_TOLD then return end
      local hostile = hostile_near(e, 32)
      local now, guns = stance(rec, hostile)
      if breaks_off then
        jobs.over(rec, "evade", {kind = "evade", defense = "evade", started = game.tick, last_seen = game.tick, stance = now,
          describe = "under attack by " .. d.hit.attacker .. ": " .. now})
      end
      -- (Another force's guns are told once for the place they stand at, not at every return to it.)
      local told
      for _, p in ipairs(guns and d.guns_told or {}) do told = told or util.distance(p, guns.position) < GUNS_PLACE end
      if not told and game.tick - (d.hit_told or -HIT_TOLD) >= HIT_TOLD then
        d.hit_told = game.tick
        if guns then
          d.guns_told = d.guns_told or {}
          d.guns_told[#d.guns_told + 1] = {x = guns.position.x, y = guns.position.y}
        end
        -- Outmatched and falling back: what would make the base hold (the owner or the AI can act on it).
        local needs
        if now == "retreating" and not guns then
          local want = {}
          if not armed(e) then want[#want + 1] = "arm (defense arm: a gun with ammo and armor)" end
          if not loaded_turret(rec, 60) then
            want[#want + 1] = "fortify the base (loaded turrets: " .. (carried_turret(e) and "I carry some" or "turrets and their ammo in the pack or in a chest I may take from") .. ")"
          end
          needs = #want > 0 and ("To hold here I need: " .. table.concat(want, "; ")) or "Turrets are loaded nearby: it is more than they and I hold; more turrets or better ammo."
        end
        -- (In a fight that keeps killing it, the one report of deaths.tick says it all: no wake per hit.)
        local under = guns and ((#guns.force.players > 0 and "Another player's" or "Enemy") .. " turrets have me in range: getting out of it.")
        if not deaths.folding(rec) then util.emit(rec.id, "engineer_attacked", {attacker = d.hit.attacker, position = util.pos(e.position), health = math.floor(e.health),
          max_health = math.floor(e.max_health), attackers = #hostile, reaction = now, armed = armed(e), needs = needs,
          note = (under or ({fighting = "Fighting back on the move.", standing = "They are faster than me and I have no turret: fighting where I stand.",
            ["to turrets"] = "They are faster than me: going to my turrets (or putting down the ones I carry) and fighting there.",
            retreating = "Too weak or outnumbered: falling back."})[now]) .. " The current job waits and goes on afterwards. Call defense arm if unarmed."}) end
      end
    end
  end
end
-- Target filters for support turrets (a siege: long-range turrets that wear the worms and nests down while the front ones take the waves):
-- the turret shoots only the prototypes named - the first name first - and ignores the rest (LuaEntity.priority_targets and
-- ignore_unprioritised_targets). `names`: enemy prototype names, in the order to be shot. Returns how many turrets were set.
function M.set_target_filter(turrets, names)
  local n = 0
  for _, t in ipairs(turrets) do
    if t.valid and (t.type == "ammo-turret" or t.type == "electric-turret" or t.type == "fluid-turret" or t.type == "artillery-turret") then
      local ok = pcall(function()
        for i = #t.priority_targets, 1, -1 do t.set_priority_target(i, nil) end
        for i, name in ipairs(names) do t.set_priority_target(i, name) end
        t.ignore_unprioritised_targets = #names > 0
      end)
      if ok then n = n + 1 end
    end
  end
  return n
end
-- Back to default targeting.
function M.clear_target_filter(turrets)
  for _, t in ipairs(turrets) do
    if t.valid then
      pcall(function()
        for i = #t.priority_targets, 1, -1 do t.set_priority_target(i, nil) end
        t.ignore_unprioritised_targets = false
      end)
    end
  end
end
-- A job ended because something it can't meet is coming (clear's roaming-enemy alarm): the engineer falls back from it at once.
jobs.on_fall_back = function(rec)
  local why = rec.fall_back and rec.fall_back.why
  rec.fall_back = nil
  if rec.job or rec.entity.vehicle then return end
  rec.defense = rec.defense or {}
  jobs.over(rec, "fall-back", {kind = "evade", defense = "evade", started = game.tick, last_seen = game.tick, stance = "retreating", keep = "retreating",
    describe = "falling back: " .. tostring(why)})
end
-- What observe says while it lasts.
function M.attack_state(rec)
  local job = rec.job
  if job and job.kind == "evade" then return job.stance .. (job.to and (" toward " .. job.to) or "") end
end

---------------------------------------------------------------------------
-- Collisions of its vehicle with its own buildings, and the repairs afterwards
local REPAIR_RANGE, REPAIR_LONGEST = 2.5, 5 * 3600
-- An impact hurt something of ours: when a vehicle the engineer drives did it, the building is remembered for repair.
function M.vehicle_hit(entity, event)
  local cause = (event.cause and event.cause.valid and event.cause) or (event.source and event.source.valid and event.source) or nil
  if not (cause and containers.is_vehicle(cause.type)) or cause == entity then return end
  local driver = cause.get_driver()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local sent = rec.job and rec.job.remote and rec.job.vehicle == cause -- (a vehicle it sent by remote has no driver)
    if rec.entity and rec.entity.valid and (driver == rec.entity or sent) and entity.force == rec.entity.force and entity.unit_number then
      local d = rec.defense or {}
      rec.defense = d
      d.repairs = d.repairs or {}
      d.repairs[entity.unit_number] = entity
      d.hit_by_vehicle = (d.hit_by_vehicle or 0) + 1
    end
  end
end
-- The damaged buildings to see to (`d.repairs`, by unit number) are only ever struck off: what is repaired or stands no more leaves the
-- list, so whatever a repair job's end leaves undone (failed, called off, the engineer dead) is still on it.
local function strike(d)
  local n = 0
  for unit, ent in pairs(d.repairs or {}) do
    if ent.valid and ent.health < ent.max_health then n = n + 1 else d.repairs[unit] = nil end
  end
  d.repairs_n = n
  if n == 0 then d.repairs, d.repairs_n, d.robots = nil, nil, nil end
end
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
-- The remembered buildings that are the engineer's to mend: not those the base's robots see to.
local function by_hand(rec)
  local list = {}
  for _, ent in pairs(rec.defense and rec.defense.repairs or {}) do
    if ent.valid then list[#list + 1] = ent end
  end
  table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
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
  stopped = function(rec, job)
    local d = rec.defense
    if not (d and d.repairs) then return end
    for _, ent in ipairs(job.queue) do
      if ent.valid then d.repairs[ent.unit_number] = nil end
    end
    strike(d)
  end,
  start = function(rec)
    local d = rec.defense or {}
    strike(d)
    local queue = by_hand(rec)
    if #queue == 0 then util.fail(d.repairs and "The base's construction robots see to what is damaged" or "Nothing of yours is damaged that I know of") end
    return {queue = queue, restored = 0, used = 0, packs = 0, defense = "repair", describe = "repairing " .. #queue .. " damaged building(s)"}
  end,
  tick = function(rec, job)
    local e = rec.entity
    local target = job.queue[1]
    job.began = job.began or game.tick
    if not target or game.tick - job.began > REPAIR_LONGEST then
      local d = rec.defense or {}
      strike(d)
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
      if rec.defense then strike(rec.defense) end
      return nil
    end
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
      util.fail("No repair pack to repair with and none can be crafted (" .. why_not(e, items_of_type("repair-tool")[1] or "repair-pack") .. ")")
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
  local d = rec.defense
  if not (d and d.repairs and next(d.repairs)) then return end
  if not crafts.free_hands(rec) then return end
  if d.low or game.tick < (d.next_repair or 0) then return end
  strike(d)
  if not d.repairs or not by_hand(rec)[1] then return end
  -- (Nothing to repair with and none to be had: the buildings stay on the list and no job starts. Said once, until packs are had again.
  -- The "no" is kept 10 s: asking costs about 1.6 ms, and this is reached every 2.5 s for as long as something is damaged.)
  if not repair_pack(rec.entity) then
    if game.tick < (d.no_packs_till or 0) then return end
    if not packs_to_be_had(rec) then
      d.no_packs_till = game.tick + 600
      if not d.no_packs_told then
        d.no_packs_told = true
        gui.log(rec.id, rec.name or "Engineer", (d.repairs_n == 1 and "1 building is" or (d.repairs_n .. " buildings are")) ..
          " damaged and I have no repair packs: " .. why_not(rec.entity, items_of_type("repair-tool")[1] or "repair-pack"), true)
      end
      return
    end
  end
  d.no_packs_till, d.no_packs_told = nil, nil
  local ok, err = pcall(jobs.start, rec, "repair", {defense = "repair"})
  if not ok then util.unexpected("job repair", err) end
  if not ok then d.next_repair = game.tick + 1800 end
end

---------------------------------------------------------------------------
-- Vehicle weapons: every gun of a car, tank or spidertron gets the best matching ammo the engineer carries (the same damage logic as
-- arm), by the prototype's own gun list, so a modded vehicle of those types works too.
local VEHICLE_FILL = 20
-- Fills each gun's ammo slot (slot i belongs to gun i) with the best ammo the engineer carries against `enemies` (given, else the ones
-- near the vehicle, read only when two ammos are to be weighed; arms.pick, the choice arm and the kit make, what is loaded kept unless
-- another does 15% more), unloads area ammo that would reach own buildings around the vehicle, and turns a spidertron's own targeting
-- on only when none of what it fires can reach them. Returns one line per gun, nil with no guns.
-- The vehicle's own trunk: a source for its guns before the engineer's pack (what was put into the vehicle stays its own).
-- How many of `name` the vehicle's guns can still be fed with: its trunk and the engineer's pack (the slots not counted).
function M.held_for(rec, v, name)
  local trunk = containers.trunk_of(v)
  return (trunk and trunk.get_item_count(name) or 0) + rec.entity.get_main_inventory().get_item_count(name)
end
-- All of `name` on the engineer and in `v` (nil: none), wherever in them: what is fired is what this falls by.
function M.carried(rec, v, name)
  return rec.entity.get_item_count(name) + (v and v.valid and v.get_item_count(name) or 0)
end
-- How many of `name` the vehicle itself holds: loaded in its guns and in its trunk.
function M.aboard(v, name)
  local guns = containers.ammo_of(v)
  local trunk = containers.trunk_of(v)
  return (guns and guns.get_item_count(name) or 0) + (trunk and trunk.get_item_count(name) or 0)
end
-- A spidertron's own aim (the game fires its guns by itself), switched by the engineer while it uses one: off where its rockets would reach
-- what is ours. What its owner had set is remembered the first time and put back once the engineer is done with it (defense upkeep).
function M.restore_aim(rec)
  local aim = rec.defense and rec.defense.aim
  if not aim then return end
  -- (Forgotten once it is put back: tried again by the next upkeep.)
  local ok, err = pcall(spider_aim.put_back, aim.vehicle, aim.was, aim)
  if ok then rec.defense.aim = nil else util.unexpected("putting back a spidertron's aim", err) end
end
jobs.restore_aim = M.restore_aim -- (roster.lua, when an engineer is removed: it can't require defense)
local function set_aim(rec, v, on)
  rec.defense = rec.defense or {}
  if not (rec.defense.aim and rec.defense.aim.vehicle == v) then
    M.restore_aim(rec)
    local ok, was = pcall(spider_aim.owners, v)
    if not ok then return false end
    rec.defense.aim = {vehicle = v, was = was}
  end
  return (pcall(function() v.vehicle_automatic_targeting_parameters = {auto_target_with_gunner = on, auto_target_without_gunner = on} end))
end
-- Moves up to `n` of `name` into `slot`, the trunk's first (then the pack).
local function load_slot(trunk, main, slot, name, n)
  for _, from in ipairs({trunk or main, main}) do
    local stack = n > 0 and from.find_item_stack(name)
    if stack then
      local before = slot.valid_for_read and slot.count or 0
      slot.transfer_stack(stack, math.min(stack.count, n))
      n = n - ((slot.valid_for_read and slot.count or 0) - before)
    end
    if from == main then break end
  end
end
-- The ammo gun `gun` of `v` is to hold, of what `count(name)` says there is (`loaded`: what its slot holds, kept unless another does
-- 15% more).
local function choose_ammo(e, v, gun, count, loaded, enemies)
  return (arms.pick{count = count, cats = categories_of(gunproto.attack(gun)), enemies = enemies, e = e, at = v.position, ignore = v, loaded = loaded})
end
local function near_enemies(e, v)
  local near
  return function()
    near = near or threat.enemies(e.surface, e.force, v.position, threat.ARMING)
    return near
  end
end
-- Half of each magazine stack loaded in the engineer's own gun of which the pack holds none ({slot = stack, name, count}): where `arm`
-- loaded every magazine of a kind, a vehicle that takes it gets half.
local function own_spare(e)
  local main, own, out = e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo), {}
  local seen = {}
  for i = 1, #own do
    local st = own[i]
    if st.valid_for_read and st.count > 1 and not seen[st.name] and main.get_item_count(st.name) == 0 then
      seen[st.name] = true
      out[#out + 1] = {slot = st, name = st.name, count = math.floor(st.count / 2)}
    end
  end
  return out
end
-- What loading `v` (M.load_vehicle) would leave in each gun's slot, nothing moved: {slots = {[gun] = {name, count}}, left = count(name)
-- of what stays in its trunk, the pack and the engineer's spare}.
function M.plan_load(rec, v, enemies)
  local e = rec.entity
  local inv = containers.ammo_of(v)
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  local held, spare = {}, {}
  for _, s in ipairs(own_spare(e)) do spare[s.name] = s.count end
  local function left(name)
    held[name] = held[name] or (M.held_for(rec, v, name) + (spare[name] or 0))
    return held[name]
  end
  local function back(st) if st then held[st.name] = left(st.name) + st.count end end
  local slots = {}
  enemies = enemies or near_enemies(e, v)
  for i = 1, inv and ok and guns and #inv or 0 do
    local gun, slot = guns[i], inv[i]
    if gun then
      local st = slot.valid_for_read and {name = slot.name, count = slot.count} or nil
      if st and arms.blast_hit(e, st.name, v.position, v) then back(st); st = nil end
      local name = choose_ammo(e, v, gun, function(n) return left(n) + ((st and st.name == n) and st.count or 0) end,
        st and st.name or nil, enemies)
      if name then
        if st and st.name ~= name then back(st); st = nil end
        local take = math.min(VEHICLE_FILL - (st and st.count or 0), left(name))
        if take > 0 then
          held[name] = left(name) - take
          st = {name = name, count = (st and st.count or 0) + take}
        end
      end
      slots[i] = st
    end
  end
  return {slots = slots, left = left}
end
-- The vehicle a clear fights from, loaded as the engineer gets into it: the spare of its own magazines to the pack (a part-used one,
-- spoilage and quality go with it), then M.fill_vehicle.
function M.load_vehicle(rec, v, enemies)
  local e = rec.entity
  for _, s in ipairs(own_spare(e)) do util.move_stack(s.slot, e.get_main_inventory(), s.count) end
  return M.fill_vehicle(rec, v, enemies)
end
function M.fill_vehicle(rec, v, enemies)
  local e = rec.entity
  local inv = containers.ammo_of(v)
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  if not (inv and ok and guns) then return nil end
  local main, trunk = e.get_main_inventory(), containers.trunk_of(v)
  local function held_with(slot) -- (what the slot already holds counts as held for its own kind: keeping it needs no stock)
    return function(n) return M.held_for(rec, v, n) + ((slot.valid_for_read and slot.name == n) and slot.count or 0) end
  end
  enemies = enemies or near_enemies(e, v)
  local lines, area_loaded = {}, 0
  for i = 1, #inv do
    local gun = guns[i]
    if gun then
      local slot = inv[i]
      -- (Area ammo already in the slot goes back to the pack when its blast would reach something of ours near the vehicle.)
      arms.unload_unsafe(e, slot, main, v.position, v)
      local name = choose_ammo(e, v, gun, held_with(slot), slot.valid_for_read and slot.name or nil, enemies)
      if name and slot.valid_for_read and slot.name ~= name then util.move_stack(slot, main) end
      if name and not slot.valid_for_read then load_slot(trunk, main, slot, name, VEHICLE_FILL)
      elseif name and slot.name == name and slot.count < VEHICLE_FILL then load_slot(trunk, main, slot, name, VEHICLE_FILL - slot.count) end
      if slot.valid_for_read then
        lines[#lines + 1] = gun.name .. ": " .. slot.name .. " x" .. slot.count
        local r = threat.blast(slot.name)
        if r > 0 then area_loaded = math.max(area_loaded, r) end
      else
        lines[#lines + 1] = gun.name .. ": no ammo"
      end
    end
  end
  local note
  if v.type == "spider-vehicle" then
    local unsafe = area_loaded > 0 and arms.own_near(e, v.position, area_loaded + BLAST_MARGIN + 6, v) ~= nil
    if e.vehicle == v or (rec.job and (rec.job.kind == "clear" or rec.job.kind == "drive")) then
      note = set_aim(rec, v, not unsafe) and (unsafe and "its own targeting is off while I use it: its rockets would reach buildings of yours"
        or "its own targeting is on (the game aims and fires)") or nil
    else
      local okp, p = pcall(function() return v.vehicle_automatic_targeting_parameters end)
      note = okp and p and ("its own targeting is " .. (p.auto_target_without_gunner and "on" or "off") .. ", as you set it" ..
        (unsafe and "; its rockets would reach buildings of yours" or "")) or nil
    end
  end
  return {guns = lines, note = note}
end

---------------------------------------------------------------------------
-- Area and direct ammo by the situation. A gun that fires both (a spidertron's launchers: rockets that blast and plain ones; by the ammo
-- prototypes, no names) is loaded by where the fight is, not by where the vehicle stood when it was filled: the direct kind in the base and
-- whenever something comes within the blast (+ margin) of the vehicle - enemies, buildings of ours, another player -; the area kind once the
-- vehicle is clear of them and the group it fires at is dense (units per blast). clear's combat and leave stages call tune_vehicle_ammo
-- every 15 ticks; a stack swaps slot <-> trunk whole (a part-used magazine keeps its rounds), at most one swap a gun per TUNE_HOLD ticks
-- back to area (to direct it is at once: the safe side comes first), so it does not flip every tick.
local TUNE_HOLD = 120
local AREA_BACK = 6 -- extra tiles of clearance before area ammo goes back in
local DENSE = 3     -- units in one blast of the group's centre that make area ammo worth it

-- The best area ammo (never one whose blast is too big) and the best direct ammo a gun of these categories fires, of what `count(name)`
-- says there is: names or nil.
local function kinds_of(e, cats, count, enemies)
  local area = arms.pick{count = count, cats = cats, enemies = enemies, e = e, force = e.force,
    filter = function(n) return threat.blast(n) > 0 and not threat.too_big(n) end}
  local direct = arms.pick{count = count, cats = cats, enemies = enemies, e = e, force = e.force, filter = function(n) return threat.blast(n) == 0 end}
  return area, direct
end
-- The same for every gun of `v`: {gun, area, direct} each. What is fetched for a vehicle, what of the pack is kept for it and what its guns
-- are swapped between all come from here.
function M.vehicle_kinds(e, v, count, enemies)
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  local out = {}
  for _, gun in ipairs(ok and guns or {}) do
    local area, direct = kinds_of(e, categories_of(gunproto.attack(gun)), count, enemies)
    out[#out + 1] = {gun = gun, area = area, direct = direct}
  end
  return out
end
-- The ammo fetched for a vehicle ({name = count}) goes into its trunk, up to what was wanted there: its guns are fed from it in a fight, and
-- left in the pack it would go back to the chest as ammo no gun in hand fires. A stack of what the engineer's own guns fire stays with it.
function M.stock_trunk(rec, v, ammo)
  local e, trunk = rec.entity, containers.trunk_of(v)
  if not trunk then return nil end
  local main, own, put = e.get_main_inventory(), {}, {}
  local r = M.kit.roles(e)
  for _, key in ipairs(M.kit.ROLE_KEYS) do if r[key] and r[key].ammo then own[r[key].ammo] = true end end
  for _, name in ipairs(sorted.keys(ammo or {})) do
    local spare = main.get_item_count(name) - (own[name] and prototypes.item[name].stack_size or 0)
    local n = math.min(ammo[name] - M.aboard(v, name), spare)
    local moved = n > 0 and util.move_items(main, trunk, name, nil, n) or 0
    if moved > 0 then put[#put + 1] = name .. " x" .. moved end
  end
  return #put > 0 and put or nil
end
-- Of the `same` guns of one kind, whether the one at `i` is kept on direct ammo all the time: with 3 or more launchers one (two with 6 or
-- more) stays plain for what comes close; with the group scattered (area ammo hits little) half of them do. `dense`: units per blast.
-- (Of one kind: the guns that fire the same ammo categories - a spidertron's four launchers are four gun items of their own names.)
local function kind_key(gun)
  local list = sorted.keys(categories_of(gunproto.attack(gun)))
  return table.concat(list, ",")
end
local function kept_direct(guns, i, dense)
  local same, rank = 0, 0
  local key = kind_key(guns[i])
  for j = 1, #guns do
    if guns[j] and kind_key(guns[j]) == key then
      same = same + 1
      if j <= i then rank = rank + 1 end
    end
  end
  local keep = same >= 6 and 2 or (same >= 3 and 1 or 0)
  if same >= 2 and dense < DENSE then keep = math.ceil(same / 2) end
  return rank > same - keep, keep, same
end
-- `center`: the group's centre (nil: none in sight: direct everywhere). Returns {swapped = n, notes = {..}} or nil with no such gun.
function M.tune_vehicle_ammo(rec, v, center)
  local e = rec.entity
  local inv = containers.ammo_of(v)
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  if not (inv and ok and guns) then return nil end
  local main, trunk = e.get_main_inventory(), containers.trunk_of(v)
  local state = rec.ammo_swap
  if not state or state.unit ~= v.unit_number then state = {unit = v.unit_number, at = {}}; rec.ammo_swap = state end
  local list
  local function foes() list = list or threat.enemies(e.surface, e.force, center or v.position, 60) return list end
  local cache = {}
  -- Nothing hostile and nothing of ours (buildings, other players) within `r` + margin + `pad` of the vehicle.
  local function clear_of(r, pad)
    local key = r .. ":" .. pad
    if cache[key] == nil then
      local radius = r + BLAST_MARGIN + pad
      cache[key] = not enemies.any_near(e.surface, e.force, v.position, radius, enemies.ROAMING_TYPES) and arms.own_near(e, v.position, radius, v) == nil
    end
    return cache[key]
  end
  local function density(r)
    return center and #enemies.near(e.surface, e.force, center, r, enemies.HOSTILE_TYPES) or 0
  end
  local swapped, notes = 0, {}
  for i = 1, #inv do
    local gun, slot = guns[i], inv[i]
    if gun then
      local function held(n) return M.held_for(rec, v, n) + ((slot.valid_for_read and slot.name == n) and slot.count or 0) end
      local area, direct = kinds_of(e, categories_of(gunproto.attack(gun)), held, foes)
      if area and direct then
        local r = (threat.blast(area))
        local dense = density(r)
        local reserved, keep, same = kept_direct(guns, i, dense)
        local mode = (slot.valid_for_read and threat.blast(slot.name) > 0) and "area" or "direct"
        local safe = clear_of(r, mode == "area" and 0 or AREA_BACK)
        local want, why = "area", nil
        if reserved then want, why = "direct", keep .. " of " .. same .. " " .. route.name(v) .. " guns stay on " .. direct .. (dense < DENSE and " (the group is scattered: " .. dense .. " per blast)" or " for what comes close")
        elseif dense < DENSE then want, why = "direct", "the group is not dense (" .. dense .. " per blast of " .. area .. ")"
        elseif not safe then want, why = "direct", "something is within " .. r .. " + " .. BLAST_MARGIN .. " of the " .. route.name(v) .. " (enemies, my buildings or a player)" end
        local target = want == "area" and area or direct
        if want ~= mode and (want == "direct" or game.tick - (state.at[i] or -1e9) >= TUNE_HOLD) and not (slot.valid_for_read and slot.name == target) then
          if slot.valid_for_read then
            util.move_stack(slot, trunk or main)
            if slot.valid_for_read then util.move_stack(slot, main) end
          end
          if not slot.valid_for_read then
            -- (The direct kind shared out: with little of it the first gun would take all and leave the others on area ammo.)
            load_slot(trunk, main, slot, target, want == "direct" and math.max(math.min(math.floor(held(target) / same), VEHICLE_FILL), 1) or VEHICLE_FILL)
            state.at[i] = game.tick
            swapped = swapped + 1
            notes[#notes + 1] = gun.name .. " -> " .. target .. (why and (": " .. why) or ": a dense group (" .. dense .. " per blast) and nothing within the blast")
          end
        end
      end
    end
  end
  -- (A spidertron fires at what is near by itself: its own aim is off only while area ammo is loaded and something is close.)
  if v.type == "spider-vehicle" then
    local widest = 0
    for i = 1, #inv do if inv[i].valid_for_read then widest = math.max(widest, (threat.blast(inv[i].name))) end end
    local unsafe = widest > 0 and not clear_of(widest, 4)
    set_aim(rec, v, not unsafe)
  end
  if swapped > 0 then state.last = table.concat(notes, "; ") end
  return {swapped = swapped, notes = notes}
end

-- One line when a vehicle's gun could fire an area kind of ammo that nothing at hand holds (not the slots, trunk, pack or an allowed chest): the
-- plain one is used, and how much more the area one would do (against `foes` when given). Nil when there is none to wish for or it is held.
function M.area_gap(rec, v, foes)
  local e = rec.entity
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  local gun = ok and guns and guns[1]
  if not gun then return nil end
  local cats = categories_of(gunproto.attack(gun))
  local chests = M.kit and M.kit.chests_near and M.kit.chests_near(rec) or {}
  local function held(n)
    local total = M.held_for(rec, v, n)
    for _, c in ipairs(chests) do if c.valid then total = total + c.get_item_count(n) end end
    return total
  end
  local best
  for _, a in ipairs(arms.ammo_list()) do
    if cats[a.category] and threat.blast(a.name) > 0 and not threat.too_big(a.name) then
      if held(a.name) > 0 then return nil end
      if not best or arms.rank(a.name) > arms.rank(best) then best = a.name end
    end
  end
  if not best then return nil end
  local direct = arms.pick{count = held, cats = cats, enemies = foes or {}, e = e, force = e.force, filter = function(n) return threat.blast(n) == 0 end}
  if not direct then return nil end
  local text = "no " .. best .. " in your chests or on me: I use " .. direct
  if foes and #foes > 0 then
    local a, d = threat.value_vs(e.force, gunproto.attack(gun), best, foes), threat.value_vs(e.force, gunproto.attack(gun), direct, foes)
    if d > 0 and a / d >= 1.2 then text = text .. "; " .. best .. " would do about " .. string.format("%.1f", a / d) .. " times as much a target here, and hits what stands in the blast" end
  end
  local craftable = handcraft.count(e, best)
  if craftable > 0 then text = text .. " (I could craft " .. craftable .. " by hand now)" end
  return text
end

---------------------------------------------------------------------------
-- Equipment inserted into something with an equipment grid (a spidertron, a tank): the grid takes it, never the trunk.

-- Why a grid took none of `item`, from the prototypes: the categories it takes, the cells left, the power rule. `generator`: one that
-- can be crafted, to name.
local function why_unfitted(grid, item, generator)
  local eq = prototypes.item[item].place_as_equipment_result
  local accepts, kinds = {}, {}
  for _, c in ipairs(grid.prototype.equipment_categories) do accepts[c] = true; kinds[#kinds + 1] = c end
  local fits = false
  for _, c in ipairs(eq and eq.equipment_categories or {}) do fits = fits or accepts[c] end
  if not fits then
    return "this grid takes only " .. table.concat(kinds, ", ") .. " equipment; " .. item .. " is " .. table.concat(eq.equipment_categories or {}, ", ")
  end
  local used = 0
  for _, q in ipairs(grid.equipment) do used = used + q.shape.width * q.shape.height end
  local free = grid.width * grid.height - used
  local need = eq.shape.width * eq.shape.height
  if free < need then return "no room: " .. free .. " free cells of " .. grid.width * grid.height .. ", it needs " .. need end
  if defense_equipment.KINDS[eq.type] ~= "power" and defense_equipment.power_of(grid.equipment) <= 0 then
    return "the grid has no working generator and none held works: " .. (generator and ("craft " .. generator) or "get one") .. ", then defense arm again"
  end
  if eq.burner_prototype then return "it burns fuel and none of its kind is in the pack" end
  if not defense_equipment.has_room(grid, eq) then
    return "no free space of its " .. eq.shape.width .. "x" .. eq.shape.height .. " shape round what is fitted"
  end
  return "the fitted generators don't carry what it draws: add a generator"
end
M.why_unfitted = why_unfitted
-- The `insert` of equipment into a target with an equipment grid (jobs' insert kind calls it): fitted by the grid plan, only added (what the
-- vehicle already has stays), and said where it went; when none fits, the reason, and the items stay in the pack.
jobs.insert_equipment = function(rec, job)
  local e, v = rec.entity, job.target
  local item = job.item
  local main = e.get_main_inventory()
  if prototypes.item[item].type == "gun" then
    local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
    local names = {}
    for _, g in ipairs(ok and guns or {}) do names[#names + 1] = g.name end
    util.fail(route.name(v) .. "'s guns are built into it (" .. (#names > 0 and table.concat(names, ", ") or "none") .. "): " .. item ..
      " can't be inserted or changed. Nothing was put in. Its ammo slots take ammo: insert the ammo, or call defense arm, which loads every gun of a vehicle near me")
  end
  local function held() -- (of every quality)
    local n = 0
    for _, s in ipairs(main.get_contents()) do if s.name == item then n = n + s.count end end
    return n
  end
  local count = math.min(job.count or held(), held())
  if count <= 0 then util.fail("No " .. item .. " in inventory") end
  local before = held()
  local fitted, nofit = defense_equipment.grid_fill(v.grid, main, true, nil, {[item] = count})
  local put = before - held()
  -- (The plan leaves out what draws power with no generator in the grid yet; asked to put it there, it goes where it physically fits and the
  -- result says what powers it - the generators may come next.)
  local eq = prototypes.item[item].place_as_equipment_result
  local forced = 0
  for _, s in ipairs(main.get_contents()) do
    if s.name == item and eq then
      for _ = 1, math.min(s.count, count - put - forced) do
        if not defense_equipment.put_from(v.grid, main, item, eq.name, s.quality) then break end
        forced = forced + 1
      end
    end
  end
  put = put + forced
  if put <= 0 then
    util.fail(route.name(v) .. "'s equipment grid took no " .. item .. ": " .. why_unfitted(v.grid, item) .. ". " .. item .. " stays in my pack (not put in the trunk)")
  end
  return {inserted = put, item = item, into = route.name(v) .. "'s equipment grid", fitted = #fitted > 0 and fitted or nil,
    did_not_fit = #nofit > 0 and nofit or nil, grid = defense_equipment.grid_report(v.grid, defense_equipment.robots_in(main)),
    note = "Put into its grid by the grid plan (what it already had fitted stays)" .. (forced > 0 and (", " .. forced .. " where it physically fits: " ..
      (defense_equipment.power_note(v.grid, defense_equipment.robots_in(main)) or "no power figure for it")) or "") ..
      (put < count and (". " .. (count - put) .. " did not fit - " .. why_unfitted(v.grid, item)) or "")}
end

return {repairs = repairs}
