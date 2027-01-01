-- Defense ammo upkeep: owned turrets and artillery kept loaded while the engineer is idle. (A reload that has to be given up is
-- the reaction's: defense_reaction.watch_reloads.)
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local words = require("scripts.words.init")
local steps_job = require("scripts.core.steps")
local util = require("scripts.core.util")
local base_supply = require("scripts.job.base_supply")
local job_chain = require("scripts.core.job_chain")
local crafts = require("scripts.crew.crafts")
local ammo_upgrade = require("scripts.combat.ammo_upgrade")
local reload_safety = require("scripts.combat.reload_safety")
local sorted = require("scripts.core.sorted")
local copies = require("scripts.core.copy")
local locate = require("scripts.core.where")
local ship = require("scripts.crew.ship")
local jobs = require("scripts.job.jobs")
local engineer = require("scripts.crew.engineer")
local places = require("scripts.knowledge.guard_places")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.knowledge.arms")
local defense_ammo = require("scripts.combat.defense_ammo")
local how_near = require("scripts.knowledge.calm")
local AMMO_FILL = defense_ammo.AMMO_FILL
local AMMO_LOW = defense_ammo.AMMO_LOW
local ARTILLERY_TYPES = defense_ammo.ARTILLERY_TYPES
local SHELL_FILL = defense_ammo.SHELL_FILL
local SHELL_LOW = defense_ammo.SHELL_LOW
local TURRET_TYPES = defense_ammo.TURRET_TYPES
local UPKEEP_TICKS = defense_ammo.UPKEEP_TICKS
local ammo_count = defense_ammo.ammo_count
local craft = defense_ammo.craft
local owned = defense_ammo.owned
local why_not = defense_ammo.why_not

-- The context for choosing a turret's ammo: by what it does against the enemies near it (threat.value_vs, their resistances per family),
-- from what `holder` carries (`need`: how many it must have), the kind already in the turret kept unless another does 15% more
-- (arms.pick: the one rule every writer of ammo shares). nil when the turret has no attack parameters to weigh.
local function turret_ctx(holder, t, need, fill)
  local ctx = arms.turret_ctx(t.force, t.prototype, {surface = t.surface, at = t.position, self = t})
  if not ctx then return nil end
  local inv = arms.ammo_inventory(t)
  local slot = inv and inv[1]
  local loaded = slot and slot.valid_for_read
  ctx.holder, ctx.least, ctx.keep_held, ctx.fill = holder, need, true, fill
  ctx.loaded, ctx.loaded_n = loaded and slot.name or nil, loaded and slot.count or nil
  return ctx
end
M.turret_ctx = turret_ctx -- (combat/ammo_upgrade.lua)
local function reload_ammo(holder, t, need, fill)
  local ctx = turret_ctx(holder, t, need, fill) or {cats = arms.turret_categories(t), holder = holder, least = need, keep_held = true}
  local name, _, have = arms.pick(ctx)
  return name, have, ctx.ap and ctx or nil
end
-- Whether the turret holds a kind other than `name`: it then has to come out for `name` to go in (its slot takes one).
local function holds_other(t, name)
  local inv = arms.ammo_inventory(t)
  return inv and inv[1] and inv[1].valid_for_read and inv[1].name ~= name or false
end
-- The kind and number a job under way has for this turret, or nil: a running fight's (M.load_turret), or a trip's that loads what it
-- puts up (its insert steps with `upto`). The upkeep giving the first one more, the trip had nothing left for the second.
local function claimed(rec, t)
  local told
  job_chain.find(rec, function(job)
    told = job.loads and job.loads[t.unit_number]
    for _, step in ipairs(not told and job.steps or {}) do
      if step.upto and step.x == t.position.x and step.y == t.position.y then told = {ammo = step.item, each = step.count} break end
    end
    return told
  end)
  return told
end
-- The one way a fight puts rounds in a turret: `ammo` until it holds `count`. With `job`, that is what the turret is to hold until
-- the job ends, and the upkeep keeps it so. Returns how many went in.
function M.load_turret(rec, job, t, ammo, count)
  if job then
    job.loads = job.loads or {}
    job.loads[t.unit_number] = {ammo = ammo, each = count}
  end
  local inv = t.get_inventory(defines.inventory.turret_ammo)
  return util.feed_turret(rec.entity, inv, ammo, count - inv.get_item_count())
end
-- The magazines there are for the turret of `l`, as a holder for arms.pick: the guard's turrets get only what is over what the kit
-- keeps for the engineer's own gun (kit.spare), the others what is over the gun's part.
local function pack_for(rec, e, l)
  if not (rec and l.guard and M.kit) then return util.for_turrets(e) end
  return {get_item_count = function(name) return M.kit.spare(rec, name) end}
end
-- In a fight the turrets round the engineer are loaded by none of its jobs (evade and clear load their own): the ones within reach that are
-- low get what they need from the pack at once, no walking - at most three a pass, the emptiest first. Returns how many were loaded.
-- (`calm`: the same from a vehicle's seat, whoever is about. `rec`: whose turn it is, so that the guard's turrets leave the kit its own.)
local function topup(e, low, calm, rec)
  local emptiest = {}
  for _, l in ipairs(low) do emptiest[#emptiest + 1] = l end
  table.sort(emptiest, function(a, b) if a.n ~= b.n then return a.n < b.n end return a.t.unit_number < b.t.unit_number end)
  local given = 0
  for _, l in ipairs(emptiest) do
    if given >= 3 then break end
    if util.distance(e.position, l.t.position) <= e.reach_distance and (calm or how_near.at(l.t, "turret")) then
      local name, have
      if l.ammo_told then name, have = l.ammo_told, pack_for(rec, e, l).get_item_count(l.ammo_told)
      else name, have = reload_ammo(pack_for(rec, e, l), l.t, 1, l.fill) end
      if name and have and have > 0 then
        local swap = holds_other(l.t, name)
        if swap then util.move_stack(arms.ammo_inventory(l.t)[1], e.get_main_inventory()) end
        if util.feed_turret(e, l.t.get_inventory(defines.inventory.turret_ammo), name, math.min(l.fill - (swap and 0 or l.n), have)) > 0 then given = given + 1 end
      end
    end
  end
  return given
end
-- The steps that put `insert` into the turret of `l`, from its safe side when it has to be one. With `first` (a step already
-- there) it is one bundle with it.
local function serve(steps, l, insert, first)
  insert.bundle = first
  if l.from then
    insert.bundle = first or #steps + 1
    steps[#steps + 1] = {action = "walk_to", x = l.from.x, y = l.from.y, bundle = insert.bundle}
  end
  insert.bundle = insert.bundle or #steps + 1
  steps[#steps + 1] = insert
end
local SEAT_WAYS = 4 -- turrets whose way on foot is judged in one look from a vehicle's seat
-- `waits` low turrets it doesn't walk to now (0: none): said once, with the reason.
local function say_waits(rec, waits, why, note)
  local d = rec.defense
  if waits > 0 and not d.reload_waits then util.emit(rec.id, "defense_ammo_short", {turrets_low = waits, reason = why and words.say(why), note = note}) end
  d.reload_waits = waits > 0 or nil
end
-- Of the low turrets, those a walk may be made to now; the others wait.
local function reachable(rec, e, low, turrets)
  local ready, waits, why = {}, 0, nil
  for _, l in ipairs(low) do
    local ok, from = true, nil
    l.ammo = reload_ammo(pack_for(rec, e, l), l.t, 1, l.fill)
    if util.distance(e.position, l.t.position) > e.reach_distance then ok, from = reload_safety.ask(rec, e, l.t, l.ammo, turrets) end
    if ok then
      l.from = from
      ready[#ready + 1] = l
    else waits, why = waits + 1, from end
  end
  say_waits(rec, waits, why, "I don't walk to those turrets while it is so: I load them by myself once I would come back.")
  return ready
end
-- What a turret is loaded by: turret_ctx, or just its categories when there is nothing to weigh.
local function load_ctx(holder, t, fill)
  return turret_ctx(holder, t, 1, fill) or {cats = arms.turret_categories(t), holder = holder, keep_held = true}
end
-- The rounds it can make now for the turret of `ctx`, of what it holds and nothing else has a claim on (nil: none).
local function rounds_to_make(rec, ctx)
  return arms.craftable(rec.entity, ctx, function(n) return crafts.available(rec, n, "upkeep") end)
end
-- Whether the upkeep is about to use plates for rounds: a gun is low and it can do something about it now. Not about one it won't
-- go to (d.held), nor one it has nothing for and can make nothing for from what is held (d.short: asked again of what is held now, for
-- plates may have come since). Mending, what the kit makes from spare materials and the engineer's own armor wait for this, never for
-- the mark d.low by itself.
function M.plates_for_rounds(rec)
  local d = rec.defense
  if not (d and d.low) or d.held then return false end
  if not d.short then return true end
  for _, t in pairs(d.short.guns or {}) do -- (none on a mark an older version left: the next look writes it anew)
    if t.valid and rounds_to_make(rec, load_ctx(rec.entity, t)) then return true end
  end
  return false
end
-- Whether the rounds of `steps` hang on a take from a chest it was refused or turned back from, the way there refused still,
-- with none of them in the pack: then it looks again later and doesn't set out.
local function barred(rec, e, steps)
  local refused = false
  for _, s in ipairs(steps) do
    if s.action == "take" and how_near.still_refused(rec, s) then refused = true
    elseif s.action == "insert" and e.get_item_count(s.item) > 0 then return false end
  end
  return refused
end

local function upkeep(rec, e)
  local turrets = owned(rec, TURRET_TYPES)
  local arty = owned(rec, ARTILLERY_TYPES)
  local d = rec.defense or {}
  rec.defense = d
  if #turrets == 0 and #arty == 0 then d.short, d.low, d.last_craft = nil, nil, nil; return end
  local low = {}
  for _, t in ipairs(turrets) do
    -- Ammo whose blast reaches the turret or what stands round it is taken out (into the pack, or left where it lies if the pack is
    -- full): the turret then counts as empty, and is loaded with the ammo that fits. One that shoots only what it was told to (a
    -- siege's support, at nests far from all of ours) keeps it: by its room, any wall within its range would count.
    local unsafe = not t.ignore_unprioritised_targets and arms.turret_unsafe_ammo(t)
    if unsafe then
      local inv = arms.ammo_inventory(t)
      local stack = inv[unsafe.slot]
      if stack.valid_for_read then util.move_stack(stack, e.get_main_inventory()) end
    end
    local n, told = ammo_count(t), claimed(rec, t)
    local fill, under = places.fill(t, AMMO_FILL, AMMO_LOW) -- (what the raid at its place calls for: combat/guards)
    if told then fill, under = told.each, math.min(AMMO_LOW, told.each) end -- (a running fight's number comes first)
    if n < under then low[#low + 1] = {t = t, n = n, fill = fill, ammo_told = told and told.ammo, guard = places.of_guard(t) ~= nil} end
  end
  for _, t in ipairs(arty) do
    local n = ammo_count(t)
    if n < SHELL_LOW then low[#low + 1] = {t = t, n = n, fill = SHELL_FILL} end
  end
  d.low, d.held = #low > 0 or nil, nil -- (`held`: it won't load them now; what waits for them asks M.plates_for_rounds)
  if #low == 0 then
    d.short, d.short_told, d.last_craft, d.reload_waits = nil, nil, nil, nil
    if not e.vehicle then ammo_upgrade.upgrade(rec, e, turrets) end
    return
  end
  if rec.job then topup(e, low, nil, rec) end
  -- (On foot; from a seat it gets out only as before.)
  if not e.vehicle then
    low = reachable(rec, e, low, turrets)
    if #low == 0 then d.held = true return end
  end
  -- A turret that is under attack and nearly dry is topped up even in the middle of another job (as the evade reaction does): the job is
  -- set aside and goes on after. Not while it is fighting or clearing itself (those load their own).
  local job = rec.job
  if job and jobs.may_break(rec, "reload") then
    for _, l in ipairs(low) do
      if l.n < AMMO_LOW / 2 and how_near.at(l.t, "turret") and game.tick >= (d.next_upkeep or 0) then
        local name, have = reload_ammo(pack_for(rec, e, l), l.t, 1, l.fill)
        if name and have > 0 then
          local swap = holds_other(l.t, name)
          local give = math.min(l.fill - (swap and 0 or l.n), have)
          local steps = {}
          serve(steps, l, {action = "insert", item = name, count = give, x = l.t.position.x, y = l.t.position.y, swap = swap or nil, tag = "ammo"})
          local started = jobs.kinds.upkeep.start(rec, {steps = steps, tolerant = true, defense = "upkeep", describe = "reloading a turret under attack"})
          started.kind, started.reload = "upkeep", {{t = l.t, ammo = name}}
          jobs.over(rec, "aside-for-reload", started, "aside_upkeep")
          d.next_upkeep = game.tick + 300
          return
        end
      end
    end
    return
  end
  if not jobs.may_break(rec, "refill") then return end -- (crafting goes on while it walks: ammo goes first in the queue)
  if game.tick < (d.next_upkeep or 0) then return end
  -- In a vehicle it stays there: it loads what the seat reaches, and gets out only for a turret with nothing left (engineer.may_get_out).
  local stays = false
  if e.vehicle then
    if topup(e, low, true, rec) > 0 then return end
    -- (An empty one it could hand nothing from the seat - its last rounds are its gun's - is a shortage all the same: rounds are
    -- made or it says so, also when it may not get out.)
    stays = not engineer.may_get_out(rec)
    local empty = {}
    for _, l in ipairs(low) do
      if l.n == 0 then empty[#empty + 1] = l end
    end
    if #empty == 0 then d.held = true return end
    low = empty
    -- (Of those, the ones a safe way leads to; with none it stays, and still makes their rounds or says what is short.)
    -- (Each way judged costs milliseconds: the nearest few a look, the next goes on where this one ended; said once all are judged.)
    if not stays then
      table.sort(low, function(a, b)
        local x, y = util.distance(e.position, a.t.position), util.distance(e.position, b.t.position)
        return x < y or x == y and a.t.unit_number < b.t.unit_number
      end)
      local ids = {}
      for i, l in ipairs(low) do ids[i] = l.t.unit_number end
      local key, at = table.concat(ids, " "), d.seat_at
      if not at or at.low ~= key then at = {low = key, judged = 0, unsafe = 0} end
      local ready, last = {}, math.min(at.judged + SEAT_WAYS, #low)
      for i = at.judged + 1, last do
        if engineer.may_get_out(rec, low[i].t.position) then ready[#ready + 1] = low[i]
        else at.unsafe = at.unsafe + 1 end
      end
      at.judged = last
      if last == #low then
        say_waits(rec, at.unsafe, "enemies about the way there on foot",
          "I stay in the vehicle's seat for those: told to load them I go, and by myself once the way is clear.")
        at = nil
      end
      d.seat_at = at
      if #ready > 0 then low = ready else stays = true end
    end
  end
  -- Held ammo, then ammo out of the gear chests and wherever supply finds it (kit.at_hand), then crafting.
  places.dry(rec, low, false) -- (till nothing below finds rounds for them)
  local steps, need_craft, for_guard = {}, {}, {} -- (for_guard: the magazines wanted for the guard's turrets, over what the kit keeps)
  local hand, bring, fed = nil, {}, {} -- (`hand`: looked at once, for the first turret the pack has nothing for)
  local reserved = {}
  local function reserve(name, n) reserved[name] = (reserved[name] or 0) + n end
  local missing_kind, missing, to_make, lacking, lacks
  local without = {} -- (one gun of each kind it can make nothing for)
  for _, l in ipairs(low) do
    local pack = pack_for(rec, e, l)
    local ctx = load_ctx(pack, l.t, l.fill)
    local name, _, have = arms.pick(ctx)
    have = name and (have - (reserved[name] or 0)) or 0
    local swap = name and holds_other(l.t, name)
    local give = math.min(l.fill - (swap and 0 or l.n), have)
    if give > 0 then
      reserve(name, give)
      serve(steps, l, {action = "insert", item = name, count = give, x = l.t.position.x, y = l.t.position.y, swap = swap or nil, tag = "ammo"})
    else
      -- Fetched (the same choice: by what it does against the enemies near the turret, what is loaded kept): one trip for all the turrets. (To
      -- none from a seat it stays in.)
      hand = hand or not stays and M.kit.at_hand(rec, true) or nil
      local found, n
      if hand then
        local from = copies.shallow(ctx)
        from.holder, from.count = false, function(item) return hand.count(item) - (bring[item] or 0) end
        found, _, n = arms.pick(from)
      end
      if found then
        local other = holds_other(l.t, found)
        local take = math.min(l.fill - (other and 0 or l.n), n)
        bring[found] = (bring[found] or 0) + take
        fed[#fed + 1] = {l = l, insert = {action = "insert", item = found, count = take, x = l.t.position.x, y = l.t.position.y, swap = other or nil, tag = "ammo"}}
      else
        local make = rounds_to_make(rec, ctx)
        if make then need_craft[make] = (need_craft[make] or 0) + (l.fill - l.n)
          if l.guard and M.kit then for_guard[make] = true end
        else
          lacking, lacks = lacking or l.t, (lacks or 0) + l.fill - l.n
          without[l.t.name] = l.t
          local named = arms.makeable(e.force, ctx)
          to_make = to_make or named
          if not missing_kind then
            if named then missing_kind, missing = why_not(e, named)
            else missing_kind, missing = "nothing makes ammo for " .. l.t.name, "none " .. l.t.name end
          end
        end
      end
    end
  end
  for _, item in ipairs(sorted.keys(bring)) do M.kit.take(rec, hand, item, bring[item], steps, "ammo") end
  for _, f in ipairs(fed) do serve(steps, f.l, f.insert) end
  if #steps > 0 then
    if stays then d.held = true return end -- (it holds rounds for them and stays where it is)
    if barred(rec, e, steps) then d.next_upkeep = game.tick + steps_job.UNSAFE return end
    -- (Past 20 steps the rest waits for the next round.)
    steps_job.cap(steps)
    jobs.start(rec, "upkeep", {steps = steps, tolerant = true, defense = "upkeep", describe = "loading ammo into " .. #low .. " turret(s)"})
    local reload = {}
    for _, l in ipairs(low) do reload[#reload + 1] = {t = l.t, ammo = l.ammo} end
    rec.job.reload = reload
    d.short = nil
    return
  end
  -- (Nothing is made or called missing while the base isn't read: the next pass sees what it holds.)
  if (next(need_craft) or lacking) and not base_supply.look_over(rec) then return end
  local makes = sorted.keys(need_craft)
  -- Crafting is for a real shortage only: not while the pack already holds as many as would be made (it is held, the turrets just aren't taking
  -- it), and not again after a craft until the held count is back to what it was before that craft (nothing loaded it, so another
  -- craft would only pile up more).
  local waiting
  for _, make in ipairs(makes) do
    local want, held = math.min(need_craft[make], 20), util.turret_spare(e, make)
    local amount = want -- (how many to make)
    -- (For the guard's turrets the kit's own magazines count for nothing, and what it is short of them is made along.)
    if for_guard[make] then
      held = M.kit.spare(rec, make)
      amount = M.kit.total(rec, make, want) - e.get_item_count(make)
    end
    local last = d.last_craft
    if held >= want or crafts.pending(rec, make) or (last and last.item == make and held > last.before) then
      waiting = true
    else
      local started = craft(rec, make, amount, true)
      if started > 0 then d.last_craft = {item = make, before = held}; d.short = nil; return end
    end
  end
  if waiting then return end
  -- What the rounds take, from where the supply engine gets it (its own chests and furnaces first).
  if lacking then
    local fetch, name = ammo_upgrade.fetch_rounds(rec, lacking, math.min(lacks, 20))
    if fetch then
      if stays then d.held = true return end
      if barred(rec, e, fetch) then d.next_upkeep = game.tick + steps_job.UNSAFE return end
      jobs.start(rec, "upkeep", {steps = fetch, tolerant = true, defense = "upkeep", describe = "fetching what it takes to make " .. name .. " for the turrets"})
      d.short, d.next_upkeep = nil, game.tick + 300
      return
    end
  end
  -- Nothing to load and nothing to make.
  places.dry(rec, low, true)
  d.short = {turrets_low = #low, make = to_make, guns = without, why = missing_kind or {code = "upkeep_uncraftable"}, since = (d.short and d.short.since) or game.tick}
  -- (Each reason once, until no turret is low.)
  missing = missing or "makings"
  d.short_told = type(d.short_told) == "table" and d.short_told or {} -- (a time, up to 0.2.80)
  if not d.short_told[missing] then
    d.short_told[missing] = true
    -- (Rounds that lie about and aren't fetched are told where: they needn't be made.)
    local lies
    for _, a in ipairs(lacking and arms.ammo_list() or {}) do
      if not lies and arms.turret_categories(lacking)[a.category] then
        local need = math.min(lacks, 20)
        lies = M.supply_said(rec, M.supplies(rec, a.name, need), a.name, need)
      end
    end
    util.emit(rec.id, "defense_ammo_short", {turrets_low = #low, reason = words.say(d.short.why) .. (lies and ". " .. lies or ""),
      note = "Bring or make ammo" .. (to_make and (" (" .. to_make .. ")") or "") .. " and I load the turrets again by myself."})
  end
end
-- A turrets' list ended, `skipped` its steps that couldn't be done: a step that can't be done waits longer each time in a row, up to a
-- minute (never the same walk every few seconds for ever).
function M.upkeep_tried(rec, skipped)
  local d = rec.defense or {}
  rec.defense = d
  if steps_job.unsafe(skipped) then d.skips, d.next_upkeep = nil, game.tick + steps_job.UNSAFE return end -- (no failure: it waits for the danger)
  d.skips = skipped and #skipped > 0 and (d.skips or 0) + 1 or nil
  if d.skips then d.next_upkeep = game.tick + math.min(600 * 2 ^ (d.skips - 1), 3600) end
end

-- Whether a gun of the engineer is empty with ammo for it in the pack - looked at again only after it has moved (where it stood area ammo was kept
-- out beside own buildings, and nothing changes while it stays), or after a minute.
function M.slots_to_fill(rec, e)
  local d = rec.defense or {}
  rec.defense = d
  local p, last = e.position, d.slot_probe
  if last and util.distance(last, p) < 3 and game.tick - last.tick < 3600 then return false end
  d.slot_probe = {x = p.x, y = p.y, tick = game.tick}
  return arms.slot_unloaded(e)
end
-- The upkeep's try outside its own clock, for the turn it gets beside keep-busy's jobs (job/jobs_break.upkeep_turn).
function M.try_upkeep(rec) upkeep(rec, rec.entity) end
-- The turrets' clock is three entries, run in the order events_ticks has them: the turrets (here), mending (combat/mend), its own guns
-- and the kit.
function M.tick()
  util.each_engineer("the guard", function(rec)
    local e = rec.entity
    -- (No ground to work aboard, and a trip empties the pack and the ammo slots on purpose: nothing is placed, loaded, restocked or crafted until it lands.)
    if e and e.valid and not (locate.aboard(rec) or ship.traveling(rec)) then upkeep(rec, e) end
  end)
end
function M.guns_and_kit()
  util.each_engineer("the kit", function(rec)
    local e = rec.entity
    if e and (locate.aboard(rec) or ship.traveling(rec)) then e = nil end
    -- (Its own guns are topped up from the pack between shots while enemies are near, whatever it is doing: nothing is crafted or swapped.)
    -- (Also a gun with nothing loaded while the pack holds ammo for it - area ammo kept out beside the base is loaded once it is clear of it.)
    -- (Not while a job holds the gun in hand with its rocket loaded - clear's atomic fire: unloading it would read as "fired".)
    if e and e.valid and M.kit and not engineer.locked(rec.job) and (how_near.at(e, "gear") or M.slots_to_fill(rec, e)) then
      M.kit.fill_ammo(rec, e, M.kit.targets(rec))
    end
    if e and e.valid and M.kit then M.kit.tick(rec, e) end
  end)
end
M.UPKEEP_TICKS = UPKEEP_TICKS

---------------------------------------------------------------------------
-- Artillery

return {fight_topup = topup, reload_ammo = reload_ammo, turret_ctx = turret_ctx}
