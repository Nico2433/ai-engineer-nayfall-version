-- base_supply, views and queries: the engineer's view of the cached entries in range (made across ticks), and what is
-- asked of it (find, available, surplus, ready, sources). Installed on base_supply's table by base_supply.lua
-- (`install(M, H)`; H: its local helpers), so nothing here requires it back.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local working_stock = require("scripts.job.working_stock")
local choice = require("scripts.knowledge.supply_choice")
local decide = require("scripts.job.supply_decide")
local words = require("scripts.words.init")
local containers = require("scripts.core.containers")

return function(M, H)
local data, key_of, cell_key, item_key, key_item = H.data, H.key_of, H.cell_key, H.item_key, H.key_item
local entry_reserved, stock, keep = H.entry_reserved, H.stock, H.keep

-- Whether anything reserved touches a cell (else its entries need no check of their own).
local function cell_reserved(cx, cy, res)
  if res.none then return false end
  local c = M.CELL
  local l, t, r, b = cx * c - 1, cy * c - 1, cx * c + c + 1, cy * c + c + 1
  for _, a in ipairs(res.areas) do
    if a[1] <= r and a[3] >= l and a[2] <= b and a[4] >= t then return true end
  end
  for _, sp in ipairs(res.spots) do
    if sp[1] >= l and sp[1] <= r and sp[2] >= t and sp[2] <= b then return true end
  end
  return false
end

-- Puts a cell in its scan's queue (a view found it missing or older than TTL); `first`: a missing one, which
-- a view waits for, goes to the front.
local function enqueue(d, key, v, ch, first)
  local scan = d.scans[key]
  if not scan then
    scan = {surface = v.surface, force = v.force, queue = {}, queued = {}}
    d.scans[key] = scan
  end
  scan.asked = game.tick
  if scan.cur and scan.cur.k == ch.k then return end
  if scan.queued[ch.k] then
    -- (Queued at the back before it went missing: moved to the front, once.)
    if not first or scan.queued[ch.k] == "first" then return end
    for i, q in ipairs(scan.queue) do
      if q.k == ch.k then table.remove(scan.queue, i) break end
    end
  end
  scan.queued[ch.k] = first and "first" or true
  if first then table.insert(scan.queue, 1, ch) else scan.queue[#scan.queue + 1] = ch end
end

M.enqueue = enqueue -- (tests queue a surface no engineer is on)

-- Advances the view `v` being made (v.build) by up to `budget` cells (a cell per 4 entries counted too);
-- what's left of the budget. A view is every cached entry in range of where the engineer stood (not
-- reserved, with its squared distance), made across ticks; cells older than TTL are used (up to MAX_AGE)
-- and scanned again, missing or forgotten ones scanned and the view started again once they're there. One read since this look began
-- (`v.began`) is never missing, however long the rest takes: with a base so dense that its cells took longer than MAX_AGE the first ones
-- were too old by the time the last were read, and the look never ended.
local floor = math.floor
local function build_step(d, v, budget)
  local b = v.build
  local cache = d.cells[v.key] or {}
  d.cells[v.key] = cache
  local now = game.tick
  v.began = v.began or now -- (a look begun by an older version)
  local stale, oldest = now - M.TTL, math.min(now - M.MAX_AGE, v.began - 1)
  local C, R = M.CELL, M.RADIUS
  local r2 = R * R
  local px, py = v.x, v.y
  local res, none = v.res, v.res.none
  local es, ds = b.e, b.d
  while budget > 0 do
    local cx, cy = b.cx, b.cy
    if cx > v.x1 then
      if b.missing then
        -- (Again once the missing cells have been scanned.)
        v.build = {cx = v.x0, cy = v.y0, n = 0, e = {}, d = {}, keys = {}, wait = now + 10}
      else
        v.cur, v.build = {n = b.n, e = es, d = ds, keys = b.keys, built = now, x = v.x, y = v.y}, nil
      end
      return budget
    end
    budget = budget - 1
    local lx, ly = cx * C, cy * C
    local nx = px < lx and lx or (px > lx + C and lx + C or px)
    local ny = py < ly and ly or (py > ly + C and ly + C or py)
    if (nx - px) * (nx - px) + (ny - py) * (ny - py) <= r2 then
      local k = cell_key(cx, cy)
      local c = cache[k]
      local at = c and c.at
      local missing = not at or at < 0 or at <= oldest
      if missing or at <= stale then enqueue(d, v.key, v, {x = cx, y = cy, k = k}, missing) end
      if missing then
        b.missing = true
      else
        local list = c.list
        local m = #list
        if m > 0 then
          budget = budget - floor(m / 4)
          local in_cell = not none and cell_reserved(cx, cy, res)
          local n = b.n
          local keys = b.keys
          for i = 1, m do
            local entry = list[i]
            local x, y = entry.x, entry.y
            if x then
              local ddx, ddy = x - px, y - py
              local d2 = ddx * ddx + ddy * ddy
              if d2 <= r2 and (none or not entry_reserved(entry, res, in_cell)) then
                n = n + 1
                es[n], ds[n] = entry, d2
                -- (Indexed by what it holds past its floor, so a decision looks only at the holders.)
                for k, cnt in pairs(entry.stock or {}) do
                  if cnt > keep(entry, k, cnt) then
                    local h = keys[k]
                    if not h then h = {} keys[k] = h end
                    h[#h + 1] = n
                  end
                end
              end
            end
          end
          b.n = n
        end
      end
    end
    if cy < v.y1 then b.cy = cy + 1 else b.cx, b.cy = cx + 1, v.y0 end
  end
  return budget
end

-- control.lua's on_tick (through M.tick): the views being made, VIEW_CELLS a tick in all, by unit number.
function M.build_views(d)
  local units = {}
  for unit, v in pairs(d.views) do
    if not (game.surfaces[v.surface] and game.forces[v.force]) then d.views[unit] = nil
    elseif v.build and game.tick - v.asked > M.ASKED_TICKS then v.build = nil -- (nobody waits for it: it took half of what the others' looks had)
    elseif v.build then units[#units + 1] = unit end
  end
  table.sort(units)
  -- (Round robin: the view after the one that last had the budget goes first, so a view that takes long never holds the
  -- others back, whatever engineer it is.)
  local first = 1
  for i, unit in ipairs(units) do
    if d.view_last and unit > d.view_last then first = i break end
  end
  local budget = M.VIEW_CELLS
  for k = 0, #units - 1 do
    local unit = units[(first - 1 + k) % #units + 1]
    local v = d.views[unit]
    if not (v.build.wait and game.tick < v.build.wait) then
      d.view_last = unit
      budget = build_step(d, v, budget)
      if budget <= 0 then break end
    end
  end
end

M.NEAR = 8 -- a view answers for an engineer this near to where it was made (tiles)
M.OFF = 32 -- and up to here while one is made where it stands now, for what it does hold (find)

-- How far (tiles) the engineer at `pos` is from where `t` (a view, or one being made) is centred.
local function off(t, pos) return util.distance(t, pos) end

-- The engineer's view {n, e = entries, d = squared distances} (unordered: callers order what they choose
-- by distance, then unit number), or nil while the first one for where it stands is being made (then
-- it's asked for: M.build_views). Kept while the engineer stays within NEAR tiles under the same reservations;
-- made again in the background (and served meanwhile) after VIEW_TTL ticks or once a cell in it changes; one that isn't being made
-- again is served up to MAX_AGE. So a decision only reads it. `loose`: the last view does up to OFF tiles away, with true as second value: it
-- can say what there is, not what there isn't. (An engineer feeding machines stops somewhere else every few seconds: waiting
-- for a new view at each stop took an eighth of its time.)
local function around(rec, loose)
  local ent = rec.entity
  local pos = ent.position
  local d = data()
  local now = game.tick
  d.views = d.views or {}
  local unit = ent.unit_number
  local v = d.views[unit]
  local asked = v and v.asked
  local key = key_of(ent.surface, ent.force)
  local all = M.reservations(ent.surface)
  local cur
  if v and v.key == key and v.stamp == all.stamp then
    v.asked = now
    cur = v.cur
    -- (A save from before views kept their own centre.)
    if cur and not cur.x then cur.x, cur.y = v.x, v.y end
    if cur and (now - cur.built >= M.MAX_AGE and not v.build or off(cur, pos) > M.OFF) then cur = nil end
    local far = cur and off(cur, pos) > M.NEAR
    if cur and not far then
      if not v.build and (v.stale or now - cur.built >= M.VIEW_TTL) then
        v.stale, v.began, v.build = nil, now, {cx = v.x0, cy = v.y0, n = 0, e = {}, d = {}, keys = {}}
      end
      v.answered = true
      return cur
    end
    -- (One being made is finished, not begun again a few tiles on: then it serves for what there is, not for what there isn't.)
    if v.build and off(v, pos) <= M.OFF then
      if cur and loose then return cur, true end
      return nil
    end
  end
  -- (Only reservations touching the window around the engineer matter here.)
  local px, py = pos.x, pos.y
  local C, R = M.CELL, M.RADIUS
  local res = {areas = {}, spots = {}}
  local wl, wt, wr, wb = px - R - C, py - R - C, px + R + C, py + R + C
  for _, a in ipairs(all.areas) do
    if a[1] <= wr and a[3] >= wl and a[2] <= wb and a[4] >= wt then res.areas[#res.areas + 1] = a end
  end
  for _, sp in ipairs(all.spots) do
    if sp[1] >= wl and sp[1] <= wr and sp[2] >= wt and sp[2] <= wb then res.spots[#res.spots + 1] = sp end
  end
  res.none = #res.areas == 0 and #res.spots == 0
  -- (A look that hasn't answered and is begun again, somebody still asking, keeps its clock: what was read since stays read.)
  local began = v and v.key == key and v.stamp == all.stamp and not v.answered and now - asked <= M.ASKED_TICKS and v.began or now
  local x0, y0 = floor((px - R) / C), floor((py - R) / C)
  d.views[unit] = {x = px, y = py, key = key, stamp = all.stamp, surface = ent.surface.index, force = ent.force.index, res = res,
    asked = now, began = began, x0 = x0, x1 = floor((px + R) / C), y0 = y0, y1 = floor((py + R) / C), cur = cur,
    build = {cx = x0, cy = y0, n = 0, e = {}, d = {}, keys = {}}}
  if cur and loose then return cur, true end
  return nil
end
M.around = around

-- Whether the engineer's view is ready (asking for it when it isn't); with the setting off there is none to wait for.
function M.ready(rec)
  return not M.on() or around(rec) ~= nil
end

M.LOOK_TICKS = 600
-- Whether a wait for the look is over, THE one clock: all that may be taken is known, or LOOK_TICKS gone since the look began.
function M.look_over(rec)
  if M.ready(rec) then return true end
  local v = data().views[rec.entity.unit_number]
  return v ~= nil and game.tick - v.began > M.LOOK_TICKS
end


-- What the force's production round the engineer holds of `item`, past each one's floor, for the choice (supply_choice.lua):
-- {{entity, unit, kind, avail, x, y, lag, entry}, ...} from the view's snapshots (view.keys, made with the view) and the landing pads,
-- one past RADIUS where it is worth the walk; and true while it isn't known yet what else there is. `skip`: unit numbers left out (tried already, or an insert's own destination).
-- `at`: where the round starts (default: where it stands). What is dearer to reach from there than a round for MARGIN times `need` is left out:
-- it can't be in the choice, unless that much is gone from the nearer ones since the view was made.
local MARGIN, RING = 3, 4
function M.holders(rec, item, quality, need, skip, at, ours)
  if not M.on() then return {}, false end
  local out = {}
  if ours then -- (none of them asked for: only whether the look is still on its way, as below)
    local view, loose = around(rec, true)
    return out, not view or loose == true
  end
  for _, pad in ipairs(M.pad_holders(rec, item, quality, skip)) do
    local d = util.distance(pad, rec.entity.position)
    if d <= M.RADIUS or M.worth(item, need, pad.avail, d) then out[#out + 1] = pad end
  end
  local view, loose = around(rec, true)
  if not view then return out, true end
  local key = item_key(item, quality)
  local es = view.e
  -- (From where the engineer is now, a few tiles from where the view was made.)
  local here, r2 = rec.entity.position, M.RADIUS * M.RADIUS
  at = at or here
  local hx, hy, ax, ay, sqrt, floor = here.x, here.y, at.x, at.y, math.sqrt, math.floor
  local LAG, rings, last = {belt = choice.BELT_LAG, line = choice.BELT_LAG}, {}, 0 -- (which of them each RING tiles outwards hold)
  for _, i in ipairs(view.keys and view.keys[key] or {}) do
    local entry = es[i]
    local x, y = entry.x, entry.y
    local have = entry.stock[key] or 0
    if have > keep(entry, key, have) and (x - hx) * (x - hx) + (y - hy) * (y - hy) <= r2 then
      local ring = floor((sqrt((x - ax) * (x - ax) + (y - ay) * (y - ay)) + (LAG[entry.kind] or 0)) / RING) + 1
      local list = rings[ring]
      if list then list[#list + 1] = entry else rings[ring] = {entry} end
      if ring > last then last = ring end
    end
  end
  local round, left, most = {}, MARGIN * need, math.huge -- (the round: no place counts for more than `need`)
  for ring = 1, last do
    if (ring - 1) * RING > most then break end
    for _, entry in ipairs(rings[ring] or {}) do
      if not (skip and skip[entry.unit]) and not H.not_for(rec, entry) then
        local c = {entity = entry.entity, unit = entry.unit, kind = entry.kind, avail = entry.stock[key] - keep(entry, key, entry.stock[key]), x = entry.x, y = entry.y,
          lag = choice.LAG[3] + (LAG[entry.kind] or 0), entry = entry, loose = entry.loose}
        out[#out + 1] = c
        if left > 0 and not c.loose then round[#round + 1], left = c, left - math.min(c.avail, need) end
      end
    end
    if left <= 0 and most == math.huge and #round <= choice.MOST then most = choice.route(round, at) - choice.LAG[3] end
  end
  return out, loose == true
end

-- Something was taken out of `m` by hand: what the kept look says of it is read again (an entry is shared by every view that has it, and
-- for under a second the things taken counted twice, in the pack and there).
function M.taken(rec, m, item, quality)
  local v = data().views and data().views[rec.entity.unit_number]
  for _, entry in ipairs(v and v.cur and m.unit_number and v.cur.e or {}) do
    if entry.unit == m.unit_number and entry.stock then M.now(entry, item, quality) end
  end
end

-- What the force's place `entry` gives of the item by now, past what is held back: a view is of when it was made.
function M.now(entry, item, quality)
  local have = entry.entity.valid and stock(entry, item, quality) or 0
  return have > 0 and have - keep(entry, item_key(item, quality), have) or 0
end

-- The choice among `list` for `need` (decide.choose), the force's places of it read again.
function M.choose(list, need, at, item, quality)
  return decide.choose(list, need, at, function(p) return p.entry and M.now(p.entry, item, quality) end)
end

-- The source of the force's production to take `item` from (an errand's next stop): the first of the round that brings `need`, else the
-- fullest; or nil, and "scanning" while the view that could tell is being made.
function M.find(rec, item, quality, need, skip)
  local list, looking = M.holders(rec, item, quality, need, skip)
  local src = M.choose(list, need, rec.entity.position, item, quality)[1]
  if src then return src end
  return nil, looking and "scanning" or nil
end

-- How many of `item` the base could give (past every floor), from the view's snapshots of its holders: 0
-- while the view is being made, and with the setting off. `skip`: unit numbers left out.
function M.available(rec, item, quality, skip)
  if not M.on() then return 0 end
  local view = around(rec)
  if not view then return M.pad_count(rec, item, quality, skip) end
  local key = item_key(item, quality)
  local list = view.keys and view.keys[key]
  local es = view.e
  local n = M.pad_count(rec, item, quality, skip)
  if not list then return n end
  for _, i in ipairs(list) do
    local entry = es[i]
    local cnt = entry.stock[key] or 0
    local over = cnt > 0 and cnt - keep(entry, key, cnt) or 0
    if over > 0 and not (skip and skip[entry.unit]) and not H.not_for(rec, entry) then n = n + over end
  end
  return n
end

-- The view's indices nearest first (nearer, then lower unit number).
local function ordered(view)
  local idx = {}
  for i = 1, view.n do idx[i] = i end
  local es, ds = view.e, view.d
  table.sort(idx, function(a, b)
    if ds[a] ~= ds[b] then return ds[a] < ds[b] end
    return es[a].unit < es[b].unit
  end)
  return idx
end

-- What the base holds past its floors around the engineer, by item and quality (`quality` only when it isn't normal: observe and
-- inventory, tool calls), from the snapshots: the `limit` largest, or nil (and a scan asked for) while cold; none with the setting off.
function M.surplus(rec, limit)
  if not M.on() then return {} end
  local view = around(rec)
  if not view then return nil end
  local by, order = {}, {}
  for _, i in ipairs(ordered(view)) do
    local entry = view.e[i]
    for k, count in pairs(not H.not_for(rec, entry) and entry.stock or {}) do
      local n = count - keep(entry, k, count)
      if n > 0 then
        local b = by[k]
        if not b then
          -- (Nearest first: the first seen is the nearest.)
          local name, quality = key_item(k)
          b = {item = name, quality = quality, count = 0, sources = 0, nearest = util.pos({x = entry.x, y = entry.y})}
          by[k] = b
          order[#order + 1] = b
        end
        b.count, b.sources = b.count + n, b.sources + 1
      end
    end
  end
  table.sort(order, function(a, b)
    if a.count ~= b.count then return a.count > b.count end
    if a.item ~= b.item then return a.item < b.item end
    return (a.quality or "") < (b.quality or "")
  end)
  return {table.unpack(order, 1, math.min(#order, limit or 8))}
end

-- For tests: the sources around the engineer as {kind, name, x, y, drawn (something takes from that chest)}, nearest first (nil while scanning).
function M.sources(rec)
  local view = around(rec)
  if not view then return nil end
  local out = {}
  for _, i in ipairs(ordered(view)) do
    local entry = view.e[i]
    if entry.entity.valid then
      local p = util.pos(entry.entity.position)
      out[#out + 1] = {kind = entry.kind, name = entry.entity.name, x = p.x, y = p.y, drawn = entry.drawn and true or nil}
    end
  end
  return out
end

---------------------------------------------------------------------------
-- The whole surface's chests, for what would else be dug or felled by hand (the views above stop at RADIUS).

M.FAR_TICKS = 600 -- an engineer looks for an item this often at most
M.FAR_TRIES = 40 -- chests holding enough that are looked at, nearest first
-- A walk is worth it up to this many tiles for each item brought back (twenty wood from trees is about a 100-tile walk's time).
M.FAR_TILES = choice.FAR_TILES
M.FAR_TOLD = 36000 -- a refused item is said again after this long (ten minutes)

-- How many of `item` a walk of `d` tiles to a place with `have` to give may bring, for something short of `need` (choice.worth), or nil when it
-- isn't worth the walk.
function M.worth(item, need, have, d)
  return choice.worth(need, have, d, prototypes.item[item].stack_size, working_stock.raw(item))
end

-- What engineer `rec` would get out of `m`, which has `have` of `item` to give, going there for `need` of it (M.worth past WALK tiles), or nil when it isn't
-- worth the walk: its own and the chests it was given, wherever they stand.
M.WALK = choice.WALK
function M.going(rec, m, item, need, have)
  local d = util.distance(m.position, rec.entity.position)
  if d <= M.WALK then return have end
  return M.worth(item, need, have, d)
end

-- Whether engineer `rec` is due to be told about a refusal of `item` (and if so, that it now is).
function M.tell_due(rec, item)
  local d = data()
  d.far_told = d.far_told or {}
  local told = d.far_told[rec.id] or {}
  d.far_told[rec.id] = told
  if told[item] and game.tick - told[item] < M.FAR_TOLD then return false end
  told[item] = game.tick
  return true
end

-- The force's chests on the surface (and burner drills in a ring) that may be taken from, hold some of `item` past their floor and are near
-- enough for what they'd bring, nearest first, up to one that brings `need` by itself: a list for the choice (`avail`: M.worth). And why
-- the nearest chest holding it was refused, when none may be taken from. `skip`: unit numbers left out. `among(surface, force, item)`: the
-- force's chests that hold it when that is known, or nil: then every chest is read. `apart`: a look without
-- places the way to which is no way, kept apart from the answer for all.
-- `past`: only those farther off than the view reads, for who has counted the near ones. `unweighed`: however far (supply_decide.ROWS).
function M.far(rec, item, need, skip, among, apart, past, unweighed)
  if not M.on() then return {} end
  skip = skip or {}
  local e, now = rec.entity, game.tick
  local d_ = data()
  d_.far_look = d_.far_look or {}
  local looks = d_.far_look[rec.id] or {}
  d_.far_look[rec.id] = looks
  local key = e.surface.index .. "|" .. item .. (apart or "") .. (past and "|past" or "") .. (unweighed and "|unweighed" or "")
  local here = e.position
  -- (`entry`: what it is, once that is read: what it keeps goes by that.)
  local function source(m, entry)
    local kind = m.type == "mining-drill" and "ring" or "chest"
    local have = m.get_item_count(item)
    have = have - containers.promised(m, item) - (entry and keep(entry, item, m.get_item_count{name = item, quality = "normal"}) or M.FLOOR[kind])
    if have <= 0 then return nil end
    local p = m.position
    local d = util.distance(p, here)
    local n = not (past and d <= M.RADIUS) and (unweighed and have or M.worth(item, need, have, d))
    return n and {entity = m, unit = m.unit_number, kind = kind, avail = n, x = p.x, y = p.y, d = d, lag = choice.LAG[4], loose = entry and entry.loose} or nil
  end
  local function refusal(out, m, why)
    local said, _, _, code, setting = M.left_alone(rec, m, {}, item)
    local have = m.get_item_count(item)
    return out, "The chest at " .. geometry.short_text(m.position) .. " has " .. have .. " " .. item .. ": " .. words.say(said or why) .. ".",
      {code = code or M.code(why), have = have, setting = setting, at = {name = m.name, x = m.position.x, y = m.position.y}}
  end
  local last = looks[key]
  if last and now - last.tick < M.FAR_TICKS then
    if last.none then return {} end
    -- (As good as a new look for no more than was looked for then, while all of them still give; or when one of them brings it all.)
    local out, all, one = {}, last.chests ~= nil and need <= last.need, false
    for _, m in ipairs(last.chests or {}) do
      local entry = m.valid and not skip[m.unit_number] and m.get_item_count(item) > 0 and H.source(rec, m, nil, nil, item)
      if entry then
        local src = source(m, entry)
        out[#out + 1], one = src, one or src ~= nil and not src.loose and src.avail >= need
      else
        all = false
      end
    end
    if all or one then
      -- (A look that found nothing but a refusal: the same one while it still is one, else a new look.)
      local r = last.refused
      if not r then return out end
      if r.valid and not skip[r.unit_number] and r.get_item_count(item) > 0 then
        local entry, why = H.source(rec, r, nil, nil, item)
        if not entry then return refusal(out, r, why) end
      end
    end
  end
  local found, held = {}, false
  local function consider(list)
    for _, m in ipairs(list) do
      if not skip[m.unit_number] then found[#found + 1] = source(m) end
      held = held or m.get_item_count(item) > 0
    end
  end
  local known = among and among(e.surface, e.force, item)
  if known then
    consider(known)
  else
    for _, type in ipairs(containers.CHEST_TYPES) do consider(M.standing(e.surface, e.force, type)) end
  end
  if prototypes.item[item].fuel_value > 0 then consider(M.standing(e.surface, e.force, "mining-drill")) end
  table.sort(found, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    return a.unit < b.unit
  end)
  local out, chests, refused, why, look = {}, {}, nil, nil, {}
  -- (Loose chests aren't among the FAR_TRIES: however many stand nearer, the production behind them is still found. Only as many of
  -- them are kept as bring what is asked, and no more than three times FAR_TRIES are read.)
  local tries, lent = 0, 0
  for i = 1, math.min(#found, 3 * M.FAR_TRIES) do
    if tries >= M.FAR_TRIES then break end
    local src = found[i]
    local entry, no = H.source(rec, src.entity, nil, look, item)
    if entry then
      src = source(src.entity, entry)
      if src and src.loose then
        if lent < need then out[#out + 1], chests[#chests + 1], lent = src, src.entity, lent + src.avail end
      else
        tries = tries + 1
        out[#out + 1], chests[#chests + 1] = src, src and src.entity
        if src and src.avail >= need then break end
      end
    else
      tries = tries + 1
      -- (The kit chest isn't somebody's storage: who asks says what it is to them, supply.left.)
      if not refused and src.kind == "chest" and not M.kit(rec, src.entity) then refused, why = src.entity, no end
    end
  end
  looks[key] = {tick = now, need = need, chests = chests, none = not held or nil, refused = #out == 0 and refused or nil}
  if #out > 0 or not refused then return out end
  return refusal(out, refused, why)
end
end
