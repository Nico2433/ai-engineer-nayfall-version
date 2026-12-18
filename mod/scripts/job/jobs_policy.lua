-- Job part, policy: the owner's hand-mining rule (HAND_MAX, from_patch), build-order flag, home/fuel notes, small shared helpers.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local state = shared.state
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local triggers = require("scripts.job.triggers")
local sources = require("scripts.knowledge.sources")
local goals = require("scripts.production.goals")
local reach = require("scripts.knowledge.reach")
local jobs_find = require("scripts.job.jobs_find")
local sources_of = jobs_find.sources_of

local P = {}

-- The owner's rule: no hand-mining more than this many of something that comes from an ore patch (ore,
-- coal, stone). More comes from drills: what machines and storage have, or keep-busy's early base built
-- for it first (autopilot's M.starter). Wood, and the build order's own jobs, are exempt.
local HAND_MAX = 10
M.HAND_MAX = HAND_MAX

-- The build order is starting this job (jobs.start with `auto`) or runs it (a step of its job). While a
-- job starts, rec.job is still the one it replaces, so that's decided by who starts it.

local function by_build_order(rec)
  if state.starting_auto ~= nil then return state.starting_auto end
  return rec.job ~= nil and rec.job.auto ~= nil
end

-- Where the engineer's things go (home), else where it stands: what's "near home" for sources.
local home_of = locate.home
M.home_of = home_of

-- What an empty burner `entity` needs, in a job's note: "It needs fuel (coal) to run" (`how` "to run") or
-- "insert coal too" (`how` "too"), naming the fuel this world gives for it (goals.burner_fuel); with none
-- here, the fuel to ask the owner for (Fulgora's stone furnace: coal from Nauvis).
function M.fuel_note(rec, entity, how)
  local e = rec.entity
  local fuel = goals.burner_fuel(entity.prototype, e.surface, e.force, home_of(rec))
  if fuel then return how == "to run" and ("It needs fuel (" .. fuel .. ") to run") or ("insert " .. fuel .. " too") end
  local ask = goals.fuel_ask(entity.prototype, e.surface, e.force, home_of(rec))
  return (how == "to run" and "It needs fuel to run, and " or "") .. "nothing here burns in it yet" ..
    (ask and ("; it " .. ask) or "")
end
-- The drill an order's starter places (autopilot's DRILL, built by M.starter), and the fuel it gets there:
-- goals.burner_fuel for it (coal on Nauvis, peat on Lignumis), nil when nothing here burns in it.
M.STARTER_DRILL = "burner-mining-drill"

function M.starter_fuel(rec)
  local e, place = rec.entity, prototypes.entity[M.STARTER_DRILL]
  return place and goals.burner_fuel(place, e.surface, e.force, home_of(rec)) or nil
end

-- Whether `item` is hand-mined from an ore patch here that the starter's drills could mine instead: exactly
-- what M.starter builds (reach.drilled_here for STARTER_DRILL: the patch near home, the drill makeable and
-- working here; and a fuel here for it), not just trees, rocks or plants. Only the sources hand-mining
-- uses count: gold from Lignumis's stromatolites isn't held to the rule by its deep patch, which only a
-- deep miner reaches; Obsidiax's stone, off rock plants with no patch anywhere, isn't either; nor is a
-- patch only an electric drill or an unfueled burner could mine (the starter couldn't build that).
local function from_patch(item, rec)
  local hand_patch = false
  -- (A by-product only by chance, on average under half what the best sure source gives, isn't a patch for this: Lignumis's
  -- wood off peat, 10% of the time, while trees give 4; sources.by_yield names the good ones.)
  local names = sources_of(item)
  for _, name in ipairs(sources.by_yield(item, names) or names) do
    if prototypes.entity[name].type == "resource" then hand_patch = true; break end
  end
  if not hand_patch then return false end
  local e = rec.entity
  return reach.drilled_here(reach.context(e.force, e.surface, home_of(rec)), item, M.STARTER_DRILL)
    and M.starter_fuel(rec) ~= nil
end
M.from_patch = from_patch

-- Whether hand-mining `count` of `item` breaks the owner's rule above.
local function too_much_by_hand(rec, item, count)
  return count > HAND_MAX and not by_build_order(rec) and from_patch(item, rec)
end
M.too_much_by_hand = too_much_by_hand

-- Big inserts ("fill the chest with wood") mine and deliver in batches, so they're one job.
local INSERT_BATCH = 200

-- Said when fewer items moved than were asked for, so the AI doesn't report the full amount.
local function short_note(done, asked, item, why)
  if asked and done < asked then return "Only " .. done .. " of the " .. asked .. " " .. item .. " asked for: " .. why end
end

-- Small models write "owner" or "me" as the player to give to: that's the owner.
local OWNER_WORDS = {owner = true, ["my owner"] = true, ["your owner"] = true, me = true, you = true, player = true}

local function player_arg(rec, name)
  if type(name) ~= "string" or OWNER_WORDS[name:lower()] then return nil end
  local owner = locate.owner_player(rec)
  if owner and owner.name:lower() == name:lower() then return nil end
  return name
end

-- Hand-craft one of a building, as a player's build would.
local function craft_one(rec, name)
  triggers.update(rec)
  rec.entity.begin_crafting{recipe = name, count = 1, silent = true}
  triggers.update(rec)
  -- The build order's own crafting ends quietly (no crafting_done to wake the AI), unless the AI's is queued too.
  if not rec.crafting then rec.crafting_quiet = by_build_order(rec) or nil end
  rec.crafting = true
end

-- Hand items to the owner, or to another player by name when the map settings let them talk to the
-- engineer: walk up to them (they may be moving) and put the items in their inventory.
-- (Also for a test's stand-in player.)
function M.present(rec, player)
  local character = player and player.connected and (player.character or player)
  if character and character.valid and character.surface == rec.entity.surface then return character end
end

local function receiver(rec, name)
  local player
  if name then
    player = util.find_player(name)
    if not player then util.fail("No player called " .. tostring(name)) end
    if not util.may_use(rec, player) then
      util.fail("You can only give items to your owner and players allowed to talk to you")
    end
  else
    player = locate.owner_player(rec)
  end
  -- (Who is here: their character, or, in the map editor, god, spectator or remote view where they have none, the player themself: it has
  -- a position, a surface and an insert like a character.)
  return M.present(rec, player)
end

P.HAND_MAX = HAND_MAX
P.INSERT_BATCH = INSERT_BATCH
P.by_build_order = by_build_order
P.craft_one = craft_one
P.from_patch = from_patch
P.home_of = home_of
P.player_arg = player_arg
P.receiver = receiver
P.short_note = short_note
P.too_much_by_hand = too_much_by_hand

return P
