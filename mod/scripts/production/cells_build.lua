-- Building a goal's cells: belt lines, fluid lines and the column itself.
-- Part of cells (facade): this file's functions are installed on the facade table by init(M, shared).

local rates = require("scripts.core.rates")
local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local containers = require("scripts.core.containers")
local geometry = require("scripts.core.geometry")
local goals = require("scripts.production.goals")
local plan = require("scripts.knowledge.plan")
local bus = require("scripts.production.bus")
local lines = require("scripts.production.lines")
local belt_line = require("scripts.production.belt_line")
local reach = require("scripts.knowledge.reach")
local site = require("scripts.production.site")
local fluid_line = require("scripts.production.fluid_line")
local piped = require("scripts.production.piped_column")

local P = {}

function P.init(M, shared)
  local CHEST = shared.CHEST
  local INSERTER = shared.INSERTER
  local MALL_STACKS = shared.MALL_STACKS
  local MAX_STEPS = shared.MAX_STEPS
  local PASSABLE = shared.PASSABLE
  local take_down = shared.take_down
  local arrange = shared.arrange
  local belt_makeable = shared.belt_makeable
  local block_places = shared.block_places
  local CELL_STEP = shared.CELL_STEP
  local can_long_kit = shared.can_long_kit
  local cell_tasks = shared.cell_tasks
  local find_column = shared.find_column
  local keep_out = shared.keep_out
  local key = shared.key
  local kit = shared.kit

  -- Places the goal's column (what's missing of it).
  -- A goal with a line (lines.lua): drills feeding furnaces by themselves, placed on the resource.
  -- A belt line (goal.line.mode "belt", belt_line.lua): drills onto one belt, furnaces taking ore and fuel off it,
  -- the fuel from a chest at the belt's head.
  local function build_line(rec, w, goal, h)
    local s, e = h.state(rec), rec.entity
    local L = goal.line
    local belt = L.mode == "belt"
    if not goal.block then
      local b, code, why
      -- (A belt line's site is searched for over several calls, a bounded share each: belt_line.step.)
      if belt then b, code, why = belt_line.step(rec, goal, goal.site or s.home or e.position, keep_out(rec, s, h))
      else b, why = lines.place(rec, goal, goal.site or s.home or e.position, keep_out(rec, s, h)) end
      if not b and belt and not code then return nil, "planning the " .. goal.item .. " belt line" end
      if not b then return nil, why, true, code end
      goal.block = b goals.touch(goal, rec.id)
      if belt then
        local fuel_from = L.fuel_drills and (" from " .. L.fuel_drills .. " drills on the " .. L.fuel_resource .. " beside its head")
          or " from a chest at its head that I keep filled"
        h.tell(rec, "Building the " .. goal.item .. " belt line on the " .. L.resource .. (b.belt.fitted and " (fitted to the patch's shape)" or "") ..
          ": " .. L.drills .. " " .. L.drill .. "s onto a " ..
          L.belt .. ", " .. L.furnaces .. " " .. L.furnace .. "s taking the ore" .. (L.fuel and (" and " .. L.fuel .. " off it, the " .. L.fuel ..
          fuel_from) or " off it") .. ".")
      else
        h.tell(rec, "Building the " .. goal.item .. " line on the " .. L.resource .. ": " .. L.units ..
          " drill" .. (L.units > 1 and "s" or "") .. " feeding furnaces by themselves.")
      end
    end
    -- Fuel for the burner inserters still to place, gathered with the parts: they're primed as they go up.
    local extra
    local b = goal.block
    local name = kit(b).inserter
    local ins = prototypes.entity[name]
    local f = ins and ins.burner_prototype and goals.fuel_item(e.surface, e.force)
    local places = belt and belt_line.places(goal) or lines.places(b)
    if f and prototypes.item[f] then
      local missing = 0
      for _, pl in ipairs(places) do
        if pl[1] == name and not util.standing(e.surface, e.force, name, pl[2].position) then missing = missing + 1 end
      end
      if missing > 0 then extra = {{f, missing * util.PRIME_FUEL}} end
    end
    local action, waiting, steps = h.place_all(rec, w, places, extra, goal.item .. " line")
    if not steps then return action, waiting end
    if #steps == 0 then
      goal.block.placed = true
      return nil
    end
    local partial = #steps > MAX_STEPS
    while #steps > MAX_STEPS do table.remove(steps) end
    return {kind = "steps", describe = "building the " .. goal.item .. " line", args = {steps = steps},
      info = {label = goal.item .. " line", partial = partial}}
  end

  -- A placed belt line's fuel chest, refilled by watermarks (ACTIVE or COMPLETE): once under BELT_FUEL_LOW it's
  -- filled to BELT_FUEL_HIGH (at most a stack) with the line's fuel, gathered like any other (`goal.fuel_refill`
  -- until it's there). It's never collected from or cleaned. An action, or nil and what it waits for; an empty
  -- chest is the goal's problem (`goal.belt_problem`) until fuel is in it again.
  local BELT_FUEL_LOW, BELT_FUEL_HIGH = 10, 50

  local function keep_belt(rec, w, goal, h)
    local b, L = goal.block, goal.line
    -- (A line with fuel drills has no chest: its feeder brings the fuel.)
    if not (b and b.placed and b.belt and L.fuel and b.belt.fuel_chest) then return nil end
    local chest = belt_line.fuel_chest(rec, goal)
    -- (Gone: the finished line's parts check puts it back; said meanwhile.)
    if not chest then
      goal.belt_problem = "NO_FUEL_CHEST: the fuel chest at the " .. goal.item .. " line's head is gone; it's put back with the line's missing parts"
      return nil
    end
    local fuel = L.fuel
    local have = chest.get_item_count(fuel)
    local high = math.min(BELT_FUEL_HIGH, prototypes.item[fuel].stack_size)
    if have >= high or (have >= BELT_FUEL_LOW and not goal.fuel_refill) then
      goal.fuel_refill, goal.belt_problem = nil, nil
      return nil
    end
    goal.fuel_refill = true
    goal.belt_problem = have == 0 and ("NO_FUEL: the fuel chest at the " .. goal.item .. " line's head is empty; bringing " .. fuel) or nil
    local e = rec.entity
    local want = high - have
    if e.get_item_count(fuel) < want then
      local action, waiting, busy = h.get_items(rec, w, {{fuel, want}}, goal.item .. " line's fuel")
      if busy then return action, waiting end
    end
    local held = e.get_item_count(fuel)
    if held == 0 then return nil, "gathering " .. fuel .. " for the " .. goal.item .. " line's fuel chest" end
    return {kind = "steps", describe = "filling the " .. goal.item .. " line's fuel chest",
      args = {steps = {{action = "insert", item = fuel, count = math.min(want, held), x = chest.position.x, y = chest.position.y}}}}
  end

  -- How a fluid line's burner machine `proto` gets its fuel, in this order: one obtainable here (goals.burner_fuel:
  -- made or gathered, `made`), one the engineer holds that burns in it, else (only for the owner's goals, the line
  -- being their request as a farm is) one a starter chest near `home` holds, `chests` sorted by position. The chest
  -- search (64 tiles round home) runs only when the rest gives nothing and at most every FLUID_CHEST_CHECK ticks
  -- (`F.chest_at`). Nil when nothing fuels it now.
  local FLUID_CHEST_CHECK = 600

  local function fluid_fuel(e, goal, proto, home)
    local burner = proto.burner_prototype
    if not burner then return nil, false, {} end
    local surface = e.surface
    local fuel = goals.burner_fuel(proto, surface, e.force, home)
    if fuel then return fuel, true, {} end
    for _, f in ipairs(reach.fuels()) do
      if reach.burns(burner, f.name) and e.get_item_count(f.name) > 0 then return f.name, false, {} end
    end
    local F = goal.block.fluid
    if goal.origin ~= "PLAYER" or game.tick < (F.chest_at or 0) then return nil, false, {} end
    local chests = surface.find_entities_filtered{position = home, radius = goals.STARTER_RADIUS, type = containers.CHEST_TYPES, force = "neutral"}
    table.sort(chests, function(a, c)
      if a.position.x ~= c.position.x then return a.position.x < c.position.x end
      return a.position.y < c.position.y
    end)
    for _, f in ipairs(reach.fuels()) do
      if reach.burns(burner, f.name) then
        for _, c in ipairs(chests) do
          if c.get_item_count(f.name) > 0 then return f.name, false, chests end
        end
      end
    end
    F.chest_at = game.tick + FLUID_CHEST_CHECK
    return nil, false, {}
  end

  -- Take steps from `chests` for up to `want` of `item`, and how many.
  local function chest_takes(chests, item, want)
    local takes, got = {}, 0
    for _, c in ipairs(chests) do
      local n = math.min(c.get_item_count(item), want - got)
      if n > 0 then
        takes[#takes + 1] = {action = "take", item = item, count = n, x = c.position.x, y = c.position.y}
        got = got + n
      end
    end
    return takes, got
  end

  -- A goal with a fluid line (fluid_line.lua): a pump on a shore near home piped to its one machine, an inserter
  -- and chest for the output. Laid out once (kept in goal.block), built with the usual place steps, the machine
  -- primed with its fuel. Fourth result: the code when it can't be laid out (NO_FLUID_SITE, NO_PIPE_ROUTE,
  -- NO_POWER_LINE).
  -- A fluid line's burner machine is topped up to FLUID_FUEL once its fuel slot is empty: small batches, so a farm's
  -- tower burning the same fuel from the same starter chest (Obsidiax's cubes) gets its share too while there is any.
  local FLUID_FUEL = 3

  local function build_fluid(rec, w, goal, h)
    local s, e = h.state(rec), rec.entity
    local home = goal.site or s.home or e.position
    if not goal.block then
      -- (Stepped: a share of the search a tick, one goal at a time across owners; the claims are read when it starts and
      -- again as the layout is published, and the block is kept in the same tick.)
      local b, code, why = fluid_line.step(rec, goal, home, function(near) return keep_out(rec, s, h, nil, near) end, M)
      if code then return nil, why, true, code end
      if not b then return nil, "planning the " .. goal.item .. " fluid line" end
      goal.block = b goals.touch(goal, rec.id)
      local F = b.fluid
      h.tell(rec, "Building the " .. goal.item .. " fluid line: " .. (F.pump.entity:find("^[aeiou]") and "an " or "a ") .. F.pump.entity .. " on the " .. F.fluid .. " at " ..
        serpent.line(util.pos(F.pump.position)) .. ", " .. #F.pipes .. " pipe" .. (#F.pipes == 1 and "" or "s") .. " to " .. (F.machine.entity:find("^[aeiou]") and "an " or "a ") ..
        F.machine.entity .. " making " .. goal.item .. ", its output into a chest" ..
        (b.row and #b.row > 0 and (", and " .. #b.row .. " more machine" .. (#b.row == 1 and "" or "s") .. " with their own outputs on the same header") or "") .. ".")
    end
    local b = goal.block
    local F = b.fluid
    -- The machine's fuel (a burner: Obsidiax's ice foundry burns obsidian cubes), gathered with the parts when the
    -- machine goes up now, and put in after it.
    home = F.home or home
    local proto = prototypes.entity[F.machine.entity]
    local standing = util.standing(e.surface, e.force, F.machine.entity, F.machine.position)
    local extra, fuel
    if proto.burner_prototype and not standing then
      local made, chests
      fuel, made, chests = fluid_fuel(e, goal, proto, home)
      if fuel and e.get_item_count(fuel) < FLUID_FUEL then
        if made then extra = {{fuel, FLUID_FUEL}}
        else
          local takes = chest_takes(chests, fuel, FLUID_FUEL - e.get_item_count(fuel))
          if #takes > 0 then
            return {kind = "steps", describe = "taking " .. fuel .. " for the " .. F.machine.entity .. " from the starter chest",
              args = {steps = takes}, info = {label = goal.item .. " fluid line"}}
          end
        end
      end
    end
    local action, waiting, steps = h.place_all(rec, w, fluid_line.places(b, e.surface, e.force, goal, rec), extra, goal.item .. " fluid line")
    if not steps then return action, waiting end
    -- (Right after the machine goes up, so a batch cut short still fuels it.)
    for i, st in ipairs(fuel and e.get_item_count(fuel) > 0 and steps or {}) do
      if st.action == "place" and st.item == F.machine.item then
        table.insert(steps, i + 1, {action = "insert", item = fuel, count = math.min(FLUID_FUEL, e.get_item_count(fuel)),
          x = F.machine.position.x, y = F.machine.position.y})
        break
      end
    end
    if #steps == 0 then
      local ok, why = fluid_line.built(rec, goal)
      -- (nil: the sweep it asks for goes on a slice a tick; the line is checked once it's done.)
      if ok == nil then return nil, "checking the " .. goal.item .. " fluid line" end
      if not ok then return nil, "the " .. goal.item .. " fluid line: " .. why end
      b.placed = true
      return nil
    end
    local partial = #steps > MAX_STEPS
    while #steps > MAX_STEPS do table.remove(steps) end
    return {kind = "steps", describe = "building the " .. goal.item .. " fluid line", args = {steps = steps},
      info = {label = goal.item .. " fluid line", partial = partial}}
  end

  -- Keeping a placed fluid line going, from the goal's diagnosis (goals.evaluate's `fluid_diag`, fluid_line.diagnose):
  --  * a missing part (destroyed: MISSING_PART) is put back at its saved spot, never anything else or anyone else's,
  --    whatever else is the matter (a full chest too); said once per break. A rebuild that failed MAX_FAILS times
  --    waits 10 game minutes (`goal.fluid_retry`, set by autopilot's job handling), said once;
  --  * a part the owner mined (OWNER_REMOVED) isn't put back: said once, the line is down until it's back;
  --  * the machine refuelled to FLUID_FUEL once its fuel slot is empty (fluid_fuel's order); the burner inserter fed
  --    from what's held; while the inserter is out, the machine's output carried into the chest by hand.
  -- A full chest, a crafting machine or a starved one never starts a rebuild: only a missing part does. An action, or
  -- nil and what's wrong.
  -- A fluid line whose recipe takes items besides its fluid (concrete: iron ore and stone bricks): each input chest is
  -- stocked from what proves its supply, an output chest of the owner's own other goals (goals.suppliers, scoped to the owner;
  -- never the goal's own), else what the base supplies (get_items), when it holds under FLUID_LOW crafts' worth, up to FLUID_FILL
  -- crafts' (or two stacks). What is held goes in first; what is taken never exceeds what the chest can still take (a chest full of
  -- another item is INPUT_BLOCKED, said by diagnose, and left alone). The chosen suppliers are kept on the goal (`F.supply`: a
  -- goal and the chests' unit numbers, found again only when one is gone or after SUPPLY_RECHECK ticks, and only when the
  -- tick's budget affords the search), and every take and insert step carries the unit number it was planned for: the transfer
  -- checks it again when it runs. Adds the steps to `steps`; or an action/why when the engineer has to gather first.
  local FLUID_LOW, FLUID_FILL = 10, 40

  local SUPPLY_RECHECK, SUPPLY_RETRY, SUPPLY_SEARCH = 3600, 600, 8

  -- The supplier chests for `item` kept on the goal: {{goal, units}}, searched (goals.suppliers over the owner's goals, then
  -- each chest by position on this force's side) only when none is kept or one has gone, within the tick's budget.
  local function supply_for(rec, goal, item)
    -- (A row's machines share what is kept: the suppliers are the line's, one search for all of them.)
    local e, F = rec.entity, (goal.slot_of or goal).block.fluid
    F.supply = F.supply or {}
    local kept = F.supply[item]
    -- (A kept chest: by position, and only the one with the unit number it was chosen with.)
    local function resolve(ref)
      local c = e.surface.find_entities_filtered{type = "container", position = ref.pos, radius = 0.6, force = e.force}[1]
      return c and c.unit_number == ref.unit and c or nil
    end
    local function chests_of(list)
      local out, gone = {}, false
      for _, sup in ipairs(list) do
        for _, ref in ipairs(sup.refs) do
          local c = resolve(ref)
          if c then out[#out + 1] = c else gone = true end
        end
      end
      return out, gone
    end
    if kept then
      local out, gone = chests_of(kept.list)
      if not gone and (#kept.list > 0 or game.tick < kept.retry) and game.tick - kept.at < SUPPLY_RECHECK then return out end
      if #kept.list == 0 and game.tick < kept.retry then return out end
    end
    -- (A search: the owner's goals, a chest looked for each, paid from the budget; with none left, what is kept stands.)
    if not util.afford(SUPPLY_SEARCH) then return kept and (chests_of(kept.list)) or {} end
    local list = {}
    for _, sup in ipairs(goals.suppliers(e.surface.name, rec.id)[item] or {}) do
      if not (sup.goal == goal.id and sup.engineer == rec.id) then
        local refs = {}
        for _, cp in ipairs(sup.chests) do
          local c = e.surface.find_entities_filtered{type = "container", position = cp, radius = 0.6, force = e.force}[1]
          if c and c.unit_number then refs[#refs + 1] = {unit = c.unit_number, pos = {x = c.position.x, y = c.position.y}} end
        end
        if #refs > 0 then list[#list + 1] = {goal = sup.goal, refs = refs} end
      end
    end
    F.supply[item] = {at = game.tick, retry = game.tick + SUPPLY_RETRY, list = list}
    return (chests_of(list))
  end

  local function feed_fluid_inputs(rec, w, goal, h, steps)
    local b, e = goal.block, rec.entity
    local F = b.fluid
    if not F.inputs then return nil end
    for _, inp in ipairs(F.inputs) do
      local chest = inp.item and util.standing(e.surface, e.force, prototypes.item[b.kit.chest].place_result.name, inp.chest)
      if chest then
        local amount = inp.amount or 1
        local inv = chest.get_inventory(defines.inventory.chest)
        local have = chest.get_item_count(inp.item)
        -- (A chest that can't take the item at all, full of something else: not fed; diagnose says INPUT_BLOCKED.)
        local room = inv.get_insertable_count(inp.item)
        if have < amount * FLUID_LOW and room > 0 then
          local want = math.min(amount * FLUID_FILL, prototypes.item[inp.item].stack_size * 2) - have
          want = math.min(want, room)
          local held = e.get_item_count(inp.item)
          local got = 0
          if held < want then
            for _, c in ipairs(supply_for(rec, goal, inp.item)) do
              if got + held < want then
                local takes, n = chest_takes({c}, inp.item, want - held - got)
                for _, st in ipairs(takes) do st.expect_unit = c.unit_number; steps[#steps + 1] = st end
                got = got + n
              end
            end
            if got == 0 and goals.SUPPLIED[inp.item] then
              local action, waiting, busy = h.get_items(rec, w, {{inp.item, want}}, goal.item .. " fluid line")
              if busy then return action, waiting end
              held = e.get_item_count(inp.item)
            end
          end
          local put = math.min(want, held + got)
          if put > 0 then
            steps[#steps + 1] = {action = "insert", item = inp.item, count = put, x = chest.position.x, y = chest.position.y, expect_unit = chest.unit_number}
          end
        end
      end
    end
    return nil
  end

  local FLUID_COLLECT = 5

  local function keep_fluid(rec, w, goal, h)
    local b = goal.block
    if not (b and b.placed and b.fluid) then return nil end
    local s, e = h.state(rec), rec.entity
    local F = b.fluid
    -- (Where the line was planned from: the starter chests are looked for there, wherever the engineer is.)
    local home = F.home or goal.site or s.home or e.position
    local d = goal.fluid_diag or {}
    local code, text, structural = d.code, d.text, d.structural
    -- (Said once per break: the key is the code, so a count going down as parts come back isn't said again.)
    local function say(extra)
      local key = tostring(code) .. (extra and ":retry" or "")
      if F.told ~= key then
        F.told = key
        h.tell(rec, "The " .. goal.item .. " fluid line: " .. text .. (extra or (code == "MISSING_PART" and "; putting it back." or ".")))
      end
    end
    -- The upkeep of the line's machines (fuel, inserters' fuel, output carried by hand, input chests): all of them, or all but
    -- slot `skip`, whose fault is being dealt with. An action, or what it waits for; nothing when there's nothing to do.
    local function upkeep(skip)
      local steps = {}
      -- Each machine of the row in turn (a line of one: just the first): its fuel, its inserters' fuel, its output carried by hand
      -- while the inserter is out, its input chests stocked. `sg` is the goal as that slot sees it (fluid_line.slots).
      local function keep_slot(sg)
        local goal, b = sg, sg.block
        local F = b.fluid
        local first = #steps
        local m = fluid_line.machine(rec, goal)
        local fi = m and m.prototype.burner_prototype and m.get_fuel_inventory()
        if fi and fi.is_empty() then
          local fuel, made, chests = fluid_fuel(e, goal, m.prototype, home)
          if fuel then
            local held = e.get_item_count(fuel)
            if made and held == 0 then
              local action, waiting, busy = h.get_items(rec, w, {{fuel, FLUID_FUEL}}, goal.item .. " fluid line")
              if busy then return action, waiting end
            end
            local takes, got = chest_takes(chests, fuel, math.max(0, FLUID_FUEL - held))
            for _, st in ipairs(takes) do steps[#steps + 1] = st end
            if held + got > 0 then
              steps[#steps + 1] = {action = "insert", item = fuel, count = math.min(FLUID_FUEL, held + got), x = m.position.x, y = m.position.y}
            end
          end
        end
        -- A burner inserter with an empty fuel slot is given fuel: the world's first, else any fuel held that burns in it. The output
        -- inserter, and each input inserter the same way.
        local function refuel(ins)
          local ifuel = ins and ins.prototype.burner_prototype and ins.get_fuel_inventory()
          if not (ifuel and ifuel.is_empty()) then return false end
          local burner = ins.prototype.burner_prototype
          local pick
          local world = goals.fuel_item(e.surface, e.force)
          if reach.burns(burner, world) and e.get_item_count(world) > 0 then pick = world end
          for _, f in ipairs(pick and {} or reach.fuels()) do
            if not pick and reach.burns(burner, f.name) and e.get_item_count(f.name) > 0 then pick = f.name end
          end
          if pick then
            steps[#steps + 1] = {action = "insert", item = pick, count = math.min(util.PRIME_FUEL, e.get_item_count(pick)),
              x = ins.position.x, y = ins.position.y, expect_unit = ins.unit_number}
            return true
          end
          return false
        end
        local ins = util.standing(e.surface, e.force, prototypes.item[F.inserter.item].place_result.name, F.inserter.position)
        local ifuel = ins and ins.prototype.burner_prototype and ins.get_fuel_inventory()
        local out_of_fuel = ifuel and ifuel.is_empty() and ins.status == defines.entity_status.no_fuel
        if refuel(ins) then out_of_fuel = false end
        for _, inp in ipairs(F.inputs or {}) do
          refuel(util.standing(e.surface, e.force, prototypes.item[inp.inserter.item].place_result.name, inp.inserter.position))
        end
        -- (The inserter out of fuel: what the machine made goes into the chest by hand, if the chest takes it.)
        local chest = util.standing(e.surface, e.force, prototypes.item[b.kit.chest].place_result.name, F.chest)
        local out = m and m.get_output_inventory()
        local made_n = prototypes.item[goal.item] and out and out.get_item_count(goal.item) or 0 -- (a fluid goal's product isn't an item)
        if out_of_fuel and chest and made_n >= FLUID_COLLECT and prototypes.item[goal.item] and chest.get_inventory(defines.inventory.chest).can_insert({name = goal.item, count = made_n}) then
          steps[#steps + 1] = {action = "take", item = goal.item, count = made_n, x = m.position.x, y = m.position.y}
          steps[#steps + 1] = {action = "insert", item = goal.item, count = made_n, x = chest.position.x, y = chest.position.y}
        end
        -- The input chests of a recipe taking items besides its fluid are kept stocked (feed_fluid_inputs).
        if not out_of_fuel or #steps == first then
          local action, waiting = feed_fluid_inputs(rec, w, goal, h, steps)
          if action or waiting then return action, waiting end
        end
        return nil
      end
      for k, sg in ipairs(fluid_line.slots(goal)) do
        -- (Not the machine the fault is in: the healthy ones are kept going while it is mended.)
        if k ~= skip then
          local action, waiting = keep_slot(sg)
          if action or waiting then return action, waiting end
        end
      end
      if #steps > 0 then
        return {kind = "steps", describe = "keeping the " .. goal.item .. " fluid line going", args = {steps = steps},
          info = {label = goal.item .. " fluid line"}}
      end
      return nil
    end
    -- A fault in one machine of a row leaves the others' upkeep going (a line of one: nothing else to keep).
    local function others()
      if not ((b.row and #b.row > 0) or #fluid_line.slots(goal) > 1) then return nil end
      return upkeep(d.slot)
    end
    if code == "MISSING_PART" then
      local retry = goal.fluid_retry
      if retry and game.tick < retry.at then
        say("; putting it back failed " .. 3 .. " times (" .. tostring(retry.why) .. "), trying again in " ..
          math.ceil((retry.at - game.tick) / 3600) .. " minutes.")
        local oa, ow = others()
        if oa or ow then return oa, ow end
        return nil, text .. "; trying again later"
      end
      goal.fluid_retry = nil
      -- (The verdict may be a stale one: a part a player removed since is OWNER_REMOVED, one put back since is nothing. The
      -- line is looked at in full now, and each missing part is checked on its own as the places are made.)
      local c2, t2, st2, pending, slot2 = fluid_line.diagnose(rec, goal, "fresh")
      if pending then
        local oa, ow = others()
        if oa or ow then return oa, ow end
        return nil, "checking the " .. goal.item .. " fluid line before putting a part back"
      end
      goal.fluid_diag = {code = c2, text = t2, structural = st2, slot = slot2, tick = game.tick}
      code, text = c2, t2
      if c2 ~= "MISSING_PART" then
        if c2 and st2 then say() elseif not c2 then F.told = nil end
        local oa, ow = others()
        if oa or ow then return oa, ow end
        return nil, c2 and t2 or nil
      end
      say()
      local action, why = build_fluid(rec, w, goal, h)
      if action then return action end
      local oa, ow = others()
      if oa or ow then return oa, ow end
      return nil, why or text
    end
    if structural then
      say()
      local oa, ow = others()
      if oa or ow then return oa, ow end
      return nil, text
    end
    F.told = nil
    local action, waiting = upkeep(nil)
    if action or waiting then return action, waiting end
    return nil, code and text or nil
  end

  -- A column with no place for all its machines (Obsidiax: warm ground is a strip along the lava) is built with fewer: one machine less
  -- each time the search comes up empty, the one whose loss costs the least rate (the first such in task order), down to one a recipe.
  -- The goal's rate is then what the machines left make, at most what was asked; goal.full keeps what was asked (rate, each task's count
  -- and rate). False when there is none to drop: everything is put back as asked, and the goal blocks.
  local function shrink_column(goal)
    local full = goal.full
    if not full then
      full = {rate = goal.rate, tasks = {}}
      for i, t in ipairs(goal.tasks) do full.tasks[i] = {count = t.count, rate = t.rate} end
    end
    -- What `count` machines of task i give, as a share of the rate the plan asks of it.
    local function share(i, count)
      local t, asked = goal.tasks[i], full.tasks[i].rate
      local r, proto = prototypes.recipe[t.target], prototypes.entity[t.machine]
      if not (r and proto and asked and asked > 0) then return 1 end
      local bonus = rates.bonus(goal.force and game.forces[goal.force] or game.forces.player, t.target, proto)
      return count * plan.crafting_speed(proto) * 60 / r.energy * rates.yield(r, t.item, bonus) / asked
    end
    local drop, best
    for i, t in ipairs(goal.tasks) do
      if t.kind == "BUILD" and (t.count or 1) > 1 then
        local left = share(i, t.count - 1)
        if not best or left > best + 1e-9 then drop, best = i, left end
      end
    end
    if not drop then
      goal.rate, goal.full, goal.capped = full.rate, nil, nil
      for i, t in ipairs(goal.tasks) do t.count, t.rate = full.tasks[i].count, full.tasks[i].rate end
      return false
    end
    goal.full = full
    goal.tasks[drop].count = goal.tasks[drop].count - 1
    local factor = 1
    for i, t in ipairs(goal.tasks) do
      if t.kind == "BUILD" then factor = math.min(factor, share(i, t.count or 1)) end
    end
    goal.rate = full.rate * factor
    for i, t in ipairs(goal.tasks) do
      if full.tasks[i].rate then t.rate = math.floor(full.tasks[i].rate * factor * 10 + 0.5) / 10 end
    end
    return true
  end

  -- What a column built with fewer machines than asked says (goal status, rate_capped).
  local function capped_note(goal, c, surface)
    local built, asked = 0, 0
    for i, t in ipairs(goal.tasks) do
      if t.kind == "BUILD" then built, asked = built + (t.count or 1), asked + (goal.full.tasks[i].count or 1) end
    end
    local lava
    for _, name in ipairs(c.machines) do
      if site.needs_heat(surface, prototypes.entity[name]) then lava = true end
    end
    local at = "(" .. math.floor(c.o.x) .. ", " .. math.floor(c.o.y) .. ")"
    return "RATE_LIMIT: only " .. built .. " of " .. asked .. " machines fit " .. (lava and "where it stays warm, at " or "in a clear area, at ") .. at ..
      "; running at " .. util.rate_text(goal.rate) .. " of the asked " .. util.rate_text(goal.full.rate)
  end

  -- A bus goal cancelled before anything of it stands gives back its slot and its lane to the labs.
  local function bus_release(goal, owner)
    local rec = (storage.engineers or {})[owner]
    local b, s = goal.block, rec and rec.auto
    if not (b and b.bus and not b.placed and s and s.bus_slots and s.bus_slots[tostring(b.bus.slot)] == goal.id) then return end
    local e = rec.entity
    local g = e and e.valid and e.surface.name == goal.surface and bus.geometry(s.ore_plan)
    if not g then return end
    local k = b.bus.slot
    if e.surface.count_entities_filtered{area = b.area, force = e.force, limit = 1} > 0 then return end
    local taken = {}
    for slot in pairs(s.bus_slots) do if tonumber(slot) ~= k then taken[tonumber(slot)] = true end end
    local places = bus.slot(g, k, taken, 10 + CELL_STEP * (#b.recipes - 1) + 1)
    if b.science then
      for _, pl in ipairs((bus.riser(g, k, b.science.lane, 10 + CELL_STEP * (b.outputs[#b.outputs].cell - 1)))) do places[#places + 1] = pl end
    end
    for _, pl in ipairs(places) do
      if util.standing(e.surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position) then return end
    end
    s.bus_slots[tostring(k)] = nil
    if b.science and s.science_lanes then
      s.science_lanes[b.science.pack] = nil
      if not next(s.science_lanes) then s.science_head = nil end
    end
    goal.block = nil
  end

  goals.bus_release = bus_release

  -- What has been put on the planned ground since the site was chosen (a belt of the owner's): the first thing where a part
  -- is still to be placed, or nil. Trees, rocks, items and characters are cleared or stepped round by the placing job; a
  -- part replaced by another of its kind (an upgraded machine) isn't in the way.
  local function in_the_way(e, places)
    for _, pl in ipairs(places) do
      local proto, at = prototypes.item[pl[1]].place_result, pl[2]
      if not util.standing(e.surface, e.force, proto.name, at.position) and not e.surface.can_place_entity{name = proto.name,
          position = at.position, direction = at.direction, force = e.force, build_check_type = defines.build_check_type.manual} then
        local p = at.position
        for _, x in ipairs(geometry.in_the_way(e.surface, proto, p, geometry.direction_index(at.direction))) do
          if not PASSABLE[x.type] and x.type ~= "resource" and x.type ~= "item-entity"
              and not (x.type == proto.type and math.abs(x.position.x - p.x) < 0.1 and math.abs(x.position.y - p.y) < 0.1) then
            return x
          end
        end
      end
    end
  end

  -- A column whose ground was taken moves whole: what this engineer put up of it (rec.built) comes into its pack and a new
  -- site is searched (near the named one, if any). The poles stay: what was built since may draw on them. A finished one is
  -- never moved by itself: it is blocked (NO_PLACEMENT, which resume with x, y takes). Returns the step that does it (or nil
  -- and why), or false to go on building here.
  local function move_site(rec, goal, h, b, list)
    local e = rec.entity
    local places = block_places(b, list)
    if not goal.moving then
      local other = in_the_way(e, places)
      if not other then return false end
      local why = other.name .. " at " .. geometry.short_text(other.position) .. " is where the " .. goal.item .. " machines go"
      if goal.status == "COMPLETE" or goal.was_complete then
        goal.was_complete = true
        goals.block(rec, goal, "NO_PLACEMENT", why .. "; the finished machines stay: clear it, or goal resume with x, y to move them")
        return nil, why
      end
      goal.moving = true
      goals.touch(goal, rec.id)
      goal.trace[#goal.trace + 1] = why .. ": they move elsewhere"
      h.tell(rec, "A " .. why .. ", so they move elsewhere.")
    end
    local parts = {}
    for _, pl in ipairs(places) do
      local part = prototypes.item[pl[1]].place_result.type ~= "electric-pole" and util.standing(e.surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position)
      if part and part.unit_number and rec.built and rec.built[part.unit_number] then parts[#parts + 1] = part end
    end
    local steps = take_down(parts)
    if #steps > 0 then
      while #steps > MAX_STEPS do table.remove(steps) end
      return {kind = "steps", describe = "taking up the " .. goal.item .. " machines, whose site is taken", args = {steps = steps},
        info = {label = "moving the " .. goal.item .. " machines", partial = true}}
    end
    goal.block, goal.column_search, goal.moving = nil, nil, nil
    goals.touch(goal, rec.id)
    return nil, "moving the " .. goal.item .. " machines: looking for another site"
  end

  local function build(rec, w, goal, h)
    if goal.line then return build_line(rec, w, goal, h) end
    if goal.fluid then return build_fluid(rec, w, goal, h) end
    local s, e = h.state(rec), rec.entity
    local list = cell_tasks(goal)
    if not goal.block then
      local recipes, machines = {}, {}
      for i, t in ipairs(list) do recipes[i], machines[i] = t.target, t.machine end
      -- Cells in the order that passes the most between them by inserter.
      -- (A parts belt counts with or without long inserters: off the bus, outputs go out on the west side without them, see settle.)
      local product = goal.recipe
      if goal.products then
        product = {}
        for _, r in ipairs(goal.products) do product[r] = true end
      end
      local burner_kit = goal.kit ~= nil and not goal.kit.pole
      local order = arrange(recipes, machines, can_long_kit(e.force, goal.kit), not bus.geometry(s.ore_plan) and belt_makeable(e.force, e.surface, goal.site or s.home or e.position, burner_kit), product,
        belt_makeable(e.force, e.surface, goal.site or s.home or e.position, burner_kit))
      order = piped.order(order, recipes, machines)
      local rs, ms = {}, {}
      for k, i in ipairs(order) do rs[k], ms[k] = recipes[i], machines[i] end
      local c, why, searching, code = find_column(rec, s, rs, product, ms, h, goal.kit, goal)
      if not c then
        if not searching and why:find("there's no clear", 1, true) and shrink_column(goal) then
          goals.touch(goal, rec.id)
          return nil, "no room for all the " .. goal.item .. " machines; looking for room for fewer"
        end
        return nil, why, not searching, code
      end
      if goal.full then
        goal.capped = capped_note(goal, c, e.surface)
        goal.asked_per_second = nil
        goal.trace[#goal.trace + 1] = goal.capped
        h.tell(rec, "The " .. goal.item .. " goal: " .. goal.capped .. ".")
      end
      c.kit = goal.kit
      goal.block = c goals.touch(goal, rec.id)
      if c.piped then
        local joint = c.piped.run[#c.piped.run]
        h.tell(rec, "Taking " .. c.piped.fluid .. " from your line at " .. math.floor(joint.x) .. "," .. math.floor(joint.y) .. ": " ..
          util.per_s(c.piped.added * 60) .. " of about " .. util.per_s(c.piped.spare * 60) .. " a second to spare.")
      end
      if c.science then
        s.science_lanes = s.science_lanes or {}
        s.science_lanes[c.science.pack] = c.science.lane
        s.science_head = c.science.head
      end
      if c.bus then
        -- The slot stays taken (its splitters stay in the bus), and the taps are where plates are collected.
        s.bus_slots[tostring(c.bus.slot)] = goal.id
        local _, _, taps = bus.base(bus.geometry(s.ore_plan))
        for _, t in ipairs(taps) do s.ore_plan.parts[key(t)] = CHEST end
        h.tell(rec, "Building the " .. goal.item .. " machines beside the main bus: plates come to them by belt.")
      end
    end
    local b = goal.block
    local surface = e.surface
    local refused = piped.refused(e, goal, b)
    if refused then return nil, refused, true, "NO_FLUID" end
    -- (Columns planned before plan.machine_for passed over furnaces that need furnaces' products to build: a
    -- steel furnace not built yet becomes the furnace that can be, once. Only one that runs the same recipe: a supply's furnace
    -- isn't a smelting one.)
    if not b.furnaces_checked then
      b.furnaces_checked = true
      -- (A fuel that has come from elsewhere fuels them too, as when the goal was planned.)
      local ctx = plan.context(e.force, surface)
      local fuelled = ctx.fuel_ok
      if fuelled and goals.outside then ctx.fuel_ok = function(p) return fuelled(p) or goals.outside.brought_fuel(rec, p) ~= nil end end
      local best = plan.machine_for(ctx, "smelting")
      for i, name in ipairs(b.machines or {}) do
        local proto = prototypes.entity[name]
        if best and proto and smelter.is(proto) and name ~= best.proto.name
            and util.crafted_by(prototypes.recipe[b.recipes[i]], best.proto.crafting_categories)
            and not surface.find_entities_filtered{name = name, position = goals.machine_pos(b, i), radius = 0.6, limit = 1}[1] then
          b.machines[i] = best.proto.name
        end
      end
    end
    if not b.bus then
      local move, why = move_site(rec, goal, h, b, list)
      if move ~= false then return move, why end
    end
    local action, waiting, steps = h.place_all(rec, w, block_places(b, list), nil, "machines for " .. goal.item)
    if b.bus then
      -- The inserter and chest where the plate belts used to end come out (the chest emptied first), but
      -- only once everything is gathered: until the bus's taps are there, they're where plates come from.
      local g = bus.geometry(s.ore_plan)
      local _, old = bus.base(g)
      local room, back, need = {}, {}, {}
      for _, o in ipairs(old) do
        local inserter, chest = util.standing(surface, e.force, INSERTER, o.inserter), util.standing(surface, e.force, CHEST, o.chest)
        if inserter then room[#room + 1] = {action = "pick_up", x = o.inserter.x, y = o.inserter.y} end
        if chest then
          if not chest.get_inventory(defines.inventory.chest).is_empty() then room[#room + 1] = {action = "take", x = o.chest.x, y = o.chest.y} end
          room[#room + 1] = {action = "pick_up", x = o.chest.x, y = o.chest.y}
        end
        -- (Taken away too early, and the bus's belt not there yet: put back, or no plates come out at all.
        -- The chest first: an inserter with nothing to drop into drops onto the ground.)
        if not steps and not util.standing(surface, e.force, "transport-belt", o.inserter) then
          if not chest then
            back[#back + 1] = {action = "place", item = CHEST, x = o.chest.x, y = o.chest.y, exact = true}
            need[CHEST] = (need[CHEST] or 0) + 1
          end
          if not inserter then
            back[#back + 1] = {action = "place", item = INSERTER, x = o.inserter.x, y = o.inserter.y, direction = bus.toward(g, 1, 0)}
            need[INSERTER] = (need[INSERTER] or 0) + 1
          end
        end
      end
      if #back > 0 then
        local list = {}
        for _, item in ipairs({CHEST, INSERTER}) do if need[item] then list[#list + 1] = {item, need[item]} end end
        local get, get_why, busy = h.get_items(rec, w, list, "plate chests")
        if busy then return get, get_why end
        return {kind = "steps", describe = "putting the plate chests back at the smelting area's end until the bus is built",
          args = {steps = back}, info = {label = "main bus for " .. goal.item, partial = true}}
      end
      if steps and #room > 0 then
        return {kind = "steps", describe = "making room for the main bus at the smelting area's end", args = {steps = room},
          info = {label = "main bus for " .. goal.item}}
      end
    end
    if not steps then
      -- Waiting for plates to build with: the other goals' machines aren't fed plates meanwhile, or they'd
      -- take them as fast as they're smelted and this would never be built.
      if not action and waiting and waiting:find("to smelt", 1, true) then s.saving_plates = {goal = goal.id, till = game.tick + 1200} end
      return action, waiting
    end
    if s.saving_plates and s.saving_plates.goal == goal.id then s.saving_plates = nil end
    if #steps == 0 then
      -- All placed: an electric cell without power means the column isn't on the network.
      for i in ipairs(b.cells) do
        local m = e.surface.find_entities_filtered{type = {"assembling-machine", "furnace"}, position = goals.machine_pos(b, i), radius = 0.6}[1]
        if m and not goals.hooked_up(m) then return nil, "the machines for " .. goal.item .. " have no power", true end
      end
      b.placed = true
      if b.piped then b.piped.laid = true end
      -- The mall keeps only a couple of stacks of each thing: its machines stop there instead of using up plates.
      for _, out in ipairs(goal.products and b.outputs or {}) do
        local chest = out.chest and util.standing(e.surface, e.force, kit(b).chest, out.chest)
        if chest then chest.get_inventory(defines.inventory.chest).set_bar(MALL_STACKS + 1) end
      end
      return nil
    end
    local partial = #steps > MAX_STEPS
    while #steps > MAX_STEPS do table.remove(steps) end
    return {kind = "steps", describe = "building machines for " .. goal.item, args = {steps = steps},
      info = {label = "machines for " .. goal.item, partial = partial}}
  end

  local function input_inventory(m)
    return m.get_inventory(defines.inventory.crafter_input)
  end

  local function input_count(m, item)
    local inv = input_inventory(m)
    return inv and inv.get_item_count(item) or 0
  end

  shared.build = build
  shared.input_count = input_count
  shared.input_inventory = input_inventory
  shared.keep_belt = keep_belt
  shared.keep_fluid = keep_fluid
end

return P
