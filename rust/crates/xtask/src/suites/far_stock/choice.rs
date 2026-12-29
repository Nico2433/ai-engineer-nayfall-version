//! One choice of where to go (`supply.lua`): by what each place brings and how far it is, every tier alike; what one doesn't cover is asked
//! again, several together count, and one that goes, empties or is upgraded on the way doesn't end the order.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

const ONE: &str = "tool('craft',{recipe='iron-chest',count=1})";
const DONE: &str = "e.get_item_count('iron-chest')==1";

// (Its own furnace with sixty plates, an inserter without power against it.)
macro_rules! armed {
    () => {
        "own(rec,made(12,0,'iron-plate',60)) put('inserter',13.5,0.5,defines.direction.west) put('wooden-chest',14.5,0.5)"
    };
}

// (A machine of its own with gears ready: its furnaces keep-busy empties another way.)
macro_rules! gears {
    () => {
        "local function gears(x,y,n) local m=own(rec,put('assembling-machine-1',x,y)) m.set_recipe('iron-gear-wheel') m.get_output_inventory().insert{name='iron-gear-wheel',count=n} end"
    };
}

fn scenes() -> Vec<Scene> {
    let scene = |name, on, setup, act, meanwhile, want| Scene {
        name,
        on,
        setup,
        act,
        meanwhile,
        want,
    };
    // (Two own chests, the nearer to the west; once it is on its way there something happens to it.)
    let two = "own(rec,chest(-69.5,0.5,'iron-plate',100,'iron-chest')) own(rec,chest(90.5,0.5,'iron-plate',100,'iron-chest'))";
    vec![
        scene(
            "one plate in a far given chest, 800 near",
            true,
            "M.designate(rec,chest(-118.5,0.5,'iron-plate',1),'build') fed(15.5,0.5,'iron-plate',800)",
            ONE,
            "",
            &[DONE, "at(-118.5,0.5)==1", "e.position.x>-20"],
        ),
        scene(
            "a full given chest far off, 800 near",
            true,
            "M.designate(rec,chest(-118.5,0.5,'iron-plate',800),'build') fed(15.5,0.5,'iron-plate',800)",
            ONE,
            "",
            &[DONE, "at(-118.5,0.5)==800"],
        ),
        scene(
            "a few near, the rest far",
            true,
            "made(12,0,'iron-plate',11) fed(110.5,0.5,'iron-plate',800)",
            "tool('craft',{recipe='iron-chest',count=5})",
            "",
            &["e.get_item_count('iron-chest')==5"],
        ),
        scene(
            "a pad with three plates",
            true,
            "local p=put('cargo-landing-pad',-118,0) p.insert{name='iron-plate',count=3} fed(90.5,0.5,'iron-plate',800)",
            ONE,
            "",
            &[DONE, "at(-118,0)==3"],
        ),
        scene(
            "its own furnace that an arm empties, a chest farther off",
            false,
            concat!(armed!(), " own(rec,chest(40.5,0.5,'iron-plate',100))"),
            ONE,
            "",
            &[DONE, "at(12,0)==60"],
        ),
        scene(
            "the same for an insert",
            false,
            concat!(
                armed!(),
                " own(rec,chest(40.5,0.5,'iron-plate',100)) put('wooden-chest',5.5,5.5)"
            ),
            "tool('insert',{item='iron-plate',count=8,x=5.5,y=5.5})",
            "",
            &["at(5.5,5.5)==8", "at(12,0)==60"],
        ),
        scene(
            "its own furnace that an arm empties near, a chest at the far end of the base",
            false,
            concat!(armed!(), " own(rec,chest(95.5,0.5,'iron-plate',100))"),
            ONE,
            "",
            &[DONE, "at(12,0)<60", "at(95.5,0.5)==100"],
        ),
        scene(
            "its own furnace that an arm empties near, a production chest farther off",
            true,
            concat!(armed!(), " fed(60.5,0.5,'iron-plate',800)"),
            ONE,
            "",
            &[DONE, "at(12,0)<60", "at(60.5,0.5)==800"],
        ),
        scene(
            "nothing else has it",
            false,
            armed!(),
            ONE,
            "",
            &[DONE, "at(12,0)<60"],
        ),
        scene(
            "it is pinged",
            false,
            concat!(armed!(), " own(rec,chest(40.5,0.5,'iron-plate',100))"),
            "ping(12,0) tool('craft',{recipe='iron-chest',count=1})",
            "",
            &[DONE, "at(12,0)<60"],
        ),
        scene(
            "its own chest, marked for another engineer, asked for in the tick the mark is taken back",
            false,
            "local c=own(rec,chest(12.5,0.5,'iron-plate',60)) M.designate(storage.engineers[2],c,'build')",
            "S.find(rec,'iron-plate','normal',8) M.forget(storage.engineers[2],nil,nil,{x=12.5,y=0.5}) tool('craft',{recipe='iron-chest',count=1})",
            "",
            &[DONE, "at(12.5,0.5)<60"],
        ),
        scene(
            "its own chest, asked for in the tick another engineer gets it",
            false,
            "own(rec,chest(12.5,0.5,'iron-plate',60))",
            "S.find(rec,'iron-plate','normal',8) M.designate(storage.engineers[2],thing(12.5,0.5),'build') tool('craft',{recipe='iron-chest',count=1}) T.job=rec.job~=nil",
            "",
            &["T.job==false", "SAID~=''", "at(12.5,0.5)==60"],
        ),
        scene(
            "a column of its own furnaces is one place",
            false,
            "for y=-20,18,2 do own(rec,made(12,y,'iron-plate',10)) end",
            "tool('craft',{recipe='iron-chest',count=20}) T.steps=rec.job and #(rec.job.steps or {})",
            "",
            &["e.get_item_count('iron-chest')==20", "T.steps==17"],
        ),
        scene(
            "the column, by itself: one trip",
            false,
            concat!(gears!(), " for y=-24,21,3 do gears(12.5,y+0.5,5) end"),
            "local ap=mod('autopilot') local a=ap.H.get_items(rec,ap.survey(rec),{{'iron-gear-wheel',80}},'keep-busy') T.steps=a and #a.args.steps",
            "",
            &["T.steps==16"],
        ),
        scene(
            "a gear machine that an arm empties, by itself",
            false,
            concat!(
                gears!(),
                " gears(12.5,0.5,20) put('inserter',14.5,0.5,defines.direction.west) put('wooden-chest',15.5,0.5) gears(-12.5,0.5,20)"
            ),
            "local ap=mod('autopilot') local a=ap.H.get_items(rec,ap.survey(rec),{{'iron-gear-wheel',10}},'keep-busy') OUT=a and helpers.table_to_json(a) or 'none'",
            "",
            &[
                "OUT:find('\"x\":-12.5',1,true)~=nil",
                "OUT:find('\"x\":12.5',1,true)==nil",
            ],
        ),
        scene(
            "two of its own that together have it",
            false,
            "own(rec,chest(112.5,0.5,'iron-plate',60)) own(rec,chest(114.5,0.5,'iron-plate',60))",
            "tool('craft',{recipe='iron-chest',count=10})",
            "",
            &["e.get_item_count('iron-chest')==10"],
        ),
        scene(
            "two of its own that together have it, production on",
            true,
            "own(rec,chest(112.5,0.5,'iron-plate',60)) own(rec,chest(114.5,0.5,'iron-plate',60))",
            "tool('craft',{recipe='iron-chest',count=10})",
            "",
            &["e.get_item_count('iron-chest')==10"],
        ),
        scene(
            "a far provider chest of its own",
            false,
            "own(rec,chest(112.5,0.5,'iron-plate',60,'passive-provider-chest'))",
            ONE,
            "",
            &[DONE],
        ),
        scene(
            "its chest is destroyed on the way",
            false,
            two,
            ONE,
            "if not T.done and e.position.x<-20 then T.done=true thing(-69.5,0.5).destroy() end",
            &["T.done", DONE],
        ),
        scene(
            "its chest is emptied on the way",
            false,
            two,
            ONE,
            "if not T.done and e.position.x<-20 then T.done=true thing(-69.5,0.5).clear_items_inside() end",
            &["T.done", DONE],
        ),
        scene(
            "its chest is half emptied on the way",
            false,
            two,
            ONE,
            "if not T.done and e.position.x<-20 then T.done=true thing(-69.5,0.5).remove_item{name='iron-plate',count=96} end",
            &["T.done", DONE],
        ),
        scene(
            "its chest is upgraded on the way",
            false,
            two,
            ONE,
            "if not T.done and e.position.x<-20 then T.done=true rec.built[s.create_entity{name='steel-chest',position={-69.5,0.5},force=f,fast_replace=true,spill=false}.unit_number]=thing(-69.5,0.5) rec.built_index=nil end",
            &["T.done", DONE, "e.position.x<0"],
        ),
        scene(
            "a production chest is destroyed on the way",
            true,
            "fed(-39.5,0.5,'iron-plate',100) fed(50.5,0.5,'iron-plate',100)",
            ONE,
            "if not T.done and e.position.x<-10 then T.done=true thing(-39.5,0.5).destroy() end",
            &["T.done", DONE],
        ),
        scene(
            "an insert out of its own furnace",
            false,
            "own(rec,made(20,10,'iron-plate',30)) put('wooden-chest',5.5,10.5)",
            "tool('insert',{item='iron-plate',count=20,x=5.5,y=10.5})",
            "",
            &["at(5.5,10.5)==20", "at(20,10)==10"],
        ),
        scene(
            "an insert into its own chest that holds some, the other chest goes on the way",
            false,
            "own(rec,chest(-60.5,0.5,'iron-plate',100)) own(rec,chest(6.5,4.5,'iron-plate',100))",
            "tool('insert',{item='iron-plate',count=20,x=6.5,y=4.5})",
            "if not T.done and e.position.x<-15 then T.done=true thing(-60.5,0.5).destroy() end",
            &[
                "T.done",
                "at(6.5,4.5)==100",
                "e.get_item_count('iron-plate')==0",
            ],
        ),
        scene(
            "the same into a chest given to build from, the other is emptied",
            false,
            "own(rec,chest(-60.5,0.5,'iron-plate',100)) M.designate(rec,chest(6.5,4.5,'iron-plate',100),'build')",
            "tool('insert',{item='iron-plate',count=20,x=6.5,y=4.5})",
            "if not T.done and e.position.x<-15 then T.done=true thing(-60.5,0.5).clear_items_inside() end",
            &[
                "T.done",
                "at(6.5,4.5)==100",
                "e.get_item_count('iron-plate')==0",
            ],
        ),
        scene(
            // (An order goes far when nothing near has it and the walk is worth it.)
            "an insert whose chest is emptied goes far for it",
            false,
            "own(rec,chest(-40.5,0.5,'iron-plate',100)) own(rec,chest(150.5,0.5,'iron-plate',100)) put('wooden-chest',6.5,4.5)",
            "tool('insert',{item='iron-plate',count=20,x=6.5,y=4.5})",
            "if not T.done and e.position.x<-15 then T.done=true thing(-40.5,0.5).clear_items_inside() end",
            &["T.done", "at(6.5,4.5)==20", "at(150.5,0.5)==50"],
        ),
        // (What they hold together isn't enough: the order goes round them.)
        scene(
            "a round: its own furnace that an arm empties near, a chest at the far end of the base",
            false,
            concat!(
                armed!(),
                " own(rec,chest(95.5,0.5,'iron-plate',10)) put('wooden-chest',5.5,5.5)"
            ),
            "T.first=mod('supply').machines_with(rec,'iron-plate')[1].position.x tool('insert',{item='iron-plate',count=100,x=5.5,y=5.5})",
            "",
            &["T.first==12", "at(5.5,5.5)==70"],
        ),
        scene(
            "a round: a chest a little farther than the furnace that an arm empties",
            false,
            concat!(
                armed!(),
                " own(rec,chest(30.5,0.5,'iron-plate',10)) put('wooden-chest',5.5,5.5)"
            ),
            "T.first=mod('supply').machines_with(rec,'iron-plate')[1].position.x tool('insert',{item='iron-plate',count=100,x=5.5,y=5.5})",
            "",
            &["T.first==30.5", "at(5.5,5.5)==70"],
        ),
        scene(
            "an insert whose chest is emptied goes to the next one near",
            false,
            "own(rec,chest(-40.5,0.5,'iron-plate',100)) own(rec,chest(50.5,0.5,'iron-plate',100)) put('wooden-chest',6.5,4.5)",
            "tool('insert',{item='iron-plate',count=20,x=6.5,y=4.5})",
            "if not T.done and e.position.x<-15 then T.done=true thing(-40.5,0.5).clear_items_inside() end",
            &["T.done", "at(6.5,4.5)==20"],
        ),
        scene(
            "keep-busy: a far given chest first on the list, one near",
            false,
            "M.designate(rec,chest(-118.5,0.5,'iron-chest',5),'build') M.designate(rec,chest(15.5,0.5,'iron-chest',5),'storage')",
            "local ap=mod('autopilot') local a=ap.H.get_items(rec,ap.survey(rec),{{'iron-chest',2}},'keep-busy') if a then J.start(rec,a.kind,a.args,{name='x'}) end",
            "",
            &[
                "at(15.5,0.5,'iron-chest')==3",
                "at(-118.5,0.5,'iron-chest')==5",
            ],
        ),
        scene(
            "an insert: a far given chest with one, 800 near",
            true,
            "M.designate(rec,chest(-118.5,0.5,'iron-plate',1),'build') fed(15.5,0.5,'iron-plate',800) put('wooden-chest',5.5,5.5)",
            "tool('insert',{item='iron-plate',count=8,x=5.5,y=5.5})",
            "",
            &["at(5.5,5.5)==8", "at(-118.5,0.5)==1"],
        ),
        scene(
            "an insert: a full given chest far off, 800 near",
            true,
            "M.designate(rec,chest(-118.5,0.5,'iron-plate',800),'build') fed(15.5,0.5,'iron-plate',800) put('wooden-chest',5.5,5.5)",
            "tool('insert',{item='iron-plate',count=8,x=5.5,y=5.5})",
            "",
            &["at(5.5,5.5)==8", "at(-118.5,0.5)==800"],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/choice", &scenes()).await
}
