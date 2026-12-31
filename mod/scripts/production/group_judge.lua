-- "What limits my red science?" (docs/plans/improve.md, pass 1): reads a standing group (group_read.lua), works out what
-- it can do (block_check.lua), watches what it does, and says what holds it back and what would lift that. It changes
-- nothing. A reading is stepped from M.tick and waits in storage.readings, one an engineer.
local words = require("scripts.words.init")
local status = require("scripts.core.status")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local proto = require("scripts.core.proto")
local group = require("scripts.core.group")
local read = require("scripts.production.group_read")
local check = require("scripts.production.block_check")
local rates = require("scripts.production.block_rates")
local F = require("scripts.production.block_facts")
local index = require("scripts.knowledge.index")

local M = {}

M.WINDOW = 1800 -- ticks the machines are watched
local EVERY = 30 -- ticks between looks at them
local KEPT = 1800 -- ticks an answer is given again
local HELD = 0.85 -- of what it could do: at or above, what the check names is what holds it
local OFTEN = 0.2 -- of the looks: a state seen this much is worth saying

local function place(e) return geometry.short_text(e.position) end
local function num(v) return (string.format("%.2f", v):gsub("0+$", ""):gsub("%.$", "")) end

-- The next faster transport belt the force can build, or nil.
local function faster_belt(force, speed)
  local best
  local found = prototypes.get_entity_filtered{{filter = "type", type = "transport-belt"}}
  for _, name in ipairs(sorted.keys(found)) do
    local p = found[name]
    local item = p.items_to_place_this and p.items_to_place_this[1]
    local recipe = item and handcraft.enabled_for(force, item.name)
    if recipe and recipe.enabled and not p.hidden and p.belt_speed > speed + 1e-9 and (not best or p.belt_speed < best.belt_speed) then best = p end
  end
  return best
end

-- The faster entities of `kind`, the size of `m`, the force can build: slowest first.
local function bigger(force, m, speed_of, fits)
  local out = {}
  local found = prototypes.get_entity_filtered{{filter = "type", type = m.type}}
  for _, name in ipairs(sorted.keys(found)) do
    local p = found[name]
    local item = p.items_to_place_this and p.items_to_place_this[1]
    local recipe = item and handcraft.enabled_for(force, item.name)
    if recipe and recipe.enabled and not p.hidden and p.tile_width == m.prototype.tile_width and p.tile_height == m.prototype.tile_height
        and speed_of(p) > speed_of(m.prototype) + 1e-9 and fits(p) then
      out[#out + 1] = p
    end
  end
  table.sort(out, function(a, b) return speed_of(a) < speed_of(b) end)
  return out
end

---------------------------------------------------------------------------
-- Watching

-- Crafts done, the one under way by its share (a pack craft takes 40 s: whole ones are too coarse to count).
local function crafts(m) return m.products_finished + (m.is_crafting() and m.crafting_progress or 0) end

local function watch(r)
  local s = r.read
  r.watch = {from = game.tick, next = game.tick, looks = 0, machines = {}}
  for _, m in ipairs(s.members) do
    r.watch.machines[#r.watch.machines + 1] = {e = m, finished = m.type ~= "mining-drill" and crafts(m) or 0, seen = {}, missing = {}}
  end
end

local function look(r)
  local w = r.watch
  w.looks = w.looks + 1
  for _, x in ipairs(w.machines) do
    local m = x.e
    if m.valid then
      local state = status.kind(m.status) or "other"
      x.seen[state] = (x.seen[state] or 0) + 1
      local recipe = state == "short" and group.recipe_of(m)
      if recipe then
        local input = m.get_inventory(defines.inventory.crafter_input)
        for _, i in ipairs(recipe.ingredients) do
          if i.type == "item" and input and input.get_item_count(i.name) < i.amount then x.missing[i.name] = (x.missing[i.name] or 0) + 1 end
        end
      end
    end
  end
  w.next = game.tick + EVERY
end

-- The share of the looks at `machines` (those `only` accepts) that found `state`.
local function share(r, state, only)
  local n, total = 0, 0
  for _, x in ipairs(r.watch.machines) do
    if x.e.valid and (not only or only(x.e)) then n, total = n + (x.seen[state] or 0), total + r.watch.looks end
  end
  return total > 0 and n / total or 0
end

---------------------------------------------------------------------------
-- A crafting group

local function seconds(r) return math.max(1, r.watch.ran) / 60 end

-- The block's makers as block_rates counts them.
local function plan_of(block)
  local steps = {}
  for _, e in ipairs(block.entities) do
    if e.kind == "machine" then steps[e.item] = e.step end
  end
  return {product = block.goal, steps = steps}
end

local function makers(r, item)
  return function(m) return read.product(m) == item end
end

-- Items a second of the goal the makers finished while watched.
local function measured(r)
  local block, total = r.read.block, 0
  local yield
  for _, e in ipairs(block.entities) do
    if e.kind == "machine" and e.item == block.goal then yield = e.step.yield end
  end
  for _, x in ipairs(r.watch.machines) do
    if x.e.valid and read.product(x.e) == block.goal then total = total + (crafts(x.e) - x.finished) end
  end
  return total * (yield or 1) / seconds(r)
end

-- The outside item the machines went without, if any: {item, comes, needs} a second.
local function starved(r, capacity)
  local _, takes = rates.counts(plan_of(r.read.block), capacity)
  local outside = {}
  for _, src in ipairs(r.read.block.sources) do outside[src.item] = true end
  for _, item in ipairs(sorted.keys(outside)) do
    local missing, looks, comes = 0, 0, 0
    for _, x in ipairs(r.watch.machines) do
      if x.e.valid and read.ingredients(x.e)[item] then
        missing, looks = missing + (x.missing[item] or 0), looks + r.watch.looks
        for _, i in ipairs(group.recipe_of(x.e).ingredients) do
          if i.name == item then comes = comes + (crafts(x.e) - x.finished) * i.amount end
        end
      end
    end
    -- (Waiting for it now and then is how a block runs: it is short only when less of it comes than would be used.)
    local needs = takes[item] or 0
    if looks > 0 and missing / looks > OFTEN and comes / seconds(r) < HELD * needs then return {item = item, comes = comes / seconds(r), needs = needs} end
  end
end

-- {kind, ...}: "limit" (the check's), "power", "fuel", "starved", "backed_up" or "unclear".
local function verdict(r)
  local c, m = r.capacity.rate, measured(r)
  r.made = m
  local out = {kind = "unclear", full = share(r, "full", makers(r, r.read.goal))}
  if m >= HELD * c then out.kind = "limit"
  elseif share(r, "power") > OFTEN then out.kind = "power"
  elseif share(r, "fuel") > OFTEN then out.kind = "fuel"
  else
    local short = starved(r, c)
    if short then out.kind, out.short = "starved", short
    elseif out.full > OFTEN then out.kind = "backed_up" end
  end
  return out
end

-- The entity of the block at the check's limit, and its standing one.
local function limited(r)
  local l = r.capacity.limit
  for n, e in ipairs(r.read.block.entities) do
    if l and e.x == l.x and e.y == l.y then return e, r.read.real[n], n end
  end
end

-- What would lift the check's limit: {name, changes = {[entity index] = the entity as it would be}} candidates, or why none.
local function candidates(r)
  local l, block, force = r.capacity.limit, r.read.block, r.force
  local e, real, n = limited(r)
  local out = {}
  local function changed(x, key, value)
    local copy = {}
    for k, v in pairs(x) do copy[k] = v end
    copy[key] = value
    return copy
  end
  if e and e.kind == "inserter" and l.kind == "inserter" then
    for _, f in ipairs(F.inserters(force, function(item) return handcraft.enabled_for(force, item) ~= nil end)) do
      if f.reach == e.fact.reach and f.rate > e.fact.rate then
        out[#out + 1] = {name = "a " .. f.name .. " there", changes = {[n] = changed(e, "fact", f)}}
      end
    end
    return out, "no faster inserter is researched; a second one beside it would help"
  elseif e and e.kind == "machine" then
    local recipe = group.recipe_of(real)
    for _, p in ipairs(bigger(force, real, function(p) return p.get_crafting_speed("normal") end,
        function(p) return proto.crafted_by(recipe.prototype, p.crafting_categories) end)) do
      local changes, kept = {}, false
      for i, x in ipairs(block.entities) do
        if x.kind == "machine" and x.item == e.item then
          local step, modules = F.step_as(x.step, r.read.real[i], p, x.item, recipe)
          changes[i], kept = changed(x, "step", step), kept or modules
        end
      end
      out[#out + 1] = {name = p.name .. "s in place of the " .. real.name .. "s" .. (kept and ", their modules moved over," or ""), changes = changes}
    end
    return out, "only more machines, or modules, would lift it"
  elseif e and l.kind == "lane" then
    local p = faster_belt(force, real.prototype.belt_speed)
    if p then
      local changes = {}
      for i, x in ipairs(block.entities) do
        if x.kind == "belt" then changes[i] = changed(x, "lane", F.lane_rate(p.belt_speed)) end
      end
      out[1] = {name = p.name .. " for those belts", changes = changes}
    end
    return out, "no faster belt is researched"
  end
  if l.kind == "loader" then return out, "a faster loader and belt there would lift it" end
  return out, "another inserter into the chest would help"
end

local function variant(block, changes)
  local entities = {}
  for i, e in ipairs(block.entities) do entities[i] = changes[i] or e end
  return {goal = block.goal, entities = entities, sources = block.sources, both_lanes = block.both_lanes}
end

-- The thing a check's limit names, in words, on the standing group.
local function named(r, limit, block)
  for n, e in ipairs(block.entities) do
    if limit and e.x == limit.x and e.y == limit.y then
      local real = r.read.real[n]
      if e.kind == "inserter" and real.valid then
        local from, to = r.read.inserters[real.unit_number].from, r.read.inserters[real.unit_number].to
        if from and from.valid and read.product(from) then
          return "the inserter taking " .. read.product(from) .. " out of its machine at " .. place(real)
        end
        return "the inserter feeding the " .. (to and to.valid and to.name or "?") .. " at " .. place(real)
      elseif e.kind == "machine" then return "the " .. e.item .. " machines, at full speed"
      elseif e.kind == "loader" then return "the " .. real.name .. " at " .. place(real)
      elseif limit.kind == "lane" then return "a belt lane at " .. place(real) .. " (" .. num(limit.capacity) .. "/s)"
      end
    end
  end
  return limit and limit.what or "nothing"
end

local function subject(r)
  local n, name = 0, nil
  for _, m in ipairs(r.read.members) do
    if m.valid and read.product(m) == r.read.goal then n, name = n + 1, m.name end
  end
  return r.read.goal .. " (" .. n .. " " .. (name or "machine") .. ")"
end

local function tell(r)
  local c, v, l = r.capacity.rate, r.verdict, r.capacity.limit
  local out = {subject(r) .. ": making about " .. num(r.made) .. "/s now; as it stands it could make " .. num(c) .. "/s."}
  if v.kind == "limit" then
    out[2] = "Held back by " .. named(r, l, r.read.block) .. "."
    local e, real = limited(r)
    if e and e.kind == "inserter" then
      local from = r.read.inserters[real.unit_number].from
      if from and from.valid and read.product(from) then
        for _, x in ipairs(r.read.block.entities) do
          if x.kind == "machine" and x.item == read.product(from) then
            out[2] = out[2]:sub(1, -2) .. ": it moves " .. num(l.capacity) .. "/s of the " .. num(x.step.yield * x.step.per_s) .. "/s the machine makes."
            break
          end
        end
      end
    end
    if r.lift then
      out[3] = "With " .. r.lift.name .. " it would give " .. num(r.lift.rate) .. "/s; the next limit is then " .. r.lift.next .. "."
    else out[3] = r.no_lift:sub(1, 1):upper() .. r.no_lift:sub(2) .. "." end
  elseif v.kind == "starved" then
    out[2] = "Held back from outside: " .. v.short.item .. " comes in at " .. num(v.short.comes) .. "/s of the " .. num(v.short.needs) .. "/s it would use."
    out[3] = "Nothing in this group raises that: more " .. v.short.item .. " on the line that feeds it would."
  elseif v.kind == "power" then out[2] = "Held back by power: machines of it go unpowered or underpowered."
  elseif v.kind == "fuel" then out[2] = "Held back by fuel: machines of it run out."
  elseif v.kind == "backed_up" then
    out[2] = "Held back from outside: its " .. r.read.goal .. " isn't taken away, so the machines wait with full output."
    out[3] = "It does more when something uses more; then it would be held by " .. named(r, l, r.read.block) .. "."
  else
    out[2] = "It should be held only by " .. named(r, l, r.read.block) .. ", but it does less and I can't see why from the machines' states."
  end
  return out
end

---------------------------------------------------------------------------
-- A group of drills

local RIGHT = {[0] = {1, 0}, [4] = {0, 1}, [8] = {-1, 0}, [12] = {0, -1}} -- to the right of a belt facing that way

local function tell_drills(r)
  local drills, lanes, total, cap, belt = {}, {0, 0}, 0, nil, nil
  local made, rate_of = 0, {}
  for _, x in ipairs(r.watch.machines) do
    local m = x.e
    if m.valid then
      local _, rate = index.mined(m)
      rate = rate or 0
      drills[#drills + 1] = m
      total = total + rate
      rate_of[m.unit_number] = rate
      made = made + rate * (x.seen.working or 0) / r.watch.looks
      local to = r.read.grid[math.floor(m.drop_position.x) * 131072 + math.floor(m.drop_position.y)]
      if to and to.valid and to.type == "transport-belt" then
        local side = RIGHT[to.direction] or RIGHT[0]
        local lane = (m.drop_position.x - to.position.x) * side[1] + (m.drop_position.y - to.position.y) * side[2] > 0 and 2 or 1
        lanes[lane] = lanes[lane] + rate
        belt, cap = to, F.lane_rate(to.prototype.belt_speed)
      end
    end
  end
  local could = cap and math.min(cap, lanes[1]) + math.min(cap, lanes[2]) or total
  local out = {#drills .. (#drills == 1 and " drill on " or " drills on ") .. r.read.goal .. ": mining about " .. num(made) .. "/s now; as they stand they could give " .. num(could) .. "/s."}
  local dry, fuel, power, full = share(r, "mined_out"), share(r, "fuel"), share(r, "power"), share(r, "full")
  local m = drills[1]
  local better = m and bigger(r.force, m, function(p) return p.mining_speed end, function() return true end)[1]
  if made < HELD * could and dry > OFTEN then
    out[2] = "Held back by the patch: " .. math.floor(dry * #drills + 0.5) .. " of them have nothing left under them."
    out[3] = "Drills on ore that is left would lift it; the rest can come down."
  elseif made < HELD * could and fuel > OFTEN then out[2] = "Held back by fuel: drills of it run out."
  elseif made < HELD * could and power > OFTEN then out[2] = "Held back by power: drills of it go unpowered."
  elseif made < HELD * could and full > OFTEN then
    out[2] = "Held back from outside: the ore isn't taken away, so the drills wait."
    out[3] = "They mine more when something uses more; nothing needs changing here."
  elseif cap and (lanes[1] > cap * 1.01 or lanes[2] > cap * 1.01) then
    out[2] = "Held back by the belt at " .. place(belt) .. ": a lane takes " .. num(cap) .. "/s and its drills can mine " .. num(math.max(lanes[1], lanes[2])) .. "/s."
    local p = faster_belt(r.force, belt.prototype.belt_speed)
    if p then
      local next_cap = F.lane_rate(p.belt_speed)
      out[3] = "With " .. p.name .. " there it would give " .. num(math.min(next_cap, lanes[1]) + math.min(next_cap, lanes[2])) .. "/s."
    end
  elseif made >= HELD * could then
    out[2] = "Held back only by the drills themselves."
    if better then
      local gain = could * better.mining_speed / m.prototype.mining_speed
      if cap then gain = math.min(cap, lanes[1] * better.mining_speed / m.prototype.mining_speed) + math.min(cap, lanes[2] * better.mining_speed / m.prototype.mining_speed) end
      out[3] = "With " .. better.name .. "s in their places they would give " .. num(gain) .. "/s."
    else out[3] = "More drills, or modules, would lift it." end
  else out[2] = "They do less than they could and I can't see why from their states." end
  return out
end

---------------------------------------------------------------------------
-- Stepping

local function finish(r, lines)
  r.answer, r.done = lines, game.tick
  r.read, r.watch, r.checking, r.trials, r.capacity = nil, nil, nil, nil, nil
end

-- The check's errors with map places for the block's own; a machine no inserter from a belt or chest brings to is fed the
-- missing item by hand.
local function unfollowed(r, errors)
  local o, first = r.read.o, errors[1]
  -- (The tile in the facts is the read block's: said as the map's. `at` is a tile's key, a lane's with the lane, which isn't said.)
  local there = {}
  for k, v in pairs(first) do there[k] = v end
  if there.x then there.x, there.y = there.x + o.x, there.y + o.y end
  if there.at then
    local x, y = there.at:match("^(%-?%d+),(%-?%d+)")
    there.at = (tonumber(x) + o.x) .. "," .. (tonumber(y) + o.y)
  end
  local text = words.say(there)
  local item, x, y = first.code == "check_no_input" and first.item, first.x, first.y
  for n, e in ipairs(r.read.block.entities) do
    if item and e.kind == "machine" and e.x == x and e.y == y then
      local m = r.read.real[n]
      -- (From another machine it would bring only that machine's product.)
      local line = false
      for _, link in ipairs(r.read.gives[m.unit_number] or {}) do
        local from = link.from
        line = line or (from and from.valid and not read.product(from)) or false
      end
      if not line then
        return "The " .. r.read.goal .. " (" .. m.name .. " at " .. place(m) .. ") is fed by hand: no inserter brings it " .. item ..
          ". There is no line to improve until one does."
      end
    end
  end
  return "I can't follow it: " .. text .. "."
end

local function step(r)
  local s = r.read
  if r.stage == "read" then
    if not read.step(s) then return end
    if s.why then return finish(r, {s.why .. "."}) end
    if s.drills then r.stage = "watch" watch(r)
    else r.stage, r.checking = "check", check.start(s.block) end
  elseif r.stage == "check" then
    if not check.step(r.checking) then return end
    local got = r.checking.result
    if got.errors then return finish(r, {unfollowed(r, got.errors)}) end
    r.capacity, r.checking, r.stage = got, nil, "watch"
    watch(r)
  elseif r.stage == "watch" then
    local w = r.watch
    if game.tick >= w.next then look(r) end
    if game.tick - w.from < M.WINDOW then return end
    w.ran = game.tick - w.from
    if s.drills then return finish(r, tell_drills(r)) end
    r.verdict = verdict(r)
    if r.verdict.kind ~= "limit" then return finish(r, tell(r)) end
    r.trials, r.no_lift = candidates(r)
    r.trial, r.stage = 1, "lift"
  else
    local trial = r.trials[r.trial]
    if not trial then return finish(r, tell(r)) end
    if not r.checking then r.checking = check.start(variant(s.block, trial.changes)) return end
    if not check.step(r.checking) then return end
    local got = r.checking.result
    if got.rate and got.rate > r.capacity.rate + 1e-9 then
      -- (The first that moves the limit elsewhere; else the fastest.)
      local moved = not (got.limit and got.limit.x == r.capacity.limit.x and got.limit.y == r.capacity.limit.y)
      r.lift = {name = trial.name, rate = got.rate, next = named(r, got.limit, r.checking.block)}
      if moved then r.checking = nil return finish(r, tell(r)) end
    end
    r.checking, r.trial = nil, r.trial + 1
  end
end

function M.tick()
  local all = storage.readings
  if not all then return end
  local ids = sorted.keys(all)
  -- (One reading a tick, in turn: the same work on every peer.)
  local busy = {}
  for _, id in ipairs(ids) do
    local r = all[id]
    if not r.done then busy[#busy + 1] = id
    elseif game.tick - r.done > KEPT then all[id] = nil end
  end
  if not busy[1] then
    if not next(all) then storage.readings = nil end
    return
  end
  local id = busy[game.tick % #busy + 1]
  local r = all[id]
  if not (r.force.valid and r.surface.valid) then all[id] = nil return end
  step(r)
end

-- The answer about what stands at (x, y) for engineer `rec`: {reading = lines}, or that it is still being looked at.
function M.ask(rec, x, y)
  local e = rec.entity
  storage.readings = storage.readings or {}
  local r = storage.readings[rec.id]
  if r and r.surface == e.surface and math.abs(r.at.x - x) < 1 and math.abs(r.at.y - y) < 1 then
    if r.done and game.tick - r.done <= KEPT then return {reading = r.answer} end
    if not r.done then
      local left = math.ceil((M.WINDOW - (r.watch and game.tick - r.watch.from or 0)) / 60)
      return {looking = "still watching it (about " .. math.max(1, left) .. " s more): call goal status with the same x, y again"}
    end
  end
  storage.readings[rec.id] = {stage = "read", at = {x = x, y = y}, surface = e.surface, force = e.force,
    read = read.start(e.surface, e.force, {x = x, y = y})}
  return {looking = "watching what stands there (about " .. math.ceil(M.WINDOW / 60) .. " s): call goal status with the same x, y again"}
end

return M
