//! What is said of what it leaves alone: the true reason and the cure that works for it, one text everywhere (`base_supply.left_alone`); a pinged
//! machine is given for the order as a chest is; a fetch that brought too little says so.
use super::scenes::{Scene, run};
use crate::R;
use crate::server::Server;

// (A chest of its own to put things into, and `T.say(words)`: whether the first reply has them.)
macro_rules! beside {
    ($more:literal) => {
        concat!(
            $more,
            " own(rec,chest(4.5,4.5,nil,nil,'iron-chest')) T.say=function(x) return (T.first or SAID):find(x,1,true)~=nil end"
        )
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
    let put = "tool('insert',{item='iron-plate',count=8,x=4.5,y=4.5}) T.first=SAID";
    let hand = beside!("chest(12.5,8.5,'iron-plate',300)");
    // (With the setting on a hand-filled chest is a source: who is asked about here is one of another engineer's.)
    let theirs = beside!("own(Z,chest(12.5,8.5,'iron-plate',300))");
    let line = "for i=0,2 do own(Z,made(10+2*i,0,'iron-plate',30)) end";
    let group = "tool('take',{item='iron-plate',count=30,x=10,y=0,group=true}) T.first=SAID";
    let anothers: &'static [&'static str] = &[
        "T.first:find(\"another engineer's\",1,true)~=nil",
        "T.first:find('ping it',1,true)~=nil",
        "T.first:find('map setting',1,true)==nil",
        "at(10,0)==30",
    ];
    vec![
        scene(
            "a furnace of a player's, pinged for an insert",
            false,
            beside!("made(12,0,'iron-plate',60)"),
            "tool('insert',{item='iron-plate',count=8,x=4.5,y=4.5}) T.first=SAID ping(12,0) tool('insert',{item='iron-plate',count=8,x=4.5,y=4.5})",
            "",
            &[
                "T.say('not yours to take from yet')",
                "at(4.5,4.5)==8",
                "at(12,0)==52",
            ],
        ),
        scene(
            "the same for a craft",
            false,
            "made(12,0,'iron-plate',60)",
            "ping(12,0) tool('craft',{recipe='iron-chest',count=1})",
            "",
            &["e.get_item_count('iron-chest')==1", "at(12,0)==52"],
        ),
        scene(
            "a chest of a player's, pinged",
            false,
            "chest(12.5,0.5,'iron-plate',60)",
            "ping(12.5,0.5) tool('craft',{recipe='iron-chest',count=1})",
            "",
            &["e.get_item_count('iron-chest')==1", "at(12.5,0.5)==52"],
        ),
        // (Given for good, its own, or the base's with the setting on: pinged too, it still fills up there with the raw material.)
        scene(
            "a chest in a remembered place, pinged",
            false,
            "chest(12.5,0.5,'iron-plate',60) M.set_place(rec,'stock',{x=12.5,y=0.5},s.name,rec.owner,5)",
            "ping(12.5,0.5) tool('craft',{recipe='iron-chest',count=1})",
            "",
            &["e.get_item_count('iron-chest')==1", "at(12.5,0.5)==30"],
        ),
        scene(
            "a furnace of its own, pinged",
            false,
            "own(rec,made(12,0,'iron-plate',60))",
            "ping(12,0) tool('craft',{recipe='iron-chest',count=1})",
            "",
            &["e.get_item_count('iron-chest')==1", "at(12,0)==30"],
        ),
        scene(
            "a production chest, pinged",
            true,
            "fed(12.5,0.5,'iron-plate',60)",
            "ping(12.5,0.5) tool('craft',{recipe='iron-chest',count=1})",
            "",
            &["e.get_item_count('iron-chest')==1", "at(12.5,0.5)==30"],
        ),
        scene(
            "another engineer's furnace, pinged",
            true,
            "own(Z,made(12,0,'iron-plate',60))",
            "ping(12,0) tool('craft',{recipe='iron-chest',count=1})",
            "",
            &["e.get_item_count('iron-chest')==1"],
        ),
        scene(
            "a point beside a furnace gives nothing",
            false,
            "made(12,0,'iron-plate',60)",
            "ping(14.5,0) tool('craft',{recipe='iron-chest',count=1})",
            "",
            &["e.get_item_count('iron-chest')==0", "at(12,0)==60"],
        ),
        scene(
            "another engineer's chest, production on, an insert",
            true,
            theirs,
            put,
            "",
            &[
                "T.say('300 iron-plate in the chest at (12.5,8.5)')",
                "T.say('memory {')",
                "T.say('not yours to take from yet')",
                "not T.say('a stock')",
            ],
        ),
        scene(
            "the same, a craft",
            true,
            theirs,
            "tool('craft',{recipe='iron-chest',count=1}) T.first=SAID",
            "",
            &["T.say('another engineer')", "T.say('ping it')"],
        ),
        scene(
            "the same with it off: the setting wouldn't help",
            false,
            hand,
            put,
            "",
            &[
                "T.say('not yours to take from yet')",
                "not T.say('map settings')",
            ],
        ),
        // (An order goes far when nothing near has it and the walk is worth it, to the force's chests too.)
        scene(
            "a take that leaves a fed machine's chest empty names the machine",
            false,
            beside!(
                "local c=chest(6.5,4.5,'iron-plate',8) M.designate(rec,c,'build') put('burner-inserter',7.5,4.5,defines.direction.west).disabled_by_script=true put('assembling-machine-1',9.5,4.5).set_recipe('iron-gear-wheel')"
            ),
            put,
            "",
            &[
                "at(4.5,4.5)==8",
                "said:find('left the assembling-machine-1 at',1,true)~=nil",
            ],
        ),
        scene(
            "one that leaves some in it names nothing",
            false,
            beside!(
                "local c=chest(6.5,4.5,'iron-plate',2000) M.designate(rec,c,'build') put('burner-inserter',7.5,4.5,defines.direction.west).disabled_by_script=true put('assembling-machine-1',9.5,4.5).set_recipe('iron-gear-wheel')"
            ),
            put,
            "",
            &["at(4.5,4.5)==8", "not said:find('without',1,true)"],
        ),
        scene(
            "a chest that feeds a belt: nothing to name",
            false,
            beside!(
                "local c=chest(6.5,4.5,'iron-plate',8) M.designate(rec,c,'build') put('burner-inserter',7.5,4.5,defines.direction.west).disabled_by_script=true put('transport-belt',8.5,4.5)"
            ),
            put,
            "",
            &["at(4.5,4.5)==8", "not said:find('without',1,true)"],
        ),
        scene(
            "a chest that feeds nothing: nothing to name",
            false,
            beside!("local c=chest(6.5,4.5,'iron-plate',8) M.designate(rec,c,'build') "),
            put,
            "",
            &["at(4.5,4.5)==8", "not said:find('without',1,true)"],
        ),
        scene(
            "the kit chest isn't touched while another has enough",
            false,
            beside!(
                "M.designate(rec,chest(8.5,4.5,'iron-plate',8),'kit') M.designate(rec,chest(12.5,4.5,'iron-plate',8),'build') "
            ),
            put,
            "",
            &[
                "at(4.5,4.5)==8",
                "at(8.5,4.5)==8",
                "at(12.5,4.5)==0",
                "not said:find('kit chest',1,true)",
            ],
        ),
        scene(
            "the kit chest alone is taken from for its owner, and that is said",
            false,
            beside!("M.designate(rec,chest(8.5,4.5,'iron-plate',8),'kit') "),
            put,
            "",
            &[
                "at(4.5,4.5)==8",
                "at(8.5,4.5)==0",
                "said:find('8 iron-plate from the kit chest.',1,true)~=nil",
            ],
        ),
        scene(
            "a guest's order leaves the kit chest, and is told why",
            false,
            beside!(
                "M.designate(rec,chest(8.5,4.5,'iron-plate',8),'kit') rec.speaker={index=99,tick=game.tick} "
            ),
            put,
            "",
            &[
                "at(4.5,4.5)==0",
                "at(8.5,4.5)==8",
                "said:find('the kit chest is kept for arming',1,true)~=nil",
            ],
        ),
        scene(
            "a guest's list stays a guest's when the owner speaks on the way",
            false,
            beside!(
                "M.designate(rec,chest(8.5,4.5,'iron-plate',8),'kit') rec.speaker={index=99,tick=game.tick} "
            ),
            "local ok,r=pcall(J.start,rec,'steps',{steps={{action='walk_to',x=-30,y=0},{action='insert',item='iron-plate',count=8,x=4.5,y=4.5}}}) SAID=ok and '' or tostring(r) ",
            "if not T.done and e.position.x<-10 then T.done=true rec.speaker=nil end",
            &[
                "T.done",
                "at(4.5,4.5)==0",
                "at(8.5,4.5)==8",
                "said:find('the kit chest is kept for arming',1,true)~=nil",
            ],
        ),
        scene(
            "the owner's list stays the owner's when a guest speaks on the way",
            false,
            beside!("M.designate(rec,chest(8.5,4.5,'iron-plate',8),'kit') "),
            "local ok,r=pcall(J.start,rec,'steps',{steps={{action='walk_to',x=-30,y=0},{action='insert',item='iron-plate',count=8,x=4.5,y=4.5}}}) SAID=ok and '' or tostring(r) ",
            "if not T.done and e.position.x<-10 then T.done=true rec.speaker={index=99,tick=game.tick} end",
            &["T.done", "at(4.5,4.5)==8", "at(8.5,4.5)==0"],
        ),
        scene(
            "a guest's order waiting for drills stays a guest's",
            false,
            beside!(
                "M.designate(rec,chest(8.5,4.5,'iron-plate',8),'kit') rec.speaker={index=99,tick=game.tick} "
            ),
            "pcall(J.wait_for_drills,rec,'it lacks iron plates',{{ore='iron-ore',kind='pair',target=3,count=1,item='iron-plate',need=8}},{kind='insert',args={item='iron-plate',count=8,x=4.5,y=4.5}}) local st=rec.starter rec.speaker=nil rec.starter=nil mod('autopilot').start_order(rec,st) ",
            "",
            &[
                "at(4.5,4.5)==0",
                "at(8.5,4.5)==8",
                "said:find('the kit chest is kept for arming',1,true)~=nil",
            ],
        ),
        scene(
            "the same with it off: a production chest farther off stays",
            false,
            beside!("fed(110.5,0.5,'iron-plate',800)"),
            put,
            "",
            &["at(110.5,0.5)==800"],
        ),
        scene(
            "a production chest farther off is gone to for an insert",
            true,
            beside!("fed(110.5,0.5,'iron-plate',800)"),
            put,
            "",
            &["at(110.5,0.5)==700", "not T.say('a stock')"],
        ),
        scene(
            "another engineer's line, production off",
            false,
            line,
            group,
            "",
            anothers,
        ),
        scene(
            "another engineer's line, production on",
            true,
            line,
            group,
            "",
            anothers,
        ),
        scene(
            "a player's line, production off",
            false,
            "for i=0,2 do made(10+2*i,0,'iron-plate',30) end",
            group,
            "",
            &[
                "T.first:find('ping it, or turn on',1,true)~=nil",
                "at(10,0)==30",
            ],
        ),
        scene(
            "the setting goes off on the way",
            true,
            "fed(50.5,0.5,'iron-plate',300)",
            "tool('craft',{recipe='iron-chest',count=1})",
            "if e.position.x>15 then settings.global['ai-engineer-use-force-production']={value=false} end",
            &[
                "e.get_item_count('iron-chest')==0",
                "said:find('0 of the 8 iron-plate',1,true)~=nil",
                "said:find('off in the map settings',1,true)~=nil",
            ],
        ),
        scene(
            "plates of a better quality only",
            false,
            "own(rec,chest(6.5,8.5)).insert{name='iron-plate',count=50,quality=prototypes.quality.uncommon and 'uncommon' or 'normal'}",
            "J.start(rec,'take',{item='iron-plate',count=20,x=6.5,y=8.5})",
            "",
            &[
                "not prototypes.quality.uncommon or said:find('iron-plate x50 (uncommon)',1,true)~=nil",
            ],
        ),
        scene(
            "what a furnace never takes isn't fetched",
            false,
            "own(rec,made(12,0,'copper-plate',27)) own(rec,put('stone-furnace',5,5))",
            "tool('insert',{item='copper-plate',count=20,x=5,y=5}) T.first=SAID",
            "",
            &[
                "at(12,0,'copper-plate')==27",
                "e.get_item_count('copper-plate')==0",
                "said:find(\"won't accept copper-plate\",1,true)~=nil",
                "said:find('ammo',1,true)==nil",
            ],
        ),
        // (A list takes what all its places need in one trip; a build of its own gathered it beforehand and goes for no piece.)
        scene(
            "a list of places, one trip for all of them",
            false,
            "own(rec,chest(40.5,0.5,'transport-belt',20))",
            "tool('steps',{steps={{action='place',item='transport-belt',x=2.5,y=4.5},{action='place',item='transport-belt',x=3.5,y=4.5},{action='place',item='transport-belt',x=4.5,y=4.5}}})",
            "",
            &[
                "s.count_entities_filtered{name='transport-belt'}==3",
                "select(2,said:gsub('\"taken\":',''))==1 and said:find('\"taken\":3',1,true)~=nil",
                "at(40.5,0.5,'transport-belt')==17",
            ],
        ),
        scene(
            "keep-busy's own place goes for no piece",
            false,
            "own(rec,chest(12.5,0.5,'transport-belt',20))",
            "local ok,why=pcall(J.start,rec,'place',{item='transport-belt',x=2.5,y=4.5},'auto') T.ok=ok",
            "",
            &["T.ok==false", "at(12.5,0.5,'transport-belt')==20"],
        ),
        scene(
            "what it is crafting is waited for, and said",
            false,
            "own(rec,chest(4.5,4.5,nil,nil,'iron-chest')) e.insert{name='iron-plate',count=20}",
            "tool('craft',{recipe='iron-gear-wheel',count=10}) tool('insert',{item='iron-gear-wheel',count=10,x=4.5,y=4.5})",
            "local d=J.describe(rec) T.said=T.said or d and d.doing:find('iron-gear-wheel being crafted',1,true)~=nil",
            &["at(4.5,4.5,'iron-gear-wheel')==10", "T.said==true"],
        ),
        // (A drill's chest comes as the drill does: held, fetched, crafted.)
        scene(
            "a drill's chest is fetched",
            false,
            "for dx=0,1 do for dy=0,1 do s.create_entity{name='stone',position={4.5+dx,4.5+dy},amount=500} end end own(rec,chest(30.5,0.5,'iron-chest',3)) e.insert{name='burner-mining-drill',count=1}",
            "tool('place',{item='burner-mining-drill',x=5,y=5,output='chest'})",
            "",
            &[
                "s.count_entities_filtered{name='burner-mining-drill'}==1",
                "s.count_entities_filtered{name='iron-chest'}==1",
                "at(30.5,0.5,'iron-chest')==2",
            ],
        ),
        // (A lab takes ten gears, and its four belts two more.)
        scene(
            "a craft takes its made ingredients where they are, one count for all of it",
            false,
            "f.recipes['lab'].enabled=true own(rec,chest(12.5,0.5,'iron-gear-wheel',30)) e.insert{name='iron-plate',count=2} e.insert{name='electronic-circuit',count=10}",
            "tool('craft',{recipe='lab',count=1})",
            "",
            &[
                "e.get_item_count('lab')==1",
                "at(12.5,0.5,'iron-gear-wheel')==18",
                "e.get_item_count('iron-plate')==0",
            ],
        ),
        scene(
            "a craft asked for takes what a chest keeps for its machine",
            false,
            "own(rec,chest(12.5,0.5,'iron-gear-wheel',30)) put('inserter',13.5,0.5,defines.direction.west) local m=put('assembling-machine-1',15.5,0.5) m.set_recipe('burner-inserter') own(rec,chest(12.5,8.5,'iron-plate',50))",
            "tool('craft',{recipe='burner-inserter',count=2})",
            "",
            &[
                "e.get_item_count('burner-inserter')==2",
                "at(12.5,0.5,'iron-gear-wheel')==28",
                "at(12.5,8.5,'iron-plate')<=44",
            ],
        ),
        scene(
            "the same, the chest left empty: the machine is named",
            false,
            "own(rec,chest(12.5,0.5,'iron-gear-wheel',2)) put('inserter',13.5,0.5,defines.direction.west) local m=put('assembling-machine-1',15.5,0.5) m.set_recipe('burner-inserter') own(rec,chest(12.5,8.5,'iron-plate',50))",
            "tool('craft',{recipe='burner-inserter',count=2})",
            "",
            &[
                "e.get_item_count('burner-inserter')==2",
                "at(12.5,0.5,'iron-gear-wheel')==0",
                "helpers.table_to_json(storage.events):find('left the assembling-machine-1 at',1,true)~=nil",
                "at(12.5,8.5,'iron-plate')<=44",
            ],
        ),
        scene(
            "two parts out of one chest, kept for two machines: both are named",
            false,
            "local c=own(rec,chest(12.5,0.5,'iron-plate',3)) c.insert{name='copper-plate',count=5} put('inserter',13.5,0.5,defines.direction.west) put('assembling-machine-1',15.5,0.5).set_recipe('iron-gear-wheel') put('inserter',12.5,1.5,defines.direction.north) put('assembling-machine-1',12.5,3.5).set_recipe('copper-cable')",
            "tool('craft',{recipe='electronic-circuit',count=3})",
            "",
            &[
                "e.get_item_count('electronic-circuit')==3",
                "helpers.table_to_json(storage.events):find('left the assembling-machine-1 at (15.5,0.5) and the assembling-machine-1 at (12.5,3.5) without',1,true)~=nil",
            ],
        ),
        scene(
            "a craft takes what it needs out of the kit chest, no more, and says how many",
            true,
            "M.designate(rec,chest(12.5,8.5,'iron-plate',40),'kit')",
            "local ok,r=pcall(mod('tools').run,0,'craft',{recipe='iron-chest',count=2}) T.first=tostring(ok and r.note or r)",
            "",
            &[
                "e.get_item_count('iron-chest')==2",
                "at(12.5,8.5)==24",
                "T.first:find('16 iron-plate from the kit chest',1,true)~=nil",
            ],
        ),
        scene(
            "a guest's craft is told the kit chest is for arming",
            true,
            "M.designate(rec,chest(12.5,8.5,'iron-plate',40),'kit') rec.speaker={index=99,tick=game.tick}",
            "tool('craft',{recipe='iron-chest',count=2})",
            "",
            &[
                "at(12.5,8.5)==40",
                "said:find('the kit chest is kept for arming',1,true)~=nil",
            ],
        ),
        // (Its own machine is waited at for what it can bring; the rest is had as ever.)
        scene(
            "three ore in its furnace are no 24 plates: the rest is smelted",
            false,
            "local z=own(rec,put('stone-furnace',12,0)) z.insert{name='coal',count=5} z.insert{name='iron-ore',count=3} own(rec,chest(12.5,8.5,'iron-ore',100)) own(rec,chest(12.5,12.5,'coal',50)) e.insert{name='stone-furnace',count=1}",
            "tool('craft',{recipe='iron-chest',count=3})",
            "",
            &["e.get_item_count('iron-chest')==3"],
        ),
        scene(
            "a guest's craft waits at a machine and leaves the kit chest",
            false,
            "local z=own(rec,put('stone-furnace',12,0)) z.insert{name='coal',count=5} z.insert{name='iron-ore',count=3} M.designate(rec,chest(12.5,8.5,'iron-plate',40),'kit') rec.speaker={index=99,tick=game.tick}",
            "tool('craft',{recipe='iron-chest',count=2})",
            "",
            &["at(12.5,8.5)==40", "e.get_item_count('iron-chest')==0"],
        ),
        scene(
            "belts out of view are counted, the nearest named",
            false,
            "for _,x in ipairs({10,60,61,80}) do s.create_entity{name='transport-belt',position={x+0.5,0.5},force=f} end",
            "",
            "",
            &[
                "(function() local r=mod('tools').run(rec.id,'observe',{}) for _,k in ipairs((r.result or r).buildings_further_away or {}) do \
                if k.name=='transport-belt' then return k.count==3 and k.nearest.x==60.5 end end return false end)()",
            ],
        ),
        scene(
            "a machine between crafts is waited at while an arm has more to bring",
            false,
            "s.create_entity{name='electric-energy-interface',position={12,6},force=f} s.create_entity{name='medium-electric-pole',position={12.5,3.5},force=f} \
             local m=s.create_entity{name='assembling-machine-1',position={12.5,0.5},force=f} m.set_recipe('iron-gear-wheel') \
             local c=s.create_entity{name='iron-chest',position={15.5,0.5},force=f} c.insert{name='iron-plate',count=50} \
             local a=s.create_entity{name='inserter',position={14.5,0.5},direction=defines.direction.east,force=f} a.disabled_by_script=true",
            "",
            "",
            &[
                "(function() local m=s.find_entities_filtered{name='assembling-machine-1'}[1] local P=mod('job/jobs_machines') \
                local yes=P.keep_waiting(rec,{},m,'iron-gear-wheel',10) s.find_entities_filtered{name='iron-chest',position={15.5,0.5}}[1].clear_items_inside() \
                return yes==true and P.keep_waiting(rec,{},m,'iron-gear-wheel',10)==false end)()",
            ],
        ),
        // (A craft waiting in the queue keeps its plates: the same asked again fetches its own.)
        scene(
            "the same craft asked again while the first waits",
            false,
            "own(rec,chest(12.5,0.5,'iron-plate',16)) e.insert{name='stone',count=250} e.insert{name='iron-plate',count=16}",
            "tool('craft',{recipe='stone-furnace',count=50}) tool('craft',{recipe='iron-chest',count=2}) tool('craft',{recipe='iron-chest',count=2})",
            "",
            &[
                "e.get_item_count('iron-chest')==4",
                "at(12.5,0.5,'iron-plate')==0",
            ],
        ),
        // (Arming: the gear chests, then wherever an order would look; what is over goes to a gear chest, and no other becomes one.)
        scene(
            "arming out of a chest of its own, the spare into the gear chest",
            false,
            "own(rec,chest(12.5,0.5,'firearm-magazine',20)) M.designate(rec,chest(16.5,0.5,nil,nil,'iron-chest'),'kit') e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'} e.insert{name='shotgun-shell',count=10}",
            "tool('defense',{action='arm'})",
            "",
            &[
                "e.get_item_count('firearm-magazine')==20",
                "at(12.5,0.5,'firearm-magazine')==0",
                "at(16.5,0.5,'shotgun-shell')==10",
                "M.role_of(rec,thing(12.5,0.5))==nil",
            ],
        ),
        scene(
            "arming leaves what feeds a turret, and what it was told to put away",
            false,
            "own(rec,chest(12.5,0.5,'firearm-magazine',20)) put('inserter',13.5,0.5,defines.direction.west) put('gun-turret',15,1) local c=own(rec,chest(12.5,8.5,'firearm-magazine',30)) mod('put_away').mark(rec,c,'firearm-magazine') e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'}",
            "tool('defense',{action='arm'})",
            "",
            &[
                "at(12.5,0.5,'firearm-magazine')==20",
                "at(12.5,8.5,'firearm-magazine')==30",
                "e.get_item_count('firearm-magazine')==0",
            ],
        ),
        scene(
            "what goals reserve is read once for a look",
            true,
            "for x=-30,30,3 do for y=10,30,4 do made(x,y,'iron-plate',5) end end",
            "local n,was=0,B.reservations B.reservations=function(...) n=n+1 return was(...) end local w=mod('tools_common').waiting_output(rec,256) B.reservations=was T.n=n T.found=w['iron-plate'].count",
            "",
            &["T.found==630", "T.n<=2"],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/said", &scenes()).await
}
