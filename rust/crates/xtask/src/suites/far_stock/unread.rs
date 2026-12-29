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
            "storage.base_supply=nil tool('defense',{action='arm'}) local j=rec.job T.look=j~=nil and j.steps~=nil and j.steps[1].action=='look'",
            &["T.look", "e.get_item_count('firearm-magazine')>0"],
        ),
        // (The turret goes up in the act: a pass before it would load it.)
        scene(
            "an empty turret: nothing is made or told of before the base is read",
            "fed(20.5,0.5,'firearm-magazine',150) e.insert{name='iron-plate',count=100}",
            "storage.base_supply=nil rec.own_view=nil T.turret=own(rec,put('gun-turret',6,-6)) mod('defense').upkeep_turn(rec) T.crafts=e.crafting_queue_size",
            &[
                "T.crafts==0",
                "T.turret.get_item_count('firearm-magazine')>0",
            ],
        ),
        // (The nest stands past the chests: the fight is judged by what they hold, so not before they are read.)
        scene(
            "a clear looks before it judges the fight",
            "fed(20.5,0.5,'gun-turret',20) fed(20.5,8.5,'firearm-magazine',200) s.create_entity{name='biter-spawner',position={90,0},force='enemy'}",
            "storage.base_supply=nil rec.own_view=nil tool('clear',{x=90,y=0}) local j=rec.job T.look=j~=nil and (j.kind=='look' or j.steps~=nil and j.steps[1].action=='look')",
            &["T.look"],
        ),
    ]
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
        "{PRE} local j=rec.job rcon.print(j and j.defense=='kit' and 'restocks' or rec.defense.kit_idle and 'rests' or 'none')"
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
    // (Left on, it restocks out of the next cases' chests.)
    server.lua(&format!("{PRE}{CLEAN} rcon.print(1)")).await?;
    check!(
        "far-stock/unread",
        got == "restocks",
        "a base not read yet is no reason to rest the kit: it {got}"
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
    let walked = walking(server).await;
    let kit = restock(server).await;
    let scenes = run(server, "far-stock/unread", &scenes()).await;
    walked.and(kit).and(scenes)
}
