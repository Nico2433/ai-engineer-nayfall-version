-- Keeping machines running: refuel and collect plates (maintenance), the boilers' fuel, stuck drills.

local containers = require("scripts.core.containers")
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local core_proto = require("scripts.core.proto")
local crafts = require("scripts.crew.crafts")
local put_away = require("scripts.core.put_away")
local goals = require("scripts.production.goals")
local how_near = require("scripts.knowledge.calm")
local sources = require("scripts.knowledge.sources")
local ap_core = require("scripts.auto.autopilot_core")
local stocked = require("scripts.job.jobs_own_stock").stocked
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local by_type = require("scripts.core.built")
local parts = require("scripts.knowledge.parts")
local jobs = require("scripts.job.jobs")
local pollution = require("scripts.auto.pollution")
local places = require("scripts.knowledge.guard_places")
local guards = require("scripts.combat.guards")
local REFUEL = ap_core.REFUEL
local LOW = ap_core.LOW
local FILL = ap_core.FILL
local COLLECT_AT = ap_core.COLLECT_AT
local CARRY_MAX = ap_core.CARRY_MAX
local COAL_RESERVE = ap_core.COAL_RESERVE
local state = ap_core.state
local tell = ap_core.tell
local fuel = ap_survey.fuel
local ore_under = ap_survey.ore_under
local mine = ap_actions.mine
local insert = ap_actions.insert
local take = ap_actions.take
local route = ap_actions.route
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- Refueling and collecting

-- Boilers burn coal far faster than drills and furnaces (one at full load takes about 27 a minute), so
-- they're topped up sooner and fuller, or the power goes out between trips.
local BOILER_LOW, BOILER_REFUEL, BOILER_FILL = 15, 30, 50
local function low_at(b) return b.type == "boiler" and BOILER_LOW or LOW end
local function refuel_at(b) return b.type == "boiler" and BOILER_REFUEL or REFUEL end
local function fill_to(b) return b.type == "boiler" and BOILER_FILL or FILL end
-- A trip that sets an order of the owner's aside tops up whatever is under three quarters full, not only what is nearly low: one machine
-- left just above that line was another trip a little later.
local function top_at(b) return math.floor(fill_to(b) * 3 / 4) end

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
        if fi then short = short + math.max(0, FILL - fi.get_item_count(fuel)) end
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

-- Whether a visit to `entity` may be made: not where the walk is sure death (knowledge/calm). Asked once for the buildings of one
-- 32-tile square, of the walk to their middle, and only where a visit is wanted. What is left is asked again the next pass; said once
-- while it lasts (again only after LEFT_SAID with nothing left). Nor to one that kept refusing, or that a gun keeps it from.
local LEFT_SAID = 5 * 60 * 60
local function visits_to(rec, w)
  local function square(p) return math.floor(p.x / 32) .. ":" .. math.floor(p.y / 32) end
  local middles, asked = nil, {}
  return function(entity)
    local at = entity.position
    if ap_core.stop_rests(rec, at.x, at.y) or enemies.left_out(rec, at.x, at.y) then return false end
    if not middles then
      middles = {}
      for _, list in ipairs({w.burners, w.furnaces, w.plate_chests}) do
        for _, x in ipairs(list) do
          local p = x.position
          local m = middles[square(p)] or {x = 0, y = 0, n = 0}
          m.x, m.y, m.n = m.x + p.x, m.y + p.y, m.n + 1
          middles[square(p)] = m
        end
      end
    end
    local key = square(entity.position)
    if asked[key] == nil then
      local m = middles[key]
      local spot = m and {x = m.x / m.n, y = m.y / m.n} or entity.position
      local level, v = how_near.walk(rec.entity, spot)
      asked[key] = level ~= "death"
      if not asked[key] then
        local s = state(rec)
        if game.tick - (s.left_for_death or -LEFT_SAID) >= LEFT_SAID then
          tell(rec, "I leave the machines near " .. serpent.line(util.pos(spot)) .. " alone: walking there is sure death (" ..
            (v.units + v.guns + v.unknown) .. " enemies). I go back once it's safe.")
        end
        s.left_for_death = game.tick
      end
    end
    return asked[key]
  end
end

-- A stop of the fuel round. `rank`: how urgent, for route's cut (boilers first, then what is about to go out).
local function fuelling(entity, item, count, rank)
  local visit = insert(entity, item, count)
  visit.rank, visit.step.tag = rank, ap_core.FUEL_STOP
  return visit
end

-- `refuel_only`: just the refueling (during an order of the owner's, whose plates aren't taken here).
local function maintenance(rec, w, refuel_only, own_only)
  local e = rec.entity
  if not (refuel_only or own_only) then M.report_stuck_drills(rec) end
  -- This world's fuel: coal where the map makes it, else its own (Lignumis: peat); this round coal all the same when there is none
  -- of that in hand and coal is, in the pack or its chests.
  local world = goals.fuel_item(e.surface, e.force)
  local fuel_item = own_only and world or goals.work_fuel(e, 1, function() return stocked(rec)("coal") end)
  local coal = e.get_item_count(fuel_item)
  local todo, may_visit = {}, visits_to(rec, w)
  local urgent = false
  for _, b in ipairs(w.burners) do
    if fuel(b) < low_at(b) then urgent = true; break end
  end
  -- A loop that went out (all its drills empty) restarts with one coal.
  local dead, seen = {}, {}
  for _, drill in ipairs(w.loop_drills) do
    local partner = util.drill_target(drill)
    if not seen[drill.unit_number] and partner and fuel(drill) == 0 and fuel(partner) == 0 then
      dead[#dead + 1] = drill
      seen[partner.unit_number] = true
      urgent = true
    end
  end
  if not urgent then rec.fuel_wait = nil end
  if urgent then
    -- Each machine burns what fits its burner: the world's fuel where it does, else reach.fuel_for (a
    -- biolab: nutrients; Obsidiax's foundry: obsidian cubes), from what the engineer holds of it.
    -- (One coal stays for the loop that is to go up: P.coal_first.)
    local spare = {[fuel_item] = math.max(0, coal - (M.coal_first(rec, w) and 1 or 0))}
    local quality = {} -- (of a fuel held only in a higher one)
    -- The best of what it carries, not spoken for, that `burner` takes beside the world's fuel: that before a trip for more.
    local function carried(burner, b)
      local names = {}
      for _, s in ipairs(e.get_main_inventory().get_contents()) do
        local name = s.name
        if name ~= fuel_item and not spare[name] then
          spare[name] = math.min(crafts.free(rec, name, "kit"), e.get_item_count({name = name, quality = "normal"}))
        end
        -- (Only what a hand gets from the ground: rocket fuel held for the silo isn't burnt.)
        if name ~= fuel_item and spare[name] > 0 and #sources.hand(name) > 0 and not goals.drill_refuses(b, name) then names[#names + 1] = name end
      end
      return core_proto.best_fuel(names, burner.fuel_categories)
    end
    local function fuel_of(b)
      local burner = M.reach.burner(b.prototype)
      -- (Nothing here fuels it, but what has come from elsewhere does.)
      local brought = goals.outside and goals.outside.brought_fuel(rec, b.prototype)
      if brought then
        if spare[brought] == nil then spare[brought] = e.get_item_count(brought) end
        return brought
      end
      if not (burner and burner.fuel_categories) or M.reach.burns(burner, fuel_item) then
        -- (None of it left to give, but coal held: that before more is gathered: goals.work_fuel.)
        local other = spare[fuel_item] <= 0 and burner and carried(burner, b)
        if not other then return fuel_item end
        -- (A slot still holding another fuel burns out first: more isn't gathered with something to burn in the pack.)
        if not b.get_fuel_inventory().can_insert{name = other, count = 1} then return nil end
        return other
      end
      local f = M.reach.fuel_for(b.prototype, e.surface, e.force, M.search_center(rec))
      if not f or e.get_item_count({name = f, quality = "normal"}) == 0 then
        local held, q = M.reach.held_fuel(burner, e)
        if held then f, quality[held] = held, q ~= "normal" and q or nil end
      end
      if f and spare[f] == nil then spare[f] = e.get_item_count({name = f, quality = quality[f] or "normal"}) end
      return f
    end
    local world_dead = false
    for _, drill in ipairs(dead) do
      local f = may_visit(drill) and fuel_of(drill) or nil
      if f == fuel_item then world_dead = true end
      if f and spare[f] > 0 then todo[#todo + 1] = fuelling(drill, f, 1, 2); spare[f] = spare[f] - 1 end
    end
    local low = {}
    for _, b in ipairs(w.burners) do
      local f = fuel(b)
      if f < (refuel_only and top_at(b) or refuel_at(b)) then low[#low + 1] = {entity = b, fuel = f, fill = fill_to(b)} end
    end
    -- Boilers first (everything electric stops without them), then the emptiest.
    table.sort(low, function(a, b)
      local ab, bb = a.entity.type == "boiler", b.entity.type == "boiler"
      if ab ~= bb then return ab end
      return a.fuel < b.fuel
    end)
    local need = 0
    -- (A by-product of the fuel drills that burns, peat's wood: used up first, in slots that take it.)
    local res = M.fuel_resource(fuel_item)
    local extra = {}
    for _, p in ipairs(res and prototypes.entity[res].mineable_properties.products or {}) do
      local other = p.name ~= fuel_item and prototypes.item[p.name]
      if other and other.fuel_value > 0 then extra[#extra + 1] = p.name end
    end
    for _, l in ipairs(low) do
      local f = may_visit(l.entity) and fuel_of(l.entity) or nil
      for _, name in ipairs(f == fuel_item and extra or {}) do
        local slot = l.entity.get_fuel_inventory()
        spare[name] = spare[name] or e.get_item_count(name)
        if spare[name] > 0 and slot.can_insert({name = name, count = 1}) and not goals.drill_refuses(l.entity, name) then f = name; break end
      end
      -- (A fuel slot holding another fuel can't take it: a burner inserter fuels itself from what it carries,
      -- a farm's from the fruit, and the insert failed again every minute, stopping everything else.)
      local fi = f and l.entity.get_fuel_inventory()
      if fi and not fi.can_insert({name = f, quality = quality[f], count = 1}) then f = nil end
      -- (A fuel of another kind, Obsidiax's cubes of 50 MJ, is only topped up to a few.)
      local fill = f and f ~= fuel_item and f ~= "coal" and math.min(l.fill, M.OTHER_FILL) or l.fill
      -- (A fuel only a hand machine of ours makes (Obsidiax's cubes): FUEL_RESERVE of it stays for that machine, which makes more;
      -- another burner is given the rest, and one empty burner one even from the reserve.)
      local available = f and spare[f] or 0
      if f and f ~= fuel_item and not M.is_hand_machine(rec, l.entity) and M.hand_made(rec, f) then
        available = math.max(spare[f] - M.FUEL_RESERVE, l.fuel < 1 and math.min(spare[f], 1) or 0)
      end
      local n = f and math.min(fill - l.fuel, available) or 0
      if n > 0 then
        local visit = fuelling(l.entity, f, n, l.entity.type == "boiler" and 1 or l.fuel < low_at(l.entity) and 2 or nil)
        visit.step.quality = quality[f]
        todo[#todo + 1] = visit
        spare[f] = spare[f] - n
      end
      if f == fuel_item then need = need + l.fill - l.fuel end
      l.other = f and f ~= fuel_item and spare[f] <= 0 and fill - l.fuel > 0 and f or nil
    end
    -- A machine low on a fuel the engineer holds none of and the world doesn't give (Obsidiax's cubes, which a foundry smelting
    -- the bacteria makes beside the plates): got like any item, smelted by hand when that's the way (hand_smelt).
    if #todo == 0 then
      for _, l in ipairs(low) do
        if l.other then
          local action, why = M.nested(rec, function()
            return M.get_items(rec, w, {{l.other, M.OTHER_FILL - l.fuel}}, "fuel for the " .. l.entity.name)
          end, "fuel:" .. l.other)
          if action then return action end
          -- (Nothing to be had: said on the goals whose machines wait for it, goals.note_waiting.)
          rec.fuel_wait = {text = "no " .. l.other .. " for the " .. l.entity.name .. (why and (": " .. why) or ""), tick = game.tick}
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
      local action = M.nested(rec, function()
        return M.get_items(rec, w, {{fuel_item, e.get_item_count(fuel_item) + want}}, fuel_item .. " for fuel",
          {least = M.minable_near(rec, fuel_item) and math.min(want, 10) or 1})
      end, "fuel:" .. fuel_item)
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
    for _, chest in ipairs(w.plate_chests) do
      for _, plate in ipairs({"iron-plate", "copper-plate"}) do
        local n = chest.get_item_count(plate)
        if n >= COLLECT_AT and e.get_item_count(plate) < CARRY_MAX and may_visit(chest) then
          todo[#todo + 1] = take(chest, plate, math.min(n, CARRY_MAX))
        end
      end
    end
  end
  if #todo == 0 then return nil end
  local action = route(rec, todo, fuels and "refueling machines" or "collecting plates")
  -- (A stop that refuses is passed over and the rest are fuelled: autopilot_core.tally_stops counts each by itself.)
  action.args.tolerant = fuels or nil
  return action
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
  if keep_busy and ap_core.on_nauvis(rec) and s and s.works and s.works.surface == e.surface.name
      and jobs.robots_owed(rec, s.works, parts.lost(s.works)) > 0 then
    return "something destroyed is to be put back"
  end
  for _, list in ipairs({goals_run, hurt}) do
    for _, goal in ipairs(list) do
      if goal.lost and jobs.robots_owed(rec, goal, parts.lost(goal)) > 0 then return "something destroyed is to be put back" end
    end
  end
  if keep_busy and s and s.opened and s.home and ap_core.on_nauvis(rec) then
    pollution.status(rec, s.home)
    for _, guard in ipairs(places.spots(e.surface_index, e.force.index)) do
      if guard.near and not guards.covered(rec, guard.place) then return "a guard turret is missing" end
    end
  end
end

function P.init(facade) M = facade end
-- (`mine` weighs a chest farther off against digging only for who is being decided for: said here for every caller, the keep-fed
-- order's tick and an order's refuelling trips decide outside keep-busy's `decide`.)
function P.maintenance(rec, w, refuel_only) return util.during(M, "deciding", rec, maintenance, rec, w, refuel_only) end
return P
