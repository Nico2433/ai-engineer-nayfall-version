-- World text: the brief (static facts, in the system prompt), the status (dynamic facts) and the summary, worded and capped.
local sources = require("scripts.knowledge.sources")
local imports = require("scripts.knowledge.imports")
local F = require("scripts.knowledge.world_facts")
local PLANTING_CHARS, NONE, KINDS, VANILLA, get, cap, plain, protos, ticks_text =
  F.PLANTING_CHARS, F.NONE, F.KINDS, F.VANILLA, F.get, F.cap, F.plain, F.protos, F.ticks_text
local M = {}
local W -- (the world facade: BRIEF_MAX, STATUS_MAX, brief and status are read through it when called)
function M.init(facade) W = facade end

-- Joins `parts` with spaces, skipping any that would take the text past `max` (deterministic: the same
-- parts give the same text).
local function fit(parts, max)
  local out, len = {}, 0
  for _, p in ipairs(parts) do
    if p and p ~= "" then
      local add = #p + (#out > 0 and 1 or 0)
      if len + add <= max then out[#out + 1] = p; len = len + add end
    end
  end
  return table.concat(out, " ")
end

-- "a", "a and b", "a, b and c".
local function and_list(names)
  if #names <= 1 then return names[1] or "" end
  return table.concat(names, ", ", 1, #names - 1) .. " and " .. names[#names]
end

-- What a group of entities is called: the word all their names share ("iron-stromatolite" and
-- "copper-stromatolite": stromatolites), else their names.
local function group_noun(names)
  local first = {}
  for w in names[1]:gmatch("[^-]+") do first[#first + 1] = w end
  for i = #first, 1, -1 do
    local w, all = first[i], true
    for _, n in ipairs(names) do
      local found = false
      for x in n:gmatch("[^-]+") do if x == w then found = true; break end end
      if not found then all = false; break end
    end
    if all and #w > 2 then return w .. "s" end
  end
  return and_list(cap(names, 3)) .. (#names > 3 and (" and " .. (#names - 3) .. " more") or "")
end

-- How patches are listed: ores (items named "-ore") first, by their resource's autoplace control order
-- (its own control, else the one named after it: vanilla iron, then copper), then the rest by name.
local function control_order(name, gives)
  local ore = false
  for _, g in ipairs(gives) do if g:match("%-ore$") then ore = true end end
  if not ore then return "~" end
  local spec = get(prototypes.entity[name], "autoplace_specification")
  local c = prototypes.autoplace_control[spec and spec.control or name]
  return c and c.order or "}"
end

local function yielded_by_resource(item)
  for _, s in ipairs(sources.of(item)) do if s.resource then return true end end
  return false
end

-- One sentence on how this planet's start works, from the static facts and prototypes only (never what's
-- near home, researched or carried): patches the character mines by hand, plants grown from seed that belong
-- to the surface (static_facts' `planted`: rock plants, trees for wood, crops whose yields all spoil, fruit when they're also eaten), wild nature
-- dropping ores no patch here gives (an item named "-ore" that some resource yields), and recycling of a
-- patch's item with ruins to salvage (nature dropping manufactured items). A standard start (the vanilla
-- build order's four ores and water) says so; a world matching no pattern lists its sources.
-- A static resource the character mines by hand (its categories, no fluid): a patch the summary lists.
local function hand_patch(r)
  local character = prototypes.entity.character
  local hand = character and character.resource_categories or {["basic-solid"] = true}
  return not r.needs_fluid and hand[r.category] == true
end

local function source_summary(s)
  local any_res, ordered = {}, {}
  for _, r in ipairs(s.resources) do
    for _, g in ipairs(r.gives) do any_res[g] = true end
    if hand_patch(r) then ordered[#ordered + 1] = {r = r, order = control_order(r.name, r.gives)} end
  end
  table.sort(ordered, function(a, b) if a.order ~= b.order then return a.order < b.order end return a.r.name < b.r.name end)
  local patch, in_patch = {}, {}
  for _, o in ipairs(ordered) do
    for _, g in ipairs(o.r.gives) do
      if prototypes.item[g] and not in_patch[g] then in_patch[g] = true; patch[#patch + 1] = g end
    end
  end
  local fl, res = {}, {}
  for _, f in ipairs(s.fluids) do fl[f.fluid] = true end
  for _, r in ipairs(s.resources) do res[r.name] = true end
  local standard = fl.water
  for _, r in ipairs(VANILLA.resources) do if not res[r] then standard = false end end
  if standard then return "Standard start: mine " .. and_list(patch) .. " from patches." end

  local rock, wood, fruit, crops, other, is_planted = false, false, false, false, {}, {}
  for _, p in ipairs(s.planted or NONE) do
    is_planted[p.name] = true
    local g = {}
    for _, i in ipairs(p.gives) do g[i] = true end
    if g.stone then rock = true
    elseif g.wood then wood = true
    elseif #p.gives > 0 then
      -- Crops: every yield spoils; fruit when every yield is also eaten (a capsule: Gleba's yumako, jellynut).
      local spoils_all, eaten = true, true
      for _, i in ipairs(p.gives) do
        local it = prototypes.item[i]
        if not (it and it.get_spoil_ticks() > 0) then spoils_all = false end
        -- (Eaten: it has a capsule action. Not the item's type: 2.1 reports plain items as "item", so the type no longer says.)
        local ok, action = pcall(function() return it and it.capsule_action end)
        if not (it and ((ok and action ~= nil) or it.type == "capsule")) then eaten = false end
      end
      if spoils_all and eaten then fruit = true
      elseif spoils_all then crops = true
      else other[#other + 1] = p.name end
    end
  end
  local ore_from, ores, salvage, seen_ore = {}, {}, {}, {}
  for _, k in ipairs(s.nature) do
    if not is_planted[k.name] then
      local ore, made = false, 0
      for _, g in ipairs(k.gives) do
        if g:match("%-ore$") and not any_res[g] and yielded_by_resource(g) then
          ore = true
          if not seen_ore[g] then seen_ore[g] = true; ores[#ores + 1] = g end
        elseif protos().made[g] and not yielded_by_resource(g) then made = made + 1 end
      end
      if ore then ore_from[#ore_from + 1] = k.name end
      -- (Salvage breaks down into several manufactured parts; Fulgora Extended's fulgurite gives one.)
      if made >= 2 then salvage[#salvage + 1] = k.name end
    end
  end
  local recycled = {}
  for _, g in ipairs(patch) do if protos().recycles[g] then recycled[#recycled + 1] = g end end

  if rock then
    local lead = "harvest mature rock plants for materials and grow more from seeds"
    if #patch == 0 then return "No resource patches: " .. lead .. "." end
    return "H" .. lead:sub(2) .. "; gather " .. and_list(patch) .. " from patches."
  end
  if wood then
    local rest = {}
    for _, g in ipairs(patch) do if g ~= "wood" then rest[#rest + 1] = g end end
    return "Harvest wood and grow more trees from seed" ..
      (#rest > 0 and ("; " .. and_list(rest) .. (#rest > 1 and " also come" or " also comes") .. " from patches") or "") .. "."
  end
  if fruit or crops then
    local tail = {}
    if #ore_from > 0 then tail[#tail + 1] = "starting ore from " .. group_noun(ore_from) end
    if #patch > 0 then tail[#tail + 1] = and_list(patch) .. " from patches" end
    return "Grow and harvest " .. (fruit and "fruit" or "crops") .. " from seed" .. (#tail > 0 and ("; gather " .. table.concat(tail, " and ")) or "") .. "."
  end
  if #recycled > 0 then
    return "Gather " .. and_list(patch) .. " from patches" .. (#salvage > 0 and (" and salvage " .. group_noun(salvage)) or "") ..
      "; recycling turns " .. and_list(recycled) .. " into other materials."
  end
  local parts = {}
  if #patch > 0 then parts[#parts + 1] = and_list(patch) .. " from patches" end
  if #ore_from > 0 then parts[#parts + 1] = and_list(ores) .. " from " .. group_noun(ore_from) end
  if #other > 0 then parts[#parts + 1] = group_noun(other) .. " grown from seed" end
  return #parts > 0 and ("Mapped sources: " .. table.concat(parts, "; ") .. ".") or ""
end
M.source_summary = source_summary

-- "Cold: buildings with heating needs freeze away from heat, among them a, b and c." where the planet requires heating.
local function cold_text(s)
  if not s.cold then return "" end
  local list = s.freezing or NONE
  return "Cold: buildings with heating needs freeze away from heat" ..
    (#list > 0 and (", among them " .. and_list(list)) or "") .. "."
end

-- "First research here (obsidiax-welcome): mine a grown a, b or c; …" from static_facts' `start`.
local function start_text(s)
  local out = {}
  for _, x in ipairs(s.start or NONE) do
    local n = x.mine
    local what = #n > 1 and (table.concat(n, ", ", 1, #n - 1) .. " or " .. n[#n]) or n[1]
    out[#out + 1] = "First research here (" .. x.tech .. "): mine " .. (x.plant and "a grown " or "") .. what ..
      " by hand; building or fuelling machines doesn't unlock it" ..
      (x.plant and ". None grown yet: remind_me, then mine one" or "") .. "."
  end
  return table.concat(out, " ")
end

-- Static facts only (how the planet's start works, ground, tile fluids, kinds of nature, spoils), all from
-- map generation and prototypes: the same text while the planet and mods are. A standard start gets one
-- short line.
function M.brief(p)
  local s = p.static
  local summary = source_summary(s)
  local fl = {}
  for _, f in ipairs(s.fluids) do fl[f.fluid] = true end
  if summary:find("^Standard start") then
    local more = {}
    for _, r in ipairs(s.resources) do
      if not hand_patch(r) then more[#more + 1] = r.name end
    end
    return fit({summary, #more > 0 and ("Also " .. and_list(more) .. ".") or "", fl.water and "Water." or "",
      cold_text(s)}, 160 + #cold_text(s))
  end
  local ground = {}
  for _, x in ipairs(s.resources) do
    local how = {}
    if x.category ~= "basic-solid" then how[#how + 1] = x.category .. ", not by hand" end
    if x.needs_fluid then how[#how + 1] = "needs " .. x.needs_fluid end
    ground[#ground + 1] = x.name .. " -> " .. table.concat(x.gives, ", ") .. (#how > 0 and (" (" .. table.concat(how, "; ") .. ")") or "")
  end
  local fluid_text = {}
  for _, f in ipairs(s.fluids) do
    fluid_text[#fluid_text + 1] = f.fluid .. " (" .. table.concat(cap(f.tiles, 3), ", ") .. (#f.tiles > 3 and ", ..." or "") .. ")"
  end
  -- Kinds giving the same things are one entry ("tree-01 and 6 more -> wood"), in name order.
  local kinds, groups, order = {}, {}, {}
  for _, k in ipairs(s.nature) do
    local what = table.concat(cap(k.gives, 6), ", ") .. (#k.gives > 6 and ", ..." or "")
    if not groups[what] then groups[what] = {}; order[#order + 1] = what end
    table.insert(groups[what], k.name)
  end
  for _, what in ipairs(order) do
    local names = groups[what]
    kinds[#kinds + 1] = names[1] .. (#names > 1 and (" and " .. (#names - 1) .. " more") or "") .. " -> " .. what
  end
  local spoil = {}
  for _, x in ipairs(cap(s.spoils, 6)) do spoil[#spoil + 1] = x.item .. " -> " .. x.to .. " in " .. ticks_text(x.ticks) end
  return fit({
    summary,
    start_text(s),
    #ground > 0 and ("Ground: " .. table.concat(ground, "; ") .. ".") or "",
    #fluid_text > 0 and ("Tile fluids: " .. table.concat(fluid_text, "; ") .. ".") or "No fluid tiles.",
    cold_text(s),
    #kinds > 0 and ("Nature (by hand): " .. table.concat(kinds, "; ") .. ".") or "",
    #spoil > 0 and ("Spoils: " .. table.concat(spoil, "; ") .. ".") or "",
  }, W.BRIEF_MAX)
end

-- The tower part of the planting clause: "agricultural-tower: not unlocked, no power".
local function tower_text(t)
  if not t then return "no tower here takes the seed" end
  local parts = {}
  if t.supplied then parts[#parts + 1] = t.supplied == "held" and "held" or "in starter chest" end
  if t.usable then
    parts[#parts + 1] = "usable" .. (t.energy == "power" and ", powered" or
      (", burns " .. t.energy .. (t.fuel_from and (" (" .. (t.fuel_from == "held" and "held" or t.fuel_from) .. ")") or "")))
  else
    if not t.supplied and not t.unlocked then parts[#parts + 1] = "not unlocked"
    elseif not t.supplied and not t.makeable then parts[#parts + 1] = "not makeable" end
    if not t.energy then parts[#parts + 1] = t.burner and "no fuel" or "no power" end
  end
  return t.item .. ": " .. table.concat(parts, ", ")
end

-- "Planting: seed -> plant -> products (seed: from; ...); tower …": what static facts say grows here, and what
-- planting it would take now. Nothing plants or replants yet (goals harvest existing plants).
local function planting_text(list)
  if not list or #list == 0 then return "" end
  local towers, same = {}, true
  for i, x in ipairs(list) do
    towers[i] = tower_text(x.tower)
    if towers[i] ~= towers[1] then same = false end
  end
  -- (Products every plant gives, like the rock plants' stone, aren't repeated: what tells them apart is left.)
  local shared = {}
  if #list > 1 then
    for _, p in ipairs(list[1].products) do shared[p] = true end
    for i = 2, #list do
      local has = {}
      for _, p in ipairs(list[i].products) do has[p] = true end
      for p in pairs(shared) do if not has[p] then shared[p] = nil end end
    end
  end
  -- Plants with the same notes share one "(…)" ("a -> b -> c, d -> e -> f (seed: starter chest)"), groups in
  -- the order of their first plant.
  local groups, by_notes = {}, {}
  for i, x in ipairs(list) do
    local notes = {"seed: " .. (x.seed_from or "none here")}
    if not x.grows then
      notes[#notes + 1] = x.tiles and ("needs " .. table.concat(cap(x.tiles, 2), ", ") .. (#x.tiles > 2 and ", ..." or "") .. " near home") or "doesn't grow here"
    end
    if not same then notes[#notes + 1] = "tower " .. towers[i] end
    local own = {}
    for _, p in ipairs(x.products) do if not shared[p] then own[#own + 1] = p end end
    if #own == 0 then own = x.products end
    local key = table.concat(notes, "; ")
    local grp = by_notes[key]
    if not grp then grp = {notes = key, chains = {}}; by_notes[key] = grp; groups[#groups + 1] = grp end
    grp.chains[#grp.chains + 1] = x.seed .. " -> " .. x.plant .. " -> " .. table.concat(cap(own, 3), " + ") .. (#own > 3 and " + ..." or "")
  end
  local items = {}
  for i, grp in ipairs(groups) do items[i] = table.concat(grp.chains, ", ") .. " (" .. grp.notes .. ")" end
  -- At most PLANTING_CHARS: plants past it are counted, never cut mid-way (the tower part always stays).
  local tail = (same and ("; tower " .. towers[1]) or "") .. "."
  local out, n = "Planting: " .. items[1], 1
  for i = 2, #items do
    if #out + 2 + #items[i] + #tail + 12 > PLANTING_CHARS then break end
    out, n = out .. "; " .. items[i], i
  end
  local more = 0
  for i = n + 1, #groups do more = more + #groups[i].chains end
  if more > 0 then out = out .. "; " .. more .. " more" end
  return out .. tail
end

-- Dynamic facts (imports first, so the cap never drops them; makeable now, research by doing, fuels, then
-- planting, capped itself, so it never pushes research by doing out).
function M.status(p)
  local d = p.dynamic
  local kinds = {}
  for _, k in ipairs(KINDS) do
    local list = d.makeable[k]
    if #list > 0 then kinds[#kinds + 1] = k .. " " .. table.concat(cap(list, 4), ", ") end
  end
  local asks = {}
  for _, x in ipairs(d.imports) do
    asks[#asks + 1] = x.item .. ": not here" .. (#x.from > 0 and (" (on " .. table.concat(x.from, ", ") .. ")") or "") ..
      ": ask your owner to bring some"
  end
  local fuel = {}
  for _, f in ipairs(cap(d.fuels, 5)) do fuel[#fuel + 1] = f.name .. " " .. f.mj .. " MJ" end
  return fit({
    #asks > 0 and ("Imports: " .. table.concat(asks, "; ") .. ".") or "",
    "Makeable now: " .. (#kinds > 0 and table.concat(kinds, "; ") or "no machines") .. ".",
    #d.research_by_doing > 0 and ("Research by doing: " .. table.concat(d.research_by_doing, "; ") .. ".") or "",
    "Fuels: " .. (#fuel > 0 and table.concat(fuel, ", ") or "none makeable") .. ".",
    planting_text(d.planting),
    #d.makeable.materials > 0 and ("Materials: " .. table.concat(d.makeable.materials, ", ") .. ".") or "",
    #d.pumpable > 0 and ("Pumpable: " .. table.concat(d.pumpable, ", ") .. ".") or "",
  }, W.STATUS_MAX)
end

-- For the chat window (`/ai world`).
function M.summary(p)
  return W.brief(p) .. "\n" .. W.status(p)
end

return M
