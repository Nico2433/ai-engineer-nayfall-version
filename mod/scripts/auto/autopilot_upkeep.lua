-- Keeping machines running: refuel and collect plates (maintenance), the boilers' fuel, stuck drills.

local containers = require("scripts.core.containers")
local supply = require("scripts.job.supply")
local util = require("scripts.core.util")
local crafts = require("scripts.crew.crafts")
local put_away = require("scripts.core.put_away")
local goals = require("scripts.production.goals")
local feed = require("scripts.job.feed")
local fuel_facts = require("scripts.knowledge.fuel")
local sources = require("scripts.knowledge.sources")
local ap_core = require("scripts.auto.autopilot_core")
local stocked = require("scripts.job.jobs_own_stock").stocked
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local by_type = require("scripts.core.built")
local pollution = require("scripts.auto.pollution")
local rebuild = require("scripts.auto.autopilot_rebuild")
local words = require("scripts.words.init")
local jobs = require("scripts.job.jobs")
local places = require("scripts.knowledge.guard_places")
local guards = require("scripts.combat.guards")
local COLLECT_AT = ap_core.COLLECT_AT
local LEAVING_FILL = 5 -- fuel a drill or furnace about to be picked up is brought, when it is all but out
local CARRY_MAX = ap_core.CARRY_MAX
local COAL_RESERVE = ap_core.COAL_RESERVE
local state = ap_core.state
local tell = ap_core.tell
local fuel = ap_survey.fuel
local ore_under = ap_survey.ore_under
local mine = ap_actions.mine
local insert = ap_actions.insert
local take = ap_actions.take
local round = ap_actions.round
local visits_to = ap_actions.visits_to
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- Refueling and collecting

-- A job taking `fuel` off the backed-up feeder of one of the engineer's belt lines with fuel drills (belt_line.lua),
-- off those feeder tiles alone (`belt_only`: never the line's own belt, the coal belt or anyone else's), at most
-- `want` and what the line's own hand-fuelled burners (its ore drills, fuel drills and output inserters) lack of FILL,
-- or nil. Asked where the fuel would otherwise be got another way (get_coal's last branch, acquire).
function P.feeder_fuel(rec, fuel, want)
  local e = rec.entity
  local s = e.surface
  for _, goal in ipairs(goals.here(rec)) do
    local B = goal.status ~= "CANCELLED" and goal.line and goal.line.fuel == fuel
      and goal.block and goal.block.belt
    local F = B and B.feeder
    if F then
      local short = 0
      local function lack(p, type)
        local x = util.standing_type(s, e.force, type, p, 0.5)
        local fi = x and x.get_fuel_inventory()
        if fi then short = short + math.max(0, feed.levels("mining-drill").fill - fi.get_item_count(fuel)) end
      end
      for _, p in ipairs(B.drills) do lack(p, "mining-drill") end
      for _, d in ipairs(F.drills) do lack(d.position, "mining-drill") end
      for _, p in ipairs(B.outs) do lack(p, "inserter") end
      local cap = math.min(want, short)
      -- (Backed up: a tile with 3 or more on it, its lane all but full.)
      local tiles = {}
      for _, b in ipairs(cap > 0 and F.belts or {}) do
        local belt = util.standing_type(s, e.force, "transport-belt", b.position, 0.3)
        local n = belt and (belt.get_transport_line(1).get_item_count(fuel) + belt.get_transport_line(2).get_item_count(fuel)) or 0
        if n >= 3 then tiles[#tiles + 1] = {belt = belt, n = n} end
      end
      local steps, got = {}, 0
      for _, t in ipairs(tiles) do
        if got < cap then
          local n = math.min(t.n, cap - got)
          steps[#steps + 1] = {action = "take", item = fuel, count = n, belt_only = true, x = t.belt.position.x, y = t.belt.position.y}
          got = got + n
        end
      end
      if #steps > 0 then
        return {kind = "steps", args = {steps = steps}, describe = "taking " .. fuel .. " off the " .. goal.item .. " line's fuel feeder"}
      end
    end
  end
end

-- A drill of the engineer's stopped because its output is full (status waiting_for_space_in_destination) and nothing takes it away: told once
-- each, with what to do. One into a chest is emptied when its item is needed (from_drills, acquire); one dropping on the ground (nothing under its
-- drop position) needs a chest there. Told again once it has run since, at most every RETELL ticks.
local RETELL = 36000

function P.report_stuck_drills(rec)
  local s = state(rec)
  s.told_drills = s.told_drills or {}
  for _, entity in pairs(by_type.of(rec, "mining-drill")) do
    local drill = entity.valid and entity.type == "mining-drill"
    local stuck = drill and entity.status == defines.entity_status.waiting_for_space_in_destination and not util.gives_fluid(entity)
    local told = drill and s.told_drills[entity.unit_number]
    -- (`true`: a mark from before the tick was kept.)
    if told and not stuck and game.tick - (tonumber(told) or 0) >= RETELL then
      s.told_drills[entity.unit_number] = nil
    elseif stuck and not told then
      local target = util.drill_target(entity)
      local ore = ore_under(entity)
      local at = serpent.line(util.pos(entity.position))
      s.told_drills[entity.unit_number] = game.tick
      if target and containers.is_chest(target.type) then
        tell(rec, "The " .. entity.name .. " at " .. at .. " is stopped: its chest is full of " .. tostring(ore) .. ". I take from it when I need that; empty it or add a chest to keep it running.")
      elseif target and target.type == "mining-drill" and ore and not sources.feeds_drills(ore, goals.fuel_item(entity.surface, entity.force)) then
        tell(rec, "The " .. entity.name .. " at " .. at .. " is stuck: " .. ore .. " brings something its neighbour's burner can't take, and drills feeding each other stop for good. Give each drill a chest instead.")
      elseif not target then
        local d = entity.drop_position
        tell(rec, "The " .. entity.name .. " at " .. at .. " is stopped: it drops " .. tostring(ore) .. " on the ground at " ..
          serpent.line({x = math.floor(d.x * 10) / 10, y = math.floor(d.y * 10) / 10}) .. " with nowhere to go. Put a chest (or a furnace) there to keep it running.")
      end
    end
  end
end

-- A stop of the fuel round. `rank`: how urgent, for the round's cut (boilers first, then what is about to go out).
local function fuelling(entity, item, count, level, rank)
  local visit = insert(entity, item, count)
  -- (Never past `level`: what another engineer put in meanwhile counts.)
  visit.rank, visit.step.upto = rank, level
  return visit
end

-- A keep-fed order's fuel (`w.by`: who gave it) is asked by its own row first: the job that fetches it, or nil when the row brings
-- none, and the round gets it as it would its own. Why it brings none is kept in `w`: the order's words when the round gets nothing
-- either (some codes have no sentence of their own).
local function by_row(rec, w, item, want)
  if not w.by then return nil end
  -- (A chest keeps nothing for the arm into a machine the fuel is for.)
  local steps, feeds = {}, {}
  for _, b in ipairs(w.burners) do feeds[b.unit_number] = true end
  local function ask(name, into) return supply.take_steps(rec, name, want, into, {row = "fuel", by = w.by, part = true, feeds = feeds}) end
  local left, n, looking, _, _, no = ask(item, steps)
  -- (A part, or a base still being read: not yet "nothing is short", so what was said of it stays said.)
  w.part = w.part or looking or left > 0
  if n > 0 then return (round(rec, {}, "fetching " .. item .. " for fuel (standing order)", {first = steps})) end
  if looking then return nil end
  local function where(name, why) return supply.said(rec, why) or jobs.far_note and jobs.far_note(rec, name, want, true, true) end
  w.named, w.reason = where(item, no), item .. ":" .. (no and no.code or "none")
  -- (Another fuel than coal is only what the world has: coal that is there and can't be taken is what a player sees.)
  if not w.named and item ~= "coal" and fuel_facts.coal_burns() then
    no = select(6, ask("coal", {}))
    w.named = where("coal", no)
    if w.named then w.reason = "coal:" .. (no and no.code or "none") end
  end
  w.short = w.named or "no " .. item .. " left to take for the burners"
end

-- `refuel_only`: just the refueling (during an order of the owner's, whose plates aren't taken here).
local function maintenance(rec, w, refuel_only, own_only)
  local e = rec.entity
  if not (refuel_only or own_only) then M.report_stuck_drills(rec) end
  -- This world's fuel: coal where the map makes it, else its own (Lignumis: peat); this round coal all the same when there is none
  -- of that in hand and coal is, in the pack or its chests.
  local world = goals.fuel_item(e.surface, e.force)
  local fuel_item = own_only and world or goals.work_fuel(e, 1, function() return stocked(rec)("coal") + supply.by_index(rec, "coal") end)
  local coal = e.get_item_count(fuel_item)
  local todo, may_visit = {}, visits_to(rec, {w.burners, w.furnaces, w.plate_chests})
  -- (A burner's level, and a drill's ring, are worked out once a round and handed on.)
  local rings, levels = w.rings or {}, {}
  local function level_of(b)
    local k = b.unit_number
    if levels[k] == nil then
      local level = feed.level(b, rings)
      local leaving = level and M.leaving(rec, w, b)
      -- (A pair the ore lines are taking out isn't filled: what is put in comes back with the pick-up, the walk doesn't.)
      if leaving == "soon" then level.refuel, level.top, level.fill = level.low, level.low, LEAVING_FILL end
      levels[k] = leaving ~= "gone" and level or false
    end
    return levels[k] or nil
  end
  local urgent = false
  for _, b in ipairs(w.burners) do
    local level = level_of(b)
    if level and level.fuel < level.low then urgent = true; break end
  end
  -- A loop that went out (all its drills empty) restarts with one coal.
  local dead, seen = {}, {}
  for _, drill in ipairs(w.loops or w.loop_drills) do
    local ring = not seen[drill.unit_number] and feed.loop(drill, rings)
    local out = ring
    for _, d in ipairs(ring or {}) do
      seen[d.unit_number] = true
      -- (A coal that burns has left the slot: the loop isn't out yet.)
      if fuel(d) > 0 or d.burner.remaining_burning_fuel > 0 then out = false end
    end
    if out then
      dead[#dead + 1] = drill
      urgent = true
    end
  end
  if not urgent then rec.fuel_wait = nil end
  if urgent then
    -- Each machine burns what fits its burner (job/feed). Handed in: what may be given of each item, and what is the round's
    -- to know. (One coal stays for the loop that is to go up: P.coal_first.)
    local way = crafts.on_the_way(rec)
    local ask = {level = level_of, world = fuel_item, spare = {[fuel_item] = math.max(0, coal - (M.coal_first(rec, w) and 1 or 0))}, quality = {},
      resource = M.fuel_resource(fuel_item),
      free = function(name) return crafts.free(rec, name, "kit", way) end,
      brought = goals.outside and function(proto) return goals.outside.brought_fuel(rec, proto) end,
      center = function() return M.search_center(rec) end,
      kept = function(machine, name) return not M.is_hand_machine(rec, machine) and M.hand_made(rec, name) end}
    local spare = ask.spare
    local world_dead = false
    for _, drill in ipairs(dead) do
      local f = may_visit(drill) and feed.choose(rec, drill.prototype, drill, ask) or nil
      if f == fuel_item then world_dead = true end
      if f then spare[f] = spare[f] or e.get_item_count({name = f, quality = ask.quality[f] or "normal"}) end
      if f and spare[f] > 0 then todo[#todo + 1] = fuelling(drill, f, 1, 1, 2); spare[f] = spare[f] - 1 end
    end
    local low = {}
    for _, b in ipairs(w.burners) do
      local level = level_of(b)
      if level and level.fuel < (refuel_only and level.top or level.refuel) then
        low[#low + 1] = {entity = b, fuel = level.fuel, fill = level.fill}
      end
    end
    -- Boilers first (everything electric stops without them), then the emptiest.
    table.sort(low, function(a, b)
      local ab, bb = a.entity.type == "boiler", b.entity.type == "boiler"
      if ab ~= bb then return ab end
      return a.fuel < b.fuel
    end)
    local need = 0
    for _, l in ipairs(low) do
      local want = may_visit(l.entity) and feed.wants(rec, l.entity, "fuel", ask) or nil
      local f = want and want.item
      if want and want.n > 0 then
        local visit = fuelling(l.entity, f, want.n, l.fuel + want.n, want.rank)
        visit.step.quality = want.quality
        todo[#todo + 1] = visit
        spare[f] = spare[f] - want.n
      end
      if f == fuel_item then need = need + l.fill - l.fuel end
      l.other = f and f ~= fuel_item and spare[f] <= 0 and want.fill - l.fuel > 0 and f or nil
    end
    -- A machine low on a fuel the engineer holds none of and the world doesn't give (Obsidiax's cubes, which a foundry smelting
    -- the bacteria makes beside the plates): got like any item, smelted by hand when that's the way (hand_smelt).
    if #todo == 0 then
      for _, l in ipairs(low) do
        if l.other then
          local fetch = by_row(rec, w, l.other, feed.OTHER_FILL - l.fuel)
          if fetch then return fetch end
          local action, why = M.nested(rec, function()
            return M.get_items(rec, w, {{l.other, feed.OTHER_FILL - l.fuel}}, "fuel for the " .. l.entity.name)
          end, "fuel:" .. l.other)
          if action then return action end
          -- (Nothing to be had: said on the goals whose machines wait for it, goals.note_waiting.)
          rec.fuel_wait = {text = "no " .. l.other .. " for the " .. l.entity.name .. (why and (": " .. words.say(why)) or ""), tick = game.tick}
        end
      end
    end
    -- (Only the world's fuel is gathered here, as before; when every machine short of fuel burns something
    -- else, that fuel is inserted when held.)
    local only_other = #low + #dead > 0 and need == 0 and not world_dead
    if #todo == 0 and not only_other then
      -- Got like any item (get_items: given chests, its own buildings, the force's production, the loops, the coal belt and
      -- the mine's chests, a line's feeder, mined last). A walk to the chests only for 10 or more; never one that needs
      -- fuel first (nested). Where there is none to dig, the last few are worth it too.
      -- (Back in reach: said again when it is gone anew. Before the returns below, which are taken while it is.)
      local reachable = M.minable_near(rec, fuel_item) or w.count.coal_belt or #(w.mine_chests or {}) > 0 or #w.loop_drills > 0
        or M.outlet_productive(rec, fuel_item)
      if reachable then state(rec).no_fuel_said = nil end
      local want = math.min(math.max(need, COAL_RESERVE), 50)
      local fetch = by_row(rec, w, fuel_item, want)
      if fetch then state(rec).no_fuel_said = nil return fetch end
      local action = M.nested(rec, function()
        return M.get_items(rec, w, {{fuel_item, e.get_item_count(fuel_item) + want}}, fuel_item .. " for fuel",
          {least = M.minable_near(rec, fuel_item) and math.min(want, 10) or 1})
      end, "fuel:" .. fuel_item)
      -- (Gathered to spoil into the fuel: nothing burns until it has, two hours for a fish. The order says so meanwhile.)
      local from = w.short and action and action.kind == "mine" and action.args.name
      for _, name in ipairs(from and M.reach.spoils_into(fuel_item) or {}) do
        if name == from then
          w.waits = true
          w.short = {code = "fuel_spoiling", item = fuel_item, from = from, named = w.named, minutes = math.ceil(prototypes.item[from].get_spoil_ticks() / 3600)}
        end
      end
      -- (Fuel is coming: when it is out of reach again, that is said again.)
      if action then state(rec).no_fuel_said = nil return action end
      local looking = state(rec).base_look_at == game.tick
      -- (Coal counted that no trip takes, put into a chest by order for one: the round goes on with the world's own fuel, once.)
      if not looking and fuel_item ~= world then return maintenance(rec, w, refuel_only, true) end
      -- Nothing that burns is coming (the loops' spare is waited for, and a loop that is paused never has any): dug.
      if not looking and not rec.fuel_loops and M.minable_near(rec, fuel_item) then
        state(rec).no_fuel_said = nil
        return mine(fuel_item, want, "gathering " .. fuel_item .. " for fuel")
      end
      -- (Said once, in its own words; nothing while the base is still being looked through.)
      if not looking and not reachable and not state(rec).no_fuel_said then
        state(rec).no_fuel_said = true
        local chest, n = put_away.kept_back(rec, fuel_item)
        tell(rec, chest and "I leave the " .. n .. " " .. fuel_item .. " put in the chest at " .. serpent.line(util.pos(chest.position)) ..
          " by order (`take` takes it): with nothing else within reach the burners stay as they are while the goals go on."
          or "No " .. fuel_item .. " is left within reach to refuel the burners with: they stay as they are while the goals go on.")
      end
    end
  end
  local fuels = #todo > 0
  -- Plates the engineer already holds plenty of stay in the furnaces (taken when something needs them):
  -- a full inventory can't take coal, and then nothing gets refueled.
  if not refuel_only and e.get_main_inventory().count_empty_stacks() >= 3 then
    for _, furnace in ipairs(w.furnaces) do
      local output = furnace.get_output_inventory()
      local item = output and not output.is_empty() and output[1].valid_for_read and output[1].name
      if item and output.get_item_count() >= COLLECT_AT and e.get_item_count(item) < CARRY_MAX and may_visit(furnace) then
        todo[#todo + 1] = take(furnace)
      end
    end
    local has = supply.chest_has(rec, "build")
    for _, chest in ipairs(w.plate_chests) do
      for _, plate in ipairs({"iron-plate", "copper-plate"}) do
        local n = has(chest, plate)
        if n >= COLLECT_AT and e.get_item_count(plate) < CARRY_MAX and may_visit(chest) then
          todo[#todo + 1] = take(chest, plate, math.min(n, CARRY_MAX))
        end
      end
    end
  end
  if #todo == 0 then return nil end
  return round(rec, todo, fuels and "refueling machines" or "collecting plates", {may = may_visit, collects = not fuels})
end

-- Whether power or fuel is down: a boiler or burner drill of its own with nothing to burn, or a machine of its own short of power.
local function power_down(rec)
  local status = defines.entity_status
  for _, x in pairs(by_type.here(rec)) do
    if x.valid then
      local is = x.status
      if is == status.low_power or (is == status.no_power and x.is_connected_to_electric_network())
          or (is == status.no_fuel and (x.type == "boiler" or x.type == "mining-drill")) then return true end
    end
  end
  return false
end

-- Why making better turret ammo waits (nil: nothing does): read by combat/ammo_upgrade from rec.auto.ammo_waits.
function P.ammo_waits(rec)
  local s = rec.auto
  -- (Only for what will be seen to: keep-busy off, the works and the guard turrets are left, and a paused goal always is.)
  local keep_busy = (storage.keep_busy or {})[rec.id] == true
  local goals_run, hurt = goals.runnable(rec, keep_busy), goals.hurt(rec, keep_busy)
  if (keep_busy or goals_run[1] or hurt[1]) and power_down(rec) then return "power or fuel is down" end
  local e = rec.entity
  if rebuild.owed(rec) then return "something destroyed is to be put back" end
  if keep_busy and s and s.opened and s.home and ap_core.on_nauvis(rec) then
    pollution.status(rec, s.home)
    for _, guard in ipairs(places.spots(e.surface_index, e.force.index)) do
      if guard.near and guards.holds_rounds(rec, guard.place, rebuild.HOLD) then return "a guard turret is missing" end
    end
  end
end

function P.init(facade) M = facade end
-- (`mine` weighs a chest farther off against digging only for who is being decided for: said here for every caller, the keep-fed
-- order's tick and an order's refuelling trips decide outside keep-busy's `decide`.)
function P.maintenance(rec, w, refuel_only) return util.during(M, "deciding", rec, maintenance, rec, w, refuel_only) end
return P
