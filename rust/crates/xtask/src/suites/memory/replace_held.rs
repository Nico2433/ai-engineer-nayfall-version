//! A stop holds a replace order (mod/scripts/auto/replace.lua).

use super::{json_of, lua, until};
use crate::server::Server;
use crate::{R, check_eq};
use serde_json::json;

/// The order is pending and the car is at hand: stopped, nothing starts and the order stays; the hold lifted, it can go on.
pub(super) async fn run(server: &Server) -> R<()> {
    lua(server, "mod('stopped').hold(rec, 'player') storage.ai_turn = {} rec.entity.insert{name = 'car', count = 1} rec.entity.insert{name = 'coal', count = 40} M.replacing(rec).pending.retry = nil storage.held_from = game.tick rcon.print('ok')").await?;
    until(
        server,
        "some looks to pass",
        "game.tick > storage.held_from + 600",
    )
    .await?;
    check_eq!(
        "memory/replace-held",
        json_of(
            server,
            "{M.replacing(rec) ~= nil, rec.job == nil, rec.entity.get_item_count('car')}"
        )
        .await?,
        json!([true, true, 1]),
        "stopped: the order waits"
    );
    lua(server, "mod('stopped').let_go(rec) rcon.print('ok')").await?;
    Ok(())
}
