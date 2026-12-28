//! A save made in the middle of mending (before combat/mend: `kinds.repair` in combat/defense_vehicle): the job goes on and ends.
//! `CASE=mend` runs only this.
use super::{CASE, lua, no_errors};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check};
use std::path::PathBuf;

/// Three hurt walls of its own on flat ground, noted, and packs held.
const WORLD: &str = concat!(
    "local s=game.surfaces[1] s.peaceful_mode=true for _,x in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do if x.type~='character' then x.destroy() end end ",
    "local t={} for x=-60,59 do for y=-60,59 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "local rec=storage.engineers[0] rec.defense=rec.defense or {} rec.defense.kit_on=false rec.entity.teleport({0,0}) rec.entity.insert{name='repair-pack',count=10} ",
    // (A release before guard_places, 0.2.79, keeps them in a list of its own, which the loading turns into places.)
    "local has,P=pcall(mod,'guard_places') ",
    "storage.walls={} for i,p in ipairs({{10.5,0.5},{-10.5,0.5},{0.5,12.5}}) do ",
    "local w=assert(s.create_entity{name='stone-wall',position=p,force=rec.entity.force}) w.health=10 storage.walls[i]=w if has then P.damaged(w) else rec.defense.repairs=rec.defense.repairs or {} rec.defense.repairs[w.unit_number]=w end end ",
    "mod('jobs').start(rec,'repair',{defense='repair'}) rcon.print('ok')",
);

/// Pauses the game once the first wall is whole and the second half mended.
const MIDDLE: &str = "local j=storage.engineers[0].job local w=storage.walls \
    if j and j.kind=='repair' and j.fixed==1 and j.queue[1] and j.queue[1].health>40 and j.queue[1].health<300 then game.tick_paused=true rcon.print('yes') \
    else rcon.print(serpent.line({j and j.describe, w[1].health, w[2].health, w[3].health})) end";

const STAND: &str = "local rec=storage.engineers[0] local n=0 for _,w in ipairs(storage.walls) do if w.health==w.max_health then n=n+1 end end \
    local last=rec.defense.last_repair rcon.print(n..' '..tostring(rec.job and rec.job.kind)..' '..tostring(last and last.ok))";

pub(super) async fn run(session: &Session, old_mod: PathBuf) -> R<()> {
    let save = OwnSave::new("migration-save-mend")?;
    let mut o = StartOptions::port(ports::MIGRATION);
    o.mod_dir = Some(old_mod);
    session
        .server(o, async |server: &Server| {
            let app = server.game("mig-a");
            server.lua("rcon.print(1)").await?;
            app.test_spawn(Some((0.0, 0.0)), None, Some(0)).await?;
            lua(server, WORLD).await?;
            server
                .until("the second wall to be half mended", 60.0, async || {
                    Ok((lua(server, MIDDLE).await? == "yes").then_some(()))
                })
                .await?;
            no_errors(server)?;
            server.keep_save(&save).await
        })
        .await?;
    let mut o = StartOptions::port(ports::MIGRATION_2);
    o.save = Some(save.to_path_buf());
    o.mod_version = Some("0.2.99".into());
    session
        .server(o, async |server: &Server| {
            let loaded = lua(server, STAND).await?;
            check!(
                CASE,
                loaded == "1 repair nil",
                "loaded in the middle of it: one wall whole, the job `repair`: {loaded}"
            );
            let end: u64 = lua(server, "rcon.print(game.tick+3600)")
                .await?
                .parse()
                .map_err(|e| format!("[{CASE}] tick: {e}"))?;
            server
                .lua("game.tick_paused=false game.speed=10 rcon.print(1)")
                .await?;
            server
                .until("the three walls to be whole", 60.0, async || {
                    no_errors(server)?;
                    let got = lua(server, STAND).await?;
                    let tick = lua(server, "rcon.print(game.tick)").await?;
                    check!(
                        CASE,
                        tick.parse::<u64>().is_ok_and(|t| t < end) || got.starts_with("3 "),
                        "all three whole within a game minute: {got}"
                    );
                    Ok((got == "3 nil true").then_some(()))
                })
                .await?;
            no_errors(server)
        })
        .await
}
