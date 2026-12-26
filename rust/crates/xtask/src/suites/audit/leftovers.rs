//! The audit's cases of small leftovers the readers named.
use super::{case, wanted};
use crate::R;
use crate::server::Server;

/// Ground the game has yet to make has no tile to read: what looks there answers, and raises nothing.
const UNMADE_TILE: &str = r#"local far = {x = 100000.5, y = 100000.5}
    assert(not s.get_tile(far.x, far.y).valid, 'the ground is made')
    mod('power').shore_next_to(s, far, e.position)"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    for (name, code) in [("unmade_tile", UNMADE_TILE)] {
        if wanted(name) {
            case(server, name, code).await?;
        }
    }
    Ok(())
}
