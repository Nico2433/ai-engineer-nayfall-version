-- base_supply, the hand: whether an engineer may take from a building now (M.may_take, the one answer), and the one place where things
-- leave a building for its pack (M.take_out), which asks it however the building was found. Installed on base_supply's table by
-- base_supply.lua (`install(M, H)`). Another way out of a building than this hand is refused by `check` (xtask, hands.txt).
local drills = require("scripts.core.drills")
local sources = require("scripts.knowledge.sources")
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local geometry = require("scripts.core.geometry")
local memory = require("scripts.crew.memory")
local ledger = require("scripts.production.goals_ledger")
local shared = require("scripts.job.jobs_shared")
local by_type = require("scripts.core.built")

return function(M, H)
  -- Whether `m` is one of the engineer's own buildings.
  function M.owned(rec, m)
    return m.unit_number ~= nil and (rec.built or {})[m.unit_number] == m
  end

  -- Whether `m` is a building of another engineer (any record's `built` but `rec`'s): its private stock, never collected as
  -- the base's by this one, with using the base off or on.
  function M.siblings(rec, m)
    local unit = m.unit_number
    if unit == nil then return false end
    for _, id in ipairs(util.engineer_order()) do
      local other = storage.engineers[id]
      if other ~= rec and (other.built or {})[unit] == m then return true end
    end
    return false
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
  -- The force's production, with the map setting on and by the rules above, comes after those in every case.
  function M.may_take(rec, m, as)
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
    if role == "kit" and as ~= "gear" and rec.job and rec.job.auto then return nil, "the kit chest is kept for arming" end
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
    if not H.classify(m) then return nil, "nothing of the base's fills it, or something takes from it" end
    return true
  end

  -- Every chest of the engineer's own, however far, and every chest it was given, on its surface, that holds `item` and may be taken
  -- from (no line's fuel chest), by unit number: what counts and carries stock lying about (research's packs, the cells').
  function M.chests_holding(rec, item)
    local surface, out, seen = rec.entity.surface, {}, {}
    local function add(c)
      if c.valid and not seen[c.unit_number] and c.surface == surface and c.get_item_count(item) > 0 then
        seen[c.unit_number] = true
        if not ledger.fuel_chest(c) and M.may_take(rec, c, "work") then out[#out + 1] = c end
      end
    end
    for _, type in ipairs(containers.CHEST_TYPES) do
      for _, c in pairs(by_type.of(rec, type)) do add(c) end
    end
    for _, c in ipairs(shared.facade.given_chests(rec)) do add(c) end
    table.sort(out, function(a, b) return a.unit_number < b.unit_number end) -- (not pairs order: it decides what is taken first)
    return out
  end

  -- What else its drills dropped in a chest of its own comes along with one of their products, whoever takes it: left behind,
  -- the chest fills with it and the drill stops.
  local function along(rec, chest, item)
    if not (chest.valid and containers.is_chest(chest.type) and M.owned(rec, chest)) then return end
    local ores = {}
    for _, drill in ipairs(drills.feeders(chest)) do
      local ore = drills.ore_under(drill)
      if ore then ores[#ores + 1] = ore.name end
    end
    local function dropped(name)
      for _, ore in ipairs(ores) do
        if sources.yield(ore, name) > 0 then return true end
      end
      return false
    end
    if not dropped(item) then return end
    local main = rec.entity.get_main_inventory()
    for _, x in ipairs(chest.get_inventory(defines.inventory.chest).get_contents()) do
      if x.name ~= item and dropped(x.name) then util.move_from(chest, main, x.name, x.quality, x.count) end
    end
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
    local moved = util.move_from(m, rec.entity.get_main_inventory(), item, quality, count)
    if moved > 0 then along(rec, m, item) end
    return moved
  end
end
