//! build_ghosts' two clocks: getting a part gives up its whole name; getting there with it, that one ghost alone.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

// (Two inserters in the pack, two inserter ghosts a walk away: whatever clock runs on the walk is set long past once.)
macro_rules! walking {
    () => {
        "e.insert{name='inserter',count=2} for x=40,41 do s.create_entity{name='entity-ghost',inner_name='inserter',position={x+0.5,0.5},force=f} end"
    };
}
const START: &str = "J.start(rec,'ghosts',{x=41,y=0,radius=8,drills_ready=true})";

const SCENES: &[Scene] = &[
    Scene {
        name: "the walk to a ghost isn't counted as getting its part",
        on: false,
        setup: walking!(),
        act: START,
        meanwhile: "local j=rec.job if j and j.kind=='ghosts' and not T.aged and (j.since or j.reaching) then T.aged=true if j.since then j.since=game.tick-100000 end end",
        want: &[
            "T.aged==true",
            "s.count_entities_filtered{name='inserter'}==2",
        ],
    },
    Scene {
        name: "a ghost it can't get to in time is that ghost's matter alone",
        on: false,
        setup: walking!(),
        act: START,
        meanwhile: "local j=rec.job if j and j.kind=='ghosts' and not T.aged and (j.since or j.reaching) then T.aged=true if j.reaching then j.reaching=game.tick-100000 else j.since=game.tick-100000 end end",
        want: &[
            "T.aged==true",
            "s.count_entities_filtered{name='inserter'}==1",
            "said:find('get there',1,true)~=nil",
        ],
    },
];

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/ghosts", SCENES).await
}
