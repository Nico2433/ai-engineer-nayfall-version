//! goals/stop (in goals-fresh): whatever stops a goal ends the engineer's step for it.
use super::super::util::tool;
use crate::game::Game;
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::json;
use std::time::Duration;

/// The ways a goal stops: what it is called, the status it leaves, and the Lua that does it, by the mod's own path.
const WAYS: [(&str, &str, &str); 5] = [
    (
        "pause",
        "PAUSED",
        "T.run(rec.id, 'goal', {action = 'pause', id = goal.id})",
    ),
    (
        "block",
        "BLOCKED",
        "goals.block(rec, goal, 'NO_PLACEMENT', 'the test')",
    ),
    // (Only keep-busy's own hand-fed goal gives way to a block: it is that for the length of the call.)
    (
        "a block on the bus",
        "PAUSED",
        "goal.origin = 'AUTONOMOUS' mod('block_goal').measured(rec, {id = 'hung', item = goal.item, surface = goal.surface}) \
         goal.origin, goal.superseded = 'PLAYER', nil",
    ),
    (
        "its last machine taken out",
        "PAUSED_BY_OWNER",
        "local parts, e = mod('parts'), rec.entity \
         local at_ = e.surface.find_non_colliding_position('assembling-machine-1', e.position, 30, 1) \
         local m = assert(e.surface.create_entity{name = 'assembling-machine-1', position = at_, force = e.force}) \
         parts.bind(rec.id, goal, m) parts.taken(m.unit_number) m.destroy() goals.parts_watch()",
    ),
    // (Last: nothing takes it up again. A goal replaced by one at another rate is cancelled the same way.)
    (
        "cancel",
        "CANCELLED",
        "T.run(rec.id, 'goal', {action = 'cancel', id = goal.id})",
    ),
];

/// The gears goal is stopped each way in turn, each time once the build order is at a step for it.
pub(super) async fn goal_job_stops(server: &Server, game: &Game) -> R<()> {
    let case = "goals/stop";
    let gears = tool(
        game,
        "goal",
        json!({"item": "iron-gear-wheel", "per_minute": 10}),
    )
    .await?;
    let ai = format!(
        "__ai-engineer-nayfall__ local rec = storage.engineers[0] local goals, T = mod('goals'), mod('tools') \
         local goal = goals.get(rec.id, {}) \
         local function step() local j = rec.job return j and j.auto and (j.auto.for_goal or j.auto.goal_id) == goal.id and j.describe or nil end ",
        gears["id"]
    );
    for (way, status, stop) in WAYS {
        let code = format!(
            "{ai}local before = step() if not before then rcon.print('-') return end {stop} \
             rcon.print(goal.status .. '|' .. tostring(step()) .. '|' .. before)"
        );
        let mut said = server.lua(&code).await?;
        for _ in 0..100 {
            if said.trim() != "-" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            said = server.lua(&code).await?;
        }
        check!(
            case,
            said.trim() != "-",
            "the build order is at a step for the goal before {way} ({gears})"
        );
        let want = format!("{status}|nil|");
        check!(
            case,
            said.starts_with(&want),
            "{way} ends the goal's step (status|step after|step before): {}",
            said.trim()
        );
        if status != "CANCELLED" {
            let resumed = server
                .lua(&format!(
                    "{ai}T.run(rec.id, 'goal', {{action = 'resume', id = goal.id}}) rcon.print(goal.status)"
                ))
                .await?;
            check_eq!(case, resumed.trim(), "ACTIVE", "resumed after {way}");
        }
    }
    // A blocked goal let go by what stood in for it waits as it did: its next look for a site is not brought forward.
    let waits = server
        .lua(&format!(
            "{ai}local was = goal.status goal.status, goal.paused_from, goal.paused_by, goal.superseded = 'PAUSED', 'BLOCKED', 'autopilot', 'hung' \
             goal.wake = {{code = 'NO_ROOM', wait = 3600, from = game.tick}} mod('block_goal').released(rec, 'hung') \
             rcon.print(goal.status .. '|' .. tostring(goal.wake and goal.wake.wait)) goal.status, goal.wake = was, nil"
        ))
        .await?;
    check_eq!(case, waits.trim(), "BLOCKED|3600", "the wait is kept");
    Ok(())
}
