-- base_supply, the hand: whether an engineer may take from a building now (M.may_take, the one answer), and the one place where things
-- leave a building for its pack (M.take_out), which asks it however the building was found. Installed on base_supply's table by
-- base_supply.lua (`install(M, H)`). Another way out of a building than this hand is refused by `check` (xtask, hands.txt).
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local geometry = require("scripts.core.geometry")
local memory = require("scripts.crew.memory")
local ledger = require("scripts.production.goals_ledger")
local shared = require("scripts.job.jobs_shared")

return function(M, H)
  -- Whether `m` is one of the engineer's own buildings.
  function M.owned(rec, m)
    return m.unit_number ~= nil and (rec.built or {})[m.unit_number] == m
  end

  -- The chests a player marked for engineer `rec`: {roles = every one with a role in its memory, kit = the kit chests and the row they
  -- stand in (the gear is kept in a row of chests)}, sets of unit numbers. Of the row not what has another role, nor what it built itself.
  -- Worked out once a tick, and again when its memory changes (memory.lua).
  local function marked(rec)
    local k, m = rec.marked, rec.memory
    if k and k.tick == game.tick and k.of == m then return k end
    k = {tick = game.tick, of = m, roles = {}, kit = {}}
    local rows = {}
    for _, c in ipairs(m and m.chests or {}) do
      if c.entity and c.entity.valid then
        k.roles[c.entity.unit_number] = true
        if c.role == "kit" then k.kit[c.entity.unit_number], rows[#rows + 1] = true, c.entity end
      end
    end
    for _, c in ipairs(rows) do
      for _, g in ipairs(shared.facade.chest_group(c)) do
        if not k.roles[g.unit_number] and not M.owned(rec, g) then k.kit[g.unit_number] = true end
      end
    end
    rec.marked = k
    return k
  end

  -- Whether `m` is a kit chest of the engineer's, its row included: kept for arming. THE one answer.
  function M.kit(rec, m)
    return containers.is_chest(m.type) and marked(rec).kit[m.unit_number] == true
  end

  -- Whether the building with number `unit` (`chest`: it is one) is another engineer's: what it built, and the chests a player marked
  -- for it. What this one built or was given a role for is its own, whoever else has it too.
  local function anothers(rec, unit, chest)
    if (rec.built or {})[unit] or chest and marked(rec).roles[unit] then return false end
    for _, id in ipairs(util.engineer_order()) do
      local other = storage.engineers[id]
      if other ~= rec then
        if (other.built or {})[unit] then return true end
        local k = chest and other.memory and marked(other)
        if k and (k.roles[unit] or k.kit[unit]) then return true end
      end
    end
    return false
  end

  -- The same for an entity: never collected as the base's by this one, with using the base off or on. (A landing pad is the force's,
  -- whoever set it.)
  function M.siblings(rec, m)
    return m.unit_number ~= nil and m.type ~= "cargo-landing-pad" and anothers(rec, m.unit_number, containers.is_chest(m.type))
  end

  -- Whether an entry of the scan isn't for this engineer to find: another's, or its own kit chest.
  function H.not_for(rec, entry)
    local chest = entry.kind == "chest"
    return entry.kind ~= "pad" and (anothers(rec, entry.unit, chest) or chest and marked(rec).kit[entry.unit] == true)
  end

  -- Whether `m` is the engineer's own or a chest given to it (jobs_chests: remembered, or shown for this request).
  function M.its_own(rec, m)
    return M.owned(rec, m) or shared.facade.given(rec, m)
  end

  -- Whether engineer `rec` may take things out of `m` now: true, or nil and why not. `as` says what for:
  --   nil      it gathers what an order or a need lacks: its own (no goal's machine, no line's fuel chest) and what it was given;
  --   "work"   a planned step of its own work, at a building it named itself: any of its own;
  --   "gear"   the same for arming, turrets and the like: the kit chest too;
  --   "asked"  somebody asked for it at that very spot.
  -- The force's production, with the map setting on and by the rules above, comes after those in every case. `entry`: what `m` is as a
  -- source, when the caller has just read that (withdraw: a belt is one by the drill that fills it).
  function M.may_take(rec, m, as, entry)
    local e = rec.entity
    if not (m and m.valid) then return nil, "it is gone" end
    if m.surface ~= e.surface then return nil, "it is on another surface" end
    if m.force ~= e.force then
      -- (The map's own containers: a wreck's, a crash site's.)
      if as and m.force.name == "neutral" and containers.is_chest(m.type) then return true end
      return nil, "it is another force's"
    end
    if as == "asked" then return true end
    local role = memory.role_of(rec, m)
    if containers.hands_off(m) and not role then return nil, "it is for its owner to load and empty" end
    if as ~= "gear" and rec.job and rec.job.auto and M.kit(rec, m) then return nil, "the kit chest is kept for arming" end
    if role then return true end
    if M.owned(rec, m) then
      if as then return true end
      if ledger.fuel_chest(m) then return nil, "it holds a belt line's fuel" end
      if not containers.is_chest(m.type) and M.reserved(m, M.reservations(m.surface, true)) then return nil, "a goal reserves it" end
      return true
    end
    if shared.facade.given(rec, m) then return true end
    if M.siblings(rec, m) then return nil, "it is another engineer's" end
    if ledger.fuel_chest(m) then return nil, "it holds a belt line's fuel" end
    if not M.on() then return nil, "it is neither the engineer's own nor given to it, and " .. M.OFF_SAID end
    if M.reserved(m, M.reservations(m.surface, true)) then return nil, "a goal reserves it" end
    if not (entry or H.classify(m)) then return nil, "nothing of the base's fills it, or something takes from it" end
    return true
  end

  -- Moves up to `count` of `item` out of building `m` into the engineer's pack, each item's state kept (a machine's output first,
  -- util.move_from); returns how many, and when it may not (M.may_take) 0 and why: whoever found the building should not have, so the
  -- game's log has it too (the tests fail on that).
  function M.take_out(rec, m, item, count, quality, as)
    if count <= 0 then return 0 end
    local ok, why = M.may_take(rec, m, as)
    if not ok then
      util.unexpected("taking " .. item .. " from the " .. (m.valid and (m.name .. " at " .. geometry.short_text(m.position)) or "building"), why)
      return 0, why
    end
    storage.own_rev = (storage.own_rev or 0) + 1 -- (what the own tier's kept answers say is out of date)
    return util.move_from(m, rec.entity.get_main_inventory(), item, quality, count)
  end

  -- The same for a source of the force's production (an entry of the scan, read again beside it): withdraw's.
  function H.draw(rec, entry, item, quality, count)
    if count <= 0 then return 0 end
    local ok, why = M.may_take(rec, entry.entity, nil, entry)
    if not ok then return 0, why end
    local main, got = rec.entity.get_main_inventory(), 0
    if entry.kind ~= "belt" and entry.kind ~= "line" then return util.move_items(H.inventory_of(entry), main, item, quality, count) end
    local id = {name = item, quality = quality}
    H.lanes(entry, function(line)
      local most = entry.kind == "line" and math.floor(line.get_item_count(id) / 2) or count
      if got < count then got = got + util.move_off_line(line, main, item, quality, math.min(most, count - got)) end
    end)
    return got
  end

  -- Up to `count` of `item` off one belt tile, as much as fits; 0 off one it may not take from.
  function M.take_off(rec, tile, item, count, as)
    local main, got = rec.entity.get_main_inventory(), 0
    for l = 1, M.may_take(rec, tile, as) and tile.get_max_transport_line_index() or 0 do
      local line = tile.get_transport_line(l)
      local n = math.min(line.get_item_count(item), count - got)
      -- (The belt's own stacks, each item's state kept; what doesn't fit stays on the belt.)
      if n > 0 and main.can_insert{name = item, count = n} then got = got + util.move_off_line(line, main, item, nil, n) end
    end
    return got
  end
end
