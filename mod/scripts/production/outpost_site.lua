-- The stepped site search (scan, flood, rank), leak checks, finishing the layout, and M.step.
-- Part of outpost (facade): this file's functions are installed on the facade table by init(M, shared).

local enemies = require("scripts.core.enemies")
local poles = require("scripts.knowledge.poles")
local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local fluid_line = require("scripts.production.fluid_line")
local frame = require("scripts.core.frame")
local layout = require("scripts.core.layout")
local kits = require("scripts.production.goal_kit")

local P = {}

function P.init(M, shared)
  local BOX = shared.BOX
  local CHEAP = shared.CHEAP
  local CORNERS = shared.CORNERS
  local FITS = shared.FITS
  local FLOOD = shared.FLOOD
  local KEEP = shared.KEEP
  local MAXLEN = shared.MAXLEN
  local ORDER = shared.ORDER
  local OUTPOST_UNITS = shared.OUTPOST_UNITS
  local PICK = shared.PICK
  local SKIP = shared.SKIP
  local WINDOW = shared.WINDOW
  local assemble = shared.assemble
  local choose_poles = shared.choose_poles
  local drill_stage = shared.drill_stage
  local entity_of = shared.entity_of
  local item_for = shared.item_for
  local key = shared.key
  local kit_stage = shared.kit_stage
  local link_poles = shared.link_poles
  local join_poles = shared.join_poles
  local no = shared.no
  local origin = shared.origin
  local overlaps = shared.overlaps
  local pick_stage = shared.pick_stage
  local seed_step = shared.seed_step
  local to_burner = shared.to_burner
  local unkey = shared.unkey

  ---------------------------------------------------------------------------
  -- The stepped search

  local function stage_scan(rec, goal, S)
    local O = goal.outpost
    local surface = rec.entity.surface
    local b = S.boxes[S.bi]
    local area = {{b[1], b[2]}, {b[1] + BOX, b[2] + BOX}}
    for _, r in ipairs(surface.find_entities_filtered{area = area, type = "resource"}) do
      local x, y = math.floor(r.position.x), math.floor(r.position.y)
      if r.name == O.resource then S.ore[key(x, y)] = r.amount else S.foreign[key(x, y)] = true end
    end
    for _, x in ipairs(surface.find_entities_filtered{area = area, type = util.PASSABLE, invert = true}) do
      local bb = x.bounding_box
      for tx = math.floor(bb.left_top.x + 0.01), math.ceil(bb.right_bottom.x - 0.01) - 1 do
        for ty = math.floor(bb.left_top.y + 0.01), math.ceil(bb.right_bottom.y - 0.01) - 1 do S.blocked[key(tx, ty)] = true end
      end
    end
    S.bi = S.bi + 1
    if S.bi > #S.boxes then S.stage = "flood" end
  end

  local function stage_flood(S)
    local budget = FLOOD
    local head = S.head
    local q = S.queue
    while head <= #q and budget > 0 do
      local k = q[head]
      head = head + 1
      local x, y = unkey(k)
      budget = budget - 1
      for dx = -1, 1 do
        for dy = -1, 1 do
          local nk = key(x + dx, y + dy)
          if S.ore[nk] and not S.patch[nk] then S.patch[nk] = true; S.size = S.size + 1; q[#q + 1] = nk end
        end
      end
    end
    S.head = head
    if head > #q then
      -- (Tiles of the resource not in the patch: another patch, in the way of a drill's area as another resource is.)
      for k in pairs(S.ore) do
        if not S.patch[k] then S.foreign[k] = true end
      end
      S.stage, S.oi, S.bk, S.bmax = "order", 1, {}, 0
    end
  end

  -- The patch's tiles by squared distance from the seed (buckets, a share of them a call: no sort of the whole patch)...
  local function stage_order(S)
    local q, sx, sy = S.queue, S.seed.x + 0.5, S.seed.y + 0.5
    local budget = ORDER
    while S.oi <= #q and budget > 0 do
      local x, y = unkey(q[S.oi])
      S.oi, budget = S.oi + 1, budget - 1
      local d = math.floor((x + 0.5 - sx) ^ 2 + (y + 0.5 - sy) ^ 2)
      local b = S.bk[d]
      if not b then b = {}; S.bk[d] = b end
      b[#b + 1] = x
      b[#b + 1] = y
      if d > S.bmax then S.bmax = d end
    end
    if S.oi > #q then S.stage, S.pd, S.list = "pick", 0, {} end
  end

  -- ...then read nearest first (each bucket by position) until CORNERS tiles: the corners tried, nearest the seed first.
  local function stage_pick(S, O)
    local reads = 0
    while S.pd <= S.bmax and #S.list < CORNERS and reads < PICK do
      local b = S.bk[S.pd]
      S.pd, reads = S.pd + 1, reads + 1
      if b then
        local tiles = {}
        for i = 1, #b, 2 do tiles[#tiles + 1] = {x = b[i], y = b[i + 1]} end
        table.sort(tiles, function(a, c) if a.x ~= c.x then return a.x < c.x end return a.y < c.y end)
        for _, t in ipairs(tiles) do
          if #S.list < CORNERS then S.list[#S.list + 1] = t end
        end
      end
    end
    if S.pd > S.bmax or #S.list >= CORNERS then
      S.bk = nil
      S.stage = "rank"
      S.i, S.f, S.cands = 1, 1, {}
      S.need_avoid = true
      S.phase = O.whole and 2 or 1
    end
  end

  -- Whether a drill centred at map (cx, cy) can stand: nothing built on its footprint, ore of the patch in its mining
  -- area and nothing else of any resource or other patch there (nor off the scanned window), the ore enough to last.
  -- The ore amount, or nil.
  local function usable(O, S, cx, cy)
    local w = O.w
    local fx = math.floor(cx - w / 2 + 0.01)
    local fy = math.floor(cy - w / 2 + 0.01)
    for x = fx, fx + w - 1 do
      for y = fy, fy + w - 1 do if S.blocked[key(x, y)] then return nil end end
    end
    local r = O.drill.radius
    local x0, x1, y0, y1 = math.floor(cx - r), math.floor(cx + r), math.floor(cy - r), math.floor(cy + r)
    if x0 < S.x0 or y0 < S.y0 or x1 >= S.x1 or y1 >= S.y1 then return nil end
    local n, amount = 0, 0
    for x = x0, x1 do
      for y = y0, y1 do
        local k = key(x, y)
        if S.foreign[k] then return nil end
        if S.patch[k] then
          n = n + 1
          local a = S.ore[k]
          amount = amount + (a == true and 1e9 or a)
        end
      end
    end
    if n == 0 or amount < O.min_ore then return nil end
    return amount
  end

  local function stage_rank(O, S, fl)
    local need = O.n
    local cheap = 0
    local w = O.w
    while S.i <= #S.list do
      local c = S.list[S.i]
      local fi = S.f
      S.f = S.f + 1
      if S.f > #fl then S.f, S.i = 1, S.i + 1 end
      cheap = cheap + 1
      local m = fl[fi]
      local slots, ore, gap = {}, 0, 0
      local k = 0
      while #slots < need and k < MAXLEN do
        local got = false
        for side = 1, (S.phase == 1 and 1 or 2) do
          local cx = w * k + w / 2
          local cy = side == 1 and w / 2 or (w + 1 + w / 2)
          local px, py = c.x + m[1] * cx + m[2] * cy, c.y + m[3] * cx + m[4] * cy
          local a = usable(O, S, px, py)
          if a then
            slots[#slots + 1] = {k, side}
            ore = ore + a
            got = true
            if #slots >= need then break end
          end
        end
        if k == 0 and not got then break end
        gap = got and 0 or gap + 1
        if gap > SKIP then break end
        k = k + 1
      end
      S.best_n = math.max(S.best_n or 0, #slots)
      local clear = true
      if #slots > 0 and #S.avoid > 0 then
        -- (The row's room roughly: its slots, the belt, the fuel lanes and the outlet, in the frame.)
        local span = slots[#slots][1] + 1
        local ax, ay = c.x + m[1] * -1 + m[2] * -2, c.y + m[3] * -1 + m[4] * -2
        local bx, by = c.x + m[1] * (w * span + 5) + m[2] * (2 * w + 2), c.y + m[3] * (w * span + 5) + m[4] * (2 * w + 2)
        local quick = {left_top = {x = math.min(ax, bx), y = math.min(ay, by)}, right_bottom = {x = math.max(ax, bx), y = math.max(ay, by)}}
        for _, a in ipairs(S.avoid) do
          if overlaps(quick, a) then clear = false; break end
        end
      end
      if clear and (#slots == need or (O.whole and #slots >= 1)) then
        -- (Whole: the best any corner gives, most drills first.)
        local span = slots[#slots][1] + 1
        local cand = {x = c.x, y = c.y, i = S.i, f = fi, slots = slots, n = #slots, ore = ore, span = span}
        local list = S.cands
        local at = #list + 1
        local function better(a, b)
          if a.n ~= b.n then return a.n > b.n end
          if a.ore ~= b.ore then return a.ore > b.ore end
          if a.span ~= b.span then return a.span < b.span end
          if a.i ~= b.i then return a.i < b.i end
          return a.f < b.f
        end
        while at > 1 and better(cand, list[at - 1]) do at = at - 1 end
        if at <= KEEP then
          table.insert(list, at, cand)
          list[KEEP + 1] = nil
        end
      end
      if cheap >= CHEAP then return false end
    end
    return true
  end

  -- Whether existing buildings beside a layout would feed or drain it: a belt, splitter, loader or underground pointing
  -- into one of its belts, an inserter picking from or dropping onto its belts or taking from its chests, a drill dropping
  -- onto its belts, or its own belt running into someone else's. A reason, or nil. `parts`: {entity, position, direction};
  -- `core`: their box.
  local DIRV = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}}

  local BELTLIKE = {"transport-belt", "underground-belt", "splitter", "loader", "loader-1x1", "linked-belt", "lane-splitter"}

  local BELT_SET = {}

  for _, t in ipairs(BELTLIKE) do BELT_SET[t] = true end

  local function find_leak(surface, parts, core)
    local belts, chests, ours = {}, {}, {}
    for _, pt in ipairs(parts) do
      local t = prototypes.entity[pt[1]].type
      local k = key(math.floor(pt[2].x), math.floor(pt[2].y))
      if t == "transport-belt" then belts[k] = pt[3] elseif t == "container" then chests[k] = true end
      layout.tiles_of(pt[1], pt[2], pt[3], key, ours)
    end
    local area = {{core.left_top.x - 2, core.left_top.y - 2}, {core.right_bottom.x + 2, core.right_bottom.y + 2}}
    local function tile(p) return key(math.floor(p.x), math.floor(p.y)) end
    local function where(f) return f.name .. " at (" .. f.position.x .. "," .. f.position.y .. ")" end
    for _, f in ipairs(surface.find_entities_filtered{area = area, type = {"transport-belt", "underground-belt", "splitter", "loader",
        "loader-1x1", "linked-belt", "lane-splitter", "inserter", "mining-drill"}}) do
      local t = f.type
      if not ours[tile(f.position)] then
        if t == "transport-belt" then
          local v = DIRV[util.direction_index(f.direction) or 0]
          if belts[key(math.floor(f.position.x) + v[1], math.floor(f.position.y) + v[2])] then return "a " .. where(f) .. " feeds into it" end
        elseif BELT_SET[t] then
          -- (A splitter, loader or underground beside one of its belts: taken as feeding or draining it.)
          local bb = f.bounding_box
          for tx = math.floor(bb.left_top.x + 0.01), math.ceil(bb.right_bottom.x - 0.01) - 1 do
            for ty = math.floor(bb.left_top.y + 0.01), math.ceil(bb.right_bottom.y - 0.01) - 1 do
              for _, v in ipairs(DIRV) do
                local nk = key(tx + v[1], ty + v[2])
                if belts[nk] or chests[nk] then return "a " .. where(f) .. " touches it" end
              end
              local nk = key(tx, ty - 1)
              if belts[nk] or chests[nk] then return "a " .. where(f) .. " touches it" end
            end
          end
        elseif t == "inserter" then
          local a, b = tile(f.pickup_position), tile(f.drop_position)
          if belts[a] or chests[a] then return "an inserter at (" .. f.position.x .. "," .. f.position.y .. ") would take from it" end
          if belts[b] or chests[b] then return "an inserter at (" .. f.position.x .. "," .. f.position.y .. ") would drop onto it" end
        elseif t == "mining-drill" then
          local dk = tile(f.drop_position)
          if belts[dk] or chests[dk] then return "a " .. where(f) .. " would drop " .. (chests[dk] and "into its chest" or "onto it") end
        end
      end
    end
    -- Its own belts' ends: onto someone else's belt.
    for k, d in pairs(belts) do
      local x, y = unkey(k)
      local v = DIRV[d]
      local fk = key(x + v[1], y + v[2])
      if not belts[fk] and not ours[fk] then
        for _, f in ipairs(surface.find_entities_filtered{position = {x + v[1] + 0.5, y + v[2] + 0.5}, radius = 0.4, type = BELTLIKE}) do
          return "its belt would run into a " .. where(f)
        end
      end
    end
    return nil
  end

  function M.leaks(surface, parts, core)
    local sx, sy = origin.x, origin.y
    origin.x, origin.y = math.floor(core.left_top.x), math.floor(core.left_top.y)
    local r = find_leak(surface, parts, core)
    origin.x, origin.y = sx, sy
    return r
  end

  -- The full check of one candidate: the layout assembled, every part buildable and warm out of the keep-out areas,
  -- then (electric) its poles and the line to the network. The layout, or nil and why ("cold", "line", "blocked").
  local function check(rec, C, O, S, cand)
    local e = rec.entity
    local surface, force = e.surface, e.force
    local L, chosen
    if S.chk and S.chk.pre then
      -- (The second call of an electric candidate: its poles are chosen, the line to the network is the call after.)
      L, S.chk = S.chk.L, nil
      local avoid = {L.core}
      for _, a in ipairs(S.avoid) do avoid[#avoid + 1] = a end
      local why
      chosen, why = choose_poles(surface, force, O, L, C.wire_reach(kits.of(O).pole) - 0.5, avoid, kits.of(O).pole)
      -- (A better pole that may take fewer: it's laid out and counted in a call of its own. `field` only says from the
      -- area that it may.)
      local better = poles.field(poles.usable(e, rec), kits.of(O).pole, L.core.right_bottom.x - L.core.left_top.x,
        L.core.right_bottom.y - L.core.left_top.y)
      if better then
        S.chk = {L = L, chosen = chosen, why = why, better = better}
        return nil, "more"
      end
      if not chosen then S.line_why = why; return nil, "line" end
      S.chk = {L = L, chosen = chosen}
      return nil, "more"
    elseif S.chk and S.chk.better then
      -- The better pole's layout against the kit's, the poles that join each counted too.
      local chosen_, why, better = S.chk.chosen, S.chk.why, S.chk.better
      L, S.chk = S.chk.L, nil
      local avoid = {L.core}
      for _, a in ipairs(S.avoid) do avoid[#avoid + 1] = a end
      local alt = choose_poles(surface, force, O, L, better.wire, avoid, better.name)
      if alt and #alt <= better.ready then
        for _, p in ipairs(alt) do p.item, p.wire = better.item, better.wire end
        local function total(list)
          local extra = list and join_poles(e, C, L, list, avoid, kits.of(O).pole)
          return extra and #list + #extra or math.huge
        end
        if total(alt) < total(chosen_) then chosen_ = alt end
      end
      if not chosen_ then S.line_why = why; return nil, "line" end
      S.chk = {L = L, chosen = chosen_}
      return nil, "more"
    elseif S.chk then
      -- (The third call of an electric candidate: its poles are chosen, the line to the network is next.)
      L, chosen, S.chk = S.chk.L, S.chk.chosen, nil
    else
      L = assemble(O, cand)
      L.f = cand.f
      for _, a in ipairs(S.avoid) do
        if overlaps(L.core, a) then return nil, "blocked" end
      end
      local cold = false
      for _, pt in ipairs(L.parts) do
        if not util.can_place_cold(surface, force, pt[1], pt[2], pt[3]) then return nil, "blocked" end
        if not fluid_line.warm(surface, pt[1], pt[2], pt[3]) then cold = true end
      end
      if cold then return nil, "cold" end
      local leak = M.leaks(surface, L.parts, L.core)
      if leak then S.leak = leak; return nil, "leak" end
      L.poles, L.line = {}, {}
      if O.mode == "electric" then
        -- (The parts' checks end this call: choosing the poles is the next.)
        S.chk = {L = L, pre = true}
        return nil, "more"
      end
    end
    if O.mode == "electric" then
      local extra, lwhy = link_poles(rec, C, O, L, chosen, S.avoid)
      if not extra then S.line_why = lwhy; return nil, "line" end
      for _, p in ipairs(chosen) do L.poles[#L.poles + 1] = p end
      for _, p in ipairs(extra) do L.line[#L.line + 1] = p end
    end
    return L
  end

  -- The goal's places in the order they go up (poles, belts, chests, drills, then inserters: one placed before what it
  -- feeds would grab whatever passes), as place_all's {item, {position, direction}}.
  local function places_of(O, L)
    local out = {}
    local function add(pt) out[#out + 1] = {item_for(pt[1]), {position = pt[2], direction = pt[3]}} end
    for _, p in ipairs(L.line) do out[#out + 1] = {p.item or kits.of(O).pole, {position = p}} end
    for _, p in ipairs(L.poles) do out[#out + 1] = {p.item or kits.of(O).pole, {position = p}} end
    local rank = {}
    for _, pt in ipairs(L.parts) do
      local t = prototypes.entity[pt[1]].type
      local r = t == "transport-belt" and 1 or t == "container" and 2 or t == "mining-drill" and 3 or 4
      rank[#rank + 1] = {r, #rank, pt}
    end
    table.sort(rank, function(a, b) if a[1] ~= b[1] then return a[1] < b[1] end return a[2] < b[2] end)
    for _, x in ipairs(rank) do add(x[3]) end
    return out
  end

  local function box_of(x0, y0, x1, y1) return {left_top = {x = x0, y = y0}, right_bottom = {x = x1, y = y1}} end

  local function finish_layout(O, L, cand)
    local places = places_of(O, L)
    O.places = places
    O.units = {}
    O.drills = {}
    for _, p in ipairs(L.drills) do O.drills[#O.drills + 1] = {x = p.x, y = p.y} end
    O.chest = {x = L.chest.x, y = L.chest.y}
    O.fuel_chests = {}
    for _, p in ipairs(L.fuel_chests) do O.fuel_chests[#O.fuel_chests + 1] = {x = p.x, y = p.y} end
    O.rows = (L.sides[1] and 1 or 0) + (L.sides[2] and 1 or 0)
    O.field_poles, O.line_poles = #L.poles, #L.line
    -- What other goals keep out of (goals.areas_on): the parts' box and each pole of the field and of the line to the
    -- network on its own (the line may run far, and a box round it would reserve what it doesn't use).
    O.area = box_of(L.core.left_top.x, L.core.left_top.y, L.core.right_bottom.x, L.core.right_bottom.y)
    O.boxes = {O.area}
    for _, list in ipairs({L.poles, L.line}) do
      for _, p in ipairs(list) do
        local half = p.half or 0.5
        O.boxes[#O.boxes + 1] = box_of(p.x - half, p.y - half, p.x + half, p.y + half)
      end
    end
    -- Which of the places are the outlet chest and the fuel chests (their bound units are what keep and evaluate trust).
    local cname = entity_of(kits.of(O).chest)
    O.fuel_idx = {}
    for i, pl in ipairs(O.places) do
      if entity_of(pl[1]) == cname then
        if math.abs(pl[2].position.x - L.chest.x) < 0.1 and math.abs(pl[2].position.y - L.chest.y) < 0.1 then O.chest_idx = i end
        for j, fc in ipairs(O.fuel_chests) do
          if math.abs(pl[2].position.x - fc.x) < 0.1 and math.abs(pl[2].position.y - fc.y) < 0.1 then O.fuel_idx[j] = i end
        end
      end
    end
    O.tiles_used = cand.n * O.w * O.w
    -- The patch's tiles the drills' areas reach (the rest is free).
    O.patch_tiles = O.search and O.search.size or 0
    O.search = nil
  end

  -- Who may plan this tick: one search slice a tick across every goal and owner, the goals asking taking turns (a queue
  -- in storage kept by who asked last; a goal that stops asking drops out after 300 ticks). `M.clock` (tests) stands in for game.tick.
  local function my_turn(id, ready) return util.turn(id, M.clock, ready) end

  -- One share of the search for a goal's site (a call a tick in play): true once the layout is chosen (kept in
  -- goal.outpost: places, drills, chest, boxes), or nil, a code and why when it can't be built. `avoid`: the areas
  -- other goals keep clear (or a function giving them, called when needed). Only one goal searches a tick (my_turn).
  function M.step(rec, goal, avoid, C)
    local O = goal.outpost
    local e = rec.entity
    -- The tick's budget is shared with fluid-line searches, sweeps and verdicts (util.take): a step takes OUTPOST_UNITS of it, and
    -- with too little left the goal keeps its place in the queue and waits.
    if goal.id then
      if not my_turn(rec.id .. ":" .. goal.id, util.budget_left(M.clock) >= OUTPOST_UNITS) then return nil end
      if not util.afford(OUTPOST_UNITS, M.clock) then return nil end
    end
    if not O.seed then
      local seed = seed_step(e.surface, O, enemies.ground(e.surface, e.force, O.seed_from, 320))
      if seed == nil then return no("NO_PATCH", "no " .. O.resource .. " patch near " .. serpent.line(util.pos(O.seed_from))) end
      O.seed = seed or nil
      return nil
    end
    origin.x, origin.y = O.seed.x, O.seed.y
    if not O.mode then
      local ok, code, why
      if not O.pre then
        ok, code, why = pick_stage(rec, goal, C)
        if not ok then return nil, code, why end
        return nil
      end
      if not O.pre.mode then
        ok, code, why = drill_stage(rec, goal)
        if not ok then return nil, code, why end
        return nil
      end
      ok, code, why = kit_stage(rec, goal)
      if ok == "again" or ok == "more" then return nil end
      if not ok then return nil, code, why end
      goal.rate = O.expect_s * 60
      for _, t in ipairs(goal.tasks) do t.rate = goal.rate end
      return nil
    end
    local S = O.search
    if not S then
      local x0, y0 = O.seed.x - WINDOW, O.seed.y - WINDOW
      local boxes = {}
      for bx = x0, x0 + 2 * WINDOW - 1, BOX do
        for by = y0, y0 + 2 * WINDOW - 1, BOX do boxes[#boxes + 1] = {bx, by} end
      end
      local sk = key(O.seed.x, O.seed.y)
      O.search = {stage = "scan", boxes = boxes, bi = 1, ore = {}, foreign = {}, blocked = {}, patch = {[sk] = true}, queue = {sk}, head = 1,
        size = 1, seed = O.seed, x0 = x0, y0 = y0, x1 = x0 + 2 * WINDOW, y1 = y0 + 2 * WINDOW, tries = 0, cold = 0, line = 0, blocked_n = 0, leaks = 0}
      return nil
    end
    if S.stage == "scan" then
      stage_scan(rec, goal, S)
      if S.stage == "flood" and not S.ore[key(O.seed.x, O.seed.y)] then
        O.search = nil
        return no("NO_PATCH", "the " .. O.resource .. " at " .. serpent.line(O.seed) .. " is gone")
      end
      return nil
    end
    if S.stage == "flood" then
      stage_flood(S)
      return nil
    end
    if S.stage == "order" then stage_order(S); return nil end
    if S.stage == "pick" then
      stage_pick(S, O)
      -- (The areas other goals keep clear, read once as ranking starts: candidates over them are left out while ranking.)
      if S.need_avoid then S.need_avoid, S.avoid = nil, type(avoid) == "function" and avoid() or avoid end
      return nil
    end
    local fl = frame.all()
    if S.stage == "rank" then
      if not stage_rank(O, S, fl) then return nil end
      S.stage, S.j = "check", 1
      return nil
    end
    -- Check: the best candidates in full, FITS a call.
    local fitted = 0
    while S.j <= #S.cands do
      local cand = S.cands[S.j]
      S.j = S.j + 1
      fitted = fitted + 1
      S.tries = S.tries + 1
      local L, why = check(rec, C, O, S, cand)
      if why == "more" then
        -- (The same candidate again next call.)
        S.j, S.tries = S.j - 1, S.tries - 1
        return nil
      end
      if L then
        -- Claims read again now, as the layout is published: what other goals (any owner's) reserved while this one was
        -- searching, its poles and line included.
        local fresh = type(avoid) == "function" and avoid() or avoid
        local clash = false
        local mine = {L.core}
        for _, list in ipairs({L.poles, L.line}) do
          for _, p in ipairs(list) do
            local half = p.half or 0.5
            mine[#mine + 1] = box_of(p.x - half, p.y - half, p.x + half, p.y + half)
          end
        end
        for _, a in ipairs(fresh) do
          for _, b in ipairs(mine) do if overlaps(a, b) then clash = true end end
        end
        if not clash then
          S.stage = "done"
          finish_layout(O, L, cand)
          goals.touch(goal, rec.id)
          -- (`whole`: what fitted is what's asked of the drills and measured against.)
          if O.whole then O.n, O.expect_s = cand.n, cand.n * O.per end
          goal.rate = O.expect_s * 60
          for _, t in ipairs(goal.tasks) do t.rate = goal.rate end
          return true
        end
        -- Claimed meanwhile: rank again with the claims as they are now (a few times at most), not on among candidates that
        -- were all picked before them.
        if (S.reclaims or 0) < 3 then
          S.reclaims = (S.reclaims or 0) + 1
          S.avoid = fresh
          S.stage, S.i, S.f, S.cands = "rank", 1, 1, {}
          return nil
        end
        why = "claimed"
      end
      if why == "cold" then S.cold = S.cold + 1 elseif why == "line" then S.line = S.line + 1 elseif why == "leak" then S.leaks = S.leaks + 1
      else S.blocked_n = S.blocked_n + 1 end
      if fitted >= FITS then return nil end
    end
    -- One row failed (or none fit): two shifted rows, once.
    if S.phase == 1 then
      S.phase, S.stage, S.i, S.f, S.cands = 2, "rank", 1, 1, {}
      return nil
    end
    local drills = O.whole and "drills" or (O.n .. " " .. O.drill.item .. "s")
    local why
    if S.line > 0 and S.tries == S.line + S.cold then
      -- Electric drills can't be powered: burner drills instead when they work out, else the blocker.
      local reason = tostring(S.line_why)
      if to_burner(goal, reason) then return nil end
      return no("NO_POWER_OR_FUEL", "the " .. O.resource .. " field's electric drills can't be powered: " .. reason)
    end
    if (S.best_n or 0) < O.n and not O.whole then
      why = "only " .. (S.best_n or 0) .. " of the " .. O.n .. " " .. O.drill.item .. "s fit in a row or two shifted rows on the " .. O.resource ..
        " patch at " .. serpent.line(O.seed) .. " (" .. S.size .. " tiles, drills keep off other resources and patches)"
    else
      why = "no room for " .. drills .. " with their belt and outlet on the " .. O.resource .. " patch at " .. serpent.line(O.seed) ..
        " (" .. S.tries .. " layouts tried" .. (S.cold > 0 and ("; " .. S.cold .. " freeze here") or "") ..
        (S.leaks > 0 and ("; " .. S.leaks .. " would be fed or drained by buildings beside them, e.g. " .. tostring(S.leak)) or "") .. ")"
    end
    return no("NO_ROOM", why .. layout.bounded(CORNERS, S.size, O.resource, "mine_patch again with x, y on a free part of it"))
  end
end

return P
