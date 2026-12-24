-- Verdicts and diagnosis of a line, and its outlets.
-- Part of fluid_line (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local site = require("scripts.production.site")
local kits = require("scripts.production.goal_kit")

local P = {}

function P.init(M, shared)
  local ITEM_STARVED = shared.ITEM_STARVED
  local STARVED = shared.STARVED
  local entity_box = shared.entity_box
  local entity_of = shared.entity_of
  local find = shared.find
  local lane_foreign = shared.lane_foreign
  local mate_of = shared.mate_of
  local parts_of = shared.parts_of
  local tank_level = shared.tank_level
  local tile_box = shared.tile_box
  local ug_proto = shared.ug_proto

  -- What the sweep of every part found, and the line's live state, as a verdict: nil when it runs (or just crafts),
  -- else a code and words and whether it is structural.
  local function verdict(rec, goal, F, b, D)
    local e = rec.entity
    local surface = e.surface
    local at = geometry.text
    local function grounds_stand()
      for _, g in ipairs(F.grounds or {}) do
        if not (find(surface, F.ground.entity, g.a, e.force, F) and find(surface, F.ground.entity, g.b, e.force, F)) then return false end
      end
      return true
    end
    -- The first underground pair whose ends aren't each other's mates, and what one of them pairs with instead.
    local function mispaired()
      for _, g in ipairs(F.grounds or {}) do
        local a = find(surface, F.ground.entity, g.a, e.force, F)
        local c = find(surface, F.ground.entity, g.b, e.force, F)
        local u = ug_proto(F.ground.entity)
        local ma, mc = mate_of(a, u.index), mate_of(c, u.index)
        if ma ~= c or mc ~= a then return g, (ma ~= c) and ma or mc end
      end
    end
    if D.owners then
      return "OWNER_REMOVED", "the owner removed the " .. D.owners[1] .. " at " .. at(D.owners[2]) ..
        "; the line is down until it's back or the goal is cancelled", true
    end
    if D.foreign then
      return "FOREIGN_PART", "the " .. D.foreign[1] .. " at " .. at(D.foreign[2]) .. " isn't the one the engineer built there; " ..
        "the line is down until it's cleared or the goal is cancelled", true
    end
    if D.tap then
      return "EDGE_SHARED", "the pipe at " .. at(D.tap[1][2]) .. " of the " .. F.fluid .. " net is connected to a " .. D.tap[2].name .. " at " .. at(D.tap[2].position) ..
        " that isn't the line's: the net isn't alone", true
    end
    if D.first and D.first[5] then
      -- (An underground end destroyed: put back only where its lane is still safe.)
      local foreign = lane_foreign(surface, F, D.first[5], M.fluids((goal.slot_of or goal).block))
      if foreign then
        return "LANE_BLOCKED", "the " .. D.first[1] .. " at " .. at(D.first[2]) .. " is missing and a " .. foreign.name .. " of someone else stands at " ..
          at(foreign.position) .. " on its line: it would pair with the wrong end, so it isn't put back until that's gone", true
      end
    end
    if D.first then
      local first = D.first
      return "MISSING_PART", "the " .. (first[4] or "") .. first[1] .. " at " .. at(first[2]) .. " is missing" ..
        (first[3] and D.pipes_gone > 1 and (" (" .. D.pipes_gone .. " of the " .. #F.pipes .. " pipes)") or ""), true
    end
    if F.net_only then
      -- A graph's net (a second input, a merge): from its source (the pump it owns, or the machine whose output it takes) to the planned
      -- port of the machine it feeds, and alone between them. The machine itself and its parts are the verdict of its own slot.
      local upn = F.feed and M.fluids((goal.slot_of or goal).block)[F.feed.from]
      local src = upn and find(surface, upn.machine.entity, upn.machine.position, e.force, upn) or (F.own_pump and find(surface, F.pump.entity, F.pump.position, e.force, F)) or nil
      local cm = find(surface, F.machine.entity, F.machine.position, e.force, F)
      if not (src and cm) then return false end
      if not grounds_stand() then return false end
      local what = upn and upn.machine.entity or F.pump.entity
      if F.own_pump and src.get_fluid_source_fluid() ~= F.fluid then
        return "WRONG_FLUID", "the " .. F.pump.entity .. " at " .. at(F.pump.position) .. " pumps " .. tostring(src.get_fluid_source_fluid() or "nothing") .. ", not " .. F.fluid, true
      end
      local g = mispaired()
      if g then
        return "WRONG_MATE", "the " .. F.ground.entity .. " at " .. at(g.a) .. " and the one at " .. at(g.b) .. " aren't paired with each other", true
      end
      local state = M.port_state(F, src, cm, F.feed and F.feed.live or (F.own_pump and 1) or nil)
      if state == "shared" then
        return "EDGE_SHARED", "the " .. F.fluid .. " pipes from the " .. what .. " to the " .. F.machine.entity .. " also reach another port: the net isn't alone", true
      elseif state == "wrong" then
        return "WRONG_PORT", "the " .. F.fluid .. " pipes from the " .. what .. " reach the " .. F.machine.entity .. " at a port that isn't its " .. F.fluid .. " input (box " .. F.box .. ", at " .. at(F.port) .. ")", true
      elseif state and state ~= "ok" then
        return "DISCONNECTED", "the " .. F.fluid .. " pipes from the " .. what .. " don't reach the " .. F.machine.entity .. "'s input (box " .. F.box .. ", at " .. at(F.port) .. ")", true
      elseif not state and not M.reaches(src, cm) then
        return "DISCONNECTED", "the " .. F.fluid .. " pipes from the " .. what .. " don't reach the " .. F.machine.entity .. "'s input at " .. at(F.port), true
      end
      return nil
    end
    -- (A chain's stage after the first is fed by the machine before it, its output port, not by the pump.)
    local up = F.feed and M.fluids((goal.slot_of or goal).block)[F.feed.from]
    local pump = up and find(surface, up.machine.entity, up.machine.position, e.force, up) or (not F.feed and find(surface, F.pump.entity, F.pump.position, e.force, F)) or nil
    local srcname = up and up.machine.entity or F.pump.entity
    local m = find(surface, F.machine.entity, F.machine.position, e.force, F)
    local ins = find(surface, entity_of(F.inserter.item), F.inserter.position, e.force, F)
    local chest = find(surface, entity_of(kits.of(b).chest), F.chest, e.force, F)
    local tank = F.outlet and find(surface, F.outlet.entity, F.outlet.position, e.force, F) or nil
    -- (A part the sweep saw is gone now, or changed hands since its slice: the sweep is no verdict: false.)
    if not (pump and m and ins and chest) or (F.outlet and not tank) then return false end
    if not grounds_stand() then return false end
    -- A pumpjack: on its well (what it mines is the fluid), powered, and the well still giving what the line needs (a well declines as it is
    -- mined: said when its yield no longer covers the rate, the line going on at what it gives).
    local src = (F.field or F.feed) and F.fluid or pump.get_fluid_source_fluid()
    if F.field then
      local target = pump.mining_target
      if not (target and target.valid and target.name == F.field.resource) then
        return "NO_WELL", "the " .. F.pump.entity .. " at " .. at(F.pump.position) .. " isn't on a " .. F.field.resource .. " well any more", true
      end
      if F.pump_pole and not pump.is_connected_to_electric_network() then
        return "NO_POWER", "the " .. F.pump.entity .. " at " .. at(F.pump.position) .. " has no power", true
      end
      local rate = M.well_rate(F.pump.entity, target, e.force)
      F.field.rate = rate
      -- (Low for LOW_SAMPLES verdicts in a row: a well that declines is said so whether or not the machine has run dry yet.)
      if F.field.need and rate < F.field.need * 0.97 then F.field.low_n = (F.field.low_n or 0) + 1 else F.field.low_n = nil end
      F.field.low = (F.field.low_n or 0) >= M.LOW_SAMPLES or nil
    end
    if src ~= F.fluid then
      return "WRONG_FLUID", "the " .. F.pump.entity .. " at " .. at(F.pump.position) .. " pumps " .. tostring(src or "nothing") .. ", not " .. F.fluid, true
    end
    local r = m.get_recipe()
    if not (r and r.name == F.recipe) then return "NO_RECIPE", "the " .. F.machine.entity .. " isn't set to " .. F.recipe, true end
    -- Each underground pair paired with its own mate (rechecked here, after the ends are placed: one standing in the lane
    -- that isn't ours, or the ends out of reach, pairs them wrong).
    local g, who = mispaired()
    if g then
      return "WRONG_MATE", "the " .. F.ground.entity .. " at " .. at(g.a) .. " and the one at " .. at(g.b) .. " aren't paired with each other" ..
        (who and who.valid and (" (one pairs with the " .. who.name .. " at " .. at(who.position) .. ")") or " (out of reach, or out of line)"), true
    end
    -- The port the pump must feed: the machine's box F.box at its planned connection, and the pump's fluid segment.
    local state = M.port_state(F, pump, m, F.feed and F.feed.live or nil)
    if state == "shared" then
      return "EDGE_SHARED", "the pipe from the " .. srcname .. "'s " .. F.fluid .. " output to the " .. F.machine.entity .. " also reaches another port of the " .. srcname ..
        ": the link isn't alone", true
    elseif state == "wrong" then
      return "WRONG_PORT", "the pipes from the " .. srcname .. " reach the " .. F.machine.entity .. " at a port that isn't its " ..
        F.fluid .. " input (box " .. F.box .. ", at " .. at(F.port) .. ")", true
    elseif state and state ~= "ok" then
      return "DISCONNECTED", "the pipes from the " .. srcname .. " don't reach the " .. F.machine.entity .. "'s " .. F.fluid ..
        " input (box " .. F.box .. ", at " .. at(F.port) .. ")" .. (state == "port" and ": the machine has no connection there" or ""), true
    elseif not state and not M.reaches(pump, m) then
      return "DISCONNECTED", "the pipes from the " .. srcname .. " don't reach the " .. F.machine.entity .. "'s input at " .. at(F.port), true
    end
    -- The outlet: the tank on the machine's port for the fluid it makes, and alone there (what it gains is this machine's).
    if tank then
      local state, other = M.outlet_state(F, m, tank)
      if state == "open" or state == "port" then
        return "DISCONNECTED", "the " .. F.outlet.entity .. " at " .. at(F.outlet.position) .. " isn't connected to the " .. F.machine.entity .. "'s " ..
          F.outlet.fluid .. " output" .. (state == "port" and ": the machine has no connection there" or ""), true
      elseif state == "shared" then
        return "OUTLET_SHARED", "the " .. F.outlet.entity .. " at " .. at(F.outlet.position) .. " is connected to " .. (other and ("a " .. other.name .. " at " .. at(other.position) .. ", besides the ") or "something besides the ") ..
          F.machine.entity .. ": what it gains isn't only this machine's, so the output isn't counted there", false
      end
    end
    if F.pole and not m.is_connected_to_electric_network() then
      return "NO_POWER", "the " .. F.machine.entity .. " has no power", true
    end
    local ok, frozen = pcall(function() return m.frozen end)
    if ok and frozen then return "FROZEN", "the " .. F.machine.entity .. " is frozen: it needs heat" .. site.heat_help(surface, m.position) end
    local st = m.status
    if st == defines.entity_status.no_power or st == defines.entity_status.low_power then
      return "NO_POWER", "the " .. F.machine.entity .. " has " .. (st == defines.entity_status.low_power and "low" or "no") .. " power"
    end
    if st == defines.entity_status.no_fuel then return "NO_FUEL", "the " .. F.machine.entity .. " has no fuel" end
    local inv = chest.get_inventory(defines.inventory.chest)
    -- (A fluid goal's product isn't an item: the chest holds only byproducts, and the tank is the product's place.)
    local chest_full = prototypes.item[goal.item] and inv and not inv.can_insert({name = goal.item, count = 1})
    local tank_full = tank and M.tank_full(F, tank)
    if st == defines.entity_status.full_output or chest_full or tank_full then
      F.starved_since = nil
      local ifuel = ins.get_fuel_inventory()
      local unfuelled = ifuel and ifuel.is_empty() and ins.status == defines.entity_status.no_fuel
      return "OUTPUT_FULL", "the " .. F.machine.entity .. "'s output is full" ..
        (tank_full and (": the " .. tank.name .. " at " .. at(F.outlet.position) .. " is full of " .. F.outlet.fluid .. "; nothing empties it (a tank is never flushed), so the line stops until the owner uses or removes some")
          or chest_full and (": the " .. chest.name .. " at " .. at(F.chest) .. " is full")
          or unfuelled and (": the " .. ins.name .. " has no fuel") or ""), nil,
        {full = tank_full and "tank" or chest_full and "chest" or unfuelled and "inserter" or "machine"}
    end
    -- The input side: a chest that can't take its item (full of another: nothing is brought until it's cleared), a burner
    -- input inserter out of fuel.
    for _, inp in ipairs(F.inputs or {}) do
      local c = find(surface, entity_of(kits.of(b).chest), inp.chest, e.force, F)
      local inv = c and c.get_inventory(defines.inventory.chest)
      if inv and inp.item and not inv.can_insert({name = inp.item, count = 1}) then
        return "INPUT_BLOCKED", "the input chest for " .. inp.item .. " at " .. at(inp.chest) .. " can't take any: it is full of something else; the engineer brings nothing until it's cleared"
      end
      local iins = find(surface, entity_of(inp.inserter.item), inp.inserter.position, e.force, F)
      local fuel = iins and iins.prototype.burner_prototype and iins.get_fuel_inventory()
      if fuel and fuel.is_empty() and iins.status == defines.entity_status.no_fuel then
        return "NO_FUEL", "the input " .. iins.name .. " at " .. at(inp.inserter.position) .. " has no fuel"
      end
    end
    -- An item ingredient short: said (once for STARVED_GRACE ticks) with what each input chest holds, and where it is
    -- meant to come from, so what feeds it is named.
    if ITEM_STARVED[st] and F.inputs then
      F.item_starved_since = F.item_starved_since or game.tick
      if game.tick - F.item_starved_since >= M.STARVED_GRACE then
        local short = {}
        for _, inp in ipairs(F.inputs) do
          local c = find(surface, entity_of(kits.of(b).chest), inp.chest, e.force, F)
          local n = c and c.get_item_count(inp.item) or 0
          if n < (inp.amount or 1) then short[#short + 1] = inp.item .. " (" .. n .. " in the chest at " .. at(inp.chest) .. ")" end
        end
        if #short > 0 then
          return "ITEM_STARVED", "the " .. F.machine.entity .. " is short of " .. table.concat(short, ", ") .. " (for " ..
            math.floor((game.tick - F.item_starved_since) / 60) .. " s): the supplier's chest has none to carry, or the engineer hasn't brought it yet"
        end
      end
    else
      F.item_starved_since = nil
    end
    if STARVED[st] then
      F.starved_since = F.starved_since or game.tick
      if game.tick - F.starved_since >= M.STARVED_GRACE then
        if F.field and F.field.low then
          return "LOW_YIELD", "the " .. F.field.resource .. " well under the " .. F.pump.entity .. " now gives " .. math.floor((F.field.rate or 0) * 100) / 100 .. " " ..
            F.fluid .. " a second, and the line needs " .. math.floor(F.field.need * 100) / 100 .. ": the " .. F.machine.entity .. " runs at what the well gives"
        end
        return "FLUID_STARVED", "the " .. F.machine.entity .. " is short of " .. F.fluid .. " (for " ..
          math.floor((game.tick - F.starved_since) / 60) .. " s) though the pipes reach it", nil, {short = F.fluid, made = F.feed ~= nil}
      end
    else
      F.starved_since = nil
    end
    -- A well that no longer gives what the line needs, though nothing has run dry yet (the machines' buffers last a while): said, the
    -- line going on at what the well gives.
    if F.field and F.field.low then
      return "LOW_YIELD", "the " .. F.field.resource .. " well under the " .. F.pump.entity .. " now gives " .. math.floor((F.field.rate or 0) * 100) / 100 .. " " ..
        F.fluid .. " a second, and the line needs " .. math.floor(F.field.need * 100) / 100 .. ": the " .. F.machine.entity .. " runs at what the well gives"
    end
    return nil
  end

  -- What a placed line lacks, or what stops it: nil when it runs (or just crafts), else a code and words.
  -- Structural first (the line isn't whole: BUILD isn't complete): OWNER_REMOVED (a part a player or robot mined, never
  -- put back), FOREIGN_PART (another entity of a part's name stands at its spot: never taken for ours), MISSING_PART
  -- (the pump, machine, a pipe, the chest, inserter or a pole, naming which and where), WRONG_FLUID (the pump's tile
  -- gives another fluid), NO_RECIPE, WRONG_PORT / DISCONNECTED (the planned port isn't fed from the pump: M.port_state),
  -- NO_POWER (an electric machine off the network). Then why a whole line doesn't make anything: FROZEN, NO_FUEL,
  -- OUTPUT_FULL (the machine's output or the chest), FLUID_STARVED (its fluid input short for STARVED_GRACE ticks
  -- running; `F.starved_since` remembers when).
  -- Third result: true when the code is structural.
  -- Stepped: every part is looked for at its saved spot, PART_SLICE a call (`F.sweep`, the cursor); the verdict of the
  -- last full sweep (`F.verdict`) is what a call in between returns. `full` (or the first sweep) looks at them all.
  -- Work units a call may spend of the tick's shared budget (util.take): a part looked at, the verdict's live checks.
  M.PART_COST, M.VERDICT_COST = 0.5, 6

  -- A sweep, or a fresh answer asked for, that nobody has asked about this long is abandoned (the missing part was put back by
  -- hand, say): read by sweeping and diagnose alike.
  local ABANDONED = 3600
  local function abandoned(asked) return not asked or game.tick - asked >= ABANDONED end

  -- Every call draws on the tick's shared budget (util.take / afford): a slice of parts, then, once the sweep has looked at all
  -- of them, the verdict. `mode` nil: the last verdict is returned while a sweep goes on (before the first one, pending); "fresh":
  -- a sweep of its own, begun at the first call and carried on by the following ones (`F.fresh`), pending until it is done: what
  -- build completion and a rebuild ask, so they wait instead of looking at everything at once; `true` (tests only): everything
  -- at once, no budget. Pending is the fourth result (true, with no code). A part that is gone (or not ours) when the verdict
  -- looks it up again changed since its slice was read: that sweep is dropped (the last verdict stands, or a fresh call stays
  -- pending and starts over). The parts list is made only when the budget lets some work run.
  local function said(v) return v.code, v.why, v.structural, nil, v.of end

  local function diagnose_one(rec, goal, mode, depth)
    local b = goal.block
    local F = b and b.fluid
    if not F then return "NOT_PLACED", "not laid out yet", true end
    local e = rec.entity
    local surface = e.surface
    local unbudgeted = mode == true
    -- A fresh request (`F.fresh_at`, the tick it was made) throws away a sweep begun before it, and is answered by any verdict completed since,
    -- by this call or an ordinary one's: the two share one sweep, and neither may keep restarting the other's.
    F.swept = game.tick
    if mode == "fresh" then
      -- (An old request nobody followed up: its verdict is no answer to this one.)
      if F.fresh_at and abandoned(F.fresh_asked) then F.fresh_at = nil end
      F.fresh_asked = game.tick
      local v = F.verdict
      if F.fresh_at and v and (v.tick or 0) >= F.fresh_at then
        F.fresh_at = nil
        return said(v)
      end
      if not F.fresh_at then F.sweep, F.fresh_at = nil, game.tick end
    end
    local function wait()
      local v = F.verdict
      -- (The stored verdict stands for an ordinary sweep whatever a fresh one is doing: only a fresh sweep must wait for its own answer.)
      if v and (mode ~= "fresh" or (F.fresh_at and (v.tick or 0) >= F.fresh_at) or not F.fresh_at) then return said(v) end
      return nil, nil, nil, true
    end
    local D = F.sweep
    local limit = math.huge
    if not unbudgeted then
      if D and D.i > D.n then
        if not util.afford(M.VERDICT_COST, M.clock) then return wait() end
        limit = 0
      else
        -- (An ordinary sweep leaves some of the tick's budget for the engineer's own work, a supplier search among it: a line of many
        -- machines sweeps a slice a slot a tick and would otherwise take it all.)
        local want = M.PART_COST * M.PART_SLICE
        if mode == nil then want = math.min(want, util.budget_left(M.clock) - util.SEARCH_UNITS) end
        if want < M.PART_COST then return wait() end
        limit = math.floor(util.take(want, M.clock) / M.PART_COST)
        if limit < 1 then return wait() end
      end
    end
    local parts = parts_of(b, F)
    if not D or D.n ~= #parts then D = {i = 1, n = #parts, pipes_gone = 0}; F.sweep = D end
    local did = 0
    while D.i <= #parts and did < limit do
      local part = parts[D.i]
      D.i, did = D.i + 1, did + 1
      local k = M.part_key(part[1], part[2])
      local ent, foreign = find(surface, part[1], part[2], e.force, F)
      if ent then
        if F.removed then F.removed[k] = nil end
        -- (A pipe of a chain's net: what it is really connected to, from the game's own connections, must be the line's: a pipe of anyone's
        -- joining the net midway isn't seen by comparing the ends' segments.)
        if part[3] and F.stage and not D.tap then
          -- (The line's whole block, not this slot's: its neighbours may be another slot's parts.)
          local other = M.foreign_connection((goal.slot_of or goal).block, ent)
          -- (Plain data: the entity may be mined before the verdict is made.)
          if other then D.tap = {{part[1], {x = part[2].x, y = part[2].y}}, {name = other.name, position = {x = other.position.x, y = other.position.y}}} end
        end
      else
        if part[3] then D.pipes_gone = D.pipes_gone + 1 end
        if foreign then D.foreign = D.foreign or part
        elseif F.removed and F.removed[k] then D.owners = D.owners or part
        else D.first = D.first or part end
      end
    end
    F.sweeps_checked = (F.sweeps_checked or 0) + did
    if D.i <= #parts then return wait() end
    if not unbudgeted and limit > 0 and not util.afford(M.VERDICT_COST, M.clock) then return wait() end
    F.sweep = nil
    local code, why, structural, of = verdict(rec, goal, F, b, D)
    if code == false then
      if unbudgeted and (depth or 0) < 2 then return diagnose_one(rec, goal, true, (depth or 0) + 1) end
      local v = F.verdict
      if v and (mode ~= "fresh" or (F.fresh_at and (v.tick or 0) >= F.fresh_at) or not F.fresh_at) then return said(v) end
      return nil, nil, nil, true
    end
    F.verdict = {code = code, why = why, structural = structural, of = of, tick = game.tick}
    if mode == "fresh" then F.fresh_at = nil end
    return code, why, structural, nil, of
  end

  -- Every machine of the line looked at on its own (each slot keeps its own sweep and verdict): the first structural code of
  -- any slot, else pending while some slot's sweep goes on, else the first other code; a row's words name the machine they are
  -- about ("machine 2 of 3, the chemical-plant at {x = 1, y = 2}: ..."). A line of one machine is diagnose_one as it was.
  -- After the code, the words, whether it is structural and whether it is pending: the slot, and what the words are of, to be decided
  -- by: {full = "machine", "inserter", "chest" or "tank"} or {short = fluid, made = whether another stage of the line makes it}.
  function M.diagnose(rec, goal, mode, depth)
    local b = goal.block
    if not (b and b.fluid and b.row and #b.row > 0) then
      local code, why, structural, pending, of = diagnose_one(rec, goal, mode, depth)
      return code, why, structural, pending, nil, of
    end
    local slots = M.slots(goal, true)
    local n = #slots
    -- A fresh sweep of the whole line: each slot's own, begun by the first call and carried on by the following ones; a slot
    -- that is done keeps its answer (`b.row_fresh`) so it isn't swept again while the others finish (they would starve).
    local kept
    if mode == "fresh" then
      -- (A round of answers is kept for a while only: a slot's answer from an earlier round, a part missing then and back since, must not be
      -- the one a later round starts with while another slot's sweep is still going on.)
      -- (Longer for a line of many machines and nets: a round of sixteen slots shares the tick's budget with the rest.)
      if b.row_fresh and game.tick - (b.row_fresh_at or 0) > math.max(300, 150 * n) then b.row_fresh = nil end
      if not b.row_fresh then b.row_fresh_at = game.tick end
      kept = b.row_fresh or {}
      b.row_fresh = kept
    end
    -- Whoever is asked first takes the tick's budget: the first slot moves on once a tick (`b.diag_cursor`, kept with the block, for
    -- the ordinary sweeps as for the fresh ones). Moved on every call, two calls a tick began with the same slot every tick and
    -- the other never got any.
    local tick = M.clock or game.tick
    local start = b.diag_cursor or 1
    if start > n then start = 1 end
    if b.diag_tick ~= tick then b.diag_tick, b.diag_cursor = tick, start % n + 1 end
    local results, pending = {}, false
    for i = 0, n - 1 do
      local k = (start - 1 + i) % n + 1
      local sg = slots[k]
      local r = kept and kept[k]
      if not r then
        local code, why, st, wait, of = diagnose_one(rec, sg, mode, depth)
        if wait then pending = true
        else
          local F = sg.block.fluid
          r = {code = code, why = code and ((F.net_only and ("net " .. k .. " of " .. n .. " (" .. F.fluid .. " into the ") or ("machine " .. k .. " of " .. n .. ", the ")) .. F.machine.entity .. " at " ..
            serpent.line(util.pos(F.machine.position)) .. (F.net_only and ")" or "") .. ": " .. tostring(why)) or nil, structural = st, of = of}
          if kept then kept[k] = r end
        end
      end
      results[k] = r
    end
    if kept and not pending then b.row_fresh = nil end
    local first_other, first_k
    for k = 1, n do
      local r = results[k]
      if r and r.code and r.structural then return r.code, r.why, true, nil, k end
      if r and r.code and not first_other then first_other, first_k = r, k end
    end
    if pending then return nil, nil, nil, true end
    if first_other then return first_other.code, first_other.why, false, nil, first_k, first_other.of end
    return nil
  end

  -- Whether the line is built and the pump feeds this machine's planned input (2.1: get_fluid_source_fluid, then
  -- port_state), with its recipe set, its output inserter and chest there and power for an electric machine:
  -- diagnose has no structural code. True, or false and why; nil while the sweep it asks for (a fresh one, budgeted) goes on.
  -- Whether a sweep of the line (diagnose) is under way. It goes on only when asked again: an engineer must not wait longer between
  -- decisions meanwhile, or a long line's fresh answers expire before the round is done.
  function M.sweeping(b)
    if not (b and b.fluid) then return false end
    if b.row_fresh and not abandoned(b.row_fresh_at) then return true end
    for _, F in ipairs(M.fluids(b)) do
      if (F.sweep and not abandoned(F.swept)) or (F.fresh_at and not abandoned(F.fresh_asked)) then return true end
    end
    return false
  end

  function M.built(rec, goal)
    local code, why, structural, pending = M.diagnose(rec, goal, "fresh")
    if pending then return nil end
    if code and structural then return false, why, code end
    return true
  end

  -- Whether the goal's tanks hold `fluid` (the product asked for).
  function M.outlet_for(b, fluid)
    for _, F in ipairs(b and b.fluid and M.fluids(b) or {}) do
      if F.outlet and F.outlet.fluid == fluid then return true end
    end
    return false
  end

  -- The boxes where something built, turned or removed changes a tank's connections: the tank's body and each tile its other connections open
  -- onto (a pump or a pipe-to-ground turned toward the tank stands on one of them).
  function M.outlet_boxes(F)
    local o = F.outlet
    local out = {entity_box(o.entity, o.position, o.direction)}
    for _, t in ipairs(o.targets or {}) do out[#out + 1] = tile_box(t) end
    return out
  end

  M.OUTLET_COST = 1.5 -- units of the tick's budget a tank's sample takes (two entity lookups and its connections)

  -- One tank's gain since its baseline (units; 0 when a baseline is taken now), or nil when it can't be measured: the tank or its machine
  -- is gone, or the tank isn't alone on the machine's port (its baseline is dropped). Baselines are per tank (unit number): another tank
  -- put there starts again. Nothing here empties a tank.
  local function outlet_slot(rec, F)
    local e = rec.entity
    local o = F.outlet
    local tank = find(e.surface, o.entity, o.position, e.force, F)
    local m = find(e.surface, F.machine.entity, F.machine.position, e.force, F)
    if not (tank and m) or M.outlet_state(F, m, tank) ~= "ok" then o.last = nil return nil end
    local n = tank_level(tank, o.fluid)
    -- (A baseline of the old shape, a number, is none; so is one taken before the surface's index of outlets was made again.)
    local last = type(o.last) == "table" and o.last or nil
    local epoch = (storage.outlet_epoch or {})[e.surface.name] or 0
    if (o.epoch or 0) ~= epoch then o.epoch, o.dirty = epoch, true end
    o.last = {unit = tank.unit_number, n = n}
    if o.dirty or not last or last.unit ~= tank.unit_number then o.dirty = nil return 0 end
    return n > last.n and n - last.n or 0
  end

  -- The fluid the goal's tanks gained since the last completed sample (units), a tank a slot of the budget (`util.afford`): a sample
  -- that the tick's budget can't finish is kept (`goal.outlet_sample`, plain data: the slot it is at, what it summed) and goes on in a
  -- later call, and only a finished one is published. Returns gain (nil when some tank couldn't be measured in it: nothing is credited, every
  -- tank's baseline still updated) and whether it is still pending.
  function M.outlet_gain(rec, goal)
    local st = goal.outlet_sample or {i = 1, total = 0, ok = true}
    local slots = M.slots(goal)
    while st.i <= #slots do
      local F = slots[st.i].block.fluid
      if F.outlet then
        if not util.afford(M.OUTLET_COST, M.clock) then goal.outlet_sample = st return nil, true end
        local g = outlet_slot(rec, F)
        if g == nil then st.ok = false else st.total = st.total + g end
      end
      st.i = st.i + 1
    end
    goal.outlet_sample = nil
    return st.ok and st.total or nil, false
  end
end

return P
