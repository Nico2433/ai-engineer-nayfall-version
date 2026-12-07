// Each kind of start (scripts/planets.ts), checked against the game itself, not world.lua: the tiles' fluids,
// what nearby things give when mined, a few spoil results, recipes and trigger technologies, from
// docs/research/planet-starts.md. On a failure it prints everything found, so a wrong fact can be told from a
// broken fixture. Each case also checks the mod answers and keeps its tool catalog among the case's mods.
// PLANET=a,b picks cases (default all, one after another).
import { strict as assert } from "node:assert";
import { PLANETS, RADIUS, startPlanet, type PlanetName } from "./planets";
import { HARNESS_PROTOCOL, type Game } from "./lib/game";
import { TOOL_DEFS } from "./lib/test/tool-catalog";
import { cleanText, fitTips, TIP_MAX, TIPS_MAX } from "./lib/tips";
import { worldNotes } from "./lib/agent";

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
  /** Seed item -> the plant it grows and what that plant yields when harvested. */
  seeds: Record<string, { plant: string; yields: string[] }>;
  /** Technology -> the plants its mine trigger names, and its prerequisites. */
  plant_techs: Record<string, { plants: string[]; pre: string[] | Record<string, never> }>;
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
  // Planting evidence: each seed's plant and what it yields, and technologies whose mine trigger names a plant with their prerequisites.
  `F.seeds={} for n,it in pairs(prototypes.item) do local p=it.plant_result if p then local y={} for _,q in pairs(p.mineable_properties.products or {}) do y[#y+1]=q.name end F.seeds[n]={plant=p.name,yields=y} end end ` +
  `F.plant_techs={} for n,t in pairs(prototypes.technology) do local tr=t.research_trigger if tr and tr.type=="mine-entity" then local es={} for _,e in pairs(tr.entities or {}) do local en=type(e)=="table" and e.name or e local ep=prototypes.entity[en] if ep and ep.type=="plant" then es[#es+1]=en end end ` +
  `if #es>0 then local pre={} for pn in pairs(t.prerequisites) do pre[#pre+1]=pn end F.plant_techs[n]={plants=es,pre=pre} end end end ` +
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
const seed = (f: Facts, item: string, plant: string, ...yields: string[]) =>
  assert.ok(f.seeds[item]?.plant === plant && has(f.seeds[item]!.yields, ...yields), `${item} grows ${plant} yielding ${yields.join(", ")} (got ${JSON.stringify(f.seeds[item])})`);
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
    seed(f, "yumako-seed", "yumako-tree", "yumako");
    seed(f, "jellynut-seed", "jellystem", "jellynut");
    spoils(f, "iron-bacteria", "iron-ore", 3600);
    trigger(f, "steam-power", "mine-entity", "iron-stromatolite");
    trigger(f, "electronics", "mine-entity", "copper-stromatolite");
    trigger(f, "landfill", "mine-entity", "stone");
  },
  "gleba-reborn"(f) {
    strom(f);
    seed(f, "yumako-seed", "yumako-tree", "yumako");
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
    // Planted trees aren't the wild ones (tree-plant vs tree-01...): planted by Lignumis's soil, not by name.
    seed(f, "tree-seed", "tree-plant", "wood");
  },
  obsidiax(f) {
    assert.deepEqual(Object.keys(f.resources), [], "no resource patches");
    assert.ok(fluids(f).has("lava"), "lava");
    gives(f, "iron-rock-tree", "iron-rock-bacteria", "stone");
    gives(f, "copper-rock-tree", "copper-rock-bacteria", "stone");
    gives(f, "wood-rock-tree", "wood", "coal", "stone");
    spoils(f, "iron-rock-bacteria", "stone", 18000);
    trigger(f, "obsidiax-welcome", "mine-entity", "iron-rock-tree");
    seed(f, "iron-rock-seed", "iron-rock-tree", "iron-rock-bacteria", "stone");
    seed(f, "wood-rock-seed", "wood-rock-tree", "wood", "stone");
    // The planet link: the welcome research needs the one that unlocks Obsidiax and names the starter rock plants.
    const welcome = f.plant_techs["obsidiax-welcome"];
    assert.ok(welcome && has(welcome.plants, "iron-rock-tree", "copper-rock-tree", "wood-rock-tree") && has(Object.values(welcome.pre), "planet-discovery-obsidiax"),
      `obsidiax-welcome needs planet-discovery-obsidiax and names the rock plants (got ${JSON.stringify(welcome)})`);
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
  // Obsidiax ships none: its compat pack's (mod/scripts/compat/obsidiax.lua).
  obsidiax: ["ai-engineer-obsidiax-planting", "ai-engineer-obsidiax-seeds", "ai-engineer-obsidiax-bacteria", "ai-engineer-obsidiax-cubes", "ai-engineer-obsidiax-cold", "ai-engineer-obsidiax-ice"],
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
    if (name === "obsidiax") {
      assert.equal(fit.length, ids.length, "every Obsidiax compat tip fits the caps");
      const all = fit.map((t) => `${t.title}: ${t.text}`).join(" ");
      for (const fact of ["rock plants", "1000 lava", "obsidiax-ice-foundry", "turn into stone 5 minutes", "fuel of the obsidiax-foundry, the obsidiax-ice-foundry", "obsidiax-lab", "within 4 tiles of lava", "on frozen ground also give 1 ice"])
        assert.ok(all.includes(fact), `the Obsidiax tips say "${fact}"`);
    }
    // English: the server's language (a headless one has no other).
    if (fit.length) assert.match(fit.map((t) => t.text).join(" "), /\b(the|and|to)\b/, "English text");
    return `${ids.length} tips${fit.length < ids.length ? `, ${fit.length} after caps` : ""}`;
  } catch (error) {
    console.error(`${name}: tips found:`, JSON.stringify(tips, null, 1));
    throw error;
  }
}

// The system prompt's world section the app makes from the world and tips ops (agent.ts worldNotes, as the
// runner does): the brief always, tips exactly when the planet has some. Printed whole but on Nauvis (its pack).
async function printNotes(name: PlanetName, game: Game) {
  const here = await game.world();
  const tips = fitTips(await game.tips());
  const notes = worldNotes({ planet: here.world.planet ?? here.world.surface, brief: here.brief, tips }).trim();
  assert.ok(here.brief && notes.includes(`This world:\n- ${here.brief}`), `${name}: the brief is in the notes`);
  assert.equal(notes.includes("Tips for this planet:"), tips.length > 0, `${name}: tips in the notes exactly when there are some`);
  const size = `${notes.length} chars, about ${Math.ceil(notes.length / 3)} tokens by the app's estimate (${Math.ceil(notes.length / 4)} at 4 a token)`;
  return name === "nauvis" ? `system prompt world section: ${size}` : `system prompt world section (${size}):\n${notes}`;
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
  const before = (await world.game.world(where)).world.dynamic.hand_craftable as number;
  // (Enabling a recipe isn't research: the cached dynamic facts are dropped by hand.)
  await world.lua(`game.forces.player.recipes["${HAND}"].enabled = true`);
  await world.lua(`__ai-engineer__ storage.world_dynamic = {} rcon.print(1)`);
  const after = (await world.game.world(where)).world.dynamic.hand_craftable as number;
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

// What reach.makeable (the mod's) says at the start, per case: `yes`/`no` items asserted, `show` printed. `locked`:
// recipes that must still be locked at the start (why an item is `no` in the planet's real mechanics).
// `water`: also assert fluid_makeable("water") equals whether the offshore pump's recipe is enabled.
// `stage`: an entity some ruin breaks down into, which must count as present through that ruin.
const MAKEABLE: Record<PlanetName, { yes: string[]; no?: string[]; show?: string[]; locked?: string[]; water?: boolean; stage?: string }> = {
  nauvis: { yes: ["iron-plate", "copper-plate", "stone-brick", "iron-gear-wheel"], water: true },
  gleba: { yes: ["iron-plate", "copper-plate", "iron-ore"] },
  "gleba-reborn": { yes: ["iron-plate", "copper-plate", "iron-ore"] },
  // Gold ore from stromatolites, smelted; no iron on Lignumis (it's brought from Nauvis).
  lignumis: { yes: ["gold-plate", "gold-ore"], no: ["iron-plate"] },
  // Rock bacteria by hand from the rock trees; smelting them into plates (iron-bacteria-raw) needs research first.
  obsidiax: { yes: ["iron-rock-bacteria", "stone"], no: ["iron-plate"], locked: ["iron-bacteria-raw"] },
  // Scrap by hand, stone and copper cable from the ruins; iron and solid fuel only through scrap recycling,
  // unlocked by mining the vault (research).
  fulgora: { yes: ["scrap", "stone", "copper-cable"], no: ["iron-plate", "solid-fuel"], locked: ["scrap-recycling"] },
  // Fulgora Extended's ruins give iron plates and solid fuel by hand (scrap recycling is still locked).
  "fulgora-ext": { yes: ["scrap", "solid-fuel", "iron-plate"], show: ["ice", "explosives", "stone"], locked: ["scrap-recycling"], stage: "fulgoran-ruin-vault" },
};

async function checkMakeable(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const want = MAKEABLE[name];
  const items = [...want.yes, ...(want.no ?? []), ...(want.show ?? [])];
  const pre =
    `__ai-engineer__ local R for k, v in pairs(package.loaded) do if k:find("scripts.reach") then R = v end end ` +
    `local f, s = game.forces.player, game.surfaces["${world.surface}"] local c = f.get_spawn_position(s) ` +
    `local items = helpers.json_to_table('${JSON.stringify(items)}') `;
  // A profile's worth of questions on a new context: first with nothing built yet (prototype tables, map
  // scans), then again with the map answers cached in storage (as every later profile is).
  const run = `local ctx = R.context(f, s, c, {fluids = true}) local res = {} for _, i in ipairs(items) do res[i] = R.makeable(ctx, i) end `;
  const out = (await world.lua(
    pre + `local p1 = helpers.create_profiler() ${run} p1.stop() local p2 = helpers.create_profiler() ${run} p2.stop() ` +
      `local extra = {} ${want.water ? `extra.water = R.fluid_makeable(ctx, "water") extra.pump = f.recipes["offshore-pump"].enabled ` : ""}` +
      `extra.locked = {} for _, r in ipairs(helpers.json_to_table('${JSON.stringify(want.locked ?? [])}') or {}) do extra.locked[r] = f.recipes[r] and f.recipes[r].enabled end ` +
      (want.stage
        ? `local ok, rem = pcall(function() return prototypes.entity["${want.stage}"].remains_when_mined end) local child = ok and rem and rem[1] and rem[1].name ` +
          `extra.stage = child extra.stage_on_map = child and s.count_entities_filtered{name = child, position = c, radius = 256} ` +
          `extra.ruin_on_map = s.count_entities_filtered{name = "${want.stage}", position = c, radius = 256} extra.stage_present = child and R.present(ctx, child) `
        : "") +
      // The same questions plus intermediates, asked forwards and backwards on two new contexts: the
      // answers mustn't depend on the order (a false from a cycle or the depth cut isn't remembered).
      `local more = {} for _, i in ipairs(items) do more[#more + 1] = i end ` +
      `for _, i in ipairs({"iron-gear-wheel", "stone-furnace", "burner-mining-drill", "electronic-circuit", "wood", "spoilage", "nutrients", "iron-ore", "copper-ore"}) do more[#more + 1] = i end ` +
      // shallow: an earlier question may let a later one through (a true is kept) but never make it false, so
      // each answer is at least the answer to that question alone on a new context.
      `extra.order = {} local function both_ways(list, tag, shallow) local fw, bw = R.context(f, s, c, {fluids = true}), R.context(f, s, c, {fluids = true}) local a, b = {}, {} ` +
      `for _, i in ipairs(list) do a[i] = R.makeable(fw, i) end for k = #list, 1, -1 do b[list[k]] = R.makeable(bw, list[k]) end ` +
      `for _, i in ipairs(list) do local alone = shallow and R.makeable(R.context(f, s, c, {fluids = true}), i) ` +
      `if (shallow and alone and not (a[i] and b[i])) or (not shallow and a[i] ~= b[i]) then extra.order[#extra.order + 1] = tag .. i .. ": " .. tostring(a[i]) .. " forwards, " .. tostring(b[i]) .. " backwards, " .. tostring(alone) .. " alone" end end end ` +
      `both_ways(more, "") extra.asked = #more ` +
      // (With a shallow depth limit, a deep question first cuts the ones under it: those falses mustn't stick.)
      `local depth = R.MAX_DEPTH R.MAX_DEPTH = 2 local ok, err = pcall(both_ways, {"burner-mining-drill", "stone-furnace", "iron-gear-wheel", "iron-plate", "copper-plate", "iron-ore", "stone"}, "depth 2: ", true) ` +
      `R.MAX_DEPTH = depth if not ok then extra.order[#extra.order + 1] = tostring(err) end ` +
      `rcon.print(helpers.table_to_json({res = res, extra = extra})) rcon.print({"", "cold ", p1}) rcon.print({"", "warm ", p2})`,
  )).split("\n");
  const got = JSON.parse(out[0]!) as { res: Record<string, boolean>; extra: Record<string, any> };
  const timing = out.slice(1).map((l) => l.replace("Duration: ", "")).join(", ");
  try {
    assert.deepEqual(Object.values(got.extra.order ?? {}), [], `${name}: the same answers whatever order they're asked in (at depth 2: never false where the question alone is true)`);
    for (const i of want.yes) assert.equal(got.res[i], true, `${name}: ${i} makeable`);
    for (const i of want.no ?? []) assert.equal(got.res[i], false, `${name}: ${i} not makeable at the start`);
    for (const [r, on] of Object.entries(got.extra.locked ?? {})) assert.equal(on, false, `${name}: ${r} still locked at the start (why the "no" items are no)`);
    if (want.water) assert.equal(got.extra.water, got.extra.pump, `${name}: water makeable exactly when the offshore pump's recipe is enabled (${got.extra.pump})`);
    if (want.stage) {
      assert.ok(got.extra.stage && got.extra.ruin_on_map > 0, `${want.stage} near spawn breaks down into something`);
      assert.equal(got.extra.stage_present, true, `${got.extra.stage} (${got.extra.stage_on_map} on the map) counts as present through ${want.stage}`);
    }
  } catch (error) {
    console.error(`${name}: makeable:`, JSON.stringify(got));
    throw error;
  }
  const shown = Object.entries(got.res).map(([i, ok]) => `${i} ${ok ? "yes" : "no"}`).join(", ");
  return `makeable: ${shown} (${got.extra.asked} asked both ways, same answers)${got.extra.water !== undefined ? `, water ${got.extra.water ? "yes" : "no"}` : ""}` +
    `${got.extra.stage ? `; ${got.extra.stage} present via ${want.stage} (${got.extra.stage_on_map} itself on the map)` : ""}; time ${timing}`;
}

// Uranium ore needs sulfuric acid to mine: with a patch at spawn and the electric drill and circuits unlocked (makeable by
// hand), it's still not makeable while the acid isn't, with fluids counted or not.
async function checkUranium(world: Awaited<ReturnType<typeof startPlanet>>) {
  const out = await world.lua(
    `__ai-engineer__ local R for k, v in pairs(package.loaded) do if k:find("scripts.reach") then R = v end end ` +
      `local f, s = game.forces.player, game.surfaces["${world.surface}"] local c = f.get_spawn_position(s) ` +
      `for x = 0, 3 do for y = 0, 3 do s.create_entity{name = "uranium-ore", position = {c.x + 20 + x, c.y + 20 + y}, amount = 1000} end end ` +
      `for _, n in ipairs({"electric-mining-drill", "electronic-circuit", "copper-cable"}) do f.recipes[n].enabled = true end ` +
      `local fl, it = R.context(f, s, c, {fluids = true}), R.context(f, s, c) ` +
      `rcon.print(helpers.table_to_json({present = R.present(fl, "uranium-ore"), drill = R.makeable(fl, "electric-mining-drill"), ` +
      `acid = R.fluid_makeable(fl, "sulfuric-acid"), with_fluids = R.makeable(fl, "uranium-ore"), items_only = R.makeable(it, "uranium-ore")}))`,
  );
  const u = JSON.parse(out);
  assert.deepEqual(u, { present: true, drill: true, acid: false, with_fluids: false, items_only: false },
    `uranium ore present and an electric drill makeable, but no sulfuric acid: not makeable (got ${out})`);
  return "uranium ore: present, electric drill makeable, no sulfuric acid -> not makeable";
}

// The world op (mod/scripts/world.lua) against the facts read above: tile fluids, nature, spoils, fuels, imports,
// research by doing; brief and status within their budgets and the same when asked twice; the brief (static, map
// generation only) the same after mining near home and with home moved. Prints both, and the profile's time.
const BRIEF_MAX = 900;
const STATUS_MAX = 600;
// The brief's first sentence: how the planet's start works (world.lua source_summary, from prototype evidence,
// not the planet's name), and the plants static facts tie to the surface (planted).
const SUMMARY: Record<PlanetName, string> = {
  nauvis: "Standard start: mine iron-ore, copper-ore, coal and stone from patches.",
  gleba: "Grow and harvest fruit from seed; gather starting ore from stromatolites and stone from patches.",
  "gleba-reborn": "Grow and harvest fruit from seed; gather starting ore from stromatolites and stone from patches.",
  lignumis: "Harvest wood and grow more trees from seed; peat and stone also come from patches.",
  obsidiax: "No resource patches: harvest mature rock plants for materials and grow more from seeds.",
  fulgora: "Gather scrap from patches and salvage ruins; recycling turns scrap into other materials.",
  "fulgora-ext": "Gather scrap from patches and salvage ruins; recycling turns scrap into other materials.",
};
// (Fulgora's seeds exist but grow nowhere there: an unassociated seed makes no planting world.)
const PLANTED: Record<PlanetName, string[]> = {
  nauvis: [],
  gleba: ["jellystem", "yumako-tree"],
  "gleba-reborn": ["jellystem", "yumako-tree"],
  lignumis: ["tree-plant"],
  obsidiax: ["copper-rock-tree", "iron-rock-tree", "wood-rock-tree"],
  fulgora: [],
  "fulgora-ext": [],
};
// (An empty Lua list comes back as {}.)
const arr = <T,>(x: unknown) => (Array.isArray(x) ? x : []) as T[];
type Fluids = { fluid: string; tiles: Record<string, number>; n: number }[];
async function checkWorld(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>, f: Facts) {
  const a = await world.game.world();
  const b = await world.game.world();
  const p = a.world;
  const c = p.center as { x: number; y: number };
  const time = await world.lua(
    `__ai-engineer__ local W for k, v in pairs(package.loaded) do if k:find("scripts.world") then W = v end end ` +
      `local f, s = game.forces.player, game.surfaces["${world.surface}"] local c = {x = ${c.x}, y = ${c.y}} ` +
      `local pr = helpers.create_profiler() local q = W.profile(f, s, c) W.brief(q) W.status(q) pr.stop() rcon.print({"", pr})`,
  );
  const st = p.static, dy = p.dynamic;
  assert.deepEqual(st.unavailable_tools ?? [], st.patches ? [] : ["mine_patch"], "static: mine_patch is unavailable exactly where no drillable patch is placed");
  // The static tiles' fluids, from the prototypes.
  const staticTiles = arr<{ fluid: string; tiles: string[] }>(st.fluids).flatMap((x) => arr<string>(x.tiles).map((t) => [t, x.fluid]));
  const tileFluid = JSON.parse(await world.lua(
    `local o = {} for _, t in ipairs(helpers.json_to_table('${JSON.stringify(staticTiles.map(([t]) => t))}') or {}) do local p = prototypes.tile[t] o[t] = p and p.fluid and p.fluid.name or "none" end rcon.print(helpers.table_to_json(o))`,
  ) || "{}") as Record<string, string>;
  // Mine (remove) one nature entity near home, then ask again, and with home 200 tiles away.
  const mined = await world.lua(
    `local s = game.surfaces["${world.surface}"] local e = s.find_entities_filtered{position = {${c.x}, ${c.y}}, radius = 256, type = {"tree", "simple-entity", "plant", "fish"}, limit = 1}[1] ` +
      `if e then local n = e.name e.destroy() rcon.print(n) else rcon.print("none") end`,
  );
  const afterMining = await world.game.world();
  const moved = await world.game.world({ surface: world.surface, position: { x: c.x + 200, y: c.y + 200 } });
  try {
    assert.ok(a.brief!.startsWith(SUMMARY[name]), `the brief starts with "${SUMMARY[name]}" (got "${a.brief}")`);
    assert.ok(!/\bNo [\w-]+(, [\w-]+)* on this planet\b|placed by script/.test(a.brief!), `no blanket absence or scripted line (${a.brief})`);
    const planted = arr<{ name: string }>(st.planted).map((x) => x.name);
    if (PLANTED[name].length) assert.ok(has(planted, ...PLANTED[name]), `planted: ${PLANTED[name]} (got ${planted})`);
    else assert.deepEqual(planted, [], `nothing planted here: seeds that grow elsewhere don't count (got ${planted})`);
    assert.equal(a.brief, b.brief, "the same brief when asked twice");
    assert.equal(a.status, b.status, "the same status when asked twice");
    assert.equal(afterMining.brief, a.brief, `the same brief after mining ${mined} near home`);
    assert.equal(moved.brief, a.brief, "the same brief with home moved");
    assert.ok(a.brief && a.brief.length <= BRIEF_MAX, `brief within ${BRIEF_MAX} (${a.brief?.length})`);
    assert.ok(a.status && a.status.length <= STATUS_MAX, `status within ${STATUS_MAX} (${a.status?.length})`);
    assert.equal(p.planet, PLANETS[name].planet, "the engineer's planet");
    for (const [t, fl] of staticTiles) assert.equal(tileFluid[t!], fl, `static: ${t} gives ${fl}`);
    // Near home: each tile's fluid as the game has it; the facts (a wider square) count at least as many.
    for (const fl of arr<Fluids[number]>(dy.fluids))
      for (const [t, n] of Object.entries(fl.tiles)) {
        assert.equal(f.tiles[t]?.fluid, fl.fluid, `${t} gives ${fl.fluid}`);
        assert.ok(n > 0 && n <= f.tiles[t]!.n, `${t}: ${n} tiles (facts ${f.tiles[t]!.n})`);
      }
    const staticFluids = new Set(arr<{ fluid: string }>(st.fluids).map((x) => x.fluid));
    const nearFluids = new Set(arr<{ fluid: string }>(dy.fluids).map((x) => x.fluid));
    const tilesOf = (fluid: string) => arr<Fluids[number]>(dy.fluids).find((x) => x.fluid === fluid)?.tiles ?? {};
    // Nature near home: each kind is near spawn in the facts and gives what the game says; the static kinds too, where present.
    for (const k of arr<{ name: string; n: number; gives: string[] }>(dy.nature)) {
      assert.ok(f.nature[k.name], `${k.name} near spawn`);
      assert.ok(has(f.nature[k.name]!.products, ...k.gives), `${k.name} gives ${k.gives} (facts ${f.nature[k.name]!.products})`);
    }
    for (const k of arr<{ name: string; gives: string[] }>(st.nature))
      if (f.nature[k.name]) assert.ok(has(f.nature[k.name]!.products, ...k.gives), `static: ${k.name} gives ${k.gives}`);
    assert.ok(arr(dy.nature).length <= 8, "nature: 8 kinds at most");
    const spoil = (item: string) => arr<{ item: string; to: string; ticks: number }>(st.spoils).find((x) => x.item === item);
    const fuels = arr<{ name: string; mj: number; categories: string[] }>(dy.fuels);
    const wood = fuels.find((x) => x.name === "wood");
    // (Lignumis gives wood its own fuel category, "wood".)
    if (wood) assert.ok(wood.mj === 2 && wood.categories.length > 0, `wood: 2 MJ, with its fuel categories (${JSON.stringify(wood)})`);
    const sorted = [...fuels].sort((x, y) => y.mj - x.mj || (x.name < y.name ? -1 : 1));
    assert.deepEqual(fuels.map((x) => x.name), sorted.map((x) => x.name), "fuels by MJ, then name");
    const imports = arr<{ item: string; from: string[] }>(dy.imports);
    const imported = (item: string) => imports.some((x) => x.item === item);
    const research = arr<string>(dy.research_by_doing);
    assert.ok(imports.length <= 5 && arr(dy.makeable.materials).length <= 12 && research.length <= 5, "imports 5, materials 12, research 5 at most");
    if (imports.length) assert.ok(a.status!.startsWith("Imports: "), "imports first in the status");
    switch (name) {
      case "nauvis":
        assert.ok(staticFluids.has("water") && nearFluids.has("water"), "water");
        assert.ok(a.brief!.length <= 160, `a short brief on Nauvis (${a.brief!.length})`);
        assert.ok(wood, "wood among the fuels");
        assert.deepEqual(imports, [], "nothing to import on Nauvis");
        break;
      case "gleba":
        assert.deepEqual([spoil("iron-bacteria")?.to, spoil("iron-bacteria")?.ticks], ["iron-ore", 3600], "iron bacteria -> iron ore in 1 min");
        assert.ok(!research.some((r) => /crude-oil/.test(r)), `no crude-oil research on Gleba (${research})`);
        assert.ok(!imported("iron-plate"), "Gleba doesn't import iron plates");
        break;
      case "gleba-reborn": {
        assert.equal(spoil("iron-bacteria")?.to, "spoilage", "iron bacteria -> spoilage");
        const ore = arr<{ to: string }>(st.spoils).filter((x) => /-ore$/.test(x.to));
        assert.deepEqual(ore, [], "nothing spoils into ore");
        break;
      }
      case "lignumis":
        assert.ok(!arr(dy.makeable.assemblers).includes("burner-lamp"), "a burner lamp isn't an assembler");
        assert.ok(wood, "wood among the fuels");
        if (imported("iron-plate")) {
          assert.ok(imports.some((x) => x.item === "iron-plate" && arr(x.from).includes("nauvis")), `iron-plate from nauvis (${JSON.stringify(imports)})`);
          assert.match(a.status!, /iron-plate: not here \(on [^)]*nauvis[^)]*\): ask your owner to bring some/);
        } else {
          // (Not forced: the horizon decides. Say why, for the owner.)
          console.log(`  NOTE: Lignumis imports no iron-plate. Packs needed: ${JSON.stringify(dy.science_packs_needed)}; ` +
            `makeable: ${JSON.stringify(dy.makeable)}; imports: ${JSON.stringify(imports)}; research: ${JSON.stringify(research)}`);
        }
        break;
      case "obsidiax":
        assert.ok(staticFluids.has("lava") && nearFluids.has("lava"), "lava");
        assert.ok(!research.some((r) => /plate/.test(r) && !/needs import/.test(r)), `no plate triggers unless needing an import (${research})`);
        assert.ok(!imported("iron-plate"), "Obsidiax doesn't import iron plates");
        break;
      case "fulgora":
        assert.ok(staticFluids.has("heavy-oil") && !staticFluids.has("water") && nearFluids.has("heavy-oil"), "heavy oil, no water");
        assert.ok(!imported("wood"), "Fulgora doesn't import wood");
        break;
      case "fulgora-ext": {
        assert.ok(tilesOf("fulgora-sludge")["oil-ocean-deep"], "sludge on oil-ocean-deep");
        assert.ok(tilesOf("fulgora-chemical-muck")["oil-ocean-shallow"], "muck on oil-ocean-shallow");
        const oily = Object.keys(tilesOf("heavy-oil"));
        assert.ok(oily.length > 0 && oily.every((t) => /-2$/.test(t)), `heavy oil only on -2 tiles (${oily})`);
        assert.ok(!imported("wood"), "Fulgora doesn't import wood");
        break;
      }
    }
    if (name !== "fulgora" && name !== "fulgora-ext") assert.ok(fuels.length > 0, "fuels found");
  } catch (error) {
    console.error(`${name}: world op:`, JSON.stringify(a, null, 1));
    console.error(`${name}: after mining ${mined}:`, afterMining.brief, "\nhome moved:", moved.brief);
    throw error;
  }
  console.log(`  brief (${a.brief!.length}): ${a.brief}`);
  console.log(`  status (${a.status!.length}): ${a.status}`);
  return { brief: a.brief!, text: `world op: ${time.replace("Duration: ", "")}; brief unchanged after mining ${mined} and with home moved` };
}

// A goal whose only buildable machine is a burner nothing here fuels is blocked naming it and asking the owner
// for a fuel (Fulgora at the start: the stone furnace, no chemical fuel); with solid fuel from the ruins (Fulgora
// Extended) it isn't.
async function checkNoFuel(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const r = (await world.game.tool("goal", { item: "stone-brick", per_minute: 10 })) as any;
  const goal = r.ok ? r.result : r;
  const text = JSON.stringify(goal);
  if (name === "fulgora") {
    // (Fuel another planet has is asked of the owner.)
    assert.ok(goal.status === "BLOCKED" && /NEEDS_IMPORT/.test(goal.reason) && /stone-furnace needs chemical fuel; none obtainable here yet/.test(text) &&
      goal.ask_owner?.item, `a stone-brick goal on Fulgora is blocked for fuel, asking for some (${text})`);
  } else {
    assert.ok(!/NO_FUEL/.test(text), `a stone-brick goal on Fulgora Extended isn't blocked for fuel (${text})`);
  }
  if (goal.id) await world.game.tool("goal", { action: "cancel", id: goal.id });
  return `stone-brick goal: ${goal.status}${goal.reason ? ` (${goal.reason})` : ""}`;
}

// D2: what can't be had on the planet is asked of the owner (NEEDS_IMPORT, ask_owner). A gear goal (a goal's
// own item is never the import): on Lignumis, no iron, it asks for iron plates from Nauvis; every other case
// gives iron some way (ore, stromatolites, bacteria, rock plants, scrap), so it never asks for plates.
// Oil products where there is no crude oil (docs/plans/fluids-complex.md commit 7): a plastic goal on Gleba is blocked by what its own route lacks (the biochamber's
// fuel: a fluid is never imported, and never a Nauvis oil fallback), never planned from crude oil mined or asked of the owner. On Fulgora
// (heavy oil shores, no crude) it is planned from what the planet gives or blocked naming what it lacks, again with no crude oil in it.
async function checkOil(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const r = (await world.game.tool("goal", { item: "plastic-bar", per_second: 0.2 })) as any;
  const goal = r.ok ? r.result : r;
  const text = JSON.stringify(goal);
  const trace = String(((await world.lua(`__ai-engineer__ local g for _, x in ipairs(storage.goals[0] and storage.goals[0].list or {}) do if x.item == "plastic-bar" then g = x end end rcon.print(g and serpent.line(g.trace, {comment = false}):sub(1, 3000) or "none")`)) as string));
  assert.ok(!/crude-oil: [\d.]+\/s mined from crude-oil/.test(trace) && !/NEEDS_IMPORT: needs (crude-oil|petroleum-gas)/.test(text), `no crude oil mined or imported for plastic on ${name} (${trace.slice(0, 300)})`);
  if (name === "gleba" || name === "gleba-reborn") {
    // (Gleba makes plastic its own way, through the biochamber: blocked there by what it names, never by crude oil from elsewhere.)
    // Wild plants are a finite patch: ACTIVE only when the plants standing near home cover 30 game minutes of what the plan harvests of them (counted
    // here from the world, not the mod's own count); else BLOCKED, the plants' shortfall named (NO_SOURCE: only N ... near home, ... needs M for 30 min).
    if (goal.status === "BLOCKED") {
      assert.ok(/NO_FUEL|UNKNOWN_CAPABILITY|NO_WELL|NO_SOURCE/.test(goal.reason), `plastic on Gleba is blocked by something it names (${text}) TRACE ${trace}`);
      if (/NO_SOURCE: only/.test(goal.reason)) assert.match(goal.reason, /NO_SOURCE: only \d+ \S+ near home, [\d.]+\/s of \S+ needs \d+ for 30 min: .*(agricultur|farm)/, goal.reason);
    } else {
      const wild = [...trace.matchAll(/"(\S+): ([\d.]+)\/s harvested from existing (\S+) near home/g)];
      assert.ok(goal.status === "ACTIVE" && wild.length > 0, `plastic on Gleba is blocked, or active on named wild plants (${text}) TRACE ${trace}`);
      for (const [, item, rate, plant] of wild) {
        const counted = JSON.parse(await world.lua(
          `local s=game.surfaces[${JSON.stringify(world.surface)}] local e=s.find_entities_filtered{type="character"}[1] local c=e and e.position or {x=0,y=0} ` +
            `local n=s.count_entities_filtered{name=${JSON.stringify(plant)},position=c,radius=256} local y=0 for _,p in pairs(prototypes.entity[${JSON.stringify(plant)}].mineable_properties.products or {}) do ` +
            `if p.name==${JSON.stringify(item)} then y=y+(p.amount or ((p.amount_min or 1)+(p.amount_max or 1))/2)*(p.probability or 1) end end rcon.print(helpers.table_to_json({n=n,y=y}))`)) as any;
        assert.ok(counted.n * counted.y >= Number(rate) * 1800, `${plant}: ${counted.n} plants x ${counted.y} ${item} cover 30 min of ${rate}/s (${trace})`);
      }
    }
  }
  if (goal.id) await world.game.tool("goal", { action: "cancel", id: goal.id });
  return `plastic goal on ${name}: ${goal.status}${goal.reason ? ` (${String(goal.reason).slice(0, 220)})` : ""}`;
}

async function checkImports(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const item = "iron-gear-wheel";
  const started = performance.now();
  const r = (await world.game.tool("goal", { item, per_minute: 10 })) as any;
  const ms = performance.now() - started;
  const goal = r.ok ? r.result : r;
  const text = JSON.stringify(goal);
  if (name === "lignumis") {
    assert.ok(goal.status === "BLOCKED" && /NEEDS_IMPORT: needs iron-plate, which can't be made on lignumis: ask your owner to bring \d+ \(found on [^)]*nauvis[^)]*\), then ask me again/.test(goal.reason),
      `a gear goal on Lignumis asks for iron plates (${text})`);
    assert.equal(goal.ask_owner?.item, "iron-plate", `ask_owner names the plates (${text})`);
    assert.ok(goal.ask_owner.count >= 1 && list(goal.ask_owner.planets).includes("nauvis"), `ask_owner has a count and nauvis (${text})`);
  } else {
    assert.ok(!/NEEDS_IMPORT: needs iron-plate/.test(text) && goal.ask_owner?.item !== "iron-plate",
      `a gear goal on ${name} doesn't ask for iron plates (${text})`);
  }
  if (goal.id) await world.game.tool("goal", { action: "cancel", id: goal.id });
  return `${item} goal (add took ${ms.toFixed(0)} ms): ${goal.status}${goal.reason ? ` (${goal.reason})` : ""}`;
}
const list = (x: unknown) => (Array.isArray(x) ? x : []);

// mine_patch's early blockers on Lignumis, each naming the by-hand drill and chest (which checkPeatChest then places): mixed peat is
// UNSUPPORTED at once; stone with no belt to be had is RATE_LIMIT saying a lower rate won't help. Belt recipes and the drill are put back.
async function checkOutpostBlockers(world: Awaited<ReturnType<typeof startPlanet>>) {
  const { lua, game, surface } = world;
  const S = JSON.stringify(surface);
  // (The call to make and its two limits, not the sentence around them.)
  const byHand = (reason: string) => {
    for (const part of [/place \(item [^,]+,.*output = "chest"\)/, /not an outpost/, /no rate/]) assert.match(reason, part);
  };
  const mine = async (resource: string) => {
    const r = (await game.tool("mine_patch", { resource, drills: 1 })) as any;
    assert.ok(r.ok && r.result.id, `mine_patch ${resource} (${JSON.stringify(r)})`);
    return r.result;
  };
  const peat = await mine("peat");
  assert.equal(peat.status, "BLOCKED", `mixed peat is blocked at once (${JSON.stringify(peat)})`);
  assert.match(peat.reason, /^UNSUPPORTED: .*more than one product \([^)]*peat[^)]*\)/);
  byHand(peat.reason);
  await game.tool("goal", { action: "cancel", id: peat.id });

  const belts = (await lua(`local e=game.surfaces[${S}].find_entities_filtered{type="character"}[1] e.insert{name="burner-mining-drill",count=1} local off={} ` +
    `for _,p in pairs(prototypes.get_entity_filtered{{filter="type",type="transport-belt"}}) do local i=p.items_to_place_this and p.items_to_place_this[1] ` +
    `local r=i and e.force.recipes[i.name] if r and r.enabled then r.enabled=false off[#off+1]=r.name end end rcon.print(table.concat(off,","))`)).trim();
  let stoneId: string | undefined;
  try {
    const stone = await mine("stone");
    stoneId = stone.id;
    let got: any = stone;
    await lua("game.speed = 20");
    for (let i = 0; i < 90 && got.status === "ACTIVE"; i++) {
      await Bun.sleep(1000);
      await game.poll(0, {});
      got = ((await game.tool("goal", { action: "status", id: stone.id })) as any).result;
    }
    assert.equal(got.status, "BLOCKED", `no belt blocks the outpost (${JSON.stringify(got)})`);
    assert.match(got.reason, /^RATE_LIMIT: .*no belt.*lower rate won't help/);
    assert.doesNotMatch(got.reason, /ask for (less|at most)/);
    byHand(got.reason);
  } finally {
    // (Cancelled before the belts come back, so a goal still ACTIVE after a failure can't go on to build.)
    if (stoneId) await game.tool("goal", { action: "cancel", id: stoneId }).catch(() => {});
    await lua(`game.speed = 1 local e=game.surfaces[${S}].find_entities_filtered{type="character"}[1] e.remove_item{name="burner-mining-drill",count=1} ` +
      `for n in string.gmatch(${JSON.stringify(belts)},"[^,]+") do e.force.recipes[n].enabled=true end rcon.print(1)`);
  }
  return "outpost blockers: mixed peat UNSUPPORTED, no belt RATE_LIMIT, both naming drill + chest by hand";
}

// One rich patch and two Lignumis big-rocks, all within the first search radius. The patch has the shortest
// trip for one stone; for ten it needs ten mining actions from the same spot, versus one on the nearer rock.
// Asking by entity name ignores the patch and chooses the shorter of the two rock trips.
async function checkStoneEffort(world: Awaited<ReturnType<typeof startPlanet>>) {
  const out = await world.lua(
    `__ai-engineer__ local J, S for k, v in pairs(package.loaded) do if k:match("scripts[./]jobs$") or k:match("scripts[./]jobs%.lua$") then J = v ` +
      `elseif k:match("scripts[./]sources$") or k:match("scripts[./]sources%.lua$") then S = v end end ` +
      `local names = J.resolve("stone") local rock = "big-rock" ` +
      `local s = game.create_surface("aie_test_effort") s.request_to_generate_chunks({0, 0}, 1) s.force_generate_chunk_requests() ` +
      `for _, x in pairs(s.find_entities_filtered{}) do x.destroy() end ` +
      `local ok, res = pcall(function() local patch = assert(s.create_entity{name = "stone", position = {6.5, 0.5}, amount = 100}) ` +
      `local near = assert(s.create_entity{name = rock, position = {-10, 0}}) local far = assert(s.create_entity{name = rock, position = {0, 15}}) ` +
      `local o = {x = 0, y = 0} local function pick(list, count) local got = J.nearest(s, list, o, nil, nil, nil, o, count and {item = "stone", count = count}) ` +
      `return got == patch and "patch" or got == near and "near rock" or got == far and "far rock" or "none" end ` +
      `local function cost(e, n) local p = e.position return S.effort(e, "stone", n, 2 * math.sqrt(p.x^2 + p.y^2)) end ` +
      `local own, item = J.resolve(rock) return {rock = rock, yield = S.yield(rock, "stone"), one = pick(names, 1), ten = pick(names, 10), ` +
      `oneMargin = cost(near, 1) / cost(patch, 1), tenMargin = cost(patch, 10) / cost(near, 10), ` +
      `own = item == nil and #own == 1 and own[1] == rock, named = pick(own)} end) ` +
      `game.delete_surface(s) rcon.print(ok and helpers.table_to_json(res) or tostring(res))`);
  assert.ok(out.startsWith("{"), `the stone choice was made (${out})`);
  const got = JSON.parse(out);
  assert.ok(got.yield >= 10, `a rock giving 10 stone or more (${out})`);
  assert.ok(got.oneMargin > 1.2 && got.tenMargin > 1.2, `runtime walking and mining costs clearly favor the expected sources (${out})`);
  assert.deepEqual([got.one, got.ten, got.own, got.named], ["patch", "near rock", true, "near rock"], `stone sources by effort (${out})`);
  return `stone by effort: 1 from the patch, 10 from a ${got.rock}; asked for by name, the nearer ${got.rock}`;
}

// A stone-brick goal on Lignumis is planned with this world's burner parts: no electric network, no trip to
// Nauvis. (Running it: test:planet-goals.)
// A burner drill and a chest on Lignumis's peat (the owner's live report: the model put the chest up and to the side of the drill, where it
// collected nothing, then fed and mined by hand). Placed near the drill, a chest snaps onto the drill's drop position; a drill placed with
// output = "chest" brings its chest to that tile; the result says where the chest is; fueled, the drill fills the chest with peat.
async function checkPeatChest(world: Awaited<ReturnType<typeof startPlanet>>) {
  const { lua, game, surface } = world;
  const S = JSON.stringify(surface);
  const say = (r: any) => JSON.stringify(r);
  await lua(`local e=game.surfaces[${S}].find_entities_filtered{type="character"}[1] e.insert{name="burner-mining-drill",count=2} e.insert{name="wooden-chest",count=3} ` +
    `e.insert{name="wood",count=20} e.insert{name="peat",count=20} rcon.print("given")`);
  const found = (await lua(
    `local s=game.surfaces[${S}] local e=s.find_entities_filtered{type="character"}[1] local best,bd for _,r in pairs(s.find_entities_filtered{type="resource",position=e.position,radius=200}) do ` +
      `for _,p in pairs(r.prototype.mineable_properties.products or {}) do if p.name=="peat" then local d=(r.position.x-e.position.x)^2+(r.position.y-e.position.y)^2 if not bd or d<bd then best,bd=r,d end end end end ` +
      `rcon.print(best and (best.position.x..","..best.position.y) or "none")`)).trim();
  assert.notEqual(found, "none", "peat near the engineer");
  const [px, py] = found.split(",").map(Number) as [number, number];
  const drillAt = async (x: number, y: number, args: Record<string, unknown> = {}) => {
    for (let tries = 0; tries < 4; tries++) {
      const r = (await game.tool("place", { item: "burner-mining-drill", x, y, ...args })) as any;
      if (r.ok) return { x, y };
      const m = /Nearest spot fully on [\w-]+: \{\s*x = ([-\d.]+),\s*y = ([-\d.]+)/.exec(String(r.error));
      assert.ok(m, `a drill on the peat or where to put it (${say(r)})`);
      x = Number(m![1]); y = Number(m![2]);
    }
    throw new Error("no spot fully on peat for a drill");
  };
  const waitFor = async (what: string, code: string, secs = 150) => {
    await lua("game.speed = 20");
    let out = "";
    for (let i = 0; i < secs && !out; i++) { await Bun.sleep(1000); out = (await lua(code)).trim(); if (out === "no") out = ""; }
    await lua("game.speed = 1");
    assert.ok(out, `${what} came up in time`);
    return out;
  };
  const drillCode = (x: number, y: number) => `local d=game.surfaces[${S}].find_entities_filtered{name="burner-mining-drill",position={${x},${y}},radius=1.6}[1] ` +
    `rcon.print(d and (d.position.x..","..d.position.y..","..d.drop_position.x..","..d.drop_position.y..","..tostring(d.drop_target and d.drop_target.name)) or "no")`;

  // 1. a drill, then a chest asked for up and to the side of it: snapped onto the drop position.
  const first = await drillAt(px, py);
  const got = (await waitFor("the drill", drillCode(first.x, first.y))).split(",");
  const [dx, dy, ox, oy] = got.map(Number) as [number, number, number, number];
  const tile = { x: Math.floor(ox) + 0.5, y: Math.floor(oy) + 0.5 };
  const chestWanted = { x: dx + 2.5, y: dy - 2.5 };
  const placed = (await game.tool("place", { item: "wooden-chest", x: chestWanted.x, y: chestWanted.y })) as any;
  assert.ok(placed.ok, `the chest place started (${say(placed)})`);
  const chestAt = await waitFor("the chest", `local c=game.surfaces[${S}].find_entities_filtered{name="wooden-chest",position={${tile.x},${tile.y}},radius=0.4}[1] ` +
    `local d=game.surfaces[${S}].find_entities_filtered{name="burner-mining-drill",position={${dx},${dy}},radius=1.6}[1] ` +
    `rcon.print(c and (c.position.x..","..c.position.y..",fed="..tostring(math.floor(d.drop_position.x)+0.5==c.position.x and math.floor(d.drop_position.y)+0.5==c.position.y)..",target="..tostring(d.drop_target and d.drop_target.name)..",drop="..d.drop_position.x..","..d.drop_position.y) or "no")`);
  assert.match(chestAt, /fed=true,/, `the chest asked for beside the drill stands at its drop position and receives its output (${chestAt}, tile ${say(tile)})`);
  const stray = Number(await lua(`rcon.print(#game.surfaces[${S}].find_entities_filtered{name="wooden-chest",position={${chestWanted.x},${chestWanted.y}},radius=0.4})`));
  assert.equal(stray, 0, "no chest stands where the model asked for it, off the output");
  // What observe says of the drill's outlet. (Whether it says "receiving" or "mining toward" isn't checked.)
  const outlet = async () => {
    const r = (await game.tool("observe", { radius: 64 })) as any;
    const d = r.result?.buildings?.find((b: any) => b.name === "burner-mining-drill" && Math.abs(b.position.x - dx) < 1 && Math.abs(b.position.y - dy) < 1);
    assert.ok(d, `observe lists the drill (${say(r)})`);
    assert.match(d.feeds, /^wooden-chest /, `the drill feeds its chest (${say(d)})`);
    return String(d.outlet);
  };
  assert.match(await outlet(), /^wooden-chest.*not mining: unfueled/, "installed but unfueled");
  // 2. fueled, the drill fills the chest with peat.
  const fueled = (await game.tool("insert", { x: dx, y: dy, item: "peat", count: 5 })) as any;
  assert.ok(fueled.ok, `fuel into the drill (${say(fueled)})`);
  const peat = await waitFor("peat in the chest", `local c=game.surfaces[${S}].find_entities_filtered{name="wooden-chest",position={${tile.x},${tile.y}},radius=0.4}[1] ` +
    `local n=c and c.get_item_count("peat") or 0 rcon.print(n>0 and n or "no")`);
  const running = await outlet();
  assert.match(running, /mining towards wooden-chest/, `fueled, mining into its chest (${running})`);
  // 3. place with output = "chest": the drill and its chest together, the chest at the drop position.
  const second = await drillAt(px + 6, py, { output: "chest" });
  const got2 = (await waitFor("the second drill and its chest", `local d=game.surfaces[${S}].find_entities_filtered{name="burner-mining-drill",position={${second.x},${second.y}},radius=1.6}[1] ` +
    `local c=d and game.surfaces[${S}].find_entities_filtered{name="wooden-chest",position=d.drop_position,radius=0.45}[1] rcon.print(c and "fed" or "no")`));
  assert.equal(got2, "fed", "the drill placed with output = chest drops into its own chest");
  return `chest asked for ${say(chestWanted)} stood at the drop position ${say(tile)}; ${peat} peat collected; a drill with output=chest is fed by its chest`;
}

// The same placements, safely (review of the chest-snap change): a chest is never snapped to a drill that isn't the engineer's own (another
// engineer's, a player's); a drill with output = "chest" whose output tile is blocked leaves neither the drill nor a chest and both items held; the
// snap compares real output tiles with the coordinates as asked, rotated drills included, and equal distances go to the lowest unit number.
async function checkPeatChestSafety(world: Awaited<ReturnType<typeof startPlanet>>) {
  const { lua, game, surface } = world;
  const S = JSON.stringify(surface);
  await lua(`local e=game.surfaces[${S}].find_entities_filtered{type="character"}[1] e.insert{name="burner-mining-drill",count=3} e.insert{name="wooden-chest",count=4} e.insert{name="peat",count=10} rcon.print("given")`);
  const wait = async (code: string, secs = 90) => {
    await lua("game.speed = 20");
    let out = "";
    for (let i = 0; i < secs && !out; i++) { await Bun.sleep(1000); out = (await lua(code)).trim(); if (out === "no") out = ""; }
    await lua("game.speed = 1");
    return out;
  };

  // 1. A foreign drill (made by script: nobody's engineer built it) with a free output: a chest asked for near it stands where it was asked.
  const foreign = JSON.parse((await lua(
    `local s=game.surfaces[${S}] local e=s.find_entities_filtered{type="character"}[1] local p=s.find_non_colliding_position("burner-mining-drill",{e.position.x+12,e.position.y+12},30,2) ` +
      `local d=s.create_entity{name="burner-mining-drill",position=p,direction=defines.direction.north,force="player"} ` +
      `rcon.print(helpers.table_to_json({x=d.position.x,y=d.position.y,ox=d.drop_position.x,oy=d.drop_position.y}))`)));
  const want = { x: Math.floor(foreign.ox + 2.4) + 0.5, y: Math.floor(foreign.oy - 0.7) + 0.5 };
  const r1 = (await game.tool("place", { item: "wooden-chest", x: want.x, y: want.y })) as any;
  assert.ok(r1.ok, `the chest place started (${JSON.stringify(r1)})`);
  const stood = await wait(`local c=game.surfaces[${S}].find_entities_filtered{name="wooden-chest",position={${want.x},${want.y}},radius=0.4}[1] rcon.print(c and "yes" or "no")`);
  assert.equal(stood, "yes", `the chest stands where it was asked, not on a foreign drill's output tile (${stood}; asked ${JSON.stringify(want)}, foreign drill ${JSON.stringify(foreign)}; place said ${JSON.stringify(r1)})`);
  const taken = Number(await lua(`rcon.print(#game.surfaces[${S}].find_entities_filtered{name="wooden-chest",position={${Math.floor(foreign.ox) + 0.5},${Math.floor(foreign.oy) + 0.5}},radius=0.4})`));
  assert.equal(taken, 0, "no chest went onto the foreign drill's output tile");

  // 2. output = "chest" with the output tile blocked: nothing is left standing, both items stay held.
  const spotText = (await lua(
    `local s=game.surfaces[${S}] local e=s.find_entities_filtered{type="character"}[1] local res={} for _,r in pairs(s.find_entities_filtered{type="resource",position=e.position,radius=120}) do ` +
      `for _,pr in pairs(r.prototype.mineable_properties.products or {}) do if pr.name=="peat" then res[math.floor(r.position.x)..","..math.floor(r.position.y)]=true end end end ` +
      `local best for k in pairs(res) do local tx,ty=k:match("(-?%d+),(-?%d+)") tx,ty=tonumber(tx),tonumber(ty) local x,y=tx+1,ty+1 ` +
      `local ok=res[(tx+1)..","..ty] and res[tx..","..(ty+1)] and res[(tx+1)..","..(ty+1)] ` +
      `if ok and #s.find_entities_filtered{position={x,y},radius=4,type={"mining-drill","container"}}==0 and s.can_place_entity{name="burner-mining-drill",position={x,y},force="player"} then ` +
      `local d=(x-e.position.x)^2+(y-e.position.y)^2 if not best or d<best.d then best={x=x,y=y,d=d} end end end ` +
      `rcon.print(best and helpers.table_to_json(best) or "none")`)).trim();
  assert.notEqual(spotText, "none", "a free spot fully on peat for the blocked-output case");
  const spot = JSON.parse(spotText);
  const probe = JSON.parse((await lua(
    `local s=game.surfaces[${S}] local d=s.create_entity{name="burner-mining-drill",position={${spot.x},${spot.y}},direction=defines.direction.north,force="player"} ` +
      `local t={x=math.floor(d.drop_position.x)+0.5,y=math.floor(d.drop_position.y)+0.5} d.destroy() ` +
      `s.create_entity{name="small-electric-pole",position=t,force="player"} rcon.print(helpers.table_to_json(t))`)));
  const count = async (item: string) => Number(await lua(`rcon.print(game.surfaces[${S}].find_entities_filtered{type="character"}[1].get_item_count(${JSON.stringify(item)}))`));
  const before = { drill: await count("burner-mining-drill"), chest: await count("wooden-chest") };
  const r2 = (await game.tool("place", { item: "burner-mining-drill", x: spot.x, y: spot.y, output: "chest" })) as any;
  assert.ok(r2.ok, `the drill with output chest started (${JSON.stringify(r2)})`);
  // (Long enough for the walk and the failing placement.)
  await lua("game.speed = 20"); await Bun.sleep(40000); await lua("game.speed = 1");
  const left = Number(await lua(`rcon.print(#game.surfaces[${S}].find_entities_filtered{name="burner-mining-drill",position={${spot.x},${spot.y}},radius=1.6})`));
  assert.equal(left, 0, "no drill is left standing when its chest could not be placed");
  assert.deepEqual({ drill: await count("burner-mining-drill"), chest: await count("wooden-chest") }, before, "both items are still held");
  const pole = Number(await lua(`rcon.print(#game.surfaces[${S}].find_entities_filtered{name="small-electric-pole",position={${probe.x},${probe.y}},radius=0.4})`));
  assert.equal(pole, 1, "what blocked the tile is untouched");

  // 3. The snap by real output tiles: drills of the engineer's own record, rotated, and equal distances (the module's own function with a stand-in record).
  const geometry = JSON.parse((await lua(
    `__ai-engineer__ local J for k, v in pairs(package.loaded) do if k:match("scripts[./]jobs$") or k:match("scripts[./]jobs%.lua$") then J = v end end ` +
      `local s=game.surfaces[${S}] local e=s.find_entities_filtered{type="character"}[1] local proto=prototypes.entity["wooden-chest"] local out={rot={},tie={}} ` +
      `local function tile(d) return {x=math.floor(d.drop_position.x)+0.5,y=math.floor(d.drop_position.y)+0.5} end ` +
      `local function free(dx) local p=s.find_non_colliding_position("burner-mining-drill",{e.position.x+30+dx,e.position.y-30},40,2) return p end ` +
      `for _,dir in ipairs({defines.direction.north,defines.direction.east,defines.direction.south,defines.direction.west}) do ` +
      `local d=s.create_entity{name="burner-mining-drill",position=free(0),direction=dir,force="player"} local rec={entity=e,built={[d.unit_number]=d}} ` +
      `local t=tile(d) local got,_,drill=J.container_at_drill(rec,proto,{x=t.x+0.3,y=t.y-0.2}) out.rot[#out.rot+1]={dir=dir,ok=got~=nil and got.x==t.x and got.y==t.y and drill==d} d.destroy() end ` +
      `for round=1,2 do local base=free(10*round) local a,b ` +
      `local function mk(x) return s.create_entity{name="burner-mining-drill",position={base.x+x,base.y},direction=defines.direction.north,force="player"} end ` +
      `if round==1 then a=mk(0) b=mk(3) else b=mk(3) a=mk(0) end ` +
      `local ta,tb=tile(a),tile(b) local mid={x=(ta.x+tb.x)/2,y=(ta.y+tb.y)/2} local rec={entity=e,built={[a.unit_number]=a,[b.unit_number]=b}} ` +
      `local got,_,drill=J.container_at_drill(rec,proto,mid) local low=a.unit_number<b.unit_number and a or b ` +
      `out.tie[#out.tie+1]={round=round,low=drill==low,tile=got~=nil} a.destroy() b.destroy() end ` +
      `rcon.print(helpers.table_to_json(out))`)));
  for (const r of geometry.rot) assert.ok(r.ok, `a drill facing ${r.dir}: a chest asked for near its real output tile snaps to it (${JSON.stringify(geometry)})`);
  for (const t of geometry.tie) assert.ok(t.low && t.tile, `equal distances go to the drill with the lowest unit number, whichever stands left or right (${JSON.stringify(geometry)})`);
  return "no snap to foreign drills; blocked output leaves nothing and both items held; rotated and equidistant drills snap by real tile";
}

// `supply [gps=...]` (the owner's live report: gathering peat for fuel ignored a chest of peat they pointed at). An automatic
// mine of a named item (here the AI's own mine job) takes exactly what it is short of from the marked plain chest; a guest is refused. The engineer
// starts with no peat source within 32 tiles, so it can't mine any before the command arrives.
async function checkSupplyChest(world: Awaited<ReturnType<typeof startPlanet>>) {
  const { lua, game, surface, server } = world;
  const raw = async (op: string, payload: Record<string, unknown>) =>
    JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op, app: "planet-lignumis", ...payload }))) as any;
  // (`window`: typed in the window showing engineer 0, so the guest needn't stand near it.)
  const say = async (as: number, text: string) => {
    const r = await raw("test_say", { as, text, window: 0 });
    assert.equal(r.ok, true, JSON.stringify(r));
    return r as { lines: string[]; error?: string };
  };
  for (const [index, name] of [[0, "Owner"], [5, "Guest"]] as const) assert.equal((await raw("test_player", { index, name })).ok, true);
  const ai = `__ai-engineer__ local J for k, v in pairs(package.loaded) do if k:match("scripts[./]jobs$") or k:match("scripts[./]jobs%.lua$") then J = v end end ` +
    `local rec = storage.engineers[0] local e = rec.entity local s = e.surface `;
  await game.tool("stop", {});
  const out = await lua(ai +
    `storage.grants = storage.grants or {} storage.grants[0] = {[5] = true} local names = J.resolve("peat") local home = e.position local from ` +
    `for r = 0, 192, 16 do for _, d in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}, {1, 1}, {-1, -1}, {1, -1}, {-1, 1}}) do ` +
    `local q = not from and s.find_non_colliding_position("character", {home.x + r * d[1], home.y + r * d[2]}, 4, 0.5) ` +
    `if q and s.count_entities_filtered{name = names, position = q, radius = 32} == 0 then from = q end end end ` +
    `if not from then rcon.print("no spot without peat") return end e.teleport(from) ` +
    `local p = s.find_non_colliding_position("wooden-chest", {from.x + 14, from.y}, 8, 1, true) ` +
    `local c = s.create_entity{name = "wooden-chest", position = p, force = e.force} c.insert{name = "peat", count = 50} c.insert{name = "wood", count = 7} ` +
    `J.start(rec, "mine", {name = "peat", count = 20}) ` + // (as the AI's own mine tool: no autopilot info)
    `rcon.print(helpers.table_to_json({x = c.position.x, y = c.position.y, held = rec.job.start_count, target = rec.job.start_count + rec.job.wanted, home = home}))`);
  assert.ok(out.startsWith("{"), `the supply fixture (${out})`);
  const at = JSON.parse(out) as { x: number; y: number; held: number; target: number; home: { x: number; y: number } };
  const chest = `local c = s.find_entities_filtered{name = "wooden-chest", position = {${at.x}, ${at.y}}, radius = 0.4}[1] `;
  const state = async () => JSON.parse(await lua(ai + chest +
    `rcon.print(helpers.table_to_json({peat = c.get_item_count("peat"), wood = c.get_item_count("wood"), held = e.get_item_count("peat"), ` +
    `mining = rec.job ~= nil and rec.job.kind == "mine", direct = rec.job ~= nil and rec.job.direct ~= nil}))`)) as
    { peat: number; wood: number; held: number; mining: boolean; direct: boolean };
  try {
    // (The made-up players stand on Nauvis, so the mark names the surface.)
    const command = `supply [gps=${at.x},${at.y},${surface}]`;
    const guest = await say(5, command);
    assert.match(guest.error ?? "", /owner-only-do/, `a guest is refused (${JSON.stringify(guest)})`);
    const untouched = await state();
    assert.deepEqual(untouched, { peat: 50, wood: 7, held: at.held, mining: true, direct: false }, "the guest changed nothing");
    const said = await say(0, command);
    assert.ok(!said.error && said.lines.some((l) => /^One pickup of peat/.test(l)), `the owner's pickup is accepted (${JSON.stringify(said)})`);
    let now = await state();
    await lua("game.speed = 10");
    for (let i = 0; i < 60 && now.mining; i++) {
      await Bun.sleep(250);
      now = await state();
    }
    assert.deepEqual(now, { peat: 50 - (at.target - at.held), wood: 7, held: at.target, mining: false, direct: false },
      `exactly the shortfall taken from the marked chest (${JSON.stringify({ at, now })})`);
  } finally {
    await lua("game.speed = 1");
    await game.tool("stop", {});
    await lua(ai + chest + `if c then c.destroy() end e.remove_item{name = "peat", count = ${at.target - at.held}} e.teleport({${at.home.x}, ${at.home.y}}) storage.grants[0] = nil storage.test_players = nil rcon.print(1)`);
  }
  return `supply: a guest refused; the owner's marked chest gave the ${at.target - at.held} peat the automatic mine was short of`;
}

async function checkBurnerPlan(world: Awaited<ReturnType<typeof startPlanet>>) {
  const r = (await world.game.tool("goal", { item: "stone-brick", per_minute: 10 })) as any;
  assert.ok(r.ok && r.result.id, `a stone-brick goal on Lignumis (${JSON.stringify(r)})`);
  const tasks: string[] = ((await world.game.tool("goal", { action: "status", id: r.result.id })) as any).result?.tasks ?? [];
  await world.game.tool("goal", { action: "cancel", id: r.result.id });
  assert.ok(!tasks.some((t) => /power: an electric network/.test(t)), `no electric network for burner cells (${tasks.join(" | ")})`);
  assert.ok(!tasks.some((t) => /research planet-discovery-nauvis/.test(t)), `no trip to Nauvis (${tasks.join(" | ")})`);
  // gold-plate (Lignumis's machines with fluid energy sources): plan.proto_boxes reads only 2.1's
  // LuaFluidBoxPrototype keys, so the goal is planned instead of raising; and it reads every such machine.
  const planned: string[] = [];
  for (const [item, per_minute] of [["gold-plate", 10], ["agricultural-tower", 1]] as const) {
    const g = (await world.game.tool("goal", { item, per_minute })) as any;
    const said = JSON.stringify(g);
    assert.ok(!/doesn't contain key|\.lua:\d+/.test(said), `a ${item} goal on Lignumis plans or says why not, no exception (${said})`);
    assert.ok(g.ok ? g.result?.id : g.error, `a ${item} goal on Lignumis (${said})`);
    if (g.ok) await world.game.tool("goal", { action: "cancel", id: g.result.id });
    planned.push(`${item}: ${g.ok ? g.result.status ?? "planned" : g.error}`);
  }
  const boxes = await world.lua(`__ai-engineer__ local P for k, v in pairs(package.loaded) do if k:match("scripts[./]plan$") or k:match("scripts[./]plan%.lua$") then P = v end end ` +
    `local n, bad = 0, {} for name, p in pairs(prototypes.entity) do if p.fluid_energy_source_prototype then n = n + 1 ` +
    `local ok, err = pcall(P.proto_boxes, p) if not ok then bad[#bad + 1] = name .. ": " .. tostring(err) end end end ` +
    `rcon.print(n .. " " .. table.concat(bad, " | "))`);
  assert.match(boxes, /^\d+$/, `proto_boxes reads every machine with a fluid energy source (${boxes})`);
  return `stone-brick goal planned without power or a trip to Nauvis: ${tasks.join(" | ")}; ${planned.join("; ")}; ` +
    `${boxes} fluid-energy machines read`;
}

// The mod alongside each case's mods: it answers hello and keeps its tool catalog. On Lignumis (a start that
// isn't Nauvis), the game's surfaces and planets, and Nauvis's own profile in that game: it still fits the vanilla
// build order, with iron near the start and a short brief; Lignumis doesn't fit it and says it has no iron.
async function checkModded(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const hello = await world.game.hello();
  assert.equal(hello.protocol, HARNESS_PROTOCOL, `${name}: the mod answers with its mods loaded`);
  assert.deepEqual(await world.game.tools(), TOOL_DEFS, `${name}: the tool catalog is unchanged by other mods`);
  if (name !== "lignumis") return `hello protocol ${hello.protocol}, tool catalog unchanged`;
  const surfaces = await world.lua('local n={} for _,s in pairs(game.surfaces) do n[#n+1]=s.name end rcon.print(table.concat(n,","))');
  const planets = await world.lua('local n={} for name in pairs(game.planets) do n[#n+1]=name end table.sort(n) rcon.print(table.concat(n,","))');
  // (A modded start may not have generated Nauvis's land yet.)
  await world.lua('game.surfaces["nauvis"].request_to_generate_chunks({0,0},6) game.surfaces["nauvis"].force_generate_chunk_requests() rcon.print(1)');
  const nauvis = await world.game.world({ surface: "nauvis" });
  assert.ok(nauvis.world.dynamic.resources?.["iron-ore"], "nauvis has iron near the start");
  const short = nauvis.brief ?? "";
  assert.ok(short.startsWith(SUMMARY.nauvis) && short.length <= 160, `a short brief for a vanilla start: ${short}`);
  const moon = await world.game.world({ surface: world.surface });
  assert.equal(moon.world.dynamic.vanilla_build_order, false, "the vanilla build order doesn't fit Lignumis");
  assert.ok(moon.brief?.startsWith(SUMMARY.lignumis) && !/iron-ore/.test(moon.brief), `Lignumis says what it has, not what it lacks: ${moon.brief}`);
  assert.ok(!moon.world.static.resources.some((r: { name: string }) => r.name === "iron-ore"), "no iron ore in Lignumis's map generation");
  return `hello protocol ${hello.protocol}, tool catalog unchanged; surfaces ${surfaces}; planets ${planets}; nauvis: iron, vanilla ${nauvis.world.dynamic.vanilla_build_order}, brief "${short}"`;
}

// B2b: poll's world_rev stays put across two polls, and moves once research finishes; the static cache
// survives that, and the dynamic part is stale and worked out again by the next world op.
async function checkRev(world: Awaited<ReturnType<typeof startPlanet>>) {
  const ai = `__ai-engineer__ local s = game.surfaces["${world.surface}"] `;
  const entry = `local by = storage.world_dynamic[game.forces.player.index] by = by and by[s.index] local n, stale = 0, 0 ` +
    `for _, c in pairs(by or {}) do n = n + 1 if c.stale then stale = stale + 1 end end `;
  const state = async () => JSON.parse(await world.lua(ai + entry +
    `rcon.print(helpers.table_to_json({static = storage.world_static[s.index] ~= nil, entries = n, stale = stale}))`)) as
    { static: boolean; entries: number; stale: number };
  await world.game.world(); // (fresh after any research the case's own checks did)
  const r1 = (await world.game.poll(0)).world_rev;
  const r2 = (await world.game.poll(0)).world_rev;
  assert.equal(typeof r1, "number", `poll has world_rev (${r1})`);
  assert.equal(r2, r1, "world_rev unchanged across two polls");
  const before = await state();
  assert.ok(before.static && before.entries > 0 && before.stale < before.entries, `cached and fresh before research: ${JSON.stringify(before)}`);
  const tech = await world.lua(
    `local f = game.forces.player local names = {} for n, t in pairs(f.technologies) do if t.enabled and not t.researched then names[#names + 1] = n end end ` +
      `table.sort(names) f.technologies[names[1]].researched = true rcon.print(names[1])`,
  );
  const r3 = (await world.game.poll(0)).world_rev;
  assert.ok(r3! > r1!, `world_rev moved after ${tech} was researched (${r1} -> ${r3})`);
  const after = await state();
  assert.ok(after.static && after.stale === after.entries && after.entries > 0, `static kept, dynamic stale after research: ${JSON.stringify(after)}`);
  await world.game.world();
  const again = await state();
  assert.ok(again.static && again.stale < again.entries, `the world op worked the dynamic part out again: ${JSON.stringify(again)}`);
  const r4 = (await world.game.poll(0)).world_rev;
  return `world_rev ${r1} -> ${r3} after researching ${tech} (then ${r4}); static cache kept, dynamic recomputed`;
}

// B2c: fuel per machine (reach.fuel_for) and the autopilot's spoiling wait.
async function checkFuel(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const pre = `__ai-engineer__ local R, A for k, v in pairs(package.loaded) do if k:find("scripts.reach") then R = v elseif k:find("scripts.autopilot") then A = v end end ` +
    `local f, s = game.forces.player, game.surfaces["${world.surface}"] `;
  if (name === "gleba-reborn") {
    const out = JSON.parse(await world.lua(pre +
      `local o = {} o.before = R.fuel_for(prototypes.entity["biolab"], s, f) or "none" ` +
      `f.technologies["agriculture"].researched = true storage.fuel_for = {} ` +
      `o.after = R.fuel_for(prototypes.entity["biolab"], s, f) or "none" ` +
      `local rec = storage.engineers[0] rec.entity.insert{name = "iron-bacteria", count = 20} ` +
      `local action, why = A.obtain(rec, {}, "iron-ore", 5) o.kind = action and action.kind or "none" o.why = why or "" ` +
      `o.spoils = R.spoils_into("iron-ore") rcon.print(helpers.table_to_json(o))`)) as
      { before: string; after: string; kind: string; why: string; spoils: string[] | Record<string, never> };
    assert.equal(out.after, "nutrients", `biolab burns nutrients once they're makeable (${JSON.stringify(out)})`);
    assert.ok(!/bacteria/.test(out.why) && out.kind === "mine", `holding iron bacteria, the autopilot mines ore instead of waiting (${JSON.stringify(out)})`);
    assert.ok(!(Array.isArray(out.spoils) && out.spoils.includes("iron-bacteria")), "nothing bacterial spoils into iron ore");
    return `biolab fuel: ${out.before} at the start, ${out.after} after agriculture; holding bacteria for iron ore: ${out.kind}`;
  }
  if (name === "obsidiax") {
    const out = JSON.parse(await world.lua(pre +
      `local o = {} o.before = R.fuel_for(prototypes.entity["obsidiax-foundry"], s, f) or "none" ` +
      `f.technologies["iron-bacteria-basic"].researched = true ` +
      `o.enabled = {} for n, r in pairs(prototypes.recipe) do local uses, plate = false, false ` +
      `for _, i in pairs(r.ingredients) do if i.name == "iron-rock-bacteria" or i.name == "copper-rock-bacteria" then uses = true end end ` +
      `for _, p in pairs(r.products) do if p.name == "iron-plate" or p.name == "copper-plate" then plate = true end end ` +
      `if uses and plate and not r.hidden then f.recipes[n].enabled = true o.enabled[#o.enabled + 1] = n end end ` +
      `f.recipes["obsidiax-foundry"].enabled = true storage.fuel_for = {} ` +
      `local ctx = R.context(f, s, f.get_spawn_position(s)) o.cube = R.makeable(ctx, "obsidiax-obsidian-cube") o.foundry = R.makeable(ctx, "obsidiax-foundry") ` +
      `o.plate = R.makeable(ctx, "iron-plate") ` +
      `o.after = R.fuel_for(prototypes.entity["obsidiax-foundry"], s, f) or "none" rcon.print(helpers.table_to_json(o))`)) as Record<string, any>;
    assert.equal(out.before, "none", `nothing fuels the foundry at the start (${JSON.stringify(out)})`);
    assert.equal(out.after, "obsidiax-obsidian-cube", `the foundry burns obsidian cubes once they're makeable (${JSON.stringify(out)})`);
    return `foundry fuel: ${out.before} at the start, ${out.after} with plates, the foundry and iron-bacteria-basic (${out.enabled.join(", ")})`;
  }
  // Elsewhere, a stone furnace's fuel: coal where there's coal, else the best chemical fuel found.
  const out = await world.lua(pre + `rcon.print(R.fuel_for(prototypes.entity["stone-furnace"], s, f) or "none")`);
  if (name === "nauvis") assert.equal(out, "coal", "a stone furnace burns coal on Nauvis");
  if (name === "lignumis") {
    assert.equal(out, "peat", "a stone furnace burns peat on Lignumis");
    // Spoiling: what's already spoiling counts, across every precursor, so nothing more is gathered.
    const spoil = await world.lua(pre +
      `local rec = storage.engineers[0] local e = rec.entity e.insert{name = "nutrients", count = 2} e.insert{name = "yumako-mash", count = 2} ` +
      `local a, why = A.obtain(rec, {furnaces = {}}, "spoilage", 3) e.remove_item{name = "nutrients", count = 2} e.remove_item{name = "yumako-mash", count = 2} ` +
      `rcon.print(tostring(a == nil) .. "|" .. tostring(why))`);
    assert.equal(spoil, "true|waiting for nutrients to spoil into spoilage", "waits on what's spoiling instead of gathering more");
    return `stone furnace fuel: ${out}; holding nutrients and yumako-mash, spoilage: ${spoil.split("|")[1]}`;
  }
  return `stone furnace fuel: ${out}`;
}

// What a surface can ever give (imports.native), and the plan built on it, before any research. Obsidiax
// crafts scrap from scrap rock bacteria, but recycling counts only for raw things: no iron ore through scrap
// and concrete recycling, so its gears' plates come from rock bacteria (iron-bacteria-raw, unlocked by
// obsidiax-welcome), never from ore. Fulgora's mined scrap still recycles into iron ore.
async function checkNative(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const native = (await world.lua(`__ai-engineer__ local I for k, v in pairs(package.loaded) do if k:find("scripts.imports") then I = v end end ` +
    `local e = storage.engineers[0].entity local chk = I.checker(e.force, e.surface, e.position) ` +
    `rcon.print(tostring(chk.native("iron-ore")) .. " " .. tostring(chk.native("scrap")))`)).trim();
  if (name === "fulgora") {
    assert.equal(native, "true true", "Fulgora: scrap and iron ore (scrap recycling) are native");
    return `native: iron-ore and scrap on Fulgora`;
  }
  assert.equal(native, "false true", "Obsidiax: scrap (from scrap rock bacteria) is native, iron ore isn't");
  const out: string[] = [];
  for (const goal of ["iron-gear-wheel", "iron-plate"]) {
    const r = (await world.game.tool("plan", { goal, per_minute: 10 })) as any;
    const lines: string[] = list(r.result?.build);
    const all = `${r.result?.next} | ${lines.join(" | ")}`;
    assert.ok(r.ok && lines.some((l) => /making iron-plate .*recipe iron-bacteria-raw, recipe not unlocked yet: research obsidiax-welcome/.test(l)) &&
      /obsidiax-welcome/.test(String(r.result.next)) && !/iron-ore/.test(all),
      `${goal} plan: plates from iron-bacteria-raw after obsidiax-welcome, never iron ore (${all})`);
    out.push(`plan ${goal}: ${all}`);
  }
  return `native: iron-ore no, scrap yes; ${out.join("; ")}`;
}

// Step D (docs/plans/planet-only-context.md): tool results and hints speak about this planet. Behaviour and text
// together: what a call does (a job started, a plan's lines, a make_steps result) and what it says.
// Obsidiax: observe names the rock plants (growing), 11 stone are mined off them (direct, in steps and queued: no
// drills-first refusal, no order waiting for drills), craft/plan point at rock plants and research, items and
// recipes put off-world things as imports, and keep-busy's vanilla preview is left out. Lignumis: a burner lab is
// told its fuel. Fulgora: hand-smelting asks the owner for a fuel. Nauvis: the hand-mining rule and its words as
// before, the order still builds drills first, the preview still there.
const NAUVIS_HAND_RULE = "Not more than 10 stone by hand: call give or insert with the item you want and its count instead. " +
  "They take it from the base's drills, furnaces and chests, and if there are none, you build drills for it first, by themselves";
async function checkAdvice(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const ai = `__ai-engineer__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface ` +
    `local J, T for k, v in pairs(package.loaded) do if k:find("scripts.jobs") then J = v elseif k:find("scripts.tools") then T = v end end `;
  const tool = async (n: string, args: Record<string, unknown> = {}) => (await world.game.tool(n, args)) as any;
  const text = (r: any) => (r.ok ? JSON.stringify(r.result) : String(r.error));
  const out: string[] = [];
  // Keep-busy on until its loop has run once (it waits 3 s after any tool call), then observe; off again.
  const preview = async () => {
    await tool("stop");
    await world.game.testKeepBusy(true);
    let auto = { ran: false, progress: false as unknown };
    for (let i = 0; i < 40 && !auto.ran; i++) {
      await Bun.sleep(500);
      auto = JSON.parse(await world.lua(ai + `local a = rec.auto rcon.print(helpers.table_to_json({ran = a ~= nil and a.status ~= nil, progress = a and a.progress or false}))`));
    }
    const seen = await tool("observe", { radius: 16 });
    await world.game.testKeepBusy(false);
    await tool("stop");
    return { ran: auto.ran, progress: auto.progress, order: seen.result?.engineer?.build_order };
  };
  // Nauvis advice the other planets mustn't get: drills first, steam, coal, chopping trees, asteroid crushers.
  const NAUVIS_ADVICE = /build(ing)? (the )?drills|burner-mining-drill|steam power|coal|chop trees|crusher|iron-ore/;
  if (name === "obsidiax") {
    const seen = await tool("observe", { radius: 48 });
    const plants = list(seen.result?.nature).filter((n: any) => /rock-tree$/.test(n.name));
    assert.ok(plants.length >= 3 && plants.every((p: any) => p.count > 0 && p.growing > 0 && p.ready_in_s > 0 &&
      (p.harvestable > 0 || /ready in \d+ s/.test(p.wait))),
      `observe names the growing rock plants (${JSON.stringify(seen.result?.nature)})`);
    out.push(`observe: ${plants.map((p: any) => `${p.name} ${p.count} (${p.growing} growing, ${p.ready_in_s} s)`).join(", ")}`);
    // 11 stone off rock plants: a mine job starts, directly and as a step.
    for (const [label, r] of [
      ["mine", await tool("mine", { name: "stone", count: 11 })],
      ["steps", await tool("steps", { steps: [{ action: "mine", name: "stone", count: 11 }] })],
    ] as const) {
      assert.ok(r.ok && /mining stone|steps/.test(text(r)), `${label} 11 stone starts a job on Obsidiax (${text(r)})`);
      await tool("stop");
    }
    // Queued: the task runs and only fails for the plants still growing, never for the hand-mining rule.
    await tool("queue", { action: "add", tool: "mine", args: { name: "stone", count: 11 } });
    await Bun.sleep(2000);
    const q = await tool("queue", { action: "list" });
    const task = list(q.result?.tasks).at(-1) as any;
    assert.ok(task && task.status !== "queued" && !/Not more than|drill/.test(String(task.reason ?? "")),
      `the queued mine of 11 stone ran (${JSON.stringify(task)})`);
    await tool("stop");
    await tool("queue", { action: "clear" });
    // An order of 20 stone: mined (by hand, off the rock plants), not drills first.
    const steps = await world.lua(ai + `local a, why, ores = J.make_steps(rec, "stone", 20) rcon.print(helpers.table_to_json({steps = a or false, why = why or false, ores = ores or false}))`);
    const made = JSON.parse(steps);
    assert.ok(made.steps && made.steps[0]?.action === "mine" && !made.ores, `20 stone are mined, no drills first (${steps})`);
    const crafted = await tool("craft", { recipe: "iron-gear-wheel" });
    assert.ok(!crafted.ok && /iron-plate/.test(crafted.error) && !NAUVIS_ADVICE.test(crafted.error) && /research|rock/.test(crafted.error),
      `craft says how plates are had here (${crafted.error})`);
    const furnace = await tool("craft", { recipe: "stone-furnace" });
    assert.ok(!furnace.ok && /rock-tree/.test(furnace.error) && !NAUVIS_ADVICE.test(furnace.error), `craft names the rock plants for stone (${furnace.error})`);
    out.push(`craft: ${crafted.error}`, `craft: ${furnace.error}`);
    const planned = await tool("plan", { goal: "iron-gear-wheel", per_minute: 10 });
    const lines: string[] = list(planned.result?.build);
    assert.ok(planned.ok && lines.some((l) => /rock-tree/.test(l)) && !lines.some((l) => NAUVIS_ADVICE.test(l)),
      `the plan harvests rock plants, no drills or crushers (${lines.join(" | ")})`);
    out.push(`plan: ${lines.join(" | ")}`);
    // (The import checks' time in the game, one tick's work: printed.)
    const timed = (await world.lua(ai + `local p = helpers.create_profiler() pcall(T.run, 0, "items", {group = "intermediate-products"}) p.stop() ` +
      `local q = helpers.create_profiler() pcall(T.run, 0, "items", {search = "plate"}) q.stop() ` +
      `local r = helpers.create_profiler() pcall(T.run, 0, "recipes", {item = "iron-plate"}) r.stop() ` +
      `rcon.print({"", "items group ", p, ", items search ", q, ", recipes ", r})`)).replace(/Duration: /g, "");
    out.push(`import checks: ${timed}`);
    const items = await tool("items", { group: "intermediate-products" });
    const away = list(items.result?.elsewhere) as { name: string; found_on: string[] }[];
    const local = list(items.result?.subgroups).flatMap((g: any) => g.items as string[]);
    assert.ok(away.length > 0 && !local.some((n) => away.some((a) => a.name === n)), `off-world items listed apart (${JSON.stringify(away)})`);
    const recipe = await tool("recipes", { item: away[0]!.name });
    assert.ok(recipe.ok && new RegExp(`can't be made on obsidiax; ask your owner to bring it \\(found on `).test(recipe.result.import),
      `recipes for ${away[0]!.name} answers as an import (${text(recipe)})`);
    out.push(`recipes ${away[0]!.name}: ${recipe.result.import}`);
    // Keep-busy's vanilla preview isn't shown here: base_progress is the milestone record.
    const busy = await preview();
    const record: string[] = busy.order?.base_progress ?? [];
    assert.ok(busy.ran && busy.progress === false && busy.order && /^state: /.test(record[0] ?? "") && !/drill|furnace pairs|steam power/.test(record.join(" ")),
      `no vanilla build order preview on Obsidiax, the milestone record instead (${JSON.stringify(busy)})`);
    out.push(`keep-busy: ${busy.order.doing}, no preview`);
  }
  if (name === "lignumis") {
    // Iron isn't on Lignumis: find, mine and craft say to ask the owner to bring it, not "none found" or "not researched".
    // (A mine job that starts says so when its search finds nothing: its job_failed.)
    const failure = async (n: string, a: Record<string, unknown>) => {
      const last = Math.max(0, ...list((await world.game.poll(0)).items).map((i: any) => i.id as number));
      const r = await tool(n, a);
      if (!r.ok || n !== "mine") return r.ok ? text(r) : String(r.error);
      for (let i = 0; i < 40; i++) {
        await Bun.sleep(250);
        const ended = list((await world.game.poll(last)).items).find((x: any) => x.kind === "job_failed" || x.kind === "job_done");
        if (ended) return JSON.stringify(ended.data);
      }
      return text(r);
    };
    await tool("stop");
    for (const [n, a] of [["find", { name: "iron-ore" }], ["mine", { name: "iron-ore" }], ["mine", { name: "iron plates" }], ["craft", { recipe: "iron-plate" }]] as const) {
      const why = await failure(n, a);
      assert.ok(/can't be made on lignumis; ask your owner to bring it \(found on [^)]*nauvis/.test(why), `${n} ${JSON.stringify(a)} asks for an import (${why})`);
    }
    await tool("stop");
    // Plates the owner brought: the gear recipe (locked at Lignumis's start) is said to need research, not an
    // import; once researched they craft into gears.
    await world.lua(ai + `e.insert{name = "iron-plate", count = 2} rcon.print("ok")`);
    const locked = await tool("craft", { recipe: "iron-gear-wheel" });
    assert.ok(!locked.ok && /isn't researched yet/.test(locked.error), `locked gears with plates held: research, not an import (${text(locked)})`);
    const was = await world.lua(ai + `local r = e.force.recipes["iron-gear-wheel"] local was = r.enabled r.enabled = true rcon.print(tostring(was))`);
    const gears = await tool("craft", { recipe: "iron-gear-wheel" });
    assert.ok(gears.ok && gears.result?.crafting === 1, `craft iron-gear-wheel with iron plates in inventory works on Lignumis (${text(gears)})`);
    await tool("stop");
    await world.lua(ai + `e.force.recipes["iron-gear-wheel"].enabled = ${was === "true"} rcon.print("ok")`);
    out.push("iron: find, mine and craft ask the owner to bring it; brought plates craft into gears");
    // A burner lab with packs and no fuel is told this world's fuel for it.
    const note = await world.lua(ai +
      `local lab for n, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = "lab"}}) do if p.burner_prototype and (not lab or n < lab) then lab = n end end ` +
      `local p = s.find_non_colliding_position(lab, {e.position.x, e.position.y + 6}, 30, 1) local l = s.create_entity{name = lab, position = p, force = e.force} ` +
      `local inputs = {} for _, x in pairs(l.prototype.lab_inputs) do inputs[x] = true end ` +
      `local f = e.force local tech for n, t in pairs(f.technologies) do ` +
      `if t.enabled and not t.researched and not t.prototype.research_trigger and (not tech or n < tech) then ` +
      `local ok = #t.research_unit_ingredients > 0 for _, i in pairs(t.research_unit_ingredients) do ok = ok and inputs[i.name] == true end ` +
      `if ok then tech = n end end end ` +
      `for _, pre in pairs(f.technologies[tech].prerequisites) do pre.researched = true end f.add_research(tech) ` +
      `for _, i in pairs(f.technologies[tech].research_unit_ingredients) do l.insert{name = i.name, count = 5} end ` +
      `rcon.print(lab .. " " .. tech)`);
    await Bun.sleep(500);
    const said = await world.lua(ai + `rcon.print(tostring(T.lab_note(rec)))`);
    assert.ok(/has no fuel: insert [\w-]+ into it/.test(said) && !/steam|power/.test(said), `the burner lab is told its fuel (${note}: ${said})`);
    out.push(`lab note (${note}): ${said}`);
  }
  if (name === "fulgora") {
    // Hand-smelting bricks: nothing here burns in the stone furnace, so the owner is asked for a fuel.
    const made = await world.lua(ai + `local a, why = J.make_steps(rec, "stone-brick", 5) rcon.print(a and "steps" or tostring(why))`);
    assert.match(made, /nothing here burns in a stone-furnace: it needs [\w-]+, which can't be made on fulgora: ask your owner to bring \d+ \(found on [^)]*nauvis/,
      "hand-smelting on Fulgora asks for a fuel");
    const placed = await world.lua(ai + `local p = s.find_non_colliding_position("stone-furnace", {e.position.x + 4, e.position.y}, 30, 1) ` +
      `local f = s.create_entity{name = "stone-furnace", position = p, force = e.force} rcon.print(J.fuel_note(rec, f, "to run"))`);
    assert.ok(/^It needs fuel to run, and nothing here burns in it yet; it needs [\w-]+, which can't be made on fulgora/.test(placed) && !/\(coal\)/.test(placed),
      `an empty furnace's note asks for a fuel (${placed})`);
    out.push(`make_steps stone-brick: ${made}`, `furnace note: ${placed}`);
    // A burner drill on the scrap patch with nothing to burn: the starter couldn't run it, so scrap has no
    // hand limit (the drill's recipe on, to be sure the fuel is what decides).
    const scrap = JSON.parse(await world.lua(ai + `local f = e.force f.recipes["burner-mining-drill"].enabled = true ` +
      `local R for k, v in pairs(package.loaded) do if k:find("scripts.reach") then R = v end end ` +
      `local ctx = R.context(f, s, J.home_of(rec)) rcon.print(helpers.table_to_json({drilled = R.drilled_here(ctx, "scrap", J.STARTER_DRILL), ` +
      `fuel = J.starter_fuel(rec) or false, patch = J.from_patch("scrap", rec)}))`));
    const mined = await tool("mine", { name: "scrap", count: 11 });
    await tool("stop");
    assert.ok(scrap.fuel === false && scrap.patch === false && mined.ok, `no fuel for the burner drill: no hand limit on scrap (${JSON.stringify(scrap)}; ${text(mined)})`);
    out.push(`scrap: ${JSON.stringify(scrap)}, mine 11 ${mined.ok ? "started" : mined.error}`);
  }
  if (name === "nauvis") {
    for (const r of [await tool("mine", { name: "stone", count: 11 }), await tool("steps", { steps: [{ action: "mine", name: "stone", count: 11 }] })])
      assert.equal(r.error, NAUVIS_HAND_RULE, "Nauvis keeps the hand-mining rule, word for word");
    const steps = await world.lua(ai + `local a, why, ores = J.make_steps(rec, "stone", 20) rcon.print(helpers.table_to_json({why = why or false, ores = ores or false}))`);
    assert.ok(/than is mined by hand/.test(steps) && /"kind":"chest"/.test(steps) && /"ore":"stone"/.test(steps), `20 stone on Nauvis wait for a drill (${steps})`);
    const placed = await world.lua(ai + `local p = s.find_non_colliding_position("stone-furnace", {e.position.x + 4, e.position.y}, 30, 1) ` +
      `local f = s.create_entity{name = "stone-furnace", position = p, force = e.force} local n = J.fuel_note(rec, f, "to run") .. " | " .. J.fuel_note(rec, f, "too") f.destroy() rcon.print(n)`);
    assert.equal(placed, "It needs fuel (coal) to run | insert coal too", "Nauvis furnace notes as before");
    // Only an electric drill could mine the stone (the burner drill's recipe off): the starter can't build that,
    // so the rule doesn't apply: 11 stone are mined, 20 stone mined by hand rather than waiting for drills.
    const electric = await world.lua(ai + `local f = e.force f.recipes["burner-mining-drill"].enabled = false f.recipes["electric-mining-drill"].enabled = true ` +
      `local R for k, v in pairs(package.loaded) do if k:find("scripts.reach") then R = v end end ` +
      `local ctx = R.context(f, s, J.home_of(rec)) local o = {electric = R.makeable(ctx, "electric-mining-drill"), patch = J.from_patch("stone", rec)} ` +
      `local a, why, ores = J.make_steps(rec, "stone", 20) o.steps = a and a[1].action or tostring(why) o.ores = ores ~= nil ` +
      `rcon.print(helpers.table_to_json(o))`);
    const mined = await tool("mine", { name: "stone", count: 11 });
    await tool("stop");
    await world.lua(ai + `e.force.recipes["burner-mining-drill"].enabled = true e.force.recipes["electric-mining-drill"].enabled = false rcon.print(1)`);
    const el = JSON.parse(electric);
    assert.ok(el.electric === true && el.patch === false && el.steps === "mine" && !el.ores && mined.ok,
      `only an electric drill: no hand limit, no drills first (${electric}; mine 11: ${text(mined)})`);
    out.push(`electric drill only: ${electric}, mine 11 ${mined.ok ? "started" : mined.error}`);
    const busy = await preview();
    assert.ok(busy.ran && list(busy.order?.base_progress).length > 0, `Nauvis keeps the build order preview (${JSON.stringify(busy)})`);
    out.push("mine 11 stone: refused as before; 20 stone: drill and chest first; furnace notes name coal; preview kept");
  }
  return out.length ? `advice: ${out.join("; ")}` : "advice: (no case)";
}

// Obsidiax's failed engineer (a neutral chest at (4,10)): observe lists it with its contents, take empties
// items from it into the engineer's inventory, insert into it is refused. Then, with every rock plant grown
// (tick_grown forced), observe and find say they're harvestable, with no wait.
async function checkStarterChest(world: Awaited<ReturnType<typeof startPlanet>>) {
  const tool = async (n: string, args: Record<string, unknown> = {}) => (await world.game.tool(n, args)) as any;
  const ai = `__ai-engineer__ local e = storage.engineers[0].entity `;
  await tool("stop");
  const seen = await tool("observe", { radius: 32 });
  const chest = list(seen.result?.neutral_containers).find((c: any) => c.name === "failed-engineer") as any;
  assert.ok(chest && chest.position.x === 4 && chest.position.y === 10 && /take/.test(chest.hint) &&
    list(chest.contents).some((s: any) => s.name === "lucky-coin" && s.count === 6),
    `observe lists the failed engineer's chest with its contents (${JSON.stringify(seen.result?.neutral_containers)})`);
  const coins = async () => Number(await world.lua(ai + `rcon.print(e.get_item_count("lucky-coin"))`));
  const before = await coins();
  const took = await tool("take", { x: 4, y: 10, item: "lucky-coin", count: 2 });
  assert.ok(took.ok, `take from the failed engineer's chest starts (${JSON.stringify(took)})`);
  let now = before;
  for (let i = 0; i < 60 && now === before; i++) {
    await Bun.sleep(250);
    now = await coins();
  }
  assert.equal(now, before + 2, "2 lucky coins taken into the engineer's inventory");
  const put = await tool("insert", { x: 4, y: 10, item: "lucky-coin", count: 1 });
  assert.ok(!put.ok, `insert into the neutral chest is refused (${JSON.stringify(put)})`);
  const left = Number(await world.lua(`rcon.print(game.surfaces["${world.surface}"].find_entities_filtered{name = "failed-engineer", limit = 1}[1].get_item_count("lucky-coin"))`));
  assert.equal(left, 4, "the chest keeps the other 4 coins");
  // Every plant grown: harvestable, nearest one given, no wait or growing count.
  const grown = await world.lua(ai + `local n = 0 for _, p in pairs(e.surface.find_entities_filtered{type = "plant", position = e.position, radius = 64}) do ` +
    `p.tick_grown = game.tick n = n + 1 end rcon.print(n)`);
  const after = await tool("observe", { radius: 48 });
  const plants = list(after.result?.nature).filter((n: any) => /rock-tree$/.test(n.name)) as any[];
  assert.ok(plants.length >= 3 && plants.every((p) => p.harvestable === p.count && p.count > 0 && p.nearest && !p.growing && !p.ready_in_s && !p.wait),
    `observe: grown rock plants harvestable, no wait (${JSON.stringify(after.result?.nature)})`);
  const found = await tool("find", { name: "wood" });
  const trees = list(found.result?.found).filter((f: any) => f.name === "wood-rock-tree") as any[];
  assert.ok(found.ok && trees.length > 0 && trees.every((f) => f.harvestable === true), `find wood: harvestable wood-rock-trees (${JSON.stringify(found)})`);
  return `starter chest: observed (${list(chest.contents).length} kinds), took 2 lucky-coin, insert refused; ${grown} plants grown: ` +
    plants.map((p) => `${p.name} ${p.harvestable} harvestable`).join(", ");
}

// Water-like tiles by what they hold: find water only returns tiles of water (never lava), find <fluid>
// those of that fluid, and observe names each kind it sees (lava.nearest). Run last: it moves the engineer.
async function checkLiquids(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const ai = `__ai-engineer__ local s = game.surfaces["${world.surface}"] local e = storage.engineers[0].entity `;
  const fluidAt = async (p: { x: number; y: number }) =>
    (await world.lua(ai + `local f = s.get_tile(${p.x}, ${p.y}).prototype.fluid rcon.print(f and f.name or "none")`)).trim();
  const out: string[] = [];
  // How long find water takes in the game (one tick's work), timed in Lua around the tool's handler.
  const ms = (await world.lua(ai + `local T for k, v in pairs(package.loaded) do if k:find("scripts.tools") then T = v end end ` +
    `local p = helpers.create_profiler() pcall(T.run, 0, "find", {name = "water"}) p.stop() ` +
    `local q = helpers.create_profiler() pcall(T.run, 0, "find", {name = "water"}) q.stop() rcon.print({"", "cold ", p, ", warm ", q})`)).trim();
  out.push(`find water ${ms.replace(/Duration: /g, "")}`);
  const water = (await world.game.tool("find", { name: "water" })) as any;
  if (water.ok) {
    const f = await fluidAt(water.result.found[0].position);
    assert.equal(f, "water", `${name}: find water returned a ${f} tile`);
    out.push(`water ${water.result.found[0].distance} tiles away`);
  } else out.push("no water");
  const other = (await world.lua(ai +
    `local best, bd for _, t in pairs(s.find_tiles_filtered{position = e.position, radius = 256, collision_mask = "water_tile"}) do ` +
    `local f = t.prototype.fluid if f and f.name ~= "water" then local d = (t.position.x - e.position.x)^2 + (t.position.y - e.position.y)^2 ` +
    `if not bd or d < bd then best, bd = {fluid = f.name, x = t.position.x + 0.5, y = t.position.y + 0.5}, d end end end ` +
    `rcon.print(best and helpers.table_to_json(best) or "")`)).trim();
  if (!other) return `${out.join(", ")}; no other water-like tiles`;
  const o = JSON.parse(other) as { fluid: string; x: number; y: number };
  const found = (await world.game.tool("find", { name: o.fluid })) as any;
  assert.ok(found.ok, `${name}: find ${o.fluid}: ${JSON.stringify(found)}`);
  assert.equal(await fluidAt(found.result.found[0].position), o.fluid, `${name}: find ${o.fluid} returns its tiles`);
  // Observe from beside it.
  await world.lua(ai + `local p = s.find_non_colliding_position("character", {${o.x}, ${o.y}}, 20, 0.5) if p then e.teleport(p) end rcon.print(1)`);
  const seen = (await world.game.tool("observe", { radius: 32 })) as any;
  const fl = seen.result?.fluids ?? {};
  assert.ok(seen.ok && fl[o.fluid]?.nearest, `${name}: observe reports fluids.${o.fluid}.nearest (${JSON.stringify(fl)})`);
  if (fl.water) assert.equal(await fluidAt(fl.water.nearest), "water", `${name}: observe's water is water`);
  return `${out.join(", ")}; ${o.fluid}: find and observe name it (${fl[o.fluid].distance} tiles)`;
}

// The starting kit (engineer.lua M.kit), read from the engineer's inventory right after it spawned: chosen from the
// planet, never a fixed list. Nauvis exactly as always; no drill without a patch it can fuel, no furnace without
// a fuel, nothing the starter chest already holds.
// Gleba: a drill on its stone patch, a native seed; Lignumis: wood for lumber (no machine burns it there);
// Obsidiax: no drill (no patches), no seed (the failed engineer's chest has them); Fulgora: nothing burns here;
// Fulgora Extended: solid fuel from the ruins fuels both machines.
const KIT: Record<PlanetName, Record<string, number>> = {
  nauvis: { "burner-mining-drill": 1, "stone-furnace": 1, wood: 1 },
  gleba: { "burner-mining-drill": 1, "stone-furnace": 1, wood: 1, "jellynut-seed": 1 },
  "gleba-reborn": { "burner-mining-drill": 1, "stone-furnace": 1, wood: 1, "jellynut-seed": 1 },
  lignumis: { "burner-mining-drill": 1, "stone-furnace": 1, wood: 1 },
  obsidiax: { "stone-furnace": 1, wood: 1 },
  fulgora: {},
  "fulgora-ext": { "burner-mining-drill": 1, "stone-furnace": 1 },
};
const contents = async (game: Game) => {
  const inv = ((await game.tool("inventory", {})) as any).result?.inventory ?? [];
  return Object.fromEntries(list(inv).map((s: { name: string; count: number }) => [s.name, s.count])) as Record<string, number>;
};
async function checkKit(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const inv = await contents(world.game);
  try {
    assert.deepEqual(inv, KIT[name], `${name}'s kit`);
  } catch (error) {
    console.error(`${name}: inventory after spawn:`, JSON.stringify(inv));
    throw error;
  }
  return `kit: ${Object.entries(inv).map(([i, n]) => `${n} ${i}`).join(", ") || "nothing"}`;
}

// A new body for the same engineer (death, travel) gets no second kit.
async function checkNoSecondKit(world: Awaited<ReturnType<typeof startPlanet>>) {
  await world.lua(
    `__ai-engineer__ local E for k, v in pairs(package.loaded) do if k:find("scripts.engineer") then E = v end end ` +
      `local rec = storage.engineers[0] local s, p = rec.entity.surface, rec.entity.position rec.entity.destroy() ` +
      `E.spawn_at(0, s, game.forces.player, p, {r = 1, g = 1, b = 1}, rec.name) rcon.print(1)`,
  );
  const inv = await contents(world.game);
  assert.deepEqual(inv, {}, `no second kit after a respawn (got ${JSON.stringify(inv)})`);
  return "no second kit after a respawn";
}

// Step E: planting shown honestly (world.lua `planting`, reach.planting). Where static facts tie plants to the
// surface: seed -> plant -> products, whether it grows near home, where the seed comes from, and the tower that
// takes the seed (accepted_seeds), with what it lacks; a "Planting:" clause in the status after fuels.
// Researching the tower's technology by script flips "not unlocked". Nauvis and Fulgora: no clause.
type Planting = {
  plant: string; seed: string; products: string[]; grows: boolean; tiles?: string[]; seed_from?: string;
  tower?: { item: string; supplied?: string; unlocked: boolean; makeable: boolean; burner?: boolean; energy?: string; fuel_from?: string; usable: boolean };
};
async function checkPlanting(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>, before: Awaited<ReturnType<Game["world"]>>) {
  const list = arr<Planting>(before.world.dynamic.planting);
  if (!PLANTED[name].length) {
    assert.deepEqual(list, [], `no planting facts on ${name} (${JSON.stringify(list)})`);
    assert.ok(!/Planting/.test(before.status!), `no planting clause on ${name} (${before.status})`);
    return "no planting clause";
  }
  const tower = list[0]?.tower?.item;
  // The technology unlocking the tower's recipe, researched by script (prerequisites left as they are).
  const tech = tower ? await world.lua(
    `local f = game.forces.player local want = {} for n, r in pairs(prototypes.recipe) do for _, p in pairs(r.products) do if p.name == "${tower}" then want[n] = true end end end ` +
      `local names = {} for n, t in pairs(f.technologies) do for _, e in pairs(t.prototype.effects or {}) do if e.type == "unlock-recipe" and want[e.recipe] and not t.researched then names[#names + 1] = n end end end ` +
      `table.sort(names) if names[1] then f.technologies[names[1]].researched = true end storage.fuel_for = {} rcon.print(names[1] or "none")`,
  ) : "none";
  const after = await world.game.world();
  const later = arr<Planting>(after.world.dynamic.planting);
  const clause = (s: string) => /Planting: [^.]*\./.exec(s)?.[0] ?? "";
  try {
    assert.ok(has(list.map((x) => x.plant), ...PLANTED[name]), `planting for ${PLANTED[name]} (got ${list.map((x) => x.plant)})`);
    for (const x of list) {
      assert.ok(x.seed && arr(x.products).length > 0, `${x.plant}: seed and products (${JSON.stringify(x)})`);
      assert.ok(x.tower, `${x.plant}: a tower that takes ${x.seed} (${JSON.stringify(x)})`);
    }
    assert.ok(before.status!.includes(`Planting: ${list[0]!.seed} -> ${list[0]!.plant} -> `), `the planting clause in the status (${before.status})`);
    if (name === "obsidiax") {
      // The seed filter itself: vanilla's tower lists its seeds (not nil, which takes any) and iron-rock-seed isn't one.
      const vanilla = JSON.parse(await world.lua(
        `local e = prototypes.entity["agricultural-tower"] local a = e and e.accepted_seeds local o = {listed = a ~= nil, iron = false} ` +
          `for _, x in pairs(a or {}) do if (type(x) == "table" and x.name or x) == "iron-rock-seed" then o.iron = true end end rcon.print(helpers.table_to_json(o))`,
      )) as { listed: boolean; iron: boolean };
      assert.deepEqual(vanilla, { listed: true, iron: false }, `vanilla agricultural-tower doesn't take iron-rock-seed (${JSON.stringify(vanilla)})`);
      assert.ok(!list.some((x) => x.tower?.item === "agricultural-tower"), "no rock plant gets vanilla's tower");
    }
    // After imports, makeable, research by doing and fuels (research by doing survives the cap), at most 280 chars.
    const s = before.status!;
    const at = (part: string) => s.indexOf(part);
    if (arr(before.world.dynamic.imports).length) assert.ok(s.startsWith("Imports: "), `imports first (${s})`);
    if (arr(before.world.dynamic.research_by_doing).length) assert.ok(at("Research by doing: ") >= 0 && at("Research by doing: ") < at("Planting: "), `research by doing kept, before planting (${s})`);
    assert.ok(at("Fuels: ") >= 0 && at("Fuels: ") < at("Planting: "), `planting after fuels (${s})`);
    assert.ok(clause(s).length <= 340, `the clause within 340 (${clause(s).length})`);
    assert.ok(s.length <= STATUS_MAX, `status within ${STATUS_MAX}`);
    const t0 = list[0]!.tower!, t1 = later[0]!.tower!;
    assert.equal(t0.unlocked, false, `${t0.item} locked at the start (${JSON.stringify(t0)})`);
    if (!t0.supplied) {
      assert.ok(!t0.usable && clause(before.status!).includes("not unlocked"), `"not unlocked" before (${clause(before.status!)})`);
    }
    assert.ok(t1.unlocked && !clause(after.status!).includes("not unlocked"), `after ${tech}: unlocked (${JSON.stringify(t1)}; ${clause(after.status!)})`);
    switch (name) {
      case "obsidiax":
        // Rock seeds go only in Obsidiax's tower, which the failed engineer's chest holds with seeds and cubes.
        assert.equal(t0.item, "obsidiax-agricultural-tower", "Obsidiax's own tower (vanilla's doesn't take rock seeds)");
        assert.equal(t0.supplied, "starter chest", "the tower is in the starter chest");
        assert.equal(list.find((x) => x.plant === "iron-rock-tree")?.seed_from, "starter chest", "iron-rock-seed in the starter chest");
        break;
      case "gleba":
      case "gleba-reborn":
        assert.equal(t0.item, "agricultural-tower", "Gleba's tower");
        assert.equal(list.find((x) => x.plant === "jellystem")?.seed_from, "held", "the kit's jellynut-seed is held");
        break;
      case "lignumis":
        assert.ok(t0.burner && t0.energy, `Lignumis's burner tower with a fuel (${JSON.stringify(t0)})`);
        break;
    }
  } catch (error) {
    console.error(`${name}: planting before:`, JSON.stringify(list), "\nstatus:", before.status);
    console.error(`${name}: planting after ${tech}:`, JSON.stringify(later), "\nstatus:", after.status);
    throw error;
  }
  console.log(`  planting (before): ${clause(before.status!)}`);
  console.log(`  planting (after ${tech}): ${clause(after.status!) || `(left out by the status cap: ${after.status})`}`);
  return `planting: ${list.length} plants; tower ${t0Text(list[0]!)} -> unlocked after ${tech}`;
}
const t0Text = (x: Planting) => `${x.tower?.item} (${x.tower?.usable ? "usable" : "not usable"})`;

// Cold: the brief says machines freeze only where the planet requires heating (Obsidiax, not Nauvis).
async function checkColdBrief(name: PlanetName, brief: string) {
  const cold = /freeze away from heat/.test(brief);
  if (name === "obsidiax") {
    assert.ok(cold && /obsidiax-foundry/.test(brief) && !/assembling-machine|\d+ more/.test(brief), `the brief names Obsidiax's own freezing buildings (${brief})`);
    assert.ok(!/Nature|Spoils/.test(brief) || brief.indexOf("Cold:") < brief.search(/Nature|Spoils/), `cold before nature and spoils (${brief})`);
  }
  else assert.ok(!cold, `no freezing on ${name} (${brief})`);
  return cold ? `cold: ${/Cold: [^.]*\./.exec(brief)?.[0]}` : "cold: not said";
}

// Obsidiax, after obsidiax-welcome (checkPlanting researched it): recipes ranks every match before cutting
// (iron-bacteria-raw first for iron-plate) and describes a recipe named by its own name; agricultural towers'
// planting areas refuse buildings and a tower reports its plantable cells; a foundry freezes away from heat
// with observe's hint and stays warm by a heat source.
async function checkObsidiaxSite(world: Awaited<ReturnType<typeof startPlanet>>) {
  const tool = async (n: string, args: Record<string, unknown> = {}) => (await world.game.tool(n, args)) as any;
  const text = (r: any) => (r.ok ? JSON.stringify(r.result) : String(r.error));
  const ai = `__ai-engineer__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface ` +
    `local SI for k, v in pairs(package.loaded) do if k:find("scripts.site") then SI = v end end `;
  const out: string[] = [];
  await tool("stop");
  // (The kit's stone furnace in hand, as at the start of the owner's session; earlier checks may have used it.)
  await world.lua(ai + `game.forces.player.technologies["obsidiax-welcome"].researched = true ` +
    `if e.get_item_count("stone-furnace") == 0 then e.insert{name = "stone-furnace", count = 1} end rcon.print(1)`);
  // A: recipes (iron-bacteria-raw in a held furnace before the foundry's, whose recipes earlier checks enabled).
  const plates = await tool("recipes", { item: "iron-plate" });
  assert.ok(plates.ok && plates.result.recipes[0]?.recipe === "iron-bacteria-raw" && plates.result.recipes[0].enabled,
    `recipes(iron-plate) lists iron-bacteria-raw first (${text(plates)})`);
  const named = await tool("recipes", { item: "iron-bacteria-raw" });
  const r0 = named.result?.recipes?.[0];
  assert.ok(named.ok && r0?.recipe === "iron-bacteria-raw" && list(r0.makes).some((p: any) => p.name === "iron-plate") &&
    r0.ingredients.some((i: any) => i.name === "iron-rock-bacteria") && /is a recipe/.test(named.result.note),
    `recipes(iron-bacteria-raw) describes the recipe (${text(named)})`);
  out.push(`recipes iron-plate: ${plates.result.recipes.map((r: any) => r.recipe).join(", ")}`, `recipes iron-bacteria-raw: ${named.result.note}`);
  // B: a tower placed by script (the engineer's force), a furnace inside its area refused, outside accepted.
  const T = "obsidiax-agricultural-tower";
  const tower = JSON.parse(await world.lua(ai +
    `local p = s.find_non_colliding_position("${T}", {e.position.x + 12, e.position.y}, 60, 1, true) ` +
    `local t = s.create_entity{name = "${T}", position = p, force = e.force} ` +
    `e.insert{name = "stone-furnace", count = 2} e.insert{name = "${T}", count = 1} ` +
    `rcon.print(helpers.table_to_json({x = t.position.x, y = t.position.y, box = SI.tower_box(t.prototype, t.position)}))`));
  const inside = await tool("place", { item: "stone-furnace", x: tower.x + 3, y: tower.y + 3 });
  assert.ok(!inside.ok && /planting area/.test(inside.error) && /Place it outside/.test(inside.error),
    `a furnace inside the tower's area is refused (${text(inside)})`);
  const at = /e\.g\. at \{x = (-?[\d.]+), y = (-?[\d.]+)\}/.exec(inside.error);
  assert.ok(at, `the refusal suggests a spot (${inside.error})`);
  const spot = { x: Number(at![1]), y: Number(at![2]) };
  const outside = await tool("place", { item: "stone-furnace", x: spot.x, y: spot.y });
  assert.ok(outside.ok, `a furnace outside the area is accepted (${text(outside)})`);
  let placed = "";
  for (let i = 0; i < 60 && !placed; i++) {
    await Bun.sleep(250);
    placed = (await world.lua(ai + `local f = s.find_entities_filtered{name = "stone-furnace", position = {${spot.x}, ${spot.y}}, radius = 1.5}[1] rcon.print(f and "yes" or "")`)).trim();
  }
  assert.ok(placed, `the furnace went up outside the area at ${JSON.stringify(spot)}`);
  out.push(`tower at (${tower.x},${tower.y}) area ${JSON.stringify(tower.box)}: inside refused, placed at (${spot.x},${spot.y})`);
  await tool("stop");
  // Logistics may go in the area (an inserter, a chest next to the tower), a chest away from it may not; the
  // planners' shared check (util.can_build) agrees.
  const logi = JSON.parse(await world.lua(ai + `e.insert{name = "burner-inserter", count = 1} e.insert{name = "wooden-chest", count = 2} ` +
    `local U for k, v in pairs(package.loaded) do if k:find("scripts.util") then U = v end end ` +
    `rcon.print(helpers.table_to_json({furnace = U.can_build(s, e.force, "stone-furnace", {x = ${tower.x} + 4, y = ${tower.y} + 4}, 0), ` +
    `inserter = U.can_build(s, e.force, "burner-inserter", {x = ${tower.x} + 2, y = ${tower.y}}, 1), ` +
    `chest_next = U.tower_ok(s, "wooden-chest", {x = ${tower.x} + 2, y = ${tower.y} + 1}, 0), ` +
    `chest_away = U.tower_ok(s, "wooden-chest", {x = ${tower.x} + 5, y = ${tower.y} + 5}, 0)}))`));
  assert.deepEqual(logi, { furnace: false, inserter: true, chest_next: true, chest_away: false }, `util.can_build in a tower's area (${JSON.stringify(logi)})`);
  const ins = await tool("place", { item: "burner-inserter", x: tower.x + 2, y: tower.y, direction: 1 });
  assert.ok(ins.ok, `an inserter by the tower is accepted (${text(ins)})`);
  await tool("stop");
  const away = await tool("place", { item: "wooden-chest", x: tower.x + 5, y: tower.y + 5 });
  assert.ok(!away.ok && /only logistics/.test(away.error), `a chest away from the tower is refused (${text(away)})`);
  out.push("logistics: inserter accepted, chest next to the tower allowed, chest away refused");
  // A tower next to an obstruction: placed by the tool, its plantable cells counted.
  const t2 = JSON.parse(await world.lua(ai +
    `local p = s.find_non_colliding_position("${T}", {${tower.x}, ${tower.y} + 30}, 60, 1, true) ` +
    `local q = s.find_non_colliding_position("wooden-chest", {p.x + 3, p.y}, 2, 1, true) ` +
    `local c = q and s.create_entity{name = "wooden-chest", position = q, force = "neutral"} ` +
    `local n, total = SI.plantable(s, "${T}", p) rcon.print(helpers.table_to_json({x = p.x, y = p.y, chest = c ~= nil, n = n, total = total}))`));
  const second = await tool("place", { item: T, x: t2.x, y: t2.y });
  assert.ok(t2.chest && t2.n < t2.total, `an obstruction takes a cell (${JSON.stringify(t2)})`);
  if (t2.n > 0) {
    assert.ok(second.ok && new RegExp(`${t2.n} of ${t2.total} cells plantable`).test(second.result.started),
      `the tower reports its plantable cells (${text(second)})`);
  } else assert.ok(!second.ok && /can be planted/.test(second.error), `a tower with no plantable cell is refused (${text(second)})`);
  out.push(`second tower: ${text(second)}`);
  await tool("stop");
  // C: a foundry away from heat freezes, observe says so with the hint; one by a hot heat source stays warm.
  const F = "obsidiax-foundry";
  const cold = JSON.parse(await world.lua(ai +
    `local function far(p) return #s.find_entities_filtered{type = {"heat-pipe", "heat-interface", "reactor"}, position = p, radius = 12} == 0 end ` +
    `local p for i = 1, 20 do local q = s.find_non_colliding_position("${F}", {e.position.x - 10 * i, e.position.y - 20}, 30, 1, true) if q and far(q) then p = q break end end ` +
    `local f = s.create_entity{name = "${F}", position = p, force = e.force} ` +
    `rcon.print(helpers.table_to_json({x = f.position.x, y = f.position.y, warm = SI.warm(s, "${F}", f.position, 0), heating = f.prototype.heating_energy}))`));
  let frozen = false;
  for (let i = 0; i < 80 && !frozen; i++) {
    await Bun.sleep(250);
    frozen = (await world.lua(ai + `rcon.print(tostring(s.find_entities_filtered{name = "${F}", position = {${cold.x}, ${cold.y}}, radius = 0.5}[1].frozen))`)).trim() === "true";
  }
  assert.ok(!cold.warm && frozen, `a foundry away from heat freezes (${JSON.stringify(cold)}, frozen ${frozen})`);
  await world.lua(ai + `e.teleport(s.find_non_colliding_position("character", {${cold.x}, ${cold.y} + 5}, 10, 0.5)) rcon.print(1)`);
  const seen = await tool("observe", { radius: 12 });
  const fd = list(seen.result?.buildings).find((b: any) => b.name === F) as any;
  assert.ok(fd && fd.status === "frozen" && /^frozen: needs heat/.test(fd.hint), `observe: frozen with the hint (${JSON.stringify(fd)})`);
  out.push(`cold foundry: ${fd.hint}`);
  // Warm: by one of Obsidiax's shore heaters if the fixture has any, else by a hot heat pipe placed by script.
  const warm = JSON.parse(await world.lua(ai +
    `local h = s.find_entities_filtered{name = "obsidiax-tile-pipe", position = e.position, radius = 512, limit = 1}[1] ` +
    `local o = {shore = h ~= nil} ` +
    `if not h then local q = s.find_non_colliding_position("${F}", {${cold.x} + 20, ${cold.y}}, 40, 1, true) ` +
    `h = s.create_entity{name = "heat-pipe", position = {q.x - 2, q.y}, force = e.force} h.temperature = 800 o.at = q ` +
    `else o.at = s.find_non_colliding_position("${F}", h.position, 3, 1, true) end ` +
    `local f = o.at and s.create_entity{name = "${F}", position = o.at, force = e.force} ` +
    `o.placed = f ~= nil o.warm = f and SI.warm(s, "${F}", f.position, 0) or false o.source = h.name rcon.print(helpers.table_to_json(o))`));
  if (!warm.shore) out.push("no shore heaters in the fixture (Obsidiax adds them only when lava-side tiles change), so a hot heat-pipe stands in");
  await Bun.sleep(5000);
  const still = (await world.lua(ai + `rcon.print(tostring(s.find_entities_filtered{name = "${F}", position = {${warm.at?.x}, ${warm.at?.y}}, radius = 0.5}[1].frozen))`)).trim();
  assert.ok(warm.placed && warm.warm && still === "false", `a foundry by ${warm.source} stays warm (${JSON.stringify(warm)}, frozen ${still})`);
  out.push(`warm foundry by ${warm.source}: not frozen`);
  return `site: ${out.join("; ")}`;
}

// The compat packs loaded (mod/scripts/compat/loader.lua): Obsidiax's only with Obsidiax, none elsewhere (Lignumis
// is an optional dependency without a pack).
async function checkCompat(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const loaded = await world.lua(`__ai-engineer__ local C for k, v in pairs(package.loaded) do if k:find("scripts.compat.loader") then C = v end end ` +
    `rcon.print(table.concat(C.loaded(), ","))`);
  assert.equal(loaded, name === "obsidiax" ? "obsidiax" : "", `${name}: compat packs loaded`);
  return `compat packs: ${loaded || "none"}`;
}

// Obsidiax (fluids plan, commit 1): with rocks-iron-copper researched, asking for iron-rock-seed is a goal for
// the seed itself (1000 lava in the ice foundry, the lava pumped from tiles near home), never the farm of
// iron-rock-tree already there, which is left alone; it's planned as a fluid line (fluid_line.lua). Run last:
// it researches.
async function checkSeedGoal(world: Awaited<ReturnType<typeof startPlanet>>) {
  const S = JSON.stringify(world.surface);
  const ai = `__ai-engineer__ local b = storage.goals[0] `;
  await world.lua(`__ai-engineer__ game.forces.player.technologies["rocks-iron-copper"].research_recursive() ` +
    `storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} local b = storage.goals[0] ` +
    `b.list[#b.list + 1] = {id = "gfarm", key = "farm:iron-rock-bacteria:" .. ${S}, kind = "farm", item = "iron-rock-bacteria", rate = 10, ` +
    `origin = "PLAYER", root_origin = "PLAYER", status = "PAUSED", paused_from = "ACTIVE", surface = ${S}, made = 0, units = {}, samples = {}, trace = {}, tasks = {}, ` +
    `farm = {plant = "iron-rock-tree", seed = "iron-rock-seed", product = "iron-rock-bacteria", products = {"iron-rock-bacteria"}, harvested = 0, seen = 0, tower = "obsidiax-agricultural-tower"}} rcon.print(1)`);
  const r = (await world.game.tool("goal", { item: "iron-rock-seed", per_minute: 1 })) as any;
  assert.ok(r.ok, `the seed goal is added (${r.error})`);
  const g = r.result;
  assert.ok(!g.already_planned && g.id !== "gfarm" && g.item === "iron-rock-seed", `a goal for the seed itself, not the farm (${JSON.stringify(g)})`);
  const full = ((await world.game.tool("goal", { action: "status", id: g.id })) as any).result;
  // (A fluid line now: one fluid pumped from its tiles into one machine; test:planet-goals builds it.)
  assert.ok(g.status === "ACTIVE" && /^by its own pump \(an? obsidiax-offshore-pump on lava/.test(g.fed ?? ""),
    `planned as a fluid line (${g.status} ${g.reason} | ${g.fed})`);
  const lava = (full.plan as string[]).find((l) => l.startsWith("lava:"));
  assert.match(lava ?? "", /pumped by an? .* from lava tiles/, `the lava is pumped (${JSON.stringify(full.plan)})`);
  const farm = JSON.parse(await world.lua(ai + `local f for _, x in ipairs(b.list) do if x.id == "gfarm" then f = x end end ` +
    `rcon.print(helpers.table_to_json({status = f.status, origin = f.origin}))`));
  assert.deepEqual(farm, { status: "PAUSED", origin: "PLAYER" }, "the farm is left alone");
  await world.game.tool("goal", { action: "cancel", id: g.id });
  await world.lua(ai + `for i, x in ipairs(b.list) do if x.id == "gfarm" then table.remove(b.list, i) break end end rcon.print(1)`);
  return `seed goal: ${g.id} for iron-rock-seed (${lava}), the farm left alone`;
}

// Obsidiax (its compat pack): a foundry our engineer places within 4 tiles of lava gets Obsidiax's hidden heater
// (as a player's build would) and doesn't freeze; one it places far from lava gets none and freezes; picking up
// the warm one takes its heater away.
async function checkLavaHeat(world: Awaited<ReturnType<typeof startPlanet>>) {
  const tool = async (n: string, args: Record<string, unknown> = {}) => (await world.game.tool(n, args)) as any;
  const text = (r: any) => (r.ok ? JSON.stringify(r.result) : String(r.error));
  const F = "obsidiax-foundry";
  const H = "obsidiax-heat-pipe";
  const ai = `__ai-engineer__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface ` +
    `local U for k, v in pairs(package.loaded) do if k:find("scripts.util") then U = v end end ` +
    `local function lava4(p) local px, py = math.floor(p.x), math.floor(p.y) for dx = -4, 4 do for dy = -4, 4 do ` +
    `if s.get_tile(px + dx, py + dy).name == "lava" then return true end end end return false end ` +
    `local function heat(p, r) return #s.find_entities_filtered{type = {"heat-pipe", "heat-interface", "reactor"}, position = p, radius = r} end `;
  const at = (p: { x: number; y: number }) => `{${p.x}, ${p.y}}`;
  const state = async (p: { x: number; y: number }) => JSON.parse(await world.lua(ai +
    `local f = s.find_entities_filtered{name = "${F}", position = ${at(p)}, radius = 1}[1] ` +
    `rcon.print(helpers.table_to_json({placed = f ~= nil, frozen = f and f.frozen or false, ` +
    `heaters = #s.find_entities_filtered{name = "${H}", position = ${at(p)}, radius = 1}, ` +
    `ours = f and storage.compat_obsidiax and storage.compat_obsidiax.entries[f.unit_number] ~= nil or false}))`));
  // Has the engineer place a foundry at p (walking there from beside it) and waits for it to stand.
  const place = async (p: { x: number; y: number }) => {
    await tool("stop");
    await world.lua(ai + `e.insert{name = "${F}", count = 1} ` +
      `e.teleport(s.find_non_colliding_position("character", {${p.x}, ${p.y} + 5}, 10, 0.5)) rcon.print(1)`);
    const r = await tool("place", { item: F, x: p.x, y: p.y });
    assert.ok(r.ok, `placing a foundry at ${JSON.stringify(p)} starts (${text(r)})`);
    for (let i = 0; i < 80; i++) {
      if ((await state(p)).placed) return;
      await Bun.sleep(250);
    }
    throw new Error(`The engineer didn't place the foundry at ${JSON.stringify(p)}`);
  };
  const spots = JSON.parse(await world.lua(ai +
    `local near, far local why = {lava = 0, spot = 0, lava4 = 0, heat = 0, build = 0} ` +
    `local function ok(q, w) if not q then why.spot = why.spot + 1 return false end ` +
    `if lava4(q) ~= w then why.lava4 = why.lava4 + 1 return false end ` +
    `if heat(q, 12) > 0 then why.heat = why.heat + 1 return false end ` +
    `if not U.can_build(s, e.force, "${F}", q, 0) then why.build = why.build + 1 return false end return true end ` +
    // Lava shore tiles (a neighbor that isn't lava), nearest first; a spot for the foundry by one.
    `local shore = {} for _, t in ipairs(s.find_tiles_filtered{name = "lava", position = e.position, radius = 150}) do local x, y = t.position.x, t.position.y ` +
    `for _, d in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do if s.get_tile(x + d[1], y + d[2]).name ~= "lava" then shore[#shore + 1] = {x = x + 0.5, y = y + 0.5, d = (x - e.position.x) ^ 2 + (y - e.position.y) ^ 2} break end end end ` +
    `table.sort(shore, function(a, b) return a.d < b.d end) ` +
    `for i = 1, math.min(#shore, 300) do local t = shore[i] why.lava = why.lava + 1 ` +
    `local q = s.find_non_colliding_position("${F}", t, 6, 1) ` +
    `if ok(q, true) then near = q break end end ` +
    `for r = 16, 160, 16 do for _, d in ipairs({{0, -1}, {1, 0}, {0, 1}, {-1, 0}, {1, -1}, {1, 1}, {-1, 1}, {-1, -1}}) do ` +
    `local q = s.find_non_colliding_position("${F}", {e.position.x + r * d[1], e.position.y + r * d[2]}, 6, 1) ` +
    `if not far and ok(q, false) then far = q end end end ` +
    `rcon.print(helpers.table_to_json({near = near or false, far = far or false, why = why}))`));
  assert.ok(spots.near && spots.far, `foundry spots by lava and away from it (${JSON.stringify(spots)})`);
  // Far first: how long it takes to freeze is how long the near one must stay warm.
  await place(spots.far);
  const start = Date.now();
  let far = await state(spots.far);
  while (!far.frozen && Date.now() - start < 30000) {
    await Bun.sleep(250);
    far = await state(spots.far);
  }
  const took = Date.now() - start;
  assert.ok(far.frozen && far.heaters === 0 && !far.ours, `a foundry far from lava gets no heater and freezes (${JSON.stringify(far)})`);
  await place(spots.near);
  await Bun.sleep(Math.max(took, 3000) + 2000);
  const near = await state(spots.near);
  assert.ok(near.placed && !near.frozen && near.heaters === 1 && near.ours,
    `a foundry within 4 tiles of lava gets Obsidiax's heater and stays warm (${JSON.stringify(near)} at ${JSON.stringify(spots.near)})`);
  // Observe doesn't list the hidden heater as a building.
  const seen = await tool("observe", { radius: 12 });
  assert.ok(seen.ok && !JSON.stringify(seen.result).includes(H), `observe leaves out ${H} (${text(seen)})`);
  // Gone without an event (destroyed by script): the heater left behind goes to the building rebuilt there.
  // Died (on_entity_died): its heater goes at once, and the rebuilt one gets a new one. Each checked after a
  // full round of the pack's tick (one entry a tick).
  const kill = async (how: string) => JSON.parse(await world.lua(ai +
    `local f = s.find_entities_filtered{name = "${F}", position = ${at(spots.near)}, radius = 1}[1] f.${how}() ` +
    `rcon.print(helpers.table_to_json({heaters = #s.find_entities_filtered{name = "${H}", position = ${at(spots.near)}, radius = 1}}))`));
  const rounds = async () => {
    const n = Number(await world.lua(ai + `rcon.print(storage.compat_obsidiax and #storage.compat_obsidiax.keys or 0)`));
    await Bun.sleep(Math.max(2000, ((n + 1) / 60) * 1000 * 2));
  };
  const destroyed = await kill("destroy");
  assert.equal(destroyed.heaters, 1, "a foundry destroyed by script leaves its heater until something happens");
  await place(spots.near);
  await rounds();
  const rebuilt = await state(spots.near);
  assert.ok(rebuilt.placed && !rebuilt.frozen && rebuilt.heaters === 1 && rebuilt.ours,
    `a foundry rebuilt where one was destroyed by script is heated (${JSON.stringify(rebuilt)})`);
  const died = await kill("die");
  assert.equal(died.heaters, 0, "a foundry that dies takes its heater with it (on_entity_died)");
  await place(spots.near);
  await rounds();
  const again = await state(spots.near);
  assert.ok(again.placed && !again.frozen && again.heaters === 1 && again.ours,
    `a foundry rebuilt where one died is heated (${JSON.stringify(again)})`);
  await tool("stop");
  const up = await tool("pick_up", { x: spots.near.x, y: spots.near.y });
  assert.ok(up.ok, `picking the warm foundry up starts (${text(up)})`);
  let gone = near;
  for (let i = 0; i < 80 && gone.placed; i++) {
    await Bun.sleep(250);
    gone = await state(spots.near);
  }
  assert.ok(!gone.placed && gone.heaters === 0, `its heater goes with it (${JSON.stringify(gone)})`);
  await tool("stop");
  return `lava heat: far foundry at (${spots.far.x},${spots.far.y}) froze in ${(took / 1000).toFixed(1)} s with no heater; ` +
    `near one at (${spots.near.x},${spots.near.y}) warm with its heater, still after being destroyed or dying and rebuilt; ` +
    `not in observe; heater removed on pickup`;
}

// Lignumis: a burner tower placed while holding only gold-stromatolite-seed counts only the cells on
// natural-gold-soil (made by script), and refuses ground without any, naming the tile; a farm goal on a tower
// standing there (placed by script with an inserter taking from it into a chest) uses that tower, inserter and
// chest; one of another force, or on ground the seed can't grow on, is refused.
// The plant hint (reach.plant_hint, tools' plant_note) on this surface: Gleba's yumako names its own seed and a tower that
// takes it (the seed comes from processing, not the fruit); on Nauvis wood, iron ore and coal (all drillable or plain
// trees) never get a "can't mine living things" farming hint that would send the engineer away from drills.
async function checkPlantHints(world: Awaited<ReturnType<typeof startPlanet>>, name: string) {
  const ai = `__ai-engineer__ local rec = storage.engineers[0] local e = rec.entity `;
  const hint = async (item: string) => JSON.parse(await world.lua(ai +
    `local R, S for k, v in pairs(package.loaded) do if k:find("scripts.reach") then R = v end if k:find("scripts.sources") then S = v end end ` +
    `local ctx = R.context(e.force, e.surface, e.position) local h = R.plant_hint(ctx, "${item}") ` +
    `rcon.print(helpers.table_to_json({text = h and S.plant_text("${item}", h) or false, seed = h and h.seed or false, tower = h and h.tower or false}))`));
  if (name === "gleba") {
    const y = await hint("yumako");
    assert.ok(y.text && y.seed === "yumako-seed" && /agricultural-tower/.test(y.tower), `yumako: its seed and a tower (${JSON.stringify(y)})`);
    assert.ok(/plant yumako-seed with a \S*agricultural-tower/.test(y.text) && !/never drills/i.test(y.text), `yumako's text (${y.text})`);
    return `plant hint: yumako -> ${y.seed} with ${y.tower}`;
  }
  for (const item of ["wood", "iron-ore", "coal", "stone"]) {
    const h = await hint(item);
    assert.ok(!h.text || !/drill/i.test(h.text) || /can't mine living things/.test(h.text) && item === "wood", `${item}'s hint (${JSON.stringify(h)})`);
  }
  assert.equal((await hint("iron-ore")).text, false, "a drillable deposit gets no plant hint");
  return "plant hint: nothing for drillable ore on Nauvis";
}

async function checkTowerSoil(world: Awaited<ReturnType<typeof startPlanet>>) {
  const T = "burner-agricultural-tower";
  const SEED = "gold-stromatolite-seed";
  const ai = `__ai-engineer__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface `;
  // Three spots 40 tiles apart, each a cleared 21x21 of grass; the first two with natural-gold-soil under 2 cells.
  const spots = JSON.parse(await world.lua(ai +
    `local out = {} for i = 1, 5 do local c = {x = math.floor(e.position.x) + 0.5 + 40 * i, y = math.floor(e.position.y) + 0.5} ` +
    `local area = {{c.x - 12, c.y - 12}, {c.x + 12, c.y + 12}} ` +
    `for _, x in pairs(s.find_entities_filtered{area = area}) do if x.type ~= "character" then x.destroy() end end ` +
    `local t = {} for x = c.x - 12, c.x + 12 do for y = c.y - 12, c.y + 12 do t[#t + 1] = {name = "grass-1", position = {x, y}} end end ` +
    `if i ~= 3 then for _, k in ipairs({3, 6}) do for dx = -1, 1 do for dy = -1, 1 do t[#t + 1] = {name = "natural-gold-soil", position = {c.x + k + dx, c.y + dy}} end end end end ` +
    `s.set_tiles(t) out[i] = c end ` +
    `local inv = e.get_main_inventory() for _, st in ipairs(inv.get_contents()) do if prototypes.item[st.name].plant_result then inv.remove{name = st.name, count = st.count} end end ` +
    `e.insert{name = "${T}", count = 1} e.insert{name = "${SEED}", count = 10} rcon.print(helpers.table_to_json(out))`));
  const tool = async (n: string, args: Record<string, unknown> = {}) => (await world.game.tool(n, args)) as any;
  const text = (r: any) => (r.ok ? JSON.stringify(r.result) : String(r.error));
  // Placing: only the gold soil's cells count for the held seed; none at all is refused with the tile named.
  const placed = await tool("place", { item: T, x: spots[0].x, y: spots[0].y });
  await tool("stop");
  assert.ok(placed.ok && /\(2 of \d+ cells plantable for gold-stromatolite-seed\)/.test(placed.result.started), `cells for the held seed only (${text(placed)})`);
  const bare = await tool("place", { item: T, x: spots[2].x, y: spots[2].y });
  await tool("stop");
  assert.ok(!bare.ok && /can be planted with gold-stromatolite-seed \(gold-stromatolite-plant needs natural-gold-soil/.test(bare.error),
    `no gold soil: refused naming the tile (${text(bare)})`);
  // A tower standing (by script), its inserter and chest; a farm goal on it uses them.
  const built = JSON.parse(await world.lua(ai +
    `local c = {x = ${spots[1].x}, y = ${spots[1].y}} local t = s.create_entity{name = "${T}", position = c, force = e.force} ` +
    `local ch = s.create_entity{name = "wooden-chest", position = {c.x, c.y - 3}, force = e.force} ` +
    // (Its targets are only set once it runs: checked by where it picks up and drops.)
    `local ins = s.create_entity{name = "burner-inserter", position = {c.x, c.y - 2}, direction = defines.direction.south, force = e.force} ` +
    `local ok = s.find_entities_filtered{position = ins.pickup_position}[1] == t and s.find_entities_filtered{position = ins.drop_position}[1] == ch ` +
    `s.create_entity{name = "${T}", position = {${spots[3].x}, ${spots[3].y}}, force = "enemy"} ` +
    `s.create_entity{name = "${T}", position = {${spots[4].x}, ${spots[4].y}}, force = e.force} ` +
    // (Product already in the chest and the tower's output: stock, not harvest.)
    `ch.insert{name = "moist-stromatolite-remnant", count = 20} t.get_inventory(defines.inventory.agricultural_tower_output).insert{name = "moist-stromatolite-remnant", count = 5} ` +
    `rcon.print(helpers.table_to_json({tower = t.position, linked = ok}))`));
  assert.ok(built.linked, `a script-placed inserter takes from the tower into the chest (${JSON.stringify(built)})`);
  const enemy = await tool("goal", { item: SEED, x: spots[3].x, y: spots[3].y });
  assert.ok(!enemy.ok && /isn't one you may use/.test(enemy.error), `another force's tower is refused (${text(enemy)})`);
  // Another owner's goal on a tower (a ledger entry by script) holds it.
  await world.lua(ai + `storage.goals[7] = {next = 2, list = {{id = "g1", surface = s.name, status = "ACTIVE", farm = {seed = "${SEED}", at = {x = ${spots[4].x}, y = ${spots[4].y}}}}}} rcon.print(1)`);
  const claimed = await tool("goal", { item: SEED, x: spots[4].x, y: spots[4].y });
  await world.lua(ai + `storage.goals[7] = nil rcon.print(1)`);
  assert.ok(!claimed.ok && /already farmed by another player's engineer/.test(claimed.error), `another owner's claim holds (${text(claimed)})`);
  const goal = await tool("goal", { item: SEED, x: built.tower.x, y: built.tower.y });
  assert.ok(goal.ok && goal.result.status === "ACTIVE" && /harvest into a chest/.test(goal.result.automated ?? "") && /furnaces/.test(goal.result.not_automated ?? ""),
    `a farm goal on the existing tower (${text(goal)})`);
  let site: any = null;
  for (let i = 0; i < 40 && !site?.existing; i++) {
    await Bun.sleep(250);
    site = JSON.parse(await world.lua(ai + `local g for _, x in ipairs(storage.goals[0].list) do if x.id == "${goal.result.id}" then g = x end end ` +
      `rcon.print(helpers.table_to_json(g.farm.site or {}))`));
  }
  assert.ok(site?.existing && site.reused && site.cells === 2 && site.tower.x === built.tower.x && site.chest.y === built.tower.y - 3,
    `the goal uses the standing tower, its inserter and chest, 2 cells for the seed (${JSON.stringify(site)})`);
  // The same tower for another seed is refused; the same seed again is the same goal.
  const other = await tool("goal", { item: "tree-seed", x: built.tower.x, y: built.tower.y });
  assert.ok(!other.ok && /already farms gold-stromatolite-seed/.test(other.error), `a second seed on a claimed tower is refused (${text(other)})`);
  const again = await tool("goal", { item: SEED, x: built.tower.x, y: built.tower.y });
  assert.ok(again.ok && again.result.id === goal.result.id && again.result.already_planned, `the same goal again (${text(again)})`);
  // The stock found there isn't harvest: after a few evaluations nothing is counted and the goal isn't complete.
  await Bun.sleep(3000);
  const farm = JSON.parse(await world.lua(ai + `local g for _, x in ipairs(storage.goals[0].list) do if x.id == "${goal.result.id}" then g = x end end ` +
    `rcon.print(helpers.table_to_json({status = g.status, harvested = g.farm.harvested, seen = g.farm.seen}))`));
  assert.ok(farm.status !== "COMPLETE" && farm.harvested === 0 && farm.seen >= 20, `stock isn't harvest (${JSON.stringify(farm)})`);
  // Items put into the farm's chest afterwards (by anyone) aren't harvest either: only what its tower mines
  // (on_tower_mined_plant) counts; the chest's stock is the delivery check alone.
  await world.lua(ai + `local ch = s.find_entities_filtered{name = "wooden-chest", position = {${built.tower.x}, ${built.tower.y - 3}}, radius = 0.6}[1] ` +
    `ch.insert{name = "${SEED}", count = 15} rcon.print(1)`);
  await Bun.sleep(3000);
  const deposited = JSON.parse(await world.lua(ai + `local g for _, x in ipairs(storage.goals[0].list) do if x.id == "${goal.result.id}" then g = x end end ` +
    `rcon.print(helpers.table_to_json({status = g.status, harvested = g.farm.harvested, delivered = g.farm.chest_max or 0}))`));
  assert.ok(deposited.status !== "COMPLETE" && deposited.harvested === 0,
    `a deposit into the farm chest isn't harvest (${JSON.stringify(deposited)})`);
  // A farm's tower is bound to it: one standing at its spot that the engineer didn't build isn't taken; the one
  // it built (farm.placed) is, and its harvest counts; a same-kind replacement isn't used or counted.
  const bound = JSON.parse(await world.lua(ai + `local FM for k, v in pairs(package.loaded) do if k:find("scripts.farm") then FM = v end end ` +
    `local c = {x = ${spots[2].x}, y = ${spots[2].y}} ` +
    `local g = {id = "gbind", surface = s.name, status = "ACTIVE", item = "moist-stromatolite-remnant", ` +
    `farm = {tower = "${T}", entity = "${T}", bind = true, harvested = 0, site = {tower = c}}} ` +
    `table.insert(storage.goals[0].list, g) local F = g.farm ` +
    `local t1 = s.create_entity{name = "${T}", position = c, force = e.force} ` +
    `local foreign = FM.tower_of(s, F, t1.position) == nil ` +
    `FM.placed(rec, t1) local bound = F.unit == t1.unit_number and F.force == e.force.name ` +
    `local buf = game.create_inventory(4) buf.insert{name = "moist-stromatolite-remnant", count = 3} FM.tower_mined({tower = t1, buffer = buf}) local h1 = F.harvested ` +
    `local p = t1.position t1.destroy() local t2 = s.create_entity{name = "${T}", position = p, force = e.force} ` +
    `local used, replaced = FM.tower_of(s, F, p) FM.tower_mined({tower = t2, buffer = buf}) local h2 = F.harvested buf.destroy() t2.destroy() ` +
    `for i, x in ipairs(storage.goals[0].list) do if x.id == "gbind" then table.remove(storage.goals[0].list, i) break end end ` +
    `rcon.print(helpers.table_to_json({foreign = foreign, bound = bound, h1 = h1, used = used ~= nil, replaced = replaced == true, h2 = h2}))`));
  assert.deepEqual(bound, { foreign: true, bound: true, h1: 3, used: false, replaced: true, h2: 3 }, `a farm's tower is bound to it (${JSON.stringify(bound)})`);
  // A farm from before towers were bound (no bind, no unit) binds only a tower that is the engineer's own build:
  // a foreign one at its spot blocks it until the goal is added again there (x, y).
  const legacy = JSON.parse(await world.lua(ai + `local FM for k, v in pairs(package.loaded) do if k:find("scripts.farm") then FM = v end end ` +
    `local c = {x = ${spots[2].x}, y = ${spots[2].y}} local F = {tower = "${T}", entity = "${T}", harvested = 0, site = {tower = c}} ` +
    `local t = s.create_entity{name = "${T}", position = c, force = e.force} ` +
    `local foreign, f2 = FM.tower_of(s, F, c, rec) local unbound = F.unit == nil ` +
    `rec.built = rec.built or {} rec.built[t.unit_number] = t local own = FM.tower_of(s, F, c, rec) ` +
    `local out = {foreign = foreign == nil and f2 == true, unbound = unbound, own = own == t and F.unit == t.unit_number} rec.built[t.unit_number] = nil t.destroy() ` +
    `rcon.print(helpers.table_to_json(out))`));
  assert.deepEqual(legacy, { foreign: true, unbound: true, own: true }, `a legacy farm binds only its own build (${JSON.stringify(legacy)})`);
  // Replaced (destroyed and rebuilt by script): the goal is blocked, not carried over to the new tower.
  await world.lua(ai + `local t = s.find_entities_filtered{name = "${T}", position = {${built.tower.x}, ${built.tower.y}}, radius = 0.6}[1] t.destroy() ` +
    `s.create_entity{name = "${T}", position = {${built.tower.x}, ${built.tower.y}}, force = "neutral"} rcon.print(1)`);
  let replaced: any = null;
  for (let i = 0; i < 40 && replaced?.status !== "BLOCKED"; i++) {
    await Bun.sleep(250);
    replaced = ((await tool("goal", { action: "status", id: goal.result.id })) as any).result;
  }
  assert.ok(replaced?.status === "BLOCKED" && /replaced/.test(JSON.stringify(replaced)), `a replaced tower blocks the goal (${JSON.stringify(replaced)})`);
  await tool("goal", { action: "cancel", id: goal.result.id });
  // A bare tower (no inserter or chest): a new inserter and the farm chest 2 tiles out are laid out beside it.
  const bareGoal = await tool("goal", { item: SEED, x: spots[4].x, y: spots[4].y });
  assert.ok(bareGoal.ok && bareGoal.result.status === "ACTIVE", `a farm goal on a bare tower (${text(bareGoal)})`);
  let bareSite: any = null;
  for (let i = 0; i < 40 && !bareSite?.existing; i++) {
    await Bun.sleep(250);
    bareSite = JSON.parse(await world.lua(ai + `local g for _, x in ipairs(storage.goals[0].list) do if x.id == "${bareGoal.result.id}" then g = x end end ` +
      `rcon.print(helpers.table_to_json({site = g.farm.site or false, status = g.status, reason = g.reason or false}))`)).site || null;
  }
  assert.ok(bareSite?.existing && !bareSite.reused && bareSite.chest && bareSite.inserter, `a bare tower gets an inserter and chest laid out (${JSON.stringify(bareSite)})`);
  await tool("goal", { action: "cancel", id: bareGoal.result.id });
  await tool("stop");
  // Plant-sourced items (gold-ore: gold-bacteria spoil from gold-stromatolite-plant): the real path, never drills.
  const goldGoal = await tool("goal", { item: "gold-ore" });
  const goldText = text(goldGoal);
  assert.ok(/gold-stromatolite/.test(goldText) && /gold-stromatolite-seed/.test(goldText) && /agricultural-tower/.test(goldText) && !/builds drills/.test(goldText),
    `goal for a plant-sourced ore names the plant, seed and tower, no drills (${goldText})`);
  const goldFind = await tool("find", { name: "gold-ore" });
  assert.ok(/gold-stromatolite/.test(text(goldFind)) && /tree \(living: harvest by mine/.test(text(goldFind)) && /can.t mine living things/.test(text(goldFind)),
    `find says its results are plants and the path (${text(goldFind)})`);
  const goldRecipes = await tool("recipes", { item: "gold-ore" });
  assert.ok(/gold-stromatolite-seed/.test(text(goldRecipes)) && /can.t mine living things/.test(text(goldRecipes)), `recipes gives the same path (${text(goldRecipes)})`);
  assert.ok(/gold-stromatolite-seed/.test(text(goldFind)) && /plant_path/.test(JSON.stringify(goldGoal.result ?? {})) || !goldGoal.ok,
    `goal carries the path (${goldText})`);
  const onPlant = JSON.parse(await world.lua(ai + `local c = {x = ${spots[2].x} + 6, y = ${spots[2].y} + 6} ` +
    `s.create_entity{name = "gold-stromatolite", position = c} e.insert{name = "burner-mining-drill", count = 1} rcon.print(helpers.table_to_json(c))`));
  const drill = await tool("place", { item: "burner-mining-drill", x: onPlant.x, y: onPlant.y });
  assert.ok(!drill.ok && /That's a gold-stromatolite, not an ore patch/.test(drill.error) && /mine/.test(drill.error),
    `a drill on a plant says it's a plant (${text(drill)})`);
  return `plants: gold-ore's path named, find flags plants, a drill on a plant refused; tower soil: place counts 2 gold-soil cells for ${SEED}, bare ground refused naming natural-gold-soil; ` +
    `farm goal ${goal.result.id} on the tower at (${built.tower.x},${built.tower.y}) reuses its inserter and chest; another force's refused`;
}

// The seed loop on a standing burner tower: a farm goal of tree-seed builds the assembler, the filtered arms and the
// peat feeders, and is COMPLETE only once a seed made from the tower's own wood has gone back into it. Growth is
// hurried by script; nothing else is put into the machines by the test.
// `late`: the farm is sited while the seed recipe is disabled (a plain farm), then the recipe is enabled and the loop
// is added around the standing harvest arm and chest; ends once it's built.
async function checkSeedLoop(world: Awaited<ReturnType<typeof startPlanet>>, late = false) {
  const T = "burner-agricultural-tower";
  const ai = `__ai-engineer__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface `;
  const GIVE = { "burner-assembling-machine": 1, "burner-inserter": 12, "wooden-chest": 8, peat: 200, "tree-seed": 2 };
  const give = Object.entries(GIVE).map(([n, c]) => `["${n}"] = ${c}`).join(", ");
  const tool = async (n: string, args: Record<string, unknown> = {}) => (await world.game.tool(n, args)) as any;
  const start = JSON.parse(await world.lua(ai +
    `local c = {x = math.floor(e.position.x) + 0.5, y = math.floor(e.position.y) + 40.5} ` +
    `for _, x in pairs(s.find_entities_filtered{area = {{c.x - 12, c.y - 12}, {c.x + 12, c.y + 12}}}) do if x.type ~= "character" then x.destroy() end end ` +
    `local t = {} for x = c.x - 12, c.x + 12 do for y = c.y - 12, c.y + 12 do t[#t + 1] = {name = "grass-1", position = {x, y}} end end s.set_tiles(t) ` +
    `for _, r in ipairs({"tree-seed", "burner-inserter", "wooden-chest", "burner-assembling-machine"}) do e.force.recipes[r].enabled = true end local had = {} ` +
    `for n, k in pairs({${give}}) do had[n] = e.get_item_count(n) e.insert{name = n, count = k} end ` +
    `e.force.recipes["tree-seed"].enabled = ${!late} ` +
    `local tower = s.create_entity{name = "${T}", position = c, force = e.force} ` +
    `rcon.print(helpers.table_to_json({tower = tower.position, had = had}))`));
  const goal = await tool("goal", { item: "tree-seed", x: start.tower.x, y: start.tower.y });
  assert.ok(goal.ok && goal.result.status === "ACTIVE" && goal.result.item === "wood", `a wood farm on the standing tower (${JSON.stringify(goal)})`);
  const status = async () => (await tool("goal", { action: "status", id: goal.result.id })).result;
  await world.lua("game.speed = 10 rcon.print(1)");
  let st: any;
  const wait = async (what: string, done: (s: any) => boolean, hurry = false) => {
    for (let i = 0; i < 240; i++) {
      if (hurry) await world.lua(ai + `for _, p in pairs(s.find_entities_filtered{name = "tree-plant", position = {${start.tower.x}, ${start.tower.y}}, radius = 11}) do ` +
        `if p.tick_grown > game.tick + 60 then p.tick_grown = game.tick + 60 end end rcon.print(1)`);
      st = await status();
      if (done(st)) return;
      await Bun.sleep(250);
    }
    assert.fail(`${what} (${JSON.stringify(st)})`);
  };
  if (late) {
    const G = `local g for _, x in ipairs(storage.goals[0].list) do if x.id == "${goal.result.id}" then g = x end end local F = g.farm `;
    let plain = false;
    for (let i = 0; i < 240 && !plain; i++) {
      await Bun.sleep(250);
      plain = (await world.lua(ai + G + `local S = F.site rcon.print(tostring(S ~= nil ` +
        `and s.count_entities_filtered{name = "burner-inserter", position = S.inserter, radius = 0.5} == 1 ` +
        `and s.count_entities_filtered{name = "wooden-chest", position = S.chest, radius = 0.5} == 1))`)).trim() === "true";
    }
    st = await status();
    assert.ok(plain && !st.seed_loop, `a plain farm without the seed recipe (${JSON.stringify(st)})`);
    // (As a farm that had completed before the recipe came.)
    await world.lua(ai + G + `g.status = "COMPLETE" e.force.recipes["tree-seed"].enabled = true ` +
      `for k, v in pairs(package.loaded) do if k:find("scripts.farm") then v.research_changed(e.force) end end rcon.print(1)`);
  }
  await wait("the seed loop is built", (s) => s.seed_loop?.built === true);
  assert.ok(st.seed_loop.planned && st.seed_loop.seed_returned === 0 && st.status === "ACTIVE", `built is not complete (${JSON.stringify(st)})`);
  // Every arm picks up from and drops into what it should, filtered.
  const wired = JSON.parse(await world.lua(ai +
    `local g for _, x in ipairs(storage.goals[0].list) do if x.id == "${goal.result.id}" then g = x end end ` +
    `local F = g.farm local E = {tower = s.find_entities_filtered{name = "${T}", position = F.site.tower, radius = 0.5}[1]} ` +
    `for _, p in ipairs(F.loop.parts) do E[p.role] = s.find_entities_filtered{name = prototypes.item[p.item].place_result.name, position = p.position, radius = 0.5}[1] end ` +
    `E.harvest = E.harvest or s.find_entities_filtered{name = "burner-inserter", position = F.site.inserter, radius = 0.5}[1] ` +
    `E["harvest-chest"] = E["harvest-chest"] or s.find_entities_filtered{name = "wooden-chest", position = F.site.chest, radius = 0.5}[1] ` +
    `local function on(q, x) local b = x.bounding_box return q.x >= b.left_top.x - 0.2 and q.x <= b.right_bottom.x + 0.2 and q.y >= b.left_top.y - 0.2 and q.y <= b.right_bottom.y + 0.2 end ` +
    // (A harvest arm already standing keeps its own filter: none here.)
    `local links = {harvest = {"tower", "harvest-chest", ${late ? "nil" : `"wood"`}}, wood = {"tower", "assembler", "wood"}, seed = {"assembler", "tower", "tree-seed"}} ` +
    `for _, n in ipairs({"tower", "assembler", "wood", "seed", "harvest"}) do links["fuel-" .. n] = {"fuel-" .. n .. "-chest", n, "peat"} end ` +
    `local bad, n = {}, 0 for role, l in pairs(links) do local a = E[role] n = n + 1 ` +
    `local f = a and a.get_filter(1) local name = f and (type(f) == "string" and f or f.name) ` +
    `if not (a and on(a.pickup_position, E[l[1]]) and on(a.drop_position, E[l[2]]) and name == l[3]) then bad[#bad + 1] = role .. " " .. tostring(name) end end ` +
    `rcon.print(helpers.table_to_json({n = n, bad = bad, recipe = E.assembler.get_recipe().name}))`));
  assert.ok(wired.n === 8 && Object.keys(wired.bad).length === 0 && wired.recipe === "tree-seed", `the circuit's arms (${JSON.stringify(wired)})`);
  if (!late) {
    await wait("a crafted seed returns to the tower and wood is exported", (s) => s.status === "COMPLETE", true);
    assert.ok(st.seed_loop.harvested > 0 && st.seed_loop.seed_crafted > 0 && st.seed_loop.seed_returned > 0 && st.seed_loop.wood_exported > 0,
      `staged evidence (${JSON.stringify(st)})`);
  }
  await tool("goal", { action: "cancel", id: goal.result.id });
  await tool("stop");
  const had = Object.keys(GIVE).map((n) => `["${n}"] = ${start.had[n]}`).join(", ");
  await world.lua(ai + `game.speed = 1 for _, x in pairs(s.find_entities_filtered{position = {${start.tower.x}, ${start.tower.y}}, radius = 12}) do if x.type ~= "character" then x.destroy() end end ` +
    `for n, k in pairs({${had}}) do local extra = e.get_item_count(n) - k if extra > 0 then e.remove_item{name = n, count = extra} end end rcon.print(1)`);
  if (late) return "seed loop added to a plain farm once its recipe was enabled";
  return `seed loop: ${st.seed_loop.seed_returned} crafted seed(s) back in the tower, ${st.seed_loop.wood_exported} wood exported`;
}

// Gleba (Nauvis has no tower without Space Age): a vanilla agricultural tower by home (placed by script): the planners' spot checks keep production
// buildings and storage chests out of its planting area (stash's chest spot, the hand furnace's spot, util.can_build).
async function checkTowerPlanners(world: Awaited<ReturnType<typeof startPlanet>>) {
  const r = JSON.parse(await world.lua(`__ai-engineer__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface ` +
    `local A, ST, SI, U for k, v in pairs(package.loaded) do if k:find("scripts.autopilot") then A = v elseif k:find("scripts.stash") then ST = v ` +
    `elseif k:find("scripts.site") then SI = v elseif k:find("scripts.util") then U = v end end ` +
    `local st = A.H.state(rec) local home = st.home or e.position ` +
    `local p = s.find_non_colliding_position("agricultural-tower", {home.x + 4, home.y}, 20, 1, true) ` +
    `local t = s.create_entity{name = "agricultural-tower", position = p, force = e.force} local box = SI.tower_box(t.prototype, t.position) ` +
    `local function inside(q, h) return q and q.x + h > box.left_top.x and q.x - h < box.right_bottom.x and q.y + h > box.left_top.y and q.y - h < box.right_bottom.y end ` +
    `local chest = ST.spot(rec, st, A.H, {}) local furnace = A.hand_spot(rec, "stone-furnace") ` +
    `rcon.print(helpers.table_to_json({box = box, chest = chest or false, furnace = furnace or false, chest_in = inside(chest, 0.5), furnace_in = inside(furnace, 1), ` +
    `can = U.can_build(s, e.force, "stone-furnace", {x = t.position.x + 3, y = t.position.y + 3}, 0)})) t.destroy()`));
  assert.ok(r.chest && r.furnace && !r.chest_in && !r.furnace_in && r.can === false,
    `planners keep out of the tower's planting area (${JSON.stringify(r)})`);
  return `tower planners: stash chest at (${r.chest.x},${r.chest.y}), hand furnace at (${r.furnace.x},${r.furnace.y}), both outside ${JSON.stringify(r.box)}`;
}

// Run last (it removes plants and researches): the brief keeps the same bytes with every plant near home gone
// (Obsidiax's starter rock plants), after research, and with the static cache rebuilt.
async function checkBriefStable(world: Awaited<ReturnType<typeof startPlanet>>, brief: string) {
  const home = (await world.game.world()).world.center as { x: number; y: number };
  const plants = await world.lua(
    `local n = 0 for _, e in pairs(game.surfaces["${world.surface}"].find_entities_filtered{position = {${home.x}, ${home.y}}, radius = 256, type = "plant"}) do e.destroy() n = n + 1 end rcon.print(n)`,
  );
  const noPlants = (await world.game.world()).brief;
  const researched = await world.lua(
    `local f = game.forces.player local names = {} for n, t in pairs(f.technologies) do if t.enabled and not t.researched then names[#names + 1] = n end end ` +
      `table.sort(names) if names[1] then f.technologies[names[1]].researched = true end rcon.print(names[1] or "none")`,
  );
  const afterResearch = (await world.game.world()).brief;
  await world.lua(`__ai-engineer__ storage.world_static = {} rcon.print(1)`);
  const rebuilt = (await world.game.world()).brief;
  assert.equal(noPlants, brief, `the same brief with ${plants} plants near home removed`);
  assert.equal(afterResearch, brief, `the same brief after researching ${researched}`);
  assert.equal(rebuilt, brief, "the same brief with the static cache rebuilt");
  return `brief unchanged with ${plants} plants removed, after researching ${researched} and with the static cache rebuilt`;
}

// Keep-busy anywhere, steps 1-2 (docs/plans/keep-busy-anywhere.md): the pure selector (milestones.lua `choose`)
// against table fixtures, then the planet's first intent from the real frontier (before anything is
// researched), and keep-busy on: off Nauvis the engineer idles saying that intent, starting no vanilla step.
const MILESTONE_FIXTURES = `
local function t(tech, extra) local x = {tech = tech, type = "craft-item", target = "thing", ok = true} for k, v in pairs(extra or {}) do x[k] = v end return x end
local function l(tech, packs, extra) local x = {tech = tech, packs = packs, units = 10, time = 5} for k, v in pairs(extra or {}) do x[k] = v end return x end
local out = {}
local function check(name, got, want) if got ~= want then out[#out + 1] = name .. ": got " .. tostring(got) .. ", want " .. tostring(want) end end
local snap = {tick = 0, triggers = {t("b-tech"), t("a-tech", {type = "mine-entity", target = "rock"})}, labs = {l("lab-tech", {"red"})}}
local first = C(snap).key
for i = 1, 5 do check("deterministic " .. i, C(snap).key, first) end
check("triggers by name", first, "trigger:a-tech")
check("higher tier trigger first", C({triggers = {t("a-tech"), t("z-tech", {tier = 2})}}).key, "trigger:z-tech")
local wood = {automated = {wood = true}, labs = {l("basic-gun-turret", {"wood"}, {units = 5}), l("burner-automation", {"wood"}, {units = 50, tier = 2, to_goal = 2500})}}
check("tier 2 before a cheaper tier 0", C(wood).key, "research:burner-automation")
wood.automated = {}
check("automate text names the tier-2 tech", C(wood).text, "automate wood -> burner-automation")
check("tier 1 nearest the goal", C({labs = {l("far", {"red"}, {tier = 1, to_goal = 900}), l("near", {"red"}, {tier = 1, to_goal = 300, units = 99}), l("z", {"red"}, {tier = 0, units = 1})}}).text, "automate red -> near")
check("tier before fewest packs", C({automated = {red = true}, labs = {l("a", {"red"}), l("b", {"green", "red"}, {tier = 1})}}).key, "automate:green")
check("keeps current", C({current = "trigger:b-tech", triggers = {t("a-tech"), t("b-tech")}}).key, "trigger:b-tech")
check("current gone", C({current = "trigger:gone", triggers = {t("a-tech")}}).key, "trigger:a-tech")
check("local before import", C({triggers = {t("a-tech", {ok = false, needs = {"coal"}}), t("z-tech")}}).key, "trigger:z-tech")
check("local lab before import", C({triggers = {t("a-tech", {ok = false, needs = {"coal"}})}, labs = {l("z-lab", {"red"})}}).key, "automate:red")
check("import when nothing local", C({triggers = {t("a-tech", {ok = false, needs = {"coal"}})}, labs = {l("b-lab", {"red"}, {needs = {"iron-ore"}})}}).text, "import coal -> a-tech")
local grow = C({tick = 600, triggers = {t("a-tech", {type = "mine-entity", target = "rock-plant", ready_at = 1800})}})
check("grow-wait chosen", grow.key, "trigger:a-tech")
check("grow-wait text", MS.text(grow, 600), "mine rock-plant -> a-tech (grown in 20 s)")
check("grow-wait counts down", MS.text(grow, 1200), "mine rock-plant -> a-tech (grown in 10 s)")
check("grown text", MS.text(grow, 1800), "mine rock-plant -> a-tech")
check("grow-wait kept", C({tick = 700, current = "trigger:b-tech", triggers = {t("a-tech"), t("b-tech", {ready_at = 1800})}}).key, "trigger:b-tech")
check("skips hidden, travel, unsupported", C({triggers = {t("a", {hidden = true}), t("b", {travel = true}), t("c", {type = "send-item-to-orbit"}), t("d", {ok = false})}}).key, "idle")
local shared = {labs = {l("one", {"green", "red"}), l("two", {"red"}, {units = 50})}}
check("fewest missing packs", C(shared).key, "automate:red")
shared.automated = {red = true}
check("shared pack once", C(shared).key, "research:two")
shared.current = "automate:red"
shared.automated = {}
check("keeps the pack", C(shared).key, "automate:red")
check("cheapest", C({labs = {l("b", {"red"}, {units = 5}), l("a", {"red"}, {units = 50})}}).text, "automate red -> b")
check("idle", C({}).kind, "idle")
local imp = {current = "import:a-tech", triggers = {t("a-tech", {ok = false, needs = {"coal"}})}}
check("import kept while nothing local", C(imp).key, "import:a-tech")
imp.triggers[2] = t("z-tech")
check("import yields to a new local trigger", C(imp).key, "trigger:z-tech")
imp.triggers[2] = nil imp.labs = {l("z-lab", {"red"})}
check("import yields to a new local lab", C(imp).key, "automate:red")
check("import kept among imports", C({current = "import:z", triggers = {t("a", {ok = false, needs = {"x"}}), t("z", {ok = false, needs = {"y"}})}}).key, "import:z")
check("skipped", C({skip = {["trigger:a-tech"] = {why = "no"}}, triggers = {t("a-tech"), t("b-tech")}}).key, "trigger:b-tech")
local sc, sr = {}, 0
local function sread() sr = sr + 1 return {triggers = {t("a"), t("b"), t("c")}} end
N(sc, "k", "1|", 0, sread)
check("skip told first", MS.skip(sc, "trigger:a", "can't"), true)
local after, read_again = N(sc, "k", "1|", 10, sread)
check("skip chooses from the cached list", after.key, "trigger:b") check("skip doesn't read", read_again, false) check("one read", sr, 1)
MS.skip(sc, "trigger:b", "no", true)
check("second skip, cached", N(sc, "k", "1|", 20, sread).key, "trigger:c") check("still one read", sr, 1)
check("skip cleared on new goals", N(sc, "k", "1|g", 30, sread).key, "trigger:c")
check("sticky skip kept while research is the same", N(sc, "k", "1|g2", 40, function() return {triggers = {t("b")}} end).kind, "idle")
check("sticky skip cleared once research changed", N(sc, "k", "2|g2", 50, function() return {triggers = {t("b")}} end).key, "trigger:b")
check("same reason not told again", MS.skip(sc, "trigger:a", "can't"), false)
check("new reason told", MS.skip(sc, "trigger:a", "other"), true)
local reads, cache = 0, {}
local function read() reads = reads + 1 return {} end
local i1 = N(cache, "k", "1", 0, read) local i2, again = N(cache, "k", "1", 60, read)
check("idle once", reads, 1) check("idle cached", again, false) check("idle kind", i2.kind, "idle")
N(cache, "k", "2", 120, read) check("rev reads again", reads, 2)
N(cache, "k", "2", 120 + MS.REFRESH_TICKS, read) check("refresh reads again", reads, 3)
local wc, wr = {}, 0
local function wread() wr = wr + 1 return {triggers = {t("a", {ready_at = 300})}} end
N(wc, "k", "1", 0, wread) N(wc, "k", "1", 100, wread) N(wc, "k", "1", 300, wread)
check("grown reads again", wr, 2)
local fake = {name = "fixture-surface", index = 9999}
local rr = MS.record(99, fake)
local q = {items = {"coal"}, fluids = {"water"}, count = 14, planets = {"nauvis"}, what = "stone-brick"}
check("request new", MS.request(rr, "k", q), "new")
check("request same not told", MS.request(rr, "k", q), false)
check("request text", MS.request_text(rr.requests.k), "bring 14 coal, water (fluid) (found on nauvis) for stone-brick")
local asked = {}
local function held(n) asked[#asked + 1] = n return n == "coal" and 14 or 0 end
check("not delivered", #MS.delivered(rr, function() return 5 end, 0), 0)
check("delivered", MS.delivered(rr, held, 0)[1], "k")
check("held asked for items only", table.concat(asked, ","), "coal")
check("delivered kept, marked", rr.requests.k.delivered, 0)
check("not delivered twice in a research revision", #MS.delivered(rr, held, 0), 0)
check("same request after delivery: still", MS.request(rr, "k", q), "still")
check("still blocked: not got", MS.after(rr, "k", q, held), nil)
check("got once", MS.after(rr, "k", nil, held), "got")
check("got only once", MS.after(rr, "k", nil, held), nil)
MS.request(rr, "r", {items = {"stone"}, count = 3, what = "y"})
check("went on without it: resolved", MS.after(rr, "r", nil, held), "resolved")
check("same request later not told again", MS.request(rr, "k", q), false)
check("fluid only never delivered", (function() MS.request(rr, "f", {fluids = {"water"}, what = "x"}) return #MS.delivered(rr, held, 0) end)(), 0)
MS.request(rr, "k", q) MS.delivered(rr, held, 0)
check("reopened by research", MS.reopen_all(rr), true)
check("delivery mark dropped", rr.requests.k.delivered, nil)
check("another surface's record", MS.record_of(99, {name = "elsewhere"}), nil)
MS.set_state(rr, "needs_owner", "a", 1) MS.set_state(rr, "needs_owner", "b", 2)
check("one transition per state change", #rr.transitions, 1)
check("lines", MS.lines(rr, 0)[1], "state: needs_owner (b)")
MS.forget(99, true) check("retry keeps the record", MS.record_of(99, fake) ~= nil, true) check("retry reopens requests", next(MS.record_of(99, fake).requests), nil)
MS.forget_surface(9999) check("surface deleted", MS.record_of(99, fake), nil)
MS.forget(99) check("forgotten", MS.record_of(99, fake), nil)
rcon.print(#out == 0 and "ok" or table.concat(out, "; "))`;
const FIRST_INTENT: Partial<Record<PlanetName, RegExp>> = {
  lignumis: /^craft lumber -> wood-science-pack$/,
  obsidiax: /^mine [a-z-]*rock[a-z-]* -> obsidiax-welcome( \(grown in \d+ s\))?$/,
  fulgora: /^mine fulgoran-ruin-vault -> recycling$/,
  gleba: /^\w+ \S+ -> \S+/,
  "gleba-reborn": /^\w+ \S+ -> \S+/,
};
async function checkMilestones(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const mod = `__ai-engineer__ local MS for k, v in pairs(package.loaded) do if k:find("scripts.milestones") then MS = v end end local C, N = MS.choose, MS.next `;
  const fixtures = await world.lua(mod + MILESTONE_FIXTURES.replace(/\n/g, " "));
  assert.equal(fixtures, "ok", `selector fixtures: ${fixtures}`);
  const raw = await world.lua(mod + `local rec = storage.engineers[0] local e = rec.entity ` +
    `local W for k, v in pairs(package.loaded) do if k:find("scripts.world") then W = v end end ` +
    `local f = W.frontier_facts(e.force, e.surface, e.position) local i = MS.choose({tick = game.tick, triggers = f.triggers, labs = f.labs}) i.shown = MS.text(i, game.tick) ` +
    `local tr = {} for _, x in ipairs(f.triggers) do tr[#tr + 1] = x.tech .. (x.ok and "" or x.needs and " (import)" or " (no)") end ` +
    `rcon.print(helpers.table_to_json({text = i.shown, kind = i.kind, tech = i.tech or "", triggers = table.concat(tr, ", "), labs = #f.labs}))`);
  if (!raw.startsWith("{")) throw new Error(`frontier: ${raw}`);
  const first = JSON.parse(raw) as { text: string; kind: string; tech: string; triggers: string; labs: number };
  const want = FIRST_INTENT[name];
  if (want) assert.match(first.text, want, `${name}'s first intent (ready triggers: ${first.triggers}; ${first.labs} lab techs)`);
  // Keep-busy on: off Nauvis the status names the intent and no job starts. (Nauvis: only its route here;
  // test:autopilot runs its build order.)
  if (name === "nauvis") {
    const route = await world.lua(`__ai-engineer__ local A for k, v in pairs(package.loaded) do if k:find("scripts.autopilot") then A = v end end ` +
      `rcon.print(A.route(storage.engineers[0]))`);
    assert.equal(route, "vanilla", "Nauvis keeps the vanilla build order");
    return `milestones: fixtures ok; first intent: ${first.text} (${first.kind}); route ${route}`;
  }
  // (What keep-busy does is undone after: its job cancelled, crafts cancelled, the inventory put back.)
  const inv = `local inv = storage.engineers[0].entity.get_main_inventory() `;
  const held = await world.lua(`__ai-engineer__ ${inv} rcon.print(helpers.table_to_json(inv.get_contents()))`);
  await world.game.testKeepBusy(true);
  let doing = "";
  let job = "";
  for (let i = 0; i < 40; i++) {
    const out = JSON.parse(await world.lua(`__ai-engineer__ local rec = storage.engineers[0] local s = rec.auto or {} ` +
      `rcon.print(helpers.table_to_json({doing = s.status or "", route = s.route or "", job = rec.job and rec.job.describe or ""}))`)) as
      { doing: string; route: string; job: string };
    doing = out.doing;
    job = out.job;
    if (out.route && (doing || job)) {
      assert.equal(out.route, "general", `${name}'s route`);
      break;
    }
    await Bun.sleep(500);
  }
  // Observe shows the milestone record off Nauvis (no vanilla preview), and poll says keep-busy's state.
  const seen = (await world.game.tool("observe", { radius: 8 })) as any;
  const bo = seen.result?.engineer?.build_order;
  const poll = (await world.game.poll(0)) as any;
  await world.game.testKeepBusy(false);
  assert.ok(Array.isArray(bo?.base_progress) && /^state: /.test(bo.base_progress[0]) && !JSON.stringify(bo).includes("iron drill/furnace"),
    `${name}: observe's base_progress is the milestone record (${JSON.stringify(bo)})`);
  assert.ok(["working", "waiting"].includes(poll.keep_busy_state) && poll.autopilot === true, `${name}: poll says keep-busy works (${poll.keep_busy_state}, ${poll.autopilot})`);
  await world.lua(`__ai-engineer__ local rec = storage.engineers[0] local e = rec.entity ` +
    `while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = e.crafting_queue[1].count} end rec.queued = nil ` +
    `${inv} inv.clear() for _, it in pairs(helpers.json_to_table('${held}') or {}) do inv.insert{name = it.name, count = it.count, quality = it.quality} end ` +
    `rec.auto = nil storage.milestones = nil storage.trigger_progress = nil rcon.print(1)`);
  // Off Nauvis keep-busy carries the intent out: a job toward its technology, or a status saying it and what it waits for.
  const said = `${doing} ${job}`;
  assert.ok(said.includes(first.tech) && (job !== "" || doing.startsWith("keep-busy here: ")),
    `${name}: keep-busy works on its first intent ${first.text} (status "${doing}", job "${job || "none"}")`);
  assert.ok(!/drill and furnace|coal loop|steam|main bus|execution comes next/.test(said), `${name}: no vanilla step, no placeholder (${said})`);
  return `milestones: fixtures ok; first intent: ${first.text} (${first.kind}); keep-busy: ${job ? `job "${job}"` : doing}`;
}

// Step 3: the trigger executor (unlock.lua) on real triggers, each job run to its end at speed 20. Lignumis:
// wood-science-pack's "craft 10 lumber" with 7 already credited crafts only the 3 left, then is researched once.
// Fulgora: recycling's vault (many, varying drops) mined as one target, researched by the game itself and not
// credited again by us; oil-processing's offshore pump built at a legal shore spot by a real place job, then
// researched once (the game doesn't count scripted placement); a trigger kind the engineer doesn't do says so.
async function checkTriggerExec(name: PlanetName, world: Awaited<ReturnType<typeof startPlanet>>) {
  const pre = `__ai-engineer__ local U, A, J for k, v in pairs(package.loaded) do if k:find("scripts.unlock") then U = v ` +
    `elseif k:find("scripts.autopilot") then A = v elseif k:find("scripts.jobs") then J = v end end ` +
    `local rec = storage.engineers[0] local e = rec.entity local f = e.force `;
  const count = (tech: string) => `(function() local n = 0 for _, x in ipairs(rec.unlocked or {}) do if x == "${tech}" then n = n + 1 end end return n end)()`;
  const advance = async (tech: string, setup = "") => JSON.parse(await world.lua(pre + setup +
    `local a, why, code = U.advance(rec, {}, f.technologies["${tech}"], A.H) if a then J.start(rec, a.kind, a.args) end ` +
    `local q = e.crafting_queue_size > 0 and e.crafting_queue[1] or nil ` +
    `rcon.print(helpers.table_to_json({kind = a and a.kind or "", args = a and a.args or {}, why = why or "", code = code or "", ` +
    `craft = q and (q.recipe .. " x" .. q.count) or ""}))`)) as { kind: string; args: any; why: string; code: string; craft: string };
  const until = async (cond: string, what: string) => {
    await world.lua("game.speed = 20");
    try {
      for (let i = 0; i < 120; i++) {
        if ((await world.lua(pre + `rcon.print(tostring(${cond}))`)) === "true") return;
        await Bun.sleep(500);
      }
      throw new Error(`${what}: not done (${await world.lua(pre + `rcon.print((rec.job and rec.job.describe or "no job") .. " / queue " .. e.crafting_queue_size)`)})`);
    } finally {
      await world.lua("game.speed = 1");
    }
  };
  const out: string[] = [];
  if (name === "nauvis") {
    // A mine trigger on a resource tile (one isn't gone after a mining): the job ends at its first ore.
    const stub = `{name = "ore-probe", prototype = {research_trigger = {type = "mine-entity", entities = {"iron-ore"}}}}`;
    const r = JSON.parse(await world.lua(pre + `local before = e.get_item_count("iron-ore") storage.ore_probe = before ` +
      `local a, why, code = U.advance(rec, {}, ${stub}, A.H) if a then J.start(rec, a.kind, a.args) end ` +
      `rcon.print(helpers.table_to_json({kind = a and a.kind or "", args = a and a.args or {}, why = why or "", code = code or ""}))`));
    assert.ok(r.kind === "mine" && r.args.count === 1 && r.args.targets === undefined, `a resource is mined for one product (${JSON.stringify(r)})`);
    await until(`rec.job == nil`, "mining one iron ore");
    const got = Number(await world.lua(pre + `rcon.print(e.get_item_count("iron-ore") - storage.ore_probe)`));
    assert.ok(got >= 1 && got <= 2, `the job ended after its first ore (${got})`);
    out.push(`resource trigger: ended after ${got} iron-ore`);
  }
  if (name === "lignumis") {
    const T = "wood-science-pack";
    const a = await advance(T, `f.technologies["burner-automation"].researched = false f.technologies["${T}"].researched = false rec.unlocked = nil e.insert{name = "wood", count = 50} ` +
      `storage.trigger_progress = {["player/${T}"] = 7} rec.queued = nil `);
    const per = Number(await world.lua(pre + `local n = 0 for _, p in ipairs(prototypes.recipe["lumber"].products) do if p.name == "lumber" then n = n + (p.amount or 1) end end rcon.print(n)`));
    assert.equal(a.craft, `lumber x${Math.ceil(3 / per)}`, `only the 3 lumber left are crafted (${JSON.stringify(a)})`);
    await until(`f.technologies["${T}"].researched and e.crafting_queue_size == 0`, `${T} by crafting`);
    const after = JSON.parse(await world.lua(pre + `rcon.print(helpers.table_to_json({n = ${count(T)}, left = (storage.trigger_progress or {})["player/${T}"] or 0}))`));
    assert.deepEqual(after, { n: 1, left: 0 }, `${T} credited once, progress cleared (${JSON.stringify(after)})`);
    out.push(`${T}: 7 of 10 credited, ${a.craft} crafted, researched once`);
    // The next choice: burner-automation (it unlocks the first assembler kind here) or its path, never a
    // cheaper military one.
    const next = JSON.parse(await world.lua(pre + `local MS, W for k, v in pairs(package.loaded) do if k:find("scripts.milestones") then MS = v elseif k:find("scripts.world") then W = v end end ` +
      `local fx = W.frontier_facts(f, e.surface, e.position) local i = MS.choose({tick = game.tick, triggers = fx.triggers, labs = fx.labs}) ` +
      `local tiers = {} for _, l in ipairs(fx.labs) do tiers[#tiers + 1] = l.tech .. "=" .. l.tier end ` +
      `rcon.print(helpers.table_to_json({tech = i.tech or "", text = i.text, tiers = table.concat(tiers, " ")}))`));
    assert.equal(next.tech, "burner-automation", `after ${T}, keep-busy goes for burner-automation (${JSON.stringify(next)})`);
    out.push(`then ${next.text}`);
  }
  if (name === "fulgora") {
    const a = await advance("recycling", `f.technologies["recycling"].researched = false rec.unlocked = nil `);
    assert.ok(a.kind === "mine" && a.args.targets === 1 && a.args.name === "fulgoran-ruin-vault", `one vault to mine (${JSON.stringify(a)})`);
    await until(`rec.job == nil`, "mining the vault");
    const v = JSON.parse(await world.lua(pre + `rcon.print(helpers.table_to_json({researched = f.technologies["recycling"].researched, ours = ${count("recycling")}, ` +
      `scrap = e.get_item_count("scrap")}))`));
    assert.ok(v.researched && v.ours === 0 && v.scrap > 0, `the vault mined once, recycling researched by the game, not credited again by us (${JSON.stringify(v)})`);
    out.push(`recycling: one vault mined (${v.scrap} scrap among its drops), researched by the game`);
    const T = "oil-processing";
    const b = await advance(T, `local t = f.technologies["${T}"] for _, p in pairs(t.prerequisites) do p.research_recursive() end t.researched = false ` +
      `rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.unlock_site = nil e.insert{name = "offshore-pump", count = 1} `);
    assert.equal(b.kind, "steps", `a place job for the offshore pump (${JSON.stringify(b)})`);
    await until(`rec.job == nil`, "building the pump");
    const p = JSON.parse(await world.lua(pre + `local s = rec.auto.unlock_site local pump = s and e.surface.find_entities_filtered{name = "offshore-pump", position = {s.x, s.y}, radius = 0.6}[1] ` +
      `rcon.print(helpers.table_to_json({researched = f.technologies["${T}"].researched, ours = ${count(T)}, pump = pump ~= nil}))`));
    assert.ok(p.researched && p.ours === 1 && p.pump, `the pump placed by a job and ${T} researched once (${JSON.stringify(p)})`);
    out.push(`${T}: offshore pump placed at a legal shore spot, researched once`);
    const c = await advance("space-platform");
    assert.ok(c.kind === "" && c.code === "UNSUPPORTED" && /doesn't do by itself/.test(c.why), `an unsupported trigger says so (${JSON.stringify(c)})`);
    out.push(`space-platform: ${c.code}`);
  }
  return `trigger executor: ${out.join("; ")}`;
}

// Step 5 in the game (Fulgora): keep-busy's request for an import, with the selector and executor stubbed so
// the case is deterministic: asked once (one chat line, one keep_busy_needs_owner event); jobs in between (as a
// finished goal's feeding) wake nothing more; the items delivered but still not enough to plan with: no
// "Got" line and nothing repeated over many delivery checks; once it goes on, one "Got what I asked for".
// The request also names a fluid, which the delivery check never looks up as an item.
async function checkDelivery(world: Awaited<ReturnType<typeof startPlanet>>) {
  const pre = `__ai-engineer__ local A, MS, G, C for k, v in pairs(package.loaded) do if k:find("scripts.autopilot") then A = v elseif k:find("scripts.milestones") then MS = v ` +
    `elseif k:find("scripts.goals") then G = v elseif k:find("scripts.cells") then C = v end end local rec = storage.engineers[0] local e = rec.entity `;
  // (Feeding: a finished goal of keep-busy's being fed, through goal_work's cells.decide as in the game.)
  await world.lua(pre + `aie_rr = nil aie_test = aie_test or {current = MS.current, carry = A.carry_out, runnable = G.runnable, decide = C.decide} storage.test_mode = "blocked" ` +
    `local fed = {id = "gT", item = "stone-brick", origin = "AUTONOMOUS", status = "COMPLETE", surface = e.surface.name} ` +
    `G.runnable = function(r, kb) if storage.test_mode == "feed" then return {fed} end return aie_test.runnable(r, kb) end ` +
    `C.decide = function(r, w, goal, h) if goal == fed then storage.test_mode = "blocked" ` +
    `return {kind = "walk", args = {x = r.entity.position.x + 1, y = r.entity.position.y}, describe = "feeding the stone-brick machines (test)"} end return aie_test.decide(r, w, goal, h) end ` +
    `local intent = {kind = "automate", key = "automate:test", pack = "stone-brick", tech = "test-tech", text = "automate stone-brick -> test-tech"} ` +
    // (As M.next does: skips end when research changes.)
    `MS.current = function(r) local c = storage.milestones and storage.milestones[0] local rr = MS.research_rev(r.entity.force) ` +
    `if aie_rr ~= rr then aie_rr = rr if c then c.skip = nil end end ` +
    `if c and c.skip and c.skip[intent.key] then return {kind = "idle", key = "idle", text = "nothing left to do here"} end return intent end ` +
    `A.carry_out = function(r) local m = storage.test_mode ` +
    `if m == "enough" then return nil, "test: enough here" end ` +
    `return nil, nil, "test: needs coal", "NEEDS_IMPORT", {items = {"coal"}, fluids = {"water"}, count = 14, what = "stone-brick (test)"} end ` +
    `e.remove_item{name = "coal", count = 1000} rec.auto = nil storage.milestones = nil rcon.print(1)`);
  const lines: string[] = [];
  let after = 0;
  const read = async () => {
    const p = (await world.game.poll(0, { buildAfter: after })) as any;
    for (const l of p.build_log ?? []) { after = Math.max(after, l.n); lines.push(l.text); }
    return JSON.parse(await world.lua(pre + `local r = MS.record_of(0, e.surface) or {} local n = 0 ` +
      `for _, x in ipairs(storage.events) do if x.owner == 0 and x.kind:find("^keep_busy") then n = n + 1 end end ` +
      `rcon.print(helpers.table_to_json({state = r.state or "-", events = n, status = (rec.auto or {}).status or "-"}))`)) as { state: string; events: number; status: string };
  };
  const count = (re: RegExp) => lines.filter((l) => re.test(l)).length;
  const run = async (secs: number) => { await world.lua("game.speed = 20"); await Bun.sleep(secs * 1000); await world.lua("game.speed = 1"); return read(); };
  const events0 = Number(await world.lua(pre + `local n = 0 for _, x in ipairs(storage.events) do if x.owner == 0 and x.kind:find("^keep_busy") then n = n + 1 end end rcon.print(n)`));
  try {
    await world.game.testKeepBusy(true);
    const a = await run(2);
    assert.ok(a.state === "needs_owner" && a.events - events0 === 1 && count(/^I need something/) === 1 && !/^error/.test(a.status),
      `asked once, woken once (${JSON.stringify(a)}; ${lines.join(" / ")})`);
    for (let i = 0; i < 3; i++) { await world.lua(pre + `storage.test_mode = "feed" rcon.print(1)`); await run(1); }
    const b = await read();
    assert.ok(b.events - events0 === 1 && count(/feeding the stone-brick machines/) >= 1, `a finished goal's feeding wakes nothing more (${JSON.stringify(b)}; ${lines.join(" / ")})`);
    await world.lua(pre + `e.insert{name = "coal", count = 14} rcon.print(1)`);
    const c = await run(4); // (about 4,800 ticks: 16 delivery checks)
    assert.ok(count(/^Got what I asked for/) === 0 && count(/^I need something/) === 1 && c.events - events0 === 1 && !/^error/.test(c.status),
      `delivered but still blocked: nothing said again (${JSON.stringify(c)}; ${lines.join(" / ")})`);
    // Research changes (here by script): the request is looked at again, the coal still held counts as a
    // delivery once more, and this time it goes on (planning would now count it).
    await world.lua(pre + `storage.test_mode = "enough" local f = e.force local names = {} ` +
      `for n, t in pairs(f.technologies) do if t.enabled and not t.researched then names[#names + 1] = n end end table.sort(names) f.technologies[names[1]].researched = true rcon.print(1)`);
    await run(2);
    const d = await run(3);
    assert.ok(count(/^Got what I asked for/) === 1 && count(/^I need something/) === 1 && d.state !== "needs_owner",
      `after research, once it goes on: one "Got what I asked for", the request not told again (${JSON.stringify(d)}; ${lines.join(" / ")})`);
    return `delivery: asked once and woken once; a finished goal's feeding woke nothing; delivered but still blocked: nothing said over 16 checks; ` +
      `after research one "Got what I asked for" (${d.events - events0} wake events in all)`;
  } finally {
    await world.game.testKeepBusy(false);
    await world.lua(pre + `MS.current = aie_test.current A.carry_out = aie_test.carry G.runnable = aie_test.runnable C.decide = aie_test.decide storage.test_mode = nil rec.auto = nil storage.milestones = nil ` +
      `if rec.job then rec.job = nil end e.remove_item{name = "coal", count = 1000} rcon.print(1)`);
  }
}

// The brief of a case started twice (a new server each time) must be the same: it's from map generation only.
const AGAIN: PlanetName = "gleba";
const briefs: Partial<Record<PlanetName, string>> = {};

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
    console.log(`  ${await checkKit(name, world)}`);
    console.log(`  ${await checkMilestones(name, world)}`);
    const tipped = await checkTips(name, world.game, world.surface);
    console.log(`  ${await checkCompat(name, world)}`);
    if (name === "nauvis") await checkPlaceholders(world.lua);
    if (name === "gleba-reborn") console.log(`  ${await checkCategories(world)}`);
    console.log(`  ${await checkMakeable(name, world)}`);
    const w = await checkWorld(name, world, facts);
    briefs[name] = w.brief;
    console.log(`  ${w.text}`);
    // (Planting at the start, before the other checks research anything; checked with the tower flip later.)
    const plantingBefore = await world.game.world();
    console.log(`  ${await printNotes(name, world.game)}`);
    if (name === "obsidiax" || name === "fulgora") console.log(`  ${await checkNative(name, world)}`);
    console.log(`  ${await checkFuel(name, world)}`);
    if (name === "fulgora" || name === "fulgora-ext") console.log(`  ${await checkNoFuel(name, world)}`);
    console.log(`  ${await checkImports(name, world)}`);
    if (/^(gleba|gleba-reborn|fulgora|fulgora-ext)$/.test(name)) console.log(`  ${await checkOil(name, world)}`);
    if (name === "lignumis") console.log(`  ${await checkBurnerPlan(world)}`);
    if (name === "lignumis") console.log(`  ${await checkStoneEffort(world)}`);
    if (name === "lignumis") console.log(`  ${await checkOutpostBlockers(world)}`);
    if (name === "lignumis") console.log(`  ${await checkPeatChest(world)}`);
    if (name === "lignumis") console.log(`  ${await checkPeatChestSafety(world)}`);
    if (name === "lignumis") console.log(`  ${await checkSupplyChest(world)}`);
    console.log(`  ${await checkRev(world)}`);
    console.log(`  ${await checkModded(name, world)}`);
    if (name === "nauvis") console.log(`  ${await checkUranium(world)}`);
    if (["obsidiax", "lignumis", "fulgora", "nauvis"].includes(name)) console.log(`  ${await checkAdvice(name, world)}`);
    if (name === "obsidiax") console.log(`  ${await checkStarterChest(world)}`);
    console.log(`  ${await checkLiquids(name, world)}`);
    console.log(`  ${await checkPlanting(name, world, plantingBefore)}`);
    if (name === "obsidiax" || name === "nauvis") console.log(`  ${await checkColdBrief(name, w.brief)}`);
    if (name === "obsidiax") console.log(`  ${await checkObsidiaxSite(world)}`);
    if (name === "obsidiax") console.log(`  ${await checkLavaHeat(world)}`);
    if (name === "gleba") console.log(`  ${await checkTowerPlanners(world)}`);
    if (name === "lignumis") console.log(`  ${await checkTowerSoil(world)}`);
    if (name === "lignumis") console.log(`  ${await checkSeedLoop(world)}`);
    if (name === "lignumis") console.log(`  ${await checkSeedLoop(world, true)}`);
    if (name === "gleba" || name === "nauvis") console.log(`  ${await checkPlantHints(world, name)}`);
    console.log(`  ${await checkBriefStable(world, w.brief)}`);
    console.log(`  ${await checkNoSecondKit(world)}`);
    if (name === "obsidiax") console.log(`  ${await checkSeedGoal(world)}`);
    if (name === "lignumis" || name === "fulgora" || name === "nauvis") console.log(`  ${await checkTriggerExec(name, world)}`);
    if (name === "fulgora") console.log(`  ${await checkDelivery(world)}`);
    const copy = name === "obsidiax" ? " (fixture copy)" : "";
    console.log(`${name}: passed${copy} (on ${world.surface}, ${world.tile}; ${world.chunks} chunks generated; ${Object.keys(facts.resources).join(", ") || "no patches"}; ${tipped}; ${((Date.now() - started) / 1000).toFixed(0)} s)`);
  } catch (error) {
    failed++;
    console.error(`${name}: FAILED`, error);
  } finally {
    await world?.server.stop();
  }
}
if (briefs[AGAIN] !== undefined) {
  let world;
  try {
    world = await startPlanet(AGAIN, { port: 34500 });
    const again = (await world.game.world()).brief;
    assert.equal(again, briefs[AGAIN], `${AGAIN}: the same brief on a second new server`);
    console.log(`${AGAIN} again: the same brief on a second new server`);
  } catch (error) {
    failed++;
    console.error(`${AGAIN} again: FAILED`, error);
  } finally {
    await world?.server.stop();
  }
}
console.log(failed ? `${failed} planet checks failed.` : `All ${names.length} planet cases passed.`);
if (failed) process.exitCode = 1;
