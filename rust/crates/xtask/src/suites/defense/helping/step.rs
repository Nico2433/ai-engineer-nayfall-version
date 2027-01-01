//! The scenes of helping run their game by the tick: paused, and `ticks_to_run` for each wait. By the clock, a loaded host let any
//! number of ticks pass between two calls, and what is looked at by the tick fell either side of what a scene read.
use super::*;
use std::time::Duration;

/// Runs exactly `n` ticks; the game stands before and after.
pub(super) async fn wait_ticks(server: &Server, n: i64) -> R<()> {
    server
        .lua(&format!(
            "game.tick_paused=true game.ticks_to_run={n} rcon.print(1)"
        ))
        .await?;
    server
        .until_every(
            &format!("{n} ticks run"),
            60.0 + n as f64 / 15.0,
            Duration::from_millis(5),
            async || {
                Ok(
                    (server.lua("rcon.print(game.ticks_to_run)").await?.trim() == "0")
                        .then_some(()),
                )
            },
        )
        .await
}

/// Before a scene begins: the game stands, on a tick that every look by the tick (30, 120) counts alike from, whatever the start took.
pub(super) async fn hold(server: &Server) -> R<()> {
    server
        .lua("game.tick_paused=true game.ticks_to_run=0 rcon.print(1)")
        .await?;
    let at = tick(server).await?;
    wait_ticks(server, 120 - at % 120).await
}

/// What stands at the first of the next `n` ticks with the trigger pulled, else after them: a shot comes and goes, one look at a
/// set tick missed it.
pub(super) async fn firing(server: &Server, n: i64) -> R<Value> {
    let mut got = Value::Null;
    for _ in 0..n {
        wait_ticks(server, 1).await?;
        got = super::state(server).await?;
        if got["shoot"] != json!(0) {
            break;
        }
    }
    Ok(got)
}
