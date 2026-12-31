-- Which enemy comes first, and whether one can bite already: threat's (`threat.priority`, `threat.can_bite`, `threat.worn`).
-- (A part of scripts.knowledge.threat, which names the whole.)
local gunproto = require("scripts.core.gun_proto")
local enemies = require("scripts.core.enemies")

return function(M)

---------------------------------------------------------------------------
-- Which roaming enemy comes first: the one owner of that score (on foot, from a vehicle's seat, while clearing).

local KEEP = 1.3        -- a new target or gun must be this much better than the one held
local KEEP_TICKS = 45   -- held at least this long
M.KEEP, M.KEEP_TICKS = KEEP, KEEP_TICKS

-- What `e` is hit through: the vehicle's own resistances from a seat, else those of the armor worn.
function M.worn(e)
  local v = e.vehicle
  if v then return M.resistances(v.prototype) end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  return armor.valid_for_read and M.resistances(armor.prototype) or {}
end

-- How far an enemy of a kind reaches, and how fast it comes (tiles a tick).
local function kind_of(proto)
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  return {reach = ok and ap and ap.range or 1, speed = math.max(proto.speed or 0.2, 0.02)}
end
-- Within its own reach of `d` tiles away, plus what it covers while a round takes (`round` seconds, nil: one).
local function can_bite(d, k, round) return d <= k.reach + k.speed * 60 * (round or 1) end
-- "Can `en` bite whoever stands at `at` before a round of ours is through?": the one question of it (the engineer, who it follows).
function M.can_bite(en, at, round)
  local dx, dy = en.position.x - at.x, en.position.y - at.y
  return can_bite(math.sqrt(dx * dx + dy * dy), kind_of(en.prototype), round)
end

-- The farthest off any kind could be and still answer yes (a round: a second at most), so how wide a search for one goes. A fact
-- of the prototypes, worked out once; 13: what a kind with neither said has.
local farthest
function M.bite_range()
  if not farthest then
    farthest = 13
    for _, t in ipairs(enemies.ROAMING_TYPES) do
      for _, proto in pairs(prototypes.get_entity_filtered{{filter = "type", type = t}}) do -- (a maximum: the order is no matter)
        local k = kind_of(proto)
        farthest = math.max(farthest, k.reach + k.speed * 60)
      end
    end
  end
  return farthest
end

-- Which of two that score alike: the one already aimed at (no turning, no shot lost), then the nearer, then the older.
local function wins(a, ad, b, bd, aimed)
  if a == aimed or b == aimed then return a == aimed end
  if ad ~= bd then return ad < bd end
  return (a.unit_number or 0) < (b.unit_number or 0)
end

-- Of `list` (units), the one that matters most to a body with `resist` at `at`: what it deals it a second plus a share of its health
-- (a thing that takes long to kill), over how soon it is on it. `held` ({target, tick}: the one chosen, and when) is kept for
-- KEEP_TICKS unless another is clearly better. `range`: only those that near. Also returns the best one, held or not.
-- One that can bite now (M.can_bite, with the `round` seconds a round takes) comes before any that can't yet; among those, the one
-- whose bite is soonest off: what it deals a second over the health it has left.
-- (What a unit deals is worked out once a kind a call: 200 biters are a handful of kinds.)
function M.priority(list, at, resist, held, range, round)
  local kinds = {}
  local holding = held and held.target and held.target.valid and game.tick - held.tick < KEEP_TICKS and held.target
  local best, best_score, best_bites, best_d, kept, kept_bites
  local aimed = held and held.target and held.target.valid and held.target
  for _, en in ipairs(list) do
    local p = en.position
    local dx, dy = p.x - at.x, p.y - at.y
    local d = math.sqrt(dx * dx + dy * dy)
    if not range or d <= range then
      local name = en.name
      local k = kinds[name]
      if not k then
        local proto = en.prototype
        k = kind_of(proto)
        k.dps = M.unit_dps(proto, resist, true)
        kinds[name] = k
      end
      local score = (k.dps + 0.05 * en.health) / (1 + math.max(d - k.reach, 0) / k.speed / 60 / 4)
      local bites = can_bite(d, k, round)
      if bites then score = k.dps / math.max(en.health, 1) end
      if not best_score or (bites and not best_bites)
          or (bites == best_bites and (score > best_score or (score == best_score and wins(en, d, best, best_d, aimed)))) then
        best, best_score, best_bites, best_d = en, score, bites, d
      end
      if holding and en == holding then kept, kept_bites = score, bites end
    end
  end
  if kept and kept_bites == best_bites and kept * KEEP >= best_score then return holding, best end
  return best, best
end

end
