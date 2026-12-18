-- Defense artillery: reach, shells, flares and manual fire.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.combat.threat")
local M = require("scripts.combat.defense_shared")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_arm = require("scripts.combat.defense_arm")
local ammo_count = defense_ammo.ammo_count
local ammo_inventory = defense_ammo.ammo_inventory
local best_ammo = defense_ammo.best_ammo
local proto_categories = defense_ammo.proto_categories
local BLAST_MARGIN = defense_arm.BLAST_MARGIN
local own_near = defense_arm.own_near

local function artillery_of(e)
  local out = e.surface.find_entities_filtered{force = e.force, type = {"artillery-turret", "artillery-wagon"}}
  table.sort(out, function(a, b) return a.unit_number < b.unit_number end)
  return out
end
M.artillery_of = artillery_of
local function ranges(entity)
  local proto = entity.prototype
  local ok, ap = pcall(function() return proto.attack_parameters end)
  local base = ok and ap and ap.range or proto.turret_range or 0
  local modifier = entity.force.artillery_range_modifier or 0
  local auto = base * (1 + modifier)
  return auto, auto * (proto.manual_range_modifier or 1)
end
M.ranges = ranges -- (the eval's setup places a nest between the two)
local function flare_name()
  local names = {}
  for name in pairs(prototypes.get_entity_filtered{{filter = "type", type = "artillery-flare"}}) do names[#names + 1] = name end
  table.sort(names)
  return names[1]
end
-- Artillery that reaches `target` and has no shells: a steps job takes shells from the pack and the chests the owner gave (jobs.allowed_chests)
-- and puts them into each of those turrets, then fires (on_defense_finished). nil when there is nothing to load or no shells to be had.
local SHELLS_EACH = 10
local function load_artillery(rec, list, target, args)
  local e = rec.entity
  local want = {}
  for _, a in ipairs(list) do
    local _, manual = ranges(a)
    if util.distance(a.position, target) <= manual and ammo_count(a) == 0 then want[#want + 1] = a end
  end
  if #want == 0 then return nil end
  local chests = jobs.allowed_chests(rec, nil, nil, true)
  local function total(name)
    local n = e.get_item_count(name)
    for _, c in ipairs(chests) do n = n + c.get_item_count(name) end
    return n
  end
  local item = best_ammo({get_item_count = total}, proto_categories(want[1].prototype))
  if not item then return nil, "no artillery shells in the pack or in the chests you gave me" end
  local steps, need = {}, math.min(#want * SHELLS_EACH, total(item))
  local from_pack = math.min(e.get_item_count(item), need)
  local left = need - from_pack
  for _, c in ipairs(chests) do
    local n = math.min(c.get_item_count(item), left)
    if n > 0 then
      steps[#steps + 1] = {action = "take", item = item, count = n, x = c.position.x, y = c.position.y, tag = "shells", group = #steps + 1}
      left = left - n
    end
  end
  local each = math.max(math.floor(need / #want), 1)
  local given = 0
  for _, a in ipairs(want) do
    if given + each <= need then
      steps[#steps + 1] = {action = "insert", item = item, count = each, x = a.position.x, y = a.position.y, tag = "shells", group = #steps + 1}
      given = given + each
    end
  end
  if #steps == 0 then return nil end
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "arty", describe = "loading " .. given .. " " .. item .. " into " .. #want .. " artillery turret(s)"})
  rec.job.then_fire = {x = target.x, y = target.y, count = args.count}
  return {loading = item, shells = given, into = #want}
end
function M.artillery(rec, args)
  local e = rec.entity
  local list = artillery_of(e)
  local mode = args.mode
  if mode ~= "auto" and mode ~= "manual" and mode ~= "fire" and mode ~= nil then util.fail("mode is auto, manual or fire") end
  local out = {artillery = #list}
  if #list == 0 then
    util.fail("There is no artillery on this surface (artillery turrets or wagons of your force). Place an artillery turret and load artillery shells (insert) first")
  end
  local shells, empty = 0, 0
  for _, a in ipairs(list) do
    local n = ammo_count(a)
    shells = shells + n
    if n == 0 then empty = empty + 1 end
  end
  out.shells = shells
  out.empty = empty > 0 and empty or nil
  local auto_range, manual_range = ranges(list[1])
  out.range = {auto = math.floor(auto_range), manual = math.floor(manual_range)}

  -- (manual with a target is both: switch, then fire there.)
  local fire_after = mode == "manual" and type(args.x) == "number" and type(args.y) == "number"
  if mode == "auto" or mode == "manual" then
    local changed = 0
    for _, a in ipairs(list) do
      local want = mode == "auto"
      if a.artillery_auto_targeting ~= want then a.artillery_auto_targeting = want; changed = changed + 1 end
    end
    out.mode = mode
    out.changed = changed
    out.note = mode == "auto" and "Artillery picks its own targets within the automatic range."
      or "Artillery only fires at targets I set (fire), within the longer manual range."
    if not fire_after then return out end
    mode = "fire"
  end

  if mode == "fire" then
    local x, y = args.x, args.y
    if type(x) ~= "number" or type(y) ~= "number" then util.fail("fire needs x and y: where the shells should land") end
    local target = {x = x, y = y}
    local flare = flare_name()
    if not flare then util.fail("This game has no artillery flare (the artillery targeting remote's target), so artillery can't be aimed by script") end
    -- Friendly fire: what the loaded guns would throw spreads as far as its prototype says (an unreadable one counts as 6 tiles) and
    -- a margin more; nothing of ours may stand inside, the engineer included.
    local widest = 0
    for _, a in ipairs(list) do
      local inv = ammo_inventory(a)
      for _, stack in ipairs(inv and inv.get_contents() or {}) do
        local info = threat.ammo(stack.name)
        widest = math.max(widest, next(info.damage) == nil and 6 or info.radius)
      end
    end
    local reach = widest + BLAST_MARGIN
    local own, own_d = own_near(e, target, reach)
    if util.distance(e.position, target) < reach and (not own_d or util.distance(e.position, target) < own_d) then
      own, own_d = nil, util.distance(e.position, target)
      util.fail("Not fired: " .. serpent.line(util.pos(target)) .. " is " .. math.floor(own_d) .. " tiles from the engineer itself and the shells' blast reaches " ..
        math.floor(widest) .. " tiles (plus " .. BLAST_MARGIN .. " margin)")
    end
    if own then
      util.fail("Not fired: " .. serpent.line(util.pos(target)) .. " is " .. math.floor(own_d) .. " tiles from your " .. own.name .. " at " ..
        serpent.line(util.pos(own.position)) .. " and the shells' blast reaches " .. math.floor(widest) .. " tiles (plus " .. BLAST_MARGIN ..
        " margin). Aim further from your own buildings")
    end
    local reaching, loaded_far = 0, nil
    for _, a in ipairs(list) do
      local _, manual = ranges(a)
      local d = util.distance(a.position, target)
      if d <= manual and ammo_count(a) > 0 then reaching = reaching + 1
      elseif ammo_count(a) > 0 then loaded_far = math.min(loaded_far or d, d) end
    end
    if reaching == 0 then
      -- (Shells first: from the pack, then the owner's chests; it fires when they are in.)
      local loading, why = load_artillery(rec, list, target, args)
      if loading then
        out.started = "loading the artillery first: " .. loading.shells .. " " .. loading.loading .. " into " .. loading.into .. " turret(s)"
        out.note = "It fires at " .. serpent.line(util.pos(target)) .. " once they are loaded; job_done says how many shells went in."
        return out
      end
      if why then util.fail("No loaded artillery reaches " .. serpent.line(util.pos(target)) .. ": " .. why) end
      util.fail("No loaded artillery reaches " .. serpent.line(util.pos(target)) .. " (manual range " .. math.floor(manual_range) .. " tiles" ..
        (loaded_far and (", the nearest loaded one is " .. math.floor(loaded_far) .. " away") or ", none has shells: insert artillery-shell into them") .. ")")
    end
    local count = math.floor(math.min(math.max(args.count or 1, 1), 10))
    local made = 0
    for _ = 1, count do
      local f = e.surface.create_entity{name = flare, position = target, force = e.force, movement = {0, 0}, height = 0,
        vertical_speed = 0, frame_speed = 1}
      if f then made = made + 1 end
    end
    local auto_guns = 0
    for _, a in ipairs(list) do if a.artillery_auto_targeting then auto_guns = auto_guns + 1 end end
    out.auto_targeting_guns = auto_guns
    out.mode_now = auto_guns == 0 and "manual" or (auto_guns == #list and "auto" or "mixed")
    out.fired_at = util.pos(target)
    out.flares = made
    out.in_range = reaching
    out.note = made > 0 and ("Targeting flare placed like the artillery remote does; the guns turn and fire if in range." ..
      (auto_guns > 0 and " The guns are still in automatic mode: call mode manual if you were asked to switch them." or ""))
      or "The game refused the flare."
    return out
  end

  -- No mode: the state.
  local auto, manual = 0, 0
  for _, a in ipairs(list) do if a.artillery_auto_targeting then auto = auto + 1 else manual = manual + 1 end end
  out.auto_targeting = auto
  out.manual_only = manual
  return out
end

---------------------------------------------------------------------------
-- The tool

return {artillery_of = artillery_of}
