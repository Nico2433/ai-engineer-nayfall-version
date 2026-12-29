//! "Not read yet" is never "none": the thing lies in a chest of the force's 20 tiles off, the views are emptied and the asker is called in
//! that same tick. Judged by jobs, steps and events, never by a sentence.
//! Red until the look has a door (`CASE=unread`; not in the whole suite till then). Before it: the kit's pass rested, the turret got rounds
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
            "while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000} end rec.crafts=nil storage.base_supply=nil rec.own_view=nil T.turret=own(rec,put('gun-turret',6,-6)) mod('defense').upkeep_turn(rec) T.crafts=e.crafting_queue_size",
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
            "fed(20.5,0.5,'iron-plate',300) fed(-20.5,0.5,'transport-belt',50)",
            "storage.base_supply=nil rec.own_view=nil T.n=mod('goals').outside.have(rec,'iron-plate')",
            &["T.n==300"],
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
    let walked = walked.and(makers(server).await);
    let kit = restock(server).await;
    let scenes = run(server, "far-stock/unread", &scenes()).await;
    walked.and(kit).and(scenes)
}
