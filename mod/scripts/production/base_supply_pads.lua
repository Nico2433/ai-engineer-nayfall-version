-- Cargo landing pads: the force's stock brought from elsewhere, taken from like its production, wherever on the surface the pad
-- stands (the views' radius is no bound: nothing else brings these). Every pad on the surface is read, by type: mods allow more
-- than one. A pad's cargo bays are part of its inventory. Part of base_supply (installed on its facade).

local standing = require("scripts.core.standing")

local TYPE = "cargo-landing-pad"
local REFRESH = 36000 -- ticks a list is kept at most (a script may build one without raising an event): the search is the
-- whole surface's, milliseconds on a big one
local BUSY = 300 -- ticks what unloads a pad is kept

return function(M, H)
  local key_of, stock, entry_reserved, classify = H.key_of, H.stock, H.entry_reserved, H.classify

  -- (A store of their own: base_supply's is dropped, every tick, while the setting is off, and pads are read then too.)
  local function data()
    storage.pads = storage.pads or {lists = {}, arms = {}}
    return storage.pads
  end

  -- The force's pads on the surface, by unit number.
  function M.pads(surface, force)
    local d = data()
    local key = key_of(surface, force)
    local kept = d.lists[key]
    if not kept or game.tick - kept.at >= REFRESH then
      local list = surface.find_entities_filtered{type = TYPE, force = force}
      table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
      kept = {at = game.tick, list = list}
      d.lists[key] = kept
    end
    for i = #kept.list, 1, -1 do if not kept.list[i].valid then table.remove(kept.list, i) end end
    return kept.list
  end

  -- The force's chests, drills and labs on the surface (core/standing.lua keeps the look).
  M.standing = standing.of

  -- On build, mine and death: the next reader looks again.
  function M.pads_changed(entity)
    standing.changed(entity)
    if storage.pads and entity and entity.valid and entity.type == TYPE then storage.pads = nil end
  end

  -- Whether an inserter takes `item` off `pad`, read at most every BUSY ticks.
  local function unloaded(pad, item)
    local d = data()
    local kept = d.arms[pad.unit_number]
    if not kept or game.tick - kept.at >= BUSY then
      local box = pad.bounding_box
      kept = {at = game.tick, all = false, items = {}}
      for _, arm in ipairs(pad.surface.find_entities_filtered{type = "inserter", force = pad.force,
          area = {{box.left_top.x - 3, box.left_top.y - 3}, {box.right_bottom.x + 3, box.right_bottom.y + 3}}}) do
        local p = arm.pickup_position
        if p.x >= box.left_top.x and p.x <= box.right_bottom.x and p.y >= box.left_top.y and p.y <= box.right_bottom.y then
          if arm.use_filters and arm.inserter_filter_mode == "whitelist" then
            for i = 1, arm.filter_slot_count do
              local f = arm.get_filter(i)
              if f then kept.items[f.name or f] = true end
            end
          else
            kept.all = true
          end
        end
      end
      d.arms[pad.unit_number] = kept
    end
    return kept.all or kept.items[item] == true
  end

  -- How many of `item` the pad is asked to keep, when inserters take it off: theirs, and only what's above it is anyone
  -- else's. 0 on a pad nothing unloads.
  function M.pad_keep(pad, item)
    if not unloaded(pad, item) then return 0 end
    local point = pad.get_logistic_point(defines.logistic_member_index.cargo_landing_pad_requester)
    local n = 0
    for _, f in ipairs(point and point.enabled and point.filters or {}) do
      if f.name == item then n = n + (f.count or 0) end
    end
    return n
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
      local n = stock(entry, item, quality) - M.pad_keep(entry.entity, item)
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
    for _, entry in ipairs(open(rec, skip)) do
      n = n + math.max(0, stock(entry, item, quality) - M.pad_keep(entry.entity, item))
    end
    return n
  end
end
