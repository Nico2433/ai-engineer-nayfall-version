-- Defense `arm`: choosing the gun, ammo and armor held against the enemies at hand, and reporting it.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local barred = require("scripts.core.barred")
local util = require("scripts.core.util")
local words = require("scripts.words.init")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local enemies = require("scripts.core.enemies")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
local threat = require("scripts.knowledge.threat")
local marks = require("scripts.crew.marks")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.knowledge.arms")
local defense_ammo = require("scripts.combat.defense_ammo")
local crafts = require("scripts.crew.crafts")
local gear_swap = require("scripts.crew.gear_swap")
local worn_hand = require("scripts.crew.worn")
local wear = require("scripts.combat.wear")
local jobs = require("scripts.job.jobs")
local defense_expect = require("scripts.combat.defense_expect")
local route = require("scripts.crew.vehicle_route")
local defense_equipment = require("scripts.combat.defense_equipment")
local item_of = require("scripts.core.grid").item_of
local gunproto = require("scripts.core.gun_proto")
local proto = require("scripts.core.proto")
local how_near = require("scripts.knowledge.calm")
local gear = require("scripts.combat.gear")
local ammo_names = defense_ammo.ammo_names
local categories_of = defense_ammo.categories_of
local craft = defense_ammo.craft
local items_of_type = defense_ammo.items_of_type
local surplus_ok = defense_ammo.surplus_ok
local why_not = defense_ammo.why_not
local grid_fill = defense_equipment.grid_fill
local grid_report = defense_equipment.grid_report
local grid_why = defense_equipment.grid_why
local power_note = defense_equipment.power_note
local power_of = defense_equipment.power_of
local robots_in = defense_equipment.robots_in
local fleet = defense_equipment.fleet

-- (The blast guard and the ammo choice are knowledge/arms.lua's.)
local BLAST_MARGIN = arms.BLAST_MARGIN
-- The items that are equipment for a grid, hidden ones too, sorted (prototypes only: the same on every peer).
local equipment
local function equipment_items()
  if not equipment then
    equipment = {}
    for name, it in pairs(prototypes.item) do if it.place_as_equipment_result then equipment[#equipment + 1] = name end end
    table.sort(equipment)
  end
  return equipment
end
local own_near = arms.own_near
-- Damage per hit of an ammo item against the enemies (the same valuation the choice uses), for the runner-up of the one-line reason.
local function ammo_value(name, enemies) return arms.value(name, {enemies = enemies}) end
local function armor_value(name, incoming)
  if next(incoming) == nil then
    local score = 0
    for _, r in pairs(prototypes.item[name].resistances or {}) do score = score + (r.decrease or 0) + (r.percent or 0) * 100 end
    return score + (prototypes.item[name].equipment_grid and 1 or 0)
  end
  return threat.armor_saves(name, incoming) + (prototypes.item[name].equipment_grid and 0.001 or 0)
end
-- Whether `main` takes all that comes out of `grid`, pieces and what their burners hold: by item and quality, a stack for every stack
-- size of them past what its part-filled stacks still take. Asked before worn armor is changed or stripped: a piece lifted with no room
-- is lost, and an armor changed with pieces in it carries them off to a chest.
-- (No stack is spare for the armor coming off: it goes into the very stack the new one leaves, worn.exchange swaps them. A roboport
-- holds no robots to make room for: `take` brings out the piece alone.)
local function room_for_pieces(grid, main)
  local out = {}
  local function add(name, quality, n)
    local key = name .. "|" .. quality
    out[key] = out[key] or {name = name, quality = quality, count = 0}
    out[key].count = out[key].count + n
  end
  for _, q in ipairs(grid.equipment) do
    add(item_of(q), defense_equipment.quality_name(q.quality), 1)
    local ok, burner = pcall(function() return q.burner end)
    for _, held in ipairs(ok and burner and {burner.inventory, burner.burnt_result_inventory} or {}) do
      for _, st in ipairs(held.get_contents()) do add(st.name, defense_equipment.quality_name(st.quality), st.count) end
    end
  end
  local empty = main.count_empty_stacks()
  local free = empty
  for _, piece in pairs(out) do
    local size = prototypes.item[piece.name].stack_size
    local partly = math.max(main.get_insertable_count({name = piece.name, quality = piece.quality}) - empty * size, 0)
    free = free - math.ceil(math.max(piece.count - partly, 0) / size)
  end
  return free >= 0
end
-- The equipment of the armor coming off, into `main` (all of it, or nothing when there isn't room). Returns what came out
-- ({item, quality}), for grid_fill to know it was worn.
local function strip_grid(worn, main)
  if not (worn.valid_for_read and worn.grid and room_for_pieces(worn.grid, main)) then return end
  local pieces = {}
  for _, q in ipairs(worn.grid.equipment) do
    local got = defense_equipment.take_to(worn.grid, q, main)
    if got then pieces[#pieces + 1] = {item = got.name, quality = defense_equipment.quality_name(got.quality)} end
  end
  return pieces
end
local grid_cells, outclasses = arms.grid_cells, arms.outclasses
-- Whether the worn armor may be changed for `name` now. In the air, taking off the armor it hovers in kills the engineer - over water, a wall
-- or bare ground alike (tried) - unless what goes on flies too. Whoever changes worn armor asks here; care and the kit ask again once it landed.
function M.may_wear(e, name)
  return not e.is_flying or prototypes.item[name].provides_flight
end
-- Puts on armor held that outclasses what's worn (taken from a chest, handed over), its grid's equipment moving across. Returns its
-- name, else nil. engineer.care calls it while idle, `take` when it ends.
function M.wear_best(rec)
  -- (What it has taken off for a craft goes back or gives way to the new one: crew/gear_swap.lua.)
  if rec.swap then return nil end
  local e = rec.entity
  local armor, main = e.get_inventory(defines.inventory.character_armor), e.get_main_inventory()
  if not (armor and main) then return nil end
  local worn = armor[1]
  local best
  for i = 1, #main do
    local stack = main[i]
    if stack.valid_for_read and stack.is_armor and not barred.has(stack.name) and M.may_wear(e, stack.name) and (not worn.valid_for_read or outclasses(stack.name, worn.name))
      and (not best or outclasses(stack.name, best.name)) then best = stack end
  end
  if not best then return nil end
  local equipped = worn.valid_for_read and worn.grid and #worn.grid.equipment > 0
  if equipped and (grid_cells(best.name) == 0 or not room_for_pieces(worn.grid, main)) then return nil end
  local name = best.name
  local carried = {robots = equipped and fleet(worn.grid, main) or 0}
  carried.pieces = strip_grid(worn, main)
  worn_hand.exchange(main, worn, best)
  if equipped and worn.grid then grid_fill(worn.grid, main, nil, carried) end
  gui.note(rec.id, "Put on " .. name .. ".")
  return name
end
engineer.wear_best = M.wear_best
-- (engineer_care reads these through the facade: it can't require defense at runtime.)
engineer.armor_help = {items_of_type = items_of_type, armor_value = armor_value, plates_for_rounds = function(rec) return M.plates_for_rounds(rec) end}
-- Why a gun has no ammo loaded, said truthfully: ammo of its kind held in the pack (kept out of the gun next to own buildings when its blast
-- would reach them, loaded once away), or none at all.
local function unloaded_text(e, gun)
  local cats = categories_of(gunproto.attack(prototypes.item[gun]))
  local name, _, _, off = arms.pick{holder = e.get_main_inventory(), cats = cats, hand = true, enemies = {}, e = e, at = e.position}
  if off then
    return "no ammo loaded: " .. off.ammo .. " x" .. e.get_item_count(off.ammo) .. " held, kept out because your " .. off.hits ..
      " stands inside its blast; it is loaded once away from your buildings"
  end
  if name then return "no ammo loaded yet: " .. name .. " x" .. e.get_item_count(name) .. " held" end
  local out = barred.list()
  return out and ("no ammo held for it that I may use (without " .. table.concat(out, ", ") .. ")") or "no ammo held for it"
end
local function weapons_text(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  if not (guns and ammo) then return nil end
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
    local kinds = sorted.keys(ammo and threat.ammo(ammo).damage or {})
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
local FAR_TICKS = 60 * 60
-- The nearest enemies of the surface, looked for once a minute a force (the search costs milliseconds; what is near is read fresh).
-- Kept in `storage`: every player's game must answer the same.
local function far_enemies(e)
  storage.arm_far = storage.arm_far or {}
  local key = e.surface.index .. " " .. e.force.index
  local m = storage.arm_far[key]
  if not m or game.tick - m.tick >= FAR_TICKS then
    local near = enemies.nearest(e.surface, e.force, e.position, 800)
    m = {tick = game.tick, at = near and {x = near.position.x, y = near.position.y} or false}
    storage.arm_far[key] = m
  end
  return m.at and {x = m.at.x, y = m.at.y}
end
function M.arm_target(rec, args)
  local e = rec.entity
  args = args or {}
  if type(args.x) == "number" and type(args.y) == "number" then return {x = args.x, y = args.y}, "the point named" end
  for _, p in ipairs(marks.current(rec.id)) do
    if p.surface == e.surface.name then
      if enemies.any_near(e.surface, e.force, {x = p.x, y = p.y}, 60, ARM_ENEMY_TYPES) then return {x = p.x, y = p.y}, "the enemies at your ping" end
    end
  end
  local d = rec.defense
  if d and d.clear_target and game.tick - d.clear_target.tick < 20 * 3600 then
    return {x = d.clear_target.x, y = d.clear_target.y}, "the nest I was sent to"
  end
  if enemies.any_near(e.surface, e.force, e.position, threat.ARMING, ARM_ENEMY_TYPES) then return e.position, "the enemies near me" end
  local far = far_enemies(e)
  if far then return far, "the nearest enemies" end
  if d and d.last and game.tick - d.last.tick < defense_expect.RECALL_TICKS then return d.last.position, "where I was last attacked" end
  return e.position, "here"
end
-- Those it is armed against, for whoever asks combat/gear: a function that reads them once, and only when somebody weighs two kinds.
function M.foes(rec, args)
  local list
  return function()
    if not list then
      local e = rec.entity
      list = threat.enemies(e.surface, e.force, (M.arm_target(rec, args)), threat.ARMING)
    end
    return list
  end
end
-- (`args.unread`: the caller takes nothing back (the standing kit): everything is done as ever, and none of the report is worked out - with
-- hundreds of mods the recipes and technologies it reads cost tens of ms.)
function M.arm(rec, args)
  args = args or {}
  -- (args.surplus: the standing kit's own call: crafts only from spare materials, quietly. A call from the AI crafts what it can.)
  -- (The standing kit's own crafts are the kit's: an order short of what they hold gets it, crafts.give_way. With enemies about they
  -- are survival, as turret ammo is, and stay.)
  local by = args.surplus and not how_near.at(rec.entity, "gear") and "kit" or nil
  local function make(name, n)
    local coming = 0
    if args.surplus then
      -- (What is under way counts. The gun's own part comes before what a goal saves, too.)
      n = crafts.coming(rec, name) > 0 and 0 or surplus_ok(rec, name) and crafts.spare(rec, name, n) or crafts.gun_short(rec, name)
    else
      -- (What is on order for the body already counts, whoever asked for it: asked twice, a piece is made once. Said as being crafted.)
      coming = math.min(crafts.coming(rec, name), n)
      n = n - coming
    end
    if n <= 0 then return coming end
    return coming + craft(rec, name, n, args.quiet, by, true) -- (for itself: what it wears is used first)
  end
  local read = not args.unread
  local make_ammo = make -- (the kit's own pass takes no plates a goal is saving for its gun's magazines either; `make` is shadowed below)
  local e = rec.entity
  local main = e.get_main_inventory()
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local armor = e.get_inventory(defines.inventory.character_armor)
  local missing, crafting, grids = {}, {}, {}
  -- What it goes without and the pack doesn't make: an arming that is a job fetches the parts (combat/arm).
  local to_make = {}
  -- (`names`: any one of them will do, the best by `value` first.)
  local function lacks(names, n, value)
    local can = {}
    for _, name in ipairs(names) do
      -- (By hand: a recipe with a fluid is a machine's.)
      local r = handcraft.named(e, name)
      if r and handcraft.can(e, r) then can[#can + 1] = name end
    end
    if value then
      table.sort(can, function(a, b)
        local x, y = value(a), value(b)
        if x ~= y then return x > y end
        return a < b
      end)
    end
    if can[1] then to_make[#to_make + 1] = {names = can, n = n} return to_make[#to_make] end
  end
  local function lacks_rounds(cats)
    local rounds = {}
    for _, a in ipairs(arms.ammo_list()) do
      if cats[a.category] and not threat.hits_area(a.name) then rounds[#rounds + 1] = a.name end
    end
    return lacks(rounds, 10, function(a) return ammo_value(a, enemies) end)
  end
  local notes = {}
  -- What it wears goes into `name`, but may not come off: said, as the new one is made from plates.
  local function why_kept(name)
    local a = read and gear_swap.ask(rec, name, 1, true)
    if a and a.why then notes[#notes + 1] = name .. " is made from plates: " .. gear_swap.said(a) end
  end
  local at, why_there = M.arm_target(rec, args)
  local enemies = threat.enemies(e.surface, e.force, at, threat.ARMING)
  local incoming = threat.incoming(enemies)
  gear.note_priority(e, enemies)

  -- Gun: slot 1 (combat/wear). One plan for this arming, made before a gun moves.
  local held_gun, plan, note = wear.first(rec, e, enemies)
  local function planned() return plan end
  if note then notes[#notes + 1] = note end
  -- (What it would wear, asked once and before anything is ordered: the magazines ordered below may take the plates the rockets are
  -- made of, and a gun made for them would then be worn by nobody.)
  local wanted
  local function wants() wanted = wanted or wear.wanted(e, enemies) return wanted end
  local spare = wear.unworn(e)
  if spare then wants() end
  engineer.aim(rec, {slot = 1})
  -- A better gun that can be crafted now.
  -- (A gun already in any slot counts as had: the standing kit keeps three.)
  local function worth(g) return arms.gun_value(e.force, g, enemies) end
  local have = held_gun and worth(held_gun) or 0
  for i = 1, #guns do
    if guns[i].valid_for_read then have = math.max(have, worth(guns[i].name)) end
  end
  local better, best_worth = nil, have
  -- (Without what a craft took off, nothing is chosen for that slot: it is coming back or giving way.)
  local swapping = rec.swap
  if swapping and swapping.product and crafts.pending(rec, swapping.product) then crafting[#crafting + 1] = swapping.product end
  -- (Only one it would wear is made, and none it holds already: see wear.wanted.)
  local function would_wear(g)
    if not wear.fed(e, g) then return false end
    for _, w in ipairs(wants()) do if w.name == g then return true end end
    return false
  end
  handcraft.look(e, function()
    for _, g in ipairs(swapping and {} or arms.hand_guns()) do
      -- (Cheapest question first: unlocked, then what it is worth, then whether there is what it takes.)
      local v = handcraft.can(e, g) and worth(g)
      if v and v > best_worth and main.get_item_count(g) == 0 and gear_swap.can(rec, g) and would_wear(g) then better, best_worth = g, v end
    end
  end)
  if better then why_kept(better) end
  if better and make(better, 1) > 0 then crafting[#crafting + 1] = better end
  -- What would be better but for what it wears, and why that stays on (`craft` says the same).
  local function kept_on(names, beats)
    handcraft.look(e, function()
      for _, name in ipairs(read and not swapping and names or {}) do
        local a = handcraft.can(e, name) and beats(name) and gear_swap.ask(rec, name, 1)
        if a and a.why then missing[#missing + 1] = name .. ": " .. gear_swap.said(a) return end
      end
    end)
  end
  if not better then kept_on(arms.hand_guns(), function(g) return worth(g) > have end) end
  if read and not held_gun and not better then
    local want = arms.hand_guns()
    local try = prototypes.item["submachine-gun"] and "submachine-gun" or want[1]
    if try then
      missing[#missing + 1] = "gun: " .. why_not(e, try)
      -- (Its rounds only with it: fetched for a gun that can't be had, they were taken for nothing, and again on the second round.)
      local rounds = lacks({try}, 1) and lacks_rounds(categories_of(gunproto.attack(prototypes.item[try])))
      if rounds then rounds.with = try end
    end
  end

  -- Ammo for the gun in slot 1.
  local gun = guns[1].valid_for_read and guns[1].name or nil
  local chosen, chosen_v, alt, alt_v, kept_off
  if gun then
    local cats = categories_of(gunproto.attack(prototypes.item[gun]))
    -- (Area ammo already loaded comes out when its blast would reach own buildings around it; what is loaded stays unless another does
    -- 15% more, the rule every writer of a gun's slot shares: arms.pick.)
    local slot = ammo[1]
    wear.unload_bombs(rec)
    local name
    -- (What a fight holds in slot 1 is the fight's: nothing is loaded over it.)
    if not wear.held(rec, 1) then
      name, kept_off = wear.choose(e, 1, gun, planned, enemies)
      chosen, chosen_v = name, name and ammo_value(name, enemies)
    end
    -- (The runner-up, for the one-line reason.)
    for _, a in ipairs(read and ammo_names() or {}) do
      if cats[a.category] and a.name ~= name and main.get_item_count(a.name) > 0
          and (not name or threat.hits_area(a.name) == threat.hits_area(name)) then
        local av = ammo_value(a.name, enemies)
        if not alt_v or av > alt_v then alt, alt_v = a.name, av end
      end
    end
    if name then
      -- (The amount every writer of a gun's slot loads: the kit's.)
      wear.load(e, 1, name, M.kit.targets(rec).ammo)
    end
    -- (In the slot and in the pack: a slot holds only the kit's amount.)
    local have = slot.valid_for_read and slot.count + main.get_item_count(slot.name) or 0
    if have < 20 then
      -- (More of the kind it is loaded with; with the slot empty, without a blast if there is such.)
      local kind = slot.valid_for_read and threat.hits_area(slot.name) or false
      local make = arms.craftable(e, {cats = cats, hand = true, enemies = enemies, filter = function(n) return threat.hits_area(n) == kind end})
        or (not slot.valid_for_read and arms.craftable(e, {cats = cats, hand = true, enemies = enemies}) or nil)
      if make then
        -- (What the pack holds of it counts: with a few better rounds still loaded it isn't, and every pass made ten more, for ever.)
        if main.get_item_count(make) < 20 and make_ammo(make, 10) > 0 then crafting[#crafting + 1] = make .. " x10" end
      elseif read and have == 0 then
        local named = arms.makeable(e.force, {cats = cats, hand = true, enemies = enemies})
        if named and crafts.coming(rec, named) > 0 then
          missing[#missing + 1] = "ammo: " .. math.ceil(crafts.coming(rec, named)) .. " " .. named .. " being crafted, loaded once they are done"
        else
          -- (And what stands about of it that isn't its to take, or that lies too far off.)
          local left
          for _, a in ipairs(arms.ammo_list()) do
            if cats[a.category] then left = left or jobs.far_note(rec, a.name, 20, true) end
          end
          missing[#missing + 1] = "ammo: " .. (named and why_not(e, named) or "nothing this gun fires can be made") .. (left and (". " .. left) or "")
          lacks_rounds(cats)
        end
      end
    end
    if kept_off and not name then missing[#missing + 1] = "ammo: only " .. kept_off.ammo .. " held, and its blast would hit your " .. kept_off.hits end
  end

  -- The other slots, by the same plan; and the ammo of every slot.
  wear.others(rec, e, M.kit.targets(rec).ammo, enemies, plan, spare and wants or nil)

  -- Armor: the one taking the most off what the enemies deal (their damage types and amounts), a better one crafted when makeable.
  local worn = armor[1]
  local carried
  local best_armor, best = nil, worn.valid_for_read and not barred.has(worn.name) and armor_value(worn.name, incoming) or -1
  for _, a in ipairs(swapping and {} or items_of_type("armor")) do
    local s = armor_value(a, incoming)
    if s > best and main.get_item_count(a) > 0 and M.may_wear(e, a) then best_armor, best = a, s end
  end
  if best_armor then
    local stack = main.find_item_stack(best_armor)
    if stack and worn.valid_for_read and worn.grid and not room_for_pieces(worn.grid, main) then
      missing[#missing + 1] = "armor: " .. best_armor .. " stays in my pack: there is no room in it for what is in the " .. worn.name .. "'s grid"
    elseif stack then
      -- (The equipment of the armor coming off goes into the new one's plan, its roboport with the robots it had.)
      carried = {robots = worn.valid_for_read and worn.grid and fleet(worn.grid, main) or 0}
      carried.pieces = strip_grid(worn, main)
      worn_hand.exchange(main, worn, stack)
    end
  end
  local better_armor
  handcraft.look(e, function()
    for _, a in ipairs(swapping and {} or items_of_type("armor")) do
      if armor_value(a, incoming) > best and (not better_armor or armor_value(a, incoming) > armor_value(better_armor, incoming)) and gear_swap.can(rec, a) then better_armor = a end
    end
  end)
  if better_armor then why_kept(better_armor) end
  if better_armor and make(better_armor, 1) > 0 then crafting[#crafting + 1] = better_armor end
  if not better_armor then kept_on(items_of_type("armor"), function(x) return armor_value(x, incoming) > best end) end
  if read and not worn.valid_for_read and not better_armor then
    -- (The best armor against these enemies by value, whatever the game has: not a fixed name.)
    local top
    for _, a in ipairs(items_of_type("armor")) do
      if not top or armor_value(a, incoming) > armor_value(top, incoming) then top = a end
    end
    if top then
      missing[#missing + 1] = "armor: " .. why_not(e, top)
      lacks(items_of_type("armor"), 1, function(a) return armor_value(a, incoming) end)
    end
  end

  -- Grids: the worn armor's, and the grid of a vehicle standing close.
  if worn.valid_for_read and worn.grid and not swapping then
    local fitted, nofit, removed, plan = grid_fill(worn.grid, main, nil, carried)
    if read then
      local why = grid_why(plan)
      -- (`nofit` is what the plan left out, held or already fitted. Only what can be placed nowhere "doesn't fit"; the rest was left out
      -- by choice and says why.)
      local no_room, left_out = {}, {}
      -- (The smallest generator the grid has room for that can be crafted by hand, to name where one is missing.)
      local generator, small
      for _, item in ipairs(equipment_items()) do
        local eq = prototypes.item[item].place_as_equipment_result
        local cells = eq.shape.width * eq.shape.height
        if defense_equipment.KINDS[eq.type] == "power" and (not small or cells < small) and defense_equipment.has_room(worn.grid, eq) then
          for _, name in ipairs(proto.recipes_making(item)) do
            local recipe = e.force.recipes[name]
            if not recipe.hidden and handcraft.can(e, recipe) then generator, small = item, cells end
          end
        end
      end
      for _, name in ipairs(nofit) do
        local eq = prototypes.item[name].place_as_equipment_result
        if eq and not defense_equipment.has_room(worn.grid, eq) then no_room[#no_room + 1] = name
        else
          local reason = eq and defense_equipment.KINDS[eq.type] == "roboport" and robots_in(main) == 0 and fleet(worn.grid, main) == 0
            and {code = "grid_roboport_idle"}
            or (M.why_unfitted and eq and M.why_unfitted(worn.grid, name, generator)) or {code = "grid_left_out"}
          left_out[#left_out + 1] = name .. ": " .. words.say(reason)
        end
      end
      grids[#grids + 1] = {of = worn.name, why = #why > 0 and why or nil, fitted = #fitted > 0 and fitted or nil, did_not_fit = #no_room > 0 and no_room or nil,
        left_out_by_the_plan = #left_out > 0 and left_out or nil, taken_out = #removed > 0 and removed or nil, grid = grid_report(worn.grid, robots_in(main))}
      -- Grid equipment worth crafting by hand: what the grid plan, given one, would fit and gain by (defense_equipment.offers), the
      -- best of each kind.
      local recipe_of, candidates = {}, {}
      -- (Only the recipes that make an equipment item, from the prototypes' index: not every recipe of the force.)
      for _, item in ipairs(equipment_items()) do
        local eq = prototypes.item[item].place_as_equipment_result
        if defense_equipment.KINDS[eq.type] and main.get_item_count(item) == 0 then
          for _, name in ipairs(proto.recipes_making(item)) do
            local recipe = e.force.recipes[name]
            if not recipe.hidden and handcraft.can(e, recipe) and (not recipe_of[item] or name < recipe_of[item]) then recipe_of[item] = name end
          end
          if recipe_of[item] then candidates[#candidates + 1] = item end
        end
      end
      local best = {}
      for _, o in ipairs(defense_equipment.offers(worn.grid, main, candidates)) do
        if not best[o.kind] or o.gain > best[o.kind].gain then best[o.kind] = o end
      end
      local shown = {}
      for _, kind in ipairs(sorted.keys(best)) do
        local o = best[kind]
        local r = recipe_of[o.item]
        shown[#shown + 1] = o.item .. " (" .. (r ~= o.item and ("craft " .. r .. ", ") or "") .. o.brings .. ")"
      end
      if #shown > 0 then
        notes[#notes + 1] = "worth crafting for the armor's grid: " .. table.concat(shown, ", ") .. "; craft one to have it fitted"
      end
      local gen = power_of(worn.grid.equipment)
      if gen <= 0 and #nofit > 0 then
        missing[#missing + 1] = "generator: no solar panel or reactor for the grid, so what draws power was left out"
      end
      notes[#notes + 1] = power_note(worn.grid, robots_in(main))
    end
  end
  local vehicle_guns, others = {}, 0
  local v, busy
  if M.arm_vehicle then v, others, busy = M.arm_vehicle(rec, args.vehicle, args.chosen) end
  notes[#notes + 1] = busy
  if v and util.distance(v.position, e.position) <= defense_equipment.REACH then
    local filled = M.fill_vehicle(rec, v, enemies)
    local fuel = M.vehicle_fuel and M.vehicle_fuel(e, v)
    if filled or fuel then
      vehicle_guns[#vehicle_guns + 1] = {vehicle = route.name(v) .. " at " .. serpent.line(util.pos(v.position)), guns = filled and filled.guns or nil,
        note = filled and filled.note or nil, fuel = fuel}
    end
    if v.grid then
      local fitted, nofit = grid_fill(v.grid, main, true)
      -- (Its grid is reported only when something went in or the vehicle was asked for.)
      if read and (#fitted > 0 or args.vehicle) then
        local why = {}
        for _, name in ipairs(nofit) do if M.why_unfitted then why[#why + 1] = name .. ": " .. M.why_unfitted(v.grid, name) end end
        grids[#grids + 1] = {of = route.name(v) .. " at " .. serpent.line(util.pos(v.position)), fitted = #fitted > 0 and fitted or nil,
          did_not_fit = #nofit > 0 and nofit or nil, why_not_fitted = #why > 0 and why or nil,
          grid = grid_report(v.grid, robots_in(main))}
        notes[#notes + 1] = power_note(v.grid, robots_in(main))
      end
    end
  end
  if not read then return {} end

  -- Area guns held in the pack with ammo whose blast is too big to fire near anything of ours (or at all in a short fight): kept for a long
  -- shot, and said when they would be used.
  local long_shot = {}
  for _, g in ipairs(arms.hand_guns()) do
    if main.get_item_count(g) > 0 then
      local cats = categories_of(gunproto.attack(prototypes.item[g]))
      for _, st in ipairs(main.get_contents()) do
        local item = prototypes.item[st.name]
        local okc, cat = pcall(function() return item.type == "ammo" and item.ammo_category and item.ammo_category.name end)
        local radius = okc and cat and cats[cat] and threat.blast(st.name) or 0
        if radius > 0 then
          long_shot[#long_shot + 1] = g .. " with " .. st.name .. " x" .. st.count .. ": blast " .. math.floor(radius) .. " tiles, so it stays in the pack; I fire it only " ..
            "from a spot with nothing of mine within " .. math.floor(radius + BLAST_MARGIN) .. " tiles of the target and my own place (a long shot)"
        end
      end
    end
  end
  if M.kit then
    local want = M.kit.targets(rec).turrets
    local turret = arms.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) end, e)
    local have = turret and e.get_item_count(turret) or 0
    if turret and have <= want then
      notes[#notes + 1] = "turrets held: " .. have .. " (the standing kit keeps " .. want .. " at this research; craft more for a bigger set)"
    end
  end
  local now = M.equipment(rec)
  if worn.valid_for_read and worn.grid and #worn.grid.equipment == 0 then
    notes[#notes + 1] = "the armor's grid is empty: no equipment for it is in my pack"
  end
  return {
    long_shot = #long_shot > 0 and long_shot or nil,
    equipped = {weapons = weapons_text(e), armor = now and now.armor or nil},
    reasoning = reasoning(enemies, chosen, chosen_v or 0, alt, alt_v or 0, now and now.armor, kept_off,
      gear.priority_line(e, why_there)),
    grids = #grids > 0 and grids or nil,
    vehicles = #vehicle_guns > 0 and vehicle_guns or nil,
    other_vehicles = others > 0 and (others .. " more vehicle(s) stand about, not armed; to arm one, get in it, ping it or call defense arm with vehicle=<name>") or nil,
    crafting = #crafting > 0 and crafting or nil,
    to_make = #to_make > 0 and to_make or nil,
    missing = #missing > 0 and missing or nil,
    note = (#crafting > 0 and "Crafting started; call defense arm again when crafting_done arrives to equip it. " or "") ..
      table.concat(notes, "; "),
  }
end

---------------------------------------------------------------------------
-- Threats, attacks and the base_attacked event

return {BLAST_MARGIN = BLAST_MARGIN, armor_value = armor_value, own_near = own_near, unloaded_text = unloaded_text, weapons_text = weapons_text}
