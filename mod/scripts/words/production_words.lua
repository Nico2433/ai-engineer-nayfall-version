-- The sentences of production/'s reasons (words/init.lua).

-- (`drill`: the item to put down, where one is known.)
local function by_hand(drill)
  return "; by hand instead: place (item " .. (drill or "a drill that mines it") .. ", on the patch, output = \"chest\"), " ..
    "one drill and chest, not an outpost: you keep it fueled or powered, no rate promised"
end

return {
  -- `name`: the resource (all of these until the next blank line).
  no_resource = function(r)
    return "no resource gives " .. r.item
  end,
  mine_needs_fluid = function(r)
    return r.name .. " needs " .. r.fluid .. " to mine, which an outpost doesn't bring yet"
  end,
  mine_no_products = function(r)
    return r.name .. " gives no products to put in an outpost's chest"
  end,
  mine_not_one_item = function(r)
    return r.name .. " gives " .. (r.many and "more than one product, not all items" or "a fluid") .. ", not the one item an ore-only chest takes"
  end,
  -- `products`: their names.
  mine_mixed = function(r)
    return r.name .. " gives more than one product (" .. table.concat(r.products, ", ") .. "): an outpost's belt, outlet, rate sizing and " ..
      "output check handle one item only, so mixed output isn't supported yet" .. by_hand() .. " (the chest collects the mix)"
  end,
  no_patch_near_home = function(r)
    return "no " .. r.name .. " patch within " .. r.tiles .. " tiles of home"
  end,

  -- `resource`; `electric`: some electric drill mines it; `unfuelled`: the burner drill nothing fuels; `because`: why the
  -- electric ones can't be powered, when that was tried.
  no_drill_power = function(r, to, say)
    return (r.because and ("the electric drills can't be powered (" .. say(r.because, to) .. ")")
        or ("no powered electric network within 200 tiles of the " .. r.resource .. " patch" .. (r.electric and "" or " (and no electric drill can mine it)")))
      .. ", and " .. (r.unfuelled and ("nothing here fuels a " .. r.unfuelled) or ("no burner drill for " .. r.resource .. " can be made here yet"))
  end,
  field_unpowered = function(r, to, say)
    return "the " .. r.resource .. " field's electric drills can't be powered: " .. say(r.because, to)
  end,
  poles_miss = function()
    return "a pole can't reach every drill and inserter"
  end,
  poles_apart = function()
    return "no room for the poles to join across the field"
  end,
  no_pole_line = function(r)
    return "no pole line from the powered network reaches the field (" .. r.tried .. " starting poles tried)"
  end,
}
