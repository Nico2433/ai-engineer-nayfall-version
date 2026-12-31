//! A save that carries marks of "an order had it put there" (`rec.put_away`, made by the test builds of 0.2.80, which also marked what
//! the engineer put away by itself): at the update the marks on chests with a role go, once; one on a chest with no role stays.
//! `CASE=putmarks` runs only this.
use super::{CASE, lua, no_errors};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check};
use std::path::PathBuf;

/// Three chests of the engineer's, each with plates marked: the build chest, the storage chest and one with no role.
const MARKED: &str = "local s=game.surfaces[1] local rec=storage.engineers[0] rec.put_away={} storage.t_marked={} \
    for i,role in ipairs({'build','storage',false}) do local c=s.create_entity{name='steel-chest',position={10.5+2*i,0.5},force=game.forces.player} c.insert{name='iron-plate',count=10} \
    if role then mod('memory').designate(rec,c,role) end rec.put_away[c.unit_number]={chest=c,items={['iron-plate']=true}} storage.t_marked[i]=c.unit_number end \
    storage.put_away_marked=true rcon.print('ok')";
const MARKS: &str = "local out={} for i,unit in ipairs(storage.t_marked) do out[i]=storage.engineers[0].put_away[unit] and 'marked' or 'free' end \
    rcon.print(table.concat(out,' '))";

pub(super) async fn run(session: &Session, old_mod: PathBuf) -> R<()> {
    let save = OwnSave::new("migration-save-putmarks")?;
    let mut o = StartOptions::port(ports::MIGRATION);
    o.mod_dir = Some(old_mod);
    session
        .server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            server
                .game("mig-a")
                .test_spawn(Some((0.0, 0.0)), None, Some(0))
                .await?;
            lua(server, MARKED).await?;
            let held = lua(server, MARKS).await?;
            check!(CASE, held == "marked marked marked", "as saved: {held}");
            no_errors(server)?;
            server.keep_save(&save).await
        })
        .await?;
    let mut o = StartOptions::port(ports::MIGRATION_2);
    o.save = Some(save.to_path_buf());
    o.mod_version = Some("0.2.99".into());
    session
        .server(o, async |server: &Server| {
            let loaded = lua(server, MARKS).await?;
            println!("marks of a test build's save, loaded: {loaded}");
            check!(
                CASE,
                loaded == "free free marked",
                "the marks on chests with a role are gone, the other stays: {loaded}"
            );
            no_errors(server)
        })
        .await
}
