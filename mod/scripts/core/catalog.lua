-- The tool catalog the AI sees: names, descriptions and JSON schemas, returned to the relay by the `tools`
-- op. tools.lua holds the handlers; it refuses to load if the two lists differ. Keep every string stable:
-- the relay caches the catalog in the model's prompt, and any change costs one uncached request per player.
local steps_job = require("scripts.core.steps")
-- (One description per tool for every model: shorter ones for small models were tried and cost them successes.) `job`: starts a job in the game (only one per response). `job_actions`: the `action`s of a tool that start a job while its others don't. `cheat`: offered only when the owner allows cheats. `reads`: changes nothing, so a failed job fails the same way after it. `latest`: a newer call's answer replaces an older one.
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
local NO_DRILLS = " no_drills: true when they want no drills or furnaces built for it, or say to take it from the base; it holds for this order from then on, and the reply says what is missing and where it is."
local function job(def) def.description = def.description .. JOB; def.job = true; return def end

-- Jobs a `steps` job can chain (follow_me never finishes, so it can't be a step).
M.STEP_ACTIONS = {"walk_to", "mine", "place", "pick_up", "insert", "take", "give"}

M.list = {
  {
    name = "observe",
    reads = true, latest = true,
    description = "Report local sources, fluids, structures, threats, inventory and work in progress: the engineer's position, health, inventory (with free slots) and current job, your position, nearby resources and nature (with counts and nearest position), your machines (status, recipe, fuel, contents; nearest 30), finished items waiting in machines (ready_to_take, with where to take them from), machines further away, other structures (counts with the nearest one), enemies (with the nearest one's distance and threat), the nearest tile of each fluid on the ground (fluids) and ghosts to build (what can be built now, items missing).",
    input_schema = object({radius = int(8, 64, "Default 24")}),
  },
  {
    name = "find",
    reads = true,
    description = "Find nearby sources of a named item, entity or tile fluid within 512 tiles; report positions and kinds found. An item with several kinds of source lists the nearest of each. Also what you hold of it (held), where the base makes (made) and stores (stored) it and whether you may take from there, and its ghosts.",
    input_schema = object({name = item_name(), limit = int(1, 10)}, {"name"}),
  },
  {
    name = "marks",
    reads = true,
    description = "Map pings and map tags: recent pings from players you listen to and from other engineers (who, where, how long ago) and your force's map tags near you (text, icon, position), nearest first. Use it when a player says \"here\" or \"there\", pinged a spot, or names a map tag. To show a place on the map, only when asked to mark or show it or to point out something you found (an ore patch, a nest, a chest) instead of just giving coordinates: action ping (a ping like a player's, with x, y or place, and a short text; a few a minute), tag (a lasting map tag), untag (removes a tag you put).",
    input_schema = object({action = {type = "string", enum = {"list", "ping", "tag", "untag"}}, x = coordinate(), y = coordinate(),
      place = item_name(), text = {type = "string", maxLength = 60}}),
  },
  {
    name = "recipes",
    reads = true,
    description = "Recipes that make an item: ingredients, whether it's researched, whether it can be crafted by hand, and how many can be crafted now.",
    input_schema = object({item = item_name()}, {"item"}),
  },
  {
    name = "items",
    reads = true,
    description = "Look up item names (every mod's). No arguments: the item groups with their subgroups and item counts. group: every item in that group, by subgroup. search: items whose name, type, subgroup or group contains one of the words (\"weapon\" finds guns, ammo, grenades and armor).",
    input_schema = object({group = item_name(), search = item_name()}),
  },
  {name = "inventory", reads = true, latest = true, description = "The engineer's inventory, free and total slots, and crafting queue length.", input_schema = object()},
  {
    name = "deconstruct",
    job_actions = {"clear"},
    description = "Mark things for deconstruction for your force's construction robots, or cancel those marks; mark and cancel don't do the work, the robots do. action mark (default), cancel, or clear: take down by hand what is marked there (anyone's marks: everything, unless name or type narrows it or trees or rocks false leaves those; force says nothing here), nearest first, items into your inventory, as a job (you'll get a job_done or job_failed event); if construction robots cover all of it, they do it and nothing starts, unless by_hand true. Where: area (x1, y1, x2, y2) or x, y with radius (default 16), else this request's ping, else where you stand; at most 200 tiles a side. It marks your force's buildings and belts, never yourself, characters or other forces' things. Trees and rocks only with trees true or rocks true (or when name or type names them). name: only that entity; type: only that entity type. A chest pick_up would refuse (one you didn't place, one with things in it, with a role or at a ping) is left out and listed unless name names it or force is true: force (mark only) only when whoever asked means those chests too. Returns the counts by name.",
    input_schema = object({
      action = {type = "string", enum = {"mark", "cancel", "clear"}},
      by_hand = {type = "boolean"},
      x = coordinate(),
      y = coordinate(),
      radius = {type = "number", minimum = 1, maximum = 100, description = "Default 16"},
      area = object({x1 = coordinate(), y1 = coordinate(), x2 = coordinate(), y2 = coordinate()}, {"x1", "y1", "x2", "y2"}),
      name = item_name(),
      type = item_name(),
      trees = {type = "boolean"},
      rocks = {type = "boolean"},
      force = {type = "boolean"},
    }),
  },
  {
    name = "craft",
    description = "Queue hand-crafting from the engineer's inventory (crafts intermediates automatically, like a player). Returns at once; a crafting_done event comes when the queue empties. It can walk and mine while crafting. Short of materials, it first fetches them from the engineer's own buildings, given chests or the base as one job (wait for its job_done); what can't be had it names. A better one made out of what you wear (armor, gun, grid piece): that comes off for it and the new one goes on by itself.",
    input_schema = object({recipe = item_name(), count = int(1, 200), worn = {type = "boolean", description = "what you wear that it takes: true uses it even for something no better, false never"}}, {"recipe"}),
  },
  {
    name = "research",
    reads = true,
    description = "Show current research, technologies available in labs and those unlocked by doing something (Factorio 2.0 trigger techs). With technology, start researching it.",
    input_schema = object({technology = item_name()}),
  },
  {
    name = "plan",
    reads = true,
    description = "Plan an item or technology and report the next step, from the game's tech tree and recipes: the technologies to research in order (prerequisites first), the science packs they take, and the machines to build for them. goal: a technology or an item; without it, the next science pack you can't make yet, then the rocket silo. per_second: how many items a second of each science pack (and the goal item) to plan machines for, default 0.167 (per_minute is accepted too). Use it when autopilot has nothing left it can do.",
    input_schema = object({goal = item_name(), per_second = {type = "number", minimum = 0.02, maximum = 20}, per_minute = int(1, 1000)}),
  },
  {
    name = "goal",
    description = "Request sustained production; report measured output or a blocker. The game plans the item from its own recipes and tech tree, does the research, builds the machines and keeps them fed between your jobs (also with autopilot off). You get a goal_done event once the output is measured, or goal_blocked with the reason. Use it when your owner asks to automate something or to keep making it; don't build those machines yourself. action add (the default with item): item, per_second (items, or units of a fluid, a second; default 0.25: leave the rate out unless your owner names one, a higher one takes much longer to build) or per_minute, recipe (of the item or a part, as goal status names), side (north, south, east, west: the side of the bus to build on). item mall: machines making buildings into chests, which the engineer then builds from instead of hand-crafting. item a plant product or a seed: farmed by an agricultural tower (planted, harvested into a chest, kept fuelled and seeded) when one can be used here; else the result says what farming it lacks; with x, y on an agricultural tower: that tower is used instead of building one. Otherwise x, y is where to build the goal (a free zone your owner named); x, y (or their ping) on a standing main bus, or on the ground beside it (32 tiles), hangs it from the bus on that side, fed by its lines (an ingredient no line carries: goal_blocked NOT_ON_BUS, nothing built; resume once it is on the bus). status: all goals, or one by id with its tasks, or x, y on any standing machines or drills (yours or not): what they make a second and what limits it (it watches them first: call again with the same x, y). pause, resume, cancel: a goal by id; resume also retries a goal blocked by NO_PLACEMENT, NO_SITE, INSUFFICIENT_POWER or EXECUTOR_ERROR (with x, y: from that site), and with id works puts back what a player took out of autopilot's own lines and power: only when your owner asks for it.",
    input_schema = object({
      action = {type = "string", enum = {"add", "status", "pause", "resume", "cancel"}},
      item = item_name(),
      per_second = {type = "number", minimum = 0.02, maximum = 10},
      per_minute = int(1, 600),
      recipe = item_name(),
      side = {type = "string", enum = {"north", "east", "south", "west"}},
      id = {type = "string", minLength = 1, maxLength = 20},
      x = coordinate(),
      y = coordinate(),
    }),
  },
  {
    name = "mine_patch",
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
    description = "Stop the current job (and the crafting queue if crafting is true: automatic crafting then waits for the next request or autopilot).",
    input_schema = object({crafting = {type = "boolean"}}),
  },
  {
    name = "remind_me",
    reads = true,
    description = "Get woken with a reminder event after some seconds (game time), e.g. to check work later. It runs alongside your jobs: set it, then go do something else useful. One reminder at a time; a new one replaces it.",
    input_schema = object({
      seconds = int(10, 600),
      note = {type = "string", maxLength = 200, description = "What to do when woken"},
    }, {"seconds"}),
  },
  job {
    name = "walk_to",
    description = "Walk to a position (pathfinding around obstacles): x, y, or place: the name of a place in your memory, or \"base\" (the base of whoever asks, wherever it is) or \"spawn\".",
    input_schema = object({x = coordinate(), y = coordinate(), place = item_name()}),
  },
  job {
    name = "come_to_me",
    description = "Walk over to whoever asked you, only when they ask you to come (\"come here\", \"come to me\"), never to fetch gear or reach a ping: the player whose message you are answering, else your owner, and stop next to them. player: go to another player by name instead (only players allowed to talk to you). engineer: go to another engineer of your force by id or name instead (\"Bob's engineer\" is an engineer, not the player Bob).",
    input_schema = object({player = item_name(), engineer = item_name()}),
  },
  {
    name = "follow_me",
    description = "Keep following whoever asked you (the player whose message you are answering, else your owner) until given another job or stopped. player: follow that player by name instead. engineer: follow another engineer of your force by id or name (\"Bob's engineer\" is an engineer, not the player Bob). It waits if they die, leave or change surface, and tells you once. Never finishes on its own: use only when asked to follow. To just come over, use come_to_me. Right after defense arm it waits for the arming to end, then follows.",
    input_schema = object({player = item_name(), engineer = item_name()}),
    job = true,
  },
  job {
    name = "mine",
    description = "Gather a named item by hand, or target an entity by name. Count is items gained. Mines the closest sources first, staying near where it started. At most 10 of a patch resource by hand; for more, call give or insert with the count. Nest remnants (by what they give, e.g. biomass): all there are, wherever they lie, unless count is given. For a delivery or machine input use give or insert directly.",
    input_schema = object({name = item_name(), count = int(1, 1000, "Default 10")}, {"name"}),
  },
  job {
    name = "place",
    description = "Place a building from the inventory at a position, walking into range first. With none in the inventory it crafts one, gathering or crafting the missing ingredients itself (so \"place a wooden chest\" is one call). direction: 0 north, 1 east, 2 south, 3 west. recipe: what an assembling machine makes. A chest placed within 5 tiles of one of your mining machines snaps onto that machine's output tile (exact: true places it exactly where asked); the result says whether it is at a mining machine's output. For a mining machine, output: \"chest\" places the chest at its output together with it, so what it mines collects there. Fails with what's blocking the spot.",
    input_schema = object({item = item_name(), x = coordinate(), y = coordinate(), direction = int(0, 3), recipe = item_name(),
      output = {type = "string", enum = {"chest"}}, exact = {type = "boolean"}},
      {"item", "x", "y"}),
  },
  job {
    name = "pick_up",
    description = "Mine a building or other removable entity at a position back into the inventory. A chest that is not one you placed yourself and left empty - your owner's, one with items, a kit/storage chest, one they pinged - is refused: to get things out of it use take (item, count); to mine the chest itself anyway, force true.",
    input_schema = object({x = coordinate(), y = coordinate(), force = {type = "boolean"}}, {"x", "y"}),
  },
  job {
    name = "insert",
    description = "Deliver the requested item to the building at a position (fuel, inputs, chest), walking there first and obtaining missing items where supported: one insert fulfils \"put 20 X in the chest\" even with none on hand, so don't mine or craft first. With a big count it keeps getting and inserting in batches until done, full, or nothing's left nearby. item without count: all you hold of it. count: that many, getting what is missing. all:true, without item or count: everything you carry, into a chest or trunk (\"store your things\"), getting nothing." .. NO_DRILLS,
    input_schema = object({x = coordinate(), y = coordinate(), item = item_name(), count = int(1, 10000), all = {type = "boolean"}, no_drills = {type = "boolean"}}, {"x", "y"}),
  },
  job {
    name = "take",
    description = "Collect an item from the building at a position (stored items or available output). A chest needs item and count; from a machine, item without count collects what's ready now. With item and count, it waits while a machine makes the rest from what is in it (or a drill fills it): call it right after starting the machine, not a timer. all:true, without item or count, takes everything from its output/chest: use it only when the player explicitly asked for everything. A line of machines (a ping there, or x, y on none of them) is one call: item and the total count, taken from the whole line, round and round until it has it (group true or false to say which). Unsure what's there? Check with observe first (contents, ready_to_take).",
    input_schema = object({x = coordinate(), y = coordinate(), item = item_name(), count = int(1, 10000), all = {type = "boolean"}, group = {type = "boolean"}}, {"x", "y"}),
  },
  job {
    name = "give",
    description = "Deliver to whoever asked you (the player whose message you are answering, else your owner), or to `player`; report the actual count. One give fulfils \"give me 20 X\" even with none on hand: don't mine or craft first. Walks up to them (following if they move) and puts the items in their inventory; all of that item if count is omitted. Short of it, it takes from nearby chests and machines first, then uses supported ways of getting the rest; if it has to build something first the call returns \"Not started yet\": just tell your owner what you're building. player: give to another player by name instead (only players allowed to talk to you). engineer: give to another engineer of your force by id or name instead (only one of your owner's or of a player allowed to talk to you)." .. NO_DRILLS,
    input_schema = object({item = item_name(), count = int(1, 10000), player = item_name(), engineer = item_name(), no_drills = {type = "boolean"}}, {"item"}),
  },
  {
    name = "queue",
    description = "Your task queue: job tool calls the game runs one after another by itself, ahead of autopilot's build order, so a list of work needs one response. action add: tool (a job tool: {queueable}; not follow_me), args (that tool's arguments), title (a few words for your owner). list: the queue. cancel (id), pause, resume, clear (every open task). Finished tasks come with your next turn; you're woken when one fails (the queue pauses) or the queue runs out. A job you start directly runs first and the current task waits; stop pauses the queue. Your owner sees and changes the queue in the chat window.",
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
    description = "Go back for the engineer's own corpses after it died and take back everything they carried: all of them one after another, the most valuable first (observe lists them), or only the one at x, y. It does this by itself after respawning when the way is safe. Asked, it goes by a risky way and says so; it refuses only sure death, and turns back when the way becomes that. force changes nothing. forget: stop going back by itself (a call without forget still finds them).",
    input_schema = object({force = {type = "boolean"}, forget = {type = "boolean"}, x = coordinate(), y = coordinate()}),
  },
  job {
    name = "steps",
    description = "Do several jobs in a row as one job. Chain jobs, e.g. take then give. Each step has an action (walk_to, mine, place, pick_up, insert, take, give) plus exactly that tool's arguments (e.g. mine takes only name and count, no x/y). You're woken once: job_done when all steps are done (with each step's result), or job_failed at the first step that fails (earlier steps stay done). A place or insert step waits for hand-crafting if its item is still being crafted, so you can craft and then build in one go. Prefer this over single jobs whenever you know the next few actions.",
    input_schema = object({
      steps = {type = "array", minItems = 1, maxItems = steps_job.MAX}, -- (items: below, from the step actions' own schemas)
    }, {"steps"}),
  },
  job {
    name = "build_ghosts",
    description = "Build ghosts that are already placed (a pasted blueprint, a planner mod, blueprint action ghost) in the area given, nearest first; it never plans new setups. When construction robots cover them all and hold their items (your personal roboport: your pack) it leaves them to the robots (no job) unless by_hand is true; what the robots lack you build and the rest stays theirs (your personal roboport counts only while it holds at least half its energy; working by hand it hands the rest over once robots can). Otherwise it gets the item that places each one (held, crafted, from your own chests, or gathered), walks there and builds it with the ghost's direction and settings (recipe). x, y: the center (default: where the engineer stands). radius: default 32. name: only ghosts of that entity, tile or item. by_hand: true builds them yourself even under robots. Ghosts it can't build (no item to be had here, a reserved area, freezing with no heat, placed by a player who can't use you) are skipped; job_done lists what was built and what was skipped and why." .. NO_DRILLS,
    input_schema = object({x = coordinate(), y = coordinate(), radius = int(1, 64, "Default 32"), name = item_name(), by_hand = {type = "boolean"}, no_drills = {type = "boolean"}}),
  },
  {
    name = "defense",
    job_actions = {"arm", "artillery"},
    description = "Your defence. action status (default): guns with ammo, armor and its grid, turrets and their ammo, artillery, the last attack. action arm: the whole loadout, so call it first and never take or insert gear by hand: it fetches from its chests (kit, ammo, building, storage), others near you or a ping, walking to the pinged chests by itself from anywhere (never come_to_me or follow_me first), wears the best armor, fills its grid, puts a general, an area and a priority gun with ammo in the slots, takes turrets, repair packs and robots, and reports what is equipped and what is missing. Of vehicles it arms one: the one you are in, else the one `vehicle` names or a ping marks, else your last, else the only one. `better` names what beats what you wear or hold, where it is and the call to get it. Told not to use something (a kind of round, a gun, armor, a turret)? Pass it in `without`: it comes off into the kit chest and is not fetched or loaded again until given in `with`. action artillery: mode auto or manual; mode fire with x, y shells the whole group of nests and worms that point belongs to, every loaded gun in reach at once, until they are down or the shells end (spot true: that spot alone, with count shells); mode manual with x, y switches to manual and fires there. Call it directly, never place, load or carry the gun by hand: with no gun in reach it takes an artillery turret and the shells (as many as the targets need, in one trip), places it as far from the enemies as the MANUAL range (longer than the automatic one) allows and outside their reach, and loads it. Before the first shot it puts turrets and walls round the gun, sized by the units the nests can send, and stays to hold it until the counterattack is over; it refuses when it can't hold the gun (hold false: no turrets; force true: fire anyway). It tells both ranges, the distance and the shells. action stow: puts the spare guns, armor, grid equipment, unused ammo and extra capsules into your kit or storage chests (else a pinged or nearby one); what is equipped stays. To DEFEND or protect a place (turrets and walls round it) call fortify, never place turrets by hand.",
    input_schema = object({
      action = {type = "string", enum = {"status", "arm", "stow", "artillery"}},
      without = {type = "array", items = {type = "string"}, description = "arm: item names not to use from now on"},
      with = {type = "array", items = {type = "string"}, description = "arm: item names to use again"},
      vehicle = {type = "string", description = "arm: the vehicle to arm, by name"},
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
    description = "To defend or protect a place, call this (never place turrets by hand): gun turrets at exactly radius tiles (default 8, at most 40) round x, y, each loaded, and walls that close them all the way round a few tiles outside (walls false to skip; only as many as can be had now, the enemies' side first). For a fortified artillery (asked to place artillery at a spot) set artillery true: the artillery turret and its shells are taken from your pack or chests, it goes up loaded at x, y, and the turrets and walls close round it; without it no artillery is placed. Then clear shells the nests in its range. The shape is chosen by what is known - a line across the enemies' way where water or cliffs close the ground behind or at the flanks, a square round a base area, else a ring - and layout (ring, square, line) forces one; the result says which and why. Turrets with a minimum range stand behind the ones without, so nothing is left in a dead zone, and ammo whose blast would reach the turret or its neighbours is never loaded. turrets: how many in all round that point (default: as many as the enemies expected - in sight, remembered from the last attacks, or sent by the nests shelled - call for so that every stretch of wall is under two or three of them, at most 16; ones already standing count; with too few to hold the size, a smaller shape that closes round the gun, the chests and your vehicles). layers: wall thickness 1-3 (default by what lasts against the melee units expected; spitters and worms shoot over walls, more turrets stop those). The result says whether the wall closes and names every open stretch. urgent true: arm first, then a small quick ring of radius 6 without walls: for a base under attack. Without x and y it uses where the base was last attacked. You place the turrets and walls and load the ammo by hand, and while idle you keep the turrets you built loaded from your inventory, your chests or magazines you craft; nothing feeds them by belt. The job_done result lists what was built, what is loaded and what was skipped and why.",
    input_schema = object({
      x = coordinate(),
      y = coordinate(),
      place = item_name(),
      radius = int(3, 40, "Default 8"),
      turrets = int(1, 16, "Default: as many as the enemies expected call for"),
      layers = int(1, 3, "Wall thickness, default by the enemies expected"),
      walls = {type = "boolean"},
      urgent = {type = "boolean"},
      artillery = {type = "boolean"},
      layout = {type = "string", enum = {"ring", "square", "line"}},
    }),
  },
  job {
    name = "clear",
    description = "Clear enemy nests (spawners and worms). Round x, y within radius (default 32); without x, y near the base (default 200); polluted true only those your pollution reaches. Per group it uses artillery in range, else turret creep (turrets placed just inside their range, loaded, picked up after; where worms out-range them, only if the run in costs little), else a spidertron, car or tank of yours, else on foot (when the estimate of its health, shield, healing, armor and range says it comes out), else an atomic rocket as the last resort (fired from the launcher's reach, only when the run away passes the blast). A siege replaces the turret creep when worms out-range it: a fortified position outside every reach, sniping with the longest-range gun, worms then nests; the result's estimate compares both. It only takes on a group it estimates it can beat, and else says what is missing (turrets, ammo). It arms first, taking turrets and ammo from chests near you or a ping. defense status lists the nests seen. job_done reports nests left, turrets lost and ammo used (ammo_used: rounds by ammo name, or 0). No need to walk there or arm first. Not started while your base is under attack, nor a hunt of loose units it expects to lose much of its health to (the refusal says how much): force true overrides both, never into a sure death, and is your owner's word, given after hearing why, never your own choice. Several spidertrons without boarding any: vehicles (names or labels), selected true (the ones whoever asks has selected with a remote) or all true (every one given to you). They go to a line outside worm reach, fire by themselves with the ammo in their slots (none moves to them from afar), one below 40% health or out of ammo comes back, and each one's targeting setting is put back afterwards.",
    input_schema = object({
      x = coordinate(),
      y = coordinate(),
      place = item_name(),
      radius = int(8, 500, "Default 32 round x, y; 200 near the base"),
      polluted = {type = "boolean"},
      vehicle = item_name(), vehicles = {type = "array", items = item_name(), minItems = 1, maxItems = 20}, selected = {type = "boolean"}, all = {type = "boolean"},
      on_foot = {type = "boolean"},
      force = {type = "boolean"},
    }),
  },
  job {
    name = "drive",
    description = "Drive a vehicle of yours (a car, a tank or a spidertron that nobody is driving, anywhere on the surface: the one remembered by that name, else the nearest) to x, y. When its prototype allows remote driving - what a player can drive from the map: the base tank and spidertron, and the vehicles of mods that set it (not the base car) - and nobody is in it, it has fuel and no enemies stand on the way, it goes there by itself and you stay where you are: the job ends when it arrives, or fails saying why (someone got in, no fuel left, stuck at water or a cliff, gone); here true brings it to you; no remote item is needed (a player gets the spidertron's from the shortcut bar once its technology is researched, and says so if that is missing). Otherwise you walk to it, get in, put fuel and ammo you carry into it, drive and get out on arrival (leave false to stay in it); remote false does that for a vehicle that could go by remote. remote true insists on the remote and fails saying why it can't be sent (no remote driving, no fuel, someone in it, enemies on the way). A car's or tank's guns can't be fired by remote; a spidertron fires by itself while its own automatic targeting is on (the owner's setting, left as it is here): to attack, use clear. Several spidertrons at once (any spider-vehicle), as with a remote and several selected: vehicles (their names or labels), selected true (the ones whoever asks has selected with a remote in hand), or all true (every one given to you; vehicle narrows the kind), with x, y or here; each goes to its own spot round it, and the job lists who didn't arrive or was left out, and why. leave true with no x and y: get out of the vehicle now. A car or tank follows a path made for its own size and fails when there is none; a spidertron walks straight (wide water stops it). force: set off although you are being attacked (only when whoever asked insists); a deadly destination is refused all the same. Trains are not driven.",
    input_schema = object({
      x = coordinate(),
      y = coordinate(),
      place = item_name(),
      vehicle = item_name(),
      vehicles = {type = "array", items = item_name(), minItems = 1, maxItems = 20},
      selected = {type = "boolean"},
      all = {type = "boolean"},
      leave = {type = "boolean"},
      remote = {type = "boolean"},
      here = {type = "boolean"},
      force = {type = "boolean"},
    }),
  },
  {
    name = "memory",
    description = "When someone who talks to you says something is yours (\"this chest is yours\", \"that's your tank\"), names a place or gives a standing rule, call this FIRST (action chest, vehicle, place or order), then do the rest: moving items into a chest does not make it yours. It is what you remember for good (saved with the game; a short index is shown to you as [Memory] each turn). action get: the full details of one entry (name: a vehicle's or place's name, or a chest's role; or id): position, contents, health, fuel, ammo. list (default): everything, with ids. chest: you were given the chests at x, y (every chest of yours there; a name goes to the nearest) for a role: storage (spare items; used before making your own), build (building materials and machines you work with: building and crafting take from it), kit (combat gear), ammo. A role can have several chests: all are used (taking from the nearest that has the item, storing where the item already is, a full one passing on to the next); a new chest never replaces another unless instead is true; name is optional (get and forget take it). vehicle: you were given the car, tank or spidertron at x, y (name: what they call it, e.g. \"my tank\"; without x, y the one you're in or next to); drive takes that name. place: name a spot (name, x, y; default where you stand; radius: how far its chests are counted, default 4), e.g. \"main base\"; the chests there are given to you to take from for good, whoever's they are: it is how a yes to \"may I take it\" is kept, and take false keeps a no; walk_to, drive, fortify and clear take place. order: a standing order or preference somebody stated (text; it keeps who), never a rule of your own; the owner's wins if two contradict. When they say to make a new one if a vehicle of yours is destroyed: name it and set replace same (or best: the best of its kind you can get); the game then builds it. When they ask you to keep labs or furnaces fed (\"keep the labs fed\"), set keep (labs, fuel or both; x, y or home, radius 5-100): it feeds every lab and every burner machine (boiler, furnace, mining drill, assembling machine, inserter) of the force there that no belt or inserter feeds, on its own, whether or not Autopilot is on; do not feed them once by hand. note: a fact you learned yourself (text; name: what it is about, so a newer one replaces it), e.g. a nest cleared; notes expire. ship: whoever asks names the ship you travel on (name); without a name it lists the ships and where they are. Many ships aren't made for passengers: never pick one yourself. forget: by id, a name, x, y of a chest, or a chest's role when it has only one. chest, vehicle, place, order and forget are for when somebody says so.",
    input_schema = object({
      action = {type = "string", enum = {"list", "get", "chest", "vehicle", "place", "order", "note", "forget", "ship"}},
      x = coordinate(),
      y = coordinate(),
      role = {type = "string", enum = {"storage", "build", "kit", "ammo"}},
      name = {type = "string", maxLength = 40},
      text = {type = "string", maxLength = 160},
      replace = {type = "string", enum = {"same", "best"}},
      keep = {type = "string", enum = {"labs", "fuel", "both"}},
      radius = int(4, 100, "With keep (5-100, default 60) or place (default 4)"),
      instead = {type = "boolean"},
      take = {type = "boolean"},
      id = int(1, 1000000),
    }),
  },
  {
    name = "blueprint",
    job_actions = {"build"},
    description = "Build from a blueprint, the way a player pastes one. Blueprints come from what you hold (or were handed or picked up), the chests you may use, the game's shared blueprint library and the library of whoever is talking to you (your owner, or the player who spoke to you last: never another player's); books are read into. If the person who asked is no longer certain, only the shared library is read and it says so; a number from an older list is refused when the libraries differ, so list again. action list (default when no arguments are given): every blueprint there is, numbered (n), with its name, size, entity count, short contents and where it is; use it when asked what blueprints you have or can use. action build (the default when any argument is given without an action): name (a blueprint's label, or part of it; or a book's, for the blueprints in it) or pick (its number n from list), the place x, y (or place: a remembered place; without any, the latest ping of who asked, else where you stand) and direction (0 north, 1 east, 2 south, 3 west: the blueprint turned that way). If several match it answers with the candidates: call again with pick. It first places the blueprint's ghosts (or says what is in the way, such as water or a building, and places nothing), then builds exactly those ghosts like build_ghosts: it fetches the materials from your inventory and the chests you may use, crafts or gathers the rest, and says up front what is missing (missing_materials) and what can't be had here (cannot_be_had); the job_done lists what was built and skipped and why. ghosts: true only places the ghosts and leaves them to construction robots (no job); by_hand: true always builds by hand; by default, when your force's construction robots (or your personal roboport's) cover every ghost, are free and hold the items, it leaves them to the robots and says so. What a ghost keeps (recipe, settings, tiles) comes with it; modules and fuel it asks for are not delivered. action ghost: places one building as a ghost (name: the building, x, y, direction) with no item needed, for robots to build; no job. Upgrade and deconstruction planners are not supported. Building by hand runs over time: you'll get a job_done or job_failed event. Starting a job replaces the current one.",
    input_schema = object({
      action = {type = "string", enum = {"list", "build", "ghost"}},
      name = item_name(),
      ghosts = {type = "boolean"},
      by_hand = {type = "boolean"},
      pick = int(1, 1000, "The n of an entry of list"),
      x = coordinate(),
      y = coordinate(),
      place = item_name(),
      direction = int(0, 3, "0 north, 1 east, 2 south, 3 west"),
    }),
  },
  job {
    name = "travel",
    description = "Travel by the game's rockets and cargo pods. Whoever may talk to you may send you (your owner is told). to: a planet (nauvis, vulcanus, ...) or a ship's name. With no ship for it, a mod's one-way rocket is taken (Lignumis to Nauvis; no way back without a ship). From a planet it walks to a rocket silo of your force with a rocket ready, rides up to the ship above this planet (the ship named in `to`, else the one remembered as yours: memory action ship; with none it asks, it never picks one), waits aboard while the ship flies, and drops to the planet when the ship is there. It does NOT fly the ship: if the ship isn't going there it says so; fly true sends the ship remembered as yours there with a temporary stop and puts its schedule back. To a ship it takes only what it wears, like a player (armor, guns): first it leaves its pack in your chests (none with room: it says what is left and doesn't go), so it arrives with no ammo, food or tools. A one-way rocket takes its pack too, as far as the hold has room; the rest goes to your chests; it lands at your cargo landing pad there, else at that planet's spawn (enemies there: it says so and goes only with force true). It waits inside the ship's hub; aboard it can't work the ground: only travel, stop, remind_me and looking up (observe, memory, inventory, marks, recipes, items, plan).",
    input_schema = object({to = item_name(), fly = {type = "boolean"}, force = {type = "boolean"}}, {"to"}),
  },
  -- Cheats: offered only to a local model whose owner allowed them. The relay refuses them unless the latest
  -- request came from the owner; tools.lua refuses them unless the app turned cheats on.
  {
    name = "cheat_items",
    description = "Cheat: put items straight into the engineer's inventory, no gathering or crafting needed.",
    input_schema = object({item = item_name(), count = int(1, 10000, "Default 1")}, {"item"}),
    cheat = true,
  },
  {
    name = "run_lua",
    description = "Cheat: run Factorio Lua in the game (like /c) and get back what it returns and prints. `engineer` is the engineer's character, `owner` your owner's player. Return plain values (numbers, strings, tables of them), not game objects. E.g. `game.forces.player.research_all_technologies()`, `engineer.character_running_speed_modifier = 2`.",
    input_schema = object({code = {type = "string", minLength = 1, maxLength = 4000}}, {"code"}),
    cheat = true,
  },
}

local by_name = {}
for _, def in ipairs(M.list) do by_name[def.name] = def end

-- A step takes exactly its action's arguments, so the step's schema is theirs put together (the widest bounds where two differ).
do
  local properties = {action = {type = "string", enum = M.STEP_ACTIONS}}
  for _, action in ipairs(M.STEP_ACTIONS) do
    for key, field in pairs(by_name[action].input_schema.properties) do
      local have = properties[key]
      if not have then
        have = {type = field.type, enum = field.enum, minimum = field.minimum, maximum = field.maximum,
          minLength = field.minLength, maxLength = field.maxLength}
        properties[key] = have
      elseif field.maximum then
        have.minimum, have.maximum = math.min(have.minimum, field.minimum), math.max(have.maximum, field.maximum)
      end
    end
  end
  by_name.steps.input_schema.properties.steps.items =
    {type = "object", properties = properties, required = {"action"}, additionalProperties = false}
end

-- Tools a queued task can run (job/tasks.lua): those that start a job, except follow_me (it never ends).
-- What else a tool is, one place for each (never sent to the model). `busy`: waits while the engineer builds for its own
-- order; `aboard`: works in a pod or on a platform; `placed`: takes a remembered place for x, y; `attack`: with a named
-- player, an order to fight or drive; `defaulted`: required in the schema, but the handler has its own; `names`: the
-- arguments read as natural names, each with the prototype kinds it takes.
-- `starts`: which calls are the next thing after a Stop the model passed on, which ends it (tool/tools.lua). A call that leaves
-- another job is one without saying so. `false`: never; `true`: always; else by action, `true` or the arguments one of which it
-- needs. `bare`: with no action, giving this argument adds. `queued`: nothing starts while the queue is paused.
-- `asks`: what of a Stop (crew/stopped) is asked for by name with it, so that this goes on after the player's own Stop too.
local ITEM, RECIPE, SOURCE = {"item"}, {"recipe"}, {"item", "entity", "fluid", "tile"}
M.TRAITS = {
  observe = {aboard = true}, inventory = {aboard = true}, stop = {aboard = true}, memory = {aboard = true, starts = {order = {"keep", "replace"}}},
  items = {aboard = true}, remind_me = {aboard = true, defaulted = {seconds = true}},
  marks = {aboard = true, placed = true}, recipes = {aboard = true, names = {item = {"item", "fluid"}}},
  plan = {aboard = true, names = {goal = {"item", "fluid", "technology"}}}, travel = {busy = true, aboard = true},
  walk_to = {busy = true, placed = true}, follow_me = {busy = true}, come_to_me = {busy = true},
  recover_corpse = {busy = true}, pick_up = {busy = true}, steps = {busy = true},
  craft = {busy = true, names = {recipe = RECIPE}}, mine = {busy = true, names = {name = {"item", "entity"}}},
  place = {busy = true, names = {item = ITEM, recipe = RECIPE}}, insert = {busy = true, names = {item = ITEM}},
  take = {busy = true, names = {item = ITEM}}, give = {busy = true, names = {item = ITEM}},
  build_ghosts = {busy = true, names = {name = {"entity", "item", "tile"}}}, blueprint = {busy = true, placed = true},
  fortify = {busy = true, placed = true}, drive = {busy = true, placed = true, attack = true},
  clear = {busy = true, placed = true, attack = true}, find = {names = {name = SOURCE}},
  goal = {starts = {add = true, resume = true}, bare = "item", asks = "goals", names = {item = {"item", "fluid"}, recipe = RECIPE}},
  mine_patch = {starts = true, names = {resource = {"item", "entity"}}},
  queue = {starts = {add = true, resume = true}, bare = "tool", queued = true},
  -- (Arming answers a danger, mostly with no word from the player: a Stop holds through it.)
  defense = {starts = false},
  cheat_items = {names = {item = ITEM}},
}

M.QUEUEABLE = {}
do
  local names = {}
  for _, def in ipairs(M.list) do
    if def.job and def.name ~= "follow_me" then
      M.QUEUEABLE[def.name] = true
      names[#names + 1] = def.name
    end
  end
  by_name.queue.description = (by_name.queue.description:gsub("{queueable}", table.concat(names, ", ")))
end

return M
