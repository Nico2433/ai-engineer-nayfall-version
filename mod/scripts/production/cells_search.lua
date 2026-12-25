-- The stepped search for a column's place (find_column) and the places a block takes.
-- Part of cells (facade): this file's functions are installed on the facade table by init(M, shared).

local poles = require("scripts.knowledge.poles")
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local handcraft = require("scripts.core.handcraft")
local goals = require("scripts.production.goals")
local power = require("scripts.knowledge.power")
local frame = require("scripts.core.frame")
local site = require("scripts.production.site")
local pipe_net = require("scripts.production.pipe_net")
local piped = require("scripts.production.piped_column")

local P = {}

function P.init(M, shared)
  local CELL_STEP = shared.CELL_STEP
  local GROWTH_CELLS = shared.GROWTH_CELLS
  local LONG = shared.LONG
  local POLE = shared.POLE
  local belt_makeable = shared.belt_makeable
  local can_long_kit = shared.can_long_kit
  local clear = shared.clear
  local column = shared.column
  local growth = shared.growth
  local keep_out = shared.keep_out
  local kit = shared.kit
  local links = shared.links
  local network_poles = shared.network_poles
  local off = shared.off
  local on_bus = shared.on_bus
  local parts_places = shared.parts_places
  local settle = shared.settle
  local toward = shared.toward
  local wire_reach = shared.wire_reach

  local block_places -- (defined further down)

  local stays_warm = site.stays_warm

  -- Whether every part of column `c` works where it goes as far as warmth goes: the one question of each of the searches.
  -- `S`: the search's cursor, which notes that a spot froze, for its refusal.
  local function warm(surface, c, S)
    if not site.cold(surface) then return true end
    for _, pl in ipairs(block_places(c, {})) do
      if not stays_warm(surface, prototypes.item[pl[1]].place_result.name, pl[2].position, pl[2].direction) then
        S.froze = true
        return false
      end
    end
    return true
  end

  -- What a refusal adds when spots froze: the ground does, and what it takes (no heat pipe is laid by the engineer).
  local function froze(surface, S, home)
    if not S.froze then return "" end
    return " that stays warm (the ground freezes machines here away from heat, and I don't lay heat pipes: heat a clear spot first" ..
      site.heat_help(surface, home) .. ")"
  end

  -- The poles the search starts beside, `n` at most, nearest first. A crowded base has many more than are tried, and the
  -- nearest all stand in the same block: one a square then (the nearest home), the squares wider until they're few enough.
  local function spread(poles, n)
    local out, size = poles, 5
    while #out > n do
      size = size + 5
      local seen = {}
      out = {}
      for _, p in ipairs(poles) do
        local k = math.floor(p.position.x / size) .. "," .. math.floor(p.position.y / size)
        if not seen[k] then
          seen[k] = true
          out[#out + 1] = p
        end
      end
    end
    return out
  end

  -- Where a first pole could go beside a generator no pole reaches yet: free tiles just outside its box (within a small pole's supply
  -- area of it, which then joins the generator to the network), outside the keep-out areas, as {position, new = true} in place of the
  -- poles of a network (the nearest to `near` first, a few per generator).
  local function generator_poles(e, near, avoid)
    local out = {}
    for _, g in ipairs(goals.power_sources(e.surface, e.force, near)) do
      local b = g.bounding_box
      local found = {}
      for pass = 1, 2 do
        for gap = 0.5, 1.5 do
          local x0, y0, x1, y1 = b.left_top.x - gap, b.left_top.y - gap, b.right_bottom.x + gap, b.right_bottom.y + gap
          for x = math.floor(x0) + 0.5, x1, 1 do
            for y = math.floor(y0) + 0.5, y1, 1 do
              local ring = x < b.left_top.x or x > b.right_bottom.x or y < b.left_top.y or y > b.right_bottom.y
              if ring then
                local p = {x = x, y = y}
                local free = util.can_build(e.surface, e.force, POLE, p, 0)
                for _, k in ipairs(pass == 1 and avoid or {}) do
                  if x - 0.5 < k.right_bottom.x and k.left_top.x < x + 0.5 and y - 0.5 < k.right_bottom.y and k.left_top.y < y + 0.5 then free = false end
                end
                if free then found[#found + 1] = {position = p, new = true} end
              end
            end
          end
        end
        if #found > 0 then break end
      end
      table.sort(found, function(a, b2)
        local da, db = util.distance(a.position, near), util.distance(b2.position, near)
        if da ~= db then return da < db end
        if a.position.x ~= b2.position.x then return a.position.x < b2.position.x end
        return a.position.y < b2.position.y
      end)
      for i = 1, math.min(#found, 4) do out[#out + 1] = found[i] end
    end
    return out
  end

  -- A search for a column (find_column) looks at thousands of spots: COLUMN_WORK units of it a decision (a spot 1, its warmth and room 4,
  -- each way it can be turned or each try beside a pole 10, a line of poles to it 50), resumed at the next from goal.column_search.
  -- All in one tick hung the game.
  M.COLUMN_WORK = 1500

  -- The area a column takes at a spot (at.x + 0.5 form) turned by m: the same wherever it stands, so settled once a turn
  -- (and growth room). Most spots fail on their area alone, and building the column to learn it costs far more.
  local function areas(recipes, product, machines, long, belt_ok)
    local known = {[0] = {}, [GROWTH_CELLS] = {}}
    return function(o, m)
      local of = known[growth.now]
      local a = of[m or false]
      if not a then
        local c = column({x = 0.5, y = 0.5}, recipes, product, machines, m or nil)
        settle(c, false, long, belt_ok, belt_ok)
        a = c.area
        of[m or false] = a
      end
      local dx, dy = o.x - 0.5, o.y - 0.5
      return {left_top = {x = a.left_top.x + dx, y = a.left_top.y + dy}, right_bottom = {x = a.right_bottom.x + dx, y = a.right_bottom.y + dy}}
    end
  end

  -- Where a goal's column goes: on the main bus when there is one, else as near home as possible with its
  -- first pole in wire reach of a powered pole, else further out with a line of poles to it.
  -- Units a second other goals' columns will take from net `id` once built (a built one is read off the net itself).
  local function promised(rec, goal, net)
    local total = 0
    for _, other in ipairs(goals.here(rec)) do
      local P = other ~= goal and other.status == "ACTIVE" and other.block and other.block.piped
      if P and not P.laid and P.net == net.id then total = total + P.added end
    end
    return total
  end

  -- A column with piped machines: beside a net of the force that has that much to spare, a straight run of at most RUN
  -- pipes below its last machine ending beside one of the net's pipes. Stepped: a few tries a call.
  local function find_piped(rec, s, recipes, product, machines, h, cells_kit, goal, fluid)
    local e = rec.entity
    local surface, force, n = e.surface, e.force, #recipes
    if goal.no_join then return nil, "the pipe joining your " .. fluid .. " line was taken out; it isn't laid again for this goal" end
    if cells_kit.pole then return nil, "a column that needs both power poles and " .. fluid .. " pipes isn't built yet" end
    local home = goal.site or s.home or e.position
    local S = goal.column_search
    if not (S and S.piped and S.at) then S = {piped = true, i = 0}; goal.column_search = S end
    local nets = pipe_net.nets(surface, force, fluid, home, piped.REACH)
    -- (The pipes to try are listed once, by place: one taken up or laid between two steps moves no other's turn.)
    local there, places, short = {}, {}, nil
    for _, net in ipairs(nets) do
      local added = piped.demand(machines, fluid, net.temperature)
      local taken = added and added + promised(rec, goal, net)
      if taken and pipe_net.spares(net, taken) then
        for _, pipe in ipairs(net.pipes) do
          if pipe.type == "pipe" then
            local at = pipe.position.x .. "," .. pipe.position.y
            there[at], places[#places + 1] = {pipe = pipe, net = net, added = added}, at
          end
        end
      elseif added then
        short = short or (net.unknown and ("what the " .. net.unknown .. " on it takes can't be told")
          or ("it spares " .. util.per_s(math.max(0, net.made - net.taken) * 60) .. " of the " .. util.per_s(taken * pipe_net.MARGIN * 60) .. " a second wanted"))
      end
    end
    if not places[1] then
      goal.column_search = nil
      return nil, "no " .. fluid .. " line of yours near home to join" .. (short and (": " .. short) or "")
    end
    local sides, runs = {{0, -1}, {1, 0}, {0, 1}, {-1, 0}}, piped.RUN
    S.at = S.at or places
    local total = #S.at * #sides * runs * 2
    local avoid = keep_out(rec, s, h)
    local belt_ok = belt_makeable(force, surface, home, true)
    local down = CELL_STEP * (n - 1) + 2
    growth.now = 0
    for _ = 1, 150 do
      if S.i >= total then break end
      local k = S.i
      S.i = k + 1
      local try = there[S.at[math.floor(k / (#sides * runs * 2)) + 1]]
      local side = sides[math.floor(k / (runs * 2)) % #sides + 1]
      local len, mirror = math.floor(k / 2) % runs + 1, k % 2 == 1
      local at = try and try.pipe.position
      local item = try and try.pipe.prototype.items_to_place_this
      item = item and item[1] and item[1].name
      local run, ok = {}, item ~= nil
      -- (From the column's end out to the joint.)
      for d = len, 1, -1 do
        if ok then
          local p = {x = at.x + side[1] * d, y = at.y + side[2] * d}
          ok = pipe_net.alone(surface, force, try.pipe.name, p, d == 1 and try.pipe or nil)
          run[#run + 1] = p
        end
      end
      if ok then
        -- (The frame whose "down" points from the column to the net.)
        local m
        for dir = 0, 3 do
          local f = frame.make(dir, mirror)
          local x, y = frame.vec(f, 0, 1)
          if x == -side[1] and y == -side[2] then m = f end
        end
        local o = {x = run[1].x + side[1] * down, y = run[1].y + side[2] * down}
        local c = column(o, recipes, product, machines, m)
        if clear(e, c.area, avoid) then
          settle(c, false, cells_kit.long ~= nil, belt_ok, belt_ok)
          c.kit, c.line = cells_kit, {}
          c.piped = {fluid = fluid, item = item, run = run, net = try.net.id, added = try.added, spare = try.net.made - try.net.taken}
          if warm(surface, c, S) then
            goal.column_search = nil
            return c
          end
        end
      end
    end
    if S.i < total then return nil, "looking for a clear spot for the " .. goal.item .. " machines beside your " .. fluid .. " line", true end
    goal.column_search = nil
    return nil, "there's no clear area for the " .. goal.item .. " machines within " .. runs .. " pipes of your " .. fluid .. " line" .. froze(surface, S, home)
  end

  -- A column with its own supply cell: the nearest clear area round home, facing south, a tile wider on the west for the
  -- chest of what else the supply makes. Stepped like the others.
  local function find_supplied(rec, s, recipes, product, machines, h, cells_kit, goal, supply, fluid)
    local e = rec.entity
    local surface, force = e.surface, e.force
    local pipe = handcraft.part(force, "pipe")
    if not pipe then return nil, "no pipe can be made here yet for the " .. fluid .. " of the " .. goal.item .. " machines" end
    local home = goal.site or s.home or e.position
    local avoid = keep_out(rec, s, h)
    local belt_ok = belt_makeable(force, surface, home, true)
    local offs = h.offsets()
    local S = goal.column_search
    if not (S and S.supplied) then S = {supplied = true, d = 1}; goal.column_search = S end
    local hx, hy = math.floor(home.x), math.floor(home.y)
    growth.now = 0
    for _ = 1, 60 do
      local d = offs[S.d]
      if not d then break end
      S.d = S.d + 1
      if d[1] % 2 == 0 and d[2] % 2 == 0 then
        local o = {x = hx + d[1] + 0.5, y = hy + d[2] + 0.5}
        local c = column(o, recipes, product, machines, nil, 3.5)
        if clear(e, c.area, avoid) then
          settle(c, false, cells_kit.long ~= nil, false, belt_ok)
          c.kit, c.line = cells_kit, {}
          c.supply = piped.supply_spot(c, supply, machines[supply], fluid)
          if not c.supply then
            goal.column_search = nil
            return nil, "the " .. machines[supply] .. "'s " .. fluid .. " output can't face the column"
          end
          c.supply.pipe = pipe
          for _, p in ipairs(prototypes.recipe[recipes[supply]].products) do
            if p.type == "item" then c.supply.byproduct = p.name end
          end
          if warm(surface, c, S) then
            goal.column_search = nil
            return c
          end
        end
      end
    end
    if offs[S.d] then return nil, "looking for a clear spot for the " .. goal.item .. " machines and their " .. fluid .. " supply", true end
    goal.column_search = nil
    return nil, "there's no clear area near home for the " .. goal.item .. " machines and their " .. fluid .. " supply" .. froze(surface, S, home)
  end

  local function find_column(rec, s, recipes, product, machines, h, cells_kit, goal)
    local e = rec.entity
    local n = #recipes
    for _, name in ipairs(machines) do
      local fluid = cells_kit and piped.fluid(name)
      if fluid then
        local supply = piped.supply_cell(recipes, machines)
        if supply then
          local c, why, searching = find_supplied(rec, s, recipes, product, machines, h, cells_kit, goal, supply, fluid)
          return c, why, searching, "NO_FLUID"
        end
        local c, why, searching = find_piped(rec, s, recipes, product, machines, h, cells_kit, goal, fluid)
        return c, why, searching, "NO_FLUID"
      end
    end
    -- Burner cells (no poles) need no network: as near home as a clear area allows.
    if cells_kit and not cells_kit.pole then
      local home = goal.site or s.home or e.position
      local avoid = keep_out(rec, s, h)
      -- Where machines freeze (Obsidiax), the column goes where every part of it stays warm: also searched
      -- around the nearest liquid of each kind (lava shores) and heat source, turned or mirrored to follow them.
      local cold = false
      for _, name in ipairs(machines) do cold = cold or site.needs_heat(e.surface, prototypes.entity[name]) end
      local belt_ok = belt_makeable(e.force, e.surface, home, true)
      -- The first try keeps the two growth cells clear; a cold site that has none for it takes the column without that room.
      -- (Its anchors are found once, when it starts, and kept with the cursor: found again each call, the cursor would point
      -- into another list, and finding them costs more than the budget.)
      local want = table.concat(recipes, ",")
      local S = goal.column_search
      if not (S and S.recipes == want and S.spots) then
        S = {recipes = want, pass = 1, a = 1, d = 1, seen = {}, spots = {util.pos(home)}}
        if cold then
          local near = power.nearest_fluids(e.surface, home, 256)
          for _, label in ipairs(sorted.keys(near)) do S.spots[#S.spots + 1] = near[label].position end
          local heat = site.nearest_heat(e.surface, home, 64)
          if heat then S.spots[#S.spots + 1] = heat.position end
          -- (More anchors where it's cold: sampled tiles of each liquid kind round home, not only the nearest tile, whose shore may
          -- be too short or too blocked for a 7-wide column.)
          for _, label in ipairs(power.labels()) do
            local samples = power.shore_samples(e.surface, home, label, 96, 12)
            for _, p in ipairs(samples) do S.spots[#S.spots + 1] = p end
            if label == "lava" and samples[1] then S.near_lava = util.distance(home, samples[1]) end
          end
        end
      end
      local anchors, frames = S.spots, {false}
      if cold then
        for dir = 0, 3 do
          frames[#frames + 1] = frame.make(dir, false)
          frames[#frames + 1] = frame.make(dir, true)
        end
      end
      local work, offs = M.COLUMN_WORK, h.offsets()
      local area_at = areas(recipes, product, machines, cells_kit.long ~= nil, belt_ok)
      local first = prototypes.entity[machines[1]]
      for pass = S.pass, cold and 2 or 1 do
        growth.now = pass == 1 and GROWTH_CELLS or 0
        for ai = S.a, #anchors do
          local hx, hy = math.floor(anchors[ai].x), math.floor(anchors[ai].y)
          for di = S.d, #offs do
            if work <= 0 then
              S.pass, S.a, S.d = pass, ai, di
              goal.column_search = S
              return nil, "looking for a clear spot for the " .. goal.item .. " machines" .. (cold and " that stays warm" or ""), true
            end
            local d = offs[di]
            local o = d[1] % 2 == 0 and d[2] % 2 == 0 and {x = hx + d[1] + 0.5, y = hy + d[2] + 0.5}
            local k = o and (o.x .. "," .. o.y)
            if o and not S.seen[k] then
              S.seen[k] = true
              work = work - 1
              -- (The first machine stands on the origin whichever way the column turns: its warmth and room rule most spots out.)
              local ok = true
              if cold then
                work = work - 4
                ok = stays_warm(e.surface, machines[1], o) and clear(e, site.footprint(first, o, 0), avoid)
              end
              for _, m in ipairs(ok and frames or {}) do
                work = work - 10
                if clear(e, area_at(o, m), avoid) then
                  local c = column(o, recipes, product, machines, m or nil)
                  settle(c, false, cells_kit.long ~= nil, belt_ok, belt_ok)
                  c.kit = cells_kit
                  if warm(e.surface, c, S) then
                    goal.column_search = nil
                    c.line = {}
                    return c
                  end
                end
              end
            end
          end
          S.d = 1
        end
        S.a, S.seen = 1, {}
      end
      goal.column_search = nil
      local near_lava = S.near_lava
      return nil, "there's no clear 7x" .. (CELL_STEP * (n + GROWTH_CELLS)) .. " area near " .. (goal.site and "the site" or "home") ..
        (cold and (" that stays warm (machines freeze here away from heat; " ..
          (near_lava and ("the nearest lava is " .. math.floor(near_lava) .. " tiles from home") or "no lava within 96 tiles of home") ..
          ", and no 7x" .. (CELL_STEP * n) .. " stretch of its shore or of a heat source is clear and warm in any of the 8 turns; " ..
          "clear the rock plants and buildings along that shore, or heat a clear spot near " .. (goal.site and "the site" or "home") .. ":" .. site.heat_help(e.surface, home) .. ")") or "")
    end
    local home = goal.site or s.home or e.position
    local want = table.concat(recipes, ",")
    local S = goal.column_search
    if not (S and S.recipes == want and S.anchors) then
      -- (A site the owner named: the column goes there, not on the bus.)
      local c = not goal.site and on_bus(rec, s, recipes, product, machines, h)
      -- (The bus's own parts are asked by can_build; the column's machines here, like any other column's.)
      if c then c.kit = cells_kit end
      if c and warm(e.surface, c, {}) then return c end
      local poles = network_poles(e, home)
      -- A generator with no pole yet (a plant just built by the goal's power task): the line starts with a pole of its own beside it.
      local virtual = #poles == 0
      if virtual then poles = generator_poles(e, home, keep_out(rec, s, h)) end
      if #poles == 0 then return nil, "there's no powered pole to connect to" end
      -- (The poles tried, nearest first, kept while the search goes on.)
      S = {recipes = want, pass = 1, a = 1, d = 1, anchors = {}, virtual = virtual}
      -- (By a named site the nearest are the ones; else spread, and the second pass's five from near to far too.)
      local tried = goal.site and poles or spread(poles, 25)
      for i = 1, math.min(#tried, 25) do S.anchors[i] = util.pos(tried[i].position) end
      if not goal.site and #poles > 25 and #S.anchors > 5 then
        S.far = {}
        for i = 0, 4 do S.far[i + 1] = S.anchors[1 + math.floor(i * (#S.anchors - 1) / 4 + 0.5)] end
      end
    end
    local avoid = keep_out(rec, s, h)
    local usable, default = poles.usable(e, rec), cells_kit and cells_kit.pole or POLE
    local wire = wire_reach(default) - 0.5
    local work, offs = M.COLUMN_WORK, h.offsets()
    -- First right by a pole (any of the anchors), then up to 40 tiles from five of them,
    -- every third tile (each try searches an area, so this is kept to about a thousand).
    local reaches = {wire, 40}
    local belt_ok = belt_makeable(e.force, e.surface, home, cells_kit and not cells_kit.pole)
    local long = can_long_kit(e.force, cells_kit)
    -- The column at `o` with its pole line from `anchor` (`round`: poles.way's). Nil where it would freeze, or nil and true
    -- where no line gets there.
    local function at_spot(o, anchor, round)
      local c = column(o, recipes, product, machines)
      settle(c, false, long, belt_ok, belt_ok)
      c.kit = cells_kit
      work = work - 50
      if not warm(e.surface, c, S) then return nil end
      local line, item = poles.way(e, usable, default, anchor, c.poles[1], {c.area, table.unpack(avoid)}, nil, round)
      if not line then return nil, true end
      -- (A spot of the line says what stands there when that isn't the kit's own pole.)
      if item ~= default then for _, at in ipairs(line) do at.item = item end end
      if S.virtual then table.insert(line, 1, anchor) end
      c.line = line
      goal.column_search = nil
      return c
    end
    local area_at = areas(recipes, product, machines, long, belt_ok)
    for pass = S.pass, 2 do
      local anchors = pass == 2 and S.far or S.anchors
      for i = S.a, math.min(#anchors, pass == 1 and 25 or 5) do
        local anchor = anchors[i]
        local ax, ay = math.floor(anchor.x), math.floor(anchor.y)
        for di = S.d, #offs do
          local off = offs[di]
          local o = {x = ax + off[1] + 0.5, y = ay + off[2] + 0.5}
          local try = (pass == 1 or (off[1] % 3 == 0 and off[2] % 3 == 0)) and util.distance({x = o.x + 2, y = o.y + 2}, anchor) <= reaches[pass]
          if try then
            if work <= 0 then
              S.pass, S.a, S.d = pass, i, di
              goal.column_search = S
              return nil, "looking for a clear spot for the " .. goal.item .. " machines", true
            end
            work = work - 10
          end
          if try and clear(e, area_at(o), avoid) then
            local c, unreached = at_spot(o, anchor)
            if c then return c end
            -- (The first is the best: spots are tried nearest first.)
            if unreached then S.refused = S.refused or {o = o, anchor = anchor} end
          end
        end
        S.d = 1
      end
      S.a = 1
    end
    goal.column_search = nil
    -- (Room there was, only no straight pole run to it: round what is in the way, once, to the best of those spots.)
    local r = S.refused
    if r and clear(e, area_at(r.o), avoid) then
      local c = at_spot(r.o, r.anchor, true)
      if c then return c end
    end
    local size = "7x" .. (CELL_STEP * (n + GROWTH_CELLS))
    local resume = goal.site and "" or "; name an open spot: goal resume with x, y"
    if r then
      return nil, "no way for poles to a clear " .. size .. " area near the power network (water, cliffs, buildings or ground others hold)" .. resume
    end
    return nil, "there's no clear " .. size .. " area near the power network" .. froze(e.surface, S, home) .. resume
  end

  -- The goal's cells, upstream first, from its BUILD tasks.
  local function cell_tasks(goal)
    local out = {}
    for _, t in ipairs(goal.tasks) do
      if t.kind == "BUILD" then
        for _ = 1, t.count or 1 do out[#out + 1] = t end
      end
    end
    return out
  end

  -- Everything in a goal's column ({item, {position, direction, recipe}}), in the order it goes up.
  function block_places(b, list)
    local places = {}
    local K = kit(b)
    if K.pole then
      for _, p in ipairs(b.line or {}) do places[#places + 1] = {p.item or K.pole, {position = p}} end
    end
    for _, pl in ipairs(b.bus and b.bus.places or {}) do places[#places + 1] = pl end
    if K.pole then
      for _, p in ipairs(b.west or {}) do places[#places + 1] = {K.pole, {position = p}} end
    end
    for i, recipe in ipairs(b.recipes) do
      if K.pole then places[#places + 1] = {K.pole, {position = b.poles[i]}} end
      -- The machine each task was planned with (the best unlocked assembler or furnace). A furnace takes no
      -- recipe: it smelts whatever it's fed.
      local machine = b.machines and b.machines[i] or (list[i] and list[i].machine)
      local proto = machine and prototypes.entity[machine]
      local item = proto and proto.items_to_place_this and proto.items_to_place_this[1]
      places[#places + 1] = {item and item.name or "assembling-machine-1",
        {position = goals.machine_pos(b, i), recipe = (not proto or proto.type ~= "furnace") and recipe or nil,
          direction = b.supply and b.supply.cell == i and b.supply.direction
            or (b.piped or b.supply) and piped.fluid(machine) and frame.dir(b.m, 1) or nil}}
    end
    for _, pl in ipairs(piped.places(b, K.inserter, K.chest)) do places[#places + 1] = pl end
    -- Inserters into machines only once the machines (with their recipes) are there: one placed before would
    -- pick up whatever passes and hold it, waiting for a machine that doesn't take it.
    for _, f in ipairs(b.feeds or {}) do places[#places + 1] = {K.inserter, f} end
    for _, out in ipairs(b.outputs) do
      places[#places + 1] = {out.long and (K.long or LONG) or K.inserter, {position = out.inserter, direction = toward(b, out.west and -1 or 1, 0)}}
      if out.chest then places[#places + 1] = {K.chest, {position = out.chest}} end
      -- (A west output's electric inserter is out of the east pole's reach: a pole beside it.)
      if out.west and K.pole then places[#places + 1] = {K.pole, {position = off(b, b.cells[out.cell], -2, 1)}} end
    end
    for _, link in ipairs(links(b)) do places[#places + 1] = {K.inserter, link} end
    for _, pl in ipairs(parts_places(b)) do places[#places + 1] = pl end
    return places
  end

  shared.block_places = block_places
  shared.cell_tasks = cell_tasks
  -- (Its tries change how much room is kept to grow, for this search alone.)
  function M.find_column(...) return util.during(growth, "now", GROWTH_CELLS, find_column, ...) end
  shared.find_column = M.find_column
end

return P
