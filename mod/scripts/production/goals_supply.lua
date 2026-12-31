-- What a goal can count on being given: how much of an item the base makes without the engineer's hands, shared between the
-- running goals. Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).
-- (Acting on a shortage is supply_goals.lua's.)

local rates = require("scripts.core.rates")
local util = require("scripts.core.util")
local built = require("scripts.core.built")
local group = require("scripts.core.group")
local containers = require("scripts.core.containers")
local plan = require("scripts.knowledge.plan")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local imports = require("scripts.knowledge.imports")
local base_supply = require("scripts.job.base_supply")
local index = require("scripts.knowledge.index")
local lines = require("scripts.production.lines")
local ledger = require("scripts.knowledge.goals_ledger")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local machine_off = require("scripts.production.machine_off")
local mined_out = require("scripts.production.mined_out")
local words = require("scripts.words.init")

local P = {}

local SCAN_TICKS = 600
local SMELTING = {smelting = true}
local TYPES = {"mining-drill", "inserter", "loader", "loader-1x1", "furnace", "assembling-machine"}
local BELTS = {["transport-belt"] = true, ["underground-belt"] = true, splitter = true, loader = true, ["loader-1x1"] = true,
  ["linked-belt"] = true}

function P.init(M, shared)
  local VERIFY_SHARE = shared.VERIFY_SHARE

  -- Whether `g` is a goal added to feed others.
  function M.is_supply(g) return g.add_tag ~= nil and g.add_tag:find("^supply") ~= nil end

  -- Whether `g` is given what the base supplies (the engineer or the bus carries it to its machines): a line or an
  -- outpost makes its own, and a supply goal asks for none.
  function M.takes_supply(g)
    return g.kind == "automate" and not (goal_kinds.of(g).unsupplied or M.is_supply(g))
  end

  -- The mined thing `item` comes from and how much of it one item takes: itself, or the ore it is smelted from. Nil when no
  -- drill and furnace give it here (wood is cut or farmed): it stays the engineer's to fetch. Smelting is what a furnace
  -- does to an ore of `surface`, not any recipe of one ingredient (scrap recycled into gears).
  local function mined_from(item, surface)
    local res = plan.resource_for(item)
    if res then return res, 1 end
    local r, per = sources.best_smelt(item, function(r)
      local ore = util.crafted_by(r, SMELTING) and plan.resource_for(r.ingredients[1].name)
      return ore and (imports.placed(surface.map_gen_settings, ore.name) or sources.tiles(surface, ore.name, {limit = 1})[1] ~= nil) or false
    end)
    if r then return plan.resource_for(r.ingredients[1].name), 1 / per end
  end

  -- Whether `goal` counts on another goal's machines for `item` (it was planned so: goal.counts_on).
  local function counted(goal, item) return goal.counts_on ~= nil and goal.counts_on[item] ~= nil end

  -- Under half of what one basic drill gives (its slowest, a minute) a player wouldn't build for it: fetched by hand.
  local function by_hand_below(force, res, per_item)
    local slowest
    for _, d in ipairs(reach.drills(res.resource_category)) do
      local drill = prototypes.entity[d.entity]
      local rate = drill.mining_speed and drill.mining_speed > 0 and rates.drill(drill, res, nil, force.mining_drill_productivity_bonus)
      if rate and (not slowest or rate < slowest) then slowest = rate end
    end
    if not slowest then return math.huge end
    return 0.5 * slowest * 60 / per_item
  end

  local function candidates(rec)
    local e = rec.entity
    if base_supply.on() then return index.every(e.surface, e.force, TYPES) end
    local out = {}
    for _, t in ipairs(TYPES) do
      for _, x in pairs(built.of(rec, t)) do
        if x.valid then out[#out + 1] = x end
      end
    end
    return out
  end

  local function crafting(m)
    return m.type == "furnace" or m.type == "assembling-machine"
  end

  -- Whether robots fill this chest.
  local function robot_filled(chest)
    local mode = chest.type == "logistic-container" and chest.prototype.logistic_mode
    return mode == "requester" or mode == "buffer"
  end

  -- Whether all `recipe` takes is fluid, and `m` holds each: fed by pipe, with nothing for an arm to bring.
  local function piped(m, recipe)
    for _, i in ipairs(recipe.ingredients) do
      if i.type ~= "fluid" or m.get_fluid_count(i.name) <= 0 then return false end
    end
    return #recipe.ingredients > 0
  end

  -- What drills and machines give a minute with nothing carried by hand (fuel apart), by item; `skip`: machines counted
  -- with their goal instead.
  local function scan(rec, skip)
    local made, drilled, feeds, filled, machines = {}, {}, {}, {}, {}
    local function add(t, k, n) t[k] = (t[k] or 0) + n end
    for _, x in ipairs(candidates(rec)) do
      if x.type == "inserter" then
        local from, to = x.pickup_target, x.drop_target
        if from and to and to.unit_number then
          if containers.is_chest(to.type) then filled[to.unit_number] = true end
          feeds[#feeds + 1] = {from = from, to = to.unit_number}
        end
      elseif x.type == "loader" or x.type == "loader-1x1" then
        -- (One that takes from a belt: into a machine, or into a chest an arm takes from.)
        local to = x.loader_type == "input" and x.loader_container
        if to and to.unit_number then
          if containers.is_chest(to.type) then filled[to.unit_number] = true end
          feeds[#feeds + 1] = {from = x, to = to.unit_number}
        end
      elseif x.type == "mining-drill" then
        local target = x.mining_target
        if target and target.valid then
          local to = util.drill_target(x)
          for _, p in ipairs(group.digs(x)) do
            if p.type == "item" then
              local n = p.rate * 60
              if to and crafting(to) then add(drilled, to.unit_number, n)
              elseif to or util.drop_belt(x) then
                add(made, p.name, n)
              end
              if to and containers.is_chest(to.type) then filled[to.unit_number] = true end
            end
          end
        end
      elseif crafting(x) then
        machines[#machines + 1] = x
      end
    end
    local fed = {}
    for _, f in ipairs(feeds) do
      local from = f.from
      -- (A chest counts when machines fill it: one the engineer fills is its hands.)
      if from.valid and (BELTS[from.type] or crafting(from) or (from.unit_number and filled[from.unit_number]) or robot_filled(from)) then
        fed[f.to] = true
      end
    end
    for _, m in ipairs(machines) do
      local unit = m.unit_number
      local recipe = not skip[unit] and group.recipe_of(m)
      if recipe and (fed[unit] or drilled[unit] or piped(m, recipe)) then
        local crafts = m.crafting_speed / recipe.energy * 60
        if drilled[unit] and not fed[unit] then crafts = math.min(crafts, drilled[unit] / recipe.ingredients[1].amount) end
        for _, p in ipairs(recipe.products) do
          if p.type == "item" then add(made, p.name, crafts * rates.yield(recipe, p.name, rates.standing_bonus(m, recipe))) end
        end
      end
    end
    return made
  end

  -- What a built line gives a minute: as measured, or as planned while unmeasured and while a minute's worth waits in its
  -- chests (it stands still because nothing takes it, which is no shortage). With drills mined out, no more than the others give.
  local function line_rate(rec, g)
    local last, waiting = g.tasks[#g.tasks], 0
    for _, chest in ipairs(M.output_chests(rec.entity, g)) do waiting = waiting + chest.get_item_count(g.item) end
    local measured = waiting < g.rate and last.kind == "VERIFY" and last.measured
    local left = mined_out.line_left(rec.entity.surface, g)
    local gives = measured or g.rate
    return left and math.min(gives, left) or gives
  end

  -- How much of each item is made a minute without the engineer's hands: what its machines give (by capacity), and its own
  -- built lines by what they were measured to give (planned, until then). Looked at every SCAN_TICKS.
  function M.hands_off(rec)
    storage.hands_off = storage.hands_off or {}
    local surface = rec.entity.surface.name
    local c = storage.hands_off[rec.id]
    if c and c.surface == surface and game.tick - c.tick < SCAN_TICKS then return c.made end
    local skip, lines = {}, {}
    for _, g in ipairs(M.here(rec)) do
      if g.line and g.block and g.block.placed and (g.status == "ACTIVE" or g.status == "COMPLETE") then
        for _, m in ipairs(M.cells_of(rec, g.recipe, g)) do skip[m.unit_number] = true end
        lines[#lines + 1] = g
      end
    end
    local made = scan(rec, skip)
    for _, g in ipairs(lines) do made[g.item] = (made[g.item] or 0) + line_rate(rec, g) end
    storage.hands_off[rec.id] = {tick = game.tick, surface = surface, made = made}
    return made
  end

  -- The smelted items `goal` takes from the base: {task, ore, per_item}. What is only dug is brought by hand: a line saves
  -- the smelting and hauling, not a drill's worth of digging.
  local function plates_of(goal)
    local out = {}
    for _, t in ipairs(goal.tasks) do
      if t.kind == "SUPPLY" and not t.fluid and not counted(goal, t.target) then
        local res, per_item = mined_from(t.target, game.surfaces[goal.surface])
        -- (Smelted: nothing digs the item itself. A resource's name needn't be its product's.)
        if res and not plan.resource_for(t.target) then out[#out + 1] = {t = t, ore = res, per_item = per_item} end
      end
    end
    return out
  end

  -- What the goals before `goal` count on, a minute, by item: this engineer's by number, and with production shared by the
  -- force those of the force's other engineers asked for earlier.
  local function claimed_before(rec, goal)
    local claimed = {}
    local function claim(g)
      if M.takes_supply(g) and g.surface == goal.surface and (g.status == "ACTIVE" or (g.status == "COMPLETE" and g.block)) then
        for _, t in ipairs(g.tasks) do
          if t.kind == "SUPPLY" and not t.fluid and not counted(g, t.target) then claimed[t.target] = (claimed[t.target] or 0) + t.rate end
        end
      end
    end
    local others = base_supply.sharers(rec)
    if next(others) then
      for g, owner in ledger.each(goal.surface) do
        if others[owner] and ((g.created or 0) < (goal.created or 0) or (g.created == goal.created and owner < rec.id)) then claim(g) end
      end
    end
    for _, g in ipairs(ledger.book(rec.id).list) do
      if g == goal then break end
      claim(g)
    end
    return claimed
  end

  -- What `goal` lacks to give its rate, in short phrases: what its machines are found wanting (`t`, its VERIFY task), and
  -- what the base makes too little of without the engineer's hands.
  function M.lacks(rec, goal, t)
    local short = {}
    local reason = t.reason
    for _, m in ipairs(not reason and M.cells_of(rec, goal.recipe, goal) or {}) do
      if m.status == defines.entity_status.no_power then reason = "NO_POWER"
      elseif m.status == defines.entity_status.no_fuel then reason = "NO_FUEL" end
    end
    if goal.fluid_problem or reason then short[1] = goal.fluid_problem and words.say(goal.fluid_problem) or (reason == "NO_FUEL" and "its machines run out of fuel" or "there is too little power") end
    if M.takes_supply(goal) then
      local made, claimed = M.hands_off(rec), claimed_before(rec, goal)
      for _, s in ipairs(goal.tasks) do
        local have = s.kind == "SUPPLY" and not s.fluid and not counted(goal, s.target)
          and math.max(0, (made[s.target] or 0) - (claimed[s.target] or 0))
        if have and have < s.rate * VERIFY_SHARE then
          short[#short + 1] = "too little " .. s.target .. " (" .. math.floor(have + 0.5) .. " of " .. math.ceil(s.rate) .. " a minute, I carry the rest)"
        end
      end
    end
    local changed = M.recipes_changed(goal)
    if changed then table.insert(short, 1, changed) end
    local held = machine_off.held(goal)
    if held then table.insert(short, 1, held) end
    local chests = M.output_chests(rec.entity, goal)
    local full = #chests > 0
    for _, c in ipairs(chests) do full = full and c.get_inventory(defines.inventory.chest).is_full() end
    if full then short = {"its output chests are full"} end
    return short
  end

  -- Why a goal whose machines all stand doesn't give its rate, in words: what `t` (its VERIFY task) found wrong, and what the base makes too
  -- little of without the engineer's hands (what is carried counts as short here, however little it is).
  function M.slow_text(rec, goal, t)
    local short = M.lacks(rec, goal, t)
    return "The " .. goal.item .. " goal (" .. goal.id .. ") gives " .. M.per_second(t.measured) .. "/s of " .. (goal.asked_per_second or M.per_second(goal.rate)) ..
      "/s: " .. (#short > 0 and table.concat(short, "; ") or "its machines wait for their ingredients")
  end

  -- What `goal` is short of from the base: {{item, need, have (a minute), ore (the mined prototype), per_item}} in task order.
  -- Nothing while the ore for all its plates is no more than the engineer keeps up by hand. The goals before it
  -- have counted on theirs first.
  function M.supply_short(rec, goal)
    if not M.takes_supply(goal) then return {} end
    local claimed = claimed_before(rec, goal)
    local plates, load = plates_of(goal), 0
    for _, p in ipairs(plates) do
      local budget = lines.hand_budget(rec.entity.force, p.ore.name)
      load = load + (budget and p.t.rate * p.per_item / budget or 0)
    end
    if load <= 1 then return {} end
    local made, out = M.hands_off(rec), {}
    for _, p in ipairs(plates) do
      local t = p.t
      local have = math.max(0, (made[t.target] or 0) - (claimed[t.target] or 0))
      if have < t.rate * VERIFY_SHARE and t.rate - have >= by_hand_below(rec.entity.force, p.ore, p.per_item) then
        out[#out + 1] = {item = t.target, need = t.rate, have = have, ore = p.ore, per_item = p.per_item}
      end
    end
    return out
  end

  -- How many burner drills on `fuel` spare what the goals' burner lines take of it: 0 while that is little enough to mine by
  -- hand. (Lines still to be built count: the drills go up before what they feed.)
  function M.fuel_drills(rec, fuel)
    local res = plan.resource_for(fuel)
    if not res then return 0 end
    local demand = 0
    for _, g in ipairs(M.here(rec)) do
      if g.line and (g.status == "ACTIVE" or g.status == "COMPLETE") then
        demand = demand + lines.burn(g.line, fuel)
      end
    end
    if demand < by_hand_below(rec.entity.force, res, 1) then return 0 end
    local net
    for _, d in ipairs(reach.drills(res.resource_category)) do
      local proto = prototypes.entity[d.entity]
      if proto.burner_prototype and proto.mining_speed > 0 then
        local n = rates.drill(proto, res, fuel, rec.entity.force.mining_drill_productivity_bonus) * 60 - lines.burn_rate(proto, fuel)
        if n > 0 and (not net or n < net) then net = n end
      end
    end
    return net and math.ceil(demand / net) or 0
  end

  -- The output chests of the built supply goals giving `item` (nil: any): what they hold is there to be carried on. The
  -- second answer: whether one of their machines works or holds some, so more is coming.
  function M.supply_chests(rec, item)
    local e = rec.entity
    local out, coming = {}, false
    for _, g in ipairs(M.here(rec)) do
      local b = g.block
      if M.is_supply(g) and (not item or g.item == item)
          and (g.status == "ACTIVE" or g.status == "COMPLETE") and ((b and b.placed) or g.outpost) then
        for _, chest in ipairs(M.output_chests(e, g)) do
          if not base_supply.barred(rec, chest) then out[#out + 1] = chest end
          coming = coming or chest.get_item_count(g.item) > 0
        end
        for _, m in ipairs(b and not coming and M.cells_of(rec, g.recipe, g) or {}) do
          if m.status == defines.entity_status.working then coming = true end
        end
      end
    end
    return out, coming
  end
end

return P
