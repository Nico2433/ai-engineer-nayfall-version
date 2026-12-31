//! The task queue on a fresh map: queued walks run one after another without waking the AI (task_done rides
//! along, queue_done at the end), a failing task pauses the queue, a direct job puts the running task back at the front, stop
//! pauses the queue, and tasks can be moved and cancelled.
use super::util::{Feed, flat, int, list, wait_ticks};
use crate::case::filter;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;

mod chain;
mod chests;
mod cuts;
mod ending;
mod free;
mod hands;
mod line_whose;
mod pair;
mod shut_in;
mod waiting;
use chain::chain;
use chests::{big_blocker, empty_take, fed_furnace, inside, long_craft, store_all};
use ending::{line, over_build_order, stopped};
use line_whose::line_whose;
use pair::pair;
pub(super) use shut_in::hold_mod;
use shut_in::{kept_rings, pipe_rings, placed, shore, shut_in};
use waiting::{
    by_a_tower, goal_parts, made_for_insert, obstructed, short_orders, spoken_orders,
    waits_on_crafts,
};

/// The parts `CASE` takes; without it all run.
pub(super) const ONLY: [&str; 10] = [
    "chain", "cuts", "hands", "inside", "lines", "made", "pair", "rings", "short", "spoken",
];

pub async fn run() -> R<()> {
    // (On its own server: it has a second engineer.)
    let case = crate::case::selector("CASE").unwrap_or_default();
    if case.is_empty() || case == "hands" {
        let options = StartOptions::port(ports::TASKS);
        with_server("tasks-hands", options, hands::hands).await?;
    }
    if case == "hands" {
        return Ok(());
    }
    let options = StartOptions {
        fixture_mods: vec![hold_mod()],
        ..StartOptions::port(ports::TASKS)
    };
    with_server("tasks", options, body).await?;
    if !case.is_empty() {
        return Ok(());
    }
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

/// A task whose tool answers without a job ends like any other: its own answer as the result, and the queue runs out aloud.
async fn answered_at_once(server: &Server, feed: &mut Feed) -> R<()> {
    feed.poll().await?;
    let ran_out = feed.count("queue_done");
    queue(feed, json!({"action": "resume"})).await?;
    queue(
        feed,
        json!({"tool": "recover_corpse", "args": {"forget": true}, "title": "at once"}),
    )
    .await?;
    feed.until(server, "the queue to run out", 20.0, |f| {
        f.count("queue_done") > ran_out
    })
    .await?;
    check!(
        "tasks/at-once-done",
        done("at once")(feed),
        "task_done is said"
    );
    let result = tasks_of(&queue(feed, json!({"action": "list"})).await?)?
        .iter()
        .find(|t| t["title"] == "at once")
        .map(|t| t["result"].clone())
        .unwrap_or(Value::Null);
    check!(
        "tasks/at-once-result",
        result.is_object(),
        "the result is the tool's answer: {result}"
    );
    Ok(())
}

async fn body(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("tasks-test"));
    server.lua("rcon.print(1)").await?;
    // Flat empty ground so walks are quick and sure.
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let only = filter("CASE", &ONLY)?;
    if only.names("chain") {
        return chain(server).await;
    }
    if only.names("cuts") {
        return cuts::cuts(server).await;
    }
    if only.names("made") {
        return made_for_insert(server, &mut feed).await;
    }
    if only.names("pair") {
        return pair(server, &mut feed).await;
    }
    if only.names("short") {
        return short_orders(server, &mut feed).await;
    }
    if only.names("spoken") {
        return spoken_orders(server, &mut feed).await;
    }
    if only.names("rings") {
        return kept_rings(server, &mut feed).await;
    }
    if only.names("lines") {
        line(server, &mut feed).await?;
        return line_whose(server, &mut feed).await;
    }
    if only.names("inside") {
        return inside(server, &mut feed).await;
    }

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
    answered_at_once(server, &mut feed).await?;
    fed_furnace(server, &mut feed).await?;
    long_craft(server, &mut feed).await?;
    empty_take(server, &mut feed).await?;
    store_all(server, &mut feed).await?;
    inside(server, &mut feed).await?;
    obstructed(server, &mut feed).await?;
    big_blocker(server, &mut feed).await?;
    shore(server, &mut feed).await?;
    pipe_rings(server, &mut feed).await?;
    kept_rings(server, &mut feed).await?;
    shut_in(server, &mut feed).await?;
    waits_on_crafts(server, &mut feed).await?;
    made_for_insert(server, &mut feed).await?;
    short_orders(server, &mut feed).await?;
    spoken_orders(server, &mut feed).await?;
    pair(server, &mut feed).await?;
    line(server, &mut feed).await?;
    line_whose(server, &mut feed).await?;
    goal_parts(server, &mut feed).await?;
    stopped(server, &mut feed).await?;
    over_build_order(server, &mut feed).await?;
    chain(server).await?;
    cuts::cuts(server).await?;
    println!("events: {}", feed.kinds());
    println!("Tasks test passed.");
    Ok(())
}
