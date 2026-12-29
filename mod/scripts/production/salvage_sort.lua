-- The sorting cell: a recycle goal for copper plates builds it instead of the single hand-fed recycler
-- (salvage.lua), and runs it: scrap in, gears, structures and plates sorted out by filtered inserters.
-- Part of salvage: this file's functions are installed on its table by init(M, shared).
--
-- Module state: `DRILL` and `AROUND`, from prototypes and fixed offsets only.
local util = require("scripts.core.util")
local core_proto = require("scripts.core.proto")
local handcraft = require("scripts.core.handcraft")
local geometry = require("scripts.core.geometry")
local layout = require("scripts.core.layout")
local rings = require("scripts.core.rings")
local reach = require("scripts.knowledge.reach")
local drills = require("scripts.core.drills")
local goal_parts = require("scripts.knowledge.parts")

local P = {}

function P.init(M, shared)
  local scrap_recipe, new_todo, get, WALK = shared.scrap_recipe, shared.new_todo, shared.get, shared.WALK
  local walk, walk_cursor, recycle = shared.walk, shared.walk_cursor, shared.recycle

  -- The sorting cell: a recycle goal for copper plates (`R.sort`) builds this instead of the single hand-fed
  -- recycler. Scrap is put into a chest by hand (mined by hand: no outpost chest is wired in yet); an inserter
  -- feeds recycler 1, whose products land in a buffer chest (a recycler drops what it makes into the entity in
  -- front of it). Filtered inserters (the plain `inserter` has filter slots) sort the buffer: gears into their chest,
  -- low-density structure straight into recycler 2, everything else into an overflow chest, so nothing waits in
  -- the buffer for good. Recycler 2 drops into its own buffer: copper plates (the wanted product) go into a chest,
  -- the rest (steel, plastic) into a second overflow chest. Two poles, a lightning rod and, once they can be had,
  -- up to two accumulators power it. No filtered chest: chests have no slot filters in this game.
  --
  -- Offsets from the cell's origin (recycler 1's center, on whole tiles): {dx, dy[, toward x, toward y]} (an
  -- inserter drops toward its vector).
  local CELL = {
    r1 = {0, 0}, r2 = {-3, -1},
    pole1 = {-1.5, 0.5}, pole2 = {-2.5, -4.5}, power = {-1.5, 1.5}, acc1 = {-3, 3}, acc2 = {-5, 3},
    s = {-0.5, 3.5}, b = {-0.5, -2.5}, g = {-0.5, -4.5}, o = {1.5, -2.5}, b2 = {-3.5, -3.5}, c2 = {-3.5, -5.5}, o2 = {-5.5, -3.5},
    i_s = {-0.5, 2.5, 0, -1}, i_g = {-0.5, -3.5, 0, -1}, i_o = {0.5, -2.5, 1, 0}, i_l = {-1.5, -2.5, -1, 0},
    i_c = {-3.5, -4.5, 0, -1}, i_o2 = {-4.5, -3.5, -1, 0},
    -- (A red science goal: an assembler where the gear chest was, the gears dropped into it straight from the buffer, the
    -- copper plates fed from their chest, the packs into a chest of their own.)
    -- (A scrap drill south of the input chest, dropping into it, on its own pole: the cell stands at a scrap patch's edge.)
    drill = {-0.5, 5.5}, pole3 = {1.5, 4.5},
    a = {-0.5, -5.5}, p = {-0.5, -8.5}, i_a = {-2.5, -5.5, 1, 0}, i_p = {-0.5, -7.5, 0, -1},
  }
  local CELL_CHESTS = {"s", "b", "g", "o", "b2", "c2", "o2"}
  local CELL_INSERTERS = {"i_s", "i_g", "i_o", "i_l", "i_c", "i_o2"}
  local GEAR = "iron-gear-wheel"
  -- How many of item `name` one scrap gives on average, off the scrap recipe; nil when it gives none.
  local function scrap_chance(recipe, name)
    local n = 0
    for _, p in ipairs(recipe.products) do
      if p.name == name then n = n + core_proto.average(p) end
    end
    return n > 0 and n / recipe.ingredients[1].amount or nil
  end
  M.UPTIME = {[0] = 0.06, [1] = 0.22, [2] = 0.34} -- share of the day a recycler runs off one rod and 0, 1, 2 accumulators (measured)
  M.MAX_ACC = 2
  M.SCRAP_LOW = 30  -- scrap left in the input chest below which more is brought
  M.SCRAP_BATCH = 100

  local function cell_pos(o, key) return {x = o.x + CELL[key][1], y = o.y + CELL[key][2]} end

  -- The direction (0-3) whose inserter drops toward (vx, vy), as cells.lua's.
  local toward = layout.inserter_toward

  -- The route of the sorting cell that would give copper plates on `surface`, or nil where it can't work: no scrap to mine, no
  -- lightning to power it, or no need (copper plates are had otherwise). Unlocked or not: a goal researches what leads to it.
  function M.sort_here(rctx, surface)
    local route = reach.recycle_for(rctx, "copper-plate") or reach.recycle_for(rctx, "copper-plate", true)
    local lightning = prototypes.entity[route and route.power or "lightning-rod"]
    if M.sort_route(route, true) and reach.makeable(rctx, "scrap") and lightning and reach.surface_ok(lightning, surface) then return route end
  end

  -- Whether `route` (a recycle_for step) is one the sorting cell serves: copper plates off low-density structure.
  function M.sort_route(route, loose)
    -- (The cell is written with these: a pack without one of them has no such cell.)
    return route ~= nil and route.item == "copper-plate" and route.from == "low-density-structure" and (loose or not route.blocker)
      and prototypes.item.accumulator ~= nil and prototypes.item.scrap ~= nil and prototypes.item[GEAR] ~= nil
  end

  -- How many accumulators the cell can have: those held, craftable or standing near it, at most MAX_ACC.
  local function accumulators(e)
    local n = util.held(e, "accumulator") + handcraft.count(e, "accumulator")
    return math.min(M.MAX_ACC, n)
  end
  M.accumulators = accumulators

  -- The electric drill the input chest can have, from prototypes: {item, entity, dir (turned toward the chest), speed}, or nil
  -- (no electric 3x3 drill mining scrap whose drop point lands in the chest's tile when standing south of it).
  local DRILL
  local function scrap_drill()
    if DRILL ~= nil then return DRILL or nil end
    DRILL = false
    local res = prototypes.entity["scrap"]
    if not res then return nil end
    for _, d in ipairs(reach.drills(res.resource_category)) do
      local p = prototypes.entity[d.entity]
      local v = p and p.vector_to_place_result
      if p and v and p.tile_width == 3 and p.tile_height == 3 and p.electric_energy_source_prototype and not p.burner_prototype
          and (p.mining_speed or 0) > 0 and (p.resource_categories or {})[res.resource_category] then
        local vx, vy = v.x or v[1], v.y or v[2]
        -- (Turned until the drop point is north of it, toward the chest.)
        local dir
        local x, y = vx, vy
        for k = 0, 3 do
          if x * 0 + y * -1 > 0.5 then dir = k break end
          x, y = -y, x
        end
        local dropx, dropy = CELL.drill[1] + x, CELL.drill[2] + y
        if dir and math.abs(dropx - CELL.s[1]) < 0.5 and math.floor(dropy) == math.floor(CELL.s[2]) then
          DRILL = {item = d.item, entity = d.entity, dir = dir, speed = p.mining_speed}
          break
        end
      end
    end
    return DRILL or nil
  end

  -- Whether the force has that drill now (held or its recipe enabled).
  local function drill_now(e)
    local d = scrap_drill()
    if not d then return nil end
    local r = handcraft.enabled_for(e.force, d.item)
    return (e.get_item_count(d.item) > 0 or (r and r.enabled)) and d or nil
  end
  M.drill_now = drill_now

  -- Whether a scrap patch is near enough home for a cell on its edge (the drill's chest on it).
  local SCRAP_RADII = {12, 24, 36, 48, 64, 80, 96, 112, 128, 150} -- (the nearest scrap patch is looked for out to the last)
  -- The origins tried around the patch's nearest tile, ring by ring.
  local AROUND = {}
  for dist = 0, 14 do
    for dx = -dist, dist do
      for dy = -dist, dist do
        if math.max(math.abs(dx), math.abs(dy)) == dist then AROUND[#AROUND + 1] = {dx, dy} end
      end
    end
  end

  -- Whether the drill named `entity` south of origin `o` stands on scrap and nothing else: its mining area holds only scrap, on at
  -- least half its tiles.
  local function drill_site(surface, o, entity)
    local area, side = drills.mining_area(entity, cell_pos(o, "drill"))
    local n = 0
    for _, r in ipairs(surface.find_entities_filtered{type = "resource", area = area}) do
      if r.name ~= "scrap" then return false end
      n = n + 1
    end
    return n >= math.floor(side * side / 2)
  end

  -- The most copper plates a minute the cell can give off one lightning rod with `acc` accumulators. The recycler alone
  -- (the scrap carried by hand): its scrap a minute at full power, times the share of the day it runs (UPTIME, measured), the
  -- chance a scrap is low-density structure, and the plates a structure gives. With `drilled` the scrap drill is on the same
  -- lightning: the energy that share of the day gives (UPTIME of the recycler's power) is spent per scrap on the recycler and
  -- on the drill, so it sets how many scrap there are. nil when that can't be worked out.
  function M.sort_limit(e, route, acc, drilled)
    scrap_recipe(e, route.from) -- (builds SCRAP; the recipe needn't be enabled yet to read its time)
    local SCRAP = shared.scrap()
    local name = SCRAP and SCRAP[route.from] and SCRAP[route.from][1]
    local recipe = name and prototypes.recipe[name]
    local proto = prototypes.entity[route.machine]
    if not (recipe and proto) then return nil end
    local chance = scrap_chance(recipe, route.from)
    if not chance then return nil end
    local per_minute = 60 * proto.get_crafting_speed() / recipe.energy
    acc = math.min(acc, M.MAX_ACC)
    local bare = per_minute * M.UPTIME[acc] * chance * route.yield
    local d = drilled and scrap_drill()
    if not d then return bare, acc end
    -- (energy_usage is joules a tick: a recycler 180 kW, a drill 90 kW.)
    local watts = proto.energy_usage * 60
    local per_scrap_recycler = watts * recipe.energy / proto.get_crafting_speed()
    local dp = prototypes.entity[d.entity]
    local ore = prototypes.entity["scrap"].mineable_properties
    -- (Productivity gives more scrap for the same work.)
    local per_scrap_drill = dp.energy_usage * 60 / (d.speed / (ore.mining_time or 1) * (1 + e.force.mining_drill_productivity_bonus))
    local scrap_s = M.UPTIME[acc] * watts / (per_scrap_recycler + per_scrap_drill)
    return scrap_s * 60 * chance * route.yield, acc, bare
  end

  local function find_cell(c, parts)
    local rec, h = c.rec, c.h
    local e, s = rec.entity, h.state(rec)
    s.sort = s.sort or {}
    local avoid
    local function standing(o, key, entity)
      return goal_parts.stands_at(e.surface, e.force, entity, cell_pos(o, key), nil, 0.3) ~= nil and shared.unclaimed(avoid, cell_pos(o, key))
    end
    local old = s.sort[e.surface.name]
    avoid = shared.others(h.keep_out(rec), old and old.box)
    local function fits(o, opts)
      if s.skip[o.x .. "," .. o.y] then return false end
      local area = geometry.box(o.x - 7, o.y - 7, o.x + 3, o.y + 5)
      for _, a in ipairs(avoid) do
        if geometry.overlaps(a, area) then return false end
      end
      -- (The caller of a patch site checked the resources itself: the drill's ground south of the chest has scrap.)
      if not (opts and opts.patch) and e.surface.count_entities_filtered{area = area, type = "resource", limit = 1} > 0 then return false end
      for _, p in ipairs(parts) do
        local q = cell_pos(o, p.key)
        if not util.can_build(e.surface, e.force, p.entity, q, 0) then return false end
      end
      return true
    end
    if old and (standing(old, "r1", parts[4].entity) or standing(old, "pole1", parts[1].entity) or fits(old, {patch = old.patch})) then return old end
    if game.tick < (s.sort_none or 0) then return nil end
    local W = walk_cursor(c, s, "sort_walk")
    if not W then return nil, true end
    local home, work = W.home, WALK
    local function found(o)
      s.sort[e.surface.name], s.sort_walk = o, nil
      return o
    end
    -- On the nearest scrap patch (the first spot from its nearest tile with scrap under the drill south of the input chest, which
    -- the drill then fills) when a drill can stand there: the input chest is then drill-fed.
    local drill = scrap_drill()
    -- (Only once a drill can really be had: before that the cell stays near home, where a fresh start builds and feeds it fastest.)
    if drill and drill_now(e) and not s.sort_no_patch then
      if not W.best then
        local best = rings.step(e.surface, "scrap", home, SCRAP_RADII, W, avoid)
        if best == false then return nil, true end
        W.best = best
      end
      if W.best then
        local extra = {{key = "drill", entity = drill.entity}, {key = "pole3", entity = parts[1].entity}}
        while W.i <= #AROUND do
          if work <= 0 then return nil, true end
          local o = {x = W.best.x + AROUND[W.i][1], y = W.best.y + AROUND[W.i][2]}
          W.i, work = W.i + 1, work - 1
          -- (Scrap under the drill first, cheap; the rest of the cell may stand on the ore, which buildings may cover.)
          if drill_site(e.surface, o, drill.entity) then
            work = work - 8
            local ok = fits(o, {patch = true})
            for _, p in ipairs(ok and extra or {}) do
              local q = cell_pos(o, p.key)
              ok = ok and util.can_build(e.surface, e.force, p.entity, q, p.key == "drill" and drill.dir or 0)
            end
            if ok then o.patch = true; return found(o) end
          end
        end
        W.i = 1
      end
      s.sort_no_patch = true
    end
    local offs = h.offsets()
    while W.i <= #offs do
      if work <= 0 then return nil, true end
      local o = {x = math.floor(home.x) + offs[W.i][1], y = math.floor(home.y) + offs[W.i][2]}
      W.i, work = W.i + 1, work - 8
      if fits(o) then return found(o) end
    end
    s.sort_walk, s.sort_none = nil, game.tick + 3600
  end

  -- The cell's parts in the order they're placed ({key, item, entity, dir}); the accumulators are apart.
  local function cell_parts(R, step)
    local out = {}
    local function add(key, item, dir)
      out[#out + 1] = {key = key, item = item, entity = prototypes.item[item].place_result.name, dir = dir or 0}
    end
    add("pole1", step.pole) add("pole2", step.pole) add("power", step.power)
    add("r1", step.machine) add("r2", step.machine)
    for _, k in ipairs(CELL_CHESTS) do
      if not (R.sci and k == "g") then add(k, R.chest) end
    end
    for _, k in ipairs(CELL_INSERTERS) do add(k, R.sort.inserter, toward(R.sort.inserter, CELL[k][3], CELL[k][4])) end
    if R.sci then
      out[#out + 1] = {key = "a", item = R.sci.machine, entity = prototypes.item[R.sci.machine].place_result.name, dir = 0, recipe = R.sci.recipe}
      add("p", R.chest)
      for _, k in ipairs({"i_a", "i_p"}) do add(k, R.sort.inserter, toward(R.sort.inserter, CELL[k][3], CELL[k][4])) end
    end
    return out
  end

  local function entity_at(e, o, key, entity, radius)
    return goal_parts.stands_at(e.surface, e.force, entity, cell_pos(o, key), nil, radius or 0.3)
  end

  -- Builds what's missing of the cell, getting the parts first. Returns its origin once it all stands (the
  -- accumulators as they come); else nil, the action, why; nil, nil, why when it can't be built here.
  local function cell_build(c, R, step)
    local rec, h = c.rec, c.h
    local e = rec.entity
    if not (step.pole and step.power) then return nil, nil, "there's no pole or power source for the sorting cell", "NO_PLACEMENT" end
    local parts = cell_parts(R, step)
    local clash = shared.clash(parts, function(p) return CELL[p.key][1], CELL[p.key][2] end)
    if clash then return nil, nil, clash, "NO_PLACEMENT" end
    local o, looking = find_cell(c, parts)
    if looking then return nil, nil, "planning the sorting cell" end
    if not o then return nil, nil, "no room near home for the sorting cell", "NO_PLACEMENT" end
    -- (The cell's ground, held from here on for every other search: production/claims.lua.)
    local box = geometry.box(o.x - 7, o.y - 7, o.x + 3, o.y + 5)
    local ground = {table.unpack(parts)}
    local south = o.patch and scrap_drill()
    if south then
      ground[#ground + 1] = {key = "drill", entity = south.entity}
      ground[#ground + 1] = {key = "pole3", entity = parts[1].entity}
    end
    for _, p in ipairs(ground) do
      local f = geometry.footprint(prototypes.entity[p.entity], cell_pos(o, p.key), 0)
      box.left_top.x, box.left_top.y = math.min(box.left_top.x, f.left_top.x), math.min(box.left_top.y, f.left_top.y)
      box.right_bottom.x, box.right_bottom.y = math.max(box.right_bottom.x, f.right_bottom.x), math.max(box.right_bottom.y, f.right_bottom.y)
    end
    o.box, o.parts = box, {}
    for i, p in ipairs(ground) do
      local q = cell_pos(o, p.key)
      o.parts[i] = {x = q.x, y = q.y, name = p.entity}
    end
    local places, counts, order = {}, {}, {}
    local function need(key, item, entity, dir, recipe)
      -- (What a player took out stays out, and the rest goes on: knowledge/parts.lua.)
      local gone = rec.deciding_goal and goal_parts.removed_at(rec.deciding_goal, cell_pos(o, key))
      if not gone and not entity_at(e, o, key, entity) then
        if not counts[item] then counts[item] = 0; order[#order + 1] = item end
        counts[item] = counts[item] + 1
        places[#places + 1] = {item, {position = cell_pos(o, key), direction = dir, recipe = recipe}}
      end
    end
    for _, p in ipairs(parts) do need(p.key, p.item, p.entity, p.dir, p.recipe) end
    -- (Accumulators only once nothing else is missing and they take nothing more to get.)
    local acc = step.accumulator
    if acc and #places == 0 then
      local entity = prototypes.item[acc].place_result.name
      local free = e.get_item_count(acc) + handcraft.count(e, acc)
      for _, key in ipairs({"acc1", "acc2"}) do
        if free > 0 and not entity_at(e, o, key, entity) then
          free = free - 1
          need(key, acc, entity, 0)
        end
      end
    end
    -- (The scrap drill on its pole, once the cell stands and the drill takes nothing only a recycler gives: held, craftable or made
    -- from what is mined, smelted or hand-crafted. The chest it fills is then fed by it, not by the engineer.)
    local drill = o.patch and drill_now(e)
    if drill and #places == 0 and not entity_at(e, o, "drill", drill.entity) then
      local probe = new_todo(c)
      walk(c, drill.item, 1, 0)
      walk(c, step.pole, 1, 0)
      if not (probe.leaf or probe.stuck) then
        need("pole3", step.pole, prototypes.item[step.pole].place_result.name, 0)
        need("drill", drill.item, drill.entity, drill.dir)
      else
        R.drill_wait = "the scrap drill needs " .. (probe.leaf and probe.leaf.item or probe.stuck) .. ", which only a recycler gives here (or nothing does): scrap stays hand-carried until the engineer holds the drill"
      end
    end
    local standing_drill = scrap_drill()
    R.drilled = (o.patch and standing_drill and entity_at(e, o, "drill", standing_drill.entity) ~= nil) or nil
    if R.drilled then R.drill_wait = nil end
    local s = h.state(rec)
    local holder = shared.holder(rec, s)
    if #places == 0 then holder.site_tries = nil return o end
    local todo = new_todo(c)
    for _, item in ipairs(order) do walk(c, item, counts[item], 0) end
    if todo.leaf then return nil, recycle(c, todo.leaf) end
    if (holder.site_tries or 0) >= M.TRIES then return nil, nil, "the sorting cell couldn't be placed after " .. M.TRIES .. " tries", "NO_PLACEMENT" end
    local action, why = get(c)
    if action == nil and why == nil and todo.stuck then why = "waiting: can't get " .. todo.stuck .. " for the sorting cell" end
    if action ~= false then return nil, action, why end
    local how, steps, why = h.stage(rec, c.w, {label = "recycler", places = places, row = "try", as_stands = true})
    if how == "wait" then return nil, steps, why end
    -- (A job with nothing to place is no try.)
    if how == "done" then return o end
    return nil, {kind = "steps", describe = "setting up the sorting cell near home", args = {steps = steps}, spot = o, tries = true}
  end

  -- The inserters' filters (whitelist: the one product; blacklist: what has a place of its own), set when they differ.
  local function cell_filters(e, o, R, item, step)
    local inserter = prototypes.item[R.sort.inserter].place_result.name
    local want = {i_g = {"whitelist", GEAR}, i_l = {"whitelist", step.from}, i_o = {"blacklist", GEAR, step.from},
      i_c = {"whitelist", item}, i_o2 = {"blacklist", item}}
    for key, w in pairs(want) do
      local ins = entity_at(e, o, key, inserter)
      -- (One a player put in its place may take no filter.)
      if ins and ins.filter_slot_count >= #w - 1 then
        local ok = ins.use_filters and ins.inserter_filter_mode == w[1]
        for i = 2, #w do ok = ok and ins.get_filter(i - 1) == w[i] end
        if not ok then
          ins.use_filters = true
          ins.inserter_filter_mode = w[1]
          for i = 2, #w do ins.set_filter(i - 1, w[i]) end
        end
      end
    end
  end

  -- What the cell holds now: scrap waiting, gears and copper plates in their chests.
  local function cell_counts(e, o, R, item, chest)
    local function count(key, name)
      local x = entity_at(e, o, key, chest)
      return x and x.get_item_count(name) or 0
    end
    if R.sci then return count("s", "scrap"), count("b", GEAR), count("p", item) end
    return count("s", "scrap"), count("g", GEAR), count("c2", item)
  end

  -- Overflow chests nearly full are emptied into the engineer's inventory (a full one would stop the recycler).
  local function cell_tend(c, o, chest, R)
    local rec, h = c.rec, c.h
    local e = rec.entity
    local takes
    -- (With an assembler the buffer holds the gears it doesn't use.)
    for _, key in ipairs(R.sci and {"o", "o2", "b"} or {"o", "o2"}) do
      local x = entity_at(e, o, key, chest)
      local inv = x and x.get_inventory(defines.inventory.chest)
      if inv and inv.count_empty_stacks() <= 2 then
        takes = takes or {}
        for _, it in ipairs(inv.get_contents()) do
          local room = e.get_main_inventory().get_insertable_count(it.name)
          if room > 0 then takes[#takes + 1] = h.take(x, it.name, math.min(it.count, room)) end
        end
        if #takes == 0 then return nil, "the sorting cell's overflow chest is full and I can't carry more" end
      end
    end
    if takes then return h.round(rec, takes, "emptying the sorting cell's overflow chest") end
  end

  local function sort_step(c, goal, step)
    step = shared.with_pole(c.rec, step)
    local R, rec, h = goal.recycle, c.rec, c.h
    local e = rec.entity
    local o, action, why, code = cell_build(c, R, step)
    if not o then return action, why, code end
    local chest = prototypes.item[R.chest].place_result.name
    -- (The filters' product is the copper plate, the goal's item or, for packs, what the packs are made of.)
    cell_filters(e, o, R, step.item, step)
    R.at, R.site = cell_pos(o, R.sci and "p" or "c2"), o
    local scrap, gears, plates = cell_counts(e, o, R, goal.item, chest)
    R.gears = math.max(R.gears or 0, gears)
    action, why = cell_tend(c, o, chest, R)
    if action or why then return action, why end
    if R.drilled then
      -- (The drill fills the chest by itself, on the same lightning: nothing is carried; it waits for power at night's end.)
      R.t0 = R.t0 or game.tick
      return nil, "sorting: " .. scrap .. " scrap in the chest (a drill mines it, no hand-carrying), " .. gears .. " gears and " .. plates .. " " .. goal.item ..
        (R.sci and " made so far" or " so far")
    end
    if scrap < M.SCRAP_LOW then
      local carried = e.get_item_count("scrap")
      local from = entity_at(e, o, "s", chest)
      if not from then return nil, "waiting: the sorting cell's scrap chest was taken out; to have it back, resume the goal" end
      if carried >= M.SCRAP_LOW then
        R.t0 = R.t0 or game.tick
        R.hand_fed = (R.hand_fed or 0) + carried
        return h.round(rec, {h.insert(from, "scrap", carried)}, "feeding scrap to the sorting cell")
      end
      if not h.minable_near(rec, "scrap") then return nil, "waiting: no scrap within reach to feed the sorting cell" end
      return h.mine_near(rec, "scrap", M.SCRAP_BATCH - carried)
    end
    return nil, "sorting: " .. scrap .. " scrap waiting, " .. gears .. " gears and " .. plates .. " " .. goal.item .. (R.sci and " made so far" or " so far")
  end

  shared.sort_step = sort_step
end

return P
