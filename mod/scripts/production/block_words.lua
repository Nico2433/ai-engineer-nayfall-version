-- What a bus block says about its lines (block_build.lua). What a line has to spare is a ceiling (bus_budget.lua counts a
-- machine standing with its output full at full speed, whatever feeds it), so it is never said as more than "at most".
local sorted = require("scripts.core.sorted")

local M = {}

M.CEILING = "less if what feeds the machines there can't keep them all busy"
local NAMED = 3 -- items with nothing to spare named; the rest are counted

-- For a refusal: what every item on the bus has to spare, the empty ones in one clause.
function M.lines(b)
  local some, none = {}, {}
  for _, item in ipairs(sorted.keys(b.left)) do
    if b.left[item] > 0 then some[#some + 1] = string.format("%s %.2f/s", item, b.left[item])
    else none[#none + 1] = item end
  end
  local out = {}
  if some[1] then out[1] = "to spare on a line, at most (" .. M.CEILING .. "): " .. table.concat(some, ", ") end
  if none[1] then
    local names = table.concat(none, ", ", 1, math.min(#none, NAMED))
    out[#out + 1] = string.format("nothing is to spare on %s%d (%s%s)", some[1] and "the other " or "any of the ", #none, names,
      #none > NAMED and " and more" or "")
  end
  return table.concat(out, "; ")
end

function M.cure(b, item)
  local t = b.totals[item]
  -- (A block takes one belt of an item: with enough made on the others, more smelters don't help.)
  if t and (t.lines or 1) > 1 and t.made - t.taken > (b.left[item] or 0) + 0.5 then
    return "a block takes one of the " .. t.lines .. " " .. item .. " belts: ask for less, and again for a second block"
  end
  return t and t.smelted and ("feeding the standing furnaces, or one more " .. item .. " smelter block fills it")
    or ("feeding the machines that make " .. item .. ", or more of them, fills it")
end

-- A line with too little for what was asked.
function M.too_little(item, most, needs)
  return string.format("%s has at most %.1f/s to spare on a line, the block needs %s", item, most,
    needs and string.format("%.1f/s", needs) or "more")
end

-- The smallest block, for a line that can't keep even that busy.
function M.part(b, thin)
  return string.format("%s has at most %.2f/s to spare on a line (%s), enough to keep the smallest block of %s busy about %d%% of the time: " ..
    "built all the same, it makes more as the line brings more", thin.limit, b.left[thin.limit], M.CEILING, b.goal, math.floor(thin.part * 100 + 0.5))
end

-- A built block's line that gave less than it was sized for. `at`: a place on its branch.
function M.gave_less(surface, item, at, gives, needs)
  return string.format("the %s line%s gives less than it looked: %.2f/s of the %.2f/s the block needs", item,
    at and string.format(" at [gps=%g,%g,%s]", at.x, at.y, surface.name) or "", gives, needs)
end

-- What would happen with everything at full speed, when that is more than is made: one sentence. Told, not obeyed.
function M.warning(b)
  local short, cures = {}, {}
  for _, item in ipairs(sorted.keys(b.takes)) do
    local t = b.totals[item]
    local asked = t and (t.asked + b.takes[item])
    if asked and asked > t.made + 0.01 then
      short[#short + 1] = string.format("%.1f/s of %s where %s%.1f/s is made", asked, item, t.full > 0 and "at most " or "", t.made)
      cures[#cures + 1] = t.smelted and ("another " .. item .. " smelter block") or ("more machines making " .. item)
    end
  end
  local unseen = {}
  for _, item in ipairs(sorted.keys(b.takes)) do
    if b.totals[item] and b.totals[item].unseen then unseen[#unseen + 1] = item end
  end
  local blind = unseen[1] and ("I can't see what feeds the " .. table.concat(unseen, " and the ") .. ": if it falls short I'll tell you")
  if not short[1] then return blind end
  -- (The block's size fits what the lines had to spare: what follows is only the worst case.)
  return (blind and blind .. ". " or "") .. "The block is sized to what the lines looked to have to spare, at most (" .. M.CEILING ..
    "). Only in the worst case, every machine of yours and this block at full speed at once, would they ask for " ..
    table.concat(short, " and ") .. " and run short; " .. table.concat(cures, " and ") .. " covers that"
end

return M
