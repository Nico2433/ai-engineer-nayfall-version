//! Nobody gets past the one question (`base_supply.may_take`): what is another engineer's - built by it, or marked for it by a player, its
//! kit's row included - and the engineer's own kit are left alone by orders and by its own work, with the setting on and off.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

const NOTHING: &str = "B.available(rec,'iron-plate','normal')==0 and #B.surplus(rec,8)==0 and S.find(rec,'iron-plate','normal',8)==nil";
const CRAFT: &str = "tool('craft',{recipe='iron-chest',count=1})";
const KEEP: &str = "local ap=mod('autopilot') local a=ap.H.get_items(rec,ap.survey(rec),{{'iron-chest',2}},'keep-busy') if a then J.start(rec,a.kind,a.args,{name='x'}) end";

// (What its own work would do for it, not done: `trips(x,y)` says whether that goes to the chest there.)
macro_rules! plan {
    ($item:literal) => {
        concat!(
            "local ap=mod('autopilot') local a=ap.H.get_items(rec,ap.survey(rec),{{'",
            $item,
            "',1}},'keep-busy') OUT=a and helpers.table_to_json(a) or 'null'"
        )
    };
}
const PLAN_STONE: &str = plan!("stone-furnace");
const PLAN_WOOD: &str = plan!("wooden-chest");

fn scenes() -> Vec<Scene> {
    let scene = |name, on, setup, act, want| Scene {
        name,
        on,
        setup,
        act,
        meanwhile: "",
        want,
    };
    vec![
        scene(
            "a furnace Zed built",
            true,
            "own(Z,made(12,0,'iron-plate',60))",
            CRAFT,
            &[
                "B.withdraw(rec,{entity=thing(12,0),unit=thing(12,0).unit_number,kind='machine'},'iron-plate','normal',10)==nil",
                "at(12,0)==60",
                NOTHING,
            ],
        ),
        scene(
            "a fed chest Zed built",
            true,
            "own(Z,fed(12.5,8.5,'iron-plate',60))",
            CRAFT,
            &["at(12.5,8.5)==60", NOTHING],
        ),
        scene(
            "a fed chest that is Zed's kit",
            true,
            "M.designate(Z,fed(12.5,8.5,'iron-plate',300),'kit')",
            CRAFT,
            &[
                "at(12.5,8.5)==300",
                NOTHING,
                "B.may_take(rec,thing(12.5,8.5))==nil",
            ],
        ),
        scene(
            "a fed chest beside Zed's kit",
            true,
            "fed(12.5,8.5,'iron-plate',300) M.designate(Z,put('steel-chest',13.5,8.5),'kit')",
            CRAFT,
            &[
                "at(12.5,8.5)==300",
                NOTHING,
                "B.may_take(rec,thing(12.5,8.5))==nil",
            ],
        ),
        scene(
            "Zed's storage inside a place it remembers",
            false,
            "M.designate(Z,chest(14.5,8.5,'iron-plate',100),'storage') M.set_place(rec,'yard',{x=14,y=8},s.name,nil,12)",
            CRAFT,
            &["at(14.5,8.5)==100", "B.may_take(rec,thing(14.5,8.5))==nil"],
        ),
        scene(
            "its own fed kit chest, by itself",
            true,
            "M.designate(rec,fed(12.5,8.5,'iron-plate',300),'kit')",
            KEEP,
            &[
                "at(12.5,8.5)==300",
                "B.available(rec,'iron-plate','normal')==0",
            ],
        ),
        scene(
            "the row of its kit chest, by itself",
            false,
            "M.designate(rec,chest(12.5,8.5,'copper-plate',100),'kit') chest(13.5,8.5,'iron-plate',100)",
            "pcall(J.start,rec,'collect',{item='iron-plate',count=20},{name='x'})",
            &[
                "at(13.5,8.5)==100",
                "B.may_take(rec,thing(13.5,8.5),'gear')==true",
            ],
        ),
        // (A player's mark says whose it is, whoever built it.)
        scene(
            "a chest it built, marked as Zed's kit",
            false,
            "M.designate(Z,own(rec,chest(12.5,8.5,'iron-plate',100)),'kit')",
            CRAFT,
            &[
                "at(12.5,8.5)==100",
                "B.may_take(rec,thing(12.5,8.5))==nil",
                "B.may_take(Z,thing(12.5,8.5),'gear')==true",
            ],
        ),
        scene(
            "a chest it built, marked as Zed's kit, by itself",
            false,
            "M.designate(Z,own(rec,chest(12.5,8.5,'iron-plate',100)),'kit')",
            "pcall(J.start,rec,'collect',{item='iron-plate',count=20},{name='x'}) SAID='' local ap=mod('autopilot') HELD=mod('poles').stock(rec)('iron-plate')",
            &["at(12.5,8.5)==100", "HELD==0"],
        ),
        scene(
            "a far chest it built, marked as Zed's storage",
            false,
            "M.designate(Z,own(rec,chest(112.5,0.5,'iron-plate',100)),'storage')",
            CRAFT,
            &["at(112.5,0.5)==100"],
        ),
        scene(
            "a chest it built, marked for both",
            false,
            "local c=own(rec,chest(12.5,8.5,'iron-plate',100)) M.designate(Z,c,'storage') M.designate(rec,c,'build')",
            CRAFT,
            &["at(12.5,8.5)<100", "B.may_take(Z,thing(12.5,8.5))==true"],
        ),
        scene(
            "the belt that ends at Zed's kit chest",
            true,
            "local b=put('transport-belt',10.5,8.5) put('inserter',11.5,8.5,defines.direction.west) M.designate(Z,put('steel-chest',12.5,8.5),'kit') for i=1,2 do local l=b.get_transport_line(i) for k=0,3 do l.insert_at(k*0.25+0.05,{name='iron-plate',count=1}) end end",
            "tool('craft',{recipe='iron-gear-wheel',count=1})",
            &["e.get_item_count('iron-gear-wheel')==0", NOTHING],
        ),
        // (What was shown for an earlier request is given, not production: nobody walks to it as that.)
        scene(
            "a far chest shown for an earlier request",
            true,
            "local c=chest(110.5,0.5,'iron-plate',700,'requester-chest') rec.shown={[c.unit_number]=game.tick}",
            "tool('craft',{recipe='iron-chest',count=5})",
            &[
                "e.position.x<10",
                "at(110.5,0.5)==700",
                "said:find('requester chest',1,true)~=nil",
            ],
        ),
        // (The marks are kept, and read again when a chest or the memory changes.)
        scene(
            "marks that change",
            true,
            "M.designate(Z,put('steel-chest',13.5,8.5),'kit')",
            "local c=chest(12.5,8.5) assert(not B.siblings(rec,put('steel-chest',30.5,8.5))) OUT={B.siblings(rec,c)} mod('standing').changed(c) OUT[2]=B.siblings(rec,c) local k=Z.marked B.siblings(rec,c) OUT[3]=k==Z.marked M.forget(Z,Z.memory.chests[1].id) OUT[4]=B.siblings(rec,c)",
            &["OUT[2]==true", "OUT[3]==true", "OUT[4]==false"],
        ),
        // (What a player gave another engineer is out of the lists its own work plans trips from: it digs instead.)
        scene(
            "its stone drill's chest, marked for Zed: stone by itself",
            false,
            "M.designate(Z,drilled(12.5,8.5,'stone',50),'storage')",
            PLAN_STONE,
            &[
                "OUT~='null'",
                "not trips(12.5,8.5)",
                "#mod('autopilot').outlets(rec,'stone')==0",
            ],
        ),
        scene(
            "its stone drill's chest, marked for Zed: wood by itself",
            false,
            "M.designate(Z,drilled(12.5,8.5,'wood',50),'storage') s.create_entity{name='tree-01',position={-12,8}}",
            PLAN_WOOD,
            &["OUT~='null'", "not trips(12.5,8.5)"],
        ),
        scene(
            "its stone drill's chest, marked as its own kit",
            false,
            "M.designate(rec,drilled(12.5,8.5,'stone',50),'kit')",
            PLAN_STONE,
            &["OUT~='null'", "not trips(12.5,8.5)"],
        ),
        scene(
            "a plate chest of its ore lines, marked for Zed",
            false,
            "for i,x in ipairs({12.5,20.5}) do local c=own(rec,chest(x,8.5,'iron-plate',100)) if i==1 then M.designate(Z,c,'storage') end end",
            "rec.auto=rec.auto or {fails={},skip={},skipped={}} rec.auto.ore_plan={parts={['12,8']='steel-chest',['20,8']='steel-chest'}} OUT=mod('autopilot').survey(rec).plate_chests rec.auto.ore_plan=nil",
            &["#OUT==1", "OUT[1].position.x==20.5"],
        ),
        // (And a chest the hand refused, whatever for, isn't gone to again before that changes.)
        scene(
            "its stone drill's chest, refused on the last trip",
            false,
            "drilled(12.5,8.5,'stone',50)",
            concat!(
                "local c,ask=thing(12.5,8.5),B.may_take local U=mod('util') local log=U.unexpected U.unexpected=function() end ",
                "B.may_take=function(r,m,...) if m==c then return nil,'for the test' end return ask(r,m,...) end ",
                "B.take_out(rec,c,'stone',5,'normal','work') U.unexpected=log ",
                "local ap=mod('autopilot') local function plan() return helpers.table_to_json(ap.H.get_items(rec,ap.survey(rec),{{'stone-furnace',1}},'keep-busy') or {}) end ",
                "OUT=plan() B.may_take=ask THEN=plan()"
            ),
            &["not trips(12.5,8.5)", "trips(12.5,8.5,THEN)"],
        ),
        // (What stays: a chest it was given is its own whoever built it, and one of the kit's row with a role of its own is no kit.)
        scene(
            "a chest Zed built, given to it",
            false,
            "M.designate(rec,own(Z,chest(12.5,8.5,'iron-plate',100)),'build')",
            CRAFT,
            &[
                "at(12.5,8.5)<100",
                "e.get_item_count('iron-chest')==1",
                "S.find(rec,'iron-plate','normal',8).unit==thing(12.5,8.5).unit_number",
            ],
        ),
        scene(
            "its build chest beside its kit chest, by itself",
            false,
            "M.designate(rec,put('steel-chest',12.5,8.5),'kit') M.designate(rec,chest(13.5,8.5,'iron-plate',100),'build')",
            "pcall(J.start,rec,'collect',{item='iron-plate',count=20},{name='x'})",
            &["at(13.5,8.5)==80"],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/gate", &scenes()).await
}
