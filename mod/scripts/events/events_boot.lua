-- Storage set-up, on_init and on_configuration_changed (split out of control.lua; each event is registered once, in one file: a later registration replaces the earlier).
local guard = require("scripts.core.guard")
local stash = require("scripts.production.stash")
local kept = require("scripts.core.kept")
local parts = require("scripts.knowledge.parts")
local claims = require("scripts.production.claims")
local warm = require("scripts.knowledge.warm")
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
local bridge = require("scripts.net.bridge")
local gui = require("scripts.ui.gui")
local goals = require("scripts.production.goals")
local memory = require("scripts.crew.memory")
local world = require("scripts.knowledge.world")
local milestones = require("scripts.knowledge.milestones")
local index = require("scripts.knowledge.index")
local tasks = require("scripts.job.tasks")
local block_build = require("scripts.production.block_build")
local obtain = require("scripts.job.obtain")
local look = require("scripts.job.look")
local arm = require("scripts.combat.arm")
local gone = require("scripts.core.gone")
local jobs = require("scripts.job.jobs")
local stopped = require("scripts.crew.stopped")

-- Who keeps names of items, ores, recipes, technologies or planets in the save. After a change of mods each says what becomes of its own that
-- the game no longer has (core/gone.lua): the game raises on such a name wherever it is asked about, at every load. A module that starts
-- keeping names gets a `forget_missing()` and a line here; the migration suite's `gone` case shows what was forgotten. In this order: a job
-- ends before the goal it works for is blocked, and goals before what is chosen from them.
local KEEP_NAMES = {
  require("scripts.job.jobs"),
  require("scripts.crew.crafts"),
  goals,
  block_build, -- (after its goals)
  require("scripts.production.outside"),
  memory,
  require("scripts.crew.left_pack"),
  milestones,
  require("scripts.combat.kit"),
  require("scripts.auto.autopilot"),
}

-- Who has more to do than drop entries when an engineer, a player or a surface goes (core/kept.lua), in this order: what is put back in the
-- world and the queue first, what is said of the goals before they end, the goals before what they are looked up by.
kept.owners = {
  require("scripts.production.machine_off"),
  require("scripts.ui.director"),
  require("scripts.crew.marks"),
  tasks,
  require("scripts.crew.ship"),
  parts,
  require("scripts.auto.autopilot"),
  block_build, -- (before the goals it asks about)
  goals,
  memory,
  world,
  milestones,
  require("scripts.core.built"),
}

local function init_storage()
  kept.init()
  -- Identifies this save to the app, which keeps one conversation per save.
  storage.session = storage.session or string.format("%x-%x", game.surfaces[1].map_gen_settings.seed or 0, game.tick)
end

-- The prototype memos are made while the save loads (knowledge/warm.lua): nothing in `storage` or the game.
guard.on_load(warm.load)

guard.on_init(function()
  init_storage()
  storage.jobs_from = game.tick + milestones.WARM_TICKS
  storage.schema = engineer.SCHEMA -- (a new game needs no migration)
  storage.put_away_marked, storage.put_away_unmarked = true, true
  storage.ghosts_marked = true
  index.list_ground()
end)
guard.on_configuration_changed(function(data)
  local own = data.mod_changes[script.mod_name]
  kept.changed("mods")
  init_storage()
  storage.jobs_from = game.tick + milestones.WARM_TICKS
  bridge.migrate_models() -- (the app's active model is its default now)
  local from_old = storage.schema == nil -- (before engineers had ids)
  engineer.migrate() -- first: the GUI and goal migrations and everything after address engineers by id
  obtain.migrate()
  look.migrate()
  arm.migrate() -- (after the looks: one of an arming's was a list of steps too)
  jobs.migrate_lists()
  gui.migrate()
  goals.migrate(own and own.old_version)
  tasks.migrate()
  memory.migrate() -- (the [Memory] text lists several chests of a role on one line)
  -- Prototypes may have changed: cached world facts and fuels are worked out again.
  world.reset()
  index.list_ground()
  gone.drop_buildings(storage) -- (buildings kept by `name`, whoever keeps them: ahead of the owners, who ask the game about them)
  for _, owner in ipairs(KEEP_NAMES) do owner.forget_missing() end
  goals.migrate_pauses()
  goals.unstop_columns()
  -- Engineers from before they started with the kit and armed; labels redrawn in the current style. (Armed only in a save
  -- that old: this runs with every new build, and a later engineer's empty gun slots are its own affair, a craft's included.)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    engineer.give_kit(rec)
    if from_old then engineer.arm(rec) end
    engineer.decorate(rec)
    stopped.migrate(rec)
    if rec.auto then rec.auto.opening = nil end -- (mods changed: whether the fixed opening can be built here is asked again)
  end
  parts.adopt_saved() -- (after the goals' own migrations)
  if not storage.ghosts_marked then
    claims.mark_saved()
    storage.ghosts_marked = true
  end
  if not storage.put_away_marked then
    for _, id in ipairs(util.engineer_order()) do stash.mark_old(storage.engineers[id]) end
    storage.put_away_marked = true
  end
  if not storage.put_away_unmarked then
    for _, id in ipairs(util.engineer_order()) do stash.unmark_roles(storage.engineers[id]) end
    storage.put_away_unmarked = true
  end
end)
