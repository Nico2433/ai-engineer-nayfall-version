//! A save with engineers stopped before there was one mark (`keep_held`, `corpse_held`, 0.2.80): each holds what its kind of stop holds
//! now, and the pack one had left in a chest before the save waits for its message. `CASE=stopmarks` runs only this.
//! A version that noted no Stop (0.2.79, the players') loads with no mark: the queue its chat stop paused stays paused.
use super::{CASE, lua, no_errors};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::{OwnSave, wait_ticks};
use crate::{R, check};
use std::path::PathBuf;
use std::time::Duration;

/// Four engineers of the owner's: one stopped in the chat, one by the model's `stop` with autopilot off, one by it and then dead, one
/// with Autopilot on after `/ai clear` with things on the ground (only the walk to them was held).
const STOP: &str = "game.tick_paused=true local s=game.surfaces[1] \
    mod('bridge_chat').player_says({index=0,name='Owner',force=game.forces.player,surface=s,valid=true,connected=true,print=function() end},'stop',0) \
    mod('tools').run(3,'stop',{}) mod('tools').run(5,'stop',{}) storage.engineers[5].entity.die() \
    storage.keep_busy=storage.keep_busy or {} storage.keep_busy[7]=true local c=s.create_entity{name='character-corpse',position={60,0},inventory_size=5} local i=c.get_inventory(defines.inventory.character_corpse) i.insert{name='submachine-gun',count=1} i.insert{name='iron-plate',count=100} \
    mod('deaths').add_corpse(storage.engineers[7],c) mod('bridge_chat').clear({index=0,print=function() end},7) rcon.print('ok')";

/// Whether the old build notes what a Stop holds (0.2.79 doesn't, and has no left pack either).
const NOTES: &str = "rcon.print(tostring((pcall(mod,'left_pack'))))";
/// What the chat's stop pauses in every version: the first one's queue, and Autopilot.
const PAUSED: &str = "rcon.print(tostring(mod('tasks').list(0).paused)..' '..tostring(mod('bridge_chat').keep_busy(0)==true))";

/// The first one's note of a pack it left in a chest, written by the old mod.
const LEFT: &str = "local s=game.surfaces[1] local c=s.create_entity{name='steel-chest',position={-19.5,0.5},force=game.forces.player} \
    mod('memory').designate(storage.engineers[0],c,'kit') c.insert{name='repair-pack',count=40} mod('left_pack').add(storage.engineers[0],c,'repair-pack',40) storage.t_left=c rcon.print('ok')";
const STILL_THERE: &str = "rcon.print(storage.t_left.get_item_count('repair-pack'))";

/// The two fields of before, or what the one mark holds.
const OLD: &str = "local out={} for _,id in ipairs({0,3,5,7}) do local r=storage.engineers[id] \
    out[#out+1]=id..':'..(r.keep_held and ' orders' or '')..(r.corpse_held and ' corpse' or '')..(r.entity and r.entity.valid and '' or ' dead') end rcon.print(table.concat(out,', '))";
const NEW: &str = "local S=mod('stopped') local out={} for _,id in ipairs({0,3,5,7}) do local r=storage.engineers[id] \
    out[#out+1]=id..':'..(S.holds(r,'orders') and ' orders' or '')..(S.holds(r,'corpse') and ' corpse' or '')..(S.holds(r,'mending') and ' mending' or '')..(r.entity and r.entity.valid and '' or ' dead')..((r.keep_held or r.corpse_held) and ' OLD FIELDS' or '') end \
    rcon.print(table.concat(out,', '))";

/// A message in the chat.
const SAY: &str = "mod('bridge_chat').player_says({index=0,name='Owner',force=game.forces.player,surface=game.surfaces[1],valid=true,connected=true,print=function() end},'carry on',0) rcon.print('ok')";

pub(super) async fn run(session: &Session, old_mod: PathBuf) -> R<()> {
    let save = OwnSave::new("migration-save-stopped")?;
    let mut notes = false;
    let mut o = StartOptions::port(ports::MIGRATION);
    o.mod_dir = Some(old_mod);
    session
        .server(o, async |server: &Server| {
            let app = server.game("mig-a");
            server.lua("rcon.print(1)").await?;
            app.test_spawn(Some((0.0, 0.0)), None, Some(0)).await?;
            app.test_engineer(0, 3, Some("Beta"), Some((20.0, 0.0)))
                .await?;
            app.test_engineer(0, 5, Some("Gamma"), Some((40.0, 40.0)))
                .await?;
            app.test_engineer(0, 7, Some("Eta"), Some((60.0, 20.0)))
                .await?;
            notes = lua(server, NOTES).await? == "true";
            lua(server, STOP).await?;
            if notes {
                lua(server, LEFT).await?;
            }
            let held = lua(server, OLD).await?;
            check!(
                CASE,
                held == if notes {
                    "0: orders corpse, 3: corpse, 5: corpse dead, 7: corpse"
                } else {
                    "0:, 3:, 5: dead, 7:"
                },
                "what the old mod held: {held}"
            );
            no_errors(server)?;
            server.keep_save(&save).await
        })
        .await?;
    let mut o = StartOptions::port(ports::MIGRATION_2);
    o.save = Some(save.to_path_buf());
    o.mod_version = Some("0.2.99".into());
    session
        .server(o, async |server: &Server| {
            let loaded = lua(server, NEW).await?;
            println!("stopped before the one mark, loaded: {loaded}");
            check!(
                CASE,
                loaded == if notes {
                    "0: orders corpse mending, 3: orders corpse mending, 5: orders corpse mending dead, 7: corpse"
                } else {
                    "0:, 3:, 5: dead, 7:"
                },
                "each holds what its kind of stop holds now: {loaded}"
            );
            let paused = lua(server, PAUSED).await?;
            check!(CASE, paused == "true false", "the queue stays paused, Autopilot off: {paused}");
            if !notes {
                return no_errors(server);
            }
            lua(server, "game.tick_paused=false rcon.print('ok')").await?;
            wait_ticks(server, 2400).await?;
            let held = lua(server, STILL_THERE).await?;
            println!("stopped before the one mark, 40 s on: {held} packs still in the chest");
            check!(CASE, held == "40", "it left its pack while stopped: {held}");
            lua(server, SAY).await?;
            server
                .until_every(CASE, 90.0, Duration::from_millis(500), async || {
                    Ok((lua(server, STILL_THERE).await? != "40").then_some(()))
                })
                .await?;
            println!("stopped before the one mark, after a message: it took its pack back");
            no_errors(server)
        })
        .await
}
