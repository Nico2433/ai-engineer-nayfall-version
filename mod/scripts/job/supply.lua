-- Supply: where can `item` be had, THE one choice. All that hold some are gathered - own (the engineer's own buildings and the chests it was given
-- to build from or store in: jobs_own_stock), given (the owner's chests, those inside the places it remembers: supply_given, and a machine
-- pinged for this order), the force's production (base_supply, only with its map setting on) within its radius and its landing pads, and
-- farther off its own chests past the first (an outpost's) and the force's anywhere on the surface (base_supply.far, the same setting).
-- P.where gathers what stands where, supply_decide works out from it which of them it goes to by the row of who asks, and supply_choice by
-- what each brings and how far it is. Past base_supply.WALK (own, given) or base_supply's radius a place counts only when what it gives is
-- worth the walk (base_supply.worth). No storage of its own: own and the force's keep theirs (rec.own_view, base_supply's views), given
-- rec.given_view. Who owns what: own_ok and jobs_chests.allowed_chests decide what may be taken of the first two; the force's rules are
-- base_supply's.
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local put_away = require("scripts.core.put_away")
local left_pack = require("scripts.crew.left_pack")
local shared = require("scripts.job.jobs_shared")
local containers = require("scripts.core.containers")
local goals_ledger = require("scripts.knowledge.goals_ledger")
local base_supply = require("scripts.job.base_supply")
local supply_given = require("scripts.job.supply_given")
local supply_goal_chests = require("scripts.job.supply_goal_chests")
local by_type = require("scripts.core.built")
local jobs_supply = require("scripts.job.jobs_supply")
local working_stock = require("scripts.job.working_stock")
local choice = require("scripts.knowledge.supply_choice")
local how_near = require("scripts.knowledge.calm")
local decide = require("scripts.job.supply_decide")
local chest_spare = require("scripts.job.chest_spare")
local jobs = shared.facade
local words = require("scripts.words.init")
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local jobs_policy = require("scripts.job.jobs_policy")
local jobs_machines = require("scripts.job.jobs_machines")
local making, fed_by_drill, takeable = jobs_machines.making, jobs_machines.fed_by_drill, jobs_machines.takeable
local crafts = require("scripts.crew.crafts")
local handcraft = require("scripts.core.handcraft")
local memory = require("scripts.crew.memory")
local index = require("scripts.knowledge.index")
local feeders = require("scripts.core.feeders")
local geometry = require("scripts.core.geometry")
local rates = require("scripts.core.rates")
local where = require("scripts.core.where")

local P = {}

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

-- Of the buildings in `list` those that hold each item: into `by`, {[item] = {building, ...}}, each looked into once.
local function by_item(list, by)
  for _, m in ipairs(list) do
    local inv = m.valid and inventory_of(m)
    for _, stack in ipairs(inv and inv.get_contents() or {}) do
      local at = by[stack.name] or {}
      by[stack.name] = at
      if at[#at] ~= m then at[#at + 1] = m end -- (its other qualities)
    end
  end
  return by
end

-- What was given: the chests, and the machines pinged for this order.
local function given_places(rec)
  local out = {}
  for _, list in ipairs({supply_given.list(rec), jobs.given_machines(rec)}) do
    for _, m in ipairs(list) do out[#out + 1] = m end
  end
  return out
end

P.given_places = given_places

-- (The force's places never count an own or given building: the shared sum leaves them out.)
local function apart(rec, skip, given)
  for _, c in ipairs(given) do skip[c.unit_number] = true end
  return setmetatable(skip, {__index = function(_, unit) return by_type.own(rec, unit) end})
end

-- The force's chests that hold `item`, for base_supply.far, by the index's reading (a minute old at most), or nil while there is none.
local function chests_with(surface, force, item)
  local held = index.get(surface, force)
  if not held then return nil end
  local out = {}
  for _, r in ipairs(held.stores[item] or {}) do
    if r.chest and r.entity.valid then out[#out + 1] = r.entity end
  end
  return out
end

-- Its own places for the long way (decide.makers), as machines: kept with the own view for its 30 ticks (`making` and `fed_by_drill` look at
-- recipes and drills, which a few hundred own buildings make costly to ask every decision). Each is checked again when it's reached.
local function own_makers(rec, item, exclude, between)
  local view = jobs_own_stock.kept_view(rec)
  local key = item .. "|" .. tostring(exclude) .. "|" .. tostring(between)
  local found = view.items[key]
  if not found then
    local list = {}
    for _, m in ipairs(view.list) do
      if m.valid and m.unit_number ~= exclude and not base_supply.kit(rec, m) then
        local n, p = takeable(m, item), m.position
        list[#list + 1] = {entity = m, unit = m.unit_number, x = p.x, y = p.y, n = n, makes = n <= 0 and (making(m, item) or between and jobs_machines.between_crafts(m, item) or fed_by_drill(m, item)) and true}
      end
    end
    found = {}
    for i, p in ipairs(decide.makers(list, rec.entity.position, function(p) return jobs_own_stock.arm_lag(rec, p.entity) > 0 end)) do
      found[i] = p.entity
    end
    view.items[key] = found
  end
  local out = {}
  for _, m in ipairs(found) do
    if m.valid then out[#out + 1] = {entity = m, unit = m.unit_number} end
  end
  return out
end

-- What its own machines that are making `item` can bring of it, `most` at most: what a row that waits at them counts besides what lies.
-- `till`: for who waits to that tick and no longer.
local function being_made(rec, item, most, till)
  local n, first = 0, nil
  for _, p in ipairs(own_makers(rec, item, nil, till ~= nil)) do
    local k = jobs_machines[till and "brings_by" or "brings"](p.entity, item, most - n, till)
    n, first = n + k, first or k > 0 and p.entity or nil
    if n >= most then break end
  end
  return n, first
end

-- Adds to `names` (a set) what its own machines are set to make.
local function add_made(rec, names)
  for _, m in ipairs(jobs_own_stock.kept_view(rec).list) do
    local recipe = m.valid and m.type == "assembling-machine" and m.get_recipe()
    for _, p in ipairs(recipe and recipe.products or {}) do
      if p.type == "item" then names[p.name] = true end
    end
  end
end

-- The chests given to it that hold some and the machines pinged for this order, after `have` (a set of units) and, with a `need`, those worth it.
local function given_after(rec, item, exclude, have, need)
  local list = {}
  for _, got in ipairs({jobs.given_chests(rec, item, exclude), jobs.given_machines(rec, item, exclude)}) do
    for _, c in ipairs(got) do
      local p = c.position
      list[#list + 1] = {entity = c, unit = c.unit_number, x = p.x, y = p.y, n = takeable(c, item), kit = base_supply.kit(rec, c) or nil}
    end
  end
  return decide.given(list, have, need, {here = rec.entity.position, stack = prototypes.item[item].stack_size, raw = working_stock.raw(item)})
end

-- How many of `name` the row `row_name` may take out of its own or given chest `c`, for who has its chests already: less what the chest
-- keeps for what it feeds and nothing of what an order had put there, as the row has it. Never out of a kit chest.
function P.chest_has(rec, row_name)
  local row, spare = decide.row(row_name), chest_spare.counter(rec)
  return function(c, name)
    local n = c.get_item_count({name = name, quality = "normal"})
    if n <= 0 or base_supply.kit(rec, c) then return 0 end
    if row.put_away == "left" and put_away.holds(rec, c, name) then return 0 end
    return row.keeps == "left" and math.max(math.min(n, spare(c, name, true, true, "normal")), 0) or n
  end
end

-- How many of `name` arming may take out of the gear chest `c`, by the gear's row: its own store (a kit chest) whole, another as
-- any place that row takes from.
function P.gear_has(rec)
  local has = P.chest_has(rec, "gear")
  return function(c, name)
    local n = c.get_item_count({name = name, quality = "normal"})
    if n > 0 and base_supply.kit(rec, c) then return math.max(0, n - left_pack.others(rec, c, name)) end
    return has(c, name)
  end
end

-- Where an order looks for `item`, the machines and chests alone (the long way's, decide.makers and decide.given), for who still goes round them
-- itself. `exclude`: a unit number left out. `need`: a given chest far off only when what it gives of that many is worth the walk.
-- `between`: an assembler between crafts too, for a row that was planned to wait there (brings_by).
function P.machines_with(rec, item, exclude, need, between)
  local out, have = {}, {}
  for _, p in ipairs(own_makers(rec, item, exclude, between)) do out[#out + 1], have[p.unit] = p.entity, true end
  for _, p in ipairs(given_after(rec, item, exclude, have, need)) do out[#out + 1] = p.entity end
  return out
end
jobs.machines_with = P.machines_with

-- The engineer's kit chests that hold `item`, but those of `skip`, nearest first.
local function kit_places(rec, item, skip, quality)
  local out, at = {}, rec.entity.position
  -- (The given chests with the kit among them: supply_given's list leaves it out.)
  for _, m in ipairs(jobs.given_chests(rec, not quality and item or nil)) do
    local n = not skip[m.unit_number] and base_supply.kit(rec, m) and takeable(m, quality and {name = item, quality = quality} or item) or 0
    if n > 0 then
      local p = m.position
      out[#out + 1] = {entity = m, unit = m.unit_number, x = p.x, y = p.y, n = n, whose = "given", kit = true, d = util.distance(p, at)}
    end
  end
  table.sort(out, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    return a.unit < b.unit
  end)
  return out
end

-- Whether a hand can make `need` more of `item` now, out of what it holds and what is near: none of it the item itself, or a kit chest's.
local function by_hand(rec, item, need, exclude)
  local e = rec.entity
  if not handcraft.can(e, item) then return false end
  local stock = jobs_own_stock.stocked(rec, exclude, false, true)
  local x = handcraft.expand(e, {{item, e.get_item_count(item) + need}}, {stock = function(name) return name ~= item and stock(name) or 0 end})
  return next(x.raw) == nil
end

-- What stands at one place shares its way there (tiles a side).
local PLACE = 16
local function way_to(p) return math.floor(p.x / PLACE) .. "," .. math.floor(p.y / PLACE) end
-- Whether the way to `p` is refused (calm: sure death for an order, three quarters of what it can take for its own work), and whether it was
-- judged just now: once in the own view's 30 ticks for all that stands at one place.
local function deadly(rec, p)
  local who = jobs_policy.by_itself(rec) and "work" or "order"
  local view, at = jobs_own_stock.kept_view(rec), who .. way_to(p)
  view.ways = view.ways or {}
  local new = view.ways[at] == nil
  if new then view.ways[at] = not how_near.may(rec.entity, {x = p.x, y = p.y}, who).go end
  return view.ways[at], new
end

P.look_over = base_supply.look_over
P.ready = base_supply.ready
local NOT_READ = "I'm still looking through the base, ask me again in a moment"
local function refuse() error(util.expected(NOT_READ, {not_read = true}), 0) end
P.refuse = refuse

-- P.where's long way: `ask.exclude` (a unit number or a set) is left out of the round and of the force's; a unit number, of the makers too.
local function long(rec, ask)
  local item, need = ask.item, ask.need or 1
  local own = type(ask.exclude) ~= "table" and ask.exclude or nil -- (a set: the force's alone, after them)
  local kit, keeps = decide.row(ask.row).kit, decide.row(ask.row).keeps == "left"
  local spare = keeps and chest_spare.counter(rec)
  -- (A chest with nothing to spare is no place.)
  local function free(lines)
    for i = spare and #lines or 0, 1, -1 do
      local m = lines[i].entity
      if containers.is_chest(m.type) and spare(m, item, true, true) <= 0 then table.remove(lines, i) end
    end
    return lines
  end
  local a = decide.long(ask, {
    -- (`ask.by`: the player whose order it is.)
    kit = ask.by == rec.owner and function() return kit_places(rec, item, skipped(ask.been or ask.exclude)) end or nil,
    coming = function() return crafts.pending(rec, item) end,
    others = function()
      return jobs_own_stock.stocked(rec, own, true, kit)(item) > 0 or base_supply.available(rec, item, "normal") > 0
    end,
    round = function() return P.where(rec, {item = item, need = need, row = ask.row, exclude = ask.exclude, near = true}) end,
    far_round = function()
      return P.where(rec, {item = item, need = need, row = ask.row, exclude = ask.been or ask.exclude, made = by_hand(rec, item, need, own)})
    end,
    has = function() return jobs_own_stock.stocked(rec, own, false, kit)(item) > 0 or #own_makers(rec, item, own) > 0 end,
    makers = function() return free(own_makers(rec, item, own)) end,
    given = function(have) return free(given_after(rec, item, own, have, need)) end,
    force = function()
      local src, status = base_supply.find(rec, item, "normal", need, skipped(ask.exclude))
      return src, status == "scanning"
    end})
  a.keeps = keeps or nil -- (what goes round them takes no more than a chest has to spare: jobs_own_stock.collected)
  return a
end

-- Where `ask.need` (default 1) of `ask.item` is had, for `ask.row` (supply_decide.ROWS: who asks): supply_decide's answer, each line {entity, unit, x, y, avail,
-- whose, far, kind and entry (the force's: base_supply's)}. The rest of `ask`: quality (default normal), exclude (a unit number or a set: never taken
-- from), near (no farther than what is near), at (where the round starts; default: where it stands), anyway (the base has been looked through for long enough),
-- look (a table of the asker's for many items asked in one go: what its own hold and what each chest feeds is read once),
-- made_of (it is for making the thing wanted, not the thing itself), own_part (a part of it in its own far chest is worth going for).
-- Read here in this order, each only when the row asks for it: its own near it, what was given, the force's round it; farther off only when decide asks.
function P.where(rec, ask)
  if ask.long then return long(rec, ask) end
  local row = decide.row(ask.row, ask.by)
  local item, need, quality = ask.item, ask.need or 1, ask.quality or "normal"
  local id, here, on = {name = item, quality = quality}, rec.entity.position, base_supply.on()
  local skip, spare = skipped(ask.exclude), row.keeps == "left" and (ask.look and ask.look.spare or chest_spare.counter(rec, ask.feeds))

  local look = ask.look
  if look then
    look.spare = spare or look.spare
    look.own = look.own or by_item(jobs_own_stock.own_sources(rec), {})
  end

  local goal_chests = look and look.goal_chests or supply_goal_chests.chests(rec)
  if look then look.goal_chests = goal_chests end
  -- (A chest its owner marked to build from or store in is taken from, in the kit's row too.)
  local function kit(m)
    local role = base_supply.kit(rec, m) and memory.role_of(rec, m)
    return base_supply.kit(rec, m) and role ~= "build" and role ~= "storage"
  end

  -- (What `m`, its own or given, has by now.)
  local function stands(whose, m, far)
    local goal = goal_chests[m.unit_number]
    if goal == "held" or type(goal) == "table" and not on and goal.item == item then return nil end
    local n = holding(m, id)
    -- (`siblings`: marked for another engineer since the own list was made.)
    if n <= 0 or goals_ledger.fuel_chest(m) or whose == "own" and jobs_supply.siblings(rec, m) then return nil end
    local p = m.position
    -- (`belts`: also what an arm or a loader takes to where it can't be told, a belt: out of its own chests, and what parts are made of out of any.)
    local told = not (row.belts == "left" and (ask.made_of or whose == "own" and not memory.role_of(rec, m)))
    return {entity = m, unit = m.unit_number, x = p.x, y = p.y, n = n, whose = whose, far = far, lag = choice.LAG[whose == "own" and 1 or 2],
      keeps = spare and (containers.is_chest(m.type) or row.machines == "left" and whose == "own")
        and n - spare(m, item, true, told, quality) or 0,
      put_away = row.put_away == "left" and put_away.holds(rec, m, item)}
  end
  -- (The force's, weighed and past their floors already. One of them whose own machine needs the item gives none of it. Of a snapshot: one gone since gives nothing.)
  local function forces(places, far)
    for _, p in ipairs(places) do
      p.whose, p.far, p.n = "force", far, p.entity.valid and p.avail or 0
      p.put_away = row.put_away == "left" and p.n > 0 and put_away.holds(rec, p.entity, item)
      p.keeps = spare and p.n > 0 and containers.is_chest(p.entity.type) and spare(p.entity, item, true, true, quality) <= 0 and p.n or 0
    end
    return places
  end

  local near, own, given = {}, jobs_own_stock.own_sources(rec), given_places(rec)
  -- (What its owner gave that the given places above don't list: the kit chests, and a chest it pinged a few minutes ago. Before its own:
  -- a kit chest of its own is still one given to a row that takes from them.)
  for _, m in ipairs(row.kit == "given" and jobs.allowed_chests(rec, quality == "normal" and item or nil, nil, true) or {}) do
    if not skip[m.unit_number] then
      near[#near + 1], skip[m.unit_number] = stands("given", m), true
    end
  end
  for _, m in ipairs(row.own and (look and (look.own[item] or {}) or own) or {}) do
    if m.valid and not skip[m.unit_number] and not kit(m) then near[#near + 1] = stands("own", m) end
  end
  for _, m in ipairs(own) do skip[m.unit_number] = true end
  for _, m in ipairs(row.given and given or {}) do
    if not skip[m.unit_number] then near[#near + 1] = stands("given", m) end
  end
  for _, m in ipairs(given) do skip[m.unit_number] = true end
  local own_far = skipped(skip) -- (before `apart`: with it, all of its own would be left out)
  apart(rec, skip, given)
  local looking = false
  if row.force and on then
    local held
    held, looking = base_supply.holders(rec, item, quality, need, skip, ask.at)
    for _, p in ipairs(forces(held)) do near[#near + 1] = p end
  end

  local refused -- (why the nearest far chest holding it was refused, as a `no`)
  local a = decide.decide({row = ask.row, by = ask.by, need = need, quality = quality, anyway = ask.anyway, near = ask.near, most = ask.most, own_part = ask.own_part}, {
    here = here, at = ask.at or here, looking = looking, near = near,
    stack = prototypes.item[item].stack_size, raw = working_stock.raw(item), made = ask.made,
    emptied = function(p, sure) return jobs_own_stock.arm_lag(rec, p.entity, sure) > 0 end,
    now = function(p) return p.entry and base_supply.now(p.entry, item, quality) end,
    deadly = function(p) return deadly(rec, p) end,
    far = function(gone) -- (`gone`: places left out since it was last asked, or nil)
      local out, res = {}, base_supply.reservations(rec.entity.surface)
      local away = skip
      if gone then
        away = {}
        for _, set in ipairs({skip, gone}) do
          for unit in pairs(set) do away[unit] = true end -- (into a set: the order is no decision)
        end
      end
      for _, type in ipairs(containers.CHEST_TYPES) do
        for unit, c in pairs(by_type.of(rec, type)) do -- (the choice breaks ties by unit number: the order is no decision)
          if c.valid and not own_far[unit] and c.get_item_count(id) > 0 and jobs_own_stock.own_ok(rec, c, res) and not base_supply.kit(rec, c) then
            out[#out + 1] = stands("own", c, true)
          end
        end
      end
      -- (`own_far`: its own alone, the force's aren't looked for.)
      local far, why, no
      if row.far then
        far, why, no = base_supply.far(rec, item, need, away, chests_with, gone and "|calm", not row.force)
        refused = no
        for _, p in ipairs(forces(far, true)) do out[#out + 1] = p end
      end
      return out, why
    end})
  -- (Its own and the given ones that it leaves before what the force's hand refuses.)
  if a.state == "no" then
    local p, code = a.no and a.no.place, a.no and a.no.code
    a.no = p and {code = code, have = p.whose == "force" and holding(p.entity, id) or p.n, at = {name = p.entity.name, x = p.x, y = p.y}, tiles = (code == "far" or code == "death") and math.floor(choice.between(p, here)) or nil}
      or refused and {code = refused.code, have = refused.have, setting = refused.setting, at = refused.at} or {code = "none"}
    a.no.item, a.no.n = item, a.short
  end
  return a
end

-- (A view of P.where, for who still reads tiers: its lines, each with `tier` and `own` (a far one of its own); whether they are a round that brings it
-- all; whether the base is still being looked through; why the nearest chest holding it was refused. `opts`: row (default "any"), exclude, at, anyway.)
local TIER = {own = 1, given = 2, force = 3}
function P.plan(rec, item, quality, need, opts)
  opts = opts or {}
  local a = P.where(rec, {item = item, need = need, quality = quality, row = opts.row or "any", exclude = opts.exclude, at = opts.at, anyway = opts.anyway})
  for _, p in ipairs(a.lines) do p.tier, p.own = p.far and 4 or TIER[p.whose], p.far and p.whose == "own" or nil end
  return a.lines, a.round, a.state == "wait", a.why
end

-- The source to go to first for `need` (default 1) of `item` (P.plan: an entry of its list; the fullest near one when not all of it can be had),
-- or nil and why the nearest chest holding it was refused, or "scanning" while the base is being looked through and nothing near brings it.
function P.find(rec, item, quality, need, opts)
  local stops, _, looking, why = P.plan(rec, item, quality, need or 1, opts)
  if looking then return "scanning" end
  return stops[1], stops[1] == nil and why or nil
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
  -- (A kit chest is named only to an order (`need`) that may not take from it: not its owner's.)
  local guest = need and select(2, util.asking(rec)) ~= "owner"
  local best, holders, all, normal = nil, 0, 0, {name = item, quality = "normal"}
  -- (One it may take from comes before any it would have to ask about: nobody is asked for what can be had.)
  local function better(a, b)
    if a.may ~= b.may then return a.may == true end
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
      local kit = base_supply.kit(rec, m)
      local kept = guest and kit
      if n > 0 and not memory.told_no(rec, m) and (kept or not kit and (quality or not counted[m.unit_number])) and not containers.hands_off(m)
          and not goals_ledger.fuel_chest(m) and not base_supply.reserved(m, res) and (kept or quality or VEHICLES[m.type]
            or staying or not (c.ok and c.far <= radius)) then
        holders, all = holders + 1, all + n
        local new = {n = n, quality = quality, kit = kept or nil, entity = m, far = c.far, stays = staying and c.why or nil, enough = need and n >= need or false,
          may = not staying and c.ok == true or nil}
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
  local why, code, setting
  if not (best.kit or best.stays) then
    local _
    why, _, _, code, setting = base_supply.left_alone(rec, m, look, item)
  end
  best.why = best.kit and base_supply.KIT or best.stays or why
  best.off = not best.why and d > (base_supply.its_own(rec, m) and base_supply.WALK or base_supply.RADIUS) and math.floor(d) or nil
  best.death = best.off and need and deadly(rec, p) or nil
  if best.kit then
    code = "kit"
  elseif best.stays then
    code = base_supply.code(best.stays)
  elseif not best.why then
    code = best.death and "death" or best.off and "far" or best.quality and "quality" or "none"
  end
  best.no = {code = code, item = item, n = need, have = best.all, at = {name = m.name, x = p.x, y = p.y}, owner = best.who, setting = setting,
    tiles = best.off}
  return best
end

-- What to say of `no` (P.where's), or nil. A force's chest that keeps all it has isn't among the places at all, so `where` answers
-- "none" for it: that is still not "none left", it is said where. Only who is about to say it asks: `left` looks past the row, over the
-- chests, a few milliseconds that keep-busy's asks for what nobody has mustn't cost.
function P.said(rec, no)
  local left = no and no.code == "none" and P.left(rec, no.item, no.n)
  if left and left.stays then return words.say({code = "kept", item = no.item, have = left.n, at = left.no.at}) end
  return words.made(no)
end

-- How many a take of `item` from `m` may bring once it is there, its working stock included (kind_take), or nil: half of what a
-- machine has ready, or of what a chest has to spare. A place it may take from only because this request points at it gives what is needed, no more.
function P.upto(rec, m, item)
  if not working_stock.raw(item) or not base_supply.lasting(rec, m) then return nil end
  if containers.is_chest(m.type) then return chest_spare.half(rec, m, item) end
  return math.floor(holding(m, {name = item, quality = "normal"}) / 2)
end

-- The step that takes `n` of the item from a line of P.where: a take at its place, or for the force's, whose errand reads it all again, a
-- collect of it. `more`: what take_steps says of a take that falls short.
function P.step(rec, src, item, n, more, quality)
  if src.whose == "force" then
    return {action = "collect", item = item, quality = quality, count = n, more = more, from = {x = src.x, y = src.y, unit = src.unit}}
  end
  -- (Half of a raw stock is counted of normal alone: of another quality no more than asked is taken anyway.)
  return {action = "take", item = item, quality = quality, count = n, more = more, x = src.x, y = src.y, expect_unit = src.unit,
    upto = not quality and P.upto(rec, src.entity, item) or nil}
end

-- Appends to `steps` the takes that bring `left` more of `item`, planned from where the steps before them leave the engineer. Returns what no
-- source has, how many the steps bring, whether the base is still being looked through (not a shortage yet), why the nearest chest holding it
-- was refused, from how many far chests together it comes (nil: not from several), and that refusal as a `no` (P.where's). `opts`: P.plan's, and
-- `most`: all there is is counted, not taken. `steps` nil: nothing is planned, only counted.
-- `opts.quality`: of that quality alone (nil: normal), and each step says so; what a machine is still making isn't waited for then.
-- Each has `more`: what it doesn't bring once it is there (the chest is gone, emptied, no longer allowed) is asked for again (kind_steps) with
-- what stands there: `exclude`, a set, and `row`.
function P.take_steps(rec, item, left, steps, opts)
  opts = opts or {}
  if left <= 0 then return left, 0 end
  local quality = opts.quality ~= "normal" and opts.quality or nil
  local last = steps and steps[#steps]
  local at = last and (last.from or last.x and last) or nil
  local row = opts.row or "any"
  -- (A row's kit chest and waiting, for a list too; `lists = false`: those are the long way's alone.)
  local cell = decide.row(row, opts.by)
  local kit = cell.lists ~= false and (cell.kit == "first" or cell.kit == "last" and opts.by == rec.owner) and cell.kit
  local fetched, far, dead = 0, 0, nil
  local function add(src, more)
    local n = math.min(src.avail, left)
    if steps then
      steps[#steps + 1] = P.step(rec, src, item, n, more, quality)
      steps[#steps].leaves = cell.says -- (kind_steps names the machine it leaves without)
    end
    if src.far then far = far + 1 end
    left, fetched = left - n, fetched + n
  end
  local function from_kit()
    local places = kit_places(rec, item, skipped(opts.exclude), quality)
    for _, src in ipairs(places) do src.avail, src.lag = src.n, choice.LAG[2] end
    choice.route(places, at or rec.entity.position)
    -- (It goes there however far, so not where the way is sure death.)
    for _, src in ipairs(places) do
      if left <= 0 then break end
      if deadly(rec, src) then dead = dead or src
      else
        add(src)
        -- (What is needed and no more: the pack isn't filled up out of it.)
        if steps then steps[#steps].from_kit, steps[#steps].upto = true, nil end
      end
    end
    local last_step = steps and steps[#steps]
    at = last_step and (last_step.from or last_step.x and last_step) or at
  end
  if kit == "first" then from_kit() end
  if left <= 0 then return left, fetched, false end
  local a = P.where(rec, {item = item, need = left, quality = quality, row = row, exclude = opts.exclude, at = at, anyway = opts.anyway, most = opts.most, look = opts.look, by = opts.by, made_of = opts.made_of, feeds = opts.feeds})
  if a.state == "wait" then
    -- (Nothing brought is not "none": only who says so (`opts.part`) may go on with it.)
    if not opts.part then refuse() end
    return left, fetched, true
  end
  local stops = a.lines
  if steps and not a.round then choice.route(stops, at or rec.entity.position) end
  local more = {exclude = skipped(opts.exclude), row = cell.again or row, by = opts.by, made_of = opts.made_of, feeds = opts.feeds, quality = quality}
  for _, src in ipairs(stops) do add(src, more) end
  if kit == "last" and left > 0 then from_kit() end
  -- (Then its own machines that are making it are waited at, for what they can bring of it: a `collect` step, as an order's is.)
  if (cell.waits or opts.waits) and cell.lists ~= false and left > 0 and not opts.most and not quality then
    local n, m = being_made(rec, item, left, opts.waits)
    if n > 0 then
      -- (With where it waits: a list's steps say where they go.)
      if steps then
        local p = m.position
        -- (`watch`: arming's, to that tick at most: it is said, and enemies near end it.)
        steps[#steps + 1] = {action = "collect", item = item, count = n, wait = true, x = p.x, y = p.y, watch = opts.waits or nil,
          no_kit = opts.by ~= rec.owner or nil}
      end
      left, fetched = left - n, fetched + n
    end
  end
  local no = left > 0 and a.no or nil
  if no and dead then
    no = {code = "death", have = dead.n, at = {name = dead.entity.name, x = dead.x, y = dead.y}, tiles = math.floor(dead.d), item = item, n = left}
  end
  return left, fetched, false, a.why, far > 1 and far or nil, no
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
  if P.take_steps(rec, item, n, takes, {row = "before_drills", exclude = exclude, part = true}) <= 0 then
    for _, s in ipairs(steps and takes or {}) do steps[#steps + 1] = s end
    return "fetch"
  end
  local enough = n / (COMES / 60)
  local had, other, near = made_here(rec, item, enough, exclude)
  if had >= enough then return "wait", COMES end
  local left = P.left(rec, item, n, exclude)
  -- (No yes is asked for the kit chest.)
  if left and left.kit then left = nil end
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
      (left.more and (", " .. left.all .. " with the others") or "") .. ": " .. (left.why and (left.no.code == "requested" and left.why or "not yours to take from yet") or left.off and (left.off .. " tiles off, farther than you go by yourself for this") or "take it from there first")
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

local M = P -- (`check` follows a part installed on `M`)
require("scripts.job.supply_count")(M, {given_places = given_places, inventory_of = inventory_of, by_item = by_item, skipped = skipped,
  being_made = being_made, add_made = add_made})
base_supply.have = M.have -- (research_own asks it: this file loads it on the way, so it may not require this one)

return P
