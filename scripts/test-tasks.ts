// The task queue on a fresh map: queued walks run one after another without waking the AI (task_done rides
// along, queue_done at the end), a failing task pauses the queue, a direct job puts the running task back at
// the front, stop pauses the queue, and tasks can be moved and cancelled.
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";
import { Game } from "../app/src/game";

const server = await startServer({ port: 34460 });
const lua = (code: string) => server.rcon.command("/sc " + code);
const game = new Game(server.rcon, "tasks-test");
let after = 0;
const events: Array<{ kind: string; data?: any }> = [];
async function poll() {
  const p = await game.poll(after);
  for (const item of p.items ?? []) {
    after = Math.max(after, item.id);
    events.push(item);
  }
}
const until = <T>(what: string, seconds: number, check: () => Promise<T | false | undefined | null>) =>
  server.until(what, seconds, async () => (await poll(), check()));
const kinds = (kind: string) => events.filter((e) => e.kind === kind);
async function queue(args: Record<string, unknown>) {
  const r = await game.tool("queue", args);
  assert.ok(r.ok, `queue ${JSON.stringify(args)}: ${r.ok ? "" : r.error}`);
  return r.result as any;
}
const walk = (x: number, y: number, title: string) => queue({ tool: "walk_to", args: { x, y }, title });

try {
  await lua("rcon.print(1)");
  // Flat empty ground so walks are quick and sure.
  await lua(
    'local s=game.surfaces[1] s.always_day=true ' +
      'for _,e in pairs(s.find_entities_filtered{area={{-120,-120},{120,120}}}) do if e.type~="character" then e.destroy() end end ' +
      'local t={} for x=-120,119 do for y=-120,119 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) ' +
      'for _,e in pairs(s.find_entities_filtered{force="enemy"}) do e.destroy() end rcon.print("ok")',
  );
  await game.testSpawn({ x: 0, y: 0 });
  await poll();

  // 1. Three walks run one after another; only queue_done would wake the AI.
  await walk(15, 0, "east");
  await walk(15, 15, "south-east");
  await walk(0, 0, "home");
  await until("the queue to run out", 60, async () => kinds("queue_done").length > 0);
  assert.equal(kinds("task_done").length, 3, "three tasks done");
  assert.deepEqual(kinds("task_done").map((e) => e.data.title), ["east", "south-east", "home"], "in order");
  assert.equal(kinds("job_done").length, 0, "queued jobs don't send job_done (it would wake the AI each time)");
  const listed = await queue({ action: "list" });
  assert.ok(listed.tasks.every((t: any) => t.status === "done"), "listed as done");

  // 2. A task that can't start fails, pauses the queue, and the rest waits.
  await queue({ tool: "place", args: { item: "no-such-item", x: 5, y: 5 }, title: "bad" });
  await walk(10, 0, "after the bad one");
  await until("the failure", 30, async () => kinds("task_failed").length > 0);
  assert.match(kinds("task_failed")[0]!.data.reason, /No item called/);
  assert.equal((await queue({ action: "list" })).paused, true, "a failure pauses the queue");
  await Bun.sleep(2000);
  assert.ok(!kinds("task_started").some((e) => e.data.title === "after the bad one"), "nothing runs while paused");
  await queue({ action: "resume" });
  await until("the next task after resuming", 30, async () => kinds("task_done").some((e) => e.data.title === "after the bad one"));

  // 3. A direct job puts the running task back at the front; it runs again afterwards.
  await walk(100, 0, "far east");
  await until("the far walk to start", 20, async () => kinds("task_started").some((e) => e.data.title === "far east"));
  const direct = await game.tool("walk_to", { x: 10, y: 10 });
  assert.ok(direct.ok, "a direct job starts");
  const back = (await queue({ action: "list" })).tasks.find((t: any) => t.title === "far east");
  assert.equal(back.status, "queued", "the interrupted task waits in the queue");
  await until("the direct job", 30, async () => kinds("job_done").length > 0);
  await until("the far walk, resumed", 90, async () => kinds("task_done").some((e) => e.data.title === "far east"));

  // 4. Stop pauses the queue; moving and cancelling work on queued tasks.
  await walk(-100, 0, "far west");
  await until("the far west walk to start", 20, async () => kinds("task_started").some((e) => e.data.title === "far west"));
  await game.tool("stop", {});
  let q = await queue({ action: "list" });
  assert.equal(q.paused, true, "stop pauses the queue");
  assert.equal(q.tasks.find((t: any) => t.title === "far west").status, "queued", "the stopped task waits");
  const a = (await walk(0, 20, "a")).queued.id;
  const b = (await walk(0, -20, "b")).queued.id;
  q = await game.tool("queue", { action: "cancel", id: a }).then((r) => (r as any).result);
  assert.equal(q.tasks.find((t: any) => t.id === a).status, "cancelled");
  const open = q.tasks.filter((t: any) => t.status === "queued").map((t: any) => t.title);
  assert.deepEqual(open, ["far west", "b"], "order before moving");
  const cleared = await game.tool("queue", { action: "clear" });
  assert.ok(cleared.ok, "clear works");
  q = await queue({ action: "list" });
  assert.ok(!q.tasks.some((t: any) => t.status === "queued"), "clear cancels every open task");
  assert.ok(b > a);
  console.log("events:", events.map((e) => e.kind).join(" "));
  console.log("Tasks test passed.");
} catch (error) {
  console.error(error);
  console.error("events:", JSON.stringify(events).slice(-2500));
  console.error(server.log().slice(-1500));
  process.exitCode = 1;
} finally {
  await server.stop();
}
