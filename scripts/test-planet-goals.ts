// One basic local goal per start (scripts/planets.ts), keep-busy off, the engineer with only what a fresh
// start gives (the mod's kit; Obsidiax's failed-engineer chest), run at SPEED for up to MINUTES game minutes,
// stopping once the case's expectation is met, the goal is complete, or it has sat blocked doing nothing.
// Prints per run: the profile status, the goal at creation (status, reason, fed, why_by_hand, plan), what the
// engineer did (build log, jobs, failures), what got made and where it got stuck; then a summary table, and
// fails when a case's expectation isn't met. PLANET=a,b picks cases (default all seven).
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
type Run = { planet: PlanetName; item: string | "auto"; per_minute: number; expect: Expect; why: string; minutes?: number; probe?: string };
const RUNS: Run[] = [
  { planet: "nauvis", item: "iron-plate", per_minute: 30, expect: complete, why: "COMPLETE" },
  { planet: "gleba", item: "iron-plate", per_minute: 10, expect: produces, why: "plates in chests (hand-fed from stromatolites)" },
  { planet: "gleba", item: "stone-brick", per_minute: 10, expect: (g) => (g.status === "COMPLETE" ? null : produces(g)), why: "COMPLETE or bricks in chests" },
  { planet: "gleba-reborn", item: "iron-plate", per_minute: 10, expect: produces, why: "plates in chests" },
  { planet: "lignumis", item: "stone-brick", per_minute: 10, expect: complete, why: "COMPLETE" },
  // Research in a burner lab: the vanilla lab is locked on Lignumis, its wood lab burns fuel and takes wood
  // packs. burner-automation (wood packs, hand-made) unlocks the burner assemblers that then make the packs.
  { planet: "lignumis", item: "wood-science-pack", per_minute: 5, minutes: 40,
    why: "burner-automation researched in a fueled wood lab, machine-made wood packs in chests",
    probe: `local s = storage.engineers[0].entity.surface local f = game.forces.player local labs, fueled = 0, 0 ` +
      `for _, l in pairs(s.find_entities_filtered{type = "lab", force = f}) do labs = labs + 1 local fi = l.get_fuel_inventory() if fi and not fi.is_empty() then fueled = fueled + 1 end end ` +
      `local made = 0 for _, m in pairs(s.find_entities_filtered{type = "assembling-machine", force = f}) do local r = m.get_recipe() if r and r.name == "wood-science-pack" then made = made + m.products_finished end end ` +
      `rcon.print(helpers.table_to_json({researched = f.technologies["burner-automation"].researched, labs = labs, fueled = fueled, made = made}))`,
    expect: (g) => {
      const p = g.probe ?? {};
      if (!p.researched) return `burner-automation not researched (labs ${p.labs}, fueled ${p.fueled}; ${g.status} ${g.reason})`;
      if (!(p.labs > 0)) return "no lab built";
      if (!(p.made > 0)) return `no wood packs made by assemblers yet (${g.status} ${g.reason})`;
      return produces(g);
    } },
  // iron-plate when the profile finds it makeable, else stone-brick; its rock plants grow for 5 minutes first.
  { planet: "obsidiax", item: "auto", per_minute: 10, why: "bricks in chests, no rock plant lost while growing",
    expect: (g) => (g.plantsLost > 0 ? `${g.plantsLost} rock plants destroyed while still growing` : produces(g)) },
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
const ROCKS = ["iron-rock-tree", "copper-rock-tree", "wood-rock-tree"];

const names = (Bun.env.PLANET || Object.keys(PLANETS).join(",")).split(",").map((n) => n.trim()).filter(Boolean) as PlanetName[];
for (const n of names) if (!(n in PLANETS)) throw new Error(`No planet case ${n}; there are ${Object.keys(PLANETS).join(", ")}`);

type Row = { case: string; goal: string; created: string; final: string; produced: string; stuck: string; result: string };
const rows: Row[] = [];
let broken = 0;

const MOD = (mods: string) => `__ai-engineer__ local M = {} for k, v in pairs(package.loaded) do ${mods} end `;
const CODES = /NO_FUEL|NEEDS_IMPORT|UNKNOWN_CAPABILITY|NO_SOURCE|CYCLE|NO_VALID_SURFACE|RECIPE_LOCKED|NEEDS_SPACE_TRAVEL|EXECUTOR_ERROR/g;
const FLUID = /\b(fluids?|pump|pipes?|water|steam|oil|sludge|muck|lava|acid)\b/i;

async function runCase(run: Run) {
  const started = Date.now();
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
    const inv = 'local e = storage.engineers[0].entity local o = {} for _, it in pairs(e.get_main_inventory().get_contents()) do o[#o + 1] = it.name .. "=" .. it.count end rcon.print(table.concat(o, " "))';
    console.log(`  start inventory: ${await lua(MOD("") + inv)}`);

    // The goal, at creation and in full.
    const added = (await game.tool("goal", { item, per_minute: run.per_minute })) as any;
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
      made = await lua(produced);
      if (!/^\d+ \d+ \d+$/.test(made)) throw new Error(`Counting ${item} failed: ${made}`);
      if (rocks.plants.size > 0) {
        const now = await readRocks();
        for (const [at, grown] of rocks.plants) if (!now.plants.has(at) && now.tick < grown) plantsLost++;
        rocks = now;
      }
      if (run.probe) probe = JSON.parse(await lua(MOD("") + run.probe));
      const gameMin = (tick - tick0) / 3600;
      verdict = run.expect(got());
      if (verdict === null && (status !== "ACTIVE" || gameMin >= 1)) break;
      if (status === "COMPLETE") break;
      if (!g.id) break;
      if (gameMin >= (run.minutes ?? MINUTES)) break;
      if ((tick - lastNew) / 3600 >= IDLE && sm.job === "-" && status !== "ACTIVE") break;
      if ((Date.now() - started) / 1000 > WALL) { console.log("  (wall-clock limit)"); break; }
      await Bun.sleep(1500);
    }
    await lua("game.speed=1");
    const gameMin = ((tick - tick0) / 3600).toFixed(1);
    const [inChests, held, inMachines] = made.split(" ");
    console.log(`  after ${gameMin} game min: goal ${status} ${reason}`);
    console.log(`  ${item}: ${inChests} in chests, ${held} held, ${inMachines} in machine outputs`);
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
    verdict = run.expect(got());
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
for (const run of RUNS.filter((r) => names.includes(r.planet) && (!items || items.includes(r.item)))) {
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
