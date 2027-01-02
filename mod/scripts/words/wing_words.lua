-- The sentences of a block's wings (words/init.lua): the parts it makes beside itself.
return {
  wing_lanes_full = function(r)
    return "its final machines take " .. table.concat(r.items, " and ") .. " off the bus, and beside the wings its belt has no lane left"
  end,
  wing_no_shape = function(r, to, say)
    return "no wing makes its " .. r.item .. ": " .. say(r.because, to)
  end,
}
