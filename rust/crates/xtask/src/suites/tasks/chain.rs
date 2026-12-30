//! A queued task and its order never lose each other, wherever the order waits: under an evade, behind an arming, held for a refuelling
//! trip. Each way of ending what the engineer is at is tried on each. The rule for all: no task is "running" without a job that carries
//! it, and nothing cancelled goes on.
use super::*;
use crate::suites::util::modj;

/// `case(name, set, act)`: an engineer of its own with a far walk running as task a and task b behind it; `set` puts the order where it
/// waits, `act` ends it; what is left is noted.
const CASES: &str = r#"
local J, T, E, tools, chat = mod("job.jobs"), mod("job.tasks"), mod("crew.engineer"), mod("tool.tools"), mod("bridge_chat")
local s, out, id = game.surfaces[1], {}, 780
local function carried(rec, task)
  local seen = {}
  local function look(t)
    if type(t) ~= "table" or seen[t] then return false end
    seen[t] = true
    if t.task == task then return true end
    for _, x in pairs(t) do if look(x) then return true end end
    return false
  end
  return look(rec.job) or look(rec.held_order) or look(rec.starter)
end
local function hit(rec)
  local e = rec.entity
  local biter = s.create_entity{name = "small-biter", force = "enemy", position = {x = e.position.x + 12, y = e.position.y}}
  e.damage(2, game.forces.enemy, "physical", biter)
  biter.destroy()
  if not (rec.job and rec.job.kind == "evade") then error("no evade: " .. tostring(rec.job and rec.job.kind)) end
end
local function trip(rec)
  rec.held_order, rec.job = rec.job, nil
  J.start(rec, "walk", {x = -50, y = 0}, {held_order = true, origin = "PLAYER", since = game.tick, what = "a trip"})
end
local function over(rec)
  local kind = J.kinds[rec.job.kind]
  local tick = kind.tick
  kind.tick = function() return {} end
  J.tick()
  kind.tick = tick
end
local function player() return {index = 78, name = "t", valid = true, connected = true, admin = true, color = {1, 1, 1}, force = game.forces.player,
  surface = s, position = {x = 0, y = 0}, gui = {screen = {}}, print = function() end} end
local function case(name, set, act, run_tool)
  id = id + 1
  local rec = E.create(78, s, game.forces.player, {x = 6, y = 6}, {1, 1, 1}, "Chain " .. id, id)
  local run = T.run_tool
  local ok, err = pcall(function()
    T.add(id, "walk_to", {x = 100, y = 0}, "a", "owner")
    T.add(id, "walk_to", {x = 0, y = 100}, "b", "owner")
    if run_tool then T.run_tool = run_tool end
    T.tick()
    T.run_tool = run
    local q = storage.tasks[id]
    if q.list[1].status ~= "running" then error("a didn't start: " .. serpent.line(q.list[1])) end
    if set then set(rec) end
    storage.events = {}
    act(rec, q)
    local o = {job = rec.job and rec.job.kind or "none", held = rec.held_order ~= nil, paused = q.paused == true, lost = {}}
    for _, t in ipairs(q.list) do
      o[t.title] = t.status
      if t.status == "running" and not carried(rec, t.id) then o.lost[#o.lost + 1] = t.title end
    end
    o.first = q.list[1].title
    for _, ev in ipairs(storage.events) do
      if ev.engineer == id and ev.kind == "job_failed" then o.said = tostring(ev.data.job) end
    end
    out[name] = o
  end)
  T.run_tool = run
  if not ok then out[name] = {err = type(err) == "table" and err.message or tostring(err)} end
  if rec.entity and rec.entity.valid then rec.entity.destroy() end
  storage.tasks[id], storage.engineers[id], storage.engineer_order = nil, nil, nil
end
local function stop(rec) tools.run(rec.id, "stop", {}) end
local function cancel(rec, q) T.act(rec.id, "cancel", 1) end
local function clear(rec) T.act(rec.id, "clear") end
local function direct(rec) J.start(rec, "walk", {x = 20, y = 20}) end
local function die(rec) rec.entity.die() end
for name, set in pairs({evade = hit, trip = trip, both = function(rec) trip(rec) hit(rec) end}) do
  case(name .. " stop", set, stop)
  case(name .. " chat", set, function(rec) chat.player_says(player(), "stop", rec.id) end)
  case(name .. " new", set, function(rec) chat.clear(player(), rec.id) end)
  case(name .. " cancel", set, cancel)
  case(name .. " clear", set, clear)
  case(name .. " direct", set, direct)
  case(name .. " die", set, die)
end
case("evade cancel over", hit, function(rec, q) cancel(rec, q) over(rec) end)
case("evade over", hit, over)
-- A clear that arms first: the arming is what the tool starts, the clear waits behind it.
local function arms_first(eid)
  local rec = storage.engineers[eid]
  J.start(rec, "arm", {steps = {{action = "walk_to", x = 50, y = 50}}, tolerant = true, defense = "arm", describe = "arming"})
  rec.job.then_job = {kind = "clear", describe = "clearing the nests"}
end
local function clears(how)
  return function(rec)
    local tick = J.kinds.clear.tick
    J.kinds.clear.tick = how
    over(rec)
    J.tick()
    J.kinds.clear.tick = tick
  end
end
local function fails() mod("core.util").fail("too many of them") end
case("arm then fails", nil, clears(fails), arms_first)
case("arm then done", nil, clears(function() return {} end), arms_first)
case("arm fails", nil, function(rec)
  local tick = J.kinds.arm.tick
  J.kinds.arm.tick = fails
  J.tick()
  J.kinds.arm.tick = tick
end, arms_first)
case("arm stop", nil, stop, arms_first)
case("arm cancel", nil, cancel, arms_first)
case("arm die", nil, die, arms_first)
-- A save from before: a task said to be running that nothing carries.
case("old save", function(rec) rec.job = nil end, function() if T.migrate then T.migrate() end end)
rcon.print(helpers.table_to_json(out))
"#;

pub(super) async fn chain(server: &Server) -> R<()> {
    let code: String = CASES
        .lines()
        .filter(|l| !l.starts_with("--"))
        .collect::<Vec<_>>()
        .join(" ");
    let r = modj(server, &code).await?;
    // (What is wrong, all of it: one run shows every case.)
    let mut bad = Vec::new();
    let mut want = |name: &str, key: &str, value: Value| {
        if r[name][key] != value {
            bad.push(format!("{name}: {key} should be {value}: {}", r[name]));
        }
    };
    for place in ["evade", "trip", "both"] {
        for how in ["stop", "chat", "new", "die"] {
            let name = format!("{place} {how}");
            want(&name, "a", json!("queued"));
            want(&name, "first", json!("a"));
            want(&name, "paused", json!(true));
            want(&name, "job", json!("none"));
        }
        want(&format!("{place} die"), "said", json!("walking to (100,0)"));
        for how in ["cancel", "clear"] {
            want(&format!("{place} {how}"), "a", json!("cancelled"));
        }
        want(&format!("{place} cancel"), "b", json!("queued"));
        want(&format!("{place} clear"), "b", json!("cancelled"));
        let direct = format!("{place} direct");
        want(&direct, "a", json!("queued"));
        want(&direct, "first", json!("a"));
        want(&direct, "paused", json!(false));
        want(&direct, "job", json!("walk"));
        for how in ["stop", "chat", "new", "die", "cancel", "clear", "direct"] {
            want(&format!("{place} {how}"), "held", json!(false));
        }
    }
    // The evade goes on over a cancelled order; its end brings back what is wanted, and only that.
    want("evade cancel", "job", json!("evade"));
    want("evade cancel over", "job", json!("none"));
    want("evade cancel over", "a", json!("cancelled"));
    want("evade over", "job", json!("walk"));
    want("evade over", "a", json!("running"));
    want("arm then fails", "a", json!("failed"));
    want("arm then fails", "paused", json!(true));
    want("arm then done", "a", json!("done"));
    want("arm then done", "paused", json!(false));
    want("arm fails", "a", json!("failed"));
    want("arm fails", "paused", json!(true));
    want("arm stop", "a", json!("queued"));
    want("arm stop", "paused", json!(true));
    want("arm cancel", "a", json!("cancelled"));
    want("arm cancel", "job", json!("none"));
    want("arm die", "a", json!("queued"));
    want("arm die", "said", json!("clearing the nests"));
    want("old save", "a", json!("queued"));
    want("old save", "paused", json!(true));
    for (name, o) in r.as_object().into_iter().flatten() {
        if !list(&o["lost"]).is_empty() || !o["err"].is_null() {
            bad.push(format!(
                "{name}: a task runs with no job, or it raised: {o}"
            ));
        }
    }
    check!(
        "tasks/chain",
        bad.is_empty(),
        "{}\n{}",
        bad.len(),
        bad.join("\n")
    );
    println!("  no task and its order lose each other");
    Ok(())
}
