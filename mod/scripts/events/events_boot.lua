-- Storage set-up, on_init and on_configuration_changed (split out of control.lua; each event is registered once, in one file: a later registration replaces the earlier).
local parts = require("scripts.production.parts")
local warm = require("scripts.knowledge.warm")
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local bridge = require("scripts.net.bridge")
local gui = require("scripts.ui.gui")
local goals = require("scripts.production.goals")
local memory = require("scripts.crew.memory")
local world = require("scripts.knowledge.world")
local milestones = require("scripts.auto.milestones")
local index = require("scripts.production.index")
local tasks = require("scripts.job.tasks")

-- Who keeps names of items, ores, recipes, technologies or planets in the save. After a change of mods each says what becomes of its own that
-- the game no longer has (core/gone.lua): the game raises on such a name wherever it is asked about, at every load. A module that starts
-- keeping names gets a `forget_missing()` and a line here; the migration suite's `gone` case shows what was forgotten. In this order: a job
-- ends before the goal it works for is blocked, and goals before what is chosen from them.
local KEEP_NAMES = {
  require("scripts.job.jobs"),
  require("scripts.job.crafts"),
  goals,
  require("scripts.production.outside"),
  memory,
  milestones,
  require("scripts.combat.kit_stock"),
  require("scripts.auto.autopilot"),
}

local function init_storage()
  storage.seq = storage.seq or 0
  storage.events = storage.events or {}
  storage.apps = storage.apps or {}            -- app id -> owner player index
  storage.pairing = storage.pairing or {}      -- code -> {app, tick}
  storage.engineers = storage.engineers or {}  -- engineer id -> {id, owner (player index), entity, name, job, ...} (engineer.lua)
  storage.next_engineer = storage.next_engineer or 1 -- the next engineer id (monotonic, never recycled)
  storage.path_requests = storage.path_requests or {}
  storage.chat_log = storage.chat_log or {}
  storage.status = storage.status or {}
  storage.keep_busy = storage.keep_busy or {} -- engineer id -> true
  storage.options = storage.options or {}     -- owner player index -> {cheats}, from the app's poll
  storage.models = storage.models or {}       -- app id -> {catalog, active, pending, request} (bridge.lua, protocol 5)
  storage.app_pairing = storage.app_pairing or {} -- app id -> pairing generation (bridge.lua), new on every pairing
  storage.ai_turn = storage.ai_turn or {}     -- engineer id -> tick the AI was last seen in a turn
  storage.cams = storage.cams or {}           -- player index -> {body, ...} while /ai-cam follows the engineer
  storage.timelapses = storage.timelapses or {} -- player index -> {folder, interval, ...} while /ai-timelapse runs
  -- The world profile's caches and revisions (world.lua), and reach.fuel_for's answers.
  storage.world_static = storage.world_static or {}   -- surface index -> static facts
  storage.world_dynamic = storage.world_dynamic or {} -- force index -> surface index -> center "|" owner -> {dynamic, status, till, stale}
  storage.world_rev = storage.world_rev or {}         -- force index -> surface index -> revision
  storage.fuel_for = storage.fuel_for or {}           -- surface|force|machine|center -> {fuel, till}
  -- Identifies this save to the app, which keeps one conversation per save.
  storage.session = storage.session or string.format("%x-%x", game.surfaces[1].map_gen_settings.seed or 0, game.tick)
end

-- The prototype memos are made while the save loads (knowledge/warm.lua): nothing in `storage` or the game.
script.on_load(warm.load)

script.on_init(function()
  init_storage()
  storage.jobs_from = game.tick + milestones.WARM_TICKS
  storage.schema = engineer.SCHEMA -- (a new game needs no migration)
  index.list_ground()
end)
script.on_configuration_changed(function(data)
  local own = data.mod_changes[script.mod_name]
  storage.had_here, storage.had_open = nil, nil -- (what can be had, asked again)
  init_storage()
  storage.jobs_from = game.tick + milestones.WARM_TICKS
  bridge.migrate_models() -- (the app's active model is its default now)
  engineer.migrate() -- first: the GUI and goal migrations and everything after address engineers by id
  gui.migrate()
  goals.migrate(own and own.old_version)
  tasks.migrate()
  memory.migrate() -- (the [Memory] text lists several chests of a role on one line)
  -- Prototypes may have changed: cached world facts and fuels are worked out again.
  world.reset()
  storage.fuel_for = {}
  storage.base_supply = nil -- (its cache layout changed: scanned again)
  storage.pads = nil
  storage.sources_sets = nil -- (an older version's cache)
  storage.fuel_items = {} -- (goals.fuel_item's per-surface default)
  storage.mined = nil -- (from before goals_supply.lua: nothing reads it)
  storage.find_index = nil -- (a reading under way had another shape)
  storage.lab_chains, storage.slot_roles = nil, nil -- (read again)
  storage.readings = nil -- (one under way holds the recipes and machines of before: asked again, it starts over)
  index.list_ground()
  for _, owner in ipairs(KEEP_NAMES) do owner.forget_missing() end
  -- Engineers from before they started with the kit and armed; labels redrawn in the current style.
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    engineer.give_kit(rec); engineer.arm(rec); engineer.decorate(rec)
    if rec.auto then rec.auto.opening = nil end -- (mods changed: whether the fixed opening can be built here is asked again)
  end
  parts.adopt_saved() -- (after the goals' own migrations)
end)
