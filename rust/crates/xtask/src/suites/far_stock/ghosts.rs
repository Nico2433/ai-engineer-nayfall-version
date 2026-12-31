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
// (A chest of its own, 20 panels in the pack to be put there by order, and 20 panels planned.)
macro_rules! panels {
    () => {
        "own(rec,chest(6.5,0.5)) e.insert{name='solar-panel',count=20} for i=0,19 do s.create_entity{name='entity-ghost',inner_name='solar-panel',position={11.5+3*(i%5),10.5+3*math.floor(i/5)},force=f} end"
    };
}
const PUT: &str = "tool('insert',{item='solar-panel',count=20,x=6.5,y=0.5})";
const START: &str = "J.start(rec,'ghosts',{x=41,y=0,radius=8,drills_ready=true})";

macro_rules! far_part {
    ($chest:expr) => {
        concat!(
            $chest,
            " for i=0,19 do s.create_entity{name='entity-ghost',inner_name='solar-panel',position={11.5+3*(i%5),10.5+3*math.floor(i/5)},force=f} end"
        )
    };
    ($chest:expr, $part:literal) => {
        concat!(
            $chest,
            " for i=0,19 do s.create_entity{name='entity-ghost',inner_name='",
            $part,
            "',position={11.5+3*(i%5),10.5+3*math.floor(i/5)},force=f} end"
        )
    };
}
const GHOSTS: &str = "J.start(rec,'ghosts',{x=17,y=15,radius=20,drills_ready=true})";
const OWN_GHOSTS: &str =
    "J.start(rec,'ghosts',{x=17,y=15,radius=20,drills_ready=true}) rec.job.auto={}";

// (An inserter in the pack, an inserter ghost a walk away, and the second engineer standing on it.)
macro_rules! stood {
    () => {
        "e.insert{name='inserter',count=1} s.create_entity{name='entity-ghost',inner_name='inserter',position={11.5,0.5},force=f} Z.entity.teleport({11.5,0.5})"
    };
}
const STOOD: &str = "J.start(rec,'ghosts',{x=11,y=0,radius=4,drills_ready=true})";

// (What `c` holds of `item`: an order had it put there.)
macro_rules! put_by_order {
    ($item:literal) => {
        concat!(
            "rec.put_away={[c.unit_number]={chest=c,items={['",
            $item,
            "']=true}}} "
        )
    };
}
// (Stone to dig at 20 and no rock to take it off instead. Iron ore and coal near, so a drill can be made and fuelled: else the most dug
// by hand doesn't hold and the dig isn't told, and the suite's earlier cases leave nothing that burns.)
macro_rules! stone_patch {
    () => {
        concat!(
            "for _,o in ipairs(s.find_entities_filtered{type='simple-entity'}) do o.destroy() end ",
            "for x=-14,-10 do for y=8,12 do s.create_entity{name='iron-ore',position={x+0.5,y+0.5},amount=5000} end end ",
            "for x=20,21 do for y=0,1 do s.create_entity{name='stone',position={x+0.5,y+0.5},amount=500} end end ",
            "for x=-14,-10 do for y=-12,-8 do s.create_entity{name='coal',position={x+0.5,y+0.5},amount=5000} end end "
        )
    };
}
// (Forty iron chest ghosts, more plates than ore is dug by hand for, and iron ore near.)
macro_rules! chests_planned {
    ($kept:expr) => {
        concat!(
            "for x=-14,-10 do for y=8,12 do s.create_entity{name='iron-ore',position={x+0.5,y+0.5},amount=5000} end end ",
            $kept,
            "for i=0,39 do s.create_entity{name='entity-ghost',inner_name='iron-chest',position={11.5+2*(i%8),10.5+2*math.floor(i/8)},force=f} end"
        )
    };
}

// (Stone and coal to dig, stone in a chest the engineer was shown, and one furnace or three planned: 5 stone, or 15.)
macro_rules! kept_stone {
    () => {
        "local c=chest(8.5,0.5,'stone',100) put('burner-inserter',9.5,0.5,defines.direction.west) put('transport-belt',10.5,0.5) ping(8.5,0.5)"
    };
}
macro_rules! stone_shown {
    ($chest:expr, $last:literal) => {
        concat!(
            stone_patch!(),
            $chest,
            " for i=0,",
            $last,
            " do s.create_entity{name='entity-ghost',inner_name='stone-furnace',position={6+3*i,6},force=f} end"
        )
    };
}
const SHOWN_GHOSTS: &str = "J.start(rec,'ghosts',{x=9,y=6,radius=6,drills_ready=true})";

const SCENES: &[Scene] = &[
    // (What an order put away is for a player's ghosts, to craft from too.)
    Scene {
        name: "plates an order put in a chest, then the player's ghosts of belts made from them",
        on: false,
        setup: "own(rec,chest(6.5,0.5)) f.recipes['transport-belt'].enabled=true e.insert{name='iron-plate',count=20} for i=0,3 do s.create_entity{name='entity-ghost',inner_name='transport-belt',position={11.5+i,10.5},force=f} end",
        act: "tool('insert',{item='iron-plate',count=20,x=6.5,y=0.5})",
        meanwhile: "if not T.started and rec.job==nil and at(6.5,0.5,'iron-plate')==20 then T.started=true J.start(rec,'ghosts',{x=17,y=15,radius=20,drills_ready=true}) end",
        want: &[
            "T.started==true",
            // (There: the suite's earlier cases leave belts of their own.)
            "s.count_entities_filtered{name='transport-belt',area={{11,10},{16,11}}}==4 or s.count_entities_filtered{name='transport-belt'}..' '..said",
        ],
    },
    Scene {
        name: "another engineer stands on a ghost and walks off a moment later",
        on: false,
        setup: stood!(),
        act: STOOD,
        meanwhile: "T.t=T.t or game.tick if not T.left and game.tick-T.t>180 then T.left=true Z.entity.teleport({3,20}) end",
        want: &["s.count_entities_filtered{name='inserter'}==1"],
    },
    Scene {
        name: "another engineer stands on a ghost and stays",
        on: false,
        setup: stood!(),
        act: STOOD,
        meanwhile: "T.t=T.t or game.tick",
        want: &[
            "s.count_entities_filtered{name='inserter'}==0",
            "said:find('in the way',1,true)~=nil",
            "game.tick-T.t>=600",
        ],
    },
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
    // (What an order put away: a player's ghosts take it, those the engineer planned itself leave it and say so.)
    Scene {
        name: "panels an order put in a chest, then the player's ghosts of them",
        on: false,
        setup: panels!(),
        act: PUT,
        meanwhile: "if not T.started and rec.job==nil and at(6.5,0.5,'solar-panel')==20 then T.started=true J.start(rec,'ghosts',{x=17,y=15,radius=20,drills_ready=true}) end",
        want: &[
            "T.started==true",
            "s.count_entities_filtered{name='solar-panel'}==20",
            "at(6.5,0.5,'solar-panel')==0",
        ],
    },
    Scene {
        name: "panels an order put in a chest, then ghosts it planned itself",
        on: false,
        setup: panels!(),
        act: PUT,
        meanwhile: "if not T.started and rec.job==nil and at(6.5,0.5,'solar-panel')==20 then T.started=true J.start(rec,'ghosts',{x=17,y=15,radius=20,drills_ready=true}) rec.job.auto={} T.job=rec.job end",
        want: &[
            "T.started==true",
            "at(6.5,0.5,'solar-panel')==20",
            "helpers.table_to_json(T.job.skipped):find('an order',1,true)~=nil",
        ],
    },
    // (A part of them lying far off, in a chest of the force's production: a player's ghosts walk there, for what the chest has to spare; its own don't.)
    Scene {
        name: "half the panels far off, the player's ghosts",
        on: true,
        setup: far_part!("fed(118.5,0.5,'solar-panel',10)"),
        act: GHOSTS,
        meanwhile: "",
        want: &[
            "s.count_entities_filtered{name='solar-panel'}==5",
            "at(118.5,0.5,'solar-panel')==5",
        ],
    },
    Scene {
        name: "half the panels far off, ghosts it planned itself",
        on: true,
        setup: far_part!("fed(118.5,0.5,'solar-panel',10)"),
        act: OWN_GHOSTS,
        meanwhile: "",
        want: &["at(118.5,0.5,'solar-panel')==10"],
    },
    // (Stock far off never makes it build less: what is made of the near stock is built, the far chest stays.)
    Scene {
        name: "panels far off and the makings of as many near, ghosts it planned itself",
        on: true,
        setup: far_part!(
            "f.recipes['solar-panel'].enabled=true local m=own(rec,chest(6.5,0.5,'steel-plate',25)) m.insert{name='electronic-circuit',count=75} m.insert{name='copper-plate',count=25} fed(118.5,0.5,'solar-panel',10)"
        ),
        act: OWN_GHOSTS,
        meanwhile: "",
        want: &[
            "s.count_entities_filtered{name='solar-panel'}==5",
            "at(118.5,0.5,'solar-panel')==10",
            "(function() f.recipes['solar-panel'].enabled=false return true end)()",
        ],
    },
    // (What the take leaves alone is not counted as had, anywhere it is asked.)
    Scene {
        name: "panels an order put away and the makings of as many near, ghosts it planned itself",
        on: true,
        setup: far_part!(concat!(
            "f.recipes['solar-panel'].enabled=true local m=own(rec,chest(6.5,0.5,'steel-plate',25)) m.insert{name='electronic-circuit',count=75} m.insert{name='copper-plate',count=25} ",
            "local c=own(rec,chest(8.5,0.5,'solar-panel',5)) ",
            put_by_order!("solar-panel")
        )),
        act: OWN_GHOSTS,
        meanwhile: "",
        want: &[
            "s.count_entities_filtered{name='solar-panel'}==5",
            "at(8.5,0.5,'solar-panel')==5",
            "(function() f.recipes['solar-panel'].enabled=false return true end)()",
        ],
    },
    Scene {
        name: "panels an order put in its build chest, ghosts it planned itself",
        on: true,
        setup: far_part!(concat!(
            "local c=chest(8.5,0.5,'solar-panel',5) M.designate(rec,c,'build') ",
            put_by_order!("solar-panel")
        )),
        act: OWN_GHOSTS,
        meanwhile: "",
        want: &["at(8.5,0.5,'solar-panel')==5"],
    },
    // (A chest of the force's production nothing fills by itself, filled by an order.)
    Scene {
        name: "panels an order put in a chest nothing fills, ghosts it planned itself",
        on: true,
        setup: far_part!(concat!(
            "local c=chest(8.5,0.5,'solar-panel',120) put('burner-inserter',9.5,0.5,defines.direction.west) put('transport-belt',10.5,0.5) ",
            put_by_order!("solar-panel")
        )),
        act: OWN_GHOSTS,
        meanwhile: "",
        want: &["s.count_entities_filtered{name='solar-panel'}==0"],
    },
    Scene {
        name: "parts an arm takes on to a belt are not counted before the drills are decided",
        on: true,
        setup: chests_planned!(
            "local c=own(rec,chest(8.5,0.5,'iron-chest',40)) put('burner-inserter',9.5,0.5,defines.direction.west) put('transport-belt',10.5,0.5) "
        ),
        act: "local ok,r=pcall(J.start,rec,'ghosts',{x=17,y=15,radius=20}) said=ok and '' or (type(r)=='table' and r.message or tostring(r))",
        meanwhile: "if rec.starter and rec.starter.ores[1] then T.need=rec.starter.ores[1].need end",
        want: &["T.need==320"],
    },
    // (What the plates are made into counts no plate the take leaves: an arm empties that chest onto a belt.)
    Scene {
        name: "plates an arm takes on to a belt are not counted before the drills are decided",
        on: true,
        setup: chests_planned!(
            "local c=own(rec,chest(8.5,0.5,'iron-plate',1000)) put('burner-inserter',9.5,0.5,defines.direction.west) put('transport-belt',10.5,0.5) "
        ),
        act: "local ok,r=pcall(J.start,rec,'ghosts',{x=17,y=15,radius=20}) said=ok and '' or (type(r)=='table' and r.message or tostring(r))",
        meanwhile: "if rec.starter and rec.starter.ores[1] then T.need=rec.starter.ores[1].need end",
        want: &["T.need==320 or tostring(T.need)..' '..said"],
    },
    // (An errand that picks its sources itself, as one round a belt line does: its own works pass by what an order put away.)
    Scene {
        name: "an errand of its own passes by what an order put away",
        on: true,
        setup: concat!(
            "local c=chest(8.5,0.5,'solar-panel',120) put('burner-inserter',9.5,0.5,defines.direction.west) put('transport-belt',10.5,0.5) ",
            put_by_order!("solar-panel")
        ),
        act: "J.start(rec,'supply',{item='solar-panel',count=20},{})",
        meanwhile: "",
        want: &["e.get_item_count('solar-panel')==0"],
    },
    Scene {
        name: "an errand for an order takes what an order put away",
        on: true,
        setup: concat!(
            "local c=chest(8.5,0.5,'solar-panel',120) put('burner-inserter',9.5,0.5,defines.direction.west) put('transport-belt',10.5,0.5) ",
            put_by_order!("solar-panel")
        ),
        act: "J.start(rec,'supply',{item='solar-panel',count=20,by=rec.owner},{})",
        meanwhile: "",
        want: &["e.get_item_count('solar-panel')==20"],
    },
    // (Stone dug by hand is counted as it comes in: a dig that got none isn't told as mined, nor counted against the most it digs.)
    Scene {
        name: "a ghost's stone it can't get to dig isn't counted as mined",
        on: false,
        setup: concat!(
            stone_patch!(),
            "settings.global['ai-engineer-teleport-when-stuck']={value=false} ",
            "local o=game.forces.other or game.create_force('other') f.set_friend(o,true) o.set_friend(f,true) ",
            "for x=15,27 do for y=-6,7 do if x==15 or x==27 or y==-6 or y==7 then s.create_entity{name='stone-wall',position={x+0.5,y+0.5},force=o} end end end ",
            "s.create_entity{name='entity-ghost',inner_name='stone-furnace',position={6,6},force=f}"
        ),
        act: "J.start(rec,'ghosts',{x=6,y=6,radius=3,drills_ready=true})",
        meanwhile: "",
        want: &[
            "said:find('stone-furnace',1,true)~=nil",
            "said:find('mined_by_hand',1,true)==nil",
            "(function() settings.global['ai-engineer-teleport-when-stuck']={value=true} return true end)()",
        ],
    },
    Scene {
        name: "a ghost's stone dug by hand is told as mined",
        on: false,
        setup: concat!(
            stone_patch!(),
            "s.create_entity{name='entity-ghost',inner_name='stone-furnace',position={6,6},force=f}"
        ),
        act: "J.start(rec,'ghosts',{x=6,y=6,radius=3,drills_ready=true})",
        meanwhile: "",
        want: &[
            "s.count_entities_filtered{name='stone-furnace'}==1",
            "said:find('\"mined_by_hand\":{\"stone\":10}',1,true)~=nil",
        ],
    },
    // (What the take leaves in a chest is no stone had: the dig is held to the rule and told all the same.)
    Scene {
        name: "stone dug by hand is told beside a shown chest an arm empties",
        on: false,
        setup: stone_shown!(kept_stone!(), 0),
        act: SHOWN_GHOSTS,
        meanwhile: "",
        want: &[
            "said:find('\"mined_by_hand\":{\"stone\":10}',1,true)~=nil",
            "at(8.5,0.5,'stone')>0",
        ],
    },
    Scene {
        name: "no more stone than the rule's is dug beside a shown chest an arm empties",
        on: false,
        setup: stone_shown!(kept_stone!(), 2),
        act: SHOWN_GHOSTS,
        meanwhile: "",
        want: &[
            "s.count_entities_filtered{name='stone-furnace'}<3",
            "said:find('stone',1,true)~=nil",
            "e.get_item_count('stone')<=10",
        ],
    },
    Scene {
        name: "stone dug by hand is capped with a shown chest far off",
        on: false,
        setup: stone_shown!(
            "s.request_to_generate_chunks({300,0},1) s.force_generate_chunk_requests() local c=chest(300.5,0.5,'stone',100) ping(300.5,0.5)",
            2
        ),
        act: SHOWN_GHOSTS,
        meanwhile: "",
        want: &[
            "at(300.5,0.5,'stone')<100 or s.count_entities_filtered{name='stone-furnace'}<3",
            "e.get_item_count('stone')<=10",
        ],
    },
    // (The take won't walk that far for so few, so the drills are decided without them.)
    Scene {
        name: "a shown chest too far off for so little stone doesn't keep the drills away",
        on: false,
        setup: stone_shown!(
            "s.request_to_generate_chunks({300,0},1) s.force_generate_chunk_requests() local c=chest(300.5,0.5,'stone',100) ping(300.5,0.5)",
            2
        ),
        act: "local ok,r=pcall(J.start,rec,'ghosts',{x=9,y=6,radius=6}) said=ok and '' or (type(r)=='table' and r.message or tostring(r))",
        meanwhile: "if rec.starter and rec.starter.ores[1] then T.ore=rec.starter.ores[1].ore end",
        want: &["T.ore=='stone' or tostring(T.ore)..' '..said"],
    },
];

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/ghosts", SCENES).await
}
