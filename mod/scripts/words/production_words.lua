-- The sentences of production/'s reasons (words/init.lua).

-- (`drill`: the item to put down, where one is known.)
local function by_hand(drill)
  return "; by hand instead: place (item " .. (drill or "a drill that mines it") .. ", on the patch, output = \"chest\"), " ..
    "one drill and chest, not an outpost: you keep it fueled or powered, no rate promised"
end

local function a_bus(r)
  return "a bus is two belts or more side by side, going the same way, at most " .. r.gap .. " free tiles apart, each " .. r.run .. " tiles or longer"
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

  -- Why a fluid line's part isn't put at its spot. `name`: what stands there (other_part_there: the part's own name);
  -- `at`: where it stands.
  part_removed = function()
    return "the owner removed it"
  end,
  other_part_there = function(r)
    return "another " .. r.name .. " that isn't the line's stands there"
  end,
  spot_taken = function(r)
    return "a " .. r.name .. " that isn't this part stands at its spot at " .. serpent.line(r.at)
  end,
  pair_gone = function()
    return "its pair is gone from the plan"
  end,
  mate_removed = function()
    return "the owner removed its mate"
  end,
  lane_taken = function(r)
    return "a " .. r.name .. " of someone else stands in its lane at " .. serpent.line(r.at)
  end,
  mate_spot_taken = function(r)
    return "its mate's spot holds a " .. r.name .. " that isn't the line's"
  end,
  surface_joins_other = function(r)
    return "a " .. r.name .. " of another network stands at its surface connection at " .. serpent.line(r.at)
  end,
  beside_other_network = function(r)
    return "a " .. r.name .. " of another network stands beside it at " .. serpent.line(r.at)
  end,
  connection_joins_other = function(r)
    return "a " .. r.name .. " of another network stands at its connection at " .. serpent.line(r.at)
  end,
  -- Why a farm has no site. farm_unpowered: `best`, the best spot, `pole_tiles` from it to a powered pole (nil: none
  -- within 200). farm_no_spot: `tiles` the plant needs, `cold`, `blocked` (no side for the inserter).
  farm_unpowered = function(r)
    return "no power line reaches a site for the " .. r.tower .. " from the electric network (the best at " ..
      serpent.line(r.best) .. (r.pole_tiles and (", " .. r.pole_tiles .. " tiles from a powered pole")
        or ", no powered pole within 200 tiles") .. ")"
  end,
  farm_no_spot = function(r)
    return "no spot for the " .. r.tower .. " near home: none where it can be built with cells to plant" ..
      (r.tiles and (" (" .. r.plant .. " needs " .. table.concat(r.tiles, ", ") .. ")") or "") ..
      (r.cold and ", and the spots found would leave it frozen (it needs heat)" or "") ..
      (r.blocked and ", or no room beside it for an inserter and a chest" or "")
  end,
  farm_tower_gone = function(r)
    return "the " .. r.tower .. " at " .. serpent.line(r.at) .. (r.replaced and " was replaced by another one; add the goal again to use it" or " is gone")
  end,
  farm_no_side = function(r)
    return "no room beside the " .. r.tower .. " at " .. serpent.line(r.at) .. " for an inserter and a chest"
  end,
  -- Why a tap doesn't go in (bus_taps). `at`: the tile; tap_no_belt: what `stands` there, `name` unless it is a
  -- tunnel below.
  tap_no_belt = function(r)
    return "no plain belt to work on at " .. serpent.line(r.at) .. ": " .. (r.stands and (r.name or "a tunnel below") or "nothing")
  end,
  tap_in_way = function(r)
    return (r.name or "a tunnel below") .. " is in the way at " .. serpent.line(r.at)
  end,
  tap_short_underground = function(r)
    return r.belt .. " has no underground that reaches three tiles"
  end,
  tap_no_splitter = function(r)
    return r.belt .. " has no splitter and underground to branch with"
  end,
  tap_bent_line = function(r)
    return "the line doesn't run straight into " .. serpent.line(r.at)
  end,
  bus_no_group = function(r)
    return "the bus has no group " .. tostring(r.group)
  end,
  bus_group_short = function(r)
    return "group " .. r.group .. " has " .. r.has .. " belts, not " .. r.count
  end,
  bus_no_line = function(r)
    return "the bus has no line " .. tostring(r.y) .. " tiles across"
  end,

  -- Why no bus is read (bus_read). `gap`, `run`: what a bus is; `left`: the belts not counted, {x, y, because}.
  bus_one_belt = function(r)
    return "one belt alone isn't a bus: " .. a_bus(r)
  end,
  bus_no_lines = function(r, to, say)
    local left = {}
    for _, x in ipairs(r.left) do left[#left + 1] = "the belt by (" .. x.x .. "," .. x.y .. ") has " .. say(x.because, to) end
    return (left[1] and ("I don't count these as bus lines: " .. table.concat(left, "; ") .. ". ") or "I find no bus here: ") .. a_bus(r)
  end,
  belt_feeds_machines = function()
    return "machines' inserters along it (a machines' feed)"
  end,
  belt_mixed = function()
    return "more than one item on a lane"
  end,
  bus_ghosts = function()
    return "only ghost belts there: a bus is read from built belts. Build them, or ping where it is built"
  end,
  no_belt_near = function(r)
    return "no belt within " .. r.tiles .. " tiles"
  end,
  goal_gone = function()
    return "its goal is gone"
  end,
  -- `status`: the goal's.
  goal_stopped = function(r)
    return "its goal is " .. r.status:lower()
  end,
}
