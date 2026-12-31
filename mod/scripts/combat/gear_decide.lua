-- The working-out of which guns the engineer carries, in which role, with which rounds and how many: from what it is handed. It reads
-- no game, no storage, and calls nothing of an entity, an inventory, a force or a surface; it keeps nothing. combat/gear.lua gathers
-- the facts and asks it. What prototypes say comes from knowledge/arms, knowledge/threat and core/gun_proto.
--
-- `roles`' facts:
--   slots, worn[i] = {gun, hidden, ammo}   the gun slots and what is loaded in each
--   guns               the guns a character can carry (arms.hand_guns)
--   can_gun(g)         whether a gun can be had (held in the pack or makeable now; or in the count handed in)
--   can(ammo)          whether an ammo can be had at all
--   n(ammo)            how many there are of it (the more of held and makeable; or the count)
--   sure(ammo)         what is certain: held only (or the count), 0 when it can't be had
--   at_hand(g)         held, never makeable
--   top                {name, entry}: the toughest enemy remembered, or nil
--   force              handed to knowledge, never read here
--   enemies            whom it is armed against (a list of threat entries), or nil: handed to knowledge too
local arms = require("scripts.knowledge.arms")
local threat = require("scripts.knowledge.threat")
local gunproto = require("scripts.core.gun_proto")

local D = {}

-- A gun is only as good as the rounds it can shoot: ammo with fewer than this behind it is passed over for one that has them.
D.ENOUGH = 30
-- A support gun is for the toughest enemy when this share of its shot gets through its resistances.
local HURTS = 0.1

-- How wide `name` hits, 0 for one target. (Chain lightning has no blast of its own to keep clear of - safe area: it counts a width of a
-- few targets.)
function D.area_radius(name)
  local radius = threat.blast(name)
  if radius == 0 and threat.ammo(name).chain ~= nil then radius = 2.5 end
  return radius
end
local area_radius = D.area_radius

local function magazine(name)
  local ok, mag = pcall(function() return prototypes.item[name].magazine_size end)
  return ok and mag or 1
end

-- What area ammo is weighed by: what its blast does to a group (damage times how many stand inside it, a unit to every ~4 square
-- tiles), not by what one hit does to one target: an explosive rocket over a plain one that hits harder alone.
function D.group_score(name) return arms.rank(name) * math.max(1, math.min(8, math.pi * area_radius(name) ^ 2 / 4)) end

-- Those that come up to it bite from nearer than this. A round that hits them counts for that only if, taken over all of them, one
-- dies to it in NEAR_KILL seconds: in play wooden darts killed charging medium biters (2.4 s each) that rifle rounds flew past for
-- ever, and against big ones (100 s each) did nothing.
local NEAR_REACH, NEAR_KILL = 6, 10
local function hurts_near(st, name, foes)
  local info, time, n = threat.ammo(name), 0, 0
  for _, en in ipairs(foes or {}) do
    if en.range > 0 and en.range < NEAR_REACH and en.weight > 0 then
      local dps = threat.per_shot(info, en.resist, st.mult) * st.fired + threat.over_time(info, en.resist, st.mult)
      time, n = time + en.weight * en.health / math.max(dps, 0.01), n + en.weight
    end
  end
  return time <= NEAR_KILL * n
end

-- How a gun's plain rounds rank before what they do, the general gun's order: `rounds` enough of them, then those that hit what is
-- near and hurt what comes there (`foes`: whom it is armed against, or nil). (`dead` hangs on the gun as well as on the round:
-- `ap`.) The plan and the hand both ask it. Only for the gun for the bulk: one that out-reaches it, and the priority gun, are fired
-- from afar (`D.enough_tier`).
function D.tier(force, ap, name, rounds, foes)
  local st = threat.shot_stats(force, ap, name)
  return (rounds >= D.ENOUGH and 2 or 0) + (st.dead == nil and hurts_near(st, name, foes) and 1 or 0)
end
function D.enough_tier(rounds) return rounds >= D.ENOUGH and 2 or 0 end

-- A gun's standing with an ammo: its range, whether it hits an area, damage a second with it (`dps`, on paper) and what the choice of
-- the gun for the bulk goes by (`worth`: against those it is armed for). A gun with less than enough of it ranks
-- after the guns that have it (`enough`). `far`: it is fired from afar, what flies past near counts for nothing. Returns two: as a plain gun (its best ammo without a blast, against those it is armed for)
-- and as an area gun (its best by what the blast does to a group); nil where it has no such ammo.
function D.gun(facts, g, far)
  local ap = gunproto.attack(prototypes.item[g])
  local cats = arms.categories(ap)
  local function rounds_of(name) return facts.n(name) * magazine(name) end
  local avail = function(name) return facts.can(name) and 1 or 0 end
  local function tier(name)
    if far then return D.enough_tier(rounds_of(name)) end
    return D.tier(facts.force, ap, name, rounds_of(name), facts.enemies)
  end
  -- The ammo the gun has loaded now: kept unless another is clearly better (15% more damage: arms.pick's rule, the one arm and the fill
  -- use too) - the loadout doesn't flip between two near ammos as stock counts change.
  local loaded
  for i = 1, facts.slots do
    local w = facts.worn[i]
    if w and w.gun == g and w.ammo then loaded = w.ammo end
  end
  -- (The ammo of the game is looked through once a gun: what is plain and what is area.)
  local kinds = {[false] = {}, [true] = {}}
  for _, a in ipairs(arms.ammo_list()) do
    if cats[a.category] then
      local list = kinds[threat.hits_area(a.name)]
      list[#list + 1] = a
    end
  end
  local function standing(area, score)
    if #kinds[area] == 0 then return nil end
    local best = arms.pick{list = kinds[area], cats = cats, hand = true, count = avail, tier = tier, loaded = loaded, keep_held = true, score = score,
      enemies = facts.enemies, filter = function(name) return threat.hits_area(name) == area end}
    if not best then return nil end
    local dps = arms.gun_value(facts.force, g, nil, best)
    return {name = g, range = arms.range_with(ap, best), area = area, ammo = best, line = threat.ammo(best).line or false,
      enough = rounds_of(best) >= D.ENOUGH, dps = dps, worth = not area and arms.crowd_value(facts.force, g, facts.enemies, best) or nil}
  end
  return standing(false), standing(true, D.group_score)
end

-- What a gun or a turret is fed with and how much, {{ammo, count}}: `first` as far as `count(name)` has it, then the next best its
-- categories take, until there are `want` in all. The one answer to what is fetched and what of it is kept: a few of the best never stand
-- in for plenty of the good. `ctx`: what arms.pick weighs them by, and what it may take (`filter`).
function D.feed(ctx, first, want, count)
  local out, taken, name, of = {}, {}, first, {}
  for k, v in pairs(ctx) do of[k] = v end
  of.count, of.filter = count, function(a) return not taken[a] and (not ctx.filter or ctx.filter(a)) end
  while name and want > 0 do
    local n = math.min(count(name), want)
    if n > 0 then out[#out + 1] = {ammo = name, count = n} end
    taken[name], want = true, want - n
    name = arms.pick(of)
  end
  return out
end

-- The roles over the guns it has or could make: a gun's standing (D.gun) or nil for each of general, area, priority, backup, spare.
function D.roles(facts)
  local names = {}
  local seen = {}
  local function add(g) if g and not seen[g] then seen[g] = true; names[#names + 1] = g end end
  for i = 1, facts.slots do local w = facts.worn[i] if w and not w.hidden then add(w.gun) end end
  for _, g in ipairs(facts.guns) do
    if facts.can_gun(g) then add(g) end
  end
  -- The loadout is the best SET of up to three guns for the threat, not three fixed ranges:
  --   general  - the gun for the bulk of what comes: sustained damage, weighed by its reach (short to mid range; a gun that covers short
  --              range better than another makes the other redundant), never with a blast;
  --   area     - the gun whose shot hits an area (explosive rockets, flame, chain lightning) for a dense group;
  --   priority - the gun that kills the big enemy of the place armed for (damage a shot after its resistances, against its health): the
  --              gun with the longest reach and the heaviest shot when no such enemy is known (a sniper rifle, a railgun).
  --   backup   - a gun that out-reaches the general one, else one clearly stronger up close;
  --   spare    - a slot still empty: the best other gun at hand, of another kind.
  local plains, areas = {}, {}
  local function measure(info)
    local st = threat.shot_stats(facts.force, gunproto.attack(prototypes.item[info.name]), info.ammo)
    info.alpha, info.rate, info.near = threat.per_shot(threat.ammo(info.ammo), {}, st.mult), st.fired, st.dead == nil
  end
  local function add_to(list, info)
    measure(info)
    list[#list + 1] = info
  end
  for _, g in ipairs(names) do
    local plain, blast = D.gun(facts, g)
    if plain then add_to(plains, plain) end
    if blast then add_to(areas, blast) end
  end
  -- A gun that out-reaches one is fired from afar: its rounds are the ones that do the most, near or not.
  local function from_afar(p)
    local plain = D.gun(facts, p.name, true)
    for k, v in pairs(plain) do p[k] = v end
    p.far = true
    measure(p)
  end
  -- Decided before any role where there is a gun whose best rounds hit what is near whatever else it has (a shotgun): one that
  -- reaches farther takes no weaker round to hit near, or it would pass for the better gun for the bulk and leave that one out.
  local shortest
  for _, p in ipairs(plains) do
    if p.near and p.enough and D.gun(facts, p.name, true).ammo == p.ammo then shortest = math.min(shortest or p.range, p.range) end
  end
  for _, p in ipairs(shortest and plains or {}) do
    if p.range > shortest then from_afar(p) end
  end
  -- The area gun comes first: the best of those that can hit an area. The gun for the bulk is the best plain one of the others; with no
  -- other plain gun, the area gun holds both roles, unless another can hit an area too and takes that one.
  local function best_area(skip)
    local best
    for _, a in ipairs(areas) do
      if a.name ~= skip and (not best or (a.enough and not best.enough) or (a.enough == best.enough and a.dps > best.dps)) then best = a end
    end
    return best
  end
  local area = best_area()
  if area then
    local others = {}
    for _, p in ipairs(plains) do if p.name ~= area.name then others[#others + 1] = p end end
    if #others > 0 then plains = others
    elseif #plains > 0 then area = best_area(area.name) or area end
  end
  -- A support gun is chosen before the gun for the bulk too: beside a plain gun with its rounds that fires no slower, one that out-reaches
  -- it by 1.3 and whose shot at one target (of pellets, one) is 1.5 times its. It is for what is far or tough. The plain gun of the
  -- shortest reach is never one, so there is always a gun left for the bulk.
  local support, pool, supports = {}, {}, {}
  local function one_target(p)
    local pellets = 1
    for _, h in ipairs(p.line and threat.ammo(p.ammo).hits or {}) do pellets = math.max(pellets, h.count) end
    return p.alpha / pellets
  end
  for _, p in ipairs(plains) do
    for _, q in ipairs(plains) do
      if q.enough and p.rate <= q.rate and p.range >= q.range * 1.3 and one_target(p) >= one_target(q) * 1.5 then support[p], supports[p.name] = true, true end
    end
    if not support[p] then pool[#pool + 1] = p end
  end
  -- A heavy gun - a shot several times heavier than any other's, fired slower - is no gun for the bulk either.
  local heavy
  do
    -- (Judged among those that hit what is near, when any does: a gun that can't is no other choice for the bulk.)
    local near = {}
    for _, p in ipairs(plains) do if p.near then near[#near + 1] = p end end
    local among = #near > 0 and near or plains
    local top, second_alpha, second_rate = nil, 0, 0
    for _, p in ipairs(among) do
      if not top or p.alpha > top.alpha then
        if top then second_alpha, second_rate = math.max(second_alpha, top.alpha), math.max(second_rate, top.rate) end
        top = p
      else
        second_alpha, second_rate = math.max(second_alpha, p.alpha), math.max(second_rate, p.rate)
      end
    end
    if top and #among >= 2 and top.alpha >= 3 * second_alpha and top.rate < second_rate then heavy = top end
  end
  local widest = 0
  for _, p in ipairs(pool) do if p ~= heavy then widest = math.max(widest, p.range) end end
  -- (A gun whose shot scatters pellets lands them all only up close: half its sum counts for the bulk of what comes.)
  local function coverage(p) return p.worth * (0.5 + 0.5 * p.range / math.max(widest, 1)) * (p.line and 0.5 or 1) end
  local general
  for _, p in ipairs(pool) do
    -- (Enough rounds first, then one that hits what bites, then the most damage.)
    local better = not general
    if general then
      if p.enough ~= general.enough then better = p.enough
      elseif p.near ~= general.near then better = p.near
      else better = coverage(p) > coverage(general) end
    end
    if p ~= heavy and better then general = p end
  end
  -- The gun in the first slot stays unless another covers clearly more (the ammo's rule, arms.KEEP). Only once the best is found: asked
  -- inside the loop, the answer hung on the order.
  local worn = facts.worn[1] and facts.worn[1].gun
  for _, p in ipairs(general and pool or {}) do
    if p.name == worn and p ~= heavy and p.enough == general.enough and p.near == general.near and coverage(general) <= coverage(p) * arms.KEEP then
      general = p
    end
  end
  -- The same for whatever out-reaches the one chosen.
  for _, p in ipairs(general and plains or {}) do
    if p ~= general and not p.far and p.range > general.range then from_afar(p) end
  end
  local notes = {}
  local priority, backup
  local top = facts.top
  -- What a gun firing `ammo` is worth against the toughest: a shot's damage after its resistances, capped at its health, times the shots
  -- a second, plus damage over time.
  local function value_vs(g, ammo) return arms.gun_value(facts.force, g, {top.entry}, ammo) end
  -- The gun that does most to it (`only`: of those); among `only`, one whose shot it all but shrugs off isn't named.
  local function for_toughest(only)
    local best
    for _, g in ipairs(names) do
     if not (area and area.name == g) and (not only or only[g]) then -- (A gun fills one slot: the area gun is not the priority one too.)
      local ap = gunproto.attack(prototypes.item[g])
      -- (Plain ammo: the area gun has its own slot. At least ENOUGH behind it.)
      local function rounds(name) return facts.sure(name) * magazine(name) end
      local name, v, r = arms.pick{cats = arms.categories(ap), count = rounds, least = D.ENOUGH,
        filter = function(n) return not threat.hits_area(n) end,
        score = function(n) return value_vs(g, n) end}
      local st = name and threat.shot_stats(facts.force, ap, name)
      local hurts = name and (not only or threat.per_shot(threat.ammo(name), top.entry.resist, st.mult) >= HURTS * threat.per_shot(threat.ammo(name), {}, st.mult))
      if hurts and (not best or v > best.value) then best = {gun = g, ammo = name, value = v, rounds = r, ap = ap} end
     end
    end
    return best
  end
  if top and general then
    -- (A support gun is there for just that. With none that can, any gun that is clearly better at it than the gun for the bulk.)
    local far = for_toughest(supports)
    local best = far or for_toughest()
    if best and (far or best.value > value_vs(general.name, general.ammo) * 1.5) then
      if best.gun ~= general.name then
        priority = {name = best.gun, range = arms.range_with(best.ap, best.ammo), ammo = best.ammo, enough = true, dps = best.value,
          area = false, line = threat.ammo(best.ammo).line or false, priority = top.name}
      end
    end
  elseif general then
    -- No big enemy known: the long-reach, heavy-shot gun, when it clearly out-reaches and out-hits the general one.
    for _, p in ipairs(plains) do
      if p ~= general and p.enough and p.range >= general.range * 1.3 and p.alpha >= general.alpha * 1.5 and (not priority or p.range > priority.range) then priority = p end
    end
    if not priority and heavy and heavy ~= general and heavy.enough and heavy.range >= general.range then priority = heavy end
  end
  -- (No rule named one: the support gun that reaches farthest, so it is never a mere backup.)
  if general and not priority then
    for _, p in ipairs(plains) do
      if support[p] and p.enough and (not priority or p.range > priority.range) then priority = p end
    end
  end
  -- (A gun that out-reaches the general one is its backup at range, and comes before one that out-hits it at shorter reach, up close: the
  -- sniper rifle a siege needs is never given up for a pistol. Its ammo need not be stocked yet - arm fetches it - only available.)
  local function is_reach(p) return p.range > general.range * 1.1 and p.dps >= general.dps * 0.2 end
  local function is_close(p) return p.enough and p.range < general.range and p.dps >= general.dps * 1.3 end
  -- (Only where a slot is left for it: a fourth gun was fetched and taken back at every arming.)
  local taken, open = {}, facts.slots
  for _, p in ipairs({general or false, area or false, priority or false}) do
    if p and not taken[p.name] then taken[p.name], open = true, open - 1 end
  end
  for _, p in ipairs(open > 0 and plains or {}) do
    if p ~= general and p ~= priority and not (priority and priority.name == p.name) and not (area and area.name == p.name) and is_reach(p)
        and (not backup or p.range > backup.range) then backup = p end
  end
  for _, p in ipairs(open > 0 and plains or {}) do
    if p ~= general and p ~= priority and not (priority and priority.name == p.name) and not (area and area.name == p.name) and p ~= backup then
      if not backup and is_close(p) then backup = p end
    end
  end
  -- A slot still empty takes the best other gun at hand with enough ammo, of another kind than the ones chosen (no ammo in common): a player
  -- doesn't leave a slot empty with a loaded gun in the chest. Never one that would have to be made for it.
  local chosen, kinds, filled = {}, {}, 0
  for _, p in ipairs({general or false, area or false, priority or false, backup or false}) do
    if p and not chosen[p.name] then
      chosen[p.name], filled = true, filled + 1
      for c in pairs(arms.categories(gunproto.attack(prototypes.item[p.name]))) do kinds[c] = true end
    end
  end
  local spare
  if filled < facts.slots then
    for _, p in ipairs(plains) do
      local at_hand = not chosen[p.name] and p.enough and facts.at_hand(p.name)
      if at_hand then
        for c in pairs(arms.categories(gunproto.attack(prototypes.item[p.name]))) do at_hand = at_hand and not kinds[c] end
      end
      if at_hand and (not spare or coverage(p) > coverage(spare)) then spare = p end
    end
  end
  for _, p in ipairs(plains) do
    if not chosen[p.name] and p ~= spare then
      notes[#notes + 1] = p.name .. " left out: " .. (open <= 0 and (is_reach(p) or is_close(p)) and "the gun slots are taken"
        or (general.name .. " covers its job (" .. math.floor(general.worth + 0.5) .. " against its " .. math.floor(p.worth + 0.5) .. " damage a second, reach " .. math.floor(general.range) .. " against " .. math.floor(p.range) .. ")"))
    end
  end
  -- Every gun weighed and what it came to (the arm says it: why a gun in a chest wasn't taken is read from here, not guessed).
  local considered = {}
  local function weighed(p, role) considered[#considered + 1] = {gun = p.name, ammo = p.ammo, dps = math.floor(p.dps + 0.5), range = p.range, enough = p.enough, kept = role} end
  for _, p in ipairs(plains) do
    local role = (p == general and "general") or (priority and p.name == priority.name and "priority") or (backup and p.name == backup.name and "backup")
      or (p == spare and "spare") or "left out"
    weighed(p, role)
  end
  if area then weighed(area, "area") end
  table.sort(considered, function(a, b) if a.dps ~= b.dps then return a.dps > b.dps end return a.gun < b.gun end)
  return {general = general, area = area, priority = priority, backup = backup, spare = spare, notes = notes, considered = considered,
    short = general, long = priority or general}
end

return D
