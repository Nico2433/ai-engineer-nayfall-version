//! What the work done unasked may cost, and what an answer kept for later must not say.
use super::case;
use crate::R;
use crate::server::Server;

pub(super) async fn cases(server: &Server) -> R<()> {
    // A reading of one surface says nothing of the next: a ship has no pollution, the planet it lands on has.
    case(
        server,
        "pollution_surface",
        r#"local P, home = mod('pollution'), {x = 0, y = 0}
        s.peaceful_mode = false
        local nest = s.create_entity{name = "biter-spawner", position = {48, 48}, force = "enemy"} assert(nest)
        local other = game.create_surface("aie-clean", {width = 64, height = 64}) other.request_to_generate_chunks({0, 0}, 1) other.force_generate_chunk_requests()
        other.peaceful_mode = true
        rec.pollution = nil
        assert(e.teleport({0, 0}, other)) local there = P.status(rec, home).off
        assert(e.teleport({0, 0}, s)) local here = P.status(rec, home)
        assert(there and not here.off, "the reading of the surface before is used here")
        assert(P.status(rec, home) == here, "and this one's is kept")
        nest.destroy() game.delete_surface(other) rec.pollution = nil s.peaceful_mode = true"#,
    )
    .await
}
