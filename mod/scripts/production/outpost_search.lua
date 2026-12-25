-- Outpost planning: the patch's resource and seed, the stages that size the drills, the kit and the layout of a candidate, and its power poles.
-- Part of outpost (facade): this file's functions are installed on the facade table by init(M, shared).

local rates = require("scripts.core.rates")
local poles = require("scripts.knowledge.poles")
local handcraft = require("scripts.core.handcraft")
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local locate = require("scripts.core.where")
local frame = require("scripts.core.frame")
local layout = require("scripts.core.layout")
local goals = require("scripts.production.goals")
local reach = require("scripts.knowledge.reach")
local lines = require("scripts.production.lines")
local block_facts = require("scripts.production.block_facts")
local plan = require("scripts.knowledge.plan")
local fluid_line = require("scripts.production.fluid_line")
local imports = require("scripts.knowledge.imports")
local rings = require("scripts.core.rings")
local sources = require("scripts.knowledge.sources")

local mined_out = require("scripts.production.mined_out")
local kits = require("scripts.production.goal_kit")
local P = {}

function P.init(M, shared)
  -- The patch is read in a window this far (tiles) round its seed, in boxes of BOX tiles a call.
  local WINDOW, BOX = 48, 16

  local FLOOD = 200 -- patch tiles flooded a call

  local CORNERS = 600 -- patch tiles tried as a row's corner, nearest the seed first

  local CHEAP, KEEP, FITS = 25, 40, 1 -- candidates ranked a call, kept, and checked in full a call

  local SKIP, MAXLEN = 3, 14 -- drill slots skipped at most in a row, and a row's length in slots

  local MAXN = 16 -- drills in one outpost at most

  local LIFE = 2 * 3600 -- seconds the ore under a drill lasts at least, at its mining rate

  local OUTLET_SHARE = 0.95 -- of an inserter's rate it takes off a belt's end

  local EVAL, VERIFY_TICKS, VERIFY_SHARE = 120, 3600, 0.8

  local FUEL_LOW, FUEL_HIGH = 10, 50

  local MAX_STEPS = 20

  local SEED_RADII = {12, 24, 36, 48, 64, 80, 96, 112, 128, 160, 200}



  local KIT_READ = 3 -- inserter prototypes weighed a call

  local OUTPOST_UNITS = util.SEARCH_UNITS -- of the tick's shared budget (util.take; a unit is about 50 microseconds) one step takes

  local ORDER, PICK = 400, 100 -- patch tiles bucketed a call, distance buckets read a call

  local POLE = "small-electric-pole"

  local ANCHORS = 6 -- network poles kept as places a power line may start from

  -- Tile keys relative to the search's seed (set as every step starts), so they hold on any coordinate (the map reaches
  -- 1,000,000 tiles) and everything in one search is within 1,024 tiles of it.
  local origin = {x = 0, y = 0} -- (the corner key and unkey count tiles from)

  local function key(x, y) return (x - origin.x + 1024) * 4096 + (y - origin.y + 1024) end

  local function unkey(k) return math.floor(k / 4096) - 1024 + origin.x, k % 4096 - 1024 + origin.y end

  local entity_of = layout.entity_of

  local item_for = layout.item_for

  local function rot(x, y, d)
    for _ = 1, d do x, y = -y, x end
    return x, y
  end

  local inserter_toward = layout.inserter_toward

  local overlaps = geometry.overlaps

  -- Items a second one inserter moves off a belt's end.
  local function inserter_rate(name, force)
    return block_facts.inserter_rate(name, force) * OUTLET_SHARE
  end

  -- The resource entity prototype for a name given as an item (iron-ore) or a resource.
  function M.resource_of(name, surface)
    local p = prototypes.entity[name]
    if p and p.type == "resource" then return p end
    -- (Of the resources giving it, the one this planet places first.)
    return plan.resource_for(name, surface and function(n) return imports.placed(surface.map_gen_settings, n) end or nil)
  end

  -- Whether any tile of `name` lies within `r` of `at` (one cheap call).
  local GIVEN = 16

  local function any_within(surface, name, at, r)
    return sources.tiles(surface, name, {position = at, radius = r, limit = 1})[1] ~= nil
  end

  -- One step of the seed search (rings.lua): the seed, or false while looking, or nil when there is none. With `given` only
  -- tiles within GIVEN of the spot count.
  local function seed_step(surface, O, nests)
    return rings.step(surface, O.resource, O.seed_from, O.at and {GIVEN} or SEED_RADII, O, nests)
  end

  -- The hand-built way round a blocker, said only for a resource a drill mines without a fluid into items. It is one drill
  -- and a chest: not an outpost, and nothing fuels, powers or measures it.
  local function by_hand(drill)
    return "; by hand instead: place (item " .. (drill or "a drill that mines it") .. ", on the patch, output = \"chest\"), " ..
      "one drill and chest, not an outpost: you keep it fueled or powered, no rate promised"
  end

  -- Why an outpost takes none of a resource with these products, or nil when it is the one item it handles.
  local function product_blocker(name, products)
    if #products == 0 then return name .. " gives no products to put in an outpost's chest" end
    if #products == 1 and products[1].type == "item" then return nil end
    local names, items = {}, true
    for _, p in ipairs(products) do
      names[#names + 1] = p.name
      if p.type ~= "item" then items = false end
    end
    if not items then
      return name .. " gives " .. (#products ~= 1 and "more than one product, not all items" or "a fluid") .. ", not the one item an ore-only chest takes"
    end
    return name .. " gives more than one product (" .. table.concat(names, ", ") .. "): an outpost's belt, outlet, rate sizing and " ..
      "output check handle one item only, so mixed output isn't supported yet" .. by_hand() .. " (the chest collects the mix)"
  end

  -- Whether mine_patch makes a mine of `item` here: the resource's name, or nil and why not (goal's refusal of an ore).
  function M.way(surface, at, item)
    local res = M.resource_of(item, surface)
    if not res then return nil, "no resource gives " .. item end
    local props = res.mineable_properties
    if props.required_fluid then
      return nil, res.name .. " needs " .. props.required_fluid .. " to mine, which an outpost doesn't bring yet"
    end
    local mixed = product_blocker(res.name, props.products or {})
    if mixed then return nil, mixed end
    local reach_of = SEED_RADII[#SEED_RADII]
    if not any_within(surface, res.name, at, reach_of) then return nil, "no " .. res.name .. " patch within " .. reach_of .. " tiles of home" end
    return res.name
  end

  -- A new outpost goal (the mine_patch tool): `args` {resource, per_second | drills | whole, x, y}. NO_PATCH is
  -- said at once (no tile of the resource where asked); the rest is planned by the engineer's goal work.
  -- Returns the goal and whether it already existed.
  function M.add(rec, args)
    local e = rec.entity
    local surface = e.surface
    local res = M.resource_of(args.resource, surface)
    if not res then util.fail("No ore patch resource called " .. tostring(args.resource) .. "." .. util.did_you_mean(args.resource)) end
    local home = locate.home(rec)
    local at = args.x and {x = args.x, y = args.y} or {x = home.x, y = home.y}
    local mode = args.drills and ("d" .. args.drills) or args.whole and "whole" or string.format("r%.3f", args.rate_s)
    local key_ = "mine:" .. res.name .. ":" .. surface.name .. ":" .. (args.x and (math.floor(args.x) .. "," .. math.floor(args.y)) or "-") .. ":" .. mode
    local beside
    for _, goal in ipairs(goals.list(rec.id)) do
      if goal.key == key_ and goal.status ~= "CANCELLED" and not goal.succeeded then
        -- (A blocked one asked for that has something built goes on with it. Else it is planned again, as is one whose ore
        -- is used up: the world may have changed. One with too few drills left, asked for by a player, stays and another is
        -- planned beside it: mined_out.again.)
        if args.asked and goals.go_on(rec, goal) then return goal, true end
        local again = goal.status == "BLOCKED" or mined_out.again(goal, args.asked)
        if not again then
          goals.asked_again(rec.id, goal)
          return goal, true
        end
        if again == true then goals.cancel(rec.id, goal) else goal.succeeded, beside = true, again end
      end
    end
    local props = res.mineable_properties
    local product = props and props.products and props.products[1]
    -- (The reach tables built here, in the tool's call, not in the first step of the stepped search.)
    reach.drills(res.resource_category)
    local O = {resource = res.name, product = product and product.name or res.name, at = args.x and at or nil, rate_s = args.rate_s,
      drills_asked = args.drills, whole = args.whole or nil, home = {x = home.x, y = home.y}, seed_from = {x = at.x, y = at.y}}
    local goal = {key = key_, beside = beside, kind = "outpost", item = O.product, rate = (args.rate_s or 0) * 60, origin = "PLAYER", root_origin = "PLAYER",
      status = "ACTIVE", created = game.tick, surface = surface.name, made = 0, units = {}, samples = {}, outpost = O,
      trace = {"outpost: mine " .. res.name .. (args.x and (" at (" .. math.floor(args.x) .. "," .. math.floor(args.y) .. ")") or " nearest home") ..
        (args.drills and (", " .. args.drills .. " drills") or args.whole and ", as many drills as one belt takes" or string.format(", %.2f %s/s", args.rate_s, O.product)) ..
        ", into a new chest"}}
    goal.tasks = {
      {kind = "BUILD", target = res.name, item = O.product, rate = goal.rate, count = 1, executor = "outpost"},
      {kind = "VERIFY", target = O.product, rate = goal.rate, outpost = true},
    }
    goals.add_custom(rec, goal)
    -- What an ore-only chest can't take, and NO_PATCH, before anything else: cheap looks (the seed is found by the steps).
    local products = props and props.products or {}
    local mixed = product_blocker(res.name, products)
    if props and props.required_fluid then
      goals.block(rec, goal, "UNSUPPORTED", res.name .. " needs " .. props.required_fluid .. " to mine, which an outpost doesn't bring yet")
    elseif mixed then
      goals.block(rec, goal, "UNSUPPORTED", mixed)
    elseif not any_within(surface, res.name, at, args.x and GIVEN or SEED_RADII[#SEED_RADII]) then
      goals.block(rec, goal, "NO_PATCH", args.x
        and ("no " .. res.name .. " within " .. GIVEN .. " tiles of (" .. math.floor(args.x) .. "," .. math.floor(args.y) .. ")")
        or ("no " .. res.name .. " patch within " .. SEED_RADII[#SEED_RADII] .. " tiles of " .. serpent.line(util.pos(at)) .. " on " .. surface.name))
    end
    return goal, false
  end

  ---------------------------------------------------------------------------
  -- The kit: the drill, power or fuel, the belt and outlet, and how many drills

  -- Block with a code: the step's three results.
  local function no(code, text) return nil, code, text end

  -- The drills that could mine `res` here (by prototype), by kind, best first.
  local function candidates(surface, res)
    local cands = {electric = {}, burner = {}}
    for _, d in ipairs(reach.drills(res.resource_category)) do
      local p = prototypes.entity[d.entity]
      if p and p.vector_to_place_result and (p.tile_width or 0) >= 2 and p.tile_width == p.tile_height
          and (p.mining_speed or 0) > 0 and reach.surface_ok(p, surface) then
        local kind = p.burner_prototype and "burner" or (p.electric_energy_source_prototype and "electric") or nil
        if kind then
          table.insert(cands[kind], {item = d.item, entity = d.entity, speed = p.mining_speed, w = p.tile_width, radius = p.mining_drill_radius})
        end
      end
    end
    for _, list in pairs(cands) do
      table.sort(list, function(a, b)
        if a.speed ~= b.speed then return a.speed > b.speed end
        return a.item < b.item
      end)
    end
    return cands
  end

  -- First call: whether a powered network is near the patch (`O.pre.from`: its nearest pole).
  local function pick_stage(rec, goal, C)
    local O, e = goal.outpost, rec.entity
    local res = prototypes.entity[O.resource]
    if res.mineable_properties.required_fluid then
      return no("NO_POWER_OR_FUEL", O.resource .. " needs " .. res.mineable_properties.required_fluid .. " to mine, which an outpost doesn't bring yet")
    end
    local mixed = product_blocker(O.resource, res.mineable_properties.products or {})
    if mixed then return no("UNSUPPORTED", mixed) end
    local seed = O.seed
    -- (The drills that could mine it, then, a call on, the powered network's poles nearest the patch: each is long alone.)
    if not O.pre_state then
      local cands = candidates(e.surface, res)
      O.pre_net, O.pre_state = #cands.electric > 0 and not O.no_net, 1
      return false
    end
    -- (A few poles: the line to the field is tried from each. cells.network_poles in slices, `anchors_step`.)
    local from = {}
    if O.pre_net then
      from = C.anchors_step(rec, O, "net", {x = seed.x + 0.5, y = seed.y + 0.5}, ANCHORS)
      if not from then return false end
    end
    O.pre_state, O.pre_net = nil, nil
    O.pre = {from = from[1], anchors = from}
    return true
  end

  -- Second call: the drill the engineer can have and what powers or fuels it: electric with a network, else burner with
  -- the world's fuel (whether the engineer can have a drill: it holds one, or its recipe is enabled and makeable).
  local function drill_stage(rec, goal)
    local O, e = goal.outpost, rec.entity
    local surface, force = e.surface, e.force
    local res = prototypes.entity[O.resource]
    local cands = candidates(surface, res)
    local ctx
    local function can_have(d)
      local r = handcraft.enabled_for(force, d.item)
      if e.get_item_count(d.item) > 0 then return true end
      if not (r and r.enabled) then return false end
      ctx = ctx or reach.context(force, surface, O.home)
      return reach.makeable(ctx, d.item)
    end
    local function first(kind)
      for _, d in ipairs(cands[kind]) do if can_have(d) then return d end end
    end
    local mode, fuel, why, drill
    drill = O.pre.from and first("electric")
    if drill then
      mode = "electric"
    else
      drill = first("burner")
      if drill then
        fuel = goals.burner_fuel(prototypes.entity[drill.entity], surface, force, O.home)
        if fuel then mode = "burner" else why = "nothing here fuels a " .. drill.item end
      end
      if not mode then
        return no("NO_POWER_OR_FUEL", (O.route_why and ("the electric drills can't be powered (" .. O.route_why .. ")") or
          ("no powered electric network within 200 tiles of the " .. O.resource .. " patch" .. (#cands.electric > 0 and "" or " (and no electric drill can mine it)"))) .. ", and " ..
          (drill and why or ("no burner drill for " .. O.resource .. " can be made here yet")))
      end
    end
    O.pre = {mode = mode, fuel = fuel, drill = drill, from = O.pre.from, anchors = O.pre.anchors}
    return true
  end

  -- Electric didn't work out (no line reaches the field, no electric inserter): the search starts again with burner drills
  -- (true), or false when it already has.
  local function to_burner(goal, why)
    local O = goal.outpost
    if O.no_net then return false end
    O.no_net, O.route_why = true, why
    goal.trace[#goal.trace + 1] = "electric drills can't be powered (" .. why .. "): trying burner drills fed fuel off a lane"
    O.mode, O.pre, O.search, O.fuel, O.kit, O.poles_from, O.anchors = nil, nil, nil, nil, nil, nil, nil
    O.kit_belt, O.kit_b, O.kit_tmp, O.kit_ins, O.kit_names, O.kit_i, O.kit_ins_best, O.kit_rate, O.kit_step = nil, nil, nil, nil, nil, nil, nil, nil, nil
    return true
  end

  -- Second half: the kit, the belt, the sizes (from what the first half picked).
  local function kit_stage(rec, goal)
    local O, e = goal.outpost, rec.entity
    local surface, force = e.surface, e.force
    local res = prototypes.entity[O.resource]
    local props = res.mineable_properties
    local ctx = reach.context(force, surface, O.home)
    local mode, fuel, drill = O.pre.mode, O.pre.fuel, O.pre.drill
    local dp = prototypes.entity[drill.entity]
    -- The kit: electric drills take an electric inserter (the best here) and poles; burner ones the world's burner
    -- inserter and no poles.
    -- (The world's kit, a call to itself: cold it takes 2 ms.)
    local kitb = O.kit_b
    if not kitb then
      O.kit_step = O.kit_step or {}
      O.kit_b = goals.cell_kit(force, false, ctx, O.kit_step, goals.outside.holdings(rec))
      if O.kit_b then O.kit_step = nil end
      return "more"
    end
    local kit = O.kit_tmp -- (the kit chosen on an earlier call: the belt and the sizes are the next)
    if not kit then
    if mode == "electric" and not O.kit_ins then
      -- (The best electric inserter the engineer can have, KIT_READ inserter prototypes a call (sorted, the same on every
      -- peer); the rest of the kit the call after.)
      if not O.kit_names then
        local names = sorted.keys(prototypes.get_entity_filtered({{filter = "type", type = "inserter"}}))
        O.kit_names, O.kit_i = names, 1
      end
      local ins, rate = O.kit_ins_best, O.kit_rate
      for _ = 1, KIT_READ do
        local name = O.kit_names[O.kit_i]
        if not name then break end
        O.kit_i = O.kit_i + 1
        local ip = prototypes.entity[name]
        local item = ip.items_to_place_this and ip.items_to_place_this[1]
        local pick = ip.inserter_pickup_position
        local far = pick and math.max(math.abs(pick.x or pick[1] or 0), math.abs(pick.y or pick[2] or 0)) > 1.5
        local rr = item and handcraft.enabled_for(force, item.name)
        if item and not far and not ip.burner_prototype and ip.electric_energy_source_prototype and not ip.hidden
            and (e.get_item_count(item.name) > 0 or (rr and rr.enabled and reach.makeable(ctx, item.name))) then
          local v = inserter_rate(name, force)
          if not rate or v > rate or (v == rate and name < ins) then ins, rate = name, v end
        end
      end
      O.kit_ins_best, O.kit_rate = ins, rate
      if O.kit_names[O.kit_i] then return "more" end
      O.kit_names, O.kit_i, O.kit_ins_best, O.kit_rate = nil, nil, nil, nil
      if not ins then
        -- (No electric inserter to be had: the same as no power.)
        if to_burner(goal, "no electric inserter can be made here") then return "again" end
        return no("NO_POWER_OR_FUEL", "no electric inserter can be made here for the outlet, and no burner drills work out either")
      end
      O.kit_ins = ins
      return "more"
    elseif mode == "electric" then
      -- (Sliced as the burner one: what is held is not searched for there, so the searches would all fall to this call.)
      O.kit_step = O.kit_step or {}
      local electric = goals.cell_kit(force, true, ctx, O.kit_step, goals.outside.holdings(rec))
      if not electric then return "more" end
      kit = {inserter = O.kit_ins, chest = kitb.chest, pole = electric.pole}
      O.kit_ins, O.kit_step = nil, nil
    else
      if kitb.pole or not prototypes.entity[kitb.inserter].burner_prototype then
        return no("NO_POWER_OR_FUEL", "no burner inserter can be made here to feed the " .. drill.item .. "s their " .. fuel)
      end
      kit = kitb
    end
    end
    if not O.kit_tmp then O.kit_tmp = kit; return "more" end
    local per = rates.drill(dp, res, O.product, force.mining_drill_productivity_bonus)
    local one = inserter_rate(kit.inserter, force)
    local cap = 2 * one
    local n
    -- (The most drills one outpost takes: the outlet's limit or MAXN, whichever is less. None when one drill alone mines more
    -- than both inserters take: never clamped to one.)
    local most = math.min(MAXN, math.floor(cap / per + 1e-9), O.belt_most or MAXN)
    if most < 1 then
      return no("RATE_LIMIT", "one " .. drill.item .. " mines " .. string.format("%.2f", per) .. " " .. O.product .. "/s, more than the two " .. kit.inserter ..
        "s into one chest take off the belt (" .. string.format("%.2f", cap) .. "/s): no outpost of this drill can be built here yet")
    end
    if O.drills_asked then n = O.drills_asked
    elseif O.whole then n = most
    else n = math.max(1, math.ceil(O.rate_s / per - 1e-9)) end
    if n > most then
      return no("RATE_LIMIT", n .. " " .. drill.item .. "s mine " .. string.format("%.2f", n * per) .. " " .. O.product .. "/s, more than one outpost's chest takes (" ..
        (most < MAXN and ("the two " .. kit.inserter .. "s into it move " .. string.format("%.2f", cap) .. "/s") or (MAXN .. " drills")) ..
        "): ask for at most " .. string.format("%.2f", most * per) .. "/s (" .. most .. " drills)")
    end
    -- (The belt: a call to itself, the first time it asks what can be made it is long.)
    if not O.kit_belt then
      local belt, bwhy, bcode, best = lines.pick_belt(force, ctx, n * per, function(item) return e.get_item_count(item) > 0 end)
      if not belt then
        -- (A whole outpost is held by what the fastest belt carries too: bulk inserters take more than a slow one brings.)
        if best and O.whole and not O.drills_asked and not O.belt_most and best >= per then
          O.belt_most = math.floor(best / per + 1e-9)
          return "more"
        end
        -- (No belt at all keeps the code RATE_LIMIT, one of those the tool's description lists.)
        if bcode == "NO_BELT" then bwhy = "no belt available (a lower rate won't help): " .. bwhy .. by_hand(drill.item) end
        return no("RATE_LIMIT", bwhy)
      end
      O.kit_belt = belt
      return "more"
    end
    local belt = O.kit_belt
    -- Where each side's drills drop (their prototype's vector, turned to the side's direction), in the drill's own
    -- terms: the drop must land on the belt row.
    local w = drill.w
    local vec = dp.vector_to_place_result
    local vx, vy = vec.x or vec[1], vec.y or vec[2]
    local drop = {}
    for side = 1, 2 do
      local rx, ry = rot(vx, vy, side == 1 and 2 or 0)
      local cy = side == 1 and w / 2 or (w + 1 + w / 2)
      if math.floor(cy + ry) ~= w then
        return no("NO_ROOM", "a " .. drill.item .. " doesn't drop onto a belt beside it (its drop point is off the belt row)")
      end
      drop[side] = {rx, ry}
    end
    O.mode, O.fuel, O.kit, O.n, O.per = mode, fuel, kit, n, per
    O.drill = {item = drill.item, entity = drill.entity, w = w, radius = drill.radius}
    O.w, O.drop = w, drop
    O.belt, O.belt_item = belt.entity, belt.item
    O.outlet_n = (n * per > one + 1e-9) and 2 or 1
    O.cap = cap
    O.expect_s = n * per
    O.min_ore = math.ceil(drill.speed / (props.mining_time or 1) * LIFE)
    O.poles_from = mode == "electric" and O.pre.from or nil
    O.anchors = mode == "electric" and O.pre.anchors or nil
    O.pre, O.kit_b, O.kit_belt, O.kit_tmp = nil, nil, nil, nil
    return true
  end

  ---------------------------------------------------------------------------
  -- The layout of a candidate (origin tile c, frame f, drill slots)

  -- The parts of one candidate as {entity, position, direction}, in the order they go up, plus `drills`,
  -- `chest`, `fuel_chests`, the poles' sites to choose among and the layout's core box. Pure geometry: nothing is
  -- read from the map here.
  local function assemble(O, cand)
    local m = frame.all()[cand.f]
    local o = {x = cand.x, y = cand.y}
    local w = O.w
    local function at(lx, ly) return {x = o.x + m[1] * lx + m[2] * ly, y = o.y + m[3] * lx + m[4] * ly} end
    local function dir(d) return frame.dir(m, d) end
    local ins = kits.of(O).inserter
    local L = {parts = {}, taken = {}, drills = {}, fuel_chests = {}, core = nil}
    local function add(entity, p, d) L.parts[#L.parts + 1] = {entity, p, d}; layout.tiles_of(entity, p, d, key, L.taken) end
    local tx0, tx1
    local sides = {}
    for _, s in ipairs(cand.slots) do
      local side = s[2]
      sides[side] = sides[side] or {}
      local cx = w * s[1] + w / 2
      local cy = side == 1 and w / 2 or (w + 1 + w / 2)
      add(O.drill.entity, at(cx, cy), dir(side == 1 and 2 or 0))
      L.drills[#L.drills + 1] = at(cx, cy)
      local t = math.floor(cx + O.drop[side][1])
      tx0, tx1 = math.min(tx0 or t, t), math.max(tx1 or t, t)
      sides[side][#sides[side] + 1] = s[1]
    end
    local bdir = dir(1)
    local last = O.outlet_n == 2 and tx1 + 2 or tx1
    for t = tx0, last do
      local d = bdir
      if O.outlet_n == 2 and t == last then d = dir(2) end
      add(O.belt, at(t + 0.5, w + 0.5), d)
    end
    local chest
    if O.outlet_n == 2 then
      add(O.belt, at(tx1 + 2.5, w + 1.5), dir(2))
      add(O.belt, at(tx1 + 2.5, w + 2.5), bdir)
      add(O.belt, at(tx1 + 3.5, w + 2.5), bdir)
      add(O.belt, at(tx1 + 4.5, w + 2.5), bdir)
      chest = at(tx1 + 4.5, w + 0.5)
      L.outlets = {{at(tx1 + 3.5, w + 0.5), inserter_toward(ins, frame.vec(m, 1, 0))},
        {at(tx1 + 4.5, w + 1.5), inserter_toward(ins, frame.vec(m, 0, -1))}}
    else
      chest = at(tx1 + 2.5, w + 0.5)
      L.outlets = {{at(tx1 + 1.5, w + 0.5), inserter_toward(ins, frame.vec(m, 1, 0))}}
    end
    L.chest = chest
    add(entity_of(kits.of(O).chest), chest, 0)
    -- Burner drills: a fuel lane a side, an inserter a drill, a chest and an inserter at the lane's head.
    if O.mode == "burner" then
      for side = 1, 2 do
       local ks = sides[side]
       if ks then
        table.sort(ks)
        local yi = side == 1 and -0.5 or (2 * w + 1.5)
        local yb = side == 1 and -1.5 or (2 * w + 2.5)
        local toward = side == 1 and inserter_toward(ins, frame.vec(m, 0, 1)) or inserter_toward(ins, frame.vec(m, 0, -1))
        local fx0, fx1 = w * ks[1], w * ks[#ks]
        for t = fx0, fx1 do add(O.belt, at(t + 0.5, yb), dir(1)) end
        for _, k in ipairs(ks) do L.feeds = L.feeds or {}; L.feeds[#L.feeds + 1] = {at(w * k + 0.5, yi), toward} end
        local head = at(fx0 - 1.5, yb)
        L.fuel_chests[#L.fuel_chests + 1] = head
        add(entity_of(kits.of(O).chest), head, 0)
        L.heads = L.heads or {}
        L.heads[#L.heads + 1] = {at(fx0 - 0.5, yb), inserter_toward(ins, frame.vec(m, 1, 0))}
       end
      end
      for _, f in ipairs(L.feeds) do add(ins, f[1], f[2]) end
      for _, hd in ipairs(L.heads) do add(ins, hd[1], hd[2]) end
    end
    for _, o_ in ipairs(L.outlets) do add(ins, o_[1], o_[2]) end
    -- (The core box: what the poles must stay out of, and the pole sites' frame.)
    local x0, y0, x1, y1
    for k in pairs(L.taken) do
      local tx, ty = unkey(k)
      x0, y0, x1, y1 = math.min(x0 or tx, tx), math.min(y0 or ty, ty), math.max(x1 or tx, tx), math.max(y1 or ty, ty)
    end
    L.core = {left_top = {x = x0, y = y0}, right_bottom = {x = x1 + 1, y = y1 + 1}}
    L.at, L.sides, L.tx0, L.tx1 = at, sides, tx0, tx1
    return L
  end

  -- Poles for electric drills: ranked by the drills still uncovered a pole's supply area reaches, then by being in
  -- wire reach of a pole already chosen, then by the shorter wire; sites on the two rows outside each used side (and
  -- round the outlet for its inserters). nil and why when a drill or an inserter can't be covered.
  local function choose_poles(surface, force, O, L, wire, avoid, pole)
    pole = pole or POLE
    local supply = poles.supply_of(pole)
    local w = O.w
    local targets = {} -- boxes to cover: {left, top, right, bottom}
    local half = w / 2
    for _, d in ipairs(L.drills) do targets[#targets + 1] = {d.x - half, d.y - half, d.x + half, d.y + half} end
    for _, o_ in ipairs(L.outlets) do targets[#targets + 1] = {o_[1].x - 0.5, o_[1].y - 0.5, o_[1].x + 0.5, o_[1].y + 0.5, outlet = true} end
    -- Site candidates (map tile centers), nearest-the-row first.
    local sites, seen = {}, {}
    local function site(lx, ly)
      local p = L.at(lx, ly)
      local kx = math.floor(p.x) .. "," .. math.floor(p.y)
      if not seen[kx] and not L.taken[key(math.floor(p.x), math.floor(p.y))] then
        seen[kx] = true
        sites[#sites + 1] = {x = math.floor(p.x) + 0.5, y = math.floor(p.y) + 0.5}
      end
    end
    for side = 1, 2 do
      local ks = L.sides[side]
      for t = ks and (w * ks[1] - 2) or 1, ks and (w * ks[#ks] + w + 1) or 0 do
        for _, row in ipairs(side == 1 and {-1, -2} or {2 * w + 1, 2 * w + 2}) do site(t + 0.5, row + 0.5) end
      end
    end
    -- Around each outlet inserter (any side not taken).
    for _, o_ in ipairs(L.outlets) do
      local c = o_[1]
      for dx = -2, 2 do
        for dy = -2, 2 do
          local px, py = math.floor(c.x) + dx, math.floor(c.y) + dy
          if not L.taken[key(px, py)] and not seen[px .. "," .. py] then
            seen[px .. "," .. py] = true
            sites[#sites + 1] = {x = px + 0.5, y = py + 0.5}
          end
        end
      end
    end
    local function covers(s, t) return poles.supplies(s, supply, geometry.box(t[1], t[2], t[3], t[4])) end
    -- (What each site covers, once: the picks below only count.)
    local live = {}
    for _, s in ipairs(sites) do
      s.cov, s.k = {}, s.x .. "," .. s.y
      for i, t in ipairs(targets) do if covers(s, t) then s.cov[#s.cov + 1] = i end end
      if #s.cov > 0 then live[#live + 1] = s end
    end
    local chosen, bad = {}, {}
    local left = {}
    for i = 1, #targets do left[i] = true end
    local remaining = #targets
    local prev
    -- (The distance of each site to the nearest pole chosen so far is kept as poles are chosen, not made again from every pole for every site
    -- each round; squared distances rank the same as distances, so the choice is the one the ranking always made.)
    for _, s in ipairs(live) do s.near2 = 1e18 end
    local wire2 = wire * wire
    while remaining > 0 do
      local best, bn, bl, bd2
      for _, s in ipairs(live) do
        if not bad[s.k] then
          local n = 0
          for _, i in ipairs(s.cov) do if left[i] then n = n + 1 end end
          if n > 0 then
            local linked = (#chosen == 0 or s.near2 <= wire2) and 1 or 0
            local d2 = 0
            if prev then
              local dx, dy = prev.x - s.x, prev.y - s.y
              d2 = dx * dx + dy * dy
            end
            -- (Ranked: covers more, in wire reach, shorter wire, then by position.)
            local better = false
            if not best then better = true
            elseif n ~= bn then better = n > bn
            elseif linked ~= bl then better = linked > bl
            elseif d2 ~= bd2 then better = d2 < bd2
            elseif s.x ~= best.x then better = s.x < best.x
            elseif s.y ~= best.y then better = s.y < best.y end
            if better then best, bn, bl, bd2 = s, n, linked, d2 end
          end
        end
      end
      if not best then return nil, "a pole can't reach every drill and inserter" end
      local blocked = false
      for _, a in ipairs(avoid) do
        if best.x + 0.5 > a.left_top.x and best.x - 0.5 < a.right_bottom.x and best.y + 0.5 > a.left_top.y and best.y - 0.5 < a.right_bottom.y then blocked = true end
      end
      if blocked or not util.can_place_cold(surface, force, pole, best, 0) or not fluid_line.warm(surface, pole, best, 0) then
        bad[best.k] = true
      else
        chosen[#chosen + 1] = {x = best.x, y = best.y}
        for _, t in ipairs(live) do
          local dx, dy = best.x - t.x, best.y - t.y
          local d2 = dx * dx + dy * dy
          if d2 < t.near2 then t.near2 = d2 end
        end
        prev = best
        for _, i in ipairs(best.cov) do
          if left[i] then left[i] = nil; remaining = remaining - 1 end
        end
      end
    end
    return chosen
  end

  -- The chosen poles and the ones added to them.
  local function together(chosen, extra)
    local out = {}
    for _, p in ipairs(chosen) do out[#out + 1] = p end
    for _, p in ipairs(extra) do out[#out + 1] = p end
    return out
  end

  -- The poles that join the chosen ones into one piece (cells.pole_line between pieces, nearest pair first), and the
  -- boxes a further line keeps out of; or nil and why.
  local function join_poles(e, C, L, chosen, avoid, pole)
    local plain = C.wire_reach(pole)
    local wire = plain - 0.5
    -- (A pole that isn't the kit's own says its reach, and its spot is known: no slack.)
    local function apart(a, b) return (a.wire or b.wire) and math.min(a.wire or plain, b.wire or plain) or wire end
    local boxes = {L.core}
    for _, a in ipairs(avoid) do boxes[#boxes + 1] = a end
    for _, p in ipairs(chosen) do boxes[#boxes + 1] = {left_top = {x = p.x - 0.5, y = p.y - 0.5}, right_bottom = {x = p.x + 0.5, y = p.y + 0.5}} end
    local extra = {}
    -- Pieces (union by wire reach), joined nearest pair first.
    for _ = 1, 8 do
      local pts = together(chosen, extra)
      local comp, ncomp = {}, 0
      for i = 1, #pts do
        if not comp[i] then
          ncomp = ncomp + 1
          comp[i] = ncomp
          local stack = {i}
          while #stack > 0 do
            local a = table.remove(stack)
            for j = 1, #pts do
              if not comp[j] and util.distance(pts[a], pts[j]) <= apart(pts[a], pts[j]) then comp[j] = ncomp; stack[#stack + 1] = j end
            end
          end
        end
      end
      if ncomp == 1 then break end
      local ba, bb, bd
      for i = 1, #pts do
        for j = i + 1, #pts do
          if comp[i] ~= comp[j] then
            local d = util.distance(pts[i], pts[j])
            if not bd or d < bd then ba, bb, bd = pts[i], pts[j], d end
          end
        end
      end
      local line = C.pole_line(e, ba, bb, wire, boxes, pole)
      if not line then return nil, "no room for the poles to join across the field" end
      for _, p in ipairs(line) do
        extra[#extra + 1] = p
        boxes[#boxes + 1] = {left_top = {x = p.x - 0.5, y = p.y - 0.5}, right_bottom = {x = p.x + 0.5, y = p.y + 0.5}}
      end
    end
    return extra, boxes
  end

  -- Joins the chosen poles into one piece and to the powered network: pole lines (cells.pole_line) between pieces and
  -- from the nearest network pole. The new poles, or nil and why.
  local function link_poles(rec, C, O, L, chosen, avoid)
    local e = rec.entity
    local wire = C.wire_reach(kits.of(O).pole) - 0.5
    local extra, boxes = join_poles(e, C, L, chosen, avoid, kits.of(O).pole)
    if not extra then return nil, boxes end
    -- To the network: from its poles nearest the field (up to three tried, each from its nearest field pole, the straight and
    -- the bent runs cells.pole_line makes), the first line that can be laid.
    local pts = together(chosen, extra)
    local usable = poles.usable(e, rec)
    -- (What the drills' poles take isn't there for the way.)
    for _, p in ipairs(chosen) do
      for _, u in ipairs(usable) do if p.item == u.item then u.ready = u.ready - 1 end end
    end
    local tried = {}
    for _, from in ipairs(O.anchors or {O.poles_from}) do
      local near, nd
      for _, p in ipairs(pts) do
        local d = util.distance(from, p)
        if not nd or d < nd then near, nd = p, d end
      end
      tried[#tried + 1] = {from = from, near = near, d = nd}
    end
    table.sort(tried, function(a, b)
      if a.d ~= b.d then return a.d < b.d end
      if a.from.x ~= b.from.x then return a.from.x < b.from.x end
      return a.from.y < b.from.y
    end)
    for i = 1, math.min(#tried, 3) do
      local t = tried[i]
      if t.d <= math.min(wire, poles.wire_at(e, t.from, kits.of(O).pole)) then return extra end
      local line, item = poles.way(e, usable, kits.of(O).pole, t.from, t.near, boxes)
      if line then
        for _, p in ipairs(line) do
          if item ~= kits.of(O).pole then p.item, p.half = item, prototypes.item[item].place_result.tile_width / 2 end
          extra[#extra + 1] = p
        end
        return extra
      end
    end
    return nil, "no pole line from the powered network reaches the field (" .. math.min(#tried, 3) .. " starting poles tried)"
  end

  shared.BOX = BOX
  shared.CHEAP = CHEAP
  shared.CORNERS = CORNERS
  shared.EVAL = EVAL
  shared.FITS = FITS
  shared.FLOOD = FLOOD
  shared.FUEL_HIGH = FUEL_HIGH
  shared.FUEL_LOW = FUEL_LOW
  shared.KEEP = KEEP
  shared.MAXLEN = MAXLEN
  shared.MAX_STEPS = MAX_STEPS
  shared.ORDER = ORDER
  shared.OUTPOST_UNITS = OUTPOST_UNITS
  shared.PICK = PICK
  shared.SKIP = SKIP
  shared.VERIFY_SHARE = VERIFY_SHARE
  shared.VERIFY_TICKS = VERIFY_TICKS
  shared.WINDOW = WINDOW
  shared.assemble = assemble
  shared.choose_poles = choose_poles
  shared.drill_stage = drill_stage
  shared.entity_of = entity_of
  shared.item_for = item_for
  shared.key = key
  shared.kit_stage = kit_stage
  shared.join_poles = join_poles
  shared.link_poles = link_poles
  shared.no = no
  shared.origin = origin
  shared.overlaps = overlaps
  shared.pick_stage = pick_stage
  shared.seed_step = seed_step
  shared.to_burner = to_burner
  shared.unkey = unkey
end

return P
