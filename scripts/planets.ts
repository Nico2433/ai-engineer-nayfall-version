// Test worlds for each kind of start: the mods and startup settings that make it, and `startPlanet`, which
// starts a disposable server, gets the planet's land generated and puts the test engineer on it. A headless
// --create has no player, so whatever a mod does on the first player's arrival is done here instead (only
// what the tests check), and said so.
import { startServer } from "./factorio";
import { Game } from "../app/src/game";
import type { StartupValue } from "./mod-settings";

export type PlanetCase = {
  /** The planet the engineer starts on. */
  planet: string;
  mods: string[];
  startup?: Record<string, StartupValue>;
};

export const PLANETS = {
  nauvis: { planet: "nauvis", mods: [] },
  gleba: { planet: "gleba", mods: ["any-planet-start"], startup: { "aps-planet": "gleba" } },
  "gleba-reborn": { planet: "gleba", mods: ["any-planet-start", "gleba-reborn"], startup: { "aps-planet": "gleba" } },
  // Lignumis takes over the start by itself (APS would only set its escape destination): never mixed with others.
  lignumis: { planet: "lignumis", mods: ["lignumis"] },
  obsidiax: { planet: "obsidiax", mods: ["any-planet-start", "obsidiax"], startup: { "aps-planet": "obsidiax" } },
  fulgora: { planet: "fulgora", mods: ["any-planet-start"], startup: { "aps-planet": "fulgora" } },
  "fulgora-ext": { planet: "fulgora", mods: ["any-planet-start", "fulgora-extended-1"], startup: { "aps-planet": "fulgora" } },
} satisfies Record<string, PlanetCase>;

export type PlanetName = keyof typeof PLANETS;

/** Chunks generated around the spawn (8: Fulgora's starter vault is within 256 tiles). */
export const RADIUS = 8;
/** The Obsidiax version whose first-visit code `setupObsidiax` copies. */
const OBSIDIAX = "1.0.30";

/**
 * A server with `name`'s mods and startup settings, the planet's surface created and generated out to
 * `RADIUS` chunks around its spawn, enemies there removed, the case's setup done, and the test engineer
 * spawned on land there. Throws (stopping the server) when the engineer isn't on that planet or not on land.
 */
export async function startPlanet(name: PlanetName, opts: { port?: number; app?: string } = {}) {
  const c: PlanetCase = PLANETS[name];
  const server = await startServer({ mods: c.mods, startup: c.startup, port: opts.port ?? 34500 });
  const lua = async (code: string) => (await server.rcon.command("/sc " + code)).trim();
  try {
    await lua("rcon.print(1)"); // the first Lua command only warns about achievements
    const p = JSON.stringify(c.planet);
    const made = await lua(
      `local pl=game.planets[${p}] if not pl then rcon.print("no planet") return end ` +
        `local s=pl.surface or pl.create_surface() local o=game.forces.player.get_spawn_position(s) ` +
        `s.request_to_generate_chunks(o,${RADIUS}) s.force_generate_chunk_requests() ` +
        `local r=${RADIUS * 32} local n=0 for _,e in pairs(s.find_entities_filtered{force="enemy",area={{o.x-r,o.y-r},{o.x+r,o.y+r}}}) do e.destroy() n=n+1 end ` +
        `local k=0 for ch in s.get_chunks() do if s.is_chunk_generated(ch) then k=k+1 end end ` +
        `rcon.print(s.name.." "..n.." "..k)`,
    );
    if (made === "no planet") throw new Error(`No planet ${c.planet} with mods ${c.mods.join(", ") || "(none)"}`);
    if (name === "obsidiax") await setupObsidiax(lua);
    // A spot the character fits near the spawn (Fulgora's spawn can be over oil).
    const spot = await lua(
      `local s=game.planets[${p}].surface local o=game.forces.player.get_spawn_position(s) ` +
        `local q=s.find_non_colliding_position("character",o,200,1) rcon.print(q and helpers.table_to_json(q) or "none")`,
    );
    if (spot === "none") throw new Error(`No land for the engineer within 200 tiles of ${c.planet}'s spawn`);
    const game = new Game(server.rcon, opts.app ?? `planet-${name}`);
    const spawned = await game.testSpawn(JSON.parse(spot), made.split(" ")[0]);
    if (spawned.planet !== c.planet) throw new Error(`The engineer is on ${spawned.planet ?? spawned.surface}, not ${c.planet}`);
    // Land: the tile under the engineer shares no collision layer with the character (water, oil, lava, space).
    const pos = `{${spawned.position.x},${spawned.position.y}}`;
    const ground = await lua(
      `local s=game.surfaces[${JSON.stringify(spawned.surface)}] ` +
        `local c=s.find_entities_filtered{type="character",position=${pos},limit=1}[1] if not c then rcon.print("none") return end ` +
        `local t=s.get_tile(c.position) local hit="-" local tm=t.prototype.collision_mask.layers ` +
        `for l in pairs(c.prototype.collision_mask.layers) do if tm[l] then hit=l end end rcon.print(t.name.." "..hit)`,
    );
    if (ground === "none") throw new Error(`No engineer at ${pos} after test_spawn`);
    const [tile, blocked] = ground.split(" ");
    if (blocked !== "-") throw new Error(`The engineer stands on ${tile}, which isn't land (shares the ${blocked} layer)`);
    return { server, game, lua, surface: spawned.surface, planet: c.planet, tile: tile!, chunks: Number(made.split(" ")[2]) };
  } catch (error) {
    await server.stop().catch(() => {});
    throw error;
  }
}

/**
 * What Obsidiax 1.0.30 does on the first player's arrival (its control.lua `initialize_obsidiax`, Any Planet
 * Start branch, and `on_player_created`), copied: those functions are local to the mod and need a player.
 * Only what the tests check: the discovery research, its two storage flags, the starter rock plants and the
 * failed engineer's chest. Not copied: freezing the obsidiax tiles within 100 and the frozen dark daytime.
 */
async function setupObsidiax(lua: (code: string) => Promise<string>) {
  const version = await lua('rcon.print(script.active_mods["obsidiax"])');
  if (version !== OBSIDIAX) throw new Error(`Obsidiax ${version} loaded; startPlanet copies ${OBSIDIAX}'s first visit: check its control.lua and update the copy`);
  console.log(`  (Obsidiax: a copy of ${OBSIDIAX}'s first visit, not the mod's own code)`);
  const rocks: Record<string, [number, number][]> = {
    "copper-rock-tree": [
      [-30, 20], [-30, 22], [-30, 24], [-30, 26], [-30, 28], [-30, 30], [-30, 32], [-28, 20], [-28, 32], [-26, 20],
      [-26, 22], [-26, 24], [-26, 26], [-26, 28], [-26, 30], [-26, 32], [-22, 20], [-22, 22], [-22, 24], [-22, 26],
      [-22, 28], [-22, 30], [-22, 32], [-20, 20], [-20, 26], [-20, 32], [-18, 20], [-18, 22], [-18, 24], [-18, 28],
      [-18, 30], [-18, 32], [-14, 20], [-14, 22], [-14, 24], [-14, 26], [-14, 32], [-12, 20], [-12, 26], [-12, 32],
      [-10, 20], [-10, 26], [-10, 28], [-10, 30], [-10, 32],
    ],
    "wood-rock-tree": [
      [-2, 20], [-2, 32], [-4, 20], [-4, 22], [-4, 24], [-4, 26], [-4, 28], [-4, 30], [-4, 32], [-6, 20],
      [-6, 32], [2, 20], [2, 22], [2, 24], [2, 26], [2, 28], [2, 30], [2, 32], [4, 20], [4, 32],
      [6, 22], [6, 24], [6, 26], [6, 28], [6, 30],
    ],
    "iron-rock-tree": [
      [10, 20], [10, 32], [12, 20], [12, 22], [12, 24], [12, 26], [12, 28], [12, 30], [12, 32], [14, 20],
      [14, 32], [18, 22], [18, 24], [18, 26], [18, 28], [18, 30], [18, 32], [20, 20], [20, 26], [22, 22],
      [22, 24], [22, 26], [22, 28], [22, 30], [22, 32], [26, 20], [26, 22], [26, 30], [26, 32], [28, 24],
      [28, 26], [28, 28], [30, 20], [30, 22], [30, 30], [30, 32],
    ],
  };
  const chest = { "lucky-coin": 6, "obsidiax-foundry": 1, "obsidiax-agricultural-tower": 1, "iron-rock-seed": 6, "copper-rock-seed": 7, pipe: 10, "obsidiax-obsidian-cube": 10 };
  const flags = await lua(
    "__obsidiax__ storage.first_obsidiax_visit=false storage.obsidiax_initialized=true " +
      "rcon.print(tostring(storage.first_obsidiax_visit).. ' ' ..tostring(storage.obsidiax_initialized))",
  );
  if (flags !== "false true") throw new Error(`Obsidiax's storage flags read back as ${flags} (first_obsidiax_visit, obsidiax_initialized), wanted false true`);
  const placed = await lua(
    `game.forces.player.technologies["planet-discovery-obsidiax"].researched=true ` +
      `local s=game.surfaces["obsidiax"] local n=0 for name,list in pairs(helpers.json_to_table(${JSON.stringify(JSON.stringify(rocks))})) do ` +
      `for _,p in pairs(list) do if s.create_entity{name=name,position=p,force=game.forces.neutral} then n=n+1 end end end ` +
      `local c=s.create_entity{name="failed-engineer",position={4,10},force=game.forces.neutral} ` +
      `if c then local inv=c.get_inventory(defines.inventory.chest) for item,count in pairs(helpers.json_to_table(${JSON.stringify(JSON.stringify(chest))})) do inv.insert{name=item,count=count} end end ` +
      `rcon.print(n.." "..tostring(c~=nil))`,
  );
  const total = Object.values(rocks).reduce((n, l) => n + l.length, 0);
  if (placed !== `${total} true`) throw new Error(`Obsidiax setup placed ${placed} (rock plants, chest), wanted ${total} true`);
}
