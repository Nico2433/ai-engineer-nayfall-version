-- The sentences of a block's wings (words/init.lua): the parts it makes beside itself.
local function one_of(items)
  if #items < 2 then return items[1] end
  return table.concat(items, ", ", 1, #items - 1) .. " or " .. items[#items]
end

return {
  made_in_place = function(r)
    return "No line of this bus carries " .. one_of(r.items) .. ": the block makes " ..
      (r.items[2] and "them itself, in wings beside it" or "it itself, in a wing beside it")
  end,
  wings_not_enough = function(r)
    return "Even making two of its parts beside it, a block can't bring all that " .. r.item .. " takes: put more than one of " ..
      one_of(r.made) .. " on the bus"
  end,
  wing_lanes_full = function(r)
    return "its final machines take " .. table.concat(r.items, " and ") .. " off the bus, and beside the wings its belt has no lane left"
  end,
  wing_no_shape = function(r, to, say)
    return "no wing makes its " .. r.item .. ": " .. say(r.because, to)
  end,
}
