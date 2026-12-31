-- What a reason is, for those who act on it: the one place that lists which codes are of a class, and that compares reasons.
-- A reason is a table ({code, facts, because}) or, from a giver that still says it in words, a sentence: that one is told
-- by its phrase. A phrase goes when its last giver gives a code.
local M = {}

local CLASSES = {
  -- A search it asked for still goes on: the wait isn't stretched.
  searching = {codes = {recycler_planning = true, sorter_planning = true, unlock_shore = true, chest_spot_search = true, farm_site_planning = true,
    line_planning = true, fluid_line_planning = true, outpost_planning = true, column_beside_search = true, column_supply_search = true,
    column_search = true, coal_belt_planning = true, ore_lines_planning = true, steam_shore_search = true,
    lab_spot_search = true, electric_spot_search = true, radar_spot_search = true, base_unread = true,
    drill_spot_search = true}, phrases = {"looking for a clear spot", "looking through the base for "}},
  -- Nothing here will give it however long it is waited for.
  permanent = {codes = {only_burns_itself = true, needs_none_near = true}, phrases = {"there's none within", "can't be mined, smelted or hand%-crafted", "%(cycle%)"}},
  -- What it needs is made of itself.
  cycle = {codes = {only_burns_itself = true}, phrases = {"%(cycle%)"}},
  -- No room where a column of machines was looked for: fewer of them may fit.
  no_room = {codes = {column_no_area_beside = true, column_no_area_supply = true, column_no_area_seen = true, column_no_area_power = true,
    column_no_pole_way = true}, phrases = {}},
  -- No lab the engineer can build takes the technology's packs.
  no_lab = {codes = {no_lab = true}, phrases = {}},
  -- Built and being measured: no wait.
  checking = {codes = {line_checking = true, output_checking = true, outpost_checking = true}, phrases = {}},
}

-- Whether `why`, or a reason or fact within it, is of `class`.
function M.is(why, class)
  local of = CLASSES[class]
  if type(why) == "string" then
    for _, phrase in ipairs(of.phrases) do
      if why:find(phrase) then return true end
    end
  elseif type(why) == "table" then
    if of.codes[why.code] then return true end
    for _, v in pairs(why) do
      if M.is(v, class) then return true end
    end
  end
  return false
end

-- Whether `why` says a count or a place: a number among its facts, or in its sentence.
function M.counts(why)
  if type(why) == "number" then return true end
  if type(why) == "string" then return why:find("%d") ~= nil end
  if type(why) == "table" then
    for _, v in pairs(why) do
      if M.counts(v) then return true end
    end
  end
  return false
end

-- Whether `why` names `text` (an item, say), in a fact or in a sentence.
function M.mentions(why, text)
  if type(text) == "table" then
    if M.same(why, text) then return true end
    for _, v in pairs(type(why) == "table" and why or {}) do
      if M.mentions(v, text) then return true end
    end
    return false
  end
  if type(why) == "string" then return why:find(text, 1, true) ~= nil end
  if type(why) == "table" then
    for _, v in pairs(why) do
      if M.mentions(v, text) then return true end
    end
  end
  return false
end

-- Whether two reasons say the same: two sentences, or two tables with the same code and facts.
function M.same(a, b)
  if type(a) ~= "table" or type(b) ~= "table" then return a == b end
  for k, v in pairs(a) do
    if not M.same(v, b[k]) then return false end
  end
  for k in pairs(b) do
    if a[k] == nil then return false end
  end
  return true
end

-- The same wait or refusal whatever the counts in it: "12 more iron-plate", then "11 more".
function M.kind(why)
  if type(why) == "number" then return "#" end
  if type(why) ~= "table" then return (tostring(why):gsub("%d+", "#")) end
  local keys = {}
  for k in pairs(why) do keys[#keys + 1] = k end
  table.sort(keys, function(a, b) return tostring(a) < tostring(b) end)
  for i, k in ipairs(keys) do keys[i] = tostring(k) .. "=" .. M.kind(why[k]) end
  return "{" .. table.concat(keys, ",") .. "}"
end

return M
