-- Running an outpost: its parts, evaluation, fuel, M.decide and removals.
-- Part of outpost (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local goals = require("scripts.production.goals")
local jobs = require("scripts.job.jobs")

local P = {}

function P.init(M, shared)
  local EVAL = shared.EVAL
  local FUEL_HIGH = shared.FUEL_HIGH
  local FUEL_LOW = shared.FUEL_LOW
  local MAX_STEPS = shared.MAX_STEPS
  local VERIFY_SHARE = shared.VERIFY_SHARE
  local VERIFY_TICKS = shared.VERIFY_TICKS
  local entity_of = shared.entity_of

  ---------------------------------------------------------------------------
  -- Building, keeping and measuring

  -- The entity at place i if it is the one the engineer built there (bound by unit number), else nil and whether some other
  -- entity of that name stands there.
  local function own_at(surface, O, i)
    local pl = O.places[i]
    local ent = i and util.standing(surface, nil, entity_of(pl[1]), pl[2].position)
    if not ent then return nil, false end
    local bound = O.units[i]
    if bound ~= nil and (bound == 0 or ent.unit_number == bound) then return ent, false end
    return nil, true
  end

  local function chest_of(surface, O)
    return O.chest_idx and (own_at(surface, O, O.chest_idx))
  end

  -- Said once while it lasts: a goal_blocked event to the owner (a goal of theirs), with `code` and `text`; the same code
  -- isn't said again until it has cleared (`clear_told`).
  local function tell_once(rec, goal, code, text)
    local O = goal.outpost
    O.told = O.told or {}
    if O.told[code] then return end
    O.told[code] = true
    if goal.origin == "PLAYER" then util.emit(rec.id, "goal_blocked", {goal = goal.id, item = goal.item, result = code .. ": " .. text}) end
  end

  local function clear_told(O, code)
    if O.told then O.told[code] = nil end
  end

  -- The goal's problem line (goals.describe's `problem`): what it is operating under now, else the fuel chests'.
  local function set_problem(goal)
    local O = goal.outpost
    goal.belt_problem = O.problem or O.fuel_problem
  end

  -- A part of ours the engineer built at its spot (jobs' place, through control.lua's on_placed): bound to it by unit
  -- number (0 for what has none), so another entity of the same name there later isn't taken for it.
  function M.placed(rec, entity)
    if not (entity and entity.valid) then return end
    local p = entity.position
    for _, goal in ipairs(goals.list(rec.id)) do
      local O = goal.outpost
      if O and O.places and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name then
        for i, pl in ipairs(O.places) do
          if O.units[i] == nil and entity_of(pl[1]) == entity.name and math.abs(pl[2].position.x - p.x) < 0.6 and math.abs(pl[2].position.y - p.y) < 0.6 then
            O.units[i] = entity.unit_number or 0
          end
        end
      end
    end
  end

  -- The parts as they stand: how many are ours and there, absent (to build or put back) or someone else's (an entity of
  -- the part's name at its spot that the engineer didn't build or that replaced it: never taken for ours).
  local function parts_state(rec, O)
    local e = rec.entity
    local surface = e.surface
    local ok, absent, foreign = 0, 0, {}
    for i, pl in ipairs(O.places) do
      local name = entity_of(pl[1])
      local ent = util.standing(surface, nil, name, pl[2].position)
      if ent then
        local bound = O.units[i]
        if bound ~= nil and ent.force == e.force and (bound == 0 or ent.unit_number == bound) then
          ok = ok + 1
        else
          foreign[#foreign + 1] = {name = name, position = pl[2].position}
        end
      else
        absent = absent + 1
        O.units[i] = nil
      end
    end
    return ok, absent, foreign
  end

  -- The goal's statuses from the world (like farm.lua's evaluate): its parts (ours, absent, someone else's), drills
  -- powered (electric), the chest's room (`O.full`), the ore that reached the chest (counting only rises: a take isn't a
  -- delivery) and the rate over a game minute against what the drills mine. COMPLETE is history (the goal measured its
  -- rate once); `O.operating` is what is true now: RUNNING, OUTPUT_FULL, PARTS_MISSING, PART_REPLACED, NO_FUEL...
  function M.evaluate(rec, goal)
    if goal.evaluated and game.tick - goal.evaluated < EVAL then return end
    goal.evaluated = game.tick
    local O = goal.outpost
    if not O.places then return end
    local e = rec.entity
    local surface = e.surface
    local present_n, absent, foreign = parts_state(rec, O)
    O.missing, O.foreign = absent, #foreign
    local drills, powered, reason, working = 0, 0, nil, 0
    for _, p in ipairs(O.drills) do
      local d = util.standing(surface, e.force, O.drill.entity, p)
      if d then
        drills = drills + 1
        if O.mode == "burner" or d.is_connected_to_electric_network() then powered = powered + 1 end
        local st = d.status
        if st == defines.entity_status.working then working = working + 1 end
        if st == defines.entity_status.no_fuel then reason = "NO_FUEL"
        elseif st == defines.entity_status.no_power or st == defines.entity_status.low_power then reason = "INSUFFICIENT_POWER" end
      end
    end
    O.drills_built, O.drills_powered = drills, powered
    local built = present_n == #O.places and powered == #O.drills
    local chest = chest_of(surface, O)
    local n = chest and chest.get_item_count(O.product) or 0
    -- (Room by what an insertion would really do, not a stack count: the chest may hold other things.)
    local full = chest ~= nil and not chest.get_inventory(defines.inventory.chest).can_insert{name = O.product, count = 1}
    O.full = full
    O.reach = O.reach or {total = O.delivered or 0, last = O.last}
    -- A chest something takes from as it fills can't tell what reached it (an inserter of the owner's keeps it empty for ever, and the
    -- goal waited for ore that had long gone through): then what the working drills mine counts, and the goal says so.
    local took = chest and O.reach.last and n < O.reach.last
    for _, i in ipairs(chest and surface.find_entities_filtered{type = "inserter", position = O.chest, radius = 3} or {}) do
      if i.pickup_target == chest then took = true end
    end
    if took then O.drained = game.tick end
    O.last = nil
    local before = O.reach.total
    if chest then goals.arrived(O.reach, n) else O.reach.last = nil end
    local drained = O.drained and game.tick - O.drained < 2 * VERIFY_TICKS
    if drained and O.looked and drills > 0 then
      local mined = O.expect_s * working / #O.drills * math.min(game.tick - O.looked, 2 * EVAL) / 60
      O.reach.total = before + math.max(O.reach.total - before, mined)
    end
    O.looked = game.tick
    O.delivered = O.reach.total
    O.counting = drained and ("its chest is emptied as it fills, so what its working drills mine is counted (" .. working .. " of " .. #O.drills .. " working)") or nil
    goal.samples = goal.samples or {}
    if built and not full then
      local s = goal.samples
      s[#s + 1] = {tick = game.tick, delivered = O.delivered}
      while #s > 2 and s[2].tick <= game.tick - VERIFY_TICKS do table.remove(s, 1) end
    else
      goal.samples = {}
    end
    local s = goal.samples
    local rate
    if #s >= 2 and s[#s].tick - s[1].tick >= VERIFY_TICKS - EVAL then
      rate = (s[#s].delivered - s[1].delivered) * 60 / (s[#s].tick - s[1].tick)
    end
    O.measured = rate or O.measured_before
    if rate then O.measured_before = rate end
    -- What's true now.
    local at = "(" .. math.floor(O.chest.x) .. "," .. math.floor(O.chest.y) .. ")"
    local op, problem
    local full_text = "OUTPUT_FULL: the " .. O.kit.chest .. " at " .. at .. " can't take any more " .. O.product .. "; empty it for the drills to go on"
    if #foreign > 0 then
      local f = foreign[1]
      op = "PART_REPLACED"
      problem = "PART_REPLACED: a " .. f.name .. " the engineer didn't build stands at (" .. f.position.x .. "," .. f.position.y .. ") where the outpost's own goes" ..
        (#foreign > 1 and (" (and " .. (#foreign - 1) .. " more)") or "")
    elseif absent > 0 then
      op, problem = "PARTS_MISSING", "PARTS_MISSING: " .. absent .. " of the outpost's " .. #O.places .. " parts are gone; the engineer puts them back"
    elseif full then
      op = "OUTPUT_FULL"
      problem = full_text
    elseif powered < #O.drills then
      op, problem = reason or "NO_POWER", (reason or "NO_POWER") .. ": " .. (#O.drills - powered) .. " drills aren't powered"
    else
      op = "RUNNING"
    end
    O.operating, O.problem = op, problem
    -- (Each said once while its condition lasts, whatever else is wrong meanwhile.)
    if full then tell_once(rec, goal, "OUTPUT_FULL", full_text) else clear_told(O, "OUTPUT_FULL") end
    if #foreign > 0 then tell_once(rec, goal, "PART_REPLACED", problem) else clear_told(O, "PART_REPLACED") end
    set_problem(goal)
    for _, t in ipairs(goal.tasks) do
      local before = t.status
      if t.kind == "BUILD" then
        t.built = drills
        -- (Monotonic once the goal is COMPLETE: what a part lost does is `operating`, not a goal turned back.)
        t.status = (built or goal.status == "COMPLETE") and "COMPLETE" or "AVAILABLE"
      elseif goal.status ~= "COMPLETE" then
        t.measured = rate and math.floor(rate * 100 + 0.5) / 100 or nil
        t.status = (built and rate and rate >= VERIFY_SHARE * O.expect_s) and "COMPLETE" or (built and "VERIFYING" or "BLOCKED")
        t.reason = (built and not rate and op ~= "RUNNING" and op) or ((built and rate and rate < VERIFY_SHARE * O.expect_s) and reason) or nil
        t.detail = t.status ~= "COMPLETE" and O.counting or nil
      end
      if t.status ~= before then t.changed = game.tick end
    end
    -- A part of someone else's where ours goes stops a goal still being built; a finished one only reports it.
    if goal.status == "ACTIVE" and op == "PART_REPLACED" then
      goals.block(rec, goal, "PART_REPLACED", (problem:gsub("^PART_REPLACED: ", "")))
      return
    end
    if goal.status == "ACTIVE" and goal.tasks[#goal.tasks].status == "COMPLETE" then
      local at_ = O.chest
      local how = O.mode == "electric" and ("powered through " .. (O.field_poles + O.line_poles) .. " poles") or ("each fed " .. O.fuel .. " off a lane")
      local asked = O.rate_s and string.format("asked %.2f/s", O.rate_s) or O.drills_asked and ("asked " .. O.drills_asked .. " drills") or "the whole of what one belt takes"
      goals.finish(rec, goal, "COMPLETE", string.format("%s outpost running: %d %s%s%s (%s) onto a belt into a %s at (%d,%d), measured %.2f %s/s into the chest " ..
        "over a game minute (the drills mine up to %.2f/s; %s); the rest of the patch (%d tiles) is free",
        O.resource, O.n, O.drill.item, O.n == 1 and "" or "s", O.rows == 2 and " in two shifted rows" or "", how, O.kit.chest, math.floor(at_.x), math.floor(at_.y),
        rate, O.product, O.expect_s, asked, math.max(0, (O.patch_tiles or 0) - (O.tiles_used or 0))))
    end
  end

  -- The fuel chests at the burner lanes' heads, kept filled by watermarks (like belt lines'): under FUEL_LOW a chest is
  -- filled to FUEL_HIGH, `goal.fuel_refill` until it is. An action, or nil and what it waits for.
  local function keep_fuel(rec, w, goal, h)
    local O = goal.outpost
    if not (O.placed and O.mode == "burner" and O.fuel) then return nil end
    -- (Nothing to burn while the chest is full: the drills have stopped, and a trip would fill chests for nothing.)
    if O.full then O.fuel_problem = nil; set_problem(goal); return nil end
    local e = rec.entity
    local surface = e.surface
    local fuel = O.fuel
    local high = math.min(FUEL_HIGH, prototypes.item[fuel].stack_size)
    local want, chests = 0, {}
    local problem
    for j in ipairs(O.fuel_chests) do
      -- (Only the chest the engineer built: one put in its place by someone else is never filled.)
      local c, foreign = own_at(surface, O, O.fuel_idx and O.fuel_idx[j])
      if foreign then
        problem = "PART_REPLACED: a fuel chest of the " .. goal.item .. " outpost was replaced by someone else's; it isn't filled"
      elseif not c then
        problem = "NO_FUEL_CHEST: a fuel chest of the " .. goal.item .. " outpost is gone; it's put back with the outpost's missing parts"
      else
        local have = c.get_item_count(fuel)
        if have < FUEL_LOW or (goal.fuel_refill and have < high) then
          chests[#chests + 1] = {c, high - have}
          want = want + high - have
          if have == 0 then problem = "NO_FUEL: a fuel chest of the " .. goal.item .. " outpost is empty; bringing " .. fuel end
        end
      end
    end
    O.fuel_problem = problem
    set_problem(goal)
    if #chests == 0 then goal.fuel_refill = nil; return nil end
    goal.fuel_refill = true
    if e.get_item_count(fuel) < want then
      local action, waiting, busy = h.get_items(rec, w, {{fuel, want}}, goal.item .. " outpost's fuel")
      if busy then return action, waiting end
    end
    local held = e.get_item_count(fuel)
    if held == 0 then return nil, "gathering " .. fuel .. " for the " .. goal.item .. " outpost's fuel chests" end
    local steps = {}
    for _, x in ipairs(chests) do
      local n = math.min(x[2], held)
      if n > 0 then
        steps[#steps + 1] = {action = "insert", item = fuel, count = n, x = x[1].position.x, y = x[1].position.y, expect_unit = x[1].unit_number}
        held = held - n
      end
    end
    return {kind = "steps", describe = "filling the " .. goal.item .. " outpost's fuel chests", args = {steps = steps}}
  end

  -- What the engineer does next for the goal, or nil and what it waits for. `C` is cells.lua (keep-out areas,
  -- network poles, pole lines).
  function M.decide(rec, w, goal, h, C)
    M.evaluate(rec, goal)
    if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return nil end
    local O, e = goal.outpost, rec.entity
    if not O.places then
      if goal.status ~= "ACTIVE" then return nil end
      local s = h.state(rec)
      local done, code, why = M.step(rec, goal, function() return C.keep_out(rec, s, h) end, C)
      if code then
        O.search = nil
        goals.block(rec, goal, code, why)
        return nil, why
      end
      if not done then return nil, "planning the " .. O.resource .. " outpost" end
      h.tell(rec, string.format("Mining %s: %d %s%s%s (%.2f %s/s) onto a belt into a %s at (%d,%d), %s.", O.resource, O.n, O.drill.item, O.n == 1 and "" or "s",
        O.rows == 2 and " in two shifted rows" or "", O.expect_s, O.product, O.kit.chest, math.floor(O.chest.x), math.floor(O.chest.y),
        O.mode == "electric" and ("powered through " .. (O.field_poles + O.line_poles) .. " poles from the network")
          or ("each fed " .. O.fuel .. " off a lane by an inserter, the lane's chest filled by me")))
      goal.evaluated = nil
    end
    local surface = e.surface
    -- Building, and putting back what's gone (a part lost before or after COMPLETE: evaluate counts them).
    local building = (goal.status == "ACTIVE" and not O.placed) or ((O.missing or 0) > 0 and (O.foreign or 0) == 0)
    if building then
      local extra
      local ins = prototypes.entity[O.kit.inserter]
      local f = ins and ins.burner_prototype and goals.fuel_item(surface, e.force)
      if f and prototypes.item[f] then
        local missing = 0
        for _, pl in ipairs(O.places) do
          if pl[1] == O.kit.inserter and not util.standing(surface, e.force, entity_of(pl[1]), pl[2].position) then missing = missing + 1 end
        end
        if missing > 0 then extra = {{f, missing * util.PRIME_FUEL}} end
      end
      local action, waiting, steps = h.place_all(rec, w, O.places, extra, goal.item .. " outpost")
      if not steps then return action, waiting end
      if #steps == 0 then
        O.placed = true
      else
        -- Materials in hand: a build beside the site meanwhile that would feed or drain it stops the work (before anything more
        -- goes up), where site selection saw none.
        local parts = {}
        for _, pl in ipairs(O.places) do parts[#parts + 1] = {entity_of(pl[1]), pl[2].position, pl[2].direction or 0} end
        local leak = M.leaks(surface, parts, O.area)
        if leak then
          local text = "something built beside the outpost's site since it was planned " .. leak .. ": nothing more is built there"
          if goal.status == "ACTIVE" then
            goals.block(rec, goal, "LAYOUT_CONFLICT", text)
          else
            O.problem, O.operating = "LAYOUT_CONFLICT: " .. text, "LAYOUT_CONFLICT"
            set_problem(goal)
            tell_once(rec, goal, "LAYOUT_CONFLICT", text)
          end
          return nil, text
        end
        local partial = #steps > MAX_STEPS
        while #steps > MAX_STEPS do table.remove(steps) end
        return {kind = "steps", describe = "building the " .. goal.item .. " outpost", args = {steps = steps},
          info = {goal_id = goal.id, origin = goal.origin, label = goal.item .. " outpost", partial = partial}}
      end
    end
    local keep, why = keep_fuel(rec, w, goal, h)
    if keep then
      keep.info = {goal_id = goal.id, origin = goal.origin, label = "feeding"}
      return keep
    end
    return nil, why or (goal.status == "ACTIVE" and ("checking the " .. goal.item .. " outpost's output") or nil)
  end

  -- For goals.describe: how the outpost is fed, in words.
  function M.describe(goal)
    local O = goal.outpost
    if not O.places then return "an outpost on " .. O.resource .. " (being planned)" end
    return "mined by its own " .. (O.drills_built or 0) .. " of " .. O.n .. " " .. O.drill.item .. "s (" .. string.format("%.2f", O.expect_s) .. " " ..
      O.product .. "/s) onto a belt into a " .. O.kit.chest .. " at " .. serpent.line(util.pos(O.chest)) .. "; " ..
      (O.mode == "electric" and ("powered: " .. (O.field_poles + O.line_poles) .. " poles") or ("burner drills fed " .. O.fuel .. " off a lane, the lane's chest filled by the engineer")) ..
      (O.rows == 2 and "; two shifted rows" or "") ..
      (O.operating and O.operating ~= "RUNNING" and ("; operating now: " .. O.operating) or "") .. (O.counting and ("; " .. O.counting) or "")
  end

  -- A player (or a robot on a player's order) mined one of an outpost's own parts: the owner's choice, so every outpost it
  -- belonged to is PAUSED_BY_OWNER naming the part, its pending work stopped, and nothing is rebuilt until a goal resume.
  -- (The engineer's own pickups aren't these events, and a part destroyed or gone otherwise is repaired as usual.)
  function M.part_mined(entity)
    if not (entity and entity.valid) then return end
    local p, surface = entity.position, entity.surface.name
    local owners = sorted.keys(storage.goals or {})
    for _, owner in ipairs(owners) do
      for _, goal in ipairs(storage.goals[owner].list) do
        local O = goal.outpost
        if O and O.places and goal.surface == surface and (goal.status == "ACTIVE" or goal.status == "COMPLETE") then
          for i, pl in ipairs(O.places) do
            local bound = O.units[i]
            if bound ~= nil and entity_of(pl[1]) == entity.name and math.abs(pl[2].position.x - p.x) < 0.6 and math.abs(pl[2].position.y - p.y) < 0.6
                and (bound == 0 or bound == entity.unit_number) then
              local text = "the " .. entity.name .. " at (" .. p.x .. "," .. p.y .. ") was mined by a player"
              goal.paused_from, goal.status = goal.status, "PAUSED_BY_OWNER"
              goal.reason = "PAUSED_BY_OWNER: " .. text .. "; nothing of the outpost is rebuilt or fed until the goal is resumed"
              goal.evaluated = nil
              O.units[i] = nil
              local rec = storage.engineers[owner]
              if rec and rec.job and rec.job.auto and rec.job.auto.goal_id == goal.id then jobs.cancel(rec) end
              if goal.origin == "PLAYER" then util.emit(owner, "goal_blocked", {goal = goal.id, item = goal.item, result = goal.reason}) end
              break
            end
          end
        end
      end
    end
  end

  goals.evaluate_outpost = M.evaluate

  goals.describe_outpost = M.describe
end

return P
