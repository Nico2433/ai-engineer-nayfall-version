//! What the getting brings against what a bill says: the engineer asks for a list as a build does (`get_items`, again after each job)
//! till it has it. The first five setups are scenes of a seeded run at the edge, where the bill asks for about what there is (their
//! seed and number in the names).
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

/// The seed rig's `own` and given chest.
macro_rules! given {
    ($c:literal) => {
        concat!(
            "rec.memory=rec.memory or {entries={},places={},vehicles={},next=9,chests={}} table.insert(rec.memory.chests,{entity=",
            $c,
            ",role='build'}) "
        )
    };
}

/// Asks for `$list` whenever it has nothing to do, till it holds all of it. The bill is asked first: `T.lack`.
macro_rules! asks {
    ($list:literal) => {
        (
            concat!(
                "T.list=",
                $list,
                " local bill={} for _,x in ipairs(T.list) do bill[x[1]]=x[2] end T.lack=J.bill_lacks(rec,bill)"
            ),
            "if T.list and rec.job==nil and e.crafting_queue_size==0 then local short=false for _,x in ipairs(T.list) do short=short or e.get_item_count(x[1])<x[2] end if short then local a,why=J.get_items(rec,T.list,'x') why=why and mod('words.init').say(why) T.why=why T.looking=why~=nil and why:find('looking',1,true)~=nil if a then J.start(rec,a.kind,a.args,{what=a.describe}) end end end",
        )
    };
}

const HAS: &str = "(function() for _,x in ipairs(T.list) do if e.get_item_count(x[1])<x[2] then return x[1]..' '..e.get_item_count(x[1])..' of '..x[2]..': '..tostring(T.why) end end return true end)()";
const NOT_SHORT: &str = "T.lack==nil or 'the bill said it lacks '..T.lack";

fn scenes() -> Vec<Scene> {
    let scene = |name, setup, (act, meanwhile): (&'static str, &'static str), want| Scene {
        name,
        on: true,
        setup,
        act,
        meanwhile,
        want,
    };
    vec![
        // (What a goal its owner asked for makes: the engineer's to build with only where the force's production is to be taken.)
        Scene {
            name: "what an asked goal makes stays in its chest with the force's production off",
            on: false,
            setup: concat!(
                "own(rec,chest(10.5,0.5,'inserter',5)) ",
                "storage.goals={[rec.id]={list={{id='g1',item='inserter',origin='PLAYER',status='PAUSED',surface=s.name,block={outputs={{chest={x=10.5,y=0.5}}}}}}}}"
            ),
            act: "T.have=J.have(rec,'build')('inserter')",
            meanwhile: "",
            want: &["T.have==0 or T.have"],
        },
        // (What a farm counts as there before it asks for it (`outside.have`: row `build`), the getting brings.)
        scene(
            "a part counted in a force chest past the view is brought",
            "f.recipes['inserter'].enabled=false fed(80.5,0.5,'inserter',10)",
            asks!("{{'inserter',2}}"),
            &["J.have(rec,'build')('inserter')>0 or 'not counted'", HAS],
        ),
        scene(
            "a part only in a farm's harvest chest is got for a list",
            concat!(
                "f.recipes['inserter'].enabled=false own(rec,chest(10.5,0.5,'inserter',5)) ",
                "storage.goals={[rec.id]={list={{id='g1',item='wood',status='ACTIVE',surface=s.name,farm={tower='agricultural-tower',inserter='inserter',chest='steel-chest',seed='tree-seed',harvested=0,site={chest={x=10.5,y=0.5},tower={x=40,y=40},inserter={x=40,y=38}}}}}}}"
            ),
            asks!("{{'inserter',1}}"),
            &[HAS],
        ),
        // (A harvest is there to be used, whoever asked for the farm: what a farm's goal names is no goods kept for its owner.)
        Scene {
            on: false,
            ..scene(
                "an asked farm's harvest is got with the force's production off",
                concat!(
                    "f.recipes['inserter'].enabled=false own(rec,chest(10.5,0.5,'inserter',5)) ",
                    "storage.goals={[rec.id]={list={{id='g1',item='inserter',origin='PLAYER',status='PAUSED',surface=s.name,farm={tower='agricultural-tower',inserter='inserter',chest='steel-chest',seed='tree-seed',harvested=0,site={chest={x=10.5,y=0.5},tower={x=40,y=40},inserter={x=40,y=38}}}}}}}"
                ),
                asks!("{{'inserter',1}}"),
                &[HAS],
            )
        },
        scene(
            "what an arm takes from its own machine into one that needs it stays there, by row `build` and for the getting",
            concat!(
                "f.recipes['automation-science-pack'].enabled=true f.recipes['iron-gear-wheel'].enabled=false ",
                "local a=own(rec,put('assembling-machine-1',10.5,0.5)) a.set_recipe('iron-gear-wheel') a.get_output_inventory().insert{name='iron-gear-wheel',count=20} ",
                "put('inserter',12.5,0.5,defines.direction.west) own(rec,put('assembling-machine-1',14.5,0.5)).set_recipe('automation-science-pack')"
            ),
            (
                "local bill={['iron-gear-wheel']=5} T.lack=J.bill_lacks(rec,bill) T.row=J.have(rec,'build')('iron-gear-wheel') T.order=J.have(rec,'build',{by=rec.owner})('iron-gear-wheel') T.get=J.get_items(rec,{{'iron-gear-wheel',5}},'x') or false",
                "",
            ),
            &[
                "T.row==0 or T.row",
                "T.order==0 or T.order",
                "T.get==false or T.get.describe",
                "T.lack~=nil or 'the bill says it is there'",
            ],
        ),
        scene(
            "what no arm takes on from its own machine is got by row `build`, with the force's production on",
            concat!(
                "f.recipes['iron-gear-wheel'].enabled=false ",
                "local a=own(rec,put('assembling-machine-1',10.5,0.5)) a.set_recipe('iron-gear-wheel') a.get_output_inventory().insert{name='iron-gear-wheel',count=20}"
            ),
            asks!("{{'iron-gear-wheel',5}}"),
            &[
                "J.have(rec,'build')('iron-gear-wheel')>0 or 'not counted'",
                HAS,
                NOT_SHORT,
            ],
        ),
        scene(
            "12 #20: the far chest left for a craft, the nearer circuits it counted on are taken",
            concat!(
                "for _,n in ipairs({'transport-belt','assembling-machine-1','inserter'}) do f.recipes[n].enabled=false end own(rec,chest(-55,-51,'electronic-circuit',5)) ",
                "local a=own(rec,put('assembling-machine-1',-49,-42)) a.set_recipe('electronic-circuit') a.get_output_inventory().insert{name='electronic-circuit',count=2} ",
                "own(rec,chest(-36,-33,'electronic-circuit',2)) own(rec,chest(-32,-24,'iron-plate',6)) own(rec,chest(-49,-15,'copper-plate',1)) own(rec,chest(-31,-6,'copper-plate',1))"
            ),
            asks!("{{'electronic-circuit',5}}"),
            &[HAS, NOT_SHORT],
        ),
        scene(
            "11 #8: gears in two own chests, the plates given make only some of the rest",
            concat!(
                "for _,n in ipairs({'transport-belt','assembling-machine-1','inserter'}) do f.recipes[n].enabled=true end ",
                "own(rec,chest(-54,-51,'iron-gear-wheel',5)) own(rec,chest(-36,-42,'iron-gear-wheel',10)) ",
                given!("chest(-6,-33,'iron-plate',10)"),
                "own(rec,chest(-16,-24,'electronic-circuit',2)) ",
                given!("chest(-21,-15,'electronic-circuit',5)"),
                "local a=own(rec,put('assembling-machine-1',-46,-6)) a.set_recipe('electronic-circuit') a.get_output_inventory().insert{name='electronic-circuit',count=2} ",
                "own(rec,chest(-43,3,'iron-plate',1)) own(rec,chest(-92,12,'copper-plate',7))"
            ),
            asks!("{{'iron-gear-wheel',20},{'electronic-circuit',5}}"),
            &[HAS],
        ),
        scene(
            "11 #12: one gear in its own chest, plates given for one more",
            concat!(
                "for _,n in ipairs({'transport-belt','assembling-machine-1','inserter'}) do f.recipes[n].enabled=false end own(rec,chest(-70,-51,'iron-gear-wheel',1)) ",
                given!("chest(-34,-42,'iron-plate',2)"),
                "fed(-38.5,-33.5,'iron-plate',4)"
            ),
            asks!("{{'iron-gear-wheel',2}}"),
            &[HAS],
        ),
        scene(
            "11 #19: circuits in the base, a belt here and there",
            concat!(
                "for _,n in ipairs({'transport-belt','assembling-machine-1','inserter'}) do f.recipes[n].enabled=true end ",
                "fed(-39.5,-51.5,'electronic-circuit',20) fed(-39.5,-42.5,'electronic-circuit',10) own(rec,made(-51,-33,'iron-plate',1)) e.insert{name='iron-plate',count=11} ",
                "fed(-157.5,-15.5,'copper-plate',1) own(rec,chest(-20,-6,'transport-belt',1)) fed(-54.5,3.5,'transport-belt',2) ",
                given!("chest(-15,12,'transport-belt',1)")
            ),
            asks!("{{'electronic-circuit',20},{'transport-belt',2}}"),
            // (The bill still says it lacks what the getter gets by walking: it counts no base chest past the view. For *last*.)
            &[HAS],
        ),
        scene(
            "12 #36: the circuits are in two chests of its own",
            concat!(
                "for _,n in ipairs({'transport-belt','assembling-machine-1','inserter'}) do f.recipes[n].enabled=true end ",
                "own(rec,chest(-88,-51,'electronic-circuit',15)) own(rec,chest(-32,-42,'electronic-circuit',15)) own(rec,made(-37,-33,'iron-plate',1)) own(rec,chest(-23,-24,'copper-plate',1))"
            ),
            asks!("{{'electronic-circuit',30}}"),
            &[HAS, NOT_SHORT],
        ),
        scene(
            "13 #25: inserters in the base, plates in its own chest and farther off",
            concat!(
                "for _,n in ipairs({'transport-belt','assembling-machine-1','inserter'}) do f.recipes[n].enabled=true end ",
                "fed(-32.5,-51.5,'inserter',15) own(rec,chest(-94,-42,'iron-plate',144)) fed(-125.5,-33.5,'iron-plate',144) fed(-136.5,-24.5,'copper-plate',27) fed(-157.5,-15.5,'copper-plate',45)"
            ),
            asks!("{{'inserter',30}}"),
            // (The bill still says it lacks what the getter gets by walking: it counts no base chest past the view. For *last*.)
            &[HAS],
        ),
        scene(
            "plates in its own chest, gears wanted",
            "own(rec,chest(-30,-20,'iron-plate',20))",
            asks!("{{'iron-gear-wheel',10}}"),
            &[HAS, NOT_SHORT],
        ),
        scene(
            "plates in its own chest far off, enough to be worth the walk",
            "own(rec,chest(-150,-20,'iron-plate',200))",
            asks!("{{'iron-gear-wheel',10}}"),
            &[HAS, NOT_SHORT],
        ),
        scene(
            "20 plates in its own chest too far off to be worth the walk, nothing else near: left, and named",
            "own(rec,chest(-150,-20,'iron-plate',20))",
            asks!("{{'iron-gear-wheel',10}}"),
            &[
                "e.get_item_count('iron-gear-wheel')==0",
                "T.why~=nil and T.why:find('Not taken: 20 iron-plate in the chest at (-149.5,-19.5)',1,true)~=nil or tostring(T.why)",
                "T.lack=='20 iron-plate' or tostring(T.lack)",
            ],
        ),
        scene(
            "a take by hand is in the pack and no longer in the kept look",
            "fed(10.5,0.5,'iron-plate',100)",
            (
                "local S=mod('base_supply') local m=s.find_entities_filtered{position={10.5,0.5},type='container'}[1] T.before=S.available(rec,'iron-plate','normal') T.moved=S.take_out(rec,m,'iron-plate',40,nil,'asked') T.after=S.available(rec,'iron-plate','normal')",
                "",
            ),
            &[
                "T.moved==40 or T.moved",
                "T.after==T.before-T.moved or T.before..' then '..T.after",
            ],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/getting", &scenes()).await
}
