-- Everything the mod keeps in the save: each key of `storage`, the one file that writes it, and what it is kept by. When an engineer, a
-- player, a surface, a team or a body goes, its entries go from all of them here (M.forget), and when a surface or a team gets another
-- name they move: nobody keeps a list of his own of what to empty. `check` holds the list (xtask's kept.rs): a key that isn't
-- here fails, and so does a write from another file than the owner.
--
-- To add a key: a line here. After the owner, what it is kept by, level by level:
--   engineer (id), player (index), surface (index), surface_name, force (index), force_name, body (unit number), or * for anything else;
--   several in one text key are written as the key is: "surface|force", "force_name|*";
--   "=engineer": the value itself is the engineer (id or record); "#index=player,surface=surface_name": a list of records, each with
--   those fields. A path with dots goes into the table: "base_supply.far_look"; "*" in it is every entry.
-- `always`: there from the start of a game (as an empty table, or the number given). `mods`, `research`, `engineers`: worked out from what the game has, what is researched or who
-- there is: dropped whole when that changes.
--
-- Where something in the world has to be put back, or more than an entry is to be said or changed, the owner has a function of its own:
-- forget_engineer(rec), forget_surface(index, name), rename_surface(old, new), forget_player(index); listed in events/events_boot.lua, called
-- here before the entries go.
local M = {}

M.KEYS = {
  aggressors = {"core/enemies", "force_name", "force_name"},
  ai_turn = {"net/bridge_app", "engineer", always = true}, -- the tick the AI was last seen in a turn
  app_pairing = {"net/bridge_app", always = true}, -- by app: its pairing's generation, new on every pairing
  apps = {"net/bridge_app", always = true}, -- by app: its owner's player index
  arm_priority = {"combat/gear", "body"},
  worn_roles = {"combat/wear", "body"},
  arm_far = {"combat/defense_arm", "surface force"},
  attack_counts = {"combat/defense_attack"},
  ["attack_counts.at"] = {"combat/defense_attack", "surface:force:*"},
  base_supply = {"job/base_supply", mods = true},
  base_reads = {"core/where", "surface|force", mods = true},
  bases = {"core/where", "surface|force", mods = true},
  ["base_supply.cells"] = {"job/base_supply_view", "surface|force"},
  ["base_supply.far_look"] = {"job/base_supply_view", "engineer", "surface|*"},
  ["base_supply.far_told"] = {"job/base_supply_view", "engineer"},
  ["base_supply.res_sigs"] = {"job/base_supply", "surface"},
  ["base_supply.scans"] = {"job/base_supply_view", "surface|force"},
  blocks = {"production/block_build"},
  blueprint_snap_off = {"job/blueprint_place", "player"},
  bus_refused = {"production/block_goal", "force_name|surface_name|*"},
  built_revs = {"core/util", "force|surface"}, -- moves with every building put up or gone
  cams = {"ui/director", "player", always = true}, -- {body, ...} while /ai-cam follows an engineer
  clear_turrets = {"knowledge/guard_places", "*"}, -- by unit: turrets a clear put down; gone ones leave as the next comes
  chat_follow = {"ui/gui_state", "player"},
  chat_guest = {"crew/roster", "player", "=engineer"}, -- the shared engineer a guest's window shows
  chat_guest_log = {"ui/gui_window"}, -- (0.2.1's)
  chat_hover = {"ui/gui_chat", "player"},
  chat_light = {"ui/gui_chat", "player"},
  chat_log = {"ui/gui_chat", "engineer", always = true},
  chat_quiet = {"ui/gui_state", "player"},
  chat_scroll = {"ui/gui_chat", "player"},
  chat_size = {"ui/gui_window"}, -- (until 0.2.10)
  chat_step = {"ui/gui_window", "player"},
  chat_view = {"ui/gui_tasks", "player"},
  clear_armed = {"ui/gui_chat", "player"},
  compat_obsidiax = {"compat/obsidiax"}, -- by unit number; the helpers go with their building
  craft_order = {"crew/crafts"},
  deaths = {"knowledge/danger", "surface_name"},
  decision_turn = {"core/budget"},
  drill_fed = {"job/jobs_making", "body"},
  drill_ore = {"auto/autopilot_survey", mods = true}, -- by unit number; goes with its drill (core/built.lua)
  engineer_order = {"core/event_queue", engineers = true},
  engineers = {"crew/engineer_body", "engineer", always = true}, -- {id, owner (player index), entity, name, job, ...}
  ["engineers.*.auto_by_surface"] = {"crew/by_planet", "surface_name"},
  ["engineers.*.built_index.on"] = {"core/built", "surface"},
  ["engineers.*.defense_by_surface"] = {"crew/by_planet", "surface_name"},
  ["engineers.*.left_by_surface"] = {"crew/by_planet", "surface_name"},
  event_lost = {"core/event_queue", "engineer"},
  events = {"core/event_queue", "#engineer=engineer", always = true},
  find_index = {"knowledge/index", "surface|force", mods = true},
  fuel_for = {"knowledge/reach", "surface|force|*", mods = true, research = true},
  fuel_items = {"knowledge/fuel", "surface_name|force", mods = true},
  goal_plans = {"production/goals_planning", "engineer", mods = true, research = true}, -- a goal's plan being looked for
  goals = {"knowledge/goals_ledger", "engineer"},
  grants = {"crew/roster", "engineer", "player"},
  guard = {"knowledge/guard_places", "surface:force:*"}, -- the places guarded, and their rings and spending
  guard_gathered = {"knowledge/guard_places", "surface"}, -- where the last groups of the enemy's gathered, and where to
  ground = {"knowledge/index", "surface"},
  ghost_ground = {"production/claims", "surface:*", mods = true}, -- the ghosts of others' plans round a spot, as last looked
  ghosts_marked = {"events/events_boot"}, -- (the one marking of an older save's ghosts is done)
  had_budget = {"knowledge/reach"},
  had_here = {"knowledge/reach", "force|surface|*", mods = true},
  had_open = {"knowledge/reach", "force|surface|*", mods = true},
  hands_off = {"production/goals_supply", "engineer"},
  job_log = {"job/jobs"},
  jobs_from = {"knowledge/milestones"},
  keep_busy = {"auto/autopilot", "engineer", always = true},
  lab_chains = {"production/cells_labs", "force", mods = true},
  last_speaker = {"ui/gui_window"}, -- (0.2.1's)
  layout_index = {"production/goals_index", "surface_name"},
  layout_revs = {"production/goals_index", "surface_name"},
  layout_work = {"production/goals_index"},
  lignumis_silos = {"compat/lignumis"},
  machines = {"production/machine_off"}, -- those that are switched off, by unit number: let go by it as their hold ends
  mark_ticks = {"crew/marks", "engineer"},
  kept_about = {"core/enemies", mods = true}, -- who is about, for a while (enemies.kept)
  ["kept_about.at"] = {"core/enemies", "surface|force|*"},
  new_guns = {"core/enemies"}, -- the worms and turrets an expansion put down of late, for the walks under way (enemies.settled)
  memory_turn = {"crew/memory"},
  milestones = {"knowledge/milestones", "engineer"},
  put_away_marked = {"events/events_boot"}, -- (the one marking of an older save's chests is done)
  put_away_unmarked = {"events/events_boot"}, -- (the one dropping of the marks on chests with a role is done)
  ["milestones.*.records"] = {"knowledge/milestones", "surface_name"},
  mined = {"production/goals_supply", mods = true}, -- (nothing reads it any more)
  models = {"net/bridge_models", always = true}, -- by app: {catalog, active, pending, request}
  model_seq = {"net/bridge_models"},
  msg_tick = {"crew/marks", "engineer"},
  next_engineer = {"crew/engineer_body", always = 1}, -- (an id is never given again)
  offsets = {"production/fluid_line_sites"}, -- by kind of pump
  options = {"crew/engineer_migrate", "player"}, -- (until 0.2.79: {cheats}; moved onto each engineer)
  outlet_epoch = {"production/goals_index", "surface_name"},
  outpost_turn = {"core/budget"},
  ["outpost_turn.q"] = {"core/budget", "#1=engineer:*"},
  outside = {"production/outside"},
  robot_progress = {"job/jobs_ghost_rules"}, -- by logistic network id: the tick its robots last built; old ones dropped
  ["outside.arrivals"] = {"production/outside", "surface|force"},
  ["outside.asked"] = {"production/outside", "engineer|*"},
  ["outside.handed"] = {"production/outside", "surface|force"},
  own_rev = {"job/base_supply_hand"},
  chest_rev = {"core/standing"}, -- moves with every chest built or gone
  own_tags = {"crew/marks", "engineer"},
  pads = {"job/base_supply_pads", mods = true},
  ["pads.lists"] = {"job/base_supply_pads", "surface|force"},
  pair_fails = {"net/bridge_app", "player"},
  pairing = {"net/bridge_app", always = true}, -- by code: {app, tick}
  pairing_seq = {"net/bridge_app"},
  parts = {"knowledge/parts"},
  ["parts.tiles"] = {"knowledge/parts", "surface_name"},
  path_requests = {"crew/motion", "*", "=engineer", always = true},
  pilots = {"crew/vehicle_route"},
  pollution_read = {"auto/pollution"}, -- the tick one was read: one a tick
  pings = {"crew/marks", "engineer", "#index=player,surface=surface_name"},
  placed_pings = {"crew/marks", "#id=engineer,surface=surface_name"},
  put_at = {"core/inventory"}, -- (the last put into a machine or chest: outside.holdings walks them again)
  readings = {"production/group_judge", "engineer", mods = true},
  remove_armed = {"crew/roster", "player"},
  replacing = {"core/built", "surface|*"}, -- an engineer's buildings built over or mined this tick, by surface and spot
  request_points = {"crew/marks", "engineer"},
  request_since = {"crew/marks", "engineer"},
  research_rev = {"knowledge/milestones", "force"},
  sally = {"combat/sally", "surface:force:*"},
  sally_weighed = {"combat/sally"},
  schema = {"crew/engineer_migrate"},
  selected = {"crew/roster", "player", "=engineer"},
  seq = {"core/event_queue", always = 0},
  session = {"events/events_boot"},
  ship_claims = {"crew/ship"}, -- by platform index: {station, holders, ...}
  slot_roles = {"combat/kit_roles", mods = true}, -- (0.2.80's: nothing reads it any more)
  sources = {"knowledge/poles", "surface", mods = true}, -- one power source of each network, kept a while (poles.network_fed)
  sources_counts = {"knowledge/sources", "surface_name|*"},
  sources_open = {"knowledge/sources", mods = true}, -- (old answers to ask again; a surface gone by then is passed over)
  sources_order = {"knowledge/sources", mods = true}, -- (the keys of sources_open, in the order to ask them)
  sources_refresh = {"knowledge/sources"},
  sources_seen = {"knowledge/sources", "surface_name|*"},
  sources_sets = {"knowledge/sources", mods = true}, -- (an older version's)
  standing = {"core/standing", "surface|force", mods = true},
  status = {"ui/gui_chat", "engineer", always = true},
  status_busy = {"ui/gui_chat", "engineer", always = true}, -- "thinking" or "working": the app's word, for the status light
  stir = {"core/util"},
  struck = {"knowledge/struck", "*"}, -- who hit which nest or worm (bodies and players), for helping who it follows
  tasks = {"job/tasks", "engineer"},
  threats = {"core/enemies", "surface_name|*"},
  test_players = {"net/bridge_test_ops"},
  test_world = {"net/bridge_test_ops"},
  tick_budget = {"core/budget"},
  told_broke = {"core/guard", "player", mods = true}, -- what broke that a player has been told of (a new version tells again)
  timelapses = {"ui/director", "player", always = true}, -- {folder, interval, ...} while /ai-timelapse runs
  trigger_progress = {"crew/triggers", "force_name/*"},
  world_dynamic = {"knowledge/world_cache", "force", "surface", "*|engineer", always = true},
  world_rev = {"knowledge/world_cache", "force", always = true}, -- (by surface index in it: it only grows, so no old answer is taken for a new one)
  world_static = {"knowledge/world_cache", "surface", always = true},
}

-- Whether `value` names what goes by `pattern`: `ids` is {kind = id}. Second, with `to`, the value it gets instead.
local function match(value, pattern, ids, to)
  local sep = pattern:match("[|:/ ]")
  if not sep then
    local id = ids[pattern]
    if id == nil then return false end
    if type(value) == "table" then value = value.id end
    return value == id, to and to[pattern]
  end
  if type(value) ~= "string" then return false end
  local hit, at, out = false, 1, {}
  for kind in pattern:gmatch("[^|:/ ]+") do
    if at > #value then return false end
    local stop = value:find(sep, at, true) or #value + 1
    local part = value:sub(at, stop - 1)
    if ids[kind] ~= nil and part == tostring(ids[kind]) then
      hit, part = true, to and to[kind] or part
    end
    out[#out + 1], at = part, stop + 1
  end
  if at <= #value then out[#out + 1] = value:sub(at) end
  return hit, to and table.concat(out, sep)
end

-- The records of list `t` whose fields name what goes.
local function records(t, fields, ids, to)
  local n = 0
  for i = #t, 1, -1 do
    for field, pattern in fields:gmatch("([%w_]+)=([^,]+)") do
      local key = tonumber(field) or field
      local hit, new = match(t[i][key], pattern, ids, to)
      if hit then
        n = n + 1
        if to then t[i][key] = new else table.remove(t, i) break end
      end
    end
  end
  return n
end

local function visit(t, spec, level, ids, to)
  local pattern = spec[level]
  if not pattern or type(t) ~= "table" then return 0 end
  if pattern:sub(1, 1) == "#" then return records(t, pattern:sub(2), ids, to) end
  local n, below, moved = 0, spec[level + 1], nil
  for key, value in pairs(t) do
    local hit, new = match(key, pattern, ids, to)
    if below and below:sub(1, 1) == "=" and not to then hit = hit or match(value, below:sub(2), ids) end
    if hit then
      n = n + 1
      t[key] = nil
      if to then moved = moved or {} moved[new] = value end
    elseif below then
      local inside = visit(value, spec, level + 1, ids, to)
      n = n + inside
      if inside > 0 and next(value) == nil then t[key] = nil end
    end
  end
  for key, value in pairs(moved or {}) do t[key] = value end
  return n
end

-- The tables at `path` ("base_supply.far_look", "engineers.*.auto_by_surface").
local function each(path, fn)
  local function down(t, rest)
    if type(t) ~= "table" then return end
    if not rest then return fn(t) end
    local key, more = rest:match("^([^.]+)%.?(.*)$")
    more = more ~= "" and more or nil
    if key ~= "*" then return down(t[key], more) end
    for _, x in pairs(t) do down(x, more) end
  end
  down(storage, path)
end

local function all(ids, to)
  local n = 0
  for path, spec in pairs(M.KEYS) do
    if spec[2] then each(path, function(t) n = n + visit(t, spec, 2, ids, to) end) end
  end
  return n
end

-- (M.owners: the modules with a function of their own for what goes, in the order they are called: set by events/events_boot.lua, there only.)
local function ask(name, ...)
  for _, owner in ipairs(M.owners) do
    if owner[name] then owner[name](...) end
  end
end

-- `what` changed ("mods", "research", "engineers"): what was worked out from it is dropped.
function M.changed(what)
  for key, spec in pairs(M.KEYS) do
    if spec[what] then storage[key] = nil end
  end
end

-- What is kept by it goes. Each returns how many entries there were.
function M.forget_engineer(rec)
  ask("forget_engineer", rec)
  local n = all({engineer = rec.id})
  M.changed("engineers")
  return n
end

function M.forget_player(index)
  ask("forget_player", index)
  return all({player = index})
end

-- (Deleted, or cleared: what was known of it says nothing about what is there now, and its index is given again.)
function M.forget_surface(index, name)
  ask("forget_surface", index, name)
  return all({surface = index, surface_name = name})
end

function M.forget_body(unit) return all({body = unit}) end

-- A record's fields that hold the name of a surface or a team, wherever they stand in the save.
local FIELDS = {surface_name = {"surface", "auto_at", "died_on", "at", "from"}, force_name = {"force", "died_force"}}

local function rename_fields(kind, old, new)
  local seen, fields = {}, FIELDS[kind]
  local function walk(t)
    if seen[t] then return end
    seen[t] = true
    for _, field in ipairs(fields) do
      if t[field] == old then t[field] = new end
    end
    for _, x in pairs(t) do if type(x) == "table" then walk(x) end end
  end
  walk(storage)
end

function M.rename_surface(old, new)
  rename_fields("surface_name", old, new)
  all({surface_name = old}, {surface_name = new})
  ask("rename_surface", old, new)
end

-- A team became part of another: what was kept for it goes, and what names it (a goal, a farm's tower) names the other.
function M.merge_force(index, name, into)
  rename_fields("force_name", name, into)
  return all({force = index, force_name = name})
end

function M.init()
  for key, spec in pairs(M.KEYS) do
    if spec.always and storage[key] == nil then storage[key] = spec.always == true and {} or spec.always end
  end
end

return M
