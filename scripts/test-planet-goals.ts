// One basic local goal per start (scripts/planets.ts), keep-busy off, the engineer with only what a fresh
// start gives (the mod's kit; Obsidiax's failed-engineer chest), run at SPEED for up to MINUTES game minutes,
// stopping once the case's expectation is met, the goal is complete, or it has sat blocked doing nothing.
// Prints per run: the profile status, the goal at creation (status, reason, fed, why_by_hand, plan), what the
// engineer did (build log, jobs, failures), what got made and where it got stuck; then a summary table, and
// fails when a case's expectation isn't met. PLANET=a,b picks cases (default all seven).
import { strict as assert } from "node:assert";
import { PLANETS, startPlanet, type PlanetName } from "./planets";

const SPEED = Number(Bun.env.SPEED ?? 20);
const MINUTES = Number(Bun.env.MINUTES ?? 20);
/** Real seconds a run may take at most, whatever the game speed reached. */
const WALL = Number(Bun.env.WALL ?? 900);
/** Game minutes a goal may sit BLOCKED with nothing new in the build log before the run stops. */
const IDLE = Number(Bun.env.IDLE ?? 3);

/** What a run reached: the goal's status and reason, its product in chests, the whole goal as created, and
 * the run's own `probe` (Lua printing JSON) as last read. */
type Got = { status: string; reason: string; chests: number; created: any; plantsLost: number; probe: any };
/** A case's expectation: an error text when it isn't met yet (or never will be), else null. */
type Expect = (g: Got) => string | null;
const complete: Expect = (g) => (g.status === "COMPLETE" ? null : `wanted COMPLETE, got ${g.status} ${g.reason}`);
const produces: Expect = (g) => (g.chests > 0 ? null : `wanted some in the goal's chests, got none (${g.status} ${g.reason})`);
/** What a run's `after` checks get once the expectation is met, with the game still at SPEED. */
type After = { world: Awaited<ReturnType<typeof startPlanet>>; created: any; final: any; log: string[] };
type Run = {
  planet: PlanetName; item: string | "auto"; per_minute: number; expect: Expect; why: string; minutes?: number; probe?: string;
  /** The recipe the goal is pinned to (the goal tool's `recipe`). */
  recipe?: string;
  /** Called with each probe reading and the game minutes so far (to track things over the run). */
  watch?: (probe: any, gameMin: number) => void;
  /** More checks once the expectation is met (asserts; a throw fails the run). Returns what it saw. */
  after?: (a: After) => Promise<string>;
  /** Done before the goal is added (research by script, items given); returns what it did, printed. */
  setup?: (world: Awaited<ReturnType<typeof startPlanet>>) => Promise<string>;
  /** Run until the expectation is met even once the goal is COMPLETE (a farm completes at its first harvest). */
  keepGoing?: boolean;
  /** No goal: keep-busy on from the fresh start (its own milestones off Nauvis); `item` only labels the run. */
  keepBusy?: boolean;
};

// Lignumis's stone-brick goal is a self-running line with this world's parts: burner drills (made with gold
// plates) dropping stone into stone furnaces, a burner inserter and wooden chests, no pole, nobody carrying
// stone; its chests hold only bricks (burner inserters are primed with fuel when placed: with Lignumis's
// burner leech an empty one takes peat out of its furnace and drops some into the chest), and peat put into
// one by hand is taken out again by the goal's maintenance.
async function lignumisLine({ world, created, final, log }: After) {
  const { lua, server, game, surface } = world;
  const S = JSON.stringify(surface);
  try {
    assert.deepEqual([surface, world.planet], ["lignumis", "lignumis"], "the engineer is on Lignumis");
    assert.equal(created.fed, "by its own drills", "planned as a self-running line");
    assert.equal(final?.fed, "by its own drills", "still a self-running line at the end");
    const parts = `local o={} for _,t in pairs({"burner-mining-drill","stone-furnace","burner-inserter","wooden-chest","small-electric-pole","inserter"}) do o[#o+1]=t.."="..game.surfaces[${S}].count_entities_filtered{name=t} end rcon.print(table.concat(o," "))`;
    const built = await lua(parts);
    console.log(`  line parts: ${built}`);
    assert.match(built, /burner-inserter=[1-9]/, "a burner inserter");
    assert.match(built, /small-electric-pole=0/, "no poles");
    assert.match(built, / inserter=0/, "no electric inserters");
    const drills = Number(await lua(`local n=0 for _,d in pairs(game.surfaces[${S}].find_entities_filtered{name="burner-mining-drill"}) do local t=d.drop_target if t and t.type=="furnace" then n=n+1 end end rcon.print(n)`));
    console.log(`  drills into furnaces: ${drills}`);
    assert.ok(drills >= 1, "burner drills (made with gold plates) drop stone into the furnaces");
    assert.ok(!log.some((t) => /feeding the stone-brick machines/.test(t)), "nobody carries stone to the furnaces");
    const chests = `local o={} for _,c in pairs(game.surfaces[${S}].find_entities_filtered{type="container",force="player"}) do local t={} for _,it in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do t[#t+1]=it.name.."="..it.count end o[#o+1]=c.name.."@"..c.position.x..","..c.position.y.."["..table.concat(t," ").."]" end rcon.print(table.concat(o," | "))`;
    const unprimed = Number(await lua(`local n=0 for _,i in pairs(game.surfaces[${S}].find_entities_filtered{name="burner-inserter"}) do if i.get_fuel_inventory().is_empty() then n=n+1 end end rcon.print(n)`));
    console.log(`  chests: ${await lua(chests)} | burner inserters without fuel: ${unprimed}`);
    const onlyBricks = async () => {
      const listed = await lua(chests);
      const items = [...listed.matchAll(/([\w-]+)=\d+/g)].map((m) => m[1]);
      return listed && items.every((i) => i === "stone-brick") ? listed : null;
    };
    const clean = await server.until("only stone-brick in the goal's chests", 120, onlyBricks, 1000);
    console.log(`  chests after maintenance: ${clean}`);
    // Peat dropped into a goal chest (as a leeching inserter did) is taken out and kept as fuel.
    const peat = '__ai-engineer__ rcon.print(storage.engineers[0].entity.get_item_count("peat"))';
    const peatBefore = await lua(peat);
    await lua(`local c=game.surfaces[${S}].find_entities_filtered{name="wooden-chest",force="player"}[1] c.insert{name="peat",count=3} rcon.print(1)`);
    const cleaned = await server.until("the peat taken out of the goal's chest", 120, onlyBricks, 1000);
    console.log(`  chests after stray peat: ${cleaned} | peat held: ${peatBefore} -> ${await lua(peat)}`);
    return `self-running line: ${drills} drills into furnaces, ${built}; chests only stone-brick, stray peat taken out`;
  } catch (error) {
    const seen = await game.tool("observe", { radius: 16 }).catch(() => null);
    if (seen?.ok) console.error("  observe:", JSON.stringify((seen.result as any).engineer).slice(0, 2000));
    const machines = await lua(`local st={} for k,v in pairs(defines.entity_status) do st[v]=k end local o={} for _,m in pairs(game.surfaces[${S}].find_entities_filtered{type={"mining-drill","furnace","inserter","container"},force="player"}) do local c={} for _,i in pairs({1,2,3,4}) do local inv=m.get_inventory(i) if inv then for _,it in pairs(inv.get_contents()) do c[#c+1]=it.name.."="..it.count end end end o[#o+1]=m.name.."@"..m.position.x..","..m.position.y.." "..tostring(m.status and st[m.status]).." ["..table.concat(c," ").."]" end rcon.print(table.concat(o," | "))`).catch(() => "");
    console.error(`  drills, furnaces, inserters, chests: ${machines}`);
    throw error;
  }
}

// Lignumis's wood: trees give 4 a mine, a peat tile 0.45 (a 10% by-product), so gathering wood hand-mines
// trees and the peat that comes in meanwhile stays small. Peat counted as it rises in the engineer's
// inventory while its job is about wood; the first machine-made pack's game minute is noted.
const WOOD_PEAT_MAX = 100;
const WOOD_FIRST_PACK = 25;
const wood = { peat: 0, lastPeat: -1, firstPack: null as number | null };

// A goal for a plant's product says it harvests existing plants (the executor waits for growing ones and never
// plants or replants a farm), and never claims drills or a line.
const HARVESTS = /harvests existing [\w-]+(, [\w-]+)* near home and waits for growing ones; nothing plants or replants them/;
function plantGoal(g: Got, item: string, plant: string) {
  const c = g.created;
  const text = `${c.reason ?? ""} ${c.fed ?? ""} ${c.why_by_hand ?? ""}`;
  if (!new RegExp(`NOT_MADE: ${item} is harvested from existing [^;]*${plant}[^;]* near home \\(nothing plants or replants them\\), so it can't be a goal yet`).test(c.reason ?? ""))
    return `wanted NOT_MADE harvested from existing ${plant}, got ${c.status} ${c.reason}`;
  if (!HARVESTS.test(c.fed ?? "") || !HARVESTS.test(c.why_by_hand ?? "")) return `wanted fed and why_by_hand to say it harvests existing plants: ${c.fed} | ${c.why_by_hand}`;
  if (/its own drills|self-running|by the main bus/.test(text)) return `claims a line: ${text}`;
  if (!/To farm it with an agricultural tower: \S/.test(c.reason ?? "")) return `wanted the reason to say what farming it lacks: ${c.reason}`;
  if (g.plantsLost > 0) return `${g.plantsLost} plants destroyed while still growing`;
  return null;
}

// Farms (farm.lua): the farm goal's state as the probe reads it (its tower, chest, seeds, power, frozen).
const FARM_PROBE =
  `local rec = storage.engineers[0] local s = rec.entity.surface local goal ` +
  `for _, x in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do if x.farm then goal = x end end ` +
  `if not goal then rcon.print("{}") return end local F, S = goal.farm, goal.farm.site ` +
  `local o = {status = goal.status, seeds = F.out_of_seeds or "", harvested = F.harvested, chest_max = F.chest_max or 0, growing = F.growing or 0, left = F.seeds_left or 0, ` +
  `bonus = S and S.bonus or 0, cells = S and S.cells or 0, others = {}, chest = {}, tower = false, ` +
  `auto = rec.auto and rec.auto.status or "", crafting = rec.crafting and true or false, queue = rec.entity.crafting_queue_size, ` +
  `paused_s = math.max(0, math.floor(((rec.auto and rec.auto.pause_until or 0) - game.tick) / 60))} ` +
  `if S then local t = s.find_entities_filtered{name = F.entity, position = S.tower, radius = 0.6}[1] o.tower = t ~= nil ` +
  `if t then local ok, fr = pcall(function() return t.frozen end) o.frozen = ok and fr or false o.powered = (not F.electric) or t.is_connected_to_electric_network() ` +
  `o.in_tower = t.get_inventory(defines.inventory.agricultural_tower_input).get_item_count(F.seed) o.at = t.position end ` +
  `local c = s.find_entities_filtered{type = "container", force = "player", position = S.chest, radius = 0.5}[1] ` +
  `if c then for _, it in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do o.chest[it.name] = (o.chest[it.name] or 0) + it.count end end ` +
  `local ins = s.find_entities_filtered{type = "inserter", force = "player", position = S.inserter, radius = 0.5}[1] ` +
  `if ins then local fi = ins.get_fuel_inventory() local f = fi and fi.get_contents()[1] o.inserter = (f and (f.name .. "=" .. f.count) or "no fuel") .. ` +
  `(ins.held_stack.valid_for_read and (", holding " .. ins.held_stack.name) or "") end ` +
  `local ok = {} local names = {} for _, n in ipairs(F.products) do names[#names + 1] = n end ` +
  // (The tower also harvests the wild plants of other kinds in its area: their products are a harvest too.)
  `for _, w in ipairs(S and S.wild or {}) do local pr = prototypes.entity[w].mineable_properties for _, x in ipairs(pr and pr.products or {}) do names[#names + 1] = x.name end end ` +
  `for _, n in ipairs(names) do ok[n] = true local it = prototypes.item[n] local r = it and it.spoil_result if r then ok[r.name] = true end end ` +
  `local stray = {} for n in pairs(o.chest) do if not ok[n] then stray[#stray + 1] = n end end table.sort(stray) if #stray > 0 then o.stray = stray end ` +
  `for _, x in pairs(s.find_entities_filtered{area = F.area, force = "player"}) do local ty = x.type ` +
  `if not x.prototype.hidden and ty ~= "agricultural-tower" and ty ~= "inserter" and ty ~= "container" and ty ~= "electric-pole" and ty ~= "character" then o.others[#o.others + 1] = x.name end end end ` +
  `if #o.others == 0 then o.others = nil end o.wild = S and S.wild rcon.print(helpers.table_to_json(o))`;
// Prints the farm's chest and tower whenever they change (what the harvest does over the run).
let farmSeen = "";
function farmWatch(p: any, min: number) {
  const now = `chest ${JSON.stringify(p.chest ?? {})}, inserter ${p.inserter ?? "-"}, engineer ${p.auto ?? "-"}, tower seeds ${p.in_tower ?? "-"}, growing ${p.growing}, harvested ${p.harvested}`;
  if (now !== farmSeen) console.log(`  farm [${min.toFixed(1)}m]: ${now}`);
  farmSeen = now;
}
// A fluid line's state: its pump and what it pumps, its pipes, its machine (frozen?), parts that freeze and
// aren't kept warm (site.needs_heat without a heat source or the compat pack's heating), farm goals.
const FLUID_PROBE =
  `local M = {} for k, v in pairs(package.loaded) do if k:find("scripts.fluid_line") then M.FL = v end end ` +
  `local rec = storage.engineers[0] local s = rec.entity.surface local goal, farms = nil, 0 ` +
  `for _, x in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do if x.fluid then goal = x end if x.farm then farms = farms + 1 end end ` +
  `local o = {farms = farms, pipes = 0, cold_parts = 0} local F = goal and goal.block and goal.block.fluid ` +
  `if F then local pump = s.find_entities_filtered{name = F.pump.entity, position = F.pump.position, radius = 0.6}[1] o.pump = pump ~= nil ` +
  `o.source = pump and pump.get_fluid_source_fluid() or nil ` +
  `for _, p in ipairs(F.pipes) do if s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1] then o.pipes = o.pipes + 1 end end ` +
  `local m = s.find_entities_filtered{name = F.machine.entity, position = F.machine.position, radius = 0.6}[1] o.foundry = m ~= nil ` +
  `if m then local ok, fr = pcall(function() return m.frozen end) o.frozen = ok and fr or false o.lava = m.get_fluid_count("lava") o.made = m.products_finished end ` +
  `for _, x in pairs(s.find_entities_filtered{area = goal.block.area, force = "player"}) do if x.type ~= "character" and not x.prototype.hidden and not M.FL.warm(s, x.name, x.position, 0) then o.cold_parts = o.cold_parts + 1 end end ` +
  `local t = goal.tasks[#goal.tasks - 1] o.built = t and t.status o.build_reason = t and t.reason ` +
  `local code, why, st = M.FL.diagnose(rec, goal, true) local ok = not (code and st) o.connected = ok o.why = why end rcon.print(helpers.table_to_json(o))`;
const FED_FARM = /^planted by a tower \([\w-]+(, not placed yet| at \{.*\})\); seeds: (finite \(\d+ [\w-]+ left\)|self-seeding)$/;
/** A farm run's expectation: an ACTIVE farm goal at creation (fed honest), a tower placed outside other machines' way,
 * warm, seeded, its harvest counted; then `more` (planet specifics). */
function farmGoal(seed: string, more: (p: any, g: Got) => string | null): Expect {
  return (g) => {
    const c = g.created;
    if (c.status !== "ACTIVE") return `wanted an ACTIVE farm goal, got ${c.status} ${c.reason}`;
    if (!FED_FARM.test(c.fed ?? "")) return `wanted fed to say planted by a tower and how the seeds go: ${c.fed}`;
    if (/self-running|its own drills/.test(c.fed ?? "") ) return `claims a line: ${c.fed}`;
    const p = g.probe ?? {};
    if (!p.tower) return `no tower placed yet (${g.status} ${g.reason})`;
    if (p.others) return `other machines in the farm's area: ${p.others.join(", ")}`;
    if (p.frozen) return "the tower is frozen";
    if (p.powered === false) return "the tower has no power";
    if (!(p.growing > 0) && !(p.in_tower > 0) && !(p.harvested > 0)) return `no ${seed} in the tower or planted yet`;
    if (g.plantsLost > 0) return `${g.plantsLost} plants destroyed while still growing`;
    return more(p, g);
  };
}

// Upkeep of the Obsidiax fluid line (commit 4), once it has made seeds: a pipe destroyed by script is named in
// the goal's status and put back by the engineer, and output resumes; the foundry burns past its first batch of
// cubes, more taken from the starter chest; with its chest full the status says so and nothing gets rebuilt.
async function fluidUpkeep({ world }: After) {
  const { lua, server } = world;
  const G = MOD(`if k:find("scripts.fluid_line") then M.FL = v end`) +
    `local rec = storage.engineers[0] local s = rec.entity.surface local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local F = goal.block.fluid `;
  const state = async () => JSON.parse(await lua(G + `local m = M.FL.machine(rec, goal) local pipes = 0 ` +
    `for _, p in ipairs(F.pipes) do if s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1] then pipes = pipes + 1 end end ` +
    `local cubes = 0 for _, c in pairs(s.find_entities_filtered{name = "failed-engineer"}) do cubes = cubes + c.get_item_count("obsidiax-obsidian-cube") end ` +
    `rcon.print(helpers.table_to_json({made = m and m.products_finished or 0, pipes = pipes, total = #F.pipes, cubes = cubes, ` +
    `problem = goal.fluid_problem or "", told = F.told or "", last = F.last_break and F.last_break.text or "", job = rec.job and rec.job.describe or "-"}))`));
  const s0 = await state();
  const gone = await lua(G + `local p = F.pipes[math.ceil(#F.pipes / 2)] s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1].destroy() rcon.print(serpent.line(p))`);
  console.log(`  upkeep: made ${s0.made}, chest cubes ${s0.cubes}; destroyed the pipe at ${gone}`);
  const named = await server.until("the break named", 120, async () => {
    const st = await state();
    return /the pipe at .* is missing/.test(`${st.problem} ${st.told} ${st.last}`) ? st : null;
  }, 250);
  console.log(`  upkeep: named "${named.problem || named.told || named.last}"`);
  const back = await server.until("the pipe put back", 300, async () => {
    const st = await state();
    return st.pipes === st.total ? st : null;
  }, 500);
  console.log(`  upkeep: pipe back (job ${back.job}), made ${back.made}`);
  const resumed = await server.until("output resumed", 300, async () => {
    const st = await state();
    return st.made >= back.made + 3 ? st : null;
  }, 1000);
  console.log(`  upkeep: output resumed, made ${resumed.made}, problem "${resumed.problem}"`);
  const burned = await server.until("the foundry past its first cubes", 400, async () => {
    const st = await state();
    // (Taken 3 at a time as its fuel slot empties: the chest down to 1 means 9 taken, so it burned at least 6.)
    return st.cubes <= 1 && st.made > resumed.made ? st : null;
  }, 1000);
  console.log(`  upkeep: ${10 - burned.cubes} cubes taken from the starter chest so far, made ${burned.made}`);
  // The chest full: said, and no rebuilding meanwhile.
  await lua(G + `local c = s.find_entities_filtered{name = "wooden-chest", position = F.chest, radius = 0.6}[1] c.get_inventory(defines.inventory.chest).set_bar(1) rcon.print(1)`);
  const full = await server.until("the full chest said", 200, async () => {
    const st = await state();
    return /^OUTPUT_FULL/.test(st.problem) ? st : null;
  }, 500);
  let rebuilds = 0;
  for (let i = 0; i < 20; i++) {
    const st = await state();
    if (/building the .* fluid line|putting/.test(st.job)) rebuilds++;
    await Bun.sleep(500);
  }
  assert.equal(rebuilds, 0, `no rebuilding while the chest is full and nothing is missing (${full.problem})`);
  // A part destroyed while the chest is full is still put back (only a missing part starts a rebuild; a full chest
  // never does, nor stops one).
  await lua(G + `local p = F.pipes[1] s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1].destroy() rcon.print(1)`);
  const mended = await server.until("a pipe destroyed with the chest full put back", 300, async () => {
    const st = await state();
    return st.pipes === st.total && /^OUTPUT_FULL/.test(st.problem) ? st : null;
  }, 500);
  console.log(`  upkeep: with the chest full, the destroyed pipe put back ("${mended.problem}")`);
  await lua(G + `local c = s.find_entities_filtered{name = "wooden-chest", position = F.chest, radius = 0.6}[1] c.get_inventory(defines.inventory.chest).set_bar() rcon.print(1)`);
  // A pipe the owner mined (control.lua's mined handler: goals.part_removed, called here as a player's mining would)
  // isn't put back: said once, the line down until it's back.
  const removed = await lua(G + `local p = F.pipes[#F.pipes] local x = s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1] ` +
    `for k, v in pairs(package.loaded) do if k:find("scripts.goals") then v.part_removed(x) end end x.destroy() rcon.print(serpent.line(p))`);
  const down = await server.until("the owner's removal said", 120, async () => {
    const st = await state();
    return /^OWNER_REMOVED: the owner removed the pipe at .*; the line is down until it's back or the goal is cancelled/.test(st.problem) ? st : null;
  }, 500);
  let putBack = 0, jobs = 0;
  for (let i = 0; i < 20; i++) {
    const st = await state();
    if (st.pipes === st.total) putBack++;
    if (/fluid line/.test(st.job)) jobs++;
    await Bun.sleep(500);
  }
  assert.ok(putBack === 0 && jobs === 0, `a pipe the owner removed isn't put back (back ${putBack}, line jobs ${jobs})`);
  await lua(G + `local p = helpers.json_to_table(helpers.table_to_json(F.pipes[#F.pipes])) s.create_entity{name = "pipe", position = p, force = "player"} rcon.print(1)`);
  const whole = await server.until("the line whole again once the owner's pipe is back", 120, async () => {
    const st = await state();
    return st.pipes === st.total && !/OWNER_REMOVED|MISSING_PART/.test(st.problem) ? st : null;
  }, 500);
  console.log(`  upkeep: the owner's removal at ${removed} said ("${down.problem}"), not put back; whole again ("${whole.problem}")`);
  return `the break named, the pipe put back, output resumed (${resumed.made}), ${10 - burned.cubes} cubes taken from the chest, ` +
    `"${full.problem}" with no rebuild, a pipe destroyed then put back, the owner's removal left alone`;
}

const MOD = (mods: string) => `__ai-engineer__ local M = {} for k, v in pairs(package.loaded) do ${mods} end `;

// Belt lines (belt_line.lua, docs/plans/belt-lines.md): the probe counts, in the job running at each reading, the
// steps inserting the line's ore into one of its furnaces (nobody may carry ore to a belt-fed furnace).
const BELT_PROBE =
  `local rec = storage.engineers[0] local goal for _, x in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do if x.line then goal = x end end ` +
  `local o = {job = rec.job and rec.job.describe or "-", hand = 0, placed = false} ` +
  `if goal and goal.block and goal.block.belt then local L = goal.block.belt local ing = prototypes.recipe[goal.line.recipe].ingredients[1].name ` +
  `for _, st in ipairs(rec.job and rec.job.steps or {}) do if st.action == "insert" and st.item == ing then for _, p in ipairs(L.furnaces) do ` +
  `if math.abs(st.x - p.x) < 1.5 and math.abs(st.y - p.y) < 1.5 then o.hand = o.hand + 1 end end end end o.placed = goal.block.placed or false end ` +
  `rcon.print(helpers.table_to_json(o))`;
const belt = { hand: 0 };
// The line's state: its output chests' sum, each lane's contents along its belt, drills dropping onto it, the fuel chest.
const beltState = (id: string, item: string) => MOD("") +
  `local rec = storage.engineers[0] local s = rec.entity.surface local goal for _, x in pairs(storage.goals[0].list) do if x.id == "${id}" then goal = x end end ` +
  `local L = goal.block.belt local out = 0 for _, p in ipairs(L.chests) do local c = s.find_entities_filtered{type = "container", position = p, radius = 0.5}[1] if c then out = out + c.get_item_count("${item}") end end ` +
  `local lanes = {{n = 0}, {n = 0}} for _, p in ipairs(L.belts) do local bt = s.find_entities_filtered{type = "transport-belt", position = p, radius = 0.3}[1] ` +
  `if bt then for i = 1, 2 do for _, it in pairs(bt.get_transport_line(i).get_contents()) do lanes[i][it.name] = (lanes[i][it.name] or 0) + it.count lanes[i].n = lanes[i].n + it.count end end end end ` +
  `local onto = 0 for _, p in ipairs(L.drills) do local d = s.find_entities_filtered{type = "mining-drill", position = p, radius = 0.5}[1] ` +
  `if d and s.find_entities_filtered{type = "transport-belt", position = d.drop_position, radius = 0.3}[1] then onto = onto + 1 end end ` +
  `local fd, fdn, feed = 0, 0, 0 for _, x in ipairs(L.feeder and L.feeder.drills or {}) do fdn = fdn + 1 local d = s.find_entities_filtered{type = "mining-drill", position = x.position, radius = 0.5}[1] ` +
  `if d and d.mining_target and s.find_entities_filtered{type = "transport-belt", position = d.drop_position, radius = 0.3}[1] then fd = fd + 1 end end ` +
  `for _, x in ipairs(L.feeder and L.feeder.belts or {}) do local bt = s.find_entities_filtered{type = "transport-belt", position = x.position, radius = 0.3}[1] ` +
  `if bt then feed = feed + bt.get_transport_line(1).get_item_count(goal.line.fuel or "") + bt.get_transport_line(2).get_item_count(goal.line.fuel or "") end end ` +
  `local fc = L.fuel_chest and s.find_entities_filtered{type = "container", position = L.fuel_chest, radius = 0.5}[1] ` +
  `rcon.print(helpers.table_to_json({tick = game.tick, out = out, lanes = lanes, onto = onto, drills = #L.drills, furnaces = #L.furnaces, belts = #L.belts, ` +
  `fuel = goal.line.fuel or "", ore = prototypes.recipe[goal.line.recipe].ingredients[1].name, fuel_chest = fc and fc.get_item_count(goal.line.fuel) or -1, ` +
  `ore_lane = L.ore_lane, fuel_lane = L.fuel_lane, problem = goal.belt_problem or "", status = goal.status, ` +
  `fuel_drills = fdn, fuel_drills_onto = fd, feeder_fuel = feed, chests = s.count_entities_filtered{type = "container", force = "player"}}))`;
/** A belt line's delivery: fed by its own drills on a belt, every drill dropping onto it, ore only on one lane and
 * fuel only on the other, nobody carrying ore to its furnaces; then, after warm-up, its own output chests counted
 * over a full game minute against the goal's rate; then the fuel chest drained, refilled and output going on. */
/** Build-log lines that mine fuel by hand after the goal first measured its rate (the line running). */
function handMined(log: string[]) {
  const from = log.findIndex((t) => /is automated: /.test(t));
  return from < 0 ? 0 : log.slice(from).filter((t) => /\bmining (coal|peat)\b|gathering [\w-]+ for fuel/.test(t)).length;
}
const beltLine = (beltOpts: { tol?: number; patch?: [number, number, number, number]; fitted?: boolean; skipped?: boolean; partial?: boolean; low?: [number, number]; built?: boolean } = {}) => async ({ world, created, final, log }: After) => {
  const { lua, server } = world;
  const item = created.item as string, rate = Math.round((created.target_per_second as number) * 60); // (the goal's rate a minute, the unit this test measures in)
  assert.match(created.fed ?? "", /^by its own drills on a belt \(/, `planned as a belt line: ${created.fed}`);
  assert.match(created.fed ?? "", /, [\d.]+ [\w-]+\/s in all/, `fed says the fuel a second: ${created.fed}`);
  const read = async () => JSON.parse(await lua(beltState(created.id, item))) as any;
  // The site search's worst case, run on a copy of the goal: every layout and (with fuel drills) every feeder checked
  // in full, none taken, call by call (belt_line.step, one call a tick in play), each call timed by the profiler.
  const steps = await lua(MOD(`if k:find("scripts.belt_line") then M.B = v end`) +
    `local rec = storage.engineers[0] local goal for _, x in pairs(storage.goals[0].list) do if x.id == "${created.id}" then goal = x end end ` +
    `local copy = {line = goal.line, kit = goal.kit, item = goal.item} local home = rec.auto.home or rec.entity.position local done, n, calls = false, nil, 0 ` +
    `while not done and calls < 500 do calls = calls + 1 local p = helpers.create_profiler() local _, code, k = M.B.step(rec, copy, home, {}, true) p.stop() ` +
    `rcon.print({"", "call ", calls, ": ", p}) if code then done, n = true, k end end rcon.print("tried " .. tostring(n) .. " of " .. M.B.TRIES)`);
  const times = [...steps.matchAll(/Duration: ([\d.]+)ms/g)].map((m) => Number(m[1]));
  const most = Math.max(...times);
  console.log(`  site search worst case: ${times.length} calls, ${steps.match(/tried .*/)?.[0]} layouts; the longest call ${most.toFixed(1)} ms, all ${times.reduce((a, b) => a + b, 0).toFixed(1)} ms ` +
    `(${times.map((t) => t.toFixed(1)).join(" ")})`);
  assert.ok(most <= 15, `no call of the site search takes more than 15 ms (the longest: ${most.toFixed(1)} ms)`);
  if (beltOpts.fitted) {
    // The crescent: no compact row of the line's drills fully on the ore anywhere on it (every iron tile within 230 of
    // home, the crescent's, a corner, in the four frames), and the line built is the patch-fitted one, its drills on the ore and no other resource.
    const fit = JSON.parse(await lua(MOD(`if k:find("scripts.frame") then M.F = v end`) +
      `local s = game.surfaces.nauvis local goal for _, x in pairs(storage.goals[0].list) do if x.id == "${created.id}" then goal = x end end ` +
      `local ore = {} for _, r in pairs(s.find_entities_filtered{name = "iron-ore", position = {0, 0}, radius = 230}) do ore[math.floor(r.position.x) .. "," .. math.floor(r.position.y)] = true end ` +
      `local function on(x, y) return ore[math.floor(x) .. "," .. math.floor(y)] end local compact = 0 ` +
      `for k in pairs(ore) do local cx, cy = k:match("(-?%d+),(-?%d+)") local o = {x = tonumber(cx), y = tonumber(cy)} for dir = 0, 3 do local m = M.F.make(dir) local all = true ` +
      `for i = 0, goal.line.drills - 1 do local d = M.F.at(m, o, 2 * i + 1, 1) if not (on(d.x - 1, d.y - 1) and on(d.x, d.y - 1) and on(d.x - 1, d.y) and on(d.x, d.y)) then all = false break end end ` +
      `if all then compact = compact + 1 end end end local L = goal.block.belt local touch, other = 0, 0 ` +
      `for _, d in ipairs(L.drills) do local area = {{d.x - 1, d.y - 1}, {d.x + 1, d.y + 1}} if s.count_entities_filtered{area = area, name = "iron-ore"} > 0 then touch = touch + 1 end ` +
      `other = other + s.count_entities_filtered{area = area, type = "resource"} - s.count_entities_filtered{area = area, name = "iron-ore"} end ` +
      `local tiles, least, gap, low = 0, nil, 0, 0 for i, d in ipairs(L.drills) do local a = 0 ` +
      `for _, r in pairs(s.find_entities_filtered{area = {{d.x - 1, d.y - 1}, {d.x + 1, d.y + 1}}, name = "iron-ore"}) do tiles = tiles + 1 a = a + r.amount ` +
      `${beltOpts.low ? `if math.floor(r.position.x) == ${beltOpts.low[0]} and math.floor(r.position.y) == ${beltOpts.low[1]} then low = low + 1 a = a - r.amount end ` : ""}end ` +
      `least = math.min(least or a, a) local p = L.drills[i - 1] if p then gap = math.max(gap, math.abs(d.x - p.x) + math.abs(d.y - p.y)) end end ` +
      `rcon.print(helpers.table_to_json({compact = compact, fitted = L.fitted or false, drills = #L.drills, touch = touch, other = other, belts = #L.belts, tiles = tiles, least = least, gap = gap, low = low}))`)) as any;
    console.log(`  fitted patch: ${fit.compact} compact rows on the ore; fitted line ${fit.fitted}, ${fit.drills} drills (${fit.touch} on the ore, ${fit.tiles} ore tiles under them, ` +
      `${fit.other} other resource tiles, the least ore under one ${fit.least}${beltOpts.low ? " not counting the low tile" : ""}, widest drill spacing ${fit.gap}, on the low tile ${fit.low}), ${fit.belts} belt tiles`);
    // (Where buildings stand on the ore, compact rows are on the ore but have no room: `built`.)
    if (!beltOpts.built) assert.equal(fit.compact, 0, "no compact row of the line's drills fully on the patch");
    assert.ok(fit.fitted, "the line built is the patch-fitted one");
    assert.equal(fit.touch, fit.drills, "every drill on the ore");
    assert.equal(fit.other, 0, "no drill on another resource");
    // (A burner drill mines 0.25 ore a second: 2 game hours is 1,800. With `low`, the low tile isn't counted: no drill
    // relies on it.)
    assert.ok(fit.least >= 1800, `the ore under every drill lasts 2 game hours${beltOpts.low ? " without the low tile" : ""} (the least: ${fit.least})`);
    if (beltOpts.partial) assert.ok(fit.tiles < 4 * fit.drills, `partly covered drills (${fit.tiles} ore tiles under ${fit.drills} drills)`);
    if (beltOpts.skipped) assert.ok(fit.gap > 2, `a drill slot skipped (widest spacing ${fit.gap})`);
    assert.match(final?.fed ?? "", /fitted to the patch's shape, so its output drops as its edge drills run dry/, `fed says it's fitted: ${final?.fed}`);
  }
  const s0 = await read();
  console.log(`  belt line: ${s0.drills} drills, ${s0.furnaces} furnaces, ${s0.belts} belt tiles; fuel ${s0.fuel}, chest ${s0.fuel_chest}`);
  assert.equal(s0.onto, s0.drills, "every drill drops onto the belt");
  const lanes = await server.until("ore on one lane and fuel on the other", 120, async () => {
    const st = await read();
    const ore = st.lanes[st.ore_lane - 1], fuel = st.lanes[st.fuel_lane - 1];
    return ore[st.ore] > 0 && fuel[st.fuel] > 0 ? st : null;
  }, 500);
  const ore = lanes.lanes[lanes.ore_lane - 1], fuel = lanes.lanes[lanes.fuel_lane - 1];
  console.log(`  lanes: ore lane ${JSON.stringify(ore)}, fuel lane ${JSON.stringify(fuel)}`);
  assert.equal(ore[lanes.ore], ore.n, `only ${lanes.ore} on the ore lane: ${JSON.stringify(ore)}`);
  assert.equal(fuel[lanes.fuel], fuel.n, `only ${lanes.fuel} on the fuel lane: ${JSON.stringify(fuel)}`);
  assert.equal(belt.hand, 0, `nobody carries ${lanes.ore} to the line's furnaces (${belt.hand} insert steps seen)`);
  assert.ok(!log.some((t) => new RegExp(`feeding the ${item} machines`).test(t)), "no feeding of the line's machines");
  // Warm-up, then a full game minute of the line's own output chests.
  const warm = s0.tick + 1800;
  await server.until("warm-up", 120, async () => ((await read()).tick >= warm ? true : null), 250);
  const a = await read();
  const b = await server.until("a game minute", 120, async () => {
    const st = await read();
    return st.tick >= a.tick + 3600 ? st : null;
  }, 250);
  const measured = ((b.out - a.out) * 3600) / (b.tick - a.tick);
  const tol = beltOpts.tol ?? a.furnaces + 1;
  console.log(`  measured: ${b.out - a.out} ${item} into the line's chests in ${((b.tick - a.tick) / 60).toFixed(1)} s = ${measured.toFixed(1)}/min (goal ${rate}/min, tolerance ${tol})`);
  assert.ok(measured >= rate - tol, `${measured.toFixed(1)}/min measured, wanted ${rate}/min (within ${tol})`);
  if (s0.fuel_drills > 0) {
    // Fuel drills: no fuel chest at all, every fuel drill dropping onto the feeder, fuel on it, and the fuel lane
    // fed by them (checked above: only fuel on it). Mining by hand stops once they run (`handMined`).
    assert.match(created.fed ?? "", /fuel from its own [\w-]+ drills/, `fed says its own fuel drills: ${created.fed}`);
    assert.equal(b.fuel_chest, -1, "no fuel chest");
    assert.equal(b.fuel_drills_onto, b.fuel_drills, `every fuel drill drops onto the feeder (${b.fuel_drills_onto} of ${b.fuel_drills})`);
    if (beltOpts.patch) {
      // (The scripted patch: big enough, and the fuel drills stand on it.)
      const [x0, y0, x1, y1] = beltOpts.patch;
      const on = JSON.parse(await lua(MOD("") + `local s = game.surfaces.nauvis local goal for _, x in pairs(storage.goals[0].list) do if x.id == "${created.id}" then goal = x end end ` +
        `local n, at = 0, {} for _, d in ipairs(goal.block.belt.feeder.drills) do local p = d.position at[#at + 1] = p.x .. "," .. p.y ` +
        `if p.x - 1 >= ${x0} and p.x + 1 <= ${x1 + 1} and p.y - 1 >= ${y0} and p.y + 1 <= ${y1 + 1} then n = n + 1 end end ` +
        `rcon.print(helpers.table_to_json({tiles = s.count_entities_filtered{name = "coal", area = {{${x0}, ${y0}}, {${x1 + 1}, ${y1 + 1}}}}, on = n, at = table.concat(at, " ")}))`)) as any;
      console.log(`  scripted coal patch: ${on.tiles} tiles; fuel drills at ${on.at}, ${on.on} on it`);
      assert.ok(on.tiles >= 150, `the scripted coal patch has at least 150 tiles (${on.tiles})`);
      assert.equal(on.on, b.fuel_drills, `every fuel drill stands on the scripted patch (${on.at})`);
    }
    const mined = handMined(log);
    console.log(`  fuel drills: ${b.fuel_drills}, ${b.feeder_fuel} ${b.fuel} on the feeder; hand-mining of ${b.fuel} after the line was built: ${mined}`);
    assert.equal(mined, 0, `no ${b.fuel} mined by hand once the line runs`);
    return `belt line with ${b.fuel_drills} fuel drills: ${measured.toFixed(1)}/min measured (goal ${rate}), lanes ${lanes.ore}/${lanes.fuel} apart, no fuel chest`;
  }
  // The fuel chest drained: refilled by the engineer, output goes on.
  await lua(MOD("") + `local rec = storage.engineers[0] for _, x in pairs(storage.goals[0].list) do if x.id == "${created.id}" then ` +
    `local L = x.block.belt rec.entity.surface.find_entities_filtered{type = "container", position = L.fuel_chest, radius = 0.5}[1].clear_items_inside() end end rcon.print(1)`);
  const drained = await read();
  const refilled = await server.until("the fuel chest refilled", 600, async () => {
    const st = await read();
    return st.fuel_chest >= 10 ? st : null;
  }, 500);
  const resumed = await server.until("output going on after the refill", 300, async () => {
    const st = await read();
    return st.out >= refilled.out + st.furnaces ? st : null;
  }, 500);
  console.log(`  fuel chest drained at ${drained.out} out, refilled to ${refilled.fuel_chest} ${refilled.fuel} after ${((refilled.tick - drained.tick) / 60).toFixed(0)} s, output ${resumed.out}`);
  assert.equal(belt.hand, 0, `nobody carries ${lanes.ore} to the line's furnaces (${belt.hand} insert steps seen)`);
  return `belt line: ${measured.toFixed(1)}/min measured (goal ${rate}), lanes ${lanes.ore}/${lanes.fuel} apart, fuel chest refilled`;
};
type BeltOpts = Parameters<typeof beltLine>[0];
/** A scripted iron patch for the fitting fixtures: every iron tile within 230 of home removed, then `body` (Lua, with
 * `put(x, y)` making an iron tile of 20,000 on free land and `s` the surface) run. */
async function patchFixture(lua: (c: string) => Promise<string>, what: string, body: string) {
  const out = await lua(`local s = game.surfaces.nauvis for _, r in pairs(s.find_entities_filtered{name = "iron-ore", position = {0, 0}, radius = 230}) do r.destroy() end ` +
    `local n = 0 local function put(x, y) if s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 ` +
    `and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 20000} n = n + 1 end end ` +
    `${body} storage.sources_seen = nil rcon.print("iron within 230 removed; ${what} of " .. n .. " iron tiles made")`);
  if (!/of [1-9]\d+ iron tiles/.test(out)) throw new Error(`The ${what} fixture couldn't be set up: ${out}`);
  return out;
}
const beltRun = (planet: PlanetName, item: string, per_minute: number, extra: Partial<Run> = {}, opts: BeltOpts = {}): Run => ({
  planet, item, per_minute, minutes: 45, expect: complete, probe: BELT_PROBE, after: beltLine(opts),
  watch: (p) => { belt.hand += p.hand ?? 0; },
  why: `COMPLETE, a belt line: ${per_minute}/min measured into its chests over a game minute, lanes apart, fuel chest refilled`, ...extra,
});

const RUNS: Run[] = [
  { planet: "nauvis", item: "iron-plate", per_minute: 30, expect: complete, why: "COMPLETE" },
  beltRun("nauvis", "iron-plate", 60),
  // A belt line fitted to an irregular patch (docs/plans/outposts.md commit 1): every iron tile within 230 of home
  // removed and a crescent made by script (tiles 9 to 11 from (30, 10), its upper half), two tiles thick and curved,
  // so no compact row of 4 drills fits fully on it; the fitted row (drills touching the ore, slots skipped) delivers.
  beltRun("nauvis", "iron-plate", 60, {
    why: "COMPLETE, a belt line fitted to a crescent patch: no compact row, 60/min measured, lanes apart, no ore carried",
    setup: async ({ lua }) => {
      const out = await lua(`local s = game.surfaces.nauvis for _, r in pairs(s.find_entities_filtered{name = "iron-ore", position = {0, 0}, radius = 230}) do r.destroy() end ` +
        `local n = 0 for x = 15, 45 do for y = -5, 15 do local d = math.sqrt((x + 0.5 - 30) ^ 2 + (y + 0.5 - 10) ^ 2) ` +
        `if d >= 9 and d < 11 and y + 0.5 <= 11 and s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 ` +
        `and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then ` +
        `s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 20000} n = n + 1 end end end ` +
        `local low = s.find_entities_filtered{name = "iron-ore", position = {30.5, -0.5}, radius = 0.1}[1] if low then low.amount = 300 end ` +
        `storage.sources_seen = nil rcon.print("iron within 230 removed; a crescent of " .. n .. " iron tiles made round (30, 10), the one at (30, -1) holding " .. (low and low.amount or "none"))`);
      if (!/crescent of [1-9]\d+ iron/.test(out)) throw new Error(`The crescent fixture couldn't be set up: ${out}`);
      return out;
    },
  }, { fitted: true, partial: true, low: [30, -1] }),
  // A straight patch 2 tiles thick with 2-tile gaps in it (columns 20-25, 28-33, 36-41): no 8 tiles of ore in a row, so
  // no compact row; the fitted row skips the slot over a gap.
  beltRun("nauvis", "iron-plate", 60, {
    why: "COMPLETE, a belt line fitted to a patch with gaps: a drill slot skipped, 60/min measured",
    setup: async ({ lua }) => patchFixture(lua, "a gapped strip", `for x = 20, 41 do if not (x >= 26 and x <= 27) and not (x >= 34 and x <= 35) then for y = 0, 1 do put(x, y) end end end`),
  }, { fitted: true, skipped: true }),
  // A 20x4 patch (x 20-39, y 0-3) with stone walls (neutral) over it at columns 24 and 32: no compact row has room; the
  // fitted row skips the slots under the walls.
  beltRun("nauvis", "iron-plate", 60, {
    why: "COMPLETE, a belt line fitted round buildings on a patch: a drill slot skipped, 60/min measured",
    setup: async ({ lua }) => patchFixture(lua, "a walled block", `for x = 20, 39 do for y = 0, 3 do put(x, y) end end ` +
      `for _, x in ipairs({24, 32}) do for y = 0, 3 do s.create_entity{name = "stone-wall", position = {x + 0.5, y + 0.5}, force = "neutral"} end end`),
  }, { fitted: true, skipped: true, built: true }),
  // 120/min burns more coal than the engineer keeps in by hand (lines.lua fuel_budget): its own fuel drills on a coal
  // patch by the belt's head, feeding the fuel lane; at least 115/min measured.
  // (The test map's coal is ~65 tiles from its iron, past the feeder's 20: a 12x22 coal patch is made by script
  // beside the iron patch's west edge, on free land.)
  beltRun("nauvis", "iron-plate", 120, {
    setup: async ({ lua }) => lua(`local s = game.surfaces.nauvis local n = 0 for x = 2, 13 do for y = 14, 35 do ` +
      `local box = {{x, y}, {x + 1, y + 1}} if s.count_entities_filtered{area = box, type = "resource"} == 0 and s.count_tiles_filtered{area = box, collision_mask = "water_tile"} == 0 then ` +
      `s.create_entity{name = "coal", position = {x + 0.5, y + 0.5}, amount = 5000} n = n + 1 end end end rcon.print(n .. " coal tiles made beside the iron (x 2-13, y 14-35)")`),
  }, { tol: 5, patch: [2, 14, 13, 35] }),
  // The same with every coal tile within 256 of home removed and a coal patch made by script where no iron is within
  // 45 tiles: fuel drills planned (coal is near home), but none within the feeder's reach of a row's head, so the goal
  // is blocked naming the hand budget's limit.
  { planet: "nauvis", item: "iron-plate", per_minute: 120, why: "BLOCKED NO_FUEL_SITE: no coal patch near a line's head, the hand limit named",
    setup: async ({ lua }) => {
      const out = await lua(MOD("") + `local s = game.surfaces.nauvis local e = storage.engineers[0].entity local c = e.position ` +
      `for _, r in pairs(s.find_entities_filtered{name = "coal", position = c, radius = 256}) do r.destroy() end local at ` +
      `for d = 60, 200, 8 do for a = 0, 15 do local p = {x = math.floor(c.x + d * math.cos(a * math.pi / 8)), y = math.floor(c.y + d * math.sin(a * math.pi / 8))} ` +
      `local box = {{p.x, p.y}, {p.x + 8, p.y + 8}} if not at and s.count_entities_filtered{name = "iron-ore", position = p, radius = 45} == 0 ` +
      `and s.count_entities_filtered{area = box, type = "resource"} == 0 and s.count_tiles_filtered{area = box, collision_mask = "water_tile"} == 0 then at = p end end end ` +
      `if not at then rcon.print("ERROR: no free spot 60-200 tiles from home with no iron within 45 for the coal patch") return end ` +
      `for x = 0, 7 do for y = 0, 7 do s.create_entity{name = "coal", position = {at.x + x + 0.5, at.y + y + 0.5}, amount = 5000} end end ` +
      `storage.sources_seen = nil rcon.print("coal within 256 removed; an 8x8 coal patch made at " .. serpent.line(at))`);
      if (out.startsWith("ERROR")) throw new Error(`The far-coal fixture couldn't be set up: ${out}`);
      return out;
    },
    expect: (g) => {
      if (!/fuel from its own coal drills/.test(g.created.fed ?? "")) return `wanted fuel drills planned, got ${g.created.fed} | ${g.created.why_by_hand}`;
      if (g.status !== "BLOCKED") return `wanted BLOCKED, got ${g.status} ${g.reason}`;
      if (!/NO_FUEL_SITE/.test(g.reason) || !/more than the [\d.]+\/s the engineer can keep in by hand: ask for at most [\d.]+\/s/.test(g.reason)
          || !/no coal patch within 20 tiles of a belt line's head/.test(g.reason)) return `wanted NO_FUEL_SITE naming the limit and the reach, got ${g.reason}`;
      return null;
    } },
  { planet: "gleba", item: "iron-plate", per_minute: 10, expect: produces, why: "plates in chests (hand-fed from stromatolites)" },
  { planet: "gleba", item: "stone-brick", per_minute: 10, expect: (g) => (g.status === "COMPLETE" ? null : produces(g)), why: "COMPLETE or bricks in chests" },
  { planet: "gleba-reborn", item: "iron-plate", per_minute: 10, expect: produces, why: "plates in chests" },
  // Keep-busy phases (docs/plans/keep-busy-anywhere.md step 6) are KEEP_BUSY_RUNS below.
  { planet: "lignumis", item: "stone-brick", per_minute: 10, expect: complete, after: lignumisLine,
    why: "COMPLETE, a self-running burner line (drills into furnaces, no poles), chests only stone-brick" },
  // A belt line on Lignumis's stone with peat as fuel: its wood belt researched by script (wood-logistics).
  beltRun("lignumis", "stone-brick", 20, {
    setup: async ({ lua }) => lua(`game.forces.player.technologies["wood-logistics"].research_recursive() rcon.print("wood-logistics researched")`) }),
  // Research in a burner lab: the vanilla lab is locked on Lignumis, its wood lab burns fuel and takes wood
  // packs. burner-automation (wood packs, hand-made) unlocks the burner assemblers that then make the packs.
  { planet: "lignumis", item: "wood-science-pack", per_minute: 5, minutes: 40,
    why: "burner-automation researched in a fueled wood lab, machine-made wood packs in chests",
    probe: `local s = storage.engineers[0].entity.surface local f = game.forces.player local labs, fueled = 0, 0 ` +
      `for _, l in pairs(s.find_entities_filtered{type = "lab", force = f}) do labs = labs + 1 local fi = l.get_fuel_inventory() if fi and not fi.is_empty() then fueled = fueled + 1 end end ` +
      `local made = 0 for _, m in pairs(s.find_entities_filtered{type = "assembling-machine", force = f}) do local r = m.get_recipe() if r and r.name == "wood-science-pack" then made = made + m.products_finished end end ` +
      `local rec = storage.engineers[0] ` +
      `rcon.print(helpers.table_to_json({researched = f.technologies["burner-automation"].researched, labs = labs, fueled = fueled, made = made, ` +
      `peat = rec.entity.get_item_count("peat"), job = rec.job and rec.job.describe or "-"}))`,
    watch: (p, min) => {
      if (wood.lastPeat >= 0 && p.peat > wood.lastPeat && /wood/.test(p.job)) wood.peat += p.peat - wood.lastPeat;
      wood.lastPeat = p.peat;
      if (p.made > 0 && wood.firstPack === null) {
        wood.firstPack = min;
        console.log(`  first machine-made wood pack at ${min.toFixed(1)} game min (peat while gathering wood so far: ${wood.peat})`);
      }
      p.peat_while_wood = wood.peat;
      p.first_pack_min = wood.firstPack;
    },
    expect: (g) => {
      const p = g.probe ?? {};
      if (wood.peat >= WOOD_PEAT_MAX) return `${wood.peat} peat came in while gathering wood (wanted under ${WOOD_PEAT_MAX}: wood from trees)`;
      if (!p.researched) return `burner-automation not researched (labs ${p.labs}, fueled ${p.fueled}; ${g.status} ${g.reason})`;
      if (!(p.labs > 0)) return "no lab built";
      if (!(p.made > 0)) return `no wood packs made by assemblers yet (${g.status} ${g.reason})`;
      if (wood.firstPack !== null && wood.firstPack > WOOD_FIRST_PACK) return `the first machine-made pack came at ${wood.firstPack.toFixed(1)} game min (wanted under ${WOOD_FIRST_PACK})`;
      return produces(g);
    } },
  // A rate that needs two or more assemblers of wood science: the column's consumers all deliver (no long inserters: west outputs).
  { planet: "lignumis", item: "wood-science-pack", per_minute: 6, minutes: 40, after: manyConsumers,
    setup: async ({ lua }) => lua(`game.forces.player.technologies["burner-automation"].researched = true rcon.print("burner-automation by script")`),
    why: "COMPLETE with two or more assemblers, each having delivered", expect: complete },
  // iron-plate when the profile finds it makeable, else stone-brick; its rock plants grow for 5 minutes first.
  { planet: "obsidiax", item: "auto", per_minute: 10, why: "bricks in chests, no rock plant lost while growing, fed says it harvests existing rock plants",
    expect: (g) => (g.plantsLost > 0 ? `${g.plantsLost} rock plants destroyed while still growing`
      : !HARVESTS.test(g.created.fed ?? "") ? `wanted fed to say it harvests existing plants, got ${g.created.fed}` : produces(g)) },
  // Plant products (step E): harvested from existing plants, never a self-running planting line.
  { planet: "gleba", item: "yumako", per_minute: 10, why: "NOT_MADE, harvested from existing yumako-tree, no planting claimed",
    expect: (g) => plantGoal(g, "yumako", "yumako-tree") },
  // A farm with vanilla's electric tower: agriculture (and electronics) researched by script, the tower, seeds,
  // poles, a burner inserter, a chest and the inserter's fuel given, an electric energy interface at home.
  { planet: "gleba", item: "yumako", per_minute: 10, keepGoing: true, probe: FARM_PROBE, watch: farmWatch,
    why: "a farm: powered tower on yumako soil outside other machines' way, seeded, yumako harvested into its chest (only the tower's harvest), seeds finite",
    // The site search's time in the game (profiler), run again on the built farm (its own area now kept out).
    after: async ({ world }) => {
      const timed = await world.lua(MOD(`if k:find("scripts.farm") then M.F = v elseif k:find("scripts.autopilot") then M.A = v elseif k:find("scripts.cells") then M.C = v end`) +
        `local rec = storage.engineers[0] local goal for _, x in pairs(storage.goals[0].list) do if x.farm then goal = x end end ` +
        `local p = helpers.create_profiler() local s, why = M.F.find_site(rec, goal, M.A.H, M.C) p.stop() ` +
        `rcon.print({"", "site search: ", p, " (", s and ("found " .. s.cells .. " cells") or tostring(why), ")"})`);
      console.log(`  ${timed}`);
      return timed;
    },
    setup: async ({ lua, surface }) => {
      const S = JSON.stringify(surface);
      return lua(MOD("") + `local f = game.forces.player for _, t in pairs({"agriculture", "electronics"}) do f.technologies[t].research_recursive() end ` +
        `local s = game.surfaces[${S}] local e = storage.engineers[0].entity local c = e.position ` +
        // (Gleba's yumako soil is ~200 tiles from the spawn: the network is put by the nearest soil, not at home.)
        `local soil, sd for _, t in pairs(s.find_tiles_filtered{name = {"natural-yumako-soil", "artificial-yumako-soil", "overgrowth-yumako-soil"}, position = c, radius = 256}) do ` +
        `local d = (t.position.x - c.x) ^ 2 + (t.position.y - c.y) ^ 2 if not sd or d < sd then soil, sd = t.position, d end end ` +
        `local at = soil and {soil.x + (c.x - soil.x) * 12 / math.sqrt(sd), soil.y + (c.y - soil.y) * 12 / math.sqrt(sd)} or {c.x - 6, c.y - 6} ` +
        `local q = s.find_non_colliding_position("electric-energy-interface", at, 30, 1, true) ` +
        `local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 ` +
        `local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} ` +
        `for name, n in pairs({["agricultural-tower"] = 1, ["yumako-seed"] = 10, ["small-electric-pole"] = 50, ["burner-inserter"] = 1, ["wooden-chest"] = 1}) do e.insert{name = name, count = n} end ` +
        `rcon.print("agriculture, electronics researched; nearest yumako soil " .. serpent.line(soil) .. ", interface at " .. serpent.line(q) .. "; tower, 10 yumako-seed, poles, burner inserter, chest given")`);
    },
    expect: farmGoal("yumako-seed", (p) => {
      if (p.powered !== true) return "the tower isn't powered";
      if (!(p.chest_max > 0)) return `no yumako harvested into the chest yet (harvested ${p.harvested}, growing ${p.growing}, in tower ${p.in_tower}, chest ${JSON.stringify(p.chest)})`;
      if (p.stray) return `the farm's chest holds more than the tower's harvest (yumako, the wild ${(p.wild ?? []).join(", ") || "none"}, their spoilage): ${p.stray.join(", ")}`;
      return null;
    }) },
  // At the start the burner inserter for the harvest needs iron plates, locked behind obsidiax-welcome.
  { planet: "obsidiax", item: "iron-rock-bacteria", per_minute: 10, why: "NOT_MADE, harvested from existing iron-rock-tree, says what farming lacks",
    expect: (g) => plantGoal(g, "iron-rock-bacteria", "iron-rock-tree") },
  // A farm (farm.lua): obsidiax-welcome researched by script, the east half around home frozen (as Obsidiax's
  // first visit freezes the ground near a player; the fixture doesn't). The tower, seeds and cubes come from the
  // failed engineer's chest; the inserter is made from rock bacteria plates.
  { planet: "obsidiax", item: "iron-rock-bacteria", per_minute: 10, keepGoing: true, probe: FARM_PROBE, watch: farmWatch,
    why: "a farm: tower from the chest placed warm (by lava) outside other machines' way, seeded, bacteria harvested into its chest, ice from frozen cells, seeds running out said",
    setup: async ({ lua, surface }) => {
      const S = JSON.stringify(surface);
      return lua(`local f = game.forces.player f.technologies["obsidiax-welcome"].research_recursive() ` +
        `local s = game.surfaces[${S}] local c = f.get_spawn_position(s) local list = {} ` +
        `for _, t in pairs(s.find_tiles_filtered{name = "obsidiax-tile", position = c, radius = 60}) do if t.position.x > c.x then list[#list + 1] = {name = "frozen-obsidiax-tile", position = t.position} end end ` +
        `s.set_tiles(list, true, false) rcon.print("obsidiax-welcome researched; " .. #list .. " tiles east of home frozen")`);
    },
    expect: farmGoal("iron-rock-seed", (p) => {
      if (!(p.chest_max > 0)) return `no iron-rock-bacteria harvested into the chest yet (harvested ${p.harvested}, growing ${p.growing}, chest ${JSON.stringify(p.chest)})`;
      if (!(p.bonus > 0)) return `the site has no frozen cells (bonus ${p.bonus}): the compat pack's preference wasn't used`;
      if (!(p.chest?.ice > 0)) return `no ice in the chest from frozen cells yet (chest ${JSON.stringify(p.chest)})`;
      if (!/^no more iron-rock-seed: /.test(p.seeds ?? "")) return `seeds running out not reported (seeds left ${p.left}, "${p.seeds}")`;
      // (Ice is Obsidiax's extra from a tower harvest on frozen ground.)
      const stray = (p.stray ?? []).filter((n: string) => n !== "ice");
      if (stray.length) return `the farm's chest holds more than the harvest: ${stray.join(", ")}`;
      return null;
    }) },
  // A fluid line (fluid_line.lua): rocks-iron-copper researched by script, the ice foundry, Obsidiax's pump, pipes
  // and the cell's burner inserter and chest given (the starter chest has none of them; its obsidian cubes fuel the
  // foundry). A pump on lava, pipes, a warm foundry making seeds into the goal's own chest; no farm goal.
  { planet: "obsidiax", item: "iron-rock-seed", per_minute: 1, probe: FLUID_PROBE, after: fluidUpkeep,
    why: "a fluid line: a pump on lava piped to a warm ice foundry, new seeds in the goal's own chest, no farm goal",
    setup: async ({ lua }) => lua(MOD("") + `game.forces.player.technologies["rocks-iron-copper"].research_recursive() local e = storage.engineers[0].entity ` +
      `for name, n in pairs({["obsidiax-ice-foundry"] = 1, ["obsidiax-offshore-pump"] = 1, pipe = 30, ["burner-inserter"] = 1, ["wooden-chest"] = 1}) do e.insert{name = name, count = n} end ` +
      `rcon.print("rocks-iron-copper researched; ice foundry, pump, 30 pipes, burner inserter, chest given")`),
    expect: (g) => {
      const c = g.created;
      if (c.status !== "ACTIVE") return `wanted an ACTIVE goal, got ${c.status} ${c.reason}`;
      if (!/^by its own pump \(an obsidiax-offshore-pump on lava/.test(c.fed ?? "")) return `wanted fed by its own pump, got ${c.fed}`;
      const p = g.probe ?? {};
      if (p.farms > 0) return `a farm goal was made (${p.farms})`;
      if (!p.pump) return `no pump yet (${g.status} ${g.reason})`;
      if (p.source !== "lava") return `the pump pumps ${p.source}, not lava`;
      if (!(p.pipes > 0)) return "no pipes";
      if (!p.foundry) return "no ice foundry yet";
      if (p.frozen) return "the ice foundry is frozen";
      if (p.cold_parts > 0) return `${p.cold_parts} parts of the line freeze here and aren't kept warm`;
      if (p.built !== "COMPLETE") return `BUILD isn't complete: ${p.built} ${p.build_reason ?? ""} (${g.status} ${g.reason})`;
      if (g.status !== "COMPLETE") return `wanted COMPLETE (VERIFY counts this foundry's output), got ${g.status} ${g.reason}`;
      return produces(g);
    } },
  // A fluid line on a second planet: solid fuel from heavy oil (Fulgora's oil ocean) in a powered chemical plant.
  // The recipe and the parts' recipes unlocked by script, the plant, pump, pipes, inserter, chest and poles given,
  // an electric energy interface with a pole by home for power.
  { planet: "fulgora", item: "solid-fuel", recipe: "solid-fuel-from-heavy-oil", per_minute: 10, probe: FLUID_PROBE,
    why: "a fluid line: an offshore pump on heavy oil piped to a powered chemical plant, solid fuel in the goal's own chest",
    setup: async ({ lua, surface }) => lua(MOD("") + `local f = game.forces.player for _, r in pairs({"solid-fuel-from-heavy-oil", "chemical-plant", "offshore-pump", "pipe", "inserter", "small-electric-pole", "wooden-chest"}) do f.recipes[r].enabled = true end ` +
      `local s = game.surfaces[${JSON.stringify(surface)}] local e = storage.engineers[0].entity ` +
      `local q = s.find_non_colliding_position("electric-energy-interface", {e.position.x - 6, e.position.y - 6}, 30, 1, true) ` +
      `local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 ` +
      `local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} ` +
      `for name, n in pairs({["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 40, inserter = 2, ["wooden-chest"] = 2, ["small-electric-pole"] = 50}) do e.insert{name = name, count = n} end ` +
      `rcon.print("solid-fuel-from-heavy-oil and the parts unlocked; electric energy interface at " .. serpent.line(q) .. " with a pole at " .. serpent.line(pq) .. "; plant, pump, 40 pipes, inserters, chests, 50 poles given")`),
    expect: (g) => {
      const c = g.created;
      if (c.status !== "ACTIVE") return `wanted an ACTIVE goal, got ${c.status} ${c.reason}`;
      if (!/^by its own pump \(an offshore-pump on heavy-oil, piped to the chemical-plant\)/.test(c.fed ?? "")) return `wanted fed by its own pump on heavy-oil, got ${c.fed}`;
      const p = g.probe ?? {};
      if (!p.pump) return `no pump yet (${g.status} ${g.reason})`;
      if (p.source !== "heavy-oil") return `the pump pumps ${p.source}, not heavy-oil`;
      if (!p.foundry) return "no chemical plant yet";
      return produces(g);
    } },
  { planet: "fulgora", item: "stone-brick", per_minute: 10, why: "BLOCKED NEEDS_IMPORT of a fuel, ask_owner, vault hint",
    expect: (g) => {
      const c = g.created;
      const fuel = c.ask_owner?.item;
      if (c.status !== "BLOCKED" || !/NEEDS_IMPORT/.test(c.reason ?? "")) return `wanted BLOCKED NEEDS_IMPORT, got ${c.status} ${c.reason}`;
      if (!fuel || !(c.ask_owner.count >= 1) || !(c.ask_owner.planets?.length > 0)) return `wanted ask_owner with a fuel, a count and planets, got ${JSON.stringify(c.ask_owner)}`;
      if (!new RegExp(`stone-furnace needs chemical fuel.*needs ${fuel}`).test(c.reason)) return `the reason names the furnace and the fuel ${fuel}: ${c.reason}`;
      if (!/mine fulgoran-ruin-vault to unlock recycling/.test(c.reason)) return `wanted the vault hint: ${c.reason}`;
      if ((c.research_needed ?? 0) > 0) return `wanted no research plan, got ${c.research_needed}`;
      return null;
    } },
  { planet: "fulgora-ext", item: "stone-brick", per_minute: 10, expect: produces, why: "bricks in chests (stone from rocks, solid fuel)" },
  { planet: "fulgora-ext", item: "iron-plate", per_minute: 10, why: "NOT_MADE, collected by hand from ruins",
    expect: (g) => (/NOT_MADE: iron-plate is collected by hand from [^;]*fulgoran-ruin[^;]*; to automate it: /.test(g.created.reason ?? "") ? null
      : `wanted NOT_MADE with the hand-collected text, got ${g.created.status} ${g.created.reason}`) },
];
// Keep-busy phases (docs/plans/keep-busy-anywhere.md step 6): each planet from a fresh start (the start's kit
// and state, keep-busy on, no owner goal, no research or supplies granted), its first target chosen from the
// game's prototypes at the start (milestones.choose on world.frontier_facts) and printed. The probe reads the
// milestone record (state, reason, target, progress, last transitions), research, job, goals and events, so a
// timeout dumps all of it. Checks along the way: the owner's goal takes over from keep-busy (Gleba), a blocked
// wait is told and wakes the AI once (wherever a run ends blocked: no repeated tells or events over more
// decisions), and an unchanged idle decision is cheap (Fulgora: the selector's cached path in the profiler).
const KB_SETUP = MOD(`if k:find("scripts.milestones") then M.MS = v elseif k:find("scripts.world") then M.W = v end`) +
  `local e = storage.engineers[0].entity local fx = M.W.frontier_facts(e.force, e.surface, e.position) ` +
  `local i = M.MS.choose({tick = game.tick, triggers = fx.triggers, labs = fx.labs}) storage.test_first = i.tech ` +
  `rcon.print("first target from the prototypes: " .. M.MS.text(i, game.tick) .. " (" .. i.kind .. ")")`;
// (Run after the harness's MOD("") prefix, which defines M.)
const kbProbe = (extra = "") => `for k, v in pairs(package.loaded) do if k:find("scripts.milestones") then M.MS = v end end ` +
  `local rec = storage.engineers[0] local e = rec.entity local f = e.force local r = M.MS.record_of(0, e.surface) or {} ` +
  `local tr = {} for _, t in ipairs(r.transitions or {}) do tr[#tr + 1] = math.floor(t.tick / 60) .. "s " .. t.state .. ": " .. tostring(t.reason):sub(1, 140) end ` +
  `local goals = {} for _, g in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do goals[#goals + 1] = g.id .. " " .. g.item .. " " .. g.origin .. " " .. g.status .. (g.reason and (" " .. tostring(g.reason):sub(1, 100)) or "") end ` +
  `local ev = {} for _, x in ipairs(storage.events or {}) do if x.owner == 0 and x.kind:find("^keep_busy") then ev[x.kind] = (ev[x.kind] or 0) + 1 end end ` +
  `local asks, told = {}, 0 for k, q in pairs(r.requests or {}) do asks[#asks + 1] = M.MS.request_text(q) end for _ in pairs(r.told or {}) do told = told + 1 end ` +
  `local first = storage.test_first local cur = f.current_research local o = {state = r.state or "-", reason = r.reason or "", tech = r.tech or "-", input = r.input or "", ` +
  `progress = r.progress or "", transitions = tr, first = first or "-", first_done = first ~= nil and f.technologies[first].researched, current = cur and cur.name or "-", ` +
  `research_progress = f.research_progress, job = rec.job and rec.job.describe or "-", goals = table.concat(goals, " | "), events = ev, asks = asks, told = told, ` +
  `inventory = (function() local l = {} for _, it in pairs(e.get_main_inventory().get_contents()) do l[#l + 1] = it.name .. "=" .. it.count end table.sort(l) return table.concat(l, " ") end)()} ` +
  extra + `rcon.print(helpers.table_to_json(o))`;
const BLOCKED = new Set(["needs_owner", "nothing_left"]);
/** Moved on past the first target: another target, or an explained block. */
function pastFirst(p: any): string | null {
  if (!p.first_done) return `the first target ${p.first} isn't researched (state ${p.state}: ${p.reason}; job ${p.job})`;
  if (p.tech !== p.first && p.tech !== "-") return null;
  if (BLOCKED.has(p.state) && p.reason) return null;
  return `${p.first} researched, but no next target or explained block yet (state ${p.state}: ${p.reason}; target ${p.tech})`;
}
/** A run that ends blocked: more decisions tell nothing new and wake nothing more. */
async function blockedDedupe({ world, log }: After) {
  const read = async () => JSON.parse(await world.lua(MOD("") + kbProbe())) as any;
  const before = await read();
  const asked = (l: string[]) => l.filter((x) => x.startsWith("I need something from another planet")).length;
  const told = asked(log);
  assert.equal(new Set(log.filter((x) => x.startsWith("I need something")).map((x) => x)).size, told, `a request told once (${told} lines)`);
  if (!BLOCKED.has(before.state)) return `not blocked at the end (${before.state}); dedupe not exercised here`;
  await Bun.sleep(4000); // (about 80 game seconds at SPEED 20: dozens of decisions)
  const after = await read();
  assert.deepEqual(after.events, before.events, `no more wake events while blocked (${JSON.stringify(before.events)} -> ${JSON.stringify(after.events)})`);
  assert.equal(after.told, before.told, `nothing more told while blocked (${before.told} -> ${after.told})`);
  assert.equal(after.state, before.state, "still blocked the same way");
  return `blocked (${after.state}: ${after.reason}); over more decisions no new events (${JSON.stringify(after.events)}), ${told} request line(s)`;
}
// Keep-busy on Lignumis (0.2.39): once burner demand starts, exactly one burner drill into an owned chest stands on the peat patch (also after more
// decisions); the autonomous science goals add up to what the labs use (summed lab speeds over the unit time, per minute); with packs piling up
// a second lab is built one gap from the first, linked by a fueled burner inserter, and the goals then add up to the two labs' use.
async function peatDrillAndScienceRate({ world }: After) {
  const { lua, surface } = world;
  const S = JSON.stringify(surface);
  const peatCount = async () => Number(await lua(
    `local n=0 for _,d in pairs(game.surfaces[${S}].find_entities_filtered{name="burner-mining-drill"}) do local t=d.drop_target local m=d.mining_target ` +
      `if t and t.type=="container" and m then for _,p in pairs(m.prototype.mineable_properties.products or {}) do if p.name=="peat" then n=n+1 end end end end rcon.print(n)`));
  const drills = async () => await lua(
    `local o={} for _,d in pairs(game.surfaces[${S}].find_entities_filtered{type="mining-drill"}) do local t=d.drop_target local m=d.mining_target ` +
      `o[#o+1]=d.name.."@"..d.position.x..","..d.position.y.." on "..(m and m.name or "-").." into "..(t and t.name or "ground").." "..tostring(d.status) end rcon.print(table.concat(o," | "))`);
  // (The run stops as soon as the packs are made: the drill may still be on its way, so it gets a little game time.)
  for (let i = 0; i < 30 && (await peatCount()) === 0; i++) await Bun.sleep(3000);
  assert.equal(await peatCount(), 1, `exactly one burner drill on the peat patch drops into an owned chest once burner demand started (drills: ${await drills()}; fuel drill: ${await lua(MOD("") + "local r=storage.engineers[0] rcon.print(tostring(r and r.auto and r.auto.fuel_drill_note) .. \" tries=\" .. tostring(r and r.auto and r.auto.fuel_drill_tries))")})`);
  await Bun.sleep(20000);
  assert.equal(await peatCount(), 1, "still exactly one after more decisions");
  // The labs' use of the packs of the technology under research (burner-automation when none): per pack, what the autonomous goals make vs the formula.
  // (The mod's own storage: the plain /sc the harness sends sees the scenario's, so the goals ledger is read through the mod's namespace.)
  const read = async () => JSON.parse(await lua(MOD("") +
    `local f=game.forces.player local s=game.surfaces[${S}] local tech=f.current_research or f.technologies["burner-automation"] ` +
      `local speed=0 local labs=0 for _,l in pairs(s.find_entities_filtered{type="lab",force=f}) do speed=speed+l.prototype.get_researching_speed()*(1+(f.laboratory_speed_modifier or 0)) labs=labs+1 end ` +
      `local unit=tech.research_unit_energy/60 local want={} for _,i in pairs(tech.research_unit_ingredients) do want[i.name]=math.max(1,math.ceil(60*speed/unit*i.amount-1e-9)) end ` +
      `local top={} for _,t in pairs({tech,f.technologies["burner-automation"]}) do local u=t.research_unit_energy/60 for _,i in pairs(t.research_unit_ingredients) do ` +
      `top[i.name]=math.max(top[i.name] or 0,math.max(1,math.ceil(60*speed/u*i.amount-1e-9))) end end ` +
      `local have={} local base={} local players=0 for _,g in pairs((storage.goals and storage.goals[0] or {list={}}).list) do if g.origin=="PLAYER" and g.status~="CANCELLED" then players=players+1 end ` +
      `if g.origin=="AUTONOMOUS" and g.status~="CANCELLED" and g.status~="BLOCKED" and want[g.item] then have[g.item]=(have[g.item] or 0)+g.rate ` +
      `if not (g.tag and g.tag:find("^scale")) then base[g.item]=(base[g.item] or 0)+g.rate end end end ` +
      `rcon.print(helpers.table_to_json({want=want,top=top,have=have,base=base,labs=labs,players=players,tech=tech.name}))`)) as any;
  const exact = (r: any) => Object.entries(r.want).filter(([k, v]) => (r.have[k] ?? 0) !== Math.max(r.base[k] ?? 0, v as number)).map(([k, v]) => `${k} have ${r.have[k] ?? 0}, base ${r.base[k] ?? 0}, wanted ${v}`);
  const sums = (r: any) => Object.entries(r.want).map(([k, v]) => `${k} ${r.have[k] ?? 0}/${v}`).join(", ");
  const enough = (r: any) => Object.keys(r.want).length > 0 && Object.entries(r.want).every(([k, v]) => (r.have[k] ?? 0) >= (v as number));
  let one = await read();
  for (let i = 0; i < 30 && !enough(one); i++) { await Bun.sleep(3000); one = await read(); }
  assert.ok(one.labs >= 1 && enough(one), `the autonomous goals make what ${one.labs} lab(s) use (${sums(one)})`);
  const over = (r: any) => Object.entries(r.want).filter(([k, v]) => (r.have[k] ?? 0) > Math.max(v as number, r.top[k] ?? 0) * 2 + 1).map(([k, v]) => `${k} ${r.have[k]}/${v}`);
  assert.deepEqual(over(one), [], "no big overproduction: the goals make at most about twice the most the labs used (the goal keeps the size of the research that started it; it is never sized down)");
  assert.equal(one.players, 0, "no goal of the owner's was touched or created");
  // From one lab whatever the run reached: the others and the inserters feeding labs are taken away, so the growth below starts from one lab.
  await lua(
    `local s=game.surfaces[${S}] for _,i in pairs(s.find_entities_filtered{type="inserter",force="player"}) do local p,d=i.pickup_target,i.drop_target ` +
      `if (p and p.type=="lab") or (d and d.type=="lab") then i.destroy() end end ` +
      `local labs=s.find_entities_filtered{type="lab",force="player"} for k=2,#labs do labs[k].destroy() end ` +
      // (And the scale goals the earlier labs asked for: the ledger is the one-lab ledger, only the goals sized for the first lab left.)
      `local list=storage.goals[0].list for k=#list,1,-1 do if list[k].tag and list[k].tag:find("^scale") then table.remove(list,k) end end rcon.print(#labs)`);
  one = await read();
  assert.equal(one.labs, 1, "set up from one lab");
  // Packs pile up in a chest: a second lab goes one gap from the first, with an inserter between that has fuel.
  await lua(
    `local s=game.surfaces[${S}] for _,c in pairs(s.find_entities_filtered{type="container",force="player"}) do ` +
      `if c.get_item_count("wood-science-pack")>0 then c.insert{name="wood-science-pack",count=200} break end end rcon.print("piled")`);
  let two = one;
  for (let i = 0; i < 60 && two.labs < 2; i++) { await Bun.sleep(3000); two = await read(); }
  assert.ok(two.labs >= 2, "a second lab was built once packs piled up");
  let link = "";
  for (let i = 0; i < 40 && !link; i++) {
    link = await lua(
      `local s=game.surfaces[${S}] local labs=s.find_entities_filtered{type="lab",force="player"} for _,a in pairs(labs) do for _,b in pairs(labs) do ` +
        `if a~=b and ((math.abs(a.position.x-b.position.x)==4 and a.position.y==b.position.y) or (math.abs(a.position.y-b.position.y)==4 and a.position.x==b.position.x)) then ` +
        `local mid={x=(a.position.x+b.position.x)/2,y=(a.position.y+b.position.y)/2} for _,i in pairs(s.find_entities_filtered{type="inserter",position=mid,radius=0.4}) do ` +
        `if i.pickup_target==a and i.drop_target==b then local fi=i.get_fuel_inventory() rcon.print("linked fuel="..(fi and fi.get_item_count() or "electric")) return end end end end end rcon.print("")`);
    if (!link) await Bun.sleep(3000);
  }
  assert.match(link, /^linked/, "the second lab is linked head to tail by an inserter in the gap");
  assert.ok(!/fuel=0$/.test(link), `the burner inserter has fuel (${link})`);
  let both = await read();
  for (let i = 0; i < 40 && !enough(both); i++) { await Bun.sleep(3000); both = await read(); }
  assert.ok(both.labs >= 2 && enough(both), `the goals then add up to the ${both.labs} labs' use (${sums(both)})`);
  // The exact increase: the goals make the larger of what they made before and what the two labs use (one scale goal of the difference).
  assert.deepEqual(exact(both), [], `exactly what the ${both.labs} labs use, no more (${sums(both)})`);
  assert.deepEqual(over(both), [], "still no big overproduction with two labs");
  assert.equal(both.players, 0, "still no goal of the owner's touched");
  return `peat drill: 1; one lab ${sums(one)}; two labs ${sums(both)}; ${link}`;
}
// A column with one producer and several consumers delivers: every assembler of the goal made something and the goal is verified (the
// burner kit's plain inserters: the parts belt's consumers' outputs go out on the column's west side).
async function manyConsumers({ world, created }: After) {
  const { lua, surface } = world;
  const S = JSON.stringify(surface);
  const got = JSON.parse(await lua(
    `local s=game.surfaces[${S}] local o={asm=0,idle={},west=0,sized={}} ` +
      `for _,m in pairs(s.find_entities_filtered{type="assembling-machine",force="player"}) do o.asm=o.asm+1 local r=m.get_recipe() ` +
      `o.sized[#o.sized+1]=(r and r.name or "-")..":"..m.products_finished ` +
      `if m.products_finished==0 then local near={} for _,i in pairs(s.find_entities_filtered{type={"inserter"},position=m.position,radius=3.2,force="player"}) do ` +
      `local p,d=i.pickup_target,i.drop_target near[#near+1]=i.name.."@"..i.position.x..","..i.position.y.." "..(p and p.name or "ground").."->"..(d and d.name or "ground").." "..tostring(i.status) end ` +
      `local belts=s.count_entities_filtered{type="transport-belt",position=m.position,radius=4} local inv=m.get_inventory(defines.inventory.assembling_machine_input) ` +
      `local have={} for _,c in pairs(inv.get_contents()) do have[#have+1]=c.name.."="..c.count end local fuel=m.get_fuel_inventory() ` +
      `o.idle[#o.idle+1]={at=m.position.x..","..m.position.y,recipe=r and r.name or "-",status=tostring(m.status),input=table.concat(have," "),fuel=fuel and fuel.get_item_count() or "-",belts=belts,inserters=near} end ` +
      `for _,i in pairs(s.find_entities_filtered{type="inserter",position=m.position,radius=2.6,force="player"}) do local t=i.drop_target ` +
      `if t and t.type=="container" and i.position.x<m.position.x-1.5 then o.west=o.west+1 end end end ` +
      `rcon.print(helpers.table_to_json(o))`)) as any;
  assert.ok(got.asm >= 2, `two or more assemblers (${JSON.stringify(got)})`);
  assert.equal(Array.isArray(got.idle) ? got.idle.length : Object.keys(got.idle).length, 0, `every consumer delivered, none idle (${JSON.stringify(got)}; plan ${JSON.stringify(created.plan ?? created.trace ?? "")})`);
  return `assemblers ${got.asm} (${got.sized.join(" ")}), none idle, ${got.west} west outputs`;
}
const KEEP_BUSY_RUNS: Run[] = [
  { planet: "lignumis", item: "keep-busy", per_minute: 0, keepBusy: true, minutes: 40, setup: async ({ lua }) => lua(KB_SETUP),
    why: "keep-busy: wood-science-pack by lumber, burner-automation researched, machine-made wood packs, its goal verified",
    probe: kbProbe(`local made = 0 for _, m in pairs(e.surface.find_entities_filtered{type = "assembling-machine", force = f}) do local rr = m.get_recipe() ` +
      `if rr and rr.name == "wood-science-pack" then made = made + m.products_finished end end o.made = made ` +
      `o.wsp = f.technologies["wood-science-pack"].researched o.ba = f.technologies["burner-automation"].researched `),
    expect: (g) => {
      const p = g.probe ?? {};
      if (!p.wsp) return `wood-science-pack not researched (${p.state}: ${p.reason}; job ${p.job})`;
      if (!p.ba) return `burner-automation not researched (current ${p.current} ${p.research_progress}; goals ${p.goals})`;
      if (!(p.made > 0)) return `no machine-made wood packs yet (goals ${p.goals}; ${p.state}: ${p.reason})`;
      if (!/wood-science-pack AUTONOMOUS COMPLETE/.test(p.goals)) return `keep-busy's wood-science-pack goal isn't verified (COMPLETE) yet (goals ${p.goals})`;
      return null;
    }, after: peatDrillAndScienceRate },
  { planet: "obsidiax", item: "keep-busy", per_minute: 0, keepBusy: true, setup: async ({ lua }) => lua(KB_SETUP),
    why: "keep-busy: a mature rock plant mined for obsidiax-welcome, then the next target or an explained block", probe: kbProbe(),
    expect: (g) => (g.plantsLost > 0 ? `${g.plantsLost} rock plants destroyed while growing` : pastFirst(g.probe ?? {})), after: blockedDedupe },
  { planet: "gleba", item: "keep-busy", per_minute: 0, keepBusy: true, setup: async ({ lua }) => lua(KB_SETUP),
    why: "keep-busy: its first trigger researched, then a pack target or an explained block; an owner goal takes over", probe: kbProbe(),
    expect: (g) => pastFirst(g.probe ?? {}),
    after: async ({ world }) => {
      // The owner's goal comes first: keep-busy yields to it (and gets back to its own after).
      const added = (await world.game.tool("goal", { item: "stone-brick", per_minute: 10 })) as any;
      const id = added.result?.id;
      assert.ok(id, `the owner's goal was added (${JSON.stringify(added)})`);
      let seen = "";
      for (let i = 0; i < 60 && !seen; i++) {
        const j = await world.lua(MOD("") + `local a = storage.engineers[0].job local x = a and a.auto rcon.print(x and x.goal_id == "${id}" and x.origin == "PLAYER" and a.describe or "")`);
        seen = j;
        if (!seen) await Bun.sleep(500);
      }
      await world.game.tool("goal", { action: "cancel", id });
      assert.ok(seen, `a job for the owner's goal ${id} took over from keep-busy`);
      return `the owner's stone-brick goal ${id} took over ("${seen}"), then cancelled`;
    } },
  { planet: "gleba-reborn", item: "keep-busy", per_minute: 0, keepBusy: true, setup: async ({ lua }) => lua(KB_SETUP),
    why: "keep-busy: its first trigger researched, then a pack target or an explained block", probe: kbProbe(),
    expect: (g) => pastFirst(g.probe ?? {}), after: blockedDedupe },
  { planet: "fulgora", item: "keep-busy", per_minute: 0, keepBusy: true, setup: async ({ lua }) => lua(KB_SETUP),
    why: "keep-busy: the vault mined, recycling researched (or an explained block); an idle decision is cheap",
    probe: kbProbe(`o.recycling = f.technologies["recycling"].researched `),
    expect: (g) => {
      const p = g.probe ?? {};
      if (p.recycling) return null;
      return BLOCKED.has(p.state) && p.reason ? null : `recycling not researched (${p.state}: ${p.reason}; job ${p.job})`;
    },
    after: async (a) => {
      const prof = await a.world.lua(MOD(`if k:find("scripts.milestones") then M.MS = v elseif k:find("scripts.autopilot") then M.A = v elseif k:find("scripts.goals") then M.G = v end`) +
        `local rec = storage.engineers[0] local c = M.A.search_center(rec) M.MS.current(rec, c, M.G.list(0)) ` +
        `local p = helpers.create_profiler() local _, read = M.MS.current(rec, c, M.G.list(0)) p.stop() rcon.print({"", read and "read " or "cached ", p})`);
      const ms = Number(/([\d.]+)ms/.exec(prof)?.[1] ?? NaN);
      assert.ok(prof.startsWith("cached") && ms < 1, `an unchanged idle decision reuses the cached choice, cheaply (${prof})`);
      return `idle decision: ${prof}; ${await blockedDedupe(a)}`;
    } },
  { planet: "fulgora-ext", item: "keep-busy", per_minute: 0, keepBusy: true, setup: async ({ lua }) => lua(KB_SETUP),
    why: "keep-busy: the vault mined, recycling researched (or an explained block)",
    probe: kbProbe(`o.recycling = f.technologies["recycling"].researched `),
    expect: (g) => {
      const p = g.probe ?? {};
      if (p.recycling) return null;
      return BLOCKED.has(p.state) && p.reason ? null : `recycling not researched (${p.state}: ${p.reason}; job ${p.job})`;
    }, after: blockedDedupe },
];
RUNS.push(...KEEP_BUSY_RUNS);
const ROCKS = ["iron-rock-tree", "copper-rock-tree", "wood-rock-tree"];

const names = (Bun.env.PLANET || Object.keys(PLANETS).join(",")).split(",").map((n) => n.trim()).filter(Boolean) as PlanetName[];
for (const n of names) if (!(n in PLANETS)) throw new Error(`No planet case ${n}; there are ${Object.keys(PLANETS).join(", ")}`);

type Row = { case: string; goal: string; created: string; final: string; produced: string; stuck: string; result: string };
const rows: Row[] = [];
let broken = 0;

const CODES = /NO_FUEL|NEEDS_IMPORT|UNKNOWN_CAPABILITY|NO_SOURCE|CYCLE|NO_VALID_SURFACE|RECIPE_LOCKED|NEEDS_SPACE_TRAVEL|EXECUTOR_ERROR/g;
const FLUID = /\b(fluids?|pump|pipes?|water|steam|oil|sludge|muck|lava|acid)\b/i;

async function runCase(run: Run) {
  const started = Date.now();
  Object.assign(wood, { peat: 0, lastPeat: -1, firstPack: null }); // (each run counts its own)
  belt.hand = 0;
  const world = await startPlanet(run.planet, { port: 34500 });
  const { game, lua, server, surface } = world;
  const S = JSON.stringify(surface);
  try {
    // The profile first: what the world op says is here and makeable.
    const prof = await game.world();
    console.log(`  brief: ${prof.brief}`);
    console.log(`  status: ${prof.status}`);
    const fuels = (prof.world?.dynamic?.fuels ?? []) as { name: string }[];
    const mats = prof.world?.dynamic?.makeable?.materials;
    console.log(`  fuels: ${Array.isArray(fuels) ? fuels.map((f) => f.name).join(", ") || "none" : "none"}; materials: ${JSON.stringify(mats ?? [])}`);
    const ask = ["iron-plate", "stone-brick", "stone", "iron-ore", "stone-furnace", "burner-mining-drill", "burner-inserter", "wooden-chest", "coal", "wood"];
    const mk = JSON.parse(await lua(
      MOD(`if k:find("scripts.reach") then M.R = v end`) +
        `local f, s = game.forces.player, game.surfaces[${S}] local c = f.get_spawn_position(s) local ctx = M.R.context(f, s, c, {fluids = true}) ` +
        `local o = {} for _, i in ipairs(helpers.json_to_table('${JSON.stringify(ask)}')) do o[i] = M.R.makeable(ctx, i) end ` +
        `o.furnace_fuel = M.R.fuel_for(prototypes.entity["stone-furnace"], s, f) or "none" rcon.print(helpers.table_to_json(o))`,
    )) as Record<string, boolean | string>;
    console.log(`  makeable: ${Object.entries(mk).map(([k, v]) => `${k}=${v}`).join(" ")}`);
    const item = run.item === "auto" ? (mk["iron-plate"] === true ? "iron-plate" : "stone-brick") : run.item;
    // (A keep-busy run has no goal: its item only labels the run.)
    const inv = 'local e = storage.engineers[0].entity local o = {} for _, it in pairs(e.get_main_inventory().get_contents()) do o[#o + 1] = it.name .. "=" .. it.count end rcon.print(table.concat(o, " "))';
    console.log(`  start inventory: ${await lua(MOD("") + inv)}`);

    if (run.setup) console.log(`  setup: ${await run.setup(world)}`);
    // The goal, at creation and in full (a keep-busy run has none: keep-busy turned on instead).
    if (run.keepBusy) await game.testKeepBusy(true);
    const added = run.keepBusy ? { ok: true, result: { status: "ACTIVE", reason: "keep-busy" } } :
      (await game.tool("goal", { item, per_minute: run.per_minute, ...(run.recipe ? { recipe: run.recipe } : {}) })) as any;
    const g = added.ok ? added.result : { status: "ERROR", reason: added.error };
    console.log(`  goal ${item} ${run.per_minute}/min: ${JSON.stringify(g)}`);
    let full: any = null;
    if (g.id) {
      full = ((await game.tool("goal", { action: "status", id: g.id })) as any).result;
      console.log(`  fed: ${full?.fed ?? "-"} | why_by_hand: ${full?.why_by_hand ?? "-"}`);
      for (const t of full?.tasks ?? []) console.log(`    task: ${t}`);
      if (full?.plan) console.log(`    plan: ${JSON.stringify(full.plan).slice(0, 1500)}`);
    }
    const createdCodes = [...new Set(JSON.stringify(g).match(CODES) ?? [])];
    const created = `${g.status}${createdCodes.length ? ` (${createdCodes.join(",")})` : ""}`;

    // Run it.
    const tick0 = Number(await lua("rcon.print(game.tick)"));
    await lua(`game.speed=${SPEED}`);
    // In chests: only the goal block's output chests (a column's outputs, a line's units), not any chest.
    const produced = MOD("") + `local s = game.surfaces[${S}] local n, m, f = 0, 0, 0 local goal ` +
      `for _, x in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do if x.id == ${JSON.stringify(g.id ?? "")} then goal = x end end ` +
      `local b = goal and goal.block local at = {} for _, o in ipairs(b and b.outputs or {}) do if o.chest then at[#at + 1] = o.chest end end ` +
      `for _, u in ipairs(b and b.direct and b.direct.units or {}) do at[#at + 1] = u.chest end ` +
      `if goal and goal.farm and goal.farm.site then at[#at + 1] = goal.farm.site.chest end ` +
      `for _, p in ipairs(at) do local c = s.find_entities_filtered{type = "container", force = "player", position = p, radius = 0.5}[1] if c then n = n + c.get_item_count("${item}") end end ` +
      `for _, c in pairs(s.find_entities_filtered{type = {"furnace", "assembling-machine"}, force = "player"}) do local o = c.get_inventory(defines.inventory.crafter_output) if o then f = f + o.get_item_count("${item}") end end ` +
      `local e = storage.engineers[0].entity m = e and e.valid and e.get_item_count("${item}") or 0 rcon.print(n .. " " .. m .. " " .. f)`;
    const sample = MOD("") +
      `local rec = storage.engineers[0] local a = rec.auto or {} ` +
      `rcon.print(helpers.table_to_json({job = rec.job and rec.job.describe or "-", status = a.status or "-"}))`;
    let after = 0, buildAfter = 0, lastNew = tick0, tick = tick0, last = "", lastFail = "-";
    const bump = (m: Map<string, number>, k: string) => m.set(k, (m.get(k) ?? 0) + 1);
    const log: string[] = [];
    const jobs = new Map<string, number>();
    const fails = new Map<string, number>();
    const statuses = new Map<string, number>();
    const events = new Map<string, number>();
    let status = g.status as string, reason = (g.reason ?? "") as string, made = "0 0 0";
    // Rock plants (Obsidiax): each one's tick_grown, by position, for the whole run. One gone while the game
    // tick is still before its own tick_grown was destroyed growing (mined for nothing).
    // (Only names this game has: elsewhere there are none and nothing is searched.)
    const rocksLua = `local s = game.surfaces[${S}] local o, names = {}, {} for _, n in ipairs(helpers.json_to_table('${JSON.stringify(ROCKS)}')) do if prototypes.entity[n] then names[#names + 1] = n end end ` +
      `for _, p in pairs(#names > 0 and s.find_entities_filtered{name = names} or {}) do ` +
      `if p.type == "plant" then o[#o + 1] = p.position.x .. "," .. p.position.y .. "=" .. p.tick_grown end end rcon.print(game.tick .. " " .. table.concat(o, " "))`;
    const readRocks = async () => {
      const out = await lua(rocksLua);
      if (!/^\d+( |$)/.test(out)) throw new Error(`Reading the rock plants failed: ${out}`);
      const [t, ...list] = out.split(" ").filter(Boolean);
      return { tick: Number(t), plants: new Map(list.map((x) => x.split("=") as [string, string]).map(([k, v]) => [k, Number(v)])) };
    };
    let rocks = await readRocks();
    if (rocks.plants.size > 0) console.log(`  rock plants: ${rocks.plants.size}, the first grown at tick ${Math.min(...rocks.plants.values())} (now ${rocks.tick})`);
    let plantsLost = 0;
    let probe: any = null;
    const got = (): Got => ({ status, reason, chests: Number(made.split(" ")[0]), created: g, plantsLost, probe });
    let verdict: string | null = "not run";
    while (true) {
      const p = await game.poll(after, { buildAfter });
      for (const it of (p as any).items ?? []) {
        after = Math.max(after, it.id);
        events.set(it.kind, (events.get(it.kind) ?? 0) + 1);
        if (it.kind === "job_failed") bump(fails, String(it.data?.reason ?? JSON.stringify(it.data)).slice(0, 200));
      }
      tick = Number(await lua("rcon.print(game.tick)"));
      for (const l of (p as any).build_log ?? []) {
        buildAfter = Math.max(buildAfter, l.n);
        if (l.text === last) continue;
        last = l.text;
        lastNew = tick;
        const at = ((tick - tick0) / 3600).toFixed(1);
        log.push(`[${at}m] ${l.text}`);
        console.log(`  build [${at}m]: ${l.text}`);
      }
      const sm = JSON.parse(await lua(sample)) as { job: string; status: string };
      bump(jobs, sm.job);
      // (rec.auto.status is the last failed auto job: counted each time it changes.)
      if (/failed/.test(sm.status) && sm.status !== lastFail) bump(fails, sm.status.slice(0, 200));
      if (sm.status !== "-" && sm.status !== lastFail) bump(statuses, sm.status.slice(0, 160));
      lastFail = sm.status;
      if (g.id) {
        const st = ((await game.tool("goal", { action: "status", id: g.id })) as any).result ?? {};
        if (st.status !== status || (st.reason ?? "") !== reason) {
          console.log(`  goal [${((tick - tick0) / 3600).toFixed(1)}m]: ${st.status} ${st.reason ?? ""} | next ${st.next ?? "-"}`);
          lastNew = tick;
        }
        status = st.status;
        reason = st.reason ?? "";
        full = st;
      }
      if (!run.keepBusy) made = await lua(produced);
      if (!/^\d+ \d+ \d+$/.test(made)) throw new Error(`Counting ${item} failed: ${made}`);
      if (rocks.plants.size > 0) {
        const now = await readRocks();
        for (const [at, grown] of rocks.plants) if (!now.plants.has(at) && now.tick < grown) plantsLost++;
        rocks = now;
      }
      const gameMin = (tick - tick0) / 3600;
      if (run.probe) probe = JSON.parse(await lua(MOD("") + run.probe));
      if (probe && run.watch) run.watch(probe, gameMin);
      verdict = run.expect(got());
      if (verdict === null && (status !== "ACTIVE" || gameMin >= 1)) break;
      if (status === "COMPLETE" && !run.keepGoing) break;
      if (!g.id && !run.keepBusy) break;
      if (gameMin >= (run.minutes ?? MINUTES)) break;
      if ((tick - lastNew) / 3600 >= IDLE && sm.job === "-" && status !== "ACTIVE") break;
      if ((Date.now() - started) / 1000 > WALL) { console.log("  (wall-clock limit)"); break; }
      await Bun.sleep(1500);
    }
    // (Still at SPEED: the checks may wait on the goal's maintenance.)
    let afterFailed: string | null = null;
    if (run.after && run.expect(got()) === null) {
      try {
        console.log(`  after: ${await run.after({ world, created: g, final: full, log: log.map((l) => l.replace(/^\[[^\]]*\] /, "")) })}`);
      } catch (error) {
        afterFailed = error instanceof Error ? error.message : String(error);
      }
    }
    await lua("game.speed=1");
    const gameMin = ((tick - tick0) / 3600).toFixed(1);
    const [inChests, held, inMachines] = made.split(" ");
    console.log(`  after ${gameMin} game min: goal ${status} ${reason}`);
    if (!run.keepBusy) console.log(`  ${item}: ${inChests} in chests, ${held} held, ${inMachines} in machine outputs`);
    console.log(`  inventory: ${await lua(MOD("") + inv)}`);
    const built = await lua(
      `local o = {} for _, e in pairs(game.surfaces[${S}].find_entities_filtered{force = "player"}) do if e.type ~= "character" then o[e.name] = (o[e.name] or 0) + 1 end end ` +
        `local l = {} for k, v in pairs(o) do l[#l + 1] = k .. "=" .. v end table.sort(l) rcon.print(table.concat(l, " "))`,
    );
    console.log(`  built: ${built || "nothing"}`);
    const machines = await lua(
      `local st = {} for k, v in pairs(defines.entity_status) do st[v] = k end local o = {} ` +
        `for _, m in pairs(game.surfaces[${S}].find_entities_filtered{type = {"mining-drill", "furnace", "assembling-machine", "inserter", "boiler"}, force = "player"}) do ` +
        `local c = {} for i = 1, 8 do local inv = m.get_inventory(i) if inv then for _, it in pairs(inv.get_contents()) do c[#c + 1] = it.name .. "=" .. it.count end end end ` +
        `o[#o + 1] = m.name .. "@" .. m.position.x .. "," .. m.position.y .. " " .. tostring(m.status and st[m.status]) .. " [" .. table.concat(c, " ") .. "]" end rcon.print(table.concat(o, " | "))`,
    );
    if (machines) console.log(`  machines: ${machines.slice(0, 2500)}`);
    const top = (m: Map<string, number>, n = 8) => [...m.entries()].sort((a, b) => b[1] - a[1]).slice(0, n);
    console.log(`  jobs seen (samples): ${top(jobs, 12).map(([k, v]) => `${v}x ${k}`).join(" | ")}`);
    if (fails.size) console.log(`  failures: ${top(fails).map(([k, v]) => `${v}x ${k}`).join(" | ")}`);
    if (statuses.size) console.log(`  autopilot statuses: ${top(statuses, 12).map(([k, v]) => `${v}x ${k}`).join(" | ")}`);
    if (events.size) console.log(`  events: ${[...events.entries()].map(([k, v]) => `${k}=${v}`).join(" ")}`);
    const all = [reason, ...log, ...fails.keys()].join(" \n ");
    const codes = [...new Set(all.match(CODES) ?? [])];
    const fluid = [...new Set([reason, ...fails.keys(), ...log].filter((t) => FLUID.test(t)))].slice(0, 3);
    const repeated = top(fails, 1)[0];
    const stuck = status === "COMPLETE" ? "-" :
      [codes.length ? codes.join(",") : "", fluid.length ? `fluid: ${fluid[0]!.slice(0, 80)}` : "",
        repeated && repeated[1] > 1 ? `${repeated[1]}x ${repeated[0].slice(0, 80)}` : "",
        reason ? reason.slice(0, 100) : `last: ${(log.at(-1) ?? "nothing logged").slice(0, 100)}`].filter(Boolean).join("; ");
    verdict = run.expect(got()) ?? afterFailed;
    if (probe) console.log(`  probe: ${JSON.stringify(probe)}`);
    if (verdict) console.log(`  FAILED (${run.why}): ${verdict}`);
    else console.log(`  passed: ${run.why}`);
    rows.push({ case: run.planet, goal: `${item} ${run.per_minute}/min`, created, final: `${status} @${gameMin}m`, produced: `${inChests}+${held}h+${inMachines}m`,
      stuck, result: verdict ? "FAIL" : "ok" });
  } finally {
    await server.stop();
  }
}

// (ITEM=a,b: only the runs for those goal items.)
const items = Bun.env.ITEM ? Bun.env.ITEM.split(",").map((s) => s.trim()) : null;
// (RATE=a,b: only the runs at those rates per minute.)
const rates = Bun.env.RATE ? Bun.env.RATE.split(",").map((s) => Number(s.trim())) : null;
for (const run of RUNS.filter((r) => names.includes(r.planet) && (!items || items.includes(r.item)) && (!rates || rates.includes(r.per_minute)))) {
  console.log(`\n=== ${run.planet}: ${run.item} ===`);
  try {
    await runCase(run);
  } catch (error) {
    broken++;
    console.error(`${run.planet}: harness broke:`, error);
    rows.push({ case: run.planet, goal: String(run.item), created: "-", final: "HARNESS", produced: "-", stuck: String(error).slice(0, 120), result: "FAIL" });
  }
}

console.log("\n| case | goal | created | final | produced (chests+held+machines) | stuck | result |");
console.log("|---|---|---|---|---|---|---|");
for (const r of rows) console.log(`| ${r.case} | ${r.goal} | ${r.created} | ${r.final} | ${r.produced} | ${r.stuck.replace(/\|/g, "/")} | ${r.result} |`);
const failed = rows.filter((r) => r.result !== "ok").length;
console.log(failed ? `${failed} of ${rows.length} planet goal runs failed.` : `All ${rows.length} planet goal runs passed.`);
if (failed || broken) process.exitCode = 1;
