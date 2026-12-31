-- A better ammo than the one in use: what beats it, fetching and crafting it (what that takes is job/craft_gather.lua's to say), and
-- putting it into the engineer's turrets in place of the weaker one. Also what a `craft` of a weaker ammo is told.
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local jobs = require("scripts.job.jobs")
local crafts = require("scripts.crew.crafts")
local gather = require("scripts.job.craft_gather")
local arms = require("scripts.knowledge.arms")
local threat = require("scripts.knowledge.threat")
local enemies_near = require("scripts.core.enemies")
local locate = require("scripts.core.where")
local gui = require("scripts.ui.gui")
local gunproto = require("scripts.core.gun_proto")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_expect = require("scripts.combat.defense_expect")
local supply = require("scripts.job.supply")
local reload_safety = require("scripts.combat.reload_safety")
local shared = require("scripts.combat.defense_shared")
local how_near = require("scripts.knowledge.calm")
local M = {}

local LOOK, MADE = 600, 3600 -- ticks between looks, and after something was made
local MOST = 50 -- magazines made for the turrets at once
local WALK = 60 -- tiles: a better ammo is no reason to walk farther to a turret (a low one is the upkeep's, at any distance)
local GUN_KEEPS = 40 -- rounds left in the engineer's own slot when the kit says no number
local TRIPS = 20 -- turrets one job puts ammo into
-- Turrets weighed one by one in a pass (an ammo with a blast: the room round each decides), and the ticks to the next.
local SLICE, SOON = 2, 10

-- Whether `name` is worth having in place of `than` in `ctx`: more damage on its own (a one-way order, so two kinds never trade places
-- back and forth) and arms.KEEP (15%) more against the enemies there.
local function beats(ctx, name, than)
  return not than or arms.rank(name) > arms.rank(than) and arms.value(name, ctx) > arms.value(than, ctx) * arms.KEEP
end
-- arms.pick among what `have(name)` counts that beats `than`: name and how many (the blast rules are pick's own).
local function best(ctx, than, have)
  local ask = {}
  for k, v in pairs(ctx) do ask[k] = v end
  ask.loaded, ask.loaded_n, ask.keep_held, ask.holder, ask.least = nil, nil, nil, nil, 1
  ask.count, ask.filter = have, function(name) return beats(ask, name, than) end
  local name, _, n = arms.pick(ask)
  return name, n
end
-- What `times` crafts of `recipe` take, asked of the one place that says it (nothing is reserved: the steps run as one job): the steps
-- that fetch and craft it, or nil and what is short; nil alone when the pack holds enough.
local function takes(rec, recipe, times)
  return gather.plan(rec, recipe, times, true, nil, nil, true, "rounds") -- (its own accord: what its rounds are made of follows the row the rounds are had by)
end
-- The best ammo of `ctx.cats` that beats `than` and can be had: held (`held(name)`: enough of it for what it is wanted for; any at all
-- by default), or `count` of it crafted by hand from the pack and what may be
-- fetched for it. Returns its name, and for one to craft the recipe and how many crafts.
function M.better_ammo(rec, ctx, than, count, held, now)
  local e, short_of = rec.entity, {}
  held = held or function(n) return e.get_item_count(n) > 0 end
  while true do
    local name = best(ctx, than, function(n)
      if short_of[n] then return 0 end
      if held(n) then return 1 end
      local r = handcraft.enabled_for(e.force, n)
      return r and handcraft.can(e, r) and 1 or 0
    end)
    if not name then return nil end
    if held(name) then return name end
    local recipe = handcraft.enabled_for(e.force, name)
    local times = math.ceil(count / math.max(handcraft.makes(recipe, name), 1))
    local steps, short, scanning = takes(rec, recipe, times)
    -- (Not known yet: asked again later, rather than settling for less.)
    if scanning and next(scanning) then return nil end
    -- (`now`: only what needs no smelting first.)
    for _, step in ipairs(now and steps or {}) do short = short or step.smelted end
    if not short then return name, recipe, times, steps end
    short_of[name] = true
  end
end
-- What can be given to a turret: what is held, less what the engineer's own gun keeps in its slot.
local function spare(e, name, keep)
  local slots, n = e.get_inventory(defines.inventory.character_ammo), e.get_item_count(name)
  for i = 1, #slots do
    if slots[i].valid_for_read and slots[i].name == name then n = n - math.min(slots[i].count, keep) end
  end
  return n
end
-- The turrets within WALK that hold ammo, by kind of turret and what it holds: {turret, loaded, list}, in the order met.
local function kinds_near(e, all)
  local out, by = {}, {}
  for _, t in ipairs(all) do
    local inv = util.distance(e.position, t.position) <= WALK and arms.ammo_inventory(t)
    local slot = inv and inv[1]
    if slot and slot.valid_for_read then
      local key = t.name .. " " .. slot.name
      if not by[key] then
        by[key] = {turret = t, loaded = slot.name, list = {}}
        out[#out + 1] = by[key]
      end
      by[key].list[#by[key].list + 1] = t
    end
  end
  return out
end
-- Whether anything held or craftable outranks what `kind` holds: by rank alone, so no enemies are read and no turret is looked round.
local function outranked(e, kind, keep)
  local cats, rank = arms.turret_categories(kind.turret), arms.rank(kind.loaded)
  for _, a in ipairs(arms.ammo_list()) do
    if cats[a.category] and arms.rank(a.name) > rank then
      if spare(e, a.name, keep) >= defense_ammo.AMMO_LOW then return true end
      local r = handcraft.enabled_for(e.force, a.name)
      if r and handcraft.can(e, r) then return true end
    end
  end
  return false
end
-- The enemy at the turrets that the rounds they hold can't hurt (under half a point a shot), the turrets' kind and where it is; nil: none. One
-- search over each kind's turrets, and each sort of enemy judged once, however many stand there.
local function hopeless(e, kinds)
  for _, kind in ipairs(kinds) do
    local info, ap = threat.ammo(kind.loaded), gunproto.attack(kind.turret.prototype)
    local stats = threat.shot_stats(e.force, ap, kind.loaded)
    local left, top, right, bottom = math.huge, math.huge, -math.huge, -math.huge
    for _, t in ipairs(kind.list) do
      local p = t.position
      left, top, right, bottom = math.min(left, p.x), math.min(top, p.y), math.max(right, p.x), math.max(bottom, p.y)
    end
    local judged = {}
    local middle = {x = (left + right) / 2, y = (top + bottom) / 2}
    local round = math.sqrt((right - left) ^ 2 + (bottom - top) ^ 2) / 2 + 35
    for _, foe in ipairs(enemies_near.near(e.surface, e.force, middle, round, enemies_near.ROAMING_TYPES)) do
      local name = foe.name
      if not judged[name] then
        judged[name] = true
        local resist = threat.resistances(foe.prototype)
        if threat.per_shot(info, resist, stats.mult) + threat.over_time(info, resist, stats.mult) / math.max(stats.rate, 1) < 0.5 then
          return name, kind, foe.position
        end
      end
    end
  end
end
local NESTS = 150 -- tiles round a turret for the nests whose attacks it meets (defense_expect's reach of them)
-- Whether the group to come wins against the turrets that cover its side with what they hold, `lead` ticks from now (what making better
-- rounds takes): the fortify job's own sum (defense_expect) for the attack remembered, else what the polluting nests can send as one of
-- the game's groups, at the evolution it grows to by then. Better rounds that don't help aren't looked for here: `best` does that.
local function outmatched_soon(rec, e, kind, lead)
  local d, surface = rec.defense, e.surface
  local evolution = game.forces.enemy.get_evolution_factor(surface)
  local mark = d.evo_mark
  local rate = mark and game.tick > mark.tick and math.max(evolution - mark.evolution, 0) / (game.tick - mark.tick) or 0
  if not mark or game.tick - mark.tick > 36000 then d.evo_mark = {tick = game.tick, evolution = evolution} end
  local soon = math.min(evolution + rate * lead, 1)
  local turret, nest = kind.turret, nil
  local sends, unit = 0, nil
  for _, s in ipairs(enemies_near.near(surface, e.force, turret.position, NESTS, {"unit-spawner"})) do
    if surface.get_pollution(s.position) > 0 then
      sends = sends + enemies_near.sends(s.prototype)
      local u = enemies_near.spawned(s.prototype, soon)
      if u and (not unit or u.get_max_health() > unit.get_max_health()) then unit, nest = u, s end
    end
  end
  if not nest then return false end
  local wave = defense_expect.wave(rec, turret.position, math.min(sends, game.map_settings.unit_group.max_unit_group_size), unit.name)
  -- (The turrets on the nest's side: those whose reach meets that of the one nearest to it.)
  local first
  for _, t in ipairs(kind.list) do
    if not first or util.distance(t.position, nest.position) < util.distance(first.position, nest.position) then first = t end
  end
  local ap, side = gunproto.attack(turret.prototype), 0
  for _, t in ipairs(kind.list) do
    if util.distance(t.position, first.position) <= 2 * ap.range then side = side + 1 end
  end
  local dps = threat.value_vs(e.force, ap, kind.loaded, wave.entries, turret.name)
  return defense_expect.kill_time(wave, dps, side) > defense_expect.wall_life(turret.prototype, wave), wave
end
-- For a turret low on rounds with nothing held to make them from: the steps that fetch what its rounds take (finished plates
-- out of a furnace too) and craft them, `count` or else a few, or nil. Nothing is smelted for it: the turret would stand waiting.
function M.fetch_rounds(rec, t, count)
  local e = rec.entity
  local ctx = arms.turret_ctx(e.force, t.prototype, {surface = t.surface, at = t.position, self = t,
    enemies = threat.enemies(e.surface, e.force, e.position, threat.AT_TURRET)})
  if not ctx then return nil end
  ctx.holder = e
  for _, n in ipairs({count, defense_ammo.AMMO_LOW}) do
    local name, _, _, steps = M.better_ammo(rec, ctx, nil, n, function() return false end, true)
    if name then return steps, name end
  end
end
-- Whether `steps` lead farther off than it walks to a turret: rounds got there would stay in its pack.
local function far_off(e, steps)
  for _, step in ipairs(steps) do
    local at = step.from or step
    if at.x and util.distance(e.position, at) > WALK then return true end
  end
  return false
end
-- `steps`, and back to where it stands now when they lead that far.
local function and_back(e, steps)
  if far_off(e, steps) then steps[#steps + 1] = {action = "walk_to", x = e.position.x, y = e.position.y} end
  return steps
end
-- Finished rounds better than `ctx`'s that the base already has: the takes for up to `count` of them, their name and how many (from far off only
-- when a turret is handed some of them, with what is held past its gun's `keep`); else nil and, of each better kind it found none to take of, {item, n, no = the engine's refusal}. Taking them is never held back.
local function from_base(rec, ctx, than, count, keep)
  if not supply.look_over(rec) then return nil end -- (not read: nothing to say of the chests yet)
  local found, refused = {}, {}
  local name = best(ctx, than, function(n)
    local steps = {}
    local _, got, _, _, _, no = supply.take_steps(rec, n, count, steps, {row = "rounds"})
    if got > 0 and spare(rec.entity, n, keep) + got < defense_ammo.AMMO_LOW and far_off(rec.entity, steps) then return 0 end
    if got > 0 then found[n] = {steps, got}
    else refused[#refused + 1] = {item = n, n = count, no = no} end
    return got
  end)
  if name then return found[name][1], name, found[name][2] end
  return nil, refused
end
-- Says where the first of `refused` (from_base's) lies and why it isn't taken: the sentence is made here. Once for each kind and reason until some
-- are fetched: which chest is the nearest changes with every walk.
local function tell_refused(rec, d, refused)
  for _, r in ipairs(refused) do
    local said = shared.supply_said(rec, r, r.item, r.n)
    if said then
      local told, code = d.told_rounds or {}, r.no and r.no.code or "none"
      local of = told[r.item] or {}
      if of[code] then return end
      of[code], told[r.item], d.told_rounds = true, of, told
      return gui.tell(rec, "Better rounds for the turrets: " .. said)
    end
  end
end
-- What else needs the engineer, and whether it is only its other work: keep-busy's reading of the base (rec.auto.ammo_waits).
local function waiting(rec)
  local auto = rec.auto
  if auto and auto.ammo_waits then return auto.ammo_waits, false end
  if (storage.keep_busy or {})[rec.id] and not (auto and auto.idle) then return "there is other work", true end
end
-- The kinds a choice kept since an earlier look still has: a turret destroyed or mined since is none of them, and a kind with none
-- left is dropped. (Reading a gone entity stops the game.)
local function still_standing(kinds)
  local out = {}
  for _, kind in ipairs(kinds) do
    local list = {}
    for _, t in ipairs(kind.list) do
      if t.valid then list[#list + 1] = t end
    end
    if list[1] then
      kind.turret, kind.list = list[1], list
      out[#out + 1] = kind
    end
  end
  return out
end
-- The looks after the one that chose, each a part of what is too dear for one tick: the craft is planned; then, when there is other
-- work, the group to come is weighed against the turrets; and what was planned is set going: its plates smelting, what it takes
-- fetched, or the craft.
local function make(rec, e, d, choice)
  local foe, why, only_work = choice.foe, nil, nil
  if not foe then
    why, only_work = waiting(rec)
    -- (Nor while a trip is for something: the plan counts what it is for as held, so the rest was fetched and then nothing made.)
    if (why and not only_work) or how_near.at(e, "gear") or crafts.trip(rec) then return end
  end
  local plan = choice.plan
  if not plan then
    -- (A better kind may lie in a chest not read yet: chosen at a later look, not made here meanwhile.)
    if not supply.look_over(rec) then return end
    local keep = shared.kit and shared.kit.targets(rec).ammo or GUN_KEEPS
    local ctx = arms.turret_ctx(e.force, choice.turret.prototype, {enemies = threat.enemies(e.surface, e.force, e.position, threat.AT_TURRET)})
    ctx.holder, ctx.loaded = e, choice.loaded
    -- (A few rounds, too few to hand a turret, are not "held": more are made.)
    local function held(n) return spare(e, n, keep) >= defense_ammo.AMMO_LOW end
    -- (By turret shares: as many as what it takes can be had for, one at least - with the rounds its own gun keeps, else bare.)
    local fill, name, recipe, times, fetch = defense_ammo.AMMO_FILL, nil, nil, nil, nil
    for _, count in ipairs({choice.shares * fill + keep, fill + keep, fill}) do
      name, recipe, times, fetch = M.better_ammo(rec, ctx, choice.loaded, count, held)
      if name then break end
    end
    if not recipe then return tell_refused(rec, d, choice.refused or {}) end
    -- The engineer never stands at this: smelting is set going and collected on a later look, what is fetched is crafted on the next,
    -- and the craft is one of those that keep-busy's work goes on beside.
    plan = {name = name, recipe = recipe.name, times = times, walk = {}, smelting = 0}
    for _, step in ipairs(fetch or {}) do
      if step.smelted then plan.smelting = math.max(plan.smelting, step.smelted)
      elseif not (step.action == "craft" and step.recipe == recipe.name) then plan.walk[#plan.walk + 1] = step end
    end
    if why and not foe then
      choice.plan, d.choice, d.next_better = plan, choice, game.tick + SOON
      return
    end
  elseif why and not foe then
    -- (What making them takes: the smelting and the hand-crafting.)
    local lead, needed = plan.smelting + e.force.recipes[plan.recipe].energy * plan.times * 60, false
    for _, kind in ipairs(choice.kinds) do
      needed = needed or (kind.loaded == choice.loaded and outmatched_soon(rec, e, kind, lead))
    end
    if not needed then return end
  end
  d.next_better = game.tick + MADE
  if foe and locate.owner_player(rec) then
    gui.tell(rec, "The " .. choice.foe_in .. " in the turrets can't hurt a " .. foe .. ": " .. plan.name .. " comes first.")
  end
  if #plan.walk > 0 then
    d.next_better = game.tick + LOOK
    if plan.smelting > 0 then d.smelting_till = game.tick + plan.smelting end
    jobs.start(rec, "upkeep", {steps = and_back(e, plan.walk), tolerant = true, defense = "upkeep",
      describe = (plan.smelting > 0 and "setting the plates smelting for " or "fetching what it takes to make ") .. plan.name .. " for the turrets"})
  else
    local n = foe and plan.times or crafts.spare(rec, plan.recipe, plan.times)
    if n > 0 then defense_ammo.craft(rec, plan.recipe, n, true, "autopilot") end
  end
end
-- Called by the turret upkeep when no turret is low: a better ammo held is put into the turrets that hold a weaker one (the old one
-- comes back into the pack), else one is fetched and crafted for those holding the weakest (the next look puts it in). Never with
-- enemies near the engineer or a turret it would go to.
-- One choice does for all turrets of a kind that hold the same, against who is round the engineer; only an ammo with a blast is
-- weighed turret by turret, SLICE a pass (the place kept in `rec.defense.better_at`).
function M.upgrade(rec, e, all)
  local d = rec.defense
  if game.tick < (d.next_better or 0) or not jobs.may_break(rec, "better_ammo")
      or (jobs.saving_plates and jobs.saving_plates(rec)) then return end
  local choice = d.choice
  d.choice = nil
  if choice and game.tick - choice.tick < LOOK and choice.turret.valid then
    d.next_better = game.tick + LOOK
    choice.kinds = still_standing(choice.kinds)
    return make(rec, e, d, choice)
  end
  d.next_better = game.tick + LOOK
  local keep = shared.kit and shared.kit.targets(rec).ammo or GUN_KEEPS
  local kinds = {}
  for _, kind in ipairs(kinds_near(e, all)) do
    if outranked(e, kind, keep) then kinds[#kinds + 1] = kind end
  end
  if #kinds == 0 then d.better_at = nil return end
  -- (An attack the loaded rounds can't win comes first, whatever else there is to do and whoever is near.)
  local foe, at, from_foe = hopeless(e, kinds)
  -- (The turret nearest to what it can't hurt is served first.)
  if foe then
    local function near(a, b)
      local x, y = util.distance(a.position, from_foe), util.distance(b.position, from_foe)
      if x ~= y then return x < y end
      return a.unit_number < b.unit_number
    end
    for _, kind in ipairs(kinds) do table.sort(kind.list, near) end
    table.sort(kinds, function(a, b) return near(a.list[1], b.list[1]) end)
  end
  local why, only_work
  if not foe then why, only_work = waiting(rec) end
  -- (Other work doesn't hold back taking rounds that exist, nor making them when the turrets will need them: looked at below.)
  if not foe and (how_near.at(e, "gear") or (why and not only_work)) then d.better_at = nil return end
  local enemies = threat.enemies(e.surface, e.force, e.position, threat.AT_TURRET)
  local steps, given, weakest, holding, under = {}, {}, nil, {}, nil
  local from, seen, weighed = d.better_at or 0, 0, 0
  d.better_at = nil
  local function left(n) return math.max(spare(e, n, keep) - (given[n] or 0), 0) end
  local function weaker(ctx, count)
    holding[ctx.loaded] = (holding[ctx.loaded] or 0) + count
    if not weakest or arms.rank(ctx.loaded) < arms.rank(weakest.loaded) then weakest = ctx end
  end
  local function put(t, name)
    local n = math.min(defense_ammo.AMMO_FILL, left(name))
    if n < defense_ammo.AMMO_LOW then return false end
    if #steps >= TRIPS then return true end
    -- (Enemies at a turret keep it away; one whose rounds can't hurt them is loaded from where they don't reach, else the next is.)
    local from
    if how_near.at(t, "turret") then
      from = foe and reload_safety.far_side(e, t)
      if not from then return true end
      steps[#steps + 1] = {action = "walk_to", x = from.x, y = from.y, bundle = #steps + 1}
      under = true
    end
    given[name] = (given[name] or 0) + n
    steps[#steps + 1] = {action = "insert", item = name, count = n, x = t.position.x, y = t.position.y, swap = true, tag = "ammo",
      bundle = from and #steps or nil}
    return true
  end
  for _, kind in ipairs(kinds) do
    local ctx = arms.turret_ctx(e.force, kind.turret.prototype, {enemies = enemies})
    ctx.holder, ctx.loaded = e, kind.loaded
    local name = best(ctx, kind.loaded, left)
    if name and threat.blast(name) > 0 then
      for _, t in ipairs(kind.list) do
        seen = seen + 1
        if seen > from and weighed >= SLICE then
          d.better_at = d.better_at or seen - 1
        elseif seen > from then
          weighed = weighed + 1
          local own = arms.turret_ctx(e.force, t.prototype, {surface = t.surface, at = t.position, self = t, enemies = enemies})
          own.holder, own.loaded = e, kind.loaded
          local fits = best(own, own.loaded, left)
          if not (fits and put(t, fits)) then weaker(own, 1) end
        end
      end
    else
      for i, t in ipairs(kind.list) do
        if not (name and put(t, name)) then weaker(ctx, #kind.list - i + 1) break end
      end
    end
  end
  if d.better_at then d.next_better = game.tick + SOON end
  if #steps > 0 then
    jobs.start(rec, "upkeep", {steps = steps, tolerant = true, defense = "upkeep", describe = "putting better ammo into the turrets"})
    rec.job.under_attack = under -- (loaded from where they don't reach: a reload, whose way is reload_safety's)
    return
  end
  if not weakest or d.better_at then return end
  local rounds = math.min(holding[weakest.loaded] * defense_ammo.AMMO_FILL, MOST)
  local want = rounds + keep
  local taken, made, got = from_base(rec, weakest, weakest.loaded, want, keep)
  if taken then
    d.next_better, d.told_rounds = game.tick + LOOK, nil
    local short = got < want and " (" .. got .. " of " .. want .. ": no more is to be had)" or ""
    jobs.start(rec, "upkeep", {steps = and_back(e, taken), tolerant = true, defense = "upkeep", describe = "fetching " .. made .. " for the turrets" .. short})
    return
  end
  -- (Its plates are still in the furnace: collected when they are out. The next batch is planned once this one is in, whatever
  -- stands at the turrets: planned again meanwhile, each look fed another furnace and the batch's iron ran short.)
  if game.tick < (d.smelting_till or 0) then return end
  local turret
  for _, kind in ipairs(kinds) do
    if kind.loaded == weakest.loaded then turret = turret or kind.turret end
  end
  d.choice = {tick = game.tick, turret = turret, loaded = weakest.loaded, shares = math.ceil(rounds / defense_ammo.AMMO_FILL), kinds = kinds, foe = foe, foe_in = at and at.loaded,
    refused = made}
  d.next_better = game.tick + SOON
end

return M
