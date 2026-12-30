//! Questions that had a second answer (`CASE=second`): each scene fails where the two differ.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

const SCENES: &[Scene] = &[
    // (The look is nine seconds old when the errand asks: it waits for what is left of it, not ten seconds of its own.)
    Scene {
        name: "an errand waits for the look by the look's own clock",
        on: true,
        setup: "fed(20.5,0.5,'iron-plate',300)",
        act: "storage.base_supply=nil rec.own_view=nil T.was=B.UNITS_PER_TICK B.UNITS_PER_TICK=0 B.ready(rec) for _,v in pairs(storage.base_supply.views) do v.began=game.tick-540 end T.t=game.tick J.start(rec,'supply',{item='iron-plate',count=5},{})",
        meanwhile: "if rec.job then T.last=game.tick end",
        want: &[
            "(function() B.UNITS_PER_TICK=T.was return true end)()",
            "(T.last or T.t)-T.t<200",
        ],
    },
];

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/second", SCENES).await
}
