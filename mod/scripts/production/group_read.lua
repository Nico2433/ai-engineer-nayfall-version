-- A standing group as production/block_check.lua reads a block (docs/plans/improve.md, pass 1), whoever built it. It only
-- looks. From the machine or drill nearest a point: what it is connected to by inserters and by belts (who it hands items
-- to and gets them from), no further than GAP belt tiles past the last of them, never through a splitter. What crosses
-- that edge is the group's inputs ("sources"). Drills are a group of their own: to machines they are outside.
-- `start` then `step` once a tick until true; the state is plain data and entities, so it can wait in the save.
local sorted = require("scripts.core.sorted")
local group = require("scripts.core.group")
local F = require("scripts.production.block_facts")

local M = {}

local NEAR = 8 -- tiles from the point to the group
local REACH = 48 -- tiles from the first machine that are looked at, each way
local GAP = 8 -- belt tiles walked past the last machine of the group
local MAX_MACHINES = 100
local CELL = 24 -- tiles of a slice of the area looked at a step
local INDEXED, GROWN, LAID = 150, 2, 40 -- entities indexed, members followed and entities read a step

local MAKERS = {["assembling-machine"] = true, furnace = true, ["mining-drill"] = true}
local TYPES = {"assembling-machine", "furnace", "mining-drill", "inserter", "transport-belt", "underground-belt", "splitter",
  "container", "logistic-container", "lab"}
local BELT = {["transport-belt"] = true, ["underground-belt"] = true}

local function key(x, y) return math.floor(x) * 131072 + math.floor(y) end

local function at(s, p) return s.grid[key(p.x, p.y)] end

-- What `m` makes: an item name, or nil. A drill: what it mines.
local function product(m)
  if m.type == "mining-drill" then
    local target = m.mining_target
    local mined = target and target.prototype.mineable_properties.products
    return mined and mined[1] and mined[1].name or nil
  end
  return group.product(m)
end

local function ingredients(m)
  local out = {}
  local recipe = m.type ~= "mining-drill" and group.recipe_of(m)
  for _, i in ipairs(recipe and recipe.ingredients or {}) do out[i.name] = true end
  return out
end

function M.start(surface, force, position)
  return {stage = "seed", surface = surface, force = force, position = position}
end

local stages = {}

function stages.seed(s)
  local seed = group.nearest(s.surface, s.position, NEAR, {force = s.force, type = {"assembling-machine", "furnace", "mining-drill"}},
    function(c) return product(c) ~= nil end)
  if not seed then
    s.why = "no machine or drill making anything within " .. NEAR .. " tiles of there"
    return
  end
  s.seed = seed
  s.stage = "find"
end

function stages.find(s)
  -- (A slice a step: the whole area of a belt-laid base took 12 ms at once.)
  if not s.found then s.found, s.listed, s.cell = {}, {}, 0 end
  local side = 2 * REACH / CELL
  local p = s.seed.position
  local x, y = p.x - REACH + CELL * (s.cell % side), p.y - REACH + CELL * math.floor(s.cell / side)
  for _, e in ipairs(s.surface.find_entities_filtered{area = {{x, y}, {x + CELL, y + CELL}}, force = s.force, type = TYPES}) do
    if not s.listed[e.unit_number] then s.listed[e.unit_number] = true s.found[#s.found + 1] = e end
  end
  s.cell = s.cell + 1
  if s.cell < side * side then return end
  s.listed = nil
  s.grid, s.at, s.inserters, s.dropping = {}, 1, {}, {}
  s.stage = "index"
end

function stages.index(s)
  for i = s.at, math.min(#s.found, s.at + INDEXED - 1) do
    local e = s.found[i]
    if e.valid then
      local box = e.bounding_box
      for x = math.floor(box.left_top.x), math.floor(box.right_bottom.x - 0.01) do
        for y = math.floor(box.left_top.y), math.floor(box.right_bottom.y - 0.01) do s.grid[key(x, y)] = e end
      end
    end
  end
  s.at = s.at + INDEXED
  if s.at > #s.found then s.at, s.stage = 1, "link" end
end

-- Which inserter takes from and gives to what: s.takes and s.gives by unit number.
function stages.link(s)
  s.takes, s.gives = s.takes or {}, s.gives or {}
  local function note(map, entity, inserter)
    if not entity then return end
    local list = map[entity.unit_number]
    if not list then list = {} map[entity.unit_number] = list end
    list[#list + 1] = inserter
  end
  for i = s.at, math.min(#s.found, s.at + INDEXED - 1) do
    local e = s.found[i]
    if e.valid and e.type == "inserter" then
      local from, to = at(s, e.pickup_position), at(s, e.drop_position)
      local link = {e = e, from = from, to = to}
      s.inserters[e.unit_number] = link
      note(s.takes, from, link)
      note(s.gives, to, link)
    elseif e.valid and e.type == "mining-drill" then
      local to = at(s, e.drop_position)
      note(s.dropping, to, e)
    end
  end
  s.at = s.at + INDEXED
  if s.at <= #s.found then return end
  s.members, s.member, s.queue, s.head, s.belts = {}, {}, {}, 1, {}
  s.drills = s.seed.type == "mining-drill"
  s.stage = "grow"
end

local function add(s, m)
  if not (m and m.valid and MAKERS[m.type]) or s.member[m.unit_number] then return end
  if (m.type == "mining-drill") ~= s.drills or not product(m) then return end
  s.member[m.unit_number] = true
  s.members[#s.members + 1] = m
  s.queue[#s.queue + 1] = m
end

local function ahead(b)
  if b.type == "underground-belt" and b.belt_to_ground_type == "input" then
    local out = b.underground_belt_neighbour
    return {out}
  end
  return b.belt_neighbours.outputs
end

local function behind(b)
  if b.type == "underground-belt" and b.belt_to_ground_type == "output" then
    local from = b.underground_belt_neighbour
    return {from}
  end
  return b.belt_neighbours.inputs
end

-- Walks the belts from `start` one way, at most GAP tiles past the last one `visit` found something at; every belt
-- walked is the group's.
local function walk(s, start, next_of, visit)
  if not (start and BELT[start.type]) then return end
  local queue, head, seen = {{start, 0}}, 1, {[start.unit_number] = true}
  while queue[head] do
    local b, far = queue[head][1], queue[head][2]
    head = head + 1
    s.belts[b.unit_number] = b
    if visit(b) then far = 0 end
    if far < GAP then
      for _, n in ipairs(next_of(b)) do
        if BELT[n.type] and not seen[n.unit_number] then
          seen[n.unit_number] = true
          queue[#queue + 1] = {n, far + 1}
        end
      end
    end
  end
end

-- What drops onto belt `b`: the makers, by inserter or themselves (drills).
local function droppers(s, b)
  local out = {}
  for _, link in ipairs(s.gives[b.unit_number] or {}) do
    if link.from and link.from.valid and MAKERS[link.from.type] then out[#out + 1] = link.from end
  end
  for _, d in ipairs(s.dropping[b.unit_number] or {}) do out[#out + 1] = d end
  return out
end

-- Member `m`'s product onto the belt at `b`: whoever takes it further on, and whoever else puts the same on it.
local function follow_out(s, m, b)
  local made = product(m)
  local function together(belt)
    local found = false
    for _, other in ipairs(droppers(s, belt)) do
      if other.valid and product(other) == made then add(s, other) found = true end
    end
    return found
  end
  walk(s, b, ahead, function(belt)
    local found = together(belt)
    for _, link in ipairs(s.takes[belt.unit_number] or {}) do
      local to = link.to
      if to and to.valid and MAKERS[to.type] and ingredients(to)[made] then add(s, to) found = true end
    end
    return found
  end)
  walk(s, b, behind, together)
end

-- Member `m`'s ingredient off the belt at `b`: who further back puts it on.
local function follow_in(s, m, b)
  local wanted = ingredients(m)
  walk(s, b, behind, function(belt)
    local found = false
    for _, other in ipairs(droppers(s, belt)) do
      if other.valid and wanted[product(other) or ""] then add(s, other) found = true end
    end
    return found
  end)
end

function stages.grow(s)
  if s.head == 1 and not s.queue[1] then add(s, s.seed) end
  for _ = 1, GROWN do
    local m = s.queue[s.head]
    if not m then break end
    s.head = s.head + 1
    for _, link in ipairs(s.takes[m.unit_number] or {}) do
      local to = link.to
      if to and to.valid then
        if MAKERS[to.type] then add(s, to) elseif BELT[to.type] then follow_out(s, m, to) end
      end
    end
    for _, link in ipairs(s.gives[m.unit_number] or {}) do
      local from = link.from
      if from and from.valid then
        if MAKERS[from.type] then add(s, from) elseif BELT[from.type] then follow_in(s, m, from) end
      end
    end
    if m.type == "mining-drill" then
      local to = at(s, m.drop_position)
      if to and BELT[to.type] then follow_out(s, m, to) end
    end
    if #s.members > MAX_MACHINES then
      s.why = "more than " .. MAX_MACHINES .. " machines hang together there; point at a smaller part"
      return
    end
  end
  if s.queue[s.head] then return end
  s.stage = "goal"
end

-- The product asked about: one no member takes, the first met going on from the seed.
function stages.goal(s)
  local used = {}
  for _, m in ipairs(s.members) do
    for name in pairs(ingredients(m)) do used[name] = true end
  end
  local taker = {} -- item -> the first member's product made from it
  for _, m in ipairs(s.members) do
    for name in pairs(ingredients(m)) do taker[name] = taker[name] or product(m) end
  end
  local goal, seen = product(s.seed), {}
  while used[goal] and taker[goal] and not seen[goal] do
    seen[goal] = true
    goal = taker[goal]
  end
  s.goal = goal
  s.stage = s.drills and "done" or "lay"
end

-- The entities of the block: members, the inserters at them, the chests those use and the belts walked.
function stages.lay(s)
  if not s.list then
    local list, seen, links = {}, {}, {}
    local function put(e)
      if e and e.valid and not seen[e.unit_number] then seen[e.unit_number] = true list[#list + 1] = e end
    end
    for _, m in ipairs(s.members) do
      put(m)
      for _, map in ipairs({s.takes, s.gives}) do
        for _, link in ipairs(map[m.unit_number] or {}) do links[#links + 1] = link end
      end
    end
    for _, link in ipairs(links) do
      put(link.e)
      for _, e in ipairs({link.from, link.to}) do
        if e and e.valid and (e.type == "container" or e.type == "logistic-container") then put(e) end
        if e and e.valid and BELT[e.type] then s.belts[e.unit_number] = e end
      end
    end
    for _, unit in ipairs(sorted.keys(s.belts)) do put(s.belts[unit]) end
    local o
    for _, e in ipairs(list) do
      local lt = e.bounding_box.left_top
      local x, y = math.floor(lt.x), math.floor(lt.y)
      o = o and {x = math.min(o.x, x), y = math.min(o.y, y)} or {x = x, y = y}
    end
    s.list, s.o, s.at = list, o, 1
    s.block = {goal = s.goal, entities = {}, sources = {}, both_lanes = true}
    s.real = {} -- the standing entity of each of block.entities
    return
  end
  for i = s.at, math.min(#s.list, s.at + LAID - 1) do
    local e = s.list[i]
    if e.valid then
      local out
      if MAKERS[e.type] then
        local recipe = group.recipe_of(e)
        local item = product(e)
        if recipe and item then
          local w, h = e.prototype.tile_width, e.prototype.tile_height
          out = {kind = "machine", x = math.floor(e.position.x - w / 2 + 0.5) - s.o.x, y = math.floor(e.position.y - h / 2 + 0.5) - s.o.y,
            dir = 0, w = w, h = h, item = item, step = F.step(item, recipe.name, e.name, e.force)}
          -- (The entity's own speed, modules and beacons in.)
          out.step.per_s = e.crafting_speed / recipe.prototype.energy
        end
      else out = F.entity(e, s.o) end
      if out then
        local n = #s.block.entities + 1
        s.block.entities[n], s.real[n] = out, e
      end
    end
  end
  s.at = s.at + LAID
  if s.at > #s.list then s.stage = "sources" end
end

-- Where the group's inputs come in: each belt nothing of the group's belts feeds, with the item its takers there want
-- and no member makes.
function stages.sources(s)
  local made = {}
  for _, m in ipairs(s.members) do made[product(m)] = true end
  for _, unit in ipairs(sorted.keys(s.belts)) do
    local b = s.belts[unit]
    local fed = false
    if b.valid then
      for _, n in ipairs(behind(b)) do fed = fed or s.belts[n.unit_number] ~= nil end
    end
    if b.valid and not fed then
      -- (What the members that take off the belts from here on need from outside.)
      local wanted, queue, head, seen = {}, {b}, 1, {[unit] = true}
      while queue[head] do
        local belt = queue[head]
        head = head + 1
        for _, link in ipairs(s.takes[belt.unit_number] or {}) do
          if link.to and link.to.valid and s.member[link.to.unit_number] then
            for name in pairs(ingredients(link.to)) do
              if not made[name] then wanted[name] = true end
            end
          end
        end
        for _, n in ipairs(ahead(belt)) do
          if s.belts[n.unit_number] and not seen[n.unit_number] then seen[n.unit_number] = true queue[#queue + 1] = n end
        end
      end
      local names = sorted.keys(wanted)
      if names[1] then
        -- (What lies on each lane, from here on, says what comes on it: a belt may carry one thing on each.)
        local on, found = {}, {}
        for lane = 1, 2 do
          for _, belt in ipairs(queue) do
            if not on[lane] then
              for _, stack in ipairs(belt.get_transport_line(lane).get_contents()) do
                if wanted[stack.name] then on[lane], found[stack.name] = stack.name, true break end
              end
            end
          end
        end
        local p = b.position
        local x, y = math.floor(p.x) - s.o.x, math.floor(p.y) - s.o.y
        for lane = 1, 2 do
          -- (An empty lane of a belt that wants one thing, found on neither: it would come on either.)
          local item = on[lane] or (#names == 1 and not found[names[1]] and names[1]) or nil
          if item then s.block.sources[#s.block.sources + 1] = {x = x, y = y, lane = lane, item = item} end
        end
      end
    end
  end
  s.stage = "done"
end

-- Goes on a step; true once there is nothing more: s.why (it couldn't), or s.members, s.goal and (not for drills)
-- s.block with s.real.
function M.step(s)
  if s.why or s.stage == "done" then return true end
  if s.seed and not s.seed.valid then s.why = "what was there is gone" return true end
  stages[s.stage](s)
  return s.why ~= nil or s.stage == "done"
end

M.product, M.ingredients = product, ingredients

return M
