//! The side panel of the owner's window: the queue's buttons and a goal's.
use super::{At, C, OPEN_VIEW, VIEW, controls, does, frame, job, modl, started, wait};
use crate::server::{Client, Server};
use crate::suites::util::Feed;
use crate::{R, check};
use serde_json::json;
use std::time::Duration;

// The side panel: the queue's header, its cards (queued, by row) and the one goal under an empty queue.
const QUEUE_PLAY: At = (650.0, 144.0);
const QUEUE_CLEAR: At = (671.0, 144.0);
const fn card(row: u32, x: f64) -> At {
    (x, 135.0 + 51.0 * row as f64)
}
const NOW: f64 = 609.0;
const UP: f64 = 629.0;
const DOWN: f64 = 650.0;
const CANCEL: f64 = 671.0;
// (The goal's buttons sit half-way down its card: a paused one's detail is one line, an active one's three.)
const GOAL_PAUSE: At = (675.0, 275.0);
const GOAL_RESUME: At = (675.0, 260.0);
const GOAL_CANCEL: At = (696.0, 260.0);

pub(super) async fn tasks_view(
    server: &Server,
    ann: &mut Client,
    feed: &mut Feed,
    a: i64,
) -> R<()> {
    let side = format!("{}.body.side", frame(ann));
    does(
        server,
        ann,
        VIEW,
        "the tasks view to open",
        &format!("{side}.visible"),
    )
    .await?;

    // (The footer's Stop held the queue.)
    feed.game.tool("queue", json!({"action": "resume"})).await?;
    // A goal, while a follow job keeps the engineer (its card stays put).
    modl(
        server,
        "local s = game.surfaces[1] for dx = 0, 7 do for dy = 0, 7 do \
         s.create_entity{name = 'iron-ore', position = {-30 + dx, -20 + dy}, amount = 5000} \
         s.create_entity{name = 'coal', position = {-30 + dx, 14 + dy}, amount = 5000} end end rcon.print(1)",
    )
    .await?;
    started(feed, "follow_me", json!({})).await?;
    let made = feed
        .game
        .tool("goal", json!({"item": "iron-plate"}))
        .await?;
    check!(
        C,
        made.ok && made.result["status"] == "ACTIVE",
        "a goal: {} {}",
        made.result,
        made.error
    );
    let goal = format!(
        "(function() for _, g in ipairs(mod('goals').list({a})) do if g.item == 'iron-plate' then return g.status end end end)()"
    );
    // (The view is drawn again every two seconds.)
    tokio::time::sleep(Duration::from_millis(2500)).await;
    does(
        server,
        ann,
        GOAL_PAUSE,
        "the goal's pause",
        &format!("{goal} == 'PAUSED'"),
    )
    .await?;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    does(
        server,
        ann,
        GOAL_RESUME,
        "the goal's resume",
        &format!("{goal} == 'ACTIVE'"),
    )
    .await?;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let drawn = controls(server, &side).await?;
    check!(
        C,
        drawn == "goal:cancel goal:pause queue:clear queue:pause",
        "the goal's buttons: {drawn}"
    );
    does(
        server,
        ann,
        GOAL_PAUSE,
        "the goal held again",
        &format!("{goal} == 'PAUSED'"),
    )
    .await?;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    does(
        server,
        ann,
        GOAL_CANCEL,
        "the goal's cancel",
        &format!("{goal} == 'CANCELLED'"),
    )
    .await?;
    ann.say("/ai stop").await?;
    wait(server, "the follow to end", &job(a, "nil")).await?;

    // Three queued tasks, the queue held, so their cards stay put.
    let queue = |action: &str| feed.game.tool("queue", json!({"action": action}));
    queue("pause").await?;
    queue("clear").await?;
    for (n, x) in [("t1", 200), ("t2", 210), ("t3", 220)] {
        let args =
            json!({"action": "add", "tool": "walk_to", "args": {"x": x, "y": 0}, "title": n});
        feed.game.tool("queue", args).await?;
    }
    let order = format!(
        "(function() local o = {{}} for _, t in ipairs(mod('tasks').list({a}).tasks) do \
         if t.status == 'queued' or t.status == 'running' then o[#o + 1] = t.title end end return table.concat(o, ' ') end)()"
    );
    wait(server, "three queued", &format!("{order} == 't1 t2 t3'")).await?;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let drawn = controls(server, &side).await?;
    check!(
        C,
        drawn == "queue:clear queue:resume task:cancel task:down task:now task:up",
        "a held queue's buttons: {drawn}"
    );
    does(
        server,
        ann,
        card(1, DOWN),
        "the first task down",
        &format!("{order} == 't2 t1 t3'"),
    )
    .await?;
    does(
        server,
        ann,
        card(3, UP),
        "the last task up",
        &format!("{order} == 't2 t3 t1'"),
    )
    .await?;
    does(
        server,
        ann,
        card(3, NOW),
        "the last task first",
        &format!("{order} == 't1 t2 t3'"),
    )
    .await?;
    does(
        server,
        ann,
        card(2, CANCEL),
        "a task cancelled",
        &format!("{order} == 't1 t3'"),
    )
    .await?;
    let paused = format!("mod('tasks').list({a}).paused");
    does(
        server,
        ann,
        QUEUE_PLAY,
        "the queue to go on",
        &format!("not {paused}"),
    )
    .await?;
    does(
        server,
        ann,
        QUEUE_PLAY,
        "the queue held again",
        &format!("{paused} == true"),
    )
    .await?;
    does(
        server,
        ann,
        QUEUE_CLEAR,
        "the queue cleared",
        &format!("{order} == ''"),
    )
    .await?;
    does(
        server,
        ann,
        OPEN_VIEW,
        "the tasks view to close",
        &format!("not {side}.visible"),
    )
    .await
}
