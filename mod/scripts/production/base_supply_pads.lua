-- Cargo landing pads: the force's stock brought from elsewhere, taken from like its production, wherever on the surface the pad
-- stands (the views' radius is no bound: nothing else brings these). Every pad on the surface is read, by type: mods allow more
-- than one. A pad's cargo bays are part of its inventory. Part of base_supply (installed on its facade).
local containers = require("scripts.core.containers")

local TYPE = "cargo-landing-pad"
local REFRESH = 3600 -- ticks a list is kept at most: a script may build one without raising an event

return function(M, H)
  local data, key_of, stock, entry_reserved, classify = H.data, H.key_of, H.stock, H.entry_reserved, H.classify

  -- The force's pads on the surface, by unit number.
  function M.pads(surface, force)
    local d = data()
    d.pads = d.pads or {}
    local key = key_of(surface, force)
    local kept = d.pads[key]
    if not kept or game.tick - kept.at >= REFRESH then
      local list = surface.find_entities_filtered{type = TYPE, force = force}
      table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
      kept = {at = game.tick, list = list}
      d.pads[key] = kept
    end
    for i = #kept.list, 1, -1 do if not kept.list[i].valid then table.remove(kept.list, i) end end
    return kept.list
  end

  -- On build, mine and death: the next reader looks again.
  function M.pads_changed(entity)
    if entity and entity.valid and entity.type == TYPE and storage.base_supply then storage.base_supply.pads = nil end
  end

  -- The pads that may be taken from (not hands-off, not in `skip`, no goal's reservation), each as an entry.
  local function open(rec, skip)
    local e, out = rec.entity, {}
    local res
    for _, pad in ipairs(M.pads(e.surface, e.force)) do
      -- (rawget: supply.find's set also stands for every building of the engineer's own, but a pad it built is the force's.)
      if not (skip and rawget(skip, pad.unit_number)) then
        local entry = classify(pad)
        res = res or M.reservations(e.surface)
        if entry and not entry_reserved(entry, res, true) then out[#out + 1] = entry end
      end
    end
    return out
  end

  -- The nearest pad holding `item`, as M.find returns a source, or nil.
  function M.pad_find(rec, item, quality, skip)
    local pos = rec.entity.position
    local best, best_d
    for _, entry in ipairs(open(rec, skip)) do
      local n = stock(entry, item, quality)
      local dx, dy = entry.x - pos.x, entry.y - pos.y
      local d = dx * dx + dy * dy
      if n > 0 and (not best or d < best_d) then
        best, best_d = {entity = entry.entity, unit = entry.unit, kind = entry.kind, avail = n, x = entry.x, y = entry.y}, d
      end
    end
    return best
  end

  -- How many of `item` the pads could give.
  function M.pad_count(rec, item, quality, skip)
    local n = 0
    for _, entry in ipairs(open(rec, skip)) do n = n + stock(entry, item, quality) end
    return n
  end
end
