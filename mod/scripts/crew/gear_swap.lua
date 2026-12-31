-- Gear it wears that a craft takes (its armor, a gun in its slot, a piece of the armor's grid): the one place that takes it off
-- for the crafting and puts the new one on, or the old one back. The crafting queue calls it (crew/crafts.lua), and whoever
-- says what can be made asks it: `arm`, its "better" list and `craft`. What it has taken off is in `rec.swap`.
local words = require("scripts.words.init")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local how_near = require("scripts.knowledge.calm")
local grids = require("scripts.core.grid")
local arms = require("scripts.knowledge.arms")
local gui = require("scripts.ui.gui")
local worn_hand = require("scripts.crew.worn")

local M = {}

-- What it wears, {[item] = {n, kind}}, and what of that hand-crafting can't take, {[item] = quality} (the game's hand-crafting
-- takes normal quality only).
local function worn(e)
  local out, other = {}, {}
  local function add(name, quality, kind)
    if quality ~= "normal" then other[name] = quality return end
    local w = out[name] or {n = 0, kind = kind}
    w.n = w.n + 1
    out[name] = w
  end
  local armor = e.get_inventory(defines.inventory.character_armor)
  local a = armor and armor[1]
  if a and a.valid_for_read then
    add(a.name, a.quality.name, "armor")
    for _, q in ipairs(a.grid and a.grid.equipment or {}) do add(grids.item_of(q), grids.quality_name(q.quality), "grid") end
  end
  local guns = e.get_inventory(defines.inventory.character_guns)
  for i = 1, guns and #guns or 0 do
    if guns[i].valid_for_read then add(guns[i].name, guns[i].quality.name, "gun") end
  end
  return out, other
end

-- Whether items `a` and `b` are worn alike: two armors, two guns, or two pieces of one kind of equipment.
local function alike(a, b)
  local x, y = prototypes.item[a], prototypes.item[b]
  if not (x and y) then return false end
  local p, q = x.place_as_equipment_result, y.place_as_equipment_result
  if p or q then return p ~= nil and q ~= nil and p.type == q.type end
  return x.type == y.type
end

-- Whether `product` is better for it than `name`, which it wears: read off the prototypes. An armor that is as good in every
-- resistance and in grid cells; a gun that does more; a grid piece of the same kind made out of this one (a later mark).
local function better(e, product, name, kind)
  local p = product and prototypes.item[product]
  if not p then return false end
  if kind == "armor" then return p.type == "armor" and arms.outclasses(product, name) end
  if kind == "gun" then return p.type == "gun" and arms.gun_value(e.force, product) > arms.gun_value(e.force, name) end
  return alike(product, name)
end

-- Why it can't do without what it wears just now, or nil.
function M.bad_moment(rec)
  local e = rec.entity
  if e.is_flying then return {code = "in_the_air"} end
  if how_near.at(e, "gear") then return {code = "enemies_about"} end
end

-- Whether the pack has room for what comes off: the armor, its grid's pieces, and the slots they gave.
local function room(e, takes, on)
  local needs = 0
  for name, n in pairs(takes) do
    if on[name].kind == "armor" then
      local a = e.get_inventory(defines.inventory.character_armor)[1]
      local grid = a.grid
      needs = needs + 1 + prototypes.item[name].get_inventory_size_bonus(a.quality) + (grid and grid.inventory_bonus + #grid.equipment or 0)
    else
      needs = needs + n
    end
  end
  return e.get_main_inventory().count_empty_stacks() >= needs
end

-- The recipes of `want` crafts of `r` walked down with the pack first, then what it wears: the walk, what it wears, and what of
-- that is of a quality hand-crafting can't take. Nil: it wears nothing.
local function walk(e, r, want)
  local on, other = worn(e)
  if not next(on) and not next(other) then return nil end
  local main = e.get_main_inventory()
  local avail, list = {}, {}
  for name in pairs(on) do avail[name] = main.get_item_count(name) end
  for name in pairs(other) do avail[name] = main.get_item_count(name) end
  for _, i in ipairs(r.ingredients) do
    if i.type == "item" then list[#list + 1] = {i.name, i.amount * want} end
  end
  return handcraft.expand(e, list, {avail = avail, stock = function(item) return on[item] and on[item].n or 0 end}), on, other
end

-- Why `takes` doesn't come off it for `product` (or `recipe`), or nil.
local function refusal(rec, takes, on, product, recipe, say)
  if say == false then return {code = "kept_on"} end
  if say ~= true then
    for _, name in ipairs(sorted.keys(takes)) do
      if not better(rec.entity, product, name, on[name].kind) then return {code = "not_better", product = product or recipe} end
    end
  end
  return M.bad_moment(rec) or (not room(rec.entity, takes, on) and {code = "no_room_off"}) or nil
end

-- What `want` crafts of `recipe` would take off it: nil when it takes nothing it wears, else {n = how many can then be made,
-- takes = {[item] = n}, product, why = why not (nil: it may)}. `say` (`craft`'s `worn`): true: what it wears is used wherever
-- one would be made or spent, the pack's plates or not; false: never; nil: only where the pack holds too little and the product
-- is better for it.
function M.ask(rec, recipe, want, say)
  local e = rec.entity
  local r = handcraft.named(e, recipe)
  if not (r and handcraft.can(e, r)) or (say ~= true and handcraft.count(e, r) >= want) then return nil end
  local plan, on, other = walk(e, r, want)
  if not plan then return nil end
  local product = handcraft.product(r.prototype)
  if next(plan.raw) then
    if want > 1 then return M.ask(rec, recipe, 1, say) end
    for _, name in ipairs(sorted.keys(other)) do
      if plan.raw[name] then
        return {n = 0, takes = {[name] = 1}, product = product,
          why = {code = "craft_needs_normal", quality = other[name]}}
      end
    end
    return nil
  end
  local takes = plan.used
  if not next(takes) then return nil end
  local why = refusal(rec, takes, on, product, recipe, say)
  local mid = {} -- (what is made on the way, in the order it is made)
  for _, c in ipairs(plan.crafts) do
    local made = handcraft.product(prototypes.recipe[c[1]])
    if made ~= product then mid[#mid + 1] = made end
  end
  return {n = why and 0 or want, takes = takes, product = product, why = why, mid = mid}
end

local function named(takes)
  local out = {}
  for _, name in ipairs(sorted.keys(takes)) do out[#out + 1] = (takes[name] > 1 and (takes[name] .. " ") or "") .. name end
  return table.concat(out, " and ")
end

-- "it takes the light-armor you wear", and with `a.why` why it isn't used.
function M.said(a) return "it takes the " .. named(a.takes) .. " you wear" .. (a.why and (": " .. words.say(a.why)) or "") end

-- Calls fn(lent) for the planning of what to fetch for `want` crafts of `recipe`: `lent` is what it wears that they use, though
-- parts are still missing, and is counted as held meanwhile. Only where that was asked for (`say` true) and it may come off.
function M.lending(rec, recipe, want, say, fn)
  local e = rec.entity
  local lent = {}
  local r = say == true and handcraft.named(e, recipe)
  if r and handcraft.can(e, r) then
    local plan, on = walk(e, r, want)
    if plan and next(plan.used) and not refusal(rec, plan.used, on, handcraft.product(r.prototype), recipe, say) then lent = plan.used end
  end
  return handcraft.lend(e, lent, fn, lent)
end

-- Whether one craft of `recipe` can be had now, what it wears counted when it may be.
function M.can(rec, recipe)
  if handcraft.count(rec.entity, recipe) > 0 then return true end
  local a = M.ask(rec, recipe, 1)
  return a ~= nil and not a.why
end

-- Takes off what `order` needs of what it wears, into the pack, as it is handed to the game (crew/crafts.lua).
function M.take(rec, order)
  local a = M.ask(rec, order.recipe, order.count, order.worn)
  if not a or a.why then return end
  local e = rec.entity
  local main = e.get_main_inventory()
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local guns = e.get_inventory(defines.inventory.character_guns)
  local on = worn(e)
  local swap = {takes = a.takes, product = a.product, mid = a.mid, had = a.product and e.get_item_count(a.product) or 0, pieces = {}, guns = {}}
  rec.swap = swap
  local function lift(q)
    local piece = {name = q.name, item = grids.item_of(q), quality = grids.quality_name(q.quality), position = {x = q.position.x, y = q.position.y}}
    if grids.take_to(armor.grid, q, main) then swap.pieces[#swap.pieces + 1] = piece end
  end
  local off_armor = false
  for name in pairs(a.takes) do off_armor = off_armor or on[name].kind == "armor" end
  for _, name in ipairs(sorted.keys(a.takes)) do
    local kind, n = on[name].kind, a.takes[name]
    if kind == "gun" then
      for i = 1, #guns do
        if n > 0 and guns[i].valid_for_read and guns[i].name == name then
          local free = main.find_empty_stack()
          if free and worn_hand.exchange(main, free, guns[i]) then
            swap.guns[#swap.guns + 1] = {slot = i, name = name}
            n = n - 1
          end
        end
      end
    elseif kind == "grid" and not off_armor then
      local found = {}
      for _, q in ipairs(armor.grid.equipment) do if grids.item_of(q) == name then found[#found + 1] = q end end
      for i = 1, math.min(n, #found) do lift(found[i]) end
    end
  end
  if off_armor then
    swap.armor = armor.name
    if armor.grid then
      local all = {}
      for _, q in ipairs(armor.grid.equipment) do all[#all + 1] = q end
      for _, q in ipairs(all) do lift(q) end
    end
    local free = main.find_empty_stack()
    if free then worn_hand.exchange(main, free, armor) end
  end
end

-- The pieces it lifted out of the grid, {[item] = n}: they go back, so they aren't spare gear.
function M.lifted(rec)
  local out = {}
  for _, p in ipairs(rec.swap and rec.swap.pieces or {}) do out[p.item] = (out[p.item] or 0) + 1 end
  return out
end

-- `name` while the pack has one, else the furthest along of what was made of it on the way to the product (a craft cut
-- short left it turned into that). nil: neither, or the game has no such item any more.
local function at_hand(main, swap, name)
  if prototypes.item[name] and main.get_item_count(name) > 0 then return name end
  for i = #(swap.mid or {}), 1, -1 do
    local made = swap.mid[i]
    if alike(made, name) and main.get_item_count(made) > 0 then return made end
  end
end

-- The order it was taken off for is out of the game's queue, made or not: the new one goes on where it was made, else the old
-- one goes back, and the grid's pieces to their places.
function M.finish(rec)
  local swap = rec.swap
  if not swap then return end
  rec.swap = nil
  local e = rec.entity
  if not (e and e.valid) then return end
  local main = e.get_main_inventory()
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local guns = e.get_inventory(defines.inventory.character_guns)
  -- (A mod can have gone since it was taken off, with the thing it was for.)
  local product = swap.product
  local proto = product and prototypes.item[product] or nil
  if proto and e.get_item_count(product) <= swap.had then proto = nil end
  if swap.armor then
    local name = (proto and proto.type == "armor") and product or swap.armor
    if not (armor.valid_for_read and armor.name == name) then
      local found = at_hand(main, swap, name)
      local stack = found and main.find_item_stack(found)
      if stack then worn_hand.exchange(main, armor, stack) end
    end
    if armor.valid_for_read then
      gui.note(rec.id, armor.name == swap.armor and ("Put the " .. armor.name .. " back on.") or ("Put on " .. armor.name .. "."))
    end
  end
  for _, g in ipairs(swap.guns) do
    local name = (proto and proto.type == "gun") and product or g.name
    if not (guns[g.slot].valid_for_read and guns[g.slot].name == name) then
      local found = at_hand(main, swap, name)
      local stack = found and main.find_item_stack(found)
      if stack then worn_hand.exchange(main, guns[g.slot], stack) end
    end
  end
  local grid = armor.valid_for_read and armor.grid
  if not grid then return end
  -- (A later mark made out of a piece goes where that was.)
  local piece = proto and proto.place_as_equipment_result
  local used, at = {}, nil
  for name, n in pairs(piece and swap.takes or {}) do used[name] = n end
  local function put(item, eq, quality, position)
    return grids.put_from(grid, main, item, eq, quality, position) or grids.put_from(grid, main, item, eq, quality)
  end
  for _, p in ipairs(swap.pieces) do
    if (used[p.item] or 0) > 0 then
      used[p.item], at = used[p.item] - 1, at or p.position
    else
      local found = at_hand(main, swap, p.item)
      if found == p.item then put(p.item, p.name, p.quality, p.position)
      elseif found then put(found, prototypes.item[found].place_as_equipment_result.name, "normal", p.position) end
    end
  end
  if piece then put(product, piece.name, "normal", at) end
  grids.refuel(grid, main)
end

return M
