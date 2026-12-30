//! Before drills are built for an order: what the base has or makes is fetched, waited for or asked about (`base_supply.before_drills`), for
//! ghosts as for an insert; a yes and a no of the owner's last; what the robots' network makes is left to it. With nothing standing: the drills.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

// (Three steam engines take 93 plates; ore and coal for the starter's drills by the spawn.)
macro_rules! ghosts {
    ($more:literal) => {
        concat!(
            "for dx=0,7 do for dy=0,7 do s.create_entity{name='iron-ore',position={-20.5+dx,-20.5+dy},amount=5000} s.create_entity{name='coal',position={-40.5+dx,-20.5+dy},amount=5000} end end ",
            "for i=0,2 do s.create_entity{name='entity-ghost',inner_name='steam-engine',position={6*i+0.5,-40.5},force=f} end ",
            "T.say=function(x) return (T.first or SAID):find(x,1,true)~=nil end ",
            $more
        )
    };
}
// (Furnaces of a player's at work, forty ore in each.)
macro_rules! works {
    () => {
        ghosts!("own(rec,chest(4.5,4.5,nil,nil,'iron-chest')) for i=0,7 do local m=put('stone-furnace',12+3*i,12) m.insert{name='coal',count=5} m.insert{name='iron-ore',count=40} end")
    };
}
macro_rules! order {
    () => {
        "tool('build_ghosts',{x=6,y=-40,radius=20}) T.first,T.drills=SAID,rec.starter~=nil "
    };
}
macro_rules! put {
    ($n:literal) => {
        concat!(
            "tool('insert',{item='iron-plate',count=",
            $n,
            ",x=4.5,y=4.5}) T.first,T.drills=SAID,rec.starter~=nil"
        )
    };
}

const ENGINES: &str = "s.count_entities_filtered{name='steam-engine'}==3";

fn scenes() -> Vec<Scene> {
    let scene = |name, on, setup, act, meanwhile, want| Scene {
        name,
        on,
        setup,
        act,
        meanwhile,
        want,
    };
    vec![
        scene(
            "ghosts, and a player's chest has the plates: asked, no drills",
            false,
            ghosts!("chest(97.5,40.5,'iron-plate',2000) chest(99.5,40.5,'iron-plate',2000)"),
            order!(),
            "",
            &[
                "T.drills==false",
                "T.say('3 steam-engine')",
                "T.say('93 more iron-plate')",
                "T.say('2000 iron-plate in the chest at')",
                "T.say('4000 with the others')",
                "T.say('(97.5,40.5)') or T.say('(99.5,40.5)')",
                "T.say('memory {')",
                "T.say('false}')",
                "at(97.5,40.5)==2000",
            ],
        ),
        scene(
            "the bare start: nobody has any, the drills",
            false,
            ghosts!(""),
            concat!(order!(), "J.stop(rec)"),
            "",
            &[
                "T.drills==true",
                "T.say('Not started yet: for 3 steam-engine you lack 93 more iron-plate (you hold 0)')",
                "not T.say('iron-ore')",
            ],
        ),
        scene(
            "what no hand makes here, in a player's chest: asked too (steel, with no iron ore near)",
            false,
            "f.recipes['medium-electric-pole'].enabled=true for i=0,2 do s.create_entity{name='entity-ghost',inner_name='medium-electric-pole',position={6*i+0.5,-40.5},force=f} end T.say=function(x) return (T.first or SAID):find(x,1,true)~=nil end chest(97.5,40.5,'steel-plate',2000)",
            order!(),
            "",
            &[
                "T.drills==false",
                "T.say('more steel-plate')",
                "T.say('2000 steel-plate in the chest at (97.5,40.5)')",
                "at(97.5,40.5,'steel-plate')==2000",
            ],
        ),
        scene(
            "in the trunk of its own car: said, and the call it names brings it",
            false,
            ghosts!("own(rec,put('car',20,5)).insert{name='iron-plate',count=400}"),
            order!(),
            "if not rec.job and not T.taken then T.taken=true tool('take',{x=20,y=5,item='iron-plate',count=93}) elseif not rec.job and not T.again then T.again=true tool('build_ghosts',{x=6,y=-40,radius=20}) end",
            &[
                "T.drills==false",
                "T.say('400 iron-plate in the car at (20,5): take it from there first')",
                "T.say('call take {\"x\":20,\"y\":5,\"item\":\"iron-plate\",\"count\":93}')",
                ENGINES,
            ],
        ),
        scene(
            "a handful in a player's chest is no reason to ask",
            false,
            ghosts!("chest(97.5,40.5,'iron-plate',20)"),
            concat!(order!(), "J.stop(rec)"),
            "",
            &["T.drills==true"],
        ),
        scene(
            "yes: the place is given for good, and no ping",
            false,
            ghosts!("chest(97.5,40.5,'iron-plate',2000)"),
            concat!(
                "local ok,r=pcall(mod('tools').run,0,'memory',{action='place',name='B chests',x=97.5,y=40.5}) T.given=ok and helpers.table_to_json(r) or '' ",
                order!()
            ),
            "",
            &[
                "T.drills==false",
                "T.first==''",
                "T.given:find('without asking',1,true)~=nil",
                ENGINES,
                "at(97.5,40.5)<=1907",
            ],
        ),
        scene(
            "no: not asked again, not taken, the drills",
            false,
            ghosts!("chest(97.5,40.5,'iron-plate',2000)"),
            concat!(
                "tool('memory',{action='place',name='B chests',x=97.5,y=40.5,take=false}) ",
                order!(),
                "J.stop(rec)"
            ),
            "",
            &["T.drills==true", "not T.say('97.5')", "at(97.5,40.5)==2000"],
        ),
        scene(
            "no, then yes",
            false,
            ghosts!("chest(97.5,40.5,'iron-plate',2000)"),
            concat!(
                "tool('memory',{action='place',name='B chests',x=97.5,y=40.5,take=false}) tool('memory',{action='place',name='plates',x=97.5,y=40.5}) ",
                order!()
            ),
            "",
            &["T.drills==false", ENGINES],
        ),
        scene(
            "an insert asks the same",
            false,
            ghosts!(
                "own(rec,chest(4.5,4.5,nil,nil,'iron-chest')) chest(97.5,40.5,'iron-plate',2000)"
            ),
            put!("60"),
            "",
            &[
                "T.drills==false",
                "T.say('2000 iron-plate')",
                "T.say('memory {')",
            ],
        ),
        scene(
            "a production chest farther off than an order goes, before drills",
            true,
            ghosts!("own(rec,chest(4.5,4.5,nil,nil,'iron-chest')) fed(110.5,0.5,'iron-plate',800)"),
            put!("60"),
            "",
            &["T.drills==false", "at(4.5,4.5)==60"],
        ),
        scene(
            "the base's furnaces make it in time: waited for, no three drills",
            true,
            works!(),
            put!("100"),
            "",
            &["T.drills==false", "at(4.5,4.5)==100"],
        ),
        scene(
            "ghosts, and the base's furnaces make it in time: waited for",
            true,
            works!(),
            order!(),
            "",
            &[
                "T.drills==false",
                ENGINES,
                "s.count_entities_filtered{name='stone-furnace'}==8",
            ],
        ),
        scene(
            "the same with production off: asked",
            false,
            works!(),
            put!("100"),
            "",
            &[
                "T.drills==false",
                "T.say('a minute')",
                "T.say('map setting')",
            ],
        ),
        scene(
            "no room for the drills: said with what is missing and where there is some",
            false,
            ghosts!(
                "for _,o in ipairs(s.find_entities_filtered{name='iron-ore'}) do if (math.floor(o.position.x)+math.floor(o.position.y))%2==0 then o.destroy() end end chest(97.5,40.5,'iron-plate',20) e.insert{name='burner-mining-drill',count=2} e.insert{name='stone-furnace',count=2} e.insert{name='coal',count=30} e.insert{name='wooden-chest',count=2}"
            ),
            concat!(order!(), "T.drilling=true "),
            "",
            &[
                "T.drills==true",
                "said:find('no free spot',1,true)~=nil",
                "said:find('93 more iron-plate',1,true)~=nil",
                "said:find('20 iron-plate in the chest at (97.5,40.5)',1,true)~=nil",
            ],
        ),
        scene(
            "told no drills: they are dropped, it says what is missing, and they aren't proposed again",
            false,
            ghosts!("chest(97.5,40.5,'iron-plate',20)"),
            concat!(
                order!(),
                "tool('build_ghosts',{x=6,y=-40,radius=20,no_drills=true}) T.told,T.word=SAID,rec.starter==nil J.stop(rec) ",
                "tool('build_ghosts',{x=8,y=-38,radius=25}) T.again=rec.starter==nil"
            ),
            "",
            &[
                "T.drills==true",
                "T.say('\"no_drills\":true')",
                "T.told==''",
                "T.word and T.again",
                "s.count_entities_filtered{name={'burner-mining-drill','stone-furnace'}}==0",
                "e.get_item_count('iron-ore')==0",
                "said:find('93 more iron-plate (you hold 0)',1,true)~=nil",
                "said:find('ask where to take it from',1,true)~=nil",
            ],
        ),
        scene(
            "an insert told no drills says what is missing; the word taken back, the drills",
            false,
            ghosts!("own(rec,chest(4.5,4.5,nil,nil,'iron-chest'))"),
            "tool('insert',{item='iron-plate',count=60,x=4.5,y=4.5,no_drills=true}) T.first,T.drills=SAID,rec.starter~=nil tool('insert',{item='iron-plate',count=60,x=4.5,y=4.5}) T.again=rec.starter==nil tool('insert',{item='iron-plate',count=60,x=4.5,y=4.5,no_drills=false}) T.back=rec.starter~=nil J.stop(rec)",
            "",
            &[
                "T.drills==false",
                "T.say('it lacks 60 more iron-plate (you hold 0)')",
                "not T.say('iron-ore')",
                "T.again and T.back",
            ],
        ),
        scene(
            "far from the base, whose furnaces make it: asked, no drills",
            true,
            works!(),
            "rec.auto={fails={},skip={},skipped={},home={x=0,y=0}} e.teleport({150,40}) tool('build_ghosts',{x=6,y=-40,radius=20})",
            "",
            &[
                "rec.starter==nil",
                "said:find('a minute',1,true)~=nil",
                "said:find('farther',1,true)~=nil",
            ],
        ),
        scene(
            "what the robots' network makes is theirs",
            false,
            ghosts!(
                "put('electric-energy-interface',16,-37) put('substation',9,-36) local p=put('roboport',14,-32) p.energy=p.electric_buffer_size p.insert{name='construction-robot',count=5} local m=put('assembling-machine-1',2.5,-31.5) m.set_recipe('steam-engine') m.insert{name='iron-plate',count=100} m.insert{name='iron-gear-wheel',count=80} m.insert{name='pipe',count=50} put('inserter',4.5,-31.5,defines.direction.west) put('passive-provider-chest',5.5,-31.5)"
            ),
            order!(),
            "",
            &[
                "T.drills==false",
                "T.first==''",
                "said:find('left_to_robots',1,true)~=nil or said:find('built_by_robots',1,true)~=nil",
            ],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/asked", &scenes()).await
}
