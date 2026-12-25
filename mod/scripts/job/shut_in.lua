-- The engineer closed in by buildings (a ring of its own drills and furnaces): found by a flood of the ground round it,
-- after the pathfinder's definite no, and left as a player leaves it: one or two buildings taken down, out, put back.
-- `rec.escape` = {unit, list (what comes down, as it was), at (how many are down), out (the way), step, until}: kept in
-- storage and run by the next walk, or by jobs.tick when there is no job, so a stopped walk still puts them back.
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local built = require("scripts.core.built")
local inventory = require("scripts.core.inventory")
local geometry = require("scripts.core.geometry")
local memory = require("scripts.crew.memory")
local build_site = require("scripts.job.build_site")
local goals = require("scripts.production.goals")
local compat = require("scripts.compat.loader")

local M = {}

local STEP = 0.25 -- tiles between the flood's points
local N = 32 -- points each way from the engineer: 8 tiles
local SIDE = 2 * N + 1
local HALF = 0.2 -- the character's collision box
-- A gap narrower than this wider than the character is closed: the pathfinder found no way through the 0.6 between machines.
local SQUEEZE = 0.2
local CANDIDATES = 10

-- What can be put back as it was.
-- (A pipe only when empty, as anything with a fluid: what it held can't be put back exactly.)
local RESTORABLE = {furnace = true, ["mining-drill"] = true, ["assembling-machine"] = true, inserter = true, container = true, wall = true,
  pipe = true, ["pipe-to-ground"] = true}

local DIRS, NONE = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}}, {}
local function index(i, j) return (j + N) * SIDE + i + N + 1 end

-- The blocking things round `e`, and which of the flood's points each covers. `extra`: a box not there yet. `crowd`: characters
-- block too (they walk off by themselves, so they are left out of what is taken down).
local function survey(e, extra, crowd)
  local surface, o = e.surface, {x = e.position.x, y = e.position.y}
  local area = {{o.x - N * STEP - 1, o.y - N * STEP - 1}, {o.x + N * STEP + 1, o.y + N * STEP + 1}}
  local things, at = {}, {}
  local function add(box, entity)
    local n = #things + 1
    things[n] = {entity = entity, box = box}
    local l, t, r, b = box.left_top.x - o.x, box.left_top.y - o.y, box.right_bottom.x - o.x, box.right_bottom.y - o.y
    local pad = HALF + SQUEEZE
    for j = math.max(-N, math.floor((t - pad) / STEP) + 1), math.min(N, math.ceil((b + pad) / STEP) - 1) do
      for i = math.max(-N, math.floor((l - pad) / STEP) + 1), math.min(N, math.ceil((r + pad) / STEP) - 1) do
        -- (Right beside the engineer only what it really stands against: it may stand flush with a wall.)
        local x, y = i * STEP, j * STEP
        if math.abs(i) > 2 or math.abs(j) > 2 or (x > l - HALF and x < r + HALF and y > t - HALF and y < b + HALF) then
          local k = index(i, j)
          local of = at[k]
          if not of then of = {} at[k] = of end
          of[#of + 1] = n
        end
      end
    end
  end
  for _, c in ipairs(surface.find_entities_filtered{area = area, collision_mask = "player"}) do
    -- (Its own force's gates open for it.)
    if c ~= e and (crowd or c.type ~= "character") and not (c.type == "gate" and c.force == e.force) then add(c.bounding_box, c) end
  end
  local body = geometry.box_around(o, HALF)
  for _, tile in ipairs(surface.find_tiles_filtered{area = area, collision_mask = "player"}) do
    local p = tile.position
    local box = {left_top = {x = p.x, y = p.y}, right_bottom = {x = p.x + 1, y = p.y + 1}}
    -- (At a shore the game lets a character stand inside a water tile's box: what it already stands in doesn't close it in.)
    if not geometry.overlaps(box, body) then add(box) end
  end
  if extra then add(extra) end
  return {origin = o, things = things, at = at}
end

local function free(grid, k, gone)
  for _, n in ipairs(grid.at[k] or NONE) do
    if not (gone and gone[n]) then return false end
  end
  return true
end

-- From the engineer, with the things in `gone` taken away. `open` at the flood's edge means out. Stops at the first point
-- `goal` takes (else at the edge). Returns {out, seen = {[k] = parent}, touched = {[n] = true}, found}.
local function flood(grid, gone, goal)
  local seen, touched = {[index(0, 0)] = 0}, {}
  local queue, head = {{0, 0}}, 1
  local out = {seen = seen, touched = touched}
  while queue[head] do
    local i, j = queue[head][1], queue[head][2]
    head = head + 1
    if goal then
      if goal(i, j) then out.found = index(i, j) return out end
    elseif math.abs(i) == N or math.abs(j) == N then
      out.out = true
      return out
    end
    for _, d in ipairs(DIRS) do
      local x, y = i + d[1], j + d[2]
      if math.abs(x) <= N and math.abs(y) <= N then
        local k = index(x, y)
        if not seen[k] then
          if free(grid, k, gone) then
            seen[k] = index(i, j)
            queue[#queue + 1] = {x, y}
          else
            for _, n in ipairs(grid.at[k]) do touched[n] = true end
          end
        end
      end
    end
  end
  return out
end

-- Whether there is a way out at all: straight on, as nearly everywhere, else wherever the flood gets.
local function opens(grid)
  for _, d in ipairs(DIRS) do
    local step = 1
    while step <= N and free(grid, index(d[1] * step, d[2] * step)) do step = step + 1 end
    if step > N then return true end
  end
  return flood(grid).out == true
end

-- On a goal's reserved ground: its parts are known to it by unit number (lines, columns, outposts, farms), and what is put
-- back is a new one, so nothing there comes down.
local function reserved(rec, c)
  return goals.reservation(rec, c.surface.name, c.bounding_box) ~= nil
end

-- Whether it may be taken down and put back: of the engineer's force, not another player's unless the engineer built it,
-- nothing that would be lost with it (wires, a fluid, a role given it). Returns what it costs to take, or nil.
local function cost(rec, c)
  local e = rec.entity
  if not (c.valid and c.unit_number and c.force == e.force and RESTORABLE[c.type] and c.minable) then return nil end
  if containers.stays(c) or memory.role_of(rec, c) or reserved(rec, c) then return nil end
  local own = rec.built and rec.built[c.unit_number] ~= nil
  local by = c.last_user
  if not own and by and by.index ~= rec.owner then return nil end
  local items = c.prototype.items_to_place_this
  if not (items and items[1] and (items[1].count or 1) == 1) then return nil end
  local connectors = c.get_wire_connectors(false)
  for _, w in pairs(connectors or {}) do
    if w.real_connection_count > 0 then return nil end
  end
  if c.fluids_count > 0 then
    for i = 1, c.fluids_count do
      if c.get_fluid(i) then return nil end
    end
  end
  local holds = false
  for i = 1, c.get_max_inventory_index() do
    local inv = c.get_inventory(i)
    if inv and not inv.is_empty() then holds = true end
  end
  return (own and 0 or 1000) + c.prototype.mineable_properties.mining_time + (holds and 0.5 or 0)
end

local function whose(rec, c)
  if c.force ~= rec.entity.force then return "not yours" end
  if reserved(rec, c) then return "a goal's" end
  local by = c.last_user
  if rec.built and rec.built[c.unit_number] then return "yours" end
  return by and (by.name .. "'s") or "your force's"
end

-- The cheapest one, else two, of `list` whose going opens the way.
local function choose(grid, list)
  for _, a in ipairs(list) do
    if flood(grid, {[a.n] = true}).out then return {a} end
  end
  local pairs_of = {}
  for i = 1, #list do
    for j = i + 1, #list do pairs_of[#pairs_of + 1] = {list[i], list[j], cost = list[i].cost + list[j].cost, order = #pairs_of} end
  end
  table.sort(pairs_of, function(a, b) if a.cost ~= b.cost then return a.cost < b.cost end return a.order < b.order end)
  for _, p in ipairs(pairs_of) do
    if flood(grid, {[p[1].n] = true, [p[2].n] = true}).out then return {p[1], p[2]} end
  end
end

-- The way from where it stands to just beyond what comes down, as points a walk follows.
local function way_out(grid, chosen, inside)
  local gone = {}
  for _, c in ipairs(chosen) do gone[c.n] = true end
  local o = grid.origin
  local function beyond(i, j)
    if inside[index(i, j)] then return false end
    for _, c in ipairs(chosen) do
      local b = grid.things[c.n].box
      local x, y, pad = o.x + i * STEP, o.y + j * STEP, 0.6
      if x > b.left_top.x - pad and x < b.right_bottom.x + pad and y > b.left_top.y - pad and y < b.right_bottom.y + pad then
        return false
      end
    end
    return true
  end
  local run = flood(grid, gone, beyond)
  local k, path = run.found, {}
  while k and k ~= 0 do
    local n = k - 1
    path[#path + 1] = {x = o.x + (n % SIDE - N) * STEP, y = o.y + (math.floor(n / SIDE) - N) * STEP}
    k = run.seen[k]
  end
  local out = {}
  for i = #path, 1, -1 do
    if i == 1 or (#path - i) % 2 == 0 then out[#out + 1] = path[i] end
  end
  return #out > 0 and out or nil
end

-- After the pathfinder said no. nil: not closed in by anything built (the pathfinder's answer is about something else);
-- true: on its way out (`rec.escape`); else the reason it can't get out, naming what closes it in.
function M.start(rec)
  local e = rec.entity
  if rec.escape or e.vehicle then return nil end
  local grid = survey(e)
  local shut = flood(grid)
  if shut.out then return nil end
  local walls, list = {}, {}
  for n, thing in ipairs(grid.things) do
    local c = thing.entity
    if shut.touched[n] and c and c.type ~= "cliff" and c.type ~= "tree" and c.force.name ~= "neutral" then
      walls[#walls + 1] = c
      local price = cost(rec, c)
      if price then list[#list + 1] = {n = n, cost = price, unit = c.unit_number} end
    end
  end
  if #walls == 0 then return nil end
  table.sort(list, function(a, b) if a.cost ~= b.cost then return a.cost < b.cost end return a.unit < b.unit end)
  for i = #list, CANDIDATES + 1, -1 do list[i] = nil end
  local chosen = choose(grid, list)
  local out = chosen and way_out(grid, chosen, shut.seen)
  if not out then
    table.sort(walls, function(a, b)
      local da, db = geometry.distance(a.position, e.position), geometry.distance(b.position, e.position)
      if da ~= db then return da < db end
      return (a.unit_number or 0) < (b.unit_number or 0)
    end)
    local named = {}
    for i = 1, math.min(#walls, 5) do
      named[i] = walls[i].name .. " (" .. whose(rec, walls[i]) .. ") at " .. geometry.short_text(walls[i].position)
    end
    return "I'm shut in by " .. table.concat(named, ", ") .. (#walls > 5 and (" and " .. (#walls - 5) .. " more") or "") ..
      ", and taking one or two of mine down wouldn't get me out"
  end
  local take = {}
  for i, c in ipairs(chosen) do take[i] = {entity = grid.things[c.n].entity} end
  rec.escape = {unit = e.unit_number, surface = e.surface.index, list = take, at = 0, out = out, step = 1}
  return true
end

-- The points one can walk to from `from`, 8 tiles each way, and stand on but for the characters there: where a new body may go.
function M.ground(surface, force, from)
  local grid = survey({surface = surface, force = force, position = from})
  local seen, out = flood(grid, nil, function() return false end).seen, {}
  for k = 1, SIDE * SIDE do
    if seen[k] and free(grid, k) then
      out[#out + 1] = {x = grid.origin.x + ((k - 1) % SIDE - N) * STEP, y = grid.origin.y + (math.floor((k - 1) / SIDE) - N) * STEP}
    end
  end
  return out
end

-- Why it can't get out, when it takes the characters standing round it to close it in; else nil.
function M.crowd(rec)
  local e = rec.entity
  if e.vehicle or flood(survey(e, nil, true)).out or not flood(survey(e)).out then return nil end
  return "I'm shut in by the engineers or players standing round me: send me again once they have moved"
end

-- What must be kept to put `c` back as it is.
local function snapshot(c)
  local items = c.prototype.items_to_place_this
  local s = {name = c.name, type = c.type, position = {x = c.position.x, y = c.position.y}, direction = c.direction,
    force = c.force.name, quality = c.quality.name, item = items[1].name, unit = c.unit_number, held = {}}
  local by = c.last_user
  s.by = by and by.index or nil
  if c.type == "assembling-machine" then
    local recipe, quality = c.get_recipe()
    s.recipe, s.recipe_quality = recipe and recipe.name, quality and quality.name
  end
  for i = 1, c.get_max_inventory_index() do
    local inv = c.get_inventory(i)
    for _, stack in ipairs(inv and inv.get_contents() or {}) do
      s.held[#s.held + 1] = {inventory = i, name = stack.name, count = stack.count, quality = stack.quality}
    end
    if inv and inv.supports_bar() and inv.get_bar() <= #inv then s.bar = {inventory = i, at = inv.get_bar()} end
  end
  local burner = c.burner
  local burning = burner and burner.currently_burning
  if burning then
    local name, quality = burning.name, burning.quality
    if type(name) ~= "string" then name = name.name end
    if type(quality) ~= "string" then quality = quality and quality.name end
    s.burning, s.left = {name = name, quality = quality}, burner.remaining_burning_fuel
  end
  if c.type == "inserter" then
    s.filters, s.use_filters, s.filter_mode, s.stack_size = {}, c.use_filters, c.inserter_filter_mode, c.inserter_stack_size_override
    for i = 1, c.filter_slot_count do s.filters[i] = c.get_filter(i) end
  end
  return s
end

local function put_back(rec, s)
  local e = rec.entity
  if e.get_item_count{name = s.item, quality = s.quality} == 0 then return false end
  local spec = {name = s.name, position = s.position, direction = s.direction, force = s.force, quality = s.quality}
  if not e.surface.can_place_entity{name = s.name, position = s.position, direction = s.direction, force = s.force,
      build_check_type = defines.build_check_type.manual} then return false end
  spec.recipe, spec.recipe_quality = s.recipe, s.recipe and s.recipe_quality or nil
  spec.player, spec.raise_built, spec.create_build_effect_smoke = s.by and game.get_player(s.by), true, false
  local c = build_site.create(e, spec, s.item, {quality = s.quality})
  if not c then return false end
  compat.built(c) -- (not M.registered: it would list another's building among this engineer's)
  e.remove_item{name = s.item, count = 1, quality = s.quality}
  local main = e.get_main_inventory()
  if s.bar then c.get_inventory(s.bar.inventory).set_bar(s.bar.at) end
  for _, h in ipairs(s.held) do
    local inv = c.get_inventory(h.inventory)
    if inv then inventory.move_items(main, inv, h.name, h.quality, h.count) end
  end
  if s.burning and c.burner then
    c.burner.currently_burning = s.burning
    c.burner.remaining_burning_fuel = s.left
  end
  if s.filters then
    for i, f in pairs(s.filters) do c.set_filter(i, f) end
    c.use_filters, c.inserter_filter_mode, c.inserter_stack_size_override = s.use_filters, s.filter_mode, s.stack_size
  end
  -- (Who built it counts it as theirs again.)
  for _, other in pairs(storage.engineers) do
    if other.built and other.built[s.unit] ~= nil then
      built.remove(other, s.unit)
      built.add(other, c)
    end
  end
  return true
end

local function down(x) return x.saved ~= nil and not (x.entity and x.entity.valid) end

-- Puts back what is down and ends the escape; what can't be put back is said in the job's result (it is in the pack).
local function finish(rec)
  local esc, kept = rec.escape, {}
  local names = {}
  for i = #esc.list, 1, -1 do
    local x = esc.list[i]
    if down(x) then
      names[#names + 1] = x.saved.name .. " at " .. geometry.short_text(x.saved.position)
      if not put_back(rec, x.saved) then kept[#kept + 1] = names[#names] end
    end
  end
  rec.escape = nil
  if rec.job and #names > 0 then
    rec.job.freed = "I was shut in: took down " .. table.concat(names, " and ") ..
      (#kept == 0 and ", walked out and put it back" or (" and couldn't put back " .. table.concat(kept, " and ") .. " (I carry it)"))
  end
end

-- Its body is lost in the middle of getting out: what is down goes back up at once while it is still in the pack, else a ghost marks
-- its spot (rebuilt by robots or `build_ghosts`). Returns that in words, or nil.
function M.lost(rec)
  local esc, e, said = rec.escape, rec.entity, {}
  if not esc then return nil end
  for i = #esc.list, 1, -1 do
    local x = esc.list[i]
    if down(x) then
      local s = x.saved
      local up = e and e.valid and e.surface.index == esc.surface and put_back(rec, s)
      local surface = not up and esc.surface and game.surfaces[esc.surface]
      if surface then
        surface.create_entity{name = "entity-ghost", inner_name = s.name, position = s.position, direction = s.direction, force = s.force,
          quality = s.quality}
      end
      said[#said + 1] = s.name .. " at " .. geometry.short_text(s.position) .. (up and " (put back)" or " (a ghost marks its spot)")
    end
  end
  rec.escape = nil
  return #said > 0 and ("It was shut in and had taken down " .. table.concat(said, " and ") .. ".") or nil
end

-- A tick of getting out; false once it is over.
function M.tick(rec)
  local esc, e = rec.escape, rec.entity
  if not esc then return false end
  if esc.unit ~= e.unit_number then rec.escape = nil return false end
  esc.since = esc.since or game.tick
  local next = esc.list[esc.at + 1]
  if next then
    local c = next.entity
    if c and c.valid then
      next.saved = snapshot(c) -- (as it is now: a drill keeps mining while it is taken down)
      e.walking_state = {walking = false}
      if game.tick - esc.since > util.DIG_TICKS or not e.can_reach_entity(c) then
        if not e.mine_entity(c, false) then finish(rec) return false end
      else
        e.selected = c
        if e.selected ~= c then e.update_selected_entity(c.position) end
        e.mining_state = {mining = true, position = c.position}
      end
    else
      compat.removed(next.saved and next.saved.unit)
      esc.at, esc.since = esc.at + 1, nil
    end
    return true
  end
  local to = esc.out[esc.step]
  while to and util.distance(e.position, to) < 0.3 do
    esc.step = esc.step + 1
    to = esc.out[esc.step]
  end
  if to and game.tick - esc.since <= util.DIG_TICKS then
    e.walking_state = {walking = true, direction = util.direction_to(e.position, to)}
    return true
  end
  e.walking_state = {walking = false}
  finish(rec)
  return false
end

-- Where to stand before putting a building over `box`, when doing it from here would close the engineer in; else nil.
function M.would_shut(e, box)
  if e.vehicle then return nil end
  -- (First with the building there: open then, it is open now too.)
  local grid = survey(e, box)
  if opens(grid) then return nil end
  local now = survey(e)
  if not opens(now) then return nil end
  -- The nearest point it could stand on now from which the way stays open afterwards.
  local reached = flood(now, nil, function() return false end).seen
  local after, queue, head = {}, {}, 1
  for i = -N, N do
    for _, p in ipairs({{i, -N}, {i, N}, {-N, i}, {N, i}}) do
      local k = index(p[1], p[2])
      if not after[k] and free(grid, k) then after[k], queue[#queue + 1] = true, p end
    end
  end
  local o, best, bd = grid.origin, nil, nil
  while queue[head] do
    local i, j = queue[head][1], queue[head][2]
    head = head + 1
    local x, y = i * STEP, j * STEP
    local clear = o.x + x < box.left_top.x - 1 or o.x + x > box.right_bottom.x + 1
      or o.y + y < box.left_top.y - 1 or o.y + y > box.right_bottom.y + 1
    if clear and reached[index(i, j)] and (not bd or x * x + y * y < bd) then best, bd = {x = o.x + x, y = o.y + y}, x * x + y * y end
    for _, d in ipairs(DIRS) do
      local a, b = i + d[1], j + d[2]
      if math.abs(a) <= N and math.abs(b) <= N then
        local k = index(a, b)
        if not after[k] and free(grid, k) then after[k], queue[#queue + 1] = true, {a, b} end
      end
    end
  end
  return best
end

return M
