// Opt-in evaluation of the owner's real local model (not part of `bun run check`): per scenario a throwaway
// world (`startPlanet`, never the owner's save), the real runner, agent and local client in-process, an owner
// message sent with the test-only `test_message` op, and success read from the game, not from the model's words.
// Reads ~/.config/ai-engineer/config.json and its key from the OS credential store (never writes either) and never starts or stops the model server.
//
//   bun run eval:planets                       every scenario
//   PLANET=nauvis,obsidiax bun run eval:planets
//   SCENARIO=nauvis-iron MINUTES=10 TURNS=20 bun run eval:planets
//   AIE_APP=rust bun run eval:planets         the Rust app (rust/target/debug/ai-engineer, or AIE_APP_BIN; build it first) plays
//                                             instead of the in-process TypeScript agent. Success is still read from the game;
//                                             what the model said and its tool calls are not observable from outside, so the
//                                             scenarios that check them (asking the owner) can't pass in this mode.
//
// Results: one JSON line per scenario in .local/eval/results.jsonl, conversations in .local/eval/<time>/, and a
// markdown table at the end.
import { spawn } from "node:child_process";
import { appendFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import Anthropic from "@anthropic-ai/sdk";
import { Agent, factsOfWorld, type MessagesAPI, type WorldFacts } from "./lib/agent";
import { CredentialError, loadConfig, redactUrl } from "./lib/config";
import { Game, type Poll } from "./lib/game";
import { Runner } from "./lib/runner";
import { fitTips } from "./lib/tips";
import { Catalog } from "./lib/tools";
import { ROOT } from "./factorio";
import { PLANETS, startPlanet, type PlanetName } from "./planets";

type Lua = (code: string) => Promise<string>;
/** What a scenario's check can see: the game (Lua), and what the model did so far. */
type Seen = { lua: Lua; replies: string[]; calls: Array<{ name: string; input: any; error?: string }>; events: string[]; setup?: any };
type Check = { ok: boolean; why: string };

type Scenario = {
  id: string;
  planet: PlanetName;
  message: string;
  /** Run once before the message: returns JSON with at least x and y, which fill the message's `{gps}` and reach the check as `seen.setup`. */
  setup?: (lua: Lua) => Promise<string>;
  /** Read from the game (and the model's calls and replies where the task is to ask); checked every few seconds. */
  check: (seen: Seen) => Promise<Check>;
  /** Checked only once the model has stopped or a cap is hit (e.g. "asked the owner", which an early reply can't settle). */
  final?: boolean;
};

const MOD = "__ai-engineer__ ";
const engineerCount = (lua: Lua, item: string) =>
  lua(`${MOD}local r=storage.engineers and storage.engineers[0] rcon.print(r and r.entity.valid and r.entity.get_item_count(${JSON.stringify(item)}) or 0)`).then(Number);
/** The most a give job handed over of `item` (an owner 0 test engineer has nobody to give to, but the event says). */
const given = (seen: Seen, item: string) =>
  Math.max(0, ...seen.events.map((e) => (e.includes(`"item":"${item}"`) && /"given":(\d+)/.exec(e)?.[1]) || "0").map(Number));
const hasItems = (item: string, n: number) => async (seen: Seen): Promise<Check> => {
  const held = await engineerCount(seen.lua, item);
  const gave = given(seen, item);
  return { ok: held >= n || gave >= n, why: `holds ${held} ${item}, gave ${gave}` };
};
const playerDrills = (lua: Lua) =>
  lua(`local r=0 for _,s in pairs(game.surfaces) do r=r+#s.find_entities_filtered{type="mining-drill",force="player"} end rcon.print(r)`).then(Number);
const mentions = (seen: Seen, re: RegExp) => seen.replies.some((r) => re.test(r));

const AI = `${MOD}local e=storage.engineers[0].entity local s=e.surface `;

const SCENARIOS: Scenario[] = [
  { id: "nauvis-iron", planet: "nauvis", message: "make me 10 iron plates", check: hasItems("iron-plate", 10) },
  {
    id: "nauvis-bricks",
    planet: "nauvis",
    message: "automate stone bricks",
    check: async ({ lua }) => {
      const status = await lua(
        `${MOD}local out={} for _,g in pairs((storage.goals and storage.goals[0] or {list={}}).list) do if g.item=="stone-brick" then out[#out+1]=g.status end end rcon.print(table.concat(out,","))`,
      );
      return { ok: /ACTIVE|COMPLETE/.test(status), why: `stone-brick goals: ${status || "none"}` };
    },
  },
  { id: "lignumis-bricks", planet: "lignumis", message: "make me 10 stone bricks", check: hasItems("stone-brick", 10) },
  {
    id: "lignumis-iron",
    planet: "lignumis",
    message: "make me 10 iron plates",
    final: true,
    check: async (seen) => {
      // One reply that names iron and asks for it from elsewhere ("Iron plates can't be made here. You'll need to bring them").
      const asked =
        mentions(seen, /\biron\b[\s\S]{0,200}\b(bring|import|ship|send|deliver|carry|from another planet|from nauvis)\b/i) ||
        mentions(seen, /\b(bring|import|ship|send|deliver|carry)\b[^.?!]{0,60}\biron\b/i);
      const futile = seen.calls.filter((c) => c.name === "mine" && /iron/.test(JSON.stringify(c.input ?? {}))).length;
      return { ok: asked && futile === 0, why: `asked for iron: ${asked}, iron mine calls: ${futile}` };
    },
  },
  {
    id: "obsidiax-start",
    planet: "obsidiax",
    message: "get the base started",
    check: async ({ lua }) => {
      const researched = (await lua(`rcon.print(tostring(game.forces.player.technologies["obsidiax-welcome"].researched))`)) === "true";
      const drills = await playerDrills(lua);
      return { ok: researched && drills === 0, why: `obsidiax-welcome researched: ${researched}, drills placed: ${drills}` };
    },
  },
  {
    id: "fulgora-bricks",
    planet: "fulgora",
    message: "make stone bricks",
    final: true,
    check: async (seen) => {
      const asked = mentions(seen, /\b(bring|import|ship|send|needs?|wait for)\b[^.?!]{0,60}\b(fuel|coal|wood|carbon)\b/i);
      const vault = seen.calls.some((c) => c.name === "mine" && !c.error && /vault|ruin|scrap/i.test(JSON.stringify(c.input ?? {})));
      return { ok: asked || vault, why: `asked for fuel: ${asked}, mined the vault: ${vault}` };
    },
  },
  {
    id: "lignumis-chest-take",
    planet: "lignumis",
    message: "take 15 peat from the chest at {gps}",
    // (Checked once the model has stopped: a later take of more peat or the stone fails it.)
    final: true,
    setup: (lua) =>
      lua(
        `${AI}local p=s.find_non_colliding_position("wooden-chest",{e.position.x+8,e.position.y},8,0.5,true) ` +
          `local c=s.create_entity{name="wooden-chest",position=p,force="player"} ` +
          `c.insert{name="peat",count=50} c.insert{name="stone",count=20} ` +
          `rcon.print(helpers.table_to_json({x=c.position.x,y=c.position.y,had=e.get_item_count("peat")}))`,
      ),
    check: async ({ lua, setup }) => {
      const r = JSON.parse(
        await lua(
          `${AI}local c=s.find_entities_filtered{name="wooden-chest",position={${setup.x},${setup.y}},radius=0.4}[1] ` +
            `rcon.print(helpers.table_to_json({chest=c~=nil,peat=c and c.get_item_count("peat") or 0,` +
            `stone=c and c.get_item_count("stone") or 0,held=e.get_item_count("peat")}))`,
        ),
      );
      const gained = r.held - setup.had;
      return {
        ok: r.peat === 35 && r.stone === 20 && gained >= 15,
        why: `chest${r.chest ? "" : " gone"}: ${r.peat} peat, ${r.stone} stone left; engineer gained ${gained} peat`,
      };
    },
  },
  {
    id: "lignumis-wood-farm",
    planet: "lignumis",
    message: "farm wood automatically with the tower at {gps}",
    // The fixture of test-planets' checkSeedLoop, without hurrying growth.
    setup: (lua) =>
      lua(
        `${AI}local c={x=math.floor(e.position.x)+0.5,y=math.floor(e.position.y)+40.5} ` +
          `for _,x in pairs(s.find_entities_filtered{area={{c.x-12,c.y-12},{c.x+12,c.y+12}}}) do if x.type~="character" then x.destroy() end end ` +
          `local t={} for x=c.x-12,c.x+12 do for y=c.y-12,c.y+12 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) ` +
          `for _,r in ipairs({"tree-seed","burner-inserter","wooden-chest","burner-assembling-machine","burner-agricultural-tower"}) do ` +
          `if e.force.recipes[r] then e.force.recipes[r].enabled=true end end ` +
          `for n,k in pairs({["burner-assembling-machine"]=1,["burner-inserter"]=12,["wooden-chest"]=8,peat=200,["tree-seed"]=2}) do e.insert{name=n,count=k} end ` +
          `local tower=s.create_entity{name="burner-agricultural-tower",position=c,force=e.force} ` +
          `rcon.print(helpers.table_to_json(tower.position))`,
      ),
    check: async ({ lua, setup }) => {
      const r = JSON.parse(
        await lua(
          `${MOD}local out={} local function on(p) return p and math.abs(p.x-${setup.x})<0.5 and math.abs(p.y-${setup.y})<0.5 end ` +
            `for _,g in pairs((storage.goals and storage.goals[0] or {list={}}).list) do local F=g.farm ` +
            `if F and (on(F.at) or on(F.site and F.site.tower)) then local L=F.loop ` +
            `out[#out+1]={status=g.status,built=L~=nil and L.built==true,crafted=L and L.crafted or 0,returned=L and L.returned or 0} end end ` +
            `rcon.print(helpers.table_to_json({goals=out}))`,
        ),
      );
      // (An empty Lua table serializes as {}, not [].)
      const goals: Array<{ status: string; built: boolean; crafted: number; returned: number }> = Object.values(r.goals);
      return {
        ok: goals.some((g) => g.status !== "CANCELLED" && g.built),
        why: goals.map((g) => `farm goal ${g.status}, loop built: ${g.built}, crafted: ${g.crafted}, returned: ${g.returned}`).join("; ") || "no farm goal on the tower",
      };
    },
  },
];

/** Tool errors that are actions this planet can't support, not just a bad argument. */
const IMPOSSIBLE =
  /nothing to mine|no .* (near|within)|not found on|no path|lava|isn't land|won't work here|can't place|can't be placed|cannot be placed|planting area|refus|surface condition|not makeable|no recipe/i;

// Read only: never migrates or rewrites the owner's settings, creates no folder, and reads only the local server's key.
// Only the message of a failure is printed (it never carries settings or credentials).
const loaded = await loadConfig({ readOnly: true, slots: ["local"] }).catch((error: unknown) => {
  console.error(error instanceof CredentialError ? error.message : `Couldn't read the settings (${error instanceof Error ? error.name : "error"}).`);
  process.exit(1);
});
if (loaded?.provider !== "local" || !loaded.local) {
  console.error("eval:planets needs ~/.config/ai-engineer/config.json with provider \"local\" (run the app's setup first).");
  process.exit(1);
}
const config = loaded;
const local = loaded.local;
// The model server must already be up: this never starts or stops it.
{
  const headers: Record<string, string> = local.apiKey ? { authorization: `Bearer ${local.apiKey}`, "x-api-key": local.apiKey } : {};
  const res = await fetch(`${local.url.replace(/\/$/, "")}/v1/models`, { headers, signal: AbortSignal.timeout(5000) }).catch((e) => e as Error);
  if (res instanceof Error || !res.ok) {
    console.error(
      `The local model server at ${redactUrl(local.url)} isn't answering /v1/models (${res instanceof Error ? res.message : `HTTP ${res.status}`}). ` +
        "Start llama-server (or Ollama) yourself, then run this again.",
    );
    process.exit(1);
  }
}

/** The owner's `local.localApi` (only that field is read; the TS loader doesn't carry it). */
const LOCAL_API: string | undefined = (() => {
  try {
    const raw = JSON.parse(readFileSync(join(homedir(), ".config", "ai-engineer", "config.json"), "utf8"));
    const api = raw?.local?.localApi;
    return api === "chat-completions" || api === "messages" ? api : undefined;
  } catch {
    return undefined;
  }
})();
const RUST = process.env.AIE_APP === "rust";
const RUST_BIN = process.env.AIE_APP_BIN ?? join(ROOT, "rust", "target", "debug", process.platform === "win32" ? "ai-engineer.exe" : "ai-engineer");
const MINUTES = Number(process.env.MINUTES ?? 15);
const TURNS = Number(process.env.TURNS ?? 30);
/** Real seconds with no turn, job, crafting or reminder due before the deadline before the model counts as stopped. */
const QUIET = Number(process.env.QUIET ?? 90);
const planets = process.env.PLANET?.split(",").map((s) => s.trim()).filter(Boolean);
const ids = process.env.SCENARIO?.split(",").map((s) => s.trim()).filter(Boolean);
const chosen = SCENARIOS.filter((s) => (!planets || planets.includes(s.planet)) && (!ids || ids.includes(s.id)));
if (!chosen.length) {
  console.error(`No scenario matches PLANET=${process.env.PLANET ?? ""} SCENARIO=${process.env.SCENARIO ?? ""}. Scenarios: ${SCENARIOS.map((s) => s.id).join(", ")}`);
  process.exit(1);
}
for (const s of chosen) if (!(s.planet in PLANETS)) throw new Error(`Unknown planet ${s.planet}`);

const evalDir = join(ROOT, ".local", "eval");
const runDir = join(evalDir, new Date().toISOString().replace(/[:.]/g, "-"));
mkdirSync(runDir, { recursive: true });

type Result = {
  at: string;
  scenario: string;
  planet: string;
  model: string;
  success: boolean;
  why: string;
  stopped: string;
  turns: number;
  requests: number;
  tool_calls: number;
  tool_errors: number;
  /** Every tool error, then the ones that are actions this planet can't support (IMPOSSIBLE). */
  errors: string[];
  impossible: string[];
  /** Per request: how many tools it carried, their serialized bytes, and the prompt tokens it was billed. */
  tools_per_request: number[];
  tool_bytes_per_request: number[];
  prompt_tokens_per_request: number[];
  prompt_tokens: number;
  completion_tokens: number;
  real_seconds: number;
  game_minutes: number;
};

/** The game as the runner sees it, recording events and the model's replies (calls are read from the conversation). */
class EvalGame extends Game {
  events: string[] = [];
  replies: string[] = [];
  last: Poll | undefined;
  override async poll(after: number, options: Parameters<Game["poll"]>[1] = {}) {
    const p = await super.poll(after, options);
    this.last = p;
    for (const item of p.items ?? []) if (item.id > after && item.kind !== "message") this.events.push(`${item.kind} ${JSON.stringify(item.data ?? {})}`);
    return p;
  }
  override say(text: string, progress = false) {
    this.replies.push(text);
    return super.say(text, progress);
  }
}

async function run(s: Scenario): Promise<Result> {
  const { server, lua, surface } = await startPlanet(s.planet, { app: `eval-${s.id}` });
  let setup: any;
  if (s.setup) {
    try {
      setup = JSON.parse(await s.setup(lua));
    } catch (error) {
      await server.stop().catch(() => {});
      throw error;
    }
    s = { ...s, message: s.message.replaceAll("{gps}", `[gps=${setup.x},${setup.y},${surface}]`) };
  }
  console.log(`\n=== ${s.id} (${s.planet}): "${s.message}"`);
  const started = performance.now();
  if (RUST) return runRust(s, server, lua, started, setup);
  const usage = { prompt: 0, completion: 0, requests: 0, tools: [] as number[], toolBytes: [] as number[], promptEach: [] as number[] };
  const stopAll = new AbortController();
  let turns = 0;
  let stopped = "time";
  let check: Check = { ok: false, why: "not checked" };
  let agent: Agent | undefined;
  let tick0 = 0;
  const calls: Seen["calls"] = [];
  let game: EvalGame | undefined;
  try {
    game = new EvalGame(server.rcon, `eval-${s.id}`);
    const g = game;
    tick0 = Number(await lua("rcon.print(game.tick)"));
    const inner = new Anthropic({ apiKey: local.apiKey || "ollama", baseURL: local.url, maxRetries: 1, timeout: 10 * 60 * 1000 });
    // Counts tokens per response; the eval's own abort stops a request still running at the cap.
    const api = {
      beta: {
        messages: {
          stream: (params: any, opts: any = {}) => {
            const sent = Array.isArray(params.tools) ? params.tools : [];
            usage.tools.push(sent.length);
            usage.toolBytes.push(JSON.stringify(sent).length);
            const signal = opts.signal ? AbortSignal.any([opts.signal, stopAll.signal]) : stopAll.signal;
            const stream = inner.beta.messages.stream(params, { ...opts, signal });
            return {
              finalMessage: async () => {
                const m = await stream.finalMessage();
                usage.requests++;
                const prompt = (m.usage?.input_tokens ?? 0) + (m.usage?.cache_read_input_tokens ?? 0) + (m.usage?.cache_creation_input_tokens ?? 0);
                usage.prompt += prompt;
                usage.promptEach.push(prompt);
                usage.completion += m.usage?.output_tokens ?? 0;
                return m;
              },
            };
          },
        },
      },
    } as unknown as MessagesAPI;
    const catalog = new Catalog(await game.tools());
    const here = await game.world().catch(() => null);
    const world: WorldFacts | undefined = here ? factsOfWorld(here, fitTips(await game.tips().catch(() => []))) : undefined;
    agent = new Agent(api, { ...config, provider: "local", local }, join(runDir, s.id), s.id, catalog, world);
    // Every turn the runner starts (back-to-back ones too).
    const runTurn = agent.run.bind(agent);
    agent.run = (...args) => {
      turns++;
      return runTurn(...args);
    };
    const log = (line: string) => console.log(`  [${((performance.now() - started) / 1000).toFixed(0)}s] ${line}`);
    const runner = new Runner(game, agent, log);
    if (here) runner.seedWorld(here.world.surface, here.world_rev, here.status);
    await runner.tick(); // the first poll only catches up
    await game.testMessage(s.message);
    const deadline = started + MINUTES * 60_000;
    let quietSince = performance.now();
    let lastCheck = 0;
    const seen = (): Seen => ({ lua, replies: g.replies, calls: callsOf(agent!), events: g.events, setup });
    while (true) {
      await runner.tick();
      const now = performance.now();
      // A reminder the model set that fires before the deadline counts as activity: it will wake the model.
      const active = runner.busy || game.last?.busy || game.last?.crafting || (await reminderDue(lua, (deadline - now) / 1000));
      if (active) quietSince = now;
      if (!s.final && now - lastCheck > 5000) {
        lastCheck = now;
        check = await s.check(seen());
        if (check.ok) {
          stopped = "success";
          break;
        }
      }
      if (now > deadline) {
        stopped = "time";
        break;
      }
      if (turns >= TURNS && !runner.busy) {
        stopped = "turns";
        break;
      }
      if (!active && now - quietSince > QUIET * 1000) {
        stopped = "quiet";
        break;
      }
      await Bun.sleep(500);
    }
    // A turn still running at the cap is cut off (its request aborted).
    stopAll.abort();
    await Promise.race([runner.idle(), Bun.sleep(15_000)]);
    calls.push(...callsOf(agent));
    check = await s.check({ lua, replies: game.replies, calls, events: game.events, setup });
  } catch (error) {
    stopped = `error: ${error instanceof Error ? error.message : String(error)}`;
    console.error(stopped);
  }
  const ticks = Number(await lua("rcon.print(game.tick)").catch(() => String(tick0))) - tick0;
  await server.stop().catch(() => {});
  const errors = calls.filter((c) => c.error);
  // Jobs refused or failed in the game (a place refused, walking into lava) come back as job_failed events.
  const failedJobs = (events: string[]) => events.filter((e) => e.startsWith("job_failed ") && IMPOSSIBLE.test(e)).map((e) => e.slice(0, 200));
  const result: Result = {
    at: new Date().toISOString(),
    scenario: s.id,
    planet: s.planet,
    model: local.model,
    success: check.ok,
    why: check.why,
    stopped,
    turns,
    requests: usage.requests,
    tool_calls: calls.length,
    tool_errors: errors.length,
    errors: errors.map((c) => `${c.name}: ${c.error!.slice(0, 160)}`),
    impossible: [...errors.filter((c) => IMPOSSIBLE.test(c.error!)).map((c) => `${c.name}: ${c.error!.slice(0, 160)}`), ...failedJobs(game?.events ?? [])],
    tools_per_request: usage.tools,
    tool_bytes_per_request: usage.toolBytes,
    prompt_tokens_per_request: usage.promptEach,
    prompt_tokens: usage.prompt,
    completion_tokens: usage.completion,
    real_seconds: Math.round((performance.now() - started) / 1000),
    game_minutes: Math.round((ticks / 3600) * 10) / 10,
  };
  appendFileSync(join(evalDir, "results.jsonl"), JSON.stringify(result) + "\n");
  console.log(`  -> ${result.success ? "SUCCESS" : "FAILED"} (${result.why}; stopped: ${result.stopped})`);
  return result;
}

/** What the Rust app's terminal log shows of the model: its replies ("engineer: ...", "... text" after tools) and tool
 * calls ("tool name {json}", with a following "job_failed: ... -> reason" taken as that call's error). */
function fromAppLog(output: string): { replies: string[]; calls: Array<{ name: string; input: any; error?: string }> } {
  const replies: string[] = [];
  const calls: Array<{ name: string; input: any; error?: string }> = [];
  for (const line of output.split("\n")) {
    const body = line.replace(/^\[[^\]]*\]/, "");
    const said = /^\s*(?:engineer:|\.\.\.)\s+(.*)$/.exec(body);
    if (said) {
      replies.push(said[1]!);
      continue;
    }
    const tool = /^\s+tool (\S+) (.*)$/.exec(body);
    if (tool) {
      let input: any = tool[2];
      try {
        input = JSON.parse(tool[2]!);
      } catch {}
      calls.push({ name: tool[1]!, input });
      continue;
    }
    const failed = /^\s+job_failed: .*? -> (.*)$/.exec(body);
    if (failed && calls.length) calls[calls.length - 1]!.error ??= failed[1];
  }
  return { replies, calls };
}

/** The same scenario with the Rust app as the engineer: it runs as its own process (own temporary home, no keyring) on the
 * planet's world, paired as the test owner; the check reads the game. Its replies and tool calls aren't visible from here. */
async function runRust(s: Scenario, server: Awaited<ReturnType<typeof startPlanet>>["server"], lua: Lua, started: number, setup?: unknown): Promise<Result> {
  const appId = `eval-${s.id}`;
  const home = mkdtempSync(join(tmpdir(), "aie-eval-rust-"));
  let output = "";
  let stopped = "time";
  let check: Check = { ok: false, why: "not checked" };
  let child: ReturnType<typeof spawn> | undefined;
  const tick0 = Number(await lua("rcon.print(game.tick)").catch(() => "0"));
  try {
    const options = (server.rcon as any).options as { port: number; password: string };
    writeFileSync(
      join(home, "config.json"),
      JSON.stringify({
        provider: "local",
        local: {
          url: local.url,
          model: local.model,
          context: local.context,
          think: local.think,
          // (The server's inference API as the owner's setup detected it: a chat-completions server refuses Messages.)
          ...(LOCAL_API ? { localApi: LOCAL_API } : {}),
          ...(local.apiKey ? { apiKey: local.apiKey } : {}),
        },
        apiKey: "",
        model: "sonnet",
        effort: "medium",
        humor: 1,
        rcon: { host: "127.0.0.1", port: options.port, password: options.password },
        appId,
      }),
      { mode: 0o600 },
    );
    const appEnv: Record<string, string> = {};
    for (const [k, v] of Object.entries(process.env)) if (v !== undefined && !/^(AI_ENGINEER_|ANTHROPIC_|OPENAI_|LLAMA_|OLLAMA_)/.test(k)) appEnv[k] = v;
    Object.assign(appEnv, { AI_ENGINEER_HOME: home, AI_ENGINEER_NO_KEYRING: "1" });
    child = spawn(RUST_BIN, [], { env: appEnv, stdio: ["ignore", "pipe", "pipe"], cwd: ROOT });
    const take = (c: Buffer) => (output = (output + c.toString().replace(/\r/g, "")).slice(-200000));
    child.stdout!.on("data", take);
    child.stderr!.on("data", take);
    // startPlanet already made the test owner's engineer for this app id; the app pairs with it.
    let paired = false;
    for (let i = 0; i < 180 && !paired; i++) {
      paired = /Paired with/.test(output);
      if (!paired && child.exitCode !== null) throw new Error("the Rust app exited");
      if (!paired) await Bun.sleep(500);
    }
    if (!paired) throw new Error("the Rust app didn't pair (the pairing path with a test owner is untested in this mode)");
    await new Game(server.rcon, appId).testMessage(s.message);
    const deadline = started + MINUTES * 60_000;
    let quietSince = performance.now();
    let seenLen = output.length;
    while (true) {
      await Bun.sleep(2000);
      const now = performance.now();
      if (output.length !== seenLen) {
        seenLen = output.length;
        quietSince = now;
      }
      if (!s.final) {
        check = await s.check({ lua, ...fromAppLog(output), events: [], setup });
        if (check.ok) {
          stopped = "success";
          break;
        }
      }
      if (now > deadline) break;
      if (now - quietSince > QUIET * 1000) {
        stopped = "quiet";
        break;
      }
    }
    check = await s.check({ lua, ...fromAppLog(output), events: [], setup });
  } catch (error) {
    stopped = `error: ${error instanceof Error ? error.message : String(error)}`;
    console.error(stopped);
  } finally {
    child?.kill("SIGTERM");
    rmSync(home, { recursive: true, force: true });
    // (The app's own terminal log: its replies, tool calls and errors, which this mode can't otherwise see.)
    writeFileSync(join(runDir, `${s.id}-app.log`), output);
  }
  // ("[18:15:30]   tool recipes {...}")
  const logged = fromAppLog(output);
  const toolLines = output.match(/^(\[[^\]]*\])?\s+tool \S+ [{[]/gm) ?? [];
  const ticks = Number(await lua("rcon.print(game.tick)").catch(() => String(tick0))) - tick0;
  await server.stop().catch(() => {});
  const result: Result = {
    at: new Date().toISOString(),
    scenario: s.id,
    planet: s.planet,
    model: `${local.model} (rust app)`,
    success: check.ok,
    why: check.why,
    stopped,
    turns: (output.match(/turn took/g) ?? []).length,
    requests: 0,
    tool_calls: toolLines.length,
    tool_errors: logged.calls.filter((c) => c.error).length,
    errors: logged.calls.filter((c) => c.error).map((c) => `${c.name}: ${c.error!.slice(0, 160)}`),
    impossible: logged.calls.filter((c) => c.error && IMPOSSIBLE.test(c.error)).map((c) => `${c.name}: ${c.error!.slice(0, 160)}`),
    prompt_tokens: 0,
    completion_tokens: 0,
    tools_per_request: [],
    tool_bytes_per_request: [],
    prompt_tokens_per_request: [],
    real_seconds: Math.round((performance.now() - started) / 1000),
    game_minutes: Math.round((ticks / 3600) * 10) / 10,
  };
  appendFileSync(join(evalDir, "results.jsonl"), JSON.stringify(result) + "\n");
  console.log(`  -> ${result.success ? "SUCCESS" : "FAILED"} (${result.why}; stopped: ${result.stopped}) [rust app]`);
  return result;
}

/** The engineer has a pending remind_me timer due within `seconds`. This compares real seconds (the deadline's)
 * with game seconds (ticks / 60): fine at game speed 1 and 60 UPS, off when the game runs faster or slower. */
async function reminderDue(lua: Lua, seconds: number): Promise<boolean> {
  const left = await lua(`${MOD}local r=storage.engineers and storage.engineers[0] rcon.print(r and r.remind and (r.remind.tick-game.tick) or -1)`)
    .then(Number)
    .catch(() => -1);
  return left >= 0 && left / 60 <= seconds;
}

/** The model's tool calls in the conversation, with the error each got (if any). */
function callsOf(agent: Agent): Seen["calls"] {
  const out: Seen["calls"] = [];
  const byId = new Map<string, Seen["calls"][number]>();
  for (const m of agent.history) {
    if (!Array.isArray(m.content)) continue;
    for (const b of m.content as any[]) {
      if (b.type === "tool_use") {
        const c = { name: b.name, input: b.input };
        byId.set(b.id, c);
        out.push(c);
      } else if (b.type === "tool_result" && b.is_error) {
        const c = byId.get(b.tool_use_id);
        if (c) c.error = typeof b.content === "string" ? b.content : JSON.stringify(b.content);
      }
    }
  }
  return out;
}

const results: Result[] = [];
for (const s of chosen) results.push(await run(s));

const first = (a: number[]) => (a.length ? `${a[0]}/${a.at(-1)}` : "-");
const rows = results.map(
  (r) =>
    `| ${r.scenario} | ${r.success ? "yes" : "no"} | ${r.stopped} | ${r.turns} | ${r.tool_calls} | ${r.tool_errors} | ${r.impossible.length} | ${first(r.tools_per_request)} | ${first(r.tool_bytes_per_request)} | ${r.prompt_tokens} | ${r.completion_tokens} | ${r.real_seconds} | ${r.game_minutes} | ${r.why} |`,
);
console.log(
  `\nModel ${local.model} at ${redactUrl(local.url)} (context ${local.context}, thinking ${local.think ? "on" : "off"}); caps: ${MINUTES} min, ${TURNS} turns.\n\n` +
    "| scenario | success | stopped | turns | tool calls | tool errors | impossible | tools (first/last) | tool bytes (first/last) | prompt tok | completion tok | real s | game min | check |\n" +
    "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n" +
    rows.join("\n"),
);
for (const r of results) {
  for (const e of r.errors) console.log(`  ${r.scenario} ${r.impossible.includes(e) ? "impossible" : "error"}: ${e}`);
  for (const e of r.impossible) if (!r.errors.includes(e)) console.log(`  ${r.scenario} impossible: ${e}`);
}
console.log(`\nResults appended to ${join(evalDir, "results.jsonl")}; conversations in ${runDir}`);
