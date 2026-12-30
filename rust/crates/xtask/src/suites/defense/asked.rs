//! Which cases this run asks for (`CASE`), and the small helpers every case uses.

use super::*;

pub(super) static ASKED: OnceLock<Selection> = OnceLock::new();

/// A case that only runs when `CASE` names it.
pub(super) fn opt_in(case: &str) -> bool {
    ASKED.get().is_some_and(|a| a.names(case)) && wanted(case)
}

/// Whether this run asks for `case` (which counts as run then).
pub(super) fn wanted(case: &str) -> bool {
    assert!(CASES.contains(&case), "defense: {case} isn't in CASES");
    ASKED.get().is_none_or(|a| a.take(case))
}

pub(super) const E: &str = "game.surfaces[1].find_entities_filtered{type=\"character\"}[1]";

/// The owner pings a spot (this request): the chests within a few tiles of it are the engineer's to take from (jobs.allowed_chests).
pub(super) async fn ping_at(server: &Server, x: f64, y: f64) -> R<()> {
    server
        .mod_lua(&format!("storage.pings=storage.pings or {{}} storage.pings[0]={{{{x={x},y={y},surface=game.surfaces[1].name,tick=game.tick+1,by='owner',force='player',index=storage.engineers[0].owner}}}} rcon.print(1)"))
        .await?;
    Ok(())
}

/// `util::tool` on the game the feed polls.
pub(super) async fn tool(feed: &Feed, name: &str, args: Value) -> R<Value> {
    crate::suites::util::tool(&feed.game, name, args).await
}

/// `wanted`, for the cases that share one world: one asked for starts free of a Stop a case before it left (`stop` holds standing
/// orders and the kit's walks).
pub(super) async fn start(server: &Server, name: &str) -> R<bool> {
    let asked = wanted(name);
    if asked {
        modl(
            server,
            "mod('stopped').let_go(storage.engineers[0]) storage.engineers[0].deaths = nil rcon.print(1)",
        )
        .await?;
    }
    Ok(asked)
}
