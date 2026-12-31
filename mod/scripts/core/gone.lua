-- Names kept in the save of things the game no longer has: their mod was removed or changed. The game raises on such a name wherever it is
-- asked about, so each owner of saved names has a `forget_missing()` (called from the one list in events/events_boot.lua, on every change
-- of mods) that says what becomes of its own. This file only answers whether a name is gone, and finds them in a saved table.
local M = {}

local TABLES = {"item", "entity", "fluid", "recipe", "technology", "equipment", "tile", "space_location"}

-- Whether nothing in the game is called `name`.
function M.is(name)
  for _, kind in ipairs(TABLES) do
    if prototypes[kind][name] then return false end
  end
  return true
end

-- The fields that hold a prototype's name wherever they stand in a goal, a job or a plan, and those that hold a table of them. A field with
-- free text in it ("target", "name") isn't one.
local FIELDS, LISTS = {}, {}
for k in ("item entity recipe machine machine_item fluid out_fluid resource ore drill belt belt_item pole chest inserter fuel furnace product ingredient "
  .. "pipe pump pump_item pump_entity tank_item add_recipe tower seed plant"):gmatch("%S+") do FIELDS[k] = true end
for k in ("machines recipes alternatives kit kit_b awaits lacking harvests"):gmatch("%S+") do LISTS[k] = true end

-- What the mod itself writes in such a field that is no prototype's name: keep-busy's word for a goal's item, and what a ghost order
-- waiting for its drills says it builds.
local OWN_WORDS = {mall = true, ["ghost buildings"] = true}

-- The first gone name in the saved table `t`, at any depth, or nil.
function M.named(t)
  local seen = {}
  local function walk(v, list)
    if seen[v] then return nil end
    seen[v] = true
    for k, x in pairs(v) do
      local found
      if type(x) == "table" then found = walk(x, LISTS[k])
      elseif type(x) == "string" and (list or FIELDS[k]) and not OWN_WORDS[x] and M.is(x) then found = x end
      if found then return found end
    end
  end
  return walk(t)
end

-- Drops from `t` each entry kept under a gone name ({[item] = ...}).
function M.drop_keys(t)
  for name in pairs(t or {}) do
    if type(name) == "string" and M.is(name) then t[name] = nil end
  end
end

-- Drops from `t` each entry that names a gone thing anywhere in it.
function M.drop_naming(t)
  for k, v in pairs(t or {}) do
    if type(v) == "table" and M.named(v) then t[k] = nil end
  end
end

-- A building is kept under `name`, which elsewhere may be anybody's words: so only where it is known to be one. Drops from the
-- saved tables in `t`, at any depth, each entry of a table called `parts` (a part {name = ...}, or its name alone under its tile)
-- and each spot a lab was to stand on whose name is gone: the ground is free again.
local SPOTS = {lab_spot = true, burner_lab = true}
local function gone_part(x, by_tile)
  if type(x) == "table" then return type(x.name) == "string" and M.is(x.name) end
  return by_tile and type(x) == "string" and M.is(x)
end
function M.drop_buildings(t)
  local seen = {}
  local function walk(v)
    if seen[v] then return end
    seen[v] = true
    for k, x in pairs(v) do
      if type(x) == "table" then
        if SPOTS[k] and gone_part(x) then v[k] = nil
        else
          if k == "parts" then
            for i = #x, 1, -1 do
              if gone_part(x[i]) then table.remove(x, i) end
            end
            for key, part in pairs(x) do
              if type(key) == "string" and gone_part(part, true) then x[key] = nil end
            end
          end
          walk(x)
        end
      end
    end
  end
  walk(t)
end

return M
