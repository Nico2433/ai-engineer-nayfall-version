-- The sentences of a block's wings (words/init.lua): the parts it makes beside itself. ("Wing" is the plan's word, not a player's.)
local function list(items, last)
  if #items < 2 then return items[1] end
  return table.concat(items, ", ", 1, #items - 1) .. " " .. last .. " " .. items[#items]
end

return {
  made_in_place = function(r)
    return "No line of this bus carries " .. list(r.items, "or") .. ": the block makes " ..
      (r.items[2] and "them" or "it") .. " itself, with machines beside it"
  end,
  wing_short = function(r)
    return string.format("the block's own %s machines give %.2f/s of the %.2f/s it needs, at [gps=%g,%g,%s]: look at their power and what they hold",
      r.item, r.gives, r.needs, r.x, r.y, r.surface)
  end,
  wings_not_enough = function(r)
    return "Even making two of its parts beside it, a block can't bring all that " .. r.item .. " takes: put more than one of " ..
      list(r.made, "or") .. " on the bus"
  end,
  -- (`because` that names a part to put on the bus is left out: with these there it fits no better.)
  parts_no_help = function(r, to, say)
    local because = r.because
    if because and (because.made or because.code == "feeders_dont_fit") then because = nil end
    return "no block of " .. r.item .. " can be hung here, not even with " .. list(r.made, "and") .. " on the bus" ..
      (because and ": " .. say(because, to) or "")
  end,
  wing_lanes_full = function(r)
    return "its belts have no lane left for the " .. list(r.items, "and") .. " it takes off the bus"
  end,
  -- (Of a bigger block than the one built, as a rule: it makes some of the part all the same. Of `because`, in the part's own
  -- figures, only what can be done about it.)
  wing_no_shape = function(r, to, say)
    return "more " .. r.item .. " would be needed than can be made beside it" ..
      (r.because and r.because.code == "arms_too_slow" and ": " .. say(r.because, to) or "")
  end,
}
