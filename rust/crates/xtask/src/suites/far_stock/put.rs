//! What an order had it put into a chest is left there by its own work, however the order named it; what it put there by itself
//! (an arming's building items, the gear it gives back, what a siege borrowed) is no order's.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

// (Four belts it plans itself, once the chest holds `$n` of them: a goal's build takes them by the same row. Counted where they are
// planned: the suite's earlier cases leave belts elsewhere.)
macro_rules! belts_built {
    ($n:literal) => {
        concat!(
            "if not T.started and rec.job==nil and at(6.5,0.5,'transport-belt')==", $n,
            " and e.get_item_count('transport-belt')==0 then T.started=true for i=0,3 do s.create_entity{name='entity-ghost',inner_name='transport-belt',position={12.5+i,10.5},force=f} end ",
            "J.start(rec,'ghosts',{x=14,y=10,radius=8,drills_ready=true}) rec.job.auto={} T.job=rec.job end"
        )
    };
}
const ARM: &str = "tool('defense',{action='arm'})";

const SCENES: &[Scene] = &[
    Scene {
        name: "belts an arming put into the build chest, then belts it plans itself",
        on: false,
        setup: "local c=own(rec,chest(6.5,0.5,'transport-belt',400)) M.designate(rec,c,'build') e.insert{name='transport-belt',count=40}",
        act: ARM,
        meanwhile: belts_built!("440"),
        want: &[
            "T.started==true",
            "s.count_entities_filtered{name='transport-belt',position={14,10},radius=8}==4",
        ],
    },
    Scene {
        name: "the armor an arming gave back into a storage chest, found by the next",
        on: false,
        setup: concat!(
            "local c=own(rec,chest(6.5,0.5,'heavy-armor',1)) M.designate(rec,c,'storage') ",
            "e.get_inventory(defines.inventory.character_armor).insert{name='light-armor',count=1}"
        ),
        act: ARM,
        meanwhile: concat!(
            "if not T.again and rec.job==nil and at(6.5,0.5,'light-armor')==1 then T.again=true ",
            "e.get_inventory(defines.inventory.character_armor).clear() tool('defense',{action='arm'}) end"
        ),
        want: &[
            "T.again==true",
            "e.get_inventory(defines.inventory.character_armor)[1].valid_for_read and e.get_inventory(defines.inventory.character_armor)[1].name=='light-armor'",
        ],
    },
    // (Asked by the row a clear's support asks by.)
    Scene {
        name: "turrets a siege borrowed, given back, there for the next clear",
        on: false,
        setup: concat!(
            "local c=own(rec,chest(6.5,0.5)) M.designate(rec,c,'storage') e.insert{name='gun-turret',count=4} ",
            "rec.defense.lent={['gun-turret']={count=4,had=0,chest=c}}"
        ),
        act: "T.looking=true",
        meanwhile: "T.t=T.t or game.tick T.looking=at(6.5,0.5,'gun-turret')~=4 and game.tick-T.t<1800",
        want: &[
            "at(6.5,0.5,'gun-turret')==4",
            "(function() local n=0 for _,l in ipairs(S.where(rec,{item='gun-turret',need=4,row='gear'}).lines) do n=n+l.avail end return n==4 end)()",
        ],
    },
    Scene {
        name: "everything carried put into a chest by order, then belts it plans itself",
        on: false,
        setup: "own(rec,chest(6.5,0.5)) e.insert{name='transport-belt',count=40}",
        act: "tool('insert',{all=true,x=6.5,y=0.5})",
        meanwhile: belts_built!("40"),
        want: &[
            "T.started==true",
            "at(6.5,0.5,'transport-belt')==40",
            "s.count_entities_filtered{name='transport-belt',position={14,10},radius=8}==0",
        ],
    },
    // (Ringed by another force's walls and one chest of its own: it takes that one down, gets out and puts it back, a new chest.)
    Scene {
        name: "the chest it takes down to get out keeps what an order put there",
        on: false,
        setup: concat!(
            "local o=game.forces.other or game.create_force('other') f.set_friend(o,true) o.set_friend(f,true) e.teleport({0.5,0.5}) ",
            "for x=-1,1 do for y=-1,1 do if (x~=0 or y~=0) and not (x==1 and y==0) then s.create_entity{name='stone-wall',position={x+0.5,y+0.5},force=o} end end end ",
            "local c=own(rec,chest(1.5,0.5,'transport-belt',40)) rec.put_away={[c.unit_number]={chest=c,items={['transport-belt']=true}}} T.unit=c.unit_number"
        ),
        act: "tool('walk_to',{x=20,y=0})",
        meanwhile: "",
        want: &[
            "said:find('shut in',1,true)~=nil",
            "(function() local c=thing(1.5,0.5) return c~=nil and c.unit_number~=T.unit and mod('put_away').holds(rec,c,'transport-belt') end)()",
        ],
    },
    // (A hold is loaded only when asked, and an order that waits for drills was asked: its start again, played here as the drills'
    // end does it, with the stone already in the pack.)
    Scene {
        name: "stone for a named hold, ordered again once its drills are up",
        on: false,
        setup: concat!(
            "for x=-14,-10 do for y=8,12 do s.create_entity{name='iron-ore',position={x+0.5,y+0.5},amount=5000} end end ",
            "for x=-14,-10 do for y=-12,-8 do s.create_entity{name='stone',position={x+0.5,y+0.5},amount=5000} end end ",
            // (Coal too: with nothing that burns no drill could be fuelled, and it digs the stone by hand instead of waiting.)
            "for x=8,12 do for y=-12,-8 do s.create_entity{name='coal',position={x+0.5,y+0.5},amount=5000} end end ",
            "for _,o in ipairs(s.find_entities_filtered{type='simple-entity'}) do o.destroy() end ",
            "chest(6.5,0.5,nil,nil,'aie-test-hold')"
        ),
        act: concat!(
            "ping(6.5,0.5) tool('insert',{item='stone',count=30,x=6.5,y=0.5}) ",
            "local st=rec.starter if st then T.waited=true rec.starter=nil e.insert{name='stone',count=30} mod('autopilot').start_order(rec,st) end"
        ),
        meanwhile: "",
        want: &["T.waited==true", "at(6.5,0.5,'stone')==30"],
    },
];

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/put", SCENES).await
}
