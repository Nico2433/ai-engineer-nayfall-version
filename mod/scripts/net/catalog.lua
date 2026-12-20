-- The tool catalog the AI sees: names, descriptions and JSON schemas, returned to the relay by the `tools`
-- op. tools.lua holds the handlers; it refuses to load if the two lists differ. Keep every string stable:
-- the relay caches the catalog in the model's prompt, and any change costs one uncached request per player.
-- `short_description`: optional shorter text for small local models only (no job suffix: the app states that rule once);
-- Claude and the coding CLIs always get `description`. `job`: starts a job in the game (only one per response). `cheat`: offered only when the owner allows cheats.
local M = {}

-- An empty Lua table becomes `{}` in JSON, so an empty `required` is left out.
local function object(properties, required)
  return {type = "object", properties = properties or {}, required = required and #required > 0 and required or nil,
    additionalProperties = false}
end
local function coordinate() return {type = "number", minimum = -1000000, maximum = 1000000} end
local function item_name() return {type = "string", minLength = 1, maxLength = 100} end
local function int(min, max, description) return {type = "integer", minimum = min, maximum = max, description = description} end
local JOB = " Runs over time: you'll get a job_done or job_failed event. Starting a job replaces the current one."
local function job(def) def.description = def.description .. JOB; def.job = true; return def end

-- Jobs a `steps` job can chain (follow_me never finishes, so it can't be a step).
M.STEP_ACTIONS = {"walk_to", "mine", "place", "pick_up", "insert", "take", "give"}

M.list = {
  {
    name = "observe",
    short_description = "Report what's around: your position, health, inventory and job, nearby resources, your machines (status, recipe, fuel, ready_to_take), other structures, enemies, fluids and ghosts.",
    description = "Report local sources, fluids, structures, threats, inventory and work in progress: the engineer's position, health, inventory (with free slots) and current job, your position, nearby resources and nature (with counts and nearest position), your machines (status, recipe, fuel, contents; nearest 30), finished items waiting in machines (ready_to_take, with where to take them from), machines further away, other structures (counts with the nearest one), enemies (with the nearest one's distance and threat), the nearest tile of each fluid on the ground (fluids) and ghosts to build (what can be built now, items missing).",
    input_schema = object({radius = int(8, 64, "Default 24")}),
  },
  {
    name = "find",
    short_description = "Find sources of a named item, entity or tile fluid within 512 tiles; lists the nearest of each kind.",
    description = "Find nearby sources of a named item, entity or tile fluid within 512 tiles; report positions and kinds found. An item with several kinds of source lists the nearest of each.",
    input_schema = object({name = item_name(), limit = int(1, 10)}, {"name"}),
  },
  {
    name = "marks",
    short_description = "Recent map pings and map tags near you. To show a place (what you found: ore, nest, chest) or when asked to mark one: action ping (x, y or place, short text; players and engineers of your force see it), tag (lasting map tag), untag (yours only). List when a player says \"here\" or pinged a spot.",
    description = "Map pings and map tags: recent pings from players you listen to and from other engineers (who, where, how long ago) and your force's map tags near you (text, icon, position), nearest first. Use it when a player says \"here\" or \"there\", pinged a spot, or names a map tag. To show a place on the map, only when asked to mark or show it or to point out something you found (an ore patch, a nest, a chest) instead of just giving coordinates: action ping (a ping like a player's, with x, y or place, and a short text; a few a minute), tag (a lasting map tag), untag (removes a tag you put).",
    input_schema = object({action = {type = "string", enum = {"list", "ping", "tag", "untag"}}, x = coordinate(), y = coordinate(),
      place = item_name(), text = {type = "string", maxLength = 60}}),
  },
  {
    name = "recipes",
    short_description = "Recipes that make an item: ingredients, whether researched, craftable by hand, how many now.",
    description = "Recipes that make an item: ingredients, whether it's researched, whether it can be crafted by hand, and how many can be crafted now.",
    input_schema = object({item = item_name()}, {"item"}),
  },
  {
    name = "items",
    short_description = "Look up exact item names. No arguments: the groups. group: its items. search: words like \"weapon\".",
    description = "Look up item names (every mod's). No arguments: the item groups with their subgroups and item counts. group: every item in that group, by subgroup. search: items whose name, type, subgroup or group contains one of the words (\"weapon\" finds guns, ammo, grenades and armor).",
    input_schema = object({group = item_name(), search = item_name()}),
  },
  {name = "inventory", description = "The engineer's inventory, free and total slots, and crafting queue length.", input_schema = object()},
  {
    name = "craft",
    short_description = "Queue hand-crafting (intermediates included). Returns at once; crafting_done comes when the queue empties. It can walk and mine meanwhile.",
    description = "Queue hand-crafting from the engineer's inventory (crafts intermediates automatically, like a player). Returns at once; a crafting_done event comes when the queue empties. It can walk and mine while crafting.",
    input_schema = object({recipe = item_name(), count = int(1, 200)}, {"recipe"}),
  },
  {
    name = "research",
    short_description = "Current research and available technologies. With technology, start it.",
    description = "Show current research, technologies available in labs and those unlocked by doing something (Factorio 2.0 trigger techs). With technology, start researching it.",
    input_schema = object({technology = item_name()}),
  },
  {
    name = "plan",
    short_description = "Plan an item or technology: research order, science packs and machines to build. goal: a technology or item (default: the next pack you can't make). per_second sets the rate. Use it when autopilot has nothing left to do.",
    description = "Plan an item or technology and report the next step, from the game's tech tree and recipes: the technologies to research in order (prerequisites first), the science packs they take, and the machines to build for them. goal: a technology or an item; without it, the next science pack you can't make yet, then the rocket silo. per_second: how many items a second of each science pack (and the goal item) to plan machines for, default 0.167 (per_minute is accepted too). Use it when autopilot has nothing left it can do.",
    input_schema = object({goal = item_name(), per_second = {type = "number", minimum = 0.02, maximum = 20}, per_minute = int(1, 1000)}),
  },
  {
    name = "goal",
    short_description = "Automate / keep making / N per second → goal now. Make N once → not a goal (use give or insert). The game plans, researches, builds and feeds the machines itself; don't build those machines yourself. You get goal_done or goal_blocked. action add (default with item): item, per_second or per_minute, recipe (one from other_recipes). item mall: machines making buildings into chests. A plant product or seed is farmed by an agricultural tower when one can be used here; x, y: the standing tower your owner points at. status, pause, resume, cancel: a goal by id.",
    description = "Request sustained production; report measured output or a blocker. The game plans the item from its own recipes and tech tree, does the research, builds the machines and keeps them fed between your jobs (also with autopilot off). You get a goal_done event once the output is measured, or goal_blocked with the reason. Use it when your owner asks to automate something or to keep making it; don't build those machines yourself. action add (the default with item): item, per_second (items, or units of a fluid, a second; default 0.25: leave the rate out unless your owner names one, a higher one takes much longer to build) or per_minute, recipe (only one listed in other_recipes). item mall: machines making buildings into chests, which the engineer then builds from instead of hand-crafting. item a plant product or a seed: farmed by an agricultural tower (planted, harvested into a chest, kept fuelled and seeded) when one can be used here; else the result says what farming it lacks; with x, y: use the agricultural tower standing there instead of building one. status: all goals, or one by id with its tasks. pause, resume, cancel: a goal by id.",
    input_schema = object({
      action = {type = "string", enum = {"add", "status", "pause", "resume", "cancel"}},
      item = item_name(),
      per_second = {type = "number", minimum = 0.02, maximum = 10},
      per_minute = int(1, 600),
      recipe = item_name(),
      id = {type = "string", minLength = 1, maxLength = 20},
      x = coordinate(),
      y = coordinate(),
    }),
  },
  {
    name = "mine_patch",
    short_description = "Mine ore from a patch into a new chest with drills the game sizes, powers and fuels itself. resource: the ore. Ask for less than the patch: per_second or per_minute, drills, or whole; x, y: the patch there (default the nearest). You get goal_done with the measured rate, or goal_blocked with a reason (NO_PATCH, NO_POWER_OR_FUEL, NO_ROOM, RATE_LIMIT). It is a goal: goal status, pause and cancel work on it.",
    description = "Mine ore from a patch into a new chest with drills the game sizes, powers and fuels by itself, then measure what arrives. resource: the ore (iron-ore, copper-ore, coal, stone...). Ask for less than the patch: per_second (items a second; default 1) or per_minute, or drills (a number of them), or whole (as many as one belt and its outlet take); x, y: the patch at that spot (default the nearest one to home). It builds electric drills when a powered network can be reached, else burner drills fed fuel off a lane, one row or two shifted rows onto a belt into one chest, and leaves the rest of the patch free. You get a goal_done event naming what was built and the ore a second measured over a game minute, or goal_blocked with the reason before anything is built: NO_PATCH, NO_POWER_OR_FUEL, NO_ROOM or RATE_LIMIT (with the most it can do). It is a goal: goal status, pause and cancel work on it. Only where a patch of the resource exists on this planet.",
    input_schema = object({
      resource = item_name(),
      per_second = {type = "number", minimum = 0.01, maximum = 50},
      per_minute = int(1, 3000),
      drills = int(1, 16),
      whole = {type = "boolean"},
      x = coordinate(),
      y = coordinate(),
    }, {"resource"}),
  },
  {
    name = "stop",
    short_description = "Stop the current job (and crafting if crafting is true).",
    description = "Stop the current job (and the crafting queue if crafting is true).",
    input_schema = object({crafting = {type = "boolean"}}),
  },
  {
    name = "remind_me",
    short_description = "Get woken with a reminder after some seconds (game time). It runs alongside jobs; one at a time, a new one replaces it.",
    description = "Get woken with a reminder event after some seconds (game time), e.g. to check work later. It runs alongside your jobs: set it, then go do something else useful. One reminder at a time; a new one replaces it.",
    input_schema = object({
      seconds = int(10, 600),
      note = {type = "string", maxLength = 200, description = "What to do when woken"},
    }, {"seconds"}),
  },
  job {
    name = "walk_to",
    short_description = "Walk to x, y, or place: a remembered place's name.",
    description = "Walk to a position (pathfinding around obstacles): x, y, or place, the name of a place in your memory.",
    input_schema = object({x = coordinate(), y = coordinate(), place = item_name()}),
  },
  job {
    name = "come_to_me",
    short_description = "Walk to whoever asked (a guest, else your owner) and stop next to them. player: another player by name; engineer: another engineer, id or name.",
    description = "Walk over to whoever asked you (\"come here\", \"come to me\"): the player whose message you are answering, else your owner, and stop next to them. player: go to another player by name instead (only players allowed to talk to you). engineer: go to another engineer of your force by id or name instead (\"Bob's engineer\" is an engineer, not the player Bob).",
    input_schema = object({player = item_name(), engineer = item_name()}),
  },
  {
    name = "follow_me",
    short_description = "Keep following whoever asked (a guest, else your owner), or player / engineer (id or name), until given another job or stopped: use only when asked to follow. To just come over, use come_to_me.",
    description = "Keep following whoever asked you (the player whose message you are answering, else your owner) until given another job or stopped. player: follow that player by name instead. engineer: follow another engineer of your force by id or name (\"Bob's engineer\" is an engineer, not the player Bob). It waits if they die, leave or change surface, and tells you once. Never finishes on its own: use only when asked to follow. To just come over, use come_to_me. Right after defense arm it waits for the arming to end, then follows.",
    input_schema = object({player = item_name(), engineer = item_name()}),
    job = true,
  },
  job {
    name = "mine",
    short_description = "Gather a named item by hand, or target an entity. Count is items gained. At most 10 of a patch resource by hand; for more, or for a delivery or machine input, use give or insert.",
    description = "Gather a named item by hand, or target an entity by name. Count is items gained. Mines the closest sources first, staying near where it started. At most 10 of a patch resource by hand; for more, call give or insert with the count. For a delivery or machine input use give or insert directly.",
    input_schema = object({name = item_name(), count = int(1, 1000, "Default 10")}, {"name"}),
  },
  job {
    name = "place",
    short_description = "Place a building at a position, walking there first; crafts one (and its ingredients) if none is held. direction: 0 north, 1 east, 2 south, 3 west. recipe: what an assembler makes. A chest within 5 tiles of one of your mining machines snaps onto its output (exact: true for a storage chest, placed as asked); a mining machine with output \"chest\" brings its chest.",
    description = "Place a building from the inventory at a position, walking into range first. With none in the inventory it crafts one, gathering or crafting the missing ingredients itself (so \"place a wooden chest\" is one call). direction: 0 north, 1 east, 2 south, 3 west. recipe: what an assembling machine makes. A chest placed within 5 tiles of one of your mining machines snaps onto that machine's output tile (exact: true places it exactly where asked); the result says whether it is at a mining machine's output. For a mining machine, output: \"chest\" places the chest at its output together with it, so what it mines collects there. Fails with what's blocking the spot.",
    input_schema = object({item = item_name(), x = coordinate(), y = coordinate(), direction = int(0, 3), recipe = item_name(),
      output = {type = "string", enum = {"chest"}}, exact = {type = "boolean"}},
      {"item", "x", "y"}),
  },
  job {
    name = "pick_up",
    short_description = "Mine a building or removable entity at a position into the inventory.",
    description = "Mine a building or other removable entity at a position back into the inventory.",
    input_schema = object({x = coordinate(), y = coordinate()}, {"x", "y"}),
  },
  job {
    name = "insert",
    short_description = "Call directly from anywhere; it walks into range and obtains missing items. Don't walk_to, mine or craft first. Deliver an item to the building at a position (fuel, inputs, chest); big counts are done in batches.",
    description = "Deliver the requested item to the building at a position (fuel, inputs, chest), walking there first and obtaining missing items where supported: one insert fulfils \"put 20 X in the chest\" even with none on hand, so don't mine or craft first. With a big count it keeps getting and inserting in batches until done, full, or nothing's left nearby.",
    input_schema = object({x = coordinate(), y = coordinate(), item = item_name(), count = int(1, 10000)}, {"x", "y", "item"}),
  },
  job {
    name = "take",
    short_description = "Take an item from the building at a position. For N items, pass item and count:N once; it waits for production. A chest needs count; from a machine, item without count collects only what's ready now. all:true (no item or count) empties its output or chest: only when the player explicitly asked for everything. Unsure what's there? observe first.",
    description = "Collect an item from the building at a position (stored items or available output). A chest needs item and count; from a machine, item without count collects what's ready now. With item and count, it waits while a machine is still making the rest: call it right after starting the machine, not a timer. all:true, without item or count, takes everything from its output/chest: use it only when the player explicitly asked for everything. Unsure what's there? Check with observe first (contents, ready_to_take).",
    input_schema = object({x = coordinate(), y = coordinate(), item = item_name(), count = int(1, 10000), all = {type = "boolean"}}, {"x", "y"}),
  },
  job {
    name = "give",
    short_description = "Deliver to whoever asked (a guest, else your owner), or player / engineer (id or name). One give fulfils \"give me 20 X\" even with none held: don't mine or craft first. It takes from nearby chests and machines first, then gets the rest; on \"Not started yet\", tell your owner what you're building.",
    description = "Deliver to whoever asked you (the player whose message you are answering, else your owner), or to `player`; report the actual count. One give fulfils \"give me 20 X\" even with none on hand: don't mine or craft first. Walks up to them (following if they move) and puts the items in their inventory; all of that item if count is omitted. Short of it, it takes from nearby chests and machines first, then uses supported ways of getting the rest; if it has to build something first the call returns \"Not started yet\": just tell your owner what you're building. player: give to another player by name instead (only players allowed to talk to you). engineer: give to another engineer of your force by id or name instead (only one of your owner's or of a player allowed to talk to you).",
    input_schema = object({item = item_name(), count = int(1, 10000), player = item_name(), engineer = item_name()}, {"item"}),
  },
  {
    name = "queue",
    short_description = "Task queue the game runs one after another ahead of autopilot. action add: tool (a job tool, not follow_me), args, title. list, cancel (id), pause, resume, clear. You're woken when a task fails or the queue runs out.",
    description = "Your task queue: job tool calls the game runs one after another by itself, ahead of autopilot's build order, so a list of work needs one response. action add: tool (a job tool: walk_to, mine, place, pick_up, insert, take, give, come_to_me, steps, recover_corpse; not follow_me), args (that tool's arguments), title (a few words for your owner). list: the queue. cancel (id), pause, resume, clear (every open task). Finished tasks come with your next turn; you're woken when one fails (the queue pauses) or the queue runs out. A job you start directly runs first and the current task waits; stop pauses the queue. Your owner sees and changes the queue in the chat window.",
    input_schema = object({
      action = {type = "string", enum = {"add", "list", "cancel", "pause", "resume", "clear"}},
      tool = item_name(),
      args = {type = "object"},
      title = {type = "string", maxLength = 80},
      id = int(1, 1000000),
    }),
  },
  job {
    name = "recover_corpse",
    short_description = "Go back for the engineer's own corpses, the most valuable first, and take everything they hold. It does this itself after respawning when safe; otherwise the call says why and your owner decides. x, y: only the corpse there. force: only when your owner said to try despite danger (get armed first). forget: stop going back by itself.",
    description = "Go back for the engineer's own corpses after it died and take back everything they carried: all of them one after another, the most valuable first (observe lists them), or only the one at x, y. It does this by itself after respawning when the way is safe; when it isn't, the call says why and your owner decides. force: go even though it's dangerous, only when your owner said to try (get armed first: turrets, ammo, armor). forget: stop going back by itself (a call without forget still finds them).",
    input_schema = object({force = {type = "boolean"}, forget = {type = "boolean"}, x = coordinate(), y = coordinate()}),
  },
  job {
    name = "steps",
    short_description = "Several jobs in a row as one job (e.g. take then give): each step has an action (walk_to, mine, place, pick_up, insert, take, give) plus exactly that tool's arguments. job_done when all are done, or job_failed at the first failing step. A place or insert step waits for hand-crafting. Prefer this over single jobs.",
    description = "Do several jobs in a row as one job. Chain jobs, e.g. take then give. Each step has an action (walk_to, mine, place, pick_up, insert, take, give) plus exactly that tool's arguments (e.g. mine takes only name and count, no x/y). You're woken once: job_done when all steps are done (with each step's result), or job_failed at the first step that fails (earlier steps stay done). A place or insert step waits for hand-crafting if its item is still being crafted, so you can craft and then build in one go. Prefer this over single jobs whenever you know the next few actions.",
    input_schema = object({
      steps = {
        type = "array",
        minItems = 1,
        maxItems = 20,
        items = {
          type = "object",
          properties = {
            action = {type = "string", enum = M.STEP_ACTIONS},
            x = coordinate(),
            y = coordinate(),
            item = item_name(),
            name = item_name(),
            direction = int(0, 3),
            recipe = item_name(),
            place = item_name(),
            count = int(1, 10000),
            all = {type = "boolean"},
          },
          required = {"action"},
          additionalProperties = false,
        },
      },
    }, {"steps"}),
  },
  job {
    name = "build_ghosts",
    short_description = "Build the ghosts (planned buildings and tiles) within radius (default 32) of x, y (default the engineer), nearest first, getting the items itself. name: only that entity, tile or item. Skips what can't be built; job_done lists what was built and skipped.",
    description = "Build the ghosts (planned buildings and tiles: a pasted blueprint, a planner mod) around a point, nearest first: gets the item that places each one (held, crafted, from your own chests, or gathered), walks there and builds it with the ghost's direction and settings (recipe). x, y: the center (default: where the engineer stands). radius: default 32. name: only ghosts of that entity, tile or item. Ghosts it can't build (no item to be had here, a reserved area, freezing with no heat, placed by a player who can't use you) are skipped; job_done lists what was built and what was skipped and why.",
    input_schema = object({x = coordinate(), y = coordinate(), radius = int(1, 64, "Default 32"), name = item_name()}),
  },
  {
    name = "defense",
    short_description = "Your defence. No action (status): weapons, turrets, ammo, artillery, last attack. action arm: equip for combat. Call it FIRST: it fetches everything itself from chests near you or a ping (never walk_to or take gear by hand): best armor, its grid, three weapons with ammo; says what is missing. action artillery: mode auto or manual (manual fires only at what you aim), mode manual with x, y: switch to manual and shell that spot; mode fire with x, y: shells on that spot, mode unchanged; with no gun in reach it takes an artillery turret and shells in one trip, places it within the longer manual range (never place or insert by hand: call this directly), fires until the nests are down and tells both ranges. action stow: \"store what you don't need\": puts the spare guns, armor, grid equipment, unused ammo and extra capsules into a chest in one go (what is equipped and the kit stay). To put turrets round a place use fortify.",
    description = "Your defence. action status (default): guns with ammo, armor and its grid, turrets and their ammo, artillery, the last attack. action arm: the whole loadout, so call it first and never take or insert gear by hand: it fetches from the chests near you or a ping, wears the best armor, fills its grid, puts a general, an area and a priority gun with ammo in the slots, takes turrets, repair packs and robots, and reports what is equipped and what is missing. action artillery: mode auto or manual; mode fire with x, y (count of flares) shells that spot; mode manual with x, y switches to manual and fires there. Call it directly, never place, load or carry the gun by hand: with no gun in reach it takes an artillery turret and the shells (as many as the targets need, in one trip), places it as far from the enemies as the MANUAL range (longer than the automatic one) allows and outside their reach, loads it, tops it up and fires at the whole group of nests and worms the point belongs to, every loaded gun in reach at once, each at its own aim point, until they are down or the shells end (spot true: that spot alone, with count shells) (turrets go up round the gun first and it holds it: hold false skips, force true fires when it can't hold it); it tells both ranges, the distance and the shells. Before the first shot it puts turrets round the gun (sized by the units the nests can send, with what the pack and your chests hold), stays to hold and top them up until the counterattack is over, and refuses to fire (say so) when it can't hold the gun: hold false skips that, force true fires anyway. action stow: puts the spare guns, armor, grid equipment, unused ammo and extra capsules into one chest; what is equipped stays. To DEFEND or protect a place (turrets and walls round it) call fortify, never place turrets by hand.",
    input_schema = object({
      action = {type = "string", enum = {"status", "arm", "stow", "artillery"}},
      mode = {type = "string", enum = {"auto", "manual", "fire"}},
      x = coordinate(),
      y = coordinate(),
      count = int(1, 10, "Flares, default 1"),
      hold = {type = "boolean"},
      spot = {type = "boolean"},
      force = {type = "boolean"},
    }),
  },
  job {
    name = "fortify",
    short_description = "Put loaded gun turrets and a wall that closes them round x, y, at exactly radius (default 8, at most 40): a ring, a square or a line, picked by where the enemies come from and the ground (layout to force one); turrets (default: as many as the enemies expected call for, at most 16; layers 1-3 of wall by the same), walls false to skip them. urgent true: arm first and a small quick ring, for a base under attack. No x, y: the last attack. job_done lists what stands and what was skipped. You keep the turrets you built loaded while idle.",
    description = "To defend or protect a place, call this (never place turrets by hand): gun turrets at exactly radius tiles (default 8, at most 40) round x, y, each loaded, and walls that close them all the way round a few tiles outside (walls false to skip; only as many as can be had now, the enemies' side first). The shape is chosen by what is known - a line across the enemies' way where water or cliffs close the ground behind or at the flanks, a square round a base area, else a ring - and layout (ring, square, line) forces one; the result says which and why. Turrets with a minimum range stand behind the ones without, so nothing is left in a dead zone, and ammo whose blast would reach the turret or its neighbours is never loaded. turrets: how many in all round that point (default: as many as the enemies expected - in sight, remembered from the last attacks, or sent by the nests shelled - call for so that every stretch of wall is under two or three of them, at most 16; ones already standing count; with too few to hold the size, a smaller shape that closes round the gun, the chests and your vehicles). layers: wall thickness 1-3 (default by what lasts against the melee units expected; spitters and worms shoot over walls, more turrets stop those). The result says whether the wall closes and names every open stretch. urgent true: arm first, then a small quick ring of radius 6 without walls: for a base under attack. Without x and y it uses where the base was last attacked. You place the turrets and walls and load the ammo by hand, and while idle you keep the turrets you built loaded from your inventory, your chests or magazines you craft; nothing feeds them by belt. The job_done result lists what was built, what is loaded and what was skipped and why.",
    input_schema = object({
      x = coordinate(),
      y = coordinate(),
      place = item_name(),
      radius = int(3, 40, "Default 8"),
      turrets = int(1, 16, "Default: as many as the enemies expected call for"),
      layers = int(1, 3, "Wall thickness, default by the enemies expected"),
      walls = {type = "boolean"},
      urgent = {type = "boolean"},
      layout = {type = "string", enum = {"ring", "square", "line"}},
    }),
  },
  job {
    name = "clear",
    short_description = "Destroy the enemy nests and worms: round x, y (radius, default 32), else near the base (radius 200); polluted true: the ones your pollution reaches. on_foot true: only on foot, taking the targets one at a time from the edge with its own guns (explosive rockets from beyond their blast), unless the estimate says it can't survive it (the refusal gives the numbers). Else it picks the way itself (artillery, loaded turrets placed and picked up again, a spidertron), fetches the gear from your chests first (don't arm or take by hand) and refuses with what is missing. job_done says what was cleared.",
    description = "Clear enemy nests (spawners and worms). Round x, y within radius (default 32); without x, y near the base (default 200); polluted true only those your pollution reaches. Per group it uses artillery in range, else turret creep (turrets placed just inside their range, loaded, picked up after; where worms out-range them, only if the run in costs little), else a spidertron, car or tank of yours, else on foot (when the estimate of its health, shield, healing, armor and range says it comes out), else an atomic rocket as the last resort (fired from the launcher's reach, only when the run away passes the blast). A siege replaces the turret creep when worms out-range it: a fortified position outside every reach, sniping with the longest-range gun, worms then nests; the result's estimate compares both. It only takes on a group it estimates it can beat, and else says what is missing (turrets, ammo). It arms first, taking turrets and ammo from chests near you or a ping. defense status lists the nests seen. job_done reports nests left, turrets lost and ammo used. No need to walk there or arm first. Not started while your base is under attack (force true overrides).",
    input_schema = object({
      x = coordinate(),
      y = coordinate(),
      place = item_name(),
      radius = int(8, 500, "Default 32 round x, y; 200 near the base"),
      polluted = {type = "boolean"},
      vehicle = item_name(),
      on_foot = {type = "boolean"},
      force = {type = "boolean"},
    }),
  },
  job {
    name = "drive",
    short_description = "Drive a car, tank or spidertron of yours to x, y. A vehicle nobody is in whose prototype allows remote driving (the base tank and spidertron, many mods' tanks; not the base car) goes there by itself, as a player does from the map, and you never get in (here true: to you); any other you walk to, get in, fuel and drive, getting out on arrival (leave false to stay in). remote true insists on the remote and says why when it can't (no remote driving, no fuel, someone in it, enemies on the way); remote false gets in. leave true alone: get out now. vehicle: its name.",
    description = "Drive a vehicle of yours (a car, a tank or a spidertron that nobody is driving, anywhere on the surface: the one remembered by that name, else the nearest) to x, y. When its prototype allows remote driving - what a player can drive from the map: the base tank and spidertron, and the vehicles of mods that set it (not the base car) - and nobody is in it, it has fuel and no enemies stand on the way, it goes there by itself and you stay where you are: the job ends when it arrives, or fails saying why (someone got in, no fuel left, stuck at water or a cliff, gone); here true brings it to you; no remote item is needed (a player gets the spidertron's from the shortcut bar once its technology is researched, and says so if that is missing). Otherwise you walk to it, get in, put fuel and ammo you carry into it, drive and get out on arrival (leave false to stay in it); remote false does that for a vehicle that could go by remote. remote true insists on the remote and fails saying why it can't be sent (no remote driving, no fuel, someone in it, enemies on the way). Its guns can't be fired by remote: to attack, use clear. leave true with no x and y: get out of the vehicle now. A car or tank follows a path made for its own size and fails when there is none; a spidertron walks straight over anything. Trains are not driven.",
    input_schema = object({
      x = coordinate(),
      y = coordinate(),
      place = item_name(),
      vehicle = item_name(),
      leave = {type = "boolean"},
      remote = {type = "boolean"},
      here = {type = "boolean"},
      force = {type = "boolean"},
    }),
  },
  {
    name = "memory",
    short_description = "When someone who talks to you says something is yours (\"this chest/tank is yours\"), names a place or gives a standing rule, call this FIRST, then do the rest. get (name or role): details; chest (x, y, role storage|build|kit|ammo, name optional): you are given that chest; a role can have several, all used, a new one never replaces another unless instead true; vehicle (x, y, name): that car/tank/spidertron is yours, drive takes the name; place (name, x, y): walk_to takes the name; order (text): a standing rule you were told (name + replace: rebuild that vehicle if destroyed); note (text): a fact you learned; ship (name): the ship you travel on (no name: lists ships); forget (id, name, or x, y of a chest). Only when somebody says so, except get and note.",
    description = "When someone who talks to you says something is yours (\"this chest is yours\", \"that's your tank\"), names a place or gives a standing rule, call this FIRST (action chest, vehicle, place or order), then do the rest: moving items into a chest does not make it yours. It is what you remember for good (saved with the game; a short index is shown to you as [Memory] each turn). action get: the full details of one entry (name: a vehicle's or place's name, or a chest's role; or id): position, contents, health, fuel, ammo. list (default): everything, with ids. chest: you were given the chest at x, y for a role: storage (spare items; used before making your own), build (building materials and machines you work with: building and crafting take from it), kit (combat gear), ammo. A role can have several chests: all are used (taking from the nearest that has the item, storing where the item already is, a full one passing on to the next); a new chest never replaces another unless instead is true; name is optional (get and forget take it). vehicle: you were given the car, tank or spidertron at x, y (name: what they call it, e.g. \"my tank\"; without x, y the one you're in or next to); drive takes that name. place: name a spot (name, x, y; default where you stand), e.g. \"main base\"; walk_to, drive, fortify and clear take place. order: a standing order or preference somebody stated (text; it keeps who), never a rule of your own; the owner's wins if two contradict. When they say to make a new one if a vehicle of yours is destroyed: name it and set replace same (or best: the best of its kind you can get); the game then builds it. note: a fact you learned yourself (text; name: what it is about, so a newer one replaces it), e.g. a nest cleared; notes expire. ship: whoever asks names the ship you travel on (name); without a name it lists the ships and where they are. Many ships aren't made for passengers: never pick one yourself; travel uses it. forget: by id, a name, x, y of a chest, or a chest's role when it has only one. chest, vehicle, place, order and forget are for when somebody says so.",
    input_schema = object({
      action = {type = "string", enum = {"list", "get", "chest", "vehicle", "place", "order", "note", "forget", "ship"}},
      x = coordinate(),
      y = coordinate(),
      role = {type = "string", enum = {"storage", "build", "kit", "ammo"}},
      name = {type = "string", maxLength = 40},
      text = {type = "string", maxLength = 160},
      replace = {type = "string", enum = {"same", "best"}},
      instead = {type = "boolean"},
      id = int(1, 1000000),
    }),
  },
  {
    name = "blueprint",
    short_description = "Build from a blueprint: one you hold or were given, one in a chest you may use, or one in the game's blueprint library (books too). action list (default): what there is, numbered, with size, contents and where it is. action build: name (or pick, its number), x, y or place (else your owner's ping, else where you stand), direction 0-3 (north, east, south, west). Ghosts are placed like a player pastes, then built for you with the materials fetched; says what blocks it and what is missing. Not planners.",
    description = "Build from a blueprint, the way a player pastes one. Blueprints come from what you hold (or were handed or picked up), the chests you may use, the game's shared blueprint library and the library of whoever is talking to you (your owner, or the player who spoke to you last: never another player's); books are read into. If the person who asked is no longer certain, only the shared library is read and it says so; a number from an older list is refused when the libraries differ, so list again. action list (default): every blueprint there is, numbered (n), with its name, size, entity count, short contents and where it is; use it when asked what blueprints you have or can use. action build: name (a blueprint's label, or part of it; or a book's, for the blueprints in it) or pick (its number n from list), the place x, y (or place: a remembered place; without any, your owner's latest ping, else where you stand) and direction (0 north, 1 east, 2 south, 3 west: the blueprint turned that way). If several match it answers with the candidates: call again with pick. It first places the blueprint's ghosts (or says what is in the way, such as water or a building, and places nothing), then builds exactly those ghosts like build_ghosts: it fetches the materials from your inventory and the chests you may use, crafts or gathers the rest, and says up front what is missing (missing_materials) and what can't be had here (cannot_be_had); the job_done lists what was built and skipped and why. What a ghost keeps (recipe, settings, tiles) comes with it; modules and fuel it asks for are not delivered. Upgrade and deconstruction planners are not supported. Building runs over time: you'll get a job_done or job_failed event. Starting a job replaces the current one.",
    input_schema = object({
      action = {type = "string", enum = {"list", "build"}},
      name = item_name(),
      pick = int(1, 1000, "The n of an entry of list"),
      x = coordinate(),
      y = coordinate(),
      place = item_name(),
      direction = int(0, 3, "0 north, 1 east, 2 south, 3 west"),
    }),
  },
  job {
    name = "travel",
    short_description = "Go to a planet or a ship (to): rocket up from a ready silo, wait aboard, drop to the planet. Needs a ship above this planet; I never fly one unless fly true (only the ship remembered as mine: memory action ship). Say which ship if none is remembered.",
    description = "Travel by the game's rockets and cargo pods. Whoever may talk to you may send you (your owner is told). to: a planet (nauvis, vulcanus, ...) or a ship's name. From a planet it walks to a rocket silo of your force with a rocket ready, rides up to the ship above this planet (only the ship remembered as yours: memory action ship; with none remembered it asks, it never picks one), waits aboard while the ship flies, and drops to the planet when the ship is there. It does NOT fly the ship: if the ship isn't going there it says so; fly true sends the ship you named as yours there with a temporary stop and puts its schedule back. Like a player it takes only what it wears (armor, guns): first it leaves its pack in your chests (none with room: it says what is left and doesn't go), so it arrives with no ammo, food or tools; it lands at your cargo landing pad there, else at that planet's spawn (enemies there: it says so and goes only with force true). It waits inside the ship's hub; aboard it can't work the ground: travel, stop, observe, memory, inventory only.",
    input_schema = object({to = item_name(), fly = {type = "boolean"}, force = {type = "boolean"}}, {"to"}),
  },
  -- Cheats: offered only to a local model whose owner allowed them. The relay refuses them unless the latest
  -- request came from the owner; tools.lua refuses them unless the app turned cheats on.
  {
    name = "cheat_items",
    short_description = "Cheat: put items straight into the inventory.",
    description = "Cheat: put items straight into the engineer's inventory, no gathering or crafting needed.",
    input_schema = object({item = item_name(), count = int(1, 10000, "Default 1")}, {"item"}),
    cheat = true,
  },
  {
    name = "run_lua",
    short_description = "Cheat: run Factorio 2.0 Lua (like /c); `engineer` and `owner` are available. Return plain values.",
    description = "Cheat: run Factorio 2.0 Lua in the game (like /c) and get back what it returns and prints. `engineer` is the engineer's character, `owner` your owner's player. Return plain values (numbers, strings, tables of them), not game objects. E.g. `game.forces.player.research_all_technologies()`, `engineer.character_running_speed_modifier = 2`.",
    input_schema = object({code = {type = "string", minLength = 1, maxLength = 4000}}, {"code"}),
    cheat = true,
  },
}

return M
