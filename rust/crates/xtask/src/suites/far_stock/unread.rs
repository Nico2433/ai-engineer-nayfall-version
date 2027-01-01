//! "Not read yet" is never "none": the thing lies in a chest of the force's 20 tiles off, the views are emptied and the asker is called in
//! that same tick. Judged by jobs, steps and events, never by a sentence.
//! `CASE=unread`: these alone. Before it: the kit's pass rested, the turret got rounds
//! crafted from the plates in the pack, `clear` judged the fight by the pack and set off; `arm` waited already.
use super::super::util::wait_ticks;
use super::scenes::{CLEAN, PRE, Scene, ready, run};
use crate::server::Server;
use crate::{R, check};

fn scenes() -> Vec<Scene> {
    let scene = |name, setup, act, want| Scene {
        name,
        on: true,
        setup,
        act,
        meanwhile: "",
        want,
    };
    vec![
        scene(
            "arm (the control: it waits already)",
            "fed(20.5,0.5,'firearm-magazine',150) e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'}",
            "storage.base_supply=nil tool('defense',{action='arm'}) local j=rec.job T.look=j~=nil and j.kind=='door'",
            &["T.look", "e.get_item_count('firearm-magazine')>0"],
        ),
        // (The turret goes up in the act: a pass before it would load it.)
        scene(
            "an empty turret: nothing is made or told of before the base is read",
            "fed(20.5,0.5,'firearm-magazine',150) e.insert{name='iron-plate',count=100}",
            "while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000} end rec.crafts=nil storage.base_supply=nil rec.own_view=nil T.turret=own(rec,put('gun-turret',6,-6)) mod('jobs').upkeep_turn(rec,mod('defense').try_upkeep) T.crafts=e.crafting_queue_size",
            &[
                "T.crafts==0",
                "T.turret.get_item_count('firearm-magazine')>0",
            ],
        ),
        // (The nest stands past the chests: the fight is judged by what they hold, so not before they are read.)
        scene(
            "a clear looks before it judges the fight",
            "fed(20.5,0.5,'gun-turret',20) fed(20.5,8.5,'firearm-magazine',200) s.create_entity{name='biter-spawner',position={90,0},force='enemy'}",
            "storage.base_supply=nil rec.own_view=nil tool('clear',{x=90,y=0}) local j=rec.job T.look=j~=nil and j.kind=='door'",
            &["T.look"],
        ),
        // (Plates for better rounds in the pack: it would make them, the finished ones lying unread 20 tiles off.)
        scene(
            "better rounds: none are made while a chest may hold them",
            "fed(20.5,0.5,'piercing-rounds-magazine',100) e.insert{name='firearm-magazine',count=40} e.insert{name='copper-plate',count=100} e.insert{name='steel-plate',count=40}",
            "while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000} end rec.crafts=nil storage.base_supply=nil rec.own_view=nil local t=own(rec,put('gun-turret',6,-6)) t.insert{name='firearm-magazine',count=20} rec.defense={kit_on=false} f.recipes['piercing-rounds-magazine'].enabled=true mod('ammo_upgrade').upgrade(rec,e,{t}) rec.defense.next_better=nil mod('ammo_upgrade').upgrade(rec,e,{t}) T.crafts=e.crafting_queue_size",
            &["T.crafts==0"],
        ),
        scene(
            "planning: what a chest holds is there before the base is read",
            // (Its own errands held: plates it fetched while this counts would be in the pack and, for a moment, in the old look too.)
            "fed(20.5,0.5,'iron-plate',300) fed(-20.5,0.5,'transport-belt',50) rec.defense.next_better=game.tick+36000 mod('stopped').hold(rec,'player')",
            "storage.base_supply=nil rec.own_view=nil T.n=mod('goals').outside.have(rec,'iron-plate')",
            &[
                "T.n>0",
                "T.n==mod('goals').outside.have(rec,'iron-plate') or 'was '..T.n..', now '..mod('goals').outside.have(rec,'iron-plate')..', base read '..tostring(B.ready(rec))..', in the pack '..e.get_item_count('iron-plate')..', in the other pack '..Z.entity.get_item_count('iron-plate')..', in the chest '..s.find_entities_filtered{type='container',position={20.5,0.5},radius=1}[1].get_item_count('iron-plate')",
            ],
        ),
        // (Why unread.txt lets `before_drills` drop "still looking": its row asks far places, read from the chests themselves.)
        scene(
            "drills that found no room while the base is unread: the far plates are taken all the same",
            "chest(20.5,0.5) fed(-139.5,-24.5,'iron-plate',300)",
            "T.drilling=true rec.starter={ores={{ore='iron-ore',kind='pair',target=1,count=10,item='iron-plate',need=10}},order={kind='insert',args={item='iron-plate',count=10,x=20.5,y=0.5}},since=game.tick} local A=mod('autopilot') storage.base_supply=nil rec.own_view=nil A.starter(rec,A.survey(rec))",
            &["at(20.5,0.5)==10 or tostring(said)"],
        ),
        Scene {
            name: "a guest's clear stays a guest's when the owner speaks during the look",
            on: true,
            setup: "fed(20.5,0.5,'gun-turret',20) fed(20.5,8.5,'firearm-magazine',200) s.create_entity{name='biter-spawner',position={90,0},force='enemy'}",
            act: "local C=mod('clear') T.was=C.tool C.tool=function(r,a) T.as=tostring(mod('util').asker(r).index) return T.was(r,a) end rec.speaker={index=99,tick=game.tick} T.want=tostring(mod('util').asker(rec).index) storage.base_supply=nil rec.own_view=nil tool('clear',{x=90,y=0}) rec.speaker=nil",
            meanwhile: "C=mod('clear') if T.as and T.was then C.tool=T.was T.was=nil end",
            want: &["T.want~='nil' and T.as==T.want"],
        },
        Scene {
            name: "the owner's clear stays the owner's when a guest speaks during the look",
            on: true,
            setup: "fed(20.5,0.5,'gun-turret',20) fed(20.5,8.5,'firearm-magazine',200) s.create_entity{name='biter-spawner',position={90,0},force='enemy'}",
            act: "local C=mod('clear') T.was=C.tool C.tool=function(r,a) T.as=tostring(mod('util').asker(r).index) return T.was(r,a) end rec.speaker=nil storage.base_supply=nil rec.own_view=nil tool('clear',{x=90,y=0}) rec.speaker={index=99,tick=game.tick}",
            meanwhile: "C=mod('clear') if T.as and T.was then C.tool=T.was T.was=nil end",
            want: &["T.as=='nil'"],
        },
        Scene {
            name: "a new order while it looks takes its place: nothing goes up",
            on: true,
            setup: "f.recipes['gun-turret'].enabled=f.technologies['gun-turret'].researched fed(40.5,0.5,'gun-turret',200) fed(40.5,4.5,'firearm-magazine',800)",
            act: "storage.base_supply=nil tool('fortify',{x=15,y=0,walls=false}) J.start(rec,'steps',{steps={{action='walk_to',x=-20,y=0}}})",
            meanwhile: "",
            want: &[
                "s.count_entities_filtered{type='ammo-turret'}==0",
                "e.position.x<-10",
                "rec.job==nil",
            ],
        },
        Scene {
            name: "a 0.2.80 save caught in arm's look goes on through the door",
            on: true,
            setup: "fed(40.5,0.5,'firearm-magazine',150) e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'}",
            act: "storage.base_supply=nil rec.own_view=nil J.start(rec,'steps',{steps={{action='walk_to',x=0,y=0}}}) local j=rec.job j.steps={{action='look'},{action='equip',tag='arm',args={},plan=true}} j.index=1 j.defense='arm' j.tolerant=true local L=mod('look') L.migrate() L.migrate() T.kind=rec.job.kind",
            meanwhile: "",
            want: &[
                "T.kind=='door'",
                "e.get_item_count('firearm-magazine')>=100",
            ],
        },
        Scene {
            name: "a 0.2.80 save caught in fortify's look goes on through the door",
            on: true,
            setup: "f.recipes['gun-turret'].enabled=f.technologies['gun-turret'].researched fed(40.5,0.5,'gun-turret',200) fed(40.5,4.5,'firearm-magazine',800)",
            act: "storage.base_supply=nil rec.own_view=nil J.start(rec,'steps',{steps={{action='walk_to',x=0,y=0}}}) local j=rec.job j.steps={{action='look'}} j.index=1 j.defense='look' j.looks_for={x=15,y=0,walls=false,looked=true} local L=mod('look') L.migrate() T.kind=rec.job.kind",
            meanwhile: "",
            want: &[
                "T.kind=='door'",
                "s.count_entities_filtered{type='ammo-turret',position={15,0},radius=16}>=2",
            ],
        },
        // (Every asker of the engineer's own count gets it: a goal's bill, the ghosts, the replacing of a machine.)
        scene(
            "what lies in a chest is to hand before the base is read, as many as after",
            "fed(20.5,0.5,'assembling-machine-1',30)",
            "storage.base_supply=nil rec.own_view=nil T.n=mod('autopilot_acquire').to_hand(rec)('assembling-machine-1')",
            &[
                "T.n>0",
                "T.n==mod('autopilot_acquire').to_hand(rec)('assembling-machine-1')",
            ],
        ),
        // (With no reading of the index yet a goal's plan looked into every chest anew for each thing it asked for: a quarter of a second.)
        // (Farther than the look goes (64): by_index doesn't reach it, so only the read says it.)
        scene(
            "observe: a ghost's part in a far chest isn't called missing before the base is read",
            "fed(100.5,4.5,'transport-belt',50) s.create_entity{name='entity-ghost',inner_name='transport-belt',position={3.5,3.5},force=f}",
            "storage.base_supply=nil rec.own_view=nil T.g=mod('tools').run(0,'observe',{radius=8}).ghosts",
            &[
                "T.g.still_looking==true or T.g.missing_items==nil or helpers.table_to_json(T.g)",
                "mod('tools').run(0,'observe',{radius=8}).ghosts.missing_items==nil",
            ],
        ),
        scene(
            "a blueprint's bill: a part in a far chest isn't called short before the base is read",
            "fed(100.5,4.5,'transport-belt',50)",
            "storage.base_supply=nil rec.own_view=nil T.short,T.cannot,T.looking=mod('blueprint_place').bill(rec,{{name='transport-belt',count=1}})",
            &[
                "T.looking==true or T.short==nil or 'short, and no word that it is still looking'",
                "mod('blueprint_place').bill(rec,{{name='transport-belt',count=1}})==nil",
            ],
        ),
        scene(
            "planning looks into each chest once a tick, however often it is asked",
            "for i=0,9 do fed(-20.5+i*4,20.5,'iron-plate',50) end",
            "storage.base_supply=nil storage.find_index=nil local was,n=B.may_take,0 B.may_take=function(...) n=n+1 return was(...) end for _=1,10 do T.got=S.by_index(rec,'iron-plate') S.by_index(rec,'copper-plate') end B.may_take=was T.asked=n",
            &["T.got>0", "T.asked<=10"],
        ),
        scene(
            "a refused order gives back the one it looked over",
            "",
            "J.start(rec,'steps',{steps={{action='walk_to',x=-60,y=0}}}) storage.base_supply=nil tool('clear',{x=90,y=0}) T.look=rec.job.kind=='door'",
            &["T.look", "e.position.x<-55"],
        ),
        scene(
            "Stop while it looks: nothing goes up",
            "f.recipes['gun-turret'].enabled=f.technologies['gun-turret'].researched fed(40.5,0.5,'gun-turret',200) fed(40.5,4.5,'firearm-magazine',800)",
            "storage.base_supply=nil tool('fortify',{x=15,y=0,walls=false}) T.look=rec.job and rec.job.kind=='door' tool('stop',{})",
            &[
                "T.look",
                "s.count_entities_filtered{type='ammo-turret'}==0",
                "rec.job==nil",
            ],
        ),
        // (A task's order under the door, or behind it, that a newer one takes the place of: given back, not left "running".)
        scene(
            "an order queued behind an arming look takes the place of the one under it",
            "",
            "T.cut=nil local was=J.on_task_interrupted J.on_task_interrupted=function(r,j,x) if j.task==901 then T.cut=true end return was(r,j,x) end J.start(rec,'steps',{steps={{action='walk_to',x=-60,y=0}}}) rec.job.task=901 storage.base_supply=nil tool('defense',{action='arm'}) T.begun=rec.job.kind=='door' and rec.job.begun~=nil J.start_after(rec,'steps',{steps={{action='walk_to',x=60,y=0}}})",
            &["T.begun", "T.cut", "e.position.x>40"],
        ),
        // (The same with the other two ends a look has: the arming starts a job of its own, or fails.)
        scene(
            "an order queued behind an arming look goes on after the arming's own job",
            "fed(20.5,0.5,'firearm-magazine',150) e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'}",
            "storage.base_supply=nil tool('defense',{action='arm'}) T.look=rec.job.kind=='door' J.start_after(rec,'steps',{steps={{action='walk_to',x=60,y=0}}})",
            &[
                "T.look",
                "e.get_item_count('firearm-magazine')>0",
                "e.position.x>40",
            ],
        ),
        scene(
            "an order queued behind an arming look goes on when the arming fails",
            "",
            "storage.base_supply=nil tool('defense',{action='arm'}) T.look=rec.job.kind=='door' J.start_after(rec,'steps',{steps={{action='walk_to',x=60,y=0}}}) local D=mod('defense') local was=D.arm_up D.arm_up=function() D.arm_up=was T.failed=true mod('util').fail('no') end",
            &["T.look", "T.failed", "e.position.x>40"],
        ),
        scene(
            "a second order at the door gives back what waited behind the first",
            "",
            "T.cut=nil local was=J.on_task_interrupted J.on_task_interrupted=function(r,j,x) if j.task==902 then T.cut=true end return was(r,j,x) end storage.base_supply=nil tool('defense',{action='arm'}) J.start_after(rec,'steps',{steps={{action='walk_to',x=60,y=0}}}) rec.job.then_job.task=902 tool('clear',{x=90,y=0})",
            &["T.cut"],
        ),
        // (An engineer on the move never has the base read: the pass waits as long as any look, then says what is missing.)
        scene(
            "a dry turret is told of once the look has had its time, read or not",
            "",
            "T.turret=own(rec,put('gun-turret',6,-6)) rec.defense={kit_on=false} storage.base_supply=nil rec.own_view=nil B.ready(rec) for _,v in pairs(storage.base_supply.views) do v.began=v.began-B.LOOK_TICKS-1 end mod('jobs').upkeep_turn(rec,mod('defense').try_upkeep) T.told=rec.defense.short~=nil",
            &["T.told"],
        ),
        scene(
            "a shell its chests may hold isn't called missing before they are read",
            "fed(20.5,0.5,'explosive-cannon-shell',50) put('tank',4,4).get_inventory(defines.inventory.car_trunk).insert{name='cannon-shell',count=600}",
            "storage.base_supply=nil rec.own_view=nil T.r=mod('defense').arm_up(rec,{held_only=true})",
            &["T.r.area_ammo==nil"],
        ),
    ]
}

/// A count asked too early is a line in the log, whichever way the call came in: the game goes on, and the chat hears nothing.
async fn refused(server: &Server) -> R<()> {
    let got = server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=true}} storage.base_supply=nil storage.told_broke=nil \
             local S,J=mod('supply'),mod('jobs') local function ask() S.count(rec,{{row='gear',exclude={{}}}}) end \
             mod('guard').call('a pass of the test', ask) mod('util').guarded('a turn of the test', rec.id, ask) \
             J.kinds.early={{start=function() return {{describe='counting early'}} end,tick=ask}} J.start(rec,'early',{{}}) rcon.print('on')"
        ))
        .await?;
    wait_ticks(server, 30).await?;
    let after = server
        .lua(&format!(
            "{PRE} mod('jobs').kinds.early=nil rcon.print(tostring(rec.job==nil)..' '..tostring(storage.told_broke==nil or next(storage.told_broke)==nil))"
        ))
        .await?;
    let log = server.log();
    check!(
        "far-stock/unread",
        got.trim() == "on"
            && after.trim() == "true true"
            && log.contains("a pass of the test: not_read")
            && log.contains("a turn of the test of engineer #0: not_read")
            && !log.contains("of the test raised an unexpected error"),
        "a count before the base is read stops nothing and is in the log: {got} {after}"
    );
    // (A tool: whoever asked is told the sentence.)
    let tool = server
        .lua(&format!(
            "{PRE} storage.base_supply=nil local t=mod('tools_common').tools local was=t.stop t.stop=function(r) S.count(r,{{row='gear',exclude={{}}}}) end local ok,why=pcall(mod('tools').run,0,'stop',{{}}) t.stop=was rcon.print(tostring(ok)..' '..tostring(type(why)=='table' and why.message or why))"
        ))
        .await?;
    check!(
        "far-stock/unread",
        tool.starts_with("false") && tool.contains("still looking"),
        "a tool that counts too early says so: {tool}"
    );
    // (No guard at all: the game must print it and go on.)
    let bare = server
        .lua(&format!(
            "{PRE} storage.base_supply=nil mod('supply').count(rec,{{row='gear',exclude={{}}}})"
        ))
        .await;
    wait_ticks(server, 10).await?;
    check!(
        "far-stock/unread",
        matches!(&bare, Err(e) if e.to_string().contains("still looking")),
        "an unguarded refusal is printed, not an abort: {:?}",
        bare.map_err(|e| e.to_string())
    );
    Ok(())
}

/// The kit's restock: a pass over an unread base rests nothing, and takes what is there once it is read.
async fn restock(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=true}} fed(20.5,0.5,'iron-plate',2000) rcon.print(1)"
        ))
        .await?;
    ready(server).await?;
    server
        .lua(&format!(
            "{PRE} f.recipes['gun-turret'].enabled=true storage.base_supply=nil rec.own_view=nil rec.defense={{kit_on=true}} rcon.print(1)"
        ))
        .await?;
    let ask = format!(
        "{PRE} rcon.print(e.get_item_count('iron-plate')>0 and 'restocks' or rec.defense.kit_idle and 'rests' or 'none')"
    );
    let mut got = String::new();
    for _ in 0..120 {
        wait_ticks(server, 10).await?;
        got = server.lua(&ask).await?.trim().to_string();
        if got != "none" {
            break;
        }
    }
    println!("unread: the kit {got}");
    // (By what lands in the pack: under load a whole restock runs between two polls.)
    // (Left on, it restocks out of the next cases' chests.)
    server.lua(&format!("{PRE}{CLEAN} rcon.print(1)")).await?;
    check!(
        "far-stock/unread",
        got == "restocks",
        "a base not read yet is no reason to rest the kit: it {got}"
    );
    Ok(())
}

/// What can't be loaded at all is still told of: nothing before the base is read, then by a later pass.
async fn told(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=true}} storage.base_supply=nil rec.own_view=nil own(rec,put('gun-turret',6,-6)) rec.defense={{kit_on=false}} rcon.print(1)"
        ))
        .await?;
    let ask = format!("{PRE} rcon.print(tostring(rec.defense.short~=nil))");
    let mut got = String::new();
    for _ in 0..120 {
        wait_ticks(server, 10).await?;
        got = server.lua(&ask).await?.trim().to_string();
        if got == "true" {
            break;
        }
    }
    server.lua(&format!("{PRE}{CLEAN} rcon.print(1)")).await?;
    check!(
        "far-stock/unread",
        got == "true",
        "an empty turret nothing can load is told of once the base is read: {got}"
    );
    Ok(())
}

/// A new goal asked while the index isn't read says it doesn't know who makes the item, and still starts at once.
async fn makers(server: &Server) -> R<()> {
    let got = server
        .lua(&format!(
            "{PRE}{CLEAN} local I=mod('index') local was=I.NOW I.NOW=0 storage.find_index=nil local ok,r=pcall(mod('tools').run,0,'goal',{{item='iron-gear-wheel'}}) I.NOW=was rcon.print(tostring(ok and type(r)=='table' and r.base_already_makes~=nil)..' '..serpent.line(r):sub(1,600))"
        ))
        .await?;
    server.lua(&format!("{PRE}{CLEAN} rcon.print(1)")).await?;
    check!(
        "far-stock/unread",
        got.starts_with("true"),
        "who makes it already is not left out while unread: {got}"
    );
    Ok(())
}

/// It dies while it looks: the call that waited is not run when it is back.
async fn dies(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=true}} f.recipes['gun-turret'].enabled=f.technologies['gun-turret'].researched fed(40.5,0.5,'gun-turret',200) fed(40.5,4.5,'firearm-magazine',800) storage.base_supply=nil mod('tools').run(0,'fortify',{{x=15,y=0,walls=false}}) assert(rec.job and rec.job.kind=='door','no door') e.die() rcon.print(1)"
        ))
        .await?;
    wait_ticks(server, 60).await?;
    // (No player is connected here: a stand-in for its owner brings it back.)
    let back = server
        .lua(
            "__ai-engineer-nayfall__ local s,f=game.surfaces[1],game.forces.player mod('engineer_body').respawn({force=f,color={1,1,1},surface=s},storage.engineers[0]) rcon.print(tostring(storage.engineers[0].entity~=nil and storage.engineers[0].entity.valid))"
        )
        .await;
    println!("unread: back {back:?}");
    wait_ticks(server, 900).await?;
    let got = server
        .lua(&format!(
            "{PRE} rcon.print(s.count_entities_filtered{{type='ammo-turret'}}..' '..tostring(rec.job and rec.job.kind))"
        ))
        .await?;
    check!(
        "far-stock/unread",
        got.starts_with("0 ") && !got.contains("door"),
        "after a death the call that waited is dropped: {got}"
    );
    server.lua(&format!("{PRE}{CLEAN} rcon.print(1)")).await?;
    Ok(())
}

/// The look, walking: back and forth 9 tiles while it is made, it still ends. (Fewer cells a tick: it takes longer than a step.)
async fn walking(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=true}} fed(20.5,0.5,'iron-plate',100) B.ready(rec) rcon.print(1)"
        ))
        .await?;
    // (What both ends see is read first.)
    ready(server).await?;
    server
        .lua(&format!(
            "{PRE} e.teleport({{9,0}}) B.ready(rec) rcon.print(1)"
        ))
        .await?;
    ready(server).await?;
    // (All in one call, the builder turned by hand, 20 turns a step: the game's own ticks between two calls are anybody's guess.)
    let got = server
        .lua(&format!(
            "{PRE} local d=storage.base_supply d.views={{}} local was,ended=B.VIEW_CELLS,false B.VIEW_CELLS=8 \
             for i=0,29 do e.teleport({{(i%2)*9,0}}) B.ready(rec) if d.views[e.unit_number].cur then ended=true break end for _=1,20 do B.build_views(d) end end \
             B.VIEW_CELLS=was rcon.print(tostring(ended))"
        ))
        .await?;
    let ended = got.trim() == "true";
    check!(
        "far-stock/unread",
        ended,
        "a look made while it walks to and fro is finished"
    );
    Ok(())
}

pub(super) async fn cases(server: &Server) -> R<()> {
    wait_ticks(server, 1).await?;
    // (Both are played whatever the first says.)
    let walked = walking(server).await.and(refused(server).await);
    let walked = walked.and(told(server).await);
    let walked = walked.and(makers(server).await).and(dies(server).await);
    let kit = restock(server).await;
    let scenes = run(server, "far-stock/unread", &scenes()).await;
    walked.and(kit).and(scenes)
}
