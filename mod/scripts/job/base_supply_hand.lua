-- base_supply, the hand: whether an engineer may take from a building now (M.may_take, the one answer), and the one place where things
-- leave a building for its pack (M.take_out), which asks it however the building was found. Installed on base_supply's table by
-- base_supply.lua (`install(M, H)`). Another way out of a building than this hand is refused by `check` (xtask, hands.txt).
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local feeders = require("scripts.core.feeders")
local geometry = require("scripts.core.geometry")
local memory = require("scripts.crew.memory")
local standing = require("scripts.core.standing")
local ledger = require("scripts.knowledge.goals_ledger")
local shared = require("scripts.job.jobs_shared")
local by_type = require("scripts.core.built")
local words = require("scripts.words.init")

return function(M, H)
  -- The hand's reasons are codes `take_*`; the short code of one of may_take's or a stay's (a `no`'s), nil for none.
  function M.code(why)
    if why == nil then return nil end
    return why.code:sub(6) -- (every one of them starts with it)
  end
  M.KIT = {code = "take_kit"}
  -- Whether `m` is one of the engineer's own buildings.
  function M.owned(rec, m)
    return m.unit_number ~= nil and by_type.own(rec, m.unit_number)
  end

  -- The chests a player marked for engineer `rec`: {roles = every one with a role in its memory, kit = the kit chests, row = those in a row
  -- with one (the gear is kept in a row of chests), whoever built them}, sets of unit numbers. Kept with the game until its memory changes (memory.lua) or
  -- a chest is built, mined or destroyed anywhere (standing.chest_rev); MARKS at most, for a script that moves one without saying so.
  local MARKS = 36000
  local function marked(rec)
    local k, m, rev = rec.marked, rec.memory, standing.chest_rev()
    if k and k.row and k.of == m and k.rev == rev and game.tick - k.tick < MARKS then return k end
    k = {tick = game.tick, of = m, rev = rev, roles = {}, kit = {}, row = {}}
    local rows = {}
    for _, c in ipairs(m and m.chests or {}) do
      if c.entity and c.entity.valid then
        k.roles[c.entity.unit_number] = true
        if c.role == "kit" then k.kit[c.entity.unit_number], rows[#rows + 1] = true, c.entity end
      end
    end
    for _, c in ipairs(rows) do
      if not k.row[c.unit_number] then -- (two kit chests in one row: looked at once)
        for _, g in ipairs(shared.facade.chest_group(c)) do k.row[g.unit_number] = true end
      end
    end
    rec.marked = k
    return k
  end

  -- What goals reserve now, where `m` stands; once for a whole look.
  local function reserving(m, look)
    if not look then return M.reservations(m.surface, true) end
    look.res = look.res or M.reservations(m.surface, true)
    return look.res
  end


  -- Whether the chest with number `unit` is kept for arming `rec`: a kit chest of its, or one in the row without another role of its, but for
  -- what it built there itself (its mall's and storage chests touch each other too).
  local function kit(rec, unit)
    local k = marked(rec)
    return k.kit[unit] == true or k.row[unit] == true and not k.roles[unit] and not by_type.own(rec, unit)
  end

  -- Whether `m` is a kit chest of the engineer's, its row included: kept for arming. THE one answer.
  function M.kit(rec, m)
    return containers.is_chest(m.type) and kit(rec, m.unit_number)
  end

  -- Whether the building with number `unit` (`chest`: it is one) is another engineer's. A player's mark says whose a chest is, whoever built it
  -- (marked for both, it is both's); then who built it; then the row of a kit chest it stands in.
  local function anothers(rec, unit, chest)
    if chest and marked(rec).roles[unit] then return false end
    local mine, theirs, row = by_type.own(rec, unit), false, false
    if mine and not chest then return false end
    for _, id in ipairs(util.engineer_order()) do
      local other = storage.engineers[id]
      if other ~= rec then
        local k = chest and other.memory and marked(other)
        if k and k.roles[unit] then return true end
        theirs, row = theirs or by_type.own(other, unit), row or k and kit(other, unit)
      end
    end
    return not mine and (theirs or row and not kit(rec, unit)) or false
  end

  -- The same for an entity: never collected as the base's by this one, with using the base off or on. (A landing pad is the force's,
  -- whoever set it.)
  function M.siblings(rec, m)
    return m.unit_number ~= nil and m.type ~= "cargo-landing-pad" and anothers(rec, m.unit_number, containers.is_chest(m.type))
  end

  -- Whether the hand refused `rec` this building on its last trip and still would (`rec.hand_refused`: by unit number, what it was taken for). It opens
  -- again once the answer is another one: a mark, a goal or the setting changed.
  function M.refused(rec, m)
    local no = rec.hand_refused and rec.hand_refused[m.unit_number]
    if not no then return false end
    if not M.may_take(rec, m, no.as, nil, no.item) then return true end
    rec.hand_refused[m.unit_number] = nil
    return false
  end

  -- Whether `rec`'s own work leaves chest `m` out of the places it plans trips to: the hand would refuse it there (another engineer's, its own
  -- kit chest, or refused on the last trip). What it built is still its own to look after.
  function M.barred(rec, m)
    return M.siblings(rec, m) or M.kit(rec, m) or M.refused(rec, m)
  end

  -- Whether an entry of the scan isn't for this engineer to find, and why: another's, or its own kit chest; so is the belt tile that waits for one.
  function H.not_for(rec, entry)
    if entry.entity.valid and memory.told_no(rec, entry.entity) then return true, {code = "take_told_no"} end
    if entry.kind == "pad" then return false end
    local chest = entry.kind == "chest"
    if anothers(rec, entry.unit, chest) then return true, {code = "take_anothers"} end
    if chest and kit(rec, entry.unit) then return true, {code = "take_kit"} end
    local into = entry.chest and entry.chest.valid and entry.chest.unit_number
    if into and anothers(rec, into, true) then return true, {code = "take_anothers"} end
    return into and kit(rec, into) or false, {code = "take_kit"}
  end

  -- Whether `m` is the engineer's own or a chest given to it (jobs_chests: remembered, or shown for this request).
  function M.its_own(rec, m)
    return M.owned(rec, m) and not M.siblings(rec, m) or shared.facade.given(rec, m)
  end

  -- Whether engineer `rec` may take things out of `m` now: true, or nil and why not. `as` says what for:
  --   nil      it gathers what an order or a need lacks: its own (no goal's machine, no line's fuel chest) and what it was given;
  --   "work"   a planned step of its own work, at a building it named itself: any of its own;
  --   "gear"   the same for arming, turrets and the like: the kit chest too;
  --   "asked"  somebody asked for it at that very spot.
  -- The force's production, with the map setting on, comes after those in every case (H.source). `look`: a table of the caller's for one look
  -- over many buildings: what is the same for all of them (what goals reserve, the request's points) is read once. `item`: what it would take.
  -- Third result: what it is as a source, when it may as one of the force's production.
  function M.may_take(rec, m, as, look, item)
    local e = rec.entity
    if not (m and m.valid) then return nil, {code = "take_gone"} end
    if m.surface ~= e.surface then return nil, {code = "take_off_surface"} end
    if m.force ~= e.force then
      -- (The map's own containers: a wreck's, a crash site's.)
      if as and m.force.name == "neutral" and containers.is_chest(m.type) then return true end
      return nil, {code = "take_other_force"}
    end
    if as == "asked" then return true end
    local role = memory.role_of(rec, m)
    if containers.hands_off(m) and not role then return nil, {code = "take_hands_off"} end
    if as ~= "gear" and rec.job and rec.job.auto and M.kit(rec, m) then return nil, {code = "take_kit"} end
    if role then return true end
    if M.owned(rec, m) and not M.siblings(rec, m) then
      -- (Its own too: what a chest asks the robots for is for what it feeds. A point of the request gives it all the same, as a role does.)
      if containers.asks(m) and not shared.facade.given(rec, m, look) then return nil, {code = "take_requested"} end
      if as then return true end
      if ledger.fuel_chest(m) then return nil, {code = "take_fuel"} end
      if not containers.is_chest(m.type) and M.reserved(m, reserving(m, look)) and not shared.facade.given(rec, m, look) then return nil, {code = "take_reserved"} end
      return true
    end
    if shared.facade.given(rec, m, look) then return true end
    if M.siblings(rec, m) then return nil, {code = "take_anothers"} end
    if not M.on() then return nil, {code = "take_not_given"} end
    local entry, why = H.source(rec, m, nil, look, item)
    return entry ~= nil or nil, why, entry
  end

  -- With the setting on, how many of the `have` of `item` in `m` stay there for what draws on that chest (nil: nothing does), and why: that is
  -- settled, nobody is asked for it. And whether `rec` may take from `m`.
  function M.stays(rec, m, item, have, look)
    local ok, why, entry = M.may_take(rec, m, nil, look, item)
    if why and why.code == "take_feeds" then return have, why, ok end
    return entry and entry.drawn and math.min(have, H.keep(entry, item, have)) or nil, {code = "take_kept"}, ok
  end

  -- Whether `m` is a place it may take from at any time: its own, given for good (a role, a remembered place) or the force's production with the
  -- setting on; false for what only a point of this request gives it.
  function M.lasting(rec, m)
    return M.owned(rec, m) and not M.siblings(rec, m) or M.may_take(rec, m, nil, {lasting = true}) == true
  end

  -- Why `rec` doesn't take from `m` by itself, with what would let it, or nil when it may. THE one text for both: a ping gives it any building of
  -- the force but a belt line's fuel and a rocket's hold; the map setting only what the base's production fills. After it its two halves: why
  -- not, and what would let it (nil: nothing), for who says the second once for many; then the code of why not, and whether the map setting
  -- would allow it.
  function M.left_alone(rec, m, look, item)
    local ok, reason = M.may_take(rec, m, nil, look, item)
    if ok then return nil end
    local code, why = M.code(reason), nil
    local off, setting = code == "not_given", nil
    -- (A landing pad, a wagon: no ping gives it, but it may be taken from at its spot when asked.)
    local ping, way = shared.facade.pingable(m), nil
    if off or not ping then
      why = words.say({code = "not_mine_to_take", ping = ping})
      setting = off and H.source(rec, m, nil, look, item) and true or nil
      way = (ping and "ping it" or "call take at its x, y") ..
        (setting and ", or turn on \"Take from the force's production\" in the map settings" or "")
    else
      why = words.say(reason)
      if code == "anothers" or code == "reserved" or code == "storage" or code == "requested" then way = "ping it if I may" end
    end
    return why .. (way and ": " .. way or ""), why, way, code, setting
  end

  -- What `m` is as a source of the force's production that `rec` may take from now (an entry of the scan, read afresh), or nil and why not. THE one
  -- question about production: the look over the surface (M.far), the errand beside it (M.withdraw) and may_take ask it. Its own and what
  -- it was given it takes by the hand above, never as production. `drill`: the one that fills a belt taken from; `item`: what would be taken.
  function H.source(rec, m, drill, look, item)
    if ledger.fuel_chest(m) then return nil, {code = "take_fuel"} end
    if containers.hands_off(m) then return nil, {code = "take_hands_off"} end
    if containers.asks(m) then return nil, {code = "take_requested"} end
    if m.type ~= "cargo-landing-pad" and M.siblings(rec, m) then return nil, {code = "take_anothers"} end
    local entry = H.classify(drill or m)
    if not entry then return nil, {code = "take_storage"} end
    local no, why = H.not_for(rec, entry)
    if no then return nil, why end
    if H.entry_reserved(entry, reserving(m, look), true) then return nil, {code = "take_reserved"} end
    if item and H.feeds(entry, item) then return nil, {code = "take_feeds"} end
    return entry
  end

  -- Every chest of the engineer's own, however far, and every chest it was given, on its surface, that holds `item` and may be taken
  -- from (no line's fuel chest), by unit number: what counts and carries stock lying about (research's packs, the cells').
  function M.chests_holding(rec, item)
    local surface, out, seen = rec.entity.surface, {}, {}
    local function add(c)
      if c.valid and not seen[c.unit_number] and c.surface == surface and c.get_item_count(item) > 0 then
        seen[c.unit_number] = true
        if not ledger.fuel_chest(c) and not M.barred(rec, c) and M.may_take(rec, c, "work") then out[#out + 1] = c end
      end
    end
    for _, type in ipairs(containers.CHEST_TYPES) do
      for _, c in pairs(by_type.of(rec, type)) do add(c) end
    end
    for _, c in ipairs(shared.facade.given_chests(rec)) do add(c) end
    table.sort(out, function(a, b) return a.unit_number < b.unit_number end) -- (not pairs order: it decides what is taken first)
    return out
  end

  -- Moves up to `count` of `item` out of building `m` into the engineer's pack, each item's state kept (a machine's output first,
  -- util.move_from); returns how many, and when it may not (M.may_take) 0 and why: whoever found the building should not have, so the
  -- game's log has it too (the tests fail on that).
  function M.take_out(rec, m, item, count, quality, as)
    if count <= 0 then return 0 end
    local ok, why, entry = M.may_take(rec, m, as, nil, item)
    if not ok then
      -- (Not gone to again before that changes: M.barred. What is gone since is dropped.)
      local kept = {}
      for unit, no in pairs(rec.hand_refused or {}) do if no.entity.valid then kept[unit] = no end end
      if m.valid and m.unit_number then kept[m.unit_number] = {entity = m, as = as, item = item} end
      rec.hand_refused = kept
      util.unexpected("taking " .. item .. " from the " .. (m.valid and (m.name .. " at " .. geometry.short_text(m.position)) or "building"), words.say(why))
      return 0, why
    end
    local drawn, key, have = entry and entry.drawn, H.item_key(item, quality), nil
    if entry and (drawn or m.type == "logistic-container") then
      quality = quality or "normal"
      have = m.get_item_count{name = item, quality = quality} - containers.promised(m, item, quality)
      count = math.min(count, have - (drawn and H.keep(entry, key, have) or 0))
      if count <= 0 then return 0, {code = "take_kept"} end
    end
    -- (Its own and given chests too: what was taken counts against their share the next time, as a source's does.)
    local arms, loaders = {}, {}
    if not entry and containers.is_chest(m.type) then arms, loaders = feeders.taking(m) end
    if arms[1] or loaders[1] then
      entry, drawn, quality = {unit = m.unit_number, entity = m, drawn = true}, true, quality or "normal"
      have = m.get_item_count{name = item, quality = quality}
    end
    storage.own_rev = (storage.own_rev or 0) + 1 -- (what the own tier's kept answers say is out of date)
    local moved = util.move_from(m, rec.entity.get_main_inventory(), item, quality, count)
    if drawn then H.drew(entry, key, have, moved) end
    if moved > 0 then M.taken(rec, m, item, quality) end
    return moved
  end

  -- The same for a source of the force's production, `entry` just read by H.source: withdraw's.
  function H.draw(rec, entry, item, quality, count)
    if count <= 0 then return 0 end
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
