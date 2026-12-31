-- What there is of an item, counted as it would be had (supply.where's rows): `count` and `so_far` for who weighs kinds, `have` for one
-- row, `by_index` while the base isn't read. Installed on supply's table by supply.lua (`install(M, H)`); part of that engine.
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local by_type = require("scripts.core.built")
local decide = require("scripts.job.supply_decide")
local base_supply = require("scripts.job.base_supply")
local index = require("scripts.knowledge.index")
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local jobs = require("scripts.job.jobs_shared").facade

return function(M, H)
local given_places, inventory_of, refuse = H.given_places, H.inventory_of, M.refuse
local by_item, skipped = H.by_item, H.skipped
local being_made, add_made = H.being_made, H.add_made

-- What stands where it would go for it, for who weighs one kind against another before it asks for any (the kit: which gun, whose ammo): a
-- lookup `stock(item)` -> how many, each kind asked of M.plan when it is first looked up; what stands in any place at all (a set of names: only these
-- may be there); and whether the base is still being looked through. `opts`: exclude (a set of unit numbers); the rows are the gear's.
local ALL = 1000000
local function stock(rec, opts)
  opts = opts or {}
  local e, names, looking, known = rec.entity, {}, nil, {}
  local function see(m)
    local inv = m.valid and inventory_of(m)
    for _, s in ipairs(inv and inv.get_contents() or {}) do names[s.name] = true end
  end
  local places = {jobs_own_stock.own_sources(rec), given_places(rec), base_supply.on() and base_supply.pads(e.surface, e.force) or {},
    opts.recall and jobs.allowed_chests(rec, nil, nil, true) or {}}
  for _, list in ipairs(places) do for _, m in ipairs(list) do see(m) end end
  for _, type in ipairs(containers.CHEST_TYPES) do
    for _, c in pairs(by_type.of(rec, type)) do see(c) end -- (its own far off too; `names` is a set: no order in it)
  end
  if opts.waits then add_made(rec, names) end
  if base_supply.on() then
    -- (The force's chests anywhere: by the index's reading, a minute old at most. What lies in them now is M.plan's to read.)
    local around, held = base_supply.surplus(rec, ALL), index.get(e.surface, e.force)
    looking = not (around and held)
    for name in pairs(held and held.stores or {}) do names[name] = true end -- (a set: no order in it)
    for _, s in ipairs(around or {}) do if not s.quality then names[s.item] = true end end -- (M.plan is asked for normal ones here)
  end
  local function had(item, need, row)
    local n = 0
    for _, s in ipairs((M.plan(rec, item, "normal", need, {exclude = opts.exclude, row = row}))) do
      n = n + s.avail
    end
    return n
  end
  return function(item)
    local n = names[item] and known[item] or 0
    if names[item] and not known[item] then
      n = had(item, ALL, "gear_near")
      -- (Less than a stack near: what the places farther off bring of one, though it be less.)
      local stack = prototypes.item[item].stack_size
      if n < stack and not opts.near then -- (`near`: nothing farther than a walk near by is counted)
        n = math.max(n, had(item, stack, "gear"))
        -- (And what its own machines are making of it, for who waits there for that.)
        if opts.waits and n < stack then
          local k = being_made(rec, item, stack - n, opts.waits)
          if k > 0 then opts.made[item], n = k, n + k end
        end
      end
      known[item] = n
    end
    return n
  end, names, looking
end

-- How many of an item supply could bring: `of(item)`, the items' names, and whether not all could be read in time. Refused while
-- the look isn't over: "not read yet" is never "none". Who may wait asks `look_over` (or waits at job/look) first.
function M.count(rec, opts)
  if not base_supply.look_over(rec) then refuse() end
  return stock(rec, opts)
end

-- For who may not wait: `some(item)`, a number above 0, or nil, which says nothing until `looking` is false.
function M.so_far(rec, opts)
  local of, names, looking = stock(rec, opts)
  return function(item)
    local n = of(item)
    return n > 0 and n or nil
  end, names, looking or not base_supply.ready(rec)
end

-- What M.by_index found this tick, for the next who asks in it (a plan asks of the same few items again and again): {tick, unit, by, of, as, look}.
local asked = {}

-- While the index has no reading: the chests holding `item`, each looked into once a tick.
local function stored_in(surface, force, item)
  if not asked.by then
    local by = {} -- (kept only when whole: a fill that raised leaves nothing for one who joins later not to have)
    for _, type in ipairs(containers.CHEST_TYPES) do
      by_item(base_supply.standing(surface, force, type), by)
    end
    asked.by = by
  end
  return asked.by[item] or {}
end

-- For planning, which answers in one call and may not wait: what base_supply.available will say of `item` once the base is read, by the
-- index's reading (a minute old at most), each place read again now: the force's production within supply's reach past what each keeps
-- for what draws on it. Its own and given places are the asker's to count. 0 once the view is read and with the setting off; what the
-- index hasn't seen yet is missed. `skip`: unit numbers counted already.
function M.by_index(rec, item, quality, skip)
  if not base_supply.on() or base_supply.ready(rec) then return 0 end
  local e, id = rec.entity, item .. "|" .. (quality or "normal")
  if asked.tick ~= game.tick or asked.unit ~= e.unit_number then asked = {tick = game.tick, unit = e.unit_number, of = {}, as = {}, look = {}} end
  local found = asked.of[id]
  if not found then
    found = {n = 0, at = {}}
    local held = index.get(e.surface, e.force)
    local function add(m)
      if m.valid and not found.at[m.unit_number] and util.distance(m.position, e.position) <= base_supply.RADIUS then
        -- (What it is as a source is the same for every item: asked once a tick.)
        local entry = asked.as[m.unit_number]
        if entry == nil then
          entry = not base_supply.barred(rec, m) and select(3, base_supply.may_take(rec, m, nil, asked.look)) or false
          asked.as[m.unit_number] = entry
        end
        local n = entry and base_supply.now(entry, item, quality) or 0
        found.n, found.at[m.unit_number] = found.n + n, n
      end
    end
    if held then
      for _, r in ipairs(held.stores[item] or {}) do add(r.entity) end
    else
      for _, m in ipairs(stored_in(e.surface, e.force, item)) do add(m) end
    end
    asked.of[id] = found
  end
  local n = found.n
  for unit, k in pairs(skip and found.at or {}) do -- (a sum: no order in it)
    if skip[unit] then n = n - k end
  end
  return n
end

-- How many of an item a take by `row` would bring: `of(item, need, quality)` (`quality` nil: normal). `need`: how many are asked for; nil: all that is there to be brought, for who
-- doesn't know yet (a bill), what is still being made not among it. Asked of the taking itself (`take_steps`), so the two can't disagree. `opts`: `by`
-- (the player whose order it is), `exclude` (a unit number or a set) and `made_of`, as the take will be asked. While the base isn't read: what shows, with
-- the index's reading of the force's added, and true (what lies far off isn't in it: "not read yet" is never "none").
function M.have(rec, row, opts)
  opts = opts or {}
  local out, look = opts.exclude, {} -- (one look for all the items of a bill: the lookup is for one decision)
  return function(item, need, quality)
    local most = not need
    need = need or ALL
    local _, n, looking = M.take_steps(rec, item, need, nil, {row = row, by = opts.by, quality = quality, exclude = out, most = most, look = look, made_of = opts.made_of, own_part = opts.own_part, part = true})
    if not looking then return n, false end
    local seen = skipped(out)
    for _, line in ipairs(M.where(rec, {item = item, need = need - n, quality = quality, row = row, exclude = out, most = most, look = look, by = opts.by, made_of = opts.made_of}).lines) do n, seen[line.unit] = n + line.avail, true end
    if decide.row(row, opts.by).force then n = n + M.by_index(rec, item, quality, seen) end
    return math.min(n, need), true
  end
end
end
