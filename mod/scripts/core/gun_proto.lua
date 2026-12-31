-- What a prototype says about its shooting, read once per load: the game builds these tables anew at every read (an artillery turret's
-- attack_parameters: 169 us measured, 1224 reads in one tick). Prototypes never change while a game runs, so a module local is enough,
-- and a peer that joins reads the same. The tables are shared: read them, never write them.
local M = {}

local function keeper(field)
  local kept = {}
  return function(proto)
    local kind = proto.object_name
    if not kind then return proto[field] end -- (a plain table standing in for a prototype)
    local of_kind = kept[kind]
    if not of_kind then of_kind = {} kept[kind] = of_kind end
    local name = proto.name
    local v = of_kind[name]
    if v == nil then
      local ok, read = pcall(function() return proto[field] end)
      v = ok and read or false
      of_kind[name] = v
    end
    return v or nil
  end
end

-- A gun item's, turret's, unit's or worm's attack_parameters (nil: it doesn't shoot).
M.attack = keeper("attack_parameters")
-- A vehicle's guns in slot order (LuaEntityPrototype.indexed_guns).
M.guns = keeper("indexed_guns")

-- A turret that hits what stands next to it (no minimum range): one to be put down in a fight, or to hold a front.
function M.holds_front(proto)
  local ap = M.attack(proto)
  return ap ~= nil and (ap.min_range or 0) == 0
end

return M
