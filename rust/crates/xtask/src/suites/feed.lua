-- FEED's working out, a case a row: facts and the answer in one line. No scene, no ticks. (Run by suites/feed.rs.)
local D = mod("feed_decide")
local out, n = {}, 0

local function said(f)
  local a = D.may(f)
  if a == true then return "yes" end
  return a.no .. (a.accepted and (" " .. a.accepted) or "")
end
local function is(name, got, want)
  n = n + 1
  if got ~= want then out[#out + 1] = name .. ": " .. got .. ", not " .. want end
end

-- 1. The drill's rule. A burner drill that the world's fuel burns in, and a modded one that burns other things (`own` of them).
local function drill(item, more)
  local f = {type = "mining-drill", item = item, fuel = true, world = "coal"}
  for k, v in pairs(more or {}) do f[k] = v end
  return said(f)
end
local modded = {world = "peat", other = true, own = "cube", burns = true}
is("a drill and wood", drill("wood"), "drill coal")
is("a drill and coal", drill("coal"), "yes")
is("coal where the world's fuel is another", drill("coal", {world = "peat"}), "yes")
is("a drill and the world's fuel", drill("peat", {world = "peat"}), "yes")
is("a drill and another fuel", drill("solid-fuel"), "drill coal")
is("a drill and what is no fuel", drill("iron-plate", {fuel = false}), "yes")
is("a modded burner drill and its own fuel", drill("cube", {world = "peat", other = true, own = "cube", burns = false}), "yes")
is("and another its burner takes", drill("pellet", modded), "yes")
is("and wood in that one", drill("wood", modded), "drill cube")
is("and wood when it is that drill's own fuel", drill("wood", {world = "peat", other = true, own = "wood", burns = true}), "yes")
is("and one its burner doesn't take", drill("pellet", {world = "peat", other = true, burns = false}), "drill peat")
is("a furnace and wood", said({type = "furnace", item = "wood", fuel = true}), "yes")

rcon.print(#out == 0 and ("ok " .. n .. " rows") or table.concat(out, "; "))
