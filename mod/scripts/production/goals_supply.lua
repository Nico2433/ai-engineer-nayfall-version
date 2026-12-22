-- What a goal can count on being given: how much of an item the base makes without the engineer's hands, shared between the
-- running goals. Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).
-- (Acting on a shortage is supply_goals.lua's.)

local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local smelter = require("scripts.core.smelter")
local built = require("scripts.core.built")
local plan = require("scripts.knowledge.plan")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local base_supply = require("scripts.production.base_supply")
local lines = require("scripts.production.lines")

local P = {}

local SCAN_TICKS = 600
local TYPES = {"mining-drill", "inserter", "furnace", "assembling-machine"}
local BELTS = {["transport-belt"] = true, ["underground-belt"] = true, splitter = true, loader = true, ["loader-1x1"] = true,
  ["linked-belt"] = true}

function P.init(M, shared)
  local ledger = shared.ledger
  local VERIFY_SHARE = shared.VERIFY_SHARE

  -- Whether `g` is a goal added to feed others.
  function M.is_supply(g) return g.add_tag ~= nil and g.add_tag:find("^supply") ~= nil end

  -- Whether `g` is given what the base supplies (the engineer or the bus carries it to its machines): a line or an
  -- outpost makes its own, and a supply goal asks for none.
  function M.takes_supply(g)
    return g.kind == "automate" and not (g.line or g.outpost or g.farm or g.recycle or g.products or M.is_supply(g))
  end

  -- The mined thing `item` comes from and how much of it one item takes: itself, or the ore it is smelted from. Nil when no
  -- drill and furnace give it (wood is cut or farmed): it stays the engineer's to fetch.
  local function mined_from(item)
    local res = plan.resource_for(item)
    if res then return res, 1 end
    for _, name in ipairs(sources.smelted_by(item)) do
      local r = prototypes.recipe[name]
      if r and #r.ingredients == 1 then
        local ore = plan.resource_for(r.ingredients[1].name)
        local made = plan.makes(r, item)
        if ore and made > 0 then return ore, r.ingredients[1].amount / made end
      end
    end
  end

  M.mined_from = mined_from

  -- Under half of what one basic drill gives (its slowest, a minute) a player wouldn't build for it: fetched by hand.
  local function by_hand_below(res, per_item)
    local slowest
    for _, d in ipairs(reach.drills(res.resource_category)) do
      local speed = prototypes.entity[d.entity].mining_speed
      if speed and speed > 0 and (not slowest or speed < slowest) then slowest = speed end
    end
    if not slowest then return math.huge end
    return 0.5 * slowest / res.mineable_properties.mining_time * 60 / per_item
  end

  local function candidates(rec)
    local e = rec.entity
    if base_supply.on() then return e.surface.find_entities_filtered{force = e.force, type = TYPES} end
    local out = {}
    for _, t in ipairs(TYPES) do
      for _, x in pairs(built.of(rec, t)) do
        if x.valid and x.surface == e.surface then out[#out + 1] = x end
      end
    end
    return out
  end

  local function crafting(m)
    return m.type == "furnace" or m.type == "assembling-machine"
  end

  local function recipe_of(m)
    local r = m.get_recipe()
    if r then return r.prototype end
    local previous = m.type == "furnace" and m.previous_recipe
    local name = previous and previous.name
    if name and type(name) ~= "string" then name = name.name end
    return name and prototypes.recipe[name]
  end

  -- What drills and machines give a minute with nothing carried by hand (fuel apart), by item; `skip`: machines counted
  -- with their goal instead.
  local function scan(rec, skip)
    local made, drilled, feeds, filled, machines = {}, {}, {}, {}, {}
    local bonus = 1 + rec.entity.force.mining_drill_productivity_bonus
    local function add(t, k, n) t[k] = (t[k] or 0) + n end
    for _, x in ipairs(candidates(rec)) do
      if x.type == "inserter" then
        local from, to = x.pickup_target, x.drop_target
        if from and to and to.unit_number then
          if to.type == "container" then filled[to.unit_number] = true end
          feeds[#feeds + 1] = {from = from, to = to.unit_number}
        end
      elseif x.type == "mining-drill" then
        local target = x.mining_target
        if target and target.valid then
          local to = util.drill_target(x)
          local props = target.prototype.mineable_properties
          for _, p in ipairs(props.products or {}) do
            if p.type == "item" then
              local n = x.prototype.mining_speed / props.mining_time * 60 * bonus * sources.amount(p)
              if to and crafting(to) then add(drilled, to.unit_number, n)
              elseif to or x.surface.count_entities_filtered{position = x.drop_position, radius = 0.3,
                  type = {"transport-belt", "underground-belt", "splitter"}, limit = 1} > 0 then
                add(made, p.name, n)
              end
              if to and to.type == "container" then filled[to.unit_number] = true end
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
      if from.valid and (BELTS[from.type] or crafting(from) or (from.unit_number and filled[from.unit_number])) then fed[f.to] = true end
    end
    for _, m in ipairs(machines) do
      local unit = m.unit_number
      local recipe = (fed[unit] or drilled[unit]) and not skip[unit] and recipe_of(m)
      if recipe then
        local crafts = m.crafting_speed / recipe.energy * 60
        if drilled[unit] and not fed[unit] then crafts = math.min(crafts, drilled[unit] / recipe.ingredients[1].amount) end
        for _, p in ipairs(recipe.products) do
          if p.type == "item" then add(made, p.name, crafts * plan.makes(recipe, p.name)) end
        end
      end
    end
    return made
  end

  -- The output chests of `g`'s built line or outpost that stand.
  local function chests_of(rec, g)
    local e, b, spots, out = rec.entity, g.block, {g.outpost and g.outpost.chest}, {}
    for _, o in ipairs(b and b.outputs or {}) do if o.chest then spots[#spots + 1] = o.chest end end
    for _, u in ipairs(b and b.direct and b.direct.units or {}) do spots[#spots + 1] = u.chest end
    for _, i in ipairs(sorted.keys(spots)) do
      local chest = e.surface.find_entities_filtered{type = "container", position = spots[i], radius = 0.5, force = e.force}[1]
      if chest then out[#out + 1] = chest end
    end
    return out
  end

  -- What a built line gives a minute: as measured, or as planned while unmeasured and while a minute's worth waits in its
  -- chests (it stands still because nothing takes it, which is no shortage).
  local function line_rate(rec, g)
    local last, waiting = g.tasks[#g.tasks], 0
    for _, chest in ipairs(chests_of(rec, g)) do waiting = waiting + chest.get_item_count(g.item) end
    local measured = waiting < g.rate and last.kind == "VERIFY" and last.measured
    return measured or g.rate
  end

  -- How much of each item is made a minute without the engineer's hands: what its machines give (by capacity), and its own
  -- built lines by what they were measured to give (planned, until then). Looked at every SCAN_TICKS.
  function M.hands_off(rec)
    storage.hands_off = storage.hands_off or {}
    local surface = rec.entity.surface.name
    local c = storage.hands_off[rec.id]
    if c and c.surface == surface and game.tick - c.tick < SCAN_TICKS then return c.made end
    local skip, lines = {}, {}
    for _, g in ipairs(ledger(rec.id).list) do
      if g.line and g.block and g.block.placed and g.surface == surface and (g.status == "ACTIVE" or g.status == "COMPLETE") then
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
      if t.kind == "SUPPLY" and not t.fluid then
        local res, per_item = mined_from(t.target)
        -- (Smelted: nothing digs the item itself. A resource's name needn't be its product's.)
        if res and not plan.resource_for(t.target) then out[#out + 1] = {t = t, ore = res, per_item = per_item} end
      end
    end
    return out
  end

  -- What `goal` is short of from the base: {{item, need, have (a minute), ore (the mined prototype), per_item}} in task order.
  -- Nothing while the ore for all its plates is no more than the engineer keeps up by hand. The goals before it (by number)
  -- have counted on theirs first.
  function M.supply_short(rec, goal)
    if not M.takes_supply(goal) then return {} end
    local claimed = {}
    for _, g in ipairs(ledger(rec.id).list) do
      if g == goal then break end
      if M.takes_supply(g) and g.surface == goal.surface and (g.status == "ACTIVE" or (g.status == "COMPLETE" and g.block)) then
        for _, t in ipairs(g.tasks) do
          if t.kind == "SUPPLY" and not t.fluid then claimed[t.target] = (claimed[t.target] or 0) + t.rate end
        end
      end
    end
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
      if have < t.rate * VERIFY_SHARE and t.rate - have >= by_hand_below(p.ore, p.per_item) then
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
    for _, g in ipairs(ledger(rec.id).list) do
      if g.line and g.surface == rec.entity.surface.name and (g.status == "ACTIVE" or g.status == "COMPLETE") then
        demand = demand + lines.burn(g.line, fuel)
      end
    end
    if demand < by_hand_below(res, 1) then return 0 end
    local net
    for _, d in ipairs(reach.drills(res.resource_category)) do
      local proto = prototypes.entity[d.entity]
      if proto.burner_prototype and proto.mining_speed > 0 then
        local n = proto.mining_speed / res.mineable_properties.mining_time * 60 * sources.yield(res.name, fuel) - lines.burn_rate(proto, fuel)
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
    for _, g in ipairs(ledger(rec.id).list) do
      local b = g.block
      if M.is_supply(g) and (not item or g.item == item) and g.surface == e.surface.name
          and (g.status == "ACTIVE" or g.status == "COMPLETE") and ((b and b.placed) or g.outpost) then
        for _, chest in ipairs(chests_of(rec, g)) do
          out[#out + 1] = chest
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
