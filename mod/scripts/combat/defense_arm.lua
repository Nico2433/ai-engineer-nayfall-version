-- Defense `arm`: choosing the gun, ammo and armor held against the enemies at hand, and reporting it.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local enemies = require("scripts.core.enemies")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
local threat = require("scripts.combat.threat")
local marks = require("scripts.crew.marks")
local M = require("scripts.combat.defense_shared")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_equipment = require("scripts.combat.defense_equipment")
local ammo_names = defense_ammo.ammo_names
local ammo_rank = defense_ammo.ammo_rank
local can_craft = defense_ammo.can_craft
local categories_of = defense_ammo.categories_of
local craft = defense_ammo.craft
local craftable_ammo = defense_ammo.craftable_ammo
local gun_rank = defense_ammo.gun_rank
local items_of_type = defense_ammo.items_of_type
local makeable_ammo = defense_ammo.makeable_ammo
local surplus_ok = defense_ammo.surplus_ok
local why_not = defense_ammo.why_not
local grid_fill = defense_equipment.grid_fill
local grid_report = defense_equipment.grid_report
local grid_why = defense_equipment.grid_why
local power_note = defense_equipment.power_note
local power_of = defense_equipment.power_of
local robots_in = defense_equipment.robots_in
local vehicles_with_grid = defense_equipment.vehicles_with_grid

-- How far past a blast's edge own things must be before it is let off.
local BLAST_MARGIN = 2
-- The nearest thing of the force's (anything with health but the engineer and ghosts) within `radius` of `position`: it and how far.
local function own_near(e, position, radius, ignore)
  local best, best_d
  for _, ent in ipairs(e.surface.find_entities_filtered{position = position, radius = radius, force = e.force}) do
    if ent ~= e and ent ~= ignore and ent.valid and ent.is_entity_with_health and ent.type ~= "entity-ghost" then
      local d = util.distance(position, ent.position)
      if not best_d or d < best_d or (d == best_d and ent.unit_number and best.unit_number and ent.unit_number < best.unit_number) then best, best_d = ent, d end
    end
  end
  return best, best_d
end
-- Damage per hit of an ammo item against the enemies (a plain sum of its damage with none known).
local function ammo_value(name, enemies)
  local info = threat.ammo(name)
  if #enemies > 0 then return threat.effective(info, enemies) end
  local sum = 0
  for _, amount in pairs(info.damage) do sum = sum + amount end
  return sum
end
-- The ammo of `cats` held by `holder` that does the most damage to `enemies`, never an area one while own things stand within its
-- blast (+margin) of `at`; the ammo, its value, and the area ammo that was kept off (name, what it would hit).
local function choose_ammo(e, holder, cats, enemies, at, ignore)
  local best, best_v, off
  for _, a in ipairs(ammo_names()) do
    if cats[a.category] and holder.get_item_count(a.name) > 0 then
      local radius = threat.blast(a.name)
      local hit = radius > 0 and own_near(e, at, radius + BLAST_MARGIN, ignore) or nil
      if hit then
        off = off or {ammo = a.name, hits = hit.name}
      else
        local v = ammo_value(a.name, enemies)
        if not best or v > best_v or (v == best_v and ammo_rank(a.name) > ammo_rank(best)) then best, best_v = a.name, v end
      end
    end
  end
  return best, best_v, off
end
-- The one rule for swapping the ammo in a gun's slot, so every writer (arm, the kit's fill) agrees: what is loaded stays unless the ammo
-- `name` (worth `v` against `enemies`, as choose_ammo says) is clearly better, 15% more; with no enemies the plain damage decides alike.
local KEEP_LOADED = 1.15
local function keep_loaded(slot, cats, name, v, enemies)
  if not (name and v and slot.valid_for_read and slot.name ~= name) then return name end
  local ok, cat = pcall(function() return prototypes.item[slot.name].ammo_category.name end)
  if not (ok and cats[cat]) then return name end
  if v <= ammo_value(slot.name, enemies) * KEEP_LOADED then return slot.name end
  return name
end
local function armor_value(name, incoming)
  if next(incoming) == nil then
    local score = 0
    for _, r in pairs(prototypes.item[name].resistances or {}) do score = score + (r.decrease or 0) + (r.percent or 0) * 100 end
    return score + (prototypes.item[name].equipment_grid and 1 or 0)
  end
  return threat.armor_saves(name, incoming) + (prototypes.item[name].equipment_grid and 0.001 or 0)
end
-- The equipment of the armor coming off, into `main` (all of it, or nothing when there may not be room).
local function strip_grid(worn, main)
  if not (worn.valid_for_read and worn.grid and main.count_empty_stacks() > #worn.grid.equipment) then return end
  for _, q in ipairs(worn.grid.equipment) do
    local got = worn.grid.take{equipment = q}
    if got then main.insert{name = got.name, count = got.count or 1, quality = got.quality} end
  end
end
local function grid_cells(name)
  local grid = prototypes.item[name].equipment_grid
  return grid and grid.width * grid.height or 0
end
-- Whether armor `a` is at least as good as `b` in every resistance and in grid cells, and better somewhere. (No damage mix in it,
-- so it never takes off what `arm` chose against the enemies at hand.)
local function outclasses(a, b)
  local ra, rb = threat.resistances(prototypes.item[a]), threat.resistances(prototypes.item[b])
  local better = grid_cells(a) > grid_cells(b)
  if grid_cells(a) < grid_cells(b) then return false end
  local kinds = {}
  for k in pairs(ra) do kinds[k] = true end
  for k in pairs(rb) do kinds[k] = true end
  for k in pairs(kinds) do
    for _, field in ipairs({"decrease", "percent"}) do
      local x, y = ra[k] and ra[k][field] or 0, rb[k] and rb[k][field] or 0
      if x < y then return false end
      better = better or x > y
    end
  end
  return better
end
-- Puts on armor held that outclasses what's worn (taken from a chest, handed over), its grid's equipment moving across. Returns its
-- name, else nil. engineer.care calls it while idle, `take` when it ends.
function M.wear_best(rec)
  local e = rec.entity
  local armor, main = e.get_inventory(defines.inventory.character_armor), e.get_main_inventory()
  if not (armor and main) then return nil end
  local worn = armor[1]
  local best
  for i = 1, #main do
    local stack = main[i]
    if stack.valid_for_read and stack.is_armor and (not worn.valid_for_read or outclasses(stack.name, worn.name))
      and (not best or outclasses(stack.name, best.name)) then best = stack end
  end
  if not best then return nil end
  local equipped = worn.valid_for_read and worn.grid and #worn.grid.equipment > 0
  if equipped and (grid_cells(best.name) == 0 or main.count_empty_stacks() <= #worn.grid.equipment) then return nil end
  local name = best.name
  strip_grid(worn, main)
  if worn.valid_for_read then worn.swap_stack(best) else worn.transfer_stack(best) end
  if equipped and worn.grid then grid_fill(worn.grid, main) end
  local player = locate.owner_player(rec)
  if player and player.connected then gui.note(rec.id, "Put on " .. name .. ".") end
  return name
end
engineer.wear_best = M.wear_best
-- Why a gun has no ammo loaded, said truthfully: ammo of its kind held in the pack (kept out of the gun next to own buildings when its blast
-- would reach them, loaded once away), or none at all.
local function unloaded_text(e, gun)
  local cats = categories_of(prototypes.item[gun].attack_parameters)
  local name, _, off = choose_ammo(e, e.get_main_inventory(), cats, {}, e.position)
  if off then
    return "no ammo loaded: " .. off.ammo .. " x" .. e.get_item_count(off.ammo) .. " held, kept out because your " .. off.hits ..
      " stands inside its blast; it is loaded once away from your buildings"
  end
  if name then return "no ammo loaded yet: " .. name .. " x" .. e.get_item_count(name) .. " held" end
  return "no ammo held for it"
end
local function weapons_text(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local out = {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      out[#out + 1] = guns[i].name .. (ammo[i].valid_for_read and (" with " .. ammo[i].count .. " " .. ammo[i].name) or (" (" .. unloaded_text(e, guns[i].name) .. ")"))
    end
  end
  return #out > 0 and out or nil
end
-- One short line on why this gun, ammo and armor: the strongest enemy's resistance to what the ammo deals, and the choice.
local function reasoning(enemies, ammo, ammo_eff, alt, alt_eff, armor, off, priority)
  local parts = {}
  if priority then parts[#parts + 1] = priority end
  local top
  for _, en in ipairs(enemies) do if not top or en.weight > top.weight then top = en end end
  if top then
    local kinds = {}
    for kind in pairs(ammo and threat.ammo(ammo).damage or {}) do kinds[#kinds + 1] = kind end
    table.sort(kinds)
    local seen = {}
    for _, kind in ipairs(kinds) do
      local r = top.resist[kind]
      if r and (r.decrease > 0 or r.percent > 0) then seen[#seen + 1] = kind .. " " .. math.floor(r.percent * 100 + 0.5) .. "%/" .. r.decrease end
    end
    parts[#parts + 1] = top.name .. (#seen > 0 and (" resists " .. table.concat(seen, ", ")) or " resists nothing the ammo deals")
  else
    parts[#parts + 1] = "no enemies seen near the target"
  end
  if ammo then
    parts[#parts + 1] = ammo .. " best (" .. math.floor(ammo_eff * 10 + 0.5) / 10 .. " per hit" ..
      (alt and (", " .. alt .. " " .. math.floor(alt_eff * 10 + 0.5) / 10) or "") .. ")"
  end
  if armor then parts[#parts + 1] = armor .. " takes the most off what they deal" end
  if off then parts[#parts + 1] = off.ammo .. " kept off: its blast would hit your " .. off.hits end
  return table.concat(parts, "; ")
end
-- Equips the best gun, ammo and armor the engineer holds against the enemies near `args.x, args.y` (else where it stands): ammo and
-- guns by the damage they really do against what those enemies resist, armor by what it takes off what they deal, read from the
-- prototypes; never area ammo with own buildings in its blast. Fills the armor's grid, queues the crafting of what's better and
-- makeable, and says what is on it afterwards and what is missing. Everything reported is read back from the inventories.
-- Where the engineer is arming for: the point named; else the enemy-side ping of this request (the newest ping with hostile things
-- near it); else the point `clear` was last sent to; else the enemies near it; else the nearest hostile group on the surface, or where it
-- was last attacked. Returns the point and a few words on why that one.
local ARM_ENEMY_TYPES = enemies.HOSTILE_TYPES
function M.arm_target(rec, args)
  local e = rec.entity
  args = args or {}
  if type(args.x) == "number" and type(args.y) == "number" then return {x = args.x, y = args.y}, "the point named" end
  for _, p in ipairs(marks.current(rec.id)) do
    if p.surface == e.surface.name then
      for _, en in ipairs(e.surface.find_entities_filtered{position = {x = p.x, y = p.y}, radius = 60, type = ARM_ENEMY_TYPES}) do
        if en.force ~= e.force and e.force.is_enemy(en.force) then return {x = p.x, y = p.y}, "the enemies at your ping" end
      end
    end
  end
  local d = rec.defense
  if d and d.clear_target and game.tick - d.clear_target.tick < 20 * 3600 then
    return {x = d.clear_target.x, y = d.clear_target.y}, "the nest I was sent to"
  end
  if #e.surface.find_entities_filtered{position = e.position, radius = 150, type = ARM_ENEMY_TYPES, limit = 1} > 0 then return e.position, "the enemies near me" end
  local near = e.surface.find_nearest_enemy{position = e.position, max_distance = 800, force = e.force}
  if near then return {x = near.position.x, y = near.position.y}, "the nearest enemies" end
  if d and d.last and game.tick - d.last.tick < 20 * 3600 then return d.last.position, "where I was last attacked" end
  return e.position, "here"
end
function M.arm(rec, args)
  args = args or {}
  -- (args.surplus: the standing kit's own call: crafts only from spare materials, quietly. A call from the AI crafts what it can.)
  local function make(name, n) return (not args.surplus or surplus_ok(rec, name)) and craft(rec, name, n, args.quiet) or 0 end
  local make_ammo = make -- (the kit's own pass takes no plates a goal is saving for its gun's magazines either; `make` is shadowed below)
  local e = rec.entity
  local main = e.get_main_inventory()
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local armor = e.get_inventory(defines.inventory.character_armor)
  local missing, crafting, grids = {}, {}, {}
  local at, why_there = M.arm_target(rec, args)
  local enemies = threat.enemies(e.surface, e.force, at, 150)
  local incoming = threat.incoming(enemies)
  if M.kit then M.kit.note_priority(e, enemies) end

  -- Gun: the most damage a second with what it can be fed (the pack's ammo and what is loaded).
  local held_gun, best_value
  local current = guns[1].valid_for_read and guns[1].name or nil
  for _, g in ipairs(items_of_type("gun")) do
    if g == current or main.get_item_count(g) > 0 then
      local ap = prototypes.item[g].attack_parameters
      local name, v = choose_ammo(e, e, categories_of(ap), enemies, e.position)
      local value = name and (v * (ap.damage_modifier or 1) * 60 / math.max(ap.cooldown or 1, 1)) or 0
      value = value + gun_rank(g) * 1e-6
      if not best_value or value > best_value then held_gun, best_value = g, value end
    end
  end
  if held_gun and held_gun ~= current then
    local stack = main.find_item_stack(held_gun)
    if stack then
      if guns[1].valid_for_read then guns[1].swap_stack(stack) else guns[1].transfer_stack(stack) end
    end
  end
  e.selected_gun_index = 1
  -- A better gun that can be crafted now.
  -- (A gun already in any slot counts as had: the standing kit keeps three.)
  local have_rank = held_gun and gun_rank(held_gun) or 0
  for i = 1, #guns do
    if guns[i].valid_for_read then have_rank = math.max(have_rank, gun_rank(guns[i].name)) end
  end
  local better
  for _, g in ipairs(items_of_type("gun")) do
    if gun_rank(g) > have_rank and (not better or gun_rank(g) > gun_rank(better)) and can_craft(e, g) then better = g end
  end
  if better and make(better, 1) > 0 then crafting[#crafting + 1] = better end
  if not held_gun and not better then
    local want = items_of_type("gun")
    local try = prototypes.item["submachine-gun"] and "submachine-gun" or want[1]
    if try then missing[#missing + 1] = "gun: " .. why_not(e, try) end
  end

  -- Ammo for the gun in slot 1.
  local gun = guns[1].valid_for_read and guns[1].name or nil
  local chosen, chosen_v, alt, alt_v, kept_off
  if gun then
    local cats = categories_of(prototypes.item[gun].attack_parameters)
    local name, v, off = choose_ammo(e, main, cats, enemies, e.position)
    name = keep_loaded(ammo[1], cats, name, v, enemies)
    chosen, chosen_v, kept_off = name, v, off
    -- (The runner-up, for the one-line reason.)
    for _, a in ipairs(ammo_names()) do
      if cats[a.category] and a.name ~= name and main.get_item_count(a.name) > 0 then
        local av = ammo_value(a.name, enemies)
        if not alt_v or av > alt_v then alt, alt_v = a.name, av end
      end
    end
    local slot = ammo[1]
    -- Area ammo already loaded comes out when its blast would reach own buildings around it (inserting rockets into a character
    -- loads them straight into the gun's slot).
    if slot.valid_for_read and slot.name ~= name then
      local radius = threat.blast(slot.name)
      local hit = radius > 0 and own_near(e, e.position, radius + BLAST_MARGIN) or nil
      if hit then
        kept_off = kept_off or {ammo = slot.name, hits = hit.name}
        util.move_stack(slot, main)
      end
    end
    if name and (not slot.valid_for_read or slot.name ~= name) then
      local stack = main.find_item_stack(name)
      if stack then
        if slot.valid_for_read then slot.swap_stack(stack) else slot.transfer_stack(stack) end
      end
    end
    if slot.valid_for_read and slot.name == name then
      local top = 40 - slot.count
      if top > 0 then util.move_items(main, ammo, slot.name, nil, top) end
    end
    local have = (slot.valid_for_read and slot.count or 0)
    if have < 20 then
      local make = craftable_ammo(e, cats)
      if make then
        if make_ammo(make, 10) > 0 then crafting[#crafting + 1] = make .. " x10" end
      elseif have == 0 then
        local named = makeable_ammo(e.force, cats)
        missing[#missing + 1] = "ammo: " .. (named and why_not(e, named) or "nothing this gun fires can be made")
      end
    end
    if kept_off and not name then missing[#missing + 1] = "ammo: only " .. kept_off.ammo .. " held, and its blast would hit your " .. kept_off.hits end
  end

  -- Armor: the one taking the most off what the enemies deal (their damage types and amounts), a better one crafted when makeable.
  local worn = armor[1]
  local best_armor, best = nil, worn.valid_for_read and armor_value(worn.name, incoming) or -1
  for _, a in ipairs(items_of_type("armor")) do
    local s = armor_value(a, incoming)
    if s > best and main.get_item_count(a) > 0 then best_armor, best = a, s end
  end
  if best_armor then
    local stack = main.find_item_stack(best_armor)
    if stack then
      -- (The equipment of the armor coming off goes into the new one's plan.)
      strip_grid(worn, main)
      if worn.valid_for_read then worn.swap_stack(stack) else worn.transfer_stack(stack) end
    end
  end
  local better_armor
  for _, a in ipairs(items_of_type("armor")) do
    if armor_value(a, incoming) > best and (not better_armor or armor_value(a, incoming) > armor_value(better_armor, incoming)) and can_craft(e, a) then better_armor = a end
  end
  if better_armor and make(better_armor, 1) > 0 then crafting[#crafting + 1] = better_armor end
  if not worn.valid_for_read and not better_armor then missing[#missing + 1] = "armor: " .. why_not(e, "light-armor") end

  -- Grids: the worn armor's, and the grid of a vehicle standing close.
  local notes = {}
  if worn.valid_for_read and worn.grid then
    local fitted, nofit, removed, plan = grid_fill(worn.grid, main)
    local why = grid_why(plan)
    grids[#grids + 1] = {of = worn.name, why = #why > 0 and why or nil, fitted = #fitted > 0 and fitted or nil, did_not_fit = #nofit > 0 and nofit or nil,
      taken_out = #removed > 0 and removed or nil, grid = grid_report(worn.grid, robots_in(main))}
    local gen = power_of(worn.grid.equipment)
    if gen <= 0 and #nofit > 0 then
      missing[#missing + 1] = "generator: no solar panel or reactor for the grid, so what draws power was left out"
    end
    notes[#notes + 1] = power_note(worn.grid, robots_in(main))
  end
  local vehicle_guns = {}
  for _, v in ipairs(e.surface.find_entities_filtered{position = e.position, radius = 12, force = e.force, type = {"car", "spider-vehicle"}}) do
    local filled = M.fill_vehicle(rec, v, enemies)
    if filled then vehicle_guns[#vehicle_guns + 1] = {vehicle = v.name .. " at " .. serpent.line(util.pos(v.position)), guns = filled.guns, note = filled.note} end
  end
  for _, v in ipairs(vehicles_with_grid(e)) do
    local fitted, nofit = grid_fill(v.grid, main, true)
    grids[#grids + 1] = {of = v.name .. " at " .. serpent.line(util.pos(v.position)), fitted = #fitted > 0 and fitted or nil,
      did_not_fit = #nofit > 0 and nofit or nil, grid = grid_report(v.grid, robots_in(main))}
    notes[#notes + 1] = power_note(v.grid, robots_in(main))
  end

  local now = M.equipment(rec)
  return {
    equipped = {weapons = weapons_text(e), armor = now and now.armor or nil},
    reasoning = reasoning(enemies, chosen, chosen_v or 0, alt, alt_v or 0, now and now.armor, kept_off,
      M.kit and M.kit.priority_line(e, enemies, why_there) or nil),
    grids = #grids > 0 and grids or nil,
    vehicles = #vehicle_guns > 0 and vehicle_guns or nil,
    crafting = #crafting > 0 and crafting or nil,
    missing = #missing > 0 and missing or nil,
    note = (#crafting > 0 and "Crafting started; call arm again when crafting_done arrives to equip it. " or "") ..
      table.concat(notes, "; "),
  }
end

---------------------------------------------------------------------------
-- Threats, attacks and the base_attacked event

return {BLAST_MARGIN = BLAST_MARGIN, armor_value = armor_value, choose_ammo = choose_ammo, keep_loaded = keep_loaded, own_near = own_near, unloaded_text = unloaded_text, weapons_text = weapons_text}
