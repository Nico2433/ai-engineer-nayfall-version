-- Feeding a goal's machines by hand, and what the engineer holds for them.
-- Part of cells (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local labs = require("scripts.core.labs")
local handcraft = require("scripts.core.handcraft")
local parts = require("scripts.knowledge.parts")
local goals = require("scripts.production.goals")
local smelter = require("scripts.core.smelter")
local crafts_queue = require("scripts.crew.crafts")
local bus = require("scripts.production.bus")
local by_type = require("scripts.core.built")
local mall_stock = require("scripts.production.mall_stock")
local base_supply = require("scripts.job.base_supply")
local supply = require("scripts.job.supply")

local P = {}

function P.init(M, shared)
  local FEED_CRAFTS = shared.FEED_CRAFTS
  local FIRST_CRAFTS = shared.FIRST_CRAFTS
  local LOW_CRAFTS = shared.LOW_CRAFTS
  local STARVED = shared.STARVED
  local input_count = shared.input_count
  local input_inventory = shared.input_inventory
  local kit = shared.kit
  local links = shared.links
  local off = shared.off

  local function output_count(m, item)
    local inv = m.get_output_inventory()
    return inv and inv.get_item_count(item) or 0
  end

  local FLOOR_TICKS = 10 * 60 * 60 -- (of the labs' use: the least stock of a pack worth keeping)

  -- Whether the engineer holds enough of the science pack `item`: what the research under way and the next one need of it,
  -- and at least what its labs use in ten minutes.
  local function enough_packs(rec, item)
    local e = rec.entity
    local force = e.force
    -- (A pack is what one of the engineer's labs takes: the item's own type doesn't say.)
    local unit = force.current_research and force.current_research.research_unit_energy or 30 * 60
    local floor, drain = 0, 1
    local speed = 1 + force.laboratory_speed_modifier
    for _, lab in pairs(by_type.of(rec, "lab")) do
      if lab.valid then
        for _, input in ipairs(lab.prototype.lab_inputs) do
          if input == item then
            drain = labs.drain(lab.prototype)
            floor = floor + lab.prototype.get_researching_speed() * speed * drain * FLOOR_TICKS / unit
          end
        end
      end
    end
    if floor == 0 then return false end
    local stock = M.stock(rec, item)
    local need, next_two = 0, {force.current_research, force.research_queue[2]}
    for i = 1, 2 do
      local t = next_two[i]
      for _, x in ipairs(t and t.research_unit_ingredients or {}) do
        if x.name == item then
          need = need + labs.packs(force, t.research_unit_count * (i == 1 and 1 - force.research_progress or 1), x.amount, drain)
        end
      end
    end
    return stock >= math.max(need, math.ceil(floor))
  end

  -- Whether `goal` isn't worth hand feeding now: the autopilot's own, already running, its packs stocked. One asked for runs as asked;
  -- one still measured is fed for that, until it was slow for long.
  function M.has_enough(rec, goal)
    return goal.origin == "AUTONOMOUS" and (goal.status == "COMPLETE" or goals.slow(goal)) and enough_packs(rec, goal.item)
  end

  -- Keeps the goal's cells fed: what one cell makes is taken from it and put into the next, and plates,
  -- coal, stone and wood come from the base (gathered like everything else keep-busy needs). Burner
  -- furnaces are fueled by maintenance, like the base's.
  local function feed(rec, w, goal, h)
    local e = rec.entity
    local b = goal.block
    -- A line's drills feed its furnaces (by belt too), a fluid line's pump its machine: nothing to carry.
    if not b or b.direct or b.fluid or b.belt then return nil end
    if M.has_enough(rec, goal) then
      return nil, {code = "feed_stocked", item = goal.item}
    end
    local mall = goal.item == "mall"
    -- (What is still to go up of a half-built goal isn't its machines': fed to them, the build would wait for parts it already had.)
    local keep = not b.placed and goals.parts_left(rec, goal) or {}
    local way = crafts_queue.on_the_way(rec)
    local function free(item) return math.max(0, crafts_queue.free(rec, item, nil, way) - (keep[item] or 0)) end
    local machines, makes = {}, {}
    -- (Whether the goal's own product has come out of any of its machines yet: goal.item, or one of the
    -- mall's product recipes.)
    local made_any, finals = false, {}
    for _, r in ipairs(goal.products or {}) do finals[r] = true end
    for i in ipairs(b.cells) do
      local m = util.standing_type(e.surface, e.force, {"assembling-machine", "furnace"}, goals.machine_pos(b, i))
      local r = m and (m.type == "furnace" and prototypes.recipe[b.recipes[i]] or (m.get_recipe() and m.get_recipe().prototype))
      if r and not goals.other_recipe(b, i, m) then
        local product = handcraft.product(r)
        machines[#machines + 1] = {entity = m, recipe = r, cell = i, product = product}
        if product then makes[product] = makes[product] or {}; table.insert(makes[product], m) end
        if m.products_finished > 0 and not made_any then
          made_any = finals[r.name] or false
          for _, p in ipairs(r.products) do
            if p.name == goal.item then made_any = true end
          end
        end
      end
    end
    -- How many more crafts the mall's machine for a building is fed for: up to what is kept (mall_stock), counting what
    -- its chests, the machine and the engineer hold.
    local function room(c)
      local item = mall and finals[c.recipe.name] and handcraft.product(c.recipe)
      if not item then return math.huge end
      local held = crafts_queue.free(rec, item, nil, way) + output_count(c.entity, item)
      for _, chest in ipairs(goals.output_chests(e, goal)) do held = held + chest.get_item_count(item) end
      return math.max(0, math.ceil((mall_stock.keep(rec, item) - held) / handcraft.makes(c.recipe, item)))
    end
    -- What each machine is short of. An input slot holds one stack (10 coal a grenade is 5 crafts a stack),
    -- so a machine is filled to that at most, and topped up once it's half empty.
    local short, order, need, first = {}, {}, {}, {}
    -- (Items some machine needs that aren't only parts belt starters: those may be gathered.)
    local gatherable = {}
    -- What comes by inserter from the cell next to it: not carried by hand while that inserter is there.
    local linked, belted = {}, {}
    -- (The cells an inserter passes on from: what another maker of the same item holds goes across by hand only.)
    local passes = {}
    for _, link in ipairs(links(b)) do
      if parts.stands_at(e.surface, e.force, kit(b).inserter, link.position) then
        linked[link.to .. ":" .. link.item], passes[link.from] = true, true
      end
    end
    for _, i in ipairs(b.parts and b.span and b.parts.producers or {}) do passes[i] = true end
    -- (And what comes down the parts belt, once the inserter off it is there.)
    for _, j in ipairs(b.parts and b.span and b.parts.consumers or {}) do
      local c = b.cells[j]
      if parts.stands_at(e.surface, e.force, kit(b).inserter, off(b, c, 2, -1)) then
        linked[j .. ":" .. b.parts.item] = true
        belted[j .. ":" .. b.parts.item] = true
      end
    end
    -- (No plates while another goal saves them up to build with: see build.)
    local saving = h.state(rec).saving_plates
    saving = saving and saving.goal ~= goal.id and game.tick < saving.till
    -- Since when each machine has stood short of an ingredient without finishing a craft (math.huge while it
    -- isn't): {tick, finished}, kept only for the machines seen now (a busy one caught between crafts has
    -- finished more since).
    local was, starved = goal.starved or {}, {}
    local function starved_since(m)
      if m.status ~= defines.entity_status.item_ingredient_shortage or m.is_crafting() then return math.huge end
      local s = was[m.unit_number]
      if type(s) ~= "table" or s.finished ~= m.products_finished then s = {tick = game.tick, finished = m.products_finished} end
      starved[m.unit_number] = s
      return s.tick
    end
    -- (Machines given an input from stock, and their other hand-fed inputs to top up on the same trip.)
    local stocked, topup = {}, {}
    -- (Hand-fed items a machine has stood without for a while, though another cell makes them.)
    local waited = {}
    -- What the goal's cells use of `item` for FEED_CRAFTS crafts each, and whether the engineer carries that much already: then a cell making it
    -- (a brick furnace) isn't refilled with its raw input (stone is not mined for bricks held), and the cells using it are given it by hand.
    local ample_cache = {}
    local function ample(item)
      if ample_cache[item] == nil then
        local need_here = 0
        for _, c2 in ipairs(machines) do
          for _, i in ipairs(c2.recipe.ingredients) do
            if i.name == item then need_here = need_here + i.amount * FEED_CRAFTS end
          end
        end
        ample_cache[item] = need_here > 0 and free(item) >= need_here
      end
      return ample_cache[item]
    end
    -- What the makers of `item` that pass it on to no one hold, less what is promised below (of two brick furnaces one feeds the wall
    -- assembler). Read once an item.
    local spare = {}
    local function left_over(item)
      if not spare[item] then
        local n = 0
        for _, c2 in ipairs(machines) do
          if c2.product == item and not passes[c2.cell] then n = n + output_count(c2.entity, item) end
        end
        spare[item] = n
      end
      return spare[item]
    end
    for _, c in ipairs(machines) do
      local m = c.entity
      local st, since = m.status, starved_since(m)
      local product = handcraft.product(c.recipe)
      local stocked_up = product and smelter.is(m) and ample(product)
      local crafts = math.min(FEED_CRAFTS, room(c))
      for _, i in ipairs(c.recipe.ingredients) do
        -- On the bus, plates come to assemblers by belt.
        local by_belt = (b.bus and not smelter.is(m) and bus.PLATES[i.name]) or linked[c.cell .. ":" .. i.name]
          or (saving and bus.PLATES[i.name])
        local have = input_count(m, i.name)
        local full = math.min(i.amount * crafts,
          prototypes.item[i.name].stack_size * (m.type == "furnace" and #input_inventory(m) or 1))
        -- (Not topped up while it can't use it: its output full, or stopped for something else with this
        -- input still enough for two crafts.)
        local idle = st == defines.entity_status.full_output or (have >= i.amount * 2 and st ~= defines.entity_status.working
          and st ~= defines.entity_status.low_power) or stocked_up
        if not by_belt and have < full and st ~= defines.entity_status.full_output and not stocked_up then
          topup[#topup + 1] = {machine = m, item = i.name, want = full - have, idle = idle}
        end
        if idle then
          -- (nothing to bring)
        elseif not by_belt and have < math.min(i.amount * LOW_CRAFTS, full / 2) then
          local want = full - have
          if want > 0 then
            short[#short + 1] = {machine = m, item = i.name, want = want}
            if not need[i.name] then need[i.name] = 0; order[#order + 1] = i.name end
            need[i.name] = need[i.name] + want
            first[i.name] = (first[i.name] or 0) + math.min(want, i.amount * FIRST_CRAFTS)
            gatherable[i.name] = true
            if have < i.amount and since <= game.tick - STARVED then waited[i.name] = true end
          end
        elseif not mall and linked[c.cell .. ":" .. i.name] and crafts > 0 and have < math.min(i.amount * LOW_CRAFTS, full / 2)
          and left_over(i.name) >= math.min(i.amount * LOW_CRAFTS, full / 2) then
          -- The inserter's maker is too few: what another holds is carried to the machine too, a batch at least and no more than it holds.
          local want = math.min(full - have, spare[i.name])
          spare[i.name] = spare[i.name] - want
          short[#short + 1] = {machine = m, item = i.name, want = want}
          if not need[i.name] then need[i.name] = 0; order[#order + 1] = i.name end
          need[i.name] = need[i.name] + want
          stocked[m.unit_number] = true
        elseif linked[c.cell .. ":" .. i.name] and not m.is_crafting() and have < i.amount and crafts > 0
          and (belted[c.cell .. ":" .. i.name] and m.products_finished == 0 or since <= game.tick - STARVED or ample(i.name)) then
          -- A machine fed by inserter from other cells that hasn't made anything yet (off the parts belt: the
          -- parts can all be taken upstream), or has waited a while for this input: one craft's worth from
          -- what the engineer has, this goal's machines made or a chest holds (not an owner's goal's output),
          -- never gathered; then the inserter's.
          local want = i.amount - have
          short[#short + 1] = {machine = m, item = i.name, want = want, top = full - have}
          if not need[i.name] then need[i.name] = 0; order[#order + 1] = i.name end
          need[i.name] = need[i.name] + want
          stocked[m.unit_number] = true
        end
      end
    end
    goal.starved = starved
    if #short == 0 then return nil end
    -- What another cell should pass on (by inserter, or carried from its output) and whose maker has finished nothing
    -- for as long as any wait is believed: got like anything else, or one starved maker stops this cell for good.
    local stalled = {}
    for _, item in ipairs(order) do
      if makes[item] or not gatherable[item] then
        -- (A maker at work, or holding some, isn't starved: a full one finishes nothing either.)
        local done, live = 0, false
        for _, m in ipairs(makes[item] or {}) do
          done = done + m.products_finished
          live = live or m.status == defines.entity_status.working or m.status == defines.entity_status.low_power or output_count(m, item) > 0
        end
        if not h.still_coming(rec, "cell:" .. goal.id .. ":" .. item, done) and not live then stalled[item] = true end
      end
    end
    -- (A trip's worth of it then, not the one craft the inserter was to bring.)
    for _, sh in ipairs(short) do
      if stalled[sh.item] and sh.top then need[sh.item], sh.want = need[sh.item] + sh.top - sh.want, sh.top end
    end
    -- The output chests of the owner's other goals (not the mall's): never emptied for an input from stock.
    local owners
    local function owners_output(chest)
      if not owners then
        owners = {}
        for _, g in ipairs(goals.here(rec)) do
          local gb = g.block
          if g ~= goal and g.origin == "PLAYER" and g.item ~= "mall" and gb then
            for _, found in ipairs(goals.output_chests(e, g)) do owners[found.unit_number] = true end
          end
        end
      end
      -- (A belt line's fuel chest, whatever goal it's for: the line's only.)
      return owners[chest.unit_number] or goals.fuel_chest(chest)
    end
    -- Take what other cells made first.
    local takes, available, gather, stopped = {}, {}, {}, {}
    local chest_has -- (one for the pass: what a chest feeds is looked up once)
    for _, item in ipairs(order) do
      available[item] = free(item) -- (what a build or a request set aside isn't the machines')
      -- (Only for one craft from stock: no owner's goal's output, and no more of a machine's than that.)
      local from_stock = not gatherable[item]
      if makes[item] then
        for _, m in ipairs(makes[item]) do
          local n = output_count(m, item)
          -- (A machine with its output full makes no more until it's taken: whatever is there is worth taking.)
          if n > 0 and m.status == defines.entity_status.full_output then stopped[item] = true end
          if n > 0 and available[item] < need[item] then
            if from_stock then
              n = math.min(n, need[item] - available[item])
              takes[#takes + 1] = h.take(m, item, n)
            else
              takes[#takes + 1] = h.take(m, nil, nil)
            end
            available[item] = available[item] + n
          end
        end
        -- Its maker here may pass all it makes on by inserter: then another goal's chest of it (the circuits
        -- goal's, for the mall's inserters).
        -- (How much each gives is supply's row `feed`: nothing an order had put there, nor what a chest keeps for what it feeds.)
        -- (A chest whose arm feeds one of this goal's own machines keeps its half from the goal too: the arm feeds it anyway.)
        for _, chest in ipairs(available[item] < need[item] and M.holding(rec, item) or {}) do
          if available[item] < need[item] and not (from_stock and owners_output(chest)) then
            chest_has = chest_has or supply.chest_has(rec, "feed")
            local n = math.min(chest_has(chest, item), need[item] - available[item])
            if n > 0 then
              takes[#takes + 1] = h.take(chest, item, n)
              available[item] = available[item] + n
            end
          end
        end
      end
      if available[item] < need[item] and (stalled[item] or gatherable[item] and not makes[item]) then
        gather[#gather + 1] = {item, need[item]}
      end
    end
    -- What the takes plan on may be gone on arrival (an inserter drains these machines too): a take that
    -- finds nothing is passed over, and the insert after it makes what it lacks from what's held.
    for _, t in ipairs(takes) do t.step.optional = true end
    -- An input from stock that nothing holds (every one on the parts belt taken upstream) is crafted when
    -- what's carried is enough for it: waiting for the inserter could take as long as the cells upstream
    -- take to fill their chests. Never gathered. So is what a machine has stood waiting for while its maker here holds only a few at a time
    -- (a gear machine stops at three): as much as what's carried gives.
    local crafting
    -- A part the mall's maker of it holds too little of (a cable machine stops with eight) is made up by hand first, so
    -- that one trip brings the lot, not eight at a time: only one made straight from what's carried (cable, gears),
    -- which is quick. Meanwhile none of it is carried.
    for _, item in ipairs(order) do
      if mall and makes[item] and available[item] < need[item] and not crafts_queue.busy(rec) then
        local raw, crafts = h.plan_crafts(e, {{item, need[item] - available[item] + e.get_item_count(item)}})
        if not next(raw) and #crafts == 1 then
          h.craft(rec, crafts[1][1], crafts[1][2])
        end
      end
    end
    local held = {}
    for _, item in ipairs(order) do held[item] = free(item) end
    for _, item in ipairs(order) do
      -- (A stalled one is left to the gathering below, after the machines have had what is carried: crafted here it would
      -- take the plates its own maker waits for, over and over.)
      local by_hand = makes[item] and waited[item] and not saving
      if (by_hand or not gatherable[item]) and not stalled[item] and available[item] < need[item] and not crafts_queue.busy(rec) then
        local n = math.ceil(need[item] - available[item])
        local raw, crafts = h.plan_crafts(e, {{item, n + e.get_item_count(item)}})
        while by_hand and next(raw) and n > 1 do
          n = math.floor(n / 2)
          raw, crafts = h.plan_crafts(e, {{item, n + e.get_item_count(item)}})
        end
        if not next(raw) then
          for _, c in ipairs(crafts) do h.craft(rec, c[1], c[2]); crafting = true end
        end
      end
    end
    -- (A craft takes its ingredients from the pack at once: what was counted for the machines may have gone into it.)
    for _, item in ipairs(order) do
      available[item] = available[item] - math.max(0, held[item] - free(item))
    end
    local inserts, served, given, short_of = {}, {}, {}, {}
    for _, sh in ipairs(short) do
      short_of[sh.machine.unit_number .. ":" .. sh.item] = true
      local waits = mall and makes[sh.item] and crafts_queue.pending(rec, sh.item) and available[sh.item] < need[sh.item]
      crafting = crafting or waits and #gather == 0
      local n = waits and 0 or math.min(sh.want, available[sh.item])
      -- Worth a trip: a fair share of what it wants, or all that's left.
      if n > 0 and (n >= math.min(sh.want, 5) or not makes[sh.item] or stopped[sh.item]) then
        inserts[#inserts + 1] = h.insert(sh.machine, sh.item, n)
        available[sh.item] = available[sh.item] - n
        if mall or stocked[sh.machine.unit_number] then given[sh.machine.unit_number] = true end
        if mall then served[#served + 1] = sh.machine.position end
      end
    end
    -- (A machine given an input from stock gets its other hand-fed inputs topped up on the same trip, from what
    -- the engineer has left. The mall's trip does that for every machine it brings something, and tops up every
    -- working one it passes within reach.)
    local function passed(m)
      for _, p in ipairs(served) do
        if math.abs(m.position.x - p.x) + math.abs(m.position.y - p.y) <= e.reach_distance then return true end
      end
    end
    for _, t in ipairs(topup) do
      if not short_of[t.machine.unit_number .. ":" .. t.item] and not (mall and makes[t.item] and crafts_queue.pending(rec, t.item))
          and (given[t.machine.unit_number] and (mall or not t.idle) or not t.idle and passed(t.machine)) then
        available[t.item] = available[t.item] or free(t.item)
        local k = math.min(t.want, available[t.item])
        if k > 0 then
          inserts[#inserts + 1] = h.insert(t.machine, t.item, k)
          available[t.item] = available[t.item] - k
        end
      end
    end
    if #inserts == 0 then
      if crafting then return nil, {code = "feed_crafting", item = goal.item} end
      -- (Only inputs from stock, and none to hand: the inserters bring them.)
      if next(gatherable) == nil and next(stalled) == nil then
        return nil, {code = "feed_waiting", items = order, item = goal.item}
      end
      -- Nothing on hand to bring: gather the base's materials, or wait for the cells upstream.
      if #gather > 0 then
        -- A trip's worth at a time: gathering waits until all of it is ready in the furnaces. Before the
        -- goal's machines have made anything, only a few crafts' worth, so the first output comes early. What lies
        -- ready in the chests and the base's production is brought for the whole need at once.
        local ready = h.to_hand(rec)
        for _, x in ipairs(gather) do
          -- (On top of what is carried but set aside: get_items counts that as held.)
          x[2] = math.max(math.min(x[2], made_any and 50 or first[x[1]] or 50), math.min(x[2], ready(x[1], false, x[2]))) + e.get_item_count(x[1]) - free(x[1])
        end
        local action, waiting, busy = h.get_items(rec, w, gather, goal.item .. " machines", {counted = goal.counts_on})
        -- (One round of the sources, not a walk there and back for the three plates each furnace holds.)
        if action and action.kind == "supply" and action.args.all then action.args.count, action.args.trips = action.args.all, nil end
        if busy then return action, waiting end
      end
      return nil, {code = "feed_waiting", items = order, item = goal.item}
    end
    for _, x in ipairs(inserts) do crafts_queue.feeds(rec, goal.item .. " machines", x.step.item, x.step.count) end
    return h.round(rec, inserts, "feeding the " .. goal.item .. " machines", {takes = takes})
  end

  -- The engineer's own and given chests holding `item` (science packs collect in goals' chests).
  function M.holding(rec, item) return base_supply.chests_holding(rec, item) end
  -- How many of `item` there are for its labs: the pack's only what nobody set aside, the rest as a take for a lab would bring it.
  function M.stock(rec, item) return crafts_queue.free(rec, item) + supply.have(rec, "feed")(item) end
  -- Appends to `takes` what brings the pack to `want` of `item`; returns how many there are for the labs then, and whether none
  -- shows only because the base isn't read yet.
  function M.fetch(rec, item, want, takes)
    local n = crafts_queue.free(rec, item)
    if n >= want then return n end
    local _, brought, unread = supply.take_steps(rec, item, want - n, takes, {row = "feed", part = true})
    return n + brought, unread and n + brought == 0
  end

  shared.feed = feed
  M.feed = feed -- (tests)
end

return P
