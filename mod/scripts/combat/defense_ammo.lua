-- Defense helpers: the ammo/turret numbers and timings, owned buildings, hand-crafting (the choices themselves are arms.lua's).
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local defense = require("scripts.combat.defense_shared")
local techs = require("scripts.knowledge.tech")
local handcraft = require("scripts.core.handcraft")
local enemies = require("scripts.core.enemies")
local jobs = require("scripts.job.jobs")
local crafts = require("scripts.crew.crafts")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")
local gunproto = require("scripts.core.gun_proto")
local by_type = require("scripts.core.built")
local containers = require("scripts.core.containers")
local jobs_supply = require("scripts.job.jobs_supply")
local supply = require("scripts.job.supply")
local choice = require("scripts.knowledge.supply_choice")
local geometry = require("scripts.core.geometry")

-- Gun turrets: below AMMO_LOW magazines the upkeep tops them up to AMMO_FILL; a new turret gets AMMO_START at once.
local AMMO_LOW, AMMO_FILL, AMMO_START = 10, 25, 10
-- Artillery: shells are one to a stack, so a handful.
local SHELL_LOW, SHELL_FILL = 1, 5
local UPKEEP_TICKS = 150 -- (not 120: the respawn check runs on that period; events_ticks gives each period its own slot)
local ATTACK_TOLD = 30 * 60      -- at most one base_attacked event per engineer in this long
local SHORT_TOLD = 5 * 60 * 60   -- and one ammo-short event
local WALL_MAX, RADIUS_MAX = 400, 40 -- (a wall that closes a ring of radius 40 is about 270 tiles)
-- Widening the ring against splash was measured to lose turrets (see M.fortify): off, the splash is only reported.
local SPACE_FOR_SPLASH = false
local RING_SLACK = 1.5           -- a turret stands within this many tiles of the asked radius, never further
local WALL_GAP = 3               -- tiles from the turrets out to the wall that closes them
local TURRET_TYPES = {["ammo-turret"] = true}
local ARTILLERY_TYPES = {["artillery-turret"] = true, ["artillery-wagon"] = true}

---------------------------------------------------------------------------
-- Prototype knowledge and ammo choices are knowledge/arms.lua's (the one owner); these are its names for the defense parts.
local ammo_names, items_of_type, categories_of = arms.ammo_list, arms.items_of_type, arms.categories
local proto_categories, turret_categories, ammo_rank, gun_rank = arms.proto_categories, arms.turret_categories, arms.rank, arms.gun_rank
local ammo_inventory = arms.ammo_inventory
local function ammo_count(entity)
  local inv = ammo_inventory(entity)
  return inv and inv.get_item_count() or 0
end
-- How many magazines each of `n` turrets at `center` gets: what kills the enemies there (units near it) after their resistances,
-- with threat.KILL_MARGIN over, shared out, never below the floor (AMMO_START) and never above half a stack (a turret that is lost
-- takes its stack with it). Returns it and how many enemies were near.
-- `wave`: what is expected ({n, entries}, defense_expect.wave): what of its `n` isn't near yet takes what one of it takes on average,
-- so a turret put up after the biters left gets what they call for.
local function ammo_for(e, ammo, turret_entity, center, n, wave)
  local item = prototypes.item[ammo]
  local floor_, cap = AMMO_START, math.max(math.floor(item.stack_size / 2), AMMO_START)
  local ap = gunproto.attack(prototypes.entity[turret_entity])
  local mult = threat.shot_stats(e.force, ap, ammo, turret_entity).mult
  local info, size = threat.ammo(ammo), math.max(item.magazine_size or 1, 1)
  local near, count = {}, 0
  for _, u in ipairs(enemies.near(e.surface, e.force, center, 50, enemies.ROAMING_TYPES)) do
    count = count + 1
    near[count] = {resist = threat.resistances(u.prototype), health = u.prototype.get_max_health(), weight = 1}
  end
  local needed = threat.rounds_to_kill(near, info, mult)
  if wave and wave.n > count then
    local of = 0
    for _, en in ipairs(wave.entries) do of = of + en.weight end
    if of > 0 then needed = needed + (wave.n - count) * threat.rounds_to_kill(wave.entries, info, mult) / of end
  end
  local each = math.ceil(needed / size * threat.KILL_MARGIN / math.max(n, 1))
  return math.min(math.max(each, floor_), cap), count
end
-- The engineer's own buildings of some types on its surface, by unit number (no chest a player marked for another engineer).
local function owned(rec, types)
  local out = {}
  for t in pairs(types) do
    for _, entity in pairs(by_type.of(rec, t)) do
      if entity.valid and not (containers.is_chest(t) and jobs_supply.siblings(rec, entity)) then out[#out + 1] = entity end
    end
  end
  table.sort(out, function(a, b) return a.unit_number < b.unit_number end)
  return out
end
-- Why `name` can't be made now: not researched (and what unlocks it) or the ingredients short.
local function why_not(e, name)
  local recipe = handcraft.named(e, name)
  if not recipe then return name .. " doesn't exist in this game" end
  if not recipe.enabled then
    local tech = techs.opening(e.force, name)
    return name .. " isn't researched" .. (tech and (": research " .. techs.text(tech)) or "")
  end
  local short = {}
  for _, i in ipairs(recipe.ingredients) do
    local have = e.get_item_count(i.name)
    if have < i.amount then short[#short + 1] = i.amount .. " " .. i.name .. " (have " .. have .. ")" end
  end
  return name .. " needs " .. (#short > 0 and table.concat(short, ", ") or "ingredients made first")
end
local function can_craft(e, name)
  return handcraft.count(e, name) > 0
end
-- Whether making `name` now takes only what is spare: nothing is saved up for a goal, the turrets aren't short of ammo (ammo first),
-- and what is held and nobody else's (crafts.spare) covers two of it (so the last set of materials stays for whatever needs it).
local function surplus_ok(rec, name)
  if defense.plates_for_rounds(rec) then return false end
  if jobs.saving_plates and jobs.saving_plates(rec) then return false end
  return crafts.spare(rec, name, 2) == 2
end
-- Orders hand-crafting (crew/crafts.lua). `quiet`: its end doesn't wake the AI. `by`: upkeep (default) or kit.
local function craft(rec, name, count, quiet, by)
  by = by or "upkeep"
  local n = math.min(count, crafts.available(rec, name, by, count))
  if n <= 0 then return 0 end
  local _, started = crafts.order(rec, {recipe = name, count = n, by = by, quiet = quiet})
  return started
end

---------------------------------------------------------------------------
-- Equipment grids (armor and vehicles)

---------------------------------------------------------------------------
-- A mend's repair pack, a gun's shells and a vehicle's fuel and rounds are had where the engine says (job/supply, row `supplies`).

-- supply.where's answer for `need` of `item`: "wait" with no lines while the base is still being looked through.
function defense.supplies(rec, item, need, quality)
  return supply.where(rec, {item = item, need = need, quality = quality, row = "supplies", anyway = supply.look_over(rec)})
end
-- How many the lines of answer `a` bring.
function defense.supply_brings(a)
  local n = 0
  for _, line in ipairs(a.lines) do n = n + line.avail end
  return n
end
-- Appends to `steps` the takes that bring `need` of `item` as answer `a` says, tagged `tag`.
function defense.supply_takes(rec, a, item, need, steps, tag, quality)
  local last = steps[#steps]
  if not a.round then choice.route(a.lines, last and (last.from or last.x and last) or rec.entity.position) end
  -- (A take that falls short is asked again; of another quality than normal there is nothing to ask again by.)
  local more = not quality and {exclude = {}, row = "supplies"} or nil
  for _, line in ipairs(a.lines) do
    local n = math.min(line.avail, need)
    if n > 0 then
      local step = supply.step(rec, line, item, n, more)
      step.quality, step.tag, step.bundle = quality, tag, #steps + 1
      steps[#steps + 1], need = step, need - n
    end
  end
end
-- Why none of `item` is fetched though some lies somewhere (answer `a`): {code, facts}, or nil when nothing does.
function defense.supply_no(a, item, need)
  local dead = a.dead and a.dead[1]
  if dead then
    return {code = "death", facts = {item = item, n = dead.avail, at = {name = dead.entity.name, x = dead.x, y = dead.y}}}
  end
  local p = a.aside
  if p then
    return {code = p.put_away and "put_away" or "feeds", facts = {item = item, n = p.n, at = {name = p.entity.name, x = p.x, y = p.y}}}
  end
  return {code = "left", facts = {item = item, n = need}}
end
-- The sentence of supply_no's answer, made where it is told; nil when there is nothing to say.
function defense.supply_said(rec, no)
  local f = no.facts
  local why = no.code == "death" and "the way there is sure death"
    or no.code == "put_away" and "an order had it put there, so I leave it: take it from there first"
    or no.code == "feeds" and "that chest keeps it for a machine that uses it: take it from there first"
  if why then return f.n .. " " .. f.item .. " in the " .. f.at.name .. " at " .. geometry.short_text(f.at) .. ": " .. why end
  return jobs.far_note and jobs.far_note(rec, f.item, f.n, true, true)
end

return {AMMO_FILL = AMMO_FILL, AMMO_LOW = AMMO_LOW, AMMO_START = AMMO_START, ARTILLERY_TYPES = ARTILLERY_TYPES, ATTACK_TOLD = ATTACK_TOLD, RADIUS_MAX = RADIUS_MAX, RING_SLACK = RING_SLACK, SHELL_FILL = SHELL_FILL, SHELL_LOW = SHELL_LOW, SHORT_TOLD = SHORT_TOLD, SPACE_FOR_SPLASH = SPACE_FOR_SPLASH, TURRET_TYPES = TURRET_TYPES, UPKEEP_TICKS = UPKEEP_TICKS, WALL_GAP = WALL_GAP, WALL_MAX = WALL_MAX, ammo_count = ammo_count, ammo_for = ammo_for, ammo_inventory = ammo_inventory, ammo_names = ammo_names, ammo_rank = ammo_rank, can_craft = can_craft, categories_of = categories_of, craft = craft, gun_rank = gun_rank, items_of_type = items_of_type, owned = owned, proto_categories = proto_categories, surplus_ok = surplus_ok, turret_categories = turret_categories, why_not = why_not}
