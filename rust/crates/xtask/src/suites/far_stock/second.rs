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
    // (The ghosts are upgraded and built by others before it gets there: their buildings stand, nothing was taken away.)
    Scene {
        name: "a ghost built as what can take its place was not removed",
        on: false,
        setup: "e.insert{name='transport-belt',count=8} for x=40,47 do s.create_entity{name='entity-ghost',inner_name='transport-belt',position={x+0.5,0.5},force=f} end",
        act: "J.start(rec,'ghosts',{x=44,y=0,radius=8,drills_ready=true})",
        meanwhile: "if not T.built and rec.job and rec.job.kind=='ghosts' and rec.job.index>0 then T.built=true for _,g in ipairs(s.find_entities_filtered{type='entity-ghost'}) do local p=g.position g.destroy() put('fast-transport-belt',p.x,p.y) end end",
        want: &[
            "T.built==true",
            "said:find('removed_before',1,true)==nil",
            "said:find('built_by_others',1,true)~=nil",
        ],
    },
];

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/second", SCENES).await
}
