//! A save made while engineers are fetching (before job/obtain: `job.stock` and a plan of their own): both orders go on and end.
//! One walks to a far given chest for a `give`, the other waits at its own furnace for an `insert`. `CASE=fetch` runs only this.
use super::{CASE, lua, no_errors};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check};
use std::path::PathBuf;

const WORLD: &str = concat!(
    "settings.global['ai-engineer-use-force-production']={value=true} local s=game.surfaces[1] s.peaceful_mode=true ",
    "s.request_to_generate_chunks({0,0},10) s.force_generate_chunk_requests() ",
    "for _,x in pairs(s.find_entities_filtered{area={{-100,-60},{100,260}}}) do if x.type~='character' then x.destroy() end end ",
    "local t={} for x=-100,99 do for y=-60,259 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "local f=game.forces.player local function put(name,x,y) local e=s.create_entity{name=name,position={x,y},force=f} assert(e,name) return e end ",
    "local a=storage.engineers[0] local b=storage.engineers[3] a.entity.teleport({0,0}) b.entity.teleport({0,200}) storage.engineers[4].entity.teleport({40,0}) ",
    "storage.fetch={chest=put('steel-chest',-60.5,0.5),box=put('iron-chest',4.5,200.5),furnace=put('stone-furnace',20,200)} ",
    "storage.fetch.chest.insert{name='iron-plate',count=100} mod('memory').designate(a,storage.fetch.chest,'build') ",
    // (A version before core/built kept an engineer's buildings in the table alone.)
    "local ok,built=pcall(mod,'built') if ok then built.add(b,storage.fetch.furnace) else b.built=b.built or {} b.built[storage.fetch.furnace.unit_number]=storage.fetch.furnace end ",
    "storage.fetch.furnace.insert{name='iron-ore',count=12} storage.fetch.furnace.insert{name='coal',count=10} ",
    "rcon.print('ok')",
);

const ORDERS: &str = concat!(
    "local J=mod('jobs') J.start(storage.engineers[0],'give',{item='iron-plate',count=50,engineer=4}) ",
    "J.start(storage.engineers[3],'insert',{item='iron-plate',count=10,x=4.5,y=200.5}) rcon.print('ok')",
);

/// Pauses the game once one walks for its chest and the other stands waiting at its furnace.
const BOTH: &str = concat!(
    "local a=storage.engineers[0] local b=storage.engineers[3] local j,k=a.job,b.job ",
    "if j and (j.stock or j.obtain) and a.entity.position.x<-8 and k and (k.stock or k.obtain) and (k.obtain or k).wait_from then game.tick_paused=true rcon.print('yes') ",
    "else rcon.print(serpent.line({j and j.describe, a.entity.position.x, k and k.describe, k and (k.obtain or k).wait_from})) end",
);

// (What the give handed over, not what Delta still holds: an engineer arms itself from its plates.)
const DONE: &str = concat!(
    "local a=storage.engineers[0] local b=storage.engineers[3] local given=0 ",
    "for _,v in ipairs(storage.events) do if v.kind=='job_done' and v.engineer==0 then given=v.data.result.given end end ",
    "rcon.print(tostring(a.job==nil and b.job==nil)..' '..given..' '..storage.fetch.box.get_item_count('iron-plate')..' '..storage.fetch.chest.get_item_count('iron-plate'))",
);

pub(super) async fn run(session: &Session, old_mod: PathBuf) -> R<()> {
    let save = OwnSave::new("migration-save-fetch")?;
    let mut o = StartOptions::port(ports::MIGRATION);
    o.mod_dir = Some(old_mod);
    session
        .server(o, async |server: &Server| {
            let app = server.game("mig-a");
            server.lua("rcon.print(1)").await?;
            app.test_spawn(Some((0.0, 0.0)), None, Some(0)).await?;
            app.test_engineer(0, 3, Some("Beta"), Some((0.0, 200.0)))
                .await?;
            app.test_engineer(0, 4, Some("Delta"), Some((40.0, 0.0)))
                .await?;
            lua(server, WORLD).await?;
            // (The view of the base is made before the orders, so neither waits for a look.)
            lua(server, "for _,id in ipairs({0,3}) do mod('base_supply').ready(storage.engineers[id]) end rcon.print(1)").await?;
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            lua(server, ORDERS).await?;
            server
                .until("both to be fetching", 60.0, async || {
                    Ok((lua(server, BOTH).await? == "yes").then_some(()))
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
            let moved = lua(server, "local n=0 for _,id in ipairs({0,3}) do local j=storage.engineers[id].job if j and j.obtain and not j.stock and not j.collect and not j.wait_from and not j.progress_at then n=n+1 end end rcon.print(n)").await?;
            check!(CASE, moved == "2", "both jobs are job.obtain's now: {moved}");
            server
                .lua("game.tick_paused=false game.speed=10 rcon.print(1)")
                .await?;
            server
                .until("both orders to end", 120.0, async || {
                    no_errors(server)?;
                    Ok(lua(server, DONE).await?.starts_with("true").then_some(()))
                })
                .await?;
            let done = lua(server, DONE).await?;
            check!(
                CASE,
                done == "true 50 10 50",
                "Delta was given 50 from the chest, and 10 from the furnace are in the box: {done}"
            );
            no_errors(server)
        })
        .await
}
