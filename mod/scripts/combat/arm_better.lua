-- What beats what is worn or held, told in the `arm` result: nothing is taken or made here. Found in the force's containers and
-- machines on this surface (hand-filled ones too: telling takes nothing), or craftable with what they hold.
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local handcraft = require("scripts.core.handcraft")
local gunproto = require("scripts.core.gun_proto")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")
local jobs_chests = require("scripts.job.jobs_chests")
local base_supply = require("scripts.job.base_supply")
local index = require("scripts.knowledge.index")
local gear = require("scripts.crew.gear_swap")
local gather = require("scripts.job.craft_gather")
local sorted = require("scripts.core.sorted")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_arm = require("scripts.combat.defense_arm")
local defense_equipment = require("scripts.combat.defense_equipment")
local M = require("scripts.combat.defense_shared")

local STORES = {"container", "logistic-container", "assembling-machine", "furnace"}

-- What the force's containers hold at normal quality (all that a plain `take` or a craft moves), one read of each, as they are now (a
-- chest just filled is what is asked about, so not the index's kept reading): {[item] = {total = in all, n = in the nearest holding it, entity}}.
local function stored(rec, e)
  local res = base_supply.reservations(e.surface)
  local out, near = {}, {}
  for _, x in ipairs(index.every(e.surface, e.force, STORES)) do
    local chest = containers.is_chest(x.type)
    -- (What may be named to the owner as a place to take from.)
    -- (Nor what lies in a chest that asks the robots for it, or what they are already coming to take.)
    local inv = not containers.asks(x) and jobs_chests.may_name(rec, x, res) and (chest and x.get_inventory(defines.inventory.chest) or not chest and x.get_output_inventory())
    if inv and not inv.is_empty() then
      local d
      for _, s in ipairs(inv.get_contents()) do
        if s.quality ~= "normal" then goto other end
        local n = s.count - containers.promised(x, s.name)
        if n <= 0 then goto other end
        d = d or util.distance(x.position, e.position)
        local t = out[s.name]
        if not t then t = {total = 0} out[s.name] = t end
        t.total = t.total + n
        if t.entity == x then t.n = t.n + n
        elseif not t.entity or d < near[s.name] then t.entity, t.n, near[s.name] = x, n, d end
        ::other::
      end
    end
  end
  return out
end

local function place(x)
  local p = util.pos(x.position)
  return x.name .. " at (" .. p.x .. ", " .. p.y .. ")"
end

-- The list, best first in each kind (armor, gun, its ammo, a grid piece), one of each at most; nil when nothing beats what it has.
local function better(rec, args)
  local e = rec.entity
  local main = e.get_main_inventory()
  local guns = e.get_inventory(defines.inventory.character_guns)
  local worn = e.get_inventory(defines.inventory.character_armor)[1]
  local base = stored(rec, e)
  local look = {}
  -- What to do for what stands in `x`: take it, or why that isn't its to do and the cure (base_supply.left_alone).
  local function get(x) return base_supply.left_alone(rec, x, look) or "take it from there" end
  -- What must be taken by hand: how many, and the nearest place holding it with what that place holds.
  local function there(item, n)
    local from = base[item]
    return n .. " " .. item .. " (" .. from.n .. " in the " .. place(from.entity) .. ": " .. get(from.entity) .. ")"
  end
  -- How to get `name`: from where it stands, else crafted; nil when neither.
  local function how(name)
    local t = base[name]
    if t then
      return name .. " x" .. t.n .. " in the " .. place(t.entity) .. ": " .. get(t.entity) .. ", then defense arm"
    end
    return gear.lending(rec, name, 1, true, function(lent)
      local plan = handcraft.expand(e, {{name, 1}}, {stock = function(item) return base[item] and base[item].total or 0 end})
      if next(plan.raw) or #plan.crafts == 0 then
        -- (Made out of what it wears, which may not come off: the same answer `craft` gives.)
        local kept = gear.ask(rec, name, 1, true)
        return kept and kept.why and (name .. ": " .. gear.said(kept)) or nil
      end
      local recipe = e.force.recipes[plan.crafts[#plan.crafts][1]]
      local craft = "craft recipe=" .. recipe.name .. (next(lent) and " worn=true" or "")
      -- (What `craft` would fetch, asked of who fetches it.)
      local steps, short, scanning = gather.plan(rec, recipe, 1, true, select(2, util.asking(rec)) == "owner", nil, true)
      if short and next(scanning) then return name .. ": " .. craft .. ", which looks the base through for what it lacks" end
      if short then
        -- (What it can't fetch: named where it stands; none of it standing anywhere, it isn't to be had.)
        local takes = {}
        for _, item in ipairs(sorted.keys(short)) do
          if base[item] then takes[#takes + 1] = there(item, short[item]) end
        end
        return #takes > 0 and (name .. ": it takes " .. table.concat(takes, ", ") .. ", then " .. craft) or nil
      end
      if not steps then return name .. ": craft it (" .. craft .. "), you have what it takes" end
      local totals, list = {}, {}
      for _, s in ipairs(steps) do
        if s.action == "take" then totals[s.item] = (totals[s.item] or 0) + s.count end
      end
      for _, item in ipairs(sorted.keys(totals)) do list[#list + 1] = totals[item] .. " " .. item end
      return name .. ": " .. craft .. ", it fetches the rest" .. (#list > 0 and (" (" .. table.concat(list, ", ") .. ")") or "")
    end)
  end
  local out = {}
  -- The best of `names` above `than` by `score` that stands somewhere, else the best that can be crafted.
  local function best(names, score, than, also)
    local list = {}
    for _, name in ipairs(names) do
      local v = score(name)
      if v > than then list[#list + 1] = {name = name, v = v} end
    end
    table.sort(list, function(a, b) if a.v ~= b.v then return a.v > b.v end return a.name < b.name end)
    for _, there in ipairs({true, false}) do
      for _, c in ipairs(list) do
        local text = (base[c.name] ~= nil) == there and (not also or also(c.name)) and how(c.name)
        if text then out[#out + 1] = text return end
      end
    end
  end

  local enemies = threat.enemies(e.surface, e.force, M.arm_target(rec, args), threat.ARMING)
  local incoming = threat.incoming(enemies)
  local function armor_score(name) return defense_arm.armor_value(name, incoming) end
  local armor = worn.valid_for_read and armor_score(worn.name) or -1
  -- (What is off it for a craft is still its own: nothing below it, or below what it is being made into, is better.)
  for _, name in pairs(rec.swap and {rec.swap.armor, rec.swap.armor and rec.swap.product} or {}) do
    if prototypes.item[name] and prototypes.item[name].type == "armor" then armor = math.max(armor, armor_score(name)) end
  end
  local armors = defense_ammo.items_of_type("armor")
  for _, name in ipairs(armors) do
    if main.get_item_count(name) > 0 then armor = math.max(armor, armor_score(name)) end
  end
  best(armors, armor_score, armor)

  local function worth(name) return arms.gun_value(e.force, name, enemies) end
  local rank = 0
  for i = 1, #guns do if guns[i].valid_for_read then rank = math.max(rank, worth(guns[i].name)) end end
  for _, g in ipairs(arms.hand_guns()) do if main.get_item_count(g) > 0 then rank = math.max(rank, worth(g)) end end
  -- (A gun is named only with something to feed it, held or to be had.)
  local function fed(g)
    local cats = arms.categories(gunproto.attack(prototypes.item[g]))
    for _, a in ipairs(arms.ammo_list()) do
      if cats[a.category] and (e.get_item_count(a.name) > 0 or base[a.name] or handcraft.can(e, a.name)) then return true end
    end
    return false
  end
  best(arms.hand_guns(), worth, rank, fed)

  if guns[1].valid_for_read then
    local cats = arms.categories(gunproto.attack(guns[1].prototype))
    local names, held = {}, 0
    for _, a in ipairs(arms.ammo_list()) do
      if cats[a.category] and threat.blast(a.name) == 0 then
        names[#names + 1] = a.name
        if e.get_item_count(a.name) > 0 then held = math.max(held, arms.rank(a.name)) end
      end
    end
    best(names, arms.rank, held)
  end

  -- A piece the worn grid would gain by that stands somewhere (the craftable ones are in the note already).
  local grid = worn.valid_for_read and worn.grid
  if grid then
    local names = {}
    for name in pairs(base) do
      local eq = prototypes.item[name].place_as_equipment_result
      if eq and defense_equipment.KINDS[eq.type] and main.get_item_count(name) == 0 then names[#names + 1] = name end
    end
    table.sort(names)
    local offered, list = {}, {}
    for _, o in ipairs(defense_equipment.offers(grid, main, names)) do offered[o.item], list[#list + 1] = o, o.item end
    local n = #out
    best(list, function(name) return offered[name].kind == "power" and 2 or 1 end, 0)
    if #out > n then
      -- (With what it brings, after the piece's name.)
      for name, o in pairs(offered) do
        if out[#out]:sub(1, #name + 1) == name .. " " or out[#out]:sub(1, #name + 1) == name .. ":" then out[#out] = out[#out] .. " [" .. o.brings .. "]" break end
      end
    end
  end
  return #out > 0 and out or nil
end
-- (It only looks, so one set of answers for the whole search: every candidate asks of the same recipes.)
function M.better(rec, args) return handcraft.look(rec.entity, better, rec, args) end
