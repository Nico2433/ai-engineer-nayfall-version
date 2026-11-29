// Each kind of start (scripts/planets.ts), checked against the game itself, not world.lua: the tiles' fluids,
// what nearby things give when mined, a few spoil results, recipes and trigger technologies, from
// docs/research/planet-starts.md. On a failure it prints everything found, so a wrong fact can be told from a
// broken fixture. PLANET=a,b picks cases (default all, one after another).
import { strict as assert } from "node:assert";
import { PLANETS, RADIUS, startPlanet, type PlanetName } from "./planets";
import type { Game } from "../app/src/game";
import { cleanText, fitTips, TIP_MAX, TIPS_MAX } from "../app/src/tips";

type Facts = {
  /** Resource entity name -> count, and its resource category. */
  resources: Record<string, number>;
  categories: Record<string, string>;
  /** Tile name -> its fluid (absent: none) and count, for tiles present. */
  tiles: Record<string, { fluid?: string; n: number }>;
  /** Trees, rocks, plants, fish, ruins (simple entities) -> count and mining products. */
  nature: Record<string, { n: number; products: string[] }>;
  triggers: Record<string, any>;
  spoil: Record<string, { to?: string; ticks: number }>;
  recipes: Record<string, string[]>;
  /** Recipes using an item -> their products. */
  uses: Record<string, Record<string, string[]>>;
  /** Technology -> the recipes it unlocks. */
  unlocks: Record<string, string[]>;
  researched: Record<string, boolean>;
  remains: Record<string, string[] | string>;
  chest?: { at: string; items: Record<string, number> };
};

const ASK = {
  triggers: ["steam-power", "electronics", "landfill", "recycling", "wood-science-pack", "obsidiax-welcome", "biochamber"],
  spoil: ["iron-bacteria", "copper-bacteria", "gold-bacteria", "iron-rock-bacteria", "copper-rock-bacteria"],
  recipes: ["scrap-recycling"],
  uses: ["iron-bacteria", "iron-rock-bacteria"],
  unlocks: ["biochamber"],
  researched: ["planet-discovery-obsidiax"],
  remains: ["fulgoran-ruin-vault", "fulgoran-ruin-big"],
};

const names = (Bun.env.PLANET || Object.keys(PLANETS).join(",")).split(",").map((n) => n.trim()).filter(Boolean) as PlanetName[];
for (const n of names) if (!(n in PLANETS)) throw new Error(`No planet case ${n}; there are ${Object.keys(PLANETS).join(", ")}`);

const factsLua = (surface: string) =>
  `local s=game.surfaces[${JSON.stringify(surface)}] local o=game.forces.player.get_spawn_position(s) local r=${RADIUS * 32} ` +
  `local a={{o.x-r,o.y-r},{o.x+r,o.y+r}} local ask=helpers.json_to_table(${JSON.stringify(JSON.stringify(ASK))}) ` +
  `local F={resources={},categories={},tiles={},nature={},triggers={},spoil={},recipes={},uses={},unlocks={},researched={},remains={}} ` +
  `for _,e in pairs(s.find_entities_filtered{type="resource",area=a}) do F.resources[e.name]=(F.resources[e.name] or 0)+1 F.categories[e.name]=e.prototype.resource_category end ` +
  `for _,t in pairs(s.find_tiles_filtered{area=a}) do local x=F.tiles[t.name] if not x then local f=t.prototype.fluid x={n=0,fluid=f and f.name} F.tiles[t.name]=x end x.n=x.n+1 end ` +
  `for _,e in pairs(s.find_entities_filtered{type={"simple-entity","tree","plant","fish"},area=a}) do local x=F.nature[e.name] ` +
  `if not x then local m=e.prototype.mineable_properties local p={} for _,q in pairs(m and m.products or {}) do p[#p+1]=q.name end x={n=0,products=p} F.nature[e.name]=x end x.n=x.n+1 end ` +
  `for _,n in pairs(ask.triggers) do local t=prototypes.technology[n] if t and t.research_trigger then F.triggers[n]=t.research_trigger end end ` +
  `for _,n in pairs(ask.spoil) do local i=prototypes.item[n] if i then F.spoil[n]={to=i.spoil_result and i.spoil_result.name,ticks=i.get_spoil_ticks()} end end ` +
  `for _,n in pairs(ask.recipes) do local rc=prototypes.recipe[n] if rc then local p={} for _,q in pairs(rc.products) do p[#p+1]=q.name end F.recipes[n]=p end end ` +
  `for _,n in pairs(ask.uses) do local u={} for rn,rc in pairs(prototypes.recipe) do for _,i in pairs(rc.ingredients) do if i.name==n then local p={} for _,q in pairs(rc.products) do p[#p+1]=q.name end u[rn]=p end end end F.uses[n]=u end ` +
  `for _,n in pairs(ask.unlocks) do local t=prototypes.technology[n] if t then local l={} for _,e in pairs(t.effects) do if e.type=="unlock-recipe" then l[#l+1]=e.recipe end end F.unlocks[n]=l end end ` +
  `for _,n in pairs(ask.researched) do local t=game.forces.player.technologies[n] if t then F.researched[n]=t.researched end end ` +
  `for _,n in pairs(ask.remains) do local p=prototypes.entity[n] if p then local ok,v=pcall(function() return p.remains_when_mined end) ` +
  `if not ok then F.remains[n]="unreadable" else local l={} for _,q in pairs(v or {}) do l[#l+1]=q.name end F.remains[n]=l end end end ` +
  `local c=prototypes.entity["failed-engineer"] and s.find_entities_filtered{name="failed-engineer",limit=1}[1] if c then local it={} for _,q in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do it[q.name]=q.count end ` +
  `F.chest={at=c.position.x..","..c.position.y,items=it} end ` +
  `rcon.print(helpers.table_to_json(F))`;

// The checks for each case, on the facts read from the game.
const has = (list: string[] | undefined, ...want: string[]) => want.every((w) => list?.includes(w));
const fluids = (f: Facts) => new Set(Object.values(f.tiles).map((t) => t.fluid).filter(Boolean));
const noPatches = (f: Facts, ...ores: string[]) => ores.forEach((o) => assert.ok(!f.resources[o], `no ${o} patch (${f.resources[o]} tiles found)`));
const trigger = (f: Facts, tech: string, type: string, what: string) => {
  const t = f.triggers[tech];
  const got = t && (t.item?.name ?? t.item ?? t.entity?.name ?? (t.entities ?? []).join(","));
  assert.ok(t?.type === type && String(got).split(",").includes(what), `${tech}: ${type} ${what} (got ${JSON.stringify(t)})`);
};
const spoils = (f: Facts, item: string, to: string, ticks: number) =>
  assert.deepEqual([f.spoil[item]?.to, f.spoil[item]?.ticks], [to, ticks], `${item} spoils into ${to} in ${ticks} ticks`);
const gives = (f: Facts, entity: string, ...items: string[]) =>
  assert.ok(has(f.nature[entity]?.products, ...items), `${entity} near spawn gives ${items.join(", ")} (got ${f.nature[entity]?.products ?? "none near"})`);
const strom = (f: Facts) => {
  noPatches(f, "iron-ore", "copper-ore", "coal", "uranium-ore", "crude-oil");
  assert.ok(f.resources.stone, `a stone patch (${f.resources.stone ?? 0} tiles)`);
  gives(f, "iron-stromatolite", "iron-ore", "iron-bacteria");
  gives(f, "copper-stromatolite", "copper-ore", "copper-bacteria");
  assert.ok(fluids(f).has("water"), "water tiles (wetlands, lakes)");
};

const CHECKS: Record<PlanetName, (f: Facts) => void> = {
  nauvis(f) {
    for (const o of ["iron-ore", "copper-ore", "coal", "stone"]) assert.ok(f.resources[o], `a ${o} patch (${f.resources[o] ?? 0} tiles)`);
    assert.ok(fluids(f).has("water"), "water");
    gives(f, "huge-rock", "stone", "coal");
    trigger(f, "steam-power", "craft-item", "iron-plate");
    trigger(f, "electronics", "craft-item", "copper-plate");
  },
  gleba(f) {
    strom(f);
    spoils(f, "iron-bacteria", "iron-ore", 3600);
    trigger(f, "steam-power", "mine-entity", "iron-stromatolite");
    trigger(f, "electronics", "mine-entity", "copper-stromatolite");
    trigger(f, "landfill", "mine-entity", "stone");
  },
  "gleba-reborn"(f) {
    strom(f);
    // Bacteria spoil into spoilage, not ore: ore comes from the biochamber's recipes.
    spoils(f, "iron-bacteria", "spoilage", 18000);
    spoils(f, "copper-bacteria", "spoilage", 18000);
    const toOre = Object.entries(f.uses["iron-bacteria"] ?? {}).filter(([, p]) => p.includes("iron-ore")).map(([r]) => r);
    assert.ok(toOre.some((r) => f.unlocks.biochamber?.includes(r)), `biochamber unlocks iron bacteria -> ore (recipes to ore: ${toOre}; biochamber unlocks ${f.unlocks.biochamber})`);
  },
  lignumis(f) {
    noPatches(f, "iron-ore", "copper-ore", "coal");
    assert.ok(f.resources.peat && f.resources.stone, `peat and stone patches (${f.resources.peat ?? 0}, ${f.resources.stone ?? 0} tiles)`);
    assert.ok(f.resources["gold-patch"] && f.categories["gold-patch"] !== "basic-solid", `a gold patch that isn't basic mining (${f.categories["gold-patch"]})`);
    gives(f, "gold-stromatolite", "gold-ore", "gold-bacteria");
    spoils(f, "gold-bacteria", "gold-ore", 3600);
    trigger(f, "wood-science-pack", "craft-item", "lumber");
  },
  obsidiax(f) {
    assert.deepEqual(Object.keys(f.resources), [], "no resource patches");
    assert.ok(fluids(f).has("lava"), "lava");
    gives(f, "iron-rock-tree", "iron-rock-bacteria", "stone");
    gives(f, "copper-rock-tree", "copper-rock-bacteria", "stone");
    gives(f, "wood-rock-tree", "wood", "coal", "stone");
    spoils(f, "iron-rock-bacteria", "stone", 18000);
    trigger(f, "obsidiax-welcome", "mine-entity", "iron-rock-tree");
    assert.ok(Object.values(f.uses["iron-rock-bacteria"] ?? {}).some((p) => p.includes("iron-plate")), "fresh rock bacteria make iron plates");
    // (The copied first visit.)
    assert.equal(f.researched["planet-discovery-obsidiax"], true, "Obsidiax discovered");
    assert.equal(f.chest?.at, "4,10", "the failed engineer's chest at (4,10)");
    assert.equal(f.chest?.items["lucky-coin"], 6, "6 lucky coins in it");
  },
  fulgora(f) {
    assert.deepEqual(Object.keys(f.resources), ["scrap"], "scrap is the only patch");
    assert.ok(f.nature["fulgoran-ruin-vault"], `a fulgoran-ruin-vault within ${RADIUS} chunks`);
    assert.ok(fluids(f).has("heavy-oil") && !fluids(f).has("water"), "heavy oil, no water tiles");
    assert.ok(!Object.keys(f.nature).some((n) => n === "fish" || /tree/.test(n)), "no trees or fish");
    trigger(f, "recycling", "mine-entity", "fulgoran-ruin-vault");
    assert.ok(has(f.recipes["scrap-recycling"], "solid-fuel", "ice"), "scrap recycles into solid fuel and ice");
  },
  "fulgora-ext"(f) {
    assert.ok(f.nature["fulgoran-ruin-vault"], `a fulgoran-ruin-vault within ${RADIUS} chunks`);
    assert.equal(f.tiles["oil-ocean-deep"]?.fluid, "fulgora-sludge", "deep ocean gives sludge");
    assert.equal(f.tiles["oil-ocean-shallow"]?.fluid, "fulgora-chemical-muck", "shallow ocean gives chemical muck");
    // Fulgora Extended changes only those two tiles: the "-2" variants keep heavy oil (its fulgora.lua).
    const oily = Object.entries(f.tiles).filter(([, t]) => t.fluid === "heavy-oil").map(([n]) => n);
    assert.ok(oily.every((n) => /-2$/.test(n)), `heavy oil only on the -2 ocean tiles (got ${oily})`);
    if (oily.length) console.log(`  note: heavy oil is still on ${oily.map((n) => `${n} (${f.tiles[n]!.n} tiles)`).join(", ")}`);
    const scrap = f.recipes["scrap-recycling"];
    assert.ok(!has(scrap, "solid-fuel") && !has(scrap, "ice") && has(scrap, "iron-plate", "display-panel", "scrap-decayed-uranium"), `scrap recycling: no solid fuel or ice; iron plate, display panel, decayed uranium (got ${scrap})`);
    gives(f, "fulgoran-ruin-small", "solid-fuel", "explosives", "ice");
    const remains = f.remains["fulgoran-ruin-vault"];
    assert.ok(Array.isArray(remains) && remains.length > 0, `the vault breaks down in stages (remains_when_mined: ${JSON.stringify(remains)})`);
  },
};

// The game's tips each start gets (mod/scripts/tips.lua's rule), from docs/research/planet-starts.md section 2.
const TIPS: Record<PlanetName, string[]> = {
  nauvis: [],
  gleba: ["gleba-briefing", "agriculture", "spoilables", "spoilables-result", "spoilables-research"],
  "gleba-reborn": ["gleba-briefing", "agriculture", "spoilables", "spoilables-result", "spoilables-research"],
  lignumis: ["lignumis-briefing", "lignumis-burner-agriculture", "lignumis-noise", "lignumis-steam", "lignumis-escaping"],
  obsidiax: [],
  fulgora: ["fulgora-briefing", "lightning-mechanics"],
  "fulgora-ext": ["fulgora-briefing", "lightning-mechanics"],
};

async function checkTips(name: PlanetName, game: Game, surface: string) {
  const tips = await game.tips(surface);
  const ids = tips.map((t) => t.id);
  try {
    assert.deepEqual([...ids].sort(), [...TIPS[name]].sort(), `${name}'s tips`);
    for (const t of tips) {
      assert.ok(t.title && t.text, `${t.id} has a title and a text`);
      assert.ok(!/Unknown key/.test(t.title + t.text), `${t.id} translated`);
    }
    const fit = fitTips(tips);
    for (const t of fit) {
      assert.ok(!/[[\]]|__|Unknown control/.test(t.title + t.text), `${t.id} has no rich text or placeholders left: ${t.title}: ${t.text}`);
      assert.ok(t.title.length + t.text.length <= TIP_MAX, `${t.id} within ${TIP_MAX}`);
    }
    assert.ok(fit.reduce((n, t) => n + t.title.length + t.text.length, 0) <= TIPS_MAX, `all within ${TIPS_MAX}`);
    // English: the server's language (a headless one has no other).
    if (fit.length) assert.match(fit.map((t) => t.text).join(" "), /\b(the|and|to)\b/, "English text");
    return `${ids.length} tips${fit.length < ids.length ? `, ${fit.length} after caps` : ""}`;
  } catch (error) {
    console.error(`${name}: tips found:`, JSON.stringify(tips, null, 1));
    throw error;
  }
}

// What a headless server prints for a tip's __CONTROL__ placeholders, and that cleaning removes them.
async function checkPlaceholders(lua: (code: string) => Promise<string>) {
  const raw = await lua('rcon.print({"tips-and-tricks-item-description.clear-cursor"})');
  console.log(`  headless clear-cursor tip: ${JSON.stringify(raw.slice(0, 120))}`);
  const clean = cleanText(raw);
  assert.ok(!/[[\]]|__|Unknown control/.test(clean), `clear-cursor cleaned: ${clean}`);
}

// Recipes of several categories under Gleba Reborn, judged by every category, not the first: iron-bacteria
// (organic, crafting) is hand-craftable (the world op's count), and the ore recipe (hand-crafting,
// advanced-crafting, organic) gets an assembler through goals' graph and plan (hand-crafting has no machine).
const MULTI = "gleba-reborn-iron-ore-precipitation";
const HAND = "iron-bacteria";
async function checkCategories(world: Awaited<ReturnType<typeof startPlanet>>) {
  const where = { surface: world.surface, position: { x: 0, y: 0 } };
  const cats = await world.lua(`rcon.print(table.concat(prototypes.recipe["${MULTI}"].categories, ",") .. "|" .. table.concat(prototypes.recipe["${HAND}"].categories, ","))`);
  assert.equal(cats, "hand-crafting,advanced-crafting,organic|organic,crafting", `${MULTI}'s and ${HAND}'s categories`);
  const before = (await world.game.world(where)).world.hand_craftable as number;
  await world.lua(`game.forces.player.recipes["${HAND}"].enabled = true`);
  const after = (await world.game.world(where)).world.hand_craftable as number;
  assert.equal(after, before + 1, `${HAND} hand-craftable once enabled (world op: ${before} -> ${after})`);
  const got = await world.lua(
    `__ai-engineer__ local m = {} for k, v in pairs(package.loaded) do if k:find("scripts.goals") then m.goals = v elseif k:find("scripts.plan") then m.plan = v end end ` +
      `local force, surface = game.forces.player, game.surfaces["${world.surface}"] ` +
      `local g = m.goals.game_graph(force, surface) local r = g.recipe("${MULTI}") local gm = g.machine(r.category) ` +
      `local pm, pc = m.plan.recipe_machine(m.plan.context(force), prototypes.recipe["${MULTI}"]) ` +
      `rcon.print(table.concat({r.category, gm and gm.name or "none", pc or "none", pm and pm.proto.name or "none"}, "|"))`,
  );
  // (iron-ore itself is a mined source, so a goal never reaches this recipe: the graph and plan are asked directly.)
  assert.equal(got, "advanced-crafting|assembling-machine-1|advanced-crafting|assembling-machine-1",
    `${MULTI}: goals' graph category and machine, plan.recipe_machine's (got ${got})`);
  return `${HAND} hand-craftable; ${MULTI} in ${got.split("|")[1]}`;
}

let failed = 0;
for (const name of names) {
  const started = Date.now();
  let world;
  try {
    world = await startPlanet(name, { port: 34500 });
    const raw = await world.lua(factsLua(world.surface));
    if (!raw.startsWith("{")) throw new Error(`Reading the facts failed: ${raw}`);
    const facts = JSON.parse(raw) as Facts;
    try {
      CHECKS[name](facts);
    } catch (error) {
      console.error(`${name}: what the game has:`, JSON.stringify(facts, null, 1));
      throw error;
    }
    const tipped = await checkTips(name, world.game, world.surface);
    if (name === "nauvis") await checkPlaceholders(world.lua);
    if (name === "gleba-reborn") console.log(`  ${await checkCategories(world)}`);
    const copy = name === "obsidiax" ? " (fixture copy)" : "";
    console.log(`${name}: passed${copy} (on ${world.surface}, ${world.tile}; ${world.chunks} chunks generated; ${Object.keys(facts.resources).join(", ") || "no patches"}; ${tipped}; ${((Date.now() - started) / 1000).toFixed(0)} s)`);
  } catch (error) {
    failed++;
    console.error(`${name}: FAILED`, error);
  } finally {
    await world?.server.stop();
  }
}
console.log(failed ? `${failed} of ${names.length} planet cases failed.` : `All ${names.length} planet cases passed.`);
if (failed) process.exitCode = 1;
