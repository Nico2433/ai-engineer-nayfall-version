-- The engineer closed in by buildings (a ring of its own drills and furnaces): found by a flood of the ground round it,
-- after the pathfinder's definite no, and left as a player leaves it: one or two buildings taken down, out, put back.
-- `rec.escape` = {unit, list (what comes down, as it was), at (how many are down), out (the way), step, until}: kept in
-- storage and run by the next walk, or by jobs.tick when there is no job, so a stopped walk still puts them back.
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local built = require("scripts.core.built")
local inventory = require("scripts.core.inventory")
local geometry = require("scripts.core.geometry")
local walkable = require("scripts.core.walkable")
local engineer = require("scripts.crew.engineer")
local memory = require("scripts.crew.memory")
local build_site = require("scripts.job.build_site")
local ground = require("scripts.job.ground")
local compat = require("scripts.compat.loader")
local how_near = require("scripts.knowledge.calm")

local M = {}

local STEP, N, SIDE = walkable.STEP, walkable.N, walkable.SIDE
local index, free, survey, flood, open = walkable.index, walkable.free, walkable.survey, walkable.flood, walkable.open
local CANDIDATES = 10
local FAR = 64 -- tiles each way the pocket is looked for past the fine ground: a ring 128 wide
local SHARE = 500 -- tiles of that a tick: some 2 ms

-- What can be put back as it was.
-- (A pipe only when empty, as anything with a fluid: what it held can't be put back exactly.)
local RESTORABLE = {furnace = true, ["mining-drill"] = true, ["assembling-machine"] = true, inserter = true, container = true, wall = true,
  pipe = true, ["pipe-to-ground"] = true}

-- On a goal's reserved ground: its parts are known to it by unit number (lines, columns, outposts, farms), and what is put
-- back is a new one, so nothing there comes down.
local function reserved(rec, c)
  return ground.reserved(rec, c.bounding_box) ~= nil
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

-- The cheapest one, else two, of `list` whose going opens the way: `opens(gone)` says, `gone` keyed by each one's `key`.
local function choose(opens, list, key)
  for _, a in ipairs(list) do
    if opens({[a[key]] = true}) then return {a} end
  end
  local pairs_of = {}
  for i = 1, #list do
    for j = i + 1, #list do pairs_of[#pairs_of + 1] = {list[i], list[j], cost = list[i].cost + list[j].cost, order = #pairs_of} end
  end
  table.sort(pairs_of, function(a, b) if a.cost ~= b.cost then return a.cost < b.cost end return a.order < b.order end)
  for _, p in ipairs(pairs_of) do
    if opens({[p[1][key]] = true, [p[2][key]] = true}) then return {p[1], p[2]} end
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

local function named_walls(rec, walls)
  local named = {}
  for i = 1, math.min(#walls, 5) do
    named[i] = walls[i].name .. " (" .. whose(rec, walls[i]) .. ") at " .. geometry.short_text(walls[i].position)
  end
  return table.concat(named, ", ") .. (#walls > 5 and (" and " .. (#walls - 5) .. " more") or "")
end

-- What closes it in of `touched`, and what of that may come down, cheapest then nearest first ({entity, cost}). With enemies
-- about, no wall or gate of the defence does: `held` says one was passed over for that. `enough`: `touched` is nearest first,
-- and no more than that many are priced (a wide ring has hundreds).
local function candidates(rec, touched, enough)
  local e = rec.entity
  local beset = rec.engage ~= nil or how_near.foe(e.surface, e.force, e.position, "turn_back", nil, true) ~= nil
  local walls, list, held = {}, {}, false
  for _, c in ipairs(touched) do
    if c.type ~= "cliff" and c.type ~= "tree" and c.force.name ~= "neutral" then
      walls[#walls + 1] = c
      local price = not (enough and #list >= enough) and cost(rec, c)
      if price and beset and (c.type == "wall" or c.type == "gate") then
        held = true
      elseif price then
        list[#list + 1] = {entity = c, cost = price, unit = c.unit_number, far = util.distance(e.position, c.position)}
      end
    end
  end
  table.sort(list, function(a, b)
    if a.cost ~= b.cost then return a.cost < b.cost end
    if a.far ~= b.far then return a.far < b.far end
    return a.unit < b.unit
  end)
  for i = #list, CANDIDATES + 1, -1 do list[i] = nil end
  return walls, list, held
end

local HELD = "; enemies are near, so I'm not opening a wall of the defence: send me again when it is quiet"
local STUCK = ", and taking one or two of mine down wouldn't get me out"

local function escape(rec, chosen, things, out, near)
  local e, take = rec.entity, {}
  for i, c in ipairs(chosen) do
    local entity = things and things[c.n].entity or c.entity
    local of = whose(rec, entity)
    -- (Somebody's by hand, not its own building: the job's result says whose.)
    take[i] = {entity = entity, whose = of ~= "yours" and of ~= "your force's" and of or nil}
  end
  rec.escape = {unit = e.unit_number, surface = e.surface.index, list = take, at = 0, out = out, step = 1, near = near,
    step_near = near and 1 or nil}
  return true
end

-- The points of the tiles from where `run` began to `k`: those where it turns, and the last.
local function way(ground, run, k)
  local path = {}
  while k and k ~= 0 do
    local x, y = walkable.tile(ground, k)
    path[#path + 1] = {x = x + 0.5, y = y + 0.5}
    k = run.seen[k]
  end
  local out = {}
  for i = #path, 1, -1 do
    local a, b, c = path[i + 1], path[i], path[i - 1]
    if not (a and c) or b.x - a.x ~= c.x - b.x or b.y - a.y ~= c.y - b.y then out[#out + 1] = b end
  end
  return out
end

-- What stands of `things`, nearest first: each one's place is asked once.
local function nearest_first(from, things)
  local by = {}
  for _, c in ipairs(things) do
    if c.valid then by[#by + 1] = {c = c, far = util.distance(from, c.position), order = #by} end
  end
  table.sort(by, function(a, b) if a.far ~= b.far then return a.far < b.far end return a.order < b.order end)
  for i, x in ipairs(by) do by[i] = x.c end
  return by
end

-- Why it can't get out of the pocket `look` found: where, and by what.
local function why_stuck(rec, look)
  local box = look.shut.box
  return "I'm shut in at " .. geometry.tiles_text(geometry.box(box[1], box[2], box[3] + 1, box[4] + 1)) .. " by " ..
    named_walls(rec, nearest_first(rec.entity.position, look.walls)) .. (look.held and HELD or STUCK)
end

-- What may be tried: each one, then each two, cheapest first; as lists of places in `list`.
local function sets_of(list)
  local sets, two = {}, {}
  for i = 1, #list do sets[i] = {i} end
  for i = 1, #list do
    for j = i + 1, #list do two[#two + 1] = {i, j, cost = list[i].cost + list[j].cost, order = #two} end
  end
  table.sort(two, function(a, b) if a.cost ~= b.cost then return a.cost < b.cost end return a.order < b.order end)
  for _, p in ipairs(two) do sets[#sets + 1] = {p[1], p[2]} end
  return sets
end

-- What the look does next with a flood that is done. Returns what `start` answers, when it is over.
local function looked(rec, look)
  local ground, run = look.ground, look.run
  if look.stage == "shut" then
    if run.out then return true, nil end
    look.shut = {seen = run.seen, box = run.box}
    look.walls, look.list, look.held = candidates(rec, nearest_first(rec.entity.position, run.touched), 3 * CANDIDATES)
    if #look.walls == 0 then return true, nil end
    look.stage, look.sets, look.at = "choose", sets_of(look.list), 0
  elseif look.stage == "choose" then
    if run.out then
      look.chosen = {}
      for _, i in ipairs(look.sets[look.at]) do look.chosen[#look.chosen + 1] = look.list[i] end
      for _, c in ipairs(look.chosen) do
        if not c.entity.valid then return true, "looking" end
      end
      -- (Up to a tile beside the first of them, inside; then from there to a tile outside, clear of what goes back.)
      look.stage, look.run = "approach", walkable.tiles_from(ground, nil, {beside = look.chosen[1].entity.bounding_box})
      return false
    end
  elseif look.stage == "approach" then
    if not run.found then return true, why_stuck(rec, look) end
    local gone, boxes = {}, {}
    for _, c in ipairs(look.chosen) do
      if not c.entity.valid then return true, "looking" end
      gone[c.unit], boxes[#boxes + 1] = true, c.entity.bounding_box
    end
    look.stage, look.approach = "out", run
    look.run = walkable.tiles_from(ground, gone, {beyond = look.shut.seen, boxes = boxes}, run.found)
    return false
  else
    if not run.found then return true, why_stuck(rec, look) end
    for _, c in ipairs(look.chosen) do
      if not c.entity.valid then return true, "looking" end
    end
    return true, escape(rec, look.chosen, nil, way(ground, run, run.found), way(ground, look.approach, look.approach.found))
  end
  -- (The next of the sets to try.)
  look.at = look.at + 1
  local set = look.sets[look.at]
  if not set then return true, why_stuck(rec, look) end
  local gone = {}
  for _, i in ipairs(set) do gone[look.list[i].unit] = true end
  look.run = walkable.tiles_from(ground, gone)
  return false
end

-- A pocket too wide for the fine ground (a ring round a field): the same question and the same way out, in tiles. "looking"
-- while at it, else as start. A tick floods a share or decides on a flood that is done, never both; the first only begins
-- (the fine look was its work). `M.start` drops a `rec.looking` that was left.
local function far_look(rec)
  local e, look = rec.entity, rec.looking
  engineer.halt(rec)
  if not look then
    look = {unit = e.unit_number, surface = e.surface.index, from = {x = e.position.x, y = e.position.y},
      ground = walkable.ground_of(e, FAR), stage = "shut"}
    look.run = walkable.tiles_from(look.ground)
    rec.looking, look.tick = look, game.tick
    return "looking"
  end
  look.tick = game.tick
  if not look.run.done then
    walkable.tiles_run(look.ground, e, look.run, SHARE)
    return "looking"
  end
  local over, answer = looked(rec, look)
  if not over then return "looking" end
  rec.looking = nil
  return answer
end

-- After the pathfinder said no. nil: not closed in by anything built (the pathfinder's answer is about something else);
-- true: on its way out (`rec.escape`); "looking": ask again next tick; else the reason it can't get out, naming what closes it in.
function M.start(rec)
  local e = rec.entity
  if rec.escape or e.vehicle then return nil end
  -- (A look goes on while it is asked every tick. It may be moved meanwhile, by a belt: the pocket is the same.)
  local look = rec.looking
  if look then
    if look.unit == e.unit_number and look.surface == e.surface.index and game.tick - look.tick <= 1
        and util.distance(e.position, look.from) <= 8 then
      return far_look(rec)
    end
    rec.looking = nil
  end
  local grid = survey(e, false, true)
  local shut = flood(grid)
  if shut.out then return far_look(rec) end
  local touched, numbers = {}, {}
  for n, thing in ipairs(grid.things) do
    if shut.touched[n] and thing.entity then touched[#touched + 1], numbers[thing.entity] = thing.entity, n end
  end
  local walls, list, held = candidates(rec, touched)
  if #walls == 0 then return nil end
  for _, c in ipairs(list) do c.n = numbers[c.entity] end
  local chosen = choose(function(gone) return open(grid, gone) end, list, "n")
  local out = chosen and way_out(grid, chosen, shut.seen)
  if not out then
    table.sort(walls, geometry.nearer(e.position))
    return "I'm shut in by " .. named_walls(rec, walls) .. (held and HELD or STUCK)
  end
  return escape(rec, chosen, grid.things, out)
end

-- Why it can't get out, when it takes the characters standing round it to close it in; else nil.
function M.crowd(rec)
  local e = rec.entity
  if e.vehicle or open(survey(e, true)) or not open(survey(e)) then return nil end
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
      names[#names + 1] = (x.whose and (x.whose .. " ") or "") .. x.saved.name .. " at " .. geometry.short_text(x.saved.position)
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
        build_site.ghost(surface, {name = s.name, position = s.position, direction = s.direction, force = s.force,
          quality = s.quality})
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
  -- (A far one is walked up to first: what is taken down must be within reach.)
  local near = esc.near and esc.near[esc.step_near]
  while near and util.distance(e.position, near) < 0.3 do
    esc.step_near = esc.step_near + 1
    near = esc.near[esc.step_near]
  end
  if near and game.tick - esc.since <= util.DIG_TICKS then
    e.walking_state = {walking = true, direction = util.direction_to(e.position, near)}
    return true
  end
  if esc.near then esc.near, esc.step_near, esc.since = nil, nil, game.tick end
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

-- How far past the box the engineer must be asked to stand: the walk there ends within half a tile of the spot.
local CLEAR = 1
local BESIDE = CLEAR + 0.05

-- Beside the box, straight from where it stands: the nearest of four such spots it can walk straight to and leave straight from
-- afterwards. Nil: none of them; the flood knows more.
local function beside(e, box)
  local p, spots = e.position, {}
  for _, spot in ipairs({{x = box.right_bottom.x + BESIDE, y = p.y}, {x = box.left_top.x - BESIDE, y = p.y},
      {x = p.x, y = box.right_bottom.y + BESIDE}, {x = p.x, y = box.left_top.y - BESIDE}}) do
    spots[#spots + 1] = {spot = spot, far = util.distance(p, spot), order = #spots}
  end
  table.sort(spots, function(a, b) if a.far ~= b.far then return a.far < b.far end return a.order < b.order end)
  for _, s in ipairs(spots) do
    if walkable.straight(e, p, s.spot) and walkable.straight_out(e, s.spot, box) then return s.spot end
  end
end

-- Whether the engineer's body is in the footprint, as the game measures it: its box against the building's. (Boxes that only
-- touch are refused too.)
local function over_it(e, box) return geometry.overlaps(box, geometry.footprint(e.prototype, e.position, 0, 0), -0.01) end

-- Where to stand to put a building over `box`, or nil to stay: the engineer's body is in its footprint, or building from here
-- would close it in. Shut in already, or no way out from anywhere: clear of the footprint all the same, and the escape gets it
-- out. No spot: nil, the game says what it says. Second, true: still in the footprint, ask again from there.
function M.stand(e, box)
  if e.vehicle then return nil end
  local over = over_it(e, box)
  -- (Asked of the game first: straight on, as nearly everywhere, and the ground needn't be read.)
  if not over and walkable.straight_out(e, e.position, box) then return nil end
  if over then
    local spot = beside(e, box)
    if spot then return spot end
  end
  local now = survey(e)
  local grid = walkable.with(now, box)
  if not over and (open(grid) or not open(now)) then return nil end
  -- The nearest point it could stand on now from which the way stays open afterwards.
  local seen, rim = {}, {}
  for i = -N, N do
    for _, k in ipairs({index(i, -N), index(i, N), index(-N, i), index(N, i)}) do
      if not seen[k] and free(grid, k) then seen[k], rim[#rim + 1] = true, k end
    end
  end
  local after = walkable.spread(grid, rim, seen)
  local o = grid.origin
  local function at(k) return {x = o.x + ((k - 1) % SIDE - N) * STEP, y = o.y + (math.floor((k - 1) / SIDE) - N) * STEP} end
  -- The nearest of `list` clear of the box, of those in `among` if given: the first of them in the list.
  local function pick(list, among)
    local best, bd = nil, nil
    for _, k in ipairs(list) do
      local x, y = ((k - 1) % SIDE - N) * STEP, (math.floor((k - 1) / SIDE) - N) * STEP
      if (not bd or x * x + y * y < bd) and (not among or among[k])
          and (o.x + x < box.left_top.x - CLEAR or o.x + x > box.right_bottom.x + CLEAR
            or o.y + y < box.left_top.y - CLEAR or o.y + y > box.right_bottom.y + CLEAR) then
        best, bd = k, x * x + y * y
      end
    end
    return best
  end
  -- Where it can walk to from here, as far as it takes to know about `wanted` (nil: all of it).
  local function reach(wanted)
    local got = {[index(0, 0)] = true}
    walkable.spread(now, {index(0, 0)}, got, wanted)
    return got
  end
  local best = pick(after)
  if best then
    -- (The nearest is nearly always a few steps off, and the flood ends there. Not found, the flood is whole.)
    local reached = reach(best)
    if not reached[best] then best = pick(after, reached) end
  end
  if over and not best then
    local all = {}
    for i = -N, N do for j = -N, N do all[#all + 1] = index(i, j) end end
    local reached = reach()
    best = pick(all, reached)
    if not best then
      -- (So big that no side of it is in the flood's reach: as far out as that goes, and asked again from there.)
      local function deep(p) return math.min(p.x - box.left_top.x, box.right_bottom.x - p.x, p.y - box.left_top.y, box.right_bottom.y - p.y) end
      local least = deep(o) - 1
      for _, k in ipairs(all) do
        local d = reached[k] and deep(at(k))
        if d and d < least then best, least = k, d end
      end
      return best and at(best), best and true or nil
    end
  end
  return best and at(best)
end

return M
