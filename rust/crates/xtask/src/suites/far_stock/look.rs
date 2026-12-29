//! The look over the base round an engineer ends however dense the base is, costs nothing for belts that can't be a source, and isn't gone on
//! with for an engineer nobody asks for; what lies far off counts for what a trip brings; `fortify` waits for it before it calls anything missing.
use super::super::util::wait_ticks;
use super::scenes::{CLEAN, PRE, Scene, ready, run};
use crate::server::Server;
use crate::{R, check};
use serde_json::Value;

/// 1,600 belts round the first engineer, no chest near them.
const BELTS: &str = "for x=-40,39 do for y=-30,-11 do put('transport-belt',x+0.5,y+0.5) end end ";
/// A chest every eight tiles among them: every belt has to be read.
const CHESTS: &str = "for x=-40,39,8 do chest(x+0.5,-20.5) end ";

/// Ticks until the first engineer's look is done, asked every ten (`also`: Lua run each time), or `limit`.
async fn ticks(server: &Server, setup: &str, also: &str, limit: i64) -> R<i64> {
    server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=true}} {setup} T={{began=game.tick}} B.ready(rec) rcon.print(1)"
        ))
        .await?;
    loop {
        wait_ticks(server, 10).await?;
        let now: Value = server
            .lua_json(&format!(
                "{PRE}{also} rcon.print(helpers.table_to_json({{done=B.ready(rec),ticks=(B.around(rec) and B.around(rec).built or game.tick)-T.began}}))"
            ))
            .await?;
        let ticks = now["ticks"].as_i64().unwrap_or(limit);
        if now["done"] == true || ticks >= limit {
            return Ok(ticks);
        }
    }
}

async fn views(server: &Server) -> R<()> {
    // (At the game's own pace: a look is asked for more often than its cells age.)
    server.lua("game.speed=1 rcon.print(1)").await?;
    let plain = ticks(server, "", "", 1500).await?;
    let belts = ticks(server, BELTS, "", 1500).await?;
    println!("look: {plain} ticks on empty ground, {belts} with 1,600 belts and no chest");
    check!(
        "far-stock/look",
        belts < plain + 60,
        "belts no chest is near aren't read one by one ({belts} ticks against {plain})"
    );

    // (Its cells age faster than they can all be read: what the owner's base did to the real 600 ticks.)
    let aged = format!("{BELTS}{CHESTS} T_AGE=B.MAX_AGE B.MAX_AGE=100 ");
    let dense = ticks(server, &aged, "", 1500).await?;
    println!("look: {dense} ticks where every belt is read and a cell is old after 100");
    check!(
        "far-stock/look",
        dense > 100 && dense < 1000,
        "a look that takes longer than a cell stays fresh ends all the same ({dense} ticks)"
    );

    // (Zed's look is begun and never asked for again.)
    let left = format!(
        "{BELTS}{CHESTS} B.MAX_AGE=100 T_UNITS=B.UNITS_PER_TICK B.UNITS_PER_TICK=3 Z.entity.teleport({{150,0}}) B.ready(Z) "
    );
    ticks(server, &left, "", 1200).await?;
    let zed = server
        .lua(&format!(
            "{PRE} B.MAX_AGE,B.UNITS_PER_TICK=T_AGE,T_UNITS local v=storage.base_supply.views[Z.entity.unit_number] rcon.print(tostring(v.build==nil)..' '..tostring(v.cur==nil))"
        ))
        .await?;
    check!(
        "far-stock/look",
        zed.trim() == "true true",
        "a look nobody asks for any more is dropped, not made: {zed}"
    );
    server.lua("game.speed=10 rcon.print(1)").await?;
    Ok(())
}

/// Where its own restocking of the kit, unasked, goes first: that place's x, or "none" when 600 ticks pass without one.
async fn restocks(server: &Server, setup: &str) -> R<String> {
    server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=true}} {setup} rcon.print(1)"
        ))
        .await?;
    ready(server).await?;
    server
        .lua(&format!(
            "{PRE} f.recipes['gun-turret'].enabled=true rec.defense={{kit_on=true}} rcon.print(1)"
        ))
        .await?;
    for _ in 0..60 {
        let to = server
            .lua(&format!(
                "{PRE} B.ready(rec) local j=rec.job local st=j and j.defense=='kit' and j.steps[1] rcon.print(st and tostring((st.from or st).x) or 'none')"
            ))
            .await?;
        if to.trim() != "none" {
            return Ok(to.trim().into());
        }
        wait_ticks(server, 10).await?;
    }
    Ok("none".into())
}

async fn unasked(server: &Server) -> R<()> {
    let near = restocks(server, "fed(40.5,0.5,'iron-plate',2000)").await?;
    let far = restocks(server, "fed(140.5,0.5,'iron-plate',2000)").await?;
    println!("look: restocks its kit from {near} with a chest near, {far} with one far off");
    check!(
        "far-stock/look",
        near == "40.5" && far == "none",
        "its kit is restocked, unasked, from what is near and not from far off: {near}, {far}"
    );
    // (Left on, it restocks out of the next cases' chests.)
    server.lua(&format!("{PRE}{CLEAN} rcon.print(1)")).await?;
    Ok(())
}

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
            "a stack of a far chest counts",
            "fed(100.5,0.5,'gun-turret',300)",
            "",
            &["S.count(rec,{exclude={}})('gun-turret')==50"],
        ),
        scene(
            "a far chest of its own with less than a stack counts for what it holds",
            "own(rec,chest(150.5,0.5,'gun-turret',20))",
            "",
            &["S.count(rec,{exclude={}})('gun-turret')==20"],
        ),
        scene(
            "a far chest of the force's with less than a stack counts for what it gives (5 stay)",
            "fed(100.5,0.5,'gun-turret',30)",
            "",
            &["S.count(rec,{exclude={}})('gun-turret')==25"],
        ),
        scene(
            "a few near don't hide the far ones",
            "fed(10.5,8.5,'gun-turret',8) fed(100.5,0.5,'gun-turret',300)",
            "",
            &["S.count(rec,{exclude={}})('gun-turret')>=50"],
        ),
        scene(
            "fortify waits for the look and goes for the turrets",
            "fed(40.5,0.5,'gun-turret',200) fed(40.5,4.5,'firearm-magazine',800)",
            "storage.base_supply=nil tool('fortify',{x=15,y=0,walls=false}) T.job=rec.job and rec.job.describe or SAID",
            &[
                "T.job:find('looking over the base',1,true)~=nil",
                "s.count_entities_filtered{type='ammo-turret',position={15,0},radius=16}>=2",
                "said:find('turrets_loaded',1,true)~=nil",
            ],
        ),
        scene(
            "arm waits for the look and goes for the rounds",
            "fed(40.5,0.5,'firearm-magazine',150) e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'}",
            "storage.base_supply=nil tool('defense',{action='arm'}) T.job=rec.job and rec.job.describe or SAID",
            &[
                "T.job:find('looking over the base',1,true)~=nil",
                "e.get_item_count('firearm-magazine')>=100",
                "said:find('submachine-gun with',1,true)~=nil",
                "said:find('still being looked through',1,true)==nil",
            ],
        ),
        scene(
            "with nothing to arm with it says so after the look",
            "",
            "storage.base_supply=nil tool('defense',{action='arm'}) T.job=rec.job and rec.job.describe or SAID",
            &[
                "T.job:find('looking over the base',1,true)~=nil",
                "said:find('equipped',1,true)~=nil",
                "said:find('still being looked through',1,true)==nil",
            ],
        ),
        scene(
            "with nothing anywhere it says so after the look",
            "f.recipes['gun-turret'].enabled=false",
            "storage.base_supply=nil tool('fortify',{x=15,y=0,walls=false}) T.job=rec.job and rec.job.describe or SAID",
            &[
                "T.job:find('looking over the base',1,true)~=nil",
                "said:find('no turret I can build here',1,true)~=nil",
            ],
        ),
        scene(
            "stopped while it looks, nothing goes up",
            "f.recipes['gun-turret'].enabled=f.technologies['gun-turret'].researched fed(40.5,0.5,'gun-turret',200) fed(40.5,4.5,'firearm-magazine',800)",
            "storage.base_supply=nil tool('fortify',{x=15,y=0,walls=false}) mod('tools').run(0,'stop',{})",
            &[
                "s.count_entities_filtered{type='ammo-turret'}==0",
                "rec.job==nil",
            ],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    views(server).await?;
    run(server, "far-stock/look", &scenes()).await?;
    unasked(server).await
}
