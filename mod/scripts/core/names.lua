-- Item-name guessing and natural names (split from util.lua).
local M = {}

-- What players call things, for guessing the item an unknown name meant ("wooden-box" -> wooden-chest).
local SYNONYMS = {box = "chest", crate = "chest", storage = "chest", plank = "wood", planks = "wood", log = "wood",
  logs = "wood", plate = "plate", plates = "plate", gear = "gear", gears = "gear", cog = "gear", miner = "drill",
  smelter = "furnace", oven = "furnace", rock = "stone", rocks = "stone", ore = "ore", wire = "cable", cables = "cable",
  pole = "pole", poles = "pole", belt = "belt", belts = "belt", conveyor = "belt", arm = "inserter", pipes = "pipe",
  assembler = "assembling", science = "science", pack = "pack"}

local ITEM_ALIASES = {ammo = "firearm-magazine", bullets = "firearm-magazine", magazine = "firearm-magazine",
  magazines = "firearm-magazine", ["iron-plates"] = "iron-plate", ["copper-plates"] = "copper-plate", gun = "pistol"}

local function words(name)
  local out = {}
  for word in name:lower():gmatch("[%a%d]+") do out[SYNONYMS[word] or word] = true end
  return out
end

-- A name as it is compared: lower case, trimmed, without a leading "the", "my" or "your" ("my tank" and "the tank" are "tank").
function M.plain(name)
  return (tostring(name):lower():gsub("^%s+", ""):gsub("%s+$", ""):gsub("^the%s+", ""):gsub("^my%s+", ""):gsub("^your%s+", ""))
end

-- "Did you mean ...": the item name sharing the most words with `name` (after synonyms), or nil.
function M.suggest(name)
  if type(name) ~= "string" then return nil end
  -- Player words for one item ("make 100 ammo" found flamethrower ammo by word overlap).
  local alias = ITEM_ALIASES[name:lower()]
  if alias and prototypes.item[alias] then return alias end
  local wanted = words(name)
  local best, best_score = nil, 0
  for item_name, proto in pairs(prototypes.item) do
    if not proto.hidden then
      local score, extra = 0, 0
      for word in pairs(words(item_name)) do
        if wanted[word] then score = score + 1 else extra = extra + 1 end
      end
      score = score - extra * 0.1 -- prefer the plainer name: wooden-chest over a longer one
      if score > best_score then best, best_score = item_name, score end
    end
  end
  return best
end

local ALL_KINDS = {"item", "fluid", "entity", "recipe", "tile", "technology"}

-- `name` is a prototype of one of `kinds` (prototypes.<kind> table names).
local function known(name, kinds)
  for _, kind in ipairs(kinds) do
    if prototypes[kind][name] then return true end
  end
  return false
end

-- Game words that name no prototype, read as the thing they stand for (only when that exists as a kind asked).
local NAME_ALIASES = {tree = "wood", trees = "wood", log = "wood", logs = "wood"}

-- A natural name that is no prototype ("the Stone bricks", "iron_plate", "tree") read as the one it means:
-- lowercase, no leading article, spaces/underscores to hyphens, then a plural ("s", "es", "ies") made
-- singular, or an alias. `kinds` (default all) are the prototype kinds the argument takes ({"recipe"} for
-- craft's recipe), so it's read only as one of those. Nil when it names one of any kind already, or none of
-- `kinds`, or when the plural could be two different names.
function M.natural_name(name, kinds)
  if type(name) ~= "string" or name == "" or known(name, ALL_KINDS) then return nil end
  kinds = kinds or ALL_KINDS
  local n = name:lower():gsub("^%s+", ""):gsub("%s+$", "")
  n = n:gsub("^an?%s+", ""):gsub("^the%s+", ""):gsub("^some%s+", ""):gsub("[%s_]+", "-")
  if known(n, kinds) then return n end
  local found
  local single, es, ies = n:match("^(.+)s$"), n:match("^(.+)es$"), n:match("^(.+)ies$")
  if es and not (es:match("[sxzo]$") or es:match("[cs]h$")) then es = nil end
  for _, candidate in pairs({single, es, ies and (ies .. "y")}) do
    if known(candidate, kinds) then
      if found and found ~= candidate then return nil end
      found = candidate
    end
  end
  local alias = NAME_ALIASES[n]
  if not found and alias and known(alias, kinds) then found = alias end
  return found
end

-- " Did you mean wooden-chest?" or "".
function M.did_you_mean(name)
  local guess = M.suggest(name)
  return guess and guess ~= name and (" Did you mean " .. guess .. "?") or ""
end

-- A rate kept per minute, said per second (the owner's and the model's unit): `per_s` the number with three significant digits
-- (0.0167, 0.2, 1.5), `rate_text` "0.2/s".
function M.per_s(per_minute) return tonumber(string.format("%.3g", per_minute / 60)) end
function M.rate_text(per_minute) return M.per_s(per_minute) .. "/s" end
-- The same rounded DOWN to three significant digits: a limit said as "ask for at most X/s" must itself pass (rounding to nearest may go over).
function M.per_s_down(per_minute)
  local v = per_minute / 60
  if not (v > 0) then return 0 end
  local scale = 10 ^ (math.floor(math.log(v, 10) + 1e-12) - 2)
  return tonumber(string.format("%.3g", math.floor(v / scale + 1e-9) * scale))
end
function M.rate_text_down(per_minute) return M.per_s_down(per_minute) .. "/s" end

-- The names in an item/fluid/tech list entry: a name, a prototype or {name = ...}, or a list of those (or of {name, amount}).
function M.names_of(x)
  if type(x) == "string" then return {x} end
  if type(x) ~= "table" then return {} end
  if x.name then return {x.name} end
  local out = {}
  for _, v in ipairs(x) do out[#out + 1] = type(v) == "table" and (v.name or v[1]) or v end
  return out
end

-- A name or text from a player or the app, safe to show: no rich-text brackets or control characters, trimmed (nil reads as "").
-- `tags` also drops whole `[tag=...]` rich-text tags first (so "[item=iron-plate]" leaves nothing instead of "item=iron-plate").
function M.clean(text, tags)
  text = tostring(text or "")
  if tags then text = text:gsub("%[[^%[%]]*%]", "") end
  return (text:gsub("[%[%]%c]", ""):match("^%s*(.-)%s*$"))
end

-- `text` cut to at most `max` bytes, never in the middle of a letter.
function M.cut(text, max)
  if #text <= max then return text end
  local n = max
  while n > 0 and text:byte(n + 1) >= 128 and text:byte(n + 1) < 192 do n = n - 1 end
  return text:sub(1, n)
end

return M
