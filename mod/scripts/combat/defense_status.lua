-- Defense tool entry points: status, arm_up, run, fortify_tool.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local barred = require("scripts.core.barred")
local util = require("scripts.core.util")
local copies = require("scripts.core.copy")
local jobs = require("scripts.job.jobs")
local arm_job = require("scripts.combat.arm")
local marks = require("scripts.crew.marks")
local memory = require("scripts.crew.memory")
local M = require("scripts.combat.defense_shared")
local route = require("scripts.crew.vehicle_route")
local places = require("scripts.knowledge.guard_places")
local goals = require("scripts.production.goals")
local arms = require("scripts.knowledge.arms")
local turret_posts = require("scripts.knowledge.turret_posts")
local defense_equipment = require("scripts.combat.defense_equipment")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_arm = require("scripts.combat.defense_arm")
local defense_artillery = require("scripts.combat.defense_artillery")
local gear = require("scripts.combat.gear")
local look = require("scripts.job.look")
local words = require("scripts.words.init")
local AMMO_LOW = defense_ammo.AMMO_LOW
local ammo_count = defense_ammo.ammo_count
local owned = defense_ammo.owned
local unloaded_text = defense_arm.unloaded_text
local weapons_text = defense_arm.weapons_text
local artillery_of = defense_artillery.artillery_of

-- How many things the robots have in hand for this engineer (its works, its goals, what is damaged), as last asked.
local function robots_count(rec)
  local n = 0
  local holders = {rec.auto and rec.auto.works}
  for _, goal in ipairs(goals.here(rec)) do holders[#holders + 1] = goal end
  for _, down in ipairs(places.downs(rec)) do holders[#holders + 1] = down end
  for _, holder in ipairs(holders) do
    for key in pairs(holder.robots and holder.robots.left or {}) do
      local part = holder.parts and holder.parts[key]
      if part and not part.unit and not part.removed then n = n + 1 end
    end
  end
  local d = rec.defense
  for unit in pairs(d and d.robots and d.robots.left or {}) do
    if places.damaged_unit(rec, unit) then n = n + 1 end
  end
  return n
end

-- What observe says while an evade lasts.
function M.attack_state(rec)
  local job = rec.job
  if job and job.kind == "evade" then return job.stance .. (job.to and (" toward " .. job.to) or "") end
end

function M.status(rec)
  local e = rec.entity
  local turrets = owned(rec, arms.DEFENDER_SET)
  -- (`loaded`: it can fire now - ammo, charge or fluid. Ammo and `low` are the ammo turrets' alone.)
  local loaded, low, total = 0, 0, 0
  for _, t in ipairs(turrets) do
    local n = ammo_count(t)
    total = total + n
    if arms.can_fire(t) then loaded = loaded + 1 end
    if t.type == "ammo-turret" and n < AMMO_LOW then low = low + 1 end
  end
  local d = rec.defense or {}
  local posts = turret_posts.words(turrets, e)
  local arty = artillery_of(e)
  local arty_auto = 0
  for _, a in ipairs(arty) do if a.artillery_auto_targeting then arty_auto = arty_auto + 1 end end
  local robots = robots_count(rec)
  return {
    weapons = weapons_text(e), worn = M.equipment(rec), without = barred.list(),
    nests = M.nests and M.nests(rec) or nil,
    turrets = {mine = #turrets, loaded = loaded, low = low, ammo_in_turrets = total,
      guarding = posts.guarding, in_the_open = posts.in_the_open, others = posts.others},
    artillery = #arty > 0 and {count = #arty, auto_targeting = arty_auto, shells = (function() local n = 0 for _, a in ipairs(arty) do n = n + ammo_count(a) end return n end)()} or nil,
    last_attack = d.last and {position = d.last.position, seconds_ago = math.floor((game.tick - d.last.tick) / 60), what = d.last.what} or nil,
    under_attack = M.attack_state(rec),
    kit = M.kit and M.kit.summary(rec) or nil,
    on_planned_ground = d.on_planned,
    robots = robots > 0 and (robots .. " destroyed or damaged: the base's construction robots see to them") or nil,
    repairs = places.broken(rec, true)[1] and "buildings of yours are damaged and waiting for repair" or (d.last_repair and d.last_repair.ok and d.last_repair.result) or nil,
    ammo_shortage = d.short and {turrets_low = d.short.turrets_low, why = words.say(d.short.why)} or nil,
    automation = "Turret ammo is carried by hand by me while idle; walls and turrets are hand-placed.",
  }
end
-- What it wears or has loaded of what it isn't to use (core/barred) comes off into the pack; arm then gives it back to a kit
-- chest with the rest it doesn't keep. Armor isn't taken off here: another goes on over it, or it stays (said, `equip_all`).
local function take_off(rec)
  local e = rec.entity
  local main = e.get_main_inventory()
  local function off(slot)
    local n = main.insert(slot)
    if n >= slot.count then slot.clear() elseif n > 0 then slot.count = slot.count - n end
  end
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #guns do
    local gun = guns[i].valid_for_read and barred.has(guns[i].name)
    if ammo[i].valid_for_read and (gun or barred.has(ammo[i].name)) then off(ammo[i]) end
    if gun then off(guns[i]) end
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local grid = armor.valid_for_read and armor.grid
  for _, q in ipairs(grid and grid.equipment or {}) do
    local item = q.prototype.take_result and q.prototype.take_result.name or q.name
    if barred.has(item) and main.can_insert({name = item, count = 1, quality = q.quality}) then
      local stack = grid.take({equipment = q})
      if stack then main.insert(stack) end
    end
  end
end
-- `defense arm` without: and with: change the list (`rec.defense.without`).
local function bar(rec, without, with)
  local list = copies.shallow(rec.defense.without or {})
  for _, given in ipairs({{names = without, on = true}, {names = with}}) do
    if given.names ~= nil and type(given.names) ~= "table" then util.fail("without and with are lists of item names") end
    for _, name in ipairs(given.names or {}) do
      if type(name) ~= "string" or not prototypes.item[name] then util.fail("no item named " .. tostring(name)) end
      list[name] = given.on
    end
  end
  rec.defense.without = next(list) and list or nil
end
-- arm with everything in hand: the best armor, its grid, and a gun of each role with ammo (kit.lua's roles).
local function equip_all(rec, args)
  local result = M.arm(rec, args)
  local to_make = result.to_make
  result.to_make = nil -- (not part of the answer)
  local e = rec.entity
  local made, by = M.kit.make_gun(rec, e, not args.surplus and args or nil)
  if made and not args.surplus then
    result.crafting = result.crafting or {}
    result.crafting[#result.crafting + 1] = made
  end
  -- (`args.unread`: the caller takes nothing back, so none of the report is worked out.)
  if args.unread then return {}, to_make end
  result.without = barred.list()
  local worn = e.get_inventory(defines.inventory.character_armor)[1]
  if worn.valid_for_read and barred.has(worn.name) then
    result.note = result.note .. " " .. worn.name .. " stays on: I have no other armor to wear."
  end
  local roles = {}
  for _, s in ipairs(M.kit.slot_roles(e)) do
    roles[#roles + 1] = {role = s.role, gun = s.gun, ammo = s.ammo and (s.ammo .. " x" .. s.count) or unloaded_text(e, s.gun)}
    if not s.ammo and s.area then
      result.note = result.note .. " " .. s.gun .. ": its ammo stays in the pack next to your buildings (the blast); it's loaded once away."
    end
  end
  result.equipped.weapons, result.equipped.roles = weapons_text(e), roles
  -- (Every gun held weighed, what it came to and why: a gun left out says so here.)
  result.guns_considered = (by or gear.roles(e, nil, M.foes(rec))).considered
  -- Vehicles that are only items in the pack or in a chest I may take from: said, with how they are used.
  local items = M.kit.vehicle_items_at_hand and M.kit.vehicle_items_at_hand(rec) or {}
  result.vehicle_items = #items > 0 and items or nil
  -- A vehicle's gun that could fire area ammo nothing at hand holds: said, with what it would do more.
  local v = M.arm_vehicle and M.arm_vehicle(rec, args.vehicle, args.chosen)
  result.area_ammo = v and M.area_gap(rec, v, nil) or nil
  -- (`args.tell`: the model's own `arm`; it reads every container, so no other caller asks.)
  result.better = args.tell and M.better(rec, args) or nil
  return result, to_make
end
-- What the chests keep of a better quality; and what the pack had no room for, first among what is missing.
local function say_left(report, wants)
  report.left_in_chests = wants.left_better
  if not wants.no_room then return end
  report.missing = report.missing or {}
  table.insert(report.missing, 1, wants.no_room)
end
local LOOKING = "the base round here is still being looked through: call arm again in a moment for what it may hold"
local RIDE_MIN = 60 -- tiles: farther than this to the chests and a vehicle by it, it rides
-- The step that gets what one entry of the fetch plan asks for.
local function take(w)
  return w.step or {action = "take", item = w.item, count = w.count, x = w.x, y = w.y, tag = "arm", expect_unit = w.unit}
end
-- The `arm` action: takes what the loadout lacks from the chests near the engineer and near the owner's recent pings (a job: it
-- walks there), equips, and puts back what it didn't use. With nothing to fetch it equips at once.
function M.arm_up(rec, args)
  take_off(rec)
  -- `held_only` (a caller that starts its own job at once: clear) and enemies within 40 tiles (a trip to the chests, a swap, a give-back or a
  -- walk to a vehicle would lead them there): no fetch, swap, give-back, ride or vehicle trip - straight to equipping with what is carried.
  local chased = M.kit.chased(rec)
  if args.held_only or chased then
    local result = equip_all(rec, args) -- (a flight or a rescue: nothing is waited for)
    if chased and not args.held_only then result.not_fetched = "enemies within 40 tiles: no trip to the chests with them behind" end
    return result
  end
  local free, waits_for = jobs.may_leave(rec) -- (no: nothing is fetched)
  -- (Nothing is called missing while the base is still being looked through. A clear judges its fight again by itself: clear_stages.judge.)
  local waiting = free and not args.more and look.wait(rec, "arm", args, "arm", "looking over the base for what to arm myself with",
    "Then I take what it has for me and equip it; job_done says what's equipped and what is missing. Nothing is missing until then.")
  if waiting then return waiting end
  local swap = free and M.kit.swap_steps(rec) or {}
  local wants = free and M.kit.fetch_plan(rec, args.more, args.vehicle, nil, swap) or {}
  if free and not args.unread then wants.left_better = M.kit.left_better(rec) end
  -- (Nothing to fetch but something to give back - what the loadout replaced, weaker magazines left from before - and a chest to give
  -- it to: still a job, the equip step puts it back.)
  local spare = false
  if #wants == 0 and #swap == 0 and free and M.kit.chests_near(rec)[1] then
    -- (Ammo only: guns, armor and equipment held may be what a vehicle or the next step of this very arm is about to use.)
    for _, st in ipairs(M.kit.surplus(rec, wants.feeds, wants.holds)) do
      if prototypes.item[st.item].type == "ammo" or barred.has(st.item) then spare = true break end
    end
  end
  -- A vehicle in the loadout (the one arm equips: vehicle.lua's search, the nearest free one of ours with an equipment grid) farther than
  -- arm's reach from where it ends: it walks there for the fit, the gear fetched for it in hand.
  -- Chests far off (a long walk) and a vehicle of ours at hand that can move: it goes there with it (the engineer is let out beside the chests,
  -- the vehicle by it: gets armed there, no trips back to it); on foot when the chests are near, or nothing usable stands by (a car out of fuel).
  local ride
  if #wants > 0 and M.ride_vehicle and util.distance(rec.entity.position, wants[1]) > RIDE_MIN and not rec.entity.vehicle
    and free then
    ride = M.ride_vehicle(rec, rec.entity, args.vehicle)
  end
  local vehicle = wants.vehicle
  if not vehicle and free and M.arm_vehicle then
    local v = M.arm_vehicle(rec, args.vehicle)
    if v and v.grid then
      for _, st in ipairs(rec.entity.get_main_inventory().get_contents()) do
        if prototypes.item[st.name].place_as_equipment_result then vehicle = {x = v.position.x, y = v.position.y, name = route.name(v), entity = v} break end
      end
    end
  end
  local ends_at = rec.entity.position
  for _, w in ipairs(wants) do ends_at = {x = w.x, y = w.y} end
  -- (The one it rides stands by the chests by then: no trip back to where it was.)
  local trip = vehicle and vehicle.entity ~= ride and util.distance(ends_at, vehicle) > defense_equipment.REACH
  if #wants == 0 and #swap == 0 and not spare and not trip then
    local result, to_make = equip_all(rec, args)
    say_left(result, wants)
    if not free then
      result.not_fetched = words.say(waits_for) .. ": nothing is fetched or made over it, I arm with what I hold"
      return result
    end
    -- (What it can fetch the parts for and make, or is making, is waited for: the arming becomes a job.)
    local more = not args.unread and arm_job.more(rec, {args = args, wants = wants}, result, to_make)
    if more then
      local started = arm_job.start(rec, more)
      for k, v in pairs(started) do result[k] = v end
      result.note = "I'm fetching and making what I lack, then I equip it; job_done says what's equipped and what is missing. " ..
        (result.note or ""):gsub("Crafting started; call defense arm again when crafting_done arrives to equip it%. ", "")
      return result
    end
    -- Nothing taken: said where it looked, when the owner pointed at places (a ping with no chest of theirs there is no source).
    local looked = {}
    local spots = marks.current(rec.id)
    if #spots == 0 then for _, p in ipairs(marks.recalled(rec)) do spots[#spots + 1] = p end end
    local chests = M.kit.chests_near(rec)
    if #chests > 0 then looked[1] = #chests .. " of your chests: nothing the loadout needs in them"
    else
      for _, p in ipairs(spots) do looked[#looked + 1] = "(" .. util.pos(p).x .. ", " .. util.pos(p).y .. "): no chest of yours within 8 tiles" end
    end
    if #looked > 0 and not wants.no_room then result.chests_looked_at = looked end
    result.still_looking = wants.looking and LOOKING or nil
    return result
  end
  local main = rec.entity.get_main_inventory()
  local steps, before, listed = {}, {}, {}
  if ride then steps[#steps + 1] = {action = "ride", x = wants[1].x, y = wants[1].y, vehicle = route.name(ride), tag = "arm"} end
  -- (The building items go into their chest first, so the pack has room for the kit; what went in is owed back, kind_steps.)
  for _, st in ipairs(swap) do
    st.lends = "swapped"
    steps[#steps + 1] = st
  end
  local dressed = false
  for _, w in ipairs(wants) do
    -- (What it has by then goes on before it stands and waits for the rest: an attack or another order finds it armed.)
    if w.step and w.step.wait and not dressed then
      dressed = true
      steps[#steps + 1] = {action = "equip", tag = "arm", first = true, args = {x = args.x, y = args.y}}
    end
    steps[#steps + 1] = take(w)
    before[w.item] = main.get_item_count(w.item)
    listed[#listed + 1] = w.item .. " x" .. w.count
  end
  steps[#steps + 1] = {action = "equip", tag = "arm", args = {x = args.x, y = args.y, vehicle = args.vehicle, tell = args.tell}, wants = wants, before = before,
    vehicle = vehicle and vehicle.entity or nil}
  local started = jobs.start(rec, "arm", {steps = steps, tolerant = true, defense = "arm", describe = "arming myself from my chests"})
  started.fetching = listed
  started.guns_considered = wants.guns_considered
  started.area_ammo = vehicle and M.area_gap(rec, vehicle.entity, nil) or nil
  started.ride = ride and (route.name(ride) .. ": to the chests with it, then armed there") or nil
  started.vehicle = vehicle and (vehicle.name .. " at " .. serpent.line(util.pos(vehicle)) .. (trip and ": I walk there to fit its grid, load its guns and fuel it" or "")) or nil
  -- Which chests it draws from (the whole group at a ping or of the kit chest counts), by where it walks.
  local used, seen = {}, {}
  for _, w in ipairs(wants) do
    local key = w.x .. "," .. w.y
    if not seen[key] then seen[key] = true; used[#used + 1] = "(" .. w.x .. ", " .. w.y .. ")" end
  end
  started.from_chests = #used > 0 and used or nil
  started.fetched_for_the_job = wants.sized
  started.note = "I'm taking these from your chests and equipping them myself; job_done says what's equipped. Don't move items by hand."
  started.still_looking = wants.looking and LOOKING or nil
  started.left_for_want_of_room = wants.no_room
  started.left_in_chests = wants.left_better
  local remembered = M.kit.remember_kit_chest(rec, wants)
  if remembered then started.kit_chest = remembered end
  started.put_away = #swap > 0 and #swap .. " kinds of building items into the build chest" or nil
  return started
end
-- Beside the vehicle the arm fits, wherever it stands by now (ridden to the chests, or moved meanwhile): walks there, true once near it or
-- when there is no getting there (the rest is equipped all the same).
local function beside_vehicle(rec, sub)
  local v, e = sub.step.vehicle, rec.entity
  if sub.beside or not (v and v.valid) or v.surface ~= e.surface then return true end
  if not sub.current and util.distance(e.position, v.position) <= defense_equipment.REACH then return true end
  local ok, done = pcall(function()
    sub.current = sub.current or jobs.kinds.walk.start(rec, {x = v.position.x, y = v.position.y})
    return jobs.kinds.walk.tick(rec, sub.current)
  end)
  if not ok and type(done) == "table" and done.pending then error(done, 0) end
  if not ok then util.unexpected("walking to the vehicle to equip it", done) end
  sub.beside = not ok or done ~= nil
  return sub.beside
end
-- What the chests didn't give of what the arming set out to fetch (gone or emptied by the time it got there, or fewer in them), a line
-- an item, or nil.
local function lacking(job, wants)
  local planned, items, out = {}, {}, {}
  for _, w in ipairs(wants) do
    if not planned[w.item] then items[#items + 1] = w.item end
    planned[w.item] = (planned[w.item] or 0) + w.count
  end
  for _, item in ipairs(items) do
    local got, why = job.got[item] or 0, nil
    if got < planned[item] then
      for _, s in ipairs(job.skipped) do if s.item == item then why = s.why end end
      -- (A wait at a machine that ended skips nothing: its result says why.)
      for _, s in ipairs(job.done_steps) do if s.result.item == item then why = s.result.stopped or why end end
      out[#out + 1] = (planned[item] - got) .. " " .. item .. " short: " .. got .. " of the " .. planned[item] .. " planned came" ..
        (why and (" (" .. tostring(why):sub(1, 160) .. ")") or "")
    end
  end
  return out[1] and out or nil
end
-- A clear that waits says which vehicle it would fight from, with what has just been fetched (its kind's `vehicle`): that one is armed.
-- With a grid the fetch plan didn't know of, what it takes is fetched first: true then, its steps and another equip step on the list.
local function for_the_waiting(rec, sub)
  local step, job = sub.step, rec.job
  if sub.asked or step.args.chosen then return false end
  sub.asked = true
  local after = job.then_job
  local kind = after and jobs.kinds[after.kind]
  local v = kind and kind.vehicle and kind.vehicle(rec, after)
  if not v then return false end
  step.args.chosen = v
  local had = step.wants.vehicle
  if not v.grid or (had and had.entity == v) or M.kit.chased(rec) or not jobs.may_leave(rec) then return false end
  step.vehicle = v
  local more = M.kit.fetch_plan(rec, nil, step.args.vehicle, nil, nil, v)
  if not more[1] then return false end
  for _, w in ipairs(more) do job.steps[#job.steps + 1] = take(w) end
  -- (The last equip step answers for both trips: what came short, and what goes back where it came from.)
  for i, w in ipairs(step.wants) do table.insert(more, i, w) end
  for name in pairs(step.wants.feeds or {}) do more.feeds[name] = true end
  more.left_better, more.no_room = step.wants.left_better, more.no_room or step.wants.no_room
  job.steps[#job.steps + 1] = {action = "equip", tag = "arm", args = step.args, wants = more, before = {}, vehicle = v}
  return true
end
jobs.kinds.equip = {
  start = function(_, step) return {step = step, describe = "equipping"} end,
  tick = function(rec, sub)
    local step, job = sub.step, rec.job
    if step.first then
      M.arm(rec, {surplus = true, quiet = true, unread = true, x = step.args.x, y = step.args.y})
      return {equipped = true}
    end
    if for_the_waiting(rec, sub) then return {equipped = true} end
    if not beside_vehicle(rec, sub) then return nil end
    -- (Equipping, then the report and what goes back in the next tick: together they took 100 ms in a big base.)
    if not sub.report then
      local quick = copies.shallow(step.args)
      quick.tell = nil
      sub.report, sub.to_make = equip_all(rec, quick)
      return nil
    end
    local report = sub.report
    -- (What is still lacking is fetched and made, or waited for, and equipped by another of these at the end.)
    local more = not step.args.unread and arm_job.more(rec, step, report, sub.to_make)
    if more then
      job.arm_report = report -- (what there is to say should it be cut short)
      for _, s in ipairs(more) do job.steps[#job.steps + 1] = s end
      return {equipped = true}
    end
    report.better = step.args.tell and M.better(rec, step.args) or nil
    -- (On what is equipped: a clear that waited passes that on, and nothing else of this report.)
    if report.equipped and job.got then report.equipped.short = lacking(job, step.wants) end
    say_left(report, step.wants)
    report.still_looking = step.wants.looking and LOOKING or nil
    -- (A clear that waited is told of the equipped alone.)
    if job.then_job and report.equipped and step.wants.no_room then
      report.equipped.short = report.equipped.short or {}
      table.insert(report.equipped.short, step.wants.no_room)
    end
    job.arm_report = report
    local ride = step.wants.vehicle
    if ride and ride.entity and ride.entity.valid and util.distance(rec.entity.position, ride.entity.position) <= defense_equipment.REACH then
      report.into_the_trunk = M.stock_trunk(rec, ride.entity, ride.ammo)
    end
    -- What the plan doesn't keep (fetched and unused, and what the new loadout replaced: old armor, guns, ammo, grid equipment) goes
    -- back: to the chest it was fetched from, else a kit chest.
    local back = {}
    local origin = {}
    for _, w in ipairs(step.wants) do
      if w.unit then origin[w.unit] = not w.step or nil end -- (what came from elsewhere ends in a gear chest; a wait is at no chest)
    end
    local items = {}
    for _, s in ipairs(M.kit.surplus(rec, step.wants.feeds, step.wants.holds)) do items[#items + 1] = {item = s.item, count = s.count, quality = s.quality} end
    -- (Where it came from, then the kit chests: a full chest passes it on; what none takes stays on it, said once.)
    local returns, left = M.kit.give_back(rec, items, origin, "return")
    for _, st in ipairs(returns) do
      if #back < 20 then
        job.steps[#job.steps + 1] = st
        back[#back + 1] = st.item .. " x" .. st.count
      end
    end
    local told = memory.full_said(rec, #left > 0, M.kit.keeping_words(rec))
    if told then report.chests_full = told end
    report.to_put_back = #back > 0 and back or nil -- (planned: the steps that follow put it)
    return {equipped = true}
  end,
}
-- The kit comes on the first time something asks for defense or bites; switched off (`false`), it stays off. `d`: rec.defense.
function M.kit_comes_on(d)
  if d.kit_on == nil then d.kit_on = true end
end
-- The `defense` tool: status, arm and artillery (answers at once, unless arm has to fetch). `fortify` below is the job.
function M.run(rec, args)
  local action = args.action or "status"
  rec.defense = rec.defense or {}
  M.kit_comes_on(rec.defense)
  if action == "status" then return M.status(rec) end
  if action == "arm" then
    local call = copies.shallow(args)
    call.tell = true
    if args.without or args.with then bar(rec, args.without, args.with) end
    return barred.during(rec, function()
      local result = M.arm_up(rec, call)
      result.without = barred.list()
      return result
    end)
  end
  -- (Only the tool's own call brings a gun or tops guns up: `clear`'s artillery stage and the finish of a loading job fire as they stand.)
  if action == "artillery" then
    local call = copies.shallow(args)
    call.from_tool = true
    return M.artillery(rec, call)
  end
  if action == "stow" then return M.kit.stow(rec, args) end
  util.fail("action is status, arm, stow or artillery (fortify is its own tool)")
end
-- The `fortify` tool (a job): a ring of turrets and walls round x, y, with a gun in the middle when `artillery` is set; `urgent` arms first and keeps it small and quick (the
-- reaction to an attack). With no x, y: where the base was last attacked, else where the engineer stands.
function M.fortify_tool(rec, args)
  rec.defense = rec.defense or {}
  M.kit_comes_on(rec.defense)
  local x, y = args.x, args.y
  if x == nil and y == nil then
    local d = rec.defense
    local at = (d and d.last and d.last.position) or rec.entity.position
    x, y = at.x, at.y
  end
  if type(x) ~= "number" or type(y) ~= "number" then util.fail("x and y must be numbers: the center to protect") end
  local copy = copies.shallow(args)
  copy.x, copy.y = x, y
  if args.artillery then return M.fortified_gun(rec, copy) end
  -- (Nothing is called missing while the base is still being looked through.)
  -- (In a hurry with a turret in the pack it uses the pack.)
  local function packed(name) return util.turret_spare(rec.entity, name) end
  local turret = args.urgent and arms.item_for(rec.entity.force, "ammo-turret", packed, rec.entity)
  if not (turret and packed(turret) > 0) then
    local at = serpent.line(util.pos(copy))
    local waiting = look.wait(rec, "fortify", copy, "look", "looking over the base for what fortifying " .. at .. " takes",
      "Then I plan the turrets and walls round " .. at .. " and build them; job_done says what stands, job_failed what is missing.")
    if waiting then return waiting end
  end
  if args.urgent then
    copy.default_radius, copy.walls = 6, args.walls == true
    local armed = M.arm(rec, {x = x, y = y})
    local result = M.fortify(rec, copy)
    result.armed = armed.equipped
    result.arm_missing = armed.missing
    result.arm_note = armed.note ~= "" and armed.note or nil
    return result
  end
  return M.fortify(rec, copy)
end

return M
