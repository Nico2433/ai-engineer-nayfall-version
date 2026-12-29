-- Supply: where can `item` be had, THE one choice. All that hold some are gathered - 1 own (the engineer's own buildings and the chests it
-- was given to build from or store in: jobs_own_stock), 2 given (the owner's chests, those inside the places it remembers:
-- supply_given, and a machine pinged for this order), 3 the force's production (base_supply, only with its map setting on) within its radius and its landing pads, 4 farther off:
-- its own chests past the first (`own`: an outpost's) and the force's anywhere on the surface (base_supply.far, the same setting) - and
-- supply_choice.lua says to which of them it goes, by what each brings and how far it is. The tiers' order only decides between about
-- equally good ones. Past base_supply.WALK (own, given) or base_supply's radius a place counts only when what it gives is worth the walk
-- (base_supply.worth). No storage of its own: tier 1 and 3 keep theirs (rec.own_view, base_supply's views), tier 2 rec.given_view.
-- Who owns what: tier 1's own_ok and tier 2's jobs_chests.allowed_chests decide what may be taken; tier 3's rules are base_supply's.
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local put_away = require("scripts.core.put_away")
local shared = require("scripts.job.jobs_shared")
local containers = require("scripts.core.containers")
local goals = require("scripts.production.goals")
local base_supply = require("scripts.job.base_supply")
local supply_given = require("scripts.production.supply_given")
local by_type = require("scripts.core.built")
local jobs_supply = require("scripts.job.jobs_supply")
local working_stock = require("scripts.job.working_stock")
local choice = require("scripts.knowledge.supply_choice")
local chest_spare = require("scripts.production.chest_spare")
local jobs = require("scripts.job.jobs_shared").facade
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local making = require("scripts.job.jobs_machines").making
local memory = require("scripts.crew.memory")
local index = require("scripts.production.index")
local feeders = require("scripts.core.feeders")
local geometry = require("scripts.core.geometry")
local rates = require("scripts.core.rates")
local where = require("scripts.core.where")

local P = {}
local LOOKS = 24 -- its own machines asked for their arms, in one look

-- (What it is taken out of: a machine's output, a chest's contents, a trunk.)
local function inventory_of(m)
  return containers.is_vehicle(m.type) and containers.trunk_of(m) or m.get_output_inventory() or m.get_inventory(defines.inventory.chest)
end

-- (What `m` holds of the item, and the inventory it comes out of.)
local function holding(m, id)
  local inv = inventory_of(m)
  return inv and inv.get_item_count(id) or 0, inv
end

-- A set of unit numbers from `exclude` (a unit number or a set of them), a copy: the tiers add their own to it.
local function skipped(exclude)
  local out = {}
  if type(exclude) == "table" then
    for u in pairs(exclude) do out[u] = true end -- (a set: the copy's order is no decision)
  elseif exclude then
    out[exclude] = true
  end
  return out
end

-- What was given: the chests, and the machines pinged for this order.
local function given_places(rec)
  local out = {}
  for _, list in ipairs({supply_given.list(rec), jobs.given_machines(rec)}) do
    for _, m in ipairs(list) do out[#out + 1] = m end
  end
  return out
end

-- (Tiers 3 and 4 never count an own or given building: the shared sum leaves them out.)
local function apart(rec, skip)
  for _, c in ipairs(given_places(rec)) do skip[c.unit_number] = true end
  local own = rec.built or {}
  return setmetatable(skip, {__index = function(_, unit) return own[unit] ~= nil end})
end

-- The force's chests that hold `item`, for base_supply.far, by the index's reading (a minute old at most), or nil while there is none.
local function chests_with(surface, force, item)
  local held = index.get(surface, force)
  if not held then return nil end
  local out = {}
  for _, r in ipairs(held.stores[item] or {}) do
    if r.chest and r.entity.valid and r.entity.type == "container" then out[#out + 1] = r.entity end
  end
  return out
end

-- The places for `need` of `item`, in the order it walks them from `opts.at` (default: where it stands), each {tier, entity, unit, inv, avail,
-- x, y, own (a far one of its own), kind and entry (the force's: base_supply's)}; whether they bring it all; whether the base is still being
-- looked through (not a shortage yet); and why the nearest chest holding it was refused, when none may be taken from. When not all of it can be
-- had: the fullest first, none far off. `opts`: exclude (a unit number or a set: never taken from), min_tier, max_tier (default 1 to 4). What is
-- farther than base_supply's radius is looked for only when nothing nearer brings it, and not gone to while the base is still being looked through
-- (`anyway`: that has taken long enough). `own_work`: not an explicit give, so what an order had it put in a chest stays there.
-- `spare`: what a chest keeps for what it feeds stays too (chest_spare). `part`: the far ones too when they don't bring it all.
function P.plan(rec, item, quality, need, opts)
  opts = opts or {}
  quality = quality or "normal"
  local id, normal = {name = item, quality = quality}, quality == "normal"
  local min, max = opts.min_tier or 1, opts.max_tier or 4
  local here, skip = rec.entity.position, skipped(opts.exclude)
  local at, on = opts.at or here, base_supply.on()
  local list, spare = {}, opts.spare and chest_spare.counter(rec)
  -- (What of the `n` it holds may go: of a chest, less what it keeps for what it feeds; none of one gone since it was looked at.)
  local function free(m, n)
    if not m.valid then return 0 end
    return spare and n > 0 and containers.is_chest(m.type) and spare(m, item, true, true, quality) or n
  end
  -- (An own or given place; past NEAR only when it is worth the walk.)
  local function add(tier, m, far)
    local n, inv = holding(m, id)
    n = free(m, n)
    if n <= 0 or goals.fuel_chest(m) or opts.own_work and put_away.holds(rec, m, item) then return end
    if tier == 1 and jobs_supply.siblings(rec, m) then return end -- (marked for another engineer since the own list was made)
    if not base_supply.going(rec, m, item, need, n) then return end
    local p = m.position
    list[#list + 1] = {tier = tier, own = far, entity = m, unit = m.unit_number, inv = inv, avail = n, x = p.x, y = p.y,
      lag = choice.LAG[far and 1 or tier]}
  end
  -- (Its own machine that an arm empties counts as farther off, unless a point of the request is on it. Asked only of those it would go to,
  -- LOOKS at most: with all of so many emptied by arms, so is the rest of the works.)
  local asked, armed = {}, 0
  local function choose()
    while true do
      local stops, covers, cost = base_supply.choose(list, need, at, item, quality)
      local before = armed
      local function ask(c)
        if c.tier ~= 1 or c.own or asked[c.unit] then return end
        asked[c.unit] = true
        local lag = jobs_own_stock.arm_lag(rec, c.entity, armed >= LOOKS)
        if lag > 0 then armed, c.lag = armed + 1, lag end
      end
      for _, c in ipairs(stops) do ask(c) end
      if armed == before then return stops, covers, cost end
      if armed >= LOOKS then for _, c in ipairs(list) do ask(c) end end
    end
  end

  local own_list = jobs_own_stock.own_sources(rec)
  for _, m in ipairs(own_list) do
    if min <= 1 and m.valid and not skip[m.unit_number] and not base_supply.kit(rec, m) then add(1, m) end
  end
  local given = max >= 2 and given_places(rec) or {}
  for _, c in ipairs(own_list) do skip[c.unit_number] = true end
  for _, c in ipairs(given) do
    if min <= 2 and not skip[c.unit_number] then add(2, c) end
  end
  for _, c in ipairs(given) do skip[c.unit_number] = true end
  local far_skip = skipped(skip)
  apart(rec, skip)
  local looking = false
  if min <= 3 and max >= 3 and on then
    local held
    held, looking = base_supply.holders(rec, item, quality, need, skip, at)
    for _, c in ipairs(held) do
      if free(c.entity, c.avail) > 0 then c.tier, list[#list + 1] = 3, c end
    end
  end
  local stops, covers, cost = choose()
  if covers and (cost <= base_supply.RADIUS or not looking and (max < 4 or not normal)) then return stops, true end
  if looking and not (covers and opts.anyway) then return stops, false, true end
  if max < 4 or not normal then return stops, covers end

  local near, seen, why = #list, {}, nil
  for _, c in ipairs(list) do seen[c.unit] = true end
  local res = base_supply.reservations(rec.entity.surface)
  for _, type in ipairs(containers.CHEST_TYPES) do
    for unit, c in pairs(by_type.of(rec, type)) do -- (the choice breaks ties by unit number: the order is no decision)
      if c.valid and not far_skip[unit] and c.get_item_count(id) > 0 and jobs_own_stock.own_ok(rec, c, res) and not base_supply.kit(rec, c) then
        add(4, c, true)
      end
    end
  end
  if on then
    local far
    far, why = base_supply.far(rec, item, need, skip, chests_with)
    for _, c in ipairs(far) do
      if not seen[c.unit] and free(c.entity, c.avail) > 0 then c.tier, list[#list + 1] = 4, c end
    end
  end
  if #list > near then
    local farther, all = choose()
    if all or opts.part then return farther, all end
    for i = #list, 1, -1 do if list[i].tier == 4 then table.remove(list, i) end end
  end
  return stops, covers, false, why
end

-- The source to go to first for `need` (default 1) of `item` (P.plan: an entry of its list; the fullest near one when not all of it can be had),
-- or nil and why the nearest chest holding it was refused, or "scanning" while the base is being looked through and nothing near brings it.
function P.find(rec, item, quality, need, opts)
  local stops, _, looking, why = P.plan(rec, item, quality, need or 1, opts)
  if looking then return "scanning" end
  return stops[1], stops[1] == nil and why or nil
end

-- What stands where it would go for it, for who weighs one kind against another before it asks for any (the kit: which gun, whose ammo): a
-- lookup `stock(item)` -> how many, each kind asked of P.plan when it is first looked up; what stands in any place at all (a set of names: only these
-- may be there); and whether the base is still being looked through. `opts`: P.plan's.
local ALL = 1000000
function P.stock(rec, opts)
  local e, names, looking, known = rec.entity, {}, nil, {}
  local function see(m)
    local inv = m.valid and inventory_of(m)
    for _, s in ipairs(inv and inv.get_contents() or {}) do names[s.name] = true end
  end
  local places = {jobs_own_stock.own_sources(rec), given_places(rec), base_supply.on() and base_supply.pads(e.surface, e.force) or {}}
  for _, list in ipairs(places) do for _, m in ipairs(list) do see(m) end end
  for _, type in ipairs(containers.CHEST_TYPES) do
    for _, c in pairs(by_type.of(rec, type)) do see(c) end -- (its own far off too; `names` is a set: no order in it)
  end
  if base_supply.on() then
    -- (The force's chests anywhere: by the index's reading, a minute old at most. What lies in them now is P.plan's to read.)
    local around, held = base_supply.surplus(rec, ALL), index.get(e.surface, e.force)
    looking = not (around and held)
    for name in pairs(held and held.stores or {}) do names[name] = true end -- (a set: no order in it)
    -- (`surplus` names what is of another quality "item/quality": no item's name, and P.plan is asked for normal ones here.)
    for _, s in ipairs(around or {}) do if prototypes.item[s.item] then names[s.item] = true end end
  end
  local function had(item, need, max_tier, part)
    local n = 0
    for _, s in ipairs((P.plan(rec, item, "normal", need, {exclude = opts.exclude, spare = opts.spare, own_work = opts.own_work, max_tier = max_tier, part = part}))) do
      n = n + s.avail
    end
    return n
  end
  return function(item)
    local n = names[item] and known[item] or 0
    if names[item] and not known[item] then
      n = had(item, ALL, 3)
      -- (Less than a stack near: what the places farther off bring of one, or of it. Asked for one, a chest of hundreds there counted as one.)
      local stack = prototypes.item[item].stack_size
      if n < stack then n = math.max(n, had(item, stack, nil, true)) end
      known[item] = n
    end
    return n
  end, names, looking
end

-- The building it has or was given to go to first for `need` of `item` of `quality` (P.plan), one that keeps none of it for what it feeds, or
-- nil. On base_supply's table: build_ghosts asks it, and the job layer may not require this file.
local SOURCES = 12 -- most buildings looked at
function base_supply.source_near(rec, item, quality, need)
  local used, spare = {}, chest_spare.counter(rec)
  for _ = 1, SOURCES do
    local src = P.find(rec, item, quality, need, {max_tier = 2, exclude = used})
    if type(src) ~= "table" then return nil end
    used[src.unit] = true
    local m = src.entity
    -- (What is asked for is the part itself to a chest given to build from, as to get_items: not kept for a belt.)
    local given = shared.facade.given(rec, m)
    if not base_supply.barred(rec, m) and base_supply.may_take(rec, m) and spare(m, item, true, given, quality) > 0 then return m end
  end
end

-- How many of `item` `m` holds in some quality but normal, and which.
local function other_quality(m, item)
  for _, q in ipairs(sorted.keys(prototypes.quality)) do
    local n = q ~= "normal" and q ~= "quality-unknown" and holding(m, {name = item, quality = q}) or 0
    if n > 0 then return n, q end
  end
  return 0
end

-- (What the force has round the engineer.)
local MACHINES, VEHICLES = {furnace = true, ["assembling-machine"] = true}, {["cargo-wagon"] = true, car = true, ["spider-vehicle"] = true}
local function round_here(e, types, at)
  return e.surface.find_entities_filtered{type = types, force = e.force, position = at or e.position, radius = jobs_supply.SUPPLY_RADIUS}
end

-- Of what holds `item` in any quality, the ASKED best for `need` of it (those with enough by how near, then the fullest), for P.left to ask whether it may
-- take there: chests anywhere and machines round the engineer, by the index's reading (made now when there is none yet: the order is answered
-- now), and what stands in chests and, with `need`, vehicles and pads by now. `better`: which of two goes first. `skip`: unit numbers left out.
local ASKED = 24
local function best_holders(e, item, need, skip, better)
  local top, seen, here = {}, {}, e.position
  local function put(m, unit, n, at)
    if n <= 0 or seen[unit] or skip[unit] then return end
    seen[unit] = true
    local c = {entity = m, n = n, far = util.distance(at, here), enough = need and n >= need or false}
    if #top == ASKED and not better(c, top[ASKED]) then return end
    local i = #top
    while i > 0 and better(c, top[i]) do i = i - 1 end
    table.insert(top, i + 1, c)
    top[ASKED + 1] = nil
  end
  local function live(list)
    for _, m in ipairs(list) do
      local inv, n = m.valid and inventory_of(m), 0
      for _, st in ipairs(inv and inv.get_contents() or {}) do n = st.name == item and n + st.count or n end
      if n > 0 then put(m, m.unit_number, n, m.position) end
    end
  end
  live(round_here(e, containers.CHEST_TYPES))
  if need then
    live(round_here(e, sorted.keys(VEHICLES)))
    live(base_supply.pads(e.surface, e.force))
  end
  local held = index.get(e.surface, e.force)
  if held then
    for _, r in ipairs(held.stores[item] or {}) do
      if r.entity.valid and (r.chest or util.distance(r, here) <= jobs_supply.SUPPLY_RADIUS and MACHINES[r.entity.type]) then put(r.entity, r.unit, r.count, r) end
    end
  else
    for _, type in ipairs(containers.CHEST_TYPES) do live(base_supply.standing(e.surface, e.force, type)) end
    live(round_here(e, sorted.keys(MACHINES)))
  end
  return top
end

-- What the choice above leaves alone of `item`, and why, for the words of who asked in vain: the nearest place of the force's with `need` of it
-- that it wouldn't go to by itself, the fullest when none has that many (own and given ones near, and with the force's production on what it may
-- take within its radius, are the choice's; a kit chest, a line's fuel, a rocket's hold and what a goal reserves are never named), {n, x, y,
-- entity, name, quality (when not normal), more (there are others), why (base_supply.left_alone: it may not take there), stays (none but what a
-- chest keeps for what draws on it: base_supply.stays), off (it may, but it is
-- this many tiles off, past where it looks for one order; neither: a vehicle of its own, which it plans no trip to)}, or nil. `need`: so many are to be fetched now: landing pads and vehicles count too
-- (planning asks for a pad by itself, outside.have). None (a supply is planned): the fullest.
-- `all`: how many they hold together, of the ASKED it looks at; `who`: the player who built it, when not the engineer's owner. What it was told not to take from
-- (memory.told_no) is never named, nor is `exclude` (a unit number).
function P.left(rec, item, need, exclude)
  local e, counted, look = rec.entity, {}, {}
  for _, list in ipairs({jobs_own_stock.own_sources(rec), given_places(rec)}) do
    for _, c in ipairs(list) do
      if c.valid then counted[c.unit_number] = true end
    end
  end
  local res, radius = base_supply.reservations(e.surface), base_supply.on() and base_supply.RADIUS
  local best, holders, all, normal = nil, 0, 0, {name = item, quality = "normal"}
  local function better(a, b)
    if a.enough ~= b.enough then return a.enough end
    if a.enough then return a.far < b.far end
    return a.n > b.n
  end
  local top = best_holders(e, item, need, exclude and {[exclude] = true} or {}, better)
  -- (`staying`: what the force's chests keep for what draws on them, which isn't there to be had.)
  local function look_at(count, staying)
    for _, c in ipairs(top) do
      local m = c.entity
      local n, quality = count(m)
      -- (Asked once of each: of the normal ones, which both looks see.)
      if n > 0 and radius and not quality and not VEHICLES[m.type] and c.ok == nil then
        c.stay, c.why, c.ok = base_supply.stays(rec, m, item, n, look)
        c.ok = c.ok == true
      end
      local stay = not quality and c.stay or 0
      n = staying and stay or n - stay
      if n > 0 and not memory.told_no(rec, m) and (quality or not counted[m.unit_number]) and not base_supply.kit(rec, m) and not containers.hands_off(m)
          and not goals.fuel_chest(m) and not base_supply.reserved(m, res) and (quality or VEHICLES[m.type]
            or staying or not (c.ok and c.far <= radius)) then
        holders, all = holders + 1, all + n
        local new = {n = n, quality = quality, entity = m, far = c.far, stays = staying and c.why or nil, enough = need and n >= need or false}
        if not best or better(new, best) then best = new end
      end
    end
  end
  look_at(function(m) return (holding(m, normal)) end)
  if not best then look_at(function(m) return other_quality(m, item) end) end
  if not best and radius then look_at(function(m) return (holding(m, normal)) end, true) end
  if not best then return nil end
  local m = best.entity
  local p, d = m.position, best.far
  local user = m.last_user
  best.x, best.y, best.more, best.all = p.x, p.y, holders > 1, all
  best.who = user and user.index ~= rec.owner and user.name or nil
  best.name = containers.is_chest(m.type) and "chest" or m.type == "cargo-landing-pad" and "landing pad" or m.name
  best.why = best.stays or base_supply.left_alone(rec, m, look, item)
  best.off = not best.why and d > (base_supply.its_own(rec, m) and base_supply.WALK or base_supply.RADIUS) and math.floor(d) or nil
  return best
end

-- How many a take of `item` from `m` may bring once it is there, its working stock included (kind_take), or nil: half of what a
-- machine has ready, or of what a chest has to spare. A place it may take from only because this request points at it gives what is needed, no more.
function P.upto(rec, m, item)
  if not working_stock.raw(item) or not base_supply.lasting(rec, m) then return nil end
  if containers.is_chest(m.type) then return chest_spare.half(rec, m, item) end
  return math.floor(holding(m, {name = item, quality = "normal"}) / 2)
end

-- Appends to `steps` the takes that bring `left` more of `item`, planned from where the steps before them leave the engineer. Returns what no
-- source has, how many the steps bring, whether the base is still being looked through (not a shortage yet), why the nearest chest holding it
-- was refused, and from how many far chests together it comes (nil: not from several). `opts`: P.plan's.
-- Each has `more`: what it doesn't bring once it is there (the chest is gone, emptied, no longer allowed) is asked for again (kind_steps) with
-- what stands there of this plan's `opts`: `exclude`, a set, `max_tier`, `spare` and `own_work`.
function P.take_steps(rec, item, left, steps, opts)
  opts = opts or {}
  if left <= 0 then return left, 0 end
  local last = steps[#steps]
  local at = last and (last.from or last.x and last) or nil
  local stops, covers, looking, why = P.plan(rec, item, "normal", left, {exclude = opts.exclude, min_tier = opts.min_tier, max_tier = opts.max_tier, spare = opts.spare,
    own_work = opts.own_work, at = at, anyway = opts.anyway})
  if looking then return left, 0, true end
  if not covers then choice.route(stops, at or rec.entity.position) end
  local fetched, far = 0, 0
  local more = {exclude = skipped(opts.exclude), max_tier = opts.max_tier, spare = opts.spare, own_work = opts.own_work}
  for _, src in ipairs(stops) do
    local n = math.min(src.avail, left)
    if src.tier >= 3 and not src.own then
      -- (The force's: withdrawn by an errand, which reads it all again.)
      steps[#steps + 1] = {action = "collect", item = item, count = n, more = more, from = {x = src.x, y = src.y, unit = src.unit}}
    else
      steps[#steps + 1] = {action = "take", item = item, count = n, more = more, x = src.x, y = src.y, expect_unit = src.unit,
        upto = P.upto(rec, src.entity, item)}
    end
    if src.tier == 4 then far = far + 1 end
    left, fetched = left - n, fetched + n
  end
  return left, fetched, false, why, far > 1 and far or nil
end

-- What the force's machines round here, or round its home where the drills would go up, that aren't the engineer's own are making of `item`, a second: what it can have as it comes (it may take
-- there, and only an arm into a chest it may take from empties it; no more is counted once that is `enough`), what it can't (it goes off on
-- a belt, or isn't its to take), and the nearest of those.
local function made_here(rec, item, enough, exclude)
  local e, look, had, other, near = rec.entity, {}, 0, 0, nil
  local function may(m) return base_supply.may_take(rec, m, nil, look) end
  local function stays(m)
    local arms, loaders = feeders.taking(m)
    if loaders[1] then return false end
    for _, arm in ipairs(arms) do
      local into = arm.drop_target
      if not (into and containers.is_chest(into.type) and may(into)) then return false end
    end
    return true
  end
  -- (By the index's reading; made now when there is none yet.)
  local home, held, all = where.home_or_spawn(rec), index.get(e.surface, e.force), {}
  for _, r in ipairs(held and held.machines[item] or {}) do
    local near = util.distance(r, e.position) <= jobs_supply.SUPPLY_RADIUS or util.distance(r, home) <= jobs_supply.SUPPLY_RADIUS
    if near and r.entity.valid and MACHINES[r.entity.type] then all[#all + 1] = r.entity end
  end
  for _, at in ipairs(held and {} or {e.position, home}) do
    for _, m in ipairs(round_here(e, sorted.keys(MACHINES), at)) do all[#all + 1] = m end
  end
  local seen = {}
  for _, m in ipairs(all) do
    local recipe = m.unit_number ~= exclude and not seen[m.unit_number] and making(m, item)
    seen[m.unit_number] = true
    if recipe and not base_supply.its_own(rec, m) and not memory.told_no(rec, m) then
      local rate = m.crafting_speed / recipe.energy * rates.yield(recipe, item, rates.standing_bonus(m, recipe))
      if util.distance(m.position, e.position) <= jobs_supply.SUPPLY_RADIUS and may(m) and stays(m) then
        had = had + rate
        if had >= enough then break end
      else
        other = other + rate
        if not near or util.distance(m.position, e.position) < util.distance(near.position, e.position) then near = m end
      end
    end
  end
  return had, other, near
end

-- THE question before drills are built for `n` more of `item` than the engineer holds and has near (an order's plan, what ghosts lack, drills
-- that found no room). In order: "fetch", places farther off that it may take from bring it all (the takes are appended to `steps`); "wait",
-- the base makes it where it may take it, all of it within COMES (second result: for how long at most); "ask", and what to ask: somebody has
-- it, or makes it that fast, and it isn't the engineer's to take yet. Nil when nobody does, or it was told no: the drills. `what`: what it is for.
-- (COMES is GHOST_TICKS, the time one part of a build may take. Three burner drills give 0.75 a second once they are fetched, placed and
-- lit, a few minutes' work by itself: up to here the base is the faster way.)
local COMES = 5 * 3600
function base_supply.before_drills(rec, item, n, steps, exclude, what)
  local takes = {}
  if P.take_steps(rec, item, n, takes, {min_tier = 4, exclude = exclude}) <= 0 then
    for _, s in ipairs(steps and takes or {}) do steps[#steps + 1] = s end
    return "fetch"
  end
  local enough = n / (COMES / 60)
  local had, other, near = made_here(rec, item, enough, exclude)
  if had >= enough then return "wait", COMES end
  local left = P.left(rec, item, n, exclude)
  local stands = left and not left.quality and not left.stays and left.all >= n
  if not stands and had + other < enough then return nil end
  local text = "for " .. (what or "the order") .. " you lack " .. n .. " more " .. item .. " (you hold " .. rec.entity.get_item_count(item) .. "): "
  local yes, at
  local function place(p, more)
    return "memory {\"action\":\"place\",\"name\":\"" .. item .. "\",\"x\":" .. p.x .. ",\"y\":" .. p.y .. more .. "}"
  end
  if stands then
    at = left
    text = text .. left.n .. " " .. item .. " in " .. (left.who and (left.who .. "'s ") or "the ") .. left.name .. " at " .. geometry.short_text(left) ..
      (left.more and (", " .. left.all .. " with the others") or "") .. ": " .. (left.why and "not yours to take from yet" or left.off and (left.off .. " tiles off, farther than you go by yourself for this") or "take it from there first")
    yes = containers.is_chest(left.entity.type) and "call " .. place(left, "")
      or "call take {\"x\":" .. left.x .. ",\"y\":" .. left.y .. ",\"item\":\"" .. item .. "\",\"count\":" .. n .. "}"
  else
    at = near and near.position or rec.entity.position
    text = text .. "the base makes about " .. math.floor((had + other) * 60) .. " a minute of it (" .. (near and (near.name .. " at " .. geometry.short_text(at)) or "round here") ..
      "), but " .. (near and (base_supply.left_alone(rec, near) or util.distance(near.position, rec.entity.position) > jobs_supply.SUPPLY_RADIUS and
        "that is farther than you go by yourself for this") or "it goes off on belts, and you take none from those")
    yes = "a memory place call like the next one, without take, at a chest that gets it, or the map setting turned on"
  end
  return "ask", text .. ". No drills are built for it. If they already said to take it from the base, that is the yes; else ask them now. " ..
    "Yes: " .. yes .. ", then the same order again. No: call " .. place(at, ",\"take\":false")
end

return P
