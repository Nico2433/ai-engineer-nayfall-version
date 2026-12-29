-- The spatial layout index (areas, lanes, fluid claims, reservations, part events).
-- Part of goals (facade): this file's functions are installed on the facade table by init(M).

local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local fluid_line = require("scripts.production.fluid_line")
local site = require("scripts.knowledge.site")
local ledger = require("scripts.knowledge.goals_ledger")
local goal_kinds = require("scripts.knowledge.goal_kinds")

local parts = require("scripts.knowledge.parts")
local kits = require("scripts.production.goal_kit")
local copies = require("scripts.core.copy")

local P = {}

function P.init(M)
  -- (The ledger's own, for who asks `goals`.)
  M.list, M.here, M.get = ledger.list, ledger.here, ledger.get
  M.site, M.areas, M.areas_on = ledger.site, ledger.areas, ledger.areas_on
  M.fuel_chest, M.has_loops, M.loop_tower, M.in_farm_area = ledger.fuel_chest, ledger.has_loops, ledger.loop_tower, ledger.in_farm_area

  -- A goal another module made (outposts: goal.outpost): given its id here, its tasks' ids, and put in the ledger.
  function M.add_custom(rec, goal)
    local book = ledger.book(rec.id)
    goal.id = "g" .. book.next
    book.next = book.next + 1
    for _, t in ipairs(goal.tasks) do
      t.id = goal.id .. "/" .. t.kind:lower() .. ":" .. t.target
      t.parent, t.status = goal.id, "AVAILABLE"
    end
    book.list[#book.list + 1] = goal
    M.touch(goal, rec.id)
    return goal
  end

  -- `visit(F)` for each fluid of every owner's fluid lines on `surface` (a name), the cancelled ones only when asked.
  local function each_fluid(surface, cancelled, visit)
    for goal in ledger.each(surface, cancelled) do
      local b = goal.block
      if b and b.fluid then
        for _, F in ipairs(fluid_line.fluids(b)) do visit(F) end
      end
    end
  end

  -- The underground pairs' lanes of every owner's fluid lines on `surface` (a name), not cancelled: {axis, line, lo, hi,
  -- cat}, what a new pair keeps off (a compatible end on the same line within reach would pair with it).
  function M.lanes_on(surface, cancelled, near)
    if near and not cancelled then return M.lanes_near(surface, near) end
    local out = {}
    each_fluid(surface, cancelled, function(F)
      for _, g in ipairs(F.grounds or {}) do
        -- (With `near` ({x0, y0, x1, y1}, tiles): the lanes whose line and span reach it.)
        local x = g.axis == "x"
        if not near or ((x and g.line >= near.y0 and g.line <= near.y1 and g.hi >= near.x0 and g.lo <= near.x1)
            or (not x and g.line >= near.x0 and g.line <= near.x1 and g.hi >= near.y0 and g.lo <= near.y1)) then
          out[#out + 1] = {axis = g.axis, line = g.line, lo = g.lo, hi = g.hi, cat = g.cat, cats = g.cats or {g.cat}}
        end
      end
    end)
    return out
  end

  -- Every owner's fluid lines' claimed tiles on `surface` (fluid_line.claims), not cancelled, as "x,y" keys.
  function M.fluid_claims(surface, cancelled, near)
    if near and not cancelled then return M.claims_near(surface, near) end
    local out = {}
    each_fluid(surface, cancelled, function(F)
      for _, k in ipairs(fluid_line.claims(F, near)) do out[#out + 1] = k end
    end)
    return out
  end

  -- A counter per surface (kept in storage) that moves whenever what goals reserve there does, and the index of those reservations
  -- by chunk (32 tiles), kept in storage and updated in place for the one goal that changed: `touch(goal)` is called whenever a
  -- goal is added, its layout (block, an outpost's boxes, a farm's area) is set or cleared, or it is cancelled; every owner's, every
  -- kind. A search that checks a layout over several calls reads `layout_rev` at each and starts again when it moved; a question
  -- about one place (boxes, fluid claims, pairs' lanes) reads the chunks round it, never every goal on the surface.
  -- idx = {boxes = {chunk = {{g, box}}}, claims = {chunk = {{g, x, y}}}, lanes = {chunk = {lane}}, by_goal = {key = {b = {chunks},
  -- c = {chunks}, l = {chunks}}}}, a goal's key "owner:id".
  local CHUNK = 32

  local function chunk_range(x0, y0, x1, y1)
    return math.floor(x0 / CHUNK), math.floor(y0 / CHUNK), math.floor(x1 / CHUNK), math.floor(y1 / CHUNK)
  end

  -- What a goal reserves, the way areas_on, fluid_claims and lanes_on read it: its boxes, its fluid line's claimed tiles, its pairs' lanes.
  local function goal_parts(goal)
    local boxes, claims, lanes, outlets = ledger.boxes_of(goal), {}, {}, {}
    local b = goal.block
    if b and b.fluid then
      for slot, F in ipairs(fluid_line.fluids(b)) do
        -- (A tank's body and the tiles its connections open onto: what an entity built, turned or removed there changes.)
        if F.outlet then outlets[#outlets + 1] = {slot = slot, boxes = fluid_line.outlet_boxes(F)} end
        for _, k in ipairs(fluid_line.claims(F)) do
          local x, y = k:match("^(-?%d+),(-?%d+)$")
          claims[#claims + 1] = {x = tonumber(x), y = tonumber(y)}
        end
        for _, g in ipairs(F.grounds or {}) do
          lanes[#lanes + 1] = {axis = g.axis, line = g.line, lo = g.lo, hi = g.hi, cat = g.cat, cats = g.cats or {g.cat}}
        end
      end
    end
    return boxes, claims, lanes, outlets
  end

  local function add_entry(index, chunks, c, entry)
    local list = index[c] or {}
    list[#list + 1] = entry
    index[c] = list
    chunks[#chunks + 1] = c
  end

  local function index_goal(idx, key, goal)
    local boxes, claims, lanes, outlets = goal_parts(goal)
    local held = {b = {}, c = {}, l = {}, o = {}}
    for _, out in ipairs(outlets) do
      local x0, y0, x1, y1 = 1e9, 1e9, -1e9, -1e9
      for _, bx in ipairs(out.boxes) do
        x0, y0 = math.min(x0, bx.left_top.x), math.min(y0, bx.left_top.y)
        x1, y1 = math.max(x1, bx.right_bottom.x), math.max(y1, bx.right_bottom.y)
      end
      local cx0, cy0, cx1, cy1 = chunk_range(x0, y0, x1, y1)
      for cx = cx0, cx1 do
        for cy = cy0, cy1 do add_entry(idx.outlets, held.o, cx .. "," .. cy, {g = key, slot = out.slot, boxes = out.boxes}) end
      end
    end
    for _, box in ipairs(boxes) do
      local cx0, cy0, cx1, cy1 = chunk_range(box.left_top.x, box.left_top.y, box.right_bottom.x, box.right_bottom.y)
      for cx = cx0, cx1 do
        for cy = cy0, cy1 do add_entry(idx.boxes, held.b, cx .. "," .. cy, {g = key, box = box}) end
      end
    end
    for _, c in ipairs(claims) do
      add_entry(idx.claims, held.c, math.floor(c.x / CHUNK) .. "," .. math.floor(c.y / CHUNK), {g = key, x = c.x, y = c.y})
    end
    for _, lane in ipairs(lanes) do
      lane.g = key
      local x0, y0, x1, y1
      if lane.axis == "x" then x0, y0, x1, y1 = lane.lo, lane.line, lane.hi, lane.line else x0, y0, x1, y1 = lane.line, lane.lo, lane.line, lane.hi end
      local cx0, cy0, cx1, cy1 = chunk_range(x0, y0, x1, y1)
      for cx = cx0, cx1 do
        for cy = cy0, cy1 do add_entry(idx.lanes, held.l, cx .. "," .. cy, lane) end
      end
    end
    idx.by_goal[key] = held
  end

  local function unindex_goal(idx, key)
    local held = idx.by_goal[key]
    if not held then return end
    for kind, index in pairs({b = idx.boxes, c = idx.claims, l = idx.lanes, o = idx.outlets}) do
      local done = {}
      for _, c in ipairs(held[kind]) do
        if not done[c] then
          done[c] = true
          local keep = {}
          for _, e in ipairs(index[c] or {}) do if e.g ~= key then keep[#keep + 1] = e end end
          index[c] = #keep > 0 and keep or nil
        end
      end
    end
    idx.by_goal[key] = nil
  end

  -- The owner whose ledger holds `goal` (by identity), or nil. Remembered per goal in the runtime (a lookup's answer, not a decision's
  -- input: lost with a load, found again): one walk of the ledgers fills it for every goal, so touches after it cost nothing.
  local OWNERS = setmetatable({}, {__mode = "k"})

  local function owner_of(goal)
    local o = OWNERS[goal]
    if o ~= nil then return o end
    for g, owner in ledger.each(nil, true) do OWNERS[g] = owner end
    return OWNERS[goal]
  end

  -- The index is versioned: a save from before it, or one with another shape (0.2.24's), is dropped and made again.
  local INDEX_VERSION = 5

  local function current(idx)
    return idx and idx.version == INDEX_VERSION and idx.by_goal and idx.boxes and idx.claims and idx.lanes and idx.outlets and idx or nil
  end

  -- `owner`: the ledger's owner when the caller knows it (else looked up).
  -- A cancelled goal holds no search (their cursors can be big) and, with nothing of it standing, no slot of the bus (cells).
  local function drop_work(goal, owner)
    goal.column_search, goal.fluid_search, goal.fluid_cache, goal.row_retries, goal.belt_search, goal.line_search = nil, nil, nil, nil, nil, nil
    local drop = goal_kinds.of(goal).drop
    if drop then drop(goal) end
    if M.bus_release and owner ~= nil then M.bus_release(goal, owner) end
  end

  -- Every way of cancelling a goal ends here.
  function M.touch(goal, owner)
    if goal.status == "CANCELLED" then drop_work(goal, owner) end
    local surface = goal.surface
    if not surface then return end -- (a stand-in goal of a test, with no surface: nothing reserved on any)
    storage.layout_revs = storage.layout_revs or {}
    storage.layout_revs[surface] = (storage.layout_revs[surface] or 0) + 1
    local idx = storage.layout_index and storage.layout_index[surface]
    if not idx then return end -- (made, a few goals a call, by the first question)
    if not current(idx) then storage.layout_index[surface] = nil return end -- (an old shape: dropped, made again)
    if owner ~= nil then OWNERS[goal] = owner end
    local o = owner_of(goal)
    if o == nil then return end
    local key = o .. ":" .. goal.id
    unindex_goal(idx, key)
    if goal.status ~= "CANCELLED" then index_goal(idx, key, goal) end
  end

  -- The revision moves without a goal changing: something a layout must keep clear of appeared (an agricultural tower built).
  function M.bump(surface)
    storage.layout_revs = storage.layout_revs or {}
    storage.layout_revs[surface] = (storage.layout_revs[surface] or 0) + 1
  end

  function M.layout_rev(surface)
    return (storage.layout_revs or {})[surface] or 0
  end

  -- Makes the index of `surface` over several calls with a cursor kept in storage (`idx.owners` the ledgers' owners, sorted, `idx.oi` the
  -- ledger being read, `idx.gi` the next goal in it): at most BUILD_PER_CALL goals are visited a call, no list of them is made. A goal
  -- touched meanwhile is indexed by the touch and indexed again, replacing its entries, if the cursor reaches it later; one added
  -- meanwhile is reached by the cursor (the ledger is read live). True when the index is whole.
  local BUILD_PER_CALL = 6

  -- Goals read per game tick by every caller together (the planners, each build event): past it a call reads none and says not ready, so a
  -- burst of events can't make the whole ledger in one tick. `clock` stands in for game.tick (tests); `force` (layout_index: a caller that
  -- needs it whole now) isn't held to it or counted.
  local BUILD_PER_TICK = 6

  function M.layout_ready(surface, force, clock)
    storage.layout_index = storage.layout_index or {}
    local idx = storage.layout_index[surface]
    if idx and not current(idx) then idx = nil end
    if not idx then
      idx = {version = INDEX_VERSION, boxes = {}, claims = {}, lanes = {}, outlets = {}, by_goal = {}, owners = ledger.owners(), oi = 1, gi = 1}
      storage.layout_index[surface] = idx
    end
    if not idx.owners then return true end
    local now = clock or game.tick
    local work = storage.layout_work
    if not work or work.tick ~= now then work = {tick = now, n = 0}; storage.layout_work = work end
    local n = 0
    while n < BUILD_PER_CALL and (force or work.n < BUILD_PER_TICK) do
      local o = idx.owners[idx.oi]
      if o == nil then idx.owners, idx.oi, idx.gi = nil, nil, nil return true end
      local list = (ledger.peek(o) or {list = {}}).list
      local goal = list[idx.gi]
      if not goal then
        idx.oi, idx.gi = idx.oi + 1, 1
      else
        idx.gi, n = idx.gi + 1, n + 1
        if not force then work.n = work.n + 1 end
        OWNERS[goal] = o
        if goal.surface == surface then
          local key = o .. ":" .. goal.id
          unindex_goal(idx, key)
          if goal.status ~= "CANCELLED" then index_goal(idx, key, goal) end
        end
      end
    end
    return false
  end

  -- Takes goal number `i` out of `owner`'s list. (An index being made counts places in that list: those after it have moved up.)
  function M.take_out(owner, i)
    table.remove(ledger.book(owner).list, i)
    for _, idx in pairs(storage.layout_index or {}) do
      if idx.owners and idx.owners[idx.oi] == owner and idx.gi > i then idx.gi = idx.gi - 1 end
    end
  end

  -- The index, whole: one built in steps (layout_ready) by the planner before it asks; any other caller that finds it unfinished
  -- finishes it at once.
  function M.layout_index(surface)
    while not M.layout_ready(surface, true) do end
    return storage.layout_index[surface]
  end

  -- The reservations' boxes that overlap `area` (a box), from the index: what a layout there must keep clear of.
  function M.areas_near(surface, area)
    local idx = M.layout_index(surface)
    local out, seen = {}, {}
    local cx0, cy0, cx1, cy1 = chunk_range(area.left_top.x, area.left_top.y, area.right_bottom.x, area.right_bottom.y)
    for cx = cx0, cx1 do
      for cy = cy0, cy1 do
        for _, e in ipairs(idx.boxes[cx .. "," .. cy] or {}) do
          local a = e.box
          if not seen[a] then
            seen[a] = true
            if geometry.overlaps(a, area) then
              out[#out + 1] = a
            end
          end
        end
      end
    end
    return out
  end

  -- The goal reservation a ghost's footprint `foot` runs into, as `rec` may hear of it, or nil. Read live from the index (only the
  -- chunks under `foot`). Goal ids are per engineer: an id is only given for rec's own goal (the one it can cancel); a goal of the same
  -- owner's other engineer is named by that engineer, item and area; another owner's by nothing. When several overlap, the one rec has
  -- least say over comes first (cancelling its own wouldn't free the spot).
  -- `own` (a goal id of rec's): the goal the ghost is being built for. A goal's own ground is never in its own way.
  -- Returns {key, goal = id|nil, item, engineer = number|nil, area = {x0, y0, x1, y1}|nil, why}.
  function M.reservation(rec, surface, foot, own)
    local mine = own and (rec.id .. ":" .. own)
    local idx = M.layout_index(surface)
    local best, best_rank, best_box
    local cx0, cy0, cx1, cy1 = chunk_range(foot.left_top.x, foot.left_top.y, foot.right_bottom.x, foot.right_bottom.y)
    for cx = cx0, cx1 do
      for cy = cy0, cy1 do
        for _, e in ipairs(idx.boxes[cx .. "," .. cy] or {}) do
          if e.g ~= mine and site.overlaps(foot, e.box) then
            local id = tonumber(e.g:match("^(-?%d+):"))
            local other = storage.engineers and storage.engineers[id]
            local rank = id == rec.id and 3 or (other and other.owner == rec.owner) and 2 or 1
            if not best or rank < best_rank or (rank == best_rank and e.g < best) then best, best_rank, best_box = e.g, rank, e.box end
          end
        end
      end
    end
    if not best then return nil end
    local why = "in an area reserved for a goal"
    if best_rank == 1 then return {key = "other", why = why .. " of another player's engineer"} end
    local id, goal_id = best:match("^(-?%d+):(.+)$")
    id = tonumber(id)
    local goal = M.get(id, goal_id)
    local a = {x0 = math.floor(best_box.left_top.x), y0 = math.floor(best_box.left_top.y),
      x1 = math.ceil(best_box.right_bottom.x), y1 = math.ceil(best_box.right_bottom.y)}
    local out = {key = best, item = goal and goal.item, area = a}
    local who
    if best_rank == 3 then
      out.goal, who = goal_id, ": your goal " .. goal_id
    else
      out.engineer = storage.engineers[id].number
      who = " of engineer #" .. tostring(out.engineer) .. " (not one of your goals)"
    end
    -- (No coordinates in the words: build_ghosts groups what it skipped by them, and a goal can have many boxes.)
    out.why = why .. who .. (out.item and (" (" .. out.item .. ")") or "")
    return out
  end

  -- The claims of every owner's fluid lines inside `near` ({x0, y0, x1, y1}, tiles), as "x,y" keys, from the index.
  function M.claims_near(surface, near)
    local idx = M.layout_index(surface)
    local out = {}
    local cx0, cy0, cx1, cy1 = chunk_range(near.x0, near.y0, near.x1, near.y1)
    for cx = cx0, cx1 do
      for cy = cy0, cy1 do
        for _, c in ipairs(idx.claims[cx .. "," .. cy] or {}) do
          if c.x >= near.x0 and c.x <= near.x1 and c.y >= near.y0 and c.y <= near.y1 then out[#out + 1] = c.x .. "," .. c.y end
        end
      end
    end
    return out
  end

  -- The lanes of every owner's pairs whose line and span reach `near`, from the index.
  function M.lanes_near(surface, near)
    local idx = M.layout_index(surface)
    local out, seen = {}, {}
    local cx0, cy0, cx1, cy1 = chunk_range(near.x0, near.y0, near.x1, near.y1)
    for cx = cx0, cx1 do
      for cy = cy0, cy1 do
        for _, g in ipairs(idx.lanes[cx .. "," .. cy] or {}) do
          if not seen[g] then
            seen[g] = true
            local x = g.axis == "x"
            if (x and g.line >= near.y0 and g.line <= near.y1 and g.hi >= near.x0 and g.lo <= near.x1)
                or (not x and g.line >= near.x0 and g.line <= near.x1 and g.hi >= near.y0 and g.lo <= near.y1) then
              out[#out + 1] = g
            end
          end
        end
      end
    end
    return out
  end

  -- A part the engineer built (jobs' place, control.lua's on_placed): when it's a part of one of the owner's fluid
  -- lines, bound to it by unit number (fluid_line.bound).
  function M.part_placed(rec, entity)
    if not (entity and entity.valid) then return end
    for _, goal in ipairs(ledger.book(rec.id).list) do
      local b = goal.block
      if b and b.fluid and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name then
        for _, F in ipairs(fluid_line.fluids(b)) do
          if fluid_line.bound(F, kits.of(b), entity) then parts.bind(rec.id, goal, entity) end
        end
      end
    end
  end

  -- parts.lua tells the line what a player took out: its own record (`F.removed`, what its repairs and diagnosis
  -- read) follows.
  function M.part_taken(goal, part)
    local b = goal.block
    local F = b and b.fluid
    if not F then return end
    F.removed = F.removed or {}
    local key = fluid_line.part_key(part.name, part)
    F.removed[key] = true
    if F.units then F.units[key] = nil end
    goal.evaluated = nil
  end

  -- A save from before: every building of the engineer's on a spot of a line is that line's part, whether or not the
  -- line bound it then.
  function M.parts_adopt(owner, goal, built)
    local b = goal.block
    if not (b and b.fluid) then return end
    for _, entity in pairs(built) do
      if entity.valid and entity.surface.name == goal.surface then
        for _, F in ipairs(fluid_line.fluids(b)) do
          if fluid_line.part_spot(F, kits.of(b), {name = entity.name, position = entity.position}) then parts.bind(owner, goal, entity) end
        end
      end
    end
  end

  -- `entity` was built on the spot of `part` (parts.lua). Another tier of it (the same fast-replace group) takes over the
  -- record the line looks the part up by. True: the line still counts that spot as removed (what a player put there
  -- didn't pass fluid_line.restored's safety test).
  function M.part_built(goal, entity, part)
    local F = goal.block and goal.block.fluid
    local group = prototypes.entity[part.name].fast_replaceable_group
    -- (An upgrade of quality only keeps the name: the unit and the quality are what changed.)
    local upgraded = part.name ~= entity.name and group and group == entity.prototype.fast_replaceable_group
      or part.name == entity.name and part.quality and part.quality ~= entity.quality.name
    if F and upgraded then
      local spot = "@" .. math.floor(part.x) .. "," .. math.floor(part.y)
      for _, f in ipairs(fluid_line.fluids(goal.block)) do
        for _, record in ipairs({f.removed or {}, f.units or {}}) do
          for key in pairs(record) do
            if key:sub(-#spot) == spot then
              if f.removed then f.removed[key] = nil end
              if f.units then f.units[key] = entity.unit_number end
            end
          end
        end
      end
    end
    return F and F.removed and F.removed[fluid_line.part_key(entity.name, entity.position)] == true or false
  end

  function M.parts_restored(goal)
    local F = goal.block and goal.block.fluid
    for k in pairs(F and F.removed or {}) do F.removed[k] = nil end
  end

  -- Right before the engineer creates a part of a fluid line (jobs' place, `guard` carried by the place step): the goal is
  -- still its owner's and running, and the part is still safe to put there (fluid_line.safe_part: not removed by the owner,
  -- nothing foreign at the spot, no foreign endpoint in a pair's lane, no other network's pipe beside a pipe). True, or false
  -- and why (a reason).
  function M.place_guard(rec, guard)
    -- (A guard saved by 0.2.40 names its engineer `owner`: its key is the migrated id.)
    local goal = M.get(guard.engineer or guard.owner, guard.goal)
    local b = goal and goal.block
    if not (b and b.fluid) or goal.status == "CANCELLED" then return false, {code = "goal_gone"} end
    if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return false, {code = "goal_stopped", status = goal.status} end
    local e = rec.entity
    return fluid_line.safe_part(e.surface, e.force, b, guard.kind, guard.name, {x = guard.x, y = guard.y}, guard.gi, guard.slot)
  end

  -- A part a player built by hand (control.lua's on_built_entity): when it is the same part as one of that player's own fluid
  -- lines has at that spot (a mined or lost one put back as planned, and safe: fluid_line.restored), it is bound to the line
  -- and the owner's removal there is cleared. Only the owner's own goals: another player's building is nobody's part.
  function M.part_rebuilt(entity, player_index)
    if not (entity and entity.valid and player_index) then return end
    for _, id in ipairs(util.engineer_ids(player_index)) do
      local book = ledger.peek(id)
      for _, goal in ipairs(book and book.list or {}) do
        local b = goal.block
        if b and b.fluid and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name and fluid_line.restored(b, entity) then
          goal.evaluated = nil
        end
      end
    end
  end

  -- Something was built, removed or turned (control.lua's events): the baselines of the tanks whose body or connection tiles it covers are dropped
  -- (fluid_line.outlet_boxes; the entity's own bounding box against those boxes, not a distance between centers). Only the outlets in the
  -- chunks it covers are looked at, from the layout index (`idx.outlets`). While the index is being made (a save from before it, or one with
  -- another version) each event moves it on a few goals and drops every baseline on the surface instead (the epoch), so nothing counts
  -- on a stale one.
  -- True when a goal on the surface has a fluid line (the only layouts with outlets to watch).
  local function has_fluid_goal(surface)
    for goal in ledger.each(surface, true) do
      if goal.block and goal.block.fluid then return true end
    end
    return false
  end

  function M.outlet_event(entity)
    if not (entity and entity.valid) then return end
    local surface = entity.surface.name
    -- (No fluid line on the surface: no tank to rebaseline and no epoch that anything reads; the planners make the index when they ask.
    -- Not filtered by the entity's type: anything can stand where a layout needs room.)
    if not has_fluid_goal(surface) then return end
    local idx = storage.layout_index and storage.layout_index[surface]
    if not (current(idx) and not idx.owners) then
      storage.outlet_epoch = storage.outlet_epoch or {}
      storage.outlet_epoch[surface] = (storage.outlet_epoch[surface] or 0) + 1
      M.layout_ready(surface)
      return
    end
    local bb = entity.bounding_box
    local cx0, cy0, cx1, cy1 = chunk_range(bb.left_top.x - 0.5, bb.left_top.y - 0.5, bb.right_bottom.x + 0.5, bb.right_bottom.y + 0.5)
    local seen = {}
    for cx = cx0, cx1 do
      for cy = cy0, cy1 do
        for _, e in ipairs(idx.outlets[cx .. "," .. cy] or {}) do
          if not seen[e] then
            seen[e] = true
            for _, box in ipairs(e.boxes) do
              if geometry.overlaps(bb, box, 0.05) then
                local owner, id = e.g:match("^(%-?%d+):(.+)$")
                local goal = owner and M.get(tonumber(owner), id)
                local F = goal and goal.block and goal.block.fluid and fluid_line.fluids(goal.block)[e.slot]
                if F and F.outlet then F.outlet.last, F.outlet.dirty = nil, true end
                break
              end
            end
          end
        end
      end
    end
  end

  -- An engineer removed: its farms' wood arms, which stay in the world, are switched back on, and what its goals reserved is free: the
  -- index is made again and every surface's revision moves, so no cached box of its plans is believed.
  function M.forget_engineer(rec)
    for _, goal in ipairs(ledger.book(rec.id).list) do
      goal_kinds.release(goal)
    end
    storage.layout_index = nil
    for _, surface in pairs(game.surfaces) do M.bump(surface.name) end
  end

  -- A surface called otherwise: the goals' keys have its name in them.
  function M.rename_surface(old, new)
    for goal in ledger.each(nil, true) do
      goal.key = goal.key and goal.key:gsub("[^:]+", function(part)
        local name, tag = part:match("^([^#]*)(.*)$")
        return name == old and new .. tag or part
      end)
    end
  end

  local function old_parts(x) x.kit = x.kit or copies.shallow(kits.VANILLA) end

  -- A save from before this version: the index is dropped (made again, stepped), and a baseline of the old shape (a number) is dropped
  -- with the tanks marked as needing a new one. `from`: the version it was saved with. Until 0.2.79 keep-busy left alone what the owner had
  -- cancelled a goal for, by who had asked for it: the mark it goes by since is put on those. Every release from 0.2.80 on writes the mark,
  -- and so did the test builds numbered 0.3.0 before it: a save that carries one already is left as it is. A blocked goal saved with only the words of why gets the
  -- list of kinds (M.blocked) read off them, this once.
  function M.migrate(from)
    storage.layout_index = nil
    local unmarked = from and helpers.compare_versions(from, "0.2.80") < 0
    for goal in ledger.each(nil, true) do
      if goal.owner_cancelled then unmarked = false end
    end
    for goal in ledger.each(nil, true) do
      if unmarked and goal.status == "CANCELLED" and goal.origin == "PLAYER" and not goal.replaced then goal.owner_cancelled = true end
      if goal.status == "BLOCKED" and goal.reason and not goal.blockers then
        goal.blockers = {}
        for code in goal.reason:gmatch("(%u[%u_]+): ") do goal.blockers[#goal.blockers + 1] = {code = code} end
      end
      local b = goal.block
      -- (A mall or column planned before it chose its parts for the planet: stuck with nothing of it up, it is planned anew, M.replan_tick.)
      if from and helpers.compare_versions(from, "0.2.80") < 0 and b and not (b.placed or b.belt or b.direct or b.fluid or goal.hung)
          and (goal.kind == "mall" or goal.kind == "automate") and goal.status ~= "CANCELLED" then goal.old_plan = true end
      -- (What has a plan of its own, a block, a line's or a fluid line's, was planned with them; so was an outpost.)
      if b then old_parts(goal) b.kit = b.kit or goal.kit end
      if goal.line then old_parts(goal) end
      if goal.fluid then old_parts(goal) end
      if goal.outpost then old_parts(goal.outpost) end
      -- (A fluid row's further blocks have their own, and so does the block a search still under way is adding to.)
      local S = goal.fluid_search and goal.fluid_search.row
      for _, root in pairs({b, S and S.block}) do
        if root.fluid then
          for _, sb in ipairs(fluid_line.slot_blocks(root)) do sb.kit = sb.kit or goal.kit end
        end
      end
      for _, F in ipairs(b and b.fluid and fluid_line.fluids(b) or {}) do
        if F.outlet and type(F.outlet.last) ~= "table" then F.outlet.last, F.outlet.dirty = nil, true end
      end
    end
  end
end

return P
