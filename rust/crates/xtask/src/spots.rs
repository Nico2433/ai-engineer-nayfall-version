//! No spot is built on more than a handful of times: a belt and an underground belt swapped on one tile five thousand times, and
//! the run passed (562432737c, 2026-12-25). The kept good long runs show five at most. The long run reads it off its record
//! (`suites/long_run/health.rs`); the suites of `watched` count it as they go and are asked at their end.
use crate::R;
use crate::server::Server;

pub const MOST_ON_A_SPOT: u64 = 10;

pub fn watched(suite: &str) -> bool {
    matches!(suite, "opening" | "autopilot" | "planet-goals") || suite.starts_with("goals")
}

/// In the level's own state: the count is in its `storage`, so a save loaded again goes on from it; the handler is set for each server.
const COUNT: &str = "storage.xtask_spots = storage.xtask_spots or {} \
    script.on_event(defines.events.script_raised_built, function(ev) local e = ev.entity if not (e and e.valid) then return end \
    local k = e.surface.name .. ' ' .. math.floor(e.position.x) .. ',' .. math.floor(e.position.y) \
    storage.xtask_spots[k] = (storage.xtask_spots[k] or 0) + 1 end) rcon.print(1)";

const WORST: &str = "local most, at = 0, '' for k, n in pairs(storage.xtask_spots) do if n > most then most, at = n, k end end \
    rcon.print(most .. ' ' .. at)";

pub async fn watch(server: &Server) -> R<()> {
    // (A new save swallows its first console command: a handler not set must not pass for one that is.)
    server.lua("rcon.print(1)").await?;
    match server.lua(COUNT).await?.trim() {
        "1" => Ok(()),
        said => Err(format!("the count of builds wasn't set up: {said}")),
    }
}

pub async fn check(server: &Server) -> R<()> {
    let said = server.lua(WORST).await?;
    let (most, at) = said.trim().split_once(' ').unwrap_or((said.trim(), ""));
    let most: u64 = most
        .parse()
        .map_err(|_| format!("builds by spot: {said}"))?;
    if most > MOST_ON_A_SPOT {
        return Err(format!(
            "built {most} times on one spot ({at}), at most {MOST_ON_A_SPOT} allowed"
        ));
    }
    println!("most builds on one spot: {most} {at}");
    Ok(())
}
