//! A save with a lost part left to the construction robots (before `robots_would`/`robots_leave`): it stays theirs, nothing is said
//! again, and they put it back. `CASE=robotsleft` runs only this.
use super::{CASE, lua, no_errors};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check};
use std::path::PathBuf;

/// A network with a robot and a chest to build, and a chest of the works lost and left to it; paused before the robot gets there.
const WORLD: &str = concat!(
    "local s=game.surfaces[1] s.peaceful_mode=true for _,x in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do if x.type~='character' then x.destroy() end end ",
    "local t={} for x=-60,59 do for y=-60,59 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "local rec=storage.engineers[0] rec.defense=rec.defense or {} rec.defense.kit_on=false rec.entity.teleport({-10,0}) ",
    "local function put(name,x,y) return assert(s.create_entity{name=name,position={x,y},force=rec.entity.force}) end ",
    "local port=put('roboport',10,10) put('substation',14,10) put('electric-energy-interface',16,10) ",
    "port.get_inventory(defines.inventory.roboport_robot).insert{name='construction-robot',count=1} put('storage-chest',6.5,10.5).insert{name='wooden-chest',count=1} ",
    "local works={works=true,status='BUILT',owner=rec.id,surface=s.name,parts={}} mod('autopilot_core').state(rec).works=works rec.built={} ",
    "local m=put('wooden-chest',0.5,0.5) mod('core.built').add(rec,m) mod('parts').bind(rec.id,works,m) storage.t_at=m.position mod('parts').died(m) m.destroy() rcon.print('ok')",
);

const LEAVE: &str = "local rec=storage.engineers[0] mod('autopilot_rebuild').rebuild(rec,{}) game.tick_paused=true rcon.print(rec.auto.works.robots and 'left' or 'not left')";

/// What is noted of the robots, the ghosts and chests at the spot, and the chat lines about robots.
const STAND: &str = "local rec=storage.engineers[0] local s=rec.entity.surface local said=0 \
    for _,l in ipairs(storage.chat_log and storage.chat_log[rec.id] or {}) do if l.text:find('robot',1,true) then said=said+1 end end \
    rcon.print(serpent.line(rec.auto.works.robots and rec.auto.works.robots.since, {comment=false})..' ghosts '..s.count_entities_filtered{type='entity-ghost',position=storage.t_at}\
    ..' chests '..s.count_entities_filtered{name='wooden-chest',position=storage.t_at}..' said '..said)";

pub(super) async fn run(session: &Session, old_mod: PathBuf) -> R<()> {
    let save = OwnSave::new("migration-save-robots")?;
    let mut o = StartOptions::port(ports::MIGRATION);
    o.mod_dir = Some(old_mod);
    let mut before = String::new();
    session
        .server(o, async |server: &Server| {
            let app = server.game("mig-a");
            server.lua("rcon.print(1)").await?;
            app.test_spawn(Some((0.0, 0.0)), None, Some(0)).await?;
            lua(server, WORLD).await?;
            // (The network takes a while to have its robot.)
            let at: u64 = lua(server, "rcon.print(game.tick+180)")
                .await?
                .parse()
                .map_err(|e| format!("[{CASE}] tick: {e}"))?;
            server
                .until("the network to be up", 60.0, async || {
                    let tick = lua(server, "rcon.print(game.tick)").await?;
                    Ok(tick.parse::<u64>().is_ok_and(|t| t >= at).then_some(()))
                })
                .await?;
            let left = lua(server, LEAVE).await?;
            check!(CASE, left == "left", "the old mod left it to them: {left}");
            before = lua(server, STAND).await?;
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
            println!("robots left, saved: {before}; loaded: {loaded}");
            check!(
                CASE,
                loaded == before && loaded.ends_with("ghosts 1 chests 0 said 1"),
                "loaded as saved: {before} / {loaded}"
            );
            let asked = lua(server, "local rec=storage.engineers[0] local w=rec.auto.works local n=table_size(mod('jobs').robots_would(rec,w,mod('parts').lost(w))) \
                storage.keep_busy={[rec.id]=true} local owed=tostring(mod('autopilot_rebuild').owed(rec)) storage.keep_busy={} rcon.print(n..' '..owed)").await?;
            check!(CASE, asked == "1 false", "still theirs, nothing owed: {asked}");
            server
                .lua("game.tick_paused=false game.speed=10 rcon.print(1)")
                .await?;
            server
                .until("the robot to put it back", 60.0, async || {
                    no_errors(server)?;
                    let got = lua(server, STAND).await?;
                    Ok(got.ends_with("ghosts 0 chests 1 said 1").then_some(()))
                })
                .await?;
            no_errors(server)
        })
        .await
}
