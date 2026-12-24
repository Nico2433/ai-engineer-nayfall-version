//! The task queue on a fresh map: queued walks run one after another without waking the AI (task_done rides
//! along, queue_done at the end), a failing task pauses the queue, a direct job puts the running task back at the front, stop
//! pauses the queue, and tasks can be moved and cancelled.
use super::util::{Feed, flat, int};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("tasks", StartOptions::port(ports::TASKS), body).await?;
    // (An agricultural tower is Space Age's.)
    let tower = StartOptions {
        space_age: true,
        ..StartOptions::port(ports::TASKS)
    };
    with_server("tasks-tower", tower, by_a_tower).await
}

async fn queue(feed: &Feed, args: Value) -> R<Value> {
    let r = feed.game.tool("queue", args.clone()).await?;
    check!("tasks/queue", r.ok, "queue {args}: {}", r.error);
    Ok(r.result)
}

async fn walk(feed: &Feed, x: i64, y: i64, title: &str) -> R<Value> {
    queue(
        feed,
        json!({"tool": "walk_to", "args": {"x": x, "y": y}, "title": title}),
    )
    .await
}

fn started(title: &'static str) -> impl Fn(&Feed) -> bool {
    move |f| f.field("task_started", "title").contains(&json!(title))
}

fn done(title: &'static str) -> impl Fn(&Feed) -> bool {
    move |f| f.field("task_done", "title").contains(&json!(title))
}

/// The queue's task list: the answer must have one (the TS suite reads `.tasks.find` / `.every` and throws on anything else).
fn tasks_of(q: &Value) -> R<&Vec<Value>> {
    q["tasks"]
        .as_array()
        .ok_or_else(|| format!("[tasks/queue] the queue's answer has no task list: {q}"))
}

fn status_of(q: &Value, title: &str) -> R<Value> {
    Ok(tasks_of(q)?
        .iter()
        .find(|t| t["title"] == title)
        .map(|t| t["status"].clone())
        .unwrap_or(Value::Null))
}

async fn body(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("tasks-test"));
    server.lua("rcon.print(1)").await?;
    // Flat empty ground so walks are quick and sure.
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;

    // 1. Three walks run one after another; only queue_done would wake the AI.
    walk(&feed, 15, 0, "east").await?;
    walk(&feed, 15, 15, "south-east").await?;
    walk(&feed, 0, 0, "home").await?;
    feed.until(server, "the queue to run out", 60.0, |f| {
        f.count("queue_done") > 0
    })
    .await?;
    check_eq!("tasks/done", feed.count("task_done"), 3, "three tasks done");
    check_eq!(
        "tasks/order",
        feed.field("task_done", "title"),
        vec![json!("east"), json!("south-east"), json!("home")],
        "in order"
    );
    check_eq!(
        "tasks/no-job-done",
        feed.count("job_done"),
        0,
        "queued jobs don't send job_done (it would wake the AI each time)"
    );
    let listed = queue(&feed, json!({"action": "list"})).await?;
    check!(
        "tasks/listed",
        tasks_of(&listed)?.iter().all(|t| t["status"] == "done"),
        "listed as done"
    );

    // 2. A task that can't start fails, pauses the queue, and the rest waits.
    queue(
        &feed,
        json!({"tool": "place", "args": {"item": "no-such-item", "x": 5, "y": 5}, "title": "bad"}),
    )
    .await?;
    walk(&feed, 10, 0, "after the bad one").await?;
    feed.until(server, "the failure", 30.0, |f| f.count("task_failed") > 0)
        .await?;
    check_match!(
        "tasks/failure-reason",
        feed.of("task_failed")[0]["data"]["reason"]
            .as_str()
            .unwrap_or(""),
        "No item called",
        "the reason names the item"
    );
    check_eq!(
        "tasks/failure-pauses",
        queue(&feed, json!({"action": "list"})).await?["paused"],
        json!(true),
        "a failure pauses the queue"
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    check!(
        "tasks/paused-idle",
        !feed
            .field("task_started", "title")
            .contains(&json!("after the bad one")),
        "nothing runs while paused"
    );
    queue(&feed, json!({"action": "resume"})).await?;
    feed.until(
        server,
        "the next task after resuming",
        30.0,
        done("after the bad one"),
    )
    .await?;

    // 3. A direct job puts the running task back at the front; it runs again afterwards.
    walk(&feed, 100, 0, "far east").await?;
    feed.until(server, "the far walk to start", 20.0, started("far east"))
        .await?;
    let direct = feed.game.tool("walk_to", json!({"x": 10, "y": 10})).await?;
    check!("tasks/direct-starts", direct.ok, "a direct job starts");
    let back = status_of(&queue(&feed, json!({"action": "list"})).await?, "far east")?;
    check_eq!(
        "tasks/interrupted-waits",
        back,
        json!("queued"),
        "the interrupted task waits in the queue"
    );
    feed.until(server, "the direct job", 30.0, |f| f.count("job_done") > 0)
        .await?;
    feed.until(server, "the far walk, resumed", 90.0, done("far east"))
        .await?;

    // 4. Stop pauses the queue; moving and cancelling work on queued tasks.
    walk(&feed, -100, 0, "far west").await?;
    feed.until(
        server,
        "the far west walk to start",
        20.0,
        started("far west"),
    )
    .await?;
    feed.game.tool("stop", json!({})).await?;
    let mut q = queue(&feed, json!({"action": "list"})).await?;
    check_eq!(
        "tasks/stop-pauses",
        q["paused"],
        json!(true),
        "stop pauses the queue"
    );
    check_eq!(
        "tasks/stopped-waits",
        status_of(&q, "far west")?,
        json!("queued"),
        "the stopped task waits"
    );
    let a = walk(&feed, 0, 20, "a").await?["queued"]["id"].clone();
    let b = walk(&feed, 0, -20, "b").await?["queued"]["id"].clone();
    q = feed
        .game
        .tool("queue", json!({"action": "cancel", "id": a}))
        .await?
        .result;
    let cancelled = tasks_of(&q)?
        .iter()
        .find(|t| t["id"] == a)
        .map(|t| t["status"].clone())
        .unwrap_or(Value::Null);
    check_eq!(
        "tasks/cancelled",
        cancelled,
        json!("cancelled"),
        "a cancelled task says so"
    );
    let open: Vec<Value> = tasks_of(&q)?
        .iter()
        .filter(|t| t["status"] == "queued")
        .map(|t| t["title"].clone())
        .collect();
    check_eq!(
        "tasks/order-before-moving",
        open,
        vec![json!("far west"), json!("b")],
        "order before moving"
    );
    let cleared = feed.game.tool("queue", json!({"action": "clear"})).await?;
    check!("tasks/clear-works", cleared.ok, "clear works");
    q = queue(&feed, json!({"action": "list"})).await?;
    check!(
        "tasks/clear-cancels",
        !tasks_of(&q)?.iter().any(|t| t["status"] == "queued"),
        "clear cancels every open task"
    );
    check!("tasks/ids-grow", int(&b) > int(&a), "task ids grow");
    fed_furnace(server, &mut feed).await?;
    long_craft(server, &mut feed).await?;
    empty_take(server, &mut feed).await?;
    store_all(server, &mut feed).await?;
    obstructed(server, &mut feed).await?;
    big_blocker(server, &mut feed).await?;
    shore(server, &mut feed).await?;
    pipe_rings(server, &mut feed).await?;
    shut_in(server, &mut feed).await?;
    waits_on_crafts(server, &mut feed).await?;
    line(server, &mut feed).await?;
    goal_parts(server, &mut feed).await?;
    stopped(server, &mut feed).await?;
    over_build_order(server, &mut feed).await?;
    println!("events: {}", feed.kinds());
    println!("Tasks test passed.");
    Ok(())
}

/// A furnace an inserter keeps fed from a full chest never stops: a take of far more than it holds gets what was in it and
/// the steps after it go on (the owner's game: it stood at one furnace for 500 bricks).
const FED: &str = "local s, f = game.surfaces[1], game.forces.player \
    local m = s.create_entity{name = 'stone-furnace', position = {10, 0}, force = f} m.get_fuel_inventory().insert{name = 'coal', count = 20} \
    m.get_inventory(defines.inventory.crafter_input).insert{name = 'stone', count = 10} \
    local c = s.create_entity{name = 'wooden-chest', position = {12.5, 0.5}, force = f} c.insert{name = 'stone', count = 800} \
    local i = s.create_entity{name = 'burner-inserter', position = {11.5, 0.5}, direction = defines.direction.east, force = f} \
    i.get_fuel_inventory().insert{name = 'coal', count = 20} \
    local other = s.create_entity{name = 'wooden-chest', position = {0.5, 8.5}, force = f} other.insert{name = 'iron-plate', count = 30} \
    storage.test_fed = {i = i, m = m, c = c} game.speed = 1 rcon.print(1)";

async fn fed_furnace(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    server.lua(FED).await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let fed = server
        .lua("local t = storage.test_fed rcon.print(tostring(t.i.pickup_target == t.c) .. ' ' .. tostring(t.i.drop_target == t.m))")
        .await?;
    check_eq!(
        "tasks/fed-setup",
        fed.trim(),
        "true true",
        "the inserter feeds the furnace"
    );
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool(
            "steps",
            json!({"steps": [
                {"action": "take", "x": 10, "y": 0, "item": "stone-brick", "count": 500},
                {"action": "take", "x": 0.5, "y": 8.5, "item": "iron-plate", "count": 30}
            ]}),
        )
        .await?;
    check!("tasks/fed-starts", r.ok, "{}", r.error);
    // (What the furnace holds is a few crafts of 3.2 s: the whole list is a matter of seconds.)
    feed.until(server, "both takes", 45.0, |f| f.count("job_done") > done)
        .await?;
    let out = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or(Value::Null);
    let bricks = out["results"][0]["taken"][0]["count"].as_i64().unwrap_or(0);
    check!(
        "tasks/fed-bricks",
        (1..30).contains(&bricks),
        "what was in it: {out}"
    );
    check_match!(
        "tasks/fed-note",
        out["results"][0]["note"].as_str().unwrap_or(""),
        "still being made there",
        "{out}"
    );
    check_eq!(
        "tasks/fed-next",
        out["results"][1]["taken"][0]["count"],
        json!(30),
        "{out}"
    );
    Ok(())
}

/// 30 gun turrets are 4 minutes of crafting, past the 3 a step has without progress: fetched from a chest first, they are all
/// made. A queue that stands still (no crafting speed) still ends at the limit.
const LONG_CRAFT: &str = "local s, f = game.surfaces[1], game.forces.player f.recipes['gun-turret'].enabled = true \
    local c = s.create_entity{name = 'steel-chest', position = {6.5, 0.5}, force = f} \
    c.insert{name = 'iron-plate', count = 1200} c.insert{name = 'copper-plate', count = 600} storage.test_chest = c \
    game.speed = 20 rcon.print(1)";

const GIVE_CHEST: &str = "local _, rec = next(storage.engineers) rec.entity.clear_items_inside() \
    rec.entity.force.recipes['gun-turret'].enabled = true mod('memory').designate(rec, game.surfaces[1].find_entities_filtered{name = 'steel-chest'}[1], 'storage') \
    rcon.print(1)";

async fn long_craft(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    server.lua(LONG_CRAFT).await?;
    let given = server.mod_lua(GIVE_CHEST).await?;
    check_eq!(
        "tasks/long-craft-setup",
        given.trim(),
        "1",
        "the chest is given"
    );
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool("craft", json!({"recipe": "gun-turret", "count": 30}))
        .await?;
    check!("tasks/long-craft-starts", r.ok, "{}", r.error);
    check_match!(
        "tasks/long-craft-estimate",
        r.result["craft_time"].as_str().unwrap_or(""),
        "about \\d+ min",
        "{}",
        r.result
    );
    feed.until(server, "the turrets", 120.0, |f| f.count("job_done") > done)
        .await?;
    let have = server
        .mod_lua("local _, rec = next(storage.engineers) rcon.print(rec.entity.get_item_count('gun-turret'))")
        .await?;
    check_eq!("tasks/long-craft-made", have.trim(), "30", "all of them");
    check_eq!(
        "tasks/long-craft-no-fail",
        feed.count("job_failed"),
        0,
        "no step timed out"
    );

    server
        .lua("local c = game.surfaces[1].find_entities_filtered{name = 'steel-chest'}[1] \
              c.insert{name = 'iron-plate', count = 900} c.insert{name = 'copper-plate', count = 300} \
              game.forces.player.manual_crafting_speed_modifier = -1 rcon.print(1)")
        .await?;
    let r = feed
        .game
        .tool("craft", json!({"recipe": "gun-turret", "count": 20}))
        .await?;
    check!("tasks/stalled-craft-starts", r.ok, "{}", r.error);
    feed.until(server, "the stalled craft to fail", 120.0, |f| {
        f.count("job_failed") > 0
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e.to_string())
        .unwrap_or_default();
    check_match!("tasks/stalled-craft", why, "took over 3 minutes", "{why}");
    server
        .lua("game.forces.player.manual_crafting_speed_modifier = 0 rcon.print(1)")
        .await?;
    feed.game.tool("stop", json!({"crafting": true})).await?;
    Ok(())
}

/// Three furnaces in a list, the first with nothing ready: it is passed over, the other two are collected.
const EMPTY_FIRST: &str = "local s, f = game.surfaces[1], game.forces.player \
    for i = 0, 2 do local m = s.create_entity{name = 'stone-furnace', position = {4 + 4 * i, 0}, force = f} \
      if i > 0 then m.get_output_inventory().insert{name = 'stone-brick', count = 5} end end game.speed = 1 rcon.print(1)";

async fn empty_take(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    server.lua(EMPTY_FIRST).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let takes: Vec<Value> = [4, 8, 12]
        .iter()
        .map(|x| json!({"action": "take", "x": x, "y": 0, "item": "stone-brick"}))
        .collect();
    let r = feed.game.tool("steps", json!({"steps": takes})).await?;
    check!("tasks/empty-take-starts", r.ok, "{}", r.error);
    feed.until(server, "the three takes", 45.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let out = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or(Value::Null);
    check_eq!(
        "tasks/empty-take-goes-on",
        feed.count("job_failed"),
        failed,
        "the list goes on"
    );
    check_eq!(
        "tasks/empty-take-count",
        out["nothing_ready"],
        json!(1),
        "{out}"
    );
    check_eq!(
        "tasks/empty-take-rest",
        out["results"][1]["taken"][0]["count"],
        json!(5),
        "{out}"
    );

    // With a count, over several machines, the same: the first idle and empty, the other two collected.
    server.lua(&flat(120, true)).await?;
    server.lua(EMPTY_FIRST).await?;
    let takes: Vec<Value> = [4, 8, 12]
        .iter()
        .map(|x| json!({"action": "take", "x": x, "y": 0, "item": "stone-brick", "count": 500}))
        .collect();
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed.game.tool("steps", json!({"steps": takes})).await?;
    check!("tasks/empty-counted-starts", r.ok, "{}", r.error);
    feed.until(server, "the three counted takes", 90.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    check_eq!(
        "tasks/empty-counted-goes-on",
        feed.count("job_failed"),
        failed,
        "the round goes on"
    );
    let out = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or(Value::Null);
    check_eq!(
        "tasks/empty-counted-count",
        out["nothing_ready"],
        json!(1),
        "{out}"
    );
    check_eq!(
        "tasks/empty-counted-rest",
        out["results"][1]["taken"][0]["count"],
        json!(5),
        "{out}"
    );

    // All three empty by now: the list fails and says why, with a count or without.
    for count in [true, false] {
        let takes: Vec<Value> = [4, 8, 12]
            .iter()
            .map(|x| {
                let mut s = json!({"action": "take", "x": x, "y": 0, "item": "stone-brick"});
                if count {
                    s["count"] = json!(500);
                }
                s
            })
            .collect();
        let failed = feed.count("job_failed");
        let r = feed.game.tool("steps", json!({"steps": takes})).await?;
        check!("tasks/empty-all-starts", r.ok, "{}", r.error);
        feed.until(server, "the empty round to fail", 90.0, |f| {
            f.count("job_failed") > failed
        })
        .await?;
        let why = feed
            .of("job_failed")
            .last()
            .map(|e| e.to_string())
            .unwrap_or_default();
        check_match!(
            "tasks/empty-all",
            why,
            "none of the takes of it found any ready",
            "{why}"
        );
    }

    // Alone it fails as it did.
    let failed = feed.count("job_failed");
    feed.game
        .tool("take", json!({"x": 4, "y": 0, "item": "stone-brick"}))
        .await?;
    feed.until(server, "the lone take to fail", 45.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    Ok(())
}

/// Six kinds carried (three of them raw: those are what stays out), a chest with three free slots, and a given chest holding more of the same: `insert all` fills the chest
/// in one job, says what did not fit, and takes nothing from anywhere.
const STORE: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.clear_items_inside() \
    for _, n in ipairs({'iron-plate', 'copper-plate', 'coal', 'wood', 'stone', 'iron-gear-wheel'}) do e.insert{name = n, count = 40} end \
    local c = s.create_entity{name = 'wooden-chest', position = {6.5, 0.5}, force = e.force} c.get_inventory(defines.inventory.chest).set_bar(4) \
    local base = s.create_entity{name = 'steel-chest', position = {6.5, 4.5}, force = e.force} base.insert{name = 'iron-plate', count = 500} \
    mod('memory').designate(rec, base, 'storage') storage.test_store = {c = c, base = base} rcon.print(1)";

async fn store_all(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let given = server.mod_lua(STORE).await?;
    check_eq!("tasks/store-setup", given.trim(), "1", "set up");
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool("insert", json!({"x": 6.5, "y": 0.5, "all": true}))
        .await?;
    check!("tasks/store-starts", r.ok, "{}", r.error);
    feed.until(server, "everything to be put in", 45.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let out = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or(Value::Null);
    check_match!(
        "tasks/store-in",
        out["inserted"].as_str().unwrap_or(""),
        "^3 kinds, 120 items",
        "{out}"
    );
    check_eq!(
        "tasks/store-left",
        out["did_not_fit"],
        json!("3 kinds, 120 items: coal x40, stone x40, wood x40"),
        "the raw things are what stays: {out}"
    );
    let after = server
        .mod_lua("local t = storage.test_store rcon.print(t.c.get_inventory(defines.inventory.chest).get_item_count() .. ' ' .. t.base.get_item_count('iron-plate'))")
        .await?;
    check_eq!(
        "tasks/store-only-carried",
        after.trim(),
        "120 500",
        "the base chest is untouched"
    );

    let r = feed
        .game
        .tool(
            "insert",
            json!({"x": 6.5, "y": 0.5, "all": true, "item": "coal"}),
        )
        .await?;
    check!(
        "tasks/store-item-and-all",
        !r.ok,
        "all and an item together"
    );
    Ok(())
}

/// A chest asked for just inside the edge of a rocket silo, two tiles from another chest: the silo is what's named.
const BIG: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.clear_items_inside() \
    e.insert{name = 'wooden-chest', count = 1} s.create_entity{name = 'rocket-silo', position = {10.5, 0.5}, force = e.force} \
    s.create_entity{name = 'wooden-chest', position = {4.5, 3.5}, force = e.force} rcon.print(1)";

async fn big_blocker(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let set = server.mod_lua(BIG).await?;
    check_eq!("tasks/big-blocker-setup", set.trim(), "1", "set up");
    let failed = feed.count("job_failed");
    let r = feed
        .game
        .tool("place", json!({"item": "wooden-chest", "x": 6.5, "y": 3.5}))
        .await?;
    check!("tasks/big-blocker-starts", r.ok, "{}", r.error);
    feed.until(server, "the place to fail", 45.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e.to_string())
        .unwrap_or_default();
    check_match!(
        "tasks/big-blocker",
        why,
        "in the way: rocket-silo \\(x ",
        "{why}"
    );
    check!(
        "tasks/big-blocker-only",
        !why.contains("wooden-chest ("),
        "the chest beside it is not in the way: {why}"
    );
    check_match!("tasks/big-blocker-free", why, "nearest free spot", "{why}");
    Ok(())
}

/// A ring of its own furnaces and drills round the engineer: told to walk out it takes one down, leaves, and puts it back
/// with what it held. Ringed by water it says water; ringed by another force's walls it names them and takes nothing down.
/// A goal's oil row as it stood when this stopped it (tiles from (33,-4): p pipe, ~ water, the refinery beside): the
/// engineer at the shore, inside a water tile's box as the game allows, with open ground south-east. Not shut in.
const SHORE: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.clear_items_inside() e.insert{name = 'pipe', count = 1} \
    local rows = {'.........~~~~~~~~~~', '.........~~~~~~~~~~', '...ppppp.~~~~~~~~~~', '.p.......~~~~~~~~~~', '.pp...ppp~~~~~~~~~~', 'p.......p~~~~~~~~~~', '.ppppppp.~~~~~~~~~~', 'pp.....pp~~~~~~~~~~', 'p.p...p.p~~~~~~~~~~', 'p.p...p.p~~~~~~~~~~', 'p.p...p.p..........', 'p.p.p.p.p.p.p.p....', 'p.....p.p.p.p.p....', 'p.....p.p.p.p.p....', '......p.p.p.p.p....', 'pp....p.p.p.p.p....', 'pp....p.p.p.p.p....', '.p.p.pppp.p.p.p....', '.p.......pp.p......'} \
    local water = {} for r, row in ipairs(rows) do for c = 1, #row do local ch, x, y = row:sub(c, c), 32 + c, r - 5 \
      if ch == '~' then water[#water + 1] = {name = 'water', position = {x, y}} \
      elseif ch == 'p' then s.create_entity{name = 'pipe', position = {x + 0.5, y + 0.5}, force = e.force} end end end \
    s.create_entity{name = 'oil-refinery', position = {37.5, 10.5}, force = e.force} s.set_tiles(water) \
    e.teleport({42.00390625, 5.578125}) rcon.print(1)";

async fn placed(server: &Server, feed: &mut Feed, tool: &str, args: Value) -> R<(bool, String)> {
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed.game.tool(tool, args).await?;
    check!("tasks/pipes-starts", r.ok, "{}", r.error);
    feed.until(server, "the placing to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let ok = feed.count("job_done") > done;
    let kind = if ok { "job_done" } else { "job_failed" };
    let said = feed.of(kind).last().map(|e| e.to_string());
    Ok((ok, said.unwrap_or_default()))
}

async fn shore(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    check_eq!(
        "tasks/shore-setup",
        server.mod_lua(SHORE).await?.trim(),
        "1",
        "set up"
    );
    let verdict =
        "local _, rec = next(storage.engineers) rcon.print(tostring(mod('shut_in').start(rec)))";
    check_eq!(
        "tasks/shore",
        server.mod_lua(verdict).await?.trim(),
        "nil",
        "not shut in"
    );

    // Really walled in, by what it may not take down, a build spot just out of reach: it walks as far as it can, as a
    // build walk did before it looked for that, and builds from there.
    server.lua(&flat(120, true)).await?;
    let walled = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface e.teleport({0.5, 0.5}) e.clear_items_inside() e.insert{name = 'pipe', count = 1} \
        local other = game.forces.other or game.create_force('other') e.force.set_friend(other, true) other.set_friend(e.force, true) \
        for x = -2, 2 do for y = -2, 2 do if math.abs(x) == 2 or math.abs(y) == 2 then \
          s.create_entity{name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = other} end end end rcon.print(1)";
    check_eq!(
        "tasks/walled-setup",
        server.mod_lua(walled).await?.trim(),
        "1",
        "set up"
    );
    let (ok, said) = placed(
        server,
        feed,
        "place",
        json!({"item": "pipe", "x": 10.5, "y": 0.5}),
    )
    .await?;
    check!("tasks/walled-build", ok, "built from inside: {said}");

    // Closed in by its own machines, a build far off: straight first, then it takes one down.
    server.lua(&flat(120, true)).await?;
    let ringed = RING.replace(
        "e.teleport({0, 0})",
        "e.teleport({0, 0}) e.insert{name = 'pipe', count = 1}",
    );
    check_eq!(
        "tasks/ringed-setup",
        server.mod_lua(&ringed).await?.trim(),
        "1",
        "set up"
    );
    let (ok, said) = placed(
        server,
        feed,
        "place",
        json!({"item": "pipe", "x": 30.5, "y": 0.5}),
    )
    .await?;
    check!("tasks/ringed-build", ok, "it gets out and builds: {said}");
    check_match!(
        "tasks/ringed-said",
        said,
        "I was shut in: took down .* put it back",
        "{said}"
    );
    Ok(())
}

/// Pipes left in the pack and on the ground round (0,0), and where the engineer is: "16 0 out".
const PIPES: &str = "local _, rec = next(storage.engineers) local e = rec.entity local p = e.position \
    rcon.print(e.surface.count_entities_filtered{name = 'pipe', area = {{-3, -3}, {4, 4}}} .. ' ' .. e.get_item_count('pipe') .. ' ' .. \
    ((p.x > -1.5 and p.x < 2.5 and p.y > -1.5 and p.y < 2.5) and 'in' or 'out'))";

async fn pipe_rings(server: &Server, feed: &mut Feed) -> R<()> {
    let ring: Vec<(f64, f64)> = [
        (-2, -2),
        (-1, -2),
        (0, -2),
        (1, -2),
        (2, -2),
        (2, -1),
        (2, 0),
        (2, 1),
        (2, 2),
        (1, 2),
        (0, 2),
        (-1, 2),
        (-2, 2),
        (-2, 1),
        (-2, 0),
        (-2, -1),
    ]
    .iter()
    .map(|&(x, y)| (x as f64 + 0.5, y as f64 + 0.5))
    .collect();
    // Laying a ring round itself by a build order: it doesn't end up inside.
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let open = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0.5, 0.5}) e.clear_items_inside() e.insert{name = 'pipe', count = 16} rcon.print(1)";
    check_eq!(
        "tasks/ring-setup",
        server.mod_lua(open).await?.trim(),
        "1",
        "set up"
    );
    let steps: Vec<Value> = ring
        .iter()
        .map(|&(x, y)| json!({"action": "place", "item": "pipe", "x": x, "y": y}))
        .collect();
    let (ok, said) = placed(server, feed, "steps", json!({"steps": steps})).await?;
    check!("tasks/ring-built", ok, "{said}");
    check_eq!(
        "tasks/ring-outside",
        server.mod_lua(PIPES).await?.trim(),
        "16 0 out",
        "the whole ring, and not inside it"
    );

    // Already inside one: a pipe comes down and goes back.
    let inside = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0.5, 0.5}) rcon.print(1)";
    check_eq!(
        "tasks/ring-inside-setup",
        server.mod_lua(inside).await?.trim(),
        "1",
        "set up"
    );
    let (ok, said) = placed(server, feed, "walk_to", json!({"x": 20, "y": 0})).await?;
    check!("tasks/ring-leaves", ok, "it gets out: {said}");
    check_match!(
        "tasks/ring-said",
        said,
        "I was shut in: took down pipe .* put it back",
        "{said}"
    );
    check_eq!(
        "tasks/ring-whole",
        server.mod_lua(PIPES).await?.trim(),
        "16 0 out",
        "the ring as it was"
    );
    Ok(())
}

const RING: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface e.clear_items_inside() e.teleport({0, 0}) \
    for x = -2, 2, 2 do for y = -2, 2, 2 do if x ~= 0 or y ~= 0 then \
      local drill = x == 0 local m = s.create_entity{name = drill and 'burner-mining-drill' or 'stone-furnace', position = {x, y}, force = e.force} \
      m.get_fuel_inventory().insert{name = 'coal', count = 7} \
      if not drill then m.get_output_inventory().insert{name = 'iron-plate', count = 3} end end end end rcon.print(1)";

/// Each of the eight as it was: how many there are, their fuel and their plates.
const WHOLE: &str = "local n, coal, plates = 0, 0, 0 for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = {'stone-furnace', 'burner-mining-drill'}}) do \
    n = n + 1 coal = coal + m.get_fuel_inventory().get_item_count('coal') + (m.burner.currently_burning and 1 or 0) \
    if m.type == 'furnace' then plates = plates + m.get_output_inventory().get_item_count('iron-plate') end end \
    local _, rec = next(storage.engineers) rcon.print(n .. ' ' .. coal .. ' ' .. plates .. ' ' .. rec.entity.get_main_inventory().get_item_count())";

async fn walk_out(server: &Server, feed: &mut Feed, setup: &str) -> R<(bool, String)> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let set = server.mod_lua(setup).await?;
    check_eq!("tasks/shut-setup", set.trim(), "1", "set up");
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed.game.tool("walk_to", json!({"x": 20, "y": 0})).await?;
    check!("tasks/shut-starts", r.ok, "{}", r.error);
    feed.until(server, "the walk to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let ok = feed.count("job_done") > done;
    let kind = if ok { "job_done" } else { "job_failed" };
    Ok((
        ok,
        feed.of(kind)
            .last()
            .map(|e| e.to_string())
            .unwrap_or_default(),
    ))
}

async fn shut_in(server: &Server, feed: &mut Feed) -> R<()> {
    let (ok, said) = walk_out(server, feed, RING).await?;
    check!("tasks/shut-out", ok, "it gets out and arrives: {said}");
    check_match!(
        "tasks/shut-said",
        said,
        "I was shut in: took down .* put it back",
        "{said}"
    );
    let whole = server.mod_lua(WHOLE).await?;
    check_eq!(
        "tasks/shut-whole",
        whole.trim(),
        "8 56 18 0",
        "the ring as it was, nothing left in the pack"
    );

    let water = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) local t = {} \
        for x = -4, 3 do for y = -4, 3 do if x < -2 or x > 1 or y < -2 or y > 1 then t[#t + 1] = {name = 'water', position = {x, y}} end end end \
        e.surface.set_tiles(t) rcon.print(1)";
    let (ok, said) = walk_out(server, feed, water).await?;
    check!(
        "tasks/shut-water",
        !ok && said.contains("water/lava or cliffs"),
        "{said}"
    );

    let walls = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface e.teleport({0, 0}) \
        local other = game.forces.other or game.create_force('other') \
        e.force.set_friend(other, true) other.set_friend(e.force, true) \
        for x = -2, 2 do for y = -2, 2 do if math.abs(x) == 2 or math.abs(y) == 2 then \
          s.create_entity{name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = other} end end end rcon.print(1)";
    let (ok, said) = walk_out(server, feed, walls).await?;
    check!("tasks/shut-walls", !ok, "{said}");
    check_match!(
        "tasks/shut-walls-named",
        said,
        "shut in by stone-wall \\(not yours\\) at",
        "{said}"
    );
    let left = server
        .lua("rcon.print(game.surfaces[1].count_entities_filtered{name = 'stone-wall'})")
        .await?;
    check_eq!(
        "tasks/shut-walls-whole",
        left.trim(),
        "16",
        "nothing is touched"
    );

    // The last wall of a ring round itself: it steps outside before it puts it there.
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    let open = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) e.clear_items_inside() e.insert{name = 'stone-wall', count = 1} \
        for x = -2, 2 do for y = -2, 2 do if (math.abs(x) == 2 or math.abs(y) == 2) and not (x == 2 and y == 0) then \
          e.surface.create_entity{name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = e.force} end end end rcon.print(1)";
    check_eq!(
        "tasks/shut-last-setup",
        server.mod_lua(open).await?.trim(),
        "1",
        "set up"
    );
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool("place", json!({"item": "stone-wall", "x": 2.5, "y": 0.5}))
        .await?;
    check!("tasks/shut-last-starts", r.ok, "{}", r.error);
    feed.until(server, "the last wall", 60.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let outside = server
        .mod_lua("local _, rec = next(storage.engineers) local p = rec.entity.position rcon.print(tostring(p.x < -1 or p.x > 2 or p.y < -1 or p.y > 2))")
        .await?;
    check_eq!(
        "tasks/shut-last",
        outside.trim(),
        "true",
        "it stands outside the ring"
    );
    Ok(())
}

/// A place step whose building is crafted after five minutes of gears: it waits, says for what, and places it. With no room
/// for what is crafted the queue stands, and the step is cut at the limit saying so.
const BEHIND_GEARS: &str = "local _, rec = next(storage.engineers) local e = rec.entity e.teleport({0, 0}) e.clear_items_inside() \
    e.force.recipes['gun-turret'].enabled = true e.insert{name = 'iron-plate', count = 1220} e.insert{name = 'copper-plate', count = 10} \
    local crafts = mod('job/crafts') crafts.order(rec, {recipe = 'iron-gear-wheel', count = 600, by = 'request', quiet = true}) \
    crafts.order(rec, {recipe = 'gun-turret', count = 1, by = 'request', quiet = true}) game.speed = 20 rcon.print(1)";

async fn waits_on_crafts(server: &Server, feed: &mut Feed) -> R<()> {
    let steps = json!({"steps": [{"action": "place", "item": "gun-turret", "x": 5, "y": 0}]});
    for stands in [false, true] {
        feed.game.tool("stop", json!({"crafting": true})).await?;
        server.lua(&flat(120, true)).await?;
        feed.game.tool("stop", json!({})).await?;
        check_eq!(
            "tasks/wait-setup",
            server.mod_lua(BEHIND_GEARS).await?.trim(),
            "1",
            "set up"
        );
        if stands {
            server
                .mod_lua("local _, rec = next(storage.engineers) local inv = rec.entity.get_main_inventory() for i = 1, #inv do if not inv[i].valid_for_read then inv[i].set_stack{name = 'stone', count = 50} end end rcon.print(1)")
                .await?;
        }
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let r = feed.game.tool("steps", steps.clone()).await?;
        check!("tasks/wait-starts", r.ok, "{}", r.error);
        if !stands {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let seen = feed
                .game
                .tool("observe", json!({}))
                .await?
                .result
                .to_string();
            check_match!(
                "tasks/wait-said",
                seen,
                "waiting for 1 gun-turret being crafted, about \\d+ (min|s) left",
                "{seen}"
            );
        }
        feed.until(server, "the place step to end", 120.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        if stands {
            let why = feed
                .of("job_failed")
                .last()
                .map(|e| e.to_string())
                .unwrap_or_default();
            check_match!(
                "tasks/wait-stands",
                why,
                "took over 3 minutes.*crafting stands still: no room in my inventory",
                "{why}"
            );
        } else {
            check_eq!(
                "tasks/wait-placed",
                feed.count("job_failed"),
                failed,
                "it is not cut while the queue advances"
            );
        }
    }
    feed.game.tool("stop", json!({"crafting": true})).await?;
    Ok(())
}

/// A 3x3 asked over a row of five belts (three under it) and beside a 2x2 furnace: the refusal gives the tiles it takes and each thing's.
const OBSTRUCTED: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.teleport({0, 0}) e.clear_items_inside() \
    e.insert{name = 'assembling-machine-1', count = 1} for x = 5, 9 do s.create_entity{name = 'transport-belt', position = {x + 0.5, 4.5}, force = e.force} end \
    s.create_entity{name = 'stone-furnace', position = {10, 7}, force = e.force} game.speed = 10 rcon.print(1)";

async fn obstructed(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    check_eq!(
        "tasks/areas-setup",
        server.mod_lua(OBSTRUCTED).await?.trim(),
        "1",
        "set up"
    );
    let failed = feed.count("job_failed");
    let r = feed
        .game
        .tool(
            "place",
            json!({"item": "assembling-machine-1", "x": 8.5, "y": 5.5}),
        )
        .await?;
    check!("tasks/areas-starts", r.ok, "{}", r.error);
    feed.until(server, "the place to fail", 45.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"]["reason"].as_str().unwrap_or("").to_string())
        .unwrap_or_default();
    let want = "Can't place assembling-machine-1 at (8.5,5.5), which takes the tiles x 7 to 10, y 4 to 7 (edge to edge); in the way: 3 transport-belt (x 7 to 10, y 4 to 5), stone-furnace (x 9 to 11, y 6 to 8). The nearest free spot: ";
    check!("tasks/areas", why.starts_with(want), "{why}");
    Ok(())
}

/// Belts across the spot asked, a tower's planting area just east of it: the free spot named is west, not the one east
/// that `place` would refuse.
const BY_TOWER: &str = "local _, rec = next(storage.engineers) local e, s = rec.entity, rec.entity.surface e.teleport({0, 0}) e.clear_items_inside() \
    e.insert{name = 'assembling-machine-1', count = 1} for y = -12, 12 do s.create_entity{name = 'transport-belt', position = {7.5, y + 0.5}, force = e.force} end \
    s.create_entity{name = 'agricultural-tower', position = {20.5, 0.5}, force = e.force} game.speed = 10 rcon.print(1)";

async fn by_a_tower(server: &Server) -> R<()> {
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    let mut feed = Feed::new(server.game("tasks-test"));
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    check_eq!(
        "tasks/tower-setup",
        server.mod_lua(BY_TOWER).await?.trim(),
        "1",
        "set up"
    );
    let failed = feed.count("job_failed");
    let r = feed
        .game
        .tool(
            "place",
            json!({"item": "assembling-machine-1", "x": 8.5, "y": 0.5}),
        )
        .await?;
    check!("tasks/tower-starts", r.ok, "{}", r.error);
    feed.until(server, "the place to fail", 45.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"]["reason"].as_str().unwrap_or("").to_string())
        .unwrap_or_default();
    check!(
        "tasks/tower-spot",
        why.contains("The nearest free spot: {x = 5.5, y = 0.5}"),
        "{why}"
    );
    Ok(())
}

/// An outpost the engineer built (two drills into a chest), then walls of another force make a pocket one of whose sides
/// is a drill of the goal's.
const PATCH: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface e.teleport({0, 0}) e.clear_items_inside() \
    for x = 20, 29 do for y = -5, 4 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end storage.sources_seen = nil \
    for name, n in pairs({['burner-mining-drill'] = 6, ['transport-belt'] = 100, ['wooden-chest'] = 4, ['burner-inserter'] = 10, inserter = 10, coal = 200, \
      ['stone-furnace'] = 4, ['small-electric-pole'] = 20}) do e.insert{name = name, count = n} end game.speed = 20 rcon.print(1)";
const POCKET: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface local d \
    for _, c in ipairs(s.find_entities_filtered{name = 'burner-mining-drill', force = e.force}) do if not d or c.position.y < d.position.y then d = c end end local p = d.position \
    local other = game.forces.other or game.create_force('other') e.force.set_friend(other, true) other.set_friend(e.force, true) \
    for _, at in ipairs{{-1.5, -0.5}, {1.5, -0.5}, {-1.5, -1.5}, {1.5, -1.5}, {-1.5, -2.5}, {-0.5, -2.5}, {0.5, -2.5}, {1.5, -2.5}} do \
      s.create_entity{name = 'stone-wall', position = {p.x + at[1], p.y + at[2]}, force = other} end \
    e.teleport({p.x, p.y - 1.4}) storage.pocket_drill = d rcon.print(1)";

async fn goal_parts(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    check_eq!(
        "tasks/goal-setup",
        server.mod_lua(PATCH).await?.trim(),
        "1",
        "set up"
    );
    let done = feed.count("goal_done");
    let r = feed
        .game
        .tool("mine_patch", json!({"resource": "iron-ore", "drills": 2}))
        .await?;
    check!("tasks/goal-starts", r.ok, "{}", r.error);
    feed.until(server, "the outpost", 240.0, |f| {
        f.count("goal_done") > done
    })
    .await?;
    check_eq!(
        "tasks/goal-pocket",
        server.mod_lua(POCKET).await?.trim(),
        "1",
        "walled in"
    );
    let (ok, said) = placed(server, feed, "walk_to", json!({"x": 0, "y": 20})).await?;
    check!(
        "tasks/goal-kept",
        !ok,
        "a goal's drill is not taken down: {said}"
    );
    check_match!(
        "tasks/goal-named",
        said,
        "shut in by .*\\(a goal's\\)",
        "{said}"
    );
    let still = "local d = storage.pocket_drill local _, rec = next(storage.engineers) \
        for _, w in ipairs(d.surface.find_entities_filtered{name = 'stone-wall'}) do w.destroy() end \
        rcon.print(tostring(d.valid) .. ' ' .. storage.goals[rec.id].list[1].status)";
    check_eq!(
        "tasks/goal-whole",
        server.mod_lua(still).await?.trim(),
        "true COMPLETE",
        "the outpost as it was"
    );
    let chest = "local n = 0 for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'wooden-chest'}) do \
        n = n + c.get_item_count('iron-ore') end rcon.print(n)";
    let before: u32 = server
        .mod_lua(chest)
        .await?
        .trim()
        .parse()
        .map_err(|e| format!("{e}"))?;
    server
        .until("more ore in the chest", 60.0, async || {
            let now: u32 = server.mod_lua(chest).await?.trim().parse().unwrap_or(0);
            Ok((now > before).then_some(()))
        })
        .await?;
    server.lua("game.speed = 1 rcon.print(1)").await?;
    Ok(())
}

/// Two columns of ten stone furnaces 3 tiles apart (the owner's line), an iron line 3 tiles east of it and five more stone
/// furnaces some 50 tiles west, all fed by hand: a take at a point between the columns is the 20 and no other.
const LINE: &str = "settings.global['ai-engineer-use-force-production'] = {value = true} local _, rec = next(storage.engineers) rec.entity.clear_items_inside() local s, f = game.surfaces[1], game.forces.player \
    local function furnace(x, y, ore, plate) local m = s.create_entity{name = 'stone-furnace', position = {x, y}, force = f} \
      m.get_fuel_inventory().insert{name = 'coal', count = 10} m.get_output_inventory().insert{name = plate, count = 4} \
      if ore then m.get_inventory(defines.inventory.crafter_input).insert{name = ore, count = 40} end end \
    for y = 22, 40, 2 do furnace(20, y, 'stone', 'stone-brick') furnace(25, y, 'stone', 'stone-brick') \
      furnace(30, y, 'iron-ore', 'iron-plate') end \
    for _, p in ipairs({{-31, 3}, {-31, 5}, {-36, 5}, {-36, 7}, {-36, 9}}) do furnace(p[1], p[2], nil, 'stone-brick') end \
    game.speed = 20 rcon.print(1)";

/// The brick line with three bricks a furnace and ore in one only; prints the tick.
const BACKED: &str = "local _, rec = next(storage.engineers) rec.entity.clear_items_inside() \
    for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-furnace', area = {{19, 21}, {26, 41}}}) do \
      local input = m.get_inventory(defines.inventory.crafter_input) input.clear() \
      m.get_output_inventory().clear() m.get_output_inventory().insert{name = 'stone-brick', count = 3} \
      if m.position.x == 20 and m.position.y == 22 then input.insert{name = 'stone', count = 40} end end \
    rcon.print(game.tick)";

/// Bricks in the decoys, and in the iron line's furnaces.
const OTHERS: &str = "local n, i = 0, 0 for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-furnace'}) do \
    if m.position.x < 0 then n = n + m.get_output_inventory().get_item_count('stone-brick') \
    elseif m.position.x > 28 then i = i + m.get_output_inventory().get_item_count('iron-plate') end end \
    rcon.print(n .. ' ' .. (i >= 40 and 'kept' or i))";

async fn take_done(server: &Server, feed: &mut Feed, tool: &str, args: Value) -> R<Value> {
    feed.poll().await?;
    let failed = feed.count("job_failed");
    let before = feed.count("job_done") + feed.count("job_failed");
    let r = feed.game.tool(tool, args.clone()).await?;
    check!("tasks/line-starts", r.ok, "{tool} {args}: {}", r.error);
    feed.until(server, "the take to end", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    let ended = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone());
    check!(
        "tasks/line-done",
        feed.count("job_failed") == failed,
        "{}",
        feed.of("job_failed")
            .last()
            .map(|e| e.to_string())
            .unwrap_or_default()
    );
    Ok(ended.unwrap_or(Value::Null))
}

async fn line(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    check_eq!(
        "tasks/line-setup",
        server.mod_lua(LINE).await?.trim(),
        "1",
        "set up"
    );

    // With the setting off and no ping, a point between furnaces is no line.
    server
        .mod_lua(
            "settings.global['ai-engineer-use-force-production'] = {value = false} rcon.print(1)",
        )
        .await?;
    let r = feed
        .game
        .tool(
            "take",
            json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 200}),
        )
        .await?;
    check!(
        "tasks/line-off",
        !r.ok,
        "not the base's production: {}",
        r.result
    );
    server
        .mod_lua(
            "settings.global['ai-engineer-use-force-production'] = {value = true} rcon.print(1)",
        )
        .await?;

    // A furnace named exactly is that furnace.
    let one = take_done(
        server,
        feed,
        "take",
        json!({"x": 20, "y": 22, "item": "stone-brick"}),
    )
    .await?;
    check_eq!(
        "tasks/line-one",
        one["from"],
        json!("stone-furnace"),
        "{one}"
    );

    // Between the columns: the line, round and round until 200 (80 were ready at first).
    let r = take_done(
        server,
        feed,
        "take",
        json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 200}),
    )
    .await?;
    check_eq!(
        "tasks/line-group",
        r["from"],
        json!("20 stone-furnace"),
        "{r}"
    );
    check_eq!(
        "tasks/line-count",
        r["taken"][0]["count"],
        json!(200),
        "{r}"
    );
    check_eq!(
        "tasks/line-visited",
        r["machines_visited"],
        json!(20),
        "{r}"
    );
    check_eq!(
        "tasks/line-others",
        server.lua(OTHERS).await?.trim(),
        "20 kept",
        "the decoys and the iron line are left alone"
    );

    // Inside steps and the queue too.
    let r = take_done(
        server,
        feed,
        "steps",
        json!({"steps": [{"action": "take", "x": 22.3, "y": 31.2, "item": "stone-brick", "count": 60}]}),
    )
    .await?;
    check_eq!(
        "tasks/line-steps",
        r["results"][0]["from"],
        json!("20 stone-furnace"),
        "{r}"
    );
    queue(feed, json!({"action": "resume"})).await?;
    queue(
        feed,
        json!({"tool": "take", "args": {"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 40}, "title": "bricks"}),
    )
    .await?;
    feed.until(server, "the queued take", 120.0, done("bricks"))
        .await?;

    // Backed up onto a belt, each furnace holds a few and one of them is always crafting: what is there is still collected.
    let from = server.mod_lua(BACKED).await?;
    let r = feed
        .game
        .tool(
            "take",
            json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 200}),
        )
        .await?;
    check!("tasks/line-backed-starts", r.ok, "{}", r.error);
    let code = format!(
        "local _, rec = next(storage.engineers) rcon.print(rec.entity.get_item_count('stone-brick') .. ' ' .. (game.tick - {}))",
        from.trim()
    );
    let said = server
        .until("the first bricks of a backed-up line", 120.0, async || {
            let said = server.mod_lua(&code).await?;
            let (got, ticks) = said.trim().split_once(' ').unwrap_or(("0", "0"));
            Ok((got != "0" || ticks.parse::<u64>().unwrap_or(0) > 60 * 60).then_some(said))
        })
        .await?;
    check!(
        "tasks/line-backed",
        !said.starts_with("0 "),
        "nothing taken in a minute: {said}"
    );
    feed.game.tool("stop", json!({})).await?;
    queue(feed, json!({"action": "resume"})).await?;

    // A chest near by with the whole order is said, when the line hasn't it ready.
    server
        .lua("game.surfaces[1].create_entity{name = 'iron-chest', position = {16.5, 30.5}, force = 'player'}.insert{name = 'stone-brick', count = 300} rcon.print(1)")
        .await?;
    let r = feed
        .game
        .tool(
            "take",
            json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 200}),
        )
        .await?;
    check!(
        "tasks/line-chest",
        r.ok && r.result["note"].as_str().is_some_and(|n| n
            .starts_with("300 stone-brick in 1 chest at (16.5,30.5), ")
            && n.ends_with("tiles away: faster")),
        "{} {}",
        r.result,
        r.error
    );
    feed.game.tool("stop", json!({})).await?;
    queue(feed, json!({"action": "resume"})).await?;

    // Its ore gone, it says so five minutes after the last craft instead of waiting for good.
    server
        .lua("for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-furnace'}) do \
              m.get_inventory(defines.inventory.crafter_input).clear() end rcon.print(1)")
        .await?;
    let r = take_done(
        server,
        feed,
        "take",
        json!({"x": 22.3, "y": 31.2, "item": "stone-brick", "count": 5000}),
    )
    .await?;
    check_match!(
        "tasks/line-starved",
        r["note"].as_str().unwrap_or(""),
        "made nothing for 5 minutes \\(\\d+ no_ingredients",
        "{r}"
    );
    Ok(())
}

/// A machine that stopped says why, as the machine itself has it: a furnace with ore and no fuel, an assembler with its
/// ingredients and no power. Nothing comes of waiting on either, and neither is waited on for long.
const STOPPED: &str = "local s, f = game.surfaces[1], game.forces.player f.recipes['iron-gear-wheel'].enabled = true \
    local m = s.create_entity{name = 'stone-furnace', position = {4, 4}, force = f} \
    m.get_inventory(defines.inventory.crafter_input).insert{name = 'iron-ore', count = 20} \
    local a = s.create_entity{name = 'assembling-machine-1', position = {4.5, -4.5}, force = f} a.set_recipe('iron-gear-wheel') \
    a.get_inventory(defines.inventory.crafter_input).insert{name = 'iron-plate', count = 20} game.speed = 1 rcon.print(1)";

async fn stopped(server: &Server, feed: &mut Feed) -> R<()> {
    server.lua(&flat(120, true)).await?;
    server.lua(STOPPED).await?;
    for (x, y, item, why) in [
        (4.0, 4.0, "iron-plate", "has no fuel"),
        (4.5, -4.5, "iron-gear-wheel", "power"),
    ] {
        feed.game.tool("stop", json!({})).await?;
        let failed = feed.count("job_failed");
        let r = feed
            .game
            .tool("take", json!({"x": x, "y": y, "item": item, "count": 5}))
            .await?;
        check!("tasks/stopped", r.ok, "{}", r.error);
        feed.until(server, "the take to end", 25.0, |f| {
            f.count("job_failed") > failed
        })
        .await?;
        let said = feed
            .of("job_failed")
            .last()
            .map(|e| e.to_string())
            .unwrap_or_default();
        check_match!("tasks/stopped-why", said, why, "{said}");
    }
    feed.game.tool("stop", json!({})).await?;
    Ok(())
}

/// The build order's own work gives way to a queued task, as to any order of the owner's: it starts over it.
async fn over_build_order(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    server.lua(&flat(120, true)).await?;
    queue(feed, json!({"action": "resume"})).await?;
    let own = server
        .mod_lua("local _, rec = next(storage.engineers) mod('jobs').start(rec, 'walk', {x = 100, y = 0}, {label = 'its own'}) rcon.print(tostring(rec.job.auto ~= nil))")
        .await?;
    check_eq!(
        "tasks/over-own-setup",
        own.trim(),
        "true",
        "the build order's job"
    );
    walk(feed, 0, 10, "over its own").await?;
    feed.until(
        server,
        "the task over the build order's walk",
        10.0,
        started("over its own"),
    )
    .await?;
    feed.until(server, "that task", 30.0, done("over its own"))
        .await?;
    Ok(())
}
